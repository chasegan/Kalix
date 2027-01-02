"""Tests for Model.list_exposed_params / get_exposed_params / set_exposed_params.

Uses the repo's `linked_model` example, as test_model.py does. It has a GR4J
node and a Sacramento node, so it covers a plain parameter and a ratio.
"""
from __future__ import annotations

import math
from pathlib import Path

import pytest

import kalix

_REPO_ROOT = Path(__file__).resolve().parents[2]
_MODEL_INI = _REPO_ROOT / "src/tests/example_models/4/linked_model.ini"

pytestmark = pytest.mark.skipif(
    not _MODEL_INI.exists(), reason=f"example model not found at {_MODEL_INI}"
)

GR4J = "node.my_gr4j_node"
SAC = "node.my_sacr_node"

_CONST_MODEL = """\
[kalix]
start = 2000-01-01T00:00:00
end = 2000-01-10T00:00:00

[const]
scale = 2   # a comment to keep

[node.src]
type = inflow
loc = 0, 0
inflow = const.scale * 10

[outputs]
node.src.ds_1
"""


@pytest.fixture
def model() -> kalix.Model:
    return kalix.load_file(str(_MODEL_INI))


def test_list_gives_node_addresses(model):
    addresses = model.list_exposed_params()
    assert f"{GR4J}.x1" in addresses
    assert f"{SAC}.sarvaonpctim" in addresses
    # A ratio is offered in place of the parameter it sets.
    assert f"{SAC}.sarva" not in addresses


def test_get_with_no_argument_reads_every_listed_address(model):
    values = model.get_exposed_params()
    assert list(values) == model.list_exposed_params()
    assert all(isinstance(v, float) for v in values.values())


def test_get_takes_one_address_or_several(model):
    one = model.get_exposed_params(f"{GR4J}.x1")
    assert list(one) == [f"{GR4J}.x1"]
    two = model.get_exposed_params([f"{GR4J}.x4", f"{GR4J}.x1"])
    assert list(two) == [f"{GR4J}.x4", f"{GR4J}.x1"]
    assert two[f"{GR4J}.x1"] == one[f"{GR4J}.x1"]


def test_get_unknown_address_raises_key_error(model):
    for address in [f"{GR4J}.x9", "node.nobody.x1", "const.nothing", "not an address"]:
        with pytest.raises(kalix.KalixKeyError):
            model.get_exposed_params(address)


def test_set_returns_same_instance_and_reads_back(model):
    assert model.set_exposed_params({f"{GR4J}.x1": 123.5}) is model
    assert model.get_exposed_params(f"{GR4J}.x1") == {f"{GR4J}.x1": 123.5}


def test_set_matches_the_same_change_made_by_patch(model):
    by_patch = model.copy().patch({GR4J: {"params": "120.25, -1.5, 80, 2.125"}}).run()
    by_address = model.copy().set_exposed_params({
        f"{GR4J}.x1": 120.25, f"{GR4J}.x2": -1.5, f"{GR4J}.x3": 80, f"{GR4J}.x4": 2.125,
    }).run()
    unchanged = model.run()

    a, b, c = by_patch.get_outputs(), by_address.get_outputs(), unchanged.get_outputs()
    assert a.equals(b)
    assert not a.equals(c)


def test_the_model_text_follows_a_set(model, monkeypatch):
    model.set_exposed_params({f"{GR4J}.x1": 120.25})
    assert model.get(f"{GR4J}.params").startswith("120.25,")
    assert "120.25," in model.to_string()
    # The text is the model that runs. A model string finds its data files
    # from the current folder.
    monkeypatch.chdir(_MODEL_INI.parent)
    reloaded = kalix.load_string(model.to_string())
    assert reloaded.get_exposed_params(f"{GR4J}.x1") == {f"{GR4J}.x1": 120.25}


def test_a_later_patch_keeps_what_was_set(model):
    model.set_exposed_params({f"{GR4J}.x1": 120.25})
    model.patch({GR4J: {"area": 55}})
    assert model.get_exposed_params(f"{GR4J}.x1") == {f"{GR4J}.x1": 120.25}


def test_a_copy_keeps_what_was_set(model):
    model.set_exposed_params({f"{GR4J}.x1": 120.25})
    copy = model.copy()
    assert copy.get_exposed_params(f"{GR4J}.x1") == {f"{GR4J}.x1": 120.25}
    assert "120.25," in copy.to_string()
    # And is independent of the original.
    copy.set_exposed_params({f"{GR4J}.x1": 99})
    assert model.get_exposed_params(f"{GR4J}.x1") == {f"{GR4J}.x1": 120.25}


def test_set_clears_the_results_of_an_earlier_run(model):
    model.run()
    model.get_outputs()
    model.set_exposed_params({f"{GR4J}.x1": 120.25})
    with pytest.raises(kalix.KalixError):
        model.get_outputs()


def test_a_ratio_uses_the_denominator_given_with_it(model):
    # The ratio is written first. It is still worked out from the new pctim.
    model.set_exposed_params({f"{SAC}.sarvaonpctim": 0.5, f"{SAC}.pctim": 0.08})
    values = model.get_exposed_params([f"{SAC}.sarva", f"{SAC}.pctim", f"{SAC}.sarvaonpctim"])
    assert values[f"{SAC}.pctim"] == 0.08
    assert values[f"{SAC}.sarva"] == pytest.approx(0.04, abs=1e-15)
    assert values[f"{SAC}.sarvaonpctim"] == pytest.approx(0.5, abs=1e-15)


def test_a_ratio_over_zero_reads_as_nan(model):
    model.set_exposed_params({f"{SAC}.pctim": 0.0})
    assert math.isnan(model.get_exposed_params(f"{SAC}.sarvaonpctim")[f"{SAC}.sarvaonpctim"])
    with pytest.raises(kalix.ModelValidationError):
        model.set_exposed_params({f"{SAC}.sarvaonpctim": 0.5})


def test_set_unknown_address_raises_and_leaves_model_untouched(model):
    before = model.to_string()
    for address in [f"{GR4J}.x9", "node.nobody.x1", "const.nothing"]:
        with pytest.raises(kalix.KalixKeyError):
            model.set_exposed_params({f"{GR4J}.x1": 1.0, address: 1.0})
    assert model.to_string() == before
    assert "nothing" not in model.to_string()


def test_set_addresses_that_clash_raises_and_leaves_model_untouched(model):
    before = model.to_string()
    with pytest.raises(kalix.ModelValidationError):
        model.set_exposed_params({f"{GR4J}.x1": 1.0, f"{SAC}.sarvaonpctim": 0.5, f"{SAC}.sarva": 0.01})
    with pytest.raises(kalix.ModelValidationError):
        model.set_exposed_params({f"{GR4J}.x1": 1.0, f"{GR4J}.X1": 2.0})
    assert model.to_string() == before


def test_a_value_out_of_range_raises_from_run(model):
    model.set_exposed_params({f"{GR4J}.x4": -1.0})
    with pytest.raises(kalix.KalixError):
        model.run()
    # Set right again, the model runs.
    model.set_exposed_params({f"{GR4J}.x4": 1.5}).run()


def test_constants_are_exposed_and_keep_their_comments():
    model = kalix.load_string(_CONST_MODEL)
    assert model.list_exposed_params() == ["const.scale"]
    before = model.run().get_outputs()

    model.set_exposed_params({"const.scale": 3})
    assert model.get_exposed_params() == {"const.scale": 3.0}
    assert model.get("const.scale") == "3"
    assert "# a comment to keep" in model.to_string()
    after = model.run().get_outputs()
    assert (after.iloc[:, 0] == before.iloc[:, 0] * 1.5).all()


def test_every_reader_of_the_model_sees_a_set(model):
    """The stored document is brought up to date when it is next read."""
    address, line = f"{GR4J}.x1", f"{GR4J}.params"
    for read in [
        lambda m: m.get(line),
        lambda m: m.get_section(GR4J)["params"],
        lambda m: m.to_string(),
        lambda m: m.copy().get(line),
        lambda m: m.patch({GR4J: {"area": 55}}).get(line),
    ]:
        fresh = model.copy().set_exposed_params({address: 120.25})
        assert "120.25," in read(fresh)
        # Set twice with nothing read in between: the last one stands.
        fresh = model.copy().set_exposed_params({address: 1.0}).set_exposed_params({address: 120.25})
        assert "120.25," in read(fresh)


def test_loading_again_discards_what_was_set(model):
    model.set_exposed_params({f"{GR4J}.x1": 120.25})
    model.load_file(str(_MODEL_INI))
    assert "120.25" not in model.get(f"{GR4J}.params")
    assert "120.25" not in model.to_string()


def test_save_writes_what_was_set(model, tmp_path):
    out = tmp_path / "saved.ini"
    model.set_exposed_params({f"{GR4J}.x1": 120.25}).save(out)
    assert "120.25," in out.read_text()
