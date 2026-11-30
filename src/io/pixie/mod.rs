//! The Pixie file format (`.pxy`): timeseries of 64-bit values on one regular
//! timestep, in a single binary file. The byte-level reference is
//! `docs/pixie-format.md`.
//!
//! A file is a header and then a sequence of records. `define` records name
//! the series, `chunk` records hold their values in blocks, and an `end`
//! record closes the file. A reader walks the records and needs no index.

mod codec;
mod lz4;
mod px1;
mod reader;
mod writer;

pub use codec::Codec;
pub use reader::{read_all_series, read_series, PixieFile, SeriesEntry};
pub use writer::{write_file, PixieWriter};

use crate::io::error::KalixIoError;

/// The extension that names a Pixie file, lowercase with its dot.
pub const EXTENSION: &str = ".pxy";

/// True if `path` is named as a Pixie file. The test ignores case.
pub fn is_pixie_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(EXTENSION)
}

const MAGIC: [u8; 6] = *b"PIXIE\0";
const VERSION: u16 = 1;
const HEADER_LEN: usize = 20;

const TAG_DEFINE: u8 = 1;
const TAG_CHUNK: u8 = 2;
const TAG_END: u8 = 3;

/// Bytes of a chunk record before its block table: tag, start, step count, block count.
const CHUNK_FIXED_LEN: usize = 17;
/// Bytes of one block table entry: series number, codec id, length, CRC-32.
const TABLE_ENTRY_LEN: usize = 13;
/// Bytes of an end record: tag, series count, CRC-32.
const END_LEN: usize = 9;

/// The most steps one chunk may hold. It bounds what a reader allocates for a block.
pub const MAX_CHUNK_STEPS: usize = 1 << 24;

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize()
}

/// Why a Pixie file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum PixieError {
    /// The filesystem refused.
    #[error("{0}")]
    Io(String),
    /// The content is not a valid Pixie file, or what was asked cannot be written as one.
    #[error("{0}")]
    Format(String),
}

impl From<PixieError> for KalixIoError {
    fn from(error: PixieError) -> Self {
        match error {
            PixieError::Io(message) => KalixIoError::Io(message),
            PixieError::Format(message) => KalixIoError::Parse(message),
        }
    }
}

impl From<PixieError> for String {
    fn from(error: PixieError) -> Self {
        error.to_string()
    }
}

#[cfg(test)]
mod tests;
