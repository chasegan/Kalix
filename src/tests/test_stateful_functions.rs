/// Tests for the stateful expression functions: the fixed-window `moving_*`
/// family and the event-windowed `*_since` family
/// (structured_expressions_design.md §5-§7).
///
/// These functions carry O(1) per-step state in `DataCache.expr_state`,
/// advanced exactly once per step at the owning input's first `get_value`
/// (guarded), unconditionally — including inside untaken `if` branches. The
/// tests drive a DataCache over a known series by writing the whole series up
/// front and stepping `set_current_step` sequentially; every `get_value` at a
/// fresh step advances state once.
///
/// Sections mirror the test plan:
///   A. moving_* semantics (hand-computed, warm-up + steady state).
///   B. *_since semantics (reset-then-accumulate, implicit run-start reset),
///      then latch (sample-and-hold).
///   C. Machinery invariants (guard, untaken-branch advance, variant
///      selection, load errors, independence, program-local interleave).
///   D. End-to-end via a full model (mirrors test_programs.rs).

use crate::model_inputs::DynamicInput;
use crate::data_management::data_cache::DataCache;
use crate::timeseries::Timeseries;
use crate::tid::utils::wrap_to_u64;
use crate::io::ini_model_io::IniModelIO;

/// 2020-01-01 00:00:00 UTC (wrapped), the start used by every cache here.
fn start_ts() -> u64 {
    wrap_to_u64(1577836800)
}

/// A cache initialised for daily stepping, positioned at step 0. No series.
fn base_cache() -> DataCache {
    let mut dc = DataCache::new();
    let ts0 = start_ts();
    dc.initialize(ts0);
    dc.set_start_and_stepsize(ts0, 86400);
    dc.set_current_step(0);
    dc
}

/// Add a daily series with the given values, returning its cache index.
fn add_series(dc: &mut DataCache, name: &str, values: &[f64], critical: bool) -> usize {
    let idx = dc.get_or_add_new_series(name, critical);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_ts();
    for &v in values {
        ts.push_value(v);
    }
    dc.set_series(idx, ts);
    idx
}

/// A cache holding a single series "data.x" with the given values, at step 0.
fn cache_with_x(values: &[f64]) -> DataCache {
    let mut dc = base_cache();
    add_series(&mut dc, "data.x", values, true);
    dc
}

/// Drive an input over `n_steps` sequential steps (one `get_value` per step),
/// returning the value read at each step.
fn run_steps(input: &DynamicInput, dc: &mut DataCache, n_steps: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(n_steps);
    for k in 0..n_steps {
        dc.set_current_step(k);
        out.push(input.get_value(dc));
    }
    out
}

/// Compare a produced series against a hand-computed one, treating a NaN in
/// `expected` as "must be NaN here".
fn assert_series(actual: &[f64], expected: &[f64], label: &str) {
    assert_eq!(actual.len(), expected.len(), "{}: length mismatch", label);
    for (i, (&a, &e)) in actual.iter().zip(expected).enumerate() {
        if e.is_nan() {
            assert!(a.is_nan(), "{} step {}: expected NaN, got {}", label, i, a);
        } else {
            assert!((a - e).abs() < 1e-9,
                "{} step {}: expected {}, got {}", label, i, e, a);
        }
    }
}

// ============================================================================
// A. moving_* semantics
// ============================================================================

/// A1. moving_sum(x, 3, 0): default-filled warm-up, then steady state. The
/// window is pre-filled with the element default (0), so the sum is defined
/// from step 0 and grows as real values displace the defaults.
#[test]
fn test_moving_sum_warmup_and_steady() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    let input = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None)
        .expect("moving_sum should parse");
    assert!(matches!(input, DynamicInput::StatefulFunction { .. }),
        "moving_sum(...) should be a StatefulFunction, got {:?}", input);
    let got = run_steps(&input, &mut dc, 8);
    // warm-up: 1, 1+2, then full 3-windows: [1,2,3],[2,3,4],[3,4,5],...
    assert_series(&got, &[1.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0], "moving_sum");
}

/// A2. moving_mean equals moving_sum / n at every step (same series, n=3).
#[test]
fn test_moving_mean_matches_sum_over_n() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let mut dc = cache_with_x(&values);
    let sum = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();
    let mean = DynamicInput::from_string("moving_mean(data.x, 3, 0)", &mut dc, true, None).unwrap();
    for k in 0..values.len() {
        dc.set_current_step(k);
        let s = sum.get_value(&mut dc);
        let m = mean.get_value(&mut dc);
        assert!((m - s / 3.0).abs() < 1e-12,
            "step {}: mean {} should equal sum {} / 3", k, m, s);
    }
}

/// A3. moving_min / moving_max over NON-monotonic data with n=3, exercising
/// deque expiry and domination. Defaults are chosen to also be visible during
/// warm-up (min default 0 wins steps 0-1; max default 100 wins steps 0-1),
/// then expire after step n-2 = 1.
#[test]
fn test_moving_min_max_nonmonotonic() {
    let values = [5.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0];

    let mut dc = cache_with_x(&values);
    let min = DynamicInput::from_string("moving_min(data.x, 3, 0)", &mut dc, true, None).unwrap();
    let got_min = run_steps(&min, &mut dc, 8);
    // step0 {0,0,5}=0; step1 {0,5,1}=0; then defaults expire:
    // {5,1,4}=1,{1,4,1}=1,{4,1,5}=1,{1,5,9}=1,{5,9,2}=2,{9,2,6}=2
    assert_series(&got_min, &[0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0], "moving_min");

    let mut dc = cache_with_x(&values);
    let max = DynamicInput::from_string("moving_max(data.x, 3, 100)", &mut dc, true, None).unwrap();
    let got_max = run_steps(&max, &mut dc, 8);
    // step0 {100,100,5}=100; step1 {100,5,1}=100; then defaults expire:
    // {5,1,4}=5,{1,4,1}=4,{4,1,5}=5,{1,5,9}=9,{5,9,2}=9,{9,2,6}=9
    assert_series(&got_max, &[100.0, 100.0, 5.0, 4.0, 5.0, 9.0, 9.0, 9.0], "moving_max");
}

/// A4. n=1 window: moving_sum(x, 1, 42) equals x at every step from step 0 —
/// a one-step window never contains a warm-up default.
#[test]
fn test_moving_sum_window_one_is_identity() {
    let values = [3.0, 7.0, -2.0, 0.0, 5.0];
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum(data.x, 1, 42)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, values.len());
    assert_series(&got, &values, "moving_sum n=1");
}

/// A5. A single NaN poisons moving_sum for exactly n=3 steps, then the sum
/// recovers (recompute-on-evict). moving_min SKIPS NaN — a NaN step leaves the
/// running minimum unchanged (the NaN was not the minimum).
#[test]
fn test_moving_nan_transient() {
    // moving_sum: NaN at step 2 is in the 3-window for steps 2,3,4, then leaves.
    let sum_values = [1.0, 2.0, f64::NAN, 4.0, 5.0, 6.0, 7.0, 8.0];
    let mut dc = cache_with_x(&sum_values);
    let sum = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();
    let got_sum = run_steps(&sum, &mut dc, 8);
    // steps 2,3,4 NaN; step5 recomputes to [4,5,6]=15; then [5,6,7],[6,7,8].
    assert_series(&got_sum,
        &[1.0, 3.0, f64::NAN, f64::NAN, f64::NAN, 15.0, 18.0, 21.0], "moving_sum NaN");

    // moving_min: NaN at step 3 is skipped; the minimum stays what it was.
    let min_values = [5.0, 1.0, 4.0, f64::NAN, 2.0, 6.0, 7.0, 8.0];
    let mut dc = cache_with_x(&min_values);
    let min = DynamicInput::from_string("moving_min(data.x, 3, 1000)", &mut dc, true, None).unwrap();
    let got_min = run_steps(&min, &mut dc, 8);
    // step3 NaN skipped -> min unchanged (1); windows otherwise skip the NaN.
    assert_series(&got_min, &[5.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 6.0], "moving_min NaN");
}

/// A5b. An infinity is in the sum for exactly n steps, as a NaN is. While
/// it is in the window the sum is that infinity. On the step it leaves, the
/// sum is the sum of the finite values that remain. `inf - inf` is NaN, so
/// the sum cannot be kept by subtracting the infinity that leaves.
#[test]
fn test_moving_sum_infinity_transient() {
    for inf in [f64::INFINITY, f64::NEG_INFINITY] {
        let mut values = [1.0; 12];
        values[1] = inf;
        // The infinity enters at step 1 and is in the 5-window for steps 1-5.
        // From step 6 the window holds five 1s.
        let mut dc = cache_with_x(&values);
        let sum = DynamicInput::from_string("moving_sum(data.x, 5, 0)", &mut dc, true, None).unwrap();
        let got = run_steps(&sum, &mut dc, 12);
        let expected = [1.0, inf, inf, inf, inf, inf, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0];
        assert_eq!(got, expected, "moving_sum with {}", inf);

        let mut dc = cache_with_x(&values);
        let mean = DynamicInput::from_string("moving_mean(data.x, 5, 0)", &mut dc, true, None).unwrap();
        let got = run_steps(&mean, &mut dc, 12);
        let expected = [0.2, inf, inf, inf, inf, inf, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        assert_eq!(got, expected, "moving_mean with {}", inf);
    }
}

/// A6. Element-default warm-up: moving_max(x, 5, 100) reads 100 while a
/// pre-filled default is still in the window AND dominates the real values.
/// With all real values below 100, the default stops winning the instant it
/// leaves the window — exactly step 4 (the newest default, entered at step -1,
/// expires after step n-2 = 3).
#[test]
fn test_moving_max_default_warmup_pins_expiry_step() {
    let values = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0];
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_max(data.x, 5, 100)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 8);
    // 100 wins steps 0-3; at step 4 the last default has expired, so the max is
    // the max of the last 5 real values: [10..50]=50, then 60, 70, 80.
    assert_series(&got, &[100.0, 100.0, 100.0, 100.0, 50.0, 60.0, 70.0, 80.0],
        "moving_max default warm-up");
    assert_eq!(got[3], 100.0, "step 3 must still read the default");
    assert_ne!(got[4], 100.0, "step 4 is where the default stops winning");
}

// ============================================================================
// B. *_since semantics
// ============================================================================

/// B7. sum_since(x, reset): reset-then-accumulate. The reset step's own x is
/// included in the fresh total, and the step before the reset holds the full
/// accumulated sum.
#[test]
fn test_sum_since_reset_then_accumulate() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    // Reset fires at step 3.
    let input = DynamicInput::from_string("sum_since(data.x, sim.step == 3)", &mut dc, true, None)
        .expect("sum_since should parse");
    assert!(matches!(input, DynamicInput::StatefulFunction { .. }),
        "sum_since(...) should be a StatefulFunction");
    let got = run_steps(&input, &mut dc, 6);
    // steps 0-2 accumulate 1,3,6; step 3 resets and counts its own 4;
    // then 4+5=9, 9+6=15.
    assert_series(&got, &[1.0, 3.0, 6.0, 4.0, 9.0, 15.0], "sum_since");
    assert_eq!(got[2], 6.0, "the step before reset holds the accumulated total");
    assert_eq!(got[3], 4.0, "the reset step includes its own x");
}

/// B8. steps_since(reset): 0 at step 0 (implicit run-start reset), increments
/// each step, and returns to 0 on the explicit reset step.
#[test]
fn test_steps_since_counts_and_resets() {
    let mut dc = cache_with_x(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let input = DynamicInput::from_string("steps_since(sim.step == 3)", &mut dc, true, None)
        .expect("steps_since should parse");
    let got = run_steps(&input, &mut dc, 6);
    assert_series(&got, &[0.0, 1.0, 2.0, 0.0, 1.0, 2.0], "steps_since");
    assert_eq!(got[0], 0.0, "steps_since reads 0 at step 0");
    assert_eq!(got[3], 0.0, "steps_since reads 0 on its reset step");
}

/// B9. count_since(cond, reset): counts the steps on which cond held since the
/// last reset, INCLUDING the reset step's own cond. Reset fires at step 4,
/// where cond (x > 3) is true, so the fresh count starts at 1.
#[test]
fn test_count_since_includes_reset_step_cond() {
    // cond = x > 3 -> [T, F, T, F, T, T]
    let mut dc = cache_with_x(&[5.0, 1.0, 4.0, 2.0, 6.0, 7.0]);
    let input = DynamicInput::from_string(
        "count_since(data.x > 3, sim.step == 4)", &mut dc, true, None)
        .expect("count_since should parse");
    let got = run_steps(&input, &mut dc, 6);
    // 1,1,2,2 then reset at step4 with its own true cond -> 1, then 2.
    assert_series(&got, &[1.0, 1.0, 2.0, 2.0, 1.0, 2.0], "count_since");
    assert_eq!(got[4], 1.0, "the reset step's own true cond is counted");
}

/// B10. min_since / max_since bootstrap from the first value (the run-start NaN
/// init is never visible), track since the reset, and re-bootstrap on reset.
#[test]
fn test_min_max_since_bootstrap_and_rebootstrap() {
    let values = [5.0, 3.0, 8.0, 2.0, 9.0, 1.0];

    let mut dc = cache_with_x(&values);
    let min = DynamicInput::from_string("min_since(data.x, sim.step == 3)", &mut dc, true, None).unwrap();
    let got_min = run_steps(&min, &mut dc, 6);
    // min(5), min(5,3)=3, min(3,8)=3, reset->2, min(2,9)=2, min(2,1)=1
    assert_series(&got_min, &[5.0, 3.0, 3.0, 2.0, 2.0, 1.0], "min_since");
    assert_eq!(got_min[0], 5.0, "min_since bootstraps to the first value, not NaN");

    let mut dc = cache_with_x(&values);
    let max = DynamicInput::from_string("max_since(data.x, sim.step == 3)", &mut dc, true, None).unwrap();
    let got_max = run_steps(&max, &mut dc, 6);
    // max(5), max(5,3)=5, max(5,8)=8, reset->2, max(2,9)=9, max(9,1)=9
    assert_series(&got_max, &[5.0, 5.0, 8.0, 2.0, 9.0, 9.0], "max_since");
    assert_eq!(got_max[0], 5.0, "max_since bootstraps to the first value, not NaN");
}

// ============================================================================
// B'. latch (sample-and-hold)
// ============================================================================

/// B10a. latch(x, condition, init): samples x on every truthy step and holds
/// it otherwise. Sample-then-read, as *_since is reset-then-accumulate — the
/// sampling step reads the NEW value, not the held one.
#[test]
fn test_latch_samples_and_holds() {
    let mut dc = cache_with_x(&[5.0, 3.0, 8.0, 2.0, 9.0, 1.0]);
    let input = DynamicInput::from_string(
        "latch(data.x, sim.step == 1 || sim.step == 4, 0)", &mut dc, true, None)
        .expect("latch should parse");
    assert!(matches!(input, DynamicInput::StatefulFunction { .. }),
        "latch(...) should be a StatefulFunction, got {:?}", input);
    let got = run_steps(&input, &mut dc, 6);
    // step0: never fired -> init 0; step1: samples 3 (read on the sampling
    // step); steps 2-3 hold 3; step4: samples 9; step5 holds 9.
    assert_series(&got, &[0.0, 3.0, 3.0, 3.0, 9.0, 9.0], "latch");
    assert_eq!(got[1], 3.0, "the sampling step reads the new value");
    assert_eq!(got[2], 3.0, "the held value survives a non-sampling step");
}

/// B10b. Before the condition has ever fired the latch reads the caller's
/// init. The run start is deliberately NOT an implicit sample (contrast the
/// *_since family, design §6): the pre-first-fire value is the modeller's to
/// state, as a moving window's element default is. A condition that never
/// fires holds the init for the whole run.
#[test]
fn test_latch_init_before_first_fire() {
    let mut dc = cache_with_x(&[5.0, 3.0, 8.0, 2.0]);
    let input = DynamicInput::from_string("latch(data.x, sim.step == 2, -1)", &mut dc, true, None)
        .unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[-1.0, -1.0, 8.0, 8.0], "latch init");

    let mut dc = cache_with_x(&[5.0, 3.0, 8.0, 2.0]);
    let never = DynamicInput::from_string("latch(data.x, 0, 42)", &mut dc, true, None).unwrap();
    let got = run_steps(&never, &mut dc, 4);
    assert_series(&got, &[42.0, 42.0, 42.0, 42.0], "latch never fired");
}

/// B10c. The documented escape hatch for "seed the hold from the data":
/// widening the condition with `|| sim.step == 0` forces a sample on the
/// first step of the run, making the init unobservable. This is how a model
/// whose run starts mid-water-year avoids holding a stale opening value.
#[test]
fn test_latch_run_start_sample_idiom() {
    let mut dc = cache_with_x(&[5.0, 3.0, 8.0, 2.0]);
    let input = DynamicInput::from_string(
        "latch(data.x, sim.step == 2 || sim.step == 0, -999)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[5.0, 5.0, 8.0, 8.0], "latch seeded at run start");
    assert_ne!(got[0], -999.0,
        "the step-0 sample must land before the first read, hiding the init");
}

/// B10d. Truthiness is the language's everywhere: any non-zero condition
/// samples, including a negative value and NaN (NaN != 0.0, as in if()/&&/||).
#[test]
fn test_latch_condition_truthiness() {
    let mut dc = cache_with_x(&[5.0, 3.0, 8.0]);
    let neg = DynamicInput::from_string("latch(data.x, -1, 0)", &mut dc, true, None).unwrap();
    assert_series(&run_steps(&neg, &mut dc, 3), &[5.0, 3.0, 8.0], "latch negative cond");

    let mut dc = cache_with_x(&[5.0, 3.0, 8.0]);
    let nan = DynamicInput::from_string("latch(data.x, 0.0 / 0.0, 0)", &mut dc, true, None).unwrap();
    assert_series(&run_steps(&nan, &mut dc, 3), &[5.0, 3.0, 8.0], "latch NaN cond");
}

/// B10e. latch sampling is unconditional (design §5): a latch in an untaken
/// `if` branch still samples, so what it holds never depends on which branches
/// past evaluations took. Here the branch is untaken for steps 0-2, yet at
/// step 3 the latch reads the sample taken at step 1 — not the init, and not
/// x(3). See test_fn_inline.rs for the statement-level (OptStmt::Cond) case.
#[test]
fn test_latch_advances_in_untaken_branch() {
    let mut dc = cache_with_x(&[5.0, 3.0, 8.0, 2.0, 9.0]);
    let input = DynamicInput::from_string(
        "if(sim.step >= 3, latch(data.x, sim.step == 1, 0), -1)", &mut dc, true, None)
        .expect("if(...) with a latch branch should parse");
    let got = run_steps(&input, &mut dc, 5);
    assert_series(&got, &[-1.0, -1.0, -1.0, 3.0, 3.0], "latch untaken-branch advance");
    assert_eq!(got[3], 3.0,
        "the latch must hold the step-1 sample taken while its branch was untaken");
}

/// B10f. A held latch does not evaluate its value subtree, but a stateful node
/// nested in that subtree still advances every step — laziness is an
/// evaluation optimisation only, never a change to state (design §5). The
/// inner window is fed x on all six steps even though the latch samples twice.
#[test]
fn test_latch_holds_but_inner_state_still_advances() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let input = DynamicInput::from_string(
        "latch(moving_sum(data.x, 3, 0), sim.step == 1 || sim.step == 4, 0)",
        &mut dc, true, None).expect("latch over moving_sum should lower");
    let got = run_steps(&input, &mut dc, 6);
    // moving_sum(x,3,0) = [1,3,6,9,12,15]. Sampled at step1 (3) and step4 (12);
    // step4 reading 12 proves the window kept advancing while the latch held.
    assert_series(&got, &[0.0, 3.0, 3.0, 3.0, 12.0, 12.0], "latch over moving_sum");
    assert_eq!(got[4], 12.0,
        "the inner window must reflect the full history, not a window frozen at step 1");
}

/// B10g. The `if(condition, x, this[-1,0])` equivalence the docs state, checked
/// against the spelled-out form over the same series. Holds because the latch
/// is the whole value (see the docs' caveat) and the condition is branch-free.
#[test]
fn test_latch_matches_if_previous_value_idiom() {
    let values = [5.0, 3.0, 8.0, 2.0, 9.0, 1.0];
    let cond = "sim.step == 1 || sim.step == 4";

    let mut dc = cache_with_x(&values);
    let latched = DynamicInput::from_string(
        &format!("latch(data.x, {}, 0)", cond), &mut dc, true, None).unwrap();
    let got = run_steps(&latched, &mut dc, values.len());

    // The spelled-out form needs a real series to read [-1, 0] from, so drive
    // it by hand: y(t) = if(cond, x(t), y(t-1)), y(-1) = 0 (the latch init).
    let mut expected = Vec::new();
    let mut prev = 0.0;
    for (k, &x) in values.iter().enumerate() {
        prev = if k == 1 || k == 4 { x } else { prev };
        expected.push(prev);
    }
    assert_series(&got, &expected, "latch vs if(cond, x, this[-1,0])");
}

/// B10h. latch arity is fixed at 3, and the init must be a load-time constant
/// (the arena init template is written at load, like a moving window's
/// element default).
#[test]
fn test_latch_arity_and_init_load_errors() {
    expect_load_err("latch(data.x, sim.new_month)", "expects 3 arguments");
    expect_load_err("latch(data.x, sim.new_month, 0, 1)", "expects 3 arguments");
    expect_load_err("latch(data.x, sim.new_month, data.y)", "must be a constant");
    // A signed literal is a literal (see the moving_* case below).
    let mut dc = cache_with_x(&[5.0]);
    assert!(DynamicInput::from_string("latch(data.x, 0, -1.5)", &mut dc, true, None).is_ok(),
        "a negative init literal should be accepted");
}

// ============================================================================
// C. Machinery invariants
// ============================================================================

/// C11. Guard: two get_value calls at the same step return the identical value
/// and do not double-advance. A twice-per-step run tracks a once-per-step run.
#[test]
fn test_guard_no_double_advance() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let mut dc = cache_with_x(&values);
    let once = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();
    let twice = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();

    let mut once_series = Vec::new();
    for k in 0..values.len() {
        dc.set_current_step(k);
        let a = once.get_value(&mut dc);
        let b1 = twice.get_value(&mut dc);
        let b2 = twice.get_value(&mut dc); // second call, same step
        assert_eq!(b1, b2, "step {}: a second call must not advance state", k);
        assert_eq!(a, b1, "step {}: twice-calling must match a once-called input", k);
        once_series.push(a);
    }
    assert_series(&once_series, &[1.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0], "guarded moving_sum");
}

/// C12. Untaken-branch advance: state advances even when its branch is not
/// taken. `if(sim.step >= 3, moving_sum(data.x, 3, 0), -1)` returns -1 for
/// steps 0-2, but at step 3 the moving_sum reflects the FULL history — proving
/// the window advanced while its branch was untaken.
#[test]
fn test_untaken_branch_still_advances() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let input = DynamicInput::from_string(
        "if(sim.step >= 3, moving_sum(data.x, 3, 0), -1)", &mut dc, true, None)
        .expect("if(...) with a stateful branch should parse");
    assert!(matches!(input, DynamicInput::StatefulFunction { .. }),
        "an expression containing moving_sum should be a StatefulFunction");
    let got = run_steps(&input, &mut dc, 6);
    // steps 0-2 => -1; step 3 window is [2,3,4]=9 (not just [4]=4), proving the
    // untaken advances happened; then [3,4,5]=12, [4,5,6]=15.
    assert_series(&got, &[-1.0, -1.0, -1.0, 9.0, 12.0, 15.0], "untaken-branch advance");
    assert_eq!(got[3], 9.0,
        "state must reflect full history, not a window that started at step 3");
}

/// C12b. The same holds for the else branch, and for the right operand of
/// `||` and `&&`, which evaluation skips when the left operand decides.
/// moving_sum(x, 3, 0) over 1..6 is [1, 3, 6, 9, 12, 15]. It is first read at
/// step 3, where it is 9 only if it advanced on steps 0 to 2.
#[test]
fn test_else_branch_and_short_circuit_operands_still_advance() {
    for (expr, expected) in [
        ("if(sim.step < 3, -1, moving_sum(data.x, 3, 0))", [-1.0, -1.0, -1.0, 9.0, 12.0, 15.0]),
        ("if((sim.step < 3) || (moving_sum(data.x, 3, 0) == 9), 1, 0)", [1.0, 1.0, 1.0, 1.0, 0.0, 0.0]),
        ("if((sim.step >= 3) && (moving_sum(data.x, 3, 0) == 9), 1, 0)", [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
    ] {
        let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let input = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        let got = run_steps(&input, &mut dc, 6);
        assert_series(&got, &expected, expr);
    }
}

/// C13. Variant selection: a stateful call lowers to StatefulFunction; a plain
/// function stays Function (no guard); a block is a Program whether or not it
/// contains a stateful call.
#[test]
fn test_variant_selection() {
    // Stateful call -> StatefulFunction.
    {
        let mut dc = cache_with_x(&[1.0]);
        let input = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();
        assert!(matches!(input, DynamicInput::StatefulFunction { .. }),
            "moving_sum -> StatefulFunction, got {:?}", input);
    }
    // Genuine stateless function -> Function (allocates no arena state).
    {
        let mut dc = cache_with_x(&[9.0]);
        let input = DynamicInput::from_string("sqrt(data.x)", &mut dc, true, None).unwrap();
        assert!(matches!(input, DynamicInput::Function { .. }),
            "sqrt(data.x) -> Function, got {:?}", input);
    }
    // Block containing a stateful call -> Program.
    {
        let mut dc = cache_with_x(&[1.0]);
        let input = DynamicInput::from_string("{ moving_sum(data.x, 2, 0) }", &mut dc, true, None).unwrap();
        assert!(matches!(input, DynamicInput::Program { .. }),
            "block with a stateful call -> Program, got {:?}", input);
    }
    // Plain block -> Program.
    {
        let mut dc = cache_with_x(&[1.0]);
        let input = DynamicInput::from_string("{ data.x }", &mut dc, true, None).unwrap();
        assert!(matches!(input, DynamicInput::Program { .. }),
            "plain block -> Program, got {:?}", input);
    }
}

/// Helper: a stateful call that should fail to load, with a key phrase in the
/// error. Both data.x and data.y exist so a non-constant argument is a genuine
/// data reference, not an unknown name.
fn expect_load_err(body: &str, needle: &str) {
    let mut dc = base_cache();
    add_series(&mut dc, "data.x", &[1.0], true);
    add_series(&mut dc, "data.y", &[1.0], true);
    let result = DynamicInput::from_string(body, &mut dc, true, None);
    match result {
        Ok(_) => panic!("'{}' should fail to load, but it parsed", body),
        Err(e) => assert!(e.contains(needle),
            "'{}' error should contain '{}', got: {}", body, needle, e),
    }
}

/// C14. Load errors: window length must be a constant positive integer;
/// arities are fixed for both families.
#[test]
fn test_load_errors() {
    // Non-constant window length: state cannot be sized at load.
    expect_load_err("moving_sum(data.x, data.y, 0)", "must be a constant");
    // Zero and non-integer window lengths.
    expect_load_err("moving_sum(data.x, 0, 0)", "positive integer");
    expect_load_err("moving_sum(data.x, 2.5, 0)", "positive integer");
    // Wrong arity for moving_* (needs exactly 3).
    expect_load_err("moving_sum(data.x, 3)", "expects 3 arguments");
    expect_load_err("moving_sum(data.x, 3, 0, 1)", "expects 3 arguments");
    // Wrong arity for *_since (needs exactly 2 for the value families).
    expect_load_err("sum_since(data.x)", "expects 2 argument(s)");
    expect_load_err("sum_since(data.x, 0, 1)", "expects 2 argument(s)");
    // steps_since takes exactly 1 argument (the reset).
    expect_load_err("steps_since(0, 1)", "expects 1 argument(s)");
}

/// C15. Two independent StatefulFunction inputs with the same expression do not
/// share state. A second input evaluated only from step 3 onward starts its
/// window cold (no history from the first input's advances).
#[test]
fn test_two_inputs_do_not_share_state() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let mut dc = cache_with_x(&values);
    let a = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();
    let b = DynamicInput::from_string("moving_sum(data.x, 3, 0)", &mut dc, true, None).unwrap();

    let mut a_series = Vec::new();
    let mut b_series = Vec::new();
    for k in 0..values.len() {
        dc.set_current_step(k);
        a_series.push(a.get_value(&mut dc)); // advanced every step
        // b advances only from step 3 — it never saw steps 0-2.
        b_series.push(if k >= 3 { b.get_value(&mut dc) } else { f64::NAN });
    }
    assert_series(&a_series, &[1.0, 3.0, 6.0, 9.0, 12.0, 15.0], "input A");
    // b's first advance is at step 3 with x=4 alone (default-filled window),
    // so b[3]=4, b[4]=[4,5]=9, b[5]=[4,5,6]=15 — independent of A's history.
    assert_eq!(b_series[3], 4.0, "B must start cold: only x=4, not A's history");
    assert_eq!(b_series[4], 9.0, "B window [4,5]");
    assert_eq!(b_series[5], 15.0, "B window [4,5,6]");
    assert_ne!(a_series[3], b_series[3], "A and B must not share window state");
}

/// C16. A stateful call inside a program samples a LOCAL assigned earlier in
/// the same block: `{ y = data.x * 2; moving_sum(y, 2, 0) }`. The interleaved
/// advance samples y AFTER its assignment, so the window sees 2*x each step.
#[test]
fn test_stateful_over_program_local() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    let input = DynamicInput::from_string(
        "{ y = data.x * 2; moving_sum(y, 2, 0) }", &mut dc, true, None)
        .expect("program with a stateful call over a local should parse");
    assert!(matches!(input, DynamicInput::Program { .. }),
        "block form -> Program, got {:?}", input);
    let got = run_steps(&input, &mut dc, 4);
    // y = [2,4,6,8]; moving_sum(y,2,0) = 2, [2,4]=6, [4,6]=10, [6,8]=14
    assert_series(&got, &[2.0, 6.0, 10.0, 14.0], "moving_sum over local");
}

/// C17. A stateful call nested in each argument position of another advances
/// first in the same step, so the outer call samples the inner's value as of
/// this step. Advancing the outer first would sample last step's inner value
/// and shift every series below by one step.
#[test]
fn test_nested_stateful_advances_before_its_parent() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let cases: [(&str, [f64; 6]); 5] = [
        // moving_sum(x,2,0) = [1,3,5,7,9,11]
        ("moving_max(moving_sum(data.x, 2, 0), 2, 0)", [1.0, 3.0, 5.0, 7.0, 9.0, 11.0]),
        ("sum_since(moving_sum(data.x, 2, 0), sim.step == 3)", [1.0, 4.0, 9.0, 7.0, 16.0, 27.0]),
        // reset fires when moving_sum(x,2,0) > 6, i.e. steps 3, 4, 5
        ("steps_since(moving_sum(data.x, 2, 0) > 6)", [0.0, 1.0, 2.0, 0.0, 0.0, 0.0]),
        ("latch(moving_sum(data.x, 2, 0), sim.step == 2, 0)", [0.0, 0.0, 5.0, 5.0, 5.0, 5.0]),
        // condition fires when moving_sum(x,2,0) > 6, sampling x at steps 3-5
        ("latch(data.x, moving_sum(data.x, 2, 0) > 6, 0)", [0.0, 0.0, 0.0, 4.0, 5.0, 6.0]),
    ];
    for (expr, expected) in cases {
        let mut dc = cache_with_x(&values);
        let input = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        let got = run_steps(&input, &mut dc, values.len());
        assert_series(&got, &expected, expr);
    }
}

/// C18. A stateful call buried in stateless operators, inside another
/// stateful call's argument, still advances every step.
#[test]
fn test_stateful_buried_in_stateless_tree_advances() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let input = DynamicInput::from_string(
        "1 + latch(abs(-moving_sum(data.x, 3, 0)) * 2, sim.step == 1 || sim.step == 4, 0)",
        &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 6);
    // moving_sum(x,3,0) = [1,3,6,9,12,15]; sampled x2 at steps 1 and 4.
    assert_series(&got, &[1.0, 7.0, 7.0, 7.0, 25.0, 25.0], "buried latch");
}

/// C18b. A single-slot call under an operator is not a bare call: its value
/// goes through the operator, not straight from the slot.
/// steps_since(sim.step == 2) is [0, 1, 0, 1, 2, 3].
#[test]
fn test_single_slot_call_under_an_operator_is_evaluated() {
    let mut dc = cache_with_x(&[0.0; 6]);
    let input = DynamicInput::from_string("-steps_since(sim.step == 2)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 6);
    assert_series(&got, &[0.0, -1.0, 0.0, -1.0, -2.0, -3.0], "negated steps_since");
}

/// C19. Program interleave: a stateful call samples a local as assigned
/// above it, not as reassigned below it.
#[test]
fn test_stateful_samples_local_before_later_reassignment() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    let input = DynamicInput::from_string(
        "{ y = data.x; s = moving_sum(y, 2, 0); y = 100; s + y }", &mut dc, true, None)
        .unwrap();
    let got = run_steps(&input, &mut dc, 4);
    // s = moving_sum(x,2,0) = [1,3,5,7]; result s + 100.
    assert_series(&got, &[101.0, 103.0, 105.0, 107.0], "interleaved local");
}

/// C20. Guard on a bare single-slot call (read straight from its slot): a
/// second get_value in the same step returns the same value and does not
/// advance again.
#[test]
fn test_guard_no_double_advance_bare_slot() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0];
    for expr in ["sum_since(data.x, sim.step == 3)", "steps_since(0)",
                 "latch(data.x, sim.step >= 2, 0)"] {
        let mut dc = cache_with_x(&values);
        let once = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        let twice = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        for k in 0..values.len() {
            dc.set_current_step(k);
            let a = once.get_value(&mut dc);
            let b1 = twice.get_value(&mut dc);
            let b2 = twice.get_value(&mut dc);
            assert_eq!(b1, b2, "{} step {}: a second call must not advance state", expr, k);
            assert_eq!(a, b1, "{} step {}: twice-calling must match once-calling", expr, k);
        }
    }
}

/// C21. Step-0 read validation covers a stateful call's inputs even when
/// evaluation never reads them: a held latch's value is never evaluated,
/// yet a reference with no value must still fail on the first step.
#[test]
#[should_panic(expected = "has no value yet")]
fn test_step0_validation_covers_held_latch_value() {
    let mut dc = cache_with_x(&[1.0, 2.0]);
    add_series(&mut dc, "data.empty", &[], true);
    let input = DynamicInput::from_string("latch(data.empty, 0, 5)", &mut dc, true, None).unwrap();
    run_steps(&input, &mut dc, 1);
}

/// C22. Program guard: a program read twice in one step (order phase then
/// flow phase, say) advances its stateful calls once.
#[test]
fn test_program_guard_no_double_advance() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    let input = DynamicInput::from_string("{ a = steps_since(0); a }", &mut dc, true, None).unwrap();
    for k in 0..4 {
        dc.set_current_step(k);
        let first = input.get_value(&mut dc);
        let second = input.get_value(&mut dc);
        assert_eq!(first, k as f64, "step {}: one advance per step", k);
        assert_eq!(second, first, "step {}: a second read must not advance", k);
    }
}

/// C23. Each statement advances only its own stateful calls: a call in the
/// first statement must not also advance with the statements after it.
#[test]
fn test_program_statement_advances_only_its_own_calls() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    let input = DynamicInput::from_string(
        "{ a = steps_since(0); b = data.x; c = b; a + 0 * c }", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[0.0, 1.0, 2.0, 3.0], "steps_since in first statement");
}

/// C24. A stateful call inside an assert advances exactly once per step:
/// steps_since(0) must equal x - 1 (x = 1, 2, 3, 4), so a stalled or doubled
/// count fails the assert. The statement after it exposes a leak of the
/// assert's calls into later statements.
#[test]
fn test_stateful_call_in_assert_advances() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    let input = DynamicInput::from_string(
        "{ assert(steps_since(0) == data.x - 1); b = data.x; b }", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[1.0, 2.0, 3.0, 4.0], "assert over steps_since");
}

/// C24b. On an untaken inlined-if side, which runs silently, an assert's
/// stateful calls still advance though the assert does not fire. Steps 0-1
/// are untaken (x <= 2); at step 2 the count must already be 2.
#[test]
fn test_stateful_call_in_untaken_assert_still_advances() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    dc.fns.parse_and_insert("g(a)", "{ assert(steps_since(0) == a - 1); a * 10 }").unwrap();
    let input = DynamicInput::from_string(
        "{ r = if(data.x > 2, fn.g(data.x), 0); r }", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[0.0, 0.0, 30.0, 40.0], "assert in untaken side");
}

/// C25. A stateful call in the condition of an inlined `if` (an OptStmt::Cond)
/// advances once per step: not stalled, and not again with the statement
/// after it (here the assignment to `a`). steps_since(0) < 2 holds on steps
/// 0 and 1 only.
#[test]
fn test_stateful_call_in_inlined_if_condition_advances_once() {
    let mut dc = cache_with_x(&[1.0, 2.0, 3.0, 4.0]);
    dc.fns.parse_and_insert("tenfold(a)", "a * 10").unwrap();
    let input = DynamicInput::from_string(
        "{ a = if(steps_since(0) < 2, fn.tenfold(data.x), 0); a }", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, 4);
    assert_series(&got, &[10.0, 20.0, 0.0, 0.0], "steps_since in inlined if condition");
}

/// Helper for C26: a cache with data.x and an empty data.empty, lowering
/// `expr` (with fn.tenfold available) and running one step, which must fail
/// step-0 validation.
fn run_one_step_with_empty_series(expr: &str) {
    let mut dc = cache_with_x(&[1.0, 2.0]);
    add_series(&mut dc, "data.empty", &[], true);
    dc.fns.parse_and_insert("tenfold(a)", "a * 10").unwrap();
    let input = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
    run_steps(&input, &mut dc, 1);
}

/// C26. Step-0 validation covers stateful inputs that evaluation never reads
/// (a held latch's value, an untaken branch of a reset) in every owner:
/// program statement, program result, inlined-if condition, and a *_since
/// reset.
#[test]
#[should_panic(expected = "has no value yet")]
fn test_step0_validation_covers_program_statement() {
    run_one_step_with_empty_series("{ s = latch(data.empty, 0, 5); s }");
}

#[test]
#[should_panic(expected = "has no value yet")]
fn test_step0_validation_covers_program_result() {
    run_one_step_with_empty_series("{ latch(data.empty, 0, 5) }");
}

#[test]
#[should_panic(expected = "has no value yet")]
fn test_step0_validation_covers_inlined_if_condition() {
    run_one_step_with_empty_series(
        "{ a = if(latch(data.empty, 0, 1) > 0, fn.tenfold(data.x), 0); a }");
}

#[test]
#[should_panic(expected = "has no value yet")]
fn test_step0_validation_covers_since_reset() {
    run_one_step_with_empty_series("sum_since(1, if(sim.step > 100, data.empty, 0))");
}

/// C26b. The same for a statement on an untaken inlined-if side, and for
/// every other input of a stateful call: a *_since value, a latch
/// condition, a moving window's value.
#[test]
fn test_step0_validation_covers_cond_sides_and_every_stateful_input() {
    let untaken = "if(sim.step > 100, data.empty, 0)";
    let cases = [
        "{ r = if(data.x > 100, fn.held_empty(data.x), 0); r }".to_string(),
        // `||` puts the right operand's statements on the else side.
        "{ r = (data.x > 100) || (fn.held_empty(data.x) > 0); r }".to_string(),
        format!("sum_since({}, 0)", untaken),
        format!("latch(1, {}, 5)", untaken),
        format!("moving_sum({}, 2, 0)", untaken),
    ];
    for expr in &cases {
        let result = std::panic::catch_unwind(|| {
            let mut dc = cache_with_x(&[1.0, 2.0]);
            add_series(&mut dc, "data.empty", &[], true);
            dc.fns.parse_and_insert("held_empty(a)", "{ b = latch(data.empty, 0, 5); a + b }").unwrap();
            let input = DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
            run_steps(&input, &mut dc, 1);
        });
        let err = result.expect_err(&format!("{}: step-0 validation must fail", expr));
        let msg = err.downcast_ref::<String>().cloned()
            .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        assert!(msg.contains("has no value yet"), "{}: unexpected panic: {}", expr, msg);
    }
}

/// C27. A calendar window anywhere in a program turns on the calendar flags:
/// in a statement, in an inlined-if condition, and on either inlined side.
/// Without them the window never sees a month boundary after step 0.
#[test]
fn test_calendar_window_in_program_sets_calendar_flags() {
    for expr in ["{ s = moving_sum_months(data.x, 1); s }",
                 "{ a = if(moving_sum_months(data.x, 1) > 0, fn.tenfold(data.x), 0); a }",
                 "{ r = if(data.x > 100, fn.monthly(data.x), 0); r }",
                 "{ r = (data.x > 100) || (fn.monthly(data.x) > 0); r }"] {
        let mut dc = cache_with_x(&[1.0, 2.0]);
        dc.fns.parse_and_insert("tenfold(a)", "a * 10").unwrap();
        dc.fns.parse_and_insert("monthly(a)", "{ s = moving_sum_months(a, 1); s }").unwrap();
        assert!(!dc.needs_calendar_flags, "{}: flags start off", expr);
        DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        assert!(dc.needs_calendar_flags, "{}: must turn the calendar flags on", expr);
    }
}

/// C28. A calendar flag read by any input of a stateful call turns on the
/// calendar flags: a latch's condition and value, a `*_since` reset and
/// value, and a window's value. Without them `sim.new_month` is never true,
/// so `latch(x, sim.new_month, 0)` would never sample and would read its
/// init for the whole run.
#[test]
fn test_calendar_flag_in_a_stateful_input_sets_calendar_flags() {
    for expr in ["latch(data.x, sim.new_month, 0)",
                 "latch(sim.new_month, data.x, 0)",
                 "sum_since(data.x, sim.new_month)",
                 "sum_since(sim.new_month, data.x)",
                 "steps_since(sim.new_month)",
                 "moving_sum(sim.new_month, 3, 0)",
                 "moving_max(sim.new_month, 3, 0)"] {
        let mut dc = cache_with_x(&[1.0, 2.0]);
        assert!(!dc.needs_calendar_flags, "{}: flags start off", expr);
        DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        assert!(dc.needs_calendar_flags, "{}: must turn the calendar flags on", expr);
    }
}

/// The calendar flags are decided on the folded tree: a flag read only in a
/// branch folding removes leaves them off, written out or inlined from a
/// function. A written block is not folded, so it keeps them on.
#[test]
fn test_calendar_flag_in_a_folded_away_branch_leaves_flags_off() {
    let lower = |expr: &str| {
        let mut dc = cache_with_x(&[3.0]);
        dc.fns.parse_and_insert("dead()", "if(0, sim.new_month, data.x)").unwrap();
        dc.fns.parse_and_insert("live()", "if(data.x, sim.new_month, 0)").unwrap();
        DynamicInput::from_string(expr, &mut dc, true, None).unwrap();
        dc.needs_calendar_flags
    };
    for expr in ["if(0, sim.new_month, data.x)", "fn.dead()"] {
        assert!(!lower(expr), "{}", expr);
    }
    for expr in ["if(data.x, sim.new_month, 0)", "fn.live()", "{ if(0, sim.new_month, data.x) }"] {
        assert!(lower(expr), "{}", expr);
    }
}

// ============================================================================
// D. End-to-end via a full model (mirrors test_programs.rs).
// ============================================================================

/// The end-to-end model for tests D17/D18. `up` is an inflow node producing a
/// constant dsflow of 10; `calc` sits downstream and its inflow accumulates
/// `sum_since(node.up.dsflow, sim.new_month)`. Because calc's upstream flow is
/// up's dsflow (10), the recorded node.calc.dsflow is 10 + the running sum.
///
/// Run spans a month boundary: 2020-01-30 .. 2020-02-02.
///   step0 Jan30: new_month(step0)  -> reset, sum = 10
///   step1 Jan31: same month        -> sum = 20
///   step2 Feb01: month changed     -> reset, sum = 10
///   step3 Feb02: same month        -> sum = 20
/// node.calc.dsflow = usflow(10) + sum = [20, 30, 20, 30].
fn month_boundary_model() -> crate::model::Model {
    let ini = "\
[kalix]
start = 2020-01-30
end = 2020-02-02

[node.up]
loc = 0, 0
type = inflow
inflow = 10
ds_1 = calc

[node.calc]
loc = 0, 10
type = inflow
inflow = sum_since(node.up.dsflow, sim.new_month)
ds_1 = sink

[node.sink]
loc = 0, 20
type = blackhole

[outputs]
node.up.dsflow
node.calc.dsflow
";
    IniModelIO::read_model_string(ini)
        .expect("month-boundary model should parse")
}

/// D17. sum_since across a month boundary, hand-computed.
#[test]
fn test_model_sum_since_month_boundary() {
    let mut model = month_boundary_model();
    model.configure().expect("configuration should succeed");
    model.run().expect("run should succeed");

    let up_idx = model.data_cache.get_existing_series_idx("node.up.dsflow")
        .expect("node.up.dsflow should exist");
    let up = &model.data_cache.series(up_idx).values;
    assert_series(up, &[10.0, 10.0, 10.0, 10.0], "node.up.dsflow");

    let calc_idx = model.data_cache.get_existing_series_idx("node.calc.dsflow")
        .expect("node.calc.dsflow should exist");
    let calc = &model.data_cache.series(calc_idx).values;
    // usflow(10) + sum_since = 10 + [10,20,10,20].
    assert_series(calc, &[20.0, 30.0, 20.0, 30.0], "node.calc.dsflow");
}

/// D18. The same model run twice gives identical outputs — expression state is
/// reset and the advance guards re-armed at the start of every run.
#[test]
fn test_model_run_twice_identical() {
    let mut model = month_boundary_model();
    model.configure().expect("configuration should succeed");

    model.run().expect("first run should succeed");
    let idx = model.data_cache.get_existing_series_idx("node.calc.dsflow").unwrap();
    let first: Vec<f64> = model.data_cache.series(idx).values.clone();

    model.run().expect("second run should succeed");
    let idx2 = model.data_cache.get_existing_series_idx("node.calc.dsflow").unwrap();
    let second: Vec<f64> = model.data_cache.series(idx2).values.clone();

    assert_eq!(first, second, "two runs must produce identical stateful outputs");
    assert_eq!(first, vec![20.0, 30.0, 20.0, 30.0], "hand-computed sanity check");
}

/// D19. latch end-to-end in a model, and identical across two runs — the
/// caller-supplied init is written by the arena init template, so it has to be
/// re-applied when a run restarts (latch is the only stateful builtin whose
/// warm-up value comes straight from the model file).
///
/// Run spans 2020-01-30 .. 2020-02-02, latching sim.day when sim.day == 1:
///   step0 Jan30: not 1 -> init -1;  step1 Jan31: hold -1
///   step2 Feb01: fires -> sample 1; step3 Feb02: hold 1
/// node.calc.inflow records the latch as it was given = [-1, -1, 1, 1]. (The
/// node adds no water for a negative inflow, so dsflow is not the place to
/// read it.)
#[test]
fn test_model_latch_init_and_rerun() {
    let ini = "\
[kalix]
start = 2020-01-30
end = 2020-02-02

[node.up]
loc = 0, 0
type = inflow
inflow = 10
ds_1 = calc

[node.calc]
loc = 0, 10
type = inflow
inflow = latch(sim.day, sim.day == 1, -1)
ds_1 = sink

[node.sink]
loc = 0, 20
type = blackhole

[outputs]
node.calc.inflow
";
    let mut model = IniModelIO::read_model_string(ini).expect("latch model should parse");
    model.configure().expect("configuration should succeed");

    model.run().expect("first run should succeed");
    let idx = model.data_cache.get_existing_series_idx("node.calc.inflow").unwrap();
    let first: Vec<f64> = model.data_cache.series(idx).values.clone();
    assert_series(&first, &[-1.0, -1.0, 1.0, 1.0], "node.calc.inflow");

    model.run().expect("second run should succeed");
    let idx2 = model.data_cache.get_existing_series_idx("node.calc.inflow").unwrap();
    let second: Vec<f64> = model.data_cache.series(idx2).values.clone();
    assert_eq!(first, second,
        "the second run must re-apply the -1 init, not carry the held sample over");
}

/// A signed literal is a literal: unary +/- over a numeric constant folds at
/// parse, so a negative moving_* element default is accepted (caught by the
/// July 2026 IDE-lockstep review verification — previously `-1` lowered as a
/// UnaryOp and was rejected by the literal-only rule).
#[test]
fn test_moving_default_accepts_signed_literal() {
    let mut dc = DataCache::new();
    dc.get_or_add_new_series("data.x", true);
    for expr in ["moving_min(data.x, 3, -1)", "moving_max(data.x, 3, +2.5)", "moving_sum(data.x, 3, -0.5)"] {
        assert!(DynamicInput::from_string(expr, &mut dc, false, None).is_ok(),
            "'{}' should lower (signed literal default)", expr);
    }
    // The window length must still be a positive integer: a negative literal
    // is a literal, but not a valid window.
    assert!(DynamicInput::from_string("moving_sum(data.x, -3, 0)", &mut dc, false, None).is_err(),
        "negative window must still be rejected");
    // Arguments are checked as written: literal folding runs after lowering.
    assert!(DynamicInput::from_string("moving_sum(data.x, 2 + 3, 0)", &mut dc, false, None).is_err(),
        "a computed window must still be rejected");
}

// ============================================================================
// E. moving_*_years semantics
// ============================================================================
//
// moving_sum_years/mean(x, wy_month, n_years) bucket x by water year (a new
// bucket starts on the first day whose month equals wy_month) and report the
// sum/mean of the last n_years buckets, including the in-progress one. Only
// sum and mean are implemented so far; min/max are deliberately unrecognised
// (see the "not yet implemented" note in lower_stateful_call).

/// Independent oracle for moving_sum_years/mean: buckets `values` (one entry
/// per daily step from `start_ts()`) by water year using the same boundary
/// rule DataCache applies (is_new_month() && month == wy_month, with day 0
/// always a boundary), then slides a last-n_years window over the buckets.
/// Deliberately reimplemented from scratch against `crate::tid::utils` date
/// decoding, rather than exercising the engine's own flags, so it doesn't
/// just echo back whatever the implementation does.
fn expected_annual(values: &[f64], wy_month: u32, n_years: usize, mean: bool) -> Vec<f64> {
    let mut buckets: Vec<f64> = Vec::new();
    let mut out = Vec::with_capacity(values.len());
    let mut prev_month = 0u32;
    for (d, &x) in values.iter().enumerate() {
        let ts = start_ts() + 86400u64 * d as u64;
        let (_year, month, _day, _secs) = crate::tid::utils::u64_to_year_month_day_and_seconds(ts);
        let boundary = if d == 0 { month == wy_month } else { month != prev_month && month == wy_month };
        if boundary || buckets.is_empty() {
            buckets.push(x);
        } else {
            *buckets.last_mut().unwrap() += x;
        }
        prev_month = month;
        let start = buckets.len().saturating_sub(n_years);
        let sum: f64 = buckets[start..].iter().sum();
        out.push(if mean { sum / n_years as f64 } else { sum });
    }
    out
}

/// E17. moving_sum_years against the bucket oracle, wy_month=1 (so water
/// years align with calendar years — 2020 is a leap year, so this exercises
/// a 366-day then two 365-day buckets), n_years=2, spanning 3 boundaries.
/// This is exactly the n_years>=2 scenario the advance_ring eviction-target
/// fix (this session) targeted: a wrong fix would leak or corrupt values at
/// the second and third boundary, not the first.
#[test]
fn test_moving_sum_years_matches_bucket_oracle() {
    let n_days = 900; // 2020-01-01 .. into 2022, crossing 3 Jan-1 boundaries
    let values: Vec<f64> = (0..n_days).map(|i| 1.0 + (i % 5) as f64).collect();
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum_years(data.x, 2, 1)", &mut dc, true, None)
        .expect("moving_sum_years should parse");
    let got = run_steps(&input, &mut dc, n_days);
    let expected = expected_annual(&values, 1, 2, false);
    assert_series(&got, &expected, "moving_sum_years");
}


/// E19. n_years=1 edge case: the ring never leaves slot 0 (head+1==n wraps
/// straight back to 0), which is exactly why this case alone didn't catch
/// the eviction-target bug earlier this session — it's a weak case on its
/// own, kept here as a basic sanity check, not as the main regression test
/// (E17/E18 above are, since they require n_years>=2).
#[test]
fn test_moving_sum_years_n_years_one() {
    let n_days = 400;
    let values: Vec<f64> = (0..n_days).map(|i| (i % 3) as f64).collect();
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum_years(data.x, 1, 1)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, n_days);
    let expected = expected_annual(&values, 1, 1, false);
    assert_series(&got, &expected, "moving_sum_years n_years=1");
}

/// E20. A NaN entering moving_sum_years poisons the sum for as long as that
/// water year's bucket remains in the ring (up to n_years boundaries), then
/// clears once the poisoned year is evicted — the annual analogue of A5's
/// n-step poisoning, scaled from steps to years.
#[test]
fn test_moving_sum_years_nan_transient() {
    let n_days = 800; // 2020-01-01 .. 2022-ish, crossing 2 Jan-1 boundaries
    let mut values: Vec<f64> = vec![1.0; n_days];
    values[100] = f64::NAN; // lands in the first (2020) water-year bucket
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum_years(data.x, 2, 1)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, n_days);

    // Before the NaN: finite. From the NaN through the end of the window
    // that still includes the 2020 bucket: NaN. After the 2020 bucket is
    // evicted (n_years=2 after it stops being one of the last 2 buckets):
    // finite again.
    assert!(got[99].is_finite(), "day 99: before the NaN, must be finite");
    assert!(got[100].is_nan(), "day 100: the NaN's own day must be NaN");
    assert!(got[400].is_nan(), "well within the 2-year window: still NaN");
    assert!(got[n_days - 1].is_finite(),
        "by the end of the run the poisoned 2020 bucket must have been evicted");
}

/// E20b. An infinity in one water year leaves with that year's bucket. Day 100
/// (2020) is infinite and every other day is 1. With a 2-year window the
/// 2020 bucket leaves on 2022-01-01 (day 731), where the sum is 2021's 365
/// days plus that one day.
#[test]
fn test_moving_sum_years_infinity_transient() {
    let n_days = 740;
    let mut values: Vec<f64> = vec![1.0; n_days];
    values[100] = f64::INFINITY;
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum_years(data.x, 2, 1)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, n_days);

    assert_eq!(got[99], 100.0, "day 99: before the infinity");
    assert_eq!(got[100], f64::INFINITY, "day 100: the infinity's own day");
    assert_eq!(got[730], f64::INFINITY, "2021-12-31: the 2020 bucket is still in the window");
    assert_eq!(got[731], 366.0, "2022-01-01: the 2020 bucket has left");
    assert_eq!(got[739], 374.0, "and the sum goes on counting");
}

/// Independent oracle for moving_min_years/max: same water-year bucketing
/// as expected_annual, but each bucket holds the running min/max of its
/// values, and the window statistic is the min/max over the last n_years
/// buckets. Reimplemented from scratch (not sharing code with the ring
/// helpers under test).
fn expected_annual_extreme(values: &[f64], wy_month: u32, n_years: usize, is_min: bool) -> Vec<f64> {
    let mut buckets: Vec<f64> = Vec::new();
    let mut out = Vec::with_capacity(values.len());
    let mut prev_month = 0u32;
    for (d, &x) in values.iter().enumerate() {
        let ts = start_ts() + 86400u64 * d as u64;
        let (_year, month, _day, _secs) = crate::tid::utils::u64_to_year_month_day_and_seconds(ts);
        let boundary = if d == 0 { month == wy_month } else { month != prev_month && month == wy_month };
        if boundary || buckets.is_empty() {
            buckets.push(x);
        } else {
            let last = buckets.last_mut().unwrap();
            *last = if is_min { last.min(x) } else { last.max(x) };
        }
        prev_month = month;
        let start = buckets.len().saturating_sub(n_years);
        let mut s = f64::NAN;
        for &b in &buckets[start..] {
            s = if is_min { s.min(b) } else { s.max(b) };
        }
        out.push(s);
    }
    out
}

/// E21. moving_min_years/max against the bucket-extreme oracle, same
/// wy_month=1/n_years=2/3-boundary shape as E17, with non-monotonic input.
#[test]
fn test_moving_min_years_max_matches_bucket_oracle() {
    let n_days = 900;
    let values: Vec<f64> = (0..n_days).map(|i| ((i * 37 + 5) % 23) as f64 - 11.0).collect();

    let mut dc = cache_with_x(&values);
    let min = DynamicInput::from_string("moving_min_years(data.x, 2, 1)", &mut dc, true, None)
        .expect("moving_min_years should parse");
    let got_min = run_steps(&min, &mut dc, n_days);
    assert_series(&got_min, &expected_annual_extreme(&values, 1, 2, true), "moving_min_years");

    let mut dc = cache_with_x(&values);
    let max = DynamicInput::from_string("moving_max_years(data.x, 2, 1)", &mut dc, true, None)
        .expect("moving_max_years should parse");
    let got_max = run_steps(&max, &mut dc, n_days);
    assert_series(&got_max, &expected_annual_extreme(&values, 1, 2, false), "moving_max_years");
}

/// E22. A year's extremum must leave the window exactly n_years boundaries
/// after it entered, exercising advance_ring_extreme's O(n) rescan-on-evict
/// (min/max has no incremental inverse for eviction the way sum does).
/// wy_month=1, n_years=2: an outlier in the 2020 (leap-year) bucket must
/// still be the window minimum through day 730 (2020's bucket is still one
/// of the last 2), and must be gone from day 731 (2022's boundary, which
/// evicts 2020's bucket).
#[test]
fn test_moving_min_years_evicts_after_n_years() {
    let n_days = 900;
    let mut values = vec![10.0; n_days];
    values[10] = -1000.0; // sits in the 2020 water-year bucket
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_min_years(data.x, 2, 1)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, n_days);
    assert_eq!(got[10], -1000.0, "day 10: the outlier's own day");
    assert_eq!(got[365], -1000.0, "day 365: still within the 2-year window");
    assert_eq!(got[730], -1000.0, "day 730: last day before the 2020 bucket is evicted");
    assert_eq!(got[731], 10.0, "day 731: 2020's bucket evicted, outlier gone");
}

/// E23. NaN suppression for annual min/max: unlike moving_sum_years (which
/// poisons until the poisoned year is evicted), a NaN step must never affect
/// the running min/max at all — matching moving_min/moving_max's NaN
/// suppression (f64::min/f64::max return the non-NaN operand).
#[test]
fn test_moving_min_years_nan_suppressed() {
    let n_days = 400;
    let mut values = vec![5.0; n_days];
    values[3] = 1.0;          // the real minimum
    values[4] = f64::NAN;     // must not disturb it
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_min_years(data.x, 2, 1)", &mut dc, true, None).unwrap();
    let got = run_steps(&input, &mut dc, n_days);
    assert!(got[4].is_finite(), "day 4 (the NaN step itself) must not read NaN");
    assert_eq!(got[4], 1.0, "day 4: minimum unaffected by the NaN");
    assert_eq!(got[n_days - 1], 1.0, "minimum still holds at the end of the run");
}

/// E24. Load errors for the annual family: wy_month must be a constant
/// integer in [1, 12]; n_years must be a constant positive integer; arity is
/// fixed at 3. Mirrors C14's fixed-window load-error coverage.
#[test]
fn test_moving_years_load_errors() {
    for name in ["moving_sum_years", "moving_min_years", "moving_max_years"] {
        // arg 2 is the window length (matching moving_*(x, n, default))...
        expect_load_err(&format!("{}(data.x, data.y, 6)", name), "must be a constant");
        expect_load_err(&format!("{}(data.x, 0, 6)", name), "positive integer");
        expect_load_err(&format!("{}(data.x, 2.5, 6)", name), "positive integer");
        // ...and arg 3 the water-year anchor month.
        expect_load_err(&format!("{}(data.x, 2, data.y)", name), "must be a constant");
        expect_load_err(&format!("{}(data.x, 2, 0)", name), "between 1 and 12");
        expect_load_err(&format!("{}(data.x, 2, 13)", name), "between 1 and 12");
        expect_load_err(&format!("{}(data.x, 2, 6.5)", name), "between 1 and 12");
        expect_load_err(&format!("{}(data.x, 2, 6, 1)", name), "expects 3 arguments");
        expect_load_err(&format!("{}(data.x, 2)", name), "expects 3 arguments");
    }
    // Sanity: a well-formed call is NOT an error.
    let mut dc = base_cache();
    add_series(&mut dc, "data.x", &[1.0], true);
    assert!(DynamicInput::from_string("moving_sum_years(data.x, 2, 6)", &mut dc, true, None).is_ok(),
        "a well-formed moving_sum_years call should parse");
}

// ============================================================================
// F. moving_*_months semantics
// ============================================================================
//
// moving_sum_months/mean/min/max(x, n_months) is the annual family's shape
// with the boundary rule relaxed to "every calendar month" — no anchor month,
// hence no wy_month argument.

/// Independent oracle for moving_sum_months/mean: buckets `values` by
/// calendar month (a new bucket starts whenever the month changes, day 0
/// always starting one), then slides a last-n_months window over the
/// buckets. Mirrors expected_annual with the anchor check dropped.
fn expected_monthly(values: &[f64], n_months: usize, mean: bool) -> Vec<f64> {
    let mut buckets: Vec<f64> = Vec::new();
    let mut out = Vec::with_capacity(values.len());
    let mut prev_month = 0u32;
    for (d, &x) in values.iter().enumerate() {
        let ts = start_ts() + 86400u64 * d as u64;
        let (_year, month, _day, _secs) = crate::tid::utils::u64_to_year_month_day_and_seconds(ts);
        let boundary = d == 0 || month != prev_month;
        if boundary || buckets.is_empty() {
            buckets.push(x);
        } else {
            *buckets.last_mut().unwrap() += x;
        }
        prev_month = month;
        let start = buckets.len().saturating_sub(n_months);
        let sum: f64 = buckets[start..].iter().sum();
        out.push(if mean { sum / n_months as f64 } else { sum });
    }
    out
}

/// Independent oracle for moving_min_months/max: same monthly bucketing,
/// each bucket holds the running min/max of its values.
fn expected_monthly_extreme(values: &[f64], n_months: usize, is_min: bool) -> Vec<f64> {
    let mut buckets: Vec<f64> = Vec::new();
    let mut out = Vec::with_capacity(values.len());
    let mut prev_month = 0u32;
    for (d, &x) in values.iter().enumerate() {
        let ts = start_ts() + 86400u64 * d as u64;
        let (_year, month, _day, _secs) = crate::tid::utils::u64_to_year_month_day_and_seconds(ts);
        let boundary = d == 0 || month != prev_month;
        if boundary || buckets.is_empty() {
            buckets.push(x);
        } else {
            let last = buckets.last_mut().unwrap();
            *last = if is_min { last.min(x) } else { last.max(x) };
        }
        prev_month = month;
        let start = buckets.len().saturating_sub(n_months);
        let mut s = f64::NAN;
        for &b in &buckets[start..] {
            s = if is_min { s.min(b) } else { s.max(b) };
        }
        out.push(s);
    }
    out
}

/// F25. moving_sum_months against the bucket oracle, n_months=3, spanning
/// well over a year of daily steps (so several month boundaries land on
/// different days-of-month and different-length months).
#[test]
fn test_moving_sum_months_matches_bucket_oracle() {
    let n_days = 500;
    let values: Vec<f64> = (0..n_days).map(|i| 1.0 + (i % 5) as f64).collect();
    let mut dc = cache_with_x(&values);
    let input = DynamicInput::from_string("moving_sum_months(data.x, 3)", &mut dc, true, None)
        .expect("moving_sum_months should parse");
    let got = run_steps(&input, &mut dc, n_days);
    assert_series(&got, &expected_monthly(&values, 3, false), "moving_sum_months");
}


/// F27. moving_min_months/max against the bucket-extreme oracle, non-monotonic input.
#[test]
fn test_moving_min_months_max_matches_bucket_oracle() {
    let n_days = 500;
    let values: Vec<f64> = (0..n_days).map(|i| ((i * 37 + 5) % 23) as f64 - 11.0).collect();

    let mut dc = cache_with_x(&values);
    let min = DynamicInput::from_string("moving_min_months(data.x, 3)", &mut dc, true, None)
        .expect("moving_min_months should parse");
    let got_min = run_steps(&min, &mut dc, n_days);
    assert_series(&got_min, &expected_monthly_extreme(&values, 3, true), "moving_min_months");

    let mut dc = cache_with_x(&values);
    let max = DynamicInput::from_string("moving_max_months(data.x, 3)", &mut dc, true, None)
        .expect("moving_max_months should parse");
    let got_max = run_steps(&max, &mut dc, n_days);
    assert_series(&got_max, &expected_monthly_extreme(&values, 3, false), "moving_max_months");
}

/// F28. Load errors for the monthly family: n_months must be a constant
/// positive integer; arity is fixed at 2 (no wy_month).
#[test]
fn test_moving_months_load_errors() {
    for name in ["moving_sum_months", "moving_min_months", "moving_max_months"] {
        expect_load_err(&format!("{}(data.x, data.y)", name), "must be a constant");
        expect_load_err(&format!("{}(data.x, 0)", name), "positive integer");
        expect_load_err(&format!("{}(data.x, 2.5)", name), "positive integer");
        expect_load_err(&format!("{}(data.x, 3, 1)", name), "expects 2 arguments");
        expect_load_err(&format!("{}(data.x)", name), "expects 2 arguments");
    }
    let mut dc = base_cache();
    add_series(&mut dc, "data.x", &[1.0], true);
    assert!(DynamicInput::from_string("moving_sum_months(data.x, 3)", &mut dc, true, None).is_ok(),
        "a well-formed moving_sum_months call should parse");
}

// ============================================================================
// G. moving_*_days semantics
// ============================================================================
//
// moving_sum_days/mean/min/max(x, n_days) buckets by calendar day. At a
// daily timestep is_new_day() is true every step (structured_expressions_
// design.md §7), so the daily family's boundary fires unconditionally every
// step — making it directly comparable to the fixed-window family with a
// zero/NaN "no warm-up" default, which is the strongest regression test
// available: it cross-checks the new ring-of-buckets machinery against the
// already-established advance_ring/advance_deque machinery on the same input.

/// G29. At a daily timestep, moving_sum_days(x, n) is identical to
/// moving_sum(x, n, 0): both are a zero-filled ring advancing every step.
#[test]
fn test_moving_sum_days_equals_plain_moving_sum_at_daily_timestep() {
    let values: Vec<f64> = (0..40).map(|i| 1.0 + (i % 7) as f64).collect();
    for n in [1usize, 3, 5] {
        let mut dc = cache_with_x(&values);
        let day_sum = DynamicInput::from_string(&format!("moving_sum_days(data.x, {})", n), &mut dc, true, None).unwrap();
        let plain_sum = DynamicInput::from_string(&format!("moving_sum(data.x, {}, 0)", n), &mut dc, true, None).unwrap();
        for k in 0..values.len() {
            dc.set_current_step(k);
            assert_eq!(day_sum.get_value(&mut dc), plain_sum.get_value(&mut dc),
                "n={} step {}: moving_sum_days must equal moving_sum(.., 0)", n, k);
        }
    }
}

/// G30. At a daily timestep, moving_min_days/max(x, n) matches a
/// hand-computed cold-start window (no pre-filled default — every ring slot
/// starts NaN, exactly like moving_min/max with a NaN default, i.e. no
/// warm-up value at all), over non-monotonic data.
#[test]
fn test_moving_min_days_max_hand_computed() {
    let values = [5.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0];
    let mut dc = cache_with_x(&values);
    let min = DynamicInput::from_string("moving_min_days(data.x, 3)", &mut dc, true, None)
        .expect("moving_min_days should parse");
    let got_min = run_steps(&min, &mut dc, 8);
    // step0 {5}=5; step1 {5,1}=1; step2 {5,1,4}=1; then full 3-windows:
    // {1,4,1}=1,{4,1,5}=1,{1,5,9}=1,{5,9,2}=2,{9,2,6}=2
    assert_series(&got_min, &[5.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0], "moving_min_days");

    let mut dc = cache_with_x(&values);
    let max = DynamicInput::from_string("moving_max_days(data.x, 3)", &mut dc, true, None)
        .expect("moving_max_days should parse");
    let got_max = run_steps(&max, &mut dc, 8);
    // step0 {5}=5; step1 {5,1}=5; step2 {5,1,4}=5; then full 3-windows:
    // {1,4,1}=4,{4,1,5}=5,{1,5,9}=9,{5,9,2}=9,{9,2,6}=9
    assert_series(&got_max, &[5.0, 5.0, 5.0, 4.0, 5.0, 9.0, 9.0, 9.0], "moving_max_days");
}

/// G31. Load errors for the daily family: n_days must be a constant positive
/// integer; arity is fixed at 2.
#[test]
fn test_moving_days_load_errors() {
    for name in ["moving_sum_days", "moving_min_days", "moving_max_days"] {
        expect_load_err(&format!("{}(data.x, data.y)", name), "must be a constant");
        expect_load_err(&format!("{}(data.x, 0)", name), "positive integer");
        expect_load_err(&format!("{}(data.x, 2.5)", name), "positive integer");
        expect_load_err(&format!("{}(data.x, 3, 1)", name), "expects 2 arguments");
        expect_load_err(&format!("{}(data.x)", name), "expects 2 arguments");
    }
    let mut dc = base_cache();
    add_series(&mut dc, "data.x", &[1.0], true);
    assert!(DynamicInput::from_string("moving_sum_days(data.x, 3)", &mut dc, true, None).is_ok(),
        "a well-formed moving_sum_days call should parse");
}

/// E24. The bucket-keyed monotonic deque against the independent oracle,
/// across window lengths and series shapes chosen to stress eviction rather
/// than the happy path. The two that matter:
///
/// - **Monotonic runs.** For a max, a strictly decreasing series keeps the
///   window maximum in the *oldest* bucket, so every boundary evicts the
///   current answer and the deque must re-derive it from the next entry.
///   That was the worst case for the O(n) rescan this replaced, and it is
///   the case a naive incremental update gets wrong.
/// - **n_years = 1 and 2.** At n=1 the deque is never used (the window is the
///   in-progress bucket alone); at n=2 it holds exactly one closed bucket, so
///   an off-by-one in the expiry key shows up immediately rather than being
///   masked by spare capacity.
#[test]
fn test_moving_years_min_max_deque_matches_oracle_across_shapes() {
    let n_days = 1500; // >4 calendar years, so several full evictions
    let shapes: [(&str, fn(usize) -> f64); 4] = [
        ("decreasing", |i| 10_000.0 - i as f64),
        ("increasing", |i| i as f64),
        ("sawtooth", |i| ((i * 7919) % 1000) as f64),
        ("plateau", |i| if i % 400 < 200 { 5.0 } else { 5.0 + (i % 3) as f64 }),
    ];
    for (shape, f) in shapes {
        let values: Vec<f64> = (0..n_days).map(f).collect();
        for n_years in [1usize, 2, 3, 5] {
            for (is_min, stat) in [(true, "min"), (false, "max")] {
                let mut dc = cache_with_x(&values);
                let expr = format!("moving_{}_years(data.x, {}, 1)", stat, n_years);
                let input = DynamicInput::from_string(&expr, &mut dc, true, None)
                    .unwrap_or_else(|e| panic!("{expr} should parse: {e}"));
                let got = run_steps(&input, &mut dc, n_days);
                let want = expected_annual_extreme(&values, 1, n_years, is_min);
                assert_series(&got, &want, &format!("{expr} on {shape}"));
            }
        }
    }
}

/// E25. Same deque, but with NaN gaps in the input: a NaN must never enter
/// the deque or displace a real extremum, and a bucket that is entirely NaN
/// must contribute nothing rather than poisoning the window (the opposite of
/// the sum family, which poisons deliberately).
#[test]
fn test_moving_years_min_max_deque_suppresses_nan() {
    let n_days = 1200;
    // Whole stretches missing, including a run long enough to blank a bucket.
    let values: Vec<f64> = (0..n_days)
        .map(|i| if (200..640).contains(&i) || i % 17 == 0 { f64::NAN } else { ((i * 7919) % 1000) as f64 })
        .collect();
    for n_years in [2usize, 3] {
        for (is_min, stat) in [(true, "min"), (false, "max")] {
            let mut dc = cache_with_x(&values);
            let expr = format!("moving_{}_years(data.x, {}, 1)", stat, n_years);
            let input = DynamicInput::from_string(&expr, &mut dc, true, None).unwrap();
            let got = run_steps(&input, &mut dc, n_days);
            let want = expected_annual_extreme(&values, 1, n_years, is_min);
            assert_series(&got, &want, &format!("{expr} with NaN gaps"));
        }
    }
}

/// E26. The monthly family shares the deque; check it against its own oracle
/// with a window long enough that eviction happens many times over.
#[test]
fn test_moving_months_min_max_deque_matches_oracle() {
    let n_days = 1200;
    let values: Vec<f64> = (0..n_days).map(|i| ((i * 104729) % 997) as f64).collect();
    for n_months in [1usize, 2, 6, 18] {
        for (is_min, stat) in [(true, "min"), (false, "max")] {
            let mut dc = cache_with_x(&values);
            let expr = format!("moving_{}_months(data.x, {})", stat, n_months);
            let input = DynamicInput::from_string(&expr, &mut dc, true, None).unwrap();
            let got = run_steps(&input, &mut dc, n_days);
            let want = expected_monthly_extreme(&values, n_months, is_min);
            assert_series(&got, &want, &expr);
        }
    }
}
