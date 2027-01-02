---
title: "Optimisable parameters"
---

# Optimisable parameters

This page lists what the optimiser can tune. It covers every parameter address that may appear on the left-hand side of a line in the `[parameters]` section of an optimisation configuration.

```ini
[parameters]
node.my_gr4j.x1 = lin_range(g(1), 10, 2000)
node.my_gr4j.x4 = lin_range(g(2), 0.0001, 4)
const.divert_frac   = lin_range(g(3), 0, 1)
```

Each line maps a **parameter address** to a Kalix expression driven by one or more **genes** `g(n)`. A gene is a normalised value in `[0, 1]` that the optimiser searches. `lin_range(g(n), min, max)` searches linearly between the bounds. `log_range(g(n), min, max)` searches logarithmically, which suits parameters that span orders of magnitude. The same gene may drive several targets, which ties those parameters together. You may compose expressions freely. For a worked example see [Tutorial 12 — Optimisation from the commandline](../tutorials/12-optimisation-cli.md).

## Parameter addresses

There are two families of address:

| Address | Meaning |
| --- | --- |
| `const.<name>` | A model constant from the `[const]` section |
| `node.<name>.<param>` | A parameter of a named node. The `gr4j`, `gr4jsg`, `sacramento`, `awbm`, `surm`, `routing`, `loss` and `splitter` nodes support it. |

Kalix IDE lists the addresses the loaded model offers, through the engine's `get_optimisable_params` command. The list is the quickest way to find what a given model exposes. A few older addresses are accepted without being listed. The Sacramento section below names them.

### Validation and infeasible candidates

The addresses themselves are checked before the optimisation starts. One that names a missing node, a parameter the node does not have, or a constant the model does not declare, stops the run with an error.

Candidate values are applied to the model as they are. At the start of every run each node checks that it can run with the parameters it holds. A candidate is **infeasible** if it fails a check or produces non-finite flows inside the assessment window. It scores an objective of infinity, so it cannot win, but it also gives the optimiser no information. Keep your `lin_range`/`log_range` bounds inside each parameter's valid range so that evaluations are not wasted on infeasible candidates.

The checks differ from node to node, and not every parameter is checked. A value outside a parameter's valid range is not always refused. It may run and give a wrong result, so the bounds are the modeller's to get right.

If every candidate is infeasible, there is no optimised model and nothing is saved.

## Constants (`const.*`)

Every constant is optimisable by the address `const.<name>`. This is the general route for optimisation beyond the built-in node parameters. Any node property or expression that references a constant can be calibrated through it.

```ini
# model file
[const]
scale = 1.0

[node.gauged_inflow]
type = inflow
inflow = const.scale * data.flows_csv.by_name.upstream

# optimisation file
[parameters]
const.scale = lin_range(g(1), 0.5, 2.0)
```

## GR4J nodes (`type = gr4j`)

| Parameter | Description | Common search range |
| --- | --- | --- |
| `x1` | Production store capacity (mm) | 10 – 2000, log |
| `x2` | Groundwater exchange coefficient (mm/day) | −8 – 6, linear |
| `x3` | Routing store capacity (mm) | 10 – 500, log |
| `x4` | Unit hydrograph base time (days) | 0.0001 – 4, linear |

The ranges above are those used in Kalix's own calibration examples. The [GR4J node page](gr4j.md) discusses the broader literature bounds. GR4J nodes whose rainfall input is a linear combination of stations also expose the [rainfall input parameters](#rainfall-input-parameters-rf_bias-rf_di) below.

## GR4JSG nodes (`type = gr4jsg`)

Every GR4JSG node exposes the four GR4J parameters (`x1` to `x4`, as above) and the five snow parameters. The ranges below are those of the Source plugin the model comes from. See the [GR4JSG node page](gr4jsg.md) for what each parameter means.

| Parameter | Description | Common search range |
| --- | --- | --- |
| `tfrac` | Weight on `tmax` in the representative temperature | 0 – 1, linear |
| `taccum` | Temperature below which precipitation is snow (°C) | −3 – 3, linear |
| `m_rainfall` | Melt rate on a day with rain (mm/°C/day) | 0 – 4, linear |
| `base_rainfall` | Base melt on a day with rain (mm/day) | 0 – 3, linear |
| `m_nonrainfall` | Melt rate on a day without rain (mm/°C/day) | 0 – 4.5, linear |

A node with a glacier (an `ice_params` line) exposes four more. A node without one does not have them, and addressing one there is a configuration error.

| Parameter | Description | Common search range |
| --- | --- | --- |
| `ddfi` | Ice degree-day factor (mm/°C/day) | 0 – 10, linear |
| `tmelt` | Temperature above which ice melts (°C) | −3 – 3, linear |
| `return_flow` | Time base of the ice-melt unit hydrograph (days) | 0.5 – 180, linear |
| `accumulation` | Constant gain to the ice store (mm/day) | 0 – 10, linear |

`initial_ice` is not optimisable. Lapse rates are written in the node's `tmax` and `tmin` expressions, so calibrate them as [constants](#constants-const). GR4JSG nodes whose rainfall input is a linear combination of stations also expose the [rainfall input parameters](#rainfall-input-parameters-rf_bias-rf_di) below.

## Sacramento nodes (`type = sacramento`)

All seventeen Sacramento parameters are optimisable. Two of them, `lzpk` and `sarva`, are searched as ratios to another parameter. The ranges below are typical search bounds. See the [Sacramento node page](sacramento.md) for what each parameter means.

| Parameter | Common search range |
| --- | --- |
| `adimp` | 1e−5 – 0.15, log |
| `lzfpm` | 1 – 300, log |
| `lzfsm` | 1 – 350, log |
| `lzpkonlzsk` | 0.001 – 1, log |
| `lzsk` | 0.001 – 0.9, log |
| `lztwm` | 10 – 600, log |
| `pctim` | 1e−5 – 0.11, log |
| `pfree` | 0.01 – 0.5, log |
| `rexp` | 1 – 6, log |
| `sarvaonpctim` | 1e−4 – 1, log |
| `side` | 1e−5 – 0.1, log |
| `ssout` | 1e−5 – 0.1, log |
| `uzfwm` | 5 – 155, log |
| `uzk` | 0.1 – 1, log |
| `uztwm` | 12 – 180, log |
| `zperc` | 1 – 600, log |
| `laguh` | 0 – 3, linear |

### The ratios `lzpkonlzsk` and `sarvaonpctim`

| Parameter | Meaning | Sets |
| --- | --- | --- |
| `lzpkonlzsk` | `lzpk / lzsk` | `lzpk` |
| `sarvaonpctim` | `sarva / pctim` | `sarva` |

The optimiser searches the ratio. The numerator is derived from the ratio and the denominator (`lzpk = lzpkonlzsk × lzsk`). An upper bound of 1 on `lzpkonlzsk` keeps `lzpk` at or below `lzsk`. This follows the convention that the primary store is the slow one. The engine does not enforce the convention. For `sarvaonpctim` the bound is likewise a choice, because `sarva` may exceed `pctim`.

The denominator is usually searched alongside its ratio. If it is left out of `[parameters]`, it keeps the value in the model file, which must then be non-zero. A ratio to zero is undefined, and every candidate would write a numerator of 0. Such a configuration stops before the optimisation starts, with an error that names the fix.

```ini
[parameters]
node.my_sac.lzpkonlzsk = log_range(g(1), 0.001, 1)
node.my_sac.lzsk = log_range(g(2), 0.001, 0.9)
node.my_sac.sarvaonpctim = log_range(g(3), 0.0001, 1)
```

Here `lzsk` is searched and `pctim` stays as the model file has it.

The saved model holds `lzpk` and `sarva` as usual. The ratios are not model properties. In the reverse case, searching `pctim` without its ratio leaves `sarva` where the model file has it, so the ratio moves. To hold the ratio instead and let `sarva` follow `pctim`, as the Fors calibration tool does, map the ratio to a constant:

```ini
[parameters]
node.my_sac.pctim = log_range(g(1), 1E-05, 0.11)
node.my_sac.sarvaonpctim = 0.5
```

### Searching `lzpk` and `sarva` directly

Kalix IDE offers the ratios. With the bounds above they keep `lzpk` at or below `lzsk` and `sarva` at or below `pctim`.

`lzpk` and `sarva` are still accepted as addresses, so a configuration written before the ratios existed runs unchanged. Kalix IDE no longer lists them. To search one independently of its denominator, for example to let `sarva` exceed `pctim`, write its line by hand in place of the ratio's:

```ini
[parameters]
node.my_sac.lzpk = log_range(g(1), 0.001, 0.6)
node.my_sac.sarva = log_range(g(3), 1E-05, 0.11)
```

The bounds shown are typical ones. A parameter cannot be mapped together with its own ratio.

Sacramento nodes whose rainfall input is a linear combination of stations also expose the [rainfall input parameters](#rainfall-input-parameters-rf_bias-rf_di) below.

## AWBM nodes (`type = awbm`)

All eight AWBM parameters are optimisable. See the [AWBM node page](awbm.md) for what each means.

| Parameter | Description | Common search range |
| --- | --- | --- |
| `a1` | Partial area of surface store 1 | 0 – 0.5, linear (see note) |
| `a2` | Partial area of surface store 2 | 0 – 0.5, linear (see note) |
| `c1` | Capacity of surface store 1 (mm) | 0 – 50, linear |
| `c2` | Capacity of surface store 2 (mm) | 0 – 200, linear |
| `c3` | Capacity of surface store 3 (mm) | 0 – 500, linear |
| `bfi` | Baseflow index | 0 – 1, linear |
| `k_base` | Baseflow recession constant | 0 – 1, linear |
| `k_surf` | Surface recession constant | 0 – 1, linear |

For the [four-parameter form](awbm.md#the-four-parameter-average-capacity-form), fix `a1` and `a2` and tie the three capacities to one gene through Boughton and Chiew's factors:

```ini
[parameters]
node.my_awbm.c1 = 0.075 * lin_range(g(1), 10, 400)
node.my_awbm.c2 = 0.762 * lin_range(g(1), 10, 400)
node.my_awbm.c3 = 1.524 * lin_range(g(1), 10, 400)
node.my_awbm.bfi = lin_range(g(2), 0, 1)
node.my_awbm.k_base = lin_range(g(3), 0, 1)
node.my_awbm.k_surf = lin_range(g(4), 0, 1)
```

The third partial area is `1 − a1 − a2`, so a candidate with `a1 + a2 > 1` is infeasible and scores infinity. Independent bounds of 0 – 1 on both would waste roughly a third of evaluations on such candidates. Bounding each at 0.5 avoids that and still covers the usual values. To search the full triangle instead, tie the two parameters through one gene:

```ini
[parameters]
node.my_awbm.a1 = lin_range(g(1), 0, 1)
node.my_awbm.a2 = lin_range(g(2), 0, 1) * (1 - lin_range(g(1), 0, 1))
```

An AWBM node with `variant = two_tap` reports eleven parameters instead: the same `a1`, `a2`, `c1`, `c2`, `c3`, then the groundwater parameters below. See [the two-tap variant](awbm.md#the-two-tap-variant) for what each means. `k_surf` and `bfi` do not exist in this variant.

| Parameter | Description | Common search range |
| --- | --- | --- |
| `inf_base` | Recharge fraction below `gw_sat` | 0 – 1, linear |
| `gw_sat` | Groundwater depth where recharge starts to fall (mm) | 0 – 300, linear |
| `gw_max` | Groundwater depth where recharge reaches zero (mm) | 10 – 500, linear; must exceed `gw_sat` |
| `k_base` | Lower-tap retention (slow) | 0 – 1, linear |
| `k2` | Upper-tap retention (fast) | 0 – 1, linear |
| `h_gw` | Depth of the upper tap (mm) | 0 – 200, linear |

A candidate with `gw_max` at or below `gw_sat` is infeasible. When the capacities are written as factors of a `cap_ave` expression, calibrate the average capacity by tying `c1`, `c2` and `c3` to one gene, since `cap_ave` is not a parameter.

AWBM nodes whose rainfall input is a linear combination of stations also expose the [rainfall input parameters](#rainfall-input-parameters-rf_bias-rf_di) below.

## SURM nodes (`type = surm`)

All nine SURM parameters are optimisable. The ranges below are the calibration bounds given in the Source scientific reference guide for SURM. See the [SURM node page](surm.md) for what each parameter means.

| Parameter | Description | Common search range |
| --- | --- | --- |
| `imp_fraction` | Impervious fraction | 0 – 1, linear (usually fixed from land use rather than calibrated) |
| `impsc` | Impervious initial loss (mm) | 0 – 5, linear |
| `smsc` | Soil moisture store capacity (mm) | 1 – 500, linear |
| `coeff` | Maximum infiltration rate (mm/day) | 0 – 400, linear |
| `sq` | Infiltration exponent | 0 – 10, linear |
| `fc` | Field capacity (mm) | 0 – 500, linear |
| `rfac` | Recharge factor | 0 – 1, linear |
| `bfac` | Baseflow factor | 0 – 1, linear |
| `sfac` | Deep-seepage factor | 0 – 1, linear |

SURM nodes whose rainfall input is a linear combination of stations also expose the [rainfall input parameters](#rainfall-input-parameters-rf_bias-rf_di) below.

## Routing nodes (`type = routing`)

A routing node exposes one of two parameter families, according to its configuration:

| Node configuration | Optimisable parameters |
| --- | --- |
| Nonlinear Muskingum (`nlm = k, m`), or lag-only | `nlm_k`, `nlm_m` |
| Piecewise linear table (`pwl = ...`) | `pwl_tt_0` … `pwl_tt_<n−1>`, one per table row |

Addressing a parameter from the inactive family is a configuration error.

### Nonlinear Muskingum

`nlm_k` and `nlm_m` are the k and m of the storage relationship S = k·Qᵐ. See the [routing node page](routing.md) for units and the per-division convention. Give `nlm_k` a strictly positive lower bound, as `log_range` does naturally, because k = 0 turns routing off. That leaves a degenerate pass-through candidate in the search space. `nlm_m` must lie in (0, 5]. Typical hydrological values are 0.6 – 1.0. A lag-only node (no `pwl` table, no `nlm`) also accepts these two parameters. Calibrating a positive k onto it gives it Muskingum routing.

```ini
[parameters]
node.reach_4.nlm_k = log_range(g(1), 1, 1000)
node.reach_4.nlm_m = lin_range(g(2), 0.5, 1.1)
```

### Piecewise linear travel times

The optimiser tunes the travel-time column of the `pwl` table. The index flows stay fixed as the modeller wrote them, so you choose the flow breakpoints and the optimiser shapes the rating between them. A table with n rows exposes `pwl_tt_0` through `pwl_tt_<n−1>`, in row order. Travel times must be non-negative. A candidate with a negative travel time is rejected as infeasible, so give each gene a lower bound of 0 or more.

```ini
# model file:  pwl = 0, 5,  50, 3,  150, 2,  1000, 1   (4 rows)
[parameters]
node.reach_4.pwl_tt_0 = lin_range(g(1), 0, 10)
node.reach_4.pwl_tt_1 = lin_range(g(2), 0, 10)
node.reach_4.pwl_tt_2 = lin_range(g(3), 0, 10)
node.reach_4.pwl_tt_3 = lin_range(g(4), 0, 10)
```

## Loss and splitter nodes (`type = loss`, `type = splitter`)

A loss node or a splitter with a table exposes the slope of each segment of the table. A table with n rows exposes `table_slope_0` through `table_slope_<n−2>`, in row order. Segment i runs from row i to row i+1. A row that repeats the row before it is not counted.

| Parameter | Description | Search range |
| --- | --- | --- |
| `table_slope_<i>` | Share of the additional upstream flow that segment i removes | 0 – 1, linear |

A slope of 0 removes none of the additional flow along the segment. A slope of 1 removes all of it. For a loss node the flow removed is the loss, and for a splitter it is the effluent.

The optimiser tunes the second column of the table. The upstream flows in the first column stay as the modeller wrote them, and the first row is not changed. You choose the flows at which the table bends. The optimiser sets how steeply it rises between them.

Every slope from 0 to 1 gives a valid table, so no candidate inside those bounds is infeasible. `lin_range(g(#), 0, 1)` is the natural mapping. A narrower range is a modelling choice. An upper bound of 0.5 on a segment says that no more than half of the additional flow is removed there.

A slope below 0 or above 1 gives a table the node refuses, and that candidate is infeasible. If the bounds lie wholly outside 0 to 1, every candidate is refused and the optimisation stops with the message that all initial evaluations failed.

```ini
# model file
[node.breakout]
type = splitter
table = 0,     0,
        1000,  0,
        2000,  500,
        4000,  1000

# optimisation file
[parameters]
node.breakout.table_slope_1 = lin_range(g(1), 0, 1)
node.breakout.table_slope_2 = lin_range(g(2), 0, 1)
```

The slopes written in this table are 0, 0.5 and 0.25. The slope of a segment is the rise of the second column divided by the rise of the first:

```
table_slope_1 = (500 − 0) / (2000 − 1000) = 0.5
```

A slope that is not mapped is held at the value the model file gives it. Here `table_slope_0` is not mapped, so the breakout still diverts nothing below 1000.

Changing one slope moves every row after its segment, because each later segment keeps its own slope. A candidate with `table_slope_1 = 0.1` and `table_slope_2 = 0.6` gives this table:

```ini
table = 0,     0,
        1000,  0,
        2000,  100,
        4000,  1300
```

The saved model holds the table. The slopes are not model properties. A table that was calibrated is written without its column names, and its values are written in full.

A node with no table has no slope parameters, and nor does a table of one row.

### Choosing the rows

The optimiser cannot move a row to another flow, so the rows decide what shapes the table can take. Put a row where you expect the behaviour to change, such as the flow at which a breakout starts to run.

Above the last row the last segment is extended, so the last slope is also the share removed of every higher flow. Put the last row above the highest flow you expect if the last slope should not decide what happens there.

A segment has an effect on the objective only if flows or orders reach it during the run. The slope of a segment that nothing reaches cannot be found, and the optimiser returns whichever value it last tried. Map only the segments that your observed data covers, and leave the others as the model file has them.

### A loss node with `loss_rate`

A loss node with `loss_rate` set still exposes the slopes of its table. The table does not set the loss there. It still translates orders (see [The order sent upstream](loss.md#the-order-sent-upstream)), so its slopes affect the run only where orders pass through the node. Where none do, the objective does not respond to the slopes, and they should not be mapped.

## Rainfall input parameters (`rf_bias`, `rf_d<i>`)

Two derived parameter families become available on a rainfall-runoff node (GR4J, GR4JSG, Sacramento, AWBM or SURM) when its `rain` input is a **linear combination of stations** (`rain = w1 * data.a + w2 * data.b + ...`):

| Parameter | Meaning | Common search range |
| --- | --- | --- |
| `rf_bias` | Overall bias multiplier applied across all stations | 0.7 – 1.3, linear |
| `rf_d0` … `rf_d<n−2>` | Relative distribution between the n stations | 0 – 1, linear |

These calibrate the rainfall weighting alongside the model parameters. The optimised weights are written back into the node's `rain` expression when the model is saved. A single-station input exposes only `rf_bias`.

`rf_bias` and `rf_d<i>` are not the station weights. They are a re-parameterisation of them. The section below describes how the weights written in the model convert to and from these optimisation parameters.

## How linear-combination weights become optimisation parameters

An input may be a linear combination of data series:

```ini
rain = 0.3 * data.rain1 + 0.7 * data.rain2
```

Kalix detects this and does not expose the coefficients to the optimiser directly. Instead the n coefficients are re-parameterised as:

- **Bias** (`rf_bias`). This is the sum of all coefficients, which is the total volume multiplier.
- **Distribution parameters** (`rf_d0` … `rf_d<n−2>`). There are n − 1 of them, each in `[0, 1]`, and they control how that total is shared among the stations.

This split exists for two reasons. First, total input volume is the dominant sensitivity in a calibration, while the mix between nearby stations is second-order. Factoring the sum out as its own parameter aligns the search axes with that structure instead of mixing the two. Second, Kalix optimisers search a box (each gene in `[0, 1]`), but shares that are non-negative and sum to one do not form a box. The distribution parameters map a box onto that constraint, so the optimiser never has to handle it.

This section is written in terms of the rainfall parameters because the scheme currently appears there, on the `rain` input of the rainfall-runoff nodes. The parameterisation applies to any linear combination of input data. It concerns weighted sums, not rainfall specifically.

### From parameters to weights

Stations are taken in the order they appear in the expression. Each distribution parameter assigns its station a fraction of the weight remaining at its turn, and the last station takes what is left. This stick-breaking scheme is:

```
v_i     = 1 - (1 - u_i)^(1 / (n - 1 - i))     # u_i is rf_d<i>
share_i = v_i × remaining_i                   # remaining_0 = 1
a_i     = rf_bias × share_i                   # coefficient written to the model
```

The exponent `1/(n−1−i)` is a correction chosen so that a uniform search of the distribution parameters is an exactly uniform search of the possible weight distributions. No station is statistically favoured or penalised by its place in the expression. The consequences are:

- Exact zero weights are reachable at the ends of the `[0, 1]` range, so the optimiser can switch off an uninformative station. `lin_range(g(#), 0, 1)` is the natural mapping, whatever n is.
- For n = 2, `rf_d0` is station 0's fractional share of the total.
- For n > 2, equal weighting is not at `rf_d = 0.5`. It is at `u_i = 1 - (m/(m+1))^m` where `m = n-1-i` (for example `0.5556, 0.5` for three stations).

Each parameter divides what earlier ones left behind. An individual `rf_d<i>` is therefore not a per-station control for `i > 0`. It sets station i's share of the remainder, conditioned on the parameters before it.

### From weights to parameters

The map is exactly invertible, and Kalix inverts it when the model loads. The coefficients written in the expression are converted back to `(rf_bias, rf_d*)`. This means:

- An optimisation warm-starts from the weights already in the model file, not from a default.
- Setting only a subset of the parameters (for example calibrating `rf_bias` alone) scales or adjusts the written weights and leaves the rest of the distribution intact.

The scheme cannot represent a weight vector with any negative coefficient, or with several stations whose coefficients sum to zero. Such a vector falls back to an equal-weight distribution, with `rf_bias` still initialised to the coefficient sum.

### Version note

This scheme was introduced in Kalix 0.4.0, replacing an earlier softmax-based parameterisation. Bounds written in existing `[parameters]` sections remain valid (`rf_d*` is still `[0, 1]`, `rf_bias` unchanged). Optimised `rf_d*` values from earlier versions do not mean the same thing under the new scheme and should not be carried over.
