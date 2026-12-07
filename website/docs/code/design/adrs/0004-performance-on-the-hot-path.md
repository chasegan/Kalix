---
title: "ADR-0004: Performance on the hot path"
---

# ADR-0004: Performance on the hot path

- **Status**: Accepted
- **Date**: 2026-06-20 (recorded 2026-09-14, retrospectively, from the
  `performance` manifesto)
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine

## Context and problem statement

Kalix simulates every node at every timestep. A long run over a large
network is timesteps × nodes × the work inside each — hundreds of billions
of operations is normal, not exceptional. The simulation inner loop is where
Kalix wins or loses.

The conventional advice — write it naive, measure, optimise the hotspot
later — assumes the hot path is small and unknown, so you shouldn't guess
where it is. Here it is large and known. The question is what rules bind
inside that loop, and how they are kept from leaking into the rest of the
codebase where they would do harm.

## Decision drivers

- Manifesto §2.4 — obsessive about speed: the fast implementation is the
  default implementation; speed is built in from the start, not earned
  after profiling.
- Manifesto §2.3 — correctness first; behaviour on failure never so lean
  that a problem becomes untraceable.
- Manifesto §2.6 and §3 — clarity leads off the hot path; a speed loss taken
  for clarity says what the clarity buys.

## Considered options

1. **Measure-then-optimise everywhere** — the standard discipline: profile
   first, optimise only demonstrated hotspots.
2. **Fast by default on a defined hot path, clarity elsewhere** — name the
   hot path, bind strict rules there, and keep ordinary readable code
   everywhere else.

## Decision

Chosen option: **fast by default on a defined hot path**. The rules below
are mostly facts about the machine, not preferences; the load-bearing
judgement is §2, knowing which path you are on.

### 1. Fast by default — you don't need permission

Write the fast implementation the first time. You do **not** have to observe
a slow runtime, profile it, and "earn" the right to optimise. On the hot
path, the fast version *is* the default version (Manifesto §2.4). The
condition that makes measure-first sensible — a small, unknown hot path —
does not hold here.

### 2. Know the hot path

The **hot path** is everything that runs per-timestep / per-node /
per-element — the simulation inner loop and anything it calls. The rules in
§3 bind there, hard.

Everything else — model loading, setup, IO, the IDE, config parsing — is the
**cold path**, where clarity leads and ordinary, readable code is exactly
right. Most of the codebase is cold. Know which one you're in before you
write a line; §3 is not a licence to mangle cold code (§5).

### 3. Rules for the hot path

1. **A branch costs even when it isn't taken.** An `if` in the inner loop is
   evaluated hundreds of billions of times whether or not it ever fires —
   each one a fetch, a compare, and a chance to mispredict. Hoist invariant
   conditions out of the loop: decide once, at setup, and select the code
   path then, not per iteration. Before adding an `if` to the hot path,
   assume it will run 10^11 times.
2. **No hash maps on the hot path.** Hashing, probing, and the pointer-chase
   to a boxed value are far too slow per element. Resolve names and keys to
   small integer indices **once**, at setup, then index into contiguous
   arrays inside the loop. A hash map is the right tool for the setup code
   that *builds* those indices — that's cold. See also
   [ADR-0003](0003-identity-and-labels.md): resolve identity up front,
   don't carry strings into the loop.
3. **Don't allocate in the loop.** No per-timestep or per-element
   allocation. Pre-size and reuse buffers. Allocation churn bleeds
   performance even when no single line looks hot.
4. **Lay data out for the cache — and measure, don't reason from
   declaration order.** Sequential access over contiguous arrays beats
   chasing pointers through maps, linked structures, and boxed objects; the
   cache miss, not the instruction count, is usually what costs you. But a
   `repr(Rust)` struct's declaration order is not its memory order — rustc
   reorders fields freely — and a struct inside an enum cannot move that
   enum's stride, which is set by its largest variant. If you need
   declaration order to be memory order, say `#[repr(C)]` and accept its
   padding; otherwise you do not control it. Measure instead: `size_of`,
   `offset_of`, and a benchmark model shaped like the workload
   (`regression_tests/speed/`). If a struct on the hot path changes size and
   the benchmark moves, build a third binary: the old code plus dead padding
   to the new size, doing nothing else. Run all three. Only the gap between
   the real change and the padded one is yours; the rest is layout, and
   layout moves benchmarks by several percent on its own. Print `offset_of`
   for the hot fields in each build, because padding a `repr(Rust)` struct
   reorders it. Build every arm in one worktree with the source swapped
   between builds, and check each binary by content - a symbol only the
   change has, a size, a hash - before timing it. The padded build is a
   throwaway for attribution; the register records only real builds. This
   clause claims only what is measured:
   layout matters, and the mechanism is rarely the one you would guess. (See
   Amendments for the history of this clause.)
5. **Do each piece of work at the coldest place it can live.** Resolution,
   validation, allocation, and branch decisions belong at setup /
   `initialise` time, not inside the loop. Work done once is work the loop
   never pays for again.

### 4. Measure to verify, not to permit

Benchmarks (`benchmarks/`) exist to **confirm** you reached bare-metal and to
compare real alternatives — not to grant permission to care about speed
(that permission is standing, §1). Don't claim a speedup you haven't
measured, and re-run the benchmarks when you touch the hot path so a
regression can't slip in unseen.

### 5. Scope

This ADR governs the **Rust engine's hot path** without compromise. It does
not justify unreadable cold code, and it does not override the IDE's
commitment to clean, maintainable design (Manifesto §2.6). Speed leads in
the inner loop; clarity leads almost everywhere else. The skill is knowing
which you're in.

### 6. What speed yields to

When two implementations are both correct, take the faster one — even when
the difference is small, even when it is hard to measure. "The gain is
negligible" is not an argument for the slower version; leaving time on the
table has no compensating virtue, and small losses compound across 10^11
operations and across years of contributions. Do not turn §4's measurement
discipline around: measurement exists to verify speed claims and compare
real alternatives, never to argue that a free speedup is too small to bother
taking.

Speed yields to exactly three things (Manifesto §3):

1. **Numerical correctness, always.** Numerics and mass balance are never
   traded for speed, at any magnitude. A fast wrong answer is worthless.
2. **Error semantics, enough to let the modeller find the issue.** The
   behaviour on failure — what gets detected, what gets rejected, what the
   modeller is told — may be lean, but never so lean that a problem becomes
   untraceable. A fast silence where a signal was needed costs more
   modeller-hours than it saves machine-seconds.
3. **Clarity, on the cold path only (§5)** — and the trade must name what it
   buys ("this is clearer because…"), not merely observe that the cost is
   small.

### Consequences

- ✅ The engine's inner loop is written fast the first time, by everyone,
  without a profiling detour.
- ✅ A clear hot/cold boundary keeps the strict rules from degrading the
  readability of the rest of the codebase.
- ❌ Contributors must learn where the boundary is. Accepted: §2 is short,
  and the boundary (the simulation loop) is stable.

## Pros and cons of the options

### Option 1: Measure-then-optimise everywhere

- ✅ Never optimises the wrong thing.
- ✅ The industry default; needs no explanation.
- ❌ Its premise — an unknown hot path — is false here. The detour is pure
  cost.
- ❌ Invites slow code to land "for now" in the one place slow code is
  fatal.

### Option 2: Fast by default on a defined hot path

- ✅ Matches the actual shape of the problem: one large, known loop.
- ✅ Confines the strict rules to where they pay.
- ❌ Requires the hot/cold judgement of everyone who touches the engine.

## Worked example

**Objective-function masking (2026-07).** Candidate validation during the
masking pass, versus checking the final objective value for NaN. The
end-check was rejected on §6 grounds 1 and 2: `min()`, `if()`, and
comparisons launder NaN into finite values, so a blown-up parameter set
could score a plausible objective (a wrong number) with no trace of why (no
signal). The benchmark — which showed the checked loop no slower — answered
a speed question; it was never the reason to accept a slower option.

## Enforcement

`benchmarks/` and `regression_tests/speed/` for verification, plus review.
The hot/cold distinction (§2) is the load-bearing judgement. §3.4's layout
guidance and §6 are **Advisory**: held by review, by measurement, and by
citing them when a trade is proposed.

## Links and references

- Related: [ADR-0003](0003-identity-and-labels.md) — identity resolved up
  front on the IDE side, for the same reason §3.2 forbids strings in the
  loop.
- Related: [ADR-0005](0005-node-definition-order.md) — an engine feature
  deliberately *not* added; the order check is cold-path work.

## Amendments

- *2026-07-03* — §6 "What speed yields to" added, harvested from the
  objective-function masking decision above. The original text bound speed
  without saying what it yielded to.
- *2026-08-23* — §3.4 retracted its prescription that "cold configuration
  goes at the tail of hot structs", which had cited two ~3% regressions
  from field layout alone (DataCache registries, July 2026; `ConfluenceNode`
  `regulated` config, August 2026). That explanation is not plausible. In
  `ConfluenceNode`, `regulated_upstream` — declared last, beneath a comment
  asserting it was deliberately at the tail — sits at offset 248 of 624;
  and `NodeEnum`'s stride is 3880 bytes, set by a far larger variant, so
  growing `ConfluenceNode` from 472 to 624 bytes left the array the
  simulation loop walks byte-identical and measured as no change on a
  110-node, ten-confluence model. Whether the original measurements were
  noise, a real effect with a different mechanism, or a real effect since
  erased is unresolved, and deliberately left for a future performance pass
  now that `5_ordering_confluences` exists to test against. The clause now
  reads as above: layout matters; measure, don't reason from declaration
  order.
- *2026-09-03* — third data point for §3.4: padding `RoutingNode` (the
  stride-setting variant) by 4 KB — doubling `NodeEnum`'s stride from 3,880
  to ~7,980 bytes — measured as no change across speed tests 1/2/4/5
  (deltas −3.6% to +1.0%, interleaved runs, sign inconsistent). Stride
  sensitivity is flat at current model scales (~110 nodes ≈ 430 KB,
  L2-resident), so a `RoutingNode` diet — its fourteen inline `[f64; 32]`
  arrays are 3,584 of its 3,880 bytes — buys nothing today and stays
  deferred until a cache-spilling benchmark (thousands of nodes) exists to
  justify it.
- *2026-09-10* — fourth data point for §3.4, and the padded-build
  rule above: an intra-struct size change is NOT flat, even where
  stride is. Adding the forced-level fields grew `StorageNode` from 2,616 to
  2,800 bytes with `NodeEnum`'s stride untouched at 3,880 (`RoutingNode`
  still sets it), and both storage-bearing speed tests (4, ten storages; 5,
  five) moved −6.1% against a flat storage-free control (2), by interleaved
  A/B, 12 reps. A third binary — the same baseline plus `[u64; 23]` of dead
  padding, reaching 2,800 bytes with no behaviour change — split the effect
  in opposite directions: test 4 took +1.1% (noise) from the padding and
  −4.5% from the code; test 5 took −4.2% from the padding and −0.9% (noise)
  from the code. The storage-free control was flat throughout. (The two legs
  do not compose to −6.1% — they imply ≈ −3.4% and ≈ −5.1% — so the split
  and the headline are recorded as measured, not reconciled.) Two things
  follow. A multi-percent swing in `regression_tests/speed/` can be produced
  by bytes that do nothing, so a delta, in either direction, is not a result
  without the padded build beside it; and a speedup whose attribution flips
  between models is layout luck rather than an improvement, and must not be
  banked as a property of whatever change happened to carry it. One machine,
  one CPU, one session for the split — like the notes above, and not yet
  checked on another. Source: `0f45ef5` on `feat/SID`.
- *2026-09-14* — fifth data point for §3.4, and a rule for building the
  arms. Adding an optional `loss_rate` to `RoutingNode` grew it from 3,880
  to 4,056 bytes and moved every hot array 160 bytes down the struct;
  `4_regulated_system` went +7.4% and `5_ordering_confluences` +2.5%. Four
  builds in one worktree - the baseline, the baseline padded to 4,056 bytes
  with its offsets unchanged, the baseline carrying the new fields unused so
  that only its offsets moved, and the feature - split it: size −0.6%,
  layout +0.6%, code +8.1% (and −1.2%, +0.4%, +2.7% on test 5). The cost was
  runtime `if configured` selects carried through the PWL segment loop on
  the path every unconfigured reach runs: about 10% more instructions, more
  branches, and more stack reloads. Monomorphising the division routing on
  `const LOSS: bool` - one dispatch per step, the `false` instantiation
  identical to the pre-feature loop instruction for instruction - brought
  it to +0.6% and −0.2%, at the 0.9% noise floor, with a routing-free model
  moving by the same amount. Two things follow. A branch nobody takes is not
  free inside a hot loop; §3.5 says to decide at the coldest place, and for
  a per-node option that place is compile time. And a build-hygiene rule
  learned the hard way: a shared target directory silently reused one binary
  for all four arms and produced a flat decomposition that was fiction,
  twice, before a content check caught it - hence the wording in §3.4 above.
  Separately, the same source at three checkout paths gave three different
  binaries with the hot function the same size: a fact about bytes, not yet
  shown to move a benchmark. One machine, one CPU (Apple M5). Source:
  `c55325d1` on `feat/routing-loss-rate`.
- *2026-09-15* — sixth data point for §3.4. Adding `dead_storage` to
  `RoutingNode` behind a second const generic, `route_divisions::<LOSS,
  DEAD>`, left the unconfigured arithmetic byte-identical (35 fixtures) and
  still cost +8.0% on `4_regulated_system`, +6.2% on `5_ordering_confluences`
  and +2.6% to +4.4% on tests 2 and 3, six of six rounds. Five arms in one
  worktree split it. The three new fields alone (16 bytes, stride 4,056 to
  4,072, no code change) cost +2.4% to +3.7% on tests 3-5; head with only
  the two `DEAD = false` instantiations emitted was flat on test 4; head
  with `route_divisions` marked `#[inline(never)]` was +1.2% on test 4. So
  test 4 paid about +5% for four copies of the routing loop inlined into
  the flow phase, and every routing model paid about +3% for 16 bytes of
  layout - the opposite of the 2026-09-14 finding, where 176 bytes were
  flat. Keeping one field (`dead_storage`, the share derived where used;
  4,064 bytes) and the routine out of line gave +0.5%, +0.8%, +0.9%, −0.2%
  on tests 2-5, at the noise floor. The two flags were then folded into
  one, `route_divisions::<LOSS_OR_DEAD>`: losses and dead storage are used
  together, the arithmetic with a zero loss or a zero dead level is the
  plain arithmetic, and one configured copy leaves no branch to get right
  for one property and wrong for the other. Two things follow. A const
  generic keeps the callee's arithmetic but not the caller's size: each
  instantiation the dispatch names is inlined, and a hot function that
  grows with every option should be pinned out of line and measured. And
  the layout sensitivity of a struct is a fact about this struct at this
  size, not a rule to reason from: measure the fields-only arm every time.
- *2026-09-21* — seventh data point for §3.4: a field that changed the
  code the compiler emitted, not only where the data sits. Adding
  `zero_loss_limit` (8 bytes) to `LossNode`, read in the flow phase
  alongside `usflow`, left `NodeEnum`'s stride untouched at 4,064. The
  change lets the flow phase skip its table lookup beneath the inflow where
  the table starts to lose water. Measured on three models of 60 loss nodes
  in series, 200 years daily: one with no table, one running beneath its
  table's threshold, and one with a 1% table that never takes the skip. Arms
  built in one worktree and checked by hash, 11 interleaved runs, median
  simulation time. Declared between `mbal` and `usflow`, the field landed
  next to `usflow` and the compiler fetched the two with one paired load
  (`ldp`): the skipping models went −48% and −60%, and the never-skips model
  went +24.0% (41.4 to 51.3 ms, sd under 0.5). A fields-only arm - the field
  present and set at setup, the flow phase unchanged - measured +0.6%, so it
  was not the size. Declared after `usorders`, or last in the struct, the
  field sits at one and the same offset, the two values load separately (two
  `ldr`), the never-skips model is flat (−1.1% to −1.5%), and the skipping
  models gain −24% and −42% to −44%. So the same ~10 ms, about 2.3 ns per
  node per step, left the never-skips path and appeared on the skip path.
  The two builds' flow phases are instruction-for-instruction the same apart
  from field offsets and the one paired load. The unchanged baseline was
  itself bimodal on the beneath-threshold model (41 to 56 ms across runs,
  sd 3.5 to 7.0) where every other arm held under about 1 ms. Speed tests 4
  and 5, with one loss node between them, were flat throughout. The
  placement kept is the second, because it slows nothing; the larger
  figures of the first are recorded here and not claimed. The mechanism is
  not established. A store-forwarding stall on the paired load was the
  first guess, and the second measurement does not support it on its own.
  Open questions, none yet investigated, for whenever this is taken up in
  earnest. Whether the paired load is the cause or a bystander: a throwaway
  `#[repr(C)]` build could hold the two fields adjacent while forcing
  separate loads, or the reverse. Whether the stride matters: 4,064 is 32
  bytes short of 4,096, so a field at offset X in one node shares its low
  twelve address bits with offset X − 32 in the node before it, and the flow
  phase writes the next node's `usflow` just after reading its own fields;
  a build padded to a 4,096-byte stride would show whether that aliasing is
  in play. Whether the bimodal baseline follows the address the node array
  happens to be allocated at from run to run. Whether any of it appears on
  another CPU. And how much of it is the shape of the benchmark: 60
  identical nodes in series hand each value to the next through memory,
  which is a longer store-then-load chain than a real network offers. One
  machine, one CPU (Apple M5), one session. Source: `9bdf76cf` on
  `perf/skip-table-lookup-beneath-threshold`.
- *2026-09-21* — eighth data point for §3.4: code that is never executed
  moved a benchmark, twice, in one module. Both cases came from work on the
  ordering system (`src/ordering/simple_nodewise_ordering.rs`); in both the
  variants compared gave byte-identical results over all 43 regression and
  speed models with every recorder on, so none of this is work done
  differently. Arms built in one worktree with the source swapped and
  checked by hash, interleaved runs, median simulation time, against main.
  First: recording a confluence's `harmony_fraction` on the step it is
  used. The version that reads best moved the evaluation of the fraction
  from the ordering loop into `ConfluenceNode::run_order_phase`. On
  `2_unregulated_users` - a model with no confluence, which returns from
  `run_ordering_phase` at its first line, so that not one changed
  instruction runs - it measured +3.5%, +3.0% and +2.4% in three sessions of
  15 to 20 reps, against a previous commit within +0.5% of main. A version
  that leaves the evaluation in the loop and has it call a small recording
  method on the node measured +0.4%, −0.4% and +0.5% on tests 2, 4 and 5 in
  the same session, and was kept. Second: restructuring
  `initialize`, which runs once per run, with `run_ordering_phase` untouched
  ([ADR-0008](0008-ordering-knowledge-in-exhaustive-matches.md)). A version
  that gathered each node's incoming links into a `Vec` of `Vec`s measured
  +1.8%, 0.0% and +2.6% on tests 2, 4 and 5, and +2.3% to +2.5% on test 5 in
  two earlier sessions. A version keeping the longest travel time per node
  in one flat `Vec`, and gathering the links for confluences alone,
  measured 0.0%, −0.3% and −0.2% in the same session of 25 reps, and was
  kept. Along the way, pinning `run_ordering_phase` out of line with
  `#[inline(never)]`, in the change and in main, moved none of four arms
  beyond 0.3% of each other, so whether that function is inlined into
  `run_timestep` is not the lever. Two things follow. A change confined to
  cold code is not thereby free: time it, as §4 says of the hot path,
  whenever it lands in a module the hot path lives in. And when a variant
  measures slow for no reason the source explains, the productive move has
  been to write the same thing another way and measure again, which cost
  minutes each time; reasoning about why did not predict either result. The
  mechanism is not established. Where the compiler places the hot functions
  relative to one another is the obvious suspect and was not examined: no
  disassembly was compared and no symbol addresses were read. One machine,
  one CPU (Apple M5). Sources: `a5c1795a` on `refine/ordering-at-junctions`
  and `41dd2e84` on `refactor/ordering-setup`; the rejected variants are
  described in those commit messages and were not committed.
- *2026-09-22* — ninth data point for §3.4, and a possibility noted for
  later. Supply outlets (`ds_2` to `ds_4`) were added to both user nodes. The
  same two fields went into each struct - a `Vec` of outlet state, empty
  for almost every user, and the `dsorders` array widened from one order to
  four - and in both a user without supply outlets computes exactly what it
  did (all 43 regression and speed models byte-identical with every recorder
  on). Arms built in one worktree with the source swapped, checked by hash,
  interleaved runs of 15 to 30 reps, median simulation time against the
  previous commit. Tests 2 and 3 have 72 unregulated users each; tests 4 and
  5 have 16 and 20 regulated users; test 5 has 10 unregulated users and
  test 4 none. Layout first. For `RegulatedUserNode` a fields-only arm -
  the first version's new fields, about 96 bytes among the node's existing
  ones, and no new code - cost +3.7% and +3.9% on tests 4 and 5 with the
  control flat, which was the whole cost of that version. The feature with
  its new state cut to the two fields above, declared last (776 to 824
  bytes), measured −0.2%, −0.7%, −0.2% on tests 2, 4 and 5. For
  `UnregulatedUserNode` (720 to 768 bytes) a fields-only arm with
  the same two fields declared last cost +3.5%, +2.0% and +2.0% on test 2 in
  three sessions; declared first it measured −0.7%, +0.3%, −0.8%, +0.8% on
  tests 2 to 5 (30 reps); and three positions between gave −0.3% to +0.8% on
  test 2. `NodeEnum`'s stride was 4,064 throughout. So the same fields
  wanted opposite ends of two structs. Then code. Plain loops over the
  empty `Vec` cost +3.7% and +2.6% on the regulated-user models and +6.1% on
  test 2, so both nodes' phases are monomorphised on a `const` for whether
  the user has supply outlets, as the 2026-09-14 entry describes. For the
  regulated user, with the layout right, that landed at the noise floor
  (+0.2%, +0.7%, +0.8%). For the unregulated user it did not: pinned out of
  line +2.9%, not pinned +2.6%, the ordinary instantiation inlined with the
  other kept out of line and cold +2.2%, the same dispatching on a one-byte
  flag set in `initialise` +2.2%, +1.2%, +1.8%, +1.7% on tests 2 to 5 (30
  reps), and moving the outlet search out of `remove_dsflow` no change. Test
  4 moved with the rest although it contains no unregulated user and so runs
  none of the changed code. The lead accepted that cost on 2026-09-22 to
  keep the feature work moving. Three things follow. The 2026-09-15 lesson
  again, with a sharper edge: where a field should sit is a fact about one
  struct, and the answer for one struct was the opposite of the answer for
  the next, so build the fields-only arm and try positions - four positions
  were built and timed by a short script in a few minutes. Monomorphising on
  a `const` removes the work of an unused option, but not the test that
  chooses the instantiation, nor the growth of the node's arm in the shared
  dispatch: for a phase that is several times larger that is lost in the
  noise, and for one of a few nanoseconds per node per step it shows. And a
  possibility for later, which removes both: node sub-variants, for lack of
  a better word. A node type that the modeller sees as one
  (`type = unregulated_user`) could be held as more than one `NodeEnum`
  variant, the variant chosen once, at load, from how the node is
  configured. The common configuration's code and struct would stay exactly
  as they were, and choosing between them would cost nothing per step,
  because the enum's dispatch is already paid for. It is §3.5 taken as far
  as it goes: for an option fixed by the model file, the coldest place is
  load time. Nothing about it was built or measured; the nearest evidence is
  that adding the `FieldNode` variant to `NodeEnum` measured at the noise
  floor (+0.4%, +0.1%, +0.4%). The lead has deferred it to a consolidated
  performance effort once the feature set is more or less stable, because it
  multiplies variants behind one visible node type and is better designed
  once, across the nodes that would gain from it, than one node at a time.
  Candidates then: both user nodes with and without supply outlets, and any
  node whose phase is monomorphised on a `const` today (the routing node's
  `LOSS_OR_DEAD`). Every sub-variant adds an arm to every match over
  `NodeEnum`, and
  [ADR-0008](0008-ordering-knowledge-in-exhaustive-matches.md) §2 is what
  would make that safe: the compiler lists each place a new variant must
  answer. (This note was first written as an amendment to ADR-0008, which
  the commit message of `9f7f2f5d` points to; it was moved here the same
  day, before anything was published, because its subject is performance.)
  That the shared dispatch is the mechanism behind test 4 moving is a
  guess: no disassembly was compared. One machine, one CPU (Apple M5).
  Sources: `25267c90` and `9f7f2f5d` on `feat/user-supply-outlets`.
- *2026-09-28*, amended *2026-10-04* — tenth data point for §3.4, a quiet
  one. The field node was rewritten for crops: a `Vec` of crop slots, a
  layered soil profile and a fallow partition in the struct, which still
  came out smaller (1,056 to 960 bytes at `7c93b0f0`, 992 once
  `curve_number` and its two derived curves were added in `a3d72866`)
  because the field-level recorders left, and a longer flow phase.
  `NodeEnum`'s stride stayed 4,064 (the routing node's) throughout, so no
  other node's layout moved, and the shared dispatch gained nothing but a
  larger arm for a variant the speed models 1 to 5 do not contain.
  Interleaved runs against `main` (`7941635e`), median wall time of
  `simulate`: at `7c93b0f0`, 15 reps, +0.2%, +1.1%, −1.1% on tests 2, 4
  and 5; at the branch head after the review fixes, three sessions, −1.1%,
  +0.9%, +0.5% (11 reps, a reviewer's run), +1.5%, +0.4%, +2.3% (15 reps)
  and +0.9% and +1.3% on tests 2 and 5 (25 reps; by minimum +0.8% and
  +0.7%). Sign-inconsistent across sessions at a size that two of three
  put inside ±1.5%: the noise floor as this ADR has used the words, with
  the honest note that the last session leaned positive. One machine, one
  CPU (Apple M5).
- *2026-10-04* — eleventh data point, and a benchmark for §4. The field's
  own cost had never been measured because no speed model contained one.
  Speed test 7 now does: 25 farm storages each supplying four fields, 100
  fields with one crop apiece on the IDE template's order rule, 20 years
  daily (730,500 field-steps). Against the same network with gauges in
  place of the fields, interleaved, 11 reps, median simulation time from
  `-p`: 53.7 ms against 12.9 ms (sd 0.5 and 0.2), so 56 ns per field-step
  with the order rule. A reviewer's throwaway models in the same session
  put the field's own code at about 16 ns per step plus 13 ns per crop
  slot, with the rest the order expression's two offset reads through the
  evaluator, which is what speed test 3 exists to measure; a tabled kc
  cost about 4 ns per in-ground crop-step against a constant. Nothing in
  the flow phase allocates, the cold work (`planting`, `level_pour`) is
  out of line by attribute, and the `Option` the curve number is carried
  in is one predictable branch per partition per step, measured at the
  noise floor on the field model (+0.2 ns) and left as it is rather than
  monomorphised, per the 2026-09-22 entry's lesson about a second
  instantiation in the arm. Sources: `34de721e` and the two commits after
  it on `feat/field-phase-3`.
- *2026-10-06* — twelfth data point for §3.4, and the first measurement of
  the node sub-variants noted on 2026-09-22. The routing node's reach
  losses were rebuilt for #229 as `evap` with `dimensions`; the
  `loss_rate` and `dead_storage` of the 2026-09-14 and 2026-09-15 entries
  were reverted first, so `LOSS_OR_DEAD` no longer exists. The feature was
  first built as those entries describe (one struct, a `bool` set at
  initialise and tested once per step, the division routing monomorphised
  on a `const`) and then split: `RoutingNode<const USING_REACH_LOSS:
  bool>`, held as two `NodeEnum` variants, chosen by the reader from
  whether the node has `evap` and `dimensions`. Both report `type =
  routing`.
    - **Method.** Release builds, interleaved runs, minimum simulation time,
      every arm built in one worktree with the source swapped and hashed,
      outputs compared byte for byte. Speed tests 4 and 5 contain routing
      nodes and no reach losses; 8 and 9 are new, routing nodes and nothing
      else, without and with losses. One machine, one CPU (Intel Core
      i7-13700H, Windows 11). The entries above that name a CPU name an Apple
      M5, so the percentages are not comparable with theirs.
    - **Size.** The feature grew `RoutingNode` from 4,064 to 4,208 bytes. The
      split then grew `NodeEnum`'s stride to 4,216 without touching the
      struct: with two variants of the largest size the enum can no longer
      keep its tag in a spare bit pattern of one. A sub-variant of the
      stride-setting node costs every node in the array 8 bytes.
    - **The split saved no measurable time per step.** Against the commit
      before it (`aad65deb`): test 4 −2.8% to −4.6%, test 5 −1.7% to +0.1%,
      tests 8 and 9 within ±0.3%. With the per-step `bool` put back on top of
      the split, test 4 was still 3.4% faster, and test 8 sat within 1.3% of
      main at every commit on the branch. This is what the 2026-09-22 entry
      predicted for a phase of this size.
    - **What it appears to have bought is isolation.** Four changes to code that only a reach
      with losses runs (undoing a precompute, and `#[inline(never)]` on each
      of three small helpers) were applied in turn to the commit before the
      split and to the split. Before, the five builds spread 14% on test 4
      and 20% on test 5; after, 3% and 4%. Neither model runs a line of the
      changed code. Not repeated after main was merged in.
    - **Code that does not run per step still moved the benchmarks**, as on
      2026-09-21. Precomputing an intercept for the area lookup (`5905715b`)
      made test 4 8% slower. Pinning `route_divisions` out of line
      (`aad65deb`) undid that and took 3% to 5% off test 5; after the split
      the pin still carries the result (+2% and +19% without it), the
      2026-09-15 finding again. A reader change that runs once per node at
      load (`51cf87c1`) measured −4% on test 4 and up to −2% on test 5.
    - **Against main** (`e2bef820`), the head at `51cf87c1`, three sessions
      of 60: test 4 −3.1% to −4.0%, test 5 −0.2% to +0.2%, test 8 0.0% to
      +0.6%, and tests 1 and 2, with no routing node, −1.6% to +0.6%. One
      commit earlier, before the reader change, test 5 was +1.1% to +2.3%. By
      the 2026-09-10 entry the test 4 gain is not to be banked as a property
      of the routing change.
    - **Disassembly** (x86-64; the earlier entries' counts are arm64). The
      no-losses `route_divisions` is main's in everything that matters: 735
      instructions against 737, the same 128
      conditional branches, 9 `pow` calls and 5 bounds checks. The
      with-losses instantiation is a separate function of 1,318 instructions
      that a node without losses never enters. The routing node's flow phase
      is inlined into `NodeEnum`'s dispatch, with `route_divisions` still out
      of line.
    - **The padded builds were not a control for size.** Main with a `_pad`
      field taking `RoutingNode` to 4,208 bytes (the branch's size and
      offsets) and to 4,216 (its stride) measured +12% to +15% on test 5 for
      both and +13% on test 2 for the second alone, with test 8 flat. The
      branch, at the same size and offsets, does not pay this. In both builds
      the routing code is main's at main's address, but `RoutingNode::new`,
      which runs at load, grew by 144 and 160 bytes and moved every function
      after it. Main with the struct untouched and no-op instructions in
      `new` reproduces it (one session of 40): 144 bytes gave +15.2% on test
      5 and +4.8% on test 4, beside the build at 4,208 at +12.9% and +6.5%;
      176 bytes gave +14.1% on test 5 and +13.5% on test 2, beside the build
      at 4,216 at +12.5% and +12.7%; 160 bytes stayed within 2.4% on every
      test. The cost was where the code landed, and none of it was the data.
    - **What follows.** A sub-variant may be worth trying for isolation, not
      for the per-step choice, and isolation is the thing to measure, and to
      repeat, when the next candidate is tried; it was measured once here and
      not repeated after main was merged in. Its cost is 8 bytes of stride on every node, a
      reader that converts between the variants, and an arm at every match
      over `NodeEnum`: six in the ordering, where
      [ADR-0008](0008-ordering-knowledge-in-exhaustive-matches.md) §2 had the
      compiler list them, and three for the optimiser and the STDIO parameter
      list, which name node types by hand ahead of a wildcard arm and which
      the compiler did not list. And a padded build controls the size and
      offsets of one struct, not the binary: build the arm that moves the
      code and leaves the data alone beside it.
    - **On an Apple M5** (review, 2026-10-06, three to four sessions of 30,
      an identical rebuild within ±1%): the head is at or below main on every
      model, test 8 at 36 routing nodes −0.1%, and a fields-only arm, main
      carrying the new fields unused at 4,208 bytes, is flat. The test 3 and
      test 1 figures above have the opposite sign there (−2% each), which is
      the best evidence they are placement. Without the pin on
      `route_divisions` the cost lands on models with no routing node: test 3
      +25%, test 2 +6 to 9%.
    - **Not established.** Which function's placement carries the cost, and
      why 160 bytes is free where 144 and 176 are not. Whether the branch
      itself sits at a good placement or a bad one. A fields-only arm was
      not built on the i7; main still carries the alpha `loss_rate` and
      `dead_storage` fields and code, which such an arm would carry too.
    - The 2026-09-22 entry records that sub-variants were deferred to a
      consolidated effort across nodes. This is one node built ahead of that
      effort, recorded as a measurement for it and not as its design.
      Sources: `e8e110b3` and `51cf87c1` on
      `feat-routing-dead-storage-and-evap`.
- *2026-11-12* — thirteenth data point for §3.4: one recorder slot, never
  filled, cost 8% on a model that does not use the feature. #514 gave the
  storage node a `forecast_volume_adjustment` input and a recorder slot for
  its result. `StorageNode` grew from 2,832 to 3,160 bytes over the whole
  branch; `NodeEnum`'s stride stayed at 4,216. Against main, speed test 4
  (which orders with `order_through` and never runs the new code) measured
  +8.1% minimum and +7.8% median over 20 interleaved runs. Bisecting put
  the cost in the commit that added the adjustment, and that commit was cut
  into arms, 12 interleaved runs each, minimum and median against the
  commit before it:
    - the input field alone (128 bytes): +0.9% and +0.8%;
    - the recorder slot alone (`Option<usize>`, 16 bytes): +8.4% and +8.3%;
    - the slot declared and written to the cache if set, but never
      registered, so always `None`: +8.2% and +9.1%;
    - the whole commit: +8.3% and +10.0%.

  So the cost followed the slot and the code that tests it, not the input
  and not the recording. Moving the slot or the input first or last in the
  struct, boxing the inputs, padding by 16 or by 48 bytes, changing the
  inlining of the recording functions, and adding code that does nothing
  each left the cost in place. Holding the index as `Option<u32>` (8 bytes,
  `StorageNode` 3,152) removed it. The fixed head against main, 20
  interleaved runs: test 4 +1.3% and +0.5%; the same model ordering to a
  constant target −1.0% and −0.3%, and to an expression target +0.3% and
  +0.6%; test 5 +2.5% and +1.7%. Outputs are byte-identical with main. The
  mechanism is not established; the stride did not change. The test 5
  figure was not chased. One machine (Apple M5), one session. Source:
  `69fd6621` on `feat/storage-target-volume`.
- *2026-11-16* — fourteenth data point, for §3.5: the link transfer. After
  each node's flow phase the step looked up `outgoing_links[node]`, then
  `links[link_idx]`, then called `remove_dsflow`, which dispatches on node
  type and on outlet. By a count of instructions in the disassembly that was
  about a fifth of the cheapest model's step, and all of it follows from the
  topology, which is fixed at setup. The links are now laid out once, in
  execution order, as a flat list the flow phase walks with one cursor, and
  the primary outlet is taken through a method that inlines. Against main, by
  minimum of 30 interleaved runs: −2.6% to −6.6% on tests 2, 3, 4, 5, 7 and
  10, −0.4% on test 8, and −7.8% and −8.8% on copies of tests 2 and 5 with a
  flow var block. A control arm, main with the list built at setup and the
  loops unchanged, measured −0.6% to +0.6% on those tests. The flat list and
  the inlined take were not measured apart. One machine (Apple M5), one
  session. Source: `5cde2a7c` on `perf/fold-transfers-into-execution-order`.
- *2026-11-16* — fifteenth data point: a call that finds nothing to do still
  pays for its entry. Speed test 1 is one node at about 35 ns a step, and the
  step called the ordering phase and the account manager's start-of-step,
  each of which saved its registers and only then returned. Testing for
  nothing-to-do in the caller, with the work kept out of line, measured
  −7.0% and −7.1% on test 1 in two sessions. Advancing the date from the date
  held, where a step stays in the month, measured −4.1% and −4.6%; the same
  logic written as one function measured −1.0%. Both together: −9.6% twice.
  By minimum of 100 interleaved runs. No placement arm was built. Counts of
  instructions executed stood in for one, since placement cannot change
  them: the two changes remove about 33 and 98 instructions a step. On tests
  2, 4, 5 and 10 the changes read between −2.4% and +0.6% with no pattern,
  which is noise, so the 2026-09-21 finding that inlining
  `run_ordering_phase` is not a lever on those models stands. One machine
  (Apple M5). Sources: `ebb276f9` and `4b5b8c98` on
  `perf/small-model-step-overhead`.
- *2026-12-02* — sixteenth data point: the run-error context store is not a
  lever. Each node, var block and `[ras.*]` section writes its index to a
  thread-local cell every step (§3.5). Against main, by paired median of 30
  interleaved runs of the 13 speed tests, a build with every such store
  deleted measured −0.9% to +1.0% and one writing a `DataCache` field
  instead measured −0.4% to +1.4%, where main against itself measured −0.5%
  to +0.2% (Apple M5). On a Windows laptop the same two measured −1.0% and
  +0.3% on the suite mean, with single models moving up to 3.4% between two
  builds of main, and a guard that writes only on unwind measured −0.1%. The
  thread-local stays. Sources: issue #525, pull request #538, `35d6475f`.
- *2026-12-08* — seventeenth data point, for §3.4: cold code inlined beside hot
  code. `RemovalTable::build` checks a loss or splitter table and builds what
  the node runs on, once per run
  ([ADR-0029](0029-a-table-orders-the-smallest-inflow-that-helps.md)).
  Inlined into the two nodes' `initialise`, it ran speed test 5 4.0% to 6.2%
  slower, test 13 1.9% to 3.1% slower and test 4 1.5% to 2.5% slower. Test 4
  has neither node. Every function of the flow and order phases was the same
  instruction for instruction as on main, at different addresses. Out of
  line it still measured +4.8% on test 5. Out of line and `#[cold]` it
  measured +1.2% to +2.1% on test 5 and +0.1% to +1.8% on test 4. With its
  two helpers out of line too, test 5 was the only one of the thirteen speed
  tests outside the control. Two builds of that arrangement, differing in
  cold code alone, measured +0.7% and +1.5% on it, the second with one
  session of three faster than main. On the second build the other twelve
  tests measured −0.6% to +0.8% and the sum of the thirteen +0.1%, where main
  against a second build of main measured −0.7% to +0.5%. Ten models of 60
  loss nodes or 60 splitters measured −0.1% to +0.3% on the first. By minimum
  of 30 interleaved runs, three sessions (Apple M5). The residual on test 5
  was accepted and not chased, since the change adds no instruction to a
  step. A session run while Spotlight was indexing took five times as long
  and put the control itself at −0.7% to +1.9%. The same source
  built in another directory measured
  the same, so the build path was not the cause. Before it, an unused `Table`
  field added to `LossNode` at two places in the declaration gave one memory
  layout and two binaries, one of them 1.1% and 0.9% slower on tests 2 and 4.
  Source: `fix/removal-table-ordering`.
