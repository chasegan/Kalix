---
title: "Order_Control"
---

# Order_Control

## Overview

The order\_control node changes the orders at a point in the network. It can set the orders, which replaces their values, or apply a minimum or a maximum to them. Each is given as a dynamic expression.

```ini
[node.fish_passage_demand]
type = order_control
loc = 20, 30
min_order = if(sim.month >= 6 && sim.month <= 8, 50, 0)
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.walker_confluence]` |
| type (compulsory) | The node type, which is `order_control` for this node. Example: `type = gauge` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| min\_order (optional) | A dynamic expression for the minimum order at this point in the network. Example: `min_order = data.file_csv.by_index.1` |
| max\_order (optional) | A dynamic expression for the maximum order at this point in the network. Example: `max_order = data.file_csv.by_index.1` |
| set\_order (optional) | A dynamic expression for the order at this point in the network. It replaces the order value. Example: `set_order = data.file_csv.by_index.1` |
| delay\_order\_steps (optional) | The number of timesteps by which the node delays downstream orders. This is an advanced feature. It lets the modeller delay orders by hand on a regulated pathway where they would otherwise deliver too early. Example: `delay_order_steps = 2` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. An order\_control node may have only one downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Orders on the ds\_1 link [ML] |
| min\_order | Value of the min\_order property [ML] |
| max\_order | Value of the max\_order property [ML] |
| set\_order | Value of the set\_order property [ML] |
| order | The order sent upstream [ML] |
| order\_due | The order previously sent which is due this timestep [ML] |

## How the node works

If the modeller has specified `set_order`, the node orders this value this timestep regardless of the downstream orders. The node then does nothing else.

Otherwise, if the modeller has specified `delay_order_steps`, the node delays the downstream orders by this many timesteps. It then applies the bounds given by `min_order` and `max_order`. A minimum order is useful for environmental demands and other non-consumptive demands. A maximum order is useful for operational constraints in the regulated network.

## References

None.

## Changelog

The node was named “Order\_Constraint” up to Kalix v0.3.2.
