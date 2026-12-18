//! Deterministic display-space collision policy for observation labels.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::{core, is_omitted, native_error, omitted};
use crate::input::numeric_argument;
use crate::values::elements::{extract_stroke_override, PyArrowStyle};
use crate::values::object_model::stroke_override_to_py;

fn direction(value: &str) -> PyResult<core::text::RepelDirection> {
    match value {
        "both" => Ok(core::text::RepelDirection::Both),
        "x" => Ok(core::text::RepelDirection::X),
        "y" => Ok(core::text::RepelDirection::Y),
        other => Err(PyValueError::new_err(format!(
            "repel direction must be 'both', 'x', or 'y'; got {other:?}"
        ))),
    }
}

fn direction_name(value: core::text::RepelDirection) -> &'static str {
    match value {
        core::text::RepelDirection::Both => "both",
        core::text::RepelDirection::X => "x",
        core::text::RepelDirection::Y => "y",
    }
}

fn failure(value: &str) -> PyResult<core::text::RepelFailure> {
    match value {
        "error" => Ok(core::text::RepelFailure::Error),
        "hide" => Ok(core::text::RepelFailure::Hide),
        other => Err(PyValueError::new_err(format!(
            "repel failure must be 'error' or 'hide'; got {other:?}"
        ))),
    }
}

fn failure_name(value: core::text::RepelFailure) -> &'static str {
    match value {
        core::text::RepelFailure::Error => "error",
        core::text::RepelFailure::Hide => "hide",
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "complete native label collision policy"
)]
fn assemble(
    direction: core::text::RepelDirection,
    box_padding_px: f64,
    point_padding_px: f64,
    min_leader_px: f64,
    max_iterations: usize,
    seed: u64,
    max_overlaps: Option<usize>,
    failure: core::text::RepelFailure,
    leader: core::style::StyleOverride<core::style::Stroke>,
    leader_arrow: Option<core::style::ArrowStyle>,
) -> PyResult<core::text::LabelRepel> {
    Ok(core::text::LabelRepel::default()
        .direction(direction)
        .box_padding_px(box_padding_px)
        .map_err(native_error)?
        .point_padding_px(point_padding_px)
        .map_err(native_error)?
        .min_leader_px(min_leader_px)
        .map_err(native_error)?
        .max_iterations(max_iterations)
        .map_err(native_error)?
        .seed(seed)
        .max_overlaps(max_overlaps)
        .failure(failure)
        .leader(leader)
        .leader_arrow(leader_arrow))
}

#[pyclass(
    name = "LabelRepel",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyLabelRepel {
    pub(crate) native: core::text::LabelRepel,
}

#[pymethods]
impl PyLabelRepel {
    #[new]
    #[pyo3(signature = (*, direction = "both", box_padding_px = 3.0, point_padding_px = 2.0, min_leader_px = 6.0, max_iterations = 2000, seed = 0, max_overlaps = None, failure = "error", leader = None, leader_arrow = None))]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete native label collision policy options"
    )]
    fn new(
        direction: &str,
        #[pyo3(from_py_with = numeric_argument)] box_padding_px: f64,
        #[pyo3(from_py_with = numeric_argument)] point_padding_px: f64,
        #[pyo3(from_py_with = numeric_argument)] min_leader_px: f64,
        #[pyo3(from_py_with = numeric_argument)] max_iterations: usize,
        #[pyo3(from_py_with = numeric_argument)] seed: u64,
        #[pyo3(from_py_with = numeric_argument)] max_overlaps: Option<usize>,
        failure: &str,
        leader: Option<&Bound<'_, PyAny>>,
        leader_arrow: Option<PyRef<'_, PyArrowStyle>>,
    ) -> PyResult<Self> {
        let leader = match leader {
            Some(value) => extract_stroke_override(value)?,
            None => core::style::StyleOverride::Inherited,
        };
        Ok(Self {
            native: assemble(
                self::direction(direction)?,
                box_padding_px,
                point_padding_px,
                min_leader_px,
                max_iterations,
                seed,
                max_overlaps,
                self::failure(failure)?,
                leader,
                leader_arrow.map(|value| value.native),
            )?,
        })
    }

    #[getter]
    fn direction(&self) -> &'static str {
        direction_name(self.native.get_direction())
    }

    #[getter]
    fn box_padding_px(&self) -> f64 {
        self.native.get_box_padding_px()
    }

    #[getter]
    fn point_padding_px(&self) -> f64 {
        self.native.get_point_padding_px()
    }

    #[getter]
    fn min_leader_px(&self) -> f64 {
        self.native.get_min_leader_px()
    }

    #[getter]
    fn max_iterations(&self) -> usize {
        self.native.get_max_iterations()
    }

    #[getter]
    fn seed(&self) -> u64 {
        self.native.get_seed()
    }

    #[getter]
    fn max_overlaps(&self) -> Option<usize> {
        self.native.get_max_overlaps()
    }

    #[getter]
    fn failure(&self) -> &'static str {
        failure_name(self.native.get_failure())
    }

    #[getter]
    fn leader(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        stroke_override_to_py(py, self.native.get_leader().clone())
    }

    #[getter]
    fn leader_arrow(&self) -> Option<PyArrowStyle> {
        self.native
            .get_leader_arrow()
            .map(|native| PyArrowStyle { native })
    }

    #[pyo3(signature = (*, direction = omitted(), box_padding_px = omitted(), point_padding_px = omitted(), min_leader_px = omitted(), max_iterations = omitted(), seed = omitted(), max_overlaps = omitted(), failure = omitted(), leader = omitted(), leader_arrow = omitted()),
        text_signature = "($self, *, direction=..., box_padding_px=..., point_padding_px=..., min_leader_px=..., max_iterations=..., seed=..., max_overlaps=..., failure=..., leader=..., leader_arrow=...)")]
    #[allow(
        clippy::too_many_arguments,
        reason = "each native policy option is independently omissible"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        direction: Py<PyAny>,
        box_padding_px: Py<PyAny>,
        point_padding_px: Py<PyAny>,
        min_leader_px: Py<PyAny>,
        max_iterations: Py<PyAny>,
        seed: Py<PyAny>,
        max_overlaps: Py<PyAny>,
        failure: Py<PyAny>,
        leader: Py<PyAny>,
        leader_arrow: Py<PyAny>,
    ) -> PyResult<Self> {
        let direction = &direction.into_bound(py);
        let box_padding_px = &box_padding_px.into_bound(py);
        let point_padding_px = &point_padding_px.into_bound(py);
        let min_leader_px = &min_leader_px.into_bound(py);
        let max_iterations = &max_iterations.into_bound(py);
        let seed = &seed.into_bound(py);
        let max_overlaps = &max_overlaps.into_bound(py);
        let failure = &failure.into_bound(py);
        let leader = &leader.into_bound(py);
        let leader_arrow = &leader_arrow.into_bound(py);
        let direction = if is_omitted(direction) {
            self.native.get_direction()
        } else {
            self::direction(direction.extract::<&str>()?)?
        };
        let box_padding_px = if is_omitted(box_padding_px) {
            self.native.get_box_padding_px()
        } else {
            numeric_argument(box_padding_px)?
        };
        let point_padding_px = if is_omitted(point_padding_px) {
            self.native.get_point_padding_px()
        } else {
            numeric_argument(point_padding_px)?
        };
        let min_leader_px = if is_omitted(min_leader_px) {
            self.native.get_min_leader_px()
        } else {
            numeric_argument(min_leader_px)?
        };
        let max_iterations = if is_omitted(max_iterations) {
            self.native.get_max_iterations()
        } else {
            numeric_argument(max_iterations)?
        };
        let seed = if is_omitted(seed) {
            self.native.get_seed()
        } else {
            numeric_argument(seed)?
        };
        let max_overlaps = if is_omitted(max_overlaps) {
            self.native.get_max_overlaps()
        } else {
            numeric_argument(max_overlaps)?
        };
        let failure = if is_omitted(failure) {
            self.native.get_failure()
        } else {
            self::failure(failure.extract::<&str>()?)?
        };
        let leader = if is_omitted(leader) {
            self.native.get_leader().clone()
        } else {
            extract_stroke_override(leader)?
        };
        let leader_arrow = if is_omitted(leader_arrow) {
            self.native.get_leader_arrow()
        } else if leader_arrow.is_none() {
            None
        } else {
            Some(leader_arrow.extract::<PyRef<'_, PyArrowStyle>>()?.native)
        };
        Ok(Self {
            native: assemble(
                direction,
                box_padding_px,
                point_padding_px,
                min_leader_px,
                max_iterations,
                seed,
                max_overlaps,
                failure,
                leader,
                leader_arrow,
            )?,
        })
    }
}
