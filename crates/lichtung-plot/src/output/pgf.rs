//! Native PGF source, shared by the single-file and resource ZIP terminals.
//! All geometry comes from the frozen page. Only the paper ever runs TeX.

mod bundle;
mod gradient;
mod path;
mod pattern;
mod text;

use std::{io::Write, sync::Arc};

use kurbo::{Affine, Shape};

use super::{
    format::Encoding, Format, Graphics, PgfText, PublicationItem as Item, PublicationPage,
    PublicationPaint as Paint, PublicationStroke,
};
use crate::{
    coordinates::Affine2D,
    layout::{InkExtent, Rect},
    operation,
    render::ink::geometry::{close_for_fill, intersect_fill, masked_rectangle, ClipPath},
    style::{BlendMode, FillRule, Isolation},
    Error, Output, Result,
};
use path::{color, contours, rectangle, rule, BP};

pub(super) fn encode(output: &Output, format: &Format) -> Result<Arc<[u8]>> {
    let scene = output.scene();
    let plan = format.region.resolve(scene)?;
    let frame = plan.point_frame()?;
    if format.graphics == Some(Graphics::VectorOnly) {
        super::page::validate_vector(output, plan, format.encoding)?;
    }
    let [_, _, width, height] = frame.page_box;
    let mut src = Vec::new();
    writeln!(src, r"\begin{{pgfpicture}}%")?;
    rectangle(&mut src, 0., 0., width, height)?;
    writeln!(src, r"\pgfusepath{{use as bounding box}}%")?;
    if let Some(matte) = format.matte {
        color(&mut src, matte.into(), false)?;
        rectangle(&mut src, 0., 0., width, height)?;
        writeln!(src, r"\pgfusepath{{fill}}%")?;
    }
    if !format.transparent && plan.padding.iter().any(|p| *p > 0.) {
        if let Some(paper) = scene.root_paper() {
            let [left, right, top, bottom] = plan.padding.map(|p| p * BP);
            writeln!(src, r"\begin{{pgfscope}}%")?;
            color(&mut src, paper, false)?;
            rectangle(&mut src, 0., 0., width, height)?;
            rectangle(
                &mut src,
                left,
                bottom,
                width - left - right,
                height - top - bottom,
            )?;
            writeln!(src, r"\pgfseteorule\pgfusepath{{fill}}\end{{pgfscope}}%")?;
        }
    }
    let page;
    let mut assets = bundle::Assets::default();
    if let Some(clip) = frame.clip_css_px {
        let sheet = Affine::new(frame.css_to_pt);
        let origin = sheet * kurbo::Point::new(clip.left(), clip.top() + clip.height());
        rectangle(
            &mut src,
            origin.x,
            origin.y,
            clip.width() * BP,
            clip.height() * BP,
        )?;
        writeln!(src, r"\pgfusepath{{clip}}%")?;
        page = output.named_device_page(format.transparent)?;
        let frame = Frame {
            sheet,
            clip,
            to_page: Affine2D::identity(),
            copies: 1.,
        };
        Writer {
            src: &mut src,
            assets: &mut assets,
            format,
        }
        .paint(page.items(), frame, Some(&page))?;
    }
    writeln!(src, r"\end{{pgfpicture}}%")?;
    if format.encoding == Encoding::PgfBundle {
        assets.archive(&src)
    } else {
        Ok(src.into())
    }
}

enum Scope {
    Transform(Affine2D),
    Clip,
    Group { isolated: bool, visible: bool },
}

struct Writer<'w, 'a> {
    src: &'w mut Vec<u8>,
    assets: &'w mut bundle::Assets<'a>,
    format: &'w Format,
}

#[derive(Clone, Copy)]
struct Frame {
    sheet: Affine,
    clip: Rect,
    to_page: Affine2D,
    copies: f64,
}

struct Area {
    object: kurbo::Rect,
    bounds: kurbo::Rect,
    map: Affine,
    to_page: Affine2D,
    copies: f64,
}

impl<'a> Writer<'_, 'a> {
    fn paint(
        &mut self,
        items: impl Iterator<Item = Item<'a>>,
        frame: Frame,
        page: Option<&PublicationPage>,
    ) -> Result<()> {
        let mut stack = Vec::new();
        let mut masks = Vec::new();
        let mut transform = Affine2D::identity();
        let mut visible = true;
        for (index, item) in items.enumerate() {
            operation::checkpoint()?;
            let local = Affine::new(transform.coeffs());
            let map = frame.sheet * local;
            let src = &mut *self.src;
            match item {
                Item::PushTransform(matrix) => {
                    stack.push(Scope::Transform(transform));
                    transform = matrix.then(transform)?;
                }
                Item::PushClip {
                    path,
                    rule: winding,
                } => {
                    stack.push(Scope::Clip);
                    masks.push(ClipPath {
                        path: local * close_for_fill(&path.curves()),
                        rule: winding,
                    });
                    writeln!(src, r"\begin{{pgfscope}}%")?;
                    rule(src, winding)?;
                    contours(src, path, map)?;
                    writeln!(src, r"\pgfusepath{{clip}}%")?;
                }
                Item::PushGroup {
                    opacity,
                    blend,
                    isolation,
                } => {
                    let isolated = opacity < 1.
                        || blend != BlendMode::Normal
                        || isolation == Isolation::Isolate;
                    stack.push(Scope::Group { isolated, visible });
                    visible &= opacity > 0.;
                    if isolated {
                        begin_group(src, opacity, blend)?;
                    }
                }
                Item::Pop => match stack.pop().expect("balanced publication page") {
                    Scope::Transform(saved) => transform = saved,
                    Scope::Clip => {
                        masks.pop();
                        writeln!(src, r"\end{{pgfscope}}%")?;
                    }
                    Scope::Group {
                        isolated,
                        visible: saved,
                    } => {
                        visible = saved;
                        if isolated {
                            writeln!(src, r"\end{{pgftransparencygroup}}\end{{pgfscope}}%")?;
                        }
                    }
                },
                _ if !visible => {}
                image @ Item::Image { .. } => {
                    self.image(&image, frame, transform, &masks, index)?;
                }
                mark => self.mark(
                    mark,
                    frame,
                    transform,
                    &masks,
                    page.is_some_and(|p| p.is_math_run(index)),
                )?,
            }
        }
        Ok(())
    }

    fn image(
        &mut self,
        item: &Item<'a>,
        frame: Frame,
        transform: Affine2D,
        masks: &[ClipPath],
        index: usize,
    ) -> Result<()> {
        let Item::Image {
            image, rect, layer, ..
        } = *item
        else {
            unreachable!()
        };
        let Some(dpi) = self.format.local_dpi() else {
            return Ok(());
        };
        let local = Affine::new(transform.coeffs());
        if masked_rectangle(rect, local, frame.clip, masks)? == InkExtent::Empty {
            return Ok(());
        }
        if let Some(field) = image.field() {
            if !field.may_paint()? {
                return Ok(());
            }
        } else if image.mime_type() == "image/png"
            && crate::composition::bitmap_paint(image.mime_type(), image.as_bytes())?.is_none()
        {
            return Ok(());
        }
        let resource = self
            .assets
            .resource(
                image,
                rect,
                transform.then(frame.to_page)?,
                dpi,
                self.format.encoding,
            )
            .map_err(|error| {
                error.with_prefix(&format!(
                    "layer {}, image {} ({})",
                    layer.unwrap_or("<unnamed>"),
                    index + 1,
                    image.mime_type()
                ))
            })?;
        bundle::place(self.src, resource, rect, frame.sheet * local)
    }

    fn mark(
        &mut self,
        mark: Item<'a>,
        frame: Frame,
        transform: Affine2D,
        masks: &[ClipPath],
        math: bool,
    ) -> Result<()> {
        let src = &mut *self.src;
        let map = frame.sheet * Affine::new(transform.coeffs());
        writeln!(src, r"\begin{{pgfscope}}%")?;
        match mark {
            Item::Fill {
                path,
                paint: Paint::Solid(ink),
                rule: winding,
                ..
            } => {
                color(src, *ink, false)?;
                rule(src, winding)?;
                contours(src, path, map)?;
                writeln!(src, r"\pgfusepath{{fill}}%")?;
            }
            Item::Stroke { style, .. } if style.width <= 0. => {}
            Item::Stroke {
                path,
                paint: Paint::Solid(ink),
                style,
                ..
            } => {
                color(src, *ink, true)?;
                path::stroke(src, path, style, map)?;
            }
            Item::GlyphRun { .. } => glyph_run(
                src,
                mark,
                map,
                self.format.pgf_text.unwrap_or_default(),
                math,
            )?,
            _ => self.painted_path(&mark, frame, transform, masks)?,
        }
        writeln!(self.src, r"\end{{pgfscope}}%")?;
        Ok(())
    }

    fn painted_path(
        &mut self,
        mark: &Item<'a>,
        frame: Frame,
        transform: Affine2D,
        masks: &[ClipPath],
    ) -> Result<()> {
        let (path, paint, layer, winding, pen) = match *mark {
            Item::Fill {
                path,
                paint,
                layer,
                rule,
                ..
            } => (path, paint, layer, rule, None),
            Item::Stroke {
                path,
                paint,
                layer,
                style,
            } => (path, paint, layer, FillRule::NonZero, Some(style)),
            _ => unreachable!("only non-solid paths"),
        };
        let label = match paint {
            Paint::Linear { .. } => "linear gradient",
            Paint::Radial { .. } => "radial gradient",
            Paint::Hatch { .. } => "hatch",
            Paint::Tile(_) => "pattern tile",
            Paint::Solid(_) => unreachable!(),
        };
        let mut draw = || -> Result<()> {
            let original = path.curves();
            let shape = if let Some(pen) = pen {
                pen_outline(&original, pen)?
            } else {
                close_for_fill(&original)
            };
            let local = Affine::new(transform.coeffs());
            let mut bounds = shape.bounding_box();
            let ink = intersect_fill(&(local * &shape), winding, frame.clip, masks)?;
            match ink {
                InkExtent::Empty => return Ok(()),
                InkExtent::Bounds(rect) => {
                    let tight = kurbo::Rect::new(
                        rect.left(),
                        rect.top(),
                        rect.left() + rect.width(),
                        rect.top() + rect.height(),
                    );
                    bounds = bounds.intersect(local.inverse().transform_rect_bbox(tight));
                }
                InkExtent::Unknown => {}
            }
            if bounds.width() <= 0. || bounds.height() <= 0. {
                return Ok(());
            }
            let area = Area {
                object: original.bounding_box(),
                bounds,
                map: frame.sheet * local,
                to_page: transform.then(frame.to_page)?,
                copies: frame.copies,
            };
            rule(self.src, winding)?;
            path::curves(self.src, &shape, area.map)?;
            writeln!(self.src, r"\pgfusepath{{clip}}%")?;
            match paint {
                Paint::Linear { .. } | Paint::Radial { .. } => self.gradient(paint, &area),
                Paint::Hatch { .. } => pattern::hatch(self.src, paint, &area),
                Paint::Tile(tile) => self.tile(tile, &area),
                Paint::Solid(_) => unreachable!(),
            }
        };
        draw()
            .map_err(|e| e.with_prefix(&format!("layer {}, {label}", layer.unwrap_or("<unnamed>"))))
    }
}

fn pen_outline(path: &kurbo::BezPath, style: &PublicationStroke) -> Result<kurbo::BezPath> {
    use crate::render::ink::stroke_outline;
    let outline = |p: &kurbo::BezPath| {
        stroke_outline(
            p.iter(),
            style.width,
            style.cap,
            style.join,
            style.miter_limit,
        )
    };
    if style.dashes.is_empty() {
        return Ok(outline(path));
    }
    if style.cap != crate::style::LineCap::Butt && style.dashes.contains(&0.) {
        return Err(Error::Render(
            "zero-length dash in non-solid stroke cannot be outlined".into(),
        ));
    }
    let mut all = kurbo::BezPath::new();
    let ink = style.dash_ink(path, |run| {
        all.extend(outline(run).iter());
        Ok(InkExtent::Empty)
    })?;
    if ink == InkExtent::Unknown {
        return Err(Error::Render(
            "non-solid stroke exceeds dash expansion limit".into(),
        ));
    }
    Ok(all)
}

fn glyph_run(
    src: &mut Vec<u8>,
    item: Item<'_>,
    map: Affine,
    mode: PgfText,
    math: bool,
) -> Result<()> {
    match item {
        Item::GlyphRun {
            glyphs,
            source,
            span,
            font_size,
            paint,
            construction_part,
            bidi_level,
            ..
        } => {
            color(src, paint, false)?;
            // Pieces of a stretchy symbol don't have individual text mappings.
            if mode == PgfText::Document && !construction_part {
                let run = source
                    .get(span)
                    .ok_or_else(|| Error::Render("invalid frozen text span".into()))?;
                if bidi_level % 2 != 0 {
                    return Err(Error::Render(
                        "text=document cannot place a right-to-left run; use text=outline".into(),
                    ));
                }
                text::document(src, map, &glyphs[0], run, font_size, math)?;
            } else {
                rule(src, FillRule::NonZero)?;
                for glyph in glyphs {
                    if glyph.outline.verbs().len() > 0 {
                        contours(
                            src,
                            &glyph.outline,
                            map * Affine::new(glyph.transform.coeffs()),
                        )?;
                        writeln!(src, r"\pgfusepath{{fill}}%")?;
                    }
                }
            }
        }
        _ => unreachable!("only glyphs"),
    }
    Ok(())
}

fn begin_group(src: &mut Vec<u8>, opacity: f64, blend: BlendMode) -> Result<()> {
    // The alpha and blend mode apply to the finished group once.
    writeln!(src, r"\begin{{pgfscope}}%")?;
    if opacity < 1. {
        writeln!(
            src,
            r"\pgfsetfillopacity{{{opacity}}}\pgfsetstrokeopacity{{{opacity}}}%"
        )?;
    }
    if blend != BlendMode::Normal {
        writeln!(
            src,
            r"\pgfsetblendmode{{{}}}%",
            blend.svg_name().replace('-', " ")
        )?;
    }
    writeln!(src, r"\begin{{pgftransparencygroup}}[isolated=true]%")?;
    Ok(())
}
