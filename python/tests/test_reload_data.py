"""Tests for the rule that a patch keeps the inputs it does not change, and
for Model.reload_data(), which reads the data files again."""
from __future__ import annotations

import textwrap

import pandas as pd
import pytest

import kalix

SERIES = "node.src.dsflow"


def _write_data(path, value):
    rows = "".join(f"2000-01-0{day},{value}\n" for day in range(1, 6))
    path.write_text("Date,flow\n" + rows)


def _frame(value):
    index = pd.date_range("2000-01-01", periods=5, freq="D")
    return pd.DataFrame({"flow": [float(value)] * 5}, index=index)


@pytest.fixture
def model(tmp_path) -> kalix.Model:
    _write_data(tmp_path / "rain.csv", 1)
    (tmp_path / "model.ini").write_text(textwrap.dedent("""\
        [kalix]
        start = 2000-01-01
        end = 2000-01-05

        [const]
        k = 1

        [data]
        rain = ./rain.csv

        [node.src]
        type = inflow
        loc = 0, 0
        inflow = const.k * data.rain.by_name.flow

        [outputs]
        node.src.dsflow
        """))
    return kalix.load_file(tmp_path / "model.ini")


def _total(model):
    return float(model.run().get_outputs(SERIES).iloc[:, 0].sum())


def test_a_file_edited_on_disk_is_not_read_by_run_or_by_patch(model, tmp_path):
    assert _total(model) == 5
    _write_data(tmp_path / "rain.csv", 2)
    assert _total(model) == 5
    model.patch({"const": {"k": 3}})
    assert _total(model) == 15


def test_reload_data_reads_the_file_again_and_keeps_patches(model, tmp_path):
    model.patch({"const": {"k": 3}})
    _write_data(tmp_path / "rain.csv", 2)
    assert model.reload_data() is model
    assert _total(model) == 30
    assert model.get("const.k") == "3"


def test_reload_data_clears_the_results_of_an_earlier_run(model):
    model.run()
    model.get_outputs()
    model.reload_data()
    with pytest.raises(kalix.KalixRuntimeError, match="has not been run"):
        model.get_outputs()


def test_a_patch_reads_a_file_when_it_changes_the_data_line(model, tmp_path):
    _write_data(tmp_path / "rain.csv", 2)
    _write_data(tmp_path / "other.csv", 10)
    model.patch({"data": {"rain": "./other.csv"}})
    assert _total(model) == 50
    # Pointing back at the first file is a change too, so it is read now.
    model.patch({"data": {"rain": "./rain.csv"}})
    assert _total(model) == 10


def test_a_patch_keeps_data_supplied_over_a_file(model):
    """Before this rule a patch put the file's data back, with no error."""
    model.set_input("rain", _frame(7))
    assert _total(model) == 35
    model.patch({"const": {"k": 2}})
    assert _total(model) == 70
    # The text still names the file.
    assert model.get("data.rain") == "./rain.csv"


def test_reload_data_leaves_supplied_data_alone(model, tmp_path):
    model.set_input("rain", _frame(7))
    _write_data(tmp_path / "rain.csv", 2)
    model.reload_data()
    assert _total(model) == 35
    # Changing the input's line goes back to a file.
    _write_data(tmp_path / "other.csv", 10)
    model.patch({"data": {"rain": "./other.csv"}})
    assert _total(model) == 50


def test_reload_data_failure_leaves_the_model_untouched(model, tmp_path):
    (tmp_path / "rain.csv").unlink()
    with pytest.raises(OSError):
        model.reload_data()
    assert _total(model) == 5

    (tmp_path / "rain.csv").write_text("Date,renamed\n2000-01-01,2\n2000-01-02,2\n")
    with pytest.raises(kalix.ModelValidationError):
        model.reload_data()
    assert _total(model) == 5


def test_a_copy_has_its_own_data(model, tmp_path):
    copy = model.copy()
    _write_data(tmp_path / "rain.csv", 2)
    copy.reload_data()
    assert _total(copy) == 10
    assert _total(model) == 5


def test_threads_each_patching_a_copy_get_their_own_results(model):
    """patch() releases the GIL, as run() does. Each thread works on a copy."""
    import threading

    totals = {}

    def work(k):
        own = model.copy()
        for _ in range(50):
            own.patch({"const": {"k": k}})
            total = _total(own)
        totals[k] = total

    threads = [threading.Thread(target=work, args=(k,)) for k in range(1, 9)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert totals == {k: 5.0 * k for k in range(1, 9)}
    assert _total(model) == 5
