//! Coordination of scientific children that own a linked track.

use super::{MarginalStrip, PlotRegistryBuilder};
use crate::{
    coordinates::AxisScale,
    layout::RangeProvenance,
    orchestrator::registration::{AxisSpace, DisplayExtent},
    Error, Result,
};

pub(super) fn inherit(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    child: usize,
    side: usize,
) -> Result<()> {
    let (parents, children) = registry.panels.split_at_mut(child);
    let panel = &mut children[0];
    let joint = &parents[parent];
    let (central, ..) =
        joint
            .source
            .effective_primary_axis_spec(side, None, &joint.scope.local_panel_path());
    let path = panel.scope.local_panel_path();
    let (mut spec, _, visible, edited) =
        panel.source.effective_primary_axis_spec(side, None, &path);
    if !joint.source.coordinates_spec().is_cartesian()
        || !panel.source.coordinates_spec().is_cartesian()
        || [&central, &spec]
            .iter()
            .any(|axis| !axis.scale.is_linear() || !axis.breaks.is_empty())
    {
        return Err(Error::Data(
            "strip and Joint require unbroken linear Cartesian measurement axes".into(),
        ));
    }
    // Joint owns the direction; resolve it per occurrence, without changing
    // the retained factory output or invoking the factory on an axis edit.
    let Some(PreparedFamily::Marginal(marks)) = &joint.family else {
        return Err(Error::Render(
            "linked measurement has no Marginal owner".into(),
        ));
    };
    let reversed = marks.reversed[side];
    let inherited = reversed != spec.reversed;
    let direction_edited = || {
        panel
            .source
            .local_axis_overrides_spec()
            .iter()
            .any(|(target, axis, edit)| {
                *axis
                    == [
                        crate::coordinates::AxisRef::X,
                        crate::coordinates::AxisRef::Y,
                    ][side]
                    && edit.patch.reversed
                    && target.matches_panel(None, &path)
            })
    };
    if inherited && (spec.reversed || direction_edited()) {
        return Err(Error::Data(
            "measurement direction conflicts with Joint".into(),
        ));
    }
    spec.reversed = reversed;
    let axis = &joint.axes.as_ref().expect("prepared Joint axes").sources()[side];
    let mut link = crate::orchestrator::registration::LinkedAxis {
        owner: joint.scope.address.clone(),
        local: None,
    };
    if let Some(member) = &axis.canvas {
        panel.canvas_axes[side] = Some(crate::orchestrator::registration::CanvasAxisMember {
            level: member.level,
            ordinal: member.ordinal,
            window: member.window,
            local: (edited || inherited).then(|| Box::new((spec, visible))),
            ticks: None,
        });
    } else if inherited {
        link.local = Some((spec, visible));
    }
    panel.policy.linked_axes[side] = Some(Box::new(link));
    Ok(())
}

/// Reduce a measurement only after all of its scientific producers have
/// trained. Canvas groups install their own reduction before finishing.
pub(super) fn reconcile(
    registry: &mut PlotRegistryBuilder<'_>,
    insets: &super::PreparedInsets,
    parent: &super::PlotOccurrenceId,
    resources: &crate::font::canonical::OperationContext,
) -> Result<()> {
    reconcile_measurements(registry, insets, parent)?;
    let panels = &mut registry.panels;
    if panels[parent.slot].source.payload.joint_panel().is_some()
        && !panels[parent.slot].has_canvas_axis()
    {
        crate::plots::shared_x::finish_panel(&mut panels[parent.slot], resources)?;
    }
    for &index in insets.roots_for(parent) {
        let level = &insets.levels[index];
        if let super::ChildArea::Strip { strip, .. } = level.area {
            let child = &mut panels[level.single_id().slot];
            if !child.has_canvas_axis() {
                crate::plots::shared_x::finish_panel(child, resources)
                    .map_err(|e| e.with_prefix(strip.name()))?;
            }
        }
    }
    Ok(())
}

fn reconcile_measurements(
    registry: &mut PlotRegistryBuilder<'_>,
    insets: &super::PreparedInsets,
    parent: &super::PlotOccurrenceId,
) -> Result<()> {
    let panels = &mut registry.panels;
    for side in 0..2 {
        let children = || insets.linked_children(parent, side);
        if children().next().is_none() {
            continue;
        }
        let members = || std::iter::once(parent).chain(children());
        let central = panels[parent.slot].axes.as_ref().expect("prepared Joint");
        let grouped = central.sources()[side].canvas.is_some();
        let mut window = None;
        let mut trained: Option<DisplayExtent> = None;
        let mut unit = crate::orchestrator::registration::SharedUnit::default();
        for id in members() {
            let panel = &panels[id.slot];
            let axis = &panel.axes.as_ref().expect("prepared measurement").sources()[side];
            if !matches!(axis.witness.space, AxisSpace::Continuous(AxisScale::Linear))
                || axis.temporal.is_some()
            {
                return Err(Error::Data(
                    format!(
                        "{:?}: expected a linear numeric Marginal measurement axis",
                        panel.scope.panel_path()
                    )
                    .into(),
                ));
            }
            // Canvas has already collected the explicit windows. Leave each
            // automatic seed optional until all its peers can contribute.
            if grouped {
                continue;
            }
            let (spec, ..) = panel.source.effective_primary_axis_spec(
                side,
                None,
                &panel.scope.local_panel_path(),
            );
            unit.include(
                spec.format.as_deref(),
                &panel.scope,
                ["Marginal x", "Marginal y"][side],
            )?;
            if let Some(limits) = spec.window {
                let pair = limits.pair();
                if window.is_some_and(|prev| prev != pair) {
                    return Err(Error::Data(
                        format!(
                            "{:?}: measurement limits {pair:?} conflict with Joint {:?}",
                            panel.scope.panel_path(),
                            window.unwrap()
                        )
                        .into(),
                    ));
                }
                window = Some(pair);
            }
            if let Some(extent) = axis.base_seed {
                trained = Some(trained.map_or(extent, |old| DisplayExtent {
                    lower: old.lower.min(extent.lower),
                    upper: old.upper.max(extent.upper),
                }));
            }
        }
        if grouped {
            continue;
        }
        let (seed, provenance) = if let Some((lower, upper)) = window {
            (DisplayExtent { lower, upper }, RangeProvenance::Configured)
        } else if let Some(seed) = trained {
            (seed, RangeProvenance::Automatic)
        } else {
            let axis = ["x", "y"][side];
            let strip = MarginalStrip::DENSITIES[side].name();
            return Err(Error::Data(format!(
                "{:?}: marginal.joint and {strip} need {axis} measurement data or explicit {axis}_limits",
                panels[parent.slot].scope.panel_path()
            ).into()));
        };
        for id in members() {
            let axis = &mut panels[id.slot]
                .axes
                .as_mut()
                .expect("prepared measurement")
                .sources_mut()[side];
            axis.base_seed = Some(seed);
            axis.base_provenance = provenance;
        }
    }
    Ok(())
}

use super::{
    FeedbackRound, FitKind, MeasuredPlotPlan, PixelRect, PlotRegistration, Root,
    RootTitleBlockIntrinsics, RootTitleBlockPlan, TextRequestContext,
};
use crate::{
    layout::{
        interior::{sizing, MarkPayload},
        kernel::FeedbackKind,
    },
    orchestrator::{
        assignment::{AxisDomainAssignments, PlotMeasureAssignment},
        registration::PreparedFamily,
    },
};

pub(super) fn prepare_minimum(
    strip: MarginalStrip,
    parent: &PlotRegistration<'_>,
    child: &PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    title: RootTitleBlockIntrinsics,
    request: &TextRequestContext<'_, '_>,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()> {
    let PreparedFamily::Marginal(marks) = &parent.family else {
        return Err(Error::Render("strip has no Marginal owner".into()));
    };
    let body = sizing::combined_body_minimum(child, intrinsic, operation, request, None)?;
    let padding = request.root_padding_lengths()?;
    let minimum = match strip {
        MarginalStrip::Joint => (body.0.max(title.widths().0), body.1),
        MarginalStrip::Top => {
            let bottom = sizing::bottom_gutter_preference(child, request)?;
            let edge = crate::theme::composition::hard(&request.panel_edge_lengths()?.top)?;
            let height = body.1 + bottom + edge;
            let minimum =
                RootTitleBlockPlan::minimum_height(request, child.source.prose(), height)?;
            let padded = crate::theme::composition::hard(&padding.vertical().add_pixels(height)?)?;
            (body.0.max(title.widths().0), minimum.max(padded))
        }
        MarginalStrip::Right => {
            let (left, right) = sizing::horizontal_gutter_preference(
                child.source,
                Some(child),
                operation,
                request,
            )?;
            let width = title.widths().0.max(body.0 + left + right);
            (
                crate::theme::composition::hard(&padding.horizontal().add_pixels(width)?)?,
                body.1,
            )
        }
    };
    marks.strip_minima[strip.slot()]
        .set(minimum)
        .map_err(|_| Error::Render("duplicate Marginal strip intrinsic".into()))
}

/// The parent assigns the measurement span of the plot area. Extend it by
/// the child's own measured decoration bands on that axis.
pub(super) fn outer(
    strip: MarginalStrip,
    child: &PlotRegistration<'_>,
    parent: &MeasuredPlotPlan,
    round: &FeedbackRound,
) -> Result<PixelRect> {
    let Some(MarkPayload::Marginal(marks)) = parent.result.marks.as_ref().map(|m| &m.payload)
    else {
        return Err(Error::Render("missing Marginal strip allocation".into()));
    };
    let track = marks.mounted_track(strip)?;
    let [left, right, bottom, top] = if strip == MarginalStrip::Joint {
        parent.selected.joint_bands()
    } else {
        round.insets(&child.scope.address, FeedbackKind::LinkedFrame)
    };
    Ok(PixelRect::new(
        track.x0 - left,
        track.x1 + right,
        track.y0 - bottom,
        track.y1 + top,
    ))
}

pub(super) fn assign(
    strip: MarginalStrip,
    parent: &MeasuredPlotPlan,
    child: &mut PlotMeasureAssignment,
) -> Result<()> {
    let (AxisDomainAssignments::Marginal { central, .. }, AxisDomainAssignments::Pair(pair)) =
        (&parent.selected.domains, &mut child.domains)
    else {
        return Err(Error::Render("missing linked measurement axes".into()));
    };
    for &side in strip.measurements() {
        pair[side].clone_from(&central[side]);
    }
    Ok(())
}

pub(super) fn align(
    strip: MarginalStrip,
    root: &Root<'_>,
    parent: &MeasuredPlotPlan,
    registered: &PlotRegistration<'_>,
    child: &MeasuredPlotPlan,
    outer: PixelRect,
    round: &mut FeedbackRound,
) -> Result<()> {
    let host = &root.plot(&parent.plot_id)?.scope.address;
    let address = &registered.scope.address;
    let area = &child.result.layout.projection;
    let joint = &parent.result.layout.projection;
    let edges = |rect: PixelRect| [rect.x0, rect.x1, rect.y0, rect.y1];
    let bounds = edges(area.panel_box());
    let target = edges(joint.panel_box());
    let cell = edges(parent.selected.cell);
    let current = round.insets(host, FeedbackKind::SharedAlignment);
    let mapping = |p: &crate::layout::Projection| {
        [(p.x_range(), p.x_reversed()), (p.y_range(), p.y_reversed())]
    };
    let mut bands = [0.; 4];
    let mut reserves = [0.; 4];
    let mut aligned = true;
    for &side in strip.measurements() {
        if mapping(area)[side] != mapping(joint)[side] {
            return Err(Error::Render(
                "Marginal child and Joint received different measurement windows".into(),
            ));
        }
        for i in [2 * side, 2 * side + 1] {
            let sign = if i % 2 == 0 { 1. } else { -1. };
            bands[i] = sign * (bounds[i] - edges(outer)[i]);
            // Reuse the existing gutter and reserve only the shortfall.
            reserves[i] = (current[i] + bands[i] - sign * (target[i] - cell[i])).max(0.);
            aligned &= bounds[i].to_bits() == target[i].to_bits();
        }
    }
    let central = strip == MarginalStrip::Joint;
    let frame = round.request_insets(
        address,
        if central { host } else { address },
        FeedbackKind::LinkedFrame,
        bands,
    )?;
    let reserve = if central {
        None
    } else {
        round.request_insets(address, host, FeedbackKind::SharedAlignment, reserves)?
    };
    if frame.is_some() || reserve.is_some() {
        round.miss(
            address,
            FitKind::TrackOrResidual,
            &[frame, reserve],
            "Marginal child needs decoration space on its measurement axes",
        )?;
    } else if !aligned {
        return Err(Error::Render(
            "Marginal measurement span differs from Joint".into(),
        ));
    }
    Ok(())
}
