---
title: "Tutorial 1 — Your first model"
---

# Tutorial 1 — Your first model

This is Tutorial 1 of the Kalix tutorial series. You will build a single-catchment rainfall-runoff model from scratch, run it and plot the result. It takes about 20 minutes.

## The model

The model is a daily rainfall-runoff model of the fictional Stringybark Creek catchment. A Sacramento catchment node feeds a downstream gauge node. The inputs are 30 years of daily rainfall and potential evapotranspiration (PET). By the end you will have a working model file, a simulation and a chart of simulated against observed streamflow.

<figure markdown>
![](../assets/tutorials-01-first-model/image.png)
<figcaption>The finished model in Kalix IDE: the model file on the left, the network schematic on the right.</figcaption>
</figure>

## Prerequisites

You need the Kalix software and the tutorial files.

1. Download Kalix from the [Downloads](../downloads.md) page. Unzip it to a suitable place on your computer and double-click “KalixIDE.exe” to launch it.
2. If needed, check or set the Kalix engine path by following [Specifying the Kalix binary path in KalixIDE](../docs/kalix-binary-path.md).
3. Get the tutorial files from the KalixTutorials repository on GitHub at <https://github.com/chasegan/KalixTutorials>. Click the green “Code” button and choose “Download ZIP”. Unzip the files somewhere suitable. Open the folder in Kalix IDE with “File” > “Open Folder…”.

<figure markdown>
![](../assets/tutorials-01-first-model/image_1.png)
<figcaption>The KalixTutorials repository on GitHub, with Download ZIP under the Code button.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-01-first-model/image_2.png)
<figcaption>The tutorial folder open in Kalix IDE, with the file tree on the left.</figcaption>
</figure>

This tutorial uses the `001/` folder, which holds two files:

- `climate_data.csv` holds daily rainfall and PET (mm/day).
- `observed.csv` holds observed streamflow at the gauge (ML/day).

Put both CSVs in the same folder. We build the model file (`stringybark_sacramento.ini`) from scratch in that folder.

## The dataset

The dataset is a daily time series from 1980-01-01 to 2009-12-31 (30 years) for Stringybark Creek, which has a contributing area of 228 km². Each CSV has a `Date` column and one or more value columns. `climate_data.csv` has two value columns (`rain_mm` and `pet_mm`) and `observed.csv` has one (`obs`).

## Build the model

We build `stringybark_sacramento.ini` one section at a time. Open Kalix IDE and create an empty model file in the same folder as the two CSVs.

### Step 1 — The `[kalix]` section

The `[kalix]` section holds top-level model settings. We use it to fix the simulation period to the 30 years that the data covers.

```ini
[kalix]
start = 1980-01-01
end = 2009-12-31
```

If `start` and `end` are left out, Kalix infers the simulation period from the input data. Setting them records the intended period and lets you simulate a sub-period without changing the data files.

### Step 2 — The `[data]` section

The `[data]` section lists the data files the model loads. A bare filename is resolved relative to the model file's folder.

```ini
[data]
climate_data.csv
observed.csv
```

A single CSV can hold any number of value columns, so the number of files listed does not limit the number of inputs. `climate_data.csv` holds both the rainfall and the PET series. The next step connects each column to its input on the node.

<figure markdown>
![](../assets/tutorials-01-first-model/image_3.png)
<figcaption>The model file with its first two sections: the simulation period and the input files.</figcaption>
</figure>

### Step 3 — A Sacramento catchment node

This step adds a Sacramento rainfall-runoff node. The Sacramento Soil Moisture Accounting model takes daily rainfall and PET and produces a streamflow time series at the catchment outlet.

```ini
[node.0001_sc_stringybark]
type = sacramento
loc = 0, 0
area = 228
rain = data.climate_data_csv.by_name.rain_mm
evap = data.climate_data_alias.by_name.pet_mm
params = 0.0004142901304779964, 295.1180252604823, 64.22582096576602, 0.011943918948409236,
    0.18296246043190736, 80.1146485319097, 0.00002081824375133571, 0.4230630735310133,
    2.042824973102073, 0.000017265523378408665, 0.0007270310630884155, 0.00042495037393813865,
    55.3489022234703, 0.4883581277996281, 12.656562713338905, 411.75021506830683,
    0.9467313285033234
ds_1 = 0002_ga_widebridge
```

Each line does the following:

- `[node.0001_sc_stringybark]` declares a node named `0001_sc_stringybark`. The name is yours to choose, and the rest of the model refers to the node by it.

- `type = sacramento` sets the node type. Sacramento is one of several rainfall-runoff models in Kalix.

- `loc = 0, 0` is the x, y position of the node on the IDE's network canvas. Only the IDE uses it.

- `area = 228` is the catchment area in km². Sacramento outputs are scaled by area to give volumetric flow.

- `rain = data.climate_data_csv.by_name.rain_mm` connects the `rain` input of the node to the `rain_mm` column of `climate_data.csv`. Kalix references a named column of a loaded CSV as `data.<file>_csv.by_name.<column>`. The `.csv` extension becomes `_csv` in the reference.

- `evap = data.climate_data_csv.by_name.pet_mm` connects the `evap` input to the `pet_mm` column of the same file.

- `params = ...` gives the 17 Sacramento parameters. They were calibrated for the tutorial dataset. The optimisation tutorials cover calibration.

- `ds_1 = 0002_ga_widebridge` connects the node's first downstream link to the node `0002_ga_widebridge`, which the next step defines. Flow leaving the Sacramento node travels down this link to that node.

Since Kalix v0.3.1 an input file can be given an alias:

```ini
[data]
climate_alias = climate_data.csv
```

A reference then uses the alias in place of the file name (`climate_data_csv`):

```ini
[node.0001_sc_stringybark]
...
rain = data.climate_alias.by_name.rain_mm
```

### Step 4 — A downstream gauge node

A `gauge` node does not change the flow passing through it. It gives a named point in the network where streamflow can be inspected and recorded. A real gauge is a physical streamflow measurement station, and a gauge node is its equivalent in the model.

```ini
[node.0002_ga_widebridge]
type = gauge
loc = 0, 40
```

Each line does the following:

- `[node.0002_ga_widebridge]` declares the gauge node. The `ds_1` property of the Sacramento node refers to this node.

- `type = gauge` sets the node type. Flow passes through unchanged.

- `loc = 0, 40` places the node below the Sacramento node on the IDE's canvas.

<figure markdown>
![](../assets/tutorials-01-first-model/image_4.png)
<figcaption>Both nodes defined: the Sacramento catchment drains to the Widebridge gauge on the schematic.</figcaption>
</figure>

### Step 5 — The `[outputs]` section

The `[outputs]` section lists the model results to record. We record flow at both nodes and the three Sacramento runoff components.

```ini
[outputs]
node.0001_sc_stringybark.dsflow
node.0001_sc_stringybark.ds_1
node.0001_sc_stringybark.flosf
node.0001_sc_stringybark.flobf
node.0001_sc_stringybark.floin
node.0002_ga_widebridge.dsflow
```

The entries are:

- `node.0001_sc_stringybark.dsflow` is the total downstream flow leaving the Sacramento node (ML/day).

- `node.0001_sc_stringybark.ds_1` is the flow down the first downstream link, which feeds the gauge. The node has one downstream link, so this equals `dsflow`.

- `node.0001_sc_stringybark.flosf` is the surface runoff component (overland flow).

- `node.0001_sc_stringybark.flobf` is the baseflow component (slow-release groundwater).

- `node.0001_sc_stringybark.floin` is the interflow component (shallow subsurface flow).

- `node.0002_ga_widebridge.dsflow` is the flow leaving the gauge node. A gauge does not change flow, so this equals the inflow it receives from upstream.

The Sacramento `dsflow` is the sum of the three runoff components (`flosf` + `flobf` + `floin`).

### The finished model file

The complete `stringybark_sacramento.ini` should look like this:

```ini title="stringybark_sacramento.ini"
[kalix]
start = 1980-01-01
end = 2009-12-31

[data]
climate_data.csv
observed.csv

[node.0001_sc_stringybark]
type = sacramento
loc = 0, 0
area = 228
rain = data.climate_data_csv.by_name.rain_mm
evap = data.climate_data_csv.by_name.pet_mm
params = 0.0004142901304779964, 295.1180252604823, 64.22582096576602, 0.011943918948409236,
    0.18296246043190736, 80.1146485319097, 0.00002081824375133571, 0.4230630735310133,
    2.042824973102073, 0.000017265523378408665, 0.0007270310630884155, 0.00042495037393813865,
    55.3489022234703, 0.4883581277996281, 12.656562713338905, 411.75021506830683,
    0.9467313285033234
ds_1 = 0002_ga_widebridge

[node.0002_ga_widebridge]
type = gauge
loc = 0, 40

[outputs]
node.0001_sc_stringybark.dsflow
node.0001_sc_stringybark.ds_1
node.0001_sc_stringybark.flosf
node.0001_sc_stringybark.flobf
node.0001_sc_stringybark.floin
node.0002_ga_widebridge.dsflow
```

## Run the model

Save the file. Click the **Run** button in Kalix IDE, or use the Run menu.

<figure markdown class="kx-figure--plain">
![](../assets/tutorials-01-first-model/image_5.png)
<figcaption>The Run button in the Kalix IDE toolbar.</figcaption>
</figure>

The simulation should finish in a fraction of a second.

## Look at the output

The Run Manager window opens with a blank chart. To plot `node.0002_ga_widebridge.dsflow` against the `obs` column of `observed.csv`, first load the observed data into the Run Manager. Drag `observed.csv` from your system file explorer or the Kalix IDE file tree into the Run Manager window.

<figure markdown class="kx-figure--plain">
![](../assets/tutorials-01-first-model/image_6.png)
<figcaption>Dragging observed.csv from the file tree into the Run Manager.</figcaption>
</figure>

Check that the file appears in the “Loaded datasets” dropdown menu. Then click the “Last” run icon, hold Ctrl/Cmd to select several data sources, and click `observed.csv` under “Loaded datasets”. Your Kalix and Timeseries panes should look like the figure below.

<figure markdown class="kx-figure--plain">
![](../assets/tutorials-01-first-model/image_7.png)
<figcaption>The last run and observed.csv selected, with their time series listed below.</figcaption>
</figure>

Now click the outputs, holding Ctrl/Cmd to select several time series, to plot `node.0002_ga_widebridge.dsflow` against the `obs` column of `observed.csv`. The Widebridge gauge sits at the catchment outlet, so its flow is the series to compare with the observed gauge data.

<figure markdown>
![](../assets/tutorials-01-first-model/image_8.png)
<figcaption>Simulated flow at the Widebridge gauge (blue) against the observed record (orange), 1980 to 2009.</figcaption>
</figure>

Try zooming and moving the plot window:

- Hold Shift and drag to zoom in on a window.

- Double-click to reset the zoom.

- Try the controls along the top of the graph, particularly the three buttons on the right.

Plot the three Sacramento flow components (`flosf`, `flobf`, `floin`) together:

- Baseflow (`flobf`) is the steady background contribution.

- Surface flow (`flosf`) is the spiky response to storms.

- Interflow (`floin`) sits in between and drains off after wet periods.

<figure markdown>
![](../assets/tutorials-01-first-model/image_9.png)
<figcaption>The Sacramento node's outflow and its baseflow, interflow and surface-flow components, early 1999.</figcaption>
</figure>

## Experiments

Change one thing at a time and re-run.

1. **Change the catchment area.** Set `area = 114`, half the original value, and observe how `node.0001_sc_stringybark.dsflow` scales. Click several runs to compare their flows on the same plot.

2. **Change the simulation period.** Set `start = 2000-01-01` to run only the last 10 years. A shorter period gives faster feedback when you are iterating on parameters.

3. **Change a parameter.** The 6th parameter (`80.1146…`) is Sacramento's lower-zone tension water capacity. Halve it and re-run. The catchment should saturate more easily and respond faster to rainfall.

4. **Inspect the link.** Add `node.0002_ga_widebridge.usflow` to the outputs to record the flow arriving at the gauge from upstream. Plot it with `node.0001_sc_stringybark.dsflow`. The two series should coincide, since the link between them does not change flow.

## Next tutorials

The next tutorials cover the rest of the foundations:

- **[Tutorial 2 — Expressions](02-expressions.md)** covers mathematical expressions on inputs, with rainfall as the example, and compares runs with the Run Manager's plotting tools.

- **Tutorial 3 — Relative paths and trailhead paths** covers portable path references to input data, which survive moving the model.

- **Tutorial 4 — Running Kalix from the commandline** covers running Kalix from the CLI instead of the IDE.
