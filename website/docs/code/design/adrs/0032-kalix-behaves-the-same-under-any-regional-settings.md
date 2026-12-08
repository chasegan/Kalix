---
title: "ADR-0032: Kalix behaves the same under any regional settings"
---

# ADR-0032: Kalix behaves the same under any regional settings

- **Status**: Proposed
- **Date**: 2026-12-08 (the dot decimal of §2 was decided on 2026-07-03
  and is recorded here retrospectively)
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, ide, python

## Context and problem statement

A computer has regional settings: a language and a country, which Java calls
the default locale. Some Java methods consult it when they are not given a
locale. `"INFLOW".toLowerCase()` gives `inflow` on most computers and
`ınflow`, with a dotless ı, on one set to Turkish. `String.format("%.2f",
1.5)` gives `1.50` on most computers and `1,50` on one set to German.

Kalix has met both. In July 2026 a comma-decimal locale would have written
commas into model files and CSV output, and the IDE was made to format
numbers the same everywhere (commit 975d2097). This ADR records that
decision retrospectively. In December 2026 the review of #522 found that
the IDE's linter, under a Turkish locale, reported `IF(` as an unknown
function and `table.Inflow(x)` as an undefined table, in a model the engine
reads.

The question: may anything Kalix does depend on the regional settings of
the computer it runs on?

## Decision drivers

- Manifesto §2.3 — correctness first. One model gives one result, and one
  set of lint messages, on every computer.
- Manifesto §2.2 — what you read is what runs. A model file read in
  Brisbane and in Istanbul is the same model.
- Manifesto §2.6 — use structure to make features robust to future
  changes. A rule each call must remember is a rule that will be forgotten.

## Considered options

1. **Leave it** — fix a regional failure when one is reported.
2. **Make each call independent of regional settings** — a type for names,
   and an explicit locale wherever text is folded or formatted.
3. **Set the IDE's default locale when it starts** — one line makes every
   call that consults it give the same answer.

## Decision

Chosen: **options 2 and 3 together**, because a model must mean the same
thing on every computer (Manifesto §2.2, §2.3). Option 3 makes every call
the same today. Option 2 keeps names right in code that runs without the
startup line, and makes the code say what it means.

1. **Nothing Kalix reads, matches, computes or writes depends on regional
   settings.** This covers the model file, data files, result files, the
   STDIO protocol, the linter, and every comparison of one name with
   another.
2. **The IDE sets its default locale to `Locale.ROOT` when it starts.**
   Every number it formats has a dot decimal, dates are written in ISO
   form, and case is folded the same way everywhere.
3. **A name is folded by `Name`, whatever the default locale is.** In the
   IDE a name from a model file is held as a `Name`, which folds ASCII
   letters only ([ADR-0031](0031-accept-any-case-in-the-model-file.md) §4).
   The engine lowercases with Rust's `to_lowercase` in some places and
   `to_ascii_lowercase` in others; neither consults regional settings, and
   they agree on every name Kalix accepts, since names are ASCII. New code
   folds other text with `Name.fold` or `toLowerCase(Locale.ROOT)`, and
   does not write a bare `toLowerCase()` or `toUpperCase()`.
4. **The IDE's own text is English everywhere.** That includes the
   buttons of Swing's standard dialogs (`Yes`, `No`, `Cancel`), which take
   their language from the default locale. A dialog drawn by the operating
   system, such as a file chooser, follows the operating system.

From July 2026 until this ADR the IDE set only its format locale, which
left Swing's buttons in the user's language. That was not intended.

This ADR does not decide how the IDE should show numbers and dates to a
person. Today it shows them as it writes them.

### Consequences

- ✅ A model lints, runs and saves the same on every computer.
- ✅ The 47 older calls that fold case by the default locale give the same
  answer everywhere, without being rewritten.
- ✅ A contributor has one rule to follow, and a reviewer one clause to
  cite.
- ❌ A person who expects a decimal comma sees a decimal dot. Accepted: a
  number on screen then matches the number in the file.
- ❌ A person whose computer is set to another language sees `Yes`, `No`
  and `Cancel` where they saw their own words. Accepted: the rest of each
  dialog was already English.
- ❌ §2 is one line run at startup, so code run without it, such as a
  unit test, behaves by the computer's locale. §3 covers names in that
  case; nothing covers the rest. See Enforcement.

## Pros and cons of the options

### Option 1: Leave it

- ✅ No work.
- ❌ A failure appears only on a computer the developers do not have, and
  is reported as a wrong result.

### Option 2: Make each call independent of regional settings

- ✅ The code says what it means, and is right wherever it runs.
- ✅ The rule can be checked by a tool, call by call.
- ❌ Every case conversion must be written with care, and 47 older ones
  are not.

### Option 3: Set the IDE's default locale at startup

- ✅ One line covers every call, including ones in libraries and the 47
  older ones.
- ❌ The code is right only because of a line elsewhere. Code run without
  that line, such as a unit test, behaves by the computer's locale, so a
  test can pass on one computer and fail on another.
- ❌ Swing's standard buttons become English. Keeping them in the user's
  language is possible, but the setting must be made again each time a
  look and feel is installed, which the IDE does in four places.

## Worked example

A model has a table and an expression that calls it:

```ini
[table.Inflow]
values = 0, 0,
         10, 5

[node.src]
type = inflow
inflow = IF(table.Inflow(1) > 0, 1, 0)
```

Before this ADR, on a computer set to Turkish, the linter lowercased
`IF` to `ıf` and `Inflow` to `ınflow`, and reported:

```text
Unknown function: 'ıf'
Unknown table: 'table.Inflow' (no [table.ınflow] section is defined)
```

Under §3 the linter folds both in ASCII, finds the function and the table,
and reports nothing, as it does everywhere else.

## Enforcement

- §1, engine — **Structural.** Rust's standard library does not consult
  regional settings: `to_lowercase`, number parsing and number formatting
  give the same result on every computer, and the engine does not use
  chrono's locale feature.
- §1, Python package — **Advisory.** The package passes text to the engine
  and does not fold or format by locale.
- §2 — **Structural** when the IDE is started from `KalixIDE.main`,
  which calls `Locale.setDefault(Locale.ROOT)`. **Advisory** for code run
  without it. Nothing tests the line itself.
- §3, names — **Structural.** `Name` and `NameMap` (`com.kalix.ide.utils`).
  Held by `NameTest.theFoldDoesNotFollowTheDefaultLocale` and by
  `CaseForgivingLintTest.aModelLintsTheSameUnderATurkishDefaultLocale`,
  which lints two models under a Turkish default locale.
- §3, other text — **Advisory.** 47 calls to `toLowerCase()` or
  `toUpperCase()` without a locale remain in 32 files, and one method
  reference (`String::toLowerCase`), all written before this ADR. §2 makes
  them give the same answer everywhere when the IDE runs. A Checkstyle
  rule that refuses a new one, method references included, would make
  this Structural once they are converted.
- §4 — **Structural**, through §2.

## Links and references

- Related: [ADR-0031](0031-accept-any-case-in-the-model-file.md) §4, which
  says names match ignoring case; this ADR says how the fold is done.
- Commit 975d2097 (2026-07-03), "Pin dot-decimal number formatting
  regardless of OS locale": the origin of §2.
- Issue: [#522](https://github.com/chasegan/Kalix/issues/522), whose review
  found the Turkish failures.

## Amendments

*None yet.*
