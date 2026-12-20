use std::collections::HashMap;
use std::sync::Arc;

use super::text::CachedGlyph;
use crate::composition::{FrozenBase, FrozenPlacement, ImageRendering, PlacedContent};
use crate::coordinates::Affine2D;
use crate::elements::Path2D;
use crate::font::canonical::{FaceIdentity, FrozenFontRegistry};
use crate::layout::Rect;
use crate::render::vector::{dash_cycle, CanonicalInlineImage};
use crate::style::{FillRule, LineCap, LineJoin};
use crate::{Error, Output, Result};

use super::capture::Command;
use super::paint::{poly, PublicationPaint, PublicationStroke};
use super::{Mark, Op, Page, PublicationFont, PublicationImage, PublicationPage, PublicationPath};

#[derive(Default, PartialEq)]
pub(super) enum TextOrder {
    #[default]
    Visual,
    Logical,
}

#[derive(Default, Clone, Copy)]
pub(super) enum MarkOrigin {
    #[default]
    Ordinary,
    Surface,
    ScatterMarker(f64),
}

#[derive(Default)]
pub(super) struct Builder {
    base: Option<usize>,
    node: Option<usize>,
    report: Option<crate::output::AccessibilityReport>,
    pub(super) transparent: bool,
    pub(super) text_order: TextOrder,
    pub(super) items: Vec<Mark>,
    pub(super) fonts: Vec<PublicationFont>,
    pub(super) images: Vec<PublicationImage>,
    pub(super) description: String,
    pub(super) glyphs: HashMap<(FaceIdentity, u16), CachedGlyph>,
    pub(super) diagnostic_names: bool,
    pub(super) source_assets: bool,
    layer: Option<Arc<str>>,
    depth: usize,
    root_clip: Option<PublicationPath>,
    implicit_clips: usize,
    pub(super) next_text_id: usize,
    pub(super) next_mark: MarkOrigin,
}

pub(super) fn matrix([a, b, c, d, tx, ty]: [f64; 6]) -> Result<Affine2D> {
    Affine2D::matrix(a, b, c, d, tx, ty)
}

pub(super) fn rect_path(rect: Rect) -> Result<PublicationPath> {
    Ok(Path2D::rect(rect.left(), rect.top(), rect.width(), rect.height())?.into())
}

impl Builder {
    pub(super) fn finish(mut self, output: &Output) -> Result<PublicationPage> {
        self.root_clip = Some(rect_path(output.scene().viewport()?)?);
        self.base = Some(0);
        self.output(output)?;
        if self.depth != 0 {
            return Err(Error::Render("unbalanced publication page".into()));
        }
        Ok(PublicationPage(Arc::new(Page {
            size: (output.width(), output.height()),
            physical: output.physical_size(),
            items: self.items,
            accessibility: output.accessibility().clone(),
            fonts: self.fonts,
            images: self.images,
            description: self.description,
        })))
    }

    pub(super) fn push(&mut self, op: Op) -> Result<()> {
        crate::operation::check()?;
        match &op {
            // A device already starts clipped to the page. Elide only an
            // exact repeat in root coordinates, never an inner mask or a
            // rectangle under a transform.
            Op::Clip(path, FillRule::NonZero)
                if self.depth == self.implicit_clips
                    && self.root_clip.as_ref().is_some_and(|root| path.0 == root.0) =>
            {
                self.depth += 1;
                self.implicit_clips += 1;
                return Ok(());
            }
            Op::Group(..) | Op::Transform(_) | Op::FixedTransform(_) | Op::Clip(..) => {
                self.depth += 1;
            }
            Op::Pop => {
                self.depth = self
                    .depth
                    .checked_sub(1)
                    .ok_or_else(|| Error::Render("unmatched publication pop".into()))?;
                if self.depth < self.implicit_clips {
                    self.implicit_clips -= 1;
                    return Ok(());
                }
            }
            _ => {}
        }
        self.items
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("publication marks: {e}").into()))?;
        let node = match &op {
            Op::Fill(..) | Op::Stroke(..) | Op::Image(..) | Op::GlyphRun(_) => self.node,
            _ => None,
        };
        let origin = match &op {
            Op::Fill(..) | Op::Stroke(..) => std::mem::take(&mut self.next_mark),
            _ => MarkOrigin::Ordinary,
        };
        let (marker_size, surface) = match origin {
            MarkOrigin::Ordinary => (None, false),
            MarkOrigin::Surface => (None, matches!(&op, Op::Fill(..))),
            MarkOrigin::ScatterMarker(size) => (Some(size), false),
        };
        self.items.push(Mark {
            node,
            layer: self.layer.clone(),
            marker_size,
            surface,
            op,
        });
        Ok(())
    }

    fn clip(&mut self, rect: Rect) -> Result<()> {
        self.push(Op::Clip(rect_path(rect)?, FillRule::NonZero))
    }

    fn output(&mut self, output: &Output) -> Result<()> {
        self.report = Some(output.accessibility().clone());
        let Some(plan) = output.scene().composition() else {
            return self.native(output, None, &[], None);
        };
        let (x, y) = plan.origin();
        let shifted = x != 0. || y != 0.;
        if shifted {
            self.push(Op::Transform(Affine2D::translate(x, y)?))?;
        }
        let items = plan.ordered_placements()?;
        let (inserts, overlays) =
            items.split_at(items.partition_point(|(_, item)| item.cut.is_some()));
        match &plan.base {
            FrozenBase::Image(base) => {
                self.node = self
                    .base
                    .zip(output.accessibility().image_base())
                    .map(|(a, b)| a + b);
                self.fixed(base)?;
            }
            FrozenBase::Native(base) => self.native(
                base,
                (plan.original != plan.extent).then_some(plan.original),
                inserts,
                Some(plan.extent),
            )?,
        }
        for (index, item) in overlays {
            self.placement(*index, item, plan.extent)?;
        }
        if shifted {
            self.push(Op::Pop)?;
        }
        Ok(())
    }

    // Closed cuts originate in the same buffers as the operands. In an
    // expanded composition only the original ranges inherit the old viewport.
    fn native(
        &mut self,
        output: &Output,
        viewport: Option<Rect>,
        inserts: &[(usize, &FrozenPlacement)],
        extent: Option<Rect>,
    ) -> Result<()> {
        let source = output.scene().native_outline_source()?;
        let fonts = source.fonts();
        let mut inserts = inserts.iter().peekable();
        for (index, buffer) in source.commands.buffers.iter().enumerate() {
            let mut names = source.paint_names(index);
            let mut rest = buffer.as_slice();
            while let Some((placement, item)) =
                inserts.next_if(|(_, p)| p.cut.is_some_and(|cut| cut.buffer == index))
            {
                let offset = item.cut.expect("closed paint insertion").offset;
                let (before, after) =
                    rest.split_at(rest.partition_point(|(start, _)| *start < offset));
                self.range(
                    before,
                    viewport,
                    fonts.as_deref(),
                    output.accessibility(),
                    (index, buffer.len() - rest.len()),
                    &mut names,
                )?;
                self.placement(*placement, item, extent.expect("composition extent"))?;
                rest = after;
            }
            self.range(
                rest,
                viewport,
                fonts.as_deref(),
                output.accessibility(),
                (index, buffer.len() - rest.len()),
                &mut names,
            )?;
        }
        if inserts.next().is_some() {
            return Err(Error::Render("missing native publication cut".into()));
        }
        Ok(())
    }

    fn placement(&mut self, index: usize, item: &FrozenPlacement, extent: Rect) -> Result<()> {
        let Some(clip) = item.clip() else {
            return Ok(());
        };
        if clip != extent {
            self.clip(clip)?;
        }
        let previous = self.layer.clone();
        if self.source_assets {
            self.layer = Some(format!("placement {index}").into());
        }
        self.node = self
            .base
            .zip(self.report.as_ref().and_then(|r| r.placement(index)))
            .map(|(a, b)| a + b);
        self.fixed(&item.content)?;
        self.layer = previous;
        if clip != extent {
            self.push(Op::Pop)?;
        }
        Ok(())
    }

    fn fixed(&mut self, content: &PlacedContent) -> Result<()> {
        if content.is_empty() {
            return Ok(());
        }
        let rect = content.object;
        self.clip(content.frame)?;
        if let Some(native) = content.native_output() {
            if rect != content.frame {
                self.clip(rect)?;
            }
            self.push(Op::FixedTransform(Affine2D::matrix(
                rect.width() / native.width(),
                0.,
                0.,
                rect.height() / native.height(),
                rect.left(),
                rect.top(),
            )?))?;
            let previous = (self.base, self.report.take(), self.node);
            self.base = self.node;
            self.output(native)?;
            (self.base, self.report, self.node) = previous;
            self.push(Op::Pop)?;
            if rect != content.frame {
                self.push(Op::Pop)?;
            }
        } else {
            let image = self.resource(content.asset_view()?, None)?;
            self.push(Op::Image(image, rect, content.rendering))?;
        }
        self.push(Op::Pop)
    }

    fn inline(&mut self, image: &CanonicalInlineImage) -> Result<()> {
        let resource = self.resource(&image.resource, image.deferred.as_ref())?;
        let (x, y) = if let Some(transform) = image.transform {
            self.push(Op::Transform(transform))?;
            (0., 0.)
        } else {
            (image.x, image.y)
        };
        let sampling = if image.pixelated {
            ImageRendering::CrispEdges
        } else {
            ImageRendering::Auto
        };
        self.push(Op::Image(
            resource,
            Rect::new(x, y, image.width, image.height)?,
            sampling,
        ))?;
        if image.transform.is_some() {
            self.push(Op::Pop)?;
        }
        Ok(())
    }

    fn range(
        &mut self,
        commands: &[(usize, Command)],
        viewport: Option<Rect>,
        fonts: Option<&FrozenFontRegistry>,
        report: &crate::output::AccessibilityReport,
        (buffer, first): (usize, usize),
        names: &mut impl FnMut(usize) -> Option<Arc<str>>,
    ) -> Result<()> {
        if commands.is_empty() {
            return Ok(());
        }
        if let Some(rect) = viewport {
            self.clip(rect)?;
        }
        let depth = self.depth;
        // Named layers are metadata only. They must not create extra isolation
        // or force polygon-only printers to handle graphics-state commands.
        let mut layers = Vec::new();
        for (i, (offset, cmd)) in commands.iter().enumerate() {
            self.node = self
                .base
                .zip(report.command(buffer, first + i))
                .map(|(a, b)| a + b);
            crate::operation::check()?;
            match cmd {
                Command::Layer(name) => {
                    layers.push((self.depth, self.layer.replace(Arc::from(name.as_str()))));
                }
                Command::End if layers.last().is_some_and(|(d, _)| *d == self.depth) => {
                    self.layer = layers.pop().expect("matching layer").1;
                }
                Command::End => self.push(Op::Pop)?,
                Command::Group(alpha, blend, isolation) => {
                    self.push(Op::Group(*alpha, *blend, *isolation))?;
                }
                Command::Transform(coeffs) => self.push(Op::Transform(matrix(*coeffs)?))?,
                Command::Clip(rect) => self.clip(Rect::from_canonical(*rect)?)?,
                Command::PathClip(path, rule) => {
                    self.push(Op::Clip(PublicationPath(path.clone()), *rule))?;
                }
                Command::Surface(..) if self.transparent => {}
                Command::Surface(rect, color) => {
                    self.next_mark = MarkOrigin::Surface;
                    let result = self.shape(rect_path(*rect)?, *color, false, None);
                    self.next_mark = MarkOrigin::Ordinary;
                    result?;
                }
                Command::Path(path) if self.diagnostic_names => {
                    let previous = self.layer.clone();
                    if let Some(name) = names(*offset) {
                        self.layer = Some(name);
                    }
                    self.vector(path)?;
                    self.layer = previous;
                }
                Command::Path(path) => self.vector(path)?,
                Command::Image(image) => self.inline(image)?,
                Command::Fixed(content) => self.fixed(content)?,
                Command::Text(text) => self.text(text, fonts)?,
                Command::Scatter(scatter) => self.scatter(scatter)?,
                Command::Gradient(gradient) => self.gradient(gradient)?,
                Command::Line(points, style) => {
                    let (dashes, dash_offset) = dash_cycle(&style.pattern, style.width.value());
                    self.push(Op::Stroke(
                        poly(points, false)?,
                        PublicationPaint::Solid(style.color),
                        PublicationStroke {
                            cap: LineCap::Round,
                            join: LineJoin::Round,
                            dashes,
                            dash_offset,
                            ..PublicationStroke::solid(style.width.value())
                        },
                    ))?;
                }
                Command::Polygon(points, style) => {
                    if style.stroke_inside {
                        let fill = poly(points, true)?;
                        self.push(Op::Fill(
                            fill,
                            PublicationPaint::Solid(style.color),
                            FillRule::NonZero,
                            style.crisp_edges,
                        ))?;
                        if style.stroke.get_alpha() > 0.0 && style.stroke_width.units() > 0 {
                            if let Some(geometry) =
                                crate::render::primitives::inner_stroke_geometry(
                                    points,
                                    style.stroke_width,
                                )?
                            {
                                let rule = if geometry.inner.is_some() {
                                    FillRule::EvenOdd
                                } else {
                                    FillRule::NonZero
                                };
                                self.push(Op::Fill(
                                    PublicationPath(Arc::new(geometry.path()?)),
                                    PublicationPaint::Solid(style.stroke),
                                    rule,
                                    style.crisp_edges,
                                ))?;
                            }
                        }
                    } else {
                        self.shape(
                            poly(points, true)?,
                            style.color,
                            style.crisp_edges,
                            Some((style.stroke, style.stroke_width.value())),
                        )?;
                    }
                }
                Command::Rounded(rounded) => self.rounded(rounded)?,
                Command::Bracket(points, color, width) => {
                    let [a, b, c, d] = **points;
                    let mut path = Path2D::new();
                    for (p, q) in [(a, b), (a, c), (b, d)] {
                        path = path
                            .move_to(p.x.value(), p.y.value())?
                            .line_to(q.x.value(), q.y.value())?;
                    }
                    self.push(Op::Stroke(
                        path.into(),
                        PublicationPaint::Solid(*color),
                        PublicationStroke {
                            cap: LineCap::Round,
                            ..PublicationStroke::solid(*width)
                        },
                    ))?;
                }
            }
        }
        if depth != self.depth || !layers.is_empty() {
            return Err(Error::Render("unclosed publication paint range".into()));
        }
        if viewport.is_some() {
            self.push(Op::Pop)?;
        }
        Ok(())
    }
    fn rounded(&mut self, rounded: &crate::render::coordinates::CanonicalRoundedBox) -> Result<()> {
        let rect = Rect::from_canonical(rounded.bounds)?;
        // A zero extent disables the entire SVG rectangle, including its pen.
        if rect.width() == 0. || rect.height() == 0. {
            return Ok(());
        }
        self.shape(
            rounded_path(rect, rounded.radius.value())?,
            rounded.color,
            false,
            Some((rounded.stroke, rounded.stroke_width.value())),
        )
    }
}

// Native rectangles have equal radii. Keep the circular corners and the
// straight edges joining them, including for subpixel radii.
fn rounded_path(rect: Rect, radius: f64) -> Result<PublicationPath> {
    use crate::elements::{AngleUnit, ArcEnd};
    if radius == 0. {
        return rect_path(rect);
    }
    let left = rect.left();
    let right = left + rect.width();
    let top = rect.top();
    let bottom = top + rect.height();
    let mut path = Path2D::new().move_to(left + radius, top)?;
    for (edge, center, start) in [
        ((right - radius, top), (right - radius, top + radius), -90.),
        (
            (right, bottom - radius),
            (right - radius, bottom - radius),
            0.,
        ),
        (
            (left + radius, bottom),
            (left + radius, bottom - radius),
            90.,
        ),
        ((left, top + radius), (left + radius, top + radius), 180.),
    ] {
        path = path.line_to(edge.0, edge.1)?.append_arc(
            center,
            radius,
            start,
            ArcEnd::Sweep(90.),
            AngleUnit::Degree,
        )?;
    }
    Ok(path.close().into())
}

#[test]
fn native_rounded_rectangle_keeps_quarter_arcs_and_ignores_zero_extent() -> Result<()> {
    use crate::render::backend::FillStyle;
    use crate::render::coordinates::{canonical_rounded_rect, CanonicalRoundedBox};
    let style = FillStyle::new(crate::Color::rgb(1, 2, 3), crate::Color::rgb(3, 2, 1), 2.);
    let mut page = Builder::default();
    for (width, radius) in [(0., 0.), (10., 0.125)] {
        let rect = canonical_rounded_rect(1., 2., width, 5., radius)?;
        page.rounded(&CanonicalRoundedBox::from_bottom_up(rect, &style, 20.)?)?;
    }
    let [Mark {
        op: Op::Fill(path, ..),
        ..
    }, Mark {
        op: Op::Stroke(stroke, ..),
        ..
    }] = page.items.as_slice()
    else {
        panic!("expected one filled and outlined box")
    };
    assert_eq!(path.0, stroke.0);
    let arcs = path.0.arcs();
    assert_eq!(arcs.len(), 4);
    assert_eq!(arcs[0].center(), (10.875, 13.125));
    assert!(arcs.iter().all(|a| (a.radius(), a.sweep()) == (0.125, 90.)));
    Ok(())
}
