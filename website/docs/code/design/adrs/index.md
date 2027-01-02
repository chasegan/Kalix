---
title: "Architecture Decision Records"
---

# Architecture Decision Records

This is the register of **Architecture Decision Records (ADRs)** for Kalix.
An ADR captures one decision: the problem that forced it, the options that
were considered, the choice made and why, and how that choice is held in
place. Together they explain *why the codebase is the way it is*, so that a
question argued through once is settled by citation, not re-argued each time
it comes up.

ADRs derive from the [Manifesto](../manifesto.md). The Manifesto says what
Kalix values; each ADR names the clauses that drove it. The Manifesto is
deliberately not a rulebook — the rules live here.

The conventions below are themselves a decision, recorded in
[ADR-0001](0001-record-decisions-in-adrs.md). This page is the short form.

## What gets an ADR

Write an ADR for a decision that:

- shapes the architecture of the engine, the IDE, the Python package, or the
  formats and protocols between them;
- sets a precedent that later work will follow;
- is hard to reverse, or affects more than one component;
- has been deliberately considered by the core team and should not be
  reopened without new information — **including ideas that were considered
  and rejected**. A rejected idea is often the most valuable ADR of all: it
  is the one most likely to be proposed again.

Don't write one for routine refactors, cosmetic choices, or anything the pull
request thread explains adequately on its own.

## Where they live

ADRs are canonical in the repository, under
`website/docs/code/design/adrs/`, and are published at
[kalix.org/code/design/adrs/](https://kalix.org/code/design/adrs/). They are
versioned alongside the code they justify, proposed and reviewed in pull
requests at the moment the decision is made, and anyone who clones the
repository has the complete record.

## Conventions

- **One file per decision.** Filename `NNNN-short-kebab-case-title.md`, e.g.
  `0005-node-definition-order.md`.
- **Numbers are sequential and never reused**, even when an ADR is later
  deprecated or superseded.
- **Status values:** `Proposed` → `Accepted` → optionally `Deprecated` or
  `Superseded by ADR-NNNN`. An ADR is accepted by the project lead
  ([Governance](https://github.com/chasegan/Kalix/blob/main/GOVERNANCE.md)).
- **Accepted ADRs are frozen, with one relief valve.** A change that does
  *not* reverse the decision — a clarification, a narrowing, a new data
  point, a retraction of one supporting claim — is added as a dated entry in
  the ADR's **Amendments** section, leaving the original text intact.
  Anything that reverses the decision is a new ADR that supersedes the old
  one; the old ADR's status is updated to point at it and is otherwise left
  alone.
- **Decision clauses are numbered** so they can be cited precisely:
  `per ADR-0002 §2.5`. A `§` number always refers to the numbered clauses
  of the ADR's **Decision** section, never to its other headings. Use that
  form in code comments, reviews, and commit messages.
- **Decision drivers cite the Manifesto** by clause (`Manifesto §2.2`). If a
  decision cannot be traced to a Manifesto value, either the decision is
  wrong or the Manifesto is missing something.
- **Every ADR names its enforcement** — how the decision is held in place.
  *Structural* means code or tests make a violation inconvenient or
  impossible; *Advisory* means it is held only by review and by the citing
  habit. Say which, honestly.
- **Retrospective ADRs are allowed and labelled.** A decision made before it
  was recorded gets an ADR with its original decision date and a note that it
  was recorded after the fact. Record only the options that were actually on
  the table; do not invent alternatives to make the record look thorough.

## Workflow

1. Copy [`0000-template.md`](0000-template.md) to `NNNN-title.md` with the
   next number and status `Proposed`.
2. Add the page to the ADRs section of the site navigation in
   `website/mkdocs.yml`, and a line to the index below.
3. Open a pull request. Discuss there — the thread is part of the audit trail.
4. On merge, the lead sets the status to `Accepted`.
5. If a later ADR supersedes this one, that later pull request also updates
   this ADR's status.

## Index

Newest first.

- [ADR-0040 — A patch keeps the inputs it does not change, and a loaded model does not watch the disk](0040-a-patch-keeps-the-inputs-it-does-not-change.md)
- [ADR-0039 — Python changes a model through patch, and does not set parameters by address](0039-python-changes-a-model-through-patch.md)
- [ADR-0038 — An empty storage has the area of its first row, and its losses take only the water available](0038-an-empty-storage-has-the-area-of-its-first-row.md)
- [ADR-0037 — A run has one owner outside any window, and one id from launch](0037-a-run-has-one-owner-and-one-id.md)
- [ADR-0036 — A function cannot read its caller's local variables](0036-a-function-cannot-read-its-callers-locals.md)
- [ADR-0035 — A clean lint does not guarantee that the model runs](0035-a-clean-lint-does-not-guarantee-a-run.md)
- [ADR-0034 — Let each property accept or refuse nan and inf](0034-let-each-property-accept-or-refuse-nan-and-inf.md)
- [ADR-0032 — Kalix behaves the same under any regional settings](0032-kalix-behaves-the-same-under-any-regional-settings.md)
- [ADR-0031 — Accept any case in the model file; store names lowercase](0031-accept-any-case-in-the-model-file.md)
- [ADR-0030 — Calibrate a loss or splitter table by the slope of each segment](0030-calibrate-a-table-by-the-slope-of-each-segment.md)
- [ADR-0029 — A loss or splitter table orders the smallest inflow that helps](0029-a-table-orders-the-smallest-inflow-that-helps.md)
- [ADR-0028 — A run can stream its results, and a run that does not is unchanged](0028-a-run-can-stream-its-results.md)
- [ADR-0027 — A past value is read only through a written offset](0027-a-past-value-is-read-only-through-a-written-offset.md)
- [ADR-0026 — ds_2 and above exist only where the model file defines them](0026-outlets-above-ds-1-exist-only-where-defined.md)
- [ADR-0025 — Build a context menu when it is shown](0025-build-a-context-menu-when-it-is-shown.md)
- [ADR-0024 — A Pixie file is one sequence of records that carries codec blocks, with no index](0024-pixie-carries-codec-blocks-with-no-index.md)
- [ADR-0023 — An input that asks a node for negative water adds none, and is recorded as given](0023-negative-inputs-add-no-water.md)
- [ADR-0022 — A node's mass balance is what its links carry](0022-mass-balance-is-what-the-links-carry.md)
- [ADR-0021 — A data file's name decides its format, and an unknown extension is CSV](0021-data-file-extensions.md)
- [ADR-0020 — Field crops take the basal coefficient only](0020-field-crops-take-the-basal-coefficient.md)
- [ADR-0019 — `distribute` shares one signed volume across a group by weight, capped and redistributed](0019-distribute-shares-a-volume-by-weight.md)
- [ADR-0018 — A user's accounts line combines accounts with | and &, and holds no values](0018-account-combinations-name-accounts-not-values.md)
- [ADR-0017 — Resolve every expression reference at load; check output entries for layout only](0017-resolve-references-at-load.md)
- [ADR-0016 — A view's state has one owner; its pages are projections](0016-one-owner-pages-are-projections.md)
- [ADR-0015 — Do not persist a model's view state](0015-view-state-is-not-persisted.md)
- [ADR-0014 — Write whole lines to the engine, and match its replies by content](0014-stdio-whole-lines-replies-by-content.md)
- [ADR-0013 — Package the IDE with the JDK's jpackage, not a plugin](0013-package-the-ide-with-jpackage.md)
- [ADR-0012 — Inputs must be in step with the simulation; Kalix does not realign them](0012-inputs-in-step-with-the-simulation.md)
- [ADR-0011 — Guard dependencies with a committed lockfile, not a scheduled audit](0011-no-scheduled-dependency-audit.md)
- [ADR-0010 — Carry IDE metadata in annotation comments](0010-annotations.md)
- [ADR-0009 — Add an option only when it is faster or clearer than what a modeller can already write](0009-options-faster-or-clearer.md)
- [ADR-0008 — State ordering knowledge per node type, in exhaustive matches](0008-ordering-knowledge-in-exhaustive-matches.md)
- [ADR-0007 — File-tree colour](0007-file-tree-colour.md)
- [ADR-0006 — Expression naming](0006-expression-naming.md)
- [ADR-0005 — Node definition order is execution order](0005-node-definition-order.md)
- [ADR-0004 — Performance on the hot path](0004-performance-on-the-hot-path.md)
- [ADR-0003 — Separate identity from labels](0003-identity-and-labels.md)
- [ADR-0002 — Context-menu style](0002-context-menu-style.md)
- [ADR-0001 — Record decisions in ADRs](0001-record-decisions-in-adrs.md)
