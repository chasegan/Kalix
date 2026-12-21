---
title: "[kalix]"
---

# [kalix]

Kalix uses an INI format for model definitions. The main model file starts with the [kalix] section, which holds the global model parameters. Other sections follow, such as [data] for input datasets, [outputs] for output fields and [node.####] for model nodes. Comments start with `#` and may appear on any line. See [Conventions](conventions.md#comments) for the full rule, which includes why `;` is not a comment.

The [kalix] section sets the version and the simulation period, and both are optional. It takes only the keys `version`, `start` and `end`. Kalix refuses a model with any other key in this section when it loads.

```ini
[kalix]
version = 0.1.2
start = 1889-07-01
end = 2020-06-30
```

The `version` key, if given, must match the Kalix version for the model to run. This check prevents a model from being run by accident in the wrong version of the software. If the version is omitted, Kalix skips this check.

The `start` and `end` keys set the simulation period. You may give either, both or neither. Their values are the first and last simulation steps. Each value is the beginning of its step, so the line “end = 2020-06-30” is read as “2020-06-30T00:00:00”, the beginning of the final simulation step. If these are not given, Kalix takes the simulation period from the available input data. The keys accept dates in several formats, including “YYYY-MM-DD” and ISO formats. The start and end must fall on the input data's timesteps. A date such as “2020-01-02” means midnight, so for daily data stamped at 9am write “2020-01-02T09:00:00”.
