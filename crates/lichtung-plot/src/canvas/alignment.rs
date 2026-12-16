//! Explicit geometric alignment of sibling scientific plot areas.

use super::{Canvas, CanvasScope};
use crate::coordinates::AxisRef;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::kernel::{FeedbackKind, FitKind, LayoutScalar, SpatialRounding};
use crate::layout::PanelPath;
use crate::Error;
use std::sync::Arc;

/// One explicit axis-alignment declaration on a Canvas level.
///
/// The panels are canonical direct anchors resolved on their owning Canvas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlignmentGroup {
    axis: AxisRef,
    panels: Arc<Vec<PanelPath>>,
}

impl AlignmentGroup {
    /// The primary scientific axis whose plot-area edges are aligned.
    #[must_use]
    pub const fn axis(&self) -> &AxisRef {
        &self.axis
    }

    /// The direct sibling panels participating in this declaration.
    #[must_use]
    pub fn panels(&self) -> &[PanelPath] {
        self.panels.as_slice()
    }
}

impl Canvas {
    fn resolve_alignment_panel(&self, panel: &PanelPath) -> Result<usize, Error> {
        let [step] = panel.steps() else {
            return Err(Error::Data(
                format!("Canvas alignment requires a direct panel address, got {panel:?}").into(),
            ));
        };
        self.placements.resolve_step(step)
    }

    fn validate_alignment_plot(&self, index: usize) -> Result<(), Error> {
        let Some(plot) = self.placements.plot(index) else {
            let label = self
                .placements
                .owner_label_prefixed(&PanelPath::root(), index);
            return Err(Error::Data(
                format!("Canvas alignment panel {label} is not an actual Plot").into(),
            ));
        };
        if matches!(
            plot.kind(),
            crate::plots::PlotKind::Matrix | crate::plots::PlotKind::Marginal
        ) {
            let label = self
                .placements
                .owner_label_prefixed(&PanelPath::root(), index);
            return Err(Error::Data(
                format!("Canvas alignment panel {label} does not expose one direct plot area")
                    .into(),
            ));
        }
        Ok(())
    }

    fn prepare_alignment_group<P: Into<PanelPath>>(
        &self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<AlignmentGroup, Error> {
        alignment_axis_index(&axis)?;
        let indices = crate::data::source::collect_source(panels.into_iter().map(|panel| {
            let panel = panel.into();
            let index = self.resolve_alignment_panel(&panel)?;
            self.validate_alignment_plot(index)?;
            Ok(index)
        }))?;
        if indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        let mut sorted = Vec::new();
        crate::layout::fit::reserve(
            &mut sorted,
            indices.len(),
            "Canvas alignment duplicate check",
        )?;
        sorted.extend_from_slice(&indices);
        sorted.sort_unstable();
        crate::operation::check()?;
        if let Some(duplicate) = sorted
            .windows(2)
            .find_map(|pair| (pair[0] == pair[1]).then_some(pair[0]))
        {
            let label = self
                .placements
                .owner_label_prefixed(&PanelPath::root(), duplicate);
            return Err(Error::Data(
                format!(
                    "Canvas alignment repeats panel {label} through duplicate or aliased addresses"
                )
                .into(),
            ));
        }
        let mut canonical = Vec::new();
        crate::layout::fit::reserve(&mut canonical, indices.len(), "Canvas alignment panels")?;
        for index in indices {
            crate::operation::check()?;
            canonical.push(self.placements.owner_path(index));
        }
        Ok(AlignmentGroup {
            axis,
            panels: Arc::new(canonical),
        })
    }

    /// Align both edges of the actual scientific plot areas of direct sibling Plots.
    ///
    /// Only primary `AxisRef::X` and `AxisRef::Y` are supported. The
    /// declaration only constrains geometry: it never shares scientific domains,
    /// ticks, orientations, transforms, or labels. Overlapping declarations on
    /// one axis are merged into equivalence classes during preparation.
    pub fn align<P: Into<PanelPath>>(
        mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        self.place_alignment(axis, panels)?;
        Ok(self)
    }

    /// Append an alignment declaration in place without consuming this Canvas on error.
    ///
    /// Validation and fallible preparation precede mutation. Existing clones are
    /// unchanged, and an unshared declaration store grows in place.
    pub fn place_alignment<P: Into<PanelPath>>(
        &mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<(), Error> {
        let group = self.prepare_alignment_group(axis, panels)?;
        if let Some(store) = self.alignments.as_mut() {
            if let Some(groups) = Arc::get_mut(store) {
                crate::layout::fit::reserve_growth(groups, 1, "Canvas alignment declarations")?;
                groups.push(group);
            } else {
                let capacity = store.len().checked_add(store.len().max(1)).ok_or_else(|| {
                    Error::Render("Canvas alignment declaration capacity overflowed".into())
                })?;
                let mut groups = Vec::new();
                crate::layout::fit::reserve(
                    &mut groups,
                    capacity,
                    "Canvas alignment declarations",
                )?;
                groups.extend(store.iter().cloned());
                groups.push(group);
                *store = Arc::new(groups);
            }
        } else {
            let mut groups = Vec::new();
            crate::layout::fit::reserve_growth(&mut groups, 1, "Canvas alignment declarations")?;
            groups.push(group);
            self.alignments = Some(Arc::new(groups));
        }
        Ok(())
    }

    /// Borrow the declared Canvas axis-alignment groups in declaration order.
    #[must_use]
    pub fn alignments(&self) -> &[AlignmentGroup] {
        self.alignments.as_deref().map_or(&[], Vec::as_slice)
    }

    pub(crate) fn has_alignments(&self) -> bool {
        self.alignments
            .as_ref()
            .is_some_and(|groups| !groups.is_empty())
    }

    /// Remove all declared Canvas axis-alignment groups without consuming this Canvas.
    pub fn clear_alignments_in_place(&mut self) {
        self.alignments = None;
    }

    /// Remove all declared Canvas axis-alignment groups.
    #[must_use]
    pub fn clear_alignments(mut self) -> Self {
        self.clear_alignments_in_place();
        self
    }

    /// Remove declared Canvas axis-alignment groups for a primary `axis` without
    /// consuming this Canvas on error.
    pub fn clear_alignment_in_place(&mut self, axis: &AxisRef) -> Result<(), Error> {
        alignment_axis_index(axis)?;
        let Some(store) = self.alignments.as_mut() else {
            return Ok(());
        };
        let len = store.len();
        let remove = store.iter().filter(|group| &group.axis == axis).count();
        if remove == 0 {
            return Ok(());
        }
        if remove == len {
            self.alignments = None;
            return Ok(());
        }
        if let Some(groups) = Arc::get_mut(store) {
            groups.retain(|group| &group.axis != axis);
            return Ok(());
        }
        let remaining = len - remove;
        let mut groups = Vec::new();
        crate::layout::fit::reserve(&mut groups, remaining, "Canvas alignment declarations")?;
        for group in store.iter() {
            crate::operation::check()?;
            if &group.axis != axis {
                groups.push(group.clone());
            }
        }
        *store = Arc::new(groups);
        Ok(())
    }

    /// Remove all declared Canvas axis-alignment groups for a primary `axis`.
    ///
    /// Secondary and floating axes return a data error without changing this
    /// Canvas.
    pub fn clear_alignment(mut self, axis: &AxisRef) -> Result<Self, Error> {
        self.clear_alignment_in_place(axis)?;
        Ok(self)
    }

    pub(crate) fn validate_alignments(&self) -> Result<(), Error> {
        for group in self.alignments() {
            match group.axis {
                AxisRef::X | AxisRef::Y => {}
                _ => {
                    return Err(Error::Data(
                        "Canvas alignment supports only primary x and y axes".into(),
                    ));
                }
            }
            if group.panels.len() < 2 {
                return Err(Error::Data(
                    "Canvas alignment requires at least two panels".into(),
                ));
            }
            for panel in group.panels() {
                crate::operation::check()?;
                let index = self.resolve_alignment_panel(panel)?;
                self.validate_alignment_plot(index)?;
            }
        }
        Ok(())
    }

    /// Reject a grid overwrite before commit when it would remove or replace an
    /// aligned direct plot member.
    pub(crate) fn reject_grid_overwrite_affecting_alignments(
        &self,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
    ) -> Result<(), Error> {
        if !self.has_alignments() {
            return Ok(());
        }
        let (rows, columns) = self.placements.shape();
        let (Some(row_end), Some(column_end)) =
            (row.checked_add(row_span), column.checked_add(column_span))
        else {
            return Ok(());
        };
        if row_span == 0 || column_span == 0 || row_end > rows || column_end > columns {
            return Ok(());
        }
        let grid_len = self.placements.grid_len();
        for (group_index, group) in self.alignments().iter().enumerate() {
            crate::operation::check()?;
            for panel in group.panels() {
                crate::operation::check()?;
                let index = self.resolve_alignment_panel(panel)?;
                if index >= grid_len {
                    continue;
                }
                let Some(owner) = self.placements.footprint(index) else {
                    continue;
                };
                if owner.row < row_end
                    && row < owner.row.saturating_add(owner.row_span)
                    && owner.column < column_end
                    && column < owner.column.saturating_add(owner.column_span)
                {
                    let label = self
                        .placements
                        .owner_label_prefixed(&PanelPath::root(), index);
                    return Err(Error::Data(
                        format!(
                            "cannot remove or replace aligned panel {label}: it is required by Canvas {:?} alignment group {group_index}",
                            group.axis
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one deterministic equivalence-class preparation keeps validation, union-find and canonical ordering together"
    )]
    pub(crate) fn prepared_alignment_groups(
        &self,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    ) -> Result<[Vec<Vec<usize>>; 2], Error> {
        if !self.has_alignments() {
            return Ok(Default::default());
        }
        let mut group_counts = [0usize; 2];
        for group in self.alignments() {
            crate::operation::check()?;
            let axis = alignment_axis_index(&group.axis)?;
            group_counts[axis] = group_counts[axis]
                .checked_add(1)
                .ok_or_else(|| Error::Render("Canvas alignment group count overflowed".into()))?;
        }
        let mut raw: [Vec<Vec<usize>>; 2] = Default::default();
        crate::layout::fit::reserve(&mut raw[0], group_counts[0], "Canvas x alignment groups")?;
        crate::layout::fit::reserve(&mut raw[1], group_counts[1], "Canvas y alignment groups")?;
        for group in self.alignments() {
            let axis = alignment_axis_index(&group.axis)?;
            let mut indices = Vec::new();
            crate::layout::fit::reserve(
                &mut indices,
                group.panels.len(),
                "Canvas alignment group",
            )?;
            for panel in group.panels() {
                crate::operation::check()?;
                let index = self.resolve_alignment_panel(panel)?;
                if !matches!(
                    slots.get(index).and_then(Option::as_ref),
                    Some(crate::orchestrator::root::CanvasAnchor::Plot(_))
                ) {
                    let label = self
                        .placements
                        .owner_label_prefixed(&PanelPath::root(), index);
                    return Err(Error::Data(
                        format!("Canvas alignment panel {label} is not an actual Plot").into(),
                    ));
                }
                indices.push(index);
            }
            raw[axis].push(indices);
        }
        let mut prepared: [Vec<Vec<usize>>; 2] = Default::default();
        for axis in 0..2 {
            if raw[axis].is_empty() {
                continue;
            }
            let mut total = 0usize;
            for group in &raw[axis] {
                crate::operation::check()?;
                total = total.checked_add(group.len()).ok_or_else(|| {
                    Error::Render("Canvas alignment member count overflowed".into())
                })?;
            }
            let mut unique = Vec::new();
            crate::layout::fit::reserve(&mut unique, total, "Canvas alignment members")?;
            for group in &raw[axis] {
                for &index in group {
                    crate::operation::check()?;
                    unique.push(index);
                }
            }
            unique.sort_unstable();
            unique.dedup();
            let mut parent: Vec<usize> = Vec::new();
            crate::layout::fit::reserve(&mut parent, unique.len(), "Canvas alignment equivalence")?;
            crate::operation::check()?;
            parent.extend(0..unique.len());
            for group in &raw[axis] {
                crate::operation::check()?;
                let first = group[0];
                let first_pos = unique
                    .binary_search(&first)
                    .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
                for &member in &group[1..] {
                    crate::operation::check()?;
                    let member_pos = unique
                        .binary_search(&member)
                        .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
                    let a = find_root(&mut parent, first_pos);
                    let b = find_root(&mut parent, member_pos);
                    if a != b {
                        let (low, high) = if a < b { (a, b) } else { (b, a) };
                        parent[high] = low;
                    }
                }
            }
            let mut root_counts: Vec<usize> = Vec::new();
            crate::layout::fit::reserve(
                &mut root_counts,
                unique.len(),
                "Canvas alignment class counts",
            )?;
            root_counts.resize(unique.len(), 0);
            for position in 0..unique.len() {
                crate::operation::check()?;
                let root = find_root(&mut parent, position);
                root_counts[root] = root_counts[root].checked_add(1).ok_or_else(|| {
                    Error::Render("Canvas alignment class size overflowed".into())
                })?;
            }
            let class_count = root_counts.iter().filter(|&&count| count != 0).count();
            let mut by_root: Vec<Vec<usize>> = Vec::new();
            crate::layout::fit::reserve(&mut by_root, unique.len(), "Canvas alignment classes")?;
            by_root.resize_with(unique.len(), Vec::new);
            for (root, &count) in root_counts.iter().enumerate() {
                if count != 0 {
                    crate::layout::fit::reserve(
                        &mut by_root[root],
                        count,
                        "Canvas alignment class members",
                    )?;
                }
            }
            for (position, &index) in unique.iter().enumerate() {
                crate::operation::check()?;
                let root = find_root(&mut parent, position);
                by_root[root].push(index);
            }
            let mut groups: Vec<Vec<usize>> = Vec::new();
            crate::layout::fit::reserve(&mut groups, class_count, "Canvas alignment classes")?;
            for group in by_root {
                crate::operation::check()?;
                if !group.is_empty() {
                    groups.push(group);
                }
            }
            prepared[axis] = groups;
        }
        Ok(prepared)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "alignment feedback keeps the per-axis feasible intersection, hard-limit failure and reserve publication together"
    )]
    pub(super) fn apply_alignment_feedback(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        let groups = &scope.canvas_topology().alignment_groups;
        for (axis, axis_groups) in groups.iter().enumerate() {
            if axis_groups.is_empty() {
                continue;
            }
            let horizontal = axis == 0;
            for group in axis_groups {
                crate::operation::check()?;
                let mut low = i64::MIN;
                let mut high = i64::MAX;
                let mut required_span = 1_i64;
                for &index in group {
                    crate::operation::check()?;
                    let Some(plan) = plans.get(index).copied().flatten() else {
                        let label = self
                            .placements
                            .owner_label_prefixed(&scope.prefix_path(), index);
                        return Err(Error::Render(
                            format!(
                                "Canvas {} alignment participant {label} is missing its measured Plot plan",
                                if horizontal { "x" } else { "y" }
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
                    let (area_low, area_high, slack) = pending_alignment_bounds(
                        round,
                        &owner,
                        &plan.result.layout.projection,
                        body_span,
                        horizontal,
                    )?;
                    let needed = (minimum - slack).max(1);
                    required_span = required_span.max(needed);
                    low = low.max(area_low);
                    high = high.min(area_high);
                }
                let common_span = high - low;
                if low >= high || common_span < required_span {
                    let axis_name = if horizontal { "x" } else { "y" };
                    let mut labels = Vec::new();
                    crate::layout::fit::reserve(
                        &mut labels,
                        group.len(),
                        "Canvas alignment failure labels",
                    )?;
                    for &index in group {
                        crate::operation::check()?;
                        let label = self
                            .placements
                            .owner_label_prefixed(&scope.prefix_path(), index);
                        labels.push(label);
                    }
                    let detail = if low >= high {
                        let (low_edge, high_edge) = if horizontal {
                            ("left", "right")
                        } else {
                            ("bottom", "top")
                        };
                        format!(
                            "intervals do not overlap ({low_edge} {:.3}px, {high_edge} {:.3}px)",
                            quanta_pixels(low),
                            quanta_pixels(high)
                        )
                    } else {
                        format!(
                            "common span {:.3}px is smaller than required hard minimum {:.3}px",
                            quanta_pixels(common_span),
                            quanta_pixels(required_span)
                        )
                    };
                    return Err(Error::Render(
                        format!(
                            "Canvas {axis_name}-axis plot-area alignment has no common feasible range for participating panels [{}]: {detail}",
                            labels.join(", ")
                        )
                        .into(),
                    ));
                }
                for &index in group {
                    crate::operation::check()?;
                    let plan = plans[index].expect("validated alignment plan");
                    let body = plan.panel_box;
                    let body_span = if horizontal {
                        spatial_quanta(body.x1)?
                            .checked_sub(spatial_quanta(body.x0)?)
                            .ok_or_else(|| {
                                Error::Render("Canvas x alignment body span overflowed".into())
                            })?
                    } else {
                        spatial_quanta(body.y1)?
                            .checked_sub(spatial_quanta(body.y0)?)
                            .ok_or_else(|| {
                                Error::Render("Canvas y alignment body span overflowed".into())
                            })?
                    };
                    let owner = scope.owner_address(index)?;
                    let (area_low, area_high, _) = pending_alignment_bounds(
                        round,
                        &owner,
                        &plan.result.layout.projection,
                        body_span,
                        horizontal,
                    )?;
                    let current = round.insets_quanta(&owner, FeedbackKind::SharedAlignment);
                    let mut desired = current;
                    if horizontal {
                        let left_delta = low.checked_sub(area_low).ok_or_else(|| {
                            Error::Render("Canvas x alignment delta overflowed".into())
                        })?;
                        let right_delta = area_high.checked_sub(high).ok_or_else(|| {
                            Error::Render("Canvas x alignment delta overflowed".into())
                        })?;
                        if left_delta < 0 || right_delta < 0 {
                            return Err(Error::Render(
                                "Canvas x alignment reserve would decrease".into(),
                            ));
                        }
                        desired[0] = current[0].checked_add(left_delta).ok_or_else(|| {
                            Error::Render("Canvas x alignment reserve overflowed".into())
                        })?;
                        desired[1] = current[1].checked_add(right_delta).ok_or_else(|| {
                            Error::Render("Canvas x alignment reserve overflowed".into())
                        })?;
                    } else {
                        let bottom_delta = low.checked_sub(area_low).ok_or_else(|| {
                            Error::Render("Canvas y alignment delta overflowed".into())
                        })?;
                        let top_delta = area_high.checked_sub(high).ok_or_else(|| {
                            Error::Render("Canvas y alignment delta overflowed".into())
                        })?;
                        if bottom_delta < 0 || top_delta < 0 {
                            return Err(Error::Render(
                                "Canvas y alignment reserve would decrease".into(),
                            ));
                        }
                        desired[2] = current[2].checked_add(bottom_delta).ok_or_else(|| {
                            Error::Render("Canvas y alignment reserve overflowed".into())
                        })?;
                        desired[3] = current[3].checked_add(top_delta).ok_or_else(|| {
                            Error::Render("Canvas y alignment reserve overflowed".into())
                        })?;
                    }
                    if desired != current {
                        let values = desired.map(quanta_pixels);
                        if let Some(request) = round.request_insets(
                            &owner,
                            &owner,
                            FeedbackKind::SharedAlignment,
                            values,
                        )? {
                            round.miss(
                                &owner,
                                FitKind::TrackOrResidual,
                                &[Some(request)],
                                "aligned plot area requires a panel alignment reserve",
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn pending_alignment_bounds(
    round: &crate::layout::kernel::FeedbackRound,
    owner: &crate::layout::ComponentAddress,
    projection: &crate::layout::Projection,
    body_span: i64,
    horizontal: bool,
) -> Result<(i64, i64, i64), Error> {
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
    Ok((low, high, slack))
}

fn alignment_axis_index(axis: &AxisRef) -> Result<usize, Error> {
    match axis {
        AxisRef::X => Ok(0),
        AxisRef::Y => Ok(1),
        _ => Err(Error::Data(
            "Canvas alignment supports only primary x and y axes".into(),
        )),
    }
}

fn find_root(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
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
