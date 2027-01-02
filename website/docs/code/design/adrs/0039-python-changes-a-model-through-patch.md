---
title: "ADR-0039: Python changes a model through patch, and does not set parameters by address"
---

# ADR-0039: Python changes a model through patch, and does not set parameters by address

- **Status**: Proposed
- **Date**: 2027-01-02
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: python, engine, calibration

## Context and problem statement

The Python package changes a loaded model with `Model.patch()`. A patch edits
the model's text and rebuilds the model from it. The optimiser works
differently. It sets numbers on the loaded model in place, by address
(`node.<name>.<param>`, `const.<name>`), and rebuilds nothing. These are the
[optimisable parameters](../../../docs/optimisable-parameters.md). During this
work they were called "exposed parameters".

Issue [#548](https://github.com/chasegan/Kalix/issues/548) proposed giving
Python the optimiser's route: methods to get and set parameters by address.
The case was speed. A Python loop that sets values and runs many times, as a
sampler from an outside library does, pays for a rebuild on every case.

A first version was built, measured and reviewed. This ADR records why it was
not merged.

## Decision drivers

- Manifesto §2.4: speed is a standing commitment, and a change made for speed
  is measured.
- Manifesto §2.6: off the hot path, clarity leads. Speed is not bought with
  code that is hard to reason about.
- Manifesto §2.7: a feature waits until a use-case exists.
- Manifesto §2.8: once Kalix has one way of doing something, a second way
  must justify itself against the first.
- Manifesto §2.2: the text a modeller reads is the model that runs.

## Considered options

1. **Get and set parameters by address from Python.** Three methods on
   `Model` that read and write the optimiser's addresses in place.
2. **Python changes a model through `patch()` only.** No change.

## Decision

Chosen option: **2**. The second way did not justify itself against the
first.

1. **Python changes a model's parameters through `patch()`.** The package has
   no method that gets or sets a parameter by address in place. This keeps
   one write path, which the Python design note
   (`docs/python_api_spec.md` §1) already states.
2. **The optimisable parameters stay the optimiser's.** They are addresses
   for the `[parameters]` section of an optimisation. Python is not given
   them.
3. **The performance advantage is marginal once a patch keeps its data.**
   The in-place route was up to 2.1 times faster than `patch()` as it then
   was. On the model where the gap was largest, nearly all of it was one
   cost: a patch read the model's data files again.
   [ADR-0040](0040-a-patch-keeps-the-inputs-it-does-not-name.md) removes that
   cost. The measurements are below. This reason rests on ADR-0040 being in
   force.
4. **A sampler written in Python does not need the engine's parameters.**
   Some optimisable parameters are reparameterised for the benefit of the
   built-in optimiser: Sacramento's ratios, the rainfall weights, and the
   slopes of a table. `patch()` cannot set those. A sampler in Python chooses
   its own search space and writes the model's own properties, so it can
   explore any space it wants without them.
5. **It added technical debt.** The review of the first version found these
   costs.
    - A second write path, whose rules differ from those of `patch()`. A
      patch is refused as a whole and leaves the model valid. A set in place
      could be refused on one value after earlier values of the same call
      were written.
    - The model's text falls behind the model. A set in place changes the
      model and not the text kept from load. Every reader of the text then
      has to render the model first, which cost milliseconds for each
      property read on a large model, or the text has to be marked as out of
      date.
    - Values that do not survive being read and set back. A ratio over zero
      has no value, and reading every parameter from one model and setting
      it on another wrote a value that is not a number.
6. **This decision may be overturned.** The balance of the costs and benefits
   in §3 to §5 may change. Overturning it needs a superseding ADR, with new
   measurements on models of the kind modellers run, and with the costs in
   §5 answered. It is not to be done without careful consideration.

### Measurements

The in-place route against `patch()` followed by a run, on one thread, with
`patch()` as it was before ADR-0040.

| Model | `patch` and run, against set in place and run |
| --- | --- |
| One GR4J catchment, 88 years of daily data | 2.1 times slower |
| A river system of 62 nodes and 10 data files | 1.6 times slower |
| 100 Sacramento nodes and 2 data files | 1.05 times slower |
| 500 GR4J nodes | 1.01 times slower |

The gap is large only where the run is short. Reading the data files took
98% of the time of a patch on the first model. With ADR-0040, a patch and a
run take about 1,820 microseconds on that model, where the in-place route
took about 1,780.

### Consequences

- ✅ One way to change a model from Python, with one set of rules.
- ✅ A model's text and the model do not come apart.
- ❌ A Python loop over a small model with large data files paid to read
  those files again on every patch.
  [ADR-0040](0040-a-patch-keeps-the-inputs-it-does-not-name.md) removes
  that cost.
- ❌ Setting a ratio, a rainfall weight or a table slope from Python means
  working out the model's own property and patching that.

## Pros and cons of the options

### Option 1: Get and set parameters by address from Python

- ✅ Fastest for a loop over a small model.
- ✅ Reaches the reparameterised addresses.
- ❌ A second write path with weaker guarantees than `patch()`.
- ❌ The model's text has to be kept in step with the model.
- ❌ Little gain where the run dominates, which is most river system models.

### Option 2: Python changes a model through `patch()` only

- ✅ Nothing new to carry.
- ✅ Every change is checked, and is refused as a whole.
- ❌ A rebuild on every change.

## Worked example

A sweep of one GR4J parameter, through `patch()`:

```python
import kalix

base = kalix.load_file("model.ini")
for x1 in (100, 200, 400):
    model = base.copy().patch({"node.catchment": {"params": f"{x1}, 0.5, 90, 1.7"}})
    flow = model.run().get_outputs("node.catchment.dsflow")
```

A search over the ratio of two Sacramento parameters is written the same
way. The script draws the ratio, works out the parameter it sets, and writes
that into the node's `params` line.

## Enforcement

**Advisory.** The Python design note states one write path. A proposal to add
a setter is answered by citing this ADR.

## Links and references

- Issue: [#548](https://github.com/chasegan/Kalix/issues/548)
- The first version is kept on the branch `feat/exposed-parameters`. It is
  not for merge.
- Related: [ADR-0040](0040-a-patch-keeps-the-inputs-it-does-not-name.md)

## Amendments

*None yet.*
