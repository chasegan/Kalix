---
title: "ADR-0037: A run has one owner outside any window, and one id from launch"
---

# ADR-0037: A run has one owner outside any window, and one id from launch

- **Status**: Proposed
- **Date**: 2026-12-22
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: ide, cli

## Context and problem statement

The IDE starts one engine process for each model run. The main window showed
every run on one progress bar, so two runs at once overwrote each other. A
strip of progress rings and a list of runs in the status bar are to replace
the bar, and both sit outside the Run Manager window.

Until now a run existed only where the Run Manager window noticed it. The
window found sessions by comparing the session list with its tree. It gave
each run its name and its id at that moment, and it worked out a run's status
by matching text in the program's state description. A run launched before
the window was built had neither a name nor an id. A stopped run was recorded
as done. A run whose engine died stayed "Running".

A run also had three ids: the uid the engine generated at start-up, the IDE's
session key, and the IDE's run number. The uid arrived with the engine's
first message, so it did not exist while the run was launching.

The question is what a run is, who owns it, and what identifies it.

## Decision drivers

- Manifesto §2.6 — clarity wherever speed isn't the point. The IDE is off
  the hot path and is judged on being idiomatic and free of races.
- Manifesto §2.2 — transparency. The id the modeller sees is the id in the
  session log and on the wire.
- Manifesto §2.8 — less is more. One id and one status replace three ids and
  three status sources.
- [ADR-0016](0016-one-owner-pages-are-projections.md) §1 and §4 — one owner,
  with views as projections. This applies the same shape above window level.
- [ADR-0003](0003-identity-and-labels.md) §1 — identity is separate from
  label.

## Considered options

1. **The Run Manager window owns runs** — the shape that existed. The strip
   and the list would listen to sessions as well.
2. **The session is the run** — `SessionManager` becomes the owner.
3. **One owner outside any window, with the engine's uid beside the IDE's
   ids.**
4. **One owner outside any window, with one id that the IDE supplies to the
   engine.**

## Decision

Chosen option: **4**.

1. **A run has one owner, and no window is that owner.** The owner is built
   with the application and is confined to the event dispatch thread. A run
   is created there when the modeller presses Run, before any engine process
   exists. A launch that fails is a failed run.
2. **A run has one id.** It is 9 random bytes as unpadded base64url, which is
   12 characters. The IDE generates it and starts the engine with
   `kalix new-session --uid <id>`. The engine refuses an id of any other
   form, and generates its own when none is given. The session, the result
   cache and plotted series are keyed by this id, and the IDE holds no other
   id for a run.
3. **One engine process is one job.** The IDE does not reuse a run's session
   for a second run.
4. **A run's name is a label.** It defaults to `Run_N` in launch order, the
   modeller may change it, and it is unique among the runs held. The engine
   is never told the name.
5. **A run's state is reported and stored.** The states are launching,
   loading, running, done, stopped and failed, and the last three are final.
   The program that drives the session reports each transition as a typed
   event. An engine that exits under a run that is not finished fails that
   run. Nothing derives a run's state by reading another object.
6. **Views listen to the owner.** The Run Manager tree, the status-bar strip
   and the run list receive every change on the event dispatch thread. None
   of them discovers runs or holds a copy of a run's name or state.
7. **Whether a finished run has been looked at is view state.** It has one
   owner of its own, shared by the views, and is not a field of the run.
8. **"Last run" is the done run that was launched most recently.** A run that
   finishes takes "Last" only from a run launched before it. A stopped or
   failed run never takes it.
9. **The owner holds model runs only.** A type common to runs and
   optimisations is extracted when the Optimiser joins.

Option 1 leaves two places assigning names and reading status. Option 2 puts
labels in the protocol layer, and a launch that fails before the process
starts has no session to be the run. Option 3 keeps an id that arrives late.

### Consequences

- ✅ A run can be shown, stopped and removed before the Run Manager window
  exists.
- ✅ A run's id is the same string in the IDE, in the session log and in the
  engine's messages.
- ✅ A rename changes a field and sends one event, since the id is no longer
  tied to the object that held the name.
- ✅ A plot of "Last" never reverts to an older model when a slow run
  finishes late.
- ❌ The engine's command line changes. Accepted: the IDE and the engine are
  published together, and `new-session` without `--uid` behaves as before.
- ❌ A caller that supplies an id is responsible for its uniqueness.
  Accepted: 72 random bits make a collision negligible.
- ❌ Optimisation progress leaves the main window until the Optimiser joins
  the owner. Accepted: the Optimiser window shows its own progress.

## Worked example

A modeller presses Run on a long model, edits it, and presses Run again. Two
rings appear in the status bar, each with its own name and id, before either
engine has answered. The second run finishes first and becomes "Last". The
first finishes a minute later and its ring turns green, but "Last" stays with
the second run, which was launched later. The modeller stops a third run
during loading. It is recorded as stopped, the simulation is never sent, and
"Last" does not move.

## Enforcement

- **Structural**: the engine checks the form of `--uid` and refuses any
  other (`Session::with_id`, with tests on both sides of the pipe). A `Run`
  has a package-private constructor and setters, so only `RunRegistry` makes
  or changes one. `RunModelProgram` exposes no outputs or model text, and the
  Run Manager's tree is a `RunListener` with no session comparison left in
  it. `RunRegistryTest` pins the transitions of §5, the names of §4 and the
  "Last" rule of §8. `RunModelProgramTest` pins that a stopped run is
  reported as stopped and that a stop during loading is honoured.
- **Structural**: `RunAttention` is the one holder of what has been seen
  (§7), and `Run` has no such field. The strip and the run list take it and
  `RunActions` in their constructors. `RunAttentionTest` and `RunStripTest`
  pin when a ring appears and leaves.
- **Structural**: the "Last" rule of §8 is written once, in
  `RunRegistry.lastDone`, and the Run Manager asks it. The Run Manager window
  has no static entry points; `RunManagerPresenter` builds it and holds it.
- **Advisory**: §3 and §9 are held by review.

## Links and references

- Related: [ADR-0003](0003-identity-and-labels.md) — the id is the typed
  token and the name is its label.
- Related: [ADR-0014](0014-stdio-whole-lines-replies-by-content.md) — the
  protocol the program drives.
- Related: [ADR-0015](0015-view-state-is-not-persisted.md) — runs and their
  view state are live and are not saved.
- Related: [ADR-0016](0016-one-owner-pages-are-projections.md) — the shape
  this applies above window level.
- Related: [ADR-0025](0025-build-a-context-menu-when-it-is-shown.md) — the
  strip's menu is built when shown. The run list is a live view and not a
  context menu.

## Amendments

*None yet.*
