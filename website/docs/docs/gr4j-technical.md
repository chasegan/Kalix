---
title: "GR4J"
---

# GR4J

This page is the technical reference for the GR4J rainfall-runoff model used by the [GR4J node](gr4j.md). The node page gives configuration syntax, properties and results. This page covers the model structure, equations, parameter behaviour and calibration guidance.

## Model overview

GR4J ("Génie Rural à 4 paramètres Journalier") is a lumped, conceptual, daily rainfall-runoff model developed at INRAE (formerly Cemagref). It converts catchment-average rainfall and potential evapotranspiration (PE) into daily streamflow using four calibrated parameters and a fixed structure of two non-linear stores and two unit hydrographs.

GR4J is widely adopted for its parsimony, computational efficiency and good performance across a range of climates. It was developed and refined by testing on hundreds of catchments. This page describes the version published in Perrin et al. (2003).

## Conceptual structure

GR4J represents the catchment as a chain of conceptual processes:

1. **Net inputs.** Rainfall and PE are netted against each other, so only one is non-zero on any timestep.

2. **Production store** (capacity X1) does the soil-moisture accounting and partitions rainfall between catchment storage and percolation.

3. **Percolation** drains the production store by a non-linear flux.

4. **Split.** Effective rainfall is split 90% / 10% between two parallel routing paths.

5. **Unit hydrographs.** UH1 (base time X4) acts on the 90% path and UH2 (base time 2·X4) on the 10% path.

6. **Routing store** (reference capacity X3) is on the 90% path and also non-linear.

7. **Groundwater exchange** (controlled by X2) adds or removes water from both routing paths, representing intercatchment groundwater transfer.

## Mathematical formulation

P is daily rainfall [mm] and E is daily PE [mm]. S and R are the current states of the production and routing stores [mm].

### Net inputs

Pn is net rainfall and En is net PE:

- If P ≥ E: Pn = P − E, En = 0

- If P < E: Pn = 0, En = E − P

### Production store

Ps is the part of Pn entering the production store:

```jsx
Ps = X1 · (1 − (S/X1)²) · tanh(Pn/X1) / (1 + (S/X1) · tanh(Pn/X1))
```

Es is the part of En drawn from the production store:

```jsx
Es = S · (2 − S/X1) · tanh(En/X1) / (1 + (1 − S/X1) · tanh(En/X1))
```

S is then updated: S ← S − Es + Ps

Perc is percolation:

```jsx
Perc = S · { 1 − [ 1 + (4S / 9X1)⁴ ]^(−1/4) }
```

S is then updated: S ← S − Perc

### Effective rainfall and split

Pr is the effective rainfall:

Pr = Perc + (Pn − Ps)

90% of Pr enters UH1 and 10% enters UH2.

### Unit hydrographs

UH1 has base time X4 days and UH2 has base time 2·X4 days. Both are derived from a power-law S-curve. Convolving each with its input gives delayed outputs Q9 (from UH1) and Q1 (from UH2).

### Groundwater exchange

F is the groundwater exchange:

```jsx
F = X2 · (R/X3)^(7/2)
```

F can be positive (water gained) or negative (water lost), depending on the sign of X2.

### Routing store

R is updated before the outflow is calculated: R ← max(0, R + Q9 + F)

Qr is the routing store outflow:

```jsx
Qr = R · { 1 − [ 1 + (R/X3)⁴ ]^(−1/4) }
```

R is then updated: R ← R − Qr

### Direct flow

Qd is the direct flow:

Qd = max(0, Q1 + F)

### Total streamflow

Q = Qr + Qd

Q is the model's daily runoff depth [mm]. Kalix reports it as `runoff_depth` and converts it to `runoff_volume` [ML] using the catchment area.

## Parameters

The GR4J node takes the parameters in the order X1, X2, X3, X4.

### X1, production store capacity [mm]

X1 is the maximum capacity of the soil-moisture (production) store. Larger X1 means more buffering of rainfall and slower drying of the catchment.

- Typical bounds are 10 to 6000 mm.

- X1 is usually the most important parameter for water balance. Low values produce flashy systems with little soil-moisture memory.

### X2, groundwater exchange coefficient [mm/day]

X2 sets the magnitude and sign of the intercatchment exchange flux. Positive X2 adds water to the system and negative X2 removes it.

- Typical bounds are −20 to +10 mm/day.

- X2 is conceptual and not directly observable. It compensates for water-balance closure errors and sub-surface losses or gains the model otherwise cannot represent.

### X3, routing store reference capacity [mm]

X3 is the reference (one-day-ahead maximum) capacity of the routing store. Larger X3 means slower routing response.

- Typical bounds are 1 to 4000 mm.

- X3 controls the recession behaviour of simulated flow.

### X4, unit hydrograph base time [days]

X4 is the base time of UH1 and controls the timing of the runoff response. UH2 has base time 2·X4.

- Typical bounds are 0.5 to 20 days. Some studies use a lower bound as small as 0.04 days for very flashy catchments.

## Calibration guidance

- **Initial states.** GR4J is sensitive to the initial values of S and R. Use a warm-up period of at least one year (longer in arid catchments) to remove their influence.

- **Joint calibration.** All four parameters are typically calibrated jointly because they are correlated. X1 and X3 trade off when balancing fast and slow flow components. X2 trades off against the production store to close the water balance.

- **Identifiability.** X1 and X4 are usually well identified. X2 and X3 can be less well identified, especially in catchments with stable baseflow.

- **Objective functions.** NSE on flows emphasises high flows. NSE or KGE on log-flows emphasises low flows. KGE balances bias, correlation and variability. Multi-objective calibration is common.

## Strengths and limitations

### Strengths

- GR4J is parsimonious, with four free parameters.

- It is computationally cheap.

- It is well validated on hundreds of catchments globally.

- Its general performance is good across a wide range of climates and catchment scales.

### Limitations

- GR4J is lumped, with no spatial representation of within-catchment variability.

- Its daily timestep does not suit sub-daily flood-event modelling without modification.

- X2 absorbs water-balance closure errors and is not a directly measurable physical property.

- GR4J has no snow processes. Couple it with a snow module (e.g. CemaNeige) upstream of inputs for snow-affected catchments.

- Performance can degrade in arid catchments with long zero-flow periods, and in heavily regulated systems where the rainfall–runoff relationship is broken.

## Implementation notes

- The Kalix GR4J node takes the four parameters in the order X1, X2, X3, X4. The [GR4J node page](gr4j.md) gives the syntax.

- All internal calculations are in mm. Conversion to ML uses the configured catchment area.

- Model states S and R are carried between timesteps and initialised when the simulation starts.

## References

Perrin, C., Michel, C., and Andréassian, V. (2003). "Improvement of a parsimonious model for streamflow simulation." *Journal of Hydrology* 279(1–4): 275–289.

Edijatno, Nascimento, N. de O., Yang, X., Makhlouf, Z., and Michel, C. (1999). "GR3J: a daily watershed model with three free parameters." *Hydrological Sciences Journal* 44(2): 263–277.

Le Moine, N. (2008). *Le bassin versant de surface vu par le souterrain : une voie d'amélioration des performances et du réalisme des modèles pluie–débit?* PhD thesis, Université Pierre et Marie Curie (Paris 6).
