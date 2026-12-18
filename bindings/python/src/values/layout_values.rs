//! Python values for native panel-tag rules and Canvas collection policies.

use lichtung_plot::layout::{
    AxisCollectionKind, CollectAxes, PanelTagKind, PanelTagSequence, ReadingDirection, TagNesting,
};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyString};

use super::data::{enum_member, enum_value};
use crate::input::numeric_argument;

const LAYOUT: &str = "lichtung_plot.layout";

fn choice_text(value: &Bound<'_, PyAny>, enum_name: &str) -> PyResult<String> {
    if value.is_instance_of::<PyString>() {
        value.extract::<String>()
    } else {
        enum_value(value, LAYOUT, enum_name)
    }
}

pub(crate) fn parse_reading_direction(value: &Bound<'_, PyAny>) -> PyResult<ReadingDirection> {
    match choice_text(value, "ReadingDirection")?.as_str() {
        "left_to_right" => Ok(ReadingDirection::LeftToRight),
        "right_to_left" => Ok(ReadingDirection::RightToLeft),
        _ => Err(PyValueError::new_err(
            "reading direction must be 'left_to_right' or 'right_to_left'",
        )),
    }
}

pub(crate) fn parse_tag_nesting(value: &Bound<'_, PyAny>) -> PyResult<TagNesting> {
    match choice_text(value, "TagNesting")?.as_str() {
        "flatten" => Ok(TagNesting::Flatten),
        "restart" => Ok(TagNesting::Restart),
        _ => Err(PyValueError::new_err(
            "tag nesting must be 'flatten' or 'restart'",
        )),
    }
}

pub(crate) fn parse_collect_axes(value: &Bound<'_, PyAny>) -> PyResult<CollectAxes> {
    match choice_text(value, "CollectAxes")?.as_str() {
        "none" => Ok(CollectAxes::None),
        "x" => Ok(CollectAxes::X),
        "y" => Ok(CollectAxes::Y),
        "both" => Ok(CollectAxes::Both),
        _ => Err(PyValueError::new_err(
            "collect axes must be one of 'none', 'x', 'y', 'both'",
        )),
    }
}

pub(crate) fn reading_direction_member(
    py: Python<'_>,
    value: ReadingDirection,
) -> PyResult<Py<PyAny>> {
    enum_member(
        py,
        LAYOUT,
        "ReadingDirection",
        match value {
            ReadingDirection::LeftToRight => "left_to_right",
            ReadingDirection::RightToLeft => "right_to_left",
        },
    )
}

pub(crate) fn tag_nesting_member(py: Python<'_>, value: TagNesting) -> PyResult<Py<PyAny>> {
    enum_member(
        py,
        LAYOUT,
        "TagNesting",
        match value {
            TagNesting::Flatten => "flatten",
            TagNesting::Restart => "restart",
        },
    )
}

pub(crate) fn collect_axes_member(py: Python<'_>, value: CollectAxes) -> PyResult<Py<PyAny>> {
    enum_member(
        py,
        LAYOUT,
        "CollectAxes",
        match value {
            CollectAxes::None => "none",
            CollectAxes::X => "x",
            CollectAxes::Y => "y",
            CollectAxes::Both => "both",
        },
    )
}

pub(crate) fn axis_collection_kind_member(
    py: Python<'_>,
    value: AxisCollectionKind,
) -> PyResult<Py<PyAny>> {
    enum_member(
        py,
        LAYOUT,
        "AxisCollectionKind",
        match value {
            AxisCollectionKind::Ticks => "ticks",
            AxisCollectionKind::Title => "title",
        },
    )
}

#[pyclass(
    name = "PanelTagSequence",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPanelTagSequence {
    pub(crate) native: PanelTagSequence,
}

impl PyPanelTagSequence {
    fn build(
        base: PanelTagSequence,
        prefix: &str,
        suffix: &str,
        start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut sequence = base.prefix(prefix).suffix(suffix);
        if let Some(direction) = direction {
            sequence = sequence.direction(parse_reading_direction(direction)?);
        }
        if let Some(nested) = nested {
            sequence = sequence.nested(parse_tag_nesting(nested)?);
        }
        let native = sequence.start(start).map_err(crate::native_error)?;
        Ok(Self { native })
    }
}

#[pymethods]
impl PyPanelTagSequence {
    #[staticmethod]
    #[pyo3(signature = (prefix = "", suffix = "", start = 1, direction = None, nested = None))]
    fn lower_alpha(
        prefix: &str,
        suffix: &str,
        #[pyo3(from_py_with = numeric_argument)] start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::build(
            PanelTagSequence::lower_alpha(),
            prefix,
            suffix,
            start,
            direction,
            nested,
        )
    }

    #[staticmethod]
    #[pyo3(signature = (prefix = "", suffix = "", start = 1, direction = None, nested = None))]
    fn upper_alpha(
        prefix: &str,
        suffix: &str,
        #[pyo3(from_py_with = numeric_argument)] start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::build(
            PanelTagSequence::upper_alpha(),
            prefix,
            suffix,
            start,
            direction,
            nested,
        )
    }

    #[staticmethod]
    #[pyo3(signature = (prefix = "", suffix = "", start = 1, direction = None, nested = None))]
    fn decimal(
        prefix: &str,
        suffix: &str,
        #[pyo3(from_py_with = numeric_argument)] start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::build(
            PanelTagSequence::decimal(),
            prefix,
            suffix,
            start,
            direction,
            nested,
        )
    }

    #[staticmethod]
    #[pyo3(signature = (prefix = "", suffix = "", start = 1, direction = None, nested = None))]
    fn lower_roman(
        prefix: &str,
        suffix: &str,
        #[pyo3(from_py_with = numeric_argument)] start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::build(
            PanelTagSequence::lower_roman(),
            prefix,
            suffix,
            start,
            direction,
            nested,
        )
    }

    #[staticmethod]
    #[pyo3(signature = (prefix = "", suffix = "", start = 1, direction = None, nested = None))]
    fn upper_roman(
        prefix: &str,
        suffix: &str,
        #[pyo3(from_py_with = numeric_argument)] start: usize,
        direction: Option<&Bound<'_, PyAny>>,
        nested: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::build(
            PanelTagSequence::upper_roman(),
            prefix,
            suffix,
            start,
            direction,
            nested,
        )
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native.kind() {
            PanelTagKind::LowerAlpha => "lower_alpha",
            PanelTagKind::UpperAlpha => "upper_alpha",
            PanelTagKind::Decimal => "decimal",
            PanelTagKind::LowerRoman => "lower_roman",
            PanelTagKind::UpperRoman => "upper_roman",
        }
    }

    #[getter]
    fn start(&self) -> usize {
        self.native.get_start()
    }

    #[getter]
    fn prefix(&self) -> &str {
        self.native.get_prefix()
    }

    #[getter]
    fn suffix(&self) -> &str {
        self.native.get_suffix()
    }

    #[getter]
    fn direction(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        reading_direction_member(py, self.native.get_direction())
    }

    #[getter]
    fn nested(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        tag_nesting_member(py, self.native.get_nested())
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPanelTagSequence>()
}
