//! The table of a node that takes water out of the flow passing through it: a
//! loss node's loss, a splitter's effluent. The table has two columns, the inflow
//! and the amount removed at that inflow.
//!
//! `RemovalTable::build` turns the table as the modeller wrote it into what the
//! node runs on. It is the one place that says which tables are valid and what a
//! table means for orders (ADR-0029), so the two node types cannot differ. It
//! runs from `initialise()`, once per run, and nothing here is on the hot path.

use crate::numerical::table::{difference_tolerance, Table};
use crate::numerical::table_discontinuous::TableDiscontinuous;

/// The words a node type uses for its table in error messages.
pub struct Wording {
    /// The table's name: "loss" in "loss table".
    pub table: &'static str,
    /// What the second column holds.
    pub removed: &'static str,
    /// What is left of the inflow once the table has taken its share.
    pub passing: &'static str,
}

/// What a node runs on, built from the table the modeller wrote. The node moves
/// each part into a field of its own, so the flow and order phases read them as
/// they always have.
pub struct RemovalTable {
    /// The table the flow phase interpolates. It has at least two rows and no row
    /// repeats the one before it. The values are the modeller's, unchanged.
    pub flow_table: Table,
    /// A required passing flow to the smallest inflow that delivers it.
    pub order_translation: TableDiscontinuous,
    /// Up to this inflow the table removes nothing. Infinite where it removes
    /// nothing at any inflow.
    pub zero_removal_limit: f64,
    /// The most that can ever pass: finite only where the last segment removes
    /// all additional inflow.
    pub max_passing: f64,
}

impl RemovalTable {
    /// Checks `written` and builds what the node runs on. `written` is not
    /// changed, so a model saved after a run holds the table the modeller wrote
    /// (Manifesto §2.2).
    ///
    /// A table must start at zero inflow, hold no negative value, never remove
    /// more than the inflow, and rise in both columns with a slope of 1:1 at
    /// most, so that the passing flow never falls as the inflow rises.
    ///
    /// No table removes nothing (ADR-0029 §4). Nor does a table of one row: the
    /// checks leave `0, 0` as the only one there can be. A row that repeats the
    /// row before it is left out (ADR-0029 §5).
    ///
    /// Out of line and cold on measurement, and its two helpers out of line with
    /// it. Inlined into the nodes' `initialise` this function moved models that
    /// never call it: speed test 5 ran 4 to 6% slower, test 13 about 2 to 3% and
    /// test 4 about 2%, with every function of the flow and order phases the same
    /// instruction for instruction as before (ADR-0004 §3.4, 2026-12-08).
    #[cold]
    #[inline(never)]
    pub fn build(written: &Table, node_name: &str, wording: &Wording) -> Result<RemovalTable, String> {
        if written.nrows() > 0 {
            Self::check(written, node_name, wording)?;
        }

        // The rows the node runs on. The checks allow an inflow to repeat only
        // with the same amount removed, within rounding, so comparing inflows finds
        // a repeated row.
        let mut flow_table = Table::new(2);
        let mut n = 0;
        for row in 0..written.nrows() {
            let inflow = written.get_value(row, 0);
            if n > 0 && inflow == flow_table.get_value(n - 1, 0) {
                continue;
            }
            flow_table.set_value(n, 0, inflow);
            flow_table.set_value(n, 1, written.get_value(row, 1));
            n += 1;
        }
        if n < 2 {
            // Nothing is removed at any inflow. Two rows, because the lookup reads
            // a row and the one after it.
            flow_table = Table::new(2);
            flow_table.set_value(0, 0, 0.0);
            flow_table.set_value(0, 1, 0.0);
            flow_table.set_value(1, 0, 100.0);
            flow_table.set_value(1, 1, 0.0);
            n = 2;
        }

        // The passing flow at each row. Where a segment removes all additional
        // inflow the passing flow is the same at both ends in real arithmetic, but
        // the two subtractions rarely give the same number: 36.1 - 8.3 is 27.8 and
        // 83.4 - 55.6 is 27.800000000000004. Read as a rise, that is a segment on
        // which 47.3 of inflow buys 4e-15 of passing flow, and an order above it
        // asks for 1e16. So a row passes more than the rows before it only if it
        // clears, by more than rounding, both the row before it and the most
        // passed so far (ADR-0029 §3). The tolerance is the one the slope check
        // allowed the table.
        //
        // Both tests are needed. Against the row before, each segment is judged on
        // its own rounding, so a long run of such segments cannot drift into a
        // rise: twenty rows that each add 0.2 to both columns end 4e-14 above
        // where they began. Against the most passed so far, a rise that follows a
        // drift downward cannot leave the passing flow lower than it was.
        let mut points = Vec::with_capacity(n);
        let mut prev_inflow = flow_table.get_value(0, 0);
        let mut prev_removed = flow_table.get_value(0, 1);
        let mut passing = prev_inflow - prev_removed;
        points.push((passing, prev_inflow));
        for row in 1..n {
            let inflow = flow_table.get_value(row, 0);
            let removed = flow_table.get_value(row, 1);
            let tolerance = difference_tolerance(inflow, removed, prev_inflow, prev_removed);
            let here = inflow - removed;
            if here > (prev_inflow - prev_removed) + tolerance && here > passing + tolerance {
                passing = here;
            }
            points.push((passing, inflow));
            prev_inflow = inflow;
            prev_removed = removed;
        }

        // If the last segment removes all additional inflow, nothing more can
        // pass than passes at its start. Otherwise the last segment extends and
        // the passing flow has no limit.
        let max_passing = if points[n - 1].0 == points[n - 2].0 {
            points[n - 1].0
        } else {
            f64::INFINITY
        };

        // Many tables remove nothing until the inflow passes some threshold. Up to
        // it the amount removed is zero and the order translation is the identity,
        // so a node can skip both lookups beneath it. It is the inflow of the last
        // leading row that removes nothing (interpolating between two zero rows
        // gives zero). A table that removes nothing in any row removes nothing at
        // any inflow - its last segment extends at zero - so the limit is infinite.
        let mut zero_removal_limit = f64::INFINITY;
        let mut last_zero_inflow = 0.0;
        for row in 0..n {
            if flow_table.get_value(row, 1) > 0.0 {
                zero_removal_limit = last_zero_inflow;
                break;
            }
            last_zero_inflow = flow_table.get_value(row, 0);
        }

        // A table that removes nothing holds no order back, however its rows
        // round. Its translation is the identity, which the nodes take without a
        // lookup, so the most that can pass must be unbounded with it: two rows
        // closer together than rounding at their inflow would otherwise read as a
        // last segment that passes no more.
        let max_passing = if zero_removal_limit == f64::INFINITY { f64::INFINITY } else { max_passing };

        Ok(RemovalTable {
            flow_table,
            order_translation: build_order_translation(&points),
            zero_removal_limit,
            max_passing,
        })
    }

    /// The checks on a table as written. The row numbers in the messages are the
    /// modeller's rows.
    // Out of line with `build`: see there.
    #[inline(never)]
    fn check(written: &Table, node_name: &str, wording: &Wording) -> Result<(), String> {
        let Wording { table, removed, passing } = wording;
        written.assert_monotonically_increasing(0, 1)
            .map_err(|e| format!("Node '{node_name}' {table} table. {e}"))?;
        written.assert_starts_at_zero(0)
            .map_err(|e| format!("Node '{node_name}' {table} table. {e}"))?;
        written.assert_non_negative()
            .map_err(|e| format!("Node '{node_name}' {table} table. {e}"))?;
        written.assert_col_not_exceeding(1, 0)
            .map_err(|e| format!("Node '{node_name}' {table} table has {removed} exceeding inflow. {e}"))?;
        written.assert_slope_not_exceeding_one(0, 1)
            .map_err(|e| format!("Node '{node_name}' {table} table slope exceeds 1:1 ({passing} would decrease). {e}"))?;
        Ok(())
    }
}

/// The order translation: a required passing flow (x) to the smallest inflow that
/// delivers it (y). Each point is one row as (passing flow, inflow). The first is
/// (0, 0), the passing flow never falls from one point to the next, and it is the
/// same number, bit for bit, at both ends of a segment that removes all
/// additional inflow.
///
/// Along such a segment several inflows pass the same flow, which leaves the
/// inflow to order ambiguous, and if the table has more than one such segment a
/// plain interpolation would depend on which one a binary search happened to
/// land on. `TableDiscontinuous` exists for that case. It allows discontinuous y
/// values, and its search finds xlo < x <= xhi, which always gives the lowest
/// inflow that passes the required flow (ADR-0029 §1). Where the last segment is
/// one of these, no inflow passes more, and the translation is capped at the
/// inflow where the most was first passed (ADR-0029 §2).
// Out of line with `build`: see there.
#[inline(never)]
fn build_order_translation(points: &[(f64, f64)]) -> TableDiscontinuous {
    // The passing flow never falls, so the last point holds the most.
    let most_passed = points.last().map_or(0.0, |&(passing, _)| passing);

    let mut translation = TableDiscontinuous::new();
    translation.add_point(-1.0, 0.0);
    translation.add_point(0.0, 0.0);
    if most_passed > 0.0 {
        for &(passing, inflow) in points {
            translation.add_point(passing, inflow);
        }
    } else {
        // Everything is removed at every inflow, so no order can be satisfied.
        // The only reasonable thing to do is to order nothing.
        translation.add_point(0.0, 0.0);
        translation.add_point(1.0, 0.0);
    }
    translation.cap_if_unfinished();
    translation
}

// ---------------------------------------------------------------------------
// The slope of each segment, as an optimisable parameter (ADR-0030)
// ---------------------------------------------------------------------------

/// The parameters are `table_slope_0`, `table_slope_1`, ... in row order.
const SLOPE_PREFIX: &str = "table_slope_";

/// The rows of `written` that begin a new inflow. A row that repeats the inflow
/// of the row before it is not among them (ADR-0029 §5), so the segments of the
/// table run between consecutive entries.
fn rows_of_distinct_inflow(written: &Table) -> Vec<usize> {
    let mut rows: Vec<usize> = Vec::with_capacity(written.nrows());
    for row in 0..written.nrows() {
        match rows.last() {
            Some(&last) if written.get_value(row, 0) == written.get_value(last, 0) => {}
            _ => rows.push(row),
        }
    }
    rows
}

/// The slope parameters of a table as written: one for each segment, so one
/// fewer than its rows of distinct inflow. A node with no table, or a table of
/// one row, has none.
pub fn slope_param_names(written: &Table) -> Vec<String> {
    let segments = rows_of_distinct_inflow(written).len().saturating_sub(1);
    (0..segments).map(|i| format!("{SLOPE_PREFIX}{i}")).collect()
}

/// The segment a parameter name refers to, with the table's rows of distinct
/// inflow: segment `i` runs from `rows[i]` to `rows[i + 1]`.
fn segment_of(written: &Table, name: &str, node_name: &str) -> Result<(usize, Vec<usize>), String> {
    let Some(index) = name.strip_prefix(SLOPE_PREFIX) else {
        return Err(format!("Node '{node_name}': unknown parameter '{name}'"));
    };
    // Only the plain form of a number names a segment. `table_slope_01` and
    // `table_slope_+1` would otherwise be a second and third name for
    // `table_slope_1`, and pass the config reader's check for a key written
    // twice.
    let index = index.parse::<usize>().ok()
        .filter(|i| i.to_string() == index)
        .ok_or_else(|| format!("Node '{node_name}': invalid index in parameter '{name}'"))?;
    let rows = rows_of_distinct_inflow(written);
    let segments = rows.len().saturating_sub(1);
    if segments == 0 {
        return Err(format!(
            "Node '{node_name}' has no table of two or more rows; '{name}' is not optimisable here"
        ));
    }
    if index >= segments {
        return Err(if segments == 1 {
            format!("Node '{node_name}': parameter '{name}' out of range - the table has 1 segment ({SLOPE_PREFIX}0)")
        } else {
            format!(
                "Node '{node_name}': parameter '{name}' out of range - the table has {segments} segments ({SLOPE_PREFIX}0 to {SLOPE_PREFIX}{})",
                segments - 1
            )
        });
    }
    Ok((index, rows))
}

/// The slope of the removed column across the segment from row `lo` to row `hi`.
fn slope_between(written: &Table, lo: usize, hi: usize) -> f64 {
    (written.get_value(hi, 1) - written.get_value(lo, 1)) / (written.get_value(hi, 0) - written.get_value(lo, 0))
}

/// The slope of one segment of the table as written: the additional amount
/// removed for each additional unit of inflow along it.
pub fn get_slope_param(written: &Table, name: &str, node_name: &str) -> Result<f64, String> {
    let (i, rows) = segment_of(written, name, node_name)?;
    Ok(slope_between(written, rows[i], rows[i + 1]))
}

/// Sets the slope of one segment of the table as written, and rewrites the
/// amount removed in every row after it so that each later segment keeps the
/// slope it had. The inflows are not changed, nor is any row before the segment.
///
/// A slope outside 0 to 1 is written as given. It makes a table the node refuses
/// when it next initialises, which an optimiser scores as infeasible. Every
/// slope within 0 to 1 gives a table the node accepts (ADR-0030 §2). A value
/// that is not a finite number is refused here, because the table's checks are
/// comparisons, which NaN passes.
///
/// The later slopes are read from the table as it stands. An optimiser that set
/// one slope a candidate would read them back from rounded rows each time, and
/// they would drift, so it sets every slope of the table on every candidate
/// (`OptimisableComponent::params_stored_together`).
pub fn set_slope_param(written: &mut Table, name: &str, value: f64, node_name: &str) -> Result<(), String> {
    let (i, rows) = segment_of(written, name, node_name)?;
    if !value.is_finite() {
        return Err(format!("Node '{node_name}': '{name}' cannot be set to {value}"));
    }
    let segments = rows.len() - 1;

    // The slopes from this segment on, as they stand, with the new one in place.
    let mut slopes: Vec<f64> = (i..segments).map(|k| slope_between(written, rows[k], rows[k + 1])).collect();
    slopes[0] = value;

    let mut prev_inflow = written.get_value(rows[i], 0);
    let mut removed = written.get_value(rows[i], 1);
    for (k, slope) in (i..segments).zip(slopes) {
        let inflow = written.get_value(rows[k + 1], 0);
        let prev_removed = removed;
        removed += slope * (inflow - prev_inflow);
        // A table of slopes no greater than 1 never removes more than the inflow,
        // but a running sum can overshoot it in the last digit, and the check on
        // that allows no rounding. The tolerance is taken at the inflow, not at
        // the amount that overshot it.
        if removed > inflow && removed <= inflow + difference_tolerance(inflow, inflow, prev_inflow, prev_removed) {
            removed = inflow;
        }
        // Rows that repeat this inflow keep repeating the row.
        let end = if k + 2 < rows.len() { rows[k + 2] } else { written.nrows() };
        for row in rows[k + 1]..end {
            written.set_value(row, 1, removed);
        }
        prev_inflow = inflow;
    }
    Ok(())
}
