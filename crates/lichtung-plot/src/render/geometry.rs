//! Retained primitive ink and collision geometry. The validating backend is a test oracle only.

use std::collections::HashMap;

use crate::numeric::interval::Interval as StrokeInterval;
use crate::Error;

#[cfg(test)]
use crate::font::canonical::PreparedFontEnvironment;
#[cfg(test)]
use crate::layout::{PhysicalTextAlignment, TextLineHeight, TextPlanInput, TextPlanProvenance};
use crate::layout::{PixelRect, ResolvedTextPlan, CSS_PIXEL_QUANTA};
use crate::render::backend::{
    self, FillStyle, GradientStop, LineStyle, PlannedSignificanceCall, PlannedTextOrigin,
    PlannedTextPlacement, Point2D, PointStyle, TextAnchor, POLYGON_MITER_LIMIT,
};
#[cfg(test)]
use crate::render::backend::{
    Backend, BracketOrientation, BracketStyle, SignificanceBracket, SurfaceRole, TextStyle,
};
#[cfg(test)]
use crate::render::coordinates::CanonicalBracket;
use crate::render::coordinates::{gradient_has_ink, CanonicalPoint};
#[cfg(test)]
use crate::style::PointShape;
#[cfg(test)]
use crate::theme::Color;

// Labels and annotation glyphs are less tolerable legend targets than translucent marks.
const ANNOTATION_COLLISION_WEIGHT: f64 = 100.0;

#[cfg(test)]
thread_local! {
    pub(crate) static GEOMETRY_BACKEND_BEGINS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GeometryBox {
    pub(crate) left: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
    pub(crate) top: f64,
    pub(crate) weight: f64,
}

impl GeometryBox {
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "compare the rounded float with the exact wide integer before directed correction"
    )]
    fn from_half_quanta(edges: [i128; 4]) -> Result<Self, Error> {
        let mut values = [0.0; 4];
        for (index, edge) in edges.into_iter().enumerate() {
            let upper = index % 2 == 1;
            let quanta = edge.div_euclid(2) + i128::from(upper && edge.rem_euclid(2) != 0);
            let quanta = i64::try_from(quanta)
                .map_err(|_| Error::Render("painted bound exceeds signed quantum range".into()))?;
            let mut value = quanta as f64;
            if upper && (value as i128) < i128::from(quanta) {
                value = value.next_up();
            } else if !upper && (value as i128) > i128::from(quanta) {
                value = value.next_down();
            }
            if value as i128 > i128::from(i64::MAX) || (value as i128) < i128::from(i64::MIN) {
                return Err(Error::Render(
                    "painted collision bound exceeds signed quantum range".into(),
                ));
            }
            values[index] = value / 1024.0;
        }
        Ok(Self {
            left: values[0],
            right: values[1],
            bottom: values[2],
            top: values[3],
            weight: 1.0,
        })
    }

    fn from_canonical_points(
        points: &[CanonicalPoint],
        padding_half_quanta: i128,
    ) -> Result<Option<Self>, Error> {
        if !(0..=i128::from(u64::MAX)).contains(&padding_half_quanta) {
            return Err(Error::Render(
                "painted padding exceeds signed quantum envelope".into(),
            ));
        }
        let Some(first) = points.first() else {
            return Ok(None);
        };
        let mut edges = [
            first.x.units(),
            first.x.units(),
            first.y.units(),
            first.y.units(),
        ];
        for point in &points[1..] {
            edges[0] = edges[0].min(point.x.units());
            edges[1] = edges[1].max(point.x.units());
            edges[2] = edges[2].min(point.y.units());
            edges[3] = edges[3].max(point.y.units());
        }
        // All operands are signed quanta; i128 preserves odd-width half-quanta.
        Self::from_half_quanta([
            2 * i128::from(edges[0]) - padding_half_quanta,
            2 * i128::from(edges[1]) + padding_half_quanta,
            2 * i128::from(edges[2]) - padding_half_quanta,
            2 * i128::from(edges[3]) + padding_half_quanta,
        ])
        .map(Some)
    }

    fn outward(self) -> Self {
        Self {
            left: (self.left * 1024.0).floor() / 1024.0,
            right: (self.right * 1024.0).ceil() / 1024.0,
            bottom: (self.bottom * 1024.0).floor() / 1024.0,
            top: (self.top * 1024.0).ceil() / 1024.0,
            ..self
        }
    }

    fn from_points(points: &[Point2D], padding: f64) -> Option<Self> {
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut bottom = f64::INFINITY;
        let mut top = f64::NEG_INFINITY;
        for point in points {
            left = left.min(point.x);
            right = right.max(point.x);
            bottom = bottom.min(point.y);
            top = top.max(point.y);
        }
        (!points.is_empty()).then_some(Self {
            left: left - padding,
            right: right + padding,
            bottom: bottom - padding,
            top: top + padding,
            weight: 1.0,
        })
    }

    fn clipped(self, clip: Option<PixelRect>) -> Option<Self> {
        let Some(clip) = clip else { return Some(self) };
        let bounds = Self {
            left: self.left.max(clip.x0),
            right: self.right.min(clip.x1),
            bottom: self.bottom.max(clip.y0),
            top: self.top.min(clip.y1),
            weight: self.weight,
        };
        (bounds.left < bounds.right && bounds.bottom < bounds.top).then_some(bounds)
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            right: self.right.max(other.right),
            bottom: self.bottom.min(other.bottom),
            top: self.top.max(other.top),
            weight: self.weight,
        }
    }

    pub(crate) fn overlap_area(self, other: Self, margin: f64) -> f64 {
        let width =
            (self.right.min(other.right + margin) - self.left.max(other.left - margin)).max(0.0);
        let height =
            (self.top.min(other.top + margin) - self.bottom.max(other.bottom - margin)).max(0.0);
        width * height * self.weight
    }
}

#[cfg(test)]
pub(crate) struct GeometryBackend {
    snapshot: GeometrySnapshot,
    font_environment: PreparedFontEnvironment,
    clips: Vec<PixelRect>,
    scopes: Vec<GeometryScope>,
    state: GeometryCanvasState,
}

/// Retained consequences of selected geometry, independent of backend sessions.
#[derive(Debug)]
pub(crate) struct GeometrySnapshot {
    bounds: Vec<GeometryBox>,
    text: Vec<PositionedText>,
}

#[derive(Debug)]
struct PositionedText {
    placement: PlannedTextPlacement,
    plan: ResolvedTextPlan,
    clip: Option<PixelRect>,
    bounds_index: Option<usize>,
}

#[cfg(test)]
impl std::ops::Deref for GeometryBackend {
    type Target = GeometrySnapshot;
    fn deref(&self) -> &Self::Target {
        &self.snapshot
    }
}

#[cfg(test)]
impl std::ops::DerefMut for GeometryBackend {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.snapshot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
enum GeometryScope {
    Layer,
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg(test)]
enum GeometryCanvasState {
    #[default]
    Fresh,
    Open,
    Closed,
}

#[cfg(test)]
impl GeometryBackend {
    fn with_environment(font_environment: PreparedFontEnvironment) -> Self {
        Self {
            snapshot: GeometrySnapshot {
                bounds: Vec::new(),
                text: Vec::new(),
            },
            font_environment,
            clips: Vec::new(),
            scopes: Vec::new(),
            state: GeometryCanvasState::Fresh,
        }
    }
}

impl GeometrySnapshot {
    pub(crate) fn new() -> Self {
        Self {
            bounds: Vec::new(),
            text: Vec::new(),
        }
    }

    pub(crate) fn record(
        &mut self,
        bounds: Option<GeometryBox>,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        if let Some(bounds) = bounds.and_then(|bounds| bounds.clipped(clip)) {
            backend::reserve_text_records(&mut self.bounds, 1)?;
            self.bounds.push(bounds);
        }
        Ok(())
    }

    pub(crate) fn scatter(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        clip: PixelRect,
    ) -> Result<(), Error> {
        self.scatter_with_clip(points, style, Some(clip))
    }

    pub(crate) fn scatter_with_clip(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        scatter_bounds(points, style, |bounds| self.record(bounds, clip))
    }

    pub(crate) fn rounded_rect(
        &mut self,
        [x, y, width, height, radius]: [f64; 5],
        style: &FillStyle,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        let rounded = backend::validate_rounded_rect(x, y, width, height, radius)?;
        backend::validate_fill_style(style)?;
        if rounded.rect.width.value() == 0.0
            || rounded.rect.height.value() == 0.0
            || (style.color.get_alpha() == 0.0
                && (style.stroke.get_alpha() == 0.0 || style.stroke_width == 0.0))
        {
            return Ok(());
        }
        let padding = super::coordinates::CanonicalCoordinate::nonnegative_length(
            f64::from(if style.stroke.get_alpha() == 0.0 {
                0.0
            } else {
                style.stroke_width
            }),
            "rectangle stroke width",
        )?
        .units();
        self.record(
            GeometryBox::from_canonical_points(
                &[
                    CanonicalPoint {
                        x: rounded.rect.left,
                        y: rounded.rect.bottom,
                    },
                    CanonicalPoint {
                        x: rounded.rect.right,
                        y: rounded.rect.top,
                    },
                ],
                i128::from(padding),
            )?,
            clip,
        )
    }

    pub(crate) fn line(
        &mut self,
        points: &[Point2D],
        style: &LineStyle,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        line_bounds(points, style, |bounds| self.record(bounds, clip))
    }

    pub(crate) fn text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        let canonical = backend::validate_planned_text(placement, plan)?;
        let placement = PlannedTextPlacement {
            position: canonical.position.value(),
            rotation: canonical.rotation.value(),
            ..placement
        };
        backend::reserve_text_records(&mut self.text, 1)?;
        let before = self.bounds.len();
        self.record(
            planned_text_ink_bounds(
                plan,
                placement.position,
                placement.anchor,
                placement.rotation,
                placement.origin,
                placement.reverse_lines,
            ),
            clip,
        )?;
        self.text.push(PositionedText {
            placement,
            plan: plan.clone(),
            clip,
            bounds_index: (before != self.bounds.len()).then_some(before),
        });
        Ok(())
    }

    pub(crate) fn polygon(
        &mut self,
        points: &[Point2D],
        style: &FillStyle,
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        if points.len() < 3 {
            return Ok(());
        }

        let points = backend::validate_polygon_points(points)?;
        let style = super::primitives::CanonicalFillStyle::new(style)?;
        let ring = polygon_ring(&points)?;
        let positive = polygon_has_positive_area(&ring)?;
        let fill = (style.fill_is_visible() && positive)
            .then(|| GeometryBox::from_canonical_points(&ring, 0))
            .transpose()?
            .flatten();
        let stroke = if style.stroke.get_alpha() > 0.0 && style.stroke_width.units() > 0 && positive
        {
            if style.stroke_inside {
                GeometryBox::from_canonical_points(&ring, 0)?
            } else {
                polygon_stroke_bounds(&ring, style.stroke_width.units())?
            }
        } else {
            None
        };
        self.record(
            match (fill, stroke) {
                (Some(fill), Some(stroke)) => Some(fill.union(stroke)),
                (fill, stroke) => fill.or(stroke),
            },
            clip,
        )
    }

    pub(crate) fn linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
        clip: Option<PixelRect>,
    ) -> Result<(), Error> {
        let gradient = backend::validate_linear_gradient(bounds, start, end, stops)?;
        if !gradient_has_ink(&gradient.stops) {
            return Ok(());
        }
        let bounds = gradient.bounds;
        self.record(
            Some(GeometryBox {
                left: bounds.left.value(),
                right: bounds.right.value(),
                bottom: bounds.bottom.value(),
                top: bounds.top.value(),
                weight: 1.0,
            }),
            clip,
        )
    }

    pub(crate) fn bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<(), Error> {
        let canonical = backend::validate_planned_bracket(call)?;
        let width = super::coordinates::CanonicalCoordinate::nonnegative_length(
            f64::from(call.style.width),
            "bracket stroke width",
        )?;
        let path = (width.units() > 0)
            .then(|| {
                GeometryBox::from_canonical_points(
                    &[
                        canonical.line_start,
                        canonical.line_end,
                        canonical.first_tick_end,
                        canonical.second_tick_end,
                    ],
                    i128::from(width.units()),
                )
            })
            .transpose()?
            .flatten()
            .map(|bounds| GeometryBox {
                weight: ANNOTATION_COLLISION_WEIGHT,
                ..bounds
            });
        let placement = backend::planned_bracket_placement(canonical, &call.label.plan)?;
        backend::reserve_text_records(&mut self.text, 1)?;
        self.text.push(PositionedText {
            placement,
            plan: call.label.plan.clone(),
            clip: None,
            bounds_index: None,
        });
        let label = planned_text_ink_bounds(
            &call.label.plan,
            placement.position,
            placement.anchor,
            placement.rotation,
            placement.origin,
            placement.reverse_lines,
        );
        self.record(
            match (path, label) {
                (Some(path), Some(label)) => Some(path.union(label)),
                (path, label) => path.or(label),
            },
            None,
        )
    }

    pub(crate) fn append(&mut self, other: &Self) -> Result<(), Error> {
        backend::reserve_text_records(&mut self.bounds, other.bounds.len())?;
        backend::reserve_text_records(&mut self.text, other.text.len())?;
        let offset = self.bounds.len();
        self.bounds.extend_from_slice(&other.bounds);
        self.text
            .extend(other.text.iter().map(|text| PositionedText {
                placement: text.placement,
                plan: text.plan.clone(),
                clip: text.clip,
                bounds_index: text.bounds_index.map(|index| offset + index),
            }));
        Ok(())
    }

    pub(crate) fn bounds(&self) -> &[GeometryBox] {
        &self.bounds
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        round.observe_geometry(self.bounds.iter().map(|bounds| {
            (
                PixelRect::new(bounds.left, bounds.right, bounds.bottom, bounds.top),
                bounds.weight,
            )
        }))?;
        round.observe_count(self.text.len())?;
        for text in &self.text {
            round.observe_placement(text.placement)?;
            round.observe_text(&text.plan)?;
            round.observe_count(usize::from(text.clip.is_some()))?;
            if let Some(clip) = text.clip {
                round.observe_box(clip)?;
            }
            round.observe_count(usize::from(text.bounds_index.is_some()))?;
            if let Some(index) = text.bounds_index {
                round.observe_count(index)?;
            }
        }
        Ok(())
    }

    pub(crate) fn overlap_after_assignment(
        &self,
        before: PixelRect,
        after: PixelRect,
        legend: GeometryBox,
        margin: f64,
        screen_text: impl Fn(&ResolvedTextPlan) -> Option<PlannedTextPlacement>,
    ) -> Result<f64, Error> {
        let mut text = self
            .text
            .iter()
            .filter(|text| text.bounds_index.is_some())
            .peekable();
        let mut overlap = 0.0;
        for (index, bounds) in self.bounds.iter().enumerate() {
            let placed = if text
                .peek()
                .is_some_and(|text| text.bounds_index == Some(index))
            {
                let text = text.next().expect("matched text bounds");
                screen_text(&text.plan).and_then(|placement| {
                    planned_text_ink_bounds(
                        &text.plan,
                        placement.position,
                        placement.anchor,
                        placement.rotation,
                        placement.origin,
                        placement.reverse_lines,
                    )
                })
            } else {
                None
            };
            let Some(bounds) = bounds.clipped(Some(before)) else {
                continue;
            };
            let predicted = if let Some(placed) = placed {
                placed
            } else {
                let x = |value| after.x0 + (value - before.x0) / before.width() * after.width();
                let y = |value| after.y0 + (value - before.y0) / before.height() * after.height();
                let left = x(bounds.left);
                let right = x(bounds.right);
                let bottom = y(bounds.bottom);
                let top = y(bounds.top);
                // Reserves do not shrink pixel-sized glyphs or stroke footprints.
                let extra_x = ((bounds.right - bounds.left) - (right - left)).max(0.0) / 2.0;
                let extra_y = ((bounds.top - bounds.bottom) - (top - bottom)).max(0.0) / 2.0;
                GeometryBox {
                    left: left - extra_x,
                    right: right + extra_x,
                    bottom: bottom - extra_y,
                    top: top + extra_y,
                    weight: bounds.weight,
                }
            };
            overlap += predicted.overlap_area(legend, margin);
        }
        if overlap.is_finite() {
            Ok(overlap)
        } else {
            Err(Error::Render(
                "assignment collision arithmetic overflowed".into(),
            ))
        }
    }

    /// Test only declared data-anchored annotation text against a pending
    /// projection. Unrelated painted overflow does not inherit its remedy.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the clonable iterator is an allocation-free view over declared annotation owners"
    )]
    pub(crate) fn text_overflow_resolved<'a>(
        &self,
        bounds: GeometryBox,
        root: PixelRect,
        current: &crate::layout::Projection,
        next: &crate::layout::Projection,
        declared: impl Iterator<Item = &'a ResolvedTextPlan> + Clone,
    ) -> Result<bool, Error> {
        for text in &self.text {
            let mut found = false;
            for plan in declared.clone() {
                if plan == &text.plan {
                    found = true;
                    break;
                }
            }
            if !found {
                continue;
            }
            let Some(ink) = planned_text_ink_bounds(
                &text.plan,
                text.placement.position,
                text.placement.anchor,
                text.placement.rotation,
                text.placement.origin,
                text.placement.reverse_lines,
            ) else {
                continue;
            };
            let same_overflow = (bounds.left >= root.x0
                || ink.left.to_bits() == bounds.left.to_bits())
                && (bounds.right <= root.x1 || ink.right.to_bits() == bounds.right.to_bits())
                && (bounds.bottom >= root.y0 || ink.bottom.to_bits() == bounds.bottom.to_bits())
                && (bounds.top <= root.y1 || ink.top.to_bits() == bounds.top.to_bits());
            if !same_overflow {
                continue;
            }
            let before = current.panel_box();
            let after = next.panel_box();
            let position = Point2D::new(
                feedback_coordinate(
                    text.placement.position.x,
                    (before.x0, before.x1),
                    (after.x0, after.x1),
                    current.x_range(),
                    next.x_range(),
                    current.x_reversed(),
                )?,
                feedback_coordinate(
                    text.placement.position.y,
                    (before.y0, before.y1),
                    (after.y0, after.y1),
                    current.y_range(),
                    next.y_range(),
                    current.y_reversed(),
                )?,
            );
            let placement = PlannedTextPlacement {
                // This predictor is limited to deferred data-anchored annotations.
                position: Point2D::new(position.x.round_ties_even(), position.y.round_ties_even()),
                ..text.placement
            };
            let canonical = backend::validate_planned_text(placement, &text.plan)?;
            if let Some(ink) = planned_text_ink_bounds(
                &text.plan,
                canonical.position.value(),
                placement.anchor,
                canonical.rotation.value(),
                placement.origin,
                placement.reverse_lines,
            ) {
                if ink.left >= root.x0
                    && ink.right <= root.x1
                    && ink.bottom >= root.y0
                    && ink.top <= root.y1
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// Exact painted extent of one origin-relative point. The same canonical
/// geometry path measures pre-selection point requirements and selected ink.
pub(crate) fn point_ink_dimensions(style: &PointStyle) -> Result<(f64, f64), Error> {
    Ok(point_ink_bounds(style)?.map_or((0.0, 0.0), |bounds| {
        (bounds.right - bounds.left, bounds.top - bounds.bottom)
    }))
}

pub(crate) fn point_ink_bounds(style: &PointStyle) -> Result<Option<GeometryBox>, Error> {
    let mut ink = GeometrySnapshot::new();
    ink.scatter_with_clip(&[Point2D::new(0.0, 0.0)], style, None)?;
    Ok(ink.bounds().first().copied())
}

/// Painted thickness of an origin-relative one-pixel path, independent of the
/// prepared scientific length and orientation.
pub(crate) fn line_ink_width(style: &LineStyle) -> Result<f64, Error> {
    Ok(line_ink_bounds(style)?.map_or(0.0, |bounds| bounds.top - bounds.bottom))
}

/// Relative painted extents of an axis-aligned path. The synthetic one-pixel
/// segment itself is removed from the right end; both caps stay in the ink.
pub(crate) fn line_ink_bounds(style: &LineStyle) -> Result<Option<GeometryBox>, Error> {
    let mut ink = GeometrySnapshot::new();
    ink.line(
        &[Point2D::new(0.0, 0.0), Point2D::new(1.0, 0.0)],
        style,
        None,
    )?;
    Ok(ink.bounds().first().copied().map(|mut bounds| {
        bounds.right -= 1.0;
        bounds
    }))
}

/// Outward painted size beyond a unit, axis-aligned bin body. This is the
/// histogram's actual rectangular polygon grammar, including mitered stroke.
pub(crate) fn rectangular_fill_ink_outset(style: &FillStyle) -> Result<(f64, f64), Error> {
    Ok(
        rectangular_fill_ink_bounds(style)?.map_or((0.0, 0.0), |bounds| {
            (
                (bounds.right - bounds.left).max(0.0),
                (bounds.top - bounds.bottom).max(0.0),
            )
        }),
    )
}

pub(crate) fn rectangular_fill_ink_bounds(style: &FillStyle) -> Result<Option<GeometryBox>, Error> {
    let mut ink = GeometrySnapshot::new();
    ink.polygon(
        &[
            Point2D::new(0.0, 0.0),
            Point2D::new(1.0, 0.0),
            Point2D::new(1.0, 1.0),
            Point2D::new(0.0, 1.0),
        ],
        style,
        None,
    )?;
    Ok(ink.bounds().first().copied().map(|mut bounds| {
        bounds.right -= 1.0;
        bounds.top -= 1.0;
        bounds
    }))
}

#[cfg(test)]
impl GeometryBackend {
    fn record_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        backend::reserve_text_records(&mut self.snapshot.text, 1)?;

        let clip = self.clips.iter().copied().reduce(|a, b| {
            let left = a.x0.max(b.x0);
            let bottom = a.y0.max(b.y0);
            PixelRect::new(
                left,
                a.x1.min(b.x1).max(left),
                bottom,
                a.y1.min(b.y1).max(bottom),
            )
        });
        self.text.push(PositionedText {
            placement,
            plan: plan.clone(),
            clip,
            bounds_index: None,
        });
        Ok(())
    }

    fn plan_raw_text(
        &self,
        text: &str,
        style: &TextStyle,
        alignment: PhysicalTextAlignment,
        owner: &str,
    ) -> Result<ResolvedTextPlan, Error> {
        self.font_environment
            .plan_text(TextPlanInput {
                frame: None,
                size_trace: None,
                direction: crate::text::TextDirection::Auto,
                source: text,
                stack: &style.font_family,
                weight: style.weight,
                font_size: style.font_size,
                line_height: TextLineHeight::Multiplier(1.2),
                maximum_width_quanta: i64::MAX,
                alignment,
                paint: style.color,
                provenance: TextPlanProvenance {
                    pair_ordinal: match style.weight {
                        crate::text::TextWeight::Normal => 0,
                        crate::text::TextWeight::Semibold => 1,
                        crate::text::TextWeight::Bold => 2,
                    },
                    owner: owner.to_owned(),
                },
                exact_override: false,
            })
            .map_err(|error| Error::from(error).with_prefix(&format!("{owner} text planning")))
    }

    fn ensure_open(&self, operation: &str) -> Result<(), Error> {
        if self.state == GeometryCanvasState::Open {
            Ok(())
        } else {
            Err(Error::Render(
                format!("geometry backend {operation} called outside begin/end").into(),
            ))
        }
    }

    fn record(&mut self, bounds: Option<GeometryBox>) {
        let bounds = self.clips.iter().fold(bounds, |bounds, clip| {
            bounds.and_then(|bounds| bounds.clipped(Some(*clip)))
        });
        if let Some(bounds) = bounds {
            self.bounds.push(bounds);
        }
    }

    fn record_planned_bracket(
        &mut self,
        canonical: CanonicalBracket,
        style: &BracketStyle,
        label: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        let width = super::coordinates::CanonicalCoordinate::nonnegative_length(
            f64::from(style.width),
            "bracket stroke width",
        )?;
        let path = (width.units() > 0)
            .then(|| {
                GeometryBox::from_canonical_points(
                    &[
                        canonical.line_start,
                        canonical.line_end,
                        canonical.first_tick_end,
                        canonical.second_tick_end,
                    ],
                    i128::from(width.units()),
                )
            })
            .transpose()?
            .flatten()
            .map(|bounds| GeometryBox {
                weight: ANNOTATION_COLLISION_WEIGHT,
                ..bounds
            });
        let placement = backend::planned_bracket_placement(canonical, label)?;
        self.record_text(placement, label)?;
        let label = planned_text_ink_bounds(
            label,
            placement.position,
            placement.anchor,
            placement.rotation,
            placement.origin,
            placement.reverse_lines,
        );
        self.record(match (path, label) {
            (Some(path), Some(label)) => Some(path.union(label)),
            (path, label) => path.or(label),
        });
        Ok(())
    }
}

fn feedback_coordinate(
    value: f64,
    before: (f64, f64),
    after: (f64, f64),
    domain: (f64, f64),
    next: (f64, f64),
    reversed: bool,
) -> Result<f64, Error> {
    // Pixel fractions increase in physical order; domain feedback is always
    // expressed in ascending data order, even when the low end is on the right.
    let physical = |(lo, hi)| if reversed { (hi, lo) } else { (lo, hi) };
    let domain = physical(domain);
    let next = physical(next);
    let fraction = (value - before.0) / (before.1 - before.0);
    let next_fraction = if domain == next {
        fraction
    } else {
        let scale = domain
            .0
            .abs()
            .max(domain.1.abs())
            .max(next.0.abs())
            .max(next.1.abs())
            .max(f64::MIN_POSITIVE);
        let data = domain.0 / scale + fraction * (domain.1 / scale - domain.0 / scale);
        (data - next.0 / scale) / (next.1 / scale - next.0 / scale)
    };
    let result = after.0 + next_fraction * (after.1 - after.0);
    if result.is_finite() {
        Ok(result)
    } else {
        Err(Error::Render(
            "annotation feedback projection arithmetic overflowed".into(),
        ))
    }
}

#[cfg(test)]
fn physical_alignment(anchor: TextAnchor) -> PhysicalTextAlignment {
    match anchor {
        TextAnchor::Start => PhysicalTextAlignment::Start,
        TextAnchor::Middle => PhysicalTextAlignment::Center,
        TextAnchor::End => PhysicalTextAlignment::End,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "computes exact batch bounds across all built-in filled, hollow and open marker families"
)]
pub(crate) fn scatter_bounds(
    points: &[Point2D],
    style: &PointStyle,
    mut record: impl FnMut(Option<GeometryBox>) -> Result<(), Error>,
) -> Result<(), Error> {
    if let Err(style_err) = backend::validate_point_style(style) {
        for point in super::coordinates::canonical_points_iter(points, "scatter") {
            point?;
        }
        return Err(style_err);
    }
    let outline_width = if style.shape.is_stroke_only() {
        0
    } else {
        style
            .outline
            .as_ref()
            .filter(|outline| outline.color.get_alpha() > 0.0)
            .map(|outline| {
                outline
                    .width_for_radius(style.radius)
                    .map(super::coordinates::CanonicalCoordinate::units)
            })
            .transpose()?
            .unwrap_or(0)
    };
    let builtin_stroke_quanta = || -> Result<i64, Error> {
        Ok(super::coordinates::CanonicalCoordinate::nonnegative_length(
            crate::style::PointShape::builtin_stroke_width(f64::from(style.radius)),
            "scatter stroke width",
        )?
        .units())
    };
    if let Some(shape) = style.shape.builtin_polygon_shape() {
        let offsets = super::coordinates::BuiltinPolygonOffsets::bottom_up(shape, style.radius);
        let batch_half_extents = if shape.is_hollow() {
            let sw = if style.color.get_alpha() > 0.0 {
                builtin_stroke_quanta()?
            } else {
                0
            };
            builtin_polygon_batch_half_extents(offsets, false, sw)?
        } else {
            builtin_polygon_batch_half_extents(
                offsets,
                style.color.get_alpha() > 0.0,
                outline_width,
            )?
        };
        let name = shape.name();
        for (index, point) in
            super::coordinates::canonical_points_iter(points, "scatter").enumerate()
        {
            let point = point?;
            let (cx, cy) = (point.x.units(), point.y.units());
            offsets.check_center(cx, cy, name, index)?;
            if let Some([min_dx, max_dx, min_dy, max_dy]) = batch_half_extents {
                let cx2 = 2 * i128::from(cx);
                let cy2 = 2 * i128::from(cy);
                record(Some(GeometryBox::from_half_quanta([
                    cx2 + min_dx,
                    cx2 + max_dx,
                    cy2 + min_dy,
                    cy2 + max_dy,
                ])?))?;
            }
        }
    } else if let Some(shape) = style.shape.builtin_open_stroke_shape() {
        let offsets = super::coordinates::BuiltinOpenStrokeOffsets::bottom_up(shape, style.radius);
        let sw = if style.color.get_alpha() > 0.0 {
            builtin_stroke_quanta()?
        } else {
            0
        };
        let batch_half_extents = (sw > 0).then_some([
            2 * i128::from(offsets.min_x()) - i128::from(sw),
            2 * i128::from(offsets.max_x()) + i128::from(sw),
            2 * i128::from(offsets.min_y()) - i128::from(sw),
            2 * i128::from(offsets.max_y()) + i128::from(sw),
        ]);
        let name = shape.name();
        for (index, point) in
            super::coordinates::canonical_points_iter(points, "scatter").enumerate()
        {
            let point = point?;
            let (cx, cy) = (point.x.units(), point.y.units());
            offsets.check_center(cx, cy, name, index)?;
            if let Some([min_dx, max_dx, min_dy, max_dy]) = batch_half_extents {
                let cx2 = 2 * i128::from(cx);
                let cy2 = 2 * i128::from(cy);
                record(Some(GeometryBox::from_half_quanta([
                    cx2 + min_dx,
                    cx2 + max_dx,
                    cy2 + min_dy,
                    cy2 + max_dy,
                ])?))?;
            }
        }
    } else if matches!(style.shape, crate::style::PointShape::HollowCircle) {
        let rc = super::coordinates::CanonicalCoordinate::nonnegative_length(
            crate::style::PointShape::hollow_circle_centerline_radius(f64::from(style.radius)),
            "scatter hollow circle radius",
        )?
        .units();
        let sw = builtin_stroke_quanta()?;
        let has_ink = style.color.get_alpha() > 0.0 && sw > 0;
        let padding = 2 * i128::from(rc) + i128::from(sw);
        for point in super::coordinates::canonical_points_iter(points, "scatter") {
            let point = point?;
            if !has_ink {
                continue;
            }
            let cx2 = 2 * i128::from(point.x.units());
            let cy2 = 2 * i128::from(point.y.units());
            record(Some(GeometryBox::from_half_quanta([
                cx2 - padding,
                cx2 + padding,
                cy2 - padding,
                cy2 + padding,
            ])?))?;
        }
    } else {
        let radius = super::coordinates::CanonicalCoordinate::nonnegative_length(
            f64::from(style.radius),
            "scatter radius",
        )?
        .units();
        let has_ink = style.color.get_alpha() > 0.0 || outline_width > 0;
        let padding = 2 * i128::from(radius) + i128::from(outline_width);
        for point in super::coordinates::canonical_points_iter(points, "scatter") {
            let point = point?;
            if !has_ink {
                continue;
            }
            let cx2 = 2 * i128::from(point.x.units());
            let cy2 = 2 * i128::from(point.y.units());
            record(Some(GeometryBox::from_half_quanta([
                cx2 - padding,
                cx2 + padding,
                cy2 - padding,
                cy2 + padding,
            ])?))?;
        }
    }
    Ok(())
}

/// Exact origin-relative half-quanta bounds `[min_dx, max_dx, min_dy, max_dy]`
/// for one built-in polygonal marker shape at fixed `(radius, outline_width)`.
pub(crate) fn builtin_polygon_batch_half_extents(
    offsets: super::coordinates::BuiltinPolygonOffsets,
    has_fill: bool,
    outline_width: i64,
) -> Result<Option<[i128; 4]>, Error> {
    let fill = has_fill.then_some([
        2 * i128::from(offsets.min_x()),
        2 * i128::from(offsets.max_x()),
        2 * i128::from(offsets.min_y()),
        2 * i128::from(offsets.max_y()),
    ]);
    let stroke = if outline_width > 0 {
        let (origin, len) = offsets.origin_points();
        let mut directions = [None; 4];
        polygon_stroke_half_quanta_edges(&origin[..len], outline_width, &mut directions[..len])?
    } else {
        None
    };
    Ok(match (fill, stroke) {
        (Some(f), Some(s)) => Some([
            f[0].min(s[0]),
            f[1].max(s[1]),
            f[2].min(s[2]),
            f[3].max(s[3]),
        ]),
        (fill, stroke) => fill.or(stroke),
    })
}

fn line_bounds(
    points: &[Point2D],
    style: &LineStyle,
    mut record: impl FnMut(Option<GeometryBox>) -> Result<(), Error>,
) -> Result<(), Error> {
    if points.len() < 2 {
        return Ok(());
    }
    let points = backend::validate_line_points(points)?;
    let style = super::primitives::CanonicalLineStyle::new(style)?;
    if style.color.get_alpha() == 0.0 || style.width.units() == 0 {
        return Ok(());
    }
    for segment in points.windows(2) {
        record(GeometryBox::from_canonical_points(
            segment,
            i128::from(style.width.units()),
        )?)?;
    }
    Ok(())
}

pub(crate) fn planned_text_ink_bounds(
    plan: &ResolvedTextPlan,
    position: Point2D,
    anchor: TextAnchor,
    rotation: f64,
    vertical_origin: PlannedTextOrigin,
    reverse_lines: bool,
) -> Option<GeometryBox> {
    let placement = PlannedTextPlacement {
        position,
        anchor,
        rotation,
        origin: vertical_origin,
        reverse_lines,
    };
    let mut bounds: Option<GeometryBox> = None;
    visit_ink(plan, placement, InkParts::Envelope, None, |ink| {
        bounds = Some(bounds.map_or(ink, |prior| prior.union(ink)));
    })?;
    bounds?.clipped(crate::layout::text::placement::paint_clip(placement, plan).ok()?)
}

/// Extract painted fragments individually: a clip can lie entirely between
/// two glyphs or admit just a rule, and a child can override transparent ink.
pub(crate) fn visit_text_ink(
    placed: &backend::PlacedText,
    clip: Option<PixelRect>,
    visit: impl FnMut(GeometryBox),
) {
    let _ = visit_ink(
        &placed.plan,
        placed.placement,
        InkParts::Fragments,
        clip,
        visit,
    );
}

// A frame reserves the whole logical block for collision, but its actual
// painted path is measured separately for a decoration report.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InkParts {
    Envelope,
    Fragments,
    Body,
}

pub(crate) fn text_body_ink(
    plan: &ResolvedTextPlan,
    placement: PlannedTextPlacement,
) -> Option<GeometryBox> {
    let mut bounds: Option<GeometryBox> = None;
    visit_ink(plan, placement, InkParts::Body, None, |ink| {
        bounds = Some(bounds.map_or(ink, |prior| prior.union(ink)));
    })?;
    bounds
}

#[expect(
    clippy::cast_precision_loss,
    reason = "planned text retains exact integer quanta until collision conversion"
)]
fn visit_ink(
    plan: &ResolvedTextPlan,
    placement: PlannedTextPlacement,
    parts: InkParts,
    enclosing: Option<PixelRect>,
    mut visit: impl FnMut(GeometryBox),
) -> Option<()> {
    let position = placement.position;
    let rotation = placement.rotation;
    let individual = parts != InkParts::Envelope;
    let clip = if individual {
        crate::layout::text::placement::paint_clip(placement, plan).ok()?
    } else {
        None
    };
    let weight = if plan.request.as_ref().is_some_and(|request| {
        request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
    }) {
        0.
    } else {
        ANNOTATION_COLLISION_WEIGHT
    };
    if crate::layout::text::path::needs_path_ink(&plan.paths) {
        let clip = match (clip, enclosing) {
            (Some(a), Some(b)) => Some(PixelRect::new(
                a.x0.max(b.x0),
                a.x1.min(b.x1),
                a.y0.max(b.y0),
                a.y1.min(b.y1),
            )),
            (a, b) => a.or(b),
        };
        return visit_path_ink(plan, placement, clip, weight, &mut visit);
    }
    let quanta = CSS_PIXEL_QUANTA as f64;
    let anchor_offset = -(placement.reference_x(plan).ok()? as f64) / quanta;
    let vertical_reference = placement.reference_y(plan).ok()? as f64 / quanta;
    let (sine, cosine) = match rotation {
        0.0 => (0.0, 1.0),
        -90.0 => (-1.0, 0.0),
        90.0 => (1.0, 0.0),
        _ => rotation.to_radians().sin_cos(),
    };
    if parts != InkParts::Body
        && plan
            .frame
            .as_ref()
            .is_some_and(|frame| frame.fill.is_some() || frame.stroke.is_some())
    {
        let b = crate::layout::text::placement::logical_bounds(placement, plan).ok()?;
        let painted = GeometryBox {
            left: b.x0,
            right: b.x1,
            bottom: b.y0,
            top: b.y1,
            weight,
        };
        if let Some(bounds) = painted.outward().clipped(clip) {
            visit(bounds);
        }
    }
    for line in &plan.lines {
        let Some(ink) = line.ink_quanta else { continue };
        let line_x = line.translation_x_quanta as f64 / quanta;
        let baseline = vertical_reference
            - placement.line_y(plan, line.translation_y_quanta).ok()? as f64 / quanta;
        let mut project = |ink: crate::layout::text::TextInkBounds| {
            let left = anchor_offset + line_x + ink.left as f64 / quanta;
            let right = anchor_offset + line_x + ink.right as f64 / quanta;
            let bottom = baseline + ink.bottom as f64 / quanta;
            let top = baseline + ink.top as f64 / quanta;
            let corners =
                [(left, bottom), (left, top), (right, bottom), (right, top)].map(|(x, y)| {
                    Point2D::new(
                        position.x + x * cosine + y * sine,
                        position.y - x * sine + y * cosine,
                    )
                });
            let bounds = GeometryBox::from_points(&corners, 0.0).expect("four corners");
            if let Some(bounds) = bounds.outward().clipped(clip) {
                visit(GeometryBox { weight, ..bounds });
            }
        };
        if !individual {
            project(ink);
            continue;
        }
        line.visit_ink(plan.style.paint, None, |_, bounds| {
            project(bounds);
            Ok(())
        })
        .ok()?;
    }
    Some(())
}

fn visit_path_ink(
    plan: &ResolvedTextPlan,
    placement: PlannedTextPlacement,
    enclosing: Option<PixelRect>,
    weight: f64,
    visit: &mut impl FnMut(GeometryBox),
) -> Option<()> {
    let pivot = super::coordinates::canonical_text(
        placement.position,
        placement.rotation,
        super::coordinates::CoordinatePrecision::CssQuantum,
    )
    .ok()?
    .position
    .value();
    let local = enclosing
        .map(|r| crate::layout::Rect::new(r.x0 - pivot.x, pivot.y - r.y1, r.width(), r.height()))
        .transpose()
        .ok()?;
    crate::layout::text::path::visit_ink(&plan.paths, plan, local, |rect| {
        let bounds = GeometryBox {
            left: pivot.x + rect.x0,
            right: pivot.x + rect.x1,
            bottom: pivot.y - rect.y1,
            top: pivot.y - rect.y0,
            weight,
        };
        if let Some(bounds) = bounds.outward().clipped(enclosing) {
            visit(bounds);
        }
        Ok(())
    })
    .ok()?;
    Some(())
}

fn polygon_ring(points: &[CanonicalPoint]) -> Result<Vec<CanonicalPoint>, Error> {
    let mut ring = Vec::new();
    crate::data::source::reserve_source(&mut ring, points.len())?;
    for point in points {
        if ring.last() != Some(point) {
            ring.push(*point);
        }
    }
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    Ok(ring)
}

pub(crate) fn polygon_has_positive_area(points: &[CanonicalPoint]) -> Result<bool, Error> {
    if points.len() < 3 {
        return Ok(false);
    }
    // A nonzero-fill path is empty only when its directed edges cancel exactly.
    // Canonical integer line intervals avoid floating cancellation at retraced bands.
    let mut line_events = HashMap::<(i128, i128, i128), Vec<(i128, i32)>>::new();
    for (start, end) in points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .take(points.len())
    {
        let dx = i128::from(end.x.units()) - i128::from(start.x.units());
        let dy = i128::from(end.y.units()) - i128::from(start.y.units());
        if dx == 0 && dy == 0 {
            continue;
        }
        let divisor = i128::from(greatest_common_divisor(
            u64::try_from(dx.unsigned_abs()).expect("i64 endpoint difference fits u64"),
            u64::try_from(dy.unsigned_abs()).expect("i64 endpoint difference fits u64"),
        ));
        let raw_x = dx / divisor;
        let raw_y = dy / divisor;
        let forward = raw_x > 0 || (raw_x == 0 && raw_y > 0);
        let (direction_x, direction_y, direction) = if forward {
            (raw_x, raw_y, 1_i32)
        } else {
            (-raw_x, -raw_y, -1_i32)
        };
        let overflow = || Error::Render("polygon canonical area arithmetic overflowed".into());
        let checked_product = |direction: i128, coordinate: i64| {
            direction
                .checked_mul(i128::from(coordinate))
                .ok_or_else(overflow)
        };
        let line = checked_product(direction_y, start.x.units())?
            .checked_sub(checked_product(direction_x, start.y.units())?)
            .ok_or_else(overflow)?;
        let start_projection = checked_product(direction_x, start.x.units())?
            .checked_add(checked_product(direction_y, start.y.units())?)
            .ok_or_else(overflow)?;
        let end_projection = checked_product(direction_x, end.x.units())?
            .checked_add(checked_product(direction_y, end.y.units())?)
            .ok_or_else(overflow)?;
        let (low, high) = if start_projection < end_projection {
            (start_projection, end_projection)
        } else {
            (end_projection, start_projection)
        };
        let events = line_events
            .entry((direction_x, direction_y, line))
            .or_default();
        crate::data::source::reserve_source(events, 2)?;
        events.push((low, direction));
        events.push((high, -direction));
    }

    Ok(line_events.into_values().any(|mut events| {
        events.sort_unstable_by_key(|event| event.0);
        let mut coverage = 0_i32;
        let mut index = 0;
        while index < events.len() {
            let projection = events[index].0;
            while index < events.len() && events[index].0 == projection {
                coverage += events[index].1;
                index += 1;
            }
            if coverage != 0 && index < events.len() && projection < events[index].0 {
                return true;
            }
        }
        false
    }))
}

fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

// Polygon offsets are evaluated locally with directed interval arithmetic. Never
// add a floating normal or miter to an absolute (possibly >2^53-quanta) vertex.
impl StrokeInterval {
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "directed enclosure of bounded canonical integer differences and widths"
    )]
    fn integer(value: i128) -> Self {
        let rounded = value as f64;
        Self {
            low: if rounded as i128 > value {
                rounded.next_down()
            } else {
                rounded
            },
            high: if (rounded as i128) < value {
                rounded.next_up()
            } else {
                rounded
            },
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::float_cmp,
        reason = "finite local offsets are range checked before wide-integer conversion"
    )]
    fn translated(self, anchor: i64, width: i64) -> Result<[i128; 2], Error> {
        // Axis normals and right-angle miters use exact integer half-quanta,
        // including odd widths. No floating width or absolute vertex is needed.
        if self.low == self.high && [0.0, 1.0, -1.0].contains(&self.low) {
            let edge = 2 * i128::from(anchor) + self.low as i128 * i128::from(width);
            return Ok([edge; 2]);
        }
        let offset = self.mul(Self::integer(i128::from(width)));
        // Other offsets are half-quanta; round locally, then add the exact vertex.
        let low = (offset.low / 2.0).floor();
        let high = (offset.high / 2.0).ceil();
        let limit = 2.0_f64.powi(126);
        if !low.is_finite() || !high.is_finite() || low <= -limit || high >= limit {
            return Err(Error::Render("painted polygon offset overflowed".into()));
        }
        Ok([
            2 * (i128::from(anchor) + low as i128),
            2 * (i128::from(anchor) + high as i128),
        ])
    }
}

fn polygon_stroke_bounds(
    points: &[CanonicalPoint],
    stroke_width: i64,
) -> Result<Option<GeometryBox>, Error> {
    if stroke_width == 0 || points.len() < 2 {
        return Ok(None);
    }
    let edges = if points.len() <= 4 {
        let mut stack = [None; 4];
        polygon_stroke_half_quanta_edges(points, stroke_width, &mut stack[..points.len()])?
    } else {
        let mut directions = Vec::new();
        crate::data::source::reserve_source(&mut directions, points.len())?;
        directions.resize(points.len(), None);
        polygon_stroke_half_quanta_edges(points, stroke_width, &mut directions)?
    };
    edges.map(GeometryBox::from_half_quanta).transpose()
}

fn polygon_stroke_half_quanta_edges(
    points: &[CanonicalPoint],
    stroke_width: i64,
    directions: &mut [Option<[StrokeInterval; 2]>],
) -> Result<Option<[i128; 4]>, Error> {
    if stroke_width == 0 || points.len() < 2 {
        return Ok(None);
    }
    let mut edges: Option<[i128; 4]> = None;
    let mut include = |point: CanonicalPoint, offset: [StrokeInterval; 2]| -> Result<(), Error> {
        let [left, right] = offset[0].translated(point.x.units(), stroke_width)?;
        let [bottom, top] = offset[1].translated(point.y.units(), stroke_width)?;
        edges = Some(match edges {
            Some([l, r, b, t]) => [l.min(left), r.max(right), b.min(bottom), t.max(top)],
            None => [left, right, bottom, top],
        });
        Ok(())
    };
    for (edge_index, (start, end)) in points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .take(points.len())
        .enumerate()
    {
        let dx = i128::from(end.x.units()) - i128::from(start.x.units());
        let dy = i128::from(end.y.units()) - i128::from(start.y.units());
        if dx == 0 && dy == 0 {
            directions[edge_index] = None;
            continue;
        }
        let direction = if dx == 0 || dy == 0 {
            [
                StrokeInterval::integer(dx.signum()),
                StrokeInterval::integer(dy.signum()),
            ]
        } else {
            let x = StrokeInterval::integer(dx);
            let y = StrokeInterval::integer(dy);
            let length = x.mul(x).add(y.mul(y)).sqrt();
            [x.div_positive(length), y.div_positive(length)]
        };
        let normal = [direction[1].neg(), direction[0]];
        for point in [start, end] {
            include(point, normal)?;
            include(point, normal.map(StrokeInterval::neg))?;
        }
        directions[edge_index] = Some(direction);
    }

    for index in 0..points.len() {
        let Some(incoming) = directions[(index + points.len() - 1) % points.len()] else {
            continue;
        };
        let Some(outgoing) = directions[index] else {
            continue;
        };
        let turn = incoming[0]
            .mul(outgoing[1])
            .add(incoming[1].mul(outgoing[0]).neg());
        let denominator = StrokeInterval::ONE.add(
            incoming[0]
                .mul(outgoing[0])
                .add(incoming[1].mul(outgoing[1])),
        );
        // miter_ratio^2 = 2 / (1 + dot). An ambiguous limit comparison
        // includes the miter; it must never discard potentially painted ink.
        let minimum_denominator = 2.0 / (POLYGON_MITER_LIMIT * POLYGON_MITER_LIMIT);
        if (turn.low == 0.0 && turn.high == 0.0) || denominator.high < minimum_denominator {
            continue;
        }
        if denominator.low <= 0.0 {
            return Err(Error::Render(
                "painted polygon miter denominator is not positive".into(),
            ));
        }
        let offset = [
            incoming[1].add(outgoing[1]).neg(),
            incoming[0].add(outgoing[0]),
        ]
        .map(|value| value.div_positive(denominator));
        if turn.low <= 0.0 {
            include(points[index], offset)?;
        }
        if turn.high >= 0.0 {
            include(points[index], offset.map(StrokeInterval::neg))?;
        }
    }

    Ok(edges)
}

#[cfg(test)]
impl Backend for GeometryBackend {
    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
        #[cfg(test)]
        GEOMETRY_BACKEND_BEGINS.with(|calls| calls.set(calls.get() + 1));
        if self.state == GeometryCanvasState::Open {
            return Err(Error::Render(
                "geometry backend begin called while a canvas is already open".into(),
            ));
        }
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(Error::Render(
                "geometry backend canvas dimensions must be positive".into(),
            ));
        }
        self.bounds.clear();
        self.text.clear();
        self.clips.clear();
        self.scopes.clear();
        self.state = GeometryCanvasState::Open;
        Ok(())
    }

    fn begin_layer(&mut self, _name: &str) -> Result<(), Error> {
        self.ensure_open("begin_layer")?;
        self.scopes.push(GeometryScope::Layer);
        Ok(())
    }

    fn end_layer(&mut self) -> Result<(), Error> {
        self.ensure_open("end_layer")?;
        match self.scopes.last() {
            Some(GeometryScope::Layer) => {
                self.scopes.pop();
                Ok(())
            }
            Some(GeometryScope::Clip) => Err(Error::Render(
                "geometry backend end_layer called while a clip scope is active".into(),
            )),
            None => Err(Error::Render(
                "geometry backend end_layer called without a matching begin_layer".into(),
            )),
        }
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error> {
        self.ensure_open("begin_clip")?;
        let region = backend::validate_clip_region(region)?;
        self.clips.push(region.panel());
        self.scopes.push(GeometryScope::Clip);
        Ok(())
    }

    fn end_clip(&mut self) -> Result<(), Error> {
        self.ensure_open("end_clip")?;
        match self.scopes.last() {
            Some(GeometryScope::Clip) => {
                self.scopes.pop();
                self.clips.pop();
                Ok(())
            }
            Some(GeometryScope::Layer) => Err(Error::Render(
                "geometry backend end_clip called while a layer scope is active".into(),
            )),
            None => Err(Error::Render(
                "geometry backend end_clip called without a matching begin_clip".into(),
            )),
        }
    }

    fn draw_surface(
        &mut self,
        bounds: PixelRect,
        _paint: Color,
        _role: SurfaceRole,
    ) -> Result<(), Error> {
        self.ensure_open("draw_surface")?;
        backend::validate_surface_bounds(bounds)?;
        Ok(())
    }

    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<(), Error> {
        self.ensure_open("draw_scatter")?;
        scatter_bounds(points, style, |bounds| {
            self.record(bounds);
            Ok(())
        })
    }

    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error> {
        self.ensure_open("draw_line")?;
        line_bounds(points, style, |bounds| {
            self.record(bounds);
            Ok(())
        })
    }

    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<(), Error> {
        self.ensure_open("draw_polygon")?;
        if points.len() < 3 {
            return Ok(());
        }
        let points = backend::validate_polygon_points(points)?;
        let style = super::primitives::CanonicalFillStyle::new(style)?;
        let ring = polygon_ring(&points)?;
        let positive = polygon_has_positive_area(&ring)?;
        let fill_bounds = (style.fill_is_visible() && positive)
            .then(|| GeometryBox::from_canonical_points(&ring, 0))
            .transpose()?
            .flatten();
        let stroke_bounds =
            if style.stroke.get_alpha() > 0.0 && style.stroke_width.units() > 0 && positive {
                if style.stroke_inside {
                    GeometryBox::from_canonical_points(&ring, 0)?
                } else {
                    polygon_stroke_bounds(&ring, style.stroke_width.units())?
                }
            } else {
                None
            };
        self.record(match (fill_bounds, stroke_bounds) {
            (Some(fill), Some(stroke)) => Some(fill.union(stroke)),
            (fill, stroke) => fill.or(stroke),
        });
        Ok(())
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<(), Error> {
        self.ensure_open("draw_linear_gradient")?;
        let gradient = backend::validate_linear_gradient(bounds, start, end, stops)?;
        if !gradient_has_ink(&gradient.stops) {
            return Ok(());
        }
        let bounds = gradient.bounds;
        self.record(Some(GeometryBox {
            left: bounds.left.value(),
            right: bounds.right.value(),
            bottom: bounds.bottom.value(),
            top: bounds.top.value(),
            weight: 1.0,
        }));
        Ok(())
    }

    fn draw_text(&mut self, position: Point2D, text: &str, style: &TextStyle) -> Result<(), Error> {
        self.ensure_open("draw_text")?;
        let canonical = backend::validate_text(position, style)?;
        let plan = self.plan_raw_text(
            text,
            style,
            physical_alignment(style.anchor),
            "geometry raw text",
        )?;
        self.record_text(
            PlannedTextPlacement::middle(
                canonical.position.value(),
                style.anchor,
                canonical.rotation.value(),
            ),
            &plan,
        )?;
        let index = self.bounds.len();
        self.record(planned_text_ink_bounds(
            &plan,
            canonical.position.value(),
            style.anchor,
            canonical.rotation.value(),
            PlannedTextOrigin::Middle,
            false,
        ));
        if self.bounds.len() > index {
            self.text.last_mut().expect("recorded text").bounds_index = Some(index);
        }
        Ok(())
    }

    fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.ensure_open("draw_planned_text")?;
        let canonical = backend::validate_planned_text(placement, plan)?;
        self.record_text(
            PlannedTextPlacement {
                position: canonical.position.value(),
                rotation: canonical.rotation.value(),
                ..placement
            },
            plan,
        )?;
        let index = self.bounds.len();
        self.record(planned_text_ink_bounds(
            plan,
            canonical.position.value(),
            placement.anchor,
            canonical.rotation.value(),
            placement.origin,
            placement.reverse_lines,
        ));
        if self.bounds.len() > index {
            self.text.last_mut().expect("recorded text").bounds_index = Some(index);
        }
        Ok(())
    }

    fn draw_rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
        style: &FillStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_rounded_rect")?;
        let rounded = backend::validate_rounded_rect(x, y, width, height, radius)?;
        backend::validate_fill_style(style)?;
        if rounded.rect.width.value() == 0.0
            || rounded.rect.height.value() == 0.0
            || (style.color.get_alpha() == 0.0
                && (style.stroke.get_alpha() == 0.0 || style.stroke_width == 0.0))
        {
            return Ok(());
        }
        let padding = super::coordinates::CanonicalCoordinate::nonnegative_length(
            f64::from(if style.stroke.get_alpha() == 0.0 {
                0.0
            } else {
                style.stroke_width
            }),
            "rectangle stroke width",
        )?
        .units();
        self.record(GeometryBox::from_canonical_points(
            &[
                CanonicalPoint {
                    x: rounded.rect.left,
                    y: rounded.rect.bottom,
                },
                CanonicalPoint {
                    x: rounded.rect.right,
                    y: rounded.rect.top,
                },
            ],
            i128::from(padding),
        )?);
        Ok(())
    }

    fn draw_bracket(
        &mut self,
        bracket: &SignificanceBracket,
        style: &BracketStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_bracket")?;
        let canonical = backend::validate_bracket(bracket, style)?;
        let (anchor, alignment) = match canonical.orientation {
            BracketOrientation::Vertical => (TextAnchor::Middle, PhysicalTextAlignment::Center),
            BracketOrientation::Horizontal => (TextAnchor::Start, PhysicalTextAlignment::Start),
        };
        let text_style = TextStyle {
            color: style.label_color,
            font_family: style.font_family.clone(),
            font_size: style.font_size,
            weight: style.weight,
            anchor,
            rotation: 0.0,
        };
        let label = self.plan_raw_text(
            &bracket.label,
            &text_style,
            alignment,
            "geometry significance bracket label",
        )?;
        self.record_planned_bracket(canonical, style, &label)?;
        Ok(())
    }

    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<(), Error> {
        self.ensure_open("draw_planned_bracket")?;
        let canonical = backend::validate_planned_bracket(call)?;
        self.record_planned_bracket(canonical, call.style, &call.label.plan)?;
        Ok(())
    }

    fn end(&mut self) -> Result<(), Error> {
        self.ensure_open("end")?;
        if !self.scopes.is_empty() {
            return Err(Error::Render(
                format!(
                    "geometry backend ended with {} unclosed layer/clip scopes",
                    self.scopes.len()
                )
                .into(),
            ));
        }
        self.state = GeometryCanvasState::Closed;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_quantum_stroke(
        geometry: &mut GeometryBackend,
        kind: &str,
        x: f64,
    ) -> Result<(), Error> {
        let width = 1.0 / 1024.0;
        match kind {
            "line" => geometry.draw_line(
                &[Point2D::new(x, 10.0), Point2D::new(x, 20.0)],
                &LineStyle::solid(Color::rgb(0, 0, 0), width),
            ),
            "circle" => {
                let mut style = PointStyle::new((0, 0, 0), 1);
                style.color = style.color.with_alpha(0.0);
                style.outline = Some(backend::PointOutline {
                    color: Color::rgb(0, 0, 0),
                    width_ratio: crate::theme::RelativeSpacing::new(f64::from(width)).unwrap(),
                });
                geometry.draw_scatter(&[Point2D::new(x, 15.0)], &style)
            }
            "bracket" => geometry.draw_bracket(
                &SignificanceBracket {
                    x_left: x,
                    x_right: x + 2.0,
                    y: 20.0,
                    label: String::new(),
                    orientation: BracketOrientation::Vertical,
                },
                &BracketStyle {
                    color: Color::rgb(0, 0, 0),
                    width,
                    label_color: Color::rgb(0, 0, 0),
                    font_family: crate::font::canonical::named_stack(&["Test Sans"]),
                    font_size: 12.0,
                    line_height: 14.4,
                    weight: crate::text::TextWeight::Normal,
                    label_gap: 4.0,
                    tick_height: 7.0,
                    reversed: false,
                },
            ),
            "polygon" => geometry.draw_polygon(
                &[
                    Point2D::new(x, 10.0),
                    Point2D::new(x + 2.0, 10.0),
                    Point2D::new(x + 2.0, 20.0),
                    Point2D::new(x, 20.0),
                ],
                &test_fill_style(0.0, width),
            ),
            "rectangle" => {
                geometry.draw_rounded_rect(x, 10.0, 2.0, 10.0, 0.0, &test_fill_style(0.0, width))
            }
            _ => unreachable!("test primitive"),
        }
    }

    #[test]
    fn large_one_quantum_strokes_keep_exact_outward_envelopes_and_clipped_ink() {
        for x in [2.0_f64.powi(43), -2.0_f64.powi(43)] {
            for kind in ["line", "circle", "bracket", "polygon", "rectangle"] {
                let (left, right) = match kind {
                    "line" => (x, x),
                    "circle" => (x - 1.0, x + 1.0),
                    _ => (x, x + 2.0),
                };
                let mut geometry = begun_backend();
                draw_quantum_stroke(&mut geometry, kind, x).unwrap();
                assert_eq!(
                    geometry.bounds()[0].left.to_bits(),
                    left.next_down().to_bits(),
                    "{kind}"
                );
                assert_eq!(
                    geometry.bounds()[0].right.to_bits(),
                    right.next_up().to_bits(),
                    "{kind}"
                );
                geometry
                    .begin_clip(PixelRect::new(right, right + 1.0, 9.0, 21.0))
                    .unwrap();
                draw_quantum_stroke(&mut geometry, kind, x).unwrap();
                assert_eq!(
                    geometry.bounds().len(),
                    2,
                    "clipped {kind} stroke must survive"
                );
                assert_eq!(geometry.bounds()[1].left.to_bits(), right.to_bits());
                assert_eq!(
                    geometry.bounds()[1].right.to_bits(),
                    right.next_up().to_bits()
                );
                assert!(geometry.bounds()[1].overlap_area(geometry.bounds()[1], 0.0) > 0.0);
            }
            let mut geometry = begun_backend();
            geometry
                .draw_line(
                    &[Point2D::new(10.0, x), Point2D::new(20.0, x)],
                    &LineStyle::solid(Color::rgb(0, 0, 0), 1.0 / 1024.0),
                )
                .unwrap();
            assert_eq!(
                geometry.bounds()[0].bottom.to_bits(),
                x.next_down().to_bits()
            );
            assert_eq!(geometry.bounds()[0].top.to_bits(), x.next_up().to_bits());
        }
    }

    fn begun_backend() -> GeometryBackend {
        let mut backend = GeometryBackend::with_environment(PreparedFontEnvironment::synthetic());
        backend.begin(100.0, 100.0).unwrap();
        backend
    }

    fn test_fill_style(alpha: f64, stroke_width: f32) -> FillStyle {
        FillStyle::new(
            Color::rgb(0, 0, 0).with_alpha(alpha),
            Color::rgb(0, 0, 0),
            stroke_width,
        )
    }

    #[test]
    fn batch_builtin_polygon_scatter_bounds_match_per_polygon_miter_exact_bits() -> Result<(), Error>
    {
        let test_points = [
            Point2D::new(0.0, 0.0),
            Point2D::new(13.333_333_333_333_334, -27.875_488_281_25),
            Point2D::new(2.0_f64.powi(43), -2.0_f64.powi(43)),
            Point2D::new(-1_024.000_976_562_5, 512.002_929_687_5),
        ];
        for shape in [
            PointShape::Square,
            PointShape::Diamond,
            PointShape::TriangleUp,
            PointShape::TriangleDown,
        ] {
            let builtin = shape.builtin_polygon_shape().unwrap();
            for radius in [1_u32, 3, 4, 9] {
                let offsets =
                    super::super::coordinates::BuiltinPolygonOffsets::bottom_up(builtin, radius);
                for (alpha, width_ratio) in [
                    (1.0, None),
                    (1.0, Some(1.0 / (1024.0 * f64::from(radius)))),
                    (1.0, Some(0.25)),
                    (0.0, Some(0.375)),
                    (0.0, None),
                ] {
                    let style = PointStyle {
                        color: Color::rgb(10, 20, 30).with_alpha(alpha),
                        radius,
                        outline: width_ratio.map(|ratio| backend::PointOutline {
                            color: Color::rgb(0, 0, 0),
                            width_ratio: crate::theme::RelativeSpacing::new(ratio).unwrap(),
                        }),
                        shape: shape.clone(),
                    };
                    let outline_width = style
                        .outline
                        .as_ref()
                        .map(|outline| {
                            outline
                                .width_for_radius(radius)
                                .map(super::super::coordinates::CanonicalCoordinate::units)
                        })
                        .transpose()?
                        .unwrap_or(0);
                    let mut batch = Vec::new();
                    scatter_bounds(&test_points, &style, |bounds| {
                        if let Some(bounds) = bounds {
                            batch.push(bounds);
                        }
                        Ok(())
                    })?;
                    let mut expected = Vec::new();
                    for point in
                        super::super::coordinates::canonical_points_iter(&test_points, "scatter")
                    {
                        let point = point?;
                        let center = super::super::coordinates::QuantumPoint {
                            x: point.x.units(),
                            y: point.y.units(),
                        };
                        let (verts, len) = offsets.materialize(center);
                        let slice = &verts[..len];
                        let fill = (alpha > 0.0)
                            .then(|| GeometryBox::from_canonical_points(slice, 0))
                            .transpose()?
                            .flatten();
                        let stroke = polygon_stroke_bounds(slice, outline_width)?;
                        if let Some(bounds) = match (fill, stroke) {
                            (Some(f), Some(s)) => Some(f.union(s)),
                            (f, s) => f.or(s),
                        } {
                            expected.push(bounds);
                        }
                    }
                    assert_eq!(batch.len(), expected.len(), "{shape:?} r={radius}");
                    for (got, want) in batch.iter().zip(&expected) {
                        assert_eq!(
                            got.left.to_bits(),
                            want.left.to_bits(),
                            "{shape:?} r={radius}"
                        );
                        assert_eq!(
                            got.right.to_bits(),
                            want.right.to_bits(),
                            "{shape:?} r={radius}"
                        );
                        assert_eq!(
                            got.bottom.to_bits(),
                            want.bottom.to_bits(),
                            "{shape:?} r={radius}"
                        );
                        assert_eq!(
                            got.top.to_bits(),
                            want.top.to_bits(),
                            "{shape:?} r={radius}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn triangular_marker_ink_is_asymmetric_about_the_data_point() -> Result<(), Error> {
        let circumradius = 4.0 * PointShape::FILLED_TRIANGLE_CIRCUMRADIUS_SCALE;
        let half_width = 0.5 * 3.0_f64.sqrt() * circumradius;
        let base_offset = 0.5 * circumradius;
        for (shape, bottom, top) in [
            (PointShape::TriangleUp, -base_offset, circumradius),
            (PointShape::TriangleDown, -circumradius, base_offset),
        ] {
            let bounds = point_ink_bounds(&PointStyle {
                color: Color::rgb(20, 30, 40),
                radius: 4,
                outline: None,
                shape,
            })?
            .unwrap();
            assert!((bounds.left + half_width).abs() < 0.002);
            assert!((bounds.right - half_width).abs() < 0.002);
            assert!((bounds.bottom - bottom).abs() < 0.002);
            assert!((bounds.top - top).abs() < 0.002);
        }
        Ok(())
    }

    #[test]
    fn stroke_only_builtin_markers_compute_exact_bounds_and_ignore_backdrop_outline(
    ) -> Result<(), Error> {
        let with_outline = |shape: PointShape, radius: u32| PointStyle {
            color: Color::rgb(10, 20, 30),
            radius,
            outline: Some(backend::PointOutline {
                color: Color::rgb(255, 255, 255),
                width_ratio: crate::theme::RelativeSpacing::new(0.5).unwrap(),
            }),
            shape,
        };
        let without_outline = |shape: PointShape, radius: u32| PointStyle {
            outline: None,
            ..with_outline(shape, radius)
        };
        for shape in [
            PointShape::Plus,
            PointShape::Cross,
            PointShape::Asterisk,
            PointShape::HollowCircle,
            PointShape::HollowSquare,
            PointShape::HollowTriangleUp,
            PointShape::HollowDiamond,
        ] {
            for radius in [3_u32, 4, 8] {
                let a = point_ink_bounds(&with_outline(shape.clone(), radius))?.unwrap();
                let b = point_ink_bounds(&without_outline(shape.clone(), radius))?.unwrap();
                assert_eq!(a.left.to_bits(), b.left.to_bits(), "{shape:?} r={radius}");
                assert_eq!(a.right.to_bits(), b.right.to_bits(), "{shape:?} r={radius}");
                assert_eq!(
                    a.bottom.to_bits(),
                    b.bottom.to_bits(),
                    "{shape:?} r={radius}"
                );
                assert_eq!(a.top.to_bits(), b.top.to_bits(), "{shape:?} r={radius}");
                // Transparent color produces no ink even when outline is set.
                let mut transparent = with_outline(shape.clone(), radius);
                transparent.color = transparent.color.with_alpha(0.0);
                assert!(point_ink_bounds(&transparent)?.is_none(), "{shape:?}");
            }
        }
        // Hollow shapes at r=4 match their filled optical twins:
        // Circle [-4.0, 4.0], Square [-3.6, 3.6], Diamond [-4.8, 4.8], TriangleUp (rc=5.4).
        for (hollow, filled) in [
            (PointShape::HollowCircle, PointShape::Circle),
            (PointShape::HollowSquare, PointShape::Square),
            (PointShape::HollowDiamond, PointShape::Diamond),
            (PointShape::HollowTriangleUp, PointShape::TriangleUp),
        ] {
            let hollow_bounds = point_ink_bounds(&without_outline(hollow.clone(), 4))?.unwrap();
            let filled_bounds = point_ink_bounds(&without_outline(filled.clone(), 4))?.unwrap();
            assert!(
                (hollow_bounds.left - filled_bounds.left).abs() < 0.01,
                "{hollow:?} vs {filled:?}"
            );
            assert!(
                (hollow_bounds.right - filled_bounds.right).abs() < 0.01,
                "{hollow:?} vs {filled:?}"
            );
            assert!(
                (hollow_bounds.bottom - filled_bounds.bottom).abs() < 0.01,
                "{hollow:?} vs {filled:?}"
            );
            assert!(
                (hollow_bounds.top - filled_bounds.top).abs() < 0.01,
                "{hollow:?} vs {filled:?}"
            );
        }
        // Plus at r=4 (stroke_w=1.5) spans [-4.75, 4.75].
        let plus = point_ink_bounds(&without_outline(PointShape::Plus, 4))?.unwrap();
        assert!((plus.left + 4.75).abs() < 0.002);
        assert!((plus.right - 4.75).abs() < 0.002);
        assert!((plus.bottom + 4.75).abs() < 0.002);
        assert!((plus.top - 4.75).abs() < 0.002);
        Ok(())
    }

    #[test]
    fn inward_stroke_stays_inside_the_rectangle_even_with_transparent_fill() -> Result<(), Error> {
        let corners = [
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
        ];
        let mut inward = GeometrySnapshot::new();
        inward.polygon(&corners, &test_fill_style(1.0, 2.5).inner_stroke(), None)?;
        assert_eq!(inward.bounds().len(), 1);
        assert_eq!(inward.bounds()[0].left.to_bits(), 0.0_f64.to_bits());
        assert_eq!(inward.bounds()[0].right.to_bits(), 10.0_f64.to_bits());
        assert_eq!(inward.bounds()[0].bottom.to_bits(), 0.0_f64.to_bits());
        assert_eq!(inward.bounds()[0].top.to_bits(), 10.0_f64.to_bits());

        let mut transparent = GeometrySnapshot::new();
        transparent.polygon(&corners, &test_fill_style(0.0, 2.5).inner_stroke(), None)?;
        assert_eq!(transparent.bounds().len(), 1);
        assert_eq!(transparent.bounds()[0].right.to_bits(), 10.0_f64.to_bits());

        let mut centered = GeometrySnapshot::new();
        centered.polygon(&corners, &test_fill_style(1.0, 2.5), None)?;
        assert!(centered.bounds()[0].right > 10.0);
        assert!(centered.bounds()[0].left < 0.0);
        Ok(())
    }

    #[test]
    fn nested_noncontained_clips_use_their_full_positive_area_intersection() {
        let mut backend = begun_backend();
        let style = test_fill_style(1.0, 0.0);
        backend
            .begin_clip(PixelRect::new(0.0, 10.0, 0.0, 10.0))
            .unwrap();
        backend
            .begin_clip(PixelRect::new(8.0, 20.0, 8.0, 20.0))
            .unwrap();
        backend
            .draw_rounded_rect(0.0, 0.0, 20.0, 20.0, 0.0, &style)
            .unwrap();
        backend.end_clip().unwrap();
        backend
            .begin_clip(PixelRect::new(20.0, 30.0, 20.0, 30.0))
            .unwrap();
        backend
            .draw_rounded_rect(0.0, 0.0, 30.0, 30.0, 0.0, &style)
            .unwrap();
        backend.end_clip().unwrap();
        backend
            .begin_clip(PixelRect::new(10.0, 20.0, 0.0, 10.0))
            .unwrap();
        backend
            .draw_rounded_rect(0.0, 0.0, 20.0, 20.0, 0.0, &style)
            .unwrap();
        backend.end_clip().unwrap();
        backend
            .draw_rounded_rect(0.0, 0.0, 20.0, 20.0, 0.0, &style)
            .unwrap();
        backend.end_clip().unwrap();
        backend.end().unwrap();

        assert_eq!(
            backend.bounds(),
            [
                GeometryBox {
                    left: 8.0,
                    right: 10.0,
                    bottom: 8.0,
                    top: 10.0,
                    weight: 1.0,
                },
                GeometryBox {
                    left: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    top: 10.0,
                    weight: 1.0,
                },
            ]
        );
    }
}
