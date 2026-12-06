//! Writing Pixie files. [`PixieWriter`] writes record by record, so a caller
//! can append chunks as values become available. [`write_file`] writes whole
//! series in one call, and [`append_file`] adds whole series to a file that
//! exists.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Seek, SeekFrom, Write};

use super::{
    crc32, Codec, PixieError, PixieFile, SeriesEntry, MAGIC, MAX_CHUNK_STEPS, TABLE_ENTRY_LEN, TAG_CHUNK,
    TAG_DEFINE, VERSION,
};
use crate::tid::utils::{u64_to_date_string_for_step_size, wrap_to_i64, wrap_to_u64};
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

    /// Continues the file that `file` was walked from. `out` must be at the
    /// end of that file. No header is written, and the series the file holds
    /// keep their numbers and continue from where they end.
    pub fn resume(out: W, file: &PixieFile) -> Self {
        PixieWriter {
            out,
            step_size: file.step_size(),
            next_start: file.next_starts(),
            blocks: Vec::new(),
        }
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

    /// Sends what was written so far to the output, which stays open.
    pub fn flush(&mut self) -> Result<(), PixieError> {
        self.out.flush().map_err(io_error)
    }

    /// Flushes what was written and returns the output. The file needs no
    /// closing record, because it is valid after any whole record. The
    /// caller reports whether everything was written.
    pub fn finish(mut self) -> Result<W, PixieError> {
        self.out.flush().map_err(io_error)?;
        Ok(self.out)
    }
}

/// Writes `series` to a new Pixie file at `path`, replacing any file there.
///
/// Every series must have the same step size. Series that share a start and a
/// length are written side by side in the same chunks. Error messages do not
/// name `path`; the caller knows which file it asked for.
pub fn write_file(path: &str, series: &[&Timeseries], codec: Codec) -> Result<(), PixieError> {
    write_file_in_chunks_of(path, series, codec, TARGET_CHUNK_BYTES)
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
    let mut numbers = Vec::with_capacity(series.len());
    for one in series {
        numbers.push(writer.define(&one.name)?);
    }
    write_chunks(&mut writer, series, &numbers, codec, target_chunk_bytes)?;
    writer.finish()?;
    Ok(())
}

/// Writes the values of `series` as chunks. `numbers` gives each one's series
/// number in the file.
///
/// Series that share a start and a length go in the same chunks. Groups are
/// written in the order their first series appears.
fn write_chunks<W: Write>(
    writer: &mut PixieWriter<W>,
    series: &[&Timeseries],
    numbers: &[u32],
    codec: Codec,
    target_chunk_bytes: usize,
) -> Result<(), PixieError> {
    let mut written = vec![false; series.len()];
    for first in 0..series.len() {
        if written[first] || series[first].values.is_empty() {
            continue;
        }
        let (start, len) = (series[first].start_timestamp, series[first].values.len());
        let mut group: Vec<usize> = (first..series.len())
            .filter(|&i| series[i].start_timestamp == start && series[i].values.len() == len)
            .collect();
        // A chunk lists its series in increasing order of their numbers.
        group.sort_by_key(|&i| numbers[i]);
        let chunk_steps = (target_chunk_bytes / (8 * group.len()))
            .clamp(MIN_CHUNK_STEPS, MAX_CHUNK_STEPS);
        let start = wrap_to_i64(start);
        let mut from = 0;
        while from < len {
            let to = (from + chunk_steps).min(len);
            let blocks: Vec<(u32, &[f64])> =
                group.iter().map(|&i| (numbers[i], &series[i].values[from..to])).collect();
            let chunk_start: i64 = (start as i128 + from as i128 * writer.step_size as i128)
                .try_into()
                .map_err(|_| PixieError::Format("cannot write chunk: its start is beyond the range of a timestamp".into()))?;
            writer.write_chunk(chunk_start, &blocks, codec)?;
            from = to;
        }
        for i in group {
            written[i] = true;
        }
    }
    Ok(())
}

/// Adds `series` to the Pixie file at `path`. If there is no file at `path`,
/// one is written, and it takes its step from the first series that shows one.
///
/// A series whose name the file holds extends that series, and its values
/// must start at the step after the last one the file holds. A series whose
/// name the file does not hold is added as a new series. Nothing the file
/// holds is replaced: values that would overlap what is there are refused,
/// and so are values that would leave a gap.
///
/// Every series must be on the file's step. A series of one value with no
/// step size of its own takes the file's.
///
/// The names, steps and dates are checked before a byte is written. If the
/// write then fails, the file is cut back to the length it had, and a file
/// that was not there is removed.
///
/// A file that ends inside a record is refused. Records written after the
/// part record could not be reached, and cutting it off would remove bytes
/// that a damaged length can make look like a part record when they are not.
pub fn append_file(path: &str, series: &[&Timeseries], codec: Codec) -> Result<(), PixieError> {
    if matches!(std::fs::metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        let step = series.iter().find(|one| shows_a_step(one)).map_or(0, |one| one.step_size);
        let numbers = numbers_to_append(step, &[], series)?;
        // A file of no values would have no step size, and could not take any later.
        if series.iter().all(|one| one.values.is_empty()) {
            return Err(PixieError::Format(
                "cannot append: there is no file, and no values to start one with".into(),
            ));
        }
        let out = OpenOptions::new().write(true).create_new(true).open(path).map_err(io_error)?;
        let written = PixieWriter::new(BufWriter::new(out), step)
            .and_then(|writer| append_records(writer, series, numbers, codec));
        if written.is_err() {
            let _ = std::fs::remove_file(path);
        }
        return written;
    }
    let file = PixieFile::open(path)?;
    if file.incomplete_bytes() > 0 {
        return Err(PixieError::Format(format!(
            "cannot append: the file ends inside a record, and its last {} bytes are part of that record. \
             Write the file again from what it holds, which kalix convert does, and append to that",
            file.incomplete_bytes()
        )));
    }
    let numbers = numbers_to_append(file.step_size(), file.series(), series)?;

    let mut out = OpenOptions::new().write(true).open(path).map_err(io_error)?;
    let original_len = out.seek(SeekFrom::End(0)).map_err(io_error)?;
    // Nothing locks the file. If it changed since it was walked, what was
    // learned of its series no longer holds.
    if original_len != file.walked_len() {
        return Err(PixieError::Io(
            "the file changed while it was being read, so nothing was appended. \
             Only one writer can append to a Pixie file at a time"
                .into(),
        ));
    }
    let to_cut_back = out.try_clone().map_err(io_error)?;
    let writer = PixieWriter::resume(BufWriter::new(out), &file);
    let appended = append_records(writer, series, numbers, codec);
    if appended.is_err() {
        let _ = to_cut_back.set_len(original_len);
    }
    appended
}

/// Defines the series that have no number yet, then writes every series' values.
fn append_records(
    mut writer: PixieWriter<BufWriter<File>>,
    series: &[&Timeseries],
    numbers: Vec<Option<u32>>,
    codec: Codec,
) -> Result<(), PixieError> {
    let mut defined = Vec::with_capacity(series.len());
    for (one, number) in series.iter().zip(numbers) {
        defined.push(match number {
            Some(number) => number,
            None => writer.define(&one.name)?,
        });
    }
    write_chunks(&mut writer, series, &defined, codec, TARGET_CHUNK_BYTES)?;
    writer.finish()?;
    Ok(())
}

/// One value shows no step, so a series of one value with no step size can go
/// on any step.
fn shows_a_step(one: &Timeseries) -> bool {
    one.step_size != 0 || one.values.len() > 1
}

/// For each of `series`, the number of the series it extends in a file that
/// holds `held` on `step` seconds, or `None` if the file has no series of
/// that name. Refuses anything that cannot be appended.
fn numbers_to_append(
    step: u64,
    held: &[SeriesEntry],
    series: &[&Timeseries],
) -> Result<Vec<Option<u32>>, PixieError> {
    // A series in a file with no step size cannot be extended, so the
    // refusals on such a file say how to get one that can.
    let refuse = |what: String| -> Result<Vec<Option<u32>>, PixieError> {
        let way_out = if step == 0 && !held.is_empty() {
            ". A file has no step size when it is written from one value at most for each series. \
             Write it again from two or more values to give it one"
        } else {
            ""
        };
        Err(PixieError::Format(format!("cannot append: {what}{way_out}")))
    };
    let step_text = |step: u64| match step {
        0 => "an unknown step size".to_string(),
        seconds => format!("a step of {seconds}s"),
    };
    let date = |timestamp: i64| u64_to_date_string_for_step_size(wrap_to_u64(timestamp), step);

    // For each name the file holds, the first series of that name and whether there is another.
    let mut by_name: HashMap<&str, (usize, bool)> = HashMap::with_capacity(held.len());
    for (number, entry) in held.iter().enumerate() {
        by_name.entry(entry.name()).and_modify(|found| found.1 = true).or_insert((number, false));
    }
    let mut given: HashSet<&str> = HashSet::with_capacity(series.len());

    let mut numbers = Vec::with_capacity(series.len());
    for one in series {
        if !given.insert(one.name.as_str()) {
            return refuse(format!("series '{}' is given twice", one.name));
        }
        if one.step_size != step && shows_a_step(one) {
            return refuse(format!(
                "the file has {}, and series '{}' has {}",
                step_text(step),
                one.name,
                step_text(one.step_size)
            ));
        }
        if step == 0 && one.values.len() > 1 {
            return refuse(format!(
                "series '{}' has {} values, and the file has an unknown step size",
                one.name,
                one.values.len()
            ));
        }

        // The step after the last value must be a timestamp, as a chunk's end must.
        let start = wrap_to_i64(one.start_timestamp);
        if i64::try_from(start as i128 + one.values.len() as i128 * step as i128).is_err() {
            return refuse(format!("series '{}' ends beyond the range of a timestamp", one.name));
        }
        let Some(&(number, twice)) = by_name.get(one.name.as_str()) else {
            numbers.push(None);
            continue;
        };
        let entry = &held[number];
        if twice {
            return refuse(format!(
                "the file has more than one series named '{}', so the one to extend is not known",
                one.name
            ));
        }
        if let (Some(end), false) = (entry.end(step), one.values.is_empty()) {
            if step == 0 {
                return refuse(format!(
                    "series '{}' already has a value, and the file has an unknown step size",
                    one.name
                ));
            }
            // `end` is the step after the last value, so the last value is one step before it.
            let last = date((end as i128 - step as i128) as i64);
            if start < end {
                return refuse(format!(
                    "series '{}' has values to {last} and the values to append start at {}. \
                     A Pixie file is only extended, and no value in it is replaced",
                    one.name,
                    date(start)
                ));
            }
            if start > end {
                return refuse(format!(
                    "series '{}' has values to {last} and the values to append start at {}, \
                     which leaves a gap. They must start at {}",
                    one.name,
                    date(start),
                    date(end)
                ));
            }
        }
        numbers.push(Some(number as u32));
    }
    Ok(numbers)
}
