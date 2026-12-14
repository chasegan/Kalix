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

Write each key without a prefix. An expression refers to the constant as
`const.` followed by the key:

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

## Optimisable

A constant is an [optimisable parameter](optimisable-parameters.md): give its
address `const.<name>` a search range in an optimisation, and the optimiser
tunes it like any node parameter. This makes `[const]` the natural home for
free values you want to calibrate — a demand multiplier, a routing coefficient,
a rule threshold.

## Rules

- Each value must be a **plain number** — not an expression. Use a
  [`[var.*]`](vars.md) block for a computed value.
- A name is a letter, then letters, digits, underscores and dots (not last).
  Names are matched in any case.
- A key that carries the `const.` prefix is refused. The message lists each such
  line with its replacement. Kalix 0.5.0 and earlier needed the prefix on the
  key, so a model written for them needs this edit. Expressions and optimisation
  parameters still use `const.<name>`.
- Constants are fixed for the whole run; they never vary with time.
