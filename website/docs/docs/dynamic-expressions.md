---
title: "Dynamic Expressions"
---

# Dynamic expressions

Many model parameters accept dynamic expressions. These are mathematical expressions that may include data references, constants, model results and inbuilt variables.

### Basic usage

The simplest dynamic expressions are constants, data references and model result references.

#### Constant expressions

```ini
evap = 5.0
rain = 2.5
```

#### Missing and infinite values

`nan` is a missing value and `inf` is infinity. An expression can use
them as values, but not as a window length or an offset:

```ini
# No pump limit while the river is high
pump = if(data.river_csv.by_name.level > 2, inf, 10)

# No value on any day but the first of the month
monthly_reading = if(sim.day == 1, data.gauge_csv.by_name.flow, nan)
```

Kalix matches both names in any case. It does not check every value it is given,
so a `nan` can carry through to the results. A comparison with `==` is never
true for either one, so `x == nan` and `x == inf` are always 0.

#### Data references

```ini
evap = data.climate.by_name.evaporation
rain = data.rainfall.by_name.value
```

See [data references](referencing-input-data.md) for more.

#### Model result references

```ini
evap = data.climate.by_name.evaporation
rain = data.rainfall.by_name.value
```

See [model result references](referencing-model-results.md) for more.

### Arithmetic

Dynamic expressions accept standard mathematical operators `+`, `-`, `*`, `/` and `^`.

```ini
evap = 1.2 * data.climate.by_name.evaporation
rain = 0.2 * data.rainfall.by_name.site_a + 0.8 * data.rainfall.by_name.site_b

observed = data.price_of_bananas.by_name.discounted ^ 2 + 10
```

### Conditional logic

Use `if(condition, true_value, false_value)` for conditional expressions.

```ini
# Summer evaporation is higher
evap = if(data.month > 10, data.summer.by_index.1, data.winter.by_index.1)

# Apply seasonal adjustment
rain = data.rainfall.by_index.1 * if(data.season.by_index.1 == 1, 1.2, 0.8)

# Clamp negative values to zero
inflow = if(data.raw_flows.by_index.0 < 0, 0, data.raw_flows.by_index.0)
```

The comparison operators are `>`, `<`, `>=`, `<=`, `==` and `!=`.

A condition, as in `if`, `&&`, `||` or a
[RAS trigger](ras.md#triggers), is true for any non-zero value. NaN counts
as non-zero, so a bare NaN condition is true. Every comparison involving
NaN is false, `!=` included, so `x > 50` is false when `x` is NaN. To make
a missing value read as false, wrap it as `infill(x, 0)`.

### Common functions

You can also use common mathematical functions.

```ini
# Take the greater of two values
evap = max(data.evap.by_name.observed, data.evap.by_name.modelled)

# Ensure non-negative
inflow = max(data.flow.by_name.inflow - data.flow.by_name.loss, 0)

# Absolute value
diff = abs(observed - modeled)

# Power and square root
area = sqrt(area_squared)
volume = pow(radius, 3) * 3.14159

# Trigonometric
angle = sin(time * 0.1) * amplitude

# Complex example
evap = if(temp > 30,
    evap_high * 1.3,
    if(temp > 20, 
	      data.evap_medium, 
	      data.evap_low * 0.8))
```

The table lists the available functions.

| Function | Arguments | Description |
| --- | --- | --- |
| `if` | 3 | Conditional: if(condition, true\_val, false\_val) |
| `max` | 2+ | Maximum of values |
| `min` | 2+ | Minimum of values |
| `sum` | 1+ | Sum of values |
| `mean` | 1+ | Arithmetic mean of values |
| `abs` | 1 | Absolute value |
| `sqrt` | 1 | Square root |
| `pow` | 2 | Power: pow(base, exponent) |
| `exp` | 1 | Exponential (e^x) |
| `ln` | 1 | Natural logarithm |
| `log10` | 1 | Base-10 logarithm |
| `log2` | 1 | Base-2 logarithm |
| `sin` | 1 | Sine |
| `cos` | 1 | Cosine |
| `tan` | 1 | Tangent |
| `asin` | 1 | Arcsine |
| `acos` | 1 | Arccosine |
| `atan` | 1 | Arctangent |
| `atan2` | 2 | Two-argument arctangent: atan2(y, x) |
| `floor` | 1 | Round down |
| `ceil` | 1 | Round up |
| `round` | 1 | Round to nearest |
| `sign` | 1 | Sign (-1, 0, or 1) |
| `infill` | 2 | Infill a missing value: `infill(x, value)` is value when x is NaN, else x unchanged |
| `clamp` | 3 | Constrain to a range: clamp(x, lo, hi) |
| `is_leap_year` | 1 | 1 in a Gregorian leap year, else 0: is\_leap\_year(sim.year) |
| `month_at` | 1 | Month (1-12) at the current date + n days. This is the pattern month in which an order placed today arrives. |
| `days_in_month_at` | 1 | Leap-aware days in the month at the current date + n days |
| `moving_sum` | 3 | Sum over the last n steps: moving\_sum(x, n, default) |
| `moving_mean` | 3 | Mean over the last n steps |
| `moving_min` | 3 | Minimum over the last n steps |
| `moving_max` | 3 | Maximum over the last n steps |
| `moving_sum_years` | 3 | Sum over the last n\_years water years: moving\_sum\_years(x, n\_years, wy\_month) |
| `moving_min_years` | 3 | Minimum over the last n\_years water years |
| `moving_max_years` | 3 | Maximum over the last n\_years water years |
| `moving_sum_months` | 2 | Sum over the last n\_months calendar months: moving\_sum\_months(x, n\_months) |
| `moving_min_months` | 2 | Minimum over the last n\_months calendar months |
| `moving_max_months` | 2 | Maximum over the last n\_months calendar months |
| `moving_sum_days` | 2 | Sum over the last n\_days calendar days: moving\_sum\_days(x, n\_days) |
| `moving_min_days` | 2 | Minimum over the last n\_days calendar days |
| `moving_max_days` | 2 | Maximum over the last n\_days calendar days |
| `sum_since` | 2 | Sum of x since a reset condition last fired |
| `min_since` | 2 | Minimum of x since reset |
| `max_since` | 2 | Maximum of x since reset |
| `count_since` | 2 | Steps on which a condition held since reset |
| `steps_since` | 1 | Steps elapsed since reset (0 on a reset step) |
| `latch` | 3 | Sample x when a condition holds, else hold the last sample: latch(x, condition, init) |

Two names are deliberately absent. There is no `log`, so write the explicit `ln`
or `log10`. There is no `avg` or `average`. The function is `mean`, named
for the specific statistic, because "average" is the family that also contains the
median and mode.

The calendar pair `month_at` and `days_in_month_at` exists for order-ahead
pattern lookups. Orders are placed `lag` days before delivery, so the demand
pattern belongs to the arrival month:

```ini
order = annual * table.pattern(month_at(3)) / days_in_month_at(3)
```

Negative offsets look back. The engine computes the offset date exactly from the
calendar, so year boundaries and leap years need no hand-written
logic, and any offset length works.

### Lookup tables

Call a named table defined in a `[table.*]` section like a function.
`table.my_table(x)` interpolates in 1D and `table.my_table(x, y)` in 2D.

```ini
flow = table.rating(node.reach_5.dsflow)
release = table.pump_rating(sim.month, node.dam.volume)
```

See [lookup tables](tables.md) for more.

### Program blocks

A value can be a `{ ... }` program block. It holds statements terminated by `;`, then a
bare final expression whose value is the block's value. Statements are local
assignments and assertions.

```ini
pond_demand = {
    target = table.monthly_demand(sim.month);
    recent = moving_mean(node.headwater.ds_1, 30, 0.0);
    assert(target >= 0);
    min(target, recent * const.demand_fraction)
    }
```

- The final line must be a bare expression with no `;`. A terminated
  final line is a load error. The block never falls back to a default value.
- Locals are bare names, matched in any case and private to their block. A
  local must be assigned above its first use. It cannot take the name of any
  inbuilt function or reserved word.
- `assert(cond)` stops the run when `cond` is 0 or NaN. The error names the
  statement, node and timestep. NaN is the case most worth catching.
- A block is legal only as the entire value.

### Temporal functions

These functions keep state from earlier timesteps. Their state advances exactly once
per timestep, whether or not the function is evaluated. A `moving_mean` inside an untaken `if` branch
still updates, so its value depends only on its input series, not on
the branches past evaluations took.

**Moving windows.** `moving_sum(x, n, default)`, `moving_mean`, `moving_min` and `moving_max` compute over the
last `n` steps. `n` and `default` must be known when the model loads,
because the window is sized then. Each can be a number, arithmetic on
numbers such as `4 * 7`, or a local variable or function argument that comes to
a number. Neither can read `const.*`.
`default` pre-fills the window, so the statistic is defined from the
first step.

```ini
recent_flow = moving_mean(node.gauge_1.dsflow, 30, 0.0)
```

**Annual, monthly and daily windows.** `moving_sum_years(x, n_years,
wy_month)` and the related functions work differently. They first bucket `x` by calendar period,
with one running total per water year, month or day. They then report the statistic
over the last `n` buckets, not the last `n` steps. There is no
`default`, because a bucket not yet reached contributes nothing.
`moving_*_years` takes an anchor month, `wy_month` (1-12). A new water year
starts the first time the month reaches `wy_month`. `moving_*_months`/
`moving_*_days` need no anchor, because a new bucket starts every calendar
month or day.

```ini
# Trailing 3-year total, water year starting 1 July
three_yr_diversion = moving_sum_years(node.town.diversion, 3, 7)

# Trailing 12-month mean
rolling_12mo_total = moving_sum_months(node.gauge_1.dsflow, 12)
```

`moving_min_years`/`max` and their monthly and daily equivalents suppress
NaN. A NaN input does not change the tracked extremum, as with plain
`moving_min`/`max`. `moving_sum_years` and the monthly and daily sums still
poison on NaN, like plain `moving_sum`. A real gap in the data should
make that year's total suspect instead of vanishing. This matters if you build a value with
`if(cond, x, nan)` to make it count only on certain steps. That composes
into `moving_max_years`, but needs `infill(..., 0)` to compose into
`moving_sum_years`. `infill` substitutes the value rather than dropping the element, so the fill is stated at the call site:

```ini
daily_total = if(sim.new_day, moving_sum_days(node.gauge_1.dsflow, 1), nan)
peak_daily_total_wy = moving_max_years(daily_total, 5, 7)
sum_daily_totals_wy = moving_sum_years(infill(daily_total, 0), 5, 7)
```

**Event windows.** The `*_since` family accumulates since a reset condition
last fired. The last argument is always the reset condition. On the
step the reset fires, the accumulator clears first and then includes that step's
contribution. On 1 July, "usage this water year" equals that
day's usage, not zero. The start of the run counts as a reset.

```ini
used_wy = sum_since(node.town.diversion, sim.new_month && sim.month == 7)
dry_spell = steps_since(node.gauge.dsflow > const.low_flow_threshold)
spill_days = count_since(node.dam.ds_1_spill > 0, sim.new_year)
```

`sum_since`/`*_since` and the calendar flags deliberately carry no
water-year setting of their own. The boundary is an expression written
where it is used, or named once per model in a [user-defined
function](fn.md), because the water year varies from valley to valley.
`moving_*_years` above is the one exception. A trailing
multi-year window needs more than a reset condition can express, so it
takes `wy_month` directly.

### User-defined functions

Call a function defined in the [`[fn]` section](fn.md) with the `fn.`
prefix:

```ini
order = fn.net_demand(data.town.by_name.population, sim.day_of_year)
```

### Model variables

Read a value published by a [`[var.*]` block](vars.md) like any series,
including with the offset syntax:

```ini
release = min(this.order, var.accounting.headroom)
prev = var.accounting.headroom[-1, 0.0]
```

### Notes

- Kalix evaluates each expression once per timestep.

- Kalix optimises simple constants and data references for performance.

- Whitespace is ignored, so `a+b` and `a + b` are equivalent.

- Names (functions, parameters, var blocks and keys) are not case
  sensitive, whether you call them or define them.

- A local variable, a function or a parameter cannot take the name of an inbuilt
  function, a temporal function or a reserved word (`assert`, `this`, `self`,
  `nan`, `inf`). The load error names the clash.

[Referencing Input Data](referencing-input-data.md)[Referencing Model Results](referencing-model-results.md)[Simulation Context Vars](simulation-context-vars.md)[Constants](constants.md)[Tables](tables.md)
