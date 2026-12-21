---
title: "Optimisation"
---

# Optimisation

Kalix’s in-built optimisation tools support calibration and general optimisation tasks.

Several optimisation algorithms are available. Each makes a different trade-off between robustness and optimisation efficiency. SCE is a good choice for difficult problems where a high number of model evaluations is acceptable. DE is more efficient at finding good solutions quickly, but is not as thorough as SCE.

|  |  |
| --- | --- |
| Algorithm |  |
| SCE-UA | [Shuffled Complex Evolution (SCE)](sce.md) |
| DE | [Differential Evolution (DE)](differential-evolution.md) |
|  | Not implemented yet (below) |
| SC-SAHEL | Shuffled Complex Self Adaptive Hybrid Evolution (SC-SAHEL) |
| DREAM | [Dream](dream.md) |

## Optimisable parameters

Optimisations are defined against parameter addresses. An address names a model constant (`const.*`) or a node parameter (`node.<name>.<param>`). [Optimisable parameters](optimisable-parameters.md) is the full reference for what can be tuned, with typical search ranges.

## Objective functions

See [Objective functions](objective-functions.md).

## Pages

- Reparameterisations (no page yet)
- [Objective functions](objective-functions.md)
- [Shuffled Complex Evolution (SCE)](sce.md)
- Shuffled Complex Self Adaptive Hybrid Evolution (SC-SAHEL) (no page yet)
- [Differential Evolution (DE)](differential-evolution.md)
- [Dream](dream.md)
- [Covariance Matrix Adaptation Evolution Strategy (CMA-ES)](cma-es.md)
