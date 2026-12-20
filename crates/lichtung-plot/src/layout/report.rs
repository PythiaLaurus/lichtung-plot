//! Read-only geometry retained from the accepted native layout.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::paint::{PaintBoundaries, PaintCut};
use crate::layout::{
    BoundaryRef, PaintBatch, PaintRole, PanelPath, PanelSlot, PanelStep, PixelRect,
};
use crate::{Error, Result};

fn covered_cell_error(row: usize, column: usize, anchor: (usize, usize)) -> Error {
    let (r, c) = anchor;
    Error::Data(format!("Canvas cell ({row}, {column}) is covered by anchor ({r}, {c})").into())
}

fn unknown_frozen_panel(name: &str) -> Error {
    Error::Data(crate::errors::Diagnostic::new(
        crate::errors::DiagnosticKind::UnknownKey {
            key: Some(crate::data::RawKey::from(name)),
        },
        format!("frozen Canvas has no panel named {name:?}"),
    ))
}

fn reserve_index_map<K: std::hash::Hash + Eq, V>(
    map: &mut HashMap<K, V>,
    owner: &str,
) -> Result<()> {
    if map.len() < map.capacity() {
        return Ok(());
    }
    crate::operation::checkpoint()?;
    map.try_reserve(1)
        .map_err(|error| Error::Render(format!("{owner} reservation: {error}").into()))
}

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

    /// The panel path when this selector addresses an actual panel rectangle.
    pub(crate) fn panel_path(&self) -> Option<&PanelPath> {
        match &self.0 {
            RefKind::Panel(path) => Some(path),
            _ => None,
        }
    }

    /// Visit every panel path referenced by this rectangle selector.
    pub(crate) fn visit_panel_paths(&self, visit: &mut impl FnMut(&PanelPath)) {
        match &self.0 {
            RefKind::Viewport => {}
            RefKind::Slot { owner, .. } => visit(owner),
            RefKind::Panel(path) | RefKind::PlotArea(path) | RefKind::Decoration(path, ..) => {
                visit(path);
            }
        }
    }

    pub(crate) fn canonical_paths(
        &self,
        canonical: &impl Fn(&PanelPath) -> Result<PanelPath>,
    ) -> Result<Self> {
        Ok(Self(match &self.0 {
            RefKind::Viewport => RefKind::Viewport,
            RefKind::Slot { owner, row, column } => RefKind::Slot {
                owner: canonical(owner)?,
                row: *row,
                column: *column,
            },
            RefKind::Panel(path) => RefKind::Panel(canonical(path)?),
            RefKind::PlotArea(path) => RefKind::PlotArea(canonical(path)?),
            RefKind::Decoration(path, role, index) => {
                RefKind::Decoration(canonical(path)?, *role, *index)
            }
        }))
    }

    pub(crate) fn prefixed(&self, prefix: &PanelPath) -> Self {
        if prefix.is_root() {
            return self.clone();
        }
        match &self.0 {
            RefKind::Viewport => self.clone(),
            RefKind::Slot { owner, row, column } => Self(RefKind::Slot {
                owner: prefix.prefixed(owner),
                row: *row,
                column: *column,
            }),
            RefKind::Panel(path) => Self(RefKind::Panel(prefix.prefixed(path))),
            RefKind::PlotArea(path) => Self(RefKind::PlotArea(prefix.prefixed(path))),
            RefKind::Decoration(path, role, index) => {
                Self(RefKind::Decoration(prefix.prefixed(path), *role, *index))
            }
        }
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
    /// An authored or automatically numbered panel identifier.
    PanelTag,
    /// Measured plot or root title.
    Title,
    /// Measured plot or root subtitle.
    Subtitle,
    /// Measured plot or root caption.
    Caption,
    /// A Canvas-wide horizontal axis title.
    XLabel,
    /// A Canvas-wide vertical axis title.
    YLabel,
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

type PanelMeasurements = [Option<(crate::units::Unit, Option<super::RawWindow>)>; 2];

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
    tag: Option<std::sync::Arc<crate::Text>>,
    significance: Box<[super::SignificanceComparison]>,
    measurements: Option<Box<PanelMeasurements>>,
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
            tag: None,
            significance: Box::default(),
            measurements: None,
        }
    }

    /// Effective horizontal display unit captured at this scientific panel.
    #[must_use]
    pub fn x_unit(&self) -> Option<&crate::units::Unit> {
        Some(&self.measurements.as_ref()?[0].as_ref()?.0)
    }

    /// Effective vertical display unit captured at this scientific panel.
    #[must_use]
    pub fn y_unit(&self) -> Option<&crate::units::Unit> {
        Some(&self.measurements.as_ref()?[1].as_ref()?.0)
    }

    /// Explicit horizontal limits in the frozen horizontal display unit.
    #[must_use]
    pub fn x_physical_limits(&self) -> Option<(f64, f64)> {
        self.measurements.as_ref()?[0]
            .as_ref()?
            .1
            .map(super::RawWindow::pair)
    }

    /// Explicit vertical limits in the frozen vertical display unit.
    #[must_use]
    pub fn y_physical_limits(&self) -> Option<(f64, f64)> {
        self.measurements.as_ref()?[1]
            .as_ref()?
            .1
            .map(super::RawWindow::pair)
    }

    /// Actual native panel address.
    pub fn owner(&self) -> &PanelPath {
        &self.owner
    }

    /// Selected identifier on a panel tag node. Its owner is the actual panel path.
    pub fn panel_tag(&self) -> Option<&crate::Text> {
        self.tag.as_deref()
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

    /// Pairwise comparisons for this panel, including omitted results, in
    /// original declaration order. Other nodes have an empty slice.
    pub fn significance(&self) -> &[super::SignificanceComparison] {
        &self.significance
    }

    /// Child layout nodes in their actual layout order.
    pub fn children(&self) -> &[Self] {
        &self.children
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
                | LayoutRole::PanelTag
                | LayoutRole::XLabel
                | LayoutRole::YLabel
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
                batch.owner() == &self.owner
                    && matches!(
                        batch.role(),
                        PaintRole::Annotation
                            | PaintRole::Body
                            | PaintRole::RootProse
                            | PaintRole::Axes
                            | PaintRole::TextPanel
                            | PaintRole::Legend
                            | PaintRole::ImagePanel
                            | PaintRole::FrozenPanel
                    )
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
            | LayoutRole::PanelTag
            | LayoutRole::XLabel
            | LayoutRole::YLabel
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
        let clip = crate::layout::text::placement::paint_clip(placement, plan)?;
        let body = if plan.frame.is_some() {
            crate::render::geometry::text_body_ink(plan, placement)
        } else if plan.style.paint.get_alpha() == 0.0 {
            None
        } else {
            crate::render::geometry::planned_text_ink_bounds(
                plan,
                placement.position,
                placement.anchor,
                placement.rotation,
                placement.origin,
                placement.reverse_lines,
            )
        };
        node.ink = body
            .map(|ink| {
                Rect::from_panel(
                    PixelRect::new(ink.left, ink.right, ink.bottom, ink.top),
                    root_height,
                )
            })
            .transpose()?
            .map_or(InkExtent::Empty, InkExtent::Bounds);
        if let Some(clip) = clip {
            if clip.width() <= 0. || clip.height() <= 0. {
                node.ink = InkExtent::Empty;
                return Ok(node);
            }
            node.clips.push(Rect::from_panel(clip, root_height)?);
        }
        if let Some(frame) = &plan.frame {
            node.ink = node.ink.union(frame.page_ink(
                plan,
                placement,
                root_height,
                node.clips.first().copied(),
            )?);
        }
        Ok(node)
    }

    pub(crate) fn from_plot(
        plot: &crate::decorations::plan::MeasuredPlotPlan,
        borrowed_rails: &[crate::canvas::plot_rail::PlotRailPlan],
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
        if source
            .payload
            .axes
            .iter()
            .any(|axis| axis.effective_unit().is_some())
        {
            node.measurements = Some(Box::new(source.payload.axes.each_ref().map(|axis| {
                axis.effective_unit()
                    .cloned()
                    .map(|unit| (unit, axis.window))
            })));
        }
        for (index, (plan, text)) in plot
            .result
            .panel_text
            .iter()
            .filter_map(|plan| plan.tag.as_ref().map(|text| (plan, text)))
            .enumerate()
        {
            let mut tag = Self::text_decoration(
                &owner,
                LayoutRole::PanelTag,
                index,
                plan.bounds,
                plan.placement,
                &plan.text_plan,
                root_height,
            )?;
            tag.tag = Some(text.clone());
            crate::layout::fit::reserve_growth(&mut node.children, 1, "panel tag report")?;
            node.children.push(tag);
        }
        if let Some(plan) = &plot.result.significance {
            node.significance = plan.report(source, root_height)?;
        }
        let marks = plot.result.marks.as_ref().expect("accepted plot has marks");
        match &marks.payload {
            MarkPayload::Matrix(payload) => node.matrix_regions(payload, source, root_height)?,
            MarkPayload::Marginal(payload) => {
                for (region, area) in payload.layout_regions() {
                    let mut strip =
                        Self::region(owner.clone().marginal(region), area, area, root_height)?;
                    // The second strip coordinate is a normalized amplitude.
                    if let Some(axes) = &node.measurements {
                        let mut axes = axes.clone();
                        match region {
                            super::MarginalRegion::Top => axes[1] = None,
                            super::MarginalRegion::Right => axes[0] = None,
                            super::MarginalRegion::Joint => {}
                        }
                        strip.measurements = Some(axes);
                    }
                    node.children.push(strip);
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
        let mut borrowed = borrowed_rails.iter();
        for rail in &plot.rails {
            let child =
                rail.panel(&mut borrowed)?
                    .report_node(&rail.owner, rail.track, root_height)?;
            node.children.push(child);
        }
        Ok(node)
    }

    fn matrix_regions(
        &mut self,
        payload: &crate::plots::matrix::MatrixPayload,
        source: &crate::builder::PlotDescription,
        root_height: f64,
    ) -> Result<()> {
        let variables = source
            .matrix_variables()
            .expect("accepted matrix variables");
        let regions = payload.layout_regions();
        for ([column, row], allocation, area, density_unit) in regions {
            crate::layout::fit::reserve_growth(&mut self.children, 1, "Matrix layout region")?;
            let x = &variables.variables()[column].key;
            let y = &variables.variables()[row].key;
            let mut cell = Self::region(
                self.owner.clone().matrix(x.clone(), y.clone()),
                allocation,
                area,
                root_height,
            )?;
            let [horizontal, mut vertical] =
                [column, row].map(|i| source.matrix_display(&variables.variables()[i]).cloned());
            if column == row && source.matrix_density(column) {
                vertical = density_unit.cloned();
            }
            if horizontal.is_some() || vertical.is_some() {
                cell.measurements = Some(Box::new(
                    [horizontal, vertical].map(|u| u.map(|u| (u, None))),
                ));
            }
            self.children.push(cell);
        }
        Ok(())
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

    pub(crate) fn axis_panel(
        owner: &PanelPath,
        allocated: Rect,
        root_height: f64,
        plan: Option<&crate::layout::panel::AxisPanelPlan>,
    ) -> crate::Result<Self> {
        let mut node = LayoutNode::new(
            owner.clone(),
            LayoutRole::AxisPanel,
            allocated,
            Some(RectRef::panel(owner.clone())),
        );
        if let Some(plan) = plan {
            let mut spine = LayoutNode::new(
                owner.clone(),
                LayoutRole::AxisSpine,
                Rect::from_panel(plan.spine(), root_height)?,
                Some(RectRef::decoration(owner, LayoutRole::AxisSpine, 0)),
            );
            spine.ink = plan
                .spine_ink()
                .map(|r| Rect::from_panel(r, root_height))
                .transpose()?
                .map_or(InkExtent::Empty, InkExtent::Bounds);
            node.children.push(spine);
        }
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

fn append_inset_node(
    parent: &mut LayoutNode,
    inset: &crate::orchestrator::insets::MeasuredInsetPlan,
    node: LayoutNode,
) -> Result<()> {
    let target = if let Some((path, _)) = &inset.native_parent {
        parent
            .children
            .iter_mut()
            .find(|n| &n.owner == path && n.role == LayoutRole::Panel)
            .ok_or_else(|| Error::Render(format!("missing inset region {path:?}").into()))?
    } else {
        parent
    };
    crate::layout::fit::reserve_growth(&mut target.children, 1, "inset report children")?;
    target.children.push(node);
    Ok(())
}

pub(crate) fn append_inset_report_children(
    root: &crate::orchestrator::root::Root<'_>,
    plan: &crate::orchestrator::plan::MeasuredOwnedPlan,
    parent_id: &crate::orchestrator::registration::PlotOccurrenceId,
    parent_node: &mut LayoutNode,
    height: f64,
) -> Result<()> {
    use crate::orchestrator::plan::MeasuredRootContent;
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
            for &(_, child) in inset.children.iter().rev() {
                stack.push((child, false));
            }
            continue;
        }
        let outer = Rect::from_panel(inset.outer, height)?;
        // Children are in producer order, irrespective of holes in the grid.
        let mut children = inset.children.iter().peekable();
        let mut append = |producer: usize, node: &mut LayoutNode| -> Result<()> {
            while let Some(&(_, child)) = children.next_if(|(owner, _)| *owner == producer) {
                crate::operation::check()?;
                append_inset_node(
                    node,
                    plan.inset_plan(child),
                    built.remove(&child).expect("measured inset child"),
                )?;
            }
            Ok(())
        };
        let node = match &inset.content {
            MeasuredRootContent::Single { plot, legend } => {
                let registered = root.plot(&plot.plot_id)?;
                let mut node = LayoutNode::from_plot(
                    plot,
                    &inset.borrowed_rails,
                    registered.source,
                    outer,
                    height,
                )?;
                if let Some((_, legend)) = legend {
                    node.children
                        .push(legend.report_node(&plot.panel_path, height, false)?);
                }
                node.children.extend(
                    inset
                        .frame
                        .root_text
                        .report_nodes(&plot.panel_path, height)?,
                );
                append(0, &mut node)?;
                node
            }
            MeasuredRootContent::Facets(grid) => {
                let owner = &grid.inset_topology(root)?.owner;
                let mut node = LayoutNode::new(
                    owner.clone(),
                    LayoutRole::Panel,
                    outer,
                    Some(RectRef::panel(owner.clone())),
                );
                node.children.push(grid.report_with(root, height, append)?);
                node.children
                    .extend(inset.frame.root_text.report_nodes(owner, height)?);
                node
            }
            MeasuredRootContent::Table(_) | MeasuredRootContent::Canvas(_) => {
                unreachable!("Plot inset")
            }
        };
        crate::operation::check()?;
        built.try_reserve(1).map_err(|error| {
            Error::Render(format!("inset report node reservation: {error}").into())
        })?;
        built.insert(index, node);
    }
    for &index in roots {
        crate::operation::check()?;
        if let Some(node) = built.remove(&index) {
            append_inset_node(parent_node, plan.inset_plan(index), node)?;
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

/// One captured placement free-item report node supplied by the lifecycle.
#[derive(Debug, Clone)]
pub(crate) struct CapturedCanvasFreeNode {
    pub(crate) level_id: usize,
    pub(crate) order: usize,
    pub(crate) owner: PanelPath,
    pub(crate) role: LayoutRole,
    pub(crate) frame: Rect,
    pub(crate) guide: Option<LayoutNode>,
}

/// Frozen canonical topology of one Canvas level for path resolution.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrozenCanvasLevelInfo {
    pub(crate) prefix: PanelPath,
    pub(crate) cells: Vec<GridCellReport>,
    pub(crate) named_free: Vec<(std::sync::Arc<str>, usize)>,
}

#[derive(Debug, Default)]
struct PathLevelIndex {
    covered: HashMap<(usize, usize), (usize, usize)>,
    names: HashMap<String, PanelStep>,
}

#[derive(Debug, Default)]
struct PathTrieNode {
    level: Option<usize>,
    children: HashMap<PanelStep, usize>,
}

#[derive(Debug, Default)]
struct LayoutPathIndex {
    levels: Vec<PathLevelIndex>,
    trie: Vec<PathTrieNode>,
    root_grid_covered: HashMap<(usize, usize), (usize, usize)>,
}

impl LayoutPathIndex {
    fn new(canvas_levels: &[FrozenCanvasLevelInfo], grid_cells: &[GridCellReport]) -> Result<Self> {
        crate::operation::checkpoint()?;
        let mut levels = Vec::new();
        crate::layout::fit::reserve(&mut levels, canvas_levels.len(), "layout path levels")?;
        let mut trie = Vec::new();
        crate::layout::fit::reserve_growth(&mut trie, 1, "layout path trie nodes")?;
        trie.push(PathTrieNode::default());
        for (level_index, level) in canvas_levels.iter().enumerate() {
            crate::operation::checkpoint()?;
            let mut covered = HashMap::new();
            let mut names = HashMap::new();
            for cell in &level.cells {
                crate::operation::checkpoint()?;
                if cell.state == GridCellState::Covered {
                    let anchor = cell.anchor.expect("covered cell has an anchor");
                    reserve_index_map(&mut covered, "layout covered cell index")?;
                    covered.entry((cell.row, cell.column)).or_insert(anchor);
                }
                if let Some(name) = cell.slot.as_ref().and_then(PanelSlot::name) {
                    if !names.contains_key(name) {
                        reserve_index_map(&mut names, "layout panel name index")?;
                        let key = crate::data::source::copy_source_string(name)?;
                        names.insert(key, PanelStep::Cell(cell.row, cell.column));
                    }
                }
            }
            for (name, decl_id) in &level.named_free {
                crate::operation::checkpoint()?;
                if !names.contains_key(name.as_ref()) {
                    reserve_index_map(&mut names, "layout panel name index")?;
                    let key = crate::data::source::copy_source_string(name)?;
                    names.insert(key, PanelStep::Free(*decl_id));
                }
            }
            levels.push(PathLevelIndex { covered, names });

            let mut node = 0usize;
            for step in level.prefix.steps() {
                crate::operation::checkpoint()?;
                let existing = trie
                    .get(node)
                    .and_then(|entry| entry.children.get(step))
                    .copied();
                let child = if let Some(child) = existing {
                    child
                } else {
                    reserve_index_map(&mut trie[node].children, "layout path trie children")?;
                    crate::layout::fit::reserve_growth(&mut trie, 1, "layout path trie nodes")?;
                    let child = trie.len();
                    trie.push(PathTrieNode::default());
                    trie[node].children.insert(step.try_clone()?, child);
                    child
                };
                node = child;
            }
            if trie[node].level.is_none() {
                trie[node].level = Some(level_index);
            }
        }

        let mut root_grid_covered = HashMap::new();
        if trie.first().and_then(|node| node.level).is_none() {
            for cell in grid_cells {
                crate::operation::checkpoint()?;
                if cell.state == GridCellState::Covered {
                    let anchor = cell.anchor.expect("covered cell has an anchor");
                    reserve_index_map(&mut root_grid_covered, "layout root grid coverage index")?;
                    root_grid_covered
                        .entry((cell.row, cell.column))
                        .or_insert(anchor);
                }
            }
        }
        Ok(Self {
            levels,
            trie,
            root_grid_covered,
        })
    }

    fn level_at(&self, path: &PanelPath) -> Option<usize> {
        let mut node = 0usize;
        for step in path.steps() {
            node = *self.trie.get(node)?.children.get(step)?;
        }
        self.trie.get(node)?.level
    }
}

#[derive(Debug, Default)]
struct OwnerRects {
    panel: Option<Rect>,
    plot_area: Option<Rect>,
    slots: HashMap<(usize, usize), Rect>,
    decorations: HashMap<(LayoutRole, usize), Rect>,
}

impl OwnerRects {
    fn insert_slot(&mut self, row: usize, column: usize, rect: Rect) -> Result<()> {
        if !self.slots.contains_key(&(row, column)) {
            reserve_index_map(&mut self.slots, "layout slot rectangle index")?;
            self.slots.insert((row, column), rect);
        }
        Ok(())
    }

    fn insert_decoration(&mut self, role: LayoutRole, index: usize, rect: Rect) -> Result<()> {
        if !self.decorations.contains_key(&(role, index)) {
            reserve_index_map(&mut self.decorations, "layout decoration rectangle index")?;
            self.decorations.insert((role, index), rect);
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct RectLookupIndex {
    viewport: Option<Rect>,
    owners: HashMap<PanelPath, OwnerRects>,
}

impl RectLookupIndex {
    fn owner_mut(&mut self, owner: &PanelPath) -> Result<&mut OwnerRects> {
        if !self.owners.contains_key(owner) {
            reserve_index_map(&mut self.owners, "layout rectangle owner index")?;
            let key = owner.try_clone()?;
            self.owners.insert(key, OwnerRects::default());
        }
        self.owners
            .get_mut(owner)
            .ok_or_else(|| Error::Render("layout rectangle owner index is missing".into()))
    }

    fn build(nodes: &[LayoutNode]) -> Result<Self> {
        crate::operation::checkpoint()?;
        let mut index = Self::default();
        let mut stack: Vec<&LayoutNode> = Vec::new();
        crate::layout::fit::reserve(
            &mut stack,
            nodes.len().max(1),
            "layout rectangle index traversal",
        )?;
        for node in nodes.iter().rev() {
            stack.push(node);
        }
        while let Some(node) = stack.pop() {
            crate::operation::checkpoint()?;
            if let Some(reference) = node.rect_ref.as_ref() {
                match &reference.0 {
                    RefKind::Viewport => {
                        index.viewport.get_or_insert(node.allocated);
                    }
                    RefKind::Slot { owner, row, column } => {
                        index
                            .owner_mut(owner)?
                            .insert_slot(*row, *column, node.allocated)?;
                    }
                    RefKind::Panel(owner) => {
                        index.owner_mut(owner)?.panel.get_or_insert(node.allocated);
                    }
                    RefKind::PlotArea(owner) => {
                        index
                            .owner_mut(owner)?
                            .plot_area
                            .get_or_insert(node.allocated);
                    }
                    RefKind::Decoration(owner, role, decoration) => {
                        index.owner_mut(owner)?.insert_decoration(
                            *role,
                            *decoration,
                            node.allocated,
                        )?;
                    }
                }
            }
            for child in node.children.iter().rev() {
                crate::operation::checkpoint()?;
                if stack.len() == stack.capacity() {
                    let additional = stack.len().max(1);
                    crate::layout::fit::reserve_growth(
                        &mut stack,
                        additional,
                        "layout rectangle index traversal",
                    )?;
                }
                stack.push(child);
            }
        }
        Ok(index)
    }

    fn panel(&self, owner: &PanelPath) -> Option<Rect> {
        self.owners.get(owner)?.panel
    }

    fn plot_area(&self, owner: &PanelPath) -> Option<Rect> {
        self.owners.get(owner)?.plot_area
    }

    fn slot(&self, owner: &PanelPath, row: usize, column: usize) -> Option<Rect> {
        self.owners.get(owner)?.slots.get(&(row, column)).copied()
    }

    fn decoration(&self, owner: &PanelPath, role: LayoutRole, index: usize) -> Option<Rect> {
        self.owners
            .get(owner)?
            .decorations
            .get(&(role, index))
            .copied()
    }
}

#[derive(Debug, Default)]
struct LayoutReportIndex {
    paths: OnceLock<LayoutPathIndex>,
    rects: OnceLock<RectLookupIndex>,
}

/// Geometry of one successfully accepted native root.
pub struct LayoutReport {
    pub(crate) label_repels: Arc<[super::LabelRepelReport]>,
    viewport: Rect,
    root_padding: [f64; 4],
    root_paper: crate::Color,
    nodes: std::sync::Arc<[LayoutNode]>,
    grid_cells: std::sync::Arc<[GridCellReport]>,
    named_free_panels: std::sync::Arc<[(std::sync::Arc<str>, usize)]>,
    canvas_levels: std::sync::Arc<[FrozenCanvasLevelInfo]>,
    axis_collections: Option<Arc<Vec<super::AxisCollection>>>,
    paint_order: std::sync::Arc<[PaintBatch]>,
    boundaries: Arc<PaintBoundaries>,
    index: Arc<LayoutReportIndex>,
}

impl Clone for LayoutReport {
    fn clone(&self) -> Self {
        Self {
            label_repels: Arc::clone(&self.label_repels),
            viewport: self.viewport,
            root_padding: self.root_padding,
            root_paper: self.root_paper,
            nodes: Arc::clone(&self.nodes),
            grid_cells: Arc::clone(&self.grid_cells),
            named_free_panels: Arc::clone(&self.named_free_panels),
            canvas_levels: Arc::clone(&self.canvas_levels),
            axis_collections: self.axis_collections.clone(),
            paint_order: Arc::clone(&self.paint_order),
            boundaries: Arc::clone(&self.boundaries),
            index: Arc::clone(&self.index),
        }
    }
}

impl PartialEq for LayoutReport {
    fn eq(&self, other: &Self) -> bool {
        self.label_repels == other.label_repels
            && self.viewport == other.viewport
            && self.root_padding == other.root_padding
            && self.root_paper == other.root_paper
            && self.nodes == other.nodes
            && self.grid_cells == other.grid_cells
            && self.named_free_panels == other.named_free_panels
            && self.canvas_levels == other.canvas_levels
            && self.axis_collections == other.axis_collections
            && self.paint_order == other.paint_order
            && self.boundaries == other.boundaries
    }
}

#[expect(
    clippy::missing_fields_in_debug,
    reason = "the lazy read-only query index is not observable layout state"
)]
impl std::fmt::Debug for LayoutReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut report = formatter.debug_struct("LayoutReport");
        report
            .field("label_repels", &self.label_repels)
            .field("viewport", &self.viewport)
            .field("root_padding", &self.root_padding)
            .field("root_paper", &self.root_paper)
            .field("nodes", &self.nodes)
            .field("grid_cells", &self.grid_cells)
            .field("named_free_panels", &self.named_free_panels)
            .field("canvas_levels", &self.canvas_levels);
        if let Some(groups) = &self.axis_collections {
            report.field("axis_collections", groups);
        }
        report
            .field("paint_order", &self.paint_order)
            .field("boundaries", &self.boundaries())
            .finish()
    }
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
            label_repels: Arc::default(),
            nodes: std::sync::Arc::from([root]),
            grid_cells: grid_cells.into(),
            named_free_panels: std::sync::Arc::from([]),
            canvas_levels: std::sync::Arc::from([]),
            axis_collections: None,
            paint_order: std::sync::Arc::from([]),
            boundaries: Arc::default(),
            index: Arc::default(),
        }
    }

    pub(crate) fn capture(
        root: &crate::orchestrator::root::Root<'_>,
        plan: &crate::orchestrator::plan::MeasuredOwnedPlan,
        captured_free_nodes: &[CapturedCanvasFreeNode],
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
            (MeasuredRootContent::Table(_), RootSource::Plot(_)) => {
                node.children.push(LayoutNode::new(
                    PanelPath::root(),
                    LayoutRole::Panel,
                    Rect::from_panel(plan.frame.panel_box, height)?,
                    Some(RectRef::panel(PanelPath::root())),
                ));
            }
            (MeasuredRootContent::Single { plot, legend }, RootSource::Plot(source)) => {
                let mut panel = LayoutNode::from_plot(
                    plot,
                    &[],
                    source,
                    Rect::from_panel(plot.selected.cell, height)?,
                    height,
                )?;
                if plot.result.decoration_mode != crate::spec::DecorationMode::SelfManaged {
                    if let Some((_, guide)) = legend {
                        panel
                            .children
                            .push(guide.report_node(&plot.panel_path, height, false)?);
                    }
                }
                append_inset_report_children(root, plan, &plot.plot_id, &mut panel, height)?;
                node.children.push(panel);
            }
            (MeasuredRootContent::Facets(grid), RootSource::Plot(_)) => {
                node.children.push(grid.report_grid(root, plan, height)?);
            }
            (MeasuredRootContent::Canvas(canvas_plan), RootSource::Canvas(source)) => {
                let scope = crate::canvas::CanvasScope::root(root);
                let (grid, free_nodes, grid_cells, levels) =
                    source.report_layout(scope, canvas_plan, height, plan, captured_free_nodes)?;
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
        if let MeasuredRootContent::Canvas(canvas) = &plan.content {
            report.axis_collections = canvas.axis_collections();
        }
        report.named_free_panels = named_free_panels.into();
        report.canvas_levels = canvas_levels.into();
        Ok(report)
    }

    /// Accepted observation-label placements and suppressions in member order.
    pub fn label_repels(&self) -> &[super::LabelRepelReport] {
        &self.label_repels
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
    /// Independent facets report only occupied cells with their physical coordinates.
    /// Empty for a standalone Plot.
    pub fn grid_cells(&self) -> &[GridCellReport] {
        &self.grid_cells
    }

    /// Actual connected primary-axis collections, including nested Canvases.
    pub fn axis_collections(&self) -> &[super::AxisCollection] {
        self.axis_collections.as_deref().map_or(&[], Vec::as_slice)
    }

    /// Actual closed drawing batches, in physical bottom-to-top paint order.
    pub fn paint_order(&self) -> &[PaintBatch] {
        &self.paint_order
    }

    /// Stable adjacent gaps in the actual closed native paint scope.
    pub fn boundaries(&self) -> &[BoundaryRef] {
        &self.boundaries.references
    }

    pub(crate) fn resolve_boundary(&self, boundary: &BoundaryRef) -> Result<PaintCut> {
        self.boundaries.resolve(boundary)
    }

    /// Attach final guide frames without rebuilding the accepted scientific
    /// report. Placement targets may already have populated its lookup index.
    pub(crate) fn attach_floating_guides(
        &mut self,
        mut frames: std::collections::HashMap<PanelPath, Vec<LayoutNode>>,
    ) -> Result<()> {
        if frames.is_empty() {
            return Ok(());
        }
        let nodes = Arc::get_mut(&mut self.nodes)
            .ok_or_else(|| Error::Render("floating guide report already published".into()))?;
        let mut stack: Vec<_> = nodes.iter_mut().collect();
        while let Some(node) = stack.pop() {
            crate::operation::check()?;
            if node.role == LayoutRole::Panel {
                if let Some(children) = frames.remove(&node.owner) {
                    crate::layout::fit::reserve_growth(
                        &mut node.children,
                        children.len(),
                        "floating guide frames",
                    )?;
                    node.children.extend(children);
                    if frames.is_empty() {
                        break;
                    }
                }
            }
            crate::layout::fit::reserve_growth(
                &mut stack,
                node.children.len(),
                "floating guide traversal",
            )?;
            stack.extend(&mut node.children);
        }
        if !frames.is_empty() {
            return Err(Error::Render("missing floating guide host panel".into()));
        }
        self.index = Arc::default();
        Ok(())
    }

    pub(crate) fn accept_paint(
        &mut self,
        mut batches: Vec<PaintBatch>,
        mounts: &HashMap<PanelPath, Rect>,
    ) -> Result<()> {
        self.index = Arc::default();
        batches.sort_by_key(|batch| (batch.buffer, batch.range.start));
        for pair in batches.windows(2) {
            if pair[0].buffer == pair[1].buffer && pair[0].range.end > pair[1].range.start {
                return Err(Error::Render("native paint batches overlap".into()));
            }
        }
        let boundaries = PaintBoundaries::capture(&batches, mounts)?;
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

    fn path_index(&self) -> Result<&LayoutPathIndex> {
        if let Some(index) = self.index.paths.get() {
            return Ok(index);
        }
        let index = LayoutPathIndex::new(&self.canvas_levels, &self.grid_cells)?;
        Ok(self.index.paths.get_or_init(|| index))
    }

    fn rect_index(&self) -> Result<&RectLookupIndex> {
        if let Some(index) = self.index.rects.get() {
            return Ok(index);
        }
        let index = RectLookupIndex::build(&self.nodes)?;
        Ok(self.index.rects.get_or_init(|| index))
    }

    pub(crate) fn is_plot_owner(&self, owner: &PanelPath) -> Result<bool> {
        let index = self.rect_index()?;
        if index.plot_area(owner).is_some() {
            return Ok(true);
        }
        let prefix = owner.steps();
        if prefix.is_empty() && !self.canvas_levels.is_empty() {
            return Ok(false);
        }
        let Some(child_depth) = prefix.len().checked_add(1) else {
            return Ok(false);
        };
        for candidate in index.owners.keys() {
            crate::operation::checkpoint()?;
            let steps = candidate.steps();
            if steps.len() == child_depth
                && steps.starts_with(prefix)
                && matches!(
                    steps.last(),
                    Some(PanelStep::Matrix(_, _) | PanelStep::Marginal(_))
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn owner_role(&self, owner: &PanelPath) -> Result<Option<LayoutRole>> {
        let mut stack = Vec::new();
        crate::layout::fit::reserve_growth(
            &mut stack,
            self.nodes.len().max(1),
            "layout owner role traversal",
        )?;
        stack.extend(self.nodes.iter().rev());
        while let Some(node) = stack.pop() {
            crate::operation::checkpoint()?;
            if node.owner() == owner {
                return Ok(Some(node.role()));
            }
            for child in node.children().iter().rev() {
                crate::layout::fit::reserve_growth(&mut stack, 1, "layout owner role traversal")?;
                stack.push(child);
            }
        }
        Ok(None)
    }

    pub(crate) fn canonical_panel_cow<'a>(
        &self,
        panel: &'a PanelPath,
    ) -> Result<Cow<'a, PanelPath>> {
        if self.canvas_levels.is_empty() || panel.is_root() {
            return Ok(Cow::Borrowed(panel));
        }
        let index = self.path_index()?;
        let steps = panel.steps();
        let mut out: Option<Vec<PanelStep>> = None;
        let mut node = 0usize;
        let mut cursor = 0usize;
        'walk: while cursor < steps.len() {
            let Some(level_index) = index.trie.get(node).and_then(|entry| entry.level) else {
                if let Some(out) = out.as_mut() {
                    out.extend_from_slice(&steps[cursor..]);
                }
                break 'walk;
            };
            let level = index
                .levels
                .get(level_index)
                .ok_or_else(|| Error::Render("layout path level index is out of bounds".into()))?;
            let step = &steps[cursor];
            let resolved = match step {
                PanelStep::Cell(row, column) => {
                    if let Some(&anchor) = level.covered.get(&(*row, *column)) {
                        return Err(covered_cell_error(*row, *column, anchor));
                    }
                    PanelStep::Cell(*row, *column)
                }
                PanelStep::Named(name) => {
                    let Some(resolved) = level.names.get(name.as_str()) else {
                        return Err(unknown_frozen_panel(name));
                    };
                    if out.is_none() {
                        crate::operation::checkpoint()?;
                        let mut buffer = Vec::new();
                        buffer.try_reserve(steps.len()).map_err(|error| {
                            Error::Render(
                                format!("canonical panel path reservation: {error}").into(),
                            )
                        })?;
                        buffer.extend_from_slice(&steps[..cursor]);
                        out = Some(buffer);
                    }
                    resolved.clone()
                }
                PanelStep::Free(id) => PanelStep::Free(*id),
                _ => {
                    if let Some(out) = out.as_mut() {
                        out.extend_from_slice(&steps[cursor..]);
                    }
                    break 'walk;
                }
            };
            if let Some(out) = out.as_mut() {
                out.push(resolved.clone());
            }
            cursor += 1;
            if cursor == steps.len() {
                break;
            }
            let Some(&child) = index
                .trie
                .get(node)
                .and_then(|entry| entry.children.get(&resolved))
            else {
                if let Some(out) = out.as_mut() {
                    out.extend_from_slice(&steps[cursor..]);
                }
                break;
            };
            node = child;
        }
        Ok(match out {
            Some(out) => Cow::Owned(PanelPath::from_steps_owned(out)),
            None => Cow::Borrowed(panel),
        })
    }

    pub(crate) fn canonical_panel(&self, panel: &PanelPath) -> Result<PanelPath> {
        match self.canonical_panel_cow(panel)? {
            Cow::Owned(panel) => Ok(panel),
            Cow::Borrowed(panel) => panel.try_clone(),
        }
    }

    fn check_slot_coverage(&self, owner: &PanelPath, row: usize, column: usize) -> Result<()> {
        let index = self.path_index()?;
        let anchor = if let Some(level_index) = index.level_at(owner) {
            index
                .levels
                .get(level_index)
                .and_then(|level| level.covered.get(&(row, column)))
                .copied()
        } else if owner.is_root() {
            index.root_grid_covered.get(&(row, column)).copied()
        } else {
            None
        };
        if let Some(anchor) = anchor {
            return Err(covered_cell_error(row, column, anchor));
        }
        Ok(())
    }

    /// Resolve a reference against this exact accepted layout. Names resolve
    /// within the frozen grid; an edited later configuration cannot affect it.
    pub fn rect(&self, reference: &RectRef) -> Result<Rect> {
        match &reference.0 {
            RefKind::Slot { owner, row, column } => {
                let canonical = self.canonical_panel_cow(owner)?;
                self.check_slot_coverage(&canonical, *row, *column)?;
                let Some(rect) = self.rect_index()?.slot(&canonical, *row, *column) else {
                    let missing = RectRef::slot_in(canonical.into_owned(), *row, *column);
                    return Err(Error::Data(
                        format!("no actual allocated rectangle for {missing:?}").into(),
                    ));
                };
                Ok(rect)
            }
            RefKind::Panel(panel) => {
                let canonical = self.canonical_panel_cow(panel)?;
                let Some(rect) = self.rect_index()?.panel(&canonical) else {
                    let missing = RectRef::panel(canonical.into_owned());
                    return Err(Error::Data(
                        format!("no actual allocated rectangle for {missing:?}").into(),
                    ));
                };
                Ok(rect)
            }
            RefKind::PlotArea(panel) => {
                let canonical = self.canonical_panel_cow(panel)?;
                let Some(rect) = self.rect_index()?.plot_area(&canonical) else {
                    let missing = RectRef::plot_area(canonical.into_owned());
                    return Err(Error::Data(
                        format!("no actual allocated rectangle for {missing:?}").into(),
                    ));
                };
                Ok(rect)
            }
            RefKind::Decoration(panel, role, index) => {
                let canonical = self.canonical_panel_cow(panel)?;
                let Some(rect) = self.rect_index()?.decoration(&canonical, *role, *index) else {
                    let owned = canonical.into_owned();
                    let missing = RectRef::decoration(&owned, *role, *index);
                    return Err(Error::Data(
                        format!("no actual allocated rectangle for {missing:?}").into(),
                    ));
                };
                Ok(rect)
            }
            RefKind::Viewport => self.rect_index()?.viewport.ok_or_else(|| {
                let missing = RectRef::viewport();
                Error::Data(format!("no actual allocated rectangle for {missing:?}").into())
            }),
        }
    }
}
