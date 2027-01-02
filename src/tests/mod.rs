#[cfg(test)]
mod test_helpers;

#[cfg(test)]
mod test_table;

#[cfg(test)]
mod test_timeseries;

#[cfg(test)]
mod test_gr4j_model;

#[cfg(test)]
mod test_gr4h_variant;

#[cfg(test)]
mod test_gr4h_validation;

// GR4JSG: validation against Fors, and the node's model-file surface
#[cfg(test)]
mod test_gr4jsg;

#[cfg(test)]
mod test_node_inflow;

#[cfg(test)]
mod test_node_storage;

#[cfg(test)]
mod test_storage_exists;
mod test_storage_forced_level;
mod test_order_accounts;
mod test_account_committed;
mod test_regulated_user_order_factor;
mod test_storage_floor_blowup;
// Storage: a dimensions table whose first row has area > 0
mod test_empty_storage_area;
mod test_empty_storage_area_fuzz;
mod test_storage_spill_order_kink;
mod test_storage_mol;
#[allow(dead_code)] // helpers are used by #[test] fns only; silences the non-test lib pass
mod test_storage_outlet_scenarios;

#[cfg(test)]
mod test_model;

#[cfg(test)]
mod test_misc;

#[cfg(test)]

#[cfg(test)]
mod test_csv_io;

#[cfg(test)]
mod test_functions_integration;

#[cfg(test)]
mod test_tid;

#[cfg(test)]
mod test_node_routing;
mod test_node_routing_reach_losses;

#[cfg(test)]
mod test_unit_hydrograph;

#[cfg(test)]
mod test_read_validation;
mod test_sacramento_model;

#[cfg(test)]
mod test_gr4j_params_checked;

#[cfg(test)]
mod test_kalix_dates_saved;

#[cfg(test)]
mod test_patch_keeps_inputs;

#[cfg(test)]
mod test_sacramento_node;

#[cfg(test)]
mod test_model_io_ini;
mod test_timeseries_input;
mod test_model_with_function;

#[cfg(test)]
mod test_dynamic_input;

#[cfg(test)]
mod test_ini_with_functions;

#[cfg(test)]
mod test_constants_cache;

#[cfg(test)]
mod test_lookup_tables;

#[cfg(test)]
mod test_model_constant_optimisation;

#[cfg(test)]
mod test_ini_document;

#[cfg(test)]
mod test_sce;

#[cfg(test)]
mod test_linear_combination;

#[cfg(test)]
mod test_rainfall_weights;

#[cfg(test)]
mod test_linear_combination_save;

#[cfg(test)]
mod test_linear_combination_bug_fix;

#[cfg(test)]
mod test_input_validation;

#[cfg(test)]
mod test_fifo_buffer;

#[cfg(test)]
mod test_interpolation;

#[cfg(test)]
mod test_table_discontinuous;

#[cfg(test)]
mod test_programs;

#[cfg(test)]
mod test_sim_flags;

#[cfg(test)]
mod test_stateful_functions;

#[cfg(test)]
mod test_fn_section_io;

#[cfg(test)]
mod test_fn_inline;

#[cfg(test)]
mod test_error_context;

#[cfg(test)]
mod test_var_blocks;

#[cfg(test)]
mod test_account_groups;


#[cfg(test)]
mod test_ras;

// Calendar built-ins: is_leap_year / month_at / days_in_month_at and the
// sim.days_in_* / sim.is_leap fields
mod test_calendar_builtins;

// The date stepped forward one step at a time, against the timestamp
mod test_calendar_stepping;

#[cfg(test)]
mod test_opportunistic_demand;

// The ordering module names every node type in its matches (ADR-0008 §2)
mod test_ordering_exhaustive;

// The order phase visits nodes in reverse definition order
mod test_ordering_visit_order;

// Nodes with several incoming regulated links
mod test_ordering_inlets;

// Mass balance at outlets with no link
mod test_mass_balance_outfalls;

// Inputs that ask a node for negative water
mod test_negative_flow;

// Unregulated user: supply outlets (ds_2 to ds_4)
mod test_unregulated_user_supply_outlets;
mod test_splitter_without_ds_2;
mod test_storage_without_an_outlet;

// Regulated user: supply outlets (ds_2 to ds_4)
mod test_regulated_user_supply_outlets;

// Storage: the order it places, and what is en route to a target level
mod test_storage_order_results;

// [crop.*] sections
mod test_crop_sections;
mod test_field_crops;

// Field node: the soil water balance
mod test_field_soil;

// Field node: orders from a storage, takes what the soil has room for
mod test_field_node;

// Confluence order routing (regulated = <upstream node(s)>)
mod test_confluence_order_routing;

// Splitter: regulated orders on the effluent (ds_2) link
mod test_splitter_regulated_effluent;

// Rerunning one model object: no state may leak from one run into the next
mod test_rerun_state;
mod test_output_casing;
mod test_static_properties;
mod test_streaming_results;
mod test_linter_schema;

// Loss node: the optional `rate` expression overriding the loss table
mod test_loss_rate;

// Inputs must share the simulation grid's time of day
mod test_input_phase;

// Node names, [outputs] layout and expression references (#442)
mod test_reference_validation;

// Section headers and keys in any case
mod test_case_forgiving_ini;

// User nodes: `accounts` as a combination with `|`, `&` and parentheses (#507)
mod test_account_combinations;
mod test_account_debit_factor;

// Orders through loss and splitter tables, against an oracle of the intended behaviour (ADR-0029)
mod test_removal_table_ordering;

// The slope of each segment of a loss or splitter table as an optimisable parameter (ADR-0030)
mod test_table_slope_params;
