---
title: "Storage"
---

# Storage

## At a glance…

Storage nodes represents lakes, weirs, dams, or other reservoirs. Upstream flows accumulate in the storage and flows are passed downstream either via a spillway or regulated outlet. Each storage has 1 spillway, which overflows according to a level-flow relationship when the level of water in the storage exceeds the spillway crest. Regulated outlets allow for regulated downstream releases. Water in storages may be subject to evaporation, rainfall, and seepage.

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
| [node.?] (compulsory) | Start of node declaration. This says we are creating a node, and also defines the name of the node. Node naming conventions are discussed at . Example: `[node.my_inflow_node]` |
| type (compulsory) | The node type, which is “storage” in this case. `type = storage` |
| loc (compulsory) | The location of the node in cartesian coordinates.  Example: `loc = 20, 30` |
| rain (optional) | Rainfall data [mm]. Default is zero. Example: `rain = data.rex_rain_csv.by_name.value` |
| evap (optional) | Potential evapotranspiration data [mm]. Default is zero. Example: `evap = data.rex_mpot_csv.by_name.value` |
| seep (optional) | Seepage rate [mm]. Default is zero. Example: `seep = 0.82` |
| initial\_volume (optional) | Initial volume [ML]. Default is zero. Example: `initial_volume = 14000` |
| order\_through (optional) | Optional boolean flag changing the ordering behaviour of the node such that downstream orders are propagated upstream verbatim. This functionality is explained in detail further down this page. Default is false. Example: `order_through = true` |
| target\_level (optional) | Optional target level [m] which causes this storage node to generate orders to operate the storage near the target level. This functionality is explained in detail below. Cannot be given together with `target_volume`, and has no effect when `order_through = true` (the linter warns).  Example: `target_level = if(sim.month>8, 8.0, 9.5)` |
| target\_volume (optional) | Optional target volume [ML], an alternative to `target_level` for when the target is a volume rather than a level. It orders exactly as the equivalent `target_level` would. Cannot be given together with `target_level`, and has no effect when `order_through = true` (the linter warns).  Example: `target_volume = 12000` |
| forecast\_volume\_adjustment (optional) | Optional volume [ML] added to the forecast a target storage orders against (the `forecast_volume` result): the net water you expect the storage to gain (positive) or lose (negative) between now and when today's order arrives, on top of the orders already en route and today's downstream orders, e.g. a forecast inflow or a planned diversion. It is the total over the order travel time, not a daily rate, and is evaluated every timestep. A positive value lowers the order. Applies to either kind of target and requires one (`target_level` or `target_volume`); has no effect when `order_through = true` (the linter warns). Default is zero.  Example: `forecast_volume_adjustment = 0.8 * data.fc_csv.by_name.inflow_next_3_days` |
| pond\_demand (optional) | Optional on-pond demand [ML]. Example: `pond_demand = 15.0 * data.patterns_csv.by_name.amenities` |
| dimensions (compulsory) | A tabulated list of values: level (m), volume (ML), area (km2), spill (ML/timestep). See [Table parameters](parameter-types.md) to find out more about how table parameter types work in Kalix. Example: `dimensions = 90, 0, 0, 0, 91, 100, 1, 0, 91.1, 101, 1, 1e8, 92, 102, 1, 1e8` |
| ds\_1\_outlet, ds\_2\_outlet, ds\_3\_outlet, ds\_4\_outlet (optional) | The outlet capacity on the corresponding link (ds\_1, ds\_2, etc) as a function of level. Three forms. A minimum operating level (MOL) alone: `ds_1_outlet = 81.1` — capacity is zero at or below 81.1 m and unlimited above it. A MOL and a capacity [ML/timestep]: `ds_1_outlet = 81.1, 120` — zero at or below, 120 above. A rating table of level, capacity pairs: `ds_2_outlet = 80, 0, 81, 0, 81.5, 100, 82, 100` — capacity interpolates linearly in level between points and holds flat beyond the ends; a repeated level is a step. Levels must lie within the dimensions table's level range, and capacities must be non-decreasing. Notes: (1) Orders on ds\_1 may be partly or fully met by unregulated spills. (2) There are no spills on the other links. (3) An undefined outlet is unlimited. |
| ds\_1\_force\_release, ds\_2\_force\_release, ds\_3\_force\_release, ds\_4\_force\_release (optional) | Forces the release through the corresponding outlet [ML/timestep], overriding the order-driven release. The forced release is still limited by the outlet's capacity curve and the water available, and spill counts toward the forced amount on ds\_1 as it does toward an order. A forced release through `ds_2`, `ds_3` or `ds_4` where that outlet has no link leaves the model at the storage. The `ds_N_force_release` result records the release asked for. To record what was released, give the outlet a link. Example: `ds_1_force_release = data.ops_csv.by_name.release` |
| exists (optional) | Whether the storage exists this timestep: 0 or NaN means it does not; any other value means it does. A storage that does not exist ignores its outlets and passes inflows straight through ds\_1, and on the timestep it stops existing any stored water also drains out through ds\_1. It still propagates orders as it otherwise would. Default is that the storage always exists. Example: `exists = if(sim.year < 1985, 0, 1)` |
| forced\_level (optional) | Level [m] to pin the storage to at the end of the timestep. Its main use is storage inflow derivation (SID): supply observed levels, and the water the model must create or destroy to reach them is reported as `adjustment_volume`. On a timestep where it evaluates to a finite number the storage is not simulated: spill, area and outlet capacity are read at the forced level, releases are met subject to outlet capacity (not to the water available), and the difference is the adjustment. NaN means not forced on this timestep. Ordering is unchanged and evaluates against the forced level. Example: `forced_level = data.obs_csv.by_name.level` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. Inflow nodes may only have 1 downstream link.  Example: `ds_1 = my_other_node` |
| ds\_2, ds\_3, ds\_4 (optional) | Additional link used to represent regulated flow pathways separate to the main downstream link. The storage has these outlets, and their results, only where they have a link. `ds_2 = tws_pipline` |

## Results associated with this node

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML], the total down `ds_1` and the other outlets that have a link |
| usflow | Upstream flow [ML] |
| rain | Input rainfall [mm] |
| evap | Input evapotranspiration [mm] |
| seep | Input seepage [mm] |
| rain\_vol | Rainfall volume [ML] |
| evap\_vol | Evaporation volume [ML] |
| seep\_vol | Seepage volume [ML] |
| pond\_demand | On-pond demand [ML]. |
| pond\_diversion | Diversion associated with the pond demand [ML] |
| ds\_1, ds\_2, etc | Downstream flow [ML] on link ds\_1 (outlet + spill), ds\_2 (outlet), and so on. The results of `ds_2`, `ds_3` and `ds_4` are recorded only where the outlet has a link, except the `ds_N_force_release` result, which records the release asked for |
| ds\_1\_order | Order on link ds\_1 [ML] (also available for other links) |
| ds\_1\_order\_due | Order due for release today on link ds\_1 [ML], after order travel time (also available for other links) |
| ds\_1\_force\_release | Forced release requested on link ds\_1 [ML], as supplied by `ds_1_force_release` before capacity and availability limits (the released flow is in ds\_1\_outlet); NaN when no forced release is configured (also available for other links) |
| ds\_1\_spill | Flow over the spillway to ds\_1 [ML] (also available for other links, but = 0) |
| ds\_1\_outlet | Flow through the outlet to ds\_1 [ML] (also available for other links) |
| target\_level | Target level [m], for a storage ordering to a target: the evaluated `target_level`, or the level `target_volume` corresponds to on the dimensions table. Available whichever of the two is given. Not written for a storage without a target, or with `order_through = true` |
| target\_volume | Target volume [ML], for a storage ordering to a target: the evaluated `target_volume`, or the volume `target_level` corresponds to on the dimensions table. Available whichever of the two is given. Not written for a storage without a target, or with `order_through = true` |
| forecast\_volume | For a storage with a target: the forecast volume [ML] its order is based on, `Vestimated future` below, `forecast_volume_adjustment` included. The order is `max(0, target_volume − forecast_volume)`. Not written for a storage without a target, or with `order_through = true` |
| forecast\_volume\_adjustment | Evaluated `forecast_volume_adjustment` [ML], for a storage with a target. Not written for a storage without a target, or with `order_through = true` |
| order | The order this storage places upstream [ML]: to reach its target, or the downstream orders it passes on with `order_through`. Not written for a storage that does not order |
| orders\_en\_route | For a storage with a target: water on its way to it at the end of the step [ML], today's order included and the order arriving today not. The `O_upstream_enroute` term of the forecast below. 0 for a storage with `order_through`, to which nothing is en route; not written for a storage that does not order |
| exists | Evaluated `exists` input; 1 when not configured |
| volume | Volume of water in the storage at the end of the timestep [ML] |
| level | Level of water in the storage at the end of the timestep [m] |
| forced\_level | Evaluated `forced_level` input [m], exactly as supplied. |
| adjustment\_volume | Water that forcing created (positive) or destroyed (negative) this timestep [ML]. |
| sid\_flux | Storage inflow derivation [ML]: `adjustment_volume` on the interior of a forced run; NaN on the first forced step and wherever not forced. With no modelled upstream inflow this is the derived inflow; with one, it is the residual — the derived total is `usflow + adjustment_volume`. |
| area | Area of the water surface at the end of the timestep [km2] |
| initial\_volume | The declared `initial_volume` value, static for the whole run. See [Static Node Properties](referencing-model-results.md#static-node-properties). |

A result that is not written is missing for the whole run: an `[outputs]` entry for it gives no column, and a lagged reference such as `node.weir.forecast_volume[-1, 0]` reads its default on every timestep.

## How the node works

### Solver

Storages are simulated with the Backward Euler method: every flux over the timestep is a function of the end-of-timestep state. The solver finds the volume `Vi` whose fluxes are consistent with `Vi` itself — with `ai` and `li` the area and level at that volume:

- spill → `si = s(li)`

- pond evaporation → `ei = Mlake,i × ai`

- pond rainfall → `ri = Pi × ai`

- seepage → `wi = Wi × ai`

- inflow → `qin,i = previously calculated`

- outlet releases → `qout,i = see below`

Mass balance over the timestep:

`Vi = Vi−1 + ri − ei − wi + qin,i − si − qout,i`

**Outlets are capacity curves.** Every `ds_N_outlet` form defines the same thing — the outlet's maximum release as a function of level, evaluated at the end-of-timestep level, exactly as spill is. A bare MOL is a step from zero to unlimited; a MOL with capacity, a step from zero to that capacity; a rating table, any non-decreasing piecewise-linear curve. Each outlet releases `min(order, capacity(li))`. Outlets interact only through the solved level: joint demand pulls the level down, and each outlet's release tapers or cuts as the level passes its curve.

**Solution.** The mass balance is one equation in `Vi`, and it is monotone: outflow never falls as volume rises (this is why rating capacities must be non-decreasing). The solver brackets the dimension-table segment holding the solution — a binary row search, warm-started from the previous timestep — then solves in closed form: within a segment every term is piecewise linear, so each candidate branch is a linear equation, not an iteration. A step capacity makes the outflow jump; when the balance lands inside a jump, the volume parks exactly on the step's level and the stepping outlets share the residual in priority order ds\_1 → ds\_4. A demand exceeding the water available drains the storage exactly to empty. In every case the releases and the end-of-timestep volume reconcile to machine precision.

**Orders near the spill level.** The ds\_1 pathway carries both the uncontrolled spill and controlled releases, so its outflow term is `max(spill(V), order)`. That function has a kink at the volume where the interpolated spill curve crosses the order. The solver detects when the equilibrium falls on a dimension-table segment containing this crossing and solves the correct branch exactly: below the crossing the release equals the order (spill passes within it); above it the spill governs and exceeds the order. This keeps the end-of-timestep volume exactly consistent with the released flow — interpolating straight across the kink would destroy water on days when a storage sits just above full supply level with orders comparable to the spill.

### Storages ordering upstream

The default behaviour of storages is to NOT propagate any orders upstream. However, storages can be configured to order upstream in either of two ways: (1) using a target, given as `target_level` or `target_volume`, or (2) using the `order_through` property. If a storage has both a target and `order_through = true`, `order_through` takes priority and the target has no effect; the linter warns about it.

**Target level or volume**

A storage configured with a `target_level` will operate to satisfy downstream orders to the best of its ability (same as without a target level), but while doing so will also generate its own orders requesting water from upstream as needed to bring its level up to the specified target. In practice, operating targets help operators ensure that sufficient water is available where needed for smooth operation. Target\_level serves the same purpose in the model. A `target_volume` does the same, for a target that is naturally a volume.

<figure markdown class="kx-figure--plain">
![](../assets/docs-nodes-storage-index/image.png)
<figcaption>A lake upstream of a weir, joined by a routing reach, supplying two users.</figcaption>
</figure>

Ordering to meet a `target_level` is imperfect. In the example above, ‘**kings\_weir**’ may not be able to precisely achieve a defined target level because:

- lag on ‘**evolution\_ck**’ could mean water ordered from ‘**muir\_lake**’ does not arrive immediately, and

- the target level may have changed in that time,

- rainfall, evaporation, and seepage may have happened in that time,

- ‘**user1**’ and ‘**user2**’ may have placed orders to ‘**kings\_weir**’ which should be released immediately.

Storages with a target calculate orders as follows:

`Oupstream=max(0,Vtarget−Vestimated future)`

The term `Vtarget` is the `target_volume`, or the volume the `target_level` corresponds to on the dimensions table. It is evaluated each timestep and is what we are trying to achieve by sending the current order. This is the target we are hoping to achieve when our order arrives, i.e. after n\_timesteps = upstream order travel time. The term `Vestimated future` is an estimate of the future storage volume after n\_timesteps if no water arrived other than the orders already placed. Kalix uses a simple and conservative estimate of this:

`Vestimated future=Vnow−qout known+qin expected=Vnow−Ods today+Oupstream enroute+A`

The term `A` is the `forecast_volume_adjustment`, zero unless given. Use it for water you already expect that the estimate cannot see, such as a forecast unregulated inflow or a planned diversion, rather than adjusting the target itself: with a `target_level` there is no other way to adjust the volume, short of re-encoding the dimensions table. The `forecast_volume` result records `Vestimated future` each timestep, so every order can be traced to the figures it was based on.

`A` is added to the orders en route; it does not replace them. It is evaluated every timestep and added whole to that timestep's estimate, so it must be the total you expect over the window the order covers, from today until today's order arrives, and not a daily rate:

- A constant `forecast_volume_adjustment = 100` is a standing 100 ML in every estimate. With a `target_volume` it orders as a target 100 ML lower would.
- A single 100 ML inflow expected on one day, with an order travel time of 3 timesteps, is 100 on that day and on the 3 timesteps before it, and zero otherwise. Once the water has arrived it is part of `Vnow`.
- A forecast inflow series is its sum over today and the next n\_timesteps, supplied as an input series.

If the target or `A` evaluates to NaN on a timestep, the storage orders nothing on that timestep. The NaN shows in the `target_level` and `target_volume` results, or in `forecast_volume` and `forecast_volume_adjustment`, so the timestep can be found. This lets an input series switch the target off for part of the run.

**Order through**

When a storage is set with `order_through = true`, the storage will pass orders from the downstream link(s) to the upstream link(s) verbatim. Doing this means that downstream orders are really being satisfied from the upstream storage. This may change the ordering travel time perceived by regulated users.

The storage with `order_through = true` operates to release orders for downstream users as they come through. The volume in such a storage depends on the balance of inflows and outflows, and proper functioning may may depend on unregulated flows to cover losses and delivery inefficiencies.

---

## See also

[Inverted Pyramid Storage Tables](storage-tables.md)

## References

None.
