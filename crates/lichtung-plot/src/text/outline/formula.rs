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
use crate::layout::text::{path::PathFill, TextLinePlan};
use crate::operation;
use crate::render::primitives::{CanonicalTextLine, CanonicalTextPayload};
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
            let path = geometry(&image.graphic, None).map_err(|e| {
                e.with_prefix(&format!(
                    "cannot extract vector text outline for {}",
                    fragment(line, i, placed, ordinal)
                ))
            })?;
            paths
                .try_reserve(1)
                .map_err(|_| Error::Render("formula outline cache reservation failed".into()))?;
            paths.insert(key, path);
        }
    }
    Ok(paths)
}

fn fragment(line: &TextLinePlan, index: usize, pen: &CanonicalTextLine, ordinal: usize) -> String {
    let image = &pen.images[pen.image_order[ordinal]];
    let asset = image.graphic.content.asset();
    let kind = if asset.is_raster() {
        "raster PNG"
    } else {
        "SVG"
    };
    let mut context = format!("{kind} FormulaBox at line {}", index + 1);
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
    let _ = write!(context, ", fragment {}", pen.image_fragment(line, ordinal));
    if let Some(alt) = image.graphic.declaration.get_alt_text() {
        let _ = write!(context, " (alt {alt:?})");
    }
    if let Some(path) = asset.source_path() {
        let _ = write!(context, " (source {:?})", path.display());
    }
    context
}

// Resolve in reading order for diagnostics; return in canonical paint order.
// Use the quantized viewport origin, not the object's advance or ink bounds.
pub(crate) fn pen_images(
    line: &TextLinePlan,
    index: usize,
    pen: &CanonicalTextLine,
) -> Result<Vec<Vec<PathFill>>> {
    let mut images = Vec::new();
    reserve_source(&mut images, pen.images.len())?;
    images.resize_with(pen.images.len(), Vec::new);
    for (ordinal, &i) in pen.image_order.iter().enumerate() {
        operation::checkpoint()?;
        let image = &pen.images[i];
        let fills = &mut images[i];
        geometry(&image.graphic, Some(fills)).map_err(|e| {
            e.with_prefix(&format!(
                "pathtext bend=true cannot deform {}; use bend(false) or a solid-color vector source",
                fragment(line, index, pen, ordinal)
            ))
        })?;
        let offset = Affine::translate((image.viewport.x.value(), image.viewport.y.value()));
        for fill in fills {
            operation::check()?;
            fill.path.apply_affine(offset);
        }
    }
    Ok(images)
}

fn geometry(graphic: &Graphic, paints: Option<&mut Vec<PathFill>>) -> Result<BezPath> {
    let (tree, scale, viewport) = graphic.content.outline_tree()?;
    let mut regions = Regions::default();
    let clips = regions.clipped(0..0, viewport.to_path(0.))?;
    regions.walk(tree.root(), scale, clips, paints)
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
    group: &'a usvg::Group,
    first: Option<usize>,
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
            group,
            first: None,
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

    fn walk(
        mut self,
        root: &usvg::Group,
        scale: Affine,
        clips: Range<usize>,
        mut paints: Option<&mut Vec<PathFill>>,
    ) -> Result<BezPath> {
        let mut frame = Frame::new(root, scale, clips)?;
        let mut parents: Vec<(Frame<'_>, Option<(Self, _)>)> = Vec::new();
        loop {
            operation::check()?;
            if let Some(fills) = paints.as_deref() {
                if frame.group.blend_mode() != usvg::BlendMode::Normal {
                    return Err(Error::Render(
                        format!("unsupported SVG blend mode {:?}", frame.group.blend_mode()).into(),
                    ));
                }
                frame.first.get_or_insert(fills.len());
            }
            let transform = frame.transform;
            let (next, saved) = if let Some(clip) = frame.clip {
                // Clip siblings always form one solid, independent of paint.
                frame.clip = clip.clip_path();
                let child = Frame::new(clip.root(), transform * affine(clip.transform()), 0..0)?;
                (child, Some((std::mem::take(&mut self), paints.take())))
            } else if let Some(child) = frame.children.next() {
                let child = match child {
                    usvg::Node::Group(g) => Frame::new(g, transform, frame.clips.clone())?,
                    usvg::Node::Path(path) if path.is_visible() => {
                        self.paint(path, transform, frame.clips.clone(), paints.as_deref_mut())?;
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
                if let Some(fills) = paints.as_deref_mut() {
                    let start = frame.first.expect("entered SVG group");
                    opacity(&mut fills[start..], frame.group.opacity().get())?;
                }
                let Some((mut parent, saved)) = parents.pop() else {
                    return self.union();
                };
                if let Some((mut outer, suspended)) = saved {
                    parent.clips = outer.clipped(parent.clips, self.union()?)?;
                    self = outer;
                    paints = suspended;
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

    fn paint(
        &mut self,
        path: &usvg::Path,
        transform: Affine,
        clips: Range<usize>,
        mut paints: Option<&mut Vec<PathFill>>,
    ) -> Result<()> {
        let mut emit =
            |shape: BezPath, rule: FillRule, paint: &usvg::Paint, alpha: usvg::Opacity| {
                let Some(fills) = paints.as_deref_mut() else {
                    return self.target(shape, rule, clips.clone());
                };
                let usvg::Paint::Color(rgb) = paint else {
                    let kind = match paint {
                        usvg::Paint::LinearGradient(_) => "linear gradient",
                        usvg::Paint::RadialGradient(_) => "radial gradient",
                        _ => "pattern",
                    };
                    return Err(Error::Render(
                        format!("cannot bend SVG {kind} paint on path {:?}", path.id()).into(),
                    ));
                };
                let color =
                    crate::Color::rgba(rgb.red, rgb.green, rgb.blue, f64::from(alpha.get()))?;
                let solid = self.clipped_shape(&shape, rule, clips.clone())?;
                if !solid.is_empty() {
                    reserve_source(fills, 1)?;
                    fills.push(PathFill::pen(solid, color));
                }
                Ok(())
            };
        let stroke_first = path.paint_order() == usvg::PaintOrder::StrokeAndFill;
        for stroke in [stroke_first, !stroke_first] {
            if stroke {
                if let Some(s) = path.stroke() {
                    emit(
                        stroke_band(path, s, transform)?,
                        FillRule::NonZero,
                        s.paint(),
                        s.opacity(),
                    )?;
                }
            } else if let Some(fill) = path.fill() {
                let rule = match fill.rule() {
                    usvg::FillRule::EvenOdd => FillRule::EvenOdd,
                    usvg::FillRule::NonZero => FillRule::NonZero,
                };
                emit(
                    bezier(path.data(), transform)?,
                    rule,
                    fill.paint(),
                    fill.opacity(),
                )?;
            }
        }
        Ok(())
    }

    // Intersect only this paint with its active clips. Other paints can
    // overlap it with a different color or alpha.
    fn clipped_shape(
        &self,
        path: &BezPath,
        fill_rule: FillRule,
        clips: Range<usize>,
    ) -> Result<BezPath> {
        use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
        let mut components = Vec::new();
        let mut indices = Vec::new();
        reserve_source(&mut components, clips.len() + 1)?;
        reserve_source(&mut indices, clips.len())?;
        components.push(RegionComponent { path, fill_rule });
        for &id in &self.clip_pool[clips] {
            let (path, fill_rule) = &self.owned_paths[id];
            indices.push(components.len());
            components.push(RegionComponent {
                path,
                fill_rule: *fill_rule,
            });
        }
        union_clipped_regions(
            &components,
            &[RegionTarget {
                shape: 0,
                clips: &indices,
            }],
        )
    }
}

// Preserve group compositing across overlapping paints. Distributing
// opacity over the leaves would double-apply it at intersections.
fn opacity(fills: &mut [PathFill], alpha: f32) -> Result<()> {
    if fills.is_empty() || alpha >= 1. {
        return Ok(());
    }
    if alpha == 0. {
        for fill in fills {
            operation::check()?;
            fill.paint = fill.paint.alpha(0.)?;
        }
    } else {
        let open = &mut fills[0].groups.get_or_insert_default().open;
        reserve_source(open, 1)?;
        open.push(alpha);
        fills[fills.len() - 1].groups.get_or_insert_default().close += 1;
    }
    Ok(())
}

fn stroke_band(path: &usvg::Path, stroke: &usvg::Stroke, transform: Affine) -> Result<BezPath> {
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
    bezier(&band, transform)
}
