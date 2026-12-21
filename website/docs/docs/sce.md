---
title: "Shuffled Complex Evolution (SCE)"
---

# Shuffled Complex Evolution (SCE)

## Implementation

SCE implementations differ in small details, such as the automatic calculation of metaparameters, elitism and behaviour at the parameter bounds. These details can be important.

The Kalix implementation follows that of Fors, as set out below.

### Main algorithm

1. Input parameters:
   1. `n_complexes` (mandatory)
   2. `termination_evaluations` (mandatory)
   3. `n_params` (defined by problem)
   4. `n_threads` (optional)
   5. `random_seed` (optional)

2. Compute metaparameters:
   1. `m = 2 * n_params + 1` = number of points per complex
   2. `s = n_complexes * m` = total size of population across all complexes
   3. `b = m` = number of breeding iterations in the Competitive Complex Evolution (CCE) algorithm
   4. `p = n_params + 1` = number of parents in the simplex
   5. `elitism = 1` = weighting scheme (1 → trapezoidal weighting per Duan et al. 1994)

3. Use the **Latin hypercube sampling** method to generate random parameters for all `s` members of the initial population.

4. Evaluate the objective function for all `s` members. Record the total number of evaluations done, `n_evaluations = s`.

5. Sort the members from best to worst (lowest to highest objective value). Record the best solution.

6. Use the **round robin** method to divide the population into `n_complexes` complexes. Member number `i` goes into complex number `i % n_complexes`. Each new complex then has `m` members.

7. While `n_evaluations < termination_evaluations`, iterate:
   1. Run the CCE algorithm on each complex independently, sequentially or in parallel, to evolve it. Each complex then has some different members, and all their objective function values are evaluated.
   2. Add the evaluations done in evolving the complexes, `n_evaluations = n_evaluations + new_evaluations`.
   3. Combine the members from all complexes into a single population of `s` members.
   4. Sort the members from best to worst (lowest to highest objective value). Record the best solution.
   5. Use the **round robin** method to divide the population into `n_complexes` complexes. Member number `i` goes into complex number `i % n_complexes`. Each new complex then has `m` members.
   6. Begin the next iteration.

8. Report the best solution.

### CCE algorithm

1. Apply `b` breeding iterations to the given complex. In this implementation `b = m`, so there are as many breeding iterations as complex members. Each breeding iteration has the following steps:
   1. Use the **trapezoidal selection** method to select `p` members, called a simplex, from the current complex. In this implementation the simplex contains just over half of the complex members. Trapezoidal selection works as follows:
      1. Make a new list of all the complex members, sorted by objective value from best to worst (lowest to highest). Calculate a selection weight for each complex member, `weight[i] = pow(n - i, elitism)`. Here `n` is the number of complex members. The index `i` counts from 0.
      2. Randomly select `p` members, without replacement, to form the simplex.
   2. Sort the simplex members from best to worst (lowest to highest). Note the worst objective value in the simplex, `obj_worst`.
   3. Calculate the **centroid point** of the simplex, ignoring the worst member. The centroid is the mean value of each model parameter across all members except the worst.
   4. Calculate the **reflection point** by reflecting the worst point across the centroid, to the other side of it.
   5. Calculate a **random point** by assigning each parameter a random value from anywhere in its range.
   6. Calculate the **contraction point**, which is halfway between the worst point and the centroid.
   7. Set the proposed parameters to the reflection point. If the reflection point is invalid (outside the parameter bounds), set them to the random point instead. Evaluate the objective function. If `obj_proposed` is better than `obj_worst`, replace the worst simplex member in the complex with the proposal.
   8. Otherwise set the proposed parameters to the contraction point and evaluate the objective function. If `obj_proposed` is better than `obj_worst`, replace the worst simplex member in the complex with the proposal.
   9. Otherwise, as a last resort, calculate a **new random point** by assigning each parameter a random value from anywhere in its range, and evaluate the objective function. Replace the worst simplex member in the complex with the proposal, whether or not `obj_proposed` is better than `obj_worst`.

2. After `b` breeding iterations, return the updated complex to the main algorithm.

## Planned improvements

The Fors implementation is not final. For example, it becomes very inefficient late in the optimisation.

## Modern variations

- Chu, Gao and Sorooshian published a paper in 2010. The paper is attached below.

  [Chu 2010 - Water Resources Research - Improving the shuffled complex evolution scheme for optimization of complex.pdf](../assets/docs-optimisation-algorithms-sce/Water_Resources_Research_-_2010_-_Chu_-_Improving_the_shuffled_complex_evolution_scheme_for_optimization_of_complex.pdf)

- Sorooshian produced Shuffled Complex Self Adaptive Hybrid Evolution (SC-SAHEL) in 2020. It combines multiple evolutionary algorithms within an SCE framework, which is a lot of work to code.

- Researchers at Victoria University made improvements that benchmark well against basic test functions.

  [Muttil 2008 - Shuffled Complex Evolution Model Calibrating Algorithm.pdf](../assets/docs-optimisation-algorithms-sce/08_-_Shuffled_Complex_Evolution_Model_Calibrating_Algor_.pdf)

## References

<https://www.mathworks.com/matlabcentral/fileexchange/7671-shuffled-complex-evolution-sce-ua-method>
