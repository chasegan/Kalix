---
title: "[table.*]"
---

# [table.*]

A lookup table defines a relationship once, such as a rating curve, a storage
relationship or a seasonal pattern. Any [dynamic expression](index.md) can
then use it. Each table is its own section, and its name becomes callable
through the `table.*` namespace:

```ini
[table.rating]
values = 0,   0,
         0.5, 120,
         1.2, 450,
         3.0, 2200,

[node.gauge_52105]
type = gauge
reference_flow = table.rating(node.reach_5.dsflow)
```

Tables come in two forms:

- **1D tables** interpolate linearly between (x, y) breakpoints.
- **2D tables** select a column by exact key match, then interpolate down
  that column. With `bilinear = true` they interpolate across both axes.

Tables are global. Define a table once and reference it from any number of
expressions. The `[table.*]` section can appear anywhere in the model file.

## 1D tables

A 1D table is rows of `x, y` breakpoints. The x values must be strictly
ascending. Call it with one argument, which may be any expression:

```ini
[table.rating]
values = 0,   0,
         0.5, 120,
         3.0, 2200,
```

```ini
flow = table.rating(node.reach_5.dsflow)
```

The table interpolates linearly between breakpoints. **Outside the table
range it returns the nearest endpoint value**, clamped and never
extrapolated. NaN in gives NaN out.

Two properties hold exactly, not just to rounding. At a breakpoint the table
returns the value written there. Between two breakpoints it never returns a
value outside those two. So a table of non-negative values never returns a
negative number, however the keys and values round in floating point.

An optional text header row of exactly two non-numeric labels is allowed for
readability:

```ini
[table.rating]
values = stage, flow,
         0,     0,
         0.5,   120,
         3.0,   2200,
```

## 2D tables

A 2D table is a grid. Declare its width with `n_cols`. The count includes the
row-key column, so a table with a key column and 12 monthly columns has
`n_cols = 13`.

The first row is the *key row*. It holds a non-numeric corner label followed
by the column keys. Every following row is a row key and its values. Both key
sets must be strictly ascending.

```ini
# Pump rate by month (columns) and storage volume (rows)
[table.pump_rating]
n_cols = 4
values = volume\month, 1,    2,    3,
         0,            0,    0,    0,
         500,          1.0,  1.2,  1.5,
         2000,         4.0,  4.8,  6.0,
```

Call a 2D table with two arguments, the **column key** first, then the
**row key**:

```ini
release = table.pump_rating(sim.month, node.dam.volume)
```

By default the lookup works in two steps:

1. **Column selection is an exact match.** The first argument must
   exactly equal one of the column keys. If it does not, the simulation stops
   with an error naming the table, the offending value and the available keys.
2. **Row lookup interpolates** down the selected column, by the same
   clamped-linear rule as 1D tables.

!!! warning "Exact match and computed keys"
    Exact matching is for integer-like keys such as months, seasons and
    zone numbers. [`sim.month`](simulation-context-vars.md) and similar
    values match reliably. Avoid computing a column key with arithmetic that
    can introduce floating-point error, such as `volume / 300`. A value of
    `6.9999999…` does not match a key of `7`, and the run stops with an
    error showing the offending value. For a continuous column key, use
    [bilinear interpolation](#bilinear-interpolation).

### Bilinear interpolation

Set `bilinear = true` when the column key is a continuous quantity, not a
label, and the table should interpolate between column keys as well as
between row keys:

```ini
# Gate discharge by upstream level (columns) and gate opening (rows)
[table.gate_flow]
n_cols = 4
bilinear = true
values = opening\level, 10,  12,  15,
         0,             0,   0,   0,
         0.5,           20,  30,  45,
         1.0,           50,  80,  120,
```

```ini
flow = table.gate_flow(node.weir_pool.level, const.gate_opening)
```

Kalix interpolates down the two columns either side of the column key, using
the row key. It then interpolates between those two results using the column
key. Take a level of 13 and an opening of 0.75. The level-12 column gives 55
and the level-15 column gives 82.5. A level of 13 is a third of the way from
12 to 15, so the result is 64.17.

A bilinear table differs from the default in three ways:

- **There is no exact-match error.** A column key between two column keys is
  interpolated, and one beyond the first or last column key takes that
  column. If a missed key should stop the run, leave `bilinear` off.
- **Both axes clamp.** Outside the table on either axis it returns the
  nearest edge value and never extrapolates.
- **NaN in gives NaN out,** for either argument, as for 1D tables.

At a grid point, where the column key and the row key both match, a bilinear
table returns the cell written there. A column key that matches returns
exactly what the same table returns without `bilinear`. Between grid points
the result never leaves the range of the four cells around it.

`bilinear` takes `true` or `false`, in any case, and defaults to `false`.
It applies to 2D tables only. `bilinear = true` on a 1D table is an error at
model load.

### The corner label

The corner label is text, never a number, which is how the parser
recognises the key row. The convention is `y\x`, read like the diagonally
split corner of a printed two-way table. `y` names what runs *down* the first
column and `x` names what runs *across* the top row. The convention also
mirrors the call signature `table.name(x, y)`, with the column key first and
the row key second.

Better still, put the real axis names in the corner in the same
rows\columns pattern. The parser accepts any non-numeric text, so the corner
can document the table. `volume\month` in the example above says the rows
are keyed by volume and the columns by month. Read against the call
convention, it also says the call is `table.pump_rating(month, volume)`.

## Formatting rules

- **Line breaks carry no meaning.** A table may be written on one line or
  spread over any number of indented continuation lines. Node tables such as
  the [storage node's](storage.md) `dimensions` follow the same convention.
- A trailing comma is allowed.
- The number of values must fit the declared shape exactly. A 1D table needs
  an even count and a 2D table needs a multiple of `n_cols`. The corner label
  makes the key row the same width as every other row.
- All cells must be finite numbers. `nan` and `inf` are rejected.
- A table name is a letter followed by letters, digits and underscores. It
  has no dots.
- Two table names that differ only in case are the same name, so a model
  cannot define both. `table.Rating(x)` and `table.rating(x)` are the same
  call.

## Composing with expressions

Any expression can be a table argument, including another table lookup. A
table call is a value in the surrounding expression:

```ini
[node.dam]
type = storage
demand = max(table.monthly_demand(sim.month, node.dam.volume), const.min_demand)
```

## Editing tables in Kalix IDE

The **Table View** in Kalix IDE opens the table as an editable grid. To open
it, right-click a table's `values` property or use ++cmd+t++ / ++ctrl+t++.
Storage dimensions and loss tables use the same spreadsheet-style editor. For
2D tables the key row appears as the first grid row, so column keys are as
editable as values. The linter also checks table sections as you type. It
flags shape, key ordering and reference errors in the editor before the
model runs.

## Errors

| Problem | When detected |
|---------|---------------|
| Malformed values (bad number, wrong count, non-ascending keys) | Model load (and live in the IDE) |
| Unknown table name in an expression | Model load |
| Wrong number of arguments (1D takes 1, 2D takes 2) | Model load |
| `bilinear = true` on a 1D table, or a value other than `true` or `false` | Model load (and live in the IDE) |
| 2D column key with no exact match (unless the table sets `bilinear = true`) | During simulation, with table name, value, and available keys |
