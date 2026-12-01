//! LZ4 block compression, as used by the `lz4s` codec. This is the bare block
//! format (no frame): see
//! <https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md>.
//!
//! The decoder accepts any valid block. The encoder is a single greedy pass
//! with fixed matching rules, which the IDE's `Lz4Block.java` repeats step for
//! step so that both produce the same bytes.

/// The hash table has 2^14 entries of 4 bytes.
const HASH_LOG: u32 = 14;
const MIN_MATCH: usize = 4;
/// The block format's end rules: the last 5 bytes are literals, and the last
/// match starts at least 12 bytes before the end.
const LAST_LITERALS: usize = 5;
const MATCH_START_MARGIN: usize = 12;
const MAX_OFFSET: usize = 65_535;
/// After each 2^6 positions tried without a match, the search steps one byte further.
const SKIP_SHIFT: u32 = 6;

#[inline(always)]
fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// The number of bytes that agree from `a` and `b` onward, with `b` stopping at `limit`.
#[inline(always)]
fn common_length(bytes: &[u8], mut a: usize, mut b: usize, limit: usize) -> usize {
    let start = b;
    while b + 8 <= limit {
        let x = u64::from_le_bytes(bytes[a..a + 8].try_into().unwrap())
            ^ u64::from_le_bytes(bytes[b..b + 8].try_into().unwrap());
        if x != 0 {
            return b - start + (x.trailing_zeros() / 8) as usize;
        }
        a += 8;
        b += 8;
    }
    while b < limit && bytes[a] == bytes[b] {
        a += 1;
        b += 1;
    }
    b - start
}

/// Writes a length beyond the 15 a token nibble holds.
fn push_length(out: &mut Vec<u8>, mut rest: usize) {
    while rest >= 255 {
        out.push(255);
        rest -= 255;
    }
    out.push(rest as u8);
}

fn push_literals(out: &mut Vec<u8>, literals: &[u8], match_nibble: u8) {
    out.push(((literals.len().min(15) as u8) << 4) | match_nibble);
    if literals.len() >= 15 {
        push_length(out, literals.len() - 15);
    }
    out.extend_from_slice(literals);
}

/// Appends `source` to `out` as one LZ4 block.
pub fn compress(source: &[u8], out: &mut Vec<u8>) {
    let n = source.len();
    assert!(n < u32::MAX as usize, "an LZ4 block here is limited to 4 GB");
    let mut anchor = 0; // start of the literals not yet written

    if n > MATCH_START_MARGIN {
        // Each entry is a position plus one; zero means empty.
        let mut table = vec![0u32; 1 << HASH_LOG];
        let last_match_start = n - MATCH_START_MARGIN;
        let match_limit = n - LAST_LITERALS;
        let mut at = 0;
        let mut misses = 0; // positions tried since the last match
        while at <= last_match_start {
            let sequence = read_u32(source, at);
            let hash = (sequence.wrapping_mul(2_654_435_761) >> (32 - HASH_LOG)) as usize;
            let candidate = table[hash] as usize;
            table[hash] = (at + 1) as u32;

            let found = candidate != 0
                && at - (candidate - 1) <= MAX_OFFSET
                && read_u32(source, candidate - 1) == sequence;
            if !found {
                at += 1 + (misses >> SKIP_SHIFT);
                misses += 1;
                continue;
            }
            // The search steps over bytes, so the match may begin earlier than
            // where it was found. Take it back as far as the bytes agree.
            let mut from = candidate - 1;
            let mut begin = at;
            while begin > anchor && from > 0 && source[begin - 1] == source[from - 1] {
                begin -= 1;
                from -= 1;
            }
            let length = common_length(source, from, begin, match_limit);
            let extra = length - MIN_MATCH;
            push_literals(out, &source[anchor..begin], extra.min(15) as u8);
            out.extend_from_slice(&((begin - from) as u16).to_le_bytes());
            if extra >= 15 {
                push_length(out, extra - 15);
            }
            at = begin;
            misses = 0;
            at += length;
            anchor = at;
        }
    }
    push_literals(out, &source[anchor..], 0);
}

/// Decompresses `block` into exactly `size` bytes.
pub fn decompress(block: &[u8], size: usize) -> Result<Vec<u8>, String> {
    const SHORT: &str = "lz4 block ends inside a sequence";
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut at = 0;

    // Reads a length that continues past a token nibble of 15.
    let read_length = |at: &mut usize, nibble: usize| -> Result<usize, String> {
        let mut length = nibble;
        if nibble == 15 {
            loop {
                let byte = *block.get(*at).ok_or(SHORT)?;
                *at += 1;
                length += byte as usize;
                if byte != 255 {
                    break;
                }
            }
        }
        Ok(length)
    };

    loop {
        let token = *block.get(at).ok_or(SHORT)?;
        at += 1;

        let literals = read_length(&mut at, (token >> 4) as usize)?;
        let literal_bytes = block.get(at..at + literals).ok_or(SHORT)?;
        if out.len() + literals > size {
            return Err(format!("lz4 block decompresses to more than {size} bytes"));
        }
        out.extend_from_slice(literal_bytes);
        at += literals;
        if at == block.len() {
            break; // the last sequence is literals only
        }

        let offset_bytes = block.get(at..at + 2).ok_or(SHORT)?;
        let offset = u16::from_le_bytes(offset_bytes.try_into().unwrap()) as usize;
        at += 2;
        if offset == 0 || offset > out.len() {
            return Err(format!(
                "lz4 block copies from {offset} bytes back with {} written",
                out.len()
            ));
        }
        let length = read_length(&mut at, (token & 15) as usize)? + MIN_MATCH;
        if out.len() + length > size {
            return Err(format!("lz4 block decompresses to more than {size} bytes"));
        }
        // The copy may overlap what it writes: the bytes from `from` repeat
        // with period `offset`, so each pass can copy all that is there so far.
        let from = out.len() - offset;
        let mut remaining = length;
        while remaining > 0 {
            let take = remaining.min(out.len() - from);
            out.extend_from_within(from..from + take);
            remaining -= take;
        }
    }

    if out.len() != size {
        return Err(format!(
            "lz4 block decompresses to {} bytes where {size} are expected",
            out.len()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(source: &[u8]) -> Vec<u8> {
        let mut block = Vec::new();
        compress(source, &mut block);
        assert_eq!(decompress(&block, source.len()).expect("decompress"), source);
        block
    }

    fn noise(len: usize, mut state: u64) -> Vec<u8> {
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect()
    }

    #[test]
    fn short_inputs_are_literals_only() {
        for len in 0..=MATCH_START_MARGIN {
            let source = vec![7u8; len];
            let block = round_trip(&source);
            assert_eq!(block.len(), len + 1, "one token, then {len} literals");
        }
    }

    #[test]
    fn a_long_run_compresses_to_a_few_bytes() {
        let block = round_trip(&vec![0u8; 1_000_000]);
        assert!(block.len() < 4_100, "{} bytes", block.len());
    }

    #[test]
    fn noise_round_trips_with_little_growth() {
        let source = noise(300_000, 0x1234_5678_9abc_def1);
        let block = round_trip(&source);
        assert!(block.len() < source.len() + source.len() / 200 + 16);
    }

    #[test]
    fn mixed_content_round_trips_at_every_length() {
        // Repeats at several distances, among noise, cut at each length so the
        // end rules are met wherever the block stops.
        let mut source = noise(600, 42);
        source.extend_from_slice(b"abcdabcdabcdabcdabcdabcdabcdabcdabcd");
        source.extend(std::iter::repeat(9u8).take(300));
        let again = source[100..400].to_vec();
        source.extend_from_slice(&again);
        source.extend(noise(50, 7));
        for len in 0..=source.len() {
            round_trip(&source[..len]);
        }
    }

    #[test]
    fn a_match_beyond_the_window_is_not_used() {
        // The same 64 bytes twice, 70,000 bytes apart: too far to refer back.
        let pattern = noise(64, 99);
        let mut source = pattern.clone();
        source.extend(noise(70_000, 5));
        source.extend_from_slice(&pattern);
        round_trip(&source);
    }

    /// A block built by hand decodes, including a match that overlaps its own
    /// output and a length that needs an extension byte.
    #[test]
    fn decodes_blocks_it_did_not_write() {
        // Token 0x1F: 1 literal 'a', then offset 1, match length 15 + 4 + 21 = 40.
        // Then the last sequence: 5 literals 'a'.
        let block = [0x1F, b'a', 0x01, 0x00, 21, 0x50, b'a', b'a', b'a', b'a', b'a'];
        assert_eq!(decompress(&block, 46).unwrap(), vec![b'a'; 46]);
    }

    #[test]
    fn damaged_blocks_are_refused() {
        let source: Vec<u8> = (0..4000u32).flat_map(|i| ((i / 7) as u16).to_le_bytes()).collect();
        let block = round_trip(&source);
        // Cut short at every length.
        for len in 0..block.len() {
            assert!(decompress(&block[..len], source.len()).is_err(), "accepted {len} bytes");
        }
        // The wrong expected size, either way.
        assert!(decompress(&block, source.len() - 1).is_err());
        assert!(decompress(&block, source.len() + 1).is_err());
        // A zero offset, and an offset before the start of the output.
        assert!(decompress(&[0x10, b'a', 0x00, 0x00, 0x00], 10).is_err());
        assert!(decompress(&[0x10, b'a', 0x05, 0x00, 0x00], 10).is_err());
    }

    #[test]
    fn any_bytes_either_decode_or_fail_without_panicking() {
        for seed in 1..2000u64 {
            let block = noise(1 + (seed as usize % 97), seed);
            let _ = decompress(&block, 256);
        }
    }
}
