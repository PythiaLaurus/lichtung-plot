//! Project only the winning canonical command. Its line origins already
//! incorporate anchoring, offsets, alignment and final coordinate rounding.

use super::{px, TextMetrics};
use crate::elements::drawn_store::ScopeKind;
use crate::layout::{InkExtent, Rect};
use crate::render::ink::{geometry, Precision};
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
    ) -> Result<Self> {
        let text = &command.0;
        let mut metrics = Self::from_content(&text.text)?;
        metrics.path = path_metrics(command, offset);
        let viewport = scene.viewport()?;
        let mut clip = if text.suppressed {
            None
        } else if let Some(local) = text.clip {
            viewport.intersection(Rect::from_canonical(local)?)
        } else {
            Some(viewport)
        };
        let fonts = command
            .retained_fonts()
            .cloned()
            .or_else(|| scene.native_frozen_fonts());
        let mut ink = PageInk::default();
        ink.apply_scopes(scopes, viewport.height(), &mut clip)?;
        for ((local, line), placed) in metrics
            .lines
            .iter_mut()
            .zip(&text.text.lines)
            .zip(&text.lines)
        {
            let origin = placed.origin.value();
            place_logical(local, &mut metrics.page_logical, text, origin, offset)?;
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
                    ink.add(project(rect, rotation)?, clip, |clip| {
                        let fonts = fonts.as_deref().ok_or_else(|| {
                            Error::Render("missing frozen fonts for clipped text".into())
                        })?;
                        let scale = placed_run.font_size / f64::from(run.units_per_em);
                        let path =
                            text.glyph_path(placed_run.unit, fonts, glyph, *position, scale)?;
                        let path = geometry::close_for_fill(&path);
                        if path.elements().is_empty() {
                            return Ok(InkExtent::Empty);
                        }
                        geometry::filled_path(
                            &path,
                            geometry::FillRule::NonZero,
                            clip,
                            Precision::OutwardQuantum,
                        )
                    })?;
                }
            }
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

#[derive(Default)]
struct PageInk {
    paths: Vec<(BezPath, geometry::FillRule)>,
    full: Option<Rect>,
    visible: Option<Rect>,
}

impl PageInk {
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
                    self.add(project(rect, rotation)?, clip, |clip| {
                        geometry::rectangle(rect, rotation, clip)
                    })?;
                }
                RuleGeometry::Decoration(_) => {
                    let path = rule.path(text);
                    let b = path.bounding_box();
                    let bounds = Rect::new(b.x0, b.y0, b.width(), b.height())?;
                    self.add(bounds, clip, |clip| {
                        geometry::filled_path(
                            &path,
                            geometry::FillRule::NonZero,
                            clip,
                            Precision::OutwardQuantum,
                        )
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
                self.add(bounds, clip, |clip| {
                    let viewport = Rect::from_canonical(image.viewport)?;
                    let transform = rotation * Affine::translate((viewport.left(), viewport.top()));
                    image.graphic.content.projected_ink(transform, clip)
                })?;
            }
        }
        Ok(())
    }

    fn apply_scopes(
        &mut self,
        scopes: &[&ScopeKind],
        height: f64,
        clip: &mut Option<Rect>,
    ) -> Result<()> {
        use crate::render::{backend::validate_clip_region, coordinates::CanonicalBox};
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
                    let path = BezPath::from_svg(svg_d)
                        .map_err(|_| Error::Render("invalid native text clip path".into()))?;
                    let path = geometry::close_for_fill(&path);
                    let bounds = path.bounding_box();
                    let rule = match fill_rule {
                        crate::style::FillRule::NonZero => geometry::FillRule::NonZero,
                        crate::style::FillRule::EvenOdd => geometry::FillRule::EvenOdd,
                    };
                    self.paths.push((path, rule));
                    Rect::new(bounds.x0, bounds.y0, bounds.width(), bounds.height())?
                }
            };
            *clip = region.intersection(bounds);
        }
        Ok(())
    }

    // Never intersect a union box: the clip may lie in whitespace or
    // even in a counter. Only boundary glyphs need their frozen outlines.
    fn add(
        &mut self,
        bounds: Rect,
        clip: Option<Rect>,
        clipped: impl FnOnce(Rect) -> Result<InkExtent>,
    ) -> Result<()> {
        include(&mut self.full, bounds);
        let Some(clip) = clip else { return Ok(()) };
        let Some(piece) = clip.intersection(bounds) else {
            return Ok(());
        };
        for (path, rule) in &self.paths {
            match geometry::covers_rect(path, *rule, piece)? {
                Some(true) => {}
                Some(false) => return Ok(()),
                None => {
                    return Err(Error::Render(
                        "cannot establish text ink across a nonrectangular clip boundary".into(),
                    ))
                }
            }
        }
        if clip.contains(bounds) {
            include(&mut self.visible, bounds);
        } else {
            match clipped(clip)? {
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
