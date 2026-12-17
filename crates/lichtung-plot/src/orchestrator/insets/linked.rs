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
    strip: MarginalStrip,
) -> Result<()> {
    let side = strip.side();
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
    let inherited = central.reversed != spec.reversed;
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
    spec.reversed = central.reversed;
    let axis = &joint.axes.as_ref().expect("prepared Joint axes").sources()[side];
    let mut link = crate::orchestrator::registration::LinkedAxis {
        side,
        owner: joint.scope.address.clone(),
        local: None,
    };
    if let Some(member) = &axis.canvas {
        panel.canvas_axes[side] = Some(crate::orchestrator::registration::CanvasAxisMember {
            ordinal: member.ordinal,
            window: member.window,
            local: (edited || inherited).then(|| Box::new((spec, visible))),
            ticks: None,
        });
    } else if inherited {
        link.local = Some((spec, visible));
    }
    panel.policy.linked_axis = Some(Box::new(link));
    Ok(())
}

/// Both producers have already trained their scientific ranges. Reconcile
/// only the measurement axis, never the independent statistic.
pub(super) fn reconcile(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    child: usize,
    strip: MarginalStrip,
) -> Result<()> {
    let side = strip.side();
    let (parents, children) = registry.panels.split_at_mut(child);
    let panel = &mut children[0];
    let (spec, ..) =
        panel
            .source
            .effective_primary_axis_spec(side, None, &panel.scope.local_panel_path());
    let child_axis = &mut panel
        .axes
        .as_mut()
        .expect("prepared strip axes")
        .sources_mut()[side];
    if !matches!(
        child_axis.witness.space,
        AxisSpace::Continuous(AxisScale::Linear)
    ) || child_axis.temporal.is_some()
    {
        return Err(Error::Data(
            "strip must align with Joint's linear numeric measurement axis".into(),
        ));
    }
    if child_axis.canvas.is_some() {
        // Canvas will reduce and install all contributors in one pass.
        return Ok(());
    }
    let joint = &mut parents[parent];
    let (central, ..) =
        joint
            .source
            .effective_primary_axis_spec(side, None, &joint.scope.local_panel_path());
    let joint_axis = &mut joint
        .axes
        .as_mut()
        .expect("prepared Joint axes")
        .sources_mut()[side];
    let joint_window = central.window;
    let (extent, provenance) = match (joint_window, spec.window) {
        (Some(a), Some(b)) if a.pair() != b.pair() => {
            return Err(Error::Data(
                format!(
                    "measurement limits {:?} conflict with Joint {:?}",
                    b.pair(),
                    a.pair()
                )
                .into(),
            ))
        }
        (Some(window), _) | (_, Some(window)) => {
            let (lower, upper) = window.pair();
            (DisplayExtent { lower, upper }, RangeProvenance::Configured)
        }
        (None, None) => {
            let a = joint_axis.base_seed.expect("trained Joint axis");
            let b = child_axis.base_seed.expect("trained strip axis");
            (
                DisplayExtent {
                    lower: a.lower.min(b.lower),
                    upper: a.upper.max(b.upper),
                },
                RangeProvenance::Automatic,
            )
        }
    };
    for axis in [joint_axis, child_axis] {
        axis.base_seed = Some(extent);
        axis.base_provenance = provenance;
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
    marks.strip_minima[strip.side()]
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
    let [left, right, bottom, top] = round.insets(&child.scope.address, FeedbackKind::LinkedFrame);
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
    let side = strip.side();
    pair[side].clone_from(&central[side]);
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
    let edges = |rect: PixelRect| match strip {
        MarginalStrip::Top => (rect.x0, rect.x1),
        MarginalStrip::Right => (rect.y0, rect.y1),
    };
    let (start, end) = edges(area.panel_box());
    let (lo, hi) = edges(outer);
    let (first, last) = (start - lo, hi - end);
    let i = 2 * strip.side();
    let mut bands = [0.; 4];
    bands[i] = first;
    bands[i + 1] = last;
    let frame = round.request_insets(address, address, FeedbackKind::LinkedFrame, bands)?;
    let current = round.insets(host, FeedbackKind::SharedAlignment);
    let (cell_lo, cell_hi) = edges(parent.selected.cell);
    let (joint_lo, joint_hi) = edges(joint.panel_box());
    // Reuse the existing Joint gutter, reserving only the shortfall.
    let mut reserves = [0.; 4];
    reserves[i] = (current[i] + cell_lo + first - joint_lo).max(0.);
    reserves[i + 1] = (current[i + 1] + joint_hi + last - cell_hi).max(0.);
    let reserve = round.request_insets(address, host, FeedbackKind::SharedAlignment, reserves)?;
    if frame.is_some() || reserve.is_some() {
        round.miss(
            address,
            FitKind::TrackOrResidual,
            &[frame, reserve],
            "Marginal strip needs decoration space on its measurement axis",
        )?;
    } else if (start, end) != (joint_lo, joint_hi) {
        return Err(Error::Render(
            "Marginal strip measurement span differs from Joint".into(),
        ));
    }
    let mapping = |p: &crate::layout::Projection| match strip {
        MarginalStrip::Top => (p.x_range(), p.x_reversed()),
        MarginalStrip::Right => (p.y_range(), p.y_reversed()),
    };
    if mapping(area) != mapping(joint) {
        return Err(Error::Render(
            "Marginal strip and Joint received different measurement windows".into(),
        ));
    }
    Ok(())
}
