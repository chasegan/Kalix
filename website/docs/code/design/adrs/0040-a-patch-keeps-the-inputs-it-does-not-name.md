---
title: "ADR-0040: A patch keeps the inputs it does not name, and a loaded model does not watch the disk"
---

# ADR-0040: A patch keeps the inputs it does not name, and a loaded model does not watch the disk

- **Status**: Proposed
- **Date**: 2027-01-02
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: python, engine, io

## Context and problem statement

`Model.patch()` rebuilds the model from its text. The whole model is parsed
and validated again, so an invalid patch is refused and leaves the model as
it was. As part of that rebuild a patch also read every data file from disk
again. Two problems followed.

Data supplied with `set_input()` over an aliased file was lost. The rebuild
read the file, and the supplied data was replaced by the file's with no
error. A fix-up restored supplied data for a bare alias and missed this case.
The Python design note had flagged it as unsettled.

Reading the files was nearly all of a patch's time on a small model. A loop
that patches and runs paid for it on every pass. This cost was the reason
for the proposal that [ADR-0039](0039-python-changes-a-model-through-patch.md)
rejected.

## Decision drivers

- Manifesto §2.3: a wrong answer with no error is the worst outcome.
- Manifesto §2.8: the speed should come from the way Kalix already has.
- Manifesto §2.6: the rule must be one a modeller can be told in a sentence.
- Manifesto §2.2: the model's text still names every input.

## Considered options

1. **Keep every input the patch does not name.** A file is read only when
   the patch writes its `[data]` line.
2. **Keep an input unless its file has changed on disk.** As option 1, with a
   check of each file's size and modified time on every patch.
3. **Leave the rebuild alone and fix only the lost data.**

## Decision

Chosen option: **1**.

1. **A patch keeps every input it does not name.** The input is kept as the
   model holds it, with no file read.
2. **An input whose `[data]` line a patch names is read from its file.** This
   holds even when the line says nothing new, so naming a line is how one
   file is read again. A line names an input by its alias, in any case, or
   by its path as written when it has no alias. A bare alias that a patch
   names is declared afresh, with no data.
3. **Data supplied with `set_input()` is an input like any other.** It is
   kept under §1, whether it stands in for a file or fills a bare alias. A
   patch that names its line goes back to the file under §2.
4. **Everything else about a patch is unchanged.** The text is parsed in
   full, the whole model is validated, and a refused patch leaves the model
   as it was.
5. **A loaded model does not watch the disk.** The engine reads a data file
   when it loads the model, when a patch names the file's line, and when
   `reload_data()` is called. It reads one at no other time. `run()` has
   never read one. KalixIDE watches files for its own purposes, and loads a
   model afresh for each run.
6. **`reload_data()` reads the files again on request.** It reads every
   input that comes from a file, keeps what patches changed, and leaves
   supplied data alone. It is refused as a whole if a file cannot be read or
   no longer holds a series the model refers to.

### Consequences

- ✅ Supplied data is no longer lost to a patch.
- ✅ A patch costs what the model costs to rebuild, not what its data costs
  to read. The worked example gives the measurements.
- ✅ One rule for every kind of input. The fix-up for supplied data is gone.
- ❌ A data file edited on disk is no longer picked up by a patch that
  does not name it. This changes what a patch did. It is accepted because a
  loaded model already ignored such an edit on `run()`, and `reload_data()`
  now asks for it by name.
- ❌ A patch that writes the whole `[data]` section names every line in it.
  `model.patch(model.to_string())` therefore reads every file again. Data
  supplied over a file gives way to the file, and data supplied for a bare
  alias has to be supplied again.
- ❌ A patch succeeds when the file behind a kept input has since been
  changed or deleted. The model holds the data, so it still runs.
- ❌ A patch copies the inputs it keeps into the new model.

## Pros and cons of the options

### Option 1: Keep every input the patch does not name

- ✅ The rule does not depend on anything outside the model.
- ✅ The same for a file, supplied data and a bare alias.
- ❌ Changes what a patch does with a file edited on disk.

### Option 2: Keep an input unless its file has changed on disk

- ✅ A patch still picks up an edited file.
- ❌ It keeps a behaviour that `run()` never had, so a model would watch
  the disk on one call and not on another.
- ❌ A file still being written by another program could be picked up
  half-written in the middle of a loop.
- ❌ The rule depends on the file system's clock.

### Option 3: Leave the rebuild alone and fix only the lost data

- ✅ The smallest change.
- ❌ Keeps two rules, one for supplied data and one for files.
- ❌ Keeps the cost.

## Worked example

```python
import kalix

model = kalix.load_file("model.ini")      # the data files are read here

model.patch({"node.catchment": {"area": 55}})   # no file is read
model.set_input("climate", frame)
model.patch({"const": {"k": 2}})                # the supplied data stays

model.patch({"data": {"climate": "./other.csv"}})   # other.csv is read
model.patch({"data": {"climate": "./other.csv"}})   # and read again: the line is named

model.reload_data()                       # every data file is read again
```

A loop of `patch()` and `run()`, in microseconds for each pass, against
main. The first two models are the median of five rounds and the third of
three. Every case gave the same results as main.

| Model | Threads | Before | After |
| --- | --- | --- | --- |
| One GR4J catchment, 88 years, one data file | 1 | 3,760 | 1,820 |
| | 4 | 2,120 | 536 |
| Nine nodes, three data files | 1 | 3,445 | 114 |
| | 4 | 3,475 | 58 |
| 100 Sacramento nodes, two data files | 1 | 302,000 | 299,000 |
| | 4 | 89,000 | 88,000 |

The patch alone fell from 1,975 to 39 microseconds on the first model, from
3,420 to 87 on the second, and from 5,160 to 1,764 on the third. The last
row of the table is within the spread of main measured against itself. The
gain with four threads also rests on `patch()` releasing the GIL, as `run()`
does, and it varies with how busy the machine is: a review on a loaded
machine measured the GR4J catchment on four threads at about 690.

## Enforcement

**Structural.** A model is rebuilt in one place, `IniModelIO::rebuild_model`,
and a patch and `reload_data()` both go through it. The caller says which
inputs it offers: a patch offers those it does not name, and `reload_data()`
offers every input with its file read again. The `[data]` loader takes an
offered input for a line, or reads the file. Nothing after the rebuild puts
inputs back. `SourceOrigin::from_data_line` gives the input a line declares,
for the patch and for the loader alike.
`src/tests/test_patch_keeps_inputs.rs` and `python/tests/test_reload_data.py`
hold each clause, including that `patch()` and `reload_data()` release the
GIL.

## Links and references

- Related: [ADR-0039](0039-python-changes-a-model-through-patch.md)
- Related: [ADR-0012](0012-inputs-in-step-with-the-simulation.md). A kept
  input is still checked against the simulation when the model is configured.
- Issue: [#548](https://github.com/chasegan/Kalix/issues/548)

## Amendments

*None yet.*
