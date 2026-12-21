---
title: "Confluence"
---

# Confluence

## Overview

The confluence node merges flow pathways. The node is otherwise passive.

```ini
[node.walker_confluence]
type = confluence
loc = 20, 30
regulated = river_arm            # orders go up the river arm, by name
ds_1 = my_other_node

[node.two_dam_junction]
type = confluence
loc = 40, 30
regulated = north_arm, south_arm # split: 70% of orders up the north arm
harmony_fraction = 0.7
ds_1 = another_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.walker_confluence]` |
| type (compulsory) | The node type, which is `confluence` for this node. Example: `type = confluence` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| regulated (optional) | The regulated ordering pathways, named by upstream node. This is the preferred form because it states the direction unambiguously. With one name, that branch is the only regulated pathway and all orders propagate up it immediately. With two names, `harmony_fraction` is the fraction of orders sent to the first listed. Example: `regulated = north_arm, south_arm` |
| harmony\_fraction (optional) | A dynamic expression giving the fraction of orders directed up the first `regulated` pathway. It is required with two `regulated` names. It is an error beside a single name, because one pathway takes everything, leaving nothing to split. Without `regulated` it keeps its legacy meaning, which is the fraction sent to the first regulated upstream link defined in the model file, with the complement sent to the second. That meaning depends on link order and is better stated with `regulated`. Example: `harmony_fraction = if(sim.month > 6, 1, 0)` |
| expected\_inflow (optional) | Expected inflow joining at this confluence, used to adjust orders [ML]. It reduces the order propagated upstream by this amount, as it does on an [inflow](inflow.md) node. A negative value is taken as no expected inflow. It is useful where an unregulated tributary or minor inflow joins at the confluence and is expected to help meet downstream demand. Example: `expected_inflow = 0.5 * this.dsflow[-1,0]` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A confluence node may have only 1 downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| harmony\_fraction | The harmony fraction value [proportion between 0 and 1] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Orders on the link ds\_1 [ML] |
| expected\_inflow | The value of the expected\_inflow expression [ML], used to reduce the order propagated upstream. |

## How the node works

- The node passes all inflows to the downstream node.

- Orders propagate as follows:
    - With one `regulated` name, every order propagates up the named branch immediately. There is no second pathway to synchronise with, so no lag buffering applies.
    - With two `regulated` names, or with none under the legacy link-order convention, the harmony\_fraction gives the proportion of orders directed up the first pathway. The complement goes up the second.
    - With neither `regulated` nor `harmony_fraction`, the confluence sends no orders upstream, because the model names no branch for them. The supplies upstream receive no order and release nothing for it, so an unintended case shows in the results. Up to version 0.4.5 this case behaved as `harmony_fraction = 0`, which sends every order to the second regulated branch. A model that relied on that should now set `harmony_fraction = 0` or, better, name the branch with `regulated`.
    - When the node splits orders and one upstream branch has a shorter lag time than the other, it delays the orders designated for the short branch by n timesteps (n = long\_branch\_lag - short\_branch\_lag). The water from both branches then arrives on the correct timestep to meet downstream orders.
    - Each `regulated` name must be one of the confluence's upstream nodes. Any other name is a load-time error.
    - A confluence directs orders up two branches at most. More than 2 regulated upstream links is an error when the model is initialised. Join the others at another node upstream.
    - If `expected_inflow` is set, the node subtracts it from the sum of downstream orders and propagates the remainder upstream, floored at zero. The [inflow](inflow.md) node's `expected_inflow` adjusts orders in the same way.

## References

There are none.
