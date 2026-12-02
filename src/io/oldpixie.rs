//! Reading the old Pixie pair: a `.pxt` text index and a `.pxb` file of values.
//!
//! Kalix no longer reads or writes this format in a model run. The reader is
//! kept so that `kalix convert` can bring an old pair into a `.pxy` file
//! (`docs/pixie-format.md`). Nothing here writes.
//!
//! In a `.pxb` each series is one block: a 2-byte codec id, a 4-byte length and
//! the data, all big-endian. The data is a bitstream that carries its own
//! timestep, count and timestamps, with values at 64 or 32 bits.

use crate::tid::utils::{u64_to_date_string_for_step_size, wrap_to_u64};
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

/// The path the pair's two files share: `path` without its `.pxt` or `.pxb`.
/// A path that names neither is returned whole.
fn base_of(path: &str) -> &str {
    if is_old_pixie_path(path) { &path[..path.len() - 4] } else { path }
}

/// The message for an old pair named where it is not read: anywhere but `kalix convert`.
pub fn read_refusal(path: &str) -> String {
    let base = base_of(path);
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
    let base = base_of(path);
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
        // The start and end are checked so a damaged index is refused. The
        // series takes its times from the timestamps stored with its values.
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
    // Checked before allocating, so a damaged length cannot ask for more than the file holds.
    let file_len = file.metadata().map_err(io)?.len();
    if meta.offset + 6 + length as u64 > file_len {
        return Err(format!("its block of {length} bytes at byte {} runs past the end of the file", meta.offset));
    }
    let mut data = vec![0u8; length as usize];
    file.read_exact(&mut data).map_err(io)?;

    // The bitstream holds a timestamp, in signed Unix seconds, for every value.
    let decoder = GorillaCompressor::new(meta.timestep);
    let points: Vec<(i64, f64)> = match codec {
        CODEC_DOUBLE => decoder
            .decompress_double(&data)
            .map_err(io)?
            .into_iter()
            .map(|p| (p.timestamp as i64, p.value))
            .collect(),
        CODEC_FLOAT => decoder
            .decompress_float(&data)
            .map_err(io)?
            .into_iter()
            .map(|p| (p.timestamp as i64, p.value as f64))
            .collect(),
        other => return Err(format!("unsupported codec {other}")),
    };

    let mut timeseries = Timeseries::new(meta.timestep);
    timeseries.name = meta.series_name.clone();
    if let Some(&(first, _)) = points.first() {
        timeseries.start_timestamp = wrap_to_u64(first);
    }
    timeseries.values = on_grid(&points, meta.timestep)?;
    Ok(timeseries)
}

/// A series may grow to this many values when its gaps are filled, or to
/// `MAX_GROWTH` times its values if that is more. A damaged timestamp could
/// otherwise ask for a grid of any length.
const MAX_FILLED_VALUES: i128 = 5_000_000;
const MAX_GROWTH: i128 = 8;

/// Puts timestamped values on the regular grid a `Timeseries` holds: one value
/// per `step` seconds from the first timestamp.
///
/// The old format stored a timestamp with every value, so a series could skip
/// timesteps or sit off any grid. A skipped timestep becomes NaN here. A value
/// that is not a whole number of steps after the first, or not later than the
/// one before it, is refused: placing it on the grid would move it in time.
fn on_grid(points: &[(i64, f64)], step: u64) -> Result<Vec<f64>, String> {
    let Some(&(first, _)) = points.first() else {
        return Ok(Vec::new());
    };
    if points.len() > 1 && step == 0 {
        return Err(format!("it has {} values and a timestep of 0", points.len()));
    }
    let date = |t: i64| u64_to_date_string_for_step_size(wrap_to_u64(t), step);
    let limit = MAX_FILLED_VALUES.max(MAX_GROWTH * points.len() as i128);
    let mut values: Vec<f64> = Vec::with_capacity(points.len());
    for &(timestamp, value) in points {
        let after_first = timestamp as i128 - first as i128;
        let slot = if step == 0 { 0 } else { after_first / step as i128 };
        if after_first < 0 || (step != 0 && after_first % step as i128 != 0) {
            return Err(format!(
                "its value at {} is not on the {step}s timestep that starts at {}",
                date(timestamp),
                date(first)
            ));
        }
        if slot < values.len() as i128 {
            return Err(format!("its value at {} is not later than the value before it", date(timestamp)));
        }
        if slot >= limit {
            return Err(format!(
                "its value at {} is more than {limit} timesteps after its first, which is too \
                 many gaps to fill",
                date(timestamp)
            ));
        }
        values.resize(slot as usize, f64::NAN);
        values.push(value);
    }
    Ok(values)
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
                        // A damaged block can declare more bits than a value has.
                        let trailing_zeros = 64usize
                            .checked_sub(leading_zeros + meaningful_bits)
                            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))?;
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
                        // A damaged block can declare more bits than a value has.
                        let trailing_zeros = 32usize
                            .checked_sub(leading_zeros + meaningful_bits)
                            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid value encoding"))?;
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

    /// Builds an old 64-bit block's bitstream by hand, with every timestamp
    /// and value written in its longest form.
    fn old_stream(timestep: u64, points: &[(i64, f64)]) -> Vec<u8> {
        let mut bits: Vec<bool> = Vec::new();
        let mut push = |value: u64, count: u32| {
            for i in (0..count).rev() {
                bits.push((value >> i) & 1 == 1);
            }
        };
        push(timestep, 64);
        push(points.len() as u64, 32);
        push(points[0].0 as u64, 64);
        push(points[0].1.to_bits(), 64);
        let mut previous_delta = 0i64;
        for pair in points.windows(2) {
            let delta = pair[1].0 - pair[0].0;
            // `11`, then `11` for a 32-bit change in the delta.
            push(0b1111, 4);
            push((delta - previous_delta) as u32 as u64, 32);
            previous_delta = delta;
            // `11`, then the value's 64 bits.
            push(0b11, 2);
            push(pair[1].1.to_bits(), 64);
        }
        bits.chunks(8)
            .map(|byte| byte.iter().enumerate().fold(0u8, |acc, (i, &bit)| acc | (bit as u8) << (7 - i)))
            .collect()
    }

    fn decode_on_grid(timestep: u64, points: &[(i64, f64)]) -> Result<Vec<f64>, String> {
        let decoded = GorillaCompressor::new(timestep)
            .decompress_double(&old_stream(timestep, points))
            .expect("the hand-built stream decodes");
        let read: Vec<(i64, f64)> = decoded.iter().map(|p| (p.timestamp as i64, p.value)).collect();
        assert_eq!(read, points, "the stream holds the points it was built from");
        on_grid(&read, timestep)
    }

    #[test]
    fn skipped_timesteps_become_nan_and_no_value_moves() {
        let day = DAY as i64;
        // Days 0, 1, 2, then 13 and 14: ten days were never written.
        let points: Vec<(i64, f64)> =
            [0, 1, 2, 13, 14].iter().map(|&d| (START_1890 + d * day, d as f64)).collect();
        let values = decode_on_grid(DAY, &points).unwrap();
        assert_eq!(values.len(), 15);
        for (day_number, value) in values.iter().enumerate() {
            match day_number {
                0..=2 | 13 | 14 => assert_eq!(*value, day_number as f64),
                _ => assert!(value.is_nan(), "day {day_number} was never written"),
            }
        }
    }

    #[test]
    fn a_value_off_the_grid_or_out_of_order_is_refused() {
        let day = DAY as i64;
        let off = decode_on_grid(DAY, &[(START_2020, 1.0), (START_2020 + day, 2.0), (START_2020 + 2 * day + 600, 3.0)])
            .unwrap_err();
        assert!(off.contains("is not on the 86400s timestep") && off.contains("2020-01-03"), "{off}");

        let twice = decode_on_grid(DAY, &[(START_2020, 1.0), (START_2020 + day, 2.0), (START_2020 + day, 3.0)])
            .unwrap_err();
        assert!(twice.contains("not later than the value before it"), "{twice}");

        let back = decode_on_grid(DAY, &[(START_2020, 1.0), (START_2020 - day, 2.0)]).unwrap_err();
        assert!(back.contains("is not on the 86400s timestep"), "{back}");

        let no_step = decode_on_grid(0, &[(START_2020, 1.0), (START_2020 + day, 2.0)]).unwrap_err();
        assert!(no_step.contains("timestep of 0"), "{no_step}");

        let far = decode_on_grid(1, &[(0, 1.0), (1 << 30, 2.0)]).unwrap_err();
        assert!(far.contains("timesteps after its first"), "{far}");
    }

    #[test]
    fn a_damaged_block_is_refused_without_panicking() {
        // A value window of 63 bits below 31 leading zeros: more than 64 bits.
        // First value, then timestamp bit `0`, value bits `1`, `0`, lead 31, length 63.
        let mut stream = old_stream(DAY, &[(0, 1.0)]);
        stream[11] = 2; // the count field: two points
        stream.extend_from_slice(&[0b0101_1111, 0b1111_1100, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(GorillaCompressor::new(DAY).decompress_double(&stream).is_err());

        // An index whose offset points at a block longer than the file.
        let dir = std::env::temp_dir().join(format!("kalix_oldpixie_len_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(format!("{DIR}/one_row.pxt"), dir.join("cut.pxt")).unwrap();
        let mut values = std::fs::read(format!("{DIR}/one_row.pxb")).unwrap();
        values[2..6].copy_from_slice(&u32::MAX.to_be_bytes());
        std::fs::write(dir.join("cut.pxb"), values).unwrap();
        let message = read_all_series(dir.join("cut.pxt").to_str().unwrap()).err().expect("refused");
        assert!(message.contains("runs past the end of the file"), "{message}");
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
