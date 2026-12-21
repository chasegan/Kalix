---
title: "Loss"
---

# Loss

## Overview

The loss node loses flow according to a flow-loss relationship.

```ini
[node.high_flow_loss]
type = loss
loc = 20, 30
table = 0, 0,
        1000, 0,
        2000, 500,
        1e8, 1e7
ds_1 = node_below_loss
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.high_flow_loss]` |
| type (compulsory) | The node type, which is `loss` for this node. Example: `type = loss` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| table (optional) | Loss table. Its two columns are upstream flow and loss, laid out across lines in any way (see [Tables](conventions.md#tables)). If it is omitted, the node loses nothing (see [The loss table](#the-loss-table)). Example: `table = 0, 0, 1000, 0, 2000, 500, 1e8, 1e7` |
| loss\_rate (optional) | Loss rate override. It is a data reference, a constant or a [dynamic expression](dynamic-expressions.md). When it is set, the node takes the loss from this value each timestep and not from the loss table. The value is clamped between 0 and the upstream flow. A table that is also present is ignored for computing loss but still shapes ordering. See [The order sent upstream](#the-order-sent-upstream). Example: `loss_rate = data.losses.reach_3` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A loss node may have only one downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Total downstream flow (=ds\_1) [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Orders on the link ds\_1 [ML] |
| loss | Amount of water lost at this node [ML] |
| loss\_rate | The evaluated `loss_rate` expression before clamping [ML]. All values are missing when no `loss_rate` property is set. |

## How the node works

The node finds the attempted loss by interpolating the loss table against the upstream flow. When the `loss_rate` property is set, it evaluates that expression instead. The loss taken is the attempted loss clamped between 0 and the upstream flow. The remainder continues to ds\_1.

`loss=f(usflow)` (table) or `loss=loss_rate` (override)

`ds1=usflow−loss`

A routing node can also lose water along its reach, as evaporation from a water surface whose area changes with flow. See [Reach losses and dead storage](routing.md#reach-losses-and-dead-storage). Use a loss node when the loss belongs at a point, or should scale with flow through a table.

### The loss table

The table gives the loss at each upstream flow. The node interpolates the loss between two rows. Above the last row it extends the last segment.

A table must follow these rules. A table that breaks one stops the run with an error naming the node.

- The first row is at an upstream flow of zero.
- No value is negative.
- The loss never exceeds the upstream flow.
- Neither column falls from one row to the next.
- The loss rises no faster than the upstream flow.

The table is optional. A node without one loses nothing. A table of one row can only be `0, 0`, and it also loses nothing.

The node ignores a row that repeats the row before it.

The optimiser can tune the slope of each segment of the table. See [Optimisable parameters](optimisable-parameters.md#loss-and-splitter-nodes-type-loss-type-splitter).

### The order sent upstream

In a regulated zone (see [Ordering](ordering.md)) the node below may place an order on ds\_1. The loss node raises that order to cover its loss. It sends upstream the smallest upstream flow that leaves the ordered flow on ds\_1 after the loss:

`upstream order=g(ds_1_order)`

Here `g(x)` is the smallest upstream flow for which `usflow−f(usflow)` reaches `x`.

Take a table that loses 10% of the upstream flow, and an order of 100 ML on ds\_1. The node orders 111.1 ML. When it arrives, the node loses 11.1 ML and ds\_1 receives 100 ML.

Some tables lose all additional flow over part of their range, as the table below does between 100 and 200 ML.

```ini
table = 0,   0,
        100, 0,
        200, 100,
        300, 150
```

Any upstream flow from 100 to 200 ML leaves 100 ML on ds\_1. An order of 100 ML is sent upstream as 100 ML, the smallest flow that meets it. An order of 125 ML is sent upstream as 250 ML.

If the last segment of the table loses all additional flow, the flow on ds\_1 cannot exceed its value at the start of that segment. The node caps an order above that value at the start of the segment, because any further release would be lost.

A segment loses all additional flow when the flow left on ds\_1 is the same at both of its ends. Two such flows count as the same when they differ only by floating-point rounding. The table `0, 0, 36.1, 8.3, 83.4, 55.6` leaves 27.8 ML at both of its last two rows, although `83.4 − 55.6` evaluates to 27.800000000000004.

The node translates upstream orders through the loss table even when `loss_rate` is set. A `loss_rate` expression overrides how much water is lost, but ordering cannot read an expression's future value. Supply a representative table alongside `loss_rate` if downstream orders should account for expected losses. With no table, the order sent upstream includes no loss.

## References

None.
