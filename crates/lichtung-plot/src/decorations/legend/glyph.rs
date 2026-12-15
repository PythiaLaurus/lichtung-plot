//! A glyph is a single native paint operation. Scientific keys project their
//! role slots; literal keys retain the author's complete back-to-front sequence.

use super::{
    FillStyle, LegendCall, LegendMetrics, LineStyle, Point2D, PointStyle, ResolvedGuideKey,
};
use crate::composition::{
    FixedSource, ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PlacedContent,
};
use crate::guides::symbol::{check_pattern, check_shape, key_size_eq, KeySize, SymbolPart};
use crate::style::StyleOverride;
use crate::theme::ResolvedTheme;
use crate::{Color, Error, Result};

#[derive(Debug, Clone)]
pub(super) enum Glyph {
    Fill(FillStyle),
    Line(LineStyle),
    Point(PointStyle),
    Image(ImageGlyph),
}

#[derive(Debug, Clone)]
pub(super) struct ImageGlyph {
    asset: ImageAsset,
    fit: ObjectFit,
    position: ObjectPosition,
    key_size: KeySize,
}

impl ImageGlyph {
    fn frame_size(&self, metrics: &LegendMetrics) -> Result<(f64, f64)> {
        let size = match self.key_size {
            KeySize::Native => {
                let half_height = metrics.font_size * 0.32;
                (metrics.handle_w, half_height * 2.0)
            }
            KeySize::Intrinsic => self.asset.complete_intrinsic_size().ok_or_else(|| {
                Error::Data(
                    "intrinsic legend image key_size requires an image with intrinsic CSS width and height"
                        .into(),
                )
            })?,
            KeySize::Explicit { width, height } => (width, height),
        };
        if ![size.0, size.1]
            .into_iter()
            .all(|value| value.is_finite() && value > 0.)
        {
            return Err(Error::Data(
                "legend image key_size dimensions must be finite and positive".into(),
            ));
        }
        Ok(size)
    }

    fn content(&self, metrics: &LegendMetrics, center: Point2D) -> Result<PlacedContent> {
        let (width, height) = self.frame_size(metrics)?;
        // Legend coordinates are y-up; this stored frame is top-down around
        // zero, ready for the backend's root-height translation at draw time.
        let frame = crate::layout::Rect::new(
            center.x - width / 2.,
            -(center.y + height / 2.),
            width,
            height,
        )?;
        PlacedContent::boxed(
            FixedSource::Image(self.asset.clone()),
            frame,
            self.fit,
            self.position,
            ImageRendering::Auto,
        )
    }
}

impl PartialEq for ImageGlyph {
    fn eq(&self, other: &Self) -> bool {
        self.asset.same_asset(&other.asset)
            && self.fit == other.fit
            && self.position == other.position
            && key_size_eq(&self.key_size, &other.key_size)
    }
}

impl PartialEq for Glyph {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fill(a), Self::Fill(b)) => super::optional_fill_style_eq(Some(a), Some(b)),
            (Self::Line(a), Self::Line(b)) => super::optional_line_style_eq(Some(a), Some(b)),
            (Self::Point(a), Self::Point(b)) => super::optional_point_style_eq(Some(a), Some(b)),
            (Self::Image(a), Self::Image(b)) => a == b,
            _ => false,
        }
    }
}

impl Glyph {
    pub(super) fn resolve(part: &SymbolPart, theme: &ResolvedTheme) -> Result<Self> {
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
                    StyleOverride::Inherited => primary.get_outline(),
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(paint) => Some(paint),
                };
                Self::Point(PointStyle {
                    color: paint(*color, primary.get_fill_alpha()),
                    radius: radius.unwrap_or_else(|| points.get_radii().get_scatter()),
                    shape,
                    outline: outline.map(crate::theme::PointOutlineTheme::backend_style),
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
            SymbolPart::Image {
                asset,
                fit,
                position,
                key_size,
            } => Self::Image(ImageGlyph {
                asset: asset.clone(),
                fit: *fit,
                position: *position,
                key_size: *key_size,
            }),
        })
    }

    /// Alpha affects visible ink, never structural key occupancy.
    fn occupy(&mut self) {
        match self {
            Self::Fill(style) => {
                style.color = style.color.with_alpha(1.);
                style.stroke = style.stroke.with_alpha(1.);
            }
            Self::Line(style) => style.color = style.color.with_alpha(1.),
            Self::Point(style) => {
                style.color = style.color.with_alpha(1.);
                if let Some(outline) = &mut style.outline {
                    outline.color = outline.color.with_alpha(1.);
                }
            }
            Self::Image(_) => {}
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
            Self::Line(style) => LegendCall::Line(
                [Point2D::new(left, center.y), Point2D::new(right, center.y)],
                style,
                address,
            ),
            Self::Point(style) => LegendCall::Point([center], style, address),
            Self::Image(image) => LegendCall::Image(image.content(metrics, center)?, address),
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
                Glyph::Image(_) => round.observe_legend_glyph(None, None, None)?,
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
                    if self.ordered.len() == 1 && style.stroke_width == 0. =>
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
