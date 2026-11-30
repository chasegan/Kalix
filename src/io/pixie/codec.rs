//! The codecs a Pixie block can use. Each turns the values of one block into
//! bytes and back, bit for bit, with no state from any other block
//! (`docs/pixie-format.md`).

use super::{lz4, px1};

/// A block codec, named as `kalix convert --codec` takes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    /// The values as they are, 8 bytes each.
    Raw,
    /// Each value as its XOR with the previous value.
    Px1,
    /// The bytes of the values regrouped, then compressed with LZ4.
    Lz4s,
}

impl Codec {
    /// The codec a writer uses when none is asked for.
    pub const DEFAULT: Codec = Codec::Lz4s;

    pub const ALL: [Codec; 3] = [Codec::Raw, Codec::Px1, Codec::Lz4s];

    /// The id stored in a block table entry.
    pub fn id(self) -> u8 {
        match self {
            Codec::Raw => 0,
            Codec::Px1 => 1,
            Codec::Lz4s => 2,
        }
    }

    pub fn from_id(id: u8) -> Option<Codec> {
        Codec::ALL.into_iter().find(|codec| codec.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Codec::Raw => "raw",
            Codec::Px1 => "px1",
            Codec::Lz4s => "lz4s",
        }
    }

    pub fn from_name(name: &str) -> Option<Codec> {
        Codec::ALL.into_iter().find(|codec| codec.name() == name)
    }

    /// The codec named `name`, or the message for a name that is not one. The
    /// CLI and the Python package both report an unknown codec with this text.
    pub fn parse(name: &str) -> Result<Codec, String> {
        Codec::from_name(name).ok_or_else(|| {
            let known: Vec<&str> = Codec::ALL.iter().map(|codec| codec.name()).collect();
            format!("unknown codec '{name}' (expected {})", known.join(", "))
        })
    }

    /// The fewest bytes a block of `count` values can take. A reader refuses a
    /// shorter block before reading it, so a damaged or crafted block table
    /// cannot claim more values than the file could hold.
    pub(super) fn min_block_len(self, count: usize) -> usize {
        match self {
            Codec::Raw => count * 8,
            // The first value whole, then at least one bit for each later value.
            Codec::Px1 => 8 + (count - 1).div_ceil(8),
            // An LZ4 length grows by at most 255 for each byte that extends it.
            Codec::Lz4s => count * 8 / 255,
        }
    }

    /// Appends the block for `values` to `out`. `values` must not be empty.
    pub fn encode(self, values: &[f64], out: &mut Vec<u8>) {
        match self {
            Codec::Raw => {
                out.reserve(values.len() * 8);
                for value in values {
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
            Codec::Px1 => px1::encode(values, out),
            Codec::Lz4s => lz4::compress(&regroup(values), out),
        }
    }

    /// Appends the `count` values of `block` to `out`. Fails unless the block
    /// yields `count` values with no bytes left over.
    pub fn decode(self, block: &[u8], count: usize, out: &mut Vec<f64>) -> Result<(), String> {
        match self {
            Codec::Raw => {
                if block.len() != count * 8 {
                    return Err(format!(
                        "raw block holds {} bytes where {} are expected",
                        block.len(),
                        count * 8
                    ));
                }
                out.extend(
                    block.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())),
                );
                Ok(())
            }
            Codec::Px1 => px1::decode(block, count, out),
            Codec::Lz4s => {
                let bytes = lz4::decompress(block, count * 8)?;
                out.reserve(count);
                for i in 0..count {
                    let mut value = [0u8; 8];
                    for (k, byte) in value.iter_mut().enumerate() {
                        *byte = bytes[k * count + i];
                    }
                    out.push(f64::from_le_bytes(value));
                }
                Ok(())
            }
        }
    }
}

/// Byte 0 of every value, then byte 1 of every value, up to byte 7. Byte 0 is
/// the least significant. Bytes that vary alike end up side by side, which is
/// what LZ4 can compress.
fn regroup(values: &[f64]) -> Vec<u8> {
    let n = values.len();
    let mut out = vec![0u8; n * 8];
    for (i, value) in values.iter().enumerate() {
        for (k, byte) in value.to_le_bytes().into_iter().enumerate() {
            out[k * n + i] = byte;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<f64> {
        let mut values = vec![0.0, -0.0, f64::NAN, f64::from_bits(0x7ff8_0000_dead_beef), f64::INFINITY];
        values.extend((0..5000).map(|i| 80_000.0 + (i % 37) as f64 * 1e-7));
        values.extend(std::iter::repeat(3.4).take(2000));
        values.extend((0..3000).map(|i| (i as f64 * 0.37).sin() * 1e6));
        values
    }

    #[test]
    fn every_codec_returns_each_value_bit_for_bit() {
        let values = sample();
        for codec in Codec::ALL {
            for len in [1, 2, 3, 13, 100, values.len()] {
                let mut block = Vec::new();
                codec.encode(&values[..len], &mut block);
                let mut back = vec![-1.0]; // decode appends
                codec.decode(&block, len, &mut back).unwrap_or_else(|e| panic!("{}: {e}", codec.name()));
                assert_eq!(back.len(), len + 1);
                let same = back[1..].iter().zip(&values).all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same, "{} changed a value at length {len}", codec.name());
            }
        }
    }

    #[test]
    fn every_codec_refuses_the_wrong_count() {
        let values = sample();
        for codec in Codec::ALL {
            let mut block = Vec::new();
            codec.encode(&values[..100], &mut block);
            // Eight out, not one: the zero bits that pad a px1 block's last byte
            // read as repeats of the last value, so up to seven extra values
            // cannot be told from padding. The count comes from the chunk
            // record, which has its own checksum.
            for count in [92, 108] {
                assert!(codec.decode(&block, count, &mut Vec::new()).is_err(),
                    "{} accepted {count} values from a block of 100", codec.name());
            }
        }
    }

    #[test]
    fn no_block_is_shorter_than_its_stated_minimum() {
        // The most compressible input: one value, repeated.
        for count in [1usize, 2, 9, 255, 256, 100_000, 1 << 20] {
            let values = vec![0.0; count];
            for codec in Codec::ALL {
                let mut block = Vec::new();
                codec.encode(&values, &mut block);
                assert!(block.len() >= codec.min_block_len(count),
                    "{}: {} bytes for {count} values, below the minimum {}",
                    codec.name(), block.len(), codec.min_block_len(count));
            }
        }
    }

    #[test]
    fn ids_and_names_are_distinct_and_round_trip() {
        for codec in Codec::ALL {
            assert_eq!(Codec::from_id(codec.id()), Some(codec));
            assert_eq!(Codec::from_name(codec.name()), Some(codec));
        }
        assert_eq!(Codec::from_id(3), None);
        assert_eq!(Codec::from_name("gorilla"), None);
        assert_eq!(Codec::parse("px1"), Ok(Codec::Px1));
        assert_eq!(Codec::parse("gorilla").unwrap_err(), "unknown codec 'gorilla' (expected raw, px1, lz4s)");
    }

    #[test]
    fn regrouping_puts_each_byte_position_together() {
        let values = [f64::from_bits(0x0807_0605_0403_0201), f64::from_bits(0x1817_1615_1413_1211)];
        assert_eq!(
            regroup(&values),
            [0x01, 0x11, 0x02, 0x12, 0x03, 0x13, 0x04, 0x14, 0x05, 0x15, 0x06, 0x16, 0x07, 0x17, 0x08, 0x18]
        );
    }
}
