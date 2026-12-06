// Tests for the unregulated user's supply outlets (ds_2 to ds_4). A node on one
// of them - a field, here - places its orders with the user, which is the
// supply at the top of that node's regulated zone. The user adds the orders to
// its demand as they arrive, takes what the river and its own limits allow,
// and sends the outlet's share down the outlet the same step. It orders
// nothing upstream: it is an unregulated user. The user's own take goes down
// ds_2 as well, with whatever that outlet ordered.

use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;

/// river -> user -> gauge, with a field on the user's ds_2 through a channel of
/// `channel_lag` steps, draining to the gauge. `{RIVER}` is the nodes above the
/// user (the last of them named `river`), `{USER}` the user's properties.
fn rig(head: &str, river: &str, channel_lag: usize, user: &str, field_order: &str) -> String {
    format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-10
{head}

[crop.bare]
root_depth = 1000
kcb = 0

[crop.thirsty]
root_depth = 1000
kcb = 0

{river}

[node.pump]
type = unregulated_user
loc = 0, 30
{user}
ds_1 = outlet
ds_2 = channel

[node.channel]
type = routing
loc = 10, 40
lag = {channel_lag}
ds_1 = paddock

[node.paddock]
type = field
area = 1
available_water = 1000
tew = 20
rew = 8
initial_depletion = 1000
fallow = bare
crop_1 = thirsty
crop_1_plant = 1
crop_1_viable_area = this.area
loc = 10, 50
crop_1_order = {field_order}
ds_1 = outlet

[node.outlet]
type = gauge
loc = 0, 60

[outputs]
node.pump.usflow
node.pump.demand
node.pump.demand_carryover
node.pump.ds_2_order
node.pump.ds_2
node.pump.ds_1
node.pump.dsflow
node.pump.diversion
node.paddock.usflow
node.paddock.crop_1_order_due
node.paddock.supply
"#)
}

/// The same rig with the field on ds_3. The user's own take goes down ds_2, so a field on
/// ds_2 cannot show which of the two was served first; on ds_3 it can.
fn on_ds_3(ini: &str) -> String {
    ini.replace("ds_2 = channel", "ds_3 = channel").replace("node.pump.ds_2", "node.pump.ds_3")
}

/// An unregulated river carrying `inflow`
fn unregulated_river(inflow: &str) -> String {
    format!("[node.river]\ntype = inflow\nloc = 0, 0\ninflow = {inflow}\nds_1 = pump")
}

fn run(ini: &str) -> Model {
    let mut model = IniModelIO::read_model_string(ini).expect("model should load");
    model.configure().expect("model should configure");
    model.run().expect("simulation should run");
    model
}

/// True where nothing was recorded under this name
fn no_result(model: &mut Model, name: &str) -> bool {
    match model.data_cache.get_series_idx(name, false) {
        Some(idx) => model.data_cache.series(idx).values.is_empty(),
        None => true,
    }
}

fn mass_balance(model: &Model) -> std::collections::HashMap<String, f64> {
    model.get_mass_balance_data().into_iter().map(|(name, _, v)| (name, v)).collect()
}

fn series(model: &mut Model, name: &str) -> Vec<f64> {
    let idx = model.data_cache.get_series_idx(name, false)
        .unwrap_or_else(|| panic!("missing series {}", name));
    model.data_cache.series(idx).values.clone()
}

#[test]
fn test_outlet_order_joins_the_demand_and_is_delivered_the_same_step() {
    // No storage anywhere: the user is the supply for the field.
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3", "5"));
    let t = 0;
    assert_eq!(series(&mut model, "node.pump.ds_2_order")[t], 5.0, "the field's order arrives on ds_2");
    assert_eq!(series(&mut model, "node.pump.demand")[t], 3.0, "`demand` stays the user's own demand");
    assert_eq!(series(&mut model, "node.pump.diversion")[t], 8.0, "the metered take is the whole diversion");
    assert_eq!(series(&mut model, "node.pump.ds_2")[t], 8.0, "the field's 5 and the user's own 3");
    assert_eq!(series(&mut model, "node.pump.ds_1")[t], 92.0);
    assert_eq!(series(&mut model, "node.pump.dsflow")[t], 100.0, "dsflow is the total down all outlets");
    assert_eq!(series(&mut model, "node.paddock.supply")[t], 8.0, "the field receives all of it");
}

#[test]
fn test_the_users_own_take_goes_down_ds_2_and_stays_in_the_model() {
    let model = run(&rig("", &unregulated_river("100"), 0, "demand = 3", "5"));
    let mbal = mass_balance(&model);
    assert_eq!(mbal["pump"], 0.0, "everything the user takes is on the ds_2 link");
    assert_eq!(mbal["paddock"], -8.0);
}

#[test]
fn test_the_users_own_take_leaves_the_model_at_the_user_where_ds_2_has_no_link() {
    // The field is on ds_3 and nothing is on ds_2
    let mut model = run(&on_ds_3(&rig("", &unregulated_river("100"), 0, "demand = 3", "5")));
    assert_eq!(series(&mut model, "node.pump.ds_3")[0], 5.0, "ds_3 carries what it ordered and no more");
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 8.0);
    assert_eq!(series(&mut model, "node.pump.dsflow")[0], 97.0, "dsflow is the water at the outlets, and the own take is at none");
    let mbal = mass_balance(&model);
    assert_eq!(mbal["pump"], -3.0);
    assert_eq!(mbal["paddock"], -5.0);
}

#[test]
fn test_dsflow_leaves_out_the_take_of_a_user_with_no_supply_outlets() {
    let ini = format!("[kalix]\nstart = 2020-01-01\nend = 2020-01-10\n\n{}\n\n\
        [node.pump]\ntype = unregulated_user\nloc = 0, 30\ndemand = 3\nds_1 = outlet\n\n\
        [node.outlet]\ntype = gauge\nloc = 0, 60\n\n[outputs]\nnode.pump.ds_1\nnode.pump.ds_2\nnode.pump.dsflow\n", unregulated_river("100"));
    let mut model = run(&ini);
    assert!(no_result(&mut model, "node.pump.ds_2"), "an outlet with no link has no result (ADR-0026 §2)");
    assert_eq!(series(&mut model, "node.pump.ds_1")[0], 97.0);
    assert_eq!(series(&mut model, "node.pump.dsflow")[0], 97.0, "the take leaves the model at the user, down no outlet");
    assert_eq!(mass_balance(&model)["pump"], -3.0, "and the take leaves the model at the user");
}

#[test]
fn test_ds_2_carries_the_take_to_a_node_that_orders_nothing() {
    // river -> user -> gauge, with a second gauge on ds_2 to catch what the user takes
    let ini = format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-10

{river}

[node.pump]
type = unregulated_user
loc = 0, 30
demand = 3
ds_1 = outlet
ds_2 = farm

[node.farm]
type = gauge
loc = 10, 40

[node.outlet]
type = gauge
loc = 0, 60

[outputs]
node.pump.ds_2
node.pump.diversion
node.farm.usflow
"#, river = unregulated_river("100"));
    let mut model = run(&ini);
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 3.0);
    assert_eq!(series(&mut model, "node.pump.ds_2")[0], 3.0);
    assert_eq!(series(&mut model, "node.farm.usflow")[0], 3.0);
    let mbal = mass_balance(&model);
    assert_eq!(mbal["pump"], 0.0);
    assert_eq!(mbal["farm"], -3.0, "the take leaves the model where the modeller sent it");
}

#[test]
fn test_supply_outlets_are_served_before_the_users_own_demand() {
    // The river carries 6 and 8 is wanted: the outlet's 5 is met and the user keeps 1
    let mut model = run(&on_ds_3(&rig("", &unregulated_river("6"), 0, "demand = 3", "5")));
    assert_eq!(series(&mut model, "node.pump.ds_3")[0], 5.0);
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 6.0, "so the user keeps 1");
    assert_eq!(series(&mut model, "node.pump.ds_1")[0], 0.0);
}

#[test]
fn test_limits_on_the_take_apply_to_the_whole_diversion() {
    // pump: 8 wanted, 6 can be lifted
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3\npump = 6", "5"));
    assert_eq!(series(&mut model, "node.pump.ds_2")[0], 6.0);
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 6.0);
    // flow_threshold: 100 in the river, 96 to be left in it
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3\nflow_threshold = 96", "5"));
    assert_eq!(series(&mut model, "node.pump.ds_2")[0], 4.0);
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 4.0);
    // annual_cap: 20 for the year, 8 a day
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3\nannual_cap = 20, 7", "5"));
    assert_eq!(series(&mut model, "node.pump.diversion")[..4], [8.0, 8.0, 4.0, 0.0], "the outlet's share counts against the cap");
    assert_eq!(series(&mut model, "node.pump.ds_2")[..4], [8.0, 8.0, 4.0, 0.0]);
}

#[test]
fn test_the_whole_take_is_debited_to_the_users_accounts() {
    let head = "[acc.licences]\naccounts = name, size, initial,\n           licence, 1000, 12,";
    let mut model = run(&rig(head, &unregulated_river("100"), 0, "demand = 3\naccounts = licence", "5")
        .replace("[outputs]", "[outputs]\nacc.licence.closing_balance"));
    assert_eq!(series(&mut model, "node.pump.diversion")[..3], [8.0, 4.0, 0.0]);
    assert_eq!(series(&mut model, "node.pump.ds_2")[..3], [8.0, 4.0, 0.0]);
    assert_eq!(series(&mut model, "acc.licence.closing_balance")[..3], [4.0, 0.0, 0.0]);
}

#[test]
fn test_the_take_is_capped_and_charged_at_the_debit_factor() {
    // 24 in the account at factor 2 is 12 of water: the same takes as above, each charged twice
    let head = "[acc.licences]\naccounts = name, size, initial, debit_factor,\n           licence, 1000, 24, 2,";
    let mut model = run(&rig(head, &unregulated_river("100"), 0, "demand = 3\naccounts = licence", "5")
        .replace("[outputs]", "[outputs]\nacc.licence.closing_balance"));
    assert_eq!(series(&mut model, "node.pump.diversion")[..3], [8.0, 4.0, 0.0]);
    assert_eq!(series(&mut model, "node.pump.ds_2")[..3], [8.0, 4.0, 0.0]);
    assert_eq!(series(&mut model, "acc.licence.closing_balance")[..3], [8.0, 0.0, 0.0]);
}

#[test]
fn test_the_whole_take_is_debited_through_a_combination() {
    // The outlet's 5 and the user's 3, from each side of the &
    let head = "[acc.licences]\naccounts = name, size, initial,\n           licence, 1000, 100,\n           cap, 1000, 100,";
    let mut model = run(&rig(head, &unregulated_river("100"), 0, "demand = 3\naccounts = licence & cap", "5")
        .replace("[outputs]", "[outputs]\nacc.licence.closing_balance\nacc.cap.closing_balance"));
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 8.0);
    assert_eq!(series(&mut model, "acc.licence.closing_balance")[0], 92.0);
    assert_eq!(series(&mut model, "acc.cap.closing_balance")[0], 92.0);
}

#[test]
fn test_outlet_orders_take_no_part_in_carryover() {
    // The river is dry on the first day. The user's own unmet 3 is carried over. The field's
    // unmet 5 is not: the field orders again the next day, and carrying its order over as
    // well would deliver it twice.
    let head = "[var.count]\nphase = ras\nn = var.count.n[-1, 0] + 1";
    let mut model = run(&rig(head, &unregulated_river("if(var.count.n > 1, 100, 0)"), 0, "demand = 3\ndemand_carryover = true", "5"));
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 0.0);
    assert_eq!(series(&mut model, "node.pump.demand_carryover")[0], 3.0, "the user's own demand alone");
    assert_eq!(series(&mut model, "node.pump.diversion")[1], 11.0, "one day's order of 5, not two, and the user's 3 + 3");
    assert_eq!(series(&mut model, "node.pump.ds_2")[1], 11.0, "all of it down ds_2");
    assert_eq!(series(&mut model, "node.pump.demand_carryover")[1], 0.0);
}

#[test]
fn test_travel_time_is_counted_from_the_user() {
    // The user sits 3 steps below a dam, in the dam's regulated zone, and the field 2 steps
    // below the user. The field's zone starts at the user: its order falls due after 2 steps,
    // not 5; the user diverts the step the order arrives; and none of it is ordered from the dam.
    let river = r#"[node.dam]
type = storage
loc = 0, 0
initial_volume = 5000
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0.0      , 0.0        , 0.0       , 0.0,
             1.0      , 10000.0    , 0.1       , 0.0,
             2.0      , 20000.0    , 0.1       , 1.0E9,
ds_1_outlet = 0, 10000
ds_1 = trib

[node.trib]
type = inflow
loc = 0, 5
inflow = 100
ds_1 = river

[node.river]
type = routing
loc = 0, 10
lag = 3
ds_1 = pump"#;
    let mut model = run(&rig("", river, 2, "demand = 0", "5").replace("[outputs]", "[outputs]\nnode.dam.ds_1_order"));
    assert_eq!(series(&mut model, "node.paddock.crop_1_order_due")[..4], [0.0, 0.0, 5.0, 5.0]);
    assert_eq!(series(&mut model, "node.pump.ds_2")[3..6], [5.0, 5.0, 5.0], "diverted as ordered, once the river is flowing");
    assert_eq!(series(&mut model, "node.paddock.supply")[5..8], [5.0, 5.0, 5.0], "and received 2 steps later, as it falls due");
    assert_eq!(series(&mut model, "node.dam.ds_1_order")[..4], [0.0; 4], "an unregulated user orders nothing upstream");
}

#[test]
fn test_supply_outlet_round_trips() {
    let ini = rig("", &unregulated_river("100"), 0, "demand = 3", "5");
    let model = IniModelIO::read_model_string(&ini).expect("model should load");
    let rendered = IniModelIO::model_to_string(&model);
    assert!(rendered.contains("ds_2 = channel"), "the supply link survives save:\n{}", rendered);
    let reloaded = IniModelIO::read_model_string(&rendered).expect("canonical render should re-load");
    assert_eq!(IniModelIO::model_to_string(&reloaded), rendered);
}

/// The same field again, on ds_3
const SECOND_FIELD: &str = "ds_3 = channel2\n\n[node.channel2]\ntype = routing\nloc = 20, 40\nlag = 0\nds_1 = paddock2\n\n\
    [node.paddock2]\ntype = field\narea = 1\navailable_water = 1000\ntew = 20\nrew = 8\ninitial_depletion = 1000\n\
    fallow = bare\ncrop_1 = thirsty\ncrop_1_plant = 1\ncrop_1_viable_area = this.area\nloc = 20, 50\n\
    crop_1_order = 5\nds_1 = outlet\n";

#[test]
fn test_the_own_take_goes_down_ds_2_and_not_ds_3() {
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3", "5")
        .replace("ds_2 = channel\n", &format!("ds_2 = channel\n{SECOND_FIELD}"))
        .replace("[outputs]", "[outputs]\nnode.pump.ds_3"));
    assert_eq!(series(&mut model, "node.pump.diversion")[0], 13.0);
    assert_eq!(series(&mut model, "node.pump.ds_2")[0], 8.0, "what ds_2 ordered and the user's own 3");
    assert_eq!(series(&mut model, "node.pump.ds_3")[0], 5.0, "what ds_3 ordered and no more");
    assert_eq!(series(&mut model, "node.pump.dsflow")[0], 100.0);
    assert_eq!(mass_balance(&model)["pump"], 0.0);
}

#[test]
fn test_ds_2_linked_and_ds_1_not() {
    // No link on ds_1: the 92 the user lets pass leaves the model at the user, and the 8 it
    // takes goes down ds_2.
    let mut model = run(&rig("", &unregulated_river("100"), 0, "demand = 3", "5").replace("ds_1 = outlet\nds_2 = channel", "ds_2 = channel"));
    assert_eq!(series(&mut model, "node.pump.ds_2")[0], 8.0);
    assert_eq!(series(&mut model, "node.pump.ds_1")[0], 92.0);
    assert_eq!(series(&mut model, "node.pump.dsflow")[0], 100.0, "ds_1 is there with or without a link");
    assert_eq!(mass_balance(&model)["pump"], -92.0);
}
