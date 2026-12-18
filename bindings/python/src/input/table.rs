//! Positional dense table rows captured before any Python conversion.

use lichtung_plot::{kind, Plot};
use pyo3::prelude::*;

/// Snapshot all row entries before converting any scalar, then construct the
/// exact native rectangular table.
pub(crate) fn rows(value: &Bound<'_, PyAny>) -> PyResult<Plot<kind::Table>> {
    let raw_rows = super::entries(value, "table rows")?;
    let mut snapshots = Vec::new();
    snapshots
        .try_reserve_exact(raw_rows.len())
        .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
    for (index, row) in raw_rows.iter().enumerate() {
        snapshots.push(super::entries(row, &format!("table row {index}"))?);
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(snapshots.len())
        .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
    for row in &snapshots {
        let mut cells = Vec::new();
        cells
            .try_reserve_exact(row.len())
            .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
        for item in row {
            cells.push(crate::values::table::cell_from_python(item)?);
        }
        rows.push(cells);
    }
    Plot::table(rows).map_err(crate::native_error)
}
