//! Link selected line-local geometry to its immutable shaped sources. Keep
//! visual paint order and logical reading order as indices into the same data.
use super::{
    storage, CanonicalBox, CanonicalCoordinate as Coord, CanonicalPoint, Color, Error, FinalStage,
};
use crate::layout::text::{
    inline::boxes::Fragment, path::PathFill, ResolvedTextStyle, ShapedTextRun, TextInkBounds,
    TextLinePlan,
};
use kurbo::{Affine, BezPath, Point, Shape};

/// (selected line, visual pen unit within that line).
pub(crate) type Unit = (usize, usize);

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalTextRun {
    pub(crate) origin: Option<CanonicalPoint>,
    pub(crate) glyphs: Vec<CanonicalPoint>,
    pub(crate) font_size: f64,
    pub(crate) family: Option<String>,
    source: Source,
    first: usize,
    pub(crate) span: crate::layout::text::TextSourceSpan,
    pub(crate) unit: Option<Unit>,
}

#[derive(Debug, PartialEq, Copy, Clone)]
enum Source {
    Prose(usize),
    Object(usize, usize),
}

impl CanonicalTextRun {
    pub(crate) fn fragment<'a>(&self, line: &'a TextLinePlan) -> Option<&'a Fragment> {
        match self.source {
            Source::Prose(_) => None,
            Source::Object(i, j) => Some(&line.objects[i].runs[j]),
        }
    }

    pub(crate) fn shaped<'a>(&self, line: &'a TextLinePlan) -> &'a ShapedTextRun {
        match self.source {
            Source::Prose(i) => &line.runs[i],
            Source::Object(i, j) => &line.objects[i].runs[j].run,
        }
    }

    pub(crate) fn glyph_slice<'a>(
        &self,
        line: &'a TextLinePlan,
    ) -> &'a [crate::layout::text::PlannedGlyph] {
        &self.shaped(line).glyphs[self.first..self.first + self.glyphs.len()]
    }

    pub(crate) fn reading_key(&self, line: &TextLinePlan) -> (u32, usize, usize) {
        match self.source {
            Source::Prose(_) => (self.span.start_byte, 0, 0),
            Source::Object(i, j) => (
                line.objects[i].span.start_byte,
                line.objects[i].runs[j].reading,
                j,
            ),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalRule {
    pub(crate) before_run: usize,
    pub(crate) geometry: RuleGeometry,
    pub(crate) paint: Color,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum RuleGeometry {
    Rectangle {
        bounds: CanonicalBox,
        unit: Option<Unit>,
    },
    PathFill {
        line: usize,
        index: usize,
    },
}

impl CanonicalRule {
    pub(crate) fn unit(&self) -> Option<Unit> {
        match self.geometry {
            RuleGeometry::Rectangle { unit, .. } => unit,
            RuleGeometry::PathFill { .. } => None,
        }
    }

    pub(crate) fn groups<'a>(
        &self,
        text: &'a super::CanonicalTextPayload,
    ) -> Option<&'a crate::layout::text::path::OpacityGroups> {
        if let RuleGeometry::PathFill { line, index } = self.geometry {
            text.text.paths[line].fills[index].groups.as_deref()
        } else {
            None
        }
    }

    /// Actual page-space fill, also for consumers of native text outlines.
    pub(crate) fn path(&self, text: &super::CanonicalTextPayload) -> BezPath {
        match self.geometry {
            RuleGeometry::Rectangle { bounds, unit } => {
                let rect = kurbo::Rect::from_origin_size(
                    (bounds.x.value(), bounds.y.value()),
                    (bounds.width.value(), bounds.height.value()),
                );
                text.transform(unit) * rect.to_path(0.)
            }
            RuleGeometry::PathFill { line, index } => {
                let plan = &text.text.paths[line];
                let center = text.center.value();
                Affine::translate((center.x, center.y)) * &plan.fills[index].path
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalImage {
    pub(crate) unit: Option<Unit>,
    pub(crate) before_run: usize,
    pub(crate) viewport: CanonicalBox,
    pub(crate) support: Option<CanonicalBox>,
    pub(crate) graphic: std::sync::Arc<crate::layout::text::inline::boxes::Graphic>,
    pub(crate) reading: (u32, usize, usize),
}

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalTextLine {
    pub(crate) images: Vec<CanonicalImage>,
    pub(crate) image_order: Vec<usize>,
    pub(crate) origin: CanonicalPoint,
    pub(crate) runs: Vec<CanonicalTextRun>,
    pub(crate) rules: Vec<CanonicalRule>,
    pub(crate) order: Vec<usize>,
    pub(crate) isolate_runs: bool,
}

fn overflow() -> Error {
    Error::Render("planned text absolute placement overflowed".into())
}

fn push_pen(fills: &mut Vec<PathFill>, path: &BezPath, paint: Color) -> crate::Result<()> {
    let ink = crate::render::ink::geometry::close_for_fill(path);
    if !ink.is_empty() {
        fills
            .try_reserve(1)
            .map_err(|_| Error::Render("pen fill allocation failed".into()))?;
        fills.push(PathFill::pen(ink, paint));
    }
    Ok(())
}

impl CanonicalTextLine {
    /// Path placement may split one prose run into many visual clusters.
    /// Count the original logical fragment only once in image diagnostics.
    pub(crate) fn image_fragment(&self, line: &TextLinePlan, ordinal: usize) -> usize {
        let key = self.images[self.image_order[ordinal]].reading;
        self.runs
            .iter()
            .filter(|run| run.first == 0 && run.reading_key(line) < key)
            .count()
            + ordinal
            + 1
    }

    pub(super) fn new(
        line: &TextLinePlan,
        style: &ResolvedTextStyle,
        path: Option<(usize, &crate::layout::text::path::PathPlan)>,
        x: i64,
        baseline: i64,
        height: f64,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let origin = CanonicalPoint {
            x: Coord::from_quanta(x),
            y: Coord::from_quanta(baseline),
        }
        .inverted(height)?;
        Self::at(line, style, path, origin, stage)
    }

    /// Walk the selected pen once in visual paint order, before placement.
    /// Use the same quantized glyph origins, sizes and rule rectangles as
    /// an ordinary line. The caller retains the resulting fills, not fonts.
    pub(crate) fn pen_fills(
        index: usize,
        line: &TextLinePlan,
        style: &ResolvedTextStyle,
        path: &crate::layout::text::path::PathPlan,
        fonts: &crate::font::canonical::PreparedFontEnvironment,
    ) -> crate::Result<Vec<PathFill>> {
        let zero = Coord::from_quanta(0);
        let pen = Self::at(
            line,
            style,
            Some((0, path)),
            CanonicalPoint { x: zero, y: zero },
            None,
        )?;
        let mut images = crate::text::outline::formula::pen_images(line, index, &pen)?;
        let mut images = pen.images.iter().zip(&mut images).peekable();
        let mut fills = Vec::new();
        let mut rules = pen.rules.iter().peekable();
        for i in 0..=pen.runs.len() {
            while let Some((_, parts)) = images.next_if(|(image, _)| image.before_run == i) {
                crate::data::source::reserve_source(&mut fills, parts.len())?;
                fills.append(parts);
            }
            while let Some(rule) = rules.next_if(|r| r.before_run == i) {
                let ink = match rule.geometry {
                    RuleGeometry::Rectangle { bounds, .. } => &kurbo::Rect::from_origin_size(
                        (bounds.x.value(), bounds.y.value()),
                        (bounds.width.value(), bounds.height.value()),
                    )
                    .to_path(0.),
                    RuleGeometry::PathFill { index, .. } => &path.fills[index].path,
                };
                push_pen(&mut fills, ink, rule.paint)?;
            }
            let Some(geometry) = pen.runs.get(i) else {
                break;
            };
            let run = geometry.shaped(line);
            let paint = run.style.as_ref().map_or(style.paint, |s| s.paint);
            let scale = geometry.font_size / f64::from(run.units_per_em);
            for (glyph, origin) in geometry.glyph_slice(line).iter().zip(&geometry.glyphs) {
                crate::operation::check()?;
                let design = read_glyph(run, glyph, |builder| {
                    fonts.outline_glyph(glyph.face, glyph.glyph_id, builder)
                })?;
                if design.ink.is_some() {
                    let pos = origin.value();
                    let tf = Affine::translate((pos.x, pos.y))
                        * Affine::scale_non_uniform(scale, -scale);
                    push_pen(&mut fills, &(tf * design.path), paint)?;
                }
            }
        }
        Ok(fills)
    }

    fn at(
        line: &TextLinePlan,
        style: &ResolvedTextStyle,
        path: Option<(usize, &crate::layout::text::path::PathPlan)>,
        origin: CanonicalPoint,
        mut stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        if let Some((line, path)) = path.filter(|(_, p)| p.bent_logical.is_some()) {
            // Bent glyphs, counters and rules have a single frozen paint
            // stream. The shaped runs and clusters remain in FrozenText.
            let mut rules = storage(path.fills.len(), stage, "bent pathtext fills")?;
            for (index, fill) in path.fills.iter().enumerate() {
                crate::operation::check()?;
                rules.push(CanonicalRule {
                    before_run: 0,
                    geometry: RuleGeometry::PathFill { line, index },
                    paint: fill.paint,
                });
            }
            return Ok(Self {
                origin,
                rules,
                runs: Vec::new(),
                images: Vec::new(),
                image_order: Vec::new(),
                order: Vec::new(),
                isolate_runs: false,
            });
        }
        let prose_count = path
            .filter(|(_, p)| p.individual())
            .map_or(line.runs.len(), |(_, p)| p.runs.iter().map(Vec::len).sum());
        let count = line.objects.iter().try_fold(prose_count, |count, obj| {
            count.checked_add(obj.runs.len()).ok_or_else(overflow)
        })?;
        let rule_count = line
            .runs
            .iter()
            .chain(
                line.objects
                    .iter()
                    .flat_map(|o| o.runs.iter().map(|f| &f.run)),
            )
            .try_fold(0usize, |count, r| {
                count
                    .checked_add(r.rules.iter().flatten().count())
                    .ok_or_else(overflow)
            })?;
        let rule_count = line.objects.iter().try_fold(rule_count, |count, obj| {
            count.checked_add(obj.rules.len()).ok_or_else(overflow)
        })?;
        let images = line.objects.iter().try_fold(0usize, |n, o| {
            n.checked_add(o.images.len()).ok_or_else(overflow)
        })?;
        let mut result = Self {
            origin,
            images: storage(images, stage.as_deref_mut(), "prepared text images")?,
            image_order: storage(images, stage.as_deref_mut(), "text image order")?,
            runs: storage(count, stage.as_deref_mut(), "prepared text runs")?,
            rules: storage(rule_count, stage.as_deref_mut(), "prepared text rules")?,
            order: storage(count, stage.as_deref_mut(), "prepared text run order")?,
            isolate_runs: line.selected_soft_hyphen.is_some()
                || count > 1
                || line
                    .runs
                    .iter()
                    .any(|run| run.bidi_level > 1 || run.direction != line.base_direction),
        };
        result.place_runs(line, style, path, stage)?;
        result.image_order.extend(0..images);
        result
            .image_order
            .sort_unstable_by_key(|&i| result.images[i].reading);
        result.order.extend(0..count);
        result
            .order
            .sort_unstable_by_key(|&i| result.runs[i].reading_key(line));
        Ok(result)
    }

    fn place_runs(
        &mut self,
        line: &TextLinePlan,
        style: &ResolvedTextStyle,
        path: Option<(usize, &crate::layout::text::path::PathPlan)>,
        mut stage: Option<&mut FinalStage<'_>>,
    ) -> Result<(), Error> {
        let mut decorations = path
            .into_iter()
            .flat_map(|(_, p)| &p.fills)
            .enumerate()
            .peekable();
        let mut objects = line.objects.iter().enumerate().peekable();
        for i in 0..=line.runs.len() {
            while let Some((index, object)) = objects.next_if(|(_, obj)| obj.before_run == i) {
                let unit = path.map(|(line, p)| (line, p.objects[index]));
                for image in &object.images {
                    self.images.push(CanonicalImage {
                        unit,
                        before_run: self.runs.len() + image.before_run,
                        viewport: self.bounds(image.viewport)?,
                        support: image.support.map(|b| self.bounds(b)).transpose()?,
                        graphic: image.graphic.clone(),
                        reading: (object.span.start_byte, image.reading, 0),
                    });
                }
                let mut rules = object.rules.iter().peekable();
                for j in 0..=object.runs.len() {
                    while let Some(rule) = rules.next_if(|r| r.before_run == j) {
                        self.rule(rule.bounds, rule.paint, unit)?;
                    }
                    if let Some(fragment) = object.runs.get(j) {
                        self.run(
                            &fragment.run,
                            Source::Object(index, j),
                            unit,
                            None,
                            style,
                            stage.as_deref_mut(),
                        )?;
                    }
                }
            }
            if let Some(run) = line.runs.get(i) {
                if let Some((ordinal, path)) = path.filter(|(_, p)| p.individual()) {
                    for piece in &path.runs[i] {
                        self.run(
                            run,
                            Source::Prose(i),
                            Some((ordinal, piece.unit)),
                            Some(piece),
                            style,
                            stage.as_deref_mut(),
                        )?;
                    }
                    while let Some((index, band)) =
                        decorations.next_if(|(_, band)| band.after_run == i)
                    {
                        self.rules.push(CanonicalRule {
                            before_run: self.runs.len(),
                            geometry: RuleGeometry::PathFill {
                                line: ordinal,
                                index,
                            },
                            paint: band.paint,
                        });
                    }
                } else {
                    self.run(
                        run,
                        Source::Prose(i),
                        // An unsplit straight line needs only its first frame.
                        path.map(|(ordinal, _)| (ordinal, 0)),
                        None,
                        style,
                        stage.as_deref_mut(),
                    )?;
                }
            }
        }
        Ok(())
    }

    fn point(&self, x: i64, y: i64) -> Result<CanonicalPoint, Error> {
        Ok(CanonicalPoint {
            x: Coord::from_quanta(self.origin.x.units().checked_add(x).ok_or_else(overflow)?),
            y: Coord::from_quanta(self.origin.y.units().checked_sub(y).ok_or_else(overflow)?),
        })
    }

    fn rule(
        &mut self,
        bounds: TextInkBounds,
        paint: Color,
        unit: Option<Unit>,
    ) -> Result<(), Error> {
        crate::operation::check()?;
        self.rules.push(CanonicalRule {
            before_run: self.runs.len(),
            paint,
            geometry: RuleGeometry::Rectangle {
                unit,
                bounds: self.bounds(bounds)?,
            },
        });
        Ok(())
    }

    fn bounds(&self, bounds: TextInkBounds) -> Result<CanonicalBox, Error> {
        let start = self.point(bounds.left, bounds.top)?;
        self.point(bounds.right, bounds.bottom)?;
        Ok(CanonicalBox {
            x: start.x,
            y: start.y,
            width: Coord::from_quanta(bounds.right.checked_sub(bounds.left).ok_or_else(overflow)?),
            height: Coord::from_quanta(bounds.top.checked_sub(bounds.bottom).ok_or_else(overflow)?),
        })
    }

    fn run(
        &mut self,
        run: &ShapedTextRun,
        source: Source,
        unit: Option<Unit>,
        piece: Option<&crate::layout::text::path::Piece>,
        style: &ResolvedTextStyle,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<(), Error> {
        let range = piece.map_or(0..run.glyphs.len(), |p| p.glyphs.clone());
        let selected = &run.glyphs[range.clone()];
        let origin = selected
            .first()
            .map(|first| {
                self.point(
                    first
                        .glyph_origin_x_quanta
                        .checked_sub(first.x_offset_quanta)
                        .ok_or_else(overflow)?,
                    first
                        .glyph_origin_y_quanta
                        .checked_sub(first.y_offset_quanta)
                        .ok_or_else(overflow)?,
                )
            })
            .transpose()?;
        let mut glyphs = storage(selected.len(), stage, "prepared text glyph origins")?;
        for glyph in selected {
            crate::operation::check()?;
            glyphs.push(self.point(glyph.glyph_origin_x_quanta, glyph.glyph_origin_y_quanta)?);
        }
        let (font_size, family, paint) = if let Some(local) = &run.style {
            (
                local.font_size(style.font_size)?,
                Some(local.stack.css()?),
                local.paint,
            )
        } else {
            (style.font_size, None, style.paint)
        };
        self.runs.push(CanonicalTextRun {
            origin,
            glyphs,
            font_size,
            family,
            source,
            first: range.start,
            span: piece.map_or(run.source_span, |p| p.span),
            unit,
        });
        if piece.is_none() {
            for &rule in run.rules.iter().flatten() {
                self.rule(rule, paint, unit)?;
            }
        }
        Ok(())
    }
}

impl super::CanonicalTextPayload {
    /// Freeze directly in the first pen's top-down frame, before any placement.
    pub(crate) fn standalone(plan: &super::ResolvedTextPlan) -> Result<Self, Error> {
        let mut lines = storage(plan.lines.len(), None, "standalone text lines")?;
        for line in &plan.lines {
            crate::operation::checkpoint()?;
            // Subtract in quanta, including the alignment of an empty first line.
            let first = &plan.lines[0];
            let relative = |v: i64, start| {
                v.checked_sub(start)
                    .map(Coord::from_quanta)
                    .ok_or_else(overflow)
            };
            let origin = CanonicalPoint {
                x: relative(line.translation_x_quanta, first.translation_x_quanta)?,
                y: relative(line.translation_y_quanta, first.translation_y_quanta)?,
            };
            lines.push(CanonicalTextLine::at(
                line,
                &plan.style,
                None,
                origin,
                None,
            )?);
        }
        Ok(Self {
            frame: None,
            text: plan.freeze_selected(),
            lines,
            reading: None,
            center: CanonicalPoint {
                x: Coord::from_quanta(0),
                y: Coord::from_quanta(0),
            },
            rotation: crate::render::coordinates::CanonicalAngle::ZERO,
            rotation_sin_cos: (0., 1.),
            clip: None,
            suppressed: false,
        })
    }

    // A straight strip belongs only to the pen on this part. Like curved
    // unit masks it is frozen relative to the common command pivot.
    pub(crate) fn travel_clip(&self, line: usize) -> Option<BezPath> {
        let mask = self.text.paths.get(line)?.clip.as_ref()?;
        let pivot = self.center.value();
        Some(mask.at(kurbo::Vec2::new(pivot.x, pivot.y)))
    }

    pub(crate) fn unit_clip(&self, unit: Option<Unit>) -> Option<BezPath> {
        let (line, index) = unit?;
        let mask = self.text.paths[line].unit_clips.get(index)?.as_ref()?;
        let pivot = self.center.value();
        Some(Affine::translate((pivot.x, pivot.y)) * &mask.0)
    }

    pub(crate) fn transform(&self, unit: Option<Unit>) -> Affine {
        if let Some((line, index)) = unit {
            let pen = self.lines[line].origin.value();
            let pivot = self.center.value();
            let path = &self.text.paths[line];
            return Affine::translate((pivot.x, pivot.y))
                * path.metrics.frame(index)
                * Affine::translate((-pen.x, -pen.y));
        }
        let rotation_center = (self.center.x.value(), self.center.y.value());
        let (sin, cos) = self.rotation_sin_cos;
        let (cx, cy) = rotation_center;
        Affine::new([
            cos,
            sin,
            -sin,
            cos,
            cx - cx * cos + cy * sin,
            cy - cx * sin - cy * cos,
        ])
    }

    pub(crate) fn glyph_transform(
        &self,
        unit: Option<Unit>,
        origin: CanonicalPoint,
        scale: f64,
    ) -> Affine {
        self.transform(unit)
            * Affine::translate((origin.x.value(), origin.y.value()))
            * Affine::scale_non_uniform(scale, -scale)
    }

    /// Read the same retained face and page transform used for native outlines.
    pub(crate) fn glyph_path(
        &self,
        unit: Option<Unit>,
        fonts: &crate::font::canonical::FrozenFontRegistry,
        glyph: &crate::layout::text::PlannedGlyph,
        origin: CanonicalPoint,
        scale: f64,
    ) -> crate::Result<BezPath> {
        let mut builder = KurboGlyphBuilder::default();
        fonts.outline_glyph(glyph.face, glyph.glyph_id, &mut builder)?;
        if builder.allocation_failed {
            return Err(Error::Render("glyph path buffer reservation failed".into()));
        }
        if builder.invalid || builder.elements.is_empty() {
            return Err(Error::Render("invalid frozen glyph outline".into()));
        }
        let mut path = BezPath::from_vec(builder.elements);
        path.apply_affine(self.glyph_transform(unit, origin, scale));
        Ok(path)
    }
}

pub(crate) struct DesignGlyph {
    pub(crate) metrics: crate::font::canonical::DesignMetrics,
    pub(crate) ink: Option<crate::font::canonical::GlyphInk>,
    pub(crate) path: BezPath,
}

pub(crate) fn validate_design_glyph(
    run: &ShapedTextRun,
    glyph: &crate::layout::text::PlannedGlyph,
    metrics: crate::font::canonical::DesignMetrics,
    retained_ink: Option<crate::font::canonical::GlyphInk>,
) -> crate::Result<()> {
    if glyph.face != run.face {
        return Err(Error::Render(
            "planned glyph face does not match its immutable shaped run".into(),
        ));
    }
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

/// Extract and validate one immutable design-space glyph outline from retained font bytes.
pub(crate) fn outline_design_glyph(
    fonts: &crate::font::canonical::FrozenFontRegistry,
    run: &ShapedTextRun,
    glyph: &crate::layout::text::PlannedGlyph,
) -> crate::Result<DesignGlyph> {
    read_glyph(run, glyph, |builder| {
        fonts.outline_glyph(glyph.face, glyph.glyph_id, builder)
    })
}

fn read_glyph(
    run: &ShapedTextRun,
    glyph: &crate::layout::text::PlannedGlyph,
    read: impl FnOnce(
        &mut KurboGlyphBuilder,
    ) -> Result<
        (
            crate::font::canonical::DesignMetrics,
            Option<crate::font::canonical::GlyphInk>,
        ),
        crate::font::canonical::FontError,
    >,
) -> crate::Result<DesignGlyph> {
    if glyph.face != run.face {
        return Err(Error::Render(
            "planned glyph face does not match its immutable shaped run".into(),
        ));
    }
    let mut builder = KurboGlyphBuilder::default();
    let (metrics, retained_ink) = read(&mut builder)
        .map_err(|error| Error::from(error).with_prefix("planned glyph outlining"))?;
    validate_design_glyph(run, glyph, metrics, retained_ink)?;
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
    Ok(DesignGlyph {
        metrics,
        ink: retained_ink,
        path: BezPath::from_vec(builder.elements),
    })
}

#[derive(Default)]
struct KurboGlyphBuilder {
    elements: Vec<kurbo::PathEl>,
    invalid: bool,
    allocation_failed: bool,
}

impl KurboGlyphBuilder {
    fn push(&mut self, el: kurbo::PathEl) {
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

impl ttf_parser::OutlineBuilder for KurboGlyphBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.push(kurbo::PathEl::MoveTo(Point::new(
                f64::from(x),
                f64::from(y),
            )));
        } else {
            self.invalid = true;
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.push(kurbo::PathEl::LineTo(Point::new(
                f64::from(x),
                f64::from(y),
            )));
        } else {
            self.invalid = true;
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if x1.is_finite() && y1.is_finite() && x.is_finite() && y.is_finite() {
            self.push(kurbo::PathEl::QuadTo(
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
            self.push(kurbo::PathEl::CurveTo(
                Point::new(f64::from(x1), f64::from(y1)),
                Point::new(f64::from(x2), f64::from(y2)),
                Point::new(f64::from(x), f64::from(y)),
            ));
        } else {
            self.invalid = true;
        }
    }

    fn close(&mut self) {
        self.push(kurbo::PathEl::ClosePath);
    }
}
