---
title: "ADR-0030: Calibrate a loss or splitter table by the slope of each segment"
---

# ADR-0030: Calibrate a loss or splitter table by the slope of each segment

- **Status**: Proposed
- **Date**: 2026-12-08
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, calibration, ide

## Context and problem statement

Issue [#541](https://github.com/chasegan/Kalix/issues/541) asked for loss and
splitter tables to be calibrated as routing tables are: the modeller writes
the inflows, and the optimiser is given the other column. A routing table's
travel times are free of each other. The amounts a loss or splitter table
removes are not. They must start at zero, never fall, never exceed the
inflow, and never rise faster than the inflow
([ADR-0029](0029-a-table-orders-the-smallest-inflow-that-helps.md)).

An optimiser searches a box, with each gene free of the others. If the
parameters were the amounts removed, most of the box would be tables the node
refuses, and each such candidate is an evaluation that teaches the optimiser
nothing.

## Decision drivers

- Manifesto §2.5 — a calibration that spends its evaluations on valid tables.
- Manifesto §2.2 — the calibrated model is an ordinary table in the model
  file.
- Manifesto §2.8 — one way to calibrate a table, and no new property.
- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — nothing
  added to a step.
- Fors, which calibrates a splitter table this way.

## Considered options

1. **The amount removed in each row**, as the issue first put it.
2. **The slope of each segment**: the additional amount removed for each
   additional unit of inflow along it.

## Decision

Chosen option: **2**. The rules a table must follow are the statement that
every slope lies between 0 and 1, so the box the optimiser searches is the
set of valid tables.

1. **Each segment of a table has one parameter, `table_slope_<i>`.** Segment
   `i` runs from row `i` to row `i + 1`, counting rows of distinct inflow
   ([ADR-0029](0029-a-table-orders-the-smallest-inflow-that-helps.md) §5). Its
   value is the slope of the removed column along the segment: 0 removes none
   of the additional inflow, and 1 removes all of it.
2. **Every slope from 0 to 1 gives a table the node accepts, and every table
   the node accepts has its slopes within 0 to 1.** No candidate inside those
   bounds is infeasible.
3. **The inflows are the modeller's.** The optimiser changes the removed
   column and nothing else, and the first row is not changed. The modeller
   chooses where the table bends, as for a routing table.
4. **Setting one slope keeps every other slope.** The rows after the segment
   move with it. A slope that is not mapped is held at the value the model
   file gave it: the optimiser reads it once, before the first candidate, and
   on every candidate sets the first mapped slope of the table and every
   slope after it, in row order. The rows before the first mapped segment are
   not written. A candidate's table then depends on that candidate alone. Read back from the
   table after each candidate, a slope that was not mapped drifted, and a
   slope of 1 drifted past what the node accepts.
5. **The name is the same on both node types.** It follows the property,
   `table`, as `pwl_tt_<i>` follows `pwl`. The address names the node, so the
   two cannot be confused.
6. **A node with no table, or a table of one row, has no parameters**, before
   a run and after it.
7. **The value is written as given.** A slope outside 0 to 1 makes a table the
   node refuses when it next initialises, and the optimiser scores that
   candidate as infeasible, as for every other parameter. A value that is not
   a finite number is refused when it is set, because NaN passes the table's
   checks.
8. **A value is written into the modeller's table.** The model saved after a
   calibration holds an ordinary table, and the slopes are not model
   properties.
9. **A loss node with `loss_rate` still offers its slopes.** The table still
   translates orders there. Where no orders pass, the slopes change nothing
   in the run, and the docs say not to map them.
10. **Rejected: the amount removed in each row** (option 1). With each amount
    bounded by its own inflow and the inflows evenly spaced, a table of four
    rows is valid in one candidate in six, and a table of five rows in one in
    twenty-four.

### Consequences

- ✅ No evaluation is spent on a table the node refuses.
- ✅ The last slope is also the share removed of every inflow above the
  table, since the last segment is extended.
- ❌ The parameter is not a number written in the model file. The docs give
  the conversion.
- ❌ Changing one slope moves every row after its segment, so a slope cannot
  be read as an amount removed at one inflow.
- ❌ A table saved after a calibration is written in the engine's own layout,
  without its column names, as a calibrated routing table is.
- ❌ A slope that is held is the slope of the file's rows, so the rows written
  after it can differ from the file's in the last digit. Over thousands of
  calibrations, each begun from the model the last one saved, a held slope of
  1 could move past what the node accepts.
- ❌ A slope that the run's flows and orders never reach has no effect on the
  objective. The optimiser returns the last value it tried, and that value is
  written to the table.

## Pros and cons of the options

### Option 1: The amount removed in each row

- ✅ The parameter is the number in the file.
- ❌ Most candidates are refused, unless the modeller ties the genes by hand.

### Option 2: The slope of each segment

- ✅ The search box is the set of valid tables.
- ✅ Each parameter has a physical reading.
- ❌ The parameter is derived from the table, not written in it.

## Worked example

```ini
# model file
[node.breakout]
type = splitter
table = 0,     0,
        1000,  0,
        2000,  500,
        4000,  1000

# optimisation file
[parameters]
node.breakout.table_slope_1 = lin_range(g(1), 0, 1)
node.breakout.table_slope_2 = lin_range(g(2), 0, 1)
```

The table's slopes are 0, 0.5 and 0.25. `table_slope_0` is not mapped, so
nothing is diverted below 1000. A candidate of 0.1 and 0.6 gives the table
`0, 0, 1000, 0, 2000, 100, 4000, 1300`.

## Enforcement

**Structural.** The parameters are made, read and set in one place for both
node types (`slope_param_names`, `get_slope_param` and `set_slope_param` in
`src/numerical/removal_table.rs`). A node says its slopes are stored together
(`OptimisableComponent::params_stored_together`), and the optimiser's target
resolution does the rest of §4. `src/tests/test_table_slope_params.rs` pins
each clause. It holds §2 over a seeded sweep of 3,000 tables whose slopes
include 0 and 1 throughout, and §4 over 5,000 candidates on a table with a
slope of 1 that is not mapped. `NodeEnum::optimisable` names both node types
([ADR-0008](0008-ordering-knowledge-in-exhaustive-matches.md) §2).

**Advisory.** None.

## Links and references

- Related: [ADR-0029](0029-a-table-orders-the-smallest-inflow-that-helps.md)
- Issue: [#541](https://github.com/chasegan/Kalix/issues/541)

## Amendments
