//! Read-only local and placed geometry from native text metrics.

use crate::values::{
    data::access::PyElementRef,
    layout_report::PyRect,
    numeric::coords::{PyAxisRef, PyScaleRef},
};
use lichtung_plot::{
    text::{PathTextMetrics, PathTextUnit},
    TextLineMetrics, TextMetrics, TextTarget,
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

/// A layout text slot or an element reference in a frozen Output.
#[pyclass(
    name = "TextTarget",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(crate) struct PyTextTarget {
    native: TextTarget,
}

impl PyTextTarget {
    pub(crate) fn extract_native(value: &Bound<'_, PyAny>) -> PyResult<TextTarget> {
        if let Ok(target) = value.cast::<Self>() {
            return Ok(target.get().native.clone());
        }
        if let Ok(reference) = value.cast::<PyElementRef>() {
            return Ok(TextTarget::from(&reference.get().native));
        }
        Err(PyTypeError::new_err("expected a TextTarget or ElementRef"))
    }
}

#[pymethods]
impl PyTextTarget {
    #[staticmethod]
    fn element(reference: &PyElementRef) -> Self {
        Self {
            native: TextTarget::from(&reference.native),
        }
    }

    #[staticmethod]
    fn title() -> Self {
        Self {
            native: TextTarget::title(),
        }
    }

    #[staticmethod]
    fn subtitle() -> Self {
        Self {
            native: TextTarget::subtitle(),
        }
    }

    #[staticmethod]
    fn caption() -> Self {
        Self {
            native: TextTarget::caption(),
        }
    }

    #[staticmethod]
    fn facet_strip(#[pyo3(from_py_with = crate::input::numeric_argument)] index: usize) -> Self {
        Self {
            native: TextTarget::facet_strip(index),
        }
    }

    #[staticmethod]
    fn axis_title(axis: &PyAxisRef) -> Self {
        Self {
            native: TextTarget::axis_title(axis.native.clone()),
        }
    }

    #[staticmethod]
    fn tick_label(
        axis: &PyAxisRef,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::tick_label(axis.native.clone(), index),
        }
    }

    #[staticmethod]
    fn minor_tick_label(
        axis: &PyAxisRef,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::minor_tick_label(axis.native.clone(), index),
        }
    }

    #[staticmethod]
    fn axis_explanation(axis: &PyAxisRef) -> Self {
        Self {
            native: TextTarget::axis_explanation(axis.native.clone()),
        }
    }

    #[staticmethod]
    fn minor_tick_explanation(axis: &PyAxisRef) -> Self {
        Self {
            native: TextTarget::minor_tick_explanation(axis.native.clone()),
        }
    }

    #[staticmethod]
    fn time_context(axis: &PyAxisRef) -> Self {
        Self {
            native: TextTarget::time_context(axis.native.clone()),
        }
    }

    #[staticmethod]
    fn guide_title(#[pyo3(from_py_with = crate::input::numeric_argument)] section: usize) -> Self {
        Self {
            native: TextTarget::guide_title(section),
        }
    }

    #[staticmethod]
    fn guide_entry(
        #[pyo3(from_py_with = crate::input::numeric_argument)] section: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] entry: usize,
    ) -> Self {
        Self {
            native: TextTarget::guide_entry(section, entry),
        }
    }

    #[staticmethod]
    fn guide_number(
        #[pyo3(from_py_with = crate::input::numeric_argument)] section: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::guide_number(section, index),
        }
    }

    #[staticmethod]
    fn guide_explanation(
        #[pyo3(from_py_with = crate::input::numeric_argument)] section: usize,
    ) -> Self {
        Self {
            native: TextTarget::guide_explanation(section),
        }
    }

    #[staticmethod]
    fn guide_missing(
        #[pyo3(from_py_with = crate::input::numeric_argument)] section: usize,
    ) -> Self {
        Self {
            native: TextTarget::guide_missing(section),
        }
    }

    #[staticmethod]
    fn scale_title(scale: &PyScaleRef) -> Self {
        Self {
            native: TextTarget::scale_title(scale.native.clone()),
        }
    }

    #[staticmethod]
    fn scale_entry(
        scale: &PyScaleRef,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::scale_entry(scale.native.clone(), index),
        }
    }

    #[staticmethod]
    fn scale_number(
        scale: &PyScaleRef,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::scale_number(scale.native.clone(), index),
        }
    }

    #[staticmethod]
    fn scale_explanation(scale: &PyScaleRef) -> Self {
        Self {
            native: TextTarget::scale_explanation(scale.native.clone()),
        }
    }

    #[staticmethod]
    fn scale_combination(scale: &PyScaleRef) -> Self {
        Self {
            native: TextTarget::scale_combination(scale.native.clone()),
        }
    }

    #[staticmethod]
    fn panel_annotation(
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: TextTarget::panel_annotation(index),
        }
    }

    #[staticmethod]
    fn value_explanation() -> Self {
        Self {
            native: TextTarget::value_explanation(),
        }
    }

    #[staticmethod]
    fn column_header(
        #[pyo3(from_py_with = crate::input::numeric_argument)] start_column: usize,
    ) -> Self {
        Self {
            native: TextTarget::column_header(start_column),
        }
    }

    #[staticmethod]
    fn row_header(#[pyo3(from_py_with = crate::input::numeric_argument)] start_row: usize) -> Self {
        Self {
            native: TextTarget::row_header(start_row),
        }
    }

    #[staticmethod]
    fn row_title(#[pyo3(from_py_with = crate::input::numeric_argument)] row: usize) -> Self {
        Self {
            native: TextTarget::row_title(row),
        }
    }

    #[staticmethod]
    fn text_panel_title() -> Self {
        Self {
            native: TextTarget::text_panel_title(),
        }
    }

    #[staticmethod]
    fn text_panel_body() -> Self {
        Self {
            native: TextTarget::text_panel_body(),
        }
    }
}

type Point = (f64, f64);
type PageBaseline = (Point, Point);

/// A rigid unit in visual pen order, including whitespace.
#[pyclass(
    name = "PathTextUnit",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyPathTextUnit(PathTextUnit);

#[pymethods]
impl PyPathTextUnit {
    #[getter]
    fn advance(&self) -> f64 {
        self.0.advance()
    }
    #[getter]
    fn interval(&self) -> (f64, f64) {
        self.0.interval()
    }
    #[getter]
    fn tangent(&self) -> Point {
        self.0.tangent()
    }
    #[getter]
    fn page_baseline(&self) -> PageBaseline {
        self.0.page_baseline().into()
    }
}

/// One line's frozen placement on the directed offset baseline, in CSS pixels.
#[pyclass(
    name = "PathTextMetrics",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyPathTextMetrics(PathTextMetrics);

#[pymethods]
impl PyPathTextMetrics {
    #[getter]
    fn part(&self) -> usize {
        self.0.part()
    }
    #[getter]
    fn source_contour(&self) -> usize {
        self.0.source_contour()
    }
    #[getter]
    fn length(&self) -> f64 {
        self.0.length()
    }
    #[getter]
    fn is_closed(&self) -> bool {
        self.0.is_closed()
    }
    #[getter]
    fn interval(&self) -> (f64, f64) {
        self.0.interval()
    }
    #[getter]
    fn page_samples(&self) -> (Point, Point, Point) {
        self.0.page_samples().into()
    }
    #[getter]
    fn tangent(&self) -> Point {
        self.0.tangent()
    }
    #[getter]
    fn is_flipped(&self) -> bool {
        self.0.is_flipped()
    }
    #[getter]
    fn units<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0.units().iter().copied().map(PyPathTextUnit))
    }
}

/// One line in the aligned block's local CSS coordinates.
#[pyclass(
    name = "TextLineMetrics",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyTextLineMetrics {
    native: TextLineMetrics,
}

#[pymethods]
impl PyTextLineMetrics {
    #[getter]
    fn path(&self) -> Option<PyPathTextMetrics> {
        self.native.path().cloned().map(PyPathTextMetrics)
    }
    #[getter]
    fn advance(&self) -> f64 {
        self.native.advance()
    }
    #[getter]
    fn logical_bounds(&self) -> PyRect {
        PyRect {
            native: self.native.logical_bounds(),
        }
    }
    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn baseline(&self) -> f64 {
        self.native.baseline()
    }
    /// Pen origin and end of advance on the page, before clipping.
    #[getter]
    fn page_baseline(&self) -> Option<PageBaseline> {
        self.native.page_baseline().map(Into::into)
    }
}

/// Selected text geometry, including page coordinates when read from Output.
#[pyclass(
    name = "TextMetrics",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(crate) struct PyTextMetrics {
    pub(crate) native: TextMetrics,
}

#[pymethods]
impl PyTextMetrics {
    #[getter]
    fn path(&self) -> Option<PyPathTextMetrics> {
        self.native.path().cloned().map(PyPathTextMetrics)
    }
    #[getter]
    fn lines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .lines()
                .iter()
                .cloned()
                .map(|native| PyTextLineMetrics { native }),
        )
    }
    #[getter]
    fn line_count(&self) -> usize {
        self.native.line_count()
    }
    #[getter]
    fn is_hidden(&self) -> bool {
        self.native.is_hidden()
    }
    #[getter]
    fn logical_bounds(&self) -> PyRect {
        PyRect {
            native: self.native.logical_bounds(),
        }
    }
    #[getter]
    fn text_ink_bounds(&self) -> Option<PyRect> {
        self.native
            .text_ink_bounds()
            .map(|native| PyRect { native })
    }
    #[getter]
    fn frame_bounds(&self) -> Option<PyRect> {
        self.native.frame_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn page_logical_bounds(&self) -> Option<PyRect> {
        self.native
            .page_logical_bounds()
            .map(|native| PyRect { native })
    }
    #[getter]
    fn page_text_ink_bounds(&self) -> Option<PyRect> {
        self.native
            .page_text_ink_bounds()
            .map(|native| PyRect { native })
    }
    #[getter]
    fn page_ink_bounds(&self) -> Option<PyRect> {
        self.native
            .page_ink_bounds()
            .map(|native| PyRect { native })
    }
    #[getter]
    fn visible_bounds(&self) -> Option<PyRect> {
        self.native.visible_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }
    #[getter]
    fn first_baseline(&self) -> Option<f64> {
        self.native.first_baseline()
    }
    #[getter]
    fn last_baseline(&self) -> Option<f64> {
        self.native.last_baseline()
    }
    #[getter]
    fn font_size(&self) -> f64 {
        self.native.font_size()
    }
}
