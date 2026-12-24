//! Shared distribution policies for plot owners and immutable statistics.
use crate::{callbacks::CallbackRoots, input, values};
use core::stats::{
    DensityBoundary, DistributionNormalization as Norm, DistributionScope as Scope, SupportNorm,
};
use lichtung_plot as core;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyString};

pub(crate) fn get_scope(py: Python<'_>, scope: &Scope) -> PyResult<Py<PyAny>> {
    let name = match scope {
        Scope::Group => "group",
        Scope::Panel => "panel",
        Scope::Plot => "plot",
        Scope::By(by) => {
            return Ok(values::data::access::dimension_tuple(py, by.dimensions())?
                .into_any()
                .unbind())
        }
        _ => return Err(PyValueError::new_err("unsupported distribution scope")),
    };
    Ok(PyString::new(py, name).into_any().unbind())
}

pub(crate) fn scope(scope: Option<&str>, by: Option<&Bound<'_, PyAny>>) -> PyResult<Scope> {
    let policy = match (scope, by) {
        (Some("group"), None) => Scope::Group,
        (Some("panel"), None) => Scope::Panel,
        (Some("plot"), None) => Scope::Plot,
        (None, Some(by)) => {
            Scope::by(values::data::access::group_dimensions(by)?).map_err(crate::native_error)?
        }
        _ => {
            return Err(PyValueError::new_err(
                "distribution scope requires group, panel, plot, or by alone",
            ))
        }
    };
    Ok(policy)
}

pub(crate) fn get_normalization(py: Python<'_>, policy: &Norm) -> PyResult<Py<PyAny>> {
    let name = match policy {
        Norm::WithinGroup => "within_group",
        Norm::WithinPanel => "within_panel",
        Norm::Pooled => "pooled",
        Norm::By(by) => {
            return Ok(values::data::access::dimension_tuple(py, by.dimensions())?
                .into_any()
                .unbind())
        }
        _ => return Err(PyValueError::new_err("unsupported normalization")),
    };
    Ok(PyString::new(py, name).into_any().unbind())
}

pub(crate) fn normalization(scope: Option<&str>, by: Option<&Bound<'_, PyAny>>) -> PyResult<Norm> {
    let policy = match (scope, by) {
        (Some("within_group"), None) => Norm::WithinGroup,
        (Some("within_panel"), None) => Norm::WithinPanel,
        (Some("pooled"), None) => Norm::Pooled,
        (None, Some(by)) => {
            Norm::by(values::data::access::group_dimensions(by)?).map_err(crate::native_error)?
        }
        _ => {
            return Err(PyValueError::new_err(
                "normalization requires within_group, within_panel, pooled, or by alone",
            ))
        }
    };
    Ok(policy)
}

pub(crate) fn get_boundary(value: DensityBoundary) -> PyResult<&'static str> {
    match value {
        core::stats::DensityBoundary::Reflect => Ok("reflect"),
        core::stats::DensityBoundary::Truncate => Ok("truncate"),
        _ => Err(PyValueError::new_err("unsupported density boundary")),
    }
}

pub(crate) fn boundary(boundary: &str) -> PyResult<DensityBoundary> {
    let policy = match boundary {
        "truncate" => core::stats::DensityBoundary::Truncate,
        "reflect" => core::stats::DensityBoundary::Reflect,
        _ => {
            return Err(PyValueError::new_err(
                "density boundary must be truncate or reflect",
            ))
        }
    };
    Ok(policy)
}

pub(crate) fn get_support_norm(value: SupportNorm) -> PyResult<&'static str> {
    match value {
        core::stats::SupportNorm::WholeDensity => Ok("whole_density"),
        core::stats::SupportNorm::WithinSupport => Ok("within_support"),
        _ => Err(PyValueError::new_err("unsupported density normalization")),
    }
}

pub(crate) fn support_norm(norm: &str) -> PyResult<SupportNorm> {
    let policy = match norm {
        "whole_density" => core::stats::SupportNorm::WholeDensity,
        "within_support" => core::stats::SupportNorm::WithinSupport,
        _ => {
            return Err(PyValueError::new_err(
                "density support_norm must be whole_density or within_support",
            ))
        }
    };
    Ok(policy)
}

pub(crate) fn support(support: &Bound<'_, PyAny>) -> PyResult<Option<(f64, f64)>> {
    let limits = if support.is_none() {
        None
    } else {
        let (lower, upper) = support.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
        Some((
            input::numeric_argument::<f64>(&lower)?,
            input::numeric_argument::<f64>(&upper)?,
        ))
    };
    Ok(limits)
}

pub(crate) fn grid(grid: &Bound<'_, PyAny>) -> PyResult<core::data::EvaluationGrid> {
    let points = if let Ok(grid) = grid.cast::<values::data::access::PyEvaluationGrid>() {
        grid.get().native.clone()
    } else {
        core::data::EvaluationGrid::points(input::direct_axis(grid)?)
    };
    Ok(points)
}

pub(crate) fn kernel(kernel: &Bound<'_, PyAny>) -> PyResult<(core::stats::Kernel, CallbackRoots)> {
    let (kernel, roots) = if let Ok(f) = kernel.extract::<PyRef<'_, values::PyKernelFunction>>() {
        f.snapshot(kernel.py())?
    } else {
        let name = if let Ok(s) = kernel.extract::<String>() {
            s
        } else {
            values::data::enum_value(kernel, "lichtung_plot.stats", "Kernel")?
        };
        let kind = match name.as_str() {
            "gaussian" => core::stats::Kernel::Gaussian,
            "epanechnikov" => core::stats::Kernel::Epanechnikov,
            "triangular" => core::stats::Kernel::Triangular,
            "uniform" => core::stats::Kernel::Uniform,
            _ => {
                return Err(PyValueError::new_err(
                    "kernel must be one of: gaussian epanechnikov triangular uniform",
                ))
            }
        };
        (kind, Vec::new())
    };
    Ok((kernel, roots))
}
