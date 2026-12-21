---
title: "Referencing Input Data"
---

# Referencing input data

The [`[data]`](input-data.md) page explains how to import data into your Kalix model. This example imports two files:

```
[data]
./data/climate.csv
./data/streamflow.csv
```

Each CSV file should start with a date/timestamp column, followed by one or more data columns:

```
Date,Rainfall,Evaporation
2020-01-01,12.5,4.2
2020-01-02,0.0,5.1
```

### Referencing data in expressions

A dynamic expression can reference any imported column through the `data.*` namespace, by name or by index.

#### By column name

```
data.<filename>.by_name.<column_name>
```

#### By column index

```
data.<filename>.by_index.<column_number>
```

Column index 1 is the first data column after the date column.

Suppose `climate.csv` has the columns `Date, Rainfall, Evaporation`.

- `data.climate_csv.by_name.rainfall` references the Rainfall column.
- `data.climate_csv.by_index.1` also references the Rainfall column.
- `data.climate_csv.by_index.2` references the Evaporation column.

### Aliases

Write `alias = path` in `[data]` to give a file a shorter name:

```
[data]
./data/climate.csv
gauge = ./data/G8170008_MLd_avg_cleaned.csv
```

A file with an alias can be referenced by its alias or by its file name. The alias is sanitised like a file name. See [Name sanitisation](#name-sanitisation). If `G8170008_MLd_avg_cleaned.csv` has the header `Date,Value (ML/d)`, these references all name the same series:

- `data.gauge.by_name.value__ml_d_`
- `data.gauge.by_index.1`
- `data.g8170008_mld_avg_cleaned_csv.by_name.value__ml_d_`

### Name sanitisation

Kalix sanitises file names and column names so that references are valid:

1. **Lowercase conversion.** All names become lowercase.

2. **Special character replacement.** Characters other than `a-z`, `0-9` and `_` are replaced with underscores.

| Original | Sanitised |
| --- | --- |
| `Climate-Data.csv` | `climate_data_csv` |
| `Flow (ML/d)` | `flow__ml_d_` |
| `Station_001` | `station_001` |

References are thus case-insensitive. Both `data.climate_csv.by_name.Rainfall` and `data.climate_csv.by_name.rainfall` work.

Two columns whose names sanitise to the same name, such as `Flow` and `FLOW`, or two files such as `a/Flow.csv` and `b/flow.CSV`, cannot be told apart by name. Kalix refuses a reference to that name before the model runs, with an error naming both columns. Within one file a reference `by_index` still names one column. Two files that share a sanitised name cannot be told apart even by index, so Kalix refuses every reference to that name.

### Temporal offset syntax

The offset syntax reads a value from a previous or future timestep:

```
variable[offset, default_value]
```

- A negative offset reads a past value, such as `1` for yesterday.

- A zero offset reads the current value.

- A positive offset reads a future value, such as `+1` for tomorrow.

The reference returns `default_value` when the offset goes outside the available data range.

These expressions use offsets:

```
# Yesterday's rainfall (default to 0 if at start of data)
data.climate_csv.by_name.rainfall[-1, 0.0]

# Tomorrow's forecast demand (forward lookup)
data.forecast_csv.by_name.demand[1, 20.0]

# Calculate change from yesterday
data.climate_csv.by_name.rainfall - data.climate_csv.by_name.rainfall[-1, 0.0]
```

Forward lookups (positive offsets) work only for `data.*` references where data is pre-loaded. They cannot be used with anything the run computes (`node.*`, `var.*`, `acc.*` and `ras.*` references), since future values have not been computed yet.

### Using data in node parameters

Reference data in any node parameter that accepts dynamic expressions:

```
[node.little_creek]
loc = 0,0
type = inflow
inflow = 0.23 * data.climate_csv.by_name.big_creek_inflow
```
