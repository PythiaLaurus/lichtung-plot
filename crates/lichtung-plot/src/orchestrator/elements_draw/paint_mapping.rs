//! Runtime evaluation of authored paint mappings on native elements.

use crate::elements::model::LocalEditRecord;
use crate::elements::{AestheticProperty, Element, ElementKind, MappingTarget};
use crate::scales::ColorChannel;
use crate::style::{Paint, StyleOverride};
use crate::Color;

/// Resolved baseline paints read by after_scale expressions.
#[derive(Debug, Clone, Default)]
pub(super) struct BaselinePaints {
    pub(super) fill: Option<Paint>,
    pub(super) stroke: Option<Paint>,
    pub(super) point_color: Option<Color>,
}

/// Which target fields have an explicit fixed override that a declaration
/// mapping must not overwrite.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PaintSkips {
    pub(super) fill: bool,
    pub(super) stroke: bool,
    pub(super) point_color: bool,
}

/// Final mapped paints plus whether each slot was supplied by a mapping.
#[derive(Debug, Clone, Default)]
pub(super) struct PaintMappingResult {
    pub(super) fill: Option<Paint>,
    pub(super) stroke: Option<Paint>,
    pub(super) point_color: Option<Paint>,
    pub(super) fill_mapped: bool,
    pub(super) stroke_mapped: bool,
    pub(super) point_mapped: bool,
}

/// Remove target mappings replaced by an explicit local or member paint override.
pub(super) fn remove_overridden_mappings(el: &mut Element, rec: &LocalEditRecord) {
    if record_overrides_fill(rec) {
        el.mappings.retain(|mapping| {
            !matches!(
                mapping.target(),
                MappingTarget::Property(
                    AestheticProperty::FillPaint | AestheticProperty::PointColor
                )
            )
        });
    }
    if record_overrides_stroke(rec) {
        el.mappings.retain(|mapping| {
            !matches!(
                mapping.target(),
                MappingTarget::Property(AestheticProperty::StrokePaint)
            )
        });
    }
}

/// Whether a local record explicitly writes the fill paint slot.
pub(super) fn record_overrides_fill(rec: &LocalEditRecord) -> bool {
    !matches!(rec.fill, StyleOverride::Inherited)
        || rec.fill_color.is_some()
        || rec.point_color.is_some()
        || rec.fill_pattern.is_some()
}

/// Whether a local record explicitly writes the main stroke paint slot.
pub(super) fn record_overrides_stroke(rec: &LocalEditRecord) -> bool {
    !matches!(rec.stroke, StyleOverride::Inherited)
        || !matches!(rec.outline, StyleOverride::Inherited)
        || !matches!(rec.point_outline, StyleOverride::Inherited)
        || rec.line_color.is_some()
        || rec.edge_color.is_some()
}

pub(super) fn record_fill_alpha(rec: &LocalEditRecord) -> Option<f64> {
    rec.point_alpha
        .as_ref()
        .or(rec.fill_alpha.as_ref())
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
}

pub(super) fn record_stroke_alpha(rec: &LocalEditRecord) -> Option<f64> {
    rec.line_alpha
        .as_ref()
        .or(rec.edge_alpha.as_ref())
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
}

pub(super) fn element_fill_alpha(el: &Element) -> Option<f64> {
    el.local_record()
        .and_then(record_fill_alpha)
        .or(el.mapped_fill_alpha())
}

pub(super) fn element_stroke_alpha(el: &Element) -> Option<f64> {
    el.local_record()
        .and_then(record_stroke_alpha)
        .or(el.mapped_stroke_alpha())
}

fn apply_fixed_fill_record(fill: &mut Option<Paint>, rec: &LocalEditRecord) {
    if !matches!(rec.fill, StyleOverride::Inherited) {
        *fill = match &rec.fill {
            StyleOverride::Set(paint) => Some(paint.clone()),
            StyleOverride::Disabled => None,
            StyleOverride::Inherited => unreachable!(),
        };
    }
    if let Some(color) = rec
        .point_color
        .as_ref()
        .or(rec.fill_color.as_ref())
        .and_then(ColorChannel::fixed_color)
    {
        *fill = Some(Paint::Solid(color));
    }
    if let Some(pattern) = &rec.fill_pattern {
        *fill = Some(pattern.clone());
    }
    if let (Some(spacing), Some(Paint::Hatch(hatch))) = (rec.hatch_spacing, fill.as_mut()) {
        hatch.spacing = spacing;
    }
}

fn apply_fixed_stroke_record(stroke: &mut Option<Paint>, rec: &LocalEditRecord) {
    if !matches!(rec.stroke, StyleOverride::Inherited) {
        *stroke = match &rec.stroke {
            StyleOverride::Set(value) => Some(value.get_paint().clone()),
            StyleOverride::Disabled => None,
            StyleOverride::Inherited => unreachable!(),
        };
    }
    if !matches!(rec.point_outline, StyleOverride::Inherited) {
        *stroke = match &rec.point_outline {
            StyleOverride::Set(value) => Some(value.get_paint().clone()),
            StyleOverride::Disabled => None,
            StyleOverride::Inherited => unreachable!(),
        };
    }
    if !matches!(rec.outline, StyleOverride::Inherited) {
        *stroke = match &rec.outline {
            StyleOverride::Set(value) => Some(value.get_paint().clone()),
            StyleOverride::Disabled => None,
            StyleOverride::Inherited => unreachable!(),
        };
    }
    if let Some(color) = rec
        .line_color
        .as_ref()
        .or(rec.edge_color.as_ref())
        .and_then(ColorChannel::fixed_color)
    {
        *stroke = Some(Paint::Solid(color));
    }
}

pub(super) fn point_baseline(
    el: &Element,
    fallback_fill: Color,
    member: Option<&LocalEditRecord>,
    stroke_only_fallback: Option<Color>,
) -> (BaselinePaints, PaintSkips) {
    let mut fill = match &el.fill {
        StyleOverride::Set(paint) => Some(paint.clone()),
        StyleOverride::Disabled => None,
        StyleOverride::Inherited => Some(Paint::Solid(fallback_fill)),
    };
    if stroke_only_fallback.is_some() {
        fill = None;
    }
    let mut stroke = if matches!(el.point_outline, StyleOverride::Inherited)
        && matches!(el.stroke, StyleOverride::Inherited)
    {
        stroke_only_fallback.map(Paint::Solid)
    } else {
        let outline = if matches!(el.point_outline, StyleOverride::Inherited) {
            &el.stroke
        } else {
            &el.point_outline
        };
        match outline {
            StyleOverride::Set(stroke) => Some(stroke.get_paint().clone()),
            StyleOverride::Disabled | StyleOverride::Inherited => None,
        }
    };
    let mut skips = PaintSkips::default();
    if let Some(local) = el.local_record() {
        skips.fill |= record_overrides_fill(local);
        skips.stroke |= record_overrides_stroke(local);
    }
    if let Some(rec) = member {
        apply_fixed_fill_record(&mut fill, rec);
        apply_fixed_stroke_record(&mut stroke, rec);
        skips.fill |= record_overrides_fill(rec);
        skips.stroke |= record_overrides_stroke(rec);
    }
    let point_color = fill.as_ref().and_then(Paint::as_solid);
    (
        BaselinePaints {
            fill,
            stroke,
            point_color,
        },
        skips,
    )
}

/// A polyline samples its representative row; independent segments use their own slot.
pub(super) fn mapped_line_paint(
    el: &Element,
    layer: Option<&crate::elements::AuthoredLayer>,
    scales: Option<&super::AuthoredLayerScaleContext<'_>>,
    row: usize,
    fallback_stroke: Color,
    edit: Option<&LocalEditRecord>,
) -> crate::Result<Option<Paint>> {
    if !el.has_paint_mapping() {
        return Ok(None);
    }
    let mut stroke = match &el.stroke {
        StyleOverride::Set(stroke) => Some(stroke.get_paint().clone()),
        StyleOverride::Disabled => None,
        StyleOverride::Inherited => Some(Paint::Solid(fallback_stroke)),
    };
    let mut skips = PaintSkips::default();
    if let Some(local) = el.local_record() {
        skips.stroke |= record_overrides_stroke(local);
    }
    if let Some(rec) = edit {
        apply_fixed_stroke_record(&mut stroke, rec);
        skips.stroke |= record_overrides_stroke(rec);
    }
    let baseline = BaselinePaints {
        stroke,
        ..Default::default()
    };
    let alpha = edit
        .and_then(record_stroke_alpha)
        .or_else(|| element_stroke_alpha(el));
    Ok(evaluate_paint_mappings(el, layer, scales, row, &baseline, skips, None, alpha)?.stroke)
}

pub(super) fn ribbon_baseline(
    styled: &Element,
    fallback_fill: Color,
    member: Option<&LocalEditRecord>,
) -> (BaselinePaints, PaintSkips) {
    let fill = match &styled.fill {
        StyleOverride::Set(paint) => Some(paint.clone()),
        StyleOverride::Disabled => None,
        StyleOverride::Inherited => Some(Paint::Solid(fallback_fill)),
    };
    let stroke = match &styled.stroke {
        StyleOverride::Set(stroke) => Some(stroke.get_paint().clone()),
        StyleOverride::Disabled | StyleOverride::Inherited => None,
    };
    let mut skips = PaintSkips::default();
    if let Some(local) = styled.local_record() {
        skips.fill |= record_overrides_fill(local);
        skips.stroke |= record_overrides_stroke(local);
    }
    if let Some(rec) = member {
        skips.fill |= record_overrides_fill(rec);
        skips.stroke |= record_overrides_stroke(rec);
    }
    let point_color = fill.as_ref().and_then(Paint::as_solid);
    (
        BaselinePaints {
            fill,
            stroke,
            point_color,
        },
        skips,
    )
}

/// Apply a role alpha coefficient while preserving gradient/texture spatial structure.
pub(super) fn proportion_alpha(paint: &Paint, alpha: f64) -> Paint {
    let alpha = alpha.clamp(0.0, 1.0);
    match paint {
        Paint::Solid(color) => Paint::Solid(color.alpha(alpha).unwrap_or(*color)),
        Paint::Linear(gradient) => {
            let mut gradient = gradient.clone();
            for stop in &mut gradient.stops {
                stop.scale_alpha(alpha);
            }
            Paint::Linear(gradient)
        }
        Paint::Radial(gradient) => {
            let mut gradient = gradient.clone();
            for stop in &mut gradient.stops {
                stop.scale_alpha(alpha);
            }
            Paint::Radial(gradient)
        }
        Paint::Hatch(hatch) => {
            let mut hatch = hatch.clone();
            hatch.color = hatch
                .color
                .alpha((hatch.color.get_alpha() * alpha).clamp(0.0, 1.0))
                .unwrap_or(hatch.color);
            if let Some(background) = hatch.background.as_mut() {
                *background = background
                    .alpha((background.get_alpha() * alpha).clamp(0.0, 1.0))
                    .unwrap_or(*background);
            }
            Paint::Hatch(hatch)
        }
        Paint::Tile(tile) => {
            let mut tile = tile.clone();
            if let crate::style::TileSource::Element(element) = &mut tile.source {
                apply_alpha_to_element(element, alpha);
            }
            Paint::Tile(tile)
        }
    }
}

fn apply_alpha_to_element(element: &mut Element, alpha: f64) {
    if let StyleOverride::Set(fill) = &mut element.fill {
        *fill = proportion_alpha(fill, alpha);
    }
    if let StyleOverride::Set(stroke) = &mut element.stroke {
        *stroke = stroke
            .clone()
            .paint(proportion_alpha(stroke.get_paint(), alpha));
    }
    if let StyleOverride::Set(outline) = &mut element.point_outline {
        *outline = outline
            .clone()
            .paint(proportion_alpha(outline.get_paint(), alpha));
    }
    match &mut element.kind {
        ElementKind::Group { children } => {
            for child in children {
                apply_alpha_to_element(child, alpha);
            }
        }
        ElementKind::Markers { symbol, .. } => apply_alpha_to_element(symbol, alpha),
        _ => {}
    }
}

fn replace_or_scale_alpha(paint: &Paint, alpha: f64) -> Paint {
    let alpha = alpha.clamp(0.0, 1.0);
    match paint {
        Paint::Solid(color) => Paint::Solid(color.alpha(alpha).unwrap_or(*color)),
        _ => proportion_alpha(paint, alpha),
    }
}

mod evaluate;
pub(crate) use evaluate::evaluate_paint_mappings;
