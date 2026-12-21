---
title: "Unregulated_User"
---

# Unregulated_User

## Overview

The unregulated\_user node represents a water user whose access is opportunistic. The user diverts water, subject to licence conditions, to meet its demand. A shortfall occurs when the demand cannot be fully met.

```ini
[node.water_harvester]
type = unregulated_user
loc = 20, 30
pump = 20
demand = data.extendeddataset.by_name.unrestricted_demand
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.urban_user]` |
| type (compulsory) | The node type, which is `unregulated_user` for this node. `type = user` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| demand (optional) | Demand data [ML]. Example: `demand = data.extendeddataset.by_name.urban_demand` |
| pump (optional) | Use this to limit the water the user can divert each timestep. Example: `pump = 86.4` |
| flow\_threshold (optional) | Use this to leave a given flow in the river. It can set the flow conditions that an unregulated licence may carry. Example: `flow_threshold = 100.0` |
| annual\_cap (optional) | Use this to set an annual diversion limit. Specify the cap volume (ML) and the month in which the annual cap resets. Example: `annual_cap = 2250, 7` |
| demand\_carryover (optional) | Turns demand carryover on or off. It is off by default. Set it to `true` to carry unmet demand over to the following timestep. Example: `demand_carryover = true` To reset the carryover each year, also specify the reset month. Example: `demand_carryover = true, 7` |
| accounts (optional) | Names of the [accounts](accounts.md) this user draws on, comma-separated in order of use, or a [combination](accounts.md#combining-accounts) of them with `|`, `&` and parentheses. Availability is capped at what the accounts make available, and diversions are debited from them. An [allocation system](allocation-systems.md) can thus constrain the user. Examples: `accounts = harvest_licence`; `accounts = harvest_licence & daily_limit` |
| ds\_1 (optional) | Name of the downstream node on the river. This property defines a downstream link, which carries the water the user does not divert. Example: `ds_1 = my_other_node` |
| ds\_2, ds\_3, ds\_4 (optional) | Supply outlets. The node on a supply outlet places its orders with this user. The user diverts that water and sends it down the outlet. `ds_2` also carries the water the user diverts for itself. See [Supply outlets](#supply-outlets). Example: `ds_2 = my_field` |

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML], the total down all outlets |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| ds\_2, ds\_3, ds\_4 | Flow sent down the supply outlet [ML]. On `ds_2` this includes the user's own take. It is recorded only for an outlet that has a link |
| ds\_2\_order (and 3, 4) | The order arriving on the supply outlet today [ML] |
| order | Zero (0) for unregulated users |
| order\_due | Zero (0) for unregulated users |
| demand | Demand at this node [ML] |
| diversion | Diverted volume [ML]. This is the whole metered take, including what is sent down supply outlets |
| pump | Pump capacity value [ML], which may vary due to functions |
| flow\_threshold | Flow threshold value [ML], which may vary due to functions |
| demand\_carryover | Total demand carried over to the next timestep [ML] |

## How the node works

Demands and diversions must be positive. The user node diverts flow to meet its demand.

#### Pump capacity

The pump capacity limits the flow available for diversion.

`available=min(usflow,pump capacity)`

#### Flow threshold

`available=max(usflow−threshold,0)`

#### Annual cap

The annual cap limits diversions each year. Diversion accounting starts on the first timestep of the specified month.

#### Demand carryover

If demand carryover is on, the user carries unmet demand forward to the next timestep. If a reset month is specified, the carryover resets to 0 at the start of the first timestep of that calendar month each year.

#### Accounts

If the node lists `accounts`, the combined account balance further caps
availability. Each diversion is debited from the accounts in the order listed.
An [allocation system](allocation-systems.md) can thus govern opportunistic
take, for example through an account credited only on flow events. See
[`[acc.*]`](accounts.md).

Where an account has a [debit factor](accounts.md#debit-factor), the diversion
available from it is its balance over the factor.

```
diversion available = balance / debit_factor
```

The account is debited the diversion times the factor.

When `accounts` is a [combination](accounts.md#combining-accounts),
availability is what the combination makes available of the balances. Here `|`
sums its sides and `&` takes the least. The diversion is debited left to right
through `|` and in full from every side of `&`, the supply outlets' share
included.

#### Diversion

`diversion=min(usflow,demand)`

`ds_1=usflow−diversion`

#### Supply outlets

An unregulated user can supply water to other nodes through its supply outlets, `ds_2`, `ds_3` and `ds_4`. The usual case is a [field](field.md). The field does not pump from the river itself, and the user supplies it through the user's pump, flow threshold, annual cap and accounts.

```ini
[node.farm_pump]
type = unregulated_user
loc = 20, 30
demand = 0
pump = 86.4
flow_threshold = 200
ds_1 = river_below
ds_2 = paddock

[node.paddock]
type = field
loc = 30, 40
order = 5
ds_1 = river_below
```

The node on a supply outlet places its orders with the user. The user is the supply at the top of that node's regulated zone, in the way a storage is for the reach below it:

- The user adds the orders arriving on the supply outlets to its demand on the step they arrive. It diverts them and sends them down the outlets on that same step. The `demand` result stays the user's own demand.
- Travel time for the nodes on a supply outlet is counted from the user. With routing between the user and the node below, that node orders ahead by that travel time, and the water the user diverts today reaches it as the order falls due. This holds wherever the user sits, including inside a storage's regulated zone. The supply outlet starts a new zone, while `ds_1` continues the river's zone.
- An unregulated user places no orders upstream, and that includes the orders from its supply outlets. It takes what the river is carrying, within its limits. If the river cannot supply an order, the order is not met.

When the user cannot divert everything that is wanted, the supply outlets are served first, `ds_2` then `ds_3` then `ds_4`, and the user's own demand takes what is left.

Everything that limits or meters the take applies to the whole diversion, the supply outlets' share included. This covers `flow_threshold`, `pump`, `annual_cap`, the accounts' balance and the debit to the accounts. It is the user's water. Water that the node below returns to the river is not credited back.

Orders on the supply outlets take no part in `demand_carryover`, which carries over the user's own unmet demand alone. A node that orders to meet a deficit, as a field does, orders that deficit again the next day. Carrying it over as well would deliver it twice.

#### The user's own take

The water the user diverts for itself goes down `ds_2` when `ds_2` has a link. This is the take that meets its `demand`. It is added to the order due on `ds_2`, so `ds_2` carries both. To keep the two apart, put the node that orders on `ds_3`. Link `ds_2` to a node that orders nothing, such as a [gauge](gauge.md), to carry the user's take on into the model:

```ini
[node.farm_pump]
type = unregulated_user
loc = 20, 30
demand = 20
ds_1 = river_below
ds_2 = farm_gauge
```

The node on `ds_2` did not order the user's own take. A [storage](storage.md) there that holds a `target_level` orders up to its target without counting it. It then rises past the target by the user's own take on every step.

If `ds_2` has no link, the user's own take leaves the model at the user. It goes down no outlet, so it is not part of `dsflow` and there is no `ds_2` result. `ds_3` and `ds_4` carry only what was ordered on them.

For the mass balance, the water sent down an outlet is still in the model, on that link. With a link on `ds_2` the whole diversion stays in the model, and `dsflow = usflow`. The user's mass balance is then zero when `ds_1` has a link too. Without a link on `ds_2`, the user's own take leaves the model at the user. That take is `diversion − ds_3 − ds_4`. In both cases `usflow = ds_1 + diversion`. If `ds_1` has no link, the water there leaves the model at the user as well.

## References

None.
