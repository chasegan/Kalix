//! The `px1` codec: each value is stored as its XOR with the previous value,
//! written within a window of bit positions. The byte-level description is in
//! `docs/pixie-format.md`; the IDE's `Px1Codec.java` produces the same bytes.

/// Bits a new window costs over reusing the current one: 5 for `lead` and 6
/// for the width. The encoder keeps a window while it wastes no more than this.
const NEW_WINDOW_COST: u32 = 11;

/// Writes bits most significant first, through a 64-bit accumulator.
struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    acc: u64,
    /// Bits held in `acc`, from its top. Always below 64.
    filled: u32,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        BitWriter { out, acc: 0, filled: 0 }
    }

    /// Appends the low `bits` of `value`. `bits` is 1 to 64, and the bits of
    /// `value` above them must be zero.
    #[inline(always)]
    fn write(&mut self, value: u64, bits: u32) {
        let free = 64 - self.filled;
        if bits < free {
            self.acc |= value << (free - bits);
            self.filled += bits;
        } else {
            let spill = bits - free;
            self.acc |= if spill == 0 { value } else { value >> spill };
            self.out.extend_from_slice(&self.acc.to_be_bytes());
            self.acc = if spill == 0 { 0 } else { value << (64 - spill) };
            self.filled = spill;
        }
    }

    fn finish(self) {
        let bytes = self.filled.div_ceil(8) as usize;
        self.out.extend_from_slice(&self.acc.to_be_bytes()[..bytes]);
    }
}

/// Appends the block for `values` to `out`. `values` must not be empty.
pub fn encode(values: &[f64], out: &mut Vec<u8>) {
    out.reserve(values.len() * 8 + 8);
    let mut writer = BitWriter::new(out);
    let mut previous = values[0].to_bits();
    writer.write(previous, 64);

    // The current window. `None` until the first changed value sets one.
    let mut window: Option<(u32, u32)> = None;
    for value in &values[1..] {
        let bits = value.to_bits();
        let x = bits ^ previous;
        previous = bits;
        if x == 0 {
            writer.write(0, 1);
            continue;
        }
        let leading = x.leading_zeros();
        let trail = x.trailing_zeros();
        let lead = leading.min(31);
        let width = 64 - lead - trail;
        match window {
            Some((w_lead, w_trail))
                if leading >= w_lead
                    && trail >= w_trail
                    && 64 - w_lead - w_trail <= width + NEW_WINDOW_COST =>
            {
                writer.write(0b10, 2);
                writer.write(x >> w_trail, 64 - w_lead - w_trail);
            }
            _ => {
                let header = (0b11 << 11) | ((lead as u64) << 6) | (width as u64 - 1);
                writer.write(header, 13);
                writer.write(x >> trail, width);
                window = Some((lead, trail));
            }
        }
    }
    writer.finish();
}

/// Reads bits most significant first.
struct BitReader<'a> {
    data: &'a [u8],
    /// Position of the next bit, counted from the start of `data`.
    position: usize,
}

impl<'a> BitReader<'a> {
    /// Reads `bits` bits, 1 to 56. `None` if the data ends first.
    #[inline(always)]
    fn read_short(&mut self, bits: u32) -> Option<u64> {
        if self.position + bits as usize > self.data.len() * 8 {
            return None;
        }
        let byte = self.position >> 3;
        let word = match self.data.get(byte..byte + 8) {
            Some(eight) => u64::from_be_bytes(eight.try_into().unwrap()),
            None => {
                let rest = &self.data[byte..];
                let mut padded = [0u8; 8];
                padded[..rest.len()].copy_from_slice(rest);
                u64::from_be_bytes(padded)
            }
        };
        // After the shift left by up to 7, at least 57 valid bits remain.
        let value = (word << (self.position & 7)) >> (64 - bits);
        self.position += bits as usize;
        Some(value)
    }

    /// Reads `bits` bits, 1 to 64.
    #[inline(always)]
    fn read(&mut self, bits: u32) -> Option<u64> {
        if bits <= 56 {
            self.read_short(bits)
        } else {
            let high = self.read_short(bits - 32)?;
            let low = self.read_short(32)?;
            Some((high << 32) | low)
        }
    }
}

/// Appends the `count` values of `block` to `out`. `count` is at least 1.
pub fn decode(block: &[u8], count: usize, out: &mut Vec<f64>) -> Result<(), String> {
    const SHORT: &str = "px1 block ends before its last value";
    let mut reader = BitReader { data: block, position: 0 };
    let mut previous = reader.read(64).ok_or(SHORT)?;
    out.reserve(count);
    out.push(f64::from_bits(previous));

    let mut window: Option<(u32, u32)> = None;
    for _ in 1..count {
        if reader.read_short(1).ok_or(SHORT)? == 1 {
            if reader.read_short(1).ok_or(SHORT)? == 1 {
                let header = reader.read_short(11).ok_or(SHORT)?;
                let lead = (header >> 6) as u32;
                let width = (header & 63) as u32 + 1;
                if lead + width > 64 {
                    return Err(format!(
                        "px1 block sets a window of {width} bits below {lead} leading bits"
                    ));
                }
                window = Some((lead, 64 - lead - width));
            }
            let (lead, trail) =
                window.ok_or("px1 block uses a window before setting one")?;
            previous ^= reader.read(64 - lead - trail).ok_or(SHORT)? << trail;
        }
        out.push(f64::from_bits(previous));
    }

    // The block must be used up: only zero padding to the end of the last byte.
    let used = reader.position.div_ceil(8);
    let padding = used * 8 - reader.position;
    let padding_is_zero = padding == 0 || block[used - 1] & ((1u8 << padding) - 1) == 0;
    if used != block.len() || !padding_is_zero {
        return Err(format!(
            "px1 block holds {} bytes but its {count} values end after {used}",
            block.len()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(values: &[f64]) -> Vec<u8> {
        let mut block = Vec::new();
        encode(values, &mut block);
        let mut back = Vec::new();
        decode(&block, values.len(), &mut back).expect("decode");
        let same = back.len() == values.len()
            && back.iter().zip(values).all(|(a, b)| a.to_bits() == b.to_bits());
        assert!(same, "round trip changed the values");
        block
    }

    #[test]
    fn a_single_value_is_its_eight_bytes() {
        let block = round_trip(&[1.5]);
        assert_eq!(block, 1.5f64.to_bits().to_be_bytes());
    }

    #[test]
    fn a_repeated_value_costs_one_bit() {
        let block = round_trip(&[7.25; 801]);
        assert_eq!(block.len(), 8 + 100);
    }

    #[test]
    fn special_values_keep_their_bit_patterns() {
        let payload_nan = f64::from_bits(0x7ff8_0000_dead_beef);
        round_trip(&[
            0.0, -0.0, f64::NAN, payload_nan, f64::INFINITY, f64::NEG_INFINITY,
            f64::MIN_POSITIVE, f64::MAX, -f64::MAX, 5e-324, 1.0, 1.0,
        ]);
    }

    #[test]
    fn every_window_width_and_position_round_trips() {
        // A XOR of every width at every position, each against zero.
        let mut values = vec![0.0];
        for width in 1..=64u32 {
            for trail in 0..=(64 - width) {
                let ones = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
                values.push(f64::from_bits(ones << trail));
                values.push(0.0);
            }
        }
        round_trip(&values);
    }

    #[test]
    fn noisy_values_round_trip() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let values: Vec<f64> = (0..20_000)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                // Runs of repeats, near values and unrelated values.
                match i % 7 {
                    0 | 1 => 80_000.0,
                    2 | 3 => 80_000.0 + (state % 1000) as f64 * 1e-9,
                    _ => f64::from_bits(state),
                }
            })
            .collect();
        round_trip(&values);
    }

    #[test]
    fn a_window_is_kept_while_it_wastes_at_most_eleven_bits() {
        // 1.0 -> 1.5 sets a one-bit window at bit 51. 1.5 -> 1.0 fits it and is
        // reused: 64 + (2+11+1) + (2+1) = 81 bits, 11 bytes.
        assert_eq!(round_trip(&[1.0, 1.5, 1.0]).len(), 11);
    }

    #[test]
    fn a_block_cut_short_is_refused() {
        let mut block = Vec::new();
        encode(&[1.0, 2.0, 3.0, 4.5, 4.5, 9.0], &mut block);
        for len in 0..block.len() {
            let mut out = Vec::new();
            assert!(decode(&block[..len], 6, &mut out).is_err(), "accepted {len} bytes");
        }
    }

    #[test]
    fn a_block_with_bytes_left_over_is_refused() {
        let mut block = Vec::new();
        encode(&[1.0, 2.0, 3.0], &mut block);
        block.push(0);
        assert!(decode(&block, 3, &mut Vec::new()).is_err());
    }

    #[test]
    fn a_window_used_before_it_is_set_is_refused() {
        // First value, then the bits `10`: reuse with no window.
        let mut block = 1.0f64.to_bits().to_be_bytes().to_vec();
        block.push(0b1000_0000);
        assert!(decode(&block, 2, &mut Vec::new()).is_err());
    }

    #[test]
    fn a_window_wider_than_the_value_is_refused() {
        // `11`, lead 31, width field 63 (64 bits): 31 + 64 > 64.
        let mut writer_out = 1.0f64.to_bits().to_be_bytes().to_vec();
        let mut writer = BitWriter::new(&mut writer_out);
        writer.write((0b11 << 11) | (31 << 6) | 63, 13);
        writer.write(u64::MAX, 64);
        writer.finish();
        assert!(decode(&writer_out, 2, &mut Vec::new()).is_err());
    }
}
