# Data References in Kalix

## Importing Data

To import timeseries data into your Kalix model, list your data files in the `[data]` section of your model file:

```ini
[data]
./data/climate.csv
./data/streamflow.csv
```

You may optionally give data files aliases:

```ini
[data]
climate = ./data/climate.csv
streamflow = ./data/streamflow.csv
```

Each CSV file should have a date/timestamp column as the first column, followed by one or more data columns:

```csv
Date,Rainfall,Evaporation
2020-01-01,12.5,4.2
2020-01-02,0.0,5.1
```

### Pixie sources

Pixie files are accepted anywhere a CSV is, including as the target of an alias:

```ini
[data]
./data/climate.pxy
observed = ./data/gaugings.pxy
```

A Pixie file is a single binary file named `.pxy`. Its format is described in
`docs/pixie-format.md`. The source name is the sanitised file name, as for a
CSV, so `climate.pxy` is referenced as `data.climate_pxy.*`.

Values are stored at full 64-bit precision and are read back bit for bit.

Every series in a Pixie file has the same timestep. Every column of every
source is checked against the simulation timestep at configure time.

The old Pixie pair (`.pxt` and `.pxb`) is refused in `[data]`, with the
`kalix convert` command that brings it into `.pxy`.

## Referencing Data in Expressions

Once imported, you can reference any column using the `data.*` namespace in dynamic expressions. Kalix provides two ways to reference columns:

### By Column Name
```
data.<filename>.by_name.<column_name>
```

### By Column Index
```
data.<filename>.by_index.<column_number>
```

Column indices start at 1 (the first data column after the date column).

**Example:** For `climate.csv` with columns `Date, Rainfall, Evaporation`:
- Using the data file name:
    - `data.climate_csv.by_name.rainfall` - references the Rainfall column
    - `data.climate_csv.by_index.1` - also references the Rainfall column
    - `data.climate_csv.by_index.2` - references the Evaporation column
- Using the alias:
    - `data.climate.by_name.rainfall` - references the Rainfall column, as above
    - `data.climate.by_index.1` - also references the Rainfall column

## Name Sanitisation

Kalix sanitises filenames and column names to ensure valid references:

1. **Lowercase conversion** - all names become lowercase
2. **Special character replacement** - characters other than `a-z`, `0-9`, and `_` are replaced with underscores

| Original | Sanitised |
|----------|-----------|
| `Climate-Data.csv` | `climate_data_csv` |
| `Flow (ML/d)` | `flow__ml_d_` |
| `Station_001` | `station_001` |
| `Climate.pxy` | `climate_pxy` |
| `Flows.csv.zip` | `flows_csv_zip` |
| `Flows.csv.gz` | `flows_csv_gz` |

This means references are **case-insensitive** - `data.climate_csv.by_name.Rainfall` and `data.climate_csv.by_name.rainfall` both work.

Two columns whose names sanitise to the same name, such as `Flow` and `FLOW`, or two files such as `a/Flow.csv` and `b/flow.CSV`, cannot be told apart by name. A reference to that name is refused before the model runs, with an error naming both columns. Within one file a reference `by_index` still names one column. Two files that share a sanitised name cannot be told apart even by index, so every reference to that name is refused.

## Temporal Offset Syntax

You can access values from previous or future timesteps using offset syntax:

```
variable[offset, default_value]
```

- **Negative offset** = past values (e.g., `-1` = yesterday)
- **Zero offset** = current timestep
- **Positive offset** = future values (e.g., `+1` = tomorrow)

The `default_value` is returned when the offset goes outside the available data range.

**Examples:**
```ini
; Yesterday's rainfall (default to 0 if at start of data)
data.climate_csv.by_name.rainfall[-1, 0.0]

; Rainfall from 3 days ago (default to NaN if unavailable)
data.climate_csv.by_name.rainfall[-3, nan]

; Tomorrow's forecast temperature (forward lookup)
data.forecast_csv.by_name.temperature[1, 20.0]

; Use in expressions - calculate change from yesterday
data.climate_csv.by_name.rainfall - data.climate_csv.by_name.rainfall[-1, 0.0]
```

**Note:** Forward lookups (positive offsets) only work for `data.*` references where data is pre-loaded. They cannot be used with `node.*` references since future model outputs haven't been computed yet.

## Using Data in Node Parameters

Reference data in any node parameter that accepts dynamic expressions:

```ini
[node.catchment]
type = gr4j
precipitation = data.climate_csv.by_name.rainfall
evapotranspiration = data.climate_csv.by_name.evaporation

[node.dam]
type = storage
inflow = node.catchment.runoff
demand = data.demands_csv.by_name.irrigation * 1.1
```
