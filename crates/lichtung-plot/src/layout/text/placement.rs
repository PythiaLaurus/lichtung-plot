//! One measured block/reference transform shared by text owners and final geometry.

use super::ResolvedTextPlan;
use crate::layout::PixelRect;
use crate::render::backend::{
    PlannedTextOrigin, PlannedTextPlacement, Point2D, TextAnchor as BackendAnchor,
};
use crate::text::layout::VerticalAnchor;
use crate::{
    text::{TextAnchor, TextOffsetFrame},
    Error,
};

// With no explicit anchor the role owns the reference point. Place the
// rotated footprint in its reserved band; don't rotate a first baseline
// already aligned to the unrotated top. Offsets apply only at placement.
pub(crate) fn rotation_origin(text: &ResolvedTextPlan) -> Result<Option<PixelRect>, Error> {
    let Some(rotation) = text.selected_rotation.filter(|r| r.get_degrees() != 0.) else {
        return Ok(None);
    };
    if text
        .request
        .as_ref()
        .is_some_and(|r| r.instructions().anchor.is_some())
    {
        return Ok(None);
    }
    let local = at(
        text,
        Point2D::new(0., 0.),
        crate::text::TextAnchor::first_baseline(match text.style.alignment {
            super::PhysicalTextAlignment::Start => 0.,
            super::PhysicalTextAlignment::Center => 0.5,
            super::PhysicalTextAlignment::End => 1.,
        })?,
        rotation.get_degrees(),
        false,
        None,
    )?;
    let b = footprint(local, text)?;
    let floor = |v: f64| (v * 1024.).floor() / 1024.;
    Ok(Some(PixelRect::new(
        floor(b.x0),
        -floor(-b.x1),
        floor(b.y0),
        -floor(-b.y1),
    )))
}

pub(crate) fn reserve_rotation(text: ResolvedTextPlan) -> Result<ResolvedTextPlan, Error> {
    match rotation_origin(&text)? {
        Some(local) => text.with_occupied_rotation(local),
        None => Ok(text),
    }
}

/// Position the occupied extent, then recover the anchor of the original
/// (possibly clipped) block. A heading or panel row supplies its first
/// baseline; a shared header is centered vertically inside the band.
#[expect(
    clippy::cast_precision_loss,
    reason = "block coordinates and dimensions are bounded canonical quanta"
)]
pub(crate) fn place_block(
    text: &ResolvedTextPlan,
    region: PixelRect,
    alignment: crate::text::TextAlignment,
    baseline: Option<f64>,
) -> Result<(PlannedTextPlacement, PixelRect), Error> {
    use crate::text::TextAlignment;
    let (width, height) = text.occupied_size();
    let center =
        |start: f64, spare: f64| (start * 1024.0 + spare * 512.0).round_ties_even() / 1024.0;
    let left = match alignment {
        TextAlignment::Start => region.x0,
        TextAlignment::Center => center(region.x0, region.width() - width),
        TextAlignment::End => region.x1 - width,
    };
    let top = if baseline.is_some() {
        region.y1
    } else {
        center(region.y0, region.height() - height) + height
    };
    let bounds = PixelRect::new(left, left + width, top - height, top);
    let half = |extent| {
        crate::render::backend::nearest_even_text_half(extent)
            .map(|q| q as f64 / 1024.0)
            .ok_or_else(|| Error::Render("text block half extent overflowed".into()))
    };
    let line_alignment = match text.style.alignment {
        super::PhysicalTextAlignment::Start => TextAlignment::Start,
        super::PhysicalTextAlignment::Center => TextAlignment::Center,
        super::PhysicalTextAlignment::End => TextAlignment::End,
    };
    let (mut x, anchor) = line_alignment.resolve_physical(left, left + text.width());
    if line_alignment == TextAlignment::Center {
        x = left + half(text.width_quanta)?;
    }
    let placement = if let Some(local) = rotation_origin(text)? {
        let default = PlannedTextPlacement::baseline(Point2D::new(0., 0.), anchor, 0.);
        let mut placed = resolve(default, text, None)?;
        placed.position.x += left - local.x0;
        placed.position.y += top - local.y1;
        placed
    } else {
        let default = if let Some(y) = baseline {
            PlannedTextPlacement::baseline(Point2D::new(x, y), anchor, 0.)
        } else {
            PlannedTextPlacement::middle(
                Point2D::new(x, top - half(text.height_quanta)?),
                anchor,
                0.,
            )
        };
        resolve(default, text, Some(region))?
    };
    Ok((placement, bounds))
}

pub(crate) fn resolve(
    default: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
    region: Option<PixelRect>,
) -> Result<PlannedTextPlacement, Error> {
    let Some(request) = &plan.request else {
        return Ok(default);
    };
    let request = request.instructions();
    let aligned = matches!(
        (default.anchor, plan.style.alignment),
        (BackendAnchor::Start, super::PhysicalTextAlignment::Start)
            | (BackendAnchor::Middle, super::PhysicalTextAlignment::Center)
            | (BackendAnchor::End, super::PhysicalTextAlignment::End)
    );
    if request.anchor.is_none()
        && request.offset.is_none()
        && request.orientation.is_none()
        && request.rotation_mode.is_none()
        && aligned
    {
        return Ok(default);
    }
    let anchor = request.anchor.unwrap_or_else(|| from_default(default));
    let reference = if let (Some(_), Some(region)) = (request.anchor, region) {
        let vertical = match anchor.vertical {
            VerticalAnchor::Fraction(value) => value.get(),
            _ => 0.0,
        };
        Point2D::new(
            region.x0 + anchor.horizontal.get() * region.width(),
            region.y1 - vertical * region.height(),
        )
    } else {
        default.position
    };
    at(
        plan,
        reference,
        anchor,
        default.rotation,
        default.reverse_lines && request.orientation.is_none(),
        request.offset,
    )
}

fn from_default(placement: PlannedTextPlacement) -> TextAnchor {
    let horizontal = match placement.anchor {
        BackendAnchor::Start => 0.0,
        BackendAnchor::Middle => 0.5,
        BackendAnchor::End => 1.0,
    };
    match placement.origin {
        PlannedTextOrigin::Middle => TextAnchor::fractions(horizontal, 0.5).expect("finite preset"),
        PlannedTextOrigin::Baseline => {
            TextAnchor::first_baseline(horizontal).expect("finite preset")
        }
    }
}

/// Reconstruct the already resolved reference, independently of block dimensions.
pub(crate) fn remeasure(
    placement: PlannedTextPlacement,
    old: &ResolvedTextPlan,
    new: &ResolvedTextPlan,
) -> Result<PlannedTextPlacement, Error> {
    let instructions = old
        .request
        .as_ref()
        .map(crate::text::TextLayout::instructions);
    let anchor = instructions
        .and_then(|request| request.anchor)
        .unwrap_or_else(|| from_default(placement));
    let offset = instructions.and_then(|request| request.offset);
    let local = at(
        old,
        Point2D::new(0.0, 0.0),
        anchor,
        placement.rotation,
        placement.reverse_lines,
        offset,
    )?;
    at(
        new,
        Point2D::new(
            placement.position.x - local.position.x,
            placement.position.y - local.position.y,
        ),
        anchor,
        placement.rotation,
        placement.reverse_lines,
        offset,
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "measured block coordinates are bounded canonical quanta"
)]
pub(crate) fn at(
    plan: &ResolvedTextPlan,
    reference: Point2D,
    anchor: TextAnchor,
    rotation: f64,
    reverse_lines: bool,
    offset: Option<crate::text::TextOffset>,
) -> Result<PlannedTextPlacement, Error> {
    let instructions = plan
        .request
        .as_ref()
        .map(crate::text::TextLayout::instructions);
    let rotation = plan.selected_rotation.map_or_else(
        || {
            instructions
                .and_then(|request| request.orientation.as_ref())
                .map_or(Ok(rotation), |request| match &request.0 {
                    crate::text::orientation::Orientation::Fixed(angle) => Ok(angle.0.get()),
                    crate::text::orientation::Orientation::Data(..) => Err(Error::Render(
                        "data text orientation requires its actual projection before measurement"
                            .into(),
                    )),
                    crate::text::orientation::Orientation::Automatic(..) => Err(Error::Data(
                        "automatic orientation requires an actual tick group".into(),
                    )),
                })
        },
        |angle| Ok(angle.0.get()),
    )?;
    // Use the same local origin as frozen glyphs and their bounds. For odd
    // extents, rounding the translated center would depend on the parity of
    // the page coordinate and could push a corner label one quantum outside.
    let alignment = match plan.style.alignment {
        super::PhysicalTextAlignment::Start => BackendAnchor::Start,
        super::PhysicalTextAlignment::Center => BackendAnchor::Middle,
        super::PhysicalTextAlignment::End => BackendAnchor::End,
    };
    let mut placement = PlannedTextPlacement::middle(reference, alignment, rotation);
    let horizontal = placement.reference_x(plan)? as f64 / 1024.0;
    let vertical = placement.reference_y(plan)? as f64 / 1024.0;
    let baseline = |value: Option<i64>| value.map_or(0.0, |value| value as f64 / 1024.0);
    let anchor_y = match anchor.vertical {
        VerticalAnchor::Fraction(value) if matches!(value.get(), 0.5) => vertical,
        VerticalAnchor::Fraction(value) => plan.height() * value.get(),
        VerticalAnchor::FirstBaseline => baseline(plan.first_baseline_quanta),
        VerticalAnchor::CenterBaseline => f64::midpoint(
            baseline(plan.first_baseline_quanta),
            baseline(plan.last_baseline_quanta),
        ),
    };
    let anchor_x = match (alignment, anchor.horizontal.get()) {
        (BackendAnchor::Middle, 0.5) => horizontal,
        (_, fraction) => plan.width() * fraction,
    };
    let mut local = (horizontal - anchor_x, vertical - anchor_y);
    let mut screen = (0.0, 0.0);
    if let Some(offset) = offset {
        match offset.frame {
            TextOffsetFrame::Screen => screen = (offset.dx.get(), offset.dy.get()),
            TextOffsetFrame::TextLocal => {
                local.0 += offset.dx.get();
                local.1 += offset.dy.get();
            }
        }
    }
    let (sine, cosine) = match rotation {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        -90.0 => (-1.0, 0.0),
        _ => rotation.to_radians().sin_cos(),
    };
    let position = Point2D::new(
        reference.x + screen.0 + local.0 * cosine - local.1 * sine,
        reference.y - screen.1 - local.0 * sine - local.1 * cosine,
    );
    let canonical = crate::render::coordinates::canonical_text(
        position,
        rotation,
        crate::render::coordinates::CoordinatePrecision::CssQuantum,
    )?;
    placement.position = canonical.position.value();
    placement.reverse_lines = reverse_lines;
    if instructions.is_some_and(|request| {
        request.rotation_mode == Some(crate::text::TextRotationMode::AlignAfterRotation)
    }) {
        placement.position = align_after_rotation(placement, plan, reference, anchor, screen)?;
    }
    Ok(placement)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "local rotated-alignment offsets are bounded canonical CSS quanta"
)]
fn align_after_rotation(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
    reference: Point2D,
    anchor: TextAnchor,
    screen: (f64, f64),
) -> Result<Point2D, Error> {
    let local = PlannedTextPlacement {
        position: Point2D::new(0.0, 0.0),
        ..placement
    };
    let bounds = logical_bounds(local, plan)?;
    let dx = crate::layout::kernel::nearest_spatial_quanta(
        screen.0 - (bounds.x0 + anchor.horizontal.get() * bounds.width()),
    )? as f64
        / 1024.0;
    let y = if let VerticalAnchor::Fraction(fraction) = anchor.vertical {
        let dy = crate::layout::kernel::nearest_spatial_quanta(
            -screen.1 - (bounds.y1 - fraction.get() * bounds.height()),
        )? as f64
            / 1024.0;
        reference.y + dy
    } else {
        placement.position.y
    };
    Ok(crate::render::coordinates::canonical_text(
        Point2D::new(reference.x + dx, y),
        placement.rotation,
        crate::render::coordinates::CoordinatePrecision::CssQuantum,
    )?
    .position
    .value())
}

/// Keep visible glyphs centered along the spine. The perpendicular
/// placement, including the shared baseline across a row, stays unchanged.
#[expect(
    clippy::cast_precision_loss,
    reason = "local tick-centering offsets are bounded canonical CSS quanta"
)]
pub(crate) fn center_tick_ink(
    placement: &mut PlannedTextPlacement,
    plan: &ResolvedTextPlan,
    horizontal: bool,
    coordinate: f64,
) {
    if plan.request.as_ref().is_some_and(|layout| {
        let r = layout.instructions();
        r.anchor.is_some() || r.offset.is_some()
    }) {
        return;
    }
    // Center in local coordinates around `coordinate` so odd-quantum extents
    // round independently of page-coordinate parity.
    let local_coord = if horizontal {
        placement.position.x - coordinate
    } else {
        placement.position.y - coordinate
    };
    let mut local = *placement;
    local.position = if horizontal {
        Point2D::new(local_coord, 0.0)
    } else {
        Point2D::new(0.0, local_coord)
    };
    let delta = if placement.rotation == 0. {
        let Some(ink) = crate::render::geometry::planned_text_ink_bounds(
            plan,
            local.position,
            local.anchor,
            local.rotation,
            local.origin,
            local.reverse_lines,
        ) else {
            return;
        };
        if horizontal {
            -f64::midpoint(ink.left, ink.right)
        } else {
            -f64::midpoint(ink.bottom, ink.top)
        }
    } else {
        let Ok(bounds) = footprint(local, plan) else {
            return;
        };
        if horizontal {
            -f64::midpoint(bounds.x0, bounds.x1)
        } else {
            -f64::midpoint(bounds.y0, bounds.y1)
        }
    };
    let Ok(quanta) = crate::layout::kernel::nearest_spatial_quanta(local_coord + delta) else {
        return;
    };
    let centered = quanta as f64 / 1024.0;
    if horizontal {
        placement.position.x = coordinate + centered;
    } else {
        placement.position.y = coordinate + centered;
    }
}

pub(crate) fn logical_bounds(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<PixelRect, Error> {
    rectangle_bounds(placement, plan, plan.width_quanta, plan.height_quanta)
}

/// The actual logical/paint footprint, after text-local clipping or hiding.
pub(crate) fn footprint(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<PixelRect, Error> {
    let mut bounds = logical_bounds(placement, plan)?;
    if let Some(ink) = crate::render::geometry::planned_text_ink_bounds(
        plan,
        placement.position,
        placement.anchor,
        placement.rotation,
        placement.origin,
        placement.reverse_lines,
    ) {
        bounds = PixelRect::new(
            bounds.x0.min(ink.left),
            bounds.x1.max(ink.right),
            bounds.y0.min(ink.bottom),
            bounds.y1.max(ink.top),
        );
    }
    if let Some(clip) = paint_clip(placement, plan)? {
        let x0 = bounds.x0.max(clip.x0);
        let y0 = bounds.y0.max(clip.y0);
        bounds = PixelRect::new(
            x0,
            bounds.x1.min(clip.x1).max(x0),
            y0,
            bounds.y1.min(clip.y1).max(y0),
        );
    }
    Ok(bounds)
}

/// Apply only an actual spatial fit miss. Font/projection/arithmetic errors remain fatal.
pub(crate) fn contain(
    plan: ResolvedTextPlan,
    placement: PlannedTextPlacement,
    region: PixelRect,
    scope: &crate::layout::fit::FitScope,
) -> Result<ResolvedTextPlan, crate::layout::fit::PlanError> {
    let bounds = footprint(placement, &plan)?;
    if plan.lines.is_empty()
        || (bounds.x0 >= region.x0
            && bounds.x1 <= region.x1
            && bounds.y0 >= region.y0
            && bounds.y1 <= region.y1)
    {
        return Ok(plan);
    }
    let failure = plan
        .request
        .as_ref()
        .and_then(|request| request.instructions().overflow.as_ref())
        .map_or(crate::text::TextFailure::Error, |overflow| overflow.failure);
    match failure {
        crate::text::TextFailure::Error => Err(scope
            .failure(
                crate::layout::fit::FitKind::Text,
                format!("transformed text exceeds its assigned region: footprint {bounds:?}, region {region:?}"),
            )
            .into()),
        crate::text::TextFailure::Hide => Ok(plan.hide()?),
        crate::text::TextFailure::Clip => Ok(plan.clip_region(region)),
        crate::text::TextFailure::Visible => Ok(plan),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "logical extents use the same bounded quanta as frozen glyph origins"
)]
fn rectangle_bounds(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
    width: i64,
    height: i64,
) -> Result<PixelRect, Error> {
    let left = -placement.reference_x(plan)?;
    let top = placement.reference_y(plan)?;
    let (sine, cosine) = match placement.rotation {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        -90.0 => (-1.0, 0.0),
        _ => placement.rotation.to_radians().sin_cos(),
    };
    let corners = [
        (left, top),
        (left + width, top),
        (left, top - height),
        (left + width, top - height),
    ]
    .map(|(x, y)| {
        let x = x as f64 / 1024.0;
        let y = y as f64 / 1024.0;
        Point2D::new(
            placement.position.x + x * cosine + y * sine,
            placement.position.y - x * sine + y * cosine,
        )
    });
    let lower = |axis: fn(&Point2D) -> f64| corners.iter().map(axis).fold(f64::INFINITY, f64::min);
    let upper =
        |axis: fn(&Point2D) -> f64| corners.iter().map(axis).fold(f64::NEG_INFINITY, f64::max);
    Ok(PixelRect::new(
        lower(|p| p.x),
        upper(|p| p.x),
        lower(|p| p.y),
        upper(|p| p.y),
    ))
}

pub(crate) fn paint_clip(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<Option<PixelRect>, Error> {
    let local = plan
        .clip_size
        .map(|(width, height)| {
            rectangle_bounds(
                placement,
                plan,
                width.min(plan.width_quanta),
                height.min(plan.height_quanta),
            )
        })
        .transpose()?;
    let region = plan.paint_region.map(|values| {
        let [x0, x1, y0, y1] = values.map(f64::from_bits);
        PixelRect::new(x0, x1, y0, y1)
    });
    Ok(match (local, region) {
        (Some(a), Some(b)) => {
            let x0 = a.x0.max(b.x0);
            let y0 = a.y0.max(b.y0);
            Some(PixelRect::new(
                x0,
                a.x1.min(b.x1).max(x0),
                y0,
                a.y1.min(b.y1).max(y0),
            ))
        }
        (local, region) => local.or(region),
    })
}

#[test]
fn corner_anchors_keep_odd_sized_blocks_on_the_requested_edges() -> crate::Result<()> {
    let mut plan = super::tests::plan("A", i64::MAX, super::PhysicalTextAlignment::Center);
    // A center half-way between quanta must round in local coordinates.
    let content = std::sync::Arc::make_mut(&mut plan.payload_mut_for_test().content);
    content.width_quanta |= 1;
    content.height_quanta |= 1;
    let point = Point2D::new(20. + 1. / 1024., 50. + 1. / 1024.);
    let place = |anchor| at(&plan, point, anchor, 0., false, None);
    let top = logical_bounds(place(TextAnchor::top_left())?, &plan)?;
    let bottom = logical_bounds(place(TextAnchor::bottom_right())?, &plan)?;
    assert_eq!(Point2D::new(top.x0, top.y1), point);
    assert_eq!(Point2D::new(bottom.x1, bottom.y0), point);
    assert_eq!(place(TextAnchor::center())?.position, point);
    Ok(())
}

#[test]
fn center_tick_ink_and_align_after_rotation_ignore_page_coordinate_parity() -> crate::Result<()> {
    let mut plan = super::tests::plan("A", i64::MAX, super::PhysicalTextAlignment::Center);
    {
        let content = plan.payload_mut_for_test();
        content.width_quanta |= 1;
        content.height_quanta |= 1;
        let ink = content.lines[0].ink_quanta.as_mut().expect("ink bounds");
        ink.right += i64::from((ink.right - ink.left) & 1 == 0);
        ink.top += i64::from((ink.top - ink.bottom) & 1 == 0);
    }
    let (even, odd) = (40.0, 40.0 + 1.0 / 1024.0);
    let snap = |mut p: PlannedTextPlacement| -> crate::Result<PlannedTextPlacement> {
        p.position = crate::render::coordinates::canonical_text(
            p.position,
            p.rotation,
            crate::render::coordinates::CoordinatePrecision::CssQuantum,
        )?
        .position
        .value();
        Ok(p)
    };
    let overhang = |p: PlannedTextPlacement, horizontal: bool, coord: f64| -> (f64, f64) {
        let b = if p.rotation == 0.0 {
            let r = crate::render::geometry::planned_text_ink_bounds(
                &plan,
                p.position,
                p.anchor,
                p.rotation,
                p.origin,
                p.reverse_lines,
            )
            .expect("unrotated ink");
            (r.left, r.right, r.bottom, r.top)
        } else {
            let r = footprint(p, &plan).expect("rotated footprint");
            (r.x0, r.x1, r.y0, r.y1)
        };
        if horizontal {
            (coord - b.0, b.1 - coord)
        } else {
            (coord - b.2, b.3 - coord)
        }
    };

    for rotation in [0.0, 90.0] {
        for horizontal in [false, true] {
            let anchor = if horizontal {
                TextAnchor::center()
            } else {
                TextAnchor::center_right()
            };
            let mut local = at(&plan, Point2D::new(0.0, 0.0), anchor, rotation, false, None)?;
            center_tick_ink(&mut local, &plan, horizontal, 0.0);
            let shifted = |coord: f64| -> crate::Result<(f64, f64)> {
                let mut p = local;
                if horizontal {
                    p.position.x += coord;
                } else {
                    p.position.y += coord;
                }
                Ok(overhang(snap(p)?, horizontal, coord))
            };
            assert_eq!(shifted(even)?, shifted(odd)?);

            let direct = |coord: f64| -> crate::Result<(f64, f64)> {
                let pos = if horizontal {
                    Point2D::new(coord, 12.0)
                } else {
                    Point2D::new(12.0, coord)
                };
                let mut p = at(&plan, pos, anchor, rotation, false, None)?;
                center_tick_ink(&mut p, &plan, horizontal, coord);
                Ok(overhang(snap(p)?, horizontal, coord))
            };
            assert_eq!(direct(even)?, direct(odd)?);
        }
    }

    let layout = crate::text::TextLayout::default()
        .rotation(crate::text::TextRotation::degrees(90.0)?)
        .anchor(TextAnchor::center())
        .rotation_mode(crate::text::TextRotationMode::AlignAfterRotation);
    let aligned_plan = plan.with_request(Some(&layout));
    let local = at(
        &aligned_plan,
        Point2D::new(0.0, 0.0),
        TextAnchor::center(),
        0.0,
        false,
        None,
    )?;
    let aligned = |coord: f64| -> crate::Result<(f64, f64)> {
        let mut p = local;
        p.position.y += coord;
        let b = logical_bounds(snap(p)?, &aligned_plan)?;
        Ok((coord - b.y0, b.y1 - coord))
    };
    assert_eq!(aligned(even)?, aligned(odd)?);
    Ok(())
}
