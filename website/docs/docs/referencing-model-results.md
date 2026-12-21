---
title: "Referencing Model Results"
---

# Referencing model results

### Overview

Dynamic expressions in other parts of the model can reference model results, which reflect the system state, through the `node.*` namespace.

### Reference syntax

Node outputs follow this pattern:

```
node.<node_name>.<output_variable>
```

For example, this references the `dsflow` output of node `catchment`:

```
node.catchment.dsflow
```

### ‘This’ syntax

The ‘this’ syntax refers to outputs of the current node. It can be more convenient than the fully qualified name.

For example, an unregulated user may have a pump capacity that is a function of its own upstream flow, `this.uflow`:

```
pump = if(this.usflow > 100, 10, 0)
```

### Common output variables

All node outputs can be referenced in this way. This table lists some common outputs.

| Variable | Description |
| --- | --- |
| `usflow` | Upstream flow (flow entering the node) |
| `dsflow` | Downstream flow. It is the total down the node's outlets. See [Outlets](conventions.md#outlets) |
| `ds_1` | Downstream flow on link 1. On a node with one outlet this equals `dsflow` |
| `inflow` | Inflow to the node |
| `volume` | Storage volume |
| `loss` | Losses, such as seepage and evaporation |

### Using node references

Any dynamic expression can reference another node’s output:

```
[node.catchment]
loc = 0, 0
type = gr4j
rain = data.climate_csv.by_name.rainfall
evap = data.climate_csv.by_name.evap

[node.other_catchment]
loc = 0, 10
type = inflow
inflow = node.catchment.dsflow

[node.user]
loc = 0, 20
type = user
demand = 0.1 * node.other_catchment.inflow
```

### Temporal offset for node outputs

The offset syntax reads a value from a previous timestep:

```
node.<name>.<output>[offset, default_value]
```

Node references support only negative offsets (past values). Forward lookups are not allowed because future values have not been computed yet. The same holds for everything else the run computes, namely `var.*`, `acc.*` and `ras.*` references.

Some examples follow:

```
# Yesterday's downstream flow (default to 0 if at simulation start)
node.catchment.dsflow[-1, 0.0]

# Storage volume from 7 days ago
node.reservoir.volume[-7, 1000.0]

# Calculate daily change in storage
node.reservoir.volume - node.reservoir.volume[-1, 0.0]

# Conditional based on previous flow
if(node.catchment.dsflow > node.catchment.dsflow[-1, 0.0], 1, 0)
```

### Static node properties

Some node properties are fixed for the whole simulation. Each holds the value
declared in the `[node.*]` section, not one computed at each
timestep. They read the same way, as `node.<name>.<property>`:

| Property | Node types | Description |
| --- | --- | --- |
| `area` | GR4J, GR4JSG, Sacramento, AWBM, SURM | Catchment area [km2] |
| `x` | Routing | Inflow bias used by the storage routing solver |
| `typical_regulated_flow` | Routing | Representative regulated flow [ML] used to estimate travel time through the reach for order propagation (see [Ordering](ordering.md)) |
| `initial_volume` | Storage | Initial storage volume [ML] |
| `order_factor` | Regulated user | Declared factor applied to the node's order as it is sent upstream |
| `area` | Field | Declared field area [km2], which irrigation rules read as `this.area` |
| `efficiency` | Field | Declared share of supplied water that reaches the soil, read as `this.efficiency` |

```
[node.my_catchment]
type = gr4j
area = 250
...

[node.pump]
type = unregulated_user
# Scale demand by catchment area elsewhere in the model
demand = 0.05 * node.my_catchment.area
```

The value never changes during a run, so there is no history to look back
into. These do not support the [offset syntax](#temporal-offset-for-node-outputs)
above, and neither does [`const.*`](constants.md). They can
be listed directly in [`[outputs]`](model-outputs.md) like any other result.
The recorded series repeats the declared value at every timestep.

### Name handling

Node references are case-insensitive. `node.My_Catchment.dsflow` and `node.my_catchment.dsflow` are equivalent.

Node names are not sanitised. A name may contain only letters, digits and underscores (see [Node names](conventions.md#node-names)), so every node can be referenced as written.

A reference to a node, output or var that does not exist is an error when the engine loads the model, with or without an offset. The engine refuses a typo such as `node.catchment.dsflw[-1, 0.0]` with an error that names the reference. The expression does not read the default value for the whole run.
