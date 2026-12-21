---
title: "Routing"
---

# Routing

## Overview

The routing node simulates streamflow routing. Each routing node has a lag routing component and a storage routing component.

```ini
[node.reach_4_routing]
type = routing
loc = 20, 30
lag = 2
pwl = Flow [ML], Travel Time [steps],
      0,         3,
      100,       2,
      500,       1,
n_divs = 3
x = 0
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.reach_4_routing]` |
| type (compulsory) | The node type, which is `routing` for this node. Example: `type = routing` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| lag (optional) | Parameter for lag routing. It is an integer number of [timesteps], so in a daily model its units are [days]. Example: `lag = 2` |
| pwl (optional) | Comma-delimited values for the piecewise-linear storage routing relationship. They form a two-column table of index flow and travel time, one pair per row, laid out across lines in any way (see [Tables](conventions.md#tables)). An optional header row of two column names may come first, as in the example above. The engine ignores it. The table may have up to 32 rows. Example: `pwl = 0, 3, 10, 3, 100, 2, 200, 1, 500, 0, 1e8, 0` |
| nlm (optional) | Nonlinear Muskingum parameters k and m. Giving these parameters activates the nonlinear Muskingum routing algorithm. They cannot be used with piecewise-linear routing on the same reach. The units of k are [meters^(3(1-m)) · s^m]. Following the convention of other platforms, k applies per division if n\_divs > 1. Example: `nlm = 183000, 0.75` |
| n\_divs (optional) | The number of divisions used in the pwl storage routing solver. The default is 1. Example: `n_divs = 10` |
| x (optional) | Inflow bias. It sets the bias of the upstream flow (as opposed to the downstream flow) in the index flow term used in the pwl storage routing solver. The default is 0. Example: `x = 0` |
| evap (optional) | Evaporation from the water surface of the reach [mm]. It is a data reference, a constant or a [dynamic expression](dynamic-expressions.md). It must be given together with `dimensions`. See [Reach losses and dead storage](#reach-losses-and-dead-storage). Example: `evap = data.climate_csv.by_name.mpot` |
| dimensions (optional) | A three-column table of flow [ML], dead storage volume [ML] and surface area [km2] for the whole reach, laid out across lines in any way (see [Tables](conventions.md#tables)). An optional header row of three column names may come first. The engine ignores it. The table must be given together with `evap`. [Reach losses and dead storage](#reach-losses-and-dead-storage) explains the rows and their rules. |
| typical\_regulated\_flow (optional) | A representative regulated flow rate [ML]. It is used to estimate travel time through this reach when orders are propagated upstream (see [Ordering](ordering.md)). The default is 0. Example: `typical_regulated_flow = 250` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A routing node may have only 1 downstream link. Example: `ds_1 = my_other_node` |

The routing parameters can be calibrated with the built-in optimiser. These are the `nlm` pair or the travel times of the `pwl` table. See [Optimisable parameters](optimisable-parameters.md).

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Orders on the link ds\_1 [ML] |
| volume | Volume of water in the reach storage [ML], including any dead storage |
| evap | Input evaporation [mm]. It is zero for a reach without reach losses. |
| area | Water surface area of the reach [km2]. It is zero for a reach without reach losses. |
| evap\_vol | Volume evaporated this timestep [ML], as a storage node's `evap_vol`. It is zero for a reach without reach losses. |
| x | The declared `x` value, static for the whole run. See [Static Node Properties](referencing-model-results.md#static-node-properties). |
| typical\_regulated\_flow | The declared `typical_regulated_flow` value, static for the whole run. See [Static Node Properties](referencing-model-results.md#static-node-properties). |

## How the node works

The node has two routing functions, which may be used together or individually.

**Lag routing.** The node delays flows by a fixed number of timesteps, set by its `lag` parameter.

**Piecewise-linear storage routing.** The node simulates storage routing through `n_divs` divisions. For each division, it finds the outflow by solving the storage routing equation `Vi=V(qref,i)`. The reference flow is:

`qref,i=x qin,i+(1−x) qout,i`

Mass balance requires that:

`Vi=Vi−1+qin,i−qout,i`

**Reach losses.** When the node has `evap` and `dimensions`, each division's mass balance also carries the evaporation loss and the division's share of the dead storage. See [Reach losses and dead storage](#reach-losses-and-dead-storage).

**Flows above the table.** When the reference flow exceeds the last row of the `pwl` table, the travel time is treated as flat beyond the table (flat extrapolation). The division's storage saturates at the storage integral evaluated at the last index flow. The balance is released downstream, so mass always balances. Tables therefore do not need a synthetic huge-flow guard row.

## Reach losses and dead storage

A routing node can lose water to evaporation from its water surface. It can also hold a **dead storage**, which is water that stays in the reach when it stops flowing, such as pools in an ephemeral river. Giving the node `evap` and `dimensions` together switches both on. A node with neither behaves as described above.

```ini
[node.reach_4_routing]
type = routing
loc = 20, 30
pwl = Flow [ML], Travel Time [steps],
      0,         3,
      100,       2,
      500,       1,
n_divs = 3
evap = data.climate_csv.by_name.mpot
dimensions = Flow [ML], Dead storage [ML], Area [km2],
             0,         0,                 0,
             0,         130,               0.8,
             0,         150,               1.0,
             50,        150,               1.5,
             200,       150,               2.2,
ds_1 = my_other_node
```

**Reading the table.** The table describes the whole reach, and has two parts.

- The first row is the empty reach. It has zero flow, zero dead storage and the area of the reach with no water in it. That area is zero for a dry bed. A reach with no pool but a wetted bed can give the row an area, and it then loses `evap × area` from the first water it holds.
- The rows at zero flow describe the dead storage as it fills. Each gives the surface area of the reach when it holds that volume and is not flowing. In the example the dead storage holds up to 150 ML, with 0.8 km2 of surface at 130 ML and 1.0 km2 when full.
- The rows above zero flow give the surface area when the reach flows at that rate. The dead storage is full whenever the reach flows, so these rows repeat the full dead storage volume (150 ML in the example). The last zero-flow row is both the full dead storage and the reach at zero flow, so its area is where the flow rows begin. The area does not jump when the reach starts to flow.

Area is interpolated linearly between rows. Above the last row the area stays at the last row's value.

**Rules for the table.** The model will not run unless these rules hold.

- The first row has zero flow and zero dead storage.
- Every value is a finite number and none is negative.
- Flow and dead storage volume never decrease down the table. Dead storage volumes at zero flow strictly increase, and so do flows above zero.
- Area never decreases down the table.
- Every row above zero flow has the same dead storage volume as the last zero-flow row.

A table with no dead storage is allowed. Give every row a dead storage volume of zero, with the first row's area as the area of the empty reach.

**Behaviour.**

- The loss each timestep is `evap × area`. With evaporation in mm and area in km2, that is a volume in ML.
- While the reach flows, the area comes from the flow rows, at the reference flow `qref`.
- The reach does not flow until its dead storage is full. Inflow fills the dead storage and covers the loss. Only water above the dead storage is routed downstream. The dead storage and the routing are solved as one balance each timestep. With `x = 0` that balance matches the description above. With `x > 0` the step on which the dead storage fills releases a little less than filling it first would, because the inflow also indexes the routing storage.
- When the reach is not flowing, the dead storage drains by evaporation alone, and the area comes from the zero-flow rows at the volume held.
- The loss can step on the timestep the reach starts to flow. Just below the threshold the area is the full pool's, and just above it is the flow row's at the reference flow. With `x = 0` there is no step. With `x = 1` it can be as large as `evap × (area at the inflow − area at zero flow)` on that one step.
- A reach starts the simulation with its dead storage full, so the first days of a run do not go to filling it. That starting water is not counted in the mass balance report.
- With `n_divs` greater than 1, the dead storage and area are shared equally between the divisions, so the table always describes the reach as a whole. The divisions fill one after another.

Reach losses work with every routing method: lag only, piecewise-linear and nonlinear Muskingum, for any `x`.

**Negative evaporation.** The `evap` input is meant to be evaporation. A negative value is net rain and passes through, so the reach gains water. The balance still closes, but this is not tested beyond modest negative values. A missing (NaN) evap counts as zero that timestep.

**Orders are not raised to cover the loss.** An order passes upstream through a routing node unchanged, so a user downstream of a reach with losses receives less than it ordered, by about the loss. See [How do routing nodes affect orders?](ordering.md#how-do-routing-nodes-affect-orders) for two ways to allow for this.

**Reach losses or a loss node?** Use reach losses when the loss is evaporation from a surface whose area changes with flow, or when the reach holds water after it stops flowing. For a loss that is only a function of flow, a [loss node](loss.md) is the simpler tool. A pool alone can also be written as a [storage node](storage.md) with a spill row at its full volume.

## References

None.
