//! Python values for native table cell style declarations.

use lichtung_plot::{
    layout::Insets,
    plots::{CellSide, CellStyle},
    style::{Paint, Stroke, StyleOverride},
    text::TextAlignment,
    theme::TextTheme,
};
use pyo3::{exceptions::PyValueError, prelude::*};

use super::super::{
    data::enum_value,
    elements::{extract_fill_override, extract_stroke_override},
    is_omitted,
    object_model::{paint_override_to_py, stroke_override_to_py},
    omitted,
    theme::{parse_insets, PyInsets},
    PyTextTheme,
};

const PLOTS: &str = "lichtung_plot.plots";
const SIDES: [CellSide; 4] = [
    CellSide::Top,
    CellSide::Right,
    CellSide::Bottom,
    CellSide::Left,
];

#[derive(Clone, Default)]
pub(super) struct StyleParts {
    text: Option<TextTheme>,
    alignment: Option<TextAlignment>,
    pub(super) padding: Option<Insets>,
    fill: StyleOverride<Paint>,
    edges: [StyleOverride<Stroke>; 4],
}

impl StyleParts {
    pub(super) fn from_native(style: Option<&CellStyle>) -> Self {
        let Some(style) = style else {
            return Self::default();
        };
        Self {
            text: style.get_text_style().cloned(),
            alignment: style.get_alignment(),
            padding: style.get_padding().cloned(),
            fill: style.get_fill().clone(),
            edges: std::array::from_fn(|index| style.get_edge(SIDES[index]).clone()),
        }
    }

    pub(super) fn build(&self) -> CellStyle {
        let mut style = CellStyle::new();
        if let Some(text) = &self.text {
            style = style.text_style(text.clone());
        }
        if let Some(alignment) = self.alignment {
            style = style.alignment(alignment);
        }
        if let Some(padding) = &self.padding {
            style = style.padding(padding.clone());
        }
        if !matches!(self.fill, StyleOverride::Inherited) {
            style = style.fill(self.fill.clone());
        }
        for (&side, edge) in SIDES.iter().zip(&self.edges) {
            if !matches!(edge, StyleOverride::Inherited) {
                style = style.edge(side, edge.clone());
            }
        }
        style
    }

    pub(super) fn is_default(&self) -> bool {
        self.text.is_none()
            && self.alignment.is_none()
            && self.padding.is_none()
            && matches!(self.fill, StyleOverride::Inherited)
            && self
                .edges
                .iter()
                .all(|edge| matches!(edge, StyleOverride::Inherited))
    }
}

fn side_name(name: &str) -> PyResult<CellSide> {
    match name {
        "top" => Ok(CellSide::Top),
        "right" => Ok(CellSide::Right),
        "bottom" => Ok(CellSide::Bottom),
        "left" => Ok(CellSide::Left),
        other => Err(PyValueError::new_err(format!(
            "CellSide must be 'top', 'right', 'bottom', or 'left'; got {other:?}"
        ))),
    }
}

fn parse_side(value: &Bound<'_, PyAny>) -> PyResult<CellSide> {
    if let Ok(name) = value.extract::<&str>() {
        return side_name(name);
    }
    let name = enum_value(value, PLOTS, "CellSide")?;
    side_name(&name)
}

fn parse_alignment(value: &Bound<'_, PyAny>) -> PyResult<TextAlignment> {
    match value.extract::<&str>()? {
        "start" => Ok(TextAlignment::Start),
        "center" => Ok(TextAlignment::Center),
        "end" => Ok(TextAlignment::End),
        other => Err(PyValueError::new_err(format!(
            "alignment must be 'start', 'center', or 'end'; got {other:?}"
        ))),
    }
}

fn alignment_name(value: TextAlignment) -> &'static str {
    match value {
        TextAlignment::Start => "start",
        TextAlignment::Center => "center",
        TextAlignment::End => "end",
    }
}

fn parse_text_style(value: &Bound<'_, PyAny>) -> PyResult<TextTheme> {
    Ok(value.extract::<PyRef<'_, PyTextTheme>>()?.native.clone())
}

fn apply_edges(parts: &mut StyleParts, value: &Bound<'_, PyAny>) -> PyResult<()> {
    if value.is_none() {
        parts.edges = std::array::from_fn(|_| StyleOverride::Inherited);
        return Ok(());
    }
    if value.hasattr("items")? {
        let items = value.call_method0("items")?;
        for item in items.try_iter()? {
            let item = item?;
            let (key, override_) = item.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            let side = parse_side(&key)?;
            parts.edges[side as usize] = extract_stroke_override(&override_)?;
        }
        return Ok(());
    }
    let sequence = super::super::ordered_sequence(value)?;
    let mut iter = sequence.try_iter()?;
    let mut edges = std::array::from_fn(|_| StyleOverride::Inherited);
    for slot in &mut edges {
        let Some(item) = iter.next() else {
            return Err(PyValueError::new_err(
                "edges must map CellSide values or provide exactly four entries: top, right, bottom, left",
            ));
        };
        *slot = extract_stroke_override(&item?)?;
    }
    if iter.next().transpose()?.is_some() {
        return Err(PyValueError::new_err(
            "edges must map CellSide values or provide exactly four entries: top, right, bottom, left",
        ));
    }
    parts.edges = edges;
    Ok(())
}

fn edge_override_to_py(py: Python<'_>, style: &CellStyle, side: CellSide) -> PyResult<Py<PyAny>> {
    stroke_override_to_py(py, style.get_edge(side).clone())
}

#[pyclass(
    name = "CellStyle",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyCellStyle {
    pub(crate) native: CellStyle,
}

impl PyCellStyle {
    pub(crate) fn from_native(native: CellStyle) -> Self {
        Self { native }
    }
}

#[pymethods]
impl PyCellStyle {
    #[new]
    #[pyo3(signature = (*, text_style=None, alignment=None, padding=None, fill=None,
        border=None, top=None, right=None, bottom=None, left=None, edges=None),
        text_signature = "(*, text_style=None, alignment=None, padding=None, fill=None, border=None, top=None, right=None, bottom=None, left=None, edges=None)")]
    #[expect(
        clippy::too_many_arguments,
        reason = "each cell style property and physical edge is an independent keyword"
    )]
    fn new(
        text_style: Option<&Bound<'_, PyAny>>,
        alignment: Option<&Bound<'_, PyAny>>,
        padding: Option<&Bound<'_, PyAny>>,
        fill: Option<&Bound<'_, PyAny>>,
        border: Option<&Bound<'_, PyAny>>,
        top: Option<&Bound<'_, PyAny>>,
        right: Option<&Bound<'_, PyAny>>,
        bottom: Option<&Bound<'_, PyAny>>,
        left: Option<&Bound<'_, PyAny>>,
        edges: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut parts = StyleParts::default();
        if let Some(value) = text_style {
            parts.text = Some(parse_text_style(value)?);
        }
        if let Some(value) = alignment {
            parts.alignment = Some(parse_alignment(value)?);
        }
        if let Some(value) = padding {
            parts.padding = Some(parse_insets(value)?);
        }
        if let Some(value) = fill {
            parts.fill = extract_fill_override(value)?;
        }
        if let Some(value) = border {
            let stroke = extract_stroke_override(value)?;
            parts.edges = std::array::from_fn(|_| stroke.clone());
        }
        if let Some(value) = edges {
            apply_edges(&mut parts, value)?;
        }
        for (side, value) in [
            (CellSide::Top, top),
            (CellSide::Right, right),
            (CellSide::Bottom, bottom),
            (CellSide::Left, left),
        ] {
            if let Some(value) = value {
                parts.edges[side as usize] = extract_stroke_override(value)?;
            }
        }
        Ok(Self {
            native: parts.build(),
        })
    }

    #[getter]
    fn text_style(&self) -> Option<PyTextTheme> {
        self.native
            .get_text_style()
            .cloned()
            .map(|native| PyTextTheme { native })
    }

    #[getter]
    fn alignment(&self) -> Option<&'static str> {
        self.native.get_alignment().map(alignment_name)
    }

    #[getter]
    fn padding(&self) -> Option<PyInsets> {
        self.native
            .get_padding()
            .cloned()
            .map(|native| PyInsets { native })
    }

    #[getter]
    fn fill(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        paint_override_to_py(py, self.native.get_fill().clone())
    }

    #[getter]
    fn top(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        edge_override_to_py(py, &self.native, CellSide::Top)
    }

    #[getter]
    fn right(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        edge_override_to_py(py, &self.native, CellSide::Right)
    }

    #[getter]
    fn bottom(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        edge_override_to_py(py, &self.native, CellSide::Bottom)
    }

    #[getter]
    fn left(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        edge_override_to_py(py, &self.native, CellSide::Left)
    }

    fn get_edge(&self, py: Python<'_>, side: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let side = parse_side(side)?;
        edge_override_to_py(py, &self.native, side)
    }

    fn border(&self, stroke: &Bound<'_, PyAny>) -> PyResult<Self> {
        let override_ = extract_stroke_override(stroke)?;
        let mut parts = StyleParts::from_native(Some(&self.native));
        parts.edges = std::array::from_fn(|_| override_.clone());
        Ok(Self {
            native: parts.build(),
        })
    }

    fn edge(&self, side: &Bound<'_, PyAny>, stroke: &Bound<'_, PyAny>) -> PyResult<Self> {
        let side = parse_side(side)?;
        let mut parts = StyleParts::from_native(Some(&self.native));
        parts.edges[side as usize] = extract_stroke_override(stroke)?;
        Ok(Self {
            native: parts.build(),
        })
    }

    #[pyo3(signature = (*, text_style=omitted(), alignment=omitted(), padding=omitted(),
        fill=omitted(), border=omitted(), top=omitted(), right=omitted(), bottom=omitted(),
        left=omitted(), edges=omitted()),
        text_signature = "($self, *, text_style=..., alignment=..., padding=..., fill=..., border=..., top=..., right=..., bottom=..., left=..., edges=...)")]
    #[expect(
        clippy::too_many_arguments,
        reason = "each cell style property and physical edge independently preserves omission"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        text_style: Py<PyAny>,
        alignment: Py<PyAny>,
        padding: Py<PyAny>,
        fill: Py<PyAny>,
        border: Py<PyAny>,
        top: Py<PyAny>,
        right: Py<PyAny>,
        bottom: Py<PyAny>,
        left: Py<PyAny>,
        edges: Py<PyAny>,
    ) -> PyResult<Self> {
        let text_style = &text_style.into_bound(py);
        let alignment = &alignment.into_bound(py);
        let padding = &padding.into_bound(py);
        let fill = &fill.into_bound(py);
        let border = &border.into_bound(py);
        let top = &top.into_bound(py);
        let right = &right.into_bound(py);
        let bottom = &bottom.into_bound(py);
        let left = &left.into_bound(py);
        let edges = &edges.into_bound(py);
        let mut parts = StyleParts::from_native(Some(&self.native));
        if !is_omitted(text_style) {
            parts.text = if text_style.is_none() {
                None
            } else {
                Some(parse_text_style(text_style)?)
            };
        }
        if !is_omitted(alignment) {
            parts.alignment = if alignment.is_none() {
                None
            } else {
                Some(parse_alignment(alignment)?)
            };
        }
        if !is_omitted(padding) {
            parts.padding = if padding.is_none() {
                None
            } else {
                Some(parse_insets(padding)?)
            };
        }
        if !is_omitted(fill) {
            parts.fill = extract_fill_override(fill)?;
        }
        if !is_omitted(border) {
            let stroke = extract_stroke_override(border)?;
            parts.edges = std::array::from_fn(|_| stroke.clone());
        }
        if !is_omitted(edges) {
            apply_edges(&mut parts, edges)?;
        }
        for (side, value) in [
            (CellSide::Top, top),
            (CellSide::Right, right),
            (CellSide::Bottom, bottom),
            (CellSide::Left, left),
        ] {
            if !is_omitted(value) {
                parts.edges[side as usize] = extract_stroke_override(value)?;
            }
        }
        Ok(Self {
            native: parts.build(),
        })
    }
}
