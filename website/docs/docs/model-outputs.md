---
title: "[outputs]"
---

# [outputs]

Kalix records the model outputs listed in the [outputs] section during the simulation. They are available in the result window (Kalix IDE) or written to file (Kalix CLI).

See the node documentation ([Nodes](nodes.md)) for the available outputs.

Each entry is a list of dot-separated names made of letters, digits and underscores, such as `node.dam.volume`. Entries are not case sensitive, and an entry listed twice is recorded once. The engine refuses an entry with any other shape (a space, a symbol, an empty part, no dot) when it loads the model. An entry that names an output nothing produces is not an error. Kalix IDE shows it as an empty series and Kalix CLI leaves its column out of the CSV. In Python, `get_outputs()` raises for it unless `missing_ok=True`, which returns zeros.

Values published by [`[var.*]` blocks](vars.md) are recordable the same way, with
one bare line per series:

```ini
[outputs]
node.dam.volume
var.accounting.headroom
```

Some node and account properties are fixed for the whole run and not
computed each step. See [Static node properties](referencing-model-results.md#static-node-properties)
and [`[acc.*]`](accounts.md#recordable-series). These are recordable the same
way. The resulting series repeats the declared value at every
timestep.

### Output file format

The CSV format has a single header row and a single timestamp column.

The top row holds the column names, separated by commas.

The first column holds the timestamps, which follow an ISO format. For daily (or longer) timesteps at midnight this reduces to “YYYY-MM-DD”. Daily data at another time of day, such as 9am, keeps the time (for example “2020-01-01T09:00:00”). The column is headed “date” when its values are bare dates and “datetime” when they carry a time, so a daily model stamped at 9am writes a “datetime” column. The other columns contain model results, in the order that the model file lists them.

You can read the output file into a Pandas dataframe for postprocessing:

```python
  import pandas as pd
  df = pd.read_csv('blarg.csv', parse_dates=[0], index_col=0)
```
