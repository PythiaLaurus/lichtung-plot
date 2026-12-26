//! One centreline per independent segment, arc or curvature connector.
use super::{
    append_arrowheads, apply_stroke_fields, authored_row_meta, axis_coord,
    frame_with_secondary_temporal, project_native_path, resolve_style_stroke, ArrowEnds, ArrowTips,
    AuthoredLayer, AuthoredLayerScaleContext, Element, ElementKind, FrameContext, NativeInk,
    Path2D, PreparedShape, ResolvedTheme, ShapePath, Transform2D,
};
use crate::data::InstanceId;
use crate::elements::{model::LocalEditRecord, ops::record, ArcEnd, ElementRef, LineSpace};
use crate::style::{ArrowStyle, Paint, Stroke, StyleOverride};
use crate::{Color, Result};
use std::{borrow::Cow, cell::OnceCell, collections::HashMap};

pub(super) use crate::elements::ops::record::{count, name};

fn endpoints(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    i: usize,
) -> Option<[(f64, f64); 2]> {
    if let ElementKind::Segment {
        x0: Some(a),
        y0: Some(b),
        x1: Some(c),
        y1: Some(d),
    }
    | ElementKind::Curve {
        x0: Some(a),
        y0: Some(b),
        x1: Some(c),
        y1: Some(d),
        ..
    } = &el.kind
    {
        let [x, y, u, v] = [*a.get(i)?, *b.get(i)?, *c.get(i)?, *d.get(i)?];
        return [x, y, u, v]
            .into_iter()
            .all(f64::is_finite)
            .then_some([(x, y), (u, v)]);
    }
    let [x0, y0, x1, y1] = layer?.endpoint_columns()?;
    Some([
        (
            axis_coord(x0, i, frame, true)?,
            axis_coord(y0, i, frame, false)?,
        ),
        (
            axis_coord(x1, i, frame, true)?,
            axis_coord(y1, i, frame, false)?,
        ),
    ])
}

pub(super) fn transform(
    el: &Element,
    tf: Transform2D,
    edit: Option<&LocalEditRecord>,
) -> Result<Transform2D> {
    match edit.and_then(|e| e.transform.as_ref()) {
        Some(override_tf) => super::terminal_offset(el, override_tf.clone()),
        None => Ok(tf),
    }
}

/// Read the authored end convention and unit alongside the selected values.
/// Neither the endpoints of the arc nor its paint determine its travel.
fn arc_at(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    i: usize,
) -> Option<Result<Path2D>> {
    let ElementKind::Arc {
        cx,
        cy,
        radius,
        start,
        end,
        is_sweep,
        unit,
    } = &el.kind
    else {
        return None;
    };
    let (center, radius, start, end, sweep, unit) =
        if let (Some(x), Some(y), Some(r), Some(a), Some(b)) = (cx, cy, radius, start, end) {
            (
                (*x.get(i)?, *y.get(i)?),
                *r.get(i)?,
                *a.get(i)?,
                *b.get(i)?,
                *is_sweep,
                *unit,
            )
        } else {
            let l = layer?;
            (
                (
                    axis_coord(l.x.as_ref()?, i, frame, true)?,
                    axis_coord(l.y.as_ref()?, i, frame, false)?,
                ),
                l.arc_radius.as_ref()?.get(i)??,
                l.arc_start.as_ref()?.get(i)??,
                l.arc_end.as_ref()?.get(i)??,
                l.arc_is_sweep,
                l.arc_unit,
            )
        };
    let end = if sweep {
        ArcEnd::Sweep(end)
    } else {
        ArcEnd::Stop(end)
    };
    Some(Path2D::arc(center, radius, start, end, unit))
}

/// Only records with a live dependency need storage. Resolve aliases to
/// one original slot per leaf and panel, independent of painting order.
#[derive(Default)]
pub(super) struct Sources<'a> {
    slots: HashMap<&'a ElementRef, usize>,
    paths: HashMap<(InstanceId, usize), OnceCell<Option<Path2D>>>,
}

impl<'a> Sources<'a> {
    pub(super) fn slot(&self, reference: &ElementRef) -> Option<usize> {
        self.slots.get(reference).copied()
    }

    pub(super) fn new(layer: &AuthoredLayer, refs: &[&'a ElementRef]) -> Result<Self> {
        let leaves: HashMap<_, _> = super::authored_declarations(&layer.elements)
            .filter(|el| record::carrier(el))
            .map(|el| (&el.id, el))
            .collect();
        let mut sources = Self::default();
        for reference in refs {
            crate::operation::check()?;
            if let Some(el) = leaves.get(reference.instance()) {
                let slot = record::carrier_slot(layer, el, reference)?;
                sources.slots.insert(*reference, slot);
                sources.paths.entry((el.id.clone(), slot)).or_default();
            }
        }
        Ok(sources)
    }
}

pub(super) fn in_css(el: &Element) -> bool {
    el.get_bracket().is_some()
        || matches!(&el.kind, ElementKind::Curve { shape, .. } if shape.get_space() == LineSpace::Projected)
}

fn build(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    tf: &Transform2D,
    slot: usize,
) -> Option<Result<Path2D>> {
    if matches!(el.kind, ElementKind::Arc { .. }) {
        return arc_at(el, layer, frame, slot);
    }
    let [a, b] = endpoints(el, layer, frame, slot)?;
    Some(match &el.kind {
        ElementKind::Curve { shape, .. } => match shape.get_space() {
            LineSpace::Projected => {
                shape.screen_path(tf.resolve_css(a, frame)?, tf.resolve_css(b, frame)?)
            }
            LineSpace::Data => shape.path(a, b),
        },
        ElementKind::Rects => Path2D::from_points([a, (b.0, a.1), b, (a.0, b.1)], true),
        _ => Path2D::from_points([a, b], false),
    })
}

pub(super) fn source<'a>(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    tf: &Transform2D,
    slot: usize,
    carriers: Option<&'a super::path_text::NativeLayers<'_>>,
) -> Result<Option<Cow<'a, Path2D>>> {
    let build = || {
        build(el, layer, frame, tf, slot)
            .transpose()
            .map_err(|e| e.with_prefix(&format!("native {} row_slot({slot})", name(el))))
    };
    let cached = carriers
        .zip(layer)
        .and_then(|(views, l)| views.get(l))
        .and_then(|view| view.records.paths.get(&(el.id.clone(), slot)));
    let Some(cell) = cached else {
        return Ok(build()?.map(Cow::Owned));
    };
    if cell.get().is_none() {
        cell.set(build()?)
            .expect("single panel record construction");
    }
    Ok(cell
        .get()
        .expect("prepared record")
        .as_ref()
        .map(Cow::Borrowed))
}

/// Ordinary Data ink on point-only maps. A linear primary axis says
/// nothing about the inverse of a user-defined secondary conversion.
/// Share the adaptive sampler's repeated probes within this record.
pub(super) fn point_projection(
    source: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    arrows: Option<(ArrowEnds, &mut ArrowTips)>,
) -> Path2D {
    let points = std::cell::RefCell::new(HashMap::new());
    let project = |p: (f64, f64)| {
        *points
            .borrow_mut()
            .entry((p.0.to_bits(), p.1.to_bits()))
            .or_insert_with(|| tf.resolve_css(p, frame))
    };
    let mapped = source.project_nonlinear(&project, 0.15, 8);
    if let Some((ends, tips)) = arrows {
        // A callback has no derivative contract. Approximate its directional
        // derivative from the inside at the actual tip, never at a cut.
        let direction = |(p, v): (kurbo::Point, kurbo::Vec2)| {
            let tip = kurbo::Point::from(project(p.into())?);
            let near = kurbo::Point::from(project((p - v * f64::EPSILON.sqrt()).into())?);
            Some((tip, tip - near))
        };
        let raw = super::arrow_tips(source);
        if ends != ArrowEnds::End {
            tips.start = raw.start.and_then(direction);
        }
        if ends != ArrowEnds::Start {
            tips.end = raw.end.and_then(direction);
        }
    }
    mapped
}

/// Return the complete operand and the tips of the original traversal.
/// Projected splines are already in CSS. Only Data splines need the
/// one-sided source derivatives retained by a nonlinear projection.
fn ink<'a>(
    el: &Element,
    raw: Cow<'a, Path2D>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    gap: Option<&'a super::path_text::gap::Route<'_>>,
    ends: Option<ArrowEnds>,
) -> Result<(Cow<'a, Path2D>, ArrowTips)> {
    let mut tips = ArrowTips::default();
    let data_curve = matches!(el.kind, ElementKind::Curve { .. }) && !in_css(el);
    let path = if let Some(route) = gap {
        if let Some(ends) = ends.filter(|_| data_curve) {
            tips = route.curve_tips(ends)?;
        }
        Cow::Borrowed(&route.path)
    } else if in_css(el) {
        raw
    } else {
        let ink = if data_curve {
            NativeInk::DataCurve(ends.map(|e| (e, &mut tips)))
        } else {
            NativeInk::Path
        };
        Cow::Owned(project_native_path(&raw, tf, frame, ink)?)
    };
    if ends.is_some() && !data_curve {
        tips = super::arrow_tips(&path);
    }
    Ok((path, tips))
}

fn arc_fill(
    el: &Element,
    edit: Option<&LocalEditRecord>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<Option<super::CanonicalSvgPaint>> {
    if !matches!(el.kind, ElementKind::Arc { .. }) {
        return Ok(None);
    }
    let mut edited;
    let fill = if let Some(rec) = edit {
        edited = match &rec.fill {
            StyleOverride::Inherited => el.fill.clone(),
            fill => fill.clone(),
        };
        super::apply_fill_fields(&mut edited, rec);
        &edited
    } else {
        &el.fill
    };
    match fill {
        StyleOverride::Set(paint) => super::resolve_paint(paint, tf, frame, theme).map(Some),
        StyleOverride::Disabled | StyleOverride::Inherited => Ok(None),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one row and its effective frame, shape and label destinations"
)]
fn record_path<'a, 'source: 'a>(
    el: &'a Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'source>>,
    slot: usize,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    edit: Option<&LocalEditRecord>,
    theme: &ResolvedTheme,
    labels: &mut Vec<super::bracket::Label>,
) -> Result<Option<Cow<'a, Path2D>>> {
    Ok(if let ElementKind::Geometry { geometry } = &el.kind {
        Some(geometry.record_path(slot)?)
    } else if el.get_bracket().is_some() {
        super::bracket::project(el, layer, scales, slot, tf, frame, edit, theme, labels)
            .map_err(|e| super::bracket::error(e, el, layer, slot))?
            .map(Cow::Owned)
    } else {
        source(
            el,
            layer,
            frame,
            tf,
            slot,
            scales.map(|ctx| ctx.lines.carriers),
        )?
    })
}

// A lone move has no painted record, even with arrows or a fill.
fn empty_traversal(path: &Path2D) -> bool {
    use crate::elements::PathCommand;
    match path.commands() {
        [] | [PathCommand::MoveTo(..)] => true,
        [PathCommand::Arc(s)] => s.radius() == 0. || s.sweep_radians() == 0.,
        _ => false,
    }
}

fn record_stroke(
    el: &Element,
    edit: Option<&LocalEditRecord>,
    mapped: Option<Paint>,
    default: &Stroke,
) -> StyleOverride<Stroke> {
    let mut stroke = match edit.map(|rec| &rec.stroke) {
        None | Some(StyleOverride::Inherited) => el.stroke.clone(),
        Some(value) => value.clone(),
    };
    if let Some(rec) = edit {
        apply_stroke_fields(&mut stroke, rec);
    }
    if let Some(paint) = mapped {
        stroke = match stroke {
            StyleOverride::Disabled => StyleOverride::Disabled,
            StyleOverride::Set(st) => StyleOverride::Set(st.paint(paint)),
            StyleOverride::Inherited => StyleOverride::Set(default.clone().paint(paint)),
        };
    }
    stroke
}

fn supplied_paints(
    el: &Element,
    edit: Option<&LocalEditRecord>,
    closed: bool,
    default: &Stroke,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<(
    Option<super::CanonicalSvgStroke>,
    Option<super::CanonicalSvgPaint>,
)> {
    let mut styled = Cow::Borrowed(el);
    if let Some(rec) = edit {
        super::apply_authored_record(styled.to_mut(), rec, theme);
    }
    let paint = match &styled.fill {
        StyleOverride::Set(p) => Some(super::resolve_paint(p, tf, frame, theme)?),
        StyleOverride::Inherited if closed => {
            Some(super::CanonicalSvgPaint::Solid(Color::rgb(49, 104, 142)))
        }
        StyleOverride::Disabled | StyleOverride::Inherited => None,
    };
    Ok((
        resolve_style_stroke(
            &styled.stroke,
            (!closed).then_some(default),
            tf,
            frame,
            theme,
        )?,
        paint,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "one record collection in its effective layer, recording pass-major shapes"
)]
pub(super) fn prepare<'a>(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'a>>,
    mask: Option<&[bool]>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
    mut recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    shapes: &mut Vec<PreparedShape<'a>>,
    labels: &mut Vec<super::bracket::Label>,
) -> Result<()> {
    let default_color = Color::rgb(20, 40, 60);
    let default = Stroke::new(default_color, 1.5)?;
    let base_frame = frame_with_secondary_temporal(frame, tf);
    let base = resolve_style_stroke(&el.stroke, Some(&default), tf, &base_frame, theme)?;
    let fill = arc_fill(el, None, tf, &base_frame, theme)?;
    let count = count(el, layer);
    if el.get_bracket().is_some() && count.is_none() {
        return Err(crate::Error::Data(
            "bracket_template requires layer endpoints".into(),
        ));
    }
    for slot in 0..count.unwrap_or(0) {
        crate::operation::check()?;
        if mask.is_some_and(|m| m.get(slot) != Some(&true)) {
            continue;
        }
        let edit = scales
            .and_then(|ctx| ctx.lines.members.resolve_row_override(&el.id, layer, slot))
            .or_else(|| el.local_row(slot).cloned());
        let edit = edit.as_ref();
        let member = authored_row_meta(layer, slot);
        if edit.and_then(|e| e.visible) == Some(false) {
            if el.get_bracket().is_some() {
                super::bracket::hidden(el, layer, slot, edit, theme, labels)?;
            }
            if let Some(rec) = recorder.as_deref_mut() {
                rec.record_hidden_row(slot, member.as_ref().and_then(|m| m.row_id));
            }
            continue;
        }
        let tf = transform(el, tf.clone(), edit)?;
        let frame = frame_with_secondary_temporal(frame, &tf);
        let Some(raw) = record_path(el, layer, scales, slot, &tf, &frame, edit, theme, labels)?
        else {
            continue;
        };
        if empty_traversal(&raw) {
            continue;
        }
        let supplied = matches!(el.kind, ElementKind::Rects | ElementKind::Geometry { .. });
        let closed = supplied && raw.has_closed_contour();
        let rule = raw.get_fill_rule();
        let arrow = edit
            .and_then(|e| e.arrow)
            .or(el.arrow)
            .filter(|a| !closed && a.get_head() != super::ArrowHead::None);
        let gap = scales
            .zip(layer)
            .and_then(|(ctx, l)| ctx.lines.gaps.route(l, el, Some(slot)));
        let (path_css, tips) = ink(el, raw, &tf, &frame, gap, arrow.map(ArrowStyle::get_ends))
            .map_err(|e| e.with_prefix(&format!("native {} row_slot({slot})", name(el))))?;
        if path_css.is_empty() {
            continue;
        }
        let mapped =
            super::paint_mapping::mapped_line_paint(el, layer, scales, slot, default_color, edit)?;
        let (stroke, base_fill) = if supplied {
            supplied_paints(el, edit, closed, &default, &tf, &frame, theme)?
        } else if edit.is_some() || mapped.is_some() {
            let stroke = record_stroke(el, edit, mapped, &default);
            (
                resolve_style_stroke(&stroke, Some(&default), &tf, &frame, theme)?,
                arc_fill(el, edit, &tf, &frame, theme)?,
            )
        } else {
            (base.clone(), fill.clone())
        };
        let fill_rule = edit
            .and_then(|e| e.fill_rule)
            .or(el.fill_rule)
            .unwrap_or(rule);
        crate::layout::fit::reserve_growth(shapes, 1, "native record shapes")?;
        shapes.push(PreparedShape {
            path_css: match gap {
                Some(route) => ShapePath::Carrier(route, name(el)),
                None => ShapePath::Plain(path_css.into_owned()),
            },
            base_fill,
            base_stroke: stroke.clone(),
            fill_rule,
            member: member.clone(),
        });
        if let Some(arrow) = arrow {
            append_arrowheads(arrow, tips, stroke.as_ref(), member.as_ref(), shapes)?;
        }
    }
    Ok(())
}
