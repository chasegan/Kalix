---
title: "ADR-0033: A key is written bare and referenced through its section"
---

# ADR-0033: A key is written bare and referenced through its section

- **Status**: Proposed
- **Date**: 2026-12-10
- **Deciders**: Proposed by Ciaran (@Eldred777)
- **Tags**: engine, language, io

## Context and problem statement

Several sections define names with their keys, and an expression reaches
each through a namespace (ADR-0006 §2.5). In `[fn]` the key is bare, and
`storage_frac(v, cap) = v / cap` is called as `fn.storage_frac(...)`. In
`[var.accounting]` the key `headroom` is read as `var.accounting.headroom`,
and in `[data]` the aliased key `observed = ./gaugings.pxy` gives `data.observed.*`.

`[const]` was the exception. Its documentation had the key carry the prefix
(`const.low_flow_threshold = 120`). A bare key `k` loaded as a constant
named `k`, and no reference could reach it, because the reference
`const.k` looks for a constant named `const.k`. The model then failed with
"Unknown constant 'const.k'", although it declared `k`.

The question: how is a key in a section written, and how is the name it
defines referenced?

## Decision drivers

- Manifesto §2.6 — one rule, stated once, is clearer than a rule per
  section. A modeller who has written `[fn]` and `[var.*]` writes `[const]`
  the same way.
- [ADR-0006](0006-expression-naming.md) §1.3 and §2.5 — what the modeller
  defines is reached through a namespace. The section a definition sits in
  already names that namespace.
- Manifesto §2.2 — what you read is what runs. A declaration that loads but
  can never be read is hidden behaviour.

## Considered options

1. **Bare key, section namespace** — `[const] k = 2` defines `const.k`, and
   the prefixed form stays accepted.
2. **Prefixed `[const]` keys only** — a bare key is refused.
3. **Bare keys only** — the prefixed form is refused.
4. **Leave it** — a bare `[const]` key loads and cannot be referenced.

## Decision

Chosen option: **1, bare key, section namespace**, because one rule then
holds for every section (Manifesto §2.6), and every declaration can be read
(Manifesto §2.2).

1. **A key that defines a name is written bare, and the name is referenced
   as the section's namespace followed by the key.**
    - `[const] k = 2` defines `const.k`.
    - `[fn] f(x) = 2 * x` defines `fn.f`.
2. **In `[const]`, a key that already carries `const.` names the same
   constant**, because existing models write the prefix. So `const.k = 2`
   and `k = 2` both define `const.k`. Defining one constant both ways is
   refused.

This ADR covers keys that define a name. Rows of an `[acc.*]` table are not
keys, and an account is referenced as `acc.<account>`.

### Consequences

- ✅ `[const]` is written as `[fn]` and `[var.*]` are.
- ✅ Every constant a model declares can be referenced.
- ❌ `[const]` accepts two spellings of one name, the one place the rule of
  one name per thing (ADR-0006 §1.2) is bent. Accepted for backwards
  compatibility, because the prefixed spelling is what the `[const]`
  documentation taught and existing models are written with it. ADR-0006
  records the exception as an amendment.

## Pros and cons of the options

### Option 1: Bare key, section namespace

- ✅ One rule for every section.
- ✅ Models that write the prefix still load.
- ❌ A constant's key has two spellings.

### Option 2: Prefixed `[const]` keys only

- ✅ A constant's key has one spelling.
- ❌ `[const]` is the one section whose keys repeat the namespace.

### Option 3: Bare keys only

- ✅ One rule, and one spelling of each key.
- ❌ Refuses every existing model that writes the prefix.

### Option 4: Leave it

- ✅ No change to the engine.
- ❌ A bare key declares a constant that nothing can read.

## Worked example

A model with one bare and one prefixed constant:

```ini
[kalix]
start = 2020-01-01
end = 2020-01-03

[const]
k = 2
const.m = 3

[node.a]
type = inflow
loc = 0, 0
inflow = const.k + const.m
```

Before this ADR the engine refused to run the model:

```text
Error: Unknown constant 'const.k'. Declare it in [const] as 'const.k = <number>'.
```

Under this ADR the model runs, and `inflow` is 5 (§1, §2). A file that
defines one constant both ways is refused (§2):

```ini
[const]
k = 2
const.k = 3
```

```text
Error: Error on line 3: Constant 'const.k' is already defined on line 2
```

## Enforcement

- §1 — **Structural** for `[const]`. `constant_name_for_key` in
  `src/io/ini_model_io_versions/ini_doc_model_io_0_0_1.rs` maps each key to
  its constant as the section is read, and the writer writes each constant
  as a bare key whenever it renders `[const]`. Held by
  `test_bare_const_key_defines_the_prefixed_constant` and
  `test_saves_write_each_constant_key_bare` (`test_model_io_ini.rs`). The
  readers of the other sections already hold §1. **Advisory** for sections
  added later, which review holds to it.
- §2 — **Structural.** The reader refuses a second key that maps to the
  same constant, and so does a merge patch. A merge patch and a property
  query find the declared key through the same function
  (`declared_constant_key`, beside `constant_name_for_key`). Held by
  `test_const_defined_both_ways_is_refused` (`test_model_io_ini.rs`),
  `patch_merge_overrides_a_constant_written_the_other_way` and
  `patch_merge_refuses_a_constant_set_both_ways` (`model_patch.rs`), and
  `a_constant_is_found_whichever_way_it_was_written` (`model_query.rs`).
  The IDE linter checks each `[const]` key's name after an optional
  `const.` and reports a constant defined both ways
  (`SectionValidator.validateConstantNames`, held by
  `CaseForgivingLintRulesTest`).

## Links and references

- Related: [ADR-0006](0006-expression-naming.md)

## Amendments

*None yet.*
