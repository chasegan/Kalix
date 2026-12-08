---
title: "ADR-0029: A loss or splitter table orders the smallest inflow that helps"
---

# ADR-0029: A loss or splitter table orders the smallest inflow that helps

- **Status**: Proposed
- **Date**: 2026-12-07
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine

## Context and problem statement

A loss node and a splitter each hold a table of inflow against the amount
removed: the loss, or the effluent. In a regulated zone the node turns the
order on `ds_1` into the order it sends upstream, so that enough arrives to
cover what the table takes. The rule for that was designed with care and
written down nowhere.

The two nodes began as copies and drifted. A loss node padded the modeller's
table in place, so a model saved after a run gained rows. A table of one row
lost everything at a loss node and nothing at a splitter. A row entered twice
at the end of a table meant one thing to the flow phase and another to
ordering.

The rule also failed on ordinary tables. Where a segment removes all
additional inflow, the flow that passes is the same at both ends of the
segment, and the code found such a segment by exact equality. `36.1 - 8.3`
and `83.4 - 55.6` differ in the last digit, so the segment was read as one on
which a little more passes, and an order above it went upstream as 1.3e16.
Issue [#541](https://github.com/chasegan/Kalix/issues/541) will build tables
from a slope for each segment, where a slope of 1 is common. In a sweep of
5,000 such tables a loss node ordered wrongly on 814.

## Decision drivers

- Manifesto §2.3 — an order must be the one the documented rule gives.
- Manifesto §2.2 — the model file holds the table the modeller wrote.
- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — the
  flow and order phases pay for nothing new.
- Manifesto §2.6 — one rule, stated once, for both node types.
- Existing models keep their results.

## Considered options

1. **Keep exact equality**, and leave the modeller to write tables that
   subtract exactly.
2. **Refuse a table** whose 1:1 segments do not subtract exactly.
3. **Round the table's values** so that they do.
4. **Read two passing flows within rounding as one**, where the order
   translation is built.

## Decision

Chosen option: **4**. It fixes the rule where the rule is applied, and
changes neither the model file nor the values the flow phase reads.

The *passing flow* at an inflow is the inflow less the amount the table
removes there.

1. **The node orders the smallest inflow whose passing flow reaches the
   order on `ds_1`.** Where a segment removes all additional inflow, every
   inflow along it passes the same flow, and the lowest is ordered.
2. **Where more inflow passes no more, the order is held.** If the table's
   last segment removes all additional inflow, no inflow passes more than
   its start does. An order above that is held at the smallest inflow that
   passes the most. A table that removes everything at every inflow orders
   nothing.
3. **Two passing flows within rounding of each other are one passing flow.**
   A row passes more than the rows before it only if it clears, by more than
   the tolerance, both the row before it and the passing flow held so far.
   Otherwise it takes the passing flow held so far. Against the row before,
   each segment is judged on its own rounding, so a long run of 1:1 rows
   cannot drift into a rise. The tolerance is the one the table's
   slope check allows, taken from one function (`difference_tolerance`), so
   the check and the order translation cannot disagree. The amounts the flow
   phase removes are the modeller's numbers, unchanged.
4. **No table removes nothing, and nor does a table of one row.** The checks
   leave `0, 0` as the only table of one row there can be. Both node types
   read it as no table. A table that removes nothing in any row holds no
   order back, whatever its rows.
5. **A row that repeats the row before it is left out.** It adds nothing to
   the table, and it is still written when the model is saved. An inflow
   repeated with a different amount removed is refused, as before.
6. **A splitter orders for both outlets.** It sends upstream the larger of
   the inflow that §1 and §2 give for `ds_1`, and the sum of the two orders,
   with the order on `ds_1` held as §2 holds it.
7. **Neither node tests the order it is given.** An order arrives
   non-negative, because every node that makes or changes an order floors it
   at zero, and a test for sign, NaN or infinity would be paid for on every
   step by models that never need it (Manifesto §2.4). A modeller is expected
   to notice bad values.
8. **Both node types build what they run on in one place**
   (`RemovalTable::build`), from a working copy. The table in the model is
   not changed by a run.
9. **Rejected: refusing or rounding the table** (options 2 and 3). A modeller
   who writes `36.1, 8.3` then `83.4, 55.6` has written a valid 1:1 segment,
   and should neither be refused nor have the numbers changed.

### Consequences

- ✅ An order through a 1:1 segment no longer depends on how its rows round.
- ✅ A loss node and a splitter give the same order for the same table.
- ✅ A model saved after a run holds the table as written.
- ❌ A loss node with a table of one row, `0, 0`, used to lose everything and
  now loses nothing. No model in the repository has one.
- ❌ A table that ends on a repeated row changes. Its flows used to remove a
  constant amount above that row, and its orders were capped there. Both now
  extend the last segment, as for every other table. A splitter table of
  `0, 0` twice used to hold every order on `ds_1` to zero.
- ❌ A segment that gains less than about one part in 1e15 of its inflow is
  read as gaining nothing. Where it is the last segment, the order is held
  there. Two rows closer together than that are such a segment whatever they
  remove. A row that follows a run of rows each passing a little less is
  compared with the passing flow the run began with.
- ❌ An order far above a table whose last segment is very narrow is only as
  good as that segment's slope. Two rows 0.1 apart at an inflow of 1e8
  resolve their slope to about one part in 1e7.
- ❌ A gain only just above the tolerance gives an order that is wrong in its
  last digits for orders within rounding of the level. The lookup's
  arithmetic is unchanged, because changing it would move existing results.

## Pros and cons of the options

### Option 1: Keep exact equality

- ✅ No change.
- ❌ About a quarter of 1:1 segments built from decimal numbers fail it, and
  the failure is an order of 1e16 or a negative one.

### Option 2: Refuse the table

- ✅ No wrong order.
- ❌ Refuses tables that are correct as written.

### Option 3: Round the table's values

- ✅ One table serves both phases.
- ❌ The engine would run on numbers the modeller did not write, and flows
  would change in the last digits.

### Option 4: Read passing flows within rounding as one

- ✅ Flows are bit-identical to before for every table that does not end on
  a repeated row.
- ✅ The tolerance is already the table's own.
- ❌ One more rule to document.

## Worked example

```ini
table = 0,    0,
        36.1, 8.3,
        83.4, 55.6
```

The passing flow is 27.8 at an inflow of 36.1, and 27.800000000000004 at
83.4. They are one passing flow (§3), so the last segment removes all
additional inflow and nothing more than 27.8 can pass.

| Order on `ds_1` | Sent upstream | Clause |
| --- | --- | --- |
| 13.9 | 18.05 | §1 |
| 27.8 | 36.1 | §1 |
| 28.8 | 36.1 | §2 |

Before this decision the order of 28.8 went upstream as 1.3e16, and a storage
above the node released all it held in one step.

## Enforcement

**Structural.** `RemovalTable::build` (`src/numerical/removal_table.rs`) is
the only maker of the table a loss node or a splitter runs on, and of its
order translation. `src/tests/test_removal_table_ordering.rs` holds both
nodes to an oracle that works the order out from the rows alone: over each
shape of table, over seeded sweeps of 6,000 tables built from slopes, and in
whole models. It also pins the tolerance, the flows, the messages of a refused
table, and that a saved model holds the table as written.

**Advisory.** §7 is held by review. It rests on each other node's own floor:
`test_negative_order_is_no_order_with_accounts`,
`test_negative_order_is_no_order`,
`test_expected_inflow_exceeding_order_clamps_to_zero` and
`k68_negative_order_is_zero` pin it for accounts, fields, confluences and
storages.

## Links and references

- Related: [ADR-0004](0004-performance-on-the-hot-path.md),
  [ADR-0026](0026-outlets-above-ds-1-exist-only-where-defined.md)
- Issue: [#541](https://github.com/chasegan/Kalix/issues/541)

## Amendments
