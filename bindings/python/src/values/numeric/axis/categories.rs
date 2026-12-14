//! Independent category bands use native key identity, never Python mapping equality.

use lichtung_plot::coordinates::{Axis, CategoryLabelSelection};
use pyo3::prelude::*;

use crate::native_error;
use crate::values::{data::capture_key, ordered_sequence, text_value, PyLabels};

/// Select labels by zero-based tick index, without renumbering category bands.
#[pyclass(
    name = "CategoryLabelSelection",
    module = "lichtung_plot.coordinates",
    frozen,
    eq
)]
#[derive(PartialEq, Eq)]
pub(super) struct PyCategoryLabelSelection {
    native: CategoryLabelSelection,
}

#[pymethods]
impl PyCategoryLabelSelection {
    #[new]
    #[pyo3(signature = (*, every=1, offset=0, endpoints="none"))]
    fn new(
        #[pyo3(from_py_with = crate::input::numeric_argument)] every: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] offset: usize,
        endpoints: &str,
    ) -> PyResult<Self> {
        Ok(Self {
            native: crate::owner::category_labels(every, offset, endpoints)?,
        })
    }
}

pub(super) fn apply(
    mut axis: Axis,
    order: Option<&Bound<'_, PyAny>>,
    overrides: Option<&Bound<'_, PyAny>>,
    selection: Option<&PyCategoryLabelSelection>,
    labels: Option<&PyLabels>,
) -> PyResult<Axis> {
    if let Some(order) = order {
        let keys = ordered_sequence(order)?
            .try_iter()?
            .map(|key| capture_key(&key?))
            .collect::<PyResult<Vec<_>>>()?;
        axis = axis.category_order(keys).map_err(native_error)?;
    }
    if let Some(overrides) = overrides {
        for pair in ordered_sequence(overrides)?.try_iter()? {
            let (key, label) = pair?.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            axis = axis
                .category_label(capture_key(&key)?, text_value(&label)?)
                .map_err(native_error)?;
        }
    }
    if let Some(selection) = selection {
        axis = axis
            .category_labels(selection.native.clone())
            .map_err(native_error)?;
    }
    if let Some(labels) = labels {
        axis = axis.labels(labels.native.clone()).map_err(native_error)?;
    }
    Ok(axis)
}
