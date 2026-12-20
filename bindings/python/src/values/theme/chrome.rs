//! Complete axis, guide and composition records through public native readers.

use lichtung_plot as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::length::{parse_grid_gap, parse_insets, PyGridGap, PyInsets};
use super::paint::{PyOutlineTheme, PyStrokeTheme};
use super::{is_omitted, omitted, PyColor, PyRelativeSpacing};
use crate::native_error;

theme_record!(PyFrameSides, "FrameSides", core::theme::FrameSides, "lichtung_plot.theme", {
    top: bool => get_top (bool) [scalar],
    right: bool => get_right (bool) [scalar],
    bottom: bool => get_bottom (bool) [scalar],
    left: bool => get_left (bool) [scalar],
});

theme_record!(PyFrameTheme, "FrameTheme", core::theme::FrameTheme, "lichtung_plot.theme", {
    sides: PyRef<'_, PyFrameSides> => get_sides (PyFrameSides) [borrow PyFrameSides],
    stroke: PyRef<'_, PyStrokeTheme> => get_stroke (PyStrokeTheme) [borrow PyStrokeTheme],
});

fn tick_direction(value: &str) -> PyResult<core::theme::TickDirection> {
    match value {
        "outward" => Ok(core::theme::TickDirection::Outward),
        "inward" => Ok(core::theme::TickDirection::Inward),
        "both" => Ok(core::theme::TickDirection::Both),
        _ => Err(PyValueError::new_err(
            "tick direction must be 'outward', 'inward', or 'both'",
        )),
    }
}

fn tick_direction_name(value: core::theme::TickDirection) -> &'static str {
    match value {
        core::theme::TickDirection::Outward => "outward",
        core::theme::TickDirection::Inward => "inward",
        core::theme::TickDirection::Both => "both",
    }
}

#[pyclass(
    name = "TickTheme",
    module = "lichtung_plot.theme",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyTickTheme {
    pub(crate) native: core::theme::TickTheme,
}

#[pymethods]
impl PyTickTheme {
    #[new]
    #[pyo3(signature = (
        *,
        stroke,
        length,
        x_major_direction = "outward",
        x_minor_direction = "outward",
        y_major_direction = "outward",
        y_minor_direction = "outward"
    ))]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts PyRef arguments by value"
    )]
    fn new(
        stroke: PyRef<'_, PyStrokeTheme>,
        length: u32,
        x_major_direction: &str,
        x_minor_direction: &str,
        y_major_direction: &str,
        y_minor_direction: &str,
    ) -> PyResult<Self> {
        let x_major = tick_direction(x_major_direction)?;
        let x_minor = tick_direction(x_minor_direction)?;
        let y_major = tick_direction(y_major_direction)?;
        let y_minor = tick_direction(y_minor_direction)?;
        Ok(Self {
            native: core::theme::TickTheme::new(stroke.native.clone(), length)
                .and_then(|ticks| ticks.x_major_direction(x_major))
                .and_then(|ticks| ticks.x_minor_direction(x_minor))
                .and_then(|ticks| ticks.y_major_direction(y_major))
                .and_then(|ticks| ticks.y_minor_direction(y_minor))
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn stroke(&self) -> PyStrokeTheme {
        PyStrokeTheme {
            native: self.native.get_stroke().clone(),
        }
    }

    #[getter]
    fn length(&self) -> u32 {
        self.native.get_length()
    }

    #[getter]
    fn x_major_direction(&self) -> &'static str {
        tick_direction_name(self.native.get_x_major_direction())
    }

    #[getter]
    fn x_minor_direction(&self) -> &'static str {
        tick_direction_name(self.native.get_x_minor_direction())
    }

    #[getter]
    fn y_major_direction(&self) -> &'static str {
        tick_direction_name(self.native.get_y_major_direction())
    }

    #[getter]
    fn y_minor_direction(&self) -> &'static str {
        tick_direction_name(self.native.get_y_minor_direction())
    }

    #[pyo3(signature = (
        *,
        stroke = omitted(),
        length = omitted(),
        x_major_direction = omitted(),
        x_minor_direction = omitted(),
        y_major_direction = omitted(),
        y_minor_direction = omitted()
    ))]
    #[expect(
        clippy::too_many_arguments,
        reason = "complete native tick theme fields are independently omissible"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        stroke: Py<PyAny>,
        length: Py<PyAny>,
        x_major_direction: Py<PyAny>,
        x_minor_direction: Py<PyAny>,
        y_major_direction: Py<PyAny>,
        y_minor_direction: Py<PyAny>,
    ) -> PyResult<Self> {
        let stroke = stroke.into_bound(py);
        let stroke = if is_omitted(&stroke) {
            self.native.get_stroke().clone()
        } else {
            stroke.extract::<PyRef<'_, PyStrokeTheme>>()?.native.clone()
        };
        let length = length.into_bound(py);
        let length = if is_omitted(&length) {
            self.native.get_length()
        } else {
            length.extract()?
        };
        let resolve_dir = |value: Py<PyAny>,
                           current: core::theme::TickDirection|
         -> PyResult<core::theme::TickDirection> {
            let bound = value.into_bound(py);
            if is_omitted(&bound) {
                Ok(current)
            } else {
                tick_direction(bound.extract::<&str>()?)
            }
        };
        let x_major = resolve_dir(x_major_direction, self.native.get_x_major_direction())?;
        let x_minor = resolve_dir(x_minor_direction, self.native.get_x_minor_direction())?;
        let y_major = resolve_dir(y_major_direction, self.native.get_y_major_direction())?;
        let y_minor = resolve_dir(y_minor_direction, self.native.get_y_minor_direction())?;
        Ok(Self {
            native: core::theme::TickTheme::new(stroke, length)
                .and_then(|ticks| ticks.x_major_direction(x_major))
                .and_then(|ticks| ticks.x_minor_direction(x_minor))
                .and_then(|ticks| ticks.y_major_direction(y_major))
                .and_then(|ticks| ticks.y_minor_direction(y_minor))
                .map_err(native_error)?,
        })
    }
}

theme_record!(PyAxisSpacing, "AxisSpacing", core::theme::AxisSpacing, "lichtung_plot.theme", {
    x_tick_label_gap: PyRef<'_, PyRelativeSpacing> => get_x_tick_label_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    y_tick_label_gap: PyRef<'_, PyRelativeSpacing> => get_y_tick_label_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    x_title_tick_label_gap: PyRef<'_, PyRelativeSpacing> => get_x_title_tick_label_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    x_title_without_tick_labels_gap: PyRef<'_, PyRelativeSpacing> => get_x_title_without_tick_labels_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    y_title_tick_label_gap: PyRef<'_, PyRelativeSpacing> => get_y_title_tick_label_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    y_title_edge_padding: PyRef<'_, PyRelativeSpacing> => get_y_title_edge_padding (PyRelativeSpacing) [borrow PyRelativeSpacing],
});

theme_record!(PyAxisTheme, "AxisTheme", core::theme::AxisTheme, "lichtung_plot.theme", {
    frame: Option<PyRef<'_, PyFrameTheme>> = None => get_frame (Option<PyFrameTheme>) [optional PyFrameTheme],
    cell_frame: Option<PyRef<'_, PyFrameTheme>> = None => get_cell_frame (Option<PyFrameTheme>) [optional PyFrameTheme],
    ticks: Option<PyRef<'_, PyTickTheme>> = None => get_ticks (Option<PyTickTheme>) [optional PyTickTheme],
    grid: Option<PyRef<'_, PyStrokeTheme>> = None => get_grid (Option<PyStrokeTheme>) [optional PyStrokeTheme],
    spacing: PyRef<'_, PyAxisSpacing> => get_spacing (PyAxisSpacing) [borrow PyAxisSpacing],
});

theme_record!(PyLegendSpacing, "LegendSpacing", core::theme::LegendSpacing, "lichtung_plot.theme", {
    padding: &Bound<'_,PyAny> => get_padding (PyInsets) [coerce PyInsets parse_insets],
    key_width: PyRef<'_, PyRelativeSpacing> => get_key_width (PyRelativeSpacing) [borrow PyRelativeSpacing],
    key_label_gap: PyRef<'_, PyRelativeSpacing> => get_key_label_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    outside_gap: PyRef<'_, PyRelativeSpacing> => get_outside_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    shared_gap: PyRef<'_, PyRelativeSpacing> => get_shared_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    entry_gap: &Bound<'_,PyAny> => get_entry_gap (PyGridGap) [coerce PyGridGap parse_grid_gap],
    title_gap: PyRef<'_, PyRelativeSpacing> => get_title_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    glyph_edge_padding: PyRef<'_, PyRelativeSpacing> => get_glyph_edge_padding (PyRelativeSpacing) [borrow PyRelativeSpacing],
    inside_inset: &Bound<'_,PyAny> => get_inside_inset (PyInsets) [coerce PyInsets parse_insets],
    outside_inset: &Bound<'_,PyAny> => get_outside_inset (PyInsets) [coerce PyInsets parse_insets],
} default section_gap: PyRelativeSpacing => get_section_gap);

const FULL_HEIGHT: Option<f64> = Some(1.);
const OUTWARD: Option<&str> = Some("outward");
fn gradient_lengths(
    minimum: core::layout::RelativeSpacing,
    preferred: core::layout::RelativeSpacing,
    thickness: Option<core::layout::RelativeSpacing>,
    heatmap_fraction: Option<f64>,
) -> core::Result<core::theme::GradientLengths> {
    core::theme::GradientLengths::new(minimum, preferred)?
        .thickness(thickness)?
        .heatmap_fraction(heatmap_fraction)
}
fn legend_theme(
    spacing: core::theme::LegendSpacing,
    gradient_lengths: core::theme::GradientLengths,
    frame: Option<core::theme::LegendFrameTheme>,
    direction: Option<core::theme::TickDirection>,
) -> core::Result<core::theme::LegendTheme> {
    core::theme::LegendTheme::new(spacing, gradient_lengths, frame)?
        .colorbar_tick_direction(direction)
}

theme_record!(PyGradientLengths, "GradientLengths", core::theme::GradientLengths, "lichtung_plot.theme", {
    minimum: PyRef<'_, PyRelativeSpacing> => get_minimum (PyRelativeSpacing) [borrow PyRelativeSpacing],
    preferred: PyRef<'_, PyRelativeSpacing> => get_preferred (PyRelativeSpacing) [borrow PyRelativeSpacing],
    thickness: Option<PyRef<'_, PyRelativeSpacing>> = None => get_thickness (Option<PyRelativeSpacing>) [optional PyRelativeSpacing],
    #[from_py_with = crate::input::numeric_argument] heatmap_fraction: Option<f64> = FULL_HEIGHT => get_heatmap_fraction (Option<f64>) [scalar],
} using gradient_lengths);

theme_record!(PyLegendFrameTheme, "LegendFrameTheme", core::theme::LegendFrameTheme, "lichtung_plot.theme", {
    fill: PyRef<'_, PyColor> => get_fill (PyColor) [value PyColor],
    outline: Option<PyRef<'_, PyOutlineTheme>> = None => get_outline (Option<PyOutlineTheme>) [optional PyOutlineTheme],
    radius: PyRef<'_, PyRelativeSpacing> => get_radius (PyRelativeSpacing) [borrow PyRelativeSpacing],
});

theme_record!(PyLegendTheme, "LegendTheme", core::theme::LegendTheme, "lichtung_plot.theme", {
    spacing: PyRef<'_, PyLegendSpacing> => get_spacing (PyLegendSpacing) [borrow PyLegendSpacing],
    gradient_lengths: PyRef<'_, PyGradientLengths> => get_gradient_lengths (PyGradientLengths) [borrow PyGradientLengths],
    frame: Option<PyRef<'_, PyLegendFrameTheme>> = None => get_frame (Option<PyLegendFrameTheme>) [optional PyLegendFrameTheme],
    colorbar_tick_direction: Option<&str> = OUTWARD => get_colorbar_tick_direction (Option<&'static str>) [optional_choice tick_direction tick_direction_name],
} using legend_theme);

theme_record!(PyRootTitleSpacing, "RootTitleSpacing", core::theme::RootTitleSpacing, "lichtung_plot.theme", {
    title_subtitle_gap: PyRef<'_, PyRelativeSpacing> => get_title_subtitle_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
    title_block_to_content_clearance: PyRef<'_, PyRelativeSpacing> => get_title_block_to_content_clearance (PyRelativeSpacing) [borrow PyRelativeSpacing],
    caption_to_content_clearance: PyRef<'_, PyRelativeSpacing> => get_caption_to_content_clearance (PyRelativeSpacing) [borrow PyRelativeSpacing],
});

theme_record!(PyTextPanelSpacing, "TextPanelSpacing", core::theme::TextPanelSpacing, "lichtung_plot.theme", {
    padding: &Bound<'_,PyAny> => get_padding (PyInsets) [coerce PyInsets parse_insets],
    gap: PyRef<'_, PyRelativeSpacing> => get_gap (PyRelativeSpacing) [borrow PyRelativeSpacing],
});

theme_record!(PyHeaderSpacing, "HeaderSpacing", core::theme::HeaderSpacing, "lichtung_plot.theme", {
    column_header_padding: &Bound<'_,PyAny> => get_column_header_padding (PyInsets) [coerce PyInsets parse_insets],
    row_header_padding: &Bound<'_,PyAny> => get_row_header_padding (PyInsets) [coerce PyInsets parse_insets],
    row_title_padding: &Bound<'_,PyAny> => get_row_title_padding (PyInsets) [coerce PyInsets parse_insets],
});

theme_record!(PyFacetStripSpacing, "FacetStripSpacing", core::theme::FacetStripSpacing, "lichtung_plot.theme", {
    padding: &Bound<'_,PyAny> => get_padding (PyInsets) [coerce PyInsets parse_insets],
    content_clearance: PyRef<'_, PyRelativeSpacing> => get_content_clearance (PyRelativeSpacing) [borrow PyRelativeSpacing],
});

fn alignment(value: &str) -> PyResult<core::text::TextAlignment> {
    match value {
        "start" => Ok(core::text::TextAlignment::Start),
        "center" => Ok(core::text::TextAlignment::Center),
        "end" => Ok(core::text::TextAlignment::End),
        _ => Err(PyValueError::new_err(
            "alignment must be 'start', 'center', or 'end'",
        )),
    }
}

fn alignment_name(value: core::text::TextAlignment) -> &'static str {
    match value {
        core::text::TextAlignment::Start => "start",
        core::text::TextAlignment::Center => "center",
        core::text::TextAlignment::End => "end",
    }
}

theme_record!(PyCompositionTheme, "CompositionTheme", core::theme::CompositionTheme, "lichtung_plot.theme", {
    root_title_alignment: &str => get_root_title_alignment (&'static str) [choice alignment alignment_name],
    root_subtitle_alignment: Option<&str> = None => get_root_subtitle_alignment (Option<&'static str>) [optional_choice alignment alignment_name],
    root_caption_alignment: &str => get_root_caption_alignment (&'static str) [choice alignment alignment_name],
    root_title_block: PyRef<'_, PyRootTitleSpacing> => get_root_title_block (PyRootTitleSpacing) [borrow PyRootTitleSpacing],
    root_padding: &Bound<'_,PyAny> => get_root_padding (PyInsets) [coerce PyInsets parse_insets],
    panel_edge_clearance: &Bound<'_,PyAny> => get_panel_edge_clearance (PyInsets) [coerce PyInsets parse_insets],
    text_panel: PyRef<'_, PyTextPanelSpacing> => get_text_panel (PyTextPanelSpacing) [borrow PyTextPanelSpacing],
    facet_gap: &Bound<'_,PyAny> => get_facet_gap (PyGridGap) [coerce PyGridGap parse_grid_gap],
    canvas_grid_gap: &Bound<'_,PyAny> => get_canvas_grid_gap (PyGridGap) [coerce PyGridGap parse_grid_gap],
    matrix_gap: &Bound<'_,PyAny> => get_matrix_gap (PyGridGap) [coerce PyGridGap parse_grid_gap],
    marginal_gap: &Bound<'_,PyAny> => get_marginal_gap (PyGridGap) [coerce PyGridGap parse_grid_gap],
    headers: PyRef<'_, PyHeaderSpacing> => get_headers (PyHeaderSpacing) [borrow PyHeaderSpacing],
    facet_strip: PyRef<'_, PyFacetStripSpacing> => get_facet_strip (PyFacetStripSpacing) [borrow PyFacetStripSpacing],
});

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyFrameSides>()?;
    m.add_class::<PyFrameTheme>()?;
    m.add_class::<PyTickTheme>()?;
    m.add_class::<PyAxisSpacing>()?;
    m.add_class::<PyAxisTheme>()?;
    m.add_class::<PyLegendSpacing>()?;
    m.add_class::<PyGradientLengths>()?;
    m.add_class::<PyLegendFrameTheme>()?;
    m.add_class::<PyLegendTheme>()?;
    m.add_class::<PyRootTitleSpacing>()?;
    m.add_class::<PyTextPanelSpacing>()?;
    m.add_class::<PyHeaderSpacing>()?;
    m.add_class::<PyFacetStripSpacing>()?;
    m.add_class::<PyCompositionTheme>()
}
