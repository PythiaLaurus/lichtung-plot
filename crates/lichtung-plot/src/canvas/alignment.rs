//! Explicit geometric alignment of sibling scientific plot areas.

use super::{Canvas, CanvasScope};
use crate::coordinates::AxisRef;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::kernel::{FeedbackKind, FitKind, LayoutScalar, SpatialRounding};
use crate::layout::{PanelPath, PanelStep};
use crate::Error;

/// One explicit axis-alignment declaration on a Canvas level.
///
/// The panels are canonical direct anchors resolved on their owning Canvas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlignmentGroup {
    axis: AxisRef,
    panels: Vec<PanelPath>,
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
        &self.panels
    }
}

impl Canvas {
    fn resolve_alignment_panel(&self, panel: &PanelPath) -> Result<usize, Error> {
        match panel.steps() {
            [PanelStep::Cell(row, column)] => self.placements.anchor_index(*row, *column),
            [step] => self.placements.resolve_step(step),
            _ => Err(Error::Data(
                format!("Canvas alignment requires a direct panel address, got {panel:?}").into(),
            )),
        }
    }

    fn validate_alignment_plot(&self, index: usize) -> Result<(), Error> {
        let label = self
            .placements
            .owner_label_prefixed(&PanelPath::root(), index);
        let Some(plot) = self.placements.plot(index) else {
            return Err(Error::Data(
                format!("Canvas alignment panel {label} is not an actual Plot").into(),
            ));
        };
        if matches!(
            plot.kind(),
            crate::plots::PlotKind::Matrix | crate::plots::PlotKind::Marginal
        ) {
            return Err(Error::Data(
                format!("Canvas alignment panel {label} does not expose one direct plot area")
                    .into(),
            ));
        }
        Ok(())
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
        match axis {
            AxisRef::X | AxisRef::Y => {}
            _ => {
                return Err(Error::Data(
                    "Canvas alignment supports only primary x and y axes".into(),
                ));
            }
        }
        let mut indices = Vec::new();
        for panel in panels {
            let panel = panel.into();
            let index = self.resolve_alignment_panel(&panel)?;
            if indices.contains(&index) {
                let label = self
                    .placements
                    .owner_label_prefixed(&PanelPath::root(), index);
                return Err(Error::Data(
                    format!(
                        "Canvas alignment repeats panel {label} through duplicate or aliased addresses"
                    )
                    .into(),
                ));
            }
            self.validate_alignment_plot(index)?;
            crate::data::source::reserve_source(&mut indices, 1)?;
            indices.push(index);
        }
        if indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        let mut canonical = Vec::new();
        crate::layout::fit::reserve(&mut canonical, indices.len(), "Canvas alignment panels")?;
        for index in indices {
            canonical.push(self.placements.owner_path(index));
        }
        crate::data::source::reserve_source(&mut self.alignments, 1)?;
        self.alignments.push(AlignmentGroup {
            axis,
            panels: canonical,
        });
        Ok(self)
    }

    /// Borrow the declared Canvas axis-alignment groups in declaration order.
    #[must_use]
    pub fn alignments(&self) -> &[AlignmentGroup] {
        &self.alignments
    }

    /// Remove all declared Canvas axis-alignment groups.
    #[must_use]
    pub fn clear_alignments(mut self) -> Self {
        self.alignments.clear();
        self
    }

    /// Remove all declared Canvas axis-alignment groups for `axis`.
    #[must_use]
    pub fn clear_alignment(mut self, axis: &AxisRef) -> Self {
        self.alignments.retain(|group| &group.axis != axis);
        self
    }

    pub(crate) fn validate_alignments(&self) -> Result<(), Error> {
        for group in &self.alignments {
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
            let mut indices: Vec<usize> = Vec::new();
            for panel in &group.panels {
                let index = self.resolve_alignment_panel(panel)?;
                if indices.contains(&index) {
                    let label = self
                        .placements
                        .owner_label_prefixed(&PanelPath::root(), index);
                    return Err(Error::Data(
                        format!(
                            "Canvas alignment repeats panel {label} through duplicate or aliased addresses"
                        )
                        .into(),
                    ));
                }
                self.validate_alignment_plot(index)?;
                indices.push(index);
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
        if self.alignments.is_empty() {
            return Ok(Default::default());
        }
        let mut raw: [Vec<Vec<usize>>; 2] = Default::default();
        for group in &self.alignments {
            let axis = match group.axis {
                AxisRef::X => 0,
                AxisRef::Y => 1,
                _ => {
                    return Err(Error::Data(
                        "Canvas alignment supports only primary x and y axes".into(),
                    ));
                }
            };
            let mut indices = Vec::new();
            crate::layout::fit::reserve(
                &mut indices,
                group.panels.len(),
                "Canvas alignment group",
            )?;
            for panel in &group.panels {
                let index = self.resolve_alignment_panel(panel)?;
                match slots.get(index).and_then(Option::as_ref) {
                    Some(crate::orchestrator::root::CanvasAnchor::Plot(_)) => {}
                    _ => {
                        return Err(Error::Data(
                            format!(
                                "Canvas alignment panel {} is not an actual Plot",
                                self.placements
                                    .owner_label_prefixed(&PanelPath::root(), index)
                            )
                            .into(),
                        ));
                    }
                }
                crate::data::source::reserve_source(&mut indices, 1)?;
                indices.push(index);
            }
            raw[axis].push(indices);
        }
        let mut prepared: [Vec<Vec<usize>>; 2] = Default::default();
        for axis in 0..2 {
            if raw[axis].is_empty() {
                continue;
            }
            let mut unique = Vec::new();
            for group in &raw[axis] {
                for &index in group {
                    if !unique.contains(&index) {
                        crate::layout::fit::reserve(&mut unique, 1, "Canvas alignment members")?;
                        unique.push(index);
                    }
                }
            }
            unique.sort_unstable();
            let mut parent: Vec<usize> = Vec::new();
            crate::layout::fit::reserve(&mut parent, unique.len(), "Canvas alignment equivalence")?;
            parent.extend(0..unique.len());
            for group in &raw[axis] {
                let first = group[0];
                let first_pos = unique
                    .binary_search(&first)
                    .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
                for &member in &group[1..] {
                    let member_pos = unique
                        .binary_search(&member)
                        .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
                    let a = find_root(&mut parent, first_pos);
                    let b = find_root(&mut parent, member_pos);
                    if a != b {
                        parent[b] = a;
                    }
                }
            }
            let mut by_root: Vec<Vec<usize>> = Vec::new();
            crate::layout::fit::reserve(&mut by_root, unique.len(), "Canvas alignment classes")?;
            by_root.resize_with(unique.len(), Vec::new);
            for (position, &index) in unique.iter().enumerate() {
                let root = find_root(&mut parent, position);
                crate::layout::fit::reserve(
                    &mut by_root[root],
                    1,
                    "Canvas alignment class members",
                )?;
                by_root[root].push(index);
            }
            let mut groups: Vec<Vec<usize>> = Vec::new();
            for group in by_root {
                if group.is_empty() {
                    continue;
                }
                crate::layout::fit::reserve(&mut groups, 1, "Canvas alignment classes")?;
                groups.push(group);
            }
            for group in &mut groups {
                group.sort_unstable();
            }
            groups.sort_by_key(|group| group[0]);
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
                    let area = plan.result.layout.projection.panel_box();
                    let body = plan.panel_box;
                    let (area_low, area_high, body_start, body_end, minimum) = if horizontal {
                        (
                            spatial_quanta(area.x0)?,
                            spatial_quanta(area.x1)?,
                            spatial_quanta(body.x0)?,
                            spatial_quanta(body.x1)?,
                            ceil_quanta(plan.minimum_body.0)?,
                        )
                    } else {
                        (
                            spatial_quanta(area.y0)?,
                            spatial_quanta(area.y1)?,
                            spatial_quanta(body.y0)?,
                            spatial_quanta(body.y1)?,
                            ceil_quanta(plan.minimum_body.1)?,
                        )
                    };
                    let owner = scope.owner_address(index)?;
                    let area_span = area_high - area_low;
                    let slack = (body_end - body_start - area_span).max(0);
                    let (area_low, area_high) =
                        pending_alignment_area(round, &owner, area_low, area_high, horizontal)?;
                    let needed = (minimum - slack).max(1);
                    required_span = required_span.max(needed);
                    low = low.max(area_low);
                    high = high.min(area_high);
                }
                let common_span = high - low;
                if low >= high || common_span < required_span {
                    let axis_name = if horizontal { "x" } else { "y" };
                    let mut labels = Vec::new();
                    for &index in group {
                        let label = self
                            .placements
                            .owner_label_prefixed(&scope.prefix_path(), index);
                        crate::layout::fit::reserve(
                            &mut labels,
                            1,
                            "Canvas alignment failure labels",
                        )?;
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
                    let area = plan.result.layout.projection.panel_box();
                    let (area_low, area_high) = if horizontal {
                        (spatial_quanta(area.x0)?, spatial_quanta(area.x1)?)
                    } else {
                        (spatial_quanta(area.y0)?, spatial_quanta(area.y1)?)
                    };
                    let owner = scope.owner_address(index)?;
                    let (area_low, area_high) =
                        pending_alignment_area(round, &owner, area_low, area_high, horizontal)?;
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

fn pending_alignment_area(
    round: &crate::layout::kernel::FeedbackRound,
    owner: &crate::layout::ComponentAddress,
    area_low: i64,
    area_high: i64,
    horizontal: bool,
) -> Result<(i64, i64), Error> {
    let (low_side, high_side) = if horizontal { (0, 1) } else { (2, 3) };
    let current_axis = round.assigned_axis_gutters_quanta(owner);
    let next_axis = round.next_axis_gutters_quanta(owner);
    let current_ink = round.insets_quanta(owner, FeedbackKind::OwnedInk);
    let next_ink = round.next_insets_quanta(owner, FeedbackKind::OwnedInk);
    let low_delta = next_axis[low_side]
        .checked_sub(current_axis[low_side])
        .and_then(|value| {
            next_ink[low_side]
                .checked_sub(current_ink[low_side])
                .and_then(|ink| value.checked_add(ink))
        })
        .ok_or_else(|| Error::Render("Canvas alignment pending gutter overflowed".into()))?;
    let high_delta = next_axis[high_side]
        .checked_sub(current_axis[high_side])
        .and_then(|value| {
            next_ink[high_side]
                .checked_sub(current_ink[high_side])
                .and_then(|ink| value.checked_add(ink))
        })
        .ok_or_else(|| Error::Render("Canvas alignment pending gutter overflowed".into()))?;
    let low = area_low
        .checked_add(low_delta)
        .ok_or_else(|| Error::Render("Canvas alignment pending edge overflowed".into()))?;
    let high = area_high
        .checked_sub(high_delta)
        .ok_or_else(|| Error::Render("Canvas alignment pending edge overflowed".into()))?;
    Ok((low, high))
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
