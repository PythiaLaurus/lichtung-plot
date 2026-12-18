//! Canonical payload/footprint owners, with a derived slot-to-anchor lookup.

use super::{Canvas, PanelProse};
use crate::builder::{AddedLayerContent, PlotDescription};
use crate::composition::{CompositionSource, Placement};
use crate::elements::{ElementSnapshot, PanelRoot};
use crate::{
    data::RawKey,
    errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase},
    kind::ExactFamily,
    layout::{
        AddressRole, ComponentAddress, FreePanel, LayoutRect, PanelPath, PanelStep, TextPanel,
    },
    Error, Plot,
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Footprint {
    pub row: usize,
    pub column: usize,
    pub row_span: usize,
    pub column_span: usize,
}
#[derive(Clone)]
pub(super) enum Payload {
    Plot(PlotDescription),
    Table(PlotDescription),
    Axis(Box<crate::coordinates::AxisSource>),
    Text(PanelProse),
    Legend(crate::guides::Legend),
    Symbol(Arc<crate::guides::LegendSymbol>),
    Element(Arc<super::element_panel::ElementPanelSource>),
    Fixed(crate::composition::FixedPanel),
    Canvas(Arc<Canvas>),
    Reserved((f64, f64)),
    Vacant,
}

/// Content for a Canvas panel. Plots, layers, elements, axes, tick bands,
/// text, legends, local images and frozen outputs can be passed directly.
#[derive(Clone)]
pub struct PanelContent(pub(super) Payload);

impl TryFrom<crate::coordinates::Axis> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::coordinates::Axis) -> crate::Result<Self> {
        Ok(Self(Payload::Axis(Box::new(value.admit()?))))
    }
}

impl TryFrom<&crate::coordinates::Axis> for PanelContent {
    type Error = Error;
    fn try_from(value: &crate::coordinates::Axis) -> crate::Result<Self> {
        value.clone().try_into()
    }
}

impl TryFrom<crate::coordinates::Ticks> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::coordinates::Ticks) -> crate::Result<Self> {
        Ok(Self(Payload::Axis(Box::new(value.admit()?))))
    }
}

impl TryFrom<&crate::coordinates::Ticks> for PanelContent {
    type Error = Error;
    fn try_from(value: &crate::coordinates::Ticks) -> crate::Result<Self> {
        value.clone().try_into()
    }
}

impl PanelContent {
    pub(super) fn plot(plot: PlotDescription) -> Self {
        Self(if plot.kind() == crate::plots::PlotKind::Table {
            Payload::Table(plot)
        } else {
            Payload::Plot(plot)
        })
    }
}

impl<K: ExactFamily> From<Plot<K>> for PanelContent {
    fn from(plot: Plot<K>) -> Self {
        Self::plot(plot.into_description())
    }
}

impl<K: ExactFamily> From<&Plot<K>> for PanelContent {
    fn from(plot: &Plot<K>) -> Self {
        Self::plot(plot.description().clone())
    }
}

impl From<PanelProse> for PanelContent {
    fn from(text: PanelProse) -> Self {
        Self(Payload::Text(text))
    }
}

impl TryFrom<crate::plots::Cell> for PanelContent {
    type Error = Error;
    fn try_from(cell: crate::plots::Cell) -> crate::Result<Self> {
        Ok(cell.into_component_table()?.into())
    }
}

impl TryFrom<&crate::plots::Cell> for PanelContent {
    type Error = Error;
    fn try_from(cell: &crate::plots::Cell) -> crate::Result<Self> {
        Self::try_from(cell.clone())
    }
}

impl TryFrom<crate::Text> for PanelContent {
    type Error = Error;

    fn try_from(body: crate::Text) -> crate::Result<Self> {
        PanelProse::body_only(body).map(Into::into)
    }
}

impl TryFrom<&crate::Text> for PanelContent {
    type Error = Error;

    fn try_from(body: &crate::Text) -> crate::Result<Self> {
        body.clone().try_into()
    }
}

impl From<crate::guides::Legend> for PanelContent {
    fn from(legend: crate::guides::Legend) -> Self {
        Self(Payload::Legend(legend))
    }
}

impl From<&crate::guides::Legend> for PanelContent {
    fn from(legend: &crate::guides::Legend) -> Self {
        legend.clone().into()
    }
}

impl TryFrom<crate::guides::LegendGroup> for PanelContent {
    type Error = Error;

    fn try_from(group: crate::guides::LegendGroup) -> crate::Result<Self> {
        Ok(Self::from(crate::guides::Legend::groups([group])?))
    }
}

impl TryFrom<&crate::guides::LegendGroup> for PanelContent {
    type Error = Error;

    fn try_from(group: &crate::guides::LegendGroup) -> crate::Result<Self> {
        group.clone().try_into()
    }
}

impl TryFrom<crate::guides::LegendEntry> for PanelContent {
    type Error = Error;

    fn try_from(entry: crate::guides::LegendEntry) -> crate::Result<Self> {
        crate::guides::LegendGroup::entries([entry])?.try_into()
    }
}

impl TryFrom<&crate::guides::LegendEntry> for PanelContent {
    type Error = Error;

    fn try_from(entry: &crate::guides::LegendEntry) -> crate::Result<Self> {
        entry.clone().try_into()
    }
}

impl TryFrom<crate::guides::LegendSymbol> for PanelContent {
    type Error = Error;

    fn try_from(symbol: crate::guides::LegendSymbol) -> crate::Result<Self> {
        crate::operation::check()?;
        if symbol.0.is_empty() {
            return Err(Error::Data(
                "a legend symbol requires at least one part".into(),
            ));
        }
        Ok(Self(Payload::Symbol(crate::data::source::source_arc(
            symbol,
        )?)))
    }
}

impl TryFrom<&crate::guides::LegendSymbol> for PanelContent {
    type Error = Error;

    fn try_from(symbol: &crate::guides::LegendSymbol) -> crate::Result<Self> {
        let parts = crate::data::source::collect_source(symbol.0.iter().cloned().map(Ok))?;
        crate::guides::LegendSymbol(parts).try_into()
    }
}

impl From<TextPanel> for PanelContent {
    fn from(text: TextPanel) -> Self {
        PanelProse::from(text).into()
    }
}

impl From<&TextPanel> for PanelContent {
    fn from(text: &TextPanel) -> Self {
        text.clone().into()
    }
}

impl TryFrom<Canvas> for PanelContent {
    type Error = Error;
    fn try_from(value: Canvas) -> crate::Result<Self> {
        value.validate_embedded()?;
        Ok(Self(Payload::Canvas(Arc::new(value))))
    }
}

impl TryFrom<&Canvas> for PanelContent {
    type Error = Error;
    fn try_from(value: &Canvas) -> crate::Result<Self> {
        value.validate_embedded()?;
        Ok(Self(Payload::Canvas(Arc::new(value.clone()))))
    }
}

impl TryFrom<crate::composition::PanelImage> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::composition::PanelImage) -> crate::Result<Self> {
        Ok(Self(Payload::Fixed(value.admit()?)))
    }
}

macro_rules! fixed_content {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<$ty> for PanelContent {
            type Error = Error;
            fn try_from(value: $ty) -> crate::Result<Self> {
                crate::composition::PanelImage::from(value).try_into()
            }
        }
    )+};
}
fixed_content!(
    &str,
    String,
    &std::path::Path,
    std::path::PathBuf,
    &std::path::PathBuf,
    crate::composition::ImageAsset,
    &crate::composition::ImageAsset,
    crate::Output,
    &crate::Output,
    crate::composition::Composite,
    &crate::composition::Composite,
);

impl TryFrom<crate::elements::DrawnElement> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::elements::DrawnElement) -> crate::Result<Self> {
        crate::composition::PanelImage::try_from_drawn(&value)?.try_into()
    }
}

impl TryFrom<&crate::elements::DrawnElement> for PanelContent {
    type Error = Error;
    fn try_from(value: &crate::elements::DrawnElement) -> crate::Result<Self> {
        crate::composition::PanelImage::try_from_drawn(value)?.try_into()
    }
}

fn panel_content_from_snapshot(snapshot: ElementSnapshot) -> crate::Result<PanelContent> {
    match snapshot {
        ElementSnapshot::Element(el) if super::element_panel::ElementPanelSource::accepts(&el)? => {
            Ok(PanelContent(Payload::Element(Arc::new(
                super::element_panel::ElementPanelSource::new(el)?,
            ))))
        }
        other => Ok(PanelContent(Payload::Plot(panel_host(other, true)?))),
    }
}

/// Prepare a single direct declaration using Drawing's domain machinery.
/// The public root is chosen before conversion to training content.
pub(crate) fn panel_host(
    snapshot: ElementSnapshot,
    layout_panel: bool,
) -> crate::Result<PlotDescription> {
    let name = match &snapshot {
        ElementSnapshot::Layer(layer) => layer.get_name(),
        ElementSnapshot::Element(el) => el.get_name(),
    }
    .map(str::to_owned);
    panel_host_named(snapshot, name, layout_panel)
}

/// On replacement the installation's name, including anonymity, wins.
pub(crate) fn panel_host_named(
    snapshot: ElementSnapshot,
    name: Option<String>,
    layout_panel: bool,
) -> crate::Result<PlotDescription> {
    let element = matches!(&snapshot, ElementSnapshot::Element(_));
    let mut host = PlotDescription::training_host();
    let mut content = snapshot.into_added_layer_content(0)?;
    // Relocation strips attachment metadata. Restore the name only on
    // the declaration exposed by this panel, never on a training wrapper.
    match &mut content {
        AddedLayerContent::Authored(layer) => {
            if layer.elements.is_empty() {
                return Err(Error::Data(
                    "a direct Layer panel requires at least one Element".into(),
                ));
            }
            layer.validate_alignment()?;
            if element {
                layer.name = None;
                layer.elements[0].name = name;
            } else {
                layer.name = name;
            }
            // A Placement chooses local defaults at preparation time. Baking
            // them in here would override a subsequent scientific child edit.
            if layout_panel
                && !layer.from_read_element
                && layer.panel_annotation().is_none()
                && !crate::orchestrator::elements_draw::layer_uses_data_bindings(layer)
                && layer.transform.is_none()
            {
                layer.transform = Some(crate::coordinates::Transform2D::local());
                if matches!(layer.clip, crate::coordinates::DataClip::Panel) {
                    layer.clip = crate::coordinates::DataClip::Visible;
                }
            }
        }
        AddedLayerContent::Scientific(sci) => {
            // A primary snapshot contributes its family and input, never its
            // sibling layers or other layout owners of the original Plot.
            sci.name = name;
            host.inherit_panel_projection(&sci.source);
        }
    }
    host.panel_root = Some(PanelRoot::new(element));
    host.push_added_content(content.with_fresh_identity())?;
    Ok(host)
}

impl TryFrom<ElementSnapshot> for PanelContent {
    type Error = Error;
    fn try_from(value: ElementSnapshot) -> crate::Result<Self> {
        panel_content_from_snapshot(value)
    }
}
impl TryFrom<&ElementSnapshot> for PanelContent {
    type Error = Error;
    fn try_from(value: &ElementSnapshot) -> crate::Result<Self> {
        panel_content_from_snapshot(value.clone())
    }
}
impl TryFrom<crate::Element> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::Element) -> crate::Result<Self> {
        panel_content_from_snapshot(ElementSnapshot::Element(value))
    }
}
impl TryFrom<&crate::Element> for PanelContent {
    type Error = Error;
    fn try_from(value: &crate::Element) -> crate::Result<Self> {
        panel_content_from_snapshot(ElementSnapshot::Element(value.clone()))
    }
}
impl TryFrom<crate::Layer> for PanelContent {
    type Error = Error;
    fn try_from(value: crate::Layer) -> crate::Result<Self> {
        panel_content_from_snapshot(ElementSnapshot::Layer(value))
    }
}
impl TryFrom<&crate::Layer> for PanelContent {
    type Error = Error;
    fn try_from(value: &crate::Layer) -> crate::Result<Self> {
        panel_content_from_snapshot(ElementSnapshot::Layer(value.clone()))
    }
}
macro_rules! geometry_content {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<$ty> for PanelContent {
            type Error = Error;
            fn try_from(value: $ty) -> crate::Result<Self> {
                panel_content_from_snapshot(ElementSnapshot::from(value))
            }
        }
        impl TryFrom<&$ty> for PanelContent {
            type Error = Error;
            fn try_from(value: &$ty) -> crate::Result<Self> {
                value.clone().try_into()
            }
        }
    )+};
}
geometry_content!(
    crate::elements::GuideSpec,
    crate::elements::Path2D,
    crate::elements::Polygon,
    crate::elements::MultiPolygon,
    crate::elements::Geometry2D,
);

/// Value accepted by [`Canvas::replace_free_panel`].
#[doc(hidden)]
pub enum FreePanelReplacement {
    /// Replacement content for a LayoutRect free panel.
    Content(Box<PanelContent>),
    /// A complete placement, including any options retained from the old one.
    Placement(Box<crate::layout::PanelPlacement>),
}

impl FreePanelReplacement {
    fn placement(value: impl Into<crate::layout::PanelPlacement>) -> Self {
        Self::Placement(Box::new(value.into()))
    }
}

/// Conversion into a free-panel replacement declaration.
#[doc(hidden)]
pub trait IntoFreePanelReplacement {
    /// Convert only after resolving the destination. Hosting a layer in a
    /// LayoutRect may turn it into a Drawing, which loses its native bindings.
    #[doc(hidden)]
    fn into_free_panel_replacement(
        self,
        current: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement>;
}

impl<T> IntoFreePanelReplacement for T
where
    T: TryInto<PanelContent, Error: Into<Error>> + TryInto<CompositionSource, Error: Into<Error>>,
{
    fn into_free_panel_replacement(
        self,
        current: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement> {
        match current {
            Some(old) => Ok(FreePanelReplacement::placement(
                old.with_source(self.try_into().map_err(Into::into)?),
            )),
            None => Ok(FreePanelReplacement::Content(Box::new(
                self.try_into().map_err(Into::into)?,
            ))),
        }
    }
}

impl IntoFreePanelReplacement for PanelContent {
    fn into_free_panel_replacement(
        self,
        current: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement> {
        if current.is_some() {
            return Err(Error::Data(
                "a placement requires a native composition source, not hosted PanelContent".into(),
            ));
        }
        Ok(FreePanelReplacement::Content(Box::new(self)))
    }
}

impl IntoFreePanelReplacement for crate::composition::PanelImage {
    fn into_free_panel_replacement(
        self,
        current: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement> {
        match current {
            Some(old) => Ok(FreePanelReplacement::placement(
                old.with_source(self.into_placement_source()?),
            )),
            None => Ok(FreePanelReplacement::Content(Box::new(self.try_into()?))),
        }
    }
}

// These sources have no corresponding LayoutRect declaration.
macro_rules! placement_source_replacement {
    ($($ty:ty),+ $(,)?) => { $(
        impl IntoFreePanelReplacement for $ty {
            fn into_free_panel_replacement(
                self,
                current: Option<&Placement>,
            ) -> crate::Result<FreePanelReplacement> {
                let old = current.ok_or_else(|| {
                    Error::Data("cannot replace the placement source of a LayoutRect free panel".into())
                })?;
                Ok(FreePanelReplacement::placement(old.with_source(self.into())))
            }
        }
    )+ };
}

placement_source_replacement!(
    CompositionSource,
    crate::elements::ElementRef,
    &crate::elements::ElementRef,
);

impl IntoFreePanelReplacement for Placement {
    fn into_free_panel_replacement(
        self,
        _: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement> {
        Ok(FreePanelReplacement::placement(self))
    }
}

impl IntoFreePanelReplacement for crate::layout::PanelPlacement {
    fn into_free_panel_replacement(
        self,
        _: Option<&Placement>,
    ) -> crate::Result<FreePanelReplacement> {
        Ok(FreePanelReplacement::placement(self))
    }
}

/// A deliberate empty slot with a minimum allocated size in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReservedSlot {
    minimum: (f64, f64),
    row_span: usize,
    column_span: usize,
}

impl ReservedSlot {
    /// Reserve one cell with finite nonnegative minimum dimensions.
    pub fn at_least(min_width: f64, min_height: f64) -> crate::Result<Self> {
        if ![min_width, min_height]
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0 && value <= f64::from(u32::MAX))
        {
            return Err(Error::Data(
                "reserved slot minimum dimensions must be finite nonnegative layout lengths".into(),
            ));
        }
        Ok(Self {
            minimum: (min_width, min_height),
            row_span: 1,
            column_span: 1,
        })
    }

    /// Set the positive row and column spans of this reservation.
    pub fn span(mut self, rows: usize, columns: usize) -> crate::Result<Self> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data("reserved slot spans must be positive".into()));
        }
        self.row_span = rows;
        self.column_span = columns;
        Ok(self)
    }
}

impl TryFrom<(f64, f64)> for ReservedSlot {
    type Error = Error;

    fn try_from((width, height): (f64, f64)) -> crate::Result<Self> {
        Self::at_least(width, height)
    }
}

/// One declared grid anchor, including its complete footprint and current state.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelSlot {
    name: Option<Arc<str>>,
    footprint: Footprint,
    reservation: Option<(f64, f64)>,
    filled: bool,
}

impl PanelSlot {
    /// The optional authored name, unique within this grid.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    /// Zero-based anchor row.
    pub const fn row(&self) -> usize {
        self.footprint.row
    }
    /// Zero-based anchor column.
    pub const fn column(&self) -> usize {
        self.footprint.column
    }
    /// Number of rows owned by this anchor.
    pub const fn row_span(&self) -> usize {
        self.footprint.row_span
    }
    /// Number of columns owned by this anchor.
    pub const fn column_span(&self) -> usize {
        self.footprint.column_span
    }
    /// Whether the slot owns actual content.
    pub const fn is_filled(&self) -> bool {
        self.filled
    }
    /// Authored minimum width and height of a deliberate empty reservation.
    pub const fn reservation(&self) -> Option<(f64, f64)> {
        self.reservation
    }
}

#[derive(Clone)]
struct Owner {
    identity: crate::data::InstanceId,
    footprint: Footprint,
    payload: Payload,
    content_origin: Option<crate::data::DataSourceInfo>,
    name: Option<Arc<str>>,
}

impl Owner {
    fn slot(&self) -> PanelSlot {
        PanelSlot {
            name: self.name.clone(),
            footprint: self.footprint,
            filled: !matches!(self.payload, Payload::Reserved(_) | Payload::Vacant),
            reservation: match self.payload {
                Payload::Reserved(minimum) => Some(minimum),
                _ => None,
            },
        }
    }
}

#[derive(Clone)]
pub(super) struct LayoutFree {
    pub(super) rect: LayoutRect,
    pub(super) payload: Payload,
}

#[derive(Clone)]
pub(super) enum FreeItem {
    Layout(Box<LayoutFree>),
    Placement(Box<crate::composition::Placement>),
}

#[derive(Clone)]
pub(super) struct FreeOwner {
    pub(super) decl_id: usize,
    pub(super) identity: crate::data::InstanceId,
    pub(super) item: FreeItem,
    pub(super) content_origin: Option<crate::data::DataSourceInfo>,
    pub(super) name: Option<Arc<str>>,
}

impl FreeOwner {
    pub(super) fn rect(&self) -> Option<LayoutRect> {
        match &self.item {
            FreeItem::Layout(layout) => Some(layout.rect),
            FreeItem::Placement(_) => None,
        }
    }

    pub(super) fn layout_payload(&self) -> Option<&Payload> {
        match &self.item {
            FreeItem::Layout(layout) => Some(&layout.payload),
            FreeItem::Placement(_) => None,
        }
    }

    pub(super) fn layout_payload_mut(&mut self) -> Option<&mut Payload> {
        match &mut self.item {
            FreeItem::Layout(layout) => Some(&mut layout.payload),
            FreeItem::Placement(_) => None,
        }
    }

    pub(super) fn placement(&self) -> Option<&crate::composition::Placement> {
        match &self.item {
            FreeItem::Layout(_) => None,
            FreeItem::Placement(placement) => Some(placement),
        }
    }

    pub(super) fn placement_mut(&mut self) -> Option<&mut crate::composition::Placement> {
        match &mut self.item {
            FreeItem::Layout(_) => None,
            FreeItem::Placement(placement) => Some(placement),
        }
    }

    pub(super) fn is_layout(&self) -> bool {
        matches!(self.item, FreeItem::Layout(_))
    }

    fn descriptor(&self) -> FreePanel {
        FreePanel::new(
            PanelPath::root().free_panel(self.decl_id),
            self.name.clone(),
            self.rect(),
        )
    }

    pub(super) fn label(&self) -> String {
        match self.name.as_deref() {
            Some(name) => format!("{name:?} (#{})", self.decl_id),
            None => format!("#{}", self.decl_id),
        }
    }
}

#[derive(Clone, Copy)]
enum Overlap {
    Reject,
    Replace,
}

const FREE_LOOKUP_VISITED: usize = 1usize << (usize::BITS - 1);

#[derive(Clone)]
pub(crate) struct Placements {
    pub(super) root_id: crate::data::InstanceId,
    pub(super) facets: Option<Arc<super::faceted::FacetPositions>>,
    rows: usize,
    columns: usize,
    owners: Vec<Option<Owner>>,
    occupancy: Vec<Option<usize>>,
    free_owners: Vec<FreeOwner>,
    next_free_id: usize,
    free_lookup: Option<std::collections::HashMap<usize, usize>>,
    name_index: Option<std::collections::HashMap<Arc<str>, usize>>,
}

impl Payload {
    fn has_recursive_contents(&self) -> bool {
        match self {
            Self::Plot(plot) => plot.payload.has_recursive_contents(),
            Self::Canvas(_) => true,
            _ => false,
        }
    }

    fn take_recursive_contents(self, pending: &mut Vec<crate::composition::release::Pending>) {
        use crate::composition::release::Pending;
        match self {
            Self::Plot(plot) if plot.payload.has_recursive_contents() => {
                pending.push(Pending::Plot(plot.into_payload()));
            }
            Self::Canvas(canvas) => {
                if let Some(child) = Arc::into_inner(canvas) {
                    child.take_recursive_contents(pending);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Placements {
    fn drop(&mut self) {
        if !self.has_recursive_contents() {
            return;
        }
        let mut pending = Vec::new();
        self.take_recursive_contents(&mut pending);
        crate::composition::release::drain(pending);
    }
}

impl Placements {
    // Inspect only direct edges, never descend into a child in this scan.
    pub(super) fn has_recursive_contents(&self) -> bool {
        self.facets.as_ref().is_some_and(|f| f.has_mapping())
            || self
                .owners
                .iter()
                .flatten()
                .any(|owner| owner.payload.has_recursive_contents())
            || self.free_owners.iter().any(|owner| match &owner.item {
                FreeItem::Layout(layout) => layout.payload.has_recursive_contents(),
                FreeItem::Placement(pin) => pin.has_recursive_contents(),
            })
    }

    pub(crate) fn take_recursive_contents(
        &mut self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        if let Some(facets) = self.facets.take().and_then(Arc::into_inner) {
            facets.take_recursive_contents(pending);
        }
        for owner in self.owners.drain(..).flatten() {
            owner.payload.take_recursive_contents(pending);
        }
        for owner in self.free_owners.drain(..) {
            match owner.item {
                FreeItem::Layout(layout) => layout.payload.take_recursive_contents(pending),
                FreeItem::Placement(pin) => pin.take_recursive_contents(pending),
            }
        }
    }

    pub fn new(rows: usize, columns: usize) -> Result<Self, Error> {
        let count = rows
            .checked_mul(columns)
            .ok_or_else(|| Error::Data("Canvas topology overflows storage".into()))?;
        Ok(Self {
            root_id: crate::data::InstanceId::new(),
            facets: None,
            rows,
            columns,
            owners: crate::data::source::collect_source((0..count).map(|_| Ok(None)))?,
            occupancy: crate::data::source::collect_source((0..count).map(|_| Ok(None)))?,
            free_owners: Vec::new(),
            next_free_id: 0,
            free_lookup: None,
            name_index: None,
        })
    }

    /// Independent facets have one owner per supplied cell. No reservations,
    /// covered cells or free items participate in this topology.
    pub(super) fn faceted(
        rows: usize,
        columns: usize,
        positions: super::faceted::FacetPositions,
        plots: impl Iterator<Item = (Footprint, PlotDescription)>,
    ) -> crate::Result<Self> {
        let mut placements = Self::free();
        placements.rows = rows;
        placements.columns = columns;
        placements.facets = Some(Arc::new(positions));
        placements.owners = crate::data::source::collect_source(plots.enumerate().map(
            |(slot, (footprint, plot))| {
                placements
                    .new_owner(slot, footprint, Payload::Plot(plot), None)
                    .map(Some)
            },
        ))?;
        Ok(placements)
    }

    /// Add one occupied facet without remounting existing declarations.
    /// The batch is sorted into physical traversal order after its last cell.
    pub(super) fn append_facet(
        &mut self,
        cell: Arc<crate::layout::FacetCell>,
        footprint: Footprint,
        mut plot: PlotDescription,
    ) -> crate::Result<()> {
        use crate::layout::fit::reserve_growth;
        let index = self.owners.len();
        let positions = Arc::make_mut(self.facets.as_mut().expect("facet root"));
        super::reserve_canvas_range_map(&mut positions.slots, 1, "facet addresses")?;
        if positions.slots.insert(cell.clone(), index).is_some() {
            return Err(Error::Data(format!("duplicate facet {cell:?}").into()));
        }
        positions.occupy_crossing(index, &cell, &mut plot)?;
        reserve_growth(&mut positions.cells, 1, "facet strips")?;
        reserve_growth(&mut positions.authored, 1, "facet ordinals")?;
        positions
            .cells
            .push(Arc::new(super::strip::FacetSlot::new(cell, index)));
        positions.authored.push(index);
        self.rows = self.rows.max(footprint.row + 1);
        self.columns = self.columns.max(footprint.column + 1);
        reserve_growth(&mut self.owners, 1, "facet owners")?;
        let owner = self.new_owner(index, footprint, Payload::Plot(plot), None)?;
        self.owners.push(Some(owner));
        Ok(())
    }

    /// Move existing owners, including their instance IDs. Both anchor lookup
    /// and scientific traversal require compact physical row-major slots.
    pub(super) fn reorder_facets(
        &mut self,
        locate: impl Fn(usize, &mut Footprint),
    ) -> crate::Result<()> {
        use crate::data::source::{collect_source, sort_source_by};

        let positions = Arc::make_mut(self.facets.as_mut().expect("facet root"));
        let mut moves = collect_source(positions.authored.iter().enumerate().map(
            |(ordinal, &old)| {
                let mut footprint = self.owners[old].as_ref().expect("occupied facet").footprint;
                locate(ordinal, &mut footprint);
                Ok((footprint, old, ordinal))
            },
        ))?;
        sort_source_by(&mut moves, |(a, ..), (b, ..)| {
            (a.row, a.column).cmp(&(b.row, b.column))
        })?;

        let mut edits = std::collections::HashMap::new();
        super::reserve_canvas_range_map(&mut edits, positions.edits.len(), "facet edits")?;
        let cells = collect_source(
            moves
                .iter()
                .map(|&(_, old, _)| Ok(Arc::clone(&positions.cells[old]))),
        )?;
        self.owners = collect_source(moves.into_iter().enumerate().map(
            |(slot, (footprint, old, ordinal))| {
                let mut owner = self.owners[old].take().expect("unique occupied facet");
                owner.footprint = footprint;
                positions.authored[ordinal] = slot;
                *positions
                    .slots
                    .get_mut(&cells[slot].cell)
                    .expect("original facet") = slot;
                if let Some(edit) = positions.edits.remove(&old) {
                    edits.insert(slot, edit);
                }
                Ok(Some(owner))
            },
        ))?;
        positions.cells = cells;
        positions.edits = edits;
        Ok(())
    }

    pub(super) fn replace_facet(
        &mut self,
        slot: usize,
        plot: PlotDescription,
    ) -> crate::Result<()> {
        let footprint = self.footprint(slot).expect("resolved facet");
        self.owners[slot] = Some(self.new_owner(slot, footprint, Payload::Plot(plot), None)?);
        Ok(())
    }

    pub fn free() -> Self {
        Self {
            root_id: crate::data::InstanceId::new(),
            facets: None,
            rows: 0,
            columns: 0,
            owners: Vec::new(),
            occupancy: Vec::new(),
            free_owners: Vec::new(),
            next_free_id: 0,
            free_lookup: None,
            name_index: None,
        }
    }

    pub const fn is_grid(&self) -> bool {
        self.rows > 0 && self.columns > 0
    }

    pub fn grid_len(&self) -> usize {
        self.owners.len()
    }

    pub fn free_count(&self) -> usize {
        self.free_owners.len()
    }

    pub fn layout_free_count(&self) -> usize {
        self.free_owners
            .iter()
            .filter(|owner| owner.is_layout())
            .count()
    }

    pub fn has_layout_free_panels(&self) -> bool {
        self.free_owners.iter().any(FreeOwner::is_layout)
    }

    pub fn has_free_placements(&self) -> bool {
        self.free_owners
            .iter()
            .any(|owner| owner.placement().is_some())
    }

    pub fn has_free_items(&self) -> bool {
        !self.free_owners.is_empty()
    }

    pub fn len(&self) -> usize {
        self.owners.len() + self.free_owners.len()
    }

    pub fn shape(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    pub fn grid_coord(&self, index: usize) -> Option<(usize, usize)> {
        if self.facets.is_some() {
            return self.footprint(index).map(|f| (f.row, f.column));
        }
        if index < self.owners.len() && self.columns > 0 {
            Some((index / self.columns, index % self.columns))
        } else {
            None
        }
    }

    pub fn free_order(&self, index: usize) -> Option<usize> {
        index
            .checked_sub(self.owners.len())
            .filter(|&order| order < self.free_owners.len())
    }

    pub(super) fn free_owners(&self) -> &[FreeOwner] {
        &self.free_owners
    }

    pub(super) fn legend_route(&self, index: usize) -> Option<&crate::guides::Legend> {
        match self.payload(index) {
            Some(Payload::Legend(legend)) => Some(legend),
            None => self.placement_route(index),
            _ => None,
        }
    }

    pub(super) fn placement_route(&self, index: usize) -> Option<&crate::guides::Legend> {
        self.free_owners[self.free_order(index)?]
            .placement()?
            .legend_route()
    }

    pub(super) fn free_placements(
        &self,
    ) -> impl Iterator<Item = (usize, &FreeOwner, &crate::composition::Placement)> + '_ {
        self.free_owners
            .iter()
            .enumerate()
            .filter_map(|(order, owner)| {
                owner.placement().map(|placement| (order, owner, placement))
            })
    }

    pub(super) fn free_owners_mut(&mut self) -> &mut [FreeOwner] {
        &mut self.free_owners
    }

    pub(super) fn free_layout_owners(&self) -> impl Iterator<Item = (usize, &FreeOwner)> + '_ {
        self.free_owners
            .iter()
            .enumerate()
            .filter(|(_, owner)| owner.is_layout())
    }

    pub fn free_order_by_id(&self, decl_id: usize) -> Option<usize> {
        if let Some(lookup) = &self.free_lookup {
            return lookup.get(&decl_id).copied();
        }
        (decl_id < self.free_owners.len() && self.free_owners[decl_id].decl_id == decl_id)
            .then_some(decl_id)
    }

    pub fn free_index_by_id(&self, decl_id: usize) -> Option<usize> {
        self.owners
            .len()
            .checked_add(self.free_order_by_id(decl_id)?)
    }

    pub fn free_rect_bits_by_id(&self, decl_id: usize) -> Option<[u64; 5]> {
        self.free_order_by_id(decl_id)
            .and_then(|order| self.free_owners[order].rect().map(LayoutRect::bits))
    }

    pub fn owner_origin(&self, index: usize) -> crate::numeric::context::CanvasPanelOrigin {
        if let Some((row, column)) = self.grid_coord(index) {
            crate::numeric::context::CanvasPanelOrigin::Grid(row, column)
        } else {
            let order = self.free_order(index).expect("valid free owner index");
            crate::numeric::context::CanvasPanelOrigin::Free(self.free_owners[order].decl_id)
        }
    }

    pub(crate) fn facet_cell(&self, index: usize) -> Option<&crate::layout::FacetCell> {
        Some(&self.facets.as_ref()?.cells.get(index)?.cell)
    }

    pub(super) fn facet_strip(&self, index: usize) -> Option<&crate::Text> {
        Some(&self.facets.as_ref()?.cells.get(index)?.title)
    }

    pub(super) fn owner_step(&self, index: usize) -> PanelStep {
        if let Some(cell) = self.facet_cell(index) {
            PanelStep::Facet(cell.clone())
        } else if let Some((row, column)) = self.grid_coord(index) {
            PanelStep::Cell(row, column)
        } else {
            let order = self.free_order(index).expect("valid free owner index");
            PanelStep::Free(self.free_owners[order].decl_id)
        }
    }

    pub fn owner_path(&self, index: usize) -> PanelPath {
        PanelPath::from_steps_owned(vec![self.owner_step(index)])
    }

    pub fn owner_path_prefixed(&self, prefix: &PanelPath, index: usize) -> PanelPath {
        prefix.prefixed(&self.owner_path(index))
    }

    pub fn owner_label(&self, index: usize) -> String {
        if let Some(cell) = self.facet_cell(index) {
            return format!("facet {cell:?}");
        }
        if let Some((row, column)) = self.grid_coord(index) {
            let name = self.owners[index]
                .as_ref()
                .and_then(|owner| owner.name.as_deref())
                .map_or_else(String::new, |s| format!(" {s:?}"));
            format!("({row}, {column}){name}")
        } else if let Some(order) = self.free_order(index) {
            format!("free panel {}", self.free_owners[order].label())
        } else {
            format!("panel #{index}")
        }
    }

    pub fn owner_name(&self, index: usize) -> Option<&str> {
        if let Some(owner) = self.owners.get(index).and_then(Option::as_ref) {
            owner.name.as_deref()
        } else {
            let order = self.free_order(index)?;
            self.free_owners[order].name.as_deref()
        }
    }

    pub fn has_name_index(&self) -> bool {
        self.name_index.is_some()
    }

    pub fn owner_label_prefixed(&self, prefix: &PanelPath, index: usize) -> String {
        let local = self.owner_label(index);
        if prefix.is_root() {
            return local;
        }
        let mut out = String::new();
        for (idx, step) in prefix.steps().iter().enumerate() {
            if idx > 0 {
                out.push_str(" / ");
            }
            match step {
                PanelStep::Cell(row, column) => {
                    let _ = std::fmt::Write::write_fmt(&mut out, format_args!("({row}, {column})"));
                }
                PanelStep::Free(id) => {
                    let _ = std::fmt::Write::write_fmt(&mut out, format_args!("free panel #{id}"));
                }
                PanelStep::Named(name) => {
                    let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{name:?}"));
                }
                other => {
                    let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{other:?}"));
                }
            }
        }
        out.push_str(" / ");
        out.push_str(&local);
        out
    }

    pub fn owner_address_prefixed(
        &self,
        prefix: &ComponentAddress,
        index: usize,
    ) -> Result<ComponentAddress, Error> {
        if index < self.owners.len() {
            prefix.child(
                AddressRole::CanvasCell,
                u32::try_from(index)
                    .map_err(|_| Error::Render("canvas address overflowed".into()))?,
            )
        } else {
            let order = self.free_order(index).expect("valid free owner index");
            let decl_id = self.free_owners[order].decl_id;
            prefix.child(
                AddressRole::CanvasFreePanel,
                u32::try_from(decl_id)
                    .map_err(|_| Error::Render("canvas free-panel address overflowed".into()))?,
            )
        }
    }

    pub fn owner_container_address_prefixed(
        &self,
        prefix: &ComponentAddress,
        index: usize,
    ) -> Result<ComponentAddress, Error> {
        if index < self.owners.len() {
            prefix.child(AddressRole::CanvasGrid, 0)?.child(
                AddressRole::CanvasCell,
                u32::try_from(index)
                    .map_err(|_| Error::Render("canvas grid address overflowed".into()))?,
            )
        } else {
            let order = self.free_order(index).expect("valid free owner index");
            let decl_id = self.free_owners[order].decl_id;
            prefix.child(AddressRole::CanvasBody, 0)?.child(
                AddressRole::CanvasFreePanel,
                u32::try_from(decl_id)
                    .map_err(|_| Error::Render("canvas free-panel address overflowed".into()))?,
            )
        }
    }

    /// Includes deferred declarations only for identity and data queries.
    pub(super) fn declaration_host(&self, index: usize) -> Option<&PlotDescription> {
        self.plot(index).or_else(|| {
            self.free_owners
                .get(self.free_order(index)?)?
                .placement()?
                .scientific_host()
        })
    }
    pub fn plot(&self, index: usize) -> Option<&PlotDescription> {
        match self.payload(index)? {
            Payload::Plot(plot) => Some(plot),
            _ => None,
        }
    }
    pub(super) fn facet_edit(
        &mut self,
        index: usize,
    ) -> (&mut PlotDescription, &mut super::faceted::PanelEdits) {
        let owner = self.owners[index].as_mut().expect("occupied facet");
        let Payload::Plot(plot) = &mut owner.payload else {
            unreachable!("scientific facet")
        };
        let facets = Arc::make_mut(self.facets.as_mut().expect("facet root"));
        (plot, facets.edits.entry(index).or_default())
    }

    pub fn plot_mut(&mut self, index: usize) -> Option<&mut PlotDescription> {
        match self.payload_mut(index)? {
            Payload::Plot(plot) => Some(plot),
            _ => None,
        }
    }
    pub fn plot_identity(&self, index: usize) -> Option<&crate::data::InstanceId> {
        if let Some(owner) = self.owners.get(index) {
            let owner = owner.as_ref()?;
            return matches!(owner.payload, Payload::Plot(_)).then_some(&owner.identity);
        }
        let order = self.free_order(index)?;
        let owner = &self.free_owners[order];
        matches!(owner.layout_payload(), Some(Payload::Plot(_))).then_some(&owner.identity)
    }
    pub fn owner_identity(&self, index: usize) -> Option<&crate::data::InstanceId> {
        if let Some(owner) = self.owners.get(index) {
            return owner.as_ref().map(|owner| &owner.identity);
        }
        let order = self.free_order(index)?;
        Some(&self.free_owners[order].identity)
    }
    pub fn axis(&self, index: usize) -> Option<&crate::coordinates::AxisSource> {
        match self.payload(index)? {
            Payload::Axis(axis) => Some(axis),
            _ => None,
        }
    }
    pub fn text(&self, index: usize) -> Option<&PanelProse> {
        match self.payload(index)? {
            Payload::Text(text) => Some(text),
            _ => None,
        }
    }
    /// Declaration lookup includes floating items, even though they do not
    /// participate in track allocation or intrinsic grid sizing.
    pub(super) fn local_element(
        &self,
        index: usize,
    ) -> Option<&super::element_panel::ElementPanelSource> {
        self.element(index).or_else(|| {
            self.free_owners
                .get(self.free_order(index)?)?
                .placement()?
                .local_source()
        })
    }
    pub(super) fn local_element_mut(
        &mut self,
        index: usize,
    ) -> Option<&mut super::element_panel::ElementPanelSource> {
        let payload = if let Some(order) = self.free_order(index) {
            match &mut self.free_owners[order].item {
                FreeItem::Layout(layout) => &mut layout.payload,
                FreeItem::Placement(placement) => return placement.local_source_mut(),
            }
        } else {
            &mut self.owners.get_mut(index)?.as_mut()?.payload
        };
        match payload {
            Payload::Element(source) => Some(Arc::make_mut(source)),
            _ => None,
        }
    }

    pub fn element(&self, index: usize) -> Option<&super::element_panel::ElementPanelSource> {
        match self.payload(index)? {
            Payload::Element(element) => Some(element),
            _ => None,
        }
    }
    pub fn fixed(&self, index: usize) -> Option<&crate::composition::FixedPanel> {
        match self.payload(index)? {
            Payload::Fixed(image) => Some(image),
            _ => None,
        }
    }
    pub fn canvas(&self, index: usize) -> Option<&Canvas> {
        match self.payload(index)? {
            Payload::Canvas(canvas) => Some(canvas.as_ref()),
            _ => None,
        }
    }
    pub fn canvas_mut(&mut self, index: usize) -> Option<&mut Canvas> {
        // A descendant edit detaches this occurrence from its native binding.
        if self.content_origin(index).is_some() {
            self.set_content_origin(index, None);
        }
        match self.payload_mut(index)? {
            Payload::Canvas(canvas) => Some(Arc::make_mut(canvas)),
            _ => None,
        }
    }
    pub(super) fn payload(&self, index: usize) -> Option<&Payload> {
        if let Some(owner) = self.owners.get(index) {
            return owner.as_ref().map(|owner| &owner.payload);
        }
        self.free_order(index)
            .and_then(|order| self.free_owners[order].layout_payload())
    }

    pub(super) fn payload_mut(&mut self, index: usize) -> Option<&mut Payload> {
        if index < self.owners.len() {
            return self.owners[index].as_mut().map(|owner| &mut owner.payload);
        }
        let order = index.checked_sub(self.owners.len())?;
        self.free_owners
            .get_mut(order)
            .and_then(FreeOwner::layout_payload_mut)
    }

    pub(super) fn content_origin(&self, index: usize) -> Option<&crate::data::DataSourceInfo> {
        if let Some(owner) = self.owners.get(index) {
            return owner.as_ref()?.content_origin.as_ref();
        }
        self.free_order(index)
            .and_then(|order| self.free_owners[order].content_origin.as_ref())
    }
    pub(super) fn set_content_origin(
        &mut self,
        index: usize,
        origin: Option<crate::data::DataSourceInfo>,
    ) {
        if index < self.owners.len() {
            self.owners[index]
                .as_mut()
                .expect("actual content owner")
                .content_origin = origin;
        } else if let Some(order) = self.free_order(index) {
            self.free_owners[order].content_origin = origin;
        }
    }

    pub(super) fn vacant(&self, index: usize) -> bool {
        matches!(self.payload(index), Some(Payload::Vacant))
    }

    pub fn reservation(&self, index: usize) -> Option<(f64, f64)> {
        match self.payload(index)? {
            Payload::Reserved(minimum) => Some(*minimum),
            _ => None,
        }
    }
    pub fn plots(&self) -> impl ExactSizeIterator<Item = Option<&PlotDescription>> {
        (0..self.len()).map(|index| self.plot(index))
    }
    pub fn texts(&self) -> impl ExactSizeIterator<Item = Option<&PanelProse>> {
        (0..self.len()).map(|index| self.text(index))
    }
    pub fn elements(
        &self,
    ) -> impl ExactSizeIterator<Item = Option<&super::element_panel::ElementPanelSource>> {
        (0..self.len()).map(|index| self.element(index))
    }
    pub(super) fn footprint(&self, index: usize) -> Option<Footprint> {
        self.owners
            .get(index)?
            .as_ref()
            .map(|owner| owner.footprint)
    }
    pub fn anchor(&self, row: usize, column: usize) -> Option<usize> {
        if row >= self.rows || column >= self.columns {
            return None;
        }
        if self.facets.is_some() {
            return self
                .owners
                .binary_search_by_key(&(row, column), |owner| {
                    let f = owner.as_ref().expect("occupied facet").footprint;
                    (f.row, f.column)
                })
                .ok();
        }
        self.occupancy[row * self.columns + column]
    }

    pub fn slots(&self) -> impl Iterator<Item = PanelSlot> + '_ {
        self.owners.iter().flatten().map(Owner::slot)
    }

    pub fn free_panels(&self) -> impl Iterator<Item = FreePanel> + '_ {
        self.free_owners.iter().map(FreeOwner::descriptor)
    }

    pub fn named_free_panels(&self) -> Result<Vec<(Arc<str>, usize)>, Error> {
        let mut count = 0usize;
        for owner in &self.free_owners {
            crate::operation::check()?;
            if owner.name.is_some() {
                count = count.checked_add(1).ok_or_else(|| {
                    Error::Render("Canvas named free panel count overflowed".into())
                })?;
            }
        }
        let mut names = Vec::new();
        if count == 0 {
            return Ok(names);
        }
        crate::data::source::reserve_source(&mut names, count)?;
        for owner in &self.free_owners {
            crate::operation::check()?;
            if let Some(name) = &owner.name {
                names.push((Arc::clone(name), owner.decl_id));
            }
        }
        Ok(names)
    }

    pub fn slot(&self, index: usize) -> Option<PanelSlot> {
        self.owners.get(index)?.as_ref().map(Owner::slot)
    }

    fn find_named_grid(&self, name: &str) -> Option<usize> {
        if let Some(index) = &self.name_index {
            return index
                .get(name)
                .copied()
                .filter(|&owner| owner < self.owners.len());
        }
        self.owners
            .iter()
            .position(|owner| owner.as_ref().and_then(|owner| owner.name.as_deref()) == Some(name))
    }

    fn find_named_free(&self, name: &str) -> Option<usize> {
        if let Some(index) = &self.name_index {
            return index
                .get(name)
                .copied()
                .and_then(|owner| owner.checked_sub(self.owners.len()))
                .filter(|&order| order < self.free_owners.len());
        }
        self.free_owners
            .iter()
            .position(|owner| owner.name.as_deref() == Some(name))
    }

    fn find_named(&self, name: &str) -> Option<usize> {
        if let Some(index) = &self.name_index {
            return index.get(name).copied();
        }
        self.find_named_grid(name).or_else(|| {
            self.find_named_free(name)
                .map(|order| self.owners.len() + order)
        })
    }

    pub(super) fn unknown_name_error(name: &str) -> Error {
        Error::Data(
            Diagnostic::new(
                DiagnosticKind::UnknownKey {
                    key: Some(RawKey::from(name)),
                },
                format!("Canvas has no panel named {name:?}"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
        )
    }

    fn reserve_name_index(&mut self, additional: usize) -> crate::Result<()> {
        if let Some(index) = self.name_index.as_mut() {
            crate::operation::check()?;
            index.try_reserve(additional).map_err(|error| {
                Error::Render(format!("Canvas panel name index reservation: {error}").into())
            })?;
        }
        Ok(())
    }

    fn record_name_index(&mut self, name: Option<&Arc<str>>, owner: usize) {
        if let (Some(index), Some(name)) = (self.name_index.as_mut(), name) {
            index.insert(Arc::clone(name), owner);
        }
    }

    fn named_owner_count(&self) -> crate::Result<usize> {
        let mut count = 0usize;
        for owner in &self.owners {
            crate::operation::check()?;
            if owner.as_ref().is_some_and(|o| o.name.is_some()) {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Canvas panel name count overflowed".into()))?;
            }
        }
        for owner in &self.free_owners {
            crate::operation::check()?;
            if owner.name.is_some() {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Canvas panel name count overflowed".into()))?;
            }
        }
        Ok(count)
    }

    pub(crate) fn build_name_index(&self) -> crate::Result<std::collections::HashMap<&str, usize>> {
        let count = self.named_owner_count()?;
        let mut index = std::collections::HashMap::new();
        if count == 0 {
            return Ok(index);
        }
        index.try_reserve(count).map_err(|error| {
            Error::Render(format!("Canvas panel name index reservation: {error}").into())
        })?;
        for (slot, owner) in self.owners.iter().enumerate() {
            crate::operation::check()?;
            if let Some(name) = owner.as_ref().and_then(|o| o.name.as_deref()) {
                index.entry(name).or_insert(slot);
            }
        }
        for (order, owner) in self.free_owners.iter().enumerate() {
            crate::operation::check()?;
            if let Some(name) = owner.name.as_deref() {
                index.entry(name).or_insert(self.owners.len() + order);
            }
        }
        Ok(index)
    }

    fn build_owned_name_index(
        &self,
        additional: usize,
    ) -> crate::Result<std::collections::HashMap<Arc<str>, usize>> {
        let count = self.named_owner_count()?;
        let total = count
            .checked_add(additional)
            .ok_or_else(|| Error::Render("Canvas panel name count overflowed".into()))?;
        let mut index = std::collections::HashMap::new();
        if total > 0 {
            index.try_reserve(total).map_err(|error| {
                Error::Render(format!("Canvas panel name index reservation: {error}").into())
            })?;
        }
        for (slot, owner) in self.owners.iter().enumerate() {
            crate::operation::check()?;
            if let Some(name) = owner.as_ref().and_then(|o| o.name.as_ref()) {
                index.insert(Arc::clone(name), slot);
            }
        }
        for (order, owner) in self.free_owners.iter().enumerate() {
            crate::operation::check()?;
            if let Some(name) = owner.name.as_ref() {
                index.insert(Arc::clone(name), self.owners.len() + order);
            }
        }
        Ok(index)
    }

    pub fn named_index(&self, name: &str) -> crate::Result<usize> {
        self.find_named(name)
            .ok_or_else(|| Self::unknown_name_error(name))
    }

    pub fn named_grid_index(&self, name: &str) -> crate::Result<usize> {
        if let Some(index) = self.find_named_grid(name) {
            return Ok(index);
        }
        if self.find_named_free(name).is_some() {
            return Err(Error::Data(
                format!("Canvas panel {name:?} is a free panel, not a grid slot").into(),
            ));
        }
        Err(Self::unknown_name_error(name))
    }

    pub fn anchor_index(&self, row: usize, column: usize) -> crate::Result<usize> {
        if !self.is_grid() {
            return Err(Error::Data("Canvas::free() has no grid cells".into()));
        }
        let index = self.anchor(row, column).ok_or_else(|| {
            Error::Data(format!("Canvas has no declared slot at ({row}, {column})").into())
        })?;
        let owner = self.owners[index].as_ref().expect("occupied anchor");
        if (owner.footprint.row, owner.footprint.column) != (row, column) {
            return Err(Error::Data(
                format!(
                    "Canvas cell ({row}, {column}) is covered by anchor ({}, {})",
                    owner.footprint.row, owner.footprint.column
                )
                .into(),
            ));
        }
        Ok(index)
    }

    pub fn resolve_step(&self, step: &PanelStep) -> crate::Result<usize> {
        if let Some(facets) = &self.facets {
            let PanelStep::Facet(cell) = step else {
                return Err(Error::Data(
                    format!("expected an original facet address, got {step:?}").into(),
                ));
            };
            return facets
                .slots
                .get(cell)
                .copied()
                .ok_or_else(|| Error::Data(format!("unknown facet {cell:?}").into()));
        }
        match step {
            PanelStep::Cell(row, column) => self.anchor_index(*row, *column),
            PanelStep::Named(name) => self.named_index(name),
            PanelStep::Free(id) => self
                .free_index_by_id(*id)
                .ok_or_else(|| Error::Data(format!("Canvas has no free panel #{id}").into())),
            _ => Err(Error::Data(
                format!("expected a direct Canvas panel address, got {step:?}").into(),
            )),
        }
    }

    pub fn resolve_free_order(&self, path: &PanelPath) -> crate::Result<usize> {
        let [step] = path.steps() else {
            return Err(Error::Data(
                format!("expected a direct Canvas free panel path, got {path:?}").into(),
            ));
        };
        match step {
            PanelStep::Free(id) => self
                .free_order_by_id(*id)
                .ok_or_else(|| Error::Data(format!("Canvas has no free panel #{id}").into())),
            PanelStep::Named(name) => {
                if let Some(order) = self.find_named_free(name) {
                    Ok(order)
                } else if self.find_named_grid(name).is_some() {
                    Err(Error::Data(
                        format!("Canvas panel {name:?} is a grid panel, not a free panel").into(),
                    ))
                } else {
                    Err(Self::unknown_name_error(name))
                }
            }
            PanelStep::Cell(row, column) => Err(Error::Data(
                format!("Canvas cell ({row}, {column}) is a grid panel, not a free panel").into(),
            )),
            _ => Err(Error::Data(
                format!("expected a direct Canvas free panel path, got {path:?}").into(),
            )),
        }
    }

    pub fn get_free_rect(&self, path: &PanelPath) -> Option<LayoutRect> {
        self.resolve_free_order(path)
            .ok()
            .and_then(|order| self.free_owners[order].rect())
    }

    pub fn set_free_rect(&mut self, path: &PanelPath, rect: LayoutRect) -> crate::Result<()> {
        let order = self.resolve_free_order(path)?;
        match &mut self.free_owners[order].item {
            FreeItem::Layout(layout) => {
                layout.rect = rect;
                Ok(())
            }
            FreeItem::Placement(_) => Err(Error::Data(
                "free panel was not declared with a LayoutRect".into(),
            )),
        }
    }

    pub fn validate_new_free_name(&self, name: &str) -> crate::Result<()> {
        if name.is_empty() {
            return Err(Error::Data("Canvas panel name must not be empty".into()));
        }
        if let Some(other) = self.find_named_grid(name) {
            let footprint = self.footprint(other).expect("named owner");
            return Err(Error::Data(
                format!(
                    "Canvas panel name {name:?} already belongs to anchor ({}, {})",
                    footprint.row, footprint.column
                )
                .into(),
            ));
        }
        if self.find_named_free(name).is_some() {
            return Err(Error::Data(
                format!("Canvas panel name {name:?} already belongs to a free panel").into(),
            ));
        }
        Ok(())
    }

    fn refresh_free_name_indices(&mut self) {
        let base = self.owners.len();
        let free_owners = &self.free_owners;
        if let Some(index) = self.name_index.as_mut() {
            for (order, owner) in free_owners.iter().enumerate() {
                if let Some(name) = &owner.name {
                    if let Some(slot) = index.get_mut(name.as_ref()) {
                        *slot = base + order;
                    }
                }
            }
        }
    }

    pub(super) fn resolve_free_batch(
        &self,
        paths: impl IntoIterator<Item = PanelPath>,
    ) -> crate::Result<Vec<usize>> {
        let mut orders = crate::data::source::collect_source(paths.into_iter().map(|path| {
            crate::operation::check()?;
            self.resolve_free_order(&path)
        }))?;
        orders.sort_unstable();
        for pair in orders.windows(2) {
            if pair[0] == pair[1] {
                return Err(Error::Data(
                    format!(
                        "free panel batch repeats target {}",
                        self.owner_label(self.owners.len() + pair[0])
                    )
                    .into(),
                ));
            }
        }
        Ok(orders)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one pass plans, validates, applies and indexes an atomic free-panel reorder"
    )]
    pub(super) fn move_free(
        &mut self,
        orders: &[usize],
        order: &crate::layout::PanelOrder,
    ) -> crate::Result<Option<Vec<usize>>> {
        let anchor = match order {
            crate::layout::PanelOrder::Before(path) | crate::layout::PanelOrder::After(path) => {
                let anchor = self.resolve_free_order(path)?;
                if let Ok(selected) = orders.binary_search(&anchor) {
                    let is_self = orders.len() == 1 && selected == 0;
                    return Err(Error::Data(
                        if is_self {
                            "move_free_panels() cannot anchor a free panel relative to itself"
                        } else {
                            "move_free_panels() anchor cannot be one of the moved free panels"
                        }
                        .into(),
                    ));
                }
                Some((
                    anchor,
                    matches!(order, crate::layout::PanelOrder::Before(_)),
                ))
            }
            crate::layout::PanelOrder::Above | crate::layout::PanelOrder::Below => None,
        };
        debug_assert!(orders.windows(2).all(|pair| pair[0] < pair[1]));
        let free_len = self.free_owners.len();
        let remaining_len = free_len - orders.len();
        let insert_index = match order {
            crate::layout::PanelOrder::Above => remaining_len,
            crate::layout::PanelOrder::Below => 0,
            crate::layout::PanelOrder::Before(_) | crate::layout::PanelOrder::After(_) => {
                let (anchor, before) = anchor.expect("anchored free-panel order");
                let preceding_selected = orders.partition_point(|&selected| selected < anchor);
                let anchor_remaining = anchor - preceding_selected;
                if before {
                    anchor_remaining
                } else {
                    anchor_remaining + 1
                }
            }
        };
        let mut mapping = Vec::new();
        crate::data::source::reserve_source(&mut mapping, free_len)?;
        let mut selected_cursor = 0usize;
        let mut remaining_pos = 0usize;
        let mut changed = false;
        for old in 0..free_len {
            crate::operation::check()?;
            let new_order = if selected_cursor < orders.len() && orders[selected_cursor] == old {
                let new_order = insert_index + selected_cursor;
                selected_cursor += 1;
                new_order
            } else {
                let new_order = if remaining_pos < insert_index {
                    remaining_pos
                } else {
                    remaining_pos + orders.len()
                };
                remaining_pos += 1;
                new_order
            };
            changed |= new_order != old;
            mapping.push(new_order);
        }
        if !changed {
            return Ok(None);
        }
        if free_len >= FREE_LOOKUP_VISITED {
            return Err(Error::Render("Canvas free panel count overflowed".into()));
        }
        if let Some(lookup) = self.free_lookup.as_mut() {
            lookup.clear();
        } else {
            let mut lookup = std::collections::HashMap::new();
            lookup.try_reserve(free_len).map_err(|error| {
                Error::Render(format!("Canvas free-panel id index reservation: {error}").into())
            })?;
            self.free_lookup = Some(lookup);
        }
        for start in 0..free_len {
            if mapping[start] & FREE_LOOKUP_VISITED != 0 {
                continue;
            }
            let destination = mapping[start];
            if destination == start {
                mapping[start] |= FREE_LOOKUP_VISITED;
                continue;
            }
            let mut item_old = start;
            loop {
                let target = mapping[item_old] & !FREE_LOOKUP_VISITED;
                if target == start {
                    mapping[item_old] |= FREE_LOOKUP_VISITED;
                    break;
                }
                self.free_owners.swap(start, target);
                mapping[item_old] |= FREE_LOOKUP_VISITED;
                item_old = target;
            }
        }
        for entry in &mut mapping {
            *entry &= !FREE_LOOKUP_VISITED;
        }
        self.refresh_free_name_indices();
        if let Some(lookup) = self.free_lookup.as_mut() {
            for (order, owner) in self.free_owners.iter().enumerate() {
                lookup.insert(owner.decl_id, order);
            }
        }
        Ok(Some(mapping))
    }

    pub(super) fn remove_free(&mut self, orders: &[usize]) -> crate::Result<Vec<Option<usize>>> {
        debug_assert!(orders.windows(2).all(|pair| pair[0] < pair[1]));
        let free_len = self.free_owners.len();
        let mut mapping = Vec::new();
        crate::data::source::reserve_source(&mut mapping, free_len)?;
        let mut next = 0usize;
        for old in 0..free_len {
            crate::operation::check()?;
            if orders.binary_search(&old).is_ok() {
                mapping.push(None);
            } else {
                mapping.push(Some(next));
                next += 1;
            }
        }
        let new_lookup = if self.free_lookup.is_none() {
            let mut lookup = std::collections::HashMap::new();
            lookup.try_reserve(next).map_err(|error| {
                Error::Render(format!("Canvas free-panel id index reservation: {error}").into())
            })?;
            Some(lookup)
        } else {
            None
        };
        if let Some(index) = self.name_index.as_mut() {
            for &order in orders {
                let owner = &self.free_owners[order];
                if let Some(name) = &owner.name {
                    let absolute = self.owners.len() + order;
                    if index.get(name.as_ref()) == Some(&absolute) {
                        index.remove(name.as_ref());
                    }
                }
            }
        }
        let mut old = 0usize;
        self.free_owners.retain(|_| {
            let keep = mapping[old].is_some();
            old += 1;
            keep
        });
        self.refresh_free_name_indices();
        let lookup = if let Some(mut lookup) = new_lookup {
            for (order, owner) in self.free_owners.iter().enumerate() {
                lookup.insert(owner.decl_id, order);
            }
            lookup
        } else {
            let lookup = self
                .free_lookup
                .as_mut()
                .expect("existing free-panel id index");
            lookup.clear();
            for (order, owner) in self.free_owners.iter().enumerate() {
                lookup.insert(owner.decl_id, order);
            }
            return Ok(mapping);
        };
        self.free_lookup = Some(lookup);
        Ok(mapping)
    }

    pub(super) fn replace_free_order(
        &mut self,
        order: usize,
        mut payload: Payload,
    ) -> crate::Result<()> {
        crate::operation::check()?;
        let Some(owner) = self.free_owners.get(order) else {
            return Err(Error::Data("Canvas has no such free panel".into()));
        };
        if !owner.is_layout() {
            return Err(Error::Data(
                "free panel was not declared with a LayoutRect; replace its placement declaration instead"
                    .into(),
            ));
        }
        let decl_id = owner.decl_id;
        let panel = PanelPath::root().free_panel(decl_id);
        let identity = crate::data::InstanceId::new();
        if let Payload::Plot(plot) = &mut payload {
            crate::elements::ops::path_text::install(
                plot,
                crate::elements::ops::path_text::Scope {
                    root: &self.root_id,
                    ancestors: &crate::elements::AncestorChain::EMPTY,
                    placement: &identity,
                    declaring_panel: &panel,
                },
            )?;
        }
        let FreeItem::Layout(layout) = &self.free_owners[order].item else {
            unreachable!("checked layout free item")
        };
        let rect = layout.rect;
        let owner = &mut self.free_owners[order];
        owner.identity = identity;
        owner.item = FreeItem::Layout(Box::new(LayoutFree { rect, payload }));
        owner.content_origin = None;
        Ok(())
    }

    pub(super) fn replace_placement_free_order(
        &mut self,
        order: usize,
        placement: crate::composition::Placement,
    ) -> crate::Result<()> {
        crate::operation::check()?;
        if self.free_owners.get(order).is_none() {
            return Err(Error::Data("Canvas has no such free panel".into()));
        }
        let placement = placement.install_local()?;
        let identity = crate::data::InstanceId::new();
        let owner = &mut self.free_owners[order];
        owner.identity = identity;
        owner.item = FreeItem::Placement(Box::new(placement));
        owner.content_origin = None;
        Ok(())
    }

    pub(super) fn insert_free(
        &mut self,
        name: Option<String>,
        rect: LayoutRect,
        mut payload: Payload,
    ) -> crate::Result<PanelPath> {
        if let Some(name) = name.as_deref() {
            self.validate_new_free_name(name)?;
        }
        let decl_id = self.next_free_id;
        if u32::try_from(decl_id).is_err() {
            return Err(Error::Data("Canvas free-panel identity overflowed".into()));
        }
        let next_id = decl_id
            .checked_add(1)
            .ok_or_else(|| Error::Data("Canvas free-panel identity overflowed".into()))?;
        let identity = crate::data::InstanceId::new();
        let panel = PanelPath::root().free_panel(decl_id);
        if let Payload::Plot(plot) = &mut payload {
            crate::elements::ops::path_text::install(
                plot,
                crate::elements::ops::path_text::Scope {
                    root: &self.root_id,
                    ancestors: &crate::elements::AncestorChain::EMPTY,
                    placement: &identity,
                    declaring_panel: &panel,
                },
            )?;
        }
        self.push_free_item(
            name,
            decl_id,
            next_id,
            identity,
            FreeItem::Layout(Box::new(LayoutFree { rect, payload })),
        )?;
        Ok(panel)
    }

    pub(super) fn insert_free_placement(
        &mut self,
        name: Option<String>,
        restored_id: Option<usize>,
        placement: crate::composition::Placement,
    ) -> crate::Result<PanelPath> {
        let decl_id = restored_id.unwrap_or(self.next_free_id);
        if restored_id.is_some() && self.free_order_by_id(decl_id).is_some() {
            return Err(Error::Data(
                format!("duplicate free_panel {decl_id}").into(),
            ));
        }
        if u32::try_from(decl_id).is_err() {
            return Err(Error::Data("Canvas free-panel identity overflowed".into()));
        }
        let next_id = decl_id
            .checked_add(1)
            .ok_or_else(|| Error::Data("Canvas free-panel identity overflowed".into()))?;
        let identity = crate::data::InstanceId::new();
        let panel = PanelPath::root().free_panel(decl_id);
        self.push_free_item(
            name,
            decl_id,
            next_id.max(self.next_free_id),
            identity,
            FreeItem::Placement(Box::new(placement.install_local()?)),
        )?;
        Ok(panel)
    }

    fn push_free_item(
        &mut self,
        name: Option<String>,
        decl_id: usize,
        next_id: usize,
        identity: crate::data::InstanceId,
        item: FreeItem,
    ) -> crate::Result<()> {
        let name = name.map(Arc::<str>::from);
        let owner_index = self
            .owners
            .len()
            .checked_add(self.free_owners.len())
            .ok_or_else(|| Error::Render("Canvas panel index overflowed".into()))?;
        let rebuilt_index = match (self.name_index.is_none(), name.as_ref()) {
            (true, Some(owner_name)) => {
                let mut index = self.build_owned_name_index(1)?;
                index.insert(Arc::clone(owner_name), owner_index);
                Some(index)
            }
            (false, Some(_)) => {
                crate::operation::check()?;
                self.name_index
                    .as_mut()
                    .expect("existing name index")
                    .try_reserve(1)
                    .map_err(|error| {
                        Error::Render(
                            format!("Canvas panel name index reservation: {error}").into(),
                        )
                    })?;
                None
            }
            _ => None,
        };
        crate::operation::check()?;
        let free_order = self.free_owners.len();
        let existing_lookup = self.free_lookup.is_some();
        let mut prepared_lookup = None;
        if existing_lookup {
            self.free_lookup
                .as_mut()
                .expect("existing free-panel id index")
                .try_reserve(1)
                .map_err(|error| {
                    Error::Render(format!("Canvas free-panel id index reservation: {error}").into())
                })?;
        } else if decl_id != free_order {
            let mut lookup = std::collections::HashMap::new();
            lookup
                .try_reserve(free_order.saturating_add(1))
                .map_err(|error| {
                    Error::Render(format!("Canvas free-panel id index reservation: {error}").into())
                })?;
            for (order, owner) in self.free_owners.iter().enumerate() {
                lookup.insert(owner.decl_id, order);
            }
            prepared_lookup = Some(lookup);
        }
        crate::layout::fit::reserve_growth(&mut self.free_owners, 1, "Canvas free item storage")?;
        if let Some(lookup) = prepared_lookup {
            self.free_lookup = Some(lookup);
        }
        if let Some(index) = rebuilt_index {
            self.name_index = Some(index);
        } else if let (Some(index), Some(owner_name)) = (self.name_index.as_mut(), &name) {
            index.insert(Arc::clone(owner_name), owner_index);
        }
        self.free_owners.push(FreeOwner {
            decl_id,
            identity,
            item,
            content_origin: None,
            name,
        });
        if let Some(lookup) = self.free_lookup.as_mut() {
            lookup.insert(decl_id, free_order);
        }
        self.next_free_id = next_id;
        Ok(())
    }

    pub fn name(&mut self, row: usize, column: usize, name: &str) -> crate::Result<()> {
        let index = self.anchor_index(row, column)?;
        if name.is_empty() {
            return Err(Error::Data("Canvas panel name must not be empty".into()));
        }
        if let Some(other) = self.find_named_grid(name) {
            if other != index {
                let footprint = self.footprint(other).expect("named owner");
                return Err(Error::Data(
                    format!(
                        "Canvas panel name {name:?} already belongs to anchor ({}, {})",
                        footprint.row, footprint.column
                    )
                    .into(),
                ));
            }
        }
        if self.find_named_free(name).is_some() {
            return Err(Error::Data(
                format!("Canvas panel name {name:?} already belongs to a free panel").into(),
            ));
        }
        let new_name = Arc::<str>::from(crate::data::source::copy_source_string(name)?);
        let old_name = self.owners[index]
            .as_ref()
            .and_then(|owner| owner.name.clone());
        if let Some(names) = self.name_index.as_mut() {
            crate::operation::check()?;
            names.try_reserve(1).map_err(|error| {
                Error::Render(format!("Canvas panel name index reservation: {error}").into())
            })?;
            if let Some(old_name) = old_name.as_ref() {
                if names.get(old_name.as_ref()) == Some(&index) {
                    names.remove(old_name.as_ref());
                }
            }
            names.insert(Arc::clone(&new_name), index);
        }
        self.owners[index].as_mut().expect("declared anchor").name = Some(new_name);
        Ok(())
    }

    pub fn reserve(&mut self, row: usize, column: usize, slot: ReservedSlot) -> crate::Result<()> {
        self.insert(
            Footprint {
                row,
                column,
                row_span: slot.row_span,
                column_span: slot.column_span,
            },
            Payload::Reserved(slot.minimum),
        )
    }

    pub(super) fn insert(&mut self, footprint: Footprint, payload: Payload) -> Result<(), Error> {
        self.place(footprint, payload, Overlap::Reject)
    }

    pub(super) fn replace(&mut self, footprint: Footprint, payload: Payload) -> Result<(), Error> {
        self.place(footprint, payload, Overlap::Replace)
    }

    pub(super) fn insert_named_vacant(
        &mut self,
        footprint: Footprint,
        name: Arc<str>,
    ) -> crate::Result<()> {
        self.place_named(footprint, Payload::Vacant, Overlap::Reject, Some(name))
    }

    pub(super) fn ensure_name_index(&mut self) -> crate::Result<()> {
        if self.name_index.is_none() {
            let index = self.build_owned_name_index(0)?;
            self.name_index = Some(index);
        }
        Ok(())
    }

    fn place(
        &mut self,
        footprint: Footprint,
        payload: Payload,
        overlap: Overlap,
    ) -> Result<(), Error> {
        self.place_named(footprint, payload, overlap, None)
    }

    fn place_named(
        &mut self,
        mut footprint: Footprint,
        payload: Payload,
        overlap: Overlap,
        incoming_name: Option<Arc<str>>,
    ) -> Result<(), Error> {
        if !self.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid cells; use panel_at() to place free panels".into(),
            ));
        }
        if self.facets.is_some() {
            return Err(Error::Data(
                "a facet requires an original facet address".into(),
            ));
        }
        // Filling an empty declared anchor consumes its whole slot; an explicit
        // different spanning rectangle still follows the normal overlap rules.
        let vacant = if matches!(overlap, Overlap::Reject)
            && !matches!(payload, Payload::Reserved(_) | Payload::Vacant)
        {
            self.anchor(footprint.row, footprint.column)
                .filter(|&index| {
                    (self.reservation(index).is_some() || self.vacant(index))
                        && self.footprint(index).is_some_and(|existing| {
                            (existing.row, existing.column) == (footprint.row, footprint.column)
                                && (existing == footprint
                                    || (footprint.row_span, footprint.column_span) == (1, 1))
                        })
                })
        } else {
            None
        };
        if let Some(index) = vacant {
            footprint = self.footprint(index).expect("empty declared anchor");
        }
        let row_end = footprint
            .row
            .checked_add(footprint.row_span)
            .filter(|&end| footprint.row_span > 0 && end <= self.rows);
        let column_end = footprint
            .column
            .checked_add(footprint.column_span)
            .filter(|&end| footprint.column_span > 0 && end <= self.columns);
        let (Some(row_end), Some(column_end)) = (row_end, column_end) else {
            return Err(Error::Data(
                "Canvas footprint is empty, overflowing or outside its declared grid".into(),
            ));
        };
        if matches!(overlap, Overlap::Reject) {
            for row in footprint.row..row_end {
                for column in footprint.column..column_end {
                    let occupied = self.occupancy[row * self.columns + column];
                    if let Some(owner) = occupied.filter(|owner| Some(*owner) != vacant) {
                        let footprint = self.footprint(owner).expect("occupied anchor");
                        return Err(Error::Data(
                            format!(
                                "Canvas footprint overlaps occupied cell ({row}, {column}) owned by anchor ({}, {})",
                                footprint.row, footprint.column
                            ).into(),
                        ));
                    }
                }
            }
        }
        let anchor = footprint.row * self.columns + footprint.column;
        let name = incoming_name.or_else(|| {
            self.owners[anchor]
                .as_ref()
                .filter(|owner| owner.footprint == footprint)
                .and_then(|owner| owner.name.clone())
        });
        let owner = self.new_owner(anchor, footprint, payload, name)?;
        if owner.name.is_some() {
            self.reserve_name_index(1)?;
        }
        // All validation and fallible resources precede mutation. Removing a
        // whole owner clears repeated occupancy hits without a second index.
        if let Some(index) = vacant {
            self.remove(index);
        } else if matches!(overlap, Overlap::Replace) {
            for row in footprint.row..row_end {
                for column in footprint.column..column_end {
                    if let Some(owner) = self.occupancy[row * self.columns + column] {
                        self.remove(owner);
                    }
                }
            }
        }
        self.record_name_index(owner.name.as_ref(), anchor);
        self.owners[anchor] = Some(owner);
        for row in footprint.row..row_end {
            for column in footprint.column..column_end {
                self.occupancy[row * self.columns + column] = Some(anchor);
            }
        }
        Ok(())
    }

    fn new_owner(
        &self,
        anchor: usize,
        footprint: Footprint,
        mut payload: Payload,
        name: Option<Arc<str>>,
    ) -> crate::Result<Owner> {
        let identity = crate::data::InstanceId::new();
        if let Payload::Plot(plot) = &mut payload {
            let panel = self.owner_path(anchor);
            crate::elements::ops::path_text::install(
                plot,
                crate::elements::ops::path_text::Scope {
                    root: &self.root_id,
                    ancestors: &crate::elements::AncestorChain::EMPTY,
                    placement: &identity,
                    declaring_panel: &panel,
                },
            )?;
        }
        Ok(Owner {
            identity,
            footprint,
            payload,
            content_origin: None,
            name,
        })
    }

    fn remove(&mut self, anchor: usize) {
        let owner = self.owners[anchor]
            .take()
            .expect("occupied slot has an owner");
        if let Some(name) = owner.name.as_ref() {
            if let Some(index) = self.name_index.as_mut() {
                if index.get(name.as_ref()) == Some(&anchor) {
                    index.remove(name.as_ref());
                }
            }
        }
        let footprint = owner.footprint;
        for row in footprint.row..footprint.row + footprint.row_span {
            for column in footprint.column..footprint.column + footprint.column_span {
                self.occupancy[row * self.columns + column] = None;
            }
        }
    }
}
