//! Exposed parameters: the numbers a loaded model offers to be read and set
//! by address, in place, without rebuilding the model.
//!
//! An address is `const.<name>` or `node.<node>.<param>`. Most exposed
//! parameters are model properties as the model file holds them (a GR4J
//! node's `x1`). A few are reparameterised, and are not model properties: a
//! ratio such as Sacramento's `sarvaonpctim` sets `sarva` from `pctim`.
//!
//! Everything that sets exposed parameters goes through [`ExposedParamSet`],
//! so that the optimiser and a caller setting values by hand apply them in
//! the same order and under the same rules.
//!
//! The per-component half of this is the `OptimisableComponent` trait, which
//! still carries the name it had when the optimiser was its only user.

use crate::model::Model;
use crate::nodes::Node;
use std::fmt;

/// What a `const.*` address that names no constant of the model does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnseenConstant {
    /// The constant is registered, and set like any other. The optimiser has
    /// always done this.
    Register,
    /// The address is refused.
    Refuse,
}

/// Why a set of addresses could not be resolved, or an address not read.
///
/// The fields are the parts a caller needs to word the message for its own
/// reader: the optimiser speaks of mapping a parameter, and other callers of
/// setting one. `Display` gives the second wording.
#[derive(Debug, Clone, PartialEq)]
pub enum ExposedParamError {
    /// The address is neither `const.<name>` nor `node.<node>.<param>`.
    InvalidAddress { address: String },
    /// The address names a constant the model does not have.
    UnknownConstant { address: String },
    /// The address names a node the model does not have.
    NodeNotFound { address: String, node: String },
    /// The node is of a type that exposes no parameters.
    NoExposedParams { address: String, node: String, node_type: String },
    /// The node does not expose this parameter. `reason` is the node's own
    /// account.
    NotExposed { address: String, reason: String },
    /// A ratio that cannot be worked out, because the model holds a zero
    /// denominator and the denominator is not set alongside it.
    UndefinedRatio {
        address: String,
        reason: String,
        numerator_address: String,
        denominator_address: String,
    },
    /// Two addresses that cannot be set together, because `address` sets
    /// `numerator_address` and so does `other`.
    Clash { address: String, other: String, numerator_address: String },
    /// The same parameter named twice.
    Duplicate { address: String, other: String },
    /// A component refused a value for a parameter it had read back.
    SetFailed { reason: String },
}

impl ExposedParamError {
    /// True when the address names nothing the model exposes, as against a
    /// set of addresses that exist but cannot be used together.
    pub fn is_unknown_address(&self) -> bool {
        matches!(self,
            Self::InvalidAddress { .. } | Self::UnknownConstant { .. } | Self::NodeNotFound { .. }
            | Self::NoExposedParams { .. } | Self::NotExposed { .. })
    }
}

impl fmt::Display for ExposedParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress { address } => write!(f,
                "Invalid address: '{}'. Expected 'node.name.param' or 'const.constant_name'", address),
            Self::UnknownConstant { address } => write!(f,
                "'{}' is not a constant of this model", address),
            Self::NodeNotFound { node, .. } => write!(f, "Node not found: {}", node),
            Self::NoExposedParams { node, node_type, .. } => write!(f,
                "Node '{}' (type: {}) exposes no parameters", node, node_type),
            Self::NotExposed { address, reason } => write!(f,
                "'{}' is not an exposed parameter: {}", address, reason),
            Self::UndefinedRatio { address, reason, numerator_address, denominator_address } => write!(f,
                "Cannot set '{}': {}. Set '{}' as well, set '{}' directly, \
                 or give '{}' a non-zero value in the model.",
                address, reason, denominator_address, numerator_address, denominator_address),
            Self::Clash { address, other, numerator_address } => write!(f,
                "'{}' and '{}' cannot both be set: '{}' sets '{}'",
                address, other, address, numerator_address),
            Self::Duplicate { address, other } => write!(f,
                "'{}' and '{}' name the same parameter", address, other),
            Self::SetFailed { reason } => write!(f, "{}", reason),
        }
    }
}

/// An address, resolved to where its value lives.
#[derive(Clone, PartialEq)]
enum Target {
    /// A constant in the data cache's constants table.
    Constant(usize),
    /// A node parameter, set through OptimisableComponent::set_param.
    NodeParam { node_idx: usize, param_name: String },
}

/// One thing set on the model each time values are applied.
#[derive(Clone)]
enum Step {
    /// The address at this index, at the value given for it.
    Given(usize),
    /// A parameter that was not named but is stored together with one that
    /// was (OptimisableComponent::params_stored_together), at the value it
    /// held when the addresses were resolved.
    Held { node_idx: usize, param_name: String, value: f64 },
}

/// A ratio among the addresses (OptimisableComponent::ratio_of).
#[derive(Clone)]
struct RatioParam {
    /// Its index among the addresses.
    address_idx: usize,
    node_idx: usize,
    /// The numerator it sets, and its address ("node.name.param").
    numerator: &'static str,
    numerator_address: String,
}

/// Resolve one address to its target, changing nothing.
fn resolve_address(model: &Model, address: &str) -> Result<Target, ExposedParamError> {
    let folded = address.to_lowercase();
    let parts: Vec<&str> = folded.split('.').collect();
    if parts.len() >= 2 && parts[0] == "const" {
        model.data_cache.constants.get_idx(&folded)
            .map(Target::Constant)
            .ok_or_else(|| ExposedParamError::UnknownConstant { address: address.to_string() })
    } else if parts.len() == 3 && parts[0] == "node" {
        // The node is looked up as the caller spelled it. Node names are
        // matched without regard to case, and the message keeps the spelling.
        let node_name = address.split('.').nth(1).unwrap_or(parts[1]);
        let node_idx = model.get_node_idx(node_name)
            .ok_or_else(|| ExposedParamError::NodeNotFound {
                address: address.to_string(),
                node: node_name.to_string(),
            })?;
        let node = &model.nodes[node_idx];
        if node.optimisable().is_none() {
            return Err(ExposedParamError::NoExposedParams {
                address: address.to_string(),
                node: node_name.to_string(),
                node_type: node.get_type_as_string(),
            });
        }
        Ok(Target::NodeParam { node_idx, param_name: parts[2].to_string() })
    } else {
        Err(ExposedParamError::InvalidAddress { address: folded })
    }
}

/// A list of addresses resolved against one model, ready to have values
/// applied any number of times with no string work per application.
///
/// Resolving checks every address and works out the order to set them in.
/// Ratios are set last, so each is computed from the denominator given in
/// the same application. Parameters stored together are set as a group.
#[derive(Clone)]
pub struct ExposedParamSet {
    /// One entry per address, in order.
    targets: Vec<Target>,
    /// What to set on each application, in order.
    steps: Vec<Step>,
    /// The numerators the ratios set, for reporting.
    ratios: Vec<RatioParam>,
}

impl ExposedParamSet {
    /// Resolve `addresses` against `model`. Nothing is set. With
    /// [`UnseenConstant::Register`], a constant the model does not have is
    /// registered, which is the one change resolving can make to the model.
    pub fn resolve(
        model: &mut Model,
        addresses: &[&str],
        unseen_constant: UnseenConstant,
    ) -> Result<Self, ExposedParamError> {
        let n = addresses.len();

        // Resolve every address first: node names are looked up case-
        // insensitively, so the checks below compare resolved targets, not
        // the strings as the caller spelled them.
        let mut targets = Vec::with_capacity(n);
        for address in addresses {
            let target = match resolve_address(model, address) {
                Err(ExposedParamError::UnknownConstant { .. }) if unseen_constant == UnseenConstant::Register => {
                    Target::Constant(model.data_cache.constants.add_if_needed_and_get_idx(address))
                }
                other => other?,
            };
            targets.push(target);
        }
        // The index of the address that names `name` on node `node_idx`.
        let named = |node_idx: usize, name: &str| -> Option<usize> {
            targets.iter().position(|t| matches!(t,
                Target::NodeParam { node_idx: n, param_name } if *n == node_idx && param_name == name))
        };

        let mut steps = Vec::with_capacity(n);
        let mut ratios: Vec<RatioParam> = Vec::new();
        let mut ratio_order = Vec::new();
        // Nodes whose stored-together parameters are already among the steps.
        let mut set_together: Vec<usize> = Vec::new();
        for (i, target) in targets.iter().enumerate() {
            let Target::NodeParam { node_idx, param_name } = target else {
                steps.push(Step::Given(i));
                continue;
            };
            let address = addresses[i];
            let node_name = address.split('.').nth(1).unwrap();
            let component = model.nodes[*node_idx].optimisable().unwrap();
            // get_param reads every name set_param can set (see the trait),
            // so a name that does not read back is refused.
            match component.ratio_of(param_name) {
                Some(r) => {
                    let numerator_address = format!("node.{}.{}", node_name, r.numerator);
                    let denominator_address = format!("node.{}.{}", node_name, r.denominator);
                    // A ratio is undefined when the model holds a zero
                    // denominator, and named alone it would set nothing.
                    // A named denominator is written before the ratio on
                    // every application, so the model's value does not
                    // matter then and is not read.
                    if named(*node_idx, r.denominator).is_none() {
                        component.get_param(param_name).map_err(|reason| ExposedParamError::UndefinedRatio {
                            address: address.to_string(),
                            reason,
                            numerator_address: numerator_address.clone(),
                            denominator_address,
                        })?;
                    }
                    ratio_order.push(i);
                    ratios.push(RatioParam {
                        address_idx: i,
                        node_idx: *node_idx,
                        numerator: r.numerator,
                        numerator_address,
                    });
                }
                None => {
                    let not_exposed = |reason| ExposedParamError::NotExposed {
                        address: address.to_string(),
                        reason,
                    };
                    component.get_param(param_name).map_err(not_exposed)?;
                    let together = component.params_stored_together();
                    if !together.iter().any(|name| name == param_name) {
                        steps.push(Step::Given(i));
                    } else if !set_together.contains(node_idx) {
                        // The parameters stored with this one, in the
                        // component's order, the first time the node is met.
                        // Those before the first named one are left alone:
                        // nothing set after them rewrites them.
                        set_together.push(*node_idx);
                        let first_named = together.iter()
                            .position(|name| named(*node_idx, name).is_some())
                            .expect("this parameter is among them and is named");
                        for name in together.into_iter().skip(first_named) {
                            match named(*node_idx, &name) {
                                Some(j) => steps.push(Step::Given(j)),
                                None => {
                                    let value = component.get_param(&name).map_err(not_exposed)?;
                                    steps.push(Step::Held { node_idx: *node_idx, param_name: name, value });
                                }
                            }
                        }
                    }
                }
            }
        }

        // A ratio cannot be named with its numerator, nor with another
        // ratio that sets the same numerator.
        for r in &ratios {
            let clash = named(r.node_idx, r.numerator)
                .or_else(|| ratios.iter()
                    .find(|o| o.node_idx == r.node_idx && o.numerator == r.numerator && o.address_idx != r.address_idx)
                    .map(|o| o.address_idx));
            if let Some(other) = clash {
                return Err(ExposedParamError::Clash {
                    address: addresses[r.address_idx].to_string(),
                    other: addresses[other].to_string(),
                    numerator_address: r.numerator_address.clone(),
                });
            }
        }

        steps.extend(ratio_order.into_iter().map(Step::Given));
        Ok(Self { targets, steps, ratios })
    }

    /// Set the parameters on `model`: `values[i]` is the value for the i-th
    /// address. Values are written as given. The engine checks them at the
    /// start of the next run, as it checks the values a model file holds.
    pub fn apply(&self, model: &mut Model, values: &[f64]) -> Result<(), String> {
        for step in &self.steps {
            let (node_idx, param_name, value) = match step {
                Step::Held { node_idx, param_name, value } => (*node_idx, param_name, *value),
                Step::Given(i) => match &self.targets[*i] {
                    Target::Constant(idx) => {
                        model.data_cache.constants.set_value_by_idx(*idx, values[*i]);
                        continue;
                    }
                    Target::NodeParam { node_idx, param_name } => (*node_idx, param_name, values[*i]),
                },
            };
            model.nodes[node_idx].optimisable_mut()
                .expect("checked when the addresses were resolved")
                .set_param(param_name, value)
                .map_err(|e| format!("Error setting {}: {}", param_name, e))?;
        }
        Ok(())
    }

    /// The numerators the ratios among the addresses set, as (address, value)
    /// read from `model` now: Sacramento's `sarva` when `sarvaonpctim` is
    /// among them. These are not themselves among the addresses.
    pub fn set_by_ratios(&self, model: &Model) -> Vec<(String, f64)> {
        self.ratios.iter()
            .map(|r| {
                let value = model.nodes[r.node_idx].optimisable()
                    .expect("checked when the addresses were resolved")
                    .get_param(r.numerator)
                    .expect("a numerator is a plain parameter and always reads back");
                (r.numerator_address.clone(), value)
            })
            .collect()
    }

    /// The first two addresses that name the same parameter, if any do.
    fn duplicate(&self) -> Option<(usize, usize)> {
        self.targets.iter().enumerate().find_map(|(i, target)| {
            self.targets[..i].iter().position(|earlier| earlier == target).map(|j| (j, i))
        })
    }
}

/// The addresses of the parameters `model` exposes: its constants, then each
/// node's parameters in file order, each node as named.
///
/// This is the list to offer a modeller. It is not every address that can be
/// set: a node that offers a ratio leaves out the numerator the ratio sets.
pub fn list(model: &Model) -> Vec<String> {
    use crate::numerical::opt::OptimisableComponent;

    // Constants are listed with their "const." prefix already.
    let mut addresses = model.data_cache.list_params();
    for node in &model.nodes {
        if let Some(component) = node.optimisable() {
            for param in component.list_params() {
                addresses.push(format!("node.{}.{}", node.get_name(), param));
            }
        }
    }
    addresses
}

/// The value of one exposed parameter, as the model holds it now.
///
/// A ratio whose denominator is zero has no value, and reads as NaN.
pub fn get(model: &Model, address: &str) -> Result<f64, ExposedParamError> {
    match resolve_address(model, address)? {
        Target::Constant(idx) => Ok(model.data_cache.constants.get_value(idx)),
        Target::NodeParam { node_idx, param_name } => {
            let component = model.nodes[node_idx].optimisable()
                .expect("resolve_address refuses a node that exposes nothing");
            match component.get_param(&param_name) {
                Ok(value) => Ok(value),
                Err(_) if component.ratio_of(&param_name).is_some() => Ok(f64::NAN),
                Err(reason) => Err(ExposedParamError::NotExposed { address: address.to_string(), reason }),
            }
        }
    }
}

/// Set exposed parameters on `model`, once. Every address is checked before
/// any value is written, so a refused call leaves the model as it was.
///
/// A constant the model does not have is refused, and so is a parameter
/// named twice. For the order values are written in, see [`ExposedParamSet`].
pub fn set(model: &mut Model, values: &[(&str, f64)]) -> Result<(), ExposedParamError> {
    let addresses: Vec<&str> = values.iter().map(|(address, _)| *address).collect();
    let resolved = ExposedParamSet::resolve(model, &addresses, UnseenConstant::Refuse)?;
    if let Some((first, second)) = resolved.duplicate() {
        return Err(ExposedParamError::Duplicate {
            address: addresses[first].to_string(),
            other: addresses[second].to_string(),
        });
    }
    let values: Vec<f64> = values.iter().map(|(_, value)| *value).collect();
    resolved.apply(model, &values)
        .map_err(|reason| ExposedParamError::SetFailed { reason })
}
