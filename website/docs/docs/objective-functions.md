---
title: "Objective functions"
---

# Objective functions

Kalix provides the objective functions below for hydrological model calibration. Each is minimised during optimisation.

---

### NSE - Nash-Sutcliffe efficiency

#### Description

The Nash-Sutcliffe efficiency (NSE) is a widely used goodness-of-fit statistic for hydrological models. It compares the model with a baseline, the mean of observed values.

#### Formula

`NSE=1−∑i=1n(Qo[i]−Qo)2∑i=1n(Qo[i]−Qm[i])2`

The symbols are:

- *Qo*[*i*] is the observed value at timestep *i*.
- *Qm*[*i*] is the simulated value at timestep *i*.
- $\overline{Q\_o}$ is the mean of observed values.
- *n* is the number of timesteps.

#### Optimisation

- The original range is (−∞, 1], where 1 is a perfect fit.

- NSE is negated, so the objective is −NSE.

- The optimal value is -1.0, where NSE = 1.0.

#### Uses

- NSE is a general-purpose calibration metric.

- It emphasises high flows, because squared errors give more weight to large deviations.

- NSE = 0 means the model performs as well as the mean.

- NSE < 0 means it performs worse.

---

### LNSE - Log Nash-Sutcliffe efficiency

#### Description

LNSE applies a logarithmic transformation to flows before calculating the Nash-Sutcliffe metric. This gives more weight to low flows than NSE.

#### Formula

`LNSE=1−∑i=1n(ln(Qo[i]+ϵ)−ln(Qo+ϵ))2∑i=1n(ln(Qo[i]+ϵ)−ln(Qm[i]+ϵ))2`

The constant *ϵ* = 0.01 is added to avoid ln (0).

#### Optimisation

- The original range is (−∞, 1], where 1 is a perfect fit.

- LNSE is negated, so the objective is −LNSE.

- The optimal value is -1.0, where LNSE = 1.0.

#### Uses

- LNSE suits studies that need accurate low flows.

- It suits baseflow-dominated catchments, and water quality or ecological flow studies.

- It reduces the influence of extreme high flows.

---

### RMSE - Root mean square error

#### Description

RMSE measures the average magnitude of errors between observed and simulated values. Squaring gives more weight to larger errors.

#### Formula

`RMSE=n1∑i=1n(Qo[i]−Qm[i])2`

#### Optimisation

- The range is [0, ∞).

- RMSE is already a minimisation metric.

- The optimal value is 0.0, a perfect fit.

#### Uses

- RMSE gives errors in the units of the data.

- It penalises large errors more than MAE and is more sensitive to outliers.

- It is a standard error metric in many fields.

---

### MAE - Mean absolute error

#### Description

MAE measures the average absolute difference between observed and simulated values. Unlike RMSE, it treats all errors proportionally.

#### Formula

`MAE=n1∑i=1n∣Qo[i]−Qm[i]∣`

#### Optimisation

- The range is [0, ∞).

- MAE is already a minimisation metric.

- The optimal value is 0.0, a perfect fit.

#### Uses

- MAE suits data where outliers should not dominate and all errors should be weighted equally.

- It is more robust to extreme values than RMSE.

- It is easier to interpret, as the average error magnitude.

---

### KGE - Kling-Gupta efficiency

#### Description

The Kling-Gupta efficiency (KGE) evaluates correlation, variability bias and mean bias separately. It was developed to address limitations in NSE.

#### Formula

`KGE=1−(r−1)2+(α−1)2+(β−1)2`

The symbols are:

- *r* is the Pearson correlation coefficient between observed and simulated values.
- `α=σoσm` is the ratio of simulated to observed standard deviations.
- `β=μoμm` is the ratio of simulated to observed means.

#### Optimisation

- The original range is (−∞, 1], where 1 is a perfect fit.

- KGE is negated, so the objective is −KGE.

- The optimal value is -1.0, where KGE = 1.0.

#### Uses

- KGE gives a balanced assessment of three model aspects:
    - **Correlation** (timing and dynamics)
    - **Variability** (capturing the spread)
    - **Bias** (volume errors)

- Many recent hydrological studies prefer it to NSE.

- It is less sensitive to systematic bias than NSE.

- It helps diagnose specific model deficiencies.

---

### PBIAS - Percent bias

#### Description

Percent bias (PBIAS) measures the average tendency of simulated values to be larger or smaller than observed values. Positive values indicate overestimation, and negative values underestimation.

#### Formula

`PBIAS=100×∑i=1nQo[i]∑i=1n(Qm[i]−Qo[i])`

#### Optimisation

- The range is (−∞, ∞), where 0 is no bias.

- The absolute value is taken, so the objective is |PBIAS|.

- The optimal value is 0.0.

#### Uses

- PBIAS is a simple measure of volume balance.

- It is easy to interpret, as the percentage over- or under-prediction.

- It is often used with other metrics.

- PBIAS alone does not assess timing or variability.

---

### SDEB - Sorted data error with bias

#### Description

SDEB combines temporal error (SD), distributional error (SE) and volume bias (B). It applies a square-root transformation to balance emphasis between high and low flows. It compares chronological sequences and flow duration curves.

#### Formula

`SDEB = (0.1 × SD + 0.9 × SE) × B`

The terms are:

**Temporal error (SD)**:
`SD=∑i=1n(Qo[i]−Qm[i])2`

**Distributional error (SE)**:
`SE=∑i=1n(Ro[i]−Rm[i])2`

*Ro* and *Rm* are observed and simulated values sorted in ascending order (exceedance).

**Bias penalty (B)**:
`B=1+∑i=1nQo[i]∣∑i=1nQo[i]−∑i=1nQm[i]∣`

#### Optimisation

- The range is [0, ∞).

- SDEB is already a minimisation metric.

- The optimal value is 0.0, a perfect fit.

#### Uses

- SDEB weights flow distribution at 90% and timing at 10%.

- The square-root transformation reduces the dominance of high flows.

- It suits matching flow duration curves.

- The bias penalty brings volume balance into the objective.

- It suits applications where flow distribution matters, such as hydropower and ecology.

#### Special features

- SDEB uses lazy caching for efficiency.

- The multiplicative bias term penalises volume errors.

---

### PEARS\_R - Pearson’s correlation coefficient

#### Description

Pearson’s R measures the linear correlation between observed and simulated values. It assesses how well the model captures the dynamics and timing of the observed data, independent of bias or scale.

#### Formula

`r=∑i=1n(Qo[i]−Qo)2×∑i=1n(Qm[i]−Qm)2∑i=1n(Qo[i]−Qo)(Qm[i]−Qm)`

The symbols are:

- $\overline{Q\_o}$ is the mean of observed values.
- $\overline{Q\_m}$ is the mean of simulated values.

#### Optimisation

- The original range is [−1, 1], where 1 is a perfect positive correlation.

- R is negated, so the objective is −*r*.

- The optimal value is -1.0, where R = 1.0.

#### Uses

- Pearson’s R focuses on timing and dynamics, not volume.

- It is insensitive to systematic bias, so a high R can accompany a large bias.

- It is insensitive to differences in scale.

- It is best used with other metrics, such as PBIAS for volume balance.

- It suits pattern matching.

- R > 0.9 is a very high correlation.

- R > 0.7 is a high correlation.

- R > 0.5 is a moderate correlation.

#### Limitations

- Pearson’s R does not penalise differences in bias or variability.

---

### Summary table

| Objective | Config name | Optimal | Emphasises |
| --- | --- | --- | --- |
| NSE | `NSE` | -1.0 | High flows |
| LNSE | `LNSE` | -1.0 | Low flows |
| RMSE | `RMSE` | 0.0 | Large errors |
| MAE | `MAE` | 0.0 | All errors equally |
| KGE | `KGE` | -1.0 | Correlation + variability + bias |
| PBIAS | `PBIAS` | 0.0 | Volume balance only |
| SDEB | `SDEB` | 0.0 | Flow distribution + timing |
| PEARS\_R | `PEARS_R` | -1.0 | Timing/dynamics only |

---

### Configuration example

Name the objective function in the calibration INI file:

```
objective_function = KGE
```

Valid options are `NSE`, `LNSE`, `RMSE`, `MAE`, `KGE`, `PBIAS`, `SDEB` and `PEARS_R`.

---

### Recommendations

#### For general hydrological calibration

- `SDEB` is the first choice because it gives a balanced assessment.

- `KGE` is an alternative that gives a balanced assessment.

- `NSE` is a widely used alternative.

#### For low-flow focused applications

- `LNSE` is the first choice because it emphasises baseflow.

- `SDEB` is an alternative that balances high and low flows.

#### For volume balance

- Use `PBIAS` with other metrics.

#### For timing matching

- `PEARS_R` is the first choice because it focuses on timing.

#### For error measurement

- `MAE` is less sensitive to outliers.

- `RMSE` is more sensitive to large errors.
