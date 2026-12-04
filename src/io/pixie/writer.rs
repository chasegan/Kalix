//! Writing Pixie files. [`PixieWriter`] writes record by record, so a caller
//! can append chunks as values become available. [`write_file`] writes whole
//! series in one call.

use std::fs::File;
use std::io::{BufWriter, Write};

use super::{
    crc32, Codec, PixieError, MAGIC, MAX_CHUNK_STEPS, TABLE_ENTRY_LEN, TAG_CHUNK, TAG_DEFINE,
    VERSION,
};
use crate::tid::utils::wrap_to_i64;
use crate::timeseries::Timeseries;

/// The uncompressed size [`write_file`] aims to keep a chunk under, so that
/// writing a large result does not hold all of its blocks in memory at once.
const TARGET_CHUNK_BYTES: usize = 128 << 20;
/// [`write_file`] does not cut chunks shorter than this to meet the target.
const MIN_CHUNK_STEPS: usize = 4096;

fn io_error(error: std::io::Error) -> PixieError {
    PixieError::Io(error.to_string())
}

/// Writes one Pixie file: the header on creation, then `define` and `chunk`
/// records as they are given. [`finish`](Self::finish) flushes what was written.
pub struct PixieWriter<W: Write> {
    out: W,
    step_size: u64,
    /// For each defined series, the timestamp its next chunk must start at.
    /// `None` while the series is empty.
    next_start: Vec<Option<i64>>,
    /// Reused for each chunk's blocks.
    blocks: Vec<u8>,
}

impl<W: Write> PixieWriter<W> {
    /// Starts a file for series on `step_size` seconds. A step size of 0 means
    /// the step is unknown, and each series may then hold one value at most.
    pub fn new(mut out: W, step_size: u64) -> Result<Self, PixieError> {
        let mut header = Vec::with_capacity(super::HEADER_LEN);
        header.extend_from_slice(&MAGIC);
        header.extend_from_slice(&VERSION.to_le_bytes());
        header.extend_from_slice(&step_size.to_le_bytes());
        header.extend_from_slice(&crc32(&[&header]).to_le_bytes());
        out.write_all(&header).map_err(io_error)?;
        Ok(PixieWriter { out, step_size, next_start: Vec::new(), blocks: Vec::new() })
    }

    /// Adds a series and returns its number.
    pub fn define(&mut self, name: &str) -> Result<u32, PixieError> {
        let number = u32::try_from(self.next_start.len())
            .map_err(|_| PixieError::Format("a Pixie file holds at most 2^32 series".into()))?;
        let name_len = u32::try_from(name.len()).map_err(|_| {
            PixieError::Format(format!("series name of {} bytes is too long", name.len()))
        })?;
        let mut record = Vec::with_capacity(5 + name.len() + 4);
        record.push(TAG_DEFINE);
        record.extend_from_slice(&name_len.to_le_bytes());
        record.extend_from_slice(name.as_bytes());
        record.extend_from_slice(&crc32(&[&record]).to_le_bytes());
        self.out.write_all(&record).map_err(io_error)?;
        self.next_start.push(None);
        Ok(number)
    }

    /// Writes one chunk: the same run of steps, starting at `start`, for each
    /// series in `blocks`. `start` is in seconds since 1970-01-01T00:00:00Z.
    ///
    /// `blocks` pairs a series number with its values. The series are in
    /// increasing order, the value slices have one length, and each series
    /// continues from where its previous chunk ended.
    pub fn write_chunk(
        &mut self,
        start: i64,
        blocks: &[(u32, &[f64])],
        codec: Codec,
    ) -> Result<(), PixieError> {
        fn invalid<T>(what: String) -> Result<T, PixieError> {
            Err(PixieError::Format(format!("cannot write chunk: {what}")))
        }
        let Some(&(_, first)) = blocks.first() else {
            return invalid("it holds no series".into());
        };
        let steps = first.len();
        if steps == 0 || steps > MAX_CHUNK_STEPS {
            return invalid(format!("{steps} steps is outside 1 to {MAX_CHUNK_STEPS}"));
        }
        let end: i64 = (self.step_size as i128 * steps as i128 + start as i128)
            .try_into()
            .or_else(|_| invalid("its end is beyond the range of a timestamp".into()))?;

        let mut previous: Option<u32> = None;
        for &(series, values) in blocks {
            if values.len() != steps {
                return invalid(format!(
                    "series {series} has {} values where the chunk has {steps} steps",
                    values.len()
                ));
            }
            if previous.is_some_and(|p| series <= p) {
                return invalid(format!("series {series} is out of order"));
            }
            previous = Some(series);
            match self.next_start.get(series as usize) {
                None => return invalid(format!("series {series} is not defined")),
                Some(Some(_)) if self.step_size == 0 => {
                    return invalid(format!(
                        "series {series} already has a value, and the step size is unknown"
                    ))
                }
                Some(&Some(expected)) if expected != start => {
                    return invalid(format!(
                        "series {series} continues at {expected}, not at {start}"
                    ))
                }
                Some(_) => {}
            }
        }
        if self.step_size == 0 && steps != 1 {
            return invalid(format!("{steps} steps with an unknown step size"));
        }

        // Header and block table first, which need each block's length and
        // checksum, so the blocks are encoded before anything is written.
        self.blocks.clear();
        let mut record = Vec::with_capacity(17 + blocks.len() * TABLE_ENTRY_LEN + 4);
        record.push(TAG_CHUNK);
        record.extend_from_slice(&start.to_le_bytes());
        record.extend_from_slice(&(steps as u32).to_le_bytes());
        record.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
        for &(series, values) in blocks {
            let from = self.blocks.len();
            codec.encode(values, &mut self.blocks);
            let block = &self.blocks[from..];
            let length = u32::try_from(block.len())
                .or_else(|_| invalid(format!("the block for series {series} exceeds 4 GB")))?;
            record.extend_from_slice(&series.to_le_bytes());
            record.push(codec.id());
            record.extend_from_slice(&length.to_le_bytes());
            record.extend_from_slice(&crc32(&[block]).to_le_bytes());
        }
        record.extend_from_slice(&crc32(&[&record]).to_le_bytes());

        self.out.write_all(&record).map_err(io_error)?;
        self.out.write_all(&self.blocks).map_err(io_error)?;
        for &(series, _) in blocks {
            self.next_start[series as usize] = Some(end);
        }
        Ok(())
    }

    /// Flushes what was written and returns the output. The file needs no
    /// closing record, because it is valid after any whole record. The
    /// caller reports whether everything was written.
    pub fn finish(mut self) -> Result<W, PixieError> {
        self.out.flush().map_err(io_error)?;
        Ok(self.out)
    }
}

/// Suffix of the sibling file that [`write_file`] writes before renaming it
/// into place.
pub(crate) const STAGING_SUFFIX: &str = ".kalix_tmp";

/// Writes `series` to a new Pixie file at `path`, replacing any file there.
///
/// Every series must have the same step size. Series that share a start and a
/// length are written side by side in the same chunks. Error messages do not
/// name `path`; the caller knows which file it asked for.
///
/// The file is written beside `path` and renamed into place when it is whole.
/// A Pixie file has no closing record and is valid after any whole record, so
/// a write that failed part-way would otherwise leave a shorter file that
/// reads without error. With the rename, a file under `path` is either the
/// one that was there before or all of the new one.
pub fn write_file(path: &str, series: &[&Timeseries], codec: Codec) -> Result<(), PixieError> {
    let staging = format!("{path}{STAGING_SUFFIX}");
    let written = write_file_in_chunks_of(&staging, series, codec, TARGET_CHUNK_BYTES)
        .and_then(|()| std::fs::rename(&staging, path).map_err(io_error));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    written
}

/// [`write_file`], with the chunk size target given so tests can ask for small chunks.
pub(super) fn write_file_in_chunks_of(
    path: &str,
    series: &[&Timeseries],
    codec: Codec,
    target_chunk_bytes: usize,
) -> Result<(), PixieError> {
    let step_size = series.first().map_or(0, |first| first.step_size);
    if let Some(other) = series.iter().find(|s| s.step_size != step_size) {
        return Err(PixieError::Format(format!(
            "a Pixie file has one step size, but series '{}' has a step of {}s and series '{}' \
             has a step of {step_size}s",
            other.name, other.step_size, series[0].name
        )));
    }
    if let Some(long) = series.iter().find(|s| step_size == 0 && s.values.len() > 1) {
        return Err(PixieError::Format(format!(
            "series '{}' has {} values and no step size",
            long.name,
            long.values.len()
        )));
    }

    let file = File::create(path).map_err(io_error)?;
    let mut writer = PixieWriter::new(BufWriter::new(file), step_size)?;
    for one in series {
        writer.define(&one.name)?;
    }

    // Series that share a start and a length go in the same chunks. Groups are
    // written in the order their first series appears.
    let mut written = vec![false; series.len()];
    for first in 0..series.len() {
        if written[first] || series[first].values.is_empty() {
            continue;
        }
        let (start, len) = (series[first].start_timestamp, series[first].values.len());
        let group: Vec<usize> = (first..series.len())
            .filter(|&i| series[i].start_timestamp == start && series[i].values.len() == len)
            .collect();
        let chunk_steps = (target_chunk_bytes / (8 * group.len()))
            .clamp(MIN_CHUNK_STEPS, MAX_CHUNK_STEPS);
        let mut from = 0;
        while from < len {
            let to = (from + chunk_steps).min(len);
            let blocks: Vec<(u32, &[f64])> =
                group.iter().map(|&i| (i as u32, &series[i].values[from..to])).collect();
            let chunk_start = wrap_to_i64(series[first].timestamp_at(from));
            writer.write_chunk(chunk_start, &blocks, codec)?;
            from = to;
        }
        for i in group {
            written[i] = true;
        }
    }
    writer.finish()?;
    Ok(())
}
