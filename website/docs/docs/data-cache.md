---
title: "Data cache"
---

# Data cache

The data cache is the central store for timeseries data in Kalix. It holds input data, function results and model results, and provides equal access to data from various parts of the model.

### How does data get into the data cache?

- You can load data from csv files and other file types by defining them as input data in your model. You can then use the input data throughout your model.

- You can use functions inside your model to calculate values dynamically. The data cache holds their results.

- Model results generated within the simulation are also available from the data cache. Kalix tracks a model result only if the model uses it, or if it is identified as output to be written after the model run.

### How can I use the data in my model?

- Every series in the model has a unique name, which the model uses to refer to the data.
    - Input data is data loaded from a file. Each input series has three names. One is based on the series name within the data file, such as the column header text, and one on the series number, such as the column number. Examples are:
        - `data.input_rainfall_csv.by_name.35001_rain`
        - `data.input_rainfall_csv.by_index.1`
    - For function results, the name is based on the function name. An example is:
        - `func.reach_01_inflow`
    - For model results, the name is based on the node name. An example is:
        - `node.0031_hoover_dam.dsflow`

- Units are implicit. Volumes are in [ML], flows are in [ML/d], levels are in [m], and rainfall, evaporation and seepage rates are in [mm/d].

- Kalix does not support alternative units.

- Names are not case sensitive.
