//! Immutable Python configuration values backed only by complete native values.

mod alpha;
pub(crate) mod bar;
pub(crate) mod bins;
pub(crate) mod color_scales;
pub(crate) mod component;
pub(crate) mod composition;
pub(crate) mod connection;
pub(crate) mod curve;
pub(crate) mod cvd;
pub(crate) mod data;
pub(crate) mod distribution;
pub(crate) mod elements;
pub(crate) mod error_arms;
mod font;
mod guides;
mod histogram;
pub(crate) mod intervals;
mod labels;
pub(crate) mod layout_report;
pub(crate) mod layout_values;
pub(crate) mod moves;
pub(crate) mod normal_metric;
pub(crate) mod numeric;
pub(crate) mod object_model;
pub(crate) mod placement;
pub(crate) mod policy;
mod position;
pub(crate) mod results;
mod scientific;
pub(crate) mod significance;
pub(crate) mod table;
mod text;
pub(crate) mod text_owners;
mod theme;
mod track;
pub(crate) mod units;

pub(crate) use alpha::{PyAlphaEncoding, PyAlphaMapping};
pub(crate) use guides::{
    parse_legend_content, LegendContentRoots, PyLegend, PyLegendContent, PyLegendEntry,
    PyLegendGroup, PyLegendSymbol,
};
pub(crate) use histogram::{PyHistogramGeometry, PyRaincloudGeometry};
pub(crate) use labels::PyLabels;
pub(crate) use layout_values::PyPanelTagSequence;
pub(crate) use policy::{
    extract_categorical_color_scale, extract_continuous_color_scale, PyCategoricalColorMap,
    PyCategoricalColorScale, PyColorDomain, PyContinuousColorScale, PyInteractionStyle,
    PySignificanceMarkStyle,
};
pub(crate) use position::{PyTextCoordinate, PyTextPosition};
pub(crate) use scientific::{
    bandwidth, error_bar, error_bar_value, function_value, kernel_config, kernel_object, summary,
    summary_value, PyBandwidth, PyBootstrap, PyConfidenceInterval, PyKernelFunction,
    PyPercentileInterval, PyStandardDeviation, PyStandardError,
};
pub(crate) use text::metrics::{PyTextMetrics, PyTextTarget};
pub(crate) use text::{
    text_intent, text_syntax, text_value, PyFormulaBox, PyLabelRepel, PyText, PyTextLayout,
    TextIntent,
};
pub(crate) use theme::{PyColor, PyInsets, PyOpaqueColor, PyTextTheme, PyTheme};
pub(crate) use track::PyTrackSize;

use pyo3::exceptions::PyMemoryError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyByteArray, PyBytes, PySequence, PyString};

pub(crate) fn ordered_sequence<'a, 'py>(
    value: &'a Bound<'py, PyAny>,
) -> PyResult<&'a Bound<'py, PySequence>> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>()
    {
        return Err(pyo3::exceptions::PyTypeError::new_err(
            "expected an ordered sequence, not a string or bytes",
        ));
    }
    Ok(value.cast::<PySequence>()?)
}

pub(crate) fn map_ordered_sequence<'py, T>(
    value: &Bound<'py, PyAny>,
    mut convert: impl FnMut(&Bound<'py, PyAny>) -> PyResult<T>,
) -> PyResult<Vec<T>> {
    let sequence = ordered_sequence(value)?;
    let length = sequence.len()?;
    let mut mapped = Vec::new();
    mapped
        .try_reserve(length)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in sequence.try_iter()? {
        let item = item?;
        let converted = convert(&item)?;
        mapped
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        mapped.push(converted);
    }
    Ok(mapped)
}

/// A private boundary marker, never retained by a configuration value.
#[pyclass(frozen)]
struct Omitted;

static OMITTED: PyOnceLock<Py<Omitted>> = PyOnceLock::new();

pub(crate) fn omitted() -> Py<PyAny> {
    Python::attach(|py| {
        OMITTED
            .get(py)
            .expect("configuration values are registered before calls")
            .clone_ref(py)
            .into_any()
    })
}

pub(crate) fn is_omitted(value: &Bound<'_, PyAny>) -> bool {
    OMITTED
        .get(value.py())
        .is_some_and(|omitted| value.is(omitted.bind(value.py())))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    OMITTED.get_or_try_init(m.py(), || Py::new(m.py(), Omitted))?;
    bar::register(m)?;
    error_arms::register(m)?;
    m.add_class::<PyTheme>()?;
    m.add_class::<PyLabels>()?;
    m.add_class::<PyTextTheme>()?;
    theme::register_components(m)?;
    font::register(m)?;
    guides::register(m)?;
    m.add_class::<PyText>()?;
    m.add_class::<PyTextLayout>()?;
    text::register_components(m)?;
    text_owners::register(m)?;
    numeric::register(m)?;
    normal_metric::register(m)?;
    curve::register(m)?;
    scientific::register(m)?;
    policy::register(m)?;
    cvd::register(m)?;
    color_scales::register(m)?;
    alpha::register(m)?;
    data::register(m)?;
    elements::register(m)?;
    m.add_class::<component::PyPlotComponent>()?;
    object_model::register(m)?;
    layout_report::register(m)?;
    layout_values::register(m)?;
    composition::register(m)?;
    placement::register(m)?;
    significance::register(m)?;
    histogram::register(m)?;
    results::register(m)?;
    position::register(m)?;
    track::register(m)?;
    units::register(m)?;
    table::register(m)
}
