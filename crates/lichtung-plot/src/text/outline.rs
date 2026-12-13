//! Single-pass frozen entity outline extraction for native placed text.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use kurbo::{BezPath, PathEl, Point, Vec2};

use crate::data::source::reserve_source;
use crate::elements::drawn_store::ScopeKind;
use crate::elements::Path2D;
use crate::font::canonical::{DesignMetrics, FaceIdentity, FrozenFontRegistry, GlyphInk};
use crate::layout::text::{PlannedGlyph, ShapedTextRun};
use crate::layout::Rect;
use crate::operation;
use crate::render::backend::validate_clip_region;
use crate::render::coordinates::{CanonicalBox, CanonicalPoint};
use crate::render::ink::geometry::ClipPath;
use crate::render::primitives::{
    CanonicalImage, CanonicalPlannedText, CanonicalTextPayload, RuleGeometry, Unit,
};
use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
use crate::scene::RenderedScene;
use crate::style::FillRule;
use crate::{Error, Result};

/// Coordinate space for extracted frozen text outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutlineSpace {
    /// Current frozen output CSS pixels, top-left origin, `+x` right and `+y` down.
    #[default]
    Page,
    /// Text-local CSS pixels anchored at the first placed baseline start point,
    /// with `+x` along the captured forward baseline direction and `+y` rotated
    /// 90 degrees clockwise on the page (downward when unrotated).
    Local,
}

pub(crate) fn extract_outline(
    command: &CanonicalPlannedText,
    scene: &RenderedScene,
    origin: (f64, f64),
    scopes: &[&ScopeKind],
    space: OutlineSpace,
) -> Result<Path2D> {
    let text = &command.0;
    for (line_index, placed) in text.lines.iter().enumerate() {
        operation::check()?;
        if let Some(&image_index) = placed.image_order.first() {
            return Err(formula_box_error(
                line_index,
                0,
                &placed.images[image_index],
            ));
        }
    }
    if text.lines.is_empty() || text.suppressed {
        return Ok(Path2D::new());
    }

    let Some((hard_rect, cull_rect, ancestor_clips)) = collect_clips(text, scene, scopes)? else {
        return Ok(Path2D::new());
    };

    let transform = SpaceTransform::from_command(text, origin, space)?;
    let mut builder = OutlineAssembly::new(transform, hard_rect, &ancestor_clips)?;
    let mut fonts: Option<Arc<FrozenFontRegistry>> = None;
    let mut glyph_cache: HashMap<(FaceIdentity, u16), CachedGlyph> = HashMap::new();

    for (line_index, (line, placed)) in text.text.lines.iter().zip(&text.lines).enumerate() {
        operation::checkpoint()?;
        let Some((line_cull, line_travel_idx)) =
            resolve_line_clip(text, line_index, cull_rect, &mut builder)?
        else {
            continue;
        };

        let unit_count = text
            .text
            .paths
            .get(line_index)
            .map_or(0, |p| p.unit_clips.len());
        let mut unit_states = Vec::new();
        reserve_source(&mut unit_states, unit_count)?;
        unit_states.resize(unit_count, UnitClipState::Unresolved);

        append_line_runs(
            command,
            scene,
            line,
            placed,
            &mut fonts,
            &mut glyph_cache,
            &mut unit_states,
            line_cull,
            hard_rect,
            line_travel_idx,
            &mut builder,
        )?;
        append_line_rules(
            text,
            placed,
            &mut unit_states,
            line_cull,
            hard_rect,
            line_travel_idx,
            &mut builder,
        )?;
    }

    builder.finish()
}

fn collect_clips(
    text: &CanonicalTextPayload,
    scene: &RenderedScene,
    scopes: &[&ScopeKind],
) -> Result<Option<(Rect, Rect, Vec<ClipPath>)>> {
    let viewport = scene.viewport()?;
    let mut hard_rect: Option<Rect> = Some(viewport);
    let mut cull_rect: Option<Rect> = Some(viewport);
    let mut ancestor_clips: Vec<ClipPath> = Vec::new();
    for scope in scopes {
        operation::check()?;
        match scope {
            ScopeKind::RectClip(rect) => {
                let bounds = Rect::from_canonical(CanonicalBox::from_bottom_up(
                    validate_clip_region(*rect)?,
                    viewport.height(),
                )?)?;
                hard_rect = hard_rect.and_then(|r| r.intersection(bounds));
                cull_rect = cull_rect.and_then(|r| r.intersection(bounds));
            }
            // Transparent ancestor groups still own a real repaintable outline.
            ScopeKind::Group { .. } => {}
            ScopeKind::PathClip { svg_d, fill_rule } => {
                let clip = ClipPath::new(svg_d, *fill_rule)?;
                let Some(bounds) = control_rect(&clip.path)? else {
                    return Ok(None);
                };
                cull_rect = cull_rect.and_then(|r| r.intersection(bounds));
                reserve_source(&mut ancestor_clips, 1)?;
                ancestor_clips.push(clip);
            }
        }
    }
    if let Some(local) = text.clip {
        let local = Rect::from_canonical(local)?;
        hard_rect = hard_rect.and_then(|r| r.intersection(local));
        cull_rect = cull_rect.and_then(|r| r.intersection(local));
    }

    let Some(hard_rect) = hard_rect.filter(|r| r.width() > 0. && r.height() > 0.) else {
        return Ok(None);
    };
    let Some(cull_rect) = cull_rect.filter(|r| r.width() > 0. && r.height() > 0.) else {
        return Ok(None);
    };
    Ok(Some((hard_rect, cull_rect, ancestor_clips)))
}

fn resolve_line_clip(
    text: &CanonicalTextPayload,
    line_index: usize,
    cull_rect: Rect,
    builder: &mut OutlineAssembly,
) -> Result<Option<(Rect, Option<usize>)>> {
    let Some(travel) = text.travel_clip(line_index) else {
        return Ok(Some((cull_rect, None)));
    };
    let Some(bounds) = control_rect(&travel)? else {
        return Ok(None);
    };
    let Some(next_cull) = cull_rect
        .intersection(bounds)
        .filter(|r| r.width() > 0. && r.height() > 0.)
    else {
        return Ok(None);
    };
    let idx = builder.push_clip_path(&travel, FillRule::NonZero)?;
    Ok(Some((next_cull, Some(idx))))
}

#[expect(
    clippy::too_many_arguments,
    reason = "single-pass line outline assembly shares caches and clip state"
)]
fn append_line_runs(
    command: &CanonicalPlannedText,
    scene: &RenderedScene,
    line: &crate::layout::text::TextLinePlan,
    placed: &crate::render::primitives::CanonicalTextLine,
    fonts: &mut Option<Arc<FrozenFontRegistry>>,
    glyph_cache: &mut HashMap<(FaceIdentity, u16), CachedGlyph>,
    unit_states: &mut [UnitClipState],
    line_cull: Rect,
    hard_rect: Rect,
    line_travel_idx: Option<usize>,
    builder: &mut OutlineAssembly,
) -> Result<()> {
    let text = &command.0;
    for placed_run in &placed.runs {
        operation::check()?;
        let unit_clip = resolve_unit_clip(text, placed_run.unit, unit_states, builder)?;
        let Some((unit_cull, unit_clip_idx)) = intersect_unit_cull(line_cull, unit_clip) else {
            continue;
        };
        let run = placed_run.shaped(line);
        let glyphs = placed_run.glyph_slice(line);
        if glyphs.is_empty() {
            continue;
        }
        let registry = resolve_fonts(fonts, command, scene)?;
        let scale = placed_run.font_size / f64::from(run.units_per_em);
        for (glyph_idx, (glyph, position)) in glyphs.iter().zip(&placed_run.glyphs).enumerate() {
            if glyph_idx.is_multiple_of(64) {
                operation::checkpoint()?;
            }
            operation::check()?;
            let cached = lookup_glyph(glyph_cache, registry, run, glyph)?;
            let Some(design_bbox) = cached.design_bbox else {
                continue;
            };
            let base_tf = text.glyph_transform(placed_run.unit, *position, scale);
            let base_bbox = base_tf.transform_rect_bbox(design_bbox);
            if !base_bbox.is_finite() {
                return Err(Error::Render(
                    "non-finite placed glyph bounds for text outline".into(),
                ));
            }
            if !rects_overlap_interior(base_bbox, unit_cull) {
                continue;
            }
            let needs_hard = !rect_strictly_inside(base_bbox, hard_rect);
            let placed_path = builder.transform.map_glyph(
                &cached.path,
                text,
                placed_run.unit,
                *position,
                scale,
            )?;
            builder.push_target(placed_path, line_travel_idx, unit_clip_idx, needs_hard)?;
        }
    }
    Ok(())
}

fn append_line_rules(
    text: &CanonicalTextPayload,
    placed: &crate::render::primitives::CanonicalTextLine,
    unit_states: &mut [UnitClipState],
    line_cull: Rect,
    hard_rect: Rect,
    line_travel_idx: Option<usize>,
    builder: &mut OutlineAssembly,
) -> Result<()> {
    for rule in &placed.rules {
        operation::check()?;
        let unit_clip = resolve_unit_clip(text, rule.unit(), unit_states, builder)?;
        let Some((unit_cull, unit_clip_idx)) = intersect_unit_cull(line_cull, unit_clip) else {
            continue;
        };
        match rule.geometry {
            RuleGeometry::Rectangle { bounds, unit } => {
                if bounds.width.units() <= 0 || bounds.height.units() <= 0 {
                    continue;
                }
                let rect = kurbo::Rect::from_origin_size(
                    (bounds.x.value(), bounds.y.value()),
                    (bounds.width.value(), bounds.height.value()),
                );
                let base_bbox = text.transform(unit).transform_rect_bbox(rect);
                if !base_bbox.is_finite() {
                    return Err(Error::Render(
                        "non-finite rule bounds for text outline".into(),
                    ));
                }
                if !rects_overlap_interior(base_bbox, unit_cull) {
                    continue;
                }
                let needs_hard = !rect_strictly_inside(base_bbox, hard_rect);
                let path = builder.transform.map_rect_rule(text, bounds, unit)?;
                builder.push_target(path, line_travel_idx, unit_clip_idx, needs_hard)?;
            }
            RuleGeometry::Decoration { .. } => {
                let base_path = rule.path(text);
                let Some(base_bbox) = control_bbox(&base_path)? else {
                    continue;
                };
                if !rects_overlap_interior(base_bbox, unit_cull) {
                    continue;
                }
                let needs_hard = !rect_strictly_inside(base_bbox, hard_rect);
                let path = builder.transform.map_bez_path(&base_path)?;
                builder.push_target(path, line_travel_idx, unit_clip_idx, needs_hard)?;
            }
        }
    }
    Ok(())
}

fn formula_box_error(line_index: usize, ordinal: usize, image: &CanonicalImage) -> Error {
    let line = line_index + 1;
    let fragment = ordinal + 1;
    let asset = image.graphic.content.asset();
    let alt = image.graphic.declaration.get_alt_text();
    let source = asset.source_path();
    let mut detail = String::new();
    if let Some(alt) = alt {
        let _ = write!(detail, " (alt {alt:?})");
    }
    if let Some(path) = source {
        let _ = write!(detail, " (source {:?})", path.display());
    }
    if asset.is_raster() {
        Error::Render(
            format!(
                "cannot extract vector text outline for raster PNG FormulaBox on line {line}, fragment {fragment}{detail}: raster image has no vector geometry; replace with a vector source"
            )
            .into(),
        )
    } else {
        Error::Render(
            format!(
                "cannot extract vector text outline for SVG FormulaBox on line {line}, fragment {fragment}{detail}: vector FormulaBox outline extraction is not yet supported"
            )
            .into(),
        )
    }
}

fn resolve_fonts<'a>(
    slot: &'a mut Option<Arc<FrozenFontRegistry>>,
    command: &CanonicalPlannedText,
    scene: &RenderedScene,
) -> Result<&'a FrozenFontRegistry> {
    if slot.is_none() {
        let found = command
            .retained_fonts()
            .cloned()
            .or_else(|| scene.native_frozen_fonts())
            .ok_or_else(|| Error::Render("missing frozen fonts for text outline".into()))?;
        *slot = Some(found);
    }
    Ok(slot.as_deref().expect("resolved frozen font registry"))
}

struct CachedGlyph {
    metrics: DesignMetrics,
    ink: Option<GlyphInk>,
    path: BezPath,
    design_bbox: Option<kurbo::Rect>,
}

fn validate_cached_glyph(
    run: &ShapedTextRun,
    glyph: &PlannedGlyph,
    metrics: DesignMetrics,
    retained_ink: Option<GlyphInk>,
) -> Result<()> {
    if metrics.units_per_em != run.units_per_em
        || metrics.ascender != run.design_ascender
        || metrics.descender != run.design_descender
        || metrics.source != run.metric_source
    {
        return Err(Error::Render(
            "retained outline face metrics do not match the immutable text plan".into(),
        ));
    }
    if retained_ink != glyph.design_ink {
        let reason = if retained_ink.is_none() && glyph.design_ink.is_some() {
            "planned glyph has ink but its retained face has no outline"
        } else {
            "retained glyph outline ink does not match the immutable text plan"
        };
        return Err(Error::Render(reason.into()));
    }
    Ok(())
}

fn lookup_glyph<'a>(
    cache: &'a mut HashMap<(FaceIdentity, u16), CachedGlyph>,
    fonts: &FrozenFontRegistry,
    run: &ShapedTextRun,
    glyph: &PlannedGlyph,
) -> Result<&'a CachedGlyph> {
    if glyph.face != run.face {
        return Err(Error::Render(
            "planned glyph face does not match its immutable shaped run".into(),
        ));
    }
    let key = (glyph.face, glyph.glyph_id);
    if !cache.contains_key(&key) {
        let mut builder = FallibleGlyphBuilder::default();
        let (metrics, retained_ink) = fonts
            .outline_glyph(glyph.face, glyph.glyph_id, &mut builder)
            .map_err(|error| Error::from(error).with_prefix("planned glyph outlining"))?;
        validate_cached_glyph(run, glyph, metrics, retained_ink)?;
        if builder.invalid {
            return Err(Error::Render(
                "retained glyph outline contains a non-finite coordinate".into(),
            ));
        }
        if builder.allocation_failed {
            return Err(Error::Render("glyph path buffer reservation failed".into()));
        }
        if retained_ink.is_some() && builder.elements.is_empty() {
            return Err(Error::Render(
                "planned glyph has ink but its retained outline path is empty".into(),
            ));
        }
        let path = BezPath::from_vec(builder.elements);
        let design_bbox = control_bbox(&path)?;
        cache
            .try_reserve(1)
            .map_err(|_| Error::Render("glyph outline cache reservation failed".into()))?;
        cache.insert(
            key,
            CachedGlyph {
                metrics,
                ink: retained_ink,
                path,
                design_bbox,
            },
        );
    }
    let cached = cache.get(&key).expect("populated glyph cache entry");
    validate_cached_glyph(run, glyph, cached.metrics, cached.ink)?;
    Ok(cached)
}

#[derive(Default)]
struct FallibleGlyphBuilder {
    elements: Vec<PathEl>,
    invalid: bool,
    allocation_failed: bool,
}

impl FallibleGlyphBuilder {
    fn push(&mut self, el: PathEl) {
        if self.invalid || self.allocation_failed {
            return;
        }
        if self.elements.try_reserve(1).is_err() {
            self.allocation_failed = true;
            return;
        }
        self.elements.push(el);
    }
}

impl ttf_parser::OutlineBuilder for FallibleGlyphBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.push(PathEl::MoveTo(Point::new(f64::from(x), f64::from(y))));
        } else {
            self.invalid = true;
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.push(PathEl::LineTo(Point::new(f64::from(x), f64::from(y))));
        } else {
            self.invalid = true;
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if x1.is_finite() && y1.is_finite() && x.is_finite() && y.is_finite() {
            self.push(PathEl::QuadTo(
                Point::new(f64::from(x1), f64::from(y1)),
                Point::new(f64::from(x), f64::from(y)),
            ));
        } else {
            self.invalid = true;
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if x1.is_finite()
            && y1.is_finite()
            && x2.is_finite()
            && y2.is_finite()
            && x.is_finite()
            && y.is_finite()
        {
            self.push(PathEl::CurveTo(
                Point::new(f64::from(x1), f64::from(y1)),
                Point::new(f64::from(x2), f64::from(y2)),
                Point::new(f64::from(x), f64::from(y)),
            ));
        } else {
            self.invalid = true;
        }
    }

    fn close(&mut self) {
        self.push(PathEl::ClosePath);
    }
}

#[derive(Clone, Copy)]
enum UnitClipState {
    Unresolved,
    None,
    Empty,
    Active(usize, Rect),
}

fn resolve_unit_clip(
    text: &CanonicalTextPayload,
    unit: Option<Unit>,
    states: &mut [UnitClipState],
    builder: &mut OutlineAssembly,
) -> Result<UnitClipState> {
    let Some((_, unit_idx)) = unit else {
        return Ok(UnitClipState::None);
    };
    let Some(&state) = states.get(unit_idx) else {
        return Ok(UnitClipState::None);
    };
    if !matches!(state, UnitClipState::Unresolved) {
        return Ok(state);
    }
    let resolved = match text.unit_clip(unit) {
        None => UnitClipState::None,
        Some(mask) => {
            if let Some(bounds) = control_rect(&mask)? {
                let idx = builder.push_clip_path(&mask, FillRule::NonZero)?;
                UnitClipState::Active(idx, bounds)
            } else {
                UnitClipState::Empty
            }
        }
    };
    states[unit_idx] = resolved;
    Ok(resolved)
}

fn intersect_unit_cull(line_cull: Rect, state: UnitClipState) -> Option<(Rect, Option<usize>)> {
    match state {
        UnitClipState::None | UnitClipState::Unresolved => Some((line_cull, None)),
        UnitClipState::Empty => None,
        UnitClipState::Active(idx, bounds) => line_cull
            .intersection(bounds)
            .filter(|r| r.width() > 0. && r.height() > 0.)
            .map(|r| (r, Some(idx))),
    }
}

#[derive(Clone, Copy)]
enum SpaceTransform {
    Page {
        origin: (f64, f64),
    },
    Local {
        origin: Point,
        dir: Vec2,
        unrotated_origin: Option<Point>,
    },
}

impl SpaceTransform {
    fn from_command(
        text: &CanonicalTextPayload,
        origin: (f64, f64),
        space: OutlineSpace,
    ) -> Result<Self> {
        match space {
            OutlineSpace::Page => {
                if !origin.0.is_finite() || !origin.1.is_finite() {
                    return Err(Error::Render(
                        "non-finite page origin for text outline".into(),
                    ));
                }
                Ok(Self::Page { origin })
            }
            OutlineSpace::Local => {
                if text.text.paths.is_empty() {
                    let origin0 = text.lines[0].origin.value();
                    let line0_origin = Point::new(origin0.x, origin0.y);
                    let p0 = text.transform(None) * line0_origin;
                    let (sin, cos) = text.rotation_sin_cos;
                    let dir = Vec2::new(cos, sin);
                    validate_frame(p0, dir)?;
                    Ok(Self::Local {
                        origin: p0,
                        dir,
                        unrotated_origin: Some(line0_origin),
                    })
                } else {
                    let path0 = text.text.paths.first().ok_or_else(|| {
                        Error::Render("missing frozen path baseline for local text outline".into())
                    })?;
                    let center = text.center.value();
                    let p0 = Point::new(
                        center.x + path0.metrics.start_origin.0,
                        center.y + path0.metrics.start_origin.1,
                    );
                    let dir =
                        Vec2::new(path0.metrics.start_tangent.0, path0.metrics.start_tangent.1);
                    validate_frame(p0, dir)?;
                    if text.text.paths.len() == 1 && path0.rigid && !path0.individual() {
                        let origin0 = text.lines[0].origin.value();
                        let line0_origin = Point::new(origin0.x, origin0.y);
                        let p0_rigid = text.transform(None) * line0_origin;
                        let (sin, cos) = text.rotation_sin_cos;
                        let dir_rigid = Vec2::new(cos, sin);
                        if p0.distance(p0_rigid) <= 1e-6 && (dir - dir_rigid).hypot() <= 1e-6 {
                            validate_frame(p0_rigid, dir_rigid)?;
                            return Ok(Self::Local {
                                origin: p0_rigid,
                                dir: dir_rigid,
                                unrotated_origin: Some(line0_origin),
                            });
                        }
                    }
                    Ok(Self::Local {
                        origin: p0,
                        dir,
                        unrotated_origin: None,
                    })
                }
            }
        }
    }

    fn map_point(&self, p: Point) -> Result<Point> {
        let q = match *self {
            Self::Page { origin } => {
                if origin == (0.0, 0.0) {
                    p
                } else {
                    Point::new(p.x + origin.0, p.y + origin.1)
                }
            }
            Self::Local { origin, dir, .. } => {
                let dx = p.x - origin.x;
                let dy = p.y - origin.y;
                Point::new(dir.x * dx + dir.y * dy, -dir.y * dx + dir.x * dy)
            }
        };
        if !q.is_finite() {
            return Err(Error::Render(
                "text outline coordinate overflowed finite f64".into(),
            ));
        }
        Ok(q)
    }

    fn map_bez_path(&self, src: &BezPath) -> Result<BezPath> {
        let mut elements = Vec::new();
        reserve_source(&mut elements, src.elements().len())?;
        for (idx, el) in src.elements().iter().enumerate() {
            if idx.is_multiple_of(256) {
                operation::checkpoint()?;
            }
            elements.push(match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(self.map_point(p)?),
                PathEl::LineTo(p) => PathEl::LineTo(self.map_point(p)?),
                PathEl::QuadTo(c, p) => PathEl::QuadTo(self.map_point(c)?, self.map_point(p)?),
                PathEl::CurveTo(c1, c2, p) => {
                    PathEl::CurveTo(self.map_point(c1)?, self.map_point(c2)?, self.map_point(p)?)
                }
                PathEl::ClosePath => PathEl::ClosePath,
            });
        }
        Ok(BezPath::from_vec(elements))
    }

    fn map_glyph(
        &self,
        design: &BezPath,
        text: &CanonicalTextPayload,
        unit: Option<Unit>,
        glyph_origin: CanonicalPoint,
        scale: f64,
    ) -> Result<BezPath> {
        let mut elements = Vec::new();
        reserve_source(&mut elements, design.elements().len())?;
        if unit.is_none() {
            if let Self::Local {
                unrotated_origin: Some(line0),
                ..
            } = *self
            {
                let ox = glyph_origin.x.value() - line0.x;
                let oy = glyph_origin.y.value() - line0.y;
                let map = |p: Point| -> Result<Point> {
                    let q = Point::new(ox + scale * p.x, oy - scale * p.y);
                    if !q.is_finite() {
                        return Err(Error::Render(
                            "local glyph outline coordinate overflowed finite f64".into(),
                        ));
                    }
                    Ok(q)
                };
                for (idx, el) in design.elements().iter().enumerate() {
                    if idx.is_multiple_of(256) {
                        operation::checkpoint()?;
                    }
                    elements.push(match *el {
                        PathEl::MoveTo(p) => PathEl::MoveTo(map(p)?),
                        PathEl::LineTo(p) => PathEl::LineTo(map(p)?),
                        PathEl::QuadTo(c, p) => PathEl::QuadTo(map(c)?, map(p)?),
                        PathEl::CurveTo(c1, c2, p) => PathEl::CurveTo(map(c1)?, map(c2)?, map(p)?),
                        PathEl::ClosePath => PathEl::ClosePath,
                    });
                }
                return Ok(BezPath::from_vec(elements));
            }
        }
        let base_tf = text.glyph_transform(unit, glyph_origin, scale);
        for (idx, el) in design.elements().iter().enumerate() {
            if idx.is_multiple_of(256) {
                operation::checkpoint()?;
            }
            elements.push(match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(self.map_point(base_tf * p)?),
                PathEl::LineTo(p) => PathEl::LineTo(self.map_point(base_tf * p)?),
                PathEl::QuadTo(c, p) => {
                    PathEl::QuadTo(self.map_point(base_tf * c)?, self.map_point(base_tf * p)?)
                }
                PathEl::CurveTo(c1, c2, p) => PathEl::CurveTo(
                    self.map_point(base_tf * c1)?,
                    self.map_point(base_tf * c2)?,
                    self.map_point(base_tf * p)?,
                ),
                PathEl::ClosePath => PathEl::ClosePath,
            });
        }
        Ok(BezPath::from_vec(elements))
    }

    fn map_rect_rule(
        &self,
        text: &CanonicalTextPayload,
        bounds: CanonicalBox,
        unit: Option<Unit>,
    ) -> Result<BezPath> {
        let x0 = bounds.x.value();
        let y0 = bounds.y.value();
        let x1 = x0 + bounds.width.value();
        let y1 = y0 + bounds.height.value();
        let corners = [
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ];
        let mut elements = Vec::new();
        reserve_source(&mut elements, 5)?;
        let map = |p: Point| -> Result<Point> {
            if unit.is_none() {
                if let Self::Local {
                    unrotated_origin: Some(line0),
                    ..
                } = *self
                {
                    let q = Point::new(p.x - line0.x, p.y - line0.y);
                    if !q.is_finite() {
                        return Err(Error::Render(
                            "local rule outline coordinate overflowed finite f64".into(),
                        ));
                    }
                    return Ok(q);
                }
            }
            self.map_point(text.transform(unit) * p)
        };
        elements.push(PathEl::MoveTo(map(corners[0])?));
        for corner in &corners[1..] {
            elements.push(PathEl::LineTo(map(*corner)?));
        }
        elements.push(PathEl::ClosePath);
        Ok(BezPath::from_vec(elements))
    }

    fn rect_path(&self, rect: Rect) -> Result<BezPath> {
        let x0 = rect.left();
        let y0 = rect.top();
        let x1 = x0 + rect.width();
        let y1 = y0 + rect.height();
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return Err(Error::Render("non-finite clip rectangle".into()));
        }
        let mut elements = Vec::new();
        reserve_source(&mut elements, 5)?;
        elements.push(PathEl::MoveTo(self.map_point(Point::new(x0, y0))?));
        elements.push(PathEl::LineTo(self.map_point(Point::new(x1, y0))?));
        elements.push(PathEl::LineTo(self.map_point(Point::new(x1, y1))?));
        elements.push(PathEl::LineTo(self.map_point(Point::new(x0, y1))?));
        elements.push(PathEl::ClosePath);
        Ok(BezPath::from_vec(elements))
    }
}

fn validate_frame(origin: Point, dir: Vec2) -> Result<()> {
    if !origin.is_finite() || !dir.is_finite() || dir.hypot() <= 0.0 {
        return Err(Error::Render(
            "invalid frozen baseline frame for local text outline".into(),
        ));
    }
    Ok(())
}

type ClipCacheKey = (Option<usize>, Option<usize>, bool);

struct OutlineAssembly {
    transform: SpaceTransform,
    hard_rect: Rect,
    hard_rect_idx: Option<usize>,
    ancestor_indices: Vec<usize>,
    owned_paths: Vec<(BezPath, FillRule)>,
    clip_pool: Vec<usize>,
    target_specs: Vec<(usize, Range<usize>)>,
    last_clip: Option<(ClipCacheKey, Range<usize>)>,
}

impl OutlineAssembly {
    fn new(
        transform: SpaceTransform,
        hard_rect: Rect,
        ancestor_clips: &[ClipPath],
    ) -> Result<Self> {
        let mut owned_paths = Vec::new();
        reserve_source(&mut owned_paths, ancestor_clips.len())?;
        let mut ancestor_indices = Vec::new();
        reserve_source(&mut ancestor_indices, ancestor_clips.len())?;
        for clip in ancestor_clips {
            operation::check()?;
            let idx = owned_paths.len();
            owned_paths.push((transform.map_bez_path(&clip.path)?, clip.rule));
            ancestor_indices.push(idx);
        }
        Ok(Self {
            transform,
            hard_rect,
            hard_rect_idx: None,
            ancestor_indices,
            owned_paths,
            clip_pool: Vec::new(),
            target_specs: Vec::new(),
            last_clip: None,
        })
    }

    fn push_clip_path(&mut self, base_path: &BezPath, rule: FillRule) -> Result<usize> {
        let idx = self.owned_paths.len();
        reserve_source(&mut self.owned_paths, 1)?;
        self.owned_paths
            .push((self.transform.map_bez_path(base_path)?, rule));
        Ok(idx)
    }

    fn clip_range(
        &mut self,
        line_travel_idx: Option<usize>,
        unit_clip_idx: Option<usize>,
        needs_hard: bool,
    ) -> Result<Range<usize>> {
        let key = (line_travel_idx, unit_clip_idx, needs_hard);
        if let Some((cached_key, ref range)) = self.last_clip {
            if cached_key == key {
                return Ok(range.clone());
            }
        }
        let hard_idx = if needs_hard {
            if let Some(idx) = self.hard_rect_idx {
                Some(idx)
            } else {
                let idx = self.owned_paths.len();
                reserve_source(&mut self.owned_paths, 1)?;
                self.owned_paths
                    .push((self.transform.rect_path(self.hard_rect)?, FillRule::NonZero));
                self.hard_rect_idx = Some(idx);
                Some(idx)
            }
        } else {
            None
        };
        let count = usize::from(hard_idx.is_some())
            .checked_add(self.ancestor_indices.len())
            .and_then(|n| n.checked_add(usize::from(line_travel_idx.is_some())))
            .and_then(|n| n.checked_add(usize::from(unit_clip_idx.is_some())))
            .ok_or_else(|| Error::Render("text outline clip list overflow".into()))?;
        let start = self.clip_pool.len();
        reserve_source(&mut self.clip_pool, count)?;
        if let Some(idx) = hard_idx {
            self.clip_pool.push(idx);
        }
        self.clip_pool.extend_from_slice(&self.ancestor_indices);
        if let Some(idx) = line_travel_idx {
            self.clip_pool.push(idx);
        }
        if let Some(idx) = unit_clip_idx {
            self.clip_pool.push(idx);
        }
        let range = start..self.clip_pool.len();
        self.last_clip = Some((key, range.clone()));
        Ok(range)
    }

    fn push_target(
        &mut self,
        path: BezPath,
        line_travel_idx: Option<usize>,
        unit_clip_idx: Option<usize>,
        needs_hard: bool,
    ) -> Result<()> {
        let clip_range = self.clip_range(line_travel_idx, unit_clip_idx, needs_hard)?;
        let shape_idx = self.owned_paths.len();
        reserve_source(&mut self.owned_paths, 1)?;
        self.owned_paths.push((path, FillRule::NonZero));
        reserve_source(&mut self.target_specs, 1)?;
        self.target_specs.push((shape_idx, clip_range));
        Ok(())
    }

    fn finish(self) -> Result<Path2D> {
        if self.target_specs.is_empty() {
            return Ok(Path2D::new());
        }
        let mut components = Vec::new();
        reserve_source(&mut components, self.owned_paths.len())?;
        for (path, fill_rule) in &self.owned_paths {
            components.push(RegionComponent {
                path,
                fill_rule: *fill_rule,
            });
        }
        let mut targets = Vec::new();
        reserve_source(&mut targets, self.target_specs.len())?;
        for (shape, range) in &self.target_specs {
            targets.push(RegionTarget {
                shape: *shape,
                clips: &self.clip_pool[range.clone()],
            });
        }
        let unioned = union_clipped_regions(&components, &targets)?;
        if unioned.elements().is_empty() {
            return Ok(Path2D::new());
        }
        Path2D::from_bez_checked(&unioned, FillRule::NonZero)
    }
}

fn control_bbox(path: &BezPath) -> Result<Option<kurbo::Rect>> {
    let mut bounds: Option<kurbo::Rect> = None;
    let mut include = |p: Point| -> Result<()> {
        if !p.is_finite() {
            return Err(Error::Render(
                "non-finite path coordinate in text outline".into(),
            ));
        }
        bounds = Some(match bounds {
            None => kurbo::Rect::from_points(p, p),
            Some(rect) => rect.union_pt(p),
        });
        Ok(())
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => include(p)?,
            PathEl::QuadTo(c, p) => {
                include(c)?;
                include(p)?;
            }
            PathEl::CurveTo(c1, c2, p) => {
                include(c1)?;
                include(c2)?;
                include(p)?;
            }
            PathEl::ClosePath => {}
        }
    }
    Ok(bounds)
}

fn control_rect(path: &BezPath) -> Result<Option<Rect>> {
    let Some(b) = control_bbox(path)? else {
        return Ok(None);
    };
    if b.width() <= 0.0 || b.height() <= 0.0 {
        return Ok(None);
    }
    Ok(Some(Rect::new(b.x0, b.y0, b.width(), b.height())?))
}

fn rects_overlap_interior(a: kurbo::Rect, b: Rect) -> bool {
    let bx0 = b.left();
    let by0 = b.top();
    let bx1 = bx0 + b.width();
    let by1 = by0 + b.height();
    a.x0 < bx1 && a.x1 > bx0 && a.y0 < by1 && a.y1 > by0
}

fn rect_strictly_inside(a: kurbo::Rect, b: Rect) -> bool {
    let bx0 = b.left();
    let by0 = b.top();
    let bx1 = bx0 + b.width();
    let by1 = by0 + b.height();
    bx0 < a.x0 && a.x1 < bx1 && by0 < a.y0 && a.y1 < by1
}
