"""Tests for the rule that a patch keeps the inputs it does not name, and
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


def test_a_file_edited_on_disk_is_not_read_by_run_or_by_a_patch_that_does_not_name_it(model, tmp_path):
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


def test_a_patch_reads_the_file_of_an_input_it_names(model, tmp_path):
    _write_data(tmp_path / "rain.csv", 2)
    _write_data(tmp_path / "other.csv", 10)
    # An unrelated patch does not read the edited file.
    model.patch({"const": {"k": 1}})
    assert _total(model) == 5
    # Naming the line reads it, though the line says nothing new.
    model.patch({"data": {"rain": "./rain.csv"}})
    assert _total(model) == 10
    # Naming it with another file reads that one.
    model.patch({"data": {"rain": "./other.csv"}})
    assert _total(model) == 50


def test_a_patch_keeps_data_supplied_over_a_file(model):
    """Before this rule a patch put the file's data back, with no error."""
    model.set_input("rain", _frame(7))
    assert _total(model) == 35
    model.patch({"const": {"k": 2}})
    assert _total(model) == 70
    # The text still names the file.
    assert model.get("data.rain") == "./rain.csv"


def test_naming_the_line_goes_back_to_the_file_after_set_input(model):
    model.set_input("rain", _frame(7))
    assert _total(model) == 35
    model.patch({"data": {"rain": "./rain.csv"}})
    assert _total(model) == 5


def test_reload_data_leaves_supplied_data_alone(model, tmp_path):
    model.set_input("rain", _frame(7))
    _write_data(tmp_path / "rain.csv", 2)
    model.reload_data()
    assert _total(model) == 35
    # Naming the input's line goes back to the file, as it now is on disk.
    model.patch({"data": {"rain": "./rain.csv"}})
    assert _total(model) == 10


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
    """Each thread works on a copy of the model, and gets its own results."""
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


def _refusals_while(model, slow_call, passes=300):
    """Count how often a second thread is refused the model while `slow_call` holds it.

    A call that kept the GIL would make the second thread wait, and it would
    never be refused. A call that releases the GIL lets the second thread in,
    where it finds the model borrowed and is refused with a RuntimeError
    ("Already mutably borrowed", or "Already borrowed" for a call that changes
    the model).
    """
    import threading

    done = threading.Event()
    refusals = 0

    def reach_for_the_model():
        nonlocal refusals
        while not done.is_set():
            try:
                model.has_section("kalix")
            except RuntimeError as e:
                if "borrowed" not in str(e):
                    raise
                refusals += 1

    other = threading.Thread(target=reach_for_the_model)
    other.start()
    try:
        for i in range(passes):
            slow_call(i)
            if refusals:
                break
    finally:
        done.set()
        other.join()
    return refusals


@pytest.fixture
def slow_model(model, tmp_path):
    """The model, with two data files large enough that reading one takes a while."""
    for name, value in (("rain.csv", 1), ("other.csv", 2)):
        days = pd.date_range("2000-01-01", periods=20000, freq="D").strftime("%Y-%m-%d")
        (tmp_path / name).write_text("Date,flow\n" + "".join(f"{day},{value}\n" for day in days))
    return model.reload_data()


def test_patch_releases_the_gil(slow_model):
    # Each patch names a different file, so each one reads a file.
    files = ("./other.csv", "./rain.csv")
    refusals = _refusals_while(slow_model, lambda i: slow_model.patch({"data": {"rain": files[i % 2]}}))
    assert refusals > 0


def test_reload_data_releases_the_gil(slow_model):
    refusals = _refusals_while(slow_model, lambda i: slow_model.reload_data())
    assert refusals > 0


def test_reload_data_after_a_run_gives_the_new_files_period(tmp_path):
    """The file becomes shorter. The model has no start or end of its own."""
    _write_data(tmp_path / "rain.csv", 1)
    (tmp_path / "model.ini").write_text(textwrap.dedent("""\
        [kalix]

        [data]
        rain = ./rain.csv

        [node.src]
        type = inflow
        loc = 0, 0
        inflow = data.rain.by_name.flow

        [outputs]
        node.src.dsflow
        """))
    model = kalix.load_file(tmp_path / "model.ini")
    assert model.run().get_outputs().shape == (5, 1)

    (tmp_path / "rain.csv").write_text("Date,flow\n2000-01-01,2\n2000-01-02,2\n2000-01-03,2\n")
    outputs = model.reload_data().run().get_outputs()
    assert outputs.shape == (3, 1)
    assert float(outputs.iloc[:, 0].sum()) == 6.0


def test_reload_data_on_an_empty_model_raises_as_patch_and_save_do():
    empty = kalix.Model()
    with pytest.raises(kalix.KalixRuntimeError):
        empty.reload_data()
    with pytest.raises(kalix.KalixRuntimeError):
        empty.patch({"const": {"k": 1}})
    with pytest.raises(kalix.KalixRuntimeError):
        empty.save("unused.ini")


def test_naming_a_line_with_a_missing_file_raises_and_leaves_the_model(model, tmp_path):
    model.set_input("rain", _frame(7))
    (tmp_path / "rain.csv").unlink()
    # The file is gone. A patch that does not name it still works.
    model.patch({"const": {"k": 2}})
    assert _total(model) == 70
    # One that names it has to read it.
    with pytest.raises(OSError):
        model.patch({"data": {"rain": "./rain.csv"}})
    assert _total(model) == 70


def test_replacing_the_data_section_goes_back_to_the_files(model):
    model.set_input("rain", _frame(7))
    assert _total(model) == 35
    model.patch({"data": {"rain": "./rain.csv"}}, mode="replace")
    assert _total(model) == 5


def test_patching_another_section_in_any_mode_keeps_supplied_data(model):
    model.set_input("rain", _frame(7))
    model.patch({"const": {"k": 2}}, mode="replace")
    assert _total(model) == 70
    model.patch({"node.extra": {"type": "blackhole", "loc": "5, 5"}})
    model.patch(["node.extra"], mode="delete")
    assert _total(model) == 70


def test_naming_lines_from_a_dict(tmp_path):
    """An unaliased path and a bare alias are named by a key with an empty value."""
    _write_data(tmp_path / "rain.csv", 1)
    (tmp_path / "model.ini").write_text(textwrap.dedent("""\
        [kalix]
        start = 2000-01-01
        end = 2000-01-05

        [data]
        ./rain.csv
        obs =

        [node.src]
        type = inflow
        loc = 0, 0
        inflow = data.rain_csv.by_name.flow + data.obs.by_name.flow

        [outputs]
        node.src.dsflow
        """))
    model = kalix.load_file(tmp_path / "model.ini")
    model.set_input("obs", _frame(10))
    assert _total(model) == 55

    _write_data(tmp_path / "rain.csv", 2)
    model.patch({"data": {"./rain.csv": ""}})
    assert _total(model) == 60

    # Naming the bare alias declares it afresh, so it needs its data again.
    model.patch({"data": {"obs": ""}})
    with pytest.raises(kalix.ModelValidationError, match="declared but not supplied"):
        model.run()
    assert _total(model.set_input("obs", _frame(10))) == 60
