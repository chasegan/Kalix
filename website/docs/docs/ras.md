---
title: "[ras.*]"
---

# [ras.*]

A `[ras.*]` section is a **resource allocation system**. It is a named rule that
does one thing, on one trigger, to the [accounts](accounts.md) of one or more
groups. Together the `[ras.*]` sections are the water sharing plan. Every credit,
debit, reset and announcement is authored here, in the model file. Nothing else
moves a balance except a water user's take.

```ini
[ras.annual_reset]
targets = acc.entitlements
trigger = start_water_year(7)
action  = reset_allocation

[ras.announce]
targets = acc.entitlements
trigger = start_water_year(7)
action  = allocate(table.alloc_curve(node.paradise_dam.volume[-1, 0]))
```

Each section has three properties: **to whom, when and what**.

## Anatomy

| Property | Meaning |
| --- | --- |
| `targets` | One or more comma-separated [account group](accounts.md) references (`acc.<group>`). The action applies to every account in those groups. |
| `trigger` | When the action fires. See [Triggers](#triggers). |
| `action` | What the action does. See [Actions](#actions). |

RAS sections run **at the top of every timestep**, before the ordering and flow
phases, so a user's orders and takes use the day's announcements. When several
sections fire on the same day they run in **file order**. File order expresses
priority tiers and reset-then-announce sequences. A section may sit anywhere in
the file: above the nodes, below them or beside the ones it concerns. File order
matters only among the `[ras.*]` sections.

## Triggers

A trigger is either a **calendar keyword** or a **[dynamic
expression](dynamic-expressions.md)**:

| Trigger | Fires |
| --- | --- |
| `every_step` | Every timestep. |
| `start_month` | First timestep of each month. |
| `start_year` | First timestep of each calendar year. |
| `start_water_year(m)` | First timestep of month `m` (1–12) each year. `m` may be a literal or a `const.*` reference. A constant is read at the start of each run. |
| *any expression* | Every timestep the expression is non-zero. NaN counts as non-zero, so a trigger that evaluates to NaN fires. Guard a possibly-missing value with `infill(x, 0)`. |

Expression triggers are **level-semantic**. The action applies on every step
the condition holds, not once on the rising edge. Thus "while the dam
spills, forfeit 5%" is a daily debit for each day of the spill. Because a RAS
runs before the flow phase, reading a value computed later in the step (a node
output, a var) needs the previous-step offset, as in
`node.dam.spill[-1, 0] > 0`. The exception is
[`phase = ras` var blocks](vars.md). They share the top-of-step slot with the
RAS sections, interleaved in file order, so an assessment written above a
section reads bare. For example, a var assesses daily and a section credits
monthly with `allocate(var.assessment.aa)`.

## Actions <a name="actions"></a>

**Stencilled actions** apply to each target account independently. Arguments are
expressions, evaluated once per firing:

| Action | Effect |
| --- | --- |
| `set_full` | Balance → account size. |
| `set_empty` | Balance → 0. |
| `set(x)` | Balance → `x` (clamped to `[0, size]`). |
| `set_fraction(x)` | Balance → `x` × size. |
| `credit(x)` | Add `x`. |
| `credit_fraction(x)` | Add `x` × the account's own size (negative `x` debits). One section can then serve accounts of different sizes. |
| `debit(x)` | Subtract `x`. |
| `roll_cap(n)` | Roll an n-period cap. The action banks the closing period's debits and credits back the debits expiring out of the window (those from n periods ago). Fired at a water-year trigger, this is a rolling cap over n consecutive water years (Source's "Moving Water Year" usage limit). `roll_cap(1)` behaves as an annual cap. |
| `scale(x)` | Multiply the balance by `x`. |
| `reduce_to(x)` | Lower the balance to `x` if it is above (a carryover limit). |

Every action writes only to its **targets**. To find what can touch an
account, read the sections that name it. A rule that moves value
between paired accounts uses [`self.pair`](#self) and always writes the target
side.

### Per-account arguments — `self` <a name="self"></a>

An expression may read the target account's own live state through `self`, but
only inside an action argument. The engine then evaluates the argument
**per target account**, so one section can apply a per-account rule to a whole
group:

```ini
[ras.co_limit]
targets = acc.entitlements
trigger = start_water_year(7)
action  = set(min(self.balance, table.co_limit(self.size)))

[ras.event_topup]
targets = acc.entitlements
trigger = node.gauge1.dsflow[-1, 0] > 500
action  = credit(clamp(80, 0, self.size - self.balance))   # per-account headroom
```

| Field | Reads |
| --- | --- |
| `self.balance` | The account's live balance at this point in the RAS sequence. |
| `self.size` | The account's size. |
| `self.allocation` | The account's [allocation](accounts.md) (balance + use since the last reset). |
| `self.pair.balance` / `.size` / `.allocation` | The same three fields of the account's [`pair`](accounts.md#pair), from either end of the pairing. Every target account must be paired. |

Several verbs are `self` sugar: `set_full` is `set(self.size)`,
`credit_fraction(x)` is `credit(x * self.size)` and `reduce_to(x)` is
`set(min(self.balance, x))`. The named verbs stay because they carry the
audit trail. The verb says what changes and the expression says by how much.
Writes never happen inside an expression.

`self` has three rules:

- `self` is rejected everywhere else (node properties, triggers, `[var.*]`
  definitions, `[fn]` bodies). Write it directly in the action text.
- `self` has no history, so offsets (`self.balance[-1, 0]`) are errors.
- `allocate` never takes `self`, because an announcement is one percentage for
  the whole group.

Without any `self` reference, arguments keep their evaluate-once-per-firing
semantics.

The end-of-water-year **carryover recipe** is three composable
sections in file order. They grant the pools from their paired entitlements,
write off on the conditions the plan names, and reset the entitlements:

```ini
[ras.co_grant]
targets = acc.pools                       # pool size = the carryover cap
trigger = start_water_year(7)
action  = set(fn.grant() * 0.9 * self.pair.balance)   # fn.grant(): 0 in a denial year

[ras.co_writeoff_spill]
targets = acc.pools
trigger = node.dam1.level[-1, 0] >= const.fsl
action  = set_empty

[ras.ent_reset]
targets = acc.entitlements
trigger = start_water_year(7)
action  = reset_allocation                # after the grant, in file order
```

A zero grant sets the pool to zero, which is a write-off and not a skip.
`set()` clamps at the pool's size, so the cap needs no extra clause.

**Announcement actions** implement announced allocation:

| Action | Effect |
| --- | --- |
| `allocate(pct)` | Raise each account's [allocation](accounts.md) to `pct`% of its size, never lowering it. `pct` is a percentage (0–100; above 100 is allowed). |
| `reset_allocation` | Start a new allocation period. Balance and use-to-date both return to zero. |

See [Allocation systems](allocation-systems.md#how) for how `allocate` and
`reset_allocation` combine into a working announced-allocation scheme, including
priority tiers and resource assessment.

<a name="distribute"></a>The **`distribute` action** places one volume across
the target accounts:

| Action | Effect |
| --- | --- |
| `distribute(x, by_size)` | Share `x` across the target accounts in proportion to their sizes. |
| `distribute(x, by_balance)` | Share `x` in proportion to their balances as they stood before the action. |

A positive `x` credits and a negative `x` debits. No balance leaves
`[0, size]` by this action. An account that fills or empties takes what it
can, and the rest is shared among the others by the same weights until the
volume is placed or no account has room. What finds no room is recorded as
[`ras.<name>.undistributed`](#series). An account with no weight (a zero size,
or a zero balance under `by_balance`) takes no share.
`x` is one volume for the whole pool, evaluated once per firing, so like
`allocate` it never takes `self`. Where `targets` names several groups, their
accounts form one pool.

The two idioms are new resource shared by entitlement and a loss shared by
holding:

```ini
[ras.share_inflow]
targets = acc.stgeorge
trigger = every_step
action  = distribute(node.beardmore.usflow[-1, 0], by_size)

[ras.share_evap]
targets = acc.stgeorge
trigger = every_step
action  = distribute(-node.beardmore.evap_vol[-1, 0], by_balance)
```

A distributed debit is policy, not use. Like `debit(x)`, it moves the balance
and leaves `debits` and `use` alone, so the allocation falls with the balance.
A standing `allocate` that fires again after a distributed loss tops the loss
back up, because an announcement only ever raises an allocation. Share a loss
across announced accounts only where the plan says the holder bears the loss.

## Recordable series

<a name="series"></a>

| Series | Meaning |
| --- | --- |
| `ras.<name>.fired` | 1 on steps the trigger fired, else 0. |
| `ras.<name>.pct` | The percentage an `allocate` action last announced (carried forward between firings). |
| `ras.<name>.amount` | The volume a `distribute` action was asked to share this step. It is 0 on steps the action did not fire. |
| `ras.<name>.undistributed` | The part of that volume that found no room because every target was full, or empty, or had no weight. It is signed like `amount`, so `amount − undistributed` is what landed. It is 0 on steps the action did not fire. |

All four are opt-in through [`[outputs]`](model-outputs.md), like any recorder.

## Rules

- Each section has exactly one `trigger` and one `action`. Related steps are
  consecutive sections. There is no second ordering rule inside a section.
- `allocate` takes a single target group.
- `distribute` pools every account its targets name, and takes one volume.
- Everything a RAS reads is an ordinary expression, so any resource assessment
  (storage volume, minimum inflows, a lookup curve, reserve balances) is
  authored, not built in.
