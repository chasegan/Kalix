//! Runs the `kalix` binary, because the exit status is what a script or CI job sees.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const MODEL: &str = "\
[kalix]
start = 2020-01-01
end = 2020-01-03

[node.a]
type = inflow
loc = 0, 0
inflow = 5
ds_1 = b

[node.b]
type = gauge
loc = 1, 0
";

fn simulate(model: &PathBuf, option: &str, report: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kalix"))
        .arg("simulate").arg(model).arg(option).arg(report)
        .output().expect("kalix runs")
}

#[test]
fn verify_mass_balance_exits_with_the_result() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verify_mass_balance");
    fs::create_dir_all(&dir).unwrap();
    let model = dir.join("model.ini");
    let report = dir.join("report.txt");
    fs::write(&model, MODEL).unwrap();

    let written = simulate(&model, "-m", &report);
    assert_eq!(written.status.code(), Some(0), "{written:?}");

    let same = simulate(&model, "-v", &report);
    assert_eq!(same.status.code(), Some(0), "{same:?}");

    let text = fs::read_to_string(&report).unwrap();
    let changed = dir.join("changed.txt");
    let edited = text.replace("a, 5", "a, 6");
    assert_ne!(edited, text, "the report has no 'a, 5' to change:\n{text}");
    fs::write(&changed, edited).unwrap();
    let differs = simulate(&model, "-v", &changed);
    assert_eq!(differs.status.code(), Some(1), "{differs:?}");
    assert!(String::from_utf8_lossy(&differs.stderr).contains("FAILED"), "{differs:?}");

    let missing = simulate(&model, "-v", &dir.join("no_such_report.txt"));
    assert_eq!(missing.status.code(), Some(1), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Could not read mass balance report"), "{missing:?}");
}
