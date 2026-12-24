//! Place each selected line along its measured guide, preserving shaped units.

mod baseline;
mod batch;
pub(super) mod gap;
pub(super) use baseline::ink::project as project_ink;
use batch::Batch;

use super::{AuthoredLayer, AuthoredLayerScaleContext, FrameContext, MemberOverrides, Transform2D};
use crate::builder::PlotDescription;
use crate::data::GroupKey;
use crate::elements::ops::path_text::{self, Carrier};
use crate::elements::{LayerSlot, Path2D, PathTextCarrier, PathTextGuide};
use crate::layout::text::font_fit::path as path_fit;
use crate::layout::text::path::{PathPlan, PathUnits};
use crate::plots::line::{LinePayload, LineRoute, PreparedLine};
use crate::render::backend::{PlacedText, PlannedTextPlacement};
use crate::{Error, Result};
use std::borrow::Cow;

enum GuidePath<'a> {
    Source(Cow<'a, Path2D>),
    Record(&'a Path2D, &'static str),
    ProjectedLine(Path2D),
}

impl GuidePath<'_> {
    fn path(&self) -> &Path2D {
        match self {
            Self::Source(path) => path,
            Self::Record(path, _) => path,
            Self::ProjectedLine(path) => path,
        }
    }

    fn source_contour(&self, contour: usize) -> usize {
        match self {
            Self::Source(_) | Self::Record(..) => contour,
            // Breaks in the projected commands all belong to one route.
            Self::ProjectedLine(_) => 0,
        }
    }
}

/// A source or selected screen polyline for this panel only. Reference resolution is independent
/// of the order (and visibility) of the two drawing operations.
pub(super) struct ResolvedGuide<'a> {
    guide: &'a PathTextGuide,
    geometry: GuidePath<'a>,
    group: Option<&'a GroupKey>,
    transform: Transform2D,
}

impl ResolvedGuide<'_> {
    fn placement_error(&self, scales: Option<&AuthoredLayerScaleContext<'_>>, err: Error) -> Error {
        let Some(ctx) = scales else { return err };
        let panel = ctx.lines.panel;
        if let Some(key) = self.group {
            return err.with_prefix(&format!("native polyline group {key:?} in panel {panel:?}"));
        }
        if let (GuidePath::Record(_, kind), PathTextCarrier::Element(reference)) =
            (&self.geometry, &self.guide.carrier)
        {
            return err.with_prefix(&format!(
                "native {kind} {:?} {:?} in panel {panel:?}",
                reference.layer_slot(),
                reference.selection()
            ));
        }
        err
    }
}

/// Use the actual registration (including source-view and split masks) for
/// admitting text edits. The edits themselves belong to the host label.
pub(super) fn prepared_line<'a>(
    host: &'a crate::orchestrator::registration::PlotRegistration<'_>,
    el: &crate::Element,
) -> Option<&'a PreparedLine> {
    let registered = match path_text::dependency(el)?.layer_slot()? {
        LayerSlot::Primary => host,
        LayerSlot::Added(_) => {
            let (slot, sci) = path_text::installed(host.source, el)?;
            let ov = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                &host.scientific_overlays,
                slot,
            )?;
            if ov.registration.source.identity != sci.source.identity {
                return None;
            }
            &ov.registration
        }
    };
    match registered.family.as_ref() {
        crate::orchestrator::registration::FamilyRef::Line { marks, .. } => Some(marks),
        _ => None,
    }
}

pub(super) struct SelectedLine<'a> {
    pub(super) payload: &'a LinePayload,
    source: &'a PlotDescription,
    slot: LayerSlot,
}

impl SelectedLine<'_> {
    fn carrier(
        &self,
        route: &LineRoute<'_>,
        owner: path_text::Scope<'_>,
        lines: &super::PanelLines<'_>,
        height: f64,
        record: impl FnMut(usize, std::ops::Range<usize>) -> Result<()>,
    ) -> Result<Path2D> {
        let path = route.carrier(height, record).map_err(|e| {
            e.with_prefix(&format!(
                "{:?} {:?} carrier group {:?} in panel {:?}",
                self.slot,
                self.source.kind(),
                route.key,
                lines.panel
            ))
        })?;
        // Line edits belong to the scientific source, text edits to the host.
        let edit = crate::elements::ops::resolve_primary_mark_override(
            self.source,
            Some(owner.placement),
            crate::elements::ElementRole::Line,
            None,
            None,
            None,
            route.key,
            None,
            lines.members.occurrence.as_ref(),
        );
        Ok(crate::elements::primary_emit::apply_path_transform(
            path, &edit,
        ))
    }
}

fn selected_line<'a>(
    lines: &'a super::PanelLines<'_>,
    slot: LayerSlot,
    source: &'a PlotDescription,
) -> Result<SelectedLine<'a>> {
    let (payload, source) = match slot {
        LayerSlot::Primary => lines.primary.map(|line| (line, source)),
        LayerSlot::Added(index) => lines
            .installed
            .get(&index)
            .and_then(Option::as_ref)
            .and_then(|draw| {
                if draw.primary_context.mount != slot.into()
                    || draw.primary_context.layer_identity != source.identity
                    || draw.owner != *lines.panel
                {
                    return None;
                }
                match &draw.marks.payload {
                    crate::layout::interior::MarkPayload::Line(line) => Some((line, &draw.source)),
                    _ => None,
                }
            }),
    }
    .ok_or_else(|| {
        Error::Render(
            format!(
                "{slot:?} {:?} carrier has no prepared route in panel {:?}",
                source.kind(),
                lines.panel
            )
            .into(),
        )
    })?;
    Ok(SelectedLine {
        payload,
        source,
        slot,
    })
}

// Carrier ink and labels may occur in either order. Keep a single effective
// layer and slot mask for each referenced native layer in this measurement:
// copying an edited inline collection per label would be quadratic.
#[derive(Default)]
pub(super) struct NativeLayers<'a> {
    pub(super) views: std::collections::HashMap<crate::data::InstanceId, NativeView<'a>>,
    pub(super) gap_hosts: Vec<crate::data::InstanceId>,
}

pub(super) struct NativeView<'a> {
    pub(super) layer: std::borrow::Cow<'a, AuthoredLayer>,
    pub(super) group: Option<(f64, super::BlendMode, super::Isolation)>,
    mask: Option<Vec<bool>>,
    pub(super) records: super::record::Sources<'a>,
    pub(super) anchors:
        std::collections::HashMap<crate::data::InstanceId, std::cell::OnceCell<(f64, f64)>>,
}

impl<'a> NativeLayers<'a> {
    pub(super) fn new(
        source: &'a PlotDescription,
        cell: Option<&crate::layout::FacetCell>,
        panel: &crate::layout::PanelPath,
        theme: &super::ResolvedTheme,
    ) -> Result<Self> {
        use std::borrow::Cow;
        let entries = source.added_layers_spec();
        let mut slots = std::collections::HashMap::new();
        let mut gap_hosts = Vec::new();
        for entry in entries {
            let Some(host) = entry.as_authored() else {
                continue;
            };
            let mut gap = false;
            for el in super::authored_declarations(&host.elements) {
                if let Some(reference) = path_text::dependency(el) {
                    slots
                        .entry(reference.scientific_slot()?)
                        .or_insert_with(Vec::new)
                        .push(reference);
                    gap |= matches!(&el.kind, super::ElementKind::PathText { guide, .. } if guide.gap.is_some());
                }
            }
            if gap
                && host
                    .facet_target
                    .as_ref()
                    .is_none_or(|t| t.matches_panel(cell, panel))
            {
                slots.entry(LayerSlot::Added(entry.slot)).or_default();
                gap_hosts.push(host.id.clone());
            }
        }
        let mut layers = std::collections::HashMap::new();
        for entry in entries {
            crate::operation::check()?;
            let Some(refs) = slots.get(&LayerSlot::Added(entry.slot)) else {
                continue;
            };
            let Some(raw) = entry.as_authored() else {
                continue;
            };
            let overrides = &source.payload.element_overrides;
            let (layer, group) = if overrides.is_empty() {
                (Cow::Borrowed(raw), None)
            } else {
                let (patched, group) = super::apply_authored_layer_overrides(
                    raw,
                    overrides,
                    cell.map(|_| panel),
                    theme,
                )?;
                (Cow::Owned(patched), group)
            };
            layers.insert(
                raw.id.clone(),
                NativeView {
                    layer,
                    group,
                    mask: raw.row_mask(cell),
                    records: super::record::Sources::new(raw, refs)?,
                    // Only declaration groups have a unique frame. Repeated
                    // marker prototypes must resolve at each occurrence.
                    anchors: super::authored_declarations(&raw.elements)
                        .filter(|el| {
                            el.at.is_some() && matches!(el.kind, super::ElementKind::Group { .. })
                        })
                        .map(|el| (el.id.clone(), std::cell::OnceCell::new()))
                        .collect(),
                },
            );
        }
        Ok(Self {
            views: layers,
            gap_hosts,
        })
    }

    pub(super) fn get(&self, layer: &AuthoredLayer) -> Option<&NativeView<'a>> {
        self.views.get(&layer.id)
    }
}

pub(super) fn row_mask<'a>(
    layer: &AuthoredLayer,
    scales: Option<&'a AuthoredLayerScaleContext<'_>>,
    cell: Option<&crate::layout::FacetCell>,
) -> Option<std::borrow::Cow<'a, [bool]>> {
    if let Some(view) = scales.and_then(|ctx| ctx.lines.carriers.get(layer)) {
        return view.mask.as_deref().map(Cow::Borrowed);
    }
    layer.row_mask(cell).map(Cow::Owned)
}

fn projected_transform(frame: &mut FrameContext<'_>) -> Transform2D {
    *frame = frame.without_local_shift().without_post_affine();
    Transform2D::figure_px()
}

fn native_transform(
    native: &path_text::NativePath<'_>,
    source: &PlotDescription,
    lines: &super::PanelLines<'_>,
    frame: &mut FrameContext<'_>,
) -> Result<Transform2D> {
    let view = lines
        .carriers
        .get(native.layer)
        .ok_or_else(|| Error::Render("unregistered native pathtext layer".into()))?;
    let layer = view.layer.as_ref();
    let mut tf = match super::fit_layer_viewport(source, layer, frame)? {
        Some((tf, _)) => super::bind_layer_axes(layer, tf),
        None => super::layer_base_transform(layer, frame.projection.is_some()),
    };
    let mut local = false;
    for el in native.chain(layer) {
        tf = super::effective_element_transform(el, &tf, local)?;
        if matches!(el.kind, crate::elements::ElementKind::Group { .. }) {
            *frame = super::group_child_frame(
                el,
                &super::frame_with_secondary_temporal(frame, &tf),
                Some(view),
            );
            local |= el.at.is_some();
        } else if let Some(slot) = native.row {
            if view
                .mask
                .as_deref()
                .is_some_and(|m| m.get(slot) != Some(&true))
            {
                return Err(Error::Render(
                    format!(
                        "{} row_slot({slot}) is not retained in panel {:?}",
                        super::record::name(el),
                        lines.panel
                    )
                    .into(),
                ));
            }
            let edit = lines
                .members
                .resolve_row_override(&el.id, Some(layer), slot);
            tf = super::record::transform(el, tf, edit.as_ref())?;
        }
    }
    Ok(tf)
}

/// Resolve the same original slot as paint, in the effective frame after
/// member edits. A Projected spline is already in figure CSS coordinates.
fn record_guide<'a>(
    native: &path_text::NativePath<'_>,
    lines: &super::PanelLines<'a>,
    frame: &FrameContext<'_>,
    tf: Transform2D,
    slot: usize,
) -> Result<(&'a Path2D, Transform2D)> {
    let view = lines
        .carriers
        .get(native.layer)
        .ok_or_else(|| Error::Render("unregistered pathtext record layer".into()))?;
    let el = native.chain(&view.layer).last().expect("record leaf");
    let frame = super::frame_with_secondary_temporal(frame, &tf);
    let Some(path) = super::record::source(
        el,
        Some(&view.layer),
        &frame,
        &tf,
        slot,
        Some(lines.carriers),
    )?
    else {
        let reason = if matches!(el.kind, crate::elements::ElementKind::Arc { .. }) {
            "missing arc coordinates, radius or angles"
        } else {
            "missing endpoints or unavailable endpoint projection"
        };
        return Err(Error::Render(
            format!(
                "{} row_slot({slot}) has {reason} in panel {:?}",
                super::record::name(el),
                lines.panel
            )
            .into(),
        ));
    };
    let std::borrow::Cow::Borrowed(path) = path else {
        return Err(Error::Render("unregistered pathtext record slot".into()));
    };
    let transform = if super::record::in_css(el) {
        Transform2D::figure_px()
    } else {
        tf
    };
    Ok((path, transform))
}

fn resolve<'a>(
    guide: &'a PathTextGuide,
    layer: Option<&AuthoredLayer>,
    mask: Option<&[bool]>,
    inherited: &Transform2D,
    scales: Option<&super::AuthoredLayerScaleContext<'a>>,
    frame: &mut FrameContext<'_>,
) -> Result<ResolvedGuide<'a>> {
    let mut selected = None;
    let (path, transform) = match &guide.carrier {
        PathTextCarrier::Path(path) => (GuidePath::Source(Cow::Borrowed(path)), inherited.clone()),
        PathTextCarrier::LayerXY => {
            let owner = layer
                .ok_or_else(|| Error::Data("pathtext LayerXY requires its owning layer".into()))?;
            let path = super::polyline::Route::layer_xy(owner, mask, frame)
                .map_err(|e| e.with_prefix("LayerXY"))?;
            (GuidePath::Source(Cow::Owned(path)), inherited.clone())
        }
        PathTextCarrier::Element(reference) => {
            let context = scales.ok_or_else(|| {
                Error::Data("referenced pathtext requires its owning Plot".into())
            })?;
            let source = context.source;
            let native = match path_text::resolve_installed(source, context.owner, reference)? {
                Carrier::Native(path) => path,
                Carrier::Line { source, group, .. } => {
                    let slot = reference.scientific_slot()?;
                    let line = selected_line(context.lines, slot, source)?;
                    let route =
                        line.payload
                            .route(group, slot, source.kind(), context.lines.panel)?;
                    let path = line.carrier(
                        &route,
                        context.owner,
                        context.lines,
                        frame.figure_height,
                        |_, _| Ok(()),
                    )?;
                    return Ok(ResolvedGuide {
                        guide,
                        geometry: GuidePath::ProjectedLine(path),
                        group: None,
                        transform: Transform2D::figure_px(),
                    });
                }
            };
            let mut tf = native_transform(&native, context.source, context.lines, frame)?;
            if let Some(slot) = native.row {
                let (path, transform) = record_guide(&native, context.lines, frame, tf, slot)?;
                return Ok(ResolvedGuide {
                    guide,
                    geometry: GuidePath::Record(path, super::record::name(native.leaf)),
                    group: None,
                    transform,
                });
            }
            let path = if let Some(path) = native.leaf.get_path() {
                path
            } else {
                let bound_frame = super::frame_with_secondary_temporal(frame, &tf);
                let routes =
                    context
                        .lines
                        .native
                        .routes(native.leaf, native.layer, &bound_frame, &tf)?;
                let (key, route) = routes.select(
                    native.group,
                    reference.scientific_slot()?,
                    context.lines.panel,
                )?;
                selected = key;
                if route.projected {
                    tf = projected_transform(frame);
                }
                &route.path
            };
            (GuidePath::Source(Cow::Borrowed(path)), tf)
        }
    };
    Ok(ResolvedGuide {
        guide,
        geometry: path,
        group: selected,
        transform,
    })
}

/// Resolve edits by original group, never by label ordinal or a row of the
/// carrier. Use the same precedence for font admission and placement.
pub(super) fn edited_group(
    source: &crate::builder::PlotDescription,
    members: &MemberOverrides,
    el: &crate::Element,
    layer: &AuthoredLayer,
    key: &GroupKey,
    theme: &super::ResolvedTheme,
) -> Option<crate::Element> {
    let merged = members.group_edit(source, &el.id, &layer.id, key, || {
        path_text::label(layer).is_some_and(|label| label.id == el.id)
    })?;
    let mut edited = el.clone();
    super::apply_text_record_to_element(&mut edited, &merged, Some(theme));
    if let Some(v) = merged.visible {
        edited.visible = Some(v);
    }
    Some(edited)
}

/// Only eligible members request carrier geometry. An unchanged paragraph
/// can share its analysis, but line selection needs the member's actual Q.
struct Label<'a, 'src> {
    text: &'a crate::Text,
    appearance: crate::text::TextAppearance<'a>,
    request: &'a crate::text::TextRequestContext<'a, 'src>,
    scope: &'a crate::layout::fit::FitScope,
    shared: Option<&'a mut path_fit::Shared>,
}

impl Label<'_, '_> {
    fn bend_fonts(
        &self,
        guide: &PathTextGuide,
    ) -> Result<Option<crate::font::canonical::PreparedFontEnvironment>> {
        guide
            .bend
            .then(|| self.request.text.prepared_font_environment().cloned())
            .transpose()
    }
}

fn member<'a, 'src>(
    el: &'a crate::Element,
    edited: Option<&'a crate::Element>,
    request: &'a crate::text::TextRequestContext<'a, 'src>,
    scope: &'a crate::layout::fit::FitScope,
    shared: &'a mut path_fit::Shared,
) -> Result<(Option<Label<'a, 'src>>, f64)> {
    let item = edited.unwrap_or(el);
    let text = item.kind.declared_text().expect("pathtext");
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    let size = appearance.theme.get_font_size();
    if item.visible == Some(false) || appearance.hidden() {
        return Ok((None, size));
    }
    let fit = appearance.layout.and_then(crate::text::TextLayout::get_fit);
    if item.at.is_some()
        || item.anchor.is_some()
        || item.rotation.is_some()
        || !item.path_effects.is_empty()
        || item.range_effect == Some(crate::elements::GuideRangeEffect::Include)
        || appearance
            .layout
            .is_some_and(crate::elements::path_text::conflicting_layout)
    {
        return Err(Error::Data(
            "pathtext requires path-owned placement without block wrapping or visible overflow"
                .into(),
        ));
    }
    let shared = (edited.is_none() || Some(text) == el.kind.declared_text()).then_some(shared);
    let hidden_size = fit.and_then(|f| f.get_minimum()).unwrap_or(size);
    Ok((
        Some(Label {
            text,
            appearance,
            request,
            scope,
            shared,
        }),
        hidden_size,
    ))
}

fn repeated_carrier<'a>(
    guide: &'a PathTextGuide,
    context: &AuthoredLayerScaleContext<'a>,
) -> Result<(LayerSlot, Carrier<'a>)> {
    let PathTextCarrier::Element(reference) = &guide.carrier else {
        return Err(Error::Data(
            "pathtext repeat_groups requires a line reference".into(),
        ));
    };
    Ok((
        reference.scientific_slot()?,
        path_text::resolve_installed_guide(context.source, context.owner, reference, true)?,
    ))
}

/// Hidden ancestors still own one text occurrence per retained original key.
/// No coordinate projection or font admission is needed for this lookup.
pub(super) fn visit_keys(
    guide: &PathTextGuide,
    ctx: &AuthoredLayerScaleContext<'_>,
    mut visit: impl FnMut(&GroupKey) -> Result<()>,
) -> Result<()> {
    let (slot, carrier) = repeated_carrier(guide, ctx)?;
    match carrier {
        Carrier::Line { source, .. } => {
            for route in selected_line(ctx.lines, slot, source)?.payload.routes() {
                visit(route.key.expect("repeated scientific group"))?;
            }
        }
        Carrier::Native(native) => {
            let keys = ctx
                .lines
                .native
                .partitions
                .keys(&native.leaf.id)
                .ok_or_else(|| Error::Render("missing native polyline partition".into()))?;
            for key in keys {
                visit(key)?;
            }
        }
    }
    Ok(())
}

enum Operand<'r, 'a> {
    Native(&'r super::polyline::Route),
    Scientific(&'a SelectedLine<'a>, LineRoute<'a>),
}

impl<'r> Operand<'r, '_> {
    fn geometry(self, ctx: &AuthoredLayerScaleContext<'_>, height: f64) -> Result<GuidePath<'r>> {
        Ok(match self {
            Self::Native(route) => GuidePath::Source(Cow::Borrowed(route.guide()?)),
            Self::Scientific(line, route) => GuidePath::ProjectedLine(line.carrier(
                &route,
                ctx.owner,
                ctx.lines,
                height,
                |_, _| Ok(()),
            )?),
        })
    }
}

// A route with no retained segments fails before the first assignment.
fn route_error(guide: &PathTextGuide, error: Error) -> Error {
    if let Some(part) = guide.line_parts.as_ref().and_then(|p| p.first()) {
        error.with_prefix(&format!("preparing route for line 1, part {part}"))
    } else {
        error
    }
}

fn repeated_routes<'r>(
    ctx: &'r AuthoredLayerScaleContext<'_>,
    carrier: &Carrier<'_>,
    frame: &mut FrameContext<'_>,
) -> Result<(Transform2D, Option<super::polyline::Routes<'r>>)> {
    let Carrier::Native(native) = carrier else {
        return Ok((Transform2D::figure_px(), None));
    };
    let mut tf = native_transform(native, ctx.source, ctx.lines, frame)?;
    *frame = super::frame_with_secondary_temporal(frame, &tf);
    let routes = ctx
        .lines
        .native
        .routes(native.leaf, native.layer, frame, &tf)?;
    if routes.projected() {
        tf = projected_transform(frame);
    }
    Ok((tf, Some(routes)))
}

#[expect(
    clippy::too_many_arguments,
    reason = "one shared text plan and the group spans of one panel"
)]
pub(super) fn emit<'r>(
    el: &crate::Element,
    guide: &'r PathTextGuide,
    layer: Option<&AuthoredLayer>,
    mask: Option<&[bool]>,
    scales: Option<&'r AuthoredLayerScaleContext<'_>>,
    transform: &Transform2D,
    frame: &FrameContext<'_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    mut append: impl FnMut(Option<&GroupKey>, Option<PlacedText>, f64) -> Result<()>,
) -> Result<()> {
    guide.validate_parts()?;
    if guide.gap.is_some() {
        return gap::emit(el, scales, append);
    }
    let mut shared = path_fit::Shared::default();
    if !guide.repeat_groups {
        let (label, size) = member(el, None, request, scope, &mut shared)?;
        let Some(label) = label else {
            return append(None, None, size);
        };
        let mut frame = *frame;
        let resolved = resolve(guide, layer, mask, transform, scales, &mut frame)?;
        let frame = super::frame_with_secondary_temporal(&frame, &resolved.transform);
        let placed =
            place(label, &resolved, &frame).map_err(|err| resolved.placement_error(scales, err))?;
        return append(None, placed, size);
    }
    let (Some(layer), Some(ctx)) = (layer, scales) else {
        return Err(Error::Data(
            "pathtext repeat_groups requires its owning Plot".into(),
        ));
    };
    let (slot, carrier) = repeated_carrier(guide, ctx)?;
    let panel = ctx.lines.panel;
    let mut frame = *frame;
    let (tf, routes) = repeated_routes(ctx, &carrier, &mut frame)?;
    let mut batch = Batch::new(request, scope);
    let mut paragraphs = Vec::new();
    let place =
        |member: Continuation<Baselines>, pens| member.place(pens, guide, frame.figure_height);
    let mut emit_group = |key: &GroupKey, route: Operand<'r, '_>| -> Result<()> {
        crate::operation::check()?;
        let edited = edited_group(
            ctx.source,
            &ctx.lines.members,
            el,
            layer,
            key,
            request.theme,
        );
        let positioned = || -> Result<_> {
            let (label, size) = member(el, edited.as_ref(), request, scope, &mut shared)?;
            let slot = batch.slot(Some(key), size)?;
            let Some(label) = label else { return Ok(()) };
            let resolved = ResolvedGuide {
                guide,
                group: None,
                geometry: route
                    .geometry(ctx, frame.figure_height)
                    .map_err(|e| route_error(guide, e))?,
                transform: tf.clone(),
            };
            if guide.continue_parts {
                Direct::stage(&mut paragraphs, label, slot, resolved, &frame)?;
                return Ok(());
            }
            let mut member = Continuation::direct(slot, &resolved, &frame)?;
            if let Some(measured) = member.measure(label, guide)? {
                batch.stage(member, measured, place)?;
            }
            Ok(())
        };
        positioned().map_err(|e| e.with_prefix(&format!("group {key:?} in panel {panel:?}")))
    };
    match carrier {
        Carrier::Native(_) => {
            for (key, path) in routes.expect("native routes").keyed() {
                emit_group(key, Operand::Native(path))?;
            }
        }
        Carrier::Line { source, .. } => {
            let line = selected_line(ctx.lines, slot, source)?;
            for route in line.payload.routes() {
                let key = route.key.ok_or_else(|| {
                    Error::Render("missing original group on repeated line".into())
                })?;
                emit_group(key, Operand::Scientific(&line, route))?;
            }
        }
    }
    Direct::finish(paragraphs, &mut batch, guide, &frame)
        .map_err(|e| e.with_prefix(&format!("panel {panel:?}")))?;
    let placements = batch
        .finish(el, place)
        .map_err(|e| e.with_prefix(&format!("panel {panel:?}")))?;
    for item in placements {
        append(item.group.as_ref(), item.placed, item.size)?;
    }
    Ok(())
}

fn place(
    label: Label<'_, '_>,
    resolved: &ResolvedGuide<'_>,
    frame: &FrameContext<'_>,
) -> Result<Option<PlacedText>> {
    if resolved.guide.continue_parts {
        return continue_parts(label, resolved, frame);
    }
    let mut member = Continuation::direct(0, resolved, frame)?;
    let Some(measured) = member.measure(label, resolved.guide)? else {
        return Ok(None);
    };
    member.place(measured.pens, resolved.guide, frame.figure_height)
}

struct Measured<'a> {
    pens: path_fit::Pens,
    edited: Option<&'a crate::Text>,
}

enum Baselines {
    Single(baseline::Part),
    Mapped(std::collections::HashMap<usize, baseline::Part>),
}

impl Baselines {
    fn part(&self, ordinal: usize) -> &baseline::Part {
        match self {
            Self::Single(part) => part,
            Self::Mapped(parts) => &parts[&ordinal],
        }
    }
}

impl Continuation<Baselines> {
    fn direct(slot: usize, resolved: &ResolvedGuide<'_>, frame: &FrameContext<'_>) -> Result<Self> {
        let guide = resolved.guide;
        let geometry = match &guide.line_parts {
            Some(parts) => Baselines::Mapped(baseline::project_parts(resolved, frame, parts)?),
            None => Baselines::Single(baseline::project(resolved, frame)?),
        };
        Self::assigned(slot, geometry, guide, |parts, ordinal| {
            assignment(guide, parts.part(ordinal)).map(Some)
        })
    }

    fn place(
        self,
        pens: path_fit::Pens,
        guide: &PathTextGuide,
        height: f64,
    ) -> Result<Option<PlacedText>> {
        self.finish(
            Selection::Assigned(pens),
            guide,
            |parts, line, window, command| {
                let part = parts.part(line.ordinal);
                line.freeze(window, guide, part, height, command)
            },
        )
    }
}

struct Direct {
    cursor: baseline::Parts,
    parts: Vec<baseline::Part>,
}

type Assignment = (usize, baseline::Window);

fn assignment(guide: &PathTextGuide, part: &baseline::Part) -> Result<Assignment> {
    Ok((part.source_contour, baseline::Window::new(guide, part)?))
}

type Paragraphs<G> = Vec<(path_fit::Flow, Continuation<G>)>;

impl Direct {
    fn stage<'a>(
        paragraphs: &mut Paragraphs<(ResolvedGuide<'a>, Self)>,
        label: Label<'_, '_>,
        slot: usize,
        resolved: ResolvedGuide<'a>,
        frame: &FrameContext<'_>,
    ) -> Result<()> {
        let guide = resolved.guide;
        let direct = Direct::new(&resolved, frame)?;
        let member = Continuation::local(
            label,
            slot,
            (resolved, direct),
            guide,
            |(resolved, direct), _| direct.next(resolved, frame),
        )?;
        crate::data::source::reserve_source(paragraphs, 1)?;
        paragraphs.push(member);
        Ok(())
    }

    fn finish(
        paragraphs: Paragraphs<(ResolvedGuide<'_>, Self)>,
        batch: &mut Batch<'_, '_, Baselines>,
        guide: &PathTextGuide,
        frame: &FrameContext<'_>,
    ) -> Result<()> {
        batch.paragraphs(
            paragraphs,
            guide,
            frame,
            |frame, (resolved, direct), _| direct.next(resolved, frame),
            |frame, member, plan| {
                member.finish(
                    Selection::Flow(plan),
                    guide,
                    |(_, direct), line, window, command| {
                        let part = &direct.parts[line.index];
                        line.freeze(window, guide, part, frame.figure_height, command)
                    },
                )
            },
        )
    }

    fn new(resolved: &ResolvedGuide<'_>, frame: &FrameContext<'_>) -> Result<Self> {
        Ok(Self {
            cursor: baseline::Parts::new(resolved, frame)?,
            parts: Vec::new(),
        })
    }

    fn next(
        &mut self,
        resolved: &ResolvedGuide<'_>,
        frame: &FrameContext<'_>,
    ) -> Result<Option<Assignment>> {
        let Some(part) = self.cursor.next(resolved, frame, resolved.guide.part)? else {
            return Ok(None);
        };
        let window = assignment(resolved.guide, &part)?;
        crate::data::source::reserve_source(&mut self.parts, 1)?;
        self.parts.push(part);
        Ok(Some(window))
    }
}

fn continue_parts(
    label: Label<'_, '_>,
    resolved: &ResolvedGuide<'_>,
    frame: &FrameContext<'_>,
) -> Result<Option<PlacedText>> {
    let guide = resolved.guide;
    let direct = Direct::new(resolved, frame)?;
    let next = |direct: &mut Direct, _| direct.next(resolved, frame);
    let (flow, mut member) = Continuation::local(label, 0, direct, guide, next)?;
    let Some(plan) = flow.finish(|| member.more(guide, next))? else {
        return Ok(None);
    };
    member.finish(
        Selection::Flow(plan),
        guide,
        |direct, line, window, command| {
            let part = &direct.parts[line.index];
            line.freeze(window, guide, part, frame.figure_height, command)
        },
    )
}

type CommandPivot = Option<(PlannedTextPlacement, kurbo::Vec2)>;

/// Retain assignments across local and joint trials. Ordinary labels
/// keep the measured parts; gaps look up the same parallels by route.
struct Continuation<G> {
    bend_fonts: Option<crate::font::canonical::PreparedFontEnvironment>,
    slot: usize,
    geometry: G,
    windows: Vec<(usize, usize, baseline::Window)>,
}

impl<G> Continuation<G> {
    fn assigned(
        slot: usize,
        mut geometry: G,
        guide: &PathTextGuide,
        mut assign: impl FnMut(&mut G, usize) -> Result<Option<Assignment>>,
    ) -> Result<Self> {
        // Resolve the whole map before a width or line-cap miss can hide it.
        let parts = guide
            .line_parts
            .as_deref()
            .unwrap_or(std::slice::from_ref(&guide.part));
        let windows = crate::data::source::collect_source(parts.iter().enumerate().map(
            |(index, &ordinal)| {
                let context = |e: Error| {
                    if guide.line_parts.is_some() {
                        e.with_prefix(&format!("line {}, part {ordinal}", index + 1))
                    } else {
                        e
                    }
                };
                let (contour, window) = assign(&mut geometry, ordinal)
                    .map_err(context)?
                    .ok_or_else(|| context(Error::Render("missing pathtext part".into())))?;
                Ok((ordinal, contour, window))
            },
        ))?;
        Ok(Self {
            bend_fonts: None,
            slot,
            geometry,
            windows,
        })
    }

    fn measure<'a>(
        &mut self,
        label: Label<'a, '_>,
        guide: &PathTextGuide,
    ) -> Result<Option<Measured<'a>>> {
        use crate::layout::fit::FitOutcome;
        self.bend_fonts = label.bend_fonts(guide)?;
        let edited = label.shared.is_none().then_some(label.text);
        let limits = path_fit::Limits::new(self.windows.iter().map(|(ordinal, _, window)| {
            (
                guide.line_parts.as_ref().map(|_| *ordinal),
                window.available,
            )
        }))?;
        let selected = path_fit::measure(
            label.request,
            label.text,
            label.appearance,
            limits,
            label.scope,
            label.shared,
        )?;
        match selected {
            FitOutcome::Measured(pens) => Ok(Some(Measured { pens, edited })),
            FitOutcome::Miss(_)
                if label
                    .appearance
                    .layout
                    .and_then(crate::text::TextLayout::get_overflow)
                    .is_some_and(|o| o.get_failure() == crate::text::TextFailure::Hide) =>
            {
                Ok(None)
            }
            FitOutcome::Miss(miss) if guide.line_parts.is_some() => Err(miss.into_error()),
            FitOutcome::Miss(miss) => Err(miss
                .into_error()
                .with_prefix(&format!("source contour {}", self.windows[0].1))),
        }
    }

    fn local(
        label: Label<'_, '_>,
        slot: usize,
        geometry: G,
        guide: &PathTextGuide,
        mut next: impl FnMut(&mut G, usize) -> Result<Option<Assignment>>,
    ) -> Result<(path_fit::Flow, Self)> {
        let mut member = Self {
            bend_fonts: label.bend_fonts(guide)?,
            slot,
            geometry,
            windows: Vec::new(),
        };
        let flow = path_fit::Flow::local(
            label.request,
            label.text,
            label.appearance,
            label.scope,
            label.shared,
            guide.part,
            || member.more(guide, &mut next),
        )?;
        Ok((flow, member))
    }

    fn more(
        &mut self,
        guide: &PathTextGuide,
        mut next: impl FnMut(&mut G, usize) -> Result<Option<Assignment>>,
    ) -> Result<Option<f64>> {
        crate::operation::check()?;
        let ordinal = guide.part + self.windows.len();
        let Some((contour, window)) = next(&mut self.geometry, ordinal)
            .map_err(|e| e.with_prefix(&format!("part {ordinal}")))?
        else {
            return Ok(None);
        };
        let available = window.available;
        crate::data::source::reserve_source(&mut self.windows, 1)?;
        self.windows.push((ordinal, contour, window));
        Ok(Some(available))
    }

    fn finish(
        mut self,
        selected: Selection,
        guide: &PathTextGuide,
        mut place: impl FnMut(
            &mut G,
            LinePlacement<'_>,
            baseline::Window,
            &mut CommandPivot,
        ) -> Result<PathPlan>,
    ) -> Result<Option<PlacedText>> {
        let (plan, mut prepared, hidden) = match selected {
            Selection::Flow(plan) => (plan, None, false),
            Selection::Assigned(pens) => {
                let hidden = pens.hidden();
                (pens.plan, Some(pens.units.into_iter()), hidden)
            }
        };
        let mut paths = Vec::new();
        crate::data::source::reserve_source(&mut paths, plan.lines.len())?;
        let mut command = None;
        // A smaller selected pen may finish before the last trialled part.
        for (index, (ordinal, contour, window)) in
            self.windows.into_iter().take(plan.lines.len()).enumerate()
        {
            let context = |e: Error| {
                let prefix = if guide.line_parts.is_some() {
                    format!("line {}, ", index + 1)
                } else {
                    String::new()
                };
                e.with_prefix(&format!("{prefix}part {ordinal}, source contour {contour}"))
            };
            let units = match &mut prepared {
                Some(units) => units.next().expect("one pen per assigned line"),
                None => PathUnits::for_line(&plan.lines[index], plan.style.font_size, false)
                    .map_err(context)?,
            };
            let line = LinePlacement {
                bend_fonts: self.bend_fonts.as_ref(),
                plan: &plan,
                index,
                ordinal,
                units,
                hidden,
            };
            paths.push(place(&mut self.geometry, line, window, &mut command).map_err(context)?);
        }
        if hidden {
            return Ok(None);
        }
        Ok(Some(PlacedText {
            placement: command.expect("one or more path lines").0,
            plan: plan.on_paths(paths),
        }))
    }
}

enum Selection {
    Flow(crate::layout::ResolvedTextPlan),
    Assigned(path_fit::Pens),
}

struct LinePlacement<'a> {
    bend_fonts: Option<&'a crate::font::canonical::PreparedFontEnvironment>,
    plan: &'a crate::layout::ResolvedTextPlan,
    index: usize,
    ordinal: usize,
    units: PathUnits,
    hidden: bool,
}

impl LinePlacement<'_> {
    #[expect(clippy::cast_precision_loss, reason = "canonical CSS quanta")]
    fn advance(&self) -> f64 {
        self.plan.lines[self.index].logical_advance_quanta as f64 / 1024.
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "selected text coordinates in canonical CSS quanta"
    )]
    fn freeze(
        self,
        window: baseline::Window,
        guide: &PathTextGuide,
        part: &baseline::Part,
        figure_height: f64,
        command: &mut CommandPivot,
    ) -> Result<PathPlan> {
        use crate::render::backend::{Point2D, TextAnchor};
        let advance = self.advance();
        let Self {
            bend_fonts,
            plan,
            index,
            ordinal,
            units,
            hidden,
        } = self;
        let line = &plan.lines[index];

        // Only an overlong pen needs ports. A fitting neighbour keeps
        // all its ink, including overhang outside the available advance.
        let clip = advance > window.available;
        let station = window.locate(guide, part, advance, clip)?;
        let reading = if station.flipped {
            -station.pen_tangent
        } else {
            station.pen_tangent
        };
        // The backend rotates about its ink-aligned block anchor. Undo the
        // selected line's bearing so its *advance* midpoint hits the station.
        let bearing = line.translation_x_quanta as f64 / 1024.;
        let pivot = station.pen_middle - reading * (advance / 2. + bearing);
        let placement = PlannedTextPlacement::baseline(
            Point2D::new(pivot.x, figure_height - pivot.y),
            TextAnchor::Start,
            reading.angle().to_degrees(),
        );
        // Keep the curve samples at their computed positions even when the
        // device-independent pivot rounds to a different CSS quantum.
        let origin = crate::render::coordinates::canonical_text(
            placement.position,
            placement.rotation,
            crate::render::coordinates::CoordinatePrecision::CssQuantum,
        )?
        .position
        .inverted(figure_height)?
        .value();
        // Retain each straight line's own pivot rounding, but store every
        // frame relative to the first pivot so the label moves as a unit.
        let line_origin = kurbo::Vec2::new(origin.x, origin.y);
        let origin = command.get_or_insert((placement, line_origin)).1;
        let metrics = crate::text::PathTextMetrics {
            units: Vec::new(),
            part: ordinal,
            source_contour: station.source_contour,
            length: station.length,
            closed: station.closed,
            interval: station.interval(),
            samples: station.samples.map(|p| (p.x - origin.x, p.y - origin.y)),
            tangent: (station.tangent.x, station.tangent.y),
            start_origin: (
                station.start_origin.x - origin.x,
                station.start_origin.y - origin.y,
            ),
            start_tangent: (station.start_tangent.x, station.start_tangent.y),
            flipped: station.flipped,
        };
        let mut rigid = true;
        let mut path = units.place(metrics, |a, b| {
            crate::operation::check()?;
            let interval = station.stations(a, b);
            // Straight lines keep the original unsplit runs and the same
            // single rounded pivot as ordinary baseline placement.
            let target = pivot + reading * (bearing + a.midpoint(b));
            let (middle, tangent) = if station.straight_clip {
                // Clip the occupied stations, not the unit's pen frame.
                (target, reading)
            } else {
                station.unit(guide.reverse, a, b)?
            };
            rigid &= middle.distance(target) <= 1e-7 && (reading - tangent).hypot() <= 1e-10;
            Ok(crate::text::PathTextUnit {
                pen: (a, b),
                interval,
                middle: (middle.x - origin.x, middle.y - origin.y),
                direction: (tangent.x, tangent.y),
                bent_endpoints: None,
            })
        })?;
        if let Some(fonts) = bend_fonts.filter(|_| !hidden) {
            if station.bend(&mut path, plan, index, fonts, guide.reverse, origin)? {
                return Ok(path);
            }
        }
        let straight =
            rigid && !path.metrics.units.is_empty() && station.straight_span(guide.reverse)?;
        path.rigid = rigid;
        path.straight = straight;
        if rigid {
            if straight {
                let start = line_origin - origin + reading * bearing;
                path.metrics.start_origin = (start.x, start.y);
                path.metrics.start_tangent = (reading.x, reading.y);
            }
            for unit in &mut path.metrics.units {
                let delta =
                    line_origin - origin + reading * (bearing + unit.pen.0.midpoint(unit.pen.1));
                unit.middle = (delta.x, delta.y);
                unit.direction = (reading.x, reading.y);
            }
        }
        if hidden && clip {
            return Ok(path);
        }
        if clip {
            station.clip_units(&mut path, line, guide.reverse, origin)?;
        }
        path.fills = station.decorations(line, guide.reverse, rigid, origin)?;
        Ok(path)
    }
}
