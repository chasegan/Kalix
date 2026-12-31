---
title: "Storage"
---

# Storage

## Overview

A storage node represents a lake, weir, dam or other reservoir. Upstream flow accumulates in the storage and passes downstream over a spillway or through a regulated outlet. Each storage has one spillway, which overflows by a level-flow relationship when the water level exceeds the spillway crest. Regulated outlets make controlled releases downstream. Rainfall, evaporation and seepage act on the water in a storage.

```ini
[node.my_storage_node]
type = storage
loc = 20, 30
rain = data.climate_data_csv.by_name.rainfall
evap = data.climate_data_csv.by_name.mpot
seep = 0.82
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             80.0,      0,           0,          0,
             90.0,      1000,        2,          0,
             90.1,      1010,        2,          1e8,
             90.2,      1020,        2,          1e8
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.my_inflow_node]` |
| type (compulsory) | The node type, which is `storage` for this node. Example: `type = storage` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| rain (optional) | Rainfall data [mm]. Default is zero. A negative value takes water. See [Negative rates](#negative-rates). Example: `rain = data.rex_rain_csv.by_name.value` |
| evap (optional) | Potential evapotranspiration data [mm]. Default is zero. A negative value adds water. See [Negative rates](#negative-rates). Example: `evap = data.rex_mpot_csv.by_name.value` |
| seep (optional) | Seepage rate [mm]. Default is zero. A negative value adds water. See [Negative rates](#negative-rates). Example: `seep = 0.82` |
| initial\_volume (optional) | Initial volume [ML]. Default is zero. Example: `initial_volume = 14000` |
| order\_through (optional) | Boolean flag. When true, the storage passes downstream orders upstream unchanged. See [Order through](#order-through). Default is false. Example: `order_through = true` |
| target\_level (optional) | Target level [m]. The storage places orders upstream to hold its level near the target. See [Target level or volume](#target-level-or-volume). It cannot be given together with `target_volume`. It has no effect when `order_through = true`, and the linter warns. Example: `target_level = if(sim.month>8, 8.0, 9.5)` |
| target\_volume (optional) | Target volume [ML]. It is an alternative to `target_level` for a target that is a volume. It orders as the equivalent `target_level` would. It cannot be given together with `target_level`. It has no effect when `order_through = true`, and the linter warns. Example: `target_volume = 12000` |
| forecast\_volume\_adjustment (optional) | Volume [ML] added to the forecast that a target storage orders against. The forecast is the `forecast_volume` result. The adjustment is the net water you expect the storage to gain (positive) or lose (negative) between now and the arrival of today's order. A forecast inflow and a planned diversion are examples. The orders already en route and today's downstream orders are counted separately. The adjustment is the total over the order travel time, not a daily rate, and it is evaluated every timestep. A positive value lowers the order. It applies to either kind of target and requires one (`target_level` or `target_volume`). It has no effect when `order_through = true`, and the linter warns. Default is zero. Example: `forecast_volume_adjustment = 0.8 * data.fc_csv.by_name.inflow_next_3_days` |
| pond\_demand (optional) | On-pond demand [ML]. It is met from the water held and the inflow. Demand still unmet can take the timestep's rain on an empty storage. See [The empty storage](#the-empty-storage). Example: `pond_demand = 15.0 * data.patterns_csv.by_name.amenities` |
| dimensions (compulsory) | A table of level (m), volume (ML), area (km2) and spill (ML/timestep). The first row is the empty storage. See [Dimensions table](#dimensions-table) and [Table parameters](parameter-types.md). Example: `dimensions = 90, 0, 0, 0, 91, 100, 1, 0, 91.1, 101, 1, 1e8, 92, 102, 1, 1e8` |
| ds\_1\_outlet, ds\_2\_outlet, ds\_3\_outlet, ds\_4\_outlet (optional) | The outlet capacity on the corresponding link (ds\_1, ds\_2 and so on) as a function of level. It takes three forms. A minimum operating level (MOL) alone, as in `ds_1_outlet = 81.1`, gives zero capacity at or below 81.1 m and unlimited capacity above it. A MOL and a capacity [ML/timestep], as in `ds_1_outlet = 81.1, 120`, gives zero capacity at or below 81.1 m and 120 above it. A rating table of level and capacity pairs, as in `ds_2_outlet = 80, 0, 81, 0, 81.5, 100, 82, 100`, interpolates capacity linearly in level between points and holds it flat beyond the ends. A repeated level is a step. Levels must lie within the level range of the dimensions table, and capacities must be non-decreasing. Orders on ds\_1 may be partly or fully met by unregulated spills. The other links carry no spill. An undefined outlet is unlimited. |
| ds\_1\_force\_release, ds\_2\_force\_release, ds\_3\_force\_release, ds\_4\_force\_release (optional) | Forced release through the corresponding outlet [ML/timestep]. It overrides the order-driven release. The outlet's capacity curve and the water available still limit it. Spill counts toward the forced amount on ds\_1, as it does toward an order. Where `ds_2`, `ds_3` or `ds_4` has no link, a forced release through that outlet leaves the model at the storage. The `ds_N_force_release` result records the release asked for. To record what was released, give the outlet a link. Example: `ds_1_force_release = data.ops_csv.by_name.release` |
| exists (optional) | Whether the storage exists this timestep. A value of 0 or NaN means it does not exist, and any other value means it does. A storage that does not exist ignores its outlets and passes inflows straight through ds\_1. On the timestep it stops existing, any stored water also drains through ds\_1. It still propagates orders as it otherwise would. By default the storage always exists. Example: `exists = if(sim.year < 1985, 0, 1)` |
| forced\_level (optional) | Level [m] to which the storage is pinned at the end of the timestep. Its main use is storage inflow derivation (SID). Supply observed levels, and the `adjustment_volume` result reports the water the model must create or destroy to reach them. The storage is not simulated on a timestep where `forced_level` evaluates to a finite number. Spill, area and outlet capacity are read at the forced level. Releases are met subject to outlet capacity, not to the water available. The difference is the adjustment. NaN means the storage is not forced on that timestep. Ordering is unchanged and evaluates against the forced level. Example: `forced_level = data.obs_csv.by_name.level` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. Example: `ds_1 = my_other_node` |
| ds\_2, ds\_3, ds\_4 (optional) | Additional links for regulated flow paths separate from the main downstream link. The storage has these outlets, and their results, only where they have a link. Example: `ds_2 = tws_pipline` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML], the total down `ds_1` and the other outlets that have a link |
| usflow | Upstream flow [ML] |
| rain | Input rainfall [mm] |
| evap | Input evapotranspiration [mm] |
| seep | Input seepage [mm] |
| rain\_vol | Rainfall volume [ML] |
| evap\_vol | Evaporation volume [ML]. It is the water taken, which is less than `evap × area` where a storage ends the timestep empty without enough water. See [The empty storage](#the-empty-storage). |
| seep\_vol | Seepage volume [ML]. It is the water taken, as for `evap_vol`. |
| pond\_demand | On-pond demand [ML]. |
| pond\_diversion | Diversion associated with the pond demand [ML] |
| ds\_1, ds\_2, etc | Downstream flow [ML] on link ds\_1 (outlet + spill), ds\_2 (outlet), and so on. The results of `ds_2`, `ds_3` and `ds_4` are recorded only where the outlet has a link. The exception is the `ds_N_force_release` result, which records the release asked for. |
| ds\_1\_order | Order on link ds\_1 [ML] (also available for other links) |
| ds\_1\_order\_due | Order due for release today on link ds\_1 [ML], after order travel time (also available for other links) |
| ds\_1\_force\_release | Forced release requested on link ds\_1 [ML], as supplied by `ds_1_force_release` before the capacity and availability limits. The released flow is in ds\_1\_outlet. NaN when no forced release is configured (also available for other links) |
| ds\_1\_spill | Flow over the spillway to ds\_1 [ML] (also available for other links, where it is 0) |
| ds\_1\_outlet | Flow through the outlet to ds\_1 [ML] (also available for other links) |
| target\_level | Target level [m] for a storage ordering to a target. It is the evaluated `target_level`, or the level that `target_volume` corresponds to on the dimensions table. It is available whichever of the two is given. It is not written for a storage without a target, or with `order_through = true`. |
| target\_volume | Target volume [ML] for a storage ordering to a target. It is the evaluated `target_volume`, or the volume that `target_level` corresponds to on the dimensions table. It is available whichever of the two is given. It is not written for a storage without a target, or with `order_through = true`. |
| forecast\_volume | Forecast volume [ML] on which a storage with a target bases its order. It is `Vestimated future` below, with `forecast_volume_adjustment` included. The order is `max(0, target_volume − forecast_volume)`. It is not written for a storage without a target, or with `order_through = true`. |
| forecast\_volume\_adjustment | Evaluated `forecast_volume_adjustment` [ML], for a storage with a target. It is not written for a storage without a target, or with `order_through = true`. |
| order | The order this storage places upstream [ML]. It is the order to reach its target, or the downstream orders it passes on with `order_through`. It is not written for a storage that does not order. |
| orders\_en\_route | Water on its way to a storage with a target at the end of the step [ML]. It includes today's order and excludes the order arriving today. It is the `Oupstream enroute` term of the forecast below. It is 0 for a storage with `order_through`, to which nothing is en route. It is not written for a storage that does not order. |
| exists | Evaluated `exists` input; 1 when not configured |
| volume | Volume of water in the storage at the end of the timestep [ML] |
| level | Level of water in the storage at the end of the timestep [m] |
| forced\_level | Evaluated `forced_level` input [m], as supplied. |
| adjustment\_volume | Water that forcing created (positive) or destroyed (negative) this timestep [ML]. |
| sid\_flux | Storage inflow derivation [ML]. It is `adjustment_volume` on the interior of a forced run. It is NaN on the first forced step and wherever the storage is not forced. With no modelled upstream inflow it is the derived inflow. With one it is the residual, and the derived total is `usflow + adjustment_volume`. |
| area | Area of the water surface at the end of the timestep [km2]. An empty storage has its empty storage area, which is the area of the first row of its dimensions table. |
| initial\_volume | The declared `initial_volume` value, static for the whole run. See [Static node properties](referencing-model-results.md#static-node-properties). |

A result that is not written is missing for the whole run. An `[outputs]` entry for it gives no column, and a lagged reference such as `node.weir.forecast_volume[-1, 0]` reads its default on every timestep.

## How the node works

### Dimensions table

The `dimensions` table gives the level, volume, surface area and spill of the storage. Each row is one level. Between rows, level, area and spill are interpolated linearly in volume.

**Rules for the table.** The model will not run unless these rules hold.

- The table has at least two rows.
- The first row has zero volume and no spill.
- The first row's area is a finite number and is not negative.
- Volume strictly increases down the table.

#### The empty storage

The first row is the storage with no water in it. Its area is the empty storage area. That is the surface an empty storage presents to rain, evaporation and seepage.

- **Empty storage area of zero.** An empty storage has no surface for rain to fall on. This suits a valley dam, where rain on the dry bed is usually counted in the inflow.
- **Empty storage area above zero.** Rain falls on that area, so an empty storage can fill from rain alone. This suits a storage with a flat floor, such as a ring tank, a turkey's nest dam or a lined storage.

Rain is counted in full. Evaporation and seepage take only the water available, which is the water held after inflow and pond demand, plus the rain. Where they ask for more, the storage ends the timestep empty and they share the water in proportion to their rates. The `evap_vol` and `seep_vol` results record the water taken.

For example, a tank with a flat floor of 1 km2 holds 2 ML. On a timestep with 3 mm of rain and 8 mm of evaporation, `rain_vol` is 3 ML and evaporation asks for 8 ML. Only 5 ML is available, so `evap_vol` is 5 ML and the tank ends empty.

Pond demand is met first from the water held and the inflow. On an empty storage the rain then covers evaporation and seepage, then any pond demand still unmet, then the releases in the order ds\_1 to ds\_4.

A timestep with a `forced_level` is not limited in this way. Evaporation and seepage are `rate × area` at the forced level, and `adjustment_volume` covers the water the storage did not hold. Pond demand takes no rain on such a timestep.

### Negative rates

The `rain`, `evap` and `seep` properties may be negative. A negative rate runs the other way. Negative rain takes water, and negative evaporation or seepage adds it. This lets `rain` carry a net rainfall series, or `evap` a net evaporation series.

At an empty storage each of the three counts by its direction. A gain is counted in full. Those that take water share the water available in proportion to their rates. See [The empty storage](#the-empty-storage).

### Solver

Storages are simulated with the Backward Euler method. Every flux over the timestep is a function of the end-of-timestep state. The solver finds the volume `Vi` whose fluxes are consistent with `Vi` itself. The area and level at that volume are `ai` and `li`. The fluxes are:

- spill → `si = s(li)`

- pond evaporation → `ei = Mlake,i × ai`

- pond rainfall → `ri = Pi × ai`

- seepage → `wi = Wi × ai`

- inflow → `qin,i = previously calculated`

- outlet releases → `qout,i = see below`

Evaporation and seepage can be less than these where the storage ends the timestep empty without the water to cover them. So can negative rain. See [The empty storage](#the-empty-storage).

The mass balance over the timestep is:

`Vi = Vi−1 + ri − ei − wi + qin,i − si − qout,i`

**Outlets are capacity curves.** Every `ds_N_outlet` form defines the outlet's maximum release as a function of level. The capacity is evaluated at the end-of-timestep level, as spill is. A bare MOL is a step from zero to unlimited. A MOL with a capacity is a step from zero to that capacity. A rating table is any non-decreasing piecewise-linear curve. Each outlet releases `min(order, capacity(li))`. Outlets interact only through the solved level. Joint demand pulls the level down, and each outlet's release tapers or cuts as the level passes its curve.

**Solution.** The mass balance is one equation in `Vi`, and it is monotone. Outflow never falls as volume rises, which is why rating capacities must be non-decreasing. The solver first brackets the dimension-table segment that holds the solution. This is a binary row search, warm-started from the previous timestep. The solver then solves in closed form. Every term is piecewise linear within a segment, so each candidate branch is a linear equation and needs no iteration. A step capacity makes the outflow jump. When the balance lands inside a jump, the volume parks on the step's level and the stepping outlets share the residual in the priority order ds\_1 → ds\_4. A demand that exceeds the water available drains the storage to empty. Where the empty storage area is above zero, evaporation and seepage that exceed the water available also drain the storage to empty. In every case the releases and the end-of-timestep volume reconcile to machine precision.

**Orders near the spill level.** The ds\_1 pathway carries both the uncontrolled spill and the controlled releases, so its outflow term is `max(spill(V), order)`. That function has a kink at the volume where the interpolated spill curve crosses the order. The solver detects when the equilibrium falls on a dimension-table segment that contains this crossing, and solves the correct branch. Below the crossing the release equals the order, and spill passes within it. Above the crossing the spill governs and exceeds the order. This keeps the end-of-timestep volume consistent with the released flow. Interpolating straight across the kink would destroy water on days when a storage sits just above full supply level with orders comparable to the spill.

### Upstream ordering

By default a storage does not propagate orders upstream. A storage can be configured to order upstream in two ways. The first is a target, given as `target_level` or `target_volume`. The second is the `order_through` property. If a storage has both a target and `order_through = true`, `order_through` takes priority and the target has no effect. The linter warns about this.

#### Target level or volume

A storage with a `target_level` satisfies downstream orders as it would without a target. It also places its own orders upstream, as needed to bring its level up to the target. Real operators use operating targets to keep enough water where it is needed. `target_level` serves the same purpose in the model. A `target_volume` does the same for a target that is a volume.

<figure markdown class="kx-figure--plain">
![](../assets/docs-nodes-storage-index/image.png)
<figcaption>A lake upstream of a weir, joined by a routing reach, supplying two users.</figcaption>
</figure>

Ordering to meet a `target_level` is imperfect. In the example above, **kings\_weir** may miss its target level for four reasons:

- Lag on **evolution\_ck** could delay the water ordered from **muir\_lake**.

- The target level may have changed in that time.

- Rainfall, evaporation and seepage may have occurred in that time.

- **user1** and **user2** may have placed orders on **kings\_weir** that it should release immediately.

A storage with a target calculates its order as follows:

`Oupstream=max(0,Vtarget−Vestimated future)`

The term `Vtarget` is the `target_volume`, or the volume that the `target_level` corresponds to on the dimensions table. It is evaluated each timestep. It is the volume we aim to reach when the current order arrives, after n\_timesteps equal to the upstream order travel time. The term `Vestimated future` estimates the storage volume after n\_timesteps if no water arrived other than the orders already placed. Kalix uses a conservative estimate:

`Vestimated future=Vnow−qout known+qin expected=Vnow−Ods today+Oupstream enroute+A`

The term `A` is the `forecast_volume_adjustment`, which is zero unless given. Use it for water that you expect and the estimate does not include, such as a forecast unregulated inflow or a planned diversion. Do not adjust the target instead. With a `target_level`, the only other way to adjust the volume is to re-encode the dimensions table. The `forecast_volume` result records `Vestimated future` each timestep, so every order can be traced to the figures behind it.

`A` is added to the orders en route and does not replace them. It is evaluated every timestep and added whole to that timestep's estimate. It must therefore be the total you expect over the window the order covers, from today until today's order arrives. It is not a daily rate. Three examples follow.

- A constant `forecast_volume_adjustment = 100` is a standing 100 ML in every estimate. With a `target_volume` it orders as a target 100 ML lower would.
- A single 100 ML inflow expected on one day, with an order travel time of 3 timesteps, is 100 on that day and on the 3 timesteps before it, and zero otherwise. Once the water has arrived it is part of `Vnow`.
- A forecast inflow series is its sum over today and the next n\_timesteps, supplied as an input series.

If the target or `A` evaluates to NaN on a timestep, the storage orders nothing on that timestep. The NaN shows in the `target_level` and `target_volume` results, or in `forecast_volume` and `forecast_volume_adjustment`, so the timestep can be found. This lets an input series switch the target off for part of the run.

#### Order through

A storage with `order_through = true` passes orders from its downstream links to its upstream links unchanged. The downstream orders are then met from the upstream storage. This may change the order travel time that regulated users see.

The storage releases orders for downstream users as they arrive. Its volume depends on the balance of inflows and outflows. It may depend on unregulated flows to cover losses and delivery inefficiencies.

---

## See also

[Inverted Pyramid Storage Tables](storage-tables.md)

## References

None.
