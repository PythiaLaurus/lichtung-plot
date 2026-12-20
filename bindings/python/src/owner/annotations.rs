//! Shared Python decoding for scientific guides and panel text annotations.

use core::elements::ViewTarget;
use core::elements::{GuideSpec, InfiniteLineSpec, LineSpace, PlotTextAnnotation};
use core::layout::PanelSelection;
use lichtung_plot as core;
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
};

use crate::values::{
    self, object_model::extract_view_target_with_selection, PyColor, PyTextPosition,
};

pub(super) fn require_no_extra_text(
    text: &Bound<'_, PyAny>,
    style: &Bound<'_, PyAny>,
    layout: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if text.is(unset) && style.is(unset) && layout.is(unset) {
        Ok(())
    } else {
        Err(PyTypeError::new_err(
            "the annotation already declares its text, style and layout",
        ))
    }
}

fn extract_pair(value: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    value.extract()
}

fn extract_f64(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    value.extract()
}

#[expect(clippy::too_many_arguments, reason = "guide style and target keywords")]
fn guide_style<F>(
    mut guide: GuideSpec,
    color: Option<PyRef<'_, PyColor>>,
    fill: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    if let Some(color) = color {
        guide = guide.color(color.native);
    }
    if let Some(fill) = fill {
        guide = guide.fill(fill.native);
    }
    if let Some(width) = width {
        let width = crate::input::numeric_argument::<f32>(width)?;
        guide = guide.width(width).map_err(crate::native_error)?;
    }
    if let Some(pattern) = pattern {
        let pattern = pattern.extract::<&str>()?;
        guide = guide.pattern(super::policy::line_pattern(pattern)?);
    }
    if let Some(alpha) = alpha {
        let alpha = alpha.extract::<f64>()?;
        guide = guide.alpha(alpha).map_err(crate::native_error)?;
    }
    if let Some(effect) = range_effect {
        let effect = effect.extract::<&str>()?;
        guide = guide.range_effect(match effect {
            "exclude" => core::elements::GuideRangeEffect::Exclude,
            "include" => core::elements::GuideRangeEffect::Include,
            other => {
                return Err(PyValueError::new_err(format!(
                    "guide range_effect must be 'exclude' or 'include'; got {other:?}"
                )));
            }
        });
    }
    if let Some(destination) = extract_view_target_with_selection(facet, target, resolve)? {
        guide = guide.target(destination);
    }
    Ok(guide)
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn horizontal<F>(
    y: &Bound<'_, PyAny>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let y = crate::input::numeric_argument::<f64>(y)?;
    guide_style(
        GuideSpec::horizontal(y),
        color,
        None,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn vertical<F>(
    x: &Bound<'_, PyAny>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let x = crate::input::numeric_argument::<f64>(x)?;
    guide_style(
        GuideSpec::vertical(x),
        color,
        None,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn segment<F>(
    x_start: &Bound<'_, PyAny>,
    y_start: &Bound<'_, PyAny>,
    x_end: &Bound<'_, PyAny>,
    y_end: &Bound<'_, PyAny>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let x_start = crate::input::numeric_argument::<f64>(x_start)?;
    let y_start = crate::input::numeric_argument::<f64>(y_start)?;
    let x_end = crate::input::numeric_argument::<f64>(x_end)?;
    let y_end = crate::input::numeric_argument::<f64>(y_end)?;
    guide_style(
        GuideSpec::segment(x_start, y_start, x_end, y_end),
        color,
        None,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn line<F>(
    anchor: &Bound<'_, PyAny>,
    second: Option<&Bound<'_, PyAny>>,
    slope: Option<&Bound<'_, PyAny>>,
    direction: Option<&Bound<'_, PyAny>>,
    space: Option<&Bound<'_, PyAny>>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let anchor = anchor.extract::<(f64, f64)>()?;
    let second = second.map(extract_pair).transpose()?;
    let slope = slope.map(extract_f64).transpose()?;
    let direction = direction.map(extract_pair).transpose()?;
    let definition = match (second, slope, direction) {
        (Some(pt), None, None) => InfiniteLineSpec::Through(pt),
        (None, Some(m), None) => InfiniteLineSpec::Slope(m),
        (None, None, Some(dir)) => InfiniteLineSpec::Direction(dir),
        _ => {
            return Err(PyTypeError::new_err(
                "guide_line requires exactly one of second point, slope, or direction",
            ));
        }
    };
    let mut spec = GuideSpec::line(anchor, definition).map_err(crate::native_error)?;
    if let Some(space) = space {
        let space = space.extract::<&str>()?;
        spec = spec.space(match space {
            "data" => LineSpace::Data,
            "projected" => LineSpace::Projected,
            other => {
                return Err(PyValueError::new_err(format!(
                    "guide_line space must be 'data' or 'projected'; got {other:?}"
                )));
            }
        });
    }
    guide_style(
        spec,
        color,
        None,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn x_band<F>(
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
    fill: Option<PyRef<'_, PyColor>>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let lower = crate::input::numeric_argument::<f64>(lower)?;
    let upper = crate::input::numeric_argument::<f64>(upper)?;
    let spec = GuideSpec::x_band(lower, upper).map_err(crate::native_error)?;
    guide_style(
        spec,
        color,
        fill,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "public guide geometry, style and target keywords"
)]
pub(super) fn y_band<F>(
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
    fill: Option<PyRef<'_, PyColor>>,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<&Bound<'_, PyAny>>,
    pattern: Option<&Bound<'_, PyAny>>,
    alpha: Option<&Bound<'_, PyAny>>,
    range_effect: Option<&Bound<'_, PyAny>>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<GuideSpec>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    let lower = crate::input::numeric_argument::<f64>(lower)?;
    let upper = crate::input::numeric_argument::<f64>(upper)?;
    let spec = GuideSpec::y_band(lower, upper).map_err(crate::native_error)?;
    guide_style(
        spec,
        color,
        fill,
        width,
        pattern,
        alpha,
        range_effect,
        facet,
        target,
        resolve,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "positional text instructions and independent facet targeting"
)]
pub(super) fn annotation<F>(
    position: &Bound<'_, PyAny>,
    text: &Bound<'_, PyAny>,
    style: &Bound<'_, PyAny>,
    layout: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<PlotTextAnnotation>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    if let Ok(note) = position.extract::<PyRef<'_, values::text_owners::PyPlotTextAnnotation>>() {
        require_no_extra_text(text, style, layout, unset)?;
        if facet.is_some() || target.is_some() {
            return Err(PyTypeError::new_err(
                "a PlotTextAnnotation already declares its destination; omit facet and target",
            ));
        }
        return note.resolve_native(resolve);
    }
    let position = position
        .extract::<PyRef<'_, PyTextPosition>>()?
        .native
        .clone();
    let text = values::text_intent(text, style, layout, unset)?.native;
    let mut annotation = PlotTextAnnotation::at(position, text).map_err(crate::native_error)?;
    if let Some(destination) = extract_view_target_with_selection(facet, target, resolve)? {
        annotation = annotation.target(destination);
    }
    Ok(annotation)
}

pub(super) fn scale_bar<F>(
    length: &Bound<'_, PyAny>,
    unit: Option<&Bound<'_, PyAny>>,
    anchor: &str,
    axis: &str,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve: F,
) -> PyResult<(
    core::coordinates::AxisBound,
    core::elements::ScaleBarOptions,
)>
where
    F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
{
    if axis != "x" {
        return Err(PyValueError::new_err("scale_bar requires axis='x'"));
    }
    let length = values::data::capture_axis_bound(length)?;
    let mut options =
        core::elements::ScaleBarOptions::default().anchor(PyTextPosition::parse_corner(anchor)?);
    if let Some(unit) = unit {
        options = options
            .unit(values::units::extract_unit(unit)?)
            .map_err(crate::native_error)?;
    }
    if let Some(destination) = extract_view_target_with_selection(facet, target, resolve)? {
        options = options.target(destination);
    }
    Ok((length, options))
}
