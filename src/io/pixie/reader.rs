//! Reading Pixie files. [`PixieFile::open`] walks the records once and notes
//! where each series' blocks are. Values are read only when a series is asked
//! for, so one series can be taken from a large file without reading the rest.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

use super::{
    crc32, Codec, PixieError, CHUNK_FIXED_LEN, HEADER_LEN, MAGIC, MAX_CHUNK_STEPS,
    TABLE_ENTRY_LEN, TAG_CHUNK, TAG_DEFINE, VERSION,
};
use crate::tid::utils::{u64_to_date_string_for_step_size, wrap_to_u64};
use crate::timeseries::Timeseries;

/// Where one block is, and how to read it.
#[derive(Debug, Clone)]
struct BlockRef {
    offset: u64,
    length: u32,
    crc: u32,
    codec_id: u8,
    steps: u32,
}

/// One series of a Pixie file, as the records describe it.
#[derive(Debug, Clone)]
pub struct SeriesEntry {
    name: String,
    /// Timestamp of the first value, in seconds since 1970-01-01T00:00:00Z.
    /// `None` for an empty series.
    start: Option<i64>,
    len: usize,
    blocks: Vec<BlockRef>,
}

impl SeriesEntry {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Timestamp of the first value, or `None` if the series is empty.
    pub fn start(&self) -> Option<i64> {
        self.start
    }

    /// The number of values.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The timestamp one step after the last value, on a step of `step_size`
    /// seconds, or `None` if the series is empty. A chunk that extends the
    /// series starts here.
    pub fn end(&self, step_size: u64) -> Option<i64> {
        // Each chunk's end was checked to be a timestamp when the records were
        // walked, so the sum fits. The product alone may not fit 64 bits.
        self.start.map(|start| (start as i128 + self.len as i128 * step_size as i128) as i64)
    }

    /// Bytes the series' blocks take in the file.
    pub fn stored_bytes(&self) -> u64 {
        self.blocks.iter().map(|block| block.length as u64).sum()
    }

    #[cfg(test)]
    pub(super) fn blocks_for_test(&self) -> usize {
        self.blocks.len()
    }

    /// The codec ids the series' blocks use, each once, in order of first use.
    pub fn codec_ids(&self) -> Vec<u8> {
        let mut ids = Vec::new();
        for block in &self.blocks {
            if !ids.contains(&block.codec_id) {
                ids.push(block.codec_id);
            }
        }
        ids
    }
}

/// A Pixie file whose records have been walked.
#[derive(Debug)]
pub struct PixieFile {
    path: String,
    step_size: u64,
    series: Vec<SeriesEntry>,
    /// The length of the file when its records were walked.
    walked_len: u64,
    /// Where the last whole record ends. Less than `walked_len` if the file
    /// ends inside a record.
    whole_len: u64,
}

/// Reads the records of one file in order, tracking the offset for messages.
struct Walk<'a> {
    path: &'a str,
    reader: BufReader<File>,
    offset: u64,
    file_len: u64,
    /// Set when a record is found to run past the end of the file.
    ends_inside_a_record: bool,
}

impl Walk<'_> {
    fn invalid<T>(&self, at: u64, what: impl std::fmt::Display) -> Result<T, PixieError> {
        Err(PixieError::Format(format!("'{}' at byte {at}: {what}", self.path)))
    }

    fn ends_inside<T>(&mut self, record_start: u64) -> Result<T, PixieError> {
        self.ends_inside_a_record = true;
        self.invalid(record_start, "the file ends inside this record")
    }

    fn take(&mut self, buffer: &mut [u8], record_start: u64) -> Result<(), PixieError> {
        if self.offset + buffer.len() as u64 > self.file_len {
            return self.ends_inside(record_start);
        }
        self.reader
            .read_exact(buffer)
            .map_err(|e| PixieError::Io(format!("Reading '{}': {e}", self.path)))?;
        self.offset += buffer.len() as u64;
        Ok(())
    }

    fn take_vec(&mut self, len: u64, record_start: u64) -> Result<Vec<u8>, PixieError> {
        // Checked before allocating, so a damaged length cannot ask for more than the file holds.
        if self.offset + len > self.file_len {
            return self.ends_inside(record_start);
        }
        let mut buffer = vec![0u8; len as usize];
        self.take(&mut buffer, record_start)?;
        Ok(buffer)
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// Reads the record at `record_start` and adds what it holds to `series`.
/// Nothing is added to `series` for a record that the file ends inside.
fn read_record(
    walk: &mut Walk,
    series: &mut Vec<SeriesEntry>,
    step_size: u64,
    record_start: u64,
) -> Result<(), PixieError> {
    let file_len = walk.file_len;
    let mut tag = [0u8; 1];
    walk.take(&mut tag, record_start)?;
    match tag[0] {
        TAG_DEFINE => {
            let mut name_len = [0u8; 4];
            walk.take(&mut name_len, record_start)?;
            let name = walk.take_vec(u32::from_le_bytes(name_len) as u64, record_start)?;
            let mut crc = [0u8; 4];
            walk.take(&mut crc, record_start)?;
            if crc32(&[&tag, &name_len, &name]) != u32::from_le_bytes(crc) {
                return walk.invalid(record_start, "a define record's checksum does not match");
            }
            let Ok(name) = String::from_utf8(name) else {
                return walk.invalid(record_start, "a series name is not valid UTF-8");
            };
            series.push(SeriesEntry { name, start: None, len: 0, blocks: Vec::new() });
        }
        TAG_CHUNK => {
            let mut fixed = [0u8; CHUNK_FIXED_LEN];
            fixed[0] = tag[0];
            walk.take(&mut fixed[1..], record_start)?;
            let start = i64::from_le_bytes(fixed[1..9].try_into().unwrap());
            let steps = u32_at(&fixed, 9);
            let block_count = u32_at(&fixed, 13) as usize;
            // A series appears once at most, so the count is bounded by
            // the series defined. This also bounds the table read below.
            if block_count == 0 || block_count > series.len() {
                return walk.invalid(
                    record_start,
                    format!("a chunk has {block_count} blocks with {} series defined", series.len()),
                );
            }
            let table = walk.take_vec((block_count * TABLE_ENTRY_LEN) as u64, record_start)?;
            let mut crc = [0u8; 4];
            walk.take(&mut crc, record_start)?;
            if crc32(&[&fixed, &table]) != u32::from_le_bytes(crc) {
                return walk.invalid(record_start, "a chunk record's checksum does not match");
            }
            if steps == 0 || steps as usize > MAX_CHUNK_STEPS {
                return walk.invalid(
                    record_start,
                    format!("a chunk has {steps} steps, outside 1 to {MAX_CHUNK_STEPS}"),
                );
            }

            // The same limit the writer holds: the chunk's end is a timestamp.
            let end = start as i128 + steps as i128 * step_size as i128;
            if i64::try_from(end).is_err() {
                return walk.invalid(record_start, "a chunk ends beyond the range of a timestamp");
            }

            // The blocks follow the table. This is checked before the table is
            // taken up, so a chunk the file ends inside adds nothing to a series.
            let blocks_len: u64 = table.chunks_exact(TABLE_ENTRY_LEN).map(|entry| u32_at(entry, 5) as u64).sum();
            if walk.offset + blocks_len > file_len {
                return walk.ends_inside(record_start);
            }

            let mut block_offset = walk.offset;
            let mut previous: Option<usize> = None;
            for entry in table.chunks_exact(TABLE_ENTRY_LEN) {
                let number = u32_at(entry, 0) as usize;
                let length = u32_at(entry, 5);
                if previous.is_some_and(|p| number <= p) {
                    return walk.invalid(record_start, format!("series {number} is out of order in a chunk"));
                }
                previous = Some(number);
                let Some(one) = series.get_mut(number) else {
                    return walk.invalid(
                        record_start,
                        format!("a chunk refers to series {number}, which is not defined"),
                    );
                };
                match one.start {
                    None => one.start = Some(start),
                    Some(_) if step_size == 0 => {
                        return walk.invalid(
                            record_start,
                            format!("series '{}' has more than one value and the step size is unknown", one.name),
                        )
                    }
                    Some(first) => {
                        let expected = first as i128 + one.len as i128 * step_size as i128;
                        if expected != start as i128 {
                            return walk.invalid(
                                record_start,
                                format!("a chunk for series '{}' does not continue from the previous one", one.name),
                            );
                        }
                    }
                }
                if step_size == 0 && steps != 1 {
                    return walk.invalid(record_start, "a chunk has more than one step and the step size is unknown");
                }
                let too_short = Codec::from_id(entry[4])
                    .is_some_and(|codec| (length as usize) < codec.min_block_len(steps as usize));
                if too_short {
                    return walk.invalid(
                        record_start,
                        format!(
                            "a block of {length} bytes for series '{}' is too short to hold {steps} values",
                            one.name
                        ),
                    );
                }
                one.len += steps as usize;
                one.blocks.push(BlockRef {
                    offset: block_offset,
                    length,
                    crc: u32_at(entry, 9),
                    codec_id: entry[4],
                    steps,
                });
                block_offset += length as u64;
            }
            let path = walk.path;
            walk.reader
                .seek(SeekFrom::Start(block_offset))
                .map_err(|e| PixieError::Io(format!("Reading '{path}': {e}")))?;
            walk.offset = block_offset;
        }
        other => return walk.invalid(record_start, format!("unknown record tag {other}")),
    }
    Ok(())
}

impl PixieFile {
    /// Opens `path` and walks its records. No values are read.
    pub fn open(path: &str) -> Result<PixieFile, PixieError> {
        let open_error = |e: std::io::Error| PixieError::Io(format!("Failed to open file '{path}': {e}"));
        let file = File::open(path).map_err(open_error)?;
        let file_len = file.metadata().map_err(open_error)?.len();
        let mut walk = Walk { path, reader: BufReader::new(file), offset: 0, file_len, ends_inside_a_record: false };

        let mut header = [0u8; HEADER_LEN];
        if file_len < HEADER_LEN as u64 {
            return walk.invalid(0, "the file is too short to be a Pixie file");
        }
        walk.take(&mut header, 0)?;
        if header[..6] != MAGIC {
            return walk.invalid(0, "this is not a Pixie file");
        }
        let version = u16::from_le_bytes([header[6], header[7]]);
        if version != VERSION {
            return walk.invalid(
                6,
                format!("Pixie format version {version} is not known to this version of Kalix"),
            );
        }
        if crc32(&[&header[..16]]) != u32_at(&header, 16) {
            return walk.invalid(0, "the header's checksum does not match");
        }
        let step_size = u64::from_le_bytes(header[8..16].try_into().unwrap());

        let mut series: Vec<SeriesEntry> = Vec::new();
        // The records run to the end of the file. A file that stops after a
        // whole record is valid. A file that stops inside a record was cut
        // off while that record was being written: the whole records before
        // it are read, and the part record is noted and left out.
        let mut whole_len = walk.offset;
        while walk.offset < file_len {
            let record_start = walk.offset;
            match read_record(&mut walk, &mut series, step_size, record_start) {
                Ok(()) => whole_len = walk.offset,
                Err(_) if walk.ends_inside_a_record => break,
                Err(refusal) => return Err(refusal),
            }
        }
        Ok(PixieFile { path: path.to_string(), step_size, series, walked_len: file_len, whole_len })
    }

    /// The step size of every series in the file, in seconds. 0 means unknown.
    pub fn step_size(&self) -> u64 {
        self.step_size
    }

    /// The length the file had when its records were walked.
    pub(super) fn walked_len(&self) -> u64 {
        self.walked_len
    }

    /// Where the last whole record ends.
    #[cfg(test)]
    pub(super) fn whole_len(&self) -> u64 {
        self.whole_len
    }

    /// The bytes at the end of the file that are part of a record and were
    /// left out, or 0. A file has them when its writer was stopped while it
    /// was writing a record.
    pub fn incomplete_bytes(&self) -> u64 {
        self.walked_len - self.whole_len
    }

    /// For each series, the timestamp its next chunk must start at, or `None`
    /// while it is empty.
    pub(super) fn next_starts(&self) -> Vec<Option<i64>> {
        self.series.iter().map(|entry| entry.end(self.step_size)).collect()
    }

    /// The series, in the order they are defined.
    pub fn series(&self) -> &[SeriesEntry] {
        &self.series
    }

    /// Reads the series numbered `index`.
    pub fn read_series(&self, index: usize) -> Result<Timeseries, PixieError> {
        if index >= self.series.len() {
            return Err(PixieError::Format(format!(
                "'{}' has {} series, so it has no series {index}",
                self.path,
                self.series.len()
            )));
        }
        let mut file = self.open_for_values()?;
        self.read_from(&mut file, index)
    }

    /// Reads every series, in the order they are defined.
    pub fn read_all(&self) -> Result<Vec<Timeseries>, PixieError> {
        let mut file = self.open_for_values()?;
        (0..self.series.len()).map(|index| self.read_from(&mut file, index)).collect()
    }

    /// A table of the file's series, one per line: its number, the number of
    /// values, the first and last timestamps, the codecs its blocks use, the
    /// bytes they take in the file, and its name. This is what `kalix list` prints.
    pub fn listing(&self) -> String {
        let step = match self.step_size {
            0 => "unknown step".to_string(),
            seconds => format!("step {seconds} s"),
        };
        let mut text = format!("{}: {} series, {step}\n", self.path, self.series.len());
        if self.incomplete_bytes() > 0 {
            text.push_str(&format!(
                "The file ends inside a record. Its last {} bytes are part of that record and are not read.\n",
                self.incomplete_bytes()
            ));
        }
        let mut rows = vec![["series", "values", "start", "end", "codec", "bytes", "name"].map(String::from)];
        for (number, entry) in self.series.iter().enumerate() {
            let date = |timestamp: i64| u64_to_date_string_for_step_size(wrap_to_u64(timestamp), self.step_size);
            let (start, end) = match entry.start {
                Some(start) => {
                    // Summed in 128 bits, as `SeriesEntry::end` is.
                    let last = start as i128 + (entry.len as i128 - 1) * self.step_size as i128;
                    (date(start), date(last as i64))
                }
                None => ("-".to_string(), "-".to_string()),
            };
            let codecs: Vec<String> = entry
                .codec_ids()
                .into_iter()
                .map(|id| Codec::from_id(id).map_or(format!("codec {id}"), |codec| codec.name().to_string()))
                .collect();
            let codecs = if codecs.is_empty() { "-".to_string() } else { codecs.join("+") };
            rows.push([
                number.to_string(),
                entry.len.to_string(),
                start,
                end,
                codecs,
                entry.stored_bytes().to_string(),
                entry.name.clone(),
            ]);
        }
        // Every column but the name is padded to its widest cell. The name is last, unpadded.
        let width = |column: usize| rows.iter().map(|row| row[column].len()).max().unwrap_or(0);
        let widths: Vec<usize> = (0..6).map(width).collect();
        for row in &rows {
            for (cell, width) in row.iter().zip(&widths) {
                text.push_str(&format!("{cell:<width$}  "));
            }
            text.push_str(&row[6]);
            text.push('\n');
        }
        text
    }

    fn open_for_values(&self) -> Result<File, PixieError> {
        File::open(&self.path)
            .map_err(|e| PixieError::Io(format!("Failed to open file '{}': {e}", self.path)))
    }

    fn read_from(&self, file: &mut File, index: usize) -> Result<Timeseries, PixieError> {
        let entry = &self.series[index];
        let mut timeseries = Timeseries::new(self.step_size);
        timeseries.name = entry.name.clone();
        if let Some(start) = entry.start {
            timeseries.start_timestamp = wrap_to_u64(start);
        }
        // No space is reserved for the whole series here. Each block is checked
        // and decoded before the next, so a series only grows by values that a
        // block has been shown to hold.

        let io_error = |e: std::io::Error| PixieError::Io(format!("Reading '{}': {e}", self.path));
        let mut block = Vec::new();
        for at in &entry.blocks {
            let invalid = |what: String| {
                PixieError::Format(format!(
                    "'{}' at byte {}: series '{}': {what}",
                    self.path, at.offset, entry.name
                ))
            };
            block.resize(at.length as usize, 0);
            file.seek(SeekFrom::Start(at.offset)).map_err(io_error)?;
            file.read_exact(&mut block).map_err(io_error)?;
            if crc32(&[&block]) != at.crc {
                return Err(invalid("a block's checksum does not match".into()));
            }
            let codec = Codec::from_id(at.codec_id).ok_or_else(|| {
                invalid(format!(
                    "a block uses codec {}, which is not known to this version of Kalix",
                    at.codec_id
                ))
            })?;
            codec.decode(&block, at.steps as usize, &mut timeseries.values).map_err(invalid)?;
        }
        Ok(timeseries)
    }
}

/// Reads every series of the Pixie file at `path`.
pub fn read_all_series(path: &str) -> Result<Vec<Timeseries>, PixieError> {
    PixieFile::open(path)?.read_all()
}

/// Reads the first series named `name` from the Pixie file at `path`.
pub fn read_series(path: &str, name: &str) -> Result<Timeseries, PixieError> {
    let file = PixieFile::open(path)?;
    let index = file
        .series()
        .iter()
        .position(|entry| entry.name == name)
        .ok_or_else(|| PixieError::Format(format!("'{path}' has no series named '{name}'")))?;
    file.read_series(index)
}
