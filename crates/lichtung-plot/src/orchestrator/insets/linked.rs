//! Coordination of scientific children that own a linked track.

use super::PlotRegistryBuilder;
use crate::{
    coordinates::AxisScale,
    layout::RangeProvenance,
    orchestrator::registration::{AxisSpace, DisplayExtent},
    Error, Result,
};

pub(super) fn inherit_x(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    child: usize,
) -> Result<()> {
    let (parents, children) = registry.panels.split_at_mut(child);
    let top = &mut children[0];
    let joint = &parents[parent];
    let (central, ..) =
        joint
            .source
            .effective_primary_axis_spec(0, None, &joint.scope.local_panel_path());
    let path = top.scope.local_panel_path();
    let (mut spec, _, visible, edited) = top.source.effective_primary_axis_spec(0, None, &path);
    if !joint.source.coordinates_spec().is_cartesian()
        || !top.source.coordinates_spec().is_cartesian()
        || [&central, &spec]
            .iter()
            .any(|axis| !axis.scale.is_linear() || !axis.breaks.is_empty())
    {
        return Err(Error::Data(
            "Top and Joint require unbroken linear Cartesian x axes".into(),
        ));
    }
    // Joint owns the direction; resolve it per occurrence, without changing
    // the retained factory output or invoking the factory on an axis edit.
    let inherited = central.reversed != spec.reversed;
    let direction_edited = || {
        top.source
            .local_axis_overrides_spec()
            .iter()
            .any(|(target, axis, edit)| {
                *axis == crate::coordinates::AxisRef::X
                    && edit.patch.reversed
                    && target.matches_panel(None, &path)
            })
    };
    if inherited && (spec.reversed || direction_edited()) {
        return Err(Error::Data("x direction conflicts with Joint".into()));
    }
    spec.reversed = central.reversed;
    top.policy.linked_x_owner = Some(joint.scope.address.clone());
    let x = &joint.axes.as_ref().expect("prepared Joint axes").sources()[0];
    if let Some(member) = &x.canvas {
        top.canvas_axes[0] = Some(crate::orchestrator::registration::CanvasAxisMember {
            ordinal: member.ordinal,
            window: member.window,
            local: (edited || inherited).then(|| Box::new((spec, visible))),
            ticks: None,
        });
    } else if inherited {
        top.policy.linked_x_override = Some(Box::new((spec, visible)));
    }
    Ok(())
}

/// Both producers have already trained their scientific ranges. Reconcile
/// only measurement X. Neither histogram statistics nor Right's Y is pooled.
pub(super) fn link_top(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    child: usize,
) -> Result<()> {
    let (parents, children) = registry.panels.split_at_mut(child);
    let top = &mut children[0];
    let (spec, ..) = top
        .source
        .effective_primary_axis_spec(0, None, &top.scope.local_panel_path());
    let child_x = &mut top.axes.as_mut().expect("prepared Top axes").sources_mut()[0];
    if !matches!(
        child_x.witness.space,
        AxisSpace::Continuous(AxisScale::Linear)
    ) || child_x.temporal.is_some()
    {
        return Err(Error::Data(
            "marginal.top: x must align with Joint's linear numeric measurement axis".into(),
        ));
    }
    if child_x.canvas.is_some() {
        // Canvas will reduce and install all contributors in one pass.
        return Ok(());
    }
    let joint = &mut parents[parent];
    let (central, ..) =
        joint
            .source
            .effective_primary_axis_spec(0, None, &joint.scope.local_panel_path());
    let joint_x = &mut joint
        .axes
        .as_mut()
        .expect("prepared Joint axes")
        .sources_mut()[0];
    let joint_window = central.window;
    let (extent, provenance) = match (joint_window, spec.window) {
        (Some(a), Some(b)) if a.pair() != b.pair() => {
            return Err(Error::Data(
                format!(
                    "marginal.top: x limits {:?} conflict with Joint {:?}",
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
            let a = joint_x.base_seed.expect("trained Joint x");
            let b = child_x.base_seed.expect("trained Top x");
            (
                DisplayExtent {
                    lower: a.lower.min(b.lower),
                    upper: a.upper.max(b.upper),
                },
                RangeProvenance::Automatic,
            )
        }
    };
    for axis in [joint_x, child_x] {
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
    parent: &PlotRegistration<'_>,
    top: &PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    title: RootTitleBlockIntrinsics,
    request: &TextRequestContext<'_, '_>,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()> {
    let PreparedFamily::Marginal(marks) = &parent.family else {
        return Err(Error::Render("Top has no Marginal owner".into()));
    };
    let body = sizing::combined_body_minimum(top, intrinsic, operation, request, None)?;
    let bottom = sizing::bottom_gutter_preference(top, request)?;
    let edge = crate::theme::composition::hard(&request.panel_edge_lengths()?.top)?;
    let height = body.1 + bottom + edge;
    let minimum = RootTitleBlockPlan::minimum_height(request, top.source.prose(), height)?;
    let padded = crate::theme::composition::hard(
        &request
            .root_padding_lengths()?
            .vertical()
            .add_pixels(height)?,
    )?;
    marks
        .top_minimum
        .set((body.0.max(title.widths().0), minimum.max(padded)))
        .map_err(|_| Error::Render("duplicate Marginal Top intrinsic".into()))
}

/// The parent assigns a *plot area* span. Extend it by the child's own
/// measured horizontal decoration bands, never by an assumed label width.
pub(super) fn outer(
    top: &PlotRegistration<'_>,
    parent: &MeasuredPlotPlan,
    round: &FeedbackRound,
) -> Result<PixelRect> {
    let Some(MarkPayload::Marginal(marks)) = parent.result.marks.as_ref().map(|m| &m.payload)
    else {
        return Err(Error::Render("missing Marginal Top allocation".into()));
    };
    let track = marks.top_track;
    let [left, right, ..] = round.insets(&top.scope.address, FeedbackKind::LinkedFrame);
    Ok(PixelRect::new(
        track.x0 - left,
        track.x1 + right,
        track.y0,
        track.y1,
    ))
}

pub(super) fn assign_x(parent: &MeasuredPlotPlan, child: &mut PlotMeasureAssignment) -> Result<()> {
    let (AxisDomainAssignments::Marginal { central, .. }, AxisDomainAssignments::Pair(pair)) =
        (&parent.selected.domains, &mut child.domains)
    else {
        return Err(Error::Render("missing linked measurement axes".into()));
    };
    pair[0].clone_from(&central[0]);
    Ok(())
}

pub(super) fn align(
    root: &Root<'_>,
    parent: &MeasuredPlotPlan,
    top: &PlotRegistration<'_>,
    child: &MeasuredPlotPlan,
    outer: PixelRect,
    round: &mut FeedbackRound,
) -> Result<()> {
    let host = &root.plot(&parent.plot_id)?.scope.address;
    let address = &top.scope.address;
    let area = &child.result.layout.projection;
    let joint = &parent.result.layout.projection;
    let body = area.panel_box();
    let left = body.x0 - outer.x0;
    let right = outer.x1 - body.x1;
    let frame = round.request_insets(
        address,
        address,
        FeedbackKind::LinkedFrame,
        [left, right, 0., 0.],
    )?;
    // If the statistical axis needs more room than the parent has to its
    // left, reserve only the shortfall. Reuse the Joint's existing gutter.
    let current = round.insets(host, FeedbackKind::SharedAlignment);
    let cell = parent.selected.cell;
    let joint_box = joint.panel_box();
    let reserves = [
        (current[0] + cell.x0 + left - joint_box.x0).max(0.),
        (current[1] + joint_box.x1 + right - cell.x1).max(0.),
        0.,
        0.,
    ];
    let reserve = round.request_insets(address, host, FeedbackKind::SharedAlignment, reserves)?;
    if frame.is_some() || reserve.is_some() {
        round.miss(
            address,
            FitKind::TrackOrResidual,
            &[frame, reserve],
            "Marginal Top needs horizontal decoration space",
        )?;
    } else if (body.x0, body.x1) != (joint_box.x0, joint_box.x1) {
        return Err(Error::Render(
            "Marginal Top measurement span differs from Joint".into(),
        ));
    }
    if area.x_range() != joint.x_range() || area.x_reversed() != joint.x_reversed() {
        return Err(Error::Render(
            "Marginal Top and Joint received different measurement windows".into(),
        ));
    }
    Ok(())
}
