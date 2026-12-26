//! Owned native inputs and authored configuration, separate from an operation.

use std::path::{Path, PathBuf};

use super::panel_selection::PanelTarget;
use super::{
    AnnotationValues, Arc, AuthoredAxisSpec, BarPointLayer, BarSpacing, BooleanValues,
    CategoryOrders, CategoryValues, FacetSpec, GuideSpec, HeatmapLayout, HeatmapNullRowAnnotation,
    HistogramBins, HistogramComposite, HistogramStat, Labels, LegendPolicy, LinePathStyle,
    NumericFormat, PlotInput, PlotKind, PlotTextAnnotation, PointLayer, QqLine, RawOverlay,
    RegressionBand, SourceRows, Theme, WaterfallLabels,
};
use crate::stats::{Bandwidth, Kernel};

/// Single authoritative whole-owner declaration for primary `point_size` (`Scatter`).
#[derive(Debug, Clone)]
pub(crate) enum PointSizeDeclaration {
    Fixed(f64),
    Mapped(crate::NumericValues, crate::scales::SizeScale),
}

impl PointSizeDeclaration {
    pub(crate) const fn fixed(&self) -> Option<f64> {
        match self {
            Self::Fixed(r) => Some(*r),
            Self::Mapped(_, _) => None,
        }
    }

    pub(crate) const fn mapped(
        &self,
    ) -> Option<(&crate::NumericValues, &crate::scales::SizeScale)> {
        match self {
            Self::Fixed(_) => None,
            Self::Mapped(v, s) => Some((v, s)),
        }
    }
}

/// Explicit representative values for the primary `point_size` legend guide,
/// retaining their physical reference unit independently of source rebinding.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PointSizeLegendValues {
    pub(crate) values: Vec<f64>,
    pub(crate) unit: Option<crate::units::Unit>,
    pub(crate) relation: Option<crate::units::Equivalency>,
}

/// Single authoritative whole-owner declaration for primary `line_width` (`Line`).
#[derive(Debug, Clone)]
pub(crate) enum LineWidthDeclaration {
    Fixed(f64),
    Mapped(crate::NumericValues, crate::scales::WidthScale),
}

impl LineWidthDeclaration {
    pub(crate) const fn fixed(&self) -> Option<f64> {
        match self {
            Self::Fixed(w) => Some(*w),
            Self::Mapped(_, _) => None,
        }
    }

    pub(crate) const fn mapped(
        &self,
    ) -> Option<(&crate::NumericValues, &crate::scales::WidthScale)> {
        match self {
            Self::Fixed(_) => None,
            Self::Mapped(v, s) => Some((v, s)),
        }
    }
}

/// Host-assigned native scientific primary layer preserving its complete exact
/// [`PlotDescription`] (native input mode, stat preparation, intervals, roles, explicit
/// sub-theme, `element_overrides`, `source_rows`, and child identities) without flattening
/// into ad-hoc authored shapes (`B04` / `02` / `01a`).
#[derive(Clone)]
pub(crate) struct ScientificLayer {
    pub(crate) source: PlotDescription,
    pub(crate) name: Option<String>,
    pub(crate) visible: bool,
    pub(crate) facet_target: Option<crate::elements::ViewTarget>,
    pub(crate) split: Option<CategoryValues>,
    pub(crate) split_col: Option<CategoryValues>,
    /// Selected original facet cell when extracted from a faceted source plot.
    pub(crate) source_view: Option<crate::layout::FacetCell>,
    /// Selected composite panel path when extracted from a composite source (`Marginal`/`Matrix`).
    pub(crate) source_region: Option<crate::layout::PanelPath>,
    pub(crate) x_axis: Option<crate::coordinates::AxisRef>,
    pub(crate) y_axis: Option<crate::coordinates::AxisRef>,
    pub(crate) clip: Option<crate::coordinates::DataClip>,
    pub(crate) domain_use: crate::elements::DomainUse,
    /// The key itself lives only on the scientific source. Explicit attachment
    /// directives also control automatic mapping policy and the attachment codec.
    pub(crate) key_from_overlay: bool,
    /// Accent rotation offset applied only when the source carries no explicit theme/color override
    /// and no categorical/continuous color mapping so overlaid single-series stay distinguishable.
    pub(crate) color_offset: usize,
    pub(crate) from_read_element: bool,
}

impl ScientificLayer {
    pub(crate) fn set_attachment_key(&mut self, key: crate::elements::LayerKey) {
        // An explicit Auto clears the inherited key and remains a reset on export.
        self.key_from_overlay = true;
        self.source.payload_mut().series_key = key;
    }

    pub(crate) fn attachment_key(&self) -> &crate::elements::LayerKey {
        if self.key_from_overlay {
            &self.source.payload.series_key
        } else {
            &crate::elements::LayerKey::Auto
        }
    }

    /// Whole-plot overlay also transfers the native point additions and the
    /// source's guide settings. A read of one primary never requests those.
    pub(crate) fn from_overlay(source: &PlotDescription, color_offset: usize) -> Self {
        use crate::elements::LayerSlot;
        use std::collections::HashSet;

        let mut primary = source.primary_snapshot(&source.identity);
        let original = &source.payload;
        let p = primary.payload_mut();
        p.point_layers.clone_from(&original.point_layers);
        p.point_layer_slots.clone_from(&original.point_layer_slots);
        p.bar_point_layers.clone_from(&original.bar_point_layers);
        p.bar_point_layer_slots
            .clone_from(&original.bar_point_layer_slots);
        // Draw order uses sparse slots; row edits use declaration identities.
        // Index each once, preserving source order even after moves and removals.
        let slots: HashSet<_> = original
            .point_layer_slots
            .iter()
            .chain(&original.bar_point_layer_slots)
            .collect();
        p.layer_draw_order = original
            .layer_draw_order
            .iter()
            .copied()
            .filter(|slot| match slot {
                LayerSlot::Primary => true,
                LayerSlot::Added(id) => slots.contains(id),
            })
            .collect();
        if !original.element_overrides.is_empty() {
            let owners: HashSet<_> = original
                .point_layers
                .iter()
                .map(|pl| &pl.identity)
                .chain(original.bar_point_layers.iter().map(|pl| &pl.identity))
                .collect();
            p.element_overrides.extend(
                original
                    .element_overrides
                    .iter()
                    .filter(|(key, _)| owners.contains(&key.instance))
                    .map(|(key, edit)| (key.clone(), edit.clone())),
            );
        }
        p.alpha_label_formats
            .clone_from(&original.alpha_label_formats);
        p.color_label_format
            .clone_from(&original.color_label_format);
        p.point_size_label_format
            .clone_from(&original.point_size_label_format);
        p.line_width_label_format
            .clone_from(&original.line_width_label_format);
        p.scale_color_formats
            .clone_from(&original.scale_color_formats);
        p.legend_policy = original.legend_policy;
        p.legend_content.clone_from(&original.legend_content);
        p.text_layouts.clone_from(&original.text_layouts);
        Self::new(primary, color_offset, false)
    }

    pub(crate) fn from_snapshot(source: PlotDescription, color_offset: usize) -> Self {
        Self::new(source, color_offset, true)
    }

    fn new(source: PlotDescription, color_offset: usize, from_read_element: bool) -> Self {
        let visible = source.primary_visible_spec();
        // The attachment operation mints the whole subtree together.
        Self {
            source,
            name: None,
            visible,
            facet_target: None,
            split: None,
            split_col: None,
            source_view: None,
            source_region: None,
            x_axis: None,
            y_axis: None,
            clip: None,
            domain_use: crate::elements::DomainUse::Include,
            key_from_overlay: false,
            color_offset,
            from_read_element,
        }
    }

    pub(crate) fn row_count(&self) -> Option<usize> {
        let n = self.source.input_ref().len();
        (n > 0).then_some(n)
    }

    pub(crate) fn set_visible(&mut self, visible: Option<bool>) {
        self.visible = visible.unwrap_or(true);
        self.source.set_primary_visible(visible);
    }
}

/// Content stored in an attached `LayerSlot::Added(slot)` entry.
#[derive(Clone)]
pub(crate) enum AddedLayerContent {
    Authored(Box<crate::elements::AuthoredLayer>),
    Scientific(Box<ScientificLayer>),
}

impl AddedLayerContent {
    fn guide(&self) -> Option<&GuideSpec> {
        let Self::Authored(layer) = self else {
            return None;
        };
        let [el] = layer.elements.as_slice() else {
            return None;
        };
        el.get_guide()
    }

    pub(crate) fn validate_note(
        &self,
        host: &PlotDescription,
        mounted: Option<&crate::layout::FacetCell>,
    ) -> crate::Result<()> {
        if let Self::Authored(layer) = self {
            if let Some(element) = layer.panel_annotation() {
                crate::spec::validate_note_target(
                    host,
                    self.facet_target(),
                    mounted,
                    element.get_at().expect("panel annotation"),
                    element.kind.declared_text().expect("panel annotation"),
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn is_panel_note(&self) -> bool {
        matches!(self, Self::Authored(layer) if layer.panel_annotation().is_some())
    }

    pub(crate) fn with_fresh_identity(mut self) -> Self {
        self.refresh_identity();
        self
    }

    pub(crate) fn refresh_identity(&mut self) {
        match self {
            Self::Authored(a) => a.refresh_identity(|_, _| {}),
            Self::Scientific(s) => {
                s.source.refresh_scientific_identity();
            }
        }
    }

    pub(crate) fn id(&self) -> &crate::data::InstanceId {
        match self {
            Self::Authored(a) => &a.id,
            Self::Scientific(s) => &s.source.identity,
        }
    }

    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Self::Authored(a) => a.name.as_deref(),
            Self::Scientific(s) => s.name.as_deref(),
        }
    }

    pub(crate) fn set_name(&mut self, name: Option<String>) {
        match self {
            Self::Authored(a) => a.name = name,
            Self::Scientific(s) => s.name = name,
        }
    }

    pub(crate) fn visible(&self) -> bool {
        match self {
            Self::Authored(a) => a.visible,
            Self::Scientific(s) => s.visible,
        }
    }

    pub(crate) fn row_count(&self) -> Option<usize> {
        match self {
            Self::Authored(a) => a.row_count(),
            Self::Scientific(s) => s.row_count(),
        }
    }

    pub(crate) fn x_axis(&self) -> Option<&crate::coordinates::AxisRef> {
        match self {
            Self::Authored(a) => a.x_axis.as_ref(),
            Self::Scientific(s) => s.x_axis.as_ref(),
        }
    }

    pub(crate) fn y_axis(&self) -> Option<&crate::coordinates::AxisRef> {
        match self {
            Self::Authored(a) => a.y_axis.as_ref(),
            Self::Scientific(s) => s.y_axis.as_ref(),
        }
    }

    pub(crate) fn facet_target(&self) -> Option<&crate::elements::ViewTarget> {
        match self {
            Self::Authored(a) => a.facet_target.as_ref(),
            Self::Scientific(s) => s.facet_target.as_ref(),
        }
    }

    pub(crate) fn domain_use(&self) -> crate::elements::DomainUse {
        match self {
            Self::Authored(a) => a.domain_use,
            Self::Scientific(s) => s.domain_use,
        }
    }

    pub(crate) fn layer_key(&self) -> &crate::elements::LayerKey {
        match self {
            Self::Authored(a) => &a.layer_key,
            Self::Scientific(s) => s.attachment_key(),
        }
    }
}

/// One monotonically addressed attached layer (`LayerSlot::Added(slot)`).
#[derive(Clone)]
pub(crate) struct AddedLayerEntry {
    pub(crate) slot: usize,
    pub(crate) content: AddedLayerContent,
}

impl AddedLayerEntry {
    pub(crate) fn guide(&self) -> Option<&GuideSpec> {
        self.content.guide()
    }

    pub(crate) fn authored(slot: usize, layer: crate::elements::AuthoredLayer) -> Self {
        Self {
            slot,
            content: AddedLayerContent::Authored(Box::new(layer)),
        }
    }

    pub(crate) fn scientific(slot: usize, layer: ScientificLayer) -> Self {
        Self {
            slot,
            content: AddedLayerContent::Scientific(Box::new(layer)),
        }
    }

    pub(crate) fn id(&self) -> &crate::data::InstanceId {
        self.content.id()
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.content.name()
    }

    pub(crate) fn visible(&self) -> bool {
        self.content.visible()
    }

    pub(crate) fn as_authored(&self) -> Option<&crate::elements::AuthoredLayer> {
        match &self.content {
            AddedLayerContent::Authored(a) => Some(a),
            AddedLayerContent::Scientific(_) => None,
        }
    }

    pub(crate) fn as_authored_mut(&mut self) -> Option<&mut crate::elements::AuthoredLayer> {
        match &mut self.content {
            AddedLayerContent::Authored(a) => Some(a),
            AddedLayerContent::Scientific(_) => None,
        }
    }

    pub(crate) fn as_scientific(&self) -> Option<&ScientificLayer> {
        match &self.content {
            AddedLayerContent::Scientific(s) => Some(s),
            AddedLayerContent::Authored(_) => None,
        }
    }

    pub(crate) fn as_scientific_mut(&mut self) -> Option<&mut ScientificLayer> {
        match &mut self.content {
            AddedLayerContent::Scientific(s) => Some(s),
            AddedLayerContent::Authored(_) => None,
        }
    }
}

/// Normalized component DTO accepted by Plot component attachment methods.
///
/// This is an attachment conversion type, not stored readback state. Use
/// [`Plot::get_components`](crate::Plot::get_components) for borrowed views of
/// attached declarations in declaration order.
#[derive(Clone)]
pub struct PlotComponent {
    pub(crate) origin: Option<crate::data::DataSourceInfo>,
    pub(crate) target: Option<crate::elements::ViewTarget>,
    pub(crate) kind: PlotComponentKind,
}

#[derive(Clone)]
pub(crate) enum PlotComponentKind {
    GridLines {
        declaration: crate::coordinates::GridLines,
        input: Option<crate::coordinates::GridInput>,
    },
    Element {
        declaration: Box<crate::Element>,
        options: Option<crate::layout::ComponentOptions>,
    },
    Placement(Box<crate::composition::Placement>),
    Table {
        declaration: Arc<crate::Plot<crate::kind::Table>>,
        options: Option<crate::layout::ComponentOptions>,
    },
    Fixed {
        declaration: Box<crate::composition::PlotFixedSource>,
        options: Option<crate::layout::ComponentOptions>,
    },
    Text {
        declaration: crate::Text,
        options: Option<crate::layout::ComponentOptions>,
    },
    TextPanel {
        declaration: crate::layout::TextPanel,
        options: Option<crate::layout::ComponentOptions>,
    },
    Guide {
        declaration: PlotGuideDeclaration,
        options: Option<crate::layout::ComponentOptions>,
    },
}

/// Borrowed view of one attached Plot component in declaration order.
///
/// The view borrows the unique GridLines, Element, fixed-content, table, text,
/// axis, ticks, authored legend rail or floating placement declaration without
/// cloning its payload. `Plot::component` reattaches the exact source and
/// placement or rail options. `Plot::component_with` accepts rail views only;
/// explicit options must respect any intrinsic axis side.
#[derive(Debug, Clone, Copy)]
pub struct PlotComponentRef<'a> {
    pub(super) origin: Option<&'a crate::data::DataSourceInfo>,
    target: Option<&'a crate::elements::ViewTarget>,
    pub(crate) kind: PlotComponentRefKind<'a>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PlotComponentRefKind<'a> {
    GridLines(&'a crate::coordinates::GridLines),
    Element {
        declaration: &'a crate::Element,
        side: crate::coordinates::AxisSide,
        gap: f64,
    },
    Placement(&'a crate::composition::Placement),
    Table(&'a PlotTableComponent),
    Fixed {
        declaration: &'a PlotFixedComponent,
    },
    Text {
        declaration: &'a crate::Text,
        side: crate::coordinates::AxisSide,
        gap: f64,
    },
    TextPanel {
        declaration: &'a crate::layout::TextPanel,
        side: crate::coordinates::AxisSide,
        gap: f64,
    },
    Guide {
        declaration: &'a PlotGuideDeclaration,
        side: crate::coordinates::AxisSide,
        gap: f64,
    },
}

impl PlotComponentRef<'_> {
    /// The native Table declaration, including its typed cells and column alignment.
    #[must_use]
    pub fn get_table(&self) -> Option<&crate::Plot<crate::kind::Table>> {
        match self.kind {
            PlotComponentRefKind::Table(table) => Some(&table.source),
            _ => None,
        }
    }

    /// Plot-relative target as declared, or `None` for an untargeted component.
    #[must_use]
    pub const fn get_target(&self) -> Option<&crate::elements::ViewTarget> {
        self.target
    }

    /// The stored axis, only for a complete axis rail.
    #[must_use]
    pub fn get_axis(&self) -> Option<&crate::coordinates::Axis> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Axis(axis),
                ..
            } => Some(&axis.item),
            _ => None,
        }
    }

    /// The stored major or minor tick band, only for a tick rail.
    #[must_use]
    pub fn get_ticks(&self) -> Option<&crate::coordinates::Ticks> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Ticks(ticks),
                ..
            } => Some(&ticks.item),
            _ => None,
        }
    }

    /// Borrow the attached gridline declaration when this is a gridline component.
    #[must_use]
    pub fn get_grid_lines(&self) -> Option<&crate::coordinates::GridLines> {
        match self.kind {
            PlotComponentRefKind::GridLines(declaration) => Some(declaration),
            PlotComponentRefKind::Element { .. }
            | PlotComponentRefKind::Placement(_)
            | PlotComponentRefKind::Table(_)
            | PlotComponentRefKind::Fixed { .. }
            | PlotComponentRefKind::Text { .. }
            | PlotComponentRefKind::TextPanel { .. }
            | PlotComponentRefKind::Guide { .. } => None,
        }
    }

    /// Borrow the attached local element declaration when this is a rail component.
    #[must_use]
    pub fn get_element(&self) -> Option<&crate::Element> {
        match self.kind {
            PlotComponentRefKind::GridLines(_)
            | PlotComponentRefKind::Placement(_)
            | PlotComponentRefKind::Table(_)
            | PlotComponentRefKind::Fixed { .. }
            | PlotComponentRefKind::Text { .. }
            | PlotComponentRefKind::TextPanel { .. }
            | PlotComponentRefKind::Guide { .. } => None,
            PlotComponentRefKind::Element { declaration, .. } => Some(declaration),
        }
    }

    /// Borrow the attached floating placement when this is a floating component.
    #[must_use]
    pub fn get_placement(&self) -> Option<&crate::composition::Placement> {
        match self.kind {
            PlotComponentRefKind::Placement(placement) => Some(placement),
            _ => None,
        }
    }

    /// Borrow the attached image asset when this is a fixed image rail component.
    #[must_use]
    pub fn get_image_asset(&self) -> Option<&crate::composition::ImageAsset> {
        match self.kind {
            PlotComponentRefKind::Fixed { declaration } => match &declaration.source {
                crate::composition::PlotFixedSource::Image(asset) => Some(asset),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the attached frozen output when this is a fixed output rail component.
    #[must_use]
    pub fn get_output(&self) -> Option<&crate::Output> {
        match self.kind {
            PlotComponentRefKind::Fixed { declaration } => match &declaration.source {
                crate::composition::PlotFixedSource::Output(output) => Some(output),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the attached composite when this is a fixed composite rail component.
    #[must_use]
    pub fn get_composite(&self) -> Option<&crate::composition::Composite> {
        match self.kind {
            PlotComponentRefKind::Fixed { declaration } => match &declaration.source {
                crate::composition::PlotFixedSource::Composite(composite) => Some(composite),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the attached drawn fragment when this is a fixed drawn rail component.
    #[must_use]
    pub fn get_drawn_element(&self) -> Option<&crate::elements::DrawnElement> {
        match self.kind {
            PlotComponentRefKind::Fixed { declaration } => match &declaration.source {
                crate::composition::PlotFixedSource::Drawn(piece) => Some(piece),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the attached bare text declaration when this is a text rail component.
    #[must_use]
    pub fn get_text(&self) -> Option<&crate::Text> {
        match self.kind {
            PlotComponentRefKind::Text { declaration, .. } => Some(declaration),
            _ => None,
        }
    }

    /// Borrow the attached text-panel declaration when this is a text-panel rail component.
    #[must_use]
    pub fn get_text_panel(&self) -> Option<&crate::layout::TextPanel> {
        match self.kind {
            PlotComponentRefKind::TextPanel { declaration, .. } => Some(declaration),
            _ => None,
        }
    }

    /// Borrow the attached independent authored legend declaration when this is a guide rail.
    #[must_use]
    pub fn get_legend(&self) -> Option<&crate::guides::Legend> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Legend(legend),
                ..
            } => Some(legend),
            _ => None,
        }
    }

    /// Borrow the attached legend-group declaration when this is a guide rail.
    #[must_use]
    pub fn get_legend_group(&self) -> Option<&crate::guides::LegendGroup> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Group(group),
                ..
            } => Some(group),
            _ => None,
        }
    }

    /// Borrow the attached legend-entry declaration when this is a guide rail.
    #[must_use]
    pub fn get_legend_entry(&self) -> Option<&crate::guides::LegendEntry> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Entry(entry),
                ..
            } => Some(entry),
            _ => None,
        }
    }

    /// Borrow the attached legend-symbol declaration when this is a guide rail.
    #[must_use]
    pub fn get_legend_symbol(&self) -> Option<&crate::guides::LegendSymbol> {
        match self.kind {
            PlotComponentRefKind::Guide {
                declaration: PlotGuideDeclaration::Symbol(symbol),
                ..
            } => Some(symbol),
            _ => None,
        }
    }

    /// Selected physical rail side, or `None` for gridlines or floating placements.
    #[must_use]
    pub fn get_side(&self) -> Option<crate::coordinates::AxisSide> {
        match self.kind {
            PlotComponentRefKind::GridLines(_) | PlotComponentRefKind::Placement(_) => None,
            PlotComponentRefKind::Table(table) => Some(table.side),
            PlotComponentRefKind::Fixed { declaration } => Some(declaration.side),
            PlotComponentRefKind::Element { side, .. }
            | PlotComponentRefKind::Text { side, .. }
            | PlotComponentRefKind::TextPanel { side, .. }
            | PlotComponentRefKind::Guide { side, .. } => Some(side),
        }
    }

    /// Exact CSS-pixel rail clearance, zero for gridlines or floating placements.
    #[must_use]
    pub fn get_gap(&self) -> f64 {
        match self.kind {
            PlotComponentRefKind::GridLines(_) | PlotComponentRefKind::Placement(_) => 0.0,
            PlotComponentRefKind::Table(table) => table.gap,
            PlotComponentRefKind::Fixed { declaration } => declaration.gap,
            PlotComponentRefKind::Element { gap, .. }
            | PlotComponentRefKind::Text { gap, .. }
            | PlotComponentRefKind::TextPanel { gap, .. }
            | PlotComponentRefKind::Guide { gap, .. } => gap,
        }
    }
}

/// Borrow the declarations which may retain a callback after applying a style.
/// A portable style can replace callbacks, but cannot introduce new ones.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct MountedPlotStyle<'a>(pub(crate) &'a PlotDescription);

impl<'a> MountedPlotStyle<'a> {
    #[must_use]
    pub fn components(self) -> PlotComponents<'a> {
        self.0.component_views()
    }

    #[must_use]
    pub fn has_formatter(self, target: &crate::formatting::NumericTarget) -> bool {
        self.0
            .numeric_format_spec(target)
            .is_some_and(|f| !f.is_declarative())
    }

    #[must_use]
    pub fn has_matrix_formatter(self, key: &crate::data::RawKey) -> bool {
        self.0
            .matrix_tick_formats()
            .get(key)
            .is_some_and(|f| !f.is_declarative())
    }

    #[must_use]
    pub fn has_color_callback(self) -> bool {
        self.0
            .continuous_color_scale_spec()
            .is_some_and(|s| !s.is_portable())
    }

    /// Inspect the authored X and Y policies even when exact labels mask them.
    #[must_use]
    pub fn locator_callbacks(self) -> [bool; 2] {
        [self.0.x_axis_spec(), self.0.y_axis_spec()].map(|axis| {
            axis.time_generation.as_ref().map_or_else(
                || axis.generation.is_function(),
                crate::coordinates::TimeTicks::is_function,
            )
        })
    }
}

/// Borrowed ordered O(1) view of all Plot components in attachment order.
///
/// The view retains only a borrow of the unique stored declarations and their
/// compact declaration-order indices. It never copies geometry, fixed content,
/// prose, guides or gridline configuration and never allocates a table: use
/// [`Self::len`],
/// [`Self::is_empty`], [`Self::get`], [`Self::iter`], or `IntoIterator`.
#[derive(Clone, Copy)]
pub struct PlotComponents<'a> {
    payload: &'a SharedPayload,
}

impl std::fmt::Debug for PlotComponents<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

impl<'a> PlotComponents<'a> {
    pub(crate) fn placements(self) -> impl Iterator<Item = &'a crate::composition::Placement> {
        self.payload
            .floating_components
            .iter()
            .map(|float| &float.placement)
    }

    /// Number of components in declaration order.
    #[must_use]
    pub fn len(&self) -> usize {
        self.payload.component_order.len()
    }

    /// Whether no components are attached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.payload.component_order.is_empty()
    }

    /// Borrow one component view at its declaration-order index.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<PlotComponentRef<'a>> {
        self.payload.component_ref(index)
    }

    /// Iterate borrowed component views in declaration order without allocation.
    pub fn iter(&self) -> PlotComponentIter<'a> {
        PlotComponentIter {
            payload: self.payload,
            front: 0,
            back: self.payload.component_order.len(),
        }
    }
}

/// Borrowed ordered iterator over attached Plot component views.
#[derive(Clone)]
pub struct PlotComponentIter<'a> {
    payload: &'a SharedPayload,
    front: usize,
    back: usize,
}

impl<'a> Iterator for PlotComponentIter<'a> {
    type Item = PlotComponentRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        let index = self.front;
        self.front += 1;
        self.payload.component_ref(index)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.back.saturating_sub(self.front);
        (remaining, Some(remaining))
    }
}

impl DoubleEndedIterator for PlotComponentIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        self.back -= 1;
        self.payload.component_ref(self.back)
    }
}

impl ExactSizeIterator for PlotComponentIter<'_> {}

impl std::iter::FusedIterator for PlotComponentIter<'_> {}

impl<'a> IntoIterator for PlotComponents<'a> {
    type Item = PlotComponentRef<'a>;
    type IntoIter = PlotComponentIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &PlotComponents<'a> {
    type Item = PlotComponentRef<'a>;
    type IntoIter = PlotComponentIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl TryFrom<crate::coordinates::GridLines> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::coordinates::GridLines) -> crate::Result<Self> {
        let input = value.validate_component()?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::GridLines {
                declaration: value,
                input,
            },
        })
    }
}

impl TryFrom<&crate::coordinates::GridLines> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::coordinates::GridLines) -> crate::Result<Self> {
        let input = value.validate_component()?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::GridLines {
                declaration: value.clone(),
                input,
            },
        })
    }
}

impl TryFrom<crate::Element> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::Element) -> crate::Result<Self> {
        crate::canvas::element_panel::validate_plot_rail_element(&value)?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Element {
                declaration: Box::new(value),
                options: None,
            },
        })
    }
}

impl TryFrom<crate::composition::Placement> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::composition::Placement) -> crate::Result<Self> {
        value.validate_plot_component()?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Placement(Box::new(value)),
        })
    }
}

impl TryFrom<&crate::composition::Placement> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::composition::Placement) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<&crate::Element> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::Element) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

macro_rules! geometry_component {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<$ty> for PlotComponent {
            type Error = crate::Error;

            fn try_from(value: $ty) -> crate::Result<Self> {
                Self::try_from(crate::Element::from(value))
            }
        }
        impl TryFrom<&$ty> for PlotComponent {
            type Error = crate::Error;

            fn try_from(value: &$ty) -> crate::Result<Self> {
                Self::try_from(crate::Element::from(value.clone()))
            }
        }
    )+};
}
geometry_component!(
    crate::elements::Path2D,
    crate::elements::Polygon,
    crate::elements::MultiPolygon,
    crate::elements::Geometry2D,
);

macro_rules! fixed_component {
    ($($ty:ty => $variant:ident),+ $(,)?) => {$(
        impl TryFrom<$ty> for PlotComponent {
            type Error = crate::Error;

            fn try_from(value: $ty) -> crate::Result<Self> {
                Ok(Self {
                    origin: None,
                    target: None,
                    kind: PlotComponentKind::Fixed {
                        declaration: Box::new(crate::composition::PlotFixedSource::$variant(value)),
                        options: None,
                    },
                })
            }
        }
        impl TryFrom<&$ty> for PlotComponent {
            type Error = crate::Error;

            fn try_from(value: &$ty) -> crate::Result<Self> {
                Self::try_from(value.clone())
            }
        }
    )+};
}
fixed_component!(
    crate::composition::ImageAsset => Image,
    crate::Output => Output,
    crate::composition::Composite => Composite,
    crate::elements::DrawnElement => Drawn,
);

macro_rules! image_path_component {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<$ty> for PlotComponent {
            type Error = crate::Error;

            fn try_from(path: $ty) -> crate::Result<Self> {
                Self::try_from(crate::composition::ImageAsset::read_path(path.as_ref())?)
            }
        }
    )+};
}
image_path_component!(&str, String, &Path, PathBuf, &PathBuf);

impl TryFrom<crate::plots::Cell> for PlotComponent {
    type Error = crate::Error;

    fn try_from(cell: crate::plots::Cell) -> crate::Result<Self> {
        Self::try_from(cell.into_component_table()?)
    }
}

impl TryFrom<&crate::plots::Cell> for PlotComponent {
    type Error = crate::Error;

    fn try_from(cell: &crate::plots::Cell) -> crate::Result<Self> {
        Self::try_from(cell.clone())
    }
}

impl TryFrom<crate::Plot<crate::kind::Table>> for PlotComponent {
    type Error = crate::Error;

    fn try_from(table: crate::Plot<crate::kind::Table>) -> crate::Result<Self> {
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Table {
                declaration: crate::data::source::source_arc(table)?,
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::Plot<crate::kind::Table>> for PlotComponent {
    type Error = crate::Error;

    fn try_from(table: &crate::Plot<crate::kind::Table>) -> crate::Result<Self> {
        Self::try_from(table.clone())
    }
}

impl TryFrom<crate::Text> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::Text) -> crate::Result<Self> {
        crate::operation::check()?;
        value.validate_content("plot text component")?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Text {
                declaration: value,
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::Text> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::Text) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<crate::layout::TextPanel> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::layout::TextPanel) -> crate::Result<Self> {
        crate::operation::check()?;
        value.get_title().validate_content("text panel title")?;
        value.get_body().validate_content("text panel body")?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::TextPanel {
                declaration: value,
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::layout::TextPanel> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::layout::TextPanel) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

const AUTHORED_GUIDE_ONLY: &str = "Plot component rails require independent authored legend declarations; native LegendRef requires an automatic legend baseline";

fn validate_plot_guide_legend(legend: &crate::guides::Legend) -> crate::Result<()> {
    use crate::guides::LegendSource;
    crate::operation::check()?;
    match legend.source() {
        LegendSource::Groups(groups) => {
            if groups.is_empty() {
                return Err(crate::Error::Data(
                    "Legend requires at least one group".into(),
                ));
            }
            for (index, group) in groups.iter().enumerate() {
                let prefix = format!("Plot legend group {index}");
                group
                    .validate()
                    .map_err(|error| error.with_prefix(&prefix))?;
                if group.has_native_reference() {
                    return Err(crate::Error::Data(AUTHORED_GUIDE_ONLY.into())
                        .with_prefix(&prefix));
                }
            }
            Ok(())
        }
        LegendSource::Shared => Err(crate::Error::Data(
            "cannot attach Legend::shared() as a Plot component rail: a shared legend requires its owning Canvas".into(),
        )),
        LegendSource::Panel(_) => Err(crate::Error::Data(
            "cannot attach Legend::from_panel(...) as a Plot component rail: a routed legend requires its owning Canvas".into(),
        )),
    }
}

fn validate_plot_guide_group(group: &crate::guides::LegendGroup) -> crate::Result<()> {
    crate::operation::check()?;
    group.validate()?;
    if group.has_native_reference() {
        return Err(crate::Error::Data(AUTHORED_GUIDE_ONLY.into()));
    }
    Ok(())
}

fn validate_plot_guide_entry(entry: &crate::guides::LegendEntry) -> crate::Result<()> {
    use crate::guides::LegendEntryContent;
    crate::operation::check()?;
    if entry.native_ref().is_some() {
        return Err(crate::Error::Data(AUTHORED_GUIDE_ONLY.into()));
    }
    match &entry.content {
        LegendEntryContent::Authored { label, symbol } => {
            label.validate_content("legend entry label")?;
            if symbol.0.is_empty() {
                return Err(crate::Error::Data(
                    "a legend symbol requires at least one part".into(),
                ));
            }
            Ok(())
        }
        LegendEntryContent::Native(_) => Err(crate::Error::Data(AUTHORED_GUIDE_ONLY.into())),
    }
}

fn validate_plot_guide_symbol(symbol: &crate::guides::LegendSymbol) -> crate::Result<()> {
    crate::operation::check()?;
    if symbol.0.is_empty() {
        return Err(crate::Error::Data(
            "a legend symbol requires at least one part".into(),
        ));
    }
    Ok(())
}

fn validate_plot_guide_declaration(declaration: &PlotGuideDeclaration) -> crate::Result<()> {
    match declaration {
        // The immutable native source was admitted at conversion.
        PlotGuideDeclaration::Axis(_) | PlotGuideDeclaration::Ticks(_) => Ok(()),
        PlotGuideDeclaration::Legend(legend) => validate_plot_guide_legend(legend),
        PlotGuideDeclaration::Group(group) => validate_plot_guide_group(group),
        PlotGuideDeclaration::Entry(entry) => validate_plot_guide_entry(entry),
        PlotGuideDeclaration::Symbol(symbol) => validate_plot_guide_symbol(symbol),
    }
}

macro_rules! ruler_component {
    ($item:ident) => {
        impl TryFrom<crate::coordinates::$item> for PlotComponent {
            type Error = crate::Error;
            fn try_from(value: crate::coordinates::$item) -> crate::Result<Self> {
                let source = crate::data::source::source_arc(value.clone().admit()?)?;
                let options = crate::layout::ComponentOptions::side(source.side);
                Ok(Self {
                    origin: None,
                    target: None,
                    kind: PlotComponentKind::Guide {
                        declaration: PlotGuideDeclaration::$item(PlotRuler {
                            item: value,
                            source,
                        }),
                        options: Some(options),
                    },
                })
            }
        }

        impl TryFrom<&crate::coordinates::$item> for PlotComponent {
            type Error = crate::Error;
            fn try_from(value: &crate::coordinates::$item) -> crate::Result<Self> {
                Self::try_from(value.clone())
            }
        }
    };
}
ruler_component!(Axis);
ruler_component!(Ticks);

impl TryFrom<crate::guides::Legend> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::guides::Legend) -> crate::Result<Self> {
        validate_plot_guide_legend(&value)?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Guide {
                declaration: PlotGuideDeclaration::Legend(value),
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::guides::Legend> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::guides::Legend) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<crate::guides::LegendGroup> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::guides::LegendGroup) -> crate::Result<Self> {
        validate_plot_guide_group(&value)?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Guide {
                declaration: PlotGuideDeclaration::Group(value),
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::guides::LegendGroup> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::guides::LegendGroup) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<crate::guides::LegendEntry> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::guides::LegendEntry) -> crate::Result<Self> {
        validate_plot_guide_entry(&value)?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Guide {
                declaration: PlotGuideDeclaration::Entry(value),
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::guides::LegendEntry> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::guides::LegendEntry) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<crate::guides::LegendSymbol> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: crate::guides::LegendSymbol) -> crate::Result<Self> {
        validate_plot_guide_symbol(&value)?;
        Ok(Self {
            origin: None,
            target: None,
            kind: PlotComponentKind::Guide {
                declaration: PlotGuideDeclaration::Symbol(value),
                options: None,
            },
        })
    }
}

impl TryFrom<&crate::guides::LegendSymbol> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &crate::guides::LegendSymbol) -> crate::Result<Self> {
        Self::try_from(value.clone())
    }
}

impl TryFrom<PlotComponentRef<'_>> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: PlotComponentRef<'_>) -> crate::Result<Self> {
        let options = value
            .get_side()
            .map(|side| crate::layout::ComponentOptions::side(side).gap(value.get_gap()))
            .transpose()?;
        let kind = match value.kind {
            PlotComponentRefKind::GridLines(declaration) => Self::try_from(declaration)?.kind,
            PlotComponentRefKind::Placement(placement) => Self::try_from(placement)?.kind,
            PlotComponentRefKind::Element { declaration, .. } => {
                crate::canvas::element_panel::validate_plot_rail_element(declaration)?;
                PlotComponentKind::Element {
                    declaration: Box::new(declaration.clone()),
                    options,
                }
            }
            PlotComponentRefKind::Table(table) => PlotComponentKind::Table {
                declaration: Arc::clone(&table.source),
                options,
            },
            PlotComponentRefKind::Fixed { declaration } => PlotComponentKind::Fixed {
                declaration: Box::new(declaration.source.clone()),
                options,
            },
            PlotComponentRefKind::Text { declaration, .. } => {
                crate::operation::check()?;
                declaration.validate_content("plot text component")?;
                PlotComponentKind::Text {
                    declaration: declaration.clone(),
                    options,
                }
            }
            PlotComponentRefKind::TextPanel { declaration, .. } => {
                crate::operation::check()?;
                declaration
                    .get_title()
                    .validate_content("text panel title")?;
                declaration.get_body().validate_content("text panel body")?;
                PlotComponentKind::TextPanel {
                    declaration: declaration.clone(),
                    options,
                }
            }
            PlotComponentRefKind::Guide { declaration, .. } => {
                validate_plot_guide_declaration(declaration)?;
                PlotComponentKind::Guide {
                    declaration: declaration.clone(),
                    options,
                }
            }
        };
        Ok(Self {
            origin: value.origin.cloned(),
            target: value.target.cloned(),
            kind,
        })
    }
}

impl TryFrom<&PlotComponentRef<'_>> for PlotComponent {
    type Error = crate::Error;

    fn try_from(value: &PlotComponentRef<'_>) -> crate::Result<Self> {
        Self::try_from(*value)
    }
}

#[derive(Clone)]
pub(crate) struct PlotFloat {
    pub(crate) target: Option<PanelTarget>,
    pub(crate) placement: crate::composition::Placement,
}

/// The binding describes the entire rail until its content is edited.
#[derive(Clone)]
pub(crate) struct PlotRail<T> {
    pub(crate) origin: Option<crate::data::DataSourceInfo>,
    pub(crate) target: Option<PanelTarget>,
    pub(crate) source: T,
    pub(crate) side: crate::coordinates::AxisSide,
    pub(crate) gap: f64,
}

pub(crate) type PlotElementComponent =
    PlotRail<Arc<crate::canvas::element_panel::ElementPanelSource>>;
pub(crate) type PlotTableComponent = PlotRail<Arc<crate::Plot<crate::kind::Table>>>;
pub(crate) type PlotFixedComponent = PlotRail<crate::composition::PlotFixedSource>;
pub(crate) type PlotTextComponent = PlotRail<Arc<PlotTextSource>>;
pub(crate) type PlotGuideComponent = PlotRail<Arc<PlotGuideDeclaration>>;

impl std::fmt::Debug for PlotTableComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlotTableComponent")
            .field("shape", &self.source.table_shape())
            .field("side", &self.side)
            .field("gap", &self.gap)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PlotFixedComponent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlotFixedComponent")
            .field("side", &self.side)
            .field("gap", &self.gap)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(crate) enum PlotTextDeclaration {
    Text(crate::Text),
    Panel(crate::layout::TextPanel),
}

#[derive(Clone)]
pub(crate) struct PlotTextSource {
    pub(crate) declaration: PlotTextDeclaration,
}

impl PlotTextSource {
    pub(crate) fn new(declaration: PlotTextDeclaration) -> Self {
        Self { declaration }
    }

    pub(crate) fn prose(&self) -> crate::canvas::PanelProseRef<'_> {
        match &self.declaration {
            PlotTextDeclaration::Text(text) => crate::canvas::PanelProseRef::from_parts(None, text),
            PlotTextDeclaration::Panel(panel) => {
                crate::canvas::PanelProseRef::from_parts(Some(panel.get_title()), panel.get_body())
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum PlotGuideDeclaration {
    Axis(PlotRuler<crate::coordinates::Axis>),
    Ticks(PlotRuler<crate::coordinates::Ticks>),
    Legend(crate::guides::Legend),
    Group(crate::guides::LegendGroup),
    Entry(crate::guides::LegendEntry),
    Symbol(crate::guides::LegendSymbol),
}

/// Retain authored readback alongside the admitted immutable native source.
#[derive(Clone)]
pub(crate) struct PlotRuler<T> {
    item: T,
    pub(crate) source: Arc<crate::coordinates::AxisSource>,
}

impl<T: std::fmt::Debug> std::fmt::Debug for PlotRuler<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.item.fmt(f)
    }
}

impl PlotGuideDeclaration {
    pub(crate) fn axis_source_mut(&mut self) -> Option<&mut Arc<crate::coordinates::AxisSource>> {
        match self {
            Self::Axis(axis) => Some(&mut axis.source),
            Self::Ticks(ticks) => Some(&mut ticks.source),
            _ => None,
        }
    }

    pub(crate) fn axis(&self) -> Option<&crate::coordinates::AxisSource> {
        match self {
            Self::Axis(axis) => Some(&axis.source),
            Self::Ticks(ticks) => Some(&ticks.source),
            _ => None,
        }
    }
}

impl SharedPayload {
    fn inherit_interval_settings(&mut self, src: &Self) {
        self.bar_spacing = src.bar_spacing.clone();
        self.bar_width.clone_from(&src.bar_width);
        self.bar_align = src.bar_align;
        self.bar_baseline.clone_from(&src.bar_baseline);
        self.bar_labels.clone_from(&src.bar_labels);
        self.bar_label_format.clone_from(&src.bar_label_format);
        self.stairs_orientation = src.stairs_orientation;
        self.stairs_fill = src.stairs_fill;
        self.stairs_close_chord = src.stairs_close_chord;
        self.fill_orientation = src.fill_orientation;
        self.fill_interpolate = src.fill_interpolate;
        self.horizon.clone_from(&src.horizon);
    }

    fn inherit_distribution_settings(&mut self, src: &Self) {
        self.histogram_bins.clone_from(&src.histogram_bins);
        self.histogram_stat = src.histogram_stat;
        self.histogram_bin_closure = src.histogram_bin_closure;
        self.histogram_space = src.histogram_space;
        self.histogram_measure = src.histogram_measure;
        self.histogram_cumulative = src.histogram_cumulative;
        self.histogram_composite
            .clone_from(&src.histogram_composite);
        self.histogram_kde_overlay = src.histogram_kde_overlay;
        self.histogram_element = src.histogram_element;
        self.density_kernel.clone_from(&src.density_kernel);
        self.density_bandwidth.clone_from(&src.density_bandwidth);
        self.density_adjust = src.density_adjust;
        self.density_grid_scope.clone_from(&src.density_grid_scope);
        self.histogram_bin_scope
            .clone_from(&src.histogram_bin_scope);
        self.dotplot.clone_from(&src.dotplot);
        self.distribution_normalization
            .clone_from(&src.distribution_normalization);
        self.density_domain = src.density_domain;
        self.density_sample_options = src.density_sample_options;
        self.ecdf_tail = src.ecdf_tail;
        self.ecdf_complementary = src.ecdf_complementary;
        self.ecdf_stat = src.ecdf_stat;
        self.violin.clone_from(&src.violin);
        self.summary_line_spec.clone_from(&src.summary_line_spec);
    }

    // Dense slots are the common case. Imports, point additions and deletions
    // can leave holes or assign a slot unrelated to its declaration index.
    fn added_at(&self, slot: &crate::elements::LayerSlot) -> Option<&AddedLayerEntry> {
        let crate::elements::LayerSlot::Added(id) = *slot else {
            return None;
        };
        self.added_layers
            .get(id)
            .filter(|e| e.slot == id)
            .or_else(|| self.added_layers.iter().rev().find(|e| e.slot == id))
    }

    /// Default order: primary marks, bands, reference lines, ordinary added
    /// content and finally panel notes. Explicit layer orders take precedence.
    fn content_position(&self, content: Option<&AddedLayerContent>) -> usize {
        use crate::elements::LayerSlot;
        let order = &self.layer_draw_order;
        if let Some(content) = content {
            if content.is_panel_note() {
                return order.len();
            }
            if let Some(guide) = content.guide() {
                let start = order
                    .iter()
                    .position(|s| *s == LayerSlot::Primary)
                    .map_or(0, |i| i + 1);
                let mut pos = start;
                while order
                    .get(pos)
                    .and_then(|s| self.added_at(s))
                    .and_then(AddedLayerEntry::guide)
                    .is_some_and(|g| g.is_band() || !guide.is_band())
                {
                    pos += 1;
                }
                return pos;
            }
        }
        order
            .iter()
            .rposition(|s| !self.added_at(s).is_some_and(|e| e.content.is_panel_note()))
            .map_or(0, |i| i + 1)
    }

    pub(crate) fn install_snapshot_edits(
        &mut self,
        content: &mut AddedLayerContent,
    ) -> crate::Result<()> {
        if let AddedLayerContent::Authored(layer) = content {
            crate::elements::ops::install_snapshot_edits(
                &layer.id,
                &mut layer.elements,
                &mut self.element_overrides,
            )?;
        }
        Ok(())
    }

    fn install_added_entry(&mut self, entry: AddedLayerEntry) {
        let position = self.content_position(Some(&entry.content));
        self.layer_draw_order
            .insert(position, crate::elements::LayerSlot::Added(entry.slot));
        self.added_layers.push(entry);
    }

    fn remap_overrides(
        &mut self,
        births: &std::collections::HashMap<crate::data::InstanceId, crate::data::InstanceId>,
    ) {
        self.element_overrides = std::mem::take(&mut self.element_overrides)
            .into_iter()
            .filter_map(|(mut key, value)| {
                key.instance = births.get(&key.instance)?.clone();
                Some((key, value))
            })
            .collect();
    }

    pub(super) fn index_component(&mut self, root: &crate::data::InstanceId) -> crate::Result<()> {
        self.element_component_orders.try_reserve(1).map_err(|e| {
            crate::Error::Render(format!("Plot Element component index allocation: {e}").into())
        })?;
        self.element_component_orders
            .insert(root.clone(), self.component_order.len());
        Ok(())
    }

    fn component_ref(&self, index: usize) -> Option<PlotComponentRef<'_>> {
        let order = *self.component_order.get(index)?;
        match order {
            ComponentOrder::GridLines(index) => {
                let grids = self.grid_lines.as_deref()?;
                let declaration = grids.declarations.get(index)?;
                Some(PlotComponentRef {
                    origin: None,
                    target: grids.targets[index].as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::GridLines(declaration),
                })
            }
            ComponentOrder::Element(index) => {
                let component = self.element_components.get(index)?;
                Some(PlotComponentRef {
                    origin: component.origin.as_ref(),
                    target: component.target.as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::Element {
                        declaration: component.declaration(),
                        side: component.side,
                        gap: component.gap,
                    },
                })
            }
            ComponentOrder::Placement(index) => {
                let component = self.floating_components.get(index)?;
                Some(PlotComponentRef {
                    origin: None,
                    target: component.target.as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::Placement(&component.placement),
                })
            }
            ComponentOrder::Table(index) => {
                let table = self.table_components.get(index)?;
                Some(PlotComponentRef {
                    origin: table.origin.as_ref(),
                    target: table.target.as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::Table(table),
                })
            }
            ComponentOrder::Fixed(index) => {
                let component = self.fixed_components.get(index)?;
                Some(PlotComponentRef {
                    origin: component.origin.as_ref(),
                    target: component.target.as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::Fixed {
                        declaration: component,
                    },
                })
            }
            ComponentOrder::Text(index) => {
                let component = self.text_components.get(index)?;
                let kind = match &component.source.declaration {
                    PlotTextDeclaration::Text(declaration) => PlotComponentRefKind::Text {
                        declaration,
                        side: component.side,
                        gap: component.gap,
                    },
                    PlotTextDeclaration::Panel(declaration) => PlotComponentRefKind::TextPanel {
                        declaration,
                        side: component.side,
                        gap: component.gap,
                    },
                };
                Some(PlotComponentRef {
                    origin: component.origin.as_ref(),
                    target: component.target.as_ref().map(PanelTarget::declaration),
                    kind,
                })
            }
            ComponentOrder::Guide(index) => {
                let component = self.guide_components.get(index)?;
                Some(PlotComponentRef {
                    origin: component.origin.as_ref(),
                    target: component.target.as_ref().map(PanelTarget::declaration),
                    kind: PlotComponentRefKind::Guide {
                        declaration: &component.source,
                        side: component.side,
                        gap: component.gap,
                    },
                })
            }
        }
    }
}

impl PlotElementComponent {
    pub(crate) fn declaration(&self) -> &crate::Element {
        self.source.root()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ComponentOrder {
    GridLines(usize),
    Element(usize),
    Fixed(usize),
    Table(usize),
    Placement(usize),
    Text(usize),
    Guide(usize),
}

impl ComponentOrder {
    // The index in this sequence is the ComponentRail address, before
    // selecting the rails that apply to any particular facet.
    pub(super) fn rails(order: &[Self]) -> impl Iterator<Item = Self> + '_ {
        order
            .iter()
            .copied()
            .filter(|entry| !matches!(entry, Self::GridLines(_) | Self::Placement(_)))
    }
}

#[derive(Clone, Default)]
pub(crate) struct PlotGridLines {
    pub(crate) declarations: Vec<crate::coordinates::GridLines>,
    pub(crate) targets: Vec<Option<PanelTarget>>,
    /// Sparse validated inputs keyed by declaration order.
    pub(crate) inputs: Vec<(usize, crate::coordinates::GridInput)>,
}

#[derive(Clone)]
pub(crate) struct PlotDescription {
    pub(crate) panel_root: Option<crate::elements::PanelRoot>,
    pub(crate) identity: crate::data::InstanceId,
    pub(crate) kind: PlotKind,
    pub(super) root_size: crate::layout::RootRequest,
    pub(crate) alt_text: crate::Text,
    pub(super) title: crate::Text,
    pub(super) subtitle: crate::Text,
    pub(crate) significance_mark_style: Option<crate::elements::SignificanceMarkStyle>,
    pub(super) legend_composition: crate::guides::LegendComposition,
    pub(crate) raw_overlay: RawOverlay,
    pub(crate) regression_band: RegressionBand,
    /// None preserves the original per-family position training policy.
    pub(crate) facet_shrink: Option<bool>,
    pub(crate) stack: crate::plots::stackplot::StackOptions,
    pub(super) line_path_style: LinePathStyle,
    pub(crate) line_connection: Option<Box<crate::plots::ConnectionTemplate>>,
    pub(crate) gaps: crate::plots::GapPolicy,
    pub(crate) step_where: crate::spec::StepWhere,
    pub(crate) interaction_connectors: Option<bool>,
    pub(crate) payload: Arc<SharedPayload>,
}

/// One snapshotted child plot placed inside its parent's scientific plot area.
#[derive(Clone)]
pub(crate) struct PlotInset {
    // Slots are sparse on drawings which inherit regional declarations.
    pub(crate) slot: usize,
    pub(crate) regions:
        std::collections::BTreeMap<[usize; 2], (crate::layout::PanelPath, crate::data::InstanceId)>,
    pub(crate) target: Option<PanelTarget>,
    // Only edited occurrences own a different child declaration.
    pub(crate) edits: std::collections::HashMap<crate::layout::PanelStep, PlotDescription>,
    pub(crate) changes: super::mount::InsetEdits,
    pub(crate) rect: crate::layout::LayoutRect,
    pub(crate) child: PlotDescription,
    pub(crate) identity: crate::data::InstanceId,
    pub(crate) source_window: Option<crate::coordinates::AxisWindow2D>,
    pub(crate) connectors: bool,
}

impl PlotInset {
    pub(crate) fn child_at(
        &self,
        cell: Option<&crate::layout::FacetCell>,
    ) -> Option<&PlotDescription> {
        if !self.regions.is_empty()
            || !self
                .target
                .as_ref()
                .map_or_else(|| cell.is_none(), |target| target.matches_plot_panel(cell))
        {
            return None;
        }
        if self.edits.is_empty() {
            return Some(&self.child);
        }
        Some(
            cell.and_then(|key| {
                self.edits
                    .get(&crate::layout::PanelStep::Facet(key.clone()))
            })
            .unwrap_or(&self.child),
        )
    }
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub(crate) struct SampleDensityOptions: u16 {
        const KERNEL = 1 << 0;
        const BANDWIDTH = 1 << 1;
        const ADJUST = 1 << 2;
        const SUPPORT = 1 << 3;
        const BOUNDARY = 1 << 4;
        const SUPPORT_NORM = 1 << 5;
        const CUMULATIVE = 1 << 6;
        const GRID_SCOPE = 1 << 7;
        const NORMALIZATION = 1 << 8;
    }
}

impl SampleDensityOptions {
    pub(crate) fn names(self) -> String {
        [
            (Self::KERNEL, "kernel"),
            (Self::BANDWIDTH, "bandwidth"),
            (Self::ADJUST, "adjust"),
            (Self::SUPPORT, "support"),
            (Self::BOUNDARY, "boundary"),
            (Self::SUPPORT_NORM, "support_norm"),
            (Self::CUMULATIVE, "cumulative"),
            (Self::GRID_SCOPE, "grid_scope"),
            (Self::NORMALIZATION, "normalization"),
        ]
        .into_iter()
        .filter_map(|(flag, name)| self.contains(flag).then_some(name))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent authored chart switches"
)]
pub(crate) struct SharedPayload {
    pub(crate) axis_order: super::AxisOrder,
    pub(crate) input: Arc<PlotInput>,
    pub(super) binding_revisions:
        std::collections::HashMap<crate::data::DataRole, crate::data::InstanceId>,
    pub(crate) domain_revisions:
        std::collections::HashMap<crate::data::DomainSlot, crate::data::InstanceId>,
    pub(crate) alpha: crate::alpha::AlphaInputs,
    pub(super) alpha_label_formats: [Option<Arc<NumericFormat>>; 3],
    pub(super) matrix_units:
        std::collections::HashMap<crate::data::RawKey, super::matrix_units::MatrixUnits>,
    pub(super) matrix_tick_formats:
        std::collections::HashMap<crate::data::RawKey, Arc<NumericFormat>>,
    /// A plot-level override takes precedence over inherited panel IDs.
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) panel_rows: Option<Arc<crate::data::PanelRows>>,
    /// Inset children in original declaration order, snapshotted at attach time.
    pub(crate) insets: Vec<PlotInset>,
    pub(crate) matrix_regions: Option<Box<crate::plots::matrix::regions::Regions>>,
    pub(crate) strips: [Option<Box<crate::plots::marginal::StripPanel>>; 3],
    pub(crate) upset_attributes: Vec<crate::plots::upset::mount::UpsetAttributePanel>,
    /// A split already consumed by selecting an enclosing overlay's source
    /// facet. Indexed by original input slot, independent of the new host.
    pub(crate) overlay_row_mask: Option<crate::elements::overlay::RetainedRows>,
    pub(crate) series: Option<CategoryValues>,
    pub(crate) hue: Option<CategoryValues>,
    pub(crate) group: Option<CategoryValues>,
    pub(super) caption: crate::Text,
    pub(super) x_label: crate::Text,
    pub(super) y_label: crate::Text,
    pub(super) labels: Labels,
    pub(crate) axes: [AuthoredAxisSpec; 2],
    pub(super) text_layouts: crate::text::roles::TextRoles,
    pub(crate) theme: Option<Arc<Theme>>,
    pub(crate) default_theme: Option<Arc<Theme>>,
    pub(crate) panel_themes: super::panel_themes::PanelThemes,
    pub(crate) significance_layout: Option<crate::elements::SignificanceLayout>,
    pub(crate) significance: Vec<crate::significance::SignificanceAnnotation>,
    pub(crate) bar_spacing: BarSpacing,
    pub(crate) bar_width: Option<crate::plots::MarkWidth>,
    pub(crate) bar_align: crate::plots::BarAlign,
    pub(crate) bar_baseline: Option<crate::plots::Baseline>,
    pub(crate) bar_labels: Option<crate::plots::BarLabels>,
    pub(super) bar_label_format: Option<Arc<NumericFormat>>,
    pub(crate) stairs_orientation: crate::coordinates::Orientation,
    pub(crate) stairs_fill: bool,
    pub(crate) stairs_close_chord: bool,
    pub(crate) fill_orientation: crate::coordinates::Orientation,
    pub(crate) horizon: crate::plots::fills::HorizonSpec,
    pub(crate) fill_interpolate: crate::plots::FillInterpolate,
    pub(crate) stem_head: crate::plots::StemHead,
    pub(crate) rug_length: Option<crate::theme::RelativeSpacing>,
    pub(crate) rug_baseline: crate::plots::RugBaseline,
    pub(crate) event_length: Option<crate::theme::RelativeSpacing>,
    pub(super) histogram_bins: HistogramBins,
    pub(super) histogram_stat: Option<HistogramStat>,
    pub(crate) histogram_space: crate::stats::BinSpace,
    pub(crate) histogram_measure: crate::stats::BinMeasure,
    pub(crate) histogram_bin_closure: crate::stats::BinClosure,
    pub(crate) histogram_cumulative: crate::stats::Cumulative,
    pub(crate) histogram_composite: Arc<HistogramComposite>,
    pub(crate) histogram_kde_overlay: Option<crate::spec::KdeOverlay>,
    pub(crate) histogram_element: crate::spec::HistogramElement,
    pub(super) density_kernel: Kernel,
    pub(super) density_bandwidth: Bandwidth,
    pub(super) density_adjust: f64,
    pub(crate) histogram_bin_scope: crate::stats::DistributionScope,
    pub(crate) dotplot: crate::input::dotplot::DotplotSpec,
    pub(crate) density_grid_scope: crate::stats::DistributionScope,
    pub(crate) distribution_normalization: crate::stats::DistributionNormalization,
    pub(crate) density_domain: crate::stats::DensityDomain,
    pub(crate) density_sample_options: SampleDensityOptions,
    pub(crate) ecdf_tail: Option<crate::spec::EcdfTail>,
    pub(crate) ecdf_complementary: Option<bool>,
    pub(crate) ecdf_stat: crate::spec::EcdfStat,
    pub(crate) boxplot: crate::spec::BoxplotSpec,
    pub(crate) boxenplot: crate::spec::BoxenplotSpec,
    pub(crate) violin: crate::spec::ViolinSpec,
    pub(crate) ridgeline: crate::spec::RidgelineSpec,
    pub(crate) errorbar: crate::spec::ErrorbarSpec,
    pub(crate) summary_line_spec: crate::stats::grouped::SummarySpec,
    pub(crate) qq_line: QqLine,
    pub(crate) point_outline_visible: bool,
    pub(super) legend_policy: LegendPolicy,
    pub(super) legend_content: crate::guides::LegendContent,
    pub(super) color_label: crate::Text,
    pub(super) raincloud_hue_label: crate::Text,
    pub(super) color_label_format: Option<Arc<NumericFormat>>,
    pub(super) continuous_color_scale: Option<crate::theme::ContinuousColorScale>,
    pub(super) heatmap_layout: HeatmapLayout,
    pub(crate) heatmap_annotations: bool,
    pub(super) calendar_week_start: crate::spec::WeekStart,
    pub(crate) calendar_month_borders: bool,
    pub(super) calendar_aggregate: Option<crate::spec::CalendarAggregate>,
    pub(super) calendar_timezone: Option<crate::data::TimeZone>,
    pub(super) calendar_locale: Option<String>,
    pub(crate) calendar_show_values: bool,
    /// Mounted only on a measured copy. Day statistics keep their original unit.
    pub(crate) calendar_color_map: Option<crate::units::Converter>,
    pub(crate) proportion_format: Option<Arc<NumericFormat>>,
    pub(super) cell_value_format: Option<Arc<NumericFormat>>,
    pub(crate) heatmap_null_row_annotations: Vec<HeatmapNullRowAnnotation>,
    pub(super) highlight_cells: Option<BooleanValues>,
    pub(super) display_mask: Option<crate::data::CellBinding<BooleanValues>>,
    pub(super) annotation_values: Option<crate::data::CellBinding<AnnotationValues>>,
    pub(crate) estimate_labels: bool,
    pub(super) estimate_label_format: Option<Arc<NumericFormat>>,
    pub(crate) native_scale: bool,
    pub(super) category_orders: CategoryOrders,
    pub(super) color_by_sign: bool,
    pub(crate) zero_line: bool,
    pub(crate) line_band: Option<crate::input::SuppliedIntervals>,
    pub(crate) normal_band: Option<crate::input::NormalBandInput>,
    pub(crate) estimate_status: Option<crate::data::EstimateStatusBinding>,
    pub(crate) markers_visible: bool,
    pub(crate) markers_at: Option<crate::elements::MarkerSelection>,
    pub(crate) coefficient_reference_line: Option<f64>,
    pub(crate) interval_selection: Option<crate::elements::IntervalSelection>,
    pub(crate) axis_interval_selections: [Option<crate::elements::IntervalSelection>; 2],
    pub(super) aspect: crate::coordinates::Aspect,
    pub(super) secondary_axes: Vec<crate::coordinates::SecondaryAxis>,
    pub(super) coordinates: crate::coordinates::Coordinates,
    pub(super) coordinate_grids: Vec<crate::coordinates::CoordinateGrid>,
    pub(super) floating_axes: Vec<crate::coordinates::FloatingAxis>,
    pub(crate) grid_lines: Option<Box<PlotGridLines>>,
    pub(crate) element_components: Vec<PlotElementComponent>,
    /// Installed Element or Layer root birth -> position in the complete component order.
    pub(crate) element_component_orders: std::collections::HashMap<crate::data::InstanceId, usize>,
    pub(crate) fixed_components: Vec<PlotFixedComponent>,
    pub(crate) floating_components: Vec<PlotFloat>,
    pub(crate) table_components: Vec<PlotTableComponent>,
    pub(crate) text_components: Vec<PlotTextComponent>,
    pub(crate) guide_components: Vec<PlotGuideComponent>,
    pub(crate) component_order: Vec<ComponentOrder>,
    pub(crate) point_size: Option<PointSizeDeclaration>,
    pub(super) point_size_legend: bool,
    pub(crate) point_size_legend_values: Option<PointSizeLegendValues>,
    pub(super) point_size_label: crate::Text,
    pub(super) point_size_label_format: Option<Arc<NumericFormat>>,
    pub(crate) point_color: Option<crate::scales::ColorChannel>,
    pub(crate) path_color: Option<crate::scales::PathColor>,
    pub(crate) line_width: Option<LineWidthDeclaration>,
    pub(super) line_width_legend: bool,
    pub(super) line_width_label: crate::Text,
    pub(super) line_width_label_format: Option<Arc<NumericFormat>>,
    pub(crate) scale_color_formats:
        std::collections::HashMap<crate::scales::ScaleRef, Arc<NumericFormat>>,
    pub(crate) scale_groups: Vec<crate::scales::ScaleGroup>,
    pub(crate) facet_scale_views: Vec<(crate::layout::PanelPath, PlotDescription)>,
    pub(crate) scale_targets: Vec<(crate::scales::ScaleRef, super::scale_units::ScaleTarget)>,
    pub(crate) shared_channel_domains:
        std::collections::HashMap<crate::scales::resolve::SharedScaleKey, (f64, f64)>,
    pub(super) facet: Option<FacetSpec>,
    pub(super) interaction_styles: Option<Vec<crate::plots::InteractionStyle>>,
    pub(super) categorical_color_scale: Option<crate::theme::CategoricalColorScale>,
    pub(crate) waffle: crate::input::waffle::WaffleSpec,
    pub(crate) waterfall_labels: Option<WaterfallLabels>,
    pub(crate) waterfall_display: crate::spec::WaterfallDisplayOptions,
    pub(crate) waterfall_invalid_base_column: bool,
    pub(crate) stage_funnel_display: crate::spec::StageFunnelDisplayOptions,
    pub(super) stage_value_format: Option<Arc<NumericFormat>>,
    pub(super) stage_percent_format: Option<Arc<NumericFormat>>,
    pub(crate) invalid_function_option: Option<&'static str>,
    pub(super) total_format: Option<Arc<NumericFormat>>,
    pub(crate) indicator: crate::plots::indicator::IndicatorSpec,
    pub(crate) series_key: crate::elements::LayerKey,
    pub(crate) position: crate::plots::Positions,
    /// Original coordinate columns before operation-local measurement filtering.
    pub(crate) position_input: Option<Arc<PlotInput>>,
    pub(crate) point_labels: Option<Arc<crate::elements::point_labels::BoundLabels>>,
    pub(crate) point_layers: Vec<PointLayer>,
    pub(crate) point_layer_slots: Vec<usize>,
    pub(crate) bar_point_layers: Vec<BarPointLayer>,
    pub(crate) bar_point_layer_slots: Vec<usize>,
    pub(crate) added_layers: Vec<AddedLayerEntry>,
    pub(crate) next_added_slot: usize,
    pub(crate) primary_present: bool,
    pub(crate) primary_visible: Option<bool>,
    pub(crate) drawing_editable: bool,
    pub(crate) primary_child_ids: crate::elements::model::PrimaryChildIds,
    pub(crate) layer_draw_order: Vec<crate::elements::LayerSlot>,
    pub(crate) element_overrides: std::collections::HashMap<
        crate::elements::model::OverrideKey,
        crate::elements::model::LocalEditRecord,
    >,
    pub(super) drawing_axes: Vec<crate::coordinates::AxisRef>,
    pub(crate) point_shape_override: Option<crate::style::PointShape>,
    pub(crate) point_outline_stroke: crate::style::StyleOverride<crate::style::Stroke>,
    pub(crate) primary_path_effects: Vec<crate::style::PathEffect>,
    /// Operation-local copies keyed by original facet, before presentation labels.
    pub(crate) measured_facets:
        std::collections::HashMap<crate::layout::FacetCell, PlotDescription>,
    pub(crate) measurement_rows: [Option<Arc<[usize]>>; 2],
    pub(crate) measurement_facet: Option<crate::layout::FacetCell>,
    pub(crate) local_axis_overrides: Vec<(
        crate::elements::ViewTarget,
        crate::coordinates::AxisRef,
        crate::coordinates::AxisOptions,
    )>,
}

impl Drop for SharedPayload {
    fn drop(&mut self) {
        if !self.has_recursive_contents() {
            return;
        }
        let mut pending = Vec::new();
        self.take_recursive_contents(&mut pending);
        crate::composition::release::drain(pending);
    }
}

impl SharedPayload {
    /// Capture before measurement filtering. Relative slots need the full
    /// declaration; bar labels and offset members need the source positions.
    pub(super) fn retain_slot_coordinates(&mut self) {
        let bar = match self.input.as_ref() {
            PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => {
                self.bar_labels.is_some()
                    || matches!(
                        input.error_spec(),
                        Some(crate::spec::BarErrorSpec::Offsets { .. })
                    )
            }
            _ => false,
        };
        if self.position_input.is_none() && (bar || self.position.needs_original_coordinates()) {
            self.position_input = Some(Arc::clone(&self.input));
        }
    }

    pub(crate) fn original_bar_input(&self) -> Option<&crate::plots::BarInput> {
        match self.position_input.as_deref()? {
            PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => Some(input),
            _ => None,
        }
    }

    fn inherit_waterfall_settings(&mut self, src: &Self) {
        self.waterfall_display = src.waterfall_display;
        self.waterfall_invalid_base_column = src.waterfall_invalid_base_column;
        self.waterfall_labels.clone_from(&src.waterfall_labels);
        self.total_format.clone_from(&src.total_format);
    }

    fn inherit_stage_funnel_settings(&mut self, src: &Self) {
        self.stage_funnel_display
            .clone_from(&src.stage_funnel_display);
        self.stage_value_format.clone_from(&src.stage_value_format);
        self.stage_percent_format
            .clone_from(&src.stage_percent_format);
    }

    fn inherit_primary_bindings(&mut self, src: &Self) {
        self.binding_revisions.clone_from(&src.binding_revisions);
        self.domain_revisions.clone_from(&src.domain_revisions);
        self.source_rows.clone_from(&src.source_rows);
        self.panel_rows.clone_from(&src.panel_rows);
        self.matrix_units.clone_from(&src.matrix_units);
        self.matrix_regions.clone_from(&src.matrix_regions);
        self.strips.clone_from(&src.strips);
        self.upset_attributes.clone_from(&src.upset_attributes);
    }

    pub(crate) fn joint_panel(&self) -> Option<&crate::plots::marginal::StripPanel> {
        self.strips[crate::plots::marginal::MarginalStrip::Joint.slot()].as_deref()
    }

    pub(crate) fn has_mounted_strips(&self) -> bool {
        self.strips.iter().any(Option::is_some)
    }

    pub(crate) fn has_mounted_panels(&self) -> bool {
        self.has_mounted_strips()
            || self.matrix_regions.is_some()
            || !self.upset_attributes.is_empty()
    }

    pub(crate) fn has_recursive_contents(&self) -> bool {
        self.has_mounted_panels()
            || !self.insets.is_empty()
            || self
                .floating_components
                .iter()
                .any(|float| float.placement.owns_native_root())
            || self
                .added_layers
                .iter()
                .any(|entry| matches!(&entry.content, AddedLayerContent::Scientific(_)))
    }

    pub(crate) fn take_recursive_contents(
        &mut self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        if let Some(regions) = self.matrix_regions.take() {
            regions.take_recursive_contents(pending);
        }
        for panel in self.strips.iter_mut().filter_map(Option::take) {
            panel.take_recursive_contents(pending);
        }
        for panel in std::mem::take(&mut self.upset_attributes) {
            panel.take_recursive_contents(pending);
        }
        for inset in std::mem::take(&mut self.insets) {
            for child in inset.edits.into_values() {
                pending.push(crate::composition::release::Pending::Plot(
                    child.into_payload(),
                ));
            }
            pending.push(crate::composition::release::Pending::Plot(
                inset.child.into_payload(),
            ));
        }
        for float in std::mem::take(&mut self.floating_components) {
            float.placement.take_recursive_contents(pending);
        }
        for entry in std::mem::take(&mut self.added_layers) {
            if let AddedLayerContent::Scientific(layer) = entry.content {
                let layer = *layer;
                pending.push(crate::composition::release::Pending::Plot(
                    layer.source.into_payload(),
                ));
            }
        }
    }
}

impl PlotDescription {
    /// Close over the family declaration at read time. Start with the shared
    /// input, not a clone of the donor tree: even an unused sibling may own
    /// callbacks, nested plots or other live resources.
    #[expect(
        clippy::too_many_lines,
        reason = "copies all authored primary settings onto the isolated snapshot"
    )]
    pub(crate) fn primary_snapshot(&self, placement: &crate::data::InstanceId) -> Self {
        let src = &self.payload;
        let mut primary = Self::with_input(Arc::clone(&src.input), self.kind, None);
        primary.identity.clone_from(&self.identity);
        primary.alt_text.clone_from(&self.alt_text);
        primary.significance_mark_style = self.significance_mark_style;
        primary.raw_overlay = self.raw_overlay;
        primary.regression_band = self.regression_band;
        primary.facet_shrink = self.facet_shrink;
        primary.line_path_style = self.line_path_style;
        primary.line_connection.clone_from(&self.line_connection);
        primary.gaps = self.gaps;
        primary.step_where = self.step_where;
        primary.stack = self.stack;
        primary.interaction_connectors = self.interaction_connectors;
        primary.inherit_panel_projection(self);

        let dst = primary.payload_mut();
        dst.inherit_primary_bindings(src);
        dst.axis_order = src.axis_order;
        dst.overlay_row_mask.clone_from(&src.overlay_row_mask);
        dst.series.clone_from(&src.series);
        dst.hue.clone_from(&src.hue);
        dst.group.clone_from(&src.group);
        dst.facet.clone_from(&src.facet);
        dst.panel_themes.clone_from(&src.panel_themes);
        dst.native_scale = src.native_scale;
        dst.category_orders.clone_from(&src.category_orders);
        dst.labels.clone_from(&src.labels);
        dst.theme.clone_from(&src.theme);
        dst.alpha.clone_from(&src.alpha);
        dst.significance_layout = src.significance_layout;
        dst.significance.clone_from(&src.significance);
        dst.inherit_interval_settings(src);
        dst.stem_head = src.stem_head;
        dst.rug_length.clone_from(&src.rug_length);
        dst.rug_baseline = src.rug_baseline;
        dst.event_length.clone_from(&src.event_length);
        dst.inherit_distribution_settings(src);
        dst.qq_line = src.qq_line;
        dst.point_outline_visible = src.point_outline_visible;
        dst.color_label.clone_from(&src.color_label);
        dst.raincloud_hue_label.clone_from(&src.raincloud_hue_label);
        dst.continuous_color_scale
            .clone_from(&src.continuous_color_scale);
        dst.heatmap_layout = src.heatmap_layout;
        dst.heatmap_annotations = src.heatmap_annotations;
        dst.calendar_week_start = src.calendar_week_start;
        dst.calendar_month_borders = src.calendar_month_borders;
        dst.calendar_aggregate = src.calendar_aggregate;
        dst.calendar_timezone.clone_from(&src.calendar_timezone);
        dst.calendar_locale.clone_from(&src.calendar_locale);
        dst.calendar_show_values = src.calendar_show_values;
        dst.calendar_color_map.clone_from(&src.calendar_color_map);
        dst.proportion_format.clone_from(&src.proportion_format);
        dst.cell_value_format.clone_from(&src.cell_value_format);
        dst.heatmap_null_row_annotations
            .clone_from(&src.heatmap_null_row_annotations);
        dst.highlight_cells.clone_from(&src.highlight_cells);
        dst.display_mask.clone_from(&src.display_mask);
        dst.annotation_values.clone_from(&src.annotation_values);
        dst.estimate_labels = src.estimate_labels;
        dst.estimate_label_format
            .clone_from(&src.estimate_label_format);
        dst.bar_labels.clone_from(&src.bar_labels);
        dst.bar_label_format.clone_from(&src.bar_label_format);
        dst.color_by_sign = src.color_by_sign;
        dst.zero_line = src.zero_line;
        dst.line_band.clone_from(&src.line_band);
        dst.normal_band.clone_from(&src.normal_band);
        dst.estimate_status.clone_from(&src.estimate_status);
        dst.markers_visible = src.markers_visible;
        dst.markers_at.clone_from(&src.markers_at);
        dst.coefficient_reference_line = src.coefficient_reference_line;
        dst.point_size.clone_from(&src.point_size);
        dst.point_size_legend = src.point_size_legend;
        dst.point_size_legend_values
            .clone_from(&src.point_size_legend_values);
        dst.point_size_label.clone_from(&src.point_size_label);
        dst.point_color.clone_from(&src.point_color);
        dst.path_color.clone_from(&src.path_color);
        dst.scale_targets.extend(
            src.scale_targets
                .iter()
                .filter(|(r, _)| matches!(r.slot(), crate::elements::LayerSlot::Primary))
                .cloned(),
        );
        dst.line_width.clone_from(&src.line_width);
        dst.line_width_legend = src.line_width_legend;
        dst.line_width_label.clone_from(&src.line_width_label);
        dst.interaction_styles.clone_from(&src.interaction_styles);
        dst.categorical_color_scale
            .clone_from(&src.categorical_color_scale);
        dst.waffle.clone_from(&src.waffle);
        dst.inherit_waterfall_settings(src);
        dst.inherit_stage_funnel_settings(src);
        dst.indicator.clone_from(&src.indicator);
        dst.series_key.clone_from(&src.series_key);
        dst.position.clone_from(&src.position);
        dst.point_labels.clone_from(&src.point_labels);
        dst.primary_visible = src.primary_visible;
        dst.primary_child_ids.clone_from(&src.primary_child_ids);
        dst.point_shape_override
            .clone_from(&src.point_shape_override);
        dst.point_outline_stroke
            .clone_from(&src.point_outline_stroke);
        dst.primary_path_effects
            .clone_from(&src.primary_path_effects);
        dst.text_layouts.value.clone_from(&src.text_layouts.value);
        dst.text_layouts
            .null_row
            .clone_from(&src.text_layouts.null_row);
        dst.text_layouts
            .estimate
            .clone_from(&src.text_layouts.estimate);
        dst.text_layouts.total.clone_from(&src.text_layouts.total);
        dst.text_layouts
            .significance
            .clone_from(&src.text_layouts.significance);

        self.copy_primary_edits(dst, placement);
        primary
    }

    pub(crate) fn is_label_collection(&self) -> bool {
        self.payload
            .point_labels
            .as_ref()
            .is_some_and(|labels| labels.standalone)
    }

    /// Close a Scatter label child over the same projection inputs and
    /// observation domain, without making its sibling point an attached mark.
    pub(crate) fn label_collection(
        &self,
        role: crate::elements::ElementRole,
        placement: &crate::data::InstanceId,
    ) -> Option<crate::elements::point_labels::LabelCollection> {
        if role != crate::elements::ElementRole::DataLabel {
            return None;
        }
        let labels = self.payload.point_labels.as_ref()?;
        let mut source = self.primary_snapshot(placement);
        let dst = source.payload_mut();
        dst.point_labels = Some(Arc::new(crate::elements::point_labels::BoundLabels {
            standalone: true,
            ..labels.as_ref().clone()
        }));
        dst.element_overrides
            .retain(|key, _| dst.primary_child_ids.get(role, None, 0) == Some(&key.instance));
        dst.primary_visible = None;
        dst.legend_policy = LegendPolicy::Hidden;
        dst.series_key = crate::elements::LayerKey::Hidden;
        dst.point_size = None;
        dst.point_color = None;
        dst.point_outline_stroke = crate::style::StyleOverride::Inherited;
        dst.point_shape_override = None;
        dst.primary_path_effects.clear();
        dst.alpha = crate::alpha::AlphaInputs::default();
        Some(crate::elements::point_labels::LabelCollection::new(source))
    }

    fn copy_primary_edits(&self, dst: &mut SharedPayload, placement: &crate::data::InstanceId) {
        let src = &self.payload;
        for (key, edit) in &src.element_overrides {
            let mut key = key.clone();
            if &key.instance == placement {
                key.instance.clone_from(&self.identity);
            } else if key.instance != self.identity
                && !src
                    .primary_child_ids
                    .iter_all()
                    .any(|(_, _, id)| id == &key.instance)
            {
                continue;
            }
            dst.element_overrides.insert(key, edit.clone());
        }
    }

    /// Retain the standalone layer's projection without adopting the
    /// source Plot's visible axes, tick callbacks, or layout components.
    pub(crate) fn inherit_panel_projection(&mut self, source: &Self) {
        let host = self.payload_mut();
        host.coordinates.clone_from(&source.payload.coordinates);
        host.aspect = source.payload.aspect;
        for (axis, original) in host.axes.iter_mut().zip(&source.payload.axes) {
            axis.units.clone_from(&original.units);
            axis.window = original.window;
            axis.window_type_error
                .clone_from(&original.window_type_error);
            axis.temporal_window.clone_from(&original.temporal_window);
            axis.scale.clone_from(&original.scale);
            axis.reversed = original.reversed;
            axis.breaks.clone_from(&original.breaks);
        }
    }

    pub(crate) fn into_payload(self) -> Arc<SharedPayload> {
        self.payload
    }

    pub(crate) const fn legend_composition_spec(&self) -> crate::guides::LegendComposition {
        self.legend_composition
    }

    pub(super) fn new(input: PlotInput, kind: PlotKind) -> Self {
        let mut description = Self::with_input(Arc::new(input), kind, Theme::captured_default());
        description.refresh_panel_rows();
        description
    }

    /// A direct declaration has no construction scope of its own.
    pub(crate) fn training_host() -> Self {
        Self::with_input(Arc::new(PlotInput::Drawing), PlotKind::Drawing, None)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "initializes every independent PlotDescription field to its explicit default"
    )]
    fn with_input(
        input: Arc<PlotInput>,
        kind: PlotKind,
        default_theme: Option<Arc<Theme>>,
    ) -> Self {
        Self {
            identity: crate::data::InstanceId::new(),
            panel_root: None,
            kind,
            root_size: crate::layout::RootRequest::Natural,
            alt_text: crate::Text::UNSET,
            title: crate::Text::UNSET,
            subtitle: crate::Text::UNSET,
            significance_mark_style: None,
            legend_composition: crate::guides::LegendComposition::Combined,
            raw_overlay: RawOverlay::default(),
            regression_band: RegressionBand::default(),
            facet_shrink: None,
            stack: crate::plots::stackplot::StackOptions::default(),
            line_path_style: LinePathStyle::default(),
            line_connection: None,
            gaps: crate::plots::GapPolicy::default(),
            step_where: crate::spec::StepWhere::default(),
            interaction_connectors: None,
            payload: Arc::new(SharedPayload {
                input,
                binding_revisions: std::collections::HashMap::new(),
                domain_revisions: std::collections::HashMap::new(),
                alpha: crate::alpha::AlphaInputs::default(),
                alpha_label_formats: [None, None, None],
                matrix_units: std::collections::HashMap::new(),
                matrix_tick_formats: std::collections::HashMap::new(),
                source_rows: None,
                panel_rows: None,
                insets: Vec::new(),
                matrix_regions: None,
                strips: [None, None, None],
                upset_attributes: Vec::new(),
                axis_order: super::AxisOrder::Direct,
                overlay_row_mask: None,
                series: None,
                hue: None,
                group: None,
                caption: crate::Text::UNSET,
                x_label: crate::Text::UNSET,
                y_label: crate::Text::UNSET,
                labels: Labels::default(),
                axes: [AuthoredAxisSpec::default(), AuthoredAxisSpec::default()],
                text_layouts: crate::text::roles::TextRoles::default(),
                theme: None,
                default_theme,
                panel_themes: super::panel_themes::PanelThemes::default(),
                significance_layout: None,
                significance: Vec::new(),
                bar_spacing: BarSpacing::default(),
                bar_width: None,
                bar_align: crate::plots::BarAlign::default(),
                bar_baseline: None,
                bar_labels: None,
                bar_label_format: None,
                stairs_orientation: crate::coordinates::Orientation::Vertical,
                stairs_fill: false,
                stairs_close_chord: false,
                fill_orientation: crate::coordinates::Orientation::Vertical,
                horizon: crate::plots::fills::HorizonSpec::default(),
                fill_interpolate: crate::plots::FillInterpolate::default(),
                stem_head: crate::plots::StemHead::default(),
                rug_length: None,
                rug_baseline: crate::plots::RugBaseline::default(),
                event_length: None,
                histogram_bins: HistogramBins::default(),
                histogram_stat: None,
                histogram_cumulative: crate::stats::Cumulative::Off,
                histogram_bin_closure: crate::stats::BinClosure::Left,
                histogram_space: crate::stats::BinSpace::Data,
                histogram_measure: crate::stats::BinMeasure::Data,
                histogram_composite: Arc::new(HistogramComposite::default()),
                histogram_kde_overlay: None,
                histogram_element: crate::spec::HistogramElement::default(),
                density_kernel: Kernel::Gaussian,
                density_bandwidth: Bandwidth::default(),
                density_adjust: 1.0,
                density_grid_scope: crate::stats::DistributionScope::Group,
                histogram_bin_scope: crate::stats::DistributionScope::Panel,
                dotplot: crate::input::dotplot::DotplotSpec::default(),
                distribution_normalization: crate::stats::DistributionNormalization::WithinGroup,
                density_domain: crate::stats::DensityDomain::default(),
                density_sample_options: SampleDensityOptions::empty(),
                ecdf_tail: None,
                ecdf_complementary: None,
                ecdf_stat: crate::spec::EcdfStat::Proportion,
                boxplot: crate::spec::BoxplotSpec::default(),
                boxenplot: crate::spec::BoxenplotSpec::default(),
                violin: crate::spec::ViolinSpec::default(),
                ridgeline: crate::spec::RidgelineSpec::default(),
                errorbar: crate::spec::ErrorbarSpec::default(),
                summary_line_spec: crate::stats::grouped::SummarySpec::default(),
                qq_line: QqLine::default(),
                point_outline_visible: true,
                legend_policy: LegendPolicy::Automatic,
                legend_content: crate::guides::LegendContent::default(),
                color_label: crate::Text::UNSET,
                raincloud_hue_label: crate::Text::UNSET,
                color_label_format: None,
                continuous_color_scale: None,
                heatmap_layout: HeatmapLayout::default(),
                heatmap_annotations: false,
                calendar_week_start: crate::spec::WeekStart::default(),
                calendar_month_borders: true,
                calendar_aggregate: None,
                calendar_timezone: None,
                calendar_locale: None,
                calendar_show_values: false,
                calendar_color_map: None,
                proportion_format: None,
                cell_value_format: None,
                heatmap_null_row_annotations: Vec::new(),
                highlight_cells: None,
                display_mask: None,
                annotation_values: None,
                estimate_labels: false,
                estimate_label_format: None,
                native_scale: false,
                category_orders: CategoryOrders::default(),
                color_by_sign: false,
                zero_line: false,
                line_band: None,
                normal_band: None,
                estimate_status: None,
                markers_visible: kind.markers_visible_by_default(),
                markers_at: None,
                coefficient_reference_line: None,
                interval_selection: None,
                axis_interval_selections: [None, None],
                aspect: crate::coordinates::Aspect::Auto,
                secondary_axes: Vec::new(),
                coordinates: crate::coordinates::Coordinates::cartesian(),
                coordinate_grids: Vec::new(),
                floating_axes: Vec::new(),
                grid_lines: None,
                element_components: Vec::new(),
                element_component_orders: std::collections::HashMap::new(),
                fixed_components: Vec::new(),
                floating_components: Vec::new(),
                table_components: Vec::new(),
                text_components: Vec::new(),
                guide_components: Vec::new(),
                component_order: Vec::new(),
                point_size: None,
                point_size_legend: true,
                point_size_legend_values: None,
                point_size_label: crate::Text::UNSET,
                point_size_label_format: None,
                point_color: None,
                path_color: None,
                line_width: None,
                line_width_legend: true,
                line_width_label: crate::Text::UNSET,
                line_width_label_format: None,
                scale_color_formats: std::collections::HashMap::new(),
                scale_groups: Vec::new(),
                facet_scale_views: Vec::new(),
                scale_targets: Vec::new(),
                shared_channel_domains: std::collections::HashMap::new(),
                facet: None,
                interaction_styles: None,
                categorical_color_scale: None,
                waffle: crate::input::waffle::WaffleSpec::default(),
                waterfall_labels: None,
                waterfall_display: crate::spec::WaterfallDisplayOptions::default(),
                waterfall_invalid_base_column: false,
                stage_funnel_display: crate::spec::StageFunnelDisplayOptions::default(),
                stage_value_format: None,
                stage_percent_format: None,
                invalid_function_option: None,
                total_format: None,
                indicator: crate::plots::indicator::IndicatorSpec::default(),
                series_key: crate::elements::LayerKey::Auto,
                position: crate::plots::Positions::default(),
                position_input: None,
                point_labels: None,
                point_layers: Vec::new(),
                point_layer_slots: Vec::new(),
                bar_point_layers: Vec::new(),
                bar_point_layer_slots: Vec::new(),
                added_layers: Vec::new(),
                next_added_slot: 0,
                primary_present: !matches!(kind, PlotKind::Drawing | PlotKind::Table),
                primary_visible: None,
                drawing_editable: kind == PlotKind::Drawing,
                primary_child_ids: crate::elements::model::PrimaryChildIds::seed_for_kind(kind),
                layer_draw_order: if matches!(kind, PlotKind::Drawing | PlotKind::Table) {
                    Vec::new()
                } else {
                    vec![crate::elements::LayerSlot::Primary]
                },
                element_overrides: std::collections::HashMap::new(),
                drawing_axes: Vec::new(),
                point_shape_override: None,
                point_outline_stroke: crate::style::StyleOverride::Inherited,
                primary_path_effects: Vec::new(),
                measured_facets: std::collections::HashMap::new(),
                measurement_rows: Default::default(),
                measurement_facet: None,
                local_axis_overrides: Vec::new(),
            }),
        }
    }

    pub(crate) fn line_function_input(&self) -> Option<&crate::input::LineFunctionInput> {
        match self.payload.input.as_ref() {
            PlotInput::LineFunction(input) => Some(input),
            _ => None,
        }
    }

    pub(crate) fn line_path_function_input(&self) -> Option<&crate::input::LinePathFunctionInput> {
        match self.payload.input.as_ref() {
            PlotInput::LinePathFunction(input) => Some(input),
            _ => None,
        }
    }

    pub(crate) fn is_function_curve(&self) -> bool {
        matches!(
            self.payload.input.as_ref(),
            PlotInput::LineFunction(_) | PlotInput::LinePathFunction(_)
        )
    }

    pub(crate) fn is_host_axis_function(&self) -> bool {
        self.line_function_input()
            .is_some_and(|input| input.domain.is_host_axis())
    }

    pub(crate) fn payload_mut(&mut self) -> &mut SharedPayload {
        // Detach derived state before granting write access, even for edits
        // that preserve births (bindings, visibility and sibling order).
        if let Some(root) = &mut self.panel_root {
            root.invalidate();
        }
        Arc::make_mut(&mut self.payload)
    }

    pub(crate) fn insets_spec(&self) -> &[PlotInset] {
        &self.payload.insets
    }

    pub(crate) fn added_layers_spec(&self) -> &[AddedLayerEntry] {
        &self.payload.added_layers
    }

    #[allow(dead_code, reason = "used by Step 7 element edits and Step 8 overlays")]
    pub(crate) fn added_layers_mut(&mut self) -> &mut Vec<AddedLayerEntry> {
        &mut self.payload_mut().added_layers
    }

    pub(crate) fn local_axis_overrides_spec(
        &self,
    ) -> &[(
        crate::elements::ViewTarget,
        crate::coordinates::AxisRef,
        crate::coordinates::AxisOptions,
    )] {
        &self.payload.local_axis_overrides
    }

    /// An installed placement is copied with its edits, including sparse row
    /// records which live outside the authored Element tree.
    pub(crate) fn refresh_placement_identity(&mut self) -> crate::Result<()> {
        let payload = self.payload_mut();
        let entry = payload
            .added_layers
            .first_mut()
            .ok_or_else(|| crate::Error::Data("missing scientific placement root".into()))?;
        if let Some(layer) = entry
            .as_authored_mut()
            .filter(|_| !payload.element_overrides.is_empty())
        {
            let mut births = std::collections::HashMap::new();
            layer.refresh_identity(|old, new| {
                births.insert(old, new);
            });
            payload.remap_overrides(&births);
        } else {
            entry.content.refresh_identity();
        }
        Ok(())
    }

    /// Return the actual births minted for this installation. A scientific
    /// snapshot owns only these edits, never overrides of detached siblings.
    pub(crate) fn refresh_scientific_identity(
        &mut self,
    ) -> std::collections::HashMap<crate::data::InstanceId, crate::data::InstanceId> {
        let old_root = self.identity.clone();
        let new_root = crate::data::InstanceId::new();
        self.identity = new_root.clone();
        let (new_children, mut id_map) = self.payload.primary_child_ids.remap_fresh();
        id_map.insert(old_root, new_root);
        let p = self.payload_mut();
        for pl in &mut p.point_layers {
            let new_id = crate::data::InstanceId::new();
            id_map.insert(pl.identity.clone(), new_id.clone());
            pl.identity = new_id;
        }
        for bpl in &mut p.bar_point_layers {
            let new_id = crate::data::InstanceId::new();
            id_map.insert(bpl.identity.clone(), new_id.clone());
            bpl.identity = new_id;
        }
        p.primary_child_ids = new_children;
        p.remap_overrides(&id_map);
        id_map
    }

    #[expect(
        clippy::too_many_lines,
        reason = "atomically validates overlay target, split, compatibility, secondary axes, sibling names, and draw order before mutating"
    )]
    pub(crate) fn apply_overlay_and_push_contents(
        &mut self,
        batch: crate::elements::overlay::OverlayBatch,
        options: &crate::elements::Overlay,
        inherited_horiz: Option<&crate::coordinates::AxisOptions>,
        inherited_vert: Option<&crate::coordinates::AxisOptions>,
    ) -> crate::Result<Vec<usize>> {
        use crate::elements::ops::path_text;
        let crate::elements::overlay::OverlayBatch {
            mut items,
            mut transfer,
            retained_slots,
        } = batch;
        options.validate()?;
        if let Some(target) = &options.target {
            crate::elements::overlay::validate_view_target_against_host_plot(
                self,
                target,
                "overlay/add_with",
            )?;
        }
        for (content, is_primary_item) in &items {
            if *is_primary_item {
                if let AddedLayerContent::Scientific(sci) = content {
                    crate::elements::overlay::validate_scientific_overlay_compatibility(
                        self,
                        &sci.source,
                        options,
                    )?;
                }
                crate::elements::overlay::validate_split_against_host(
                    self.facet_spec(),
                    content.row_count(),
                    options.split.as_ref(),
                    options.split_grid.as_ref(),
                    "overlay/add_with",
                )?;
            }
        }
        let positions_only=items.iter().all(|(content,_)|matches!(content,AddedLayerContent::Authored(layer) if !layer.owns_observations()));
        let new_horiz_sec = crate::elements::overlay::plan_secondary_axis_for_overlay(
            self.secondary_axes_spec(),
            options.x_axis.as_ref(),
            options.x_axis_bare_side,
            true,
            inherited_horiz,
            positions_only,
        )?;
        let mut provisional_sec = self.secondary_axes_spec().to_vec();
        if let Some(ref created) = new_horiz_sec {
            provisional_sec.push(created.clone());
        }
        let new_vert_sec = crate::elements::overlay::plan_secondary_axis_for_overlay(
            &provisional_sec,
            options.y_axis.as_ref(),
            options.y_axis_bare_side,
            false,
            inherited_vert,
            positions_only,
        )?;

        let mut pending_names: std::collections::HashSet<String> = self
            .payload
            .added_layers
            .iter()
            .filter_map(|e| e.name().map(str::to_owned))
            .collect();
        for (content, is_primary_item) in &mut items {
            if retained_slots.is_some() {
                // A host remount transports the actual edited attachment. Its
                // original options must not overwrite a replacement or edit.
                if let Some(name) = content.name() {
                    if !pending_names.insert(name.to_owned()) {
                        return Err(crate::Error::Data(
                            format!("duplicate sibling layer name {name:?}").into(),
                        ));
                    }
                }
                if let AddedLayerContent::Scientific(sci) = content {
                    crate::elements::overlay::validate_scientific_overlay_compatibility(
                        self,
                        &sci.source,
                        &crate::elements::Overlay {
                            x_axis: sci.x_axis.clone(),
                            y_axis: sci.y_axis.clone(),
                            ..Default::default()
                        },
                    )?;
                }
                continue;
            }
            if *is_primary_item {
                if let Some(name) = &options.name {
                    content.set_name(Some(name.clone()));
                }
            }
            if let Some(name) = content.name().map(str::to_owned) {
                let reserved = !*is_primary_item && options.name.as_ref() == Some(&name);
                if reserved || !pending_names.insert(name.clone()) {
                    if *is_primary_item && (transfer.is_none() || options.name.is_some()) {
                        return Err(crate::Error::Data(
                            format!("duplicate sibling layer name {name:?}").into(),
                        ));
                    }
                    // Clear colliding inherited child-layer sibling name rather than blocking valid overlay.
                    content.set_name(None);
                }
            }
            match content {
                AddedLayerContent::Authored(layer) => {
                    if let Some(target) = &options.target {
                        layer.facet_target = Some(target.clone());
                    }
                    if *is_primary_item {
                        if let Some(split) = &options.split {
                            layer.split = Some(split.clone());
                            layer.split_col = None;
                        }
                        if let Some((sr, sc)) = &options.split_grid {
                            layer.split = Some(sr.clone());
                            layer.split_col = Some(sc.clone());
                        }
                        if let Some(key) = &options.key {
                            layer.layer_key = key.clone();
                        }
                    }
                    // Whole-plot axis dispatch belongs on the actual carrier.
                    // A direct add_with still rejects a second label placement.
                    if transfer.is_none() || !path_text::has_reference(layer) {
                        if let Some(ax) = &options.x_axis {
                            if layer.x_axis.is_none() || *is_primary_item {
                                layer.x_axis = Some(ax.clone());
                            }
                        }
                        if let Some(ay) = &options.y_axis {
                            if layer.y_axis.is_none() || *is_primary_item {
                                layer.y_axis = Some(ay.clone());
                            }
                        }
                    }
                    if let Some(clip) = &options.clip {
                        layer.clip = clip.clone();
                    }
                    layer.domain_use = options.domain;
                    layer.refresh_stat();
                    if transfer.is_none() {
                        path_text::bind_layer(self, layer)?;
                    }
                }
                AddedLayerContent::Scientific(sci) => {
                    if let Some(target) = &options.target {
                        sci.facet_target = Some(target.clone());
                    }
                    if *is_primary_item {
                        if let Some(split) = &options.split {
                            sci.split = Some(split.clone());
                            sci.split_col = None;
                        }
                        if let Some((sr, sc)) = &options.split_grid {
                            sci.split = Some(sr.clone());
                            sci.split_col = Some(sc.clone());
                        }
                        if let Some(key) = &options.key {
                            // An attachment directive replaces the source request, including
                            // an explicit reset to Auto. Omission preserves the source.
                            sci.set_attachment_key(key.clone());
                        }
                    }
                    if let Some(ax) = &options.x_axis {
                        if sci.x_axis.is_none() || *is_primary_item {
                            sci.x_axis = Some(ax.clone());
                        }
                    }
                    if let Some(ay) = &options.y_axis {
                        if sci.y_axis.is_none() || *is_primary_item {
                            sci.y_axis = Some(ay.clone());
                        }
                    }
                    if let Some(clip) = &options.clip {
                        sci.clip = Some(clip.clone());
                    }
                    sci.domain_use = options.domain;
                }
            }
        }

        // Pre-validate anchor order BEFORE committing any secondary axes or layer slots!
        let insert_pos = if let Some(order) = &options.order {
            let draw_order = &self.payload.layer_draw_order;
            match order {
                crate::elements::LayerOrder::Above => draw_order.len(),
                crate::elements::LayerOrder::Below => 0,
                crate::elements::LayerOrder::Before(anchor) => {
                    let target_slot = resolve_anchor_slot(self, anchor)?;
                    draw_order
                        .iter()
                        .position(|&s| s == target_slot)
                        .ok_or_else(|| {
                            crate::Error::Data(
                                "order anchor slot is not active on this plot".into(),
                            )
                        })?
                }
                crate::elements::LayerOrder::After(anchor) => {
                    let target_slot = resolve_anchor_slot(self, anchor)?;
                    draw_order
                        .iter()
                        .position(|&s| s == target_slot)
                        .ok_or_else(|| {
                            crate::Error::Data(
                                "order anchor slot is not active on this plot".into(),
                            )
                        })?
                        + 1
                }
            }
        } else {
            self.payload.content_position(match items.as_slice() {
                [(content, _)] => Some(content),
                _ => None,
            })
        };

        for (content, _) in &mut items {
            if let AddedLayerContent::Authored(layer) = content {
                self.capture_layer_coordinates(layer);
            }
        }
        // Rebinding can still reject a filtered or invalid dependency after
        // slot allocation. Publish axes, order, edits and births together.
        let mut staged = (transfer.is_some()
            || !self.secondary_axes_spec().is_empty()
            || self.source_unit(0).is_some()
            || self.source_unit(1).is_some()
            || new_horiz_sec.is_some()
            || new_vert_sec.is_some())
        .then(|| self.clone());
        let destination = staged.as_mut().unwrap_or(self);
        let payload = destination.payload_mut();
        if let Some(created) = new_horiz_sec {
            payload.secondary_axes.push(created);
        }
        if let Some(created) = new_vert_sec {
            payload.secondary_axes.push(created);
        }
        if let Some(t) = &mut transfer {
            t.install_axes(&mut payload.secondary_axes)?;
        }
        let mut slots = Vec::with_capacity(items.len());
        let start = insert_pos.min(payload.layer_draw_order.len());
        for (cursor, (mut content, _)) in (start..).zip(items) {
            payload.install_snapshot_edits(&mut content)?;
            let slot = retained_slots
                .as_ref()
                .map_or(payload.next_added_slot, |ids| ids[slots.len()]);
            payload.next_added_slot = slot
                .checked_add(1)
                .ok_or_else(|| crate::Error::Data("added layer slot counter overflow".into()))?;
            if let Some(t) = &mut transfer {
                t.installed(content.id(), slot);
            }
            payload.added_layers.push(AddedLayerEntry { slot, content });
            payload
                .layer_draw_order
                .insert(cursor, crate::elements::LayerSlot::Added(slot));
            slots.push(slot);
        }
        destination.capture_new_sources();
        destination.capture_scale_bars()?;
        if let Some(mut staged) = staged {
            if let Some(t) = transfer {
                t.finish(&mut staged)?;
            }
            for side in 0..2 {
                staged.capture_secondary_references(side)?;
            }
            *self = staged;
        }
        Ok(slots)
    }

    pub(crate) fn apply_overlay_and_push_content(
        &mut self,
        content: AddedLayerContent,
        options: &crate::elements::Overlay,
        inherited_horiz: Option<&crate::coordinates::AxisOptions>,
        inherited_vert: Option<&crate::coordinates::AxisOptions>,
    ) -> crate::Result<usize> {
        let slots = self.apply_overlay_and_push_contents(
            crate::elements::overlay::OverlayBatch::single(content),
            options,
            inherited_horiz,
            inherited_vert,
        )?;
        Ok(slots[0])
    }

    pub(crate) fn push_added_content(
        &mut self,
        content: AddedLayerContent,
    ) -> crate::Result<usize> {
        self.push_mounted_content(content, None)
    }

    pub(crate) fn push_mounted_content(
        &mut self,
        mut content: AddedLayerContent,
        mounted: Option<&crate::layout::FacetCell>,
    ) -> crate::Result<usize> {
        if self.kind() == PlotKind::Table {
            return Err(crate::Error::Data(
                "Table cannot host scientific layers".into(),
            ));
        }
        if let AddedLayerContent::Authored(layer) = &mut content {
            crate::elements::ops::path_text::bind_layer(self, layer)?;
            self.capture_layer_coordinates(layer);
        }
        if let AddedLayerContent::Scientific(sci) = &content {
            crate::elements::overlay::validate_scientific_overlay_compatibility(
                self,
                &sci.source,
                &crate::elements::Overlay::default(),
            )?;
        }
        // Standalone placement wrappers resolve the actual supplier later.
        if self.panel_root.is_none() && content.facet_target().is_some() {
            content.validate_note(self, mounted)?;
        }
        if let Some(name) = content.name() {
            if self
                .payload
                .added_layers
                .iter()
                .any(|e| e.name() == Some(name))
            {
                return Err(crate::Error::Data(
                    format!("duplicate sibling layer name {name:?}").into(),
                ));
            }
        }
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot
            .checked_add(1)
            .ok_or_else(|| crate::Error::Data("added layer slot counter overflow".into()))?;
        payload.install_snapshot_edits(&mut content)?;
        payload.install_added_entry(AddedLayerEntry { slot, content });
        self.capture_new_sources();
        self.capture_scale_bars()?;
        Ok(slot)
    }

    pub(crate) fn push_panel_annotation(&mut self, annotation: PlotTextAnnotation) {
        self.push_annotation_layer(annotation.into_layer());
    }

    pub(crate) fn push_guide(&mut self, mut guide: GuideSpec) {
        // The infallible guide API can receive a clone from an unbound Drawing.
        // Leave an ambiguous reference unresolved so preflight diagnoses it.
        if guide.is_scale_bar() && guide.get_scale_bar_unit().is_none() {
            if let Ok(reference) = self.scale_bar_reference() {
                guide.scale_bar_unit = reference;
            }
        }
        self.push_annotation_layer(crate::elements::AuthoredLayer::new(vec![
            crate::Element::guide(guide),
        ]));
    }

    fn push_annotation_layer(&mut self, mut layer: crate::elements::AuthoredLayer) {
        self.capture_layer_coordinates(&mut layer);
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot.saturating_add(1);
        payload.install_added_entry(AddedLayerEntry::authored(slot, layer));
    }

    pub(crate) fn push_point_layer(&mut self, layer: PointLayer) {
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot.saturating_add(1);
        payload.point_layers.push(layer);
        payload.point_layer_slots.push(slot);
        let position = payload.content_position(None);
        payload
            .layer_draw_order
            .insert(position, crate::elements::LayerSlot::Added(slot));
    }

    pub(crate) fn push_bar_point_layer(&mut self, layer: BarPointLayer) {
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot.saturating_add(1);
        payload.bar_point_layers.push(layer);
        payload.bar_point_layer_slots.push(slot);
        let position = payload.content_position(None);
        payload
            .layer_draw_order
            .insert(position, crate::elements::LayerSlot::Added(slot));
    }

    pub(crate) fn primary_present_spec(&self) -> bool {
        self.payload.primary_present
    }

    pub(crate) fn primary_visible_spec(&self) -> bool {
        self.payload.primary_visible.unwrap_or(true)
    }

    pub(crate) fn primary_visible_override(&self) -> Option<bool> {
        self.payload.primary_visible
    }

    pub(crate) fn set_primary_visible(&mut self, visible: Option<bool>) {
        self.payload_mut().primary_visible = visible;
    }

    pub(crate) fn set_point_color(&mut self, channel: Option<crate::scales::ColorChannel>) {
        self.payload_mut().point_color = channel;
        self.capture_color_reference();
        self.renew_role(crate::data::DataRole::PointColor);
    }

    pub(crate) fn set_point_size(&mut self, decl: Option<PointSizeDeclaration>) {
        let mapped = matches!(decl, Some(PointSizeDeclaration::Mapped(..)));
        let payload = self.payload_mut();
        payload.point_size = decl;
        if !mapped {
            payload.point_size_legend_values = None;
            payload.point_size_label = crate::Text::UNSET;
            payload.scale_targets.retain(|(r, _)| {
                !(r.panel().steps().is_empty()
                    && r.slot() == crate::elements::LayerSlot::Primary
                    && r.channel() == crate::scales::ScaleChannel::PointSize)
            });
            payload.shared_channel_domains.retain(|&(slot, ch, _), _| {
                !(slot == crate::elements::LayerSlot::Primary
                    && ch == crate::scales::ScaleChannel::PointSize)
            });
        }
        self.capture_size_reference();
        self.renew_role(crate::data::DataRole::PointSize);
    }

    pub(crate) fn set_line_width(&mut self, decl: Option<LineWidthDeclaration>) {
        self.payload_mut().line_width = decl;
        self.capture_width_reference();
        self.renew_role(crate::data::DataRole::LineWidth);
    }

    pub(crate) fn set_primary_point_shape(&mut self, shape: Option<crate::style::PointShape>) {
        self.payload_mut().point_shape_override = shape;
    }

    pub(crate) fn set_primary_point_outline(
        &mut self,
        stroke: crate::style::StyleOverride<crate::style::Stroke>,
    ) {
        let kind = self.kind;
        let raw_overlay = self.raw_overlay;
        let p = self.payload_mut();
        p.point_outline_visible = !matches!(stroke, crate::style::StyleOverride::Disabled);
        p.point_outline_stroke = stroke;
        let roles_to_clear: &[crate::elements::ElementRole] = if kind == PlotKind::Boxplot {
            &[
                crate::elements::ElementRole::Outlier,
                crate::elements::ElementRole::RawPoint,
            ]
        } else if let Some(role) = primary_single_point_role(kind, raw_overlay) {
            match role {
                crate::elements::ElementRole::Point => &[crate::elements::ElementRole::Point],
                crate::elements::ElementRole::RawPoint => &[crate::elements::ElementRole::RawPoint],
                crate::elements::ElementRole::StripPoint => {
                    &[crate::elements::ElementRole::StripPoint]
                }
                _ => &[],
            }
        } else {
            &[]
        };
        for &role in roles_to_clear {
            if let Some(cid) = p.primary_child_ids.get(role, None, 0).cloned() {
                let key = crate::elements::model::OverrideKey {
                    instance: cid,
                    occurrence: None,
                    selection: None,
                };
                if let Some(rec) = p.element_overrides.get_mut(&key) {
                    rec.point_outline = crate::style::StyleOverride::Inherited;
                    rec.edge_color = None;
                    rec.edge_width = None;
                    if rec.is_empty() {
                        p.element_overrides.remove(&key);
                    }
                }
            }
        }
    }

    pub(crate) fn set_primary_path_effects(&mut self, effects: Vec<crate::style::PathEffect>) {
        self.payload_mut().primary_path_effects = effects;
    }

    pub(crate) fn set_markers_visible(&mut self, visible: bool) {
        let p = self.payload_mut();
        p.markers_visible = visible;
        if let Some(cid) = p
            .primary_child_ids
            .get(crate::elements::ElementRole::Point, None, 0)
            .cloned()
        {
            let key = crate::elements::model::OverrideKey {
                instance: cid,
                occurrence: None,
                selection: None,
            };
            if let Some(rec) = p.element_overrides.get_mut(&key) {
                rec.visible = None;
                if rec.is_empty() {
                    p.element_overrides.remove(&key);
                }
            }
        }
    }

    pub(crate) fn set_interaction_connectors(&mut self, visible: bool) {
        self.interaction_connectors = Some(visible);
        let p = self.payload_mut();
        if let Some(cid) = p
            .primary_child_ids
            .get(crate::elements::ElementRole::Line, None, 0)
            .cloned()
        {
            let key = crate::elements::model::OverrideKey {
                instance: cid,
                occurrence: None,
                selection: None,
            };
            if let Some(rec) = p.element_overrides.get_mut(&key) {
                rec.visible = None;
                if rec.is_empty() {
                    p.element_overrides.remove(&key);
                }
            }
        }
    }

    pub(crate) fn set_significance_mark_style(
        &mut self,
        style: Option<crate::elements::SignificanceMarkStyle>,
    ) {
        self.significance_mark_style = style;
    }

    pub(crate) fn layer_draw_order_spec(&self) -> &[crate::elements::LayerSlot] {
        &self.payload.layer_draw_order
    }

    /// True when no other data or added layer is painted between the panel
    /// surface and `slot`.
    pub(crate) fn is_first_paint_layer(&self, slot: crate::elements::LayerSlot) -> bool {
        let order = self.layer_draw_order_spec();
        order.first() == Some(&slot)
            || (order.is_empty() && slot == crate::elements::LayerSlot::Primary)
    }

    pub(crate) fn prune_source_row_overrides(&mut self, rows: Option<&SourceRows>) {
        if self.payload.element_overrides.is_empty() {
            return;
        }
        let payload = self.payload_mut();
        let added_ids = Self::collect_added_instance_ids(payload);
        payload.element_overrides.retain(|key, _| {
            if added_ids.contains(&key.instance) {
                return true;
            }
            match &key.selection {
                Some(crate::elements::ElementSelection::RowId(id)) => {
                    rows.is_some_and(|rows| rows.slot(*id).is_some())
                }
                Some(crate::elements::ElementSelection::RowSlot(_)) => false,
                _ => true,
            }
        });
    }

    pub(crate) fn prune_horizon_levels(&mut self, reset: bool) {
        use crate::elements::{ElementRole, ElementSelection, MemberKeyValue};
        let payload = self.payload_mut();
        let Some(area) = payload.primary_child_ids.get(ElementRole::Area, None, 0) else {
            return;
        };
        payload.element_overrides.retain(|key, _| {
            if &key.instance != area {
                return true;
            }
            let Some(ElementSelection::Member(member)) = &key.selection else {
                return true;
            };
            !reset
                && matches!(member.value(),MemberKeyValue::Level(k) if payload.horizon.contains(k))
        });
    }

    pub(crate) fn prune_group_overrides(
        &mut self,
        previous: Option<&crate::data::group_key::LineGroupDomain>,
    ) {
        if self.payload.element_overrides.is_empty() {
            return;
        }
        let compatible = previous == self.line_group_domain().as_deref();
        let horizon = self.kind() == PlotKind::Horizon;
        let valid_groups: std::collections::HashSet<crate::data::GroupKey> =
            crate::elements::ops::primary_group_keys(self)
                .1
                .into_iter()
                .collect();
        let payload = self.payload_mut();
        let mut added_ids = Self::collect_added_instance_ids(payload);
        // Only labels on the primary line follow its connection domain.
        // Preserve selections on labels bound to independent installations.
        for layer in payload.added_layers.iter().filter_map(|e| e.as_authored()) {
            use crate::elements::ops::{authored_declarations, path_text};
            for el in authored_declarations(&layer.elements).filter(|el| path_text::repeated(el)) {
                if path_text::dependency(el)
                    .is_some_and(|r| r.layer_slot() == Some(crate::elements::LayerSlot::Primary))
                {
                    added_ids.remove(&el.id);
                    if path_text::label(layer).is_some() {
                        added_ids.remove(&layer.id);
                    }
                }
            }
        }
        payload.element_overrides.retain(|key, _| {
            if added_ids.contains(&key.instance) {
                return true;
            }
            match &key.selection {
                Some(crate::elements::ElementSelection::Group(gk)) => {
                    compatible && valid_groups.contains(gk)
                }
                Some(crate::elements::ElementSelection::Member(m)) if horizon => {
                    compatible && m.group_key().is_some_and(|g| valid_groups.contains(g))
                }
                _ => true,
            }
        });
    }

    pub(crate) fn prune_facet_occurrence_overrides(&mut self) {
        let payload = self.payload_mut();
        payload
            .scale_targets
            .retain(|(key, _)| key.panel().steps().is_empty());
        payload.element_overrides.retain(|key, _| {
            let Some(occ) = &key.occurrence else {
                return true;
            };
            !occ.steps()
                .iter()
                .any(|step| matches!(step, crate::layout::PanelStep::Facet(_)))
        });
    }

    fn collect_added_instance_ids(
        payload: &SharedPayload,
    ) -> std::collections::HashSet<crate::data::InstanceId> {
        let mut out = std::collections::HashSet::new();
        for pl in &payload.point_layers {
            out.insert(pl.identity.clone());
        }
        for bpl in &payload.bar_point_layers {
            out.insert(bpl.identity.clone());
        }
        for entry in &payload.added_layers {
            match &entry.content {
                AddedLayerContent::Authored(layer) => {
                    crate::elements::ops::collect_layer_subtree_ids(layer, &mut out);
                }
                AddedLayerContent::Scientific(sci) => {
                    out.insert(sci.source.identity.clone());
                    out.extend(sci.source.payload.primary_child_ids.all_ids());
                    for pl in &sci.source.payload.point_layers {
                        out.insert(pl.identity.clone());
                    }
                    for bpl in &sci.source.payload.bar_point_layers {
                        out.insert(bpl.identity.clone());
                    }
                }
            }
        }
        out
    }

    pub(crate) fn drawing_axes_spec(&self) -> &[crate::coordinates::AxisRef] {
        &self.payload.drawing_axes
    }

    pub(crate) fn x_label_text_provided(&self) -> Option<&crate::Text> {
        self.payload.x_label.provided()
    }

    pub(crate) fn y_label_text_provided(&self) -> Option<&crate::Text> {
        self.payload.y_label.provided()
    }

    /// Whether any `axis_in` override targets primary axis `side` (`0 = X`, `1 = Y`) on this panel.
    pub(crate) fn effective_primary_axis_spec(
        &self,
        side: usize,
        original_facet: Option<&crate::layout::FacetCell>,
        panel_path: &crate::layout::PanelPath,
    ) -> (
        crate::layout::panel::AuthoredAxisSpec,
        Option<crate::Text>,
        bool,
        bool,
    ) {
        let target_axis = if side == 0 {
            crate::coordinates::AxisRef::X
        } else {
            crate::coordinates::AxisRef::Y
        };
        let mut spec = if side == 0 {
            self.x_axis_spec().clone()
        } else {
            self.y_axis_spec().clone()
        };
        let mut label_override: Option<crate::Text> = None;
        let mut visible = true;
        let mut touched = false;
        for (target, axis, edit) in self.local_axis_overrides_spec() {
            if *axis == target_axis && target.matches_panel(original_facet, panel_path) {
                edit.apply_to_authored(&mut spec, &mut label_override, &mut visible);
                touched = true;
            }
        }
        (spec, label_override, visible, touched)
    }

    /// Resolve a declared secondary axis with panel-local `axis_in` overrides merged,
    /// borrowing the declaration when no override applies instead of cloning its options.
    pub(crate) fn effective_secondary_axis_cow<'a>(
        &'a self,
        sec: &'a crate::coordinates::SecondaryAxis,
        index: usize,
        original_facet: Option<&crate::layout::FacetCell>,
        panel_path: &crate::layout::PanelPath,
    ) -> crate::Result<std::borrow::Cow<'a, crate::coordinates::SecondaryAxis>> {
        let target_axis = crate::coordinates::AxisRef::Secondary {
            side: sec.side(),
            index,
        };
        let mut opts = None;
        for (target, axis, edit) in self.local_axis_overrides_spec() {
            if *axis == target_axis && target.matches_panel(original_facet, panel_path) {
                crate::builder::merge_axis_options(
                    opts.get_or_insert_with(|| sec.get_options().clone()),
                    edit,
                );
            }
        }
        match opts {
            Some(opts) => sec
                .with_effective_options(opts)
                .map(std::borrow::Cow::Owned),
            None => Ok(std::borrow::Cow::Borrowed(sec)),
        }
    }

    /// Resolve a declared secondary axis with panel-local `axis_in` overrides merged.
    pub(crate) fn effective_secondary_axis(
        &self,
        sec: &crate::coordinates::SecondaryAxis,
        index: usize,
        original_facet: Option<&crate::layout::FacetCell>,
        panel_path: &crate::layout::PanelPath,
    ) -> crate::Result<crate::coordinates::SecondaryAxis> {
        self.effective_secondary_axis_cow(sec, index, original_facet, panel_path)
            .map(std::borrow::Cow::into_owned)
    }

    /// Resolve a declared floating axis with panel-local `axis_in` overrides merged.
    pub(crate) fn effective_floating_axis(
        &self,
        floating: &crate::coordinates::FloatingAxis,
        original_facet: Option<&crate::layout::FacetCell>,
        panel_path: &crate::layout::PanelPath,
    ) -> crate::coordinates::FloatingAxis {
        let Some(name) = floating.name.as_deref() else {
            return floating.clone();
        };
        let target_axis = crate::coordinates::AxisRef::Floating(name.to_owned());
        let mut out = floating.clone();
        for (target, axis, edit) in self.local_axis_overrides_spec() {
            if *axis == target_axis && target.matches_panel(original_facet, panel_path) {
                crate::builder::merge_axis_options(&mut out.options, edit);
            }
        }
        out
    }

    pub(crate) fn point_shape_override_spec(&self) -> Option<&crate::style::PointShape> {
        self.payload.point_shape_override.as_ref()
    }

    pub(crate) fn point_outline_stroke_spec(
        &self,
    ) -> &crate::style::StyleOverride<crate::style::Stroke> {
        &self.payload.point_outline_stroke
    }

    pub(crate) fn primary_path_effects_spec(&self) -> &[crate::style::PathEffect] {
        &self.payload.primary_path_effects
    }

    pub(crate) fn component_scopes(
        &self,
    ) -> crate::Result<Vec<(crate::layout::PanelPath, PlotComponents<'_>)>> {
        use crate::layout::{fit::reserve_growth, PanelPath};
        let mut scopes = Vec::new();
        let mut stack = vec![(PanelPath::root(), self)];
        while let Some((path, plot)) = stack.pop() {
            crate::operation::check()?;
            plot.visit_children_rev(|local, child| {
                reserve_growth(&mut stack, 1, "plot component traversal")?;
                stack.push((path.prefixed(&local), child));
                Ok(())
            })?;
            let views = plot.component_views();
            if !views.is_empty() {
                reserve_growth(&mut scopes, 1, "plot component scopes")?;
                scopes.push((path, views));
            }
        }
        Ok(scopes)
    }

    pub(crate) fn component_views(&self) -> PlotComponents<'_> {
        PlotComponents {
            payload: &self.payload,
        }
    }

    pub(crate) fn element_components_spec(&self) -> &[PlotElementComponent] {
        &self.payload.element_components
    }

    pub(crate) fn component_source(
        &self,
        entry: ComponentOrder,
    ) -> Option<&crate::canvas::element_panel::ElementPanelSource> {
        match entry {
            ComponentOrder::Element(index) => {
                Some(&self.element_components_spec().get(index)?.source)
            }
            ComponentOrder::Placement(index) => self
                .floating_components_spec()
                .get(index)?
                .placement
                .local_source(),
            _ => None,
        }
    }

    pub(crate) fn element_component(
        &self,
        root: &crate::data::InstanceId,
    ) -> Option<(usize, &crate::canvas::element_panel::ElementPanelSource)> {
        let &order = self.payload.element_component_orders.get(root)?;
        let source = self.component_source(*self.component_order_spec().get(order)?)?;
        (&source.root().id == root).then_some((order, source))
    }

    pub(crate) fn scientific_component(
        &self,
        root: &crate::data::InstanceId,
    ) -> Option<(usize, &Self)> {
        let (order, float) = self.floating_component(root)?;
        Some((order, float.scientific_host()?))
    }

    pub(crate) fn floating_component(
        &self,
        root: &crate::data::InstanceId,
    ) -> Option<(usize, &crate::composition::Placement)> {
        let &order = self.payload.element_component_orders.get(root)?;
        let float = self.component_placement(order)?;
        (float.component_birth()? == root).then_some((order, float))
    }

    pub(crate) fn component_placement(
        &self,
        order: usize,
    ) -> Option<&crate::composition::Placement> {
        let ComponentOrder::Placement(index) = *self.component_order_spec().get(order)? else {
            return None;
        };
        Some(&self.floating_components_spec().get(index)?.placement)
    }

    pub(crate) fn floating_components_spec(&self) -> &[PlotFloat] {
        &self.payload.floating_components
    }

    pub(crate) fn fixed_components_spec(&self) -> &[PlotFixedComponent] {
        &self.payload.fixed_components
    }

    pub(crate) fn text_components_spec(&self) -> &[PlotTextComponent] {
        &self.payload.text_components
    }

    pub(crate) fn guide_components_spec(&self) -> &[PlotGuideComponent] {
        &self.payload.guide_components
    }

    pub(crate) fn component_order_spec(&self) -> &[ComponentOrder] {
        &self.payload.component_order
    }

    pub(crate) fn component_target(&self, entry: ComponentOrder) -> Option<&PanelTarget> {
        match entry {
            ComponentOrder::Element(index) => {
                self.payload.element_components[index].target.as_ref()
            }
            ComponentOrder::Table(index) => self.payload.table_components[index].target.as_ref(),
            ComponentOrder::Fixed(index) => self.payload.fixed_components[index].target.as_ref(),
            ComponentOrder::Text(index) => self.payload.text_components[index].target.as_ref(),
            ComponentOrder::Guide(index) => self.payload.guide_components[index].target.as_ref(),
            ComponentOrder::Placement(index) => {
                self.payload.floating_components[index].target.as_ref()
            }
            ComponentOrder::GridLines(index) => self.grid_target(index),
        }
    }

    pub(crate) fn component_at_panel(
        &self,
        entry: ComponentOrder,
        panel: &crate::layout::PanelPath,
        declaring: &crate::layout::PanelPath,
    ) -> bool {
        if panel == declaring {
            return true;
        }
        let Some([crate::layout::PanelStep::Facet(cell)]) =
            panel.steps().strip_prefix(declaring.steps())
        else {
            return false;
        };
        self.component_target(entry)
            .is_some_and(|target| target.matches_plot_panel(Some(cell)))
    }

    pub(crate) fn selected_rails<'a>(
        &'a self,
        cell: Option<&'a crate::layout::FacetCell>,
    ) -> impl Iterator<Item = (usize, ComponentOrder)> + 'a {
        ComponentOrder::rails(self.component_order_spec())
            .enumerate()
            .filter(move |(_, entry)| {
                self.component_target(*entry)
                    .is_none_or(|target| target.matches_plot_panel(cell))
            })
    }

    pub(crate) fn selected_rulers<'a>(
        &'a self,
        cell: Option<&'a crate::layout::FacetCell>,
    ) -> impl Iterator<Item = &'a crate::coordinates::AxisSource> {
        self.selected_rails(cell).filter_map(|(_, entry)| {
            let ComponentOrder::Guide(index) = entry else {
                return None;
            };
            self.guide_components_spec()[index]
                .source
                .axis()
                .filter(|axis| axis.is_borrowed())
        })
    }

    pub(crate) fn borrowed_rulers(&self) -> impl Iterator<Item = &crate::coordinates::AxisSource> {
        self.guide_components_spec()
            .iter()
            .filter_map(|component| component.source.axis())
            .filter(|axis| axis.is_borrowed())
    }

    pub(crate) fn has_axis_rails(&self) -> bool {
        self.payload
            .table_components
            .iter()
            .any(|table| table.source.get_column_alignment().is_some())
            || self
                .guide_components_spec()
                .iter()
                .any(|component| component.source.axis().is_some_and(|axis| axis.visible))
    }

    pub(crate) fn has_rail_components(&self) -> bool {
        !self.payload.element_components.is_empty()
            || !self.payload.fixed_components.is_empty()
            || !self.payload.table_components.is_empty()
            || !self.payload.text_components.is_empty()
            || !self.payload.guide_components.is_empty()
    }

    pub(crate) fn grid_lines_spec(&self) -> &[crate::coordinates::GridLines] {
        self.payload
            .grid_lines
            .as_deref()
            .map_or(&[], |grid| &grid.declarations)
    }

    pub(crate) fn grid_target(&self, index: usize) -> Option<&PanelTarget> {
        self.payload.grid_lines.as_deref()?.targets[index].as_ref()
    }

    pub(crate) fn grid_line_input(&self, index: usize) -> Option<&crate::coordinates::GridInput> {
        let inputs = &self.payload.grid_lines.as_deref()?.inputs;
        let slot = inputs
            .binary_search_by_key(&index, |(entry_index, _)| *entry_index)
            .ok()?;
        Some(&inputs[slot].1)
    }

    pub(crate) fn input_ref(&self) -> &PlotInput {
        &self.payload.input
    }

    pub(crate) fn ecdf_tail_spec(&self) -> crate::Result<crate::spec::EcdfTail> {
        let payload = &self.payload;
        if payload.ecdf_tail.is_some() && payload.ecdf_complementary.is_some() {
            return Err(crate::Error::Data(
                "ecdf: complementary and tail are mutually exclusive tail declarations; specify one"
                    .into(),
            ));
        }
        Ok(self.ecdf_tail_readback())
    }

    pub(crate) fn ecdf_tail_readback(&self) -> crate::spec::EcdfTail {
        self.payload
            .ecdf_tail
            .unwrap_or(if self.payload.ecdf_complementary == Some(true) {
                crate::spec::EcdfTail::Above
            } else {
                crate::spec::EcdfTail::AtOrBelow
            })
    }

    pub(crate) fn ecdf_stat_spec(&self) -> crate::spec::EcdfStat {
        self.payload.ecdf_stat
    }

    pub(crate) fn summary_line_spec(&self) -> &crate::stats::grouped::SummarySpec {
        &self.payload.summary_line_spec
    }
}

/// Unique primary point-mark role directly owned by single-point scientific families.
///
/// `Dumbbell` returns `None` because it owns two distinct endpoint roles (`Left` and `Right`).
pub(crate) const fn primary_single_point_role(
    kind: PlotKind,
    raw_overlay: RawOverlay,
) -> Option<crate::elements::ElementRole> {
    use crate::elements::ElementRole as R;
    match kind {
        PlotKind::Scatter
        | PlotKind::Strip
        | PlotKind::Dotplot
        | PlotKind::Errorbar
        | PlotKind::Qq
        | PlotKind::PointInterval
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::SummaryLine
        | PlotKind::Trajectory
        | PlotKind::LinePath
        | PlotKind::Interaction
        | PlotKind::Coefficient
        | PlotKind::Forest
        | PlotKind::Regression
        | PlotKind::Marginal
        | PlotKind::Matrix
        | PlotKind::Beeswarm => Some(R::Point),
        PlotKind::Boxplot => match raw_overlay {
            RawOverlay::Hidden => Some(R::Outlier),
            RawOverlay::Points | RawOverlay::Jittered => Some(R::RawPoint),
        },
        PlotKind::Boxenplot => Some(R::Outlier),
        PlotKind::Violin => Some(R::RawPoint),
        PlotKind::Raincloud => Some(R::StripPoint),
        PlotKind::Stem => Some(R::StemHead),
        PlotKind::Dumbbell
        | PlotKind::Histogram
        | PlotKind::Density
        | PlotKind::Ecdf
        | PlotKind::Rugplot
        | PlotKind::Eventplot
        | PlotKind::Timeline
        | PlotKind::DataEllipse
        | PlotKind::CovarianceEllipse
        | PlotKind::Ohlc
        | PlotKind::Stairs
        | PlotKind::Heatmap
        | PlotKind::CalendarHeatmap
        | PlotKind::ConfusionMatrix
        | PlotKind::Bar
        | PlotKind::HorizontalBar
        | PlotKind::StackedBar
        | PlotKind::Stackplot
        | PlotKind::Horizon
        | PlotKind::Area
        | PlotKind::Ribbon
        | PlotKind::FillBetween
        | PlotKind::StackedHorizontalBar
        | PlotKind::Waffle
        | PlotKind::Waterfall
        | PlotKind::Euler
        | PlotKind::Upset
        | PlotKind::StageFunnel
        | PlotKind::Ridgeline
        | PlotKind::Drawing
        | PlotKind::Indicator
        | PlotKind::PartialDependence
        | PlotKind::Table => None,
    }
}

fn resolve_anchor_slot(
    desc: &PlotDescription,
    anchor: &crate::elements::LayerAnchor,
) -> crate::Result<crate::elements::LayerSlot> {
    match anchor {
        crate::elements::LayerAnchor::Slot(slot) => Ok(*slot),
        crate::elements::LayerAnchor::Ref(reference) => {
            if *reference.root_id() != desc.identity {
                return Err(crate::Error::Data(
                    "order anchor ElementRef does not belong to this plot".into(),
                ));
            }
            reference.scientific_slot()
        }
    }
}
