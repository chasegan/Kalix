---
title: "Regulated_User"
---

# Regulated_User

## At a glance…

The regulated\_user node represents a water user with the ability to place orders. The user orders in anticipation of demands, and subsequently diverts water from the network to satisfy those demands. If the demand cannot be fully satisfied, this is called a shortfall.

```ini
[node.urban_user]
type = regulated_user
loc = 20, 30
order = data.extendeddataset.by_name.urban_demand
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of node declaration. This says we are creating a node, and also defines the name of the node. Node naming conventions are discussed at . Example: `[node.urban_user]` |
| type (compulsory) | The node type, which is “user” in this case. `type = user` |
| loc (compulsory) | The location of the node in cartesian coordinates.  Example: `loc = 20, 30` |
| order (optional) | This property specifies how much the regulated user will order [ML] each timestep. In regulated systems with nonzero travel times, the demand will be lagged to give enough time for the water to arrive.  Example: `order = data.extendeddataset.by_name.urban_demand` |
| pump (optional) | Use this to limit the amount of water the user can extract each timestep. Example: `pump = 86.4` |
| opportunistic\_demand (optional) | Demand for water above the arriving order, evaluated at flow time — for access that is announced on conditions rather than ordered ahead, such as off-allocation. The opportunistic take is supplied from whatever availability the regulated delivery leaves behind, shares the pump limit, and is debited to the same accounts. Example: `opportunistic_demand = if(fn.oa_open(), 309.5, 0)` |
| accounts (optional) | Names of the [accounts](accounts.md) this user draws on, comma-separated in order of use, or a [combination](accounts.md#combining-accounts) of them with `|`, `&` and parentheses. Orders are capped by what the accounts make available less the orders already en route, and deliveries are debited from them, so an [allocation system](allocation-systems.md) can constrain the user. See [Accounts](#accounts). Examples: `accounts = smith_carryover, smith_annual`; `accounts = (smith_carryover | smith_annual) & valley_cap` |
| order\_accounts (optional) | Names of order-authorisation accounts (debit-on-order), comma-separated in order of use. They extend the order cap beyond what the regular `accounts` can cover, and the excess portion of each approved order is debited from them immediately at order time. They are invisible to the flow phase. See "Order accounts" below. Example: `order_accounts = wy_bridge` |
| order\_factor (optional) | Factor applied to this node's order as it is sent upstream. The network sees `order_factor × order`, while `order`, `order_due` and the delivery are unchanged. A number; default 1. See [Order factor](#order-factor). Example: `order_factor = 1.1` |
| ds\_1 (optional) | Name of the downstream node on the river. This property defines a downstream link: what the user does not divert flows down it.  Example: `ds_1 = my_other_node` |
| ds\_2, ds\_3, ds\_4 (optional) | Supply outlets. The node on a supply outlet places its orders with this user, and the user diverts that water and sends it down the outlet. `ds_2` also carries the water the user diverts for itself. See [Supply outlets](#supply-outlets). Example: `ds_2 = my_field` |

## Results associated with this node

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML], the total down all outlets |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| ds\_2, ds\_3, ds\_4 | Flow sent down the supply outlet [ML]. On `ds_2` this includes the user's own take. It is recorded only for an outlet that has a link |
| ds\_2\_order (and 3, 4) | The order arriving on the supply outlet today, as it arrived [ML] |
| ds\_2\_order\_due (and 3, 4) | The order accepted from the supply outlet earlier, which is due to be delivered today [ML] |
| order | The order placed today [ML] |
| order\_due | The order previously placed, which is due to be delivered today [ML] |
| demand | The demand that falls due today: the `order` expression as evaluated when today's order was placed, before the accounts capped it [ML]. This is what the user plans to divert. It is the same as `order_due` unless the user has `accounts` |
| diversion | Diverted volume [ML] — the sum of the regulated and opportunistic takes. This is the whole metered take, including what is sent down supply outlets |
| diversion\_regulated | The part of the diversion that delivers the arriving order [ML] |
| diversion\_opportunistic | The part of the diversion taken under opportunistic\_demand [ML] |
| opportunistic\_demand | Today's opportunistic\_demand value [ML] (zero when the property is not set) |
| pump | Pump capacity value [ML] which may vary due to functions |
| order\_factor | The declared `order_factor` (a static property; 1 when not set) |

## How the node works

Demands and diversions must be positive. The user node extract flows to meet the demand as specified in the user node.

#### Pump capacity

Flow available for diversion is limited by the specified pump capacity.

`available=min(usflow,pump capacity)`

#### Diversion

`diversion=min(usflow,demand)`

`ds_1=usflow−diversion`

#### Opportunistic demand

`opportunistic_demand` lets the user extract water it did not order, when its
expression says access is open — the pattern behind off-allocation and other
announced surplus-access schemes. It is evaluated during the flow phase (order
time is too early: the announcement typically depends on today's flows), so the
expression can be gated on flow conditions, e.g.
`if(fn.oa_open(), 309.5, 0)`.

The arriving order has first claim on availability; the opportunistic take is
supplied from what remains:

`diversion_opportunistic = min(opportunistic_demand, available − diversion_regulated)`

Both takes share the pump limit, and both are debited to the node's accounts —
with the regulated delivery drawing on the balance first. The two parts are
recorded separately (`diversion_regulated`, `diversion_opportunistic`) so a
resource assessment can count regulated usage only.

#### Order factor

`order_factor` scales the order the node sends up the network without changing
the order it places. With `order_factor = 1.1`, the upstream node receives
`downstream orders + 1.1 × order`; the node's own `order` and `order_due`
outputs, the account cap and debits, and the delivery at flow time all use the
order as placed, so the extra water ordered passes downstream. Use it for a
deliberate margin — transmission losses the loss tables do not describe, or an
operating rule that orders ahead of demand. Orders arriving from downstream
pass through unscaled.

#### Accounts

If the node lists `accounts`, its order is capped at order time by the combined
account balance, and each delivery is debited from the accounts in the order
listed (the first is drawn down before the second). This is how an
[allocation system](allocation-systems.md) limits the user: a low announced
allocation means a low balance, which caps ordering. See [`[acc.*]`](accounts.md).

Where there is travel time between the supply and the user, the orders of the
last few steps are still on their way, and the balance has not yet paid for
them. The user allows for this: each accepted order is **committed** to the
accounts until it falls due, and the cap on a new order is the balance less
what is committed:

`order ≤ Σ max(0, balance − committed)`, over the accounts listed

With a [debit factor](accounts.md#debit-factor), each term is divided by the
account's factor.

The commitment is a forecast of the diversion to come; the corresponding debit
is the volume diverted on the step the order falls due. At the start of the
next timestep the whole order leaves the commitment, whether or not it was
delivered, and water that was not diverted is still in the balance to be
ordered again. In a shortfall, the user is not debited for water it could not
divert, and it loses only the time spent waiting for that water.

Commitments live with the accounts, so two users drawing on the same account
see each other's orders. `acc.<name>.committed` records every order still
outstanding as the step's ordering begins. A RAS action that lowers the balance
does not change the committed volume, so new orders wait until the committed
orders are released, on the step after each falls due.

The forecast limits what the user *orders*, not what it *takes*. The user plans
to divert its whole demand when the water arrives, not just the part it could
order: `demand` is the `order` expression of that day, uncapped, and `order_due`
is the order it placed. If on the day the water is there, from a tributary or an
order placed by another user, and the balance is there too, from a credit that
has since landed, the user takes up to its demand. The take is always capped by
the balance of the day. The same holds for a [supply outlet](#supply-outlets):
the delivery down it is planned at the order as it arrived, and `ds_2_order_due`
is the part the user could order. One consequence: when users share an account,
the one upstream diverts first and may take water released for an order placed
downstream.

Where an account has a [debit factor](accounts.md#debit-factor), the factor
applies at each of three moments:

- **Order:** the cap counts each account's uncommitted balance over its
  factor, as above. That is the water the user can order, not the volume in
  the balance.
- **Commit:** an accepted order is committed as the order times the factor,
  so `committed` is in the units of the account balance.
- **Delivery:** the delivery is capped by what the account can supply, and is
  debited from the account balance as the delivery times the factor.

    ```
    delivery available = balance / debit_factor
    ```

When `accounts` is a [combination](accounts.md#combining-accounts), the same
three moments follow it. The order cap is what the combination makes available
of the uncommitted balances: `|` sums its sides and `&` takes the least. The
accepted order is committed left to right through `|` and to every side of
`&`. Where `order_accounts` authorise an order beyond what the combination can
cover, the part a side of the outermost `&`, or the whole line, could not cover
is committed to its first account, as the plain list commits it to the first
account listed. The delivery is capped by what the combination makes available
of the balances of the day and debited the same way, the opportunistic take and
the supply outlets' share included. A cap shared under `&` by several users
carries every one of their commitments, so it can cap an order while its
balance is still positive.

#### Order accounts

`order_accounts` lists additional accounts that authorise ordering without
supplying water — debit-on-order semantics. The contract:

- The order cap becomes `min(order, Σaccounts + Σorder_accounts)`. Each term
  in the sums is the water that account makes available, after its debit
  factor (i.e. divided by it).
- Only the **excess** of the approved order over what the regular `accounts`
  can still cover (balance less orders en route) is debited from the
  `order_accounts`, walked in list order, at order time. Orders within the
  regular balance never touch them.
- They are **invisible to the flow phase**: they never extend the delivery
  cap, are never debited by takes, and are not refunded when an
  authorised order goes undelivered.

Order accounts have two intended uses. The first is an *order bridge*. At an
accounting boundary (e.g. the last days of a water year), orders for delivery
after the reset are otherwise capped by the dying period's drained balance.
Crediting a small shared bridge account just before the boundary, and
`set_empty`-ing it at the reset before deliveries arrive, lets users keep
ordering against the balance they are about to receive. They never take water
against it. The bridge limits itself, because it cannot authorise more ordering
in total than its size over its debit factor. A shared pool is drawn in node
execution order (the order phase runs downstream to upstream), so size it for
the sum of its users' needs.

The second is a *pure order-debit scheme*. With `accounts` empty and only
`order_accounts` listed, the user is debited when it orders and never when it
takes. Some supply schemes use this "you ordered it, you own it" accounting.

With a [debit factor](accounts.md#debit-factor), an order account can authorise
up to its balance over its factor, in water. The part of the excess it
authorises is debited from its balance as that part times the factor.

#### Supply outlets

A regulated user can supply water to other nodes through its supply outlets, `ds_2`, `ds_3` and `ds_4`. The usual case is a [field](field.md): the field does not pump from the river itself, it is supplied by the user, through the user's pump and accounts.

```ini
[node.farm_pump]
type = regulated_user
loc = 20, 30
order = 0
pump = 86.4
accounts = farm_licence
ds_1 = river_below
ds_2 = paddock

[node.paddock]
type = field
loc = 30, 40
order = 5
ds_1 = river_below
```

The node on a supply outlet places its orders with the user, and they become the user's order:

- The orders arriving on the supply outlets are added to the user's own `order`. The total is capped by the user's accounts, where it has them, and scaled by `order_factor`, and that is the order the network sees: `order_factor × (order + ds_2_order + ds_3_order + ds_4_order)`. The `order` result stays the user's own order.
- The user holds each accepted order for its own travel time, as it does its own (`ds_2_order_due`). When the ordered water reaches the user it diverts it and sends it down the outlet. If there is routing between the user and the node below, that node's travel time is longer than the user's by that much, and the water arrives there on the step its order falls due.
- The links below a supply outlet are part of the same regulated zone as the user, with travel time counted from the same supply. So an on-farm [storage](storage.md) on a supply outlet, holding a `target_level`, orders through the user too: `user.ds_2 → storage → field` fills the storage from the river and supplies the field from the storage, with no more written than that.

When the user cannot divert everything that is due — the flow is short, or the pump capacity or the account balance limits the take — the supply outlets are served first, `ds_2` then `ds_3` then `ds_4`, and the user's own order takes what is left. The same order applies when the accounts cap the order as it is placed. `opportunistic_demand` is the user's own, and is served last.

Everything that limits or meters the take applies to the whole diversion, the supply outlets' share included: `pump`, the accounts' balance, and the debit to the accounts. It is the user's water. Water that the node below returns to the river is not credited back.

#### The user's own take goes down ds_2

The water the user diverts for itself goes down `ds_2`, when `ds_2` has a link. This is the take that meets its `order` and its `opportunistic_demand`. It is added to the order due on `ds_2`, so `ds_2` carries both. To keep the two apart, put the node that orders on `ds_3`. Link `ds_2` to a node that orders nothing, such as a [gauge](gauge.md), to carry the user's take on into the model:

```ini
[node.farm_pump]
type = regulated_user
loc = 20, 30
order = 20
ds_1 = river_below
ds_2 = farm_gauge
```

The node on `ds_2` did not order the user's own take. A [storage](storage.md) there that holds a `target_level` orders up to its target without counting it. It then rises past the target by the user's own take on every step.

If `ds_2` has no link, the user's own take leaves the model at the user. It goes down no outlet, so it is not part of `dsflow` and there is no `ds_2` result. `ds_3` and `ds_4` carry only what was ordered on them.

For the mass balance, the water sent down an outlet is still in the model, on that link. With a link on `ds_2` the whole diversion stays in the model, and `dsflow = usflow`. The user's mass balance is then zero when `ds_1` has a link too. Without a link on `ds_2`, the user's own take leaves the model at the user. That take is `diversion − ds_3 − ds_4`. In both cases `usflow = ds_1 + diversion`. If `ds_1` has no link, the water there leaves the model at the user as well.

## References

None.
