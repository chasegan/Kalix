---
title: "[var.*]"
---

# [var.*]

Var blocks hold named calculations. Kalix computes each one once per timestep
and publishes it as a series. Any [dynamic expression](dynamic-expressions.md)
can read the series, [`[outputs]`](model-outputs.md) can record it, and the
offset syntax can address it.

```ini
[var.accounting]
inflow_wy = sum_since(node.headwater.ds_1, fn.new_wy())
dry_spell = steps_since(node.headwater.ds_1 > const.low_flow_threshold)
headroom = {
    cap = const.annual_cap;
    assert(cap > 0);
    cap - var.accounting.inflow_wy
    }
```

```ini
[outputs]
var.accounting.inflow_wy
var.accounting.headroom
```

The section name is the namespace. The key `headroom` in `[var.accounting]`
is the series `var.accounting.headroom` wherever it is read.

!!! note "`phase` is reserved"
    In a var block, the reserved key `phase` sets when the block runs (see
    [Phase](#phase)). It cannot define a variable.

## Position in the file

Unlike tables and functions, var blocks are **active**. They execute at their
position in the model file, within their phase. The default is the flow
phase, where blocks are interleaved with the nodes. [`phase`](#phase) below
describes the others.

The file and its calculations read downstream. A var block placed after
`node.headwater` reads that node's values for this timestep. The engine
catches a read of a value computed later in the step (below the block, in
the flow and ras phases) on the first timestep, by the same check as an
out-of-order node reference. Use `[-1, default]` to read the previous
step's value of anything, including another var:

```ini
prev_headroom = var.accounting.headroom[-1, 0.0]
```

Keys evaluate top to bottom within the block, so later keys can use this
step's earlier keys. Each value is a full expression. Blocks, `assert`,
temporal functions and `fn.*` calls all work.

## Self-reference with `this`

Inside a definition, `this` is the var's own series, which enables these idioms:

- A **counter** adds to its previous value.
- A **ratchet** moves only one way, such as a running maximum.
- A **held** value is recomputed on some steps and keeps its previous value
  on the others, such as a monthly assessment (see below).

`this` stands for the var's full name, so a rename leaves the definition's
internal references unchanged:

```ini
[var.state]
wy_count = this[-1, 0] + fn.is_startwy()                  # a counter
peak_flow = max(this[-1, 0], node.headwater.ds_1)         # a ratchet
assessment = if(sim.new_month, fn.assess(), this[-1, 0])  # a monthly hold
```

The stateful function
[`latch(x, condition, init)`](dynamic-expressions.md#common-functions)
is the usual way to write a held value. It samples `x` on each step where
`condition` is true, and keeps the last sample on the others. `init` is the
value it gives until `condition` is first true. Like a window length, `init`
must be known when the model loads.
Where the hold is the var's whole definition, `latch(x, condition, init)`
and `if(condition, x, this[-1, init])` give the same values:

```ini
assessment = latch(fn.assess(), sim.new_month, 0)         # the same monthly hold
```

The two differ in one case. Where `x` calls a function that has parameters
or a `{ ... }` body, directly or through another function, `latch` runs the argument expressions and the body's
statements on every step, asserts included. It skips only the function's
result while the latch keeps its sample. The `if` form runs none of the
function on a step where `condition` is false. So an assert in the function
can stop a run under `latch` on a step where the `if` form would go on.

`this` always needs an offset, as in `this[-1, default]`, because a var
cannot read its own value before it is written. `this` takes no field, so
`this.x` is an error. It refers to the var being defined. A function body cannot use a bare `this`,
even when a var calls the function. Saved files keep `this` as written.

## Rules

- Block names and keys are bare names (no dots), matched in any case.
- Kalix computes every var once per timestep, so all readers see one value.
- Kalix rejects forward offsets (`[+1, ...]`), because a computed series has
  no future values.
- The optional `phase` key selects when the block runs: `ras`, `order` or
  `flow` (the default). See [Phase](#phase).

## Phase

A block runs in one of three phases. Each timestep runs them in this order:

- `phase = ras` runs in the **ras slot** at the top of the step,
  interleaved with the `[ras.*]` sections in file order.
- `phase = order` runs in the **order phase**, after the ras slot and before
  the flow phase. Blocks run in reverse file order, from bottom to top. Keys
  within a block still run top to bottom.
- `phase = flow` (the default) runs at file position among the nodes in the
  flow phase.

See [`[ras.*]`](ras.md#anatomy) and [Ordering](ordering.md#the-ordering-system)
for where the ras slot and the order phase sit in the step.

### The ras phase

A ras-phase block runs in the ras slot, interleaved with the `[ras.*]`
sections in file order. A policy section below an assessment reads it bare,
as today's value, without `[-1, 0]`. A daily-ratcheted allocation
assessment therefore becomes `action = allocate(var.assessment.aa)`. File
position sets what a section reads within the slot, as it does among the
nodes. A section above an assessment cannot read it bare. Such a read stops
the run with the [error for a value computed later](#position-in-the-file).

Ras-phase blocks must appear before the first node section, or the model
fails to load. The file thus reads in the order the timestep runs, with
assessments and policy before the network. A ras-phase block may read these
bare: earlier blocks and keys, `ras.<name>.fired`, `.pct`, `.amount` and
`.undistributed` of sections above, and `acc.<x>.size`. It may read anything
at `[-1, 0]`. Reading this step's flow or order output raises the same
error.

### The order phase

An order-phase block runs at its file position in the order phase, which
walks the file bottom-up, the way orders travel upstream. A block reads bare
the order-phase results of nodes *below* it, such as `node.user.order`
and `node.ctrl.ds_1_order`. Nodes *above* it read the block bare in their
order-phase inputs, such as a storage's `target_level` or an order control's
`set_order`. The ras slot runs before the order phase, so an order-phase
block reads ras-phase vars bare. The whole order phase runs before the
flow phase, so flow-phase expressions anywhere read order-phase vars bare.
Reading a node above the block, or this step's flow results, stops the run
with the [error for a value computed later](#position-in-the-file). Use
`[-1, default]` for those. Order-phase blocks run even
in a model with no regulated zone.

A node writes only some of its outputs in its order phase. An order control
records only `ds_1_order` in its order phase. It records the rest in its
flow phase, including `order`, `set_order`, `min_order`, `max_order` and
`order_due`. An order-phase var reads those at `[-1, default]`. The order
phase does not visit a node below the last node that can place an order, or
one outside every regulated zone, so its order outputs (such as a regulated user's
`order`) are never written. An order-phase var that reads
one bare gets the same error. At `[-1, default]` it reads the default every
step.

```ini
[node.dam]
...
ds_1 = top_up

[node.top_up]
type = order_control
set_order = var.top_up.order
ds_1 = irrigator
...

[var.top_up]
phase = order
order = node.irrigator.order * 1.1   # this step's order, read bare

[node.irrigator]
type = regulated_user
...
```
