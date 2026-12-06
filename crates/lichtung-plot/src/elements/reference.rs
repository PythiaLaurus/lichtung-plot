//! Actual declaration addresses, independent of rendering order.

use crate::{
    builder::PlotDescription,
    data::{self, DataRoleInfo, DataSelector, DataValue, InstanceId},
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

/// An opaque reference to one actual declaration in its owning panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ElementRef {
    root: InstanceId,
    placement: InstanceId,
    instance: InstanceId,
    slot: LayerSlot,
    panel: PanelPath,
    declaring_panel: PanelPath,
}

impl ElementRef {
    pub(crate) fn layer(
        root: &InstanceId,
        placement: &InstanceId,
        instance: &InstanceId,
        slot: LayerSlot,
        panel: &PanelPath,
        declaring_panel: &PanelPath,
    ) -> Self {
        Self {
            root: root.clone(),
            placement: placement.clone(),
            instance: instance.clone(),
            slot,
            panel: panel.clone(),
            declaring_panel: declaring_panel.clone(),
        }
    }

    pub(crate) fn instance(&self) -> &InstanceId {
        &self.instance
    }

    /// Actual owning layer slot.
    pub const fn layer_slot(&self) -> LayerSlot {
        self.slot
    }

    /// The selected actual panel.
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// The underlying declaration without a local panel restriction.
    #[must_use]
    pub fn declaration(&self) -> Self {
        let mut reference = self.clone();
        reference.panel.clone_from(&reference.declaring_panel);
        reference
    }
}

/// An owning snapshot of one actual native scientific layer.
#[derive(Clone)]
pub struct Layer {
    pub(crate) declaration: LayerDeclaration,
    pub(crate) reference: ElementRef,
}

#[derive(Clone)]
pub(crate) enum LayerDeclaration {
    Primary(PlotDescription),
    Points(crate::elements::PointLayer),
    BarPoints(crate::elements::BarPointLayer),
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
            reference: ElementRef::layer(&root, &root, &id, LayerSlot::Added(0), &panel, &panel),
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
        Ok(self)
    }

    /// Bind vertical coordinate values (`y`).
    pub fn y(mut self, values: impl Into<crate::data::AxisValues>) -> Result<Self> {
        let vals = values.into();
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), vals.len(), "y")?;
        layer.y = Some(vals);
        Ok(self)
    }

    /// Bind categorical hue values.
    pub fn hue(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "hue")?;
        layer.hue = Some(values);
        Ok(self)
    }

    /// Bind graphical grouping values.
    pub fn group(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "group")?;
        layer.group = Some(values);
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
        Ok(self)
    }

    /// Bind lower interval/ribbon values.
    pub fn lower(mut self, values: crate::NumericValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "lower")?;
        layer.lower = Some(values);
        Ok(self)
    }

    /// Bind upper interval/ribbon values.
    pub fn upper(mut self, values: crate::NumericValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "upper")?;
        layer.upper = Some(values);
        Ok(self)
    }

    /// Bind per-row text labels.
    pub fn text(mut self, values: crate::CategoryValues) -> Result<Self> {
        let layer = self.authored_mut()?;
        check_layer_len(layer.row_count(), values.len(), "text")?;
        layer.text = Some(values);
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
        layer.x = Some(cx);
        layer.y = Some(cy);
        layer.arc_radius = Some(radius);
        layer.arc_start = Some(start);
        layer.arc_end = Some(stop);
        layer.arc_is_sweep = false;
        layer.arc_unit = unit;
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
        layer.x = Some(cx);
        layer.y = Some(cy);
        layer.arc_radius = Some(radius);
        layer.arc_start = Some(start);
        layer.arc_end = Some(sweep);
        layer.arc_is_sweep = true;
        layer.arc_unit = unit;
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
        self.authored_mut()?.point_color = Some(channel);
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
        Ok(self)
    }

    /// Control whether this layer's data participates in automatic axis range computation.
    pub fn include_in_domain(mut self, include: bool) -> Result<Self> {
        self.authored_mut()?.domain_include = include;
        Ok(self)
    }

    /// Toggle layer visibility (`false` hides ink and picking while keeping bindings).
    pub fn visible(mut self, visible: bool) -> Result<Self> {
        self.authored_mut()?.visible = visible;
        Ok(self)
    }

    pub(crate) fn into_authored(self) -> Result<super::AuthoredLayer> {
        match self.declaration {
            LayerDeclaration::Authored(a) => Ok(*a),
            LayerDeclaration::Points(pl) => {
                let mut layer = super::AuthoredLayer::new(vec![super::Element::point()]);
                layer.x = Some(pl.x.clone().into());
                layer.y = Some(pl.y.clone().into());
                layer.text.clone_from(&pl.labels);
                Ok(layer)
            }
            _ => Err(crate::Error::Data(
                "only authored layers can be attached directly via add()".into(),
            )),
        }
    }

    /// The actual declaration address of this owning snapshot.
    pub fn reference(&self) -> &ElementRef {
        &self.reference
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

    pub(crate) fn data_values(&self) -> Vec<DataValue> {
        let owner = self.reference.declaration();
        match &self.declaration {
            LayerDeclaration::Primary(description) => description.primary_layer_data(&owner),
            LayerDeclaration::Points(layer) => {
                crate::builder::data_access::point_layer_data(layer, &owner)
            }
            LayerDeclaration::BarPoints(layer) => {
                crate::builder::data_access::bar_point_layer_data(layer, &owner)
            }
            LayerDeclaration::Authored(_) => Vec::new(),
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

    pub(crate) fn into_authored_layer(self) -> Result<super::AuthoredLayer> {
        match self {
            Self::Layer(layer) => layer.into_authored(),
            Self::Element(el) => {
                let name = el.name.clone();
                let mut layer = super::AuthoredLayer::new(vec![el]);
                layer.name = name;
                Ok(layer)
            }
        }
    }

    /// Discover actual original input roles.
    pub fn data_roles(&self) -> Vec<DataRoleInfo> {
        match self {
            Self::Layer(layer) => layer.data_roles(),
            Self::Element(_) => Vec::new(),
        }
    }

    /// Read the actual original value of a bound role.
    pub fn values(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        match self {
            Self::Layer(layer) => layer.values(selector),
            Self::Element(_) => data::select_value(&[], selector.into()),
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

/// Select actual scientific layer declarations in a panel.
#[derive(Debug, Clone, Default)]
pub struct ElementQuery {
    pub(crate) panel: Option<PanelPath>,
    pub(crate) slot: Option<LayerSlot>,
}

impl ElementQuery {
    /// Query the actual scientific roots.
    pub fn root() -> Self {
        Self::default()
    }

    /// Limit the query to one actual panel.
    #[must_use]
    pub fn panel(mut self, panel: PanelPath) -> Self {
        self.panel = Some(panel);
        self
    }

    /// Select one actual owning layer slot.
    #[must_use]
    pub fn slot(mut self, slot: LayerSlot) -> Self {
        self.slot = Some(slot);
        self
    }
}
impl From<LayerSlot> for ElementQuery {
    fn from(slot: LayerSlot) -> Self {
        Self::root().slot(slot)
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
