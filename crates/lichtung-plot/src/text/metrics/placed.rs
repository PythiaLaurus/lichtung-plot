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
use crate::render::primitives::{CanonicalPlannedText, TextClip};
use crate::scene::RenderedScene;
use crate::{Error, Result};
use kurbo::{Affine, BezPath, Point, Shape};

impl TextMetrics {
    pub(crate) fn from_command(
        command: &CanonicalPlannedText,
        scene: &RenderedScene,
        offset: (f64, f64),
        scopes: &[&ScopeKind],
    ) -> Result<Self> {
        let text = &command.0;
        let mut metrics = Self::from_content(&text.text)?;
        metrics.path = path_metrics(command, offset);
        let viewport = scene.viewport()?;
        let mut clip = Some(viewport);
        let fonts = command
            .retained_fonts()
            .cloned()
            .or_else(|| scene.native_frozen_fonts());
        let mut paths = PageInk::clip_scopes(scopes, viewport.height(), &mut clip)?;
        if clip.is_some() {
            clip = travel_clip(command, clip, &mut paths)?;
        }
        let ink = PageInk::measure(command, fonts.as_deref(), clip, &mut paths, false)?;
        for (local, placed) in metrics.lines.iter_mut().zip(&text.lines) {
            place_logical(
                local,
                &mut metrics.page_logical,
                text,
                placed.origin.value(),
                offset,
            )?;
        }
        let shift = |r: Rect| {
            Rect::new(
                r.left() + offset.0,
                r.top() + offset.1,
                r.width(),
                r.height(),
            )
        };
        metrics.page_logical = metrics.page_logical.map(shift).transpose()?;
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
        paths: &mut Vec<ClipPath>,
    ) -> Result<Option<Rect>> {
        let depth = paths.len();
        let unbounded = clip.is_none() && command.0.clip.is_none();
        let clip = travel_clip(command, clip, paths)?;
        let result =
            PageInk::measure(command, fonts, clip, paths, unbounded).map(|ink| ink.visible);
        paths.truncate(depth);
        result
    }
}

// An extracted fragment need not have an enclosing page clip. Its own
// travel mask supplies the initial finite region in that case.
fn travel_clip(
    command: &CanonicalPlannedText,
    clip: Option<Rect>,
    paths: &mut Vec<ClipPath>,
) -> Result<Option<Rect>> {
    let Some(TextClip::Travel(path)) = &command.0.clip else {
        return Ok(clip);
    };
    let mask = ClipPath {
        path: path.clone(),
        rule: crate::style::FillRule::NonZero,
    };
    let bounds = mask.bounds()?;
    crate::data::source::reserve_source(paths, 1)?;
    paths.push(mask);
    Ok(clip.map_or(Some(bounds), |r| r.intersection(bounds)))
}

struct PageInk<'a> {
    paths: &'a mut Vec<ClipPath>,
    unbounded: bool,
    full: Option<Rect>,
    visible: Option<Rect>,
}

impl<'a> PageInk<'a> {
    fn measure(
        command: &CanonicalPlannedText,
        fonts: Option<&FrozenFontRegistry>,
        mut clip: Option<Rect>,
        paths: &'a mut Vec<ClipPath>,
        unbounded: bool,
    ) -> Result<Self> {
        let mut ink = Self {
            paths,
            unbounded: unbounded && !command.0.suppressed,
            full: None,
            visible: None,
        };
        let text = &command.0;
        if text.suppressed {
            clip = None;
        } else if let (Some(region), Some(TextClip::Region(local))) = (clip, &text.clip) {
            clip = region.intersection(Rect::from_canonical(*local)?);
        }
        for (line, placed) in text.text.lines.iter().zip(&text.lines) {
            let origin = placed.origin.value();
            ink.images(&placed.images, text, clip)?;
            ink.rules(&placed.rules, text, clip)?;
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
                for (glyph, position) in placed_run.glyph_slice(line).iter().zip(&placed_run.glyphs)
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
                    ink.add(
                        project(rect, rotation)?,
                        clip,
                        text.unit_clip(placed_run.unit),
                        |clip, boundary| {
                            let fonts = fonts.ok_or_else(|| {
                                Error::Render("missing frozen fonts for clipped text".into())
                            })?;
                            let scale = placed_run.font_size / f64::from(run.units_per_em);
                            let path =
                                text.glyph_path(placed_run.unit, fonts, glyph, *position, scale)?;
                            let path = geometry::close_for_fill(&path);
                            if path.elements().is_empty() {
                                return Ok(InkExtent::Empty);
                            }
                            clipped_fill(&path, clip, boundary)
                        },
                    )?;
                }
            }
        }
        Ok(ink)
    }
}

fn place_logical(
    local: &mut super::TextLineMetrics,
    page: &mut Option<Rect>,
    text: &crate::render::primitives::CanonicalTextPayload,
    origin: crate::render::backend::Point2D,
    offset: (f64, f64),
) -> Result<()> {
    let rotation = text.transform(None);
    let logical = |x, width| {
        Rect::new(
            origin.x + x,
            origin.y + (local.logical.top() - local.baseline),
            width,
            local.logical.height(),
        )
    };
    if let Some(path) = text.text.path.as_ref().filter(|p| !p.rigid) {
        for (i, unit) in path.metrics.units.iter().enumerate() {
            let rect = logical(unit.pen.0, unit.advance())?;
            include(page, project(rect, text.transform(Some(i)))?);
        }
    } else {
        include(page, project(logical(0., local.advance())?, rotation)?);
        local.page_baseline = Some([0., local.advance()].map(|dx| {
            let p = rotation * Point::new(origin.x + dx, origin.y);
            (p.x + offset.0, p.y + offset.1)
        }));
    }
    Ok(())
}

fn path_metrics(
    command: &CanonicalPlannedText,
    offset: (f64, f64),
) -> Option<crate::text::PathTextMetrics> {
    let path = command.0.text.path.as_deref()?;
    let center = command.0.center.value();
    Some(
        path.metrics
            .clone()
            .translated(center.x + offset.0, center.y + offset.1),
    )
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
        clip: Option<Rect>,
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
                        clip,
                        text.unit_clip(unit),
                        |clip, boundary| {
                            if !boundary.is_empty() {
                                return clipped_fill(&rule.path(text), clip, boundary);
                            }
                            geometry::rectangle(rect, rotation, clip)
                        },
                    )?;
                }
                RuleGeometry::Decoration(i) => {
                    let band = &text
                        .text
                        .path
                        .as_ref()
                        .expect("path decoration")
                        .decorations[i];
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
                    self.add(bounds, clip, None, |clip, boundary| {
                        clipped_fill(&path, clip, boundary)
                    })?;
                }
            }
        }
        Ok(())
    }

    fn images(
        &mut self,
        images: &[crate::render::primitives::CanonicalImage],
        text: &crate::render::primitives::CanonicalTextPayload,
        clip: Option<Rect>,
    ) -> Result<()> {
        for image in images {
            if let Some(support) = image.support {
                let rotation = text.transform(image.unit);
                let bounds = project(Rect::from_canonical(support)?, rotation)?;
                self.add(
                    bounds,
                    clip,
                    text.unit_clip(image.unit),
                    |clip, boundary| {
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
    ) -> Result<Vec<ClipPath>> {
        use crate::render::{backend::validate_clip_region, coordinates::CanonicalBox};
        let mut paths = Vec::new();
        for scope in scopes {
            let Some(region) = *clip else { break };
            let bounds = match scope {
                ScopeKind::RectClip(rect) => Rect::from_canonical(CanonicalBox::from_bottom_up(
                    validate_clip_region(*rect)?,
                    height,
                )?)?,
                ScopeKind::Group { opacity, .. } => {
                    if *opacity == 0. {
                        *clip = None;
                    }
                    continue;
                }
                ScopeKind::PathClip { svg_d, fill_rule } => {
                    let path = ClipPath::new(svg_d, *fill_rule)?;
                    let bounds = path.bounds()?;
                    paths.push(path);
                    bounds
                }
            };
            *clip = region.intersection(bounds);
        }
        Ok(paths)
    }

    // Never intersect a union box: the clip may lie in whitespace or
    // even in a counter. Only boundary glyphs need their frozen outlines.
    fn add(
        &mut self,
        bounds: Rect,
        clip: Option<Rect>,
        mask: Option<BezPath>,
        clipped: impl FnOnce(Rect, &[ClipPath]) -> Result<InkExtent>,
    ) -> Result<()> {
        include(&mut self.full, bounds);
        let Some(clip) = clip.or(self.unbounded.then_some(bounds)) else {
            return Ok(());
        };
        let Some(path) = mask else {
            return self.visible_piece(bounds, clip, clipped);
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
        let result = self.visible_piece(bounds, clip, clipped);
        self.paths.pop();
        result
    }

    fn visible_piece(
        &mut self,
        bounds: Rect,
        clip: Rect,
        clipped: impl FnOnce(Rect, &[ClipPath]) -> Result<InkExtent>,
    ) -> Result<()> {
        let Some(piece) = clip.intersection(bounds) else {
            return Ok(());
        };
        let mut cut = false;
        for path in self.paths.iter() {
            match geometry::covers_rect(&path.path, path.rule, piece)? {
                Some(true) => {}
                Some(false) => return Ok(()),
                None => cut = true,
            }
        }
        if !cut && clip.contains(bounds) {
            include(&mut self.visible, bounds);
        } else {
            let boundary = if cut { self.paths.as_slice() } else { &[] };
            match clipped(if cut { piece } else { clip }, boundary)? {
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

fn clipped_fill(path: &BezPath, clip: Rect, boundary: &[ClipPath]) -> Result<InkExtent> {
    use crate::style::FillRule::NonZero;
    if boundary.is_empty() {
        geometry::filled_path(path, NonZero, clip, Precision::OutwardQuantum)
    } else {
        geometry::intersect_fill(path, NonZero, clip, boundary)
    }
}
