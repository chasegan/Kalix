---
title: "ADR-0035: A clean lint does not guarantee that the model runs"
---

# ADR-0035: A clean lint does not guarantee that the model runs

- **Status**: Proposed
- **Date**: 2026-12-15
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: ide, linter

## Context and problem statement

The IDE's linter checks a model while it is being written. The engine checks it
again when it loads. The linter is a second implementation of the engine's
rules, in Java, and some rules are costly to check twice. Must the linter find
everything that the engine would refuse?

## Decision drivers

- Manifesto §2.2: the engine runs the model as written, so the engine has the
  final word on what is valid.
- Manifesto §2.8: a second copy of the engine's rules is code to maintain.

## Considered options

1. **The linter finds everything that the engine refuses.**
2. **The linter may miss things.**

## Decision

Chosen option: **2**.

1. **A clean lint does not guarantee that the model runs.** The linter is a
   help while writing a model, and it may miss a problem that the engine
   reports.

### Consequences

- ✅ The engine can gain a feature without the linter copying all of it.
- ❌ Some mistakes appear only when the model is run.

## Pros and cons of the options

### Option 1: The linter finds everything

- ✅ The editor shows every load error as it is typed.
- ❌ The linter must repeat the engine's work, including arithmetic, table
  lookups and function calls.

### Option 2: The linter may miss things

- ✅ The linter stays small.
- ❌ A modeller can be surprised by an error after a clean lint.

## Worked example

```ini
[node.town]
type = unregulated_user
loc = 0, 0
demand = moving_mean(data.use_csv.by_index.1, 5 / 2, 0)
```

The linter does no arithmetic, so it reports nothing. The engine works out the
window length when the model loads, and refuses it:

```text
moving_mean's window length must be a positive integer, got 2.5
```

## Enforcement

- §1: **Advisory.**

## Links and references

- Related: [ADR-0006](0006-expression-naming.md), whose Enforcement section says
  that the linter mirrors the engine and never leads it.

## Amendments

*None yet.*
