//! Reading the old Pixie pair: a `.pxt` text index and a `.pxb` file of values.
//!
//! Kalix no longer reads or writes this format in a model run. The reader is
//! kept so that `kalix convert` can bring an old pair into a `.pxy` file
//! (`docs/pixie-format.md`). Nothing here writes.
//!
//! In a `.pxb` each series is one block: a 2-byte codec id, a 4-byte length and
//! the data, all big-endian. The data is a bitstream that carries its own
//! timestep, count and timestamps, with values at 64 or 32 bits.

use crate::tid::utils::wrap_to_u64;
use crate::timeseries::Timeseries;
use chrono::NaiveDateTime;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};

const CODEC_DOUBLE: u16 = 0;
const CODEC_FLOAT: u16 = 1;

/// True if `path` names either half of an old Pixie pair. The test ignores case.
pub fn is_old_pixie_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".pxt") || lower.ends_with(".pxb")
}

/// The message for an old pair named where it is not read: anywhere but `kalix convert`.
pub fn read_refusal(path: &str) -> String {
    let base = &path[..path.len() - 4];
    format!(
        "'{path}' is in the old Pixie format (.pxt and .pxb), which is read only by \
         'kalix convert'. Convert it with: kalix convert {base}.pxt {base}.pxy"
    )
}

/// The message for an old pair named as a file to write.
pub fn write_refusal(path: &str) -> String {
    format!(
        "'{path}' names the old Pixie format (.pxt and .pxb), which Kalix no longer writes. \
         Name a .pxy file instead"
    )
}

struct SeriesMetadata {
    index: usize,
    offset: u64,
    timestep: u64,
    series_name: String,
}

/// Reads every series of the pair that `path` names. `path` is either half.
pub fn read_all_series(path: &str) -> Result<Vec<Timeseries>, String> {
    let base = &path[..path.len() - 4];
    let (index_path, values_path) = (format!("{base}.pxt"), format!("{base}.pxb"));
    for half in [&index_path, &values_path] {
        if !std::path::Path::new(half).is_file() {
            return Err(format!("the old Pixie pair is missing its file '{half}'"));
        }
    }
    let metadata = read_index(&index_path)?;
    let mut file = File::open(&values_path).map_err(|e| format!("'{values_path}': {e}"))?;
    metadata
        .iter()
        .map(|meta| {
            read_block(&mut file, meta)
                .map_err(|e| format!("'{values_path}': series '{}': {e}", meta.series_name))
        })
        .collect()
}

fn read_index(index_path: &str) -> Result<Vec<SeriesMetadata>, String> {
    let file = File::open(index_path).map_err(|e| format!("'{index_path}': {e}"))?;
    let mut lines = BufReader::new(file).lines();
    let header = lines
        .next()
        .ok_or_else(|| format!("'{index_path}' is empty"))?
        .map_err(|e| format!("'{index_path}': {e}"))?;
    if !header.starts_with("index,") {
        return Err(format!("'{index_path}' is not an old Pixie index"));
    }

    let mut result = Vec::new();
    for (i, line) in lines.enumerate() {
        let line = line.map_err(|e| format!("'{index_path}': {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let bad = |what: &str| format!("'{index_path}' line {}: {what}: {line}", i + 2);
        let fields = split_index_line(&line);
        if fields.len() != 7 {
            return Err(bad("expected 7 fields"));
        }
        // The start and end are checked so a damaged index is refused, but the
        // values' own timestamps are what the series takes.
        for field in [&fields[2], &fields[3]] {
            if !field.trim().is_empty() {
                parse_timestamp(field.trim()).map_err(|e| bad(&e))?;
            }
        }
        result.push(SeriesMetadata {
            index: fields[0].trim().parse().map_err(|_| bad("invalid index"))?,
            offset: fields[1].trim().parse().map_err(|_| bad("invalid offset"))?,
            timestep: fields[4].trim().parse().map_err(|_| bad("invalid timestep"))?,
            series_name: fields[6].trim().to_string(),
        });
    }
    result.sort_by_key(|meta| meta.index);
    Ok(result)
}

fn split_index_line(line: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    for c in line.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => result.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    result.push(field);
    result
}

fn parse_timestamp(text: &str) -> Result<u64, String> {
    let full = if text.contains('T') { text.to_string() } else { format!("{text}T00:00:00") };
    NaiveDateTime::parse_from_str(&full, "%Y-%m-%dT%H:%M:%S")
        .map(|dt| wrap_to_u64(dt.and_utc().timestamp()))
        .map_err(|e| format!("invalid timestamp '{text}': {e}"))
}

fn read_block(file: &mut File, meta: &SeriesMetadata) -> Result<Timeseries, String> {
    let io = |e: io::Error| e.to_string();
    file.seek(SeekFrom::Start(meta.offset)).map_err(io)?;
    let mut header = [0u8; 6];
    file.read_exact(&mut header).map_err(io)?;
    let codec = u16::from_be_bytes([header[0], header[1]]);
    let length = u32::from_be_bytes([header[2], header[3], header[4], header[5]]);
    let mut data = vec![0u8; length as usize];
    file.read_exact(&mut data).map_err(io)?;

    // The bitstream holds signed Unix seconds; a Timeseries holds them wrapped.
    let decoder = GorillaCompressor::new(meta.timestep);
    let points: Vec<(u64, f64)> = match codec {
        CODEC_DOUBLE => decoder
            .decompress_double(&data)
            .map_err(io)?
            .into_iter()
            .map(|p| (wrap_to_u64(p.timestamp as i64), p.value))
            .collect(),
        CODEC_FLOAT => decoder
            .decompress_float(&data)
            .map_err(io)?
            .into_iter()
            .map(|p| (wrap_to_u64(p.timestamp as i64), p.value as f64))
            .collect(),
        other => return Err(format!("unsupported codec {other}")),
    };

    let mut timeseries = Timeseries::new(meta.timestep);
    timeseries.name = meta.series_name.clone();
    if let Some(&(first, _)) = points.first() {
        timeseries.start_timestamp = first;
    }
    timeseries.values.extend(points.iter().map(|&(_, value)| value));
    Ok(timeseries)
}

// ----- The old bitstream, decode only. Unchanged from the codec that wrote these files. -----

#[derive(Debug, Clone)]
struct TimeValueDouble {
    pub timestamp: u64,
    pub value: f64,
}

impl TimeValueDouble {
    fn new(timestamp: u64, value: f64) -> Self {
        Self { timestamp, value }
    }
}

#[derive(Debug, Clone)]
struct TimeValueFloat {
    pub timestamp: u64,
    pub value: f32,
}

impl TimeValueFloat {
    fn new(timestamp: u64, value: f32) -> Self {
        Self { timestamp, value }
    }
}


/// Bit reader for efficient bit-level operations
struct BitReader<'a> {
    data: &'a [u8],
    byte_index: usize,
    bit_index: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_index: 0,
            bit_index: 0,
        }
    }

    fn read_bit(&mut self) -> Option<bool> {
        if self.byte_index >= self.data.len() {
            return None;
        }

        let byte = self.data[self.byte_index];
        let bit = ((byte >> (7 - self.bit_index)) & 1) == 1;

        self.bit_index += 1;
        if self.bit_index == 8 {
            self.byte_index += 1;
            self.bit_index = 0;
        }

        Some(bit)
    }

    /// Read `num_bits` (MSB first), byte-at-a-time. Mirrors write_bits.
    fn read_bits(&mut self, num_bits: usize) -> Option<u64> {
        let mut value = 0u64;
        let mut remaining = num_bits;
        while remaining > 0 {
            if self.byte_index >= self.data.len() {
                return None;
            }
            let available = 8 - self.bit_index;
            let take = available.min(remaining);
            let byte = self.data[self.byte_index];
            let chunk = (byte >> (available - take)) as u64 & ((1u64 << take) - 1);
            value = (value << take) | chunk;
            self.bit_index += take;
            remaining -= take;
            if self.bit_index == 8 {
                self.byte_index += 1;
                self.bit_index = 0;
            }
        }
        Some(value)
    }
}

struct GorillaCompressor {
    #[allow(dead_code)]
    timestep: u64,
}

impl GorillaCompressor {
    fn new(timestep: u64) -> Self {
        Self { timestep }
    }

    /// Decompress double timeseries data
    fn decompress_double(&self, compressed: &[u8]) -> Result<Vec<TimeValueDouble>, io::Error> {
        if compressed.is_empty() {
            return Ok(Vec::new());
        }

        let mut reader = BitReader::new(compressed);
        let mut result = Vec::new();

        // Read header
        let timestep = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let count = reader.read_bits(32).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let first_timestamp = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let first_value_bits = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;

        let first_value = f64::from_bits(first_value_bits);
        result.push(TimeValueDouble::new(first_timestamp, first_value));

        let mut prev_timestamp = first_timestamp;
        let mut prev_value_bits = first_value_bits;
        let mut prev_delta = 0u64;

        // Read remaining data points (count - 1 since we already have the first)
        for _ in 1..count {
            let control_bit = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

            // Decompress timestamp
            let timestamp = if !control_bit {
                // Use signed arithmetic to handle negative timestamps
                let prev_signed = prev_timestamp as i64;
                let timestep_signed = timestep as i64;
                (prev_signed.wrapping_add(timestep_signed)) as u64
            } else {
                let delta_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;
                if !delta_control {
                    // Use signed arithmetic to handle negative timestamps
                    let prev_signed = prev_timestamp as i64;
                    let delta_signed = prev_delta as i64;
                    (prev_signed.wrapping_add(delta_signed)) as u64
                } else {
                    let delta_of_deltas = self.read_delta_of_deltas(&mut reader)?;
                    let new_delta_signed = (prev_delta as i64) + delta_of_deltas;
                    prev_delta = new_delta_signed as u64;

                    // Handle timestamp addition with signed arithmetic to avoid overflow
                    let prev_timestamp_signed = prev_timestamp as i64;
                    let delta_signed = prev_delta as i64;
                    let new_timestamp_signed = prev_timestamp_signed.wrapping_add(delta_signed);
                    new_timestamp_signed as u64
                }
            };

            // Decompress value
            let value_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

            let value = if !value_control {
                // Same value
                f64::from_bits(prev_value_bits)
            } else {
                let encoding_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

                if !encoding_control {
                    // Compressed XOR encoding
                    let leading_zeros = reader.read_bits(5).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as usize;
                    let meaningful_bits = reader.read_bits(6).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as usize;

                    if meaningful_bits == 0 {
                        f64::from_bits(prev_value_bits)
                    } else {
                        let meaningful_value = reader.read_bits(meaningful_bits).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))?;
                        let trailing_zeros = 64 - leading_zeros - meaningful_bits;
                        let xor = meaningful_value << trailing_zeros;
                        f64::from_bits(prev_value_bits ^ xor)
                    }
                } else {
                    // Full 64-bit value
                    let value_bits = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))?;
                    f64::from_bits(value_bits)
                }
            };

            result.push(TimeValueDouble::new(timestamp, value));
            prev_timestamp = timestamp;
            prev_value_bits = value.to_bits();
        }

        Ok(result)
    }

    /// Decompress float timeseries data
    fn decompress_float(&self, compressed: &[u8]) -> Result<Vec<TimeValueFloat>, io::Error> {
        if compressed.is_empty() {
            return Ok(Vec::new());
        }

        let mut reader = BitReader::new(compressed);
        let mut result = Vec::new();

        // Read header
        let timestep = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let count = reader.read_bits(32).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let first_timestamp = reader.read_bits(64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
        let first_value_bits = reader.read_bits(32).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))? as u32;

        let first_value = f32::from_bits(first_value_bits);
        result.push(TimeValueFloat::new(first_timestamp, first_value));

        let mut prev_timestamp = first_timestamp;
        let mut prev_value_bits = first_value_bits;
        let mut prev_delta = 0u64;

        // Read remaining data points (count - 1 since we already have the first)
        for _ in 1..count {
            let control_bit = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

            // Decompress timestamp (same logic as double)
            let timestamp = if !control_bit {
                // Use signed arithmetic to handle negative timestamps
                let prev_signed = prev_timestamp as i64;
                let timestep_signed = timestep as i64;
                (prev_signed.wrapping_add(timestep_signed)) as u64
            } else {
                let delta_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;
                if !delta_control {
                    // Use signed arithmetic to handle negative timestamps
                    let prev_signed = prev_timestamp as i64;
                    let delta_signed = prev_delta as i64;
                    (prev_signed.wrapping_add(delta_signed)) as u64
                } else {
                    let delta_of_deltas = self.read_delta_of_deltas(&mut reader)?;
                    let new_delta_signed = (prev_delta as i64) + delta_of_deltas;
                    prev_delta = new_delta_signed as u64;

                    // Handle timestamp addition with signed arithmetic to avoid overflow
                    let prev_timestamp_signed = prev_timestamp as i64;
                    let delta_signed = prev_delta as i64;
                    let new_timestamp_signed = prev_timestamp_signed.wrapping_add(delta_signed);
                    new_timestamp_signed as u64
                }
            };

            // Decompress value (adapted for float)
            let value_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

            let value = if !value_control {
                // Same value
                f32::from_bits(prev_value_bits)
            } else {
                let encoding_control = reader.read_bit().ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected end of data"))?;

                if !encoding_control {
                    // Compressed XOR encoding
                    let leading_zeros = reader.read_bits(5).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as usize;
                    let meaningful_bits = reader.read_bits(6).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as usize;

                    if meaningful_bits == 0 {
                        f32::from_bits(prev_value_bits)
                    } else {
                        let meaningful_value = reader.read_bits(meaningful_bits).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as u32;
                        let trailing_zeros = 32 - leading_zeros - meaningful_bits;
                        let xor = meaningful_value << trailing_zeros;
                        f32::from_bits(prev_value_bits ^ xor)
                    }
                } else {
                    // Full 32-bit value
                    let value_bits = reader.read_bits(32).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))? as u32;
                    f32::from_bits(value_bits)
                }
            };

            result.push(TimeValueFloat::new(timestamp, value));
            prev_timestamp = timestamp;
            prev_value_bits = value.to_bits();
        }

        Ok(result)
    }

    fn read_delta_of_deltas(&self, reader: &mut BitReader) -> Result<i64, io::Error> {
        let encoding_type = reader.read_bits(2).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid delta encoding"))?;

        match encoding_type {
            0 => {
                // 7-bit encoding
                let value = reader.read_bits(7).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid delta encoding"))?;
                Ok((value as i64) - 63)
            }
            1 => {
                // 9-bit encoding
                let value = reader.read_bits(9).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid delta encoding"))?;
                Ok((value as i64) - 255)
            }
            2 => {
                // 12-bit encoding
                let value = reader.read_bits(12).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid delta encoding"))?;
                Ok((value as i64) - 2047)
            }
            3 => {
                // 32-bit encoding. The encoder wrote the low 32 bits of a signed
                // delta-of-deltas (two's complement), so sign-extend on the way back.
                let value = reader.read_bits(32).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid delta encoding"))?;
                Ok(value as u32 as i32 as i64)
            }
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid encoding type")),
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tid::utils::wrap_to_i64;

    const DIR: &str = "./src/tests/example_data/oldpixie";
    const DAY: u64 = 86_400;
    const START_1890: i64 = -2_524_521_600;
    const START_2020: i64 = 1_577_836_800;

    // The fixtures were written by the last version of Kalix that wrote this
    // format. The values below are the ones it was given.

    #[test]
    fn a_pair_of_64_bit_series_reads_back_bit_for_bit() {
        let flow: Vec<f64> =
            (0..200).map(|i| if i % 4 == 0 { 0.0 } else { i as f64 * 0.37 + 1e-9 * i as f64 }).collect();
        let storage: Vec<f64> = (0..200).map(|i| 80_000.0 + (i % 7) as f64 * 1e-7).collect();
        let gaps: Vec<f64> = (0..200).map(|i| if i % 10 == 3 { f64::NAN } else { -(i as f64) }).collect();

        // Either half names the pair.
        for name in ["doubles.pxt", "doubles.pxb", "DOUBLES.PXT"] {
            if name == "DOUBLES.PXT" && !std::path::Path::new(&format!("{DIR}/{name}")).is_file() {
                continue; // a case-sensitive filesystem
            }
            let read = read_all_series(&format!("{DIR}/{name}")).unwrap();
            assert_eq!(read.len(), 3);
            for (series, (name, values)) in read.iter().zip([("flow", &flow), ("storage", &storage), ("gaps", &gaps)]) {
                assert_eq!(series.name, name);
                assert_eq!(series.step_size, DAY);
                assert_eq!(wrap_to_i64(series.start_timestamp), START_1890);
                let same = series.values.len() == values.len()
                    && series.values.iter().zip(values).all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same, "values of '{name}'");
            }
        }
    }

    #[test]
    fn a_32_bit_series_reads_back_at_32_bit_precision() {
        let read = read_all_series(&format!("{DIR}/floats.pxt")).unwrap();
        let expected: Vec<f64> = (0..100).map(|i| ((i % 9) as f64 * 0.1) as f32 as f64).collect();
        assert_eq!(read[0].name, "rain");
        assert_eq!(read[0].step_size, 3600);
        assert_eq!(wrap_to_i64(read[0].start_timestamp), START_2020);
        assert_eq!(read[0].values, expected);
    }

    #[test]
    fn a_single_value_and_an_empty_series_keep_their_unknown_step() {
        let read = read_all_series(&format!("{DIR}/one_row.pxt")).unwrap();
        assert_eq!((read[0].name.as_str(), read[0].step_size, &read[0].values), ("single", 0, &vec![1.5]));
        assert_eq!(wrap_to_i64(read[0].start_timestamp), START_2020);
        assert_eq!((read[1].name.as_str(), read[1].step_size, read[1].values.len()), ("empty", 0, 0));
    }

    #[test]
    fn each_series_keeps_its_own_step() {
        let read = read_all_series(&format!("{DIR}/mixed_steps.pxt")).unwrap();
        assert_eq!((read[0].step_size, &read[0].values), (DAY, &vec![1.0, 2.0, 3.0]));
        assert_eq!((read[1].step_size, &read[1].values), (3600, &vec![4.0, 5.0, 6.0]));
    }

    #[test]
    fn a_missing_half_is_named() {
        let dir = std::env::temp_dir().join(format!("kalix_oldpixie_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let index = dir.join("lonely.pxt");
        std::fs::copy(format!("{DIR}/doubles.pxt"), &index).unwrap();
        let message = read_all_series(index.to_str().unwrap()).err().expect("refused");
        assert!(message.contains("lonely.pxb"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_bitstream_fixture_shared_with_older_versions_decodes() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let data = STANDARD
            .decode("AAAAAAABUYAAAAAMAAAAAAAAAABAj0AAAAAAABIK4VK17mZmZmZmavwgAAAAFn9/Nbpujexc3/4AAAAAAAATAfgAehIEAz/9AQwEUSiOkA==")
            .unwrap();
        let timestamps: [u64; 12] = [0, 86400, 172800, 259200, 345600, 432000,
            518400, 604800, 1604800, 1691200, 1777600, 1864000];
        let value_bits: [u64; 12] = [
            0x408f400000000000, 0x408f400000000000, 0x406e000000000000,
            0x405599999999999a, 0x405599999999999b, 0x3fbf9add3746f62e,
            0x7ff8000000000000, 0x7ff0000000000000, 0x8000000000000000,
            0x4045000000000000, 0x4045000000000000, 0x407f400000000000,
        ];
        let points = GorillaCompressor::new(86400).decompress_double(&data).unwrap();
        assert_eq!(points.iter().map(|p| p.timestamp).collect::<Vec<_>>(), timestamps);
        assert_eq!(points.iter().map(|p| p.value.to_bits()).collect::<Vec<_>>(), value_bits);
    }
}
