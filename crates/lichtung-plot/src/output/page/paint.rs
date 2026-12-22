use crate::composition::ImageRendering;
use crate::coordinates::Affine2D;
use crate::elements::Path2D;
use crate::layout::{InkExtent, Rect};
use crate::render::backend::POLYGON_MITER_LIMIT;
use crate::render::coordinates::CanonicalPoint;
use crate::render::primitives::{
    CanonicalFillStyle, CanonicalGradientFill, CanonicalMarkers, CanonicalScatter,
};
use crate::render::vector::{gap_cycle, CanonicalSvgPaint, CanonicalVectorPath};
use crate::style::{ColorStop, FillRule, LineCap, LineJoin, SpreadMode};
use crate::{Color, Result};

use super::build::Builder;
use super::{Mark, Op, PublicationItem, PublicationPath};

/// Final resolved paint. Gradient coordinates are in the current user space
/// when `user_space` is true, otherwise in the unit object bounding box.
#[derive(Debug)]
#[non_exhaustive]
pub enum PublicationPaint {
    /// Straight-alpha sRGB.
    Solid(Color),
    /// Linear gradient from `start` to `end`.
    Linear {
        /// Start of the gradient axis.
        start: (f64, f64),
        /// End of the gradient axis.
        end: (f64, f64),
        /// Use current coordinates instead of bounding-box fractions.
        user_space: bool,
        /// Behaviour beyond the first and last stops.
        spread: SpreadMode,
        /// Ordered colour and opacity stops.
        stops: Vec<ColorStop>,
        /// Optional paint-space affine.
        transform: Option<Affine2D>,
    },
    /// Radial gradient. A missing focus defaults to the centre.
    Radial {
        /// Centre of the outer circle.
        center: (f64, f64),
        /// Radius of the outer circle.
        radius: f64,
        /// Optional focal point.
        focus: Option<(f64, f64)>,
        /// Use current coordinates instead of bounding-box fractions.
        user_space: bool,
        /// Behaviour beyond the first and last stops.
        spread: SpreadMode,
        /// Ordered colour and opacity stops.
        stops: Vec<ColorStop>,
        /// Optional paint-space affine.
        transform: Option<Affine2D>,
    },
    /// Square repeating cell, with a horizontal line through its midpoint.
    /// Compose `transform * translate(origin) * rotate(angle in degrees)`.
    Hatch {
        /// Rotation in degrees.
        angle: f64,
        /// Cell period in CSS pixels.
        spacing: f64,
        /// Line width in CSS pixels.
        width: f64,
        /// Stroke colour.
        color: Color,
        /// Optional background behind the line.
        background: Option<Color>,
        /// Translation of the pattern frame.
        origin: (f64, f64),
        /// Optional paint-space affine.
        transform: Option<Affine2D>,
    },
    /// Clip each cell to its size and apply `translate(origin) * transform`.
    Tile(PublicationTile),
}

impl PublicationPaint {
    /// Exact solid colour only. Group opacity, blending and clips are
    /// independent enclosing operations and still apply.
    pub fn opaque_srgb8(&self) -> Option<[u8; 3]> {
        match self {
            Self::Solid(c) if c.get_alpha().to_bits() == 1.0_f64.to_bits() => {
                Some([c.red(), c.green(), c.blue()])
            }
            _ => None,
        }
    }
}

/// One pattern cell with a local origin at its top left.
pub struct PublicationTile {
    /// Cell size and repetition periods in CSS pixels.
    pub size: (f64, f64),
    /// Translation in the current user space.
    pub origin: (f64, f64),
    /// Optional affine applied before translation.
    pub transform: Option<Affine2D>,
    items: Vec<Mark>,
}

impl PublicationTile {
    /// Paint the cell in order, using the same resources as the enclosing page.
    pub fn items(&self) -> impl ExactSizeIterator<Item = PublicationItem<'_>> + '_ {
        self.items.iter().map(Mark::view)
    }
}

impl std::fmt::Debug for PublicationTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationTile")
            .field("size", &self.size)
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

/// A resolved pen in the current user space. All lengths, including dash
/// lengths originally specified in multiples of the pen width, are CSS px.
#[derive(Debug, Clone)]
pub struct PublicationStroke {
    /// Stroke width.
    pub width: f64,
    /// Endpoint cap.
    pub cap: LineCap,
    /// Corner join.
    pub join: LineJoin,
    /// Maximum miter length as a multiple of width.
    pub miter_limit: f64,
    /// Alternating on and off lengths. Empty denotes a continuous line.
    pub dashes: Vec<f64>,
    /// Distance into the cycle at the start of each contour.
    pub dash_offset: f64,
}

impl PublicationStroke {
    // Skip empty butt runs before curve inversion. Keep the unmodified
    // cycle on the public stroke and in devices with native dash support.
    pub(in crate::output) fn dash_ink(
        &self,
        path: &kurbo::BezPath,
        measure: impl FnMut(&kurbo::BezPath) -> Result<InkExtent>,
    ) -> Result<InkExtent> {
        use crate::render::ink::dash_ink;
        if self.cap != LineCap::Butt || !self.dashes.iter().step_by(2).any(|&d| d == 0.) {
            return dash_ink(path, self.dash_offset, &self.dashes, measure);
        }
        let mut cycle = crate::render::vector::compact_butt_dashes(self.dashes.clone());
        if cycle[0] > 0. {
            return dash_ink(path, self.dash_offset, &cycle, measure);
        }
        if cycle.len() == 2 {
            return Ok(InkExtent::Empty);
        }
        // Merge a leading space across the cycle boundary, moving the
        // origin forward by its length. kurbo normalizes negative phases.
        let space = cycle[1];
        *cycle.last_mut().expect("nonempty cycle") += space;
        dash_ink(path, self.dash_offset - space, &cycle[2..], measure)
    }

    pub(super) fn solid(width: f64) -> Self {
        Self {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: POLYGON_MITER_LIMIT,
            dashes: Vec::new(),
            dash_offset: 0.,
        }
    }
}

pub(super) fn poly(points: &[CanonicalPoint], closed: bool) -> Result<PublicationPath> {
    Path2D::from_points(points.iter().map(|p| (p.x.value(), p.y.value())), closed).map(Into::into)
}

impl Builder {
    fn paint(&mut self, paint: &CanonicalSvgPaint) -> Result<PublicationPaint> {
        use CanonicalSvgPaint as P;
        Ok(match paint {
            P::Solid(color) => PublicationPaint::Solid(*color),
            P::Linear {
                x1,
                y1,
                x2,
                y2,
                user_space,
                spread,
                stops,
                transform,
            } => PublicationPaint::Linear {
                start: (*x1, *y1),
                end: (*x2, *y2),
                user_space: *user_space,
                spread: *spread,
                stops: stops.clone(),
                transform: *transform,
            },
            P::Radial {
                cx,
                cy,
                r,
                fx,
                fy,
                user_space,
                spread,
                stops,
                transform,
            } => PublicationPaint::Radial {
                center: (*cx, *cy),
                radius: *r,
                focus: fx.zip(*fy),
                user_space: *user_space,
                spread: *spread,
                stops: stops.clone(),
                transform: *transform,
            },
            P::Hatch {
                angle,
                spacing,
                width,
                color,
                background,
                origin,
                transform,
            } => PublicationPaint::Hatch {
                angle: *angle,
                spacing: *spacing,
                width: *width,
                color: *color,
                background: *background,
                origin: *origin,
                transform: *transform,
            },
            P::Tile {
                width,
                height,
                origin,
                transform,
                image_resource,
                paths,
            } => {
                let start = self.items.len();
                if let Some(uri) = image_resource {
                    let image = self.resource(uri, None)?;
                    self.push(Op::Image(
                        image,
                        Rect::new(0., 0., *width, *height)?,
                        ImageRendering::Auto,
                    ))?;
                }
                for op in paths {
                    use crate::render::vector::TileOp;
                    crate::operation::check()?;
                    match op {
                        TileOp::Begin(alpha) => self.push(Op::Group(
                            *alpha,
                            crate::style::BlendMode::Normal,
                            crate::style::Isolation::Auto,
                        ))?,
                        TileOp::Draw(batch) => {
                            for path in batch {
                                self.vector(path)?;
                            }
                        }
                        TileOp::End => self.push(Op::Pop)?,
                    }
                }
                PublicationPaint::Tile(PublicationTile {
                    size: (*width, *height),
                    origin: *origin,
                    transform: *transform,
                    items: self.items.split_off(start),
                })
            }
        })
    }

    pub(super) fn vector(&mut self, vector: &CanonicalVectorPath) -> Result<()> {
        if vector.contour.native.is_empty() || (vector.fill.is_none() && vector.stroke.is_none()) {
            return Ok(());
        }
        let path = PublicationPath(vector.contour.native.clone());
        // The fill and outline share one marker. Attribute its outer extent
        // to the first visible paint, including stroke-only markers.
        let mut marker = if vector.contour.is_marker {
            vector.contour.native.bounds().map(|(x0, y0, x1, y1)| {
                let mut w = x1 - x0;
                let mut h = y1 - y0;
                if vector.fill.is_none() {
                    if let Some(stroke) = &vector.stroke {
                        w += stroke.width;
                        h += stroke.width;
                    }
                }
                super::build::MarkOrigin::ScatterMarker(w.max(h))
            })
        } else {
            None
        };
        if let Some(fill) = &vector.fill {
            let paint = self.paint(fill)?;
            if let Some(origin) = marker.take_if(|_| fill.visible()) {
                self.next_mark = origin;
            }
            self.push(Op::Fill(path.clone(), paint, vector.fill_rule, false))?;
        }
        if let Some(pen) = &vector.stroke {
            let mut style = PublicationStroke {
                width: pen.width,
                cap: pen.cap,
                join: pen.join,
                miter_limit: pen.miter_limit,
                dashes: Vec::new(),
                dash_offset: pen.dashoffset,
            };
            if let Some(arr) = &pen.dasharray {
                if let Some(gap) = &pen.gap_paint {
                    let (dashes, dash_offset) =
                        gap_cycle(&arr.lengths, pen.dashoffset).unwrap_or_default();
                    let paint = self.paint(gap)?;
                    if let Some(origin) = marker.take_if(|_| gap.visible()) {
                        self.next_mark = origin;
                    }
                    self.push(Op::Stroke(
                        path.clone(),
                        paint,
                        PublicationStroke {
                            cap: LineCap::Butt,
                            dashes,
                            dash_offset,
                            ..style
                        },
                    ))?;
                }
                style.dashes = arr.lengths.to_vec();
            }
            let paint = self.paint(&pen.paint)?;
            if let Some(origin) = marker {
                self.next_mark = origin;
            }
            self.push(Op::Stroke(path, paint, style))?;
        }
        Ok(())
    }

    pub(super) fn shape(
        &mut self,
        path: PublicationPath,
        color: Color,
        crisp: bool,
        outline: Option<(Color, f64)>,
    ) -> Result<()> {
        self.push(Op::Fill(
            path.clone(),
            PublicationPaint::Solid(color),
            FillRule::NonZero,
            crisp,
        ))?;
        if let Some((stroke, width)) = outline.filter(|(_, w)| *w > 0.) {
            self.push(Op::Stroke(
                path,
                PublicationPaint::Solid(stroke),
                PublicationStroke::solid(width),
            ))?;
        }
        Ok(())
    }

    pub(super) fn polygon(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalFillStyle,
    ) -> Result<()> {
        let path = poly(points, true)?;
        let fill_paint = match style.hatch.as_deref() {
            Some(hatch) => PublicationPaint::Hatch {
                angle: hatch.angle,
                spacing: hatch.spacing,
                width: hatch.width,
                color: hatch.color,
                background: hatch.background,
                origin: hatch.origin,
                transform: None,
            },
            None => PublicationPaint::Solid(style.color),
        };
        if !style.stroke_inside {
            self.push(Op::Fill(
                path.clone(),
                fill_paint,
                FillRule::NonZero,
                style.crisp_edges,
            ))?;
            let width = style.stroke_width.value();
            if width > 0. {
                self.push(Op::Stroke(
                    path,
                    PublicationPaint::Solid(style.stroke),
                    PublicationStroke::solid(width),
                ))?;
            }
            return Ok(());
        }
        self.push(Op::Fill(
            path,
            fill_paint,
            FillRule::NonZero,
            style.crisp_edges,
        ))?;
        if style.stroke.get_alpha() <= 0.0 || style.stroke_width.units() == 0 {
            return Ok(());
        }
        if let Some(geometry) =
            crate::render::primitives::inner_stroke_geometry(points, style.stroke_width)?
        {
            let rule = if geometry.inner.is_some() {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            };
            self.next_mark = super::build::MarkOrigin::InnerStroke(style.stroke_width.value());
            let result = self.push(Op::Fill(
                PublicationPath(std::sync::Arc::new(geometry.path()?)),
                PublicationPaint::Solid(style.stroke),
                rule,
                style.crisp_edges,
            ));
            self.next_mark = super::build::MarkOrigin::Ordinary;
            result?;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "maps all five center-indexed CanonicalMarkers variants to frozen page paint ops"
    )]
    pub(super) fn scatter(&mut self, scatter: &CanonicalScatter) -> Result<()> {
        let outline = scatter.outline.map(|(color, width)| (color, width.value()));
        let fill_visible = scatter.color.get_alpha() > 0.0;
        let stroke_visible =
            outline.is_some_and(|(color, width)| color.get_alpha() > 0.0 && width > 0.0);
        let mut emit = |path: PublicationPath, size: f64| -> Result<()> {
            if fill_visible {
                self.next_mark = super::build::MarkOrigin::ScatterMarker(size);
            }
            self.push(Op::Fill(
                path.clone(),
                PublicationPaint::Solid(scatter.color),
                FillRule::NonZero,
                false,
            ))?;
            if let Some((stroke, width)) = outline.filter(|(_, w)| *w > 0.) {
                if !fill_visible && stroke_visible {
                    self.next_mark = super::build::MarkOrigin::ScatterMarker(size);
                }
                self.push(Op::Stroke(
                    path,
                    PublicationPaint::Solid(stroke),
                    PublicationStroke::solid(width),
                ))?;
            }
            self.next_mark = super::build::MarkOrigin::Ordinary;
            Ok(())
        };
        match &scatter.markers {
            CanonicalMarkers::Circles { points, radius } => {
                let diameter = 2.0 * radius.value();
                for &point in points {
                    let pt = point.value();
                    let path = Path2D::circle(pt.x, pt.y, radius.value())?;
                    emit(path.into(), diameter)?;
                }
            }
            CanonicalMarkers::HollowCircles {
                points,
                centerline_radius,
                stroke_width,
                ..
            } => {
                let sw = stroke_width.value();
                if sw <= 0.0 {
                    return Ok(());
                }
                let rc = centerline_radius.value();
                let outer_diameter = 2.0 * (rc + 0.5 * sw);
                let pen = PublicationStroke {
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    ..PublicationStroke::solid(sw)
                };
                for &point in points {
                    let pt = point.value();
                    let path = Path2D::circle(pt.x, pt.y, rc)?;
                    if fill_visible {
                        self.next_mark = super::build::MarkOrigin::ScatterMarker(outer_diameter);
                    }
                    self.push(Op::Stroke(
                        path.into(),
                        PublicationPaint::Solid(scatter.color),
                        pen.clone(),
                    ))?;
                    self.next_mark = super::build::MarkOrigin::Ordinary;
                }
            }
            CanonicalMarkers::Polygons {
                points,
                shape,
                radius,
            } => {
                let offsets =
                    crate::render::coordinates::BuiltinPolygonOffsets::top_down(*shape, *radius);
                for &point in points {
                    let (verts, len) = offsets.materialize(point);
                    let slice = &verts[..len];
                    let mut min_x = f64::INFINITY;
                    let mut max_x = f64::NEG_INFINITY;
                    let mut min_y = f64::INFINITY;
                    let mut max_y = f64::NEG_INFINITY;
                    for pt in slice {
                        let x = pt.x.value();
                        let y = pt.y.value();
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                    let extent = (max_x - min_x).max(max_y - min_y);
                    emit(poly(slice, true)?, extent)?;
                }
            }
            CanonicalMarkers::HollowPolygons {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if sw <= 0.0 {
                    return Ok(());
                }
                let offsets =
                    crate::render::coordinates::BuiltinPolygonOffsets::top_down(*shape, *radius);
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "origin-relative half-quanta bounds of u32 radius fit binary64 exactness"
                )]
                let extent = crate::render::geometry::builtin_polygon_batch_half_extents(
                    offsets,
                    false,
                    stroke_width.units(),
                )?
                .map_or(0.0, |[min_dx, max_dx, min_dy, max_dy]| {
                    let w = (max_dx - min_dx) as f64 / 2048.0;
                    let h = (max_dy - min_dy) as f64 / 2048.0;
                    w.max(h)
                });
                let pen = PublicationStroke::solid(sw);
                for &point in points {
                    let (verts, len) = offsets.materialize(point);
                    let slice = &verts[..len];
                    if fill_visible {
                        self.next_mark = super::build::MarkOrigin::ScatterMarker(extent);
                    }
                    self.push(Op::Stroke(
                        poly(slice, true)?,
                        PublicationPaint::Solid(scatter.color),
                        pen.clone(),
                    ))?;
                    self.next_mark = super::build::MarkOrigin::Ordinary;
                }
            }
            CanonicalMarkers::OpenStrokes {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if sw <= 0.0 {
                    return Ok(());
                }
                let offsets =
                    crate::render::coordinates::BuiltinOpenStrokeOffsets::top_down(*shape, *radius);
                let outer_w = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                    offsets.max_x() - offsets.min_x(),
                )
                .value()
                    + sw;
                let outer_h = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                    offsets.max_y() - offsets.min_y(),
                )
                .value()
                    + sw;
                let extent = outer_w.max(outer_h);
                let pen = PublicationStroke {
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    ..PublicationStroke::solid(sw)
                };
                for &point in points {
                    let mut path = Path2D::new();
                    for &((ox0, oy0), (ox1, oy1)) in offsets.as_slice() {
                        let x0 = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                            point.x + ox0,
                        )
                        .value();
                        let y0 = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                            point.y + oy0,
                        )
                        .value();
                        let x1 = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                            point.x + ox1,
                        )
                        .value();
                        let y1 = crate::render::coordinates::CanonicalCoordinate::from_quanta(
                            point.y + oy1,
                        )
                        .value();
                        path = path.move_to(x0, y0)?.line_to(x1, y1)?;
                    }
                    if fill_visible {
                        self.next_mark = super::build::MarkOrigin::ScatterMarker(extent);
                    }
                    self.push(Op::Stroke(
                        path.into(),
                        PublicationPaint::Solid(scatter.color),
                        pen.clone(),
                    ))?;
                    self.next_mark = super::build::MarkOrigin::Ordinary;
                }
            }
        }
        Ok(())
    }

    pub(super) fn gradient(&mut self, gradient: &CanonicalGradientFill) -> Result<()> {
        let paint = PublicationPaint::Linear {
            start: (gradient.start.x.value(), gradient.start.y.value()),
            end: (gradient.end.x.value(), gradient.end.y.value()),
            user_space: true,
            spread: SpreadMode::Pad,
            transform: None,
            stops: crate::data::source::collect_source(
                gradient
                    .stops
                    .iter()
                    .map(|stop| ColorStop::new(stop.offset.value(), stop.color)),
            )?,
        };
        self.push(Op::Fill(
            super::build::rect_path(Rect::from_canonical(gradient.bounds)?)?,
            paint,
            FillRule::NonZero,
            false,
        ))
    }
}
