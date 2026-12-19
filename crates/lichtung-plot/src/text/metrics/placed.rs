//! Project only the winning canonical command. Its line origins already
//! incorporate anchoring, offsets, alignment and final coordinate rounding.

use super::{px, TextMetrics};
use crate::elements::drawn_store::ScopeKind;
use crate::font::canonical::FrozenFontRegistry;
use crate::layout::{InkExtent, Rect};
use crate::render::ink::{
    geometry::{self, ClipPath},
    Precision,
};
use crate::render::primitives::CanonicalPlannedText;
use crate::scene::RenderedScene;
use crate::{Error, Result};
use kurbo::{Affine, BezPath, Point, Shape};

impl TextMetrics {
    pub(crate) fn from_command(
        command: &CanonicalPlannedText,
        scene: &RenderedScene,
        offset: (f64, f64),
        scopes: &[&ScopeKind],
        placement: Option<crate::composition::ClippedView>,
    ) -> Result<Self> {
        let text = &command.0;
        let mut metrics = Self::from_lines(&text.text, &text.text.paths)?;
        let viewport = scene.viewport()?;
        let mut clip = match placement {
            Some(placement) => placement.visible(viewport)?,
            None => Some(viewport),
        };
        let mut rect_clip = clip;
        let height = placement.map_or(viewport.height(), |placement| placement.view.layout_height);
        let fonts = command
            .retained_fonts()
            .cloned()
            .or_else(|| scene.native_frozen_fonts());
        let mut paths = PageInk::clip_scopes(scopes, height, &mut clip, &mut rect_clip)?;
        let clips = ClipBox {
            cull: clip,
            hard: rect_clip,
        };
        let ink = PageInk::measure(command, fonts.as_deref(), clips, &mut paths, false)?;
        for (index, local) in metrics.lines.iter_mut().enumerate() {
            place_logical(local, &mut metrics.page_logical, text, index, offset)?;
            if let (Some(placement), Some(points)) = (placement, &mut local.page_baseline) {
                let (sx, sy) = placement.view.scale();
                for (x, y) in points {
                    *x = (*x - offset.0) * sx + placement.view.translation().0 + offset.0;
                    *y = (*y - offset.1) * sy + placement.view.translation().1 + offset.1;
                }
            }
        }
        let shift = |r: Rect| {
            let r = if let Some(placement) = placement {
                placement.view.page(r)?
            } else {
                r
            };
            Rect::new(
                r.left() + offset.0,
                r.top() + offset.1,
                r.width(),
                r.height(),
            )
        };
        metrics.page_logical = metrics.page_logical.map(shift).transpose()?;
        metrics.page_text_ink = ink.text_only.map(shift).transpose()?;
        metrics.page_ink = ink.full.map(shift).transpose()?;
        metrics.visible = ink.visible.map(shift).transpose()?;
        Ok(metrics)
    }

    // Frozen extraction has the final command and the effective clip,
    // but does not need logical lines, metrics or another placement.
    pub(crate) fn clipped_ink(
        command: &CanonicalPlannedText,
        fonts: Option<&FrozenFontRegistry>,
        clip: Option<Rect>,
        rect_clip: Option<Rect>,
        paths: &mut Vec<ClipPath>,
    ) -> Result<Option<Rect>> {
        let depth = paths.len();
        let unbounded = clip.is_none() && command.0.clip.is_none();
        let clips = if clip.is_none() {
            if let Some(local) = command.0.clip {
                let local = Rect::from_canonical(local)?;
                ClipBox {
                    cull: Some(local),
                    hard: Some(local),
                }
            } else {
                ClipBox {
                    cull: None,
                    hard: rect_clip,
                }
            }
        } else {
            ClipBox {
                cull: clip,
                hard: rect_clip,
            }
        };
        let result =
            PageInk::measure(command, fonts, clips, paths, unbounded).map(|ink| ink.visible);
        paths.truncate(depth);
        result
    }
}

#[derive(Clone, Copy)]
struct ClipBox {
    /// Conservative enclosing clip (includes path/travel mask bounding boxes) for fast culling.
    cull: Option<Rect>,
    /// True rectangular clip (viewport, rect clip scopes, text region) excluding auxiliary bboxes.
    hard: Option<Rect>,
}
struct PageInk<'a> {
    paths: &'a mut Vec<ClipPath>,
    unbounded: bool,
    full: Option<Rect>,
    text_only: Option<Rect>,
    visible: Option<Rect>,
}

impl<'a> PageInk<'a> {
    fn measure(
        command: &CanonicalPlannedText,
        fonts: Option<&FrozenFontRegistry>,
        mut clips: ClipBox,
        paths: &'a mut Vec<ClipPath>,
        unbounded: bool,
    ) -> Result<Self> {
        let mut ink = Self {
            paths,
            unbounded: unbounded && !command.0.suppressed,
            full: None,
            text_only: None,
            visible: None,
        };
        let text = &command.0;
        if text.suppressed {
            clips.cull = None;
            clips.hard = None;
        } else if let (Some(region), Some(local)) = (clips.cull, &text.clip) {
            let local = Rect::from_canonical(*local)?;
            clips.cull = region.intersection(local);
            clips.hard = match clips.hard {
                Some(rect) => rect.intersection(local),
                None => Some(local),
            };
        }
        ink.lines(text, fonts, clips)?;
        ink.text_only = ink.full;
        if let Some(frame) = &text.frame {
            match frame.ink(None, &[])? {
                InkExtent::Bounds(bounds) => {
                    ink.add(bounds, clips, None, |clip, _, boundary, _| {
                        frame.ink(Some(clip), boundary)
                    })?;
                }
                InkExtent::Empty => {}
                InkExtent::Unknown => {
                    return Err(Error::Render("cannot establish text frame ink".into()))
                }
            }
        }
        Ok(ink)
    }

    fn lines(
        &mut self,
        text: &crate::render::primitives::CanonicalTextPayload,
        fonts: Option<&FrozenFontRegistry>,
        clips: ClipBox,
    ) -> Result<()> {
        for (index, (line, placed)) in text.text.lines.iter().zip(&text.lines).enumerate() {
            let depth = self.paths.len();
            let line_result = (|| -> Result<()> {
                let line_clips = if let Some(path) = text.travel_clip(index) {
                    let mask = ClipPath {
                        path,
                        rule: crate::style::FillRule::NonZero,
                    };
                    let bounds = mask.bounds()?;
                    crate::data::source::reserve_source(self.paths, 1)?;
                    self.paths.push(mask);
                    // A frozen fragment need not have an enclosing page clip.
                    // Never fold the travel mask's auxiliary bbox into `hard`.
                    let cull = if self.unbounded {
                        Some(bounds)
                    } else {
                        clips.cull.and_then(|r| r.intersection(bounds))
                    };
                    ClipBox {
                        cull,
                        hard: clips.hard,
                    }
                } else {
                    clips
                };
                let origin = placed.origin.value();
                self.images(&placed.images, text, line_clips)?;
                self.rules(&placed.rules, text, line_clips)?;
                for placed_run in &placed.runs {
                    let run = placed_run.shaped(line);
                    if run
                        .style
                        .as_ref()
                        .map_or(text.text.style.paint, |s| s.paint)
                        .get_alpha()
                        == 0.
                    {
                        continue;
                    }
                    let rotation = text.transform(placed_run.unit);
                    for (glyph, position) in
                        placed_run.glyph_slice(line).iter().zip(&placed_run.glyphs)
                    {
                        crate::operation::check()?;
                        let Some(edges) = glyph.ink_quanta else {
                            continue;
                        };
                        let rect = Rect::new(
                            origin.x + px(edges.left),
                            origin.y - px(edges.top),
                            px(edges.right) - px(edges.left),
                            px(edges.top) - px(edges.bottom),
                        )?;
                        self.add(
                            project(rect, rotation)?,
                            line_clips,
                            text.unit_clip(placed_run.unit),
                            |clip, hard_clip, boundary, curved_cut| {
                                let fonts = fonts.ok_or_else(|| {
                                    Error::Render("missing frozen fonts for clipped text".into())
                                })?;
                                let scale = placed_run.font_size / f64::from(run.units_per_em);
                                let path = text.glyph_path(
                                    placed_run.unit,
                                    fonts,
                                    glyph,
                                    *position,
                                    scale,
                                )?;
                                let path = geometry::close_for_fill(&path);
                                if path.elements().is_empty() {
                                    return Ok(InkExtent::Empty);
                                }
                                clipped_fill(&path, clip, hard_clip, boundary, curved_cut)
                            },
                        )?;
                    }
                }
                Ok(())
            })();
            self.paths.truncate(depth);
            line_result?;
        }
        Ok(())
    }
}

fn place_logical(
    local: &mut super::TextLineMetrics,
    page: &mut Option<Rect>,
    text: &crate::render::primitives::CanonicalTextPayload,
    index: usize,
    offset: (f64, f64),
) -> Result<()> {
    let origin = text.lines[index].origin.value();
    let path = text.text.paths.get(index);
    if let Some(path) = path {
        let center = text.center.value();
        local.path = Some(Box::new(
            path.metrics
                .clone()
                .translated(center.x + offset.0, center.y + offset.1),
        ));
    }
    let logical = |x, width| {
        Rect::new(
            origin.x + x,
            origin.y + (local.logical.top() - local.baseline),
            width,
            local.logical.height(),
        )
    };
    if let Some(bounds) = path.and_then(|p| p.bent_logical) {
        let pivot = text.center.value();
        include(
            page,
            Rect::new(
                pivot.x + bounds.x0,
                pivot.y + bounds.y0,
                bounds.width(),
                bounds.height(),
            )?,
        );
    } else if let Some(path) = path.filter(|p| !p.rigid) {
        for (i, unit) in path.metrics.units.iter().enumerate() {
            let rect = logical(unit.pen.0, unit.advance())?;
            include(page, project(rect, text.transform(Some((index, i))))?);
        }
    } else {
        let rotation = text.transform((text.text.paths.len() > 1).then_some((index, 0)));
        include(page, project(logical(0., local.advance())?, rotation)?);
        local.page_baseline = Some([0., local.advance()].map(|dx| {
            let p = rotation * Point::new(origin.x + dx, origin.y);
            (p.x + offset.0, p.y + offset.1)
        }));
    }
    Ok(())
}

fn project(rect: Rect, rotation: Affine) -> Result<Rect> {
    let bounds = rotation.transform_rect_bbox(kurbo::Rect::from_origin_size(
        (rect.left(), rect.top()),
        (rect.width(), rect.height()),
    ));
    Rect::new(bounds.x0, bounds.y0, bounds.width(), bounds.height())
}

fn include(bounds: &mut Option<Rect>, rect: Rect) {
    *bounds = Some(bounds.map_or(rect, |prior| prior.union(rect)));
}

impl PageInk<'_> {
    fn rules(
        &mut self,
        rules: &[crate::render::primitives::CanonicalRule],
        text: &crate::render::primitives::CanonicalTextPayload,
        clips: ClipBox,
    ) -> Result<()> {
        use crate::render::primitives::RuleGeometry;
        for rule in rules {
            if rule.paint.get_alpha() == 0. {
                continue;
            }
            match rule.geometry {
                RuleGeometry::Rectangle { bounds, unit } => {
                    let rotation = text.transform(unit);
                    let rect = Rect::from_canonical(bounds)?;
                    self.add(
                        project(rect, rotation)?,
                        clips,
                        text.unit_clip(unit),
                        |clip, hard_clip, boundary, curved_cut| {
                            if !boundary.is_empty() {
                                return clipped_fill(
                                    &rule.path(text),
                                    clip,
                                    hard_clip,
                                    boundary,
                                    curved_cut,
                                );
                            }
                            geometry::rectangle(rect, rotation, clip)
                        },
                    )?;
                }
                RuleGeometry::PathFill { line, index } => {
                    let band = &text.text.paths[line].fills[index];
                    if let Some(b) = band.extensions {
                        let pivot = text.center.value();
                        include(
                            &mut self.full,
                            Rect::new(pivot.x + b.x0, pivot.y + b.y0, b.width(), b.height())?,
                        );
                    }
                    let path = rule.path(text);
                    if path.is_empty() {
                        continue;
                    }
                    let b = path.bounding_box();
                    let bounds = Rect::new(b.x0, b.y0, b.width(), b.height())?;
                    self.add(
                        bounds,
                        clips,
                        None,
                        |clip, hard_clip, boundary, curved_cut| {
                            clipped_fill(&path, clip, hard_clip, boundary, curved_cut)
                        },
                    )?;
                }
            }
        }
        Ok(())
    }

    fn images(
        &mut self,
        images: &[crate::render::primitives::CanonicalImage],
        text: &crate::render::primitives::CanonicalTextPayload,
        clips: ClipBox,
    ) -> Result<()> {
        for image in images {
            if let Some(support) = image.support {
                let rotation = text.transform(image.unit);
                let bounds = project(Rect::from_canonical(support)?, rotation)?;
                self.add(
                    bounds,
                    clips,
                    text.unit_clip(image.unit),
                    |clip, _, boundary, _| {
                        let viewport = Rect::from_canonical(image.viewport)?;
                        let transform =
                            rotation * Affine::translate((viewport.left(), viewport.top()));
                        image
                            .graphic
                            .content
                            .projected_ink(transform, clip, boundary)
                    },
                )?;
            }
        }
        Ok(())
    }

    fn clip_scopes(
        scopes: &[&ScopeKind],
        height: f64,
        clip: &mut Option<Rect>,
        rect_clip: &mut Option<Rect>,
    ) -> Result<Vec<ClipPath>> {
        use crate::render::{backend::validate_clip_region, coordinates::CanonicalBox};
        let mut paths = Vec::new();
        for scope in scopes {
            let Some(region) = *clip else { break };
            let (bounds, is_rect_clip) = match scope {
                ScopeKind::RectClip(rect) => (
                    Rect::from_canonical(CanonicalBox::from_bottom_up(
                        validate_clip_region(*rect)?,
                        height,
                    )?)?,
                    true,
                ),
                ScopeKind::Group { opacity, .. } => {
                    if *opacity == 0. {
                        *clip = None;
                        *rect_clip = None;
                    }
                    continue;
                }
                ScopeKind::PathClip { contour, fill_rule } => {
                    let path = ClipPath::new(contour, *fill_rule);
                    let bounds = path.bounds()?;
                    crate::data::source::reserve_source(&mut paths, 1)?;
                    paths.push(path);
                    (bounds, false)
                }
            };
            *clip = region.intersection(bounds);
            if is_rect_clip {
                *rect_clip = rect_clip.and_then(|rect| rect.intersection(bounds));
            }
        }
        Ok(paths)
    }

    // Never intersect a union box: the clip may lie in whitespace or
    // even in a counter. Only boundary glyphs need their frozen outlines.
    fn add(
        &mut self,
        bounds: Rect,
        clips: ClipBox,
        mask: Option<BezPath>,
        clipped: impl FnOnce(Rect, Option<Rect>, &[ClipPath], bool) -> Result<InkExtent>,
    ) -> Result<()> {
        include(&mut self.full, bounds);
        let Some(cull) = clips.cull.or(self.unbounded.then_some(bounds)) else {
            return Ok(());
        };
        let Some(path) = mask else {
            return self.visible_piece(bounds, cull, clips.hard, clipped);
        };
        if path.is_empty() {
            return Ok(());
        }
        if self.paths.len() == self.paths.capacity() {
            crate::data::source::reserve_source(self.paths, 1)?;
        }
        self.paths.push(ClipPath {
            path,
            rule: crate::style::FillRule::NonZero,
        });
        let result = self.visible_piece(bounds, cull, clips.hard, clipped);
        self.paths.pop();
        result
    }

    fn visible_piece(
        &mut self,
        bounds: Rect,
        clip: Rect,
        hard_clip: Option<Rect>,
        clipped: impl FnOnce(Rect, Option<Rect>, &[ClipPath], bool) -> Result<InkExtent>,
    ) -> Result<()> {
        let Some(piece) = clip.intersection(bounds) else {
            return Ok(());
        };
        let mut cut = false;
        let mut curved_cut = false;
        for path in self.paths.iter() {
            match geometry::covers_rect(&path.path, path.rule, piece)? {
                Some(true) => {}
                Some(false) => return Ok(()),
                None => {
                    cut = true;
                    curved_cut |= has_curved_segment(&path.path);
                }
            }
        }
        if !cut && clip.contains(bounds) {
            include(&mut self.visible, bounds);
        } else {
            let boundary = if cut { self.paths.as_slice() } else { &[] };
            match clipped(
                if cut { piece } else { clip },
                hard_clip,
                boundary,
                curved_cut,
            )? {
                InkExtent::Bounds(rect) => include(&mut self.visible, rect),
                InkExtent::Empty => {}
                InkExtent::Unknown => {
                    return Err(Error::Render("cannot establish clipped text ink".into()))
                }
            }
        }
        Ok(())
    }
}

fn has_curved_segment(path: &BezPath) -> bool {
    path.segments()
        .any(|seg| !matches!(seg, kurbo::PathSeg::Line(_)))
}

fn path_strictly_inside_rect(path: &BezPath, rect: Rect) -> bool {
    let x0 = rect.left();
    let y0 = rect.top();
    let x1 = x0 + rect.width();
    let y1 = y0 + rect.height();
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return false;
    }
    let inside = |p: Point| x0 < p.x && p.x < x1 && y0 < p.y && p.y < y1;
    path.elements().iter().all(|el| match *el {
        kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => inside(p),
        kurbo::PathEl::QuadTo(p1, p2) => inside(p1) && inside(p2),
        kurbo::PathEl::CurveTo(p1, p2, p3) => inside(p1) && inside(p2) && inside(p3),
        kurbo::PathEl::ClosePath => true,
    })
}

fn rect_bez_path(rect: Rect) -> Result<BezPath> {
    let x0 = rect.left();
    let y0 = rect.top();
    let x1 = x0 + rect.width();
    let y1 = y0 + rect.height();
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return Err(Error::Render("non-finite clip rectangle".into()));
    }
    let mut elements = Vec::new();
    crate::data::source::reserve_source(&mut elements, 5)?;
    elements.push(kurbo::PathEl::MoveTo(Point::new(x0, y0)));
    elements.push(kurbo::PathEl::LineTo(Point::new(x1, y0)));
    elements.push(kurbo::PathEl::LineTo(Point::new(x1, y1)));
    elements.push(kurbo::PathEl::LineTo(Point::new(x0, y1)));
    elements.push(kurbo::PathEl::ClosePath);
    Ok(BezPath::from_vec(elements))
}

fn exact_clipped_fill(
    path: &BezPath,
    hard_clip: Option<Rect>,
    boundary: &[ClipPath],
) -> Result<InkExtent> {
    use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
    use crate::style::FillRule::NonZero;

    if path.elements().is_empty() {
        return Ok(InkExtent::Empty);
    }
    if let Some(rect) = hard_clip {
        if rect.width() <= 0. || rect.height() <= 0. {
            return Ok(InkExtent::Empty);
        }
    }
    for mask in boundary {
        if mask.path.elements().is_empty() {
            return Ok(InkExtent::Empty);
        }
    }

    let rect_path = match hard_clip {
        Some(rect) if !path_strictly_inside_rect(path, rect) => Some(rect_bez_path(rect)?),
        _ => None,
    };

    let clip_count = boundary
        .len()
        .checked_add(usize::from(rect_path.is_some()))
        .ok_or_else(|| Error::Render("clip mask count overflow".into()))?;
    let comp_count = clip_count
        .checked_add(1)
        .ok_or_else(|| Error::Render("region component count overflow".into()))?;

    let mut components = Vec::new();
    crate::data::source::reserve_source(&mut components, comp_count)?;
    let mut clip_indices = Vec::new();
    crate::data::source::reserve_source(&mut clip_indices, clip_count)?;

    components.push(RegionComponent {
        path,
        fill_rule: NonZero,
    });
    if let Some(rect_bez) = rect_path.as_ref() {
        clip_indices.push(components.len());
        components.push(RegionComponent {
            path: rect_bez,
            fill_rule: NonZero,
        });
    }
    for mask in boundary {
        clip_indices.push(components.len());
        components.push(RegionComponent {
            path: &mask.path,
            fill_rule: mask.rule,
        });
    }

    let target = RegionTarget {
        shape: 0,
        clips: &clip_indices,
    };
    let clipped = union_clipped_regions(&components, &[target])?;
    if clipped.elements().is_empty() {
        return Ok(InkExtent::Empty);
    }
    let bounds = clipped.bounding_box();
    if !bounds.is_finite() || bounds.width() <= 0. || bounds.height() <= 0. {
        return Ok(InkExtent::Unknown);
    }
    let rect = Rect::new(bounds.x0, bounds.y0, bounds.width(), bounds.height())?;
    if let Some(clip) = hard_clip {
        return Ok(match rect.intersection(clip) {
            Some(clamped) => InkExtent::Bounds(clamped),
            None => InkExtent::Unknown,
        });
    }
    Ok(InkExtent::Bounds(rect))
}

fn clipped_fill(
    path: &BezPath,
    clip: Rect,
    hard_clip: Option<Rect>,
    boundary: &[ClipPath],
    curved_cut: bool,
) -> Result<InkExtent> {
    use crate::style::FillRule::NonZero;
    if boundary.is_empty() {
        return geometry::filled_path(path, NonZero, clip, Precision::OutwardQuantum);
    }
    match geometry::intersect_fill(path, NonZero, clip, boundary)? {
        InkExtent::Unknown if curved_cut => exact_clipped_fill(path, hard_clip, boundary),
        extent => Ok(extent),
    }
}
