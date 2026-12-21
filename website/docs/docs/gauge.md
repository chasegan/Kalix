---
title: "Gauge"
---

# Gauge

## Overview

The gauge node is a reporting point. The node is otherwise passive.

```ini
[node.gs120001]
type = gauge
loc = 20, 30
reference_flow = data.my_file_csv.by_index.0
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.walker_confluence]` |
| type (compulsory) | The node type, which is `gauge` for this node. Example: `type = gauge` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| reference\_flow (optional) | An expression giving reference flow values, against which the node compares the flows entering the gauge. The “delta” result records the values of delta (= upstream flow - reference flow). A reference flow value may be missing (nan), which gives a missing (nan) value for delta in that timestep. Example: `reference_flow = data.file_csv.by_index.1` |
| force\_flow (optional) | An expression giving flow values to be forced at the node. The node forces the flow after the reference flow comparison. A negative value is treated as zero. A value that is not a number leaves the flow unforced on that timestep. Example: `force_flow = data.file_csv.by_index.1` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A gauge node may have only one downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| reference\_flow | Reference flow for comparison [ML] |
| delta | Difference between upstream flow and the reference flow (i.e. delta = upstream flow - reference flow) [ML]. If the reference flow is nan, delta is also nan. |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| force\_flow | The value of the force\_flow expression [ML]. The downstream flow equals it, unless it is negative or not a number. A negative value is recorded as it was given, and the downstream flow is zero. |

## How the node works

If the “force\_flow” property is used, the node sets the downstream flow equal to its value. A negative value sets the downstream flow to zero. The node does not force the flow on a timestep where the value is not a number. Otherwise, the node passes all inflows to the downstream node.

## References

None.
