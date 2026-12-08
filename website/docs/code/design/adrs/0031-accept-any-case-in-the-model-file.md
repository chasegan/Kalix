---
title: "ADR-0031: Accept any case in the model file; store names lowercase"
---

# ADR-0031: Accept any case in the model file; store names lowercase

- **Status**: Proposed
- **Date**: 2026-12-08
- **Deciders**: Chas Egan (@chasegan); proposed by Ciaran (@Eldred777)
- **Tags**: engine, ide, language, io

## Context and problem statement

[ADR-0006](0006-expression-naming.md) §2.6 required every definition name in
a model file to be lowercase. It named `[fn]` names and parameters and
`[var.*]` blocks and keys. The engine held tables, crops, account groups, RAS
names and constants to the same rule without an ADR. Account names were
lowercased silently, and a capitalised bare `[data]` line was read as a file
path, never as an alias. Node names already accepted either case (ADR-0006
amendment 2026-10-29).

Every reference in the expression language already matched ignoring case, so
holding definitions to lowercase prevented no ambiguity (#522).

The question: may a name the modeller defines use capitals, and if so, which
spelling does Kalix keep?

## Decision drivers

- Manifesto §2.5 — built for serious practitioners. A rule that refuses a
  clear intent costs an expert time and protects nothing.
- Manifesto §2.6 — one thing has one name. Two spellings that differ only
  in case name one thing.
- Manifesto §2.2 — what you read is what runs. A canonical save that
  respells a name changes text the modeller wrote. This is the value the
  chosen option strains; the change is made in the file, visibly, and never
  changes what runs.
- Manifesto §2.3 — behaviour on failure stays traceable. A message should
  lead the modeller back to the line they wrote.
- An `[outputs]` entry both refers to a recorded series and sets a column
  header in the output file.

## Considered options

1. **Keep the strict lowercase rule** — fix only the error messages.
2. **Any case, stored lowercase.**
3. **Any case, stored as first written** — each name keeps the spelling of
   its definition.

## Decision

Chosen option: **2, any case, stored lowercase**, because one name then has
one spelling (Manifesto §2.6). Two model files that differ only in the case
of their names are one model, and they save as the same text.

1. **Every name a modeller defines may use capitals.** The same case rule
   applies to every kind of name.
    - This covers `[fn]` names and parameters, `[var.*]` blocks and keys,
      constants, tables, crops, account groups, accounts, RAS names, `[data]`
      aliases and node names.
    - A section or property added later follows the same rule.
    - Annotations are not covered. Annotation keys keep the lowercase rule
      ([ADR-0010](0010-annotations.md) §4, amendment 2026-12-08). A cluster
      name is matched ignoring case and shown as first written (ADR-0010,
      amendment 2026-11-10), because it is a label on the map and not a name
      the engine stores.
2. **Kalix stores a name lowercase.** A definition and every reference to
   it are stored lowercased; no other spelling of the name is kept.
3. **Kalix writes a name as it stores it.** Canonical save writes every
   name lowercase, in its definition and each reference to it (`ds_N`,
   `regulated`, `accounts`, combinations, expressions and `[fn]` bodies).
   Standard save leaves unchanged sections as written.
4. **References to a name internally are case-independent.** Spellings that
   differ only by case refer to the same thing.
5. **A file path and an output column header keep their written case.**
    1. *`[data]` paths.* A path names a file so Kalix uses it as written. Two
       bare entries that differ only in case are still one entry to the
       expression language, and refused as a duplicate.
    2. *`[outputs]` entries.* An entry is *matched* ignoring case, but it
       also sets a column header in the output file, so the header takes
       the first entry as written.
6. **Kalix's own words match in any case and are written lowercase.**
   Built-in function names, keywords, booleans, section headers and keys:
   `MEAN(x)` and `mean(x)` are one call. Documentation and examples write
   them lowercase.

This ADR covers case in the model file: the names a modeller defines and
how they leave the engine (§1–§5), and Kalix's own words (§6). Which
characters a name may hold stays with ADR-0006 §2.6 and its 2026-10-29
amendment.

### Consequences

- ✅ A model written with capitals loads.
- ✅ A canonical save writes every name the same way, whatever case the
  model was written in. Text that is not a name keeps its case: `[data]`
  paths, `[outputs]` entries (§5), table header labels and comments.
- ❌ A canonical save lowercases names the modeller wrote with capitals.
  Accepted, so that one model saves as one text.
- ❌ Node names are shown lowercase where they were shown as written, and
  sort in another order where they had capitals. This reaches mass-balance
  reports. Accepted, because one name has one spelling (§2).
- ❌ An error message that names a definition shows it in lowercase, which
  may not be the spelling the modeller wrote (Manifesto §2.3). The
  parser's duplicate messages quote both spellings and both lines; the
  rest are still to do (#522).
- ❌ A bare `[data]` line with capitals that could be a name, such as
  `Rain`, was a file path and is now a declaration, as `rain` always was.
  A file of that name is written `./Rain`
  ([ADR-0021](0021-data-file-extensions.md), amendment 2026-12-08).
- ❌ Two bare `[data]` paths that differ only in case are refused (§5.1),
  though a case-sensitive file system can hold both files. Accepted,
  because the expression language could not tell them apart; an alias for
  each resolves it.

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
  `definition_names_in_any_case_load_and_match` and
  `canonical_save_writes_a_data_alias_lowercase`
  (`test_case_forgiving_ini.rs`),
  `test_a_crop_name_in_any_case_is_one_name` (`test_crop_sections.rs`),
  `test_mixed_case_and_digit_leading_node_names_are_accepted`
  (`test_reference_validation.rs`), and in the IDE by
  `definitionNamesMayBeWrittenInUpperCase` (`CaseForgivingLintRulesTest`)
  and `mixedCaseAndDigitLeadingNamesAreAccepted` (`NodeNameLintTest`).
  **Advisory** for a section added later: nothing makes a new reader call
  these functions.
- §2 — **Advisory**, held by tests for the names that exist. Each reader
  lowercases a name at its own site before storing it; no type makes a new
  reader do so. Held for most of today's names by
  `canonical_save_writes_names_lowercase` (`test_case_forgiving_ini.rs`),
  for a crop by `test_a_crop_name_in_any_case_is_one_name`, and for a
  `[data]` alias by `canonical_save_writes_a_data_alias_lowercase`.
- §3 — **Structural** in the engine. The canonical writer writes names as
  stored and lowercases every value in node, var, RAS and `[fn]` sections.
  Held by `canonical_save_writes_names_lowercase`,
  `canonical_save_lowercases_vocabulary_in_place`,
  `test_regulated_names_in_any_case` and
  `standard_save_of_an_unchanged_model_is_verbatim`. No test saves a
  combination or `order_accounts`. The IDE has no canonical save; its edit
  commands write a name as the modeller types it
  (`CommandExecutorCaseTest.anAddedAliasIsWrittenAsTyped`).
- §4 — Held by the tests below, through §2: every lookup compares the
  lowercase spellings, so it is as strong as §2 is. Held by `definitions_differing_only_in_case_are_refused` and
  `a_node_reference_in_an_expression_resolves_in_any_case_and_saves_lowercase`
  (`test_case_forgiving_ini.rs`),
  `test_node_names_differing_only_in_case_are_refused`
  (`test_reference_validation.rs`), `test_regulated_names_in_any_case`
  (`test_confluence_order_routing.rs`),
  `a_capitalised_fn_name_collides_with_its_builtin`
  (`test_case_forgiving_ini.rs`). In the IDE the linter holds every
  section name, key and node name as a `Name` (`com.kalix.ide.utils`),
  which is equal to another when they differ only in case, and keys its
  maps with `NameMap`. Held by `NameTest`,
  `aRepeatedSectionInAnotherCaseIsADuplicateNamingBothSpellings`
  (`CaseForgivingLintTest`) and `testReservedNameInUpperCase`
  (`FnSectionValidatorTest`). The schematic's own model keys a node by its
  header's spelling and is **Advisory**.
- §5.1 — **Structural.** The reader passes the path to `load_input_data`
  unchanged, and the writer keeps it. Held by
  `a_data_path_keeps_its_case_when_read_and_saved`, whose read half bites
  only on a case-sensitive file system (Linux CI), and by
  `a_repeated_data_entry_in_another_case_names_both_spellings`.
- §5.2 — **Structural.** `DataCache::update_series_name` keeps the
  entry's spelling. Held by `test_output_series_retains_declared_casing`
  and `test_collect_output_series_uses_declared_casing`
  (`test_output_casing.rs`). That the first of two spellings wins is held
  in the document only, by
  `repeated_outputs_entry_in_any_case_header_is_kept_once`
  (`custom_ini_parser.rs`); no test runs a model with both.
- §6 — **Structural** for matching. The document folds headers and keys
  (`custom_ini_parser::FoldMap`), and the expression tokenizer folds
  built-in names. Held by `mixed_case_headers_and_keys_load_and_run`
  (`test_case_forgiving_ini.rs`),
  `test_dynamic_input_case_insensitive_functions`
  (`test_dynamic_input.rs`),
  `test_ras_keywords_actions_and_weights_ignore_case` (`test_ras.rs`) and
  `test_boolean_properties_are_read_in_any_case` (`test_model_io_ini.rs`).
  **Advisory** for documentation and examples writing them lowercase.

## Links and references

- Supersedes: [ADR-0006](0006-expression-naming.md) §2.6, its lowercase
  requirement only (ADR-0006 amendment 2026-12-08)
- Related: [ADR-0010](0010-annotations.md) §4 and
  [ADR-0017](0017-resolve-references-at-load.md) §3, each with an amendment
  of 2026-12-08 that points here
- Related: [ADR-0021](0021-data-file-extensions.md), amendment 2026-12-08,
  which says when a bare `[data]` line is a name
- Issue: [#522](https://github.com/chasegan/Kalix/issues/522)

## Amendments

*None yet.*
