//! Actual declaration addresses, independent of rendering order.

use crate::{
    builder::PlotDescription,
    coordinates::AxisRef,
    data::{self, DataRoleInfo, DataSelector, DataValue, GroupKey, InstanceId},
    elements::{ElementProperties, ElementRole, ElementSelection, ElementSide, MemberKey},
    layout::PanelPath,
    Result,
};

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

    pub(crate) fn inset_child(&self, slot: usize, mount: &InstanceId) -> Result<Self> {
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
            declaring_panel: self.declaring_panel.clone().inset(slot),
        })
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
    slot: LayerSlot,
    role: ElementRole,
    side: Option<ElementSide>,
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
        self.root == other.root
            && self.ancestors == other.ancestors
            && self.placement == other.placement
            && self.parent == other.parent
            && self.instance == other.instance
            && self.slot == other.slot
            && self.role == other.role
            && self.side == other.side
            && self.panel == other.panel
            && self.declaring_panel == other.declaring_panel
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
        self.slot.hash(state);
        self.role.hash(state);
        self.side.hash(state);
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
        slot: LayerSlot,
        panel: &PanelPath,
        declaring_panel: &PanelPath,
    ) -> Self {
        Self {
            root: root.clone(),
            ancestors: ancestors.clone(),
            placement: placement.clone(),
            parent: None,
            instance: instance.clone(),
            slot,
            role: ElementRole::Layer,
            side: None,
            panel: panel.clone(),
            declaring_panel: declaring_panel.clone(),
            selection: None,
            domain_revision: None,
            row_delegate: super::ops::record::Domain::Other,
            line_domain: None,
        }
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
        slot: LayerSlot,
        role: ElementRole,
        side: Option<ElementSide>,
        panel: &PanelPath,
        declaring_panel: &PanelPath,
        domain_revision: Option<InstanceId>,
    ) -> Self {
        Self {
            root: root.clone(),
            ancestors: ancestors.clone(),
            placement: placement.clone(),
            parent: Some(parent.clone()),
            instance: instance.clone(),
            slot,
            role,
            side,
            panel: panel.clone(),
            declaring_panel: declaring_panel.clone(),
            selection: None,
            domain_revision,
            row_delegate: super::ops::record::Domain::Other,
            line_domain: None,
        }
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

    pub(crate) fn with_standalone_authored_layer(
        mut self,
        layer: &super::scene::AuthoredLayer,
    ) -> Self {
        self.row_delegate = super::ops::record::domain(layer);
        self
    }

    pub(crate) fn with_standalone_authored_leaf(
        self,
        layer: &super::scene::AuthoredLayer,
        el: &super::Element,
    ) -> Self {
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
            && self.slot == other.slot
            && self.role == other.role
            && self.side == other.side
            && self.declaring_panel == other.declaring_panel
    }

    /// Actual owning layer slot.
    pub const fn layer_slot(&self) -> LayerSlot {
        self.slot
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
pub(crate) struct PointLayerSnapshot {
    pub(crate) layer: super::PointLayer,
    pub(crate) overrides: Vec<(super::model::OverrideKey, super::model::LocalEditRecord)>,
}

impl PointLayerSnapshot {
    pub(crate) fn attach(mut self, host: &mut PlotDescription) -> super::PointLayer {
        self.layer.identity = InstanceId::new();
        let map = &mut host.payload_mut().element_overrides;
        for (mut key, record) in self.overrides {
            key.instance = self.layer.identity.clone();
            map.insert(key, record);
        }
        self.layer
    }
}

#[derive(Clone)]
pub(crate) enum LayerDeclaration {
    Primary(PlotDescription),
    Points(PointLayerSnapshot),
    BarPoints(crate::elements::BarPointLayer),
    Authored(Box<super::AuthoredLayer>),
}

fn push_explicit_axis(
    axes: &mut Vec<crate::coordinates::AxisRef>,
    selected: &crate::coordinates::AxisRef,
) {
    if !axes.contains(selected) {
        axes.push(selected.clone());
    }
}

fn collect_transform_axes(
    transform: &crate::coordinates::Transform2D,
    axes: &mut Vec<crate::coordinates::AxisRef>,
) {
    for side in 0..2 {
        let uses_data = if side == 0 {
            transform.uses_data_x()
        } else {
            transform.uses_data_y()
        };
        if !uses_data {
            continue;
        }
        let explicit = if side == 0 {
            transform.get_x_axis()
        } else {
            transform.get_y_axis()
        };
        if let Some(axis) = explicit {
            push_explicit_axis(axes, axis);
        }
        if let Some((x, y)) = transform.blended_parts() {
            collect_transform_axes(if side == 0 { x } else { y }, axes);
        }
    }
}

fn collect_authored_layer_base_axes(
    layer: &super::scene::AuthoredLayer,
    axes: &mut Vec<crate::coordinates::AxisRef>,
) {
    if let Some(axis) = &layer.x_axis {
        push_explicit_axis(axes, axis);
    }
    if let Some(axis) = &layer.y_axis {
        push_explicit_axis(axes, axis);
    }
    if let Some(transform) = &layer.transform {
        collect_transform_axes(transform, axes);
    }
}

fn collect_authored_layer_axes(
    layer: &super::scene::AuthoredLayer,
    axes: &mut Vec<crate::coordinates::AxisRef>,
) {
    if !layer.visible {
        return;
    }
    collect_authored_layer_base_axes(layer, axes);
    for element in &layer.elements {
        collect_element_axes(element, axes);
    }
}

fn collect_paint_axes(paint: &crate::style::Paint, axes: &mut Vec<crate::coordinates::AxisRef>) {
    match paint {
        crate::style::Paint::Linear(gradient) => {
            if let crate::style::PaintSpace::Coordinates(transform) = &gradient.space {
                collect_transform_axes(transform, axes);
            }
        }
        crate::style::Paint::Radial(gradient) => {
            if let crate::style::PaintSpace::Coordinates(transform) = &gradient.space {
                collect_transform_axes(transform, axes);
            }
        }
        crate::style::Paint::Solid(_)
        | crate::style::Paint::Hatch(_)
        | crate::style::Paint::Tile(_) => {}
    }
}

fn collect_stroke_axes(stroke: &crate::style::Stroke, axes: &mut Vec<crate::coordinates::AxisRef>) {
    collect_paint_axes(stroke.get_paint(), axes);
    if let Some(gap) = stroke.get_pattern().get_gap_paint() {
        collect_paint_axes(gap, axes);
    }
}

fn collect_style_override_axes<T>(
    style: &crate::style::StyleOverride<T>,
    axes: &mut Vec<crate::coordinates::AxisRef>,
    collect: impl Fn(&T, &mut Vec<crate::coordinates::AxisRef>),
) {
    if let crate::style::StyleOverride::Set(value) = style {
        collect(value, axes);
    }
}

fn collect_element_axes(
    element: &super::scene::Element,
    axes: &mut Vec<crate::coordinates::AxisRef>,
) {
    let mut stack = vec![element];
    while let Some(element) = stack.pop() {
        if element.visible == Some(false) {
            continue;
        }
        if let Some(transform) = &element.transform {
            collect_transform_axes(transform, axes);
        }
        if let Some((_, transform)) = &element.at {
            collect_transform_axes(transform, axes);
        }
        if let Some(crate::coordinates::DataClip::Path {
            transform: Some(transform),
            ..
        }) = &element.clip
        {
            collect_transform_axes(transform, axes);
        }
        collect_style_override_axes(&element.fill, axes, collect_paint_axes);
        collect_style_override_axes(&element.stroke, axes, collect_stroke_axes);
        collect_style_override_axes(&element.point_outline, axes, collect_stroke_axes);
        for effect in &element.path_effects {
            match effect {
                crate::style::PathEffect::Normal | crate::style::PathEffect::Shadow { .. } => {}
                crate::style::PathEffect::Stroke { stroke, .. } => {
                    collect_stroke_axes(stroke, axes);
                }
                crate::style::PathEffect::Paint { fill, stroke, .. } => {
                    if let Some(fill) = fill {
                        collect_paint_axes(fill, axes);
                    }
                    if let Some(stroke) = stroke {
                        collect_stroke_axes(stroke, axes);
                    }
                }
            }
        }
        if let super::scene::ElementKind::Group { children } = &element.kind {
            stack.extend(children.iter().rev());
        }
    }
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Layer")
            .field("reference", &self.reference)
            .finish_non_exhaustive()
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
        self.authored_mut()?.elements = elements.into_iter().collect();
        Ok(self)
    }

    /// Inspect ordered element declarations when this is an authored layer.
    #[must_use]
    pub fn get_elements(&self) -> Option<&[super::Element]> {
        match &self.declaration {
            LayerDeclaration::Authored(a) => Some(&a.elements),
            _ => None,
        }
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

    /// Bind categorical hue values.
    pub fn hue(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "hue")?;
        layer.hue = Some(values);
        layer.bump_role(crate::data::DataRole::Hue);
        Ok(self)
    }

    /// Bind graphical grouping values.
    pub fn group(mut self, values: crate::CategoryValues) -> Result<Self> {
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

    /// Bind paired endpoint columns `(x0, y0, x1, y1)` for segments or `27cb` curves.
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
        self.authored_mut()?.clip = clip;
        Ok(self)
    }

    /// Set default coordinate transform for this layer.
    pub fn transform(mut self, transform: crate::coordinates::Transform2D) -> Result<Self> {
        self.authored_mut()?.transform = Some(transform);
        Ok(self)
    }

    /// Target a specific horizontal axis (`AxisRef::X` or secondary).
    pub fn x_axis(mut self, axis: crate::coordinates::AxisRef) -> Result<Self> {
        self.authored_mut()?.x_axis = Some(axis);
        Ok(self)
    }

    /// Target a specific vertical axis (`AxisRef::Y` or secondary).
    pub fn y_axis(mut self, axis: crate::coordinates::AxisRef) -> Result<Self> {
        self.authored_mut()?.y_axis = Some(axis);
        Ok(self)
    }

    /// Set layer-level point color channel.
    pub fn point_color(mut self, channel: crate::scales::ColorChannel) -> Result<Self> {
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
        scale: crate::scales::SizeScale,
    ) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "point_size")?;
        layer.point_size = Some((values, scale));
        layer.bump_role(crate::data::DataRole::PointSize);
        Ok(self)
    }

    /// Set layer-level line width scale.
    pub fn line_width(
        mut self,
        values: crate::NumericValues,
        scale: crate::scales::WidthScale,
    ) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "line_width")?;
        layer.line_width = Some((values, scale));
        layer.bump_role(crate::data::DataRole::LineWidth);
        Ok(self)
    }

    /// Construct an owned [`Layer`] directly from an internal [`super::AuthoredLayer`].
    pub(crate) fn from_authored(layer: super::AuthoredLayer) -> Self {
        let id = layer.id.clone();
        let root_panel = PanelPath::root();
        Self {
            declaration: LayerDeclaration::Authored(Box::new(layer)),
            reference: ElementRef::layer(
                &id,
                &AncestorChain::EMPTY,
                &id,
                &id,
                LayerSlot::Added(0),
                &root_panel,
                &root_panel,
            ),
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
            LayerDeclaration::Primary(desc) => {
                let mut sci = crate::builder::ScientificLayer::from_description(desc, color_offset);
                sci.from_read_element = true;
                sci.strip_attachment_metadata();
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
                if a.from_read_element {
                    a.name = None;
                    a.facet_target = None;
                    a.split = None;
                    a.split_col = None;
                }
                Ok(*a)
            }
            LayerDeclaration::Primary(desc) => Err(crate::Error::Data(
                format!(
                    "primary {} layer requires native scientific layer attachment rather than authored-only conversion",
                    desc.kind().name()
                )
                .into(),
            )),
            LayerDeclaration::Points(snapshot) => {
                let pl = snapshot.layer;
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
                "BarPointLayer depends on its parent bar plot's category slot positions and series dodge geometry and cannot be attached independently; reuse the owning primary Layer on a Canvas or extract frozen output.drawn_element(ref)"
                    .into(),
            )),
        }
    }

    /// The actual declaration address of this owning snapshot.
    pub fn reference(&self) -> &ElementRef {
        &self.reference
    }

    /// Original observation-label options on an independent PointLayer.
    pub fn get_point_labels(&self) -> Option<&super::PointLabels> {
        match &self.declaration {
            LayerDeclaration::Points(snapshot) => snapshot.layer.get_point_labels(),
            _ => None,
        }
    }

    /// Inspect the actual original significance annotations of this declaring layer.
    pub fn get_significance(&self) -> Option<&[crate::elements::SignificanceAnnotation]> {
        match &self.declaration {
            LayerDeclaration::Primary(description) => {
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
            LayerDeclaration::Primary(description) => description.primary_layer_data(&owner),
            LayerDeclaration::Points(snapshot) => {
                crate::builder::data_access::point_layer_data(&snapshot.layer, &owner)
            }
            LayerDeclaration::BarPoints(layer) => {
                crate::builder::data_access::bar_point_layer_data(layer, &owner)
            }
            LayerDeclaration::Authored(layer) => super::ops::authored_layer_data(layer, &owner),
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
        Self::Element(super::Element::polygon(geometry))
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
    /// AxisRef bindings declared directly by native scientific content, used by
    /// bindings to retain only callback roots needed by a selected provider.
    pub(crate) fn explicit_projection_axes(&self) -> Vec<crate::coordinates::AxisRef> {
        let mut axes = Vec::new();
        match self {
            Self::Layer(layer) => {
                if let LayerDeclaration::Authored(layer) = &layer.declaration {
                    collect_authored_layer_axes(layer, &mut axes);
                }
            }
            Self::Element(element) => {
                if let Some(env) = element.closed_env.as_ref() {
                    if let Some(layer) = env.authored_layer.as_ref() {
                        if !layer.visible {
                            return axes;
                        }
                        collect_authored_layer_base_axes(layer, &mut axes);
                    }
                }
                collect_element_axes(element, &mut axes);
            }
        }
        axes
    }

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
            Self::Layer(layer) => layer.get_elements().is_some_and(|elements| {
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
                let mut layer = if let Some(env) = closed {
                    if let Some(dep_err) = &env.dependency_error {
                        return Err(crate::Error::Data(dep_err.clone().into()));
                    }
                    // Strip host attachment metadata when reusing a read_element snapshot so
                    // attaching back onto the same host never collides on sibling names or leaks routing.
                    el.name = None;
                    if let Some(mut base) = env.authored_layer.clone() {
                        base.elements = vec![el];
                        base.name = None;
                        base.facet_target = None;
                        base.split = None;
                        base.split_col = None;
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
                if layer.name.is_none() {
                    layer.name = None;
                }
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
    /// Query the actual scientific layer roots.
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
