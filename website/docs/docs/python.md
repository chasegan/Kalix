---
title: Kalix in Python
---

# Kalix in Python

Kalix is available as a [Python package on PyPI](https://pypi.org/project/kalix/), where the full API is documented. The package wraps the Rust engine, so you can run models and read their results from a script or notebook.

## Installation

```bash
pip install kalix
```

## Example

Run a model and load its results as a pandas DataFrame:

```python
import kalix
import pandas as pd

# Run a model and write the results to CSV
kalix.simulate("my_model.ini", output_file="results.csv")

# Load the results
results = pd.read_csv("results.csv", parse_dates=[0], index_col=0)
print(results.head())
```

## Streaming results

A large model over a long period holds a lot of memory for its results. This matters most when many runs share one machine. With `stream_steps`, the run writes its results to the output file every `stream_steps` steps and releases them from memory. The results are the same as without it. The output file must be a `.pxy` file.

```python
kalix.simulate("my_model.ini", output_file="results.pxy", stream_steps=3650)
```

See [Streaming results](cli.md#streaming-results) for how to choose the number.

## Converting data files

`kalix.convert()` runs the same engine conversion as [`kalix convert`](cli.md#kalix-convert) on the commandline. It converts between date-indexed CSV and Pixie (`.pxy`), with formats chosen by file extension. The CSV can be plain, zip-compressed (`.csv.zip`, one file per archive, as pandas writes it) or gzip-compressed (`.csv.gz`).

```python
kalix.convert("flows.csv", "flows.pxy")
kalix.convert("flows.csv", "flows.pxy", codec="px1")   # choose the codec
```

`kalix.convert()` returns the list of files written. To work with Pixie data in memory instead, `kalix.read_pixie()` and `kalix.write_pixie()` read and write whole pandas DataFrames. `kalix.write_pixie(path, df, append=True)` adds to a file and replaces none of its data. A column the file already holds is extended, and its rows must start at the step after the last one in the file. `kalix.read_pixie()` shows NaN where a series has no value in the file. It can also read a few named series of a large file. See [Reading part of a Pixie file](#reading-part-of-a-pixie-file).

## Reading part of a Pixie file

A results file can hold thousands of series, and a script usually uses only a few. `kalix.list_pixie()` lists what a file holds without reading any values. `kalix.read_pixie()` takes the names to read as `series`.

```python
listing = kalix.list_pixie("results.pxy")
print(listing.to_string())
#                         name  values                     start                       end
# 0     node.outlet_gauge.ds_1   36525 1925-01-01 00:00:00+00:00 2024-12-31 00:00:00+00:00
# 1  node.headwater_dam.volume   36525 1925-01-01 00:00:00+00:00 2024-12-31 00:00:00+00:00

names = listing["name"].tolist()
dams = [name for name in names if name.endswith(".volume")]
volumes = kalix.read_pixie("results.pxy", series=dams)
```

Kalix reads only the requested series from the file. The memory needed is that of those series and of the file's list of records. On a 1 GB file of 4,000 series over 124 years of daily steps, listing took 0.2 seconds. Reading two series took 0.2 seconds and up to 30 MB on top of Python and pandas. Reading the whole file took 2 to 7 seconds and between 2 GB and 3 GB.

The columns are returned in the requested order. A name the file does not hold raises `KalixKeyError`, and no values are read. The timestep of the file, in seconds, is in `listing.attrs["step_seconds"]`.

For a full walkthrough, see [Running from Python](../tutorials/05-python.md).
