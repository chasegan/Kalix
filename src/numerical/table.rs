use std::fs;
use crate::misc::misc_functions::{parse_finite_f64, split_list};

/// The rounding allowed when the difference `x - y` on one row is compared with
/// the difference on the row before. On a segment whose slope is 1:1 the two
/// differences are equal in real arithmetic, but neither the stored values nor the
/// subtractions are exact in binary, so they can come out a few ULPs apart. The
/// tolerance scales with the operands, so it serves small and large tables alike.
///
/// `Table::assert_slope_not_exceeding_one` allows a difference to fall by this
/// much, and `RemovalTable` reads two differences this close as equal. They share
/// this function so that the two can never disagree.
pub(crate) fn difference_tolerance(x: f64, y: f64, prev_x: f64, prev_y: f64) -> f64 {
    8.0 * f64::EPSILON * x.abs().max(y.abs()).max(prev_x.abs()).max(prev_y.abs())
}

/// This is a 2d table which has a fixed number of columns but may grow
/// in length. The internal data structure is a 1d vector that is wrapped
/// around to make a table.
#[derive(Default)]
#[derive(Clone)]
pub struct Table {
    ncols: usize,
    col_names: Vec<String>,
    data: Vec<f64>,
}

impl Table {

    /// Create an empty table
    /// This is used in (for example) the storage node. I'm hiding the implementation here
    /// rather than using a Vec<Vec<>> or Array2d directly, because I don't really know what
    /// the best choice is.
    pub fn new(ncols: usize) -> Self {
        Self {
            ncols,
            col_names: vec![],
            data: vec![],
        }
    }


    /// Parses a comma-separated list of cells into a table of `ncols` columns.
    ///
    /// The cells may begin with a header row of `ncols` column names, which is
    /// detected when the first cell neither reads as a number nor starts with a
    /// digit, sign or decimal point (or always read when `force_read_header` is
    /// set); a detected header must be all text. A first cell of `nan`, `inf`
    /// or `infinity` reads as a number and is refused, so a header cannot start
    /// with one. The names are kept in `col_names` and play no part in the
    /// numbers. Trailing commas and whitespace are ignored.
    /// This is the one reader for every node table property (storage
    /// `dimensions`, loss and splitter tables, routing `pwl`), so they all share
    /// the optional-header convention documented on the website's Conventions
    /// page under "Tables".
    pub fn from_csv_string(s: &str, ncols: usize, force_read_header: bool) -> Result<Self, String> {

        let mut answer = Self::new(ncols);

        // Split the string at all the commas
        let ss = split_list(s)?;
        if ss.is_empty() {
            return Err("Table has no values".to_string());
        }

        // Check that there the right number of elements
        let n_elements = ss.len();
        if (n_elements % ncols) != 0 {
            return Err(format!("Number of elements must be divisible by {}", ncols));
        }

        // A first cell that reads as a number (`nan` and `inf` included) or starts like one is
        // data, so a mistyped number is refused below rather than taken for a header
        let first_is_data = ss[0].parse::<f64>().is_ok()
            || ss[0].starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+' || c == '.');
        let mut i = 0;
        if force_read_header || !first_is_data {
            while i < ncols {
                if !force_read_header && ss[i].parse::<f64>().is_ok() {
                    return Err(format!("The header row has a number, '{}' (cell {}); a header is all text, or there is none", ss[i], i + 1));
                }
                answer.col_names.push(ss[i].to_string());
                i += 1;
            }
        }

        // Parse the values into a table
        let mut row = 0;
        let mut col = 0;
        while i < n_elements {
            //Parse the element at location i
            let value = parse_finite_f64(ss[i])
                .map_err(|_| format!("Could not read '{}' (cell {}) as a finite number", ss[i], i + 1))?;

            //Put it into the table
            answer.set_value(row, col, value);

            //Move to the next element
            i += 1;
            col = i % ncols;
            if col == 0 {
                row += 1;
            }
        }

        // Return
        Ok(answer)
    }


    // TODO: docs
    pub fn from_csv_file(filename: &str) -> Self {

        // Read the csv file into some sort of structure.
        let csv_string = fs::read_to_string(filename).expect("Unable to read file");

        let mut ncols = 0;
        let mut answer = Self::new(0);
        let mut reader = csv::Reader::from_reader(csv_string.as_bytes());

        let mut row = 0;
        for record in reader.records() {

            // N.B. it looks like "records" already excludes the header row. The header must be
            // retained somewhere else.
            let record = record.unwrap();

            // Need to create the table?
            if ncols == 0 {
                if record.len() > ncols {
                    ncols = record.len();
                    answer = Self::new(ncols);
                }
            }

            // Read the values into the data array
            let mut col = 0;
            for field in record.iter() {
                let val = field.trim().parse::<f64>().unwrap();
                answer.set_value(row, col, val);
                col += 1;
            }
            row += 1;
        }
        answer
    }


    /// Creates a new vector populated with values of the table
    /// row by row.
    pub fn get_values_as_vec(&self) -> Vec<f64> {
        let mut answer = Vec::new();
        for row in 0..self.nrows() {
            for col in 0..self.ncols() {
                let v = self.get_value(row, col);
                answer.push(v);
            }
        }
        answer
    }


    /// Get a single value out of the table.
    pub fn get_value(&self, row: usize, col: usize) -> f64 {
        let i = row * self.ncols + col;
        self.data[i]
    }


    /// Set a single value in the table. This can cause the table to
    /// grow if the table doesn't have enough rows.
    pub fn set_value(&mut self, row: usize, col: usize, value: f64) {
        if col >= self.ncols { panic!("Attempted to access column {} but table width is just {}", col, self.ncols); }

        // Grow the vec if needed
        let len_at_row_end = (row + 1) * self.ncols;
        while self.data.len() < len_at_row_end {
            self.data.push(f64::NAN);
        }

        // Set the value
        let i = row * self.ncols + col;
        self.data[i] = value;
    }


    /// Interpolate within the table, assuming that the xcolumn is ascending.
    pub fn interpolate(&self, xcol: usize, ycol: usize, xvalue: f64) -> f64 {
        match self.find_row_for_interpolation(xcol, xvalue) {
            None => f64::NAN,
            Some(row) => {
                self.interpolate_row(row, xcol, ycol, xvalue)
            },
        }
    }


    /// Interpolate or extrapolate within the table, assuming that the xcolumn is ascending.
    pub fn interpolate_or_extrapolate(&self, xcol: usize, ycol: usize, xvalue: f64) -> f64 {
        let row = self.find_row_for_interpolation_or_extrapolation(xcol, xvalue);
        self.interpolate_row(row, xcol, ycol, xvalue)
    }


    /// Interpolate within a specific row. This does not check the bounds thus
    /// could also be leveraged to do linear extrapolation outside the range.
    pub fn interpolate_row(&self, row: usize, xcol: usize, ycol: usize, xvalue: f64) -> f64 {
        let xlo = self.get_value(row, xcol);
        let xhi = self.get_value(row + 1, xcol);
        let ylo = self.get_value(row, ycol);
        let yhi = self.get_value(row + 1, ycol);

        // Guard against rows with dx=0
        if xlo == xhi { return ylo; }

        // Interpolate
        ylo + (xvalue - xlo) * (yhi - ylo)/(xhi - xlo)
    }


    /// Gets the number of rows in the table. This is the number of elements in
    /// the data divided by the ncols.
    pub fn nrows(&self) -> usize {
        if self.ncols() > 0 {
            self.data.len() / self.ncols
        } else {
            0
        }
    }


    /// Gets the number of cols in the table.
    pub fn ncols(&self) -> usize {
        self.ncols
    }


    /// Assuming the values in the column are increasing, this function finds the
    /// row index i such that data[i] <= value < data[i+1]. On the last row it
    /// also accepts values equal to the upper i.e. data[i] <= value <= data[i+1].
    /// This guarantees that valid results will have a maximum value of nrows-2.
    /// This "for_interpolation" version returns None if the value is outside the
    /// range of the table.
    pub fn find_row_for_interpolation(&self, col: usize, value: f64) -> Option<usize> {
        let nrows = self.nrows();
        if value < self.get_value(0, col) { return None; }
        if value > self.get_value(nrows-1, col) { return None; }

        // Find the row by binary search
        let mut lo = 0;
        let mut hi = nrows - 1;
        while  lo < hi - 1 {
            let mid = (lo + hi) / 2;
            let mid_value = self.get_value(mid, col);
            if value < mid_value {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(lo)
    }


    /// Assuming the values in the column are increasing, this function finds the
    /// row index i such that data[i] <= value < data[i+1]. On the last row it
    /// also accepts values equal to the upper i.e. data[i] <= value <= data[i+1].
    /// This "for_interpolation_or_extrapolation" version chooses the first (last)
    /// row if value is before (after) the table range.
    pub fn find_row_for_interpolation_or_extrapolation(&self, col: usize, value: f64) -> usize {
        let nrows = self.nrows();
        if value < self.get_value(0, col) { return 0; }
        if value > self.get_value(nrows-2, col) {
            // Instead of comparing to the very last value, data[nrows-1], we
            // might as well compare to data[nrows-2] since any value larger
            // than this should be interpolating/extrapolating using the last
            // segment.
            return nrows - 2;
        }

        // Find the row by binary search
        let mut lo = 0;
        let mut hi = nrows - 1;
        while  lo < hi - 1 {
            let mid = (lo + hi) / 2;
            let mid_value = self.get_value(mid, col);
            if value < mid_value {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        lo
    }


    /// Checks if a pair of functions form a monotonically increasing
    /// function. I.e. (1) x values must not decrease, (2) y values
    /// must not decrease, (3) if an x value is repeated then the
    /// y value must also be repeated.
    pub fn is_monotonically_increasing(&self, x_col: usize, y_col: usize) -> bool {
        let nrows = self.nrows();
        if nrows > 1 {
            let mut prev_x = self.get_value(0, x_col);
            let mut prev_y = self.get_value(0, y_col);
            for i in 1..nrows {
                let x = self.get_value(i, x_col);
                let y = self.get_value(i, y_col);

                // Values must not decrease
                if x < prev_x || y < prev_y { return false; }

                // Any given x must have a unique value for y
                if x == prev_x && y != prev_y { return false; }

                prev_x = x;
                prev_y = y;
            }
        }
        true
    }


    pub fn assert_monotonically_increasing(&self, x_col: usize, y_col: usize) -> Result<(), String> {
        let nrows = self.nrows();
        if nrows > 1 {
            let mut prev_x = self.get_value(0, x_col);
            let mut prev_y = self.get_value(0, y_col);
            for i in 1..nrows {
                let x = self.get_value(i, x_col);
                let y = self.get_value(i, y_col);

                // Values must not decrease
                if x < prev_x || y < prev_y {
                    return Err(format!("Table is not monotonically increasing at row {}", i + 1));
                }

                // Any given x must have a unique value for y
                if x == prev_x && y != prev_y {
                    return Err(format!("Table is discontinuous at row {}", i + 1));
                }

                prev_x = x;
                prev_y = y;
            }
        }
        Ok(())
    }


    /// Asserts that the table's first row holds zero in the given column. Flow
    /// tables (loss, splitter) require the independent variable (inflow) to start
    /// at zero so that any non-negative input stays within the table domain and
    /// never triggers below-range extrapolation. Also rejects an empty table.
    pub fn assert_starts_at_zero(&self, col: usize) -> Result<(), String> {
        if self.nrows() == 0 {
            return Err("Table is empty".to_string());
        }
        let first = self.get_value(0, col);
        if first != 0.0 {
            return Err(format!("Table must start at zero but starts at {}", first));
        }
        Ok(())
    }


    /// Asserts that every value in the table is non-negative.
    pub fn assert_non_negative(&self) -> Result<(), String> {
        for row in 0..self.nrows() {
            for col in 0..self.ncols() {
                if self.get_value(row, col) < 0.0 {
                    return Err(format!("Table contains a negative value at row {}", row + 1));
                }
            }
        }
        Ok(())
    }


    /// Asserts that the value in `small_col` never exceeds the value in `large_col`
    /// on any row.
    pub fn assert_col_not_exceeding(&self, small_col: usize, large_col: usize) -> Result<(), String> {
        for row in 0..self.nrows() {
            if self.get_value(row, small_col) > self.get_value(row, large_col) {
                return Err(format!("Table column {} exceeds column {} at row {}", small_col, large_col, row + 1));
            }
        }
        Ok(())
    }


    /// Asserts that y grows no faster than x, i.e. the difference (x - y) is
    /// non-decreasing from row to row (equivalently, the implied slope dy/dx never
    /// exceeds 1:1). Seeds from the first row, so it imposes no constraint on the
    /// sign of the first row's difference.
    pub fn assert_slope_not_exceeding_one(&self, x_col: usize, y_col: usize) -> Result<(), String> {
        let nrows = self.nrows();
        if nrows > 1 {
            let mut prev_x = self.get_value(0, x_col);
            let mut prev_y = self.get_value(0, y_col);
            let mut prev_diff = prev_x - prev_y;
            for row in 1..nrows {
                let x = self.get_value(row, x_col);
                let y = self.get_value(row, y_col);
                let diff = x - y;
                // Tolerate floating-point rounding. On an exactly-1:1 segment the
                // difference (x - y) is constant in real arithmetic, but neither the
                // stored breakpoints nor the subtraction are exact in binary, so the
                // computed difference can drift by a few ULPs and appear to shrink
                // (e.g. loss 0.7 -> 3.7 over inflow 1 -> 4 yields 0.3000...004 then
                // 0.2999...998). A strict `<` would then reject a legal table. Scale
                // the tolerance to the operand magnitudes so it works for both small
                // and large breakpoints.
                let tol = difference_tolerance(x, y, prev_x, prev_y);
                if diff < prev_diff - tol {
                    return Err(format!("Table slope between column {} and column {} exceeds 1:1 at row {}", x_col, y_col, row + 1));
                }
                prev_x = x;
                prev_y = y;
                prev_diff = diff;
            }
        }
        Ok(())
    }




    /// This is just supposed to print out the table for debugging.
    pub fn print(&self) {
        for i in 0..self.data.len() {
            let row = i / self.ncols;
            let col = i % self.ncols;
            println!("value [{}, {}] = {}", row, col, self.get_value(row, col));
        }
    }
}