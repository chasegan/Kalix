//! A run that streams its results gives the results of a run that holds
//! them all.
//!
//! The main test runs every regression model both ways and compares every
//! value by its bits. Between them the models read past values of node
//! outputs, vars and accounts, use functions that keep their own history, and
//! read inputs forward, so a step released too early shows as a difference or
//! as the cache's "further back than the run keeps" panic.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::io::ini_model_io::IniModelIO;
use crate::io::result_stream::testing::{MemorySink, Written};
use crate::io::result_stream::ResultStream;
use crate::model::Model;

/// Every model file in the regression suite: the simulations and the speed
/// models.
fn regression_models() -> Vec<PathBuf> {
    let mut models = Vec::new();
    for group in ["regression_tests/simulations", "regression_tests/speed"] {
        let mut folders: Vec<PathBuf> = std::fs::read_dir(group)
            .unwrap_or_else(|e| panic!("{group}: {e}"))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_dir())
            .collect();
        folders.sort();
        for folder in folders {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "ini"))
                .collect();
            files.sort();
            models.extend(files);
        }
    }
    assert!(models.len() >= 50, "found only {} regression models", models.len());
    models
}

/// Loads a model, and if `most_steps` is given and the run is longer, ends
/// the run after that many steps.
fn load(path: &Path, most_steps: Option<u64>) -> Model {
    let read = || IniModelIO::read_model_file(path.to_str().unwrap())
        .unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
    let mut model = read();
    if let Some(most_steps) = most_steps {
        let mut whole = read();
        whole.configure().unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
        let run = &whole.configuration;
        if run.sim_nsteps > most_steps {
            model.configuration.specified_sim_end_timestamp =
                Some(run.sim_start_timestamp + (most_steps - 1) * run.sim_stepsize);
        }
    }
    model
}

/// The outputs of a run that holds its results: each name and its values.
fn whole_run(path: &Path, most_steps: Option<u64>) -> (Vec<(String, Vec<f64>)>, String) {
    let mut model = load(path, most_steps);
    model.configure().unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
    model.run().unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
    let outputs = model.collect_output_series().iter()
        .map(|series| (series.name.clone(), series.values.clone()))
        .collect();
    (outputs, model.generate_mass_balance_report())
}

/// The outputs of a run that streams its results every `steps` steps.
fn streamed_run(path: &Path, most_steps: Option<u64>, steps: usize) -> (Written, String, Model) {
    let written = Arc::new(Mutex::new(Written::default()));
    let mut model = load(path, most_steps);
    model.stream_results_into(ResultStream::new(Box::new(MemorySink::new(written.clone())), steps));
    model.configure().unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
    model.run().unwrap_or_else(|e| panic!("{} every {steps} steps: {}", path.display(), e));
    let report = model.generate_mass_balance_report();
    let written = std::mem::take(&mut *written.lock().unwrap());
    (written, report, model)
}

fn assert_same(path: &Path, steps: usize, whole: &[(String, Vec<f64>)], streamed: &Written) {
    let what = format!("{} every {steps} steps", path.display());
    assert!(streamed.finished, "{what}: the stream was not finished");
    let names: Vec<&String> = whole.iter().map(|(name, _)| name).collect();
    assert_eq!(names, streamed.names.iter().collect::<Vec<_>>(), "{what}: the series written");
    for ((name, expected), got) in whole.iter().zip(&streamed.values) {
        assert_eq!(expected.len(), got.len(), "{what}: the length of {name}");
        for (step, (a, b)) in expected.iter().zip(got).enumerate() {
            assert!(a.to_bits() == b.to_bits(), "{what}: {name} at step {step} is {b}, not {a}");
        }
    }
}

/// Models that a debug build cannot run at all, streamed or not. The routing
/// node's `debug_assert` on a fall-through below the top of its table fires
/// on a storage of -1.7e-13 in 1925. A release build has no such check, so
/// the by-hand test in release compares these too.
const FAILS_ITS_OWN_DEBUG_ASSERTION: [&str; 1] = ["speed/8_routing/kalix.ini"];

fn compare_every_regression_model(most_steps: Option<u64>, every: &[usize]) {
    for path in regression_models() {
        if cfg!(debug_assertions) && FAILS_ITS_OWN_DEBUG_ASSERTION.iter().any(|one| path.ends_with(one)) {
            continue;
        }
        let (whole, report) = whole_run(&path, most_steps);
        for &steps in every {
            let (streamed, streamed_report, model) = streamed_run(&path, most_steps, steps);
            assert_same(&path, steps, &whole, &streamed);
            assert_eq!(report, streamed_report, "{} every {steps} steps: mass balance", path.display());
            assert!(model.collect_output_series().is_empty(),
                "{}: a streamed run holds no results when it ends", path.display());
        }
    }
}

/// The first 800 steps of every model, which is long enough to pass the ends
/// of months and of two years. Writing every step leaves nothing behind each
/// write but the lookback. 7 is an ordinary small number, and 400 is longer than a
/// year.
#[test]
fn a_streamed_run_gives_the_results_of_a_whole_run_for_every_regression_model() {
    compare_every_regression_model(Some(800), &[1, 7, 400]);
}

/// The same over the whole of every run. This takes minutes in a debug
/// build, so it is run by hand:
/// `cargo test --release --lib -- --ignored the_whole_of_every_regression_model`
#[test]
#[ignore]
fn a_streamed_run_gives_the_results_of_a_whole_run_for_the_whole_of_every_regression_model() {
    compare_every_regression_model(None, &[7, 3650]);
}

// ---------------------------------------------------------------------------
// The file a streamed run writes
// ---------------------------------------------------------------------------

const PICNIC: &str = "regression_tests/simulations/1_picnic_gr4j/kalix.ini";

/// A per-process scratch file, removed when dropped.
struct Scratch(String);

impl Scratch {
    fn new(name: &str) -> Scratch {
        Scratch(std::env::temp_dir()
            .join(format!("kalix_stream_{}_{}", std::process::id(), name))
            .to_string_lossy()
            .to_string())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn streamed_to_file(file: &Scratch, steps: usize) -> Model {
    let mut model = load(Path::new(PICNIC), None);
    model.stream_results_to(&file.0, steps).unwrap();
    model.configure().unwrap();
    model
}

/// The file reads as the file a whole run writes: the same series in the same
/// order, with the same start, step and values.
#[test]
fn a_streamed_file_reads_as_the_file_of_a_whole_run() {
    let (whole_file, streamed_file) = (Scratch::new("whole.pxy"), Scratch::new("streamed.pxy"));
    let mut whole = load(Path::new(PICNIC), None);
    whole.configure().unwrap();
    whole.run().unwrap();
    whole.write_outputs(&whole_file.0).unwrap();

    let mut streamed = streamed_to_file(&streamed_file, 1000);
    assert_eq!(streamed.results_streamed_to(), Some(streamed_file.0.clone()));
    streamed.run().unwrap();

    let expected = crate::io::pixie::read_all_series(&whole_file.0).unwrap();
    let got = crate::io::pixie::read_all_series(&streamed_file.0).unwrap();
    assert!(!expected.is_empty() && expected[0].values.len() > 3000, "the run is longer than three writes");
    assert_eq!(expected.len(), got.len());
    for (a, b) in expected.iter().zip(&got) {
        assert_eq!((&a.name, a.start_timestamp, a.step_size), (&b.name, b.start_timestamp, b.step_size));
        assert_eq!(a.values.len(), b.values.len(), "{}", a.name);
        assert!(a.values.iter().zip(&b.values).all(|(x, y)| x.to_bits() == y.to_bits()), "{}", a.name);
    }
    let file = crate::io::pixie::PixieFile::open(&streamed_file.0).unwrap();
    assert_eq!(file.incomplete_bytes(), 0);
}

/// The number of steps has no upper limit. A number larger than the run
/// holds the whole run and writes it at the end.
#[test]
fn more_steps_than_the_run_has_writes_the_whole_run_at_its_end() {
    let (whole, _) = whole_run(Path::new(PICNIC), None);
    let (streamed, _, _) = streamed_run(Path::new(PICNIC), None, usize::MAX);
    assert_same(Path::new(PICNIC), usize::MAX, &whole, &streamed);
    assert_eq!(streamed.writes, [whole[0].1.len()]);
}

/// A second run of the same model writes the file again from its start.
#[test]
fn a_streamed_model_can_be_run_again() {
    let file = Scratch::new("again.pxy");
    let mut model = streamed_to_file(&file, 500);
    model.run().unwrap();
    let first = crate::io::pixie::read_all_series(&file.0).unwrap();
    model.run().unwrap();
    let second = crate::io::pixie::read_all_series(&file.0).unwrap();
    assert_eq!(first.len(), second.len());
    for (a, b) in first.iter().zip(&second) {
        assert!(a.values.len() == b.values.len()
            && a.values.iter().zip(&b.values).all(|(x, y)| x.to_bits() == y.to_bits()), "{}", a.name);
    }
}

/// A run that is interrupted has written every whole step it reached, and
/// the file is a whole Pixie file.
#[test]
fn an_interrupted_run_writes_the_whole_steps_it_reached() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let file = Scratch::new("interrupted.pxy");
    let mut model = streamed_to_file(&file, 100);
    let asked = AtomicUsize::new(0);
    // The check is asked at the start of each step, so the 251st asking
    // stops the run with 250 steps done.
    let completed = model.run_with_interrupt(|| asked.fetch_add(1, Ordering::Relaxed) == 250, None).unwrap();
    assert!(!completed);
    let series = crate::io::pixie::read_all_series(&file.0).unwrap();
    assert!(!series.is_empty());
    assert!(series.iter().all(|one| one.values.len() == 250));
    assert_eq!(crate::io::pixie::PixieFile::open(&file.0).unwrap().incomplete_bytes(), 0);
}

/// A clone of a streaming model does not write to the same file. It holds
/// the whole run, as a model that was never asked to stream does.
#[test]
fn a_clone_of_a_streaming_model_holds_the_whole_run() {
    let file = Scratch::new("cloned.pxy");
    let model = streamed_to_file(&file, 100);
    let mut clone = model.clone_for_run();
    assert_eq!(clone.results_streamed_to(), None);
    clone.run().unwrap();
    let (whole, _) = whole_run(Path::new(PICNIC), None);
    let got: Vec<(String, Vec<f64>)> = clone.collect_output_series().iter()
        .map(|series| (series.name.clone(), series.values.clone()))
        .collect();
    assert_eq!(whole.len(), got.len());
    for ((name, a), (_, b)) in whole.iter().zip(&got) {
        assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()), "{name}");
    }
    assert!(!Path::new(&file.0).exists(), "the clone wrote nothing to the file");
}

/// A model that streams holds no results, so what reads results from the
/// model is told so, and the file the run wrote is left as it is.
#[test]
fn a_streamed_run_leaves_no_results_to_read_from_the_model() {
    let file = Scratch::new("no_results.pxy");
    let mut model = streamed_to_file(&file, 500);
    model.run().unwrap();
    let written = std::fs::read(&file.0).unwrap();
    let message = format!(
        "This run streams its results to {} and holds none in memory. Read them from that file", file.0);

    assert!(model.collect_output_series().is_empty());
    assert_eq!(model.get_output_series(None, false).err().unwrap().to_string(), message);
    assert_eq!(model.get_output_series(Some(vec![model.outputs[0].clone()]), true).err().unwrap().to_string(), message);
    assert_eq!(model.write_outputs(&file.0).unwrap_err(), message);
    let elsewhere = Scratch::new("elsewhere.pxy");
    assert_eq!(model.write_outputs(&elsewhere.0).unwrap_err(), message);
    assert!(!Path::new(&elsewhere.0).exists());
    assert_eq!(std::fs::read(&file.0).unwrap(), written, "the streamed file is untouched");

    // The mass balance comes from the nodes, so it is still reported.
    let (_, report) = whole_run(Path::new(PICNIC), None);
    assert_eq!(model.generate_mass_balance_report(), report);
}

/// The optimiser works out its objective from the results a model holds
/// after each run, so it refuses a model that holds none.
#[test]
fn a_streaming_model_cannot_be_optimised() {
    use crate::numerical::opt::optimisable::Optimisable;
    use crate::numerical::opt::optimisation::OptimisationProblem;
    use crate::numerical::opt::parameter_mapping::ParameterMappingConfig;
    let file = Scratch::new("optimised.pxy");
    let model = streamed_to_file(&file, 500);
    let expression = crate::functions::parse_function("1").unwrap();
    let mut problem = OptimisationProblem::new(model, ParameterMappingConfig::new(), vec![], expression);
    assert_eq!(problem.evaluate().unwrap_err(), format!(
        "A model that streams its results cannot be optimised. This run streams its results to {} \
         and holds none in memory. Read them from that file", file.0));
    assert!(!Path::new(&file.0).exists(), "the model was not run");
}

#[test]
fn results_are_streamed_only_to_a_pixie_file_and_every_one_step_or_more() {
    let mut model = Model::new();
    assert_eq!(model.stream_results_to("results.csv", 100).unwrap_err(),
        "Results are streamed to a Pixie file, and 'results.csv' is not named as one. \
         Give the output a name that ends in .pxy");
    assert_eq!(model.stream_results_to("results.pxy", 0).unwrap_err(),
        "Results cannot be streamed every 0 steps. Give 1 or more");
    assert!(Model::check_stream_request("results.pxy", usize::MAX).is_ok());
    assert!(Model::check_stream_request("results.csv", 100).is_err());
    assert!(Model::check_stream_request("results.pxb", 100).unwrap_err().contains("no longer writes"));
    assert_eq!(model.results_streamed_to(), None);
}

// ---------------------------------------------------------------------------
// The stream and the cache on their own
// ---------------------------------------------------------------------------

/// A series whose first values arrive part way through a run starts at the
/// first step of the run all the same, with a NaN for each step before.
#[test]
fn a_series_first_written_part_way_through_starts_at_the_first_step() {
    let written = Arc::new(Mutex::new(Written::default()));
    let mut stream = ResultStream::new(Box::new(MemorySink::new(written.clone())), 3);
    stream.begin(vec!["early".into(), "never".into(), "late".into()], 0, 86400).unwrap();
    stream.write(0, &[Some(&[1.0, 2.0, 3.0]), None, None]).unwrap();
    stream.write(3, &[Some(&[4.0, 5.0]), None, Some(&[40.0, 50.0])]).unwrap();
    stream.finish().unwrap();
    let written = written.lock().unwrap();
    assert_eq!(written.names, ["early", "late"]);
    assert_eq!(written.values[0], [1.0, 2.0, 3.0, 4.0, 5.0]);
    assert!(written.values[1][..3].iter().all(|v| v.is_nan()));
    assert_eq!(written.values[1][3..], [40.0, 50.0]);
}

/// After a write fails, nothing more is written, even if the sink would take
/// it. A later write could otherwise follow a record that was cut short, or
/// start a series after the steps that were lost.
#[test]
fn nothing_is_written_after_a_write_fails() {
    let written = Arc::new(Mutex::new(Written::default()));
    let mut stream = ResultStream::new(Box::new(MemorySink::failing(written.clone(), 1, false)), 2);
    stream.begin(vec!["a".into()], 0, 86400).unwrap();
    stream.write(0, &[Some(&[1.0, 2.0])]).unwrap();
    assert_eq!(stream.write(2, &[Some(&[3.0, 4.0])]).unwrap_err(), "the sink failed");
    assert_eq!(stream.write(2, &[Some(&[3.0, 4.0])]).unwrap_err(),
        "Nothing more was written to memory after an earlier write to it failed");
    stream.finish().unwrap();
    assert_eq!(written.lock().unwrap().values[0], [1.0, 2.0]);
}

/// A run whose stream fails stops with the stream's error, and what was
/// written before the failure is left as it was.
#[test]
fn a_run_stops_when_its_stream_fails() {
    let written = Arc::new(Mutex::new(Written::default()));
    let mut model = load(Path::new(PICNIC), None);
    model.stream_results_into(ResultStream::new(Box::new(MemorySink::failing(written.clone(), 2, false)), 100));
    model.configure().unwrap();
    assert_eq!(model.run().unwrap_err(), "the sink failed");
    let written = written.lock().unwrap();
    assert!(written.finished);
    assert!(!written.values.is_empty() && written.values.iter().all(|one| one.len() == 200));
}

/// ADR-0027 says no step older than the furthest lookback is read again. If
/// one ever is, the run stops and says so, and does not carry on with the
/// default value.
#[test]
#[should_panic(expected = "was read 2 steps back at 2020-01-04T00:00:00.000Z, which is further back than the run keeps (its furthest lookback is 1)")]
fn a_read_of_a_released_step_stops_the_run() {
    use crate::data_management::data_cache::DataCache;
    let mut cache = DataCache::new();
    let idx = cache.get_or_add_new_series("node.a.dsflow", false);
    cache.note_offset_reach((1, 0));
    cache.set_start_and_stepsize(crate::tid::utils::wrap_to_u64(1577836800), 86400);
    cache.hold_steps(2);
    cache.set_current_step(0);
    for step in 0..3 {
        cache.add_value_at_index(idx, step as f64);
        cache.increment_current_step();
    }
    assert!(cache.is_full());
    cache.release_oldest(2);
    // One step back is kept. Two steps back was released.
    assert_eq!(cache.get_value_with_offset_or_default(idx, -1, -9.0), 2.0);
    cache.get_value_with_offset_or_default(idx, -2, -9.0);
}
