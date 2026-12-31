---
title: "ADR-0038: An empty storage has the area of its first row, and its losses take only the water available"
---

# ADR-0038: An empty storage has the area of its first row, and its losses take only the water available

- **Status**: Proposed
- **Date**: 2026-12-31
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine

## Context and problem statement

A storage's `dimensions` table had to begin with an area of zero. Rain is
counted as `rain × area`, so an empty storage had no surface to catch it.
Farm storages are often empty, and a ring tank or a turkey's nest dam fills
partly from the rain that falls on it.

Modellers worked around the rule with a thin first segment. The `waterhole`
node in `2_pioneer_val` gives its second row 0.001 ML and 2 km2. A table of
that kind at Talgai Weir once sent the solver to a volume of 7e12 ML
(`src/tests/test_storage_floor_blowup.rs`).

The area in the first row is the empty storage area. One above zero brings
a new case. Evaporation and seepage on that area can ask for more water than
the storage has. A 1 km2 tank under 5 mm of evaporation asks for 5 ML on
every dry day. The question was what an empty storage's area is, and what
its losses are when the water runs out.

## Decision drivers

- Manifesto §2.3 — the node's mass balance closes, and a result records the
  water that moved.
- Manifesto §2.2 and [ADR-0009](0009-options-faster-or-clearer.md) — the
  area of the empty storage is a row in the table, not a new keyword.
- Manifesto §2.4 and [ADR-0004](0004-performance-on-the-hot-path.md) — the
  storage solve is on the hot path, and existing models pay nothing.
- Manifesto §2.7 — the need comes from farm storages in real models.
- [ADR-0022](0022-mass-balance-is-what-the-links-carry.md) §3 — a storage's
  own figure is its outflow less its inflow.

## Considered options

1. **Keep the area at zero.** A modeller approximates a flat floor with a
   thin first segment.
2. **Let the first row give the area, and scale rain, evaporation and
   seepage together** when the water runs out.
3. **Let the first row give the area, count rain in full, and limit
   evaporation and seepage** to the water available.

## Decision

Chosen option: **3**. A flat floor is written as it is, rain is counted
where it falls, and no result records water that did not move.

1. **The first row is the empty storage, and its area may be above zero.**
   That area is the empty storage area. It must be finite and not negative,
   because rain and losses are multiplied by it
   ([ADR-0034](0034-let-each-property-accept-or-refuse-nan-and-inf.md) §2).
   The first row still has zero volume and no spill.
2. **Rain is counted in full**, as `rain × area` at the end-of-timestep
   volume. On a storage that ends empty that area is the empty storage
   area. §8 covers rain that is negative.
3. **Evaporation and seepage take only the water available.** That water is
   what the storage held after inflow and pond demand, plus the rain. Where
   they ask for more, the storage ends the timestep empty and they share the
   water in proportion to their rates. `evap_vol` and `seep_vol` record the
   water taken, so the node's own figure is still its outflow less its inflow
   ([ADR-0022](0022-mass-balance-is-what-the-links-carry.md) §3).
4. **At the empty storage, losses come first.** The rain covers evaporation
   and seepage, then pond demand, then the releases in the order `ds_1` to
   `ds_4`. This continues the solved balance, in which the losses are part of
   the equation and a release takes the water they leave. Pond demand still
   takes the water held before anything else.
5. **Pond demand can take the timestep's rain.** It is met from the water
   held and the inflow, as before. Demand still unmet takes
   `min(unmet, net rain × empty storage area)`, where net rain is rain less
   evaporation and seepage. A release could already reach that rain, and a
   pond demand should too.
6. **A forced-level timestep is not limited.** Evaporation and seepage are
   `rate × area` at the forced level, and `adjustment_volume` covers the
   water the storage did not hold. Pond demand takes no rain on such a
   timestep. A storage forced empty has a range of inflows consistent with
   the observation, the case is rare in storage inflow derivation, and
   leaving the forced path alone is the least code (Manifesto §2.8).
7. **This change moves no result for a table that begins with area zero.**
   Modellers compare a run with a pinned baseline, and this change gives
   them no reason to re-pin one. When the change was made, 14,400 random
   steps on two such tables gave results identical in every bit to those of
   the engine at `c0b06e1e`. No standing test compares bit for bit.
8. **On a storage, a negative rate runs the other way.** Negative rain takes
   water, and negative evaporation or seepage adds it, as each already did
   in a storage that holds water. At the empty storage each flux counts by
   its direction. A gain is counted in full, and whatever runs as a loss
   shares the water available by rate. A modeller can then give `rain` a net
   rainfall series, or `evap` a net evaporation series. This differs from
   [ADR-0023](0023-negative-inputs-add-no-water.md), where a negative inflow
   adds no water, because a net climate series is meant to carry both signs.
   This clause covers a storage's `rain`, `evap` and `seep` only. Elsewhere
   a negative rate is not supported unless the property's documentation says
   so, and Kalix does not check for one
   ([ADR-0023](0023-negative-inputs-add-no-water.md), amendment of
   2026-12-04).
9. **Rejected: scaling rain with the losses** (option 2). On a dry flat floor
   with 3 mm of rain and 8 mm of potential evaporation, 3 mm falls and 3 mm
   evaporates. Option 2 records zero for both. The net is the same and the
   gross figures are wrong.

### Consequences

- ✅ An empty storage whose empty storage area is above zero fills from rain
  alone, and a thin first segment is no longer needed.
- ✅ The node balance closes on every timestep that is not forced. The change
  in volume is inflow plus `rain_vol`, less `evap_vol`, `seep_vol`,
  `pond_diversion` and the releases.
- ✅ There is no measurable cost for a table that begins with area zero. The
  step gains two tests. Against main at `c0b06e1e`, the median simulation
  time of speed tests 4, 5, 7, 10, 11 and 13 was −0.5% to +0.5%, where a
  second copy of main was −0.2% to +0.3%. Instructions retired rose by 0.1%
  at most. These are medians of 100 interleaved runs of the engine at
  `a5d588f4` on one machine (Apple M5), at a load average between 2 and 3.
- ❌ A storage whose pond demand is unmet pays for the test of §5. On a copy
  of speed test 7 with a pond demand unmet on every timestep, simulation
  time was +0.5% and +0.9% against main in two sets of runs, where a second
  copy of main was −0.1% and +0.1%.
- ❌ Counting each flux by its direction (§8) costs 0.4% to 0.8% of
  simulation time on a copy of speed test 7 whose 25 storages have an empty
  storage area above zero and end every timestep empty. That is the range of
  the medians of three sets of 100 to 150 interleaved runs against the same
  code without §8.
- ❌ The cost of an empty storage area above zero has no baseline, because
  main refuses such a table.
- ❌ On a forced-level timestep an empty storage whose empty storage area is
  above zero reports
  `evap × area` of evaporation, and `adjustment_volume` creates that water
  (§6). Storage inflow derivation then reports an inflow on each observed
  dry day.
- ❌ Area on the other rows is still not checked. A negative area, or one
  that shrinks as volume rises, is accepted as before.
- ❌ An empty storage area above zero on a valley dam counts rain twice
  where the dry bed's
  runoff is already in the inflow. The modeller chooses the area.

## Pros and cons of the options

### Option 1: Keep the area at zero

- ✅ Nothing changes, and evaporation can never empty a storage.
- ❌ A flat floor cannot be written. The thin-segment workaround hides the
  intent and makes a segment on which the balance is not monotone.

### Option 2: Scale rain, evaporation and seepage together

- ✅ One area carries all three fluxes, and the solvers need no extra
  result.
- ❌ Rain that fell is not recorded, and the `area` result reads below the
  table's first row.

### Option 3: Rain in full, losses limited

- ✅ The gross figures are those of a flat floor that dries during the
  timestep.
- ✅ eWater Source documents the same treatment for a flat-bottomed storage.
- ❌ The step gains two tests on each solved timestep. Their cost is measured
  above.

## Worked example

A tank with a flat floor of 1 km2:

```ini
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0,         0,           1,          0,
             3,         3000,        1,          0,
             3.1,       3100,        1,          1e8
```

| Start of timestep | Rain | Evaporation | Other | `rain_vol` | `evap_vol` | End |
| --- | --- | --- | --- | --- | --- | --- |
| empty | 10 mm | 0 | | 10 ML | 0 | 10 ML |
| 2 ML | 3 mm | 8 mm | | 3 ML | 5 ML | empty |
| empty | 3 mm | 8 mm | | 3 ML | 3 ML | empty |
| empty | 10 mm | 0 | pond demand 100 ML | 10 ML | 0 | empty, with 10 ML diverted |
| empty | 10 mm | 0 | `ds_1` order 25 ML | 10 ML | 0 | empty, with 10 ML released |

## Enforcement

- **Structural** — §1: `initialise` in `src/nodes/storage_node.rs` refuses
  an empty storage area that is negative or not finite.
- **Held by test** — §2 to §6: `src/tests/test_empty_storage_area.rs`, which
  checks the node balance on every step of every test, and
  `src/tests/test_empty_storage_area_fuzz.rs`, which compares 48,000 steps
  with an independent calculation on both solver paths.
- **Held by test** — §8: the `r8_` tests in
  `src/tests/test_empty_storage_area.rs`, with 16,000 random steps of signed
  rates on both solver paths.
- **Held by test** — §7, to a tolerance.
  `r7_fuzz_closure_and_the_oracle_hold_with_an_empty_storage_area_of_zero`
  compares 12,000 steps on a table that begins with area zero with an
  independent calculation, to 1e-9. The simulation regression suite compares
  the mass balance report of each of its 40 models with a baseline, to a
  relative 1e-5.

## Links and references

- Related: [ADR-0004](0004-performance-on-the-hot-path.md),
  [ADR-0009](0009-options-faster-or-clearer.md),
  [ADR-0022](0022-mass-balance-is-what-the-links-carry.md),
  [ADR-0023](0023-negative-inputs-add-no-water.md),
  [ADR-0034](0034-let-each-property-accept-or-refuse-nan-and-inf.md)
- Docs: `website/docs/docs/storage.md`, "Dimensions table"
- External: eWater Source,
  [Storage node — SRG](https://ewater.atlassian.net/wiki/spaces/SD510/pages/54593861/Storage+Node+-+SRG)

## Amendments

*None yet.*
