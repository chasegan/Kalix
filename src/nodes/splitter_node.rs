use super::{Node, recorder};
use crate::numerical::opt::optimisable_component::OptimisableComponent;
use crate::numerical::removal_table::{self, RemovalTable, Wording};
use crate::numerical::table::Table;
use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::misc::location::Location;
use crate::numerical::fifo_buffer::FifoBuffer;
use crate::numerical::table_discontinuous::TableDiscontinuous;

const MAX_DS_LINKS: usize = 5;
const NO_RECORDER: u32 = u32::MAX;
const WORDING: Wording = Wording { table: "splitter", removed: "effluent", passing: "ds_1 flow" };

/// Outlet indices are zero-based: ds_1 (the main channel) is 0, ds_2 (the effluent) is 1.
pub const DS_1_OUTLET: u8 = 0;
pub const DS_2_OUTLET: u8 = 1;

#[derive(Default, Clone)]
pub struct SplitterNode {
    pub name: String,
    pub location: Location,
    pub internal_mbal: f64,
    pub splitter_table: Table,  // As the modeller wrote it, and optional. By default, the columns mean Inflow Rate ML, Effluent Rate ML (maybe ways to override this later)
    flow_table: Table,          // The table the node runs on, built from splitter_table in initialise().
    pub order_translation_table: TableDiscontinuous, // Required ds_1 flow -> smallest inflow that delivers it past the table. Built in initialise().

    // Internal state only
    usflow: f64,
    ds_1_flow: f64,
    ds_2_flow: f64,

    // Orders
    pub dsorders: [f64; MAX_DS_LINKS],
    pub usorders: f64,                 //The order sent upstream, set in the ordering phase
    max_ds_1_flow: f64,                //The most ds_1 can ever receive: finite only when the table's last segment sends all additional flow down the effluent. Set in initialise().
    zero_effluent_limit: f64,          //Up to this inflow the table sends nothing down the effluent, so both phases skip their lookup beneath it. Infinite for no table. Set in initialise().
    pub ds_2_order_buffer: FifoBuffer, //Delays effluent orders by the supply travel time, so they are diverted on the step the ordered water arrives. Sized by the ordering system from the ds_2 link's lag.
    pub ds_2_order_due: f64,           //Populated from the fifo buffer in the ordering phase

    // Recorders
    recorder_idx_usflow: Option<usize>,
    recorder_idx_dsflow: Option<usize>,
    recorder_idx_ds_1: Option<usize>,
    recorder_idx_ds_1_order: Option<usize>,
    //recorder_idx_ds_1_order_due: Option<usize>, // currently not tracking when ds_1 orders are due
    recorder_idx_ds_2: Option<usize>,
    recorder_idx_ds_2_order: Option<usize>,
    recorder_idx_ds_2_order_due: Option<usize>,
    /// The effluent result's series, or NO_RECORDER. A u32 and not the Option<usize> the
    /// other recorders are, on measurement: with an Option<usize> here 60 splitters ran 5%
    /// slower, and with this they run as on main, with usflow and the two outlet flows at
    /// the offsets they had. Why the first form cost that was not established
    /// (ADR-0004 §3.4).
    recorder_idx_effluent: u32,
    /// Whether the effluent needs anything done with it at the end of the flow phase: it
    /// is recorded, as ds_2 or as effluent, or ds_2 has no link and it leaves the model
    /// here. One test a step covers all three. Set in initialise().
    accounts_for_effluent: bool,

    /// Whether ds_2 has a link. Set by the model before initialise(). Without one the
    /// node has no ds_2 (ADR-0026 §2), and the effluent leaves the model here.
    pub ds_2_linked: bool,
}

impl SplitterNode {

    /// Base constructor
    pub fn new() -> Self {
        Self {
            name: "".to_string(),
            recorder_idx_effluent: NO_RECORDER,
            ..Default::default()
        }
    }
}

impl SplitterNode {
    /// Counts the effluent as leaving the model here where ds_2 has no link, and records
    /// it under each of its two names that was asked for. Out of line, so that a splitter
    /// with a link on ds_2 and neither result pays one test for all of it, as it did for
    /// the ds_2 result alone (ADR-0004 §3.1).
    #[inline(never)]
    fn account_for_effluent(&mut self, data_cache: &mut DataCache) {
        if !self.ds_2_linked {
            self.internal_mbal -= self.ds_2_flow;
        }
        if let Some(idx) = self.recorder_idx_ds_2 {
            data_cache.add_value_at_index(idx, self.ds_2_flow);
        }
        if self.recorder_idx_effluent != NO_RECORDER {
            data_cache.add_value_at_index(self.recorder_idx_effluent as usize, self.ds_2_flow);
        }
    }
}

impl Node for SplitterNode {
    fn initialise(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) -> Result<(), String> {
        // Initialize only internal state
        self.internal_mbal = 0.0;
        self.usflow = 0.0;
        self.ds_1_flow = 0.0;
        self.ds_2_flow = 0.0;

        // Reset order state. A zero-length buffer passes orders straight through;
        // the ordering system (which initialises after the nodes) replaces it when ds_2 is
        // a regulated link.
        self.ds_2_order_buffer = FifoBuffer::default();
        self.ds_2_order_due = 0.0;
        self.usorders = 0.0;

        // The table is optional. Without one the splitter diverts nothing of its own
        // accord, and the effluent receives only what is ordered down it: a regulated
        // offtake. The node runs on flow_table, a working copy, so that splitter_table
        // stays exactly as the modeller wrote it and a model saved after a run does not
        // gain a table nobody wrote. RemovalTable checks the table and says what it
        // means for orders, for this node and for the loss node alike (ADR-0029).
        //
        // max_ds_1_flow: if the table's last segment sends all additional flow down
        // the effluent, ds_1 can never receive more than it does at that point. An
        // order beyond that cannot be met by any inflow, so the ordering phase holds
        // the ds_1 order to it (the order translation alone caps its own term, as at
        // a loss node, but the sum of the two orders would not be). Otherwise the last
        // segment extends and ds_1 is unbounded.
        //
        // zero_effluent_limit: most splitters are high-flow breakouts, whose table
        // diverts nothing until the inflow passes some threshold, usually well above
        // regulated flows. Up to that threshold the table flow is zero and the order
        // translation is the identity, so both phases skip their lookup beneath it.
        let built = RemovalTable::build(&self.splitter_table, &self.name, &WORDING)?;
        self.flow_table = built.flow_table;
        self.order_translation_table = built.order_translation;
        self.max_ds_1_flow = built.max_passing;
        self.zero_effluent_limit = built.zero_removal_limit;

        // Initialize result recorders
        self.recorder_idx_usflow = recorder(data_cache, &self.name, "usflow");
        self.recorder_idx_dsflow = recorder(data_cache, &self.name, "dsflow");
        self.recorder_idx_ds_1 = recorder(data_cache, &self.name, "ds_1");
        self.recorder_idx_ds_1_order = recorder(data_cache, &self.name, "ds_1_order");
        self.recorder_idx_effluent = match recorder(data_cache, &self.name, "effluent") {
            None => NO_RECORDER,
            Some(idx) => match u32::try_from(idx) {
                Ok(idx) if idx != NO_RECORDER => idx,
                _ => return Err(format!("Error in node '{}'. Too many series to record 'effluent'.", self.name)),
            },
        };
        // The ds_2 results are there only where ds_2 is (ADR-0026 §2)
        if self.ds_2_linked {
            self.recorder_idx_ds_2 = recorder(data_cache, &self.name, "ds_2");
            self.recorder_idx_ds_2_order = recorder(data_cache, &self.name, "ds_2_order");
            self.recorder_idx_ds_2_order_due = recorder(data_cache, &self.name, "ds_2_order_due");
        } else {
            self.recorder_idx_ds_2 = None;
            self.recorder_idx_ds_2_order = None;
            self.recorder_idx_ds_2_order_due = None;
        }
        self.accounts_for_effluent = !self.ds_2_linked || self.recorder_idx_ds_2.is_some() || self.recorder_idx_effluent != NO_RECORDER;

        // Return
        Ok(())
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn run_order_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Update the effluent order buffer
        self.ds_2_order_due = self.ds_2_order_buffer.push(self.dsorders[DS_2_OUTLET as usize]);

        // Calculate usorders: the smallest inflow that meets both orders when it
        // arrives. The flow phase gives ds_2 the larger of the table flow and its
        // order, and ds_1 the rest, so ds_1 receives min(q - table(q), q - ds_2_order)
        // from an inflow q. Both terms rise with q, so the order on ds_1 is met once
        // q reaches the larger of the two inflows that satisfy them: the inflow that
        // passes the ds_1 order through the table (as at a loss node), and the plain
        // sum of the two orders.
        // Note: order_translation_table is well-formed and non-negative by
        // construction, see `RemovalTable::build`, so cannot return negative orders
        let ds_1_order = self.dsorders[DS_1_OUTLET as usize].min(self.max_ds_1_flow);
        let ds_2_order = self.dsorders[DS_2_OUTLET as usize];
        // Beneath zero_effluent_limit the table diverts nothing and the lookup would
        // return the order unchanged (or zero for a negative order, hence the max), so
        // skip it. Measured on 60 regulated breakout splitters: the lookup cost +10%
        // simulation time, this path +2%, and where the table does divert at regulated
        // flows the extra compare measured as no change (per ADR-0004 §6). A NaN order
        // fails the compare and takes the lookup, as before.
        let through_table = if ds_1_order <= self.zero_effluent_limit {
            ds_1_order.max(0.0)
        } else {
            self.order_translation_table.interpolate_or_extrapolate(ds_1_order)
        };
        self.usorders = through_table.max(ds_1_order + ds_2_order);

        // Record downstream orders
        if let Some(idx) = self.recorder_idx_ds_1_order {
            data_cache.add_value_at_index(idx, self.dsorders[DS_1_OUTLET as usize]);
        }
        if let Some(idx) = self.recorder_idx_ds_2_order {
            data_cache.add_value_at_index(idx, self.dsorders[DS_2_OUTLET as usize]);
        }
        if let Some(idx) = self.recorder_idx_ds_2_order_due {
            data_cache.add_value_at_index(idx, self.ds_2_order_due);
        }
    }

    fn run_flow_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record results
        if let Some(idx) = self.recorder_idx_usflow {
            data_cache.add_value_at_index(idx, self.usflow);
        }

        // Determine effluent flow. Use interpolate_or_extrapolate so that inflows
        // beyond the table domain extend the last segment rather than returning NaN
        // (NaN would slip through .min, sending the entire flow down ds_2). The
        // .min(usflow) guards over-extraction, and max(self.ds_2_order_due) serves a
        // secondary purpose ensuring that ds_2_flow >= 0.
        // We made a deliberate decision that effluent orders (ds_2 orders) get
        // priority over main channel orders (ds_1 orders); this is in line with the
        // first-in-best-dressed principle followed elsewhere in the ordering system.
        //
        // Beneath zero_effluent_limit the table flow is zero, so skip the lookup: a
        // binary search, four bounds-checked reads and a division, every step, to
        // arrive at zero. That covers a splitter with no table at all, and a breakout
        // running beneath its threshold. Measured on 60 splitters per ADR-0004 §3.4:
        // -37% simulation time with no table, -26% for a breakout beneath its
        // threshold, and no change where the table always diverts. A NaN inflow fails
        // the compare and takes the lookup, as before.
        let table_flow = if self.usflow <= self.zero_effluent_limit {
            0.0
        } else {
            self.flow_table.interpolate_or_extrapolate(0, 1, self.usflow)
        };
        self.ds_2_flow = table_flow.max(self.ds_2_order_due).min(self.usflow);
        self.ds_1_flow = self.usflow - self.ds_2_flow;

        // Mass balance and total dsflow. With a link on ds_2 the effluent goes down it:
        // nothing is lost here, and the total down the outlets is what arrived. Without
        // one there is no ds_2, and the effluent leaves the model here (ADR-0026 §3, §4).
        // Record results
        if let Some(idx) = self.recorder_idx_dsflow {
            data_cache.add_value_at_index(idx, if self.ds_2_linked { self.usflow } else { self.ds_1_flow });
        }
        if let Some(idx) = self.recorder_idx_ds_1 {
            data_cache.add_value_at_index(idx, self.ds_1_flow);
        }
        if self.accounts_for_effluent {
            self.account_for_effluent(data_cache);
        }

        // Reset upstream inflow for next timestep
        self.usflow = 0.0;
    }

    fn add_usflow(&mut self, flow: f64, _inlet: u8) {
        self.usflow += flow;
    }

    fn remove_dsflow(&mut self, outlet: u8) -> f64 {
        match outlet {
            DS_1_OUTLET => {
                let outflow = self.ds_1_flow;
                self.ds_1_flow = 0.0;
                outflow
            }
            DS_2_OUTLET => {
                let outflow = self.ds_2_flow;
                self.ds_2_flow = 0.0;
                outflow
            }
            _ => 0.0,
        }
    }

    #[inline(always)]
    fn remove_dsflow_primary(&mut self) -> f64 {
        std::mem::take(&mut self.ds_1_flow)
    }

    fn get_internal_mbal(&self) -> f64 {
        self.internal_mbal
    }

    fn dsorders_mut(&mut self) -> &mut [f64] {
        &mut self.dsorders
    }
}

// ============================================================================
// OptimisableComponent Implementation
// ============================================================================

/// The slope of each segment of the table is a parameter, `table_slope_<i>`
/// (ADR-0030). A value is written into `splitter_table`, the table as the modeller
/// wrote it, and the node picks it up when it next initialises.
impl OptimisableComponent for SplitterNode {
    fn set_param(&mut self, name: &str, value: f64) -> Result<(), String> {
        removal_table::set_slope_param(&mut self.splitter_table, name, value, &self.name)
    }

    fn get_param(&self, name: &str) -> Result<f64, String> {
        removal_table::get_slope_param(&self.splitter_table, name, &self.name)
    }

    fn list_params(&self) -> Vec<String> {
        removal_table::slope_param_names(&self.splitter_table)
    }

    /// Setting one slope moves every row after its segment, which is where the
    /// later slopes are read from.
    fn params_stored_together(&self) -> Vec<String> {
        removal_table::slope_param_names(&self.splitter_table)
    }
}
