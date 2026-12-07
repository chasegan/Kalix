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
