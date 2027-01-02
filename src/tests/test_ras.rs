use crate::io::ini_model_io::IniModelIO;

fn load(ini: &str) -> crate::model::Model {
    IniModelIO::read_model_string(ini).expect("model should load")
}

fn load_err(ini: &str) -> String {
    IniModelIO::read_model_string(ini).err().expect("expected a load error").to_string()
}

fn run(ini: &str) -> crate::model::Model {
    let mut model = load(ini);
    model.configure().expect("model should configure");
    model.run().expect("simulation should run");
    model
}

fn series(model: &mut crate::model::Model, name: &str) -> Vec<f64> {
    let idx = model.data_cache.get_series_idx(name, false)
        .unwrap_or_else(|| panic!("no series '{}'", name));
    model.data_cache.series(idx).values.clone()
}

fn balance(model: &crate::model::Model, name: &str) -> f64 {
    let idx = model.account_manager.get_account_idx(name).unwrap();
    model.account_manager.get_account_balance(idx)
}

const TAIL: &str = r#"
[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[outputs]
node.src.dsflow
"#;

#[test]
fn test_ras_water_year_reset() {
    // Annual refill is now explicit policy: set_full at start_water_year(7).
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.rollover]
targets = acc.g1
trigger = start_water_year(7)
action  = set_full
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 42.0, "account refilled at water year start");
}

#[test]
fn test_ras_water_year_month_from_const() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[const]
wy = 7

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.rollover]
targets = acc.g1
trigger = start_water_year(const.wy)
action  = set_full
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 42.0, "month resolved from [const]");
}

/// A month that is not a whole number from 1 to 12 is refused where the
/// model is read, with the line, and with the constant's name when the month
/// comes from one. The name reads the same as it does at the start of a run.
#[test]
fn test_ras_bad_water_year_month_is_refused_at_load_by_line_and_name() {
    let ini = |const_value: &str, trigger: &str| format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[const]
wy = {const_value}

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.rollover]
targets = acc.g1
trigger = {trigger}
action  = set_full
{TAIL}"#);
    let refused = |const_value: &str, trigger: &str| -> String {
        match crate::io::ini_model_io::IniModelIO::read_model_string(&ini(const_value, trigger)) {
            Ok(_) => panic!("{trigger} with wy = {const_value} was read"),
            Err(e) => e.to_string(),
        }
    };
    let literal = refused("7", "start_water_year(13)");
    assert!(literal.starts_with("Error on line "), "{literal}");
    assert!(literal.ends_with(": start_water_year month must be a whole number 1-12, got 13"), "{literal}");
    let fraction = refused("7", "start_water_year(1.5)");
    assert!(fraction.ends_with("whole number 1-12, got 1.5"), "{fraction}");
    let constant = refused("13", "start_water_year(Const.WY)");
    assert!(constant.starts_with("Error on line "), "{constant}");
    assert!(constant.ends_with(": start_water_year month must be a whole number 1-12, but const.wy is 13"), "{constant}");
}

/// A constant set after load is the month the run uses, and the month a
/// saved model gives on reload. The optimiser sets constants this way.
#[test]
fn test_ras_water_year_month_follows_a_const_set_after_load() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-09-03

[const]
wy = 7

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.rollover]
targets = acc.g1
trigger = start_water_year(const.wy)
action  = set_full
{TAIL}ras.rollover.fired
"#);
    let fired_on = |model: &mut crate::model::Model| -> Vec<usize> {
        series(model, "ras.rollover.fired").iter().enumerate()
            .filter(|(_, &fired)| fired == 1.0).map(|(step, _)| step).collect()
    };
    // As loaded: fires on 1 July, the fourth step.
    let mut model = run(&ini);
    assert_eq!(fired_on(&mut model), [3]);

    // Set to September and run again: fires on 1 September and not in July.
    model.data_cache.constants.set_value("const.wy", 9.0);
    model.run().unwrap();
    let september = fired_on(&mut model);
    assert_eq!(september.len(), 1);
    assert_ne!(september, [3]);

    // The saved text says September, and runs the same way.
    let saved = crate::io::ini_model_io::IniModelIO::model_to_string(&model);
    assert!(saved.contains("wy = 9"), "{saved}");
    assert_eq!(fired_on(&mut run(&saved)), september);

    // A value that is not a month stops the run, and names the constant.
    model.data_cache.constants.set_value("const.wy", 13.0);
    let error = model.run().unwrap_err();
    assert!(error.contains("[ras.rollover]") && error.contains("const.wy is 13"), "{error}");
}

#[test]
fn test_ras_expression_trigger_is_level_semantic() {
    // scale(0.5) while src flows. RAS triggers run before the flow phase, so
    // node-output reads need the explicit previous-step offset (the engine's
    // no-lookahead rule): the trigger first sees flow on day 2 and fires every
    // day after — 4 firings over a 5-day run -> 100 * 0.5^4.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-05

[acc.g1]
accounts = name, size, initial,
           a1, 1000, 100,

[ras.forfeit]
targets = acc.g1
trigger = node.src.dsflow[-1, 0] > 0
action  = scale(0.5)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 100.0 * 0.5f64.powi(4), "level trigger compounds per step");
}

#[test]
fn test_ras_file_order_is_execution_order() {
    // set(10) then debit(3) each step: final balance 7. Reversed order would
    // leave 10 — file order is meaning.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-03

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.first]
targets = acc.g1
trigger = every_step
action  = set(10)

[ras.second]
targets = acc.g1
trigger = every_step
action  = debit(3)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 7.0, "RAS sections execute in file order");
}

#[test]
fn test_ras_roll_cap() {
    // Rolling 2-WY cap of 20: the user (demand 10/d, ample flow) takes 20
    // before 2020-07-01 and exhausts the cap. The 2020 roll banks those
    // debits (nothing expires yet), so WY2020 stays dry all year. The 2021
    // roll expires them, crediting 20 back: the user takes 10/d again.
    let ini = r#"
[kalix]
start = 2020-06-28
end = 2021-07-02

[acc.g1]
accounts = name, size, initial,
           a1, 20, 20,

[ras.roll]
targets = acc.g1
trigger = start_water_year(7)
action  = roll_cap(2)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 10
accounts = a1
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 20

[outputs]
node.u1.diversion
"#;
    let mut model = run(ini);
    let div = series(&mut model, "node.u1.diversion");
    assert_eq!(&div[..3], &[10.0, 10.0, 0.0], "cap of 20 exhausts before the WY boundary");
    assert!(div[3..368].iter().all(|&x| x == 0.0), "banked debits keep WY2020 dry");
    assert_eq!(&div[368..370], &[10.0, 10.0], "2021 roll expires the debits; take resumes");
    assert_eq!(balance(&model, "a1"), 0.0, "20 credited back and re-used");
}

#[test]
fn test_ras_credit_fraction() {
    // credit_fraction credits each account by a fraction of its own size
    // (clamped at size); negative fractions debit.
    //   a1 (size 100, initial 90): +25 -> 100 (clamped), -5 -> 95, twice -> 95
    //   a2 (size 40, initial 0):   +10 - 2 = 8 per day, twice -> 16
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 90,
           a2, 40, 0,

[ras.up]
targets = acc.g1
trigger = every_step
action  = credit_fraction(0.25)

[ras.down]
targets = acc.g1
trigger = every_step
action  = credit_fraction(-0.05)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 95.0, "credit clamped at size, negative debits");
    assert_eq!(balance(&model, "a2"), 16.0, "fraction applies per-account size");
}

#[test]
fn test_ras_runs_before_flow_phase() {
    // Credit lands at the top of the step, so the day's take can use it:
    // credit(5) every step, demand 10 -> diversion is 5 every day.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-03

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.daily_credit]
targets = acc.g1
trigger = every_step
action  = credit(5)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 10
accounts = a1

[outputs]
node.u1.diversion
"#;
    let mut model = run(ini);
    let idx = model.data_cache.get_series_idx("node.u1.diversion", false).expect("diversion series");
    let series = model.data_cache.series(idx).clone();
    assert_eq!(series.values[0], 5.0, "day 1 take sees day 1 credit");
    assert_eq!(series.values[1], 5.0);
    assert_eq!(balance(&model, "a1"), 0.0, "credited then fully drawn each day");
}

#[test]
fn test_ras_reduce_to_carryover() {
    // Carryover limit at start_year: balance 80 reduced to 30.
    let ini = format!(r#"
[kalix]
start = 2019-12-30
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 80,

[ras.carryover]
targets = acc.g1
trigger = start_year
action  = reduce_to(30)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 30.0, "reduce_to caps at the rollover");
}

#[test]
fn test_ras_multi_target_stencilled() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,

[acc.g2]
accounts = name, size,
           b1, 200,

[ras.fill_both]
targets = acc.g1, acc.g2
trigger = every_step
action  = set_full
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 100.0);
    assert_eq!(balance(&model, "b1"), 200.0);
}

#[test]
fn test_ras_parse_errors() {
    let base = |ras: &str| format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,
{ras}
{TAIL}"#);

    // Target must be an acc.* reference
    let err = load_err(&base("[ras.r1]\ntargets = g1\ntrigger = every_step\naction = set_full\n"));
    assert!(err.contains("must be an account group reference"), "unexpected: {}", err);

    // Unknown group
    let err = load_err(&base("[ras.r1]\ntargets = acc.nope\ntrigger = every_step\naction = set_full\n"));
    assert!(err.contains("Unknown account group"), "unexpected: {}", err);

    // Missing action
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\n"));
    assert!(err.contains("missing 'action'"), "unexpected: {}", err);

    // Unknown action
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = obliterate(2)\n"));
    assert!(err.contains("Unknown RAS action"), "unexpected: {}", err);

    // Unexpected property
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = set_full\nwater_year = 7\n"));
    assert!(err.contains("exactly three properties"), "unexpected: {}", err);

    // start_water_year without month
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = start_water_year\naction = set_full\n"));
    assert!(err.contains("needs its month"), "unexpected: {}", err);

    // start_water_year month out of range
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = start_water_year(13)\naction = set_full\n"));
    assert!(err.contains("whole number 1-12"), "unexpected: {}", err);
}

#[test]
fn test_ras_round_trip() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.rollover]
targets = acc.g1
trigger = start_water_year(7)
action  = set_full
{TAIL}"#);
    let model = load(&ini);
    let rendered = IniModelIO::model_to_string(&model);
    let model2 = IniModelIO::read_model_string(&rendered)
        .unwrap_or_else(|e| panic!("canonical render should re-load, got: {}\n---\n{}", e, rendered));
    assert_eq!(model2.ras_systems.len(), 1, "RAS survives round-trip");
    assert!(rendered.contains("trigger = start_water_year(7)"), "trigger re-emitted as written:\n{}", rendered);
}

#[test]
fn test_ras_fixture_annual_rollover_with_recorders() {
    // Hand-computed annual-accounting fixture: one account, a carryover cap
    // and an allocation credit at the water-year boundary (file order:
    // carryover applies BEFORE the credit), and a daily user take.
    //
    //   a1: size 100, initial 30; user takes 5/day (ample flow)
    //   Jun 28: 30-5=25   Jun 29: 20   Jun 30: 15
    //   Jul  1: reduce_to(20) -> 15 (under cap), credit 50 -> 65, take 5 -> 60
    //   Jul  2: 55   Jul 3: 50
    let ini = r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.gs]
accounts = name, size, initial,
           a1, 100, 30,

[ras.carryover]
targets = acc.gs
trigger = start_water_year(7)
action  = reduce_to(20)

[ras.allocation]
targets = acc.gs
trigger = start_water_year(7)
action  = credit(50)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 5
accounts = a1

[outputs]
node.u1.diversion
acc.a1.opening_balance
acc.a1.closing_balance
acc.a1.debits
acc.gs.closing_balance
ras.carryover.fired
"#;
    let mut model = run(ini);

    let open_idx = model.data_cache.get_series_idx("acc.a1.opening_balance", false).expect("opening series");
    let open = model.data_cache.series(open_idx).clone();
    assert_eq!(open.values, vec![30.0, 25.0, 20.0, 65.0, 60.0, 55.0],
        "opening balance is post-RAS, pre-take (Jul 1: reduce_to leaves 15, credit takes it to 65)");

    let close_idx = model.data_cache.get_series_idx("acc.a1.closing_balance", false).expect("closing series");
    let close = model.data_cache.series(close_idx).clone();
    assert_eq!(close.values, vec![25.0, 20.0, 15.0, 60.0, 55.0, 50.0], "closing balance is end of day");

    let deb_idx = model.data_cache.get_series_idx("acc.a1.debits", false).expect("debits series");
    let deb = model.data_cache.series(deb_idx).clone();
    assert_eq!(deb.values, vec![5.0; 6], "debits are node takes only, reset each step");

    // Single-member group aggregate tracks its one account
    let grp_idx = model.data_cache.get_series_idx("acc.gs.closing_balance", false).expect("group series");
    let grp = model.data_cache.series(grp_idx).clone();
    assert_eq!(grp.values, close.values, "group aggregate sums its members");

    let fired_idx = model.data_cache.get_series_idx("ras.carryover.fired", false).expect("fired series");
    let fired = model.data_cache.series(fired_idx).clone();
    assert_eq!(fired.values, vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0], "fired only at the boundary");

    let div_idx = model.data_cache.get_series_idx("node.u1.diversion", false).expect("diversion series");
    let div = model.data_cache.series(div_idx).clone();
    assert_eq!(div.values, vec![5.0; 6], "demand fully met throughout");
}

#[test]
fn test_acc_readable_in_node_expressions() {
    // A user's demand is driven by its own account's opening balance: take a
    // tenth of what it holds each day. Opening balance is the post-RAS,
    // pre-take snapshot, so day 1 demands 10 (of 100), leaving 90; day 2
    // demands 9, and so on.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-04

[acc.g1]
accounts = name, size, initial,
           a1, 100, 100,

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 0.1 * acc.a1.opening_balance
accounts = a1

[outputs]
node.u1.diversion
"#;
    let mut model = run(ini);
    let idx = model.data_cache.get_series_idx("node.u1.diversion", false).expect("diversion series");
    let div = model.data_cache.series(idx).clone();
    let expected = [10.0, 9.0, 8.1, 7.29];
    assert_eq!(div.values.len(), expected.len());
    for (got, want) in div.values.iter().zip(expected) {
        assert!((got - want).abs() < 1e-9, "demand follows the opening balance: {:?}", div.values);
    }
    assert!((balance(&model, "a1") - 65.61).abs() < 1e-9);
}

#[test]
fn test_acc_opening_balance_is_order_independent() {
    // Two users share one account and both size their demand off the opening
    // balance. The second reads the *same* value as the first even though the
    // first has already drawn the balance down — that is the point of the
    // snapshot. Both demand 10 (of 100); account ends at 80.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-01

[acc.g1]
accounts = name, size, initial,
           shared, 100, 100,

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 0.1 * acc.shared.opening_balance
accounts = shared
ds_1 = u2

[node.u2]
type = unregulated_user
loc = 0, 20
demand = 0.1 * acc.shared.opening_balance
accounts = shared

[outputs]
node.u1.diversion
node.u2.diversion
"#;
    let mut model = run(ini);
    for node in ["u1", "u2"] {
        let idx = model.data_cache.get_series_idx(&format!("node.{}.diversion", node), false).unwrap();
        assert_eq!(model.data_cache.series(idx).values[0], 10.0,
            "{} sees the same opening balance", node);
    }
    assert_eq!(balance(&model, "shared"), 80.0, "both takes debited the live balance");
}

#[test]
fn test_acc_group_aggregate_in_expression() {
    // A RAS trigger reading the group's opening balance: top the group up
    // whenever it opens below 50 (two accounts, 20 each = 40 -> fires).
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 20,
           a2, 100, 20,

[ras.top_up]
targets = acc.g1
trigger = acc.g1.opening_balance[-1, 0] < 50
action  = set_full
{TAIL}"#);
    let model = run(&ini);
    // Day 1: no prior opening balance (offset default 0) -> 0 < 50 fires, both full
    assert_eq!(balance(&model, "a1"), 100.0);
    assert_eq!(balance(&model, "a2"), 100.0);
}

#[test]
fn test_acc_reference_validation_errors() {
    let base = |expr: &str| format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,

[node.src]
type = inflow
loc = 0, 0
inflow = {expr}
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[outputs]
node.src.dsflow
"#);

    let err = load_err(&base("acc.nope.opening_balance"));
    assert!(err.contains("Unknown account or account group 'nope'"), "unexpected: {}", err);

    let err = load_err(&base("acc.a1.oppening_balance"));
    assert!(err.contains("Unknown field 'oppening_balance'"), "unexpected: {}", err);

    // The field set is closed for groups too (size and use ARE aggregates now)
    let err = load_err(&base("acc.g1.sizes"));
    assert!(err.contains("Unknown field 'sizes'"), "unexpected: {}", err);

    // allocation_pct is in the closed set for accounts and groups alike
    let err = load_err(&base("acc.a1.allocation_pcts"));
    assert!(err.contains("Unknown field 'allocation_pcts'"), "unexpected: {}", err);
    load(&base("acc.a1.allocation_pct[-1, 0]"));
    load(&base("acc.g1.allocation_pct[-1, 0]"));
}

/// acc.<x>.size (account and group-sum) is published at the very top of the
/// step, so it is bare-readable everywhere — in a RAS action argument
/// (announce-time assessment), in node expressions, and on step 0.
#[test]
fn test_acc_size_bare_readable_everywhere() {
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,
           a2, 250,

[ras.assess]
targets = acc.g1
trigger = every_step
action  = set_fraction(acc.g1.size / 1000)

[node.src]
type = inflow
loc = 0, 0
inflow = acc.a2.size / 10
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[outputs]
node.src.dsflow
acc.g1.size
"#;
    let mut model = run(ini);
    assert_eq!(series(&mut model, "acc.g1.size"), vec![350.0, 350.0], "group size = sum of members");
    assert_eq!(series(&mut model, "node.src.dsflow"), vec![25.0, 25.0], "bare read in a node expression");
    assert_eq!(balance(&model, "a1"), 35.0, "bare read in a RAS action at the top of the step");
}

/// acc.<x>.use is water taken since the last reset_allocation: fed only by
/// node takes (policy debits are excluded by construction), reset by the
/// reset_allocation action, and aggregated over groups.
#[test]
fn test_acc_use_series() {
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-04

[acc.g1]
accounts = name, size, initial,
           a1, 100, 100,
           a2, 100, 100,

[ras.policy_debit]
targets = acc.g1
trigger = every_step
action  = debit(5)

[ras.new_period]
targets = acc.g1
trigger = sim.day == 3
action  = reset_allocation

[ras.announce]
targets = acc.g1
trigger = sim.day == 3
action  = allocate(100)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = user

[node.user]
type = unregulated_user
loc = 0, 10
demand = 10
accounts = a1
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 20

[outputs]
acc.a1.use
acc.a2.use
acc.g1.use
"#;
    let mut model = run(ini);
    // a1: takes 10/day; reset_allocation + a fresh announcement fire at the
    // top of day 3, so use re-accumulates from that day's take. The daily
    // debit(5) policy action never appears in `use`.
    assert_eq!(series(&mut model, "acc.a1.use"), vec![10.0, 20.0, 10.0, 20.0]);
    assert_eq!(series(&mut model, "acc.a2.use"), vec![0.0, 0.0, 0.0, 0.0], "no takes, no use");
    assert_eq!(series(&mut model, "acc.g1.use"), vec![10.0, 20.0, 10.0, 20.0], "group use = sum");
}

#[test]
fn test_acc_closing_balance_needs_offset_in_step() {
    // closing_balance is written at end of step, so reading it mid-step hits
    // the standard unwritten-value error — same rule as a node output that has
    // not run yet.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,

[node.src]
type = inflow
loc = 0, 0
inflow = acc.a1.closing_balance
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[outputs]
node.src.dsflow
"#;
    let mut model = load(ini);
    model.configure().expect("configures fine — the error is a runtime one");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.run()));
    match result {
        Err(_) => {} // panicked with the unwritten-value message
        Ok(Err(msg)) => assert!(msg.contains("no value yet"), "unexpected error: {}", msg),
        Ok(Ok(())) => panic!("expected mid-step closing_balance read to fail"),
    }
}

#[test]
fn test_ras_placement_in_file_is_free() {
    // A RAS may sit anywhere — above the nodes, below them, or beside the
    // nodes it pertains to. Execution is always at the top of the step, in the
    // order the sections appear. Here `first` sits before the nodes and
    // `second` after them: set(10) then debit(3) leaves 7, exactly as when the
    // two sit together (test_ras_file_order_is_execution_order).
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-03

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.first]
targets = acc.g1
trigger = every_step
action  = set(10)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[ras.second]
targets = acc.g1
trigger = every_step
action  = debit(3)

[outputs]
node.src.dsflow
"#;
    let model = run(ini);
    assert_eq!(balance(&model, "a1"), 7.0, "file order holds across node sections");

    // And the reverse declaration order gives the other answer, proving it is
    // genuinely file order rather than a fixed rule.
    let reversed = ini
        .replace("[ras.first]\ntargets = acc.g1\ntrigger = every_step\naction  = set(10)\n\n", "")
        .replace("[ras.second]\ntargets = acc.g1\ntrigger = every_step\naction  = debit(3)\n",
                 "[ras.second]\ntargets = acc.g1\ntrigger = every_step\naction  = debit(3)\n\n\
                  [ras.first]\ntargets = acc.g1\ntrigger = every_step\naction  = set(10)\n");
    let model = run(&reversed);
    assert_eq!(balance(&model, "a1"), 10.0, "debit then set leaves the set value");
}

// ==================== allocate / reset_allocation (§3.4) ====================

#[test]
fn test_allocate_sets_allocation_not_balance() {
    // allocate(pct) raises each account's *allocation* — balance plus use to
    // date — to pct% of its entitlement. With no use yet, that is a plain
    // credit: 60% of 100 = 60.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,
           a2, 50,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(60)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 60.0, "60% of 100");
    assert_eq!(balance(&model, "a2"), 30.0, "60% of 50 — pro-rata by entitlement");
}

#[test]
fn test_allocate_is_monotone_and_use_does_not_reduce_allocation() {
    // The account holds 100 ML entitlement. Announce 50% (balance 50), the
    // user takes 20 (balance 30, allocation still 50), then the announcement
    // is repeated at 50% — nothing should happen, because allocation has not
    // fallen. Announce 80% and the account gains the 30 ML increment only.
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-04

[const]
day3 = 3

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(if(sim.day >= const.day3, 80, 50))

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = if(sim.day == 2, 20, 0)
accounts = a1

[outputs]
acc.a1.closing_balance
acc.a1.allocation
"#;
    let mut model = run(ini);

    let bal = series(&mut model, "acc.a1.closing_balance");
    let alloc = series(&mut model, "acc.a1.allocation");

    // Day 1: announce 50 -> balance 50. Day 2: take 20 -> balance 30.
    // Day 3: announce 80 -> allocation 50 rises to 80, balance 30 + 30 = 60.
    // Day 4: announce 80 again -> no change.
    assert_eq!(bal, vec![50.0, 30.0, 60.0, 60.0], "balances");
    assert_eq!(alloc, vec![50.0, 50.0, 80.0, 80.0],
        "allocation never falls: use moves water from balance into the use term");
}

#[test]
fn test_allocate_from_lookup_table() {
    // The percentage normally comes from a lookup over assessed resources.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[table.alloc_curve]
values = 0, 0,
         500, 40,
         1000, 100,

[acc.g1]
accounts = name, size,
           a1, 200,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(table.alloc_curve(750))
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 140.0, "70% interpolated from the curve, of 200");
}

#[test]
fn test_reset_allocation_starts_a_new_year() {
    // Announce 100%, use some, then reset at the water-year boundary: both
    // terms of the allocation go to zero, so the next announcement credits
    // from scratch rather than being suppressed as "not an increase".
    let ini = r#"
[kalix]
start = 2020-06-29
end = 2020-07-02

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.reset]
targets = acc.g1
trigger = start_water_year(7)
action  = reset_allocation

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(if(sim.month == 7, 20, 100))

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = if(sim.day == 30, 40, 0)
accounts = a1

[outputs]
acc.a1.closing_balance
acc.a1.allocation
"#;
    let mut model = run(ini);
    let bal = series(&mut model, "acc.a1.closing_balance");
    let alloc = series(&mut model, "acc.a1.allocation");

    // Jun 29: announce 100 -> 100. Jun 30: take 40 -> balance 60, allocation 100.
    // Jul 1: reset (file order: reset runs before announce) then announce 20 -> 20.
    // Jul 2: announce 20 again -> no change.
    assert_eq!(bal, vec![100.0, 60.0, 20.0, 20.0], "balances across the rollover");
    assert_eq!(alloc, vec![100.0, 100.0, 20.0, 20.0], "allocation restarts at the reset");
}

#[test]
fn test_allocate_above_100_percent_is_allowed() {
    // Some schemes announce more than 100% of entitlement; the balance is not
    // clamped to the account size for allocation.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(150)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 150.0, "150% of entitlement");
}

#[test]
fn test_allocate_recorders() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a1, 100,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(60)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 10

[outputs]
ras.announce.pct
acc.g1.allocation
"#);
    let mut model = run(&ini);
    let pct = series(&mut model, "ras.announce.pct");
    assert_eq!(pct, vec![60.0, 60.0], "announced percentage recorded");
    let grp = series(&mut model, "acc.g1.allocation");
    assert_eq!(grp, vec![60.0, 60.0], "group allocation aggregate");
}

fn assert_close(actual: &[f64], expected: &[f64], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{}: length", what);
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 1e-9, "{}: got {:?}, expected {:?}", what, actual, expected);
    }
}

/// allocation_pct is allocation (balance + use) as a percentage of size, for
/// each account and for the group (sum of allocations over sum of sizes — a
/// size-weighted mean of the members, not the announced percentage).
///   a1 (size 100, initial 50): allocate(30) never lowers -> 50%.
///   a2 (size 300): allocate(30) -> 90; the user takes 10/day from it, which
///     moves water from balance to use and leaves the allocation at 30%.
///   group: (50 + 90) / 400 = 35%, while ras.announce.pct reads 30.
#[test]
fn test_allocation_pct_account_and_group() {
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 50,
           a2, 300, 0,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(30)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = u1

[node.u1]
type = unregulated_user
loc = 0, 10
demand = 10
accounts = a2

[outputs]
ras.announce.pct
acc.a2.use
acc.a1.allocation_pct
acc.a2.allocation_pct
acc.g1.allocation_pct
"#;
    let mut model = run(ini);
    assert_eq!(series(&mut model, "acc.a2.use"), vec![10.0, 20.0], "the user did take from a2");
    assert_eq!(series(&mut model, "ras.announce.pct"), vec![30.0, 30.0], "announced");
    assert_close(&series(&mut model, "acc.a1.allocation_pct"), &[50.0, 50.0], "a1 held above the announcement");
    assert_close(&series(&mut model, "acc.a2.allocation_pct"), &[30.0, 30.0], "a2 use does not reduce allocation");
    assert_close(&series(&mut model, "acc.g1.allocation_pct"), &[35.0, 35.0], "group is the size-weighted mean");
}

/// A zero-size account or group has no meaningful percentage: NaN, not 0.
#[test]
fn test_allocation_pct_zero_size_is_nan() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.empty]
accounts = name, size,
           z1, 0,

[ras.announce]
targets = acc.empty
trigger = every_step
action  = allocate(50)
{TAIL}acc.z1.allocation_pct
acc.empty.allocation_pct
"#);
    let mut model = run(&ini);
    assert!(series(&mut model, "acc.z1.allocation_pct").iter().all(|v| v.is_nan()), "account");
    assert!(series(&mut model, "acc.empty.allocation_pct").iter().all(|v| v.is_nan()), "group");
}

// ============================================================================
// Account pairing (pair column) + the carryover recipe
// ============================================================================

/// The carryover recipe: target the pool group and write each pool from its
/// own pair's balance — set() clamps to the pool's [0, size], so the pool
/// size is the carryover cap. The pairing is declared on the entitlement rows
/// but read from the pool side (symmetric), and the pool group is declared
/// AFTER its pairs (pairings resolve in a post-pass). The reset that empties
/// the entitlements is its own composable section, firing after the grant in
/// file order.
#[test]
fn test_carryover_recipe_grants_then_resets() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.ent]
accounts = name, size, initial, pair,
           e1, 100, 60, p1,
           e2, 200, 10, p2,

[acc.pools]
accounts = name, size, initial,
           p1, 1000, 0,
           p2, 25, 3,

[ras.co_grant]
targets = acc.pools
trigger = start_water_year(7)
action  = set(0.9 * self.pair.balance)

[ras.ent_reset]
targets = acc.ent
trigger = start_water_year(7)
action  = reset_allocation
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "p1"), 54.0, "pool = 0.9 x its pair's balance");
    assert_eq!(balance(&model, "p2"), 9.0, "each pool reads its own pair");
    assert_eq!(balance(&model, "e1"), 0.0, "reset fires after the grant, in file order");
}

/// A zero grant is a denial year: the pool is SET to zero (a write-off), not
/// left alone; and set() clamps the grant at the pool's own size.
#[test]
fn test_carryover_recipe_denial_and_cap_clamp() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.ent]
accounts = name, size, initial, pair,
           d1, 100, 80, dp1,
           c1, 100, 80, cp1,

[acc.pools]
accounts = name, size, initial,
           dp1, 25, 20,
           cp1, 25, 0,

[ras.co_denied]
targets = acc.pools
trigger = start_water_year(7)
action  = set(if(self.pair.balance == 80 && self.size == 25 && self.balance == 20, 0, 0.9 * self.pair.balance))
{TAIL}"#);
    // dp1 matches the denial condition (balance 20) -> written off to 0;
    // cp1 takes the grant branch: 0.9 x 80 = 72, clamped to size 25.
    let model = run(&ini);
    assert_eq!(balance(&model, "dp1"), 0.0, "denial writes the pool off");
    assert_eq!(balance(&model, "cp1"), 25.0, "grant clamps at the pool size");
}

#[test]
fn test_pair_validation_errors() {
    let base = |acc: &str, ras: &str| format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02
{acc}
{ras}
{TAIL}"#);

    // Pair must exist
    let err = load_err(&base("[acc.g1]\naccounts = name, size, pair,\n  a1, 100, nope,\n", ""));
    assert!(err.contains("Unknown pair account 'nope'"), "unexpected: {}", err);

    // Pair must be an account, not a group
    let err = load_err(&base("[acc.g1]\naccounts = name, size, pair,\n  a1, 100, g1,\n", ""));
    assert!(err.contains("is an account group"), "unexpected: {}", err);

    // No self-pairing
    let err = load_err(&base("[acc.g1]\naccounts = name, size, pair,\n  a1, 100, a1,\n", ""));
    assert!(err.contains("cannot be paired with itself"), "unexpected: {}", err);

    // An account can be in at most one pair...
    let err = load_err(&base(
        "[acc.g1]\naccounts = name, size, pair,\n  a1, 100, p1,\n  a2, 100, p1,\n[acc.p]\naccounts = name, size,\n  p1, 50,\n", ""));
    assert!(err.contains("at most one pair"), "unexpected: {}", err);

    // ...and the pairing is symmetric, so declaring it from both ends is a
    // double declaration, not agreement.
    let err = load_err(&base(
        "[acc.g1]\naccounts = name, size, pair,\n  a1, 100, p1,\n[acc.p]\naccounts = name, size, pair,\n  p1, 50, a1,\n", ""));
    assert!(err.contains("at most one pair"), "unexpected: {}", err);

    // carryover was briefly an action (2026-08); the diagnostic teaches the recipe
    let err = load_err(&base(
        "[acc.g1]\naccounts = name, size,\n  a1, 100,\n",
        "[ras.co]\ntargets = acc.g1\ntrigger = every_step\naction = carryover(0.9)\n"));
    assert!(err.contains("set(x * self.pair.balance)"), "unexpected: {}", err);
}

// ============================================================================
// Per-target self context in action arguments
// ============================================================================

/// With self.* in the argument, the action evaluates per target: each account
/// gets a value computed from its own live state. set(min(self.balance, 20))
/// caps every balance at 20 without a section per account.
#[test]
fn test_self_argument_evaluates_per_target() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 60,
           a2, 100, 10,

[ras.cap]
targets = acc.g1
trigger = every_step
action  = set(min(self.balance, 20))
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 20.0, "a1 capped from its own balance");
    assert_eq!(balance(&model, "a2"), 10.0, "a2 already under the cap");
}

/// The constant part of a self.* argument is a run constant beside the self slots,
/// and a [const] section after the action still reaches the first run.
#[test]
fn test_self_argument_with_a_run_constant_part() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 60,
           a2, 100, 10,

[ras.cap]
targets = acc.g1
trigger = every_step
action  = set(min(self.balance, const.cap * 2 - 5))

[const]
cap = 10
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(model.data_cache.run_constant_count(), 1);
    assert_eq!(balance(&model, "a1"), 15.0, "a1 capped at 2 * 10 - 5");
    assert_eq!(balance(&model, "a2"), 10.0, "a2 already under the cap");
}

/// The derivable-sugar identity behind the design: set(self.size) is
/// set_full, and credit(clamp(x, 0, self.size - self.balance)) is a credit
/// with per-account headroom. One-day run: every_step compounds.
#[test]
fn test_self_sugar_identities() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-01

[acc.filled]
accounts = name, size, initial,
           f1, 42, 7,

[acc.headroom]
accounts = name, size, initial,
           h1, 100, 80,
           h2, 100, 10,

[ras.fill]
targets = acc.filled
trigger = every_step
action  = set(self.size)

[ras.topup]
targets = acc.headroom
trigger = every_step
action  = credit(clamp(50, 0, self.size - self.balance))
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "f1"), 42.0, "set(self.size) == set_full");
    assert_eq!(balance(&model, "h1"), 100.0, "credit clamped to h1's 20 of headroom");
    assert_eq!(balance(&model, "h2"), 60.0, "h2 takes the full 50");
}

/// self.allocation is balance + use since reset: a user's take moves water
/// between the two terms without changing the sum. Firing set(self.allocation)
/// on day 2 restores the original 50 (40 held + 10 used), where
/// set(self.balance) would have been a 40 no-op.
#[test]
fn test_self_allocation_reads_balance_plus_use() {
    let ini = r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 50,

[ras.restore]
targets = acc.g1
trigger = sim.day == 2
action  = set(self.allocation)

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = user

[node.user]
type = unregulated_user
loc = 0, 10
demand = 10
accounts = a1
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 20

[outputs]
node.user.diversion
"#;
    let model = run(ini);
    // Day 1: no firing; take 10 -> balance 40, use 10. Day 2: RAS sets
    // balance to allocation = 40 + 10 = 50; take 10 -> 40.
    assert_eq!(balance(&model, "a1"), 40.0, "allocation = balance + use since reset");
}

/// self.pair.* reads the target's paired account from the DECLARING side —
/// here each entitlement is credited back its own pool's balance (a
/// reclaim rule). The pool-side read is covered by the carryover recipe test.
#[test]
fn test_self_pair_fields() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-01

[acc.ent]
accounts = name, size, initial, pair,
           e1, 100, 0, p1,
           e2, 100, 0, p2,

[acc.pools]
accounts = name, size, initial,
           p1, 50, 30,
           p2, 50, 5,

[ras.reclaim]
targets = acc.ent
trigger = every_step
action  = credit(self.pair.balance)
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "e1"), 30.0, "e1 credited its own pool's balance");
    assert_eq!(balance(&model, "e2"), 5.0, "e2 credited its own pool's balance");
}

/// A program-block argument may use self too.
#[test]
fn test_self_in_program_block_argument() {
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-01

[acc.g1]
accounts = name, size, initial,
           a1, 100, 60,

[ras.halve]
targets = acc.g1
trigger = every_step
action  = set({{ b = self.balance; b * 0.5 }})
{TAIL}"#);
    let model = run(&ini);
    assert_eq!(balance(&model, "a1"), 30.0, "block argument reads self");
}

#[test]
fn test_self_validation_errors() {
    let base = |extra: &str| format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size, initial,
           a1, 100, 60,
{extra}
{TAIL}"#);

    // self outside a RAS action argument: node property...
    let err = load_err(&format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[node.src]
type = inflow
loc = 0, 0
inflow = 50
ds_1 = user

[node.user]
type = unregulated_user
loc = 0, 10
demand = self.balance
ds_1 = sink

[node.sink]
type = blackhole
loc = 0, 20
"#));
    assert!(err.contains("only available inside [ras.*] action arguments"), "unexpected: {}", err);

    // ...and a RAS trigger (self is an action-argument context, not a RAS-wide one)
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = self.balance > 0\naction = set_full\n"));
    assert!(err.contains("only available inside [ras.*] action arguments"), "unexpected: {}", err);

    // Unknown field
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = set(self.bogus)\n"));
    assert!(err.contains("Unknown self field"), "unexpected: {}", err);

    // No history to offset into
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = set(self.balance[-1, 0])\n"));
    assert!(err.contains("Offset syntax not supported for self references"), "unexpected: {}", err);

    // allocate stays a group-wide announcement
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = allocate(100 * self.balance / self.size)\n"));
    assert!(err.contains("does not take self"), "unexpected: {}", err);

    // self.pair.* obliges every target to be paired
    let err = load_err(&base("[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = credit(self.pair.balance)\n"));
    assert!(err.contains("is not paired"), "unexpected: {}", err);

    // self cannot hide inside an [fn] body — the action text is the boundary
    let err = load_err(&base("[fn]\nhalf() = self.balance * 0.5\n\n[ras.r1]\ntargets = acc.g1\ntrigger = every_step\naction = set(fn.half())\n"));
    assert!(err.contains("not inside [fn] definitions"), "unexpected: {}", err);
}

/// The pair column survives the canonical render — emitted only on the side
/// that declared it, so the saved file re-loads without double-declaring —
/// and the pairing still drives the action after the round-trip.
#[test]
fn test_pair_round_trip() {
    let ini = format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[acc.ent]
accounts = name, size, initial, pair,
           e1, 100, 60, p1,

[acc.pools]
accounts = name, size, initial,
           p1, 25, 0,

[ras.co]
targets = acc.pools
trigger = start_water_year(7)
action  = set(0.9 * self.pair.balance)
{TAIL}"#);
    let model = load(&ini);
    let rendered = IniModelIO::model_to_string(&model);
    assert!(rendered.contains("pair"), "pair column re-emitted:\n{}", rendered);
    assert_eq!(rendered.matches(", pair,").count(), 1,
        "pair column only on the declaring side:\n{}", rendered);
    let mut model2 = IniModelIO::read_model_string(&rendered)
        .unwrap_or_else(|e| panic!("canonical render should re-load, got: {}\n---\n{}", e, rendered));
    model2.configure().expect("model should configure");
    model2.run().expect("simulation should run");
    assert_eq!(balance(&model2, "p1"), 25.0, "pairing survives the round-trip (0.9 x 60 clamped to 25)");
}

// --- distribute(x, by_size | by_balance) — ADR-0019 --------------------------

/// Two steps, a start_month trigger: the action fires once, on the first.
const DISTRIBUTE_HEAD: &str = r#"
[kalix]
start = 2020-01-01
end = 2020-01-02
"#;

fn distribute_model(accounts: &str, action: &str) -> crate::model::Model {
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size, initial,
{accounts}

[ras.share]
targets = acc.g1
trigger = start_month
action  = {action}
{TAIL}
ras.share.amount
ras.share.undistributed
"#);
    run(&ini)
}

#[test]
fn test_distribute_by_size_fills_and_redistributes() {
    // The worked example of ADR-0019: sizes 100/100/100, balances 90/50/0,
    // credit 100 by size. Pass one offers a third each; a takes its 10 and
    // fills. Pass two shares the 23.3 left between b and c by the same
    // weights: 95 and 45.
    let mut model = distribute_model(
        "           a, 100, 90,\n           b, 100, 50,\n           c, 100, 0,",
        "distribute(100, by_size)");
    assert_eq!(balance(&model, "a"), 100.0, "a fills at its size");
    assert!((balance(&model, "b") - 95.0).abs() < 1e-9, "b: 33.3 + 11.67, got {}", balance(&model, "b"));
    assert!((balance(&model, "c") - 45.0).abs() < 1e-9, "c: 33.3 + 11.67, got {}", balance(&model, "c"));
    let total = balance(&model, "a") + balance(&model, "b") + balance(&model, "c");
    assert!((total - 240.0).abs() < 1e-9, "the whole 100 landed");
    assert_eq!(series(&mut model, "ras.share.amount"), vec![100.0, 0.0], "amount reads at the firing, 0 otherwise");
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_distribute_by_balance_debit_is_proportional() {
    // A loss shared by balance: 90:50:0 of 28 is 18, 10 and nothing.
    let model = distribute_model(
        "           a, 100, 90,\n           b, 100, 50,\n           c, 100, 0,",
        "distribute(-28, by_balance)");
    assert!((balance(&model, "a") - 72.0).abs() < 1e-9);
    assert!((balance(&model, "b") - 40.0).abs() < 1e-9);
    assert_eq!(balance(&model, "c"), 0.0);
}

#[test]
fn test_distribute_by_balance_debit_beyond_pool_empties_all() {
    // The loss exceeds the pool: every balance hits zero together and the
    // 60 that found no room is recorded, not dropped.
    let mut model = distribute_model(
        "           a, 100, 90,\n           b, 100, 50,\n           c, 100, 0,",
        "distribute(-200, by_balance)");
    assert_eq!(balance(&model, "a"), 0.0);
    assert_eq!(balance(&model, "b"), 0.0);
    assert_eq!(balance(&model, "c"), 0.0);
    assert_eq!(series(&mut model, "ras.share.amount"), vec![-200.0, 0.0]);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![-60.0, 0.0], "carries the sign of the amount");
}

#[test]
fn test_distribute_by_size_debit_redistributes_past_an_empty_account() {
    // Sizes 100/100, balances 10/90, debit 40 by size: 20 each would take a
    // below zero, so a gives its 10 and b carries the other 30.
    let model = distribute_model(
        "           a, 100, 10,\n           b, 100, 90,",
        "distribute(-40, by_size)");
    assert_eq!(balance(&model, "a"), 0.0);
    assert!((balance(&model, "b") - 60.0).abs() < 1e-9, "got {}", balance(&model, "b"));
}

#[test]
fn test_distribute_credit_with_no_room_is_undistributed() {
    let mut model = distribute_model(
        "           a, 100, 100,\n           b, 50, 50,",
        "distribute(30, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert_eq!(balance(&model, "b"), 50.0);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![30.0, 0.0]);
}

#[test]
fn test_distribute_by_balance_credit_with_empty_pool_moves_nothing() {
    // By balance, an empty account has no weight; with every balance zero
    // nothing can be shared, and the whole amount is undistributed.
    let mut model = distribute_model(
        "           a, 100, 0,\n           b, 100, 0,",
        "distribute(30, by_balance)");
    assert_eq!(balance(&model, "a"), 0.0);
    assert_eq!(balance(&model, "b"), 0.0);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![30.0, 0.0]);
}

#[test]
fn test_distribute_by_balance_credit_is_capped_and_redistributed() {
    // Sizes 100/100, balances 80/20, credit 50 by balance: 40 would take a
    // over its size, so a takes 20 and b takes the other 30.
    let model = distribute_model(
        "           a, 100, 80,\n           b, 100, 20,",
        "distribute(50, by_balance)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert!((balance(&model, "b") - 50.0).abs() < 1e-9, "got {}", balance(&model, "b"));
}

#[test]
fn test_distribute_zero_amount_is_a_no_op() {
    let mut model = distribute_model(
        "           a, 100, 40,\n           b, 100, 20,",
        "distribute(0, by_size)");
    assert_eq!(balance(&model, "a"), 40.0);
    assert_eq!(balance(&model, "b"), 20.0);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_distribute_account_above_size_has_no_room_and_is_not_clamped() {
    // a is announced to 150% (balance 150 on a size of 100) before the
    // shares run, in file order. A credit by size finds no room in a and all
    // of it goes to b. A debit by balance then takes 150:50 of 40 — 30 from
    // a, leaving it at 120, not cut back to its size.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g_a]
accounts = name, size,
           a, 100,

[acc.g_b]
accounts = name, size,
           b, 100,

[ras.announce_a]
targets = acc.g_a
trigger = start_month
action  = allocate(150)

[ras.credit]
targets = acc.g_a, acc.g_b
trigger = start_month
action  = distribute(50, by_size)

[ras.loss]
targets = acc.g_a, acc.g_b
trigger = start_month
action  = distribute(-40, by_balance)
{TAIL}"#);
    let model = run(&ini);
    assert!((balance(&model, "a") - 120.0).abs() < 1e-9, "a: 150, no room, then -30; got {}", balance(&model, "a"));
    assert!((balance(&model, "b") - 40.0).abs() < 1e-9, "b: 0 + 50 - 10; got {}", balance(&model, "b"));
}

#[test]
fn test_distribute_pools_across_target_groups() {
    // Two groups named as targets form one pool: 60 by size over sizes
    // 100 (mp) and 50 (hp) is 40 and 20.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.mp]
accounts = name, size,
           m1, 100,

[acc.hp]
accounts = name, size,
           h1, 50,

[ras.share]
targets = acc.mp, acc.hp
trigger = start_month
action  = distribute(60, by_size)
{TAIL}"#);
    let model = run(&ini);
    assert!((balance(&model, "m1") - 40.0).abs() < 1e-9);
    assert!((balance(&model, "h1") - 20.0).abs() < 1e-9);
}

#[test]
fn test_distribute_debit_is_policy_not_use() {
    // A distributed loss moves the balance but, like debit(x), is not water
    // taken: debits and use stay at zero and the allocation falls with it.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size, initial,
           a, 100, 80,

[ras.loss]
targets = acc.g1
trigger = start_month
action  = distribute(-20, by_balance)
{TAIL}
acc.a.debits
acc.a.use
acc.a.allocation
"#);
    let mut model = run(&ini);
    assert_eq!(series(&mut model, "acc.a.debits"), vec![0.0, 0.0]);
    assert_eq!(series(&mut model, "acc.a.use"), vec![0.0, 0.0]);
    assert_eq!(series(&mut model, "acc.a.allocation"), vec![60.0, 60.0]);
}

#[test]
fn test_distribute_amount_is_an_expression_with_commas_inside() {
    // The weight keyword is split off at the last top-level comma, so the
    // amount may itself contain commas: min(30, 100) by size over 100/100.
    let model = distribute_model(
        "           a, 100, 0,\n           b, 100, 0,",
        "distribute(min(30, 100), by_size)");
    assert_eq!(balance(&model, "a"), 15.0);
    assert_eq!(balance(&model, "b"), 15.0);
}

#[test]
fn test_distribute_parse_errors() {
    let model_with = |action: &str| format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.share]
targets = acc.g1
trigger = start_month
action  = {action}
{TAIL}"#);
    let e = load_err(&model_with("distribute(50)"));
    assert!(e.contains("needs an amount and a weight"), "{e}");
    let e = load_err(&model_with("distribute(50, by_share)"));
    assert!(e.contains("Unknown distribute weight 'by_share'"), "{e}");
    let e = load_err(&model_with("distribute(self.size, by_size)"));
    assert!(e.contains("distribute() does not take self.* references"), "{e}");
    let e = load_err(&model_with("distribute(50, by_size"));
    assert!(e.contains("Invalid RAS action") && e.contains("distribute(x, by_size|by_balance)"), "{e}");

    // The series set is closed: a typo is a load error, not a silent NaN.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.share]
targets = acc.g1
trigger = start_month
action  = distribute(50, by_size)

[node.g]
type = gauge
loc = 0, 5
reference_flow = ras.share.undistribted
{TAIL}"#);
    let e = load_err(&ini);
    assert!(e.contains("Unknown field 'undistribted'") && e.contains("amount, undistributed"), "{e}");
}

#[test]
fn test_distribute_round_trip() {
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.share]
targets = acc.g1
trigger = every_step
action  = distribute(-node.src.dsflow[-1, 0] * 0.05, by_balance)
{TAIL}"#);
    let model = load(&ini);
    let saved = IniModelIO::model_to_string(&model);
    assert!(saved.contains("distribute(-node.src.dsflow[-1, 0] * 0.05, by_balance)"), "{saved}");
    let reloaded = load(&saved);
    assert_eq!(reloaded.ras_systems.len(), 1);
}

#[test]
fn test_distribute_is_independent_of_target_order() {
    // The worked example with the rows reversed lands the same balances.
    let model = distribute_model(
        "           c, 100, 0,\n           b, 100, 50,\n           a, 100, 90,",
        "distribute(100, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert!((balance(&model, "b") - 95.0).abs() < 1e-9);
    assert!((balance(&model, "c") - 45.0).abs() < 1e-9);
}

#[test]
fn test_distribute_cascades_over_several_passes() {
    // Sizes 100 x 4, balances 99/90/50/0, credit 150 by size. Pass one
    // offers 37.5 each: a fills (1), b fills (10), c and d take 37.5. Pass
    // two shares the 64 left as 32 each: c fills with its 12.5, d takes 32.
    // Pass three gives d the 19.5 left: 37.5 + 32 + 19.5 = 89.
    let mut model = distribute_model(
        "           a, 100, 99,\n           b, 100, 90,\n           c, 100, 50,\n           d, 100, 0,",
        "distribute(150, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert_eq!(balance(&model, "b"), 100.0);
    assert_eq!(balance(&model, "c"), 100.0);
    assert!((balance(&model, "d") - 89.0).abs() < 1e-9, "got {}", balance(&model, "d"));
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_distribute_exact_fill_leaves_nothing_undistributed() {
    let mut model = distribute_model(
        "           a, 100, 0,\n           b, 100, 0,",
        "distribute(200, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert_eq!(balance(&model, "b"), 100.0);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_distribute_zero_size_account_takes_no_share() {
    // A zero-size account has no weight by size and no room: the others
    // absorb the whole amount.
    let model = distribute_model(
        "           a, 0, 0,\n           b, 100, 0,\n           c, 50, 0,",
        "distribute(30, by_size)");
    assert_eq!(balance(&model, "a"), 0.0);
    assert!((balance(&model, "b") - 20.0).abs() < 1e-9);
    assert!((balance(&model, "c") - 10.0).abs() < 1e-9);
}

#[test]
fn test_distribute_by_size_debit_on_account_above_size() {
    // a announced to 150% then a by-size debit of 40 over sizes 100/100:
    // 20 each, a to 130 (not cut to its size), b to its floor of 0 with
    // the 20 it could not give passed to a: a ends at 110.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g_a]
accounts = name, size,
           a, 100,

[acc.g_b]
accounts = name, size,
           b, 100,

[ras.announce_a]
targets = acc.g_a
trigger = start_month
action  = allocate(150)

[ras.loss]
targets = acc.g_a, acc.g_b
trigger = start_month
action  = distribute(-40, by_size)
{TAIL}"#);
    let model = run(&ini);
    assert!((balance(&model, "a") - 110.0).abs() < 1e-9, "got {}", balance(&model, "a"));
    assert_eq!(balance(&model, "b"), 0.0);
}

#[test]
fn test_distribute_nan_and_inf_amounts_are_visible() {
    // NaN: nothing moves and both series read NaN. Inf: every account fills
    // and the undistributed part is inf. Neither is silently dropped.
    let mut model = distribute_model(
        "           a, 100, 40,\n           b, 100, 20,",
        "distribute(0 / 0, by_size)");
    assert_eq!(balance(&model, "a"), 40.0);
    assert_eq!(balance(&model, "b"), 20.0);
    assert!(series(&mut model, "ras.share.amount")[0].is_nan());
    assert!(series(&mut model, "ras.share.undistributed")[0].is_nan());

    let mut model = distribute_model(
        "           a, 100, 40,\n           b, 100, 20,",
        "distribute(1 / 0, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert_eq!(balance(&model, "b"), 100.0);
    assert_eq!(series(&mut model, "ras.share.undistributed")[0], f64::INFINITY);
}

#[test]
fn test_distribute_amount_may_be_a_program_block() {
    // Braces nest like parentheses for the split at the last top-level comma.
    let model = distribute_model(
        "           a, 100, 0,\n           b, 100, 0,",
        "distribute({ v = 10; v * 3 }, by_size)");
    assert_eq!(balance(&model, "a"), 15.0);
    assert_eq!(balance(&model, "b"), 15.0);
}

#[test]
fn test_distribute_amount_reads_zero_between_firings() {
    // An expression trigger that holds on alternate steps: amount is the
    // value on firing steps and 0 on the others.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-04

[acc.g1]
accounts = name, size,
           a, 1000,

[ras.share]
targets = acc.g1
trigger = sim.day % 2
action  = distribute(10, by_size)
{TAIL}
ras.share.amount
"#);
    let mut model = run(&ini);
    assert_eq!(series(&mut model, "ras.share.amount"), vec![10.0, 0.0, 10.0, 0.0]);
    assert_eq!(balance(&model, "a"), 20.0);
}

#[test]
fn test_distribute_standing_allocate_tops_a_loss_back_up() {
    // The caveat in the docs: a distributed loss lowers the allocation, so a
    // standing allocate that fires again restores it. Loss on day 1 only;
    // the announcement every step.
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-02

[acc.g1]
accounts = name, size,
           a, 100,

[ras.announce]
targets = acc.g1
trigger = every_step
action  = allocate(100)

[ras.loss]
targets = acc.g1
trigger = start_month
action  = distribute(-20, by_balance)
{TAIL}
acc.a.closing_balance
"#);
    let mut model = run(&ini);
    assert_eq!(series(&mut model, "acc.a.closing_balance"), vec![80.0, 100.0]);
}

#[test]
fn test_distribute_empty_amount_is_an_error() {
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.share]
targets = acc.g1
trigger = start_month
action  = distribute(, by_size)
{TAIL}"#);
    let e = load_err(&ini);
    assert!(e.contains("needs an amount before the weight"), "{e}");
}

#[test]
fn test_distribute_equal_share_and_room_fills_exactly() {
    // want == room on both: sizes 100/100, balances 50/50, credit 100. Both
    // fill in one pass and nothing is left over.
    let mut model = distribute_model(
        "           a, 100, 50,\n           b, 100, 50,",
        "distribute(100, by_size)");
    assert_eq!(balance(&model, "a"), 100.0);
    assert_eq!(balance(&model, "b"), 100.0);
    assert_eq!(series(&mut model, "ras.share.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_distribute_weight_keyword_needs_no_space() {
    let model = distribute_model(
        "           a, 100, 0,\n           b, 100, 0,",
        "distribute(30,by_size)");
    assert_eq!(balance(&model, "a"), 15.0);
}

#[test]
fn test_distribute_series_on_another_action_read_zero() {
    // amount and undistributed exist for every RAS, as pct does; on an
    // action that never sets them they read 0, not NaN.
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.fill]
targets = acc.g1
trigger = start_month
action  = set_full
{TAIL}
ras.fill.amount
ras.fill.undistributed
"#);
    let mut model = run(&ini);
    assert_eq!(series(&mut model, "ras.fill.amount"), vec![0.0, 0.0]);
    assert_eq!(series(&mut model, "ras.fill.undistributed"), vec![0.0, 0.0]);
}

#[test]
fn test_ras_target_group_named_twice_is_an_error() {
    let ini = format!(r#"{DISTRIBUTE_HEAD}
[acc.g1]
accounts = name, size,
           a, 100,

[ras.share]
targets = acc.g1, acc.g1
trigger = start_month
action  = distribute(30, by_size)
{TAIL}"#);
    let e = load_err(&ini);
    assert!(e.contains("RAS target 'acc.g1' is named more than once"), "{e}");
}

#[test]
fn test_ras_keywords_actions_and_weights_ignore_case() {
    let ras = |trigger: &str, action: &str| format!(r#"
[kalix]
start = 2020-06-28
end = 2020-07-03

[const]
wy = 7

[acc.g1]
accounts = name, size, initial,
           a1, 42, 2,

[ras.r]
targets = acc.g1
trigger = {trigger}
action  = {action}
{TAIL}"#);
    // Over this window each trigger fires on its own days, and with two accounts of
    // different size and balance each action leaves its own balances, so a keyword
    // read as another variant changes what is compared
    let window = |trigger: &str, action: &str| ras(trigger, action)
        .replace("start = 2020-06-28\nend = 2020-07-03", "start = 2019-12-31\nend = 2020-02-01")
        .replace("\nwy = 7", "\nwy = 2")
        .replace("a1, 42, 2,", "a1, 42, 2,\n           a2, 10, 8,")
        + "ras.r.fired\n";
    let outcome = |trigger: &str, action: &str| {
        let mut model = run(&window(trigger, action));
        let fired = series(&mut model, "ras.r.fired");
        (fired, balance(&model, "a1"), balance(&model, "a2"))
    };
    let triggers = ["Every_Step", "START_MONTH", "Start_Year", "Start_Water_Year(2)", "start_water_year(CONST.WY)"];
    let actions = ["Reset_Allocation", "SET_FULL", "Credit(6)", "Distribute(6, BY_SIZE)", "Distribute(6, By_Balance)"];
    for trigger in triggers {
        for action in actions {
            assert_eq!(outcome(trigger, action), outcome(&trigger.to_lowercase(), &action.to_lowercase()), "{trigger} / {action}");
        }
    }
    // The constant is the same month as the literal, and both fire in the window
    assert_eq!(outcome("start_water_year(const.wy)", "credit(6)"), outcome("start_water_year(2)", "credit(6)"));
    for (i, a) in triggers[..4].iter().enumerate() {
        for b in &triggers[i + 1..4] {
            assert_ne!(outcome(&a.to_lowercase(), "credit(6)").0, outcome(&b.to_lowercase(), "credit(6)").0, "{a} / {b}");
        }
    }
    for (i, a) in actions.iter().enumerate() {
        for b in &actions[i + 1..] {
            assert_ne!(outcome("start_year", &a.to_lowercase()), outcome("start_year", &b.to_lowercase()), "{a} / {b}");
        }
    }
    let err = load_err(&ras("every_step", "credit(1)").replace("targets = acc.g1", "targets = ,"));
    assert!(err.contains("Empty item 1"), "{}", err);
    let err = load_err(&ras("every_step", "Allocates(1)"));
    assert!(err.contains("Unknown RAS action 'Allocates'"), "{}", err);
    let err = load_err(&ras("every_step", "distribute(1, By_Volume)"));
    assert!(err.contains("Unknown distribute weight 'By_Volume'"), "{}", err);
}
