use std::path::PathBuf;
use crate::data_management::constants_cache::CONST_PREFIX;
use crate::hydrology::accounts::account::Account;
use crate::hydrology::accounts::account_manager::{AccountGroup, AccountManager, ACCOUNT_SERIES_FIELDS, GROUP_SERIES_FIELDS};
use crate::hydrology::accounts::account_tree::{duplicate_account_message, is_combination, parse_combination, unknown_account_message, AccountsProperty};
use crate::hydrology::allocation_systems::ras::{water_year_month, DistributeBy, MonthConstant, RasAction, RasSystem, RasTrigger};
use crate::hydrology::crop::{Crop, KcCurve};
use crate::io::csv_io::{csv_string_to_f64_vec, csv_to_string_vec};
use crate::io::error::KalixIoError;
use crate::io::custom_ini_parser::{fold, strip_prefix_ignore_case, IniDocument, IniSection};
use crate::misc::configuration::SaveMethod;
use crate::misc::location::Location;
use crate::model_inputs::DynamicInput;
use crate::model_inputs::dynamic_input;
use crate::numerical::lookup_table::LookupTable;
use crate::numerical::table::Table;
use crate::model::{ExecItem, Model, RasSlotItem, VarBlock, VarDef, VarPhase};
use crate::misc::link_helper::LinkHelper;
use crate::timeseries_input::{SourceOrigin, TimeseriesInputDefinition};
use crate::tid::utils::{date_string_to_u64_flexible, u64_to_date_string_for_step_size};
use crate::misc::misc_functions::{is_valid_variable_name, is_valid_bare_name, is_valid_name_segment, parse_csv_to_bool_option_u8, parse_plain_index, split_list, true_or_false, require_non_empty, format_vec_as_multiline_table, set_property_if_not_empty, set_property_unless_default, format_f64};
use crate::nodes::{NodeEnum, blackhole_node::BlackholeNode, confluence_node::ConfluenceNode, gauge_node::GaugeNode, loss_node::LossNode, splitter_node::SplitterNode, regulated_user_node::RegulatedUserNode, field_node::{FieldNode, CropSlot, crop_slot_property, MAX_CROPS}, unregulated_user_node::UnregulatedUserNode, gr4j_node::Gr4jNode, inflow_node::InflowNode, routing_node::{RoutingNode, RoutingSpec}, sacramento_node::SacramentoNode, storage_node::StorageNode, order_control_node::OrderControlNode, awbm_node::AwbmNode, surm_node::SurmNode, gr4jsg_node::Gr4jsgNode, Node};
use crate::hydrology::rainfall_runoff::gr4j::Gr4Variant;
use crate::hydrology::rainfall_runoff::awbm::AwbmVariant;
use crate::nodes::storage_node::OutletDefinition;
use crate::nodes::storage_node::OutletDefinition::{OutletWithMOLAndCapacity, OutletWithMOL};

const INLET: u8 = 0; //always inlet 0
const DS_1_OUTLET: u8 = 0; //ds_1 is outlet 0
const DS_2_OUTLET: u8 = 1; //ds_2 is outlet 1
const DS_3_OUTLET: u8 = 2; //ds_3 is outlet 2
const DS_4_OUTLET: u8 = 3; //ds_4 is outlet 3



/// The (node type, property) pairs whose declared value is registered into
/// `DataCache::static_properties` at load, making them readable from any
/// expression as `node.<name>.<property>`. Single source of truth: the load
/// pre-pass reads this, and nothing else registers node static properties.
///
/// **Every entry here must name a property the optimiser cannot change.**
/// These values are captured once, from the INI text, and never refreshed —
/// so a property that is also an optimisable parameter would keep reporting
/// its declared value while the run used a candidate value instead, silently.
/// `static_properties_are_disjoint_from_optimisable_params` in
/// `src/tests/test_static_properties.rs` holds the two lists apart.
///
/// Lifting that restriction means refreshing the cache when parameters change
/// (run start, and after each optimiser candidate is applied) rather than
/// filling it at load — see that test for the note.
pub(crate) const NODE_STATIC_F64_PROPERTIES: &[(&str, &str)] = &[
    ("gr4j", "area"),
    ("sacramento", "area"),
    ("awbm", "area"),
    ("surm", "area"),
    ("gr4jsg", "area"),
    ("routing", "x"),
    ("routing", "typical_regulated_flow"),
    ("storage", "initial_volume"),
    ("regulated_user", "order_factor"),
    ("field", "area"),
    ("field", "efficiency"),
];

/// The input a `[data]` line declares: its key, and its value, which is
/// empty for a bare line. See the three forms where the section is read.
pub(crate) fn data_line_origin(key: &str, value: &str) -> SourceOrigin {
    if !value.is_empty() {
        // Aliased file path: the key is the alias, the value is the file path
        SourceOrigin::File { path: value.to_string(), alias: Some(key.to_ascii_lowercase()) }
    } else if is_valid_bare_name(key) {
        // Declared input with no backing data — must be supplied before a
        // run, else configure() rejects it.
        SourceOrigin::Alias(key.to_ascii_lowercase())
    } else {
        // Direct file path (no alias)
        SourceOrigin::File { path: key.to_string(), alias: None }
    }
}

/// Add to `model` the input that one `[data]` line declares.
///
/// This is the one place that decides whether an input is kept or read
/// (ADR-0040). `kept` holds inputs already in memory that the model may take.
/// An input there with the same origin, which is to say the same `[data]`
/// line, is taken as it is: a file is not read again, and data supplied in
/// memory stays. Otherwise a file is read, and a bare alias is declared with
/// no data. `kept` is empty when a model is read for the first time.
fn add_input(
    model: &mut Model,
    origin: SourceOrigin,
    kept: &[&TimeseriesInputDefinition],
) -> Result<(), KalixIoError> {
    if let Some(source) = kept.iter().find(|source| source.origin() == origin) {
        model.input_sources.push((*source).clone());
        return Ok(());
    }
    match origin {
        SourceOrigin::Alias(alias) => model.declare_alias(&alias),
        SourceOrigin::File { path, alias } => {
            model.load_input_data(&path, alias.as_deref())?;
        }
    }
    Ok(())
}

/// Converts INI-doc to Model struct.
/// Returns Model on success, error message on failure.
///
/// # Arguments
/// * `ini_doc` - The parsed INI document
/// * `working_directory` - Optional working directory for resolving relative paths.
///   If None, uses the current working directory.
/// * `kept_inputs` - Inputs already in memory that the model takes in place
///   of reading their files (see `add_input`). Empty when a model is read for
///   the first time.
pub fn ini_doc_to_model_0_0_1(
    ini_doc: IniDocument,
    working_directory: Option<PathBuf>,
    kept_inputs: &[&TimeseriesInputDefinition],
) -> Result<Model, KalixIoError> {

    // Create a new model
    let mut model = Model::new();

    // Set the working directory if provided (before loading any data!)
    if let Some(wd) = working_directory {
        model.working_directory = wd;
    }

    // Store a copy of the ini_doc in the model for later use
    model.ini_document = Some(ini_doc.clone());

    // For building links I need to keep a list of link details, and then create the links
    // after all the nodes are done. The function model.add_link(...) accepts node and outlet
    // indices rather than names. So I'll need to know those indices.
    let mut vec_link_defs: Vec<LinkHelper> = Vec::new();

    // -------------------------------------------------------------------------------------
    // Parsing lookup tables (pre-pass)
    // -------------------------------------------------------------------------------------
    // Tables are parsed before everything else so that node expressions can resolve
    // table.* references regardless of where the [table.*] section sits in the file.
    for ini_section in &ini_doc.sections {
        let section_name = ini_section.name.trim();
        if let Some(table_name) = strip_prefix_ignore_case(section_name, "table.") {
            // Table names follow the same rules as constants, and additionally must not
            // contain '.' so that table.<name>(...) call syntax stays unambiguous.
            if !is_valid_variable_name(table_name) || table_name.contains('.') {
                return Err(KalixIoError::Parse(format!("Error on line {}: Invalid table name '{}'", ini_section.line_number, table_name)));
            }

            let mut ncols: usize = 2;
            let mut bilinear: bool = false;
            let mut values: Option<&str> = None;
            for ini_property in &ini_section.properties {
                let key = &ini_property.key;
                match key.to_lowercase().as_str() {
                    "n_cols" => {
                        ncols = ini_property.value.trim().parse::<usize>()
                            .map_err(|_| KalixIoError::Parse(format!("Error on line {}: n_cols for table '{}' must be an integer, got '{}'",
                                                 ini_property.line_number, table_name, ini_property.value)))?;
                    }
                    "bilinear" => {
                        bilinear = true_or_false(&ini_property.value)
                            .map_err(|_| KalixIoError::Parse(format!("Error on line {}: bilinear for table '{}' must be true or false, got '{}'",
                                                 ini_property.line_number, table_name, ini_property.value)))?;
                    }
                    "values" => values = Some(ini_property.value.as_str()),
                    other => {
                        return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected property '{}' in section '[{}]'",
                                           ini_property.line_number, other, section_name)));
                    }
                }
            }
            let values = values.ok_or(KalixIoError::Validate(format!("Error on line {}: Table '{}' has no 'values' property",
                                              ini_section.line_number, table_name)))?;

            let table = LookupTable::from_ini_data(&table_name.to_ascii_lowercase(), values, ncols, bilinear)
                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_section.line_number, e)))?;
            model.data_cache.tables.insert(table)
                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_section.line_number, e)))?;
        }
    }

    // -------------------------------------------------------------------------------------
    // Parsing crops (pre-pass): position-free declarations a field's crop slots refer to
    // -------------------------------------------------------------------------------------
    for ini_section in &ini_doc.sections {
        let section_name = ini_section.name.trim();
        let Some(crop_name) = strip_prefix_ignore_case(section_name, "crop.") else { continue };
        if !is_valid_bare_name(crop_name) {
            return Err(KalixIoError::Parse(format!("Error on line {}: Invalid crop name '{}' (a letter first, then letters, digits and underscores)", ini_section.line_number, crop_name)));
        }
        let mut root_depth: Option<f64> = None;
        let mut initial_root_depth: Option<f64> = None;
        let mut p: f64 = 0.5;
        let mut kcb: Option<KcCurve> = None;
        let mut season_len: Option<u32> = None;
        for ini_property in &ini_section.properties {
            let key = &ini_property.key;
            let v = require_non_empty(&ini_property.value, key, ini_property.line_number).map_err(KalixIoError::Validate)?;
            match key.to_lowercase().as_str() {
                "root_depth" => root_depth = Some(v.parse::<f64>()
                    .map_err(|_| KalixIoError::Parse(format!("Error on line {}: root_depth must be a number for crop '{}', got '{}'", ini_property.line_number, crop_name, v)))?),
                "initial_root_depth" => initial_root_depth = Some(v.parse::<f64>()
                    .map_err(|_| KalixIoError::Parse(format!("Error on line {}: initial_root_depth must be a number for crop '{}', got '{}'", ini_property.line_number, crop_name, v)))?),
                "p" => p = v.parse::<f64>()
                    .map_err(|_| KalixIoError::Parse(format!("Error on line {}: p must be a number for crop '{}', got '{}'", ini_property.line_number, crop_name, v)))?,
                "kc" => return Err(KalixIoError::Validate(format!("Error on line {}: Crop '{}' has 'kc', a single coefficient; a crop declares its basal coefficient 'kcb' (FAO-56 Table 17). From a Kc table: 0.15 for the initial stage, 0.05 off the mid-season value, 0.05 to 0.10 off the end. See the field docs, 'Coming from a single coefficient'", ini_property.line_number, crop_name))),
                key_lower @ "kcb" => {
                    let curve = if let Ok(constant) = v.parse::<f64>() {
                        KcCurve::Constant(constant)
                    } else {
                        // A table's header, if any, is two labels: a label beside a number would
                        // otherwise be read as a header and the number lost with it
                        let cells = split_list(v)
                            .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        if cells.len() >= 2 && cells[0].parse::<f64>().is_err() && cells[1].parse::<f64>().is_ok() {
                            return Err(KalixIoError::Parse(format!("Error on line {}: {} for crop '{}' starts with one label, '{}'; a table's header is two labels (days, {}) or none", ini_property.line_number, key_lower, crop_name, cells[0], key_lower)));
                        }
                        KcCurve::ByDay(Table::from_csv_string(v, 2, false)
                            .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse {} for crop '{}' as a number or a two-column table: {}", ini_property.line_number, key_lower, crop_name, e)))?)
                    };
                    kcb = Some(curve);
                }
                "season_len" => season_len = Some(v.parse::<u32>()
                    .map_err(|_| KalixIoError::Parse(format!("Error on line {}: season_len must be a whole number of days for crop '{}', got '{}'", ini_property.line_number, crop_name, v)))?),
                other => return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected property '{}' in section '[{}]' (a crop takes root_depth, initial_root_depth, p, kcb and season_len)", ini_property.line_number, other, section_name))),
            }
        }
        let Some(kcb) = kcb else {
            return Err(KalixIoError::Validate(format!("Error on line {}: Crop '{}' has no 'kcb'", ini_section.line_number, crop_name)));
        };
        let crop = Crop {
            name: crop_name.to_ascii_lowercase(),
            root_depth: root_depth.ok_or_else(|| KalixIoError::Validate(format!("Error on line {}: Crop '{}' has no 'root_depth'", ini_section.line_number, crop_name)))?,
            initial_root_depth,
            p,
            kcb,
            season_len,
        };
        crop.validate().map_err(|e| KalixIoError::Validate(format!("Error on line {}: {}", ini_section.line_number, e)))?;
        model.crops.insert(crop).map_err(|e| KalixIoError::Validate(format!("Error on line {}: {}", ini_section.line_number, e)))?;
    }

    // -------------------------------------------------------------------------------------
    // Parsing user-defined functions (pre-pass)
    // -------------------------------------------------------------------------------------
    // Functions are passive — they have no execution time of their own — and may be
    // defined anywhere in the file, even after the nodes that call them. So the [fn]
    // section is parsed before node construction (node expressions are lowered during
    // construction and need the registry populated), mirroring the [table.*] pre-pass
    // above. Placed after tables because fn bodies may call table.*; that resolves at
    // lowering, not at fn parse, so either order works.
    //
    // IniSection.properties is an IndexMap, so this preserves the file's definition
    // order (nice for round-trip). Correctness does not depend on it — functions are
    // order-independent, resolved by name at lowering.
    if let Some(ini_section) = ini_doc.sections.get("fn") {
        for ini_property in &ini_section.properties {
            let key = &ini_property.key;
            model.data_cache.fns.parse_and_insert(key, &ini_property.value)
                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
        }
        // Verify the fn call graph is a DAG (no direct or mutual recursion), once at
        // load — so even an UNUSED cyclic definition is rejected.
        model.data_cache.fns.check_dag()
            .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_section.line_number, e)))?;
    }

    // -------------------------------------------------------------------------------------
    // Parsing account groups (pre-pass)
    // -------------------------------------------------------------------------------------
    // [acc.<group>] sections declare accounts as a headed table — pure nouns, no
    // behaviour (kalix-allocation-components.md §3.1). Parsed pre-pass so nodes
    // (accounts = references) and [ras.*] sections can target accounts and groups
    // regardless of file order. IndexMap iteration preserves file order, so account
    // indices follow declaration order (fill_in_order relies on row order per group).
    // Pairings are collected as names during the pre-pass and resolved once
    // every account exists — a pair may live in a later [acc.*] section.
    let mut pending_pairs: Vec<(usize, String, usize)> = Vec::new(); // (account_idx, pair_name, line)
    for ini_section in &ini_doc.sections {
        let section_name = ini_section.name.trim();
        if let Some(group_written) = strip_prefix_ignore_case(section_name, "acc.") {
            if !is_valid_bare_name(group_written) {
                return Err(KalixIoError::Parse(format!("Error on line {}: Invalid account group name '{}'", ini_section.line_number, group_written)));
            }
            let group_name = group_written.to_ascii_lowercase();
            let group_name = group_name.as_str();
            let mut accounts_prop = None;
            for ini_property in &ini_section.properties {
                let key = &ini_property.key;
                match fold(key).as_ref() {
                    // `accounts` is the only key an [acc.*] section may contain (§3.1):
                    // columns are data; anything behavioural belongs in [ras.*].
                    "accounts" => accounts_prop = Some(ini_property),
                    other => {
                        return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected property '{}' in section '[{}]'. \
                            [acc.*] sections hold only the 'accounts' table; policy belongs in [ras.*] sections.",
                            ini_property.line_number, other, section_name)));
                    }
                }
            }
            let accounts_prop = accounts_prop.ok_or_else(|| KalixIoError::Validate(format!(
                "Error on line {}: Section '[{}]' is missing its 'accounts' table", ini_section.line_number, section_name)))?;

            let table = parse_account_table(&accounts_prop.value, &mut model)
                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", accounts_prop.line_number, e)))?;

            // Group size and initial balance are both static
            let group_size: f64 = table.sizes.iter().sum();
            model.data_cache.static_properties.set_value(
                &format!("acc.{}.size", group_name), group_size);
            let group_initial: f64 = table.initials.iter().sum();
            model.data_cache.static_properties.set_value(
                &format!("acc.{}.initial", group_name), group_initial);

            let mut member_ids = Vec::with_capacity(table.names.len());
            for (row, name) in table.names.iter().enumerate() {
                let account = Account::new(
                    name.clone(),
                    group_name.to_string(), // account_type carries the group name
                    table.sizes[row],
                    table.initials[row],
                    table.debit_factors[row],
                );
                let account_idx = model.account_manager.add_account(account)
                    .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", accounts_prop.line_number, e)))?;
                if let Some(pairs) = &table.pairs {
                    pending_pairs.push((account_idx, pairs[row].clone(), accounts_prop.line_number));
                }
                member_ids.push(account_idx);
            }
            model.account_manager.add_group(AccountGroup {
                name: group_name.to_string(),
                member_ids,
                columns: Vec::new(), // engine-known columns only for now; data columns arrive with the actions that read them
            }).map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_section.line_number, e)))?;
        }
    }

    // Resolve pairings now that every account exists. set_pair validates —
    // the pair must exist (and be an account, not a group), differ from its
    // declarer, and neither account may already be paired — and writes both
    // ends, so self.pair.* reads from either side of the pairing.
    for (account_idx, pair_name, line) in pending_pairs {
        model.account_manager.set_pair(account_idx, &pair_name)
            .map_err(|e| KalixIoError::Validate(format!("Error on line {}: {}", line, e)))?;
    }

    // -------------------------------------------------------------------------------------
    // Pre-pass over the [node.*] sections: check the names, register the static properties
    // -------------------------------------------------------------------------------------
    // A node's static scalar properties must be visible to every expression
    // regardless of file order, the same guarantee the [acc.*] pre-pass above
    // gives accounts. Without this, a [var.*] block (or any other expression)
    // placed before the [node.*] section it references would find nothing
    // registered yet and silently fall back to an unwritten data series
    // instead of resolving the value - see the main per-section loop below,
    // which is where node structs actually get built and would otherwise be
    // the only place this got registered. The single source of truth for
    // which (node type, property) pairs are static lives here; the main loop
    // no longer registers them itself, so there is nothing to keep in sync.
    //
    // Node names are checked here, the first pass over every [node.*] section:
    // the characters allowed. Duplicates, in any case, are refused by the parser.
    //
    // Malformed values are left alone here (silently skipped) rather than
    // reported - the main loop's existing per-property validation reports
    // them properly, with its usual line-numbered error, once it gets there.
    for ini_section in &ini_doc.sections {
        let section_name = ini_section.name.trim();
        let Some(node_name) = strip_prefix_ignore_case(section_name, "node.") else { continue };
        if !is_valid_name_segment(node_name) {
            return Err(KalixIoError::Parse(format!(
                "Error on line {}: Invalid node name '{}'. Node names may contain only letters, digits and underscores.",
                ini_section.line_number, node_name)));
        }
        let Some(node_type) = ini_section.properties.get("type").map(|p| p.value.trim().to_lowercase()) else { continue };
        for ini_property in &ini_section.properties {
            let key = &ini_property.key;
            let key_lower = key.to_lowercase();
            if NODE_STATIC_F64_PROPERTIES.contains(&(node_type.as_str(), key_lower.as_str())) {
                if let Ok(value) = ini_property.value.trim().parse::<f64>() {
                    model.data_cache.static_properties.set_value(
                        &format!("node.{}.{}", node_name.to_ascii_lowercase(), key_lower), value);
                }
            }
        }
    }

    // -------------------------------------------------------------------------------------
    // Collecting [ras.*] sections (parsed in a post-pass)
    // -------------------------------------------------------------------------------------
    // A RAS is one trigger + one action applied to the accounts of one or more
    // target groups (kalix-allocation-components.md §3.3). The sections are
    // collected here (preserving file order — execution order) but *built* after
    // the main loop, because triggers and action arguments may reference
    // constants, which parse below.
    let mut ras_defs: Vec<(String, usize, String, String, String)> = Vec::new();
    for ini_section in &ini_doc.sections {
        let section_name = ini_section.name.trim();
        if let Some(ras_name) = strip_prefix_ignore_case(section_name, "ras.") {
            if !is_valid_bare_name(ras_name) {
                return Err(KalixIoError::Parse(format!("Error on line {}: Invalid RAS name '{}'", ini_section.line_number, ras_name)));
            }
            let mut targets = None;
            let mut trigger = None;
            let mut action = None;
            for ini_property in &ini_section.properties {
                let key = &ini_property.key;
                let v = require_non_empty(&ini_property.value, key, ini_property.line_number).map_err(KalixIoError::Validate)?;
                match key.to_lowercase().as_str() {
                    "targets" => targets = Some(v.to_string()),
                    "trigger" => trigger = Some(v.to_string()),
                    "action" => action = Some(v.to_string()),
                    other => {
                        return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected property '{}' in section '[{}]'. \
                            A RAS has exactly three properties: targets, trigger, action.",
                            ini_property.line_number, other, section_name)));
                    }
                }
            }
            let line = ini_section.line_number;
            let missing = |what: &str| KalixIoError::Validate(
                format!("Error on line {}: Section '[{}]' is missing '{}'", line, section_name, what));
            ras_defs.push((
                ras_name.to_ascii_lowercase(),
                line,
                targets.ok_or_else(|| missing("targets"))?,
                trigger.ok_or_else(|| missing("trigger"))?,
                action.ok_or_else(|| missing("action"))?,
            ));
        }
    }

    // Iterate over the sections of the ini_doc and construct the model as we go.
    // seen_node_section drives the ras-phase var placement rule: assessment
    // blocks must precede the first node, so the file reads as the timestep runs.
    // ras_slot_items collects (line, item) for everything that runs in the ras
    // slot — assessments and [ras.*] sections — so the slot executes in file
    // order, interleaved exactly as written.
    let mut seen_node_section = false;
    let mut ras_slot_items: Vec<(usize, RasSlotItem)> = Vec::new();
    for ini_section in ini_doc.sections {
        let section_name = ini_section.name.trim().to_string();
        let section_key = fold(&section_name).into_owned();

        if section_key == "kalix" {
            // -------------------------------------------------------------------------------------
            // Parsing kalix
            // -------------------------------------------------------------------------------------
            for ini_property in ini_section.properties {
                let name = ini_property.key.clone();
                let name_lower = name.to_lowercase();
                if name_lower == "start" {
                    let timestamp = date_string_to_u64_flexible(ini_property.value.as_str()).map_err(KalixIoError::Parse)?.0;
                    model.configuration.specified_sim_start_timestamp = Some(timestamp);
                } else if name_lower == "end" {
                    let timestamp = date_string_to_u64_flexible(ini_property.value.as_str()).map_err(KalixIoError::Parse)?.0;
                    model.configuration.specified_sim_end_timestamp = Some(timestamp);
                } else if name_lower != "version" {
                    return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected property '{}' in section '[{}]' (it takes start, end and version)",
                        ini_property.line_number, name, section_name)));
                }
            }
        } else if section_key == "data" {
            // -------------------------------------------------------------------------------------
            // Parsing input data
            // -------------------------------------------------------------------------------------
            for ini_property in ini_section.properties {
                let name = ini_property.key.clone();
                // Input entries take three forms:
                // 1. Direct file path: ./path/to/file.csv (value empty, key is the path)
                // 2. Aliased file path: alias = ./path/to/file.csv (value is the path, key is the alias)
                // 3. Alias declaration: alias = <blank> (value empty, key is a bare name)
                //
                // Forms 1 and 3 both have an empty value, and are told apart by
                // the key alone, never by what is on disk: a key that can be a
                // name (a letter, then letters, digits and underscores, in any
                // case) is a declaration, and anything else is a file path. A
                // file with such a name is listed as `./name`.
                let origin = data_line_origin(&name, &ini_property.value);
                add_input(&mut model, origin, kept_inputs)
                    .map_err(|e| e.with_context(&format!("Error on line {}: ", ini_property.line_number)))?;
            }
        } else if section_key == "const" {
            // -------------------------------------------------------------------------------------
            // Parsing constants
            // -------------------------------------------------------------------------------------
            refuse_prefixed_constants(&ini_section)?;
            for ini_property in ini_section.properties {
                // Each key defines a constant, referenced as const.<key>, and each value should be a number
                let name = ini_property.key.clone();
                if !is_valid_variable_name(&name) { Err(KalixIoError::Parse(format!("Error on line {}: Invalid constant name '{}' (start with a letter; use letters, digits, underscores and dots, not ending in a dot)", ini_property.line_number, name)))?; }
                let const_value = ini_property.value.parse::<f64>()
                    .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Value for constant '{}': '{}' is not a number", ini_property.line_number, name, ini_property.value)))?;
                model.data_cache.constants.set_value(&format!("{CONST_PREFIX}{name}"), const_value);
            }
        } else if section_key.starts_with("node.") {
            // -------------------------------------------------------------------------------------
            // Parsing nodes
            // -------------------------------------------------------------------------------------
            seen_node_section = true;

            // Get the name and type
            let node_name = &section_key[5..];
            let self_context = format!("node.{}", node_name);
            let self_ctx = Some(self_context.as_str());
            let node_type = ini_section.properties.get("type")
                .ok_or(KalixIoError::Validate(format!("Error on line {}: Missing 'type'", ini_section.line_number)))?.value.to_lowercase();

            // Now match on the type and do different stuff per type
            let node_enum= match node_type.as_str() {
                "blackhole" => {
                    let mut n = BlackholeNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::BlackholeNode(n)
                }
                "confluence" => {
                    let mut n = ConfluenceNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "harmony_fraction" {
                            n.harmony_fraction = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "regulated" {
                            let names = csv_to_string_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if names.is_empty() || names.len() > 2 {
                                return Err(KalixIoError::Validate(format!(
                                    "Error on line {}: 'regulated' for node '{}' takes one or two upstream node names, got {}",
                                    ini_property.line_number, node_name, names.len())));
                            }
                            if names.len() == 2 && names[0].eq_ignore_ascii_case(&names[1]) {
                                return Err(KalixIoError::Validate(format!(
                                    "Error on line {}: 'regulated' for node '{}' names '{}' twice",
                                    ini_property.line_number, node_name, names[0])));
                            }
                            n.regulated_upstream = names;
                        } else if name_lower == "expected_inflow" {
                            n.expected_inflow_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'", ini_property.line_number, name, node_name)));
                        }
                    }
                    // The fraction only exists where there is genuinely
                    // something to split: one named regulated pathway takes
                    // everything, so a fraction beside it is a contradiction —
                    // and two named pathways need the fraction stated.
                    let harmony_set = !matches!(n.harmony_fraction, DynamicInput::None { .. });
                    if n.regulated_upstream.len() == 1 && harmony_set {
                        return Err(KalixIoError::Validate(format!(
                            "Error on line {}: Node '{}' sets harmony_fraction but names only one 'regulated' pathway — \
                            a single pathway takes all orders, so there is nothing to split",
                            ini_section.line_number, node_name)));
                    }
                    if n.regulated_upstream.len() == 2 && !harmony_set {
                        return Err(KalixIoError::Validate(format!(
                            "Error on line {}: Node '{}' names two 'regulated' pathways but no harmony_fraction — \
                            state the fraction of orders sent to the first",
                            ini_section.line_number, node_name)));
                    }
                    NodeEnum::ConfluenceNode(n)
                }
                "gauge" => {
                    let mut n = GaugeNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "force_flow" {
                            n.force_flow_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "reference_flow" {
                            n.reference_flow_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::GaugeNode(n)
                }
                "order_control" => {
                    let mut n = OrderControlNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "delay_order_steps" {
                            n.delay_order_steps = v.parse::<usize>().map_err(|_|
                                KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': required non-negative integer",
                                        ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "min_order" {
                            n.min_order_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "max_order" {
                            n.max_order_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "set_order" {
                            n.set_order_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                               ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::OrderControlNode(n)
                }
                "gr4j" => {
                    let mut n = Gr4jNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area_km2 = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "variant" {
                            // Model formulation. Absent/"gr4j" => classic daily; "gr4h" => sub-daily.
                            // Set the field directly; gr4j_model.initialize() (called during model
                            // init) derives the variant-specific constants from it.
                            n.gr4j_model.variant = match v.to_lowercase().as_str() {
                                "gr4j" => Gr4Variant::Gr4j,
                                "gr4h" => Gr4Variant::Gr4h,
                                _ => return Err(KalixIoError::Parse(format!("Error on line {}: Unknown gr4j variant '{}' for node '{}' (expected 'gr4j' or 'gr4h')",
                                                        ini_property.line_number, v, node_name))),
                            };
                        } else if name_lower == "params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 4 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: GR4J params must have 4 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.gr4j_model.x1 = params[0];
                            n.gr4j_model.x2 = params[1];
                            n.gr4j_model.x3 = params[2];
                            n.gr4j_model.x4 = params[3];
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::Gr4jNode(n)
                }
                "gr4jsg" => {
                    let mut n = Gr4jsgNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "tmax" {
                            n.tmax_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "tmin" {
                            n.tmin_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area_km2 = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 4 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: GR4JSG params must have 4 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.gr4jsg_model.gr4j.x1 = params[0];
                            n.gr4jsg_model.gr4j.x2 = params[1];
                            n.gr4jsg_model.gr4j.x3 = params[2];
                            n.gr4jsg_model.gr4j.x4 = params[3];
                        } else if name_lower == "snow_params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 5 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: GR4JSG snow_params must have 5 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.gr4jsg_model.tfrac = params[0];
                            n.gr4jsg_model.taccum = params[1];
                            n.gr4jsg_model.m_rainfall = params[2];
                            n.gr4jsg_model.base_rainfall = params[3];
                            n.gr4jsg_model.m_nonrainfall = params[4];
                        } else if name_lower == "ice_params" {
                            // Declaring ice_params is what gives the node a glacier.
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 5 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: GR4JSG ice_params must have 5 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.gr4jsg_model.glacier = true;
                            n.gr4jsg_model.initial_ice = params[0];
                            n.gr4jsg_model.ddfi = params[1];
                            n.gr4jsg_model.tmelt = params[2];
                            n.gr4jsg_model.return_flow = params[3];
                            n.gr4jsg_model.accumulation = params[4];
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::Gr4jsgNode(n)
                }
                "awbm" => {
                    let mut n = AwbmNode::new();
                    n.name = node_name.to_string();
                    // `params` is applied after the loop because its length depends on `variant`,
                    // and the two properties may appear in either order.
                    let mut awbm_params: Option<(Vec<f64>, usize)> = None;
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number)
                            .map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET));
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area_km2 = v.parse::<f64>().map_err(|_| KalixIoError::Parse(format!(
                                "Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                ini_property.line_number, name, node_name
                            )))?;
                        } else if name_lower == "variant" {
                            // Model formulation. Absent/"awbm" => Boughton's daily AWBM; "two_tap" => Hydro Tasmania's two-tap groundwater store.
                            n.awbm_model.variant = AwbmVariant::from_name(v).ok_or_else(|| KalixIoError::Parse(format!(
                                "Error on line {}: Unknown awbm variant '{}' for node '{}' (expected 'awbm' or 'two_tap')",
                                ini_property.line_number, v, node_name
                            )))?;
                        } else if name_lower == "cap_ave" {
                            n.cap_ave_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            awbm_params = Some((params, ini_property.line_number));
                        } else {
                            return Err(KalixIoError::Validate(format!(
                                "Error on line {}: Unexpected parameter '{}' for node '{}'",
                                ini_property.line_number, name, node_name
                            )));
                        }
                    }
                    if let Some((params, line_number)) = awbm_params {
                        let expected = n.awbm_model.variant.parameter_count();
                        if params.len() != expected {
                            return Err(KalixIoError::Parse(format!(
                                "Error on line {}: AWBM ({}) params must have {} values, got {}",
                                line_number, n.awbm_model.variant.as_name(), expected, params.len()
                            )));
                        }
                        n.awbm_model.set_params_by_vec(&params);
                    }
                    NodeEnum::AwbmNode(n)
                }
                "surm" => {
                    let mut n = SurmNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number)
                            .map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET));
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area_km2 = v.parse::<f64>().map_err(|_| KalixIoError::Parse(format!(
                                "Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                ini_property.line_number, name, node_name
                            )))?;
                        } else if name_lower == "params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 9 {
                                return Err(KalixIoError::Parse(format!(
                                    "Error on line {}: SURM params must have 9 values, got {}",
                                    ini_property.line_number, params.len()
                                )));
                            }
                            n.surm_model.set_params_by_vec(&params);
                        } else {
                            return Err(KalixIoError::Validate(format!(
                                "Error on line {}: Unexpected parameter '{}' for node '{}'",
                                ini_property.line_number, name, node_name
                            )));
                        }
                    }
                    NodeEnum::SurmNode(n)
                }
                "inflow" => {
                    let mut n = InflowNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "inflow" {
                            n.inflow_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "expected_inflow" {
                            n.expected_inflow_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::InflowNode(n)
                }
                "loss" => {
                    let mut n = LossNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "table" {
                            n.loss_table = Table::from_csv_string(v, 2, false)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse loss table for node '{}': {}",
                                                                         ini_property.line_number, node_name, e)))?;
                        } else if name_lower == "loss_rate" {
                            n.loss_rate = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::LossNode(n)
                }
                "routing" => {
                    // The properties fill a spec; the spec chooses the variant.
                    let section_line_number = ini_section.line_number;
                    let mut spec = RoutingSpec::new(node_name);
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            spec.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&spec.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "lag" {
                            spec.lag = v.parse::<usize>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': required non-negative integer",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "n_divs" {
                            spec.n_divs = v.parse::<usize>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': required non-negative integer",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "x" {
                            spec.x = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "nlm" {
                            let all_values = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if all_values.len() != 2 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: Expected two values, k and m.", ini_property.line_number)));
                            }
                            spec.nlm = Some((all_values[0], all_values[1]));
                        } else if name_lower == "pwl" {
                            // A two-column table (index flow, travel time), read like every
                            // other node table so an optional header row is accepted (issue #266:
                            // the IDE's table editor writes one, and the engine rejected it).
                            let table = Table::from_csv_string(v, 2, false)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse pwl table for node '{}': {}",
                                                   ini_property.line_number, node_name, e)))?;
                            let nrows = table.nrows();
                            if nrows > 32 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: Pwl table must contain no more than 32 rows but found {}",
                                                   ini_property.line_number, nrows)));
                            } else if nrows < 1 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: Pwl table must contain at least one row",
                                                   ini_property.line_number)));
                            }
                            let index_flows: Vec<f64> = (0..nrows).map(|r| table.get_value(r, 0)).collect();
                            let index_times: Vec<f64> = (0..nrows).map(|r| table.get_value(r, 1)).collect();
                            spec.pwl = Some((index_flows, index_times));
                        } else if name_lower == "evap" {
                            spec.evap = Some(DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?);
                        } else if name_lower == "dimensions" {
                            spec.dimensions = Some(Table::from_csv_string(v, 3, false)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse dimensions for node '{}': {}",
                                                     ini_property.line_number, node_name, e)))?);
                        } else if name_lower == "typical_regulated_flow" {
                            spec.typical_regulated_flow = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    spec.into_node()
                        .map_err(|e| KalixIoError::Validate(format!("Error on line {}: {}", section_line_number, e)))?
                }
                "sacramento" => {
                    let mut n = SacramentoNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area_km2 = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "params" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() < 17 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: Sacramento params must have 17 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.sacramento_model.set_params_by_vec(params);
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::SacramentoNode(n)
                }
                "splitter" => {
                    let mut n = SplitterNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "ds_2" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_2_OUTLET, INLET))
                        } else if name_lower == "table" {
                            n.splitter_table = Table::from_csv_string(v, 2, false)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse splitter table for node '{}': {}",
                                                     ini_property.line_number, node_name, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::SplitterNode(n)
                }
                "storage" => {
                    let mut n = StorageNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "ds_2" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_2_OUTLET, INLET))
                        } else if name_lower == "ds_3" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_3_OUTLET, INLET))
                        } else if name_lower == "ds_4" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_4_OUTLET, INLET))
                        } else if let Some(ds_num) = name_lower.strip_prefix("ds_")
                            .and_then(|s| s.strip_suffix("_outlet"))
                            .and_then(parse_plain_index) {
                            if ds_num < 1 || ds_num > n.outlet_definition.len() {
                                return Err(KalixIoError::Validate(format!(
                                    "Error on line {}: outlet index in '{}' must be between 1 and {}",
                                    ini_property.line_number, name, n.outlet_definition.len()
                                )));
                            }
                            let params = csv_string_to_f64_vec(v).map_err(KalixIoError::Parse)?;
                            let i_outlet = ds_num - 1;
                            match params.len() {
                                0 => n.outlet_definition[i_outlet] = OutletDefinition::None,
                                1 => n.outlet_definition[i_outlet] = OutletWithMOL(params[0]),
                                2 => {
                                    if params[1].is_nan() || !params[1].is_finite() || params[1] < 0.0 {
                                        return Err(KalixIoError::Validate(format!(
                                            "Error on line {}: outlet capacity must be finite and non-negative (found {}).",
                                            ini_property.line_number, params[1])));
                                    }
                                    n.outlet_definition[i_outlet] = OutletWithMOLAndCapacity(params[0], params[1]);
                                }
                                len if len % 2 == 0 => {
                                    // Rating table: (level, capacity) pairs. Capacity
                                    // interpolates linearly in level between points and
                                    // holds flat beyond the ends; a repeated level is an
                                    // explicit step.
                                    let pairs: Vec<(f64, f64)> = params
                                        .chunks_exact(2)
                                        .map(|c| (c[0], c[1]))
                                        .collect();
                                    for w in pairs.windows(2) {
                                        if w[1].0.is_nan() || w[1].0 < w[0].0 {
                                            return Err(KalixIoError::Validate(format!(
                                                "Error on line {}: outlet rating levels must be non-decreasing (found {} after {}).",
                                                ini_property.line_number, w[1].0, w[0].0)));
                                        }
                                        // Decreasing capacity (e.g. gate submergence) is not
                                        // supported: it can create multiple equilibria in the
                                        // storage solve.
                                        if w[1].1 < w[0].1 {
                                            return Err(KalixIoError::Validate(format!(
                                                "Error on line {}: outlet rating capacities must be non-decreasing (found {} after {}).",
                                                ini_property.line_number, w[1].1, w[0].1)));
                                        }
                                    }
                                    for &(lev, cap) in &pairs {
                                        if lev.is_nan() || cap.is_nan() || cap < 0.0 || !cap.is_finite() {
                                            return Err(KalixIoError::Validate(format!(
                                                "Error on line {}: outlet rating capacities must be finite and non-negative (found level {}, capacity {}).",
                                                ini_property.line_number, lev, cap)));
                                        }
                                    }
                                    n.outlet_definition[i_outlet] = OutletDefinition::OutletWithRatingTable(pairs);
                                }
                                _ => return Err(KalixIoError::Validate(format!(
                                    "Error on line {}: outlet rating table must have an even number of values (level, capacity pairs).",
                                    ini_property.line_number))),
                            }
                        } else if let Some(ds_num) = name_lower.strip_prefix("ds_")
                            .and_then(|s| s.strip_suffix("_force_release"))
                            .and_then(parse_plain_index) {
                            if ds_num < 1 || ds_num > n.ds_force_release_input.len() {
                                return Err(KalixIoError::Validate(format!(
                                    "Error on line {}: outlet index in '{}' must be between 1 and {}",
                                    ini_property.line_number, name, n.ds_force_release_input.len()
                                )));
                            }
                            let i_outlet = ds_num - 1;
                            n.ds_force_release_input[i_outlet] = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "evap" {
                            n.evap_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "rain" {
                            n.rain_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "seep" {
                            n.seep_mm_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "pond_demand" {
                            n.pond_demand_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "target_level" {
                            n.target_level = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "target_volume" {
                            n.target_volume = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "forecast_volume_adjustment" {
                            n.forecast_volume_adjustment = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "dimensions" {
                            n.dimensions = Table::from_csv_string(v, 4, false)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: Could not parse dimensions table for node '{}': {}",
                                                     ini_property.line_number, node_name, e)))?;
                        } else if name_lower == "initial_volume" {
                            n.vol_initial = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: Invalid '{}' value for node '{}': not a valid number",
                                                     ini_property.line_number, name, node_name)))?;
                        } else if name_lower == "order_through" {
                            // One value, with the one trailing comma any list may have
                            n.order_through = match split_list(v).as_deref() {
                                Ok([one]) => true_or_false(one),
                                _ => Err(format!("Expected 'true' or 'false': {}", v)),
                            }.map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "exists" {
                            n.exists = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "forced_level" {
                            n.forced_level_input = DynamicInput::from_string(v, &mut model.data_cache, false, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::StorageNode(n)
                }
                "unregulated_user" => {
                    let mut n = UnregulatedUserNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "ds_2" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_2_OUTLET, INLET));
                        } else if name_lower == "ds_3" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_3_OUTLET, INLET));
                        } else if name_lower == "ds_4" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_4_OUTLET, INLET));
                        } else if name_lower == "demand" {
                            n.demand_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "accounts" {
                            match read_accounts_property(v, node_name, &model.account_manager)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))? {
                                AccountsProperty::List(account_idxs) => n.register_accounts(account_idxs),
                                AccountsProperty::Tree(account_tree) => n.register_account_tree(account_tree),
                            }
                        } else if name_lower == "annual_cap" {
                            let params = csv_string_to_f64_vec(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            if params.len() != 2 {
                                return Err(KalixIoError::Parse(format!("Error on line {}: User 'annual_cap' must have 2 values, got {}",
                                                   ini_property.line_number, params.len())));
                            }
                            n.annual_cap = Some(params[0]);
                            n.annual_cap_reset_month = params[1] as u8;
                        } else if name_lower == "pump" {
                            n.pump_capacity = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "flow_threshold" {
                            n.flow_threshold = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "demand_carryover" {
                            (n.demand_carryover_allowed, n.demand_carryover_reset_month) = parse_csv_to_bool_option_u8(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                              ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::UnregulatedUserNode(n)
                }
                "regulated_user" => {
                    let mut n = RegulatedUserNode::new();
                    n.name = node_name.to_string();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "ds_2" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_2_OUTLET, INLET));
                        } else if name_lower == "ds_3" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_3_OUTLET, INLET));
                        } else if name_lower == "ds_4" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_4_OUTLET, INLET));
                        } else if name_lower == "order" {
                            n.order_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "pump" {
                            n.pump_capacity = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "opportunistic_demand" {
                            n.opportunistic_demand = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "order_factor" {
                            n.order_factor = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: order_factor must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "accounts" {
                            match read_accounts_property(v, node_name, &model.account_manager)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))? {
                                AccountsProperty::List(account_idxs) => n.register_accounts(account_idxs),
                                AccountsProperty::Tree(account_tree) => n.register_account_tree(account_tree),
                            }
                        } else if name_lower == "order_accounts" {
                            if is_combination(v) {
                                return Err(KalixIoError::Parse(format!("Error on line {}: Node '{}': 'order_accounts' is a plain list; \
                                    '|', '&' and parentheses are accepted in 'accounts' only", ini_property.line_number, node_name)));
                            }
                            let account_idxs = resolve_account_references(v, &model.account_manager)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                            n.register_order_accounts(account_idxs);
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                               ini_property.line_number, name, node_name)));
                        }
                    }
                    NodeEnum::RegulatedUserNode(n)
                }
                "field" => {
                    let mut n = FieldNode::new();
                    n.name = node_name.to_string();
                    // Crop slot properties, `crop_N` and its `crop_N_...`, in any order: (N, suffix, value, line)
                    let mut slot_props: Vec<(usize, &str, String, usize)> = Vec::new();
                    for ini_property in ini_section.properties {
                        let name = ini_property.key.clone();
                        let name_lower = name.to_lowercase();
                        let v = require_non_empty(&ini_property.value, &name, ini_property.line_number).map_err(KalixIoError::Validate)?;
                        if name_lower == "loc" {
                            n.location = Location::from_str(v)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "type" {
                            // Skipping this
                        } else if name_lower == "ds_1" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_1_OUTLET, INLET))
                        } else if name_lower == "ds_2" {
                            vec_link_defs.push(LinkHelper::new_from_names(&n.name, v, DS_2_OUTLET, INLET))
                        } else if name_lower == "rain" {
                            n.rain_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "evap" {
                            n.evap_input = DynamicInput::from_string(v, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", ini_property.line_number, e)))?;
                        } else if name_lower == "area" {
                            n.area = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: area must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "available_water" {
                            n.available_water = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: available_water must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "initial_depletion" {
                            n.initial_depletion = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: initial_depletion must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "interception" {
                            n.interception = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: interception must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "return_fraction" {
                            n.return_fraction = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: return_fraction must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "efficiency" {
                            n.efficiency = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: efficiency must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "curve_number" {
                            n.curve_number = Some(v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: curve_number must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?);
                        } else if name_lower == "tew" {
                            n.tew = Some(v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: tew must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?);
                        } else if name_lower == "rew" {
                            n.rew = Some(v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: rew must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?);
                        } else if name_lower == "kc_max" {
                            n.kc_max = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: kc_max must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "wetted_fraction" {
                            n.wetted_fraction = v.parse::<f64>()
                                .map_err(|_| KalixIoError::Parse(format!("Error on line {}: wetted_fraction must be a number for node '{}', got '{}'", ini_property.line_number, node_name, v)))?;
                        } else if name_lower == "fallow" {
                            let idx = model.crops.get_idx(v)
                                .ok_or_else(|| KalixIoError::Validate(format!("Error on line {}: No crop '{}' is declared for the fallow of node '{}' (a [crop.{}] section)", ini_property.line_number, v, node_name, v)))?;
                            n.fallow = Some(model.crops.get(idx).clone());
                        } else if let Some((slot_n, suffix)) = crop_slot_property(&name_lower) {
                            if slot_n < 1 || slot_n > MAX_CROPS {
                                return Err(KalixIoError::Validate(format!("Error on line {}: '{}' for node '{}': crop slots are numbered crop_1 to crop_{}", ini_property.line_number, name, node_name, MAX_CROPS)));
                            }
                            slot_props.push((slot_n, suffix, v.to_string(), ini_property.line_number));
                        } else {
                            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected parameter '{}' for node '{}'",
                                               ini_property.line_number, name, node_name)));
                        }
                    }
                    // Build the slots in order, without gaps
                    let n_slots = slot_props.iter().map(|p| p.0).max().unwrap_or(0);
                    for slot_n in 1..=n_slots {
                        let props: Vec<&(usize, &str, String, usize)> = slot_props.iter().filter(|p| p.0 == slot_n).collect();
                        let Some(crop_prop) = props.iter().find(|p| p.1.is_empty()) else {
                            let line = props.first().map(|p| p.3).unwrap_or(ini_section.line_number);
                            return Err(KalixIoError::Validate(format!("Error on line {}: Node '{}' has crop_{} properties but no crop_{} = <crop>; slots are numbered from 1 without gaps", line, node_name, slot_n, slot_n)));
                        };
                        let idx = model.crops.get_idx(&crop_prop.2)
                            .ok_or_else(|| KalixIoError::Validate(format!("Error on line {}: No crop '{}' is declared for crop_{} of node '{}' (a [crop.{}] section)", crop_prop.3, crop_prop.2, slot_n, node_name, crop_prop.2)))?;
                        let mut slot = CropSlot::new(model.crops.get(idx).clone());
                        for p in &props {
                            if p.1.is_empty() { continue; }
                            let input = DynamicInput::from_string(&p.2, &mut model.data_cache, true, self_ctx)
                                .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", p.3, e)))?;
                            match p.1 {
                                "_plant" => slot.plant_input = input,
                                "_order" => slot.order_input = input,
                                "_viable_area" => slot.viable_area_input = Some(input),
                                "_kc_multiplier" => slot.kc_multiplier_input = input,
                                other => unreachable!("crop_slot_property only returns CROP_SLOT_PROPERTIES, got {other}"),
                            }
                        }
                        n.slots.push(slot);
                    }
                    NodeEnum::FieldNode(n)
                }
                _ => {
                    let line_number = match ini_section.properties.get("type") {
                        Some(ini_property) => ini_property.line_number,
                        None => ini_section.line_number,
                    };
                    return Err(KalixIoError::Parse(format!("Error on line {}: Unknown node type '{}'",  line_number, node_type)))
                }
            };
            model.add_node(node_enum);
        } else if section_key == "outputs" {
            // -------------------------------------------------------------------------------------
            // Parsing outputs
            // -------------------------------------------------------------------------------------
            for ini_property in ini_section.properties {
                let name = ini_property.key.clone();
                // Each property is a model result we want to record. Only its
                // layout is checked: an output nothing writes is not an error.
                let well_formed = name.contains('.') && name.split('.').all(is_valid_name_segment);
                if !well_formed {
                    return Err(KalixIoError::Parse(format!(
                        "Error on line {}: Invalid output '{}'. Expected dot-separated names of letters, digits and underscores, e.g. node.<name>.<output>.",
                        ini_property.line_number, name)));
                }
                model.outputs.push(name);
            }
        } else if section_key.starts_with("var.") {
            // -------------------------------------------------------------------------------------
            // Var blocks: published calculations, ACTIVE at this file position
            // (structured_expressions_design.md §9). Unlike tables and fns,
            // their position among the node sections is part of their meaning:
            // they execute here, reading anything computed above.
            // -------------------------------------------------------------------------------------
            let block_name = &section_key[4..];
            if !is_valid_bare_name(block_name) {
                return Err(KalixIoError::Parse(format!("Error on line {}: Invalid var block name '{}'",
                                   ini_section.line_number, block_name)));
            }

            // Phase: 'flow' (default) runs at file position in the flow pass;
            // 'ras' runs in the assessment slot at the top of the step, before
            // the [ras.*] sections, and must precede the first node — the file
            // then reads exactly as the timestep runs (ADR-0005 §1
            // extended to the whole step). 'order' runs at file position in
            // the order phase, which walks the file bottom-up.
            let mut phase = VarPhase::Flow;
            let mut phase_explicit: Option<String> = None;
            if let Some(p) = ini_section.properties.get("phase") {
                match p.value.trim().to_lowercase().as_str() {
                    "flow" => phase_explicit = Some(p.value.trim().to_string()),
                    "ras" => {
                        if seen_node_section {
                            return Err(KalixIoError::Validate(format!(
                                "Error on line {}: [{}] declares phase = ras but appears after the \
                                 first node section. Assessment blocks run at the top of the step, \
                                 before the [ras.*] sections — place them before the nodes so the \
                                 file reads as the timestep runs.",
                                p.line_number, section_name)));
                        }
                        phase = VarPhase::Ras;
                        phase_explicit = Some(p.value.trim().to_string());
                    }
                    "order" => {
                        phase = VarPhase::Order;
                        phase_explicit = Some(p.value.trim().to_string());
                    }
                    other => {
                        return Err(KalixIoError::Parse(format!(
                            "Error on line {}: invalid phase '{}' for [{}] (expected 'ras', 'flow' or 'order')",
                            p.line_number, other, section_name)));
                    }
                }
            }

            // Register the var definitions in this block.
            let mut defs: Vec<VarDef> = Vec::new();
            for ini_property in &ini_section.properties {
                let key = &ini_property.key;
                if key.eq_ignore_ascii_case("phase") {
                    continue;
                }
                if !is_valid_bare_name(key) {
                    return Err(KalixIoError::Parse(format!("Error on line {}: Invalid var name '{}' in [{}]",
                                       ini_property.line_number, key, section_name)));
                }

                let series_name = format!("var.{}.{}", block_name, key).to_lowercase();
                // The block's own output series: registered before lowering
                // the expression, so a self-reference with a [-1, default]
                // offset resolves to the same series. A reference from above
                // the block may have registered it already; it is the same
                // series. (No duplicate check: block names and keys are
                // lowercase, and the parser refuses a repeated section or key.)
                let series_idx = model.data_cache.get_or_add_new_series(&series_name, false);
                model.data_cache.mark_written(series_idx);

                // `this[-1, 0]` is the var's own series (ADR-0006
                // §2.8): expanded textually in the definition's own text, so
                // the state idiom survives a rename without editing its
                // internal self-references.
                let expanded = dynamic_input::expand_var_this(
                    &ini_property.value, &series_name)
                    .map_err(|e| KalixIoError::Parse(format!("Error on line {}: in '{}': {}",
                                         ini_property.line_number, key, e)))?;

                let input = DynamicInput::from_string(
                    &expanded, &mut model.data_cache, true, None)
                    .map_err(|e| KalixIoError::Parse(format!("Error on line {}: in '{}': {}",
                                         ini_property.line_number, key, e)))?;

                defs.push(VarDef {
                    key: key.to_ascii_lowercase(),
                    series_idx,
                    input,
                    original: ini_property.value.clone(),
                });
            }

            let vb_idx = model.add_var_block(VarBlock {
                name: block_name.to_string(),
                defs,
                phase,
                phase_explicit,
            });
            if phase == VarPhase::Ras {
                ras_slot_items.push((ini_section.line_number, RasSlotItem::VarBlock(vb_idx)));
            }
        } else if section_key.starts_with("table.") {
            // -------------------------------------------------------------------------------------
            // Lookup tables — already parsed in the pre-pass above
            // -------------------------------------------------------------------------------------
        } else if section_key.starts_with("crop.") {
            // -------------------------------------------------------------------------------------
            // Crops — already parsed in the pre-pass above
            // -------------------------------------------------------------------------------------
        } else if section_key.starts_with("acc.") {
            // -------------------------------------------------------------------------------------
            // Account groups — already parsed in the pre-pass above
            // -------------------------------------------------------------------------------------
        } else if section_key.starts_with("ras.") {
            // -------------------------------------------------------------------------------------
            // Resource allocation systems — collected above, built in the post-pass below
            // -------------------------------------------------------------------------------------
        } else if section_key == "fn" {
            // -------------------------------------------------------------------------------------
            // User-defined functions — already parsed in the pre-pass above
            // -------------------------------------------------------------------------------------
        } else if section_key == "inputs" {
            // -------------------------------------------------------------------------------------
            // Renamed section — helpful error (every model predating the rename has this)
            // -------------------------------------------------------------------------------------
            return Err(KalixIoError::Validate(format!("Error on line {}: The '[inputs]' section was renamed to '[data]' \
                (matching the 'data.' reference prefix). Rename the section header; the file paths and \
                'data.*' references inside it are unchanged.", ini_section.line_number)));
        } else {
            // -------------------------------------------------------------------------------------
            // Unexpected section
            // -------------------------------------------------------------------------------------
            return Err(KalixIoError::Validate(format!("Error on line {}: Unexpected section '{}'", ini_section.line_number, section_name)));
        }
    }

    // -------------------------------------------------------------------------------------
    // Create all the links
    // -------------------------------------------------------------------------------------
    for link_helper in vec_link_defs {
        let from_node_idx = model.get_node_idx(&link_helper.from_node_name)
            .ok_or_else(|| KalixIoError::Validate(
                format!("Node '{}' not found", link_helper.from_node_name)))?;
        let to_node_idx = model.get_node_idx(&link_helper.to_node_name)
            .ok_or_else(|| KalixIoError::Validate(
                format!("Node '{}' not found", link_helper.to_node_name)))?;
        model.add_link(from_node_idx, to_node_idx, link_helper.from_outlet, link_helper.to_inlet);
    }

    // -------------------------------------------------------------------------------------
    // Building [ras.*] systems (post-pass: constants and groups are now loaded)
    // -------------------------------------------------------------------------------------
    for (ras_name, line, targets_str, trigger_str, action_str) in ras_defs {
        if model.ras_systems.iter().any(|r| r.name.eq_ignore_ascii_case(&ras_name)) {
            return Err(KalixIoError::Validate(format!("Error on line {}: RAS '{}' declared more than once", line, ras_name)));
        }
        // Resolve targets: one or more acc.<group> references, flattened to
        // member accounts in group-then-row order
        let mut target_account_ids = Vec::new();
        let mut target_group_ids: Vec<usize> = Vec::new();
        let targets = csv_to_string_vec(&targets_str)
            .map_err(|e| KalixIoError::Parse(format!("Error on line {}: {}", line, e)))?;
        for t in targets {
            let lower = t.to_lowercase();
            let group_name = lower.strip_prefix("acc.").ok_or_else(|| KalixIoError::Parse(format!(
                "Error on line {}: RAS target '{}' must be an account group reference like 'acc.<group>'", line, t)))?;
            let group_idx = model.account_manager.get_group_idx(group_name).ok_or_else(|| KalixIoError::Validate(format!(
                "Error on line {}: Unknown account group '{}' in RAS targets", line, t)))?;
            // Once each: a group named twice would act on its accounts twice,
            // and distribute would count their weight twice (ADR-0019 §4).
            if target_group_ids.contains(&group_idx) {
                return Err(KalixIoError::Validate(format!(
                    "Error on line {}: RAS target '{}' is named more than once", line, t)));
            }
            target_group_ids.push(group_idx);
            target_account_ids.extend(model.account_manager.get_group(group_idx).unwrap().member_ids.iter().copied());
        }
        let trigger = parse_ras_trigger(&trigger_str, &mut model, line)
            .map_err(KalixIoError::Parse)?;
        let parsed_action = parse_ras_action(&action_str, &mut model, line)
            .map_err(KalixIoError::Parse)?;
        // A self.pair.* read goes through the target's pairing, so an
        // unpaired target is a configuration hole. Refuse it loudly at load
        // rather than handing the expression NaN at every firing.
        if parsed_action.uses_pair {
            for &idx in &target_account_ids {
                let account = model.account_manager.get_account(idx).unwrap();
                if account.pair.is_none() {
                    return Err(KalixIoError::Validate(format!(
                        "Error on line {}: RAS '{}' reads self.pair.* but target account '{}' is not paired \
                        (no 'pair' column names it or is declared on it)",
                        line, ras_name, account.name)));
                }
            }
        }
        // Scratch for a distribute action, sized here so a firing never allocates.
        let distribute_weights = match parsed_action.action {
            RasAction::Distribute(..) => vec![0.0; target_account_ids.len()],
            _ => Vec::new(),
        };
        ras_slot_items.push((line, RasSlotItem::Ras(model.ras_systems.len())));
        model.ras_systems.push(RasSystem {
            name: ras_name,
            target_account_ids,
            trigger,
            action: parsed_action.action,
            self_slots: parsed_action.self_slots,
            targets_original: targets_str,
            trigger_original: trigger_str,
            action_original: action_str,
            recorder_idx_fired: None,
            recorder_idx_pct: None,
            recorder_idx_amount: None,
            recorder_idx_undistributed: None,
            last_pct: 0.0,
            last_amount: 0.0,
            last_undistributed: 0.0,
            distribute_weights,
        });
    }

    // The ras slot executes in file order: sort the collected assessments and
    // sections by their section line and hand the sequence to the model.
    ras_slot_items.sort_by_key(|&(line, _)| line);
    model.ras_slot = ras_slot_items.into_iter().map(|(_, item)| item).collect();

    // -------------------------------------------------------------------------------------
    // Warn on paired accounts no user draws on
    // -------------------------------------------------------------------------------------
    // A paired account (typically a carryover pool) in no user node's
    // accounts list would be credited and never used — almost certainly a
    // missing list entry. A warning rather than an error: a deliberately
    // idle account is legal. Checked from the declaring side so each pairing
    // is inspected once, in both directions.
    {
        let mut drawn_on: Vec<usize> = Vec::new();
        for node in &model.nodes {
            match node {
                NodeEnum::UnregulatedUserNode(n) => drawn_on.extend(n.accounts()),
                NodeEnum::RegulatedUserNode(n) => drawn_on.extend(n.accounts()),
                _ => {}
            }
        }
        for group in model.account_manager.groups() {
            for &idx in &group.member_ids {
                let account = model.account_manager.get_account(idx).unwrap();
                if !account.pair_declared { continue; }
                let pair_idx = account.pair.unwrap();
                for (a, b) in [(idx, pair_idx), (pair_idx, idx)] {
                    if !drawn_on.contains(&a) {
                        let undrawn = model.account_manager.get_account(a).unwrap();
                        let other = model.account_manager.get_account(b).unwrap();
                        eprintln!("Warning: paired account '{}' (pair of '{}') is not in any user node's accounts list",
                            undrawn.name, other.name);
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------------------
    // Validate acc.* series references
    // -------------------------------------------------------------------------------------
    // Every acc.* series in the data cache at this point came from an expression
    // reference ([outputs] entries are registered later, at configure, and are
    // checked for layout only). Each must name a real account (or group) and a
    // real field — otherwise a typo would sit there as a series nothing ever
    // writes, reading as a silent NaN instead of an error.
    // ras.<name>.<field> references get the same strictness (the closed set
    // RAS_SERIES_FIELDS; anything else would sit as a silently unwritten series).
    for name in model.data_cache.series_name.clone() {
        let Some(rest) = name.strip_prefix("ras.") else { continue };
        let (target, field) = rest.rsplit_once('.').ok_or_else(|| KalixIoError::Parse(format!(
            "Invalid RAS reference 'ras.{}': expected 'ras.<name>.<field>'", rest)))?;
        if !model.ras_systems.iter().any(|r| r.name.eq_ignore_ascii_case(target)) {
            return Err(KalixIoError::Validate(format!(
                "Unknown RAS '{}' in reference '{}'. RAS systems are declared as [ras.*] sections.", target, name)));
        }
        if !RAS_SERIES_FIELDS.contains(&field) {
            return Err(KalixIoError::Validate(format!(
                "Unknown field '{}' in reference '{}'. Available for a RAS: {}", field, name, RAS_SERIES_FIELDS.join(", "))));
        }
    }

    for name in model.data_cache.series_name.clone() {
        let Some(rest) = name.strip_prefix("acc.") else { continue };
        let (target, field) = rest.rsplit_once('.').ok_or_else(|| KalixIoError::Parse(format!(
            "Invalid account reference 'acc.{}': expected 'acc.<account or group>.<field>'", rest)))?;
        let is_account = model.account_manager.get_account_idx(target).is_some();
        let is_group = model.account_manager.get_group_idx(target).is_some();
        if !is_account && !is_group {
            return Err(KalixIoError::Validate(format!("Unknown account or account group '{}' in reference '{}'. \
                Accounts are declared in [acc.*] sections.", target, name)));
        }
        let allowed: &[&str] = if is_account { &ACCOUNT_SERIES_FIELDS } else { &GROUP_SERIES_FIELDS };
        if !allowed.contains(&field) {
            return Err(KalixIoError::Validate(format!("Unknown field '{}' in reference '{}'. Available for {}: {}",
                field, name,
                if is_account { "an account" } else { "an account group" },
                allowed.join(", "))));
        }
    }

    // Every constant now has its value, wherever [const] sits in the file
    model.data_cache.refresh_run_constants();

    // -------------------------------------------------------------------------------------
    // Capture the canonical baseline of the model exactly as loaded
    // -------------------------------------------------------------------------------------
    // Render the pristine model canonically and stash it. At save time we render
    // the (possibly mutated) model again and diff against this baseline to find
    // which sections actually changed — see the formatting-preserving saver.
    model.baseline_canonical = Some(render_canonical_0_0_1(&model));

    // -------------------------------------------------------------------------------------
    // Return the model
    // -------------------------------------------------------------------------------------
    Ok(model)
}



/// Render a model to an INI document canonically — every property formatted
/// from the model's typed fields. Starts from the model's `ini_document` (when
/// present) so leading comments, blank lines and section order survive, but all
/// values are re-emitted in canonical form. This is the single canonicalizer
/// used both to capture the load-time baseline and to compute the current state
/// at save time.
pub fn render_canonical_0_0_1(model: &Model) -> IniDocument {

    // Start by cloning the model's ini_doc if it has one. Otherwise we make a new one.
    let mut ini_doc = match &model.ini_document {
        Some(doc) => doc.clone(),
        None => IniDocument::new(),
    };

    // Invalidate the ini_doc; headers are written without spaces inside the brackets
    ini_doc.invalidate_all();
    for section in ini_doc.sections.values_mut() {
        section.padded_name = None;
    }

    // Keep the [kalix] section, and its version line if present, respelled as
    // Kalix's own vocabulary is
    if let Some(section) = ini_doc.sections.get_mut("kalix") {
        section.respell("kalix");
        section.valid = true;
    }
    let version = ini_doc.get_property("kalix", "version").map(str::to_string);
    if let Some(version) = version {
        ini_doc.set_property("kalix", "version", &version);
    }

    // Set start and end dates if specified. A timestamp is written as a bare
    // date only when it is midnight, and with its time otherwise (ADR-0012 §2).
    // The value alone decides. The timestep must not: a model does not know
    // it until it is configured, so the same model would be written one way
    // at load and another after a run.
    const WHOLE_DAYS: u64 = 86400;
    if let Some(start_timestamp) = model.configuration.specified_sim_start_timestamp {
        ini_doc.set_property("kalix", "start", &u64_to_date_string_for_step_size(start_timestamp, WHOLE_DAYS));
    }
    if let Some(end_timestamp) = model.configuration.specified_sim_end_timestamp {
        ini_doc.set_property("kalix", "end", &u64_to_date_string_for_step_size(end_timestamp, WHOLE_DAYS));
    }

    // List all input sources, one [data] line each. Each source knows how it
    // re-declares itself (file path, aliased path, or bare declaration) via
    // ini_entry(), so this stays in lock-step with the parser.
    for source in &model.input_sources {
        let (k, v) = source.ini_entry();
        ini_doc.set_property("data", k.as_str(), v.as_str());
    }

    // List all constants
    for (name, value) in model.data_cache.constants.get_name_value_pairs() {
        let key = name.strip_prefix(CONST_PREFIX).unwrap_or(&name);
        ini_doc.set_property("const", key, value.to_string().as_str());
    }

    // List all account groups ([acc.*] sections), each as its headed accounts
    // table. Emitted before nodes so saved files read declaration-first, though
    // load order is a pre-pass and does not depend on it.
    for group in model.account_manager.groups() {
        let section_name = format!("acc.{}", group.name);
        let table_str = format_account_group_table(&model.account_manager, group);
        ini_doc.set_property(section_name.as_str(), "accounts", table_str.as_str());
    }

    // List all RAS systems ([ras.*] sections) in execution (file) order,
    // re-emitting targets/trigger/action as written
    for ras in &model.ras_systems {
        let section_name = format!("ras.{}", ras.name);
        ini_doc.set_property(section_name.as_str(), "targets", ras.targets_original.as_str());
        ini_doc.set_property(section_name.as_str(), "trigger", ras.trigger_original.as_str());
        ini_doc.set_property(section_name.as_str(), "action", ras.action_original.as_str());
    }

    // List all nodes and var blocks, interleaved in execution (file) order —
    // a var block's position is part of its meaning, so a round-trip must
    // keep it where the modeller put it.
    for exec_item in &model.exec_items {
        let node_enum = match exec_item {
            ExecItem::VarBlock(i) => {
                let vb = &model.var_blocks[*i];
                let section_name = format!("var.{}", vb.name);
                // The phase as written while it still names the block's phase; otherwise the
                // phase itself, so a block built or changed in code keeps a non-default phase
                let canonical = match vb.phase {
                    VarPhase::Flow => "flow",
                    VarPhase::Ras => "ras",
                    VarPhase::Order => "order",
                };
                let phase_text = match &vb.phase_explicit {
                    Some(p) if p.trim().eq_ignore_ascii_case(canonical) => Some(p.as_str()),
                    _ if vb.phase == VarPhase::Flow => None,
                    _ => Some(canonical),
                };
                if let Some(p) = phase_text {
                    ini_doc.set_property(section_name.as_str(), "phase", p);
                }
                for def in &vb.defs {
                    ini_doc.set_property(section_name.as_str(), def.key.as_str(), def.original.as_str());
                }
                continue;
            }
            ExecItem::Node(idx) => &model.nodes[*idx],
        };
        match node_enum {
            NodeEnum::BlackholeNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "blackhole");
            }
            NodeEnum::ConfluenceNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "confluence");
                // Each node by its stored (lowercase) name
                let regulated: Vec<&str> = n.regulated_upstream.iter()
                    .map(|name| model.get_node_idx(name).map_or(name.as_str(), |idx| model.nodes[idx].get_name()))
                    .collect();
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "regulated", &regulated.join(", "));
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "harmony_fraction", &n.harmony_fraction.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "expected_inflow", &n.expected_inflow_input.to_string());
            }
            NodeEnum::GaugeNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "gauge");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "force_flow", &n.force_flow_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "reference_flow", &n.reference_flow_input.to_string());
            }
            NodeEnum::OrderControlNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "order_control");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "min_order", &n.min_order_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "max_order", &n.max_order_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "set_order", &n.set_order_input.to_string());
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "delay_order_steps", &n.delay_order_steps.to_string(), "0");
            }
            NodeEnum::Gr4jNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "gr4j");
                // Only emit the variant line when non-default, to keep classic GR4J models diff-clean.
                if let Gr4Variant::Gr4h = n.gr4j_model.variant {
                    ini_doc.set_property(section_name.as_str(), "variant", "gr4h");
                }
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                ini_doc.set_property(section_name.as_str(), "area", n.area_km2.to_string().as_str());
                let params_str = format!("{}, {}, {}, {}", n.gr4j_model.x1, n.gr4j_model.x2, n.gr4j_model.x3, n.gr4j_model.x4);
                ini_doc.set_property(section_name.as_str(), "params", params_str.as_str());
            }
            NodeEnum::Gr4jsgNode(n) => {
                let section_name = format!("node.{}", n.name);
                let m = &n.gr4jsg_model;
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "gr4jsg");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "tmax", &n.tmax_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "tmin", &n.tmin_input.to_string());
                ini_doc.set_property(section_name.as_str(), "area", n.area_km2.to_string().as_str());
                let params_str = format!("{}, {}, {}, {}", m.gr4j.x1, m.gr4j.x2, m.gr4j.x3, m.gr4j.x4);
                ini_doc.set_property(section_name.as_str(), "params", params_str.as_str());
                let snow_params_str = format!("{}, {}, {}, {}, {}", m.tfrac, m.taccum, m.m_rainfall, m.base_rainfall, m.m_nonrainfall);
                ini_doc.set_property(section_name.as_str(), "snow_params", snow_params_str.as_str());
                // Only a node with a glacier has an ice_params line.
                if m.glacier {
                    let ice_params_str = format!("{}, {}, {}, {}, {}", m.initial_ice, m.ddfi, m.tmelt, m.return_flow, m.accumulation);
                    ini_doc.set_property(section_name.as_str(), "ice_params", ice_params_str.as_str());
                }
            }
            NodeEnum::AwbmNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "awbm");
                // Only emit the variant line when non-default, to keep standard AWBM models diff-clean.
                if let AwbmVariant::TwoTap = n.awbm_model.variant {
                    ini_doc.set_property(section_name.as_str(), "variant", "two_tap");
                }
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "cap_ave", &n.cap_ave_input.to_string());
                ini_doc.set_property(section_name.as_str(), "area", n.area_km2.to_string().as_str());
                let count = n.awbm_model.variant.parameter_count();
                ini_doc.set_property(section_name.as_str(), "params", &format_vec_as_multiline_table(&n.awbm_model.get_params_as_vec(), count, 4));
            }
            NodeEnum::SurmNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "surm");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                ini_doc.set_property(section_name.as_str(), "area", n.area_km2.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "params", &format_vec_as_multiline_table(&n.surm_model.get_params_as_vec(), 9, 4));
            }
            NodeEnum::InflowNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "inflow");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "inflow", &n.inflow_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "expected_inflow", &n.expected_inflow_input.to_string());
            }
            NodeEnum::LossNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "loss");
                let loss_table_values = n.loss_table.get_values_as_vec();
                let loss_table_str = format_vec_as_multiline_table(&loss_table_values, n.loss_table.ncols(), 4);
                //ini_doc.set_property (section_name.as_str(), "table", loss_table_str.as_str());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "table", loss_table_str.as_str());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "loss_rate", &n.loss_rate.to_string());
            }
            NodeEnum::RoutingNode(n) => render_routing_node(&mut ini_doc, n),
            NodeEnum::RoutingNodeReachLosses(n) => render_routing_node(&mut ini_doc, n),
            NodeEnum::SacramentoNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "sacramento");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                ini_doc.set_property(section_name.as_str(), "area", n.area_km2.to_string().as_str());
                let params = n.sacramento_model.get_params_as_vec();
                let params_str = format_vec_as_multiline_table(&params, 4, 4);
                ini_doc.set_property(section_name.as_str(), "params", params_str.as_str());
            }
            NodeEnum::SplitterNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "splitter");
                let splitter_table_values = n.splitter_table.get_values_as_vec();
                let splitter_table_str = format_vec_as_multiline_table(&splitter_table_values, n.splitter_table.ncols(), 4);
                //ini_doc.set_property(section_name.as_str(), "table", splitter_table_str.as_str());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "table", splitter_table_str.as_str());
            }
            NodeEnum::StorageNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "storage");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "seep", &n.seep_mm_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "pond_demand", &n.pond_demand_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "target_level", &n.target_level.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "target_volume", &n.target_volume.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "forecast_volume_adjustment", &n.forecast_volume_adjustment.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "exists", &n.exists.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "forced_level", &n.forced_level_input.to_string());
                for (i, ds_force_release) in n.ds_force_release_input.iter().enumerate() {
                    let property_name = format!("ds_{}_force_release", i + 1);
                    set_property_if_not_empty(&mut ini_doc, section_name.as_str(), &property_name, &ds_force_release.to_string());
                }
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "initial_volume", &n.vol_initial.to_string(), "0");
                // order_through defaults to false; emit only when enabled.
                if n.order_through {
                    ini_doc.set_property(section_name.as_str(), "order_through", "true");
                }
                let dimensions_values = n.dimensions.get_values_as_vec();
                let dimensions_str = format_vec_as_multiline_table(&dimensions_values, n.dimensions.ncols(), 4);
                ini_doc.set_property(section_name.as_str(), "dimensions", dimensions_str.as_str());
                for (i, outlet_def) in n.outlet_definition.iter().enumerate() {
                    let property_name = format!("ds_{}_outlet", i + 1);
                    let value = match outlet_def {
                        OutletDefinition::None => String::new(),
                        OutletWithMOL(mol) => format_f64(*mol),
                        OutletWithMOLAndCapacity(mol, cap) => format!("{}, {}", format_f64(*mol), format_f64(*cap)),
                        OutletDefinition::OutletWithRatingTable(pairs) => {
                            let flat: Vec<f64> = pairs.iter().flat_map(|&(l, c)| [l, c]).collect();
                            format_vec_as_multiline_table(&flat, 2, 4)
                        }
                    };
                    set_property_if_not_empty(&mut ini_doc, section_name.as_str(), &property_name, &value);
                }
            }
            NodeEnum::UnregulatedUserNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "unregulated_user");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "demand", &n.demand_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "pump", &n.pump_capacity.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "flow_threshold", &n.flow_threshold.to_string());
                // Re-emit the ordered account references by name (order is
                // meaning: deemed order-of-use), or the combination in its
                // canonical form
                if !n.account_idxs.is_empty() {
                    let names: Vec<&str> = n.account_idxs.iter()
                        .filter_map(|&idx| model.account_manager.get_account(idx).map(|a| a.name.as_str()))
                        .collect();
                    ini_doc.set_property(section_name.as_str(), "accounts", names.join(", ").as_str());
                } else if !n.account_tree.is_empty() {
                    ini_doc.set_property(section_name.as_str(), "accounts", n.account_tree.render(&model.account_manager).as_str());
                }
                match n.annual_cap {
                    Some(cap) => {
                        let value_str = format!("{},{}", cap, n.annual_cap_reset_month);
                        ini_doc.set_property(section_name.as_str(), "annual_cap", value_str.as_str()); }
                    None => {}
                }
                if n.demand_carryover_allowed {
                    let value = match n.demand_carryover_reset_month {
                        Some(month) => format!("true, {}", month),
                        None => "true".to_string()
                    };
                    ini_doc.set_property(section_name.as_str(), "demand_carryover", value.as_str());
                }
            }
            NodeEnum::RegulatedUserNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "regulated_user");
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "order", &n.order_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "pump", &n.pump_capacity.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "opportunistic_demand", &n.opportunistic_demand.to_string());
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "order_factor", &n.order_factor.to_string(), "1");
                if !n.account_idxs.is_empty() {
                    let names: Vec<&str> = n.account_idxs.iter()
                        .filter_map(|&idx| model.account_manager.get_account(idx).map(|a| a.name.as_str()))
                        .collect();
                    ini_doc.set_property(section_name.as_str(), "accounts", names.join(", ").as_str());
                } else if !n.account_tree.is_empty() {
                    ini_doc.set_property(section_name.as_str(), "accounts", n.account_tree.render(&model.account_manager).as_str());
                }
                if !n.order_account_idxs.is_empty() {
                    let names: Vec<&str> = n.order_account_idxs.iter()
                        .filter_map(|&idx| model.account_manager.get_account(idx).map(|a| a.name.as_str()))
                        .collect();
                    ini_doc.set_property(section_name.as_str(), "order_accounts", names.join(", ").as_str());
                }
            }
            NodeEnum::FieldNode(n) => {
                let section_name = format!("node.{}", n.name);
                ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
                ini_doc.set_property(section_name.as_str(), "type", "field");
                ini_doc.set_property(section_name.as_str(), "area", format_f64(n.area).as_str());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "rain", &n.rain_input.to_string());
                set_property_if_not_empty(&mut ini_doc, section_name.as_str(), "evap", &n.evap_input.to_string());
                ini_doc.set_property(section_name.as_str(), "available_water", format_f64(n.available_water).as_str());
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "initial_depletion", &format_f64(n.initial_depletion), "0");
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "efficiency", &format_f64(n.efficiency), "1");
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "interception", &format_f64(n.interception), "0");
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "return_fraction", &format_f64(n.return_fraction), "0");
                if let Some(cn) = n.curve_number {
                    ini_doc.set_property(section_name.as_str(), "curve_number", format_f64(cn).as_str());
                }
                if let Some(tew) = n.tew {
                    ini_doc.set_property(section_name.as_str(), "tew", format_f64(tew).as_str());
                }
                if let Some(rew) = n.rew {
                    ini_doc.set_property(section_name.as_str(), "rew", format_f64(rew).as_str());
                }
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "kc_max", &format_f64(n.kc_max), "1.2");
                set_property_unless_default(&mut ini_doc, section_name.as_str(), "wetted_fraction", &format_f64(n.wetted_fraction), "1");
                if let Some(fallow) = &n.fallow {
                    ini_doc.set_property(section_name.as_str(), "fallow", fallow.name.as_str());
                }
                for (i, slot) in n.slots.iter().enumerate() {
                    let key = |suffix: &str| format!("crop_{}{suffix}", i + 1);
                    ini_doc.set_property(section_name.as_str(), &key(""), slot.crop.name.as_str());
                    set_property_if_not_empty(&mut ini_doc, section_name.as_str(), &key("_plant"), &slot.plant_input.to_string());
                    set_property_if_not_empty(&mut ini_doc, section_name.as_str(), &key("_order"), &slot.order_input.to_string());
                    if let Some(viable) = &slot.viable_area_input {
                        ini_doc.set_property(section_name.as_str(), &key("_viable_area"), viable.to_string().as_str());
                    }
                    set_property_if_not_empty(&mut ini_doc, section_name.as_str(), &key("_kc_multiplier"), &slot.kc_multiplier_input.to_string());
                }
            }
        }
    }

    // Put in the links
    for link in &model.links {
        let us_node_name = model.nodes[link.from_node].get_name();
        let ds_node_name = model.nodes[link.to_node].get_name();
        let section_name = format!("node.{}", us_node_name);
        let property_name = match link.from_outlet {
            0 => "ds_1".to_string(),
            1 => "ds_2".to_string(),
            _ => { format!("ds_{}", link.from_outlet + 1) }, //plus one
        };
        ini_doc.set_property(section_name.as_str(), property_name.as_str(), ds_node_name);
    }

    // List all lookup tables and user-defined functions. Both are passive and
    // position-free (load-time pre-passes resolve them wherever they sit), so
    // canonically they live at the bottom of the file, just above [outputs].
    // Tables are sorted by name so the canonical render is deterministic.
    for (_, table) in model.data_cache.tables.iter_sorted() {
        let section_name = format!("table.{}", table.name());
        if table.ncols() > 2 {
            ini_doc.set_property(section_name.as_str(), "n_cols", table.ncols().to_string().as_str());
        }
        if table.is_bilinear() {
            ini_doc.set_property(section_name.as_str(), "bilinear", "true");
        }
        ini_doc.set_property(section_name.as_str(), "values", table.format_data(4).as_str());
    }

    // Crops are position-free too, and sit with the tables, sorted by name.
    for crop in model.crops.iter_sorted() {
        let section_name = format!("crop.{}", crop.name);
        ini_doc.set_property(section_name.as_str(), "root_depth", format_f64(crop.root_depth).as_str());
        if let Some(initial) = crop.initial_root_depth {
            ini_doc.set_property(section_name.as_str(), "initial_root_depth", format_f64(initial).as_str());
        }
        set_property_unless_default(&mut ini_doc, section_name.as_str(), "p", &format_f64(crop.p), "0.5");
        let kcb = match &crop.kcb {
            KcCurve::Constant(kcb) => format_f64(*kcb),
            KcCurve::ByDay(table) => format_vec_as_multiline_table(&table.get_values_as_vec(), 2, 4),
        };
        ini_doc.set_property(section_name.as_str(), "kcb", kcb.as_str());
        if let Some(days) = crop.season_len {
            ini_doc.set_property(section_name.as_str(), "season_len", days.to_string().as_str());
        }
    }

    // [fn] definitions re-emit from their signature as written, lowercased, and body
    // text, in file order. The key folds equal to the written one, so a definition
    // keeps its place and comments.
    if !model.data_cache.fns.is_empty() {
        for def in model.data_cache.fns.iter_in_order() {
            ini_doc.set_property("fn", &def.original_key.to_ascii_lowercase(), def.original_body.as_str());
        }
    }

    // Expressions read in any case, so node, var, RAS and [fn] text is written lowercase.
    // Not [outputs] (entries head output columns) or [data] (paths are case-sensitive).
    for section in ini_doc.sections.values_mut() {
        let key = fold(&section.name);
        if !(key.starts_with("node.") || key.starts_with("var.") || key.starts_with("ras.") || key == "fn") {
            continue;
        }
        for property in section.properties.values_mut() {
            if property.value.bytes().any(|b| b.is_ascii_uppercase()) {
                property.value.make_ascii_lowercase();
                property.raw_lines.clear();
            }
        }
    }

    // List all the recorders
    for name in &model.outputs {
        ini_doc.set_property("outputs", name.as_str(), "");
    }

    // Delete anything that remains invalidated
    ini_doc.remove_invalid_sections_and_properties();

    // Return
    ini_doc
}


/// Serialise a model back to an INI document, preserving the original formatting
/// of everything that didn't change (the formatting-preserving "state-diff" saver).
///
/// Render the model canonically now (`current`) and compare it, section by
/// section, against the canonical baseline captured at load. A section whose
/// canonical form is unchanged is emitted verbatim from the original
/// `ini_document` (raw lines, comments and spacing intact); a section that
/// changed (or is new) is emitted canonically; a section that vanished is
/// dropped. Comparison is section-level on purpose: it sidesteps representation
/// mismatches (e.g. an input written as an alias `name = path` but canonicalised
/// to its bare path, or a key in non-canonical casing), since unchanged sections
/// are never key-matched — they are kept as-is.
///
/// Falls back to a full canonical render when there is no baseline or original
/// document to preserve (e.g. a model built programmatically).
pub fn model_to_ini_doc_0_0_1(model: &Model) -> IniDocument {
    let current = render_canonical_0_0_1(model);
    // Exhaustive match is a compiler-enforced guarantee that all save methods are handled.
    match model.configuration.save_method {
        SaveMethod::Standard => {
            // Standard save method
            let (baseline, original) = match (&model.baseline_canonical, &model.ini_document) {
            (Some(baseline), Some(original)) => (baseline, original),
            _ => return current, // nothing to preserve
            };

            // Rebuild the original (formatting-preserving) document by mark-and-sweep:
            // validate the sections we keep verbatim, set the ones that changed, and let
            // the sweep drop everything left invalid (deleted sections/properties).
            let mut out = original.clone();
            out.invalidate_all();

            for current_section in &current.sections {
                let section_name = current_section.name.as_str();
                let unchanged = baseline.sections.get(section_name)
                    .map_or(false, |base| sections_canonically_equal(base, current_section));

                if unchanged {
                    if let Some(section) = out.sections.get_mut(section_name) {
                        // Keep the original section verbatim (preserves spelling, raw_lines and comments).
                        section.valid = true;
                        for property in section.properties.values_mut() {
                            property.valid = true;
                        }
                        continue;
                    }
                }
                // Changed, new, or not present in the original: emit canonically.
                for prop in &current_section.properties {
                    out.set_property(section_name, &prop.key, &prop.value);
                }
            }
            // A section the source declared but that carries no properties (an empty
            // `[data]`, say) has no counterpart in the canonical render, so the loop
            // above never validated it and the sweep would drop it — taking any comments
            // attached to it with it. It holds no model-meaningful content, so there is
            // nothing in it that *could* have changed: keep it verbatim.
            for section in out.sections.values_mut() {
                if section.properties.is_empty() {
                    section.valid = true;
                }
            }

            out.remove_invalid_sections_and_properties();
            out
        }
        SaveMethod::Canonical => {
            // Canonical save method
            current
        }
        // Note: never use a wildcard match here, to ensure compiler enforces exhaustive handling.
    }
}

/// Allowed column vocabulary for the [acc.*] accounts table. A closed set by
/// design (kalix-allocation-components.md §3.1): the header is detected as the
/// leading run of allowed column names in the flattened cell stream — the core
/// ini parser stays row-agnostic — and strictness on unrecognised columns is
/// what catches typos ('initail') at load. The set grows only when an engine
/// feature consumes a new column.
const ACCOUNT_TABLE_COLUMNS: [&str; 5] = ["name", "size", "initial", "pair", "debit_factor"];

struct AccountTableData {
    names: Vec<String>,
    sizes: Vec<f64>,
    initials: Vec<f64>,
    /// Paired-account names (the `pair` column), present iff the column is.
    /// Names, not indices: pairs may be declared in a later [acc.*] section,
    /// so resolution happens in a post-pass once every account exists.
    pairs: Option<Vec<String>>,
    /// What a user node's take of one unit debits (the `debit_factor` column);
    /// 1 where the column is absent.
    debit_factors: Vec<f64>,
}

/// Refuses `[const]` keys that carry the `const.` prefix, which a reference has
/// and a key does not (ADR-0006 §1.2). All of them are listed in one message, each
/// with its replacement, so a model written with the prefix takes one edit.
fn refuse_prefixed_constants(section: &IniSection) -> Result<(), KalixIoError> {
    let prefixed: Vec<_> = section.properties.values()
        .filter_map(|p| strip_prefix_ignore_case(&p.key, CONST_PREFIX).map(|key| (p, key)))
        .collect();
    let Some((first, _)) = prefixed.first() else { return Ok(()) };
    let mut message = format!("Error on line {}: A [const] key is written without 'const.' (expressions still refer to const.<key>):", first.line_number);
    for (property, key) in &prefixed {
        message.push_str(&format!("\n  line {}: write '{}', not '{}'", property.line_number, key.trim(), property.key));
    }
    Err(KalixIoError::Parse(message))
}

/// Parse the `accounts` property of an [acc.*] section: a headed table that
/// reaches us as one comma-flattened cell stream (multi-line values are joined
/// by the ini parser). Header length = leading run of allowed column names;
/// everything after wraps into rows of that width.
fn parse_account_table(flat: &str, model: &mut Model) -> Result<AccountTableData, String> {
    let cells = split_list(flat)?;
    if cells.is_empty() {
        return Err("Empty 'accounts' table".to_string());
    }

    // Header = leading run of allowed column names
    let mut header: Vec<String> = Vec::new();
    for cell in &cells {
        let lower = cell.to_lowercase();
        if ACCOUNT_TABLE_COLUMNS.contains(&lower.as_str()) {
            if header.contains(&lower) {
                return Err(format!("Duplicate column '{}' in accounts table header", lower));
            }
            header.push(lower);
        } else {
            break;
        }
    }
    if header.is_empty() {
        return Err(format!("Accounts table must start with a header row of column names (allowed: {})",
            ACCOUNT_TABLE_COLUMNS.join(", ")));
    }
    // Assert that the first column is 'name' - this fact is assumed in parsing logic below.
    if header[0] != "name" {
        return Err("First column of the accounts table must be 'name'".to_string());
    }
    if !header.iter().any(|h| h == "size") {
        return Err("Accounts table requires a 'size' column".to_string());
    }

    let n_cols = header.len();
    let data = &cells[n_cols..];
    if data.is_empty() {
        return Err("Accounts table has a header but no account rows".to_string());
    }
    if data.len() % n_cols != 0 {
        return Err(format!(
            "Accounts table is malformed: {} data cells is not a whole number of {}-column rows \
            (an unrecognised column name in the header reads as data — allowed columns: {})",
            data.len(), n_cols, ACCOUNT_TABLE_COLUMNS.join(", ")));
    }

    let mut table = AccountTableData {
        names: Vec::new(),
        sizes: Vec::new(),
        initials: Vec::new(),
        pairs: if header.iter().any(|h| h == "pair") { Some(Vec::new()) } else { None },
        debit_factors: Vec::new(),
    };
    for row in data.chunks(n_cols) {
        let mut table_name = String::new();
        let mut size = f64::NAN;
        let mut initial = 0.0;
        let mut debit_factor = 1.0;
        for (col_name, cell) in header.iter().zip(row.iter()) {
            match col_name.as_str() {
                "name" => {
                    // NOTE: This is the first property parsed, owing to
                    // guarantee that iter() preserves order and the assertion
                    // earlier in this function.
                    table_name = cell.to_lowercase();
                    if !is_valid_bare_name(&table_name) {
                        return Err(format!("Invalid account name '{}'", cell));
                    }
                    // A keyword-named account would be swallowed by header
                    // detection when the saved file is re-read.
                    if ACCOUNT_TABLE_COLUMNS.contains(&table_name.as_str()) {
                        return Err(format!("Account name '{}' clashes with an accounts-table column name", cell));
                    }
                }
                "size" => {
                    // NaN parses as an f64 but is not a number, and would pass the comparisons below
                    size = cell.parse::<f64>().ok().filter(|v| !v.is_nan())
                        .ok_or_else(|| format!("Invalid size '{}' for account '{}': must be a number",
                            cell, table_name))?;
                    if size < 0.0 {
                        return Err(format!("Account '{}' has negative size {}",
                            table_name, size));
                    }
                }
                "initial" => {
                    // As for size: the range check below would let NaN through
                    initial = cell.parse::<f64>().ok().filter(|v| !v.is_nan())
                        .ok_or_else(|| format!("Invalid initial balance '{}' for account '{}': must be a number",
                            cell, table_name))?;
                }
                "pair" => {
                    let pair = cell.to_lowercase();
                    if !is_valid_bare_name(&pair) {
                        return Err(format!("Invalid pair account name '{}' for account '{}'",
                            cell, table_name));
                    }
                    table.pairs.as_mut().expect("header contains pair").push(pair);
                }
                "debit_factor" => {
                    debit_factor = cell.parse::<f64>()
                        .map_err(|_| format!("Invalid debit factor '{}' for account '{}': must be a number",
                            cell, table_name))?;
                    // A factor of zero would make any take available from the account, and a
                    // negative one would credit it. NaN fails the comparison and is refused
                    // with them.
                    if !(debit_factor > 0.0 && debit_factor.is_finite()) {
                        return Err(format!("Account '{}' has debit factor {}: it must be a finite number greater than 0",
                            table_name, cell));
                    }
                }
                _ => unreachable!("header is drawn from ACCOUNT_TABLE_COLUMNS"),
            }
        }
        model.data_cache.static_properties.set_value(
            &format!("acc.{}.size", &table_name.as_str()), 
            size);
        if initial < 0.0 || initial > size {
            return Err(format!("Account '{}' has initial balance {} outside [0, size={}]",
                table_name, initial, size));
        }
        model.data_cache.static_properties.set_value(
            &format!("acc.{}.initial", &table_name.as_str()),
            initial);
        model.data_cache.static_properties.set_value(
            &format!("acc.{}.debit_factor", &table_name.as_str()),
            debit_factor);
        table.names.push(table_name);
        table.sizes.push(size);
        table.initials.push(initial);
        table.debit_factors.push(debit_factor);
    }
    Ok(table)
}

/// Parse a RAS trigger: a calendar keyword or a DynamicExpression evaluated as
/// a pseudo-bool (level-semantic). The closed keyword set is tried first —
/// bare identifiers are never valid Kalix expressions, so there is no
/// ambiguity. `start_water_year(m)` takes its month explicitly: a literal or a
/// const.* reference (shared months live in [const]).
fn parse_ras_trigger(s: &str, model: &mut Model, line: usize) -> Result<RasTrigger, String> {
    let trimmed = s.trim();
    match fold(trimmed).as_ref() {
        "every_step" => return Ok(RasTrigger::EveryStep),
        "start_month" => return Ok(RasTrigger::StartMonth),
        "start_year" => return Ok(RasTrigger::StartYear),
        "start_water_year" => {
            return Err(format!("Error on line {}: 'start_water_year' needs its month: \
                start_water_year(<1-12>) or start_water_year(const.<name>)", line));
        }
        _ => {}
    }
    if let Some(inner) = strip_prefix_ignore_case(trimmed, "start_water_year(").and_then(|r| r.strip_suffix(')')) {
        let arg = inner.trim();
        let (month_value, constant) = if let Ok(m) = arg.parse::<f64>() {
            (m, None)
        } else if strip_prefix_ignore_case(arg, CONST_PREFIX).is_some() {
            let value = model.data_cache.constants.get_value_by_name(arg)
                .map_err(|e| format!("Error on line {}: {}", line, e))?;
            // Kept, so the month is read again at the start of each run
            // (RasTrigger::prepare_for_run).
            let idx = model.data_cache.constants.get_idx(arg).expect("the constant was just read by name");
            (value, Some(MonthConstant { idx, name: arg.to_lowercase() }))
        } else {
            return Err(format!("Error on line {}: Invalid start_water_year month '{}': \
                must be a number 1-12 or a const.* reference", line, arg));
        };
        let month = water_year_month(month_value, arg)
            .map_err(|message| format!("Error on line {}: {}", line, message))?;
        return Ok(RasTrigger::StartWaterYear { month, constant });
    }
    // Anything else lowers as an expression
    let input = DynamicInput::from_string(trimmed, &mut model.data_cache, true, None)
        .map_err(|e| format!("Error on line {}: Invalid RAS trigger: {}", line, e))?;
    Ok(RasTrigger::Expression(input))
}

/// The `ras.<name>.<field>` series a model may reference or record.
const RAS_SERIES_FIELDS: [&str; 4] = ["fired", "pct", "amount", "undistributed"];

/// The action vocabulary as the error messages list it.
const RAS_ACTIONS: &str = "set_full, set_empty, reset_allocation, set(x), set_fraction(x), credit(x), \
credit_fraction(x), debit(x), roll_cap(n), scale(x), reduce_to(x), allocate(pct), distribute(x, by_size|by_balance)";

/// A parsed RAS action plus the self plumbing of its argument (see
/// `DynamicInput::from_string_ras_action`): the slot base when the argument
/// reads self.*, and whether it reads self.pair.* (which obliges every
/// target account to be paired — checked by the RAS builder).
struct ParsedRasAction {
    action: RasAction,
    self_slots: Option<usize>,
    uses_pair: bool,
}

/// Parse a RAS action: an action name with an optional expression-valued
/// argument, plus for `distribute` the weight keyword after the last
/// top-level comma.
fn parse_ras_action(s: &str, model: &mut Model, line: usize) -> Result<ParsedRasAction, String> {
    let no_self = |action: RasAction| ParsedRasAction { action, self_slots: None, uses_pair: false };
    let trimmed = s.trim();
    match fold(trimmed).as_ref() {
        "set_full" => return Ok(no_self(RasAction::SetFull)),
        "set_empty" => return Ok(no_self(RasAction::SetEmpty)),
        "reset_allocation" => return Ok(no_self(RasAction::ResetAllocation)),
        _ => {}
    }
    let open = trimmed.find('(');
    let (name, arg) = match (open, trimmed.ends_with(')')) {
        (Some(p), true) => (trimmed[..p].trim(), trimmed[p + 1..trimmed.len() - 1].trim()),
        _ => {
            return Err(format!("Error on line {}: Invalid RAS action '{}'. Expected one of: {}", line, trimmed, RAS_ACTIONS));
        }
    };
    let written_name = name;
    let name_lower = name.to_ascii_lowercase();
    let name = name_lower.as_str();
    // distribute(x, by_size|by_balance): the weight keyword is the last
    // top-level argument; the amount is everything before it.
    let (arg, distribute_by) = if name == "distribute" {
        let Some(comma) = last_top_level_comma(arg) else {
            return Err(format!("Error on line {}: distribute() needs an amount and a weight: \
                distribute(x, by_size) or distribute(x, by_balance)", line));
        };
        let by = match fold(&arg[comma + 1..]).as_ref() {
            "by_size" => DistributeBy::Size,
            "by_balance" => DistributeBy::Balance,
            _ => return Err(format!("Error on line {}: Unknown distribute weight '{}'. \
                Expected by_size or by_balance", line, arg[comma + 1..].trim())),
        };
        let amount = arg[..comma].trim();
        if amount.is_empty() {
            return Err(format!("Error on line {}: distribute() needs an amount before the weight: \
                distribute(x, by_size) or distribute(x, by_balance)", line));
        }
        (amount, Some(by))
    } else {
        (arg, None)
    };
    let parsed_arg = DynamicInput::from_string_ras_action(arg, &mut model.data_cache)
        .map_err(|e| format!("Error on line {}: Invalid argument for RAS action '{}': {}", line, written_name, e))?;
    // Announcements are one percentage for the whole group
    // (kalix-allocation-components.md §3.4): per-account self reads would
    // dissolve that meaning (and the pct recorder with it).
    if name == "allocate" && parsed_arg.self_slots.is_some() {
        return Err(format!("Error on line {}: allocate() does not take self.* references — an announcement \
            is one percentage for the whole target group", line));
    }
    if name == "distribute" && parsed_arg.self_slots.is_some() {
        return Err(format!("Error on line {}: distribute() does not take self.* references — the amount \
            is one volume shared across the target accounts", line));
    }
    let input = parsed_arg.input;
    let action = match name {
        "set" => RasAction::Set(input),
        "set_fraction" => RasAction::SetFraction(input),
        "credit" => RasAction::Credit(input),
        "credit_fraction" => RasAction::CreditFraction(input),
        "debit" => RasAction::Debit(input),
        "roll_cap" => RasAction::RollCap(input),
        "scale" => RasAction::Scale(input),
        "reduce_to" => RasAction::ReduceTo(input),
        "allocate" => RasAction::Allocate(input),
        "distribute" => RasAction::Distribute(input, distribute_by.expect("set above for distribute")),
        // carryover(x) was briefly an action here (2026-08); it is now the
        // authored pattern `set(x * self.pair.balance)` targeting the pool
        // group — one spelling per policy, and every action writes only to
        // its own targets.
        "carryover" => return Err(format!("Error on line {}: 'carryover' is not an action. Target the \
            pool group and write it directly: action = set(x * self.pair.balance)", line)),
        _ => return Err(format!("Error on line {}: Unknown RAS action '{}'. Expected one of: {}", line, written_name, RAS_ACTIONS)),
    };
    Ok(ParsedRasAction { action, self_slots: parsed_arg.self_slots, uses_pair: parsed_arg.uses_pair })
}

/// The byte offset of the last comma at nesting depth zero (outside every
/// pair of parentheses, brackets and braces), or None.
fn last_top_level_comma(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut found = None;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => found = Some(i),
            _ => {}
        }
    }
    found
}

/// Read a node's `accounts` property: the plain list, or a combination with
/// `|`, `&` and parentheses (account_tree.rs). Errors name the node.
fn read_accounts_property(v: &str, node_name: &str, manager: &AccountManager) -> Result<AccountsProperty, String> {
    if is_combination(v) {
        parse_combination(v, manager)
            .map_err(|e| format!("Node '{}': in 'accounts = {}': {}", node_name, v.trim(), e))
    } else {
        resolve_account_references(v, manager)
            .map(AccountsProperty::List)
            .map_err(|e| format!("Node '{}': {}", node_name, e))
    }
}

/// Resolve a node's `accounts` property — a comma-separated, *ordered* list of
/// account names (order-of-use) — to account indices. Reference-only: names
/// must already be declared in [acc.*] sections.
fn resolve_account_references(v: &str, manager: &AccountManager) -> Result<Vec<usize>, String> {
    let names = csv_to_string_vec(v)?;
    if names.is_empty() {
        return Err("'accounts' list is empty".to_string());
    }
    let mut idxs = Vec::with_capacity(names.len());
    for name in &names {
        let lower = name.to_lowercase();
        let idx = manager.get_account_idx(&lower).ok_or_else(|| unknown_account_message(&lower, manager))?;
        if idxs.contains(&idx) {
            return Err(duplicate_account_message(&lower));
        }
        idxs.push(idx);
    }
    Ok(idxs)
}

/// Render an account group's headed table for saving, in the same multi-line
/// continuation style as the loss node's table (one row per line, trailing
/// commas, 4-space continuation indent).
fn format_account_group_table(manager: &AccountManager, group: &AccountGroup) -> String {
    let indent = " ".repeat(4);
    // Pairings are symmetric but the `pair` column is emitted only on the
    // side that declared it (pair_declared), so a saved file re-loads without
    // double-declaring. The column is per-group all-or-nothing (the table
    // grammar cannot express a partial column), so the first member decides
    // the header for the whole group.
    let has_pair = group.member_ids.first()
        .and_then(|&idx| manager.get_account(idx))
        .is_some_and(|a| a.pair_declared);
    // The `debit_factor` column is written where any member's factor is not 1. A column of
    // ones says nothing, so a group that declared one is saved without it.
    let has_debit_factor = manager.any_debit_factor(group.member_ids.iter().copied());
    let mut out = String::from("name, size, initial, ");
    if has_pair { out.push_str("pair, "); }
    if has_debit_factor { out.push_str("debit_factor, "); }
    for &account_idx in &group.member_ids {
        if let Some(account) = manager.get_account(account_idx) {
            out.push('\n');
            out.push_str(&indent);
            out.push_str(&format!("{}, {}, {}, ", account.name, format_f64(account.size), format_f64(account.initial_balance)));
            if has_pair {
                let pair_name = account.pair
                    .and_then(|idx| manager.get_account(idx))
                    .map(|a| a.name.as_str())
                    .expect("pair column is per-group all-or-nothing");
                out.push_str(&format!("{}, ", pair_name));
            }
            if has_debit_factor {
                // The fewest digits that read back as the same number, not format_f64, which
                // keeps ten decimal places. A factor is often a long reciprocal (1 / 0.95), and
                // it multiplies every take, so a rounded one changes the results.
                out.push_str(&format!("{}, ", account.debit_factor));
            }
        }
    }
    out
}

/// Two sections are canonically equal when they hold the same property keys with
/// the same (canonical) values. Comments, ordering and raw formatting are
/// intentionally ignored — only the model-meaningful content is compared.
fn sections_canonically_equal(a: &IniSection, b: &IniSection) -> bool {
    if a.properties.len() != b.properties.len() {
        return false;
    }
    for a_prop in &a.properties {
        match b.properties.get(&a_prop.key) {
            Some(b_prop) if b_prop.value == a_prop.value => {}
            _ => return false,
        }
    }
    true
}

/// Writes a routing node section; the same properties for both variants.
fn render_routing_node<const USING_REACH_LOSS: bool>(ini_doc: &mut IniDocument, n: &RoutingNode<USING_REACH_LOSS>) {
    let section_name = format!("node.{}", n.name);
    ini_doc.set_property(section_name.as_str(), "loc", n.location.to_string().as_str());
    ini_doc.set_property(section_name.as_str(), "type", "routing");
    if n.get_divs() != 1 { ini_doc.set_property(section_name.as_str(), "n_divs", n.get_divs().to_string().as_str()); }
    if n.get_x() != 0.0 { ini_doc.set_property(section_name.as_str(), "x", n.get_x().to_string().as_str()); }
    if n.get_lag() != 0 { ini_doc.set_property(section_name.as_str(), "lag", n.get_lag().to_string().as_str()); }
    // NLM and PWL are mutually exclusive (see RoutingNode::initialise,
    // which errors if both are set). Emit whichever this node uses, keyed
    // off the same discriminator the node uses, so we never write both.
    if n.uses_nlm() {
        let m = n.get_m();
        let k = n.get_k();
        set_property_if_not_empty(ini_doc, section_name.as_str(), "nlm", format!("{}, {}", k, m).as_str());
    } else {
        let pwl_values = n.get_routing_table_as_vec();
        if pwl_values.len() > 0 {
            let pwl_values_str = format_vec_as_multiline_table(pwl_values.as_slice(), 2, 4);
            ini_doc.set_property(section_name.as_str(), "pwl", pwl_values_str.as_str());
        }
    }
    // Reach losses: the parser requires evap and dimensions together; both are empty when unset.
    set_property_if_not_empty(ini_doc, section_name.as_str(), "evap", &n.evap_mm_input.to_string());
    let dimensions_values = n.dimensions.get_values_as_vec();
    let dimensions_str = format_vec_as_multiline_table(&dimensions_values, n.dimensions.ncols(), 4);
    set_property_if_not_empty(ini_doc, section_name.as_str(), "dimensions", dimensions_str.as_str());
    set_property_unless_default(ini_doc, section_name.as_str(), "typical_regulated_flow", &n.typical_regulated_flow.to_string(), "0");
}
