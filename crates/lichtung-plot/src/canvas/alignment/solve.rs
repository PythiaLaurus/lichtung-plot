//! Per-round alignment feedback and constraint solving.

use super::{
    alignment_add, alignment_decrease, alignment_filled, alignment_neg, alignment_sub,
    alignment_vec, lp, AlignedSpan, AlignmentEdges, AlignmentMemberMetrics, Canvas, CanvasScope,
    CenterComponentBinding, Error, MeasuredPlotPlan, PreparedAlignmentConstraints,
    PreparedCenterGroup, PreparedCenterSolveComponent,
};
use crate::layout::kernel::{FeedbackKind, FeedbackRound, FitKind, LayoutScalar, SpatialRounding};

impl CanvasScope<'_, '_> {
    /// Solve in the same absolute, upward-positive integer coordinates as
    /// plot areas. Only participating owners need entries; no feedback
    /// reserve is needed because movement stays inside the original box.
    pub(in crate::canvas) fn aligned_allocations(
        self,
        horizontal: bool,
        mut bounds: impl FnMut(usize) -> Result<super::AllocationBounds, Error>,
    ) -> Result<Vec<AlignedSpan>, Error> {
        let Some(constraints) = self
            .canvas_topology()
            .alignment_groups
            .allocated
            .iter()
            .find(|axis| axis.horizontal == horizontal)
        else {
            return Ok(Vec::new());
        };
        let count = constraints.panels.len();
        let mut metrics = alignment_vec(count, "Canvas allocated-box bounds")?;
        for (position, panel) in constraints.panels.iter().enumerate() {
            if position.is_multiple_of(128) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let super::AllocationBounds {
                low,
                high,
                minimum,
                measured,
                baseline,
            } = bounds(panel.index)?;
            metrics.push(AlignmentMemberMetrics {
                low,
                high,
                required: minimum.max(1),
                measured,
                baseline,
                body_after: high - low,
                minimum,
            });
        }
        let (left, right) = self
            .canvas()
            .solve_alignment_bounds(self, constraints, &metrics)?;
        let mut solved = alignment_vec(count, "Canvas aligned allocations")?;
        for (panel, original) in constraints.panels.iter().zip(metrics) {
            crate::operation::check()?;
            let (low, high) = (left[panel.left], right[panel.right]);
            if low < original.low || high > original.high {
                return Err(Error::Render(
                    "Canvas aligned allocation exceeds the original panel".into(),
                ));
            }
            solved.push(AlignedSpan {
                index: panel.index,
                low,
                high,
            });
        }
        Ok(solved)
    }
}

impl Canvas {
    fn alignment_member_metrics(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &FeedbackRound,
        horizontal: bool,
        index: usize,
    ) -> Result<AlignmentMemberMetrics, Error> {
        let axis_name = if horizontal { "x" } else { "y" };
        let Some(plan) = plans.get(index).copied().flatten() else {
            let label = self
                .placements
                .owner_label_prefixed(&scope.prefix_path(), index);
            return Err(Error::Render(
                format!(
                    "Canvas {axis_name} alignment participant {label} is missing its measured Plot plan"
                )
                .into(),
            ));
        };
        let body = plan.panel_box;
        let (body_span, minimum) = if horizontal {
            (
                spatial_quanta(body.x1)?
                    .checked_sub(spatial_quanta(body.x0)?)
                    .ok_or_else(|| {
                        Error::Render("Canvas x alignment body span overflowed".into())
                    })?,
                ceil_quanta(plan.minimum_body.0)?,
            )
        } else {
            (
                spatial_quanta(body.y1)?
                    .checked_sub(spatial_quanta(body.y0)?)
                    .ok_or_else(|| {
                        Error::Render("Canvas y alignment body span overflowed".into())
                    })?,
                ceil_quanta(plan.minimum_body.1)?,
            )
        };
        let owner = scope.owner_address(index)?;
        let (low, area_high, slack, body_after) = pending_alignment_bounds(
            round,
            &owner,
            &plan.result.layout.projection,
            body_span,
            horizontal,
        )?;
        let required = (minimum - slack).max(1);
        Ok(AlignmentMemberMetrics {
            low,
            high: area_high,
            required,
            measured: required,
            baseline: None,
            body_after,
            minimum,
        })
    }

    pub(crate) fn apply_alignment_feedback(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &mut FeedbackRound,
    ) -> Result<(), Error> {
        for constraints in &scope.canvas_topology().alignment_groups.plot_areas {
            self.apply_constrained_alignments(scope, plans, round, constraints)?;
        }
        Ok(())
    }

    fn publish_alignment_reserve(
        round: &mut FeedbackRound,
        owner: &crate::layout::ComponentAddress,
        current: [i64; 4],
        desired: [i64; 4],
    ) -> Result<(), Error> {
        if desired != current {
            let values = desired.map(quanta_pixels);
            if let Some(request) =
                round.request_insets(owner, owner, FeedbackKind::SharedAlignment, values)?
            {
                round.miss(
                    owner,
                    FitKind::TrackOrResidual,
                    &[Some(request)],
                    "aligned plot area requires a panel alignment reserve",
                )?;
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "constrained alignment feedback keeps shared edge, center and reserve publication in one deterministic pass"
    )]
    fn apply_constrained_alignments(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &mut FeedbackRound,
        constraints: &PreparedAlignmentConstraints,
    ) -> Result<(), Error> {
        let horizontal = constraints.horizontal;
        let count = constraints.panels.len();
        let mut metrics = alignment_vec(count, "Canvas alignment member metrics")?;
        for panel in &constraints.panels {
            crate::operation::check()?;
            metrics.push(self.alignment_member_metrics(
                scope,
                plans,
                round,
                horizontal,
                panel.index,
            )?);
        }
        let (left_values, right_values) =
            self.solve_alignment_bounds(scope, constraints, &metrics)?;
        let center_involved = !constraints.center_components.is_empty();
        for (position, panel) in constraints.panels.iter().enumerate() {
            crate::operation::check()?;
            let member = &metrics[position];
            let owner = scope.owner_address(panel.index)?;
            let low_constrained = constraints.left_classes[panel.left].len() > 1;
            let high_constrained = constraints.right_classes[panel.right].len() > 1;
            let (left_delta, right_delta) = if low_constrained || high_constrained {
                let center_panel = panel.center.is_some();
                let target_low =
                    (low_constrained || center_panel).then_some(left_values[panel.left]);
                let target_high =
                    (high_constrained || center_panel).then_some(right_values[panel.right]);
                let changed = target_low.is_some_and(|target| target != member.low)
                    || target_high.is_some_and(|target| target != member.high);
                if !changed {
                    continue;
                }
                let plan = plans[panel.index].expect("validated alignment plan");
                let pending = pending_alignment_deltas(round, &owner)?;
                alignment_insets_for_edges(
                    &plan.result.layout.projection,
                    pending,
                    horizontal,
                    target_low,
                    target_high,
                )?
            } else {
                let left_delta = alignment_decrease(
                    left_values[panel.left],
                    member.low,
                    "Canvas constrained alignment left delta underflowed",
                )?;
                let right_delta = alignment_decrease(
                    member.high,
                    right_values[panel.right],
                    "Canvas constrained alignment right delta underflowed",
                )?;
                (left_delta, right_delta)
            };
            if left_delta == 0 && right_delta == 0 {
                continue;
            }
            let final_body = alignment_sub(
                member.body_after,
                left_delta,
                "Canvas constrained alignment body span overflowed",
            )
            .and_then(|value| {
                alignment_sub(
                    value,
                    right_delta,
                    "Canvas constrained alignment body span overflowed",
                )
            })?;
            if final_body < member.minimum {
                return Err(self.constrained_alignment_width_error(
                    scope,
                    horizontal,
                    constraints,
                    position,
                    final_body,
                    member.minimum,
                    center_involved,
                )?);
            }
            let current = round.insets_quanta(&owner, FeedbackKind::SharedAlignment);
            let mut desired = current;
            if horizontal {
                desired[0] = alignment_add(
                    current[0],
                    left_delta,
                    "Canvas x alignment reserve overflowed",
                )?;
                desired[1] = alignment_add(
                    current[1],
                    right_delta,
                    "Canvas x alignment reserve overflowed",
                )?;
            } else {
                desired[2] = alignment_add(
                    current[2],
                    left_delta,
                    "Canvas y alignment reserve overflowed",
                )?;
                desired[3] = alignment_add(
                    current[3],
                    right_delta,
                    "Canvas y alignment reserve overflowed",
                )?;
            }
            Self::publish_alignment_reserve(round, &owner, current, desired)?;
        }
        Ok(())
    }

    fn solve_alignment_bounds(
        &self,
        scope: CanvasScope<'_, '_>,
        constraints: &PreparedAlignmentConstraints,
        metrics: &[AlignmentMemberMetrics],
    ) -> Result<(Vec<i64>, Vec<i64>), Error> {
        let horizontal = constraints.horizontal;
        let left_count = constraints.left_classes.len();
        let right_count = constraints.right_classes.len();
        let mut left_values =
            alignment_filled(left_count, i64::MIN, "Canvas alignment left bounds")?;
        let mut right_values =
            alignment_filled(right_count, i64::MAX, "Canvas alignment right bounds")?;
        for (position, panel) in constraints.panels.iter().enumerate() {
            let member = &metrics[position];
            left_values[panel.left] = left_values[panel.left].max(member.low);
            right_values[panel.right] = right_values[panel.right].min(member.high);
        }
        constraints.bind_baselines(scope, metrics, &mut right_values)?;
        self.check_constrained_alignment_widths(
            scope,
            horizontal,
            constraints,
            metrics,
            &left_values,
            &right_values,
            false,
        )?;
        if !constraints.center_components.is_empty() {
            self.solve_center_alignment_classes(
                scope,
                horizontal,
                constraints,
                metrics,
                &mut left_values,
                &mut right_values,
            )?;
            self.check_constrained_alignment_widths(
                scope,
                horizontal,
                constraints,
                metrics,
                &left_values,
                &right_values,
                true,
            )?;
        }
        Ok((left_values, right_values))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "constrained width verification shares the prepared axis, metrics and solved endpoint bounds"
    )]
    fn check_constrained_alignment_widths(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        metrics: &[AlignmentMemberMetrics],
        left_values: &[i64],
        right_values: &[i64],
        center_involved: bool,
    ) -> Result<(), Error> {
        for (position, panel) in constraints.panels.iter().enumerate() {
            crate::operation::check()?;
            let span = right_values[panel.right]
                .checked_sub(left_values[panel.left])
                .ok_or_else(|| {
                    Error::Render("Canvas constrained alignment width overflowed".into())
                })?;
            let required = metrics[position].required;
            if span < required {
                return Err(self.constrained_alignment_width_error(
                    scope,
                    horizontal,
                    constraints,
                    position,
                    span,
                    required,
                    center_involved,
                )?);
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "diagnostic naming needs the constrained panel, physical axis and hard-width quantities"
    )]
    fn constrained_alignment_width_error(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        position: usize,
        span: i64,
        required: i64,
        center_involved: bool,
    ) -> Result<Error, Error> {
        let panel = &constraints.panels[position];
        let left_members = &constraints.left_classes[panel.left];
        let right_members = &constraints.right_classes[panel.right];
        let left_constrained = left_members.len() > 1;
        let right_constrained = right_members.len() > 1;
        let centers = panel
            .center
            .filter(|_| center_involved)
            .map_or(&[][..], |center| {
                constraints.center_groups[center].members.as_slice()
            });
        let baselines = constraints
            .baselines
            .iter()
            .find(|group| {
                group
                    .iter()
                    .any(|&member| constraints.panels[member].right == panel.right)
            })
            .map_or(&[][..], Vec::as_slice);
        let mut involved = alignment_vec(
            left_members
                .len()
                .saturating_add(right_members.len())
                .saturating_add(centers.len())
                .saturating_add(baselines.len())
                .saturating_add(1),
            "Canvas alignment failure members",
        )?;
        involved.push(panel.index);
        if left_constrained {
            for &member in left_members {
                crate::operation::check()?;
                involved.push(constraints.panels[member].index);
            }
        }
        if right_constrained {
            for &member in right_members {
                crate::operation::check()?;
                involved.push(constraints.panels[member].index);
            }
        }
        for &member in centers.iter().chain(baselines) {
            crate::operation::check()?;
            involved.push(constraints.panels[member].index);
        }
        involved.sort_unstable();
        involved.dedup();
        let labels = self.alignment_failure_labels(scope, &involved)?;
        let axis_name = if horizontal { "x" } else { "y" };
        let low_edge = if horizontal {
            AlignmentEdges::Start
        } else {
            AlignmentEdges::End
        };
        let high_edge = if horizontal {
            AlignmentEdges::End
        } else {
            AlignmentEdges::Start
        };
        let target = constraints.target.label();
        let direction = if !baselines.is_empty() {
            AlignmentEdges::Baseline.direction(horizontal)
        } else if center_involved {
            AlignmentEdges::Center.direction(horizontal)
        } else if left_constrained && right_constrained {
            AlignmentEdges::Both.direction(horizontal)
        } else if left_constrained {
            low_edge.direction(horizontal)
        } else if right_constrained {
            high_edge.direction(horizontal)
        } else {
            AlignmentEdges::Both.direction(horizontal)
        };
        Ok(Error::Render(
            format!(
                "Canvas {axis_name}-axis CSS {direction} {target} alignment has no feasible hard minimum for participating panels [{}]: available span {:.3}px is smaller than required {:.3}px",
                labels.join(", "),
                quanta_pixels(span),
                quanta_pixels(required)
            )
            .into(),
        ))
    }

    fn center_alignment_error(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        center: &PreparedCenterGroup,
        conflict_panel: Option<usize>,
        detail: &str,
    ) -> Result<Error, Error> {
        let extra = conflict_panel.map_or(0, |position| {
            let panel = &constraints.panels[position];
            constraints.left_classes[panel.left]
                .len()
                .saturating_add(constraints.right_classes[panel.right].len())
                .saturating_add(1)
        });
        let mut involved = alignment_vec(
            center.members.len().saturating_add(extra),
            "Canvas center alignment failure members",
        )?;
        for &member in &center.members {
            crate::operation::check()?;
            involved.push(constraints.panels[member].index);
        }
        if let Some(position) = conflict_panel {
            let panel = &constraints.panels[position];
            involved.push(panel.index);
            for &member in &constraints.left_classes[panel.left] {
                crate::operation::check()?;
                involved.push(constraints.panels[member].index);
            }
            for &member in &constraints.right_classes[panel.right] {
                crate::operation::check()?;
                involved.push(constraints.panels[member].index);
            }
        }
        involved.sort_unstable();
        involved.dedup();
        let labels = self.alignment_failure_labels(scope, &involved)?;
        let axis_name = if horizontal { "x" } else { "y" };
        let target = constraints.target.label();
        let direction = AlignmentEdges::Center.direction(horizontal);
        Ok(Error::Render(
            format!(
                "Canvas {axis_name}-axis CSS {direction} {target} alignment has no feasible hard minimum for participating panels [{}]: {detail}",
                labels.join(", ")
            )
            .into(),
        ))
    }

    fn alignment_failure_labels(
        &self,
        scope: CanvasScope<'_, '_>,
        indices: &[usize],
    ) -> Result<Vec<String>, Error> {
        let mut labels = alignment_vec(indices.len(), "Canvas alignment failure labels")?;
        for &index in indices {
            crate::operation::check()?;
            labels.push(
                self.placements
                    .owner_label_prefixed(&scope.prefix_path(), index),
            );
        }
        Ok(labels)
    }

    fn solve_center_alignment_classes(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        metrics: &[AlignmentMemberMetrics],
        left_values: &mut [i64],
        right_values: &mut [i64],
    ) -> Result<(), Error> {
        let left_count = constraints.left_classes.len();
        let total_vars = left_count
            .checked_add(right_values.len())
            .ok_or_else(|| Error::Render("Canvas alignment variable count overflowed".into()))?;
        let mut node_component =
            alignment_vec(total_vars, "Canvas center alignment component lookup")?;
        node_component.resize(total_vars, usize::MAX);
        let mut bindings = Vec::new();
        for component in &constraints.center_components {
            crate::operation::check()?;
            if component.group_indices.len() == 1 && component.baseline_links.is_empty() {
                self.solve_single_center_component(
                    scope,
                    horizontal,
                    constraints,
                    component.group_indices[0],
                    component,
                    metrics,
                    left_values,
                    right_values,
                    &mut node_component,
                    &mut bindings,
                )?;
            } else {
                self.solve_multi_center_component(
                    scope,
                    horizontal,
                    constraints,
                    component,
                    metrics,
                    left_values,
                    right_values,
                )?;
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a single coupled center component uses prepared topology, per-round bounds and shared scratch vectors"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "closed-form single-center constraints derive feasible target bounds and final endpoints in one pass"
    )]
    fn solve_single_center_component(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        group_index: usize,
        component: &PreparedCenterSolveComponent,
        metrics: &[AlignmentMemberMetrics],
        left_values: &mut [i64],
        right_values: &mut [i64],
        node_component: &mut [usize],
        bindings: &mut Vec<CenterComponentBinding>,
    ) -> Result<(), Error> {
        let group = &constraints.center_groups[group_index];
        let left_count = constraints.left_classes.len();
        bindings.clear();
        crate::layout::fit::reserve(
            bindings,
            group.subcomponents.len(),
            "Canvas center alignment component bindings",
        )?;
        for (component_id, subcomponent) in group.subcomponents.iter().enumerate() {
            let mut y_floor = i64::MIN;
            for &right_class in &subcomponent.right_classes {
                let y = alignment_neg(
                    right_values[right_class],
                    "Canvas center alignment right bound overflowed",
                )?;
                y_floor = y_floor.max(y);
                node_component[left_count + right_class] = component_id;
            }
            let mut left_floor = i64::MIN;
            for &left_class in &subcomponent.left_classes {
                left_floor = left_floor.max(left_values[left_class]);
                node_component[left_class] = component_id;
            }
            bindings.push(CenterComponentBinding {
                y_floor,
                left_floor,
            });
        }
        let mut hard = CenterRange::default();
        let mut measured = CenterRange::default();
        let mut retain = true;
        for &position in &component.panels {
            crate::operation::check()?;
            let panel = &constraints.panels[position];
            let member = &metrics[position];
            let (left_len, left_terms) = {
                let id = node_component[panel.left];
                if id == usize::MAX {
                    (1usize, [(0_i8, left_values[panel.left]), (0, 0)])
                } else {
                    let binding = &bindings[id];
                    (2usize, [(1_i8, binding.y_floor), (0, binding.left_floor)])
                }
            };
            let (right_len, right_terms) = {
                let id = node_component[left_count + panel.right];
                if id == usize::MAX {
                    let y = alignment_neg(
                        right_values[panel.right],
                        "Canvas center alignment right bound overflowed",
                    )?;
                    (1usize, [(0_i8, y), (0, 0)])
                } else {
                    let binding = &bindings[id];
                    (
                        2usize,
                        [(0_i8, binding.y_floor), (-1_i8, binding.left_floor)],
                    )
                }
            };
            for &(left_slope, left_intercept) in &left_terms[..left_len] {
                for &(right_slope, right_intercept) in &right_terms[..right_len] {
                    let total_slope = i32::from(left_slope) + i32::from(right_slope);
                    let intercept = alignment_add(
                        left_intercept,
                        right_intercept,
                        "Canvas center alignment width term overflowed",
                    )?;
                    if !hard.restrict(total_slope, intercept, member.required, position)? {
                        return Err(self.center_alignment_error(
                            scope,
                            horizontal,
                            constraints,
                            group,
                            Some(position),
                            "required span conflicts with the hard minimum",
                        )?);
                    }
                    if retain && member.measured > member.required {
                        retain =
                            measured.restrict(total_slope, intercept, member.measured, position)?;
                    }
                }
            }
        }
        let (Some((mut low_bound, lower_panel)), Some((mut high_bound, _))) = (hard.low, hard.high)
        else {
            return Err(self.center_alignment_error(
                scope,
                horizontal,
                constraints,
                group,
                None,
                "center alignment produced no bounded feasible range",
            )?);
        };
        if low_bound > high_bound {
            return Err(self.center_alignment_error(
                scope,
                horizontal,
                constraints,
                group,
                Some(lower_panel),
                "center alignment has no common feasible range",
            )?);
        }
        // Retain the measured plans together when their interval intersects
        // the hard range. Otherwise the actual allocation can adapt them.
        if retain {
            let low = measured
                .low
                .map_or(low_bound, |(value, _)| low_bound.max(value));
            let high = measured
                .high
                .map_or(high_bound, |(value, _)| high_bound.min(value));
            if low <= high {
                (low_bound, high_bound) = (low, high);
            }
        }
        let mut min_center = i64::MAX;
        let mut max_center = i64::MIN;
        for &position in &group.target_members {
            let member = &metrics[position];
            let sum = alignment_add(
                member.low,
                member.high,
                "Canvas alignment center sum overflowed",
            )?;
            min_center = min_center.min(sum);
            max_center = max_center.max(sum);
        }
        let spread = alignment_sub(
            max_center,
            min_center,
            "Canvas alignment center spread overflowed",
        )?;
        let midpoint = alignment_add(
            min_center,
            spread / 2,
            "Canvas alignment center midpoint overflowed",
        )?;
        let target = midpoint.clamp(low_bound, high_bound);
        for (component_id, subcomponent) in group.subcomponents.iter().enumerate() {
            crate::operation::check()?;
            let binding = &bindings[component_id];
            let degraded = alignment_sub(
                binding.left_floor,
                target,
                "Canvas center alignment y value overflowed",
            )?;
            let y = binding.y_floor.max(degraded);
            let left = alignment_add(y, target, "Canvas center alignment left value overflowed")?;
            let right = alignment_neg(y, "Canvas center alignment right value overflowed")?;
            for &left_class in &subcomponent.left_classes {
                left_values[left_class] = left;
            }
            for &right_class in &subcomponent.right_classes {
                right_values[right_class] = right;
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a coupled center component shares prepared topology, per-round metrics and final endpoint bounds"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "coupled center equalities are converted once to local increments and a deterministic minimax LP"
    )]
    fn solve_multi_center_component(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        component: &PreparedCenterSolveComponent,
        metrics: &[AlignmentMemberMetrics],
        left_values: &mut [i64],
        right_values: &mut [i64],
    ) -> Result<(), Error> {
        let left_vars = &component.left_classes;
        let right_vars = &component.right_classes;
        let left_count = left_vars.len();
        let increments_count = left_count
            .checked_add(right_vars.len())
            .ok_or_else(|| Error::Render("Canvas alignment LP variable count overflowed".into()))?;
        let minimax_variable = increments_count;
        let variables = increments_count
            .checked_add(1)
            .ok_or_else(|| Error::Render("Canvas alignment LP variable count overflowed".into()))?;
        let mut equation_count = component.baseline_links.len();
        for &group_index in &component.group_indices {
            equation_count = equation_count
                .checked_add(
                    constraints.center_groups[group_index]
                        .pairs
                        .len()
                        .saturating_sub(1),
                )
                .ok_or_else(|| {
                    Error::Render("Canvas alignment LP equation count overflowed".into())
                })?;
        }
        let mut equations = alignment_vec(equation_count, "Canvas alignment LP equations")?;
        let find_left = |class: usize| {
            left_vars
                .binary_search(&class)
                .map_err(|_| Error::Render("Canvas alignment left variable disappeared".into()))
        };
        let find_right = |class: usize| {
            right_vars
                .binary_search(&class)
                .map(|position| left_count + position)
                .map_err(|_| Error::Render("Canvas alignment right variable disappeared".into()))
        };
        for &group_index in &component.group_indices {
            crate::operation::check()?;
            let group = &constraints.center_groups[group_index];
            let (first_left, first_right) = group.pairs[0];
            let base_first = alignment_add(
                left_values[first_left],
                right_values[first_right],
                "Canvas alignment center sum overflowed",
            )?;
            let first_left_var = find_left(first_left)?;
            let first_right_var = find_right(first_right)?;
            for &(left, right) in &group.pairs[1..] {
                crate::operation::check()?;
                let base = alignment_add(
                    left_values[left],
                    right_values[right],
                    "Canvas alignment center sum overflowed",
                )?;
                let rhs = alignment_sub(
                    base_first,
                    base,
                    "Canvas alignment center equality overflowed",
                )?;
                let mut row = lp::LpRow::new(quanta_f64(rhs));
                row.push(find_left(left)?, 1.0);
                row.push(find_right(right)?, -1.0);
                row.push(first_left_var, -1.0);
                row.push(first_right_var, 1.0);
                equations.push(row);
            }
        }
        // Each linked top has already been tightened to its common
        // baseline. Center constraints may move those tops only together.
        for &(a, b) in &component.baseline_links {
            crate::operation::check()?;
            let mut row = lp::LpRow::new(0.);
            row.push(find_right(a)?, 1.);
            row.push(find_right(b)?, -1.);
            equations.push(row);
        }
        let inequality_count = component.panels.len().checked_mul(2).ok_or_else(|| {
            Error::Render("Canvas alignment LP inequality count overflowed".into())
        })?;
        let mut inequalities = alignment_vec(inequality_count, "Canvas alignment LP inequalities")?;
        for &position in &component.panels {
            crate::operation::check()?;
            let panel = &constraints.panels[position];
            let base = alignment_sub(
                right_values[panel.right],
                left_values[panel.left],
                "Canvas alignment width base overflowed",
            )?;
            let cap = alignment_sub(
                base,
                metrics[position].required,
                "Canvas alignment width capacity overflowed",
            )?;
            if cap < 0 {
                return Err(self.center_component_error(
                    scope,
                    horizontal,
                    constraints,
                    component,
                    "coupled center classes conflict with the hard minimum",
                )?);
            }
            let left_variable = find_left(panel.left)?;
            let right_variable = find_right(panel.right)?;
            let mut width_row = lp::LpRow::new(quanta_f64(cap));
            width_row.push(left_variable, 1.0);
            width_row.push(right_variable, 1.0);
            inequalities.push(width_row);
            let mut minimax_row = lp::LpRow::new(0.0);
            minimax_row.push(left_variable, 1.0);
            minimax_row.push(right_variable, 1.0);
            minimax_row.push(minimax_variable, -1.0);
            inequalities.push(minimax_row);
        }
        // Keep the same local LP and objective. Extra bounds are soft:
        // drop only this component's witnesses on proven infeasibility.
        for &position in &component.panels {
            crate::operation::check()?;
            let member = &metrics[position];
            if member.measured <= member.required {
                continue;
            }
            let panel = &constraints.panels[position];
            let base = alignment_sub(
                right_values[panel.right],
                left_values[panel.left],
                "Canvas alignment measured span overflowed",
            )?;
            if member.measured > base {
                inequalities.truncate(inequality_count);
                break;
            }
            let mut row = lp::LpRow::new(quanta_f64(base - member.measured));
            row.push(find_left(panel.left)?, 1.0);
            row.push(find_right(panel.right)?, 1.0);
            crate::layout::fit::reserve_growth(
                &mut inequalities,
                1,
                "Canvas measured alignment bounds",
            )?;
            inequalities.push(row);
        }
        let solve = |bounds: &[lp::LpRow]| {
            lp::find_feasible(variables, Some(minimax_variable), &equations, bounds)
        };
        let mut solution = solve(&inequalities)?;
        if solution.is_none() && inequalities.len() > inequality_count {
            solution = solve(&inequalities[..inequality_count])?;
        }
        let Some(solution) = solution else {
            return Err(self.center_component_error(
                scope,
                horizontal,
                constraints,
                component,
                "coupled center classes have no feasible common range",
            )?);
        };
        let mut increments = alignment_vec(increments_count, "Canvas alignment LP increments")?;
        for &value in &solution[..increments_count] {
            crate::operation::check()?;
            increments.push(floor_alignment_quanta(value)?);
        }
        for (position, &class) in left_vars.iter().enumerate() {
            crate::operation::check()?;
            left_values[class] = alignment_add(
                left_values[class],
                increments[position],
                "Canvas alignment left bound overflowed",
            )?;
        }
        for (position, &class) in right_vars.iter().enumerate() {
            crate::operation::check()?;
            right_values[class] = alignment_sub(
                right_values[class],
                increments[left_count + position],
                "Canvas alignment right bound overflowed",
            )?;
        }
        for &group_index in &component.group_indices {
            crate::operation::check()?;
            let group = &constraints.center_groups[group_index];
            let (first_left, first_right) = group.pairs[0];
            let first_sum = alignment_add(
                left_values[first_left],
                right_values[first_right],
                "Canvas alignment center sum overflowed",
            )?;
            for &(left, right) in &group.pairs[1..] {
                let sum = alignment_add(
                    left_values[left],
                    right_values[right],
                    "Canvas alignment center sum overflowed",
                )?;
                if first_sum.abs_diff(sum) > 2 {
                    return Err(self.center_component_error(
                        scope,
                        horizontal,
                        constraints,
                        component,
                        "coupled center equalities could not be quantized within one layout quantum",
                    )?);
                }
            }
        }
        Ok(())
    }

    fn center_component_error(
        &self,
        scope: CanvasScope<'_, '_>,
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
        component: &PreparedCenterSolveComponent,
        detail: &str,
    ) -> Result<Error, Error> {
        let mut involved = alignment_vec(
            component.panels.len(),
            "Canvas center alignment failure members",
        )?;
        for &position in &component.panels {
            crate::operation::check()?;
            involved.push(constraints.panels[position].index);
        }
        involved.sort_unstable();
        involved.dedup();
        let labels = self.alignment_failure_labels(scope, &involved)?;
        let axis_name = if horizontal { "x" } else { "y" };
        let target = constraints.target.label();
        let direction = if component.baseline_links.is_empty() {
            AlignmentEdges::Center.direction(horizontal)
        } else {
            "center and text baseline"
        };
        Ok(Error::Render(
            format!(
                "Canvas {axis_name}-axis CSS {direction} {target} alignment has no feasible hard minimum for participating panels [{}]: {detail}",
                labels.join(", ")
            )
            .into(),
        ))
    }
}

#[derive(Default)]
struct CenterRange {
    low: Option<(i64, usize)>,
    high: Option<(i64, usize)>,
}

impl CenterRange {
    /// Restrict twice the center by slope * center + intercept <= -span.
    /// A constant contradiction cannot be repaired by moving the center.
    fn restrict(
        &mut self,
        slope: i32,
        intercept: i64,
        span: i64,
        position: usize,
    ) -> Result<bool, Error> {
        let limit = alignment_neg(span, "Canvas center alignment width limit overflowed")?;
        if slope == 0 {
            return Ok(intercept <= limit);
        }
        if slope > 0 {
            let numerator = alignment_sub(
                limit,
                intercept,
                "Canvas center alignment upper bound overflowed",
            )?;
            let bound = numerator.div_euclid(i64::from(slope));
            if self.high.is_none_or(|(value, _)| bound < value) {
                self.high = Some((bound, position));
            }
        } else {
            let numerator = alignment_sub(
                intercept,
                limit,
                "Canvas center alignment lower bound overflowed",
            )?;
            let bound = signed_ceil_div(numerator, i64::from(-slope));
            if self.low.is_none_or(|(value, _)| bound > value) {
                self.low = Some((bound, position));
            }
        }
        Ok(true)
    }
}

fn signed_ceil_div(value: i64, divisor: i64) -> i64 {
    let quotient = value.div_euclid(divisor);
    if value.rem_euclid(divisor) == 0 {
        quotient
    } else {
        quotient.saturating_add(1)
    }
}

fn pending_alignment_deltas(
    round: &crate::layout::kernel::FeedbackRound,
    owner: &crate::layout::ComponentAddress,
) -> Result<[i64; 4], Error> {
    let current_axis = round.assigned_axis_gutters_quanta(owner);
    let next_axis = round.next_axis_gutters_quanta(owner);
    let current_ink = round.insets_quanta(owner, FeedbackKind::OwnedInk);
    let next_ink = round.next_insets_quanta(owner, FeedbackKind::OwnedInk);
    let mut deltas = [0_i64; 4];
    for side in 0..4 {
        deltas[side] = next_axis[side]
            .checked_sub(current_axis[side])
            .and_then(|value| {
                next_ink[side]
                    .checked_sub(current_ink[side])
                    .and_then(|ink| value.checked_add(ink))
            })
            .ok_or_else(|| Error::Render("Canvas alignment pending gutter overflowed".into()))?;
    }
    Ok(deltas)
}

fn alignment_insets_for_edges(
    projection: &crate::layout::Projection,
    pending: [i64; 4],
    horizontal: bool,
    target_low: Option<i64>,
    target_high: Option<i64>,
) -> Result<(i64, i64), Error> {
    let pending_pixels = pending.map(quanta_pixels);
    let (low_pixels, high_pixels) = projection.alignment_insets_pixels(
        pending_pixels,
        horizontal,
        target_low.map(quanta_pixels),
        target_high.map(quanta_pixels),
    );
    let low_initial = nearest_quanta(low_pixels)?.max(0);
    let high_initial = nearest_quanta(high_pixels)?.max(0);
    let low_offsets: &[i64] = if target_low.is_some() {
        &[-2, -1, 0, 1, 2]
    } else {
        &[0]
    };
    let high_offsets: &[i64] = if target_high.is_some() {
        &[-2, -1, 0, 1, 2]
    } else {
        &[0]
    };
    let mut best_exact: Option<(i64, i64, i64, i64)> = None;
    let mut best_fallback: Option<(i64, i64, i64, i64)> = None;
    for &low_offset in low_offsets {
        let low_delta = low_initial
            .checked_add(low_offset)
            .ok_or_else(|| Error::Render("Canvas alignment inset delta overflowed".into()))?;
        if low_delta < 0 || (target_low.is_none() && low_delta != 0) {
            continue;
        }
        for &high_offset in high_offsets {
            let high_delta = high_initial
                .checked_add(high_offset)
                .ok_or_else(|| Error::Render("Canvas alignment inset delta overflowed".into()))?;
            if high_delta < 0 || (target_high.is_none() && high_delta != 0) {
                continue;
            }
            let total = low_delta
                .checked_add(high_delta)
                .ok_or_else(|| Error::Render("Canvas alignment inset delta overflowed".into()))?;
            let mut deltas = pending_pixels;
            if horizontal {
                deltas[0] += quanta_pixels(low_delta);
                deltas[1] += quanta_pixels(high_delta);
            } else {
                deltas[2] += quanta_pixels(low_delta);
                deltas[3] += quanta_pixels(high_delta);
            }
            let predicted = projection.pixel_box_after_inset_deltas(deltas);
            let (low, high) = if horizontal {
                (spatial_quanta(predicted.x0)?, spatial_quanta(predicted.x1)?)
            } else {
                (spatial_quanta(predicted.y0)?, spatial_quanta(predicted.y1)?)
            };
            let mut error = 0_i64;
            if let Some(target) = target_low {
                error = error.saturating_add((low - target).abs());
            }
            if let Some(target) = target_high {
                error = error.saturating_add((high - target).abs());
            }
            let candidate = (error, total, low_delta, high_delta);
            if error == 0 {
                if best_exact.is_none_or(|best| (total, low_delta) < (best.1, best.2)) {
                    best_exact = Some(candidate);
                }
            } else if best_fallback
                .is_none_or(|best| (error, total, low_delta) < (best.0, best.1, best.2))
            {
                best_fallback = Some(candidate);
            }
        }
    }
    if let Some((_, _, low_delta, high_delta)) = best_exact {
        return Ok((low_delta, high_delta));
    }
    if let Some((_, _, low_delta, high_delta)) = best_fallback {
        return Ok((low_delta, high_delta));
    }
    Ok((0, 0))
}

fn pending_alignment_bounds(
    round: &crate::layout::kernel::FeedbackRound,
    owner: &crate::layout::ComponentAddress,
    projection: &crate::layout::Projection,
    body_span: i64,
    horizontal: bool,
) -> Result<(i64, i64, i64, i64), Error> {
    let deltas = pending_alignment_deltas(round, owner)?;
    let predicted = projection.pixel_box_after_inset_deltas(deltas.map(quanta_pixels));
    let (low, high) = if horizontal {
        (spatial_quanta(predicted.x0)?, spatial_quanta(predicted.x1)?)
    } else {
        (spatial_quanta(predicted.y0)?, spatial_quanta(predicted.y1)?)
    };
    let (low_side, high_side) = if horizontal { (0, 1) } else { (2, 3) };
    let body_after = body_span
        .checked_sub(deltas[low_side])
        .and_then(|value| value.checked_sub(deltas[high_side]))
        .ok_or_else(|| Error::Render("Canvas alignment pending body span overflowed".into()))?;
    let slack = (body_after - (high - low)).max(0);
    Ok((low, high, slack, body_after))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "alignment reserves and diagnostics are exact root-bounded layout quanta"
)]
fn quanta_pixels(value: i64) -> f64 {
    value as f64 / 1024.0
}

fn spatial_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven).map(LayoutScalar::quanta)
}

fn ceil_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::Ceil).map(LayoutScalar::quanta)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "layout quanta are integers represented exactly in binary64"
)]
fn quanta_f64(value: i64) -> f64 {
    value as f64
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "alignment quanta are bounded well below binary64 exact integer range"
)]
fn floor_alignment_quanta(value: f64) -> Result<i64, Error> {
    if !value.is_finite() || !(0.0..=9_007_199_254_740_991.0).contains(&value) {
        return Err(Error::Render(
            "Canvas alignment LP solution is not a finite nonnegative layout quantum".into(),
        ));
    }
    Ok(value.floor() as i64)
}

fn nearest_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven).map(LayoutScalar::quanta)
}
