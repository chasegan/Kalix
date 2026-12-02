---
title: "[kalix]"
---

# [kalix]

Kalix uses an INI format for model definitions. The main model file starts with [kalix] section, which can be used to define global model parameters, followed by sections such as: [data] for defining input datasets, [outputs] for defining output fields, and [node.####] for defining model nodes. Comments start with `#` and may appear on any line; see [Conventions](conventions.md#comments) for the full rule, including why `;` is not a comment.

The [kalix] section sets the version and the simulation period, both optional. It takes only the keys `version`, `start` and `end`, and a model with any other key in it is refused when it loads.

```ini
[kalix]
version = 0.1.2
start = 1889-07-01
end = 2020-06-30
```

The **version**, if provided, must match the kalix version in order to run. This is a safety mechanism to prevent models from being accidentally run in the wrong version of the software. If the version is omitted, kalix will try to run the model. It’s up to you if/how you use the version parameter.

The **start** and **end** parameters are optional (can use either, none, or both) ways to set the simulation period. The values specify the first and last simulation step\*\*. If these are not provided the simulation period is automatically determined based on the available input data. The start and end parameters will accept dates in a number of formats including “YYYY-MM-DD” or ISO formats. *[\*\*Technically the value represents the beginning of the step. The line “end = 2020-06-30” is parsed to a value of “2020-06-30T00:00:00” being the beginning of the final simulation step in this example.]* The start and end must fall on the input data's timesteps. A date such as “2020-01-02” means midnight, so for daily data stamped at 9am write “2020-01-02T09:00:00” instead.
