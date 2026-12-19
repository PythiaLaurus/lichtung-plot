//! Single-pass frozen entity outline extraction for native placed and standalone text.

pub(crate) mod formula;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use kurbo::{BezPath, PathEl, Point, Shape as _, Vec2};

use super::{TextBounds, TextService};
use crate::data::source::reserve_source;
use crate::elements::drawn_store::ScopeKind;
use crate::elements::Path2D;
use crate::errors::OperationPhase;
use crate::font::canonical::{FaceIdentity, FrozenFontRegistry, SealedTextVerifier};
use crate::layout::text::{PlannedGlyph, ResolvedTextPlan, ShapedTextRun, TextLinePlan};
use crate::layout::Rect;
use crate::operation::{self, OperationOptions};
use crate::render::backend::validate_clip_region;
use crate::render::coordinates::{CanonicalBox, CanonicalPoint};
use crate::render::ink::geometry::ClipPath;
use crate::render::primitives::{
    outline_design_glyph, validate_design_glyph, CanonicalPlannedText, CanonicalRule,
    CanonicalTextLine, CanonicalTextPayload, DesignGlyph, RuleGeometry, Unit,
};
use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
use crate::scene::RenderedScene;
use crate::style::FillRule;
use crate::theme::TextTheme;
use crate::{Error, Result, Text};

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

impl Text {
    /// Extract the solid vector outline using Publication's TextPanel body role and
    /// local instructions, in pre-placement local CSS coordinates anchored at the
    /// first line's pen origin `(0, 0)` (`+x` right, `+y` down).
    pub fn outline(&self) -> Result<Path2D> {
        self.outline_with_operation(&OperationOptions::default())
    }

    /// Extract the standalone outline with cooperative cancellation and the default role.
    pub fn outline_with_operation(&self, options: &OperationOptions) -> Result<Path2D> {
        self.with_local_plan(None, None, options, standalone_outline)
    }

    /// Extract the standalone outline with a base role and optional additional local
    /// maxima. A block style replaces the role; each supplied maximum intersects the
    /// authored maximum. Use `None` for no additional constraints.
    pub fn outline_with(
        &self,
        role: &TextTheme,
        bounds: impl Into<Option<TextBounds>>,
    ) -> Result<Path2D> {
        self.outline_with_options_with_operation(role, bounds, &OperationOptions::default())
    }

    /// Like [`Self::outline_with`], with cooperative cancellation for this operation.
    pub fn outline_with_options_with_operation(
        &self,
        role: &TextTheme,
        bounds: impl Into<Option<TextBounds>>,
        options: &OperationOptions,
    ) -> Result<Path2D> {
        self.with_local_plan(Some(role), bounds.into(), options, standalone_outline)
    }
}

fn standalone_outline(plan: &ResolvedTextPlan, service: &TextService) -> Result<Path2D> {
    if plan.lines.is_empty() {
        return Ok(Path2D::new());
    }
    operation::phase(OperationPhase::Freeze)?;
    let environment = service.prepared_font_environment()?;
    environment.operation()?.seal_fonts()?;
    let verifier = SealedTextVerifier::new(environment);
    verifier.validate_measured(plan)?;
    let fonts = verifier.retain_fonts()?;
    let text = CanonicalTextPayload::standalone(plan)?;
    operation::phase(OperationPhase::Write)?;
    let images = formula::prepare(&text)?;
    let transform = SpaceTransform::from_command(&text, (0., 0.), OutlineSpace::Local)?;
    extract_frozen(&text, Some(fonts), images, transform, None)
}

pub(crate) fn extract_outline(
    command: &CanonicalPlannedText,
    scene: &RenderedScene,
    origin: (f64, f64),
    scopes: &[&ScopeKind],
    placement: Option<crate::composition::ClippedView>,
    space: OutlineSpace,
) -> Result<Path2D> {
    let text = &command.0;
    let images = formula::prepare(text)?;
    if text.lines.is_empty() || text.suppressed {
        return Ok(Path2D::new());
    }
    let Some(clips) = collect_clips(text, scene, scopes, placement)? else {
        return Ok(Path2D::new());
    };
    let mut transform = SpaceTransform::from_command(text, origin, space)?;
    if let (Some(placement), SpaceTransform::Page { origin, scale }) = (placement, &mut transform) {
        origin.0 += placement.view.translation().0;
        origin.1 += placement.view.translation().1;
        *scale = placement.view.scale();
    }
    let fonts = command
        .retained_fonts()
        .cloned()
        .or_else(|| scene.native_frozen_fonts());
    extract_frozen(text, fonts, images, transform, Some(clips))
}

fn extract_frozen(
    text: &CanonicalTextPayload,
    fonts: Option<Arc<FrozenFontRegistry>>,
    images: formula::Outlines,
    transform: SpaceTransform,
    clips: Option<(Rect, Rect, Vec<ClipPath>)>,
) -> Result<Path2D> {
    let (hard_rect, cull_rect, ancestor_clips) = match clips {
        Some((hard, cull, paths)) => (Some(hard), Some(cull), paths),
        None => (None, None, Vec::new()),
    };
    let mut extractor = OutlineExtractor {
        text,
        cull_rect,
        assembly: OutlineAssembly::new(transform, hard_rect, &ancestor_clips)?,
        fonts,
        images,
        glyph_cache: HashMap::new(),
    };
    for (line_index, (line, placed)) in text.text.lines.iter().zip(&text.lines).enumerate() {
        operation::checkpoint()?;
        extractor.append_line(line_index, line, placed)?;
    }
    extractor.assembly.finish()
}

fn collect_clips(
    text: &CanonicalTextPayload,
    scene: &RenderedScene,
    scopes: &[&ScopeKind],
    placement: Option<crate::composition::ClippedView>,
) -> Result<Option<(Rect, Rect, Vec<ClipPath>)>> {
    let viewport = scene.viewport()?;
    let mut hard_rect = match placement {
        Some(placement) => placement.visible(viewport)?,
        None => Some(viewport),
    };
    let mut cull_rect = hard_rect;
    let height = placement.map_or(viewport.height(), |placement| placement.view.layout_height);
    let mut ancestor_clips: Vec<ClipPath> = Vec::new();
    for scope in scopes {
        operation::check()?;
        match scope {
            ScopeKind::RectClip(rect) => {
                let bounds = Rect::from_canonical(CanonicalBox::from_bottom_up(
                    validate_clip_region(*rect)?,
                    height,
                )?)?;
                hard_rect = hard_rect.and_then(|r| r.intersection(bounds));
                cull_rect = cull_rect.and_then(|r| r.intersection(bounds));
            }
            // Transparent ancestor groups still own a real repaintable outline.
            ScopeKind::Group { .. } => {}
            ScopeKind::PathClip { contour, fill_rule } => {
                let clip = ClipPath::new(contour, *fill_rule);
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

struct CachedGlyph {
    design: DesignGlyph,
    design_bbox: Option<kurbo::Rect>,
}

struct OutlineExtractor<'a> {
    text: &'a CanonicalTextPayload,
    cull_rect: Option<Rect>,
    assembly: OutlineAssembly,
    fonts: Option<Arc<FrozenFontRegistry>>,
    images: formula::Outlines,
    glyph_cache: HashMap<(FaceIdentity, u16), CachedGlyph>,
}

impl OutlineExtractor<'_> {
    fn append_line(
        &mut self,
        line_index: usize,
        line: &TextLinePlan,
        placed: &CanonicalTextLine,
    ) -> Result<()> {
        let text = self.text;
        let (line_cull, line_travel_idx) = if let Some(travel) = text.travel_clip(line_index) {
            let Some(bounds) = control_rect(&travel)? else {
                return Ok(());
            };
            let Some(next_cull) = intersect_cull(self.cull_rect, bounds) else {
                return Ok(());
            };
            let idx = self.assembly.push_clip_path(&travel, FillRule::NonZero)?;
            (Some(next_cull), Some(idx))
        } else {
            (self.cull_rect, None)
        };

        let unit_count = text
            .text
            .paths
            .get(line_index)
            .map_or(0, |p| p.unit_clips.len());
        let mut unit_states = Vec::new();
        reserve_source(&mut unit_states, unit_count)?;
        unit_states.resize(unit_count, UnitClipState::Unresolved);

        self.append_runs(line, placed, &mut unit_states, line_cull, line_travel_idx)?;
        self.append_rules(placed, &mut unit_states, line_cull, line_travel_idx)?;
        for image in &placed.images {
            operation::check()?;
            let clip = resolve_unit_clip(text, image.unit, &mut unit_states, &mut self.assembly)?;
            let Some((cull, index)) = intersect_unit_cull(line_cull, clip) else {
                continue;
            };
            let local = &self.images[&Arc::as_ptr(&image.graphic)];
            let offset = Vec2::new(image.viewport.x.value(), image.viewport.y.value());
            let transform = text.transform(image.unit);
            let Some(bounds) = control_bbox(local)? else {
                continue;
            };
            let bbox = transform.transform_rect_bbox(bounds + offset);
            if !bbox.is_finite() {
                return Err(Error::Render("non-finite placed FormulaBox bounds".into()));
            }
            if !rects_overlap_interior(bbox, cull) {
                continue;
            }
            let space = self.assembly.transform;
            let path = match (space, image.unit) {
                (
                    SpaceTransform::Local {
                        unrotated_origin: Some(pen),
                        ..
                    },
                    None,
                ) => map_bez_path(local, |p| check_finite_point(p + (offset - pen.to_vec2())))?,
                _ => map_bez_path(local, |p| space.map_point(transform * (p + offset)))?,
            };
            self.assembly
                .push_target(path, line_travel_idx, index, bbox)?;
        }
        Ok(())
    }

    fn append_runs(
        &mut self,
        line: &TextLinePlan,
        placed: &CanonicalTextLine,
        unit_states: &mut [UnitClipState],
        line_cull: Option<Rect>,
        line_travel_idx: Option<usize>,
    ) -> Result<()> {
        let text = self.text;
        for placed_run in &placed.runs {
            operation::check()?;
            let unit_clip =
                resolve_unit_clip(text, placed_run.unit, unit_states, &mut self.assembly)?;
            let Some((unit_cull, unit_clip_idx)) = intersect_unit_cull(line_cull, unit_clip) else {
                continue;
            };
            let run = placed_run.shaped(line);
            let glyphs = placed_run.glyph_slice(line);
            if glyphs.is_empty() {
                continue;
            }
            let scale = placed_run.font_size / f64::from(run.units_per_em);
            for (glyph_idx, (glyph, position)) in glyphs.iter().zip(&placed_run.glyphs).enumerate()
            {
                if glyph_idx.is_multiple_of(64) {
                    operation::checkpoint()?;
                }
                operation::check()?;
                let (design_bbox, key) = self.ensure_glyph(run, glyph)?;
                let Some(design_bbox) = design_bbox else {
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
                let design_path = &self.glyph_cache[&key].design.path;
                let placed_path = self.assembly.transform.map_glyph(
                    design_path,
                    text,
                    placed_run.unit,
                    *position,
                    scale,
                )?;
                self.assembly.push_target(
                    placed_path,
                    line_travel_idx,
                    unit_clip_idx,
                    base_bbox,
                )?;
            }
        }
        Ok(())
    }

    fn append_rules(
        &mut self,
        placed: &CanonicalTextLine,
        unit_states: &mut [UnitClipState],
        line_cull: Option<Rect>,
        line_travel_idx: Option<usize>,
    ) -> Result<()> {
        let text = self.text;
        for rule in &placed.rules {
            operation::check()?;
            let unit_clip = resolve_unit_clip(text, rule.unit(), unit_states, &mut self.assembly)?;
            let Some((unit_cull, unit_clip_idx)) = intersect_unit_cull(line_cull, unit_clip) else {
                continue;
            };
            let Some((base_bbox, path)) =
                self.assembly.transform.map_rule(text, rule, unit_cull)?
            else {
                continue;
            };
            self.assembly
                .push_target(path, line_travel_idx, unit_clip_idx, base_bbox)?;
        }
        Ok(())
    }

    fn ensure_glyph(
        &mut self,
        run: &ShapedTextRun,
        glyph: &PlannedGlyph,
    ) -> Result<(Option<kurbo::Rect>, (FaceIdentity, u16))> {
        let key = (glyph.face, glyph.glyph_id);
        if !self.glyph_cache.contains_key(&key) {
            let fonts = self
                .fonts
                .as_deref()
                .ok_or_else(|| Error::Render("missing frozen fonts for text outline".into()))?;
            let design = outline_design_glyph(fonts, run, glyph)?;
            let design_bbox = control_bbox(&design.path)?;
            self.glyph_cache
                .try_reserve(1)
                .map_err(|_| Error::Render("glyph outline cache reservation failed".into()))?;
            self.glyph_cache.insert(
                key,
                CachedGlyph {
                    design,
                    design_bbox,
                },
            );
        }
        let cached = &self.glyph_cache[&key];
        validate_design_glyph(run, glyph, cached.design.metrics, cached.design.ink)?;
        Ok((cached.design_bbox, key))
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
    assembly: &mut OutlineAssembly,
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
                let idx = assembly.push_clip_path(&mask, FillRule::NonZero)?;
                UnitClipState::Active(idx, bounds)
            } else {
                UnitClipState::Empty
            }
        }
    };
    states[unit_idx] = resolved;
    Ok(resolved)
}

// A standalone outline has no viewport. None here means unbounded, never empty.
fn intersect_cull(cull: Option<Rect>, bounds: Rect) -> Option<Rect> {
    cull.map_or(Some(bounds), |r| r.intersection(bounds))
        .filter(|r| r.width() > 0. && r.height() > 0.)
}

fn intersect_unit_cull(
    line_cull: Option<Rect>,
    state: UnitClipState,
) -> Option<(Option<Rect>, Option<usize>)> {
    match state {
        UnitClipState::None | UnitClipState::Unresolved => Some((line_cull, None)),
        UnitClipState::Empty => None,
        UnitClipState::Active(idx, bounds) => {
            intersect_cull(line_cull, bounds).map(|r| (Some(r), Some(idx)))
        }
    }
}

#[derive(Clone, Copy)]
enum SpaceTransform {
    Page {
        scale: (f64, f64),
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
                Ok(Self::Page {
                    origin,
                    scale: (1., 1.),
                })
            }
            OutlineSpace::Local => {
                // Only ordinary text or a single genuinely straight, unsplit rigid path
                // line uses the command-level placement transform for exact analytical
                // rotation cancellation; any curved path always uses its frozen start frame.
                let use_command_transform = text.text.paths.is_empty()
                    || (text.text.paths.len() == 1
                        && text.text.paths[0].straight
                        && !text.text.paths[0].individual());
                if use_command_transform {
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
            Self::Page { origin, scale } => {
                if origin == (0.0, 0.0) && scale == (1., 1.) {
                    p
                } else {
                    Point::new(p.x * scale.0 + origin.0, p.y * scale.1 + origin.1)
                }
            }
            Self::Local { origin, dir, .. } => {
                let dx = p.x - origin.x;
                let dy = p.y - origin.y;
                Point::new(dir.x * dx + dir.y * dy, -dir.y * dx + dir.x * dy)
            }
        };
        check_finite_point(q)
    }

    fn map_path(&self, src: &BezPath) -> Result<BezPath> {
        map_bez_path(src, |p| self.map_point(p))
    }

    fn map_glyph(
        &self,
        design: &BezPath,
        text: &CanonicalTextPayload,
        unit: Option<Unit>,
        glyph_origin: CanonicalPoint,
        scale: f64,
    ) -> Result<BezPath> {
        if unit.is_none() {
            if let Self::Local {
                unrotated_origin: Some(line0),
                ..
            } = *self
            {
                let ox = glyph_origin.x.value() - line0.x;
                let oy = glyph_origin.y.value() - line0.y;
                return map_bez_path(design, |p| {
                    check_finite_point(Point::new(ox + scale * p.x, oy - scale * p.y))
                });
            }
        }
        let base_tf = text.glyph_transform(unit, glyph_origin, scale);
        map_bez_path(design, |p| self.map_point(base_tf * p))
    }

    fn map_rule(
        &self,
        text: &CanonicalTextPayload,
        rule: &CanonicalRule,
        cull: Option<Rect>,
    ) -> Result<Option<(kurbo::Rect, BezPath)>> {
        if let RuleGeometry::Rectangle { bounds, unit } = rule.geometry {
            if bounds.width.units() <= 0 || bounds.height.units() <= 0 {
                return Ok(None);
            }
            if unit.is_none() {
                if let Self::Local {
                    unrotated_origin: Some(line0),
                    ..
                } = *self
                {
                    let rect = kurbo::Rect::from_origin_size(
                        (bounds.x.value(), bounds.y.value()),
                        (bounds.width.value(), bounds.height.value()),
                    );
                    let base_bbox = text.transform(None).transform_rect_bbox(rect);
                    if !base_bbox.is_finite() {
                        return Err(Error::Render(
                            "non-finite rule bounds for text outline".into(),
                        ));
                    }
                    if !rects_overlap_interior(base_bbox, cull) {
                        return Ok(None);
                    }
                    let path = map_bez_path(&rect.to_path(0.), |p| {
                        check_finite_point(Point::new(p.x - line0.x, p.y - line0.y))
                    })?;
                    return Ok(Some((base_bbox, path)));
                }
            }
        }
        let base_path = rule.path(text);
        let Some(base_bbox) = control_bbox(&base_path)? else {
            return Ok(None);
        };
        if !rects_overlap_interior(base_bbox, cull) {
            return Ok(None);
        }
        Ok(Some((base_bbox, self.map_path(&base_path)?)))
    }

    fn rect_path(&self, rect: Rect) -> Result<BezPath> {
        let base =
            kurbo::Rect::from_origin_size((rect.left(), rect.top()), (rect.width(), rect.height()));
        if !base.is_finite() {
            return Err(Error::Render("non-finite clip rectangle".into()));
        }
        self.map_path(&base.to_path(0.))
    }
}

fn check_finite_point(p: Point) -> Result<Point> {
    if !p.is_finite() {
        return Err(Error::Render(
            "text outline coordinate overflowed finite f64".into(),
        ));
    }
    Ok(p)
}

fn map_bez_path(src: &BezPath, mut map: impl FnMut(Point) -> Result<Point>) -> Result<BezPath> {
    let mut elements = Vec::new();
    reserve_source(&mut elements, src.elements().len())?;
    for (idx, el) in src.elements().iter().enumerate() {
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
    Ok(BezPath::from_vec(elements))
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
    hard_rect: Option<Rect>,
    hard_rect_idx: Option<usize>,
    ancestor_indices: Vec<usize>,
    regions: Regions,
    last_clip: Option<(ClipCacheKey, Range<usize>)>,
}

#[derive(Default)]
struct Regions {
    owned_paths: Vec<(BezPath, FillRule)>,
    clip_pool: Vec<usize>,
    target_specs: Vec<(usize, Range<usize>)>,
}

impl OutlineAssembly {
    fn new(
        transform: SpaceTransform,
        hard_rect: Option<Rect>,
        ancestor_clips: &[ClipPath],
    ) -> Result<Self> {
        let mut owned_paths = Vec::new();
        reserve_source(&mut owned_paths, ancestor_clips.len())?;
        let mut ancestor_indices = Vec::new();
        reserve_source(&mut ancestor_indices, ancestor_clips.len())?;
        for clip in ancestor_clips {
            operation::check()?;
            let idx = owned_paths.len();
            owned_paths.push((transform.map_path(&clip.path)?, clip.rule));
            ancestor_indices.push(idx);
        }
        Ok(Self {
            transform,
            hard_rect,
            hard_rect_idx: None,
            ancestor_indices,
            regions: Regions {
                owned_paths,
                ..Regions::default()
            },
            last_clip: None,
        })
    }

    fn push_clip_path(&mut self, base_path: &BezPath, rule: FillRule) -> Result<usize> {
        self.regions.add(self.transform.map_path(base_path)?, rule)
    }

    fn clip_range(
        &mut self,
        line_travel_idx: Option<usize>,
        unit_clip_idx: Option<usize>,
        base_bbox: kurbo::Rect,
    ) -> Result<Range<usize>> {
        let hard = self
            .hard_rect
            .filter(|r| !rect_strictly_inside(base_bbox, *r));
        let key = (line_travel_idx, unit_clip_idx, hard.is_some());
        if let Some((cached_key, ref range)) = self.last_clip {
            if cached_key == key {
                return Ok(range.clone());
            }
        }
        let hard_idx = if let Some(rect) = hard {
            if let Some(idx) = self.hard_rect_idx {
                Some(idx)
            } else {
                let idx = self
                    .regions
                    .add(self.transform.rect_path(rect)?, FillRule::NonZero)?;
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
        let pool = &mut self.regions.clip_pool;
        let start = pool.len();
        reserve_source(pool, count)?;
        if let Some(idx) = hard_idx {
            pool.push(idx);
        }
        pool.extend_from_slice(&self.ancestor_indices);
        if let Some(idx) = line_travel_idx {
            pool.push(idx);
        }
        if let Some(idx) = unit_clip_idx {
            pool.push(idx);
        }
        let range = start..pool.len();
        self.last_clip = Some((key, range.clone()));
        Ok(range)
    }

    fn push_target(
        &mut self,
        path: BezPath,
        line_travel_idx: Option<usize>,
        unit_clip_idx: Option<usize>,
        base_bbox: kurbo::Rect,
    ) -> Result<()> {
        let clip_range = self.clip_range(line_travel_idx, unit_clip_idx, base_bbox)?;
        self.regions.target(path, FillRule::NonZero, clip_range)
    }

    fn finish(self) -> Result<Path2D> {
        let unioned = self.regions.union()?;
        if unioned.elements().is_empty() {
            return Ok(Path2D::new());
        }
        Path2D::from_bez_checked(&unioned, FillRule::NonZero)
    }
}

impl Regions {
    fn add(&mut self, path: BezPath, rule: FillRule) -> Result<usize> {
        let index = self.owned_paths.len();
        reserve_source(&mut self.owned_paths, 1)?;
        self.owned_paths.push((path, rule));
        Ok(index)
    }

    fn target(&mut self, path: BezPath, rule: FillRule, clips: Range<usize>) -> Result<()> {
        let shape = self.add(path, rule)?;
        reserve_source(&mut self.target_specs, 1)?;
        self.target_specs.push((shape, clips));
        Ok(())
    }

    fn union(self) -> Result<BezPath> {
        if self.target_specs.is_empty() {
            return Ok(BezPath::new());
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
        union_clipped_regions(&components, &targets)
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

fn rects_overlap_interior(a: kurbo::Rect, cull: Option<Rect>) -> bool {
    let Some(b) = cull else {
        return true;
    };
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
