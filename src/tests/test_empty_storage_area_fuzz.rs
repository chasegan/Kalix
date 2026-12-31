// Storage with an empty storage area above zero: the closure fuzz, continuity
// across the dry-out threshold, and the pin on tables with no empty storage area.
// The rules, the rig and the oracle are in test_empty_storage_area.rs.
//
// The fuzz is deterministic: a hand-rolled LCG with fixed seeds, no
// dependencies. A failure prints the table, the case number and the drive, so
// it can be replayed as a one-step test.
use super::test_empty_storage_area::{
    assert_out, ds1, oracle, Drive, Out, Path, Rig, Rows, BOTH, DOCS, T, TALGAI, TALGAI_WITH_AREA, TANK, TOL,
};

/// Knuth's MMIX linear congruential generator.
struct Lcg(u64);

impl Lcg {
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Zero with probability `p_zero`, otherwise `floor` + uniform in [0, `scale`).
    fn some(&mut self, p_zero: f64, floor: f64, scale: f64) -> f64 {
        if self.unit() < p_zero { 0.0 } else { floor + self.unit() * scale }
    }

    /// A start volume: empty, tiny (1e-12 to 1e-3), or uniform up to `scale`.
    fn volume(&mut self, scale: f64) -> f64 {
        let u = self.unit();
        if u < 0.25 {
            0.0
        } else if u < 0.5 {
            10f64.powi(-3 - (self.unit() * 10.0) as i32)
        } else {
            self.unit() * scale
        }
    }

    /// A drive sized so that a storage of about `scale` ML is often emptied.
    /// Rates are in mm. A due is zero or at least 0.01 ML. `ds_2` says whether
    /// ds_2 may carry one (it may not on `Path::UnusedMol`).
    fn drive(&mut self, scale: f64, ds_2: bool) -> Drive {
        Drive {
            usflow: self.some(0.5, 0.0, scale),
            rain: self.some(0.5, 0.0, 20.0),
            evap: self.some(0.3, 0.0, 12.0),
            seep: self.some(0.5, 0.0, 4.0),
            pond: self.some(0.6, 0.0, scale),
            dues: [
                self.some(0.6, 0.01, scale),
                if ds_2 { self.some(0.6, 0.01, scale) } else { 0.0 },
                self.some(0.7, 0.01, scale),
                self.some(0.7, 0.01, scale),
            ],
        }
    }
}

/// (table, its name, the volume scale the drives are sized to). The scales
/// keep every case far below the spillway, which the oracle does not cover:
/// at most scale + 3 steps x (scale + 20 mm x the largest area).
const AREA_TABLES: [(Rows, &str, f64); 3] = [(T, "T", 25.0), (TANK, "TANK", 25.0), (TALGAI_WITH_AREA, "TALGAI_WITH_AREA", 0.4)];

fn assert_same(a: &Out, b: &Out, ctx: &str) {
    let pairs = [
        (a.v, b.v), (a.area, b.area), (a.rain_vol, b.rain_vol), (a.evap_vol, b.evap_vol),
        (a.seep_vol, b.seep_vol), (a.pond, b.pond),
        (a.ds[0], b.ds[0]), (a.ds[1], b.ds[1]), (a.ds[2], b.ds[2]), (a.ds[3], b.ds[3]),
    ];
    for (x, y) in pairs {
        assert!((x - y).abs() <= TOL, "{ctx}: the two solver paths disagree\n  {a:?}\n  {b:?}");
    }
}

/// Random three-step runs on every table with an empty storage area. Each step is run on the plain
/// path, on the slack-rating path, and (when ds_2 carries no due) on the
/// unused-MOL path. On every step, on every path:
/// - the checks in `Rig::step`: closure to 1e-9, volume and flows not
///   negative, everything finite, rain in full, evap_vol <= evap x area and
///   seep_vol <= seep x area (to 1e-12), losses short only at empty and then
///   in proportion, area and level from the table;
/// - the result is the oracle's, to 1e-9;
/// - the paths agree with each other, to 1e-9.
/// Each path starts each step from the same volume, so a disagreement is
/// about that one step.
#[test]
fn fuzz_closure_and_the_oracle_hold_with_an_empty_storage_area_on_both_solver_paths() {
    for (t, (rows, name, scale)) in AREA_TABLES.into_iter().enumerate() {
        let mut rng = Lcg(0x5EED_0000 + t as u64);
        let (mut emptied, mut limited, mut rain_to_pond) = (0, 0, 0);
        for case in 0..4000 {
            let ds_2 = case % 2 == 0;
            let mut paths = vec![Path::Plain, Path::SlackRating];
            if !ds_2 {
                paths.push(Path::UnusedMol);
            }
            let mut rigs: Vec<Rig> = paths.iter().map(|p| Rig::new(rows, *p)).collect();
            let mut v = rng.volume(scale);
            for step in 0..3 {
                let d = rng.drive(scale, ds_2);
                let ctx = format!("{name} case {case} step {step} from {v:e} {d:?}");
                let e = oracle(rows, v, &d);
                let mut first: Option<Out> = None;
                for (rig, path) in rigs.iter_mut().zip(&paths) {
                    rig.node.volume = v;
                    let o = rig.step(d);
                    assert_out(&o, &e, &format!("{ctx} on {path:?}"));
                    match &first {
                        None => first = Some(o),
                        Some(plain) => assert_same(plain, &o, &format!("{ctx}, Plain against {path:?}")),
                    }
                }
                let plain = first.unwrap();
                emptied += (plain.v == 0.0) as usize;
                limited += (plain.evap_vol < d.evap * plain.area - TOL) as usize;
                rain_to_pond += (plain.pond > v + d.usflow + TOL) as usize;
                v = plain.v;
            }
        }
        // The fuzz is only worth its name if it reaches the cases this work is about.
        assert!(emptied > 1000 && limited > 300 && rain_to_pond > 100,
                "{name}: the fuzz must exercise the floor: emptied {emptied}, losses limited {limited}, \
                 rain to the pond {rain_to_pond}");
    }
}

/// The same random runs carried over ten steps on one rig per path, so the
/// solver's warm start and the stored volume both carry from step to step.
/// Checks as above, with each path following its own volume.
#[test]
fn fuzz_closure_holds_over_longer_runs_with_the_state_carried() {
    for (t, (rows, name, scale)) in AREA_TABLES.into_iter().enumerate() {
        let mut rng = Lcg(0xCA11_0000 + t as u64);
        for case in 0..400 {
            let v0 = rng.volume(scale);
            let mut plain = Rig::holding(rows, Path::Plain, v0);
            let mut rated = Rig::holding(rows, Path::SlackRating, v0);
            for step in 0..10 {
                // Half the steps are dry of everything but losses, so runs dry out.
                let mut d = rng.drive(scale, true);
                if rng.unit() < 0.5 {
                    d = Drive { evap: d.evap, seep: d.seep, pond: d.pond, dues: d.dues, ..Default::default() };
                }
                let ctx = format!("{name} case {case} step {step} {d:?}");
                let e = oracle(rows, plain.node.volume, &d);
                let a = plain.step(d);
                assert_out(&a, &e, &format!("{ctx} on Plain"));
                let e = oracle(rows, rated.node.volume, &d);
                let b = rated.step(d);
                assert_out(&b, &e, &format!("{ctx} on SlackRating"));
                // Rounding differs between the paths and compounds over the run.
                assert!((a.v - b.v).abs() <= 1e-8, "{ctx}: the paths drift apart, {} against {}", a.v, b.v);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Continuity across the dry-out threshold
// ---------------------------------------------------------------------------

/// T holding W with rain 3 and evaporation 8 dries out when W + 3 <= 8, so
/// the threshold is W = 5 exactly.
///   W <= 5: v = 0, evap_vol = W + 3 (all the water there is)
///   W >= 5: v = (W - 5)/1.005, evap_vol = 8 x (1 + v/1000)
/// Both forms give v = 0 and evap_vol = 8 at W = 5: nothing jumps. Stepping
/// W across the threshold in offsets from 1e-12 to 1 must give the formula on
/// each side, and so a change no larger than about the offset.
#[test]
fn continuity_volume_and_evaporation_are_continuous_across_the_dry_out_threshold() {
    let d = Drive { rain: 3.0, evap: 8.0, ..Default::default() };
    for path in BOTH {
        let at = |w: f64| Rig::holding(T, path, w).step(d);
        let on = at(5.0);
        assert!(on.v.abs() <= TOL && (on.evap_vol - 8.0).abs() <= TOL, "{path:?} on the threshold: {on:?}");
        for k in 0..=12 {
            let offset = 10f64.powi(-k);
            let below = at(5.0 - offset);
            let above = at(5.0 + offset);
            assert!(below.v == 0.0, "{path:?} offset -{offset:e}: must be empty, got {}", below.v);
            assert!((below.evap_vol - (8.0 - offset)).abs() <= TOL,
                    "{path:?} offset -{offset:e}: evap_vol expected {}, got {}", 8.0 - offset, below.evap_vol);
            let v = offset / 1.005;
            assert!((above.v - v).abs() <= TOL, "{path:?} offset +{offset:e}: volume expected {v}, got {}", above.v);
            assert!((above.evap_vol - 8.0 * (1.0 + v / 1000.0)).abs() <= TOL,
                    "{path:?} offset +{offset:e}: evap_vol {}", above.evap_vol);
            // The step across the threshold shrinks with the offset.
            assert!((above.v - below.v).abs() <= 2.0 * offset + TOL
                    && (above.evap_vol - below.evap_vol).abs() <= 2.0 * offset + TOL,
                    "{path:?}: a jump across the dry-out threshold at offset {offset:e}");
        }
    }
}

/// The same threshold with an order of 100 and seepage. T holding W, evap 3,
/// seep 2: losses ask 5 on the empty storage area.
///   W <= 5: evap_vol = 0.6 x W, seep_vol = 0.4 x W, ds_1 = 0
///   W >= 5: losses in full (3 and 2), ds_1 = W - 5
/// The storage is empty either side.
#[test]
fn continuity_losses_and_release_are_continuous_where_the_water_just_covers_the_losses() {
    let d = Drive { evap: 3.0, seep: 2.0, dues: ds1(100.0), ..Default::default() };
    for path in BOTH {
        for k in 0..=12 {
            for sign in [-1.0, 0.0, 1.0] {
                let w = 5.0 + sign * 10f64.powi(-k);
                let o = Rig::holding(T, path, w).step(d);
                let lost = w.min(5.0);
                let ctx = format!("{path:?} W = {w:?}: {o:?}");
                assert!(o.v == 0.0, "{ctx}");
                assert!((o.evap_vol - 0.6 * lost).abs() <= TOL, "{ctx}");
                assert!((o.seep_vol - 0.4 * lost).abs() <= TOL, "{ctx}");
                assert!((o.ds[0] - (w - 5.0).max(0.0)).abs() <= TOL, "{ctx}");
            }
        }
    }
}

/// The pond's take of the rain is continuous in its demand. Empty T, rain 10:
///   demand P <= 10: pond = P, v = (10 - P)/0.99
///   demand P >= 10: pond = 10, v = 0
#[test]
fn continuity_the_pond_take_is_continuous_as_demand_passes_the_net_rain() {
    for path in BOTH {
        for k in 0..=12 {
            for sign in [-1.0, 0.0, 1.0] {
                let p = 10.0 + sign * 10f64.powi(-k);
                let o = Rig::new(T, path).step(Drive { rain: 10.0, pond: p, ..Default::default() });
                let ctx = format!("{path:?} demand {p:?}: {o:?}");
                assert!((o.pond - p.min(10.0)).abs() <= TOL, "{ctx}");
                assert!((o.v - (10.0 - p).max(0.0) / 0.99).abs() <= TOL, "{ctx}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// R7. Tables with no empty storage area
// ---------------------------------------------------------------------------

/// The oracle and every check in `Rig::step` also hold on the docs table as
/// published (empty storage area 0), where the oracle's empty storage terms all vanish.
/// This passes before the empty storage area work and must pass after it.
#[test]
fn r7_fuzz_closure_and_the_oracle_hold_with_no_empty_storage_area() {
    let mut rng = Lcg(0xD0C5);
    for case in 0..4000 {
        let ds_2 = case % 2 == 0;
        let paths: &[Path] = if ds_2 { &[Path::Plain, Path::SlackRating] } else { &[Path::Plain, Path::SlackRating, Path::UnusedMol] };
        let mut rigs: Vec<Rig> = paths.iter().map(|p| Rig::new(DOCS, *p)).collect();
        let mut v = rng.volume(25.0);
        for step in 0..3 {
            let d = rng.drive(25.0, ds_2);
            let e = oracle(DOCS, v, &d);
            for (rig, path) in rigs.iter_mut().zip(paths) {
                rig.node.volume = v;
                let o = rig.step(d);
                assert_out(&o, &e, &format!("DOCS case {case} step {step} from {v:e} {d:?} on {path:?}"));
            }
            v = e.v;
        }
    }
}

/// FNV-1a over the bits of every result. Adding 0.0 folds -0.0 into 0.0.
fn fold(hash: &mut u64, o: &Out) {
    for x in [o.v, o.level, o.area, o.rain_vol, o.evap_vol, o.seep_vol, o.pond,
              o.ds[0], o.ds[1], o.ds[2], o.ds[3]] {
        for byte in (x + 0.0).to_bits().to_le_bytes() {
            *hash = (*hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
}

fn no_empty_storage_area_checksum(rows: Rows, scale: f64, seed: u64) -> u64 {
    let mut rng = Lcg(seed);
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for path in [Path::Plain, Path::UnusedMol, Path::SlackRating] {
        for _ in 0..300 {
            let mut rig = Rig::holding(rows, path, rng.volume(scale));
            for _ in 0..8 {
                let mut d = rng.drive(scale, path != Path::UnusedMol);
                if rng.unit() < 0.4 {
                    d = Drive { evap: d.evap, seep: d.seep, dues: d.dues, ..Default::default() };
                }
                fold(&mut hash, &rig.step(d));
            }
        }
    }
    hash
}

/// "Nothing changes" taken literally: 7,200 steps on each of the docs table
/// and the Talgai table as they are today (empty storage area 0), on all three
/// paths, must give the results the engine gave before the empty storage area work, bit
/// for bit.
///
/// These two constants are the one place in these files where the expected
/// value is the engine's own: they were captured from the engine at commit
/// c0b06e1e, before the change. A storage with no empty storage area that differs in
/// any bit of volume, level, area, a climate volume, the pond diversion or a
/// release fails here. If a later, deliberate change to the solver moves
/// them, recapture them in that change and say so.
#[test]
fn r7_results_with_no_empty_storage_area_are_bit_identical_with_the_engine_before_this_work() {
    assert_eq!(no_empty_storage_area_checksum(DOCS, 25.0, 0xA0), DOCS_CHECKSUM, "the docs table");
    assert_eq!(no_empty_storage_area_checksum(TALGAI, 0.4, 0xA1), TALGAI_CHECKSUM, "the Talgai table");
}

const DOCS_CHECKSUM: u64 = 0xFCBB_0D51_15B2_5A46;
const TALGAI_CHECKSUM: u64 = 0x90B2_C85E_B2C4_C4EE;
