//! Explicit geometric alignment of sibling scientific plot areas.

use super::{Canvas, CanvasScope};
use crate::coordinates::AxisRef;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::kernel::{FeedbackKind, FeedbackRound, FitKind, LayoutScalar, SpatialRounding};
use crate::layout::PanelPath;
use crate::Error;
use std::sync::Arc;

/// Which physical edges or midpoint of the actual plot area take part in an alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlignmentEdges {
    /// Align both the CSS left/right edges for X or the CSS top/bottom edges for Y.
    #[default]
    Both,
    /// Align the CSS left edge for X or the CSS top edge for Y, independent of reversed axes.
    Start,
    /// Align the CSS right edge for X or the CSS bottom edge for Y, independent of reversed axes.
    End,
    /// Align the physical midpoint of the actual plot area.
    Center,
}

impl AlignmentEdges {
    const fn direction(self, horizontal: bool) -> &'static str {
        match self {
            Self::Both => {
                if horizontal {
                    "both edges (CSS left/right)"
                } else {
                    "both edges (CSS top/bottom)"
                }
            }
            Self::Start => {
                if horizontal {
                    "start edge (CSS left)"
                } else {
                    "start edge (CSS top)"
                }
            }
            Self::End => {
                if horizontal {
                    "end edge (CSS right)"
                } else {
                    "end edge (CSS bottom)"
                }
            }
            Self::Center => {
                if horizontal {
                    "center (CSS left/right)"
                } else {
                    "center (CSS top/bottom)"
                }
            }
        }
    }
}

/// Options for one explicit Canvas plot-area alignment declaration.
///
/// The actual plot area is the only alignment target currently exposed;
/// allocation boxes and text baselines are not implied by these options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AlignmentOptions {
    edges: AlignmentEdges,
}

impl AlignmentOptions {
    /// Default both-edge plot-area alignment.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            edges: AlignmentEdges::Both,
        }
    }

    /// Select the participating physical plot-area edges or center.
    #[must_use]
    pub const fn edges(edges: AlignmentEdges) -> Self {
        Self { edges }
    }

    /// Align both edges of each actual plot area.
    #[must_use]
    pub const fn both() -> Self {
        Self::edges(AlignmentEdges::Both)
    }

    /// Align the CSS left (X) or CSS top (Y) plot-area edge.
    #[must_use]
    pub const fn start() -> Self {
        Self::edges(AlignmentEdges::Start)
    }

    /// Align the CSS right (X) or CSS bottom (Y) plot-area edge.
    #[must_use]
    pub const fn end() -> Self {
        Self::edges(AlignmentEdges::End)
    }

    /// Align the physical midpoint of each actual plot area.
    #[must_use]
    pub const fn center() -> Self {
        Self::edges(AlignmentEdges::Center)
    }

    /// Selected edge or center mode.
    #[must_use]
    pub const fn get_edges(&self) -> AlignmentEdges {
        self.edges
    }
}

/// One explicit axis-alignment declaration on a Canvas level.
///
/// The panels are canonical direct anchors resolved on their owning Canvas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlignmentGroup {
    axis: AxisRef,
    options: AlignmentOptions,
    panels: Arc<Vec<PanelPath>>,
}

impl AlignmentGroup {
    /// The primary scientific axis whose plot-area geometry is aligned.
    #[must_use]
    pub const fn axis(&self) -> &AxisRef {
        &self.axis
    }

    /// The readback options of this alignment declaration.
    #[must_use]
    pub const fn options(&self) -> AlignmentOptions {
        self.options
    }

    /// The readback physical edges or center of this alignment declaration.
    #[must_use]
    pub const fn edges(&self) -> AlignmentEdges {
        self.options.edges
    }

    /// The direct sibling panels participating in this declaration.
    #[must_use]
    pub fn panels(&self) -> &[PanelPath] {
        self.panels.as_slice()
    }
}

#[derive(Default)]
pub(crate) struct PreparedAlignment {
    axes: [PreparedAlignmentAxis; 2],
}

impl PreparedAlignment {
    pub(crate) fn is_empty(&self) -> bool {
        self.axes.iter().all(PreparedAlignmentAxis::is_empty)
    }
}

enum PreparedAlignmentAxis {
    Both(Vec<Vec<usize>>),
    Constraints(PreparedAlignmentConstraints),
}

impl Default for PreparedAlignmentAxis {
    fn default() -> Self {
        Self::Both(Vec::new())
    }
}

impl PreparedAlignmentAxis {
    fn is_empty(&self) -> bool {
        match self {
            Self::Both(groups) => groups.is_empty(),
            Self::Constraints(constraints) => constraints.panels.is_empty(),
        }
    }
}

struct PreparedAlignmentConstraints {
    panels: Vec<PreparedAlignmentPanel>,
    left_classes: Vec<Vec<usize>>,
    right_classes: Vec<Vec<usize>>,
    center_classes: Vec<PreparedCenterClass>,
    left_shared: Vec<bool>,
    right_shared: Vec<bool>,
}

struct PreparedAlignmentPanel {
    index: usize,
    left: usize,
    right: usize,
    center: Option<usize>,
}

struct PreparedCenterClass {
    members: Vec<usize>,
    components: Vec<PreparedCenterComponent>,
    affected: Vec<usize>,
}

struct PreparedCenterComponent {
    left_classes: Vec<usize>,
    right_classes: Vec<usize>,
}

struct DeclaredAlignmentBinding {
    edges: AlignmentEdges,
    indices: Vec<usize>,
}

struct AlignmentClassCollection {
    members: Vec<Vec<usize>>,
    of_position: Vec<Option<usize>>,
}

#[derive(Clone, Copy)]
struct AlignmentMemberMetrics {
    low: i64,
    high: i64,
    required: i64,
    body_after: i64,
    minimum: i64,
}

#[derive(Clone, Copy)]
struct CenterComponentBinding {
    y_floor: i64,
    left_floor: i64,
    fixed_left: Option<i64>,
    fixed_y: Option<i64>,
}

#[derive(Clone, Copy)]
struct AffineTerm {
    slope: i8,
    intercept: i64,
}

#[derive(Clone, Copy)]
struct AffineForm {
    terms: [AffineTerm; 2],
    len: usize,
}

impl AffineForm {
    const fn single(slope: i8, intercept: i64) -> Self {
        Self {
            terms: [
                AffineTerm { slope, intercept },
                AffineTerm {
                    slope: 0,
                    intercept: 0,
                },
            ],
            len: 1,
        }
    }

    const fn constant(value: i64) -> Self {
        Self {
            terms: [
                AffineTerm {
                    slope: 0,
                    intercept: value,
                },
                AffineTerm {
                    slope: 0,
                    intercept: 0,
                },
            ],
            len: 1,
        }
    }

    const fn two(first: (i8, i64), second: (i8, i64)) -> Self {
        Self {
            terms: [
                AffineTerm {
                    slope: first.0,
                    intercept: first.1,
                },
                AffineTerm {
                    slope: second.0,
                    intercept: second.1,
                },
            ],
            len: 2,
        }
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
        options: AlignmentOptions,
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
            options,
            panels: Arc::new(canonical),
        })
    }

    /// Align both physical edges of the actual scientific plot areas of direct sibling Plots.
    ///
    /// This is equivalent to `align_with(axis, panels, AlignmentOptions::both())`.
    pub fn align<P: Into<PanelPath>>(
        mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        self.place_alignment(axis, panels)?;
        Ok(self)
    }

    /// Align the selected physical plot-area edges or center of direct sibling Plots.
    ///
    /// Only primary `AxisRef::X` and `AxisRef::Y` are supported. `Start`
    /// means the CSS left edge for X and the CSS top edge for Y; `End` means
    /// CSS right/bottom. These directions never follow a reversed scientific
    /// axis. The declaration only constrains geometry: it never shares
    /// scientific domains, ticks, orientations, transforms, or labels.
    /// Overlapping declarations on one axis apply simultaneously during
    /// preparation.
    pub fn align_with<P: Into<PanelPath>>(
        mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
        options: AlignmentOptions,
    ) -> Result<Self, Error> {
        self.place_alignment_with(axis, panels, options)?;
        Ok(self)
    }

    /// Append a both-edge alignment declaration in place without consuming this
    /// Canvas on error.
    ///
    /// Validation and fallible preparation precede mutation. Existing clones are
    /// unchanged, and an unshared declaration store grows in place.
    pub fn place_alignment<P: Into<PanelPath>>(
        &mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<(), Error> {
        self.place_alignment_with(axis, panels, AlignmentOptions::both())
    }

    /// Append an alignment declaration with explicit physical options in place
    /// without consuming this Canvas on error.
    pub fn place_alignment_with<P: Into<PanelPath>>(
        &mut self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
        options: AlignmentOptions,
    ) -> Result<(), Error> {
        let group = self.prepare_alignment_group(axis, panels, options)?;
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

    /// Borrow the declared Canvas alignment groups in declaration order.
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

    pub(crate) fn prepared_alignment_groups(
        &self,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    ) -> Result<PreparedAlignment, Error> {
        if !self.has_alignments() {
            return Ok(PreparedAlignment::default());
        }
        let mut group_counts = [0usize; 2];
        for group in self.alignments() {
            crate::operation::check()?;
            let axis = alignment_axis_index(&group.axis)?;
            group_counts[axis] = group_counts[axis]
                .checked_add(1)
                .ok_or_else(|| Error::Render("Canvas alignment group count overflowed".into()))?;
        }
        let mut raw: [Vec<DeclaredAlignmentBinding>; 2] = Default::default();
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
            raw[axis].push(DeclaredAlignmentBinding {
                edges: group.options.edges,
                indices,
            });
        }
        let mut prepared = PreparedAlignment::default();
        for (axis, groups) in raw.iter().enumerate() {
            if groups.is_empty() {
                continue;
            }
            prepared.axes[axis] = prepare_alignment_axis(groups, axis == 0)?;
        }
        Ok(prepared)
    }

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
            body_after,
            minimum,
        })
    }

    pub(super) fn apply_alignment_feedback(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &mut FeedbackRound,
    ) -> Result<(), Error> {
        let prepared = &scope.canvas_topology().alignment_groups;
        for (axis, axis_groups) in prepared.axes.iter().enumerate() {
            match axis_groups {
                PreparedAlignmentAxis::Both(groups) => {
                    self.apply_both_alignment_groups(scope, plans, round, axis == 0, groups)?;
                }
                PreparedAlignmentAxis::Constraints(constraints) => {
                    self.apply_constrained_alignments(scope, plans, round, axis == 0, constraints)?;
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "interval equivalence-class feedback keeps validation, feasibility and reserve publication together"
    )]
    fn apply_both_alignment_groups(
        &self,
        scope: CanvasScope<'_, '_>,
        plans: &[Option<&MeasuredPlotPlan>],
        round: &mut FeedbackRound,
        horizontal: bool,
        axis_groups: &[Vec<usize>],
    ) -> Result<(), Error> {
        for group in axis_groups {
            crate::operation::check()?;
            let mut low = i64::MIN;
            let mut high = i64::MAX;
            let mut required_span = 1_i64;
            for &index in group {
                crate::operation::check()?;
                let metrics =
                    self.alignment_member_metrics(scope, plans, round, horizontal, index)?;
                required_span = required_span.max(metrics.required);
                low = low.max(metrics.low);
                high = high.min(metrics.high);
            }
            let common_span = high
                .checked_sub(low)
                .ok_or_else(|| Error::Render("Canvas alignment common span overflowed".into()))?;
            if low >= high || common_span < required_span {
                let axis_name = if horizontal { "x" } else { "y" };
                let direction = AlignmentEdges::Both.direction(horizontal);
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
                        "Canvas {axis_name}-axis CSS {direction} plot-area alignment has no common feasible range for participating panels [{}]: {detail}",
                        labels.join(", ")
                    )
                    .into(),
                ));
            }
            for &index in group {
                crate::operation::check()?;
                let metrics =
                    self.alignment_member_metrics(scope, plans, round, horizontal, index)?;
                let owner = scope.owner_address(index)?;
                let current = round.insets_quanta(&owner, FeedbackKind::SharedAlignment);
                let mut desired = current;
                if horizontal {
                    let left_delta = low.checked_sub(metrics.low).ok_or_else(|| {
                        Error::Render("Canvas x alignment delta overflowed".into())
                    })?;
                    let right_delta = metrics.high.checked_sub(high).ok_or_else(|| {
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
                    let bottom_delta = low.checked_sub(metrics.low).ok_or_else(|| {
                        Error::Render("Canvas y alignment delta overflowed".into())
                    })?;
                    let top_delta = metrics.high.checked_sub(high).ok_or_else(|| {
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
                Self::publish_alignment_reserve(round, &owner, current, desired)?;
            }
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
        horizontal: bool,
        constraints: &PreparedAlignmentConstraints,
    ) -> Result<(), Error> {
        let count = constraints.panels.len();
        if count == 0 {
            return Ok(());
        }
        let mut metrics = Vec::new();
        crate::layout::fit::reserve(&mut metrics, count, "Canvas alignment member metrics")?;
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
        let left_count = constraints.left_classes.len();
        let right_count = constraints.right_classes.len();
        let mut left_values = Vec::new();
        crate::layout::fit::reserve(&mut left_values, left_count, "Canvas alignment left bounds")?;
        left_values.resize(left_count, i64::MIN);
        let mut right_values = Vec::new();
        crate::layout::fit::reserve(
            &mut right_values,
            right_count,
            "Canvas alignment right bounds",
        )?;
        right_values.resize(right_count, i64::MAX);
        for (position, panel) in constraints.panels.iter().enumerate() {
            crate::operation::check()?;
            let member = &metrics[position];
            left_values[panel.left] = left_values[panel.left].max(member.low);
            right_values[panel.right] = right_values[panel.right].min(member.high);
        }
        self.check_constrained_alignment_widths(
            scope,
            horizontal,
            constraints,
            &metrics,
            &left_values,
            &right_values,
            false,
        )?;
        if !constraints.center_classes.is_empty() {
            self.solve_center_alignment_classes(
                scope,
                horizontal,
                constraints,
                &metrics,
                &mut left_values,
                &mut right_values,
            )?;
            self.check_constrained_alignment_widths(
                scope,
                horizontal,
                constraints,
                &metrics,
                &left_values,
                &right_values,
                true,
            )?;
        }
        let center_involved = !constraints.center_classes.is_empty();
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
                let final_left = left_values[panel.left];
                let final_right = right_values[panel.right];
                let left_delta = final_left
                    .checked_sub(member.low)
                    .filter(|&delta| delta >= 0)
                    .ok_or_else(|| {
                        Error::Render("Canvas constrained alignment left delta underflowed".into())
                    })?;
                let right_delta = member
                    .high
                    .checked_sub(final_right)
                    .filter(|&delta| delta >= 0)
                    .ok_or_else(|| {
                        Error::Render("Canvas constrained alignment right delta underflowed".into())
                    })?;
                (left_delta, right_delta)
            };
            if left_delta == 0 && right_delta == 0 {
                continue;
            }
            let final_body = member
                .body_after
                .checked_sub(left_delta)
                .and_then(|value| value.checked_sub(right_delta))
                .ok_or_else(|| {
                    Error::Render("Canvas constrained alignment body span overflowed".into())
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
                desired[0] = current[0]
                    .checked_add(left_delta)
                    .ok_or_else(|| Error::Render("Canvas x alignment reserve overflowed".into()))?;
                desired[1] = current[1]
                    .checked_add(right_delta)
                    .ok_or_else(|| Error::Render("Canvas x alignment reserve overflowed".into()))?;
            } else {
                desired[2] = current[2]
                    .checked_add(left_delta)
                    .ok_or_else(|| Error::Render("Canvas y alignment reserve overflowed".into()))?;
                desired[3] = current[3]
                    .checked_add(right_delta)
                    .ok_or_else(|| Error::Render("Canvas y alignment reserve overflowed".into()))?;
            }
            Self::publish_alignment_reserve(round, &owner, current, desired)?;
        }
        Ok(())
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
        let mut involved = Vec::new();
        crate::layout::fit::reserve(
            &mut involved,
            left_members
                .len()
                .saturating_add(right_members.len())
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
        if center_involved {
            if let Some(center) = panel.center {
                for &member in &constraints.center_classes[center].members {
                    crate::operation::check()?;
                    involved.push(constraints.panels[member].index);
                }
            }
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
        let direction = if center_involved {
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
                "Canvas {axis_name}-axis CSS {direction} plot-area alignment has no feasible hard minimum for participating panels [{}]: available span {:.3}px is smaller than required {:.3}px",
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
        center: &PreparedCenterClass,
        conflict_panel: Option<usize>,
        detail: &str,
    ) -> Result<Error, Error> {
        let mut involved = Vec::new();
        crate::layout::fit::reserve(
            &mut involved,
            center.members.len().saturating_add(8),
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
        let direction = AlignmentEdges::Center.direction(horizontal);
        Ok(Error::Render(
            format!(
                "Canvas {axis_name}-axis CSS {direction} plot-area alignment has no feasible hard minimum for participating panels [{}]: {detail}",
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
        let mut labels = Vec::new();
        crate::layout::fit::reserve(
            &mut labels,
            indices.len(),
            "Canvas alignment failure labels",
        )?;
        for &index in indices {
            crate::operation::check()?;
            labels.push(
                self.placements
                    .owner_label_prefixed(&scope.prefix_path(), index),
            );
        }
        Ok(labels)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "closed-form center constraints evaluate every affected hard-minimum width and publish deterministic final endpoint values"
    )]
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
        let mut node_component = Vec::new();
        crate::layout::fit::reserve(
            &mut node_component,
            total_vars,
            "Canvas center alignment component lookup",
        )?;
        node_component.resize(total_vars, usize::MAX);
        for center in &constraints.center_classes {
            crate::operation::check()?;
            for (component_id, component) in center.components.iter().enumerate() {
                for &left_class in &component.left_classes {
                    node_component[left_class] = component_id;
                }
                for &right_class in &component.right_classes {
                    crate::operation::check()?;
                    node_component[left_count + right_class] = component_id;
                }
            }
            let mut bindings = Vec::new();
            crate::layout::fit::reserve(
                &mut bindings,
                center.components.len(),
                "Canvas center alignment component bindings",
            )?;
            for component in &center.components {
                let mut y_floor = i64::MIN;
                let mut left_floor = i64::MIN;
                let mut fixed_y: Option<i64> = None;
                let mut fixed_left: Option<i64> = None;
                for &right_class in &component.right_classes {
                    crate::operation::check()?;
                    let value = right_values[right_class];
                    let y = value.checked_neg().ok_or_else(|| {
                        Error::Render("Canvas center alignment right bound overflowed".into())
                    })?;
                    y_floor = y_floor.max(y);
                    if constraints.right_shared[right_class] {
                        match fixed_y {
                            Some(existing) if existing != y => {
                                return Err(self.center_alignment_error(
                                    scope,
                                    horizontal,
                                    constraints,
                                    center,
                                    None,
                                    "shared CSS edge constraints require different fixed right/bottom edges",
                                )?);
                            }
                            _ => fixed_y = Some(y),
                        }
                    }
                }
                for &left_class in &component.left_classes {
                    crate::operation::check()?;
                    let value = left_values[left_class];
                    left_floor = left_floor.max(value);
                    if constraints.left_shared[left_class] {
                        match fixed_left {
                            Some(existing) if existing != value => {
                                return Err(self.center_alignment_error(
                                    scope,
                                    horizontal,
                                    constraints,
                                    center,
                                    None,
                                    "shared CSS edge constraints require different fixed left/top edges",
                                )?);
                            }
                            _ => fixed_left = Some(value),
                        }
                    }
                }
                bindings.push(CenterComponentBinding {
                    y_floor,
                    left_floor,
                    fixed_left,
                    fixed_y,
                });
            }
            let mut low: Option<i64> = None;
            let mut high: Option<i64> = None;
            let mut lower_panel: Option<usize> = None;
            let mut upper_panel: Option<usize> = None;
            for binding in &bindings {
                match (binding.fixed_left, binding.fixed_y) {
                    (None, None) => {}
                    (Some(left), None) => {
                        if left < binding.left_floor {
                            return Err(self.center_alignment_error(
                                scope,
                                horizontal,
                                constraints,
                                center,
                                None,
                                "fixed CSS left/top edge is below the participating panel hard minimum",
                            )?);
                        }
                        let bound = left.checked_sub(binding.y_floor).ok_or_else(|| {
                            Error::Render("Canvas center alignment bound overflowed".into())
                        })?;
                        tighten_alignment_high(&mut high, bound);
                    }
                    (None, Some(y)) => {
                        if y < binding.y_floor {
                            return Err(self.center_alignment_error(
                                scope,
                                horizontal,
                                constraints,
                                center,
                                None,
                                "fixed CSS right/bottom edge is below the participating panel hard minimum",
                            )?);
                        }
                        let bound = binding.left_floor.checked_sub(y).ok_or_else(|| {
                            Error::Render("Canvas center alignment bound overflowed".into())
                        })?;
                        tighten_alignment_low(&mut low, bound);
                    }
                    (Some(left), Some(y)) => {
                        if left < binding.left_floor || y < binding.y_floor {
                            return Err(self.center_alignment_error(
                                scope,
                                horizontal,
                                constraints,
                                center,
                                None,
                                "fixed CSS edges are below the participating panel hard minimum",
                            )?);
                        }
                        let pinned = left.checked_sub(y).ok_or_else(|| {
                            Error::Render("Canvas center alignment pin overflowed".into())
                        })?;
                        tighten_alignment_low(&mut low, pinned);
                        tighten_alignment_high(&mut high, pinned);
                    }
                }
            }
            for &position in &center.affected {
                crate::operation::check()?;
                let panel = &constraints.panels[position];
                let member = &metrics[position];
                let left_form = {
                    let component_id = node_component[panel.left];
                    if component_id == usize::MAX {
                        AffineForm::constant(left_values[panel.left])
                    } else {
                        let binding = &bindings[component_id];
                        match (binding.fixed_left, binding.fixed_y) {
                            (None, None) => {
                                AffineForm::two((1, binding.y_floor), (0, binding.left_floor))
                            }
                            (Some(left), None | Some(_)) => AffineForm::constant(left),
                            (None, Some(y)) => AffineForm::single(1, y),
                        }
                    }
                };
                let right_form = {
                    let component_id = node_component[left_count + panel.right];
                    if component_id == usize::MAX {
                        let y = right_values[panel.right].checked_neg().ok_or_else(|| {
                            Error::Render("Canvas center alignment right bound overflowed".into())
                        })?;
                        AffineForm::constant(y)
                    } else {
                        let binding = &bindings[component_id];
                        match (binding.fixed_left, binding.fixed_y) {
                            (None, None) => {
                                AffineForm::two((0, binding.y_floor), (-1, binding.left_floor))
                            }
                            (Some(left), None) => AffineForm::single(-1, left),
                            (None | Some(_), Some(y)) => AffineForm::constant(y),
                        }
                    }
                };
                let width_limit = member.required.checked_neg().ok_or_else(|| {
                    Error::Render("Canvas center alignment width limit overflowed".into())
                })?;
                let left_slice = &left_form.terms[..left_form.len];
                let right_slice = &right_form.terms[..right_form.len];
                for left_term in left_slice {
                    for right_term in right_slice {
                        let total_slope = i32::from(left_term.slope) + i32::from(right_term.slope);
                        let intercept = left_term
                            .intercept
                            .checked_add(right_term.intercept)
                            .ok_or_else(|| {
                                Error::Render(
                                    "Canvas center alignment width term overflowed".into(),
                                )
                            })?;
                        match total_slope {
                            0 => {
                                if intercept > width_limit {
                                    return Err(self.center_alignment_error(
                                        scope,
                                        horizontal,
                                        constraints,
                                        center,
                                        Some(position),
                                        "required plot-area width conflicts with the hard minimum",
                                    )?);
                                }
                            }
                            positive if positive > 0 => {
                                let numerator =
                                    width_limit.checked_sub(intercept).ok_or_else(|| {
                                        Error::Render(
                                            "Canvas center alignment upper bound overflowed".into(),
                                        )
                                    })?;
                                let bound = numerator.div_euclid(i64::from(positive));
                                let previous = high;
                                tighten_alignment_high(&mut high, bound);
                                if previous.is_none_or(|value| bound < value) {
                                    upper_panel = Some(position);
                                }
                            }
                            negative => {
                                let divisor = i64::from(-negative);
                                let numerator =
                                    intercept.checked_sub(width_limit).ok_or_else(|| {
                                        Error::Render(
                                            "Canvas center alignment lower bound overflowed".into(),
                                        )
                                    })?;
                                let bound = signed_ceil_div(numerator, divisor);
                                let previous = low;
                                tighten_alignment_low(&mut low, bound);
                                if previous.is_none_or(|value| bound > value) {
                                    lower_panel = Some(position);
                                }
                            }
                        }
                    }
                }
            }
            let (Some(low_bound), Some(high_bound)) = (low, high) else {
                return Err(self.center_alignment_error(
                    scope,
                    horizontal,
                    constraints,
                    center,
                    None,
                    "center alignment produced no bounded feasible range",
                )?);
            };
            if low_bound > high_bound {
                return Err(self.center_alignment_error(
                    scope,
                    horizontal,
                    constraints,
                    center,
                    lower_panel.or(upper_panel),
                    "center alignment has no common feasible range",
                )?);
            }
            let mut min_center = i64::MAX;
            let mut max_center = i64::MIN;
            for &member_position in &center.members {
                crate::operation::check()?;
                let member = &metrics[member_position];
                let sum = member.low.checked_add(member.high).ok_or_else(|| {
                    Error::Render("Canvas alignment center sum overflowed".into())
                })?;
                min_center = min_center.min(sum);
                max_center = max_center.max(sum);
            }
            let delta = max_center
                .checked_sub(min_center)
                .ok_or_else(|| Error::Render("Canvas alignment center spread overflowed".into()))?;
            let midpoint = min_center.checked_add(delta / 2).ok_or_else(|| {
                Error::Render("Canvas alignment center midpoint overflowed".into())
            })?;
            let target = midpoint.clamp(low_bound, high_bound);
            for (component_id, component) in center.components.iter().enumerate() {
                crate::operation::check()?;
                let binding = &bindings[component_id];
                let (left_value, y_value) = match (binding.fixed_left, binding.fixed_y) {
                    (None, None) => {
                        let degraded = binding.left_floor.checked_sub(target).ok_or_else(|| {
                            Error::Render("Canvas center alignment y value overflowed".into())
                        })?;
                        let y = binding.y_floor.max(degraded);
                        let left = y.checked_add(target).ok_or_else(|| {
                            Error::Render("Canvas center alignment left value overflowed".into())
                        })?;
                        (left, y)
                    }
                    (Some(left), None) => {
                        let y = left.checked_sub(target).ok_or_else(|| {
                            Error::Render("Canvas center alignment y value overflowed".into())
                        })?;
                        (left, y)
                    }
                    (None, Some(y)) => {
                        let left = y.checked_add(target).ok_or_else(|| {
                            Error::Render("Canvas center alignment left value overflowed".into())
                        })?;
                        (left, y)
                    }
                    (Some(left), Some(y)) => (left, y),
                };
                let right_value = y_value.checked_neg().ok_or_else(|| {
                    Error::Render("Canvas center alignment right value overflowed".into())
                })?;
                for &left_class in &component.left_classes {
                    crate::operation::check()?;
                    left_values[left_class] = left_value;
                }
                for &right_class in &component.right_classes {
                    crate::operation::check()?;
                    right_values[right_class] = right_value;
                }
            }
            for component in &center.components {
                for &left_class in &component.left_classes {
                    node_component[left_class] = usize::MAX;
                }
                for &right_class in &component.right_classes {
                    node_component[left_count + right_class] = usize::MAX;
                }
            }
        }
        Ok(())
    }
}

fn prepare_alignment_axis(
    groups: &[DeclaredAlignmentBinding],
    horizontal: bool,
) -> Result<PreparedAlignmentAxis, Error> {
    if groups
        .iter()
        .all(|group| group.edges == AlignmentEdges::Both)
    {
        return Ok(PreparedAlignmentAxis::Both(prepare_both_alignment_classes(
            groups,
        )?));
    }
    prepare_constrained_alignment_axis(groups, horizontal)
}

fn prepare_both_alignment_classes(
    groups: &[DeclaredAlignmentBinding],
) -> Result<Vec<Vec<usize>>, Error> {
    let mut total = 0usize;
    for group in groups {
        crate::operation::check()?;
        if group.indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        total = total
            .checked_add(group.indices.len())
            .ok_or_else(|| Error::Render("Canvas alignment member count overflowed".into()))?;
    }
    let mut unique = Vec::new();
    crate::layout::fit::reserve(&mut unique, total, "Canvas alignment members")?;
    for group in groups {
        for &index in &group.indices {
            crate::operation::check()?;
            unique.push(index);
        }
    }
    unique.sort_unstable();
    unique.dedup();
    let mut parent = Vec::new();
    crate::layout::fit::reserve(&mut parent, unique.len(), "Canvas alignment equivalence")?;
    crate::operation::check()?;
    parent.extend(0..unique.len());
    for group in groups {
        crate::operation::check()?;
        let first = group.indices[0];
        let first_position = unique
            .binary_search(&first)
            .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
        for &member in &group.indices[1..] {
            crate::operation::check()?;
            let member_position = unique
                .binary_search(&member)
                .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
            union_alignment_positions(&mut parent, first_position, member_position);
        }
    }
    let mut root_counts = Vec::new();
    crate::layout::fit::reserve(
        &mut root_counts,
        unique.len(),
        "Canvas alignment class counts",
    )?;
    root_counts.resize(unique.len(), 0usize);
    for position in 0..unique.len() {
        crate::operation::check()?;
        let root = find_root(&mut parent, position);
        root_counts[root] = root_counts[root]
            .checked_add(1)
            .ok_or_else(|| Error::Render("Canvas alignment class size overflowed".into()))?;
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
    let mut classes = Vec::new();
    crate::layout::fit::reserve(&mut classes, class_count, "Canvas alignment classes")?;
    for group in by_root {
        crate::operation::check()?;
        if !group.is_empty() {
            classes.push(group);
        }
    }
    Ok(classes)
}

#[expect(
    clippy::too_many_lines,
    reason = "one deterministic pass builds left, right and center constraint classes with exact fallible reservations"
)]
fn prepare_constrained_alignment_axis(
    groups: &[DeclaredAlignmentBinding],
    horizontal: bool,
) -> Result<PreparedAlignmentAxis, Error> {
    let mut total = 0usize;
    for group in groups {
        crate::operation::check()?;
        if group.indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        total = total
            .checked_add(group.indices.len())
            .ok_or_else(|| Error::Render("Canvas alignment member count overflowed".into()))?;
    }
    let mut unique = Vec::new();
    crate::layout::fit::reserve(&mut unique, total, "Canvas alignment members")?;
    for group in groups {
        for &index in &group.indices {
            crate::operation::check()?;
            unique.push(index);
        }
    }
    unique.sort_unstable();
    unique.dedup();
    let count = unique.len();
    let mut left_parent = Vec::new();
    crate::layout::fit::reserve(&mut left_parent, count, "Canvas alignment left classes")?;
    crate::operation::check()?;
    left_parent.extend(0..count);
    let mut right_parent = Vec::new();
    crate::layout::fit::reserve(&mut right_parent, count, "Canvas alignment right classes")?;
    crate::operation::check()?;
    right_parent.extend(0..count);
    let mut center_parent = Vec::new();
    crate::layout::fit::reserve(&mut center_parent, count, "Canvas alignment center classes")?;
    crate::operation::check()?;
    center_parent.extend(0..count);
    let mut center_used = Vec::new();
    crate::layout::fit::reserve(&mut center_used, count, "Canvas alignment center flags")?;
    center_used.resize(count, false);
    for group in groups {
        crate::operation::check()?;
        let first = group.indices[0];
        let first_position = unique
            .binary_search(&first)
            .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
        for &member in &group.indices {
            crate::operation::check()?;
            let member_position = unique
                .binary_search(&member)
                .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
            let align_low = match group.edges {
                AlignmentEdges::Both => true,
                AlignmentEdges::Start => horizontal,
                AlignmentEdges::End => !horizontal,
                AlignmentEdges::Center => false,
            };
            let align_high = match group.edges {
                AlignmentEdges::Both => true,
                AlignmentEdges::Start => !horizontal,
                AlignmentEdges::End => horizontal,
                AlignmentEdges::Center => false,
            };
            if align_low {
                union_alignment_positions(&mut left_parent, first_position, member_position);
            }
            if align_high {
                union_alignment_positions(&mut right_parent, first_position, member_position);
            }
            if group.edges == AlignmentEdges::Center {
                center_used[member_position] = true;
                union_alignment_positions(&mut center_parent, first_position, member_position);
            }
        }
    }
    let left_classes =
        collect_alignment_classes(&mut left_parent, None, "Canvas alignment left classes")?;
    let right_classes =
        collect_alignment_classes(&mut right_parent, None, "Canvas alignment right classes")?;
    let center_input = collect_alignment_classes(
        &mut center_parent,
        Some(&center_used),
        "Canvas alignment center classes",
    )?;
    let mut panels = Vec::new();
    crate::layout::fit::reserve(&mut panels, count, "Canvas alignment panels")?;
    for (position, &index) in unique.iter().enumerate() {
        crate::operation::check()?;
        let left = left_classes.of_position[position]
            .ok_or_else(|| Error::Render("Canvas alignment left class disappeared".into()))?;
        let right = right_classes.of_position[position]
            .ok_or_else(|| Error::Render("Canvas alignment right class disappeared".into()))?;
        panels.push(PreparedAlignmentPanel {
            index,
            left,
            right,
            center: center_input.of_position[position],
        });
    }
    let left_count = left_classes.members.len();
    let right_count = right_classes.members.len();
    let total_vars = left_count
        .checked_add(right_count)
        .ok_or_else(|| Error::Render("Canvas alignment variable count overflowed".into()))?;
    let mut left_uses = Vec::new();
    crate::layout::fit::reserve(&mut left_uses, left_count, "Canvas alignment left uses")?;
    left_uses.resize(left_count, 0usize);
    let mut right_uses = Vec::new();
    crate::layout::fit::reserve(&mut right_uses, right_count, "Canvas alignment right uses")?;
    right_uses.resize(right_count, 0usize);
    let mut var_parent = Vec::new();
    crate::layout::fit::reserve(
        &mut var_parent,
        total_vars,
        "Canvas alignment center variables",
    )?;
    crate::operation::check()?;
    var_parent.extend(0..total_vars);
    let mut node_stamp = Vec::new();
    crate::layout::fit::reserve(
        &mut node_stamp,
        total_vars,
        "Canvas alignment center stamps",
    )?;
    node_stamp.resize(total_vars, 0usize);
    let mut root_component = Vec::new();
    crate::layout::fit::reserve(
        &mut root_component,
        total_vars,
        "Canvas alignment center components",
    )?;
    root_component.resize(total_vars, usize::MAX);
    let mut touched = Vec::new();
    let mut center_classes = Vec::new();
    crate::layout::fit::reserve(
        &mut center_classes,
        center_input.members.len(),
        "Canvas alignment center classes",
    )?;
    for (center_id, members) in center_input.members.into_iter().enumerate() {
        crate::operation::check()?;
        let stamp = center_id
            .checked_add(1usize)
            .ok_or_else(|| Error::Render("Canvas alignment center stamp overflowed".into()))?;
        touched.clear();
        let needed = members.len().checked_mul(2).ok_or_else(|| {
            Error::Render("Canvas alignment center member count overflowed".into())
        })?;
        if touched.capacity() < needed {
            crate::layout::fit::reserve(
                &mut touched,
                needed,
                "Canvas alignment center touched variables",
            )?;
        }
        for &member_position in &members {
            crate::operation::check()?;
            let panel = &panels[member_position];
            let left_node = panel.left;
            let right_node = left_count
                .checked_add(panel.right)
                .ok_or_else(|| Error::Render("Canvas alignment center node overflowed".into()))?;
            for node in [left_node, right_node] {
                if node_stamp[node] != stamp {
                    node_stamp[node] = stamp;
                    var_parent[node] = node;
                    touched.push(node);
                }
            }
            union_alignment_positions(&mut var_parent, left_node, right_node);
        }
        let mut components = Vec::new();
        crate::layout::fit::reserve(
            &mut components,
            members.len(),
            "Canvas alignment center components",
        )?;
        let mut component_roots = Vec::new();
        crate::layout::fit::reserve(
            &mut component_roots,
            members.len(),
            "Canvas alignment center component roots",
        )?;
        for &member_position in &members {
            crate::operation::check()?;
            let panel = &panels[member_position];
            let root = find_root(&mut var_parent, panel.left);
            if root_component[root] == usize::MAX {
                let id = components.len();
                root_component[root] = id;
                component_roots.push(root);
                components.push(PreparedCenterComponent {
                    left_classes: Vec::new(),
                    right_classes: Vec::new(),
                });
            }
        }
        let component_count = components.len();
        let mut left_counts = Vec::new();
        crate::layout::fit::reserve(
            &mut left_counts,
            component_count,
            "Canvas alignment center left counts",
        )?;
        left_counts.resize(component_count, 0usize);
        let mut right_counts = Vec::new();
        crate::layout::fit::reserve(
            &mut right_counts,
            component_count,
            "Canvas alignment center right counts",
        )?;
        right_counts.resize(component_count, 0usize);
        for &node in &touched {
            crate::operation::check()?;
            let root = find_root(&mut var_parent, node);
            let component = root_component[root];
            if node < left_count {
                left_uses[node] = left_uses[node]
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Canvas alignment left use overflowed".into()))?;
                left_counts[component] =
                    left_counts[component].checked_add(1).ok_or_else(|| {
                        Error::Render("Canvas alignment component count overflowed".into())
                    })?;
            } else {
                let right_class = node - left_count;
                right_uses[right_class] = right_uses[right_class]
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Canvas alignment right use overflowed".into()))?;
                right_counts[component] =
                    right_counts[component].checked_add(1).ok_or_else(|| {
                        Error::Render("Canvas alignment component count overflowed".into())
                    })?;
            }
        }
        for component in 0..component_count {
            crate::layout::fit::reserve(
                &mut components[component].left_classes,
                left_counts[component],
                "Canvas alignment center left classes",
            )?;
            crate::layout::fit::reserve(
                &mut components[component].right_classes,
                right_counts[component],
                "Canvas alignment center right classes",
            )?;
        }
        for &node in &touched {
            crate::operation::check()?;
            let root = find_root(&mut var_parent, node);
            let component = root_component[root];
            if node < left_count {
                components[component].left_classes.push(node);
            } else {
                components[component].right_classes.push(node - left_count);
            }
        }
        for root in component_roots {
            root_component[root] = usize::MAX;
        }
        let mut affected = Vec::new();
        let mut upper = 0usize;
        for component in &components {
            for &left_class in &component.left_classes {
                upper = upper
                    .checked_add(left_classes.members[left_class].len())
                    .ok_or_else(|| {
                        Error::Render("Canvas alignment affected count overflowed".into())
                    })?;
            }
            for &right_class in &component.right_classes {
                upper = upper
                    .checked_add(right_classes.members[right_class].len())
                    .ok_or_else(|| {
                        Error::Render("Canvas alignment affected count overflowed".into())
                    })?;
            }
        }
        crate::layout::fit::reserve(
            &mut affected,
            upper,
            "Canvas alignment center affected panels",
        )?;
        for component in &components {
            for &left_class in &component.left_classes {
                for &member_position in &left_classes.members[left_class] {
                    crate::operation::check()?;
                    affected.push(member_position);
                }
            }
            for &right_class in &component.right_classes {
                for &member_position in &right_classes.members[right_class] {
                    crate::operation::check()?;
                    affected.push(member_position);
                }
            }
        }
        affected.sort_unstable();
        affected.dedup();
        center_classes.push(PreparedCenterClass {
            members,
            components,
            affected,
        });
    }
    let mut left_shared = Vec::new();
    crate::layout::fit::reserve(
        &mut left_shared,
        left_count,
        "Canvas alignment shared left classes",
    )?;
    for &uses in &left_uses {
        crate::operation::check()?;
        left_shared.push(uses > 1);
    }
    let mut right_shared = Vec::new();
    crate::layout::fit::reserve(
        &mut right_shared,
        right_count,
        "Canvas alignment shared right classes",
    )?;
    for &uses in &right_uses {
        crate::operation::check()?;
        right_shared.push(uses > 1);
    }
    Ok(PreparedAlignmentAxis::Constraints(
        PreparedAlignmentConstraints {
            panels,
            left_classes: left_classes.members,
            right_classes: right_classes.members,
            center_classes,
            left_shared,
            right_shared,
        },
    ))
}

fn collect_alignment_classes(
    parent: &mut [usize],
    active: Option<&[bool]>,
    owner: &str,
) -> Result<AlignmentClassCollection, Error> {
    let len = parent.len();
    let mut root_class = Vec::new();
    crate::layout::fit::reserve(&mut root_class, len, owner)?;
    root_class.resize(len, usize::MAX);
    let mut class_count = 0usize;
    for position in 0..len {
        crate::operation::check()?;
        if active.is_some_and(|flags| !flags[position]) {
            continue;
        }
        let root = find_root(parent, position);
        if root == position {
            root_class[root] = class_count;
            class_count = class_count
                .checked_add(1)
                .ok_or_else(|| Error::Render(format!("{owner} count overflowed").into()))?;
        }
    }
    let mut counts = Vec::new();
    crate::layout::fit::reserve(&mut counts, class_count, owner)?;
    counts.resize(class_count, 0usize);
    let mut class_of = Vec::new();
    crate::layout::fit::reserve(&mut class_of, len, owner)?;
    class_of.resize(len, None);
    for position in 0..len {
        crate::operation::check()?;
        if active.is_some_and(|flags| !flags[position]) {
            continue;
        }
        let root = find_root(parent, position);
        let class = root_class[root];
        if class == usize::MAX {
            return Err(Error::Render(format!("{owner} root disappeared").into()));
        }
        counts[class] = counts[class]
            .checked_add(1)
            .ok_or_else(|| Error::Render(format!("{owner} member count overflowed").into()))?;
        class_of[position] = Some(class);
    }
    let mut classes = Vec::new();
    crate::layout::fit::reserve(&mut classes, class_count, owner)?;
    for &count in &counts {
        crate::operation::check()?;
        let mut members = Vec::new();
        crate::layout::fit::reserve(&mut members, count, owner)?;
        classes.push(members);
    }
    for (position, class) in class_of.iter().copied().enumerate() {
        crate::operation::check()?;
        let Some(class) = class else {
            continue;
        };
        classes[class].push(position);
    }
    Ok(AlignmentClassCollection {
        members: classes,
        of_position: class_of,
    })
}

fn union_alignment_positions(parent: &mut [usize], a: usize, b: usize) {
    let a = find_root(parent, a);
    let b = find_root(parent, b);
    if a != b {
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        parent[high] = low;
    }
}

fn tighten_alignment_low(low: &mut Option<i64>, value: i64) {
    *low = Some(low.map_or(value, |current| current.max(value)));
}

fn tighten_alignment_high(high: &mut Option<i64>, value: i64) {
    *high = Some(high.map_or(value, |current| current.min(value)));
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

fn nearest_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven).map(LayoutScalar::quanta)
}
