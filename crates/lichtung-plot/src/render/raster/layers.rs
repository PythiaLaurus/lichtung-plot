//! Pixel layers from the same normalized, outlined scene as ordinary raster
//! publication. Geometry already carries the complete local-to-root transform.
use super::{
    clip_mask, crop, over, paint_nodes, rgba8, sample_byte, storage, Affine2D, Pixel, RasterScene,
    Tile, OPACITY_ID, TILE,
};
use crate::{operation, Error, Result};
use resvg::{
    tiny_skia::{IntRect, Transform},
    usvg,
};

pub(crate) struct Layer {
    pub name: String,
    pub rect: IntRect,
    pub content: Content,
}

pub(crate) enum Content {
    Pixels(Vec<u8>),
    Group {
        opacity: u8,
        mask: Option<Vec<u8>>,
        children: Vec<Layer>,
    },
}

fn union(a: IntRect, b: IntRect) -> IntRect {
    IntRect::from_ltrb(
        a.left().min(b.left()),
        a.top().min(b.top()),
        a.right().max(b.right()),
        a.bottom().max(b.bottom()),
    )
    .expect("inside viewport")
}

fn offset(rect: IntRect, x: i32, y: i32) -> usize {
    usize::try_from(y - rect.y()).expect("contained row") * rect.width() as usize
        + usize::try_from(x - rect.x()).expect("contained column")
}

struct Sampler<'a> {
    scene: &'a RasterScene,
    viewport: IntRect,
    transform: Transform,
    css: Affine2D,
}

pub(crate) fn sample(
    scene: &RasterScene,
    viewport: IntRect,
    transform: Transform,
    css: Affine2D,
) -> Result<Vec<Layer>> {
    let sampler = Sampler {
        scene,
        viewport,
        transform,
        css,
    };
    sampler.children(scene.tree.root(), false)
}

impl Sampler<'_> {
    // An ordinary named paint layer keeps consecutive path paints together.
    // Within an isolated group retain independent children, even when two
    // opaque marks overlap and the lower one is invisible in the composite.
    fn children(&self, parent: &usvg::Group, separate: bool) -> Result<Vec<Layer>> {
        let mut nodes = parent.children();
        let mut out = Vec::new();
        while let Some(first) = nodes.first() {
            operation::checkpoint()?;
            let mut count = 1;
            match first {
                usvg::Node::Group(group) if !self.scene.images.contains_key(group.id()) => {
                    self.group(group, separate, &mut out)?;
                }
                _ => {
                    let image = matches!(first, usvg::Node::Group(_));
                    if !image && !separate {
                        count = nodes
                            .iter()
                            .take_while(|n| matches!(n, usvg::Node::Path(_)))
                            .count()
                            .max(1);
                    }
                    let name = if image { "Image" } else { "Artwork" };
                    if let Some(layer) = self.pixels(name, &nodes[..count])? {
                        out.push(layer);
                    }
                }
            }
            nodes = &nodes[count..];
        }
        Ok(out)
    }

    fn group(&self, group: &usvg::Group, separate: bool, out: &mut Vec<Layer>) -> Result<()> {
        if group.blend_mode() != usvg::BlendMode::Normal
            || group.mask().is_some()
            || !group.filters().is_empty()
        {
            return Err(Error::Render("native layers require normal blending without filters or SVG masks; use merged PSD".into()));
        }
        let opacity = self.scene.opacity(group.id())?.group;
        if opacity >= 1. && group.opacity().get() < 1. {
            return Err(Error::Render("untracked native group opacity".into()));
        }
        let isolated = group.isolate() || opacity < 1.;
        let named = !group.id().is_empty() && !group.id().starts_with(OPACITY_ID);
        let mut children = self.children(group, isolated || (separate && !named))?;
        let Some(rect) = children.iter().map(|child| child.rect).reduce(union) else {
            return Ok(());
        };
        let mut mask = self.coverage(group, rect)?;
        // A shared antialiased clip covers the result of the whole scope. It
        // cannot be multiplied independently into overlapping children.
        if !isolated {
            if let [child] = children.as_mut_slice() {
                if let Content::Pixels(bytes) = &mut child.content {
                    if let Some(mask) = mask.take() {
                        let width = rect.width() as usize;
                        for (row, coverage) in bytes
                            .chunks_exact_mut(4 * width)
                            .zip(mask.chunks_exact(width))
                        {
                            operation::checkpoint()?;
                            for (pixel, &alpha) in row.chunks_exact_mut(4).zip(coverage) {
                                pixel[3] = multiply(pixel[3], alpha);
                            }
                        }
                    }
                    if named {
                        group.id().clone_into(&mut child.name);
                    }
                }
            }
            if mask.is_none()
                && (!named
                    || children.len() == 1 && matches!(children[0].content, Content::Pixels(_)))
            {
                out.extend(children);
                return Ok(());
            }
        }
        out.push(Layer {
            name: if named {
                group.id()
            } else if isolated {
                "Group"
            } else {
                "Clip"
            }
            .to_owned(),
            rect,
            content: Content::Group {
                opacity: sample_byte(opacity),
                mask,
                children,
            },
        });
        Ok(())
    }

    // Sample masks on the same device grid as color. Keep only nontrivial
    // masks and visit interrupt hooks between tiles, even on a full-page clip.
    fn coverage(&self, group: &usvg::Group, rect: IntRect) -> Result<Option<Vec<u8>>> {
        let Some(clip) = group.clip_path() else {
            return Ok(None);
        };
        let transform = self.transform.pre_concat(group.abs_transform());
        let mut mask: Option<Vec<u8>> = None;
        tiles(rect, |region| {
            let part = clip_mask(clip, transform, region)?;
            if part.data().iter().all(|&v| v == 255) {
                return Ok(());
            }
            let data = match &mut mask {
                Some(data) => data,
                None => mask.insert(storage(
                    rect.width() as usize * rect.height() as usize,
                    255,
                )?),
            };
            let start = offset(rect, region.left(), region.top());
            for (dst, row) in data[start..]
                .chunks_mut(rect.width() as usize)
                .zip(part.data().chunks_exact(region.width() as usize))
            {
                dst[..row.len()].copy_from_slice(row);
            }
            Ok(())
        })?;
        Ok(mask)
    }

    fn pixels(&self, name: &str, nodes: &[usvg::Node]) -> Result<Option<Layer>> {
        let Some(rect) = nodes
            .iter()
            .filter_map(|node| {
                crop(
                    node.abs_stroke_bounding_box(),
                    self.transform,
                    self.viewport,
                )
            })
            .reduce(union)
        else {
            return Ok(None);
        };
        let mut bytes = storage(rect.width() as usize * rect.height() as usize * 4, 0u8)?;
        tiles(rect, |region| {
            let mut tile = Tile::new(region, self.viewport)?;
            paint_nodes(self.scene, nodes, self.transform, self.css, &mut tile)?;
            let start = offset(rect, region.left(), region.top()) * 4;
            for (dst, row) in bytes[start..]
                .chunks_mut(rect.width() as usize * 4)
                .zip(tile.pixels.chunks_exact(region.width() as usize))
            {
                for (pixel, sample) in dst.chunks_exact_mut(4).zip(row) {
                    pixel.copy_from_slice(&rgba8(*sample));
                }
            }
            Ok(())
        })?;
        Ok(Some(Layer {
            name: name.into(),
            rect,
            content: Content::Pixels(bytes),
        }))
    }
}

fn tiles(rect: IntRect, mut paint: impl FnMut(IntRect) -> Result<()>) -> Result<()> {
    let step = i32::try_from(TILE).expect("raster tile size");
    for y in (rect.top()..rect.bottom()).step_by(TILE as usize) {
        for x in (rect.left()..rect.right()).step_by(TILE as usize) {
            operation::checkpoint()?;
            let region = IntRect::from_ltrb(
                x,
                y,
                rect.right().min(x + step),
                rect.bottom().min(y + step),
            )
            .expect("nonempty tile");
            paint(region)?;
        }
    }
    Ok(())
}

fn multiply(a: u8, b: u8) -> u8 {
    u8::try_from((u16::from(a) * u16::from(b) + 127) / 255).expect("normalized alpha")
}

// Recompose the actual stored eight-bit layers, including quantized opacity.
// Working storage for isolated backdrops is one scanline per nesting level.
pub(crate) fn composite(layers: &[Layer], viewport: IntRect) -> Result<Vec<u8>> {
    let width = viewport.width() as usize;
    let mut bytes = storage(width * viewport.height() as usize * 4, 0u8)?;
    let mut row = storage(width, [0.; 4])?;
    for (y, dst) in (viewport.top()..viewport.bottom()).zip(bytes.chunks_exact_mut(width * 4)) {
        operation::checkpoint()?;
        row.fill([0.; 4]);
        composite_row(layers, viewport.x(), y, &mut row)?;
        for (pixel, sample) in dst.chunks_exact_mut(4).zip(&row) {
            pixel.copy_from_slice(&rgba8(*sample));
        }
    }
    Ok(bytes)
}

fn composite_row(layers: &[Layer], left: i32, y: i32, row: &mut [Pixel]) -> Result<()> {
    for layer in layers {
        let rect = layer.rect;
        if y < rect.top() || y >= rect.bottom() {
            continue;
        }
        operation::check()?;
        let start = offset(rect, rect.left(), y);
        let width = rect.width() as usize;
        let x = usize::try_from(rect.left() - left).expect("contained layer");
        let dst = &mut row[x..x + width];
        match &layer.content {
            Content::Pixels(bytes) => {
                for (pixel, src) in dst.iter_mut().zip(bytes[start * 4..].chunks_exact(4)) {
                    let alpha = f64::from(src[3]) / 255.;
                    let [red, green, blue] =
                        [src[0], src[1], src[2]].map(|v| f64::from(v) / 255. * alpha);
                    over(pixel, [red, green, blue, alpha]);
                }
            }
            Content::Group {
                opacity,
                mask,
                children,
            } => {
                let mut isolated = storage(width, [0.; 4])?;
                composite_row(children, rect.left(), y, &mut isolated)?;
                for (index, (pixel, src)) in dst.iter_mut().zip(isolated).enumerate() {
                    let coverage = mask
                        .as_ref()
                        .map_or(1., |mask| f64::from(mask[start + index]) / 255.);
                    let alpha = coverage * f64::from(*opacity) / 255.;
                    over(pixel, src.map(|v| v * alpha));
                }
            }
        }
    }
    Ok(())
}
