---
title: "ADR-0035: The linter may miss an error but never invents one"
---

# ADR-0035: The linter may miss an error but never invents one

- **Status**: Proposed
- **Date**: 2026-12-15
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: ide, linter, language

## Context and problem statement

The IDE's linter checks a model while it is being written. The engine checks it
again when it loads. The linter is a second implementation of the engine's
rules, in Java, and the two can disagree in two ways:

- **A missed error.** The linter passes a model that the engine refuses.
- **A false error.** The linter reports an error in a model that the engine
  accepts.

Some rules are costly to check twice. The engine now works out arithmetic on
numbers when a model loads, so `moving_mean(x, 4 * 7, 0)` is valid and
`moving_mean(x, 5 / 2, 0)` is not. To tell them apart, the linter would need to
do the arithmetic itself. How closely must it follow the engine?

## Decision drivers

- Manifesto §2.2: the engine runs the model as written, so the engine has the
  final word on what is valid.
- Manifesto §2.5: an expert modeller must be able to trust an error.
- Manifesto §2.8: a second copy of the engine's rules is code to maintain.

## Considered options

1. **The linter agrees with the engine exactly.** A missed error and a false
   error are both bugs.
2. **The linter may miss an error, but never reports a false one.**
3. **The linter reports anything it cannot confirm.**

## Decision

Chosen option: **2**.

1. **A clean lint does not guarantee that the engine accepts the model.** The
   engine is the only full check.
2. **The linter reports an error only where the engine refuses the model.** A
   false error is a bug.
3. **Where the linter cannot tell, it reports nothing.** The engine reports the
   problem when the model loads.
4. **A warning may flag a model that runs.** It points at something that is
   probably a mistake. For example, the engine runs a model whose `[outputs]`
   entry matches nothing, and records nothing for that entry
   ([ADR-0017](0017-resolve-references-at-load.md) §4).
5. **A missed error is an improvement to consider, not a bug.** It is worth
   adding when the check is cheap and the mistake is common.

### Consequences

- ✅ A modeller can trust an error in the editor.
- ✅ The engine can accept more without the linter copying how it does so.
- ❌ Some mistakes appear only when the model loads.
- ❌ The engine's own messages must be good enough to fix the problem from.

## Pros and cons of the options

### Option 1: Exact agreement

- ✅ The editor shows every load error as it is typed.
- ❌ The linter must repeat the engine's work, including arithmetic, table
  lookups and function calls.

### Option 2: Misses allowed, false errors not

- ✅ The linter stays small.
- ❌ A gap can go unnoticed, because nothing reports it.

### Option 3: Report what cannot be confirmed

- ✅ Nothing invalid passes.
- ❌ Valid models show errors, and modellers learn to ignore them.

## Worked example

```ini
[node.town]
type = unregulated_user
loc = 0, 0
demand = moving_mean(data.use_csv.by_index.1, 5 / 2, 0)
```

The linter sees that the window length is arithmetic on numbers and reports
nothing (§3). The engine refuses the model when it loads:

```text
moving_mean's window length must be a positive integer, got 2.5
```

## Enforcement

- §2: **Partly held by test.** `FunctionExpressionValidatorTest` and
  `CaseForgivingLintRulesTest` pin expressions and values that the engine
  accepts as free of errors. No test yet compares the linter with the engine
  over the models in the repository.
- §4: **Held by test** for `[outputs]`, by
  `anOutputIsAnErrorForItsLayoutAndAWarningForNamingNothing`
  (`CaseForgivingLintRulesTest`).
- §1, §3 and §5: **Advisory.** Reviewers of a new lint error ask for the
  engine's refusal that it mirrors.

Two false errors are known. The linter refuses `loc = nan, 0`, and it refuses
repeated signs such as `--3`.

## Links and references

- Related: [ADR-0006](0006-expression-naming.md), whose Enforcement section says
  that the linter mirrors the engine and never leads it. This ADR says how
  complete the mirror must be.
- Related: [ADR-0017](0017-resolve-references-at-load.md),
  [ADR-0034](0034-let-each-property-accept-or-refuse-nan-and-inf.md)

## Amendments

*None yet.*
