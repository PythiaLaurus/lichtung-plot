//! Admitted final primitive payloads. All positions are retained top-down quanta.

use super::backend::{self, FillStyle, GradientStop, LineStyle, Point2D, PointStyle};
use super::backend::{PlannedSignificanceCall, PlannedTextPlacement};
use super::coordinates::{
    self, CanonicalBox, CanonicalCoordinate, CanonicalGradientStop, CanonicalPoint,
    CoordinatePrecision,
};
use crate::layout::ResolvedTextPlan;
use crate::layout::{kernel::FinalStage, PixelRect};
use crate::theme::Color;
use crate::{style::LinePattern, Error};
use std::sync::Arc;

mod frame;
mod text;
pub(crate) use text::{
    outline_design_glyph, validate_design_glyph, CanonicalImage, CanonicalRule, CanonicalTextLine,
    DesignGlyph, RuleGeometry, Unit,
};

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalTextPayload {
    pub(crate) frame: Option<Box<frame::PlacedFrame>>,
    pub(crate) text: crate::layout::text::FrozenText,
    pub(crate) reading: Option<crate::text::value::Reading>,
    pub(crate) center: CanonicalPoint,
    pub(crate) rotation: coordinates::CanonicalAngle,
    pub(crate) rotation_sin_cos: (f64, f64),
    pub(crate) lines: Vec<CanonicalTextLine>,
    pub(crate) clip: Option<CanonicalBox>,
    pub(crate) suppressed: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct CanonicalPlannedText(
    pub(crate) Arc<CanonicalTextPayload>,
    Option<Arc<crate::font::canonical::FrozenFontRegistry>>,
);

impl PartialEq for CanonicalPlannedText {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl CanonicalPlannedText {
    pub(crate) fn retained_fonts(
        &self,
    ) -> Option<&Arc<crate::font::canonical::FrozenFontRegistry>> {
        self.1.as_ref()
    }

    pub(crate) fn new(
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        Self::new_with_fonts(placement, plan, height, stage, None)
    }

    pub(crate) fn new_with_fonts(
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
        fonts: Option<Arc<crate::font::canonical::FrozenFontRegistry>>,
    ) -> Result<Self, Error> {
        let canonical = backend::validate_planned_text(placement, plan)?;
        let mut text = Self::from_validated(canonical, placement, plan, height, stage)?;
        text.1 = fonts;
        Ok(text)
    }

    pub(crate) fn from_validated(
        canonical: coordinates::CanonicalText,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        height: f64,
        mut stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let overflow = || Error::Render("planned text absolute placement overflowed".into());
        let anchor = placement.reference_x(plan)?;
        let left = canonical
            .position
            .x
            .units()
            .checked_sub(anchor)
            .ok_or_else(overflow)?;
        let reference = placement.reference_y(plan)?;
        let mut lines = storage(
            plan.lines.len(),
            stage.as_deref_mut(),
            "prepared text lines",
        )?;
        for (index, line) in plan.lines.iter().enumerate() {
            let x = left
                .checked_add(line.translation_x_quanta)
                .ok_or_else(overflow)?;
            let baseline = canonical
                .position
                .y
                .units()
                .checked_add(reference)
                .and_then(|y| {
                    y.checked_sub(placement.line_y(plan, line.translation_y_quanta).ok()?)
                })
                .ok_or_else(overflow)?;
            lines.push(CanonicalTextLine::new(
                line,
                &plan.style,
                plan.paths
                    .get(index)
                    .filter(|p| plan.paths.len() > 1 || p.individual())
                    .map(|p| (index, p)),
                x,
                baseline,
                height,
                stage.as_deref_mut(),
            )?);
        }

        let clip = crate::layout::text::placement::paint_clip(placement, plan)?;
        let suppressed = clip.is_some_and(|region| region.width() <= 0.0 || region.height() <= 0.0);
        let clip = clip
            .filter(|_| !suppressed)
            .map(|region| {
                coordinates::CanonicalBox::from_bottom_up(
                    backend::validate_clip_region(region)?,
                    height,
                )
            })
            .transpose()?;
        let center = canonical.position.inverted(height)?;
        let rotation_sin_cos = canonical.rotation.value().to_radians().sin_cos();
        let frame = plan
            .frame
            .as_deref()
            .map(|frame| frame.place(center, rotation_sin_cos, anchor, reference))
            .transpose()?;
        Ok(Self(
            Arc::new(CanonicalTextPayload {
                frame,
                reading: if let Some(original) =
                    plan.inline_coverage.as_ref().and_then(|c| c.original())
                {
                    Some(original.reading()?)
                } else if !plan.paths.is_empty() {
                    Some(crate::text::value::Reading {
                        text: crate::data::source::copy_source_string(plan.original_source())?,
                        missing: false,
                    })
                } else {
                    None
                },
                text: plan.freeze_selected(),
                center,
                rotation: canonical.rotation,
                rotation_sin_cos,
                lines,
                clip,
                suppressed,
            }),
            None,
        ))
    }
}

#[derive(Debug)]
pub(crate) struct CanonicalPlannedBracket {
    pub(crate) points: [CanonicalPoint; 4],
    pub(crate) orientation: backend::BracketOrientation,
    pub(crate) width: CanonicalCoordinate,
    pub(crate) color: Color,
    pub(crate) text: CanonicalPlannedText,
}

impl CanonicalPlannedBracket {
    pub(crate) fn new(
        call: PlannedSignificanceCall<'_>,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let canonical = backend::validate_bracket(call.bracket, call.style)?;
        Self::from_geometry(canonical, call, height, stage)
    }

    pub(crate) fn from_geometry(
        canonical: coordinates::CanonicalBracket,
        call: PlannedSignificanceCall<'_>,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        backend::validate_bracket_label(canonical, call)?;
        let width = CanonicalCoordinate::nonnegative_length(
            f64::from(call.style.width),
            "bracket stroke width",
        )?;
        let points = [
            canonical.line_start.inverted(height)?,
            canonical.line_end.inverted(height)?,
            canonical.first_tick_end.inverted(height)?,
            canonical.second_tick_end.inverted(height)?,
        ];
        let text = CanonicalPlannedText::from_validated(
            coordinates::CanonicalText {
                position: canonical.label_position,
                rotation: coordinates::CanonicalAngle::ZERO,
            },
            backend::planned_bracket_placement(canonical, &call.label.plan)?,
            &call.label.plan,
            height,
            stage,
        )?;
        Ok(Self {
            points,
            orientation: canonical.orientation,
            width,
            color: call.style.color,
            text,
        })
    }
}

fn storage<T>(
    count: usize,
    stage: Option<&mut FinalStage<'_>>,
    payload: &str,
) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    if let Some(stage) = stage {
        stage.reserve_capture(&mut values, count, payload)?;
    } else {
        crate::operation::check()?;
        values
            .try_reserve_exact(count)
            .map_err(|error| Error::Render(format!("{payload} reservation: {error}").into()))?;
    }
    Ok(values)
}

#[derive(Debug, Clone)]
pub(crate) struct CanonicalLineStyle {
    pub(crate) color: Color,
    pub(crate) width: CanonicalCoordinate,
    pub(crate) pattern: LinePattern,
}

impl CanonicalLineStyle {
    pub(crate) fn dash(&self) -> Option<(String, f64)> {
        self.pattern.svg_dasharray_for_width(self.width.value())
    }

    pub(crate) fn new(style: &LineStyle) -> Result<Self, Error> {
        backend::validate_line_style(style)?;
        Ok(Self {
            color: style.color,
            width: CanonicalCoordinate::nonnegative_length(
                f64::from(style.width),
                "line stroke width",
            )?,
            pattern: style.pattern.clone(),
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CanonicalFillStyle {
    pub(crate) color: Color,
    pub(crate) hatch: Option<Box<crate::style::HatchPaint>>,
    pub(crate) crisp_edges: bool,
    pub(crate) stroke: Color,
    pub(crate) stroke_width: CanonicalCoordinate,
    pub(crate) stroke_inside: bool,
}

impl CanonicalFillStyle {
    pub(crate) fn new(style: &FillStyle) -> Result<Self, Error> {
        backend::validate_fill_style(style)?;
        Ok(Self {
            color: style.color,
            hatch: style.hatch.clone().map(Box::new),
            crisp_edges: style.crisp_edges,
            stroke: style.stroke,
            stroke_width: CanonicalCoordinate::nonnegative_length(
                f64::from(style.stroke_width),
                "polygon stroke width",
            )?,
            stroke_inside: style.stroke_inside,
        })
    }

    pub(crate) fn fill_is_visible(&self) -> bool {
        self.color.get_alpha() > 0.0
            || self.hatch.as_deref().is_some_and(|hatch| {
                hatch.color.get_alpha() > 0.0
                    || hatch.background.is_some_and(|bg| bg.get_alpha() > 0.0)
            })
    }

    pub(crate) fn canonical_fill_paint(&self) -> crate::render::vector::CanonicalSvgPaint {
        match self.hatch.as_deref() {
            Some(hatch) => crate::render::vector::CanonicalSvgPaint::Hatch {
                angle: hatch.angle,
                spacing: hatch.spacing,
                width: hatch.width,
                color: hatch.color,
                background: hatch.background,
                origin: hatch.origin,
                transform: None,
            },
            None => crate::render::vector::CanonicalSvgPaint::Solid(self.color),
        }
    }
}

/// Canonical outer rectangle of an inward-stroked polygon plus its optional
/// inner hole. Corners are top-down canonical points. Without a hole the
/// complete cell is painted with the stroke paint, which clamps thick strokes
/// on very narrow cells without inverting the geometry.
#[derive(Debug, Clone)]
pub(crate) struct InnerStrokeGeometry {
    pub(crate) outer: [CanonicalPoint; 4],
    pub(crate) inner: Option<[CanonicalPoint; 4]>,
}

impl InnerStrokeGeometry {
    pub(crate) fn path(&self) -> Result<crate::elements::Path2D, Error> {
        let mut path = crate::elements::Path2D::from_points(
            self.outer
                .iter()
                .map(|point| (point.x.value(), point.y.value())),
            true,
        )?;
        if let Some(inner) = &self.inner {
            let hole = crate::elements::Path2D::from_points(
                inner.iter().map(|point| (point.x.value(), point.y.value())),
                true,
            )?;
            path = path.extend_path(&hole);
        }
        Ok(path)
    }
}

/// Build the exact inward stroke ring for an axis-aligned rectangular polygon.
/// The ring never leaves the polygon, so adjacent cells and opaque neighbors
/// cannot cover it. Returns None for a degenerate rectangle.
pub(crate) fn inner_stroke_geometry(
    points: &[CanonicalPoint],
    width: CanonicalCoordinate,
) -> Result<Option<InnerStrokeGeometry>, Error> {
    if points.len() < 3 || width.units() <= 0 {
        return Ok(None);
    }
    let Some(first) = points.first() else {
        return Ok(None);
    };
    let mut x0 = first.x.units();
    let mut x1 = x0;
    let mut y0 = first.y.units();
    let mut y1 = y0;
    for point in &points[1..] {
        x0 = x0.min(point.x.units());
        x1 = x1.max(point.x.units());
        y0 = y0.min(point.y.units());
        y1 = y1.max(point.y.units());
    }
    for point in points {
        let x = point.x.units();
        let y = point.y.units();
        if (x != x0 && x != x1) || (y != y0 && y != y1) {
            return Err(Error::Render(
                "inward polygon stroke requires an axis-aligned rectangle".into(),
            ));
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Ok(None);
    }
    let outer = [
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x0),
            y: CanonicalCoordinate::from_quanta(y0),
        },
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x1),
            y: CanonicalCoordinate::from_quanta(y0),
        },
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x1),
            y: CanonicalCoordinate::from_quanta(y1),
        },
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x0),
            y: CanonicalCoordinate::from_quanta(y1),
        },
    ];
    let w = i128::from(x1) - i128::from(x0);
    let h = i128::from(y1) - i128::from(y0);
    let stroke = i128::from(width.units());
    let inner = if 2 * stroke >= w || 2 * stroke >= h {
        None
    } else {
        let inset = |value: i64, sign: i128| -> Result<i64, Error> {
            let shifted = i128::from(value) + sign * stroke;
            i64::try_from(shifted)
                .map_err(|_| Error::Render("inward polygon stroke coordinate overflow".into()))
        };
        let ix0 = inset(x0, 1)?;
        let ix1 = inset(x1, -1)?;
        let iy0 = inset(y0, 1)?;
        let iy1 = inset(y1, -1)?;
        Some([
            CanonicalPoint {
                x: CanonicalCoordinate::from_quanta(ix0),
                y: CanonicalCoordinate::from_quanta(iy0),
            },
            CanonicalPoint {
                x: CanonicalCoordinate::from_quanta(ix1),
                y: CanonicalCoordinate::from_quanta(iy0),
            },
            CanonicalPoint {
                x: CanonicalCoordinate::from_quanta(ix1),
                y: CanonicalCoordinate::from_quanta(iy1),
            },
            CanonicalPoint {
                x: CanonicalCoordinate::from_quanta(ix0),
                y: CanonicalCoordinate::from_quanta(iy1),
            },
        ])
    };
    Ok(Some(InnerStrokeGeometry { outer, inner }))
}

#[derive(Clone, Copy)]
pub(crate) enum PathKind {
    Line,
    Polygon,
}

pub(crate) fn path(
    raw: &[Point2D],
    kind: PathKind,
    height: f64,
    mut stage: Option<&mut FinalStage<'_>>,
) -> Result<Vec<CanonicalPoint>, Error> {
    let (name, payload) = match kind {
        PathKind::Line => ("line", "prepared line points"),
        PathKind::Polygon => ("polygon", "prepared polygon points"),
    };
    let mut points = storage(raw.len(), stage.as_deref_mut(), payload)?;
    let mut indices = match kind {
        PathKind::Line => storage(raw.len(), stage, "prepared line validation indices")?,
        PathKind::Polygon => Vec::new(),
    };
    for point in coordinates::canonical_points_iter(raw, name) {
        points.push(point?);
    }
    match kind {
        PathKind::Line => {
            indices.extend(0..raw.len());
            coordinates::validate_line_geometry(raw, &points, &mut indices)?;
        }
        PathKind::Polygon => coordinates::validate_polygon_geometry(raw, &points)?,
    }
    for point in &mut points {
        *point = point.inverted(height)?;
    }
    Ok(points)
}

#[derive(Debug, Clone)]
pub(crate) enum CanonicalMarkers {
    Circles {
        points: Vec<coordinates::QuantumPoint>,
        radius: CanonicalCoordinate,
    },
    HollowCircles {
        points: Vec<coordinates::QuantumPoint>,
        #[cfg(test)]
        radius: u32,
        centerline_radius: CanonicalCoordinate,
        stroke_width: CanonicalCoordinate,
    },
    Polygons {
        points: Vec<coordinates::QuantumPoint>,
        shape: crate::style::BuiltinPolygonShape,
        radius: u32,
    },
    HollowPolygons {
        points: Vec<coordinates::QuantumPoint>,
        shape: crate::style::BuiltinPolygonShape,
        radius: u32,
        stroke_width: CanonicalCoordinate,
    },
    OpenStrokes {
        points: Vec<coordinates::QuantumPoint>,
        shape: crate::style::BuiltinOpenStrokeShape,
        radius: u32,
        stroke_width: CanonicalCoordinate,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct CanonicalScatter {
    pub(crate) markers: CanonicalMarkers,
    pub(crate) color: Color,
    pub(crate) outline: Option<(Color, CanonicalCoordinate)>,
}

impl CanonicalScatter {
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches every built-in center-indexed marker family into CanonicalMarkers"
    )]
    pub(crate) fn new(
        raw: &[Point2D],
        style: &PointStyle,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let height_quanta = i128::from(crate::layout::kernel::nearest_spatial_quanta(height)?);
        let invert_y = |y: i64| -> Result<i64, Error> {
            i64::try_from(height_quanta - i128::from(y))
                .map_err(|_| Error::Render("inverted coordinate exceeds signed range".into()))
        };
        let stroke_width = || -> Result<CanonicalCoordinate, Error> {
            CanonicalCoordinate::from_f64(
                crate::style::PointShape::builtin_stroke_width(f64::from(style.radius)),
                CoordinatePrecision::CssQuantum,
                "scatter stroke width",
            )
        };
        let markers = if let Some(shape) = style.shape.builtin_polygon_shape() {
            let bottom_up = coordinates::BuiltinPolygonOffsets::bottom_up(shape, style.radius);
            let top_down = bottom_up.inverted_y();
            let name = shape.name();
            let mut points = storage(raw.len(), stage, "prepared scatter polygons")?;
            for (index, point) in coordinates::canonical_points_iter(raw, name).enumerate() {
                let point = point?;
                let (cx, cy) = (point.x.units(), point.y.units());
                bottom_up.check_center(cx, cy, name, index)?;
                let cy_top = invert_y(cy)?;
                top_down.check_center(cx, cy_top, name, index)?;
                points.push(coordinates::QuantumPoint { x: cx, y: cy_top });
            }
            if shape.is_hollow() {
                CanonicalMarkers::HollowPolygons {
                    points,
                    shape,
                    radius: style.radius,
                    stroke_width: stroke_width()?,
                }
            } else {
                CanonicalMarkers::Polygons {
                    points,
                    shape,
                    radius: style.radius,
                }
            }
        } else if let Some(shape) = style.shape.builtin_open_stroke_shape() {
            let bottom_up = coordinates::BuiltinOpenStrokeOffsets::bottom_up(shape, style.radius);
            let top_down = bottom_up.inverted_y();
            let name = shape.name();
            let mut points = storage(raw.len(), stage, "prepared scatter open markers")?;
            for (index, point) in coordinates::canonical_points_iter(raw, name).enumerate() {
                let point = point?;
                let (cx, cy) = (point.x.units(), point.y.units());
                bottom_up.check_center(cx, cy, name, index)?;
                let cy_top = invert_y(cy)?;
                top_down.check_center(cx, cy_top, name, index)?;
                points.push(coordinates::QuantumPoint { x: cx, y: cy_top });
            }
            CanonicalMarkers::OpenStrokes {
                points,
                shape,
                radius: style.radius,
                stroke_width: stroke_width()?,
            }
        } else if matches!(style.shape, crate::style::PointShape::HollowCircle) {
            let mut points = storage(raw.len(), stage, "prepared scatter hollow circles")?;
            for point in coordinates::canonical_points_iter(raw, "hollow_circle") {
                let point = point?;
                let (cx, cy) = (point.x.units(), point.y.units());
                points.push(coordinates::QuantumPoint {
                    x: cx,
                    y: invert_y(cy)?,
                });
            }
            CanonicalMarkers::HollowCircles {
                points,
                #[cfg(test)]
                radius: style.radius,
                centerline_radius: CanonicalCoordinate::from_f64(
                    crate::style::PointShape::hollow_circle_centerline_radius(f64::from(
                        style.radius,
                    )),
                    CoordinatePrecision::CssQuantum,
                    "scatter hollow circle radius",
                )?,
                stroke_width: stroke_width()?,
            }
        } else {
            let mut points = storage(raw.len(), stage, "prepared scatter points")?;
            for point in coordinates::canonical_points_iter(raw, "scatter") {
                let point = point?;
                let (cx, cy) = (point.x.units(), point.y.units());
                points.push(coordinates::QuantumPoint {
                    x: cx,
                    y: invert_y(cy)?,
                });
            }
            CanonicalMarkers::Circles {
                points,
                radius: CanonicalCoordinate::from_f64(
                    f64::from(style.radius),
                    CoordinatePrecision::CssQuantum,
                    "scatter radius",
                )?,
            }
        };
        backend::validate_point_style(style)?;
        let outline = if style.shape.is_stroke_only() {
            None
        } else {
            style
                .outline
                .as_ref()
                .map(|outline| {
                    Ok::<_, Error>((outline.color, outline.width_for_radius(style.radius)?))
                })
                .transpose()?
        };
        Ok(Self {
            markers,
            color: style.color,
            outline,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CanonicalGradientFill {
    pub(crate) bounds: CanonicalBox,
    pub(crate) start: CanonicalPoint,
    pub(crate) end: CanonicalPoint,
    pub(crate) stops: Vec<CanonicalGradientStop>,
}

impl CanonicalGradientFill {
    pub(crate) fn new(
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        raw: &[GradientStop],
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let mut stops = storage(raw.len(), stage, "prepared gradient stops")?;
        let (bounds, start, end) =
            coordinates::visit_canonical_gradient(bounds, start, end, raw, |stop| {
                stops.push(stop);
            })?;
        Ok(Self {
            bounds: CanonicalBox::from_bottom_up(bounds, height)?,
            start: start.inverted(height)?,
            end: end.inverted(height)?,
            stops,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::coordinates::CanonicalCoordinate;

    fn rect(width: i64, height: i64) -> Vec<CanonicalPoint> {
        let point = |x: i64, y: i64| CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(x),
            y: CanonicalCoordinate::from_quanta(y),
        };
        vec![
            point(0, 0),
            point(width, 0),
            point(width, height),
            point(0, height),
        ]
    }

    #[test]
    fn inner_stroke_ring_insets_by_full_width_and_clamps_narrow_cells() -> Result<(), Error> {
        let points = rect(10 * 1024, 8 * 1024);
        let geometry = inner_stroke_geometry(
            &points,
            CanonicalCoordinate::nonnegative_length(2.5, "stroke")?,
        )?
        .expect("positive rectangle");
        let inner = geometry.inner.expect("inner hole");
        assert_eq!(inner[0].x.units(), 2560);
        assert_eq!(inner[0].y.units(), 2560);
        assert_eq!(inner[2].x.units(), 7680);
        assert_eq!(inner[2].y.units(), 5632);

        let narrow = rect(3 * 1024, 8 * 1024);
        let clamped = inner_stroke_geometry(
            &narrow,
            CanonicalCoordinate::nonnegative_length(2.5, "stroke")?,
        )?
        .expect("narrow rectangle");
        assert!(clamped.inner.is_none());

        let mut skewed = rect(1024, 1024);
        skewed[1].y = CanonicalCoordinate::from_quanta(500);
        assert!(inner_stroke_geometry(
            &skewed,
            CanonicalCoordinate::nonnegative_length(1.0, "stroke")?
        )
        .is_err());
        Ok(())
    }

    #[test]
    fn canonical_fill_style_validates_and_projects_hatch_paint() -> Result<(), Error> {
        use crate::render::vector::CanonicalSvgPaint;
        use crate::style::HatchPaint;

        let base = Color::rgb(0, 114, 178);
        let solid = CanonicalFillStyle::new(&FillStyle::new(base, Color::TRANSPARENT, 0.0))?;
        assert!(solid.hatch.is_none());
        assert!(solid.fill_is_visible());
        assert_eq!(solid.canonical_fill_paint(), CanonicalSvgPaint::Solid(base));

        let hatch = HatchPaint {
            angle: 45.0,
            spacing: 8.0,
            width: 1.5,
            color: Color::rgb(160, 210, 240),
            background: Some(base),
            origin: (0.0, 0.0),
        };
        let hatched_fill = FillStyle::new(Color::TRANSPARENT, Color::rgb(255, 255, 255), 0.8)
            .with_hatch(Some(hatch.clone()))
            .inner_stroke();
        let canonical = CanonicalFillStyle::new(&hatched_fill)?;
        assert!(canonical.fill_is_visible());
        assert!(canonical.stroke_inside);
        assert_eq!(
            canonical.canonical_fill_paint(),
            CanonicalSvgPaint::Hatch {
                angle: 45.0,
                spacing: 8.0,
                width: 1.5,
                color: Color::rgb(160, 210, 240),
                background: Some(base),
                origin: (0.0, 0.0),
                transform: None,
            }
        );

        for bad in [
            HatchPaint {
                angle: f64::NAN,
                ..hatch.clone()
            },
            HatchPaint {
                spacing: 0.0,
                ..hatch.clone()
            },
            HatchPaint {
                width: -1.0,
                ..hatch.clone()
            },
            HatchPaint {
                origin: (f64::INFINITY, 0.0),
                ..hatch
            },
        ] {
            assert!(CanonicalFillStyle::new(
                &FillStyle::new(base, Color::TRANSPARENT, 0.0).with_hatch(Some(bad))
            )
            .is_err());
        }
        Ok(())
    }
}
