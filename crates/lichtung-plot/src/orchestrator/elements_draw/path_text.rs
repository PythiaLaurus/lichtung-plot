//! Rigid placement uses the single selected line verbatim, including all
//! positioned glyphs, rules, and image viewports.

mod baseline;
pub(super) use baseline::ink::project as project_ink;

use super::{AuthoredLayer, AuthoredLayerScaleContext, FrameContext, MemberOverrides, Transform2D};
use crate::builder::PlotDescription;
use crate::data::GroupKey;
use crate::elements::ops::path_text::{self, Carrier};
use crate::elements::{LayerSlot, Path2D, PathTextCarrier, PathTextGuide};
use crate::plots::line::{LinePayload, LineRoute, PreparedLine};
use crate::render::backend::PlacedText;
use crate::{Error, Result};

enum GuidePath<'a> {
    Source(&'a Path2D),
    ProjectedLine(Path2D),
}

impl GuidePath<'_> {
    fn path(&self) -> &Path2D {
        match self {
            Self::Source(path) => path,
            Self::ProjectedLine(path) => path,
        }
    }

    fn source_contour(&self, contour: usize) -> usize {
        match self {
            Self::Source(_) => contour,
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
    transform: Transform2D,
}

/// Use the actual registration (including source-view and split masks) for
/// admitting text edits. The edits themselves belong to the host label.
pub(super) fn prepared_line<'a>(
    host: &'a crate::orchestrator::registration::PlotRegistration<'_>,
    el: &crate::Element,
) -> Option<&'a PreparedLine> {
    let registered = match path_text::dependency(el)?.layer_slot() {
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
        ctx: &AuthoredLayerScaleContext<'_>,
        height: f64,
    ) -> Result<Path2D> {
        let path = route.carrier(height).map_err(|e| {
            e.with_prefix(&format!(
                "{:?} {:?} carrier group {:?} in panel {:?}",
                self.slot,
                self.source.kind(),
                route.key,
                ctx.lines.panel
            ))
        })?;
        // Line edits belong to the scientific source, text edits to the host.
        let edit = crate::elements::ops::resolve_primary_mark_override(
            self.source,
            Some(ctx.owner.placement),
            crate::elements::ElementRole::Line,
            None,
            None,
            None,
            route.key,
            None,
            ctx.members.occurrence.as_ref(),
        );
        Ok(crate::elements::primary_emit::apply_path_transform(
            path, &edit,
        ))
    }
}

fn selected_line<'a>(
    context: &AuthoredLayerScaleContext<'a>,
    slot: LayerSlot,
    source: &'a PlotDescription,
) -> Result<SelectedLine<'a>> {
    let lines = context.lines;
    let (payload, source) = match slot {
        LayerSlot::Primary => lines.primary.map(|line| (line, source)),
        LayerSlot::Added(index) => lines
            .installed
            .get(&index)
            .and_then(Option::as_ref)
            .and_then(|draw| {
                if draw.primary_context.layer_slot != slot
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

fn resolve<'a>(
    guide: &'a PathTextGuide,
    inherited: &Transform2D,
    scales: Option<&super::AuthoredLayerScaleContext<'a>>,
    frame: &mut FrameContext<'_>,
    theme: &super::ResolvedTheme,
) -> Result<ResolvedGuide<'a>> {
    let (path, transform) = match &guide.carrier {
        PathTextCarrier::Path(path) => (GuidePath::Source(path), inherited.clone()),
        PathTextCarrier::Element(reference) => {
            let context = scales.ok_or_else(|| {
                Error::Data("referenced pathtext requires its owning Plot".into())
            })?;
            let source = context.source;
            let native = match path_text::resolve(source, context.owner, reference)? {
                Carrier::Native(path) => path,
                Carrier::Line { source, group, .. } => {
                    let slot = reference.layer_slot();
                    let line = selected_line(context, slot, source)?;
                    let route =
                        line.payload
                            .route(group, slot, source.kind(), context.lines.panel)?;
                    let path = line.carrier(&route, context, frame.figure_height)?;
                    return Ok(ResolvedGuide {
                        guide,
                        geometry: GuidePath::ProjectedLine(path),
                        transform: Transform2D::figure_px(),
                    });
                }
            };
            let overrides = &source.payload.element_overrides;
            let patched;
            let layer = if overrides.is_empty() {
                native.layer
            } else {
                (patched, _) = super::apply_authored_layer_overrides(
                    native.layer,
                    overrides,
                    context.members.occurrence.as_ref(),
                    theme,
                );
                &patched
            };
            let fitted = super::fit_layer_viewport(source, layer, frame)?;
            let layer = fitted.as_ref().map_or(layer, |(fitted, _)| fitted);
            let mut tf = super::layer_base_transform(layer, frame.projection.is_some());
            let mut local = false;
            for el in native.chain(layer) {
                tf = super::effective_element_transform(el, &tf, local)?;
                if matches!(el.kind, crate::elements::ElementKind::Group { .. }) {
                    *frame = super::group_child_frame(
                        el,
                        &super::frame_with_secondary_temporal(frame, &tf),
                    );
                    local |= el.at.is_some();
                }
            }
            let path = if let Some(path) = native.leaf.get_path() {
                path
            } else {
                let frame = super::frame_with_secondary_temporal(frame, &tf);
                context.lines.native.path(native.leaf, layer, &frame)?
            };
            (GuidePath::Source(path), tf)
        }
    };
    Ok(ResolvedGuide {
        guide,
        geometry: path,
        transform,
    })
}

fn shape(
    el: &crate::Element,
    text: &crate::Text,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<Option<crate::layout::ResolvedTextPlan>> {
    use crate::layout::{fit, text::request::measure_quanta, PhysicalTextAlignment};
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    if appearance.hidden() || el.visible == Some(false) {
        return Ok(None);
    }
    if el.at.is_some()
        || el.anchor.is_some()
        || el.rotation.is_some()
        || !el.path_effects.is_empty()
        || el.range_effect == Some(crate::elements::GuideRangeEffect::Include)
        || appearance
            .layout
            .is_some_and(crate::elements::path_text::conflicting_layout)
    {
        return Err(Error::Data(
            "pathtext requires natural single-line layout and path-owned placement".into(),
        ));
    }
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let plan = fit::measured(measure_quanta(
        &bound,
        display,
        appearance,
        i64::MAX,
        PhysicalTextAlignment::Start,
        "pathtext",
        scope,
    ))
    .map_err(fit::PlanError::into_error)?;
    Ok(Some(plan))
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
    use crate::elements::model::{ElementSelection, LocalEditRecord, OverrideKey};
    if members.member_overrides.is_empty() {
        return None;
    }
    let mut merged = LocalEditRecord::default();
    for instance in [&layer.id, &el.id] {
        for occurrence in std::iter::once(None).chain(members.occurrence.as_ref().map(Some)) {
            if let Some(rec) = source.payload.element_overrides.get(&OverrideKey {
                instance: instance.clone(),
                occurrence: occurrence.cloned(),
                selection: Some(ElementSelection::Group(key.clone())),
            }) {
                // Only scan the declaration tree for an actual layer edit,
                // not once per route when only a leaf has edits.
                if instance == &el.id
                    || path_text::label(layer).is_some_and(|label| label.id == el.id)
                {
                    merged.merge_from(rec);
                }
            }
        }
    }
    if merged.is_empty() {
        return None;
    }
    let mut edited = el.clone();
    super::apply_text_record_to_element(&mut edited, &merged, Some(theme));
    if let Some(v) = merged.visible {
        edited.visible = Some(v);
    }
    Some(edited)
}

pub(super) fn repeated_line<'a>(
    guide: &'a PathTextGuide,
    context: &AuthoredLayerScaleContext<'a>,
) -> Result<SelectedLine<'a>> {
    let PathTextCarrier::Element(reference) = &guide.carrier else {
        return Err(Error::Data(
            "pathtext repeat_groups requires a scientific line reference".into(),
        ));
    };
    let Carrier::Line { source, .. } =
        path_text::resolve_guide(context.source, context.owner, reference, true)?
    else {
        unreachable!("repeat_groups requires a scientific line")
    };
    selected_line(context, reference.layer_slot(), source)
}

#[expect(
    clippy::too_many_arguments,
    reason = "one shared text plan and the group spans of one panel"
)]
pub(super) fn emit(
    el: &crate::Element,
    guide: &PathTextGuide,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    transform: &Transform2D,
    frame: &FrameContext<'_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    mut append: impl FnMut(Option<&GroupKey>, Option<PlacedText>, f64) -> Result<()>,
) -> Result<()> {
    let original = el.kind.declared_text().expect("pathtext");
    if !guide.repeat_groups {
        let mut frame = *frame;
        let resolved = resolve(guide, transform, scales, &mut frame, request.theme)?;
        let frame = super::frame_with_secondary_temporal(&frame, &resolved.transform);
        let placed = shape(el, original, request, scope)?
            .as_ref()
            .map(|plan| place(plan, &resolved, &frame))
            .transpose()?;
        return append(
            None,
            placed,
            original
                .appearance(&request.typography.axes.tick_label)
                .theme
                .get_font_size(),
        );
    }
    let (Some(layer), Some(ctx)) = (layer, scales) else {
        return Err(Error::Data(
            "pathtext repeat_groups requires its owning Plot".into(),
        ));
    };
    let line = repeated_line(guide, ctx)?;
    let panel = ctx.lines.panel;
    let mut shared = None;
    for route in line.payload.routes() {
        crate::operation::check()?;
        let key = route
            .key
            .ok_or_else(|| Error::Render("missing original group on repeated line".into()))?;
        let edited = edited_group(ctx.source, &ctx.members, el, layer, key, request.theme);
        let item = edited.as_ref().unwrap_or(el);
        let text = item.kind.declared_text().expect("pathtext");
        let appearance = text.appearance(&request.typography.axes.tick_label);
        let size = appearance.theme.get_font_size();
        if item.visible == Some(false) || appearance.hidden() {
            append(Some(key), None, size)?;
            continue;
        }
        let mut positioned = || -> Result<_> {
            let path = line.carrier(&route, ctx, frame.figure_height)?;
            let resolved = ResolvedGuide {
                guide,
                geometry: GuidePath::ProjectedLine(path),
                transform: Transform2D::figure_px(),
            };
            let local;
            let plan = if edited.is_some() && text != original {
                local = shape(item, text, request, scope)?;
                local.as_ref()
            } else {
                if shared.is_none() {
                    shared = shape(item, text, request, scope)?;
                }
                shared.as_ref()
            };
            plan.map(|plan| place(plan, &resolved, frame)).transpose()
        };
        let placed = positioned()
            .map_err(|e| e.with_prefix(&format!("group {key:?} in panel {panel:?}")))?;
        append(Some(key), placed, size)?;
    }
    Ok(())
}

#[expect(
    clippy::cast_precision_loss,
    reason = "selected text coordinates in canonical CSS quanta"
)]
fn place(
    plan: &crate::layout::ResolvedTextPlan,
    resolved: &ResolvedGuide<'_>,
    frame: &FrameContext<'_>,
) -> Result<crate::render::backend::PlacedText> {
    use crate::render::backend::{PlacedText, PlannedTextPlacement, Point2D, TextAnchor};
    let [line] = plan.lines.as_slice() else {
        return Err(Error::Render("pathtext requires a single line".into()));
    };
    let advance = line.logical_advance_quanta as f64 / 1024.;
    let guide = resolved.guide;
    let station = baseline::locate(resolved, frame, advance)?;
    let reading = if station.flipped {
        -station.tangent
    } else {
        station.tangent
    };
    // The backend rotates about its ink-aligned block anchor. Undo the
    // selected line's bearing so its *advance* midpoint hits the station.
    let bearing = line.translation_x_quanta as f64 / 1024.;
    let pivot = station.samples[1] - reading * (advance / 2. + bearing);
    let placement = PlannedTextPlacement::baseline(
        Point2D::new(pivot.x, frame.figure_height - pivot.y),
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
    .inverted(frame.figure_height)?
    .value();
    let metrics = crate::text::PathTextMetrics {
        units: Vec::new(),
        part: guide.part,
        source_contour: station.source_contour,
        length: station.length,
        closed: station.closed,
        interval: station.interval,
        samples: station.samples.map(|p| (p.x - origin.x, p.y - origin.y)),
        tangent: (station.tangent.x, station.tangent.y),
        flipped: station.flipped,
    };
    let mut rigid = true;
    let mut path = crate::layout::text::path::PathPlan::new(plan, metrics, |a, b| {
        crate::operation::check()?;
        let (interval, middle, tangent) = station.unit(guide.reverse, a, b)?;
        // Straight lines keep the original unsplit runs and the same
        // single rounded pivot as ordinary baseline placement.
        let target = pivot + reading * (bearing + a.midpoint(b));
        rigid &= middle.distance(target) <= 1e-7 && (reading - tangent).hypot() <= 1e-10;
        Ok(crate::text::PathTextUnit {
            pen: (a, b),
            interval,
            middle: (middle.x - origin.x, middle.y - origin.y),
            direction: (tangent.x, tangent.y),
        })
    })?;
    path.rigid = rigid;
    if rigid {
        for unit in &mut path.metrics.units {
            let delta = reading * (bearing + unit.pen.0.midpoint(unit.pen.1));
            unit.middle = (delta.x, delta.y);
            unit.direction = (reading.x, reading.y);
        }
    }
    path.decorations = station.decorations(
        line,
        guide.reverse,
        rigid,
        kurbo::Vec2::new(origin.x, origin.y),
    )?;
    Ok(PlacedText {
        placement,
        plan: plan.without_analysis().on_path(path),
    })
}
