//! Actual closed paint ranges from the native serializer's four buffers.

use super::PlannedCall;
use crate::layout::{InkExtent, PaintBatch, PaintBatchRef, Rect};
use crate::render::coordinates::{self, gradient_has_ink, CanonicalPoint};
use crate::render::primitives::{CanonicalMarkers, CanonicalPlannedText};
use crate::render::svg_backend::{CountBuffer, SvgSerializer};
use crate::{Error, Result};

/// A closed serializer position and the corresponding replay cursor.
pub(super) struct ReplayCut {
    pub call: usize,
    pub buffer: usize,
    pub offset: usize,
}

pub(super) struct PaintCapture {
    pub reference: PaintBatchRef,
    pub start: usize,
    pub end: usize,
}

fn bounds(points: impl IntoIterator<Item = (f64, f64)>, outset: f64) -> Result<InkExtent> {
    let mut points = points.into_iter();
    let Some((x, y)) = points.next() else {
        return Ok(InkExtent::Empty);
    };
    let mut edges = [x, y, x, y];
    for (index, (x, y)) in points.enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::check()?;
        }
        edges[0] = edges[0].min(x);
        edges[1] = edges[1].min(y);
        edges[2] = edges[2].max(x);
        edges[3] = edges[3].max(y);
    }
    let width = edges[2] - edges[0] + 2.0 * outset;
    let height = edges[3] - edges[1] + 2.0 * outset;
    if width <= 0.0 || height <= 0.0 {
        return Ok(InkExtent::Empty);
    }
    Ok(InkExtent::Bounds(Rect::new(
        edges[0] - outset,
        edges[1] - outset,
        width,
        height,
    )?))
}

fn coordinates(points: &[CanonicalPoint]) -> impl Iterator<Item = (f64, f64)> + '_ {
    points
        .iter()
        .map(|point| (point.x.value(), point.y.value()))
}

fn stroke(paint: crate::Color, width: f64) -> f64 {
    if paint.get_alpha() > 0.0 {
        width
    } else {
        0.0
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "frozen glyph bounds are exact spatial quanta"
)]
fn text_extent(text: &CanonicalPlannedText, clip: Rect) -> Result<InkExtent> {
    let text = &text.0;
    if text.suppressed {
        return Ok(InkExtent::Empty);
    }
    let clip = if let Some(local) = &text.clip {
        let Some(clip) = clip.intersection(Rect::from_canonical(*local)?) else {
            return Ok(InkExtent::Empty);
        };
        clip
    } else {
        clip
    };
    let center = text.center.value();
    let mut ink = if let Some(frame) = &text.frame {
        frame.ink(Some(clip), &[])?
    } else {
        InkExtent::Empty
    };
    if crate::layout::text::path::needs_path_ink(&text.text.paths) {
        let local = Rect::new(
            clip.left() - center.x,
            clip.top() - center.y,
            clip.width(),
            clip.height(),
        )?;
        crate::layout::text::path::visit_ink(&text.text.paths, &text.text, Some(local), |rect| {
            let bounds = Rect::new(
                center.x + rect.x0,
                center.y + rect.y0,
                rect.width(),
                rect.height(),
            )?;
            ink = ink.union(InkExtent::Bounds(bounds).clipped(clip));
            Ok(())
        })?;
        return Ok(ink);
    }
    if text.text.style.paint.get_alpha() == 0.0 {
        return Ok(ink);
    }
    let (sin, cos) = text.rotation_sin_cos;
    for (line, placed) in text.text.lines.iter().zip(&text.lines) {
        let Some(extent) = line.ink_quanta else {
            continue;
        };
        let origin = placed.origin.value();
        let left = origin.x + extent.left as f64 / 1024.;
        let right = origin.x + extent.right as f64 / 1024.;
        let top = origin.y - extent.top as f64 / 1024.;
        let bottom = origin.y - extent.bottom as f64 / 1024.;
        let corners = [(left, top), (left, bottom), (right, top), (right, bottom)];
        ink = ink.union(
            bounds(
                corners.map(|(x, y)| {
                    let x = x - center.x;
                    let y = y - center.y;
                    (center.x + x * cos - y * sin, center.y + x * sin + y * cos)
                }),
                0.,
            )?
            .clipped(clip),
        );
    }
    Ok(ink)
}

// Clip each independent marker or line segment before taking the aggregate
// envelope. An aggregate may straddle the viewport although every member is
// outside it. No per-member index is retained in the report.
fn path_extents<'a>(
    paths: impl IntoIterator<Item = &'a [CanonicalPoint]>,
    outset: f64,
    clip: Rect,
) -> Result<InkExtent> {
    let mut ink = InkExtent::Empty;
    for (index, path) in paths.into_iter().enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::check()?;
        }
        ink = ink.union(bounds(coordinates(path), outset)?.clipped(clip));
    }
    Ok(ink)
}

fn paint_has_ink(paint: &crate::render::vector::CanonicalSvgPaint) -> bool {
    match paint {
        crate::render::vector::CanonicalSvgPaint::Solid(color) => color.get_alpha() > 0.0,
        _ => true,
    }
}

fn vector_path_extent(
    path: &crate::render::vector::CanonicalVectorPath,
    clip: Rect,
    masks: &[crate::render::ink::geometry::ClipPath],
) -> Result<InkExtent> {
    if path.contour.native.is_empty() {
        return Ok(InkExtent::Empty);
    }
    let has_fill = path.fill.as_ref().is_some_and(paint_has_ink);
    let stroke = path.stroke.as_ref().filter(|stroke| {
        stroke.width > 0.0
            && stroke.width.is_finite()
            && (paint_has_ink(&stroke.paint)
                || stroke.gap_paint.as_ref().is_some_and(paint_has_ink))
    });
    if !has_fill && stroke.is_none() {
        return Ok(InkExtent::Empty);
    }
    let path = path
        .contour
        .printed()
        .into_owned()
        .fill_rule(path.fill_rule);
    if masks.is_empty() {
        crate::render::ink::frozen_path(&path, has_fill, stroke, Some(clip))
    } else {
        crate::render::ink::frozen_path_masked(&path, has_fill, stroke, clip, masks)
    }
}

fn inline_image_extent(
    image: &crate::render::vector::CanonicalInlineImage,
    clip: Rect,
) -> Result<InkExtent> {
    if !(image.width.is_finite() && image.height.is_finite())
        || image.width <= 0.0
        || image.height <= 0.0
    {
        return Ok(InkExtent::Empty);
    }
    let bounds = if let Some(tf) = image.transform {
        let corners = [
            (0.0, 0.0),
            (image.width, 0.0),
            (image.width, image.height),
            (0.0, image.height),
        ]
        .map(|point| tf.apply(point));
        if !corners.iter().all(|&(x, y)| x.is_finite() && y.is_finite()) {
            return Ok(InkExtent::Unknown);
        }
        let x0 = corners
            .iter()
            .map(|&(x, _)| x)
            .fold(f64::INFINITY, f64::min);
        let y0 = corners
            .iter()
            .map(|&(_, y)| y)
            .fold(f64::INFINITY, f64::min);
        let x1 = corners
            .iter()
            .map(|&(x, _)| x)
            .fold(f64::NEG_INFINITY, f64::max);
        let y1 = corners
            .iter()
            .map(|&(_, y)| y)
            .fold(f64::NEG_INFINITY, f64::max);
        Rect::new(x0, y0, x1 - x0, y1 - y0)?
    } else {
        Rect::new(image.x, image.y, image.width, image.height)?
    };
    Ok(InkExtent::Bounds(bounds).clipped(clip))
}

#[expect(
    clippy::too_many_lines,
    reason = "maps every canonical planned call to its actual ink extent"
)]
fn extent(
    call: &PlannedCall,
    viewport: Rect,
    clip: Rect,
    masks: &[crate::render::ink::geometry::ClipPath],
) -> Result<InkExtent> {
    use crate::render::backend::SurfaceRole;
    Ok(match call {
        PlannedCall::Surface {
            bounds,
            paint,
            role,
        } => {
            if paint.get_alpha() == 0.0 {
                InkExtent::Empty
            } else if *role == SurfaceRole::CanvasRoot {
                InkExtent::Bounds(viewport)
            } else {
                InkExtent::Bounds(Rect::from_canonical(*bounds)?)
            }
        }
        PlannedCall::Scatter(scatter) | PlannedCall::ScatterWithPickOwners(scatter, _) => {
            let stroke = scatter
                .outline
                .map_or(0., |(paint, width)| stroke(paint, width.value()));
            if scatter.color.get_alpha() == 0.0 && stroke == 0.0 {
                InkExtent::Empty
            } else {
                match &scatter.markers {
                    CanonicalMarkers::Circles { points, radius } => {
                        let outset = radius.value() + stroke / 2.;
                        let mut ink = InkExtent::Empty;
                        for (index, &p) in points.iter().enumerate() {
                            if index.is_multiple_of(1024) {
                                crate::operation::check()?;
                            }
                            let pt = p.value();
                            ink = ink.union(bounds([(pt.x, pt.y)], outset)?.clipped(clip));
                        }
                        ink
                    }
                    CanonicalMarkers::HollowCircles {
                        points,
                        centerline_radius,
                        stroke_width,
                        ..
                    } => {
                        let sw = stroke_width.value();
                        if scatter.color.get_alpha() == 0.0 || sw <= 0.0 {
                            InkExtent::Empty
                        } else {
                            let outset = centerline_radius.value() + sw / 2.;
                            let mut ink = InkExtent::Empty;
                            for (index, &p) in points.iter().enumerate() {
                                if index.is_multiple_of(1024) {
                                    crate::operation::check()?;
                                }
                                let pt = p.value();
                                ink = ink.union(bounds([(pt.x, pt.y)], outset)?.clipped(clip));
                            }
                            ink
                        }
                    }
                    CanonicalMarkers::Polygons {
                        points,
                        shape,
                        radius,
                    } => {
                        let offsets = coordinates::BuiltinPolygonOffsets::top_down(*shape, *radius);
                        let outset = stroke * crate::render::backend::POLYGON_MITER_LIMIT / 2.;
                        let mut ink = InkExtent::Empty;
                        for (index, &p) in points.iter().enumerate() {
                            if index.is_multiple_of(1024) {
                                crate::operation::check()?;
                            }
                            let x0 = coordinates::CanonicalCoordinate::from_quanta(
                                p.x + offsets.min_x(),
                            )
                            .value();
                            let x1 = coordinates::CanonicalCoordinate::from_quanta(
                                p.x + offsets.max_x(),
                            )
                            .value();
                            let y0 = coordinates::CanonicalCoordinate::from_quanta(
                                p.y + offsets.min_y(),
                            )
                            .value();
                            let y1 = coordinates::CanonicalCoordinate::from_quanta(
                                p.y + offsets.max_y(),
                            )
                            .value();
                            ink = ink.union(bounds([(x0, y0), (x1, y1)], outset)?.clipped(clip));
                        }
                        ink
                    }
                    CanonicalMarkers::HollowPolygons {
                        points,
                        shape,
                        radius,
                        stroke_width,
                    } => {
                        let sw = stroke_width.value();
                        if scatter.color.get_alpha() == 0.0 || sw <= 0.0 {
                            InkExtent::Empty
                        } else {
                            let offsets =
                                coordinates::BuiltinPolygonOffsets::top_down(*shape, *radius);
                            let outset = sw * crate::render::backend::POLYGON_MITER_LIMIT / 2.;
                            let mut ink = InkExtent::Empty;
                            for (index, &p) in points.iter().enumerate() {
                                if index.is_multiple_of(1024) {
                                    crate::operation::check()?;
                                }
                                let x0 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.x + offsets.min_x(),
                                )
                                .value();
                                let x1 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.x + offsets.max_x(),
                                )
                                .value();
                                let y0 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.y + offsets.min_y(),
                                )
                                .value();
                                let y1 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.y + offsets.max_y(),
                                )
                                .value();
                                ink =
                                    ink.union(bounds([(x0, y0), (x1, y1)], outset)?.clipped(clip));
                            }
                            ink
                        }
                    }
                    CanonicalMarkers::OpenStrokes {
                        points,
                        shape,
                        radius,
                        stroke_width,
                    } => {
                        let sw = stroke_width.value();
                        if scatter.color.get_alpha() == 0.0 || sw <= 0.0 {
                            InkExtent::Empty
                        } else {
                            let offsets =
                                coordinates::BuiltinOpenStrokeOffsets::top_down(*shape, *radius);
                            let outset = sw / 2.;
                            let mut ink = InkExtent::Empty;
                            for (index, &p) in points.iter().enumerate() {
                                if index.is_multiple_of(1024) {
                                    crate::operation::check()?;
                                }
                                let x0 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.x + offsets.min_x(),
                                )
                                .value();
                                let x1 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.x + offsets.max_x(),
                                )
                                .value();
                                let y0 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.y + offsets.min_y(),
                                )
                                .value();
                                let y1 = coordinates::CanonicalCoordinate::from_quanta(
                                    p.y + offsets.max_y(),
                                )
                                .value();
                                ink =
                                    ink.union(bounds([(x0, y0), (x1, y1)], outset)?.clipped(clip));
                            }
                            ink
                        }
                    }
                }
            }
        }
        PlannedCall::Line { points, style } => {
            let stroke = stroke(style.color, style.width.value());
            if stroke == 0.0 {
                InkExtent::Empty
            } else {
                path_extents(points.windows(2), stroke / 2., clip)?
            }
        }
        PlannedCall::Polygon { points, style } => {
            let positive = crate::render::geometry::polygon_has_positive_area(points)?;
            let stroke = if style.stroke_inside {
                if positive {
                    stroke(style.stroke, style.stroke_width.value())
                } else {
                    0.0
                }
            } else if points.windows(2).any(|pair| pair[0] != pair[1]) {
                stroke(style.stroke, style.stroke_width.value())
            } else {
                0.
            };
            if style.stroke_inside {
                if !positive || (!style.fill_is_visible() && stroke == 0.0) {
                    InkExtent::Empty
                } else {
                    bounds(coordinates(points), 0.0)?
                }
            } else if stroke == 0.0 && (!style.fill_is_visible() || !positive) {
                InkExtent::Empty
            } else {
                bounds(
                    coordinates(points),
                    stroke * crate::render::backend::POLYGON_MITER_LIMIT / 2.,
                )?
            }
        }
        PlannedCall::LinearGradient(gradient) if !gradient_has_ink(&gradient.stops) => {
            InkExtent::Empty
        }
        PlannedCall::LinearGradient(gradient) => {
            InkExtent::Bounds(Rect::from_canonical(gradient.bounds)?)
        }
        PlannedCall::PlannedText(text) => text_extent(&text.canonical, clip)?,
        PlannedCall::RoundedRect(rounded) => {
            let stroke = stroke(rounded.stroke, rounded.stroke_width.value());
            if rounded.bounds.width.units() == 0
                || rounded.bounds.height.units() == 0
                || (rounded.color.get_alpha() == 0.0 && stroke == 0.0)
            {
                InkExtent::Empty
            } else {
                let rect = Rect::from_canonical(rounded.bounds)?;
                bounds(
                    [
                        (rect.left(), rect.top()),
                        (rect.left() + rect.width(), rect.top() + rect.height()),
                    ],
                    stroke / 2.,
                )?
            }
        }
        PlannedCall::PlannedBracket(bracket) => {
            let canonical = &bracket.canonical;
            let stroke = stroke(canonical.color, canonical.width.value());
            let path = if stroke == 0.0 {
                InkExtent::Empty
            } else {
                bounds(coordinates(&canonical.points), stroke / 2.)?
            };
            path.union(text_extent(&canonical.text, clip)?)
        }
        PlannedCall::Fixed(content) => content.ink(),
        PlannedCall::VectorPath(path) => vector_path_extent(path, clip, masks)?,
        PlannedCall::InlineImage(image) => inline_image_extent(image, clip)?,
        _ => InkExtent::Empty,
    })
}

fn batch_geometry(calls: &[PlannedCall], viewport: Rect) -> Result<(InkExtent, Vec<Rect>)> {
    let mut ink = InkExtent::Empty;
    let mut clips = Vec::new();
    let mut stack = vec![(Some(viewport), 0_usize)];
    let mut masks = Vec::new();
    for (index, call) in calls.iter().enumerate() {
        if index.is_multiple_of(64) {
            crate::operation::checkpoint()?;
        }
        match call {
            PlannedCall::Viewport(calls) => {
                let Some(PlannedCall::BeginNativeView(view)) = calls.first() else {
                    return Err(Error::Render("missing native viewport".into()));
                };
                if let Some(local) = stack
                    .last()
                    .and_then(|(clip, _)| *clip)
                    .map(|clip| view.local_clip(clip))
                    .transpose()?
                    .flatten()
                {
                    let (extent, inner) = batch_geometry(calls, local)?;
                    ink = ink.union(match extent {
                        InkExtent::Bounds(rect) => InkExtent::Bounds(view.page(rect)?),
                        other => other,
                    });
                    crate::data::source::reserve_source(&mut clips, inner.len())?;
                    for rect in inner {
                        clips.push(view.page(rect)?);
                    }
                }
            }
            // Preserve the recorded calls for replay and extraction, but a
            // zero-opacity group has no ink, including in nested clip scopes.
            PlannedCall::BeginCompositeGroup { opacity, .. } => {
                let active = stack
                    .last()
                    .and_then(|(prior, _)| *prior)
                    .filter(|_| *opacity > 0.);
                crate::data::source::reserve_source(&mut stack, 1)?;
                stack.push((active, masks.len()));
            }
            PlannedCall::BeginClip(clip) => {
                let rect = Rect::from_canonical(*clip)?;
                crate::data::source::reserve_source(&mut clips, 1)?;
                clips.push(rect);
                let effective = stack
                    .last()
                    .and_then(|(prior, _)| *prior)
                    .and_then(|prior| prior.intersection(rect));
                crate::data::source::reserve_source(&mut stack, 1)?;
                stack.push((effective, masks.len()));
            }
            PlannedCall::BeginPathClip { contour, fill_rule } => {
                let prior = stack.last().and_then(|(prior, _)| *prior);
                let mask = crate::render::ink::geometry::ClipPath::new(contour, *fill_rule);
                let bounds = mask.bounds()?;
                let effective = prior
                    .filter(|_| bounds.width() > 0.0 && bounds.height() > 0.0)
                    .and_then(|prior| prior.intersection(bounds));
                if let Some(r) = effective {
                    crate::data::source::reserve_source(&mut clips, 1)?;
                    clips.push(r);
                }
                let outer_masks = masks.len();
                crate::data::source::reserve_source(&mut masks, 1)?;
                masks.push(mask);
                crate::data::source::reserve_source(&mut stack, 1)?;
                stack.push((effective, outer_masks));
            }
            PlannedCall::EndClip | PlannedCall::EndCompositeGroup => {
                if let Some((_, outer_masks)) = stack.pop() {
                    masks.truncate(outer_masks);
                }
            }
            _ => {
                if let PlannedCall::Fixed(content) = call {
                    crate::data::source::reserve_source(&mut clips, 1)?;
                    clips.push(content.frame);
                }
                if let Some(clip) = call.text_clip() {
                    crate::data::source::reserve_source(&mut clips, 1)?;
                    clips.push(Rect::from_canonical(*clip)?);
                }
                if let Some(clip) = stack.last().and_then(|(clip, _)| *clip) {
                    ink = ink.union(extent(call, viewport, clip, &masks)?.clipped(clip));
                }
            }
        }
    }
    if stack.len() != 1 {
        return Err(Error::Render("paint batch has unclosed clip scopes".into()));
    }
    Ok((ink, clips))
}

fn emit_calls(
    calls: &[PlannedCall],
    serializer: &mut SvgSerializer<CountBuffer>,
    semantics: &mut crate::output::accessibility::capture::Plan,
) -> Result<()> {
    for call in calls {
        crate::operation::check()?;
        call.emit_svg(serializer, semantics)?;
    }
    Ok(())
}

// Counting and actual emission use the same admitted native calls. The
// serialization buffers reorder root paper, panel paper and grids before the
// ordinary body. Record their physical ranges here rather than infer order
// from SVG element names or equal clip rectangles.
pub(super) fn emit(
    calls: &[PlannedCall],
    captures: &[PaintCapture],
    serializer: &mut SvgSerializer<CountBuffer>,
    viewport: Option<Rect>,
    mut cuts: Option<&mut Vec<ReplayCut>>,
    semantics: &mut crate::output::accessibility::capture::Plan,
) -> Result<Vec<PaintBatch>> {
    let Some(viewport) = viewport else {
        emit_calls(calls, serializer, semantics)?;
        return Ok(Vec::new());
    };
    let mut batches = Vec::new();
    crate::data::source::reserve_source(&mut batches, captures.len())?;
    let mut cursor = 0;
    for capture in captures {
        if cursor != capture.start || serializer.paint_scope_depth() != 0 {
            return Err(Error::Render(
                "native paint inventory has an unclosed or unowned range".into(),
            ));
        }
        let before = serializer.paint_offsets();
        let batch_calls = &calls[capture.start..capture.end];
        emit_calls(batch_calls, serializer, semantics)?;
        cursor = capture.end;
        if serializer.paint_scope_depth() != 0 {
            return Err(Error::Render(
                "native paint batch leaves a scope open".into(),
            ));
        }
        let (ink, clips) = batch_geometry(batch_calls, viewport)?;
        if ink == InkExtent::Empty {
            continue;
        }
        let after = serializer.paint_offsets();
        let mut changed = (0..before.len()).filter(|&index| before[index] != after[index]);
        let buffer = changed
            .next()
            .ok_or_else(|| Error::Render("painted batch produced no native paint range".into()))?;
        if changed.next().is_some() {
            return Err(Error::Render(
                "paint batch crosses reordered native emission buffers".into(),
            ));
        }
        if let Some(cuts) = cuts.as_deref_mut() {
            crate::layout::fit::reserve_growth(cuts, 2, "pick paint cuts")?;
            cuts.push(ReplayCut {
                call: capture.start,
                buffer,
                offset: before[buffer],
            });
            cuts.push(ReplayCut {
                call: capture.end,
                buffer,
                offset: after[buffer],
            });
        }
        batches.push(PaintBatch {
            reference: capture.reference.clone(),
            clips,
            ink,
            buffer,
            range: before[buffer]..after[buffer],
        });
    }
    if cursor != calls.len() {
        return Err(Error::Render(
            "native paint inventory omitted final drawing calls".into(),
        ));
    }
    Ok(batches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{
        coordinates::{CanonicalBox, CanonicalCoordinate, CanonicalRoundedBox},
        primitives::{CanonicalFillStyle, CanonicalScatter},
    };
    use crate::Color;

    fn point(x: i64, y: i64) -> CanonicalPoint {
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x * 1024),
            y: CanonicalCoordinate::from_quanta(y * 1024),
        }
    }

    #[test]
    fn individually_clipped_markers_do_not_manufacture_an_ink_extent() {
        let viewport = Rect::new(0., 0., 100., 100.).unwrap();
        let qpoint = |x: i64, y: i64| coordinates::QuantumPoint {
            x: x * 1024,
            y: y * 1024,
        };
        let call = PlannedCall::Scatter(CanonicalScatter {
            markers: CanonicalMarkers::Circles {
                points: vec![qpoint(-10, 50), qpoint(110, 50)],
                radius: CanonicalCoordinate::from_quanta(1024),
            },
            color: Color::rgb(0, 0, 0),
            outline: None,
        });
        assert_eq!(
            batch_geometry(&[call], viewport).unwrap().0,
            InkExtent::Empty
        );
    }

    #[test]
    fn retraced_polygon_and_degenerate_rectangle_have_no_ink() {
        let viewport = Rect::new(0., 0., 100., 100.).unwrap();
        let black = Color::rgb(0, 0, 0);
        let fill = PlannedCall::Polygon {
            points: vec![point(10, 10), point(90, 90), point(50, 50)],
            style: CanonicalFillStyle {
                color: black,
                hatch: None,
                crisp_edges: false,
                stroke: black,
                stroke_width: CanonicalCoordinate::from_quanta(0),
                stroke_inside: false,
            },
        };
        assert_eq!(
            extent(&fill, viewport, viewport, &[]).unwrap(),
            InkExtent::Empty
        );
        let zero = CanonicalCoordinate::from_quanta(0);
        let rounded = PlannedCall::RoundedRect(CanonicalRoundedBox {
            bounds: CanonicalBox {
                x: zero,
                y: zero,
                width: CanonicalCoordinate::from_quanta(10 * 1024),
                height: zero,
            },
            radius: zero,
            stroke_width: CanonicalCoordinate::from_quanta(1024),
            color: black,
            stroke: black,
        });
        assert_eq!(
            extent(&rounded, viewport, viewport, &[]).unwrap(),
            InkExtent::Empty
        );
    }
}
