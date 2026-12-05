---
title: "Referencing Model Results"
---

# Referencing Model Results

### Overview

Model results (reflecting the system state) can be referenced within dynamic expressions in other parts of the model using the `node.*` namespace.

### Reference Syntax

Node outputs follow this pattern:

```
node.<node_name>.<output_variable>
```

**Example:** A node named `catchment` with output `dsflow`:

```
node.catchment.dsflow
```

### ‘This’ Syntax

When referring to outputs of the current node, the ‘this’ syntax offers can be more convenient than giving the fully qualified name every time:

**Example:** An unregulated user may have a pump-capacity which is a function of its own upstream flow, `this.uflow`:

```
pump = if(this.usflow > 100, 10, 0)
```

### Common Output Variables

All node outputs are accessible in this way. Some common ones are:

| Variable | Description |
| --- | --- |
| `usflow` | Upstream flow (flow entering the node) |
| `dsflow` | Downstream flow: the total down the node's outlets. See [Outlets](conventions.md#outlets) |
| `ds_1` | Downstream flow on link 1. On a node with one outlet this equals `dsflow` |
| `inflow` | Inflow to the node |
| `volume` | Storage volume |
| `loss` | Losses (e.g., seepage, evaporation) |

### Using Node References

Reference another node’s output in any dynamic expression:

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

### Temporal Offset for Node Outputs

You can access previous timestep values using offset syntax:

```
node.<name>.<output>[offset, default_value]
```

**Important:** Only **negative offsets** (past values) are supported for node references. Forward lookups are not allowed because future values haven’t been computed yet. The same holds for everything else the run computes: `var.*`, `acc.*` and `ras.*` references.

**Examples:**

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

### Static Node Properties

A handful of node properties are fixed for the whole simulation — the value
declared in the `[node.*]` section itself, not something computed at each
timestep. They read the same way, as `node.<name>.<property>`:

| Property | Node types | Description |
| --- | --- | --- |
| `area` | GR4J, GR4JSG, Sacramento, AWBM, SURM | Catchment area [km2] |
| `x` | Routing | Inflow bias used by the storage routing solver |
| `typical_regulated_flow` | Routing | Representative regulated flow [ML] used to estimate travel time through the reach for order propagation (see [Ordering](ordering.md)) |
| `initial_volume` | Storage | Initial storage volume [ML] |
| `order_factor` | Regulated user | Factor applied to the node's order as it is sent upstream — the declared value |
| `area` | Field | Field area [km2] — the declared value, read by irrigation rules as `this.area` |
| `efficiency` | Field | Share of supplied water that reaches the soil — the declared value, read as `this.efficiency` |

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

Because the value never changes during a run, these don't support the
[offset syntax](#temporal-offset-for-node-outputs) above — there is no history
to look back into, the same restriction as [`const.*`](constants.md). They can
be listed directly in [`[outputs]`](model-outputs.md) like any other result;
the recorded series simply repeats the declared value at every timestep.

### Name Handling

Node references are **case-insensitive**: `node.My_Catchment.dsflow` and `node.my_catchment.dsflow` are equivalent.

Node names are not sanitised. A name may only contain letters, digits and underscores (see [Node Names](conventions.md#node-names)), so every node can be referenced as written.

A reference to a node, output or var that doesn't exist is an error when the engine loads the model, with or without an offset. A typo such as `node.catchment.dsflw[-1, 0.0]` is refused, naming the reference, rather than reading the default value for the whole run.
