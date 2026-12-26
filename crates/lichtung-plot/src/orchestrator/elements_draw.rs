#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "2D coordinate rendering unpacks concise endpoint and channel bindings"
)]
//! Preparation, pass-major `PathEffect` execution, nonlinear subdivision,
//! arrowhead generation, and canonical vector emission for authored `Layer`
//! and `Element` declarations (`01` / `03` / `03a` / `04` / `27bk` / `27cb`).

pub(crate) mod empty_notes;
mod guide;
mod measurements;
mod paint_mapping;
pub(crate) mod panel_annotation;
mod path_text;
mod placement;
mod scale_bar;
pub(crate) use placement::{
    validate_live_placement_axes, PanelCapture, StandaloneInput, StandaloneOutput,
};
mod bracket;
mod crossbar;
mod polyline;
mod record;
mod ribbon;
mod standalone;
pub(crate) use polyline::Partitions as NativePartitions;
mod text;
pub(crate) use text::{capture_empty_local_tree, component_baseline};

use std::sync::Arc;

use super::scientific_overlay::{measure_scientific_layer, MeasuredScientificDraw};
use crate::builder::PlotDescription;
use crate::coordinates::space::{secondary::SecondaryProjection, FrameContext};
use crate::coordinates::{Affine2D, AxisRef, DataClip, Transform2D};
use crate::data::{AxisValues, RawKey};
use crate::elements::drawn::{measure_op_bounds, OpBounds};
use crate::elements::ops::{
    authored_declarations, authored_row_group_key, grouped_indices, path_text as label_ops,
};
use crate::elements::path::{ArcEnd, Path2D};
use crate::elements::scene::{
    resolve_asset_dimensions, AuthoredLayer, CustomElementContext, CustomElementScope, Element,
    ElementKind,
};
use crate::elements::{primary_emit::LineGaps, ElementMount, ElementScope, LayerSlot};
use crate::font::canonical::FrozenFontRegistry;
use crate::input::axis_value_present;
use crate::layout::{fit, Anchor, PixelRect, Projection};
use crate::render::backend::{Backend, PlacedText, PlannedTextPlacement, Point2D, TextAnchor};
use crate::render::geometry::GeometrySnapshot;
use crate::render::vector::{
    effect, CanonicalInlineImage, CanonicalSvgPaint, CanonicalSvgStroke, CanonicalVectorPath,
    GapStroke,
};
use crate::scales::ColorChannel;
use crate::style::{
    ArrowEnds, ArrowHead, ArrowStyle, BlendMode, FillRule, Isolation, LineCap, LineJoin, Paint,
    PaintSpace, PathEffect, PointShape, Stroke, StrokeSpace, StyleOverride, TileSource,
};
use crate::text::TextRequestContext;
use crate::theme::{CategoryColors, ResolvedTheme};
use crate::{Color, Error, Result};
use std::rc::Rc;

/// One recorded draw operation emitted by an authored layer or element.
#[derive(Debug, Clone)]
#[allow(
    clippy::large_enum_variant,
    reason = "CanonicalVectorPath is stored inline during snapshot playback"
)]
pub(crate) enum DrawOp {
    BeginRectClip(PixelRect),
    BeginPathClip {
        contour: crate::render::vector::FrozenPath,
        fill_rule: FillRule,
    },
    EndClip,
    BeginGroup {
        opacity: f64,
        blend: BlendMode,
        isolation: Isolation,
    },
    EndGroup,
    Path(CanonicalVectorPath),
    Image(CanonicalInlineImage),
    Frozen(Arc<crate::composition::PlacedContent>),
    Text {
        placed: PlacedText,
        capture: Option<Arc<crate::text::target::TextCapture>>,
        /// Source-owned sealed font registry when carried by a frozen [`DrawnElement`];
        /// `None` while captured during its originating operation prior to sealing.
        fonts: Option<Arc<FrozenFontRegistry>>,
    },
    Declaration(Option<Arc<crate::render::backend::Declaration>>),
    /// Transient pick-owner scope spliced only during `render_for_picking()`.
    BeginPickOwner(u32),
    /// Closes [`DrawOp::BeginPickOwner`].
    EndPickOwner,
}

/// One measured added layer item replayed inside [`AuthoredElementsSnapshot`] in exact
/// interleaved `layer_draw_order`.
#[derive(Debug, Clone)]
pub(crate) enum MeasuredAddedOp {
    Authored(Vec<DrawOp>),
    Scientific(Arc<MeasuredScientificDraw>, Option<LineGaps>),
    PanelNote(usize),
}

impl MeasuredAddedOp {
    pub(crate) fn is_note(&self) -> bool {
        matches!(self, Self::PanelNote(_))
    }
}

/// Frozen authored and native scientific attached-layer content ready for deterministic replay
/// (`01`–`04` / `B04`), partitioned around `LayerSlot::Primary` according to `layer_draw_order` (`02`).
#[derive(Debug, Clone)]
pub(crate) struct AuthoredElementsSnapshot {
    pub(crate) primary_gaps: Option<LineGaps>,
    pub(crate) before_primary: Vec<MeasuredAddedOp>,
    pub(crate) after_primary: Vec<MeasuredAddedOp>,
}

impl AuthoredElementsSnapshot {
    /// Measure and freeze all attached authored layers on `source` in current `layer_draw_order`.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "collects projection, figure frame, theme, text shaper, picking context, and geometry tracker"
    )]
    pub(crate) fn measure(
        notes: &mut panel_annotation::Batch,
        source: &PlotDescription,
        host_context: Option<&crate::spec::PlotMeasureContext<'_, '_>>,
        projection: &Projection,
        primary_line: Option<&crate::plots::line::LinePayload>,
        root_size: (f64, f64),
        theme: &ResolvedTheme,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        facet_cell: Option<&crate::layout::FacetCell>,
        operation: Option<&crate::font::canonical::OperationContext>,
        pick_ref: Option<ElementScope<'_>>,
        shared_secondary: &std::collections::HashMap<
            AxisRef,
            crate::orchestrator::assignment::SharedSecondaryRange,
        >,
        host_categories: [Option<&crate::coordinates::space::HostCategoryMap>; 2],
        host_temporal: [Option<&crate::coordinates::time::PreparedTemporalAxis>; 2],
        geometry: &mut GeometrySnapshot,
    ) -> std::result::Result<Option<Self>, fit::PlanError> {
        let added = source.added_layers_spec();
        // A marginal plot owns a single note on its joint chart. The linked
        // strips have separate projections for their own authored layers.
        let marginal =
            source.kind() == crate::plots::PlotKind::Marginal && source.has_panel_annotations();
        let joint = marginal
            && pick_ref.is_some_and(|ctx| {
                matches!(
                    ctx.active_panel.steps().last(),
                    Some(crate::layout::PanelStep::Marginal(
                        crate::layout::MarginalRegion::Joint
                    ))
                )
            });
        if let (Some(op), Some(ctx)) = (operation, pick_ref) {
            if let Ok(mut guard) = op.drawn_collector.lock() {
                guard.reset_panel_authored(ctx.active_panel);
                if joint {
                    guard.reset_panel_authored(ctx.declaring_panel);
                }
            }
            if let Some(pick_arc) = &op.pick_collector {
                if let Ok(mut guard) = pick_arc.lock() {
                    guard.reset_panel_authored(ctx.active_panel);
                    if joint {
                        guard.reset_panel_authored(ctx.declaring_panel);
                    }
                }
            }
        }
        if added.is_empty() {
            return Ok(None);
        }
        let default_panel_path = crate::layout::PanelPath::root();
        let ctx = pick_ref.unwrap_or(ElementScope {
            root: &source.identity,
            ancestors: &crate::elements::AncestorChain::EMPTY,
            placement: &source.identity,
            declaring_panel: &default_panel_path,
            active_panel: &default_panel_path,
        });
        let (root, ancestors, placement, declaring_panel, active_panel) = (
            ctx.root,
            ctx.ancestors,
            ctx.placement,
            ctx.declaring_panel,
            ctx.active_panel,
        );
        let resolved = std::cell::RefCell::new(std::collections::HashMap::new());
        let local_panel = active_panel.local_to(declaring_panel);
        let sec_mapper = |axis: &AxisRef, horiz: bool| -> Result<Rc<SecondaryProjection>> {
            let AxisRef::Secondary { side, index } = axis else {
                return Err(Error::Render(
                    format!("expected secondary axis, got {axis:?}").into(),
                ));
            };
            let key = (axis.clone(), horiz);
            if let Some(binding) = resolved.borrow().get(&key) {
                return Ok(Rc::clone(binding));
            }
            let base_sec = source
                .secondary_axes_spec()
                .iter()
                .filter(|s| s.side() == *side)
                .nth(*index)
                .ok_or_else(|| {
                    Error::Render(format!("missing secondary axis {side:?}[{index}]").into())
                })?;
            let sec =
                source.effective_secondary_axis(base_sec, *index, facet_cell, &local_panel)?;
            let binding = Rc::new(if let Some(tf) = sec.mapping()? {
                SecondaryProjection::Converted {
                    transform: tf.clone(),
                }
            } else {
                let opts = sec.get_options();
                let range = host_context
                    .and_then(|ctx| ctx.registered.secondary_temporal.get(axis))
                    .and_then(|t| t.display_extent().ok())
                    .or_else(|| {
                        shared_secondary
                            .get(axis)
                            .and_then(|entry| entry.independent)
                    })
                    .or(opts.window)
                    .or_else(|| {
                        host_context
                            .and_then(|ctx| ctx.registered.secondary_auto_ranges.get(axis))
                            .copied()
                    })
                    .map_or_else(
                        || {
                            let overlay_slice = host_context.map_or(&[][..], |ctx| {
                                ctx.registered.scientific_overlays.as_slice()
                            });
                            let slices = [overlay_slice];
                            crate::elements::overlay::independent_secondary_auto_bounds(
                                source,
                                *side,
                                *index,
                                &opts.scale,
                                facet_cell,
                                Some(&local_panel),
                                &slices,
                            )
                        },
                        |range| Ok(Some(range)),
                    )?
                    .unwrap_or_else(|| {
                        if horiz {
                            projection.x_range()
                        } else {
                            projection.y_range()
                        }
                    });

                SecondaryProjection::Independent {
                    range,
                    frozen_scaled_range: None,
                    scale: opts.scale.clone(),
                    reversed: opts.reversed,
                    breaks: opts.breaks.clone(),
                    map: crate::coordinates::scale::PiecewiseBreakMap::build(
                        range,
                        &opts.scale,
                        &opts.breaks,
                    )?,
                }
            });
            let mut cache = resolved.borrow_mut();
            cache
                .try_reserve(1)
                .map_err(|_| Error::Render("secondary axis binding allocation failed".into()))?;
            cache.insert(key, Rc::clone(&binding));
            Ok(binding)
        };
        let frame = FrameContext::from_projection(projection, root_size.0, root_size.1)
            .with_secondary(&sec_mapper)
            .with_host_axes(host_categories, host_temporal)
            .with_secondary_temporal(host_context.map(|ctx| &ctx.registered.secondary_temporal));
        let panel_clip = projection.panel_box();
        let root_clip = PixelRect::new(0.0, root_size.0, 0.0, root_size.1);
        let ordered_entries = ordered_added_layer_entries(source)?;
        let mut before_primary: Vec<MeasuredAddedOp> = Vec::new();
        let mut after_primary: Vec<MeasuredAddedOp> = Vec::new();
        let capturing_picks = operation.is_some_and(|o| o.pick_collector.is_some());
        let capturing_drawn = operation.is_some() && pick_ref.is_some();
        let owner = label_ops::Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        };
        let fallback;
        let partitions = if let Some(ctx) = host_context {
            &ctx.registered.native_lines
        } else {
            fallback = NativePartitions::prepare(source, facet_cell)?;
            &fallback
        };
        let carriers = path_text::NativeLayers::new(source, facet_cell, &local_panel, theme)?;
        let native = polyline::Sources::new(partitions);
        let mut lines = PanelLines {
            registered: host_context.map(|ctx| ctx.registered),
            gaps: path_text::gap::Panel::default(),
            panel: active_panel,
            carriers: &carriers,
            members: MemberOverrides::new(source, facet_cell.is_some().then_some(&local_panel)),
            primary: primary_line,
            native: &native,
            installed: std::collections::HashMap::new(),
        };
        let measure = |slot, sci: &crate::builder::ScientificLayer| -> Result<_> {
            let ctx = host_context.ok_or_else(|| Error::Render(
                "measuring an overlaid native scientific layer requires host PlotMeasureContext".into(),
            ))?;
            Ok(measure_scientific_layer(
                source,
                ctx,
                slot,
                sci,
                projection,
                root_size,
                facet_cell,
                pick_ref,
                shared_secondary,
                host_categories,
            )?
            .map(Arc::new))
        };
        // Gap reservations precede both paint positions. Use the same
        // installation cache as ordinary guide dependencies.
        for host in &carriers.gap_hosts {
            for el in authored_declarations(&carriers.views[host].layer.elements) {
                if matches!(&el.kind, ElementKind::PathText {guide,..} if guide.gap.is_some()) {
                    if let Some((slot, sci)) = label_ops::installed(source, el) {
                        lines.ensure(slot, || measure(slot, sci))?;
                    }
                }
            }
        }
        lines.gaps = path_text::gap::prepare(source, owner, &lines, &frame, request, scope)?;
        for OrderedEntry {
            entry,
            before_primary: behind,
            note_index,
        } in ordered_entries
        {
            let target_items = if behind {
                &mut before_primary
            } else {
                &mut after_primary
            };
            let raw_layer = match &entry.content {
                crate::builder::AddedLayerContent::Scientific(sci) => {
                    let draw = if matches!(
                        sci.source.kind(),
                        crate::plots::PlotKind::Line
                            | crate::plots::PlotKind::Step
                            | crate::plots::PlotKind::LinePath
                    ) {
                        lines
                            .ensure(entry.slot, || measure(entry.slot, sci))?
                            .clone()
                    } else {
                        measure(entry.slot, sci)?
                    };
                    // Only the original drawing slot contributes geometry and ink.
                    if let Some(draw) = draw {
                        geometry.append(&draw.marks.geometry)?;
                        let gaps = lines.gaps.scientific.remove(&LayerSlot::Added(entry.slot));
                        target_items.push(MeasuredAddedOp::Scientific(draw, gaps));
                    }
                    continue;
                }
                crate::builder::AddedLayerContent::Authored(layer) => layer.as_ref(),
            };
            let overlays =
                host_context.map_or(&[][..], |ctx| ctx.registered.scientific_overlays.as_slice());
            for raw_layer in crate::orchestrator::scientific_overlay::stat::views(
                overlays, entry.slot, raw_layer,
            ) {
                if let Some(guide) = entry.guide() {
                    use crate::layout::{MarginalRegion, PanelStep};
                    // Only the parent's own guides default to Joint. A mounted
                    // child owns its guides in the strip's physical projection.
                    if !guide.matches_destination(source, facet_cell)
                        || (source.kind() == crate::plots::PlotKind::Marginal
                            && raw_layer.facet_target.is_none()
                            && matches!(
                                active_panel.steps().last(),
                                Some(PanelStep::Marginal(
                                    MarginalRegion::Top | MarginalRegion::Right
                                ))
                            ))
                    {
                        continue;
                    }
                }
                let owned_layer;
                let mut layer_group: Option<LayerComposite> = None;
                let layer = if let Some(view) = lines.carriers.get(raw_layer) {
                    layer_group = view.group;
                    view.layer.as_ref()
                } else if source.payload.element_overrides.is_empty() {
                    raw_layer
                } else {
                    let occ = facet_cell.is_some().then_some(&local_panel);
                    let (patched, grp) = apply_authored_layer_overrides(
                        raw_layer,
                        &source.payload.element_overrides,
                        occ,
                        theme,
                    )?;
                    layer_group = grp;
                    owned_layer = patched;
                    &owned_layer
                };
                if !layer.matches_destination(source, facet_cell, &local_panel) {
                    continue;
                }
                // A guide may precede its carrier. Measure only referenced installations
                // early and reuse the same plan at their normal drawing positions.
                for el in authored_declarations(&layer.elements) {
                    if let Some((slot, sci)) = label_ops::installed(source, el) {
                        lines.ensure(slot, || measure(slot, sci))?;
                    }
                }
                let layer_scales = AuthoredLayerScaleContext::for_layer(
                    source,
                    owner,
                    &lines,
                    host_context.map(|ctx| &ctx.registered.scope.scales),
                    entry.slot,
                    layer,
                );
                let annotation = layer.panel_annotation();
                let pick_ref = if marginal && annotation.is_some() {
                    if !joint {
                        continue;
                    }
                    pick_ref.map(|ctx| ElementScope {
                        active_panel: ctx.declaring_panel,
                        ..ctx
                    })
                } else {
                    pick_ref
                };
                let placed = if let Some(element) = annotation {
                    let index = note_index.expect("declaration is a panel note");
                    target_items.push(MeasuredAddedOp::PanelNote(index));
                    notes.select(index, layer, element, request, scope, None)?
                } else {
                    None
                };
                if !layer.visible {
                    if let (Some(op), Some(context)) = (operation, pick_ref) {
                        let entries = text::hidden_layer(
                            layer,
                            &layer_scales,
                            entry.slot,
                            context,
                            root_size.1,
                            facet_cell,
                            theme,
                        )?;
                        if let Ok(mut guard) = op.drawn_collector.lock() {
                            for entry in entries {
                                guard.push(entry);
                            }
                        }
                    }
                    continue;
                }
                let mut layer_ops: Vec<DrawOp> = Vec::new();
                let target_ops = &mut layer_ops;
                if let Some((opacity, blend, isolation)) = layer_group {
                    target_ops.push(DrawOp::BeginGroup {
                        opacity,
                        blend,
                        isolation,
                    });
                }
                let mut layer_frame = frame;
                if let Some(placed) = placed {
                    layer_frame.component_text =
                        Some(crate::coordinates::space::ComponentText::Panel(placed));
                }
                let fitted =
                    fit_layer_viewport(source, layer, &mut layer_frame)?.map(|(tf, clip)| {
                        target_ops.push(DrawOp::BeginRectClip(clip));
                        let mut fitted = layer.clone();
                        fitted.transform = Some(tf);
                        fitted
                    });
                let effective_layer = fitted.as_ref().unwrap_or(layer);
                let emit_res = if capturing_drawn || capturing_picks {
                    emit_authored_layer_captured(
                        &source.layer_mount(LayerSlot::Added(entry.slot)),
                        effective_layer,
                        Some(&layer_scales),
                        &layer_frame,
                        panel_clip,
                        root_size.1,
                        theme,
                        request,
                        scope,
                        facet_cell,
                        operation,
                        pick_ref,
                        capturing_picks,
                        target_ops,
                    )
                } else {
                    emit_authored_layer(
                        effective_layer,
                        Some(&layer_scales),
                        &layer_frame,
                        panel_clip,
                        theme,
                        request,
                        scope,
                        facet_cell,
                        operation,
                        target_ops,
                    )
                };
                if fitted.is_some() {
                    target_ops.push(DrawOp::EndClip);
                }
                if layer_group.is_some() {
                    target_ops.push(DrawOp::EndGroup);
                }
                emit_res?;
                if let Some(ink) = layer_scales.guide_geometry.into_inner() {
                    geometry.append(&ink)?;
                }
                if annotation.is_some() {
                    notes.record(layer_ops);
                } else if !layer_ops.is_empty() {
                    target_items.push(MeasuredAddedOp::Authored(layer_ops));
                }
            }
        }
        let primary_gaps = lines.gaps.scientific.remove(&LayerSlot::Primary);
        if before_primary.is_empty() && after_primary.is_empty() && primary_gaps.is_none() {
            return Ok(None);
        }
        for item in before_primary.iter().chain(after_primary.iter()) {
            if let MeasuredAddedOp::Authored(ops) = item {
                for op in ops {
                    if let DrawOp::Text { placed, .. } = op {
                        geometry.text(placed.placement, &placed.plan, Some(root_clip))?;
                    }
                }
            }
        }
        Ok(Some(Self {
            primary_gaps,
            before_primary,
            after_primary,
        }))
    }

    /// Measure a standalone [`Element`] or [`AuthoredLayer`] inside an explicit CSS frame
    /// (for direct placement into `Canvas::panel` / `Output::compose`).
    #[allow(
        dead_code,
        reason = "used by Step 8 direct Canvas/Output layer placement"
    )]
    pub(crate) fn measure_standalone_layer(
        layer: &AuthoredLayer,
        frame: &FrameContext<'_>,
        panel_clip: PixelRect,
        theme: &ResolvedTheme,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> Result<Self> {
        let mut after_primary = Vec::new();
        if layer.visible {
            emit_authored_layer(
                layer,
                None,
                frame,
                panel_clip,
                theme,
                request,
                scope,
                None,
                None,
                &mut after_primary,
            )?;
        }
        Ok(Self {
            primary_gaps: None,
            before_primary: Vec::new(),
            after_primary: if after_primary.is_empty() {
                Vec::new()
            } else {
                vec![MeasuredAddedOp::Authored(after_primary)]
            },
        })
    }

    /// Resolve one standalone content provider and select its actual frozen axes.
    ///
    /// This is the single provider-selection call point shared by projected
    /// primary layers and authored Layer/Element content.
    fn resolve_content_provider<'a>(
        projection_from: Option<&crate::layout::PanelPath>,
        axes: &crate::composition::ContentAxes,
        base: Option<&'a dyn crate::elements::drawn::PlacementBase>,
        domain: StandaloneDomain,
        multi_message: &str,
    ) -> Result<Option<&'a crate::elements::drawn::CapturedPanelProjection>> {
        let provider = if let Some(path) = projection_from {
            let base = base.ok_or_else(|| {
                Error::Data(
                    "projection_from requires a native Output base with captured panel projections"
                        .into(),
                )
            })?;
            Some(base.panel_projection(path)?)
        } else if domain.uses_provider() {
            if let Some(base) = base {
                if let Some(unique) = base.unique_panel() {
                    Some(unique)
                } else if base.panel_count() > 1 {
                    return Err(Error::Data(multi_message.to_owned().into()));
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if provider.is_none() && matches!(domain, StandaloneDomain::SingleAxis(_)) {
            return Err(Error::Data(
                "Layer::x_axis/y_axis requires a frozen native provider panel".into(),
            ));
        }
        if provider.is_none() && !axes.is_empty() {
            return Err(Error::Data(
                "Placement::x_axis/y_axis requires a frozen native content provider panel".into(),
            ));
        }
        Ok(provider)
    }

    /// Prepare a standalone [`crate::elements::ElementSnapshot`] (`Element`, `Layer`,
    /// `Path2D`, `Polygon`, `MultiPolygon`, `Geometry2D`) directly for `Output::compose` (`01a`).
    ///
    /// - Resolve the declared domain before sizing. Only a supplier-dependent declaration
    ///   or an explicit selection may use a frozen panel's projection.
    /// - Always executes callbacks (`Element::custom`) fresh under a new operation context.
    /// - Respects explicit local `viewport = (vx, vy, vw, vh)` so scaling into a box
    ///   scales proportionally (e.g. `(-2,-6,20,12)` -> `(24,12,100,60)` scales 5x).
    /// - Bare unmarked geometry defaults to local top-down CSS pixels (`(0,0)->(20,0)`
    ///   with 2px butt stroke gives `[0,20]x[-1,1]`; `20->40` is 20px long).
    /// - Completely clipped / empty geometry produces [`crate::composition::FixedSource::Empty`]
    ///   (zero ink, no `1x1` placeholder, never expands `expand_canvas`).
    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "handles explicit viewport, projection_from reuse, self-contained layers, and bare local CSS geometry in one path"
    )]
    pub(crate) fn prepare_standalone_snapshot(
        domain: StandaloneDomain,
        input: StandaloneInput<'_>,
        projection_from: Option<&crate::layout::PanelPath>,
        axes: &crate::composition::ContentAxes,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<crate::layout::RootRequest>,
        parent_theme: Option<&crate::Theme>,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<StandaloneOutput> {
        use crate::elements::{ElementSnapshot, LayerDeclaration};
        use placement::Installation;
        use std::borrow::Cow;

        let (snapshot, installation) = match input {
            StandaloneInput::Detached(snapshot) => (Some(*snapshot), None),
            StandaloneInput::Frozen(host) => (
                None,
                Some(Installation {
                    host,
                    capture: None,
                }),
            ),
            StandaloneInput::Mounted(capture) => (
                None,
                Some(Installation {
                    host: capture.host,
                    capture: Some(capture),
                }),
            ),
        };
        let host = installation.as_ref().map(|site| site.host);
        let entry = host.map(|host| &host.added_layers_spec()[0]);
        let primary = match &snapshot {
            Some(ElementSnapshot::Layer(layer)) => match &layer.declaration {
                LayerDeclaration::Primary(desc, _, view) => Some((desc, view.as_ref())),
                _ => None,
            },
            _ => entry
                .and_then(|e| e.as_scientific())
                .map(|sci| (&sci.source, sci.source_view.as_ref())),
        };
        if let Some((desc, view)) = primary {
            if !desc.primary_visible_spec() {
                return Ok(StandaloneOutput::Empty);
            }
            let resolved_panel = Self::resolve_content_provider(
                    projection_from,
                    axes,
                    base,
                    domain,
                    "read_element primary layer needs explicit projection_from on a multi-panel Output base",
                )?;
            if let Some(captured) = resolved_panel {
                let selected = captured.select_axes(axes.x.as_ref(), axes.y.as_ref())?;
                return prepare_standalone_projected_layer(
                    desc,
                    view,
                    captured,
                    &selected,
                    parent_theme,
                    installation,
                    picks,
                );
            }
            let owned = match snapshot {
                Some(snapshot) => crate::canvas::panel_host(snapshot, false)?,
                None => host.expect("installed host").clone(),
            };
            return standalone::train(owned, parent_theme, constraint, installation, picks);
        }
        let mut layer = match snapshot {
            Some(snapshot) => Cow::Owned(snapshot.into_authored_layer()?),
            None => Cow::Borrowed(
                entry
                    .and_then(|e| e.as_authored())
                    .expect("installed authored layer"),
            ),
        };
        let explicit_viewport = match layer.elements.as_slice() {
            [element] => element.viewport,
            _ => None,
        };
        for element in &layer.elements {
            element.visit_text(&mut crate::Text::validate_content)?;
        }
        if !layer.visible {
            return Ok(StandaloneOutput::Empty);
        }
        let resolved_panel = Self::resolve_content_provider(
            projection_from,
            axes,
            base,
            domain,
            "scientific declaration needs explicit projection_from on a multi-panel Output base",
        )?;

        // A bound layer trains here even at natural size (including explicit object-fit).
        if resolved_panel.is_none()
            && explicit_viewport.is_none()
            && domain != StandaloneDomain::Local
        {
            // A flat base can accept a declaration with its own roles, but cannot
            // supply a missing scientific window.
            if domain.uses_provider()
                && authored_domain(&layer.elements, Some(&layer))? != StandaloneDomain::BoundLayer
            {
                return Err(Error::Data(
                    "scientific declaration needs a native panel projection; specify projection_from or supply trainable coordinates".into(),
                ));
            }
            let desc = standalone::authored_host(layer, installation.as_ref())?;
            return standalone::train(desc, parent_theme, constraint, installation, picks);
        }

        let resolved_theme = match parent_theme {
            Some(t) => t.resolve()?,
            None => crate::Theme::publication().resolve()?,
        };

        if let Some(captured) = resolved_panel {
            if let StandaloneDomain::SingleAxis(borrowed) = domain {
                return standalone::prepare_single_axis(
                    layer,
                    captured,
                    borrowed,
                    &resolved_theme,
                    installation,
                    picks,
                );
            }
            let selected = captured.select_axes(axes.x.as_ref(), axes.y.as_ref())?;
            let measured = measurements::authored(&layer, captured, &selected, None)?;
            return prepare_standalone_authored_projected_layer(
                &measured,
                captured,
                &captured.projection.0,
                &selected,
                &resolved_theme,
                installation,
                picks,
            );
        }

        // Standalone local top-down CSS geometry (bare Path2D/Element/Group/viewport).
        if layer.transform.is_none() {
            layer.to_mut().transform = Some(Transform2D::local());
        }
        // Local viewports have CSS coordinates, with no physical data axes.
        if layer.has_measurements() {
            crate::elements::measurements::Plan::new([None; 2], [None; 2], [None; 2])
                .apply(layer.to_mut())?;
        }
        let (frame_w, frame_h) = explicit_viewport.map_or((1024.0, 1024.0), |vp| {
            (vp.width().max(1.0), vp.height().max(1.0))
        });
        let frame = FrameContext::local_only(frame_w, frame_h);
        let panel_clip = PixelRect::new(0.0, frame_w, 0.0, frame_h);
        // Disable Panel clip on bare local geometry unless author explicitly provided a path clip.
        if matches!(layer.clip, DataClip::Panel) {
            layer.to_mut().clip = DataClip::Visible;
        }
        let viewport =
            explicit_viewport.map_or(StandaloneViewport::TightInk, StandaloneViewport::Explicit);
        prepare_standalone_authored_layer(
            &layer,
            &frame,
            panel_clip,
            &resolved_theme,
            viewport,
            installation,
            picks,
        )
    }

    /// Prepare one standalone local responsive `Element` group through the same
    /// local component intrinsics, measurement, capture, font sealing and frozen
    /// output path used by Canvas local Element panels.
    pub(crate) fn prepare_standalone_responsive_element(
        element: Element,
        constraint: Option<crate::layout::RootRequest>,
        parent_theme: Option<&crate::Theme>,
        mut picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<crate::composition::FixedSource> {
        use crate::composition::FixedSource;
        if !element_is_standalone_local(&element)? {
            return Err(Error::Data(
                "responsive Element group layout requires an unhosted standalone local Element group"
                    .into(),
            ));
        }
        let source = crate::canvas::element_panel::ElementPanelSource::new(element)?;
        let resolved_theme = match parent_theme {
            Some(theme) => theme.resolve()?,
            None => crate::Theme::publication().resolve()?,
        };

        let mut prepared = prepare_local_element(&source, &resolved_theme)?;
        if picks.is_some() {
            prepared.operation.pick_collector = Some(Arc::new(std::sync::Mutex::new(
                crate::elements::picking::PickCollector::new(),
            )));
        }
        crate::operation::phase(crate::errors::OperationPhase::Layout)?;
        let request = TextRequestContext::new(&resolved_theme, &prepared.text);
        let intrinsic = crate::canvas::element_panel::ElementPanelIntrinsics::prepare(
            &source,
            &request,
            &prepared.operation,
        )?;
        let scope = fit::FitScope::root();
        let (bounds, Some(plan)) = intrinsic.placement_plan(constraint, &scope, &request)? else {
            return Ok(FixedSource::Empty);
        };
        let local_origin = (bounds.left(), bounds.top());
        let mut ops = Vec::new();
        let size = intrinsic.emit_standalone(
            &source,
            &plan,
            &scope,
            &request,
            &prepared.operation,
            &mut ops,
        )?;

        crate::operation::phase(crate::errors::OperationPhase::Freeze)?;
        prepared.operation.seal_fonts().map_err(Error::from)?;
        let sealed_fonts = prepared.validate_and_retain_fonts(&ops)?;
        if !(size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0) {
            return Ok(FixedSource::Empty);
        }
        if let (Some(target), Some(local)) =
            (picks.as_deref_mut(), &prepared.operation.pick_collector)
        {
            *target = std::mem::take(
                &mut *local
                    .lock()
                    .map_err(|_| Error::Render("component pick collector lock poisoned".into()))?,
            );
        }
        let output = crate::elements::drawn::render_ops_to_output(
            ops,
            OpBounds::viewport(crate::layout::Rect::new(0., 0., size.0, size.1)?),
            size.1,
            sealed_fonts.as_ref(),
            picks,
        )?;
        Ok(FixedSource::frozen_with_local_origin(output, local_origin))
    }
}

pub(crate) fn prepare_local_element(
    source: &crate::canvas::element_panel::ElementPanelSource,
    resolved_theme: &ResolvedTheme,
) -> Result<PreparedStandaloneContent> {
    crate::layout::kernel::prepare_only(|prepared_stage| {
        let text = crate::text::TextService::default();
        let operation = prepared_stage.operation();
        let mut requirements = Vec::new();
        let body_address = crate::layout::ComponentAddress::root()
            .child(crate::layout::AddressRole::SpecializedInterior, 0)?;
        collect_local_authored_layer_text_requirements(
            &source.layer,
            resolved_theme,
            &body_address,
            &mut requirements,
            prepared_stage,
        )?;
        let census = if requirements.is_empty() {
            None
        } else {
            Some(text.prepare_font_environment_from_requirements(
                requirements,
                prepared_stage,
                "standalone local Element text census",
            )?)
        };
        Ok(PreparedStandaloneContent {
            operation,
            text,
            census,
        })
    })
}

pub(crate) fn standalone_responsive_constraints(
    constraint: Option<crate::layout::RootRequest>,
    viewport: Option<crate::layout::Rect>,
) -> Result<crate::layout::Constraints> {
    use crate::layout::RootRequest;
    let mut max_width = None;
    let mut max_height = None;
    match constraint {
        None | Some(RootRequest::Natural) => {}
        Some(RootRequest::MaxWidth(maximum)) => max_width = Some(f64::from(maximum)),
        Some(RootRequest::ExactWidth(width)) => max_width = Some(f64::from_bits(width)),
        Some(RootRequest::ExactHeight(height)) => max_height = Some(f64::from_bits(height)),
        Some(RootRequest::ExactSize(size)) => {
            let (width, height) = size.dimensions()?;
            max_width = Some(width);
            max_height = Some(height);
        }
    }
    if let Some(viewport) = viewport {
        max_width = Some(max_width.map_or(viewport.width(), |width| width.min(viewport.width())));
        max_height =
            Some(max_height.map_or(viewport.height(), |height| height.min(viewport.height())));
    }
    crate::layout::Constraints::new(0.0, max_width, 0.0, max_height)
}

fn paint_uses_data_space(paint: &Paint) -> bool {
    match paint {
        Paint::Linear(g) => matches!(
            &g.space,
            PaintSpace::Coordinates(t) if t.uses_data_x() || t.uses_data_y()
        ),
        Paint::Radial(g) => matches!(
            &g.space,
            PaintSpace::Coordinates(t) if t.uses_data_x() || t.uses_data_y()
        ),
        Paint::Solid(_) | Paint::Hatch(_) | Paint::Tile(_) => false,
    }
}

fn stroke_uses_data_space(stroke: &Stroke) -> bool {
    paint_uses_data_space(stroke.get_paint())
        || stroke
            .get_pattern()
            .get_gap_paint()
            .is_some_and(paint_uses_data_space)
}

fn path_effect_uses_data_space(effect: &PathEffect) -> bool {
    match effect {
        PathEffect::Normal | PathEffect::Shadow { .. } => false,
        PathEffect::Stroke { stroke, .. } => stroke_uses_data_space(stroke),
        PathEffect::Paint { fill, stroke, .. } => {
            fill.as_ref().is_some_and(paint_uses_data_space)
                || stroke.as_ref().is_some_and(stroke_uses_data_space)
        }
    }
}

// These declarations carry their own positional inputs, even without
// layer columns. A marker's symbol is local, not another set of inputs.
fn has_inline_coordinates(el: &Element) -> bool {
    matches!(
        el.kind,
        ElementKind::Markers { .. } | ElementKind::PixelImage { .. } | ElementKind::Guide { .. }
    ) || el
        .get_bracket()
        .is_some_and(|spec| spec.endpoints.is_some())
}

pub(crate) fn element_uses_data_space(el: &Element, inherited: Option<&Transform2D>) -> bool {
    fn own_uses_data_space(el: &Element, transform: Option<&Transform2D>) -> bool {
        if el.get_at().is_some() && crate::decorations::panel_text::data_axes(el).contains(&true) {
            return true;
        }
        transform.map_or_else(
            || has_inline_coordinates(el) || el.has_physical_coordinates(),
            |t| t.uses_data_x() || t.uses_data_y(),
        ) || el
            .at
            .as_ref()
            .is_some_and(|(_, t)| t.uses_data_x() || t.uses_data_y())
            || matches!(
                &el.clip,
                Some(DataClip::Path {
                    transform: Some(t),
                    ..
                }) if t.uses_data_x() || t.uses_data_y()
            )
            || matches!(&el.fill, StyleOverride::Set(p) if paint_uses_data_space(p))
            || matches!(&el.stroke, StyleOverride::Set(s) if stroke_uses_data_space(s))
            || matches!(&el.point_outline, StyleOverride::Set(s) if stroke_uses_data_space(s))
            || el.path_effects.iter().any(path_effect_uses_data_space)
            || matches!(
                &el.kind,
                ElementKind::PathText { guide, .. }
                    if !matches!(guide.carrier, crate::elements::PathTextCarrier::Path(_))
            )
    }
    let mut stack = Vec::new();
    let mut current = (el, inherited);
    loop {
        let (node, parent) = current;
        let transform = node.transform.as_ref().or(parent);
        if own_uses_data_space(node, transform) {
            return true;
        }
        if let ElementKind::Group { children } = &node.kind {
            stack.extend(children.iter().map(|child| (child, transform)));
        }
        let Some(next) = stack.pop() else {
            return false;
        };
        current = next;
    }
}

pub(crate) fn paint_is_local_only(paint: &Paint) -> bool {
    match paint {
        Paint::Linear(g) => match &g.space {
            PaintSpace::ObjectBoundingBox => true,
            PaintSpace::Coordinates(t) => t.is_local_only(),
        },
        Paint::Radial(g) => match &g.space {
            PaintSpace::ObjectBoundingBox => true,
            PaintSpace::Coordinates(t) => t.is_local_only(),
        },
        Paint::Solid(_) | Paint::Hatch(_) | Paint::Tile(_) => true,
    }
}

pub(crate) fn stroke_is_local_only(stroke: &Stroke) -> bool {
    paint_is_local_only(stroke.get_paint())
        && stroke
            .get_pattern()
            .get_gap_paint()
            .is_none_or(paint_is_local_only)
}

fn path_effect_is_local_only(effect: &PathEffect) -> bool {
    match effect {
        PathEffect::Normal | PathEffect::Shadow { .. } => true,
        PathEffect::Stroke { stroke, .. } => stroke_is_local_only(stroke),
        PathEffect::Paint { fill, stroke, .. } => {
            fill.as_ref().is_none_or(paint_is_local_only)
                && stroke.as_ref().is_none_or(stroke_is_local_only)
        }
    }
}

pub(crate) fn validate_local_edit(edit: &crate::elements::ElementEdit) -> Result<()> {
    use crate::elements::model::ElementEditValue as V;
    let valid = match &edit.value {
        V::StrokeOverride(StyleOverride::Set(s)) => stroke_is_local_only(s),
        V::PaintOverride(StyleOverride::Set(p)) | V::Paint(p) => paint_is_local_only(p),
        V::LinePattern(p) => p.get_gap_paint().is_none_or(paint_is_local_only),
        V::Transform(t) => t.is_local_only(),
        V::Text(t) => t.is_provided(),
        _ => true,
    };
    if !valid {
        return Err(Error::Data(
            format!("invalid local Element '{}'", edit.field.as_str()).into(),
        ));
    }
    Ok(())
}

/// True when one element's own non-kind fields have no host or data dependency.
pub(crate) fn element_local_fields_valid(el: &Element) -> bool {
    el.closed_env.is_none()
        && el.transform.as_ref().is_none_or(Transform2D::is_local_only)
        && el.at.as_ref().is_none_or(|(_, t)| t.is_local_only())
        && !matches!(&el.clip, Some(DataClip::Panel))
        && !matches!(
            &el.clip,
            Some(DataClip::Path {
                transform: Some(t),
                ..
            }) if !t.is_local_only()
        )
        && !matches!(&el.fill, StyleOverride::Set(p) if !paint_is_local_only(p))
        && !matches!(&el.stroke, StyleOverride::Set(s) if !stroke_is_local_only(s))
        && !matches!(&el.point_outline, StyleOverride::Set(s) if !stroke_is_local_only(s))
        && el.path_effects.iter().all(path_effect_is_local_only)
}

/// True when an element is an unhosted standalone local geometry declaration
/// without host/data coordinate spaces, data callbacks, markers, pixel images
/// or default/host-bound path text.
pub(crate) fn element_is_standalone_local(el: &Element) -> Result<bool> {
    let mut stack = Vec::new();
    let mut node = el;
    loop {
        crate::operation::check()?;
        if node.get_at().is_some() || !element_local_fields_valid(node) {
            return Ok(false);
        }
        match &node.kind {
            ElementKind::Connector { spec } if spec.resolved.is_none() => {
                return Err(Error::Data(
                    "layout connectors require Placement::connector or add_connector".into(),
                ))
            }
            ElementKind::Bracket { .. }
            | ElementKind::Markers { .. }
            | ElementKind::Guide { .. }
            | ElementKind::Custom { .. }
            | ElementKind::PixelImage { .. } => return Ok(false),
            ElementKind::PathText { guide, .. } => {
                if node.transform.is_none()
                    || !matches!(guide.carrier, crate::elements::PathTextCarrier::Path(_))
                    || guide.visible_only
                    || guide.repeat_groups
                    || guide.gap.is_some()
                {
                    return Ok(false);
                }
            }
            ElementKind::Group { children } => {
                fit::reserve_growth(&mut stack, children.len(), "local element validation stack")?;
                stack.extend(children);
            }
            _ => {}
        }
        let Some(next) = stack.pop() else {
            return Ok(true);
        };
        node = next;
    }
}

fn selected_host_domain_kind(
    kind: crate::elements::drawn::PanelAxisKind,
) -> crate::elements::overlay::AxisDomainKind {
    use crate::elements::drawn::PanelAxisKind;
    use crate::elements::overlay::AxisDomainKind;
    match kind {
        PanelAxisKind::Numeric => AxisDomainKind::Numeric,
        PanelAxisKind::Temporal(kind) => AxisDomainKind::Temporal(kind),
        PanelAxisKind::Categorical => AxisDomainKind::Categorical { reversed: false },
        PanelAxisKind::Unprojected => AxisDomainKind::None,
    }
}

fn validate_selected_axis_kind(
    source_kind: crate::elements::overlay::AxisDomainKind,
    selected: &crate::elements::projection::SelectedPanelAxis<'_>,
    axis_name: &str,
    content: &str,
) -> Result<()> {
    use crate::elements::drawn::PanelAxisKind;
    let host_kind = selected_host_domain_kind(selected.kind);
    if !source_kind.compatible_with_host(host_kind) {
        let host_label = match selected.kind {
            PanelAxisKind::Unprojected => "unprojected",
            _ => host_kind.describe(),
        };
        return Err(Error::Data(
            format!(
                "projected {content} {axis_name}: {} data is incompatible with selected frozen {host_label} axis",
                source_kind.describe()
            )
            .into(),
        ));
    }
    if matches!(selected.kind, PanelAxisKind::Temporal(_)) && selected.temporal.is_none() {
        return Err(Error::Render(
            format!("frozen panel is missing {axis_name} temporal projection metadata").into(),
        ));
    }
    if matches!(selected.kind, PanelAxisKind::Categorical) && selected.categories.is_none() {
        return Err(Error::Render(
            format!("frozen panel is missing {axis_name} category projection metadata").into(),
        ));
    }
    Ok(())
}

/// Source-space choice for a standalone declaration, before any target is resolved.
/// A placement's explicit panel or content axes override the declaration.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StandaloneDomain {
    Local,
    BoundLayer,
    /// One declared Layer axis borrows; Drawing trains the opposite side.
    SingleAxis(crate::layout::AxisSide),
    Provider,
}

impl StandaloneDomain {
    pub(crate) fn uses_provider(self) -> bool {
        matches!(self, Self::Provider | Self::SingleAxis(_))
    }

    pub(crate) fn declaration(snapshot: &crate::elements::ElementSnapshot) -> Result<Self> {
        use crate::elements::{ElementSnapshot, LayerDeclaration};
        let needs_panel = match snapshot {
            ElementSnapshot::Element(el) if el.get_at().is_some() => {
                return Ok(panel_annotation::domain(el))
            }
            ElementSnapshot::Element(el) if el.closed_env.is_some() => true,
            ElementSnapshot::Element(el) => {
                if el.has_custom_callback() || element_uses_data_space(el, None) {
                    return authored_domain(std::slice::from_ref(el), None);
                }
                false
            }
            ElementSnapshot::Layer(layer) => match &layer.declaration {
                LayerDeclaration::Primary(desc, ..) => desc.primary_visible_spec(),
                LayerDeclaration::Points(_) => true,
                LayerDeclaration::BarPoints(_) => false, // rejected by into_authored
                LayerDeclaration::Authored(layer) => return Self::authored(layer),
            },
        };
        Ok(if needs_panel {
            Self::Provider
        } else {
            Self::Local
        })
    }

    // Read the installed declaration directly: exporting a snapshot would turn
    // a newly authored layer into a provider-dependent read_element layer.
    pub(crate) fn authored(layer: &AuthoredLayer) -> Result<Self> {
        if !layer.visible {
            return Ok(Self::Local);
        }
        if let Some(element) = layer.panel_annotation() {
            return Ok(panel_annotation::domain(element));
        }
        if layer.from_read_element {
            return Ok(Self::Provider);
        }
        if !layer_uses_data_bindings(layer) {
            return Ok(Self::Local);
        }
        authored_domain(&layer.elements, Some(layer))
    }
}

/// Only actual positional roles can supply a scientific domain. Styling, grouping,
/// source rows and callback inputs alone do not establish coordinate axes.
fn authored_domain(
    elements: &[Element],
    layer: Option<&AuthoredLayer>,
) -> Result<StandaloneDomain> {
    use crate::layout::AxisSide;
    let base = layer.map_or_else(Transform2D::data, |layer| layer_base_transform(layer, true));
    let mut trained = layer.map_or([false; 2], |layer| {
        [
            layer.training_coordinate(true).is_some() || layer.x0.is_some() && layer.x1.is_some(),
            layer.training_coordinate(false).is_some()
                || layer.y0.is_some() && layer.y1.is_some()
                || layer.lower.is_some() && layer.upper.is_some(),
        ]
    });
    let mut needed = [false; 2];
    let declared = layer.map_or([false; 2], |layer| {
        [layer.x_axis.is_some(), layer.y_axis.is_some()]
    });
    let mut borrowed = declared;
    let mut require = |transform: &Transform2D| -> Result<()> {
        for (side, primary) in [AxisRef::X, AxisRef::Y].iter().enumerate() {
            if let Some(axis) = effective_transform_axis(transform, side, primary) {
                borrowed[side] |= axis != primary;
                needed[side] = true;
            }
        }
        Ok(())
    };
    for (side, value) in trained.iter_mut().enumerate() {
        *value &= transform_uses_data_axis(&base, side);
    }
    if let Some(DataClip::Path { transform, .. }) = layer.map(|layer| &layer.clip) {
        require(transform.as_ref().unwrap_or(&base))?;
    }
    walk_authored_projected_elements(elements, &base, |element, transform, active| {
        visit_element_auxiliary_transforms(element, transform, &mut require)?;
        if !matches!(
            element.kind,
            ElementKind::Group { .. } | ElementKind::Frozen { .. }
        ) {
            require(transform)?;
        }
        // Include can extend a receiving domain, but a reference does
        // not define a standalone scientific window of its own.
        if active
            && element.get_guide().is_none()
            && element.range_effect != Some(crate::elements::GuideRangeEffect::Exclude)
            && has_inline_coordinates(element)
        {
            trained[0] |= transform.uses_data_x();
            trained[1] |= transform.uses_data_y();
        }
        Ok(())
    })?;
    if let Some(layer) = layer {
        trained[0] &= layer.domain_use.includes_x();
        trained[1] &= layer.domain_use.includes_y();
    }
    Ok(match borrowed {
        [true, false] if declared[0] && needed[1] && trained[1] => {
            StandaloneDomain::SingleAxis(AxisSide::Bottom)
        }
        [false, true] if declared[1] && needed[0] && trained[0] => {
            StandaloneDomain::SingleAxis(AxisSide::Left)
        }
        [false, false]
            if trained.contains(&true) && (0..2).all(|side| !needed[side] || trained[side]) =>
        {
            StandaloneDomain::BoundLayer
        }
        [false, false] if !needed.contains(&true) => StandaloneDomain::Local,
        _ => StandaloneDomain::Provider,
    })
}

pub(crate) fn layer_uses_data_bindings(layer: &AuthoredLayer) -> bool {
    layer.has_column_bindings()
        || layer.has_custom_callback()
        || layer
            .transform
            .as_ref()
            .is_some_and(|t| t.uses_data_x() || t.uses_data_y())
        || matches!(
            &layer.clip,
            DataClip::Path {
                transform: Some(t),
                ..
            } if t.uses_data_x() || t.uses_data_y()
        )
        || layer
            .elements
            .iter()
            .any(|el| element_uses_data_space(el, layer.transform.as_ref()))
}

struct OrderedEntry<'a> {
    entry: &'a crate::builder::AddedLayerEntry,
    before_primary: bool,
    // Declaration ordinal among notes, independent of sparse attachment slots.
    note_index: Option<usize>,
}

fn ordered_added_layer_entries(source: &PlotDescription) -> Result<Vec<OrderedEntry<'_>>> {
    let added = source.added_layers_spec();
    let order = source.layer_draw_order_spec();
    let mut list = Vec::new();
    fit::reserve(&mut list, added.len(), "added layer order")?;
    let mut pending = std::collections::HashMap::new();
    pending
        .try_reserve(added.len())
        .map_err(|_| Error::Render("added layer order index allocation failed".into()))?;
    let mut next_note = 0;
    for entry in added {
        crate::operation::check()?;
        let note_index = entry
            .as_authored()
            .and_then(AuthoredLayer::panel_annotation)
            .map(|_| {
                let index = next_note;
                next_note += 1;
                index
            });
        pending.insert(
            entry.slot,
            OrderedEntry {
                entry,
                before_primary: false,
                note_index,
            },
        );
    }
    let mut before_primary = order.contains(&LayerSlot::Primary);
    for slot in order {
        match slot {
            LayerSlot::Primary => before_primary = false,
            LayerSlot::Added(slot) => {
                if let Some(mut item) = pending.remove(slot) {
                    item.before_primary = before_primary;
                    list.push(item);
                }
            }
        }
    }
    if !pending.is_empty() {
        list.extend(added.iter().filter_map(|e| pending.remove(&e.slot)));
    }
    Ok(list)
}

/// The viewport is a placement only for one local root on an axisless
/// drawing. The accompanying clip belongs to the ink, not the guide.
fn fit_layer_viewport(
    source: &PlotDescription,
    layer: &AuthoredLayer,
    frame: &mut FrameContext<'_>,
) -> Result<Option<(Transform2D, PixelRect)>> {
    if let Some(axes) = frame.secondary_temporal {
        for (i, axis) in [layer.x_axis.as_ref(), layer.y_axis.as_ref()]
            .into_iter()
            .enumerate()
        {
            if let Some(t) = axis.and_then(|ax| axes.get(ax)) {
                frame.host_temporal[i] = Some(t);
            }
        }
    }
    let [root] = layer.elements.as_slice() else {
        return Ok(None);
    };
    let Some(vp) = root.get_viewport() else {
        return Ok(None);
    };
    if source.kind() != crate::plots::PlotKind::Drawing
        || !source.drawing_axes_spec().is_empty()
        || layer
            .transform
            .as_ref()
            .is_none_or(|t| t.uses_data_x() || t.uses_data_y())
        || vp.width() <= 0.0
        || vp.height() <= 0.0
        || frame.panel_width <= 0.0
        || frame.panel_height <= 0.0
    {
        return Ok(None);
    }
    let scale = (frame.panel_width / vp.width()).min(frame.panel_height / vp.height());
    let width = vp.width() * scale;
    let height = vp.height() * scale;
    let ox = frame.panel_left + (frame.panel_width - width) * 0.5;
    let oy = frame.panel_top + (frame.panel_height - height) * 0.5;
    frame.local_origin = (0.0, 0.0);
    let fit = Affine2D::matrix(
        scale,
        0.0,
        0.0,
        scale,
        ox - vp.left() * scale,
        oy - vp.top() * scale,
    )?;
    let fitted = Transform2D::local().after(fit);
    let clip = PixelRect::new(
        ox,
        ox + width,
        frame.figure_height - (oy + height),
        frame.figure_height - oy,
    );
    Ok(Some((fitted, clip)))
}

fn component_group_plan<'a>(
    el: &Element,
    frame: &FrameContext<'a>,
) -> Result<Option<&'a crate::layout::ComponentPlan>> {
    if !el.has_component_layout() {
        return Ok(None);
    }
    let plan = frame.component_plan.ok_or_else(|| {
        Error::Render(
            "responsive Element group layout requires a native Canvas local Element plan".into(),
        )
    })?;
    if !plan.is_finished_group() {
        return Err(Error::Render(
            "responsive Element group requires a finished group component plan".into(),
        ));
    }
    Ok(Some(plan))
}

#[derive(Clone, Copy)]
pub(crate) enum LocalElementClip {
    None,
    Empty,
    Bounds(crate::layout::Rect),
}

pub(crate) fn local_element_clip_rect(
    el: &Element,
    default_tf: &Transform2D,
    measure_span: f64,
) -> LocalElementClip {
    let Some(clip) = el.clip.as_ref() else {
        return LocalElementClip::None;
    };
    if matches!(clip, DataClip::Visible | DataClip::Panel) {
        return LocalElementClip::None;
    }
    let frame = FrameContext::local_only(measure_span, measure_span);
    let panel_clip = PixelRect::new(0.0, measure_span, 0.0, measure_span);
    let mut ops = Vec::new();
    let pushed = push_clip(clip, default_tf, &frame, panel_clip, &mut ops);
    if pushed == 0 {
        return LocalElementClip::None;
    }
    ops.iter()
        .find_map(|op| crate::elements::drawn::clip_op_rect(op, measure_span))
        .map_or(LocalElementClip::Empty, LocalElementClip::Bounds)
}

fn push_layout_child_viewport_clip(
    child: &Element,
    parent_tf: &Transform2D,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    ops: &mut Vec<DrawOp>,
) -> Result<usize> {
    let Some(viewport) = child.viewport else {
        return Ok(0);
    };
    if !(viewport.left().is_finite()
        && viewport.top().is_finite()
        && viewport.width().is_finite()
        && viewport.height().is_finite()
        && viewport.width() > 0.0
        && viewport.height() > 0.0)
    {
        return Ok(0);
    }
    let shape = Path2D::rect(
        viewport.left(),
        viewport.top(),
        viewport.width(),
        viewport.height(),
    )?;
    Ok(push_clip(
        &DataClip::path(shape)?,
        parent_tf,
        frame,
        panel_clip,
        ops,
    ))
}

fn group_child_frame<'a>(
    group: &Element,
    frame: &FrameContext<'a>,
    view: Option<&path_text::NativeView<'_>>,
) -> FrameContext<'a> {
    let Some((pt, at_tf)) = &group.at else {
        return *frame;
    };
    let origin = || {
        let raw = frame.without_post_affine().without_local_shift();
        let Some((ax, ay)) = at_tf.resolve_css(*pt, &raw) else {
            return frame.local_origin;
        };
        let (ox, oy) = group.offset.unwrap_or_default();
        (ax + ox, ay + oy)
    };
    let point = match view.and_then(|v| v.anchors.get(&group.id)) {
        Some(cell) => *cell.get_or_init(origin),
        None => origin(),
    };
    frame.with_local_origin(point)
}

fn layer_base_transform(layer: &AuthoredLayer, has_projection: bool) -> Transform2D {
    let base_tf = layer.transform.clone().unwrap_or_else(|| {
        if has_projection {
            Transform2D::data()
        } else {
            Transform2D::local()
        }
    });
    bind_layer_axes(layer, base_tf)
}

fn bind_layer_axes(layer: &AuthoredLayer, mut base_tf: Transform2D) -> Transform2D {
    if let Some(ax) = &layer.x_axis {
        base_tf = base_tf.x_axis(ax.clone());
    }
    if let Some(ay) = &layer.y_axis {
        base_tf = base_tf.y_axis(ay.clone());
    }
    base_tf
}

fn effective_element_transform(
    el: &Element,
    inherited_tf: &Transform2D,
    in_local_symbol: bool,
) -> Result<Transform2D> {
    el.validate_guide_placement()?;
    let eff_tf = if let Some(tf) = &el.transform {
        tf.clone()
    } else if in_local_symbol {
        Transform2D::local()
    } else {
        inherited_tf.clone()
    };
    terminal_offset(el, eff_tf)
}

fn terminal_offset(el: &Element, mut eff_tf: Transform2D) -> Result<Transform2D> {
    if let Some((dx, dy)) = el.offset {
        if el.at.is_none() {
            eff_tf = eff_tf.after(Affine2D::translate(dx, dy)?);
        }
    }
    Ok(eff_tf)
}

fn frame_with_secondary_temporal<'a>(
    frame: &FrameContext<'a>,
    eff_tf: &Transform2D,
) -> FrameContext<'a> {
    let mut el_frame = *frame;
    if let Some(axis_map) = frame.secondary_temporal {
        let primary_x = AxisRef::X;
        let x_explicit = eff_tf.get_x_axis();
        let x_axis = x_explicit.or(frame.default_x_axis).unwrap_or(&primary_x);
        if let Some(temporal) = axis_map.get(x_axis) {
            el_frame.host_temporal[0] = Some(temporal);
        } else if frame.authoritative_temporal_axes {
            el_frame.host_temporal[0] = None;
        }
        let primary_y = AxisRef::Y;
        let y_explicit = eff_tf.get_y_axis();
        let y_axis = y_explicit.or(frame.default_y_axis).unwrap_or(&primary_y);
        if let Some(temporal) = axis_map.get(y_axis) {
            el_frame.host_temporal[1] = Some(temporal);
        } else if frame.authoritative_temporal_axes {
            el_frame.host_temporal[1] = None;
        }
    }
    el_frame
}

pub(crate) fn authored_text_alignment(
    el: &Element,
    appearance: crate::text::TextAppearance<'_>,
) -> crate::text::TextAlignment {
    text::alignment(el, appearance)
}

pub(crate) fn is_text_template(text: &crate::Text) -> bool {
    !text.needs_prose() && text.as_str().is_empty()
}

fn has_text_template_or_custom(layer: &AuthoredLayer) -> bool {
    let mut stack: Vec<&Element> = layer.elements.iter().collect();
    while let Some(el) = stack.pop() {
        match &el.kind {
            ElementKind::Text {
                text,
                position: None,
                ..
            } if is_text_template(text) => return true,
            ElementKind::Bracket { spec } if spec.endpoints.is_none() => return true,
            ElementKind::Custom { .. } => return true,
            ElementKind::Group { children } => stack.extend(children),
            _ => {}
        }
    }
    false
}

pub(crate) fn apply_text_record_to_element(
    el: &mut Element,
    rec: &crate::elements::model::LocalEditRecord,
    default_theme: Option<&ResolvedTheme>,
) {
    let default_role = default_theme.map(|theme| el.text_role(theme));
    let panel = el.get_at().is_some();
    let tag = el.role() == crate::elements::ElementRole::PanelTag;
    if let Some(text) = el.kind.declared_text_mut() {
        if let Some(t) = &rec.text {
            let _ = text.replace_from(t.clone());
        }
        if let Some(ts) = &rec.text_style {
            text.edit_style(ts.clone());
        }
        if rec.text_color.is_some()
            || rec.text_alpha.is_some()
            || rec.font_size.is_some()
            || rec.family.is_some()
            || rec.weight.is_some()
            || rec.line_height.is_some()
        {
            let fallback;
            let base = if let Some(style) = text.get_style().or(default_role) {
                Some(style)
            } else {
                fallback = crate::Theme::publication().resolve().ok();
                fallback.as_ref().map(|theme| {
                    if tag {
                        &theme.typography.annotations.panel_tag
                    } else if panel {
                        &theme.typography.annotations.panel_text
                    } else {
                        &theme.typography.axes.tick_label
                    }
                })
            };
            if let Some(base) = base {
                text.edit_style(crate::elements::primary_emit::apply_text_theme_override(
                    base, rec,
                ));
            }
        }
        apply_text_layout_record(text, rec, &mut el.anchor);
    }
}

pub(crate) fn apply_text_layout_record(
    text: &mut crate::Text,
    rec: &crate::elements::model::LocalEditRecord,
    anchor: &mut Option<Anchor>,
) {
    if let Some(tl) = &rec.text_layout {
        text.edit_layout(tl.clone());
    }
    if let Some(rot) = rec.rotation {
        if let Ok(tr) = crate::text::TextRotation::degrees(rot) {
            let mut tl = text
                .get_layout()
                .cloned()
                .unwrap_or(crate::text::TextLayout::EMPTY);
            tl.edit_instructions().orientation = Some(crate::text::TextOrientation::fixed(tr));
            text.edit_layout(tl);
        }
    }
    if let Some(ta) = rec.text_anchor {
        let mut layout = text.get_layout().cloned().unwrap_or_default();
        layout.edit_instructions().anchor = match ta {
            Anchor::Local(..) => {
                *anchor = Some(ta);
                None
            }
            _ => Some(text::default_anchor(ta)),
        };
        text.edit_layout(layout);
    }
    if let Some((dx, dy)) = rec.text_offset {
        if let Ok(off) = crate::text::TextOffset::new(dx, dy, crate::text::TextOffsetFrame::Screen)
        {
            let mut tl = text
                .get_layout()
                .cloned()
                .unwrap_or(crate::text::TextLayout::EMPTY);
            tl.edit_instructions().offset = Some(off);
            text.edit_layout(tl);
        }
    }
}

fn expand_custom_element(
    layer: &AuthoredLayer,
    custom_scope: CustomElementScope,
    callback: Option<&crate::elements::scene::CustomElementCallback>,
    row_mask: Option<&[bool]>,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    custom_ordinal: &mut usize,
) -> Result<Arc<[crate::font::canonical::CachedCustomElementUnit]>> {
    let ord = *custom_ordinal;
    *custom_ordinal += 1;
    let cache_key = (layer.id.clone(), ord, facet_cell.cloned());
    let cache = || {
        operation
            .map(|op| {
                op.custom_elements.lock().map_err(|_| {
                    Error::Render("custom element cache synchronization failed".into())
                })
            })
            .transpose()
    };
    if let Some(cached) = cache()?.and_then(|map| map.get(&cache_key).cloned()) {
        return Ok(cached);
    }
    let callback = callback.ok_or_else(|| {
        Error::Render("custom element was not expanded during text preparation".into())
    })?;
    let row_allowed = |i: usize| row_mask.is_none_or(|m| m.get(i).copied().unwrap_or(false));
    let n = layer.row_count().unwrap_or(0);
    let units = match custom_scope {
        CustomElementScope::Row => (0..n)
            .filter(|&i| row_allowed(i))
            .map(|i| (vec![i], row_group_key(layer, i)))
            .collect::<Vec<_>>(),
        CustomElementScope::Group => group_indices_with_keys(n, layer, row_mask)?,
    };
    let mut all_built = Vec::new();
    crate::data::source::reserve_source(&mut all_built, units.len())?;
    for (slots, gkey) in units {
        crate::operation::checkpoint()?;
        let unit_slot = (custom_scope == CustomElementScope::Row)
            .then(|| slots.first().copied())
            .flatten();
        let unit_rid = unit_slot.and_then(|s| layer.source_rows.as_ref().and_then(|sr| sr.get(s)));
        let ctx = build_custom_context(custom_scope, layer, slots, gkey.clone());
        let elems = callback.call(&ctx)?;
        for element in &elems {
            element.visit_text(&mut crate::Text::validate_content)?;
        }
        all_built.push(crate::font::canonical::CachedCustomElementUnit {
            row_slot: unit_slot,
            row_id: unit_rid,
            group_key: unit_slot
                .and_then(|s| authored_row_group_key(layer, s))
                .or_else(|| gkey.map(crate::data::GroupKey::single)),
            elements: elems,
        });
    }
    let all_built: Arc<[_]> = all_built.into();
    if let Some(mut map) = cache()? {
        map.insert(cache_key, Arc::clone(&all_built));
    }
    Ok(all_built)
}

struct AuthoredTextCensus<'a, 'st> {
    registration: Option<&'a crate::orchestrator::registration::PlotRegistration<'a>>,
    members: &'a MemberOverrides,
    theme: &'a ResolvedTheme,
    facet_cell: Option<&'a crate::layout::FacetCell>,
    operation: Option<&'a crate::font::canonical::OperationContext>,
    requirements: &'a mut Vec<crate::layout::PreparedTextRequirement>,
    body_address: &'a crate::layout::ComponentAddress,
    body_index: &'a mut u32,
    prepared_stage: Option<&'a mut crate::layout::kernel::PreparedStage<'st>>,
}

impl AuthoredTextCensus<'_, '_> {
    fn push(&mut self, label: &str, style: &crate::theme::TextTheme) -> Result<()> {
        if label.is_empty() {
            return Ok(());
        }
        crate::layout::text::push_deferred_body(
            self.requirements,
            self.body_address,
            self.body_index,
            label,
            &[],
            style,
            self.prepared_stage.as_deref_mut(),
        )
    }

    fn push_element(&mut self, text: &crate::Text) -> Result<()> {
        let role = &self.theme.typography.axes.tick_label;
        let appearance = text.appearance(role);
        if appearance.hidden() {
            return Ok(());
        }
        if !text.needs_prose() {
            return self.push(text.as_str(), appearance.theme);
        }
        crate::layout::text::push_annotation(
            self.requirements,
            self.body_address,
            self.body_index,
            text,
            role,
            self.prepared_stage.as_deref_mut(),
        )
    }

    fn push_layer_text_rows(
        &mut self,
        layer: &AuthoredLayer,
        row_mask: Option<&[bool]>,
        tf: &Transform2D,
        frame: Option<&FrameContext<'_>>,
        template: Option<(&Element, &crate::Text)>,
    ) -> Result<()> {
        let role = &self.theme.typography.axes.tick_label;
        let appearance = template.map_or_else(|| role.into(), |(_, t)| t.appearance(role));
        let Some(column) = &layer.text else {
            return Ok(());
        };
        let eligible = text::eligible_rows(layer, row_mask, appearance)?;
        for (idx, label) in
            text::labels(column, row_mask).filter(|(i, _)| appearance.includes(*i, &eligible))
        {
            crate::operation::check()?;
            let Some((x, y)) = layer.x.as_ref().zip(layer.y.as_ref()) else {
                break;
            };
            let resolved_frame = frame.map(|frame| frame_with_secondary_temporal(frame, tf));
            let visible = if let Some(frame) = resolved_frame.as_ref() {
                axis_coord(x, idx, frame, true)
                    .zip(axis_coord(y, idx, frame, false))
                    .and_then(|point| tf.resolve_css(point, frame))
                    .is_some()
            } else {
                axis_value_present(x, idx) && axis_value_present(y, idx)
            };
            if !visible {
                continue;
            }
            let edited = template
                .and_then(|(el, _)| text::edited_row(self.members, el, layer, idx, self.theme));
            if let Some(el) = &edited {
                let ElementKind::Text { text, .. } = &el.kind else {
                    unreachable!()
                };
                if el.visible != Some(false) && !text.appearance(role).hidden() {
                    if is_text_template(text) {
                        self.push(label, text.appearance(role).theme)?;
                    } else {
                        self.push_element(text)?;
                    }
                }
            } else {
                self.push(label, appearance.theme)?;
            }
        }
        Ok(())
    }
}

/// Collect canonical text requirements for all visible attached authored layers on `source`,
/// pre-expanding and caching `Element::custom` callbacks once per actual row/group in the active
/// operation context so subsequent layout measurement and capture reuse those exact elements.
#[expect(
    clippy::too_many_arguments,
    reason = "receives prepared plot registrations, plot description, theme, census targets, and prepared stage"
)]
pub(crate) fn collect_plot_authored_layer_text_requirements(
    plots: Option<&[crate::orchestrator::registration::PlotRegistration<'_>]>,
    source: &PlotDescription,
    kind: crate::plots::PlotKind,
    fallback_theme: &ResolvedTheme,
    requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
    body_address: &crate::layout::ComponentAddress,
    body_index: &mut u32,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<()> {
    if source.added_layers_spec().is_empty() {
        return Ok(());
    }
    let ordered = ordered_added_layer_entries(source)?;
    let is_subpanel_family = matches!(
        kind,
        crate::plots::PlotKind::Marginal | crate::plots::PlotKind::Matrix
    );
    let operation = prepared_stage.as_ref().map(|stage| stage.operation());
    let default_panel = crate::layout::PanelPath::root();
    let panels: Vec<(
        Option<&crate::layout::FacetCell>,
        crate::layout::PanelPath,
        &ResolvedTheme,
    )> = if let Some(regs) = plots {
        regs.iter()
            .map(|reg| {
                (
                    reg.scope.numeric_owner.original_facet.as_ref(),
                    reg.scope.local_panel_path(),
                    &reg.appearance,
                )
            })
            .collect()
    } else {
        vec![(None, default_panel, fallback_theme)]
    };
    for (index, (facet_cell, active_panel, theme)) in panels.into_iter().enumerate() {
        let members = MemberOverrides::new(source, facet_cell.is_some().then_some(&active_panel));
        for &OrderedEntry { entry, .. } in &ordered {
            let crate::builder::AddedLayerContent::Authored(raw_layer) = &entry.content else {
                continue;
            };
            let owned_layer;
            let layer = if source.payload.element_overrides.is_empty() {
                raw_layer.as_ref()
            } else {
                let occ = facet_cell.is_some().then_some(&active_panel);
                let (patched, _) = apply_authored_layer_overrides(
                    raw_layer,
                    &source.payload.element_overrides,
                    occ,
                    theme,
                )?;
                owned_layer = patched;
                &owned_layer
            };
            if !layer.visible {
                continue;
            }
            // Marginal and Matrix subregions receive their projections later.
            if !is_subpanel_family && !layer.matches_destination(source, facet_cell, &active_panel)
            {
                continue;
            }
            let mut census = AuthoredTextCensus {
                registration: plots.map(|regs| &regs[index]),
                members: &members,
                theme,
                facet_cell,
                operation: operation.as_ref(),
                requirements,
                body_address,
                body_index,
                prepared_stage: prepared_stage.as_deref_mut(),
            };
            collect_authored_layer_text_requirements(layer, None, &mut census)?;
        }
    }
    Ok(())
}

pub(crate) fn collect_local_authored_layer_text_requirements(
    layer: &AuthoredLayer,
    theme: &ResolvedTheme,
    body_address: &crate::layout::ComponentAddress,
    requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
    prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<()> {
    let mut body_index = 0_u32;
    let members = MemberOverrides::default();
    let mut census = AuthoredTextCensus {
        registration: None,
        members: &members,
        theme,
        facet_cell: None,
        operation: None,
        requirements,
        body_address,
        body_index: &mut body_index,
        prepared_stage: Some(prepared_stage),
    };
    collect_authored_layer_text_requirements(layer, None, &mut census)
}

pub(crate) fn emit_local_authored_layer(
    layer: &AuthoredLayer,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    operation: Option<&crate::font::canonical::OperationContext>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    emit_authored_layer(
        layer,
        None,
        frame,
        panel_clip,
        request.theme,
        request,
        scope,
        None,
        operation,
        ops,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "captures one standalone local authored layer into DrawOps, DrawnRegistry, and PickCollector"
)]
pub(crate) fn emit_local_authored_layer_captured(
    mount: &ElementMount,
    layer: &AuthoredLayer,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    root_h: f64,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    operation: Option<&crate::font::canonical::OperationContext>,
    pick_ref: Option<ElementScope<'_>>,
    capturing_picks: bool,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    emit_authored_layer_captured(
        mount,
        layer,
        None,
        frame,
        panel_clip,
        root_h,
        theme,
        request,
        scope,
        None,
        operation,
        pick_ref,
        capturing_picks,
        ops,
    )
}

fn collect_authored_layer_text_requirements(
    layer: &AuthoredLayer,
    frame: Option<&FrameContext<'_>>,
    census: &mut AuthoredTextCensus<'_, '_>,
) -> Result<()> {
    if !layer.visible {
        return Ok(());
    }
    let has_projection = frame.is_none_or(|f| f.projection.is_some());
    let base_tf = layer_base_transform(layer, has_projection);
    let row_mask = layer.row_mask(census.facet_cell);
    let mut custom_ordinal = 0_usize;
    for element in &layer.elements {
        collect_element_text_requirements(
            element,
            Some(layer),
            row_mask.as_deref(),
            &base_tf,
            frame,
            false,
            &mut custom_ordinal,
            census,
        )?;
    }
    if !has_text_template_or_custom(layer) {
        census.push_layer_text_rows(layer, row_mask.as_deref(), &base_tf, frame, None)?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "traverses nested groups iteratively without call-stack recursion before delegating leaves"
)]
fn collect_element_text_requirements(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    frame: Option<&FrameContext<'_>>,
    in_local_symbol: bool,
    custom_ordinal: &mut usize,
    census: &mut AuthoredTextCensus<'_, '_>,
) -> Result<()> {
    if el.visible == Some(false) {
        return Ok(());
    }
    if !matches!(el.kind, ElementKind::Group { .. }) {
        return collect_leaf_text_requirements(
            el,
            layer,
            row_mask,
            inherited_tf,
            frame,
            in_local_symbol,
            custom_ordinal,
            census,
        );
    }
    let mut stack: Vec<(
        &Element,
        std::rc::Rc<Transform2D>,
        Option<FrameContext<'_>>,
        bool,
    )> = Vec::new();
    fit::reserve_growth(&mut stack, 1, "authored text census traversal")?;
    stack.push((
        el,
        std::rc::Rc::new(inherited_tf.clone()),
        frame.copied(),
        in_local_symbol,
    ));
    while let Some((node, node_tf, node_frame, node_in_local)) = stack.pop() {
        crate::operation::check()?;
        if node.visible == Some(false) {
            continue;
        }
        if let ElementKind::Group { children } = &node.kind {
            let eff_tf = effective_element_transform(node, &node_tf, node_in_local)?;
            let el_frame = node_frame.map(|f| frame_with_secondary_temporal(&f, &eff_tf));
            let child_frame = el_frame.as_ref().map(|f| group_child_frame(node, f, None));
            let child_in_local = node_in_local || node.at.is_some();
            if !children.is_empty() {
                let shared_tf = std::rc::Rc::new(eff_tf);
                fit::reserve_growth(&mut stack, children.len(), "authored text census traversal")?;
                for child in children.iter().rev() {
                    stack.push((
                        child,
                        std::rc::Rc::clone(&shared_tf),
                        child_frame,
                        child_in_local,
                    ));
                }
            }
        } else {
            collect_leaf_text_requirements(
                node,
                layer,
                row_mask,
                &node_tf,
                node_frame.as_ref(),
                node_in_local,
                custom_ordinal,
                census,
            )?;
        }
    }
    Ok(())
}

#[inline(never)]
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "mirrors emit_element traversal over element, optional layer, split mask, inherited transform, optional frame, and custom ordinal"
)]
fn collect_leaf_text_requirements(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    frame: Option<&FrameContext<'_>>,
    in_local_symbol: bool,
    custom_ordinal: &mut usize,
    census: &mut AuthoredTextCensus<'_, '_>,
) -> Result<()> {
    let resolved = local_leaf(el, census.theme);
    let el = resolved.as_ref();
    if el.visible == Some(false) {
        return Ok(());
    }
    let eff_tf = effective_element_transform(el, inherited_tf, in_local_symbol)?;
    let el_frame = frame.map(|f| frame_with_secondary_temporal(f, &eff_tf));
    let active_frame = el_frame.as_ref();
    let row_allowed = |i: usize| row_mask.is_none_or(|m| m.get(i).copied().unwrap_or(false));

    match &el.kind {
        ElementKind::Guide { guide } if guide.is_scale_bar() => {
            census.push_element(&guide.scale_bar_label()?)?;
        }
        ElementKind::Bracket { .. } => {
            bracket::visit_labels(
                el,
                layer,
                row_mask,
                Some(census.members),
                census.theme,
                |_, text, hidden| {
                    if !hidden {
                        census.push_element(text)?;
                    }
                    Ok(())
                },
            )?;
        }
        ElementKind::PathText { text, guide } => {
            if let (true, Some(layer), Some(host)) =
                (guide.repeat_groups, layer, census.registration)
            {
                let mut base = false;
                let mut admit = |key: &crate::data::GroupKey| -> Result<()> {
                    crate::operation::check()?;
                    if let Some(edited) = path_text::edited_group(
                        host.source,
                        census.members,
                        el,
                        layer,
                        key,
                        census.theme,
                    ) {
                        if edited.visible != Some(false) {
                            census.push_element(edited.kind.declared_text().expect("pathtext"))?;
                        }
                    } else if !base {
                        census.push_element(text)?;
                        base = true;
                    }
                    Ok(())
                };
                if let Some(keys) =
                    label_ops::dependency(el).and_then(|r| host.native_lines.keys(r.instance()))
                {
                    for key in keys {
                        admit(key)?;
                    }
                } else if let Some(line) = path_text::prepared_line(host, el) {
                    for key in line.group_keys() {
                        admit(key)?;
                    }
                }
            } else {
                census.push_element(text)?;
            }
        }
        ElementKind::Text { text, position, .. } => {
            if position.is_some() {
                return crate::layout::text::push_annotation(
                    census.requirements,
                    census.body_address,
                    census.body_index,
                    text,
                    el.text_role(census.theme),
                    census.prepared_stage.as_deref_mut(),
                );
            }
            let role = &census.theme.typography.axes.tick_label;
            let appearance = text.appearance(role);
            if appearance.hidden() {
                return Ok(());
            }
            if is_text_template(text) {
                if let Some(l) = layer {
                    census.push_layer_text_rows(
                        l,
                        row_mask,
                        &eff_tf,
                        active_frame,
                        Some((el, text)),
                    )?;
                }
            } else {
                let anchor_visible = active_frame.is_none_or(|f| {
                    if let Some((pt, at_tf)) = &el.at {
                        at_tf.resolve_css(*pt, f).is_some()
                    } else {
                        eff_tf.resolve_css((0.0, 0.0), f).is_some()
                    }
                });
                if anchor_visible {
                    census.push_element(text)?;
                }
            }
        }
        ElementKind::Markers { x, y, symbol, .. } => {
            let n = x.len().min(y.len());
            let sym_tf = if let Some(deg) = el.rotation {
                if deg.abs() > 1e-12 {
                    Transform2D::local().before(Affine2D::rotate_degrees(deg)?)
                } else {
                    Transform2D::local()
                }
            } else {
                Transform2D::local()
            };
            if let Some(f) = active_frame {
                for i in 0..n {
                    if !row_allowed(i) {
                        continue;
                    }
                    let (Some(xv), Some(yv)) =
                        (axis_coord(x, i, f, true), axis_coord(y, i, f, false))
                    else {
                        continue;
                    };
                    let Some(origin) = eff_tf.resolve_css((xv, yv), &f.without_post_affine())
                    else {
                        continue;
                    };
                    let sym_frame = f.with_local_origin(origin);
                    super::RenderStack::ElementExpansion.check()?;
                    collect_element_text_requirements(
                        symbol,
                        None,
                        None,
                        &sym_tf,
                        Some(&sym_frame),
                        true,
                        custom_ordinal,
                        census,
                    )?;
                    break;
                }
            } else if (0..n)
                .any(|i| row_allowed(i) && axis_value_present(x, i) && axis_value_present(y, i))
            {
                super::RenderStack::ElementExpansion.check()?;
                collect_element_text_requirements(
                    symbol,
                    None,
                    None,
                    &sym_tf,
                    None,
                    true,
                    custom_ordinal,
                    census,
                )?;
            }
        }
        ElementKind::Custom {
            scope: custom_scope,
            callback,
        } => {
            if let Some(layer) = layer {
                super::RenderStack::ElementExpansion.check()?;
                let expanded = expand_custom_element(
                    layer,
                    *custom_scope,
                    Some(callback),
                    row_mask,
                    census.facet_cell,
                    census.operation,
                    custom_ordinal,
                )?;
                for unit in expanded.iter() {
                    for child in &unit.elements {
                        collect_element_text_requirements(
                            child,
                            Some(layer),
                            None,
                            &eff_tf,
                            active_frame,
                            in_local_symbol,
                            custom_ordinal,
                            census,
                        )?;
                    }
                }
            }
        }
        // Already frozen fragments carry their own sealed per-text `FrozenFontRegistry`
        // and must never trigger source font discovery or re-admission.
        ElementKind::Group { .. }
        | ElementKind::Frozen { .. }
        | ElementKind::Point { .. }
        | ElementKind::Line { .. }
        | ElementKind::Segment { .. }
        | ElementKind::Guide { .. }
        | ElementKind::Rect { .. }
        | ElementKind::Rects
        | ElementKind::Connector { .. }
        | ElementKind::Path { .. }
        | ElementKind::Geometry { .. }
        | ElementKind::Polygon { .. }
        | ElementKind::Arc { .. }
        | ElementKind::Curve { .. }
        | ElementKind::Ribbon { .. }
        | ElementKind::Crossbar { .. }
        | ElementKind::ImageAsset { .. }
        | ElementKind::PixelImage { .. } => {}
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum StandaloneViewport<'a> {
    BorrowedPanel(&'a crate::elements::drawn::CapturedPanelProjection),
    Explicit(crate::layout::Rect),
    TightInk,
}

pub(crate) struct PreparedStandaloneContent {
    pub(crate) operation: crate::font::canonical::OperationContext,
    pub(crate) text: crate::text::TextService,
    pub(crate) census: Option<crate::layout::PreparedTextCensus>,
}

#[derive(Default)]
enum StandaloneMeasurement {
    #[default]
    Pending,
    Ready(Option<Box<MeasuredScientificDraw>>),
}

struct PreparedStandaloneScientific<'a> {
    operation: crate::font::canonical::OperationContext,
    text: crate::text::TextService,
    census: crate::layout::PreparedTextCensus,
    overlay: crate::orchestrator::scientific_overlay::PreparedScientificOverlay<'a>,
    projection: Projection,
    measurement: std::cell::RefCell<StandaloneMeasurement>,
}

struct StandaloneScientificPlan {
    draw: Option<MeasuredScientificDraw>,
}

fn standalone_scientific_layer(
    owned: &PlotDescription,
    projection: &Projection,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
) -> Result<crate::builder::ScientificLayer> {
    let mut sci = crate::builder::ScientificLayer::from_snapshot(owned.clone(), 0);
    measurements::primary(&mut sci.source, captured, selected)?;
    let kinds = crate::elements::overlay::plot_axis_domain_kinds(&sci.source);
    let ranges = [projection.x_range(), projection.y_range()];
    for side in 0..2 {
        let spec = &mut sci.source.payload_mut().axes[side];
        let (lower, upper) = ranges[side];
        if matches!(
            kinds[side],
            crate::elements::overlay::AxisDomainKind::Numeric
        ) && lower.is_finite()
            && upper.is_finite()
            && lower < upper
        {
            spec.window = Some(crate::layout::RawWindow::from_pair((lower, upper)));
        }
    }
    Ok(sci)
}

pub(crate) fn validate_projected_axis_domains(
    source: &PlotDescription,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
) -> Result<()> {
    let source_kinds = crate::elements::overlay::plot_axis_domain_kinds(source);
    for (side, axis_name) in ["x-axis", "y-axis"].into_iter().enumerate() {
        validate_selected_axis_kind(
            source_kinds[side],
            &selected.axes[side],
            axis_name,
            "scientific layer",
        )?;
    }
    Ok(())
}

/// Prepare one native scientific primary layer on a base panel's frozen
/// logical projection and viewport, without rebuilding the base plot or axes.
#[expect(
    clippy::too_many_lines,
    reason = "prepares one standalone scientific layer through canonical census, measurement, sealing and transparent replay"
)]
fn prepare_standalone_projected_layer(
    owned: &PlotDescription,
    view: Option<&crate::layout::FacetCell>,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    parent_theme: Option<&crate::Theme>,
    installation: Option<placement::Installation<'_>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<StandaloneOutput> {
    use crate::composition::FixedSource;
    let panel_box = captured.projection.0.panel_box();
    let width = panel_box.width();
    let height = panel_box.height();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Ok(StandaloneOutput::Empty);
    }
    validate_projected_axis_domains(owned, selected)?;
    let local_projection = selected
        .effective_projection(&captured.projection.0)?
        .with_local_viewport()?;
    let selected_temporal = selected.temporal_axes();
    let temporal_axes = [selected_temporal[0].cloned(), selected_temporal[1].cloned()];
    let frozen_categories = selected.host_categories();
    let size = crate::layout::RootSize::new(width, height);
    let host_appearance = match owned.theme_spec().or(parent_theme) {
        Some(theme) => theme.resolve()?,
        None => crate::Theme::publication().resolve()?,
    };
    let mut sci = standalone_scientific_layer(owned, &local_projection, captured, selected)?;
    sci.source_view = view.cloned();
    let Some(rows) =
        crate::orchestrator::scientific_overlay::build_row_selection(&sci, None, None)?
    else {
        return Ok(StandaloneOutput::Empty);
    };
    if let Some(installed) = installation
        .as_ref()
        .and_then(|site| site.host.added_layers_spec()[0].as_scientific())
    {
        sci.clip.clone_from(&installed.clip);
    }
    let mut capture = installation.and_then(|site| site.capture);
    let parent = capture.as_ref().map(|c| c.parent);
    let (frozen, collector, _) = crate::layout::kernel::plan_root_with_options(
        crate::layout::RootRequest::ExactSize(size),
        false,
        picks.is_some(),
        |prepared_stage| {
            let text = crate::text::TextService::default();
            let mut operation = prepared_stage.operation();
            if let Some(parent) = parent {
                operation.pick_collector.clone_from(&parent.pick_collector);
            }
            let appearance = crate::orchestrator::scientific_overlay::resolve_overlay_appearance(
                &sci,
                &host_appearance,
            )?;
            let mut overlay =
                crate::orchestrator::scientific_overlay::prepare_standalone_scientific_layer(
                    &sci,
                    rows,
                    &temporal_axes,
                    appearance.clone(),
                    &operation,
                )?;
            let projection =
                crate::orchestrator::scientific_overlay::project_standalone_categories(
                    local_projection.clone(),
                    &sci.source,
                    &overlay.registration,
                    frozen_categories,
                )?;
            overlay.registration.fixed_raw_windows = Some([
                crate::layout::RawWindow::from_pair(projection.x_range()),
                crate::layout::RawWindow::from_pair(projection.y_range()),
            ]);
            let mut requirements = Vec::new();
            crate::layout::text::append_standalone_scientific_requirements(
                &overlay.registration,
                &mut requirements,
                Some(prepared_stage),
            )?;
            let census = text.prepare_font_environment_from_requirements(
                requirements,
                prepared_stage,
                "prepared standalone scientific text census",
            )?;
            Ok(PreparedStandaloneScientific {
                operation,
                text,
                census,
                overlay,
                projection,
                measurement: std::cell::RefCell::new(StandaloneMeasurement::Pending),
            })
        },
        |prepared, assigned, _round| {
            let _ = &prepared.census;
            let size = assigned.exact_size().unwrap_or(size);
            size.dimensions()?;
            let cached = match &*prepared.measurement.borrow() {
                StandaloneMeasurement::Pending => None,
                StandaloneMeasurement::Ready(draw) => Some(draw.as_deref().cloned()),
            };
            let draw = if let Some(cached) = cached {
                cached
            } else {
                let draw =
                    crate::orchestrator::scientific_overlay::measure_standalone_scientific_layer(
                        &sci,
                        &prepared.overlay.registration,
                        &prepared.projection,
                        (width, height),
                        &prepared.operation,
                        &prepared.text,
                    )?;
                *prepared.measurement.borrow_mut() =
                    StandaloneMeasurement::Ready(draw.clone().map(Box::new));
                draw
            };
            Ok(crate::layout::MeasuredLayout::new(
                size,
                StandaloneScientificPlan { draw },
            ))
        },
        |prepared, size, plan, final_stage| {
            let _ = &prepared.census;
            let StandaloneScientificPlan { draw } = plan;
            let Some(draw) = draw else {
                return Ok(StandaloneOutput::Empty);
            };
            size.dimensions()?;
            let verifier = crate::font::canonical::SealedTextVerifier::new(
                prepared.text.prepared_font_environment()?,
            );
            let mut color_scales = Vec::new();
            let panel = capture
                .as_ref()
                .map_or(&draw.owner, |capture| capture.active_panel);
            prepared
                .overlay
                .registration
                .capture_color_scales(panel, None, &mut color_scales)?;
            if let Some(capture) = capture.as_mut() {
                let mut draw = draw;
                draw.mount(capture, &prepared.operation);
                for mapping in &mut color_scales {
                    mapping.layer = draw.primary_context.mount.layer_slot();
                }
                prepared
                    .operation
                    .drawn_collector
                    .lock()
                    .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
                    .color_scales = color_scales;
                return capture.complete(
                    &prepared.operation,
                    Some(&verifier),
                    crate::layout::Rect::new(0., 0., width, height)?,
                    (0., 0.),
                    height,
                    |backend| draw.draw(backend, None),
                );
            }
            let mut scene = if let Some(pick) = &prepared.operation.pick_collector {
                // Capture the selected scientific emission once. Replay only sealed
                // calls, including the very same per-mark owners, to each backend.
                let calls = crate::orchestrator::capture_calls(
                    size,
                    &verifier,
                    final_stage,
                    None,
                    crate::text::target::LayoutTexts::default(),
                    None,
                    |backend| {
                        draw.draw(backend, None)?;
                        Ok(None)
                    },
                )?;
                crate::orchestrator::validate_text_replay_plan(
                    width,
                    height,
                    &calls,
                    "standalone scientific Null replay",
                )?;
                let mut backend = calls.take_svg_backend()?;
                calls.replay(width, height, &mut backend, "standalone scientific layer")?;
                let scene = crate::scene::RenderedScene::new(size, backend.into_output())?;
                let picks = calls.replay_picks(
                    width,
                    height,
                    scene.native_frozen_fonts(),
                    crate::elements::picking::PlacedAxes::new(),
                )?;
                pick.lock()
                    .map_err(|_| Error::Render("scientific pick collector lock poisoned".into()))?
                    .set_scene(picks);
                scene
            } else {
                // Publication can stream the selected marks directly.
                let fonts = Some(verifier.retain_fonts().map_err(Error::from)?);
                let mut backend =
                    crate::render::svg_backend::SvgBackend::in_memory_with_frozen_fonts(
                        width, height, fonts,
                    );
                Backend::begin(&mut backend, width, height)?;
                let draw_result = draw.draw(&mut backend, None);
                let end_result = Backend::end(&mut backend);
                crate::render::backend::finish_scope(
                    draw_result,
                    end_result,
                    "standalone scientific layer",
                )?;
                crate::scene::RenderedScene::new(size, backend.into_output())?
            };
            scene.color_scales = (!color_scales.is_empty()).then(|| color_scales.into());
            Ok(StandaloneOutput::Frozen(FixedSource::frozen(
                crate::Output::new(scene),
            )))
        },
    )?;
    if let (Some(target), Some(local)) = (picks, collector) {
        *target = local;
    }
    Ok(frozen.plan().clone())
}

/// Build the frozen authored-layer frame from captured metadata and the
/// resolved content-provider axes, reusing live secondary-axis bindings.
#[expect(
    clippy::too_many_lines,
    reason = "builds frozen secondary/temporal resolvers, primary and explicit axis metadata, and issues one plan_root call"
)]
fn prepare_standalone_authored_projected_layer(
    layer: &AuthoredLayer,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    projection: &Projection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    resolved_theme: &ResolvedTheme,
    installation: Option<placement::Installation<'_>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<StandaloneOutput> {
    use crate::elements::projection::CapturedSecondaryProjection;
    validate_authored_projected_content(layer, captured, selected)?;
    let mut temporal_axes = std::collections::HashMap::new();
    let temporal_capacity = captured.metadata.secondary.len().saturating_add(2);
    temporal_axes
        .try_reserve(temporal_capacity)
        .map_err(|error| {
            Error::Render(format!("content temporal axis metadata reservation: {error}").into())
        })?;
    let mut primary_categories = [None; 2];
    for (side, axis) in [(0, AxisRef::X), (1, AxisRef::Y)] {
        crate::operation::checkpoint()?;
        // Explicit element transforms may override a selected secondary.
        // Resolve the actual primary metadata, including a locally trained side.
        let primary = authored_axis_info(captured, selected, side, &axis)?;
        primary_categories[side] = primary.categories.map(|c| c.positions.as_slice());
        if let Some(temporal) = primary.temporal {
            temporal_axes.insert(axis, temporal.clone());
        }
    }
    for entry in captured.metadata.secondary.iter() {
        crate::operation::checkpoint()?;
        if let CapturedSecondaryProjection::Independent {
            temporal: Some(temporal),
            ..
        } = &entry.projection
        {
            temporal_axes.insert(entry.axis.clone(), temporal.clone());
        }
    }
    let cache: std::cell::RefCell<std::collections::HashMap<AxisRef, Rc<SecondaryProjection>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    let sec_mapper = |axis: &AxisRef, horizontal: bool| -> Result<Rc<SecondaryProjection>> {
        crate::operation::checkpoint()?;
        {
            let cached = cache.borrow();
            if let Some(found) = cached.get(axis) {
                return Ok(Rc::clone(found));
            }
        }
        let (side, index) = match axis {
            AxisRef::Secondary { side, index } => (*side, *index),
            other => {
                return Err(Error::Render(
                    format!("expected secondary axis, got {other:?}").into(),
                ))
            }
        };
        if side.is_horizontal() != horizontal {
            return Err(Error::Data(
                format!("secondary axis {side:?}[{index}] has the wrong orientation").into(),
            ));
        }
        let entry = captured
            .metadata
            .secondary
            .iter()
            .find(|entry| &entry.axis == axis)
            .ok_or_else(|| {
                Error::Data(format!("missing secondary axis {side:?}[{index}]").into())
            })?;
        let binding = Rc::new(match &entry.projection {
            CapturedSecondaryProjection::Converted { transform, .. } => {
                SecondaryProjection::Converted {
                    transform: transform.clone(),
                }
            }
            CapturedSecondaryProjection::Independent {
                range,
                scale,
                mapping,
                breaks,
                temporal: _,
            } => SecondaryProjection::Independent {
                range: *range,
                frozen_scaled_range: Some(mapping.scaled_range),
                scale: scale.clone(),
                reversed: mapping.reversed,
                breaks: breaks.clone(),
                map: mapping.map.clone(),
            },
        });
        let mut cached = cache.borrow_mut();
        cached.try_reserve(1).map_err(|error| {
            Error::Render(format!("content secondary axis cache reservation: {error}").into())
        })?;
        cached.insert(axis.clone(), Rc::clone(&binding));
        Ok(binding)
    };
    let default_axes = selected.frame_default_axes();
    let selected_temporal = selected.temporal_axes();
    let mut frame =
        FrameContext::from_projection(projection, captured.root_size.0, captured.root_size.1)
            .with_secondary(&sec_mapper)
            .with_host_axes(primary_categories, selected_temporal)
            .with_secondary_temporal(Some(&temporal_axes))
            .with_authoritative_temporal_axes(true)
            .with_default_axes(default_axes[0], default_axes[1]);
    frame.frozen_panel = Some(captured);
    let panel_clip = projection.panel_box();
    prepare_standalone_authored_layer(
        layer,
        &frame,
        panel_clip,
        resolved_theme,
        StandaloneViewport::BorrowedPanel(captured),
        installation,
        picks,
    )
}
impl PreparedStandaloneContent {
    fn validate_and_retain_fonts(&self, ops: &[DrawOp]) -> Result<Option<Arc<FrozenFontRegistry>>> {
        if self.census.is_none() {
            return Ok(None);
        }
        let verifier =
            crate::font::canonical::SealedTextVerifier::new(self.text.prepared_font_environment()?);
        for (index, op) in ops.iter().enumerate() {
            if index.is_multiple_of(64) {
                crate::operation::check()?;
            }
            if let DrawOp::Text {
                placed,
                fonts: None,
                ..
            } = op
            {
                verifier
                    .validate_measured(&placed.plan)
                    .map_err(|error| Error::from(error).with_prefix("frozen text capture"))?;
            }
        }
        crate::operation::check()?;
        Ok(Some(verifier.retain_fonts().map_err(Error::from)?))
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "keeps standalone prepare, census, measure, seal verification, and freeze in one ordered plan_root call"
)]
fn prepare_standalone_authored_layer(
    layer: &AuthoredLayer,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    resolved_theme: &ResolvedTheme,
    viewport: StandaloneViewport<'_>,
    installation: Option<placement::Installation<'_>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<StandaloneOutput> {
    use crate::composition::FixedSource;
    match viewport {
        StandaloneViewport::BorrowedPanel(_) => {
            if panel_clip.width() <= 0.0 || panel_clip.height() <= 0.0 {
                return Ok(StandaloneOutput::Empty);
            }
        }
        StandaloneViewport::Explicit(vp) => {
            if !vp.width().is_finite()
                || !vp.height().is_finite()
                || vp.width() <= 0.0
                || vp.height() <= 0.0
            {
                return Ok(StandaloneOutput::Empty);
            }
        }
        StandaloneViewport::TightInk => {}
    }

    let root_size = crate::layout::RootSize::css(frame.figure_width, frame.figure_height);
    let request_size = crate::layout::RootRequest::ExactSize(root_size);
    let scope = fit::FitScope::root();
    let installed = installation.as_ref().map(|site| {
        let owner = match &site.capture {
            Some(capture) => capture.owner.clone(),
            None => crate::elements::OccurrenceIdentity::root_plot(site.host),
        };
        let active = site.capture.as_ref().map(|capture| capture.active_panel);
        (site.host, owner, active)
    });
    let mut capture = installation.and_then(|site| site.capture);
    let parent = capture.as_ref().map(|c| c.parent);
    let patched;
    let mut group = None;
    let mut members = MemberOverrides::default();
    let mut layer = layer;
    if let Some((host, _, _)) = &installed {
        if !host.payload.element_overrides.is_empty() {
            (patched, group) = apply_authored_layer_overrides(
                layer,
                &host.payload.element_overrides,
                None,
                resolved_theme,
            )?;
            layer = &patched;
            members = MemberOverrides::new(host, None);
        }
    }
    layer.validate_panel_placement()?;
    let (frozen, collector, _) = crate::layout::kernel::plan_root_with_options(
        request_size,
        false,
        picks.is_some(),
        |prepared_stage| {
            let text = crate::text::TextService::default();
            let mut operation = prepared_stage.operation();
            if let Some(parent) = parent {
                operation.pick_collector.clone_from(&parent.pick_collector);
            }
            let mut requirements = Vec::new();
            let body_address = crate::layout::ComponentAddress::root()
                .child(crate::layout::AddressRole::SpecializedInterior, 0)?;
            let mut body_index = 0_u32;
            let mut collector = AuthoredTextCensus {
                registration: None,
                members: &members,
                theme: resolved_theme,
                facet_cell: None,
                operation: Some(&operation),
                requirements: &mut requirements,
                body_address: &body_address,
                body_index: &mut body_index,
                prepared_stage: Some(prepared_stage),
            };
            collect_authored_layer_text_requirements(layer, Some(frame), &mut collector)?;
            let census = if requirements.is_empty() {
                None
            } else {
                Some(text.prepare_font_environment_from_requirements(
                    requirements,
                    prepared_stage,
                    "prepared standalone text census",
                )?)
            };
            Ok(PreparedStandaloneContent {
                operation,
                text,
                census,
            })
        },
        |prepared, assigned, _round| {
            let size = assigned.exact_size().unwrap_or(root_size);
            size.dimensions()?;
            let request = TextRequestContext::new(resolved_theme, &prepared.text);
            let mut selected_frame = *frame;
            let placed;
            if let Some(element) = layer
                .panel_annotation()
                .filter(|e| e.visible != Some(false))
            {
                let StandaloneViewport::BorrowedPanel(provider) = viewport else {
                    return Err(Error::Data(
                        "panel annotation requires its actual coordinate frame".into(),
                    ));
                };
                placed = panel_annotation::projected(
                    element,
                    &request,
                    panel_annotation::axes(
                        Some(layer),
                        element,
                        [frame.default_x_axis, frame.default_y_axis],
                    )?,
                    provider,
                    &scope,
                )
                .map_err(fit::PlanError::into_error)?;
                selected_frame.component_text =
                    Some(crate::coordinates::space::ComponentText::Panel(&placed));
            }
            let frame = &selected_frame;
            let mut ops = Vec::new();
            if let Some((host, owner, active)) = &installed {
                if let Some((opacity, blend, isolation)) = group {
                    ops.push(DrawOp::BeginGroup {
                        opacity,
                        blend,
                        isolation,
                    });
                }
                placement::emit(
                    host,
                    ElementScope {
                        root: &owner.root,
                        ancestors: &owner.ancestors,
                        placement: &owner.placement,
                        declaring_panel: &owner.declaring_panel,
                        active_panel: active.unwrap_or(&owner.declaring_panel),
                    },
                    layer,
                    frame,
                    panel_clip,
                    &request,
                    &prepared.operation,
                    &mut ops,
                )?;
                if group.is_some() {
                    ops.push(DrawOp::EndGroup);
                }
            } else if prepared.operation.pick_collector.is_some() {
                let panel = crate::layout::PanelPath::root();
                emit_authored_layer_captured(
                    &ElementMount::Panel,
                    layer,
                    None,
                    frame,
                    panel_clip,
                    frame.figure_height,
                    resolved_theme,
                    &request,
                    &scope,
                    None,
                    Some(&prepared.operation),
                    Some(ElementScope::standalone(layer, &panel)),
                    true,
                    &mut ops,
                )?;
            } else {
                emit_authored_layer(
                    layer,
                    None,
                    frame,
                    panel_clip,
                    resolved_theme,
                    &request,
                    &scope,
                    None,
                    Some(&prepared.operation),
                    &mut ops,
                )?;
            }
            Ok(crate::layout::MeasuredLayout::new(size, ops))
        },
        |prepared, size, ops, _final_stage| {
            size.dimensions()?;
            let sealed_fonts = prepared.validate_and_retain_fonts(&ops)?;
            let (bounds, local_origin) = match viewport {
                StandaloneViewport::BorrowedPanel(_) => {
                    if measure_op_bounds(&ops, &[], frame.figure_height, sealed_fonts.as_deref())?
                        .is_none()
                    {
                        return Ok(StandaloneOutput::Empty);
                    }
                    (
                        OpBounds::viewport(crate::layout::Rect::from_panel(
                            panel_clip,
                            frame.figure_height,
                        )?),
                        (0., 0.),
                    )
                }
                StandaloneViewport::Explicit(vp) => (OpBounds::viewport(vp), (vp.left(), vp.top())),
                StandaloneViewport::TightInk => {
                    let Some(bounds) =
                        measure_op_bounds(&ops, &[], frame.figure_height, sealed_fonts.as_deref())?
                    else {
                        return Ok(StandaloneOutput::Empty);
                    };
                    (bounds, (bounds.rect.left(), bounds.rect.top()))
                }
            };
            let mapping = authored_color_scale_declaration(layer, capture.as_ref());
            if let Some(capture) = capture.as_mut() {
                if let Some(mapping) = mapping {
                    prepared
                        .operation
                        .drawn_collector
                        .lock()
                        .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
                        .color_scales
                        .push(mapping);
                }
                let verifier = prepared
                    .census
                    .as_ref()
                    .map(|_| {
                        prepared
                            .text
                            .prepared_font_environment()
                            .map(crate::font::canonical::SealedTextVerifier::new)
                    })
                    .transpose()?;
                return capture.complete(
                    &prepared.operation,
                    verifier.as_ref(),
                    bounds.rect,
                    local_origin,
                    frame.figure_height,
                    |backend| replay_draw_ops(&ops, backend),
                );
            }
            let mut pick = prepared
                .operation
                .pick_collector
                .as_ref()
                .map(|pick| {
                    pick.lock().map_err(|_| {
                        Error::Render("standalone pick collector lock poisoned".into())
                    })
                })
                .transpose()?;
            let out = crate::elements::drawn::render_ops_to_output(
                ops,
                bounds,
                frame.figure_height,
                sealed_fonts.as_ref(),
                pick.as_deref_mut(),
            )?;
            let out = if let Some(mapping) = mapping {
                out.with_color_scale(mapping)
            } else {
                out
            };
            Ok(StandaloneOutput::Frozen(
                FixedSource::frozen_with_local_origin(out, local_origin),
            ))
        },
    )?;
    if let (Some(target), Some(local)) = (picks, collector) {
        *target = local;
    }
    Ok(frozen.plan().clone())
}

fn authored_color_scale_declaration(
    layer: &AuthoredLayer,
    capture: Option<&PanelCapture<'_>>,
) -> Option<crate::output::audit::FrozenColorScale> {
    use crate::output::audit::{FrozenColorScale, ScaleEvidence};
    use crate::scales::{ColorChannel, ScaleChannel};
    let evidence = match layer.point_color {
        Some(ColorChannel::Numeric { .. }) => ScaleEvidence::Missing,
        Some(ColorChannel::Components { .. }) => ScaleEvidence::Unsupported,
        _ => return None,
    };
    Some(FrozenColorScale {
        panel: capture.map_or_else(crate::layout::PanelPath::root, |capture| {
            capture.active_panel.clone()
        }),
        layer: capture.and_then(|capture| {
            capture
                .host
                .layer_mount(LayerSlot::Added(capture.host.added_layers_spec()[0].slot))
                .layer_slot()
        }),
        channel: ScaleChannel::PointColor,
        evidence: Some(evidence),
        summary: None,
    })
}

pub(crate) fn replay_added_ops(
    items: &[MeasuredAddedOp],
    backend: &mut dyn Backend,
    annotations: &crate::layout::interior::SelectedAnnotationPlan,
) -> Result<()> {
    // Consecutive notes share the original panel/figure clip. Moving one
    // across a scientific layer splits the run but not its metric identity.
    for run in items.chunk_by(|a, b| a.is_note() && b.is_note()) {
        match &run[0] {
            MeasuredAddedOp::Authored(ops) => replay_draw_ops(ops, backend)?,
            MeasuredAddedOp::Scientific(sci, gaps) => sci.draw(backend, gaps.as_ref())?,
            MeasuredAddedOp::PanelNote(_) => {
                crate::render::backend::with_clip(backend, annotations.panel_clip, |backend| {
                    for op in run {
                        let MeasuredAddedOp::PanelNote(index) = op else {
                            unreachable!()
                        };
                        let command = annotations
                            .text
                            .binary_search_by_key(index, |c| c.index)
                            .expect("measured panel annotation");
                        annotations.text[command].draw(*index, backend)?;
                    }
                    Ok(())
                })?;
            }
        }
    }
    Ok(())
}

pub(crate) fn replay_draw_ops(ops: &[DrawOp], backend: &mut dyn Backend) -> Result<()> {
    replay(ops, backend, None)
}

fn replay(ops: &[DrawOp], backend: &mut dyn Backend, annotation: Option<usize>) -> Result<()> {
    for op in ops {
        match op {
            DrawOp::BeginRectClip(rect) => backend.begin_clip(*rect)?,
            DrawOp::BeginPathClip { contour, fill_rule } => {
                backend.begin_path_clip(contour, *fill_rule)?;
            }
            DrawOp::EndClip => backend.end_clip()?,
            DrawOp::BeginGroup {
                opacity,
                blend,
                isolation,
            } => backend.begin_composite_group(*opacity, *blend, *isolation)?,
            DrawOp::EndGroup => backend.end_composite_group()?,
            DrawOp::Path(path) => backend.draw_vector_path(path)?,
            DrawOp::Image(img) => backend.draw_inline_image(img)?,
            DrawOp::Frozen(placed) => backend.draw_fixed_content(placed)?,
            DrawOp::Text {
                placed,
                fonts,
                capture,
            } => {
                if let Some(capture) = capture {
                    backend.draw_element_text(
                        placed.placement,
                        &placed.plan,
                        capture,
                        annotation,
                    )?;
                } else if let Some(source_fonts) = fonts {
                    backend.draw_frozen_text(placed.placement, &placed.plan, source_fonts)?;
                } else {
                    placed.draw(backend)?;
                }
            }
            DrawOp::Declaration(owner) => backend.declaration(owner.as_ref())?,
            DrawOp::BeginPickOwner(owner) => backend.begin_pick_owner(*owner),
            DrawOp::EndPickOwner => backend.end_pick_owner(),
        }
    }
    Ok(())
}

/// Replay pass-major vector ops paired with exact per-member tags so styled/edited primary
/// `Scatter` preserves full `row_slot`/`row_id`/`group` sub-member extraction with zero extra `<g>` tags.
pub(crate) fn replay_tagged_draw_ops(
    tagged: &crate::elements::drawn_store::TaggedDrawOps,
    role: crate::elements::ElementRole,
    backend: &mut dyn Backend,
) -> Result<()> {
    let mut cursor = 0_usize;
    for span in &tagged.spans {
        let s = (span.start as usize).min(tagged.ops.len());
        let e = (span.end as usize).min(tagged.ops.len());
        if s > cursor {
            replay_draw_ops(&tagged.ops[cursor..s], backend)?;
        }
        if e > s {
            let mut tag = crate::elements::primary_emit::PrimaryMarkTag::role(role);
            if let Some(slot) = span.meta.row_slot {
                tag = tag.with_row(slot, span.meta.row_id);
            }
            if span.meta.group_key.is_some() {
                tag = tag.with_group(span.meta.group_key.clone());
            }
            if let Some(mk) = &span.meta.member_key {
                tag = tag.with_member(mk.clone());
            }
            if let Some((dx, dy)) = span.meta.data_pos {
                tag.data_pos = crate::coordinates::DataCoordinate::numeric(dx)
                    .ok()
                    .zip(crate::coordinates::DataCoordinate::numeric(dy).ok())
                    .map(|(x, y)| crate::coordinates::DataPosition::new(x, y));
            }
            crate::elements::primary_emit::with_mark_tag(backend, &tag, |b| {
                replay_draw_ops(&tagged.ops[s..e], b)
            })?;
            cursor = e;
        }
    }
    if cursor < tagged.ops.len() {
        replay_draw_ops(&tagged.ops[cursor..], backend)?;
    }
    Ok(())
}

fn member_point_alpha(record: &crate::elements::model::LocalEditRecord) -> Option<f64> {
    record
        .point_alpha
        .as_ref()
        .or(record.fill_alpha.as_ref())
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
}

fn replace_solid_alpha(fill: &mut Option<CanonicalSvgPaint>, alpha: Option<f64>) {
    if let (Some(CanonicalSvgPaint::Solid(color)), Some(alpha)) = (fill, alpha) {
        *color = color.with_alpha(alpha);
    }
}

fn apply_fill_fields(
    fill: &mut StyleOverride<Paint>,
    rec: &crate::elements::model::LocalEditRecord,
) {
    if let Some(c) = rec.fill_color.as_ref().and_then(ColorChannel::fixed_color) {
        *fill = StyleOverride::Set(Paint::Solid(c));
    }
    if let Some(pat) = &rec.fill_pattern {
        *fill = StyleOverride::Set(pat.clone());
    }
    if let Some(sp) = rec.hatch_spacing {
        if let StyleOverride::Set(Paint::Hatch(ref mut h)) = *fill {
            h.spacing = sp;
        }
    }
    if let Some(a) = rec
        .fill_alpha
        .as_ref()
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
    {
        if let StyleOverride::Set(ref mut p) = *fill {
            match p {
                Paint::Solid(c) => *c = c.with_alpha(a),
                Paint::Hatch(h) => {
                    h.color = h.color.with_alpha(a);
                    if let Some(bg) = h.background.as_mut() {
                        *bg = bg.with_alpha(a);
                    }
                }
                Paint::Linear(ref mut lp) => {
                    for s in &mut lp.stops {
                        s.scale_alpha(a);
                    }
                }
                Paint::Radial(ref mut rp) => {
                    for s in &mut rp.stops {
                        s.scale_alpha(a);
                    }
                }
                Paint::Tile(_) => {}
            }
        }
    }
}

fn apply_stroke_fields(
    stroke: &mut StyleOverride<Stroke>,
    rec: &crate::elements::model::LocalEditRecord,
) {
    let has_stroke_sub = rec.line_color.is_some()
        || rec.line_width.is_some()
        || rec.line_pattern.is_some()
        || rec.line_alpha.is_some()
        || rec.line_cap.is_some()
        || rec.line_join.is_some()
        || rec.miter_limit.is_some();
    if has_stroke_sub && !matches!(*stroke, StyleOverride::Disabled) {
        let mut st = match &*stroke {
            StyleOverride::Set(s) => s.clone(),
            _ => Stroke::new(Color::rgb(20, 40, 60), 1.5).expect("valid default stroke"),
        };
        if let Some(c) = rec.line_color.as_ref().and_then(ColorChannel::fixed_color) {
            st = st.paint(Paint::Solid(c));
        }
        if let Some(w) = rec.line_width {
            if let Ok(next) = st.clone().width(w) {
                st = next;
            }
        }
        if let Some(pat) = &rec.line_pattern {
            st = st.pattern(pat.clone());
        }
        if let Some(a) = rec
            .line_alpha
            .as_ref()
            .and_then(crate::alpha::AlphaEncoding::get_fixed)
        {
            if let Some(c) = st.get_paint().as_solid() {
                st = st.paint(Paint::Solid(c.with_alpha(a)));
            }
        }
        if let Some(cap) = rec.line_cap {
            st = st.cap(cap);
        }
        if let Some(join) = rec.line_join {
            st = st.join(join);
        }
        if let Some(ml) = rec.miter_limit {
            if let Ok(next) = st.clone().miter_limit(ml) {
                st = next;
            }
        }
        *stroke = StyleOverride::Set(st);
    }
}

fn apply_authored_element_override(
    el: &mut Element,
    overrides: &std::collections::HashMap<
        crate::elements::model::OverrideKey,
        crate::elements::model::LocalEditRecord,
    >,
    occ: Option<&crate::layout::PanelPath>,
    theme: &ResolvedTheme,
) {
    let mut rec = crate::elements::model::LocalEditRecord::default();
    if let Some(r) = overrides.get(&crate::elements::model::OverrideKey {
        instance: el.id.clone(),
        occurrence: None,
        selection: None,
    }) {
        rec.merge_from(r);
    }
    if let Some(panel) = occ {
        if let Some(r) = overrides.get(&crate::elements::model::OverrideKey {
            instance: el.id.clone(),
            occurrence: Some(panel.clone()),
            selection: None,
        }) {
            rec.merge_from(r);
        }
    }
    apply_authored_record(el, &rec, theme);
    el.set_mapped_alphas(
        paint_mapping::record_fill_alpha(&rec),
        paint_mapping::record_stroke_alpha(&rec),
    );
    paint_mapping::remove_overridden_mappings(el, &rec);
    if matches!(
        el.kind,
        ElementKind::Point { .. } | ElementKind::Markers { .. }
    ) {
        if let Some(alpha) = &rec.point_alpha {
            el.inherit_point_alpha(alpha);
        }
    }
}

/// Resolve only the edited leaf, against the actual theme of this operation.
/// Keeping the base declaration intact lets a later clear reveal its style.
pub(crate) fn local_leaf<'a>(
    el: &'a Element,
    theme: &ResolvedTheme,
) -> std::borrow::Cow<'a, Element> {
    let Some(record) = el.local_record() else {
        return std::borrow::Cow::Borrowed(el);
    };
    let mut resolved = el.clone();
    apply_authored_record(&mut resolved, record, theme);
    std::borrow::Cow::Owned(resolved)
}

#[allow(
    clippy::too_many_lines,
    reason = "merges all 53 ElementEditField local directives onto an authored Element"
)]
fn apply_authored_record(
    el: &mut Element,
    rec: &crate::elements::model::LocalEditRecord,
    theme: &ResolvedTheme,
) {
    if !rec.is_empty() {
        if let Some(v) = rec.visible {
            el.visible = Some(v);
        }
        if let Some(op) = rec.opacity {
            el.opacity = Some(op);
        }
        if let Some(b) = rec.blend {
            el.blend = Some(b);
        }
        if let Some(iso) = rec.isolation {
            el.isolation = Some(iso);
        }
        if let Some(pe) = &rec.path_effects {
            el.path_effects.clone_from(pe);
        }
        if let Some(rot) = rec.rotation {
            el.rotation = Some(rot);
        }
        if let Some(ps) = &rec.point_shape {
            el.point_shape = Some(ps.clone());
        }
        if let Some(r) = rec.point_size {
            el.point_radius = Some(r);
        }
        if !matches!(rec.point_outline, StyleOverride::Inherited) {
            el.point_outline = rec.point_outline.clone();
        }
        if !matches!(rec.stroke, StyleOverride::Inherited) {
            el.stroke = rec.stroke.clone();
        }
        if !matches!(rec.fill, StyleOverride::Inherited) {
            el.fill = rec.fill.clone();
        }
        if let Some(fr) = rec.fill_rule {
            el.fill_rule = Some(fr);
        }
        el.apply_bracket_record(rec);
        if let Some(ar) = rec.arrow {
            el.arrow = Some(ar);
        }
        if let Some(tf) = &rec.transform {
            el.transform = Some(tf.clone());
        }
        if let Some(cl) = &rec.clip {
            el.clip = Some(cl.clone());
        }
        if let Some(anc) = rec.placement_anchor {
            el.anchor = Some(anc);
        }
        if let Some(off) = rec.placement_offset {
            el.offset = Some(off);
        }
        if let Some(guide) = el.get_guide() {
            let edge =
                rec.edge_width.is_some() || rec.edge_color.is_some() || rec.edge_alpha.is_some();
            let (fill, stroke) = guide.paints(theme, edge);
            if matches!(el.stroke, StyleOverride::Inherited) {
                if let Some(stroke) = stroke {
                    el.stroke = StyleOverride::Set(stroke);
                }
            }
            if matches!(el.fill, StyleOverride::Inherited) {
                if let Some(fill) = fill {
                    el.fill = StyleOverride::Set(Paint::Solid(fill));
                }
            }
        }
        // Apply stroke subfields onto `el.stroke` (defaulting base when editing subfields on Inherited).
        apply_stroke_fields(&mut el.stroke, rec);
        let has_outline_sub = !matches!(rec.outline, StyleOverride::Inherited)
            || rec.edge_color.is_some()
            || rec.edge_width.is_some()
            || rec.edge_alpha.is_some();
        if has_outline_sub {
            let is_point = matches!(
                el.kind,
                ElementKind::Point { .. } | ElementKind::Markers { .. }
            );
            let slot = if is_point {
                &mut el.point_outline
            } else {
                &mut el.stroke
            };
            if !matches!(rec.outline, StyleOverride::Inherited) {
                *slot = rec.outline.clone();
            }
            if !matches!(slot, StyleOverride::Disabled)
                && (rec.edge_color.is_some()
                    || rec.edge_width.is_some()
                    || rec.edge_alpha.is_some())
            {
                let mut st = match &*slot {
                    StyleOverride::Set(s) => s.clone(),
                    _ => Stroke::new(Color::rgb(20, 40, 60), 1.0).expect("valid default stroke"),
                };
                if let Some(c) = rec.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                    st = st.paint(Paint::Solid(c));
                }
                if let Some(w) = rec.edge_width {
                    if let Ok(next) = st.clone().width(w) {
                        st = next;
                    }
                }
                if let Some(a) = rec
                    .edge_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    if let Some(c) = st.get_paint().as_solid() {
                        st = st.paint(Paint::Solid(c.with_alpha(a)));
                    }
                }
                *slot = StyleOverride::Set(st);
            }
        }
        // Color can replace a declaration's paint; alpha waits for the final fill.
        if matches!(
            el.kind,
            ElementKind::Point { .. } | ElementKind::Markers { .. }
        ) {
            if let Some(c) = rec.point_color.as_ref().and_then(ColorChannel::fixed_color) {
                el.fill = StyleOverride::Set(Paint::Solid(c));
            }
        }
        apply_fill_fields(&mut el.fill, rec);
        apply_text_record_to_element(el, rec, Some(theme));
    }
}

type LayerComposite = (f64, BlendMode, Isolation);

fn apply_authored_layer_overrides(
    layer: &AuthoredLayer,
    overrides: &std::collections::HashMap<
        crate::elements::model::OverrideKey,
        crate::elements::model::LocalEditRecord,
    >,
    occ: Option<&crate::layout::PanelPath>,
    theme: &ResolvedTheme,
) -> Result<(AuthoredLayer, Option<LayerComposite>)> {
    let mut out = layer.try_snapshot()?;
    let mut lrec = crate::elements::model::LocalEditRecord::default();
    if let Some(r) = overrides.get(&crate::elements::model::OverrideKey {
        instance: layer.id.clone(),
        occurrence: None,
        selection: None,
    }) {
        lrec.merge_from(r);
    }
    if let Some(panel) = occ {
        if let Some(r) = overrides.get(&crate::elements::model::OverrideKey {
            instance: layer.id.clone(),
            occurrence: Some(panel.clone()),
            selection: None,
        }) {
            lrec.merge_from(r);
        }
    }
    if let Some(v) = lrec.visible {
        out.visible = v;
    }
    if let Some(cl) = &lrec.clip {
        out.clip = cl.clone();
    }
    if let Some(tf) = &lrec.transform {
        out.transform = Some(tf.clone());
    }
    if let Some((dx, dy)) = lrec.placement_offset {
        if let Ok(shift) = Affine2D::translate(dx, dy) {
            let base = out.transform.clone().unwrap_or_else(Transform2D::data);
            out.transform = Some(base.after(shift));
        }
    }
    let grp = (lrec.opacity.is_some()
        || lrec.blend.is_some_and(|b| b != BlendMode::Normal)
        || lrec.isolation == Some(Isolation::Isolate))
    .then(|| {
        (
            lrec.opacity.unwrap_or(1.0),
            lrec.blend.unwrap_or(BlendMode::Normal),
            lrec.isolation.unwrap_or(Isolation::Auto),
        )
    });
    for el in &mut out.elements {
        if let Some(pe) = &lrec.path_effects {
            if el.path_effects.is_empty() {
                el.path_effects.clone_from(pe);
            }
        }
        if let Some(anc) = lrec.placement_anchor {
            if el.anchor.is_none() {
                el.anchor = Some(anc);
            }
        }
    }
    crate::elements::ops::visit_authored_mut(&mut out.elements, |el| {
        apply_authored_element_override(el, overrides, occ, theme);
        Ok(())
    })?;
    Ok((out, grp))
}

struct PickSpan {
    start: usize,
    end: usize,
    slot: Option<usize>,
    row_id: Option<usize>,
    group: Option<u32>,
    member: Option<u32>,
    role: Option<crate::elements::ElementRole>,
}

fn strip_pick_ops(ops: &[DrawOp], capturing_picks: bool) -> Vec<DrawOp> {
    if !capturing_picks {
        return ops.to_vec();
    }
    ops.iter()
        .filter(|op| !matches!(op, DrawOp::BeginPickOwner(_) | DrawOp::EndPickOwner))
        .cloned()
        .collect()
}

fn splice_pick_owner_spans(
    ops: &mut Vec<DrawOp>,
    range_start: usize,
    range_end: usize,
    tagged: &[(usize, usize, u32)],
) {
    if range_start >= range_end || range_end > ops.len() || tagged.is_empty() {
        return;
    }
    let slice_len = range_end - range_start;
    let mut rebuilt = Vec::with_capacity(slice_len + tagged.len() * 2);
    let mut cursor = 0_usize;
    for &(s, e, owner) in tagged {
        let s = s.min(slice_len);
        let e = e.min(slice_len);
        if e <= s || s < cursor {
            continue;
        }
        rebuilt.extend_from_slice(&ops[range_start + cursor..range_start + s]);
        rebuilt.push(DrawOp::BeginPickOwner(owner));
        rebuilt.extend_from_slice(&ops[range_start + s..range_start + e]);
        rebuilt.push(DrawOp::EndPickOwner);
        cursor = e;
    }
    rebuilt.extend_from_slice(&ops[range_start + cursor..range_end]);
    ops.splice(range_start..range_end, rebuilt);
}

fn begin_declaration(
    ops: &mut Vec<DrawOp>,
    name: Option<&str>,
    context: Option<ElementScope<'_>>,
    mount: &ElementMount,
    ordinal: Option<usize>,
) {
    if let (Some(name), Some(context)) = (name, context) {
        ops.push(DrawOp::Declaration(Some(Arc::new(
            crate::render::backend::Declaration {
                panel: context.active_panel.clone(),
                layer: mount.layer_slot(),
                ordinal,
                name: name.into(),
            },
        ))));
    }
}

fn geometry_kind_for_element(el: &Element) -> Vec<crate::elements::GeometryKind> {
    use crate::elements::GeometryKind as G;
    match &el.kind {
        ElementKind::Point { .. } | ElementKind::Markers { .. } => vec![G::Point],
        ElementKind::Guide { guide } if guide.is_scale_bar() => vec![G::Segment, G::Text],
        ElementKind::Guide { guide } if guide.is_band() => vec![G::Polygon],
        ElementKind::Line { .. } | ElementKind::Guide { .. } => vec![G::Line],
        ElementKind::Bracket { .. } => vec![G::Path, G::Text],
        ElementKind::Segment { .. } => vec![G::Segment],
        ElementKind::Connector { .. }
        | ElementKind::Path { .. }
        | ElementKind::Arc { .. }
        | ElementKind::Curve { .. } => {
            vec![G::Path]
        }
        ElementKind::Rect { .. } | ElementKind::Rects => vec![G::Rectangle],
        ElementKind::Geometry {
            geometry: crate::elements::Geometry2D::Paths(_),
        } => vec![G::Path],
        ElementKind::Polygon { .. } | ElementKind::Geometry { .. } | ElementKind::Ribbon { .. } => {
            vec![G::Polygon]
        }
        ElementKind::Crossbar { .. } => vec![G::Polygon, G::Segment],
        ElementKind::Text { .. } | ElementKind::PathText { .. } => vec![G::Text],
        ElementKind::ImageAsset { .. } | ElementKind::PixelImage { .. } => vec![G::Image],
        ElementKind::Group { .. } | ElementKind::Custom { .. } | ElementKind::Frozen { .. } => {
            Vec::new()
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "records lightweight DrawnEntry fragments (and exact picking shapes when enabled) alongside canonical DrawOp emission"
)]
fn emit_authored_layer_captured(
    mount: &ElementMount,
    layer: &AuthoredLayer,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    root_h: f64,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    pick_ref: Option<ElementScope<'_>>,
    capturing_picks: bool,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let base_tf = layer_base_transform(layer, frame.projection.is_some());
    // The per-layer buffer already contains its compositing scope and any
    // viewport clip. Extracted declarations and individual rows need both.
    let layer_start = ops.len();
    let clipped = push_clip(&layer.clip, &base_tf, frame, panel_clip, ops);
    let ancestor_scopes = ops.clone();
    // Adding a single Element mirrors its name onto the synthetic layer.
    // There is only one authored anchor in that case.
    let layer_name = match layer.elements.as_slice() {
        [element] if element.name == layer.name => None,
        _ => layer.name.as_deref(),
    };
    begin_declaration(ops, layer_name, pick_ref, mount, None);
    let row_mask = path_text::row_mask(layer, layer_scales, facet_cell);
    let mut custom_ordinal = 0_usize;
    let mut drawn_entries = Vec::new();
    for (el_idx, element) in layer.elements.iter().enumerate() {
        emit_element_captured(
            mount.clone(),
            &layer.id,
            if layer_scales.is_some_and(|s| !s.source.has_element_root()) {
                std::slice::from_ref(&el_idx)
            } else {
                &[]
            },
            element,
            layer,
            layer_scales,
            row_mask.as_deref(),
            &base_tf,
            &ancestor_scopes,
            frame,
            panel_clip,
            root_h,
            theme,
            request,
            scope,
            facet_cell,
            operation,
            pick_ref,
            capturing_picks,
            &mut custom_ordinal,
            false,
            &mut drawn_entries,
            ops,
        )?;
    }
    emit_default_layer_text(
        layer,
        row_mask.as_deref(),
        &base_tf,
        frame,
        theme,
        request,
        scope,
        ops,
    )?;
    if layer_name.is_some() && pick_ref.is_some() {
        ops.push(DrawOp::Declaration(None));
    }
    for _ in 0..clipped {
        ops.push(DrawOp::EndClip);
    }
    if let (Some(op), Some(pick)) = (operation, pick_ref) {
        record_authored_layer_drawn(
            mount,
            layer,
            layer_scales,
            root_h,
            op,
            pick,
            capturing_picks,
            layer_start,
            ops,
            drawn_entries,
        )?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "commits one captured layer entry and its child entries to DrawnCollector"
)]
fn record_authored_layer_drawn(
    mount: &ElementMount,
    layer: &AuthoredLayer,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    root_h: f64,
    op: &crate::font::canonical::OperationContext,
    pick: ElementScope<'_>,
    capturing_picks: bool,
    layer_start: usize,
    ops: &[DrawOp],
    drawn_entries: Vec<crate::elements::drawn::DrawnEntry>,
) -> Result<()> {
    // A bare Element owns the first entry, even when it needed training.
    let Some(scales) = layer_scales.filter(|s| !s.source.has_element_root()) else {
        if let Ok(mut guard) = op.drawn_collector.lock() {
            for entry in drawn_entries {
                guard.push(entry);
            }
        }
        return Ok(());
    };
    let ElementScope {
        root: root_id,
        ancestors,
        placement: placement_id,
        declaring_panel: decl_panel,
        active_panel: panel_path,
    } = pick;
    let layer_ops: Arc<[DrawOp]> = strip_pick_ops(&ops[layer_start..], capturing_picks).into();
    let layer_len = u32::try_from(layer_ops.len())
        .map_err(|_| Error::Render("authored layer draw operation count overflow".into()))?;
    let (scopes, ancestor) =
        crate::elements::drawn_store::ScopeTable::from_open_ops(&ops[..layer_start])?;
    let layer_indexed = Arc::new(crate::elements::drawn_store::IndexedDrawnOps::new(
        scopes,
        ancestor,
        layer_ops,
        Arc::from([]),
        std::iter::once(0..layer_len).collect(),
        Box::new([]),
        Box::new([]),
        Arc::from([]),
        Arc::from([]),
        root_h,
    ));
    let layer_ref = crate::elements::ElementRef::layer(
        root_id,
        ancestors,
        placement_id,
        &layer.id,
        mount.clone(),
        panel_path,
        decl_panel,
    )
    .with_domain_revision(Some(layer.id.clone()));
    let layer_ref = layer_ref.with_authored_layer(scales.source, Some(layer));
    if let Ok(mut guard) = op.drawn_collector.lock() {
        guard.push(crate::elements::drawn::DrawnEntry::indexed(
            layer_ref,
            layer.name.as_deref().map(std::sync::Arc::from),
            panel_path.clone(),
            layer.y_axis.clone().or_else(|| layer.x_axis.clone()),
            Vec::new(),
            layer_indexed,
            root_h,
            None,
            None,
        ));
        for entry in drawn_entries {
            guard.push(entry);
        }
    }
    Ok(())
}

fn captured_reference(
    context: ElementScope<'_>,
    mount: ElementMount,
    parent: &crate::data::InstanceId,
    el: &Element,
    layer: &AuthoredLayer,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
) -> crate::elements::ElementRef {
    match scales {
        Some(scales) => context.authored_element(scales.source, mount, layer, parent, el),
        None => context.element(mount, (parent != &layer.id).then_some(parent), el),
    }
}

struct ActiveCapturedChild {
    span_start: usize,
    op_start: usize,
    viewport_clips: usize,
    blend: BlendMode,
}

struct CapturedGroupFrame<'a> {
    el: &'a Element,
    children: &'a [Element],
    next_child: usize,
    layout_plan: Option<&'a crate::layout::ComponentPlan>,
    group_start: usize,
    opacity: f64,
    isolation: Isolation,
    need_group: bool,
    local_clipped: usize,
    eff_tf: Transform2D,
    child_frame: FrameContext<'a>,
    ancestor_depth: usize,
    scope_depth: usize,
    clip_depth: usize,
    capturing_picks: bool,
    child_in_local: bool,
    entry_slot: Option<usize>,
    child_spans: Vec<(
        std::ops::Range<usize>,
        Option<crate::layout::Rect>,
        BlendMode,
    )>,
    active_child: Option<ActiveCapturedChild>,
}

/// One live branch, restored before each sibling. Frames only remember
/// offsets, so deep clips and composite groups do not copy all ancestors.
#[derive(Default)]
struct CaptureScopes {
    open: Vec<DrawOp>,
    rects: Vec<crate::layout::Rect>,
}

impl CaptureScopes {
    fn extend(&mut self, added: &[DrawOp], root_h: f64) -> Result<()> {
        if !added.is_empty() {
            fit::reserve_growth(&mut self.open, added.len(), "captured group scopes")?;
            fit::reserve_growth(&mut self.rects, added.len(), "captured group clip rects")?;
            self.open.extend_from_slice(added);
            self.rects.extend(
                added
                    .iter()
                    .filter_map(|op| crate::elements::drawn::clip_op_rect(op, root_h)),
            );
        }
        Ok(())
    }

    fn restore(&mut self, frame: &CapturedGroupFrame<'_>) {
        self.open.truncate(frame.scope_depth);
        self.rects.truncate(frame.clip_depth);
    }
}

impl CapturedGroupFrame<'_> {
    fn record_child(
        &mut self,
        child: &ActiveCapturedChild,
        end: usize,
        ops: &[DrawOp],
        scopes: &CaptureScopes,
        height: f64,
    ) -> Result<()> {
        // Ink intersections only matter for joint compositing of siblings.
        if self.children.len() > 1 && (self.opacity < 1. || self.isolation == Isolation::Isolate) {
            let ink = crate::elements::drawn::compute_group_child_ink_bounds(
                &ops[child.op_start..],
                &scopes.rects[..self.clip_depth],
                height,
            )?;
            self.child_spans
                .push((child.span_start..end, ink, child.blend));
        }
        Ok(())
    }
}

fn captured_group_ops(
    ancestor_scopes: &[DrawOp],
    inner: &[DrawOp],
    capturing_picks: bool,
) -> Result<Vec<DrawOp>> {
    let capacity = if !capturing_picks && ancestor_scopes.is_empty() {
        inner.len()
    } else {
        ancestor_scopes
            .len()
            .checked_mul(2)
            .and_then(|value| value.checked_add(inner.len()))
            .ok_or_else(|| {
                Error::Render("captured group draw operation capacity overflow".into())
            })?
    };
    let mut out = Vec::new();
    fit::reserve(&mut out, capacity, "captured group draw operations")?;
    if !capturing_picks && ancestor_scopes.is_empty() {
        out.extend(inner.iter().cloned());
        return Ok(out);
    }
    out.extend(ancestor_scopes.iter().cloned());
    if capturing_picks {
        out.extend(
            inner
                .iter()
                .filter(|op| !matches!(op, DrawOp::BeginPickOwner(_) | DrawOp::EndPickOwner))
                .cloned(),
        );
    } else {
        out.extend(inner.iter().cloned());
    }
    for scope in ancestor_scopes.iter().rev() {
        out.push(match scope {
            DrawOp::BeginGroup { .. } => DrawOp::EndGroup,
            _ => DrawOp::EndClip,
        });
    }
    Ok(out)
}

#[expect(
    clippy::too_many_arguments,
    reason = "initializes one iterative captured-group frame with shared transform, clip, scope, and identity state"
)]
fn enter_captured_group<'a>(
    el: &'a Element,
    parent_id: &'a crate::data::InstanceId,
    layer: &'a AuthoredLayer,
    layer_scales: Option<&'a AuthoredLayerScaleContext<'a>>,
    inherited_tf: &Transform2D,
    scopes: &mut CaptureScopes,
    frame: &FrameContext<'a>,
    panel_clip: PixelRect,
    root_h: f64,
    capturing_picks: bool,
    in_local_symbol: bool,
    ops: &mut Vec<DrawOp>,
    mount: ElementMount,
    pick_ref: Option<ElementScope<'_>>,
    drawn_entries: &mut Vec<crate::elements::drawn::DrawnEntry>,
) -> Result<CapturedGroupFrame<'a>> {
    let ElementKind::Group { children } = &el.kind else {
        return Err(Error::Render(
            "expected group element for capture frame".into(),
        ));
    };
    let layout_plan = component_group_plan(el, frame)?;
    begin_declaration(
        ops,
        el.name.as_deref(),
        pick_ref,
        &mount,
        Some(drawn_entries.len()),
    );
    let group_start = ops.len();
    let opacity = el.opacity.unwrap_or(1.0);
    let blend = el.blend.unwrap_or(BlendMode::Normal);
    let isolation = el.isolation.unwrap_or(Isolation::Auto);
    let need_group = opacity < 1.0 || blend != BlendMode::Normal || isolation == Isolation::Isolate;
    if need_group {
        ops.push(DrawOp::BeginGroup {
            opacity,
            blend,
            isolation,
        });
    }
    let eff_tf = effective_element_transform(el, inherited_tf, in_local_symbol)?;
    let child_frame = group_child_frame(
        el,
        &frame_with_secondary_temporal(frame, &eff_tf),
        layer_scales.and_then(|s| s.lines.carriers.get(layer)),
    );
    let local_clipped = match &el.clip {
        Some(c) => push_clip(c, &eff_tf, &child_frame, panel_clip, ops),
        None => 0,
    };
    let ancestor_depth = scopes.open.len();
    scopes.extend(&ops[group_start..], root_h)?;
    let mut child_spans = Vec::new();
    if children.len() > 1 && (opacity < 1. || isolation == Isolation::Isolate) {
        fit::reserve(
            &mut child_spans,
            children.len(),
            "captured group child spans",
        )?;
    }
    let entry_slot = if let Some(context) = pick_ref {
        let panel_path = context.active_panel;
        let group_ref = captured_reference(context, mount, parent_id, el, layer, layer_scales);
        let group_name: Option<std::sync::Arc<str>> = el.name.as_deref().map(std::sync::Arc::from);
        fit::reserve_growth(drawn_entries, 1, "authored drawn group entries")?;
        let entry_slot = drawn_entries.len();
        drawn_entries.push(crate::elements::drawn::DrawnEntry::owned(
            group_ref,
            group_name,
            panel_path.clone(),
            layer.y_axis.clone().or_else(|| layer.x_axis.clone()),
            Vec::new(),
            Vec::new(),
            root_h,
        ));
        Some(entry_slot)
    } else {
        None
    };
    Ok(CapturedGroupFrame {
        el,
        children,
        next_child: 0,
        layout_plan,
        group_start,
        opacity,
        isolation,
        need_group,
        local_clipped,
        eff_tf,
        child_frame,
        ancestor_depth,
        scope_depth: scopes.open.len(),
        clip_depth: scopes.rects.len(),
        capturing_picks,
        child_in_local: in_local_symbol || el.at.is_some(),
        entry_slot,
        child_spans,
        active_child: None,
    })
}

fn finish_captured_group(
    frame: &CapturedGroupFrame<'_>,
    scopes: &CaptureScopes,
    path: &[usize],
    drawn_entries: &mut [crate::elements::drawn::DrawnEntry],
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    for _ in 0..frame.local_clipped {
        ops.push(DrawOp::EndClip);
    }
    if frame.need_group {
        ops.push(DrawOp::EndGroup);
    }
    let Some(entry_slot) = frame.entry_slot else {
        return Ok(());
    };
    if frame.child_spans.len() >= 2
        && !scopes
            .open
            .iter()
            .any(|op| matches!(op, DrawOp::BeginGroup { opacity, .. } if *opacity <= 0.))
    {
        let (group_ref, group_name) = {
            let entry = &drawn_entries[entry_slot];
            (entry.reference.clone(), entry.name.clone())
        };
        for i in 0..frame.child_spans.len() {
            crate::operation::check()?;
            let mut jointly_coupled = false;
            for j in 0..frame.child_spans.len() {
                if j.is_multiple_of(64) {
                    crate::operation::check()?;
                }
                if i == j {
                    continue;
                }
                if crate::elements::drawn::rects_overlap(
                    frame.child_spans[i].1,
                    frame.child_spans[j].1,
                ) && (frame.opacity < 1.0
                    || frame.child_spans[i].2 != BlendMode::Normal
                    || frame.child_spans[j].2 != BlendMode::Normal)
                {
                    jointly_coupled = true;
                    break;
                }
            }
            if jointly_coupled {
                for (offset, entry) in drawn_entries[frame.child_spans[i].0.clone()]
                    .iter_mut()
                    .enumerate()
                {
                    if offset.is_multiple_of(64) {
                        crate::operation::check()?;
                    }
                    if entry.blocked_by_group.is_none() {
                        entry.blocked_by_group = Some((group_ref.clone(), group_name.clone()));
                    }
                }
            }
        }
    }
    let sole_group = matches!(frame.children, [child] if child.visible != Some(false) && child.get_elements().is_some());
    crate::elements::drawn::DrawnEntry::finish_group(
        &mut drawn_entries[entry_slot..],
        path,
        sole_group,
        || {
            captured_group_ops(
                &scopes.open[..frame.ancestor_depth],
                &ops[frame.group_start..],
                frame.capturing_picks,
            )
        },
    )?;
    if frame.el.name.is_some() {
        ops.push(DrawOp::Declaration(None));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits nested element groups iteratively without call-stack recursion while capturing DrawOps, PickFrame shapes, and DrawnEntry fragments"
)]
fn emit_element_captured(
    mount: ElementMount,
    parent_id: &crate::data::InstanceId,
    el_path: &[usize],
    el: &Element,
    layer: &AuthoredLayer,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    ancestor_scopes: &[DrawOp],
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    root_h: f64,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    pick_ref: Option<ElementScope<'_>>,
    capturing_picks: bool,
    custom_ordinal: &mut usize,
    in_local_symbol: bool,
    drawn_entries: &mut Vec<crate::elements::drawn::DrawnEntry>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    if el.visible == Some(false) {
        if let Some(context) = pick_ref {
            text::HiddenCapture::new(layer, mount, context, root_h, row_mask, theme, layer_scales)
                .record(el, parent_id, el_path, drawn_entries)?;
        }
        return Ok(());
    }
    if !matches!(el.kind, ElementKind::Group { .. }) {
        return emit_leaf_captured(
            mount,
            parent_id,
            el_path,
            el,
            layer,
            layer_scales,
            row_mask,
            inherited_tf,
            ancestor_scopes,
            frame,
            panel_clip,
            root_h,
            theme,
            request,
            scope,
            facet_cell,
            operation,
            pick_ref,
            capturing_picks,
            custom_ordinal,
            in_local_symbol,
            drawn_entries,
            ops,
        );
    }

    let mut path = el_path.to_vec();
    let mut scopes = CaptureScopes::default();
    scopes.extend(ancestor_scopes, root_h)?;
    let mut stack = Vec::new();
    fit::reserve_growth(&mut stack, 1, "authored group capture stack")?;
    stack.push(enter_captured_group(
        el,
        parent_id,
        layer,
        layer_scales,
        inherited_tf,
        &mut scopes,
        frame,
        panel_clip,
        root_h,
        capturing_picks,
        in_local_symbol,
        ops,
        mount.clone(),
        pick_ref,
        drawn_entries,
    )?);

    while let Some(top) = stack.last_mut() {
        crate::operation::check()?;
        scopes.restore(top);
        if let Some(active) = top.active_child.take() {
            path.pop();
            for _ in 0..active.viewport_clips {
                ops.push(DrawOp::EndClip);
            }
            top.record_child(&active, drawn_entries.len(), ops, &scopes, root_h)?;
        }

        let mut pushed_child = false;
        while top.next_child < top.children.len() {
            crate::operation::check()?;
            let child_idx = top.next_child;
            top.next_child += 1;
            let child = &top.children[child_idx];
            let mut placement_frame = top.child_frame;
            placement_frame.component_plan = None;
            if let Some(plan) = top.layout_plan {
                let Some((shift, child_plan)) = plan.placement_for_child(child_idx) else {
                    continue;
                };
                placement_frame.shift_component(shift, &top.eff_tf, top.child_in_local)?;
                if child.has_component_layout() {
                    placement_frame.component_plan = child_plan.nested_group_plan();
                } else if let Some(text) = child_plan.text_plan() {
                    placement_frame = placement_frame.with_component_text(Some(text));
                }
            }
            let span_start = drawn_entries.len();
            let op_start = ops.len();
            let viewport_clips = if top.layout_plan.is_some() {
                push_layout_child_viewport_clip(
                    child,
                    &top.eff_tf,
                    &placement_frame,
                    panel_clip,
                    ops,
                )?
            } else {
                0
            };
            scopes.extend(&ops[op_start..], root_h)?;
            fit::reserve_growth(&mut path, 1, "authored group path")?;
            path.push(child_idx);
            let active = ActiveCapturedChild {
                span_start,
                op_start,
                viewport_clips,
                blend: child.blend.unwrap_or(BlendMode::Normal),
            };
            if child.visible == Some(false) {
                if let Some(context) = pick_ref {
                    text::HiddenCapture::new(
                        layer,
                        mount.clone(),
                        context,
                        root_h,
                        row_mask,
                        theme,
                        layer_scales,
                    )
                    .record(child, &top.el.id, &path, drawn_entries)?;
                }
                path.pop();
                for _ in 0..viewport_clips {
                    ops.push(DrawOp::EndClip);
                }
                scopes.restore(top);
                top.record_child(&active, drawn_entries.len(), ops, &scopes, root_h)?;
                continue;
            }
            let child_capturing_picks = top.capturing_picks && top.opacity > 0.0;
            if matches!(child.kind, ElementKind::Group { .. }) {
                top.active_child = Some(active);
                let next_frame = enter_captured_group(
                    child,
                    &top.el.id,
                    layer,
                    layer_scales,
                    &top.eff_tf,
                    &mut scopes,
                    &placement_frame,
                    panel_clip,
                    root_h,
                    child_capturing_picks,
                    top.child_in_local,
                    ops,
                    mount.clone(),
                    pick_ref,
                    drawn_entries,
                )?;
                fit::reserve_growth(&mut stack, 1, "authored group capture stack")?;
                stack.push(next_frame);
                pushed_child = true;
                break;
            }
            emit_leaf_captured(
                mount.clone(),
                &top.el.id,
                &path,
                child,
                layer,
                layer_scales,
                row_mask,
                &top.eff_tf,
                &scopes.open,
                &placement_frame,
                panel_clip,
                root_h,
                theme,
                request,
                scope,
                facet_cell,
                operation,
                pick_ref,
                child_capturing_picks,
                custom_ordinal,
                top.child_in_local,
                drawn_entries,
                ops,
            )?;
            path.pop();
            for _ in 0..viewport_clips {
                ops.push(DrawOp::EndClip);
            }
            scopes.restore(top);
            top.record_child(&active, drawn_entries.len(), ops, &scopes, root_h)?;
        }

        if pushed_child {
            continue;
        }
        let finished = stack.pop().expect("non-empty capture stack");
        finish_captured_group(&finished, &scopes, &path, drawn_entries, ops)?;
    }
    Ok(())
}

// Several attached layers share one SVG annotation batch. Bind resources
// to their actual declaration before that batch is assembled.
fn record_asset_owner(
    op: &mut DrawOp,
    reference: &crate::elements::ElementRef,
    name: Option<&str>,
) {
    let bind = |view: &mut Arc<crate::composition::AssetView>| {
        Arc::make_mut(view).owner = Some(Arc::new(crate::composition::AssetOwner {
            reference: reference.clone(),
            name: name.map(Arc::from),
        }));
    };
    match op {
        DrawOp::Image(image) => bind(&mut image.resource),
        DrawOp::Path(path) => {
            let pen = path.stroke.as_mut();
            let (stroke, gap) =
                pen.map_or((None, None), |p| (Some(&mut p.paint), p.gap_paint.as_mut()));
            for paint in [path.fill.as_mut(), stroke, gap].into_iter().flatten() {
                if let CanonicalSvgPaint::Tile {
                    image_resource: Some(view),
                    ..
                } = paint
                {
                    bind(view);
                }
            }
        }
        _ => {}
    }
}

#[inline(never)]
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits one non-group element node while capturing DrawOps, PickFrame shapes, and DrawnEntry fragments"
)]
fn emit_leaf_captured(
    mount: ElementMount,
    parent_id: &crate::data::InstanceId,
    el_path: &[usize],
    el: &Element,
    layer: &AuthoredLayer,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    ancestor_scopes: &[DrawOp],
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    root_h: f64,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    pick_ref: Option<ElementScope<'_>>,
    capturing_picks: bool,
    custom_ordinal: &mut usize,
    in_local_symbol: bool,
    drawn_entries: &mut Vec<crate::elements::drawn::DrawnEntry>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let invisible_opacity = el.opacity.is_some_and(|o| o <= 0.0);
    // Unified single-pass O(n) emission for ALL authored elements across ordinary `Output`
    // and `PickFrame` — no fixed row cutoff and no quadratic per-row re-emission.
    begin_declaration(
        ops,
        el.name.as_deref(),
        pick_ref,
        &mount,
        Some(drawn_entries.len()),
    );
    let start = ops.len();
    let mut recorder = crate::elements::drawn_store::MemberSpanRecorder::default();
    let mut inner_bounds: Option<(usize, usize)> = None;
    emit_element(
        el,
        Some(layer),
        layer_scales,
        row_mask,
        inherited_tf,
        frame,
        panel_clip,
        theme,
        request,
        scope,
        facet_cell,
        operation,
        custom_ordinal,
        in_local_symbol,
        None,
        Some(&mut recorder),
        Some(&mut inner_bounds),
        ops,
    )?;
    let end = ops.len();
    if let Some(context) = pick_ref {
        let panel_path = context.active_panel;
        let decl_ref = captured_reference(context, mount, parent_id, el, layer, layer_scales);
        let layer_axis = layer.y_axis.clone().or_else(|| layer.x_axis.clone());
        let el_name: Option<std::sync::Arc<str>> = el.name.as_deref().map(std::sync::Arc::from);
        for op in &mut ops[start..end] {
            record_asset_owner(op, &decl_ref, el_name.as_deref().or(layer.name.as_deref()));
        }
        let (inner_start, inner_end) = inner_bounds.unwrap_or((start, end));
        let mut wrapper_ops = Vec::with_capacity(
            ancestor_scopes
                .len()
                .saturating_add(inner_start.saturating_sub(start)),
        );
        wrapper_ops.extend(ancestor_scopes.iter().cloned());
        if inner_start > start && inner_start <= end {
            wrapper_ops.extend(ops[start..inner_start].iter().cloned());
        }

        let connections = std::mem::take(&mut recorder.connections);
        let (mut member_spans, group_palette, member_palette, hidden_members) =
            recorder.into_parts();
        let pick_spans: Option<Vec<PickSpan>> = if capturing_picks {
            let mut spans = Vec::with_capacity(member_spans.len());
            let mut cursor = 0;
            let line = matches!(el.kind, ElementKind::Line { .. });
            // Anonymous routes have no address in the frozen group palette.
            // Their ink remains pickable as the declaration between keyed spans.
            for sp in &member_spans {
                let start = (sp.start as usize).saturating_sub(inner_start);
                if line && cursor < start {
                    spans.push(PickSpan {
                        start: cursor,
                        end: start,
                        slot: None,
                        row_id: None,
                        group: None,
                        member: None,
                        role: None,
                    });
                }
                cursor = (sp.end as usize).saturating_sub(inner_start);
                spans.push(PickSpan {
                    start,
                    end: cursor,
                    slot: sp.row_slot.map(|v| v as usize),
                    row_id: sp.row_id,
                    group: sp.group_id,
                    member: sp.member_id,
                    role: sp.role,
                });
            }
            if line && cursor < inner_end - inner_start {
                spans.push(PickSpan {
                    start: cursor,
                    end: inner_end - inner_start,
                    slot: None,
                    row_id: None,
                    group: None,
                    member: None,
                    role: None,
                });
            }
            Some(spans)
        } else {
            None
        };
        let pick_groups =
            capturing_picks.then(|| (Arc::clone(&group_palette), Arc::clone(&member_palette)));

        if invisible_opacity && el.kind.declared_text().is_none() {
            let el_ops =
                crate::elements::drawn::wrap_with_scopes(ancestor_scopes, &ops[start..end]);
            drawn_entries.push(crate::elements::drawn::DrawnEntry::owned(
                decl_ref.clone(),
                el_name,
                panel_path.clone(),
                layer_axis,
                el_path.to_vec(),
                el_ops,
                root_h,
            ));
        } else {
            let base_u32 = u32::try_from(inner_start)
                .map_err(|_| Error::Render("authored draw operation offset overflow".into()))?;
            for span in &mut member_spans {
                span.start = span.start.saturating_sub(base_u32);
                span.end = span.end.saturating_sub(base_u32);
            }
            let body_slice = if inner_start <= inner_end && inner_end <= end {
                &ops[inner_start..inner_end]
            } else {
                &ops[start..end]
            };
            let mut body_vec = Vec::new();
            body_vec.try_reserve_exact(body_slice.len()).map_err(|_| {
                Error::Render("unable to allocate frozen authored element ops".into())
            })?;
            body_vec.extend(body_slice.iter().cloned());
            let body_len = u32::try_from(body_vec.len())
                .map_err(|_| Error::Render("authored draw operation count overflow".into()))?;
            let (scopes, ancestor_scope) =
                crate::elements::drawn_store::ScopeTable::from_open_ops(&wrapper_ops)?;
            let indexed = Arc::new(crate::elements::drawn_store::IndexedDrawnOps::new(
                scopes,
                ancestor_scope,
                body_vec.into(),
                Arc::from([]),
                if body_len > 0 {
                    std::iter::once(0..body_len).collect()
                } else {
                    Box::new([])
                },
                Box::new([]),
                member_spans,
                group_palette,
                member_palette,
                root_h,
            ));
            drawn_entries.push(crate::elements::drawn::DrawnEntry::indexed(
                decl_ref.clone(),
                el_name,
                panel_path.clone(),
                layer_axis,
                el_path.to_vec(),
                indexed,
                root_h,
                None,
                hidden_members,
            ));
        }

        // Splice exact pick-owner scopes into `ops` only during `render_for_picking()`, AFTER
        // `DrawnEntry` captured clean pick-op-free geometry.
        if capturing_picks {
            if let Some(pick_arc) = operation.and_then(|op| op.pick_collector.as_ref()) {
                let is_row_pick = matches!(
                    &el.kind,
                    ElementKind::Point { x: None, y: None }
                        | ElementKind::Bracket { .. }
                        | ElementKind::Segment { .. }
                        | ElementKind::Arc { .. }
                        | ElementKind::Curve { .. }
                        | ElementKind::Crossbar { .. }
                        | ElementKind::Markers { .. }
                        | ElementKind::Text { .. }
                        | ElementKind::Custom {
                            scope: CustomElementScope::Row,
                            ..
                        }
                );
                let is_group_pick = label_ops::repeated(el)
                    || matches!(el.kind, ElementKind::Ribbon { .. })
                    || matches!(el.kind, ElementKind::Line { .. })
                    || matches!(
                        &el.kind,
                        ElementKind::Custom {
                            scope: CustomElementScope::Group,
                            ..
                        }
                    );
                let mut spliced = false;
                if is_row_pick && !invisible_opacity {
                    if let Some(spans) = &pick_spans {
                        if spans.iter().any(|s| s.slot.is_some()) {
                            let mut row_owner: std::collections::HashMap<
                                (usize, Option<crate::elements::ElementRole>),
                                u32,
                            > = std::collections::HashMap::new();
                            let mut tagged = Vec::with_capacity(spans.len());
                            if let Ok(mut guard) = pick_arc.lock() {
                                for &PickSpan {
                                    start: rs,
                                    end: re,
                                    slot: rslot,
                                    row_id: rid,
                                    member,
                                    group,
                                    role: span_role,
                                } in spans
                                {
                                    let Some(row_idx) = rslot else {
                                        continue;
                                    };
                                    let oid = if let Some(&existing) =
                                        row_owner.get(&(row_idx, span_role))
                                    {
                                        existing
                                    } else {
                                        let resolved_id = rid
                                            .or_else(|| {
                                                if let ElementKind::Markers {
                                                    source_rows: Some(sr),
                                                    ..
                                                } = &el.kind
                                                {
                                                    sr.get(row_idx)
                                                } else {
                                                    None
                                                }
                                            })
                                            .or_else(|| {
                                                layer
                                                    .source_rows
                                                    .as_ref()
                                                    .and_then(|sr| sr.get(row_idx))
                                            });
                                        let coord_at = |vals: &crate::data::AxisValues| {
                                            use crate::coordinates::DataCoordinate;
                                            match vals {
                                                crate::data::AxisValues::Numeric(nv) => {
                                                    DataCoordinate::numeric(
                                                        crate::coordinates::NumericCoordinate(
                                                            nv.get(row_idx).flatten()?,
                                                            nv.get_unit().cloned(),
                                                        ),
                                                    )
                                                    .ok()
                                                }
                                                crate::data::AxisValues::Date(dv) => {
                                                    Some(DataCoordinate::date(
                                                        dv.get(row_idx).flatten()?,
                                                    ))
                                                }
                                                crate::data::AxisValues::Instant(tv) => {
                                                    Some(DataCoordinate::instant(
                                                        tv.get(row_idx).flatten()?.clone(),
                                                    ))
                                                }
                                                crate::data::AxisValues::Duration(duv) => {
                                                    Some(DataCoordinate::duration(
                                                        duv.get(row_idx).flatten()?,
                                                    ))
                                                }
                                                crate::data::AxisValues::Category(cv) => {
                                                    Some(DataCoordinate::key(cv.key_at(row_idx)?))
                                                }
                                                crate::data::AxisValues::Keys(kv) => {
                                                    Some(DataCoordinate::key(
                                                        kv.get(row_idx).flatten()?.clone(),
                                                    ))
                                                }
                                            }
                                        };
                                        let (x_src, y_src) = match &el.kind {
                                            ElementKind::Markers { x, y, .. } => (Some(x), Some(y)),
                                            ElementKind::Bracket { .. }
                                            | ElementKind::Segment { .. }
                                            | ElementKind::Curve { .. } => (None, None),
                                            _ => (layer.x.as_ref(), layer.y.as_ref()),
                                        };
                                        let data_pos = x_src
                                            .and_then(coord_at)
                                            .zip(y_src.and_then(coord_at))
                                            .map(|(x, y)| {
                                                crate::coordinates::DataPosition::new(x, y)
                                            });
                                        let row_ref = layer.original_record(row_idx).map(|slot| {
                                            resolved_id.map_or_else(
                                                || decl_ref.row_slot(slot),
                                                |id| decl_ref.row_id(id),
                                            )
                                        });
                                        let members = layer
                                            .mapped_result
                                            .as_ref()
                                            .map(|domain| domain.members(row_idx))
                                            .transpose()?
                                            .flatten();
                                        let row_sr = if let Some(relation) = &members {
                                            relation.aligned_row_ids()?
                                        } else {
                                            resolved_id
                                                .map(|id| crate::data::SourceRows::new([id]))
                                                .transpose()?
                                        };
                                        let member_key = match (member, &pick_groups) {
                                            (Some(id), Some((_, palette))) => {
                                                Some(palette[id as usize].clone())
                                            }
                                            _ => layer
                                                .mapped_result
                                                .as_ref()
                                                .map(|domain| domain.index_key(row_idx))
                                                .transpose()?,
                                        };
                                        let effective_role = span_role.unwrap_or_else(|| el.role());
                                        let effective_geom = match span_role {
                                            Some(crate::elements::ElementRole::MiddleLine) => {
                                                vec![crate::elements::GeometryKind::Segment]
                                            }
                                            Some(crate::elements::ElementRole::BoxBody) => {
                                                vec![crate::elements::GeometryKind::Polygon]
                                            }
                                            _ => geometry_kind_for_element(el),
                                        };
                                        let picked = crate::elements::PickedElement {
                                            placement_index: None,
                                            frame_id: crate::elements::FrameId::new(),
                                            panel: panel_path.clone(),
                                            layer_slot: decl_ref.layer_slot(),
                                            role: effective_role,
                                            geometry_kinds: effective_geom,
                                            declaration: Some(decl_ref.clone()),
                                            reference: row_ref,
                                            group_key: group
                                                .and_then(|id| {
                                                    pick_groups.as_ref()?.0.get(id as usize)
                                                })
                                                .cloned(),
                                            member_key,
                                            source_members: members,
                                            source_rows: row_sr,
                                            data_position: data_pos,
                                            draw_order: 0,
                                            ink_bounds: None,
                                            visible_bounds: None,
                                            parts: Vec::new(),
                                        };
                                        let Some(id) =
                                            guard.register_authored_owner(panel_path, picked)
                                        else {
                                            continue;
                                        };
                                        row_owner.insert((row_idx, span_role), id);
                                        id
                                    };
                                    tagged.push((rs, re, oid));
                                }
                            }
                            if !tagged.is_empty() {
                                splice_pick_owner_spans(ops, inner_start, inner_end, &tagged);
                                spliced = true;
                            }
                        }
                    }
                } else if is_group_pick && !invisible_opacity {
                    if let (Some(spans), Some((gpal, mpal))) = (&pick_spans, &pick_groups) {
                        if spans
                            .iter()
                            .any(|s| s.group.is_some() || s.member.is_some())
                        {
                            let band_members = layer
                                .mapped_result
                                .as_ref()
                                .map(crate::stats::results::MappedDomain::band_members)
                                .transpose()?
                                .flatten();
                            let band_rows = band_members
                                .as_ref()
                                .map(crate::data::SourceMembers::aligned_row_ids)
                                .transpose()?
                                .flatten();
                            let mut grp_owner = std::collections::HashMap::new();
                            let mut tagged = Vec::with_capacity(spans.len());
                            if let Ok(mut guard) = pick_arc.lock() {
                                for &PickSpan {
                                    start: rs,
                                    end: re,
                                    group: gid,
                                    member: mid,
                                    ..
                                } in spans
                                {
                                    let oid = if let Some(&existing) = grp_owner.get(&(gid, mid)) {
                                        existing
                                    } else {
                                        let member_key =
                                            mid.and_then(|i| mpal.get(i as usize)).cloned();
                                        let g_ref = if let Some(key) = &member_key {
                                            decl_ref.member(key.clone())
                                        } else {
                                            gid.and_then(|id| gpal.get(id as usize)).map_or_else(
                                                || decl_ref.clone(),
                                                |gk| decl_ref.group(gk.clone()),
                                            )
                                        };
                                        let mut picked = crate::elements::PickedElement {
                                            placement_index: None,
                                            frame_id: crate::elements::FrameId::new(),
                                            panel: panel_path.clone(),
                                            layer_slot: decl_ref.layer_slot(),
                                            role: el.role(),
                                            geometry_kinds: geometry_kind_for_element(el),
                                            declaration: Some(decl_ref.clone()),
                                            reference: Some(g_ref),
                                            group_key: gid
                                                .and_then(|i| gpal.get(i as usize))
                                                .cloned(),
                                            member_key,
                                            source_rows: band_rows.clone(),
                                            source_members: band_members.clone(),
                                            data_position: None,
                                            draw_order: 0,
                                            ink_bounds: None,
                                            visible_bounds: None,
                                            parts: Vec::new(),
                                        };
                                        if let Some(members) = connections.get(&picked.group_key) {
                                            members.attach(&mut picked);
                                        }
                                        let Some(id) =
                                            guard.register_authored_owner(panel_path, picked)
                                        else {
                                            continue;
                                        };
                                        grp_owner.insert((gid, mid), id);
                                        id
                                    };
                                    tagged.push((rs, re, oid));
                                }
                            }
                            if !tagged.is_empty() {
                                splice_pick_owner_spans(ops, inner_start, inner_end, &tagged);
                                spliced = true;
                            }
                        }
                    }
                }
                if !spliced && (layer_scales.is_some() || (!invisible_opacity && end > start)) {
                    let mut picked = crate::elements::PickedElement::authored(
                        panel_path,
                        decl_ref,
                        geometry_kind_for_element(el),
                        layer.source_rows.clone(),
                    );
                    if let Some(members) = connections.get(&None) {
                        members.attach(&mut picked);
                    }
                    if let Ok(mut guard) = pick_arc.lock() {
                        if let Some(oid) = guard.register_authored_owner(panel_path, picked) {
                            if !invisible_opacity && end > start && end <= ops.len() {
                                ops.insert(end, DrawOp::EndPickOwner);
                                ops.insert(start, DrawOp::BeginPickOwner(oid));
                            }
                        }
                    }
                }
            }
        }
        if el.name.is_some() {
            ops.push(DrawOp::Declaration(None));
        }
    }
    Ok(())
}

/// One resolved primary scatter observation ready for per-row vector emission and exact picking (`02`).
pub(crate) struct ScatterPointRecord {
    pub(crate) row_slot: usize,
    pub(crate) row_id: Option<usize>,
    pub(crate) group_key: Option<crate::data::GroupKey>,
    pub(crate) data_x: f64,
    pub(crate) data_y: f64,
    pub(crate) px: f64,
    pub(crate) py: f64,
    pub(crate) radius: f64,
    pub(crate) area_scaled: bool,
    pub(crate) rotation: Option<f64>,
    pub(crate) fill_rule: Option<FillRule>,
    pub(crate) blend: Option<BlendMode>,
    pub(crate) isolation: Option<Isolation>,
    pub(crate) color: Color,
    pub(crate) shape: PointShape,
    pub(crate) default_outline: Option<(Color, f64)>,
    pub(crate) outline_override: StyleOverride<Stroke>,
    pub(crate) effects: Vec<PathEffect>,
}

/// Build pass-major vector paths for styled/edited primary `Scatter` (`02` / `03` / `03a`).
/// Picking is derived directly from the winning replayed `TextReplayPlan` via `PrimaryOverrideBackend`.
#[expect(
    clippy::too_many_lines,
    reason = "emits per-point styled scatter paths in uniform or heterogeneous pass-major order"
)]
pub(crate) fn build_scatter_vector_ops(
    records: &[ScatterPointRecord],
    root_size: (f64, f64),
    projection: &Projection,
    theme: &ResolvedTheme,
) -> Result<Option<crate::elements::drawn_store::TaggedDrawOps>> {
    let frame = FrameContext::from_projection(projection, root_size.0, root_size.1);
    let tf = Transform2D::figure_px();

    // Fast path for uniform `effects` pass-major batching when all points share the exact same effects list.
    let all_same_effects = records
        .first()
        .is_none_or(|first| records.iter().all(|r| r.effects == first.effects));

    let mut row_to_pos: std::collections::HashMap<usize, (f64, f64)> =
        std::collections::HashMap::with_capacity(records.len());
    let mut prepared_all: Vec<PreparedShape> = Vec::with_capacity(records.len());
    for rec in records {
        row_to_pos.insert(rec.row_slot, (rec.data_x, rec.data_y));
        let cx = rec.px;
        let cy = root_size.1 - rec.py;
        let marker_path = build_marker_path_css(
            &rec.shape,
            cx,
            cy,
            rec.radius,
            rec.area_scaled,
            rec.rotation,
        )?;
        let (base_fill, base_stroke) = if rec.shape.is_stroke_only() {
            let sw = PointShape::builtin_stroke_width(rec.radius);
            let default_stroke = (rec.color.get_alpha() > 0.0 && sw > 0.0)
                .then(|| rec.shape.builtin_vector_stroke(rec.color, rec.radius))
                .transpose()?;
            let stroke = resolve_style_stroke(
                &rec.outline_override,
                default_stroke.as_ref(),
                &tf,
                &frame,
                theme,
            )?;
            (None, stroke)
        } else {
            let closed = marker_path.has_closed_contour();
            let base_fill = (closed && rec.color.get_alpha() > 0.0)
                .then_some(CanonicalSvgPaint::Solid(rec.color));
            let default_stroke = rec
                .default_outline
                .map(|(c, w)| Stroke::new(c, w))
                .transpose()?;
            let base_stroke = resolve_style_stroke(
                &rec.outline_override,
                default_stroke.as_ref(),
                &tf,
                &frame,
                theme,
            )?;
            (base_fill, base_stroke)
        };
        let fill_rule = rec.fill_rule.unwrap_or_else(|| marker_path.get_fill_rule());
        prepared_all.push(PreparedShape {
            path_css: ShapePath::Marker(
                marker_path,
                effect::marker_pass(&rec.effects, base_fill.as_ref(), base_stroke.as_ref()),
            ),
            base_fill,
            base_stroke,
            fill_rule,
            member: Some(
                crate::elements::drawn_store::ScatterPointMeta::row(rec.row_slot, rec.row_id)
                    .with_group(rec.group_key.clone())
                    .with_data_pos(Some((rec.data_x, rec.data_y))),
            ),
        });
    }

    let vector_ops = {
        let mut ops = Vec::new();
        let mut tagged_spans: Vec<crate::elements::drawn_store::TaggedOpSpan> = Vec::new();
        let has_blend_or_iso = records.iter().any(|r| {
            r.blend.is_some_and(|b| b != BlendMode::Normal)
                || r.isolation == Some(Isolation::Isolate)
        });
        if all_same_effects && !has_blend_or_iso {
            let eff = records.first().map_or(&[][..], |r| r.effects.as_slice());
            let mut rec_sink = crate::elements::drawn_store::MemberSpanRecorder::default();
            emit_shapes_pass_major(
                &prepared_all,
                effect::passes(eff).iter().enumerate(),
                &tf,
                &frame,
                theme,
                Some(&mut rec_sink),
                &mut ops,
            )?;
            for s in rec_sink.spans() {
                let slot_opt = s.row_slot.map(|v| v as usize);
                tagged_spans.push(crate::elements::drawn_store::TaggedOpSpan {
                    start: s.start,
                    end: s.end,
                    meta: crate::elements::drawn_store::ScatterPointMeta {
                        row_slot: slot_opt,
                        row_id: s.row_id,
                        group_key: s.group_id.and_then(|gid| rec_sink.group_key(gid).cloned()),
                        member_key: None,
                        data_pos: slot_opt.and_then(|idx| row_to_pos.get(&idx).copied()),
                        role: None,
                    },
                });
            }
        } else {
            // Pass-major across heterogeneous per-point effect stacks / blend groups.
            let max_passes = records
                .iter()
                .map(|r| r.effects.len().max(1))
                .max()
                .unwrap_or(0);
            for pass in 0..max_passes {
                for (rec, shape) in records.iter().zip(&prepared_all) {
                    let span_start = ops.len();
                    let blend = rec.blend.unwrap_or(BlendMode::Normal);
                    let iso = rec.isolation.unwrap_or(Isolation::Auto);
                    let wrap = blend != BlendMode::Normal || iso == Isolation::Isolate;
                    if wrap {
                        ops.push(DrawOp::BeginGroup {
                            opacity: 1.0,
                            blend,
                            isolation: iso,
                        });
                    }
                    if rec.effects.is_empty() {
                        if pass + 1 == max_passes {
                            emit_shapes_pass_major(
                                std::slice::from_ref(shape),
                                std::iter::once((0, &PathEffect::Normal)),
                                &tf,
                                &frame,
                                theme,
                                None,
                                &mut ops,
                            )?;
                        }
                    } else if let Some(fx) = rec.effects.get(pass) {
                        emit_shapes_pass_major(
                            std::slice::from_ref(shape),
                            std::iter::once((pass, fx)),
                            &tf,
                            &frame,
                            theme,
                            None,
                            &mut ops,
                        )?;
                    }
                    if wrap {
                        ops.push(DrawOp::EndGroup);
                    }
                    let span_end = ops.len();
                    if span_end > span_start {
                        if let (Some(meta), Ok(s32), Ok(e32)) = (
                            shape.member.clone(),
                            u32::try_from(span_start),
                            u32::try_from(span_end),
                        ) {
                            tagged_spans.push(crate::elements::drawn_store::TaggedOpSpan {
                                start: s32,
                                end: e32,
                                meta,
                            });
                        }
                    }
                }
            }
        }
        Some(crate::elements::drawn_store::TaggedDrawOps {
            ops,
            spans: tagged_spans,
        })
    };

    Ok(vector_ops)
}

fn push_clip(
    clip: &DataClip,
    default_tf: &Transform2D,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    ops: &mut Vec<DrawOp>,
) -> usize {
    match clip {
        DataClip::Visible => 0,
        DataClip::Panel => {
            if let Some(proj) = frame.projection {
                ops.push(DrawOp::BeginRectClip(panel_clip));
                if let Some(contour) = crate::orchestrator::coordinates_extras::projected_host_clip(
                    proj,
                    frame.figure_height,
                ) {
                    ops.push(DrawOp::BeginPathClip {
                        contour,
                        fill_rule: FillRule::EvenOdd,
                    });
                    2
                } else {
                    1
                }
            } else {
                0
            }
        }
        DataClip::Path { shape, transform } => {
            let tf = transform.as_ref().unwrap_or(default_tf);
            let mapped = project_path(shape, tf, frame);
            let contour = if mapped.is_empty() {
                // Explicit empty clip produces zero ink everywhere.
                crate::render::vector::FrozenPath::exact(mapped, "M 0 0 Z".to_owned())
            } else {
                mapped.into()
            };
            ops.push(DrawOp::BeginPathClip {
                contour,
                fill_rule: shape.get_fill_rule(),
            });
            1
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "emits one authored layer with full frame, clip, theme, and facet context"
)]
fn emit_authored_layer(
    layer: &AuthoredLayer,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let base_tf = layer_base_transform(layer, frame.projection.is_some());
    let clipped = push_clip(&layer.clip, &base_tf, frame, panel_clip, ops);
    let row_mask = path_text::row_mask(layer, layer_scales, facet_cell);
    let mut custom_ordinal = 0_usize;
    for element in &layer.elements {
        emit_element(
            element,
            Some(layer),
            layer_scales,
            row_mask.as_deref(),
            &base_tf,
            frame,
            panel_clip,
            theme,
            request,
            scope,
            facet_cell,
            operation,
            &mut custom_ordinal,
            false,
            None,
            None,
            None,
            ops,
        )?;
    }
    emit_default_layer_text(
        layer,
        row_mask.as_deref(),
        &base_tf,
        frame,
        theme,
        request,
        scope,
        ops,
    )?;
    for _ in 0..clipped {
        ops.push(DrawOp::EndClip);
    }
    Ok(())
}

enum ShapePath<'a> {
    Plain(Path2D),
    Marker(Path2D, Option<usize>),
    Branch(Box<guide::Branch>),
    Carrier(&'a path_text::gap::Route<'a>, &'static str),
}

impl ShapePath<'_> {
    fn original(&self) -> &Path2D {
        match self {
            Self::Plain(path) | Self::Marker(path, _) => path,
            Self::Branch(branch) => &branch.path,
            Self::Carrier(route, _) => &route.path,
        }
    }
}

/// Keep the original operand until the pass selects the actual stroke.
/// Arrowheads are separate shapes and never inherit a shaft's cuts.
struct PreparedShape<'a> {
    path_css: ShapePath<'a>,
    base_fill: Option<CanonicalSvgPaint>,
    base_stroke: Option<CanonicalSvgStroke>,
    fill_rule: FillRule,
    member: Option<crate::elements::drawn_store::ScatterPointMeta>,
}

// Pass-major emission interleaves rows and arrowheads. Only the original
// reserved shape can supply a stroke for its own member.
struct ReservedStroke<'a> {
    index: usize,
    route: &'a path_text::gap::Route<'a>,
    kind: &'static str,
    slot: Option<usize>,
    stroke: GapStroke,
}

impl ReservedStroke<'_> {
    fn context(&self, error: Error) -> Error {
        let kind = self.kind;
        if let Some(slot) = self.slot {
            error.with_prefix(&format!("native {kind} row_slot({slot})"))
        } else {
            error.with_prefix(&format!("native {kind}"))
        }
    }
}

fn authored_row_meta(
    layer: Option<&AuthoredLayer>,
    row_slot: usize,
) -> Option<crate::elements::drawn_store::ScatterPointMeta> {
    let l = layer?;
    let row_id = l.source_rows.as_ref().and_then(|sr| sr.get(row_slot));
    let gk = authored_row_group_key(l, row_slot);
    Some(crate::elements::drawn_store::ScatterPointMeta::row(row_slot, row_id).with_group(gk))
}

struct EmitGroupFrame<'a> {
    children: &'a [Element],
    next_child: usize,
    layout_plan: Option<&'a crate::layout::ComponentPlan>,
    need_group: bool,
    local_clipped: usize,
    inner_start: usize,
    eff_tf: Transform2D,
    child_frame: FrameContext<'a>,
    child_in_local: bool,
    active_viewport_clips: Option<usize>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "initializes one iterative emit-group frame with shared transform, clip, and plan state"
)]
fn enter_emit_group<'a>(
    el: &'a Element,
    layer: Option<&'a AuthoredLayer>,
    layer_scales: Option<&'a AuthoredLayerScaleContext<'a>>,
    inherited_tf: &Transform2D,
    frame: &FrameContext<'a>,
    panel_clip: PixelRect,
    in_local_symbol: bool,
    ops: &mut Vec<DrawOp>,
) -> Result<EmitGroupFrame<'a>> {
    let ElementKind::Group { children } = &el.kind else {
        return Err(Error::Render(
            "expected group element for emit frame".into(),
        ));
    };
    let opacity = el.opacity.unwrap_or(1.0);
    let blend = el.blend.unwrap_or(BlendMode::Normal);
    let isolation = el.isolation.unwrap_or(Isolation::Auto);
    let need_group = opacity < 1.0 || blend != BlendMode::Normal || isolation == Isolation::Isolate;
    if need_group {
        ops.push(DrawOp::BeginGroup {
            opacity,
            blend,
            isolation,
        });
    }
    let eff_tf = effective_element_transform(el, inherited_tf, in_local_symbol)?;
    let el_frame = frame_with_secondary_temporal(frame, &eff_tf);
    let local_clipped = match &el.clip {
        Some(clip) => push_clip(clip, &eff_tf, &el_frame, panel_clip, ops),
        None => 0,
    };
    let inner_start = ops.len();
    let layout_plan = component_group_plan(el, &el_frame)?;
    let child_frame = group_child_frame(
        el,
        &el_frame,
        layer_scales
            .zip(layer)
            .and_then(|(ctx, l)| ctx.lines.carriers.get(l)),
    );
    Ok(EmitGroupFrame {
        children,
        next_child: 0,
        layout_plan,
        need_group,
        local_clipped,
        inner_start,
        eff_tf,
        child_frame,
        child_in_local: in_local_symbol || el.at.is_some(),
        active_viewport_clips: None,
    })
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits nested element groups iteratively without call-stack recursion before delegating leaves"
)]
fn emit_element(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    custom_ordinal: &mut usize,
    in_local_symbol: bool,
    stamp_alpha: Option<f64>,
    member_recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    mut inner_bounds: Option<&mut Option<(usize, usize)>>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    if el.visible == Some(false) {
        return Ok(());
    }
    if !matches!(el.kind, ElementKind::Group { .. }) {
        return emit_leaf_element(
            el,
            layer,
            layer_scales,
            row_mask,
            inherited_tf,
            frame,
            panel_clip,
            theme,
            request,
            scope,
            facet_cell,
            operation,
            custom_ordinal,
            in_local_symbol,
            stamp_alpha,
            member_recorder,
            inner_bounds,
            ops,
        );
    }
    let mut stack = Vec::new();
    fit::reserve_growth(&mut stack, 1, "authored group emit stack")?;
    stack.push(enter_emit_group(
        el,
        layer,
        layer_scales,
        inherited_tf,
        frame,
        panel_clip,
        in_local_symbol,
        ops,
    )?);
    while let Some(top) = stack.last_mut() {
        if let Some(viewport_clips) = top.active_viewport_clips.take() {
            for _ in 0..viewport_clips {
                ops.push(DrawOp::EndClip);
            }
        }
        let mut pushed_child = false;
        while top.next_child < top.children.len() {
            crate::operation::check()?;
            let child_idx = top.next_child;
            top.next_child += 1;
            let child = &top.children[child_idx];
            let mut placement_frame = top.child_frame;
            placement_frame.component_plan = None;
            if let Some(plan) = top.layout_plan {
                let Some((shift, child_plan)) = plan.placement_for_child(child_idx) else {
                    continue;
                };
                placement_frame.shift_component(shift, &top.eff_tf, top.child_in_local)?;
                if child.has_component_layout() {
                    placement_frame.component_plan = child_plan.nested_group_plan();
                } else if let Some(text) = child_plan.text_plan() {
                    placement_frame = placement_frame.with_component_text(Some(text));
                }
            }
            let viewport_clips = if top.layout_plan.is_some() {
                push_layout_child_viewport_clip(
                    child,
                    &top.eff_tf,
                    &placement_frame,
                    panel_clip,
                    ops,
                )?
            } else {
                0
            };
            if child.visible == Some(false) {
                for _ in 0..viewport_clips {
                    ops.push(DrawOp::EndClip);
                }
                continue;
            }
            if matches!(child.kind, ElementKind::Group { .. }) {
                top.active_viewport_clips = Some(viewport_clips);
                let next = enter_emit_group(
                    child,
                    layer,
                    layer_scales,
                    &top.eff_tf,
                    &placement_frame,
                    panel_clip,
                    top.child_in_local,
                    ops,
                )?;
                fit::reserve_growth(&mut stack, 1, "authored group emit stack")?;
                stack.push(next);
                pushed_child = true;
                break;
            }
            emit_leaf_element(
                child,
                layer,
                layer_scales,
                row_mask,
                &top.eff_tf,
                &placement_frame,
                panel_clip,
                theme,
                request,
                scope,
                facet_cell,
                operation,
                custom_ordinal,
                top.child_in_local,
                stamp_alpha,
                None,
                None,
                ops,
            )?;
            for _ in 0..viewport_clips {
                ops.push(DrawOp::EndClip);
            }
        }
        if pushed_child {
            continue;
        }
        let finished = stack.pop().expect("non-empty emit stack");
        if stack.is_empty() {
            if let Some(slot) = inner_bounds.as_deref_mut() {
                *slot = Some((finished.inner_start, ops.len()));
            }
        }
        for _ in 0..finished.local_clipped {
            ops.push(DrawOp::EndClip);
        }
        if finished.need_group {
            ops.push(DrawOp::EndGroup);
        }
    }
    Ok(())
}

#[inline(never)]
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "dispatches all non-group ElementKind variants with shared transform, clip, composite, one-pass member tagging, and pass-major effect logic"
)]
fn emit_leaf_element(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    row_mask: Option<&[bool]>,
    inherited_tf: &Transform2D,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    facet_cell: Option<&crate::layout::FacetCell>,
    operation: Option<&crate::font::canonical::OperationContext>,
    custom_ordinal: &mut usize,
    in_local_symbol: bool,
    stamp_alpha: Option<f64>,
    mut member_recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    inner_bounds: Option<&mut Option<(usize, usize)>>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let resolved = local_leaf(el, theme);
    let el = resolved.as_ref();
    let point_alpha = el
        .local_record()
        .and_then(|record| record.point_alpha.as_ref())
        .and_then(crate::alpha::AlphaEncoding::get_fixed);
    if el.visible == Some(false) {
        return Ok(());
    }
    let opacity = el.opacity.unwrap_or(1.0);
    let blend = el.blend.unwrap_or(BlendMode::Normal);
    let isolation = el.isolation.unwrap_or(Isolation::Auto);
    let need_group = opacity < 1.0 || blend != BlendMode::Normal || isolation == Isolation::Isolate;
    if need_group {
        ops.push(DrawOp::BeginGroup {
            opacity,
            blend,
            isolation,
        });
    }

    let eff_tf = effective_element_transform(el, inherited_tf, in_local_symbol)?;
    let incoming_frame = frame;
    let el_frame = frame_with_secondary_temporal(frame, &eff_tf);
    let frame = &el_frame;

    // Apply element-level visual clip (in element's space unless clip has explicit transform).
    let local_clipped = match &el.clip {
        Some(clip) => push_clip(clip, &eff_tf, frame, panel_clip, ops),
        None => 0,
    };
    let inner_start = ops.len();

    let default_fill_color = Color::rgb(49, 104, 142);
    let default_stroke_color = Color::rgb(20, 40, 60);
    let row_allowed = |i: usize| row_mask.is_none_or(|m| m.get(i).copied().unwrap_or(false));

    let mut shapes = Vec::new();
    let mut bracket_labels = Vec::new();
    match &el.kind {
        ElementKind::Guide { guide } => {
            let (projection, forest_log) = guide_projection(
                guide,
                layer,
                frame,
                &eff_tf,
                layer_scales.map(|ctx| ctx.source),
            )?;
            let effective = if let Some(panel) = frame.frozen_panel {
                panel
                    .metadata
                    .measurement(&AxisRef::X)
                    .map(|m| &m.effective)
            } else {
                layer_scales.and_then(|ctx| ctx.source.payload.axes[0].effective_unit())
            };
            let line_width = guide
                .paints(theme, false)
                .1
                .map_or(0.0, |stroke| stroke.get_width());
            let margins = super::layers::scale_bar_margins(
                theme
                    .axes
                    .get_frame()
                    .or_else(|| theme.axes.get_cell_frame()),
                line_width,
            );
            let snapshot = super::layers::GuideSnapshot::measure(
                guide,
                &projection,
                forest_log,
                effective,
                margins,
            )?;
            if let Some(anchor) = snapshot.scale_label {
                let label = scale_bar::label(
                    el,
                    guide,
                    anchor,
                    super::layers::scale_bar_interior(panel_clip, margins),
                    frame,
                    request,
                    scope,
                )?;
                if let Some(ctx) = layer_scales {
                    ctx.guide_geometry
                        .borrow_mut()
                        .get_or_insert_with(GeometrySnapshot::new)
                        .text(label.placement, &label.plan, Some(panel_clip))?;
                }
                let size = label.plan.style.font_size;
                text::append(ops, member_recorder.as_deref_mut(), None, Some(label), size)?;
            }
            if let Some(ctx) = layer_scales {
                let mut ink = ctx.guide_geometry.borrow_mut();
                snapshot.record(
                    guide,
                    theme,
                    panel_clip,
                    ink.get_or_insert_with(GeometrySnapshot::new),
                )?;
            }
            let (fill, stroke) = guide.paints(theme, false);
            let base_fill = match &el.fill {
                StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                StyleOverride::Disabled => None,
                StyleOverride::Inherited => fill.map(CanonicalSvgPaint::Solid),
            };
            let base_stroke =
                resolve_style_stroke(&el.stroke, stroke.as_ref(), &eff_tf, frame, theme)?;
            let branches = guide::Branches::new(&projection)?;
            for piece in snapshot.pieces {
                let Some(path_css) =
                    branches.path(piece, guide.is_band(), &eff_tf, frame.figure_height)?
                else {
                    continue;
                };
                shapes.push(PreparedShape {
                    path_css,
                    base_fill: base_fill.clone(),
                    base_stroke: base_stroke.clone(),
                    fill_rule: el.fill_rule.unwrap_or(FillRule::NonZero),
                    member: None,
                });
            }
        }
        ElementKind::Point { x, y } => {
            let coords = resolve_xy_pairs(x.as_deref(), y.as_deref(), layer, frame);
            let default_r = el.point_radius.unwrap_or(3.5);
            let shape = el.point_shape.clone().unwrap_or(PointShape::Circle);
            let size_spec = layer.and_then(|l| l.point_size.as_ref());
            let size_domain = size_spec.map(|(vals, sc)| {
                layer_scales
                    .and_then(|ctx| ctx.shared_size_domain)
                    .or_else(|| sc.get_domain())
                    .or_else(|| {
                        crate::orchestrator::coordinates_extras::finite_numeric_domain(vals)
                    })
                    .unwrap_or((0.0, 1.0))
            });
            let color_spec = layer.and_then(|l| l.point_color.as_ref());
            let prepared_colors =
                PreparedRowColors::prepare(color_spec, layer, layer_scales, row_mask, theme)?;
            let outline = resolve_style_stroke(
                if matches!(el.point_outline, StyleOverride::Inherited) {
                    &el.stroke
                } else {
                    &el.point_outline
                },
                None,
                &eff_tf,
                frame,
                theme,
            )?;
            for (idx, pair) in coords.into_iter().enumerate() {
                if !row_allowed(idx) {
                    continue;
                }
                let member_ov = layer_scales
                    .and_then(|ctx| ctx.lines.members.resolve_row_override(&el.id, layer, idx))
                    .or_else(|| {
                        layer
                            .map_or(Some(idx), |l| l.original_record(idx))
                            .and_then(|slot| el.local_row(slot).cloned())
                    });
                if member_ov.as_ref().and_then(|m| m.visible) == Some(false) {
                    if let Some(rec) = member_recorder.as_deref_mut() {
                        let rid = layer
                            .and_then(|l| l.source_rows.as_ref())
                            .and_then(|sr| sr.get(idx));
                        rec.record_hidden_row(idx, rid);
                    }
                    continue;
                }
                let Some((sx, sy)) = pair else { continue };
                let Some((mut cx, mut cy)) = eff_tf.resolve_css((sx, sy), frame) else {
                    continue;
                };
                if let Some((ox, oy)) = member_ov.as_ref().and_then(|m| m.placement_offset) {
                    cx += ox;
                    cy += oy;
                }
                let mut r = if let (Some((vals, sc)), Some(dom)) = (size_spec, size_domain) {
                    vals.get(idx)
                        .flatten()
                        .filter(|v| v.is_finite())
                        .map_or(default_r, |v| sc.map(v, dom))
                } else {
                    default_r
                };
                if let Some(r_ov) = member_ov.as_ref().and_then(|m| m.point_size) {
                    if r_ov <= 0.0 {
                        continue;
                    }
                    r = r_ov;
                }
                if r == 0.0 {
                    continue;
                }
                let area_scaled =
                    size_spec.is_some_and(|(_, sc)| sc.mode() == crate::scales::SizeMode::Area);
                let row_shape = member_ov
                    .as_ref()
                    .and_then(|m| m.point_shape.as_ref())
                    .unwrap_or(&shape);
                let row_rot = member_ov.as_ref().and_then(|m| m.rotation).or(el.rotation);
                let marker_path =
                    build_marker_path_css(row_shape, cx, cy, r, area_scaled, row_rot)?;
                let fill_rule = member_ov
                    .as_ref()
                    .and_then(|m| m.fill_rule)
                    .or(el.fill_rule)
                    .unwrap_or_else(|| marker_path.get_fill_rule());
                let row_color = prepared_colors.color_at(idx);
                let stroke_only = row_shape.is_stroke_only();
                let closed = !stroke_only && marker_path.has_closed_contour();
                let mut base_fill = match &el.fill {
                    StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                    StyleOverride::Inherited if closed => Some(CanonicalSvgPaint::Solid(
                        row_color.unwrap_or(default_fill_color),
                    )),
                    StyleOverride::Disabled | StyleOverride::Inherited => None,
                };
                replace_solid_alpha(&mut base_fill, point_alpha);
                let mut row_stroke = if stroke_only
                    && outline.is_none()
                    && matches!(el.point_outline, StyleOverride::Inherited)
                    && matches!(el.stroke, StyleOverride::Inherited)
                {
                    let sw = PointShape::builtin_stroke_width(r);
                    if sw > 0.0 {
                        let mut c = row_color.unwrap_or(default_fill_color);
                        if let Some(a) = point_alpha {
                            c = c.with_alpha(a.clamp(0.0, 1.0));
                        }
                        let st = row_shape.builtin_vector_stroke(c, r)?;
                        resolve_style_stroke(
                            &StyleOverride::Inherited,
                            Some(&st),
                            &eff_tf,
                            frame,
                            theme,
                        )?
                    } else {
                        None
                    }
                } else {
                    outline.clone()
                };
                if let Some(mov) = &member_ov {
                    if let Some(c) = mov
                        .point_color
                        .as_ref()
                        .or(mov.fill_color.as_ref())
                        .and_then(ColorChannel::fixed_color)
                    {
                        if stroke_only {
                            if let Some(ref mut st) = row_stroke {
                                st.paint = CanonicalSvgPaint::Solid(c);
                            }
                        } else {
                            base_fill = Some(CanonicalSvgPaint::Solid(c));
                        }
                    }
                    if stroke_only {
                        if let (Some(a), Some(ref mut st)) =
                            (member_point_alpha(mov), &mut row_stroke)
                        {
                            if let CanonicalSvgPaint::Solid(ref mut c) = st.paint {
                                *c = c.with_alpha(a.clamp(0.0, 1.0));
                            }
                        }
                    } else {
                        replace_solid_alpha(&mut base_fill, member_point_alpha(mov));
                    }
                    if !matches!(mov.fill, StyleOverride::Inherited) {
                        base_fill = match &mov.fill {
                            StyleOverride::Set(paint) => {
                                Some(resolve_paint(paint, &eff_tf, frame, theme)?)
                            }
                            StyleOverride::Disabled => None,
                            StyleOverride::Inherited => unreachable!(),
                        };
                    }
                    if let Some(pattern) = &mov.fill_pattern {
                        base_fill = Some(resolve_paint(pattern, &eff_tf, frame, theme)?);
                    }
                    if !matches!(mov.stroke, StyleOverride::Inherited) {
                        row_stroke =
                            resolve_style_stroke(&mov.stroke, None, &eff_tf, frame, theme)?;
                    } else if !matches!(mov.point_outline, StyleOverride::Inherited) {
                        row_stroke =
                            resolve_style_stroke(&mov.point_outline, None, &eff_tf, frame, theme)?;
                    } else if !matches!(mov.outline, StyleOverride::Inherited) {
                        row_stroke =
                            resolve_style_stroke(&mov.outline, None, &eff_tf, frame, theme)?;
                    }
                    if let Some(ec) = mov.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                        let st = row_stroke.get_or_insert(CanonicalSvgStroke {
                            paint: CanonicalSvgPaint::Solid(ec),
                            width: 1.0,
                            dasharray: None,
                            dashoffset: 0.0,
                            gap_paint: None,
                            cap: LineCap::Butt,
                            join: LineJoin::Miter,
                            miter_limit: 4.0,
                        });
                        st.paint = CanonicalSvgPaint::Solid(ec);
                    }
                    if let Some(ew) = mov.edge_width {
                        if let Some(ref mut st) = row_stroke {
                            st.width = ew;
                        }
                    }
                    if let Some(ea) = mov
                        .edge_alpha
                        .as_ref()
                        .and_then(crate::alpha::AlphaEncoding::get_fixed)
                    {
                        if let Some(ref mut st) = row_stroke {
                            if let CanonicalSvgPaint::Solid(ref mut c) = st.paint {
                                *c = c.with_alpha(ea.clamp(0.0, 1.0));
                            }
                        }
                    }
                }
                if el.has_paint_mapping() {
                    let fallback = row_color.unwrap_or(default_fill_color);
                    let (mut baseline, skips) = paint_mapping::point_baseline(
                        el,
                        fallback,
                        member_ov.as_ref(),
                        stroke_only.then_some(fallback),
                    );
                    if let Some(alpha) = point_alpha {
                        baseline.fill = baseline
                            .fill
                            .map(|paint| paint_mapping::proportion_alpha(&paint, alpha));
                    }
                    let fill_alpha = member_ov
                        .as_ref()
                        .and_then(member_point_alpha)
                        .or_else(|| paint_mapping::element_fill_alpha(el))
                        .or(point_alpha);
                    let mapped = paint_mapping::evaluate_paint_mappings(
                        el,
                        layer,
                        layer_scales,
                        idx,
                        &baseline,
                        skips,
                        fill_alpha,
                        None,
                    )?;
                    if mapped.fill_mapped || mapped.point_mapped {
                        let paint = mapped
                            .point_color
                            .as_ref()
                            .or(mapped.fill.as_ref())
                            .expect("mapped paint");
                        let canonical = resolve_paint(paint, &eff_tf, frame, theme)?;
                        if stroke_only {
                            if let Some(st) = row_stroke.as_mut() {
                                st.paint = canonical;
                            } else {
                                row_stroke = Some(CanonicalSvgStroke {
                                    paint: canonical,
                                    width: 1.0,
                                    dasharray: None,
                                    dashoffset: 0.0,
                                    gap_paint: None,
                                    cap: LineCap::Butt,
                                    join: LineJoin::Miter,
                                    miter_limit: 4.0,
                                });
                            }
                        } else {
                            base_fill = Some(canonical);
                        }
                    }
                    if mapped.stroke_mapped {
                        let canonical = resolve_paint(
                            mapped.stroke.as_ref().expect("mapped stroke"),
                            &eff_tf,
                            frame,
                            theme,
                        )?;
                        if let Some(st) = row_stroke.as_mut() {
                            st.paint = canonical;
                        } else {
                            row_stroke = Some(CanonicalSvgStroke {
                                paint: canonical,
                                width: 1.0,
                                dasharray: None,
                                dashoffset: 0.0,
                                gap_paint: None,
                                cap: LineCap::Butt,
                                join: LineJoin::Miter,
                                miter_limit: 4.0,
                            });
                        }
                    }
                }
                replace_solid_alpha(&mut base_fill, stamp_alpha);
                if stroke_only {
                    if let (Some(a), Some(ref mut st)) = (stamp_alpha, &mut row_stroke) {
                        if let CanonicalSvgPaint::Solid(ref mut c) = st.paint {
                            *c = c.with_alpha(a.clamp(0.0, 1.0));
                        }
                    }
                }
                if let Some(opacity) = member_ov.as_ref().and_then(|edit| edit.opacity) {
                    let factor = opacity.clamp(0.0, 1.0);
                    if let Some(CanonicalSvgPaint::Solid(ref mut color)) = base_fill {
                        *color = color.with_alpha((color.get_alpha() * factor).clamp(0.0, 1.0));
                    }
                    if let Some(ref mut stroke) = row_stroke {
                        if let CanonicalSvgPaint::Solid(ref mut color) = stroke.paint {
                            *color = color.with_alpha((color.get_alpha() * factor).clamp(0.0, 1.0));
                        }
                    }
                }
                shapes.push(PreparedShape {
                    path_css: ShapePath::Marker(
                        marker_path,
                        effect::marker_pass(
                            &el.path_effects,
                            base_fill.as_ref(),
                            row_stroke.as_ref(),
                        ),
                    ),
                    base_fill,
                    base_stroke: row_stroke,
                    fill_rule,
                    member: if x.is_none() && y.is_none() {
                        let mut meta = authored_row_meta(layer, idx);
                        if let (Some(point), Some(domain)) =
                            (&mut meta, layer.and_then(|l| l.mapped_result.as_ref()))
                        {
                            point.member_key = domain.bin_key(idx)?;
                        }
                        meta
                    } else {
                        Some(crate::elements::drawn_store::ScatterPointMeta::row(
                            idx,
                            layer
                                .and_then(|l| l.source_rows.as_ref())
                                .and_then(|sr| sr.get(idx)),
                        ))
                    },
                });
            }
        }
        ElementKind::Line { .. } => {
            let default_stroke = Stroke::new(default_stroke_color, 1.5)?;
            let base_stroke =
                resolve_style_stroke(&el.stroke, Some(&default_stroke), &eff_tf, frame, theme)?;
            let width_spec = layer.and_then(|l| l.line_width.as_ref());
            let width_domain = width_spec.map(|(vals, sc)| {
                layer_scales
                    .and_then(|ctx| ctx.shared_line_width_domain)
                    .or_else(|| sc.get_domain())
                    .or_else(|| {
                        crate::orchestrator::coordinates_extras::finite_numeric_domain(vals)
                    })
                    .unwrap_or((0.0, 1.0))
            });
            let prepared_colors = PreparedRowColors::prepare(
                layer.and_then(|l| l.point_color.as_ref()),
                layer,
                layer_scales,
                row_mask,
                theme,
            )?;
            let inherit_stroke_color = matches!(el.stroke, StyleOverride::Inherited);
            let layer_groups = layer.is_some_and(crate::elements::ops::polyline::shared);
            polyline::visit(
                el,
                layer,
                layer_scales,
                row_mask,
                frame,
                &eff_tf,
                |route, rep_idx, key| {
                    let edit = key.as_ref().and_then(|key| {
                        let ctx = layer_scales?;
                        ctx.lines
                            .members
                            .group_edit(ctx.source, &el.id, &layer?.id, key, || layer_groups)
                    });
                    if edit.as_ref().and_then(|r| r.visible) == Some(false) {
                        if let (Some(rec), Some(key)) = (member_recorder.as_deref_mut(), key) {
                            rec.hidden_members.push(
                                crate::elements::drawn_store::HiddenMember::Selection(
                                    crate::elements::ElementSelection::Group(key),
                                ),
                            );
                        }
                        return Ok(());
                    }
                    let color = inherit_stroke_color
                        .then(|| prepared_colors.color_at(rep_idx))
                        .flatten();
                    let width = width_spec.zip(width_domain).and_then(|((vals, sc), dom)| {
                        let v = vals.get(rep_idx).flatten().filter(|v| v.is_finite())?;
                        Some(sc.map(v, dom))
                    });
                    let mut group_stroke = if let Some(rec) = edit.as_ref() {
                        let mut stroke = match &rec.stroke {
                            StyleOverride::Inherited => match &el.stroke {
                                StyleOverride::Inherited => {
                                    StyleOverride::Set(default_stroke.clone())
                                }
                                stroke => stroke.clone(),
                            },
                            stroke => stroke.clone(),
                        };
                        if matches!(rec.stroke, StyleOverride::Inherited) {
                            if let StyleOverride::Set(st) = &mut stroke {
                                if let Some(c) = color {
                                    *st = st.clone().paint(Paint::Solid(c));
                                }
                                if let Some(w) = width {
                                    *st = st.clone().width(w)?;
                                }
                            }
                        }
                        apply_stroke_fields(&mut stroke, rec);
                        resolve_style_stroke(&stroke, None, &eff_tf, frame, theme)?
                    } else {
                        base_stroke.clone().map(|mut st| {
                            if let Some(c) = color {
                                st.paint = CanonicalSvgPaint::Solid(c);
                            }
                            if let Some(w) = width {
                                st.width = w;
                                // Mapping replaces the resolved CSS width. Scale
                                // both the period and phase before splitting paints.
                                if let StyleOverride::Set(source) = &el.stroke {
                                    if source.get_pattern().dash_pattern().is_some() {
                                        (st.dasharray, st.dashoffset) =
                                            crate::render::vector::FrozenDashes::resolve(
                                                source.get_pattern(),
                                                w,
                                            );
                                    }
                                }
                            }
                            st
                        })
                    };
                    if el.has_paint_mapping() {
                        let fallback_color = color.unwrap_or(default_stroke_color);
                        let (baseline, skips) =
                            paint_mapping::line_baseline(el, fallback_color, edit.as_ref());
                        let stroke_alpha = edit
                            .as_ref()
                            .and_then(paint_mapping::record_stroke_alpha)
                            .or_else(|| paint_mapping::element_stroke_alpha(el));
                        let mapped = paint_mapping::evaluate_paint_mappings(
                            el,
                            layer,
                            layer_scales,
                            rep_idx,
                            &baseline,
                            skips,
                            None,
                            stroke_alpha,
                        )?;
                        if mapped.stroke_mapped {
                            let canonical = resolve_paint(
                                mapped.stroke.as_ref().expect("mapped stroke"),
                                &eff_tf,
                                frame,
                                theme,
                            )?;
                            if let Some(st) = group_stroke.as_mut() {
                                st.paint = canonical;
                            } else {
                                let stroke =
                                    Stroke::new(mapped.stroke.expect("mapped stroke"), 1.5)?;
                                group_stroke =
                                    Some(resolve_stroke(&stroke, &eff_tf, frame, theme)?);
                            }
                        }
                    }
                    let gap = layer_scales
                        .zip(layer)
                        .and_then(|(ctx, layer)| ctx.lines.gaps.line(layer, el, key.as_ref()));

                    let mapped = match gap {
                        Some(route) => ShapePath::Carrier(route, "polyline"),
                        None if route.projected => ShapePath::Plain(route.path.clone()),
                        None => ShapePath::Plain(
                            project_native_path(&route.path, &eff_tf, frame, NativeInk::Path)
                                .map_err(|e| e.with_prefix("native polyline"))?,
                        ),
                    };
                    if !mapped.original().is_empty() {
                        if !route.endpoints.is_empty()
                            && operation.is_some_and(|op| op.pick_collector.is_some())
                        {
                            if let (Some(recorder), Some(layer)) =
                                (member_recorder.as_deref_mut(), layer)
                            {
                                let members = crate::elements::picking::ConnectionMembers::new(
                                    route.endpoints.iter().copied(),
                                    key.as_ref(),
                                    layer.source_rows.as_ref(),
                                    layer.mapped_result.as_ref(),
                                    std::convert::identity,
                                    |_| Ok(None),
                                )?;
                                recorder.connections.insert(key.clone(), members);
                            }
                        }
                        let group_meta =
                            key.map(crate::elements::drawn_store::ScatterPointMeta::group);
                        shapes.push(PreparedShape {
                            path_css: mapped,
                            base_fill: None,
                            base_stroke: group_stroke,
                            fill_rule: FillRule::NonZero,
                            member: group_meta,
                        });
                    }
                    Ok(())
                },
            )?;
        }
        ElementKind::Bracket { .. }
        | ElementKind::Segment { .. }
        | ElementKind::Arc { .. }
        | ElementKind::Rects
        | ElementKind::Geometry {
            geometry:
                crate::elements::Geometry2D::Paths(_) | crate::elements::Geometry2D::Polygons(_),
        }
        | ElementKind::Curve { .. } => {
            record::prepare(
                el,
                layer,
                layer_scales,
                row_mask,
                &eff_tf,
                incoming_frame,
                theme,
                member_recorder.as_deref_mut(),
                &mut shapes,
                &mut bracket_labels,
            )?;
        }
        ElementKind::Path { .. } | ElementKind::Connector { .. } => {
            let path = el
                .get_path()
                .or_else(|| el.get_connector()?.resolved.as_ref())
                .ok_or_else(|| {
                    Error::Data(
                        "unresolved layout connector; use Placement::connector or add_connector"
                            .into(),
                    )
                })?;
            let gap = layer_scales
                .zip(layer)
                .and_then(|(s, l)| s.lines.gaps.route(l, el, None));
            let mapped = match gap {
                Some(route) => ShapePath::Carrier(route, "path"),
                None => ShapePath::Plain(
                    project_native_path(path, &eff_tf, frame, NativeInk::Path)
                        .map_err(|e| e.with_prefix("native path"))?,
                ),
            };
            if !mapped.original().is_empty() {
                let fill_rule = el.fill_rule.unwrap_or_else(|| path.get_fill_rule());
                let closed = path.has_closed_contour();
                let base_fill = match &el.fill {
                    StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                    StyleOverride::Inherited if closed => {
                        Some(CanonicalSvgPaint::Solid(default_fill_color))
                    }
                    StyleOverride::Disabled | StyleOverride::Inherited => None,
                };
                let default_st = (!closed)
                    .then(|| Stroke::new(default_stroke_color, 1.5))
                    .transpose()?;
                let base_stroke =
                    resolve_style_stroke(&el.stroke, default_st.as_ref(), &eff_tf, frame, theme)?;
                let arrow = el
                    .arrow
                    .filter(|_| !closed)
                    .map(|arrow| (arrow, arrow_tips(mapped.original())));
                shapes.push(PreparedShape {
                    path_css: mapped,
                    base_fill,
                    base_stroke: base_stroke.clone(),
                    fill_rule,
                    member: None,
                });
                if let Some((style, tips)) = arrow {
                    append_arrowheads(style, tips, base_stroke.as_ref(), None, &mut shapes)?;
                }
            }
        }
        ElementKind::Rect {
            x,
            y,
            width,
            height,
        } => {
            let raw = Path2D::rect(*x, *y, *width, *height)?;
            let mapped = project_path(&raw, &eff_tf, frame);
            let base_fill = match &el.fill {
                StyleOverride::Disabled => None,
                StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                StyleOverride::Inherited => Some(CanonicalSvgPaint::Solid(default_fill_color)),
            };
            let base_stroke = resolve_style_stroke(&el.stroke, None, &eff_tf, frame, theme)?;
            shapes.push(PreparedShape {
                path_css: ShapePath::Plain(mapped),
                base_fill,
                base_stroke,
                fill_rule: el.fill_rule.unwrap_or(FillRule::NonZero),
                member: None,
            });
        }
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
            let raw = geometry.to_path2d()?;
            let mapped = project_path(&raw, &eff_tf, frame);
            if !mapped.is_empty() {
                let fill_rule = el.fill_rule.unwrap_or_else(|| geometry.fill_rule());
                let base_fill = match &el.fill {
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                    StyleOverride::Inherited => Some(CanonicalSvgPaint::Solid(default_fill_color)),
                };
                let base_stroke = resolve_style_stroke(&el.stroke, None, &eff_tf, frame, theme)?;
                shapes.push(PreparedShape {
                    path_css: ShapePath::Plain(mapped),
                    base_fill,
                    base_stroke,
                    fill_rule,
                    member: None,
                });
            }
        }
        ElementKind::Crossbar { .. } => {
            crossbar::prepare(
                el,
                layer,
                layer_scales,
                row_mask,
                &eff_tf,
                frame,
                theme,
                default_fill_color,
                default_stroke_color,
                member_recorder.as_deref_mut(),
                &mut shapes,
            )?;
        }
        ElementKind::Ribbon { x, lower, upper } => {
            let triples = resolve_ribbon_rows(
                x.as_deref(),
                lower.as_deref(),
                upper.as_deref(),
                layer,
                frame,
            );
            let colors = if x.is_none() && matches!(el.fill, StyleOverride::Inherited) {
                PreparedRowColors::prepare(None, layer, layer_scales, row_mask, theme)?
            } else {
                PreparedRowColors::None
            };
            for track in ribbon::tracks(triples.len(), layer, row_mask)? {
                let Some(first) = track.rows.iter().copied().find(|&i| triples[i].is_some()) else {
                    continue;
                };
                let identity = track.identity(layer, first)?;
                let color = colors
                    .color_at(first)
                    .unwrap_or(default_fill_color)
                    .alpha(0.3)?;
                let (styled, member_record) =
                    ribbon::edited(el, layer, layer_scales, identity.as_ref(), theme, color);
                let styled = styled.as_ref();
                if styled.visible == Some(false) {
                    if let (Some(recorder), Some(key)) = (
                        member_recorder.as_deref_mut(),
                        identity.and_then(|m| m.member_key),
                    ) {
                        recorder.hidden_members.push(
                            crate::elements::drawn_store::HiddenMember::Selection(
                                crate::elements::ElementSelection::Member(key),
                            ),
                        );
                    }
                    continue;
                }
                let mut base_fill = match &styled.fill {
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(p) => Some(resolve_paint(p, &eff_tf, frame, theme)?),
                    StyleOverride::Inherited => Some(CanonicalSvgPaint::Solid(color)),
                };
                let mut base_stroke =
                    resolve_style_stroke(&styled.stroke, None, &eff_tf, frame, theme)?;
                if styled.has_paint_mapping() {
                    let (baseline, skips) =
                        paint_mapping::ribbon_baseline(styled, color, member_record.as_ref());
                    let fill_alpha = member_record
                        .as_ref()
                        .and_then(paint_mapping::record_fill_alpha)
                        .or_else(|| paint_mapping::element_fill_alpha(styled));
                    let stroke_alpha = member_record
                        .as_ref()
                        .and_then(paint_mapping::record_stroke_alpha)
                        .or_else(|| paint_mapping::element_stroke_alpha(styled));
                    let mapped = paint_mapping::evaluate_paint_mappings(
                        styled,
                        layer,
                        layer_scales,
                        first,
                        &baseline,
                        skips,
                        fill_alpha,
                        stroke_alpha,
                    )?;
                    if mapped.fill_mapped {
                        base_fill = mapped
                            .fill
                            .as_ref()
                            .map(|paint| resolve_paint(paint, &eff_tf, frame, theme))
                            .transpose()?;
                    }
                    if mapped.stroke_mapped {
                        let paint = mapped.stroke.expect("mapped stroke");
                        let canonical = resolve_paint(&paint, &eff_tf, frame, theme)?;
                        if let Some(st) = base_stroke.as_mut() {
                            st.paint = canonical;
                        } else {
                            let stroke = Stroke::new(paint, 1.5)?;
                            base_stroke = Some(resolve_stroke(&stroke, &eff_tf, frame, theme)?);
                        }
                    }
                }
                // A missing estimate opens a gap, even when the cells on both
                // sides belong to the same group.
                for rows in track
                    .rows
                    .split(|&i| triples[i].is_none())
                    .filter(|v| v.len() >= 2)
                {
                    let mut ring = Vec::new();
                    crate::data::source::reserve_source(
                        &mut ring,
                        rows.len()
                            .checked_mul(2)
                            .ok_or_else(|| Error::Render("band vertex count overflow".into()))?,
                    )?;
                    for &i in rows {
                        let (x, _, upper) = triples[i].expect("valid band row");
                        ring.push((x, upper));
                    }
                    for &i in rows.iter().rev() {
                        let (x, lower, _) = triples[i].expect("valid band row");
                        ring.push((x, lower));
                    }
                    ring.dedup();
                    if ring.first() == ring.last() {
                        ring.pop();
                    }
                    if ring.len() < 3 {
                        continue;
                    }
                    let raw = Path2D::from_points(ring, true)?;
                    let mapped = project_path(&raw, &eff_tf, frame);
                    shapes.push(PreparedShape {
                        path_css: ShapePath::Plain(mapped),
                        base_fill: base_fill.clone(),
                        base_stroke: base_stroke.clone(),
                        fill_rule: styled.fill_rule.unwrap_or(FillRule::NonZero),
                        member: identity.clone(),
                    });
                }
            }
        }
        ElementKind::Text {
            position: Some(_), ..
        } => {
            text::emit_panel(frame, member_recorder.as_deref_mut(), ops)?;
        }
        ElementKind::Text { text, .. } | ElementKind::PathText { text, .. } => {
            text::emit(
                el,
                text,
                layer,
                layer_scales,
                row_mask,
                &eff_tf,
                frame,
                panel_clip,
                request,
                scope,
                member_recorder.as_deref_mut(),
                ops,
            )?;
        }
        ElementKind::ImageAsset {
            asset,
            width,
            height,
            rendering,
        } => {
            let (w, h) = resolve_asset_dimensions(asset, *width, *height);
            if w > 0.0 && h > 0.0 {
                let frame_without_post = frame.without_post_affine();
                let anchor_css = if let Some((pt, at_tf)) = &el.at {
                    at_tf.resolve_css(*pt, &frame_without_post)
                } else {
                    eff_tf.resolve_css((0.0, 0.0), &frame_without_post)
                };
                if let Some((mut ax, mut ay)) = anchor_css {
                    if let Some((dx, dy)) = el.offset {
                        if el.at.is_some() {
                            ax += dx;
                            ay += dy;
                        }
                    }
                    let local_rect = crate::layout::Rect::new(0.0, 0.0, w, h)?;
                    let (ox, oy) = el.anchor.unwrap_or(Anchor::TopLeft).point(local_rect)?;
                    let resource = asset.inline_resource((w, h))?;
                    let (x, y, transform) = if let Some(post) = frame.post_affine {
                        let map = Affine2D::translate(ax - ox, ay - oy)?.then(post)?;
                        (0.0, 0.0, Some(map))
                    } else {
                        (ax - ox, ay - oy, None)
                    };
                    ops.push(DrawOp::Image(CanonicalInlineImage {
                        resource,
                        x,
                        y,
                        width: w,
                        height: h,
                        pixelated: *rendering == crate::composition::ImageRendering::CrispEdges,
                        transform,
                        deferred: None,
                    }));
                }
            }
        }
        ElementKind::PixelImage { pixels } => {
            if let Some(img) = emit_pixel_image(
                pixels,
                el,
                layer,
                layer_scales,
                &eff_tf,
                frame,
                panel_clip,
                theme,
            )? {
                ops.push(DrawOp::Image(img));
            }
        }
        ElementKind::Group { .. } => {}
        ElementKind::Markers {
            x,
            y,
            source_rows,
            symbol,
        } => {
            let n = x.len().min(y.len());
            let mut checked_stack = false;
            for i in 0..n {
                if !row_allowed(i) {
                    continue;
                }
                let (Some(xv), Some(yv)) = (
                    axis_coord(x, i, frame, true),
                    axis_coord(y, i, frame, false),
                ) else {
                    continue;
                };
                let Some(origin) = eff_tf.resolve_css((xv, yv), &frame.without_post_affine())
                else {
                    continue;
                };
                let sym_frame = frame.with_local_origin(origin);
                let sym_tf = if let Some(deg) = el.rotation {
                    if deg.abs() > 1e-12 {
                        Transform2D::local().before(Affine2D::rotate_degrees(deg)?)
                    } else {
                        Transform2D::local()
                    }
                } else {
                    Transform2D::local()
                };
                let m_start = ops.len();
                if !checked_stack {
                    super::RenderStack::ElementExpansion.check()?;
                    checked_stack = true;
                }
                let marker_row_id = source_rows.as_ref().and_then(|rows| rows.get(i));
                let member = layer_scales.and_then(|ctx| {
                    let members = &ctx.lines.members;
                    crate::elements::ops::authored_row_override_with_marker_id(
                        &members.member_overrides,
                        members.occurrence.as_ref(),
                        &el.id,
                        layer,
                        i,
                        marker_row_id,
                    )
                });
                let alpha = member
                    .as_ref()
                    .or_else(|| el.local_row(i))
                    .and_then(member_point_alpha)
                    .or(point_alpha)
                    .or(stamp_alpha);
                emit_element(
                    symbol,
                    None,
                    None,
                    None,
                    &sym_tf,
                    &sym_frame,
                    panel_clip,
                    theme,
                    request,
                    scope,
                    facet_cell,
                    operation,
                    custom_ordinal,
                    true,
                    alpha,
                    None,
                    None,
                    ops,
                )?;
                let m_end = ops.len();
                if let Some(rec) = member_recorder.as_deref_mut() {
                    let mut meta = authored_row_meta(layer, i).unwrap_or_else(|| {
                        crate::elements::drawn_store::ScatterPointMeta::row(i, marker_row_id)
                    });
                    if marker_row_id.is_some() {
                        meta.row_id = marker_row_id;
                    }
                    rec.push_range(m_start, m_end, &meta)?;
                }
            }
        }
        ElementKind::Custom {
            scope: custom_scope,
            ..
        } => {
            if let Some(layer) = layer {
                super::RenderStack::ElementExpansion.check()?;
                let expanded = expand_custom_element(
                    layer,
                    *custom_scope,
                    None,
                    row_mask,
                    facet_cell,
                    operation,
                    custom_ordinal,
                )?;
                for unit in expanded.iter() {
                    let u_start = ops.len();
                    for child in &unit.elements {
                        emit_element(
                            child,
                            Some(layer),
                            layer_scales,
                            None,
                            &eff_tf,
                            frame,
                            panel_clip,
                            theme,
                            request,
                            scope,
                            facet_cell,
                            operation,
                            custom_ordinal,
                            in_local_symbol,
                            stamp_alpha,
                            None,
                            None,
                            ops,
                        )?;
                    }
                    let u_end = ops.len();
                    if let Some(rec) = member_recorder.as_deref_mut() {
                        let meta = crate::elements::drawn_store::ScatterPointMeta {
                            row_slot: unit.row_slot,
                            row_id: unit.row_id,
                            group_key: unit.group_key.clone(),
                            member_key: None,
                            data_pos: None,
                            role: None,
                        };
                        rec.push_range(u_start, u_end, &meta)?;
                    }
                }
            }
        }
        ElementKind::Frozen { fragment } => {
            if !fragment.is_empty() {
                let shift = if let Some((pt, at_tf)) = &el.at {
                    if let Some((ax, ay)) = at_tf.resolve_css(*pt, frame) {
                        let (ox, oy) = el.offset.unwrap_or((0.0, 0.0));
                        let (fx, fy) = fragment.origin();
                        let local_rect = crate::layout::Rect::new(
                            0.0,
                            0.0,
                            fragment.width(),
                            fragment.height(),
                        )?;
                        let (anc_x, anc_y) =
                            el.anchor.unwrap_or(Anchor::TopLeft).point(local_rect)?;
                        Some((ax + ox - anc_x - fx, ay + oy - anc_y - fy))
                    } else {
                        None
                    }
                } else {
                    let (ox, oy) = el.offset.unwrap_or((0.0, 0.0));
                    let (lx, ly) = frame.local_origin;
                    let (sx, sy) = frame.local_shift;
                    if lx != 0.0 || ly != 0.0 {
                        let (fx, fy) = fragment.origin();
                        let local_rect = crate::layout::Rect::new(
                            0.0,
                            0.0,
                            fragment.width(),
                            fragment.height(),
                        )?;
                        let (anc_x, anc_y) =
                            el.anchor.unwrap_or(Anchor::TopLeft).point(local_rect)?;
                        Some((lx + ox + sx - anc_x - fx, ly + oy + sy - anc_y - fy))
                    } else {
                        Some((ox + sx, oy + sy))
                    }
                };
                if let Some((dx, dy)) = shift {
                    let y_shift = frame.figure_height - fragment.source_root_height;
                    if let Some(placed) = fragment.placed_fragment(dx, dy)? {
                        ops.push(DrawOp::Frozen(Arc::new(placed)));
                    } else {
                        for fop in fragment.ops.iter() {
                            match fop {
                                DrawOp::BeginRectClip(r) => {
                                    ops.push(DrawOp::BeginRectClip(PixelRect::new(
                                        r.x0 + dx,
                                        r.x1 + dx,
                                        r.y0 + y_shift - dy,
                                        r.y1 + y_shift - dy,
                                    )));
                                }
                                DrawOp::BeginPathClip { contour, fill_rule } => {
                                    let shifted = contour.translated(dx, dy);
                                    ops.push(DrawOp::BeginPathClip {
                                        contour: shifted,
                                        fill_rule: *fill_rule,
                                    });
                                }
                                DrawOp::Path(vp) => {
                                    let mut next = vp.clone();
                                    if dx != 0.0 || dy != 0.0 {
                                        next.contour = vp.contour.translated(dx, dy);
                                        if let Some(ref mut f) = next.fill {
                                            translate_canonical_paint(f, dx, dy);
                                        }
                                        if let Some(ref mut st) = next.stroke {
                                            translate_canonical_paint(&mut st.paint, dx, dy);
                                            if let Some(ref mut gp) = st.gap_paint {
                                                translate_canonical_paint(gp, dx, dy);
                                            }
                                        }
                                    }
                                    ops.push(DrawOp::Path(next));
                                }
                                DrawOp::Image(img) => {
                                    let mut next = img.clone();
                                    if let Some(mat) = next.transform {
                                        if let Ok(tr) =
                                            crate::coordinates::Affine2D::translate(dx, dy)
                                        {
                                            if let Ok(shifted) = mat.then(tr) {
                                                next.transform = Some(shifted);
                                            }
                                        }
                                    } else {
                                        next.x += dx;
                                        next.y += dy;
                                    }
                                    ops.push(DrawOp::Image(next));
                                }
                                DrawOp::Text { placed, fonts, .. } => {
                                    let source_fonts = fonts.clone().ok_or_else(|| {
                                    Error::Render(
                                        "frozen text capture: frozen text fragment is missing its retained font registry"
                                            .into(),
                                    )
                                })?;
                                    ops.push(DrawOp::Text {
                                        placed: placed.shifted(dx, y_shift - dy),
                                        capture: None,
                                        fonts: Some(source_fonts),
                                    });
                                }
                                DrawOp::Frozen(placed) => {
                                    ops.push(DrawOp::Frozen(Arc::new(placed.shifted(dx, dy)?)));
                                }
                                other => ops.push(other.clone()),
                            }
                        }
                    }
                }
            }
        }
    }

    // A stamped geometric symbol uses its own paint, with only its solid
    // fill alpha replaced. Point shapes have already applied their edits
    // before deriving marker effects.
    if stamp_alpha.is_some() && !matches!(el.kind, ElementKind::Point { .. }) {
        for shape in &mut shapes {
            replace_solid_alpha(&mut shape.base_fill, stamp_alpha);
        }
    }

    // Emit collected vector shapes in strict PASS-MAJOR `PathEffect` order (`03a`).
    if !shapes.is_empty() {
        emit_shapes_pass_major(
            &shapes,
            effect::passes(&el.path_effects).iter().enumerate(),
            &eff_tf,
            frame,
            theme,
            member_recorder.as_deref_mut(),
            ops,
        )?;
    }
    if !bracket_labels.is_empty() {
        bracket::emit(
            el,
            layer,
            bracket_labels,
            frame,
            request,
            scope,
            member_recorder,
            ops,
        )?;
    }
    let inner_end = ops.len();
    if let Some(slot) = inner_bounds {
        *slot = Some((inner_start, inner_end));
    }

    for _ in 0..local_clipped {
        ops.push(DrawOp::EndClip);
    }
    if need_group {
        ops.push(DrawOp::EndGroup);
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "resolves exact 3-corner affine, rotated/sheared, panel-clipped, and nonlinear PixelData placements"
)]
fn emit_pixel_image(
    pixels: &crate::elements::PixelData,
    el: &Element,
    layer: Option<&AuthoredLayer>,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    eff_tf: &Transform2D,
    frame: &FrameContext<'_>,
    panel_clip: PixelRect,
    theme: &ResolvedTheme,
) -> Result<Option<CanonicalInlineImage>> {
    use crate::coordinates::Affine2D;
    use crate::elements::ImageOrigin;

    let (ex0, ex1, ey0, ey1) = pixels.resolved_extent();
    if !ex0.is_finite() || !ex1.is_finite() || !ey0.is_finite() || !ey1.is_finite() {
        return Err(Error::Data(
            "PixelData extent coordinates must be finite".into(),
        ));
    }
    if (ex1 - ex0) == 0.0 || (ey1 - ey0) == 0.0 {
        return Ok(None);
    }
    let row0_at_ey1 =
        matches!(pixels.image_origin(), ImageOrigin::Upper) == eff_tf.y_increases_upward();
    let eff_clip = el.clip.as_ref().or_else(|| layer.map(|l| &l.clip));
    let clip_to_panel = eff_clip.is_none_or(|c| matches!(c, DataClip::Panel));
    let layer_scale = layer_scales.and_then(|s| s.continuous_color_scale.as_ref());

    // Nonlinear coordinate/axis resampling: compute visible CSS box (including geometric
    // probes for positive-domain scales such as log10 and inverse panel probes when zoomed
    // strictly inside the image extent), then back-project exact pixel centers once.
    if eff_tf.is_nonlinear_in(frame)
        && eff_tf.is_pure_data_space()
        && eff_tf.get_x_axis().is_none()
        && eff_tf.get_y_axis().is_none()
    {
        if let Some(proj) = frame.projection {
            let before_inv = match eff_tf.composed_before() {
                Some(b) => Some(b.inverse().ok_or_else(|| {
                    Error::Data("singular pre-projection Affine2D on nonlinear PixelData".into())
                })?),
                None => None,
            };
            let mut after = eff_tf.composed_after();
            let sample_axis = |a: f64, b: f64| -> Vec<f64> {
                const N: usize = 16;
                let mut pts = Vec::with_capacity(N + 1 + N);
                for i in 0..=N {
                    #[expect(clippy::cast_precision_loss, reason = "small fixed probe index <= 16")]
                    let t = i as f64 / N as f64;
                    pts.push(a + (b - a) * t);
                }
                let lo = a.min(b);
                let hi = a.max(b);
                if hi > 0.0 && lo <= 0.0 {
                    // Add positive interior log probes so negative/zero lower extent corner
                    // does not hide the valid positive portion on log scales.
                    let pos_lo = (hi * 1e-6).max(f64::MIN_POSITIVE);
                    let r = (hi / pos_lo).ln();
                    for i in 0..N {
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "small fixed probe index < 16"
                        )]
                        let t = i as f64 / N as f64;
                        pts.push(pos_lo * (r * t).exp());
                    }
                } else if lo > 0.0 && hi / lo > 4.0 {
                    let r = (hi / lo).ln();
                    for i in 1..N {
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "small fixed probe index < 16"
                        )]
                        let t = i as f64 / N as f64;
                        pts.push(lo * (r * t).exp());
                    }
                }
                pts
            };
            let xs = sample_axis(ex0, ex1);
            let ys = sample_axis(ey0, ey1);
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &x in &xs {
                for &y in &ys {
                    if let Some((cx, cy)) = eff_tf.resolve_css((x, y), frame) {
                        if cx.is_finite() && cy.is_finite() {
                            min_x = min_x.min(cx);
                            min_y = min_y.min(cy);
                            max_x = max_x.max(cx);
                            max_y = max_y.max(cy);
                        }
                    }
                }
            }
            {
                let pc = panel_clip;
                let p_left = pc.x0;
                let p_top = frame.figure_height - pc.y1;
                let p_w = (pc.x1 - pc.x0).max(0.0);
                let p_h = (pc.y1 - pc.y0).max(0.0);
                let after_inv_probe = after.and_then(Affine2D::inverse);
                for iy in 0..=8_u8 {
                    let ty = f64::from(iy) / 8.0;
                    let cy = p_top + ty * p_h;
                    for ix in 0..=8_u8 {
                        let tx = f64::from(ix) / 8.0;
                        let cx = p_left + tx * p_w;
                        let c = after_inv_probe.map_or((cx, cy), |inv| inv.apply((cx, cy)));
                        let py = frame.figure_height - c.1;
                        if let Ok(inv_res) = proj.unproject_2d(c.0, py) {
                            for raw in inv_res.points() {
                                let p = before_inv
                                    .map_or((raw[0], raw[1]), |binv| binv.apply((raw[0], raw[1])));
                                let u = (p.0 - ex0) / (ex1 - ex0);
                                let v = (p.1 - ey0) / (ey1 - ey0);
                                if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                                    min_x = min_x.min(cx);
                                    min_y = min_y.min(cy);
                                    max_x = max_x.max(cx);
                                    max_y = max_y.max(cy);
                                }
                            }
                        }
                    }
                }
            }
            if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite()
            {
                return Ok(None);
            }
            if let Some(deg) = el.rotation.filter(|d| d.is_finite() && *d != 0.0) {
                let cx = 0.5 * (min_x + max_x);
                let cy = 0.5 * (min_y + max_y);
                let rot = Affine2D::translate(-cx, -cy)?
                    .then(Affine2D::rotate_degrees(deg)?)?
                    .then(Affine2D::translate(cx, cy)?)?;
                let corners = [
                    rot.apply((min_x, min_y)),
                    rot.apply((max_x, min_y)),
                    rot.apply((max_x, max_y)),
                    rot.apply((min_x, max_y)),
                ];
                min_x = corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                min_y = corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                max_x = corners
                    .iter()
                    .map(|p| p.0)
                    .fold(f64::NEG_INFINITY, f64::max);
                max_y = corners
                    .iter()
                    .map(|p| p.1)
                    .fold(f64::NEG_INFINITY, f64::max);
                after = Some(match after {
                    Some(prev) => prev.then(rot)?,
                    None => rot,
                });
            }
            if clip_to_panel {
                let pc = panel_clip;
                let c_top = frame.figure_height - pc.y1;
                let c_bot = frame.figure_height - pc.y0;
                min_x = min_x.max(pc.x0);
                max_x = max_x.min(pc.x1);
                min_y = min_y.max(c_top);
                max_y = max_y.min(c_bot);
            }
            let bw = max_x - min_x;
            let bh = max_y - min_y;
            if bw <= 0.0 || bh <= 0.0 {
                return Ok(None);
            }
            let after_inv = match after {
                Some(a) => Some(a.inverse().ok_or_else(|| {
                    Error::Data("singular post-projection Affine2D on nonlinear PixelData".into())
                })?),
                None => None,
            };
            return pixels
                .encode_nonlinear_inline(
                    theme,
                    layer_scale,
                    min_x,
                    min_y,
                    bw,
                    bh,
                    frame.figure_height,
                    proj,
                    before_inv,
                    after_inv,
                    (ex0, ex1, ey0, ey1),
                    row0_at_ey1,
                )
                .map(Some);
        }
    }

    // Affine placement via three ordered extent corners: row-0 top-left, row-0 top-right,
    // and row-H bottom-left. Reversed axes, mirrored transforms, rotations, and shears
    // are represented directly with zero loss of orientation.
    let (y_row0, y_rowh) = if row0_at_ey1 { (ey1, ey0) } else { (ey0, ey1) };
    let (Some(mut p_tl), Some(mut p_tr), Some(mut p_bl)) = (
        eff_tf.resolve_css((ex0, y_row0), frame),
        eff_tf.resolve_css((ex1, y_row0), frame),
        eff_tf.resolve_css((ex0, y_rowh), frame),
    ) else {
        return Ok(None);
    };
    if let Some(deg) = el.rotation.filter(|d| d.is_finite() && *d != 0.0) {
        let cx = 0.5 * (p_tr.0 + p_bl.0);
        let cy = 0.5 * (p_tr.1 + p_bl.1);
        let rot = Affine2D::translate(-cx, -cy)?
            .then(Affine2D::rotate_degrees(deg)?)?
            .then(Affine2D::translate(cx, cy)?)?;
        p_tl = rot.apply(p_tl);
        p_tr = rot.apply(p_tr);
        p_bl = rot.apply(p_bl);
    }
    let u_vec = (p_tr.0 - p_tl.0, p_tr.1 - p_tl.1);
    let v_vec = (p_bl.0 - p_tl.0, p_bl.1 - p_tl.1);
    let det = u_vec.0 * v_vec.1 - u_vec.1 * v_vec.0;
    if !det.is_finite() || det.abs() <= 1e-18 {
        return Ok(None);
    }
    if u_vec.1.abs() <= 1e-12 && v_vec.0.abs() <= 1e-12 {
        let mut left = p_tl.0.min(p_tr.0);
        let mut top = p_tl.1.min(p_bl.1);
        let mut w = u_vec.0.abs();
        let mut h = v_vec.1.abs();
        let (mut u_start, mut u_span) = if u_vec.0 < 0.0 {
            (1.0, -1.0)
        } else {
            (0.0, 1.0)
        };
        let (mut v_start, mut v_span) = if v_vec.1 < 0.0 {
            (1.0, -1.0)
        } else {
            (0.0, 1.0)
        };
        if clip_to_panel {
            let pc = panel_clip;
            let c_top = frame.figure_height - pc.y1;
            let c_bot = frame.figure_height - pc.y0;
            let right = left + w;
            let bottom = top + h;
            let cl = left.max(pc.x0);
            let cr = right.min(pc.x1);
            let ct = top.max(c_top);
            let cb = bottom.min(c_bot);
            if cr <= cl || cb <= ct {
                return Ok(None);
            }
            if cl > left || cr < right {
                let t0 = (cl - left) / w;
                let t1 = (cr - left) / w;
                u_start += t0 * u_span;
                u_span *= t1 - t0;
                left = cl;
                w = cr - cl;
            }
            if ct > top || cb < bottom {
                let t0 = (ct - top) / h;
                let t1 = (cb - top) / h;
                v_start += t0 * v_span;
                v_span *= t1 - t0;
                top = ct;
                h = cb - ct;
            }
        }
        pixels
            .encode_affine_inline(
                theme,
                layer_scale,
                left,
                top,
                w,
                h,
                u_start,
                u_span,
                v_start,
                v_span,
                None,
            )
            .map(Some)
    } else {
        let edge_u = u_vec.0.hypot(u_vec.1);
        let edge_v = v_vec.0.hypot(v_vec.1);
        if !edge_u.is_finite() || !edge_v.is_finite() || edge_u <= 0.0 || edge_v <= 0.0 {
            return Ok(None);
        }
        let mat = Affine2D::matrix(
            u_vec.0 / edge_u,
            u_vec.1 / edge_u,
            v_vec.0 / edge_v,
            v_vec.1 / edge_v,
            p_tl.0,
            p_tl.1,
        )?;
        pixels
            .encode_affine_inline(
                theme,
                layer_scale,
                0.0,
                0.0,
                edge_u,
                edge_v,
                0.0,
                1.0,
                0.0,
                1.0,
                Some(mat),
            )
            .map(Some)
    }
}

fn emit_shapes_pass_major<'a>(
    shapes: &[PreparedShape<'_>],
    effects: impl Iterator<Item = (usize, &'a PathEffect)>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
    mut recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let mut reserved = shapes
        .iter()
        .enumerate()
        .filter_map(|(index, shape)| match shape.path_css {
            ShapePath::Carrier(route, kind) if route.reserved() => Some(ReservedStroke {
                index,
                route,
                kind,
                slot: shape.member.as_ref().and_then(|m| m.row_slot),
                stroke: GapStroke::default(),
            }),
            _ => None,
        })
        .collect::<Vec<_>>();
    for (pass_index, fx) in effects {
        let mut cuts = reserved.iter_mut().peekable();
        for (index, s) in shapes.iter().enumerate() {
            let cut = cuts.next_if(|c| c.index == index);
            let Some(mut pass) = effect::EffectPass::resolve(
                fx,
                s.base_fill.as_ref(),
                s.base_stroke.as_ref(),
                |p| resolve_paint(p, tf, frame, theme),
                |st| resolve_stroke(st, tf, frame, theme),
            )?
            else {
                continue;
            };
            let start = ops.len();
            let (clips, outline) = match &s.path_css {
                ShapePath::Branch(branch) => {
                    if let Some(stroke) = pass.stroke.as_mut().filter(|s| s.dasharray.is_some()) {
                        stroke.dashoffset -= branch.advance;
                    }
                    (branch.clips.as_slice(), branch.outline.as_ref())
                }
                _ => (&[][..], None),
            };
            ops.extend_from_slice(clips);
            let offset = fx.get_offset();
            let marker = matches!(s.path_css, ShapePath::Marker(_, Some(selected)) if pass_index == selected);
            let contour = || {
                effect::shifted(s.path_css.original(), offset).map(|p| {
                    if marker {
                        crate::render::vector::FrozenPath::marker(p.into_owned())
                    } else {
                        p.into_owned().into()
                    }
                })
            };
            if let Some(opacity) = pass.shadow_opacity {
                ops.push(DrawOp::BeginGroup {
                    opacity,
                    blend: BlendMode::Normal,
                    isolation: Isolation::Isolate,
                });
            }
            if pass.fill.is_some() && pass.stroke.is_some() && (cut.is_some() || outline.is_some())
            {
                ops.push(DrawOp::Path(CanonicalVectorPath {
                    contour: contour()?,
                    fill: pass.fill.take(),
                    fill_rule: s.fill_rule,
                    stroke: None,
                }));
            }
            if let (Some(cut), Some(stroke)) = (cut, pass.stroke.as_ref()) {
                cut.route
                    .stroke(offset, stroke, &mut cut.stroke, ops)
                    .map_err(|e| cut.context(e))?;
            } else {
                ops.push(DrawOp::Path(CanonicalVectorPath {
                    contour: match outline {
                        Some(path) if pass.stroke.is_some() => {
                            effect::shifted(path, offset)?.into_owned().into()
                        }
                        _ => contour()?,
                    },
                    fill: pass.fill,
                    fill_rule: s.fill_rule,
                    stroke: pass.stroke,
                }));
            }
            if pass.shadow_opacity.is_some() {
                ops.push(DrawOp::EndGroup);
            }
            ops.extend(clips.iter().map(|_| DrawOp::EndClip));
            if let (Some(rec), Some(meta)) = (recorder.as_deref_mut(), s.member.as_ref()) {
                rec.push_range(start, ops.len(), meta)?;
            }
        }
    }
    for cut in reserved {
        cut.stroke.require().map_err(|e| cut.context(e))?;
    }
    Ok(())
}

enum NativeInk<'a> {
    Path,
    DataCurve(Option<(ArrowEnds, &'a mut ArrowTips)>),
}

fn project_native_path(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    ink: NativeInk<'_>,
) -> Result<Path2D> {
    let Some(map) = tf.ink_map(frame)? else {
        return Ok(match ink {
            NativeInk::Path => project_path(path, tf, frame),
            NativeInk::DataCurve(tips) => record::point_projection(path, tf, frame, tips),
        });
    };
    let connector = match ink {
        NativeInk::Path => None,
        NativeInk::DataCurve(tips) => tips,
    };
    if !map.affine() || map.gaps(frame).iter().any(|g| !g.is_empty()) {
        return path_text::project_ink(path, tf, frame, &map, connector);
    }
    let mapped = project_affine(path, tf, frame, &map, |_| Ok(()))?;
    if let Some((_, tips)) = connector {
        *tips = arrow_tips(&mapped);
    }
    Ok(mapped)
}

fn project_affine(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &crate::coordinates::space::curve::CurveMap,
    record: impl FnMut(std::ops::Range<usize>) -> Result<()>,
) -> Result<Path2D> {
    // Match the guide's continuous component mapping on secondary axes:
    // point projection can also consult an unused primary component.
    path.try_map_affine(
        |p| {
            if map.uses_secondary() {
                map.point(p)
            } else {
                tf.resolve_css(p, frame)
                    .ok_or_else(|| Error::Render("cannot project native path coordinate".into()))
            }
        },
        record,
    )
}

fn project_path(path: &Path2D, tf: &Transform2D, frame: &FrameContext<'_>) -> Path2D {
    if tf.is_nonlinear_in(frame) {
        path.project_nonlinear(&|pt| tf.resolve_css(pt, frame), 0.15, 8)
    } else {
        path.map_affine(|pt| tf.resolve_css(pt, frame).unwrap_or(pt))
    }
}

pub(crate) fn build_marker_path_css(
    shape: &PointShape,
    cx: f64,
    cy: f64,
    r: f64,
    area_scaled: bool,
    rotation_deg: Option<f64>,
) -> Result<Path2D> {
    let mut path = match shape {
        PointShape::Path(custom) => {
            let scale = if area_scaled {
                let ref_area = custom.filled_area();
                if ref_area <= 1e-12 {
                    return Err(Error::Data(
                        "PointShape::Path with zero filled area requires explicit reference_area when scaled by SizeMode::Area"
                            .into(),
                    ));
                }
                (std::f64::consts::PI * r * r / ref_area).sqrt()
            } else {
                let ext = custom.max_axial_extent_from_origin();
                if ext > 1e-12 {
                    r / ext
                } else {
                    1.0
                }
            };
            custom.map_affine(|(lx, ly)| (cx + lx * scale, cy + ly * scale))
        }
        _ => shape
            .builtin_path(cx, cy, r)?
            .ok_or_else(|| Error::Render("point marker shape has no built-in path".into()))?,
    };
    if let Some(deg) = rotation_deg {
        if deg.abs() > 1e-12 {
            let rad = deg.to_radians();
            let (s, c) = rad.sin_cos();
            path = path.map_affine(|(x, y)| {
                let dx = x - cx;
                let dy = y - cy;
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            });
        }
    }
    Ok(path)
}

fn resolve_style_stroke(
    override_val: &StyleOverride<Stroke>,
    default_stroke: Option<&Stroke>,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<Option<CanonicalSvgStroke>> {
    match override_val {
        StyleOverride::Disabled => Ok(None),
        StyleOverride::Set(s) if s.is_invisible() => Ok(None),
        StyleOverride::Set(s) => Ok(Some(resolve_stroke(s, tf, frame, theme)?)),
        StyleOverride::Inherited => match default_stroke {
            Some(s) if !s.is_invisible() => Ok(Some(resolve_stroke(s, tf, frame, theme)?)),
            _ => Ok(None),
        },
    }
}

#[allow(dead_code, reason = "helper for solid-only stroke snapshots")]
fn resolve_stroke_simple(stroke: &Stroke) -> Option<CanonicalSvgStroke> {
    if stroke.is_invisible() {
        return None;
    }
    let paint = match stroke.get_paint() {
        Paint::Solid(c) => CanonicalSvgPaint::Solid(*c),
        _ => return None,
    };
    let (dasharray, dashoffset) =
        crate::render::vector::FrozenDashes::resolve(stroke.get_pattern(), stroke.get_width());
    let gap_paint = stroke
        .get_pattern()
        .get_gap_paint()
        .and_then(Paint::as_solid)
        .map(CanonicalSvgPaint::Solid);
    Some(CanonicalSvgStroke {
        paint,
        width: stroke.get_width(),
        dasharray,
        dashoffset,
        gap_paint,
        cap: stroke.get_cap(),
        join: stroke.get_join(),
        miter_limit: stroke.get_miter_limit(),
    })
}

pub(crate) fn resolve_stroke(
    stroke: &Stroke,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<CanonicalSvgStroke> {
    let mut width = stroke.get_width();
    if stroke.get_space() == StrokeSpace::Local {
        if let (Some(o), Some(ux), Some(uy)) = (
            tf.resolve_css((0.0, 0.0), frame),
            tf.resolve_css((1.0, 0.0), frame),
            tf.resolve_css((0.0, 1.0), frame),
        ) {
            let vx = (ux.0 - o.0, ux.1 - o.1);
            let vy = (uy.0 - o.0, uy.1 - o.1);
            let sx = vx.0.hypot(vx.1);
            let sy = vy.0.hypot(vy.1);
            if frame.post_affine.is_some() {
                let scale = sx.max(sy);
                let tolerance = 1e-12 * scale.max(1.0);
                let dot = vx.0 * vy.0 + vx.1 * vy.1;
                if !scale.is_finite()
                    || scale <= 0.0
                    || (sx - sy).abs() > tolerance
                    || dot.abs() > tolerance * scale.max(1.0)
                {
                    return Err(Error::Data(
                        "legend build key framing cannot exactly preserve a non-uniformly scaled StrokeSpace::Local stroke; use StrokeSpace::Screen or a uniform fit"
                            .into(),
                    ));
                }
            }
            let s = sx.max(sy);
            if s.is_finite() && s > 0.0 {
                width *= s;
            }
        }
    }
    let (dasharray, dashoffset) =
        crate::render::vector::FrozenDashes::resolve(stroke.get_pattern(), width);
    let gap_paint = stroke
        .get_pattern()
        .get_gap_paint()
        .map(|gp| resolve_paint(gp, tf, frame, theme))
        .transpose()?;
    Ok(CanonicalSvgStroke {
        paint: resolve_paint(stroke.get_paint(), tf, frame, theme)?,
        width,
        dasharray,
        dashoffset,
        gap_paint,
        cap: stroke.get_cap(),
        join: stroke.get_join(),
        miter_limit: stroke.get_miter_limit(),
    })
}

pub(crate) fn resolve_paint(
    paint: &Paint,
    _tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<CanonicalSvgPaint> {
    let post = frame.post_affine;
    let raw_frame = frame.without_post_affine();
    let coordinate_transform = |existing: Option<Affine2D>| -> Result<Option<Affine2D>> {
        match (existing, post) {
            (Some(tf), Some(affine)) => Ok(Some(tf.then(affine)?)),
            (None, Some(affine)) => Ok(Some(affine)),
            (existing, None) => Ok(existing),
        }
    };
    match paint {
        Paint::Solid(c) => Ok(CanonicalSvgPaint::Solid(*c)),
        Paint::Linear(g) => {
            let (p1, p2, user_space, transform) = match &g.space {
                PaintSpace::ObjectBoundingBox => (g.start, g.end, false, g.transform),
                PaintSpace::Coordinates(ptf) => (
                    ptf.resolve_css(g.start, &raw_frame).unwrap_or(g.start),
                    ptf.resolve_css(g.end, &raw_frame).unwrap_or(g.end),
                    true,
                    coordinate_transform(g.transform)?,
                ),
            };
            Ok(CanonicalSvgPaint::Linear {
                x1: p1.0,
                y1: p1.1,
                x2: p2.0,
                y2: p2.1,
                user_space,
                spread: g.spread,
                stops: g.stops.clone(),
                transform,
            })
        }
        Paint::Radial(g) => {
            let (center, r, focal, user_space, transform) = match &g.space {
                PaintSpace::ObjectBoundingBox => (g.center, g.radius, g.focal, false, g.transform),
                PaintSpace::Coordinates(ptf) => {
                    let c = ptf.resolve_css(g.center, &raw_frame).unwrap_or(g.center);
                    let edge = ptf
                        .resolve_css((g.center.0 + g.radius, g.center.1), &raw_frame)
                        .unwrap_or((c.0 + g.radius, c.1));
                    let f = g
                        .focal
                        .map(|fp| ptf.resolve_css(fp, &raw_frame).unwrap_or(fp));
                    (
                        c,
                        (edge.0 - c.0).hypot(edge.1 - c.1).max(1e-6),
                        f,
                        true,
                        coordinate_transform(g.transform)?,
                    )
                }
            };
            Ok(CanonicalSvgPaint::Radial {
                cx: center.0,
                cy: center.1,
                r,
                fx: focal.map(|f| f.0),
                fy: focal.map(|f| f.1),
                user_space,
                spread: g.spread,
                stops: g.stops.clone(),
                transform,
            })
        }
        Paint::Hatch(h) => Ok(CanonicalSvgPaint::Hatch {
            angle: h.angle,
            spacing: h.spacing,
            width: h.width,
            color: h.color,
            background: h.background,
            origin: h.origin,
            transform: post,
        }),
        Paint::Tile(t) => resolve_tile(t, post, Some(theme)),
    }
}

/// Primary marks have no enclosing authored theme or post-transform.
pub(crate) fn resolve_tile(
    tile: &crate::style::TilePaint,
    post: Option<Affine2D>,
    theme: Option<&ResolvedTheme>,
) -> Result<CanonicalSvgPaint> {
    let (origin, transform) = if let Some(affine) = post {
        let fwd = tile
            .transform
            .unwrap_or_else(Affine2D::identity)
            .then(Affine2D::translate(tile.origin.0, tile.origin.1)?)?;
        ((0.0, 0.0), Some(fwd.then(affine)?))
    } else {
        (tile.origin, tile.transform)
    };
    let mut paths = Vec::new();
    let image_resource = match &tile.source {
        TileSource::Image(asset) => Some(asset.inline_resource(tile.size)?),
        TileSource::Element(element) => {
            let fallback;
            let theme = if let Some(theme) = theme {
                theme
            } else {
                fallback = crate::Theme::publication().resolve()?;
                &fallback
            };
            let frame = FrameContext::local_only(tile.size.0, tile.size.1);
            collect_tile_paths(element, &frame, &Transform2D::local(), theme, &mut paths)?;
            None
        }
    };
    Ok(CanonicalSvgPaint::Tile {
        width: tile.size.0,
        height: tile.size.1,
        origin,
        transform,
        image_resource,
        paths,
    })
}

fn collect_tile_paths(
    el: &Element,
    tile_frame: &FrameContext<'_>,
    inherited_tf: &Transform2D,
    theme: &ResolvedTheme,
    out: &mut Vec<crate::render::vector::TileOp<CanonicalVectorPath>>,
) -> Result<()> {
    use crate::render::vector::TileOp;
    let mut open = 0usize;
    crate::elements::ops::visit_authored(
        std::slice::from_ref(el),
        (inherited_tf, 0usize),
        |el, (parent, depth)| {
            // Returning to a sibling closes just the scopes below its parent.
            out.extend((depth..open).map(|_| TileOp::End));
            open = depth;
            if el.visible == Some(false) || el.opacity == Some(0.) {
                return Ok(None);
            }
            // The cell owns one clip and an ordered list of draws. Flattening
            // child scopes into that list would change their painted coverage.
            if matches!(el.clip, Some(DataClip::Path { .. })) || el.viewport.is_some() {
                return Err(Error::Data(
                    "tile_element cannot freeze child clips or viewports".into(),
                ));
            }
            if el.arrow.is_some()
                || !matches!(el.path_effects.as_slice(), [] | [PathEffect::Normal])
            {
                return Err(Error::Data(
                    "tile_element cannot freeze arrows or path effects".into(),
                ));
            }
            if el.blend.is_some_and(|mode| mode != BlendMode::Normal) {
                return Err(Error::Data("tile_element cannot freeze blend modes".into()));
            }
            let transform = el.transform.as_ref().unwrap_or(parent);
            if transform.uses_data_x() || transform.uses_data_y() || el.at.is_some() {
                return Err(Error::Data(
                    "tile_element requires local coordinates".into(),
                ));
            }
            if let Some(alpha) = el.opacity.filter(|a| *a < 1.) {
                out.push(TileOp::Begin(alpha));
                open += 1;
            }
            if el.get_elements().is_some() {
                if el.offset.is_some() || el.component_layout.is_some() {
                    return Err(Error::Data(
                        "tile_element requires a local transform for group placement".into(),
                    ));
                }
                return Ok(Some((transform, open)));
            }
            let shifted = el
                .offset
                .map(|_| terminal_offset(el, transform.clone()))
                .transpose()?;
            collect_tile_leaf(
                el,
                tile_frame,
                shifted.as_ref().unwrap_or(transform),
                theme,
                TileOp::drawing(out),
            )?;
            Ok(None)
        },
    )?;
    out.extend((0..open).map(|_| TileOp::End));
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "handles all vector ElementKind variants inside Paint::Tile patterns"
)]
fn collect_tile_leaf(
    el: &Element,
    tile_frame: &FrameContext<'_>,
    eff_tf: &Transform2D,
    theme: &ResolvedTheme,
    out: &mut Vec<CanonicalVectorPath>,
) -> Result<()> {
    let push_mapped = |mapped: Path2D,
                       default_fill: bool,
                       default_stroke: bool,
                       fill_rule: FillRule,
                       out: &mut Vec<CanonicalVectorPath>|
     -> Result<()> {
        if mapped.is_empty() {
            return Ok(());
        }
        let f = match &el.fill {
            StyleOverride::Set(p) => Some(resolve_paint(p, eff_tf, tile_frame, theme)?),
            StyleOverride::Inherited if default_fill => {
                Some(CanonicalSvgPaint::Solid(Color::rgb(40, 40, 40)))
            }
            _ => None,
        };
        let def_st = default_stroke
            .then(|| Stroke::new(Color::rgb(40, 40, 40), 1.0))
            .transpose()?;
        let outline = if matches!(el.kind, ElementKind::Point { .. })
            && !matches!(el.point_outline, StyleOverride::Inherited)
        {
            &el.point_outline
        } else {
            &el.stroke
        };
        let st = resolve_style_stroke(outline, def_st.as_ref(), eff_tf, tile_frame, theme)?;
        out.push(CanonicalVectorPath {
            contour: mapped.into(),
            fill: f,
            fill_rule,
            stroke: st,
        });
        Ok(())
    };
    let push_path = |raw: &Path2D, fill, stroke, rule, out: &mut Vec<CanonicalVectorPath>| {
        push_mapped(
            project_path(raw, eff_tf, tile_frame),
            fill,
            stroke,
            rule,
            out,
        )
    };
    match &el.kind {
        ElementKind::Path { path } => {
            let closed = path.has_closed_contour();
            push_path(
                path,
                closed,
                !closed,
                el.fill_rule.unwrap_or_else(|| path.get_fill_rule()),
                out,
            )?;
        }
        ElementKind::Rect {
            x,
            y,
            width,
            height,
        } => {
            let path = Path2D::rect(*x, *y, *width, *height)?;
            push_path(&path, true, false, FillRule::NonZero, out)?;
        }
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
            let path = geometry.to_path2d()?;
            push_path(
                &path,
                true,
                false,
                el.fill_rule.unwrap_or_else(|| geometry.fill_rule()),
                out,
            )?;
        }
        ElementKind::Point {
            x: Some(xv),
            y: Some(yv),
        } => {
            let shape = el.point_shape.clone().unwrap_or(PointShape::Circle);
            let r = el.point_radius.unwrap_or(3.0);
            for (&px, &py) in xv.iter().zip(yv) {
                if let Some((cx, cy)) = eff_tf.resolve_css((px, py), tile_frame) {
                    let marker = build_marker_path_css(&shape, cx, cy, r, false, el.rotation)?;
                    let stroke_only = shape.is_stroke_only();
                    let closed = !stroke_only && marker.has_closed_contour();
                    let rule = el.fill_rule.unwrap_or_else(|| marker.get_fill_rule());
                    push_mapped(marker, closed, stroke_only, rule, out)?;
                }
            }
        }
        ElementKind::Line {
            x: Some(xv),
            y: Some(yv),
            ..
        } => {
            let pts: Vec<(f64, f64)> = xv
                .iter()
                .zip(yv)
                .filter_map(|(&x, &y)| (x.is_finite() && y.is_finite()).then_some((x, y)))
                .collect();
            if pts.len() >= 2 {
                let path = Path2D::from_points(pts, false)?;
                push_path(&path, false, true, FillRule::NonZero, out)?;
            }
        }
        ElementKind::Segment {
            x0: Some(a),
            y0: Some(b),
            x1: Some(c),
            y1: Some(d),
        } => {
            for (((&x0, &y0), &x1), &y1) in a.iter().zip(b).zip(c).zip(d) {
                let path = Path2D::from_points([(x0, y0), (x1, y1)], false)?;
                push_path(&path, false, true, FillRule::NonZero, out)?;
            }
        }
        ElementKind::Arc {
            cx: Some(cx),
            cy: Some(cy),
            radius: Some(r),
            start: Some(st),
            end: Some(en),
            is_sweep,
            unit,
        } => {
            for i in 0..cx
                .len()
                .min(cy.len())
                .min(r.len())
                .min(st.len())
                .min(en.len())
            {
                let ae = if *is_sweep {
                    ArcEnd::Sweep(en[i])
                } else {
                    ArcEnd::Stop(en[i])
                };
                let path = Path2D::arc((cx[i], cy[i]), r[i], st[i], ae, *unit)?;
                push_path(&path, false, true, FillRule::NonZero, out)?;
            }
        }
        ElementKind::Curve { .. } => {
            let count = record::count(el, None).ok_or_else(|| {
                Error::Data("tile_element requires explicit curve endpoints".into())
            })?;
            for slot in 0..count {
                crate::operation::check()?;
                if let Some(path) = record::source(el, None, tile_frame, eff_tf, slot, None)? {
                    let mapped = if record::in_css(el) {
                        path.into_owned()
                    } else {
                        project_path(&path, eff_tf, tile_frame)
                    };
                    push_mapped(mapped, false, true, FillRule::NonZero, out)?;
                }
            }
        }
        ElementKind::Ribbon {
            x: Some(xv),
            lower: Some(lv),
            upper: Some(uv),
        } => {
            let valid: Vec<(f64, f64, f64)> = xv
                .iter()
                .zip(lv)
                .zip(uv)
                .filter_map(|((&x, &l), &u)| {
                    (x.is_finite() && l.is_finite() && u.is_finite()).then_some((x, l, u))
                })
                .collect();
            if valid.len() >= 2 {
                let mut ring = Vec::with_capacity(valid.len() * 2);
                for &(x, _, u) in &valid {
                    ring.push((x, u));
                }
                for &(x, l, _) in valid.iter().rev() {
                    ring.push((x, l));
                }
                let path = Path2D::from_points(ring, true)?;
                push_path(&path, true, false, FillRule::NonZero, out)?;
            }
        }
        ElementKind::Text { .. } | ElementKind::PathText { .. } => {
            return Err(Error::Data(
                "tile_element cannot freeze text; supply a positioned outline path".into(),
            ));
        }
        ElementKind::ImageAsset { .. } | ElementKind::PixelImage { .. } => {
            return Err(Error::Data(
                "tile_element cannot freeze an embedded image; use tile_image for an image cell"
                    .into(),
            ));
        }
        _ => {
            return Err(Error::Data(
                "tile_element requires explicit local vector geometry".into(),
            ))
        }
    }
    Ok(())
}

fn translate_canonical_paint(paint: &mut CanonicalSvgPaint, dx: f64, dy: f64) {
    match paint {
        CanonicalSvgPaint::Solid(_) => {}
        CanonicalSvgPaint::Linear {
            x1,
            y1,
            x2,
            y2,
            user_space,
            transform,
            ..
        } => {
            if *user_space {
                if let Some(tf) = transform.as_mut() {
                    let [a, b, c, d, tx, ty] = tf.coeffs();
                    if let Ok(shifted) = Affine2D::matrix(a, b, c, d, tx + dx, ty + dy) {
                        *tf = shifted;
                    }
                } else {
                    *x1 += dx;
                    *y1 += dy;
                    *x2 += dx;
                    *y2 += dy;
                }
            }
        }
        CanonicalSvgPaint::Radial {
            cx,
            cy,
            fx,
            fy,
            user_space,
            transform,
            ..
        } => {
            if *user_space {
                if let Some(tf) = transform.as_mut() {
                    let [a, b, c, d, tx, ty] = tf.coeffs();
                    if let Ok(shifted) = Affine2D::matrix(a, b, c, d, tx + dx, ty + dy) {
                        *tf = shifted;
                    }
                } else {
                    *cx += dx;
                    *cy += dy;
                    if let Some(v) = fx.as_mut() {
                        *v += dx;
                    }
                    if let Some(v) = fy.as_mut() {
                        *v += dy;
                    }
                }
            }
        }
        CanonicalSvgPaint::Hatch {
            origin, transform, ..
        } => {
            if let Some(tf) = transform.as_mut() {
                let [a, b, c, d, tx, ty] = tf.coeffs();
                if let Ok(shifted) = Affine2D::matrix(a, b, c, d, tx + dx, ty + dy) {
                    *tf = shifted;
                }
            } else {
                origin.0 += dx;
                origin.1 += dy;
            }
        }
        CanonicalSvgPaint::Tile { origin, .. } => {
            origin.0 += dx;
            origin.1 += dy;
        }
    }
}

/// Translate one canonical vector path and its paint origins by `(dx, dy)`.
pub(crate) fn translate_canonical_vector_path(
    path: &CanonicalVectorPath,
    dx: f64,
    dy: f64,
) -> CanonicalVectorPath {
    let mut next = path.clone();
    if dx != 0.0 || dy != 0.0 {
        next.contour = path.contour.translated(dx, dy);
        if let Some(fill) = next.fill.as_mut() {
            translate_canonical_paint(fill, dx, dy);
        }
        if let Some(stroke) = next.stroke.as_mut() {
            translate_canonical_paint(&mut stroke.paint, dx, dy);
            if let Some(gap) = stroke.gap_paint.as_mut() {
                translate_canonical_paint(gap, dx, dy);
            }
        }
    }
    next
}

/// Translate canonical legend draw ops without changing geometry scale, stroke width, or paint transforms.
pub(crate) fn translate_legend_draw_ops(ops: &[DrawOp], dx: f64, dy: f64) -> Result<Vec<DrawOp>> {
    if ![dx, dy].into_iter().all(f64::is_finite) {
        return Err(Error::Render(
            "legend draw operand translation must be finite".into(),
        ));
    }
    let translation = Affine2D::translate(dx, dy)?;
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, ops.len())?;
    for op in ops {
        crate::operation::check()?;
        match op {
            DrawOp::BeginGroup {
                opacity,
                blend,
                isolation,
            } => out.push(DrawOp::BeginGroup {
                opacity: *opacity,
                blend: *blend,
                isolation: *isolation,
            }),
            DrawOp::EndGroup => out.push(DrawOp::EndGroup),
            DrawOp::BeginPathClip { contour, fill_rule } => {
                let shifted = contour.translated(dx, dy);
                out.push(DrawOp::BeginPathClip {
                    contour: shifted,
                    fill_rule: *fill_rule,
                });
            }
            DrawOp::EndClip => out.push(DrawOp::EndClip),
            DrawOp::Path(path) => {
                out.push(DrawOp::Path(translate_canonical_vector_path(path, dx, dy)));
            }
            DrawOp::Image(image) => {
                let mut next = image.clone();
                if dx != 0.0 || dy != 0.0 {
                    if let Some(mat) = next.transform {
                        next.transform = Some(mat.then(translation)?);
                    } else {
                        next.x += dx;
                        next.y += dy;
                    }
                }
                out.push(DrawOp::Image(next));
            }
            DrawOp::Declaration(_) | DrawOp::BeginPickOwner(_) | DrawOp::EndPickOwner => {}
            DrawOp::BeginRectClip(_) | DrawOp::Text { .. } | DrawOp::Frozen(_) => {
                return Err(Error::Render(
                    "legend build draw ops do not support this recorded operation".into(),
                ))
            }
        }
    }
    Ok(out)
}

#[allow(
    clippy::too_many_arguments,
    reason = "emits default per-row Layer::text labels when no empty Element::text template or custom callback is present"
)]
fn emit_default_layer_text(
    layer: &AuthoredLayer,
    row_mask: Option<&[bool]>,
    base_tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let Some(text_col) = &layer.text else {
        return Ok(());
    };
    if has_text_template_or_custom(layer) {
        return Ok(());
    }
    let resolved_frame = frame_with_secondary_temporal(frame, base_tf);
    let coords = resolve_xy_pairs(None, None, Some(layer), &resolved_frame);
    let style = &theme.typography.axes.tick_label;
    let n = coords.len().min(text_col.len());
    for (idx, pair) in coords.into_iter().take(n).enumerate() {
        if row_mask.is_some_and(|m| !m.get(idx).copied().unwrap_or(false)) {
            continue;
        }
        let Some((sx, sy)) = pair else { continue };
        let Some(label) = text_col.get(idx).flatten() else {
            continue;
        };
        if label.is_empty() {
            continue;
        }
        if let Some((ax, ay)) = base_tf.resolve_css((sx, sy), &resolved_frame) {
            let plan = fit::measured(fit::text(
                request,
                label,
                style,
                frame.figure_width.max(200.0),
                crate::text::TextAlignment::Center.into(),
                "authored layer text",
                scope,
            ))
            .map_err(|e| Error::Render(format!("layer text layout: {e:?}").into()))?;
            let pos_up = Point2D::new(ax, (frame.figure_height - ay) + 0.5 * plan.height() + 4.0);
            ops.push(DrawOp::Text {
                capture: None,
                placed: PlacedText {
                    plan: plan.without_analysis(),
                    placement: PlannedTextPlacement::middle(pos_up, TextAnchor::Middle, 0.0),
                },
                fonts: None,
            });
        }
    }
    Ok(())
}

/// Each end is independent: a domain cut can remove one original tip.
#[derive(Clone, Copy, Default)]
struct ArrowTips {
    start: Option<(kurbo::Point, kurbo::Vec2)>,
    end: Option<(kurbo::Point, kurbo::Vec2)>,
}

fn arrow_tips(path: &Path2D) -> ArrowTips {
    let distinct = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) > 1e-12;
    let mut cur: Option<(f64, f64)> = None;
    let mut first_seg: Option<((f64, f64), (f64, f64))> = None;
    let mut last_seg: Option<((f64, f64), (f64, f64))> = None;
    let mut record = |p0: (f64, f64), t_start: (f64, f64), t_end: (f64, f64), p1: (f64, f64)| {
        if first_seg.is_none() && distinct(p0, t_start) {
            first_seg = Some((p0, t_start));
        }
        if distinct(t_end, p1) {
            last_seg = Some((t_end, p1));
        }
    };
    for &cmd in path.commands() {
        match cmd {
            crate::elements::PathCommand::MoveTo(x, y) => {
                cur = Some((x, y));
            }
            crate::elements::PathCommand::LineTo(x, y) => {
                let p1 = (x, y);
                if let Some(p0) = cur {
                    record(p0, p1, p0, p1);
                }
                cur = Some(p1);
            }
            crate::elements::PathCommand::QuadTo(cx, cy, x, y) => {
                let c = (cx, cy);
                let p1 = (x, y);
                if let Some(p0) = cur {
                    let ts = if distinct(p0, c) { c } else { p1 };
                    let te = if distinct(c, p1) { c } else { p0 };
                    record(p0, ts, te, p1);
                }
                cur = Some(p1);
            }
            crate::elements::PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let c1 = (c1x, c1y);
                let c2 = (c2x, c2y);
                let p1 = (x, y);
                if let Some(p0) = cur {
                    let ts = if distinct(p0, c1) {
                        c1
                    } else if distinct(p0, c2) {
                        c2
                    } else {
                        p1
                    };
                    let te = if distinct(c2, p1) {
                        c2
                    } else if distinct(c1, p1) {
                        c1
                    } else {
                        p0
                    };
                    record(p0, ts, te, p1);
                }
                cur = Some(p1);
            }
            crate::elements::PathCommand::Arc(seg) => {
                let cubics = seg.to_cubics();
                for (p0, c1, c2, p1) in cubics {
                    let ts = if distinct(p0, c1) {
                        c1
                    } else if distinct(p0, c2) {
                        c2
                    } else {
                        p1
                    };
                    let te = if distinct(c2, p1) {
                        c2
                    } else if distinct(c1, p1) {
                        c1
                    } else {
                        p0
                    };
                    record(p0, ts, te, p1);
                }
                cur = Some(seg.point_at(1.0));
            }
            crate::elements::PathCommand::Close => {
                cur = None;
            }
        }
    }
    let tip = |(p, q)| {
        (
            kurbo::Point::from(p),
            kurbo::Point::from(p) - kurbo::Point::from(q),
        )
    };
    ArrowTips {
        start: first_seg.map(tip),
        end: last_seg.map(|(q, p)| tip((p, q))),
    }
}

/// Freeze the leader with the same pen and arrowhead construction as an
/// authored segment. The caller owns the observation tag and clip.
pub(crate) fn label_leader(
    endpoints: [(f64, f64); 2],
    stroke: &Stroke,
    arrow: Option<ArrowStyle>,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<Vec<DrawOp>> {
    let tf = Transform2D::figure_px();
    let pen = resolve_stroke(stroke, &tf, frame, theme)?;
    let mut ops = Vec::new();
    if pen.width == 0.
        || !(pen.paint.visible()
            || pen
                .gap_paint
                .as_ref()
                .is_some_and(CanonicalSvgPaint::visible))
    {
        return Ok(ops);
    }
    let path = Path2D::from_points(endpoints, false)?;
    let tips = arrow_tips(&path);
    let mut shapes = vec![PreparedShape {
        path_css: ShapePath::Plain(path),
        base_fill: None,
        base_stroke: Some(pen.clone()),
        fill_rule: FillRule::NonZero,
        member: None,
    }];
    if let Some(arrow) = arrow {
        append_arrowheads(arrow, tips, Some(&pen), None, &mut shapes)?;
    }
    emit_shapes_pass_major(
        &shapes,
        std::iter::once((0, &PathEffect::Normal)),
        &tf,
        frame,
        theme,
        None,
        &mut ops,
    )?;
    Ok(ops)
}
fn append_arrowheads(
    arrow: ArrowStyle,
    tips: ArrowTips,
    stroke: Option<&CanonicalSvgStroke>,
    member: Option<&crate::elements::drawn_store::ScatterPointMeta>,
    shapes: &mut Vec<PreparedShape>,
) -> Result<()> {
    if arrow.get_head() == ArrowHead::None {
        return Ok(());
    }
    let paint = stroke.map_or_else(
        || CanonicalSvgPaint::Solid(Color::rgb(20, 40, 60)),
        |s| s.paint.clone(),
    );
    let sw = stroke.map_or(1.5, |s| s.width);
    let len = arrow.get_length_px();
    let half_w = arrow.get_width_px() * 0.5;
    let mut emit_tip = |(tip, v): (kurbo::Point, kurbo::Vec2)| -> Result<()> {
        let tip: (f64, f64) = tip.into();
        let (dx, dy) = (v.x, v.y);
        let d = dx.hypot(dy);
        if d <= 1e-12 {
            return Ok(());
        }
        let ux = dx / d;
        let uy = dy / d;
        let nx = -uy;
        let ny = ux;
        let left = (
            tip.0 - ux * len + nx * half_w,
            tip.1 - uy * len + ny * half_w,
        );
        let right = (
            tip.0 - ux * len - nx * half_w,
            tip.1 - uy * len - ny * half_w,
        );
        match arrow.get_head() {
            ArrowHead::Filled => {
                let tri = Path2D::from_points([left, tip, right], true)?;
                shapes.push(PreparedShape {
                    path_css: ShapePath::Plain(tri),
                    base_fill: Some(paint.clone()),
                    base_stroke: None,
                    fill_rule: FillRule::NonZero,
                    member: member.cloned(),
                });
            }
            ArrowHead::Open => {
                let chev = Path2D::from_points([left, tip, right], false)?;
                shapes.push(PreparedShape {
                    path_css: ShapePath::Plain(chev),
                    base_fill: None,
                    base_stroke: Some(CanonicalSvgStroke {
                        paint: paint.clone(),
                        width: sw,
                        dasharray: None,
                        dashoffset: 0.0,
                        gap_paint: None,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }),
                    fill_rule: FillRule::NonZero,
                    member: member.cloned(),
                });
            }
            ArrowHead::None => {}
        }
        Ok(())
    };
    if matches!(arrow.get_ends(), ArrowEnds::End | ArrowEnds::Both) {
        if let Some(end) = tips.end {
            emit_tip(end)?;
        }
    }
    if matches!(arrow.get_ends(), ArrowEnds::Start | ArrowEnds::Both) {
        if let Some(start) = tips.start {
            emit_tip(start)?;
        }
    }
    Ok(())
}

fn axis_coord(
    values: &AxisValues,
    index: usize,
    frame: &FrameContext<'_>,
    is_x: bool,
) -> Option<f64> {
    let side = usize::from(!is_x);
    match values {
        AxisValues::Numeric(num) => num.get(index).flatten().filter(|v| v.is_finite()),
        AxisValues::Category(cat) => {
            let key = cat.key_values().key_at(index)?;
            if let Some(host_cats) = frame.host_categories[side] {
                return host_cats
                    .iter()
                    .find(|(hk, _)| hk == &key)
                    .map(|(_, pos)| *pos);
            }
            let mut seen: Vec<RawKey> = Vec::new();
            for i in 0..cat.len() {
                if let Some(k) = cat.key_values().key_at(i) {
                    if let Some(pos) = seen.iter().position(|s| s == &k) {
                        if i == index {
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "bounded category index"
                            )]
                            return Some(pos as f64);
                        }
                    } else {
                        let pos = seen.len();
                        seen.push(k);
                        if i == index {
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "bounded category index"
                            )]
                            return Some(pos as f64);
                        }
                    }
                }
            }
            None
        }
        AxisValues::Keys(keys) => {
            let key = keys.get(index).flatten()?;
            if let Some(host_cats) = frame.host_categories[side] {
                return host_cats
                    .iter()
                    .find(|(hk, _)| hk == key)
                    .map(|(_, pos)| *pos);
            }
            let mut seen: Vec<&RawKey> = Vec::new();
            for i in 0..keys.len() {
                if let Some(k) = keys.get(i).flatten() {
                    if let Some(pos) = seen.iter().position(|&s| s == k) {
                        if i == index {
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "bounded category index"
                            )]
                            return Some(pos as f64);
                        }
                    } else {
                        let pos = seen.len();
                        seen.push(k);
                        if i == index {
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "bounded category index"
                            )]
                            return Some(pos as f64);
                        }
                    }
                }
            }
            None
        }
        AxisValues::Date(dv) => {
            let raw = i128::from(dv.get(index).flatten()?.days_since_epoch());
            let temp = frame.host_temporal[side]?;
            if temp.kind != crate::coordinates::time::TemporalKind::Date {
                return None;
            }
            temp.to_display(raw).ok().filter(|v| v.is_finite())
        }
        AxisValues::Instant(tv) => {
            let raw = tv.get(index).flatten()?.unix_ns();
            let temp = frame.host_temporal[side]?;
            if temp.kind != crate::coordinates::time::TemporalKind::Instant {
                return None;
            }
            temp.to_display(raw).ok().filter(|v| v.is_finite())
        }
        AxisValues::Duration(duv) => {
            let raw = duv.get(index).flatten()?.nanoseconds();
            let temp = frame.host_temporal[side]?;
            if temp.kind != crate::coordinates::time::TemporalKind::Duration {
                return None;
            }
            temp.to_display(raw).ok().filter(|v| v.is_finite())
        }
    }
}

fn incompatible_authored_axis(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    side_name: &str,
    source_kind: crate::elements::overlay::AxisDomainKind,
    host_kind: crate::elements::overlay::AxisDomainKind,
) -> Error {
    Error::Data(
        format!(
            "incompatible {side_name}-axis domain for authored content on frozen supplier panel {:?}: source has {} {side_name}-axis, supplier has {} {side_name}-axis",
            captured.panel,
            source_kind.describe(),
            host_kind.describe(),
        )
        .into(),
    )
}

#[derive(Clone, Copy)]
struct AuthoredAxisInfo<'a> {
    kind: crate::elements::drawn::PanelAxisKind,
    temporal: Option<&'a crate::coordinates::time::PreparedTemporalAxis>,
    categories: Option<&'a crate::elements::projection::CategoryProjectionMetadata>,
}

fn authored_axis_info<'a>(
    captured: &'a crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'a>,
    side: usize,
    axis: &AxisRef,
) -> Result<AuthoredAxisInfo<'a>> {
    if selected.axes[side].axis == *axis {
        return Ok(AuthoredAxisInfo {
            kind: selected.axes[side].kind,
            temporal: selected.axes[side].temporal,
            categories: selected.axes[side].categories,
        });
    }
    let resolved = captured.resolve_axis(side, Some(axis))?;
    Ok(AuthoredAxisInfo {
        kind: resolved.kind,
        temporal: resolved.temporal,
        categories: resolved.categories,
    })
}

fn validate_authored_axis_metadata(side_name: &str, info: AuthoredAxisInfo<'_>) -> Result<()> {
    use crate::elements::drawn::PanelAxisKind;
    if matches!(info.kind, PanelAxisKind::Temporal(_)) && info.temporal.is_none() {
        return Err(Error::Render(
            format!("frozen panel is missing {side_name}-axis temporal projection metadata").into(),
        ));
    }
    if matches!(info.kind, PanelAxisKind::Categorical) && info.categories.is_none() {
        return Err(Error::Render(
            format!("frozen panel is missing {side_name}-axis category projection metadata").into(),
        ));
    }
    Ok(())
}

fn validate_authored_axis_source(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    side_name: &str,
    info: AuthoredAxisInfo<'_>,
    source_kind: crate::elements::overlay::AxisDomainKind,
    column: Option<&AxisValues>,
) -> Result<()> {
    use crate::elements::overlay::AxisDomainKind;
    use crate::errors::{Diagnostic, DiagnosticKind};

    let host_kind = selected_host_domain_kind(info.kind);
    if !source_kind.compatible_with_host(host_kind) {
        return Err(incompatible_authored_axis(
            captured,
            side_name,
            source_kind,
            host_kind,
        ));
    }
    validate_authored_axis_metadata(side_name, info)?;
    if !matches!(source_kind, AxisDomainKind::Categorical { .. }) {
        return Ok(());
    }
    let Some(column) = column else {
        return Ok(());
    };
    let Some(categories) = info.categories else {
        return Ok(());
    };
    let check_key = |key: &RawKey| -> Result<()> {
        if categories.contains_key(key) {
            return Ok(());
        }
        Err(Error::Data(Diagnostic::new(
            DiagnosticKind::UnknownKey {
                key: Some(key.clone()),
            },
            format!(
                "authored {side_name}-axis uses unknown original category key {key:?} absent from frozen supplier panel {:?}",
                captured.panel,
            ),
        )))
    };
    match column {
        AxisValues::Category(category) => {
            for index in 0..category.len() {
                crate::operation::checkpoint()?;
                if let Some(key) = category.key_at(index) {
                    check_key(&key)?;
                }
            }
        }
        AxisValues::Keys(keys) => {
            for key in keys.iter().flatten() {
                crate::operation::checkpoint()?;
                check_key(key)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_authored_axis_column(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    side: usize,
    side_name: &str,
    effective_axis: &AxisRef,
    column: &AxisValues,
) -> Result<()> {
    let info = authored_axis_info(captured, selected, side, effective_axis)?;
    validate_authored_axis_source(
        captured,
        side_name,
        info,
        crate::elements::overlay::AxisDomainKind::from_axis_values(column),
        Some(column),
    )
}

fn validate_authored_numeric_axis(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    side: usize,
    side_name: &str,
    effective_axis: &AxisRef,
) -> Result<()> {
    let info = authored_axis_info(captured, selected, side, effective_axis)?;
    validate_authored_axis_source(
        captured,
        side_name,
        info,
        crate::elements::overlay::AxisDomainKind::Numeric,
        None,
    )
}

fn transform_uses_data_axis(transform: &Transform2D, side: usize) -> bool {
    if side == 0 {
        transform.uses_data_x()
    } else {
        transform.uses_data_y()
    }
}

/// Resolve only the axes consumed by this declaration. The other side is
/// the panel span, including its physical gaps, not a second data coordinate.
fn guide_projection(
    guide: &crate::elements::GuideSpec,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
    transform: &Transform2D,
    source: Option<&PlotDescription>,
) -> Result<(Projection, bool)> {
    use crate::layout::{AxisSide, FrozenProjectionAxis};
    let primary = frame.projection.ok_or_else(|| {
        Error::Data(
            "reference guide requires a scientific panel projection; specify projection_from"
                .into(),
        )
    })?;
    let sides = [AxisSide::Bottom, AxisSide::Left];
    let defaults = [
        layer
            .and_then(|l| l.x_axis.as_ref())
            .or(frame.default_x_axis)
            .unwrap_or(&AxisRef::X),
        layer
            .and_then(|l| l.y_axis.as_ref())
            .or(frame.default_y_axis)
            .unwrap_or(&AxisRef::Y),
    ];
    let mut axes = [None; 2];
    for (side, default) in defaults.into_iter().enumerate() {
        if !guide.uses_axis(side == 0) {
            continue;
        }
        let axis = effective_transform_axis(transform, side, default)
            .ok_or_else(|| Error::Data("guide requires its original data axes".into()))?;
        let is_primary = matches!((side, axis), (0, AxisRef::X) | (1, AxisRef::Y));
        if guide.is_scale_bar() && (!is_primary || *transform != guide.default_transform()) {
            return Err(Error::Data(
                "scale_bar requires the unmodified primary x projection".into(),
            ));
        }
        // Frozen placements have already checked their selected axis metadata.
        if frame.frozen_panel.is_none() {
            let numeric = if is_primary {
                source.is_none_or(|s| s.numeric_axis(side))
            } else {
                !frame
                    .secondary_temporal
                    .is_some_and(|axes| axes.contains_key(axis))
            };
            if !numeric {
                let name = ["x", "y"][side];
                return Err(Error::Data(
                    format!("guide requires a numeric {name} axis; selected {axis:?}").into(),
                ));
            }
        }
        if !is_primary {
            axes[side] = Some(axis);
        }
    }
    // Only the primary Forest x axis stores pre-logged values.
    let forest_log = axes[0].is_none()
        && frame.frozen_panel.map_or_else(
            || source.is_some_and(PlotDescription::forest_log),
            |panel| panel.metadata.forest_log,
        );
    if axes == [None, None] {
        return Ok((primary.clone(), forest_log));
    }
    if let Some(panel) = frame.frozen_panel {
        let projection = panel
            .select_axes(axes[0], axes[1])?
            .effective_projection(primary)?;
        return Ok((projection, forest_log));
    }
    let input = |i: usize| -> Result<FrozenProjectionAxis> {
        let base = primary.frozen_axis_input(sides[i]);
        let Some(axis) = axes[i] else { return Ok(base) };
        let resolve = frame
            .secondary
            .ok_or_else(|| Error::Data("guide has no secondary axis provider".into()))?;
        match resolve(axis, i == 0)?.as_ref() {
            SecondaryProjection::Converted { transform } => {
                let domain = transform.converted_range(base.range)?;
                crate::elements::projection::converted_axis_input(base, transform, domain)
            }
            SecondaryProjection::Independent {
                range,
                scale,
                reversed,
                breaks,
                map,
                ..
            } => Ok(FrozenProjectionAxis {
                range: *range,
                scale: scale.clone(),
                scaled_range: scale.validate_range(*range, "guide secondary axis")?,
                reversed: *reversed,
                breaks: breaks.clone(),
                break_map: map.clone(),
                category_count: None,
            }),
        }
    };
    Ok((primary.with_frozen_axes(input(0)?, input(1)?), forest_log))
}

fn effective_transform_axis<'a>(
    transform: &'a Transform2D,
    side: usize,
    default_axis: &'a AxisRef,
) -> Option<&'a AxisRef> {
    fn walk<'a>(
        transform: &'a Transform2D,
        side: usize,
        fallback: &'a AxisRef,
    ) -> Option<&'a AxisRef> {
        if !transform_uses_data_axis(transform, side) {
            return None;
        }
        let explicit = if side == 0 {
            transform.get_x_axis()
        } else {
            transform.get_y_axis()
        };
        let next = explicit.unwrap_or(fallback);
        match transform.blended_parts() {
            Some((x, y)) => walk(if side == 0 { x } else { y }, side, next),
            None => Some(next),
        }
    }
    walk(transform, side, default_axis)
}

fn for_each_effective_transform_axis(
    transform: &Transform2D,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    mut visit: impl FnMut(usize, &str, &AxisRef) -> Result<()>,
) -> Result<()> {
    for (side, side_name) in [(0, "x"), (1, "y")] {
        crate::operation::checkpoint()?;
        if let Some(axis) = effective_transform_axis(transform, side, &selected.axes[side].axis) {
            visit(side, side_name, axis)?;
        }
    }
    Ok(())
}

fn for_each_authored_paint_transform(
    paint: &Paint,
    mut visit: impl FnMut(&Transform2D) -> Result<()>,
) -> Result<()> {
    match paint {
        Paint::Linear(gradient) => {
            if let PaintSpace::Coordinates(transform) = &gradient.space {
                visit(transform)?;
            }
        }
        Paint::Radial(gradient) => {
            if let PaintSpace::Coordinates(transform) = &gradient.space {
                visit(transform)?;
            }
        }
        Paint::Solid(_) | Paint::Hatch(_) | Paint::Tile(_) => {}
    }
    Ok(())
}

fn for_each_authored_stroke_transform(
    stroke: &Stroke,
    mut visit: impl FnMut(&Transform2D) -> Result<()>,
) -> Result<()> {
    for_each_authored_paint_transform(stroke.get_paint(), &mut visit)?;
    if let Some(gap) = stroke.get_pattern().get_gap_paint() {
        for_each_authored_paint_transform(gap, &mut visit)?;
    }
    Ok(())
}

fn for_each_authored_effect_transform(
    effect: &PathEffect,
    mut visit: impl FnMut(&Transform2D) -> Result<()>,
) -> Result<()> {
    match effect {
        PathEffect::Normal | PathEffect::Shadow { .. } => {}
        PathEffect::Stroke { stroke, .. } => {
            for_each_authored_stroke_transform(stroke, &mut visit)?;
        }
        PathEffect::Paint { fill, stroke, .. } => {
            if let Some(fill) = fill {
                for_each_authored_paint_transform(fill, &mut visit)?;
            }
            if let Some(stroke) = stroke {
                for_each_authored_stroke_transform(stroke, &mut visit)?;
            }
        }
    }
    Ok(())
}

/// Anchors, clips and paints can use axes independently of the main geometry.
/// Use the same effective transforms for provider choice and external callback retention.
fn visit_element_auxiliary_transforms(
    element: &Element,
    eff_tf: &Transform2D,
    mut visit: impl FnMut(&Transform2D) -> Result<()>,
) -> Result<()> {
    if matches!(
        element.kind,
        ElementKind::Group { .. }
            | ElementKind::Text { .. }
            | ElementKind::PathText { .. }
            | ElementKind::ImageAsset { .. }
            | ElementKind::Frozen { .. }
    ) {
        if let Some((_, at_tf)) = &element.at {
            visit(at_tf)?;
        }
    }
    if let Some(DataClip::Path { shape, transform }) = &element.clip {
        if !shape.is_empty() {
            visit(transform.as_ref().unwrap_or(eff_tf))?;
        }
    }
    if matches!(element.kind, ElementKind::Group { .. }) {
        return Ok(());
    }
    if !matches!(element.kind, ElementKind::Frozen { .. }) {
        if let StyleOverride::Set(paint) = &element.fill {
            for_each_authored_paint_transform(paint, &mut visit)?;
        }
        if let StyleOverride::Set(stroke) = &element.stroke {
            for_each_authored_stroke_transform(stroke, &mut visit)?;
        }
        if let StyleOverride::Set(stroke) = &element.point_outline {
            for_each_authored_stroke_transform(stroke, &mut visit)?;
        }
        for effect in &element.path_effects {
            crate::operation::checkpoint()?;
            for_each_authored_effect_transform(effect, &mut visit)?;
        }
    }
    Ok(())
}

fn validate_authored_numeric_transform_axes(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    transform: &Transform2D,
) -> Result<()> {
    for_each_effective_transform_axis(transform, selected, |side, side_name, axis| {
        validate_authored_numeric_axis(captured, selected, side, side_name, axis)
    })
}

fn validate_authored_numeric_paint_axes(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    paint: &Paint,
) -> Result<()> {
    for_each_authored_paint_transform(paint, |transform| {
        validate_authored_numeric_transform_axes(captured, selected, transform)
    })
}

fn validate_authored_numeric_stroke_axes(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    stroke: &Stroke,
) -> Result<()> {
    for_each_authored_stroke_transform(stroke, |transform| {
        validate_authored_numeric_transform_axes(captured, selected, transform)
    })
}

fn validate_authored_numeric_effect_axes(
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    effect: &PathEffect,
) -> Result<()> {
    for_each_authored_effect_transform(effect, |transform| {
        validate_authored_numeric_transform_axes(captured, selected, transform)
    })
}

fn kept_authored_row(row_mask: Option<&[bool]>, index: usize) -> bool {
    row_mask.is_none_or(|mask| mask.get(index).copied().unwrap_or(false))
}

fn numeric_values_have_finite(
    values: &crate::NumericValues,
    row_mask: Option<&[bool]>,
) -> Result<bool> {
    for (index, value) in values.iter().enumerate() {
        crate::operation::checkpoint()?;
        if kept_authored_row(row_mask, index) && value.is_some_and(f64::is_finite) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn finite_values_have_kept_row(values: &[f64], row_mask: Option<&[bool]>) -> Result<bool> {
    for (index, &value) in values.iter().enumerate() {
        crate::operation::checkpoint()?;
        if kept_authored_row(row_mask, index) && value.is_finite() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn optional_finite_values_have_kept_row(
    values: Option<&Vec<f64>>,
    row_mask: Option<&[bool]>,
) -> Result<bool> {
    let Some(values) = values else {
        return Ok(false);
    };
    finite_values_have_kept_row(values, row_mask)
}

fn geometry_has_kept_bounds(
    geometry: &crate::elements::Geometry2D,
    row_mask: Option<&[bool]>,
) -> Result<bool> {
    for slot in 0..geometry.len() {
        crate::operation::checkpoint()?;
        if kept_authored_row(row_mask, slot) && geometry.record_path(slot)?.bounds().is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn crossbar_has_numeric_axis_value(
    spec: &crate::elements::CrossbarSpec,
    horizontal: bool,
    row_mask: Option<&[bool]>,
) -> Result<bool> {
    let pos_axis = horizontal == (spec.orientation == crate::coordinates::Orientation::Vertical);
    if pos_axis {
        if let Some(AxisValues::Numeric(values)) = &spec.x {
            return numeric_values_have_finite(values, row_mask);
        }
        Ok(false)
    } else {
        for column in [&spec.lower, &spec.middle, &spec.upper]
            .into_iter()
            .flatten()
        {
            if numeric_values_have_finite(column, row_mask)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
fn element_has_numeric_axis_value(
    element: &Element,
    horizontal: bool,
    row_mask: Option<&[bool]>,
) -> Result<bool> {
    use ElementKind;

    match &element.kind {
        ElementKind::Guide { guide } => Ok(guide.uses_axis(horizontal)),
        ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => {
            let column = if horizontal { x } else { y };
            optional_finite_values_have_kept_row(column.as_ref(), row_mask)
        }
        ElementKind::Segment { x0, y0, x1, y1 } | ElementKind::Curve { x0, y0, x1, y1, .. } => {
            let columns = if horizontal { [x0, x1] } else { [y0, y1] };
            for column in columns {
                if optional_finite_values_have_kept_row(column.as_ref(), row_mask)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        ElementKind::Path { path } => Ok(path.bounds().is_some()),
        ElementKind::Rect {
            x,
            y,
            width,
            height,
        } => {
            let (origin, extent) = if horizontal {
                (*x, *width)
            } else {
                (*y, *height)
            };
            let end = origin + extent;
            Ok(origin.is_finite() || end.is_finite())
        }
        ElementKind::Geometry { geometry } if geometry.independent() => {
            geometry_has_kept_bounds(geometry, row_mask)
        }
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
            Ok(geometry.to_path2d()?.bounds().is_some())
        }
        ElementKind::Arc { cx, cy, radius, .. } => {
            let Some(centers) = (if horizontal { cx } else { cy }) else {
                return Ok(false);
            };
            for (index, &center) in centers.iter().enumerate() {
                crate::operation::checkpoint()?;
                if !kept_authored_row(row_mask, index) || !center.is_finite() {
                    continue;
                }
                let radius = radius
                    .as_ref()
                    .and_then(|values| values.get(index).copied())
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .unwrap_or(0.0);
                if (center - radius).is_finite() || (center + radius).is_finite() {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        ElementKind::Ribbon { x, lower, upper } => {
            if horizontal {
                return optional_finite_values_have_kept_row(x.as_ref(), row_mask);
            }
            for column in [lower, upper] {
                if optional_finite_values_have_kept_row(column.as_ref(), row_mask)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        ElementKind::Crossbar { spec } => {
            crossbar_has_numeric_axis_value(spec, horizontal, row_mask)
        }
        ElementKind::PixelImage { pixels } => {
            let (x0, x1, y0, y1) = pixels.resolved_extent();
            Ok(if horizontal {
                x0.is_finite() || x1.is_finite()
            } else {
                y0.is_finite() || y1.is_finite()
            })
        }
        ElementKind::Markers { x, y, .. } => {
            let column = if horizontal { x } else { y };
            match column {
                AxisValues::Numeric(values) => numeric_values_have_finite(values, row_mask),
                _ => Ok(false),
            }
        }
        _ => Ok(false),
    }
}

fn validate_authored_layer_column_set(
    layer: &AuthoredLayer,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    side: usize,
    axis: &AxisRef,
    row_mask: Option<&[bool]>,
    numeric_rows_allowed: bool,
) -> Result<()> {
    use crate::elements::overlay::AxisDomainKind;
    let info = authored_axis_info(captured, selected, side, axis)?;
    let side_name = if side == 0 { "x" } else { "y" };
    let columns = if side == 0 {
        [layer.x.as_ref(), layer.x0.as_ref(), layer.x1.as_ref()]
    } else {
        [layer.y.as_ref(), layer.y0.as_ref(), layer.y1.as_ref()]
    };
    for column in columns.into_iter().flatten() {
        crate::operation::checkpoint()?;
        validate_authored_axis_source(
            captured,
            side_name,
            info,
            AxisDomainKind::from_axis_values(column),
            Some(column),
        )?;
    }
    if side == 1
        && numeric_rows_allowed
        && !matches!(
            selected_host_domain_kind(info.kind),
            AxisDomainKind::Numeric
        )
    {
        for column in [layer.lower.as_ref(), layer.upper.as_ref()]
            .into_iter()
            .flatten()
        {
            crate::operation::checkpoint()?;
            if numeric_values_have_finite(column, row_mask)? {
                validate_authored_axis_source(
                    captured,
                    side_name,
                    info,
                    AxisDomainKind::Numeric,
                    None,
                )?;
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "caches one validated provider side against layer columns, row mask and selected axis metadata"
)]
fn ensure_authored_layer_side(
    layer: &AuthoredLayer,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
    side: usize,
    axis: &AxisRef,
    row_mask: Option<&[bool]>,
    numeric_rows_allowed: bool,
    validated: &mut [Option<AxisRef>; 2],
) -> Result<()> {
    if validated[side].as_ref().is_some_and(|known| known == axis) {
        return Ok(());
    }
    validate_authored_layer_column_set(
        layer,
        captured,
        selected,
        side,
        axis,
        row_mask,
        numeric_rows_allowed,
    )?;
    validated[side] = Some(axis.clone());
    Ok(())
}

fn walk_authored_projected_elements<'a>(
    elements: &'a [Element],
    base_tf: &'a Transform2D,
    mut visit: impl FnMut(&'a Element, &'a Transform2D, bool) -> Result<()>,
) -> Result<()> {
    let mut stack: Vec<(&Element, &Transform2D, bool)> = Vec::new();
    fit::reserve_growth(
        &mut stack,
        elements.len(),
        "authored projection element traversal",
    )?;
    for element in elements.iter().rev() {
        crate::operation::checkpoint()?;
        stack.push((element, base_tf, true));
    }
    while let Some((element, inherited_tf, numeric_bounds_active)) = stack.pop() {
        crate::operation::checkpoint()?;
        if element.visible == Some(false) {
            continue;
        }
        let eff_tf = element.transform.as_ref().unwrap_or(inherited_tf);
        visit(element, eff_tf, numeric_bounds_active)?;
        if let ElementKind::Group { children } = &element.kind {
            if !children.is_empty() {
                fit::reserve_growth(
                    &mut stack,
                    children.len(),
                    "authored projection element traversal",
                )?;
                crate::operation::checkpoint()?;
                let child_numeric_active = numeric_bounds_active
                    && element.range_effect != Some(crate::elements::GuideRangeEffect::Exclude);
                for child in children.iter().rev() {
                    crate::operation::checkpoint()?;
                    stack.push((child, eff_tf, child_numeric_active));
                }
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one iterative pass validates layer columns, nested element transforms, coordinates, clips and paint axes against selected frozen metadata"
)]
pub(crate) fn validate_authored_projected_content(
    layer: &AuthoredLayer,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
) -> Result<()> {
    if !layer.visible {
        return Ok(());
    }
    if layer.panel_annotation().is_some() {
        panel_annotation::check_provider(
            layer.facet_target.as_ref(),
            &captured.panel,
            "panel annotation",
        )?;
    }
    let row_mask = layer.overlay_row_mask.as_deref();
    let mut numeric_rows_allowed = row_mask.is_none();
    if let Some(mask) = row_mask {
        for &keep in mask {
            crate::operation::checkpoint()?;
            if keep {
                numeric_rows_allowed = true;
                break;
            }
        }
    }
    let base_tf = layer_base_transform(layer, true);
    let mut validated_layer_axes: [Option<AxisRef>; 2] = [None, None];
    for (side, validated) in validated_layer_axes.iter_mut().enumerate() {
        crate::operation::checkpoint()?;
        if let Some(axis) = effective_transform_axis(&base_tf, side, &selected.axes[side].axis) {
            validate_authored_layer_column_set(
                layer,
                captured,
                selected,
                side,
                axis,
                row_mask,
                numeric_rows_allowed,
            )?;
            *validated = Some(axis.clone());
        }
    }
    if let DataClip::Path { transform, .. } = &layer.clip {
        let tf = transform.as_ref().unwrap_or(&base_tf);
        validate_authored_numeric_transform_axes(captured, selected, tf)?;
    }

    walk_authored_projected_elements(
        &layer.elements,
        &base_tf,
        |element, eff_tf, numeric_bounds_active| {
            if let Some((_, at_tf)) = &element.at {
                validate_authored_numeric_transform_axes(captured, selected, at_tf)?;
            }
            if let Some(DataClip::Path { transform, .. }) = &element.clip {
                let tf = transform.as_ref().unwrap_or(eff_tf);
                validate_authored_numeric_transform_axes(captured, selected, tf)?;
            }
            if let StyleOverride::Set(paint) = &element.fill {
                validate_authored_numeric_paint_axes(captured, selected, paint)?;
            }
            if let StyleOverride::Set(stroke) = &element.stroke {
                validate_authored_numeric_stroke_axes(captured, selected, stroke)?;
            }
            if let StyleOverride::Set(stroke) = &element.point_outline {
                validate_authored_numeric_stroke_axes(captured, selected, stroke)?;
            }
            for effect in &element.path_effects {
                crate::operation::checkpoint()?;
                validate_authored_numeric_effect_axes(captured, selected, effect)?;
            }
            if matches!(element.kind, ElementKind::Group { .. }) || element.get_at().is_some() {
                return Ok(());
            }

            if let Some(guide) = element.get_guide() {
                panel_annotation::check_provider(guide.get_target(), &captured.panel, "guide")?;
            }
            let axis_x = effective_transform_axis(eff_tf, 0, &selected.axes[0].axis);
            let axis_y = effective_transform_axis(eff_tf, 1, &selected.axes[1].axis);
            if let Some(axis) = axis_x {
                crate::operation::checkpoint()?;
                let info = authored_axis_info(captured, selected, 0, axis)?;
                validate_authored_axis_metadata("x", info)?;
            }
            if let Some(axis) = axis_y {
                crate::operation::checkpoint()?;
                let info = authored_axis_info(captured, selected, 1, axis)?;
                validate_authored_axis_metadata("y", info)?;
            }
            match &element.kind {
                ElementKind::Markers { x, y, .. } => {
                    if let Some(axis) = axis_x {
                        validate_authored_axis_column(captured, selected, 0, "x", axis, x)?;
                    }
                    if let Some(axis) = axis_y {
                        validate_authored_axis_column(captured, selected, 1, "y", axis, y)?;
                    }
                }
                ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => {
                    if !(x.is_some() && y.is_some()) {
                        if let Some(axis) = axis_x {
                            if layer.x.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    0,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                        if let Some(axis) = axis_y {
                            if layer.y.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    1,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                    }
                }
                ElementKind::Rects
                | ElementKind::Segment { x0: None, .. }
                | ElementKind::Curve { x0: None, .. } => {
                    if let Some(axis) = axis_x {
                        if layer.x0.is_some() || layer.x1.is_some() {
                            ensure_authored_layer_side(
                                layer,
                                captured,
                                selected,
                                0,
                                axis,
                                row_mask,
                                numeric_rows_allowed,
                                &mut validated_layer_axes,
                            )?;
                        }
                    }
                    if let Some(axis) = axis_y {
                        if layer.y0.is_some() || layer.y1.is_some() {
                            ensure_authored_layer_side(
                                layer,
                                captured,
                                selected,
                                1,
                                axis,
                                row_mask,
                                numeric_rows_allowed,
                                &mut validated_layer_axes,
                            )?;
                        }
                    }
                }
                ElementKind::Arc { cx, cy, .. } => {
                    if !(cx.is_some() && cy.is_some()) {
                        if let Some(axis) = axis_x {
                            if layer.x.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    0,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                        if let Some(axis) = axis_y {
                            if layer.y.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    1,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                    }
                }
                ElementKind::Ribbon { x, lower, upper } => {
                    if !(x.is_some() && lower.is_some() && upper.is_some()) {
                        if let Some(axis) = axis_x {
                            if layer.x.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    0,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                        if let Some(axis) = axis_y {
                            if layer.lower.is_some() || layer.upper.is_some() {
                                ensure_authored_layer_side(
                                    layer,
                                    captured,
                                    selected,
                                    1,
                                    axis,
                                    row_mask,
                                    numeric_rows_allowed,
                                    &mut validated_layer_axes,
                                )?;
                            }
                        }
                    }
                }
                ElementKind::PathText { guide, .. }
                    if matches!(guide.carrier, crate::elements::PathTextCarrier::LayerXY) =>
                {
                    if let Some(axis) = axis_x {
                        if layer.x.is_some() {
                            ensure_authored_layer_side(
                                layer,
                                captured,
                                selected,
                                0,
                                axis,
                                row_mask,
                                numeric_rows_allowed,
                                &mut validated_layer_axes,
                            )?;
                        }
                    }
                    if let Some(axis) = axis_y {
                        if layer.y.is_some() {
                            ensure_authored_layer_side(
                                layer,
                                captured,
                                selected,
                                1,
                                axis,
                                row_mask,
                                numeric_rows_allowed,
                                &mut validated_layer_axes,
                            )?;
                        }
                    }
                }
                _ => {}
            }
            if numeric_bounds_active
                && numeric_rows_allowed
                && (element.get_guide().is_some()
                    || element.range_effect != Some(crate::elements::GuideRangeEffect::Exclude))
                && !matches!(element.kind, ElementKind::Frozen { .. })
            {
                for (side, axis, horizontal) in [(0, axis_x, true), (1, axis_y, false)] {
                    let Some(axis) = axis else {
                        continue;
                    };
                    crate::operation::checkpoint()?;
                    let info = authored_axis_info(captured, selected, side, axis)?;
                    let host_kind = selected_host_domain_kind(info.kind);
                    if matches!(host_kind, crate::elements::overlay::AxisDomainKind::Numeric) {
                        continue;
                    }
                    if element_has_numeric_axis_value(element, horizontal, row_mask)? {
                        let side_name = if horizontal { "x" } else { "y" };
                        return Err(incompatible_authored_axis(
                            captured,
                            side_name,
                            crate::elements::overlay::AxisDomainKind::Numeric,
                            host_kind,
                        ));
                    }
                }
            }
            Ok(())
        },
    )?;
    Ok(())
}

fn layer_row_allowed(layer: Option<&AuthoredLayer>, index: usize) -> bool {
    layer
        .and_then(|layer| layer.overlay_row_mask.as_deref())
        .is_none_or(|mask| mask.get(index).copied().unwrap_or(false))
}

fn any_kept_rows(
    layer: Option<&AuthoredLayer>,
    count: usize,
    minimum: usize,
    mut check: impl FnMut(usize) -> bool,
) -> Result<bool> {
    let mut found = 0_usize;
    for index in 0..count {
        crate::operation::checkpoint()?;
        if layer_row_allowed(layer, index) && check(index) {
            found += 1;
            if found >= minimum {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn numeric_value_at(values: &crate::NumericValues, index: usize) -> bool {
    values.get(index).flatten().is_some_and(f64::is_finite)
}

fn has_projectable_rows(
    layer: Option<&AuthoredLayer>,
    axes: &[&AxisValues],
    numeric: &[&crate::NumericValues],
    minimum: usize,
) -> Result<bool> {
    let count = axes
        .iter()
        .map(|column| column.len())
        .chain(numeric.iter().map(|column| column.len()))
        .min()
        .unwrap_or(0);
    any_kept_rows(layer, count, minimum, |index| {
        axes.iter().all(|column| axis_value_present(column, index))
            && numeric.iter().all(|column| numeric_value_at(column, index))
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive per-element-kind check for projected data presence"
)]
fn element_has_projected_data(element: &Element, layer: Option<&AuthoredLayer>) -> Result<bool> {
    let inline = |columns: &[&[f64]], minimum: usize| -> Result<bool> {
        let count = columns.iter().map(|column| column.len()).min().unwrap_or(0);
        any_kept_rows(layer, count, minimum, |index| {
            columns.iter().all(|column| column[index].is_finite())
        })
    };
    let axes =
        |columns: &[&AxisValues], minimum| has_projectable_rows(layer, columns, &[], minimum);
    Ok(match &element.kind {
        ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => {
            match (x.as_deref(), y.as_deref()) {
                (Some(x), Some(y)) => inline(&[x, y], 1)?,
                _ => match layer.and_then(|l| l.x.as_ref().zip(l.y.as_ref())) {
                    Some((x, y)) => axes(&[x, y], 1)?,
                    None => false,
                },
            }
        }
        ElementKind::Markers { x, y, .. } => axes(&[x, y], 1)?,
        ElementKind::Bracket { spec } if spec.endpoints.is_some() => layer_row_allowed(layer, 0),
        ElementKind::Bracket { .. } => {
            let cols = layer
                .and_then(AuthoredLayer::endpoint_columns)
                .ok_or_else(|| Error::Data("bracket_template requires layer endpoints".into()))?;
            axes(&cols, 1)?
        }
        ElementKind::Segment { x0, y0, x1, y1 } | ElementKind::Curve { x0, y0, x1, y1, .. } => {
            if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (x0, y0, x1, y1) {
                inline(&[x0, y0, x1, y1], 1)?
            } else {
                match layer.and_then(AuthoredLayer::endpoint_columns) {
                    Some(cols) => axes(&cols, 1)?,
                    None => false,
                }
            }
        }
        ElementKind::Arc {
            cx,
            cy,
            radius,
            start,
            end,
            ..
        } => match (cx, cy, radius, start, end) {
            (Some(cx), Some(cy), Some(radius), Some(start), Some(end)) => {
                inline(&[cx, cy, radius, start, end], 1)?
            }
            _ => match layer {
                Some(l) => match (&l.x, &l.y, &l.arc_radius, &l.arc_start, &l.arc_end) {
                    (Some(x), Some(y), Some(r), Some(a), Some(b)) => {
                        has_projectable_rows(layer, &[x, y], &[r, a, b], 1)?
                    }
                    _ => false,
                },
                None => false,
            },
        },
        ElementKind::Ribbon { x, lower, upper } => match (x, lower, upper) {
            (Some(x), Some(lower), Some(upper)) => inline(&[x, lower, upper], 2)?,
            _ => match layer.map(|l| (&l.x, &l.lower, &l.upper)) {
                Some((Some(x), Some(lower), Some(upper))) => {
                    has_projectable_rows(layer, &[x], &[lower, upper], 2)?
                }
                _ => false,
            },
        },
        ElementKind::Crossbar { spec } => {
            if spec.has_inline_data() {
                match (&spec.x, &spec.lower, &spec.middle, &spec.upper) {
                    (Some(x), Some(lo), Some(mid), Some(hi)) => {
                        has_projectable_rows(layer, &[x], &[lo, mid, hi], 1)?
                    }
                    _ => false,
                }
            } else {
                match layer.map(|l| (&l.x, &l.lower, &l.middle, &l.upper)) {
                    Some((Some(x), Some(lo), Some(mid), Some(hi))) => {
                        has_projectable_rows(layer, &[x], &[lo, mid, hi], 1)?
                    }
                    _ => false,
                }
            }
        }
        ElementKind::Connector { spec } => spec.resolved.is_some(),
        ElementKind::Path { path } => !path.is_empty(),
        ElementKind::Rects => match layer.and_then(AuthoredLayer::endpoint_columns) {
            Some(cols) => axes(&cols, 1)?,
            None => false,
        },
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
            !geometry.is_empty()
        }
        ElementKind::Rect { .. }
        | ElementKind::Text { .. }
        | ElementKind::PathText { .. }
        | ElementKind::Guide { .. }
        | ElementKind::PixelImage { .. } => true,
        ElementKind::ImageAsset {
            asset,
            width,
            height,
            ..
        } => {
            let (width, height) = resolve_asset_dimensions(asset, *width, *height);
            width > 0.0 && height > 0.0
        }
        ElementKind::Group { .. } | ElementKind::Frozen { .. } => false,
        ElementKind::Custom { .. } => layer.is_some(),
    })
}

struct ExternalProjectionCollector<'a, 'b> {
    captured: &'a crate::elements::drawn::CapturedPanelProjection,
    selected: &'b crate::elements::projection::SelectedPanelAxes<'a>,
    ids: Vec<crate::coordinates::ProjectionTransformId>,
}

impl<'a, 'b> ExternalProjectionCollector<'a, 'b> {
    fn new(
        captured: &'a crate::elements::drawn::CapturedPanelProjection,
        selected: &'b crate::elements::projection::SelectedPanelAxes<'a>,
    ) -> Self {
        Self {
            captured,
            selected,
            ids: Vec::new(),
        }
    }

    fn insert(
        &mut self,
        identity: Option<&crate::coordinates::ProjectionTransformId>,
    ) -> Result<()> {
        if let Some(identity) = identity {
            crate::operation::check()?;
            if self.ids.len() == self.ids.capacity() {
                let additional = self.ids.len().max(1);
                crate::data::source::reserve_source(&mut self.ids, additional)?;
            }
            self.ids.push(identity.clone());
        }
        Ok(())
    }

    fn add_axis(&mut self, side: usize, axis: &AxisRef) -> Result<()> {
        use crate::elements::projection::SelectedAxisBehavior;
        let resolved = self.captured.resolve_axis(side, Some(axis))?;
        let projection_side = if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        match resolved.behavior {
            SelectedAxisBehavior::Primary => self.insert(
                self.captured
                    .projection
                    .0
                    .axis_scale_transform_id(projection_side),
            ),
            SelectedAxisBehavior::Converted { transform, .. } => {
                self.insert(
                    self.captured
                        .projection
                        .0
                        .axis_scale_transform_id(projection_side),
                )?;
                self.insert(transform.transform_identity())
            }
            SelectedAxisBehavior::Independent { scale, .. } => {
                self.insert(scale.transform_identity())
            }
        }
    }

    fn add_transform(&mut self, transform: &Transform2D) -> Result<()> {
        let selected = self.selected;
        let mut primary = [false; 2];
        for_each_effective_transform_axis(transform, selected, |side, _, axis| {
            primary[side] = matches!((side, axis), (0, AxisRef::X) | (1, AxisRef::Y));
            self.add_axis(side, axis)
        })?;
        if primary[0] && primary[1] && self.captured.projection.0.has_custom_coordinates() {
            self.insert(self.captured.projection.0.coordinates_transform_id())?;
        }
        Ok(())
    }

    fn add_primary_layer(&mut self, description: &PlotDescription) -> Result<()> {
        if !description.primary_visible_spec() {
            return Ok(());
        }
        let kinds = crate::elements::overlay::plot_axis_domain_kinds(description);
        for (side, kind) in kinds.iter().enumerate() {
            if !matches!(kind, crate::elements::overlay::AxisDomainKind::None) {
                let axis = self.selected.axes[side].axis.clone();
                self.add_axis(side, &axis)?;
            }
        }
        let selected_primary = self.selected.axes.iter().all(|axis| {
            matches!(
                axis.behavior,
                crate::elements::projection::SelectedAxisBehavior::Primary
            )
        });
        if selected_primary && self.captured.projection.0.has_custom_coordinates() {
            self.insert(self.captured.projection.0.coordinates_transform_id())?;
        }
        Ok(())
    }

    fn add_points_layer(&mut self, layer: &crate::layers::PointLayer) -> Result<()> {
        let count = layer.x.len().min(layer.y.len());
        let present = any_kept_rows(None, count, 1, |index| {
            numeric_value_at(&layer.x, index) && numeric_value_at(&layer.y, index)
        })?;
        if present {
            self.add_transform(&Transform2D::data())?;
        }
        Ok(())
    }

    fn add_authored(&mut self, base: Option<&AuthoredLayer>, elements: &[Element]) -> Result<()> {
        if base.is_some_and(|layer| !layer.visible) {
            return Ok(());
        }
        let base_tf =
            base.map_or_else(Transform2D::data, |layer| layer_base_transform(layer, true));
        if let Some(layer) = base {
            if let DataClip::Path { shape, transform } = &layer.clip {
                if !shape.is_empty() {
                    self.add_transform(transform.as_ref().unwrap_or(&base_tf))?;
                }
            }
            if layer.text.is_some() && !has_text_template_or_custom(layer) {
                if let (Some(x), Some(y), Some(text)) =
                    (layer.x.as_ref(), layer.y.as_ref(), layer.text.as_ref())
                {
                    let count = x.len().min(y.len()).min(text.len());
                    let present = any_kept_rows(base, count, 1, |index| {
                        axis_value_present(x, index)
                            && axis_value_present(y, index)
                            && text
                                .get(index)
                                .flatten()
                                .is_some_and(|label| !label.is_empty())
                    })?;
                    if present {
                        self.add_transform(&base_tf)?;
                    }
                }
            }
        }
        walk_authored_projected_elements(elements, &base_tf, |element, eff_tf, _| {
            self.add_element(element, eff_tf, base)
        })
    }

    fn add_element(
        &mut self,
        element: &Element,
        eff_tf: &Transform2D,
        layer: Option<&AuthoredLayer>,
    ) -> Result<()> {
        visit_element_auxiliary_transforms(element, eff_tf, |transform| {
            self.add_transform(transform)
        })?;
        if let Some(guide) = element.get_guide() {
            panel_annotation::check_provider(guide.get_target(), &self.captured.panel, "guide")?;
        }
        if element.get_at().is_some() {
            if let Some(layer) = layer {
                panel_annotation::check_provider(
                    layer.facet_target.as_ref(),
                    &self.captured.panel,
                    "panel annotation",
                )?;
            }
            let needed = crate::decorations::panel_text::data_axes(element);
            let axes = panel_annotation::axes(layer, element, self.selected.frame_default_axes())?;
            for (side, used) in needed.into_iter().enumerate() {
                if used {
                    self.add_axis(side, axes[side].unwrap_or(&self.selected.axes[side].axis))?;
                }
            }
            if needed == [true; 2] && self.captured.projection.0.has_custom_coordinates() {
                self.insert(self.captured.projection.0.coordinates_transform_id())?;
            }
        } else if element_has_projected_data(element, layer)? {
            self.add_transform(eff_tf)?;
        }
        Ok(())
    }
}

pub(crate) fn external_projection_transform_ids(
    snapshot: &crate::elements::ElementSnapshot,
    captured: &crate::elements::drawn::CapturedPanelProjection,
    selected: &crate::elements::projection::SelectedPanelAxes<'_>,
) -> Result<Vec<crate::coordinates::ProjectionTransformId>> {
    let mut collector = ExternalProjectionCollector::new(captured, selected);
    match snapshot {
        crate::elements::ElementSnapshot::Layer(layer) => match &layer.declaration {
            crate::elements::LayerDeclaration::Primary(description, ..) => {
                collector.add_primary_layer(description)?;
            }
            crate::elements::LayerDeclaration::Authored(authored) => {
                collector.add_authored(Some(authored), &authored.elements)?;
            }
            crate::elements::LayerDeclaration::Points(points) => {
                collector.add_points_layer(&points.layer)?;
            }
            crate::elements::LayerDeclaration::BarPoints(_) => {}
        },
        crate::elements::ElementSnapshot::Element(element) => {
            if let Some(env) = element.closed_env.as_ref() {
                if let Some(layer) = env.authored_layer.as_ref() {
                    if !layer.visible {
                        return Ok(Vec::new());
                    }
                    collector.add_authored(Some(layer), std::slice::from_ref(element))?;
                } else {
                    collector.add_authored(None, std::slice::from_ref(element))?;
                }
            } else {
                collector.add_authored(None, std::slice::from_ref(element))?;
            }
        }
    }
    Ok(collector.ids)
}

fn resolve_xy_pairs(
    ix: Option<&[f64]>,
    iy: Option<&[f64]>,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
) -> Vec<Option<(f64, f64)>> {
    if let (Some(xv), Some(yv)) = (ix, iy) {
        return xv
            .iter()
            .zip(yv)
            .map(|(&x, &y)| (x.is_finite() && y.is_finite()).then_some((x, y)))
            .collect();
    }
    let Some(l) = layer else {
        return Vec::new();
    };
    let (Some(xv), Some(yv)) = (&l.x, &l.y) else {
        return Vec::new();
    };
    let n = xv.len().min(yv.len());
    (0..n)
        .map(|i| {
            Some((
                axis_coord(xv, i, frame, true)?,
                axis_coord(yv, i, frame, false)?,
            ))
        })
        .collect()
}

fn resolve_ribbon_rows(
    x: Option<&[f64]>,
    lo: Option<&[f64]>,
    hi: Option<&[f64]>,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
) -> Vec<Option<(f64, f64, f64)>> {
    if let (Some(xv), Some(lv), Some(uv)) = (x, lo, hi) {
        return xv
            .iter()
            .zip(lv)
            .zip(uv)
            .map(|((&x, &l), &u)| [x, l, u].iter().all(|v| v.is_finite()).then_some((x, l, u)))
            .collect();
    }
    let Some(l) = layer else {
        return Vec::new();
    };
    let (Some(xv), Some(lv), Some(uv)) = (&l.x, &l.lower, &l.upper) else {
        return Vec::new();
    };
    let n = xv.len().min(lv.len()).min(uv.len());
    (0..n)
        .map(|i| {
            let x = axis_coord(xv, i, frame, true)?;
            let lo = lv.get(i).flatten().filter(|v| v.is_finite())?;
            let hi = uv.get(i).flatten().filter(|v| v.is_finite())?;
            Some((x, lo, hi))
        })
        .collect()
}

fn row_group_key(layer: &AuthoredLayer, row: usize) -> Option<RawKey> {
    layer
        .group
        .as_ref()
        .or(layer.hue.as_ref())
        .and_then(|c| c.key_values().key_at(row))
}

fn group_indices(
    n: usize,
    layer: Option<&AuthoredLayer>,
    mask: Option<&[bool]>,
) -> Result<Vec<Vec<usize>>> {
    let Some(l) = layer else {
        return Ok(vec![(0..n)
            .filter(|&i| mask.is_none_or(|m| m.get(i).copied().unwrap_or(false)))
            .collect()]);
    };
    Ok(polyline::partitions(n, l, mask)?
        .into_iter()
        .map(|(idx, _)| idx)
        .collect())
}

/// First retained row determines order, including the anonymous missing-key
/// bucket. Never compare a renderer level or a representative colour.
fn group_indices_with_keys(
    n: usize,
    layer: &AuthoredLayer,
    mask: Option<&[bool]>,
) -> Result<Vec<(Vec<usize>, Option<RawKey>)>> {
    grouped_indices(n, mask, |i| row_group_key(layer, i))
}

fn build_custom_context(
    scope: CustomElementScope,
    layer: &AuthoredLayer,
    slots: Vec<usize>,
    group: Option<RawKey>,
) -> CustomElementContext {
    let source_rows = slots
        .iter()
        .map(|&s| {
            layer
                .source_rows
                .as_ref()
                .and_then(|sr| sr.as_slice().get(s).copied())
                .unwrap_or(s)
        })
        .collect();
    let x = slots
        .iter()
        .map(|&s| {
            layer
                .x
                .as_ref()
                .and_then(|ax| ax.as_numeric())
                .and_then(|nv| nv.get(s).flatten())
        })
        .collect();
    let y = slots
        .iter()
        .map(|&s| {
            layer
                .y
                .as_ref()
                .and_then(|ax| ax.as_numeric())
                .and_then(|nv| nv.get(s).flatten())
        })
        .collect();
    let x_keys = slots
        .iter()
        .map(|&s| {
            layer
                .x
                .as_ref()
                .and_then(|ax| ax.as_category())
                .and_then(|cv| cv.key_values().key_at(s))
        })
        .collect();
    let y_keys = slots
        .iter()
        .map(|&s| {
            layer
                .y
                .as_ref()
                .and_then(|ax| ax.as_category())
                .and_then(|cv| cv.key_values().key_at(s))
        })
        .collect();
    let text = slots
        .iter()
        .map(|&s| {
            layer
                .text
                .as_ref()
                .and_then(|tv| tv.get(s).flatten().map(str::to_owned))
        })
        .collect();
    CustomElementContext {
        scope,
        row_slots: slots,
        source_rows,
        group,
        x,
        y,
        x_keys,
        y_keys,
        text,
    }
}

/// Shared only within this panel and measurement pass. A cached `None`
/// means this installation had no selected plan in this occurrence.
struct PanelLines<'a> {
    registered: Option<&'a crate::orchestrator::registration::PlotRegistration<'a>>,
    gaps: path_text::gap::Panel<'a>,
    members: MemberOverrides,
    carriers: &'a path_text::NativeLayers<'a>,
    panel: &'a crate::layout::PanelPath,
    primary: Option<&'a crate::plots::line::LinePayload>,
    native: &'a polyline::Sources<'a>,
    installed: std::collections::HashMap<usize, Option<Arc<MeasuredScientificDraw>>>,
}

impl PanelLines<'_> {
    fn ensure(
        &mut self,
        slot: usize,
        measure: impl FnOnce() -> Result<Option<Arc<MeasuredScientificDraw>>>,
    ) -> Result<&Option<Arc<MeasuredScientificDraw>>> {
        use std::collections::hash_map::Entry;
        Ok(match self.installed.entry(slot) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(measure()?),
        })
    }
}

struct AuthoredLayerScaleContext<'a> {
    guide_geometry: std::cell::RefCell<Option<GeometrySnapshot>>,
    source: &'a PlotDescription,
    owner: label_ops::Scope<'a>,
    lines: &'a PanelLines<'a>,
    shared_size_domain: Option<(f64, f64)>,
    shared_color_domain: Option<(f64, f64)>,
    shared_line_width_domain: Option<(f64, f64)>,
    shared_component_domains: Vec<Option<(f64, f64)>>,
    categorical_colors: Option<std::sync::Arc<CategoryColors>>,
    continuous_color_scale: Option<crate::theme::ContinuousColorScale>,
    continuous_color_scale_resolved: bool,
    paint_mappings:
        Option<std::sync::Arc<crate::orchestrator::paint_scales::PaintMappingPreparations>>,
    original_layer: Option<&'a AuthoredLayer>,
}

#[derive(Default)]
struct MemberOverrides {
    member_overrides: std::collections::HashMap<
        crate::elements::model::OverrideKey,
        crate::elements::model::LocalEditRecord,
    >,
    occurrence: Option<crate::layout::PanelPath>,
}

impl<'a> AuthoredLayerScaleContext<'a> {
    fn for_layer(
        source: &'a PlotDescription,
        owner: label_ops::Scope<'a>,
        lines: &'a PanelLines<'a>,
        scope_scales: Option<&crate::orchestrator::registration::EffectiveScaleOverrides>,
        slot: usize,
        layer: &AuthoredLayer,
    ) -> Self {
        let layer_slot = crate::elements::LayerSlot::Added(slot);
        let shared_size_domain = scope_scales
            .and_then(|s| {
                s.numeric_domain(layer_slot, crate::scales::ScaleChannel::PointSize, None)
            })
            .or_else(|| {
                source.shared_channel_domain_for(
                    layer_slot,
                    crate::scales::ScaleChannel::PointSize,
                    None,
                )
            });
        let shared_color_domain = scope_scales
            .and_then(|s| {
                s.numeric_domain(layer_slot, crate::scales::ScaleChannel::PointColor, None)
            })
            .or_else(|| {
                source.shared_channel_domain_for(
                    layer_slot,
                    crate::scales::ScaleChannel::PointColor,
                    None,
                )
            });
        let shared_line_width_domain = scope_scales
            .and_then(|s| {
                s.numeric_domain(layer_slot, crate::scales::ScaleChannel::LineWidth, None)
            })
            .or_else(|| {
                source.shared_channel_domain_for(
                    layer_slot,
                    crate::scales::ScaleChannel::LineWidth,
                    None,
                )
            });
        let arity = match &layer.point_color {
            Some(ColorChannel::Components { values, .. }) => values.len(),
            _ => 0,
        };
        let shared_component_domains = (0..arity)
            .map(|c| {
                scope_scales
                    .and_then(|s| {
                        s.numeric_domain(
                            layer_slot,
                            crate::scales::ScaleChannel::PointColor,
                            Some(c),
                        )
                    })
                    .or_else(|| {
                        source.shared_channel_domain_for(
                            layer_slot,
                            crate::scales::ScaleChannel::PointColor,
                            Some(c),
                        )
                    })
            })
            .collect();
        let categorical_colors = scope_scales
            .and_then(|s| {
                s.categorical_colors(layer_slot, crate::scales::ScaleChannel::PointColor, None)
            })
            .cloned();
        let mounted_color_scale = scope_scales
            .and_then(|scales| {
                scales.continuous_scale(layer_slot, crate::scales::ScaleChannel::PointColor)
            })
            .cloned();
        let paint_mappings = scope_scales
            .and_then(|scales| scales.paint_mappings(layer_slot))
            .cloned();
        let original_layer = source
            .added_layers_spec()
            .iter()
            .find(|entry| entry.slot == slot)
            .and_then(|entry| entry.as_authored());
        Self {
            guide_geometry: std::cell::RefCell::new(None),
            shared_size_domain,
            shared_color_domain,
            shared_line_width_domain,
            shared_component_domains,
            categorical_colors,
            continuous_color_scale_resolved: mounted_color_scale.is_some(),
            continuous_color_scale: mounted_color_scale
                .or_else(|| layer.continuous_color_scale.clone())
                .or_else(|| source.continuous_color_scale_spec().cloned()),
            paint_mappings,
            original_layer,
            source,
            owner,
            lines,
        }
    }

    fn paint_mapping(
        &self,
        element: &crate::data::InstanceId,
        target: crate::elements::AestheticProperty,
    ) -> Option<&crate::orchestrator::paint_scales::PreparedPaintMapping> {
        self.paint_mappings
            .as_ref()
            .and_then(|mappings| mappings.mapping(element, target))
    }

    fn original_layer(&self) -> Option<&'a AuthoredLayer> {
        self.original_layer
    }
}

impl MemberOverrides {
    fn new(source: &PlotDescription, occurrence: Option<&crate::layout::PanelPath>) -> Self {
        let member_overrides = source
            .payload
            .element_overrides
            .iter()
            .filter(|(k, _)| {
                k.selection.is_some()
                    && (k.occurrence.is_none() || k.occurrence.as_ref() == occurrence)
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Self {
            member_overrides,
            occurrence: occurrence.cloned(),
        }
    }

    fn group_edit(
        &self,
        source: &PlotDescription,
        leaf: &crate::data::InstanceId,
        layer: &crate::data::InstanceId,
        key: &crate::data::GroupKey,
        layer_applies: impl Fn() -> bool,
    ) -> Option<crate::elements::model::LocalEditRecord> {
        use crate::elements::model::{ElementSelection, LocalEditRecord, OverrideKey};
        if self.member_overrides.is_empty() {
            return None;
        }
        let mut merged = LocalEditRecord::default();
        for instance in [layer, leaf] {
            for occurrence in std::iter::once(None).chain(self.occurrence.as_ref().map(Some)) {
                if let Some(rec) = source.payload.element_overrides.get(&OverrideKey {
                    instance: instance.clone(),
                    occurrence: occurrence.cloned(),
                    selection: Some(ElementSelection::Group(key.clone())),
                }) {
                    if instance == leaf || layer_applies() {
                        merged.merge_from(rec);
                    }
                }
            }
        }
        (!merged.is_empty()).then_some(merged)
    }

    fn resolve_row_override(
        &self,
        el_id: &crate::data::InstanceId,
        layer: Option<&AuthoredLayer>,
        row_idx: usize,
    ) -> Option<crate::elements::model::LocalEditRecord> {
        crate::elements::ops::authored_row_override(
            &self.member_overrides,
            self.occurrence.as_ref(),
            el_id,
            layer,
            row_idx,
        )
    }
}

enum PreparedRowColors {
    None,
    Fixed(Color),
    PerRow(Vec<Option<Color>>),
}

impl PreparedRowColors {
    #[expect(
        clippy::too_many_lines,
        reason = "handles all five ColorChannel variants with row-mask filtering, explicit/shared domains, and missing fallbacks"
    )]
    fn prepare(
        channel: Option<&ColorChannel>,
        layer: Option<&AuthoredLayer>,
        scales: Option<&AuthoredLayerScaleContext<'_>>,
        row_mask: Option<&[bool]>,
        theme: &ResolvedTheme,
    ) -> Result<Self> {
        if let Some(ch) = channel {
            match ch {
                ColorChannel::Fixed(c) => return Ok(Self::Fixed(*c)),
                ColorChannel::Literal(cols) => {
                    return Ok(Self::PerRow(cols.iter().copied().map(Some).collect()));
                }
                ColorChannel::Numeric { values, .. } => {
                    let selection = scales.and_then(|scope| {
                        scope
                            .continuous_color_scale
                            .as_ref()
                            .map(|scale| (scale, scope.continuous_color_scale_resolved))
                    });
                    let sel = match selection {
                        Some((scale, true)) => scale.clone(),
                        Some((scale, false)) => scale.resolved_in(theme.color_scales())?,
                        None => match layer.and_then(|l| l.continuous_color_scale.as_ref()) {
                            Some(scale) => scale.resolved_in(theme.color_scales())?,
                            None => crate::theme::ContinuousColorScale::sequential(None, None)?
                                .resolved_in(theme.color_scales())?,
                        },
                    };
                    let active_finite: Vec<f64> = (0..values.len())
                        .filter(|&i| row_mask.is_none_or(|m| m.get(i).copied().unwrap_or(false)))
                        .filter_map(|i| values.get(i).flatten())
                        .filter(|x| x.is_finite())
                        .collect();
                    let domain = if let Some(shared) = scales.and_then(|s| s.shared_color_domain) {
                        shared
                    } else if let Some(explicit) = sel.get_domain() {
                        sel.get_normalization()
                            .validate_domain(explicit.as_pair())?;
                        explicit.as_pair()
                    } else if !active_finite.is_empty() {
                        sel.prepared_domain(&active_finite, "overlay point_color")?
                            .as_pair()
                    } else {
                        return Ok(Self::PerRow(vec![sel.get_extremes().missing; values.len()]));
                    };
                    let resolved = crate::theme::ContinuousColors::selected(domain, &sel)?;
                    let mut out = Vec::with_capacity(values.len());
                    for row in 0..values.len() {
                        if row_mask.is_some_and(|m| !m.get(row).copied().unwrap_or(false)) {
                            out.push(None);
                            continue;
                        }
                        let c = match values.get(row).flatten() {
                            Some(v) => Some(resolved.color_rgba(Some(v))?),
                            None => resolved.missing_color(),
                        };
                        out.push(c);
                    }
                    return Ok(Self::PerRow(out));
                }
                ColorChannel::Categorical(cats) => {
                    return Ok(Self::PerRow(categorical_colors(
                        cats,
                        scales.and_then(|s| s.categorical_colors.as_deref()),
                        row_mask,
                    )?));
                }
                ColorChannel::Components { values, scale, .. } => {
                    let n = values.first().map_or(0, crate::NumericValues::len);
                    let selected = (0..n).filter(|&row| {
                        row_mask.is_none_or(|mask| mask.get(row).copied().unwrap_or(false))
                    });
                    let mut rows = selected.peekable();
                    let mut domains = if rows.peek().is_none() {
                        (0..scale.arity())
                            .map(|i| {
                                scale
                                    .get_component_domain(i)
                                    .map(crate::theme::ColorDomain::as_pair)
                                    .or_else(|| {
                                        scales
                                            .and_then(|ctx| ctx.shared_component_domains.get(i))
                                            .copied()
                                            .flatten()
                                    })
                                    .unwrap_or((0.0, 1.0))
                            })
                            .collect()
                    } else {
                        scale.train_numeric_domains(values, rows)?
                    };
                    if let Some(ctx) = scales {
                        for (i, slot) in domains.iter_mut().enumerate() {
                            if let Some(Some(shared)) = ctx.shared_component_domains.get(i) {
                                *slot = *shared;
                            }
                        }
                    }
                    let resolved = scale.prepare(&domains, Some(theme.color_scales()))?;
                    let mut out = Vec::with_capacity(n);
                    let mut tuple = vec![None; values.len()];
                    for row in 0..n {
                        if row_mask.is_some_and(|mask| !mask.get(row).copied().unwrap_or(false)) {
                            out.push(None);
                            continue;
                        }
                        let mut complete = true;
                        for (value, column) in tuple.iter_mut().zip(values) {
                            *value = column.get(row).flatten();
                            complete &= value.is_some();
                        }
                        if !complete && scale.get_missing().is_none() {
                            out.push(None);
                        } else {
                            out.push(Some(resolved.color(&tuple)?));
                        }
                    }
                    return Ok(Self::PerRow(out));
                }
            }
        }
        if let Some(hue) = layer.and_then(|l| l.hue.as_ref()) {
            return Ok(Self::PerRow(categorical_colors(
                hue,
                scales.and_then(|s| s.categorical_colors.as_deref()),
                row_mask,
            )?));
        }
        Ok(Self::None)
    }

    fn color_at(&self, row: usize) -> Option<Color> {
        match self {
            Self::None => None,
            Self::Fixed(c) => Some(*c),
            Self::PerRow(vec) => vec.get(row).copied().flatten(),
        }
    }
}

fn categorical_colors(
    cats: &crate::CategoryValues,
    colors: Option<&CategoryColors>,
    row_mask: Option<&[bool]>,
) -> Result<Vec<Option<Color>>> {
    let colors = colors.ok_or_else(|| {
        Error::Render("authored layer categorical color mapping was not prepared".into())
    })?;
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, cats.len())?;
    for row in 0..cats.len() {
        crate::operation::check()?;
        if row_mask.is_some_and(|mask| !mask.get(row).copied().unwrap_or(false)) {
            out.push(None);
            continue;
        }
        let Some(key) = cats.key_values().key_at(row) else {
            out.push(None);
            continue;
        };
        let (red, green, blue) = colors.color_key(&key)?;
        out.push(Some(Color::rgb(red, green, blue)));
    }
    Ok(out)
}

#[cfg(test)]
mod point_fill_tests {
    use super::{replace_solid_alpha, CanonicalSvgPaint, Color};

    #[test]
    fn point_alpha_replaces_only_present_solid_fill() -> crate::Result<()> {
        let color = Color::rgba(71, 101, 201, 0.4)?;
        let mut fill = Some(CanonicalSvgPaint::Solid(color));
        replace_solid_alpha(&mut fill, Some(0.45));
        assert!(matches!(fill, Some(CanonicalSvgPaint::Solid(actual))
            if actual == color.with_alpha(0.45)));
        replace_solid_alpha(&mut fill, Some(0.0));
        assert!(matches!(fill, Some(CanonicalSvgPaint::Solid(actual))
            if actual == color.with_alpha(0.0)));

        let mut absent = None;
        replace_solid_alpha(&mut absent, Some(0.45));
        assert!(absent.is_none());

        let mut hatch = Some(CanonicalSvgPaint::Hatch {
            angle: 0.0,
            spacing: 4.0,
            width: 1.0,
            color,
            background: None,
            origin: (0.0, 0.0),
            transform: None,
        });
        replace_solid_alpha(&mut hatch, Some(0.45));
        assert!(
            matches!(hatch, Some(CanonicalSvgPaint::Hatch { color: actual, .. })
            if actual == color)
        );
        Ok(())
    }
}
