---
title: "ADR-0027: A past value is read only through a written offset"
---

# ADR-0027: A past value is read only through a written offset

- **Status**: Proposed
- **Date**: 2026-12-05
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine

## Context and problem statement

The data cache holds every input and every result as a whole series for the
whole run. In a large model over a long period that is most of the memory a
run uses. A run can only let go of old results if it is known how far back
the engine reads them.

An audit of the engine found one way that a past value is read from the
cache. It is an offset written in an expression, such as
`node.dam.storage[-1, 0]`. Everything else that needs history keeps its own.
Nothing held this in place. The cache's series were a public field, and any
code could index one at any step.

The question was whether to make what the audit found a rule.

## Decision drivers

- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — the
  rule must cost a run nothing.
- Manifesto §2.2 — how far back a model reads should be visible in the model
  file.
- Manifesto §2.8 — one way to read the past, not several.

## Considered options

1. **Leave it open**: any code may index any series at any step.
2. **Make it a rule**: within a timestep, the cache is read only at the
   current step or at an offset written in an expression.

## Decision

Chosen option: **2**. The engine already works this way, so the rule costs
nothing today, and it is what lets a run know how many past steps it needs.

1. **Within a timestep, a series is read at the current step or at a written
   offset.** There is no other read. The two reads are
   `get_current_value` and `get_value_with_offset_or_default`.
2. **An offset is a whole number written in the expression.** It is not
   computed during the run. The furthest lookback in a model is therefore
   known when the model loads, and the cache counts it as each expression is
   built.
3. **A function that needs history keeps its own.** A moving-window function
   holds its window in the expression state, and does not read the past of a
   series.
4. **A node writes to the cache and does not read series from it.** What a
   node remembers from earlier steps is the node's own state.
5. **Only an input can be read forward.** A forward offset on anything the
   run computes is refused at load. This covers `node.*`, `var.*`, `acc.*`
   and `ras.*`.
6. **A whole series is read only outside a run.** Loading an input and
   reading a result after the run go through the cache's whole-series
   methods. Nothing that runs inside a timestep uses them.
7. **`current_step` counts steps from the start of the run.** It is a clock
   as well as an index. Moving-window functions and once-a-step guards
   compare against it, so it keeps that meaning however the series are held.

### Consequences

- ✅ A run needs to hold no more past steps than the furthest lookback.
- ✅ How far back a model reads can be found by reading its expressions.
- ❌ An offset cannot be computed, so `x[-n, 0]` with `n` from an expression
  cannot be offered.
- ❌ A new function that needs history must carry its own state, at each
  place it is called.

## Enforcement

- **Held by the compiler** — §1 and §6: the cache's series are private, so
  code outside the cache cannot index one.
- **Held by test** — §2 and §5:
  `the_cache_counts_the_furthest_lookback_and_lookahead` and
  `a_forward_lookup_is_refused_for_every_computed_series` in
  `src/tests/test_dynamic_input.rs`.
- **Advisory** — §3, §4 and the second sentence of §6, held by review. A
  node holds the cache and could call a whole-series method during a step.
  A run that streams its results stops if a released step is read
  ([ADR-0028](0028-a-run-can-stream-its-results.md) §11), and the test that
  compares streamed and whole runs of every regression model would show it.

## Links and references

- Related: [ADR-0004](0004-performance-on-the-hot-path.md),
  [ADR-0028](0028-a-run-can-stream-its-results.md), which relies on this rule
- Docs: `website/docs/docs/referencing-model-results.md`,
  `website/docs/docs/referencing-input-data.md`

## Amendments

*None yet.*
