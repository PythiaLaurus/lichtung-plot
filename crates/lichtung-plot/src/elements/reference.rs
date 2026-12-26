//! Actual declaration addresses, independent of rendering order.

use super::ops::local::LocalIndex;
use crate::{
    builder::PlotDescription,
    coordinates::AxisRef,
    data::{self, DataRoleInfo, DataSelector, DataValue, GroupKey, InstanceId},
    elements::{
        ElementAttachment, ElementProperties, ElementRole, ElementSelection, ElementSide, MemberKey,
    },
    layout::PanelPath,
    Result,
};
use std::sync::OnceLock;

/// The owning layer slot of an authored scientific declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LayerSlot {
    /// The plot's original scientific declaration.
    Primary,
    /// An independently attached layer, by its actual zero-based slot.
    Added(usize),
}

/// Attachment `owner_identity` chain from outermost nested `Canvas` container down
/// to the immediate parent container of a placed plot. Empty (`None`) for standalone
/// plots and direct top-level `Canvas` placements.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct AncestorChain(Option<std::sync::Arc<[InstanceId]>>);

impl AncestorChain {
    pub(crate) const EMPTY: Self = Self(None);

    pub(crate) fn from_slice(ids: &[InstanceId]) -> Self {
        if ids.is_empty() {
            Self(None)
        } else {
            Self(Some(std::sync::Arc::from(ids)))
        }
    }

    pub(crate) fn as_slice(&self) -> &[InstanceId] {
        self.0.as_deref().unwrap_or(&[])
    }

    pub(crate) fn concat(&self, suffix: &Self) -> Self {
        let (left, right) = (self.as_slice(), suffix.as_slice());
        if left.is_empty() {
            return suffix.clone();
        }
        if right.is_empty() {
            return self.clone();
        }
        let mut ids = Vec::with_capacity(left.len() + right.len());
        ids.extend_from_slice(left);
        ids.extend_from_slice(right);
        Self::from_slice(&ids)
    }
}

/// Actual mounted occurrence identity shared by element access, transactions,
/// picking, scientific results, and frozen drawn captures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OccurrenceIdentity {
    pub(crate) root: InstanceId,
    pub(crate) ancestors: AncestorChain,
    pub(crate) placement: InstanceId,
    pub(crate) declaring_panel: PanelPath,
}

impl OccurrenceIdentity {
    pub(crate) fn root_plot(desc: &PlotDescription) -> Self {
        Self {
            root: desc.identity.clone(),
            ancestors: AncestorChain::EMPTY,
            placement: desc.identity.clone(),
            declaring_panel: PanelPath::root(),
        }
    }

    pub(crate) fn matrix_cell(
        &self,
        grid: &crate::data::VariableValues,
        (y, x): (usize, usize),
        mount: &InstanceId,
    ) -> Result<Self> {
        let [a, b] = [x, y].map(|i| grid.variables()[i].key.clone());
        self.child(self.declaring_panel.clone().matrix(a, b), mount)
    }

    pub(crate) fn marginal_strip(
        &self,
        panel: &crate::plots::marginal::StripPanel,
    ) -> Result<Self> {
        self.child(
            self.declaring_panel
                .clone()
                .marginal(panel.binding.strip.region()),
            &panel.identity,
        )
    }

    pub(crate) fn upset_attribute(
        &self,
        panel: &crate::plots::upset::mount::UpsetAttributePanel,
    ) -> Result<Self> {
        self.child(
            self.declaring_panel
                .clone()
                .upset_attribute(panel.binding.index),
            &panel.identity,
        )
    }

    pub(crate) fn inset_child(&self, slot: usize, mount: &InstanceId) -> Result<Self> {
        self.child(self.declaring_panel.clone().inset(slot), mount)
    }

    /// A facet hosting an inset is an actual parent in the mount chain.
    pub(crate) fn facet_parent(
        &self,
        cell: &crate::layout::FacetCell,
        plot: &PlotDescription,
    ) -> Result<Self> {
        self.child(
            self.declaring_panel.clone().facet(cell.clone()),
            plot.facet_birth(),
        )
    }

    pub(crate) fn child(&self, declaring_panel: PanelPath, mount: &InstanceId) -> Result<Self> {
        let ancestors = if self.declaring_panel.is_root() {
            self.ancestors.clone()
        } else {
            let mut ids = Vec::new();
            let additional = self
                .ancestors
                .as_slice()
                .len()
                .checked_add(1)
                .ok_or_else(|| {
                    crate::Error::Render("inset ancestor chain length overflowed".into())
                })?;
            crate::data::source::reserve_source(&mut ids, additional)?;
            ids.extend_from_slice(self.ancestors.as_slice());
            ids.push(self.placement.clone());
            AncestorChain::from_slice(&ids)
        };
        Ok(Self {
            root: self.root.clone(),
            ancestors,
            placement: mount.clone(),
            declaring_panel,
        })
    }
}

/// Only scientific declarations participate in Plot layer order.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ElementMount {
    Scientific(LayerSlot),
    Panel,
    /// Birth of the installed root, shared by all descendants of this component.
    Component(InstanceId),
}

/// A direct Canvas declaration and a floating Plot declaration each own
/// one scientific tree. Only the latter has a component address.
#[derive(Clone)]
pub(crate) struct PanelRoot {
    element: bool,
    component_birth: Option<InstanceId>,
    readback: OnceLock<std::sync::Arc<PanelReadback>>,
}

impl PanelRoot {
    pub(crate) const fn new(element: bool) -> Self {
        Self {
            element,
            component_birth: None,
            readback: OnceLock::new(),
        }
    }

    pub(crate) fn invalidate(&mut self) {
        self.readback.take();
    }

    pub(super) fn readback(&self) -> &PanelReadback {
        self.readback.get_or_init(Default::default)
    }
}

impl std::fmt::Debug for PanelRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.element { "Element" } else { "Layer" })
    }
}

/// Derived from the current payload, never the enclosing occurrence.
/// Index entries contain only births and ordinals. Closed environments
/// share bindings without retaining any siblings or their callbacks.
#[derive(Default)]
pub(super) struct PanelReadback {
    pub(super) index: LocalIndex,
    domains: OnceLock<LayerDomains>,
    pub(super) bindings: OnceLock<std::sync::Arc<super::AuthoredLayer>>,
    pub(super) unique_point: OnceLock<bool>,
    pub(super) unique_line: OnceLock<bool>,
}

#[derive(Debug)]
struct LayerDomains {
    rows: super::ops::record::Domain,
    line: Option<std::sync::Arc<data::group_key::LineGroupDomain>>,
}

impl PlotDescription {
    pub(crate) fn set_placement_mount(&mut self, component: bool) -> Result<()> {
        let mut root = PanelRoot::new(self.has_element_root());
        if component {
            let entry = self.added_layers_spec().first();
            let birth = if root.element {
                entry.and_then(|entry| match &entry.content {
                    crate::builder::AddedLayerContent::Authored(layer) => {
                        layer.elements.first().map(|el| &el.id)
                    }
                    crate::builder::AddedLayerContent::Scientific(sci) => sci
                        .source
                        .payload
                        .primary_child_ids
                        .get(ElementRole::DataLabel, None, 0),
                })
            } else {
                entry.map(crate::builder::AddedLayerEntry::id)
            }
            .ok_or_else(|| crate::Error::Data("missing scientific component root".into()))?;
            root.component_birth = Some(birth.clone());
        }
        self.panel_root = Some(root);
        Ok(())
    }

    pub(crate) fn layer_mount(&self, slot: LayerSlot) -> ElementMount {
        match &self.panel_root {
            None => ElementMount::Scientific(slot),
            Some(root) => root
                .component_birth
                .as_ref()
                .map_or(ElementMount::Panel, |id| {
                    ElementMount::Component(id.clone())
                }),
        }
    }

    pub(crate) fn has_element_root(&self) -> bool {
        self.panel_root.as_ref().is_some_and(|root| root.element)
    }

    pub(crate) fn component_birth(&self) -> Option<&InstanceId> {
        self.panel_root.as_ref()?.component_birth.as_ref()
    }
}

impl From<LayerSlot> for ElementMount {
    fn from(slot: LayerSlot) -> Self {
        Self::Scientific(slot)
    }
}

impl ElementMount {
    pub(crate) const fn layer_slot(&self) -> Option<LayerSlot> {
        match self {
            Self::Scientific(slot) => Some(*slot),
            Self::Panel | Self::Component(_) => None,
        }
    }
}

/// Borrowed occurrence shared by declaration queries and same-pass capture.
#[derive(Clone, Copy)]
pub(crate) struct ElementScope<'a> {
    pub(crate) root: &'a InstanceId,
    pub(crate) ancestors: &'a AncestorChain,
    pub(crate) placement: &'a InstanceId,
    pub(crate) declaring_panel: &'a PanelPath,
    pub(crate) active_panel: &'a PanelPath,
}

impl<'a> ElementScope<'a> {
    pub(crate) fn standalone(layer: &'a super::AuthoredLayer, panel: &'a PanelPath) -> Self {
        Self {
            root: &layer.id,
            placement: &layer.id,
            ancestors: &AncestorChain::EMPTY,
            declaring_panel: panel,
            active_panel: panel,
        }
    }

    pub(crate) fn element(
        self,
        mount: ElementMount,
        parent: Option<&InstanceId>,
        el: &super::Element,
    ) -> ElementRef {
        self.declaration(mount, parent, &el.id, el.role(), None, None)
    }

    pub(crate) fn authored_element(
        self,
        desc: &PlotDescription,
        mount: ElementMount,
        layer: &super::AuthoredLayer,
        parent: &InstanceId,
        element: &super::Element,
    ) -> ElementRef {
        let parent = (!desc.has_element_root() || parent != &layer.id).then_some(parent);
        self.element(mount, parent, element)
            .with_domain_revision(Some(layer.id.clone()))
            .with_authored_leaf(desc, layer, element)
    }

    pub(crate) fn declaration(
        self,
        mount: ElementMount,
        parent: Option<&InstanceId>,
        instance: &InstanceId,
        role: ElementRole,
        side: Option<ElementSide>,
        domain_revision: Option<InstanceId>,
    ) -> ElementRef {
        ElementRef {
            root: self.root.clone(),
            ancestors: self.ancestors.clone(),
            placement: self.placement.clone(),
            parent: parent.cloned(),
            instance: instance.clone(),
            mount,
            role,
            side,
            axis: None,
            panel: self.active_panel.clone(),
            declaring_panel: self.declaring_panel.clone(),
            selection: None,
            domain_revision,
            row_delegate: super::ops::record::Domain::Other,
            line_domain: None,
        }
    }
}

/// An opaque reference to one actual declaration (or member selection) in its owning panel.
#[derive(Debug, Clone)]
pub struct ElementRef {
    root: InstanceId,
    ancestors: AncestorChain,
    placement: InstanceId,
    parent: Option<InstanceId>,
    instance: InstanceId,
    mount: ElementMount,
    role: ElementRole,
    side: Option<ElementSide>,
    axis: Option<AxisRef>,
    panel: PanelPath,
    declaring_panel: PanelPath,
    selection: Option<Box<ElementSelection>>,
    domain_revision: Option<InstanceId>,
    // Layer row shorthand can lose its record source without losing the layer.
    row_delegate: super::ops::record::Domain,
    // Stable group values may survive row revisions, but cannot cross
    // different original fields even when their raw values coincide.
    line_domain: Option<std::sync::Arc<data::group_key::LineGroupDomain>>,
}

impl PartialEq for ElementRef {
    fn eq(&self, other: &Self) -> bool {
        self.same_declaration(other)
            && self.panel == other.panel
            && self.selection == other.selection
            && self.domain_revision == other.domain_revision
            && self.matches_row_delegate(other)
            && self.matches_group_domain(other)
    }
}

impl Eq for ElementRef {}

impl std::hash::Hash for ElementRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.root.hash(state);
        self.ancestors.hash(state);
        self.placement.hash(state);
        self.parent.hash(state);
        self.instance.hash(state);
        self.mount.hash(state);
        self.role.hash(state);
        self.side.hash(state);
        self.axis.hash(state);
        self.panel.hash(state);
        self.declaring_panel.hash(state);
        self.selection.hash(state);
        self.domain_revision.hash(state);
        if self.is_row() {
            self.row_delegate.hash(state);
        }
        if matches!(self.selection(), Some(ElementSelection::Group(_))) {
            self.line_domain.hash(state);
        }
    }
}

impl ElementRef {
    pub(crate) fn layer(
        root: &InstanceId,
        ancestors: &AncestorChain,
        placement: &InstanceId,
        instance: &InstanceId,
        mount: impl Into<ElementMount>,
        panel: &PanelPath,
        declaring_panel: &PanelPath,
    ) -> Self {
        ElementScope {
            root,
            ancestors,
            placement,
            declaring_panel,
            active_panel: panel,
        }
        .declaration(mount.into(), None, instance, ElementRole::Layer, None, None)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "constructs an immutable birth-identity child ElementRef in one step"
    )]
    pub(crate) fn child(
        root: &InstanceId,
        ancestors: &AncestorChain,
        placement: &InstanceId,
        parent: &InstanceId,
        instance: &InstanceId,
        mount: impl Into<ElementMount>,
        role: ElementRole,
        side: Option<ElementSide>,
        panel: &PanelPath,
        declaring_panel: &PanelPath,
        domain_revision: Option<InstanceId>,
    ) -> Self {
        ElementScope {
            root,
            ancestors,
            placement,
            declaring_panel,
            active_panel: panel,
        }
        .declaration(
            mount.into(),
            Some(parent),
            instance,
            role,
            side,
            domain_revision,
        )
    }

    /// Direct Element panels expose the mark, not its training layer.
    pub(crate) fn with_direct_mount(mut self, direct: bool) -> Self {
        if direct {
            self.parent = None;
        }
        self
    }

    pub(crate) fn with_axis(mut self, axis: Option<AxisRef>) -> Self {
        self.axis = axis;
        self
    }

    pub(crate) fn with_line_domain(
        mut self,
        domain: Option<std::sync::Arc<data::group_key::LineGroupDomain>>,
    ) -> Self {
        self.line_domain = domain;
        self
    }

    pub(crate) fn with_authored_layer(
        mut self,
        desc: &PlotDescription,
        layer: Option<&super::scene::AuthoredLayer>,
    ) -> Self {
        let Some(layer) = layer else { return self };
        if let Some(root) = &desc.panel_root {
            // The shorthand domain belongs to the installed Layer, not
            // the particular Plot occurrence asking for a child's owner.
            let domains = root.readback().domains.get_or_init(|| {
                let owner = self.clone().authored_domains(desc, layer);
                LayerDomains {
                    rows: owner.row_delegate,
                    line: owner.line_domain,
                }
            });
            self.row_delegate.clone_from(&domains.rows);
            self.line_domain.clone_from(&domains.line);
            return self;
        }
        self.authored_domains(desc, layer)
    }

    fn authored_domains(mut self, desc: &PlotDescription, layer: &super::AuthoredLayer) -> Self {
        self.row_delegate = super::ops::record::domain(layer);
        if super::ops::polyline::shared(layer) && super::ops::polyline::column(layer).is_some() {
            return self.with_line_domain(super::ops::polyline::domain(layer));
        }
        self.with_label_domain(desc, super::ops::path_text::label(layer))
    }

    pub(crate) fn with_authored_leaf(
        self,
        desc: &PlotDescription,
        layer: &super::scene::AuthoredLayer,
        el: &super::Element,
    ) -> Self {
        if super::ops::path_text::repeated(el) {
            return self.with_label_domain(desc, Some(el));
        }
        if super::ops::polyline::leaf(el) || layer.group.is_none() || layer.hue.is_none() {
            return self.with_line_domain(super::ops::polyline::domain(layer));
        }
        self
    }

    fn with_label_domain(mut self, desc: &PlotDescription, label: Option<&super::Element>) -> Self {
        if let Some(label) = label {
            self.line_domain =
                super::ops::path_text::label_domain(desc, label).map(|mut domain| {
                    std::sync::Arc::make_mut(&mut domain).label = Some(label.id.clone());
                    domain
                });
        }
        self
    }

    pub(crate) fn line_group_domain(&self) -> Option<&data::group_key::LineGroupDomain> {
        self.line_domain.as_deref()
    }

    pub(crate) fn is_repeated_label(&self) -> bool {
        self.line_group_domain()
            .is_some_and(|domain| domain.label.is_some())
    }

    pub(crate) fn is_line_group(&self) -> bool {
        matches!(self.role(), ElementRole::Layer | ElementRole::Line)
            && self.line_group_domain().is_some()
            && matches!(self.selection(), Some(ElementSelection::Group(_)))
    }

    pub(crate) fn is_row(&self) -> bool {
        matches!(
            self.selection(),
            Some(ElementSelection::RowId(_) | ElementSelection::RowSlot(_))
        )
    }

    pub(crate) fn check_record_domain(&self) -> Result<()> {
        if self.is_row() && self.row_delegate == super::ops::record::Domain::Ambiguous {
            return Err(crate::Error::Data(
                "ambiguous layer record domains; select the actual leaf".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn matches_row_delegate(&self, current: &Self) -> bool {
        !self.is_row() || self.row_delegate == current.row_delegate
    }

    /// Only after resolving the original address. Keep its selection,
    /// never its placement or domain tokens.
    pub(crate) fn with_carrier_selection(mut self, original: &Self) -> Self {
        self.selection.clone_from(&original.selection);
        self
    }

    pub(crate) fn matches_group_domain(&self, current: &Self) -> bool {
        !matches!(self.selection(), Some(ElementSelection::Group(_)))
            || self.line_domain == current.line_domain
    }

    pub(crate) fn with_domain_revision(mut self, rev: Option<InstanceId>) -> Self {
        self.domain_revision = rev;
        self
    }

    pub(crate) fn root_id(&self) -> &InstanceId {
        &self.root
    }

    pub(crate) fn ancestors(&self) -> &AncestorChain {
        &self.ancestors
    }

    pub(crate) fn placement_id(&self) -> &InstanceId {
        &self.placement
    }

    pub(crate) fn parent_id(&self) -> Option<&InstanceId> {
        self.parent.as_ref()
    }

    pub(crate) fn instance(&self) -> &InstanceId {
        &self.instance
    }

    pub(crate) fn declaring_panel(&self) -> &PanelPath {
        &self.declaring_panel
    }

    pub(crate) fn domain_revision(&self) -> Option<&InstanceId> {
        self.domain_revision.as_ref()
    }

    /// True if this ref shares the same owning declaration identity (ignoring selection, panel occurrence, and domain revision).
    pub(crate) fn same_declaration(&self, other: &Self) -> bool {
        self.root == other.root
            && self.ancestors == other.ancestors
            && self.placement == other.placement
            && self.parent == other.parent
            && self.instance == other.instance
            && self.mount == other.mount
            && self.role == other.role
            && self.side == other.side
            && self.axis == other.axis
            && self.declaring_panel == other.declaring_panel
    }

    /// Owning scientific layer slot, absent for layout roots and their descendants.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        self.mount.layer_slot()
    }

    pub(crate) const fn attachment(&self) -> ElementAttachment {
        match self.mount {
            ElementMount::Scientific(_) => ElementAttachment::Scientific,
            ElementMount::Panel => ElementAttachment::Panel,
            ElementMount::Component(_) => ElementAttachment::Component,
        }
    }

    pub(crate) fn component_root(&self) -> Option<&InstanceId> {
        match &self.mount {
            ElementMount::Component(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn scientific_slot(&self) -> Result<LayerSlot> {
        self.layer_slot()
            .ok_or_else(|| super::ops::stale_ref_error(self))
    }

    /// Declared semantic role of this reference.
    #[must_use]
    pub const fn role(&self) -> ElementRole {
        self.role
    }

    /// Scientific side qualifier, if any.
    #[must_use]
    pub const fn side(&self) -> Option<ElementSide> {
        self.side
    }

    /// Coordinate axis qualifier, when distinct per-axis child marks exist (e.g. Errorbar X/Y arms).
    #[must_use]
    pub const fn axis(&self) -> Option<&AxisRef> {
        self.axis.as_ref()
    }

    /// The selected actual panel.
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Sub-declaration member selection attached to this reference, if any (`02`).
    #[must_use]
    pub fn selection(&self) -> Option<&ElementSelection> {
        self.selection.as_deref()
    }

    /// True when narrowed to one local panel occurrence of a shared declaration.
    #[must_use]
    pub fn is_occurrence_restricted(&self) -> bool {
        self.panel != self.declaring_panel
    }

    pub(crate) fn local_occurrence(&self) -> Option<PanelPath> {
        self.is_occurrence_restricted()
            .then(|| self.panel.local_to(&self.declaring_panel))
    }

    /// Re-base a verified declaration reference onto its actual Canvas mount.
    pub(crate) fn with_mounted_identity(
        mut self,
        root: &InstanceId,
        mount_ancestors: &AncestorChain,
        prefix: &PanelPath,
    ) -> Self {
        self.root = root.clone();
        self.ancestors = mount_ancestors.concat(&self.ancestors);
        self.panel = prefix.prefixed(&self.panel);
        self.declaring_panel = prefix.prefixed(&self.declaring_panel);
        self
    }

    /// Narrow this reference to one stable original `SourceRows` identity (`02`).
    #[must_use]
    pub fn row_id(&self, id: usize) -> Self {
        let mut next = self.clone();
        next.selection = Some(Box::new(ElementSelection::RowId(id)));
        next
    }

    /// Narrow this reference to one zero-based positional observation slot (`02`).
    ///
    /// Bound to the observation-domain revision captured when this reference was queried.
    #[must_use]
    pub fn row_slot(&self, slot: usize) -> Self {
        let mut next = self.clone();
        next.selection = Some(Box::new(ElementSelection::RowSlot(slot)));
        next
    }

    /// Narrow this reference to one original scientific group key (`02`).
    #[must_use]
    pub fn group(&self, key: impl Into<GroupKey>) -> Self {
        let mut next = self.clone();
        next.selection = Some(Box::new(ElementSelection::Group(key.into())));
        next
    }

    /// Narrow this reference to one typed scientific member key (`02`).
    #[must_use]
    pub fn member(&self, key: MemberKey) -> Self {
        let mut next = self.clone();
        next.selection = Some(Box::new(ElementSelection::Member(key)));
        next
    }

    /// The underlying declaration without local panel occurrence or member selection restriction.
    #[must_use]
    pub fn declaration(&self) -> Self {
        let mut reference = self.clone();
        reference.panel.clone_from(&reference.declaring_panel);
        reference.selection = None;
        reference
    }
}

/// An owning snapshot of one actual native scientific layer.
#[derive(Clone)]
pub struct Layer {
    pub(crate) declaration: LayerDeclaration,
    pub(crate) reference: ElementRef,
}

/// An independent point layer closes over its own edits, not over its host.
#[derive(Clone)]
pub(crate) struct PointLayerSnapshot<T> {
    pub(crate) layer: T,
    overrides: Vec<(super::model::OverrideKey, super::model::LocalEditRecord)>,
}

impl<T: crate::layers::SupplementalLayer> PointLayerSnapshot<T> {
    pub(crate) fn capture(mut layer: T, source: &PlotDescription) -> Result<Self> {
        let id = layer.identity_mut();
        let overrides = crate::data::source::collect_source(
            source
                .payload
                .element_overrides
                .iter()
                .filter(|(key, _)| &key.instance == id)
                .map(|(key, record)| Ok((key.clone(), record.clone()))),
        )?;
        Ok(Self { layer, overrides })
    }

    pub(crate) fn shared(&self) -> Option<&super::model::LocalEditRecord> {
        self.overrides
            .iter()
            .find(|(key, _)| key.occurrence.is_none() && key.selection.is_none())
            .map(|(_, rec)| rec)
    }

    pub(crate) fn attach(mut self, host: &mut PlotDescription) -> Result<T> {
        self.layer.check_route(host)?;
        let id = self.layer.identity_mut();
        *id = InstanceId::new();
        let map = &mut host.payload_mut().element_overrides;
        for (mut key, record) in self.overrides {
            key.instance = id.clone();
            map.insert(key, record);
        }
        Ok(self.layer)
    }
}

#[derive(Clone)]
pub(crate) enum LayerDeclaration {
    // An attached primary snapshot can have a name independent of the source Plot.
    Primary(
        PlotDescription,
        Option<String>,
        Option<crate::layout::FacetCell>,
    ),
    Points(PointLayerSnapshot<super::PointLayer>),
    BarPoints(PointLayerSnapshot<super::BarPointLayer>),
    Authored(Box<super::AuthoredLayer>),
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Layer")
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}

impl super::AuthoredLayer {
    pub(crate) fn local_owner(&self) -> ElementRef {
        let panel = PanelPath::root();
        ElementRef::layer(
            &self.id,
            &AncestorChain::EMPTY,
            &self.id,
            &self.id,
            LayerSlot::Added(0),
            &panel,
            &panel,
        )
    }
}

impl Layer {
    #[allow(
        dead_code,
        reason = "used by Step 7 element access and Step 8 overlays"
    )]
    pub(crate) fn is_authored(&self) -> bool {
        matches!(self.declaration, LayerDeclaration::Authored(_))
    }

    /// One authored geometry declaration with an independent original record domain.
    pub fn geometry(shapes: super::Geometry2D) -> Result<Self> {
        let layer = Self::new([super::Element::from(shapes)]);
        if let LayerDeclaration::Authored(data) = &layer.declaration {
            data.validate_alignment()?;
        }
        Ok(layer)
    }

    /// Construct a standalone authored scientific layer holding ordered [`super::Element`] items (`01`).
    #[must_use]
    pub fn new(elements: impl IntoIterator<Item = super::Element>) -> Self {
        let authored = super::AuthoredLayer::new(elements.into_iter().collect());
        let id = authored.id.clone();
        let root = InstanceId::new();
        let panel = PanelPath::root();
        Self {
            declaration: LayerDeclaration::Authored(Box::new(authored)),
            reference: ElementRef::layer(
                &root,
                &AncestorChain::EMPTY,
                &root,
                &id,
                LayerSlot::Added(0),
                &panel,
                &panel,
            ),
        }
    }

    fn authored_mut(&mut self) -> Result<&mut super::AuthoredLayer> {
        match &mut self.declaration {
            LayerDeclaration::Authored(a) => Ok(a),
            _ => Err(crate::Error::Data(
                "layer builder methods require an authored Layer::new(...) instance".into(),
            )),
        }
    }

    /// Replace the ordered element templates of a cloned/authored layer without rebinding data (`01`).
    pub fn set_elements(
        mut self,
        elements: impl IntoIterator<Item = super::Element>,
    ) -> Result<Self> {
        let layer = self.authored_mut()?;
        layer.elements = elements.into_iter().collect();
        if layer.stat.is_some() {
            layer.validate_mappings(false)?;
        }
        Ok(self)
    }

    /// Attach a statistical producer. The element mappings must select its own fields.
    pub fn stat(mut self, stat: impl Into<crate::stats::Stat>) -> Result<Self> {
        let layer = self.authored_mut()?;
        let stat = stat.into();
        if stat.density_spec().is_some_and(|s| s.grid.is_some()) {
            layer.bump_role(crate::data::DataRole::EvaluationGrid);
        }
        layer.stat = Some(stat.bound_to(layer));
        layer.validate_mappings(false)?;
        Ok(self)
    }

    /// Inspect the attached producer without invoking it.
    pub fn get_stat(&self) -> Option<&crate::stats::Stat> {
        if let LayerDeclaration::Authored(layer) = &self.declaration {
            layer.stat.as_ref()
        } else {
            None
        }
    }

    /// Compute the attached producer for this standalone layer's unique group.
    ///
    /// `Stat::count_points`, `Stat::unique_rows` and `Stat::rank` return
    /// the whole table. For per-group producers, several observed groups require
    /// [`Self::stat_result_group`] with an original key.
    pub fn stat_result(&self) -> Result<crate::stats::StatResult> {
        self.stat_result_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Compute the unique group with the supplied interruption policy,
    /// independently of rendering.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::stats::StatResult> {
        self.selected_stat_result(None, options)
    }

    /// Compute one explicitly selected original group of this standalone layer.
    ///
    /// The key matches the complete observed group key, including the ordered
    /// group-then-hue tuple when both roles are bound.
    pub fn stat_result_group(
        &self,
        group: &crate::data::GroupKey,
    ) -> Result<crate::stats::StatResult> {
        self.stat_result_group_with_operation(group, &crate::operation::OperationOptions::default())
    }

    /// Compute one explicitly selected original group with supplied operation options.
    pub fn stat_result_group_with_operation(
        &self,
        group: &crate::data::GroupKey,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::stats::StatResult> {
        self.selected_stat_result(Some(group), options)
    }

    fn selected_stat_result(
        &self,
        group: Option<&crate::data::GroupKey>,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::stats::StatResult> {
        self.get_stat()
            .ok_or_else(|| crate::Error::Data("layer has no statistical producer".into()))?
            .result_for_layer(self, group, options)
    }

    /// Read each authored mark with its original layer bindings and statistical defaults.
    #[must_use]
    pub fn get_elements(&self) -> Option<Vec<super::Element>> {
        let LayerDeclaration::Authored(layer) = &self.declaration else {
            return None;
        };
        let bindings = std::sync::Arc::new(layer.closed_bindings());
        let values = self.data_values();
        Some(
            layer
                .elements
                .iter()
                .cloned()
                .map(|mut element| {
                    let properties = element.properties();
                    element.closed_env =
                        Some(std::sync::Arc::new(super::scene::ClosedElementEnv {
                            data_values: values.clone(),
                            properties,
                            label_collection: None,
                            authored_layer: Some(bindings.clone()),
                            role_override: None,
                            dependency_error: None,
                        }));
                    element
                })
                .collect(),
        )
    }

    /// Visit only locally held templates when tracing binding callback ownership.
    #[doc(hidden)]
    #[must_use]
    pub fn local_templates(&self) -> Option<&[super::Element]> {
        match &self.declaration {
            LayerDeclaration::Authored(a) => Some(&a.elements),
            _ => None,
        }
    }

    /// Upstream color producers, independent of field delegation or ambiguity.
    #[doc(hidden)]
    #[must_use]
    pub fn binding_colors(
        &self,
    ) -> (
        Option<&crate::scales::ColorChannel>,
        Option<&crate::scales::ContinuousColorScale>,
    ) {
        match &self.declaration {
            LayerDeclaration::Primary(desc, ..) => (
                desc.primary_color_spec(),
                desc.continuous_color_scale_spec(),
            ),
            LayerDeclaration::Authored(layer) => (
                layer.point_color.as_ref(),
                layer.continuous_color_scale.as_ref(),
            ),
            _ => (None, None),
        }
    }

    /// Transforms inherited when this layer supplies a direct Canvas panel.
    #[doc(hidden)]
    pub fn panel_projection_ids(
        &self,
    ) -> impl Iterator<Item = &crate::coordinates::ProjectionTransformId> {
        let desc = match &self.declaration {
            LayerDeclaration::Primary(desc, ..) => Some(desc),
            _ => None,
        };
        desc.into_iter().flat_map(|source| {
            source
                .payload
                .axes
                .iter()
                .filter_map(|axis| axis.scale.transform_identity())
                .chain(source.coordinates_spec().transform_identity())
        })
    }

    /// Assign an authored sibling name to this layer.
    pub fn name(mut self, name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(crate::Error::Data(
                "layer name must be nonempty and contain no control characters".into(),
            ));
        }
        self.authored_mut()?.name = Some(name);
        Ok(self)
    }

    /// Inspect the authored name, if set.
    #[must_use]
    pub fn get_name(&self) -> Option<&str> {
        match &self.declaration {
            LayerDeclaration::Authored(a) => a.name.as_deref(),
            LayerDeclaration::Primary(_, name, _) => name.as_deref(),
            _ => None,
        }
    }

    /// Bind horizontal coordinate values (`x`).
    pub fn x(mut self, values: impl Into<crate::data::AxisValues>) -> Result<Self> {
        let vals = values.into();
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), vals.len(), "x")?;
        layer.x = Some(vals);
        layer.bump_role(crate::data::DataRole::X);
        Ok(self)
    }

    /// Bind vertical coordinate values (`y`).
    pub fn y(mut self, values: impl Into<crate::data::AxisValues>) -> Result<Self> {
        let vals = values.into();
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), vals.len(), "y")?;
        layer.y = Some(vals);
        layer.bump_role(crate::data::DataRole::Y);
        Ok(self)
    }

    /// Per-row numeric mass or exact nonnegative frequency.
    /// Use [`crate::data::IntegerValues`] for multiplicities in summaries and
    /// custom statistics. Bin, density and point reductions accept numeric mass only.
    pub fn weights(mut self, values: impl Into<crate::stats::FitWeights>) -> Result<Self> {
        let values = values.into();
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "weights")?;
        layer.weights = Some(values);
        layer.bump_role(crate::data::DataRole::Weights);
        Ok(self)
    }

    /// Bind aligned independent sampling-unit keys for multilevel resampling.
    pub fn sampling_units(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "sampling_units")?;
        layer.sampling_units = Some(values);
        layer.bump_role(crate::data::DataRole::SamplingUnits);
        Ok(self)
    }

    /// Borrow the bound weight column without evaluating any statistic.
    #[must_use]
    pub fn get_weights(&self) -> Option<&crate::stats::FitWeights> {
        match &self.declaration {
            LayerDeclaration::Authored(layer) => layer.weights.as_ref(),
            _ => None,
        }
    }

    /// Interpret the bound weights, if any.
    #[must_use]
    pub fn get_weight_kind(&self) -> Option<crate::stats::WeightKind> {
        self.get_weights()
            .map(crate::stats::FitWeights::sample_kind)
    }

    /// Borrow the aligned sampling-unit key column, if any.
    #[must_use]
    pub fn get_sampling_units(&self) -> Option<&crate::CategoryValues> {
        match &self.declaration {
            LayerDeclaration::Authored(layer) => layer.sampling_units.as_ref(),
            _ => None,
        }
    }

    /// Additional comparison column for unique rows, independent of display style.
    pub fn compare_key(mut self, values: impl Into<crate::data::AxisValues>) -> Result<Self> {
        let layer = self.authored_mut()?;
        let values = values.into();
        check_layer_len(layer.row_count(), values.len(), "compare_key")?;
        layer.compare_key = Some(values);
        layer.bump_role(crate::data::DataRole::CompareKey);
        Ok(self)
    }

    /// Bind categorical hue values.
    pub fn hue(mut self, values: crate::CategoryValues) -> Result<Self> {
        values.validate_discrete_keys("layer hue")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "hue")?;
        layer.hue = Some(values);
        layer.bump_role(crate::data::DataRole::Hue);
        Ok(self)
    }

    /// Bind graphical grouping values.
    pub fn group(mut self, values: crate::CategoryValues) -> Result<Self> {
        values.validate_discrete_keys("layer group")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "group")?;
        layer.group = Some(values);
        layer.bump_role(crate::data::DataRole::Group);
        Ok(self)
    }

    /// Bind aligned unique source-row identities.
    pub fn source_rows(mut self, rows: crate::data::SourceRows) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), rows.len(), "source_rows")?;
        layer.source_rows = Some(rows);
        Ok(self)
    }

    /// Bind paired endpoint columns `(x0, y0, x1, y1)` for segments, curves or brackets.
    pub fn endpoints(
        mut self,
        x0: impl Into<crate::data::AxisValues>,
        y0: impl Into<crate::data::AxisValues>,
        x1: impl Into<crate::data::AxisValues>,
        y1: impl Into<crate::data::AxisValues>,
    ) -> Result<Self> {
        let (x0, y0, x1, y1) = (x0.into(), y0.into(), x1.into(), y1.into());
        let n = x0.len();
        check_layer_len(Some(n), y0.len(), "y0")?;
        check_layer_len(Some(n), x1.len(), "x1")?;
        check_layer_len(Some(n), y1.len(), "y1")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), n, "x0")?;
        layer.x0 = Some(x0);
        layer.y0 = Some(y0);
        layer.x1 = Some(x1);
        layer.y1 = Some(y1);
        layer.bump_role(crate::data::DataRole::X0);
        layer.bump_role(crate::data::DataRole::Y0);
        layer.bump_role(crate::data::DataRole::X1);
        layer.bump_role(crate::data::DataRole::Y1);
        Ok(self)
    }

    /// Bind lower interval/ribbon values.
    pub fn lower(mut self, values: crate::NumericValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "lower")?;
        layer.lower = Some(values);
        layer.bump_role(crate::data::DataRole::Lower);
        Ok(self)
    }

    /// Bind upper interval/ribbon values.
    pub fn upper(mut self, values: crate::NumericValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "upper")?;
        layer.upper = Some(values);
        layer.bump_role(crate::data::DataRole::Upper);
        Ok(self)
    }

    /// Bind crossbar middle values.
    pub fn middle(mut self, values: crate::NumericValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "middle")?;
        layer.middle = Some(values);
        layer.bump_role(crate::data::DataRole::Middle);
        Ok(self)
    }

    /// Atomically bind crossbar `(notch_lower, notch_upper)` values.
    pub fn notches(
        mut self,
        lower: crate::NumericValues,
        upper: crate::NumericValues,
    ) -> Result<Self> {
        let n = lower.len();
        check_layer_len(Some(n), upper.len(), "notch_upper")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), n, "notch_lower")?;
        layer.notch_lower = Some(lower);
        layer.notch_upper = Some(upper);
        layer.bump_role(crate::data::DataRole::NotchLower);
        layer.bump_role(crate::data::DataRole::NotchUpper);
        Ok(self)
    }

    /// Set the explicit full body width (`MarkWidth`) for crossbar elements in this layer.
    pub fn body_width(mut self, width: crate::plots::MarkWidth) -> Result<Self> {
        let layer = self.authored_mut()?;
        layer.body_width = Some(width);
        layer.bump_role(crate::data::DataRole::BodyWidth);
        Ok(self)
    }

    /// Attach a position adjustment (such as `Position::dodge()`) to this layer.
    pub fn position(mut self, position: impl Into<crate::plots::Positions>) -> Result<Self> {
        let layer = self.authored_mut()?;
        layer.position = Some(position.into());
        Ok(self)
    }

    /// Bind per-row text labels.
    pub fn text(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "text")?;
        layer.text = Some(values);
        layer.bump_role(crate::data::DataRole::Text);
        Ok(self)
    }

    /// Bind per-row directed arc columns using unwrapped `stop` angles (`27bk`).
    pub fn arc_stop(
        mut self,
        cx: impl Into<crate::data::AxisValues>,
        cy: impl Into<crate::data::AxisValues>,
        radius: crate::NumericValues,
        start: crate::NumericValues,
        stop: crate::NumericValues,
        unit: super::AngleUnit,
    ) -> Result<Self> {
        let (cx, cy) = (cx.into(), cy.into());
        let n = cx.len();
        check_layer_len(Some(n), cy.len(), "cy")?;
        check_layer_len(Some(n), radius.len(), "radius")?;
        check_layer_len(Some(n), start.len(), "start")?;
        check_layer_len(Some(n), stop.len(), "stop")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), n, "cx")?;
        layer.x = Some(cx);
        layer.y = Some(cy);
        layer.arc_radius = Some(radius);
        layer.arc_start = Some(start);
        layer.arc_end = Some(stop);
        layer.arc_is_sweep = false;
        layer.arc_unit = unit;
        layer.bump_role(crate::data::DataRole::X);
        layer.bump_role(crate::data::DataRole::Y);
        layer.bump_role(crate::data::DataRole::Radius);
        layer.bump_role(crate::data::DataRole::Start);
        layer.bump_role(crate::data::DataRole::Stop);
        Ok(self)
    }

    /// Bind per-row directed arc columns using signed unwrapped `sweep` angles (`27bk`).
    pub fn arc_sweep(
        mut self,
        cx: impl Into<crate::data::AxisValues>,
        cy: impl Into<crate::data::AxisValues>,
        radius: crate::NumericValues,
        start: crate::NumericValues,
        sweep: crate::NumericValues,
        unit: super::AngleUnit,
    ) -> Result<Self> {
        let (cx, cy) = (cx.into(), cy.into());
        let n = cx.len();
        check_layer_len(Some(n), cy.len(), "cy")?;
        check_layer_len(Some(n), radius.len(), "radius")?;
        check_layer_len(Some(n), start.len(), "start")?;
        check_layer_len(Some(n), sweep.len(), "sweep")?;
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), n, "cx")?;
        layer.x = Some(cx);
        layer.y = Some(cy);
        layer.arc_radius = Some(radius);
        layer.arc_start = Some(start);
        layer.arc_end = Some(sweep);
        layer.arc_is_sweep = true;
        layer.arc_unit = unit;
        layer.bump_role(crate::data::DataRole::X);
        layer.bump_role(crate::data::DataRole::Y);
        layer.bump_role(crate::data::DataRole::Radius);
        layer.bump_role(crate::data::DataRole::Start);
        layer.bump_role(crate::data::DataRole::Sweep);
        Ok(self)
    }

    /// Set the visual clipping region for this layer.
    pub fn clip(mut self, clip: crate::coordinates::DataClip) -> Result<Self> {
        let layer = self.authored_mut()?;
        layer.clip = clip;
        layer.coordinate_refs.clip = [None, None];
        layer.coordinate_refs.clip_relations = [None; 2];
        Ok(self)
    }

    /// Set default coordinate transform for this layer.
    pub fn transform(mut self, transform: crate::coordinates::Transform2D) -> Result<Self> {
        self.authored_mut()?.transform = Some(transform);
        Ok(self)
    }

    /// Target a specific horizontal axis.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] (e.g. `AxisRef::X`, `AxisRef::secondary(...)`)
    /// or [`crate::coordinates::AxisSide`] (shorthand for `AxisRef::secondary(side, 0)`).
    pub fn x_axis(mut self, axis: impl Into<crate::coordinates::AxisRef>) -> Result<Self> {
        self.authored_mut()?.x_axis = Some(axis.into());
        Ok(self)
    }

    /// Target a specific vertical axis.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] (e.g. `AxisRef::Y`, `AxisRef::secondary(...)`)
    /// or [`crate::coordinates::AxisSide`] (shorthand for `AxisRef::secondary(side, 0)`).
    pub fn y_axis(mut self, axis: impl Into<crate::coordinates::AxisRef>) -> Result<Self> {
        self.authored_mut()?.y_axis = Some(axis.into());
        Ok(self)
    }

    /// Set layer-level point color channel.
    ///
    /// Accepts [`crate::scales::ColorChannel`], [`crate::Color`] (fixed paint),
    /// `Vec<Color>` (per-row literal paints), [`crate::NumericValues`] (continuous numeric mapping),
    /// or [`crate::CategoryValues`] (categorical mapping).
    pub fn point_color(mut self, channel: impl Into<crate::scales::ColorChannel>) -> Result<Self> {
        let channel = channel.into();
        let layer = self.authored_mut()?;
        match &channel {
            crate::scales::ColorChannel::Fixed(_) => {}
            crate::scales::ColorChannel::Literal(cols) => {
                check_layer_len(layer.row_count(), cols.len(), "point_color")?;
            }
            crate::scales::ColorChannel::Numeric { values, .. } => {
                check_layer_len(layer.row_count(), values.len(), "point_color")?;
            }
            crate::scales::ColorChannel::Categorical(cats) => {
                check_layer_len(layer.row_count(), cats.len(), "point_color")?;
            }
            crate::scales::ColorChannel::Components { values, scale, .. } => {
                if values.len() != scale.arity() {
                    return Err(crate::Error::Data(
                        format!(
                            "point_color components count ({}) does not match scale arity ({})",
                            values.len(),
                            scale.arity()
                        )
                        .into(),
                    ));
                }
                for col in values {
                    check_layer_len(layer.row_count(), col.len(), "point_color")?;
                }
            }
        }
        layer.point_color = Some(channel);
        layer.bump_role(crate::data::DataRole::PointColor);
        Ok(self)
    }

    /// Set layer-level point size scale.
    pub fn point_size(
        mut self,
        values: crate::NumericValues,
        mut scale: crate::scales::SizeScale,
    ) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "point_size")?;
        if scale.get_domain().is_some() && scale.get_domain_unit().is_none() {
            scale.domain_unit = values.get_unit().cloned();
        }
        layer.point_size = Some((values, scale));
        layer.bump_role(crate::data::DataRole::PointSize);
        Ok(self)
    }

    /// Set layer-level line width scale.
    pub fn line_width(
        mut self,
        values: crate::NumericValues,
        mut scale: crate::scales::WidthScale,
    ) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "line_width")?;
        if scale.get_domain().is_some() && scale.get_domain_unit().is_none() {
            scale.domain_unit = values.get_unit().cloned();
        }
        layer.line_width = Some((values, scale));
        layer.bump_role(crate::data::DataRole::LineWidth);
        Ok(self)
    }

    /// Construct an owned [`Layer`] directly from an internal [`super::AuthoredLayer`].
    pub(crate) fn from_authored(layer: super::AuthoredLayer) -> Self {
        Self {
            reference: layer.local_owner(),
            declaration: LayerDeclaration::Authored(Box::new(layer)),
        }
    }

    /// Control whether this layer's data participates in automatic axis range computation.
    pub fn include_in_domain(mut self, include: bool) -> Result<Self> {
        self.authored_mut()?.domain_use = if include {
            super::DomainUse::Include
        } else {
            super::DomainUse::Ignore
        };
        Ok(self)
    }

    /// Toggle layer visibility (`false` hides ink and picking while keeping bindings).
    pub fn visible(mut self, visible: bool) -> Result<Self> {
        self.authored_mut()?.visible = visible;
        Ok(self)
    }

    /// Convert this owning layer declaration into a host-attachable [`crate::builder::AddedLayerContent`]
    /// without flattening native scientific [`LayerDeclaration::Primary`] layers into ad-hoc shapes.
    pub(crate) fn into_added_content(
        self,
        color_offset: usize,
    ) -> Result<crate::builder::AddedLayerContent> {
        match self.declaration {
            LayerDeclaration::Primary(desc, _, view) => {
                let mut sci = crate::builder::ScientificLayer::from_snapshot(desc, color_offset);
                sci.source_view = view;
                Ok(crate::builder::AddedLayerContent::Scientific(Box::new(sci)))
            }
            other => {
                let wrapped = Self {
                    declaration: other,
                    reference: self.reference,
                };
                Ok(crate::builder::AddedLayerContent::Authored(Box::new(
                    wrapped.into_authored()?,
                )))
            }
        }
    }

    pub(crate) fn into_authored(self) -> Result<super::AuthoredLayer> {
        match self.declaration {
            LayerDeclaration::Authored(mut a) => {
                a.validate_panel_placement()?;
                if a.from_read_element {
                    a.name = None;
                    if a.panel_annotation().is_none() {
                        a.facet_target = None;
                    }
                    a.split = None;
                    a.split_col = None;
                    a.refresh_stat();
                }
                Ok(*a)
            }
            LayerDeclaration::Primary(desc, ..) => Err(crate::Error::Data(
                format!(
                    "primary {} layer requires native scientific layer attachment rather than authored-only conversion",
                    desc.kind().name()
                )
                .into(),
            )),
            LayerDeclaration::Points(snapshot) => {
                let pl = snapshot.layer;
                if pl.get_target().is_some() || pl.get_split().is_some() {
                    return Err(crate::Error::Data("a routed PointLayer requires a Line host or frozen drawn element".into()));
                }
                let mut pt = super::Element::point();
                if let Some(col) = pl.color {
                    let c = match pl.alpha {
                        Some(a) => col.with_alpha((col.get_alpha() * a).clamp(0.0, 1.0)),
                        None => col,
                    };
                    pt = pt.fill(crate::style::Paint::solid(c));
                } else if let Some(a) = pl.alpha {
                    pt.opacity = Some(a);
                }
                if let Some(r) = pl.radius {
                    pt.point_radius = Some(f64::from(r));
                }
                let mut layer = super::AuthoredLayer::new(vec![pt]);
                layer.x = Some(pl.x.clone().into());
                layer.y = Some(pl.y.clone().into());
                if pl.bound_labels().is_some() {
                    return Err(crate::Error::Data("a labeled PointLayer requires a Line host or frozen drawn element".into()));
                }
                layer.text = pl.literal_labels().cloned();
                layer.from_read_element = true;
                Ok(layer)
            }
            LayerDeclaration::BarPoints(_) => Err(crate::Error::Data(
                "BarPointLayer depends on its parent bar plot's category slot positions and series dodge geometry and requires an ordinary Bar or HorizontalBar host or a frozen drawn element"
                    .into(),
            )),
        }
    }

    /// The actual declaration address of this owning snapshot.
    pub fn reference(&self) -> &ElementRef {
        &self.reference
    }

    /// The destination of an attached panel annotation, before occurrence filtering.
    pub fn get_annotation_target(&self) -> Option<&super::ViewTarget> {
        if let LayerDeclaration::Authored(layer) = &self.declaration {
            layer.panel_annotation()?;
            layer.facet_target.as_ref()
        } else {
            None
        }
    }

    /// Whole-layer destination declared on a supplemental point layer.
    pub fn get_point_target(&self) -> Option<&super::ViewTarget> {
        match &self.declaration {
            LayerDeclaration::Points(snapshot) => snapshot.layer.get_target(),
            LayerDeclaration::BarPoints(snapshot) => snapshot.layer.get_target(),
            _ => None,
        }
    }

    /// Original independent split fields of a supplemental point layer.
    pub fn get_point_split(&self) -> Option<&crate::layout::FacetBinding> {
        match &self.declaration {
            LayerDeclaration::Points(snapshot) => snapshot.layer.get_split(),
            LayerDeclaration::BarPoints(snapshot) => snapshot.layer.get_split(),
            _ => None,
        }
    }

    /// Original observation-label options on an independent PointLayer.
    pub fn get_point_labels(&self) -> Option<&super::PointLabels> {
        match &self.declaration {
            LayerDeclaration::Points(snapshot) => snapshot.layer.get_point_labels(),
            _ => None,
        }
    }

    /// Inspect the declaring layer's local pairwise bracket policy.
    pub fn get_significance_layout(&self) -> Option<crate::elements::SignificanceLayout> {
        match &self.declaration {
            LayerDeclaration::Primary(description, ..) => description.payload.significance_layout,
            _ => None,
        }
    }

    /// Inspect the actual original significance annotations of this declaring layer.
    pub fn get_significance(&self) -> Option<&[crate::elements::SignificanceAnnotation]> {
        match &self.declaration {
            LayerDeclaration::Primary(description, ..) => {
                let annotations = description.significance_annotations();
                (!annotations.is_empty()).then_some(annotations)
            }
            _ => None,
        }
    }

    /// Inspect the local property directives of this owning layer snapshot (`02`).
    #[must_use]
    pub fn properties(&self) -> ElementProperties {
        super::ops::layer_properties(self)
    }

    pub(crate) fn data_values(&self) -> Vec<DataValue> {
        let owner = self.reference.declaration();
        match &self.declaration {
            LayerDeclaration::Primary(description, ..) => description.primary_layer_data(&owner),
            LayerDeclaration::Points(snapshot) => {
                crate::builder::data_access::point_layer_data(&snapshot.layer, &owner)
            }
            LayerDeclaration::BarPoints(snapshot) => {
                crate::builder::data_access::bar_point_layer_data(&snapshot.layer, &owner)
            }
            LayerDeclaration::Authored(layer) => {
                super::ops::authored_layer_data(layer, &owner, None)
            }
        }
    }

    /// Discover actual original input roles without preparing the plot.
    pub fn data_roles(&self) -> Vec<DataRoleInfo> {
        self.data_values()
            .into_iter()
            .map(|value| value.info().clone())
            .collect()
    }

    /// Read the actual original value of a bound role.
    pub fn values(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        data::select_value(&self.data_values(), selector.into())
    }

    /// Read an actual unique numeric vector.
    pub fn numeric(&self, selector: impl Into<DataSelector>) -> Result<crate::NumericValues> {
        self.values(selector)?.numeric()
    }

    /// Read an exact integer vector.
    pub fn integer(&self, selector: impl Into<DataSelector>) -> Result<crate::data::IntegerValues> {
        self.values(selector)?.integer()
    }

    /// Read an actual unique string-category vector.
    pub fn category(&self, selector: impl Into<DataSelector>) -> Result<crate::CategoryValues> {
        self.values(selector)?.category()
    }

    /// Read an actual Boolean vector.
    pub fn boolean(&self, selector: impl Into<DataSelector>) -> Result<crate::BooleanValues> {
        self.values(selector)?.boolean()
    }

    /// Read an actual coordinate vector.
    pub fn axis(&self, selector: impl Into<DataSelector>) -> Result<crate::data::AxisValues> {
        self.values(selector)?.axis()
    }
}

/// An owning snapshot of an actual authored declaration.
#[derive(Debug, Clone)]
#[non_exhaustive]
#[allow(
    clippy::large_enum_variant,
    reason = "ElementSnapshot is a short-lived builder/readback value type"
)]
pub enum ElementSnapshot {
    /// A scientific layer.
    Layer(Layer),
    /// A single native vector element or composite group.
    Element(super::Element),
}

impl From<Layer> for ElementSnapshot {
    fn from(layer: Layer) -> Self {
        Self::Layer(layer)
    }
}
impl From<super::GuideSpec> for ElementSnapshot {
    fn from(guide: super::GuideSpec) -> Self {
        Self::Element(super::Element::guide(guide))
    }
}

impl From<super::Element> for ElementSnapshot {
    fn from(element: super::Element) -> Self {
        Self::Element(element)
    }
}
impl From<super::Path2D> for ElementSnapshot {
    fn from(path: super::Path2D) -> Self {
        Self::Element(super::Element::path(path))
    }
}
impl From<super::Polygon> for ElementSnapshot {
    fn from(polygon: super::Polygon) -> Self {
        Self::Element(super::Element::polygon(polygon))
    }
}
impl From<super::MultiPolygon> for ElementSnapshot {
    fn from(polygons: super::MultiPolygon) -> Self {
        Self::Element(super::Element::polygon(polygons))
    }
}
impl From<super::Geometry2D> for ElementSnapshot {
    fn from(geometry: super::Geometry2D) -> Self {
        Self::Element(super::Element::from(geometry))
    }
}
impl From<super::DrawnElement> for ElementSnapshot {
    fn from(piece: super::DrawnElement) -> Self {
        Self::Element(super::Element::frozen(piece))
    }
}
impl From<&super::DrawnElement> for ElementSnapshot {
    fn from(piece: &super::DrawnElement) -> Self {
        Self::Element(super::Element::frozen(piece.clone()))
    }
}

impl ElementSnapshot {
    /// The actual declaration's native layer, when it is a layer.
    pub fn get_layer(&self) -> Option<&Layer> {
        match self {
            Self::Layer(layer) => Some(layer),
            Self::Element(_) => None,
        }
    }

    /// The actual declaration's native element, when it is an element.
    pub fn get_element(&self) -> Option<&super::Element> {
        match self {
            Self::Element(el) => Some(el),
            Self::Layer(_) => None,
        }
    }

    pub(crate) fn into_added_layer_content(
        self,
        color_offset: usize,
    ) -> Result<crate::builder::AddedLayerContent> {
        let hosts_layout = match &self {
            Self::Layer(layer) => layer.local_templates().is_some_and(|elements| {
                elements
                    .iter()
                    .any(super::Element::has_component_layout_in_tree)
            }),
            Self::Element(element) => element.has_component_layout_in_tree(),
        };
        if hosts_layout {
            return Err(crate::Error::Data(
                "responsive Element group layout is only supported on standalone local Canvas Element panels, not Plot layers or overlays"
                    .into(),
            ));
        }
        if let Self::Element(el) = &self {
            if let Some(labels) = el.label_collection() {
                let mut layer = crate::builder::ScientificLayer::from_snapshot(
                    labels.source().clone(),
                    color_offset,
                );
                layer.source_view.clone_from(&labels.view);
                return Ok(crate::builder::AddedLayerContent::Scientific(Box::new(
                    layer,
                )));
            }
        }
        match self {
            Self::Layer(layer) => layer.into_added_content(color_offset),
            Self::Element(_) => Ok(crate::builder::AddedLayerContent::Authored(Box::new(
                self.into_authored_layer()?,
            ))),
        }
    }

    pub(crate) fn into_authored_layer(self) -> Result<super::AuthoredLayer> {
        match self {
            Self::Layer(layer) => layer.into_authored(),
            Self::Element(mut el) => {
                let closed = el.closed_env.take();
                let layer = if let Some(env) = closed {
                    if let Some(dep_err) = &env.dependency_error {
                        return Err(crate::Error::Data(dep_err.clone().into()));
                    }
                    // A panel note's destination belongs to the note. Other
                    // leaves shed the enclosing layer's routing on reuse.
                    el.name = None;
                    if let Some(mut base) = env.authored_layer.as_deref().cloned() {
                        base.elements = vec![el];
                        base.name = None;
                        if base.panel_annotation().is_none() {
                            base.facet_target = None;
                        }
                        base.split = None;
                        base.split_col = None;
                        base.refresh_stat();
                        base.from_read_element = true;
                        base
                    } else {
                        let mut l = super::AuthoredLayer::new(vec![el]);
                        l.from_read_element = true;
                        l
                    }
                } else {
                    let name = el.name.clone();
                    let mut l = super::AuthoredLayer::new(vec![el]);
                    l.name = name;
                    l
                };
                layer.validate_panel_placement()?;
                Ok(layer)
            }
        }
    }

    /// Inspect local property directives of this layer or element snapshot (`02`).
    #[must_use]
    pub fn properties(&self) -> ElementProperties {
        match self {
            Self::Layer(layer) => layer.properties(),
            Self::Element(el) => el.properties(),
        }
    }

    /// Discover actual original input roles.
    pub fn data_roles(&self) -> Vec<DataRoleInfo> {
        match self {
            Self::Layer(layer) => layer.data_roles(),
            Self::Element(el) => el.data_roles(),
        }
    }

    /// Read the actual original value of a bound role.
    pub fn values(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        match self {
            Self::Layer(layer) => layer.values(selector),
            Self::Element(el) => el.values(selector),
        }
    }

    /// Read an actual unique numeric vector.
    pub fn numeric(&self, selector: impl Into<DataSelector>) -> Result<crate::NumericValues> {
        self.values(selector)?.numeric()
    }

    /// Read an exact integer vector.
    pub fn integer(&self, selector: impl Into<DataSelector>) -> Result<crate::data::IntegerValues> {
        self.values(selector)?.integer()
    }

    /// Read an actual unique string-category vector.
    pub fn category(&self, selector: impl Into<DataSelector>) -> Result<crate::CategoryValues> {
        self.values(selector)?.category()
    }

    /// Read an actual Boolean vector.
    pub fn boolean(&self, selector: impl Into<DataSelector>) -> Result<crate::BooleanValues> {
        self.values(selector)?.boolean()
    }

    /// Read an actual coordinate vector.
    pub fn axis(&self, selector: impl Into<DataSelector>) -> Result<crate::data::AxisValues> {
        self.values(selector)?.axis()
    }
}

/// Select actual scientific declarations in a panel or under a parent declaration (`02`).
#[derive(Debug, Clone, Default)]
pub struct ElementQuery {
    pub(crate) panel: Option<PanelPath>,
    pub(crate) parent: Option<ElementRef>,
    pub(crate) slot: Option<LayerSlot>,
    pub(crate) name: Option<String>,
    pub(crate) role: Option<ElementRole>,
    pub(crate) axis: Option<AxisRef>,
    pub(crate) side: Option<ElementSide>,
}

impl ElementQuery {
    /// Query the actual declaration roots in one panel.
    pub fn root() -> Self {
        Self::default()
    }

    /// Query direct children of an existing parent declaration (`02`).
    #[must_use]
    pub fn children(parent: &ElementRef) -> Self {
        Self {
            parent: Some(parent.clone()),
            ..Self::default()
        }
    }

    /// Limit the query to one actual panel (mutually exclusive with `parent`).
    #[must_use]
    pub fn panel(mut self, panel: PanelPath) -> Self {
        self.panel = Some(panel);
        self
    }

    /// Limit the query to direct children of `parent` (mutually exclusive with `panel`).
    #[must_use]
    pub fn parent(mut self, parent: ElementRef) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Select one actual owning layer slot.
    #[must_use]
    pub fn slot(mut self, slot: LayerSlot) -> Self {
        self.slot = Some(slot);
        self
    }

    /// Filter by exact authored local sibling name (`02`).
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Filter by active semantic [`ElementRole`] (`02`).
    #[must_use]
    pub const fn role(mut self, role: ElementRole) -> Self {
        self.role = Some(role);
        self
    }

    /// Filter by coordinate axis qualifier (`02`).
    #[must_use]
    pub fn axis(mut self, axis: AxisRef) -> Self {
        self.axis = Some(axis);
        self
    }

    /// Filter by scientific side qualifier (`02`).
    #[must_use]
    pub const fn side(mut self, side: ElementSide) -> Self {
        self.side = Some(side);
        self
    }
}

impl From<LayerSlot> for ElementQuery {
    fn from(slot: LayerSlot) -> Self {
        Self::root().slot(slot)
    }
}

impl From<&str> for ElementQuery {
    fn from(name: &str) -> Self {
        Self::root().name(name)
    }
}

impl From<String> for ElementQuery {
    fn from(name: String) -> Self {
        Self::root().name(name)
    }
}

fn check_layer_len(expected: Option<usize>, actual: usize, role: &str) -> Result<()> {
    if let Some(exp) = expected {
        if exp != actual {
            return Err(crate::Error::Data(
                format!("layer role {role:?} has {actual} rows; expected {exp}").into(),
            ));
        }
    }
    Ok(())
}
