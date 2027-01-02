"""Tests for kalix.optimise (the stateless, file-to-result calibration entry).

Uses a tiny self-contained Beale-function model: a single inflow node whose
inflow expression *is* the Beale function of two constants, minimised at
(x, y) = (3, 0.5) with value 0. No external input data is required, so the
fixtures are generated inline and the test runs in well under a second.
"""
from __future__ import annotations

import io
import re
import sys
import textwrap

import pytest

import kalix
import kalix.opt as opt


def _constant(ini: str, name: str) -> float:
    """Pull the numeric value of a `[const]` entry from a model INI string."""
    m = re.search(rf"^{re.escape(name)}\s*=\s*([-\d.eE+]+)", ini, re.MULTILINE)
    assert m is not None, f"{name} not found in optimised model INI"
    return float(m.group(1))

# The Beale function as a kalix inflow expression over constants const.x, const.y.
_BEALE_MODEL = textwrap.dedent("""\
    [kalix]
    start = 2000-01-01T00:00:00
    end = 2000-01-10T00:00:00

    [const]
    x = 0.46
    y = 0.34

    [node.my_node]
    loc = 0,0
    type = inflow
    inflow = (1.5 - const.x + const.x*const.y)^2 + (2.25 - const.x + const.x * const.y^2)^2 + (2.625 - const.x + const.x * const.y^3)^2

    [outputs]
    node.my_node.ds_1
""")


def _write_fixtures(tmp_path, *, model_file_in_config=True):
    """Write model, observed-zeros, and config files; return the config path."""
    model = tmp_path / "beale_model.ini"
    model.write_text(_BEALE_MODEL)

    zeros = tmp_path / "zeros.csv"
    lines = ["Datetime,obs"] + [f"2000-01-{d:02d},0.0" for d in range(1, 11)]
    zeros.write_text("\n".join(lines) + "\n")

    # Own template line, no trailing newline — keeps indentation uniform so
    # textwrap.dedent works; an empty value just leaves a blank line (ignored).
    model_line = f"model_file = {model}" if model_file_in_config else ""
    cfg = tmp_path / "opt.ini"
    cfg.write_text(textwrap.dedent(f"""\
        [optimisation]
        {model_line}
        objective_expression = term1
        algorithm = SCE
        complexes = 4
        termination_evaluations = 2000
        n_threads = 1
        random_seed = 12345

        [term.term1]
        simulated = node.my_node.ds_1
        observed_file = {zeros}
        observed_series = 1
        statistic = MAE

        [parameters]
        const.x = lin_range(g(1),-4.5,4.5)
        const.y = lin_range(g(2),-4.5,4.5)
    """))
    return cfg, model


def test_optimise_finds_beale_minimum(tmp_path):
    cfg, _ = _write_fixtures(tmp_path)
    res = kalix.optimise(cfg)

    assert set(res) == {
        "best_objective", "n_evaluations", "success",
        "message", "parameters", "parameters_from_ratios", "optimised_model_ini",
    }
    assert res["parameters_from_ratios"] == {}, "constants are not ratios"
    assert isinstance(res["best_objective"], float)
    assert isinstance(res["n_evaluations"], int) and res["n_evaluations"] > 0
    assert res["success"] is True
    assert isinstance(res["message"], str)

    # Beale minimum is at (3, 0.5) with objective 0.
    assert res["best_objective"] == pytest.approx(0.0, abs=1e-3)
    assert res["parameters"]["const.x"] == pytest.approx(3.0, abs=1e-2)
    assert res["parameters"]["const.y"] == pytest.approx(0.5, abs=1e-2)


def test_optimise_returns_optimised_model_ini(tmp_path):
    cfg, _ = _write_fixtures(tmp_path)
    res = kalix.optimise(cfg)

    ini = res["optimised_model_ini"]
    assert isinstance(ini, str) and "[const]" in ini
    # The tuned constants are serialised back into the model string and match
    # the returned physical parameters (value-formatting-agnostic).
    assert _constant(ini, "x") == pytest.approx(res["parameters"]["const.x"])
    assert _constant(ini, "y") == pytest.approx(res["parameters"]["const.y"])


def test_optimise_save_model_writes_file(tmp_path):
    cfg, _ = _write_fixtures(tmp_path)
    out = tmp_path / "tuned.ini"
    res = kalix.optimise(cfg, save_model=out)

    assert out.exists()
    saved = out.read_text()
    assert saved == res["optimised_model_ini"]


def test_optimise_model_file_override(tmp_path):
    """A config without model_file still runs when model_file is passed in."""
    cfg, model = _write_fixtures(tmp_path, model_file_in_config=False)
    res = kalix.optimise(cfg, model_file=model)
    assert res["success"] is True


def test_optimise_missing_model_raises(tmp_path):
    """No model_file in config and none passed → a clear error."""
    cfg, _ = _write_fixtures(tmp_path, model_file_in_config=False)
    with pytest.raises(RuntimeError, match="model_file"):
        kalix.optimise(cfg)


def test_optimise_raises_on_missing_config(tmp_path):
    with pytest.raises(RuntimeError):
        kalix.optimise(tmp_path / "does_not_exist.ini")


def test_optimise_requires_keyword_model_file(tmp_path):
    """model_file and save_model are keyword-only, mirroring the CLI's flags."""
    cfg, model = _write_fixtures(tmp_path, model_file_in_config=False)
    with pytest.raises(TypeError):
        # pylint: disable=too-many-function-args
        kalix.optimise(cfg, model)  # type: ignore


# --- progress reporting -----------------------------------------------------

def test_optimise_progress_callback_receives_dicts(tmp_path):
    """A callable is invoked during the run with well-formed progress dicts."""
    cfg, _ = _write_fixtures(tmp_path)
    seen: list[dict] = []
    res = kalix.optimise(cfg, progress=seen.append)

    assert res["success"] is True
    assert len(seen) >= 1
    for p in seen:
        assert set(p) == {"n_evaluations", "best_objective", "elapsed_seconds"}
        assert isinstance(p["n_evaluations"], int)
        assert isinstance(p["best_objective"], float)
        assert isinstance(p["elapsed_seconds"], float)


def test_optimise_progress_false_runs_silent(tmp_path, capsys):
    """progress=False produces no output."""
    cfg, _ = _write_fixtures(tmp_path)
    res = kalix.optimise(cfg, progress=False)

    assert res["success"] is True
    captured = capsys.readouterr()
    assert captured.out == "" and captured.err == ""


def test_optimise_progress_callback_exception_swallowed(tmp_path):
    """A callback that raises must not abort the optimisation."""
    cfg, _ = _write_fixtures(tmp_path)

    def boom(_p):
        raise RuntimeError("boom")

    res = kalix.optimise(cfg, progress=boom)
    assert res["success"] is True
    assert res["best_objective"] == pytest.approx(0.0, abs=1e-3)


def test_throttle_fires_once_within_interval():
    fired: list[int] = []
    # pylint: disable=protected-access
    throttled = opt._throttle(lambda p: fired.append(p["n_evaluations"]), min_interval=10.0)
    for n in (1, 2, 3):
        throttled({"n_evaluations": n, "best_objective": 0.0, "elapsed_seconds": 0.0})
    assert fired == [1]


def test_default_reporter_silent_when_non_interactive(monkeypatch):
    """No notebook and no TTY → no reporter (run stays silent)."""
    monkeypatch.setattr(opt, "_in_notebook", lambda: False)

    class NonTTY(io.StringIO):
        def isatty(self):
            return False

    monkeypatch.setattr(sys, "stderr", NonTTY())
    # pylint: disable=protected-access
    assert opt._default_reporter() is None


def test_default_reporter_writes_line_to_tty(monkeypatch):
    """In an interactive terminal the reporter rewrites a status line on stderr."""
    monkeypatch.setattr(opt, "_in_notebook", lambda: False)

    class TTY(io.StringIO):
        def isatty(self):
            return True

    fake = TTY()
    monkeypatch.setattr(sys, "stderr", fake)
    # pylint: disable=protected-access
    report = opt._default_reporter()
    assert report is not None
    report({"n_evaluations": 10, "best_objective": 1.5, "elapsed_seconds": 0.1})
    assert "Optimising" in fake.getvalue()


# A GR4J catchment on constant rain. GR4J cannot run with x4 of zero or less.
_GR4J_MODEL = textwrap.dedent("""\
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
    """)


def _write_gr4j_fixtures(tmp_path, x4_range):
    (tmp_path / "model.ini").write_text(_GR4J_MODEL)
    rows = "\n".join(f"2020-01-{day:02d},{flow}" for day, flow in enumerate([1, 2, 3, 4, 5, 4, 3, 2, 1, 1], 1))
    (tmp_path / "observed.csv").write_text("Date,obs\n" + rows + "\n")
    cfg = tmp_path / "opt.ini"
    cfg.write_text(textwrap.dedent(f"""\
        [optimisation]
        objective_expression = term1
        output_file = {tmp_path / "results.txt"}
        model_file = {tmp_path / "model.ini"}
        algorithm = DE
        population_size = 8
        termination_evaluations = 40
        n_threads = 1
        random_seed = 1

        [term.term1]
        simulated = node.g.dsflow
        observed_file = {tmp_path / "observed.csv"}
        observed_series = obs
        statistic = RMSE

        [parameters]
        node.g.x4 = lin_range(g(1), {x4_range})
        """))
    return cfg


def test_optimise_raises_when_no_candidate_could_run(tmp_path):
    """Every x4 in the range is infeasible, so there is no optimised model."""
    cfg = _write_gr4j_fixtures(tmp_path, "-3, -1")
    out = tmp_path / "tuned.ini"
    with pytest.raises(RuntimeError, match="No candidate could be run"):
        kalix.optimise(cfg, save_model=out, progress=False)
    assert not out.exists()
    assert not (tmp_path / "results.txt").exists()


def test_optimise_returns_success_when_a_candidate_runs(tmp_path):
    """The same model over a range it can run with: the control for the test above."""
    cfg = _write_gr4j_fixtures(tmp_path, "0.5, 3")
    out = tmp_path / "tuned.ini"
    result = kalix.optimise(cfg, save_model=out, progress=False)
    assert result["success"] is True
    assert out.exists()
    assert (tmp_path / "results.txt").exists()
