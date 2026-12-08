---
title: "ADR-0032: Kalix behaves the same under any regional settings"
---

# ADR-0032: Kalix behaves the same under any regional settings

- **Status**: Proposed
- **Date**: 2026-12-08 (§3 and §4 were decided on 2026-07-03 and are
  recorded here retrospectively)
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
2. **Kalix's own behaviour ignores regional settings** — reading, matching,
   computing and writing are the same everywhere.
3. **Set the whole default locale when the IDE starts** — one line makes
   every call that consults it give the same answer.

## Decision

Chosen option: **2, Kalix's own behaviour ignores regional settings**,
because a model must mean the same thing on every computer (Manifesto §2.2,
§2.3).

1. **Nothing Kalix reads, matches, computes or writes depends on regional
   settings.** This covers the model file, data files, result files, the
   STDIO protocol, the linter, and every comparison of one name with
   another.
2. **Case is folded without the default locale.** In the IDE a name from a
   model file is held as a `Name`, which folds ASCII letters only
   ([ADR-0031](0031-accept-any-case-in-the-model-file.md) §4). The engine
   lowercases with Rust's `to_lowercase` in some places and
   `to_ascii_lowercase` in others; neither consults regional settings, and
   they agree on every name Kalix accepts, since names are ASCII. Other text is
   folded with `Name.fold` or with `toLowerCase(Locale.ROOT)`. A bare
   `toLowerCase()` or `toUpperCase()` is not written.
3. **Numbers and dates are formatted without the user's locale.** The IDE
   sets its format locale to `Locale.ROOT` when it starts, so every number
   it formats has a dot decimal, and dates are written in ISO form.
4. **The labels Java supplies may follow the user's locale.** The text on
   a system dialog's buttons is the user's own. Nothing Kalix reads back
   depends on it.

This ADR does not decide how the IDE should show numbers and dates to a
person. Today it shows them as it writes them.

### Consequences

- ✅ A model lints, runs and saves the same on every computer.
- ✅ A contributor has one rule to follow, and a reviewer one clause to
  cite.
- ❌ A person who expects a decimal comma sees a decimal dot. Accepted: a
  number on screen then matches the number in the file.
- ❌ §3 is held by one line run at startup, so code run without it, such
  as a unit test, formats by the computer's locale. Accepted for now; see
  Enforcement.

## Pros and cons of the options

### Option 1: Leave it

- ✅ No work.
- ❌ A failure appears only on a computer the developers do not have, and
  is reported as a wrong result.

### Option 2: Kalix's own behaviour ignores regional settings

- ✅ One model, one meaning.
- ✅ The rule can be checked by a tool, call by call.
- ❌ Every case conversion must say what it means.

### Option 3: Set the whole default locale at startup

- ✅ One line covers every call, including ones in libraries and the 47
  that remain today.
- ✅ It can be used with option 2, as a backstop.
- ❌ It also sets the display locale, which §4 leaves to the user. A
  second line can set that back.
- ❌ The code is right only because of a line elsewhere. Code run without
  that line, such as a unit test, behaves by the computer's locale, so a
  test can pass on one computer and fail on another.

Option 3 is how §3 is held, with that same weakness, because the IDE has
over a hundred formatting calls and all want the same answer. It is not
used for case today.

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

Under §2 the linter folds both in ASCII, finds the function and the table,
and reports nothing, as it does everywhere else.

## Enforcement

- §1, engine — **Structural.** Rust's standard library does not consult
  regional settings: `to_lowercase`, number parsing and number formatting
  give the same result on every computer, and the engine does not use
  chrono's locale feature.
- §1, Python package — **Advisory.** The package passes text to the engine
  and does not fold or format by locale.
- §2, names in the IDE — **Structural.** `Name` and `NameMap`
  (`com.kalix.ide.utils`). Held by `NameTest.theFoldDoesNotFollowTheDefaultLocale`
  and by `CaseForgivingLintTest.aModelLintsTheSameUnderATurkishDefaultLocale`,
  which lints a model under a Turkish default locale.
- §2, other text in the IDE — **Advisory.** 47 calls to `toLowerCase()` or
  `toUpperCase()` without a locale remain in 32 files, and one method
  reference (`String::toLowerCase`), all written before this ADR. Most search, sort or display. Review traced four that would
  misbehave under a Turkish locale, without running them:
  `TablePropertyRegistry` (no Table View for `Type = ROUTING`),
  `OptimisationConfigManager` (`[OPTIMISATION]` judged invalid), and the
  enum lookups in `NodeTheme` and `ThemePreferences`. Once these are
  converted, a Checkstyle rule can refuse a new one, method references
  included, and make this Structural.
- §3 — **Structural** when the IDE is started from `KalixIDE.main`, which
  calls `Locale.setDefault(Locale.Category.FORMAT, Locale.ROOT)`.
  **Advisory** for code run without it.
- §4 — **Advisory.** `KalixIDE.main` leaves the display locale alone;
  nothing checks that it stays so.

## Links and references

- Related: [ADR-0031](0031-accept-any-case-in-the-model-file.md) §4, which
  says names match ignoring case; this ADR says how the fold is done.
- Commit 975d2097 (2026-07-03), "Pin dot-decimal number formatting
  regardless of OS locale": the origin of §3 and §4.
- Issue: [#522](https://github.com/chasegan/Kalix/issues/522), whose review
  found the Turkish failures.

## Amendments

*None yet.*
