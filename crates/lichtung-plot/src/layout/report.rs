//! Read-only geometry retained from the accepted native layout.

use crate::layout::{
    BoundaryRef, PaintBatch, PaintRole, PanelPath, PanelSlot, PanelStep, PixelRect,
};
use crate::{Error, Result};

/// A rectangle in CSS pixels, with a top-left origin and downwards y.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl Rect {
    /// Construct a finite rectangle. Empty extents are allowed for measured
    /// geometry; an operation that needs a positive box checks that separately.
    pub fn new(left: f64, top: f64, width: f64, height: f64) -> Result<Self> {
        if ![left, top, width, height, left + width, top + height]
            .into_iter()
            .all(f64::is_finite)
            || width < 0.0
            || height < 0.0
        {
            return Err(Error::Data(
                "rectangle requires finite coordinates and nonnegative extents".into(),
            ));
        }
        Ok(Self {
            left,
            top,
            width,
            height,
        })
    }

    /// Left edge in CSS pixels.
    pub const fn left(self) -> f64 {
        self.left
    }

    /// Top edge in CSS pixels.
    pub const fn top(self) -> f64 {
        self.top
    }

    /// Horizontal extent.
    pub const fn width(self) -> f64 {
        self.width
    }

    /// Vertical extent.
    pub const fn height(self) -> f64 {
        self.height
    }

    pub(crate) fn from_panel(panel: PixelRect, root_height: f64) -> Result<Self> {
        Self::new(
            panel.x0,
            root_height - panel.y1,
            panel.width(),
            panel.height(),
        )
    }

    pub(crate) fn from_canonical(bounds: crate::render::coordinates::CanonicalBox) -> Result<Self> {
        Self::new(
            bounds.x.value(),
            bounds.y.value(),
            bounds.width.value(),
            bounds.height.value(),
        )
    }

    pub(crate) fn union(self, other: Self) -> Self {
        let left = self.left.min(other.left);
        let top = self.top.min(other.top);
        let right = (self.left + self.width).max(other.left + other.width);
        let bottom = (self.top + self.height).max(other.top + other.height);
        Self {
            left,
            top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub(crate) fn intersection(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = (self.left + self.width).min(other.left + other.width);
        let bottom = (self.top + self.height).min(other.top + other.height);
        (left < right && top < bottom).then_some(Self {
            left,
            top,
            width: right - left,
            height: bottom - top,
        })
    }

    pub(crate) fn contains(self, other: Self) -> bool {
        self.left() <= other.left()
            && self.top() <= other.top()
            && self.left() + self.width() >= other.left() + other.width()
            && self.top() + self.height() >= other.top() + other.height()
    }
}

/// A semantic selector for an actual allocated rectangle in a frozen root.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RectRef(pub(super) RefKind);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RefKind {
    Viewport,
    Slot {
        owner: PanelPath,
        row: usize,
        column: usize,
    },
    Panel(PanelPath),
    PlotArea(PanelPath),
    Decoration(PanelPath, LayoutRole, usize),
}

impl RectRef {
    /// Horizontal coordinate at a finite fraction of the actual rectangle.
    pub fn x(&self, fraction: f64) -> Result<super::RectAxisPosition> {
        super::RectAxisPosition::new(self.clone(), crate::coordinates::AxisRef::X, fraction)
    }

    /// Vertical coordinate at a finite top-down fraction of the actual rectangle.
    pub fn y(&self, fraction: f64) -> Result<super::RectAxisPosition> {
        super::RectAxisPosition::new(self.clone(), crate::coordinates::AxisRef::Y, fraction)
    }

    /// The reserved grid anchor selected by this reference within its owning grid, if any.
    pub fn reservation_anchor(&self) -> Option<(usize, usize)> {
        match self.0 {
            RefKind::Slot { row, column, .. } => Some((row, column)),
            _ => None,
        }
    }

    pub(crate) fn reservation_slot(&self) -> Option<(&PanelPath, usize, usize)> {
        match &self.0 {
            RefKind::Slot { owner, row, column } => Some((owner, *row, *column)),
            _ => None,
        }
    }

    /// The complete output viewport.
    pub const fn viewport() -> Self {
        Self(RefKind::Viewport)
    }

    /// The complete footprint of an empty declared slot in the root grid.
    pub const fn slot(row: usize, column: usize) -> Self {
        Self(RefKind::Slot {
            owner: PanelPath::root(),
            row,
            column,
        })
    }

    pub(crate) fn slot_in(owner: PanelPath, row: usize, column: usize) -> Self {
        Self(RefKind::Slot { owner, row, column })
    }

    /// Bind a slot reference to the [`PanelPath`] of its owning Grid.
    ///
    /// Rejects non-slot rectangle references rather than ignoring the owner.
    pub fn slot_owner(mut self, owner: impl Into<PanelPath>) -> Result<Self> {
        self.set_slot_owner(owner.into())?;
        Ok(self)
    }

    pub(crate) fn set_slot_owner(&mut self, owner: PanelPath) -> Result<()> {
        match &mut self.0 {
            RefKind::Slot { owner: target, .. } => {
                *target = owner;
                Ok(())
            }
            _ => Err(Error::Data(
                "RectRef::slot_owner is only valid on a slot RectRef".into(),
            )),
        }
    }

    /// The allocation of an actual content panel.
    pub fn panel(path: impl Into<PanelPath>) -> Self {
        Self(RefKind::Panel(path.into()))
    }

    /// The actual scientific projection area of a uniquely addressed panel.
    pub fn plot_area(path: impl Into<PanelPath>) -> Self {
        Self(RefKind::PlotArea(path.into()))
    }

    pub(crate) fn decoration(path: &PanelPath, role: LayoutRole, index: usize) -> Self {
        Self(RefKind::Decoration(path.clone(), role, index))
    }
}

/// Semantic role of a retained layout node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LayoutRole {
    /// Complete output root.
    Viewport,
    /// Allocated native grid.
    Grid,
    /// Native chart, compound chart or guide panel allocation.
    Panel,
    /// Actual scientific plotting region.
    PlotArea,
    /// An independent ruler and its measured text bands.
    AxisPanel,
    /// Projected extent of the axis centerline, before stroke expansion.
    AxisSpine,
    /// Allocated title/body text panel.
    TextPanel,
    /// A placed local image asset.
    ImagePanel,
    /// An already finalized native output used as fixed content.
    FrozenPanel,
    /// The actual fixed-source frame inside its allocated panel.
    ObjectFrame,
    /// Deliberate empty reservation.
    ReservedSlot,
    /// A declared, currently unfilled template slot.
    VacantSlot,
    /// Measured plot or root title.
    Title,
    /// Measured plot or root subtitle.
    Subtitle,
    /// Measured plot or root caption.
    Caption,
    /// Actual local guide allocation.
    Legend,
    /// Actual shared guide allocation.
    SharedLegend,
    /// A declared Canvas column header.
    ColumnHeader,
    /// A declared Canvas row header.
    RowHeader,
    /// A declared Canvas row title.
    RowTitle,
    /// A measured facet header text box.
    FacetStrip,
    /// One allocated outside local component rail.
    ComponentRail,
}

/// Whether reliable painted bounds are available for a node.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum InkExtent {
    /// The node has no painted content of its own.
    Empty,
    /// Painted content, if any, is enclosed by this rectangle. In particular,
    /// a conservative bound intersecting a clip need not contain visible ink.
    /// This is not a tight-region result or evidence of a nonempty intersection.
    Bounds(Rect),
    /// The actual painted extent has not been established.
    Unknown,
}

impl InkExtent {
    pub(crate) fn union(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::Empty, value) | (value, Self::Empty) => value,
            (Self::Bounds(a), Self::Bounds(b)) => Self::Bounds(a.union(b)),
        }
    }

    pub(crate) fn clipped(self, clip: Rect) -> Self {
        match self {
            Self::Bounds(bounds) => bounds.intersection(clip).map_or(Self::Empty, Self::Bounds),
            other => other,
        }
    }
}

/// One actual assigned owner in the accepted layout.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutNode {
    pub(crate) owner: PanelPath,
    pub(crate) role: LayoutRole,
    pub(crate) measured: Option<(f64, f64)>,
    pub(crate) allocated: Rect,
    pub(crate) ink: InkExtent,
    pub(crate) clips: Vec<Rect>,
    pub(crate) rect_ref: Option<RectRef>,
    pub(crate) children: Vec<Self>,
}

impl LayoutNode {
    pub(crate) fn new(
        owner: PanelPath,
        role: LayoutRole,
        allocated: Rect,
        rect_ref: Option<RectRef>,
    ) -> Self {
        Self {
            owner,
            role,
            measured: None,
            allocated,
            ink: InkExtent::Unknown,
            clips: Vec::new(),
            rect_ref,
            children: Vec::new(),
        }
    }

    /// Actual native panel address.
    pub fn owner(&self) -> &PanelPath {
        &self.owner
    }

    /// This node's layout role.
    pub const fn role(&self) -> LayoutRole {
        self.role
    }

    /// Retained measured size demand, when supplied by the actual producer.
    pub const fn measured(&self) -> Option<(f64, f64)> {
        self.measured
    }

    /// The actual assigned rectangle.
    pub const fn allocated(&self) -> Rect {
        self.allocated
    }

    /// Reliable painted extent, empty or unknown.
    pub const fn ink(&self) -> InkExtent {
        self.ink
    }

    /// Actual clip rectangles of this owner's captured paint batches.
    pub fn clips(&self) -> &[Rect] {
        &self.clips
    }

    /// A semantic selector if this node has an unambiguous reusable rectangle.
    pub fn rect_ref(&self) -> Option<&RectRef> {
        self.rect_ref.as_ref()
    }

    /// Child layout nodes in their actual layout order.
    pub fn children(&self) -> &[Self] {
        &self.children
    }

    fn find(&self, reference: &RectRef) -> Option<Rect> {
        if self.rect_ref.as_ref() == Some(reference) {
            return Some(self.allocated);
        }
        self.children.iter().find_map(|child| child.find(reference))
    }

    fn accept_paint(
        &mut self,
        batches: &[PaintBatch],
        owners: &std::collections::HashMap<PanelPath, Vec<usize>>,
    ) -> Result<()> {
        if !matches!(
            self.role,
            LayoutRole::ReservedSlot
                | LayoutRole::AxisSpine
                | LayoutRole::VacantSlot
                | LayoutRole::Title
                | LayoutRole::Subtitle
                | LayoutRole::Caption
                | LayoutRole::ColumnHeader
                | LayoutRole::RowHeader
                | LayoutRole::RowTitle
                | LayoutRole::FacetStrip
        ) {
            self.ink = InkExtent::Empty;
            if let Some(indices) = owners.get(&self.owner) {
                for &index in indices {
                    let batch = &batches[index];
                    if self.owns_paint(batch) {
                        self.ink = self.ink.union(batch.ink());
                        crate::data::source::reserve_source(&mut self.clips, batch.clips().len())?;
                        self.clips.extend_from_slice(batch.clips());
                    }
                }
            }
        }
        for child in &mut self.children {
            child.accept_paint(batches, owners)?;
        }
        Ok(())
    }

    fn owns_nested_inset_paint(&self, batch: &PaintBatch) -> bool {
        let owner = self.owner.steps();
        let batch_owner = batch.owner().steps();
        batch_owner.starts_with(owner)
            && batch_owner[owner.len()..]
                .iter()
                .any(|step| matches!(step, PanelStep::Inset(_)))
    }

    fn owns_paint(&self, batch: &PaintBatch) -> bool {
        use PaintRole::{
            Annotation, Body, Grid, Headers, Overlay, PanelSurface, Primary, RootProse,
            RootSurface, RowTitles, SharedAxes, SharedLegend,
        };
        match self.role {
            LayoutRole::Viewport => true,
            LayoutRole::Grid => {
                let owner_steps = self.owner.steps();
                let batch_steps = batch.owner().steps();
                if !batch_steps.starts_with(owner_steps) {
                    return false;
                }
                let rest = &batch_steps[owner_steps.len()..];
                if matches!(rest.first(), Some(PanelStep::Free(_))) {
                    return false;
                }
                if matches!(
                    batch.role(),
                    Headers | RowTitles | SharedAxes | SharedLegend
                ) {
                    return true;
                }
                !rest.is_empty()
            }
            LayoutRole::Panel => {
                if self.owns_nested_inset_paint(batch) {
                    return false;
                }
                match batch.role() {
                    RootSurface => false,
                    RootProse | SharedAxes | Headers | RowTitles | SharedLegend => {
                        !batch.owner().is_root()
                    }
                    _ => true,
                }
            }
            LayoutRole::PlotArea => {
                batch.owner() == &self.owner
                    && matches!(
                        batch.role(),
                        Primary | Overlay | Body | PanelSurface | Grid | Annotation
                    )
            }
            LayoutRole::AxisPanel => {
                batch.owner() == &self.owner && batch.role() == PaintRole::Axes
            }
            LayoutRole::TextPanel => {
                batch.owner() == &self.owner && batch.role() == PaintRole::TextPanel
            }
            LayoutRole::ComponentRail => {
                batch.owner() == &self.owner && batch.role() == PaintRole::Annotation
            }
            LayoutRole::ImagePanel => {
                batch.owner() == &self.owner && batch.role() == PaintRole::ImagePanel
            }
            LayoutRole::FrozenPanel => {
                batch.owner() == &self.owner && batch.role() == PaintRole::FrozenPanel
            }
            LayoutRole::ObjectFrame => {
                batch.owner() == &self.owner
                    && matches!(batch.role(), PaintRole::ImagePanel | PaintRole::FrozenPanel)
            }
            LayoutRole::Legend => batch.owner() == &self.owner && batch.role() == PaintRole::Legend,
            LayoutRole::SharedLegend => {
                batch.owner() == &self.owner && batch.role() == PaintRole::SharedLegend
            }
            LayoutRole::ReservedSlot
            | LayoutRole::AxisSpine
            | LayoutRole::VacantSlot
            | LayoutRole::Title
            | LayoutRole::Subtitle
            | LayoutRole::Caption
            | LayoutRole::ColumnHeader
            | LayoutRole::RowHeader
            | LayoutRole::RowTitle
            | LayoutRole::FacetStrip => false,
        }
    }

    pub(crate) fn text_decoration(
        owner: &PanelPath,
        role: LayoutRole,
        index: usize,
        bounds: PixelRect,
        placement: crate::render::backend::PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
        root_height: f64,
    ) -> Result<Self> {
        let mut node = Self::new(
            owner.clone(),
            role,
            Rect::from_panel(bounds, root_height)?,
            Some(RectRef::decoration(owner, role, index)),
        );
        node.measured = Some(plan.occupied_size());
        node.ink = if plan.style.paint.get_alpha() == 0.0 {
            InkExtent::Empty
        } else {
            crate::render::geometry::planned_text_ink_bounds(
                plan,
                placement.position,
                placement.anchor,
                placement.rotation,
                placement.origin,
                placement.reverse_lines,
            )
            .map(|ink| {
                Rect::from_panel(
                    PixelRect::new(ink.left, ink.right, ink.bottom, ink.top),
                    root_height,
                )
            })
            .transpose()?
            .map_or(InkExtent::Empty, InkExtent::Bounds)
        };
        if let Some(clip) = crate::layout::text::placement::paint_clip(placement, plan)? {
            if clip.width() > 0. && clip.height() > 0. {
                node.clips.push(Rect::from_panel(clip, root_height)?);
            }
        }
        Ok(node)
    }

    pub(crate) fn from_plot(
        plot: &crate::decorations::plan::MeasuredPlotPlan,
        source: &crate::builder::PlotDescription,
        allocated: Rect,
        root_height: f64,
    ) -> Result<Self> {
        use crate::layout::interior::MarkPayload;
        let owner = plot.panel_path.clone();
        let mut node = Self::new(
            owner.clone(),
            LayoutRole::Panel,
            allocated,
            Some(RectRef::panel(owner.clone())),
        );
        let marks = plot.result.marks.as_ref().expect("accepted plot has marks");
        match &marks.payload {
            MarkPayload::Matrix(payload) => {
                let variables = source
                    .matrix_variables()
                    .expect("accepted matrix variables");
                crate::data::source::reserve_source(
                    &mut node.children,
                    variables
                        .len()
                        .checked_mul(variables.len())
                        .ok_or_else(|| Error::Render("matrix report shape overflowed".into()))?,
                )?;
                for (index, allocation, area) in payload.layout_regions() {
                    let x = &variables.variables()[index % variables.len()].key;
                    let y = &variables.variables()[index / variables.len()].key;
                    node.children.push(Self::region(
                        owner.clone().matrix(x.clone(), y.clone()),
                        allocation,
                        area,
                        root_height,
                    )?);
                }
            }
            MarkPayload::Marginal(payload) => {
                for (region, area) in payload.layout_regions() {
                    node.children.push(Self::region(
                        owner.clone().marginal(region),
                        area,
                        area,
                        root_height,
                    )?);
                }
            }
            _ => node.children.push(Self::plot_area(
                owner.clone(),
                plot.result.layout.projection.panel_box(),
                root_height,
            )?),
        }
        let guide = match &marks.payload {
            MarkPayload::Matrix(payload) => payload.legend_draw(),
            MarkPayload::Heatmap(payload) => payload.legend_draw(),
            MarkPayload::Beeswarm(payload) => payload.legend_draw(),
            _ => None,
        };
        if let Some(guide) = guide {
            node.children
                .push(guide.report_node(&owner, root_height, false)?);
        }
        for rail in &plot.rails {
            let mut child = Self::new(
                owner.clone(),
                LayoutRole::ComponentRail,
                Rect::from_panel(rail.track, root_height)?,
                None,
            );
            child.measured = Some((rail.track.width(), rail.track.height()));
            node.children.push(child);
        }
        Ok(node)
    }

    fn region(
        owner: PanelPath,
        allocation: PixelRect,
        area: PixelRect,
        height: f64,
    ) -> Result<Self> {
        let mut node = Self::new(
            owner.clone(),
            LayoutRole::Panel,
            Rect::from_panel(allocation, height)?,
            Some(RectRef::panel(owner.clone())),
        );
        node.children.push(Self::plot_area(owner, area, height)?);
        Ok(node)
    }

    fn plot_area(owner: PanelPath, area: PixelRect, height: f64) -> Result<Self> {
        Ok(Self::new(
            owner.clone(),
            LayoutRole::PlotArea,
            Rect::from_panel(area, height)?,
            Some(RectRef::plot_area(owner)),
        ))
    }
}

pub(crate) fn append_inset_report_children(
    root: &crate::orchestrator::root::Root<'_>,
    plan: &crate::orchestrator::plan::MeasuredOwnedPlan,
    parent_id: &crate::orchestrator::registration::PlotOccurrenceId,
    parent_node: &mut LayoutNode,
    height: f64,
) -> Result<()> {
    let roots = plan.inset_roots_for(parent_id);
    if roots.is_empty() {
        return Ok(());
    }
    let mut built: std::collections::HashMap<usize, LayoutNode> = std::collections::HashMap::new();
    let mut stack: Vec<(usize, bool)> = Vec::new();
    crate::data::source::reserve_source(&mut stack, roots.len())?;
    for &index in roots.iter().rev() {
        crate::operation::check()?;
        stack.push((index, false));
    }
    while let Some((index, expanded)) = stack.pop() {
        crate::operation::checkpoint()?;
        let inset = plan.inset_plan(index);
        if !expanded {
            let additional = 1usize
                .checked_add(inset.children.len())
                .ok_or_else(|| Error::Render("inset report traversal depth overflowed".into()))?;
            crate::layout::fit::reserve_growth(
                &mut stack,
                additional,
                "inset report traversal stack",
            )?;
            stack.push((index, true));
            for &child in inset.children.iter().rev() {
                stack.push((child, false));
            }
            continue;
        }
        let registered = root.plot(&inset.plot.plot_id)?;
        let mut node = LayoutNode::from_plot(
            &inset.plot,
            registered.source,
            Rect::from_panel(inset.outer, height)?,
            height,
        )?;
        let owner = inset.plot.panel_path.clone();
        let legend_node = match &inset.legend {
            Some((_, legend)) => Some(legend.report_node(&owner, height, false)?),
            None => None,
        };
        let root_text_nodes = inset.frame.root_text.report_nodes(&owner, height)?;
        let additional = root_text_nodes
            .len()
            .checked_add(inset.children.len())
            .and_then(|n| n.checked_add(usize::from(legend_node.is_some())))
            .ok_or_else(|| Error::Render("inset report children overflowed".into()))?;
        if additional > 0 {
            crate::layout::fit::reserve_growth(
                &mut node.children,
                additional,
                "inset report children",
            )?;
        }
        if let Some(legend_node) = legend_node {
            node.children.push(legend_node);
        }
        node.children.extend(root_text_nodes);
        for &child in &inset.children {
            if let Some(child_node) = built.remove(&child) {
                node.children.push(child_node);
            }
        }
        crate::operation::check()?;
        built.try_reserve(1).map_err(|error| {
            Error::Render(format!("inset report node reservation: {error}").into())
        })?;
        built.insert(index, node);
    }
    if !roots.is_empty() {
        crate::layout::fit::reserve_growth(
            &mut parent_node.children,
            roots.len(),
            "inset report roots",
        )?;
    }
    for &index in roots {
        crate::operation::check()?;
        if let Some(node) = built.remove(&index) {
            parent_node.children.push(node);
        }
    }
    Ok(())
}

/// Occupancy state of one declared Canvas cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GridCellState {
    /// Ordinary undeclared space.
    Empty,
    /// An anchor with content.
    Filled,
    /// An anchor with a deliberate size reservation.
    Reserved,
    /// A declared fillable anchor without content.
    Vacant,
    /// A nonanchor cell occupied by a spanning owner.
    Covered,
}

/// One cell of the actual allocated Canvas grid.
#[derive(Debug, Clone, PartialEq)]
pub struct GridCellReport {
    pub(crate) row: usize,
    pub(crate) column: usize,
    pub(crate) state: GridCellState,
    pub(crate) anchor: Option<(usize, usize)>,
    pub(crate) slot: Option<PanelSlot>,
    pub(crate) allocated: Rect,
}

impl GridCellReport {
    /// Zero-based row.
    pub const fn row(&self) -> usize {
        self.row
    }

    /// Zero-based column.
    pub const fn column(&self) -> usize {
        self.column
    }

    /// Actual occupancy.
    pub const fn state(&self) -> GridCellState {
        self.state
    }

    /// The actual owning anchor, including for covered cells.
    pub const fn anchor(&self) -> Option<(usize, usize)> {
        self.anchor
    }

    /// Declaration of this cell if it is an anchor.
    pub fn slot(&self) -> Option<&PanelSlot> {
        self.slot.as_ref()
    }

    /// This cell's own track rectangle, independent of any spanning owner.
    pub const fn allocated(&self) -> Rect {
        self.allocated
    }
}

/// Frozen canonical topology of one Canvas level for path resolution.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrozenCanvasLevelInfo {
    pub(crate) prefix: PanelPath,
    pub(crate) cells: Vec<GridCellReport>,
    pub(crate) named_free: Vec<(std::sync::Arc<str>, usize)>,
}

/// Geometry of one successfully accepted native root.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutReport {
    viewport: Rect,
    root_padding: [f64; 4],
    root_paper: crate::Color,
    nodes: std::sync::Arc<[LayoutNode]>,
    grid_cells: std::sync::Arc<[GridCellReport]>,
    named_free_panels: std::sync::Arc<[(std::sync::Arc<str>, usize)]>,
    canvas_levels: std::sync::Arc<[FrozenCanvasLevelInfo]>,
    paint_order: std::sync::Arc<[PaintBatch]>,
    boundaries: std::sync::Arc<[BoundaryRef]>,
}

impl LayoutReport {
    pub(crate) fn new(
        viewport: Rect,
        root: LayoutNode,
        grid_cells: Vec<GridCellReport>,
        root_padding: [f64; 4],
        root_paper: crate::Color,
    ) -> Self {
        Self {
            viewport,
            root_padding,
            root_paper,
            nodes: std::sync::Arc::from([root]),
            grid_cells: grid_cells.into(),
            named_free_panels: std::sync::Arc::from([]),
            canvas_levels: std::sync::Arc::from([]),
            paint_order: std::sync::Arc::from([]),
            boundaries: std::sync::Arc::from([]),
        }
    }

    pub(crate) fn capture(
        root: &crate::orchestrator::root::Root<'_>,
        plan: &crate::orchestrator::plan::MeasuredOwnedPlan,
    ) -> Result<Self> {
        use crate::orchestrator::{plan::MeasuredRootContent, root::RootSource};
        let (width, viewport_height) = plan.size.dimensions()?;
        let (_, height) = plan.size.layout_dimensions()?;
        let viewport = Rect::new(0., 0., width, viewport_height)?;
        let mut node = LayoutNode::new(
            PanelPath::root(),
            LayoutRole::Viewport,
            viewport,
            Some(RectRef::viewport()),
        );
        let mut cells = Vec::new();
        let mut named_free_panels = Vec::new();
        let mut canvas_levels = Vec::new();
        match (&plan.content, root.source) {
            (MeasuredRootContent::Single { plot, legend }, RootSource::Plot(source)) => {
                let mut panel = LayoutNode::from_plot(
                    plot,
                    source,
                    Rect::from_panel(plot.selected.cell, height)?,
                    height,
                )?;
                if plot.result.decoration_mode == crate::spec::DecorationMode::Standard {
                    if let Some((_, guide)) = legend {
                        panel
                            .children
                            .push(guide.report_node(&plot.panel_path, height, false)?);
                    }
                }
                append_inset_report_children(root, plan, &plot.plot_id, &mut panel, height)?;
                node.children.push(panel);
            }
            (MeasuredRootContent::Facets(plan), RootSource::Plot(_)) => {
                node.children.push(plan.report_grid(root, height)?);
            }
            (MeasuredRootContent::Canvas(canvas_plan), RootSource::Canvas(source)) => {
                let scope = crate::canvas::CanvasScope::root(root);
                let (grid, free_nodes, grid_cells, levels) =
                    source.report_layout(scope, canvas_plan, height, plan)?;
                if let Some(grid) = grid {
                    node.children.push(grid);
                }
                node.children.extend(free_nodes);
                cells = grid_cells;
                named_free_panels = source.named_free_panels()?;
                canvas_levels = levels;
            }
            _ => {
                return Err(Error::Render(
                    "accepted layout does not match its native root".into(),
                ))
            }
        }
        node.children.extend(
            plan.frame
                .root_text
                .report_nodes(&PanelPath::root(), height)?,
        );
        let mut report = Self::new(
            viewport,
            node,
            cells,
            plan.frame.root_padding,
            plan.root_paint,
        );
        report.named_free_panels = named_free_panels.into();
        report.canvas_levels = canvas_levels.into();
        Ok(report)
    }

    /// The root's actual frozen viewport.
    pub const fn viewport(&self) -> Rect {
        self.viewport
    }

    pub(crate) const fn root_padding(&self) -> [f64; 4] {
        self.root_padding
    }

    pub(crate) const fn root_paper(&self) -> crate::Color {
        self.root_paper
    }

    /// The actual native layout tree.
    pub fn nodes(&self) -> &[LayoutNode] {
        &self.nodes
    }

    /// Declared root Canvas cells in row-major order, including holes and coverage.
    /// Empty for a standalone Plot.
    pub fn grid_cells(&self) -> &[GridCellReport] {
        &self.grid_cells
    }

    /// Actual closed drawing batches, in physical bottom-to-top paint order.
    pub fn paint_order(&self) -> &[PaintBatch] {
        &self.paint_order
    }

    /// Stable adjacent gaps in the actual closed native paint scope.
    pub fn boundaries(&self) -> &[BoundaryRef] {
        &self.boundaries
    }

    pub(crate) fn accept_paint(&mut self, mut batches: Vec<PaintBatch>) -> Result<()> {
        batches.sort_by_key(|batch| (batch.buffer, batch.range.start));
        for pair in batches.windows(2) {
            if pair[0].buffer == pair[1].buffer && pair[0].range.end > pair[1].range.start {
                return Err(Error::Render("native paint batches overlap".into()));
            }
        }
        let mut counts = std::collections::HashMap::new();
        counts.try_reserve(batches.len()).map_err(|error| {
            Error::Render(format!("paint identity reservation: {error}").into())
        })?;
        for batch in &batches {
            *counts.entry(batch.reference()).or_insert(0usize) += 1;
        }
        let unique = |batch: &PaintBatch| counts.get(batch.reference()) == Some(&1);
        let mut boundaries = Vec::new();
        crate::data::source::reserve_source(&mut boundaries, batches.len().saturating_add(1))?;
        if let Some(first) = batches.first().filter(|batch| unique(batch)) {
            boundaries.push(BoundaryRef::between(None, Some(first)));
        }
        for pair in batches.windows(2) {
            if unique(&pair[0]) && unique(&pair[1]) {
                boundaries.push(BoundaryRef::between(Some(&pair[0]), Some(&pair[1])));
            }
        }
        if let Some(last) = batches.last().filter(|batch| unique(batch)) {
            boundaries.push(BoundaryRef::between(Some(last), None));
        }
        drop(counts);
        let mut owners = std::collections::HashMap::new();
        for (index, batch) in batches.iter().enumerate() {
            let steps = batch.owner().steps();
            for depth in 0..=steps.len() {
                owners.try_reserve(1).map_err(|error| {
                    Error::Render(format!("paint owner reservation: {error}").into())
                })?;
                let indices = owners
                    .entry(PanelPath::from_steps(&steps[..depth]))
                    .or_insert_with(Vec::new);
                crate::data::source::reserve_source(indices, 1)?;
                indices.push(index);
            }
        }
        for node in std::sync::Arc::make_mut(&mut self.nodes) {
            node.accept_paint(&batches, &owners)?;
        }
        self.paint_order = batches.into();
        self.boundaries = boundaries.into();
        Ok(())
    }

    pub(crate) fn canonical_panel(&self, panel: &PanelPath) -> Result<PanelPath> {
        let steps = panel.steps();
        let mut out: Vec<PanelStep> = Vec::new();
        out.try_reserve(steps.len()).map_err(|error| {
            Error::Render(format!("canonical panel path reservation: {error}").into())
        })?;
        let mut prefix = PanelPath::root();
        let mut index = 0usize;
        while index < steps.len() {
            let Some(level) = self
                .canvas_levels
                .iter()
                .find(|level| level.prefix == prefix)
            else {
                out.extend_from_slice(&steps[index..]);
                break;
            };
            match &steps[index] {
                PanelStep::Cell(row, column) => {
                    if let Some(cell) = level
                        .cells
                        .iter()
                        .find(|cell| cell.row == *row && cell.column == *column)
                    {
                        if cell.state == GridCellState::Covered {
                            let (r, c) = cell.anchor.expect("covered cell has an anchor");
                            return Err(Error::Data(
                                format!(
                                    "Canvas cell ({row}, {column}) is covered by anchor ({r}, {c})"
                                )
                                .into(),
                            ));
                        }
                    }
                    out.push(PanelStep::Cell(*row, *column));
                }
                PanelStep::Named(name) => {
                    let resolved = if let Some(cell) = level.cells.iter().find(|cell| {
                        cell.slot.as_ref().and_then(PanelSlot::name) == Some(name.as_str())
                    }) {
                        PanelStep::Cell(cell.row, cell.column)
                    } else if let Some(&(_, decl_id)) = level
                        .named_free
                        .iter()
                        .find(|(panel_name, _)| panel_name.as_ref() == name.as_str())
                    {
                        PanelStep::Free(decl_id)
                    } else {
                        return Err(Error::Data(crate::errors::Diagnostic::new(
                            crate::errors::DiagnosticKind::UnknownKey {
                                key: Some(crate::data::RawKey::from(name.as_str())),
                            },
                            format!("frozen Canvas has no panel named {name:?}"),
                        )));
                    };
                    out.push(resolved);
                }
                PanelStep::Free(id) => out.push(PanelStep::Free(*id)),
                _ => {
                    out.extend_from_slice(&steps[index..]);
                    break;
                }
            }
            prefix = PanelPath::from_steps(&out);
            index += 1;
        }
        Ok(PanelPath::from_steps(&out))
    }

    fn check_slot_coverage(&self, owner: &PanelPath, row: usize, column: usize) -> Result<()> {
        let cells = self
            .canvas_levels
            .iter()
            .find(|level| level.prefix == *owner)
            .map(|level| level.cells.as_slice())
            .or_else(|| owner.is_root().then_some(self.grid_cells.as_ref()));
        if let Some(cell) = cells.and_then(|cells| {
            cells
                .iter()
                .find(|cell| cell.row == row && cell.column == column)
        }) {
            if cell.state == GridCellState::Covered {
                let (r, c) = cell.anchor.expect("covered cell has an anchor");
                return Err(Error::Data(
                    format!("Canvas cell ({row}, {column}) is covered by anchor ({r}, {c})").into(),
                ));
            }
        }
        Ok(())
    }

    /// Resolve a reference against this exact accepted layout. Names resolve
    /// within the frozen grid; an edited later configuration cannot affect it.
    pub fn rect(&self, reference: &RectRef) -> Result<Rect> {
        let reference = match &reference.0 {
            RefKind::Slot { owner, row, column } => {
                let canonical = self.canonical_panel(owner)?;
                self.check_slot_coverage(&canonical, *row, *column)?;
                RectRef::slot_in(canonical, *row, *column)
            }
            RefKind::Panel(panel) => RectRef::panel(self.canonical_panel(panel)?),
            RefKind::PlotArea(panel) => RectRef::plot_area(self.canonical_panel(panel)?),
            RefKind::Decoration(panel, role, index) => {
                RectRef::decoration(&self.canonical_panel(panel)?, *role, *index)
            }
            RefKind::Viewport => reference.clone(),
        };
        self.nodes
            .iter()
            .find_map(|node| node.find(&reference))
            .ok_or_else(|| {
                Error::Data(format!("no actual allocated rectangle for {reference:?}").into())
            })
    }
}
