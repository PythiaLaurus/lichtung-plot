use super::{Canvas, CanvasScope};
use crate::coordinates::AxisRef;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::PanelPath;
use crate::Error;
use std::sync::Arc;

mod baseline;
pub(super) use baseline::BaselinePlans;
mod lp;
mod prepare;
mod solve;

/// Geometry constrained by a direct sibling alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlignmentBox {
    /// The scientific plot area after panel layout.
    #[default]
    PlotArea,
    /// The box assigned to the panel's content, inside its grid span or free rectangle.
    Allocated,
}

impl AlignmentBox {
    const fn label(self) -> &'static str {
        match self {
            Self::PlotArea => "plot-area",
            Self::Allocated => "allocated-box",
        }
    }
}

/// Physical edges, midpoint, or first horizontal text baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlignmentEdges {
    /// Align both the CSS left/right edges for X or the CSS top/bottom edges for Y.
    #[default]
    Both,
    /// Align the CSS left edge for X or the CSS top edge for Y, independent of reversed axes.
    Start,
    /// Align the CSS right edge for X or the CSS bottom edge for Y, independent of reversed axes.
    End,
    /// Align the physical midpoint of the selected box.
    Center,
    /// Align actual first text baselines in Y, on allocated boxes only.
    Baseline,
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
            Self::Baseline => "text baseline",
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

/// Options for one explicit Canvas alignment. Defaults to both plot-area edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AlignmentOptions {
    target: AlignmentBox,
    edges: AlignmentEdges,
}

impl AlignmentOptions {
    /// Default both-edge plot-area alignment.
    #[must_use]
    pub const fn new() -> Self {
        Self::both()
    }

    /// Select the participating physical plot-area edges or center.
    #[must_use]
    pub const fn edges(edges: AlignmentEdges) -> Self {
        Self {
            target: AlignmentBox::PlotArea,
            edges,
        }
    }

    /// Constrain the actual allocation of filled direct panels.
    #[must_use]
    pub const fn allocated(edges: AlignmentEdges) -> Self {
        Self {
            target: AlignmentBox::Allocated,
            edges,
        }
    }

    /// The geometry selected by this declaration.
    #[must_use]
    pub const fn get_box(&self) -> AlignmentBox {
        self.target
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

    /// Align first horizontal text baselines of direct siblings on Y.
    /// Equivalent to `allocated(AlignmentEdges::Baseline)`. Text panels use the
    /// first laid-out title line, then the body if there is no title line.
    /// Local text elements and responsive components need a real horizontal
    /// baseline in their selected plan. Infeasible allocations fail layout.
    #[must_use]
    pub const fn baseline() -> Self {
        Self::allocated(AlignmentEdges::Baseline)
    }

    /// Selected edge, center, or baseline mode.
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
    /// The primary axis along which geometry is aligned.
    #[must_use]
    pub const fn axis(&self) -> &AxisRef {
        &self.axis
    }

    /// The readback options of this alignment declaration.
    #[must_use]
    pub const fn options(&self) -> AlignmentOptions {
        self.options
    }

    /// The geometry selected by this declaration.
    #[must_use]
    pub const fn get_box(&self) -> AlignmentBox {
        self.options.get_box()
    }

    /// The edge, center, or baseline mode of this alignment declaration.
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
    plot_areas: Vec<PreparedAlignmentConstraints>,
    allocated: Vec<PreparedAlignmentConstraints>,
}

// Coupled tie breaks and membership use declaration identity, independent
// of a free panel's current paint order.
fn member_key(placements: &super::placement::Placements, index: usize) -> (bool, usize) {
    placements
        .free_order(index)
        .map_or((false, index), |order| {
            (true, placements.free_owners()[order].decl_id)
        })
}

impl PreparedAlignment {
    fn baseline_axis(&self) -> Option<&PreparedAlignmentConstraints> {
        self.allocated
            .iter()
            .find(|axis| !axis.baselines.is_empty())
    }

    pub(super) fn has_baselines(&self) -> bool {
        self.baseline_axis().is_some()
    }

    pub(super) fn constrains_height(
        &self,
        placements: &super::placement::Placements,
        index: usize,
    ) -> bool {
        self.allocated.iter().any(|axis| {
            !axis.horizontal
                && axis
                    .panels
                    .binary_search_by_key(&member_key(placements, index), |panel| {
                        member_key(placements, panel.index)
                    })
                    .is_ok()
        })
    }

    pub(crate) fn has_plot_areas(&self) -> bool {
        !self.plot_areas.is_empty()
    }
}

struct PreparedAlignmentConstraints {
    target: AlignmentBox,
    horizontal: bool,
    panels: Vec<PreparedAlignmentPanel>,
    left_classes: Vec<Vec<usize>>,
    right_classes: Vec<Vec<usize>>,
    baselines: Vec<Vec<usize>>,
    center_groups: Vec<PreparedCenterGroup>,
    center_components: Vec<PreparedCenterSolveComponent>,
}

struct PreparedAlignmentPanel {
    index: usize,
    left: usize,
    right: usize,
    center: Option<usize>,
}

struct PreparedCenterGroup {
    pairs: Vec<(usize, usize)>,
    target_members: Vec<usize>,
    members: Vec<usize>,
    subcomponents: Vec<PreparedCenterSubcomponent>,
}

struct PreparedCenterSubcomponent {
    left_classes: Vec<usize>,
    right_classes: Vec<usize>,
}

struct PreparedCenterSolveComponent {
    left_classes: Vec<usize>,
    right_classes: Vec<usize>,
    group_indices: Vec<usize>,
    baseline_links: Vec<(usize, usize)>,
    panels: Vec<usize>,
}

struct DeclaredAlignmentBinding {
    edges: AlignmentEdges,
    indices: Vec<usize>,
}

struct AlignmentClassCollection {
    members: Vec<Vec<usize>>,
    of_position: Vec<Option<usize>>,
}

pub(super) struct AllocationBounds {
    pub(super) low: i64,
    pub(super) high: i64,
    pub(super) minimum: i64,
    pub(super) measured: i64,
    pub(super) baseline: Option<i64>,
}

pub(super) struct AlignedSpan {
    pub(super) index: usize,
    pub(super) low: i64,
    pub(super) high: i64,
}

#[derive(Clone, Copy)]
struct AlignmentMemberMetrics {
    low: i64,
    high: i64,
    required: i64,
    measured: i64,
    baseline: Option<i64>,
    body_after: i64,
    minimum: i64,
}

#[derive(Clone, Copy)]
struct CenterComponentBinding {
    y_floor: i64,
    left_floor: i64,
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

    fn validate_alignment_member(
        &self,
        index: usize,
        options: AlignmentOptions,
        allow_vacant: bool,
    ) -> Result<(), Error> {
        if allow_vacant && self.placements.vacant(index) {
            return Ok(());
        }
        if options.edges == AlignmentEdges::Baseline
            && self.placements.text(index).is_none()
            && !self
                .placements
                .element(index)
                .is_some_and(super::element_panel::ElementPanelSource::can_have_baseline)
        {
            let label = self.placements.owner_label(index);
            return Err(Error::Data(format!("Canvas Y baseline alignment requires direct text or a responsive text component: {label}").into()));
        }
        let target = options.target;
        if target == AlignmentBox::Allocated {
            if self
                .placements
                .free_order(index)
                .is_some_and(|order| self.placements.free_owners()[order].is_layout())
                || self
                    .placements
                    .slot(index)
                    .is_some_and(|slot| slot.is_filled())
            {
                return Ok(());
            }
            let label = self.placements.owner_label(index);
            return Err(Error::Data(
                format!("Canvas allocated-box alignment requires a filled panel: {label}").into(),
            ));
        }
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
        allow_vacant: bool,
    ) -> Result<AlignmentGroup, Error> {
        if options.edges == AlignmentEdges::Baseline
            && (axis != AxisRef::Y || options.target != AlignmentBox::Allocated)
        {
            return Err(Error::Data(
                "Canvas text baseline alignment requires primary Y and the allocated box".into(),
            ));
        }
        alignment_axis_index(&axis)?;
        let indices = crate::data::source::collect_source(panels.into_iter().map(|panel| {
            let panel = panel.into();
            let index = self.resolve_alignment_panel(&panel)?;
            self.validate_alignment_member(index, options, allow_vacant)?;
            Ok(index)
        }))?;
        if indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        let mut sorted = alignment_vec(indices.len(), "Canvas alignment duplicate check")?;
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
        let mut canonical = alignment_vec(indices.len(), "Canvas alignment panels")?;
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

    /// Install one portable recipe declaration. Layout templates retain
    /// vacant direct slots as real members until refill; public declarations
    /// still reject them through `prepare_alignment_group`.
    pub(crate) fn place_recipe_alignment(
        &mut self,
        axis: AxisRef,
        options: AlignmentOptions,
        panels: Vec<PanelPath>,
    ) -> Result<(), Error> {
        let group = self.prepare_alignment_group(axis, panels, options, true)?;
        self.push_alignment_group(group)
    }

    fn push_alignment_group(&mut self, group: AlignmentGroup) -> Result<(), Error> {
        if let Some(store) = self.alignments.as_mut() {
            if let Some(groups) = Arc::get_mut(store) {
                crate::layout::fit::reserve_growth(groups, 1, "Canvas alignment declarations")?;
                groups.push(group);
            } else {
                let capacity = store.len().checked_add(store.len().max(1)).ok_or_else(|| {
                    Error::Render("Canvas alignment declaration capacity overflowed".into())
                })?;
                let mut groups = alignment_vec(capacity, "Canvas alignment declarations")?;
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

    /// Align edges, centers, or text baselines of direct siblings. Use [`AlignmentOptions::allocated`]
    /// for the actual panel boxes, including text and nested Canvases.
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
        let group = self.prepare_alignment_group(axis, panels, options, false)?;
        self.push_alignment_group(group)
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
        let mut groups = alignment_vec(remaining, "Canvas alignment declarations")?;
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
                self.validate_alignment_member(index, group.options(), true)?;
            }
        }
        Ok(())
    }

    /// Reject a grid overwrite before commit when it would remove or replace an
    /// aligned direct member.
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
        let mut prepared = PreparedAlignment::default();
        for (target, axes) in [
            (AlignmentBox::PlotArea, &mut prepared.plot_areas),
            (AlignmentBox::Allocated, &mut prepared.allocated),
        ] {
            let groups = || {
                self.alignments()
                    .iter()
                    .filter(|group| group.get_box() == target)
            };
            let mut counts = [0usize; 2];
            for group in groups() {
                crate::operation::check()?;
                counts[alignment_axis_index(&group.axis)?] += 1;
            }
            crate::layout::fit::reserve(
                axes,
                counts.iter().filter(|&&n| n != 0).count(),
                "Canvas alignment axes",
            )?;
            let mut raw = [
                alignment_vec(counts[0], "Canvas x alignment groups")?,
                alignment_vec(counts[1], "Canvas y alignment groups")?,
            ];
            for group in groups() {
                let axis = alignment_axis_index(&group.axis)?;
                let mut indices = alignment_vec(group.panels.len(), "Canvas alignment group")?;
                for panel in group.panels() {
                    crate::operation::check()?;
                    let index = self.resolve_alignment_panel(panel)?;
                    if self.placements.vacant(index) {
                        continue;
                    }
                    if target == AlignmentBox::PlotArea
                        && !matches!(
                            slots.get(index).and_then(Option::as_ref),
                            Some(crate::orchestrator::root::CanvasAnchor::Plot(_))
                        )
                    {
                        let label = self
                            .placements
                            .owner_label_prefixed(&PanelPath::root(), index);
                        return Err(Error::Data(
                            format!("Canvas alignment panel {label} is not an actual Plot").into(),
                        ));
                    }
                    indices.push(index);
                }
                if indices.len() < 2 {
                    continue;
                }
                raw[axis].push(DeclaredAlignmentBinding {
                    edges: group.edges(),
                    indices,
                });
            }
            for (axis, groups) in raw.iter().enumerate() {
                if !groups.is_empty() {
                    axes.push(prepare::prepare_alignment_axis(
                        groups,
                        axis == 0,
                        target,
                        &self.placements,
                    )?);
                }
            }
        }
        Ok(prepared)
    }
}

fn alignment_sequence(len: usize, owner: &str) -> Result<Vec<usize>, Error> {
    let mut values = alignment_vec(len, owner)?;
    values.extend(0..len);
    Ok(values)
}

fn alignment_count_add_left(
    left: usize,
    right: usize,
    message: &'static str,
) -> Result<usize, Error> {
    left.checked_add(right)
        .ok_or_else(|| Error::Render(message.into()))
}

fn alignment_vec<T>(capacity: usize, owner: &str) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    crate::layout::fit::reserve(&mut values, capacity, owner)?;
    Ok(values)
}

fn alignment_filled<T: Clone>(len: usize, value: T, owner: &str) -> Result<Vec<T>, Error> {
    let mut values = alignment_vec(len, owner)?;
    values.resize(len, value);
    Ok(values)
}

fn alignment_add(left: i64, right: i64, message: &'static str) -> Result<i64, Error> {
    left.checked_add(right)
        .ok_or_else(|| Error::Render(message.into()))
}

fn alignment_sub(left: i64, right: i64, message: &'static str) -> Result<i64, Error> {
    left.checked_sub(right)
        .ok_or_else(|| Error::Render(message.into()))
}

fn alignment_neg(value: i64, message: &'static str) -> Result<i64, Error> {
    value
        .checked_neg()
        .ok_or_else(|| Error::Render(message.into()))
}

fn alignment_decrease(high: i64, low: i64, message: &'static str) -> Result<i64, Error> {
    let delta = alignment_sub(high, low, message)?;
    if delta < 0 {
        return Err(Error::Render(message.into()));
    }
    Ok(delta)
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
