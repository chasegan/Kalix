use std::collections::HashMap;

/// A name-addressable cache of scalar f64 values, indexed both by name and by a
/// stable integer idx for fast repeated access.
///
/// Every name-taking entry point lowercases its `name` argument by design, to
/// ensure case-insensitivity.
#[derive(Clone, Default)]
pub struct ConstantsCache {

    // Vectors that collectively define a table of the constants in the ConstantsCache
    names: Vec<String>,
    is_assigned: Vec<bool>,
    value: Vec<f64>,

    // Dictionary to quickly look up the idx (row) in the above vectors if you only know the name
    name_idx_map: HashMap<String, usize>,

    /// Bumped by every value write, so DataCache can tell whether its hoisted
    /// expression values were computed from the current values.
    version: u64,
}

impl ConstantsCache {
    pub fn new() -> Self {
        Self {
            ..Default::default()
        }
    }

    // ----------- PRIVATE

    /// Extends the vectors with given values of name, is_assigned, and value. Updates the
    /// name_idx_map, and then returns the idx (which = len()-1).
    fn push(&mut self, name: String, is_assigned: bool, value: f64) -> usize {
        self.names.push(name.clone());
        self.is_assigned.push(is_assigned);
        self.value.push(value);
        let idx = self.names.len() - 1;
        self.name_idx_map.insert(name, idx);
        idx
    }

    // ----------- PUBLIC

    /// Adds a constant to the ConstantCache if it doesn't already exist, and then returns the idx.
    /// Consumers can use this to say
    ///    "Hey I'm going to want to use a constant called this. Please register the name and give
    ///    me an idx that I can use for quick access later."
    pub fn add_if_needed_and_get_idx(&mut self, name: &str) -> usize {
        let name = name.to_lowercase();
        if let Some(idx) = self.name_idx_map.get(name.as_str()) {
            *idx
        } else {
            self.push(name, false, 0f64)
        }
    }

    /// Returns the index of a constant if it exists
    pub fn get_idx(&self, name: &str) -> Option<usize> {
        self.name_idx_map.get(name.to_lowercase().as_str()).copied()
    }

    /// This provides fast access to the f64 values given an idx. Consumers can use this to say
    ///    "Here is an idx I have been provided. Give me the value."
    ///
    /// # Safety & Performance
    ///
    /// This method does NOT perform bounds checking for maximum performance in the hot path.
    /// Passing an invalid index will panic. Use only indices obtained from
    /// `add_if_needed_and_get_idx()` or `set_value()`.
    ///
    /// This method does not check that the constant has been assigned a value. Call
    /// `assert_all_constants_have_assigned_values()` before the model run to validate.
    pub fn get_value(&self, idx: usize) -> f64 {
        self.value[idx]
    }

    /// Sets the value of a constant and returns the idx. If the constant does not already exist
    /// it will be added.
    pub fn set_value(&mut self, name: &str, value: f64) -> usize {
        // add_if_needed_and_get_idx normalizes the name.
        let idx = self.add_if_needed_and_get_idx(name);
        self.value[idx] = value;
        self.is_assigned[idx] = true;
        self.version += 1;
        idx
    }

    /// Set the value of an existing constant by index (fast path for the
    /// optimiser, which resolves each target's index once per run).
    pub fn set_value_by_idx(&mut self, idx: usize, value: f64) {
        self.value[idx] = value;
        self.is_assigned[idx] = true;
        self.version += 1;
    }

    /// Count of value writes so far; changes whenever any value may have.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Get the number of constants
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Check that all constants have been assigned values.
    /// Use this before the model run to check that everything is okay.
    pub fn assert_all_constants_have_assigned_values(&self) -> Result<(), String> {
        for i in 0..self.len() {
            if !self.is_assigned[i] {
                return Err(format!(
                    "Unknown constant '{0}'. Declare it in [const] as '{0} = <number>'.", self.names[i]));
            }
        }
        Ok(())
    }

    /// Get the value of a constant by name
    pub fn get_value_by_name(&self, name: &str) -> Result<f64, String> {
        match self.name_idx_map.get(name.to_lowercase().as_str()) {
            Some(&idx) => Ok(self.value[idx]),
            None => Err(format!("Constant '{}' does not exist", name)),
        }
    }

    /// List all constant names
    pub fn list_names(&self) -> Vec<String> {
        self.names.clone()
    }

    /// Get all constants as (name, value) tuples
    ///
    /// Helper for saving the model to INI. Do NOT use in simulation-time code - this is slow
    /// due to cloning. Use `get_value(idx)` instead for performance-critical code.
    pub fn get_name_value_pairs(&self) -> Vec<(String, f64)> {
        self.names.iter()
            .zip(self.value.iter())
            .map(|(name, &value)| (name.clone(), value))
            .collect()
    }
}