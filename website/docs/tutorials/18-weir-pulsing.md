---
title: "Tutorial 18 — Weir pulsing"
---

# Tutorial 18 — Weir pulsing

This is Tutorial 18 of the Kalix tutorial series. You will build a small regulated system in which a dam supplies a downstream re-regulating weir. An intuitive ordering rule drives the weir into sustained oscillation. You will diagnose the cause, stabilise the weir, then make the routing more realistic and fix the harder problem this creates. It takes about 30 minutes.

## The model

The seven-node model has four variants:

1. `weir1_lag_naive.ini` has simple lag routing and an intuitive ordering rule. It pulses.

2. `weir2_lag_stable.ini` is the same system with an order-up-to rule. It is stable.

3. `weir3_pwl.ini` replaces the pure lag with storage routing. The pulsing comes back.

4. `weir4_pwl_stable.ini` has a reach-aware rule that restores stability.

The tutorial also introduces an idea from operations, which is that water already ordered need not be ordered again.

<figure markdown>
![](../assets/tutorials-18-weir-pulsing/pulsing-hero.png)
<figcaption>Weir volume, naive rule (Weir1, blue) and reach-aware rule (Weir4, orange), December 1990 to October 1991. Weir4 does not pulse.</figcaption>
</figure>

## Prerequisites

- For the Kalix software and the tutorial files, refer to [Tutorial 1 — Your first model](01-first-model.md).

- Complete Tutorial 2 or know its concepts. The rules in this tutorial are [program-block expressions](02-expressions.md).

- Skim the [Ordering](../docs/ordering.md) and [Order_Control](../docs/order-control.md) pages, because this tutorial relies on both.

- Download the `018/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/018).

## The system

```
018/
├── data/
│   ├── inflows.csv          ← dam inflows, 1990–1999
│   └── orders.csv           ← downstream orders arriving at the weir
└── models/
    ├── weir1_lag_naive.ini
    ├── weir2_lag_stable.ini
    ├── weir3_pwl.ini
    └── weir4_pwl_stable.ini
```

The seven nodes sit in a line. An inflow feeds a large dam (`002_dam`, about 100 GL). Releases travel down a routed reach (`003_routing`, two days of lag) to a small re-regulating weir (`005_weir`). Downstream orders arrive at the weir from `006_demand`. The weir re-regulates the flow by holding a working volume and releasing each day's orders on time.

Two numbers from the weir's `dimensions` table define its operating envelope:

- The target volume is 510 ML, which operators aim to hold.

- The minimum operating level is 486 ML (`ds_1_outlet = 275.0`). Below this the outlet cannot draw and deliveries fail.

That leaves a working cushion of 24 ML, while daily orders run up to 235 ML. The weir cannot meet orders from its own storage, so every day someone must decide how much to order from the dam. The `order_control` node `004_weir_orders` holds that decision, which must be made two days before the water arrives.

## Step 1 — The intuitive rule

Open `models/weir1_lag_naive.ini` and look at `004_weir_orders`:

```ini
[node.004_weir_orders]
type = order_control
loc = 0, 120
set_order = {
      release_today = node.005_weir.ds_1_order;
      correction = 510 - node.005_weir.volume[-1, 510];
      max(0, release_today + correction)
    }
ds_1 = 005_weir
```

The rule replaces today's release and steers back toward the target. If the weir ended yesterday below 510 it orders extra, and if above it orders less. Most people's first rule looks like this. It reads like a thermostat, so it looks sound.

## Step 2 — The pulsing

```bash
cd 018/models
kalix simulate weir1_lag_naive.ini -o results1.csv
```

Plot `node.005_weir.volume` and `node.004_weir_orders.set_order` for October–November 1994, when downstream demand is nearly constant at 9.9 ML/day:

<figure markdown>
![](../assets/tutorials-18-weir-pulsing/pulsing-limit-cycle.png)
<figcaption>Weir volume (blue) and orders (orange), September to December 1994. Orders swing from 0 to about 30 ML/day on an 11-day cycle.</figcaption>
</figure>

The demand is flat, yet the weir cycles between about 490 and 546 ML, and the orders swing from 0 to 30 and back with an eleven-day period. This is weir pulsing, a self-sustained oscillation created by the rule. The pulsing is more than cosmetic. Over the full ten years the weir fails to meet orders on 711 days, for a total shortfall of about 23,000 ML.

Travel time causes the pulsing. Suppose the weir dips 30 ML below target on Monday. The rule orders +30, and that water arrives on Wednesday. On Tuesday the weir is still low, so the rule orders +30 again. On Wednesday morning it is still low, and it orders +30 a third time. The three corrections then land on consecutive days and the weir overshoots to about 60 ML above target. The rule swings the other way and orders nothing. The weir drifts down, crosses the target and dips below, and the cycle repeats. The rule keeps correcting a deficit that is already fixed, because the fix has not yet arrived.

## Step 3 — The order-up-to rule

The cure is for the rule to subtract its earlier orders. Open `models/weir2_lag_stable.ini`:

```ini
set_order = {
      target = 510;
      v_yesterday = node.005_weir.volume[-1, 510];
      release_today = node.005_weir.ds_1_order;
      release_forecast = moving_max(node.005_weir.ds_1_order, 5, 0);
      in_transit = this.set_order[-1, 0] + this.set_order[-2, 0];
      max(0, target - v_yesterday + release_today + 2 * release_forecast - in_transit)
    }
```

Read it as a mass balance projected two days ahead. The rule orders whatever brings the weir back to target when today's order arrives.

- `target - v_yesterday` is the starting deficit (or surplus).

- `release_today + 2 * release_forecast` is everything the weir will release before today's order lands: today's known orders plus two future days estimated from the recent peak (`moving_max` over 5 days). The forecast is deliberately a little conservative. Over-ordered water is not lost, because it sits in the weir and is netted off tomorrow's order by the next term.

- `- in_transit` is the fix. It subtracts the orders placed yesterday and the day before, which are already in transit. The naive rule lacks this term.

Run the model:

```bash
kalix simulate weir2_lag_stable.ini -o results2.csv
```

<figure markdown>
![](../assets/tutorials-18-weir-pulsing/stable-comparison.png)
<figcaption>Orders under the naive rule (Weir1, orange) and the order-up-to rule (Weir2, green), July to December 1994. Weir2 does not pulse.</figcaption>
</figure>

The limit cycle is gone, and flat demand now gives a flat weir. Across the decade, shortfall drops from about 23,000 ML to about 1,900 ML. The remainder comes from demand spikes larger than anything in the previous five days, which no backward-looking forecast can anticipate.

## Step 4 — Make the routing realistic

A real reach stretches water as well as delaying it, and low flows travel slower than high flows. Open `models/weir3_pwl.ini`. It is `weir2` with one change at the routing node:

```ini
[node.003_routing]
type = routing
loc = 0, 80
lag = 2
typical_regulated_flow = 100
pwl = 0,5, 30,3, 50,2.7, 100,0.2, 200,0.05, 500,0.01, 1000,0, 2000,0
ds_1 = 004_weir_orders
```

The `pwl` table adds piecewise-linear storage routing on top of the two-day lag. At 100 ML/day the extra travel time is negligible (0.2 days), but a flow of 30 ML/day takes an extra three days to pass through the reach. Run the model and plot the weir volume for May 1990, when the irrigation season starts:

<figure markdown>
![](../assets/tutorials-18-weir-pulsing/pwl-ramp-failure.png)
<figcaption>Weir3 as demand ramps up. The reach absorbs the orders, the weir sits at its minimum for six days and shortfall (red) reaches about 36 ML/day.</figcaption>
</figure>

As demand ramps from 10 to 70 ML/day the rule orders correctly, but the weir falls to its minimum operating level and stays there for six days. Deliveries fall short by up to 36 ML/day. Shortfall over the decade triples to about 6,000 ML. The order-up-to rule still orders as designed, but something takes part of the water it orders.

## Step 5 — Storage in the reach

A reach with storage routing holds water as well as carrying it, and the volume held depends on flow. In Kalix the steady-state volume in the reach is the integral of the travel-time curve:

| flow (ML/d) | 0 | 30 | 50 | 100 | 200 |
| --- | --- | --- | --- | --- | --- |
| reach volume (ML) | 0 | 120 | 177 | 249.5 | 262 |

Follow the May 1990 ramp through that table. While flow rises from about 10 to about 70 ML/day, the reach's storage must grow by roughly 150 ML. The reach takes that water from the flow passing through it, before deliveries respond. The first days of every ramp-up thus lose water to filling the channel. On ramp-down the reach gives the water back after it is wanted. The rule's `in_transit` term assumes everything ordered arrives in two days, so during transitions its ledger is wrong by up to about 250 ML, ten times the weir's operating cushion.

## Step 6 — The reach-aware rule

If the reach will absorb `V(q_future) − V(q_now)`, the rule should order it in advance. Open `models/weir4_pwl_stable.ini`. It adds a lookup table (the integral of the pwl travel times) and two lines to the rule:

```ini
# steady-state reach storage: the integral of the pwl travel times
[table.reach_storage]
values = 0,0, 15,67.5, 30,120, 40,149.25, 50,177, 75,228.875, 100,249.5,
         150,257.625, 200,262, 350,268, 500,271, 750,272.875, 1000,273.5, 2000,273.5,
```

```ini
      q_now = node.003_routing.ds_1[-1, 0];
      q_future = max(moving_max(node.002_dam.ds_1[-1, 0], 5, 0), release_forecast);
      reach_adjust = table.reach_storage(q_future) - table.reach_storage(q_now);
      max(0, target - v_yesterday + release_today + 2 * release_forecast - in_transit + reach_adjust)
```

`reach_adjust` is the volume the reach is about to absorb (or release) as flow moves from yesterday's rate to the anticipated rate. It is zero in steady state and anticipates ramps in both directions. The volume feedback corrects it, because any error appears in tomorrow's `v_yesterday`.

```bash
kalix simulate weir4_pwl_stable.ini -o results4.csv
```

<figure markdown>
![](../assets/tutorials-18-weir-pulsing/pwl-fixed.png)
<figcaption>Weir3 (solid) and Weir4 with the reach adjustment (dashed). Orders go out earlier and the shortfall is gone.</figcaption>
</figure>

On the same May 1990 ramp, the rule now lifts its orders about two days before the naive ledger would. The reach fills without taking from deliveries, and the weir never leaves its operating band. The decade's shortfall is about 1,400 ML, lower than the pure-lag case.

Two notes apply to real models. The table is derived from the routing parameters, so if the `pwl` is refitted, regenerate the table. Put breakpoints at the pwl flows and at midpoints, because the true curve is quadratic between points. A mismatched table is worse than none. This correction, sized for a 250 ML reach and applied to a near-pure-lag reach, would itself become the oscillator.

## Results summary

| model | routing | rule | shortfall (10 yrs) | shortfall days |
| --- | --- | --- | --- | --- |
| weir1 | lag | naive | 23,115 ML | 711 |
| weir2 | lag | order-up-to | 1,876 ML | 66 |
| weir3 | lag + pwl | order-up-to | 6,037 ML | 192 |
| weir4 | lag + pwl | order-up-to + reach | 1,373 ML | 36 |

## Summary

- Weir pulsing is a feedback instability, not noise. A rule that corrects a deficit without accounting for its own in-transit orders corrects the same deficit again once per day of travel time, then overshoots.

- The order-up-to pattern fixes it by projecting a mass balance to the arrival day: the deficit, plus releases until then, minus orders already in transit.

- Storage routing changes the mass balance. A reach holds flow-dependent storage (the integral of its travel-time curve), so it absorbs water on ramp-up and releases it on ramp-down.

- The fix is one lookup table and one term, and it must match the actual routing.

## Experiments

- Set the pwl travel times to zero in `weir4` and confirm `reach_adjust` does no harm. Then double them and regenerate the table.

- Replace `moving_max(..., 5, 0)` with plain `release_today` in `weir2` and compare shortfalls to see how much the conservative forecast is worth.

- The residual shortfalls in `weir2` and `weir4` are demand spikes no backward-looking rule can anticipate. Look at `data/orders.csv` around the failures and consider whether a real operator would have known more.
