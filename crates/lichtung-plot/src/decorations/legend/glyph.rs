//! A glyph is a single native paint operation. Scientific keys project their
//! role slots; literal keys retain the author's complete back-to-front sequence.

use std::sync::Arc;

use super::{
    FillStyle, LegendCall, LegendMetrics, LineStyle, Point2D, PointStyle, ResolvedGuideKey,
};
use crate::composition::{fitted_object_size, FixedSource, ImageRendering, PlacedContent};
use crate::coordinates::Affine2D;
use crate::font::canonical::OperationContext;
use crate::guides::symbol::{
    check_pattern, check_shape, BuildCallback, ImagePart, KeySize, KeySpec, SymbolPart,
};
use crate::layout::Rect;
use crate::orchestrator::elements_draw::DrawOp;
use crate::render::backend::Backend;
use crate::style::{FillRule, StyleOverride};
use crate::theme::ResolvedTheme;
use crate::{Color, Error, Result};

#[derive(Debug, Clone)]
pub(super) enum Glyph {
    Fill(FillStyle),
    Line(LineStyle),
    Point(PointStyle),
    Image(ImagePart),
    Build(BuildGlyph),
}

#[derive(Debug, Clone)]
pub(super) struct BuildGlyph {
    callback: BuildCallback,
    content: Arc<crate::decorations::legend::build::BuildContent>,
    key: KeySpec,
}

impl PartialEq for BuildGlyph {
    fn eq(&self, other: &Self) -> bool {
        self.callback == other.callback && self.key == other.key
    }
}

impl KeySpec {
    fn frame_size(
        &self,
        metrics: &LegendMetrics,
        intrinsic: Option<(f64, f64)>,
        missing: &'static str,
    ) -> Result<(f64, f64)> {
        let size = match self.key_size {
            KeySize::Native => {
                let half_height = metrics.font_size * 0.32;
                (metrics.handle_w, half_height * 2.0)
            }
            KeySize::Intrinsic => intrinsic.ok_or_else(|| Error::Data(missing.into()))?,
            KeySize::Explicit { width, height } => (width, height),
        };
        if ![size.0, size.1]
            .into_iter()
            .all(|value| value.is_finite() && value > 0.)
        {
            return Err(Error::Data(
                "legend key_size dimensions must be finite and positive".into(),
            ));
        }
        Ok(size)
    }

    fn placement(
        &self,
        metrics: &LegendMetrics,
        center: Point2D,
        intrinsic: Option<(f64, f64)>,
        missing: &'static str,
    ) -> Result<(Rect, Option<Rect>)> {
        let (width, height) = self.frame_size(metrics, intrinsic, missing)?;
        let frame = Rect::new(
            center.x - width / 2.,
            -(center.y + height / 2.),
            width,
            height,
        )?;
        let object = match intrinsic {
            Some(natural) => {
                let (object_width, object_height) =
                    fitted_object_size(natural, natural.0 / natural.1, (width, height), self.fit)?;
                let (dx, dy) = self
                    .position
                    .offset((width - object_width, height - object_height));
                Some(Rect::new(
                    frame.left() + dx,
                    frame.top() + dy,
                    object_width,
                    object_height,
                )?)
            }
            None => None,
        };
        Ok((frame, object))
    }
}

impl ImagePart {
    fn content(&self, metrics: &LegendMetrics, center: Point2D) -> Result<PlacedContent> {
        let asset = &self.input()?.asset;
        let natural = asset.complete_intrinsic_size();
        let (width, height) = self.key.frame_size(
            metrics,
            natural,
            "intrinsic legend image key_size requires an image with intrinsic CSS width and height",
        )?;
        // Legend coordinates are y-up; this stored frame is top-down around
        // zero, ready for the backend's root-height translation at draw time.
        let frame = Rect::new(
            center.x - width / 2.,
            -(center.y + height / 2.),
            width,
            height,
        )?;
        PlacedContent::boxed(
            FixedSource::Image(asset.clone()),
            frame,
            self.key.fit,
            self.key.position,
            ImageRendering::Auto,
        )
    }
}

impl BuildGlyph {
    fn detached(&self) -> Self {
        Self {
            callback: self.callback.detached(),
            content: Arc::clone(&self.content),
            key: self.key.clone(),
        }
    }

    fn call(&self, metrics: &LegendMetrics, center: Point2D) -> Result<BuildCall> {
        let intrinsic = self.content.intrinsic;
        let natural = intrinsic.map(|bounds| (bounds.width(), bounds.height()));
        let (frame, object) = self.key.placement(
            metrics,
            center,
            natural,
            "intrinsic legend build key_size requires visible local ink or an explicit viewport",
        )?;
        let Some(intrinsic) = intrinsic else {
            return Ok(BuildCall {
                ops: Arc::from([]),
                frame,
            });
        };
        let Some(object) = object else {
            return Ok(BuildCall {
                ops: Arc::from([]),
                frame,
            });
        };
        if intrinsic.width() <= 0.0 || intrinsic.height() <= 0.0 {
            return Ok(BuildCall {
                ops: Arc::from([]),
                frame,
            });
        }
        let sx = object.width() / intrinsic.width();
        let sy = object.height() / intrinsic.height();
        let tx = object.left() - intrinsic.left() * sx;
        let ty = object.top() - intrinsic.top() * sy;
        if ![sx, sy, tx, ty].into_iter().all(f64::is_finite) || sx <= 0.0 || sy <= 0.0 {
            return Err(Error::Render(
                "legend build key framing affine must be finite with positive scale".into(),
            ));
        }
        let affine = Affine2D::matrix(sx, 0.0, 0.0, sy, tx, ty)?;
        let ops = crate::decorations::legend::build::fitted_build_ops(&self.content, affine)?;
        if ops.is_empty() {
            return Ok(BuildCall {
                ops: Arc::from([]),
                frame,
            });
        }
        let frame_path = crate::elements::Path2D::rect(
            frame.left(),
            frame.top(),
            frame.width(),
            frame.height(),
        )?;
        let mut wrapped = Vec::new();
        crate::data::source::reserve_source(&mut wrapped, ops.len() + 4)?;
        wrapped.push(DrawOp::BeginPathClip {
            contour: frame_path.into(),
            fill_rule: FillRule::NonZero,
        });
        if self.content.clip_to_viewport {
            let object_path = crate::elements::Path2D::rect(
                object.left(),
                object.top(),
                object.width(),
                object.height(),
            )?;
            wrapped.push(DrawOp::BeginPathClip {
                contour: object_path.into(),
                fill_rule: FillRule::NonZero,
            });
        }
        wrapped.extend(ops);
        if self.content.clip_to_viewport {
            wrapped.push(DrawOp::EndClip);
        }
        wrapped.push(DrawOp::EndClip);
        Ok(BuildCall {
            ops: wrapped.into(),
            frame,
        })
    }
}

#[derive(Debug)]
pub(crate) struct BuildCall {
    ops: Arc<[DrawOp]>,
    frame: Rect,
}

impl BuildCall {
    pub(crate) fn frame(&self) -> Rect {
        self.frame
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        if self.ops.is_empty() {
            return Ok(());
        }
        backend.draw_legend_ops_math(&self.ops)
    }
}

impl PartialEq for Glyph {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fill(a), Self::Fill(b)) => super::optional_fill_style_eq(Some(a), Some(b)),
            (Self::Line(a), Self::Line(b)) => super::optional_line_style_eq(Some(a), Some(b)),
            (Self::Point(a), Self::Point(b)) => super::optional_point_style_eq(Some(a), Some(b)),
            (Self::Image(a), Self::Image(b)) => a == b,
            (Self::Build(a), Self::Build(b)) => a == b,
            _ => false,
        }
    }
}

impl Glyph {
    pub(super) fn detached(&self) -> Self {
        match self {
            Self::Fill(style) => Self::Fill(style.clone()),
            Self::Line(style) => Self::Line(style.clone()),
            Self::Point(style) => Self::Point(style.clone()),
            Self::Image(part) => Self::Image(part.clone()),
            Self::Build(build) => Self::Build(build.detached()),
        }
    }

    pub(super) fn resolve(
        part: &SymbolPart,
        theme: &ResolvedTheme,
        operation: Option<&OperationContext>,
    ) -> Result<Self> {
        let marks = &theme.marks;
        let paint = |color: Option<Color>, alpha| {
            color.unwrap_or_else(|| Color::from(marks.get_accents().seeds()[0]).with_alpha(alpha))
        };
        Ok(match part {
            SymbolPart::Point {
                color,
                shape,
                radius,
                outline,
            } => {
                let points = marks.get_points();
                let primary = points.get_primary();
                let shape = shape.clone().unwrap_or_else(|| primary.get_shape());
                check_shape(&shape)?;
                let outline = match outline {
                    StyleOverride::Inherited => {
                        primary.resolved_outline(true, theme.known_legend_background(false))
                    }
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(paint) => Some(paint.backend_style()),
                };
                Self::Point(PointStyle {
                    color: color.unwrap_or_else(|| Color::from(marks.get_accents().seeds()[0])),
                    radius: radius.unwrap_or_else(|| points.get_radii().get_scatter()),
                    shape,
                    outline,
                })
            }
            SymbolPart::Line {
                color,
                width,
                pattern,
            } => {
                let series = marks.get_data_lines().get_series_line();
                let pattern = pattern.clone().unwrap_or_else(|| series.get_pattern());
                check_pattern(&pattern)?;
                Self::Line(LineStyle {
                    color: paint(*color, series.get_alpha()),
                    width: width.unwrap_or_else(|| series.get_width()),
                    pattern,
                })
            }
            SymbolPart::Fill { color, outline } => {
                let body = marks.get_fills().get_bodies().get_bar_body();
                let color = paint(*color, body.get_fill_alpha());
                Self::Fill(match outline {
                    StyleOverride::Inherited => FillStyle {
                        color,
                        ..body.backend_style((color.red(), color.green(), color.blue()))
                    },
                    StyleOverride::Disabled => FillStyle::new(color, Color::TRANSPARENT, 0.),
                    StyleOverride::Set(stroke) => stroke.backend_style(color),
                })
            }
            SymbolPart::Image(image) => Self::Image(image.clone()),
            SymbolPart::Build(build) => {
                let source =
                    crate::decorations::legend::build::evaluate_build(&build.callback, operation)?;
                let content = Arc::new(crate::decorations::legend::build::prepare_build(
                    source, theme, operation,
                )?);
                if matches!(build.key.key_size, KeySize::Intrinsic) && content.intrinsic.is_none() {
                    return Err(Error::Data(
                        "intrinsic legend build key_size requires visible local ink or an explicit viewport"
                            .into(),
                    ));
                }
                Self::Build(BuildGlyph {
                    callback: build.callback.clone(),
                    content,
                    key: build.key.clone(),
                })
            }
        })
    }

    /// Alpha affects visible ink, never structural key occupancy.
    fn occupy(&mut self) {
        match self {
            Self::Fill(style) => {
                style.color = style.color.with_alpha(1.);
                style.stroke = style.stroke.with_alpha(1.);
                if let Some(hatch) = &mut style.hatch {
                    hatch.color = hatch.color.with_alpha(1.);
                    if let Some(bg) = &mut hatch.background {
                        *bg = bg.with_alpha(1.);
                    }
                }
            }
            Self::Line(style) => style.color = style.color.with_alpha(1.),
            Self::Point(style) => {
                style.color = style.color.with_alpha(1.);
                if let Some(outline) = &mut style.outline {
                    outline.color = outline.color.with_alpha(1.);
                }
            }
            Self::Image(_) | Self::Build(_) => {}
        }
    }

    fn call(
        self,
        metrics: &LegendMetrics,
        center: Point2D,
        address: Option<KeyAddress>,
    ) -> Result<LegendCall> {
        let half_width = metrics.handle_w / 2.;
        let left = center.x - half_width;
        let right = center.x + half_width;
        Ok(match self {
            Self::Fill(style) => {
                let half_height = metrics.font_size * 0.32;
                let bottom = center.y - half_height;
                let top = center.y + half_height;
                let points = [
                    Point2D::new(left, bottom),
                    Point2D::new(right, bottom),
                    Point2D::new(right, top),
                    Point2D::new(left, top),
                ];
                LegendCall::Fill(points, style, address)
            }
            Self::Line(style) => {
                let half_width = metrics.line_handle_w / 2.;
                LegendCall::Line(
                    [
                        Point2D::new(center.x - half_width, center.y),
                        Point2D::new(center.x + half_width, center.y),
                    ],
                    style,
                    address,
                )
            }
            Self::Point(style) => LegendCall::Point([center], style, address),
            Self::Image(image) => LegendCall::Image(image.content(metrics, center)?, address),
            Self::Build(build) => LegendCall::Build(build.call(metrics, center)?, address),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct KeyAddress {
    section: usize,
    index: usize,
    part: usize,
}

impl KeyAddress {
    pub(super) fn hit(self, color: Color, outline: Option<Color>) -> super::GuideHit {
        let Self {
            section,
            index,
            part,
        } = self;
        super::GuideHit::Symbol {
            section,
            index,
            part,
            color,
            outline,
        }
    }

    pub(super) fn image_hit(self) -> super::GuideHit {
        let Self {
            section,
            index,
            part,
        } = self;
        super::GuideHit::Image {
            section,
            index,
            part,
        }
    }

    pub(super) fn custom_hit(self) -> super::GuideHit {
        let Self {
            section,
            index,
            part,
        } = self;
        super::GuideHit::Custom {
            section,
            index,
            part,
        }
    }
}

impl ResolvedGuideKey {
    fn parts(&self) -> impl Iterator<Item = Glyph> + '_ {
        self.ordered
            .iter()
            .cloned()
            .chain(self.fill.iter().cloned().map(Glyph::Fill))
            .chain(self.line.iter().cloned().map(Glyph::Line))
            .chain(self.point.iter().cloned().map(Glyph::Point))
    }

    pub(super) fn observe(&self, round: &mut crate::layout::kernel::FeedbackRound) -> Result<()> {
        if self.ordered.is_empty() {
            return round.observe_legend_glyph(
                self.point.as_ref(),
                self.line.as_ref(),
                self.fill.as_ref(),
            );
        }
        for part in self.ordered.iter() {
            crate::operation::check()?;
            match part {
                Glyph::Fill(style) => round.observe_legend_glyph(None, None, Some(style))?,
                Glyph::Line(style) => round.observe_legend_glyph(None, Some(style), None)?,
                Glyph::Point(style) => round.observe_legend_glyph(Some(style), None, None)?,
                Glyph::Image(_) | Glyph::Build(_) => {
                    round.observe_legend_glyph(None, None, None)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn glyph_ink(
        &self,
        metrics: &LegendMetrics,
    ) -> Result<crate::render::geometry::GeometryBox> {
        let half_width = metrics.handle_w / 2.;
        let half_height = metrics.font_size * 0.32;
        let mut bounds = crate::render::geometry::GeometryBox {
            left: -half_width,
            right: half_width,
            bottom: -half_height,
            top: half_height,
            weight: 1.,
        };
        for mut part in self.parts() {
            crate::operation::check()?;
            part.occupy();
            let mut ink = crate::render::geometry::GeometrySnapshot::new();
            part.call(metrics, Point2D::new(0., 0.), None)?
                .geometry(&mut ink)?;
            for &fragment in ink.bounds() {
                bounds = bounds.union(fragment);
            }
        }
        Ok(bounds)
    }

    /// Measure nominal key box and full structural extents across both CSS-quantum parities.
    pub(super) fn bare_symbol_ink(
        &self,
        metrics: &LegendMetrics,
    ) -> Result<crate::render::geometry::GeometryBox> {
        let mut bounds = self.glyph_ink(metrics)?;
        let shift = super::measurement::pixels(1);
        for mut part in self.parts() {
            crate::operation::check()?;
            part.occupy();
            let mut ink = crate::render::geometry::GeometrySnapshot::new();
            part.call(metrics, Point2D::new(shift, shift), None)?
                .geometry(&mut ink)?;
            for fragment in ink.bounds() {
                bounds = bounds.union(crate::render::geometry::GeometryBox {
                    left: fragment.left - shift,
                    right: fragment.right - shift,
                    bottom: fragment.bottom - shift,
                    top: fragment.top - shift,
                    weight: fragment.weight,
                });
            }
        }
        Ok(bounds)
    }

    pub(super) fn transparent_sample(&self, target: crate::alpha::AlphaTarget) -> Option<Color> {
        use crate::alpha::AlphaTarget;
        let paint = match target {
            AlphaTarget::Point => self.point.as_ref().map(|s| s.color),
            AlphaTarget::Line => self.line.as_ref().map(|s| s.color),
            AlphaTarget::Fill => self
                .fill
                .as_ref()
                .map(|s| s.color)
                .or_else(|| self.line.as_ref().map(|s| s.color)),
        };
        paint.filter(|color| color.get_alpha() == 0.)
    }

    /// This frame has no data address and stays inside the nominal key box.
    pub(super) fn sample_frame(
        color: Color,
        metrics: &LegendMetrics,
        center: Point2D,
    ) -> LegendCall {
        let side = metrics.handle_w.min(0.64 * metrics.font_size);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "bounded by the measured key size"
        )]
        let width = (side * 0.1) as f32;
        let h = (side - f64::from(width)) / 2.;
        let points = [(-h, -h), (h, -h), (h, h), (-h, h)]
            .map(|(dx, dy)| Point2D::new(center.x + dx, center.y + dy));
        LegendCall::Fill(
            points,
            FillStyle::new(Color::TRANSPARENT, color.with_alpha(0.65), width),
            None,
        )
    }

    pub(super) fn visit_calls(
        &self,
        metrics: &LegendMetrics,
        center: Point2D,
        authored: Option<(usize, usize)>,
        mut emit: impl FnMut(LegendCall) -> Result<()>,
    ) -> Result<()> {
        for (part, glyph) in self.parts().enumerate() {
            crate::operation::check()?;
            let address = authored.map(|(section, index)| KeyAddress {
                section,
                index,
                part,
            });
            let call = glyph.call(metrics, center, address)?;
            // A lone, outline-free swatch retains the literal color-sample contract.
            match call {
                LegendCall::Fill(points, style, Some(KeyAddress { section, index, .. }))
                    if self.ordered.len() == 1
                        && style.stroke_width == 0.
                        && style.hatch.is_none() =>
                {
                    emit(LegendCall::Sample {
                        section,
                        index,
                        points,
                        style,
                    })?;
                }
                _ => emit(call)?,
            }
        }
        Ok(())
    }
}
