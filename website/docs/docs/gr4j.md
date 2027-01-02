---
title: "GR4J"
---

# GR4J

## Overview

This node uses a GR4J rainfall-runoff model to represent inflows from a catchment of fixed area. The model takes rainfall and potential evapotranspiration data and calculates inflows. It has four parameters, which represent catchment characteristics.

```ini
[node.my_gr4j_node]
type = gr4j
loc = 20, 30
area = 165
rain = data.rex_rain_csv.by_name.value
evap = data.rex_mpot_csv.by_name.value
params = 1500, 4, 65, 0.38
ds_1 = my_other_node
```

## Node properties

| Property | Description |
| --- | --- |
| [node.?] (compulsory) | Start of the node declaration. It creates a node and names it. See [Node names](conventions.md#node-names). Example: `[node.my_gr4j_node]` |
| type (compulsory) | The node type, which is `gr4j` for this node. Example: `type = gr4j` |
| loc (compulsory) | The location of the node in Cartesian coordinates. Example: `loc = 20, 30` |
| area (compulsory) | The catchment area [km2]. Example: `area = 165` |
| rain (compulsory) | Rainfall data [mm]. Example: `rain = data.rex_rain_csv.by_name.value` |
| evap (compulsory) | Potential evapotranspiration data [mm]. Example: `rain = data.rex_mpot_csv.by_name.value` |
| params (compulsory) | The four GR4J model parameters X1, X2, X3 and X4. Example: `params = 1500, 4, 65, 0.38` |
| variant (optional) | The model formulation. `gr4j` is the classic daily model. It is the default if the property is omitted. `gr4h` suits sub-daily timesteps. Example: `variant = gr4h` |
| ds\_1 (optional) | Name of the downstream node. This property defines a downstream link. GR4J nodes may have only one downstream link. Example: `ds_1 = my_other_node` |

The built-in optimiser can calibrate the four model parameters. It can also calibrate the rainfall-weighting terms when `rain` is a linear combination of stations. See [Optimisable parameters](optimisable-parameters.md).

## Results

| Result | Description |
| --- | --- |
| dsflow | Downstream flow [ML] |
| usflow | Upstream flow [ML] |
| ds\_1 | Downstream flow on link ds\_1 [ML] |
| ds\_1\_order | Order on link ds\_1 [ML] |
| runoff\_volume | Catchment runoff volume from GR4J model [ML] |
| runoff\_depth | Catchment runoff depth from GR4J model [mm] |
| rain | Input rainfall [mm] |
| evap | Input evapotranspiration [mm] |
| area | Catchment area [km2]. It is the declared `area` value, which is static for the whole run. See [Static Node Properties](referencing-model-results.md#static-node-properties). |

## How the node works

The GR4J node adds inflows from a GR4J model (Perrin et al., 2003) to the system. The downstream flow is:

`dsflow=usflow+runoff\_volume`

The GR4J model uses four parameters:

- X1 (production storage capacity) is the maximum capacity of the production store in millimetres (mm).
    - A common range for X1 is 0 mm to 6000 mm.

- X2 (groundwater exchange coefficient) controls the exchange of water between the groundwater and the routing store, in mm/day.
    - The typical range for X2 is -20 mm/day to 10 mm/day. Negative values indicate groundwater infiltration, and positive values indicate water leaving the aquifer.

- X3 (routing storage capacity) is the 1-day-ahead maximum capacity of the routing store in mm.
    - A common range for X3 is 0 mm to 4000 mm.

- X4 (unit hydrograph base time) is the time base of the unit hydrograph in days.
    - A typical range for X4 is 0.04 days to 20 days.

Two points apply to these ranges:

- Variability. These ranges are common, but the parameter ranges for GR4J can vary with the study, the characteristics of the catchments being modelled and the calibration dataset.

- Calibration. Model calibration uses these ranges as bounds to help find the optimal parameter values for a given model application.

X1, X3 and X4 must be greater than zero. X2 may be any number, but not `nan` or `inf`. Kalix refuses a GR4J node that breaks either rule, with an error that names the parameter. The ranges above that begin at 0 mm do not include 0.

## Daily (GR4J) and sub-daily (GR4H) formulations

By default the node uses the standard daily **GR4J** model. Setting `variant = gr4h` switches it to **GR4H**, the sub-daily formulation from the airGR package (INRAE). GR4H differs from GR4J only in two constants, which were recalibrated for short timesteps. The unit-hydrograph shape exponent is 2.5 in GR4J and 1.25 in GR4H. The percolation coefficient is 9/4 in GR4J and 21/4 in GR4H.

GR4H is appropriate for sub-daily timesteps, such as 15-minute or 1-hour timesteps. Time-related quantities are expressed per timestep, not per day. Thus X2 is in mm/timestep and X4 is a number of timesteps.

## References

Perrin, C., C. Michel, et al. (2003). "Improvement of a parsimonious model for streamflow simulation." *Journal of Hydrology* 279(1-4): 275-289
