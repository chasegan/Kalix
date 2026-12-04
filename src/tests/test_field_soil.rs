// Tests for the field's soil water balance: a root-zone store that dries by
// evapotranspiration, fills with rain and irrigation, and orders water to meet
// its deficit. Every term is a recorded series, and the balance closes to
// machine precision on every step.
//
// One crop, planted over the whole field on day 1 and never harvested, so the
// fallow has no area and the crop's bucket is the field's: the soil is one
// layer, 1 m of it at 100 mm/m. Working in mm over the field's area:
// 1 mm x 1 km2 = 1 ML. The rigs use area = 2 km2, so 1 mm is 2 ML.

use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;

const ALL: &str = "node.paddock.crop_1_depletion\nnode.paddock.crop_1_orders_en_route\nnode.paddock.crop_1_order\nnode.paddock.crop_1_order_due\nnode.paddock.crop_1_area\nnode.paddock.crop_1_days\nnode.paddock.fallow_depletion\nnode.paddock.usflow\nnode.paddock.crop_1_ks\nnode.paddock.et\nnode.paddock.et_vol\nnode.paddock.rain\nnode.paddock.rain_vol\nnode.paddock.intercepted\nnode.paddock.evap\nnode.paddock.excess\nnode.paddock.supply\nnode.paddock.escape\nnode.paddock.bypass\nnode.paddock.return_flow\nnode.paddock.dsflow\nnode.paddock.ds_1";

/// A supply storage above the field, `river_lag` steps of routing between,
/// and a gauge below. `{field}` is the field's properties after area and
/// available_water; `kcb` and `p` lines go to the crop, and `order` is the
/// crop's rule. The evaporation layer never dries (rew just under tew, both
/// huge), so the surface adds ke = kc_max − kcb = 0.2 to the crop's coefficient
/// every day and the arithmetic stays in sight: ET = (ks × kcb + 0.2) × evap.
fn rig(river_lag: usize, field: &str) -> String {
    let mut crop = String::new();
    let mut props = String::new();
    for line in field.lines() {
        if line.starts_with("kcb ") || line.starts_with("p ") {
            crop.push_str(line); crop.push('\n');
        } else if let Some(rule) = line.strip_prefix("order = ") {
            props.push_str("crop_1_order = "); props.push_str(rule); props.push('\n');
        } else {
            props.push_str(line); props.push('\n');
        }
    }
    if !crop.contains("kcb ") { crop.push_str("kcb = 1\n"); }
    if !props.contains("tew") { props.push_str("tew = 1000\nrew = 999\n"); }
    format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-10

[crop.grass]
root_depth = 1000
{crop}
[var.day]
phase = ras
n = var.day.n[-1, 0] + 1

[node.dam]
type = storage
loc = 0, 0
initial_volume = 5000
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0.0      , 0.0        , 0.0       , 0.0,
             1.0      , 10000.0    , 0.1       , 0.0,
             2.0      , 20000.0    , 0.1       , 1.0E9,
ds_1_outlet = 0, 10000
ds_1 = river

[node.river]
type = routing
loc = 0, 10
lag = {river_lag}
ds_1 = paddock

[node.paddock]
type = field
loc = 0, 20
area = 2
available_water = 100
interception = 0
fallow = grass
crop_1 = grass
crop_1_plant = 2
{props}
ds_1 = outlet

[node.outlet]
type = gauge
loc = 0, 30

[outputs]
{ALL}
node.dam.ds_1_order
node.outlet.usflow
"#)
}

fn run(ini: &str) -> Model {
    let mut model = IniModelIO::read_model_string(ini).expect("model should load");
    model.configure().expect("model should configure");
    model.run().expect("simulation should run");
    model
}

fn load_err(ini: &str) -> String {
    let mut model = IniModelIO::read_model_string(ini).expect("model should load");
    model.configure().map(|_| ()).and_then(|_| model.run()).err().expect("should fail").to_string()
}

fn series(model: &mut Model, name: &str) -> Vec<f64> {
    let idx = model.data_cache.get_series_idx(name, false)
        .unwrap_or_else(|| panic!("missing series {}", name));
    model.data_cache.series[idx].values.clone()
}

/// The crop's states and orders are per slot: `depletion` is `crop_1_depletion`
fn s(model: &mut Model, output: &str) -> Vec<f64> {
    let output = match output {
        "depletion" | "ks" | "order" | "order_due" | "orders_en_route" => format!("crop_1_{output}"),
        other => other.to_string(),
    };
    series(model, &format!("node.paddock.{output}"))
}

fn assert_close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} vs {b}");
}

/// rain + (supply - escape) = et + excess + change in water held, every step,
/// and at the node usflow = supply + bypass, ds_1 = bypass + excess.
fn assert_balance_closes(model: &mut Model) {
    let (dep, rain, et, excess, supply, escape, bypass, usflow, ds_1) = (
        s(model, "depletion"), s(model, "rain_vol"), s(model, "et_vol"), s(model, "excess"),
        s(model, "supply"), s(model, "escape"), s(model, "bypass"), s(model, "usflow"), s(model, "ds_1"));
    let area = 2.0;
    let intercepted = s(model, "intercepted");
    let return_flow = s(model, "return_flow");
    for t in 1..dep.len() {
        // depletion is recorded at the end of the step, so the change in water held over step t
        // is -(dep[t] - dep[t-1]) x area
        let d_held = -(dep[t] - dep[t - 1]) * area;
        assert_close(rain[t] - intercepted[t] * area + supply[t] - escape[t], et[t] + excess[t] + d_held, &format!("soil balance on step {t}"));
        assert_close(usflow[t], supply[t] + bypass[t], &format!("usflow on step {t}"));
        assert_close(ds_1[t] + return_flow[t], bypass[t] + excess[t], &format!("ds_1 + return flow on step {t}"));
    }
}

#[test]
fn test_a_rain_fed_field_dries_fills_and_sheds_excess() {
    // No order, so no supply. p = 0.5, kcb = 1, evap = 4 mm: (1 + 0.2) x 4 = 4.8 mm a day while
    // unstressed. Rain 30 mm on day 3 and 80 mm on day 5.
    let mut model = run(&rig(0, "evap = 4\nkcb = 1\np = 0.5\ninitial_depletion = 20\nrain = if(var.day.n == 3, 30, if(var.day.n == 5, 80, 0))"));
    let dep = s(&mut model, "depletion");
    let ks = s(&mut model, "ks");
    let et = s(&mut model, "et");
    let excess = s(&mut model, "excess");
    // depletion is the value at the end of each step.
    // Day 1: opening depletion 20, well inside the readily available water (p for 4.8 mm/day
    // is 0.508, so 50.8 mm): ks 1; et = 4.8 mm = 9.6 ML; closes at 24.8
    assert_eq!(ks[0], 1.0);
    assert_close(et[0], 4.8, "mm");
    assert_close(s(&mut model, "et_vol")[0], 9.6, "ML");
    assert_close(dep[0], 24.8, "day 1");
    // Day 2: 24.8 -> 29.6. Day 3: et 4.8 then rain 30: 29.6 + 4.8 - 30 = 4.4
    assert_close(dep[1], 29.6, "day 2");
    assert_eq!(excess[2], 0.0);
    assert_close(dep[2], 4.4, "day 3");
    // Day 4: 4.4 -> 9.2. Day 5: et 4.8 then rain 80: 9.2 + 4.8 - 80 = -66, so excess 66 mm = 132 ML, closes full
    assert_close(dep[3], 9.2, "day 4");
    assert_close(excess[4], 132.0, "excess");
    assert_eq!(dep[4], 0.0);
    assert_close(s(&mut model, "ds_1")[4], 132.0, "excess leaves down ds_1");
    // A result named for a property reports the property: rain and evap in mm, rain_vol in ML
    assert_eq!(s(&mut model, "rain")[4], 80.0);
    assert_eq!(s(&mut model, "rain_vol")[4], 160.0);
    assert_eq!(s(&mut model, "evap")[4], 4.0);
    assert_eq!(s(&mut model, "supply").iter().sum::<f64>(), 0.0, "rain-fed: never irrigated");
    assert_balance_closes(&mut model);
}

#[test]
fn test_stress_reduces_evapotranspiration_as_the_soil_dries() {
    // Dry start, no rain: ks falls from (100 - 60)/50 = 0.8 towards 0 and the transpiration
    // with it; the wet surface's 0.2 is not stressed. The crop's p of 0.54 reads 0.5 under
    // the FAO-56 adjustment, since its unstressed ETc is (1 + 0.2) x 5 = 6 mm/day.
    let mut model = run(&rig(0, "evap = 5\nkcb = 1\np = 0.54\ninitial_depletion = 60"));
    let ks = s(&mut model, "ks");
    let et = s(&mut model, "et");
    let dep = s(&mut model, "depletion");
    assert_close(ks[0], 0.8, "ks on day 1: 40 / 50");
    assert_close(et[0], 5.0, "(0.8 x 1 + 0.2) x 5 mm");
    assert_close(s(&mut model, "et_vol")[0], 10.0, "x 2 km2");
    assert_close(dep[0], 65.0, "at the end of day 1");
    assert_close(ks[1], 0.7, "ks on day 2: 35 / 50");
    assert!(ks.iter().zip(ks.iter().skip(1)).all(|(a, b)| b < a), "ks falls every day");
    assert!(dep.last().unwrap() < &100.0, "and the soil never quite empties");
    assert_balance_closes(&mut model);
}

#[test]
fn test_irrigation_fills_the_room_left_after_rain_and_bypasses_the_rest() {
    // Ordered 100 ML (50 mm) every day. Day 1: opening 40, et 2.4 mm -> 42.4, no rain: room
    // 42.4 mm = 84.8 ML taken, 15.2 bypassed, closes full. Day 2: et 2.4 -> 2.4, rain 10 -> 0
    // with 7.6 mm excess, room 0: all 100 bypassed.
    let mut model = run(&rig(0, "evap = 2\nkcb = 1\np = 0.5\ninitial_depletion = 40\nrain = if(var.day.n == 2, 10, 0)\norder = 100"));
    assert_eq!(s(&mut model, "usflow")[0], 100.0);
    assert_close(s(&mut model, "supply")[0], 84.8, "supply");
    assert_close(s(&mut model, "bypass")[0], 15.2, "bypass");
    assert_close(s(&mut model, "depletion")[0], 0.0, "full after irrigation");
    assert_close(s(&mut model, "excess")[1], 15.2, "7.6 mm of rain on a nearly full profile");
    assert_eq!(s(&mut model, "supply")[1], 0.0, "no room left after the rain");
    assert_eq!(s(&mut model, "bypass")[1], 100.0);
    assert_close(s(&mut model, "ds_1")[1], 115.2, "ds_1");
    assert_balance_closes(&mut model);
}

#[test]
fn test_return_flow_with_no_link_leaves_the_model_at_the_field() {
    // As the test above, with half the excess caught as return flow. ds_2 has no link,
    // so that water leaves the model at the field and the model still balances.
    let mut model = run(&rig(0, "evap = 2\nkcb = 1\np = 0.5\ninitial_depletion = 40\nrain = if(var.day.n == 2, 10, 0)\norder = 100\nreturn_fraction = 0.5"));
    let returned: f64 = s(&mut model, "return_flow").iter().sum();
    assert_close(returned, 7.6, "half of the 15.2 ML of excess on day 2");
    assert_close(s(&mut model, "dsflow")[1], s(&mut model, "ds_1")[1], "dsflow is ds_1: there is no ds_2");
    let mbal: std::collections::HashMap<String, f64> = model.get_mass_balance_data().into_iter()
        .map(|(name, _, v)| (name, v)).collect();
    let passed_outlet: f64 = series(&mut model, "node.outlet.usflow").iter().sum();
    assert_close(mbal["outlet"] * 10.0, -passed_outlet, "the outlet's mass balance");
    assert!(mbal.values().sum::<f64>().abs() < 1e-9, "the model balances: {}", mbal.values().sum::<f64>());
}

#[test]
fn test_escape_leaves_the_model_and_the_take_allows_for_it() {
    // efficiency 0.8: room 40 mm = 80 ML at the soil needs 100 ML at the pump, of which 20 escapes
    let mut model = run(&rig(0, "evap = 0\nkcb = 1\ninitial_depletion = 40\nefficiency = 0.8\norder = 150"));
    assert_eq!(s(&mut model, "supply")[0], 100.0);
    assert_close(s(&mut model, "escape")[0], 20.0, "escape");
    assert_eq!(s(&mut model, "bypass")[0], 50.0);
    assert_eq!(s(&mut model, "depletion")[0], 0.0);
    assert_balance_closes(&mut model);
    let mbal: std::collections::HashMap<String, f64> = model.get_mass_balance_data().into_iter()
        .map(|(name, _, v)| (name, v)).collect();
    // Over 10 steps: 80 ML into the soil and 20 ML of escape leave the model at the field,
    // and the rest of what the dam released reaches the outlet gauge. The gauge has no
    // downstream link, so that water leaves the model there.
    assert_close(mbal["paddock"] * 10.0, -100.0, "the field's mass balance");
    let passed_outlet: f64 = series(&mut model, "node.outlet.usflow").iter().sum();
    assert_close(mbal["outlet"] * 10.0, -passed_outlet, "the outlet's mass balance");
    // Every node emitted what it said it did: what the nodes created is what left
    assert_close(mbal.values().sum::<f64>(), 0.0, "the model balances");
}

#[test]
fn test_the_default_rule_and_what_it_reads() {
    // The IDE template's rule, with a target of 20 mm: top the soil up to 20 mm depletion, at
    // most 120 mm a day, grossed up for escape, less what is already on its way. No travel time.
    // The soil starts at 45 mm, inside the readily available water (p for 2.4 mm/day is
    // 0.604, so 60.4 mm), so ks = 1 and it dries 2.4 mm a day. The rule reads yesterday's
    // closing depletion: on day 1 there is none and it reads the fallback 0, so nothing is
    // ordered and the soil closes at 47.4. Day 2 reads 47.4 and orders 2 km2 x 27.4 mm / 0.8 =
    // 68.5 ML, of which 54.8 reach the soil: 47.4 + 2.4 - 27.4 = 22.4. From then on it orders
    // the day's drying, 2 x 2.4 / 0.8 = 6.
    let mut model = run(&rig(0, "evap = 2\nkcb = 1\ninitial_depletion = 45\nefficiency = 0.8\norder = this.area * clamp(this.crop_1_depletion[-1, 0] - 20, 0, 120) / this.efficiency - this.crop_1_orders_en_route[-1, 0]"));
    for (t, want) in [0.0, 68.5, 6.0, 6.0].iter().enumerate() {
        assert_close(s(&mut model, "order")[t], *want, &format!("order on day {}", t + 1));
    }
    for (t, want) in [47.4, 22.4, 22.4, 22.4].iter().enumerate() {
        assert_close(s(&mut model, "depletion")[t], *want, &format!("depletion on day {}, held at the target from day 2", t + 1));
    }
    assert_eq!(s(&mut model, "orders_en_route")[1], 0.0, "no travel time: an order arrives the day it is placed, nothing is ever en route");
    assert_balance_closes(&mut model);
}

#[test]
fn test_orders_en_route_stop_the_deficit_being_ordered_again_while_water_travels() {
    // 3 steps of travel time, drying 1.2 mm a day. Day 1 reads the fallback and orders
    // nothing. Day 2 reads 46.2 and orders 52.4. Without the en-route term days 3 and 4 would
    // order the whole deficit again; with it they order the day's drying only, and the 52.4
    // arrives on day 5.
    let mut model = run(&rig(3, "evap = 1\nkcb = 1\ninitial_depletion = 45\norder = this.area * clamp(this.crop_1_depletion[-1, 0] - 20, 0, 120) - this.crop_1_orders_en_route[-1, 0]"));
    let check = |model: &mut Model, name: &str, want: [f64; 5]| {
        for (t, w) in want.iter().enumerate() {
            assert_close(s(model, name)[t], *w, &format!("{name} on day {}", t + 1));
        }
    };
    check(&mut model, "order", [0.0, 52.4, 2.4, 2.4, 2.4]);
    // On its way at the end of each day: today's order included, the one arriving today not
    check(&mut model, "orders_en_route", [0.0, 52.4, 54.8, 57.2, 7.2]);
    check(&mut model, "order_due", [0.0, 0.0, 0.0, 0.0, 52.4]);
    assert_close(s(&mut model, "usflow")[4], 52.4, "the first order arrives on day 5");
    assert_close(s(&mut model, "depletion")[4], 24.8, "49.8 at the start of day 5, + 1.2 of et, - 26.2 delivered");
    assert_balance_closes(&mut model);
}

#[test]
fn test_depletion_is_the_end_of_step_state() {
    // depletion is reported at the end of the step, as a storage's volume is, so a rule reads
    // yesterday's value with an offset: today's does not exist yet when the order is placed.
    let mut model = run(&rig(0, "evap = 5\nkcb = 1\ninitial_depletion = 10\norder = this.crop_1_depletion[-1, 0]"));
    assert_eq!(s(&mut model, "order")[0], 0.0, "nothing to read on the first step");
    assert_eq!(s(&mut model, "order")[1], s(&mut model, "depletion")[0]);
    let err = load_err(&rig(0, "evap = 5\nkcb = 1\norder = this.crop_1_depletion"));
    assert!(err.contains("no value yet") && err.contains("[-1, 0.0]"), "got: {err}");
}

#[test]
fn test_interception_takes_the_first_of_the_rain() {
    // Rain reaches the soil only beyond interception x evap: with evap 4 and Source
    // Irrigator's 0.2, the first 0.8 mm of a day's rain is intercepted and lost. 3 mm of rain
    // puts 2.2 on the soil; 0.5 mm is intercepted entirely. (Bare ground, kcb 0, evaporates
    // 1.2 x 4 = 4.8 a day from its wet surface.)
    let mut model = run(&rig(0, "evap = 4\nkcb = 0\ninitial_depletion = 50\nrain = if(var.day.n == 1, 3, if(var.day.n == 2, 0.5, 0))").replace("interception = 0\n", "interception = 0.2\n"));
    assert_eq!(s(&mut model, "rain")[..2], [3.0, 0.5]);
    assert_close(s(&mut model, "intercepted")[0], 0.8, "day 1");
    assert_close(s(&mut model, "depletion")[0], 52.6, "50 + 4.8 - (3 - 0.8)");
    assert_close(s(&mut model, "intercepted")[1], 0.5, "day 2: all of it");
    assert_close(s(&mut model, "depletion")[1], 57.4, "nothing reached the soil");
    assert_balance_closes(&mut model);
    // Left at the default of 0, rain is taken as given
    let mut model = run(&rig(0, "evap = 4\nkcb = 0\ninitial_depletion = 50\nrain = 3"));
    assert_eq!(s(&mut model, "intercepted")[0], 0.0);
    assert_close(s(&mut model, "depletion")[0], 51.8, "50 + 4.8 - 3");
}

#[test]
fn test_return_flow_is_the_share_of_excess_the_farm_catches() {
    // 100 ML ordered against 42.4 mm of room (84.8 ML): 15.2 bypassed, and bypass goes down
    // ds_1 whole. Day 2: 7.6 mm of excess (15.2 ML); with return_fraction 0.75, 11.4 is the
    // return flow and 3.8 goes down ds_1 with the bypass. The rig has no link on ds_2, so the
    // field has no ds_2: the return flow leaves the model here, and dsflow is ds_1 (ADR-0026).
    let mut model = run(&rig(0, "evap = 2\nkcb = 1\np = 0.5\ninitial_depletion = 40\nrain = if(var.day.n == 2, 10, 0)\norder = 100\nreturn_fraction = 0.75"));
    assert_close(s(&mut model, "bypass")[0], 15.2, "bypass");
    assert_eq!(s(&mut model, "return_flow")[0], 0.0, "no excess, nothing to return");
    assert_close(s(&mut model, "ds_1")[0], 15.2, "bypass is not subject to the fraction");
    assert_close(s(&mut model, "excess")[1], 15.2, "excess");
    assert_eq!(s(&mut model, "bypass")[1], 100.0);
    assert_close(s(&mut model, "return_flow")[1], 11.4, "15.2 x 0.75");
    assert_close(s(&mut model, "ds_1")[1], 103.8, "bypass + the other 3.8");
    assert_close(s(&mut model, "dsflow")[1], 103.8, "dsflow is the outlets that exist");
    assert_balance_closes(&mut model);
}

#[test]
fn test_runoff_returns_to_the_farm_storage_next_step() {
    // The loop a farm model writes: the caught runoff leaves on ds_2 into a blackhole, and an
    // inflow node above the storage recreates it one step later. The field is defined below
    // the storage, so the offset is what makes it possible; the mass balance pairs the two by
    // name.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-05

[crop.grass]
root_depth = 1000
kcb = 1

[var.day]
phase = ras
n = var.day.n[-1, 0] + 1

[node.returns]
type = inflow
loc = 0, 0
inflow = node.paddock.return_flow[-1, 0]
ds_1 = dam

[node.dam]
type = storage
loc = 0, 10
initial_volume = 5000
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0.0      , 0.0        , 0.0       , 0.0,
             1.0      , 10000.0    , 0.1       , 0.0,
             2.0      , 20000.0    , 0.1       , 1.0E9,
ds_1_outlet = 0, 10000
ds_1 = paddock

[node.paddock]
type = field
loc = 0, 20
area = 2
available_water = 100
tew = 1000
rew = 999
fallow = grass
interception = 0
return_fraction = 0.8
rain = if(var.day.n == 1, 30, 0)
ds_1 = river
ds_2 = drain

[node.drain]
type = blackhole
loc = 10, 30

[node.river]
type = gauge
loc = 0, 30

[outputs]
node.returns.dsflow
node.paddock.excess
node.paddock.ds_1
node.paddock.ds_2
node.drain.usflow
node.dam.volume
"#;
    let mut model = run(ini);
    // Day 1: 30 mm on a full profile is 60 ML of excess: 48 out ds_2 to the drain, 12 down ds_1;
    // day 2: the 48 arrives at the dam
    assert_eq!(series(&mut model, "node.paddock.excess")[0], 60.0);
    assert_eq!(series(&mut model, "node.paddock.ds_2")[0], 48.0);
    assert_eq!(series(&mut model, "node.drain.usflow")[0], 48.0, "the blackhole takes what the inflow node recreates");
    assert_eq!(series(&mut model, "node.paddock.ds_1")[0], 12.0, "the rest goes on to the river");
    assert_eq!(series(&mut model, "node.returns.dsflow")[..2], [0.0, 48.0]);
    assert_eq!(series(&mut model, "node.dam.volume")[..2], [5000.0, 5048.0]);
    let same_step = ini.replace("return_flow[-1, 0]", "return_flow");
    let err = load_err(&same_step);
    assert!(err.contains("no value yet"), "a same-step loop is refused: {err}");
}

#[test]
fn test_field_validation() {
    assert!(load_err(&rig(0, "").replace("available_water = 100", "available_water = 0")).contains("available_water must be a positive number"));
    assert!(load_err(&rig(0, "efficiency = 0")).contains("efficiency must be greater than 0"));
    assert!(load_err(&rig(0, "efficiency = 1.2")).contains("efficiency must be greater than 0 and at most 1"));
    let bad_p = IniModelIO::read_model_string(&rig(0, "p = 1")).err().expect("should not load").to_string();
    assert!(bad_p.contains("Crop 'grass': p must be at least 0 and less than 1"), "p is the crop's: {bad_p}");
    assert!(load_err(&rig(0, "initial_depletion = 150")).contains("initial_depletion must be between 0 and what the soil holds"));
    let no_fallow = rig(0, "").replace("fallow = grass\n", "");
    assert!(load_err(&no_fallow).contains("needs a fallow"));
    let no_such_crop = rig(0, "").replace("crop_1 = grass", "crop_1 = lucerne");
    let err = IniModelIO::read_model_string(&no_such_crop).err().expect("should not load").to_string();
    assert!(err.contains("No crop 'lucerne' is declared for crop_1"), "got: {err}");
    let no_plant = rig(0, "").replace("crop_1_plant = 2\n", "");
    assert!(load_err(&no_plant).contains("crop_1 needs crop_1_plant"));
    let gap = rig(0, "crop_3 = grass\ncrop_3_plant = 1");
    let err = IniModelIO::read_model_string(&gap).err().expect("should not load").to_string();
    assert!(err.contains("crop_2 properties but no crop_2") || err.contains("without gaps"), "got: {err}");
    let no_area = rig(0, "").replace("\narea = 2\n", "\n");
    assert!(load_err(&no_area).contains("area must be a positive number"));
}

#[test]
fn test_field_round_trips_every_property() {
    let ini = rig(0, "evap = 4\nrain = 1\nkcb = 0.9\np = 0.6\ninitial_depletion = 20\nefficiency = 0.8\nreturn_fraction = 0.7\norder = 5").replace("interception = 0\n", "interception = 0.2\n");
    let model = IniModelIO::read_model_string(&ini).expect("model should load");
    let rendered = IniModelIO::model_to_string(&model);
    for line in ["area = 2", "available_water = 100", "tew = 1000", "rew = 999", "evap = 4", "rain = 1", "kcb = 0.9", "p = 0.6", "initial_depletion = 20", "efficiency = 0.8", "interception = 0.2", "return_fraction = 0.7", "fallow = grass", "crop_1 = grass", "crop_1_plant = 2", "crop_1_order = 5"] {
        assert!(rendered.contains(line), "'{line}' survives save:\n{rendered}");
    }
    let reloaded = IniModelIO::read_model_string(&rendered).expect("canonical render should re-load");
    assert_eq!(IniModelIO::model_to_string(&reloaded), rendered);
    // Defaults are not written: the rig's own interception line is removed so the default applies
    let plain = IniModelIO::model_to_string(&IniModelIO::read_model_string(&rig(0, "").replace("interception = 0\n", "")).unwrap());
    for key in ["p =", "efficiency =", "interception =", "return_fraction =", "initial_depletion ="] {
        assert!(!plain.contains(key), "default '{key}' is not written:\n{plain}");
    }
}

