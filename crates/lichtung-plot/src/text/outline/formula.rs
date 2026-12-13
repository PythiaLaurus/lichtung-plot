//! Repaintable solids of frozen formula images, in each image's own frame.
use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point, Shape as _};
use resvg::{tiny_skia as skia, usvg};

use super::{check_finite_point, Regions};
use crate::data::source::reserve_source;
use crate::layout::text::inline::boxes::Graphic;
use crate::operation;
use crate::render::primitives::CanonicalTextPayload;
use crate::style::FillRule;
use crate::{Error, Result};

pub(super) type Outlines = HashMap<*const Graphic, BezPath>;

/// Check all selected fragments in reading order, even before page culling.
/// The Arc owners outlive this one extraction; only placement varies by use.
pub(super) fn prepare(text: &CanonicalTextPayload) -> Result<Outlines> {
    let mut paths = Outlines::new();
    for (i, (line, placed)) in text.text.lines.iter().zip(&text.lines).enumerate() {
        operation::check()?;
        for (ordinal, &index) in placed.image_order.iter().enumerate() {
            operation::checkpoint()?;
            let image = &placed.images[index];
            let key = Arc::as_ptr(&image.graphic);
            if paths.contains_key(&key) {
                continue;
            }
            let path = outline(&image.graphic).map_err(|error| {
                let runs = placed
                    .runs
                    .iter()
                    .filter(|run| run.reading_key(line) < image.reading)
                    .count();
                let asset = image.graphic.content.asset();
                let kind = if asset.is_raster() {
                    "raster PNG"
                } else {
                    "SVG"
                };
                let mut context = format!(
                    "cannot extract vector text outline for {kind} FormulaBox at line {}",
                    i + 1
                );
                if let Some(obj) = line
                    .objects
                    .iter()
                    .find(|o| o.span.start_byte == image.reading.0)
                {
                    let _ = write!(
                        context,
                        ", bytes {}..{}",
                        obj.span.start_byte, obj.span.end_byte
                    );
                }
                let _ = write!(context, ", fragment {}", runs + ordinal + 1);
                if let Some(alt) = image.graphic.declaration.get_alt_text() {
                    let _ = write!(context, " (alt {alt:?})");
                }
                if let Some(path) = asset.source_path() {
                    let _ = write!(context, " (source {:?})", path.display());
                }
                error.with_prefix(&context)
            })?;
            paths
                .try_reserve(1)
                .map_err(|_| Error::Render("formula outline cache reservation failed".into()))?;
            paths.insert(key, path);
        }
    }
    Ok(paths)
}

fn outline(graphic: &Graphic) -> Result<BezPath> {
    let (tree, scale, viewport) = graphic.content.outline_tree()?;
    let mut regions = Regions::default();
    let clips = regions.clipped(0..0, viewport.to_path(0.))?;
    regions.walk(tree.root(), scale, clips)
}

fn affine(t: skia::Transform) -> Affine {
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from))
}

fn bezier(path: &skia::Path, transform: Affine) -> Result<BezPath> {
    use skia::PathSegment as Seg;
    let point =
        |p: skia::Point| check_finite_point(transform * Point::new(f64::from(p.x), f64::from(p.y)));
    let mut elements = Vec::new();
    reserve_source(&mut elements, path.len())?;
    for (i, segment) in path.segments().enumerate() {
        if i.is_multiple_of(256) {
            operation::checkpoint()?;
        }
        elements.push(match segment {
            Seg::MoveTo(p) => PathEl::MoveTo(point(p)?),
            Seg::LineTo(p) => PathEl::LineTo(point(p)?),
            Seg::QuadTo(a, b) => PathEl::QuadTo(point(a)?, point(b)?),
            Seg::CubicTo(a, b, c) => PathEl::CurveTo(point(a)?, point(b)?, point(c)?),
            Seg::Close => PathEl::ClosePath,
        });
    }
    Ok(BezPath::from_vec(elements))
}

struct Frame<'a> {
    transform: Affine,
    clips: Range<usize>,
    clip: Option<&'a usvg::ClipPath>,
    children: std::slice::Iter<'a, usvg::Node>,
}

impl<'a> Frame<'a> {
    fn new(group: &'a usvg::Group, parent: Affine, clips: Range<usize>) -> Result<Self> {
        operation::checkpoint()?;
        if group.mask().is_some() || !group.filters().is_empty() {
            return Err(Error::Render(
                "SVG mask or filter has no solid vector outline".into(),
            ));
        }
        Ok(Self {
            transform: parent * affine(group.transform()),
            clips,
            clip: group.clip_path(),
            children: group.children().iter(),
        })
    }
}

impl Regions {
    fn clipped(&mut self, parent: Range<usize>, path: BezPath) -> Result<Range<usize>> {
        let id = self.add(path, FillRule::NonZero)?;
        // A descending chain can extend the existing prefix in place.
        let start = if parent.end == self.clip_pool.len() {
            parent.start
        } else {
            let start = self.clip_pool.len();
            reserve_source(&mut self.clip_pool, parent.len())?;
            self.clip_pool.extend_from_within(parent);
            start
        };
        reserve_source(&mut self.clip_pool, 1)?;
        self.clip_pool.push(id);
        Ok(start..self.clip_pool.len())
    }

    fn nested_image<'a>(
        &mut self,
        image: &'a usvg::Image,
        transform: Affine,
        clips: Range<usize>,
    ) -> Result<Frame<'a>> {
        let usvg::ImageKind::SVG(tree) = image.kind() else {
            return Err(Error::Render(
                "embedded raster image has no vector geometry".into(),
            ));
        };
        let size = tree.size();
        let viewport = kurbo::Rect::new(0., 0., f64::from(size.width()), f64::from(size.height()));
        let clips = self.clipped(clips, transform * viewport.to_path(0.))?;
        Frame::new(tree.root(), transform, clips)
    }

    fn walk(mut self, root: &usvg::Group, scale: Affine, clips: Range<usize>) -> Result<BezPath> {
        let mut frame = Frame::new(root, scale, clips)?;
        let mut parents: Vec<(Frame<'_>, Option<Self>)> = Vec::new();
        loop {
            operation::check()?;
            let transform = frame.transform;
            let (next, saved) = if let Some(clip) = frame.clip {
                // A clip's children form their own union. Suspend the current
                // assembly until that union is ready to intersect it.
                frame.clip = clip.clip_path();
                let child = Frame::new(clip.root(), transform * affine(clip.transform()), 0..0)?;
                (child, Some(std::mem::take(&mut self)))
            } else if let Some(child) = frame.children.next() {
                let child = match child {
                    usvg::Node::Group(g) => Frame::new(g, transform, frame.clips.clone())?,
                    usvg::Node::Path(path) if path.is_visible() => {
                        self.paint(path, transform, frame.clips.clone())?;
                        continue;
                    }
                    usvg::Node::Image(image) if image.is_visible() => {
                        self.nested_image(image, transform, frame.clips.clone())?
                    }
                    usvg::Node::Text(_) => {
                        return Err(Error::Render("missing frozen SVG text outlines".into()))
                    }
                    _ => continue,
                };
                (child, None)
            } else {
                let Some((mut parent, saved)) = parents.pop() else {
                    return self.union();
                };
                if let Some(mut outer) = saved {
                    parent.clips = outer.clipped(parent.clips, self.union()?)?;
                    self = outer;
                }
                frame = parent;
                continue;
            };
            parents
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("SVG group stack: {e}").into()))?;
            parents.push((frame, saved));
            frame = next;
        }
    }

    fn paint(&mut self, path: &usvg::Path, transform: Affine, clips: Range<usize>) -> Result<()> {
        if let Some(fill) = path.fill() {
            let rule = match fill.rule() {
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
                usvg::FillRule::NonZero => FillRule::NonZero,
            };
            self.target(bezier(path.data(), transform)?, rule, clips.clone())?;
        }
        if let Some(stroke) = path.stroke() {
            // Expand in user space, before any nonuniform image or group scale.
            let style = stroke.to_tiny_skia();
            let [a, b, c, d, ..] = transform.as_coeffs();
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the SVG stroker takes an f32 resolution scale"
            )]
            let scale = a.hypot(b).max(c.hypot(d)) as f32;
            if !scale.is_finite() || scale <= 0. {
                return Err(Error::Render("unrepresentable SVG stroke scale".into()));
            }
            let dashed;
            let center = if let Some(dash) = &style.dash {
                dashed = path
                    .data()
                    .dash(dash, scale)
                    .ok_or_else(|| Error::Render("cannot resolve SVG stroke dashes".into()))?;
                &dashed
            } else {
                path.data()
            };
            let band = center
                .stroke(&style, scale)
                .ok_or_else(|| Error::Render("cannot expand SVG stroke".into()))?;
            self.target(bezier(&band, transform)?, FillRule::NonZero, clips)?;
        }
        Ok(())
    }
}
