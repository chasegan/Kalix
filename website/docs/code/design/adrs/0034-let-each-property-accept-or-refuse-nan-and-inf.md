---
title: "ADR-0034: Let each property accept or refuse nan and inf"
---

# ADR-0034: Let each property accept or refuse nan and inf

- **Status**: Proposed
- **Date**: 2026-12-14
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, io, language

## Context and problem statement

A double can hold `nan` and `inf`, and both occur in Kalix models. A missing
value in a data file is `nan`. An expression that divides by zero can return
`inf`.

Pull request [#555](https://github.com/chasegan/Kalix/pull/555) proposed to
refuse both wherever a model file holds a plain number. That would set a policy
for the whole model file. Should Kalix have one?

## Decision drivers

- Manifesto §2.2: the engine runs the model as written.
- Manifesto §2.3: a problem must be traceable.
- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md): a check
  at each timestep slows the run.
- Manifesto §2.5: Kalix is for expert modellers who want flexibility and
  control.

## Considered options

1. **Refuse both everywhere.** The reader refuses `nan` and `inf` in every
   plain-number field, as #555 proposed.
2. **Refuse `nan` in every plain-number field.** Each property accepts or
   refuses `inf`.
3. **No blanket policy.** Each property accepts or refuses either value.

## Decision

Chosen option: **3, no blanket policy**. Whether `nan` or `inf` makes sense
depends on the property.

1. **Kalix has no blanket policy on `nan` or `inf`.** The parser accepts both,
   in plain numbers and in expressions. In an expression both are reserved words
   ([ADR-0006](0006-expression-naming.md) §2.7).
2. **A property can refuse either value.** The reason comes from the context of
   that property, and it need not be physical. For example, a table cell must
   be finite because Kalix interpolates between cells.
3. **A refusal is easy to trace.** The message names the property, the value
   and the place in the model.
4. **Kalix does not necessarily check input values.** It may leave out a check
   that costs run time. Modellers are responsible for checking their inputs.

### Consequences

- ✅ A modeller can write `nan` or `inf` directly.
- ✅ A new refusal needs a reason specific to its property.
- ❌ A bad value can run to completion. An inflow node with `inflow = nan` does
  so. Its `dsflow` is `nan`, and the node below it receives no water
  ([ADR-0023](0023-negative-inputs-add-no-water.md) §6).
- ❌ Modellers need to know how expression functions treat `nan` and `inf`.

## Pros and cons of the options

### Option 1: Refuse both everywhere

- ✅ One check in the reader covers every plain number.
- ❌ It refuses values that some properties can use.
- ❌ `nan` and `inf` still occur in expressions.

### Option 2: Refuse `nan` in every plain-number field

- ✅ It stops a `nan` parameter from running to completion.
- ❌ It is still a blanket policy, and a property cannot opt out.

### Option 3: No blanket policy

- ✅ Each refusal sits with the property it protects.
- ❌ A property without a check accepts a value that it cannot use.

## Worked example

This unregulated user has no pump limit while the river is high.

```ini
[node.farm]
type = unregulated_user
loc = 0, 0
demand = 40
pump = if(data.river_csv.by_name.level > 2, inf, 10)
```

Before this ADR Kalix read `inf` here as the name of an input and refused the
model. Under §1 the model runs.

A rainfall-runoff node refuses a `nan` area (§2). Its `dsflow` would be `nan` for
the whole run, and the river below it would show zero flow. It checks before the first timestep, at no cost per timestep, and
its message meets §3:

```text
Error in node 'c'. Catchment area must be a number, but was nan.
```

## Enforcement

- §1: **Structural.** The tokenizer reads both words as numbers through
  `number_word` (`src/functions/functions.rs`), and `RESERVED_WORDS` beside it
  reserves them. Held by `test_nan_and_inf_are_numbers` and
  `test_nan_and_inf_are_refused_as_offsets_windows_and_names`
  (`test_dynamic_input.rs`). An optimisation term cannot take either name, which
  `test_term_named_after_a_number_word_is_refused` holds. The IDE mirrors both in `ExpressionLanguage`.
- §2, §3 and §4: **Advisory**. Reviewers ask for the reason behind a new
  refusal and read its message.

## Links and references

- Related: [ADR-0004](0004-performance-on-the-hot-path.md),
  [ADR-0006](0006-expression-naming.md),
  [ADR-0023](0023-negative-inputs-add-no-water.md)
- Pull request: [#555](https://github.com/chasegan/Kalix/pull/555)

## Amendments

*None yet.*
