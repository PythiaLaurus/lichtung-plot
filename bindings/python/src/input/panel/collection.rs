//! Declaration-time handoff to the ordinary wide constructor.
use super::{binding, InputRoots, PanelInputs, Source};
use crate::values::data::{access, PyCategoryValues, PyNumericValues, PyPanelData};
use lichtung_plot::data::{AxisValues, CapturedValue};
use lichtung_plot::recipe::BindingRequirement;
use pyo3::prelude::*;

// A wide constructor declares its roles once over the empty column schema.
// Only actual panel projections expand rows into cells.
#[pyclass(skip_from_py_object)]
pub(crate) struct PreparedColumns(pub(in crate::input) Option<binding::Y>);

pub(super) fn is_collection(kind: &str) -> bool {
    matches!(kind, "collection" | "rectangle" | "discover")
}

fn selected(
    inputs: PanelInputs,
    region: Option<&str>,
    req: Option<&BindingRequirement>,
    source: &Source<'_>,
    selected: binding::Selected,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<(PanelInputs, binding::Y)> {
    let discovery = matches!(
        selected.selector,
        lichtung_plot::data::BindingSelector::NumericOnly
    );
    let mut series = binding::selected_series(source, selected, discovery, roots, aliases)?;
    let (origin, columns) = series.take_columns()?;
    let inputs = inputs
        .with_collection(region, req, origin, columns)
        .map_err(crate::native_error)?;
    Ok((inputs, series))
}

pub(super) fn scope<'a>(
    region: Option<&'a str>,
    req: &'a BindingRequirement,
) -> PyResult<Option<&'a str>> {
    let child = req.collection_region();
    if region.is_some() && req.role() == "plot.input.grid.fill" {
        return Err(crate::data_error("grid projection requires a facet draw"));
    }
    if region.is_some() && child.is_some() {
        return Err(pyo3::exceptions::PyTypeError::new_err(
            "a regional draw requires a single scientific area",
        ));
    }
    Ok(region.or(child))
}

pub(super) fn capture(
    inputs: &mut PanelInputs,
    region: Option<&str>,
    collections: Vec<(&BindingRequirement, binding::Selected)>,
    source: &Source<'_>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<()> {
    for (req, selection) in collections {
        (*inputs, _) = selected(
            std::mem::take(inputs),
            scope(region, req)?,
            Some(req),
            source,
            selection,
            roots,
            aliases,
        )?;
    }
    Ok(())
}

pub(super) fn prepare(
    inputs: PanelInputs,
    source: Option<&Source<'_>>,
    selector: &Bound<'_, PyAny>,
    kind: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<(PanelInputs, binding::Y)> {
    if kind == "rectangle" {
        let (origin, columns, schema) = binding::direct_columns(source, selector, roots, aliases)?;
        return Ok((
            inputs
                .with_collection(None, None, origin, columns)
                .map_err(crate::native_error)?,
            schema,
        ));
    }
    let source =
        source.ok_or_else(|| crate::data_error("column selection requires a source table"))?;
    let selection = if kind == "discover" {
        source.discover()?
    } else {
        source
            .resolve(selector)?
            .filter(|s| s.collection)
            .ok_or_else(|| pyo3::exceptions::PyTypeError::new_err("expected a column collection"))?
    };
    selected(inputs, None, None, source, selection, roots, aliases)
}

#[pyclass(frozen, skip_from_py_object)]
pub(crate) struct PreparedTemporal(pub(in crate::input) AxisValues);

#[pymethods]
impl PreparedColumns {
    // Native vectors normally supply cells. Here the scalar directory is
    // explicitly row-scoped, including when the collection has width one.
    fn __call__(
        &self,
        panel: &PyPanelData,
        key: &Bound<'_, PyAny>,
        axis: bool,
    ) -> PyResult<Py<PyAny>> {
        let panel = &panel.native;
        let series = self
            .0
            .as_ref()
            .ok_or_else(|| crate::data_error("panel columns were already consumed"))?;
        let width = series.origin().selected_shape()[1];
        let selector = access::selector(key)?;
        let py = key.py();
        if !axis {
            let native = panel
                .category(selector)
                .and_then(|v| v.repeat_rows(width))
                .map_err(crate::native_error)?;
            return Ok(Py::new(py, PyCategoryValues { native })?.into_any());
        }
        let value = panel
            .values(selector)
            .and_then(|v| v.axis())
            .map_err(crate::native_error)?;
        if let AxisValues::Numeric(v) = value {
            let native = v.repeat_rows(width).map_err(crate::native_error)?;
            return Ok(Py::new(py, PyNumericValues { native })?.into_any());
        }
        let value = value
            .repeat_rows(width)
            .map_err(crate::native_error)?
            .row_scoped();
        Ok(Py::new(py, PreparedTemporal(value))?.into_any())
    }
}
