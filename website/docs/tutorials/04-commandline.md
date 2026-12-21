---
title: "Tutorial 4 — Running Kalix from the commandline"
---

# Tutorial 4 — Running Kalix from the commandline

This is Tutorial 4 of the Kalix tutorial series. You will run a Kalix simulation from a terminal with the `kalix` command-line tool, learn its main flags and chain runs together in a small shell loop. It takes about 15 minutes.

## The model

This tutorial builds a CLI workflow for the Stringybark catchment model. We run simulations from a terminal, choose output formats, write a mass-balance report, profile a run and finally chain several runs in a single shell loop.

<figure markdown>
![](../assets/tutorials-04-commandline/image.png)
<figcaption>The version check (kalix --version) and a model run (kalix sim) in a terminal.</figcaption>
</figure>

## Prerequisites

- For the **Kalix software** and the **tutorial files**, refer to [Tutorial 1 — Your first model](01-first-model.md).

- **Tutorial 3 complete.** See [Tutorial 3 — Relative paths and trailhead paths](03-paths.md). We use the same project layout.

- **Kalix CLI added to PATH.** After downloading Kalix, add the location of the `kalix` binary to your PATH variable so that you can call it from any folder.
  - **Windows.** Run the command `setx PATH "%PATH%;C:\path\to\kalix\exe"` from the command prompt. Restart the command prompt for the change to take effect.
  - **Mac and Linux.** Edit your `~/.bashrc` (for bash shells) or `~/.zchrc` (for zsh shells) file to include the line `export PATH="/path/to/kalix/binary:$PATH"`. Restart the terminal for the change to take effect.
  - Verify by running `kalix --version` from a fresh terminal.

- **Tutorial files.** Download the `004/` folder from the [KalixTutorials repository](https://github.com/chasegan/KalixTutorials/tree/main/004).

## Project layout

```
004/
├── data/
│   ├── climate_data.csv
│   ├── observed.csv
│   ├── rain_north.csv
│   ├── rain_central.csv
│   └── rain_south.csv
└── models/
    └── baseline/
        └── stringybark.ini   ← the model (uses trailhead paths)
```

The layout is the same as in Tutorial 3, without the wetter scenario. Run all the commands below from `004/models/baseline/`.

## Step 1 — Verify the install

From any terminal, check that `kalix` is callable and that the version is the one you expect:

```bash
kalix --version
```

You should see something like `kalix 1.0.0`. If you get "command not found", the binary is not on your PATH. Revisit the install step or use the full path to the binary.

For the full command list, run:

```bash
kalix --help
```

The output lists the subcommands `simulate` (alias `sim`), `optimise` (alias `opt`), `new-session`, `get-api`, `test` and `help`. This tutorial needs only `simulate`.

## Step 2 — Run a basic simulation

From the `004/models/baseline/` folder, run:

```bash
kalix sim stringybark.ini -o results.csv
```

You should see three lines on stdout:

```
Loading model file: stringybark.ini
Running simulation...
Done!
```

The simulation finishes in well under a second. `results.csv` is now in the current folder. It has 6 columns (the same model outputs you saw in Tutorial 5) and 10,958 rows of daily data from 1980-01-01 to 2009-12-31.

The arguments are:

- `sim` is the subcommand, an alias for `simulate`.

- `stringybark.ini` is the positional argument, the model file to run.

- `-o results.csv` names the output file. Kalix infers the format from the extension.

## Step 3 — Choose your output format

Kalix infers the output format from the file extension:

- `.csv` is a regular comma-separated file with a `date` column (`datetime` for sub-daily or off-midnight data) and one column per output.

- `.pxy` is Pixie, Kalix's native compressed binary format.

Change the extension to switch formats:

```bash
kalix sim stringybark.ini -o results.pxy
```

For a small 30-year run like this one, the size difference is negligible. For big simulations a Pixie file can be several times smaller, and it is faster to read back. See [Tutorial 5 — Running Kalix from Python](05-python.md) for an example of reading a Pixie file into pandas with `kalix.read_pixie()`.

## Step 4 — Mass balance report

Add `-m mbal.txt` to write a mass-balance report alongside the output:

```bash
kalix sim stringybark.ini -o results.csv -m mbal.txt
```

Open `mbal.txt`:

```
==================================
MASS BALANCE REPORT
==================================
  Node count: 2
  Timesteps: 10958
  Stepsize (s): 86400
  Period: 1980-01-01T00:00:00.000Z, 2009-12-31T00:00:00.000Z
  Note: units are ML/timestep

SACRAMENTO NODES
  0001_sc_stringybark, 418.1345202895963

GAUGE NODES
  0002_ga_widebridge, -418.1345202895963

----------------------------------
TOTAL = 0
----------------------------------
```

The report checks every node's flow accounting. A node's value is the water its downstream links carried away, less the water its upstream links brought, in ML per timestep as a mean over the run. The Sacramento node adds its runoff to the network, so its value is positive. The gauge has no downstream link, so the water that reaches it leaves the model there, and its value is negative. The total is zero, apart from rounding, when every node passed on what it accounted for. It is a check on the engine's own bookkeeping.

In larger systems with storages, users and links, the mass-balance report helps to detect modelling errors.

## Step 5 — Profile a run

Add `-p` to see where the run spends its time:

```bash
kalix sim stringybark.ini -o results.csv -p
```

After the usual "Done!" line Kalix prints a timing breakdown:

```
=== Execution Profile ===
  Loading time:        23.313 ms
  Simulation time:      3.377 ms
  Output time:         15.042 ms
  Misc:                 0.001 ms
  ─────────────────────────────
  Total time:          41.733 ms
```

For a 30-year daily simulation, the simulation itself takes a few milliseconds. Most of the time goes to loading the model and writing outputs. As models scale up (more nodes, more inputs, longer periods), the simulation share grows. This breakdown is useful when investigating slowness on a big model.

<figure markdown>
![](../assets/tutorials-04-commandline/image_1.png)
<figcaption>The execution profile from -p, in which simulation takes 3.4 ms of the 53.7 ms total.</figcaption>
</figure>

## Step 6 (bonus) — Batch runs with a `.bat` script

The CLI lets you automate runs. It has no flag for overriding `start`/`end`, so we patch a temporary copy of the model for each iteration. Here is a Windows `.bat` script that runs the model six times with progressively longer simulation periods, ending in 1985, 1990, 1995, 2000, 2005 and 2009. It writes one output file per scenario:

```bash
@echo off
for %%E in (1985 1990 1995 2000 2005 2009) do (
    powershell -Command "(Get-Content stringybark.ini) -replace 'end = 2009-12-31', 'end = %%E-12-31' | Set-Content _temp.ini"
    kalix sim _temp.ini -o results_%%E.csv
)
del _temp.ini
```

Each line does the following:

- `for %%E in (…) do ( … )` loops through the year list, with `%%E` bound to the current value each pass.

- The embedded `powershell -Command "…"` reads the model file, replaces the `end = 2009-12-31` line with the current loop year and writes the patched result to `_temp.ini`.

- `kalix sim _temp.ini -o results_%%E.csv` runs the patched model and writes a per-year output file.

- `del _temp.ini` deletes the temporary copy at the end.

After the loop you have six output files, each a complete simulation clipped to a different end date. To vary another model property across runs, swap the PowerShell `-replace` for another text replacement.

## Experiments

- **Explore the simulate flags.** `kalix help simulate` prints every option, including `--verify-mass-balance`, which the next item uses.

- **Mass-balance regression checks.** `kalix sim stringybark.ini --verify-mass-balance mbal.txt` compares the run's mass balance against a previously saved report. This is useful in CI to catch unintended behaviour changes when refactoring models. The report measures a node only through its links, which is why this model ends in a gauge.

- **The JSON API spec.** `kalix get-api` prints a machine-readable description of every command and flag, which is useful for driving Kalix from another tool.

- **Optimisation.** Once you have a calibration config file, `kalix opt config.ini stringybark.ini -s calibrated.ini` runs the built-in optimiser. [Tutorial 12 — Optimisation from the commandline](12-optimisation-cli.md) covers this.

## Next tutorials

- **[Tutorial 5 — Running Kalix from Python](05-python.md)** covers running Kalix from a Jupyter notebook for analysis and post-processing. The CLI suits batch runs and automation, and Python suits analysis.

For the full CLI reference, with every command and flag, see [Commandline](../docs/cli.md).
