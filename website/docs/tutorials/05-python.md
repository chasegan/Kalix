---
title: "Tutorial 5 — Running Kalix from Python"
---

# Tutorial 5 — Running Kalix from Python

This is Tutorial 5 of the Kalix tutorial series. You will run a Kalix simulation from Python with the `kalix` package, read the outputs as pandas DataFrames and plot them. The tutorial takes about 20 minutes.

## The model

We write a Jupyter notebook that sits next to the model file. It does four things:

- It runs the simulation with one line, `kalix.simulate(...)`.

- It reads the output into a pandas DataFrame.

- It plots simulated against observed flow.

- As a bonus, it switches the output to Kalix's native Pixie format for faster, smaller files.

Analysis, scripting and notebook workflows built on Kalix start from these steps.

<figure markdown>
![](../assets/tutorials-05-python/image.png)
<figcaption>The tutorial notebook in JupyterLab imports kalix, runs the model and reads the results.</figcaption>
</figure>

## Prerequisites

- **Kalix software and the tutorial files.** See [Tutorial 1 — Your first model](01-first-model.md).

- **Tutorial 3 or its concepts.** See [Tutorial 3 — Relative paths and trailhead paths](03-paths.md). We start from a project laid out the same way, with a shared `data/` folder and a model in `models/baseline/`.

- **Python 3.11 or newer** with Jupyter installed.

- **Tutorial files.** Download the `005/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/005). The repository also holds a completed `analysis.ipynb` if you would rather read than type along.

## Project layout

```
005/
├── data/
│   ├── climate_data.csv
│   ├── observed.csv
│   ├── rain_north.csv
│   ├── rain_central.csv
│   └── rain_south.csv
└── models/
    └── baseline/
        ├── stringybark.ini     ← the model (uses trailhead paths)
        └── analysis.ipynb      ← the notebook we'll write
```

The notebook sits next to the model file on purpose. Keep your scripts and analysis beside the file they operate on so relative paths stay simple.

## Step 1 — Install the `kalix` package

```bash
pip install kalix
```

This installs the kalix Python package, which bundles the Kalix simulation engine as a native extension. You do not need to install the Kalix CLI separately, because the engine runs in-process from Python.

Check it works:

```python
import kalix
print(f"kalix version: {kalix.__version__}")
```

## Step 2 — Open a notebook in the model folder

```bash
cd models/baseline
jupyter lab
```

This launches JupyterLab with `models/baseline/` as its working directory, so relative paths in the notebook resolve against that folder.

Create a new notebook and call it `analysis.ipynb`.

## Step 3 — Run the model from Python

Import the packages and make a single call:

```python
import kalix
import pandas as pd

kalix.simulate("stringybark.ini", output_file="results.csv")
```

`kalix.simulate()` runs the INI model in-process and writes the requested outputs to `results.csv`. It takes the format from the file extension.

## Step 4 — Read the output and plot it

Kalix writes an ordinary time-indexed CSV, which pandas reads directly:

```python
sim = pd.read_csv("results.csv", parse_dates=[0], index_col=0)
sim.head()
```

You should see one column for each output series declared in the model's `[outputs]` block. Our model has six: the Sacramento total flow, its three runoff components, the link flow and the gauge total flow.

Now plot simulated against observed flow:

```python
import matplotlib.pyplot as plt

obs = pd.read_csv("../../data/observed.csv", parse_dates=["Date"], index_col="Date")

fig, ax = plt.subplots(figsize=(10, 4))
window = slice("1989-01-01", "1990-12-31")
sim.loc[window, "node.0002_ga_widebridge.dsflow"].plot(ax=ax, label="simulated", linewidth=1.2)
obs.loc[window, "obs"].plot(ax=ax, label="observed", alpha=0.7, linewidth=1.0)
ax.set_ylabel("Flow (ML/day)")
ax.set_title("Stringybark Creek — simulated vs observed (1989–1990)")
ax.legend();
```

<figure markdown>
![](../assets/tutorials-05-python/image_1.png)
<figcaption>Simulated (blue) against observed (orange) flow at Widebridge, 1989 to 1990.</figcaption>
</figure>

## Step 5 (bonus) — Pixie format

Kalix's native output format is Pixie. It stores compressed time series in a single `.pxy` file. It is much smaller and faster to read than CSV for large runs, such as many nodes over several decades. The difference is not visible in this 30-year, 6-output example, but the syntax is the same.

To switch the output, give the output file a `.pxy` extension:

```python
kalix.simulate("stringybark.ini", output_file="results.pxy")
```

Read it back with `kalix.read_pixie()`:

```python
sim_pxy = kalix.read_pixie("results.pxy")
sim_pxy.head()
```

The DataFrame has the same shape as the CSV version, but the index is now a tz-aware UTC `DatetimeIndex`. It is named `"date"` or `"datetime"`, the same as the CSV column. The standard pandas and matplotlib tools then work the same way.

<figure markdown>
![](../assets/tutorials-05-python/image_2.png)
<figcaption>Results read from results.pxy, indexed by UTC timestamps.</figcaption>
</figure>

## Experiments

- **Add a mass-balance report.** Pass `mass_balance="mbal.txt"` to `kalix.simulate(...)` to write a plain-text report of inflows, outflows and storage changes alongside the time series output.

- **Loop over scenarios.** Write a Python loop that varies a scale factor on the rainfall expression, runs each scenario and stacks the resulting DataFrames into a single multi-column DataFrame for comparison.

- **Round-trip your own data.** Use `kalix.write_pixie(path, df)` to save any pandas DataFrame with a UTC `DatetimeIndex` in Pixie format. This is useful for sharing pre-processed inputs between models.

## Next tutorials

- [Tutorial 4 — Running Kalix from the commandline](04-commandline.md) covers driving Kalix from a terminal instead of Python. This is a complementary skill for batch runs and CI pipelines.

The `kalix` Python package is on PyPI at [pypi.org/project/kalix](http://pypi.org/project/kalix). The package README documents the current features and API.
