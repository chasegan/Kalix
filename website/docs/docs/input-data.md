---
title: "[data]"
---

# [data]

Specify input data files in the `[data]` section of your model.

- Each input file is listed on a line of its own. See [Declaring Input Data](#declaring-input-data).

- Kalix reads CSV files and the other formats listed in [Supported Data Formats](#supported-data-formats).

- A file may hold one timeseries or many. The model refers to each one by its name, which is the column name in a CSV file, or by its number, counting from 1. See [Referencing Input Data](referencing-input-data.md).

## Declaring Input Data

Kalix models declare input data files by listing them in the `[data]` section of your model file:

```ini
[data]
c:/data/climate_data.csv
c:/data/streamflow_data.csv
c:/data/misc.csv
```

Kalix models declare input data using file paths. Each file path can be written in one of three styles:

- **absolute paths**, e.g. `c:/data/climate.csv`,

- **relative paths**, e.g. `../../data/climate.csv`, or

- **trailhead paths**, e.g. `^/data/climate.csv` (these are unique to Kalix and you can find out more about them in the section below)

Once a file is listed here, you can reference its columns from dynamic expressions using the `data.*` namespace. See [Referencing Input Data](referencing-input-data.md) for column lookup, name sanitisation, and temporal offset syntax.

### Declaring an input with no file

A line in `[data]` that is only a name declares an input and reads no file:

```ini
[data]
./data/climate.csv
observed_flow
```

Here `observed_flow` is an input whose data is supplied before the run, for example from Python with `set_input()`. A model with a declared input that nothing supplies is refused when it runs.

Kalix decides between a name and a file path from the line alone. It never looks for a file to decide.

- A line is a name when it is a letter followed by letters, digits and underscores, in any case. `observed_flow` and `Observed_Flow` are names, and they are the same name.
- Any other line is a file path. `rain.csv`, `./rain` and `410001` are file paths.

Most file names hold a dot, so they are file paths. To read a file whose name could be a name, write it as a path:

```ini
[data]
./rain
```

### Trailhead Paths

Relative paths work well when all your models sit at the same depth in your project folder, but they break when models are organised at different levels. In order to reference the same “evaporation.csv” dataset, each model would need a different relative path:

```
project/
  data/
    climate/
      evaporation.csv
  models/
    baseline/
      model.kalix          → ../../data/climate/evaporation.csv ✓
    scenarios/
      high_growth/
        model.kalix        → ../../../data/climate/evaporation.csv ✓
      sensitivity/
        detailed/
          model.kalix      → ../../../../data/climate/evaporation.csv ✓
```

Every model above needs a different number of `../` segments, and if you move a model to a new location you have to update all its data paths. Absolute paths can avoid this but tie your project to a specific machine.

The solution… Kalix’s **trailhead paths** tell Kalix to search upward through parent folders until it finds what you’re looking for. Use trailhead paths with the prefix `^/`:

```ini
^/data/climate/evaporation.csv
```

This means: *starting from the folder this model file is in, look for* *`data/climate/evaporation.csv`**. If it doesn’t exist here, check the parent folder, then the grandparent, and so on until the file is found.*

All three models in the example above can now use the exact same path, regardless of how deeply nested they are:

```
^/data/climate/evaporation.csv
```

#### Syntax

```
^/<target path>
```

- `^` — the trailhead marker, signals that this is a trailhead path

- Everything after `^/` is the target path that Kalix searches for

Use forward slashes `/` regardless of your operating system.

#### How resolution works

1. Kalix looks in the current folder (where your model file lives) for the target path.

2. If found, the path is resolved.

3. If not found, Kalix moves up to the parent folder and checks again.

4. This continues until the target is found or the filesystem root is reached, at which point Kalix reports an error.

If the target exists at more than one level, the **nearest one wins** — the first match walking upward from your model file is used.

#### Examples

| Trailhead path | Resolves to |
| --- | --- |
| `^/data/climate/evaporation.csv` | The nearest ancestor directory (starting from the current directory) from where `data/climate/evaporation.csv` exists. |
| `^/my_file.csv` | The nearest ancestor directory (starting from the current directory) where `my_file.csv` exists. |
| `^/../my_file.csv` | The nearest ancestor directory (starting from the current directory) where `../my_file.csv` exists. Note that this version will always be looking up one level due to the `../`, and therefore will skip any copy of `my_file.csv` in the current directory. |

#### When to use trailhead paths

**Use them when** your project has a shared data folder and models at varying depths. They’re especially useful for scenario-based workflows where you duplicate and reorganise model files frequently.

**Stick with relative paths when** your project structure is flat or all models are at the same depth. There’s no advantage to trailhead paths in that case.

**Stick with absolute paths when** your data lives outside the project tree entirely (e.g. on a network drive that is always mounted at the same location).

#### Tips

- The target can be a file or a folder.

- Trailhead paths are supported everywhere Kalix accepts a file or folder path.

- If Kalix can’t find the target, you’ll get a clear error message telling you what it was looking for and where it searched from.

- Avoid having the same target path exist at multiple levels of your project tree. It’s not an error, but the nearest match may not be the one you intended.

## Supported Data Formats

Supported data formats are listed below.

| Extension | Implied format | Details |
| --- | --- | --- |
| .csv | Comma separated values. | see below… |
| .csv.zip | Zipped CSV. | see below… |
| .csv.gz | Gzipped CSV. | see below… |
| .pxy | Pixie binary format. | see below… |

A model input with any other extension is read as CSV. This lets you name files as you like, such as `rain.001` and `rain.002`. The exceptions are `.pxt` and `.pxb`, which name the [old Pixie pair](#pixie-binary-files-pxy) and are refused.

### CSV files

Rules for CSV files are as follows:

- The first row is the header, and its values are the timeseries names.
    - Values are separated by commas. Other separators, such as semicolons and tabs, are not supported.
    - A value may be written in double quotes, and then it may hold a comma. A quote inside it is written as two quotes. Spreadsheet programs and R write quotes this way.
    - A quote opens a value only when it is the value's first character. In `Date, "Flow, ML"` the space comes first, so the comma splits the value.
    - Spaces around a value are ignored.
    - Empty lines before the header are skipped.

- The header row may be left out. When the first value in the file is a date, the first row is read as data. The columns are then named by their number, `1`, `2` and so on, and are best referred to [by index](referencing-input-data.md#by-column-index).

- Timestamps should be in the first column. The column name for this column doesn’t matter. Timestamps are allowed to take a range of valid [ISO 8601 formats](https://en.wikipedia.org/wiki/ISO_8601). Some good choices are:
    - `yyyy-MM-dd` e.g. `2022-03-21` for daily data.
    - `yyyy-MM-dd'T'HH:mm:ss` e.g. `2019-06-28T22:00:00` for sub-daily data, or for daily data at a time other than midnight. Note that the Python formatter for this is `%Y-%m-%dT%H:%M:%S`.

- Timesteps in the file must be regular (no missing timestamps), and in temporal order.

- At least two data rows are needed: Kalix works out the timestep from the gap between the first two timestamps.

- All inputs to a model must share the same timestep and the same time of day. For example, daily data stamped at 9am (`2020-01-01T09:00:00`) can't be mixed with daily data at midnight (`2020-01-01`). Kalix stops with an error naming both inputs rather than shifting either one.

- Blank values (or whitespace) are taken to indicate missing data.

### Compressed CSV files (.csv.zip, .csv.gz)

A compressed CSV is an ordinary CSV file that has been compressed. All the rules above apply to it. Kalix reads and writes two kinds, `.csv.zip` and `.csv.gz`. Both work as model input data, as simulation output (`kalix simulate -o results.csv.gz`), and in [`kalix convert`](cli.md#kalix-convert).

In the IDE a compressed CSV opens read-only. It is decompressed into memory, up to the size set by `Open compressed CSV up to (decompressed MB)` in the Load and Save preferences.

- `.csv.zip` is a zip archive that holds one file. pandas reads and writes this form (`df.to_csv("flows.csv.zip")`), and any zip tool can create or unpack one. An archive that holds more than one file is refused. pandas refuses it too.
- `.csv.gz` is the file that `gzip flows.csv` produces. pandas writes the same form with `df.to_csv("flows.csv.gz")`. A file made of several gzip members joined end to end is read as one. A file that is cut short is refused. A file with other bytes after its gzip data is refused when a model runs. The IDE opens such a file and shows the rows that come before those bytes.

In the IDE's file tree, right-click a `.csv` and choose **Gzip** to make a `.csv.gz`. Right-click a `.gz` and choose **Gunzip** to unpack it.

A compressed Source result file (`.res.csv.zip` or `.res.csv.gz`) is not supported. Unzip or gunzip it first.

Pixie files are smaller and faster to read than either kind of compressed CSV.

### Pixie binary files (.pxy)

A Pixie file stores one or more timeseries in a single binary file with the extension `.pxy`. Every series in a file has the same timestep. Series may start and end at different times.

Name the file in `[data]` as you would a CSV:

```ini
[data]
./data/climate.pxy
observed = ./data/gaugings.pxy
```

Series are referenced by the sanitised file name, so `climate.pxy` gives `data.climate_pxy.by_name.<series>`. See [Referencing Input Data](referencing-input-data.md).

`kalix simulate -o results.pxy` writes the results as a Pixie file. With `--stream-steps` the file is written as the run goes, so a large model over a long period needs far less memory. See [Streaming results](cli.md#streaming-results).

**Advantages**

- A Pixie file is smaller than the same data as CSV. The table shows the results of one 100-year daily model with 11 output series, saved in each format.

| Commandline output flag | Size |
| --- | --- |
| -o results.csv | 6.3 MB |
| -o results.csv.gz | 1.6 MB |
| -o results.pxy | 0.8 MB |

- A single series can be read without reading the rest of the file. The IDE's Run Manager reads a file this way, and so does [`kalix.read_pixie()`](python.md#reading-part-of-a-pixie-file) when it is given the names to read.

- A file can be written a part at a time. Results can be [streamed](cli.md#streaming-results) to it during a run, and series can be [appended](python.md#converting-data-files) to it from Python.

- Reading and writing are fast. Values are stored as binary, so no time is spent turning numbers into text and back.

- No precision is lost. Every value is stored at full 64-bit precision and is returned bit for bit, including special values like NaN.

- Damage is detected. Every part of the file carries a checksum, and a damaged series is refused when it is read.

**Disadvantages**

- You cannot see the data in a text editor. `kalix list`, the IDE and Python's [`kalix.list_pixie()`](python.md#reading-part-of-a-pixie-file) show what a file holds.

- A Pixie file does not mark its own end. A file that was cut off reads as a shorter result. If it was cut off part-way through a record, `kalix list` says so. Kalix reports a write that fails, and the file that the failed write leaves behind should be deleted. A cut-short `.csv.gz` is refused.

**File listing**

`kalix list results.pxy` prints one line per series.

```
results.pxy: 2 series, step 86400 s
series  values  start       end         codec  bytes   name
0       36525   1925-01-01  2024-12-31  lz4s   243881  node.outlet_gauge.ds_1
1       36525   1925-01-01  2024-12-31  lz4s   75415   node.v0_headwater_dam.volume
```

**Codecs**

A Pixie file stores each series' values in blocks, and each block is written with a codec. Every codec returns the values unchanged, so the choice affects only file size and speed. Kalix writes `lz4s` unless told otherwise. [`kalix convert --codec`](cli.md#kalix-convert) writes a file with a chosen codec.

| Codec | Method |
| --- | --- |
| `lz4s` | The bytes of the values are regrouped and compressed with LZ4. |
| `px1` | Each value is stored as its difference from the previous value. The method follows [Gorilla](https://www.vldb.org/pvldb/vol8/p1816-teller.pdf). |
| `raw` | The values are stored without compression. |

The byte-level format is described in [the format reference](https://github.com/chasegan/Kalix/blob/main/docs/pixie-format.md).

**The old Pixie pair (.pxt + .pxb)**

Earlier versions of Kalix wrote Pixie data as a pair of files, `.pxt` and `.pxb`. Kalix no longer reads or writes that pair in a model run. `kalix convert` reads it, so an old pair can be brought into the new format:

```bash
kalix convert climate.pxt climate.pxy
```

A model that named `climate.pxt` in `[data]` then names `climate.pxy`. Its references change from `data.climate_pxt` to `data.climate_pxy`, unless the file was given an alias. A `.pxy` file has one timestep, so an old pair that held series on different timesteps cannot be converted. An old pair whose series skipped timesteps is converted with NaN in the gaps.

### How to think about timestamps and timeseries data

This is trickier than you might think!

Consider the following data:

| Timestamp | Dam\_release\_ML | Dam\_level\_m |
| --- | --- | --- |
| 2022-01-21 | 240 | 125 |
| 2022-01-22 | 320 | 124 |

The value of “Dam\_release\_ML” is 240 ML on 2022-01-21, meaning that the cumulative release during that day is 240 ML. And the value of “Dam\_level\_m” on that day is 125m meaning that the storage level at the end of the day (convention reporting) is 125m.

But strictly speaking the timestamp 2022-01-21 refers to the instant 2022-01-21T00:00:00 which is at the start of the day! Thus:

- Cumulative values are reported at the start of the interval.

- Instantaneous values should be interpreted as being at the end of the interval, but are reported using timestamps at the start of the interval.
