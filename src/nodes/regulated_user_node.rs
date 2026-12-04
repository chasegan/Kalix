use super::{recorder, Node};
use crate::model_inputs::DynamicInput;
use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::hydrology::accounts::account_tree::AccountTree;
use crate::misc::location::Location;
use crate::numerical::fifo_buffer::FifoBuffer;

const MAX_DS_LINKS: usize = 4;
const DS_2_OUTLET: u8 = 1; // Outlets are zero-based: ds_2 is 1

/// An outlet that the user supplies water down: ds_2, ds_3 or ds_4. A node on it (a field,
/// say) places its orders with the user. The user adds them to its own order, and when the
/// ordered water arrives it diverts it and sends it down the outlet.
#[derive(Default, Clone)]
pub struct SupplyOutlet {
    /// Zero-based: ds_2 is 1
    pub outlet: u8,
    /// Holds each accepted order for the user's travel time, so that it is delivered on the
    /// step the ordered water arrives at the user. Sized by the ordering system.
    pub order_buffer: FifoBuffer,
    /// Holds the order as it arrived, uncapped, for the same travel time: the delivery the
    /// user plans down the outlet. Only pushed when the user has accounts, where the two can
    /// differ; otherwise `demand` is read from `order_due`.
    pub demand_buffer: FifoBuffer,
    order: f64,     // The order arriving on this outlet, this step
    order_due: f64, // The accepted order that falls due today
    demand: f64,    // The order that arrived on this outlet travel_time steps ago, as it arrived: the planned delivery
    flow: f64,      // What is sent down the outlet this step
    recorder_idx_flow: Option<usize>,
    recorder_idx_order: Option<usize>,
    recorder_idx_order_due: Option<usize>,
}

#[derive(Default, Clone)]
pub struct RegulatedUserNode {

    // Properties - basic
    pub name: String,
    pub location: Location,
    pub internal_mbal: f64,
    pub order_input: DynamicInput,

    // Properties - regulated user stuff
    pub order_travel_time: usize,
    pub order_value: f64, //Captured during the ordering phase if in regulated zones
    pub order_buffer: FifoBuffer,
    /// Holds the demand - the order expression as evaluated, before the accounts cap it -
    /// for the travel time, so that the user plans to divert its whole demand when the
    /// water arrives, not just the part it could order. The accounts' forecast gates what
    /// is ordered, never what is taken: the take is capped by the balance of the day. Only
    /// pushed when the user has accounts, where demand and order can differ.
    pub demand_buffer: FifoBuffer,
    pub pump_capacity: DynamicInput,
    /// Optional flow-phase demand for water above the arriving order (e.g.
    /// off-allocation access announced on flow conditions). Evaluated at flow
    /// time, supplied from what the regulated delivery leaves behind, and
    /// debited to the same accounts.
    pub opportunistic_demand: DynamicInput,
    /// Ordered account references (deemed order-of-use). Orders are capped at
    /// order time by the summed balance less the orders already en route (the
    /// accounts' `committed` forecast), and the accepted order is committed
    /// there until it falls due. Deliveries are capped and debited at flow
    /// time — debit-on-use semantics (kalix-allocation-components.md §3.6).
    pub account_idxs: Vec<usize>,
    /// Order-authorisation accounts (debit-on-order). They extend the order
    /// cap, and the portion of the approved order beyond the regular balance
    /// is debited from them immediately at order time, walked in list order.
    /// They are invisible to the flow phase: never part of the delivery cap,
    /// never debited by takes, never refunded for undelivered orders.
    pub order_account_idxs: Vec<usize>,

    // Internal state only
    order_due: f64,
    demand: f64, // The demand that falls due today: what the user plans to divert
    /// Factor applied to this node's own order as it is sent upstream:
    /// the network sees order_factor * order, while `order`, `order_due` and
    /// the delivery use the order as placed. 1 (the default) is a no-op:
    /// 1.0 * x is x bit for bit, so there is no branch to skip the multiply.
    pub order_factor: f64,
    usflow: f64,
    dsflow_primary: f64,
    diversion: f64,
    pump_capacity_value: f64,

    // Recorders
    recorder_idx_usflow: Option<usize>,
    recorder_idx_pump_capacity: Option<usize>,
    recorder_idx_order: Option<usize>,
    recorder_idx_order_due: Option<usize>,
    recorder_idx_demand: Option<usize>,
    recorder_idx_diversion: Option<usize>,
    recorder_idx_diversion_regulated: Option<usize>,
    recorder_idx_diversion_opportunistic: Option<usize>,
    recorder_idx_opportunistic_demand: Option<usize>,
    recorder_idx_dsflow: Option<usize>,
    recorder_ids_ds_1: Option<usize>,
    recorder_idx_ds_1_order: Option<usize>,

    // Supply outlets (ds_2 to ds_4): one entry per outlet that has a link, set by the model
    // before initialise() (set_supply_outlets) and reset in initialise(). Empty for most users.
    //
    // These two are declared last, with nothing above them moved, on measurement: see the
    // speed note in the commit that added supply outlets (ADR-0004 §3.4).
    pub supply_outlets: Vec<SupplyOutlet>,
    pub dsorders: [f64; MAX_DS_LINKS], // Orders arriving on ds_1 to ds_4, written by the ordering system

    /// The accounts as a combination (`(a | b) & cap`), when the `accounts` line is one;
    /// empty when it is the plain list in `account_idxs`. The two are never both set. Which
    /// one the phases read is chosen once per step in the dispatch, not inside them.
    pub account_tree: AccountTree,
}


impl RegulatedUserNode {

    /// Base constructor
    pub fn new() -> Self {
        Self {
            name: "".to_string(),
            pump_capacity: DynamicInput::default(),
            order_input: DynamicInput::default(),
            opportunistic_demand: DynamicInput::default(),
            order_buffer: FifoBuffer::default(),
            demand_buffer: FifoBuffer::default(),
            order_factor: 1.0,
            ..Default::default()
        }
    }

    /// Give the user a supply outlet for each of ds_2 to ds_4 that has a link. `linked` is
    /// indexed by outlet, zero-based: ds_2 is 1. The model calls this before initialise().
    pub fn set_supply_outlets(&mut self, linked: [bool; MAX_DS_LINKS]) {
        self.supply_outlets.clear();
        for outlet in DS_2_OUTLET..MAX_DS_LINKS as u8 {
            if linked[outlet as usize] {
                self.supply_outlets.push(SupplyOutlet { outlet, ..Default::default() });
            }
        }
    }

    /// The order this node places: its own order plus the orders accepted from its supply
    /// outlets. The network sees order_factor times this.
    #[inline]
    pub fn order_placed(&self) -> f64 {
        let mut order_placed = self.order_value;
        for supply_outlet in &self.supply_outlets {
            order_placed += supply_outlet.order;
        }
        order_placed
    }

    /// Register the ordered list of accounts this node draws on.
    pub fn register_accounts(&mut self, account_idxs: Vec<usize>) {
        self.account_idxs = account_idxs;
        self.account_tree = AccountTree::default();
    }

    /// Register the accounts this node draws on as a combination.
    pub fn register_account_tree(&mut self, account_tree: AccountTree) {
        self.account_tree = account_tree;
        self.account_idxs = Vec::new();
    }

    /// Every account this node draws on, whichever form the `accounts` line took.
    pub fn accounts(&self) -> impl Iterator<Item = usize> + '_ {
        self.account_idxs.iter().copied().chain(self.account_tree.accounts())
    }

    /// Register the ordered list of order-authorisation accounts.
    pub fn register_order_accounts(&mut self, account_idxs: Vec<usize>) {
        self.order_account_idxs = account_idxs;
    }

    /// The take available from the regular accounts: each balance, floored at zero, over
    /// the account's debit factor.
    fn total_available_take(&self, account_manager: &AccountManager) -> f64 {
        self.account_idxs.iter()
            .map(|&idx| account_manager.get_account_available_take(idx))
            .sum()
    }

    /// The order available from the regular accounts: each balance less the orders
    /// already committed against it, floored at zero account by account, over the
    /// account's debit factor.
    fn total_available_order(&self, account_manager: &AccountManager) -> f64 {
        self.account_idxs.iter()
            .map(|&idx| account_manager.get_account_available_order(idx))
            .sum()
    }

    /// The order the order accounts can authorise.
    fn total_order_account_available_take(&self, account_manager: &AccountManager) -> f64 {
        self.order_account_idxs.iter()
            .map(|&idx| account_manager.get_account_available_take(idx))
            .sum()
    }
}

impl Node for RegulatedUserNode {
    fn add_usflow(&mut self, flow: f64, _inlet: u8) {
        self.usflow += flow;
    }

    fn remove_dsflow(&mut self, outlet: u8) -> f64 {
        match outlet {
            0 => {
                let outflow = self.dsflow_primary;
                self.dsflow_primary = 0.0;
                outflow
            }
            _ => {
                for supply_outlet in &mut self.supply_outlets {
                    if supply_outlet.outlet == outlet {
                        let outflow = supply_outlet.flow;
                        supply_outlet.flow = 0.0;
                        return outflow;
                    }
                }
                0.0
            }
        }
    }

    #[inline(always)]
    fn remove_dsflow_primary(&mut self) -> f64 {
        std::mem::take(&mut self.dsflow_primary)
    }

    fn get_internal_mbal(&self) -> f64 {
        self.internal_mbal
    }

    fn dsorders_mut(&mut self) -> &mut [f64] {
        &mut self.dsorders
    }

    fn initialise(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) -> Result<(), String> {
        // Initialize only internal state
        self.internal_mbal = 0.0;
        self.usflow = 0.0;
        self.dsflow_primary = 0.0;
        self.diversion = 0.0;
        self.pump_capacity_value = f64::INFINITY;

        // Reset order state, so a rerun of the same model object starts clean.
        // The ordering system (which initialises after the nodes) only replaces
        // the buffer when it finds a longer travel time than the one stored, so
        // without this a second run keeps the first run's buffer, and the first
        // run's final orders fall due at the start of the second.
        self.order_travel_time = 0;
        self.order_buffer = FifoBuffer::default();
        self.demand_buffer = FifoBuffer::default();
        self.order_value = 0.0;
        self.order_due = 0.0;
        self.demand = 0.0;

        // Checks
        if !(self.order_factor >= 0.0 && self.order_factor.is_finite()) {
            return Err(format!("Error in node '{}'. order_factor must be a finite, non-negative factor, got {}.", self.name, self.order_factor));
        }

        // DynamicInput is already initialized during parsing

        // Initialize result recorders
        self.recorder_idx_usflow = recorder(data_cache, &self.name, "usflow");
        self.recorder_idx_pump_capacity = recorder(data_cache, &self.name, "pump");
        self.recorder_idx_order = recorder(data_cache, &self.name, "order");
        self.recorder_idx_order_due = recorder(data_cache, &self.name, "order_due");
        self.recorder_idx_demand = recorder(data_cache, &self.name, "demand");
        self.recorder_idx_diversion = recorder(data_cache, &self.name, "diversion");
        self.recorder_idx_diversion_regulated = recorder(data_cache, &self.name, "diversion_regulated");
        self.recorder_idx_diversion_opportunistic = recorder(data_cache, &self.name, "diversion_opportunistic");
        self.recorder_idx_opportunistic_demand = recorder(data_cache, &self.name, "opportunistic_demand");
        self.recorder_idx_dsflow = recorder(data_cache, &self.name, "dsflow");
        self.recorder_ids_ds_1 = recorder(data_cache, &self.name, "ds_1");
        self.recorder_idx_ds_1_order = recorder(data_cache, &self.name, "ds_1_order");

        // Supply outlets: reset every run, with zero-length order buffers that the ordering
        // system (which initialises after the nodes) sizes from the travel time. Kept in
        // outlet order whatever order the model file gives them in, because that is the
        // order they are served in when water or account balance runs short. It also puts
        // ds_2 first where it has a link, which is where the flow phase looks for it.
        self.supply_outlets.sort_by_key(|supply_outlet| supply_outlet.outlet);
        for i in 0..self.supply_outlets.len() {
            let outlet = self.supply_outlets[i].outlet;
            if outlet == 0 || outlet as usize >= MAX_DS_LINKS {
                return Err(format!("Error in node '{}'. A supply outlet must be one of ds_2 to ds_{}.", self.name, MAX_DS_LINKS));
            }
            let n = outlet + 1;
            self.supply_outlets[i] = SupplyOutlet {
                outlet,
                recorder_idx_flow: recorder(data_cache, &self.name, &format!("ds_{n}")),
                recorder_idx_order: recorder(data_cache, &self.name, &format!("ds_{n}_order")),
                recorder_idx_order_due: recorder(data_cache, &self.name, &format!("ds_{n}_order_due")),
                ..Default::default()
            };
        }

        // Return
        Ok(())
    }

    fn get_name(&self) -> &str { &self.name }


    // Whether the user has supply outlets, and whether its accounts are a combination, are
    // fixed for the run, so they are decided once per phase here and not at each step inside
    // it. The `<_, false>` instantiations are the node as it was before combinations existed,
    // and the `<false, false>` ones the node before supply outlets existed, so a user on the
    // plain list pays for these tests and nothing else (ADR-0004 §3.1, and its 2026-09-14
    // amendment). Every instantiation is kept out of line so that no copy of a phase is
    // inlined into the step loop.
    fn run_order_phase(&mut self, data_cache: &mut DataCache, account_manager: &mut AccountManager) {
        if self.account_tree.is_empty() {
            if self.supply_outlets.is_empty() {
                self.order_phase::<false, false>(data_cache, account_manager)
            } else {
                self.order_phase::<true, false>(data_cache, account_manager)
            }
        } else {
            self.order_phase_combined(data_cache, account_manager)
        }
    }

    fn run_flow_phase(&mut self, data_cache: &mut DataCache, account_manager: &mut AccountManager) {
        if self.account_tree.is_empty() {
            if self.supply_outlets.is_empty() {
                self.flow_phase::<false, false>(data_cache, account_manager)
            } else {
                self.flow_phase::<true, false>(data_cache, account_manager)
            }
        } else {
            self.flow_phase_combined(data_cache, account_manager)
        }
    }
}

impl RegulatedUserNode {
    #[inline(never)]
    fn order_phase_combined(&mut self, data_cache: &mut DataCache, account_manager: &mut AccountManager) {
        if self.supply_outlets.is_empty() {
            self.order_phase::<false, true>(data_cache, account_manager)
        } else {
            self.order_phase::<true, true>(data_cache, account_manager)
        }
    }

    #[inline(never)]
    fn flow_phase_combined(&mut self, data_cache: &mut DataCache, account_manager: &mut AccountManager) {
        if self.supply_outlets.is_empty() {
            self.flow_phase::<false, true>(data_cache, account_manager)
        } else {
            self.flow_phase::<true, true>(data_cache, account_manager)
        }
    }

    #[inline(never)]
    fn order_phase<const SUPPLY_OUTLETS: bool, const COMBINED: bool>(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record downstream orders
        if let Some(idx) = self.recorder_idx_ds_1_order {
            data_cache.add_value_at_index(idx, self.dsorders[0]);
        }

        // The orders arriving on the supply outlets. They become this user's order: they are
        // capped by its accounts and scaled by its order_factor along with its own.
        let has_accounts = if COMBINED { true } else { !self.account_idxs.is_empty() };
        if SUPPLY_OUTLETS {
            for supply_outlet in &mut self.supply_outlets {
                supply_outlet.order = self.dsorders[supply_outlet.outlet as usize].max(0.0);
                if let Some(idx) = supply_outlet.recorder_idx_order {
                    data_cache.add_value_at_index(idx, supply_outlet.order);
                }
                // The planned delivery is the order as it arrived, whatever the accounts
                // let the user order (see demand_buffer)
                if has_accounts {
                    supply_outlet.demand = supply_outlet.demand_buffer.push(supply_outlet.order);
                }
            }
        }

        // The demand: a negative demand is no demand
        let demand = self.order_input.get_value(data_cache).max(0.0);
        self.order_value = demand;

        // Cap the order by what the user owns and has not already ordered: don't
        // order water you can't take (§3.6 — enforced where orders originate, not
        // inside the storage). With travel time, the orders placed over the last
        // T steps are still en route and will be debited when they arrive, so the
        // cap is the balance less those orders - the accounts' `committed`
        // forecast - and the order accepted now is committed in its turn, due in
        // the travel time. Only the diversion is ever debited; the account
        // releases the commitment at the start of the next step's ordering,
        // delivered or not (AccountManager::start_of_ordering).
        // order_accounts extend the cap, and the portion of the approved order
        // beyond what the regular accounts can cover is debited from them NOW
        // (debit-on-order, excess-only, walked in list order). Regular accounts
        // keep debit-on-use at flow time; the two never pay for the same water.
        //
        // Where the cap bites, the supply outlets are served first, in outlet order, and the
        // user's own order takes what is left - the same order of service as at flow time.
        //
        // All of this is in the units of the order. The order available from an account
        // is its uncommitted balance over its debit factor. The account is committed, or an
        // order account debited, the order times its factor. With a factor of 1 the two
        // units are the same (#520).
        //
        // A combination (`COMBINED`) does the same through the tree: `|` sums what each side
        // can cover and is committed left to right, `&` takes the least and is committed on
        // every side (account_tree.rs).
        if COMBINED || !self.account_idxs.is_empty() || !self.order_account_idxs.is_empty() {
            let regular_available = if COMBINED {
                self.account_tree.available_order(_account_manager)
            } else {
                self.total_available_order(_account_manager)
            };
            let order_account_available = self.total_order_account_available_take(_account_manager);
            let mut remaining = regular_available + order_account_available;
            let mut outlet_orders_accepted = 0.0;
            if SUPPLY_OUTLETS {
                for supply_outlet in &mut self.supply_outlets {
                    supply_outlet.order = supply_outlet.order.min(remaining);
                    remaining -= supply_outlet.order;
                    outlet_orders_accepted += supply_outlet.order;
                }
            }
            self.order_value = self.order_value.min(remaining);
            let order_placed = if SUPPLY_OUTLETS { outlet_orders_accepted + self.order_value } else { self.order_value };

            // Commit the accepted order to the regular accounts, in list order
            // against what each can still cover. Any part beyond that (an order
            // the order_accounts authorised) goes on the first account, which is
            // where its delivery will be debited first.
            if COMBINED {
                self.account_tree.commit(_account_manager, order_placed, self.order_travel_time);
            } else if !self.account_idxs.is_empty() {
                let mut to_commit = order_placed;
                for &account_idx in &self.account_idxs {
                    if to_commit <= 0.0 { break; }
                    to_commit -= _account_manager.commit_account_for_order(account_idx, to_commit, self.order_travel_time);
                }
                if to_commit > 0.0 {
                    _account_manager.commit_account_for_order_unchecked(self.account_idxs[0], to_commit, self.order_travel_time);
                }
            }

            let mut excess = (order_placed - regular_available).max(0.0);
            for &account_idx in &self.order_account_idxs {
                if excess <= 0.0 { break; }
                excess -= _account_manager.debit_account_for_take(account_idx, excess);
            }
        }

        // The order placed travel_time steps ago falls due today. So does the demand of that
        // step, which is what the user plans to divert: with accounts it is held in its own
        // buffer because the cap can make it exceed the order; without, it is the order.
        self.order_due = self.order_buffer.push(self.order_value);
        self.demand = if has_accounts { self.demand_buffer.push(demand) } else { self.order_due };

        // Each supply outlet's accepted order is held for the same travel time
        if SUPPLY_OUTLETS {
            for supply_outlet in &mut self.supply_outlets {
                supply_outlet.order_due = supply_outlet.order_buffer.push(supply_outlet.order);
                if !has_accounts {
                    supply_outlet.demand = supply_outlet.order_due;
                }
                if let Some(idx) = supply_outlet.recorder_idx_order_due {
                    data_cache.add_value_at_index(idx, supply_outlet.order_due);
                }
            }
        }

        // Order phase recorders
        if let Some(idx) = self.recorder_idx_order {
            data_cache.add_value_at_index(idx, self.order_value);
        }
        if let Some(idx) = self.recorder_idx_order_due {
            data_cache.add_value_at_index(idx, self.order_due);
        }
        if let Some(idx) = self.recorder_idx_demand {
            data_cache.add_value_at_index(idx, self.demand);
        }
    }

    #[inline(never)]
    fn flow_phase<const SUPPLY_OUTLETS: bool, const COMBINED: bool>(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record results
        if let Some(idx) = self.recorder_idx_usflow {
            data_cache.add_value_at_index(idx, self.usflow);
        }

        // Work out availability
        let mut available = self.usflow;

        // Restrict for pump capacity
        match self.pump_capacity {
            DynamicInput::None { .. } => {}
            _ => {
                self.pump_capacity_value = self.pump_capacity.get_value(data_cache);
                available = available.min(self.pump_capacity_value) //Limited by pump rate
            }
        };

        // Determine the regulated diversion value: the demand that falls due today, which is
        // the order due unless the accounts capped the order (see demand_buffer).
        // The demands due on the supply outlets are served first, in outlet order, and the
        // user's own demand from what is left.
        let mut outlet_take = 0.0;
        if SUPPLY_OUTLETS {
            for supply_outlet in &mut self.supply_outlets {
                supply_outlet.flow = supply_outlet.demand.min(available - outlet_take);
                outlet_take += supply_outlet.flow;
            }
        }
        let mut own_regulated = if SUPPLY_OUTLETS { self.demand.min(available - outlet_take) } else { self.demand.min(available) };
        let mut diversion_regulated = if SUPPLY_OUTLETS { outlet_take + own_regulated } else { own_regulated };

        // Opportunistic take: demand for water above the arriving order (e.g.
        // off-allocation access), supplied from whatever availability the
        // regulated delivery leaves behind
        let mut opportunistic_demand_value = 0.0;
        let mut diversion_opportunistic = 0.0;
        match self.opportunistic_demand {
            DynamicInput::None { .. } => {}
            _ => {
                opportunistic_demand_value = self.opportunistic_demand.get_value(data_cache).max(0.0);
                diversion_opportunistic = opportunistic_demand_value.min(available - diversion_regulated);
            }
        };

        // Cap delivery by current holdings and debit the metered take across
        // accounts in order of use (debit-on-use; balances may have moved since
        // the order was placed). The regulated delivery has first claim on the
        // balance - the supply outlets first, then the user's own order; the
        // opportunistic take gets what remains. The whole take is debited, the
        // supply outlets' share included: it is the user's water.
        if COMBINED || !self.account_idxs.is_empty() {
            let available_take = if COMBINED {
                self.account_tree.available_take(_account_manager)
            } else {
                self.total_available_take(_account_manager)
            };
            if SUPPLY_OUTLETS {
                let mut remaining_available = available_take;
                outlet_take = 0.0;
                for supply_outlet in &mut self.supply_outlets {
                    supply_outlet.flow = supply_outlet.flow.min(remaining_available);
                    remaining_available -= supply_outlet.flow;
                    outlet_take += supply_outlet.flow;
                }
                own_regulated = own_regulated.min(remaining_available);
                diversion_regulated = outlet_take + own_regulated;
            } else {
                diversion_regulated = diversion_regulated.min(available_take);
            }
            diversion_opportunistic = diversion_opportunistic.min(available_take - diversion_regulated);
            let mut remaining = diversion_regulated + diversion_opportunistic;
            if COMBINED {
                self.account_tree.debit(_account_manager, remaining);
            } else {
                for &account_idx in &self.account_idxs {
                    if remaining <= 0.0 { break; }
                    remaining -= _account_manager.debit_account_for_take(account_idx, remaining);
                }
            }
        }
        self.diversion = diversion_regulated + diversion_opportunistic;

        // Extract the water and update internal_mbal. The user's own take goes down ds_2 with
        // what that outlet was due, and stays in the model on that link. Where ds_2 has no
        // link the own take leaves the model here.
        self.dsflow_primary = self.usflow - self.diversion;
        if SUPPLY_OUTLETS {
            let own_take = own_regulated + diversion_opportunistic;
            let ds_2 = &mut self.supply_outlets[0]; // The outlets are sorted, so ds_2 is first if it has a link
            if ds_2.outlet == DS_2_OUTLET {
                ds_2.flow += own_take;
                outlet_take += own_take;
            } else {
                self.internal_mbal -= own_take;
            }
        } else {
            self.internal_mbal -= self.diversion;
        }

        // Record results
        if let Some(idx) = self.recorder_idx_diversion {
            data_cache.add_value_at_index(idx, self.diversion);
        }
        if let Some(idx) = self.recorder_idx_diversion_regulated {
            data_cache.add_value_at_index(idx, diversion_regulated);
        }
        if let Some(idx) = self.recorder_idx_diversion_opportunistic {
            data_cache.add_value_at_index(idx, diversion_opportunistic);
        }
        if let Some(idx) = self.recorder_idx_opportunistic_demand {
            data_cache.add_value_at_index(idx, opportunistic_demand_value);
        }
        if let Some(idx) = self.recorder_idx_pump_capacity {
            data_cache.add_value_at_index(idx, self.pump_capacity_value)
        }
        if SUPPLY_OUTLETS {
            for supply_outlet in &self.supply_outlets {
                if let Some(idx) = supply_outlet.recorder_idx_flow {
                    data_cache.add_value_at_index(idx, supply_outlet.flow);
                }
            }
        }
        if let Some(idx) = self.recorder_idx_dsflow {
            // Total dsflow, all outlets
            data_cache.add_value_at_index(idx, if SUPPLY_OUTLETS { self.dsflow_primary + outlet_take } else { self.dsflow_primary });
        }
        if let Some(idx) = self.recorder_ids_ds_1 {
            data_cache.add_value_at_index(idx, self.dsflow_primary);
        }

        // Reset upstream inflow for next timestep
        self.usflow = 0.0;
    }
}
