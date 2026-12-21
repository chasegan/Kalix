---
title: "Tutorial 12 — Optimisation from the commandline"
---

# Tutorial 12 — Optimisation from the commandline

This is Tutorial 12 of the Kalix tutorial series. You will calibrate the Stringybark Creek model from a terminal with `kalix optimise`. You will read an optimisation config file, watch the live convergence plot and save a calibrated model that is ready to run. It takes about 20 minutes.

## The model

The result is a command-line calibration of the Stringybark catchment model. You give `kalix optimise` an optimisation config file and a model file. The Differential Evolution optimiser tunes 18 parameters against an observed flow record. You watch it converge in the terminal and write a calibrated model file that is ready to simulate.

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image.png)
<figcaption>A calibration run in the terminal: progress bar, convergence plot and best objective so far.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image_1.png)
<figcaption>The finished run: 60,000 evaluations in 34.5 s, best objective 21,441.6.</figcaption>
</figure>

## Prerequisites

- **Optimisation in the GUI.** You should already have run a calibration in Kalix IDE. An earlier optimisation tutorial will cover this, but it is not yet published. You should understand the basic idea of parameters, an objective statistic and an observed series to fit against. Here we move the same workflow to the command line.

- **Tutorial 4.** Complete [Tutorial 4 — Running Kalix from the commandline](04-commandline.md) first. We reuse the `kalix` CLI and the same project conventions (trailhead paths, `kalix sim`).

- **Kalix CLI.** Install it from [Downloads](../downloads.md). Verify with `kalix --version` in a fresh terminal.

- **Tutorial files.** Download the `012/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/012).

## Project layout

```
012/
├── data/
│   ├── climate_data.csv             # rain_mm + pet_mm
│   └── observed.csv                 # obs — the streamflow we calibrate against
└── models/
    ├── stringybark.ini              # the starting model
    ├── optimisation_config.ini      # the calibration recipe
    └── stringybark_calibrated.ini   # the result (we'll regenerate this)
```

The model uses trailhead paths (`^/data/...`), so it runs from any depth, as you set up in Tutorial 3. Run all the commands below from `012/models/`.

## The two files

Calibration on the command line needs two files:

1. **The model file** (`stringybark.ini`) is the model being calibrated. It is an ordinary Kalix model with starting parameter values. The optimiser overwrites the parameters listed in the config and leaves everything else unchanged.

2. **The optimisation config** (`optimisation_config.ini`) is the recipe. It names the parameters to tune, their ranges, the observed data, the objective and the algorithm.

`kalix simulate` in Tutorial 4 took a single model file. `kalix optimise` takes the config and the model.

## Anatomy of the optimisation config

Open `optimisation_config.ini`. It has three parts.

### The `[optimisation]` section for the algorithm

```ini
[optimisation]
objective_expression = term1
algorithm = DE
de_cr = 0.9
population_size = 50
de_f = 0.8
termination_evaluations = 60000
n_threads = 12
```

The lines are:

- `objective_expression = term1` is the quantity to minimise. It refers to a term defined below. It is an expression, so you can combine several terms for multi-objective calibration, for example `0.5*term1 + 0.5*term2`.

- `algorithm = DE` sets the search algorithm. Kalix supports several, including `DE` (Differential Evolution), `CMAES` (CMA-ES) and `SCE` (Shuffled Complex Evolution).

- `de_cr = 0.9` and `de_f = 0.8` are DE's crossover rate and differential weight. The defaults are 0.9 and 0.8. Leave them unless you have a reason to change them.

- `population_size = 50` is the number of candidate parameter sets that DE keeps in each generation.

- `termination_evaluations = 60000` stops the search after this many model runs. More evaluations give a more thorough search but a longer run.

- `n_threads = 12` evaluates candidates in parallel on this many threads. Set it near your CPU's core count.

`de_cr`, `de_f`, `n_threads` and `random_seed` are optional. Kalix uses the default for a setting that is absent or blank. It refuses a setting that it cannot read, such as `n_threads = four`, with an error that names the line.

### The `[term.term1]` section for the objective

```ini
[term.term1]
simulated = node.0001_sc_stringybark.ds_1
observed_file = ../data/observed.csv
observed_series = 1
statistic = SDEB
```

A **term** pairs a simulated series with an observed one and scores the fit:

- `simulated = node.0001_sc_stringybark.ds_1` is the model output to compare. It is the same series you would list under `[outputs]` to record, and `stringybark.ini` records it.

- `observed_file = ../data/observed.csv` is the observed data, as a relative path from the config folder.

- `observed_series = 1` selects the value column. It is a 1-based index over the value columns. The date column does not count, so `1` is the `obs` column. You can also name the column, as in `observed_series = obs`.

- `statistic = SDEB` sets the goodness-of-fit measure. Every Kalix statistic is framed so that lower is better and 0 is perfect. The options are:

| Name | Meaning |
| --- | --- |
| `SDEB` | Sorted Data Error with Bias. It blends timing error, flow-distribution error and a bias penalty. It is a general-purpose default. |
| `ONE_MINUS_NSE` | 1 − Nash–Sutcliffe Efficiency. |
| `ONE_MINUS_LNSE` | 1 − log-NSE. It emphasises low flows. |
| `ONE_MINUS_KGE` | 1 − Kling–Gupta Efficiency. |
| `ONE_MINUS_PEARS_R` | 1 − Pearson correlation. |
| `RMSE` | Root mean square error. |
| `MAE` | Mean absolute error. |
| `ABS_PBIAS` | Absolute percent bias. |

### The `[parameters]` section for the tuned parameters

```ini
[parameters]
node.0001_sc_stringybark.adimp = log_range(g(1),1E-05,0.15)
node.0001_sc_stringybark.lzfpm = log_range(g(2),1,300)
...
node.0001_sc_stringybark.laguh = lin_range(g(17),0,3)
node.0001_sc_stringybark.rf_bias = lin_range(g(18),0.7,1.3)
```

Each line maps a model property to a search range driven by a **gene** `g(n)`:

- The left side is the address of the parameter to optimise. It is the same dotted path you would use anywhere else in Kalix. Here we tune the 17 Sacramento parameters and `rf_bias`, a rainfall bias-correction factor on the node. In the saved model `rf_bias` appears as the leading multiplier on the `rain =` expression, which links back to the expressions you wrote in Tutorial 2.

- `g(n)` is the *n*-th optimisation variable. It is a normalised value in `[0, 1]` that the algorithm searches. Each gene is used once.

- `log_range(g(n), min, max)` searches logarithmically between `min` and `max`. This suits parameters that span orders of magnitude, such as storage capacities and rate constants.

- `lin_range(g(n), min, max)` searches linearly. This suits parameters with a natural additive scale, such as `laguh` (lag, 0–3 days) and `rf_bias` (0.7–1.3).

The [optimisation reference](../docs/optimisation.md) describes the config in full.

## Step 1 — Verify the command

From `012/models/`, check the subcommand and its flags:

```bash
kalix help optimise
```

```
Run parameter optimisation

Usage: kalix optimise [OPTIONS] <CONFIG_FILE> [MODEL_FILE]

Arguments:
  <CONFIG_FILE>  Path to the optimisation configuration file (.ini)
  [MODEL_FILE]   Path to the model file (.ini). Overrides model_file in config if specified

Options:
  -s, --save-model <SAVE_MODEL>     Path to save the optimised model file (.ini)
  -q, --quiet                       Suppress terminal output and plotting
  -r, --report-frequency <N>        Plot updates every N evaluations [default: 20]
  -p, --profile                     Report execution time profile
  -h, --help                        Print help
```

## Step 2 — Run the optimisation

```bash
kalix optimise optimisation_config.ini stringybark.ini -s stringybark_calibrated.ini
```

The command has three arguments:

- `optimisation_config.ini` is the config.

- `stringybark.ini` is the model to calibrate.

- `-s stringybark_calibrated.ini` names the file for the calibrated model. Without `-s`, the optimiser still runs and reports results but writes no file.

Kalix first prints what it parsed, so you can check the setup before the search starts:

```
Loading optimisation configuration: optimisation_config.ini
Objective expression: term1
Terms (1):
  term1 = SDEB(node series 'node.0001_sc_stringybark.ds_1', obs '../data/observed.csv')
Algorithm: DE
Population size: 50
Termination evaluations: 60000
Number of parameters: 18
Loading model: stringybark.ini
Term 'term1': loaded 10958 observed points from ../data/observed.csv

=== Starting Optimisation ===
```

## Step 3 — Watch the convergence

As it runs, Kalix draws a live convergence plot in the terminal. The plot shows the best objective value (vertical axis) against evaluations (horizontal axis), with a progress bar and a running best score. The curve drops steeply at first and then flattens as the search converges.

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image.png)
<figcaption>The optimiser mid-run: progress bar, convergence plot and best objective so far.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image_1.png)
<figcaption>The finished run: 60,000 evaluations in 34.5 seconds.</figcaption>
</figure>

The whole 60,000-evaluation run finishes in about 35 seconds on a 12-thread machine. Each model run takes only a few milliseconds, and `n_threads` evaluates many in parallel. For a clean run with no plotting (e.g. for logging), add `-q`.

## Step 4 — Read the results summary

When the run finishes, Kalix prints a summary. It gives the final objective value, the optimised genes (normalised `[0,1]`) and the same parameters as physical values, which are the numbers that go into the model.

```
=== Optimisation Complete ===
Status: SUCCESS
Message: Optimisation completed successfully
Function evaluations: 60000
Best objective value: 21860.969497

Optimized Parameters (physical values):
  node.0001_sc_stringybark.adimp = 0.023690
  node.0001_sc_stringybark.lzfpm = 73.962576
  ...
  node.0001_sc_stringybark.laguh = 1.847684
  node.0001_sc_stringybark.rf_bias = 1.024898

Optimized model written to: stringybark_calibrated.ini
Done!
```

Differential Evolution is stochastic, so your numbers will differ slightly from run to run, and from the file shipped in the repo. To make a run reproducible, add `random_seed = 42` to the `[optimisation]` section.

Check the physical values against their bounds. If a parameter sits at the edge of its `log_range`/`lin_range` bounds, that bound may be too tight. Widen it in the config and re-run.

## Step 5 — Inspect the calibrated model

Open `stringybark_calibrated.ini`. It is a complete, runnable model, identical to `stringybark.ini` except for the tuned parameters:

- The `params = ...` line now holds the optimised Sacramento values.

- The leading multiplier on the `rain = ...` line has changed from the starting value to the calibrated `rf_bias`, for example `rain = 1.024898 * data.climate_data_csv.by_name.rain_mm`.

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image_2.png)
<figcaption>The model before and after optimisation. The rain multiplier and Sacramento parameters change, and the loc lines differ only in spacing.</figcaption>
</figure>

## Step 6 — Simulate the calibrated model

The calibrated file is an ordinary model, so run it as you ran models in Tutorial 4:

```bash
kalix sim stringybark_calibrated.ini -o calibrated_results.csv
```

Load `calibrated_results.csv` and `../data/observed.csv` and overlay them (in the IDE, the Run Manager, or pandas as in Tutorial 5). The calibrated simulation should track the observed hydrograph better than the starting model.

<figure markdown>
![](../assets/tutorials-12-optimisation-cli/image_3.png)
<figcaption>The calibrated simulation (blue) against the observed record (orange), 1999 to 2003, on a square-root axis.</figcaption>
</figure>

## Experiments

Change one thing at a time and re-run.

1. **Swap the objective statistic.** Change `statistic = SDEB` to `ONE_MINUS_LNSE` and re-run. Log-NSE rewards low-flow fit. Compare the recession limbs with the SDEB calibration.

2. **Make the run reproducible.** Add `random_seed = 42` to `[optimisation]`, run twice and confirm that the results are identical.

3. **Change the number of evaluations.** Drop `termination_evaluations` to `10000` for a quick, rough fit, or raise it to `120000` for a more thorough search. Watch the convergence plot to judge whether more evaluations still improve the objective.

4. **Try another algorithm.** Switch `algorithm = DE` to `algorithm = SCE` (add `complexes = 5`) or `algorithm = CMAES` (add `sigma = 0.3`). Compare the final objective values and the convergence.

5. **Hold parameters fixed.** If you trust some parameters, remove their lines from `[parameters]` so that the optimiser searches only the rest.

## Next tutorials

- [**Tutorial 13 — Optimisation from Python**](13-optimisation-python.md) runs the same calibration from a notebook with the `kalix` package, so you can script multi-site calibrations and post-process the results in pandas. The CLI suits batch runs and automation, and Python suits analysis. You saw the same split between [Tutorial 4 — Running Kalix from the commandline](04-commandline.md) and [Tutorial 5 — Running Kalix from Python](05-python.md).

For the full CLI reference, with every command and flag, see [Commandline](../docs/cli.md).
