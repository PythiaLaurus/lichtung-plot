//! Capturing and validating backend implementations used by render orchestration.

use crate::elements::drawn_store::{ScopeKind, ScopeNode};
use crate::text::target::{LayoutTextSlot, LayoutTexts, SelectedText};
use crate::Error;
use std::cell::RefCell;

use crate::font::canonical::SealedTextVerifier;
use crate::layout::{PixelRect, ResolvedTextPlan};
use crate::render::backend::{
    self, Backend, BracketStyle, FillStyle, GradientStop, LayerRole, LineStyle,
    PlannedSignificanceCall, PlannedTextPlacement, Point2D, PointStyle, SignificanceBracket,
    SurfaceRole, TextStyle,
};
use crate::render::coordinates::CanonicalPoint;
use crate::render::coordinates::{CanonicalBox, CanonicalRoundedBox};
use crate::render::primitives::{
    self, CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalPlannedBracket,
    CanonicalPlannedText, CanonicalScatter, PathKind,
};

mod paint;
mod viewport;

pub(crate) struct TextReplayPlan {
    pub(crate) semantics: crate::output::accessibility::capture::Plan,
    pick_cuts: Vec<paint::ReplayCut>,
    pub(crate) layout_texts: std::sync::Arc<LayoutTexts>,
    calls: Vec<PlannedCall>,
    storage: RefCell<PreparedReplayStorage>,
    pub(crate) layout_report: Option<crate::layout::LayoutReport>,
    pub(crate) color_scales: Option<std::sync::Arc<[crate::output::audit::FrozenColorScale]>>,
    pub(crate) captured_legends:
        Option<std::sync::Arc<crate::decorations::legend::CapturedLegends>>,
}

impl std::fmt::Debug for TextReplayPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TextReplayPlan")
            .field("calls", &self.calls)
            .finish_non_exhaustive()
    }
}

struct PreparedReplayStorage {
    svg: Option<crate::render::svg_backend::SvgStorage>,
    null: Option<NullBackend>,
}

impl TextReplayPlan {
    pub(crate) fn take_svg_backend(&self) -> Result<crate::render::svg_backend::SvgBackend, Error> {
        let mut storage = self
            .storage
            .try_borrow_mut()
            .map_err(|_| Error::Render("prepared scene storage is already borrowed".into()))?;
        if storage.null.is_some() {
            return Err(Error::Render(
                "prepared SVG requires successful final Null validation".into(),
            ));
        }
        storage
            .svg
            .take()
            .map(crate::render::svg_backend::SvgStorage::into_backend)
            .ok_or_else(|| Error::Render("prepared SVG storage was already consumed".into()))
    }

    #[cfg(test)]
    pub(crate) fn retained_text(
        &self,
    ) -> Vec<(CanonicalPlannedText, &crate::layout::text::FrozenText)> {
        self.calls
            .iter()
            .flat_map(PlannedCall::expanded)
            .filter_map(|call| match call {
                PlannedCall::PlannedText(text) => {
                    Some((text.canonical.clone(), &text.canonical.0.text))
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn replay(
        &self,
        width: f64,
        height: f64,
        backend: &mut dyn Backend,
        scope: &str,
    ) -> Result<(), Error> {
        backend.begin(width, height)?;
        let replayed = self.replay_open(backend);
        let ended = backend.end();
        backend::finish_scope(replayed, ended, scope)
    }

    pub(crate) fn replay_picks(
        &self,
        width: f64,
        height: f64,
        fonts: Option<std::sync::Arc<crate::font::canonical::FrozenFontRegistry>>,
        mut placed_axes: crate::elements::picking::PlacedAxes,
    ) -> crate::Result<crate::elements::picking_scene::PickScene> {
        let mut builder = crate::elements::picking_scene::PickSceneBuilder::new(fonts);
        builder.begin(width, height)?;
        let mut cuts = self.pick_cuts.iter().peekable();
        for (index, call) in self.calls.iter().enumerate() {
            crate::operation::check()?;
            while let Some(cut) = cuts.next_if(|cut| cut.call == index) {
                builder.mark_cut(cut.buffer, cut.offset)?;
            }
            if let PlannedCall::Fixed(content) = call {
                if let Some((offset, scene)) = placed_axes.remove(&index) {
                    builder.draw_placed_scene(content, scene, offset)?;
                    continue;
                }
            }
            Self::replay_call(call, &mut builder)?;
        }
        if !placed_axes.is_empty() {
            return Err(Error::Render("unresolved axis pick placement".into()));
        }
        for cut in cuts {
            builder.mark_cut(cut.buffer, cut.offset)?;
        }
        builder.end()?;
        builder.finish()
    }

    pub(crate) fn replay_open(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        Self::replay_calls(&self.calls, backend)
    }

    fn replay_calls(calls: &[PlannedCall], backend: &mut dyn Backend) -> Result<(), Error> {
        for (index, call) in calls.iter().enumerate() {
            let result = (|| {
                if index % 128 == 0 {
                    crate::operation::checkpoint()?;
                }
                crate::operation::check()?;
                Self::replay_call(call, backend)
            })();
            if let Err(error) = result {
                let cleanup = Self::cleanup_open_scopes(&calls[..index], backend);
                return backend::finish_scope(Err(error), cleanup, "prepared scene scopes");
            }
        }
        Ok(())
    }

    fn replay_call(call: &PlannedCall, backend: &mut dyn Backend) -> Result<(), Error> {
        match call {
            PlannedCall::BeginLayer(name) => backend.begin_layer(name)?,
            PlannedCall::BeginLayerWithRole(name, role) => {
                backend.begin_layer_with_role(name, *role)?;
            }
            PlannedCall::EndLayer => backend.end_layer()?,
            PlannedCall::BeginClip(region) => backend.begin_canonical_clip(*region)?,
            PlannedCall::EndClip => backend.end_clip()?,
            PlannedCall::Surface {
                bounds,
                paint,
                role,
            } => backend.draw_canonical_surface(*bounds, *paint, *role)?,
            PlannedCall::Scatter(scatter) => backend.draw_canonical_scatter(scatter)?,
            PlannedCall::ScatterWithPickOwners(scatter, owners) => {
                backend.draw_canonical_scatter_with_pick_owners(scatter, owners)?;
            }
            PlannedCall::Declaration(owner) => backend.declaration(owner.as_ref())?,
            PlannedCall::BeginPickOwner(owner) => backend.begin_pick_owner(*owner),
            PlannedCall::EndPickOwner => backend.end_pick_owner(),
            PlannedCall::Line { points, style } => backend.draw_canonical_line(points, style)?,
            PlannedCall::Polygon { points, style } => {
                backend.draw_canonical_polygon(points, style)?;
            }
            PlannedCall::LinearGradient(gradient) => backend.draw_canonical_gradient(gradient)?,
            PlannedCall::PlannedText(call) => {
                backend.draw_canonical_text(&call.canonical)?;
            }
            PlannedCall::RoundedRect(rounded) => backend.draw_canonical_rounded_rect(*rounded)?,
            PlannedCall::PlannedBracket(call) => {
                backend.draw_canonical_bracket(&call.canonical)?;
            }
            PlannedCall::Fixed(content) => backend.draw_fixed_content(content)?,
            PlannedCall::BeginNativeView(view) => backend.begin_native_view(*view)?,
            PlannedCall::Viewport(calls) => Self::replay_calls(calls, backend)?,
            PlannedCall::Semantic(_) | PlannedCall::Noop => {}
            PlannedCall::DeferredPlacement => unreachable!("deferred call in frozen plan"),
            PlannedCall::BeginCompositeGroup {
                opacity,
                blend,
                isolation,
            } => backend.begin_composite_group(*opacity, *blend, *isolation)?,
            PlannedCall::EndCompositeGroup => backend.end_composite_group()?,
            PlannedCall::BeginPathClip { contour, fill_rule } => {
                backend.begin_path_clip(contour, *fill_rule)?;
            }
            PlannedCall::VectorPath(path) => backend.draw_vector_path(path)?,
            PlannedCall::InlineImage(image) => backend.draw_inline_image(image)?,
        }
        Ok(())
    }

    fn cleanup_open_scopes(calls: &[PlannedCall], backend: &mut dyn Backend) -> Result<(), Error> {
        let mut closed_depth = 0_usize;
        for call in calls.iter().rev() {
            match call {
                PlannedCall::EndLayer | PlannedCall::EndClip | PlannedCall::EndCompositeGroup => {
                    closed_depth = closed_depth.checked_add(1).ok_or_else(|| {
                        Error::Render("prepared scene cleanup depth overflowed".into())
                    })?;
                }
                PlannedCall::BeginLayer(_)
                | PlannedCall::BeginLayerWithRole(_, _)
                | PlannedCall::BeginNativeView(_) => {
                    if closed_depth == 0 {
                        backend.end_layer()?;
                    } else {
                        closed_depth -= 1;
                    }
                }
                PlannedCall::BeginCompositeGroup { .. } => {
                    if closed_depth == 0 {
                        backend.end_composite_group()?;
                    } else {
                        closed_depth -= 1;
                    }
                }
                PlannedCall::BeginClip(_) | PlannedCall::BeginPathClip { .. } => {
                    if closed_depth == 0 {
                        backend.end_clip()?;
                    } else {
                        closed_depth -= 1;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "CanonicalVectorPath is recorded inline during draw planning"
)]
enum PlannedCall {
    Semantic(Option<Box<crate::output::accessibility::capture::Owner>>),
    BeginLayer(String),
    BeginLayerWithRole(String, LayerRole),
    EndLayer,
    BeginClip(CanonicalBox),
    EndClip,
    Surface {
        bounds: CanonicalBox,
        paint: crate::theme::Color,
        role: SurfaceRole,
    },
    Scatter(CanonicalScatter),
    ScatterWithPickOwners(CanonicalScatter, Vec<u32>),
    Declaration(Option<std::sync::Arc<crate::render::backend::Declaration>>),
    BeginPickOwner(u32),
    EndPickOwner,
    Line {
        points: Vec<CanonicalPoint>,
        style: CanonicalLineStyle,
    },
    Polygon {
        points: Vec<CanonicalPoint>,
        style: CanonicalFillStyle,
    },
    LinearGradient(CanonicalGradientFill),
    PlannedText(PlannedTextCall),
    RoundedRect(CanonicalRoundedBox),
    PlannedBracket(PlannedBracketCall),
    Fixed(crate::composition::PlacedContent),
    DeferredPlacement,
    Viewport(Vec<PlannedCall>),
    BeginNativeView(crate::composition::NativeViewport),
    Noop,
    BeginCompositeGroup {
        opacity: f64,
        blend: crate::style::BlendMode,
        isolation: crate::style::Isolation,
    },
    EndCompositeGroup,
    BeginPathClip {
        contour: crate::render::vector::FrozenPath,
        fill_rule: crate::style::FillRule,
    },
    VectorPath(crate::render::vector::CanonicalVectorPath),
    InlineImage(crate::render::vector::CanonicalInlineImage),
}

impl PlannedCall {
    fn text_clip(&self) -> Option<&crate::render::coordinates::CanonicalBox> {
        match self {
            Self::PlannedText(text) => text.canonical.0.clip.as_ref(),
            Self::PlannedBracket(bracket) => bracket.canonical.text.0.clip.as_ref(),
            _ => None,
        }
    }

    fn emit_svg<S: crate::render::svg_backend::SvgSink>(
        &self,
        serializer: &mut crate::render::svg_backend::SvgSerializer<S>,
        semantics: &mut crate::output::accessibility::capture::Plan,
    ) -> Result<(), Error> {
        match self {
            // These owners only occur inside body batches. Record their
            // positions even inside a recursively placed native viewport.
            Self::Semantic(owner) => {
                semantics.event(serializer.paint_offsets()[3], owner.as_deref())?;
            }
            Self::BeginLayer(name) => serializer.begin_layer(name)?,
            Self::BeginLayerWithRole(name, role) => {
                serializer.begin_layer_with_role(name, *role)?;
            }
            Self::EndLayer => serializer.end_layer()?,
            Self::BeginClip(region) => serializer.begin_canonical_clip(*region)?,
            Self::EndClip => serializer.end_clip()?,
            Self::Surface {
                bounds,
                paint,
                role,
            } => serializer.draw_canonical_surface(*bounds, *paint, *role)?,
            Self::Scatter(scatter) | Self::ScatterWithPickOwners(scatter, _) => {
                serializer.draw_canonical_scatter(scatter)?;
            }
            Self::Declaration(owner) => serializer.declaration(owner.as_ref())?,
            Self::BeginPickOwner(_) | Self::EndPickOwner | Self::Noop => {}
            Self::DeferredPlacement => unreachable!("deferred call in frozen plan"),
            Self::Line { points, style } => serializer.draw_canonical_line(points, style)?,
            Self::Polygon { points, style } => serializer.draw_canonical_polygon(points, style)?,
            Self::LinearGradient(gradient) => serializer.draw_canonical_gradient(gradient)?,
            Self::PlannedText(call) => {
                serializer.draw_canonical_text(&call.canonical)?;
            }
            Self::RoundedRect(rounded) => serializer.draw_canonical_rounded_rect(*rounded)?,
            Self::PlannedBracket(call) => serializer.draw_canonical_bracket(&call.canonical)?,
            Self::Fixed(content) => serializer.draw_fixed_content(content)?,
            Self::BeginNativeView(view) => serializer.begin_native_view(*view)?,
            Self::Viewport(calls) => {
                for call in calls {
                    crate::operation::check()?;
                    call.emit_svg(serializer, semantics)?;
                }
            }
            Self::BeginCompositeGroup {
                opacity,
                blend,
                isolation,
            } => serializer.begin_composite_group(*opacity, *blend, *isolation)?,
            Self::EndCompositeGroup => serializer.end_composite_group()?,
            Self::BeginPathClip { contour, fill_rule } => {
                serializer.begin_path_clip(contour, *fill_rule)?;
            }
            Self::VectorPath(path) => serializer.draw_vector_path(path)?,
            Self::InlineImage(image) => serializer.draw_inline_image(image)?,
        }
        serializer.check_buffers()
    }
}

#[derive(Debug)]
struct PlannedTextCall {
    canonical: CanonicalPlannedText,
}

#[derive(Debug)]
struct PlannedBracketCall {
    canonical: CanonicalPlannedBracket,
}

enum OpenLayoutScope {
    Rect(PixelRect),
    Call(usize),
}

fn layout_scope_kind(calls: &[PlannedCall], scope: &OpenLayoutScope) -> Result<ScopeKind, Error> {
    match scope {
        OpenLayoutScope::Rect(rect) => Ok(ScopeKind::RectClip(*rect)),
        OpenLayoutScope::Call(index) => match calls.get(*index) {
            Some(PlannedCall::BeginPathClip { contour, fill_rule }) => Ok(ScopeKind::PathClip {
                contour: contour.clone(),
                fill_rule: *fill_rule,
            }),
            Some(PlannedCall::BeginCompositeGroup {
                opacity,
                blend,
                isolation,
            }) => Ok(ScopeKind::Group {
                opacity: *opacity,
                blend: *blend,
                isolation: *isolation,
            }),
            _ => Err(Error::Render(
                "layout text scope does not reference a clip or group".into(),
            )),
        },
    }
}

pub(super) struct TextPlanningBackend<'v, 'env, 'a, 'b> {
    height: f64,
    verifier: &'v SealedTextVerifier<'env>,
    view_fonts: Option<std::sync::Arc<crate::font::canonical::FrozenFontRegistry>>,
    calls: Vec<PlannedCall>,
    layout_texts: LayoutTexts,
    layout_scopes: Vec<ScopeNode>,
    open_layout_scopes: Vec<OpenLayoutScope>,
    captured_layout_scopes: Vec<u32>,
    paint_captures: Vec<paint::PaintCapture>,
    paint_clips: std::collections::HashMap<crate::layout::PanelPath, crate::layout::Rect>,
    active_paint: Option<paint::PaintCapture>,
    final_stage: &'a mut crate::layout::kernel::FinalStage<'b>,
}

impl<'v, 'env, 'a, 'b> TextPlanningBackend<'v, 'env, 'a, 'b> {
    fn new(
        verifier: &'v SealedTextVerifier<'env>,
        final_stage: &'a mut crate::layout::kernel::FinalStage<'b>,
        height: f64,
    ) -> Self {
        Self {
            height,
            verifier,
            view_fonts: None,
            calls: Vec::new(),
            layout_texts: LayoutTexts::default(),
            layout_scopes: Vec::new(),
            open_layout_scopes: Vec::new(),
            captured_layout_scopes: Vec::new(),
            paint_captures: Vec::new(),
            paint_clips: std::collections::HashMap::new(),
            active_paint: None,
            final_stage,
        }
    }

    fn open_layout_scope(&mut self, scope: OpenLayoutScope) -> Result<(), Error> {
        crate::layout::fit::reserve_growth(
            &mut self.open_layout_scopes,
            1,
            "open layout text scopes",
        )?;
        self.open_layout_scopes.push(scope);
        Ok(())
    }

    fn close_layout_scope(&mut self) -> Result<(), Error> {
        crate::operation::check()?;
        let depth = self.open_layout_scopes.len();
        self.open_layout_scopes.pop().ok_or_else(|| {
            Error::Render("layout text scope closed without an open scope".into())
        })?;
        if self.captured_layout_scopes.len() == depth {
            self.captured_layout_scopes
                .pop()
                .ok_or_else(|| Error::Render("layout text scope chain underflowed".into()))?;
        }
        Ok(())
    }

    fn capture_layout_scopes(&mut self) -> Result<Option<u32>, Error> {
        let start = self.captured_layout_scopes.len();
        let open_len = self.open_layout_scopes.len();
        if start > open_len {
            return Err(Error::Render(
                "layout text scope chain exceeds open scopes".into(),
            ));
        }
        let suffix = open_len - start;
        if suffix > 0 {
            crate::layout::fit::reserve_growth(
                &mut self.layout_scopes,
                suffix,
                "layout text scope nodes",
            )?;
            crate::layout::fit::reserve_growth(
                &mut self.captured_layout_scopes,
                suffix,
                "layout text scope chain",
            )?;
            let mut parent = self.captured_layout_scopes.last().copied();
            for index in start..open_len {
                crate::operation::check()?;
                let kind = layout_scope_kind(&self.calls, &self.open_layout_scopes[index])?;
                let id = u32::try_from(self.layout_scopes.len())
                    .map_err(|_| Error::Render("layout text scope node count overflowed".into()))?;
                self.layout_scopes.push(ScopeNode { parent, kind });
                self.captured_layout_scopes.push(id);
                parent = Some(id);
            }
        }
        Ok(self.captured_layout_scopes.last().copied())
    }

    fn record_layout_text(
        &mut self,
        slot: LayoutTextSlot,
        selected: SelectedText,
    ) -> Result<(), Error> {
        let scope = self.capture_layout_scopes()?;
        let batch = self
            .active_paint
            .as_ref()
            .ok_or_else(|| Error::Render("layout text has no active paint owner".into()))?;
        self.layout_texts
            .record(batch.reference.owner(), slot, selected, scope)
    }

    fn capture_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<CanonicalPlannedText, Error> {
        self.verifier
            .validate_measured(plan)
            .map_err(|error| Error::from(error).with_prefix("frozen text capture"))?;
        self.reserve_call()?;
        let canonical = CanonicalPlannedText::new_with_fonts(
            placement,
            plan,
            self.height,
            Some(self.final_stage),
            self.view_fonts.clone(),
        )?;
        self.calls.push(PlannedCall::PlannedText(PlannedTextCall {
            canonical: canonical.clone(),
        }));
        Ok(canonical)
    }

    fn into_plan(
        self,
        size: crate::layout::RootSize,
        mut report: Option<crate::layout::LayoutReport>,
        retained_fonts: Option<std::sync::Arc<crate::font::canonical::FrozenFontRegistry>>,
        captured_legends: Option<std::sync::Arc<crate::decorations::legend::CapturedLegends>>,
    ) -> Result<TextReplayPlan, Error> {
        if self.active_paint.is_some() {
            return Err(Error::Render("native paint capture is not closed".into()));
        }
        if !self.open_layout_scopes.is_empty() || !self.captured_layout_scopes.is_empty() {
            return Err(Error::Render("layout text scopes are not closed".into()));
        }
        let calls = self.calls;
        let mut depth = 0_usize;
        let mut scopes = 0_usize;
        let mut text_scopes = 0_usize;
        for call in calls.iter().flat_map(PlannedCall::expanded) {
            match call {
                PlannedCall::DeferredPlacement => {
                    return Err(Error::Render("unresolved deferred placement".into()))
                }
                PlannedCall::BeginLayer(_)
                | PlannedCall::BeginNativeView(_)
                | PlannedCall::BeginLayerWithRole(_, _)
                | PlannedCall::BeginCompositeGroup { .. }
                | PlannedCall::BeginClip(_)
                | PlannedCall::BeginPathClip { .. } => {
                    depth = depth.checked_add(1).ok_or_else(|| {
                        Error::Render("prepared scene scope count overflow".into())
                    })?;
                    scopes = scopes.max(depth);
                }
                PlannedCall::EndLayer | PlannedCall::EndClip | PlannedCall::EndCompositeGroup => {
                    depth = depth.checked_sub(1).ok_or_else(|| {
                        Error::Render("prepared scene scope closes without opening".into())
                    })?;
                }
                // SVG opens and closes this clip inside one text call. It
                // affects peak storage but never the next call's depth.
                _ if call.text_clip().is_some() => {
                    text_scopes = text_scopes.max(depth.checked_add(1).ok_or_else(|| {
                        Error::Render("prepared text scope count overflow".into())
                    })?);
                }
                _ => {}
            }
        }
        if depth != 0 {
            return Err(Error::Render("prepared scene has unclosed scopes".into()));
        }
        let fonts = match retained_fonts {
            Some(fonts) => fonts,
            None => self.verifier.retain_fonts().map_err(Error::from)?,
        };
        let mut semantics = crate::output::accessibility::capture::Plan::default();
        let mut pick_cuts = Vec::new();
        let picking = self.final_stage.capture_picking;
        let svg = crate::render::svg_backend::SvgStorage::prepare(
            size,
            fonts,
            crate::render::svg_backend::SvgStorageRequirements {
                scopes: scopes.max(text_scopes),
            },
            self.final_stage,
            |serializer| {
                let batches = paint::emit(
                    &calls,
                    &self.paint_captures,
                    serializer,
                    report.as_ref().map(crate::layout::LayoutReport::viewport),
                    picking.then_some(&mut pick_cuts),
                    &mut semantics,
                )?;
                if let Some(report) = &mut report {
                    report.accept_paint(batches, &self.paint_clips)?;
                }
                Ok(())
            },
        )?;
        let mut null = NullBackend {
            recorder: ValidationRecorder::default(),
        };
        crate::render::svg_backend::reserve_storage(
            self.final_stage,
            &mut null.recorder.scopes,
            scopes,
            "final Null scopes",
        )?;
        null.recorder.fixed = true;
        let mut layout_texts = self.layout_texts;
        layout_texts.set_scopes(self.layout_scopes.into());
        Ok(TextReplayPlan {
            semantics,
            pick_cuts,
            layout_texts: std::sync::Arc::new(layout_texts),
            calls,
            storage: RefCell::new(PreparedReplayStorage {
                svg: Some(svg),
                null: Some(null),
            }),
            layout_report: report,
            color_scales: None,
            captured_legends,
        })
    }

    fn copy_slice<T: Copy>(&mut self, source: &[T], payload: &str) -> Result<Vec<T>, Error> {
        let mut values = Vec::new();
        self.final_stage
            .reserve_capture(&mut values, source.len(), payload)?;
        values.extend_from_slice(source);
        Ok(values)
    }

    fn copy_string(&mut self, source: &str, payload: &str) -> Result<String, Error> {
        String::from_utf8(self.copy_slice(source.as_bytes(), payload)?)
            .map_err(|error| Error::Render(format!("{payload}: {error}").into()))
    }

    fn deferred_call(&mut self, token: usize) -> Result<&mut PlannedCall, Error> {
        self.calls
            .get_mut(token)
            .filter(|call| matches!(call, PlannedCall::DeferredPlacement))
            .ok_or_else(|| Error::Render("invalid deferred placement token".into()))
    }

    fn reserve_call(&mut self) -> Result<(), Error> {
        // Admit and reserve the command before copying payloads or shaping raw text.

        if self.calls.len().is_multiple_of(128) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        self.final_stage
            .reserve_capture(&mut self.calls, 1, "prepared scene calls")
    }
}

pub(crate) fn capture_calls(
    size: crate::layout::RootSize,
    verifier: &SealedTextVerifier<'_>,
    final_stage: &mut crate::layout::kernel::FinalStage<'_>,
    retained_fonts: Option<std::sync::Arc<crate::font::canonical::FrozenFontRegistry>>,
    layout_texts: LayoutTexts,
    captured_legends: Option<std::sync::Arc<crate::decorations::legend::CapturedLegends>>,
    draw: impl FnOnce(&mut dyn Backend) -> Result<Option<crate::layout::LayoutReport>, Error>,
) -> Result<TextReplayPlan, Error> {
    let (_, height) = size
        .layout_dimensions()
        .map_err(|_| Error::Render("prepared scene dimensions must be positive".into()))?;
    let mut backend = TextPlanningBackend::new(verifier, final_stage, height);
    backend.layout_texts = layout_texts;
    let report = draw(&mut backend)?;
    backend.into_plan(size, report, retained_fonts, captured_legends)
}

impl Backend for TextPlanningBackend<'_, '_, '_, '_> {
    fn semantic_owner(
        &mut self,
        owner: Option<crate::output::accessibility::capture::Owner>,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::Semantic(owner.map(Box::new)));
        Ok(())
    }

    fn draw_fixed_content(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        content.prepare()?;
        self.calls.push(PlannedCall::Fixed(content.clone()));
        Ok(())
    }
    fn draw_fixed_content_math(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        let content = content.shifted_y(self.height)?;
        self.draw_fixed_content(&content)
    }
    fn defer_placement(&mut self) -> Result<usize, Error> {
        self.reserve_call()?;
        // Calls are append-only: the token stays valid while later owners draw.
        let token = self.calls.len();
        self.calls.push(PlannedCall::DeferredPlacement);
        Ok(token)
    }
    fn complete_fixed_content(
        &mut self,
        token: usize,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        content.prepare()?;
        *self.deferred_call(token)? = PlannedCall::Fixed(content.clone());
        Ok(())
    }
    fn complete_view(
        &mut self,
        token: usize,
        view: crate::composition::NativeViewport,
        verifier: Option<&SealedTextVerifier<'_>>,
        paint: &mut dyn FnMut(&mut dyn Backend) -> Result<(), Error>,
    ) -> Result<crate::composition::ClippedView, Error> {
        self.capture_view(token, view, verifier, paint)
    }

    fn cancel_placement(&mut self, token: usize) -> Result<(), Error> {
        *self.deferred_call(token)? = PlannedCall::Noop;
        Ok(())
    }
    fn draw_legend_ops_math(
        &mut self,
        ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<(), Error> {
        let shifted =
            crate::orchestrator::elements_draw::translate_legend_draw_ops(ops, 0.0, self.height)?;
        crate::orchestrator::elements_draw::replay_draw_ops(&shifted, self)
    }
    fn begin_composite_group(
        &mut self,
        opacity: f64,
        blend: crate::style::BlendMode,
        isolation: crate::style::Isolation,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        let call_index = self.calls.len();
        self.calls.push(PlannedCall::BeginCompositeGroup {
            opacity,
            blend,
            isolation,
        });
        self.open_layout_scope(OpenLayoutScope::Call(call_index))
    }
    fn end_composite_group(&mut self) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::EndCompositeGroup);
        self.close_layout_scope()
    }
    fn begin_path_clip(
        &mut self,
        contour: &crate::render::vector::FrozenPath,
        fill_rule: crate::style::FillRule,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        let contour = contour.clone();
        let call_index = self.calls.len();
        self.calls
            .push(PlannedCall::BeginPathClip { contour, fill_rule });
        self.open_layout_scope(OpenLayoutScope::Call(call_index))
    }
    fn draw_vector_path(
        &mut self,
        path: &crate::render::vector::CanonicalVectorPath,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::VectorPath(path.clone()));
        Ok(())
    }
    fn canvas_height(&self) -> Option<f64> {
        Some(self.height)
    }
    fn draw_inline_image(
        &mut self,
        image: &crate::render::vector::CanonicalInlineImage,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::InlineImage(image.clone()));
        Ok(())
    }
    fn register_paint_clip(
        &mut self,
        owner: &crate::layout::PanelPath,
        clip: PixelRect,
    ) -> Result<(), Error> {
        let canonical =
            CanonicalBox::from_bottom_up(backend::validate_clip_region(clip)?, self.height)?;
        let rect = crate::layout::Rect::from_canonical(canonical)?;
        // A nested Canvas mounted as a free panel has both wrappers.
        if let Some(prior) = self.paint_clips.get_mut(owner) {
            *prior = prior
                .intersection(rect)
                .ok_or_else(|| Error::Render("inconsistent paint mount clips".into()))?;
        } else {
            self.paint_clips.try_reserve(1).map_err(|error| {
                Error::Render(format!("paint clip reservation: {error}").into())
            })?;
            self.paint_clips.insert(owner.try_clone()?, rect);
        }
        Ok(())
    }

    fn begin_paint_batch(&mut self, reference: &crate::layout::PaintBatchRef) -> Result<(), Error> {
        if self.active_paint.is_some() {
            return Err(Error::Render("native paint batches cannot overlap".into()));
        }
        self.active_paint = Some(paint::PaintCapture {
            reference: reference.clone(),
            start: self.calls.len(),
            end: self.calls.len(),
        });
        Ok(())
    }

    fn end_paint_batch(&mut self) -> Result<(), Error> {
        let mut capture = self
            .active_paint
            .take()
            .ok_or_else(|| Error::Render("no active native paint batch".into()))?;
        capture.end = self.calls.len();
        self.final_stage
            .reserve_capture(&mut self.paint_captures, 1, "native paint batches")?;
        self.paint_captures.push(capture);
        Ok(())
    }
    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(Error::Render(
                "prepared scene dimensions must be positive".into(),
            ));
        }
        Ok(())
    }

    fn begin_layer(&mut self, name: &str) -> Result<(), Error> {
        self.reserve_call()?;
        let name = self.copy_string(name, "prepared layer name")?;
        self.calls.push(PlannedCall::BeginLayer(name));
        Ok(())
    }

    fn begin_layer_with_role(&mut self, name: &str, role: LayerRole) -> Result<(), Error> {
        if matches!(self.calls.first(), Some(PlannedCall::BeginNativeView(_))) {
            return self.begin_layer(name);
        }
        self.reserve_call()?;
        let name = self.copy_string(name, "prepared layer name")?;
        self.calls.push(PlannedCall::BeginLayerWithRole(name, role));
        Ok(())
    }

    fn end_layer(&mut self) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::EndLayer);
        Ok(())
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error> {
        self.reserve_call()?;
        let canonical =
            CanonicalBox::from_bottom_up(backend::validate_clip_region(region)?, self.height)?;
        self.calls.push(PlannedCall::BeginClip(canonical));
        self.open_layout_scope(OpenLayoutScope::Rect(region))
    }

    fn end_clip(&mut self) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::EndClip);
        self.close_layout_scope()
    }

    fn draw_surface(
        &mut self,
        bounds: PixelRect,
        paint: crate::theme::Color,
        role: SurfaceRole,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        // A nested root's paper and grid must stay inside its own viewport,
        // never in the enclosing Canvas's page-wide background buffers.
        let role = if matches!(self.calls.first(), Some(PlannedCall::BeginNativeView(_))) {
            SurfaceRole::InlinePanel
        } else {
            role
        };
        self.calls.push(PlannedCall::Surface {
            bounds: CanonicalBox::from_bottom_up(
                backend::validate_surface_bounds(bounds)?,
                self.height,
            )?,
            paint,
            role,
        });
        Ok(())
    }

    fn declaration(
        &mut self,
        owner: Option<&std::sync::Arc<crate::render::backend::Declaration>>,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        self.calls.push(PlannedCall::Declaration(owner.cloned()));
        Ok(())
    }

    fn begin_pick_owner(&mut self, owner: u32) {
        if self.reserve_call().is_ok() {
            self.calls.push(PlannedCall::BeginPickOwner(owner));
        }
    }

    fn end_pick_owner(&mut self) {
        if self.reserve_call().is_ok() {
            self.calls.push(PlannedCall::EndPickOwner);
        }
    }

    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<(), Error> {
        self.reserve_call()?;
        let scatter = CanonicalScatter::new(points, style, self.height, Some(self.final_stage))?;
        self.calls.push(PlannedCall::Scatter(scatter));
        Ok(())
    }

    fn draw_scatter_with_pick_owners(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        owners: &[u32],
    ) -> Result<(), Error> {
        self.reserve_call()?;
        let scatter = CanonicalScatter::new(points, style, self.height, Some(self.final_stage))?;
        let mut owned = Vec::new();
        self.final_stage
            .reserve_capture(&mut owned, owners.len(), "scatter pick owners")?;
        owned.extend_from_slice(owners);
        self.calls
            .push(PlannedCall::ScatterWithPickOwners(scatter, owned));
        Ok(())
    }

    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error> {
        self.reserve_call()?;
        if points.len() < 2 {
            return Ok(());
        }
        let points = primitives::path(points, PathKind::Line, self.height, Some(self.final_stage))?;
        self.calls.push(PlannedCall::Line {
            points,
            style: CanonicalLineStyle::new(style)?,
        });
        Ok(())
    }

    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<(), Error> {
        self.reserve_call()?;
        if points.len() < 3 {
            return Ok(());
        }
        let points = primitives::path(
            points,
            PathKind::Polygon,
            self.height,
            Some(self.final_stage),
        )?;
        self.calls.push(PlannedCall::Polygon {
            points,
            style: CanonicalFillStyle::new(style)?,
        });
        Ok(())
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<(), Error> {
        self.reserve_call()?;
        let gradient = CanonicalGradientFill::new(
            bounds,
            start,
            end,
            stops,
            self.height,
            Some(self.final_stage),
        )?;
        self.calls.push(PlannedCall::LinearGradient(gradient));
        Ok(())
    }

    fn draw_text(&mut self, position: Point2D, text: &str, style: &TextStyle) -> Result<(), Error> {
        let _ = (position, text, style);
        Err(Error::Render(
            "scene capture requires preplanned text".into(),
        ))
    }

    fn draw_layout_text(
        &mut self,
        slot: LayoutTextSlot,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        let selected = if plan.lines.is_empty() {
            SelectedText::Hidden(plan.style.font_size)
        } else {
            SelectedText::Placed(self.capture_text(placement, plan)?)
        };
        self.record_layout_text(slot, selected)
    }

    fn hidden_layout_text(&mut self, slot: LayoutTextSlot, size: f64) -> Result<(), Error> {
        self.record_layout_text(slot, SelectedText::Hidden(size))
    }

    fn draw_element_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        capture: &crate::text::target::TextCapture,
        annotation: Option<usize>,
    ) -> Result<(), Error> {
        let command = self.capture_text(placement, plan)?;
        if let Some(index) = annotation {
            self.record_layout_text(
                LayoutTextSlot::PanelAnnotation(index),
                SelectedText::Placed(command.clone()),
            )?;
        }
        capture
            .set(command)
            .map_err(|_| Error::Render("duplicate native text capture".into()))
    }

    fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.capture_text(placement, plan).map(drop)
    }

    fn draw_frozen_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        fonts: &std::sync::Arc<crate::font::canonical::FrozenFontRegistry>,
    ) -> Result<(), Error> {
        fonts
            .validate_frozen_plan(plan)
            .map_err(|error| Error::from(error).with_prefix("frozen text capture"))?;
        self.reserve_call()?;
        let canonical = CanonicalPlannedText::new_with_fonts(
            placement,
            plan,
            self.height,
            Some(self.final_stage),
            Some(std::sync::Arc::clone(fonts)),
        )?;
        self.calls
            .push(PlannedCall::PlannedText(PlannedTextCall { canonical }));
        Ok(())
    }

    fn draw_rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
        style: &FillStyle,
    ) -> Result<(), Error> {
        self.reserve_call()?;
        let rounded = backend::validate_rounded_rect(x, y, width, height, radius)?;
        backend::validate_fill_style(style)?;
        let rounded = CanonicalRoundedBox::from_bottom_up(rounded, style, self.height)?;
        self.calls.push(PlannedCall::RoundedRect(rounded));
        Ok(())
    }

    fn draw_bracket(
        &mut self,
        bracket: &SignificanceBracket,
        style: &BracketStyle,
    ) -> Result<(), Error> {
        let _ = (bracket, style);
        Err(Error::Render(
            "scene capture requires a preplanned bracket label".into(),
        ))
    }

    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<(), Error> {
        let plan = &call.label.plan;
        // A hidden label has no admitted font pair. Its bracket path
        // still needs the ordinary geometry and style validation below.
        if !plan.lines.is_empty() {
            self.verifier
                .validate_measured(plan)
                .map_err(|error| Error::from(error).with_prefix("frozen bracket capture"))?;
        }
        self.reserve_call()?;
        let canonical = CanonicalPlannedBracket::new(call, self.height, Some(self.final_stage))?;
        if let Some(slot) = call.capture {
            slot.set(canonical.text.clone())
                .map_err(|_| Error::Render("duplicate bracket text capture".into()))?;
        }
        self.calls
            .push(PlannedCall::PlannedBracket(PlannedBracketCall {
                canonical,
            }));
        Ok(())
    }

    fn end(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct NullBackend {
    recorder: ValidationRecorder,
}

#[derive(Default)]
struct ValidationRecorder {
    height: f64,
    state: NullCanvasState,
    scopes: Vec<NullScope>,
    fixed: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum NullCanvasState {
    #[default]
    Fresh,
    Open,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NullScope {
    Layer,
    Clip,
}

impl ValidationRecorder {
    fn push_scope(&mut self, scope: NullScope) -> Result<(), Error> {
        if self.scopes.len() == self.scopes.capacity() {
            if self.fixed {
                return Err(Error::Render("Null exceeded reserved scopes".into()));
            }
            self.scopes.try_reserve(1).map_err(|error| {
                Error::Render(format!("Null scope reservation: {error}").into())
            })?;
        }
        self.scopes.push(scope);
        Ok(())
    }
    fn ensure_open(&self, operation: &str) -> Result<(), Error> {
        if self.state == NullCanvasState::Open {
            Ok(())
        } else {
            Err(Error::Render(
                format!("null backend {operation} called outside begin/end").into(),
            ))
        }
    }
}

pub(crate) fn validate_text_replay_plan(
    width: f64,
    height: f64,
    plan: &TextReplayPlan,
    scope: &str,
) -> Result<(), Error> {
    let mut backend = plan
        .storage
        .try_borrow_mut()
        .map_err(|_| Error::Render("prepared scene storage is already borrowed".into()))?
        .null
        .take()
        .ok_or_else(|| Error::Render("prepared scene was already validated".into()))?;
    let result = backend.begin(width, height).and_then(|()| {
        let result = plan.replay_open(&mut backend);
        backend::finish_scope(result, backend.end(), scope)
    });
    if result.is_err() {
        plan.storage.borrow_mut().null = Some(backend);
    }
    result
}

impl Backend for ValidationRecorder {
    fn draw_fixed_content(
        &mut self,
        _content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.ensure_open("draw_fixed_content")
    }
    fn draw_fixed_content_math(
        &mut self,
        _content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.ensure_open("draw_fixed_content")
    }
    fn draw_legend_ops_math(
        &mut self,
        _ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<(), Error> {
        self.ensure_open("draw_legend_ops_math")
    }
    fn begin_composite_group(
        &mut self,
        _opacity: f64,
        _blend: crate::style::BlendMode,
        _isolation: crate::style::Isolation,
    ) -> Result<(), Error> {
        self.ensure_open("begin_composite_group")?;
        self.push_scope(NullScope::Layer)
    }
    fn end_composite_group(&mut self) -> Result<(), Error> {
        self.end_layer()
    }
    fn begin_path_clip(
        &mut self,
        _contour: &crate::render::vector::FrozenPath,
        _fill_rule: crate::style::FillRule,
    ) -> Result<(), Error> {
        self.ensure_open("begin_path_clip")?;
        self.push_scope(NullScope::Clip)
    }
    fn draw_vector_path(
        &mut self,
        _path: &crate::render::vector::CanonicalVectorPath,
    ) -> Result<(), Error> {
        self.ensure_open("draw_vector_path")
    }
    fn canvas_height(&self) -> Option<f64> {
        Some(self.height)
    }
    fn draw_inline_image(
        &mut self,
        _image: &crate::render::vector::CanonicalInlineImage,
    ) -> Result<(), Error> {
        self.ensure_open("draw_inline_image")
    }
    fn draw_canonical_text(&mut self, _text: &CanonicalPlannedText) -> Result<(), Error> {
        self.ensure_open("draw_planned_text")
    }
    fn draw_canonical_bracket(&mut self, _bracket: &CanonicalPlannedBracket) -> Result<(), Error> {
        self.ensure_open("draw_planned_bracket")
    }
    fn draw_canonical_scatter(&mut self, _scatter: &CanonicalScatter) -> Result<(), Error> {
        self.ensure_open("draw_scatter")
    }
    fn draw_canonical_line(
        &mut self,
        _points: &[CanonicalPoint],
        _style: &CanonicalLineStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_line")
    }
    fn draw_canonical_polygon(
        &mut self,
        _points: &[CanonicalPoint],
        _style: &CanonicalFillStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_polygon")
    }
    fn draw_canonical_gradient(&mut self, _gradient: &CanonicalGradientFill) -> Result<(), Error> {
        self.ensure_open("draw_linear_gradient")
    }
    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
        if self.state == NullCanvasState::Open {
            return Err(Error::Render(
                "null backend begin called while a canvas is already open".into(),
            ));
        }
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(Error::Render(
                "null backend canvas dimensions must be positive".into(),
            ));
        }
        self.scopes.clear();
        self.height = height;
        self.state = NullCanvasState::Open;
        Ok(())
    }

    fn begin_layer(&mut self, _name: &str) -> Result<(), Error> {
        self.ensure_open("begin_layer")?;
        self.push_scope(NullScope::Layer)?;
        Ok(())
    }

    fn end_layer(&mut self) -> Result<(), Error> {
        self.ensure_open("end_layer")?;
        match self.scopes.last() {
            Some(NullScope::Layer) => {
                self.scopes.pop();
                Ok(())
            }
            Some(NullScope::Clip) => Err(Error::Render(
                "null backend end_layer called while a clip scope is active".into(),
            )),
            None => Err(Error::Render(
                "null backend end_layer called without a matching begin_layer".into(),
            )),
        }
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error> {
        self.ensure_open("begin_clip")?;
        let region =
            CanonicalBox::from_bottom_up(backend::validate_clip_region(region)?, self.height)?;
        self.begin_canonical_clip(region)
    }

    fn begin_canonical_clip(&mut self, _region: CanonicalBox) -> Result<(), Error> {
        self.ensure_open("begin_clip")?;
        self.push_scope(NullScope::Clip)?;
        Ok(())
    }

    fn end_clip(&mut self) -> Result<(), Error> {
        self.ensure_open("end_clip")?;
        match self.scopes.last() {
            Some(NullScope::Clip) => {
                self.scopes.pop();
                Ok(())
            }
            Some(NullScope::Layer) => Err(Error::Render(
                "null backend end_clip called while a layer scope is active".into(),
            )),
            None => Err(Error::Render(
                "null backend end_clip called without a matching begin_clip".into(),
            )),
        }
    }

    fn draw_surface(
        &mut self,
        bounds: PixelRect,
        _paint: crate::theme::Color,
        _role: SurfaceRole,
    ) -> Result<(), Error> {
        self.ensure_open("draw_surface")?;
        CanonicalBox::from_bottom_up(backend::validate_surface_bounds(bounds)?, self.height)?;
        Ok(())
    }

    fn draw_canonical_surface(
        &mut self,
        _bounds: CanonicalBox,
        _paint: crate::theme::Color,
        _role: SurfaceRole,
    ) -> Result<(), Error> {
        self.ensure_open("draw_surface")
    }

    fn draw_canonical_rounded_rect(&mut self, _rounded: CanonicalRoundedBox) -> Result<(), Error> {
        self.ensure_open("draw_rounded_rect")
    }

    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<(), Error> {
        self.ensure_open("draw_scatter")?;
        CanonicalScatter::new(points, style, self.height, None)?;
        Ok(())
    }

    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error> {
        self.ensure_open("draw_line")?;
        if points.len() < 2 {
            return Ok(());
        }
        primitives::path(points, PathKind::Line, self.height, None)?;
        CanonicalLineStyle::new(style)?;
        Ok(())
    }

    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<(), Error> {
        self.ensure_open("draw_polygon")?;
        if points.len() < 3 {
            return Ok(());
        }
        primitives::path(points, PathKind::Polygon, self.height, None)?;
        CanonicalFillStyle::new(style)?;
        Ok(())
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<(), Error> {
        self.ensure_open("draw_linear_gradient")?;
        CanonicalGradientFill::new(bounds, start, end, stops, self.height, None)?;
        Ok(())
    }

    fn draw_text(
        &mut self,
        position: Point2D,
        _text: &str,
        style: &TextStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_text")?;
        backend::validate_text(position, style)?;
        Ok(())
    }

    fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.ensure_open("draw_planned_text")?;
        CanonicalPlannedText::new(placement, plan, self.height, None)?;
        Ok(())
    }

    fn draw_frozen_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        fonts: &std::sync::Arc<crate::font::canonical::FrozenFontRegistry>,
    ) -> Result<(), Error> {
        self.ensure_open("draw_frozen_text")?;
        fonts
            .validate_frozen_plan(plan)
            .map_err(|error| Error::from(error).with_prefix("frozen text capture"))?;
        CanonicalPlannedText::new_with_fonts(
            placement,
            plan,
            self.height,
            None,
            Some(std::sync::Arc::clone(fonts)),
        )?;
        Ok(())
    }

    fn draw_rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
        style: &FillStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_rounded_rect")?;
        let rounded = backend::validate_rounded_rect(x, y, width, height, radius)?;
        backend::validate_fill_style(style)?;
        CanonicalRoundedBox::from_bottom_up(rounded, style, self.height)?;
        Ok(())
    }

    fn draw_bracket(
        &mut self,
        bracket: &SignificanceBracket,
        style: &BracketStyle,
    ) -> Result<(), Error> {
        self.ensure_open("draw_bracket")?;
        backend::validate_bracket(bracket, style)?;
        Ok(())
    }

    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<(), Error> {
        self.ensure_open("draw_planned_bracket")?;
        CanonicalPlannedBracket::new(call, self.height, None)?;
        Ok(())
    }

    fn end(&mut self) -> Result<(), Error> {
        self.ensure_open("end")?;
        if !self.scopes.is_empty() {
            return Err(Error::Render(
                format!(
                    "null backend ended with {} unclosed layer/clip scopes",
                    self.scopes.len()
                )
                .into(),
            ));
        }
        self.state = NullCanvasState::Closed;
        Ok(())
    }
}

macro_rules! null_backend_methods {
    ($(fn $name:ident($($arg:ident: $ty:ty),*);)*) => {
        impl Backend for NullBackend {
            fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
                self.recorder.begin(width, height)
            }
            fn end(&mut self) -> Result<(), Error> {
                self.recorder.end()
            }
            $(fn $name(&mut self, $($arg: $ty),*) -> Result<(), Error> {
                self.recorder.$name($($arg),*)
            })*
        }
    };
}

null_backend_methods! {
    fn draw_fixed_content(content: &crate::composition::PlacedContent);
    fn draw_fixed_content_math(content: &crate::composition::PlacedContent);
    fn draw_legend_ops_math(ops: &[crate::orchestrator::elements_draw::DrawOp]);
    fn begin_composite_group(opacity: f64, blend: crate::style::BlendMode, isolation: crate::style::Isolation);
    fn end_composite_group();
    fn begin_path_clip(contour: &crate::render::vector::FrozenPath, fill_rule: crate::style::FillRule);
    fn draw_vector_path(path: &crate::render::vector::CanonicalVectorPath);
    fn draw_inline_image(image: &crate::render::vector::CanonicalInlineImage);
    fn draw_canonical_text(text: &CanonicalPlannedText);
    fn draw_canonical_bracket(bracket: &CanonicalPlannedBracket);
    fn draw_canonical_scatter(scatter: &CanonicalScatter);
    fn draw_canonical_line(points: &[CanonicalPoint], style: &CanonicalLineStyle);
    fn draw_canonical_polygon(points: &[CanonicalPoint], style: &CanonicalFillStyle);
    fn draw_canonical_gradient(gradient: &CanonicalGradientFill);
    fn begin_canonical_clip(region: CanonicalBox);
    fn draw_canonical_surface(bounds: CanonicalBox, paint: crate::theme::Color, role: SurfaceRole);
    fn draw_canonical_rounded_rect(rounded: CanonicalRoundedBox);
    fn begin_layer(name: &str);
    fn begin_layer_with_role(name: &str, role: LayerRole);
    fn end_layer();
    fn begin_clip(region: PixelRect);
    fn end_clip();
    fn draw_surface(bounds: PixelRect, paint: crate::theme::Color, role: SurfaceRole);
    fn draw_scatter(points: &[Point2D], style: &PointStyle);
    fn draw_line(points: &[Point2D], style: &LineStyle);
    fn draw_polygon(points: &[Point2D], style: &FillStyle);
    fn draw_linear_gradient(bounds: PixelRect, start: Point2D, end: Point2D, stops: &[GradientStop]);
    fn draw_text(position: Point2D, text: &str, style: &TextStyle);
    fn draw_planned_text(placement: PlannedTextPlacement, plan: &ResolvedTextPlan);
    fn draw_frozen_text(placement: PlannedTextPlacement, plan: &ResolvedTextPlan, fonts: &std::sync::Arc<crate::font::canonical::FrozenFontRegistry>);
    fn draw_rounded_rect(x: f64, y: f64, width: f64, height: f64, radius: f64, style: &FillStyle);
    fn draw_bracket(bracket: &SignificanceBracket, style: &BracketStyle);
    fn draw_planned_bracket(call: PlannedSignificanceCall<'_>);
}
