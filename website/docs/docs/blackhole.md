---
title: "Blackhole"
---

# Blackhole

## Overview

The blackhole node represents a total sink. Any incoming flow is lost and the downstream flow is always zero. Use it to end the network at its end-of-system points. The node is optional. Water that reaches a `ds_1` with no link leaves the model there, and the mass-balance report counts it against that node.

```ini
[node.my_blackhole]
type = blackhole
loc = 20, 30
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.my_blackhole]` |
| type (compulsory) | The node type, which is `blackhole` for this node. Example: `type = blackhole` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A blackhole node may have only 1 downstream link. Example: `ds_1 = my_other_node` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |

## How the node works

The node loses all incoming flow.

`dsflow=0`

## References

There are none.
