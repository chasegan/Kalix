---
title: "Inflow"
---

# Inflow

## Overview

The inflow node represents an inflow to the system. The inflow can vary in time, so it can represent a natural inflow, such as from a catchment, or an inflow from another system. An inflow node adds water and never takes it.

```ini
[node.my_inflow_node]
type = inflow
loc = 20, 30
inflow = data.allflows_csv.by_name.little_river_inflow
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.my_inflow_node]` |
| type (compulsory) | The node type, which is `inflow` for this node. Example: `type = inflow` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| inflow (optional) | Inflow data [ML]. A negative value adds no water. No link carries a value that is not a number. Example: `inflow = data.allflows_csv.by_name.little_river_inflow` |
| expected\_inflow (optional) | Expected inflow used to adjust orders [ML]. A negative value is taken as no expected inflow. Example: `expected_inflow = 0.5 * this.inflow[-1,0]` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. An inflow node may have only one downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| inflow | The value of the inflow expression [ML]. It is the lateral flow only, and excludes flow from upstream nodes. A negative value is recorded as it was given, and adds no water. |
| expected\_inflow | The value of the expected\_inflow expression [ML]. It reduces the required upstream flow when orders are adjusted. A negative value is recorded as it was given, and reduces nothing. |

## How the node works

The inflow node adds the inflow given by the `inflow` property to the system. The downstream flow is therefore:

`dsflow=usflow+inflow`

A negative inflow adds no water, so on that timestep the downstream flow equals the upstream flow.

## References

None.
