---
title: Commandline
---

# Commandline

`kalix` runs models, calibrations and other modelling tasks from the terminal.

## kalix

**Usage:** `kalix <COMMAND>`

**Commands**

`help`
:   Show help, or help for a given subcommand.

`simulate` · alias `sim`
:   Run a simulation. See [`kalix simulate`](#kalix-simulate).

`optimise` · alias `opt`
:   Run an optimisation. See [`kalix optimise`](#kalix-optimise).

`resave`
:   Load a model and write it back out, without simulating. See [`kalix resave`](#kalix-resave).

`convert`
:   Convert a timeseries data file between formats. See [`kalix convert`](#kalix-convert).

`list`
:   List the series in a Pixie file. See [`kalix list`](#kalix-list).

`new-session`
:   Open an interactive session, in which the engine communicates both ways over STDIO in a bespoke protocol. Kalix IDE uses these sessions internally. The engine generates a uid for the session. With `--uid <UID>` the session takes the given uid, which must be 12 characters from `A-Z`, `a-z`, `0-9`, `-` and `_`.

`get-api`
:   Print this commandline API specification as JSON.

**Options**

`-h`, `--help`
:   Print help.

`-V`, `--version`
:   Print the current kalix version.

**Examples**

```console
$ kalix help
$ kalix get-api
$ kalix new-session
$ kalix new-session --uid q3Zx-8Lk_a2B
```

## kalix simulate

Run a simulation. The alias is `sim`.

**Usage:** `kalix simulate <MODEL_FILE> [OPTIONS]`

**Arguments**

`<MODEL_FILE>`
:   Path to the model file.

**Options**

`-o`, `--output-file <OUTPUT_FILE>`
:   File for the model results. A `.csv` extension writes CSV. `.csv.zip` writes the same CSV zip-compressed and `.csv.gz` writes it gzip-compressed. `.pxy` writes a [Pixie file](input-data.md#pixie-binary-files-pxy). Any other extension writes CSV, with one exception. `.pxt` and `.pxb` name the old Pixie pair, which is no longer written. Kalix refuses them before the run starts. CSV values are written at full double precision, in the shortest form that reads back to the same number. Very small or very large values thus appear in exponent notation (`1.5e-7`, `1e20`) and not as long runs of zeros.

`--stream-steps <N>`
:   Write the results to the output file every `N` steps as the run goes, and release them from memory. The results are the same as without it. The output file must be a `.pxy` file. See [Streaming results](#streaming-results).

`-p`, `--profile`
:   Report performance-profiling figures to the console.

`-m`, `--mass-balance <MASS_BALANCE>`
:   File for the mass-balance report. The report gives one value per node, in ML per timestep. A node's value is the water its downstream links carried away, less the water its upstream links brought, as a mean over the run. A positive value means the node added water to the network, and a negative value means it removed water. Water at a `ds_1` with no link has left the network at that node, and no link carried it. A gauge with no downstream link therefore reads minus its inflow. A catchment with no downstream link reads zero, because the runoff it made never entered the network. Water bound for a `ds_2` or above with no link leaves at the node too, and counts in the same value.

`-v`, `--verify-mass-balance <VERIFY_MASS_BALANCE>`
:   Existing mass-balance report to use as the reference. Kalix checks that nothing has changed. Each node's line is compared under its node type, ignoring case and the order of lines. The `TOTAL` is not compared, as it is the sum of the node lines. The report measures a node only through its links. A catchment with no downstream link reads zero whatever its runoff. To have the check cover such a catchment, link it to a gauge. If the reports differ, or the report cannot be read, Kalix exits with status 1, so a script or CI job can detect the failure.

`-h`, `--help`
:   Print help.

**Example**

```console
$ kalix simulate my_model.ini -o results.csv
```

### Streaming results

A run normally holds every result in memory until it ends, and then writes the output file. A large model over a long period needs a lot of memory. The memory matters most when many runs share one machine and compete for it, such as on a server that runs one model on each core. With `--stream-steps`, the run writes its results to the output file as it goes and keeps only the most recent steps.

```console
$ kalix simulate my_model.ini -o results.pxy --stream-steps 3650
```

The values and the mass-balance report are the same as those of a run without the option.

`N` is the number of steps between one write and the next. The run also keeps as many past steps as the model reads back. A model whose furthest reference is `node.dam.volume[-7, 0]` keeps 7 more steps than `N`. The memory the results need is about:

```
memory = 8 bytes × (N + furthest lookback) × number of result series
```

A model with 4,000 result series over 124 years of daily steps needed 1.67 GB without the option, 273 MB with `--stream-steps 3650` and 76 MB with `--stream-steps 365`. The run took the same time in each case.

A value of a year of steps or more is a good choice. A small `N` saves little more memory and costs file size, because each write is compressed on its own. A model with 200 result series wrote a 56 MB file without the option, 58 MB at `N` = 365, 85 MB at `N` = 7 and 201 MB at `N` = 1. An `N` much smaller than the furthest lookback also slows the run, because each write moves the steps that are kept.

The output file must be a Pixie file. Results are streamed to no other format. `-o` must be given. Kalix refuses a name that does not end in `.pxy` before it loads the model. The run replaces any file already at that name.

A run that fails leaves every step before the failure in the file. A run that is killed leaves every write it finished. The file can be read in both cases.

A streamed file is an ordinary [Pixie file](input-data.md#pixie-binary-files-pxy) and is read like any other.

- [`kalix list`](#kalix-list) prints what the file holds without reading the values.
- The Kalix IDE [Run Manager](ide.md#run-manager) loads the file as a dataset when it is dragged into the window, and reads each series when it is plotted.
- In Python, [`kalix.list_pixie()`](python.md#reading-part-of-a-pixie-file) lists the series, and `kalix.read_pixie(path, series=[...])` reads only the ones named.

[`kalix convert`](#kalix-convert) reads the whole file into memory, which is about the memory the run would have held without streaming. `kalix.read_pixie()` with no names needs more, because pandas holds the values as well. Read the files of many runs one at a time.

Streaming is a way of running a model and not part of the model, so it is not set in the model file. The Python package has the same option, as [`stream_steps`](python.md).

## kalix optimise

Run an optimisation. The alias is `opt`.

**Usage:** `kalix optimise <CONFIG_FILE> [MODEL_FILE] [OPTIONS]`

**Arguments**

`<CONFIG_FILE>`
:   Path to the optimisation configuration file.

`[MODEL_FILE]`
:   Path to the model file. It is optional, because the model file can also be set in the optimisation configuration file.

**Options**

`-s`, `--save-model <SAVE_MODEL>`
:   Path for the optimised model file (`.ini`).

`-h`, `--help`
:   Print help.

**Example**

```console
$ kalix optimise config.ini model.ini -s calibrated_model.ini
```

The optimiser starts from an initial population of candidates. If none of them can be run, there is no optimised model. Nothing is saved, and the command exits with status 1. This happens when every candidate in the initial population is [infeasible](optimisable-parameters.md#validation-and-infeasible-candidates). A search range that lies wholly or mostly outside the values a node accepts can cause it.

## kalix resave

Load a model and write it back out, without simulating. Use it to reformat a model file, or to check that a model survives a save-and-reload unchanged.

**Usage:** `kalix resave <MODEL_FILE> [OUTPUT_FILE] [OPTIONS]`

**Arguments**

`<MODEL_FILE>`
:   Path to the model file to load.

`[OUTPUT_FILE]`
:   File for the resaved model. It is required unless you pass `--in-place`.

**Options**

`--in-place`
:   Overwrite the model file with the resaved model, instead of writing to an `[OUTPUT_FILE]`. The original is not kept, so use this on a model you can recover, such as one under version control.

`--save-method <SAVE_METHOD>`
:   Method for writing the output. `standard` (the default) rewrites only the sections that changed. It leaves the rest of the file unchanged, including comments, spacing and number formatting. `canonical` re-renders every section from the model and normalises dates, numbers and table layout, so expect the file to change even when the model has not.

`-h`, `--help`
:   Print help.

**Examples**

```console
$ kalix resave my_model.ini tidy_model.ini --save-method canonical
$ kalix resave my_model.ini --in-place --save-method canonical
```

## kalix convert

Convert a timeseries data file between formats. The file extension sets each format: `.csv` for date-indexed CSV, `.csv.zip` for the same CSV zip-compressed (one file per archive, as pandas reads and writes), `.csv.gz` for the same CSV gzip-compressed and `.pxy` for a [Pixie file](input-data.md#pixie-binary-files-pxy).

Kalix reads the whole input before it writes the output, so converting a file onto itself (to re-encode it) is safe. Source result files (`.res.csv`) are not supported. Kalix refuses CSV output for a Pixie file whose series differ in start or in length, because a CSV has one time column.

The input may also be an old Pixie pair, named by its `.pxt` or its `.pxb`. The old pair cannot be written.

**Usage:** `kalix convert [OPTIONS] <INPUT_FILE> <OUTPUT_FILE>`

**Arguments**

`<INPUT_FILE>`
:   Path to the file to convert (`.csv`, `.csv.zip`, `.csv.gz`, `.pxy`, or an old `.pxt` or `.pxb`).

`<OUTPUT_FILE>`
:   Path to the output file (`.csv`, `.csv.zip`, `.csv.gz` or `.pxy`).

**Options**

`--codec <CODEC>`
:   The codec of a `.pxy` output: `lz4s` (the default), `px1` or `raw`. Every codec stores the values unchanged. The option is an error with any other output format.

`-h`, `--help`
:   Print help.

**Examples**

```console
$ kalix convert flows.csv flows.pxy
Converted 3 series (32874 points): flows.csv -> flows.pxy
```

The same command converts a Pixie file to CSV, brings an old pair into the new format and re-encodes a file in place with another codec. Each prints a line like the one above.

```console
$ kalix convert flows.pxy flows_out.csv
$ kalix convert old_flows.pxt flows.pxy
$ kalix convert flows.pxy flows.pxy --codec px1
```

The same conversion is available in Python as [`kalix.convert()`](python.md#converting-data-files).

## kalix list

List the series in a [Pixie file](input-data.md#pixie-binary-files-pxy). The command prints one line per series, with its number, the number of values, the first and last timestamps, the codec, the bytes stored and the name.

A file that was cut off part-way through a write ends inside a record. `kalix list` then prints a second line with the number of bytes it did not read, and lists what the file holds before them. `kalix convert` writes that to a whole file.

**Usage:** `kalix list <FILE>`

**Arguments**

`<FILE>`
:   Path to the Pixie file (`.pxy`).

**Options**

`-h`, `--help`
:   Print help.

**Examples**

```console
$ kalix list flows.pxy
flows.pxy: 2 series, step 86400 s
series  values  start       end         codec  bytes  name
0       36525   1925-01-01  2024-12-31  lz4s   75415  dam_volume
1       36525   1925-01-01  2024-12-31  lz4s   81022  gauge_flow
```
