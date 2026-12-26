//! Python binding helpers for bar entity width, baseline, gap and matrix inputs.

use lichtung_plot as core;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

use super::{
    array::Role,
    binding::{self, Direct, Source},
    columns, InputRoots,
};
use crate::values::data::{access, capture_axis_value, is_temporal_like};

fn looks_like_matrix(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if let Ok(array) = value.extract::<PyRef<'_, crate::values::data::PyNdArray>>() {
        return Ok(array.native.shape().len() > 1);
    }
    if crate::input::instance(value, "numpy", "ndarray")? {
        let rank: usize = value.getattr("ndim")?.extract()?;
        return Ok(rank > 1);
    }
    if crate::input::native_sequence(value) {
        let entries = crate::input::entries(value, "bar matrix")?;
        return Ok(entries
            .first()
            .is_some_and(|entry| crate::input::native_sequence(entry)));
    }
    Ok(false)
}

fn matrix_array(
    value: &Bound<'_, PyAny>,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::ArrayValues> {
    if let Ok(array) = value.extract::<PyRef<'_, crate::values::data::PyNdArray>>() {
        return match &array.native {
            core::data::ArrayValues::F64D2(values) => {
                Ok(core::data::ArrayValues::F64D2(values.clone()))
            }
            _ => Err(PyTypeError::new_err(format!(
                "{role} requires a rank-two numeric or duration NdArray"
            ))),
        };
    }
    let mut direct = Direct::new(value, Role::Numeric, role, roots, aliases)?;
    if direct.rank != 2 {
        return Err(PyTypeError::new_err(format!(
            "{role} requires a two-dimensional numeric array"
        )));
    }
    direct.bind_name(value.py(), roots, aliases)?;
    let matrix = direct.numeric()?;
    let shape = [matrix.nrows(), matrix.ncols()];
    let values = matrix.iter().copied().collect::<Vec<_>>();
    let array = core::data::NdArray::nullable(shape, values).map_err(crate::native_error)?;
    Ok(core::data::ArrayValues::F64D2(array))
}

fn selector_like(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyInt>()
        || value.is_instance_of::<PyFloat>()
    {
        return Ok(true);
    }
    if value.is_instance_of::<PyBool>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyDict>()
    {
        return Ok(false);
    }
    if crate::input::instance(value, "numpy", "integer")?
        || crate::input::instance(value, "numpy", "floating")?
    {
        return Ok(true);
    }
    Ok(super::selectors::description(value)?.is_some())
}

fn scalar_value(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyDict>()
        || value.is_instance_of::<PyList>()
        || value.is_instance_of::<PyTuple>()
    {
        return Ok(false);
    }
    if value.is_instance_of::<crate::input::PyCellValues>() {
        return Ok(false);
    }
    if binding::direct_container(value)? {
        return Ok(false);
    }
    if is_temporal_like(value)?
        || value.is_instance_of::<PyFloat>()
        || value.is_instance_of::<PyInt>()
    {
        return Ok(true);
    }
    if let Ok(axis) = value.extract::<PyRef<'_, access::PyAxisValues>>() {
        let _ = axis;
        return Ok(false);
    }
    if value.is_instance_of::<crate::values::data::PyNumericValues>()
        || value.is_instance_of::<crate::values::data::PyCategoryValues>()
        || value.is_instance_of::<crate::values::data::PyRawKeyValues>()
        || value.is_instance_of::<crate::values::data::PyDateValues>()
        || value.is_instance_of::<crate::values::data::PyTimeValues>()
        || value.is_instance_of::<crate::values::data::PyDurationValues>()
    {
        return Ok(false);
    }
    Ok(false)
}

fn capture_quantity(
    value: &Bound<'_, PyAny>,
    role: &'static str,
    source: Option<&Source<'_>>,
    allow_source: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::QuantityValues> {
    if let Ok(cells) = value.extract::<PyRef<'_, crate::input::PyCellValues>>() {
        return Ok(core::data::QuantityValues::Keyed(cells.native.clone()));
    }
    if looks_like_matrix(value)? {
        let array = matrix_array(value, role, roots, aliases)?;
        return Ok(core::data::QuantityValues::Matrix(array));
    }
    if allow_source {
        let selector = selector_like(value)?;
        if let Some(source) = source.filter(|_| selector) {
            if let Some(selected) = source.resolve(value)? {
                if selected.collection {
                    return Err(PyTypeError::new_err(format!(
                        "{role} requires one variable, not a collection"
                    )));
                }
                let axis = columns::axis(Some(source), value, role, roots, aliases)?;
                return Ok(core::data::QuantityValues::Vector(axis));
            }
        }
    }
    if scalar_value(value)? {
        let scalar = capture_axis_value(value)?;
        return Ok(core::data::QuantityValues::Scalar(scalar));
    }
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(format!(
            "{role} does not accept a Boolean value"
        )));
    }
    let axis = columns::axis(source, value, role, roots, aliases)?;
    Ok(core::data::QuantityValues::Vector(axis))
}

pub(crate) fn direct_quantity(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<core::data::QuantityValues> {
    let mut roots = InputRoots::default();
    let mut aliases = Vec::new();
    capture_quantity(value, role, None, false, &mut roots, &mut aliases)
}

fn capture_width(
    unit: &str,
    value: &Bound<'_, PyAny>,
    source: Option<&Source<'_>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::plots::MarkWidth> {
    if unit == "native" {
        if let Ok(width) = value.extract::<PyRef<'_, crate::values::bar::PyMarkWidth>>() {
            return Ok(width.native.clone());
        }
        return Err(PyTypeError::new_err("expected MarkWidth"));
    }
    let allow_source = unit == "data"
        || (matches!(unit, "duration" | "px")
            && (value.is_instance_of::<pyo3::types::PyString>()
                || super::selectors::description(value)?.is_some()));
    let quantity = capture_quantity(
        value,
        "bar_width",
        source.filter(|_| allow_source),
        allow_source,
        roots,
        aliases,
    )?;
    let width = match unit {
        "slot" => core::plots::MarkWidth::slot(quantity),
        "data" => core::plots::MarkWidth::data(quantity),
        "duration" => core::plots::MarkWidth::duration(quantity),
        "px" => core::plots::MarkWidth::px(quantity),
        other => {
            return Err(PyTypeError::new_err(format!(
                "unknown bar width unit {other:?}"
            )))
        }
    };
    width.map_err(crate::native_error)
}

fn capture_baseline(
    value: &Bound<'_, PyAny>,
    source: Option<&Source<'_>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::plots::Baseline> {
    if let Ok(baseline) = value.extract::<PyRef<'_, crate::values::bar::PyBaseline>>() {
        return Ok(baseline.native.clone());
    }
    if let Ok(quantity) = value.cast::<crate::values::units::PyQuantity>() {
        return Ok(core::plots::Baseline::quantity(&quantity.get().0));
    }
    if let Some(source) = source {
        if selector_like(value)? {
            if let Some(selected) = source.resolve(value)? {
                if selected.collection {
                    return Err(PyTypeError::new_err(
                        "baseline requires one variable, not a collection",
                    ));
                }
                let axis = columns::axis(Some(source), value, "baseline", roots, aliases)?;
                return Ok(core::plots::Baseline::values(axis));
            }
        }
    }
    if scalar_value(value)? {
        return Ok(core::plots::Baseline::constant(capture_axis_value(value)?));
    }
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(
            "baseline does not accept a Boolean value",
        ));
    }
    let quantity = capture_quantity(value, "baseline", source, true, roots, aliases)?;
    Ok(core::plots::Baseline::values(quantity))
}

fn capture_spacing(
    unit: &str,
    value: &Bound<'_, PyAny>,
    source: Option<&Source<'_>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::plots::BarSpacing> {
    if unit == "native" {
        if let Ok(spacing) = value.extract::<PyRef<'_, crate::values::bar::PyBarSpacing>>() {
            return Ok(spacing.native.clone());
        }
        if let Ok(text) = value.extract::<&str>() {
            return match text {
                "comfort" => Ok(core::plots::BarSpacing::Comfort),
                "compact" => Ok(core::plots::BarSpacing::Compact),
                other => Err(PyTypeError::new_err(format!(
                    "spacing must be comfort, compact or a gap declaration; got {other:?}"
                ))),
            };
        }
        return Err(PyTypeError::new_err("expected BarSpacing"));
    }
    let allow_source = unit == "data"
        || (matches!(unit, "duration" | "px")
            && (value.is_instance_of::<pyo3::types::PyString>()
                || super::selectors::description(value)?.is_some()));
    let quantity = capture_quantity(
        value,
        "bar_spacing",
        source.filter(|_| allow_source),
        allow_source,
        roots,
        aliases,
    )?;
    let spacing = match unit {
        "fraction" => core::plots::BarSpacing::gap_fraction(quantity),
        "data" => core::plots::BarSpacing::gap_data(quantity),
        "duration" => core::plots::BarSpacing::gap_duration(quantity),
        "px" => core::plots::BarSpacing::gap_px(quantity),
        other => {
            return Err(PyTypeError::new_err(format!(
                "unknown bar spacing unit {other:?}"
            )))
        }
    };
    spacing.map_err(crate::native_error)
}

pub(crate) fn capture_matrix(
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::NdArray<f64, 2>> {
    if let Ok(array) = value.extract::<PyRef<'_, crate::values::data::PyNdArray>>() {
        if let core::data::ArrayValues::F64D2(values) = &array.native {
            return Ok(values.clone());
        }
        return Err(PyTypeError::new_err(
            "bar matrix values require a rank-two numeric NdArray",
        ));
    }
    let mut direct = Direct::new(value, Role::Numeric, "heights", roots, aliases)?;
    if direct.rank != 2 {
        return Err(PyTypeError::new_err(
            "bar matrix values require a two-dimensional numeric array",
        ));
    }
    direct.bind_name(value.py(), roots, aliases)?;
    let matrix = direct.numeric()?;
    let shape = [matrix.nrows(), matrix.ncols()];
    let mut flat = Vec::with_capacity(shape[0].saturating_mul(shape[1]));
    for row in 0..shape[0] {
        for column in 0..shape[1] {
            let value = matrix
                .get((row, column))
                .copied()
                .flatten()
                .ok_or_else(|| {
                    crate::data_error(format!(
                        "bar matrix contains a missing value at row {row}, column {column}"
                    ))
                })?;
            flat.push(value);
        }
    }
    core::data::NdArray::new(shape, flat).map_err(crate::native_error)
}

fn with_source<T>(
    roots: &InputRoots,
    py: Python<'_>,
    bind: impl FnOnce(Option<&Source<'_>>, &mut InputRoots, &mut Vec<(String, String)>) -> PyResult<T>,
) -> PyResult<(T, InputRoots)> {
    let mut staged = roots.stage(py)?;
    let source_obj = staged.source.as_ref().map(|source| source.clone_ref(py));
    let source = source_obj
        .as_ref()
        .map(|source| Source::new(source.bind(py)))
        .transpose()?;
    let mut aliases = Vec::new();
    let value = bind(source.as_ref(), &mut staged, &mut aliases)?;
    Ok((value, staged))
}

pub(crate) fn from_roots_width(
    roots: &InputRoots,
    py: Python<'_>,
    unit: &str,
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::plots::MarkWidth, InputRoots)> {
    with_source(roots, py, |source, roots, aliases| {
        capture_width(unit, value, source, roots, aliases)
    })
}

pub(crate) fn from_roots_baseline(
    roots: &InputRoots,
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::plots::Baseline, InputRoots)> {
    with_source(roots, py, |source, roots, aliases| {
        capture_baseline(value, source, roots, aliases)
    })
}

pub(crate) fn from_roots_spacing(
    roots: &InputRoots,
    py: Python<'_>,
    unit: &str,
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::plots::BarSpacing, InputRoots)> {
    with_source(roots, py, |source, roots, aliases| {
        capture_spacing(unit, value, source, roots, aliases)
    })
}
