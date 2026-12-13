//! One source-space centreline per independent endpoint record.
use super::{
    append_arrowheads, apply_stroke_fields, authored_row_meta, axis_coord,
    frame_with_secondary_temporal, project_native_path, resolve_style_stroke, AuthoredLayer,
    AuthoredLayerScaleContext, Element, ElementKind, FrameContext, Path2D, PreparedShape,
    ResolvedTheme, Transform2D,
};
use crate::elements::model::LocalEditRecord;
use crate::style::{FillRule, Stroke, StyleOverride};
use crate::{Color, Result};

pub(super) use crate::elements::ops::segment::endpoint_count as count;

pub(super) fn endpoints(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    i: usize,
) -> Option<[(f64, f64); 2]> {
    let (ElementKind::Segment { x0, y0, x1, y1 } | ElementKind::Curve { x0, y0, x1, y1, .. }) =
        &el.kind
    else {
        return None;
    };
    if let (Some(a), Some(b), Some(c), Some(d)) = (x0, y0, x1, y1) {
        let [x, y, u, v] = [*a.get(i)?, *b.get(i)?, *c.get(i)?, *d.get(i)?];
        return [x, y, u, v]
            .into_iter()
            .all(f64::is_finite)
            .then_some([(x, y), (u, v)]);
    }
    let l = layer?;
    Some([
        (
            axis_coord(l.x0.as_ref()?, i, frame, true)?,
            axis_coord(l.y0.as_ref()?, i, frame, false)?,
        ),
        (
            axis_coord(l.x1.as_ref()?, i, frame, true)?,
            axis_coord(l.y1.as_ref()?, i, frame, false)?,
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

pub(super) fn source(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    slot: usize,
) -> Result<Option<Path2D>> {
    endpoints(el, layer, frame, slot)
        .map(|points| Path2D::from_points(points, false))
        .transpose()
}

#[expect(
    clippy::too_many_arguments,
    reason = "one segment collection in its effective layer, recording pass-major shapes"
)]
pub(super) fn prepare(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    mask: Option<&[bool]>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
    mut recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    shapes: &mut Vec<PreparedShape>,
) -> Result<()> {
    let default = Stroke::new(Color::rgb(20, 40, 60), 1.5)?;
    let base = resolve_style_stroke(&el.stroke, Some(&default), tf, frame, theme)?;
    for slot in 0..count(el, layer).unwrap_or(0) {
        crate::operation::check()?;
        if mask.is_some_and(|m| m.get(slot) != Some(&true)) {
            continue;
        }
        let edit =
            scales.and_then(|ctx| ctx.lines.members.resolve_row_override(&el.id, layer, slot));
        let member = authored_row_meta(layer, slot);
        if edit.as_ref().and_then(|e| e.visible) == Some(false) {
            if let Some(rec) = recorder.as_deref_mut() {
                rec.record_hidden_row(slot, member.as_ref().and_then(|m| m.row_id));
            }
            continue;
        }
        let tf = transform(el, tf.clone(), edit.as_ref())?;
        let frame = frame_with_secondary_temporal(frame, &tf);
        let Some(raw) = source(el, layer, &frame, slot)? else {
            continue;
        };
        let path_css = project_native_path(&raw, &tf, &frame)
            .map_err(|e| e.with_prefix(&format!("native segment row_slot({slot})")))?;
        if path_css.is_empty() {
            continue;
        }
        let stroke = if let Some(rec) = &edit {
            let mut stroke = match &rec.stroke {
                StyleOverride::Inherited => el.stroke.clone(),
                stroke => stroke.clone(),
            };
            apply_stroke_fields(&mut stroke, rec);
            resolve_style_stroke(&stroke, Some(&default), &tf, &frame, theme)?
        } else {
            base.clone()
        };
        let arrow = edit.and_then(|e| e.arrow).or(el.arrow);
        let ends = arrow.and_then(|_| super::extract_polyline_endpoints(&path_css));
        shapes.push(PreparedShape {
            path_css,
            base_fill: None,
            base_stroke: stroke.clone(),
            fill_rule: FillRule::NonZero,
            member: member.clone(),
        });
        if let (Some(arrow), Some((a, b, c, d))) = (arrow, ends) {
            append_arrowheads(arrow, a, b, c, d, stroke.as_ref(), member.as_ref(), shapes)?;
        }
    }
    Ok(())
}
