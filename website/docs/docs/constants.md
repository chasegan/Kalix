---
title: "[const]"
---

# [const]

The `[const]` section defines named fixed values. A constant is a single number
given a name. A value that recurs across the model, such as a threshold, a factor
or a water-year month, is thus written once and referenced by name.

A constant may be used within any [dynamic expression](dynamic-expressions.md).
That is its scope. `const.*` is an expression term, not a general text
substitution, so it does not resolve in a place that takes a plain literal and
not an expression.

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

Kalix resolves constants at load, wherever they sit in the file, so a `[const]`
section may appear before or after the nodes that use it. Kalix refuses a
reference to an undeclared constant when it loads the model, and the message names
the constant. The rule also covers a constant that an optimisation calibrates. The optimisation sets
its value, but the `[const]` section must declare it.

## Optimisation

A constant is an [optimisable parameter](optimisable-parameters.md). Give its
address `const.<name>` a search range in an optimisation, and the optimiser
calibrates it like any node parameter. `[const]` thus suits free values that
you want to calibrate, such as a demand multiplier, a routing coefficient or
a rule threshold.

## Rules

- Each value must be a plain number, not an expression. Use a
  [`[var.*]`](vars.md) block for a computed value.
- A name is a letter, then letters, digits, underscores and dots. A dot may not
  come last. Names are matched in any case.
- Kalix refuses a key that carries the `const.` prefix. The message lists each such
  line with its replacement. Kalix 0.5.0 and earlier needed the prefix on the
  key, so a model written for them needs this edit. Expressions and optimisation
  parameters still use `const.<name>`.
- Constants are fixed for the whole run and do not vary with time.
