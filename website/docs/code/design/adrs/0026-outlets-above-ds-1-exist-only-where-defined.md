---
title: "ADR-0026: ds_2 and above exist only where the model file defines them"
---

# ADR-0026: ds_2 and above exist only where the model file defines them

- **Status**: Proposed
- **Date**: 2026-12-04
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, io, ide

## Context and problem statement

Issue [#519](https://github.com/chasegan/Kalix/issues/519) asked for the
water a user diverts for itself to go down `ds_2`, so that a modeller can
carry it on into the model. Building it raised three questions that the node
types answered differently: where water goes when an outlet has no link,
what `dsflow` counts, and which `ds_N` results exist.

A splitter, a storage and a field put water at `ds_2` and above with or
without a link, recorded it, and counted it in `dsflow`. A user's `ds_2` to
`ds_4` existed only where linked. A modeller could not tell from the model
file which rule a node followed.

## Decision drivers

- Manifesto §2.2 — the rule should be readable from the node's section of
  the model file.
- Manifesto §2.6 — `dsflow` and `ds_N` should mean one thing on every node.
- Manifesto §2.3 — the mass balance still shows the water a node takes out
  of the model.
- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — a
  node that does not use an outlet should not pay for it.
- Manifesto §2.8 — no new property.

## Considered options

1. **Every outlet a node type has always exists.** A user would put its own
   take at `ds_2` with or without a link, as a splitter did its effluent,
   and the model would sweep it as an outfall.
2. **A user's `dsflow` is always its `usflow`**, with the take leaving at the
   user where `ds_2` has no link.
3. **`ds_1` always exists, and `ds_2` and above exist only where the model
   file defines them.**

## Decision

Chosen option: **3**. It can be read from the model file, it gives `dsflow`
one meaning, and a node pays for an outlet only where it has one.

1. **Every node has `ds_1`.** It is always recordable and always counts in
   `dsflow`. With no link, the water at it leaves the model there
   ([ADR-0022](0022-mass-balance-is-what-the-links-carry.md) §1).
2. **`ds_2` and above exist only where the model file defines them.** With
   no `ds_2 =` line the node has no `ds_2`: no result of that name, and no
   share of `dsflow`. A line that defines an outlet names the node below, so
   an outlet that is defined is one that has a link.
3. **Water bound for an outlet that does not exist leaves the model at the
   node.** The node counts it in its own figure, as it does any other loss.
   It is not an outfall and nothing is swept.
4. **`dsflow` is the sum of the outlets that exist.**
5. **A user's own take goes down `ds_2` where `ds_2` is defined**, added to
   what that outlet ordered. The own take is everything the user diverts
   that no supply outlet ordered: the take for its `order` or `demand`,
   carryover included, and a regulated user's opportunistic take. `ds_3` and
   `ds_4` carry only what was ordered on them. The priority between the
   outlets and the user, the limits, the accounts and the `diversion` result
   are unchanged.
6. **The line in the model file is the switch.** There is no property to
   turn an outlet on or off.
7. **Every node type with an outlet above `ds_1` follows this rule**: the
   users, the splitter, the storage and the field. A splitter's effluent, a
   storage's forced release and a field's return flow leave the model at the
   node where the outlet is not defined. `effluent` and `return_flow` record
   that water with or without the outlet. A storage's `ds_N_force_release`
   records the release asked for, and nothing records what was released
   through an outlet that is not there.
8. **Rejected: a user's `dsflow` that is always its `usflow`** (option 2). It
   was built. It does not depend on which outlets are defined, but it counts
   water that is at no outlet, which no other node's `dsflow` does, and it
   changes the `dsflow` of every user in every model.
9. **Rejected: a `ds_2` result on a user with no `ds_2`.** It would be a
   result for an outlet that §2 says is not there. Two forms were built with
   option 2 and dropped with it: a recorder index on the node, tested every
   step, and an outlet entry made only where the result is asked for.
10. **The model tells each node which of its outlets have a link**, before
    the node initialises, in one exhaustive match
    (`NodeEnum::set_linked_outlets`), in the manner of
    [ADR-0008](0008-ordering-knowledge-in-exhaustive-matches.md) §2. No node
    learns it from the reader.
11. **Only `ds_1` is swept for water with nowhere to go.** This narrows
    [ADR-0022](0022-mass-balance-is-what-the-links-carry.md) §4, which asked
    each node type about each outlet. Its amendment of 2026-12-04 records
    that.

### Consequences

- ✅ A modeller can define `ds_2` on a user and carry its take on into the
  model.
- ✅ A model with no `ds_2` on a user is unchanged.
- ✅ The order and flow phases of a user with no supply outlets are
  instruction for instruction those of `main`, by disassembly with field
  offsets kept: both phases of the regulated user on the plain accounts list
  and on a combination, and the flow phase of the unregulated user on the
  plain list. The node structs have no new field.
- ✅ Speed against `main`, by minimum of 30 interleaved runs over three
  sessions on an Apple M5, with `main` against itself in brackets: test 2,
  +0.7% to +1.0% (−0.9% to +0.5%); test 3, 0.0% to +0.4% (−0.2% to +0.5%);
  test 4, 0.0% to +0.4% (−1.0% to +0.3%); test 6, +0.4% to +0.5% (−0.1% to
  0.0%); test 10, −0.6% to +0.3% (−0.6% to +0.3%); test 12, −0.6% to −0.4%
  (0.0% to +0.3%). Test 2 has 72 unregulated users and runs code identical
  to `main`'s, so what it shows is where the code sits, as the 2026-10-06
  entry of ADR-0004 describes.
- ❌ A user's negative take is now negative water at `ds_2` where `ds_2` is
  defined. The 2026-12-04 amendment to
  [ADR-0023](0023-negative-inputs-add-no-water.md) records the guards that
  were built against it and left out.
- ✅ A node's mass balance is the same figure as before. Water bound for an
  outlet that is not defined was swept from the outlet and is now counted in
  the node, so a storage or field with such water is exact where it was a
  difference of two run totals, and can differ in its last digits. The
  regression suite verifies without a change to a mass balance report.
- ✅ Speed of the splitter, storage, field and sweep changes together
  against the commit before them, by minimum of 30 interleaved runs over
  three sessions on an Apple M5, with that commit against itself in
  brackets. 60 splitters in a chain with links on `ds_2`, −0.3% to −0.1%
  (−0.4% to +0.2%); the same with no links, −9.9% to −9.6%; 100 gauges with
  no link below them, −1.9% to −1.7% (−0.5% to +0.1%). Of the thirteen speed
  tests, the two with the most storages read highest: test 4, +0.2% to +1.0%
  (−0.1% to +0.7%), and test 10, +0.2% to +0.6% (−0.7% to +0.1%). A storage
  makes one more test each step, and test 10 shows it. No speed
  model has a field with a `return_fraction` or a storage that forces a
  release through an outlet with no link, and the two splitter models and
  the gauge model are not in the speed suite.
- ❌ The splitter's `effluent` recorder is a `u32` where the other recorders
  are an `Option<usize>`. With an `Option<usize>` the 60 linked splitters
  measured +5%, with a flow phase three instructions shorter than before.
  With the `u32` the splitter's hot fields sit at the offsets they had. The
  cause was not established (ADR-0004 §3.4).
- ❌ A model that records or reads `ds_2` to `ds_4` on a splitter, a storage
  or a field with no line for that outlet loses the result. An `[outputs]`
  entry records nothing, and a reference in an expression is refused when
  the model is configured. The linter flags both. No model in the
  repository does this.
- ❌ The `dsflow` of a splitter, storage or field that sends water to an
  outlet it does not define falls by that water. No model in the repository
  is in this position.
- ❌ A model with a node on a user's `ds_2`, where the user also diverts for
  itself, changes: that node now receives the user's own take as well. To
  keep the two apart, the node moves to `ds_3`.
- ❌ The node on `ds_2` did not order the user's own take. A storage there
  that holds a target level fills past it.
- ❌ A user's `ds_2` result is no longer the outlet's share alone, and a field
  on `ds_2` cannot show which of the outlet and the user was served first. A
  field on `ds_3` can.
- ❌ `dsflow` differs between a node with `ds_2` and the same node without
  it, by the water that goes down `ds_2`. Accepted: they are different
  models.
- ❌ `ds_1` exists without a link and the other outlets do not. Accepted: the
  main channel is every node's, and the others are the modeller's choice.

## Pros and cons of the options

### Option 1: Every outlet always exists

- ✅ One rule, with no case for the missing link.
- ❌ Every user gains an outfall, at about 1 ns a step each (ADR-0022), and a
  field among its hot fields.
- ❌ A user's `dsflow` becomes its `usflow` in every model.

### Option 2: A user's `dsflow` is always its `usflow`

- ✅ `dsflow` does not depend on which outlets are defined.
- ❌ See §8.

### Option 3: `ds_2` and above exist only where defined

- ✅ Read from the model file. No cost to a node with no such outlet.
- ❌ Two cases in a node's flow phase. Accepted: on a user the test is made
  only where it has supply outlets.

## Worked example

```ini
[node.farm_pump]
type = regulated_user
order = 20
ds_1 = river_below
ds_2 = farm_gauge
```

The 20 the user diverts arrives at `farm_gauge`, `dsflow` is `usflow`, and
the user's mass balance is zero. Without the `ds_2` line the 20 leaves the
model at the user, `dsflow` is `usflow − 20`, and the mass balance is −20.

## Enforcement

- **Structural** — §10 and §11: the two matches are exhaustive, so a new
  node type does not compile until it has answered.
- **Held by test** — §2 to §5 and §7:
  `src/tests/test_regulated_user_supply_outlets.rs`,
  `src/tests/test_unregulated_user_supply_outlets.rs`,
  `src/tests/test_splitter_without_ds_2.rs`,
  `src/tests/test_storage_without_an_outlet.rs` and
  `src/tests/test_field_soil.rs`. The IDE's linter flags an output of an
  outlet that is not defined (`OutputOfMissingOutletLintTest`).
- **Advisory** — §1, §6, §8 and §9, held by review. Nothing stops a new node
  type putting water at an outlet above `ds_1` that has no link. No sweep
  would find it, and it would show only in the report's `TOTAL`.

## Links and references

- Issue: [#519](https://github.com/chasegan/Kalix/issues/519)
- Related: [ADR-0022](0022-mass-balance-is-what-the-links-carry.md),
  [ADR-0023](0023-negative-inputs-add-no-water.md),
  [ADR-0004](0004-performance-on-the-hot-path.md)
- Docs: the Outlets section of `website/docs/docs/conventions.md`, and the
  pages of the five node types

## Amendments

*None yet.*
