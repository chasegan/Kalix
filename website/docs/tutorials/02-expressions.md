---
title: "Tutorial 2 — Expressions"
---

# Tutorial 2 — Expressions

This is Tutorial 2 of the Kalix tutorial series. You will take the model from Tutorial 1 and rewrite its rainfall input as a weighted combination of three gauge stations, then compare the runs side by side in the Run Manager. It takes about 15 minutes.

## The model

The model is the Stringybark Creek catchment from Tutorial 1, with the rainfall input rebuilt from three rain gauge stations instead of a single areal-rainfall series. The new rainfall is built in the model file with a Kalix expression. An expression is a piece of arithmetic that combines data references and literal numbers.

<figure markdown>
![](../assets/tutorials-02-expressions/image.png)
<figcaption>The finished model, with rainfall built from three weighted station series.</figcaption>
</figure>

## Prerequisites

- **Kalix software and the tutorial files.** Refer to [Tutorial 1 — Your first model](01-first-model.md).

- **Tutorial 1.** Complete [Tutorial 1 — Your first model](01-first-model.md).

- **Tutorial files.** Download the `002/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/002). You need five files:
  - `rain_north.csv`, `rain_central.csv` and `rain_south.csv` hold daily rainfall at three stations around the catchment (mm/day).
  - `climate_data.csv` is the same file as in Tutorial 1. We use only its `pet_mm` column this time.
  - `observed.csv` is the same file as in Tutorial 1.

Put all five CSVs in the same folder. We build the new model file (`stringybark_expressions.ini`) alongside them.

## Expressions

In Tutorial 1 you wrote `rain = data.climate_data_csv.by_name.rain_mm`, a direct reference to a single column. Most node properties that accept data accept a mathematical expression, not only a data reference.

The expression language includes:

- **Data references** take the form `data.<file>_csv.by_name.<column>`, as in Tutorial 1.

- **Numeric literals** are plain numbers such as `0.5`, `1.1` and `3.14`.

- **Arithmetic operators** are `+`, `-`, `*`, `/` and `^` (power), with parentheses for grouping.

- **Conditional logic** uses `if(condition, true_value, false_value)` with comparison operators (`<`, `>`, `==`, …).

- **Common mathematical functions** include `max`, `min`, `abs`, `sqrt`, `pow`, `log`, `sin` and `floor`. There are many more.

- **Model result references** feed one node's output into another node's input.

- **Simulation context variables** are in the `sim.*` namespace, which gives the current simulation date (`sim.year`, `sim.month`, `sim.day`, …). They are useful for switching by time of year.

Three examples follow:

- `rain = 1.1 * data.climate_data_csv.by_name.rain_mm` scales rainfall up by 10% to simulate a wetter climate scenario.

- `evap = data.climate_data_csv.by_name.pet_mm * 0.95` reduces PET by 5%.

- `inflow = 2.5 * data.upstream_csv.by_name.flow` is for an `inflow` node, which injects flow at a point in the network. It scales an upstream inflow series by 2.5×.

This tutorial covers the most common case, which is building a single rainfall input from several gauges.

See [Dynamic Expressions](../docs/dynamic-expressions.md) for the full expression language reference.

## Build the model

Open Kalix IDE and create a new model file called `stringybark_expressions.ini` in the same folder as the five CSVs. The fastest way is to copy your Tutorial 1 model file (`stringybark_sacramento.ini`) and rename the copy. The two files are identical except for the two small changes below.

### Step 1 — Add the three station files to `[data]`

```ini
[data]
climate_data.csv
observed.csv
rain_north.csv
rain_central.csv
rain_south.csv
```

We keep `climate_data.csv` so that we can still take `pet_mm` from it, and we add the three new station files. The `rain_mm` column of `climate_data.csv` is still loaded, but the model stops referencing it in the next step.

### Step 2 — Replace the rain line with a weighted expression

In the Sacramento node, replace the old single-source rain line with this:

```ini
rain = 0.14 * data.rain_north_csv.by_name.rain_mm +
       0.51 * data.rain_central_csv.by_name.rain_mm +
       0.60 * data.rain_south_csv.by_name.rain_mm
```

The expression works as follows:

- It has three data references, one for each station, and each takes the `rain_mm` column.

- Each reference is multiplied by a numeric weight that reflects the station's relative contribution to the catchment's areal rainfall, like a Thiessen-polygon weight.

- The `+` operators sum the products to give the rainfall that drives the Sacramento model.

- The expression spans three lines for readability. Kalix joins any line that begins with whitespace onto the previous line, so the leading indent is what makes these three lines one expression. The trailing `+` operators play no part in continuation and are only part of the arithmetic.

The weights do not need to sum to 1. You choose them to reflect each station's contribution. Here the sum (~1.25) means the combined rainfall is a bit heavier than any individual station, which is what you would expect when stations cover overlapping parts of the catchment.

<figure markdown>
![](../assets/tutorials-02-expressions/image_1.png)
<figcaption>The new rain line, a weighted sum of the north, central and south station series.</figcaption>
</figure>

### The finished model file

The rest of the file is unchanged from Tutorial 1. The complete `stringybark_expressions.ini` should look like this:

```ini title="stringybark_expressions.ini"
[kalix]
start = 1980-01-01
end = 2009-12-31

[data]
climate_data.csv
observed.csv
rain_north.csv
rain_central.csv
rain_south.csv

[node.0001_sc_stringybark]
type = sacramento
loc = 0, 0
area = 228
rain = 0.14 * data.rain_north_csv.by_name.rain_mm +
       0.51 * data.rain_central_csv.by_name.rain_mm +
       0.60 * data.rain_south_csv.by_name.rain_mm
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

Save the file. Click the **Run** button in Kalix IDE.

## Compare with Tutorial 1 in the Run Manager

Run both the Tutorial 1 and Tutorial 2 models in Kalix IDE, and open the Run Manager. Select both runs and use the Run Manager's plotting tool to overlay `node.0001_sc_stringybark.ds_1` from each. You should see two streamflow series that are similar but not identical. The new rainfall, a weighted blend of three station series, produces slightly different streamflow from the single areal-rainfall series of Tutorial 1.

<figure markdown>
![](../assets/tutorials-02-expressions/image_2.png)
<figcaption>Catchment outflow, Tutorial 1 (Run_1, blue) and Tutorial 2 (Run_2, orange), 1980 to 2009. Run_2 peaks are higher.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-02-expressions/image_3.png)
<figcaption>The same two runs, December 1990 to June 1991. Run_2 (orange) has the higher peak in most events, and the recessions converge.</figcaption>
</figure>

Look at the overlay. You are likely to see:

- Storm peaks that differ slightly in magnitude.

- Recession limbs that behave differently after wet periods.

- Year-by-year water-balance differences.

Consider how the mean runoff has changed, and what the flow-duration curve looks like for each model.

You can also inspect the model-file changes that produced this difference. Right-click the Tutorial 1 run in the Run Manager and choose **"Show Model Changes"**. This opens a side-by-side diff between the model that produced the selected run (Tutorial 1's `stringybark_sacramento.ini`) and the model currently loaded in the editor (Tutorial 2's `stringybark_expressions.ini`). You should see two regions of difference:

- The `[data]` section has the three new station files added.

- The `rain = …` line has the single-column reference replaced by the three-line weighted expression.

The overlay shows how the simulated flow changed, and "Show Model Changes" shows what changed in the model file to cause it.

<figure markdown>
![](../assets/tutorials-02-expressions/image_4.png)
<figcaption>Show Model Changes in the Run Manager's run context menu.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-02-expressions/image_5.png)
<figcaption>The model diff. The extra station files and the new rain expression are the only changes.</figcaption>
</figure>

## Experiments

Each experiment changes only the rain or evap expression.

1. **Equal weights.** Try `(data.rain_north_csv.by_name.rain_mm + data.rain_central_csv.by_name.rain_mm + data.rain_south_csv.by_name.rain_mm) / 3`. This is the unweighted mean of the three stations. Compare it with the weighted version in the Run Manager.

2. **Drop a station.** Suppose the `rain_south` data were unavailable. Replace its term with `0.60 * data.rain_central_csv.by_name.rain_mm` to substitute the central station's series. How does that change the modelled flow?

3. **Scale PET for a warmer scenario.** Change `evap = data.climate_data_csv.by_name.pet_mm` to `evap = 1.15 * data.climate_data_csv.by_name.pet_mm` (15% more evaporative demand). Compare the runs in the Run Manager.

4. **Use parentheses to group an expression.** Wrap the weighted sum in parentheses and multiply by `1.1` to scale the combined rainfall up by 10%: `rain = 1.1 * (0.14 * data.rain_north_csv.by_name.rain_mm + 0.51 * data.rain_central_csv.by_name.rain_mm + 0.60 * data.rain_south_csv.by_name.rain_mm)`. This is useful when you want to apply a climate-change factor to an existing combination of inputs.

## Next tutorials

- **[Tutorial 3 — Relative paths and trailhead paths](03-paths.md)** covers what happens when you move a model whose input files live in a folder, and how to build models that move cleanly with their data.

- **Tutorial 4 — Running Kalix from the commandline** covers running Kalix from a terminal instead of the IDE, which is the foundation for scripting and batch runs.
