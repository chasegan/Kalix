---
title: "Ordering"
---

# Ordering

## Overview

In regulated river systems, *river operators* use water infrastructure to control the flow of water. Irrigators, towns and other water users submit orders that state how much water they need. The operators then consider these requests and decide how to operate the infrastructure so that water arrives where and when it is needed. They release water from storages and weirs, and manage pumps and channels. They must account for travel time through the system, potential tributary inflows and transmission losses along the way.

Kalix’s ordering system simulates this process, so that a model can represent infrastructure operated to meet user demands. Demand nodes (e.g. users and flow requirement nodes) communicate their requirements to upstream infrastructure nodes (e.g. storages and offtakes). The infrastructure nodes respond by making releases and adjusting their operation.

### The ordering system

Kalix’s ordering system follows a heuristic, rules-based approach to ordering and operation. Some platforms offer network-optimised approaches instead. Imperfect anticipation of future inflows, losses and streamflow routing behaviour can lead to surpluses or shortfalls in water delivery, as occurs in real river systems.

Kalix’s simple ordering system works in the seven steps below. Steps 1-2 are done once, when the model is initialised. Steps 3-5 form the ***ordering phase*** and steps 6-7 form the ***flow phase***. Both phases are done every timestep.

1. Identifying ***regulated zones***

2. Estimating ***travel times*** to the nodes within those zones

3. Collecting ***orders*** reflecting user demands and other flow requirements

4. Adjusting orders according to ***expected losses and inflows***

5. ***Directing orders*** to appropriate infrastructure nodes

6. ***Simulating operation*** of infrastructure nodes to deliver orders

7. ***Simulating water flow*** through the model network

This system is similar, but not identical, to the ordering system in other modelling platforms such as IQQM and Source. The system has these key aspects:

- User nodes in regulated zones do not send orders by default. They must opt in to the ordering system with the `regulated = true` property.

- The travel time for each node in a regulated zone is an estimate of the streamflow routing lag between the supply and the node. The supply is typically a single storage, with caveats explained below. The travel time is assumed to be constant throughout the simulation, and is based on the streamflow lag at a typical flow rate `typical_regulated_flow = 100`.

- Orders can be manipulated using the minimum and maximum order nodes. Orders do not propagate outside the regulated zones.

The sections below explain the ordering system in detail.

#### Regulated zones

The area downstream of a storage outlet is a regulated zone. The storage node is the supply for the zone immediately below it. The zone extends downstream to the next storage that can act as a supply, or to the end of the system.

User nodes can supply other nodes through their supply outlets (`ds_2` to `ds_4`). The two kinds of user differ in what this does to the zone. The links below a [regulated user's](regulated-user.md#supply-outlets) supply outlets are part of the zone the user is in, with travel time counted from the same supply. The orders arriving on those links become part of the user's own order. An [unregulated user's](unregulated-user.md#supply-outlets) supply outlets start a new zone, with the user as its supply and travel time counted from the user. Its `ds_1` carries on whatever zone the river is in.

A zone also ends at a [field](field.md). A field's outlets carry surplus and returns back to the river. They are drains, not delivery paths, so the links leaving a field are not regulated. No order travels up them, and the travel time to the field is not part of the travel time to anything below it.

Where two regulated zones join at a confluence (a confluence node or another node), the reach downstream can be considered part of both zones. The storage of either zone may supply nodes below the confluence. The section on ***directing orders*** describes this in more detail.

#### Travel times

The travel time for each node in a regulated zone is an estimate of the streamflow routing lag between the supply storage and the node. The travel time is assumed to be constant throughout the whole simulation. It is based on the streamflow lag at a typical flow rate, which the modeller specifies at the routing nodes (e.g. `typical_regulated_flow = 100`).

For nodes in regulated zones below a junction, the travel time is based on the longest regulated branch. Below a confluence that names its `regulated` pathway(s), the travel time is based on the named branches alone, because those are the only branches an order travels up (see [Confluence](confluence.md)).

#### Adjusting orders according to expected inflows and losses

See [How orders propagate](#how-orders-propagate) below for worked examples.

User nodes in regulated zones with `regulated = true` place orders based on the demand value. If the travel time for the node is T=0, the node tries to extract its demand in the same timestep, when the flows are calculated. If the travel time for the node is T>0, the user does not try to extract that volume for another T timesteps.

User nodes outside regulated zones do not place orders. User nodes with `regulated = false` (the default) do not place orders.

Streamflow losses impede the delivery of regulated flows. To account for losses, orders are automatically increased as needed, based on the flow-loss relationship at the relevant loss nodes. Orders are increased in the same way for the flow that a splitter's table sends down its effluent.

Inflows are opportunities to satisfy demands without releasing all orders from the supplying storage(s). Inflows in regulated zones are evaluated during the ordering phase. If the travel time at the inflow node is T=0, the full inflow is assumed to be available this timestep and the orders are reduced accordingly. If T>0, the relevant inflow is the one that occurs after T timesteps. This value is not yet known, so the model uses a simple calculation to estimate how much inflow might be available:

```
assumed_inflow = current_inflow * recession_factor
```

The ordering system does not account for inflows on unregulated tributaries. They may contribute flows to the system, but they do not reduce the orders.

#### Directing orders

Orders propagate upstream, from users to the supply storage(s). A regulated user sends its own order plus whatever arrived from downstream. Its optional `order_factor` scales its own part on the way up (see [Regulated user](regulated-user.md#order-factor)).

Loss nodes and inflow nodes adjust the orders as discussed above.

At splitter nodes, the orders from both outlets are combined and sent upstream. The order on the main channel is first raised to cover the flow that the splitter's table sends down the effluent, in the same way that orders are raised through a loss node (see [Splitter](splitter.md#the-order-sent-upstream)).

When a node that is *not a confluence* has multiple incoming links (branches), the full order is sent up each regulated link. The modeller can then make flow-phase decisions about which branch meets the order. A naive configuration could result in both branches meeting the order. A modeller who wants more control over how the orders are apportioned up each branch should use a confluence node.

At confluence nodes, the orders are directed up regulated branches according to the harmony rule expression. If the upstream branches have different travel times (T1 > T2), orders designated for the shorter branch are delayed by DT = T1-T2, so that the ordered water arrives at the user node at the right time.

#### Simulating operation

Storage nodes operate their regulated outlets to satisfy orders.

Splitters deliver orders placed on their effluent (ds\_2) outlet. A splitter holds each effluent order for the travel time from the supply storage, then sends at least that volume down the effluent when the ordered water arrives. If the flow cannot meet the orders on both outlets, the effluent order is met first. See [Splitter](splitter.md#orders-on-the-effluent).

## How orders propagate

Nodes send **orders** upstream to request flows from operational infrastructure. Orders propagate from downstream to upstream every timestep in the **ordering phase**. The ordering phase finishes before the flow phase starts. Flows are calculated in the flow phase.

### A starting point

The model below has a **regulated\_user** node “0002\_user”, which orders water according to a timeseries. The **storage** node “0001\_dam” is upstream of the user and tries to satisfy the order.

<figure markdown class="kx-figure--plain">
![](../assets/docs-concepts-ordering/image.png)
<figcaption>A dam supplying a regulated user, with a gauge below.</figcaption>
</figure>

```ini
[node.0001_dam]
type = storage
loc = 0, 0
initial_volume = 2000
dimensions = 0, 0, 0, 0, 1, 10000, 0, 0, 1.1, 10001, 0, 10000, 1.2, 10002, 0, 10000
ds_1 = 0002_user

[node.0002_user]
type = regulated_user
loc = 0, 40
order = data.patterns_csv.by_name.pattern_1
ds_1 = 0003_gauge

[node.0003_gauge]
type = gauge
loc = 0, 80
```

The plot below shows the order (solid green), the storage downstream flow (dotted blue) and the storage volume changing over time (solid red). Look for the following in the plot:

- The order timeseries starts at 0, increases in steps to a maximum value of 300 ML/day, and then decreases again to 0.

- The resulting flow matches the order (0001\_dam.ds\_1 = 0002\_user.order).

- The storage volume falls from an initial value of 2000 ML to a final volume of 200 ML.

- The flow at the bottom is zero (orange line) because the user node diverts the flow released from the dam.

<figure markdown>
![](../assets/docs-concepts-ordering/image_1.png)
<figcaption>The dam release (dotted blue) matches the order (green); the gauge flow (orange) stays at zero.</figcaption>
</figure>

### How do orders propagate through losses?

The following model adds a **loss** node between the user and the storage. This loss node has a known flow-loss relationship (the table), which causes flows >200 ML/d to be partly lost. Orders that propagate through loss nodes are automatically adjusted to cover the losses.

<figure markdown class="kx-figure--plain">
![](../assets/docs-concepts-ordering/image_2.png)
<figcaption>The same system with a loss node between the dam and the user.</figcaption>
</figure>

```ini
[node.0001_dam]
type = storage
loc = 0, 0
initial_volume = 2000
dimensions = 0, 0, 0, 0, 1, 10000, 0, 0, 1.1, 10001, 0, 10000, 1.2, 10002, 0, 10000
ds_1 = 0004_loss

[node.0004_loss]
type = loss
loc = 0, 40
table = Flow [ML], Loss [ML], 
        0        , 0, 
        200      , 0, 
        400      , 150, 
        1000     , 150, 
ds_1 = 0002_user

[node.0002_user]
type = regulated_user
loc = 0, 80
order = data.patterns_csv.by_name.pattern_1
ds_1 = 0003_gauge

[node.0003_gauge]
type = gauge
loc = 0, 120
```

The loss node changes the results:

- Orders for 0, 100 and 200 ML/d are not adjusted because the loss is 0 in this range.

- Orders for 300 ML/d are increased to 450 ML/d as they propagate through the loss node, because an upstream flow of 450 ML/d is needed to deliver 300 ML/d below the loss node (450 - 150 = 300 ML/d). The storage release (dashed blue line) is now higher than the original order (green line). The extra flow equals the losses (the purple line).

- In this example the order adjustment can be calculated exactly, and the flow at the bottom of the system is still zero (orange line).

- The storage volume now drops more quickly. The storage becomes empty on Jan 11, so there is no water to release on Jan 12.

<figure markdown>
![](../assets/docs-concepts-ordering/image_3.png)
<figcaption>The 300 ML/d order is grossed up to a 450 ML/d release (dotted blue); the dam empties on 11 January.</figcaption>
</figure>

|  |  |
| --- | --- |
| **Note about 100% losses** |  |
| A loss relationship can lose 100% of additional flows above a certain point. The example on the right has no losses below 200ML/d, but then loses 100% of flow >200ML/d. In this case the ordering system caps upstream orders at 200ML/d. | `table = Flow [ML], Loss [ML],   0 , 0,   200 , 0,   400 , 200,  1000 , 800` |

### How do routing nodes affect orders?

Streamflow routing can delay flows, including flows intended to satisfy orders. **Regulated\_user** nodes that are separated from their supplying storage by routing postpone their demands (that is, their intention to divert water) to align with the estimated lag, which is based on the properties of the streamflow routing.

The model below has a **routing** node between the user and the storage. The routing node has approximately 3 days of lag (= 2 days of pwl storage routing + 1 day of pure lag).

<figure markdown class="kx-figure--plain">
![](../assets/docs-concepts-ordering/image_4.png)
<figcaption>The same system with a routing node between the dam and the user.</figcaption>
</figure>

```ini
[node.0001_dam]
type = storage
loc = 0, 0
initial_volume = 2000
dimensions = 0, 0, 0, 0, 1, 10000, 0, 0, 1.1, 10001, 0, 10000, 1.2, 10002, 0, 10000
ds_1 = 0005_routing

[node.0005_routing]
type = routing
loc = 0, 40
lag = 1
pwl = 0        , 2, 
      100      , 2, 
      200      , 2, 
      1000     , 2,
typical_regulated_flow = 200
ds_1 = 0002_user

[node.0002_user]
type = regulated_user
loc = 0, 80
order = data.patterns_csv.by_name.pattern_1
ds_1 = 0003_gauge

[node.0003_gauge]
type = gauge
loc = 0, 120
```

The regulated\_user node places the same orders (the same timeseries pattern). The routing node changes the results in two ways:

- The user postpones its demand (blue) by 3 days compared to the order timeseries (green). This is intended to give dam releases enough time to reach the user before the user tries to divert its demand.

<figure markdown>
![](../assets/docs-concepts-ordering/image_5.png)
<figcaption>The user's demand (blue) postponed three days behind its order (green).</figcaption>
</figure>

- Despite the allowance for the lag, the flows that reach the user node (red) do not match the postponed demand pattern (solid blue) exactly. Some of the flow arrives early and the peak of the demand is not met. The result is a shortfall between the intended diversion (solid blue) and the actual diversion (dashed blue). The shortfall occurs because the storage routing in this example is nontrivial and the simplistic demand-lagging method anticipates the routed flows imperfectly. This is not a bug. In some ways it reflects the practical difficulty of delivering water in a river system that contains nontrivial streamflow processes.

<figure markdown>
![](../assets/docs-concepts-ordering/image_6.png)
<figcaption>Routed flow at the user (red) against the postponed demand (blue): some flow arrives early and the peak is missed.</figcaption>
</figure>

One way to overcome shortfalls due to nontrivial streamflow processes is to apply an overorder factor to the order. Scaling up all the orders makes it more likely that there is enough water to meet the actual demand on any given day. An overorder factor comes at the cost of running the system less efficiently.

#### Reach losses

A routing node with [reach losses](routing.md#reach-losses-and-dead-storage) evaporates some of the water passing through it, but an order passes upstream through the node unchanged. The supply releases what was ordered and the user receives less, by about the loss. In a test with a constant order of 50 ML through a reach losing about 7 ML a day, the user received about 43 ML. There are two ways to allow for this:

- Put an [order\_control](order-control.md) node immediately upstream of the reach, and have it add the reach's loss from the previous timestep to the order passing through:

    ```ini
    [node.cover_reach_loss]
    type = order_control
    loc = 20, 20
    set_order = this.ds_1_order + node.my_reach.evap_vol[-1, 0.0]
    ds_1 = my_reach
    ```

    This follows the loss as it changes, and leaves the user's own order and demand untouched. In the same test the supply released 57.5 ML and the user received the full 50 ML. Because it uses yesterday's loss, deliveries run slightly short for a few days after the order changes.

- Set an `order_factor` on the user (see [Regulated user](regulated-user.md#order-factor)). This raises the order sent upstream without changing what the user wants to divert. It is a fixed proportion, so it suits a loss that is a steady fraction of the flow. In the same test `order_factor = 1.15` delivered the full 50 ML.

Adding the loss to the user's own `order` expression is not recommended. It raises the user's demand as well as its order, so the user diverts the extra water if it arrives.

Neither method allows for the water needed to refill the dead storage after a dry spell.

### How do orders propagate through inflow nodes?

Inflows may satisfy some or all of the order of a **regulated\_user**. Orders that propagate through inflow nodes with the parameter `expected_inflow` set are automatically adjusted (i.e. partially or wholly satisfied) by the expected inflow.

#### Case 1: Constant expected inflow

<figure markdown class="kx-figure--plain">
![](../assets/docs-concepts-ordering/image_7.png)
<figcaption>The same system with an inflow node between the dam and the user.</figcaption>
</figure>

```ini
[node.0001_dam]
type = storage
loc = 0, 0
initial_volume = 2000
dimensions = 0, 0, 0, 0, 1, 10000, 0, 0, 1.1, 10001, 0, 10000, 1.2, 10002, 0, 10000
ds_1 = 0006_inflow

[node.0006_inflow]
type = inflow
loc = 0, 40
inflow = 100
expected_inflow = 100
ds_1 = 0002_user

[node.0002_user]
type = regulated_user
loc = 0, 80
order = data.patterns_csv.by_name.pattern_1
ds_1 = 0003_gauge

[node.0003_gauge]
type = gauge
loc = 0, 120
```

The regulated\_user node places the same orders (the same timeseries pattern). Because of the inflow node (blue), the orders that propagate up from the user (green) and are satisfied by the dam (red) are 100 ML/d lower than in the case without the inflow node.

<figure markdown>
![](../assets/docs-concepts-ordering/image_8.png)
<figcaption>A constant 100 ML/d expected inflow (blue) cuts the dam release (red) to 100 ML/d below the user's order (green).</figcaption>
</figure>

#### Case 2: Recession factor

We now consider a case where the expected inflow is defined as a proportion of the (previous day’s) inflow. The following alternative definition of node 0006\_inflow uses the same timeseries pattern as the user node for demand.

```ini
[node.0006_inflow]
type = inflow
loc = 0, 40
inflow = data.patterns_csv.by_name.pattern_1
expected_inflow = 0.5*this.inflow[-1,0]
ds_1 = 0002_user
```

Here the expected inflow is set to a proportion of yesterday’s inflow, which produces the following relationship.

<figure markdown>
![](../assets/docs-concepts-ordering/image_9.png)
<figcaption>The user's order (green) and an expected inflow of half yesterday's inflow (blue).</figcaption>
</figure>

The inflow and demand patterns are identical here, so there is no demand shortfall on 1980-01-13 even though the expected inflow is larger than the actual inflow.

The volume that the dam must release then takes on the following saw-tooth shape (in red).

<figure markdown>
![](../assets/docs-concepts-ordering/image_10.png)
<figcaption>Actual inflow (orange), expected inflow (blue) and the saw-tooth dam release (red).</figcaption>
</figure>

<!--
### TODO

- Confluences
  - Regulated streams (2 at most)
  - Harmony fraction
  - Lag
  - Why use confluences over other nodes e.g. gauge

- Order constraint nodes
  - Min/max/set order

- Passive storages

- Real valued order lag (PWL etc) - caution re: what nodes will “collapse the wavefunction” as it were
-->
