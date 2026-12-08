---
title: "Loss"
---

# Loss

## At a glance…

The loss node loses flow based on a provided flow-loss relationship.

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
| [node.?] (compulsory) | Start of node declaration. This says we are creating a node, and also defines the name of the node. Node naming conventions are discussed at . Example: `[node.high_flow_loss]` |
| type (compulsory) | The node type, which is “loss” in this case. `type = loss` |
| loc (compulsory) | The location of the node in cartesian coordinates.  Example: `loc = 20, 30` |
| table (optional) | Loss table: a two-column table of upstream flow and loss, laid out across lines however you like (see [Tables](conventions.md#tables)). If omitted, the node loses nothing (see [The loss table](#the-loss-table)). Example: `table = 0, 0, 1000, 0, 2000, 500, 1e8, 1e7` |
| loss\_rate (optional) | Loss rate override: a data reference, constant, or [dynamic expression](dynamic-expressions.md). When set, the loss is taken from this value each timestep instead of the loss table (the table, if also present, is ignored for computing loss but still shapes ordering — see below). The value is clamped between 0 and the upstream flow. Example: `loss_rate = data.losses.reach_3` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. Inflow nodes may only have 1 downstream link.  Example: `ds_1 = my_other_node` |

## Results associated with this node

| Result | Description |
| --- | --- |
| dsflow | Total downstream flow (=ds\_1) [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Orders on the link ds\_1 [ML] |
| loss | Amount of water lost at this node [ML] |
| loss\_rate | The evaluated `loss_rate` expression (before clamping) [ML]. All missing values when no `loss_rate` property is set. |

## How the node works

The attempted loss is determined by interpolating the provided loss table against the upstream flow — or, when the `loss_rate` property is set, by evaluating that expression instead. The loss actually taken is the attempted loss clamped between 0 and the upstream flow, and the remainder continues to ds\_1.

`loss=f(usflow)` (table) or `loss=loss_rate` (override)

`ds1=usflow−loss`

A routing node can also lose water along its reach, as evaporation from a water surface whose area changes with flow: see [Reach losses and dead storage](routing.md#reach-losses-and-dead-storage). A loss node is the choice when the loss belongs at a point, or should scale with flow through a table.

### The loss table

The table gives the loss at each upstream flow. Between two rows the loss is interpolated. Above the last row, the last segment is extended.

A table must follow these rules. A table that breaks one stops the run with an error naming the node.

- The first row is at an upstream flow of zero.
- No value is negative.
- The loss never exceeds the upstream flow.
- Neither column falls from one row to the next.
- The loss rises no faster than the upstream flow.

The table is optional. A node without one loses nothing. A table of one row can only be `0, 0`, and it also loses nothing.

A row that repeats the row before it is ignored.

The optimiser can tune the slope of each segment of the table. See [Optimisable parameters](optimisable-parameters.md#loss-and-splitter-nodes-type-loss-type-splitter).

### The order sent upstream

In a regulated zone (see [Ordering](ordering.md)) the node below may place an order on ds\_1. The loss node raises that order to cover its loss. It sends upstream the smallest upstream flow that leaves the ordered flow on ds\_1 after the loss:

`upstream order=g(ds_1_order)`

where `g(x)` is the smallest upstream flow for which `usflow−f(usflow)` reaches `x`.

Take a table that loses 10% of the upstream flow, and an order of 100 ML on ds\_1. The node orders 111.1 ML. When it arrives the node loses 11.1 ML, and ds\_1 receives 100 ML.

Some tables lose all additional flow over part of their range, as the table below does between 100 and 200 ML.

```ini
table = 0,   0,
        100, 0,
        200, 100,
        300, 150
```

Any upstream flow from 100 to 200 ML leaves 100 ML on ds\_1. An order of 100 ML is sent upstream as 100 ML, the smallest flow that meets it. An order of 125 ML is sent upstream as 250 ML.

If the last segment of the table loses all additional flow, no upstream flow can deliver more on ds\_1 than the start of that segment does. An order above that is capped at the start of the segment, because releasing more would only be lost.

A segment loses all additional flow when the flow left on ds\_1 is the same at both of its ends. Two such flows count as the same when they differ only by floating-point rounding. The table `0, 0, 36.1, 8.3, 83.4, 55.6` leaves 27.8 ML at both of its last two rows, although `83.4 − 55.6` evaluates to 27.800000000000004.

Upstream orders are translated through the loss table even when `loss_rate` is set. A `loss_rate` expression overrides how much water is lost, but ordering cannot foresee the value of an expression. Supply a representative table alongside `loss_rate` if downstream orders should account for expected losses. With no table, ordering assumes zero loss.

## References

None.
