---
title: "Simulation Context Vars"
---

# Simulation context variables

The `sim.*` namespace gives the current simulation date and timestep. These variables build time-dependent logic into a model.

### Available variables

| Variable | Description | Example value |
| --- | --- | --- |
| `sim.year` | Current calendar year | `2020` |
| `sim.month` | Current month (1-12) | `6` |
| `sim.day` | Current day of month (1-31) | `15` |
| `sim.day_of_year` | Day of year (1-366) | `167` |
| `sim.step` | Simulation timestep counter (from 0) | `42` |
| `sim.new_day` | 1 on the first step of a calendar day, else 0 | `1` |
| `sim.new_month` | 1 on the first step of a calendar month, else 0 | `0` |
| `sim.new_year` | 1 on the first step of a calendar year, else 0 | `0` |
| `sim.days_in_month` | Days in the current month (leap-aware) | `29` |
| `sim.days_in_year` | Days in the current year | `366` |
| `sim.is_leap` | 1 in a leap year, else 0 | `1` |

### Examples

```
# Seasonal demand multiplier (higher in summer months)
demand= if(sim.month >= 11 || sim.month <= 2, 1.5, 1.0) * base_demand

# Environmental flow requirement varies by month
min_flow= if(sim.month >= 6 && sim.month <= 8, 50, 100)

# Irrigation season (Oct-Apr)
irrigation_active= if(sim.month >= 10 || sim.month <= 4, 1, 0)
```

### Calendar boundary flags

The `sim.new_*` flags are 1.0 on the first simulation step of each calendar
day, month or year, and on the first step of the run. They are 0.0 otherwise.
They exist because the obvious condition is true too often at sub-daily timesteps.
`sim.month == 7 && sim.day == 1` is true for every hourly step of 1 July,
so anything it resets would reset on every step of that day. The flag is 1.0 on the
first of those steps only.

Their main use is as reset conditions for the
[temporal functions](dynamic-expressions.md#temporal-functions):

```ini
# Water-year accounting: total diversions since 1 July
used_wy = sum_since(node.town.diversion, sim.new_month && sim.month == 7)
```

Kalix deliberately has no water-year variable, because the start month
varies from valley to valley. The boundary is thus written where it is used, or
named once per model as a [user-defined function](fn.md) such as
`new_wy() = sim.new_month && sim.month == 7`.

The `sim.*` variables do not support offset syntax.
