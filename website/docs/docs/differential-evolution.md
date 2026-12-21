---
title: "Differential Evolution (DE)"
---

# Differential Evolution (DE)

## Summary

A Rust crate for DE already exists:

- <https://docs.rs/differential-evolution/latest/differential_evolution/>

## Full description

Differential Evolution (DE) is a population-based optimisation algorithm designed to solve complex, non-linear and non-differentiable continuous optimisation problems. Rainer Storn and Kenneth Price developed it in 1995. It has gained popularity because it is simple, efficient and robust.

DE has these features:

- **Population-based.** DE maintains a population of candidate solutions, which allows parallel exploration of the search space.

- **Self-organising.** The algorithm adapts its search strategy to the population's distribution, so it needs little parameter tuning.

- **Mutation strategy.** DE generates new candidate solutions from vector differences between randomly selected population members, which promotes diversity and exploration.

- **Crossover.** The algorithm combines information from multiple solutions to create offspring, balancing exploration and exploitation.

- **Selection.** DE uses a simple one-to-one selection mechanism, which ensures that the population improves or maintains its quality over generations.

The basic DE algorithm follows these steps:

1. Initialise a population of candidate solutions randomly within the search space.

2. For each member of the population:
   - Select three distinct individuals from the population.
   - Create a mutant vector by adding the weighted difference of two vectors to a third.
   - Perform crossover between the mutant vector and the current individual.
   - Evaluate the fitness of the resulting trial vector.
   - Replace the current individual with the trial vector if it performs better.

3. Repeat steps 2-3 until a termination criterion is met, such as a maximum number of iterations or a desired fitness.

Applications of DE include engineering design, machine learning and financial modelling. DE is a popular choice among researchers and practitioners because it is effective at finding global optima, even in complex, multimodal landscapes.
