//! Native SVG backend for deterministic publication-oriented output.

use std::fmt::{self, Write as _};
use std::ops::Range;
mod composition;
pub(crate) mod description;
mod frame;
pub(crate) mod ids;
mod prose;
mod sampling;
pub(crate) use frame::frame_svg;
use sampling::Field;
pub(crate) use sampling::SvgSampling;

use crate::output::{Command, Commands};
use crate::theme::{color_from_rgb, Color};
use crate::Error;

#[cfg(test)]
use super::backend::{validate_bracket, validate_text, TextAnchor};
use super::backend::{
    validate_clip_region, validate_fill_style, validate_rounded_rect, validate_surface_bounds,
    Backend, BracketStyle, FillStyle, GradientStop, LayerRole, LineStyle, PlannedSignificanceCall,
    PlannedTextPlacement, Point2D, PointStyle, SignificanceBracket, SurfaceRole, TextStyle,
    POLYGON_MITER_LIMIT,
};
use super::coordinates::{self, CanonicalPoint};
use super::primitives::{
    self, CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalMarkers,
    CanonicalPlannedBracket, CanonicalPlannedText, CanonicalScatter, PathKind,
};
#[cfg(test)]
use crate::font::canonical::PreparedFontEnvironment;
use crate::font::canonical::{FrozenFontRegistry, ShapingDirection};
use crate::layout::{PixelRect, ResolvedTextPlan};
use crate::spec::{PngCompression, PngSizing};
use std::sync::Arc;

#[cfg(test)]
thread_local! {
    pub(crate) static PNG_TARGET_PLAN_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn reserve_storage<T>(
    stage: &mut crate::layout::kernel::FinalStage<'_>,
    values: &mut Vec<T>,
    count: usize,
    payload: &str,
) -> Result<(), Error> {
    if count == 0 {
        return Ok(());
    }
    stage.reserve_final(values, count, payload)
}

impl SvgBackend {
    #[cfg(test)]
    pub(crate) fn in_memory(width: f64, height: f64) -> Self {
        Self::in_memory_with_frozen_fonts(width, height, None)
    }

    pub(crate) fn in_memory_with_frozen_fonts(
        width: f64,
        height: f64,
        fonts: Option<Arc<FrozenFontRegistry>>,
    ) -> Self {
        Self {
            output: None,
            commands: Commands::default(),
            size: crate::layout::RootSize::new(width, height),
            width,
            height,
            body: WriteBuffer::default(),
            root_surfaces: WriteBuffer::default(),
            panel_surfaces: WriteBuffer::default(),
            grid_buf: WriteBuffer::default(),
            clip_defs: WriteBuffer::default(),
            gradient_defs: WriteBuffer::default(),
            group_stack: Vec::new(),
            next_clip_id: 0,
            next_gradient_id: 0,
            state: SvgCanvasState::Fresh,
            fonts,
            replacements: Vec::new(),
            replacement_count: 0,
            auxiliary_replacement_count: 0,
            fixed: false,
            document: String::new(),
            expected_document_bytes: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_memory_with_fonts(
        width: f64,
        height: f64,
        font_environment: &PreparedFontEnvironment,
    ) -> Self {
        let mut backend = Self::in_memory(width, height);
        backend.fonts = Some(font_environment.materialized_snapshot_for_test());
        backend
    }

    pub(crate) fn into_output(self) -> Option<FinalizedSvgOutput> {
        self.output
    }

    #[cfg(test)]
    pub(crate) fn into_bytes(self) -> Result<Vec<u8>, Error> {
        self.into_output()
            .map(|output| output.bytes.to_vec())
            .ok_or_else(|| Error::Render("in-memory SVG backend did not finish rendering".into()))
    }
}

impl<S: SvgSink> SvgSerializer<S> {
    fn record(&mut self, make: impl FnOnce() -> Command) -> Result<(), Error> {
        let buffer = match self.active_replacement_buffer() {
            ReplacementBuffer::Grid => 2,
            ReplacementBuffer::Body => 3,
        };
        self.record_in(buffer, make)
    }

    fn record_in(&mut self, buffer: usize, make: impl FnOnce() -> Command) -> Result<(), Error> {
        let offset = self.paint_offsets()[buffer];
        self.commands
            .record(S::COUNTING, self.fixed, buffer, offset, make)
    }

    pub(crate) fn paint_offsets(&self) -> [usize; 4] {
        [
            self.root_surfaces.len(),
            self.panel_surfaces.len(),
            self.grid_buf.len(),
            self.body.len(),
        ]
    }

    pub(crate) fn paint_scope_depth(&self) -> usize {
        self.group_stack.len()
    }
    /// Returns a reference to the active output buffer (grid or main body).
    fn buf(&mut self) -> &mut S {
        if self
            .group_stack
            .iter()
            .any(|state| matches!(state, GroupState::Grid))
        {
            &mut self.grid_buf
        } else {
            &mut self.body
        }
    }

    fn active_replacement_buffer(&self) -> ReplacementBuffer {
        if self
            .group_stack
            .iter()
            .any(|state| matches!(state, GroupState::Grid))
        {
            ReplacementBuffer::Grid
        } else {
            ReplacementBuffer::Body
        }
    }

    pub(crate) fn declaration(
        &mut self,
        owner: Option<&std::sync::Arc<crate::render::backend::Declaration>>,
    ) -> Result<(), Error> {
        let offset = self.buf().len();
        // Suppressed paint has no anchor. Elide both boundaries together.
        if owner.is_none()
            && self.replacements.last().is_some_and(|r| {
                matches!(r.kind, ReplacementKind::Declaration(Some(_)))
                    && r.range.start == offset
                    && r.buffer == self.active_replacement_buffer()
            })
        {
            self.replacements.pop();
            return Ok(());
        }
        self.append_replacement(offset, ReplacementKind::Declaration(owner.cloned()))
    }

    fn append_replacement(&mut self, start: usize, kind: ReplacementKind) -> Result<(), Error> {
        let buffer = self.active_replacement_buffer();
        let target = match buffer {
            ReplacementBuffer::Body => &mut self.body,
            ReplacementBuffer::Grid => &mut self.grid_buf,
        };
        let end = target.len();
        // Field edits must not renumber existing text or panel IDs.
        let count = if matches!(
            kind,
            ReplacementKind::Field(_) | ReplacementKind::Declaration(_)
        ) {
            &mut self.auxiliary_replacement_count
        } else {
            &mut self.replacement_count
        };
        *count = count
            .checked_add(1)
            .ok_or_else(|| Error::Render("SVG replacement count overflow".into()))?;
        if S::COUNTING {
            return Ok(());
        }
        if self.replacements.len() == self.replacements.capacity() {
            if self.fixed {
                return Err(Error::Render("SVG exceeded reserved replacements".into()));
            }
            self.replacements.try_reserve(1).map_err(|error| {
                Error::Render(format!("SVG replacement reservation: {error}").into())
            })?;
        }
        self.replacements.push(SvgReplacement {
            buffer,
            range: start..end,
            kind,
        });
        Ok(())
    }

    fn push_group(&mut self, group: GroupState) -> Result<(), Error> {
        if self.group_stack.len() == self.group_stack.capacity() {
            if self.fixed {
                return Err(Error::Render("SVG exceeded reserved scopes".into()));
            }
            self.group_stack
                .try_reserve(1)
                .map_err(|error| Error::Render(format!("SVG scope reservation: {error}").into()))?;
        }
        self.group_stack.push(group);
        Ok(())
    }

    pub(crate) fn check_buffers(&self) -> Result<(), Error> {
        for buffer in [
            &self.body,
            &self.root_surfaces,
            &self.panel_surfaces,
            &self.grid_buf,
            &self.clip_defs,
            &self.gradient_defs,
        ] {
            buffer.check()?;
        }
        Ok(())
    }

    fn escape_text(text: &str) -> EscapedText<'_> {
        EscapedText(text)
    }

    fn ensure_begun(&self, operation: &str) -> Result<(), Error> {
        if self.state == SvgCanvasState::Open {
            Ok(())
        } else {
            Err(Error::Render(
                format!("svg backend {operation} called outside begin/end").into(),
            ))
        }
    }
}

impl SvgBackend {
    fn outline_planned_line<S: SvgSink>(
        fonts: &FrozenFontRegistry,
        outline: &PlannedLineOutline,
        policy: ReplayPolicy<'_>,
        outlined: &mut S,
    ) -> Result<(), Error> {
        let text = &outline.text.0;
        let line = &text.text.lines[outline.line_index];
        let geometry = &text.lines[outline.line_index];
        let mut images = geometry.images.iter().enumerate().peekable();
        let mut rules = geometry.rules.iter().peekable();
        for (i, geometry) in geometry.runs.iter().enumerate() {
            while let Some((index, item)) = images.next_if(|(_, img)| img.before_run == i) {
                prose::image(outlined, text, item, policy, outline.identity, index)?;
            }
            while let Some(rule) = rules.next_if(|r| r.before_run == i) {
                prose::rule(outlined, text, rule, outline.identity)?;
            }
            let wrapped = prose::begin_unit(outlined, text, outline.identity, geometry.unit);
            let run = geometry.shaped(line);
            let fill = SvgPaint::from(
                run.style
                    .as_ref()
                    .map_or(text.text.style.paint, |s| s.paint),
            )
            .attributes("fill");
            for (index, (glyph, origin)) in geometry
                .glyph_slice(line)
                .iter()
                .zip(&geometry.glyphs)
                .enumerate()
            {
                if index % 64 == 0 {
                    crate::operation::checkpoint()?;
                }
                crate::operation::check()?;
                if glyph.face != run.face {
                    return Err(Error::Render(
                        "planned glyph face does not match its immutable shaped run".into(),
                    ));
                }
                let mut builder = SvgGlyphPath::<S>::default();
                let (metrics, retained_ink) = fonts
                    .outline_glyph(glyph.face, glyph.glyph_id, &mut builder)
                    .map_err(|error| Error::from(error).with_prefix("planned glyph outlining"))?;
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
                if builder.invalid {
                    return Err(Error::Render(
                        "retained glyph outline contains a non-finite coordinate".into(),
                    ));
                }
                if builder.allocation_failed {
                    builder.data.check()?;
                    return Err(Error::Render("glyph path buffer reservation failed".into()));
                }
                if retained_ink.is_some() && builder.data.len() == 0 {
                    return Err(Error::Render(
                        "planned glyph has ink but its retained outline path is empty".into(),
                    ));
                }
                if builder.data.len() != 0 {
                    let scale = geometry.font_size / f64::from(run.units_per_em);
                    let transform = text
                        .glyph_transform(geometry.unit, *origin, scale)
                        .as_coeffs();
                    let _ = outlined.write_str("<path d=\"");
                    outlined.append(&builder.data);
                    let _ = writeln!(
                        outlined,
                        "\" {fill} transform=\"matrix({} {} {} {} {} {})\"/>",
                        transform[0],
                        transform[1],
                        transform[2],
                        transform[3],
                        transform[4],
                        transform[5],
                    );
                    outlined.check()?;
                }
            }
            prose::end_unit(outlined, wrapped);
        }
        for (index, item) in images {
            prose::image(outlined, text, item, policy, outline.identity, index)?;
        }
        for rule in rules {
            prose::rule(outlined, text, rule, outline.identity)?;
        }
        Ok(())
    }
}

impl<S: SvgSink> SvgSerializer<S> {
    fn draw_multiline_planned_text(&mut self, text: &CanonicalPlannedText) -> Result<(), Error> {
        if text.0.suppressed {
            return Ok(());
        }
        if let Some(clip) = text.0.clip {
            self.begin_canonical_clip(clip)?;
        }
        let result = (|| {
            if let Some(frame) = &text.0.frame {
                self.draw_vector_path(&frame.vector)?;
            }
            self.record(|| Command::Text(text.clone()))?;
            if let Some(reading) = &text.0.reading {
                self.draw_prose(text, reading)
            } else {
                self.draw_planned_lines(text)
            }
        })();
        let end = if text.0.clip.is_some() {
            self.end_clip()
        } else {
            Ok(())
        };
        crate::render::backend::finish_scope(result, end, "text-local clip")
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one serializer emits original-source metadata, retained bidi runs and the matching frozen outline replacement ranges"
    )]
    fn draw_planned_lines(&mut self, text: &CanonicalPlannedText) -> Result<(), Error> {
        let plan = &text.0.text;
        let fill = SvgPaint::from(plan.style.paint).attributes("fill");
        let family = Self::escape_text(&plan.style.stack_source);
        let weight = FontWeight(plan.style.weight);
        let rotation = text.0.rotation;
        let rotated = rotation.is_rotated();
        if plan.original_source.is_some() {
            let target = match self.active_replacement_buffer() {
                ReplacementBuffer::Body => &mut self.body,
                ReplacementBuffer::Grid => &mut self.grid_buf,
            };
            let _ = writeln!(
                target,
                "<g data-original-source=\"{}\" aria-label=\"{}\">",
                EscapedAttribute(plan.original_source()),
                EscapedAttribute(plan.original_source())
            );
        }
        for (line_index, line) in plan.lines.iter().enumerate() {
            let geometry = &text.0.lines[line_index];
            let start = line.source_span.start_byte as usize;
            let end = line.source_span.end_byte as usize;
            let source = &plan.source[start..end];
            let escaped = Self::escape_text(source);
            let preserve_space = if source.chars().any(char::is_whitespace) {
                " xml:space=\"preserve\""
            } else {
                ""
            };
            let (direction, physical_anchor) = match line.base_direction {
                ShapingDirection::LeftToRight => ("ltr", "start"),
                ShapingDirection::RightToLeft => ("rtl", "end"),
            };
            let preserve = match self.active_replacement_buffer() {
                ReplacementBuffer::Body => &mut self.body,
                ReplacementBuffer::Grid => &mut self.grid_buf,
            };
            let start = preserve.len();
            if rotated {
                let _ = write!(
                    preserve,
                    "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\"{weight}{preserve_space} {fill} text-anchor=\"{physical_anchor}\" direction=\"{direction}\" transform=\"rotate({rotation},{},{})\"",
                    geometry.origin.x,
                    geometry.origin.y,
                    plan.style.font_size,
                    text.0.center.x,
                    text.0.center.y,
                );
            } else {
                let _ = write!(
                    preserve,
                    "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\"{weight}{preserve_space} {fill} text-anchor=\"{physical_anchor}\" direction=\"{direction}\"",
                    geometry.origin.x,
                    geometry.origin.y,
                    plan.style.font_size,
                );
            }
            if geometry.isolate_runs {
                let _ = write!(preserve, " aria-label=\"{}\">", EscapedAttribute(source));
                for &index in &geometry.order {
                    let run = &line.runs[index];
                    let Some(origin) = geometry.runs[index].origin else {
                        continue;
                    };
                    let rtl = run.bidi_level % 2 != 0;
                    let run_source = &plan.source
                        [run.source_span.start_byte as usize..run.source_span.end_byte as usize];
                    let (run_direction, anchor) = if rtl {
                        // SVG end anchoring in RTL keeps x at the physical left edge.
                        ("rtl", "end")
                    } else {
                        ("ltr", "start")
                    };
                    let _ = write!(preserve, "<tspan x=\"{}\" y=\"{}\" direction=\"{run_direction}\" unicode-bidi=\"bidi-override\" text-anchor=\"{anchor}\">", origin.x, origin.y);
                    if let Some(soft) = line.selected_soft_hyphen.filter(|soft| {
                        soft.start_byte >= run.source_span.start_byte
                            && soft.end_byte <= run.source_span.end_byte
                    }) {
                        let _ = write!(
                            preserve,
                            "{}-{}",
                            EscapedText(
                                &plan.source
                                    [run.source_span.start_byte as usize..soft.start_byte as usize]
                            ),
                            EscapedText(
                                &plan.source
                                    [soft.end_byte as usize..run.source_span.end_byte as usize]
                            )
                        );
                    } else {
                        let _ = write!(preserve, "{}", EscapedText(run_source));
                    }
                    let _ = preserve.write_str("</tspan>");
                }
                let _ = writeln!(preserve, "</text>");
            } else {
                let _ = writeln!(preserve, ">{escaped}</text>");
            }
            self.append_replacement(
                start,
                ReplacementKind::Text((!S::COUNTING).then(|| PlannedLineOutline {
                    text: text.clone(),
                    line_index,
                    identity: self.replacement_count,
                })),
            )?;
        }
        if plan.original_source.is_some() {
            let target = match self.active_replacement_buffer() {
                ReplacementBuffer::Body => &mut self.body,
                ReplacementBuffer::Grid => &mut self.grid_buf,
            };
            let _ = writeln!(target, "</g>");
        }
        Ok(())
    }
}

pub(crate) struct FinalizedSvgOutput {
    size: crate::layout::RootSize,
    bytes: Arc<[u8]>,
    outline_plan: SvgOutlinePlan,
}

type FinalizedSvgParts = (crate::layout::RootSize, Arc<[u8]>, SvgOutlinePlan);

impl FinalizedSvgOutput {
    pub(crate) fn into_parts(self) -> FinalizedSvgParts {
        (self.size, self.bytes, self.outline_plan)
    }
}

pub(crate) enum SvgOutlinePlan {
    Ready(SvgOutlineSource),
    Composed(crate::composition::FrozenComposition),
}

/// Device replay changes only authored publication policy. An exclusion
/// belongs to the original selected base's closed native paint program.
#[derive(Clone, Copy)]
pub(crate) struct ReplayPolicy<'a> {
    pub(crate) ids: Option<&'a ids::Anchors>,
    pub(crate) outline: bool,
    pub(crate) paper: bool,
    pub(crate) unknown_images: bool,
    pub(crate) exclude: &'a [crate::layout::PaintBatch],
    pub(crate) parser_limit: Option<usize>,
    pub(crate) sampling: Option<&'a SvgSampling>,
    pub(crate) scale: (f64, f64),
}

impl ReplayPolicy<'_> {
    pub(crate) const fn new(outline: bool) -> Self {
        Self {
            ids: None,
            outline,
            paper: true,
            unknown_images: false,
            exclude: &[],
            parser_limit: None,
            sampling: None,
            scale: (1., 1.),
        }
    }
    fn scaled(mut self, (x, y): (f64, f64)) -> Self {
        self.scale.0 *= x;
        self.scale.1 *= y;
        self
    }

    fn nested(self) -> Self {
        Self {
            exclude: &[],
            ..self
        }
    }
}

impl SvgOutlinePlan {
    // Child outputs are already frozen. Propagate their flags once so that
    // default publication can keep using cached SVG for field-free scenes.
    pub(crate) fn samples_fields(&self) -> bool {
        let child = |output: &crate::Output| output.scene().samples_fields();
        match self {
            Self::Ready(source) => source.replacements.iter().any(|r| match &r.kind {
                ReplacementKind::Field(Some(_)) => true,
                ReplacementKind::Fixed { content, .. } => {
                    content.native_output().is_some_and(child)
                }
                _ => false,
            }),
            Self::Composed(plan) => {
                let base = match &plan.base {
                    crate::composition::FrozenBase::Native(output) => child(output),
                    crate::composition::FrozenBase::Image(image) => {
                        image.native_output().is_some_and(child)
                    }
                };
                base || plan
                    .placements
                    .iter()
                    .any(|item| item.content.native_output().is_some_and(child))
            }
        }
    }

    pub(crate) fn validate_preserve_text(&self) -> Result<(), Error> {
        let source = match self {
            Self::Ready(source) => source,
            Self::Composed(plan) => return plan.validate_preserve_text(),
        };
        for replacement in &source.replacements {
            match &replacement.kind {
                ReplacementKind::Fixed { content, .. } => content.validate_preserve_text()?,
                ReplacementKind::Text(Some(outline)) => prose::validate_selectable(outline)?,
                ReplacementKind::Text(None)
                | ReplacementKind::Declaration(_)
                | ReplacementKind::InlineSurface
                | ReplacementKind::Field(_) => {}
            }
        }
        Ok(())
    }

    pub(crate) fn collect_image_font_substitutions(
        &self,
        output: &mut Vec<crate::composition::ImageFontSubstitution>,
    ) {
        let source = match self {
            Self::Ready(source) => source,
            Self::Composed(plan) => return plan.font_substitutions(output),
        };
        for replacement in &source.replacements {
            match &replacement.kind {
                ReplacementKind::Fixed { content, .. } => content.font_substitutions(output),
                ReplacementKind::Text(Some(outline)) => {
                    for image in &outline.text.0.lines[outline.line_index].images {
                        image.graphic.content.font_substitutions(output);
                    }
                }
                ReplacementKind::Text(None)
                | ReplacementKind::Declaration(_)
                | ReplacementKind::InlineSurface
                | ReplacementKind::Field(_) => {}
            }
        }
    }

    /// Collect all retained callback-free deferred inline pixel fields keyed by their
    /// exact namespaced SVG `<image id="...">` values across nested panels and compositions.
    pub(crate) fn collect_inline_fields(
        &self,
        prefix: &str,
        out: &mut std::collections::HashMap<String, Arc<super::pixel_field::FrozenPixelImage>>,
    ) {
        match self {
            Self::Ready(source) => {
                for replacement in &source.replacements {
                    if let ReplacementKind::Field(Some(field)) = &replacement.kind {
                        out.insert(
                            format!("{prefix}__lichtung_inline_{}", field.id),
                            Arc::clone(&field.source),
                        );
                    }
                    if let ReplacementKind::Fixed { content, index, .. } = &replacement.kind {
                        if let Some(native) = content.native_output() {
                            let child_prefix = format!("{prefix}__lichtung_panel_{index}_");
                            native.scene().collect_inline_fields(&child_prefix, out);
                        }
                    }
                }
            }
            Self::Composed(plan) => {
                match &plan.base {
                    crate::composition::FrozenBase::Native(base) => {
                        base.scene().collect_inline_fields(prefix, out);
                    }
                    crate::composition::FrozenBase::Image(base) => {
                        if let Some(native) = base.native_output() {
                            let child_prefix = format!("{prefix}__lichtung_composite_base_");
                            native.scene().collect_inline_fields(&child_prefix, out);
                        }
                    }
                }
                for (index, item) in plan.placements.iter().enumerate() {
                    if let Some(native) = item.content.native_output() {
                        let child_prefix = format!("{prefix}__lichtung_composite_{index}_");
                        native.scene().collect_inline_fields(&child_prefix, out);
                    }
                }
            }
        }
    }
    pub(crate) fn count_bytes(&self, size: crate::layout::RootSize) -> Result<usize, Error> {
        let mut count = CountBuffer::default();
        self.emit(&mut count, size, ReplayPolicy::new(true))?;
        Ok(count.len())
    }

    pub(crate) fn count_parser_bytes(
        &self,
        size: crate::layout::RootSize,
        limit: usize,
    ) -> Result<usize, Error> {
        let mut count = CountBuffer {
            limit: Some(limit),
            ..CountBuffer::default()
        };
        self.emit(
            &mut count,
            size,
            ReplayPolicy {
                parser_limit: Some(limit),
                ..ReplayPolicy::new(true)
            },
        )?;
        Ok(count.len())
    }

    pub(crate) fn derive_counted(
        &self,
        size: crate::layout::RootSize,
        count: usize,
    ) -> Result<Vec<u8>, Error> {
        self.derive_with_policy(size, count, ReplayPolicy::new(true))
    }

    pub(crate) fn derive_variant(
        &self,
        size: crate::layout::RootSize,
        policy: ReplayPolicy<'_>,
    ) -> Result<Vec<u8>, Error> {
        let mut count = CountBuffer {
            limit: policy.parser_limit,
            ..CountBuffer::default()
        };
        self.emit(&mut count, size, policy)?;
        self.derive_with_policy(size, count.len(), policy)
    }

    fn derive_with_policy(
        &self,
        size: crate::layout::RootSize,
        count: usize,
        policy: ReplayPolicy<'_>,
    ) -> Result<Vec<u8>, Error> {
        let mut output = WriteBuffer::default();
        crate::operation::check()?;
        output
            .text
            .try_reserve_exact(count)
            .map_err(|error| Error::Render(format!("outlined SVG reservation: {error}").into()))?;
        output.fixed = true;
        self.emit(&mut output, size, policy)?;
        if output.len() != count {
            return Err(Error::Render(
                "outlined SVG differs from counted tokens".into(),
            ));
        }
        if policy.outline && contains_svg_text(output.text.as_bytes()) {
            return Err(Error::Render(
                "finalized outlined SVG still contains text elements".into(),
            ));
        }
        Ok(output.text.into_bytes())
    }

    fn emit<S: SvgSink>(
        &self,
        output: &mut S,
        size: crate::layout::RootSize,
        policy: ReplayPolicy<'_>,
    ) -> Result<(), Error> {
        // Each pass and each nested native fragment owns a fresh ID namespace.
        let anchors = ids::Anchors::default();
        let policy = ReplayPolicy {
            ids: policy.ids.map(|_| &anchors),
            ..policy
        };
        let source = match self {
            Self::Ready(source) => source,
            Self::Composed(plan) => {
                return composition::emit_composition(output, size, plan, policy)
            }
        };
        let doc = source.document_str()?;
        emit_svg_header(output, size)
            .map_err(|_| Error::Render("outlined SVG header emission failed".into()))?;
        let gradient_defs = source.gradient_defs(doc);
        let clip_defs = source.clip_defs(doc);
        if !gradient_defs.is_empty() || !clip_defs.is_empty() {
            let _ = output.write_str("<defs>\n");
            let _ = output.write_str(gradient_defs);
            let _ = output.write_str(clip_defs);
            let _ = output.write_str("</defs>\n");
        }
        for (buffer, part) in source.buffers(doc).into_iter().enumerate() {
            source.emit_original_range(output, doc, buffer, 0..part.len(), None, policy)?;
        }
        let _ = output.write_str("</svg>\n");
        output.check()
    }

    pub(crate) fn replacement_count(&self) -> usize {
        match self {
            Self::Ready(source) => source.replacements.len(),
            Self::Composed(plan) => plan.placements.len(),
        }
    }
}

#[derive(Debug, Clone)]
struct SvgPartRanges {
    gradient_defs: Range<usize>,
    clip_defs: Range<usize>,
    buffers: [Range<usize>; 4],
}

pub(crate) struct SvgOutlineSource {
    pub(crate) commands: Box<Commands>,
    fonts: Option<Arc<FrozenFontRegistry>>,
    svg: Arc<[u8]>,
    ranges: SvgPartRanges,
    replacements: Vec<SvgReplacement>,
}

impl SvgOutlineSource {
    pub(super) fn document_str(&self) -> Result<&str, Error> {
        std::str::from_utf8(&self.svg)
            .map_err(|error| Error::Render(format!("frozen SVG UTF-8: {error}").into()))
    }

    pub(super) fn gradient_defs<'a>(&self, doc: &'a str) -> &'a str {
        &doc[self.ranges.gradient_defs.clone()]
    }

    pub(super) fn clip_defs<'a>(&self, doc: &'a str) -> &'a str {
        &doc[self.ranges.clip_defs.clone()]
    }

    pub(super) fn buffers<'a>(&self, doc: &'a str) -> [&'a str; 4] {
        [
            &doc[self.ranges.buffers[0].clone()],
            &doc[self.ranges.buffers[1].clone()],
            &doc[self.ranges.buffers[2].clone()],
            &doc[self.ranges.buffers[3].clone()],
        ]
    }

    #[cfg(test)]
    pub(crate) fn svg_arc(&self) -> &Arc<[u8]> {
        &self.svg
    }
    // Commands and declaration boundaries share the same buffer offsets.
    // Follow paint order, including adjacent declarations at the same cut.
    pub(crate) fn paint_names(&self, index: usize) -> impl FnMut(usize) -> Option<Arc<str>> + '_ {
        let mut boundaries = self
            .replacements
            .iter()
            .filter_map(move |edit| {
                let buffer = match edit.buffer {
                    ReplacementBuffer::Grid => 2,
                    ReplacementBuffer::Body => 3,
                };
                let ReplacementKind::Declaration(owner) = &edit.kind else {
                    return None;
                };
                (buffer == index).then_some((edit.range.start, owner))
            })
            .peekable();
        let mut names = Vec::new();
        move |offset| {
            while let Some((_, owner)) = boundaries.next_if(|(at, _)| *at <= offset) {
                if let Some(owner) = owner {
                    names.push(&owner.name);
                } else {
                    names.pop();
                }
            }
            names.last().map(|name| Arc::clone(name))
        }
    }

    pub(crate) fn has_deferred_images(&self) -> bool {
        self.replacements
            .iter()
            .any(|r| matches!(r.kind, ReplacementKind::Field(_)))
    }

    pub(crate) fn fonts(&self) -> Option<Arc<FrozenFontRegistry>> {
        self.fonts.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReplacementBuffer {
    Body,
    Grid,
}

struct SvgReplacement {
    buffer: ReplacementBuffer,
    range: Range<usize>,
    kind: ReplacementKind,
}

enum ReplacementKind {
    Declaration(Option<std::sync::Arc<crate::render::backend::Declaration>>),
    Text(Option<PlannedLineOutline>),
    Field(Option<Box<Field>>),
    Fixed {
        content: crate::composition::PlacedContent,
        index: usize,
        scale: (f64, f64),
    },
    InlineSurface,
}

struct PlannedLineOutline {
    identity: usize,
    text: CanonicalPlannedText,
    line_index: usize,
}

#[derive(Default)]
struct SvgGlyphPath<S: SvgSink> {
    data: S,
    invalid: bool,
    allocation_failed: bool,
}

impl<S: SvgSink> SvgGlyphPath<S> {
    fn append(&mut self, tokens: fmt::Arguments<'_>) {
        if !self.allocation_failed && self.data.write_fmt(tokens).is_err() {
            self.allocation_failed = true;
        }
    }

    fn coordinates_are_finite(&mut self, coordinates: &[f32]) -> bool {
        let finite = coordinates.iter().all(|coordinate| coordinate.is_finite());
        self.invalid |= !finite;
        finite
    }
}

impl<S: SvgSink> ttf_parser::OutlineBuilder for SvgGlyphPath<S> {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.coordinates_are_finite(&[x, y]) {
            self.append(format_args!("M{x} {y}"));
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if self.coordinates_are_finite(&[x, y]) {
            self.append(format_args!("L{x} {y}"));
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.coordinates_are_finite(&[x1, y1, x, y]) {
            self.append(format_args!("Q{x1} {y1} {x} {y}"));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.coordinates_are_finite(&[x1, y1, x2, y2, x, y]) {
            self.append(format_args!("C{x1} {y1} {x2} {y2} {x} {y}"));
        }
    }

    fn close(&mut self) {
        self.append(format_args!("Z"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum GroupState {
    View(f64, f64),
    Grid,
    Layer,
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SvgCanvasState {
    Fresh,
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SvgPaint(Color);

impl SvgPaint {
    fn attributes(self, property: &str) -> PaintAttributes<'_> {
        PaintAttributes {
            paint: self,
            property,
        }
    }
}

struct PaintAttributes<'a> {
    paint: SvgPaint,
    property: &'a str,
}

impl fmt::Display for PaintAttributes<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { paint, property } = self;
        write!(formatter, "{property}=\"{paint}\"")?;
        if paint.0.get_alpha() < 1.0 {
            let opacity = paint.0.get_alpha();
            write!(formatter, " {property}-opacity=\"{opacity}\"")?;
        }
        Ok(())
    }
}

struct EscapedText<'a>(&'a str);

struct EscapedAttribute<'a>(&'a str);

impl fmt::Display for EscapedAttribute<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for ch in self.0.chars() {
            match ch {
                '\t' => formatter.write_str("&#9;")?,
                // VT and FF are mandatory line breaks but not XML characters.
                '\n' | '\u{b}' | '\u{c}' => formatter.write_str("&#10;")?,
                '\r' => formatter.write_str("&#13;")?,
                _ => {
                    let mut bytes = [0; 4];
                    EscapedText(ch.encode_utf8(&mut bytes)).fmt(formatter)?;
                }
            }
        }
        Ok(())
    }
}

struct StackAscii<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> StackAscii<N> {
    const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> fmt::Write for StackAscii<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[inline]
fn push_byte(chunk: &mut [u8], pos: &mut usize, byte: u8) {
    chunk[*pos] = byte;
    *pos += 1;
}

#[inline]
fn copy_bytes(chunk: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let end = *pos + bytes.len();
    chunk[*pos..end].copy_from_slice(bytes);
    *pos = end;
}

#[inline]
fn write_quantum_range(
    units: i64,
    ibuf: &mut itoa::Buffer,
    chunk: &mut [u8],
    pos: &mut usize,
) -> Range<usize> {
    let start = *pos;
    coordinates::write_quantum(units, ibuf, chunk, pos);
    start..*pos
}

#[inline]
fn copy_within_range(chunk: &mut [u8], pos: &mut usize, range: Range<usize>) {
    let len = range.end - range.start;
    chunk.copy_within(range, *pos);
    *pos += len;
}

#[inline]
fn flush_ascii_chunk<S: SvgSink>(buf: &mut S, chunk: &[u8], pos: &mut usize) {
    if *pos != 0 {
        let text = std::str::from_utf8(&chunk[..*pos]).expect("ASCII scatter markup");
        let _ = buf.write_str(text);
        *pos = 0;
    }
}

fn emit_scatter_circles<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    suffix: &[u8],
) -> Result<(), Error> {
    const PREFIX: &[u8] = b"<circle cx=\"";
    const MID: &[u8] = b"\" cy=\"";
    if S::COUNTING {
        let fixed_len = PREFIX.len() + MID.len() + suffix.len();
        for &p in points {
            crate::operation::check()?;
            buf.add_counted(
                fixed_len + coordinates::quantum_byte_len(p.x) + coordinates::quantum_byte_len(p.y),
            );
        }
        return Ok(());
    }
    let mut chunk = [0_u8; 4096];
    let mut pos = 0;
    let mut ibuf = itoa::Buffer::new();
    let max_entry = PREFIX.len() + MID.len() + 2 * coordinates::MAX_QUANTUM_BYTES + suffix.len();
    for &p in points {
        crate::operation::check()?;
        if pos + max_entry > chunk.len() {
            flush_ascii_chunk(buf, &chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, PREFIX);
        coordinates::write_quantum(p.x, &mut ibuf, &mut chunk, &mut pos);
        copy_bytes(&mut chunk, &mut pos, MID);
        coordinates::write_quantum(p.y, &mut ibuf, &mut chunk, &mut pos);
        copy_bytes(&mut chunk, &mut pos, suffix);
    }
    flush_ascii_chunk(buf, &chunk, &mut pos);
    Ok(())
}

fn emit_scatter_squares<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    r: i64,
    suffix: &[u8],
) -> Result<(), Error> {
    const PREFIX: &[u8] = b"<polygon points=\"";
    if S::COUNTING {
        let fixed_len = PREFIX.len() + 7 + suffix.len();
        for &p in points {
            crate::operation::check()?;
            let coord_len = coordinates::quantum_byte_len(p.x - r)
                + coordinates::quantum_byte_len(p.x + r)
                + coordinates::quantum_byte_len(p.y - r)
                + coordinates::quantum_byte_len(p.y + r);
            buf.add_counted(fixed_len + 2 * coord_len);
        }
        return Ok(());
    }
    let mut chunk = [0_u8; 4096];
    let mut pos = 0;
    let mut ibuf = itoa::Buffer::new();
    let max_entry = PREFIX.len() + 7 + 8 * coordinates::MAX_QUANTUM_BYTES + suffix.len();
    for &p in points {
        crate::operation::check()?;
        if pos + max_entry > chunk.len() {
            flush_ascii_chunk(buf, &chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, PREFIX);
        let x0_s = pos;
        coordinates::write_quantum(p.x - r, &mut ibuf, &mut chunk, &mut pos);
        let x0_e = pos;
        push_byte(&mut chunk, &mut pos, b',');
        let y1_s = pos;
        coordinates::write_quantum(p.y + r, &mut ibuf, &mut chunk, &mut pos);
        let y1_e = pos;
        push_byte(&mut chunk, &mut pos, b' ');
        let x1_s = pos;
        coordinates::write_quantum(p.x + r, &mut ibuf, &mut chunk, &mut pos);
        let x1_e = pos;
        push_byte(&mut chunk, &mut pos, b',');
        copy_within_range(&mut chunk, &mut pos, y1_s..y1_e);
        push_byte(&mut chunk, &mut pos, b' ');
        copy_within_range(&mut chunk, &mut pos, x1_s..x1_e);
        push_byte(&mut chunk, &mut pos, b',');
        let y0_s = pos;
        coordinates::write_quantum(p.y - r, &mut ibuf, &mut chunk, &mut pos);
        let y0_e = pos;
        push_byte(&mut chunk, &mut pos, b' ');
        copy_within_range(&mut chunk, &mut pos, x0_s..x0_e);
        push_byte(&mut chunk, &mut pos, b',');
        copy_within_range(&mut chunk, &mut pos, y0_s..y0_e);
        copy_bytes(&mut chunk, &mut pos, suffix);
    }
    flush_ascii_chunk(buf, &chunk, &mut pos);
    Ok(())
}

fn emit_scatter_diamonds<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    r: i64,
    suffix: &[u8],
) -> Result<(), Error> {
    const PREFIX: &[u8] = b"<polygon points=\"";
    if S::COUNTING {
        let fixed_len = PREFIX.len() + 7 + suffix.len();
        for &p in points {
            crate::operation::check()?;
            let coord_len = 2 * coordinates::quantum_byte_len(p.x)
                + 2 * coordinates::quantum_byte_len(p.y)
                + coordinates::quantum_byte_len(p.x - r)
                + coordinates::quantum_byte_len(p.x + r)
                + coordinates::quantum_byte_len(p.y - r)
                + coordinates::quantum_byte_len(p.y + r);
            buf.add_counted(fixed_len + coord_len);
        }
        return Ok(());
    }
    let mut chunk = [0_u8; 4096];
    let mut pos = 0;
    let mut ibuf = itoa::Buffer::new();
    let max_entry = PREFIX.len() + 7 + 8 * coordinates::MAX_QUANTUM_BYTES + suffix.len();
    for &p in points {
        crate::operation::check()?;
        if pos + max_entry > chunk.len() {
            flush_ascii_chunk(buf, &chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, PREFIX);
        let horiz = write_quantum_range(p.x, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        coordinates::write_quantum(p.y - r, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b' ');
        coordinates::write_quantum(p.x + r, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        let vert = write_quantum_range(p.y, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b' ');
        copy_within_range(&mut chunk, &mut pos, horiz);
        push_byte(&mut chunk, &mut pos, b',');
        coordinates::write_quantum(p.y + r, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b' ');
        coordinates::write_quantum(p.x - r, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        copy_within_range(&mut chunk, &mut pos, vert);
        copy_bytes(&mut chunk, &mut pos, suffix);
    }
    flush_ascii_chunk(buf, &chunk, &mut pos);
    Ok(())
}

fn emit_scatter_triangles<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    offsets: coordinates::BuiltinPolygonOffsets,
    suffix: &[u8],
) -> Result<(), Error> {
    const PREFIX: &[u8] = b"<polygon points=\"";
    let [(0, oy_apex), (ox_l, oy_base), (ox_r, _)] = offsets.as_slice() else {
        unreachable!("triangle offsets have three canonical vertices");
    };
    let (oy_apex, ox_l, ox_r, oy_base) = (*oy_apex, *ox_l, *ox_r, *oy_base);
    if S::COUNTING {
        let fixed_len = PREFIX.len() + 5 + suffix.len();
        for &p in points {
            crate::operation::check()?;
            let coord_len = coordinates::quantum_byte_len(p.x)
                + coordinates::quantum_byte_len(p.y + oy_apex)
                + coordinates::quantum_byte_len(p.x + ox_l)
                + coordinates::quantum_byte_len(p.x + ox_r)
                + 2 * coordinates::quantum_byte_len(p.y + oy_base);
            buf.add_counted(fixed_len + coord_len);
        }
        return Ok(());
    }
    let mut chunk = [0_u8; 4096];
    let mut pos = 0;
    let mut ibuf = itoa::Buffer::new();
    let max_entry = PREFIX.len() + 5 + 6 * coordinates::MAX_QUANTUM_BYTES + suffix.len();
    for &p in points {
        crate::operation::check()?;
        if pos + max_entry > chunk.len() {
            flush_ascii_chunk(buf, &chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, PREFIX);
        coordinates::write_quantum(p.x, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        coordinates::write_quantum(p.y + oy_apex, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b' ');
        coordinates::write_quantum(p.x + ox_l, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        let yb_s = pos;
        coordinates::write_quantum(p.y + oy_base, &mut ibuf, &mut chunk, &mut pos);
        let yb_e = pos;
        push_byte(&mut chunk, &mut pos, b' ');
        coordinates::write_quantum(p.x + ox_r, &mut ibuf, &mut chunk, &mut pos);
        push_byte(&mut chunk, &mut pos, b',');
        copy_within_range(&mut chunk, &mut pos, yb_s..yb_e);
        copy_bytes(&mut chunk, &mut pos, suffix);
    }
    flush_ascii_chunk(buf, &chunk, &mut pos);
    Ok(())
}

fn emit_scatter_polygons<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    shape: crate::style::BuiltinPolygonShape,
    radius: u32,
    suffix: &[u8],
) -> Result<(), Error> {
    let offsets = coordinates::BuiltinPolygonOffsets::top_down(shape, radius);
    match shape {
        crate::style::BuiltinPolygonShape::Square
        | crate::style::BuiltinPolygonShape::HollowSquare => {
            emit_scatter_squares(buf, points, offsets.max_x(), suffix)
        }
        crate::style::BuiltinPolygonShape::Diamond
        | crate::style::BuiltinPolygonShape::HollowDiamond => {
            emit_scatter_diamonds(buf, points, offsets.max_x(), suffix)
        }
        crate::style::BuiltinPolygonShape::TriangleUp
        | crate::style::BuiltinPolygonShape::TriangleDown
        | crate::style::BuiltinPolygonShape::HollowTriangleUp => {
            emit_scatter_triangles(buf, points, offsets, suffix)
        }
    }
}

fn emit_scatter_open_strokes<S: SvgSink>(
    buf: &mut S,
    points: &[coordinates::QuantumPoint],
    offsets: coordinates::BuiltinOpenStrokeOffsets,
    suffix: &[u8],
) -> Result<(), Error> {
    const PREFIX: &[u8] = b"<path d=\"";
    let segments = offsets.as_slice();
    debug_assert!(!segments.is_empty());
    let seg_count = segments.len();
    let fixed_len = PREFIX.len() + 5 + 6 * (seg_count - 1) + suffix.len();
    if S::COUNTING {
        for &p in points {
            crate::operation::check()?;
            let mut coord_len = 0;
            for &((ox0, oy0), (ox1, oy1)) in segments {
                coord_len += coordinates::quantum_byte_len(p.x + ox0)
                    + coordinates::quantum_byte_len(p.y + oy0)
                    + coordinates::quantum_byte_len(p.x + ox1)
                    + coordinates::quantum_byte_len(p.y + oy1);
            }
            buf.add_counted(fixed_len + coord_len);
        }
        return Ok(());
    }
    let mut chunk = [0_u8; 4096];
    let mut pos = 0;
    let mut ibuf = itoa::Buffer::new();
    let max_entry = fixed_len + 4 * seg_count * coordinates::MAX_QUANTUM_BYTES;
    for &p in points {
        crate::operation::check()?;
        if pos + max_entry > chunk.len() {
            flush_ascii_chunk(buf, &chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, PREFIX);
        for (idx, &((ox0, oy0), (ox1, oy1))) in segments.iter().enumerate() {
            if idx == 0 {
                push_byte(&mut chunk, &mut pos, b'M');
            } else {
                copy_bytes(&mut chunk, &mut pos, b" M");
            }
            coordinates::write_quantum(p.x + ox0, &mut ibuf, &mut chunk, &mut pos);
            push_byte(&mut chunk, &mut pos, b',');
            coordinates::write_quantum(p.y + oy0, &mut ibuf, &mut chunk, &mut pos);
            copy_bytes(&mut chunk, &mut pos, b" L");
            coordinates::write_quantum(p.x + ox1, &mut ibuf, &mut chunk, &mut pos);
            push_byte(&mut chunk, &mut pos, b',');
            coordinates::write_quantum(p.y + oy1, &mut ibuf, &mut chunk, &mut pos);
        }
        copy_bytes(&mut chunk, &mut pos, suffix);
    }
    flush_ascii_chunk(buf, &chunk, &mut pos);
    Ok(())
}

struct PointTokens<'a>(&'a [CanonicalPoint]);

impl fmt::Display for PointTokens<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, point) in self.0.iter().enumerate() {
            if index != 0 {
                formatter.write_str(" ")?;
            }
            write!(formatter, "{},{}", point.x, point.y)?;
        }
        Ok(())
    }
}

struct FontWeight(crate::text::TextWeight);

impl fmt::Display for FontWeight {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 != crate::text::TextWeight::Normal {
            write!(formatter, " font-weight=\"{}\"", self.0.svg_value())?;
        }
        Ok(())
    }
}

impl fmt::Display for EscapedText<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for ch in self.0.chars() {
            match ch {
                '&' => formatter.write_str("&amp;")?,
                '<' => formatter.write_str("&lt;")?,
                '>' => formatter.write_str("&gt;")?,
                '"' => formatter.write_str("&quot;")?,
                '\'' => formatter.write_str("&apos;")?,
                _ => formatter.write_char(ch)?,
            }
        }
        Ok(())
    }
}

/// Internal token sink shared by nonrendering counting and concrete writing.
pub trait SvgSink: Default + fmt::Write {
    /// Whether this sink only counts tokens.
    const COUNTING: bool;
    /// Exact emitted byte count.
    fn len(&self) -> usize;
    /// Report a previous checked-write failure.
    fn check(&self) -> Result<(), Error>;
    /// Append an already emitted section without changing its tokens.
    fn append(&mut self, source: &Self);
    /// Advance a counting-only sink by `bytes` without materializing ASCII tokens.
    fn add_counted(&mut self, bytes: usize);
}

/// Reserved canonical UTF-8 storage. Fixed writers never grow during replay.
#[derive(Default)]
pub struct WriteBuffer {
    text: String,
    fixed: bool,
    failed: bool,
    cancelled: bool,
}

impl WriteBuffer {
    fn prepare(
        bytes: usize,
        stage: &mut crate::layout::kernel::FinalStage<'_>,
        payload: &str,
    ) -> Result<Self, Error> {
        let mut storage = Vec::new();
        reserve_storage(stage, &mut storage, bytes, payload)?;
        let text = String::from_utf8(storage)
            .map_err(|error| Error::Render(format!("{payload}: {error}").into()))?;
        Ok(Self {
            text,
            fixed: true,
            ..Self::default()
        })
    }

    fn clear(&mut self) {
        self.text.clear();
        self.failed = false;
        self.cancelled = false;
    }
}

impl std::ops::Deref for WriteBuffer {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Write for WriteBuffer {
    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> fmt::Result {
        let result = fmt::write(self, args);
        self.failed |= result.is_err();
        result
    }
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let Some(end) = self.text.len().checked_add(text.len()) else {
            self.failed = true;
            return Err(fmt::Error);
        };
        if end > self.text.capacity() {
            if self.fixed || self.failed {
                self.failed = true;
                return Err(fmt::Error);
            }
            let target = end.max(self.text.capacity().saturating_mul(2));
            let additional = target - self.text.len();
            if crate::operation::check().is_err() {
                self.cancelled = true;
                self.failed = true;
                return Err(fmt::Error);
            }
            if self.text.try_reserve_exact(additional).is_err() {
                self.failed = true;
                return Err(fmt::Error);
            }
        }
        self.text.push_str(text);
        Ok(())
    }
}

impl SvgSink for WriteBuffer {
    const COUNTING: bool = false;
    fn len(&self) -> usize {
        self.text.len()
    }
    fn check(&self) -> Result<(), Error> {
        if self.cancelled {
            return Err(Error::Cancelled);
        }
        if self.failed {
            Err(Error::Render(
                "SVG token write exceeded reserved storage".into(),
            ))
        } else {
            Ok(())
        }
    }
    fn append(&mut self, source: &Self) {
        let _ = self.write_str(&source.text);
    }
    fn add_counted(&mut self, _bytes: usize) {
        unreachable!("add_counted is only invoked when SvgSink::COUNTING is true")
    }
}

#[derive(Default)]
pub(crate) struct CountBuffer {
    bytes: usize,
    failed: bool,
    limit: Option<usize>,
    limit_exceeded: Option<usize>,
}

impl fmt::Write for CountBuffer {
    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> fmt::Result {
        let result = fmt::write(self, args);
        self.failed |= result.is_err();
        result
    }
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.add(text.len())
    }
}

impl CountBuffer {
    fn add(&mut self, bytes: usize) -> fmt::Result {
        let Some(total) = self.bytes.checked_add(bytes) else {
            self.failed = true;
            return Err(fmt::Error);
        };
        if self.limit.is_some_and(|limit| total > limit) {
            self.limit_exceeded.get_or_insert(total);
            return Err(fmt::Error);
        }
        self.bytes = total;
        Ok(())
    }
}

impl SvgSink for CountBuffer {
    const COUNTING: bool = true;
    fn len(&self) -> usize {
        self.bytes
    }
    fn check(&self) -> Result<(), Error> {
        if let Some(required) = self.limit_exceeded {
            use crate::errors::{
                BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase,
            };
            let limit = self.limit.expect("bounded token count");
            return Err(Error::Render(
                Diagnostic::new(
                    DiagnosticKind::BudgetExceeded {
                        resource: BudgetResource::Bytes,
                        required: required as u128,
                        limit: limit as u128,
                    },
                    format!("PNG SVG parser input size exceeds the {limit}-byte conversion limit"),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Write)),
            ));
        }
        if self.failed {
            Err(Error::Render("SVG token count overflow".into()))
        } else {
            Ok(())
        }
    }
    fn append(&mut self, source: &Self) {
        let _ = self.add(source.bytes);
    }
    fn add_counted(&mut self, bytes: usize) {
        let _ = self.add(bytes);
    }
}

fn emit_svg_parts_with_ranges<S: SvgSink>(
    out: &mut S,
    size: crate::layout::RootSize,
    gradients: &S,
    clips: &S,
    content: [&S; 4],
) -> Result<SvgPartRanges, Error> {
    emit_svg_header(out, size).map_err(|_| Error::Render("SVG header emission failed".into()))?;
    let (gradient_defs, clip_defs) = if gradients.len() != 0 || clips.len() != 0 {
        let _ = out.write_str("<defs>\n");
        let grad_start = out.len();
        out.append(gradients);
        let grad_end = out.len();
        let clip_start = out.len();
        out.append(clips);
        let clip_end = out.len();
        let _ = out.write_str("</defs>\n");
        (grad_start..grad_end, clip_start..clip_end)
    } else {
        (0..0, 0..0)
    };
    let mut buffers = [0..0, 0..0, 0..0, 0..0];
    for (slot, part) in buffers.iter_mut().zip(content) {
        let start = out.len();
        out.append(part);
        let end = out.len();
        *slot = start..end;
    }
    let _ = out.write_str("</svg>\n");
    out.check()?;
    Ok(SvgPartRanges {
        gradient_defs,
        clip_defs,
        buffers,
    })
}

fn emit_svg_parts<S: SvgSink>(
    out: &mut S,
    size: crate::layout::RootSize,
    gradients: &S,
    clips: &S,
    content: [&S; 4],
) -> Result<(), Error> {
    let _ = emit_svg_parts_with_ranges(out, size, gradients, clips, content)?;
    Ok(())
}

macro_rules! svg_backend_methods {
    ($(fn $name:ident($($arg:ident: $ty:ty),*);)*) => {
        impl Backend for SvgBackend {
            #[cfg(test)]
            fn draw_text(&mut self, position: Point2D, text: &str, style: &TextStyle) -> Result<(), Error> {
                SvgSerializer::draw_text(self, position, text, style)?;
                self.check_buffers()
            }
            #[cfg(test)]
            fn draw_bracket(&mut self, bracket: &SignificanceBracket, style: &BracketStyle) -> Result<(), Error> {
                SvgSerializer::draw_bracket(self, bracket, style)?;
                self.check_buffers()
            }
            #[cfg(not(test))]
            fn draw_text(&mut self, _position: Point2D, _text: &str, _style: &TextStyle) -> Result<(), Error> {
                Err(Error::Render("SVG text publication requires a resolved text plan".into()))
            }
            #[cfg(not(test))]
            fn draw_bracket(&mut self, _bracket: &SignificanceBracket, _style: &BracketStyle) -> Result<(), Error> {
                Err(Error::Render("SVG bracket publication requires a resolved label plan".into()))
            }
            $(fn $name(&mut self, $($arg: $ty),*) -> Result<(), Error> {
                SvgSerializer::$name(self, $($arg),*)?;
                self.check_buffers()
            })*
        }
    };
}

svg_backend_methods! {
    fn declaration(owner: Option<&std::sync::Arc<crate::render::backend::Declaration>>);
    fn begin_native_view(view: crate::composition::NativeViewport);
    fn draw_fixed_content(content: &crate::composition::PlacedContent);
    fn draw_fixed_content_math(content: &crate::composition::PlacedContent);
    fn draw_legend_ops_math(ops: &[crate::orchestrator::elements_draw::DrawOp]);
    fn begin_composite_group(opacity: f64, blend: crate::style::BlendMode, isolation: crate::style::Isolation);
    fn end_composite_group();
    fn begin_path_clip(contour: &crate::render::vector::FrozenPath, fill_rule: crate::style::FillRule);
    fn draw_vector_path(path: &super::vector::CanonicalVectorPath);
    fn draw_inline_image(image: &super::vector::CanonicalInlineImage);
    fn draw_canonical_text(text: &CanonicalPlannedText);
    fn draw_canonical_bracket(bracket: &CanonicalPlannedBracket);
    fn draw_canonical_scatter(scatter: &CanonicalScatter);
    fn draw_canonical_line(points: &[CanonicalPoint], style: &CanonicalLineStyle);
    fn draw_canonical_polygon(points: &[CanonicalPoint], style: &CanonicalFillStyle);
    fn draw_canonical_gradient(gradient: &CanonicalGradientFill);
    fn begin_canonical_clip(region: coordinates::CanonicalBox);
    fn draw_canonical_surface(bounds: coordinates::CanonicalBox, paint: Color, role: SurfaceRole);
    fn draw_canonical_rounded_rect(rounded: coordinates::CanonicalRoundedBox);
    fn begin(width: f64, height: f64);
    fn end();
    fn begin_layer(name: &str);
    fn begin_layer_with_role(name: &str, role: LayerRole);
    fn end_layer();
    fn begin_clip(region: PixelRect);
    fn end_clip();
    fn draw_surface(bounds: PixelRect, paint: Color, role: SurfaceRole);
    fn draw_scatter(points: &[Point2D], style: &PointStyle);
    fn draw_line(points: &[Point2D], style: &LineStyle);
    fn draw_polygon(points: &[Point2D], style: &FillStyle);
    fn draw_linear_gradient(bounds: PixelRect, start: Point2D, end: Point2D, stops: &[GradientStop]);
    fn draw_planned_text(placement: PlannedTextPlacement, plan: &ResolvedTextPlan);
    fn draw_frozen_text(placement: PlannedTextPlacement, plan: &ResolvedTextPlan, fonts: &Arc<FrozenFontRegistry>);
    fn draw_rounded_rect(x: f64, y: f64, width: f64, height: f64, radius: f64, style: &FillStyle);
    fn draw_planned_bracket(call: PlannedSignificanceCall<'_>);
}

impl From<(u8, u8, u8)> for SvgPaint {
    fn from(color: (u8, u8, u8)) -> Self {
        Self(color_from_rgb(color))
    }
}

impl From<Color> for SvgPaint {
    fn from(color: Color) -> Self {
        Self(color)
    }
}

impl fmt::Display for SvgPaint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "#{:02X}{:02X}{:02X}",
            self.0.red(),
            self.0.green(),
            self.0.blue()
        )
    }
}

/// Sample one finalized path-only scene with optional retained callback-free deferred
/// pixel fields evaluated once at exact binary64 device pixel centers.
pub(crate) fn rasterize_svg_bytes_with_fields(
    svg_data: &[u8],
    plan: PngTargetPlan,
    options: &crate::output::PixelOptions,
    inline_fields: &std::collections::HashMap<String, Arc<super::pixel_field::FrozenPixelImage>>,
) -> Result<crate::output::PixelBuffer, Error> {
    crate::scene::validate_png_parser_bytes(svg_data.len())?;
    let (scene, transform, root_css_to_device) =
        prepare_raster(svg_data, plan.source, plan.target_size, inline_fields)?;
    let samples = super::raster::render_with_css_transform(
        &scene,
        transform,
        root_css_to_device,
        plan.target_size,
        options,
    )?;
    Ok(crate::output::PixelBuffer::new(
        samples,
        plan.target_size.width(),
        plan.target_size.height(),
        options.format.unwrap_or_default(),
        options.row_order.unwrap_or_default(),
        match options.sizing {
            Some(PngSizing::Dpi(dpi)) => Some(dpi),
            _ => None,
        },
    ))
}

/// Normalize the frozen marks once, retaining the exact field sampling transform
/// alongside the rasterizer's geometry transform.
pub(crate) fn prepare_raster(
    svg_data: &[u8],
    source: crate::layout::RootSize,
    size: resvg::tiny_skia::IntSize,
    inline_fields: &std::collections::HashMap<String, Arc<super::pixel_field::FrozenPixelImage>>,
) -> Result<
    (
        super::raster::RasterScene,
        resvg::tiny_skia::Transform,
        crate::coordinates::Affine2D,
    ),
    Error,
> {
    if contains_svg_text(svg_data) {
        return Err(Error::Render(
            "rasterization requires the finalized path-only SVG scene".into(),
        ));
    }
    crate::operation::checkpoint()?;
    let scene = super::raster::RasterScene::parse_with_fields(svg_data, inline_fields)?;
    crate::operation::checkpoint()?;
    let source_size = scene.size();
    let (width, height) = source.dimensions()?;
    // The SVG reader stores lengths in binary32 and converts physical units
    // there. Check against the canonical viewport at its native precision;
    // raster rounding itself was already resolved from the original ratio.
    let compatible = |read: f32, expected: f64| {
        let read = f64::from(read);
        (read - expected).abs() <= expected * f64::from(f32::EPSILON) * 4.0
    };
    if !compatible(source_size.width(), width) || !compatible(source_size.height(), height) {
        return Err(Error::Render(
            "rendered SVG scene dimensions do not match its canonical CSS dimensions".into(),
        ));
    }
    let transform = png_transform(source_size, size);
    let tw = f64::from(size.width());
    let th = f64::from(size.height());
    let sx = if tw.to_bits() == width.to_bits() {
        1.0
    } else {
        tw / width
    };
    let sy = if th.to_bits() == height.to_bits() {
        1.0
    } else {
        th / height
    };
    let root_css_to_device = crate::coordinates::Affine2D::scale(sx, sy)?;

    Ok((scene, transform, root_css_to_device))
}

fn contains_svg_text(svg_data: &[u8]) -> bool {
    svg_data
        .windows(b"<text".len())
        .any(|window| window == b"<text")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PngTargetPlan {
    source: crate::layout::RootSize,
    target_size: resvg::tiny_skia::IntSize,
}

impl PngTargetPlan {
    pub(crate) fn new(source: crate::layout::RootSize, sizing: PngSizing) -> Result<Self, Error> {
        #[cfg(test)]
        PNG_TARGET_PLAN_CALLS.with(|calls| calls.set(calls.get() + 1));
        validate_png_sizing(sizing)?;
        let (width, height) = source.raster_dimensions(sizing)?;
        Self::with_dimensions(source, width, height)
    }

    pub(crate) fn for_target(
        source: crate::layout::RootSize,
        dimensions: (u32, u32),
    ) -> Result<Self, Error> {
        #[cfg(test)]
        PNG_TARGET_PLAN_CALLS.with(|calls| calls.set(calls.get() + 1));
        let plan = Self::with_dimensions(source, dimensions.0, dimensions.1)?;
        if !source.supports_raster_dimensions(dimensions.0, dimensions.1)? {
            return Err(Error::Data("pixel target dimensions cannot be obtained by proportional sampling of this viewport".into()));
        }
        Ok(plan)
    }

    fn with_dimensions(
        source: crate::layout::RootSize,
        width: u32,
        height: u32,
    ) -> Result<Self, Error> {
        crate::scene::validate_png_target_dimensions(width, height)?;
        let target_size = resvg::tiny_skia::IntSize::from_wh(width, height)
            .ok_or_else(|| Error::Render("computed zero-sized png output".into()))?;
        Ok(Self {
            source,
            target_size,
        })
    }

    pub(crate) fn dimensions(self) -> (u32, u32) {
        (self.target_size.width(), self.target_size.height())
    }
}

pub(crate) fn validate_png_sizing(sizing: PngSizing) -> Result<(), Error> {
    match sizing {
        PngSizing::Source => Ok(()),
        PngSizing::Dpi(dpi) => ensure_positive_finite(dpi, "png dpi"),
        PngSizing::Scale(scale) => ensure_positive_finite(scale, "png scale"),
        PngSizing::Width(width) => ensure_positive_dimension(width, "png width"),
        PngSizing::Height(height) => ensure_positive_dimension(height, "png height"),
    }
}

fn ensure_positive_finite(value: f64, label: &str) -> Result<(), Error> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(Error::Render(
            format!("{label} must be positive and finite; got {value}").into(),
        ))
    }
}

fn ensure_positive_dimension(value: u32, label: &str) -> Result<(), Error> {
    if value > 0 {
        Ok(())
    } else {
        Err(Error::Render(format!("{label} must be positive").into()))
    }
}

fn png_transform(
    source: resvg::tiny_skia::Size,
    target_size: resvg::tiny_skia::IntSize,
) -> resvg::tiny_skia::Transform {
    let target = target_size.to_size();
    resvg::tiny_skia::Transform::from_scale(
        target.width() / source.width(),
        target.height() / source.height(),
    )
}

struct PngBuffer(Vec<u8>);

impl std::io::Write for PngBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let end = self
            .0
            .len()
            .checked_add(bytes.len())
            .ok_or_else(|| std::io::Error::other("PNG output byte count overflow"))?;
        if end > self.0.capacity() {
            let capacity = end.max(self.0.capacity().saturating_mul(2));
            let additional = capacity - self.0.len();
            crate::operation::check().map_err(std::io::Error::other)?;
            self.0
                .try_reserve_exact(additional)
                .map_err(std::io::Error::other)?;
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn png_io_error(error: std::io::Error) -> Error {
    if error
        .get_ref()
        .is_some_and(<dyn std::error::Error + Send + Sync>::is::<Error>)
    {
        return *error
            .into_inner()
            .expect("checked error source")
            .downcast::<Error>()
            .expect("checked native error");
    }
    Error::Render(format!("write png data: {error}").into())
}

fn png_error(error: png::EncodingError) -> Error {
    match error {
        png::EncodingError::IoError(error) => png_io_error(error),
        other => Error::Render(format!("encode png: {other}").into()),
    }
}

pub(crate) fn encode_png(
    samples: &[u8],
    size: resvg::tiny_skia::IntSize,
    compression: PngCompression,
    dpi: Option<u32>,
) -> Result<Vec<u8>, Error> {
    use std::io::Write as _;
    let mut bytes = PngBuffer(Vec::new());
    {
        let mut encoder = png::Encoder::new(&mut bytes, size.width(), size.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(map_png_compression(compression));
        if let Some(dpi) = dpi {
            encoder.set_pixel_dims(Some(png::PixelDimensions {
                xppu: dpi,
                yppu: dpi,
                unit: png::Unit::Meter,
            }));
        }
        let mut writer = encoder.write_header().map_err(png_error)?;
        let row_bytes = size.width() as usize * 4;
        {
            const CHUNK_BYTES: usize = 64 * 1024;
            crate::operation::check()?;
            let mut stream = writer
                .stream_writer_with_size(CHUNK_BYTES)
                .map_err(png_error)?;
            for row in samples.chunks_exact(row_bytes) {
                crate::operation::checkpoint()?;
                stream.write_all(row).map_err(png_io_error)?;
            }
            stream.finish().map_err(png_error)?;
        }
        writer.finish().map_err(png_error)?;
    }
    crate::operation::checkpoint()?;
    Ok(bytes.0)
}

fn map_png_compression(compression: PngCompression) -> png::Compression {
    match compression {
        PngCompression::None => png::Compression::NoCompression,
        PngCompression::Fast => png::Compression::Fast,
        PngCompression::Balanced => png::Compression::Balanced,
        PngCompression::High => png::Compression::High,
    }
}

/// SVG-backed `Backend` implementation.
///
/// Plot modules currently pass geometry in the same bottom-up
/// coordinate convention used by the original Plotters shim. This
/// backend converts those marks to SVG's top-down coordinate system
/// at the final drawing boundary. Marks, axes, text, and clips all use
/// the same math-style canvas coordinates at the trait boundary.
///
/// Supports balanced nested layer and clip scopes which emit `<g>` groups.
/// Top-level layers carrying [`LayerRole::Grid`] are buffered separately and
/// emitted after semantic surfaces but before ordinary content at `end()` time,
/// ensuring grid lines always appear behind data marks without constraining
/// their unique IDs.
pub struct SvgSerializer<S: SvgSink> {
    commands: Commands,
    output: Option<FinalizedSvgOutput>,
    size: crate::layout::RootSize,
    width: f64,
    height: f64,
    body: S,
    /// Buffered Canvas root surfaces (emitted before panel surfaces).
    root_surfaces: S,
    /// Buffered Plot panel surfaces (emitted before grid and body content).
    panel_surfaces: S,
    /// Buffered grid layer content (emitted before body at end).
    grid_buf: S,
    clip_defs: S,
    gradient_defs: S,
    group_stack: Vec<GroupState>,
    next_clip_id: usize,
    next_gradient_id: usize,
    state: SvgCanvasState,
    fonts: Option<Arc<FrozenFontRegistry>>,
    replacements: Vec<SvgReplacement>,
    replacement_count: usize,
    auxiliary_replacement_count: usize,
    fixed: bool,
    document: String,
    expected_document_bytes: Option<usize>,
}

/// Concrete canonical SVG writer.
pub type SvgBackend = SvgSerializer<WriteBuffer>;

pub(crate) struct SvgStorage {
    writer: SvgBackend,
}

#[derive(Clone, Copy)]
pub(crate) struct SvgStorageRequirements {
    pub(crate) scopes: usize,
}

impl SvgStorage {
    #[expect(
        clippy::too_many_lines,
        reason = "counts and pre-reserves all canonical SVG buffers, replacements, and inline pixel fields together"
    )]
    pub(crate) fn prepare(
        size: crate::layout::RootSize,
        fonts: Arc<FrozenFontRegistry>,
        requirements: SvgStorageRequirements,
        stage: &mut crate::layout::kernel::FinalStage<'_>,
        visit: impl FnOnce(&mut SvgSerializer<CountBuffer>) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let (width, height) = size.layout_dimensions()?;
        let mut groups = Vec::new();
        reserve_storage(
            stage,
            &mut groups,
            requirements.scopes,
            "canonical SVG scopes",
        )?;
        let mut count = SvgSerializer {
            output: None,
            commands: Commands::default(),
            size,
            width,
            height,
            body: CountBuffer::default(),
            root_surfaces: CountBuffer::default(),
            panel_surfaces: CountBuffer::default(),
            grid_buf: CountBuffer::default(),
            clip_defs: CountBuffer::default(),
            gradient_defs: CountBuffer::default(),
            group_stack: groups,
            next_clip_id: 0,
            next_gradient_id: 0,
            state: SvgCanvasState::Open,
            fonts: None,
            replacements: Vec::new(),
            replacement_count: 0,
            auxiliary_replacement_count: 0,
            fixed: true,
            document: String::new(),
            expected_document_bytes: None,
        };
        visit(&mut count)?;
        count.check_buffers()?;
        if !count.group_stack.is_empty() {
            return Err(Error::Render(
                "canonical SVG count ended with unclosed scopes".into(),
            ));
        }
        let mut document = CountBuffer::default();
        emit_svg_parts(
            &mut document,
            size,
            &count.gradient_defs,
            &count.clip_defs,
            [
                &count.root_surfaces,
                &count.panel_surfaces,
                &count.grid_buf,
                &count.body,
            ],
        )?;
        let mut replacements = Vec::new();
        reserve_storage(
            stage,
            &mut replacements,
            count
                .replacement_count
                .checked_add(count.auxiliary_replacement_count)
                .ok_or_else(|| Error::Render("SVG replacement count overflow".into()))?,
            "canonical SVG replacements",
        )?;
        let document_storage =
            WriteBuffer::prepare(document.len(), stage, "canonical SVG document")?;
        Ok(Self {
            writer: SvgSerializer {
                commands: count.commands.prepare(stage)?,
                output: None,
                size,
                width,
                height,
                body: WriteBuffer::prepare(count.body.len(), stage, "canonical SVG body")?,
                root_surfaces: WriteBuffer::prepare(
                    count.root_surfaces.len(),
                    stage,
                    "canonical SVG root surfaces",
                )?,
                panel_surfaces: WriteBuffer::prepare(
                    count.panel_surfaces.len(),
                    stage,
                    "canonical SVG panel surfaces",
                )?,
                grid_buf: WriteBuffer::prepare(count.grid_buf.len(), stage, "canonical SVG grid")?,
                clip_defs: WriteBuffer::prepare(
                    count.clip_defs.len(),
                    stage,
                    "canonical SVG clips",
                )?,
                gradient_defs: WriteBuffer::prepare(
                    count.gradient_defs.len(),
                    stage,
                    "canonical SVG gradients",
                )?,
                group_stack: count.group_stack,
                next_clip_id: 0,
                next_gradient_id: 0,
                state: SvgCanvasState::Fresh,
                fonts: Some(fonts),
                replacements,
                replacement_count: 0,
                auxiliary_replacement_count: 0,
                fixed: true,
                document: document_storage.text,
                expected_document_bytes: Some(document.len()),
            },
        })
    }

    pub(crate) fn into_backend(self) -> SvgBackend {
        self.writer
    }
}

impl SvgBackend {
    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
        self.output = None;
        if self.state == SvgCanvasState::Open {
            return Err(Error::Render(
                "svg backend begin called while a canvas is already open".into(),
            ));
        }
        if self.fixed && self.state == SvgCanvasState::Closed {
            return Err(Error::Render(
                "prepared SVG storage permits only one concrete lifecycle".into(),
            ));
        }
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(Error::Render(
                "svg backend canvas dimensions must be positive".into(),
            ));
        }
        if self.fixed && (width, height) != (self.width, self.height) {
            return Err(Error::Render(
                "SVG dimensions must match prepared storage".into(),
            ));
        }
        if !self.fixed {
            self.size = crate::layout::RootSize::new(width, height);
        }
        self.width = width;
        self.height = height;
        if !self.fixed {
            self.commands = Commands::default();
        }
        self.body.clear();
        self.root_surfaces.clear();
        self.panel_surfaces.clear();
        self.grid_buf.clear();
        self.clip_defs.clear();
        self.gradient_defs.clear();
        self.group_stack.clear();
        self.next_clip_id = 0;
        self.next_gradient_id = 0;
        self.replacements.clear();
        self.replacement_count = 0;
        self.auxiliary_replacement_count = 0;
        self.state = SvgCanvasState::Open;
        Ok(())
    }
}

impl<S: SvgSink> SvgSerializer<S> {
    pub(crate) fn draw_fixed_content(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_fixed_content")?;
        self.record(|| Command::Fixed(Box::new(content.clone())))?;
        let index = self.replacement_count;
        let output = self.buf();
        let start = output.len();
        emit_fixed_content(output, content, index, false)?;
        self.append_replacement(
            start,
            ReplacementKind::Fixed {
                content: content.clone(),
                index,
                scale: self.view_scale(),
            },
        )
    }

    pub(crate) fn draw_fixed_content_math(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_fixed_content")?;
        let content = content.shifted_y(self.height)?;
        self.draw_fixed_content(&content)
    }

    pub(crate) fn draw_legend_ops_math(
        &mut self,
        ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<(), Error> {
        self.ensure_begun("draw_legend_ops_math")?;
        let shifted =
            crate::orchestrator::elements_draw::translate_legend_draw_ops(ops, 0.0, self.height)?;
        for op in &shifted {
            crate::operation::check()?;
            match op {
                crate::orchestrator::elements_draw::DrawOp::BeginPathClip {
                    contour,
                    fill_rule,
                } => {
                    self.begin_path_clip(contour, *fill_rule)?;
                }
                crate::orchestrator::elements_draw::DrawOp::EndClip => self.end_clip()?,
                crate::orchestrator::elements_draw::DrawOp::BeginGroup {
                    opacity,
                    blend,
                    isolation,
                } => self.begin_composite_group(*opacity, *blend, *isolation)?,
                crate::orchestrator::elements_draw::DrawOp::EndGroup => {
                    self.end_composite_group()?;
                }
                crate::orchestrator::elements_draw::DrawOp::Path(path) => {
                    self.draw_vector_path(path)?;
                }
                crate::orchestrator::elements_draw::DrawOp::Image(image) => {
                    self.draw_inline_image(image)?;
                }
                crate::orchestrator::elements_draw::DrawOp::Declaration(_)
                | crate::orchestrator::elements_draw::DrawOp::BeginPickOwner(_)
                | crate::orchestrator::elements_draw::DrawOp::EndPickOwner => {}
                _ => {
                    return Err(Error::Render(
                        "unsupported legend build draw op in SVG publication".into(),
                    ))
                }
            }
        }
        self.check_buffers()
    }

    pub(crate) fn begin_composite_group(
        &mut self,
        opacity: f64,
        blend: crate::style::BlendMode,
        isolation: crate::style::Isolation,
    ) -> Result<(), Error> {
        self.ensure_begun("begin_composite_group")?;
        self.record(|| Command::Group(opacity, blend, isolation))?;
        let isolate = isolation == crate::style::Isolation::Isolate
            || opacity < 1.0
            || blend != crate::style::BlendMode::Normal;
        let has_blend = blend != crate::style::BlendMode::Normal;
        let buf = self.buf();
        let _ = write!(buf, "<g");
        if opacity < 1.0 {
            let _ = write!(buf, " opacity=\"{opacity}\"");
        }
        if isolate || has_blend {
            let _ = write!(buf, " style=\"");
            if isolate {
                let _ = write!(buf, "isolation:isolate;");
            }
            if has_blend {
                let _ = write!(buf, "mix-blend-mode:{};", blend.svg_name());
            }
            let _ = write!(buf, "\"");
        }
        let _ = writeln!(buf, ">");
        self.push_group(GroupState::Layer)
    }

    pub(crate) fn end_composite_group(&mut self) -> Result<(), Error> {
        self.end_layer()
    }

    pub(crate) fn begin_path_clip(
        &mut self,
        contour: &crate::render::vector::FrozenPath,
        fill_rule: crate::style::FillRule,
    ) -> Result<(), Error> {
        self.ensure_begun("begin_path_clip")?;
        self.record(|| Command::PathClip(contour.native.clone(), fill_rule))?;
        let id = self.next_clip_id;
        self.next_clip_id = self
            .next_clip_id
            .checked_add(1)
            .ok_or_else(|| Error::Render("SVG clip identifier overflow".into()))?;
        let rule = fill_rule.as_str();
        let escaped = Self::escape_text(&contour.svg);
        let _ = writeln!(
            self.clip_defs,
            "<clipPath id=\"clip-{id}\"><path d=\"{escaped}\" clip-rule=\"{rule}\" fill-rule=\"{rule}\"/></clipPath>",
        );
        let _ = writeln!(self.buf(), "<g clip-path=\"url(#clip-{id})\">");
        self.push_group(GroupState::Clip)
    }

    fn alloc_paint_def(&mut self) -> Result<usize, Error> {
        let id = self.next_gradient_id;
        self.next_gradient_id = self
            .next_gradient_id
            .checked_add(1)
            .ok_or_else(|| Error::Render("SVG paint definition identifier overflow".into()))?;
        Ok(id)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "dispatches solid, linear, radial, hatch and tile SVG paint defs"
    )]
    fn emit_paint_attr(
        &mut self,
        paint: &super::vector::CanonicalSvgPaint,
        attr: &str,
    ) -> Result<String, Error> {
        use super::vector::CanonicalSvgPaint;
        match paint {
            CanonicalSvgPaint::Solid(color) => Ok(format!("{}", SvgPaint(*color).attributes(attr))),
            CanonicalSvgPaint::Linear {
                x1,
                y1,
                x2,
                y2,
                user_space,
                spread,
                stops,
                transform,
            } => {
                let id = self.alloc_paint_def()?;
                let units = if *user_space {
                    "userSpaceOnUse"
                } else {
                    "objectBoundingBox"
                };
                let _ = write!(
                    self.gradient_defs,
                    "<linearGradient id=\"paint-{id}\" x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" gradientUnits=\"{units}\" spreadMethod=\"{}\"",
                    spread.as_str()
                );
                if let Some(tf) = transform {
                    let [a, b, c, d, tx, ty] = tf.coeffs();
                    let _ = write!(
                        self.gradient_defs,
                        " gradientTransform=\"matrix({a} {b} {c} {d} {tx} {ty})\""
                    );
                }
                let _ = write!(self.gradient_defs, ">");
                for stop in stops {
                    let c = stop.color();
                    let _ = write!(
                        self.gradient_defs,
                        "<stop offset=\"{}\" stop-color=\"#{:02x}{:02x}{:02x}\"",
                        stop.offset(),
                        c.red(),
                        c.green(),
                        c.blue()
                    );
                    if c.get_alpha() < 1.0 {
                        let _ = write!(self.gradient_defs, " stop-opacity=\"{}\"", c.get_alpha());
                    }
                    let _ = write!(self.gradient_defs, "/>");
                }
                let _ = writeln!(self.gradient_defs, "</linearGradient>");
                Ok(format!("{attr}=\"url(#paint-{id})\""))
            }
            CanonicalSvgPaint::Radial {
                cx,
                cy,
                r,
                fx,
                fy,
                user_space,
                spread,
                stops,
                transform,
            } => {
                let id = self.alloc_paint_def()?;
                let units = if *user_space {
                    "userSpaceOnUse"
                } else {
                    "objectBoundingBox"
                };
                let _ = write!(
                    self.gradient_defs,
                    "<radialGradient id=\"paint-{id}\" cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" gradientUnits=\"{units}\" spreadMethod=\"{}\"",
                    spread.as_str()
                );
                if let (Some(fx), Some(fy)) = (fx, fy) {
                    let _ = write!(self.gradient_defs, " fx=\"{fx}\" fy=\"{fy}\"");
                }
                if let Some(tf) = transform {
                    let [a, b, c, d, tx, ty] = tf.coeffs();
                    let _ = write!(
                        self.gradient_defs,
                        " gradientTransform=\"matrix({a} {b} {c} {d} {tx} {ty})\""
                    );
                }
                let _ = write!(self.gradient_defs, ">");
                for stop in stops {
                    let c = stop.color();
                    let _ = write!(
                        self.gradient_defs,
                        "<stop offset=\"{}\" stop-color=\"#{:02x}{:02x}{:02x}\"",
                        stop.offset(),
                        c.red(),
                        c.green(),
                        c.blue()
                    );
                    if c.get_alpha() < 1.0 {
                        let _ = write!(self.gradient_defs, " stop-opacity=\"{}\"", c.get_alpha());
                    }
                    let _ = write!(self.gradient_defs, "/>");
                }
                let _ = writeln!(self.gradient_defs, "</radialGradient>");
                Ok(format!("{attr}=\"url(#paint-{id})\""))
            }
            CanonicalSvgPaint::Hatch {
                angle,
                spacing,
                width,
                color,
                background,
                origin,
                transform,
            } => {
                let id = self.alloc_paint_def()?;
                let _ = write!(
                    self.gradient_defs,
                    "<pattern id=\"paint-{id}\" width=\"{spacing}\" height=\"{spacing}\" patternUnits=\"userSpaceOnUse\" patternTransform=\""
                );
                if let Some(tf) = transform {
                    let [a, b, c, d, tx, ty] = tf.coeffs();
                    let _ = write!(self.gradient_defs, "matrix({a} {b} {c} {d} {tx} {ty}) ");
                }
                let _ = write!(
                    self.gradient_defs,
                    "translate({},{}) rotate({angle})\">",
                    origin.0, origin.1
                );
                if let Some(bg) = background {
                    let bg_attr = SvgPaint(*bg).attributes("fill");
                    let _ = write!(
                        self.gradient_defs,
                        "<rect width=\"{spacing}\" height=\"{spacing}\" {bg_attr}/>"
                    );
                }
                let stroke_attr = SvgPaint(*color).attributes("stroke");
                let mid = spacing * 0.5;
                let _ = writeln!(
                    self.gradient_defs,
                    "<line x1=\"0\" y1=\"{mid}\" x2=\"{spacing}\" y2=\"{mid}\" {stroke_attr} stroke-width=\"{width}\"/></pattern>"
                );
                Ok(format!("{attr}=\"url(#paint-{id})\""))
            }
            CanonicalSvgPaint::Tile {
                width,
                height,
                origin,
                transform,
                image_resource,
                paths,
            } => {
                let id = self.alloc_paint_def()?;
                let mut child_svg = String::new();
                if let Some(uri) = image_resource {
                    let img_id = format!("__lichtung_tile_{id}");
                    let _ = write!(
                        child_svg,
                        "<image id=\"{img_id}\" x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" preserveAspectRatio=\"none\" href=\"{}\"/>",
                        Self::escape_text(&uri.preserved)
                    );
                }
                for op in paths {
                    use crate::render::vector::TileOp;
                    match op {
                        TileOp::Begin(a) => {
                            let _ = write!(child_svg, "<g opacity=\"{a}\">");
                        }
                        TileOp::Draw(batch) => {
                            for child in batch {
                                child_svg.push_str(&self.format_vector_path_svg(child)?);
                            }
                        }
                        TileOp::End => child_svg.push_str("</g>"),
                    }
                }
                let _ = write!(
                    self.gradient_defs,
                    "<pattern id=\"paint-{id}\" width=\"{width}\" height=\"{height}\" patternUnits=\"userSpaceOnUse\""
                );
                if origin.0 != 0.0 || origin.1 != 0.0 || transform.is_some() {
                    let _ = write!(self.gradient_defs, " patternTransform=\"");
                    if origin.0 != 0.0 || origin.1 != 0.0 {
                        let _ = write!(self.gradient_defs, "translate({} {}) ", origin.0, origin.1);
                    }
                    if let Some(tf) = transform {
                        let [a, b, c, d, tx, ty] = tf.coeffs();
                        let _ = write!(self.gradient_defs, "matrix({a} {b} {c} {d} {tx} {ty})");
                    }
                    let _ = write!(self.gradient_defs, "\"");
                }
                let _ = writeln!(self.gradient_defs, ">{child_svg}</pattern>");
                Ok(format!("{attr}=\"url(#paint-{id})\""))
            }
        }
    }

    fn format_vector_path_svg(
        &mut self,
        path: &super::vector::CanonicalVectorPath,
    ) -> Result<String, Error> {
        if path.contour.svg.is_empty() || (path.fill.is_none() && path.stroke.is_none()) {
            return Ok(String::new());
        }
        let fill_attr = match &path.fill {
            Some(p) => self.emit_paint_attr(p, "fill")?,
            None => "fill=\"none\"".to_owned(),
        };
        let gap_attr = match path.stroke.as_ref().and_then(|s| s.gap_paint.as_ref()) {
            Some(gp) => Some(self.emit_paint_attr(gp, "stroke")?),
            None => None,
        };
        let stroke_attr = match &path.stroke {
            Some(st) => Some(self.emit_paint_attr(&st.paint, "stroke")?),
            None => None,
        };
        let rule = path.fill_rule.as_str();
        let d = Self::escape_text(&path.contour.svg);
        let mut out = String::new();
        if let (Some(st), Some(gap_pa)) = (&path.stroke, &gap_attr) {
            if let Some(arr) = &st.dasharray {
                if path.fill.is_some() {
                    let _ = writeln!(out, "<path d=\"{d}\" {fill_attr} fill-rule=\"{rule}\"/>");
                }
                let gap_extra = if let Some((gap_arr, gap_off)) =
                    super::vector::gap_dash_svg(arr, st.dashoffset)
                {
                    if gap_off == 0.0 {
                        format!(" stroke-dasharray=\"{gap_arr}\"")
                    } else {
                        format!(" stroke-dasharray=\"{gap_arr}\" stroke-dashoffset=\"{gap_off}\"")
                    }
                } else {
                    String::new()
                };
                let _ = writeln!(
                    out,
                    "<path d=\"{d}\" fill=\"none\" {gap_pa} stroke-width=\"{}\" stroke-linecap=\"butt\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{}\"{gap_extra}/>",
                    st.width,
                    st.join.as_str(),
                    st.miter_limit
                );
                if let Some(sa) = &stroke_attr {
                    let mut extra = format!(" stroke-dasharray=\"{arr}\"");
                    if st.dashoffset != 0.0 {
                        let _ = write!(extra, " stroke-dashoffset=\"{}\"", st.dashoffset);
                    }
                    let _ = writeln!(
                        out,
                        "<path d=\"{d}\" fill=\"none\" {sa} stroke-width=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{}\"{extra}/>",
                        st.width,
                        st.cap.as_str(),
                        st.join.as_str(),
                        st.miter_limit
                    );
                }
                return Ok(out);
            }
        }
        let _ = write!(out, "<path d=\"{d}\" {fill_attr}");
        if path.fill.is_some() && rule != "nonzero" {
            let _ = write!(out, " fill-rule=\"{rule}\"");
        }
        if let (Some(st), Some(sa)) = (&path.stroke, &stroke_attr) {
            let _ = write!(
                out,
                " {sa} stroke-width=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{}\"",
                st.width,
                st.cap.as_str(),
                st.join.as_str(),
                st.miter_limit
            );
            if let Some(arr) = &st.dasharray {
                let _ = write!(out, " stroke-dasharray=\"{arr}\"");
                if st.dashoffset != 0.0 {
                    let _ = write!(out, " stroke-dashoffset=\"{}\"", st.dashoffset);
                }
            }
        }
        let _ = writeln!(out, "/>");
        Ok(out)
    }

    pub(crate) fn draw_vector_path(
        &mut self,
        path: &super::vector::CanonicalVectorPath,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_vector_path")?;
        let snippet = self.format_vector_path_svg(path)?;
        if !snippet.is_empty() {
            self.record(|| Command::Path(Box::new(path.clone())))?;
            let _ = write!(self.buf(), "{snippet}");
        }
        Ok(())
    }

    pub(crate) fn draw_inline_image(
        &mut self,
        image: &super::vector::CanonicalInlineImage,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_inline_image")?;
        self.record(|| Command::Image(Box::new(image.clone())))?;
        let id = self.alloc_paint_def()?;
        let rendering = if image.pixelated {
            "crisp-edges"
        } else {
            "auto"
        };
        let buf = self.buf();
        let (x, y) = if let Some(mat) = image.transform {
            let [a, b, c, d, tx, ty] = mat.coeffs();
            let _ = writeln!(buf, "<g transform=\"matrix({a} {b} {c} {d} {tx} {ty})\">");
            (0., 0.)
        } else {
            (image.x, image.y)
        };
        let _ = write!(buf, "<image id=\"__lichtung_inline_{id}\" x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" image-rendering=\"{rendering}\" href=\"", image.width, image.height);
        let start = buf.len();
        let _ = write!(buf, "{}", Self::escape_text(&image.resource.preserved));
        if let Some(field) = &image.deferred {
            let plan = (!S::COUNTING).then(|| {
                Box::new(Field {
                    id,
                    source: field.clone(),
                    size: (image.width, image.height),
                    transform: image.transform,
                    view: self.view_scale(),
                })
            });
            self.append_replacement(start, ReplacementKind::Field(plan))?;
        }
        let _ = writeln!(self.buf(), "\"/>");
        if image.transform.is_some() {
            let _ = writeln!(self.buf(), "</g>");
        }
        Ok(())
    }

    fn view_scale(&self) -> (f64, f64) {
        self.group_stack
            .iter()
            .fold((1., 1.), |(x, y), group| match group {
                GroupState::View(sx, sy) => (x * sx, y * sy),
                _ => (x, y),
            })
    }

    pub(crate) fn begin_native_view(
        &mut self,
        view: crate::composition::NativeViewport,
    ) -> Result<(), Error> {
        self.ensure_begun("begin_native_view")?;
        let (sx, sy) = view.scale();
        let (x, y) = view.translation();
        self.record(|| Command::Transform([sx, 0., 0., sy, x, y]))?;
        let _ = writeln!(
            self.buf(),
            "<g transform=\"translate({x} {y}) scale({sx} {sy})\">"
        );
        self.push_group(GroupState::View(sx, sy))
    }

    pub(crate) fn begin_translate_group(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        self.ensure_begun("begin_translate_group")?;
        self.record(|| Command::Transform([1., 0., 0., 1., dx, dy]))?;
        let _ = writeln!(self.buf(), "<g transform=\"translate({dx} {dy})\">");
        self.push_group(GroupState::Layer)?;
        Ok(())
    }

    pub(crate) fn end_translate_group(&mut self) -> Result<(), Error> {
        self.end_layer()
    }

    pub(crate) fn begin_layer(&mut self, name: &str) -> Result<(), Error> {
        self.begin_layer_with_role(name, LayerRole::Generic)
    }

    pub(crate) fn begin_layer_with_role(
        &mut self,
        name: &str,
        role: LayerRole,
    ) -> Result<(), Error> {
        self.ensure_begun("begin_layer")?;
        if role == LayerRole::Grid {
            if !self.group_stack.is_empty() {
                return Err(Error::Render(
                    "svg grid layer must begin at the top level".into(),
                ));
            }
            self.record_in(2, || Command::Layer(name.to_owned()))?;
            let escaped = Self::escape_text(name);
            let _ = writeln!(self.grid_buf, "<g id=\"{escaped}\">");
            self.push_group(GroupState::Grid)?;
        } else {
            self.record(|| Command::Layer(name.to_owned()))?;
            let escaped = Self::escape_text(name);
            let _ = writeln!(self.buf(), "<g id=\"{escaped}\">");
            self.push_group(GroupState::Layer)?;
        }
        Ok(())
    }

    pub(crate) fn end_layer(&mut self) -> Result<(), Error> {
        self.ensure_begun("end_layer")?;
        self.record(|| Command::End)?;
        match self.group_stack.last() {
            Some(GroupState::Grid) => {
                let _ = writeln!(self.grid_buf, "</g>");
                self.group_stack.pop();
            }
            Some(GroupState::Layer | GroupState::View(..)) => {
                let _ = writeln!(self.buf(), "</g>");
                self.group_stack.pop();
            }
            Some(GroupState::Clip) => {
                return Err(Error::Render(
                    "svg end_layer called while a clip scope is active".into(),
                ));
            }
            None => {
                return Err(Error::Render(
                    "svg end_layer called without a matching begin_layer".into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error> {
        self.ensure_begun("begin_clip")?;
        let region = validate_clip_region(region)?;
        self.begin_canonical_clip(coordinates::CanonicalBox::from_bottom_up(
            region,
            self.height,
        )?)
    }

    pub(crate) fn begin_canonical_clip(
        &mut self,
        region: coordinates::CanonicalBox,
    ) -> Result<(), Error> {
        self.ensure_begun("begin_clip")?;
        self.record(|| Command::Clip(region))?;
        let id = self.next_clip_id;
        self.next_clip_id = self
            .next_clip_id
            .checked_add(1)
            .ok_or_else(|| Error::Render("SVG clip identifier overflow".into()))?;
        let _ = writeln!(
            self.clip_defs,
            "<clipPath id=\"clip-{id}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>",
            region.x, region.y, region.width, region.height,
        );
        let _ = writeln!(self.buf(), "<g clip-path=\"url(#clip-{id})\">");
        self.push_group(GroupState::Clip)?;
        Ok(())
    }

    pub(crate) fn end_clip(&mut self) -> Result<(), Error> {
        self.ensure_begun("end_clip")?;
        self.record(|| Command::End)?;
        match self.group_stack.last() {
            Some(GroupState::Clip) => {
                let _ = writeln!(self.buf(), "</g>");
                self.group_stack.pop();
                Ok(())
            }
            Some(GroupState::Grid | GroupState::Layer | GroupState::View(..)) => Err(
                Error::Render("svg end_clip called while a layer scope is active".into()),
            ),
            None => Err(Error::Render(
                "svg end_clip called without a matching begin_clip".into(),
            )),
        }
    }

    pub(crate) fn draw_surface(
        &mut self,
        bounds: PixelRect,
        paint: Color,
        role: SurfaceRole,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_surface")?;
        let bounds = validate_surface_bounds(bounds)?;
        self.draw_canonical_surface(
            coordinates::CanonicalBox::from_bottom_up(bounds, self.height)?,
            paint,
            role,
        )
    }

    pub(crate) fn draw_canonical_surface(
        &mut self,
        bounds: coordinates::CanonicalBox,
        paint: Color,
        role: SurfaceRole,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_surface")?;
        let full_root = role == SurfaceRole::CanvasRoot
            && bounds.x.units() == 0
            && bounds.y.units() == 0
            && bounds.width.value().to_bits() == self.width.to_bits()
            && bounds.height.value().to_bits() == self.height.to_bits();
        // The root paper covers even the residual fraction outside the
        // inward layout budget, including in a nested frozen page.
        let rect = if full_root {
            let (width, height) = self.size.dimensions()?;
            crate::layout::Rect::new(0., 0., width, height)?
        } else {
            crate::layout::Rect::from_canonical(bounds)?
        };
        let surface = || Command::Surface(rect, paint);
        match role {
            SurfaceRole::CanvasRoot => self.record_in(0, surface)?,
            SurfaceRole::PlotPanel => self.record_in(1, surface)?,
            SurfaceRole::InlinePanel => self.record(surface)?,
        }
        let paint = SvgPaint(paint).attributes("fill");
        if full_root {
            let _ = writeln!(
                self.root_surfaces,
                "<rect width=\"100%\" height=\"100%\" {paint}/>"
            );
        } else if role == SurfaceRole::InlinePanel {
            let start = self.buf().len();
            let _ = writeln!(
                self.buf(),
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {paint}/>",
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            );
            self.append_replacement(start, ReplacementKind::InlineSurface)?;
        } else {
            let buffer = match role {
                SurfaceRole::CanvasRoot => &mut self.root_surfaces,
                SurfaceRole::PlotPanel => &mut self.panel_surfaces,
                SurfaceRole::InlinePanel => unreachable!("handled above"),
            };
            let _ = writeln!(
                buffer,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {paint}/>",
                bounds.x, bounds.y, bounds.width, bounds.height,
            );
        }
        Ok(())
    }

    pub(crate) fn draw_scatter(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_scatter")?;
        let scatter = CanonicalScatter::new(points, style, self.height, None)?;
        self.draw_canonical_scatter(&scatter)
    }

    pub(crate) fn draw_canonical_scatter(
        &mut self,
        scatter: &CanonicalScatter,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_scatter")?;
        self.record(|| Command::Scatter(Box::new(scatter.clone())))?;
        let color = SvgPaint::from(scatter.color).attributes("fill");
        let outline = scatter
            .outline
            .map(|(color, width)| (SvgPaint::from(color).attributes("stroke"), width));
        let mut suffix = StackAscii::<256>::new();
        match &scatter.markers {
            CanonicalMarkers::Circles { points, radius } => {
                if let Some((outline_color, outline_width)) = &outline {
                    writeln!(
                        suffix,
                        "\" r=\"{radius}\" {color} {outline_color} stroke-width=\"{outline_width}\"/>"
                    )
                } else {
                    writeln!(suffix, "\" r=\"{radius}\" {color}/>")
                }
                .map_err(|_| Error::Render("scatter circle SVG attribute suffix overflow".into()))?;
                emit_scatter_circles(self.buf(), points, suffix.as_bytes())
            }
            CanonicalMarkers::HollowCircles {
                points,
                centerline_radius,
                stroke_width,
                ..
            } => {
                if stroke_width.units() == 0 {
                    return Ok(());
                }
                let stroke = SvgPaint::from(scatter.color).attributes("stroke");
                writeln!(
                    suffix,
                    "\" r=\"{centerline_radius}\" fill=\"none\" {stroke} stroke-width=\"{stroke_width}\"/>"
                )
                .map_err(|_| {
                    Error::Render("scatter hollow circle SVG attribute suffix overflow".into())
                })?;
                emit_scatter_circles(self.buf(), points, suffix.as_bytes())
            }
            CanonicalMarkers::Polygons {
                points,
                shape,
                radius,
            } => {
                if let Some((outline_color, outline_width)) = &outline {
                    writeln!(
                        suffix,
                        "\" {color} {outline_color} stroke-width=\"{outline_width}\" stroke-linejoin=\"miter\" stroke-miterlimit=\"{POLYGON_MITER_LIMIT:.1}\"/>"
                    )
                } else {
                    writeln!(suffix, "\" {color}/>")
                }
                .map_err(|_| {
                    Error::Render("scatter polygon SVG attribute suffix overflow".into())
                })?;
                emit_scatter_polygons(self.buf(), points, *shape, *radius, suffix.as_bytes())
            }
            CanonicalMarkers::HollowPolygons {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                if stroke_width.units() == 0 {
                    return Ok(());
                }
                let stroke = SvgPaint::from(scatter.color).attributes("stroke");
                writeln!(
                    suffix,
                    "\" fill=\"none\" {stroke} stroke-width=\"{stroke_width}\" stroke-linejoin=\"miter\" stroke-miterlimit=\"{POLYGON_MITER_LIMIT:.1}\"/>"
                )
                .map_err(|_| {
                    Error::Render("scatter hollow polygon SVG attribute suffix overflow".into())
                })?;
                emit_scatter_polygons(self.buf(), points, *shape, *radius, suffix.as_bytes())
            }
            CanonicalMarkers::OpenStrokes {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                if stroke_width.units() == 0 {
                    return Ok(());
                }
                let stroke = SvgPaint::from(scatter.color).attributes("stroke");
                writeln!(
                    suffix,
                    "\" fill=\"none\" {stroke} stroke-width=\"{stroke_width}\" stroke-linecap=\"round\"/>"
                )
                .map_err(|_| {
                    Error::Render("scatter open stroke SVG attribute suffix overflow".into())
                })?;
                let offsets = coordinates::BuiltinOpenStrokeOffsets::top_down(*shape, *radius);
                emit_scatter_open_strokes(self.buf(), points, offsets, suffix.as_bytes())
            }
        }
    }

    pub(crate) fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error> {
        self.ensure_begun("draw_line")?;
        if points.len() < 2 {
            return Ok(());
        }
        let points = primitives::path(points, PathKind::Line, self.height, None)?;
        let style = CanonicalLineStyle::new(style)?;
        self.draw_canonical_line(&points, &style)
    }

    pub(crate) fn draw_canonical_line(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalLineStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_line")?;
        self.record(|| Command::Line(points.to_vec(), Box::new(style.clone())))?;
        let stroke = SvgPaint::from(style.color).attributes("stroke");
        let pts_str = PointTokens(points);
        let buf = self.buf();
        if let Some((dasharray, offset)) = style.dash() {
            let _ = write!(
                buf,
                "<polyline points=\"{pts_str}\" fill=\"none\" {stroke} stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-dasharray=\"{dasharray}\"",
                style.width,
            );
            if offset != 0. {
                let _ = write!(buf, " stroke-dashoffset=\"{offset}\"");
            }
            let _ = writeln!(buf, "/>");
        } else {
            let _ = writeln!(
                buf,
                "<polyline points=\"{pts_str}\" fill=\"none\" {stroke} stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                style.width
            );
        }
        Ok(())
    }

    pub(crate) fn draw_polygon(
        &mut self,
        points: &[Point2D],
        style: &FillStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_polygon")?;
        if points.len() < 3 {
            return Ok(());
        }
        let points = primitives::path(points, PathKind::Polygon, self.height, None)?;
        let style = CanonicalFillStyle::new(style)?;
        self.draw_canonical_polygon(&points, &style)
    }

    pub(crate) fn draw_canonical_polygon(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalFillStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_polygon")?;
        self.record(|| Command::Polygon(points.to_vec(), style.clone()))?;
        let hatch_fill = if style.hatch.is_some() {
            Some(self.emit_paint_attr(&style.canonical_fill_paint(), "fill")?)
        } else {
            None
        };
        let solid_fill = SvgPaint::from(style.color).attributes("fill");
        let sampling = if style.crisp_edges {
            " shape-rendering=\"crispEdges\""
        } else {
            ""
        };
        let pts_str = PointTokens(points);
        if style.stroke_inside {
            let buf = self.buf();
            match &hatch_fill {
                Some(fill) => {
                    let _ = writeln!(buf, "<polygon points=\"{pts_str}\"{sampling} {fill}/>");
                }
                None => {
                    let _ = writeln!(
                        buf,
                        "<polygon points=\"{pts_str}\"{sampling} {solid_fill}/>"
                    );
                }
            }
            if style.stroke.get_alpha() > 0.0 && style.stroke_width.units() > 0 {
                if let Some(geometry) =
                    primitives::inner_stroke_geometry(points, style.stroke_width)?
                {
                    let mut d = String::new();
                    let mut ring = |corners: &[CanonicalPoint; 4]| {
                        let _ = write!(
                            d,
                            "M {} {}L {} {}L {} {}L {} {}Z",
                            corners[0].x,
                            corners[0].y,
                            corners[1].x,
                            corners[1].y,
                            corners[2].x,
                            corners[2].y,
                            corners[3].x,
                            corners[3].y,
                        );
                    };
                    ring(&geometry.outer);
                    let rule = if let Some(inner) = &geometry.inner {
                        ring(inner);
                        "evenodd"
                    } else {
                        "nonzero"
                    };
                    let stroke = SvgPaint::from(style.stroke).attributes("fill");
                    let _ = writeln!(
                        buf,
                        "<path d=\"{d}\"{sampling} {stroke} fill-rule=\"{rule}\"/>"
                    );
                }
            }
            return Ok(());
        }
        let stroke = SvgPaint::from(style.stroke).attributes("stroke");
        let buf = self.buf();
        match &hatch_fill {
            Some(fill) => {
                let _ = writeln!(
                    buf,
                    "<polygon points=\"{pts_str}\"{sampling} {fill} {stroke} stroke-width=\"{}\" stroke-linejoin=\"miter\" stroke-miterlimit=\"{POLYGON_MITER_LIMIT:.1}\"/>",
                    style.stroke_width,
                );
            }
            None => {
                let _ = writeln!(
                    buf,
                    "<polygon points=\"{pts_str}\"{sampling} {solid_fill} {stroke} stroke-width=\"{}\" stroke-linejoin=\"miter\" stroke-miterlimit=\"{POLYGON_MITER_LIMIT:.1}\"/>",
                    style.stroke_width,
                );
            }
        }
        Ok(())
    }

    pub(crate) fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<(), Error> {
        self.ensure_begun("draw_linear_gradient")?;
        let gradient = CanonicalGradientFill::new(bounds, start, end, stops, self.height, None)?;
        self.draw_canonical_gradient(&gradient)
    }

    pub(crate) fn draw_canonical_gradient(
        &mut self,
        gradient: &CanonicalGradientFill,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_linear_gradient")?;
        self.record(|| Command::Gradient(Box::new(gradient.clone())))?;
        let id = self.next_gradient_id;
        self.next_gradient_id = self
            .next_gradient_id
            .checked_add(1)
            .ok_or_else(|| Error::Render("SVG gradient identifier overflow".into()))?;
        let _ = writeln!(
            self.gradient_defs,
            "<linearGradient id=\"linear-gradient-{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">",
            gradient.start.x, gradient.start.y, gradient.end.x, gradient.end.y,
        );
        for stop in &gradient.stops {
            let offset = stop.offset;
            let color = SvgPaint::from(stop.color);
            let _ = write!(
                self.gradient_defs,
                "<stop offset=\"{offset}\" stop-color=\"{color}\""
            );
            if stop.color.get_alpha() < 1.0 {
                let _ = write!(
                    self.gradient_defs,
                    " stop-opacity=\"{}\"",
                    stop.color.get_alpha()
                );
            }
            let _ = writeln!(self.gradient_defs, "/>");
        }
        let _ = writeln!(self.gradient_defs, "</linearGradient>");
        let _ = writeln!(
            self.buf(),
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"url(#linear-gradient-{id})\"/>",
            gradient.bounds.x,
            gradient.bounds.y,
            gradient.bounds.width,
            gradient.bounds.height,
        );
        Ok(())
    }

    pub(crate) fn draw_rounded_rect(
        &mut self,
        rect_x: f64,
        rect_y: f64,
        rect_w: f64,
        rect_h: f64,
        radius: f64,
        style: &FillStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_rounded_rect")?;
        let rounded = validate_rounded_rect(rect_x, rect_y, rect_w, rect_h, radius)?;
        validate_fill_style(style)?;
        self.draw_canonical_rounded_rect(coordinates::CanonicalRoundedBox::from_bottom_up(
            rounded,
            style,
            self.height,
        )?)
    }

    pub(crate) fn draw_canonical_rounded_rect(
        &mut self,
        rounded: coordinates::CanonicalRoundedBox,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_rounded_rect")?;
        self.record(|| Command::Rounded(rounded))?;
        let fill = SvgPaint::from(rounded.color).attributes("fill");
        let stroke = SvgPaint::from(rounded.stroke).attributes("stroke");
        let buf = self.buf();
        let _ = writeln!(
            buf,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" ry=\"{}\" {fill} {stroke} stroke-width=\"{}\"/>",
            rounded.bounds.x,
            rounded.bounds.y,
            rounded.bounds.width,
            rounded.bounds.height,
            rounded.radius,
            rounded.radius,
            rounded.stroke_width,
        );
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn draw_text(
        &mut self,
        position: Point2D,
        text: &str,
        style: &TextStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_text")?;
        let canonical = validate_text(position, style)?;
        let fill = SvgPaint::from(style.color).attributes("fill");
        let escaped = Self::escape_text(text);
        let x = canonical.position.x;
        let y = canonical.position.y.inverted(self.height)?;
        let anchor = match style.anchor {
            TextAnchor::Start => "start",
            TextAnchor::Middle => "middle",
            TextAnchor::End => "end",
        };
        let weight = FontWeight(style.weight);
        let preserve_space = if text.contains("  ") {
            " xml:space=\"preserve\""
        } else {
            ""
        };
        let buf = self.buf();
        if canonical.rotation.is_rotated() {
            let _ = writeln!(
                buf,
                "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\"{weight}{preserve_space} {fill} text-anchor=\"{anchor}\" dominant-baseline=\"middle\" transform=\"rotate({},{},{})\">{escaped}</text>",
                x,
                y,
                Self::escape_text(&style.font_family.css().map_err(|error| Error::Render(error.to_string().into()))?),
                style.font_size,
                canonical.rotation,
                x,
                y
            );
        } else {
            let _ = writeln!(
                buf,
                "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\"{weight}{preserve_space} {fill} text-anchor=\"{anchor}\" dominant-baseline=\"middle\">{escaped}</text>",
                x,
                y,
                Self::escape_text(&style.font_family.css().map_err(|error| Error::Render(error.to_string().into()))?),
                style.font_size
            );
        }
        Ok(())
    }

    pub(crate) fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_planned_text")?;
        let text = CanonicalPlannedText::new(placement, plan, self.height, None)?;
        self.draw_canonical_text(&text)
    }

    pub(crate) fn draw_frozen_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        fonts: &Arc<FrozenFontRegistry>,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_frozen_text")?;
        fonts
            .validate_frozen_plan(plan)
            .map_err(|error| Error::from(error).with_prefix("frozen text capture"))?;
        let text = CanonicalPlannedText::new_with_fonts(
            placement,
            plan,
            self.height,
            None,
            Some(Arc::clone(fonts)),
        )?;
        self.draw_canonical_text(&text)
    }

    pub(crate) fn draw_canonical_text(&mut self, text: &CanonicalPlannedText) -> Result<(), Error> {
        self.ensure_begun("draw_planned_text")?;
        self.draw_multiline_planned_text(text)
    }

    #[cfg(test)]
    pub(crate) fn draw_bracket(
        &mut self,
        bracket: &SignificanceBracket,
        style: &BracketStyle,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_bracket")?;
        let canonical = validate_bracket(bracket, style)?;
        let stroke = SvgPaint::from(style.color).attributes("stroke");
        let fill = SvgPaint::from(style.label_color).attributes("fill");
        let label = Self::escape_text(&bracket.label);
        let css = style
            .font_family
            .css()
            .map_err(|error| Error::Render(error.to_string().into()))?;
        let font_family = Self::escape_text(&css);
        let weight = FontWeight(style.weight);
        let height = self.height;
        let line_start_y = canonical.line_start.y.inverted(height)?;
        let line_end_y = canonical.line_end.y.inverted(height)?;
        let first_tick_y = canonical.first_tick_end.y.inverted(height)?;
        let second_tick_y = canonical.second_tick_end.y.inverted(height)?;
        let label_y = canonical.label_position.y.inverted(height)?;
        let buf = self.buf();
        match canonical.orientation {
            super::backend::BracketOrientation::Vertical => {
                let _ = writeln!(
                    buf,
                    "<path class=\"significance-bracket\" d=\"M {} {} L {} {} M {} {} L {} {} M {} {} L {} {}\" fill=\"none\" {stroke} stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                    canonical.line_start.x,
                    line_start_y,
                    canonical.line_end.x,
                    line_end_y,
                    canonical.line_start.x,
                    line_start_y,
                    canonical.first_tick_end.x,
                    first_tick_y,
                    canonical.line_end.x,
                    line_end_y,
                    canonical.second_tick_end.x,
                    second_tick_y,
                    style.width,
                );
                let _ = writeln!(
                    buf,
                    "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-family=\"{font_family}\" font-size=\"{}\"{weight} {fill}>{label}</text>",
                    canonical.label_position.x, label_y, style.font_size,
                );
            }
            super::backend::BracketOrientation::Horizontal => {
                let _ = writeln!(
                    buf,
                    "<path class=\"significance-bracket horizontal\" d=\"M {} {} L {} {} M {} {} L {} {} M {} {} L {} {}\" fill=\"none\" {stroke} stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                    canonical.line_start.x,
                    line_start_y,
                    canonical.line_end.x,
                    line_end_y,
                    canonical.line_start.x,
                    line_start_y,
                    canonical.first_tick_end.x,
                    first_tick_y,
                    canonical.line_end.x,
                    line_end_y,
                    canonical.second_tick_end.x,
                    second_tick_y,
                    style.width,
                );
                let _ = writeln!(
                    buf,
                    "<text x=\"{}\" y=\"{}\" text-anchor=\"start\" dominant-baseline=\"middle\" font-family=\"{font_family}\" font-size=\"{}\"{weight} {fill}>{label}</text>",
                    canonical.label_position.x, label_y, style.font_size,
                );
            }
        }
        Ok(())
    }

    pub(crate) fn draw_planned_bracket(
        &mut self,
        call: PlannedSignificanceCall<'_>,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_planned_bracket")?;
        let bracket = CanonicalPlannedBracket::new(call, self.height, None)?;
        self.draw_canonical_bracket(&bracket)
    }

    pub(crate) fn draw_canonical_bracket(
        &mut self,
        bracket: &CanonicalPlannedBracket,
    ) -> Result<(), Error> {
        self.ensure_begun("draw_planned_bracket")?;
        self.record(|| {
            Command::Bracket(
                Box::new(bracket.points),
                bracket.color,
                bracket.width.value(),
            )
        })?;
        let stroke = SvgPaint::from(bracket.color).attributes("stroke");
        let suffix = match bracket.orientation {
            super::backend::BracketOrientation::Vertical => "",
            super::backend::BracketOrientation::Horizontal => " horizontal",
        };
        let [start, end, first, second] = bracket.points;
        let _ = writeln!(self.buf(),
            "<path class=\"significance-bracket{suffix}\" d=\"M {} {} L {} {} M {} {} L {} {} M {} {} L {} {}\" fill=\"none\" {stroke} stroke-width=\"{}\" stroke-linecap=\"round\"/>",
            start.x, start.y, end.x, end.y, start.x, start.y, first.x, first.y, end.x, end.y, second.x, second.y, bracket.width);
        self.draw_canonical_text(&bracket.text)
    }
}

impl SvgBackend {
    fn end(&mut self) -> Result<(), Error> {
        if self.state != SvgCanvasState::Open {
            return Err(Error::Render("svg backend ended before begin".into()));
        }
        if !self.group_stack.is_empty() {
            return Err(Error::Render(
                format!(
                    "svg backend ended with {} unclosed layer/clip scopes",
                    self.group_stack.len()
                )
                .into(),
            ));
        }
        self.check_buffers()?;
        let mut svg = WriteBuffer {
            text: std::mem::take(&mut self.document),
            fixed: self.fixed,
            ..WriteBuffer::default()
        };
        let ranges = emit_svg_parts_with_ranges(
            &mut svg,
            self.size,
            &self.gradient_defs,
            &self.clip_defs,
            [
                &self.root_surfaces,
                &self.panel_surfaces,
                &self.grid_buf,
                &self.body,
            ],
        )?;
        if self
            .expected_document_bytes
            .is_some_and(|expected| expected != svg.len())
        {
            return Err(Error::Render(
                "canonical SVG differs from counted byte size".into(),
            ));
        }
        // Release intermediate section buffers before freezing the shared Arc<[u8]>.
        self.root_surfaces = WriteBuffer::default();
        self.panel_surfaces = WriteBuffer::default();
        self.grid_buf = WriteBuffer::default();
        self.body = WriteBuffer::default();
        self.gradient_defs = WriteBuffer::default();
        self.clip_defs = WriteBuffer::default();
        let bytes: Arc<[u8]> = svg.text.into_bytes().into();
        let outline_plan = SvgOutlinePlan::Ready(SvgOutlineSource {
            commands: Box::new(std::mem::take(&mut self.commands)),
            fonts: self.fonts.clone(),
            svg: Arc::clone(&bytes),
            ranges,
            replacements: std::mem::take(&mut self.replacements),
        });
        self.output = Some(FinalizedSvgOutput {
            size: self.size,
            bytes,
            outline_plan,
        });
        self.state = SvgCanvasState::Closed;
        Ok(())
    }
}

fn apply_replacements<S: SvgSink>(
    source: &str,
    buffer: ReplacementBuffer,
    replacements: &[SvgReplacement],
    fonts: Option<&FrozenFontRegistry>,
    range: Range<usize>,
    outlined: &mut S,
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    let mut cursor = range.start;
    for replacement in replacements
        .iter()
        .filter(|replacement| replacement.buffer == buffer)
        .filter(|replacement| {
            // Zero-width boundaries belong to the side containing their ink.
            match replacement.kind {
                ReplacementKind::Declaration(Some(_)) => {
                    policy.ids.is_some() && range.contains(&replacement.range.start)
                }
                ReplacementKind::Declaration(None) => {
                    policy.ids.is_some()
                        && replacement.range.start > range.start
                        && replacement.range.start <= range.end
                }
                _ => replacement.range.start < range.end && replacement.range.end > range.start,
            }
        })
    {
        if replacement.range.start < cursor
            || replacement.range.end < replacement.range.start
            || replacement.range.end > range.end
        {
            return Err(Error::Render(
                "planned SVG text replacement ranges are invalid".into(),
            ));
        }
        let _ = outlined.write_str(&source[cursor..replacement.range.start]);
        outlined.check()?;
        match &replacement.kind {
            ReplacementKind::Declaration(owner) => policy
                .ids
                .expect("selected named paint")
                .emit(outlined, owner.as_deref())?,
            ReplacementKind::Text(Some(outline)) if policy.outline => {
                let environment = outline
                    .text
                    .retained_fonts()
                    .map(Arc::as_ref)
                    .or(fonts)
                    .ok_or_else(|| {
                        Error::Render(
                            "planned SVG text was serialized without its retained font environment"
                                .into(),
                        )
                    })?;
                SvgBackend::outline_planned_line(environment, outline, policy, outlined)?;
            }
            ReplacementKind::Text(_) => {
                if !policy.outline {
                    let _ = outlined.write_str(&source[replacement.range.clone()]);
                }
            }
            ReplacementKind::Field(field) => {
                if let (Some(sampling), Some(field)) = (policy.sampling, field) {
                    let uri = sampling.sample(field, policy.scale)?;
                    let _ = outlined.write_str(&uri);
                } else {
                    let _ = outlined.write_str(&source[replacement.range.clone()]);
                }
            }
            ReplacementKind::Fixed {
                content,
                index,
                scale,
            } => {
                emit_fixed_with_policy(outlined, content, *index, policy.nested().scaled(*scale))?;
            }
            ReplacementKind::InlineSurface => {
                if policy.paper {
                    let _ = outlined.write_str(&source[replacement.range.clone()]);
                }
            }
        }
        cursor = replacement.range.end;
    }
    let _ = outlined.write_str(&source[cursor..range.end]);
    outlined.check()
}

pub(crate) fn emit_fixed_content<S: SvgSink>(
    output: &mut S,
    content: &crate::composition::PlacedContent,
    index: usize,
    outline: bool,
) -> Result<(), Error> {
    emit_fixed_with_policy(output, content, index, ReplayPolicy::new(outline))
}

fn emit_fixed_with_policy<S: SvgSink>(
    output: &mut S,
    content: &crate::composition::PlacedContent,
    index: usize,
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    emit_fixed_scoped(
        output,
        content,
        &format!("__lichtung_fixed_{index}"),
        &format!("__lichtung_panel_{index}_"),
        policy,
    )
}

fn emit_fixed_scoped<S: SvgSink>(
    output: &mut S,
    content: &crate::composition::PlacedContent,
    image_id: &str,
    namespace: &str,
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    if content.is_empty() {
        return Ok(());
    }
    let frame = content.frame;
    let object = content.object;
    let (left, top, width, height) = (frame.left(), frame.top(), frame.width(), frame.height());
    let _ = writeln!(output, "<svg x=\"{left}\" y=\"{top}\" width=\"{width}\" height=\"{height}\" viewBox=\"{left} {top} {width} {height}\" overflow=\"hidden\">");
    if let Some(native) = content.native_output() {
        emit_native_fragment(output, native, object, namespace, policy.nested())?;
    } else {
        let href = match content.href(policy.outline) {
            Ok(href) => href,
            Err(Error::Render(_)) if policy.unknown_images => content.href(false)?,
            Err(error) => return Err(error),
        };
        let _ = writeln!(output,
            "<image id=\"{image_id}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" image-rendering=\"{}\" href=\"{href}\"/>",
            object.left(), object.top(), object.width(), object.height(), content.rendering.svg());
    }
    let _ = writeln!(output, "</svg>");
    output.check()
}

// Fixed native content retains its actual text nodes and resource scopes.
// Only serializer-owned XML identifiers and references are namespaced here;
// scientific ownership and layout never come from inspecting SVG.
fn emit_native_fragment<S: SvgSink>(
    output: &mut S,
    native: &crate::Output,
    object: crate::layout::Rect,
    namespace: &str,
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    let scale = (
        object.width() / native.width(),
        object.height() / native.height(),
    );
    let bytes = native.scene().svg_variant(policy.scaled(scale))?;
    let source = std::str::from_utf8(&bytes)
        .map_err(|error| Error::Render(format!("native fragment UTF-8: {error}").into()))?;
    let document = roxmltree::Document::parse(source)
        .map_err(|error| Error::Render(format!("native fragment XML: {error}").into()))?;
    let root = document.root_element();
    let _ = writeln!(output,
        "<svg x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" preserveAspectRatio=\"none\" overflow=\"hidden\">",
        object.left(), object.top(), object.width(), object.height(), native.width(), native.height());
    let Some(first) = root.first_child() else {
        let _ = output.write_str("</svg>\n");
        return output.check();
    };
    let end = root.last_child().expect("nonempty fragment").range().end;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (index, node) in root.descendants().skip(1).enumerate() {
        if index.is_multiple_of(64) {
            crate::operation::checkpoint()?;
        }
        if !node.is_element() {
            continue;
        }
        if node.has_tag_name("style") && node.text() == Some(NATIVE_STROKE_STYLE) {
            edits.push((node.range(), String::new()));
            continue;
        }
        for attr in node.attributes() {
            let value = attr.value();
            let replacement = if attr.name() == "data-lichtung-name" {
                None
            } else if matches!(attr.name(), "id" | "data-lichtung-fragment-of") {
                Some(format!("{namespace}{value}"))
            } else if let Some(id) = value
                .strip_prefix("url(#")
                .and_then(|value| value.strip_suffix(')'))
            {
                Some(format!("url(#{namespace}{id})"))
            } else if attr.name() == "href" {
                value
                    .strip_prefix('#')
                    .map(|id| format!("#{namespace}{id}"))
            } else {
                None
            };
            if let Some(value) = replacement {
                edits.push((attr.range_value(), EscapedAttribute(&value).to_string()));
            }
        }
        if matches!(
            node.tag_name().name(),
            "line" | "path" | "polyline" | "polygon" | "circle"
        ) {
            // A fixed viewport scales its pens with the source. Override the
            // native root's display-only non-scaling stroke rule locally.
            if let Some(attr) = node.attribute_node("style") {
                let style = format!("{};vector-effect:none", attr.value());
                edits.push((attr.range_value(), EscapedAttribute(&style).to_string()));
            } else {
                let offset = node.range().start + 1 + node.tag_name().name().len();
                edits.push((offset..offset, " style=\"vector-effect:none\"".to_owned()));
            }
        }
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut cursor = first.range().start;
    for (range, content) in edits {
        if range.start < cursor || range.end > end {
            return Err(Error::Render(
                "overlapping native fragment resource ranges".into(),
            ));
        }
        let _ = output.write_str(&source[cursor..range.start]);
        let _ = output.write_str(&content);
        output.check()?;
        cursor = range.end;
    }
    let _ = output.write_str(&source[cursor..end]);
    let _ = output.write_str("</svg>\n");
    output.check()
}

pub(super) const NATIVE_STROKE_STYLE: &str =
    "line,path,polyline,polygon,circle{vector-effect:non-scaling-stroke}";
fn emit_svg_header(svg: &mut impl fmt::Write, size: crate::layout::RootSize) -> fmt::Result {
    emit_svg_root(svg, size)?;
    writeln!(svg, "<style>{NATIVE_STROKE_STYLE}</style>")
}

fn emit_svg_root(svg: &mut impl fmt::Write, size: crate::layout::RootSize) -> fmt::Result {
    let (width, height) = size.dimensions().map_err(|_| fmt::Error)?;
    if let Some(physical) = size.physical_size() {
        let unit = physical.unit().suffix();
        writeln!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}{unit}\" height=\"{}{unit}\" viewBox=\"0 0 {width} {height}\" preserveAspectRatio=\"none\" role=\"img\">",
            physical.width(),
            physical.height(),
        )?;
    } else {
        writeln!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" role=\"img\">"
        )?;
    }
    Ok(())
}
