//! Private two-phase simplex feasibility/optimization for coupled center constraints.
//!
//! Variables are nonnegative inset increments in layout quanta. Phase I removes
//! artificial variables; phase II minimizes the total alignment reserve so a
//! feasible coupled component does not collapse a participating panel toward
//! its hard minimum merely because a sparse basic solution exists.

use crate::Error;

const EPSILON: f64 = 1e-9;

/// One sparse linear constraint row with at most four coefficients.
pub(super) struct LpRow {
    terms: [(usize, f64); 4],
    len: usize,
    rhs: f64,
}

impl LpRow {
    pub(super) const fn new(rhs: f64) -> Self {
        Self {
            terms: [(0, 0.0); 4],
            len: 0,
            rhs,
        }
    }

    pub(super) fn push(&mut self, variable: usize, coefficient: f64) {
        if self.len < self.terms.len() {
            self.terms[self.len] = (variable, coefficient);
            self.len += 1;
        }
    }
}

#[expect(
    clippy::needless_range_loop,
    reason = "the dense tableau pivots every column of paired rows by index"
)]
fn optimize(
    rows: &mut [Vec<f64>],
    rhs: &mut [f64],
    basis: &mut [usize],
    columns: usize,
    cost: impl Fn(usize) -> f64,
) -> Result<Option<f64>, Error> {
    loop {
        crate::operation::check()?;
        let mut entering = None;
        for column in 0..columns {
            let mut reduced = cost(column);
            for (row_index, row) in rows.iter().enumerate() {
                let basic_cost = cost(basis[row_index]);
                if basic_cost != 0.0 {
                    reduced -= basic_cost * row[column];
                }
            }
            if reduced < -EPSILON {
                entering = Some(column);
                break;
            }
        }
        let Some(entering) = entering else {
            break;
        };
        let row_count = rows.len();
        let mut leaving = None;
        let mut best_ratio = f64::INFINITY;
        for row_index in 0..row_count {
            crate::operation::check()?;
            let coefficient = rows[row_index][entering];
            if coefficient > EPSILON {
                let ratio = rhs[row_index] / coefficient;
                let better = ratio < best_ratio - EPSILON
                    || ((ratio - best_ratio).abs() <= EPSILON
                        && leaving
                            .is_none_or(|existing: usize| basis[row_index] < basis[existing]));
                if better {
                    best_ratio = ratio;
                    leaving = Some(row_index);
                }
            }
        }
        let Some(leaving) = leaving else {
            return Ok(None);
        };
        let pivot = rows[leaving][entering];
        if !pivot.is_finite() || pivot.abs() <= EPSILON {
            return Ok(None);
        }
        for entry in &mut rows[leaving] {
            *entry /= pivot;
        }
        rhs[leaving] /= pivot;
        for row_index in 0..row_count {
            if row_index == leaving {
                continue;
            }
            crate::operation::check()?;
            let factor = rows[row_index][entering];
            if factor.abs() <= EPSILON {
                continue;
            }
            for column in 0..columns {
                rows[row_index][column] -= factor * rows[leaving][column];
            }
            rows[row_index][entering] = 0.0;
            rhs[row_index] -= factor * rhs[leaving];
        }
        basis[leaving] = entering;
    }
    let objective = rows
        .iter()
        .enumerate()
        .map(|(row_index, _)| cost(basis[row_index]) * rhs[row_index])
        .sum();
    Ok(Some(objective))
}

#[expect(
    clippy::needless_range_loop,
    reason = "searching tableau columns mirrors the basis-column lookup"
)]
fn pivot_out_artificials(
    rows: &mut Vec<Vec<f64>>,
    rhs: &mut Vec<f64>,
    basis: &mut Vec<usize>,
    first_artificial: usize,
) -> Result<(), Error> {
    let mut row_index = 0;
    while row_index < rows.len() {
        crate::operation::check()?;
        if basis[row_index] < first_artificial {
            row_index += 1;
            continue;
        }
        let mut entering = None;
        for column in 0..first_artificial {
            if rows[row_index][column].abs() > EPSILON && !basis.contains(&column) {
                entering = Some(column);
                break;
            }
        }
        let Some(entering) = entering else {
            rows.remove(row_index);
            rhs.remove(row_index);
            basis.remove(row_index);
            continue;
        };
        let pivot = rows[row_index][entering];
        for entry in &mut rows[row_index] {
            *entry /= pivot;
        }
        rhs[row_index] /= pivot;
        let (left_rows, right_rows) = rows.split_at_mut(row_index + 1);
        let (top_rows, pivot_slice) = left_rows.split_at_mut(row_index);
        let pivot_row = &pivot_slice[0];
        let upper = top_rows.iter_mut().enumerate();
        let lower = right_rows
            .iter_mut()
            .enumerate()
            .map(|(offset, row)| (offset + row_index + 1, row));
        for (other, row) in upper.chain(lower) {
            crate::operation::check()?;
            let factor = row[entering];
            if factor.abs() <= EPSILON {
                continue;
            }
            for (column, pivot_value) in pivot_row.iter().enumerate() {
                row[column] -= factor * pivot_value;
            }
            row[entering] = 0.0;
            rhs[other] -= factor * rhs[row_index];
        }
        basis[row_index] = entering;
        row_index += 1;
    }
    for row in rows {
        row.truncate(first_artificial);
    }
    Ok(())
}

/// Find one feasible point minimizing total inset increments.
///
/// Returns Ok(None) when the coupled constraint rows are infeasible.
pub(super) fn find_feasible(
    variables: usize,
    minimized: Option<usize>,
    equalities: &[LpRow],
    inequalities: &[LpRow],
) -> Result<Option<Vec<f64>>, Error> {
    let equality_count = equalities.len();
    let inequality_count = inequalities.len();
    let rows_count = equality_count
        .checked_add(inequality_count)
        .ok_or_else(|| Error::Render("Canvas alignment LP row count overflowed".into()))?;
    let columns = variables
        .checked_add(inequality_count)
        .and_then(|value| value.checked_add(equality_count))
        .ok_or_else(|| Error::Render("Canvas alignment LP column count overflowed".into()))?;
    if rows_count == 0 {
        return Ok(Some(Vec::new()));
    }
    let mut rows: Vec<Vec<f64>> = Vec::new();
    crate::layout::fit::reserve(&mut rows, rows_count, "Canvas alignment LP rows")?;
    let mut rhs = Vec::new();
    crate::layout::fit::reserve(&mut rhs, rows_count, "Canvas alignment LP bounds")?;
    let mut basis = Vec::new();
    crate::layout::fit::reserve(&mut basis, rows_count, "Canvas alignment LP basis")?;
    let first_artificial = variables
        .checked_add(inequality_count)
        .ok_or_else(|| Error::Render("Canvas alignment LP column overflowed".into()))?;
    for (index, equation) in equalities.iter().enumerate() {
        crate::operation::check()?;
        let mut row = Vec::new();
        crate::layout::fit::reserve(&mut row, columns, "Canvas alignment LP row")?;
        row.resize(columns, 0.0);
        let sign = if equation.rhs < 0.0 { -1.0 } else { 1.0 };
        for &(variable, coefficient) in &equation.terms[..equation.len] {
            row[variable] += coefficient * sign;
        }
        let artificial = first_artificial.checked_add(index).ok_or_else(|| {
            Error::Render("Canvas alignment LP artificial index overflowed".into())
        })?;
        row[artificial] = 1.0;
        rows.push(row);
        rhs.push(equation.rhs * sign);
        basis.push(artificial);
    }
    for (index, inequality) in inequalities.iter().enumerate() {
        crate::operation::check()?;
        let mut row = Vec::new();
        crate::layout::fit::reserve(&mut row, columns, "Canvas alignment LP row")?;
        row.resize(columns, 0.0);
        for &(variable, coefficient) in &inequality.terms[..inequality.len] {
            row[variable] += coefficient;
        }
        let slack = variables
            .checked_add(index)
            .ok_or_else(|| Error::Render("Canvas alignment LP slack index overflowed".into()))?;
        row[slack] = 1.0;
        rows.push(row);
        rhs.push(inequality.rhs.max(0.0));
        basis.push(slack);
    }
    let Some(phase_one) = optimize(&mut rows, &mut rhs, &mut basis, columns, |column| {
        if column >= first_artificial {
            1.0
        } else {
            0.0
        }
    })?
    else {
        return Ok(None);
    };
    if !phase_one.is_finite() || phase_one > 1e-6 {
        return Ok(None);
    }
    pivot_out_artificials(&mut rows, &mut rhs, &mut basis, first_artificial)?;
    let Some(objective) = optimize(
        &mut rows,
        &mut rhs,
        &mut basis,
        first_artificial,
        |column| if Some(column) == minimized { 1.0 } else { 0.0 },
    )?
    else {
        return Ok(None);
    };
    if !objective.is_finite() {
        return Ok(None);
    }
    let mut solution = Vec::new();
    crate::layout::fit::reserve(&mut solution, variables, "Canvas alignment LP solution")?;
    solution.resize(variables, 0.0);
    for (row_index, &basic) in basis.iter().enumerate() {
        if basic < variables {
            let value = rhs[row_index];
            if !value.is_finite() {
                return Ok(None);
            }
            solution[basic] = value.max(0.0);
        }
    }
    Ok(Some(solution))
}
