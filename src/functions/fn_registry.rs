/// Registry of user-defined functions from the `[fn]` section.
///
/// Functions are declared signature-as-key (`net_demand(pop, doy) = body`)
/// — the name appears exactly once — and called as `fn.net_demand(...)`
/// (namespaced, never bare, per ADR-0006 §2.5). Bodies are parsed
/// once here at model load; every call site is then inlined at lowering
/// (function semantics, macro implementation — see
/// `crate::functions::inline`), so nothing downstream of inlining knows
/// functions exist and calls cost nothing at runtime.
///
/// Definitions may live anywhere in the model file: functions are passive
/// (no execution time of their own), following the `[table.*]` precedent.

use rustc_hash::FxHashMap;
use std::sync::Arc;
use crate::functions::ast::{ExpressionNode, Program, Stmt};
use crate::functions::functions::reserved_name_kind;
use crate::misc::misc_functions::is_valid_bare_name;

/// One user-defined function: parsed body plus the original text for
/// round-trip serialization.
#[derive(Debug)]
pub struct FnDef {
    /// Lowercase name (matching is case-insensitive, like everything).
    pub name: String,
    /// Ordered, lowercase parameter names. Calls bind positionally.
    pub params: Vec<String>,
    /// The parsed body. Expression bodies are normalized to a Program with
    /// zero statements, so the inliner handles one shape.
    pub body: Program,
    /// Key exactly as written in the model file (for serialization).
    pub original_key: String,
    /// Body exactly as written (for serialization).
    pub original_body: String,
}

/// The `[fn]` section, parsed. Insertion order is preserved for round-trip
/// serialization. Defs are Arc-shared so cloning a model's DataCache stays
/// cheap (the `TableRegistry` pattern).
#[derive(Debug, Clone, Default)]
pub struct FnRegistry {
    map: FxHashMap<String, Arc<FnDef>>,
    order: Vec<String>,
}

impl FnRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Look up a function by its bare name, in any case (no `fn.` prefix).
    pub fn get(&self, bare_name: &str) -> Option<&Arc<FnDef>> {
        self.map.get(&bare_name.to_ascii_lowercase())
    }

    /// Iterate definitions in file order (for serialization).
    pub fn iter_in_order(&self) -> impl Iterator<Item = &Arc<FnDef>> {
        self.order.iter().filter_map(|n| self.map.get(n))
    }

    /// Parse one `[fn]` line — `name(params...) = body` arrives as
    /// key = "name(params...)", value = body text — and insert it.
    ///
    /// Validation: bare lowercase-folded names; parameters distinct; neither
    /// name nor parameters may shadow a builtin or reserved word; duplicate
    /// function names are fatal regardless of arity (fixed signatures, no
    /// overloads — design §8.1).
    pub fn parse_and_insert(&mut self, key: &str, body_text: &str) -> Result<(), String> {
        let (name, params) = parse_signature(key)?;

        if self.map.contains_key(&name) {
            return Err(format!(
                "duplicate function '{}' in [fn] section (one definition per name; \
                 there are no overloads)",
                name
            ));
        }

        let body = parse_body(body_text)
            .map_err(|e| format!("in function '{}': {}", name, e))?;
        check_closed(&name, &params, &body)?;

        self.order.push(name.clone());
        self.map.insert(name.clone(), Arc::new(FnDef {
            name,
            params,
            body,
            original_key: key.trim().to_string(),
            original_body: body_text.trim().to_string(),
        }));
        Ok(())
    }

    /// Verify the call graph is a DAG (no recursion, direct or mutual),
    /// naming the cycle in the error. Run once at model load so even an
    /// UNUSED cyclic definition is rejected — the inliner's expansion stack
    /// would only catch cycles that are actually called.
    pub fn check_dag(&self) -> Result<(), String> {
        // Iterative DFS with three-colour marking over fn->fn edges.
        #[derive(Clone, Copy, PartialEq)]
        enum Mark { White, Grey, Black }
        let mut marks: FxHashMap<&str, Mark> =
            self.map.keys().map(|k| (k.as_str(), Mark::White)).collect();

        for start in self.map.keys() {
            if marks[start.as_str()] != Mark::White {
                continue;
            }
            // Stack of (node, remaining callees); path for cycle reporting.
            let mut path: Vec<&str> = Vec::new();
            let mut stack: Vec<(&str, Vec<String>)> =
                vec![(start.as_str(), self.callees(start))];
            marks.insert(start.as_str(), Mark::Grey);
            path.push(start.as_str());

            while let Some((node, callees)) = stack.last_mut() {
                if let Some(callee) = callees.pop() {
                    // Unknown callees are reported at inline time with call
                    // context; the DAG check only follows known names.
                    let Some((key, _)) = self.map.get_key_value(&callee) else {
                        continue;
                    };
                    match marks[key.as_str()] {
                        Mark::Black => {}
                        Mark::Grey => {
                            let mut chain: Vec<&str> = path
                                .iter()
                                .skip_while(|n| **n != key.as_str())
                                .copied()
                                .collect();
                            chain.push(key.as_str());
                            return Err(format!(
                                "function definitions are recursive, which is not allowed: fn.{}",
                                chain.join(" -> fn.")
                            ));
                        }
                        Mark::White => {
                            marks.insert(key.as_str(), Mark::Grey);
                            path.push(key.as_str());
                            stack.push((key.as_str(), self.callees(key)));
                        }
                    }
                } else {
                    marks.insert(node, Mark::Black);
                    path.pop();
                    stack.pop();
                }
            }
        }
        Ok(())
    }

    /// Bare lowercase names of fn.* calls made by `name`'s body.
    fn callees(&self, name: &str) -> Vec<String> {
        fn walk(stmts: &[Stmt], out: &mut Vec<String>) {
            for stmt in stmts {
                match stmt {
                    Stmt::Assign { expr, .. } | Stmt::Assert { expr, .. } => {
                        collect_fn_call_names(expr, out)
                    }
                    // Parser output never contains Cond (inliner-only), but
                    // walk it anyway so the check can't silently miss edges.
                    Stmt::Cond { cond, then_stmts, else_stmts } => {
                        collect_fn_call_names(cond, out);
                        walk(then_stmts, out);
                        walk(else_stmts, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        if let Some(def) = self.map.get(name) {
            walk(&def.body.stmts, &mut out);
            collect_fn_call_names(&def.body.result, &mut out);
        }
        out
    }
}

/// Collect the bare lowercase names of all `fn.*` calls in an expression.
pub fn collect_fn_call_names(expr: &ExpressionNode, out: &mut Vec<String>) {
    match expr {
        ExpressionNode::Constant { .. }
        | ExpressionNode::Variable { .. }
        | ExpressionNode::VariableWithOffset { .. } => {}
        ExpressionNode::BinaryOp { left, right, .. } => {
            collect_fn_call_names(left, out);
            collect_fn_call_names(right, out);
        }
        ExpressionNode::UnaryOp { operand, .. } => collect_fn_call_names(operand, out),
        ExpressionNode::FunctionCall { func, args } => {
            if let crate::functions::ast::FunctionRef::Named(name) = func {
                if let Some(bare) = name.to_lowercase().strip_prefix("fn.") {
                    out.push(bare.to_string());
                }
            }
            for a in args {
                collect_fn_call_names(a, out);
            }
        }
    }
}

/// Parse a signature key: `name(a, b)` or `name()`.
///
/// Names are validated against the bare-name rule, in either case, and then
/// folded to lowercase, so `Net_Demand(X)` defines `fn.net_demand` with
/// parameter `x` (ADR-0031 §2).
fn parse_signature(key: &str) -> Result<(String, Vec<String>), String> {
    let key = key.trim();
    let open = key.find('(').ok_or_else(|| format!(
        "invalid [fn] key '{}': expected a signature like name(a, b) or name()",
        key
    ))?;
    if !key.ends_with(')') {
        return Err(format!("invalid [fn] key '{}': signature must end with ')'", key));
    }

    let name = key[..open].trim().to_string();
    validate_definition_name(&name, "function name")?;
    let name = name.to_ascii_lowercase();

    let inner = key[open + 1..key.len() - 1].trim();
    let mut params: Vec<String> = Vec::new();
    if !inner.is_empty() {
        for p in inner.split(',') {
            let p = p.trim().to_string();
            validate_definition_name(&p, "parameter")?;
            let folded = p.to_ascii_lowercase();
            if params.contains(&folded) {
                return Err(format!("duplicate parameter '{}' in signature '{}'", p, key));
            }
            params.push(folded);
        }
    }
    Ok((name, params))
}

/// A definition name must satisfy the strict bare rule and be free of every
/// reserved tier. Both halves live in single-source homes
/// (misc_functions::is_valid_bare_name; functions::reserved_name_kind) so a
/// growing language extends them in exactly one place each.
fn validate_definition_name(name: &str, what: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(format!("{} is empty", what));
    }
    if !is_valid_bare_name(name) {
        return Err(format!(
            "{} '{}' must be a bare name: a letter, then letters, digits or underscores",
            what, name
        ));
    }
    if let Some(kind) = reserved_name_kind(&name.to_ascii_lowercase()) {
        return Err(format!(
            "{} '{}' collides with a {}",
            what, name, kind
        ));
    }
    Ok(())
}

/// A body sees only its parameters, its own locals and model references, never
/// its caller's locals (ADR-0036). So every bare name it reads must be a
/// parameter or a local assigned above the read.
fn check_closed(name: &str, params: &[String], body: &Program) -> Result<(), String> {
    let mut unknown: Vec<String> = body.get_external_variables().into_iter()
        .filter(|v| !v.contains('.') && !params.contains(&v.to_lowercase()))
        .collect();
    unknown.sort();
    let Some(v) = unknown.first() else { return Ok(()) };
    let lower = v.to_lowercase();
    let problem = match reserved_name_kind(&lower) {
        _ if lower == "this" => "a bare 'this' has no meaning in a function body \
            (write this.<name> to read the calling node)".to_string(),
        Some("reserved word") => format!("'{}' is a reserved word, not a value", v),
        Some(kind) => format!("'{}' is a {}, so it must be called with parentheses", v, kind),
        None => format!(
            "'{}' is not a parameter, and is not assigned above its use (a function cannot \
             read its caller's local variables, and a model reference needs a prefix such \
             as data. or node.)",
            v
        ),
    };
    Err(format!("in function '{}': {}", name, problem))
}

/// Parse a function body: a `{ ... }` block or a plain expression, either
/// way normalized to a Program.
fn parse_body(text: &str) -> Result<Program, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("function body is empty".to_string());
    }
    if trimmed.starts_with('{') {
        let parsed = crate::functions::parse_program(trimmed)
            .map_err(|e| format!("failed to parse body: {}", e))?;
        Ok(parsed.program().clone())
    } else {
        let parsed = crate::functions::parse_function(trimmed)
            .map_err(|e| format!("failed to parse body: {}", e))?;
        Ok(Program { stmts: vec![], result: parsed.get_ast().clone() })
    }
}

#[cfg(test)]
mod reserved_registry_tests {
    use crate::functions::functions::{reserved_name_kind, STATEFUL_FUNCTIONS};

    /// Ties STATEFUL_FUNCTIONS (the reservation registry) to
    /// lower_stateful_call (the resolution site): every registered name must
    /// actually lower, so the two cannot drift apart when the language grows.
    #[test]
    fn stateful_lowering_covers_registry() {
        let mut cache = crate::data_management::data_cache::DataCache::new();
        for name in STATEFUL_FUNCTIONS {
            let expr = match name {
                // Calendar-window families first: they also start with
                // "moving_" but take a different shape than the generic
                // fixed-window case below (years: x, n, wy_month;
                // months/days: x, n — no element default).
                n if n.ends_with("_years") => format!("{}(data.x, 3, 6)", n),
                n if n.ends_with("_months") || n.ends_with("_days") =>
                    format!("{}(data.x, 3)", n),
                n if n.starts_with("moving_") => format!("{}(data.x, 3, 0)", n),
                "steps_since" => "steps_since(data.x > 0)".to_string(),
                "latch" => "latch(data.x, sim.new_month, 0)".to_string(),
                n => format!("{}(data.x, sim.new_month)", n),
            };
            let result = crate::model_inputs::DynamicInput::from_string(
                &expr, &mut cache, false, None);
            assert!(result.is_ok(),
                "STATEFUL_FUNCTIONS entry '{}' does not lower ('{}'): {:?} — \
                 either remove it from the registry or add its lower_stateful_call arm",
                name, expr, result.err());
        }
    }

    /// The three tiers answer for the names the guards depend on.
    #[test]
    fn reserved_tiers_answer() {
        assert_eq!(reserved_name_kind("min"), Some("builtin function"));
        assert_eq!(reserved_name_kind("clamp"), Some("builtin function"));
        assert_eq!(reserved_name_kind("steps_since"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_mean"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_sum_years"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_min_years"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_max_years"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_sum_months"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_max_months"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_sum_days"), Some("stateful function"));
        assert_eq!(reserved_name_kind("moving_max_days"), Some("stateful function"));
        assert_eq!(reserved_name_kind("assert"), Some("reserved word"));
        assert_eq!(reserved_name_kind("this"), Some("reserved word"));
        assert_eq!(reserved_name_kind("nan"), Some("reserved word"));
        assert_eq!(reserved_name_kind("inf"), Some("reserved word"));
        assert_eq!(reserved_name_kind("headroom"), None);
    }
}
