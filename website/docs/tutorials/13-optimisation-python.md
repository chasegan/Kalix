---
title: "Tutorial 13 — Optimisation from Python"
---

# Tutorial 13 — Optimisation from Python

This is Tutorial 13 of the Kalix tutorial series. You will run the same Stringybark Creek calibration as Tutorial 12, but from Python with `kalix.optimise()`. You read the result back as a dictionary, then simulate and plot the calibrated model in a notebook. It takes about 20 minutes.

## The model

You will build a Jupyter notebook that calibrates the Stringybark catchment model in one call, shows the optimised parameters as a pandas object, and plots the calibrated simulation over the observed record. It is the Python counterpart to Tutorial 12's command-line workflow, suited to analysis, with the same optimisation and the same config file.

<figure markdown>
![](../assets/tutorials-13-optimisation-python/image.png)
<figcaption>The notebook imports kalix, then makes one call to kalix.optimise().</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-13-optimisation-python/image_1.png)
<figcaption>The result shows the calibrated model against the observed record.</figcaption>
</figure>

## Prerequisites

- Complete [Tutorial 12 — Optimisation from the commandline](01-first-model.md) first. We reuse its optimisation config and model, so its concepts (terms, statistics, parameter ranges, algorithms) apply here. This tutorial changes only how you launch the run.

- Complete [Tutorial 5 — Running Kalix from Python](05-python.md). We build on its `pip install kalix` package and its `simulate()` / pandas / matplotlib pattern.

- You need Python 3.11 or newer with Jupyter installed.

- Download the `013/` folder of tutorial files from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/013). It includes a completed `analysis.ipynb` if you would rather skim than type along.

## Project layout

```
013/
├── data/
│   ├── climate_data.csv
│   └── observed.csv
└── models/
    ├── stringybark.ini              # the starting model
    ├── optimisation_config.ini      # the calibration recipe (same as Tutorial 12)
    └── analysis.ipynb               # the notebook we'll write
```

The notebook sits next to the model and config files, so the relative paths in the config (`../data/observed.csv`) and in the notebook resolve. Launch Jupyter from `013/models/`.

## The CLI command and the Python call

The `kalix` Python package mirrors the CLI. Tutorial 12 used this command:

```bash
kalix optimise optimisation_config.ini stringybark.ini -s stringybark_calibrated.ini
```

In Python it becomes this call:

```python
result = kalix.optimise(
    "optimisation_config.ini",
    model_file="stringybark.ini",
    save_model="stringybark_calibrated.ini",
)
```

Both take the same three pieces: the config, the model, and where to save the calibrated model. The CLI prints a summary to the terminal, while Python returns the results as a dictionary you can work with directly.

Everything from [Tutorial 12 — Optimisation from the commandline](01-first-model.md) still applies. The `[optimisation]`, `[term.*]`, and `[parameters]` sections of the config are read the same way. To change the algorithm, statistic, or parameter ranges, edit `optimisation_config.ini`, not the Python.

## Step 1 — Open a notebook in the model folder

Open the `013/models` folder in a Jupyter Notebook editor (e.g. VSCode or Jupyter Lab). Create a new notebook called `analysis.ipynb`.

## Step 2 — Import Kalix and check the version

```python
import kalix
import pandas as pd

print(f"kalix version: {kalix.__version__}")
```

The optimiser runs in-process from the `kalix` package. You do not need the Kalix CLI installed separately for this tutorial.

## Step 3 — Run the optimisation

```python
result = kalix.optimise(
    "optimisation_config.ini",
    model_file="stringybark.ini",
    save_model="stringybark_calibrated.ini",
)
```

The arguments mirror the CLI:

- The first positional argument is the config file.

- `model_file=` is the model to calibrate. It overrides any `model_file` set inside the config.

- `save_model=` writes the calibrated model to disk. It is optional, and the returned dictionary holds the calibrated model either way.

By default, `kalix.optimise()` prints a progress line while it runs. In a notebook it updates a single line in place (evaluations, best objective, elapsed time). The 60,000-evaluation run takes roughly 30 seconds.

<figure markdown>
![](../assets/tutorials-13-optimisation-python/image_2.png)
<figcaption>The progress line under the cell shows evaluations, best objective and elapsed time.</figcaption>
</figure>

To handle progress callbacks yourself, pass `progress=<callable>` into the function. Kalix calls it once per generation with a dict (`n_evaluations`, `best_objective`, `elapsed_seconds`) and suppresses the built-in line. Pass `progress=False` for no progress output.

## Step 4 — Inspect the result

`kalix.optimise()` returns a dictionary that summarises the run:

```python
print(f"success:        {result['success']}")
print(f"message:        {result['message']}")
print(f"evaluations:    {result['n_evaluations']}")
print(f"best objective: {result['best_objective']:.3f}")
```

```
success:        True
message:        Optimisation completed successfully
evaluations:    60000
best objective: 22498.867
```

The table lists every key in the dictionary:

| Key | Contents |
| --- | --- |
| `best_objective` | The best objective value found (float, lower is better). |
| `n_evaluations` | Number of model runs performed (int). |
| `success` | Whether the optimiser terminated successfully (bool). It is always `True`, because `kalix.optimise()` raises an error when no candidate could be run. |
| `message` | The optimiser's termination message (str). |
| `parameters` | The optimised parameters as a `{target: physical_value}` dict. |
| `parameters_from_ratios` | The parameters that mapped ratios set, as an `{address: value}` dict. It is empty when no ratio is mapped. |
| `optimised_model_ini` | The calibrated model serialised back to an INI string. |

Differential Evolution is stochastic, so your `best_objective` and parameters will differ slightly from the values shown here. To make a run reproducible, add `random_seed = 42` to the `[optimisation]` section of the config.

## Step 5 — The parameters as a DataFrame

`parameters` is a plain dict, so pandas reads it directly:

```python
params = pd.Series(result["parameters"], name="value").to_frame()
params
```

You get a table of all 18 optimised values, indexed by target (e.g. `node.0001_sc_stringybark.lztwm`, `node.0001_sc_stringybark.rf_bias`). From here you can use ordinary pandas to sort it, export it, or compare parameter sets across several calibrations.

<figure markdown>
![](../assets/tutorials-13-optimisation-python/image_3.png)
<figcaption>The 18 calibrated parameters as a pandas DataFrame.</figcaption>
</figure>

## Step 6 — Simulate and plot the calibrated model

`save_model=` has already written `stringybark_calibrated.ini`. It is an ordinary model file, so simulate it with `kalix.simulate()` as in Tutorial 5, then plot it over the observed record:

```python
kalix.simulate("stringybark_calibrated.ini", output_file="calibrated_results.csv")

sim = pd.read_csv("calibrated_results.csv", parse_dates=[0], index_col=0)
obs = pd.read_csv("../data/observed.csv", parse_dates=["Date"], index_col="Date")
```

```python
import matplotlib.pyplot as plt

fig, ax = plt.subplots(figsize=(10, 4))
window = slice("1989-01-01", "1990-12-31")
sim.loc[window, "node.0001_sc_stringybark.ds_1"].plot(ax=ax, label="calibrated", linewidth=1.2)
obs.loc[window, "obs"].plot(ax=ax, label="observed", alpha=0.7, linewidth=1.0)
ax.set_ylabel("Flow (ML/day)")
ax.set_title("Stringybark Creek — calibrated vs observed (1989–1990)")
ax.legend();
```

The calibrated simulation should track the observed hydrograph more closely than the starting model did.

<figure markdown>
![](../assets/tutorials-13-optimisation-python/image_4.png)
<figcaption>Calibrated simulation (blue) against the observed record (orange), 1989 to 1990.</figcaption>
</figure>

## Step 7 (bonus) — The calibrated model as a string

The returned dict also holds the calibrated model as INI text under `optimised_model_ini`. This is the same content that `save_model=` wrote to disk:

```python
print(result["optimised_model_ini"])
```

Use it to keep the calibrated model in memory, without a round-trip through a file. You can log it, diff it against the starting model, or pass it on.

## Experiments

- **Loop over scenarios.** Wrap `kalix.optimise()` in a loop that varies something between runs (e.g. the objective `statistic`, or `termination_evaluations`), and stack each run's `parameters` into a single DataFrame for comparison.

- **Compare statistics.** Point the config's `statistic` at `ONE_MINUS_LNSE` instead of `SDEB`, re-run, and plot both calibrated hydrographs against observed to see how the low-flow fit changes.

- **Make runs reproducible.** Add `random_seed = 42` to the config's `[optimisation]` section and confirm that two runs return identical `best_objective` values.

## Next tutorials

- [Tutorial 12 — Optimisation from the commandline](01-first-model.md) is the command-line counterpart to this tutorial. The CLI suits batch runs and automation, and Python suits analysis. Tutorials 4 and 5 show the same split.

The `kalix` Python package is on PyPI at [pypi.org/project/kalix](http://pypi.org/project/kalix). The package README documents its current features and API.
