---
title: "Sacramento"
---

# Sacramento

## Overview

This node uses a Sacramento rainfall-runoff model to represent inflows from a catchment of fixed area. The model takes rainfall and potential evapotranspiration data and determines inflows. The Sacramento model has 17 parameters, including laguh, that represent catchment characteristics.

```ini
[node.my_sacr_node]
type = sacramento
loc = 20, 30
area = 165
rain = data.rex_rain_csv.by_name.value
evap = data.rex_mpot_csv.by_name.value
params = 0,45,60,0.01,0.01,150,0,0.11,1.5,0,0.2,0.01,25,0.2,47,15,0.1 
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.my_sacr_node]` |
| type (compulsory) | The node type, which is `sacramento`. Example: `type = sacramento` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| area (compulsory) | The catchment area [km2]. Example: `area = 165` |
| rain (compulsory) | Rainfall data [mm]. Example: `rain = data.rex_rain_csv.by_name.value` |
| evap (compulsory) | Potential evapotranspiration data [mm]. Example: `rain = data.rex_mpot_csv.by_name.value` |
| params (compulsory) | The Sacramento model parameters: adimp, lzfpm, lzfsm, lzpk, lzsk, lztwm, pctim, pfree, rexp, sarva, side, ssout, uzfwm, uzk, uztwm, zperc, laguh. Example: `params = 0, 45, 60, 0.01, 0.01, 150, 0, 0.11, 1.5, 0, 0.2, 0.01, 25, 0.2, 47, 15, 0.1` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. A Sacramento node may have only 1 downstream link. Example: `ds_1 = my_other_node` |

The built-in optimiser can calibrate all seventeen model parameters, and the rainfall-weighting terms when `rain` is a linear combination of stations. See [Optimisable parameters](optimisable-parameters.md).

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| runoff\_volume | Catchment runoff volume from Sacramento model [ML] |
| runoff\_depth | Catchment runoff depth from Sacramento model [mm] |
| rain | Input rainfall [mm] |
| evap | Input evapotranspiration [mm] |
| flosf | Internal flux component - surfaceflow [ML] |
| floin | Internal flux component - interflow [ML] |
| flobf | Internal flux component - baseflow [ML] |
| roimp | Internal flux component - impervious runoff [ML] |
| uztw | Upper zone tension water at the end of the step [mm] |
| uzfw | Upper zone free water at the end of the step [mm] |
| lztw | Lower zone tension water at the end of the step [mm] |
| lzfp | Lower zone primary free water at the end of the step [mm] |
| lzfs | Lower zone supplemental free water at the end of the step [mm] |
| area | Catchment area [km2]. It is the declared `area` value, static for the whole run. See [Static node properties](referencing-model-results.md#static-node-properties). |

The five store results (`uztw`, `uzfw`, `lztw`, `lzfp`, `lzfs`) are depths over the pervious area. See [Soil moisture store outputs](sacramento-technical.md#soil-moisture-store-outputs).

## How the node works

The Sacramento node adds inflows from a Sacramento rainfall-runoff model (Burnash, 1973) to the system. The downstream flow is therefore:

`dsflow = usflow + runoff_volume`

### Parameters for soil moisture and stores

- UZTWM (Upper Zone Tension Water Maximum) is the maximum capacity of the upper soil zone to hold water under tension.

- UZFWM (Upper Zone Free Water Maximum) is the maximum capacity of the upper zone to hold free water.

- LZTWM (Lower Zone Tension Water Maximum) is the maximum capacity for tension water in the lower soil zone.

- LZFSM (Lower Zone Free Water Maximum for Soil) is the maximum capacity for free water in the lower zone soil.

- LZFPM (Lower Zone Free Water Maximum for Percolation) is the maximum capacity of the lower zone's free water that influences percolation.

- RSERV is the fraction of the lower zone's free water stores that is not available for transpiration. Kalix fixes it at 0.3, so it is not one of the node's `params` and cannot be optimised.

### Parameters for flow rates and percolation

- LZPK, LZSK and UZK are depletion coefficients that set the rate at which water discharges from the free water stores in the upper and lower zones.

- PFREE controls the percolation rate of water from the upper zone to the lower zone.

- REXP (Percolation exponential factor) modifies the rate of water percolation from the upper to the lower zone.

- ZPERC also influences the percolation of water from the upper to the lower free water stores.

### Parameters for runoff and losses

- PCTIM (Percent Impervious) is the proportion of the catchment that is impervious. This area generates quick runoff.

- ADIMP (Impervious Area Delay) influences the time delay for runoff from the impervious area.

- SIDE is the ratio of baseflow lost to groundwater to baseflow that reaches the channel.

- SSOUT is a fixed depth [mm] taken from channel flow each step.

- SARVA is a parameter for losses from the system.

### Parameters for runoff routing

- LagUH is a single-value reparameterisation of the five original unit hydrograph parameters UH1 to UH5. It represents the shape of the unit hydrograph, which routes instantaneous runoff through the system and allows for delays in the runoff process.

<figure markdown class="kx-figure--plain">
![](../assets/docs-nodes-sacramento/image.png)
<figcaption>The figure gives lower and upper bounds for the 17 Sacramento parameters and RSERV, which Kalix fixes at 0.3. LZPK and SARVA are bounded relative to LZSK and PCTIM.</figcaption>
</figure>

## LagUH

LagUH is the delay, in days, between runoff being generated and reaching the catchment outlet. It stands in for the five unit-hydrograph ordinates UH1 to UH5 of the original model, which Kalix does not take. The engine turns it into a unit hydrograph with at most two non-zero ordinates. A whole-number LagUH shifts the day's runoff by that many days, and a fractional one splits it between the two days either side, so that the mean delay is LagUH. For example, `laguh = 1` sends all of today's runoff out tomorrow, and `laguh = 0.3` sends 70% out today and 30% tomorrow. The hydrograph routes surface runoff, interflow and impervious-area runoff, and baseflow bypasses it.

### LagUH to ordinates

Let $n = \lceil \text{LagUH} \rceil$, and let $UH_0$ be the ordinate for the same day. Then:

$$
UH_{n-1} = n - \text{LagUH}, \qquad UH_n = \text{LagUH} - (n - 1), \qquad UH_i = 0 \text{ otherwise.}
$$

### Ordinates to LagUH

For a set of ordinates that sums to 1:

$$
\text{LagUH} = \sum_{i \ge 0} i \cdot UH_i
$$

This recovers LagUH exactly when the set has the two-ordinate form above. For any other set it gives the value with the same mean delay but does not reproduce the shape, so recalibrate rather than rely on the converted value.

## References

Burnash, R. J. (1973). *A generalized streamflow simulation system: Conceptual modeling for digital computers*. US Department of Commerce, National Weather Service, and State of California, Department of Water Resources.
