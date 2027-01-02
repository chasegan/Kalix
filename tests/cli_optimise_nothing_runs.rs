//! Runs the `kalix` binary, because the exit status and the files left behind
//! are what a script or CI job sees.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MODEL: &str = "\
[kalix]
start = 2020-01-01
end = 2020-01-10

[node.g]
type = gr4j
loc = 0, 0
area = 10
rain = 5
evap = 2
params = 350, 0, 90, 1.7

[outputs]
node.g.dsflow
";

const OBSERVED: &str = "\
Date,obs
2020-01-01,1
2020-01-02,2
2020-01-03,3
2020-01-04,4
2020-01-05,5
2020-01-06,4
2020-01-07,3
2020-01-08,2
2020-01-09,1
2020-01-10,1
";

/// An optimisation of x4 alone, over `x4_range`.
fn config(dir: &Path, x4_range: &str) -> String {
    format!("\
[optimisation]
objective_expression = term1
output_file = {results}
algorithm = DE
population_size = 8
termination_evaluations = 40
n_threads = 1
random_seed = 1

[term.term1]
simulated = node.g.dsflow
observed_file = {observed}
observed_series = obs
statistic = RMSE

[parameters]
node.g.x4 = lin_range(g(1), {x4_range})
", results = dir.join("results.txt").display(), observed = dir.join("observed.csv").display())
}

fn optimise(dir: &Path, x4_range: &str) -> Output {
    fs::create_dir_all(dir).unwrap();
    for leftover in ["saved.ini", "results.txt"] {
        let _ = fs::remove_file(dir.join(leftover));
    }
    fs::write(dir.join("model.ini"), MODEL).unwrap();
    fs::write(dir.join("observed.csv"), OBSERVED).unwrap();
    fs::write(dir.join("config.ini"), config(dir, x4_range)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_kalix"))
        .arg("optimise").arg(dir.join("config.ini")).arg(dir.join("model.ini"))
        .arg("-s").arg(dir.join("saved.ini")).arg("--quiet")
        .output().expect("kalix runs")
}

#[test]
fn an_optimisation_that_finds_a_model_saves_it_and_exits_zero() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("optimise_finds_a_model");
    let output = optimise(&dir, "0.5, 3");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(dir.join("saved.ini").exists());
    assert!(dir.join("results.txt").exists());
}

/// GR4J cannot run with a negative x4, so every candidate is infeasible.
#[test]
fn an_optimisation_where_nothing_runs_saves_nothing_and_exits_one() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("optimise_nothing_runs");
    let output = optimise(&dir, "-3, -1");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("no candidate could be run"), "{output:?}");
    assert!(!dir.join("saved.ini").exists(), "a model that cannot run was saved");
    assert!(!dir.join("results.txt").exists(), "results were written for a run that found nothing");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Optimized Parameters"), "{output:?}");
}

/// The same rule where Python's `kalix.optimise` gets its result: the call
/// fails, and nothing is written.
#[test]
fn optimise_from_file_fails_and_writes_nothing_when_nothing_runs() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("optimise_from_file_nothing_runs");
    fs::create_dir_all(&dir).unwrap();
    for leftover in ["saved.ini", "results.txt"] {
        let _ = fs::remove_file(dir.join(leftover));
    }
    fs::write(dir.join("model.ini"), MODEL).unwrap();
    fs::write(dir.join("observed.csv"), OBSERVED).unwrap();
    fs::write(dir.join("config.ini"), config(&dir, "-3, -1")).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();

    let error = kalix::run::optimise_from_file(
        &path("config.ini"), Some(&path("model.ini")), Some(&path("saved.ini")), None)
        .err().expect("an optimisation in which nothing runs fails");
    assert!(error.contains("all initial evaluations failed"), "{error}");
    assert!(error.contains("No candidate could be run"), "{error}");
    assert!(!dir.join("saved.ini").exists());
    assert!(!dir.join("results.txt").exists());

    // With a range that can run, the same call succeeds and writes both.
    fs::write(dir.join("config.ini"), config(&dir, "0.5, 3")).unwrap();
    let outcome = kalix::run::optimise_from_file(
        &path("config.ini"), Some(&path("model.ini")), Some(&path("saved.ini")), None).unwrap();
    assert!(outcome.success);
    assert!(dir.join("saved.ini").exists());
    assert!(dir.join("results.txt").exists());
}
