use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::hydrology::allocation_systems::ras::RasSystem;
use crate::io::csv_io::write_ts;
use crate::io::custom_ini_parser::IniDocument;
use crate::io::error::KalixIoError;
use crate::io::result_stream::ResultStream;
use crate::io::{oldpixie, pixie};
use crate::misc::configuration::Configuration;
use crate::misc::simulation_context::{
    clear_context, clear_context_item, format_simulation_error, set_context_node,
    set_context_phase, set_context_ras_section, set_context_var_block, ContextItem, SimPhase,
};
use crate::model_inputs::DynamicInput;
use crate::nodes::node_enum::MAX_OUTLETS;
use crate::nodes::{Link, Node, NodeEnum};
use crate::ordering::simple_nodewise_ordering::SimpleNodewiseOrderingSystem;
use crate::tid::utils::{time_of_day_string, u64_to_date_string_for_step_size, u64_to_iso_datetime_string};
use crate::timeseries::{same_phase, Timeseries};
use crate::timeseries_input::{SourceOrigin, TimeseriesInput, TimeseriesInputDefinition};
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet};
use std::fs::canonicalize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

/// One entry in the model's interleaved execution layout: nodes and var
/// blocks run in definition order, exactly as the file reads.
#[derive(Debug, Clone, Copy)]
pub enum ExecItem {
    Node(usize),
    VarBlock(usize),
}

/// One node's turn in the flow phase: the node to run, and where its
/// transfers end in `Model::transfers`. They begin where the previous node's
/// ended, so the flow phase walks both lists forward once per step.
#[derive(Debug, Clone, Copy)]
pub struct FlowStep {
    pub node: u32,
    pub transfers_end: u32,
}

/// One link, as the flow phase needs it: move the water at `from_outlet` of
/// the node that has just run to `to_node`. Laid out in execution order.
#[derive(Debug, Clone, Copy)]
pub struct Transfer {
    pub to_node: u32,
    pub from_outlet: u8,
    pub to_inlet: u8,
}

/// A node whose ds_1 has no link. Water the node puts there leaves the model,
/// and `volume` is how much has done so this run [ML]. The mass balance report
/// takes it off the node's own figure. Only ds_1 can be one: ds_2 and above
/// exist only where they have a link (ADR-0026 §2).
#[derive(Debug, Clone, Copy)]
pub struct Outfall {
    pub volume: f64,
    pub node: u32,
}

/// One entry in the flow phase of a model with flow-phase var blocks: the
/// nodes of `execution_order` with the var blocks at their file positions.
#[derive(Debug, Clone, Copy)]
pub enum FlowExecItem {
    Node(FlowStep),
    VarBlock(usize),
}

/// One entry in the ras slot at the top of the timestep: ras-phase var
/// blocks and [ras.*] sections, interleaved in file order — what you read
/// is what runs, within the slot exactly as within the flow pass.
#[derive(Debug, Clone, Copy)]
pub enum RasSlotItem {
    VarBlock(usize),
    Ras(usize),
}

/// One `key = expression` line of a `[var.*]` section.
#[derive(Debug, Clone)]
pub struct VarDef {
    /// Bare key name as written (for serialization).
    pub key: String,
    /// The `var.<block>.<key>` series this definition writes each step.
    pub series_idx: usize,
    pub input: DynamicInput,
    /// Expression text as written (for serialization).
    pub original: String,
}

/// When a var block evaluates within the timestep (the `phase` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VarPhase {
    /// Top of the step, before the [ras.*] sections run — the assessment
    /// slot, so the day's policy reads today's value bare. Ras-phase blocks
    /// must appear before the first node section (validated at load): the
    /// file then reads exactly as the timestep runs.
    Ras,
    /// At the block's file position among the nodes, in the flow pass (the
    /// default).
    #[default]
    Flow,
    /// At the block's file position in the order phase, which walks the file
    /// bottom-up: below-block nodes' order results are read bare, nodes above
    /// read the block bare.
    Order,
}

/// A `[var.<name>]` section: published calculations, evaluated top to bottom
/// at the block's file position in the flow phase — or, with `phase = ras`,
/// in the assessment slot at the top of the step — each written to its own
/// data-cache series — so vars are readable anywhere, offset-addressable,
/// and recordable like any node output (structured_expressions_design.md §9).
/// With `phase = order` it runs at its file position in the order phase.
#[derive(Debug, Clone)]
pub struct VarBlock {
    /// Section name minus the `var.` prefix.
    pub name: String,
    pub defs: Vec<VarDef>,
    pub phase: VarPhase,
    /// The `phase` key exactly as written, if present (round-trip fidelity).
    pub phase_explicit: Option<String>,
}

#[derive(Default, Clone)]
pub struct Model {
    // ---- Hot path: read or written every timestep during run_timestep() ----
    /// Hot path: all phases, read in run_timestep().
    ///
    /// Populated: constructed empty (`Configuration::new()`) at `Model::new()`.
    /// Parsing fills in `specified_sim_start_timestamp`/`specified_sim_end_timestamp`
    /// from `[kalix]` if given; the effective `sim_stepsize`/`sim_start_timestamp`/
    /// `sim_end_timestamp`/`sim_nsteps` are only computed later, by `configure()`'s
    /// `auto_determine_simulation_period()`.
    pub configuration: Configuration,

    /// Hot path: all phases, read/written in run_timestep().
    ///
    /// Populated: constructed empty at `Model::new()`. Output series are
    /// registered and node input references resolved during `configure()`
    /// (`configure_model_structure()`); `configure()` then loads and fills in
    /// input data, and per-step values are written during `run()`.
    pub data_cache: DataCache,

    /// Hot path: start/record, read in run_timestep().
    ///
    /// Populated: accounts/groups added while parsing `[account.*]` sections
    /// (or built programmatically); per-run state is (re)initialised by
    /// `initialize_network()` at the start of every `run()`.
    pub account_manager: AccountManager,

    /// Hot path: policy phase, read in run_timestep().
    /// Resource allocation systems ([ras.*] sections), in file order —
    /// execution order is declaration order, as for nodes and var blocks
    ///
    /// Populated: added while parsing `[ras.*]` sections; recorders are
    /// (re)initialised at the start of every `run()`.
    pub ras_systems: Vec<RasSystem>,

    /// Hot path: flow phase, read in run_timestep().
    ///
    /// Populated: during parsing or programmatic construction, via `add_node()`.
    pub nodes: Vec<NodeEnum>,

    /// Cold: read at load, when a field's crop slots are resolved to indices.
    /// The crops the model declares ([crop.*] sections), position-free like
    /// tables.
    pub crops: crate::hydrology::crop::CropRegistry,

    /// Hot path: flow phase, read in run_timestep().
    /// Var blocks ([var.*] sections): published calculations executed at their
    /// file position within the phase their `phase` key names (structured_expressions_design.md §9)
    ///
    /// Populated: during parsing or programmatic construction, via `add_var_block()`.
    pub var_blocks: Vec<VarBlock>,

    /// Read at setup by initialize_network(), and by the INI writer.
    /// Interleaved execution layout: nodes and var blocks in definition order.
    /// Built as sections are added (add_node / add_var_block), so file order
    /// IS execution order for var blocks exactly as it is for nodes
    /// (ADR-0005 §1 extended to calculations). The flow phase walks
    /// `flow_exec_items`, which is derived from this, or `execution_order`
    /// when no flow-phase var block is interleaved.
    ///
    /// Populated: alongside `nodes`/`var_blocks`, via `add_node()`/`add_var_block()`.
    pub exec_items: Vec<ExecItem>,

    /// Hot path: top of run_timestep().
    /// The ras slot: ras-phase var blocks and [ras.*] sections interleaved
    /// in file order (assessments read bare by anything below them; a
    /// section above an assessment cannot see it — loud unwritten-read).
    ///
    /// Populated: built by the INI reader in file order; rebuilt as
    /// vars-then-sections in `initialize_network()` if a programmatic
    /// construction left it out of step with the item counts.
    pub ras_slot: Vec<RasSlotItem>,

    /// Hot path: flow phase, read in run_timestep().
    /// `exec_items` minus the ras- and order-phase var blocks — what the flow pass
    /// actually interleaves. The plain node loop is used instead when this
    /// contains no var blocks (see `flow_has_var_blocks`).
    ///
    /// Populated: derived from `exec_items` and `execution_order` in
    /// `initialize_network()`.
    pub flow_exec_items: Vec<FlowExecItem>,

    /// Hot path: flow phase, read in run_timestep(). True when
    /// `flow_exec_items` interleaves at least one var block — the once-per-step
    /// choice between the plain node loop and the interleaved loop.
    ///
    /// Populated: derived in `initialize_network()`.
    pub flow_has_var_blocks: bool,

    /// Read at setup, and by the ordering system. The flow phase walks
    /// `transfers`, which is built from these.
    ///
    /// Populated: during parsing or programmatic construction, via `add_link()`.
    pub links: Vec<Link>,

    /// Hot path: flow phase, read in run_timestep().
    /// Every link as a `Transfer`, in execution order: all of the first
    /// node's, then all of the second's. `FlowStep::transfers_end` marks
    /// where each node's stop.
    ///
    /// Populated: computed by `check_execution_order()` with `execution_order`.
    pub transfers: Vec<Transfer>,

    /// Hot path: flow phase, swept once per step in run_timestep().
    /// The outlets that can hold water and have no link. Every such outlet
    /// is in `transfers` or here, unless its node is in `linkless_nodes`.
    /// Usually a handful, often none.
    ///
    /// Populated: computed by `check_execution_order()` with `transfers`,
    /// which also zeroes the volumes at the start of every run.
    pub outfalls: Vec<Outfall>,

    /// Read by the mass balance report. The nodes with no link in or out.
    /// Everything such a node puts at its outlets leaves the model there, so
    /// what it left is its own figure and its outlets are not swept.
    ///
    /// Populated: computed by `check_execution_order()` with `outfalls`.
    pub linkless_nodes: Vec<u32>,

    /// Read at setup: the flow phase's transfers are built from it.
    /// Adjacency list for O(1) link lookup.
    /// `outgoing_links[node_idx]` = vec of link indices
    ///
    /// Populated: an empty vec is pushed per node by `add_node()`; link
    /// indices are appended by `add_link()`.
    pub outgoing_links: Vec<Vec<usize>>,

    /// Hot path: ordering setup, read in initialize_network().
    /// Adjacency list for O(1) link lookup.
    /// `incoming_links[node_idx]` = vec of link indices
    ///
    /// Populated: an empty vec is pushed per node by `add_node()`; link
    /// indices are appended by `add_link()`.
    pub incoming_links: Vec<Vec<usize>>,

    /// Hot path: flow phase, read in run_timestep().
    /// Pre-computed execution order, rebuilt by check_execution_order() at
    /// initialize_network() time; walked every step when there are no var blocks.
    /// Each step names its node and where that node's `transfers` end.
    ///
    /// Populated: computed by `check_execution_order()`, called from both
    /// `configure()` and `initialize_network()` (start of every `run()`).
    pub execution_order: Vec<FlowStep>,
    /// Set by [`configure`](Self::configure) once the inputs are loaded and the
    /// period is fixed. The structural step alone (load, patch) does not set it:
    /// it fills the execution order, which is not the same thing.
    pub(crate) configured: bool,

    /// Hot path: order phase, read in run_timestep().
    ///
    /// Populated: initialised by `initialize_network()` at the start of every
    /// `run()`, once the execution order is resolved.
    pub simple_ordering_system: SimpleNodewiseOrderingSystem,

    // ---- Cold path: load/configure/serialize time only, not touched per-step ----
    /// Pre-run input sources ([data] entries), one per file/alias. Each source
    /// holds its own data columns (see TimeseriesInputDefinition). Folds together
    /// what used to be three loosely-coupled fields (the per-column data, the
    /// file paths, and the alias map).
    ///
    /// Populated: during parsing, via `load_input_data()`/`declare_alias()`;
    /// a declared alias's data may later be supplied in-memory via `set_input()`.
    pub input_sources: Vec<TimeseriesInputDefinition>,

    /// Requested recorders from ini document.
    ///
    /// Populated: during parsing, from the `[outputs]` section.
    pub outputs: Vec<String>,

    /// Working directory for resolving relative file paths
    /// - Set to model file's directory when loaded from INI file
    /// - Set to current working directory when created programmatically
    ///
    /// Populated: at construction/load time; fixed thereafter.
    pub working_directory: PathBuf,

    /// Fast node name lookup (keys are lowercase for case-insensitive matching).
    ///
    /// Populated: alongside `nodes`, via `add_node()`.
    pub node_lookup: FxHashMap<String, usize>, // node_lookup[node_name.to_lowercase()] = node index

    /// INI document for round-trip serialization.
    ///
    /// Populated: at load time, when parsed from an INI file/string; `None`
    /// for models built programmatically.
    pub ini_document: Option<IniDocument>,

    /// Canonical render of the model exactly as loaded, captured before any
    /// programmatic change. Comparing this against a canonical render at save
    /// time identifies which sections actually changed, so a formatting-
    /// preserving save can re-emit only those (state-diff). `None` for models
    /// built programmatically, where there is nothing to preserve.
    ///
    /// Populated: at load time, alongside `ini_document`.
    pub baseline_canonical: Option<IniDocument>,

    /// Cold: used between stretches of a run, when the data cache is full.
    /// Where the results go as the run goes, for a run that does not hold
    /// them all until it ends.
    ///
    /// Populated: by `stream_results_to()`, before `configure()`. `None` for
    /// every other run.
    streaming: Streaming,
}

/// The stream that a run writes its results to as it goes, and the data cache
/// index of each series it writes. A clone of a model does not take the
/// stream with it, because two runs cannot write one file. It is behind a
/// pointer so that `Model` stays the size it was (ADR-0028).
#[derive(Default)]
struct Streaming(Option<Box<(ResultStream, Vec<Option<usize>>)>>);

impl Clone for Streaming {
    fn clone(&self) -> Self {
        Streaming(None)
    }
}

/// Outcome of looking a named output up in the data cache, see
/// `Model::lookup_output_series`.
enum OutputLookup<'a> {
    Populated(&'a Timeseries),
    WrongLength(usize),
    NotFound,
}

/// Why `Model::get_output_series` could not return a requested output.
#[derive(Debug, thiserror::Error)]
pub enum OutputLookupError {
    /// The requested name is not listed in the model's `[outputs]`.
    #[error("Output {0} undeclared in model [outputs]")]
    Undeclared(String),
    /// Declared, but no series is registered under that name at all.
    #[error("Output {0} not found")]
    NotFound(String),
    /// Declared and registered, but empty — nothing ever recorded to it.
    /// Reached when `[outputs]` names something no component produces, so the
    /// message points at the declaration rather than at the empty series.
    #[error(
        "Output {0} is declared in [outputs] but nothing recorded it \
         -- check the name matches a series the model actually produces"
    )]
    Unpopulated(String),
    /// Populated, but not `sim_nsteps` long. Unlike the variants above this
    /// is not a naming problem: reaching it after a successful run means a
    /// recorder wrote a different number of steps than the run took.
    #[error(
        "Output series {name} found but wrong length, length {actual} but expected {expected}"
    )]
    WrongLength {
        name: String,
        actual: usize,
        expected: usize,
    },
    /// The run wrote its results as it went and holds none.
    #[error("{0}")]
    Streamed(String),
}

/// Whether two input paths name one file: the same text, or the same file on
/// disk (`x.csv` and its absolute path, or `X.CSV` where names ignore case)
fn same_file(a: &str, b: &str) -> bool {
    a == b || matches!((canonicalize(a), canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

impl Model {
    pub fn new() -> Model {
        Model {
            configuration: Configuration::new(),
            input_sources: vec![],
            outputs: vec![],
            working_directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            ..Default::default()
        }
    }

    /// Clone for repeated re-runs (optimiser workers): everything the
    /// simulation needs, nothing it doesn't. The round-trip INI documents are
    /// never cloned (they exist only for saving), and the raw input files are
    /// skipped when the model is already configured - their data lives in the
    /// data_cache by then.
    pub fn clone_for_run(&self) -> Model {
        Model {
            configuration: self.configuration.clone(),
            input_sources: if self.configured {
                vec![]
            } else {
                self.input_sources.clone()
            },
            outputs: self.outputs.clone(),
            account_manager: self.account_manager.clone(),
            ras_systems: self.ras_systems.clone(),
            data_cache: self.data_cache.clone(),
            working_directory: self.working_directory.clone(),
            crops: self.crops.clone(),
            nodes: self.nodes.clone(),
            var_blocks: self.var_blocks.clone(),
            exec_items: self.exec_items.clone(),
            ras_slot: self.ras_slot.clone(),
            flow_exec_items: self.flow_exec_items.clone(),
            flow_has_var_blocks: self.flow_has_var_blocks,
            links: self.links.clone(),
            transfers: self.transfers.clone(),
            outfalls: self.outfalls.clone(),
            linkless_nodes: self.linkless_nodes.clone(),
            outgoing_links: self.outgoing_links.clone(),
            incoming_links: self.incoming_links.clone(),
            execution_order: self.execution_order.clone(),
            configured: self.configured,
            simple_ordering_system: self.simple_ordering_system.clone(),
            node_lookup: self.node_lookup.clone(),
            ini_document: None,
            baseline_canonical: None,
            streaming: Streaming(None),
        }
    }

    /// Clone for an independent model and definition, everything post-parse,
    /// ready to configure and run.
    pub fn clone_for_new_model(&self) -> Model {
        Model {
            configuration: self.configuration.clone(),
            input_sources: self.input_sources.clone(),
            outputs: self.outputs.clone(),
            account_manager: self.account_manager.clone(),
            ras_systems: self.ras_systems.clone(),
            data_cache: self.data_cache.clone(),
            working_directory: self.working_directory.clone(),
            crops: self.crops.clone(),
            nodes: self.nodes.clone(),
            var_blocks: self.var_blocks.clone(),
            exec_items: self.exec_items.clone(),
            ras_slot: self.ras_slot.clone(),
            flow_exec_items: vec![],
            flow_has_var_blocks: self.flow_has_var_blocks,
            links: self.links.clone(),
            // The lists built at setup (flow_exec_items above, transfers, and
            // execution_order below) are left empty: initialize_network()
            // rebuilds them before any run.
            // The outfalls are the exception. They are kept, because the
            // nodes above are copied with their own mass balance figures,
            // and a report needs both.
            transfers: vec![],
            outfalls: self.outfalls.clone(),
            linkless_nodes: self.linkless_nodes.clone(),
            outgoing_links: self.outgoing_links.clone(),
            incoming_links: self.incoming_links.clone(),
            execution_order: vec![],
            configured: false,
            simple_ordering_system: SimpleNodewiseOrderingSystem::new(),
            node_lookup: self.node_lookup.clone(),
            ini_document: self.ini_document.clone(),
            baseline_canonical: self.baseline_canonical.clone(),
            streaming: Streaming(None),
        }
    }

    /// Adds a node to the model and returns its index
    pub fn add_node(&mut self, node: NodeEnum) -> usize {
        let idx = self.nodes.len();
        let name = node.get_name().to_string();

        self.nodes.push(node);
        self.outgoing_links.push(Vec::new());
        self.incoming_links.push(Vec::new());
        self.node_lookup.insert(name.to_lowercase(), idx);
        self.exec_items.push(ExecItem::Node(idx));

        idx
    }

    /// Adds a var block at the current position in the execution layout —
    /// definition order is execution order for calculations too.
    pub fn add_var_block(&mut self, block: VarBlock) -> usize {
        let idx = self.var_blocks.len();
        self.var_blocks.push(block);
        self.exec_items.push(ExecItem::VarBlock(idx));
        idx
    }

    /// Adds a link between two nodes
    pub fn add_link(
        &mut self,
        from_node: usize,
        to_node: usize,
        from_outlet: u8,
        to_inlet: u8,
    ) -> usize {
        let link_idx = self.links.len();
        let link = Link::new(from_node, to_node, from_outlet, to_inlet);

        self.links.push(link);
        self.outgoing_links[from_node].push(link_idx);
        self.incoming_links[to_node].push(link_idx);

        link_idx
    }

    /// Gets a node index by name (case-insensitive)
    pub fn get_node_idx(&self, name: &str) -> Option<usize> {
        self.node_lookup.get(&name.to_lowercase()).copied()
    }

    /// The structural half of [`configure`](Self::configure): register output
    /// series and initialise nodes (link wiring, data-reference resolution) --
    /// every check that needs no input *data*. Split out so `load`/`patch` can
    /// validate a model's shape without requiring its `[data]` to be supplied
    /// yet (e.g. a bare declaration awaiting `set_input()`). `configure()` runs
    /// this first, then the data-dependent steps that only `run()` needs.
    fn configure_model_structure(&mut self) -> Result<(), String> {
        //1) Define output series
        for series_name in self.outputs.iter() {
            let idx = self.data_cache.get_or_add_new_series(series_name, false);

            //If the series was already registered in the data_cache by another part of the model, its
            //name may have different casing (upper/lower/mixed). Here we update the name to ensure
            //that when it is written to the output file, its appears with the same casing as the
            //user specified in the outputs section.
            self.data_cache.update_series_name(idx, series_name);
        }

        //2) Nodes ask data_cache for idx of relevant data series for input
        self.initialize_nodes()?;

        //   Every node.* / var.* series an expression reads must now have a
        //   writer, since nodes claimed theirs in initialise.
        self.validate_computed_references()?;

        //   An expression's const.* reference registers the constant; only
        //   [const] assigns it. The optimiser sets the value of a declared
        //   constant; it does not stand in for the declaration.
        self.data_cache.constants.assert_all_constants_have_assigned_values()?;

        //3) Validate link ordering (structural only, no input data required).
        //   Also re-checked in initialize_network() before every run(), since
        //   that call additionally resets per-run node/ordering state -- but
        //   without it here, structural link errors were invisible to callers
        //   that only ever reach configure_model_structure() (e.g. via
        //   validate_model_structure(), used by the Python API's
        //   from_file/from_model_string) and never call run().
        self.check_execution_order()?;

        Ok(())
    }

    /// Every `node.*` / `var.*` series read by an expression must be written by
    /// a node recorder or var block. Without this a reference to a missing
    /// node, output or var reads its lag default for the whole run, or panics
    /// as "computed later in the timestep" (#442). `acc.*` / `ras.*` references
    /// are checked at load, in the reader.
    fn validate_computed_references(&self) -> Result<(), String> {
        let cache = &self.data_cache;
        for idx in 0..cache.series_count() {
            if !cache.referenced_by_expression[idx] || cache.has_writer[idx] {
                continue;
            }
            let name = &cache.series_name[idx];
            let name_lower = name.to_lowercase();
            if let Some(rest) = name_lower.strip_prefix("node.") {
                let Some((node_name, output)) = rest.split_once('.') else {
                    return Err(format!(
                        "Invalid node reference '{}': expected 'node.<name>.<output>'.", name));
                };
                return Err(match self.get_node_idx(node_name) {
                    None => format!(
                        "Unknown node '{}' in reference '{}'. Nodes are declared in [node.*] sections.",
                        node_name, name),
                    Some(i) => format!(
                        "Node '{}' has no output '{}' (in reference '{}').{}",
                        self.nodes[i].get_name(), output, name, self.missing_outlet_hint(i, output)),
                });
            }
            if name_lower.starts_with("var.") {
                return Err(format!(
                    "Unknown var '{}'. Vars are declared in [var.*] sections.", name));
            }
        }
        Ok(())
    }

    /// What to add to "has no output" where the cause is that the outlet has no link: the
    /// output is one of ds_2 to ds_4, the node is of a type that has such outlets, and this
    /// one has no link (ADR-0026 §2). Empty otherwise.
    fn missing_outlet_hint(&self, node_idx: usize, output: &str) -> String {
        let outlet: u8 = match output.get(..4) {
            Some("ds_2") => 1,
            Some("ds_3") => 2,
            Some("ds_4") => 3,
            _ => return String::new(),
        };
        if !(output.len() == 4 || output[4..].starts_with('_')) {
            return String::new();
        }
        let has_such_outlets = matches!(self.nodes[node_idx],
            NodeEnum::SplitterNode(_) | NodeEnum::StorageNode(_) | NodeEnum::FieldNode(_) |
            NodeEnum::RegulatedUserNode(_) | NodeEnum::UnregulatedUserNode(_));
        let linked = self.outgoing_links[node_idx].iter().any(|&link_idx| self.links[link_idx].from_outlet == outlet);
        if !has_such_outlets || linked {
            return String::new();
        }
        let outlet = &output[..4];
        format!(" An outlet above ds_1 exists only where it has a link, such as '{outlet} = some_node'. \
                 Link it to a blackhole to keep its results without changing where the water goes.")
    }

    /// A sentence saying what a `data.*` reference that matched nothing could have named, for
    /// the form it takes: the column names of the input it names, or how many columns there are,
    /// or the two forms when it uses neither, or else the inputs there are. Long lists are cut short.
    fn unknown_reference_hint(&self, reference: &str) -> String {
        const SHOWN: usize = 20;
        fn list(names: Vec<String>) -> String {
            let more = names.len().saturating_sub(SHOWN);
            let shown = names.into_iter().take(SHOWN).collect::<Vec<_>>().join(", ");
            if more > 0 { format!("{shown} and {more} more") } else { shown }
        }
        let mut parts = reference.split('.').skip(1);
        let source = parts.next().unwrap_or("");
        let form = parts.next().unwrap_or("");
        let mut columns: Vec<String> = Vec::new();
        let mut count = 0;
        for ts in self.input_columns() {
            if ts.source_name == source || ts.alias.as_deref() == Some(source) {
                count = count.max(ts.col_index);
                let column = ts.full_colname_path.rsplit('.').next().unwrap_or("").to_string();
                if !columns.contains(&column) {
                    columns.push(column);
                }
            }
        }
        if !columns.is_empty() {
            return match form {
                "by_name" => format!(" The columns of '{}' are {}.", source, list(columns)),
                "by_index" if count == 1 => format!(" '{}' has 1 column.", source),
                "by_index" => format!(" '{}' has {} columns.", source, count),
                _ => format!(" A column is referred to as data.{source}.by_name.<name> or data.{source}.by_index.<number>."),
            };
        }
        let mut inputs: Vec<String> = Vec::new();
        for definition in &self.input_sources {
            let name = match definition {
                TimeseriesInputDefinition::Declaration { alias } => Some(alias.to_lowercase()),
                _ => definition.columns().first().map(|ts| ts.alias.clone().unwrap_or_else(|| ts.source_name.clone())),
            };
            if let Some(name) = name.filter(|n| !inputs.contains(n)) {
                inputs.push(name);
            }
        }
        if inputs.is_empty() {
            " The model has no inputs.".to_string()
        } else {
            format!(" There is no input '{}'. The inputs are {}.", source, list(inputs))
        }
    }

    /// Every `data.*` series must resolve to an actual input column. Internal
    /// building block for `configure()` and `validate_model_structure()`,
    /// which need different tolerance for aliases still awaiting `set_input()`:
    ///
    /// - `allow_pending_declarations = false` (used by `configure()`, after its
    ///   own "declared but not supplied" check has already rejected any input
    ///   that's still unfilled): a reference into an open declaration is an
    ///   error, same as any other unresolved reference.
    /// - `allow_pending_declarations = true` (used by `validate_model_structure()`,
    ///   which runs at load/patch time, before `set_input()` gets a chance to
    ///   run): a reference into a still-open declared-but-unsupplied alias is
    ///   skipped rather than reported as unknown -- it isn't a typo, just pending.
    fn validate_data_references(&self, allow_pending_declarations: bool) -> Result<(), String> {
        let pending_aliases: HashSet<String> = if allow_pending_declarations {
            self.input_sources
                .iter()
                .filter_map(|s| match s {
                    TimeseriesInputDefinition::Declaration { alias } => Some(alias.to_lowercase()),
                    _ => None,
                })
                .collect()
        } else {
            HashSet::new()
        };

        for idx in 0..self.data_cache.series_count() {
            let name = &self.data_cache.series_name[idx];
            let name_lower = name.to_lowercase();
            if name_lower.starts_with("data.") {
                // segment 1 of "data.<alias>.<...>" is the alias/source name
                if let Some(alias) = name_lower.split('.').nth(1) {
                    if pending_aliases.contains(alias) {
                        continue;
                    }
                }
                // A reference must name exactly one column: names are compared
                // ignoring case, with other characters read as '_', so two
                // headers (or two files) can fold to the same name.
                let matches: Vec<&TimeseriesInput> = self.input_columns()
                    .filter(|ts| name_lower == ts.full_colindex_path
                        || name_lower == ts.full_colname_path
                        || ts.alias_colname_path.as_deref() == Some(name_lower.as_str())
                        || ts.alias_colindex_path.as_deref() == Some(name_lower.as_str()))
                    .collect();
                let Some(a) = matches.first() else {
                    return Err(format!(
                        "Data reference '{}' was not found in any input file. Check for typos in your model file.{}",
                        name, self.unknown_reference_hint(&name_lower)
                    ));
                };
                // A file listed twice offers each column twice: one column, not two
                if let Some(b) = matches.iter().find(|b| b.col_index != a.col_index || !same_file(&a.source_path, &b.source_path)) {
                    return Err(format!(
                        "Data reference '{}' is ambiguous: it matches column '{}' in '{}' and column '{}' in '{}'. Column and file names are compared ignoring case, with other characters read as '_'.",
                        name, a.col_name, a.source_path, b.col_name, b.source_path
                    ));
                }
            }
        }
        Ok(())
    }

    /// Model configuration needs to be done once, after loading the model, but not for every run.
    /// May be used to validate a model.
    pub fn configure(&mut self) -> Result<(), String> {
        //TASKS
        //1) Define output series
        //2) Nodes ask data_cache for idx of relevant data series for input
        //   (both delegated to configure_model_structure)
        self.configure_model_structure()?;

        //2b) Reject any input that was declared but never supplied. Nothing in
        //   the engine can supply a bare declaration, so an empty-valued
        //   [data] entry is a configure-time error rather than a downstream
        //   reference-resolution failure. Deferred until here (not part of the
        //   structural step) so load/patch can accept a not-yet-supplied
        //   declaration that set_input() will fill before run().
        let undeclared: Vec<&str> = self
            .input_sources
            .iter()
            .filter_map(|s| match s {
                TimeseriesInputDefinition::Declaration { alias } => Some(alias.as_str()),
                _ => None,
            })
            .collect();
        if !undeclared.is_empty() {
            return Err(format!(
                "Input '{}' declared but not supplied",
                undeclared.join("', '")
            ));
        }

        //2c) Reject inputs with no timestep: no rows, one row, or a step of 0.
        //   Steps 4 and 6 divide by the step, so this must come first.
        for source in &self.input_sources {
            source.check_has_timestep()?;
        }

        //3) Read the input data from file
        // TODO: Here is where we would load data IF we wanted to read only the stuff that was required.
        //       E.g. if we were doing reload on run with a subset of the data, or

        //4) Determine simulation period
        //5) Supports sim period specified by user (done in the same step)
        self.auto_determine_simulation_period()?;

        //5b) A model that was configured to hold part of the run at a time
        //   goes back to whole series while its inputs are loaded.
        self.data_cache.hold_the_whole_run();

        //6) Load input data into the data_cache, properly aligned with simulation period.
        //   Iterate the input_sources field directly (source -> column) rather than
        //   the input_columns() helper: the inner fill takes &mut self.data_cache, and
        //   the disjoint-field borrow only holds when input_sources is borrowed as a
        //   direct field access.
        for source in &self.input_sources {
            for col in source.columns() {
                let input_ts = &col.timeseries;

                // Validate that input step size matches simulation step size. Name the
                // input by its data reference: two files can share a column header.
                if input_ts.step_size != self.configuration.sim_stepsize {
                    return Err(format!(
                        "Input '{}' has a timestep of {}s but the simulation runs at {}s. \
                         All inputs must share the same timestep.",
                        col.alias_colname_path.as_deref().unwrap_or(&col.full_colname_path),
                        input_ts.step_size, self.configuration.sim_stepsize
                    ));
                }

                // Calculate how many timesteps we need for the simulation
                let sim_steps = 1
                    + ((self.configuration.sim_end_timestamp
                        - self.configuration.sim_start_timestamp)
                        / self.configuration.sim_stepsize) as usize;

                //Fill any data that might be using the column name as a reference
                //Fill any data that might be using the column number as a reference
                //Also fill alias paths if they exist
                let mut paths_to_fill = vec![
                    col.full_colname_path.clone(),
                    col.full_colindex_path.clone(),
                ];
                if let Some(alias_colname) = &col.alias_colname_path {
                    paths_to_fill.push(alias_colname.clone());
                }
                if let Some(alias_colindex) = &col.alias_colindex_path {
                    paths_to_fill.push(alias_colindex.clone());
                }
                for full_path in paths_to_fill {
                    if let Some(idx) = self.data_cache.get_series_idx(&*full_path, false) {
                        // Inputs out of step with the simulation are rejected; the lookup below would shift them.
                        if !same_phase(input_ts.start_timestamp, self.configuration.sim_start_timestamp,
                                       self.configuration.sim_stepsize) {
                            return Err(format!(
                                "Input '{}' is out of step with the simulation: {} against {}. \
                                 All inputs must share the same time of day.",
                                full_path, time_of_day_string(input_ts.start_timestamp),
                                time_of_day_string(self.configuration.sim_start_timestamp)
                            ));
                        }
                        // For each simulation timestep, find corresponding input value
                        let mut values = Vec::with_capacity(sim_steps);
                        for step in 0..sim_steps {
                            let sim_timestamp = self.configuration.sim_start_timestamp
                                + (step as u64 * self.configuration.sim_stepsize);

                            // Find value at this timestamp in input data
                            let value = if sim_timestamp >= input_ts.start_timestamp {
                                let steps_from_input_start =
                                    (sim_timestamp - input_ts.start_timestamp) / input_ts.step_size;
                                let input_idx = steps_from_input_start as usize;

                                if input_idx < input_ts.values.len() {
                                    input_ts.values[input_idx]
                                } else {
                                    f64::NAN // Beyond input data range
                                }
                            } else {
                                f64::NAN // Before input data starts
                            };

                            values.push(value);
                        }
                        self.data_cache.set_series_values(
                            idx,
                            self.configuration.sim_start_timestamp,
                            self.configuration.sim_stepsize,
                            values,
                        );
                    }
                }
            }
        }
        self.data_cache.set_start_and_stepsize(
            self.configuration.sim_start_timestamp,
            self.configuration.sim_stepsize,
        );

        // Reserve capacity in every cache series for the whole simulation, so
        // per-step recording never reallocates. Capacity only: series lengths
        // remain the computed-this-far watermark that the fail-fast read
        // contract depends on (see DataCache::get_current_value).
        //
        // A run that streams its results holds fewer steps than the whole
        // run, and reserves only those.
        let steps_held = match self.streaming.0.as_deref() {
            Some((stream, _)) => (self.configuration.sim_nsteps as usize)
                .min(stream.steps().saturating_add(self.data_cache.max_lookback())),
            None => self.configuration.sim_nsteps as usize,
        };
        self.data_cache.reserve_all(steps_held);

        // Fill any declared output that names a static property (node.*.area,
        // acc.*.size, etc.) rather than a per-step computed series. Nothing
        // writes these during run() - the value is already known in full, so
        // fill it in now the horizon length is known, instead of leaving the
        // series empty (which collect_output_series/get_output_series would
        // then silently drop as "unpopulated"). Only fills untouched series,
        // so it can never clobber a genuine per-step recorder that happens to
        // share a name.
        let sim_nsteps = self.configuration.sim_nsteps as usize;
        for output_name in &self.outputs {
            if let Some(prop_idx) = self.data_cache.static_properties.get_idx(output_name) {
                let value = self.data_cache.static_properties.get_value(prop_idx);
                if let Some(series_idx) = self.data_cache.get_existing_series_idx(output_name) {
                    let series = self.data_cache.series(series_idx);
                    if series.values.is_empty() {
                        let (start, step) = (series.start_timestamp, series.step_size);
                        self.data_cache.set_series_values(series_idx, start, step, vec![value; sim_nsteps]);
                    }
                }
            }
        }

        //7) Nodes ask data_cache for idx for modelled series they might be responsible for populating
        //TODO: I think this was already appropriately done in step 2.

        //8) Validate that all data.* references correspond to actual input file columns.
        //   This catches typos in non-critical data references that the existing
        //   validation in auto_determine_simulation_period() doesn't check.
        //   Note: We only check that the reference is valid (exists in an input file),
        //   not that it has values - non-critical data is allowed to have missing values.
        self.validate_data_references(false)?;

        self.configured = true;
        Ok(())
    }

    /// Write the results to a Pixie file at `path` as the run goes, every
    /// `steps` steps, and hold no more than that in memory. The results are
    /// the same as a run that holds them all. Call this before `configure()`.
    ///
    /// After such a run the model holds no results, and what reads results
    /// from the model finds none.
    pub fn stream_results_to(&mut self, path: &str, steps: usize) -> Result<(), String> {
        Self::check_output_name(path)?;
        self.stream_results_into(ResultStream::to_pixie_file(path, steps)?);
        Ok(())
    }

    /// Whether results can be streamed to `path` every `steps` steps. The
    /// name and the number alone decide this, so a caller checks it before
    /// it loads a model.
    pub fn check_stream_request(path: &str, steps: usize) -> Result<(), String> {
        Self::check_output_name(path)?;
        ResultStream::to_pixie_file(path, steps).map(|_| ())
    }

    /// As `stream_results_to`, with a stream that is already made.
    pub(crate) fn stream_results_into(&mut self, stream: ResultStream) {
        self.streaming = Streaming(Some(Box::new((stream, Vec::new()))));
        self.configured = false;
    }

    /// Where the run's results are streamed to, if they are.
    pub fn results_streamed_to(&self) -> Option<String> {
        self.streaming.0.as_deref().map(|(stream, _)| stream.describe())
    }

    /// What to tell a caller that asks a streaming model for its results. A
    /// model that streams holds no results, before its run or after it, so
    /// it answers as a model that has not been run does, and says why.
    pub fn no_results_because_streamed(&self) -> Option<String> {
        self.results_streamed_to().map(|to| format!(
            "This run streams its results to {to} and holds none in memory. Read them from that file"
        ))
    }

    /// Start the stream for a run: the series it writes, and the file.
    fn begin_streaming(&mut self) -> Result<(), String> {
        let Some((stream, series)) = self.streaming.0.as_deref_mut() else {
            // A clone of a streaming model has its cache and not its stream.
            // It holds the whole run, as any other model does.
            self.data_cache.hold_the_whole_run();
            return Ok(());
        };
        // The cache is set to hold part of the run here, at the start of
        // each run, and not when the model is configured. Every series and
        // every expression the run will use exists by now, so the furthest
        // lookback is final.
        self.data_cache.hold_steps(stream.steps());
        *series = self.outputs.iter()
            .map(|name| self.data_cache.get_existing_series_idx(name))
            .collect();
        let names = self.outputs.iter().zip(series.iter())
            .map(|(name, idx)| match idx {
                Some(idx) => self.data_cache.series(*idx).name.clone(),
                None => name.clone(),
            })
            .collect();
        stream.begin(names, self.configuration.sim_start_timestamp, self.configuration.sim_stepsize)
    }

    /// Write the steps that a full data cache releases. A run that holds all
    /// its results never comes here.
    #[cold]
    #[inline(never)]
    fn stream_a_full_cache(&mut self) -> Result<(), String> {
        self.stream_oldest_steps(self.data_cache.steps_released_at_a_time())
    }

    /// Write the oldest `steps` whole steps the data cache holds, and let the
    /// cache release them.
    fn stream_oldest_steps(&mut self, steps: usize) -> Result<(), String> {
        let Some((stream, series)) = self.streaming.0.as_deref_mut() else {
            return Ok(());
        };
        if steps == 0 {
            return Ok(());
        }
        self.data_cache.fill_skipped_steps(steps);
        let values: Vec<Option<&[f64]>> = series.iter()
            .map(|idx| idx.and_then(|idx| self.data_cache.oldest_values(idx, steps)))
            .collect();
        stream.write(self.data_cache.first_step_held(), &values)?;
        self.data_cache.release_oldest(steps);
        Ok(())
    }

    /// Write every whole step the data cache still holds and finish the
    /// stream. The cache is left holding no results.
    fn finish_streaming(&mut self) -> Result<(), String> {
        if self.streaming.0.is_none() {
            return Ok(());
        }
        let written = self.stream_oldest_steps(self.data_cache.whole_steps_held());
        let finished = match self.streaming.0.as_deref_mut() {
            Some((stream, _)) => stream.finish(),
            None => Ok(()),
        };
        self.data_cache.rewind_held_steps();
        written.and(finished)
    }

    /// Validate a model's shape and its `data.*` references without requiring
    /// `[data]` to be fully supplied yet -- the load/patch-time counterpart
    /// to `configure()`, which additionally requires the simulation period and
    /// input data itself.
    pub fn validate_model_structure(&mut self) -> Result<(), String> {
        self.configure_model_structure()?;
        self.validate_data_references(true)?;
        Ok(())
    }

    pub fn run(&mut self) -> Result<(), String> {
        self.run_with_interrupt(|| false, None).map(|_| ())
    }

    pub fn run_with_interrupt<F>(
        &mut self,
        interrupt_check: F,
        mut progress_callback: Option<Box<dyn FnMut(u64, u64)>>,
    ) -> Result<bool, String>
    where
        F: Fn() -> bool,
    {
        //Initialise the node network
        self.initialize_network()?;

        //Initialise the water management systems
        self.account_manager.initialize(&mut self.data_cache);
        for ras in &mut self.ras_systems {
            ras.prepare_trigger(&self.data_cache)?;
            ras.initialize_recorders(&mut self.data_cache);
        }

        // Clear any stale simulation context
        clear_context();

        //Calculate total steps for progress reporting
        let total_steps = ((self.configuration.sim_end_timestamp
            - self.configuration.sim_start_timestamp)
            / self.configuration.sim_stepsize)
            + 1;

        //Run all timesteps. catch_unwind wraps a whole stretch of steps, not
        //each step: no landing pad per timestep, and no per-step optimisation
        //barrier. A run that holds its results has one stretch, so one
        //landing pad. Error reporting is unchanged - the simulation
        //context is thread-local, and data_cache.current_timestamp still holds
        //the failing step's timestamp after the unwind.
        self.data_cache.expr_state.reset(); // expression state to init templates (fresh run)
        // After the reset, which would undo it. Until here a run constant holds the
        // last run's value, so no node evaluates an expression that has one in initialise.
        self.data_cache.refresh_run_constants();
        self.begin_streaming()?;
        self.data_cache.set_current_step(0);
        // The steps are run in stretches. A run that holds all its results
        // has one stretch, which is the whole run. A run that streams its
        // results has a stretch for each filling of the cache, and writes
        // the oldest steps between one stretch and the next. The stretches
        // are counted out here, outside the loop over the steps, so that
        // loop is the same whether or not the run streams.
        let sim_end = self.configuration.sim_end_timestamp;
        let outcome = loop {
            let stretch_end = sim_end.min(self.data_cache.timestamp_of_last_step_before_full());
            let stretch = catch_unwind(AssertUnwindSafe(|| {
                while self.data_cache.current_timestamp <= stretch_end {
                    // Check for interrupt at start of each timestep
                    if interrupt_check() {
                        return false; // Simulation was interrupted
                    }

                    // Run the network
                    self.run_timestep(self.data_cache.current_timestamp);

                    //Report progress if callback provided
                    if let Some(ref mut callback) = progress_callback {
                        let step = self.data_cache.current_step as u64;
                        callback(step, total_steps);
                    }

                    //Increment time
                    self.data_cache.increment_current_step();
                }
                true // The stretch was run to its end
            }));
            match stretch {
                Ok(true) if self.data_cache.current_timestamp <= sim_end => {
                    if let Err(message) = self.stream_a_full_cache() {
                        break Ok(Err(message));
                    }
                }
                Ok(completed) => break Ok(Ok(completed)),
                Err(panic_info) => break Err(panic_info),
            }
        };

        match outcome {
            Ok(completed) => {
                // Clear context on completion or interruption
                clear_context();
                // An interrupted run still writes the whole steps it reached,
                // and so does one whose stream failed, if it can.
                let finished = self.finish_streaming();
                let completed = completed?;
                finished?;
                Ok(completed)
            }
            Err(panic_info) => {
                // A failed run writes the whole steps before the one that
                // failed, so the file shows what led up to it.
                let _ = self.finish_streaming();
                let message = format_simulation_error(
                    panic_info,
                    self.data_cache.current_timestamp,
                    |item| match item {
                        ContextItem::Node(idx) => self.nodes.get(idx).map(|n| n.get_name().to_string()),
                        ContextItem::VarBlock(idx) => self.var_blocks.get(idx).map(|vb| vb.name.clone()),
                        ContextItem::RasSection(idx) => self.ras_systems.get(idx).map(|r| r.name.clone()),
                    },
                );
                // Clear the phase, or the CLI's panic hook would stay silent for any later panic on this thread
                clear_context();
                Err(message)
            }
        }
    }

    /// Determine the simulation period on the basis of the available input data
    pub fn auto_determine_simulation_period(&mut self) -> Result<(), String> {
        /// A specified `start` after the specified `end` is refused, naming both.
        fn check_start_not_after_end(start: u64, end: u64, step: u64) -> Result<(), String> {
            if start > end {
                return Err(format!(
                    "Specified start '{}' is after end '{}'.",
                    u64_to_date_string_for_step_size(start, step),
                    u64_to_date_string_for_step_size(end, step)
                ));
            }
            Ok(())
        }

        // Get a vec of the critical data from the data_cache
        let civ = self.data_cache.get_critical_input_names();

        // If there is no critical input data, return a default configuration.
        if civ.len() == 0 {
            // Go with the specified sim period
            match self.configuration.specified_sim_start_timestamp {
                Some(timestamp) => {
                    self.configuration.sim_start_timestamp = timestamp;
                }
                None => {
                    return Err(
                        "There is no critical input data. Please specify start and end."
                            .to_string(),
                    );
                }
            }
            match self.configuration.specified_sim_end_timestamp {
                Some(timestamp) => {
                    self.configuration.sim_end_timestamp = timestamp;
                }
                None => {
                    return Err(
                        "There is no critical input data. Please specify start and end."
                            .to_string(),
                    );
                }
            }
            // Default to daily step size and calculate n_steps //TODO: make this customisable
            self.configuration.sim_stepsize = 86400;
            check_start_not_after_end(self.configuration.sim_start_timestamp,
                                      self.configuration.sim_end_timestamp,
                                      self.configuration.sim_stepsize)?;
            self.configuration.sim_nsteps = 1
                + (self.configuration.sim_end_timestamp - self.configuration.sim_start_timestamp)
                    / self.configuration.sim_stepsize;

            // Return
            return Ok(());
        }

        // Go through all the critical inputs and make sure they are all in the model.
        // As you find them, you can go ahead and update the mask of data availability.
        let mut critical_data_availability_mask: Option<Timeseries> = None;
        let mut first_critical_name = String::new();
        let critical_names = civ.join("', '");
        for ci in civ {
            let ci_lower = ci.to_lowercase();

            // Searching for timeseries that matches ci
            let mut found: bool = false;
            for ts in self.input_columns() {
                let matches = (ci_lower == ts.full_colindex_path)
                    || (ci_lower == ts.full_colname_path)
                    || (ts
                        .alias_colindex_path
                        .as_ref()
                        .map_or(false, |p| ci_lower == *p))
                    || (ts
                        .alias_colname_path
                        .as_ref()
                        .map_or(false, |p| ci_lower == *p));

                if matches {
                    found = true;

                    // This column is the critical input we're looking for. Its data
                    // limits the simulation period — this holds for both file-backed
                    // and in-memory sources, and every column reaching this loop
                    // carries real data (declarations have none), so it always
                    // contributes to the mask.
                    match critical_data_availability_mask {
                        None => {
                            //This is the first critical data source
                            critical_data_availability_mask = Some(ts.timeseries.clone());
                            first_critical_name = ci.to_string();
                        }
                        Some(ref mut mask) => {
                            if ts.timeseries.step_size != mask.step_size {
                                return Err(format!(
                                    "Input '{}' has a timestep of {}s but '{}' has {}s. \
                                     All inputs must share the same timestep.",
                                    ci, ts.timeseries.step_size, first_critical_name, mask.step_size
                                ));
                            }
                            // Out-of-phase inputs are rejected, never realigned.
                            if !same_phase(mask.start_timestamp, ts.timeseries.start_timestamp, mask.step_size) {
                                return Err(format!(
                                    "Input '{}' is out of step with '{}': {} against {}. \
                                     All inputs must share the same time of day.",
                                    ci, first_critical_name, time_of_day_string(ts.timeseries.start_timestamp),
                                    time_of_day_string(mask.start_timestamp)
                                ));
                            }
                            mask.mask_with(&ts.timeseries);
                        }
                    }
                }
            }

            if !found {
                return Err(format!("Could not find input data: {}.{}", ci, self.unknown_reference_hint(&ci_lower)));
            }
        }

        // The model could run for any sequence where critical_data_availability_mask has values.
        // Like Fors, we are going to default to the first period.
        let mask = critical_data_availability_mask.unwrap();

        //Look for the start: the first non-nan value. With none, there is no period to run.
        let Some(start_index) = mask.values.iter().position(|v| !v.is_nan()) else {
            return Err(format!(
                "No timestep has data for every critical input ('{}').", critical_names
            ));
        };

        //Look for the end (exclusive)
        //Start at start_index and then break when we find the first nan value.
        let mut end_index = mask.len();
        for i in start_index..mask.len() {
            if mask.values[i].is_nan() {
                end_index = i;
                break;
            }
        }

        // Update the configuration
        let n_steps = (end_index - start_index) as u64;
        let start_timestamp = mask.start_timestamp + (start_index as u64 * mask.step_size);
        let end_timestamp = mask.start_timestamp + ((end_index - 1) as u64 * mask.step_size);
        self.configuration.sim_stepsize = mask.step_size;
        self.configuration.sim_start_timestamp = start_timestamp;
        self.configuration.sim_end_timestamp = end_timestamp;
        self.configuration.sim_nsteps = n_steps;

        // Override with dates specified in the model, if relevant. They must be in
        // step with the data: a start between two steps would shift every input.
        if let (Some(start), Some(end)) = (self.configuration.specified_sim_start_timestamp,
                                           self.configuration.specified_sim_end_timestamp) {
            check_start_not_after_end(start, end, self.configuration.sim_stepsize)?;
        }
        let data_start = self.configuration.sim_start_timestamp;
        let data_end = self.configuration.sim_end_timestamp;
        let step = self.configuration.sim_stepsize;
        let check_in_range = |what: &str, ts: u64| -> Result<(), String> {
            if ts < data_start || ts > data_end {
                return Err(format!(
                    "Specified {} '{}' is outside the input data ({} to {}).",
                    what, u64_to_date_string_for_step_size(ts, step),
                    u64_to_date_string_for_step_size(data_start, step),
                    u64_to_date_string_for_step_size(data_end, step)
                ));
            }
            Ok(())
        };
        let check_in_step = |what: &str, ts: u64| -> Result<(), String> {
            if same_phase(ts, data_start, step) {
                return Ok(());
            }
            let suggestion = data_start + (ts - data_start).div_ceil(step) * step;
            Err(format!(
                "Specified {} '{}' is out of step with the input data, which is at {}; use '{}'.",
                what, u64_to_date_string_for_step_size(ts, step), time_of_day_string(data_start),
                u64_to_date_string_for_step_size(suggestion, step)
            ))
        };
        match self.configuration.specified_sim_start_timestamp {
            Some(timestamp) => {
                check_in_range("start", timestamp)?;
                check_in_step("start", timestamp)?;
                self.configuration.sim_start_timestamp = timestamp;
                self.configuration.sim_nsteps = 1
                    + (self.configuration.sim_end_timestamp
                        - self.configuration.sim_start_timestamp)
                        / self.configuration.sim_stepsize;
            }
            None => {}
        }
        match self.configuration.specified_sim_end_timestamp {
            Some(timestamp) => {
                check_in_range("end", timestamp)?;
                check_in_step("end", timestamp)?;
                self.configuration.sim_end_timestamp = timestamp;
                self.configuration.sim_nsteps = 1
                    + (self.configuration.sim_end_timestamp
                        - self.configuration.sim_start_timestamp)
                        / self.configuration.sim_stepsize;
            }
            None => {}
        }

        // Return ok
        Ok(())
    }

    pub fn run_timestep(&mut self, _t: u64) {
        // The ras slot: assessments (phase = ras var blocks) and policy
        // ([ras.*] sections) interleaved in file order at the top of the
        // step, before ordering and flow — today's orders and takes see
        // today's announcements (kalix-allocation-components.md §3.3), and
        // a section reads bare any assessment written above it.
        // Most models have no ras slot, so they skip its error context too
        if !self.ras_slot.is_empty() {
            set_context_phase(SimPhase::Ras);
            for i in 0..self.ras_slot.len() {
                match self.ras_slot[i] {
                    RasSlotItem::VarBlock(vb_idx) => {
                        set_context_var_block(vb_idx);
                        for def_idx in 0..self.var_blocks[vb_idx].defs.len() {
                            let value = self.var_blocks[vb_idx].defs[def_idx]
                                .input
                                .get_value(&mut self.data_cache);
                            let series_idx = self.var_blocks[vb_idx].defs[def_idx].series_idx;
                            self.data_cache.add_value_at_index(series_idx, value);
                        }
                    }
                    RasSlotItem::Ras(ras_idx) => {
                        set_context_ras_section(ras_idx);
                        self.ras_systems[ras_idx].run(&mut self.data_cache, &mut self.account_manager);
                    }
                }
            }
            // The step's accounting below is no slot item
            clear_context_item();
        }

        // Post-policy, pre-take snapshot: publishes acc.*.opening_balance and
        // resets the per-step debit tally
        self.account_manager.start_of_step(&mut self.data_cache);

        // Execute order phase
        set_context_phase(SimPhase::Ordering);
        // A model without order vars runs `run_ordering_phase`, which does no
        // var-block work (ADR-0004 §3.5).
        if !self.simple_ordering_system.has_order_var_blocks() {
            self.simple_ordering_system.run_ordering_phase(
                &mut self.nodes,
                &mut self.data_cache,
                &mut self.account_manager,
            );
        } else {
            // The ordering system says when a block runs; the model evaluates it
            let var_blocks = &self.var_blocks;
            self.simple_ordering_system.run_ordering_phase_with_var_blocks(
                &mut self.nodes,
                &mut self.data_cache,
                &mut self.account_manager,
                |vb_idx, data_cache| {
                    set_context_var_block(vb_idx);
                    for def in &var_blocks[vb_idx].defs {
                        let value = def.input.get_value(data_cache);
                        data_cache.add_value_at_index(def.series_idx, value);
                    }
                },
            );
        }

        // Execute nodes and var blocks with flow phase, interleaved in
        // definition order (file position IS execution position for var
        // blocks, per ADR-0005 §1 extended to calculations).
        set_context_phase(SimPhase::Flow);
        // Two loop shapes, chosen once per timestep: models without var
        // blocks — the overwhelmingly common case — run the plain node loop,
        // which has no per-item match (adding one to that loop was a measured
        // regression). Only
        // models that actually interleave var blocks pay for the dispatch.
        // The node body is duplicated in both branches deliberately: a shared
        // &mut self helper can't be called while iterating a borrowed field,
        // and the disjoint field borrows only work with the body inline.
        if !self.flow_has_var_blocks {
            let mut next_transfer = 0;
            for &step in &self.execution_order {
                let node_idx = step.node as usize;

                // Set node context for error reporting (just stores the index)
                set_context_node(node_idx);

                // Run the node's flow phase
                self.nodes[node_idx]
                    .run_flow_phase(&mut self.data_cache, &mut self.account_manager);

                // Immediately propagate outflows to downstream nodes. The
                // node's transfers follow the previous node's in `transfers`.
                while next_transfer < step.transfers_end as usize {
                    let transfer = self.transfers[next_transfer];
                    let outflow = if transfer.from_outlet == 0 {
                        self.nodes[node_idx].remove_dsflow_primary()
                    } else {
                        self.nodes[node_idx].remove_dsflow(transfer.from_outlet)
                    };

                    if outflow > 0.0 {
                        self.nodes[transfer.to_node as usize].add_usflow(outflow, transfer.to_inlet);
                    }
                    next_transfer += 1;
                }
            }
        } else {
            let mut next_transfer = 0;
            for &exec_item in &self.flow_exec_items {
                match exec_item {
                    FlowExecItem::Node(step) => {
                        let node_idx = step.node as usize;
                        set_context_node(node_idx);
                        self.nodes[node_idx]
                            .run_flow_phase(&mut self.data_cache, &mut self.account_manager);
                        while next_transfer < step.transfers_end as usize {
                            let transfer = self.transfers[next_transfer];
                            let outflow = if transfer.from_outlet == 0 {
                                self.nodes[node_idx].remove_dsflow_primary()
                            } else {
                                self.nodes[node_idx].remove_dsflow(transfer.from_outlet)
                            };
                            if outflow > 0.0 {
                                self.nodes[transfer.to_node as usize].add_usflow(outflow, transfer.to_inlet);
                            }
                            next_transfer += 1;
                        }
                    }
                    FlowExecItem::VarBlock(vb_idx) => {
                        // Evaluate the block's definitions top to bottom,
                        // each written to its series — computed exactly once
                        // per step, so every reader observes one value.
                        set_context_var_block(vb_idx);
                        for def_idx in 0..self.var_blocks[vb_idx].defs.len() {
                            let value = self.var_blocks[vb_idx].defs[def_idx]
                                .input
                                .get_value(&mut self.data_cache);
                            let series_idx = self.var_blocks[vb_idx].defs[def_idx].series_idx;
                            self.data_cache.add_value_at_index(series_idx, value);
                        }
                    }
                }
            }
        }

        // Water at an outlet with no link leaves the model. Take it and keep
        // the total, for the mass balance report. Whatever is there is
        // counted, with no test: the node counted it the same way.
        for outfall in &mut self.outfalls {
            outfall.volume += self.nodes[outfall.node as usize].remove_dsflow_primary();
        }

        // Accounting recorders
        self.account_manager.record_results(&mut self.data_cache);
    }

    pub fn initialize_network(&mut self) -> Result<(), String> {
        // Partition the var blocks by phase (ADR-0004 §3.5: decided here,
        // never per step): ras-phase blocks run in the ras slot at the top of
        // the step; the flow pass interleaves the rest at file position,
        // falling back to the plain node loop when none remain.
        // Order-phase blocks are kept with their file position (the count of
        // nodes above them) until the ordering visit list exists.
        let mut flow_layout: Vec<ExecItem> = Vec::new();
        let mut ras_phase_blocks: Vec<usize> = Vec::new();
        let mut order_phase_blocks: Vec<(usize, usize)> = Vec::new();
        let mut nodes_above = 0;
        for &item in &self.exec_items {
            match item {
                // Every phase named, so a new one does not compile until it is placed
                ExecItem::VarBlock(vb_idx) => match self.var_blocks[vb_idx].phase {
                    VarPhase::Ras => ras_phase_blocks.push(vb_idx),
                    VarPhase::Order => order_phase_blocks.push((nodes_above, vb_idx)),
                    VarPhase::Flow => flow_layout.push(item),
                },
                ExecItem::Node(node_idx) => {
                    nodes_above = node_idx + 1;
                    flow_layout.push(item);
                }
            }
        }
        self.flow_has_var_blocks = flow_layout.iter()
            .any(|i| matches!(i, ExecItem::VarBlock(_)));

        // The ras slot interleaves assessments and [ras.*] sections in file
        // order; the INI reader builds it. A programmatic construction that
        // bypassed the reader gets the natural default: assessments first,
        // then the sections, each in declaration order.
        if self.ras_slot.len() != ras_phase_blocks.len() + self.ras_systems.len() {
            self.ras_slot.clear();
            self.ras_slot.extend(ras_phase_blocks.iter().map(|&i| RasSlotItem::VarBlock(i)));
            self.ras_slot.extend((0..self.ras_systems.len()).map(RasSlotItem::Ras));
        }

        // Initialize the nodes and execution order
        self.initialize_nodes()?;
        self.check_execution_order()?;
        // TODO: why am I doing the execution order here in "initialize_network"? Cant we just do this once during configure?

        // The flow pass of a model with flow-phase var blocks: each node's
        // step from the execution order (which is in node order), with the
        // var blocks at their file positions.
        // Both flow loops walk `transfers` with one cursor, which is only
        // right if the nodes come in the order the transfers were laid out
        // in: node order. add_node() builds the layout that way. Refuse to
        // run otherwise, since the cursor would take water from the wrong
        // nodes, or move none, and say nothing.
        self.flow_exec_items.clear();
        let mut next_node = 0;
        for &item in &flow_layout {
            self.flow_exec_items.push(match item {
                ExecItem::Node(node_idx) => {
                    if node_idx != next_node {
                        return Err(format!(
                            "Internal error: node {} is out of order in the execution layout (expected node {}).",
                            node_idx, next_node
                        ));
                    }
                    next_node += 1;
                    FlowExecItem::Node(self.execution_order[node_idx])
                }
                ExecItem::VarBlock(vb_idx) => FlowExecItem::VarBlock(vb_idx),
            });
        }

        // Initialise the ordering system
        // TODO: I am doing this in "initialize_network" because it relies on execution order being resolved (which we do above).
        self.simple_ordering_system
            .initialize(&mut self.nodes, &self.links, &self.incoming_links, &mut self.account_manager,
                        &order_phase_blocks)?;

        // Return
        Ok(())
    }

    pub fn empty_input_data(&mut self) {
        self.input_sources.clear();
    }

    /// Every input data column across all sources, flattened. The read-only
    /// convenience for consumers that don't care which source a column came
    /// from (validation, sim-period determination). Borrows all of `self`, so
    /// it can't be used where another `self` field is mutated in the same loop —
    /// iterate the `input_sources` field directly there.
    pub fn input_columns(&self) -> impl Iterator<Item = &TimeseriesInput> {
        self.input_sources.iter().flat_map(|s| s.columns())
    }

    /// Resolve a file path relative to the model's working directory.
    /// Supports absolute, relative, and trailhead (`^/`) paths.
    fn resolve_path(&self, path: &str) -> Result<PathBuf, String> {
        let mut kp = crate::io::kalix_path::KalixPath::parse(path)?;
        kp.resolve(&self.working_directory)?;
        Ok(kp.resolved)
    }

    /// Declare an input alias with no backing data (an empty-valued `[data]`
    /// entry). Nothing here supplies it, so `configure()` will reject it unless
    /// something fills it in first (e.g. `set_input()`).
    pub fn declare_alias(&mut self, alias: &str) {
        self.input_sources
            .push(TimeseriesInputDefinition::Declaration {
                alias: alias.to_string(),
            });
    }

    /// Read the columns of an input file. Resolves the path against the
    /// model's working directory (absolute, relative and trailhead paths).
    fn read_input_file(&self, file_path: &str, alias: Option<&str>) -> Result<Vec<TimeseriesInput>, KalixIoError> {
        let resolved_path = self.resolve_path(file_path).map_err(KalixIoError::Io)?;
        let resolved_path_str = resolved_path
            .to_str()
            .ok_or_else(|| KalixIoError::Io(format!("Invalid path: {}", file_path)))?;
        TimeseriesInput::load(resolved_path_str, alias)
    }

    /// Load input data from a file and store it as a new input source.
    /// Responsible for remembering how the input was loaded (original path,
    /// alias) and for resolving the path. Construction of the per-column
    /// TimeseriesInputs is delegated to TimeseriesInput::load. Returns the
    /// number of columns loaded.
    pub fn load_input_data(
        &mut self,
        file_path: &str,
        alias: Option<&str>,
    ) -> Result<usize, KalixIoError> {
        let columns = self.read_input_file(file_path, alias)?;
        let len = columns.len();

        // Remember the ORIGINAL file path (for serialization/display), not the
        // resolved one, so a round-trip preserves what the user wrote.
        self.input_sources
            .push(TimeseriesInputDefinition::FileDefinition {
                origin: SourceOrigin::File {
                    path: file_path.to_string(),
                    alias: alias.map(|a| a.to_string()),
                },
                columns,
            });
        Ok(len)
    }

    /// Read again, from its file, every input that comes from one.
    ///
    /// A loaded model holds its data and does not watch the disk: a file
    /// changed after the model was read has no effect until this is called,
    /// or the model is read again. Data supplied in memory, and an alias
    /// declared with no data, are left as they are. If a file cannot be read
    /// the model's inputs are unchanged.
    pub fn reload_input_files(&mut self) -> Result<(), KalixIoError> {
        let mut reloaded = Vec::with_capacity(self.input_sources.len());
        for source in &self.input_sources {
            reloaded.push(match source {
                TimeseriesInputDefinition::FileDefinition { origin: SourceOrigin::File { path, alias }, .. } => {
                    TimeseriesInputDefinition::FileDefinition {
                        origin: source.origin(),
                        columns: self.read_input_file(path, alias.as_deref())?,
                    }
                }
                other => other.clone(),
            });
        }
        self.input_sources = reloaded;
        // The data cache still holds the old values until the model is configured again.
        self.configured = false;
        Ok(())
    }

    /// Add the input that one `[data]` line declares.
    ///
    /// `kept` holds inputs already in memory, from the model this one is
    /// being rebuilt from. An input there with the same origin, which is to
    /// say the same `[data]` line, is taken as it is: a file is not read
    /// again, and data supplied in memory stays. Otherwise a file is read,
    /// and a bare alias is declared with no data. `kept` is empty when a
    /// model is read for the first time.
    pub fn add_input_source(
        &mut self,
        origin: SourceOrigin,
        kept: &[TimeseriesInputDefinition],
    ) -> Result<(), KalixIoError> {
        if let Some(source) = kept.iter().find(|source| source.origin() == origin) {
            self.input_sources.push(source.clone());
            return Ok(());
        }
        match origin {
            SourceOrigin::Alias(alias) => self.declare_alias(&alias),
            SourceOrigin::File { path, alias } => {
                self.load_input_data(&path, alias.as_deref())?;
            }
        }
        Ok(())
    }

    /// Check execution order.
    ///
    /// Definition order IS execution order (per ADR-0005 §2):
    /// the engine validates that every link points down the file and refuses
    /// otherwise. It deliberately does NOT topologically sort - the model
    /// file must remain a faithful, readable account of what runs.
    fn check_execution_order(&mut self) -> Result<(), String> {
        // Cleared before the check, so a model that fails it holds no lists
        // from an earlier run. initialize_nodes() has already zeroed the
        // nodes' own figures by then, and the outfalls must go with them.
        self.execution_order.clear();
        self.transfers.clear();
        self.outfalls.clear();
        self.linkless_nodes.clear();

        // Check execution order is consistent with flow phase using link info:
        // The node below each link must have a higher index than the node above the link
        for link in &self.links {
            //println!("{} -> {}", link.from_node, link.to_node);
            if link.from_node >= link.to_node {
                let from_name = self.nodes[link.from_node].get_name();
                let to_name = self.nodes[link.to_node].get_name();
                return Err(format!(
                    "Node '{}' must be defined before '{}'",
                    from_name, to_name
                ));
            }
        }

        // Execution order according to node index. Each node's links are laid
        // out behind the previous node's, in the order they were added, so the
        // flow phase reads them in one pass. A ds_1 that can hold water and
        // has no link is an outfall, so every such ds_1 is in one list or
        // the other, unless its node has no links at all. This runs at the start of every run, which is also what
        // zeroes the outfalls' volumes.
        for node_idx in 0..self.nodes.len() {
            let mut ds_1_linked = false;
            for &link_idx in &self.outgoing_links[node_idx] {
                let link = &self.links[link_idx];
                self.transfers.push(Transfer {
                    to_node: link.to_node as u32,
                    from_outlet: link.from_outlet,
                    to_inlet: link.to_inlet,
                });
                if link.from_outlet == 0 {
                    ds_1_linked = true;
                }
            }
            // A node with no link in or out needs no outfalls. Everything it
            // puts at its outlets leaves the model there, so what it left is
            // its own figure, and the report uses that. A lone catchment, the
            // commonest calibration model, then has nothing to sweep each step.
            if self.outgoing_links[node_idx].is_empty() && self.incoming_links[node_idx].is_empty() {
                self.linkless_nodes.push(node_idx as u32);
            } else {
                if !ds_1_linked && self.nodes[node_idx].can_strand_water_at_ds_1() {
                    self.outfalls.push(Outfall { volume: 0.0, node: node_idx as u32 });
                }
            }
            self.execution_order.push(FlowStep {
                node: node_idx as u32,
                transfers_end: self.transfers.len() as u32,
            });
        }

        // Done
        Ok(())
    }

    /// Initialize all the nodes
    fn initialize_nodes(&mut self) -> Result<(), String> {
        // The nodes' own mass balance figures are zeroed below, one node at a
        // time. What the last run left at outfalls goes first, so that a node
        // that fails to initialise leaves no totals against zeroed figures.
        // check_execution_order() rebuilds both lists.
        self.outfalls.clear();
        self.linkless_nodes.clear();
        for i in 0..self.nodes.len() {
            // Each node is told which of its outlets have a link before it initialises:
            // ds_2 and above exist only where they do (ADR-0026 §2).
            let mut linked = [false; MAX_OUTLETS as usize];
            for &link_idx in &self.outgoing_links[i] {
                if let Some(is_linked) = linked.get_mut(self.links[link_idx].from_outlet as usize) {
                    *is_linked = true;
                }
            }
            self.nodes[i].set_linked_outlets(linked);
            self.nodes[i].initialise(&mut self.data_cache, &mut self.account_manager)?
        }
        Ok(())
    }

    /// Returns a reference to the node with a given ID
    pub fn get_node(&self, name: &str) -> Option<&NodeEnum> {
        for x in &self.nodes {
            if x.get_name() == name {
                return Some(x);
            }
        }
        None
    }

    /// Each node's mass balance per timestep (ML/timestep), as
    /// `(node_name, type_name, value)`. A node's mass balance is the water its
    /// outgoing links carried away less the water its incoming links brought.
    /// It is worked out as what the node says it emitted less what it
    /// received, less the water left at its outlets that have no link.
    /// Ordered by node type (preferred
    /// types first, then any others alphabetically) and by node name within
    /// a type. `generate_mass_balance_report` and the Python `_get_mass_balance`
    /// binding are both projections of this same ordered list, so the text
    /// report and the DataFrame can't drift apart.
    pub fn get_mass_balance_data(&self) -> Vec<(String, String, f64)> {
        let mut remaining_nodes: Vec<String> = self
            .nodes
            .iter()
            .map(|node| node.get_name().to_string())
            .collect();
        remaining_nodes.sort();

        // Water left at each node's outlets that have no link
        let mut left_at_outfalls = vec![0.0; self.nodes.len()];
        for outfall in &self.outfalls {
            left_at_outfalls[outfall.node as usize] += outfall.volume;
        }
        // A node with no links left everything it emitted, and its outlets
        // were not swept: what it left is its own figure. It then reads zero,
        // or NaN if its figure is not finite.
        for &node_idx in &self.linkless_nodes {
            left_at_outfalls[node_idx as usize] = self.nodes[node_idx as usize].get_internal_mbal();
        }

        let mut by_type: HashMap<String, Vec<(String, f64)>> = HashMap::new();
        for node_name in &remaining_nodes {
            let node_idx = self.node_lookup[&node_name.to_lowercase()];
            let node = &self.nodes[node_idx];
            let type_name = node.get_type_as_string();
            // Subtract, then divide once
            let mbal_per_timestep = (node.get_internal_mbal() - left_at_outfalls[node_idx])
                / (self.configuration.sim_nsteps as f64);
            by_type
                .entry(type_name)
                .or_default()
                .push((node_name.clone(), mbal_per_timestep));
        }

        // Preferred type order first, then any other type names (e.g. newly
        // added ones) alphabetically, so nothing silently vanishes.
        let preferred_order = [
            "inflow",
            "sacramento",
            "gr4j",
            "awbm",
            "surm",
            "gr4jsg",
            "regulated_user",
            "unregulated_user",
            "field",
            "order_control",
            "loss",
            "storage",
            "routing",
            "splitter",
            "confluence",
            "gauge",
            "blackhole",
        ];

        let mut result = Vec::with_capacity(remaining_nodes.len());
        for type_name in preferred_order {
            if let Some(nodes) = by_type.remove(type_name) {
                for (name, value) in nodes {
                    result.push((name, type_name.to_string(), value));
                }
            }
        }
        let mut leftover_types: Vec<_> = by_type.into_iter().collect();
        leftover_types.sort_by(|a, b| a.0.cmp(&b.0));
        for (type_name, nodes) in leftover_types {
            for (name, value) in nodes {
                result.push((name, type_name.clone(), value));
            }
        }
        result
    }

    pub fn generate_mass_balance_report(&self) -> String {
        let data = self.get_mass_balance_data();

        let mut report = "".to_string();
        report.push_str("==================================\n");
        report.push_str("MASS BALANCE REPORT\n");
        report.push_str("==================================\n");

        // Global stuff
        report.push_str(format!("  Node count: {}\n", self.nodes.len()).as_str());
        report.push_str(format!("  Timesteps: {}\n", self.configuration.sim_nsteps).as_str());
        report.push_str(format!("  Stepsize (s): {}\n", self.configuration.sim_stepsize).as_str());
        let start_str = u64_to_iso_datetime_string(self.configuration.sim_start_timestamp);
        let end_str = u64_to_iso_datetime_string(self.configuration.sim_end_timestamp);
        report.push_str(format!("  Period: {}, {}\n", start_str, end_str).as_str());
        report.push_str(format!("  Note: units are ML/timestep\n\n").as_str());

        // Section per node type, in `data`'s order; a type change in the
        // (already-ordered) list starts a new section.
        let mut current_type: Option<&str> = None;
        for (node_name, type_name, mbal_per_timestep) in &data {
            if current_type != Some(type_name.as_str()) {
                if current_type.is_some() {
                    report.push_str("\n");
                }
                report.push_str(format!("{} NODES\n", type_name.to_uppercase()).as_str());
                current_type = Some(type_name.as_str());
            }
            report.push_str(format!("  {}, {}\n", node_name, mbal_per_timestep).as_str());
        }
        if current_type.is_some() {
            report.push_str("\n");
        }

        // Sum in node-name order (not `data`'s type-grouped order): these
        // values nearly cancel to zero, so floating-point addition is not
        // associative here -- summation order must match the pre-refactor
        // behaviour (alphabetical by name) or the total's rounding residual
        // shifts and trips the regression suite's tight tolerance on this line.
        let mut by_name: Vec<&(String, String, f64)> = data.iter().collect();
        by_name.sort_by(|a, b| a.0.cmp(&b.0));
        let total_mbal: f64 = by_name.iter().map(|(_, _, v)| v).sum();

        // Write the total line
        report.push_str("----------------------------------\n");
        report.push_str(format!("TOTAL = {}\n", total_mbal).as_str());
        report.push_str("----------------------------------\n");

        // Return
        report
    }

    /// Prints all the input sources to the console, one column on each line.
    pub fn print_inputs(&self) {
        // Renders a source's identity line, e.g. "Source (file): climate.csv [alias: climate]".
        fn print_source_origin(kind: &str, origin: &SourceOrigin) {
            match origin {
                SourceOrigin::Alias(a) => println!("Source ({}): {}", kind, a),
                SourceOrigin::File { path, alias } => println!(
                    "Source ({}): {}{}",
                    kind,
                    path,
                    alias
                        .as_ref()
                        .map(|a| format!(" [alias: {}]", a))
                        .unwrap_or_default()
                ),
            }
        }
        for source in &self.input_sources {
            match source {
                TimeseriesInputDefinition::Declaration { alias } => {
                    println!("Source (declared, no data): {}", alias);
                }
                TimeseriesInputDefinition::FileDefinition { origin, .. } => {
                    print_source_origin("file", origin);
                }
                TimeseriesInputDefinition::InMemoryDefinition { origin, .. } => {
                    print_source_origin("in-memory", origin);
                }
            }
            let mut i = 0;
            for col in source.columns() {
                println!(
                    "  Input: {} {} {}",
                    i, col.full_colname_path, col.full_colindex_path
                );
                if let Some(alias) = &col.alias {
                    println!(
                        "    Alias: {} (also accessible as {} and {})",
                        alias,
                        col.alias_colname_path.as_ref().unwrap_or(&String::new()),
                        col.alias_colindex_path.as_ref().unwrap_or(&String::new())
                    );
                }
                i += 1;
            }
        }
    }

    /// Result of looking up a named output series in the data cache, checked
    /// against the simulation horizon (`sim_nsteps`). The single place that
    /// defines "populated" for an output — both `collect_output_series` and
    /// `get_output_series` go through this so the rule can't drift between them.
    fn lookup_output_series(&self, name: &str, expected_len: usize) -> OutputLookup<'_> {
        match self.data_cache.get_existing_series_idx(name) {
            None => OutputLookup::NotFound,
            Some(idx) => {
                let ts = self.data_cache.series(idx);
                if ts.values.len() == expected_len {
                    OutputLookup::Populated(ts)
                } else {
                    OutputLookup::WrongLength(ts.values.len())
                }
            }
        }
    }

    /// Collects the output series that are valid to export — those whose length matches the
    /// simulation horizon (`sim_nsteps`). An output declared in `[outputs]` but never
    /// populated by any component (e.g. an invalid recorder) is left empty in the data cache;
    /// such series are silently omitted so that one bad recorder does not fail the whole
    /// export. Returned in the order the outputs are declared.
    pub(crate) fn collect_output_series(&self) -> Vec<&Timeseries> {
        // A run that streams its results holds none of them.
        if self.streaming.0.is_some() {
            return Vec::new();
        }
        let expected_len = self.configuration.sim_nsteps as usize;
        self.outputs
            .iter()
            .filter_map(
                |output_name| match self.lookup_output_series(output_name, expected_len) {
                    OutputLookup::Populated(ts) => Some(ts),
                    OutputLookup::NotFound | OutputLookup::WrongLength(_) => None,
                },
            )
            .collect()
    }

    /// Builds a zero-filled `Timeseries` of the simulation's length, used as
    /// the `missing_ok` stand-in for a requested output that is undeclared,
    /// not found, or the wrong length. Named with whatever casing the caller
    /// originally requested, since there may be no canonical declared name
    /// to fall back on (e.g. an undeclared name).
    fn zero_output_series(&self, requested_name: &str, expected_len: usize) -> Timeseries {
        let mut ts = Timeseries::new(self.configuration.sim_stepsize);
        ts.start_timestamp = self.configuration.sim_start_timestamp;
        ts.name = requested_name.to_string();
        ts.values = vec![0.0; expected_len];
        ts
    }

    /// Output series to export, in declaration order.
    ///
    /// `names = None` selects all declared outputs, silently omitting any that
    /// are unpopulated (see `collect_output_series`). Named series that are
    /// undeclared or unpopulated are an error, unless `missing_ok` is `true`,
    /// in which case such a requested name is instead returned as a
    /// zero-filled series of the simulation's length (see
    /// `zero_output_series`) rather than failing the whole call. Name
    /// matching is case-insensitive throughout. Requesting the same output
    /// more than once is not an error - the returned vector has exactly one
    /// entry per requested name, in request order (i.e. it is never
    /// deduplicated).
    ///
    /// Each returned `Timeseries` carries its *canonical stored* name (see
    /// `Timeseries::name`) - the casing it was registered/declared under -
    /// which may differ from the casing a caller requested it with. Zero-fill
    /// stand-ins carry the requested casing instead, since there may be no
    /// canonical name to use.
    ///
    /// Used for Python bindings.
    pub fn get_output_series(
        &self,
        output_names: Option<Vec<String>>,
        missing_ok: bool,
    ) -> Result<Vec<Timeseries>, OutputLookupError> {
        if let Some(message) = self.no_results_because_streamed() {
            return Err(OutputLookupError::Streamed(message));
        }
        let Some(vec_names) = output_names else {
            return Ok(self.collect_output_series().into_iter().cloned().collect());
        };

        let expected_len = self.configuration.sim_nsteps as usize;
        let names_hash: HashSet<String> =
            HashSet::from_iter(self.outputs.iter().map(|x| x.to_lowercase()));
        let mut vec_ts: Vec<Timeseries> = Vec::with_capacity(vec_names.len());
        for output_name in vec_names {
            if !names_hash.contains(&output_name.to_lowercase()) {
                if missing_ok {
                    vec_ts.push(self.zero_output_series(&output_name, expected_len));
                    continue;
                }
                return Err(OutputLookupError::Undeclared(output_name));
            }
            match self.lookup_output_series(&output_name, expected_len) {
                OutputLookup::Populated(ts) => vec_ts.push(ts.clone()),
                OutputLookup::WrongLength(len) => {
                    if missing_ok {
                        vec_ts.push(self.zero_output_series(&output_name, expected_len));
                        continue;
                    }
                    // Empty is the common, user-caused case (an `[outputs]`
                    // entry naming a series nothing produces); any other
                    // length is a recorder disagreeing with the run.
                    return Err(if len == 0 {
                        OutputLookupError::Unpopulated(output_name)
                    } else {
                        OutputLookupError::WrongLength {
                            name: output_name,
                            actual: len,
                            expected: expected_len,
                        }
                    });
                }
                OutputLookup::NotFound => {
                    if missing_ok {
                        vec_ts.push(self.zero_output_series(&output_name, expected_len));
                        continue;
                    }
                    return Err(OutputLookupError::NotFound(output_name));
                }
            }
        }
        Ok(vec_ts)
    }

    /// Whether `filename` names a format that outputs can be written in. The
    /// name alone decides this, so a caller checks it before a run and does
    /// not lose the run to a name that was never writable (ADR-0021 §6).
    pub fn check_output_name(filename: &str) -> Result<(), String> {
        if oldpixie::is_old_pixie_path(filename) {
            return Err(oldpixie::write_refusal(filename));
        }
        Ok(())
    }

    pub fn write_outputs(&self, filename: &str) -> Result<(), String> {
        Self::check_output_name(filename)?;
        // This comes before anything is written, so that the file the run
        // streamed to is not replaced by an empty one.
        if let Some(message) = self.no_results_because_streamed() {
            return Err(message);
        }
        let vec_ts = self.collect_output_series();

        // The name decides the format: .pxy is Pixie, anything else is CSV
        // (compressed when named .csv.zip or .csv.gz; write_ts keys off the
        // same extension test as the reader).
        if pixie::is_pixie_path(filename) {
            pixie::write_file(filename, &vec_ts, pixie::Codec::DEFAULT)
                .map_err(|e| format!("Could not write file {}: {}", filename, e))
        } else {
            write_ts(filename, vec_ts)
                .map_err(|e| format!("Could not write file {}: {}", filename, String::from(e)))
        }
    }

    /// Save the model's INI document to a file
    /// This preserves the original formatting for unchanged properties
    pub fn save_ini_to_file(&self, path: &str) -> Result<(), String> {
        if let Some(ref ini_doc) = self.ini_document {
            let content = ini_doc.to_string();
            std::fs::write(path, content)
                .map_err(|e| format!("Failed to write INI file '{}': {}", path, e))
        } else {
            Err("Model does not have an attached INI document".to_string())
        }
    }

    /// Get the INI document as a string
    pub fn get_ini_string(&self) -> Result<String, String> {
        if let Some(ref ini_doc) = self.ini_document {
            Ok(ini_doc.to_string())
        } else {
            Err("Model does not have an attached INI document".to_string())
        }
    }
}
