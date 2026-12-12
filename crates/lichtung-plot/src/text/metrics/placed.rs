//! Project only the winning canonical command. Its line origins already
//! incorporate anchoring, offsets, alignment and final coordinate rounding.

use super::{px, TextMetrics};
use crate::layout::{InkExtent, Rect};
use crate::render::ink::{geometry, Precision};
use crate::render::primitives::CanonicalPlannedText;
use crate::scene::RenderedScene;
use crate::{Error, Result};
use kurbo::{Affine, Point};

impl TextMetrics {
    pub(crate) fn from_command(
        command: &CanonicalPlannedText,
        scene: &RenderedScene,
        offset: (f64, f64),
    ) -> Result<Self> {
        let text = &command.0;
        let mut metrics = Self::from_content(&text.text)?;
        let rotation = text.rotation_transform();
        let viewport = scene.viewport()?;
        let clip = if text.suppressed {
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
        for ((local, line), placed) in metrics
            .lines
            .iter_mut()
            .zip(&text.text.lines)
            .zip(&text.lines)
        {
            let origin = placed.origin.value();
            local.page_baseline = Some([0., local.advance()].map(|dx| {
                let p = rotation * Point::new(origin.x + dx, origin.y);
                (p.x + offset.0, p.y + offset.1)
            }));
            let logical = Rect::new(
                origin.x,
                origin.y + (local.logical.top() - local.baseline),
                local.advance(),
                local.logical.height(),
            )?;
            include(&mut metrics.page_logical, project(logical, rotation)?);
            for rule in &placed.rules {
                if rule.paint.get_alpha() > 0. {
                    let rect = Rect::from_canonical(rule.bounds)?;
                    ink.add(project(rect, rotation)?, clip, |clip| {
                        geometry::rectangle(rect, rotation, clip)
                    })?;
                }
            }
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
                for (glyph, position) in run.glyphs.iter().zip(&placed_run.glyphs) {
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
                        let path = text.glyph_path(fonts, glyph, *position, scale)?;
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
    full: Option<Rect>,
    visible: Option<Rect>,
}

impl PageInk {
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
        if clip.contains(bounds) {
            include(&mut self.visible, bounds);
        } else if clip.intersection(bounds).is_some() {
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
