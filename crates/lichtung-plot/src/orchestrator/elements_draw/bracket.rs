//! Final CSS construction for both inline pairs and bound endpoint records.
use super::{AuthoredLayer, AuthoredLayerScaleContext, FrameContext, ResolvedTheme, Transform2D};
use crate::elements::{model::LocalEditRecord, BracketShape, BracketSide, BracketSpec, Path2D};
use crate::{Error, Result};
use kurbo::{Point, Vec2};

#[expect(
    clippy::too_many_arguments,
    reason = "one selected native endpoint record and its projection context"
)]
pub(super) fn project(
    spec: &BracketSpec,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    slot: usize,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    edit: Option<&LocalEditRecord>,
    theme: &ResolvedTheme,
) -> Result<Option<Path2D>> {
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
    let path = match spec.shape {
        BracketShape::Square => Path2D::from_points(
            [start, start + rise, end + rise, end].map(Into::into),
            false,
        )?,
        BracketShape::Curly => {
            let mid = start.midpoint(end);
            let shoulder = d * (depth / length).min(0.25);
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
            path
        }
    };
    Ok(Some(path))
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
