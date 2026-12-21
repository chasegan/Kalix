---
title: "Allocation systems"
---

# Allocation systems

## Overview

In most managed river systems, the right to water is separate from the water itself. A ***water access entitlement*** is an ongoing right to a share of the water that becomes available. A ***water allocation*** is the volume made available against that entitlement in a given season. An ***allocation system*** is the set of rules that determines and distributes the available water. Each entitlement has an ***account***, which is credited when an allocation is made and debited when water is taken.

The rest of a water sharing plan, however elaborate, is detail added to that crediting and debiting.

## The named systems

Australian practice recognises several families of allocation system.

- ***Annual allocation.*** Available water is assessed and announced as a percentage of entitlement, credited to accounts, and topped up if further inflows arrive. At the end of the water year, unused credits are forfeited and the pool is redistributed.

- ***Annual allocation with carryover.*** This is annual allocation, except that at year end each account is reduced to a *carryover limit*, not zero. Variants add evaporation deductions on carried-over water, spill-forfeiture rules, or a second uncapped account that holds the excess (Victoria's *spillable water accounts*).

- ***Continuous accounting.*** There is no end-of-year event. Account caps and use limits apply at all times, and old and new water are indistinguishable.

- ***Capacity sharing.*** Each user holds a share of the storage, not of its releases: a fraction of its capacity and a fraction of its inflows. Each user bears a share of the losses and chooses when to store and when to release. Nothing is announced, because there is nothing to announce. Queensland's *continuous sharing* schemes (St George, MacIntyre Brook) are the pragmatic operating implementation.

- ***Opportunity systems.*** An unregulated river has no public storage, so the allocation is the right to pump if and when flows occur. Commence-to-pump and cease-to-pump thresholds, daily and annual volumetric limits, and event announcements govern that right.

## A continuum of systems

These families are usually presented as distinct products. They are better understood as points on a continuum. One ordering is by when allocated water may be used, from must-use-this-year to no time constraint. The other is by how individually storage access is defined, from pooled and manager-mediated to fully individualised.

Real systems mix mechanisms. The interstate sharing of the River Murray is nominally "continuous accounting", but it is three mechanisms at once.

- Capacity sharing. Each state owns half of the storages and inflows, and one state's surplus spills internally to the other.
- Continuous accounting. State accounts reconcile only when a share fills.
- Annual accounting. South Australia has a fixed annual entitlement, and the loss reserve is reset annually.

The overall system is assembled from self-contained mechanisms.

## The common dials

Every volumetric allocation system, reduced to its mechanics, has the same small set of dials.

| Dial | Typical settings |
|---|---|
| Credit policy | announced allocation from a resource assessment; share of inflow capped by share of storage; flow-event opportunity |
| Account cap | 100% of entitlement; 150% of entitlement; a capacity share |
| Use limits | annual caps; rolling multi-year caps |
| Events | end-of-year reset or reduce-to-carryover; spill forfeiture; internal spills; reconciliation |
| Loss treatment | socialised into reserves; attributed to balances; fixed delivery factors |
| Reserves & priorities | drought reserves and high-priority classes filled first, which are themselves accounts with their own rules |

Every named system is a configuration of these dials. Each of the dozens of real-world variants across jurisdictions renegotiates a few settings, usually under drought pressure.

## Kalix's approach

Kalix therefore builds the dials, not the named systems. Accounts, credit and debit policies, limits, triggered events and resource assessments are small, orthogonal components. Annual accounting, continuous accounting and capacity sharing are configurations of them. So is the next system a water manager invents, including one that extends, merges or falls between today's systems. A model should support water policy, not determine which policies can be expressed.

Three commitments follow from Kalix's broader philosophy.

- ***Authored, not selected.*** Assessments, thresholds and triggers are written as expressions and tables in the model file, where they are legible and can be version-controlled. The model file reads like the water sharing plan.

- ***Auditable.*** Every credit, debit, forfeiture and announcement is a recordable series. A modeller or an entitlement holder can replay the accounting and check it line by line.

- ***Fast.*** To assess an allocation policy, a modeller simulates whole-of-system reliability over century-scale climate sequences, across ensembles of options. A fast engine makes that assessment a loop, not a project.

<a id="how"></a>

## How it works

Those dials are two model components and a property on the water users.

- [`[acc.*]`](accounts.md) sections define the accounts. A group of accounts is declared as a small table with a name and an account size per row. An account is a ledger that holds a balance and has no behaviour of its own.

- [`[ras.*]`](ras.md) sections define the resource allocation systems. Each section is one rule: *on this trigger, do this action, to these account groups*. The actions credit, debit, reset or announce. The triggers are calendar boundaries or authored conditions. Read together, the `[ras.*]` sections are the water sharing plan.

- [`accounts =`](accounts.md#referencing-accounts-from-nodes) is a property of a user node. A [regulated](regulated-user.md) or [unregulated](unregulated-user.md) user lists the accounts it draws on. Its take is limited by the balance and debited from it.

Only a `[ras.*]` action or a user's take changes an account balance, so "what can touch this water?" is always answered in one place.

### Annual allocation

An announced annual allocation scheme assesses the resource, announces a percentage of entitlement, credits it, and resets at year end. It takes two `[ras.*]` sections over one account group.

```ini
[acc.entitlements]
accounts = name,  size,
           smith, 150,
           jones, 420,

# storage volume -> announced % of entitlement
[table.alloc_curve]
values = Volume [ML], Percent,
         0          , 0,
         120000     , 100,

[ras.reset]                              # start of the water year: wipe last year
targets = acc.entitlements
trigger = start_water_year(7)
action  = reset_allocation

[ras.announce]                           # then announce this year against the resource
targets = acc.entitlements
trigger = start_water_year(7)
action  = allocate(table.alloc_curve(node.dam.volume[-1, 0]))
```

The percentage comes from an authored assessment. Here it is a lookup over storage volume, but it could be storage plus minimum inflows, a share of reliable inflows, or any expression. An account's **allocation** is the water credited to it this year, whether held or already used. A user that draws its balance down therefore does not reduce its allocation, and re-announcing the same percentage does nothing. An announcement never lowers an allocation.

**Priority tiers**, such as a high-priority town supply filled before medium-priority irrigators, are more `[ras.*]` sections. They use one `allocate` per class, each with its own curve, and run in file order. **Reserves** are ordinary accounts credited by their own rule. At year end, [`reduce_to`](ras.md#actions) can hold a plain balance to a **carryover limit** instead of zeroing it.

### Sharing a volume

Where the resource is shared and not announced, as in capacity sharing or a loss borne by the holders, one [`distribute`](ras.md#distribute) section shares a volume across a group. Inflow is shared in proportion to account size, and a loss in proportion to balance. An account that fills or empties takes what it can, and the rest goes to the others. A full account's share thus spills to its neighbours, as in the St George scheme. What no account can hold is recorded, not lost.

For the full grammar, see [`[acc.*]`](accounts.md) and [`[ras.*]`](ras.md).

## Further reading

- Barma Water Resources et al. (2011), *Water allocation systems: exploring opportunities for reform*, Waterlines Report No 65, National Water Commission, Canberra.
- Hughes, N. & Goesch, T. (2009), *Capacity sharing in the St George and MacIntyre Brook irrigation schemes in southern Queensland*, ABARE research report 09.12, Canberra.
