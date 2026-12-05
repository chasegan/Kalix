//! Writing a run's results as the run goes.
//!
//! A run normally holds every result until it ends, and writes them then. A
//! run that streams holds a number of steps at a time. When they are full it
//! gives the oldest to a [`ResultStream`], which writes them, and the run
//! lets them go.
//!
//! The stream keeps the one rule that a whole-run write also keeps: a series
//! in the file starts at the first step of the run. A series that is first
//! written part way through a run is given a NaN for each step before that,
//! as it would have in the data cache.

use std::fs::File;
use std::io::BufWriter;

use super::pixie::{self, Codec, PixieWriter, MAX_CHUNK_STEPS};
use crate::tid::utils::wrap_to_i64;

/// Somewhere that results can be written a run of steps at a time. Series are
/// numbered from 0 in the order they are defined.
pub trait ResultSink: Send {
    /// Starts the output for a run whose first step is at `start` and whose
    /// steps are `step_size` seconds apart.
    fn begin(&mut self, start: u64, step_size: u64) -> Result<(), String>;

    /// Adds a series and returns its number.
    fn define(&mut self, name: &str) -> Result<u32, String>;

    /// Writes the same run of steps for each series in `blocks`, starting at
    /// step `first_step` of the run. The series are in increasing order and
    /// the value slices have one length, of 1 to [`MAX_CHUNK_STEPS`].
    fn write(&mut self, first_step: usize, blocks: &[(u32, &[f64])]) -> Result<(), String>;

    /// Finishes the output. Nothing is written after this.
    fn finish(&mut self) -> Result<(), String>;

    /// Where the results go, for a message to the user.
    fn describe(&self) -> String;
}

/// The results of one run on their way out, a run of steps at a time.
pub struct ResultStream {
    sink: Box<dyn ResultSink>,
    /// The number of steps the run holds between one write and the next.
    steps: usize,
    /// The names of the series to write, in the order they are given to
    /// [`write`](Self::write), and the number each has in the sink once its
    /// first values have been written.
    names: Vec<String>,
    numbers: Vec<Option<u32>>,
    /// Set by the first write that fails. Nothing is written after it, so
    /// that a later write cannot follow a record that was cut short or leave
    /// a gap in a series.
    failed: bool,
}

impl ResultStream {
    pub fn new(sink: Box<dyn ResultSink>, steps: usize) -> ResultStream {
        ResultStream { sink, steps, names: Vec::new(), numbers: Vec::new(), failed: false }
    }

    /// A stream to a new Pixie file at `path`, replacing any file there.
    pub fn to_pixie_file(path: &str, steps: usize) -> Result<ResultStream, String> {
        if !pixie::is_pixie_path(path) {
            return Err(format!(
                "Results are streamed to a Pixie file, and '{path}' is not named as one. \
                 Give the output a name that ends in .pxy"
            ));
        }
        if steps == 0 {
            return Err("Results cannot be streamed every 0 steps. Give 1 or more".to_string());
        }
        if steps > MAX_CHUNK_STEPS {
            return Err(format!(
                "Results cannot be streamed every {steps} steps. The most is {MAX_CHUNK_STEPS}"
            ));
        }
        Ok(ResultStream::new(Box::new(PixieSink { path: path.to_string(), open: None }), steps))
    }

    /// The number of steps the run holds between one write and the next.
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// Where the results go, for a message to the user.
    pub fn describe(&self) -> String {
        self.sink.describe()
    }

    /// Starts the output for a run that will write the series named `names`.
    pub fn begin(&mut self, names: Vec<String>, start: u64, step_size: u64) -> Result<(), String> {
        self.numbers = vec![None; names.len()];
        self.names = names;
        self.failed = false;
        let begun = self.sink.begin(start, step_size);
        self.failed = begun.is_err();
        begun
    }

    /// Writes one run of steps, starting at step `first_step` of the run.
    /// `values` has one entry for each name given to [`begin`](Self::begin),
    /// in that order. An entry is `None` for a series that has no values yet,
    /// and the others are of one length.
    ///
    /// Once a write has failed, every later write fails too and writes
    /// nothing.
    pub fn write(&mut self, first_step: usize, values: &[Option<&[f64]>]) -> Result<(), String> {
        if self.failed {
            return Err(format!(
                "Nothing more was written to {} after an earlier write to it failed", self.sink.describe()));
        }
        let written = self.write_unchecked(first_step, values);
        self.failed = written.is_err();
        written
    }

    fn write_unchecked(&mut self, first_step: usize, values: &[Option<&[f64]>]) -> Result<(), String> {
        // A series is defined when its first values arrive, and brought up to
        // this step with a NaN for each step before it.
        let mut late: Vec<u32> = Vec::new();
        for (i, one) in values.iter().enumerate() {
            if one.is_some() && self.numbers[i].is_none() {
                let number = self.sink.define(&self.names[i])?;
                self.numbers[i] = Some(number);
                late.push(number);
            }
        }
        if first_step > 0 && !late.is_empty() {
            let blank = vec![f64::NAN; first_step.min(MAX_CHUNK_STEPS)];
            let mut from = 0;
            while from < first_step {
                let steps = (first_step - from).min(MAX_CHUNK_STEPS);
                let blocks: Vec<(u32, &[f64])> =
                    late.iter().map(|&number| (number, &blank[..steps])).collect();
                self.sink.write(from, &blocks)?;
                from += steps;
            }
        }

        let mut blocks: Vec<(u32, &[f64])> = values
            .iter()
            .zip(&self.numbers)
            .filter_map(|(one, number)| Some(((*number)?, (*one)?)))
            .collect();
        blocks.sort_unstable_by_key(|&(number, _)| number);
        let Some(&(_, first)) = blocks.first() else {
            return Ok(());
        };
        let mut from = 0;
        while from < first.len() {
            let to = (from + MAX_CHUNK_STEPS).min(first.len());
            let piece: Vec<(u32, &[f64])> =
                blocks.iter().map(|&(number, all)| (number, &all[from..to])).collect();
            self.sink.write(first_step + from, &piece)?;
            from = to;
        }
        Ok(())
    }

    /// Finishes the output.
    pub fn finish(&mut self) -> Result<(), String> {
        self.sink.finish()
    }
}

/// Writes each run of steps as one chunk of a Pixie file.
struct PixieSink {
    path: String,
    open: Option<OpenPixie>,
}

struct OpenPixie {
    writer: PixieWriter<BufWriter<File>>,
    /// The time of the run's first step, in seconds since 1970-01-01T00:00:00Z.
    start: i64,
    step_size: u64,
}

impl PixieSink {
    fn failed(&self, error: impl std::fmt::Display) -> String {
        format!("Could not write file {}: {}", self.path, error)
    }

    fn flush(&mut self) -> Result<(), String> {
        let flushed = self.open()?.writer.flush();
        flushed.map_err(|e| self.failed(e))
    }

    fn open(&mut self) -> Result<&mut OpenPixie, String> {
        match self.open {
            Some(ref mut open) => Ok(open),
            None => Err(format!("Could not write file {}: it is not open", self.path)),
        }
    }
}

impl ResultSink for PixieSink {
    fn begin(&mut self, start: u64, step_size: u64) -> Result<(), String> {
        let file = File::create(&self.path).map_err(|e| self.failed(e))?;
        let writer = PixieWriter::new(BufWriter::new(file), step_size).map_err(|e| self.failed(e))?;
        self.open = Some(OpenPixie { writer, start: wrap_to_i64(start), step_size });
        self.flush()
    }

    fn define(&mut self, name: &str) -> Result<u32, String> {
        let defined = self.open()?.writer.define(name);
        defined.map_err(|e| self.failed(e))
    }

    fn write(&mut self, first_step: usize, blocks: &[(u32, &[f64])]) -> Result<(), String> {
        let open = self.open()?;
        let start = i64::try_from(open.start as i128 + first_step as i128 * open.step_size as i128);
        let written = match start {
            Ok(start) => open.writer.write_chunk(start, blocks, Codec::DEFAULT).map_err(|e| e.to_string()),
            Err(_) => Err("a step is beyond the range of a timestamp".to_string()),
        };
        written.map_err(|e| self.failed(e))?;
        // Each chunk goes to the file when it is written, so a run that is
        // killed leaves every chunk before that. This is once for each
        // release and not once for each step.
        self.flush()
    }

    fn finish(&mut self) -> Result<(), String> {
        match self.open.take() {
            Some(open) => open.writer.finish().map(|_| ()).map_err(|e| self.failed(e)),
            None => Ok(()),
        }
    }

    fn describe(&self) -> String {
        self.path.clone()
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What a [`MemorySink`] was given: each series' name and values, and the
    /// number of steps in each write.
    #[derive(Default)]
    pub(crate) struct Written {
        pub names: Vec<String>,
        pub values: Vec<Vec<f64>>,
        pub writes: Vec<usize>,
        pub finished: bool,
    }

    /// Keeps what it is given, so a test can compare a streamed run with a
    /// whole one. It checks what a Pixie file would: each series continues
    /// from where it ended.
    pub(crate) struct MemorySink {
        written: Arc<Mutex<Written>>,
        /// The write that fails, counted from 0, and whether every write
        /// after it fails as well.
        fails: Option<(usize, bool)>,
        asked: usize,
    }

    impl MemorySink {
        pub(crate) fn new(written: Arc<Mutex<Written>>) -> MemorySink {
            MemorySink { written, fails: None, asked: 0 }
        }

        /// A sink whose write number `at` fails, and every later write too
        /// if `for_good`.
        pub(crate) fn failing(written: Arc<Mutex<Written>>, at: usize, for_good: bool) -> MemorySink {
            MemorySink { written, fails: Some((at, for_good)), asked: 0 }
        }
    }

    impl ResultSink for MemorySink {
        fn begin(&mut self, _start: u64, _step_size: u64) -> Result<(), String> {
            *self.written.lock().unwrap() = Written::default();
            self.asked = 0;
            Ok(())
        }

        fn define(&mut self, name: &str) -> Result<u32, String> {
            let mut written = self.written.lock().unwrap();
            written.names.push(name.to_string());
            written.values.push(Vec::new());
            Ok(written.names.len() as u32 - 1)
        }

        fn write(&mut self, first_step: usize, blocks: &[(u32, &[f64])]) -> Result<(), String> {
            let asked = self.asked;
            self.asked += 1;
            if self.fails.is_some_and(|(at, for_good)| asked == at || (for_good && asked > at)) {
                return Err("the sink failed".to_string());
            }
            let mut written = self.written.lock().unwrap();
            assert!(!written.finished, "a write after the finish");
            written.writes.push(blocks[0].1.len());
            for &(number, values) in blocks {
                let held = &mut written.values[number as usize];
                assert_eq!(held.len(), first_step, "a series must continue from where it ended");
                held.extend_from_slice(values);
            }
            Ok(())
        }

        fn finish(&mut self) -> Result<(), String> {
            self.written.lock().unwrap().finished = true;
            Ok(())
        }

        fn describe(&self) -> String {
            "memory".to_string()
        }
    }
}
