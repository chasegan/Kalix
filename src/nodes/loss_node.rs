use super::{recorder, single_outlet_node_impls, Node};
use crate::numerical::opt::optimisable_component::OptimisableComponent;
use crate::numerical::removal_table::{self, RemovalTable, Wording};
use crate::numerical::table::Table;
use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::misc::location::Location;
use crate::model_inputs::DynamicInput;
use crate::numerical::table_discontinuous::TableDiscontinuous;

const MAX_DS_LINKS: usize = 1;
const WORDING: Wording = Wording { table: "loss", removed: "loss", passing: "outflow" };

#[derive(Default, Clone)]
pub struct LossNode {
    pub name: String,
    pub location: Location,
    pub internal_mbal: f64,
    pub loss_table: Table,  // As the modeller wrote it, and optional. Columns: Inflow ML, Loss ML
    flow_table: Table,      // The table the node runs on, built from loss_table in initialise().
    pub order_translation_table: TableDiscontinuous, // Required ds_1 flow -> smallest inflow that delivers it past the table. Built in initialise().
    pub loss_rate: DynamicInput,

    // Internal state only
    usflow: f64,
    dsflow_primary: f64,
    loss: f64,
    loss_rate_value: f64,

    // Orders
    pub dsorders: [f64; MAX_DS_LINKS],
    pub usorders: f64,

    // Up to this inflow the table loses nothing, so both phases skip their lookup
    // beneath it. Set in initialise().
    // Keep this declared away from `usflow`, and measure if these fields move. The
    // flow phase reads both. Declared between mbal (now internal_mbal) and usflow it landed beside
    // usflow, the compiler fetched the two with one paired load (ldp), and a model
    // that never skips ran 24% slower than with no skip at all; a fields-only build
    // was flat, so it was not the size. Declared here they load separately (two ldr)
    // and that model is flat. Why is not established: the builds differ only in
    // field offsets, and the same 10 ms reappeared on the skip path. Per ADR-0004 §3.4.
    zero_loss_limit: f64,

    // Recorders
    recorder_idx_usflow: Option<usize>,
    recorder_idx_dsflow: Option<usize>,
    recorder_idx_ds_1: Option<usize>,
    recorder_idx_ds_1_order: Option<usize>,
    recorder_idx_loss: Option<usize>,
    recorder_idx_loss_rate: Option<usize>,
}

impl LossNode {

    /// Base constructor
    pub fn new() -> Self {
        Self {
            name: "".to_string(),
            ..Default::default()
        }
    }
}

impl Node for LossNode {
    single_outlet_node_impls!();

    fn initialise(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) -> Result<(), String> {
        // Initialize only internal state
        self.internal_mbal = 0.0;
        self.usflow = 0.0;
        self.dsflow_primary = 0.0;
        self.loss = 0.0;
        // NaN, not zero: with no loss_rate expression there is no rate value, and a
        // recorded all-NaN series says so honestly.
        self.loss_rate_value = f64::NAN;

        // The node runs on a working copy of the table, so that loss_table stays as
        // the modeller wrote it and a model saved after a run does not gain rows
        // nobody wrote. RemovalTable checks the table and says what it means for
        // orders, for this node and for the splitter alike (ADR-0029).
        //
        // Many loss tables lose nothing until the inflow passes some threshold, and a
        // node with no table loses nothing at all. Up to zero_loss_limit the table
        // loss is zero and the order translation is the identity, so both phases skip
        // their lookup beneath it.
        let built = RemovalTable::build(&self.loss_table, &self.name, &WORDING)?;
        self.flow_table = built.flow_table;
        self.order_translation_table = built.order_translation;
        self.zero_loss_limit = built.zero_removal_limit;

        // Initialize result recorders
        self.recorder_idx_usflow = recorder(data_cache, &self.name, "usflow");
        self.recorder_idx_dsflow = recorder(data_cache, &self.name, "dsflow");
        self.recorder_idx_ds_1 = recorder(data_cache, &self.name, "ds_1");
        self.recorder_idx_ds_1_order = recorder(data_cache, &self.name, "ds_1_order");
        self.recorder_idx_loss = recorder(data_cache, &self.name, "loss");
        self.recorder_idx_loss_rate = recorder(data_cache, &self.name, "loss_rate");

        // Return
        Ok(())
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn run_order_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record downstream orders
        if let Some(idx) = self.recorder_idx_ds_1_order {
            data_cache.add_value_at_index(idx, self.dsorders[0]);
        }

        // Calculate usorders 
        // Note: order_translation_table is well-formed and non-negative by
        // construction, see `RemovalTable::build`, so cannot return negative orders
        //
        // Beneath zero_loss_limit the table loses nothing and the lookup would return
        // the order unchanged (or zero for a negative order, hence the max), so skip
        // it. Measured on 60 regulated loss nodes: -8.4% simulation time with orders
        // beneath the threshold, -0.4% where the table always loses (per ADR-0004 §6).
        // A NaN order fails the compare and takes the lookup, as before.
        let ds_order = self.dsorders[0];
        self.usorders = if ds_order <= self.zero_loss_limit {
            ds_order.max(0.0)
        } else {
            self.order_translation_table.interpolate_or_extrapolate(ds_order)
        };
    }

    fn run_flow_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record results
        if let Some(idx) = self.recorder_idx_usflow {
            data_cache.add_value_at_index(idx, self.usflow);
        }

        // Calculate the attempted loss: the loss_rate expression when one is set,
        // else the loss table (inflow rate -> loss rate). Either way the loss
        // actually taken is clamped to [0, usflow] below.
        let attempted_loss = match self.loss_rate {
            // Beneath zero_loss_limit the table loss is zero, so skip the lookup (a
            // binary search, four bounds-checked reads and a division). A NaN inflow
            // fails the compare and takes the lookup, as before.
            DynamicInput::None { .. } => if self.usflow <= self.zero_loss_limit {
                0.0
            } else {
                self.flow_table.interpolate_or_extrapolate(0, 1, self.usflow)
            },
            _ => {
                self.loss_rate_value = self.loss_rate.get_value(data_cache);
                self.loss_rate_value
            }
        };
        self.loss = attempted_loss.max(0f64).min(self.usflow);

        // Remaining flow after loss goes to ds_1
        self.dsflow_primary = self.usflow - self.loss;

        // Update mass balance
        self.internal_mbal -= self.loss;

        // Record results
        if let Some(idx) = self.recorder_idx_dsflow {
            data_cache.add_value_at_index(idx, self.dsflow_primary);
        }
        if let Some(idx) = self.recorder_idx_ds_1 {
            data_cache.add_value_at_index(idx, self.dsflow_primary);
        }
        if let Some(idx) = self.recorder_idx_loss {
            data_cache.add_value_at_index(idx, self.loss);
        }
        if let Some(idx) = self.recorder_idx_loss_rate {
            // The raw expression value (pre-clamp), like the user nodes'
            // pump/flow_threshold recorders; all-NaN when no loss_rate is set.
            data_cache.add_value_at_index(idx, self.loss_rate_value);
        }

        // Reset upstream inflow for next timestep
        self.usflow = 0.0;
    }




}

// ============================================================================
// OptimisableComponent Implementation
// ============================================================================

/// The slope of each segment of the table is a parameter, `table_slope_<i>`
/// (ADR-0030). A value is written into `loss_table`, the table as the modeller
/// wrote it, and the node picks it up when it next initialises.
impl OptimisableComponent for LossNode {
    fn set_param(&mut self, name: &str, value: f64) -> Result<(), String> {
        removal_table::set_slope_param(&mut self.loss_table, name, value, &self.name)
    }

    fn get_param(&self, name: &str) -> Result<f64, String> {
        removal_table::get_slope_param(&self.loss_table, name, &self.name)
    }

    fn list_params(&self) -> Vec<String> {
        removal_table::slope_param_names(&self.loss_table)
    }

    /// Setting one slope moves every row after its segment, which is where the
    /// later slopes are read from.
    fn params_stored_together(&self) -> Vec<String> {
        removal_table::slope_param_names(&self.loss_table)
    }
}
