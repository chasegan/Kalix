---
title: "Tutorial 3 — Relative paths and trailhead paths"
---

# Tutorial 3 — Relative paths and trailhead paths

This is Tutorial 3 of the Kalix tutorial series. You will reorganise the Stringybark model of Tutorial 2 into a typical multi-folder project layout, add a wetter-climate scenario in a deeper folder, and replace fragile relative paths with portable trailhead paths. It takes about 15 minutes.

## The model

You will build a small project with shared input data in one place and two model variants. The variants are a `baseline` and a `wetter` scenario, at different depths under a `models/` folder. You will see how relative paths break, then fix them with Kalix's trailhead paths.

<figure markdown>
![](../assets/tutorials-03-paths/image.png)
<figcaption>The 003 project has shared data at the top, and a baseline model and two scenarios under models/.</figcaption>
</figure>

<figure markdown>
![](../assets/tutorials-03-paths/image_1.png)
<figcaption>In the finished input list every path starts with the ^/ trailhead.</figcaption>
</figure>

## Prerequisites

- **Kalix software** and the **Tutorial files** are covered in [Tutorial 1 — Your first model](01-first-model.md).

- **Tutorials 1 and 2** should be complete. See [Tutorial 1 — Your first model](01-first-model.md) and [Tutorial 2 — Expressions](02-expressions.md). We build on the model of Tutorial 2.

- **Tutorial files.** Download the `003/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/003). It has this layout:

```
003/
├── data/
│   ├── climate_data.csv
│   ├── observed.csv
│   ├── rain_north.csv
│   ├── rain_central.csv
│   └── rain_south.csv
└── models/
    └── baseline/
        └── stringybark.ini
```

## The three path styles

Kalix accepts three styles of path in `[data]`:

| Style | Example | How it resolves |
| --- | --- | --- |
| **Absolute** | `/Users/chas/data/climate.csv` `C:/data/climate.csv` | Kalix resolves it as written. It always points to the same place on this machine and never travels. |
| **Relative** | `../data/climate.csv` | Kalix resolves it against the folder that holds the model file. It travels while the folder structure around the model stays the same. |
| **Trailhead** | `^/data/climate.csv` | Kalix starts at the model's folder and searches upward through parent folders until it finds the target. It travels when models move to different depths. |

[Declaring Input Data](../docs/input-data.md) is the full reference on path syntax and resolution.

## Step 1 — Run the baseline

Open `models/baseline/stringybark.ini` in Kalix IDE. The `[data]` section uses relative paths. Each one starts with `../../` to step up out of `baseline/` and `models/`, then goes into `data/`:

```ini
[data]
../../data/climate_data.csv
../../data/observed.csv
../../data/rain_north.csv
../../data/rain_central.csv
../../data/rain_south.csv
```

Run the model. It works because `../../data/...` points at the data folder from where this model sits.

<figure markdown>
![](../assets/tutorials-03-paths/image_2.png)
<figcaption>The baseline model uses ../../data/ paths. Its run appears in the Run Manager.</figcaption>
</figure>

## Step 2 — Add a wetter-climate scenario

Suppose you want to see what happens if rainfall is 20% higher. Put each scenario in its own folder, so that the files of the variants do not collide.

Create a new folder `models/scenarios/wetter/`, then copy `baseline/stringybark.ini` into it. Your tree should now look like this:

```
003/
├── data/
│   └── …
└── models/
    ├── baseline/
    │   └── stringybark.ini
    └── scenarios/
        └── wetter/
            └── stringybark.ini   ← new copy
```

Open the new `models/scenarios/wetter/stringybark.ini`. Change the rain line to scale the existing weighted sum by `1.2`, using the parentheses pattern from experiment #4 of Tutorial 2:

```ini
rain = 1.2 * (0.14 * data.rain_north_csv.by_name.rain_mm +
              0.51 * data.rain_central_csv.by_name.rain_mm +
              0.60 * data.rain_south_csv.by_name.rain_mm)
```

## Step 3 — Run the wetter model

Try to run the wetter model.

It fails, and Kalix reports that it cannot find the input files. The new file is at `models/scenarios/wetter/`. From there the path to `data/` climbs three levels, not two. The relative paths still say `../../data/...`, which from this deeper folder points to `models/data/`. That folder does not exist.

<figure markdown>
![](../assets/tutorials-03-paths/image_3.png)
<figcaption>In the wetter model all five ../../data/ paths are flagged "Input file does not exist".</figcaption>
</figure>

## Step 4 — Two fixes

### Option A — Patch the relative paths

You could change the wetter model's `[data]` from `../../data/...` to `../../../data/...`. The added `../` climbs the extra level:

```ini
[data]
../../../data/climate_data.csv
../../../data/observed.csv
../../../data/rain_north.csv
../../../data/rain_central.csv
../../../data/rain_south.csv
```

This works. However, every time you add a deeper scenario folder or move a model, you have to count the `../` segments again and edit every line in `[data]`. The number of `../` segments depends on where each model lives, which makes relative paths fragile.

### Option B — Switch to trailhead paths

The `^/` prefix makes the path a **trailhead path**. Kalix starts at the model's folder and searches upward through parent folders until it finds the target. The same line therefore works however deeply the model is nested.

Replace `../../` (or `../../../`) with `^/`:

```ini
[data]
^/data/climate_data.csv
^/data/observed.csv
^/data/rain_north.csv
^/data/rain_central.csv
^/data/rain_south.csv
```

Whether your model is at `models/baseline/` or `models/scenarios/wetter/sensitivity/`, the trailhead path resolves to the same `data/` folder. You write the line once and do not edit it again.

## Step 5 — Apply trailhead paths to both models

Update the `[data]` section in both `models/baseline/stringybark.ini` and `models/scenarios/wetter/stringybark.ini` to use the trailhead form shown above. Save both files. Both models now have the same five lines in `[data]`, although they are at different depths.

## Run and compare both models

Run the baseline, then the wetter scenario. Both work, whatever their depth.

Open the **Run Manager** and overlay `node.0001_sc_stringybark.ds_1` from each run. The simulated flow of the wetter scenario should sit above the baseline's. The 1.2× rainfall multiplier in the wetter rain expression carries through to streamflow.

<figure markdown>
![](../assets/tutorials-03-paths/image_4.png)
<figcaption>Catchment outflow for the baseline (Run_2, orange) and the wetter scenario (Run_4, green), December 1990 to June 1991. The wetter peaks are higher.</figcaption>
</figure>

## Experiments

1. **Go deeper.** Create `models/scenarios/wetter/sensitivity/stringybark.ini` as another copy of the wetter model. The same trailhead paths give the same result. Each deeper level would add another `../` to every relative path.

2. **Move the whole project.** Rename `003/` to something else, or move it under a different parent folder. Both models still run, because trailhead paths do not depend on where the project lives.

3. **Move the** `data/` **folder.** Move `data/` from `003/data/` to `003/raw/data/`. The trailhead paths now break. Update them to `^/raw/data/...` in one model and confirm that it runs.

4. **Mix path styles.** Leave one input as an absolute path and the rest as trailhead paths. Kalix accepts mixed styles within a single `[data]` block.

## Next tutorials

- **[Tutorial 4 — Running Kalix from the commandline](04-commandline.md)** covers running Kalix from a terminal instead of the IDE. This is the foundation for scripting and batch runs.

- **[Tutorial 5 — Running Kalix from Python](05-python.md)** covers using Kalix in data-science notebooks for analysis and post-processing.
