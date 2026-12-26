//! Reconcile each original measurement variable across native and mounted
//! cells. The second axis of a univariate draw belongs only to that child.
use super::{
    FeedbackRound, FitKind, MeasuredPlotPlan, PixelRect, PlotRegistration, PlotRegistryBuilder,
    RootTitleBlockIntrinsics, RootTitleBlockPlan, TextRequestContext,
};
use crate::{
    coordinates::AxisScale,
    layout::{
        interior::{sizing, MarkPayload},
        kernel::FeedbackKind,
        RangeProvenance,
    },
    orchestrator::{
        assignment::{AxisDomainAssignments, PlotMeasureAssignment},
        registration::{
            AxisIntentRef, AxisSpace, DisplayExtent, PreparedAxesOwner, PreparedFamily, SharedUnit,
        },
    },
    plots::matrix::{Link, TrackIntrinsics},
    theme::composition::hard,
    Error, Result,
};

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub(super) parent: usize,
    pub(super) ordinal: usize,
    pub(super) slots: [usize; 2],
    pub(super) single: bool,
}

pub(super) fn pending<'src>(
    parent_slot: usize,
    registry: &PlotRegistryBuilder<'src>,
    occurrence: &crate::elements::OccurrenceIdentity,
) -> Result<Vec<super::PendingInset<'src>>> {
    let parent = &registry.panels[parent_slot];
    let mut stack = Vec::new();
    let Some(regions) = &parent.source.payload.matrix_regions else {
        return Ok(stack);
    };
    let grid = parent.source.matrix_variables().expect("Matrix");
    crate::data::source::reserve_source(&mut stack, regions.cells.len())?;
    for (row, &y) in grid.rows().iter().enumerate() {
        for (&(_, x), cell) in regions.cells.range((y, 0)..=(y, usize::MAX)) {
            stack.push(super::PendingInset {
                area: super::ChildArea::Matrix(Target {
                    parent: parent_slot,
                    ordinal: grid.cell_ordinal(row, x)?,
                    slots: [x, y],
                    single: cell.binding == crate::plots::matrix::regions::Input::Value,
                }),
                source: &cell.child,
                source_window: None,
                connectors: false,
                occurrence: occurrence.matrix_cell(grid, (y, x), &cell.identity)?,
                parent_address: parent.scope.address.clone(),
                parent_appearance: parent.appearance.clone(),
                parent_render_name: parent.scope.render_name.clone(),
            });
        }
    }
    stack.reverse();

    Ok(stack)
}

impl Target {
    pub(super) fn configure(
        self,
        panel: &mut crate::orchestrator::registration::PlotRegistrationBuild<'_>,
    ) -> Result<()> {
        // Outer rulers own automatic measurement labels. Explicit local
        // labels/ticks and the univariate statistic keep their native slots.
        let policy = &mut panel.policy;
        let source = panel.source;
        let path = panel.scope.local_panel_path();
        let titles = source.copy_axis_titles()?;
        policy.matrix_measurements = [true, !self.single];
        for (side, title) in titles.iter().enumerate() {
            if !policy.matrix_measurements[side] {
                continue;
            }
            let (spec, label, ..) = source.effective_primary_axis_spec(side, None, &path);
            let ticks = spec.exact_ticks.is_some()
                || spec.format.is_some()
                || spec.generation != crate::coordinates::TickGeneration::automatic()
                || spec.minor_ticks.is_enabled();
            policy.axis_text.tick_labels[side] = ticks;
            policy.axis_text.titles[side] = label.is_some() || title.provided().is_some();
            policy.tick_marks[side] = ticks;
        }
        Ok(())
    }

    pub(super) fn link(self, registry: &mut PlotRegistryBuilder<'_>, slot: usize) -> Result<()> {
        let (parents, children) = registry.panels.split_at_mut(slot);
        let parent = &mut parents[self.parent];
        let child = &mut children[0];
        let Some(PreparedAxesOwner::Matrix { variables, .. }) = &mut parent.axes else {
            unreachable!("Matrix")
        };
        let sources = child.axes.as_ref().expect("prepared child").sources();
        let path = child.scope.local_panel_path();
        for (side, &variable) in self.slots.iter().enumerate() {
            if self.single && side == 1 {
                continue;
            }
            let axis = &sources[side];
            let (spec, ..) = child.source.effective_primary_axis_spec(side, None, &path);
            if !child.source.coordinates_spec().is_cartesian()
                || spec.reversed
                || !spec.scale.is_linear()
                || !spec.breaks.is_empty()
                || !matches!(axis.witness.space, AxisSpace::Continuous(AxisScale::Linear))
                || axis.temporal.is_some()
            {
                return Err(Error::Data(
                    format!(
                        "Matrix {:?} needs an increasing, unbroken linear numeric {} measurement",
                        child.scope.panel_path(),
                        ["x", "y"][side]
                    )
                    .into(),
                ));
            }
            let shared = variables[variable].as_mut().expect("active variable");
            if let Some(window) = spec.window {
                let (lower, upper) = window.pair();
                if shared.base_provenance == RangeProvenance::Configured
                    && shared.base_seed.expect("trained variable").pair() != (lower, upper)
                {
                    return Err(Error::Data(
                        format!(
                            "conflicting Matrix measurement limits at {:?}",
                            child.scope.panel_path()
                        )
                        .into(),
                    ));
                }
                shared.base_seed = Some(DisplayExtent { lower, upper });
                shared.base_provenance = RangeProvenance::Configured;
            } else if shared.base_provenance == RangeProvenance::Automatic {
                // An axisless Drawing's pixel fallback is not a measurement.
                if matches!(&child.family, Some(PreparedFamily::Drawing(m)) if [m.x_range, m.y_range][side].is_none())
                {
                    continue;
                }
                let base = shared.base_seed.as_mut().expect("trained variable");
                let extent = axis.base_seed.expect("trained child");
                base.lower = base.lower.min(extent.lower);
                base.upper = base.upper.max(extent.upper);
            }
        }
        let Some(PreparedFamily::Matrix(marks)) = &mut parent.family else {
            unreachable!("Matrix")
        };
        crate::layout::fit::reserve_growth(&mut marks.links, 1, "Matrix child")?;
        marks.links.push(Link {
            child: slot,
            address: child.scope.address.clone(),
            slots: self.slots,
            single: self.single,
        });
        Ok(())
    }

    pub(super) fn address(
        self,
        pending: &super::PendingInset<'_>,
    ) -> Result<(super::ComponentAddress, String)> {
        let ordinal = u32::try_from(self.ordinal)
            .map_err(|_| Error::Render("Matrix cell index overflow".into()))?;
        Ok((
            pending
                .parent_address
                .child(super::AddressRole::MatrixCell, ordinal)?
                .child(super::AddressRole::PlotBody, 0)?,
            pending.parent_render_name.as_deref().map_or_else(
                || format!("matrix-{ordinal}"),
                |name| format!("{name}-matrix-{ordinal}"),
            ),
        ))
    }

    fn intrinsics(
        child: &PlotRegistration<'_>,
        intrinsic: &crate::orchestrator::root::PlotIntrinsics,
        title: RootTitleBlockIntrinsics,
        request: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<TrackIntrinsics> {
        let (width, height) =
            sizing::combined_body_minimum(child, intrinsic, operation, request, None)?;
        let padding = request.root_padding_lengths()?;
        let width = hard(
            &padding
                .horizontal()
                .add_pixels(width.max(title.widths().0))?,
        )?;
        let height = RootTitleBlockPlan::minimum_height(request, child.source.prose(), height)?
            .max(hard(&padding.vertical().add_pixels(height)?)?);
        // A shared measurement normally has no local ruler text. Count
        // only its edge clearance unless the child actually owns that text.
        let edge = request.panel_edge_lengths()?;
        let text = &child.policy.axis_text;
        let has_text = |side: usize| {
            child.component_axis_declared(side) && (text.tick_labels[side] || text.titles[side])
        };
        let (left, right) = if has_text(1) {
            sizing::horizontal_gutter_preference(child.source, Some(child), operation, request)?
        } else {
            (hard(&edge.left)?, hard(&edge.right)?)
        };
        let bottom = if has_text(0) {
            sizing::bottom_gutter_preference(child, request)?
        } else {
            hard(&edge.bottom)?
        };
        Ok(TrackIntrinsics {
            minimum: [width, height],
            bands: [
                hard(&padding.left.add_pixels(left.ceil())?)?,
                hard(&padding.right.add_pixels(right.ceil())?)?,
                hard(&padding.bottom.add_pixels(bottom.ceil())?)?,
                hard(&padding.top.add_length(&edge.top))?,
            ],
        })
    }

    fn area(self, parent: &MeasuredPlotPlan) -> Result<PixelRect> {
        let Some(MarkPayload::Matrix(marks)) = parent.result.marks.as_ref().map(|m| &m.payload)
        else {
            return Err(Error::Render("missing Matrix child allocation".into()));
        };
        Ok(marks.child_area(self.ordinal))
    }

    pub(super) fn outer(
        self,
        child: &PlotRegistration<'_>,
        parent: &MeasuredPlotPlan,
        round: &FeedbackRound,
    ) -> Result<PixelRect> {
        let area = self.area(parent)?;
        let [left, right, bottom, top] =
            round.insets(&child.scope.address, FeedbackKind::LinkedFrame);
        Ok(PixelRect::new(
            area.x0 - left,
            area.x1 + right,
            area.y0 - bottom,
            area.y1 + top,
        ))
    }

    pub(super) fn assign(self, parent: &MeasuredPlotPlan, child: &mut PlotMeasureAssignment) {
        let (AxisDomainAssignments::Matrix { variables, .. }, AxisDomainAssignments::Pair(pair)) =
            (&parent.selected.domains, &mut child.domains)
        else {
            unreachable!("Matrix child axes")
        };
        for (side, &variable) in self.slots.iter().enumerate() {
            if !self.single || side == 0 {
                pair[side].clone_from(variables[variable].as_ref().expect("active variable"));
            }
        }
    }

    pub(super) fn align(
        self,
        parent: &MeasuredPlotPlan,
        registered: &PlotRegistration<'_>,
        child: &MeasuredPlotPlan,
        outer: PixelRect,
        round: &mut FeedbackRound,
    ) -> Result<()> {
        let address = &registered.scope.address;
        let projection = &child.result.layout.projection;
        let body = projection.panel_box();
        let bands = [
            body.x0 - outer.x0,
            outer.x1 - body.x1,
            body.y0 - outer.y0,
            outer.y1 - body.y1,
        ];
        let frame = round.request_insets(address, address, FeedbackKind::LinkedFrame, bands)?;
        if frame.is_some() {
            round.miss(
                address,
                FitKind::TrackOrResidual,
                &[frame],
                "Matrix child needs decoration space",
            )?;
        } else {
            let target = self.area(parent)?;
            if body.as_tuple() != target.as_tuple() {
                return Err(Error::Render(format!("Matrix child {:?} has inconsistent measurement area: {body:?} vs {target:?}",registered.scope.panel_path()).into()));
            }
            let AxisDomainAssignments::Matrix { variables, .. } = &parent.selected.domains else {
                unreachable!("Matrix")
            };
            for (side, &variable) in self.slots.iter().enumerate() {
                if (!self.single || side == 0)
                    && [projection.x_range(), projection.y_range()][side]
                        != variables[variable]
                            .as_ref()
                            .expect("variable")
                            .extent
                            .pair()
                {
                    return Err(Error::Render(
                        format!(
                            "Matrix child {:?} has inconsistent measurement window",
                            registered.scope.panel_path()
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Finalize every member after the last contributor to the same variable.
pub(super) fn finish(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    resources: &crate::font::canonical::OperationContext,
) -> Result<()> {
    let (parents, children) = registry.panels.split_at_mut(parent + 1);
    let parent = &parents[parent];
    let Some(PreparedFamily::Matrix(marks)) = &parent.family else {
        return Ok(());
    };
    if marks.links.is_empty() {
        return Ok(());
    }
    let owner = parent.axes.as_ref().expect("Matrix");
    let variables = owner.matrix().expect("Matrix");
    // Each original variable can occur on either physical axis. Its outer
    // ruler participates, but a diagonal statistic is a different quantity.
    let mut units = crate::data::source::collect_source(variables.iter().map(|axis| {
        let mut unit = SharedUnit::default();
        if let Some(axis) = axis {
            let AxisIntentRef::MatrixVariable { format, .. } =
                owner.axis_at(parent.source, axis.witness.slot).intent
            else {
                unreachable!("Matrix variable")
            };
            unit.include(format.map(AsRef::as_ref), &parent.scope, "Matrix")?;
        }
        Ok(unit)
    }))?;
    for link in &marks.links {
        let child = &children[link.child - parent.scope.id.slot - 1];
        for (side, &variable) in link.slots.iter().enumerate() {
            if !link.single || side == 0 {
                units[variable].include_primary(child, side)?;
            }
        }
    }
    for link in &marks.links {
        let child = &mut children[link.child - parent.scope.id.slot - 1];
        let axes = child.axes.as_mut().expect("child").sources_mut();
        for (side, &variable) in link.slots.iter().enumerate() {
            if !link.single || side == 0 {
                let shared = variables[variable].as_ref().expect("active variable");
                axes[side].base_seed = shared.base_seed;
                axes[side].base_provenance = shared.base_provenance;
            }
        }
        crate::plots::shared_x::finish_panel(child, resources)?;
    }
    Ok(())
}

/// Aggregate once per registered Matrix, before tracks are probed by layout.
pub(super) fn prepare_intrinsics(
    insets: &super::PreparedInsets,
    plots: &[PlotRegistration<'_>],
    intrinsics: &[(
        super::PlotOccurrenceId,
        crate::orchestrator::root::PlotIntrinsics,
    )],
    text: &super::TextService,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()> {
    for parent in plots {
        let PreparedFamily::Matrix(marks) = &parent.family else {
            continue;
        };
        if marks.links.is_empty() {
            continue;
        }
        let variables = parent.axes.matrix().expect("Matrix");
        let mut tracks = crate::data::source::collect_source(
            variables.iter().map(|_| Ok(TrackIntrinsics::default())),
        )?;
        for &index in insets.roots_for(&parent.scope.id) {
            let level = &insets.levels[index];
            let super::ChildArea::Matrix(target) = level.area else {
                continue;
            };
            let slot = level.single_id().slot;
            let child = &plots[slot];
            let request = TextRequestContext::new(&child.appearance, text);
            let sizes = Target::intrinsics(
                child,
                &intrinsics[slot].1,
                level.root_text,
                &request,
                operation,
            )?;
            for (side, &variable) in target.slots.iter().enumerate() {
                let track = &mut tracks[variable];
                track.minimum[side] = track.minimum[side].max(sizes.minimum[side]);
                for index in [side * 2, side * 2 + 1] {
                    track.bands[index] = track.bands[index].max(sizes.bands[index]);
                }
            }
        }
        marks
            .track_intrinsics
            .set(tracks)
            .map_err(|_| Error::Render("duplicate Matrix intrinsics".into()))?;
    }
    Ok(())
}
