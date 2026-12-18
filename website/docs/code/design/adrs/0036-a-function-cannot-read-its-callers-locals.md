---
title: "ADR-0036: A function cannot read its caller's local variables"
---

# ADR-0036: A function cannot read its caller's local variables

- **Status**: Proposed
- **Date**: 2026-12-18
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: expressions, functions

## Context and problem statement

A `[fn]` body can use a bare name, such as `a` in `k(x) = a + x`. When the
body neither takes `a` as a parameter nor assigns it, what does `a` mean?

Kalix expands each call when the model loads. It gives the body's parameters
and locals private names, so they never clash with the caller's names. Until
this decision, any other bare name was left as written. It then took the
value of the caller's local of that name, if the caller had one. So
`{ a = 5; fn.k(1) }` gave 6, while `fn.k(1)` on its own failed to load. This
was never decided or documented.

## Decision drivers

- Manifesto §2.2: what you read is what runs. A function should mean the
  same at every call site.
- Manifesto §2.6: an error should point to the line that is wrong.

## Considered options

1. **Closed.** A body sees only its parameters, its own locals and model
   references.
2. **Caller's scope.** A body may read the caller's locals.

## Decision

Chosen option: **1**.

1. **A body reads only its parameters, its own locals and model references.**
   Model references are the dotted names, such as `data.*`, `node.*`,
   `const.*`, `sim.*`, `table.*`, `fn.*` and `this.*`.
2. **A body local is read only below its assignment.** A bare name that is
   neither a parameter nor assigned above its use is refused when the model
   loads, at the function's line, whether or not anything calls it.
3. **A function's names and its caller's names are separate.** A parameter
   or local of a function never changes the caller's local of the same name,
   and the reverse.

### Consequences

- ✅ A function gives the same result for the same arguments wherever it is
  called.
- ✅ A misspelt name in a body is reported at the function, not at each node
  that calls it.
- ❌ A value that a body needs must be passed as an argument.

## Pros and cons of the options

### Option 1: Closed

- ✅ The meaning of a body can be read from the body alone.
- ✅ Renaming a local in one block cannot change a function's result.
- ❌ A function that needs several of its caller's values takes them all as
  arguments.

### Option 2: Caller's scope

- ✅ It needs no check, and it keeps the earlier behaviour.
- ❌ A function's result depends on names at each call site. Early Lisp and
  shell scripts read names this way, and most later languages chose not to.

## Worked example

```ini
[fn]
k(x) = a + x

[node.town]
type = inflow
loc = 0, 0
inflow = { a = 5; fn.k(1) }
```

The model is refused when it loads:

```text
in function 'k': 'a' is not a parameter, and is not assigned above its use (a function cannot read its caller's local variables, and a model reference needs a prefix such as data. or node.)
```

Passing the value as an argument gives 6, as intended:

```ini
[fn]
k(a, x) = a + x

[node.town]
type = inflow
loc = 0, 0
inflow = { a = 5; fn.k(a, 1) }
```

## Enforcement

- §1, §2: **Mechanical**, in the engine's `[fn]` reader
  (`fn_registry.rs`, `check_closed`). The IDE linter reports the same names.
- §3: **Mechanical**, by the private names that call expansion gives
  (`inline.rs`), and pinned by tests in `test_fn_inline.rs`.

## Links and references

- Related: [ADR-0006](0006-expression-naming.md), on the names an expression
  may use.

## Amendments

*None yet.*
