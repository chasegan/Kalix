//! PyO3 bindings for kalix.
//!
//! Functions are prefixed with `_` and re-exported through the Python `kalix`
//! package, which adds pandas/numpy ergonomics.

mod error;

use kalix::io::error::KalixIoError;
use kalix::io::ini_model_io::IniModelIO;
use kalix::io::model_input_swap::{self, SetInputError};
use kalix::io::model_patch::{patch_delete, patch_merge, patch_replace, PatchError};
use kalix::io::pixie::{self, Codec, PixieError};
use kalix::io::{model_query, oldpixie};
use kalix::model::{Model, OutputLookupError};
use kalix::run;
use kalix::tid::utils::{wrap_to_i64, wrap_to_u64};
use kalix::timeseries::Timeseries;
use numpy::{IntoPyArray, PyArray1, PyReadonlyArray1};
use pyo3::exceptions::{PyIOError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

/// Maps the engine's Io/Parse/Validate distinction to the corresponding
/// Python exception type: a genuine filesystem failure becomes `OSError`, a
/// value that couldn't be read becomes `ModelParseError`, and a model that
/// doesn't hold together becomes `ModelValidationError`.
fn io_err_to_py(e: KalixIoError) -> PyErr {
    match e {
        KalixIoError::Io(msg) => PyIOError::new_err(msg),
        KalixIoError::Parse(msg) => error::ModelParseError::new_err(msg),
        KalixIoError::Validate(msg) => error::ModelValidationError::new_err(msg),
    }
}

/// Maps a failed output lookup to its Python exception.
///
/// Undeclared/not-found/unpopulated are all the caller naming something that
/// isn't there -- a lookup that missed -- so they stay `KalixKeyError`, each
/// carrying its own message about *which* way it missed. A populated series
/// of the wrong length is different in kind: the name resolved and the data
/// behind it contradicts the run that just succeeded, which is engine state
/// rather than a bad key, so it joins the other precondition failures as
/// `KalixRuntimeError`. So does a run that streamed its results and holds
/// none: the name is good, and the model has nothing behind it.
fn output_err_to_py(py: Python<'_>, e: OutputLookupError) -> PyErr {
    match e {
        OutputLookupError::Undeclared(_)
        | OutputLookupError::NotFound(_)
        | OutputLookupError::Unpopulated(_) => error::new_kalix_key_error(py, e.to_string()),
        OutputLookupError::WrongLength { .. } | OutputLookupError::Streamed(_) => {
            error::new_kalix_runtime_error(py, e.to_string())
        }
    }
}

fn patch_err_to_py<'py>(py: Python<'py>, e: PatchError) -> PyErr {
    match e {
        PatchError::DeleteKeyErr(_) => error::new_kalix_key_error(py, e.to_string()),
        PatchError::DeleteHasProperties(_) => PyValueError::new_err(e.to_string()),
        PatchError::EmptyModel => error::new_kalix_runtime_error(py, e.to_string()),
        PatchError::IoError(io_err) => io_err_to_py(io_err),
        PatchError::ValidationError(_) => error::ModelValidationError::new_err(e.to_string()),
    }
}

fn set_input_err_to_py(py: Python<'_>, e: SetInputError) -> PyErr {
    match e {
        SetInputError::Undeclared(_) => error::new_kalix_key_error(py, e.to_string()),
        SetInputError::Data(_) => error::ModelValidationError::new_err(e.to_string()),
    }
}

/// Maps a failure to read a Pixie file to the exception its kind calls for: the
/// filesystem refusing is an `OSError`, and anything about the content is a
/// `ValueError`. The reader's messages name the file.
fn pixie_read_err_to_py(e: PixieError) -> PyErr {
    match e {
        PixieError::Io(message) => PyIOError::new_err(message),
        PixieError::Format(message) => PyValueError::new_err(message),
    }
}

/// The same for a failure to write. The writer's messages do not name the
/// file, so it is added here.
fn pixie_write_err_to_py(path: &str, e: PixieError) -> PyErr {
    match e {
        PixieError::Io(message) => PyIOError::new_err(format!("Failed to write '{path}': {message}")),
        PixieError::Format(message) => PyValueError::new_err(format!("Cannot write '{path}': {message}")),
    }
}

/// Warns that a Pixie file ended inside a record, which a writer leaves when
/// it is stopped part-way.
fn warn_of_a_part_record(py: Python<'_>, message: String) -> PyResult<()> {
    // Level 2 is the caller of the `kalix` function, not the function itself.
    PyErr::warn_bound(py, &py.get_type_bound::<pyo3::exceptions::PyUserWarning>(), &message, 2)
}

/// Names a Pixie codec, or `None` for the default.
fn codec_from_name(name: Option<&str>) -> PyResult<Option<Codec>> {
    name.map(|name| Codec::parse(name).map_err(PyValueError::new_err)).transpose()
}

/// The message for an old Pixie pair given to `read_pixie` or `list_pixie`.
/// The engine's own message gives the command line; a Python caller has
/// `kalix.convert`.
fn old_pair_read_refusal(path: &str) -> String {
    let base = &path[..path.len() - 4];
    format!(
        "'{path}' is in the old Pixie format (.pxt and .pxb), which read_pixie and list_pixie \
         do not read. Convert it with: kalix.convert('{base}.pxt', '{base}.pxy')"
    )
}

/// Convert a timeseries file between formats (csv, csv.zip, csv.gz, pixie), mirroring the
/// CLI's `kalix convert` — both call the same engine conversion. Returns
/// (n_series, n_points, files_written).
#[pyfunction]
#[pyo3(signature = (input_path, output_path, codec=None))]
fn _convert_file_raw(
    py: Python<'_>,
    input_path: &str,
    output_path: &str,
    codec: Option<&str>,
) -> PyResult<(usize, usize, Vec<String>)> {
    let summary = kalix::io::convert::convert_ts_file(input_path, output_path, codec_from_name(codec)?)
        .map_err(PyValueError::new_err)?;
    if let Some(note) = summary.incomplete_note(input_path) {
        warn_of_a_part_record(py, note)?;
    }
    Ok((summary.n_series, summary.n_points, summary.outputs))
}

/// Opens a Pixie file for reading: its records are walked and no values are
/// read. Warns if the file ends inside a record.
fn open_pixie_to_read(py: Python<'_>, path: &str) -> PyResult<pixie::PixieFile> {
    if oldpixie::is_old_pixie_path(path) {
        return Err(PyValueError::new_err(old_pair_read_refusal(path)));
    }
    let file = pixie::PixieFile::open(path).map_err(pixie_read_err_to_py)?;
    if file.incomplete_bytes() > 0 {
        warn_of_a_part_record(
            py,
            format!(
                "'{path}' ends inside a record. Its last {} bytes are part of that record and are not read",
                file.incomplete_bytes()
            ),
        )?;
    }
    Ok(file)
}

/// List the series of a Pixie file (.pxy) without reading their values.
///
/// Returns the file's step size in seconds, and for each series in file
/// order its name, its number of values, and the Unix seconds of its first
/// and last values (`None` for a series with no values).
#[pyfunction]
#[allow(clippy::type_complexity)]
fn _list_pixie_raw(
    py: Python<'_>,
    path: &str,
) -> PyResult<(u64, Vec<String>, Vec<usize>, Vec<Option<i64>>, Vec<Option<i64>>)> {
    let file = open_pixie_to_read(py, path)?;
    let step = file.step_size();
    let (mut names, mut counts, mut starts, mut ends) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for entry in file.series() {
        names.push(entry.name().to_string());
        counts.push(entry.len());
        starts.push(entry.start());
        // The last value is one step before the series' end.
        ends.push(entry.end(step).and_then(|end| i64::try_from(end as i128 - step as i128).ok()));
    }
    Ok((step, names, counts, starts, ends))
}

/// Read a Pixie file (.pxy) into (timestamps_unix_seconds, [(series_name, values_array)]).
///
/// With `series`, only the series of those names are read, and they come
/// back in the order asked for. Without it every series is read, in the
/// file's order. The Python wrapper assembles the result into a pandas
/// DataFrame. The series come back as pairs and not as a dict, so that two
/// series of one name are both kept.
#[pyfunction]
#[pyo3(signature = (path, series=None))]
fn _read_pixie_raw<'py>(
    py: Python<'py>,
    path: &str,
    series: Option<Vec<String>>,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Vec<(String, Bound<'py, PyArray1<f64>>)>)> {
    let file = open_pixie_to_read(py, path)?;
    let entries = file.series();

    // The numbers of the series to read, in the order they come back.
    let asked = series.is_some();
    let numbers: Vec<usize> = match series {
        None => {
            if entries.is_empty() {
                return Err(PyValueError::new_err(format!("'{path}' holds no series")));
            }
            (0..entries.len()).collect()
        }
        Some(names) => {
            if names.is_empty() {
                return Err(PyValueError::new_err(
                    "No series were asked for. Leave `series` out to read every series",
                ));
            }
            let mut numbers = Vec::with_capacity(names.len());
            for (i, name) in names.iter().enumerate() {
                if names[..i].contains(name) {
                    return Err(PyValueError::new_err(format!("Series '{name}' was asked for twice")));
                }
                let mut held = entries.iter().enumerate().filter(|(_, entry)| entry.name() == name);
                let Some((number, _)) = held.next() else {
                    return Err(error::new_kalix_key_error(
                        py,
                        format!("'{path}' has no series named '{name}'"),
                    ));
                };
                if held.next().is_some() {
                    return Err(PyValueError::new_err(format!(
                        "'{path}' holds two series named '{name}', so the one to read is not known"
                    )));
                }
                numbers.push(number);
            }
            numbers
        }
    };

    // One DataFrame has one set of timestamps. It runs from the earliest start
    // to the latest end of the series read, and a series is NaN where it has
    // no value. An empty series is NaN throughout.
    //
    // All of this is worked out from the file's records, before any values
    // are read, so a read that is refused costs nothing.
    let step = file.step_size();
    let chosen = || numbers.iter().map(|&number| &entries[number]);
    let with_values = || chosen().filter_map(|entry| entry.start().map(|start| (entry, start)));
    // What the refusals call the series: the file's, or the ones asked for.
    let whose = if asked { "The series asked for from" } else { "The series of" };
    let first = with_values().map(|(_, start)| start).min();
    let rows: usize = match first {
        None => 0,
        // With no step size each series has one value. They share a row only
        // if they share its timestamp.
        Some(first) if step == 0 => {
            if let Some((other, _)) = with_values().find(|&(_, start)| start != first) {
                return Err(PyValueError::new_err(format!(
                    "'{path}' has no step size and series '{}' is at another time than the first, \
                     so one DataFrame cannot hold them",
                    other.name()
                )));
            }
            1
        }
        Some(first) => {
            let end = with_values()
                .map(|(entry, start)| start as i128 + entry.len() as i128 * step as i128)
                .max()
                .unwrap_or(first as i128);
            let rows = (end - first as i128) / step as i128;
            let held: usize = chosen().map(|entry| entry.len()).sum();
            // Series far apart in time would ask for a frame that is nearly all
            // NaN. The frame holds a value for every series at every step.
            let cells = rows * numbers.len() as i128;
            let limit = held.saturating_mul(8).max(50_000_000);
            if cells > limit as i128 {
                return Err(PyValueError::new_err(format!(
                    "{whose} '{path}' are too sparse to read as one DataFrame. They hold {held} values, \
                     and a frame of the {} series over {rows} steps would hold {cells} values",
                    numbers.len()
                )));
            }
            if let Some((off, _)) =
                with_values().find(|&(_, start)| (start as i128 - first as i128) % step as i128 != 0)
            {
                return Err(PyValueError::new_err(format!(
                    "'{path}': series '{}' is not on the same steps as the earliest series, \
                     so one DataFrame cannot hold them",
                    off.name()
                )));
            }
            rows as usize
        }
    };
    let first = first.unwrap_or(0);

    let series_list = numbers
        .iter()
        .map(|&number| file.read_series(number))
        .collect::<Result<Vec<_>, _>>()
        .map_err(pixie_read_err_to_py)?;

    let timestamps: Vec<i64> = (0..rows).map(|i| (first as i128 + i as i128 * step as i128) as i64).collect();
    let ts_array = timestamps.into_pyarray_bound(py);

    let mut columns = Vec::with_capacity(series_list.len());
    for s in series_list {
        let values = if s.values.len() == rows {
            s.values
        } else {
            let mut filled = vec![f64::NAN; rows];
            if !s.values.is_empty() {
                // `rows` fits the span of the series read, so this row number is within it.
                let at = ((wrap_to_i64(s.start_timestamp) as i128 - first as i128) / step.max(1) as i128) as usize;
                filled[at..at + s.values.len()].copy_from_slice(&s.values);
            }
            filled
        };
        columns.push((s.name, values.into_pyarray_bound(py)));
    }

    Ok((ts_array, columns))
}

/// Write a Pixie file (.pxy) from regularly spaced timestamps and per-series values.
///
/// - `timestamps_unix_seconds`: 1-D numpy array (int64) of Unix seconds; must be regular.
/// - `series_names`: list of column names, one per array in `values_per_series`.
/// - `values_per_series`: list of 1-D numpy arrays (float64), same length as timestamps.
/// - `codec`: the codec's name, or `None` for the default.
/// - `append`: add to the file at `path` and replace nothing in it. Without
///   it, a file at `path` is replaced.
#[pyfunction]
#[pyo3(signature = (path, series_names, timestamps_unix_seconds, values_per_series, codec=None, append=false))]
fn _write_pixie_raw(
    path: &str,
    series_names: Vec<String>,
    timestamps_unix_seconds: PyReadonlyArray1<i64>,
    values_per_series: Vec<PyReadonlyArray1<f64>>,
    codec: Option<&str>,
    append: bool,
) -> PyResult<()> {
    let codec = codec_from_name(codec)?.unwrap_or(Codec::DEFAULT);
    if oldpixie::is_old_pixie_path(path) {
        return Err(PyValueError::new_err(oldpixie::write_refusal(path)));
    }
    if !pixie::is_pixie_path(path) {
        return Err(PyValueError::new_err(format!(
            "'{path}' is not named as a Pixie file; a Pixie file is named .pxy"
        )));
    }
    if series_names.len() != values_per_series.len() {
        return Err(PyValueError::new_err(
            "series_names and values_per_series must have the same length",
        ));
    }
    let ts = timestamps_unix_seconds.as_slice()?;
    if ts.is_empty() {
        return Err(PyValueError::new_err("No data to write"));
    }

    // Derive step from first two timestamps. One point gives no step; 0 is
    // written as is, so the Pixie is refused at run as a one-row CSV is.
    let step_size: u64 = if ts.len() >= 2 {
        let diff = ts[1] - ts[0];
        if diff <= 0 {
            return Err(PyValueError::new_err(
                "Timestamps must be strictly increasing",
            ));
        }
        diff as u64
    } else {
        0
    };

    // Sanity-check regular stride (cheap to do once; cheap to skip later if it gets noisy).
    for i in 2..ts.len() {
        if (ts[i] - ts[i - 1]) as u64 != step_size {
            return Err(PyValueError::new_err(format!(
                "Irregular timestep at index {}: expected step {}, got {}",
                i,
                step_size,
                ts[i] - ts[i - 1]
            )));
        }
    }

    let start_timestamp = wrap_to_u64(ts[0]);

    let mut series_vec: Vec<Timeseries> = Vec::with_capacity(series_names.len());
    for (name, arr) in series_names.into_iter().zip(values_per_series.iter()) {
        let values_slice = arr.as_slice()?;
        if values_slice.len() != ts.len() {
            return Err(PyValueError::new_err(format!(
                "Series '{}' has {} values, expected {}",
                name,
                values_slice.len(),
                ts.len()
            )));
        }
        let mut t = Timeseries::new(step_size);
        t.name = name;
        t.start_timestamp = start_timestamp;
        t.values = values_slice.to_vec();
        series_vec.push(t);
    }

    let refs: Vec<&Timeseries> = series_vec.iter().collect();
    let written = if append {
        pixie::append_file(path, &refs, codec)
    } else {
        pixie::write_file(path, &refs, codec)
    };
    written.map_err(|e| pixie_write_err_to_py(path, e))
}

/// Run a simulation from an INI model file and write optional outputs to disk.
///
/// Output format is inferred from the file extension (`.csv`, `.pxy`, etc.)
/// by `Model::write_outputs`. With `stream_steps`, the results are written to
/// a Pixie file every `stream_steps` steps and released from memory. The GIL is
/// released during the run so other Python threads can make progress on long
/// simulations.
#[pyfunction]
#[pyo3(signature = (model_path, output_path=None, mass_balance_path=None, stream_steps=None))]
fn _simulate_from_file(
    py: Python<'_>,
    model_path: &str,
    output_path: Option<&str>,
    mass_balance_path: Option<&str>,
    stream_steps: Option<usize>,
) -> PyResult<()> {
    py.allow_threads(|| {
        run::simulate_from_file(model_path, output_path, mass_balance_path, stream_steps)
            .map_err(PyRuntimeError::new_err)
    })
}

/// Run a parameter optimisation from an INI config file and return the outcome.
///
/// The in-process equivalent of `kalix optimise <config> [model] [-s save]`.
/// Paths inside the config are resolved relative to the current working
/// directory, exactly as the CLI does. The GIL is released during the run so
/// other Python threads make progress (optimisation is long and multi-threaded).
///
/// Returns a dict with: `best_objective`, `n_evaluations`, `success`,
/// `message`, `parameters` ({target: physical_value}), `parameters_from_ratios`
/// ({address: value} for the parameters that mapped ratios set, such as a
/// Sacramento node's `sarva` from `sarvaonpctim`; empty when no ratio is
/// mapped), and `optimised_model_ini` (the optimised model serialised back to
/// an INI string).
///
/// `progress`, if given, must be a Python callable. It is invoked once per
/// generation with a dict of `{n_evaluations, best_objective, elapsed_seconds}`.
/// The callback runs on the optimiser's thread with the GIL re-acquired; any
/// exception it raises is swallowed so a faulty reporter can't abort the run.
#[pyfunction]
#[pyo3(signature = (config_path, model_path=None, save_model_path=None, progress=None))]
fn _optimise_from_file<'py>(
    py: Python<'py>,
    config_path: &str,
    model_path: Option<&str>,
    save_model_path: Option<&str>,
    progress: Option<PyObject>,
) -> PyResult<Bound<'py, PyDict>> {
    use kalix::numerical::opt::OptimizationProgress;

    // Adapt the optional Python callable into a Rust progress callback. The
    // optimiser calls this once per generation from a single thread while the
    // GIL is released, so we re-acquire the GIL to call into Python.
    let progress_callback: Option<Box<dyn Fn(&OptimizationProgress) + Send + Sync>> =
        progress.map(|callable| {
            let cb: Box<dyn Fn(&OptimizationProgress) + Send + Sync> =
                Box::new(move |p: &OptimizationProgress| {
                    Python::with_gil(|py| {
                        let d = PyDict::new_bound(py);
                        let _ = d.set_item("n_evaluations", p.n_evaluations);
                        let _ = d.set_item("best_objective", p.best_objective);
                        let _ = d.set_item("elapsed_seconds", p.elapsed.as_secs_f64());
                        // Ignore any exception raised by the user's callback.
                        let _ = callable.call1(py, (d,));
                    });
                });
            cb
        });

    let outcome = py
        .allow_threads(|| {
            run::optimise_from_file(config_path, model_path, save_model_path, progress_callback)
        })
        .map_err(PyRuntimeError::new_err)?;

    let params = PyDict::new_bound(py);
    for (target, value) in &outcome.parameters {
        params.set_item(target, value)?;
    }
    let from_ratios = PyDict::new_bound(py);
    for (address, value) in &outcome.parameters_from_ratios {
        from_ratios.set_item(address, value)?;
    }

    let result = PyDict::new_bound(py);
    result.set_item("best_objective", outcome.best_objective)?;
    result.set_item("n_evaluations", outcome.n_evaluations)?;
    result.set_item("success", outcome.success)?;
    result.set_item("message", outcome.message)?;
    result.set_item("parameters", params)?;
    result.set_item("parameters_from_ratios", from_ratios)?;
    result.set_item("optimised_model_ini", outcome.optimised_model_ini)?;
    Ok(result)
}

// --------------
// Model bindings
// --------------

/// Mirrors `Model.patch()`'s `mode` argument (and, for deletes, `missing_ok`)
/// on the Python side.
#[pyclass]
#[pyo3(name = "_PatchMode")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum PatchMode {
    Merge,
    Replace,
    Delete,
    DeleteMissingOk,
}

/// Carries a pointer to a `PyModel`'s model into a closure that runs with
/// the GIL released (`Python::allow_threads`), which must be `Send`.
///
/// A `PyRefMut` is tied to the GIL and cannot cross that boundary itself.
/// Sending the pointer is sound in the three methods that do it (`_run`,
/// `_patch`, `_reload_data`) for two reasons. `allow_threads` runs the
/// closure inline on the calling thread, so the model never moves to another
/// thread. And each method holds the object's only borrow for the whole
/// call, so another thread that reaches for the same model meanwhile is
/// refused (a RuntimeError, "Already borrowed" or "Already mutably
/// borrowed") and never sees it half-changed.
///
/// It wraps a pointer to a model and nothing else, so that no other type
/// can be made `Send` through it.
struct ModelPtr(*mut Model);
unsafe impl Send for ModelPtr {}

#[pyclass]
#[pyo3(name = "_Model")]
struct PyModel {
    pub inner: Model,
    /// True only while `inner` holds a complete set of results from a
    /// finished `_run()`. Any operation that replaces or modifies the model
    /// (loading, patching) resets it, so `_get_outputs` can fail fast with a
    /// clear message instead of serving absent or stale results.
    has_run: bool,
}

#[pymethods]
impl PyModel {
    /// Construct an empty, unconfigured model.
    #[new]
    fn new() -> PyResult<Self> {
        Ok(PyModel {
            inner: Model::new(),
            has_run: false,
        })
    }

    /// Copy a deep, independent model.
    fn copy(&self) -> PyResult<PyModel> {
        Ok(PyModel {
            inner: self.inner.clone_for_new_model(),
            has_run: false,
        })
    }

    /// Load a model from an INI file, replacing any model already held.
    /// Validates via `Model::configure` before accepting; leaves `self`
    /// untouched on failure.
    fn _from_file<'py>(
        mut slf: PyRefMut<'py, Self>,
        model_path: &str,
    ) -> PyResult<PyRefMut<'py, Self>> {
        let mut model = IniModelIO::read_model_file(model_path)
            .map_err(|e| io_err_to_py(e.with_context("Failed to load model: ")))?;
        // Verification step
        model.validate_model_structure().map_err(|e| {
            error::ModelValidationError::new_err(format!("Failed to validate model: {}", e))
        })?;
        // Model OK, swap into inner
        slf.inner = model;
        slf.has_run = false;
        Ok(slf)
    }

    /// Load a model from an in-memory INI string. Like `_load_file`, but
    /// relative paths inside the INI resolve against the current working
    /// directory (there's no containing file directory).
    fn _from_model_string<'py>(
        mut slf: PyRefMut<'py, Self>,
        model_string: &str,
    ) -> PyResult<PyRefMut<'py, Self>> {
        let mut model = IniModelIO::read_model_string(model_string)
            .map_err(|e| io_err_to_py(e.with_context("Failed to load model: ")))?;
        // Verification step
        model.validate_model_structure().map_err(|e| {
            error::ModelValidationError::new_err(format!("Failed to validate model: {}", e))
        })?;
        // Model OK, swap into inner
        slf.inner = model;
        slf.has_run = false;
        Ok(slf)
    }

    /// Configure and run the model's simulation.
    ///
    /// `progress`, if given, must be a Python callable. It is invoked with
    /// `(step, total)` after each completed timestep, mirroring
    /// `_optimise_from_file`'s progress callback. The GIL is released for
    /// the run itself and re-acquired per callback invocation.
    #[pyo3(signature = (progress=None))]
    fn _run<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        progress: Option<PyObject>,
    ) -> PyResult<PyRefMut<'py, Self>> {
        // A failed configure/run leaves no trustworthy results behind.
        slf.has_run = false;
        slf.inner
            .configure()
            .map_err(error::ModelValidationError::new_err)?;

        let progress_callback: Option<Box<dyn FnMut(u64, u64) + Send>> = progress.map(|callable| {
            let cb: Box<dyn FnMut(u64, u64) + Send> = Box::new(move |step: u64, total: u64| {
                Python::with_gil(|py| {
                    // Ignore any exception raised by the user's callback.
                    let _ = callable.call1(py, (step, total));
                });
            });
            cb
        });

        // The GIL is released for the run itself (see `ModelPtr`).
        let model_ptr = ModelPtr(&mut slf.inner as *mut Model);
        py.allow_threads(move || unsafe {
            // Force capture of the whole `ModelPtr`/`Send` box, not just their
            // inner fields -- Rust 2021's disjoint closure capture would
            // otherwise capture the bare (non-`Send`) field directly and
            // defeat the wrappers.
            let model_ptr = model_ptr;
            let progress_callback = progress_callback;
            // Drop the `Send` bound only here, inside the closure that
            // `allow_threads` runs inline on this thread -- captured above as
            // `Send` purely so the closure itself satisfies `Ungil`.
            let progress_callback: Option<Box<dyn FnMut(u64, u64)>> = match progress_callback {
                Some(cb) => Some(cb),
                None => None,
            };
            (*model_ptr.0).run_with_interrupt(|| false, progress_callback)
        })
        .map_err(error::SimulationError::new_err)?;
        slf.has_run = true;
        Ok(slf)
    }

    /// Apply parameter overrides to the currently loaded model. Leaves
    /// `self` untouched on failure (mirrors `_load_file`).
    fn _patch<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        patch_string: &str,
        mode: PatchMode,
    ) -> PyResult<PyRefMut<'py, Self>> {
        // The GIL is released while the patched model is built, so that
        // threads each patching a model of their own work side by side, as
        // they do in `_run` (see `ModelPtr`).
        let model_ptr = ModelPtr(&mut slf.inner as *mut Model);
        let new_model = py
            .allow_threads(move || {
                // Capture the whole wrapper, not its non-`Send` field.
                let model_ptr = model_ptr;
                let model: &Model = unsafe { &*model_ptr.0 };
                match mode {
                    PatchMode::Merge => patch_merge(model, patch_string),
                    PatchMode::Replace => patch_replace(model, patch_string),
                    PatchMode::Delete => patch_delete(model, patch_string, false),
                    PatchMode::DeleteMissingOk => patch_delete(model, patch_string, true),
                }
            })
            .map_err(|e| patch_err_to_py(py, e))?;
        slf.inner = new_model;
        slf.has_run = false;
        Ok(slf)
    }

    /// Retrieve the model's output time series after a run.
    ///
    /// Returns
    ///     - start: i64 (real, unwrapped epoch seconds)
    ///     - step: u64
    ///     - size: usize
    ///     - [(name, array), ...] - one entry per requested output, in request
    ///       order. A `dict` would silently collapse repeated names into one
    ///       entry, so this returns a list instead: requesting the same
    ///       output twice must come back as two (identical) entries, not one.
    #[pyo3(signature = (names, missing_ok=false))]
    fn _get_outputs<'py>(
        &mut self,
        py: Python<'py>,
        names: Option<Vec<String>>,
        missing_ok: bool,
    ) -> PyResult<(i64, u64, usize, Vec<(String, Bound<'py, PyArray1<f64>>)>)> {
        if !self.has_run {
            return Err(error::new_kalix_runtime_error(
                py,
                "The model has not been run yet (loading/patching invalidates the results). \
                 Call run() before get_outputs()",
            ));
        }
        let outputs = self
            .inner
            .get_output_series(names, missing_ok)
            .map_err(|e| output_err_to_py(py, e))?;
        let (start, step, size) = match outputs.first() {
            Some(first) => (
                wrap_to_i64(first.start_timestamp),
                first.step_size,
                first.values.len(),
            ),
            None => (0i64, 0u64, 0usize),
        };
        let series_list = outputs
            .into_iter()
            .map(|ts| (ts.name.clone(), ts.values.clone().into_pyarray_bound(py)))
            .collect();
        Ok((start, step, size, series_list))
    }

    /// Per-node mass balance (ML/timestep) after a run, as parallel lists:
    /// node names, node type names, and values, all in the same report order
    /// as `generate_mass_balance_report` (`Model::get_mass_balance_data`).
    fn _get_mass_balance<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<(Vec<String>, Vec<String>, Vec<f64>)> {
        if !self.has_run {
            return Err(error::new_kalix_runtime_error(
                py,
                "The model has not been run yet (loading/patching invalidates the results). \
                 Call run() before get_mass_balance()",
            ));
        }
        let data = self.inner.get_mass_balance_data();
        let mut names = Vec::with_capacity(data.len());
        let mut types = Vec::with_capacity(data.len());
        let mut values = Vec::with_capacity(data.len());
        for (name, type_name, value) in data {
            names.push(name);
            types.push(type_name);
            values.push(value);
        }
        Ok((names, types, values))
    }

    fn _sections<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        Ok(PyList::new_bound(
            py,
            model_query::list_sections(&self.inner),
        ))
    }

    /// Returns the named section as `{property: value}`, or `None` if the
    /// section doesn't exist. A bare (list-style) line comes back with an
    /// empty-string value, matching `IniProperty::value`'s own convention.
    fn _get_section<'py>(
        &self,
        py: Python<'py>,
        section_name: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let Some(section) = model_query::get_section(&self.inner, section_name) else {
            return Err(error::new_kalix_key_error(
                py,
                format!("No such section: {section_name}"),
            ));
        };
        let dict = PyDict::new_bound(py);
        for property in &section.properties {
            dict.set_item(&property.key, &property.value)?;
        }
        Ok(dict)
    }

    fn _has_section(&self, section_name: &str) -> PyResult<bool> {
        Ok(model_query::has_section(&self.inner, section_name))
    }

    fn _get_property(
        &self,
        py: Python<'_>,
        section_name: &str,
        property_name: &str,
    ) -> PyResult<String> {
        if !model_query::has_section(&self.inner, section_name) {
            return Err(error::new_kalix_key_error(
                py,
                format!("No such section: {section_name:?}"),
            ));
        }
        model_query::get_property(&self.inner, section_name, property_name).ok_or_else(|| {
            error::new_kalix_key_error(
                py,
                format!("No such property: {section_name:?}.{property_name:?}"),
            )
        })
    }

    fn _get_property_by_designation<'py>(
        &self,
        py: Python<'py>,
        property_designation: &str,
    ) -> PyResult<String> {
        model_query::get_property_by_designation(&self.inner, property_designation).map_err(|e| {
            match e {
                // A ValueError from the user supplied string - not related to
                // the engine so does not return a KalixError
                model_query::PropertyLookupError::InvalidFormat(designation) => {
                    PyValueError::new_err(format!(
                        "Not a valid '<section>.<property>' designation: {designation:?}"
                    ))
                }
                model_query::PropertyLookupError::NoSuchSection(section_name) => {
                    error::new_kalix_key_error(py, format!("No such section: {section_name:?}"))
                }
                model_query::PropertyLookupError::NoSuchProperty {
                    section_name,
                    property_name,
                } => error::new_kalix_key_error(
                    py,
                    format!("No such property: {section_name:?}.{property_name:?}"),
                ),
            }
        })
    }

    fn _to_string<'py>(&self, py: Python<'py>) -> PyResult<String> {
        self.inner
            .get_ini_string()
            .map_err(|msg| error::new_kalix_runtime_error(py, msg))
    }

    fn _save<'py>(
        slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        filename: &str,
    ) -> PyResult<PyRefMut<'py, Self>> {
        // Note: model.save_ini_to_file returns Err(String) for both "no attached
        // INI document" and actual write failures - check the former up front so
        // the two cases surface as distinct Python exceptions.
        if slf.inner.ini_document.is_none() {
            return Err(error::new_kalix_runtime_error(
                py,
                "Save called on empty model.",
            ));
        }
        slf.inner
            .save_ini_to_file(filename)
            .map_err(PyIOError::new_err)?;
        Ok(slf)
    }

    /// Read the model's data files again (`reload_data()`). Leaves `self`
    /// untouched on failure: the files are read into a new model, which is
    /// swapped in only when it is sound.
    fn _reload_data<'py>(mut slf: PyRefMut<'py, Self>, py: Python<'py>) -> PyResult<PyRefMut<'py, Self>> {
        // As for a patch or a save: an empty model has nothing to act on.
        if slf.inner.ini_document.is_none() {
            return Err(error::new_kalix_runtime_error(
                py,
                "Reload called on empty model - load one first.",
            ));
        }
        // The GIL is released while the files are read (see `ModelPtr`).
        let model_ptr = ModelPtr(&mut slf.inner as *mut Model);
        let reloaded = py
            .allow_threads(move || {
                // Capture the whole wrapper, not its non-`Send` field.
                let model_ptr = model_ptr;
                let model: &Model = unsafe { &*model_ptr.0 };
                model_input_swap::reload_data(model)
            })
            .map_err(|e| io_err_to_py(e.with_context("Failed to reload data: ")))?;
        slf.inner = reloaded;
        slf.has_run = false;
        Ok(slf)
    }

    /// Supply in-memory data for a declared `[data]` alias (`set_input()`).
    ///
    /// - `column_names`: one per array in `values_per_column`.
    /// - `timestamps_unix_seconds`: 1-D numpy array (int64) of Unix seconds;
    ///   must be regular, same rule as `_write_pixie_raw`.
    /// - `values_per_column`: list of 1-D numpy arrays (float64), same length
    ///   as `timestamps_unix_seconds`.
    ///
    /// Resets `has_run`, same as `_patch`: supplying new data invalidates any
    /// prior run's results.
    fn _set_input<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        alias: &str,
        column_names: Vec<String>,
        timestamps_unix_seconds: PyReadonlyArray1<i64>,
        values_per_column: Vec<PyReadonlyArray1<f64>>,
    ) -> PyResult<PyRefMut<'py, Self>> {
        if column_names.len() != values_per_column.len() {
            return Err(PyValueError::new_err(
                "column_names and values_per_column must have the same length",
            ));
        }
        if column_names.is_empty() {
            return Err(PyValueError::new_err("set_input() needs at least one column"));
        }
        let ts = timestamps_unix_seconds.as_slice()?;

        // Fewer than two rows gives step 0, as the CSV reader does; the engine rejects it.
        let step_size: u64 = if ts.len() >= 2 {
            let diff = ts[1] - ts[0];
            if diff <= 0 {
                return Err(PyValueError::new_err(
                    "Timestamps must be strictly increasing",
                ));
            }
            diff as u64
        } else {
            0
        };
        for i in 2..ts.len() {
            if (ts[i] - ts[i - 1]) as u64 != step_size {
                return Err(PyValueError::new_err(format!(
                    "Irregular timestep at index {}: expected step {}, got {}",
                    i,
                    step_size,
                    ts[i] - ts[i - 1]
                )));
            }
        }
        let start_timestamp = ts.first().map_or(0, |&t| wrap_to_u64(t));

        let mut columns = Vec::with_capacity(column_names.len());
        for (name, arr) in column_names.into_iter().zip(values_per_column.iter()) {
            let values_slice = arr.as_slice()?;
            if values_slice.len() != ts.len() {
                return Err(PyValueError::new_err(format!(
                    "Column '{}' has {} values, expected {}",
                    name,
                    values_slice.len(),
                    ts.len()
                )));
            }
            columns.push(model_input_swap::InMemoryColumn {
                name,
                values: values_slice.to_vec(),
            });
        }

        model_input_swap::set_input(&mut slf.inner, alias, start_timestamp, step_size, columns)
            .map_err(|e| set_input_err_to_py(py, e))?;
        slf.has_run = false;
        Ok(slf)
    }
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_read_pixie_raw, m)?)?;
    m.add_function(wrap_pyfunction!(_list_pixie_raw, m)?)?;
    m.add_function(wrap_pyfunction!(_write_pixie_raw, m)?)?;
    m.add_function(wrap_pyfunction!(_convert_file_raw, m)?)?;
    m.add_function(wrap_pyfunction!(_simulate_from_file, m)?)?;
    m.add_function(wrap_pyfunction!(_optimise_from_file, m)?)?;
    m.add_class::<PyModel>()?;
    m.add_class::<PatchMode>()?;
    error::register(m)?;
    Ok(())
}
