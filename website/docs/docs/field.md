---
title: "Field"
---

# Field

## Overview

The field node represents an irrigated field. Its paddocks grow crops on a soil that dries by
evapotranspiration and fills with rain and irrigation. It orders water upstream to meet each crop's
deficit. Each crop's root zone follows the FAO-56 daily depletion balance, with the crop's
coefficient and a stress coefficient that reduces evapotranspiration as the soil dries. The soil
below the roots is kept in layers, so water left by one crop remains for the next.

The field follows FAO-56 for the soil and the crop, and pyfao56 for the soil below the roots. It
follows Source's Irrigator Demand Model for the farm, which covers the fallow, planting, the
irrigation target, crop death and losses. [Provenance](#provenance) names the source of each rule
and marks Kalix's own.

The node above a field supplies it, through a [storage](storage.md) outlet or a supply outlet
(`ds_2` to `ds_4`) of a [regulated user](regulated-user.md#supply-outlets) or an
[unregulated user](unregulated-user.md#supply-outlets). Water the field does not take, and water
that runs off the soil, drain down `ds_1`. The share of the runoff the farm catches leaves on `ds_2`
instead.

The field has a **fallow**, the land not planted, and up to four **crop slots**. A crop is declared
once, in a `[crop.*]` section, which holds what is true of the plant wherever it grows. A slot's
properties are the farmer's decisions for that crop: when and how much to plant, how to irrigate,
and when to abandon the crop. Planting takes area from the fallow, and harvest returns it.

```ini
[crop.cotton]
root_depth = 1200                   # mm, fully grown
initial_root_depth = 250            # mm at planting
p = 0.6
kcb = Day, Kcb,                     # basal coefficient by days since planting
      0,   0.15,
      30,  0.15,
      80,  1.10,
      140, 1.10,
      180, 0.40,
season_len = 180                    # harvested this many days after planting

[crop.bare_soil]
root_depth = 600
kcb = 0                             # bare soil: the surface layer evaporates

[node.paddock]
type = field
loc = 30, 40
area = 4.2                          # km2
available_water = 165               # mm of water per m of soil: a Vertosol
rain = data.climate_csv.by_name.rain
evap = data.climate_csv.by_name.et0
efficiency = 0.7                    # net of tailwater returns
interception = 0                    # the surface layer evaporates small rains itself
tew = 28                            # mm the surface layer can evaporate (FAO-56 Table 19)
rew = 8                             # mm of it at the full rate
kc_max = 1.25                       # a hot, dry summer (FAO-56 equation 72)
fallow = bare_soil
crop_1 = cotton
crop_1_plant = if(sim.month == 10 && sim.day == 15, min(this.area, 0.01 * node.ofs.volume[-1, 0] / 8), 0)
crop_1_order = this.crop_1_area * clamp(this.crop_1_depletion[-1, 0] - 40, 0, 120) / this.efficiency - this.crop_1_orders_en_route[-1, 0]
ds_1 = drain
```

## Crops: `[crop.*]`

A crop is a section in the `crop.*` namespace, referenced by name from any number of fields. It
declares numbers and one table, and nothing is evaluated. The name is letters, digits and
underscores in any case, starting with a letter.

| Property | Description |
| --- | --- |
| root\_depth (compulsory) | Depth of the crop's roots when fully grown [mm]. Its bucket holds `available_water × root_depth / 1000` mm of water between full and empty. Example: `root_depth = 900` |
| initial\_root\_depth (optional) | Depth of the roots at planting [mm]. The roots grow to `root_depth` in step with the crop's `kcb` as it rises from its first value to its peak, as FAO-56 and pyfao56 grow them. The soil they grow into joins the bucket with the water it holds. It needs a `kcb` table that rises. If omitted, the roots are at `root_depth` from the day of planting, as in Source Irrigator. Example: `initial_root_depth = 200` |
| p (optional) | The depletion fraction, the share of the bucket the crop can use before stress begins, for a crop using about 5 mm/day (FAO-56 Table 22). The node adjusts it each day for the crop's evapotranspiration, as the table's footnote directs. Step 2 of [How the node works](#how-the-node-works) gives the rule. Default is 0.5. Example: `p = 0.65` |
| kcb (compulsory) | The basal crop coefficient (FAO-56 Table 17), the crop's transpiration alone. It is a number, or a table of (days since planting, kcb) with the FAO-56 curve as its rows. The table is interpolated between rows and held flat beyond the first and last. A text header row is allowed. The soil surface evaporates separately, from the field's evaporation layer (`tew`, `rew`). The node works out its coefficient `ke` each day from how wet the surface is and how much ground the canopy leaves bare. See [The basal coefficient](#the-basal-coefficient). A single coefficient `kc` is rejected. See [Conversion from a single coefficient](#conversion-from-a-single-coefficient). Example: `kcb = 0, 0.15, 80, 1.10, 140, 1.10, 180, 0.40` |
| season\_len (optional) | Days from planting to harvest. If omitted, the crop is a perennial and is never harvested. Example: `season_len = 180` |

Every field has a fallow. It is a crop with no plants, declared like any other and named by the
field's `fallow`. It is never irrigated or planted, receives area at harvest and abandonment, and
gives it up at planting. A field with no crop slots is always all fallow. Bare ground is `kcb = 0`,
FAO-56's bare soil. It evaporates from the field's evaporation layer at `kc_max × evap`
while less than `rew` has gone, then at a falling rate to nothing at `tew`, as Chapter 7 describes.
The fallow's `root_depth` is only the depth of soil its bucket covers, for example 600 mm, which
sets how much water it holds for the next crop. A fallow with a cover crop or stubble has a small
`kcb` instead. [Conversion from a single coefficient](#conversion-from-a-single-coefficient) shows
how to convert Source Irrigator's fallow factor.

## Conversion from a single coefficient

Every published crop table a modeller is likely to have gives a single coefficient Kc. FAO-56 Table
12, WATERpak, the NSW river-system model reports, IQQM and Source Irrigator all use Kc. The field
takes the basal coefficient `kcb`, the plant's transpiration alone, and computes the soil
surface's evaporation itself. FAO-56 derived both tables from the same field data and states the
relationship between them (Chapter 7), so a Kc table converts in three edits:

| Stage | Rule | Why |
| --- | --- | --- |
| Initial | `kcb` = 0.15, whatever Kc ini was | Kc ini is almost all soil evaporation. FAO-56 Figure 29 makes it a function of how often the surface is wetted, not of the crop. The evaporation layer now computes it from the actual rain and irrigation. |
| Mid-season | `kcb` = Kc mid − 0.05 | Under a full canopy the surface is shaded and the plant does nearly all the work. For a sparse canopy subtract 0.10. |
| End | `kcb` = Kc end − 0.05 to − 0.10 | The canopy thins and the surface shows again. The larger gap is for crops that dry down in the field. |
| Stage lengths | unchanged | The Table 11 days still apply. |

The NSW Border Rivers and Namoi models use cotton factors of 0.35, 1.20 and 0.60. The rule turns
them into 0.15, 1.15 and 0.50, which is the cotton row of FAO-56 Table 17. Do not write a Kc table
as `kcb`. Kc ini already contains the bare-soil evaporation that `ke` would then add again, and the
initial stage would run too wet.

The fallow converts by rule too. Source Irrigator's fallow factor of 0.4 to 0.6 on a 300 to 600 mm
bucket becomes `kcb = 0` with the field's `tew` and `rew`, which is FAO-56's bare soil. Bare soil
evaporates at `kc_max × evap` while the surface is wet and at a falling rate as it dries. The bucket
depth then only sets how much water the fallow holds for the next crop. The evaporation layer
evaporates small rains itself, so no interception deduction is needed. Leave `interception` at its
default of 0.

The seasonal totals agree. Kc was averaged over a typical wetting frequency. The dual coefficient
gives the same season when the surface is wetted that often. Day by day it differs with the state of
the surface, giving more evapotranspiration after rain or irrigation and less in a dry spell. A
model calibrated to diversions can still be calibrated through `crop_N_kc_multiplier`, which scales
`kcb` as the NSW models scale Kc.

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. Example: `[node.paddock]` |
| type (compulsory) | The node type, which is `field` for this node. Example: `type = field` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 30, 40` |
| area (compulsory) | The area of the field [km²]. 1 mm over 1 km² is 1 ML, and 4.2 km² is 420 ha. Expressions read it as `this.area`. Example: `area = 4.2` |
| available\_water (compulsory) | The water the soil holds between full (field capacity) and empty (wilting point), per metre of soil [mm/m] (FAO-56 Table 19: sand 60 to 100, loam 130 to 180, clay 120 to 200). A crop's bucket holds this times its root depth. Example: `available_water = 150` |
| fallow (compulsory) | The crop that covers the land not planted, as the name of a `[crop.*]` section. Example: `fallow = bare_soil` |
| rain (optional) | Rainfall on the field [mm]. If omitted, no rain falls. Example: `rain = data.climate_csv.by_name.rain` |
| evap (optional) | Reference evapotranspiration [mm], FAO-56 short-crop ET₀, the reference from which the `kcb` tables were derived. In Australia, SILO's "FAO56 short crop evapotranspiration" product (`et_short_crop`) is this quantity at any station or grid point. Morton's potential, pan and synthetic evaporation are not ET₀. Inland they run a third to a half higher, and a crop run on one of them is overwatered by as much. If omitted, nothing evaporates. Example: `evap = data.climate_csv.by_name.et0` |
| efficiency (optional) | The share of the water supplied that reaches the soil. The rest is `escape` (spray evaporation, wind drift, delivery loss, tailwater the field does not keep) and leaves the model here. It never includes percolation, which the soil's layers model. Expressions read it as `this.efficiency`. Default is 1. Example: `efficiency = 0.8` |
| interception (optional) | The fraction of the day's `evap` that rain must exceed to reach the soil. Rain up to that amount wets the canopy and evaporates (`intercepted`). Default is 0, because the evaporation layer evaporates small rains itself, as in FAO-56. Source Irrigator deducts 0.2 × ET₀ (its equation 7). Write `interception = 0.2` to do the same. Example: `interception = 0.2` |
| return\_fraction (optional) | The share of the field's runoff (`excess`) that the farm's drains catch. It leaves on `ds_2` as `return_flow`, where `ds_2` has a link. The rest goes down `ds_1` with the bypass. Default is 0. See [Returning runoff to the farm storage](#returning-runoff-to-the-farm-storage). Example: `return_fraction = 0.8` |
| initial\_depletion (optional) | How far below full the soil starts [mm], over the whole profile to the deepest roots and in every layer alike. Default is 0, a full profile. Example: `initial_depletion = 20` |
| curve\_number (optional) | The USDA-NRCS curve number for storm runoff off the paddock surface, the tabled value for average antecedent conditions (CN2) by cover and hydrologic soil group. Each day the node chooses the curve between the dry and wet ones by how far each partition's evaporation layer has dried (ASCE Manual 70), so a crop irrigated yesterday sheds more than the dry fallow beside it. If omitted, rain runs off only when the profile is full. It applies to rain, never irrigation, and to daily steps only. See [Storm runoff](#storm-runoff). Example: `curve_number = 85` |
| tew (compulsory) | Total evaporable water of the evaporation layer [mm]. FAO-56 Table 19 gives about 22 to 29 for a clay, 16 to 22 for a loam and 6 to 12 for a sand, for a 100 mm layer. A self-mulching Vertosol can hold more. Example: `tew = 28` |
| rew (compulsory) | Readily evaporable water of the evaporation layer [mm], Table 19. The surface evaporates at the full rate until this much has gone, then at a falling rate to nothing at `tew`. It is about 8 to 12 for a clay or loam. Example: `rew = 8` |
| kc\_max (optional) | The most a wet surface and a full canopy evaporate together, as a share of `evap`, the ceiling on `kcb + ke` (FAO-56 equation 72). It is never less than `kcb + 0.05`, as the equation requires. Default is 1.2. Use 1.25 to 1.3 in a hot, dry, windy climate. Example: `kc_max = 1.25` |
| wetted\_fraction (optional) | The share of the ground that irrigation wets (FAO-56 Table 20), 1 for rain, flood, furrow and sprinkler and 0.3 to 0.4 for drip. It caps `ke` at the ground that is both bare and wet, and concentrates irrigation onto that share of the evaporation layer. Default is 1. Example: `wetted_fraction = 0.4` |
| crop\_N (optional) | The crop in slot N, for N from 1 to 4, as the name of a `[crop.*]` section. Slots are numbered without gaps. Example: `crop_1 = cotton` |
| crop\_N\_plant (compulsory with crop\_N) | The area of the crop to plant today [km²], an expression read in the order phase on every day the slot is empty (see step 1 of [How the node works](#how-the-node-works)). A value above zero plants the crop on that much land, capped at the fallow's area that day and taken from the fallow with its water. Zero plants nothing. The expression is not read while a crop is in the slot. Where two slots plant on the same day, the lower N goes first. A rule that gives an area every day plants again on the day of a harvest or an abandonment, into the land just returned to the fallow. A negative or non-numeric value stops the run. Example: `crop_1_plant = if(sim.month == 10 && sim.day == 15, min(this.area, 0.01 * node.ofs.volume[-1, 0] / 8), 0)` |
| crop\_N\_order (optional) | The irrigation rule for this crop, the order it places upstream each step [ML]. It is an expression, read only while the crop is in the ground. See [The irrigation rule](#the-irrigation-rule). If omitted, the crop is rain-fed. |
| crop\_N\_viable\_area (optional) | An expression, read in the order phase on every day the crop is in the ground. The area becomes `min(area, value)` [km²], and what leaves goes back to the fallow with its water. Zero is death. If omitted, a crop whose stress coefficient is 0.05 or below at the start of the day dies, and its area returns to the fallow. Any written expression replaces this built-in rule. A negative or non-numeric value stops the run. |
| crop\_N\_kc\_multiplier (optional) | An expression, read when planting runs on every day the crop is in the ground. It scales the crop's `kcb` in the evapotranspiration step only: `et = (ks × kcb × kc_multiplier + ke) × evap`. The surface's `ke` fills in what a thinner canopy leaves, so on a wet surface the day's coefficient still reaches `kc_max`. Interception reads `evap` as it is. Use it for a skip-row planting, a climate adjustment to the tabled curve, or a stress the field does not model. It scales water use, not area. A single-skip cotton crop uses well over two thirds of a solid one, because the canopy spreads into the skip and the skip's soil still evaporates. Take the number from the published curves for the configuration. Default is 1. Zero is allowed. A negative or non-numeric value stops the run. Example: `crop_1_kc_multiplier = if(this.crop_1_days < 60, 0.8, 0.9)` |
| ds\_1 (optional) | Name of the downstream node on the river. `bypass` and the river's share of the runoff drain down this link. Example: `ds_1 = river` |
| ds\_2 (optional) | Name of the node to which the caught runoff (`return_flow`) drains: a blackhole when it is pumped back to the farm storage through an inflow node, a tailwater dam, or a drain. Without a link the field has no `ds_2`, and the caught runoff leaves the model at the field. Example: `ds_2 = drain` |

## Results

| Result | Description |
| --- | --- |
| crop\_N\_area | The area under slot N's crop today [km²], 0 when nothing is in the ground. It is written when planting runs, before any order rule, so `this.crop_N_area` with no offset is today's area. |
| crop\_N\_days | Days since planting, 0 on the day of planting. It is not a number when nothing is in the ground. It is written when planting runs, like `crop_N_area`. |
| crop\_N\_root\_depth | Depth the crop's roots reach today [mm], from `initial_root_depth` at planting to `root_depth`. It is `root_depth` throughout for a crop with no initial depth. It is not a number when nothing is in the ground. It is written when planting runs. |
| crop\_N\_p | The depletion fraction used today, the crop's `p` adjusted for the day's evapotranspiration. It is not a number when nothing is in the ground. It is written when planting runs. |
| crop\_N\_ke | The soil evaporation coefficient today, from the wetness of the evaporation layer and the ground the canopy leaves bare. It is not a number when nothing is in the ground. It is written when planting runs. |
| crop\_N\_depletion | How far the crop's root zone is below full at the end of the step [mm]. Zero is full and the bucket's capacity is empty. It is a state, reported at the end of the step like a storage's `volume`. The irrigation rule reads the previous step's value, `this.crop_N_depletion[-1, 0]`, the soil at the start of today. It is not a number when nothing is in the ground. |
| crop\_N\_ks | The crop's stress coefficient this step, 0 to 1, from the depletion at the start of the day. It is written once computed, before the viable-area rule reads it, so `this.crop_N_ks` with no offset is today's value. On the morning a crop is abandoned it is the stress that was read. It is not a number when nothing stands at the start of the day. |
| crop\_N\_order | The order slot N placed this step [ML] |
| crop\_N\_order\_due | The order placed earlier for slot N that is due to arrive this step [ML] |
| crop\_N\_orders\_en\_route | Water on its way to slot N at the end of the step [ML], ordered and not yet arrived, today's order included. It is zero without travel time from the supply. It is a state, like `crop_N_depletion`, and the irrigation rule reads `this.crop_N_orders_en_route[-1, 0]`. |
| crop\_N\_plant | What the planting rule gave today [km²], before the cap at the fallow's area. It is not a number on a day the rule was not read, which is every day a crop stands in the slot. |
| crop\_N\_viable\_area | What the viable-area rule gave today [km²] or, with no rule written, the area the built-in rule allows, the crop's own area or 0 the morning it dies. It is not a number on a day the rule was not read, when nothing stands in the slot or on a harvest day. |
| crop\_N\_kc\_multiplier | What the multiplier gave today, 1 when none is written. It is not a number when nothing stands in the slot. |
| crop\_N\_kc | The crop coefficient used today: `kcb × kc_multiplier + ke`. It is the curve at the crop's days since planting times the multiplier, plus the surface's evaporation. It is not a number when nothing stands in the slot. |
| fallow\_depletion | How far the fallow's root zone is below full at the end of the step [mm] |
| soil\_moisture | The water the whole profile holds at the end of the step [mm], to the deepest roots on the field and over the whole field. It counts every partition's bucket and every layer below it, by area, and gives how much water is present where the depletions give how much is missing. The profile's capacity is `available_water × deepest root depth / 1000`. |
| volume | The water held in the node [ML], as `volume` is on a storage or routing node, the same water as `soil_moisture` over the field: `soil_moisture × area`. It is the one state whose change is the field's water balance. See [Mass balance](#mass-balance). |
| usflow | Upstream flow [ML], the water that arrives at the field |
| et | Evapotranspiration over the whole field [mm]: the partitions' `(ks × kcb + ke) × evap`, each no more than the water its bucket holds, weighted by area |
| et\_vol | Evapotranspiration [ML]: `et × area` |
| rain | The value of the `rain` expression [mm] |
| rain\_vol | Rain on the field [ML]: `rain × area` |
| intercepted | Rain that did not reach the soil [mm]: `min(rain − storm runoff, interception × evap)` on each partition, averaged over the field by area |
| evap | The value of the `evap` expression [mm] |
| excess | All the rain the paddocks shed [ML], the storm runoff off the surface where a `curve_number` is set plus the overflow of a profile full to the deepest roots. It is split between `ds_1` and `ds_2` by `return_fraction`. |
| supply | The water the field takes from what arrives [ML] |
| escape | The share of `supply` that does not reach the soil [ML], which leaves the model here |
| bypass | The water that arrives and is not taken [ML]. It passes down `ds_1` whole, because the irrigator would have refused it at the pump. |
| return\_flow | The runoff the farm catches [ML]: `return_fraction × excess`. It goes down `ds_2` where `ds_2` has a link |
| dsflow | Downstream flow [ML], the total down the outlets: `bypass + excess` where `ds_2` has a link, and that less `return_flow` where it has none |
| ds\_1 | Flow on link ds\_1 [ML]: `bypass + excess − return_flow` |
| ds\_2 | Flow on link ds\_2 [ML]: `return_flow`. It is recorded only where `ds_2` has a link |
| area | The declared `area` (a static property) |
| efficiency | The declared `efficiency` (a static property) |

## The crop model in outline

Think of the soil under a crop as a bucket. Each day rain and irrigation put water in, the crop
takes water out, and the field tracks how far below full the bucket is. The rest of the model sets
when to top it up. Depths are in mm over the cropped area. P is rain and E₀ is FAO-56 reference
evapotranspiration, ET₀.

1. **Effective rain.** Small rains wet the surface and evaporate from it within a day or two. FAO-56
   accounts for them through the soil surface's evaporation (step 4), and the field does the same.
   Source Irrigator instead deducts 0.2·E₀ from every rain day. `interception` is that deduction, 0
   unless written. P_e is the effective rain, and P − P_e is `intercepted`.
2. **The bucket.** The root zone is a column of soil of depth Z_r. Between full (field capacity) and
   empty (wilting point) it holds a depth of water TAW = θ_cap · Z_r. θ_cap is the soil's
   water-holding capacity as a fraction, typically 0.1–0.3. In Kalix θ_cap is the field's
   `available_water` / 1000 (150 mm/m is 0.15) and Z_r is the crop's `root_depth`. With an
   `initial_root_depth`, Z_r starts there and grows to `root_depth` as the crop develops, so a
   seedling's bucket is small and a mature crop's is deep.
3. **Depletion.** The state D is how far the bucket is below full, in mm. D = 0 is full and D = TAW
   is empty. D is the crop's `crop_N_depletion`.
4. **Crop demand.** A well-watered crop uses E_c = K_c · E₀. FAO-56's dual coefficient splits K_c in
   two. K_cb is the plant's transpiration, which depends on the crop and its stage of growth
   (`kcb`). K_e is the soil surface's evaporation, which is high for a day or two after every
   wetting of bare ground and nothing under a closed canopy. A planting that is not a full stand,
   such as single-skip cotton, transpires less. The slot's `kc_multiplier` scales K_cb, and the
   surface evaporates what the thinner canopy leaves.
5. **Stress.** A crop drinks freely until it has used a fraction `p` of the capacity, then less and
   less:
   K_s = 1 if D ≤ p·TAW, otherwise (TAW − D) / ((1 − p)·TAW), and E = K_s · E_c.
   K_s, the crop's `crop_N_ks`, is computed from D at the start of the day. A crop whose K_s opens
   the day at 0.05 or below is dead. Its area goes back to the fallow and it orders no more water.
   That is the built-in rule, which `crop_N_viable_area` replaces.
6. **The daily balance.** With irrigation I reaching the soil:
   D_today = D_yesterday − P_e − I + E + drainage.
   Part of the water applied never reaches the soil, through spray evaporation, wind drift and
   delivery loss. In Kalix that share is 1 − `efficiency`, and it leaves as `escape`. Water that
   would fill the bucket past full drains into the soil below the roots, layer by layer. Once that
   is full it runs off as `excess`.
7. **Ordering.** The farmer keeps the bucket near a target depletion T. Each day the model works
   out the order that will bring the bucket back to the target when the water arrives. It counts
   water already on its way (`orders_en_route`) and grosses up for the losses in step 6:
   order = max(0, D − T) / efficiency × area.
   A refill trigger holds the order back until D reaches a threshold, then fills to T. In Kalix
   the rule is the crop's `crop_N_order` expression. See
   [The irrigation rule](#the-irrigation-rule).
8. **Planting and area.** On the plant date the area is set from a number, a series or the water
   available (`crop_N_plant`). The new crop's bucket starts as wet as the ground it is planted into,
   to its own root depth. The area can later be reduced but never increased, and the surplus goes
   back to the fallow (`crop_N_viable_area`). At harvest (`season_len`) all of it goes back. The
   fallow is itself a crop with no irrigation and a small K_c.
9. **Yield.** FAO-33 gives relative yield = 1 − K_y(1 − ΣE / ΣE_c), where the sums run from planting
   to today. A dead crop yields 0. The field does not compute yield. A later version may.

The whole model is two inputs (P and E₀), one state per crop (D), three soil numbers (Z_r, θ_cap and
p), a K_c curve, a loss fraction and a target.

## How the node works

This section gives the steps above as the node runs them each day.

The field's partitions are the fallow and each crop slot with a crop in the ground. Each partition
works in mm over its own area, where 1 mm × 1 km² = 1 ML. The soil is kept in layers whose
boundaries are the field's distinct full root depths, fallow included. A layer holds
`available_water` times its thickness. Each partition has one bucket for its root zone, which the
plants and the irrigator work, and one depletion for each layer below its roots, which only
drainage, root growth and planting change. A growing root zone ends inside a layer. The part of that
layer below the root front keeps its own depletion until the roots reach through it. Nothing draws
from below the field's deepest roots, so water that passes them leaves the soil.

<figure markdown class="kx-figure--plain">
![The soil as one set of layers for the whole field: a fallow, cotton and lucerne side by side against one depth scale, each with a root bucket to its roots and a depletion per layer below, the evaporation layer at the top of each bucket](../assets/docs-nodes-field/layers.svg)
<figcaption markdown>The whole field has one set of layers. The 600 to 900 mm layer keeps the deficit that cotton
leaves there, below the fallow's roots, until the next deep-rooted crop reaches it.</figcaption>
</figure>

With a single bucket per crop, the water below one crop's roots would have to be invented when a
deeper crop followed, or lost when a shallower one did. Source Irrigator assumes the subsoil is at
field capacity, so its balance cannot close across a planting. The layers conserve water by
construction. The soil module's tests check every move.

The node runs these steps in order.

1. **Planting, harvest and abandonment.** These run first, so that the day's orders and fluxes use
   the day's areas. The node reads their rules, `crop_N_plant` and `crop_N_viable_area`, in the
   order phase, like `crop_N_order`, before any node's flow phase has run, so they read flow results
   at the previous step (`[-1, 0]`). They read bare the ras-phase values, and the order-phase values
   of the var blocks below the field in the file and of the nodes below it that the order phase
   visits (see [Phase](vars.md#phase)). A regulated zone ends at a field. A node whose only path
   from a storage runs through the field is not visited in the order phase, so a crop rule cannot
   read its order bare. A field outside every regulated zone has no order phase and reads the rules
   at the start of its flow phase instead.

   A crop whose days since planting reach its `season_len` is harvested, and its land goes back to
   the fallow. A crop's area then becomes `min(area, crop_N_viable_area)`. Under the built-in rule
   it becomes 0 when the crop's stress coefficient at the start of the day is 0.05 or below. What
   leaves goes to the fallow. A slot with no crop whose `crop_N_plant` is above zero then takes that
   much land from the fallow, at most what the fallow has.

   Every move carries land with its water, layer by layer, in proportion to area. The giver's
   wetness does not change, and the receiver's wetness is the area-weighted mix. A root zone shrinks
   when, for example, a deep crop's land goes to a shallower fallow. The bucket's water is then
   spread to one wetness over the layers it covered, each taking its share by capacity, and the
   deeper layers keep theirs. Where a root zone grows, the new bucket pools the layers it reaches
   with whatever each held. Nothing is created or lost in a move.

   A crop with an `initial_root_depth` then grows its roots to today's depth. The soil it grows into
   joins its bucket with the water it holds, so the day's capacity and stress use today's root
   depth. A new crop's roots start at their planting depth.

2. **Stress.** Each partition's stress coefficient comes from the depletion `D` of its bucket at the
   start of the day:

   ```
   ks = clamp((TAW − D) / ((1 − p) × TAW), 0, 1)
   ```

   `TAW` is the bucket's capacity. `p` is the crop's depletion fraction for the day. The crop
   transpires freely while it has used less than `p` of its bucket, and less and less as the soil
   dries beyond that (FAO-56 equation 84).

   FAO-56 Table 22 gives `p` for a crop using 5 mm a day and adjusts it for the day's unstressed
   evapotranspiration:

   ```
   ETc = (kcb × kc_multiplier + ke) × evap
   p   = clamp(p_table + 0.04 × (5 − ETc), min(p_table, 0.1), max(p_table, 0.8))
   ```

   `p_table` is the crop's `p` as written. The day's `p` rises by 0.04 for every mm `ETc` is below 5
   and falls by 0.04 for every mm above, within 0.1 to 0.8. A `p` written above 0.8 is that crop's
   ceiling, and the adjustment can only lower it. A `p` written below 0.1 is its floor.

   For a crop this step runs when planting runs, together with its coefficient, so `crop_N_ks`,
   `crop_N_kc` and `crop_N_p` are available to the day's rules.

3. **Evapotranspiration.** Each partition's evapotranspiration is:

   ```
   et = (ks × kcb × kc_multiplier + ke) × evap
   ```

   It is capped at the water its bucket holds. `kcb` is the crop's curve at its days since planting.
   `kc_multiplier` is the slot's `crop_N_kc_multiplier`, 1 unless written. `ke` is the soil
   surface's coefficient. See [The basal coefficient](#the-basal-coefficient). The stress
   applies to the transpiration only. The fallow's `kcb` is its number, 0 for bare ground.

4. **Rain.** With a `curve_number`, each partition first sheds storm runoff by how dry its own
   surface is. See [Storm runoff](#storm-runoff). The rest falls on the soil, less
   `intercepted = min(rain, interception × evap)`, which is zero unless `interception` is written.
   Rain that would take a bucket below zero drains into the layers below it, filling each in turn.
   Water that passes the last layer leaves with the runoff as `excess`.

5. **Irrigation.** Each crop in the ground takes up to its own `order_due` from what arrives. It
   takes no more than its bucket has room for after the rain, which is `room / efficiency` allowing
   for the share that escapes. When there is not enough for every order, lower slots are served
   first.

   Water arriving beyond the orders is a forced watering the modeller intended. The node pours it
   over the crops in the ground to level their depletion, driest first, each again capped by its
   room. The fallow is never irrigated. Water that no crop can take is `bypass`.

   Of what is taken, `escape = supply × (1 − efficiency)` and the rest infiltrates. Irrigation
   therefore never overfills a root zone, whatever was ordered.

<figure markdown class="kx-figure--plain">
![One partition's day as a soil column: a plant rooted to root_depth in its bucket, the evaporation layer at the surface, the layers below; rain splitting at the surface into storm runoff and infiltration; transpiration from the roots and evaporation from the surface; irrigation in and escape out; overflow down the column and out past the deepest roots into the excess channel that the storm runoff also feeds](../assets/docs-nodes-field/water-balance.svg)
<figcaption markdown>This is one partition's day. Rain splits at the surface, where the curve number acts. The plant
transpires from the bucket and the evaporation layer evaporates. Both runoff routes end in
`excess`.</figcaption>
</figure>

Rain is applied before irrigation, so a day's rain reduces what a crop takes and does not run
off a bucket that irrigation has just filled. Effective rainfall is `rain − intercepted`.

The balance closes every step to machine precision. Every term is a result:

```
volume[t] − volume[t−1] = rain_vol − intercepted × area + supply − escape − et_vol − excess
```

Here `usflow = supply + bypass`, `ds_1 = bypass + excess − return_flow` and, where `ds_2` has a
link, `ds_2 = return_flow`. `volume` is the water the whole profile holds over the whole field, in
every partition's bucket and every layer. The identity therefore holds through planting, harvest and
abandonment, which move land and its water between partitions and nothing into or out of the field.
Water leaves the field only on its links, as evapotranspiration, intercepted rain or escape. Where
`ds_2` has no link, `return_flow` leaves the model here too.

#### The basal coefficient

Every crop follows FAO-56's dual crop coefficient (Chapter 7). The crop's `kcb` curve is the plant's
transpiration alone. The soil surface evaporates separately, by a coefficient `ke` that the node
works out each day. The day's crop coefficient is `kcb + ke`:

```
et = (ks × kcb × kc_multiplier + ke) × evap
```

The stress applies to the transpiration only, since a wet surface dries whether or not the plant
transpires. `ke` comes from the field's evaporation layer, the top 100 to 150 mm of soil.
The layer holds `tew` mm of evaporable water (FAO-56 Table 19) and has its own depletion `De`. Four
quantities set `ke`.

- `kr` is the drying rate of the surface. While less than `rew` has evaporated since the surface was
  last wet, the surface evaporates at the full rate and `kr = 1`. Beyond that the rate falls in a
  straight line to nothing at `tew`:

  ```
  kr = (tew − De) / (tew − rew)
  ```

- `kc_max − kcb` is the energy the canopy leaves to the surface. A full canopy with `kcb` near
  `kc_max` leaves the surface almost no energy. Bare ground leaves it all. `kc_max` is never taken
  below `kcb + 0.05` (FAO-56 equation 72), so a wet surface always has a little energy.

- `few` is the share of the ground that is both bare and wet, and so can evaporate:

  ```
  few   = min(1 − cover, wetted_fraction)
  cover = (kcb − 0.15) / (kc_max − 0.15)
  ```

  The cover fraction is FAO-56 equation 76 with its height exponent taken as 1. Under flood or
  furrow irrigation `few` seldom binds. Under drip it keeps dry ground from evaporating.

- `ke` is the smaller of the two limits:

  ```
  ke = min(kr × (kc_max − kcb), few × kc_max)
  ```

The layer's depletion `De` is kept day by day. The day's evaporation `ke × evap` deepens it over the
share `few` of the ground. Rain that reaches the soil refills it, and irrigation refills the share
`wetted_fraction` of it. `De` runs from 0 to `tew`. It is bookkeeping within the root bucket, which
still holds all the water, so the balance identity above is unchanged.

Planting, harvest and abandonment carry `De` with the land, mixed by area like the layers. A fallow
with `kcb = 0` is FAO-56's bare soil. Small rains evaporate through `ke` from the surface in a day
or two, so the field deducts no interception unless `interception` is written. The results are `crop_N_ke`, and `crop_N_kc` as `kcb × kc_multiplier + ke`.

## Storm runoff

Without a curve number a paddock sheds rain only by saturation excess, when the whole profile is
full to the deepest roots. The FAO-56 bucket works this way, and NSW's river system models estimate
runoff from cropped areas this way. The curve number adds the other mechanism, rain the surface
cannot take in a storm. It uses the USDA-NRCS method that the irrigation industry's own assessments
use, in the form ASCE Manual 70 gives for a daily FAO-56 water balance. pyfao56 runs the same form.
The day's curve is set by how dry the evaporation layer is, the depletion `De` of
[The basal coefficient](#the-basal-coefficient). With `curve_number` set to the tabled CN2 for the
cover and hydrologic soil group, each partition computes each day:

```
CN = CN3                                    while De ≤ 0.5 rew: the surface wet
CN = CN1                                    once De ≥ 0.7 rew + 0.3 tew: the surface dry
CN = CN3 + (CN1 − CN3) × (De − 0.5 rew) / (0.2 rew + 0.3 tew)   between
S       = 254 × (100 / CN − 1)              mm of retention
runoff  = (rain − 0.2 S)² / (rain + 0.8 S)    when rain > 0.2 S, else 0
```

CN1 and CN3 are the dry and wet curves derived from CN2, `CN2 / (2.281 − 0.01281 CN2)` and
`CN2 / (0.427 + 0.00573 CN2)` (ASCE Manual 70 equations 14-14 and 14-15). The antecedent rule is
equations 14-18 to 14-20 of the Manual. `S` is the handbook's `1000 / CN − 10` inches converted to
millimetres, and the Manual rounds the 254 to 250. The tabled initial abstraction of 0.2 S is kept
because the tables are defined on that value. Runoff is taken from the gross rain, and any
interception from what is left: `intercepted = min(rain − runoff, interception × evap)` on each
partition. Irrigation never runs through it, as application losses are `efficiency`. The method is
defined on daily rain totals, and a model with another step rejects it at load.

A field's runoff is not a catchment's. If the field's area also lies inside a rainfall-runoff node's
catchment, both generate runoff from the same rain.

#### The irrigation rule

The field computes the physics. The farmer decides when to irrigate and how much. That decision is
written per crop in the `crop_N_order` expression, in ML. The field provides the results the
decision needs:

- `this.crop_N_depletion[-1, 0]` is the crop's soil depletion at the start of today [mm].
- `this.crop_N_orders_en_route[-1, 0]` is the water ordered for the crop before today that had not
  arrived before today [ML]. It includes what arrives today.
- `this.crop_N_area` is today's area [km²]. Planting settles it before any order rule runs, so it
  needs no offset.
- `this.area` and `this.efficiency` are the declared values.

The depletion and the orders en route are states, reported at the end of each step as a storage's
`volume` is, so the rule reads the previous step's value. The `0` is what it reads on the first
step, before any value exists. The area is written when planting runs, so a crop orders on the
morning it is planted. The rule is read only while the crop is in the ground, so a slot with
nothing planted orders nothing.

The rule in the IDE template tops the soil up to a target depletion of 40 mm, at most 120 mm in a
day. The order is grossed up for escape, less the water already on its way:

```ini
crop_1_order = this.crop_1_area * clamp(this.crop_1_depletion[-1, 0] - 40, 0, 120) / this.efficiency - this.crop_1_orders_en_route[-1, 0]
```

`order` means what it means everywhere in Kalix, the order placed on the network. The field places
the sum of its crops' orders. It places each order as written, so the allowance for escape is in the
line. Other rules are one line each. A refill trigger irrigates to a target once the depletion
passes a threshold:

```ini
crop_1_order = if(this.crop_1_depletion[-1, 0] >= 60, this.crop_1_area * (this.crop_1_depletion[-1, 0] - 20) / this.efficiency, 0)
```

This rule stops irrigation once the soil is too dry to save the crop:

```ini
crop_1_order = if(this.crop_1_depletion[-1, 0] >= 100, 0, this.crop_1_area * clamp(this.crop_1_depletion[-1, 0] - 40, 0, 120) / this.efficiency - this.crop_1_orders_en_route[-1, 0])
```

`this.crop_N_orders_en_route[-1, 0]` matters where there is travel time between the supply and the
field. Without it, a rule that orders the deficit places the same order every day until the first
delivery arrives.

#### Planting, harvest and abandonment

`crop_N_plant` is read every day the slot is empty, and gives the area to plant today. It is zero on
most days, and on the planting day the area the farmer chooses. A date is the common trigger, and
the water in hand sets the area:

```ini
crop_1 = cotton
crop_1_plant = if(sim.month == 10 && sim.day == 15, min(this.area, 0.01 * (node.ofs.volume[-1, 0] + acc.farm.closing_balance[-1, 0]) / 8), 0)
```

The `0.01` turns hectares into km². This line plants a hectare for every 8 ML in the storage and the
account.

<figure markdown class="kx-figure--plain">
![A 4 km² field over six days: all fallow; 1 km² planted from the fallow at the fallow's wetness; the crop drying while the fallow does not; the land returned at harvest and the depletions mixed by area](../assets/docs-nodes-field/land-moves.svg)
<figcaption markdown>Land moves with its water. The fallow gives up area at planting and takes it back at harvest or
abandonment. Every move mixes depletions by area, layer by layer, so no water is created or
lost.</figcaption>
</figure>

A perennial is planted once and stays, as with `crop_1_plant = if(sim.year == 1990 && sim.month
== 3 && sim.day == 1, this.area, 0)` and no `season_len` on the crop. A rule on a recurring
date would replant it after a death. Several slots may hold a crop at once, such as a winter
crop in one and a summer crop in another, or the same crop in two slots planted a month apart.

Harvest comes `season_len` days after planting, and the whole area goes back to the fallow with its
water. Abandonment is set by `crop_N_viable_area`. Each day the crop keeps at most that area, so its
area can only fall. Any value at or above the area keeps the crop whole, so a rule that only ever
kills can return a large number on the days it does not. Written against the crop's own state, it is
a rule for abandoning a failing crop, and 0 is death:

```ini
crop_1_viable_area = if(this.crop_1_ks < 0.2, 0, 9e9)
```

A rule that cuts a crop back by a share reads the crop's area. A viable-area rule is read before the
day's areas are settled, so there the area carries the offset, `this.crop_N_area[-1, 0]`. An order
rule runs after planting, so there it does not. The stress coefficient differs. Today's opening `ks`
is written as soon as it is computed, just before the viable-area rule reads it. `this.crop_N_ks`
with no offset is therefore today's value, the same number the built-in rule uses, and
`this.crop_N_ks[-1, 0]` would be a day late.

With no rule written, a crop whose stress coefficient is 0.05 or below at the start of the day dies.
Stress reduces evapotranspiration, so a dry bucket empties along a flattening curve and that default
is slow to act. A written rule can be quicker.

#### Ordering

A field orders like a regulated user. Its order travels upstream to the supply, and the field acts
on it after its travel time (see [Ordering](ordering.md)). The order sets what is released for the
field. The soil sets what the crops take from whatever arrives. A field outside any regulated zone,
such as one on an unregulated creek, therefore never places an order, and its `crop_N_order`,
`crop_N_order_due` and `crop_N_orders_en_route` results are zero. It still irrigates from what
reaches it, and plants at the start of its flow phase.

The links leaving a field are not regulated. A field's outlets carry bypass and runoff away. They
are drains, not delivery paths. No order travels up them, and the travel time to the field is not
part of the travel time to any node below it.

#### Returning runoff to the farm storage

The share of the runoff that the farm's drains catch, `return_fraction`, leaves on `ds_2` as
`return_flow`, and the rest goes down `ds_1` with the bypass. The caught runoff may be pumped back
to the storage that supplies the field. That storage is defined above the field, and a Kalix model
file reads downstream, so no link can carry water back up to it. The loop is written with a one-step
delay, which any loop on a fixed timestep has. `ds_2` ends in a blackhole, and an inflow node above
the storage reads the return flow from the previous step:

```ini
[node.returns]
type = inflow
loc = 20, 10
inflow = node.paddock.return_flow[-1, 0]
ds_1 = ofs

[node.ofs]
type = storage
...
ds_1 = paddock

[node.paddock]
type = field
...
return_fraction = 0.8
ds_1 = river        # bypass and the runoff the farm does not catch
ds_2 = drain        # the caught runoff, recreated at `returns` next step

[node.drain]
type = blackhole
```

The offset is required. Without it the run stops with "no value yet", because today's return flow
does not exist when the node above the field runs. A same-step loop cannot be built. In the mass
balance report the loop appears as a loss at the blackhole and a gain of the same size at the inflow
node one step later. The two pair up by name. The last step's return flow is in transit when the run
ends.

For runoff the farm loses for good, link `ds_2` to a blackhole with no inflow node reading it. For
runoff that drains to a tailwater dam or a channel, link `ds_2` to that node.

#### Mass balance

When `ds_1` and `ds_2` both have links, only what the field keeps and loses leaves the model at the
field: the water the soil holds, in every bucket and layer, evapotranspiration, intercepted rain,
and escape. To see the balance close, record `volume` with `rain_vol`, `intercepted`, `supply`,
`escape`, `et_vol` and `excess`. The day-to-day change in the first is the sum of the rest.
`bypass`, `excess` and `return_flow` are still in the model, on `ds_1` and `ds_2`. Water at an
outlet with no link leaves the model at the field too.

## Provenance

Each process in the field node follows an established method from a published model. The table
names the model for each process. The few things that are Kalix's own are marked as such. Source has
two crop models, the Irrigator Demand Model and IQQM Crop Model 2. The field follows the Irrigator
Demand Model.

| Part | Behaviour | Provenance |
| --- | --- | --- |
| Root-zone water balance | One depletion per crop, with ET out, effective rain and irrigation in, and overflow when full | FAO-56 Chapter 8, equations 85 and 86 |
| Bucket capacity | `available_water × root_depth`, and the depletion fraction `p` | FAO-56 equations 82 and 83, Tables 19 and 22 |
| Root growth | Roots grow from `initial_root_depth` to `root_depth` in step with the kcb curve's rise. The soil they reach joins the bucket with its water. | FAO-56 Chapter 8. pyfao56 grows the roots with the coefficient. Without `initial_root_depth` the root zone is fixed, as in Source Irrigator. |
| Stress coefficient | `ks` falls from 1 at `p` of the bucket used to 0 at empty, on the opening depletion. | FAO-56 equation 84, and pyfao56's convention for when it is read |
| Depletion fraction for the day | `p` adjusted by 0.04 per mm of the day's unstressed ET either side of 5 mm, within 0.1 to 0.8 | FAO-56 Table 22, footnote, which pyfao56 applies. Source Irrigator holds `p` constant. |
| Evapotranspiration | `(ks × kcb × kc_multiplier + ke) × evap`, no more than the water held. `ke` comes from an evaporation layer that dries in two stages, over the ground the canopy leaves bare and irrigation wets. | The dual crop coefficient of FAO-56 Chapter 7: equations 69 to 77 and Tables 17, 19 and 20. The canopy-cover exponent is taken as 1 and transpiration from the evaporation layer is ignored, as FAO-56 allows for all but shallow-rooted crops. The multiplier is FAO-56's Chapter 9 adjustment, left to the modeller. The single coefficient of Chapter 6 is not offered. See [Conversion from a single coefficient](#conversion-from-a-single-coefficient). |
| Basal coefficient curve | A table by days since planting, interpolated, flat beyond its ends | FAO-56 Chapter 7, Table 17, on the stage lengths of Table 11 |
| Interception | `min(rain − runoff, interception × evap)` off every rain day, 0 unless written | Source Irrigator, equation 7. FAO-56 has no deduction. Its Chapter 7 notes that small wettings evaporate from the surface, which `ke` models. |
| Soil below the roots | Layers that keep their water at or below field capacity, filled by overflow, drawn only by roots that reach them | pyfao56's depletion to the maximum root depth, generalised to the field's root depths. No drainage occurs below field capacity, as in FAO-56 equation 88 and AquaCrop. Source Irrigator instead assumes the soil below the fallow is full. |
| Saturation-excess runoff | Overflow past the deepest layer leaves on the links | Source Irrigator equation 8 and NSW river-model practice. In FAO-56 the same water is deep percolation and is lost. |
| Storm runoff | Curve number on gross rain, with the curve set between dry and wet by the evaporation layer's depletion | USDA-NRCS NEH-630 Chapter 10 for the method, and ASCE Manual 70 Chapter 14 for the CN1/CN3 fits and the antecedent rule on `De`, as pyfao56 runs it |
| Fallow | A crop that is never irrigated, with its own depth and coefficient. Bare ground is `kcb = 0`. | Source Irrigator's automatic fallow crop for the structure (a partition that gives and takes land), and FAO-56 Chapter 7's bare soil for its evaporation |
| Irrigation | Each crop takes up to its order, and never more than the room in its bucket | FAO-56 Chapter 8 scheduling. Source Irrigator orders to hold a target depletion. |
| Delivery loss | `efficiency` of the supply reaches the soil. The rest escapes and is lost. | Source Irrigator's crop-level escapes, fractions of applied water with no return. Irrigation deep percolation belongs here. |
| Death | A crop whose opening `ks` is 0.05 or below dies and its land returns to the fallow | Source Irrigator, which states the 0.05 |
| Planting, harvest, abandonment | Authored rules for the area to plant and the area to keep, and harvest at `season_len` | Source Irrigator's planting decisions and fixed seasons, written as expressions and not as built-in triggers |
| Ordering | Orders placed in the order phase on yesterday's states, with travel time and orders en route, and no forecast | IQQM's ordering convention. Source Irrigator forecasts over the travel time, and Kalix does not. |
| Land moving with its water | Planting, harvest and abandonment move area between partitions with its water, mixed by area, layer by layer | Kalix's own. Source Irrigator initialises a new crop from the fallow's depletion with the subsoil assumed full. The field tracks it instead, conserving by construction. |
| Pour of surplus | Water beyond the orders poured over the standing crops, driest first | Kalix's own, for water a modeller has forced to the field |
| Several crops at once, the kc multiplier, the balance identity | Up to four slots on one soil, a daily scalar on kcb, and `volume` changing by the sum of the fluxes | Kalix's own |

The field does not model FAO-56's adjustment of `kcb` and `kc_max` for climate, FAO-56's
transpiration from the evaporation layer, capillary rise from a water table, or salinity. The
climate adjustment is for humidity and wind, which a river model rarely has. The multiplier and
`kc_max` carry it by hand. Nor does it build in Source Irrigator's forecasting of demand over the
travel time, opportunistic targets, ponded crops or planting windows. The authored rules can express
all of these. Deep drainage past the deepest roots leaves on the links and not to groundwater.

## References

The field is the FAO-56 root-zone water balance, with a layered soil below the roots. The list gives
the reference for each choice not in FAO-56.

- Allen, R.G., Pereira, L.S., Raes, D. and Smith, M. (1998). *Crop evapotranspiration: Guidelines
  for computing crop water requirements.* FAO Irrigation and Drainage Paper 56. Chapter 8 is the
  root-zone depletion balance (equations 82 to 88): total and readily available water, the linear
  stress coefficient Ks (equation 84), and deep percolation as the overflow of a root zone at field
  capacity (equation 88). Table 19 gives available water by soil texture. Table 22 gives root depths
  and depletion fractions by crop, with the footnote that adjusts `p` by 0.04 per mm of crop
  evapotranspiration either side of 5 mm/day. Chapter 8 grows the root zone over the season, which
  `initial_root_depth` follows. Chapter 7 is the dual crop coefficient, which every crop follows:
  the basal coefficient (Table 17), the evaporation layer with its total and readily evaporable
  water (Table 19, equations 73 and 74), and the coefficient Ke (equations 71 and 72) over the
  exposed and wetted ground (equations 75 and 76, Table 20). Chapter 7 also notes that wettings
  under about 0.2 × ET₀ evaporate without reaching the root zone, which the evaporation layer
  reproduces. Source Irrigator turned the figure into the deduction that `interception` offers.
- Pereira, L.S., Allen, R.G., Paredes, P., López-Urrea, R., Raes, D., Smith, M., Kilic, A. and
  Salman, M. (2025). *Crop evapotranspiration: Guidelines for computing crop water requirements.
  Second edition, revised 2025.* FAO Irrigation and Drainage Paper 56 Rev.1. It has updated Kc and
  Kcb tables, depletion fractions for vegetable, field and tree crops, and the same TAW, RAW, p and
  Ks framework.
- Thorp, K.R. (2022). pyfao56: FAO-56 evapotranspiration in Python. *SoftwareX* 19, 101208; and
  Thorp, K.R. et al. (2024), version 1.3.0, *SoftwareX* 26, 101724. It is USDA-ARS's reference
  implementation. It tracks depletion to the maximum root depth, with the soil below the roots
  filled by what the root zone cannot hold and untouched by evapotranspiration. That is the same
  structure as the field's layers. Its roots grow from an initial depth to the maximum in step with
  the crop coefficient, as the field's do. Its irrigation losses are likewise taken off the applied
  water and never counted as percolation.
- Raes, D., Steduto, P., Hsiao, T.C. and Fereres, E. (2026). *AquaCrop Reference Manual, version
  7.3*, Chapter 3. Drainage is zero at or below field capacity (§3.7), which is why the layers keep
  their water. Its convex stress curves (§3.2) are the alternative to FAO-56's linear Ks.
- USDA-NRCS (2004). *National Engineering Handbook, Part 630 Hydrology, Chapter 10: Estimation of
  direct runoff from storm rainfall.* It gives the curve number method and its tables. Hawkins,
  R.H., Jiang, R., Woodward, D.E., Hjelmfelt, A.T. and Van Mullem, J.A. (2002), *Runoff curve number
  method: examination of the initial abstraction ratio*, make the case that 0.05 S fits event data
  better than the tabled 0.2 S.
- Jensen, M.E. and Allen, R.G., eds (2016). *Evaporation, Evapotranspiration, and Irrigation Water
  Requirements*, 2nd edition. ASCE Manuals and Reports on Engineering Practice No. 70, Chapter 14,
  equations 14-12 to 14-20: the curve number method on a daily FAO-56 balance, the dry and wet
  curves from CN2, and the day's curve from the evaporation layer's depletion. The field follows
  this form and pyfao56 runs it. NSW Department of Planning, Industry and Environment (2019).
  *Assessment of the additional cropped area rainfall runoff occurring due to irrigation*. It sets
  the saturation-excess store of the NSW river models beside the consultants' curve-number estimates
  for the same farms.
- Bange, M.P., Carberry, P.S., Marshall, J. and Milroy, S.P. (2005). *Row configuration as a tool
  for managing rain-fed cotton systems: review and simulation analysis.* Australian Journal of
  Experimental Agriculture 45, 65–77. It gives water use and yield of solid, single-skip and
  double-skip cotton. Take a `kc_multiplier` from it and from the crop water-use chapters of the
  industry's WATERpak (Cotton Research and Development Corporation).
- eWater. *Source Scientific Reference Guide: Irrigator Demand Model* (Source 4.3). It describes the
  fallow as an automatic crop with its own depth and a fallow factor, and the planting decision as a
  rule. It gives effective rain as rain less 0.2 × ET₀ (its equation 7), saturation-excess runoff
  (equation 8), and crop death when Ks falls to 0.05, with the area returning to fallow. Its losses
  are fractions of applied water with no return, and its crops each have a fixed root zone, which
  the field has when `initial_root_depth` is omitted. The field does not make its assumption that
  the soil below the fallow's roots is at field capacity when a crop is planted (equation 18).
