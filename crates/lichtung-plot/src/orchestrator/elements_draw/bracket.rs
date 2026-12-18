//! Final CSS construction for both inline pairs and bound endpoint records.
use super::{AuthoredLayer, AuthoredLayerScaleContext, FrameContext, ResolvedTheme, Transform2D};
use super::{DrawOp, Element, MemberOverrides, TextRequestContext};
use crate::elements::{
    drawn_store::MemberSpanRecorder, model::LocalEditRecord, BracketShape, BracketSide, Path2D,
};
use crate::layout::{fit, Anchor};
use crate::Text;
use crate::{Error, Result};
use kurbo::{Point, Vec2};

#[expect(
    clippy::too_many_arguments,
    reason = "one selected native endpoint record and its projection context"
)]
pub(super) fn project(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    slot: usize,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    edit: Option<&LocalEditRecord>,
    theme: &ResolvedTheme,
    labels: &mut Vec<Label>,
) -> Result<Option<Path2D>> {
    let spec = el.get_bracket().expect("bracket");
    let pair = if let Some(pair) = &spec.endpoints {
        let coord = |value: &crate::coordinates::DataCoordinate, side: usize| {
            if let Some(v) = value.get_numeric_value() {
                return Ok(v);
            }
            if let Some(panel) = frame.frozen_panel {
                return panel
                    .metadata
                    .resolve_side(side, value, ["x", "y"][side])?
                    .ok_or_else(|| Error::Data("unknown bracket coordinate".into()));
            }
            let registered = scales
                .and_then(|ctx| ctx.lines.registered)
                .ok_or_else(|| Error::Data("bracket requires a scientific projection".into()))?;
            crate::text::position::resolve::data(value, side, registered, theme)
        };
        let [a, b] = pair;
        [
            (coord(a.get_x(), 0)?, coord(a.get_y(), 1)?),
            (coord(b.get_x(), 0)?, coord(b.get_y(), 1)?),
        ]
    } else {
        let Some(pair) = layer.and_then(|l| super::record::bound_endpoints(l, frame, slot)) else {
            return Ok(None);
        };
        pair
    };
    let endpoint = |p, name| {
        tf.resolve_css(p, frame)
            .map(Point::from)
            .ok_or_else(|| Error::Data(format!("bracket {name} {p:?} cannot be projected").into()))
    };
    let a = endpoint(pair[0], "start")?;
    let b = endpoint(pair[1], "end")?;
    let d = b - a;
    let length = d.hypot();
    if length == 0. || !length.is_finite() {
        return Err(Error::Data(format!("bracket endpoints {pair:?} have coincident or non-finite projections; choose distinct positions").into()));
    }
    let sign = match spec.side {
        BracketSide::Left => 1.,
        BracketSide::Right => -1.,
    };
    let normal = Vec2::new(d.y, -d.x) / length * sign;
    let depth = edit
        .and_then(|r| r.bracket_depth_px)
        .or(spec.bracket_depth_px)
        .unwrap_or(15.);
    let offset = edit
        .and_then(|r| r.bracket_offset_px)
        .or(spec.bracket_offset_px)
        .unwrap_or(0.);
    let start = a + normal * offset;
    let end = b + normal * offset;
    let rise = normal * depth;
    let path = arms(spec.shape, start, end, rise, d * (depth / length).min(0.25))?;
    if let Some(text) = label(el, layer, slot, edit, theme)? {
        // Flip the reading direction, never the scientific pair or its normal.
        let reverse = d.x < 0. || (d.x == 0. && d.y > 0.);
        let tangent = if reverse { -d } else { d };
        let angle = tangent.y.atan2(tangent.x).to_degrees();
        let anchor = if (sign > 0.) == reverse {
            Anchor::Top
        } else {
            Anchor::Bottom
        };
        let point = start.midpoint(end) + rise;
        fit::reserve_growth(labels, 1, "bracket labels")?;
        labels.push(Label {
            slot,
            text,
            placement: Some((point, angle, anchor)),
        });
    }
    Ok(Some(path))
}

fn arms(
    shape: BracketShape,
    start: Point,
    end: Point,
    rise: Vec2,
    shoulder: Vec2,
) -> Result<Path2D> {
    match shape {
        BracketShape::Square => Path2D::from_points(
            [start, start + rise, end + rise, end].map(Into::into),
            false,
        ),
        BracketShape::Curly => {
            let mid = start.midpoint(end);
            let h = rise * 0.5;
            let mut path = Path2D::new().move_to(start.x, start.y)?;
            for (control, to, line, control2, tip) in [
                (
                    start + h,
                    start + h + shoulder,
                    mid + h - shoulder,
                    mid + h,
                    mid + rise,
                ),
                (
                    mid + h,
                    mid + h + shoulder,
                    end + h - shoulder,
                    end + h,
                    end,
                ),
            ] {
                path = path
                    .quad_to(control.x, control.y, to.x, to.y)?
                    .line_to(line.x, line.y)?
                    .quad_to(control2.x, control2.y, tip.x, tip.y)?;
            }
            Ok(path)
        }
    }
}
pub(super) fn error(
    e: Error,
    el: &super::Element,
    layer: Option<&AuthoredLayer>,
    slot: usize,
) -> Error {
    let name = el
        .get_name()
        .or_else(|| layer.and_then(|l| l.name.as_deref()))
        .unwrap_or("<unnamed>");
    let row = layer
        .and_then(|l| l.source_rows.as_ref()?.get(slot))
        .map_or_else(String::new, |id| format!(" row_id({id})"));
    e.with_prefix(&format!("native bracket {name:?} row_slot({slot}){row}"))
}

pub(super) struct Label {
    slot: usize,
    text: Text,
    placement: Option<(Point, f64, Anchor)>,
}

fn label(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    slot: usize,
    edit: Option<&LocalEditRecord>,
    theme: &ResolvedTheme,
) -> Result<Option<Text>> {
    let mut row;
    let effective = if let Some(edit) = edit {
        row = el.clone();
        super::apply_text_record_to_element(&mut row, edit, Some(theme));
        &row
    } else {
        el
    };
    let spec = effective.get_bracket().expect("bracket");
    if let Some(text) = spec.get_text() {
        return text.try_copy().map(Some);
    }
    if spec.endpoints.is_some() {
        return Ok(None);
    }
    let Some(value) = layer.and_then(|l| l.text.as_ref()?.get(slot).flatten()) else {
        return Ok(None);
    };
    spec.text
        .try_copy_with_source(crate::data::source::copy_source_string(value)?)
        .map(Some)
}

// The font census and suppressed-subtree capture follow exactly the same
// original slots and text overrides as the paint pass, without projecting.
pub(super) fn visit_labels(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    mask: Option<&[bool]>,
    members: Option<&MemberOverrides>,
    theme: &ResolvedTheme,
    mut visit: impl FnMut(usize, &Text, bool) -> Result<()>,
) -> Result<()> {
    for slot in 0..super::record::count(el, layer).unwrap_or_default() {
        crate::operation::check()?;
        if mask.is_some_and(|m| m.get(slot) != Some(&true)) {
            continue;
        }
        if el.get_bracket().is_some_and(|s| s.endpoints.is_none())
            && !layer
                .and_then(AuthoredLayer::endpoint_columns)
                .is_some_and(|cols| cols.iter().all(|col| super::axis_value_present(col, slot)))
        {
            continue;
        }
        let edit = members
            .and_then(|m| m.resolve_row_override(&el.id, layer, slot))
            .or_else(|| el.local_row(slot).cloned());
        if let Some(text) = label(el, layer, slot, edit.as_ref(), theme)? {
            visit(slot, &text, edit.is_some_and(|e| e.visible == Some(false)))?;
        }
    }
    Ok(())
}

pub(super) fn hidden(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    slot: usize,
    edit: Option<&LocalEditRecord>,
    theme: &ResolvedTheme,
    labels: &mut Vec<Label>,
) -> Result<()> {
    if let Some(text) = label(el, layer, slot, edit, theme)? {
        fit::reserve_growth(labels, 1, "hidden bracket labels")?;
        labels.push(Label {
            slot,
            text,
            placement: None,
        });
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "the selected labels share the vector record owner and native text context"
)]
pub(super) fn emit(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    labels: Vec<Label>,
    frame: &FrameContext<'_>,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    mut recorder: Option<&mut MemberSpanRecorder>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let mut defaults = el.clone();
    for Label {
        slot,
        text,
        placement,
    } in labels
    {
        crate::operation::check()?;
        let placed = if let Some((point, angle, anchor)) = placement {
            defaults.rotation = el.rotation.or(Some(angle));
            defaults.anchor = el.anchor.or(Some(anchor));
            super::text::measure(&defaults, &text, None, point.into(), frame, request, scope)
                .map_err(|e| error(e, el, layer, slot))?
        } else {
            None
        };
        let size = text
            .appearance(el.text_role(request.theme))
            .theme
            .get_font_size();
        fit::reserve_growth(ops, 1, "bracket label commands")?;
        super::text::append(
            ops,
            recorder.as_deref_mut(),
            super::authored_row_meta(layer, slot),
            placed,
            size,
        )?;
    }
    Ok(())
}
