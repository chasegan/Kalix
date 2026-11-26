---
title: "[const]"
---

# [const]

The `[const]` section defines named fixed values. A constant is a single number
given a name, so a value that recurs across the model — a threshold, a factor, a
water-year month — is written once and referenced by name wherever it is needed.

A constant may be used within any [dynamic expression](dynamic-expressions.md).
That is the scope: `const.*` is an expression term, not a general text
substitution, so it does not resolve in places that take a plain literal rather
than an expression.

```ini
[const]
low_flow_threshold = 120
demand_factor = 1.15
wy_month = 7
```

Each key defines a constant. An expression references it as `const.` followed by
the key, as an [`[fn]`](fn.md) function `f(x)` is called as `fn.f`:

```ini
[node.pump]
type = unregulated_user
flow_threshold = const.low_flow_threshold
demand = const.demand_factor * data.raw_demand
```

Constants are resolved at load, wherever they sit in the file, so a `[const]`
section may appear before or after the nodes that use it. A reference to a
constant that isn't declared is refused when the engine loads the model, naming the
constant. That includes a constant an optimisation calibrates: the optimisation sets
its value, but the `[const]` section must declare it.

A key may also carry the prefix, so writing `const.low_flow_threshold = 120` defines
the same constant as `low_flow_threshold = 120`. Defining one constant both ways is
refused, naming both lines. When Kalix rewrites the `[const]` section, as a canonical
save does, or a save after an optimisation changes a value, it writes each key bare.

## Optimisable

A constant is an [optimisable parameter](optimisable-parameters.md): give its
address `const.<name>` a search range in an optimisation, and the optimiser
tunes it like any node parameter. This makes `[const]` the natural home for
free values you want to calibrate — a demand multiplier, a routing coefficient,
a rule threshold.

## Rules

- Each value must be a **plain, finite number** — not an expression, and not
  `nan` or `inf`. Use a [`[var.*]`](vars.md) block for a computed value.
- A name, with or without the `const.` prefix, is a letter, then letters,
  digits, underscores and dots, and does not end in a dot. It is matched in
  any case. `levels.high = 3` defines `const.levels.high`.
- Constants are fixed for the whole run; they never vary with time.
