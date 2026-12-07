---
title: "ADR-0030: Accept any case in the model file; store names lowercase"
---

# ADR-0030: Accept any case in the model file; store names lowercase

- **Status**: Proposed
- **Date**: 2026-12-08
- **Deciders**: Proposed by Ciaran (@Eldred777)
- **Tags**: engine, ide, language, io

## Context and problem statement

This ADR supersedes the lowercase requirement of
[ADR-0006](0006-expression-naming.md) §2.6, which required that definition
names in a model file be lowercased. The rest of §2.6 stands - which
characters a name may hold is not decided here.

ADR-0006 §2.6 named `[fn]` names and parameters and `[var.*]` blocks and keys.
In the engine, tables, crops, account groups, RAS names, and constants were
held to the same rule without an ADR. Account names were lowercased silently,
and `[data]` names read capitalised lines as files only (i.e. not accepted as
an alias). Node names were already amended in ADR-0006 to accept either case
(ADR-0006 amendment 2026-10-29). All references in the expression language
already matched ignoring case, so pinning names to lowercase prevented no
ambiguity (see #522).

Postel's law, also known as the robustness principle, advises: "Be
conservative in what you send, be liberal in what you accept." Kalix is
liberal in the names it reads (§1) and conservative in the names it writes
(§3).

The question: may a name the modeller defines use capitals, and if so,
which spelling does Kalix keep?

## Decision drivers

- Manifesto §2.5 — built for serious practitioners. A rule that refuses a
  clear intent costs an expert time and protects nothing.
- Manifesto §2.6 — one thing has one name. Two spellings that differ only
  in case name one thing.
- Manifesto §2.2 — what you read is what runs. A name means the same in any
  case, so writing it lowercase changes the text, never what runs.
- Where the modeller is referring to something — a Kalix section, property,
  keyword or value, or a name they defined earlier — the case they type
  should not matter.
- Where the modeller is naming something, Kalix should accept what they
  wrote.
- An `[outputs]` entry both refers to a recorded series and sets a column
  header in the output file.

## Considered options

1. **Keep the strict lowercase rule** — fix only the error messages.
2. **Any case, stored lowercase.**
3. **Any case, stored as first written** — each name keeps the spelling of
   its definition.

## Decision

Chosen option: **2, any case, stored lowercase**, because one name has one
spelling (Manifesto §2.6), so that canonical output reflects that two model
files that differ only by case are in fact the same model.

1. **Every name a modeller defines may use capitals.** The same case rule
   applies to every kind of name.
    - This covers `[fn]` names and parameters, `[var.*]` blocks and keys,
      constants, tables, crops, account groups, accounts, RAS names, `[data]`
      aliases and node names.
    - This applies to future model sections or properties that are added.
      Note explicitly that this does not cover the annotation language.
2. **Kalix stores a name lowercase.** A definition and every reference to
   it are stored lowercased; no other spelling of the name is kept.
3. **Kalix writes a name as it stores it.** Canonical save writes every
   name lowercase, in its definition and each reference to it (`ds_N`,
   `regulated`, `accounts`, combinations, expressions and `[fn]` bodies).
   Standard save leaves unchanged sections as written.
4. **References to a name internally are case-independent.** Spellings that
   differ only by case refer to the same thing.
5. **References to a name externally may be case-dependent.** Where
   the engine performs IO, the names it uses may be case sensitive. Today,
   that means:
    1. *`[data]` paths.* A path names a file so Kalix uses it as written. Two
       bare entries that differ only in case are still one entry to the
       expression language, and refused as a duplicate.
    2. *`[outputs]` entries.* An entry is *matched* ignoring case, but it
       also sets a column header in the output file, so the header takes
       the first entry as written.
6. **Kalix's own words match in any case and are written lowercase.**
   Built-in function names, keywords, literals, section headers and keys:
   `MEAN(x)` and `mean(x)` are one call. Documentation and examples write
   them lowercase.

This ADR covers case in the model file: the names a modeller defines and
how they leave the engine (§1–§5), and Kalix's own words (§6). It does not
change ADR-0010 §4, which holds annotation keys to the strict rule of
ADR-0006 §2.6, lowercase included. ADR-0017 §3 cites §2.6 for
case-insensitive matching; §4 here restates it, so this ADR is a valid
citation there too.

### Consequences

- ✅ A model written with capitals loads.
- ✅ A canonical save is the same whatever case the model was written in.
- ❌ A canonical save lowercases names the modeller wrote with capitals.
  Accepted, so that Kalix is conservative in what it writes (Postel's law,
  above): a model, however its names are spelled, is always saved as the
  same text.
- ❌ Node names are shown lowercase where they were shown as written, and
  sort in another order where they had capitals. Accepted, because one
  name has one spelling (§2).

## Pros and cons of the options

### Option 1: Keep the strict lowercase rule

- ✅ No change to the engine.
- ❌ Keeps an error that protects nothing, since matching already ignored
  case.

### Option 2: Any case, stored lowercase

- ✅ Accepts what the modeller wrote; one name, one spelling.
- ✅ A canonical save is the same whatever case the model was written in.
- ✅ A name has one spelling inside Kalix, so no lookup can compare the
  wrong one.
- ❌ Kalix rewrites the modeller's capitals on canonical save.

### Option 3: Any case, stored as first written

- ✅ Kalix keeps the modeller's capitals.
- ❌ Two files of one model, spelled differently, save as different text.
- ❌ Each name carries a second spelling beside the one it is matched by;
  a lookup that uses it misses a match.

## Worked example

A var block and a reference to it, written with capitals:

```ini
[kalix]
start = 2020-01-01T00:00:00
end = 2020-01-03T00:00:00

[var.Demand]
Target = 5 * 2

[node.weir]
loc = 0, 0
type = inflow
inflow = var.Demand.Target
```

Under ADR-0006 §2.6 the engine refused to load the model:

```text
Error: Error on line 5: Invalid var block name 'Demand'
```

Under this ADR the model loads and runs (§1). The reference resolves
ignoring case (§4), and canonical save writes the names lowercase (§3):

```ini
[kalix]
start = 2020-01-01T00:00:00
end = 2020-01-03T00:00:00

[var.demand]
target = 5 * 2

[node.weir]
loc = 0, 0
type = inflow
inflow = var.demand.target
```

## Enforcement

- §1 — **Structural.** `misc_functions::is_valid_bare_name` and
  `is_valid_variable_name` (engine) and `ExpressionLanguage.BARE_NAME`
  (IDE) take letters in either case. Held by
  `definition_names_in_any_case_load_and_match`
  (`test_case_forgiving_ini.rs`),
  `test_mixed_case_and_digit_leading_node_names_are_accepted`
  (`test_reference_validation.rs`), and in the IDE by
  `definitionNamesMayBeWrittenInUpperCase` (`CaseForgivingLintRulesTest`)
  and `mixedCaseAndDigitLeadingNamesAreAccepted` (`NodeNameLintTest`).
- §2 — **Structural.** Readers lowercase each name before storing it and
  keep no other spelling, so no lookup can compare one.
  `fn_registry::validate_definition_name` lowercases before
  `reserved_name_kind`; the IDE folds the same way in `FnRegistry`. Held
  by `a_capitalised_fn_name_collides_with_its_builtin`
  (`test_case_forgiving_ini.rs`), and in the IDE by
  `testReservedNameInUpperCase` (`FnSectionValidatorTest`).
- §3 — **Structural** in the engine. The canonical writer stores names
  lowercase and lowercases every value in node, var, RAS and `[fn]`
  sections. Held by `canonical_save_writes_names_lowercase`,
  `test_regulated_names_in_any_case` and
  `standard_save_of_an_unchanged_model_is_verbatim`. The IDE has no
  canonical save; its edit commands write a name as the modeller types it
  (`CommandExecutorCaseTest.anAddedAliasIsWrittenAsTyped`).
- §4 — **Structural**, through §2: every lookup compares the lowercase
  spellings. Held by `definitions_differing_only_in_case_are_refused` and
  `a_node_reference_in_an_expression_resolves_in_any_case_and_saves_lowercase`
  (`test_case_forgiving_ini.rs`), `test_regulated_names_in_any_case`
  (`test_confluence_order_routing.rs`), and in the IDE by
  `aRepeatedSectionInAnotherCaseIsADuplicateNamingBothSpellings` and
  `signatureMessagesQuoteTheSignatureAsWritten` (`CaseForgivingLintTest`).
- §5.1 — **Structural.** The reader passes the path to `load_input_data`
  unchanged, and the writer keeps it. Held by
  `a_data_path_keeps_its_case_when_read_and_saved`; its read half bites
  only on a case-sensitive file system (Linux CI).
- §5.2 — **Structural.** `DataCache::update_series_name` keeps the
  entry's spelling. Held by `test_output_series_retains_declared_casing`
  and `test_collect_output_series_uses_declared_casing`
  (`test_output_casing.rs`).
- §6 — **Structural.** The document folds headers and keys
  (`custom_ini_parser::FoldMap`), and the expression tokenizer folds
  built-in names. Held by `mixed_case_headers_and_keys_load_and_run`
  (`test_case_forgiving_ini.rs`) and
  `test_dynamic_input_case_insensitive_functions`
  (`test_dynamic_input.rs`).

## Links and references

- Supersedes: [ADR-0006](0006-expression-naming.md) §2.6, its lowercase
  requirement only
- Related: [ADR-0017](0017-resolve-references-at-load.md) §3,
  [ADR-0010](0010-annotations.md) §4
- Issue: [#522](https://github.com/chasegan/Kalix/issues/522)

## Amendments

*None yet.*
