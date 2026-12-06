---
title: "ADR-0028: A run can stream its results, and a run that does not is unchanged"
---

# ADR-0028: A run can stream its results, and a run that does not is unchanged

- **Status**: Proposed
- **Date**: 2026-12-05
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, io, cli, python

## Context and problem statement

A run holds every step of every result until it ends. A model with thousands
of result series over a century of daily steps needs gigabytes for them. On
a server with little memory for each core, that limits how many runs fit.

The results are written to a file at the end in any case. The question was
how a run could write them as it goes and let them go, without any cost to a
run that does not.

## Decision drivers

- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — a run
  that holds its results must not pay for this.
- Manifesto §2.3 — a streamed run must give the same results.
- Manifesto §2.2 — the model file holds what defines the results, and
  streaming does not.
- Manifesto §2.8 — one output format to stream to, and no new file.

## Considered options

1. **A setting in the model file** for the number of steps between writes.
2. **An option on the run**, given by whoever starts it.
3. **Hold twice the steps written**, so that half are always there to be
   read back.
4. **Hold the steps written and the furthest lookback**, which is known when
   the model loads ([ADR-0027](0027-a-past-value-is-read-only-through-a-written-offset.md) §2).

## Decision

Chosen options: **2** and **4**.

1. **Streaming is an option on the run and not a setting in the model.** The
   same model file runs either way and gives the same results. The option is
   `--stream-steps N` on `kalix simulate` and `stream_steps` on the Python
   package's `simulate`. The IDE does not offer it.
2. **The data cache holds `N` steps and the furthest lookback.** When its
   series are full, the oldest `N` steps of each result are written and
   released, and what is left moves to the front of each series.
3. **`current_step` still counts from the start of the run.** A second
   index, private to the cache, says where the current step sits in each
   series. Every read and write of a value goes by the second index
   ([ADR-0027](0027-a-past-value-is-read-only-through-a-written-offset.md) §7).
4. **A run that does not stream has the loop over its steps that it had
   before.** The steps are run in stretches that are counted out outside
   that loop. A run that holds its results has one stretch. Nothing is
   compared for each step, and nothing for each value.
5. **Inputs stay whole.** A model has few inputs beside its results. Each is
   kept whole beside the cache, and the cache's series holds the steps
   around the current one, with the furthest lookahead. An output that names
   a static property is kept the same way.
6. **Results are streamed to a Pixie file and to nothing else.** Each
   release is one chunk
   ([ADR-0024](0024-pixie-carries-codec-blocks-with-no-index.md)). A name
   that is not `.pxy` is refused before the run. The file is written from
   its start, and a file already there is replaced.
7. **A streamed file reads as the file of a whole run.** It has the same
   series in the same order, with the same values. A series first written
   after the first release is the exception to the order. It comes after the
   series already in the file, and is given NaN for the steps before, as it
   has in the cache. No node writes a series that way today.
8. **A model that streams holds no results.** It is treated as a model that
   has not been run. What reads results from it gets none, and is told that
   the run streams them and where to. The mass balance is still reported,
   because it comes from the nodes.
9. **A model that streams is not optimised.** The optimiser reads the
   results after each run. A clone of a streaming model does not stream, and
   holds its results.
10. **A run that fails or is interrupted writes the whole steps it reached.**
    The file can be read, because a Pixie file is valid after any whole
    record. Each chunk goes to the file when it is written, so a run that is
    killed leaves every chunk it finished. After a write fails, nothing more
    is written.
11. **A read of a released step stops the run.** ADR-0027 says there is no
    such read. If one happens it is a fault in the engine, and the run says
    so and does not carry on with a default value.
12. **Results are written on the thread that runs the model.** A second
    thread for writing was not built. It is to be considered only if a
    measurement shows the writing holds the run up.
13. **Rejected: a setting in the model file** (option 1). The person who
    starts a run knows the memory of the machine, and the model's author
    does not. A setting would also need an answer for a run with no output
    file, such as a run in the IDE.
14. **Rejected: holding twice the steps written** (option 3). It holds more
    than is needed when the lookback is short, and it is wrong when the
    lookback is longer than `N`.

### Consequences

- ✅ A model of 2,000 Sacramento nodes with 4,000 result series over 45,530
  daily steps had a peak of 1.67 GB without streaming, 273 MB at `N` = 3650
  and 76 MB at `N` = 365. The whole run took 10.9 s, 10.4 s and 10.6 s.
- ✅ A run that does not stream does no more work than before. On six of
  the speed models the branch retired between 0.8% fewer instructions than
  main and 0.003% more, over the whole process.
- ✅ In time, the 13 speed models and the function-dispatch benchmark ran
  between −0.5% and +0.9% against main, with a mean of +0.1%, where main
  against itself ran between −0.2% and +0.4% with a mean of 0.0%. These are
  medians of 41 interleaved runs on one machine (Apple M5).
- ❌ Two models, `13_ordering_confluences_order_blocks` and `7_fields`, ran
  0.9% slower than on main while retiring fewer instructions. No cause was
  found in the code. It is put down to where the compiler placed the code.
- ❌ Making `DataCache` and `Model` larger cost time on its own. With the
  new state held in the two structs the mean was +0.3%, and with it behind
  a pointer in each the mean was +0.1%. State that a step does not read is
  to be kept out of those two structs.
- ✅ The streamed and the whole run of every regression model give the same
  values, bit for bit.
- ❌ A streamed run can be read only from its file. The Python package's
  `Model.run()` and the IDE cannot stream.
- ❌ An earlier form of §4, which compared once for each step inside the
  loop, cost 1% to 2% on several models and was replaced. A change to that
  loop is to be measured before it is merged.
- ❌ A result whose writer stops part way through a run is left out of a
  whole run's file, and is in a streamed file with NaN after it stops. No
  model in the regression suite has one.
- ❌ A small `N` makes a large file, because each chunk is compressed on its
  own. A model of 200 series wrote 56 MB whole, 58 MB at `N` = 365, 85 MB at
  `N` = 7 and 201 MB at `N` = 1. An `N` much smaller than the furthest
  lookback also moves most of what the cache holds at every release.
- ❌ The results of a streamed run are compressed and written during the
  run, so the time shows as simulation time and not as output time.

## Enforcement

- **Held by test** — §2, §3, §5 and §7:
  `a_streamed_run_gives_the_results_of_a_whole_run_for_every_regression_model`
  in `src/tests/test_streaming_results.rs` runs the first 800 steps of every
  regression and speed model at `N` = 1, 7 and 400, and checks that the
  results left `N` steps at a time. A debug build leaves out
  `speed/8_routing`, which fails a `debug_assert` of its own in any debug
  run. The test beside it runs the whole of every model, and is run by hand
  in a release build. No regression model reads further back than one step,
  so `a_streamed_run_keeps_the_furthest_lookback_and_lookahead` and
  `a_streamed_run_keeps_the_lookback_on_an_account` add lookbacks of up to
  30 steps.
- **Held by test** — §6 to §11: the other tests in that file, the tests in
  `src/run.rs`, and `test_simulate_streams_the_results_of_a_whole_run` in
  `python/tests/test_roundtrip.py`. No test kills a run, and none shows the
  order of a series first written after the first release.
- **Held by measurement** — §4:
  [ADR-0004](0004-performance-on-the-hot-path.md). No test holds it. A
  change to the loop is measured by instructions retired as well as by
  time, which `/usr/bin/time -l` reports on macOS.
- **Advisory** — §12.

## Links and references

- Related: [ADR-0027](0027-a-past-value-is-read-only-through-a-written-offset.md),
  [ADR-0024](0024-pixie-carries-codec-blocks-with-no-index.md),
  [ADR-0004](0004-performance-on-the-hot-path.md)
- Docs: `website/docs/docs/cli.md`, `website/docs/docs/python.md`,
  `docs/pixie-format.md`

## Amendments

*None yet.*
