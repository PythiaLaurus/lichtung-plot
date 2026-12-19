//! Flatten transforms, retaining the actual masks and isolated compositing
//! boundaries. Bounds are in the original page frame, before print padding.
use crate::{
    composition::ImageRendering,
    coordinates::Affine2D,
    layout::{InkExtent, Rect},
    output::{
        Format, PublicationFont, PublicationGlyph, PublicationItem as Item,
        PublicationPaint as Paint, PublicationStroke, PublicationTile,
    },
    render::ink::{
        dash_ink,
        geometry::{close_for_fill, intersect_fill, ClipPath},
        stroke_outline,
    },
    style::{BlendMode, FillRule, Isolation},
    Color, Error, Result,
};
use kurbo::{Affine, BezPath, Shape};
use std::rc::Rc;

pub(super) struct Mark<'a> {
    pub bounds: Rect,
    pub layer: Option<&'a str>,
    pub clips: Rc<Vec<ClipPath>>,
    pub patch: bool,
    pub source: Source<'a>,
}

pub(super) enum Source<'a> {
    Path {
        curves: BezPath,
        map: Affine,
        ink: Ink<'a>,
        pen: Option<&'a PublicationStroke>,
        rule: FillRule,
        crisp: bool,
    },
    Text {
        font: &'a PublicationFont,
        glyphs: &'a [PublicationGlyph],
        map: Affine,
        color: Color,
    },
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        placement: Affine,
        sampling: ImageRendering,
        field: Option<(&'a crate::render::pixel_field::FrozenPixelImage, Affine)>,
    },
    Group {
        opacity: f64,
        blend: BlendMode,
        children: Vec<Mark<'a>>,
    },
}

pub(super) enum Ink<'a> {
    Direct(&'a Paint),
    Pattern(Box<Cell<'a>>),
}

/// A pattern's geometry and masks stay in the cell's own CSS coordinates.
/// Its matrix maps one repetition into the containing stream's coordinates.
pub(super) struct Cell<'a> {
    pub size: (f64, f64),
    pub matrix: Affine,
    pub marks: Vec<Mark<'a>>,
}

impl Mark<'_> {
    pub fn has_text(&self) -> bool {
        match &self.source {
            Source::Group { children, .. } => children.iter().any(Self::has_text),
            Source::Text { .. } => true,
            Source::Path {
                ink: Ink::Pattern(cell),
                ..
            } => cell.marks.iter().any(Self::has_text),
            _ => false,
        }
    }
    pub fn reason(&self) -> &'static str {
        match self.source {
            Source::Group { .. } => "group opacity or blending",
            Source::Text { .. } => "text opacity",
            Source::Path {
                ink: Ink::Direct(Paint::Solid(_)),
                ..
            } => "partial alpha",
            Source::Path {
                ink: Ink::Pattern(_),
                ..
            } => "pattern tile",
            Source::Path { .. } => "paint",
            Source::Image { .. } => "image",
        }
    }
}

#[derive(Clone)]
struct State {
    map: Affine2D,
    // The enclosing stream's placement matters for image resolution only.
    to_page: Affine2D,
    clips: Rc<Vec<ClipPath>>,
    visible: bool,
    compositing: bool,
    clip: Rect,
}

struct Group {
    start: usize,
    opacity: f64,
    blend: BlendMode,
}

impl Group {
    fn finish(self, marks: &mut Vec<Mark<'_>>) {
        let items = &marks[self.start..];
        if items.is_empty()
            || (self.opacity >= 1.
                && self.blend == BlendMode::Normal
                && !items.iter().any(
                    |m| matches!(m.source, Source::Group { blend, .. } if blend != BlendMode::Normal),
                ))
        {
            return;
        }
        let bounds = items
            .iter()
            .map(|m| m.bounds)
            .reduce(Rect::union)
            .expect("non-empty");
        let layer = items.iter().find_map(|m| m.layer);
        let children = marks.split_off(self.start);
        marks.push(Mark {
            bounds,
            layer,
            clips: Rc::default(),
            patch: true,
            source: Source::Group {
                opacity: self.opacity,
                blend: self.blend,
                children,
            },
        });
    }
}

pub(super) fn prepare<'a>(
    items: impl Iterator<Item = Item<'a>>,
    clip: Rect,
    format: &Format,
    to_page: Affine2D,
) -> Result<Vec<Mark<'a>>> {
    let mut state = State {
        map: Affine2D::identity(),
        to_page,
        clips: Rc::default(),
        visible: true,
        compositing: false,
        clip,
    };
    let mut stack = Vec::new();
    let mut marks = Vec::new();
    for item in items {
        crate::operation::check()?;
        match item {
            Item::PushTransform(m) => {
                stack.push((state.clone(), None));
                state.map = m.then(state.map)?;
            }
            Item::PushClip { path, rule } => {
                stack.push((state.clone(), None));
                let mut curves = Affine::new(state.map.coeffs()) * close_for_fill(&path.curves());
                crate::output::page::bound_rectangle(&mut curves, clip);
                let mask = ClipPath { path: curves, rule };
                if let Some(clipped) = state.clip.intersection(mask.bounds()?) {
                    state.clip = clipped;
                } else {
                    state.visible = false;
                }
                Rc::make_mut(&mut state.clips).push(mask);
            }
            Item::PushGroup {
                opacity,
                blend,
                isolation,
            } => {
                let isolate =
                    opacity < 1. || blend != BlendMode::Normal || isolation == Isolation::Isolate;
                let group = isolate.then_some(Group {
                    start: marks.len(),
                    opacity,
                    blend,
                });
                stack.push((state.clone(), group));
                state.visible &= opacity > 0.;
                state.compositing |= isolate;
            }
            Item::Pop => {
                let (saved, group) = stack.pop().expect("balanced publication");
                if let Some(group) = group {
                    group.finish(&mut marks);
                }
                state = saved;
            }
            leaf if state.visible => {
                let (Item::Fill { layer, .. }
                | Item::Stroke { layer, .. }
                | Item::GlyphRun { layer, .. }
                | Item::Image { layer, .. }) = leaf
                else {
                    unreachable!()
                };
                if let Some((source, bounds, patch)) = state.leaf(&leaf, format).map_err(|e| {
                    e.with_prefix(&format!("layer {}", layer.unwrap_or("<unnamed>")))
                })? {
                    marks.push(Mark {
                        source,
                        bounds,
                        patch,
                        layer,
                        clips: state.clips.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(marks)
}

impl State {
    fn bounds(&self, curves: &BezPath, rule: FillRule, exact: bool) -> Result<Option<Rect>> {
        if curves.is_empty() {
            return Ok(None);
        }
        let b = curves.bounding_box();
        let Some(bounds) = Rect::new(b.x0, b.y0, b.width(), b.height())?.intersection(self.clip)
        else {
            return Ok(None);
        };
        if exact {
            match intersect_fill(&close_for_fill(curves), rule, self.clip, &self.clips)? {
                InkExtent::Empty => return Ok(None),
                InkExtent::Bounds(rect) => return Ok(Some(rect)),
                InkExtent::Unknown => {}
            }
        }
        Ok(Some(bounds))
    }

    fn glyphs<'a>(
        &self,
        font: &'a PublicationFont,
        glyphs: &'a [PublicationGlyph],
        paint: Color,
    ) -> Result<Option<(Source<'a>, Rect, bool)>> {
        let map = Affine::new(self.map.coeffs());
        if paint.get_alpha() <= 0. {
            return Ok(None);
        }
        let mut bounds: Option<Rect> = None;
        for g in glyphs {
            let curves = map * Affine::new(g.transform.coeffs()) * g.outline.curves();
            if let Some(b) = self.bounds(
                &curves,
                FillRule::NonZero,
                self.compositing || paint.get_alpha() < 1.,
            )? {
                bounds = Some(bounds.map_or(b, |r| r.union(b)));
            }
        }
        Ok(bounds.map(|b| {
            (
                Source::Text {
                    font,
                    glyphs,
                    map,
                    color: paint,
                },
                b,
                paint.get_alpha() < 1.,
            )
        }))
    }

    fn image<'a>(
        &self,
        image: &'a crate::output::PublicationImage,
        rect: Rect,
        sampling: ImageRendering,
        format: &Format,
    ) -> Result<Option<(Source<'a>, Rect, bool)>> {
        let map = Affine::new(self.map.coeffs());
        // Vector admission already rejected every effective bitmap.
        let Some(dpi) = format.local_dpi() else {
            return Ok(None);
        };
        let placement = map
            * Affine::translate((rect.left(), rect.top()))
            * Affine::scale_non_uniform(rect.width(), rect.height());
        let shape = placement * kurbo::Rect::new(0., 0., 1., 1.).to_path(0.);
        let Some(bounds) = self.bounds(&shape, FillRule::NonZero, true)? else {
            return Ok(None);
        };
        let (width, height, rgba) =
            image.samples(rect, self.map.then(self.to_page)?.coeffs(), dpi)?;
        if !image.has_pixel_field() && rgba.chunks_exact(4).all(|px| px[3] == 0) {
            return Ok(None);
        }
        let patch = rgba.chunks_exact(4).any(|px| px[3] != 255);
        Ok(Some((
            Source::Image {
                width,
                height,
                rgba,
                placement,
                sampling,
                field: image
                    .field()
                    .map(|field| (field, map * Affine::translate((rect.left(), rect.top())))),
            },
            bounds,
            patch,
        )))
    }

    fn cell<'a>(&self, tile: &'a PublicationTile, format: &Format) -> Result<Cell<'a>> {
        let (width, height) = tile.size;
        let clip = Rect::new(0., 0., width, height)?;
        let matrix = tile
            .transform
            .unwrap_or_default()
            .then(Affine2D::translate(tile.origin.0, tile.origin.1)?)?
            .then(self.map)?;
        if width <= 0. || height <= 0. || matrix.inverse().is_none() {
            return Err(Error::Render(
                "invalid PostScript pattern tile dimensions or transform".into(),
            ));
        }
        let marks = prepare(tile.items(), clip, format, matrix.then(self.to_page)?)
            .map_err(|e| e.with_prefix("pattern tile"))?;
        Ok(Cell {
            size: tile.size,
            matrix: Affine::new(matrix.coeffs()),
            marks,
        })
    }

    fn leaf<'a>(
        &self,
        item: &Item<'a>,
        format: &Format,
    ) -> Result<Option<(Source<'a>, Rect, bool)>> {
        let map = Affine::new(self.map.coeffs());
        let (path, paint, pen, rule, crisp) = match *item {
            Item::Fill {
                path,
                paint,
                rule,
                crisp_edges,
                ..
            } => (path, paint, None, rule, crisp_edges),
            Item::Stroke { style, .. } if style.width <= 0. => return Ok(None),
            Item::Stroke {
                path, paint, style, ..
            } => (path, paint, Some(style), FillRule::NonZero, false),
            Item::GlyphRun {
                font,
                glyphs,
                paint,
                ..
            } => return self.glyphs(font, glyphs, paint),
            Item::Image {
                image,
                rect,
                sampling,
                ..
            } => return self.image(image, rect, sampling, format),
            _ => unreachable!("leaf"),
        };
        if matches!(paint, Paint::Solid(c) if c.get_alpha() <= 0.) {
            return Ok(None);
        }
        let curves = path.curves();
        if matches!(
            paint,
            Paint::Linear {
                user_space: false,
                ..
            } | Paint::Radial {
                user_space: false,
                ..
            }
        ) && curves.bounding_box().area() == 0.
        {
            return Ok(None);
        }
        // Native PostScript dashes do not have a raster expansion
        // budget. The full pen envelope suffices for prefix culling;
        // measure individual dash runs only for a sampled mark.
        // A hidden pattern must not trigger image sampling or strict
        // rejection. Include transformed caps, joins and dash gaps here.
        let direct = super::patterns::direct(paint);
        let exact = self.compositing || !direct;
        let mut shape = match pen {
            Some(style) if !exact => {
                let radius = style.width * 0.5 * style.miter_limit.max(2.);
                let envelope = curves.bounding_box().inflate(radius, radius);
                map * envelope.to_path(0.)
            }
            Some(style) => map * outline(&curves, style)?,
            None => map * &curves,
        };
        if pen.is_none() {
            crate::output::page::bound_rectangle(&mut shape, self.clip);
        }
        let Some(bounds) = self.bounds(&shape, rule, exact)? else {
            return Ok(None);
        };
        let (ink, sampled) = if let Paint::Tile(tile) = paint {
            let cell = self.cell(tile, format)?;
            if cell.marks.is_empty() {
                return Ok(None);
            }
            let sampled = cell.marks.iter().any(|m| m.patch);
            (Ink::Pattern(Box::new(cell)), sampled)
        } else {
            (Ink::Direct(paint), !direct)
        };
        Ok(Some((
            Source::Path {
                curves,
                map,
                ink,
                pen,
                rule,
                crisp,
            },
            bounds,
            sampled,
        )))
    }
}

pub(super) fn outline(path: &BezPath, style: &PublicationStroke) -> Result<BezPath> {
    let run = |p: &BezPath| {
        stroke_outline(
            p.iter(),
            style.width,
            style.cap,
            style.join,
            style.miter_limit,
        )
    };
    if style.dashes.is_empty() {
        return Ok(run(path));
    }
    let mut shape = BezPath::new();
    let extent = dash_ink(path, style.dash_offset, &style.dashes, |p| {
        shape.extend(run(p).iter());
        Ok(InkExtent::Empty)
    })?;
    if extent == InkExtent::Unknown {
        return Err(Error::Render(
            "PostScript dash expansion exceeds raster capacity".into(),
        ));
    }
    Ok(shape)
}
