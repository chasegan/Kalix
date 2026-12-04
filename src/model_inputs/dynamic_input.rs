//! Dynamic Input - Optimized expression evaluation for model inputs
//!
//! This module provides a high-performance input mechanism that allows model nodes
//! to accept constants, direct data references, or complex function expressions with
//! zero or minimal overhead.
//!
//! # Performance Characteristics
//!
//! - `None`: Zero overhead (returns 0.0)
//! - `DirectReference`: Zero overhead (single array lookup)
//! - `DirectConstantReference`: Zero overhead (single array lookup)
//! - `Constant`: Zero overhead (returns stored value)
//! - `Function`: Minimal overhead — a tree walk of pure arithmetic. Evaluation is
//!   infallible and allocation-free: unknown functions and wrong argument counts are
//!   rejected when the expression is parsed (at model load), `if`/`&&`/`||`
//!   short-circuit, and variadic min/max/sum/mean fold an accumulator instead of
//!   building an argument buffer.
//!
//! # Error Handling - IEEE 754 Standard
//!
//! Mathematical operations follow IEEE 754 floating-point standard:
//! - Division by zero: `x / 0.0` → `+∞` (x > 0), `-∞` (x < 0), `NaN` (x = 0)
//! - Domain errors: `sqrt(-1)` → `NaN`, `ln(0)` → `-∞`, `asin(2)` → `NaN`
//! - Overflow: `exp(1000)` → `+∞`
//!
//! This allows simulations to continue running even with problematic data, while making
//! issues clearly visible in the output. Check for NaN/∞ in results to detect problems.

use std::collections::HashMap;
use std::sync::Arc;
use crate::data_management::data_cache::DataCache;
use crate::functions::{parse_function, EvaluationConfig, VariableContext};
use crate::functions::ast::{ExpressionNode, FunctionRef, Program, evaluate_binary_op, evaluate_unary_op};
use crate::functions::functions::BuiltinFunction;
use crate::functions::operators::{BinaryOperator, UnaryOperator};
use crate::model_inputs::linear_combination::{detect_linear_combination, equal_weight_u_params, invert_stick_breaking_weights};
use crate::misc::misc_functions::format_f64;
use crate::numerical::lookup_table::{LookupTable, LookupTable1D, LookupTable2D, TableRegistry};
// Short name for the lowered node type in the load-time rewrite passes.
use self::OptimizedExpressionNode as N;

/// Expand `this.` references in an expression to the full node reference.
///
/// Only replaces `this.` when it appears at a word boundary (i.e., not preceded by
/// an alphanumeric character or underscore). This avoids false matches inside node
/// names like `node.that_and_this.inflow`.
///
/// # Arguments
/// * `expression` - The expression string potentially containing `this.`
/// * `self_context` - The expanded prefix, e.g. `"node.my_node_name"`
///
/// # Returns
/// A new string with `this.` replaced by `"{self_context}."` at word boundaries
fn expand_this(expression: &str, self_context: &str) -> String {
    let pattern = b"this.";
    let bytes = expression.as_bytes();
    let mut result = String::with_capacity(expression.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + pattern.len() <= bytes.len() && &bytes[i..i + pattern.len()] == pattern {
            let at_word_boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if at_word_boundary {
                result.push_str(self_context);
                result.push('.');
                i += pattern.len();
                continue;
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }
    result
}

/// Expand bare `this` in a [var.*] definition to the var's own series name:
/// `this[-1, 0]` becomes `var.<block>.<key>[-1, 0]`. Per ADR-0006
/// §2.8, `this` names the enclosing definition — for a var that is the
/// series itself, so it takes no field (`this.x` is an error) and, because
/// a var can never read its own not-yet-written value, it must carry an
/// offset. Purely textual, on the definition's own text only: `this`
/// inside an [fn] body names the fn, never the calling var, so fn bodies
/// are deliberately not expanded with the var's context.
pub fn expand_var_this(expression: &str, series_name: &str) -> Result<String, String> {
    let pattern = b"this";
    let bytes = expression.as_bytes();
    let mut result = String::with_capacity(expression.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + pattern.len() <= bytes.len() && &bytes[i..i + pattern.len()] == pattern {
            let before_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after = bytes.get(i + pattern.len()).copied();
            let after_ok = !matches!(after, Some(c) if c.is_ascii_alphanumeric() || c == b'_');
            if before_ok && after_ok {
                if after == Some(b'.') {
                    return Err("'this' in a var definition is the var's own series and takes no \
                        field — write this[-1, 0]".to_string());
                }
                // Skip whitespace to check for the offset bracket.
                let mut j = i + pattern.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
                if bytes.get(j) != Some(&b'[') {
                    return Err("a var's self-reference reads its own history and needs an \
                        offset, e.g. this[-1, 0] (its current value is not written yet)".to_string());
                }
                result.push_str(series_name);
                i += pattern.len();
                continue;
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }
    Ok(result)
}

/// The two calendar-at-offset lookups (CALENDAR_FUNCTIONS in functions.rs):
/// what the calendar looks like `n` days from the current simulation date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarAtKind {
    /// `month_at(n)`: month (1-12) at current date + n days
    Month,
    /// `days_in_month_at(n)`: leap-aware length of that month
    DaysInMonth,
}

/// Simulation context field types for the `sim.*` namespace
///
/// These fields provide access to simulation date/time information within expressions.
/// Example usage: `if(sim.month >= 6 && sim.month <= 8, summer_rate, winter_rate)`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimField {
    /// Calendar year (e.g., 2020)
    Year,
    /// Month of year (1-12)
    Month,
    /// Day of month (1-31)
    Day,
    /// Day of year (1-366)
    DayOfYear,
    /// Current simulation step index (0-based)
    Step,
    /// Calendar-day boundary: 1.0 when this step's date differs from the
    /// previous step's, and at step 0 (structured_expressions_design.md §7)
    NewDay,
    /// Calendar-month boundary: 1.0 when this step's month differs from the
    /// previous step's, and at step 0
    NewMonth,
    /// Calendar-year boundary: 1.0 when this step's year differs from the
    /// previous step's, and at step 0
    NewYear,
    /// Days in the current month (28-31, leap-aware)
    DaysInMonth,
    /// Days in the current year (365 or 366)
    DaysInYear,
    /// 1.0 in a leap year, else 0.0
    IsLeap,
}

/// Parse a `sim.*` variable name into a SimField
fn parse_sim_field(name: &str) -> Option<SimField> {
    match name {
        "sim.year" => Some(SimField::Year),
        "sim.month" => Some(SimField::Month),
        "sim.day" => Some(SimField::Day),
        "sim.day_of_year" => Some(SimField::DayOfYear),
        "sim.step" => Some(SimField::Step),
        "sim.new_day" => Some(SimField::NewDay),
        "sim.new_month" => Some(SimField::NewMonth),
        "sim.new_year" => Some(SimField::NewYear),
        "sim.days_in_month" => Some(SimField::DaysInMonth),
        "sim.days_in_year" => Some(SimField::DaysInYear),
        "sim.is_leap" => Some(SimField::IsLeap),
        _ => None,
    }
}

/// Optimized AST that uses direct data cache indices instead of variable names
///
/// `repr(u8)` fixes the tag as one byte. Left to itself rustc chooses the
/// tag's encoding from the variants' payloads, so removing or adding a
/// variant can change how `evaluate` dispatches while the size stays 32
/// bytes and the size test stays green. That happened when the stateful
/// variants were split out: the tag moved into a niche, and speed test 3
/// measured 6% to 7% slower. Pinning the tag removed that, and so did
/// returning `OptStmt` to 88 bytes, each on its own. The mechanism is not
/// established, so time this enum whenever its variants change (per
/// ADR-0004 §3.4 and §4).
#[derive(Debug, Clone)]
#[repr(u8)]
pub enum OptimizedExpressionNode {
    /// A constant value
    Constant {
        value: f64
    },

    /// Direct reference to a data cache series by index (current timestep)
    DataCacheReference {
        cache_index: usize
    },

    /// Direct reference to a data cache series with temporal offset
    /// Offset convention: -ve = past, 0 = current, +ve = future
    /// default_value is used when offset goes outside available data range
    DataCacheReferenceWithOffset {
        cache_index: usize,
        offset: isize,
        default_value: f64
    },

    /// Direct reference to a constant cache value by index
    ConstantReference {
        cache_index: usize
    },

    /// Direct reference to a static property cache value by index
    StaticPropertyReference {
        cache_index: usize
    },

    /// Binary operation
    BinaryOp {
        left: Box<OptimizedExpressionNode>,
        op: BinaryOperator,
        right: Box<OptimizedExpressionNode>,
    },

    /// Unary operation
    UnaryOp {
        op: UnaryOperator,
        operand: Box<OptimizedExpressionNode>,
    },

    /// Single-argument built-in (abs, sqrt, sin, ..., round), lowered at
    /// construction to a plain function pointer — no dispatch, no argument
    /// buffer, no arity check on the hot path.
    Func1 {
        f: fn(f64) -> f64,
        arg: Box<OptimizedExpressionNode>,
    },

    /// Two-argument built-in (pow, atan2, infill, two-argument min/max),
    /// lowered to a function pointer.
    Func2 {
        f: fn(f64, f64) -> f64,
        a: Box<OptimizedExpressionNode>,
        b: Box<OptimizedExpressionNode>,
    },

    /// `if(cond, then, else)` — short-circuits: only the taken branch is
    /// evaluated. Expressions are pure, so this cannot change results; it only
    /// skips wasted work. The condition follows the same truthiness rule as
    /// before (non-zero is true, including NaN).
    If {
        cond: Box<OptimizedExpressionNode>,
        then_branch: Box<OptimizedExpressionNode>,
        else_branch: Box<OptimizedExpressionNode>,
    },

    /// Variadic built-in (min, max, sum, mean) evaluated by folding an
    /// accumulator over the children — no argument buffer is ever built.
    Fold {
        op: FoldOp,
        args: Vec<OptimizedExpressionNode>,
    },

    /// Simulation context reference (sim.* namespace)
    /// Provides access to date/time information during evaluation
    SimContext {
        field: SimField,
    },

    /// Calendar lookup at a day offset from the current simulation date:
    /// `month_at(n)` / `days_in_month_at(n)`. The offset (usually a
    /// constant) is rounded to whole days; evaluation is one O(1) civil-date
    /// conversion of the offset timestamp — the engine owns the calendar, so
    /// models stop hand-rolling leap logic that is only valid for one
    /// month-boundary crossing.
    CalendarAt {
        kind: CalendarAtKind,
        arg: Box<OptimizedExpressionNode>,
    },

    /// A program-local variable, resolved at lowering to an absolute slot in
    /// the DataCache expression-state arena. Same cost class as
    /// ConstantReference: one indexed read.
    Local {
        slot: usize,
    },

    /// Read side of a moving window (moving_sum/mean/min/max and the
    /// calendar windows); the sampled input and the advance live in the
    /// owner's [`StatefulNode`] list. Reading the statistic is one or two
    /// indexed loads.
    ///
    /// Arena layout (allocated per instance):
    /// - Sum/Mean: f region = [ring buffer; n] + [running sum] (n+1 slots);
    ///   u region = [head] (1 slot). O(1) advance: subtract evicted, add
    ///   incoming; the sum is recomputed from the ring on every wrap and on
    ///   NaN eviction, bounding both float drift and NaN poisoning.
    /// - Min/Max: f region = [deque values; n+1]; u region =
    ///   [deque expiry steps; n+1] + [head] + [len]. Monotonic deque,
    ///   amortised O(1); NaN inputs are skipped (window min/max suppress NaN
    ///   exactly as the min/max builtins do); an all-NaN window reads NaN.
    MovingWindow {
        op: WindowOp,
        /// Boxed so this variant doesn't set the size of EVERY expression
        /// tree node: three inline usizes grew the enum from 32 to 40 bytes,
        /// a measured cache-pressure regression across all models. One extra
        /// deref per window instance per step is far cheaper.
        slots: Box<WindowSlots>,
    },

    /// Read side of a single-slot stateful call (`*_since`, `latch`).
    /// Reading it is one indexed load. The advance lives in the owner's
    /// [`StatefulNode`] list.
    StateSlot {
        f_off: usize,
    },

    /// Named 1D lookup table (`table.<name>(x)`): clamped linear interpolation.
    /// The concrete table is resolved and embedded at lowering, so evaluation
    /// is a deref + binary search with no name or dimensionality dispatch.
    Lookup1D {
        table: Arc<LookupTable1D>,
        arg: Box<OptimizedExpressionNode>,
    },

    /// Named 2D lookup table (`table.<name>(col_key, row_key)`): exact-match
    /// column selection, then clamped linear interpolation down the column.
    /// A missed column match panics with the table name and offending key —
    /// see LookupTable2D::lookup.
    Lookup2D {
        table: Arc<LookupTable2D>,
        col_key: Box<OptimizedExpressionNode>,
        row_key: Box<OptimizedExpressionNode>,
    },

    /// Named 2D lookup table with `bilinear = true`
    /// (`table.<name>(col_key, row_key)`): clamped linear interpolation down
    /// the two bracketing columns, then between them. No exact-match panic.
    Lookup2DBilinear {
        table: Arc<LookupTable2D>,
        col_key: Box<OptimizedExpressionNode>,
        row_key: Box<OptimizedExpressionNode>,
    },
}

/// Accumulator operation for the variadic built-ins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldOp {
    Min,
    Max,
    Sum,
    Mean,
}

/// Statistic computed by a fixed-window `moving_*` call, including annual, monthly and daily
/// variants
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOp {
    // Fixed time step operations
    Sum,
    Mean,
    Min,
    Max,
    // Window measured in whole water years, anchored at wy_month
    SumYears { wy_month: u32 },
    MinYears { wy_month: u32 },
    MaxYears { wy_month: u32 },
    // Window measured in whole calendar months
    SumMonths,
    MinMonths,
    MaxMonths,
    // Window measured in whole calendar days
    SumDays,
    MinDays,
    MaxDays,
}

/// Arena addressing for one moving-window instance, boxed off the
/// OptimizedExpressionNode variant to keep the enum at 32 bytes.
#[derive(Debug, Clone)]
pub struct WindowSlots {
    pub n: usize,
    pub f_off: usize,
    pub u_off: usize,
}

/// Statistic computed by a `*_since` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinceOp {
    Sum,
    Min,
    Max,
    /// count_since(cond, reset): steps on which cond held since the reset.
    Count,
    /// steps_since(reset): steps elapsed since the reset (0 on a reset step).
    Steps,
}

impl OptimizedExpressionNode {
    /// Evaluate the expression using direct data cache access.
    ///
    /// Infallible by construction: every fallible condition (unknown function
    /// names, wrong argument counts, unresolved variables) is rejected when the
    /// optimised AST is built, so the hot path is pure arithmetic — no Result
    /// plumbing, no argument buffers, no allocation.
    pub fn evaluate(&self, data_cache: &DataCache) -> f64 {
        match self {
            OptimizedExpressionNode::Constant { value } => *value,

            OptimizedExpressionNode::DataCacheReference { cache_index } => {
                data_cache.get_current_value(*cache_index)
            }

            OptimizedExpressionNode::DataCacheReferenceWithOffset { cache_index, offset, default_value } => {
                data_cache.get_value_with_offset_or_default(*cache_index, *offset, *default_value)
            }

            OptimizedExpressionNode::ConstantReference { cache_index } => {
                data_cache.constants.get_value(*cache_index)
            }
            
            OptimizedExpressionNode::StaticPropertyReference { cache_index } => {
                data_cache.static_properties.get_value(*cache_index)
            }

            OptimizedExpressionNode::BinaryOp { left, op, right } => match op {
                // && and || short-circuit: the right operand is only evaluated
                // when it can affect the outcome. Truthiness (non-zero = true,
                // including NaN) matches the non-short-circuit forms exactly.
                BinaryOperator::And => {
                    if left.evaluate(data_cache) == 0.0 {
                        0.0
                    } else if right.evaluate(data_cache) != 0.0 { 1.0 } else { 0.0 }
                }
                BinaryOperator::Or => {
                    if left.evaluate(data_cache) != 0.0 {
                        1.0
                    } else if right.evaluate(data_cache) != 0.0 { 1.0 } else { 0.0 }
                }
                _ => evaluate_binary_op(*op, left.evaluate(data_cache), right.evaluate(data_cache)),
            },

            OptimizedExpressionNode::UnaryOp { op, operand } => {
                evaluate_unary_op(*op, operand.evaluate(data_cache))
            }

            OptimizedExpressionNode::Func1 { f, arg } => f(arg.evaluate(data_cache)),

            OptimizedExpressionNode::Func2 { f, a, b } => {
                f(a.evaluate(data_cache), b.evaluate(data_cache))
            }

            OptimizedExpressionNode::If { cond, then_branch, else_branch } => {
                if cond.evaluate(data_cache) != 0.0 {
                    then_branch.evaluate(data_cache)
                } else {
                    else_branch.evaluate(data_cache)
                }
            }

            OptimizedExpressionNode::Fold { op, args } => {
                let mut iter = args.iter();
                // Construction guarantees at least one argument.
                let mut acc = iter.next().expect("fold has >= 1 arg").evaluate(data_cache);
                match op {
                    FoldOp::Min => for a in iter { acc = acc.min(a.evaluate(data_cache)); },
                    FoldOp::Max => for a in iter { acc = acc.max(a.evaluate(data_cache)); },
                    FoldOp::Sum | FoldOp::Mean => for a in iter { acc += a.evaluate(data_cache); },
                }
                if matches!(op, FoldOp::Mean) { acc / args.len() as f64 } else { acc }
            }

            OptimizedExpressionNode::SimContext { field } => match field {
                SimField::Year => data_cache.get_timestamp_year() as f64,
                SimField::Month => data_cache.get_timestamp_month() as f64,
                SimField::Day => data_cache.get_timestamp_day() as f64,
                SimField::DayOfYear => data_cache.get_day_of_year() as f64,
                SimField::Step => data_cache.current_step as f64,
                SimField::NewDay => if data_cache.is_new_day() { 1.0 } else { 0.0 },
                SimField::NewMonth => if data_cache.is_new_month() { 1.0 } else { 0.0 },
                SimField::NewYear => if data_cache.is_new_year() { 1.0 } else { 0.0 },
                SimField::DaysInMonth => crate::tid::utils::days_in_month(
                    data_cache.get_timestamp_year() as i64, data_cache.get_timestamp_month()) as f64,
                SimField::DaysInYear =>
                    if crate::tid::utils::is_leap_year(data_cache.get_timestamp_year() as i64) { 366.0 } else { 365.0 },
                SimField::IsLeap =>
                    if crate::tid::utils::is_leap_year(data_cache.get_timestamp_year() as i64) { 1.0 } else { 0.0 },
            },

            OptimizedExpressionNode::CalendarAt { kind, arg } => {
                // Whole-day offset from the current timestamp. Timestamps are
                // offset-encoded u64 seconds (tid::utils::wrap_to_i64), and
                // wrapping_add of a two's-complement delta is exact under
                // that encoding, so negative offsets look back correctly.
                let n = arg.evaluate(data_cache).round() as i64;
                let ts = data_cache.current_timestamp.wrapping_add((n * 86400) as u64);
                let (y, m, _d, _s) = crate::tid::utils::u64_to_year_month_day_and_seconds(ts);
                match kind {
                    CalendarAtKind::Month => m as f64,
                    CalendarAtKind::DaysInMonth => crate::tid::utils::days_in_month(y as i64, m) as f64,
                }
            }

            OptimizedExpressionNode::Local { slot } => data_cache.expr_state.f[*slot],

            // Reading a window statistic never touches the input expression —
            // sampling happened in StatefulNode::advance. Sum/Mean read the running
            // sum; Min/Max read the deque front (NaN when the deque is empty,
            // i.e. every real value in the window was NaN).
            OptimizedExpressionNode::MovingWindow { op, slots } => match op {
                WindowOp::Sum => data_cache.expr_state.f[slots.f_off + slots.n],
                WindowOp::Mean => data_cache.expr_state.f[slots.f_off + slots.n] / slots.n as f64,
                WindowOp::Min | WindowOp::Max => {
                    let head = data_cache.expr_state.u[slots.u_off + slots.n + 1];
                    let len = data_cache.expr_state.u[slots.u_off + slots.n + 2];
                    if len == 0 { f64::NAN } else { data_cache.expr_state.f[slots.f_off + head] }
                }
                WindowOp::SumYears { .. } | WindowOp::SumMonths | WindowOp::SumDays => {
                    let sum_slot = slots.f_off + slots.n;
                    data_cache.expr_state.f[sum_slot]
                }
                WindowOp::MinYears { .. } | WindowOp::MaxYears { .. }
                | WindowOp::MinMonths | WindowOp::MaxMonths
                | WindowOp::MinDays | WindowOp::MaxDays => {
                    // Published by publish_bucket_extreme each step: the
                    // deque front combined with the in-progress bucket.
                    data_cache.expr_state.f[slots.f_off + slots.n + 2]
                }
            },

            OptimizedExpressionNode::StateSlot { f_off } => data_cache.expr_state.f[*f_off],

            OptimizedExpressionNode::Lookup1D { table, arg } => {
                table.lookup(arg.evaluate(data_cache))
            }

            OptimizedExpressionNode::Lookup2D { table, col_key, row_key } => {
                table.lookup(col_key.evaluate(data_cache), row_key.evaluate(data_cache))
            }

            OptimizedExpressionNode::Lookup2DBilinear { table, col_key, row_key } => {
                table.lookup_bilinear_with(|| (col_key.evaluate(data_cache), row_key.evaluate(data_cache)))
            }
        }
    }

    /// Visit every zero-offset DataCache reference in the expression and perform
    /// the checked read, regardless of which branches evaluation would take.
    ///
    /// Called on the first timestep only (see `DynamicInput::get_value`).
    /// Evaluation short-circuits `if`/`&&`/`||`, so an illegal reference — one
    /// whose value is computed later in the timestep — could otherwise hide in
    /// an untaken branch and only fail (or silently misbehave) when data first
    /// selects that branch, possibly years into a run. Walking the whole tree
    /// on step 0 makes the failure deterministic: first step, every run.
    ///
    /// Offset references are skipped: they fall back to their explicit default
    /// when out of range, which is legal by design.
    #[cold]
    #[inline(never)]
    pub fn validate_reads(&self, data_cache: &DataCache) {
        // The checked read panics with the series name if no value exists
        // yet; the value itself is discarded.
        self.for_each_read(&mut |idx| { data_cache.get_current_value(idx); });
    }

    /// Every zero-offset DataCache reference in the subtree, in every branch,
    /// in tree order. Defines what step-0 validation checks.
    pub fn for_each_read(&self, f: &mut impl FnMut(usize)) {
        match self {
            OptimizedExpressionNode::Constant { .. }
            | OptimizedExpressionNode::ConstantReference { .. }
            | OptimizedExpressionNode::StaticPropertyReference { .. }
            | OptimizedExpressionNode::SimContext { .. }
            | OptimizedExpressionNode::Local { .. }
            // Stateful reads have no children; their sampled inputs are
            // validated through the owner's StatefulNode list.
            | OptimizedExpressionNode::MovingWindow { .. }
            | OptimizedExpressionNode::StateSlot { .. }
            | OptimizedExpressionNode::DataCacheReferenceWithOffset { .. } => {}

            OptimizedExpressionNode::DataCacheReference { cache_index } => {
                f(*cache_index);
            }

            OptimizedExpressionNode::BinaryOp { left, right, .. } => {
                left.for_each_read(f);
                right.for_each_read(f);
            }
            OptimizedExpressionNode::UnaryOp { operand, .. } => {
                operand.for_each_read(f);
            }
            OptimizedExpressionNode::Func1 { arg, .. } => arg.for_each_read(f),
            OptimizedExpressionNode::Func2 { a, b, .. } => {
                a.for_each_read(f);
                b.for_each_read(f);
            }
            OptimizedExpressionNode::If { cond, then_branch, else_branch } => {
                cond.for_each_read(f);
                then_branch.for_each_read(f);
                else_branch.for_each_read(f);
            }
            OptimizedExpressionNode::Fold { args, .. } => {
                for arg in args {
                    arg.for_each_read(f);
                }
            }
            OptimizedExpressionNode::Lookup1D { arg, .. } => arg.for_each_read(f),
            OptimizedExpressionNode::Lookup2D { col_key, row_key, .. } => {
                col_key.for_each_read(f);
                row_key.for_each_read(f);
            }
            OptimizedExpressionNode::Lookup2DBilinear { col_key, row_key, .. } => {
                col_key.for_each_read(f);
                row_key.for_each_read(f);
            }
            OptimizedExpressionNode::CalendarAt { arg, .. } => arg.for_each_read(f),
        }
    }

    /// Every `const.*` index the subtree reads, in every branch.
    pub fn for_each_constant_ref(&self, f: &mut impl FnMut(usize)) {
        match self {
            N::ConstantReference { cache_index } => f(*cache_index),
            N::BinaryOp { left, right, .. } => {
                left.for_each_constant_ref(f);
                right.for_each_constant_ref(f);
            }
            N::UnaryOp { operand, .. } => operand.for_each_constant_ref(f),
            N::Func1 { arg, .. } | N::Lookup1D { arg, .. } | N::CalendarAt { arg, .. } =>
                arg.for_each_constant_ref(f),
            N::Func2 { a, b, .. } => {
                a.for_each_constant_ref(f);
                b.for_each_constant_ref(f);
            }
            N::If { cond, then_branch, else_branch } => {
                cond.for_each_constant_ref(f);
                then_branch.for_each_constant_ref(f);
                else_branch.for_each_constant_ref(f);
            }
            N::Fold { args, .. } => args.iter().for_each(|a| a.for_each_constant_ref(f)),
            N::Lookup2D { col_key, row_key, .. } | N::Lookup2DBilinear { col_key, row_key, .. } => {
                col_key.for_each_constant_ref(f);
                row_key.for_each_constant_ref(f);
            }
            N::Constant { .. } | N::StaticPropertyReference { .. } | N::DataCacheReference { .. }
            | N::DataCacheReferenceWithOffset { .. } | N::SimContext { .. } | N::Local { .. }
            | N::MovingWindow { .. } | N::StateSlot { .. } => {}
        }
    }

    /// Transform an ExpressionNode to an OptimizedExpressionNode by resolving variables to indices.
    ///
    /// `locals` maps program-local names (lowercased) to their absolute arena
    /// slots, containing only the locals assigned by statements *above* the
    /// expression being lowered — so a use-before-assign reference simply
    /// isn't in the map and falls through to the bare-name error below.
    /// Plain (non-program) expressions pass an empty map.
    fn from_expression_node(
        node: &ExpressionNode,
        data_variable_map: &HashMap<String, usize>,
        constant_variable_map: &HashMap<String, usize>,
        static_variable_map: &HashMap<String, usize>,
        locals: &HashMap<String, usize>,
        arena: &mut crate::data_management::data_cache::ExprStateArena,
        stateful: &mut Vec<StatefulNode>,
        tables: &TableRegistry
    ) -> Result<Self, String> {
        match node {
            ExpressionNode::Constant { value } => {
                Ok(OptimizedExpressionNode::Constant { value: *value })
            }
            ExpressionNode::Variable { name } => {
                // Convert to lowercase for case-insensitive lookup (maps use lowercase keys)
                let lower_name = name.to_lowercase();

                // Program locals first: bare names, cannot collide with the
                // dotted model namespaces.
                if let Some(&slot) = locals.get(&lower_name) {
                    return Ok(OptimizedExpressionNode::Local { slot });
                }

                // Check for sim.* namespace (no map lookup needed)
                if let Some(field) = parse_sim_field(&lower_name) {
                    return Ok(OptimizedExpressionNode::SimContext { field });
                }

                // Try constant (const.* variables)
                if let Some(&idx) = constant_variable_map.get(&lower_name) {
                    return Ok(OptimizedExpressionNode::ConstantReference { cache_index: idx });
                }

                // Try static properties 
                if let Some(&idx) = static_variable_map.get(&lower_name) {
                    return Ok(OptimizedExpressionNode::StaticPropertyReference { cache_index: idx });
                }

                // Try data cache (data.* and node.* variables)
                if let Some(&idx) = data_variable_map.get(&lower_name) {
                    return Ok(OptimizedExpressionNode::DataCacheReference { cache_index: idx });
                }
                // self.* resolves through `locals` when lowering a [ras.*]
                // action argument; reaching here means we are anywhere else.
                if lower_name.starts_with("self.") {
                    return Err("self.* references are only available inside [ras.*] action arguments, \
                        and must appear directly in the action text (not inside [fn] definitions)".to_string());
                }
                Err(format!("Variable '{}' not found in variable maps", name))
            }
            ExpressionNode::VariableWithOffset { name, offset, default_value } => {
                // Convert to lowercase for case-insensitive lookup
                let lower_name = name.to_lowercase();

                // Constants don't support offset (they don't vary over time)
                if lower_name.starts_with("const.") {
                    return Err(format!("Offset syntax not supported for constants: {}", name));
                }

                // Simulation context variables don't support offset
                if lower_name.starts_with("sim.") {
                    return Err(format!("Offset syntax not supported for simulation context: {}", name));
                }

                // self reads the account's live state — no history to offset into
                if lower_name.starts_with("self.") {
                    return Err(format!("Offset syntax not supported for self references: {}", name));
                }

                // Static properties are the declared value, fixed for the whole
                // run — there is no series behind them to offset into. Checked
                // before the forward-lookup guard below so a static property
                // gets this message whichever direction the offset points.
                if static_variable_map.contains_key(&lower_name) {
                    return Err(format!(
                        "Offset syntax not supported for static properties: {} \
                         (the declared value is fixed for the whole run)", name));
                }

                // Nothing the run computes can be read forward - future values
                // have not been computed. Only an input (data.*) can.
                if is_computed_namespace(&lower_name) && *offset > 0 {
                    return Err(format!("Forward lookup not supported for computed series: {}", name));
                }

                // Data cache variables support offset
                if let Some(&idx) = data_variable_map.get(&lower_name) {
                    if *offset == 0 {
                        // No offset - use the faster variant (default_value is never needed)
                        return Ok(OptimizedExpressionNode::DataCacheReference { cache_index: idx });
                    } else {
                        return Ok(OptimizedExpressionNode::DataCacheReferenceWithOffset {
                            cache_index: idx,
                            offset: *offset,
                            default_value: *default_value
                        });
                    }
                }
                Err(format!("Variable '{}' not found in variable maps", name))
            }
            ExpressionNode::BinaryOp { left, op, right } => {
                let left_opt  = Self::from_expression_node(left,  data_variable_map, constant_variable_map, static_variable_map, locals, arena, stateful, tables)?;
                let right_opt = Self::from_expression_node(right, data_variable_map, constant_variable_map, static_variable_map, locals, arena, stateful, tables)?;

                Ok(OptimizedExpressionNode::BinaryOp {
                    left: Box::new(left_opt),
                    op: *op,
                    right: Box::new(right_opt),
                })
            }
            ExpressionNode::UnaryOp { op, operand } => {
                let operand_opt = Self::from_expression_node(operand, data_variable_map, constant_variable_map, static_variable_map, locals, arena, stateful, tables)?;

                Ok(OptimizedExpressionNode::UnaryOp {
                    op: *op,
                    operand: Box::new(operand_opt),
                })
            }
            ExpressionNode::FunctionCall { func, args } => {
                let args_opt: Result<Vec<_>, String> = args
                    .iter()
                    .map(|arg| Self::from_expression_node(arg, data_variable_map, constant_variable_map, static_variable_map, locals, arena, stateful, tables))
                    .collect();

                lower_function_call(func, args_opt?, arena, stateful, tables)
            }
        }
    }
}

/// Advance side of one stateful call (moving_*, *_since, latch). It holds
/// the sampled input expressions and the arena state they feed. Lowering
/// collects these into a flat list per owner (a StatefulFunction, or one
/// program statement) while the tree keeps only the read node
/// (`MovingWindow` / `StateSlot`), so the once-per-step advance visits
/// stateful calls only, never the stateless tree around them.
///
/// Invariants of each list, both fixed at lowering:
/// - **Post-order.** A call's arguments are lowered before the call itself
///   is pushed, so for moving_sum(moving_mean(x, 5, 0), 10, 0) the inner
///   window advances first and the outer then samples the advanced value.
/// - **Unconditional.** Every call is pushed, including those in `if`
///   branches and short-circuit operands, so state never depends on which
///   branches past evaluations took (structured_expressions_design.md §5).
#[derive(Debug, Clone)]
pub enum StatefulNode {
    Window {
        op: WindowOp,
        slots: WindowSlots,
        arg: OptimizedExpressionNode,
    },
    /// Event-windowed statistic since a reset condition last fired:
    /// sum/min/max/count/steps_since. State is a single f64 accumulator.
    /// The reset comes before the accumulation. When the reset condition is
    /// truthy at step t, the accumulator clears first and step t's
    /// contribution is then included (design §6). Run start is an implicit
    /// reset, encoded in the init template (sum/count 0, steps -1, min/max
    /// NaN). NaN-suppressing min/max bootstrap to the first value.
    Since {
        op: SinceOp,
        f_off: usize,
        /// Tracked quantity; None for steps_since (the step counter itself).
        arg: Option<OptimizedExpressionNode>,
        reset: OptimizedExpressionNode,
    },
    /// Sample-and-hold. Samples `arg` on every step `condition` is truthy
    /// and holds it otherwise. State is a single f64, which holds the
    /// caller's `init` constant until the condition first fires. The run
    /// start is deliberately NOT an implicit sample (contrast `*_since`,
    /// design §6). The pre-first-fire value is the modeller's to state, as a
    /// moving window's element default is (design §6.5).
    Latch {
        f_off: usize,
        arg: OptimizedExpressionNode,
        condition: OptimizedExpressionNode,
    },
}

impl StatefulNode {
    /// The tree node that reads this call's current value.
    fn read_node(&self) -> OptimizedExpressionNode {
        match self {
            StatefulNode::Window { op, slots, .. } => OptimizedExpressionNode::MovingWindow {
                op: *op,
                slots: Box::new(slots.clone()),
            },
            StatefulNode::Since { f_off, .. } | StatefulNode::Latch { f_off, .. } => {
                OptimizedExpressionNode::StateSlot { f_off: *f_off }
            }
        }
    }

    /// Advance this call's state by one step, sampling its inputs. Called
    /// exactly once per timestep per owning input (guarded by the owner), in
    /// list order. Never recurses. Any stateful call nested in the inputs is
    /// its own, earlier list entry and has already advanced.
    pub fn advance(&self, data_cache: &mut DataCache) {
        match self {
            StatefulNode::Window { op, slots, arg } => {
                let x = arg.evaluate(data_cache);
                match op {
                    // Fixed window family
                    WindowOp::Sum | WindowOp::Mean => {
                        advance_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                    }
                    WindowOp::Min => advance_deque(data_cache, slots.n, slots.f_off, slots.u_off, x, true),
                    WindowOp::Max => advance_deque(data_cache, slots.n, slots.f_off, slots.u_off, x, false),
                    // Window in whole water years
                    // Precondition: wy_month in [1, 12] integral - enforce at parse time
                    // (see `lower_stateful_call()`) instead of on hot path
                    WindowOp::SumYears { wy_month } => {
                        // New water year when new month and month equals wy_month
                        if data_cache.is_new_month() && data_cache.get_timestamp_month() == *wy_month {
                            advance_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        } else {
                            accumulate_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        }
                    }
                    WindowOp::MinYears { wy_month } => {
                        if data_cache.is_new_month() && data_cache.get_timestamp_month() == *wy_month {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        }
                    }
                    WindowOp::MaxYears { wy_month } => {
                        if data_cache.is_new_month() && data_cache.get_timestamp_month() == *wy_month {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        }
                    }
                    // Window in whole calendar months
                    WindowOp::SumMonths => {
                        if data_cache.is_new_month() {
                            advance_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        } else {
                            accumulate_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        }
                    }
                    WindowOp::MinMonths => {
                        if data_cache.is_new_month() {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        }
                    }
                    WindowOp::MaxMonths => {
                        if data_cache.is_new_month() {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        }
                    }
                    // Window in whole calendar days
                    WindowOp::SumDays => {
                        if data_cache.is_new_day() {
                            advance_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        } else {
                            accumulate_ring(data_cache, slots.n, slots.f_off, slots.u_off, x);
                        }
                    }
                    WindowOp::MinDays => {
                        if data_cache.is_new_day() {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, true);
                        }
                    }
                    WindowOp::MaxDays => {
                        if data_cache.is_new_day() {
                            advance_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        } else {
                            accumulate_bucket_extreme(data_cache, slots.n, slots.f_off, slots.u_off, x, false);
                        }
                    }
                }
            }

            StatefulNode::Since { op, f_off, arg, reset } => {
                // Truthiness matches the language everywhere: non-zero is
                // true, including NaN (NaN != 0.0), same as if()/&&/||.
                let reset_fired = reset.evaluate(data_cache) != 0.0;
                let x = arg.as_ref().map(|a| a.evaluate(data_cache));
                let acc_slot = *f_off;
                let acc = data_cache.expr_state.f[acc_slot];
                // Reset-then-accumulate: the reset step's own contribution is
                // included (design §6 — 1 July's usage counts toward the new
                // water year). Run start is handled by the init template:
                // sum/count start at 0, steps at -1, min/max at NaN (which
                // f64::min/max suppress, bootstrapping to the first value).
                data_cache.expr_state.f[acc_slot] = match op {
                    SinceOp::Sum => {
                        let x = x.unwrap();
                        if reset_fired { x } else { acc + x }
                    }
                    SinceOp::Min => {
                        let x = x.unwrap();
                        if reset_fired { x } else { acc.min(x) }
                    }
                    SinceOp::Max => {
                        let x = x.unwrap();
                        if reset_fired { x } else { acc.max(x) }
                    }
                    SinceOp::Count => {
                        let hit = if x.unwrap() != 0.0 { 1.0 } else { 0.0 };
                        if reset_fired { hit } else { acc + hit }
                    }
                    SinceOp::Steps => {
                        if reset_fired { 0.0 } else { acc + 1.0 }
                    }
                };
            }

            StatefulNode::Latch { f_off, arg, condition } => {
                // Unlike the Since arm above, `arg` is EVALUATED only on
                // sampling steps. Deliberate and load-bearing: a held latch
                // skips its whole lowered value subtree, which is the point of
                // latch(<expensive>, is_startwy, ...) — one evaluation a year
                // instead of 365. (Statements the [fn] inliner hoisted out of
                // `arg` are not in that subtree and run every step.) Sound
                // because evaluate() is pure and every
                // stateful call nested in `arg` is an earlier list entry that
                // advances whether or not this latch samples. Do not hoist
                // this evaluate out of the branch to match Since's shape.
                if condition.evaluate(data_cache) != 0.0 {
                    data_cache.expr_state.f[*f_off] = arg.evaluate(data_cache);
                }
            }
        }
    }

    /// Step-0 read validation of the sampled inputs. They are read every
    /// step by `advance` (a latch's value on sampling steps), so they are
    /// validated like any other read.
    #[cold]
    #[inline(never)]
    pub fn validate_reads(&self, data_cache: &DataCache) {
        match self {
            StatefulNode::Window { arg, .. } => arg.validate_reads(data_cache),
            StatefulNode::Since { arg, reset, .. } => {
                if let Some(a) = arg {
                    a.validate_reads(data_cache);
                }
                reset.validate_reads(data_cache);
            }
            StatefulNode::Latch { arg, condition, .. } => {
                arg.validate_reads(data_cache);
                condition.validate_reads(data_cache);
            }
        }
    }

    /// Does this call need the calendar flags? See [`uses_calendar_flags`].
    fn uses_calendar_flags(&self) -> bool {
        match self {
            // Annual/monthly/daily-window ops read is_new_month()/is_new_day()/
            // get_timestamp_month() directly in advance (not through a
            // SimContext node in `arg`), so they need the calendar flags live
            // even when the sampled argument doesn't reference sim.* itself.
            StatefulNode::Window { op, arg, .. } => {
                matches!(op,
                    WindowOp::SumYears { .. }
                    | WindowOp::MinYears { .. } | WindowOp::MaxYears { .. }
                    | WindowOp::SumMonths | WindowOp::MinMonths | WindowOp::MaxMonths
                    | WindowOp::SumDays | WindowOp::MinDays | WindowOp::MaxDays)
                    || uses_calendar_flags(arg)
            }
            StatefulNode::Since { arg, reset, .. } => {
                arg.as_ref().map(uses_calendar_flags).unwrap_or(false) || uses_calendar_flags(reset)
            }
            StatefulNode::Latch { arg, condition, .. } => {
                uses_calendar_flags(arg) || uses_calendar_flags(condition)
            }
        }
    }
}

/// Advance every call in an owner's list, in order (see [`StatefulNode`]).
#[inline]
fn advance_all(stateful: &[StatefulNode], data_cache: &mut DataCache) {
    for s in stateful {
        s.advance(data_cache);
    }
}

/// Step-0 validation of every call in an owner's list.
fn validate_all(stateful: &[StatefulNode], data_cache: &DataCache) {
    for s in stateful {
        s.validate_reads(data_cache);
    }
}

/// Accumulate into a ring buffer without advancing. Maintain the running sum incrementally.
fn accumulate_ring(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, x: f64) {
    let arena = &mut data_cache.expr_state;
    let head = arena.u[u_off];
    let total_slot = f_off + n;
    // Add to this year and the total of all tracked years
    // TODO: float drift?
    arena.f[f_off + head] += x;
    arena.f[total_slot]   += x;
}

/// Arena layout for a calendar-window min/max, which keeps a monotonic deque
/// over *closed* buckets plus the running extremum of the bucket in progress:
///
/// - `f[f_off .. f_off+n+1]` deque values (capacity `n + 1`)
/// - `f[f_off+n+1]`          extremum of the bucket currently accumulating
/// - `f[f_off+n+2]`          published result, what `evaluate` reads
/// - `u[u_off .. u_off+n+1]` deque expiries, in *bucket* indices
/// - `u[u_off+n+1]`          deque head, `u[u_off+n+2]` deque length
/// - `u[u_off+n+3]`          index of the bucket currently accumulating
///
/// The deque is the same structure `moving_min`/`moving_max` use, with bucket
/// index in place of step index — so eviction costs amortised O(1) instead of
/// the O(n) ring rescan this replaced. That mattered because a boundary is
/// not always rare: at a daily timestep every step is a boundary for
/// `moving_min_days`, so the rescan ran per step, not per period.
fn publish_bucket_extreme(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, is_min: bool) {
    let cap = n + 1;
    let arena = &mut data_cache.expr_state;
    let len = arena.u[u_off + cap + 1];
    // Closed buckets still in the window are summarised by the deque front;
    // NaN when there are none, which f64::min/max then suppress.
    let front = if len > 0 { arena.f[f_off + arena.u[u_off + cap]] } else { f64::NAN };
    let current = arena.f[f_off + cap];
    arena.f[f_off + cap + 1] = if is_min { front.min(current) } else { front.max(current) };
}

/// Fold `x` into the bucket currently accumulating. O(1), and NaN-suppressing
/// because f64::min/max return the non-NaN operand — matching how
/// moving_min/moving_max treat NaN.
fn accumulate_bucket_extreme(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, x: f64, is_min: bool) {
    let cur_slot = f_off + n + 1;
    let current = data_cache.expr_state.f[cur_slot];
    data_cache.expr_state.f[cur_slot] = if is_min { current.min(x) } else { current.max(x) };
    publish_bucket_extreme(data_cache, n, f_off, u_off, is_min);
}

/// Close the bucket in progress at a period boundary and open a new one at
/// `x`. The closed bucket's extremum enters the deque keyed on its own index,
/// so it leaves the window exactly `n` buckets later.
fn advance_bucket_extreme(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, x: f64, is_min: bool) {
    let cap = n + 1;
    let cur_slot = f_off + cap;
    let bucket_slot = u_off + cap + 2;

    let closed = data_cache.expr_state.f[cur_slot];
    let bucket = data_cache.expr_state.u[bucket_slot] + 1;
    data_cache.expr_state.u[bucket_slot] = bucket;

    // n == 1 means the window is the current bucket alone, so no closed
    // bucket is ever in range and the deque stays empty.
    if n >= 2 {
        // The value belongs to bucket `bucket - 1`, which stays in the window
        // while the current bucket index is <= (bucket - 1) + n - 1.
        advance_deque_at(data_cache, n, f_off, u_off, closed, is_min, bucket, bucket + n - 2);
    }
    data_cache.expr_state.f[cur_slot] = x;
    publish_bucket_extreme(data_cache, n, f_off, u_off, is_min);
}

/// Advance a moving_sum/mean ring buffer by one step: evict the oldest value,
/// store the incoming one, and maintain the running sum incrementally (one
/// subtract + one add). The sum is recomputed from the ring in two cold
/// cases, both O(n) but amortised away:
/// - on every head wrap (once per n steps), bounding float drift so a long
///   run cannot accumulate error against the true window sum;
/// - on evicting a NaN or an infinity, so one such value is in the sum for
///   exactly n steps and then leaves. Neither can be subtracted back out:
///   `sum += x - NaN` stays NaN, and `inf - inf` is NaN.
fn advance_ring(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, x: f64) {
    let arena = &mut data_cache.expr_state;
    let head = arena.u[u_off];
    let new_head = if head + 1 == n { 0 } else { head + 1 };
    let evicted = arena.f[f_off + new_head];
    arena.f[f_off + new_head] = x;
    arena.u[u_off] = new_head;

    let sum_slot = f_off + n;
    if !evicted.is_finite() || new_head == 0 {
        let mut s = 0.0;
        for i in 0..n {
            s += arena.f[f_off + i];
        }
        arena.f[sum_slot] = s;
    } else {
        arena.f[sum_slot] += x - evicted;
    }
}

/// Advance a moving_min/max monotonic deque by one step. Amortised O(1):
/// every element is pushed and popped at most once.
///
/// Layout:
/// - values in f[f_off..f_off+n+1];
/// - expiry steps in u[u_off..u_off+n+1];
/// - head index at u[u_off+n+1];
/// - length at u[u_off+n+2].
///
/// Entries are stored circularly; an element sampled at step s expires after step s + n - 1. NaN
/// inputs are skipped entirely: the window min/max suppress NaN exactly as the min/max builtins do,
/// and an empty deque (all real values NaN) reads as NaN at evaluation.
fn advance_deque(data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize, x: f64, is_min: bool) {
    let step = data_cache.current_step;
    advance_deque_at(data_cache, n, f_off, u_off, x, is_min, step, step + n - 1);
}

/// The deque body, with its clock supplied rather than read from the step
/// counter. `now` is the tick used to expire the front; `expiry` is the last
/// tick at which the pushed value is still inside the window. They differ by
/// more than `n - 1` only for the calendar families, whose pushed value
/// belongs to the bucket that just *closed*, not to the tick being processed.
// 8 args by design: the split clock (now/expiry) is this variant's whole
// reason to exist, and both call sites pass plain locals — a params struct
// would only re-bundle what they immediately unbundle.
#[allow(clippy::too_many_arguments)]
fn advance_deque_at(
    data_cache: &mut DataCache, n: usize, f_off: usize, u_off: usize,
    x: f64, is_min: bool, now: usize, expiry: usize,
) {
    let arena = &mut data_cache.expr_state;
    let cap = n + 1;
    let head_slot = u_off + cap;
    let len_slot = head_slot + 1;

    let mut head = arena.u[head_slot];
    let mut len = arena.u[len_slot];

    // 1) Expire the front while it has fallen out of the window.
    while len > 0 && arena.u[u_off + head] < now {
        head = if head + 1 == cap { 0 } else { head + 1 };
        len -= 1;
    }

    // 2) Push x, discarding dominated entries from the back. A dominated
    //    entry can never be the window statistic again: it is both older and
    //    no better than x.
    if !x.is_nan() {
        while len > 0 {
            let mut back = head + len - 1;
            if back >= cap {
                back -= cap;
            }
            let bv = arena.f[f_off + back];
            let dominated = if is_min { bv >= x } else { bv <= x };
            if dominated {
                len -= 1;
            } else {
                break;
            }
        }
        let mut tail = head + len;
        if tail >= cap {
            tail -= cap;
        }
        arena.f[f_off + tail] = x;
        arena.u[u_off + tail] = expiry;
        len += 1;
    }

    arena.u[head_slot] = head;
    arena.u[len_slot] = len;
}

/// A lowered program statement. Few by design: assignments and asserts only
/// (see FunctionParser::parse_program for why bare expression statements are
/// rejected at parse).
#[derive(Debug, Clone)]
pub enum OptStmt {
    /// Write the expression's value into an arena slot (a program local).
    Assign {
        slot: usize,
        expr: OptimizedExpressionNode,
        /// Stateful calls in `expr`, advanced just before it evaluates.
        stateful: Box<[StatefulNode]>,
    },
    /// Fail the run when the expression is 0 or NaN. `meta` indexes the
    /// owning program's assert_meta table (cold data, only touched on failure).
    Assert {
        expr: OptimizedExpressionNode,
        meta: u32,
        /// Stateful calls in `expr`, advanced just before it evaluates.
        stateful: Box<[StatefulNode]>,
    },
    /// Conditional statement group (produced only by the fn inliner, for
    /// calls inside `if` branches and short-circuit operands).
    ///
    /// Execution rules, per side:
    /// - Taken side: executes normally (asserts fire).
    /// - Untaken side, stateless (`*_has_state == false`): skipped entirely —
    ///   an untaken heavy pure body costs nothing.
    /// - Untaken side containing stateful nodes: executes SILENTLY on the
    ///   once-per-step advance pass — assignments run so window/*_since
    ///   inputs (including hidden argument bindings) stay live, keeping
    ///   state path-independent (design §5), but asserts are suppressed.
    ///
    /// Either way a function-body assert is a precondition: it fires only
    /// when its call's branch is taken.
    Cond {
        cond: OptimizedExpressionNode,
        /// Stateful calls in `cond`, advanced just before it evaluates.
        cond_stateful: Box<[StatefulNode]>,
        then_stmts: Box<[OptStmt]>,
        else_stmts: Box<[OptStmt]>,
        /// Does each side's lowered tree contain stateful nodes? Computed at
        /// lowering; decides whether the untaken side runs silently or is
        /// skipped.
        then_has_state: bool,
        else_has_state: bool,
    },
}

/// A lowered `{ ... }` program: statements executed in order, then the result
/// expression. Locals were resolved to absolute arena slots at lowering, so
/// evaluation is exactly as infallible and allocation-free as a plain
/// expression — the only difference is the statement loop and slot writes.
#[derive(Debug, Clone)]
pub struct OptimizedProgram {
    /// A boxed slice rather than a Vec, as are the other lists here, keeps
    /// DynamicInput at its pinned size.
    stmts: Box<[OptStmt]>,
    result: OptimizedExpressionNode,
    /// Stateful calls in `result`, advanced just before it evaluates.
    result_stateful: Box<[StatefulNode]>,
    /// Source text for each assert, indexed by OptStmt::Assert.meta.
    /// Cold: read only when composing a failure message.
    assert_meta: Box<[String]>,
    /// Arena u-slot guarding once-per-step state advance, present only when
    /// the program contains stateful calls (moving_*/*_since/latch). Stores
    /// last-advanced step + 1, so the init value 0 means "never" and the
    /// run-start arena reset re-arms it. Stateless programs pay one
    /// predictable None check.
    advance_guard: Option<usize>,
}

impl OptimizedProgram {
    /// Execute the statements in order, then evaluate and return the result.
    ///
    /// On the first evaluation of each step (guarded), stateful nodes advance
    /// *interleaved* with statement execution: each statement's stateful
    /// calls advance immediately before that statement evaluates, so a stateful
    /// call sampling a program local sees the local as of its own statement's
    /// position — with every earlier assignment applied, exactly as the
    /// program reads.
    pub fn evaluate(&self, data_cache: &mut DataCache) -> f64 {
        let advance = match self.advance_guard {
            Some(g) => {
                let tag = data_cache.current_step + 1;
                if data_cache.expr_state.u[g] != tag {
                    data_cache.expr_state.u[g] = tag;
                    true
                } else {
                    false
                }
            }
            None => false,
        };

        self.run_stmts(&self.stmts, data_cache, advance, true);
        if advance {
            advance_all(&self.result_stateful, data_cache);
        }
        self.result.evaluate(data_cache)
    }

    /// Execute a statement list. `advance` interleaves the once-per-step
    /// state advance immediately before each statement evaluates (so
    /// stateful calls sample locals at their own statement's position).
    /// `fire_asserts` is false when running an untaken Cond side silently:
    /// assignments execute (keeping stateful inputs live), asserts are
    /// neither checked nor evaluated.
    fn run_stmts(&self, stmts: &[OptStmt], data_cache: &mut DataCache, advance: bool, fire_asserts: bool) {
        for stmt in stmts {
            match stmt {
                OptStmt::Assign { slot, expr, stateful } => {
                    if advance {
                        advance_all(stateful, data_cache);
                    }
                    let v = expr.evaluate(data_cache);
                    data_cache.expr_state.f[*slot] = v;
                }
                OptStmt::Assert { expr, meta, stateful } => {
                    if advance {
                        advance_all(stateful, data_cache);
                    }
                    if fire_asserts {
                        let v = expr.evaluate(data_cache);
                        // Fails on 0 AND on NaN. Written as two explicit
                        // conditions: `!(v != 0.0)` would pass NaN through,
                        // which is exactly the case the modeller most needs
                        // caught.
                        if v == 0.0 || v.is_nan() {
                            self.assert_failed(*meta, v, data_cache);
                        }
                    }
                }
                OptStmt::Cond { cond, cond_stateful, then_stmts, else_stmts, then_has_state, else_has_state } => {
                    if advance {
                        advance_all(cond_stateful, data_cache);
                    }
                    let taken_then = cond.evaluate(data_cache) != 0.0;
                    let (taken, untaken, untaken_has_state) = if taken_then {
                        (then_stmts, else_stmts, *else_has_state)
                    } else {
                        (else_stmts, then_stmts, *then_has_state)
                    };
                    // A stateful untaken side runs silently on the advance
                    // pass: its assignments keep window/*_since inputs live
                    // (path-independent state, design §5) but its asserts
                    // stay quiet. A pure untaken side is skipped outright.
                    // Ordering: untaken first, so the taken side's writes —
                    // including the shared result local — land last.
                    if advance && untaken_has_state {
                        self.run_stmts(untaken, data_cache, true, false);
                    }
                    self.run_stmts(taken, data_cache, advance, fire_asserts);
                }
            }
        }
    }

    /// Step-0 read validation: walk every statement and the result, exactly
    /// as OptimizedExpressionNode::validate_reads does for plain expressions.
    #[cold]
    #[inline(never)]
    pub fn validate_reads(&self, data_cache: &DataCache) {
        fn walk(stmts: &[OptStmt], data_cache: &DataCache) {
            for stmt in stmts {
                match stmt {
                    OptStmt::Assign { expr, stateful, .. } | OptStmt::Assert { expr, stateful, .. } => {
                        expr.validate_reads(data_cache);
                        validate_all(stateful, data_cache);
                    }
                    OptStmt::Cond { cond, cond_stateful, then_stmts, else_stmts, .. } => {
                        cond.validate_reads(data_cache);
                        validate_all(cond_stateful, data_cache);
                        walk(then_stmts, data_cache);
                        walk(else_stmts, data_cache);
                    }
                }
            }
        }
        walk(&self.stmts, data_cache);
        self.result.validate_reads(data_cache);
        validate_all(&self.result_stateful, data_cache);
    }

    /// Cold assert-failure path: only reached on a run that is already dead,
    /// so the message can afford to be helpful (statement as written, the
    /// offending value, and the timestep).
    #[cold]
    #[inline(never)]
    fn assert_failed(&self, meta: u32, value: f64, data_cache: &DataCache) -> ! {
        panic!(
            "Assertion failed at {}: {} (condition evaluated to {})",
            crate::tid::utils::u64_to_iso_datetime_string(data_cache.current_timestamp),
            self.assert_meta[meta as usize],
            value
        )
    }
}

/// DynamicInput supports constants, data references, and function expressions
///
/// This enum is optimised for performance with seven variants:
/// - `None`: No input (returns 0.0)
/// - `DirectReference`: Pure data reference (zero overhead)
/// - `DirectReferenceWithOffset`: Data reference with temporal offset (minimal overhead)
/// - `DirectConstantReference`: Pure constant reference (zero overhead)
/// - `Constant`: Constant value (zero overhead)
/// - `LinearCombination`: Linear combination of data references with optimizable weights
/// - `Function`: Complex expression (minimal overhead)
///
/// The closed set of per-target fields a `[ras.*]` action argument may read,
/// in arena-slot order (slot = base + position here). `self.pair.*` reads
/// the target's paired account (the `pair` column, readable from either end
/// of the pairing) and requires every target to be paired (checked at load).
/// This is the whole self surface: `self` is a context, not a namespace that
/// grows by accident.
pub const RAS_SELF_FIELDS: [&str; 6] = [
    "self.balance", "self.size", "self.allocation",
    "self.pair.balance", "self.pair.size", "self.pair.allocation",
];

/// A parsed `[ras.*]` action argument: the value expression plus the self
/// plumbing the RAS needs at run time (see `from_string_ras_action`).
pub struct RasActionArg {
    pub input: DynamicInput,
    /// Arena base of the six self slots — Some iff the argument references
    /// `self.*`, which is also the signal for per-target evaluation.
    pub self_slots: Option<usize>,
    /// Whether any `self.pair.*` field is read (drives the load-time
    /// every-target-must-be-paired check).
    pub uses_pair: bool,
}

/// All variants store the original expression string for round-trip serialization
#[derive(Clone, Debug)]
pub enum DynamicInput {
    /// No input specified
    None {
        original: String
    },

    /// Direct reference to a data cache series (current timestep)
    DirectReference {
        idx: usize,
        original: String
    },

    /// Direct reference to a data cache series with temporal offset
    /// Offset convention: -ve = past, 0 = current, +ve = future
    /// default_value is used when offset goes outside available data range
    DirectReferenceWithOffset {
        idx: usize,
        offset: isize,
        default_value: f64,
        original: String
    },

    /// Direct reference to a constant cache value
    DirectConstantReference {
        idx: usize,
        original: String
    },

    /// Direct reference to a static property cache value 
    /// 
    /// At the moment, this holds only fields from acc.*, node.* namespaces as
    /// determined in the io reader by the data_cache's static_property cache -
    /// if this changes in future, this will need to be addressed in
    /// `from_string_impl` and `lower_program`.
    DirectStaticPropertyReference {
        idx: usize,
        original: String
    },

    /// Constant value (evaluated once at initialization)
    Constant {
        value: f64,
        original: String
    },

    /// Linear combination of data references with optimizable weights
    /// Form: a1 * data1 + a2 * data2 + ... where the ai come from the
    /// Beta-corrected stick-breaking map over (bias, u_params) — see
    /// `linear_combination::compute_stick_breaking_weights`. A uniform search
    /// of the u-box is a uniform, exchangeable search of the weight simplex.
    LinearCombination {
        /// Indices into data cache for each data source
        data_indices: Vec<usize>,
        /// Variable names for each data source (preserved for serialization)
        variable_names: Vec<String>,
        /// Current weights (updated when optimization parameters change)
        coefficients: Vec<f64>,
        /// Distribution parameters u_i in [0,1] (optimizable), length n-1 for
        /// n stations. Initialised at load by inverting the parsed
        /// coefficients, so (bias, u_params) and `coefficients` always agree.
        u_params: Vec<f64>,
        /// Bias parameter - sum of all weights (optimizable)
        bias: f64,
        /// Original expression for serialization
        original: String,
    },

    /// Function expression (optimised for performance)
    Function {
        expression: String,  // Original expression for error messages and serialization
        optimised_ast: OptimizedExpressionNode,
        /// Zero-offset reads of the expression as written, checked on step 0.
        /// Taken before load-time rewrites, so a reference in a branch they
        /// remove is still validated.
        reads: Box<[usize]>,
    },

    /// `{ ... }` program block: statements (local assignments, asserts) and a
    /// result expression. Locals live in the DataCache expression-state arena,
    /// resolved to absolute slots at lowering.
    Program {
        expression: String,  // Original text including braces, for serialization
        program: OptimizedProgram
    },

    /// Function expression containing stateful calls (moving_*/*_since/latch).
    /// A separate variant so the plain Function hot path pays nothing for
    /// the feature: only trees that actually carry state check the guard.
    /// `guard` is an arena u-slot holding last-advanced step + 1 (0 = never;
    /// re-armed by the run-start arena reset).
    StatefulFunction {
        expression: String,
        optimised_ast: OptimizedExpressionNode,
        /// The tree's stateful calls in advance order (see StatefulNode).
        stateful: Box<[StatefulNode]>,
        guard: usize,
    },
}

impl Default for DynamicInput {
    fn default() -> Self {
        DynamicInput::None {
            original: String::new()
        }
    }
}

/// Whether a lowercased reference names a series computed during the run
/// (`node.*`, `var.*`, `acc.*`, `ras.*`) rather than loaded or constant.
fn is_computed_namespace(lower_name: &str) -> bool {
    ["node.", "var.", "acc.", "ras."].iter().any(|p| lower_name.starts_with(p))
}

impl DynamicInput {
    /// Create a DynamicInput from a string expression
    ///
    /// This method parses the expression but does NOT resolve variables.
    /// You must call `initialize()` afterwards to resolve data cache references.
    ///
    /// # Arguments
    ///
    /// * `expression` - The expression string (e.g., "data.evap", "1.2 * data.evap", "100.0")
    ///
    /// # Returns
    ///
    /// A DynamicInput that needs initialization, or an error if parsing fails
    pub fn from_string(expression: &str, data_cache: &mut DataCache, flag_as_critical: bool, self_context: Option<&str>) -> Result<Self, String> {
        Self::from_string_impl(expression, data_cache, flag_as_critical, self_context, None)
    }

    /// Parse a `[ras.*]` action argument. Exactly `from_string`, plus the one
    /// context nowhere else has: `self.*` fields (RAS_SELF_FIELDS), read
    /// per target account at each firing. When the argument references self,
    /// six arena slots are allocated and every `self.<field>` lowers to a
    /// Local read of its slot; the RAS writes the slots for each target
    /// before evaluating. Arguments without self keep the evaluate-once
    /// semantics (and cost) they have today.
    pub fn from_string_ras_action(expression: &str, data_cache: &mut DataCache) -> Result<RasActionArg, String> {
        let trimmed = expression.trim();

        // Peek at the argument's own variables to decide whether to allocate
        // the self frame. [fn] bodies cannot contribute self references —
        // they are rejected at lowering — so this pre-inline scan is
        // complete. A parse error here is ignored: the main path below
        // reports it with its usual context.
        let vars: Vec<String> = if trimmed.starts_with('{') {
            crate::functions::parse_program(trimmed)
                .map(|p| p.program().get_external_variables().iter().cloned().collect())
                .unwrap_or_default()
        } else {
            parse_function(trimmed)
                .map(|p| p.get_variables().iter().cloned().collect())
                .unwrap_or_default()
        };
        let self_vars: Vec<String> = vars.iter()
            .map(|v| v.to_lowercase())
            .filter(|v| v.starts_with("self."))
            .collect();

        if self_vars.is_empty() {
            let input = Self::from_string(trimmed, data_cache, true, None)?;
            return Ok(RasActionArg { input, self_slots: None, uses_pair: false });
        }

        for v in &self_vars {
            if !RAS_SELF_FIELDS.contains(&v.as_str()) {
                return Err(format!("Unknown self field '{}'. Available: {}", v, RAS_SELF_FIELDS.join(", ")));
            }
        }

        // NaN-initialised so an unwritten slot poisons visibly rather than
        // reading as a plausible zero. The RAS overwrites all six before
        // every per-target evaluation.
        let base = data_cache.expr_state.alloc_f(&[f64::NAN; 6]);
        let self_map: HashMap<String, usize> = RAS_SELF_FIELDS.iter().enumerate()
            .map(|(i, name)| (name.to_string(), base + i))
            .collect();
        let input = Self::from_string_impl(trimmed, data_cache, true, None, Some(&self_map))?;
        let uses_pair = self_vars.iter().any(|v| v.starts_with("self.pair."));
        Ok(RasActionArg { input, self_slots: Some(base), uses_pair })
    }

    fn from_string_impl(
        expression: &str,
        data_cache: &mut DataCache,
        flag_as_critical: bool,
        self_context: Option<&str>,
        self_map: Option<&HashMap<String, usize>>,
    ) -> Result<Self, String> {
        let trimmed = expression.trim();

        if trimmed.is_empty() {
            return Ok(DynamicInput::None {
                original: String::new()
            });
        }

        // Expand "this." references if a self_context is provided
        let working_copy = match self_context {
            Some(ctx) => expand_this(trimmed, ctx),
            None => trimmed.to_string(),
        };

        // A leading '{' means a program block — the block form of a value
        // (structured_expressions_design.md §3.2). Blocks are only legal as
        // the entire value, so this one character decides the parse.
        if working_copy.trim_start().starts_with('{') {
            return Self::program_from_string(trimmed, &working_copy, data_cache, flag_as_critical, self_context, self_map);
        }

        // Parse the expression (using the expanded form)
        let parsed = parse_function(&working_copy)
            .map_err(|e| format!("Failed to parse expression '{}': {}", trimmed, e))?;

        // The cache keeps as many past steps as the furthest lookback needs.
        data_cache.note_offset_reach(parsed.get_ast().offset_reach());

        // A bare `table.foo` or `fn.foo` (no call parentheses) parses as a
        // variable, and would otherwise silently register a phantom data
        // series. Reject here, before linear-combination detection can
        // capture it.
        for var_name in parsed.get_variables() {
            let lower_name = var_name.to_lowercase();
            if lower_name.starts_with("table.") {
                return Err(format!(
                    "'{}' is a lookup table reference and must be called with arguments, e.g. {}(x)",
                    var_name, lower_name
                ));
            }
            if lower_name.starts_with("fn.") {
                return Err(format!(
                    "'{}' is a function reference and must be called with parentheses, e.g. {}(...)",
                    var_name, lower_name
                ));
            }
        }

        // fn.* calls: inline before anything else inspects the tree, then
        // lower the result as a (possibly statement-free) program. Values
        // that call no functions skip this entirely and take their existing
        // paths untouched.
        if crate::functions::inline::expr_references_fns(parsed.get_ast()) {
            let program = Program {
                stmts: vec![],
                result: parsed.get_ast().clone(),
            };
            let inlined = crate::functions::inline::inline_fn_calls(program, &data_cache.fns, self_context)
                .map_err(|e| format!("in '{}': {}", trimmed, e))?;
            return Self::lower_program(trimmed, &inlined, data_cache, flag_as_critical, true, self_map);
        }

        // self.* references resolve through self_map (RAS action arguments
        // only) and are validated before anything else can misread them: the
        // linear-combination detector and the series-registration loop below
        // would otherwise capture 'self.balance' as a phantom data series.
        let has_self_vars = parsed.get_variables().iter()
            .any(|v| v.to_lowercase().starts_with("self."));
        if has_self_vars {
            let Some(map) = self_map else {
                return Err("self.* references are only available inside [ras.*] action arguments, \
                    and must appear directly in the action text (not inside [fn] definitions)".to_string());
            };
            for var_name in parsed.get_variables() {
                let lower_name = var_name.to_lowercase();
                if lower_name.starts_with("self.") && !map.contains_key(&lower_name) {
                    return Err(format!("Unknown self field '{}'. Available: {}",
                        var_name, RAS_SELF_FIELDS.join(", ")));
                }
            }
        }

        // Check if it's a linear combination pattern first
        if let Some(linear_info) = (!has_self_vars).then(|| detect_linear_combination(parsed.get_ast())).flatten() {
            // It's a linear combination! Create the LinearCombination variant
            let mut data_indices = Vec::new();

            // Resolve variable names to data cache indices
            for var_name in &linear_info.variables {
                let lower_name = var_name.to_lowercase();
                // Only data.* names reach here: detect_linear_combination accepts no other.
                let idx = data_cache.get_or_add_new_series(&lower_name, flag_as_critical);
                data_indices.push(idx);
            }

            // Initialise (bias, u_params) as the exact stick-breaking
            // inversion of the parsed coefficients, so the internal state
            // agrees with what the modeller wrote: warm-starts reproduce the
            // file's weights, and setting a subset of rf_* parameters leaves
            // the rest of the distribution intact. Negative or all-zero
            // weight vectors are not representable — fall back to
            // equal-weight u defaults (bias still the coefficient sum).
            let n = data_indices.len();
            let coefficients = linear_info.coefficients.clone();
            let (u_params, bias) = match invert_stick_breaking_weights(&coefficients) {
                Some((u, b)) => (u, b),
                None => (equal_weight_u_params(n), coefficients.iter().sum()),
            };

            return Ok(DynamicInput::LinearCombination {
                data_indices,
                variable_names: linear_info.variables,
                coefficients,
                u_params,
                bias,
                original: trimmed.to_string(),
            });
        }

        // Not a linear combination, proceed with existing logic
        // Get all variables referenced
        let variables = parsed.get_variables();

        // Separate variables into data cache and constants based on prefix
        // Note: We use lowercase for all map keys to ensure case-insensitive lookups
        // and avoid duplicate entries for the same variable with different cases
        let mut data_variable_map = HashMap::new();
        let mut constant_variable_map = HashMap::new();
        let mut static_variable_map = HashMap::new();

        for var_name in variables.iter() {
            let lower_name = var_name.to_lowercase();

            if lower_name.starts_with("sim.") {
                // Simulation context variables - no cache lookup needed
                // They are resolved directly in from_expression_node via parse_sim_field
                continue;
            } else if lower_name.starts_with("self.") {
                // Validated above; resolves to an arena slot at lowering,
                // never to a series.
                continue;
            } else if lower_name.starts_with("const.") {
                // Resolve to constants cache
                let idx = data_cache.constants.add_if_needed_and_get_idx(&lower_name);
                constant_variable_map.insert(lower_name.clone(), idx);
            } else if is_computed_namespace(&lower_name) {
                if let Some(idx) = data_cache.static_properties.get_idx(&lower_name) {
                    static_variable_map.insert(lower_name.clone(), idx);
                } else {
                    // Resolve to data cache but NOT as critical input (node outputs,
                    // var values, account state and RAS series are computed during
                    // the run, not loaded)
                    let idx = data_cache.get_or_add_new_series(lower_name.as_str(), false);
                    data_cache.mark_expression_reference(idx);
                    data_variable_map.insert(lower_name, idx);
                }
            } else {
                // Resolve to data cache (data.* references - use flag_as_critical from caller)
                let idx = data_cache.get_or_add_new_series(lower_name.as_str(), flag_as_critical);
                data_variable_map.insert(lower_name.clone(), idx);
            }
        }

        // Optimize based on expression type
        if variables.is_empty() {
            // No variables -> try to fold to a constant by evaluating once now.
            // This fails for expressions the generic evaluator cannot run —
            // notably table.* lookups with constant arguments — which fall
            // through to the optimised lowering below (where a genuinely bad
            // expression also gets its more specific error message).
            let config = EvaluationConfig::default();
            let empty_vars = HashMap::new();
            let context = VariableContext::new(&empty_vars, &config);
            if let Ok(value) = parsed.evaluate(&context) {
                return Ok(DynamicInput::Constant {
                    value,
                    original: trimmed.to_string()
                });
            }
        }

        if let Some((var_name, offset, default_value)) = parsed.is_single_variable_with_offset() {
            // It's a direct reference to a single variable with offset syntax (e.g., node.x.ds_1[1, 0.0])
            let lower_var = var_name.to_lowercase();

            // Constants don't support offset
            if lower_var.starts_with("const.") {
                return Err(format!("Offset syntax not supported for constants: {}", var_name));
            }

            // Simulation context variables don't support offset
            if lower_var.starts_with("sim.") {
                return Err(format!("Offset syntax not supported for simulation context: {}", var_name));
            }

            // self reads the account's live state — there is no history to offset into
            if lower_var.starts_with("self.") {
                return Err(format!("Offset syntax not supported for self references: {}", var_name));
            }

            // Static properties are the declared value, fixed for the whole run
            // — no series behind them to offset into. Mirrors the identical
            // guard in from_expression_node's VariableWithOffset arm; both
            // paths reach offsets, so both must reject statics the same way.
            if static_variable_map.contains_key(&lower_var) {
                return Err(format!(
                    "Offset syntax not supported for static properties: {} \
                     (the declared value is fixed for the whole run)", var_name));
            }

            // Nothing the run computes can be read forward. Only an input (data.*) can.
            if is_computed_namespace(&lower_var) && offset > 0 {
                return Err(format!("Forward lookup not supported for computed series: {}", var_name));
            }

            if let Some(&idx) = data_variable_map.get(&lower_var) {
                if offset == 0 {
                    // offset=0 means current value - use the faster DirectReference (default never needed)
                    Ok(DynamicInput::DirectReference {
                        idx,
                        original: trimmed.to_string()
                    })
                } else {
                    Ok(DynamicInput::DirectReferenceWithOffset {
                        idx,
                        offset,
                        default_value,
                        original: trimmed.to_string()
                    })
                }
            } else {
                Err(format!("Variable '{}' not found in variable maps", var_name))
            }
        } else if let Some(var_name) = parsed.is_single_variable() {
            // It's a direct reference to a single variable (no operations, no offset)
            // Check if it's a constant or data reference
            let lower_var = var_name.to_lowercase();

            // sim.* and self.* variables need to go through the Function path
            if lower_var.starts_with("sim.") || lower_var.starts_with("self.") {
                Self::function_from_parsed(trimmed, &parsed, 
                    &data_variable_map, &constant_variable_map, &static_variable_map, 
                    data_cache, self_map)
            } else if let Some(&idx) = constant_variable_map.get(&lower_var) {
                Ok(DynamicInput::DirectConstantReference {
                    idx,
                    original: trimmed.to_string()
                })
            } else if let Some(&idx) = static_variable_map.get(&lower_var) {
                Ok(DynamicInput::DirectStaticPropertyReference {
                    idx,
                    original: trimmed.to_string()
                })
            } else if let Some(&idx) = data_variable_map.get(&lower_var) {
                Ok(DynamicInput::DirectReference {
                    idx,
                    original: trimmed.to_string()
                })
            } else {
                Err(format!("Variable '{}' not found in variable maps", var_name))
            }
        } else {
            // Multiple variables or complex expression -> function expression
            Self::function_from_parsed(trimmed, &parsed, &data_variable_map, &constant_variable_map, &static_variable_map, data_cache, self_map)
        }
    }

    /// Build a plain Function from its lowered tree: the read list is taken
    /// first, then the load-time rewrites run on the tree.
    fn plain_function(
        expression: String,
        optimised_ast: OptimizedExpressionNode,
        data_cache: &mut DataCache,
    ) -> Self {
        let mut reads = Vec::new();
        optimised_ast.for_each_read(&mut |idx| reads.push(idx));
        let optimised_ast = fold_literals(optimised_ast, &DataCache::new());
        // After folding: a flag read in a branch folding removed costs nothing.
        if !data_cache.needs_calendar_flags && uses_calendar_flags(&optimised_ast) {
            data_cache.needs_calendar_flags = true;
        }
        let optimised_ast = hoist_run_constants(optimised_ast, data_cache);
        // Values set since earlier hoisting (e.g. [const] after the nodes) reach
        // every hoisted value now, not only at the first run.
        if !data_cache.hoisted_is_current() {
            data_cache.refresh_hoisted();
        }
        if let (OptimizedExpressionNode::Constant { value }, true) = (&optimised_ast, reads.is_empty()) {
            return DynamicInput::Constant { value: *value, original: expression };
        }
        DynamicInput::Function { expression, optimised_ast, reads: reads.into_boxed_slice() }
    }

    /// Lower a parsed plain expression to Function or StatefulFunction.
    /// A tree whose lowering collected stateful calls needs the
    /// once-per-step advance guard; anything else stays a plain Function,
    /// with no guard and no list.
    fn function_from_parsed(
        trimmed: &str,
        parsed: &crate::functions::parser::ParsedFunction,
        data_variable_map: &HashMap<String, usize>,
        constant_variable_map: &HashMap<String, usize>,
        static_variable_map: &HashMap<String, usize>,
        data_cache: &mut DataCache,
        self_map: Option<&HashMap<String, usize>>,
    ) -> Result<Self, String> {
        let DataCache { expr_state, tables, needs_calendar_flags, .. } = data_cache;
        let mut stateful = Vec::new();
        let optimised_ast = transform_to_optimised_ast(
            parsed, data_variable_map, constant_variable_map, static_variable_map, 
            expr_state, &mut stateful, tables, self_map)?;
        if !stateful.is_empty() {
            // A plain function sets the flag in plain_function, after folding.
            if !*needs_calendar_flags
                && (uses_calendar_flags(&optimised_ast) || stateful_use_calendar_flags(&stateful))
            {
                *needs_calendar_flags = true;
            }
            let guard = expr_state.alloc_u(&[0]);
            Ok(DynamicInput::StatefulFunction {
                expression: trimmed.to_string(),
                optimised_ast,
                stateful: stateful.into_boxed_slice(),
                guard,
            })
        } else {
            Ok(Self::plain_function(trimmed.to_string(), optimised_ast, data_cache))
        }
    }

    /// Create a DynamicInput::Program from a `{ ... }` block.
    ///
    /// External (dotted) references register in the cache exactly as for
    /// plain expressions. Locals get one arena slot per distinct assigned
    /// name, and statements are lowered *sequentially*: each expression sees
    /// only the locals assigned above it, so use-before-assign cannot
    /// resolve. (The up-front bare-name check catches those with a specific
    /// message before any series could be registered.)
    fn program_from_string(
        original: &str,
        working_copy: &str,
        data_cache: &mut DataCache,
        flag_as_critical: bool,
        self_context: Option<&str>,
        self_map: Option<&HashMap<String, usize>>,
    ) -> Result<Self, String> {
        let parsed = crate::functions::parse_program(working_copy)
            .map_err(|e| format!("Failed to parse program '{}': {}", original, e))?;

        // Expand fn.* calls before anything else looks at the tree. Values
        // that reference no functions skip this entirely.
        let mut program = parsed.program().clone();
        if crate::functions::inline::references_fns(&program) {
            program = crate::functions::inline::inline_fn_calls(program, &data_cache.fns, self_context)
                .map_err(|e| format!("in '{}': {}", original, e))?;
        }

        // Block-syntax values always lower to the Program variant, even with
        // zero statements — `{ data.x }` is a Program by declaration.
        Self::lower_program(original, &program, data_cache, flag_as_critical, false, self_map)
    }

    /// Lower an inlined, self-contained Program. `unwrap_empty` lets the
    /// plain-expression-with-fn-calls path recover the Function /
    /// StatefulFunction variants when inlining produced no statements
    /// (zero-argument functions with expression bodies) — block-syntax
    /// callers pass false so `{ expr }` stays a Program.
    fn lower_program(
        original: &str,
        program: &Program,
        data_cache: &mut DataCache,
        flag_as_critical: bool,
        unwrap_empty: bool,
        self_map: Option<&HashMap<String, usize>>,
    ) -> Result<Self, String> {
        use crate::functions::ast::Stmt;

        // The cache keeps as many past steps as the furthest lookback needs.
        // This is the program after its function calls are written out in
        // full, so an offset inside a function body is counted.
        data_cache.note_offset_reach(program.offset_reach());

        // Register external references, partitioned by namespace exactly as
        // the plain-expression path does.
        let mut data_variable_map = HashMap::new();
        let mut constant_variable_map = HashMap::new();
        let mut static_variable_map = HashMap::new();
        for var_name in program.get_external_variables() {
            let lower_name = var_name.to_lowercase();

            if lower_name.starts_with("self.") {
                // Resolves to an arena slot at lowering (RAS action
                // arguments only), never to a series.
                let Some(map) = self_map else {
                    return Err("self.* references are only available inside [ras.*] action arguments, \
                        and must appear directly in the action text (not inside [fn] definitions)".to_string());
                };
                if !map.contains_key(&lower_name) {
                    return Err(format!("Unknown self field '{}'. Available: {}",
                        var_name, RAS_SELF_FIELDS.join(", ")));
                }
                continue;
            }

            if lower_name.starts_with("table.") {
                return Err(format!(
                    "'{}' is a lookup table reference and must be called with arguments, e.g. {}(x)",
                    var_name, lower_name
                ));
            }
            if lower_name.starts_with("fn.") {
                return Err(format!(
                    "'{}' is a function reference and must be called with parentheses, e.g. {}(...)",
                    var_name, lower_name
                ));
            }
            if !lower_name.contains('.') {
                // A bare name not bound by an assignment above its use.
                // Caught here, before it could register a phantom data series.
                return Err(format!(
                    "local variable '{}' is used before it is assigned (locals must be \
                     assigned above their first use; model references need a namespace \
                     prefix like data. or node.)",
                    var_name
                ));
            }

            if lower_name.starts_with("sim.") {
                continue;
            } else if lower_name.starts_with("const.") {
                let idx = data_cache.constants.add_if_needed_and_get_idx(&lower_name);
                constant_variable_map.insert(lower_name, idx);
            } else if is_computed_namespace(&lower_name) {
                if let Some(idx) = data_cache.static_properties.get_idx(&lower_name) {
                    static_variable_map.insert(lower_name.clone(), idx);
                } else {
                    // Computed during the run, not loaded: never critical.
                    let idx = data_cache.get_or_add_new_series(lower_name.as_str(), false);
                    data_cache.mark_expression_reference(idx);
                    data_variable_map.insert(lower_name, idx);
                }
            } else {
                let idx = data_cache.get_or_add_new_series(lower_name.as_str(), flag_as_critical);
                data_variable_map.insert(lower_name, idx);
            }
        }

        // Allocate the locals frame: one slot per distinct assigned name,
        // zero-initialised (a local is always written before it is read —
        // the sequential lowering below guarantees it; a Cond result local
        // is written on whichever side is taken).
        fn count_assigns<'s>(stmts: &'s [Stmt], seen: &mut Vec<&'s str>) {
            for stmt in stmts {
                match stmt {
                    Stmt::Assign { name, .. } => {
                        if !seen.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                            seen.push(name);
                        }
                    }
                    Stmt::Assert { .. } => {}
                    Stmt::Cond { then_stmts, else_stmts, .. } => {
                        count_assigns(then_stmts, seen);
                        count_assigns(else_stmts, seen);
                    }
                }
            }
        }
        let mut n_slots = 0usize;
        {
            let mut seen: Vec<&str> = Vec::new();
            count_assigns(&program.stmts, &mut seen);
            n_slots = seen.len();
        }
        // Split borrows for the lowering section: stateful calls allocate in
        // the arena while table lookups resolve against the registry.
        let DataCache { expr_state, tables, needs_calendar_flags, .. } = data_cache;
        let frame_offset = expr_state.alloc_f(&vec![0.0; n_slots]);

        // Lower statements in order; `locals` grows as assignments bind.
        // Cond sides share the outer locals map: hidden names are hygienic
        // by construction, and a Cond result local resolves to one slot from
        // both sides.
        struct LowerCtx<'c> {
            data_variable_map: &'c HashMap<String, usize>,
            constant_variable_map: &'c HashMap<String, usize>,
            static_variable_map: &'c HashMap<String, usize>,
            locals: HashMap<String, usize>,
            next_slot: usize,
            assert_meta: Vec<String>,
        }
        fn lower_stmts(
            in_stmts: &[Stmt],
            ctx: &mut LowerCtx,
            expr_state: &mut crate::data_management::data_cache::ExprStateArena,
            tables: &TableRegistry,
        ) -> Result<Vec<OptStmt>, String> {
            let mut out: Vec<OptStmt> = Vec::with_capacity(in_stmts.len());
            // Collector reused per expression; each statement takes its own
            // list so the advance stays interleaved with execution.
            let mut stateful = Vec::new();
            for stmt in in_stmts {
                match stmt {
                    Stmt::Assign { name, expr } => {
                        let lowered = OptimizedExpressionNode::from_expression_node(
                            expr, ctx.data_variable_map, ctx.constant_variable_map, ctx.static_variable_map, 
                            &ctx.locals, expr_state, &mut stateful, tables)?;
                        let next = &mut ctx.next_slot;
                        let slot = *ctx.locals.entry(name.to_lowercase()).or_insert_with(|| {
                            let s = *next;
                            *next += 1;
                            s
                        });
                        out.push(OptStmt::Assign {
                            slot,
                            expr: lowered,
                            stateful: std::mem::take(&mut stateful).into_boxed_slice(),
                        });
                    }
                    Stmt::Assert { expr, source_text } => {
                        let lowered = OptimizedExpressionNode::from_expression_node(
                            expr, ctx.data_variable_map, ctx.constant_variable_map, ctx.static_variable_map, 
                            &ctx.locals, expr_state, &mut stateful, tables)?;
                        let meta = ctx.assert_meta.len() as u32;
                        ctx.assert_meta.push(source_text.clone());
                        out.push(OptStmt::Assert {
                            expr: lowered,
                            meta,
                            stateful: std::mem::take(&mut stateful).into_boxed_slice(),
                        });
                    }
                    Stmt::Cond { cond, then_stmts, else_stmts } => {
                        let cond = OptimizedExpressionNode::from_expression_node(
                            cond, ctx.data_variable_map, ctx.constant_variable_map, ctx.static_variable_map, 
                            &ctx.locals, expr_state, &mut stateful, tables)?;
                        let cond_stateful = std::mem::take(&mut stateful).into_boxed_slice();
                        let then_stmts = lower_stmts(then_stmts, ctx, expr_state, tables)?;
                        let else_stmts = lower_stmts(else_stmts, ctx, expr_state, tables)?;
                        let then_has_state = stmts_have_state(&then_stmts);
                        let else_has_state = stmts_have_state(&else_stmts);
                        out.push(OptStmt::Cond {
                            cond,
                            cond_stateful,
                            then_stmts: then_stmts.into_boxed_slice(),
                            else_stmts: else_stmts.into_boxed_slice(),
                            then_has_state,
                            else_has_state,
                        });
                    }
                }
            }
            Ok(out)
        }

        let mut ctx = LowerCtx {
            data_variable_map: &data_variable_map,
            constant_variable_map: &constant_variable_map,
            static_variable_map: &static_variable_map,
            // Seed the self slots (dotted keys, so no collision with bare
            // program locals is possible) — self.* then resolves through the
            // ordinary locals-first lookup.
            locals: self_map.cloned().unwrap_or_default(),
            next_slot: frame_offset,
            assert_meta: Vec::new(),
        };
        let stmts = lower_stmts(&program.stmts, &mut ctx, expr_state, tables)?;
        let locals = ctx.locals;
        let assert_meta = ctx.assert_meta.into_boxed_slice();

        let mut result_stateful = Vec::new();
        let result = OptimizedExpressionNode::from_expression_node(
            &program.result, &data_variable_map, &constant_variable_map, &static_variable_map, &locals,
            expr_state, &mut result_stateful, tables)?;
        let result_stateful = result_stateful.into_boxed_slice();

        let has_state = stmts_have_state(&stmts) || !result_stateful.is_empty();

        // A statement-free plain result sets the flag in plain_function instead.
        let becomes_plain = unwrap_empty && stmts.is_empty() && !has_state;
        if !becomes_plain && !*needs_calendar_flags
            && (stmts_use_calendar_flags(&stmts)
                || uses_calendar_flags(&result)
                || stateful_use_calendar_flags(&result_stateful))
        {
            *needs_calendar_flags = true;
        }

        // Inlining a plain expression can produce a statement-free program
        // (zero-argument functions with expression bodies): recover the
        // plain variants so such values cost exactly what the pasted
        // expression would.
        if unwrap_empty && stmts.is_empty() {
            return Ok(if has_state {
                let guard = expr_state.alloc_u(&[0]);
                DynamicInput::StatefulFunction {
                    expression: original.to_string(),
                    optimised_ast: result,
                    stateful: result_stateful,
                    guard,
                }
            } else {
                Self::plain_function(original.to_string(), result, data_cache)
            });
        }

        let advance_guard = if has_state {
            Some(expr_state.alloc_u(&[0]))
        } else {
            None
        };

        Ok(DynamicInput::Program {
            expression: original.to_string(),
            program: OptimizedProgram { stmts: stmts.into_boxed_slice(), result, result_stateful, assert_meta, advance_guard },
        })
    }

    /// Get the current value
    ///
    /// # Arguments
    ///
    /// * `data_cache` - The data cache to read values from
    ///
    /// # Returns
    ///
    /// The evaluated value as f64. Returns 0.0 for `None` variant.
    ///
    /// # Error Handling
    ///
    /// Mathematical domain errors (division by zero, sqrt of negative, etc.) return
    /// NaN or ∞ following IEEE 754 standard - they do NOT cause this function to fail.
    ///
    /// Programming errors (unknown function names, wrong argument counts) are extremely
    /// rare and indicate bugs in the parser. If they occur, this function prints an
    /// error to stderr and returns 0.0 to allow the simulation to continue.
    ///
    /// Takes `&mut DataCache` because Program variants write their locals into
    /// the cache's expression-state arena. Every production call site already
    /// holds `&mut DataCache` (node phases, the ordering system), so callers
    /// pass `data_cache` unchanged; the read-only variants simply never write.
    /// Kept `#[inline]` with the Program/StatefulFunction arms outlined into
    /// separate methods: nodes call get_value several times per step, and the
    /// simple variants (direct references, constants) only stay inlined into
    /// node code if this body stays small. Growing it with the phase-3/4 arms
    /// was a measured regression on expression-light models.
    #[inline]
    pub fn get_value(&self, data_cache: &mut DataCache) -> f64 {
        match self {
            DynamicInput::None { .. } => 0.0,
            DynamicInput::DirectReference { idx, .. } => {
                data_cache.get_current_value(*idx)
            }
            DynamicInput::DirectReferenceWithOffset { idx, offset, default_value, .. } => {
                data_cache.get_value_with_offset_or_default(*idx, *offset, *default_value)
            }
            DynamicInput::DirectConstantReference { idx, .. } => {
                data_cache.constants.get_value(*idx)
            }
            DynamicInput::DirectStaticPropertyReference { idx, .. } => {
                data_cache.static_properties.get_value(*idx)
            }
            DynamicInput::Constant { value, .. } => *value,
            DynamicInput::LinearCombination { data_indices, coefficients, .. } => {
                // High-performance dot product of weights and data values
                data_indices.iter()
                    .zip(coefficients.iter())
                    .map(|(&idx, &weight)| data_cache.get_current_value(idx) * weight)
                    .sum()
            }
            DynamicInput::Function { optimised_ast, reads, .. } => {
                // First-timestep validation. No flag needed: `current_step == 0`
                // is the whole condition, which also re-arms validation on every
                // fresh run (a new run always starts by setting step 0). After
                // step 0 this is a single always-false predicted branch.
                // Other variants need no walk: they read all of their references
                // unconditionally on every step, so their first real read IS the
                // validation.
                if data_cache.current_step == 0 {
                    validate_read_list(reads, data_cache);
                }
                debug_assert!(data_cache.hoisted_is_current(),
                    "hoisted expression values are stale: a constant was written \
                     directly; call DataCache::refresh_hoisted or use set_param");
                optimised_ast.evaluate(data_cache)
            }
            DynamicInput::Program { program, .. } => Self::get_value_program(program, data_cache),
            DynamicInput::StatefulFunction { optimised_ast, stateful, guard, .. } => {
                Self::get_value_stateful(optimised_ast, stateful, *guard, data_cache)
            }
        }
    }

    /// Program-variant body of get_value, outlined to keep the hot dispatch
    /// small (see get_value).
    #[inline(never)]
    fn get_value_program(program: &OptimizedProgram, data_cache: &mut DataCache) -> f64 {
        // Same step-0 validation contract as the Function arm.
        if data_cache.current_step == 0 {
            program.validate_reads(data_cache);
        }
        program.evaluate(data_cache)
    }

    /// StatefulFunction-variant body of get_value, outlined (see get_value).
    #[inline(never)]
    fn get_value_stateful(
        optimised_ast: &OptimizedExpressionNode,
        stateful: &[StatefulNode],
        guard: usize,
        data_cache: &mut DataCache,
    ) -> f64 {
        // Advance state exactly once per step, at this input's first
        // evaluation — a second call in the same step (e.g. order phase then
        // flow phase) sees identical state. The sampled input expressions are
        // read every step by the advance, so step-0 validation covers them
        // like any other read.
        let tag = data_cache.current_step + 1;
        if data_cache.expr_state.u[guard] != tag {
            data_cache.expr_state.u[guard] = tag;
            if data_cache.current_step == 0 {
                optimised_ast.validate_reads(data_cache);
                validate_all(stateful, data_cache);
            }
            advance_all(stateful, data_cache);
        }
        // A bare stateful call (the common case) is read straight from its
        // slot, skipping a second recursive dispatch.
        match optimised_ast {
            OptimizedExpressionNode::StateSlot { f_off } => data_cache.expr_state.f[*f_off],
            _ => optimised_ast.evaluate(data_cache),
        }
    }

    /// Get the expression string for serialization
    /// For LinearCombination, this returns the optimized expression with current weights
    pub fn to_string(&self) -> String {
        match self {
            DynamicInput::None { original } => original.clone(),
            DynamicInput::DirectReference { original, .. } => original.clone(),
            DynamicInput::DirectReferenceWithOffset { original, .. } => original.clone(),
            DynamicInput::DirectConstantReference { original, .. } => original.clone(),
            DynamicInput::DirectStaticPropertyReference { original, .. } => original.clone(),
            DynamicInput::Constant { original, .. } => original.clone(),
            DynamicInput::LinearCombination { variable_names, coefficients, .. } => {
                // Reconstruct the expression with current optimized weights
                if variable_names.is_empty() {
                    return "0.0".to_string();
                }

                let terms: Vec<String> = variable_names.iter()
                    .zip(coefficients.iter())
                    .map(|(var, weight)| {
                        // Always include the coefficient to maintain LinearCombination on round-trip
                        format!("{} * {}", format_f64(*weight), var)
                    })
                    .collect();

                if terms.is_empty() {
                    "0.0".to_string()
                } else {
                    terms.join(" + ")
                }
            }
            DynamicInput::Function { expression, .. } => expression.clone(),
            DynamicInput::Program { expression, .. } => expression.clone(),
            DynamicInput::StatefulFunction { expression, .. } => expression.clone(),
        }
    }

    /// Get the original unmodified expression string
    pub fn original_string(&self) -> &str {
        match self {
            DynamicInput::None { original } => original.as_str(),
            DynamicInput::DirectReference { original, .. } => original.as_str(),
            DynamicInput::DirectReferenceWithOffset { original, .. } => original.as_str(),
            DynamicInput::DirectConstantReference { original, .. } => original.as_str(),
            DynamicInput::DirectStaticPropertyReference { original, .. } => original.as_str(),
            DynamicInput::Constant { original, .. } => original.as_str(),
            DynamicInput::LinearCombination { original, .. } => original.as_str(),
            DynamicInput::Function { expression, .. } => expression.as_str(),
            DynamicInput::Program { expression, .. } => expression.as_str(),
            DynamicInput::StatefulFunction { expression, .. } => expression.as_str(),
        }
    }
}

/// Replace every subtree that combines only literals with its value, and an
/// `if` with a literal condition with the branch it takes. The value comes from
/// `evaluate` itself (on `scratch`, which a literal-only subtree never reads),
/// so it is bit-identical to computing it every step. Plain Function trees
/// only: they hold no stateful nodes, whose state an untaken branch still
/// advances.
fn fold_literals(node: OptimizedExpressionNode, scratch: &DataCache) -> OptimizedExpressionNode {
    let fold = |b: Box<N>| Box::new(fold_literals(*b, scratch));
    let node = match node {
        N::If { cond, then_branch, else_branch } => {
            let cond = fold(cond);
            match *cond {
                N::Constant { value } => {
                    let taken = if value != 0.0 { then_branch } else { else_branch };
                    return fold_literals(*taken, scratch);
                }
                cond => N::If {
                    cond: Box::new(cond),
                    then_branch: fold(then_branch),
                    else_branch: fold(else_branch),
                },
            }
        }
        N::BinaryOp { left, op, right } => N::BinaryOp { left: fold(left), op, right: fold(right) },
        N::UnaryOp { op, operand } => N::UnaryOp { op, operand: fold(operand) },
        N::Func1 { f, arg } => N::Func1 { f, arg: fold(arg) },
        N::Func2 { f, a, b } => N::Func2 { f, a: fold(a), b: fold(b) },
        N::Fold { op, args } =>
            N::Fold { op, args: args.into_iter().map(|a| fold_literals(a, scratch)).collect() },
        N::CalendarAt { kind, arg } => N::CalendarAt { kind, arg: fold(arg) },
        N::Lookup1D { table, arg } => N::Lookup1D { table, arg: fold(arg) },
        N::Lookup2D { table, col_key, row_key } =>
            N::Lookup2D { table, col_key: fold(col_key), row_key: fold(row_key) },
        N::Lookup2DBilinear { table, col_key, row_key } =>
            N::Lookup2DBilinear { table, col_key: fold(col_key), row_key: fold(row_key) },
        leaf @ (N::Constant { .. } | N::DataCacheReference { .. } | N::DataCacheReferenceWithOffset { .. }
            | N::ConstantReference { .. } | N::StaticPropertyReference { .. } | N::SimContext { .. }
            | N::Local { .. }) => leaf,
        // Not expected in a plain Function; left untouched if ever present.
        stateful @ (N::MovingWindow { .. } | N::StateSlot { .. }) => stateful,
    };
    if folds_to_constant(&node) {
        N::Constant { value: node.evaluate(scratch) }
    } else {
        node
    }
}

/// A pure operation whose operands are all literals. Refuses whatever reads
/// the run (calendar, state, series) and exact-match 2D lookups, which panic
/// on a missing column that the run itself might never look up.
fn folds_to_constant(n: &OptimizedExpressionNode) -> bool {
    let lit = |n: &N| matches!(n, N::Constant { .. });
    match n {
        N::BinaryOp { left, right, .. } => lit(left) && lit(right),
        N::UnaryOp { operand, .. } => lit(operand),
        N::Func1 { arg, .. } => lit(arg),
        N::Func2 { a, b, .. } => lit(a) && lit(b),
        N::Fold { args, .. } => args.iter().all(lit),
        N::Lookup1D { arg, .. } => lit(arg),
        N::Lookup2DBilinear { col_key, row_key, .. } => lit(col_key) && lit(row_key),
        N::Lookup2D { .. } | N::CalendarAt { .. } | N::If { .. } => false,
        N::Constant { .. } | N::DataCacheReference { .. } | N::DataCacheReferenceWithOffset { .. }
        | N::ConstantReference { .. } | N::StaticPropertyReference { .. } | N::SimContext { .. }
        | N::Local { .. } | N::MovingWindow { .. } | N::StateSlot { .. } => false,
    }
}

/// Replace each maximal run-constant subtree (see `is_run_constant`) that is
/// more than a single read with a `Local` arena slot. `DataCache::refresh_hoisted`
/// recomputes the slots at every run start, as constants may change between
/// runs; the value computed here serves callers that evaluate without a run.
fn hoist_run_constants(
    node: OptimizedExpressionNode,
    data_cache: &mut DataCache,
) -> OptimizedExpressionNode {
    let single_read = matches!(node,
        N::Constant { .. } | N::ConstantReference { .. } | N::StaticPropertyReference { .. });
    if !single_read && is_run_constant(&node) {
        let value = node.evaluate(data_cache);
        let slot = data_cache.expr_state.alloc_f(&[value]);
        data_cache.push_hoisted(slot, node);
        return N::Local { slot };
    }
    let mut hoist = |b: Box<N>| Box::new(hoist_run_constants(*b, data_cache));
    match node {
        N::BinaryOp { left, op, right } => {
            let left = hoist(left);
            N::BinaryOp { left, op, right: hoist(right) }
        }
        N::UnaryOp { op, operand } => N::UnaryOp { op, operand: hoist(operand) },
        N::Func1 { f, arg } => N::Func1 { f, arg: hoist(arg) },
        N::Func2 { f, a, b } => {
            let a = hoist(a);
            N::Func2 { f, a, b: hoist(b) }
        }
        N::If { cond, then_branch, else_branch } => {
            let cond = hoist(cond);
            let then_branch = hoist(then_branch);
            N::If { cond, then_branch, else_branch: hoist(else_branch) }
        }
        N::CalendarAt { kind, arg } => N::CalendarAt { kind, arg: hoist(arg) },
        N::Lookup1D { table, arg } => N::Lookup1D { table, arg: hoist(arg) },
        N::Lookup2D { table, col_key, row_key } => {
            let col_key = hoist(col_key);
            N::Lookup2D { table, col_key, row_key: hoist(row_key) }
        }
        N::Lookup2DBilinear { table, col_key, row_key } => {
            let col_key = hoist(col_key);
            N::Lookup2DBilinear { table, col_key, row_key: hoist(row_key) }
        }
        N::Fold { op, args } =>
            N::Fold { op, args: args.into_iter().map(|a| hoist_run_constants(a, data_cache)).collect() },
        leaf @ (N::Constant { .. } | N::DataCacheReference { .. } | N::DataCacheReferenceWithOffset { .. }
            | N::ConstantReference { .. } | N::StaticPropertyReference { .. } | N::SimContext { .. }
            | N::Local { .. }) => leaf,
        // Not expected in a plain Function; left untouched if ever present.
        stateful @ (N::MovingWindow { .. } | N::StateSlot { .. }) => stateful,
    }
}

/// Fixed for the whole run: reads only literals, const.* and static
/// properties, through pure operations. Exact 2D lookups are refused, as for
/// folding: a subtree the run never evaluates must not panic at run start.
fn is_run_constant(n: &OptimizedExpressionNode) -> bool {
    match n {
        N::Constant { .. } | N::ConstantReference { .. } | N::StaticPropertyReference { .. } => true,
        N::BinaryOp { left, right, .. } => is_run_constant(left) && is_run_constant(right),
        N::UnaryOp { operand, .. } => is_run_constant(operand),
        N::Func1 { arg, .. } => is_run_constant(arg),
        N::Func2 { a, b, .. } => is_run_constant(a) && is_run_constant(b),
        N::If { cond, then_branch, else_branch } =>
            is_run_constant(cond) && is_run_constant(then_branch) && is_run_constant(else_branch),
        N::Fold { args, .. } => args.iter().all(is_run_constant),
        N::Lookup1D { arg, .. } => is_run_constant(arg),
        N::Lookup2DBilinear { col_key, row_key, .. } =>
            is_run_constant(col_key) && is_run_constant(row_key),
        N::Lookup2D { .. } | N::CalendarAt { .. } | N::SimContext { .. } | N::Local { .. }
        | N::DataCacheReference { .. } | N::DataCacheReferenceWithOffset { .. }
        | N::MovingWindow { .. } | N::StateSlot { .. } => false,
    }
}

/// Step-0 checked read of every series in a Function's read list (see
/// `OptimizedExpressionNode::validate_reads`).
#[cold]
#[inline(never)]
fn validate_read_list(reads: &[usize], data_cache: &DataCache) {
    for &idx in reads {
        data_cache.get_current_value(idx);
    }
}

/// Does this lowered tree read any sim.new_* calendar flag? Cold: walked
/// once per input at load, so update_current_timestamp only computes the
/// flags for models that use them (a measured per-step cost otherwise).
fn uses_calendar_flags(node: &OptimizedExpressionNode) -> bool {
    match node {
        OptimizedExpressionNode::SimContext { field } => matches!(
            field,
            SimField::NewDay | SimField::NewMonth | SimField::NewYear
        ),
        OptimizedExpressionNode::Constant { .. }
        | OptimizedExpressionNode::DataCacheReference { .. }
        | OptimizedExpressionNode::DataCacheReferenceWithOffset { .. }
        | OptimizedExpressionNode::ConstantReference { .. }
        | OptimizedExpressionNode::StaticPropertyReference { .. }
        | OptimizedExpressionNode::Local { .. } => false,
        // Stateful reads: the calendar dependence lives on the owner's
        // StatefulNode list (see stateful_use_calendar_flags).
        OptimizedExpressionNode::MovingWindow { .. }
        | OptimizedExpressionNode::StateSlot { .. } => false,
        OptimizedExpressionNode::BinaryOp { left, right, .. } => {
            uses_calendar_flags(left) || uses_calendar_flags(right)
        }
        OptimizedExpressionNode::UnaryOp { operand, .. } => uses_calendar_flags(operand),
        OptimizedExpressionNode::Func1 { arg, .. } => uses_calendar_flags(arg),
        OptimizedExpressionNode::Func2 { a, b, .. } => {
            uses_calendar_flags(a) || uses_calendar_flags(b)
        }
        OptimizedExpressionNode::If { cond, then_branch, else_branch } => {
            uses_calendar_flags(cond)
                || uses_calendar_flags(then_branch)
                || uses_calendar_flags(else_branch)
        }
        OptimizedExpressionNode::Fold { args, .. } => args.iter().any(uses_calendar_flags),
        OptimizedExpressionNode::CalendarAt { arg, .. } => uses_calendar_flags(arg),
        OptimizedExpressionNode::Lookup1D { arg, .. } => uses_calendar_flags(arg),
        OptimizedExpressionNode::Lookup2D { col_key, row_key, .. } => {
            uses_calendar_flags(col_key) || uses_calendar_flags(row_key)
        }
        OptimizedExpressionNode::Lookup2DBilinear { col_key, row_key, .. } => {
            uses_calendar_flags(col_key) || uses_calendar_flags(row_key)
        }
    }
}

/// Does any statement (including nested Cond sides) carry stateful calls?
/// It uses the same test as the Function/StatefulFunction split, a
/// non-empty list.
fn stmts_have_state(stmts: &[OptStmt]) -> bool {
    stmts.iter().any(|s| match s {
        OptStmt::Assign { stateful, .. } | OptStmt::Assert { stateful, .. } => !stateful.is_empty(),
        OptStmt::Cond { cond_stateful, then_stmts, else_stmts, .. } => {
            !cond_stateful.is_empty() || stmts_have_state(then_stmts) || stmts_have_state(else_stmts)
        }
    })
}

/// StatefulNode-list form of [`uses_calendar_flags`].
fn stateful_use_calendar_flags(stateful: &[StatefulNode]) -> bool {
    stateful.iter().any(StatefulNode::uses_calendar_flags)
}

/// Statement-list form of [`uses_calendar_flags`].
fn stmts_use_calendar_flags(stmts: &[OptStmt]) -> bool {
    stmts.iter().any(|s| match s {
        OptStmt::Assign { expr, stateful, .. } | OptStmt::Assert { expr, stateful, .. } => {
            uses_calendar_flags(expr) || stateful_use_calendar_flags(stateful)
        }
        OptStmt::Cond { cond, cond_stateful, then_stmts, else_stmts, .. } => {
            uses_calendar_flags(cond)
                || stateful_use_calendar_flags(cond_stateful)
                || stmts_use_calendar_flags(then_stmts)
                || stmts_use_calendar_flags(else_stmts)
        }
    })
}

/// Transform a ParsedFunction to an OptimizedExpressionNode
fn transform_to_optimised_ast(
    parsed: &crate::functions::parser::ParsedFunction,
    data_variable_map: &HashMap<String, usize>,
    constant_variable_map: &HashMap<String, usize>,
    static_variable_map: &HashMap<String, usize>,
    arena: &mut crate::data_management::data_cache::ExprStateArena,
    stateful: &mut Vec<StatefulNode>,
    tables: &TableRegistry,
    self_map: Option<&HashMap<String, usize>>,
) -> Result<OptimizedExpressionNode, String> {
    // Plain expressions have no locals frame — only the (dotted, so
    // collision-free) self slots of a RAS action argument, when present.
    let locals = match self_map {
        Some(map) => map.clone(),
        None => HashMap::new(),
    };
    OptimizedExpressionNode::from_expression_node(parsed.get_ast(), data_variable_map, constant_variable_map, static_variable_map, &locals, arena, stateful, tables)
}

/// Lower a parsed function call into its specialised hot-path form, validating
/// the function name and argument count once, at construction. This is what
/// makes `OptimizedExpressionNode::evaluate` infallible and allocation-free:
/// by the time an expression is evaluated, no unknown-function or wrong-arity
/// condition can exist.
///
/// Named (non-built-in) references resolve against the model's lookup tables
/// when they carry the `table.` prefix; anything else is rejected here: model
/// evaluation has no FunctionRegistry — context functions like
/// `lin_range`/`log_range`/`g` are only meaningful inside the optimisation
/// parameter path.
fn lower_function_call(
    func: &FunctionRef,
    mut args: Vec<OptimizedExpressionNode>,
    arena: &mut crate::data_management::data_cache::ExprStateArena,
    stateful: &mut Vec<StatefulNode>,
    tables: &TableRegistry,
) -> Result<OptimizedExpressionNode, String> {
    use BuiltinFunction as B;

    let builtin = match func {
        FunctionRef::Builtin(b) => *b,
        FunctionRef::Named(name) => {
            if let Some(bare_name) = name.strip_prefix("table.") {
                return lower_table_call(bare_name, args, tables);
            }
            if let Some(node) = lower_calendar_call(name, &mut args)? {
                return Ok(node);
            }
            if let Some(node) = lower_stateful_call(name, args, arena, stateful)? {
                return Ok(node);
            }
            return Err(format!(
                "Unknown function '{}' (context functions like lin_range/log_range/g \
                 are only available in optimisation parameter expressions)",
                name
            ));
        }
    };

    let arity_err = |expected: &str, got: usize| {
        Err(format!(
            "Function '{}' expects {} argument(s), got {}",
            builtin.name(), expected, got
        ))
    };

    // Single-argument built-ins lower to a plain function pointer.
    let f1: Option<fn(f64) -> f64> = match builtin {
        B::Abs => Some(f64::abs),
        B::Sqrt => Some(f64::sqrt),
        B::Sin => Some(f64::sin),
        B::Cos => Some(f64::cos),
        B::Tan => Some(f64::tan),
        B::Asin => Some(f64::asin),
        B::Acos => Some(f64::acos),
        B::Atan => Some(f64::atan),
        B::Exp => Some(f64::exp),
        B::Ln => Some(f64::ln),
        B::Log10 => Some(f64::log10),
        B::Log2 => Some(f64::log2),
        B::Ceil => Some(f64::ceil),
        B::Floor => Some(f64::floor),
        B::Round => Some(f64::round),
        B::Sign => Some(crate::functions::functions::sign),
        B::IsLeapYear => Some(crate::functions::functions::is_leap_year_f),
        _ => None,
    };
    if let Some(f) = f1 {
        if args.len() != 1 {
            return arity_err("1", args.len());
        }
        return Ok(OptimizedExpressionNode::Func1 { f, arg: Box::new(args.remove(0)) });
    }

    match builtin {
        B::Pow | B::Atan2 | B::Infill => {
            if args.len() != 2 {
                return arity_err("2", args.len());
            }
            let b = args.pop().unwrap();
            let a = args.pop().unwrap();
            let f: fn(f64, f64) -> f64 = match builtin {
                B::Pow => f64::powf,
                B::Atan2 => f64::atan2,
                _ => crate::functions::functions::infill,
            };
            Ok(OptimizedExpressionNode::Func2 { f, a: Box::new(a), b: Box::new(b) })
        }
        B::If => {
            if args.len() != 3 {
                return arity_err("3", args.len());
            }
            let else_branch = args.pop().unwrap();
            let then_branch = args.pop().unwrap();
            let cond = args.pop().unwrap();
            Ok(OptimizedExpressionNode::If {
                cond: Box::new(cond),
                then_branch: Box::new(then_branch),
                else_branch: Box::new(else_branch),
            })
        }
        B::Min | B::Max => {
            if args.len() < 2 {
                return arity_err("at least 2", args.len());
            }
            // Two arguments, the common case, skip the Fold's Vec. Same f64::min/max.
            if args.len() == 2 {
                let b = args.pop().unwrap();
                let a = args.pop().unwrap();
                let f: fn(f64, f64) -> f64 = if builtin == B::Min { f64::min } else { f64::max };
                return Ok(OptimizedExpressionNode::Func2 { f, a: Box::new(a), b: Box::new(b) });
            }
            let op = if builtin == B::Min { FoldOp::Min } else { FoldOp::Max };
            Ok(OptimizedExpressionNode::Fold { op, args })
        }
        B::Sum | B::Mean => {
            if args.is_empty() {
                return arity_err("at least 1", args.len());
            }
            let op = if builtin == B::Sum { FoldOp::Sum } else { FoldOp::Mean };
            Ok(OptimizedExpressionNode::Fold { op, args })
        }
        B::Clamp => {
            if args.len() != 3 {
                return arity_err("3", args.len());
            }
            // Lowered as min(max(x, lo), hi); identical semantics to the generic
            // path, including lo > hi => hi (the outer min applied last wins) and
            // NaN suppression (f64::max/min drop a NaN operand rather than
            // propagating it, matching the min/max builtins).
            let hi = args.pop().unwrap();
            let lo = args.pop().unwrap();
            let x = args.pop().unwrap();
            let inner = OptimizedExpressionNode::Func2 { f: f64::max, a: Box::new(x), b: Box::new(lo) };
            Ok(OptimizedExpressionNode::Func2 { f: f64::min, a: Box::new(inner), b: Box::new(hi) })
        }
        // All single-argument built-ins were handled above.
        _ => unreachable!("built-in '{}' not handled in lowering", builtin.name()),
    }
}

/// Extract a load-time constant from a lowered argument, or explain why not.
/// The stateful builtins require their window length, element default and
/// latch init to be literals: state is sized and pre-filled at load (bounded
/// cost known at load — the language's governing rule).
fn constant_arg(args: &[OptimizedExpressionNode], idx: usize, func: &str, what: &str) -> Result<f64, String> {
    match &args[idx] {
        OptimizedExpressionNode::Constant { value } => Ok(*value),
        _ => Err(format!(
            "{}'s {} must be a constant (state is sized and initialised at model load)",
            func, what
        )),
    }
}

/// Arena state for a calendar-window instance. Sum keeps a plain ring of
/// bucket totals plus a running total (`[ring; n] + [total]`), zero-filled:
/// an unreached bucket contributes nothing to a sum. Min/max instead get the
/// monotonic-deque layout documented on `publish_bucket_extreme`, NaN-filled
/// so unreached buckets are suppressed by f64::min/max rather than counted.
fn alloc_bucket_state(
    arena: &mut crate::data_management::data_cache::ExprStateArena,
    n: usize,
    is_extreme: bool,
) -> (usize, usize) {
    if is_extreme {
        (arena.alloc_f(&vec![f64::NAN; n + 3]), arena.alloc_u(&vec![0usize; n + 4]))
    } else {
        (arena.alloc_f(&vec![0.0; n + 1]), arena.alloc_u(&[0]))
    }
}

/// Lower a calendar-at-offset call (`month_at`/`days_in_month_at` — the
/// CALENDAR_FUNCTIONS tier): context functions resolved here, like the
/// stateful family, because they read the simulation clock at evaluation.
/// Returns Ok(None) for names that are not calendar functions.
fn lower_calendar_call(
    name: &str,
    args: &mut Vec<OptimizedExpressionNode>,
) -> Result<Option<OptimizedExpressionNode>, String> {
    let kind = match name {
        "month_at" => CalendarAtKind::Month,
        "days_in_month_at" => CalendarAtKind::DaysInMonth,
        _ => return Ok(None),
    };
    if args.len() != 1 {
        return Err(format!(
            "Function '{}' expects 1 argument (a day offset from the current date), got {}",
            name, args.len()
        ));
    }
    Ok(Some(OptimizedExpressionNode::CalendarAt { kind, arg: Box::new(args.remove(0)) }))
}

/// Lower a stateful builtin (moving_* fixed and calendar windows, *_since,
/// latch) if `name` is one, allocating
/// its arena state. Returns Ok(None) for names that are not stateful
/// builtins, letting the caller fall through to its unknown-function error.
///
/// Init templates encode the warm-up semantics
/// (structured_expressions_design.md §5-§6.5):
/// - moving windows pre-fill with the element default (running sum =
///   n * default; the min/max deque starts with one default entry expiring
///   when the last pre-filled element would leave the window);
/// - calendar windows have no default — see `alloc_bucket_state` above;
/// - *_since accumulators start as if reset fired just before the run
///   (sum/count 0, steps -1, min/max NaN which f64::min/max suppress).
/// - a latch holds the caller-supplied `init` until its condition first
///   fires (the run start is not an implicit sample — see the Latch variant).
fn lower_stateful_call(
    name: &str,
    mut args: Vec<OptimizedExpressionNode>,
    arena: &mut crate::data_management::data_cache::ExprStateArena,
    stateful: &mut Vec<StatefulNode>,
) -> Result<Option<OptimizedExpressionNode>, String> {
    // Push the advance side onto the owner's list and hand back the read
    // node. The args were lowered before this call, so any stateful call
    // nested in them is already on the list: post-order (see StatefulNode).
    let mut emit = |node: StatefulNode| {
        let read = node.read_node();
        stateful.push(node);
        Ok(Some(read))
    };
    // Fixed-window family: moving_*(x, n, default)
    let window_op = match name {
        "moving_sum" => Some(WindowOp::Sum),
        "moving_mean" => Some(WindowOp::Mean),
        "moving_min" => Some(WindowOp::Min),
        "moving_max" => Some(WindowOp::Max),
        _ => None,
    };
    if let Some(op) = window_op {
        if args.len() != 3 {
            return Err(format!(
                "Function '{}' expects 3 arguments (x, n, default), got {}",
                name, args.len()
            ));
        }
        let n_val = constant_arg(&args, 1, name, "window length (2nd argument)")?;
        if n_val.fract() != 0.0 || n_val < 1.0 {
            return Err(format!(
                "{}'s window length must be a positive integer, got {}",
                name, n_val
            ));
        }
        let n = n_val as usize;
        let default = constant_arg(&args, 2, name, "element default (3rd argument)")?;
        let arg = args.swap_remove(0);

        let (f_off, u_off) = match op {
            WindowOp::Sum | WindowOp::Mean => {
                // [ring; n] + [running sum]
                let mut f_init = vec![default; n];
                f_init.push(default * n as f64);
                (arena.alloc_f(&f_init), arena.alloc_u(&[0]))
            }
            WindowOp::Min | WindowOp::Max => {
                // [values; n+1] / [expires; n+1] + [head] + [len]
                let mut f_init = vec![0.0; n + 1];
                let mut u_init = vec![0usize; n + 3];
                if n >= 2 && !default.is_nan() {
                    // One entry stands for all n-1 pre-filled defaults; the
                    // newest of them (entered at step -1) expires after step
                    // n-2, and equal values collapse to one deque entry.
                    f_init[0] = default;
                    u_init[0] = n - 2;
                    u_init[n + 2] = 1; // len
                }
                (arena.alloc_f(&f_init), arena.alloc_u(&u_init))
            }
            // window_op above only ever produces Sum/Mean/Min/Max; other families lowered
            // separately
            WindowOp::SumYears { .. } | WindowOp::MinYears { .. } | WindowOp::MaxYears { .. }
            | WindowOp::SumMonths | WindowOp::MinMonths | WindowOp::MaxMonths
            | WindowOp::SumDays | WindowOp::MinDays | WindowOp::MaxDays => unreachable!(),
        };
        return emit(StatefulNode::Window { op, slots: WindowSlots { n, f_off, u_off }, arg });
    }

    // Calendar-window families: the same statistic as the fixed windows
    // above, over a window measured in whole water years / calendar months /
    // calendar days instead of steps. Argument order mirrors
    // moving_*(x, n, ...): the value, then the window length, then whatever
    // that variant needs (the water-year anchor month; nothing for the
    // others). See structured_expressions_design.md §5a.
    let years_op = match name {
        "moving_sum_years" => Some(0u8),
        "moving_min_years" => Some(1),
        "moving_max_years" => Some(2),
        _ => None,
    };
    if let Some(which) = years_op {
        if args.len() != 3 {
            return Err(format!(
                "Function '{}' expects 3 arguments (x, n_years, wy_month), got {}",
                name, args.len()
            ));
        }
        let n_years = constant_arg(&args, 1, name, "window length (2nd argument)")?;
        if n_years.fract() != 0.0 || n_years < 1.0 {
            return Err(format!(
                "{}'s window length must be a positive integer, got {}",
                name, n_years
            ));
        }
        let wy_month = constant_arg(&args, 2, name, "water year month (3rd argument)")?;
        if wy_month.fract() != 0.0 || !(1.0..=12.0).contains(&wy_month) {
            return Err(format!(
                "{}'s water year month must be an integer between 1 and 12, got {}",
                name, wy_month
            ));
        }
        let (n, wy_month) = (n_years as usize, wy_month as u32);
        let arg = args.swap_remove(0);
        let op = match which {
            0 => WindowOp::SumYears { wy_month },
            1 => WindowOp::MinYears { wy_month },
            _ => WindowOp::MaxYears { wy_month },
        };
        let (f_off, u_off) = alloc_bucket_state(arena, n, which != 0);
        return emit(StatefulNode::Window { op, slots: WindowSlots { n, f_off, u_off }, arg });
    }

    // Months and days: same shape, no anchor to carry, so just (x, n).
    let period_op = match name {
        "moving_sum_months" => Some((WindowOp::SumMonths, false, "n_months")),
        "moving_min_months" => Some((WindowOp::MinMonths, true, "n_months")),
        "moving_max_months" => Some((WindowOp::MaxMonths, true, "n_months")),
        "moving_sum_days" => Some((WindowOp::SumDays, false, "n_days")),
        "moving_min_days" => Some((WindowOp::MinDays, true, "n_days")),
        "moving_max_days" => Some((WindowOp::MaxDays, true, "n_days")),
        _ => None,
    };
    if let Some((op, is_extreme, n_label)) = period_op {
        if args.len() != 2 {
            return Err(format!(
                "Function '{}' expects 2 arguments (x, {}), got {}",
                name, n_label, args.len()
            ));
        }
        let n_val = constant_arg(&args, 1, name, "window length (2nd argument)")?;
        if n_val.fract() != 0.0 || n_val < 1.0 {
            return Err(format!(
                "{}'s window length must be a positive integer, got {}",
                name, n_val
            ));
        }
        let n = n_val as usize;
        let arg = args.swap_remove(0);
        let (f_off, u_off) = alloc_bucket_state(arena, n, is_extreme);
        return emit(StatefulNode::Window { op, slots: WindowSlots { n, f_off, u_off }, arg });
    }

    // Event-window family: last argument is always the reset condition.
    let since_family = match name {
        "sum_since" => Some((SinceOp::Sum, 2, 0.0)),
        "min_since" => Some((SinceOp::Min, 2, f64::NAN)),
        "max_since" => Some((SinceOp::Max, 2, f64::NAN)),
        "count_since" => Some((SinceOp::Count, 2, 0.0)),
        "steps_since" => Some((SinceOp::Steps, 1, -1.0)),
        _ => None,
    };
    if let Some((since_op, arity, acc_init)) = since_family {
        if args.len() != arity {
            return Err(format!(
                "Function '{}' expects {} argument(s) (the last is the reset condition), got {}",
                name, arity, args.len()
            ));
        }
        let f_off = arena.alloc_f(&[acc_init]);
        let reset = args.pop().unwrap();
        let arg = args.pop();
        return emit(StatefulNode::Since { op: since_op, f_off, arg, reset });
    }

    // Sample-and-hold: latch(x, condition, init).
    if name == "latch" {
        if args.len() != 3 {
            return Err(format!(
                "Function 'latch' expects 3 arguments (x, condition, init), got {}",
                args.len()
            ));
        }
        let init = constant_arg(&args, 2, name, "initial value (3rd argument)")?;
        args.pop();
        let condition = args.pop().unwrap();
        let arg = args.pop().unwrap();
        let f_off = arena.alloc_f(&[init]);
        return emit(StatefulNode::Latch { f_off, arg, condition });
    }
    // No stateful builtin matched
    Ok(None)
}

/// Lower a `table.<name>(...)` call by resolving the name against the model's
/// table registry. Dimensionality and argument count are checked once, here;
/// the resulting node embeds an Arc of the concrete table, so evaluation does
/// no lookup or dispatch.
fn lower_table_call(
    bare_name: &str,
    mut args: Vec<OptimizedExpressionNode>,
    tables: &TableRegistry,
) -> Result<OptimizedExpressionNode, String> {
    let Some(table) = tables.get(bare_name) else {
        return Err(format!(
            "Unknown table 'table.{}' (no [table.{}] section is defined in the model)",
            bare_name, bare_name
        ));
    };

    match table {
        LookupTable::OneD(t) => {
            if args.len() != 1 {
                return Err(format!(
                    "1D lookup table 'table.{}' expects 1 argument, got {}",
                    bare_name, args.len()
                ));
            }
            Ok(OptimizedExpressionNode::Lookup1D {
                table: t.clone(),
                arg: Box::new(args.remove(0)),
            })
        }
        LookupTable::TwoD(t) => {
            if args.len() != 2 {
                return Err(format!(
                    "2D lookup table 'table.{}' expects 2 arguments (column key, row key), got {}",
                    bare_name, args.len()
                ));
            }
            let row_key = args.pop().unwrap();
            let col_key = args.pop().unwrap();
            let (table, col_key, row_key) = (t.clone(), Box::new(col_key), Box::new(row_key));
            Ok(if t.is_bilinear() {
                OptimizedExpressionNode::Lookup2DBilinear { table, col_key, row_key }
            } else {
                OptimizedExpressionNode::Lookup2D { table, col_key, row_key }
            })
        }
    }
}


#[cfg(test)]
mod size_tests {
    /// Cache-pressure guard: OptimizedExpressionNode is the tree node of
    /// every lowered expression - its size sets the allocation size of every
    /// Box'd child of every expression in every model. Growing it past 32
    /// bytes caused a measured 7-15% simulation regression (July 2026); a
    /// new variant needing more than 24 bytes of payload must Box its data
    /// (see MovingWindow/WindowSlots).
    #[test]
    fn optimized_expression_node_stays_32_bytes() {
        assert!(std::mem::size_of::<super::OptimizedExpressionNode>() <= 32,
            "OptimizedExpressionNode grew past 32 bytes ({}). Box the new variant's payload.",
            std::mem::size_of::<super::OptimizedExpressionNode>());
    }

    /// A program's statements sit in one array, so OptStmt is its stride.
    /// Cond, the largest variant, keeps its sides as boxed slices for this
    /// reason. StatefulNode is the stride of every advance list.
    #[test]
    fn opt_stmt_and_stateful_node_keep_their_sizes() {
        assert!(std::mem::size_of::<super::OptStmt>() <= 88,
            "OptStmt grew past 88 bytes ({}). Box or slim the largest variant.",
            std::mem::size_of::<super::OptStmt>());
        assert!(std::mem::size_of::<super::StatefulNode>() <= 80,
            "StatefulNode grew past 80 bytes ({}). Box or slim the largest variant.",
            std::mem::size_of::<super::StatefulNode>());
    }

    /// Every node input holds a DynamicInput inline, so its size is pinned
    /// too. Program, the largest variant, stores its lists as boxed slices
    /// for this reason.
    #[test]
    fn dynamic_input_stays_128_bytes() {
        assert!(std::mem::size_of::<super::DynamicInput>() <= 128,
            "DynamicInput grew past 128 bytes ({}). Box or slim the largest variant.",
            std::mem::size_of::<super::DynamicInput>());
    }
}
