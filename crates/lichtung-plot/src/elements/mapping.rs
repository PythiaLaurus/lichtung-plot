//! Typed recursive mappings for statistical coordinates and native paints.

use super::{AuthoredLayer, Element, ElementKind};
use crate::scales::{ColorChannel, SizeScale};
use crate::style::{OpaqueColor, Paint, StyleOverride};
use crate::Color;
use crate::{
    data::{AxisValues, DataPayload, DataRole, DataValueType},
    stats::{Stat, StatField, StatResult},
    Error, Result,
};

mod expression;
pub use expression::{
    after_scale, after_stat, stage, AestheticProperty, MappingExpression, MappingExpressionKind,
    MappingInput, MappingTarget,
};
pub(crate) use expression::{collect_paint_leaves, count_paint_leaves, PaintLeaf};
mod function;
pub use function::MappingFunction;
pub(crate) mod input;
pub(crate) use input::resolve_mapping_input;
mod project;
pub(crate) use project::{project_mappings, Computed, MappingTable};
mod validation;
mod value;
pub use value::{MappingOp, MappingValue};

/// An element's mapping of one coordinate or visual property to an expression.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementMapping {
    target: MappingTarget,
    expression: MappingExpression,
    size: Option<Box<SizeScale>>,
    color_only: bool,
    inherited: bool,
}

impl ElementMapping {
    /// Declared point-size scale, before training on observations or computed masses.
    pub fn size_scale(&self) -> Option<&SizeScale> {
        self.size.as_deref()
    }

    /// Target role or base visual property written by this mapping.
    #[must_use]
    pub const fn target(&self) -> MappingTarget {
        self.target
    }

    /// The complete expression supplied to the setter.
    pub const fn expression(&self) -> &MappingExpression {
        &self.expression
    }

    /// Whether this mapping writes through a color-only channel and therefore
    /// refuses non-solid paint materials.
    #[must_use]
    pub const fn is_color_only(&self) -> bool {
        self.color_only
    }

    /// True when this target uses its enclosing layer's default mapping.
    #[must_use]
    pub const fn inherited(&self) -> bool {
        self.inherited
    }

    /// The direct statistical leaf, including a stage's statistical branch.
    pub fn stat_field(&self) -> Option<&StatField> {
        match &self.expression {
            MappingExpression::Stage { after_stat, .. } => after_stat.as_deref()?.get_stat(),
            expr => expr.get_stat(),
        }
    }

    /// Single start input convenience projection.
    pub fn start(&self) -> Option<&MappingInput> {
        fn start_of(expression: &MappingExpression) -> Option<&MappingInput> {
            match expression {
                MappingExpression::Input(input) => Some(input),
                MappingExpression::Stage { start, .. } => start.as_deref().and_then(start_of),
                _ => None,
            }
        }
        start_of(&self.expression)
    }

    fn scale_branch(&self) -> Option<&MappingExpression> {
        match &self.expression {
            MappingExpression::Stage { after_scale, .. } => after_scale.as_deref(),
            expr => Some(expr),
        }
    }

    /// Convenience projection of a direct property read.
    pub fn scale_property(&self) -> Option<AestheticProperty> {
        match self.scale_branch()? {
            MappingExpression::Property(property) => Some(*property),
            MappingExpression::WithAlpha { value, .. } => match value.as_ref() {
                MappingExpression::Property(property) => Some(*property),
                _ => None,
            },
            _ => None,
        }
    }

    /// Convenience projection of an immediately applied alpha proportion.
    pub fn scale_alpha(&self) -> Option<f64> {
        match self.scale_branch()? {
            MappingExpression::WithAlpha { alpha, .. } if self.scale_property().is_some() => {
                Some(*alpha)
            }
            _ => None,
        }
    }
}

macro_rules! setters {
    ($($method:ident => $role:ident),+ $(,)?) => {$(
        #[doc = concat!("Populate ", stringify!($method), " from a staged expression.")]
        #[must_use]
        pub fn $method(self, expression:MappingExpression) -> Self {
            self.map_data_role(DataRole::$role,expression)
        }
    )+};
}

/// Conversion accepted by Element::fill for complete paints or map expressions.
pub trait IntoElementFill {
    #[doc(hidden)]
    fn into_element_fill(self) -> ElementFillRequest;
}

#[doc(hidden)]
#[allow(
    clippy::large_enum_variant,
    reason = "conversion payload keeps expressions inline for direct element setters"
)]
pub enum ElementFillRequest {
    Override(StyleOverride<Paint>),
    Expression(MappingExpression),
}

impl IntoElementFill for StyleOverride<Paint> {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Override(self)
    }
}
impl IntoElementFill for Paint {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Override(StyleOverride::Set(self))
    }
}
impl IntoElementFill for Color {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Override(StyleOverride::Set(Paint::Solid(self)))
    }
}
impl IntoElementFill for OpaqueColor {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Override(StyleOverride::Set(Paint::Solid(self.into())))
    }
}
impl IntoElementFill for MappingExpression {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Expression(self)
    }
}
impl IntoElementFill for &MappingExpression {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Expression(self.clone())
    }
}
impl<T: Into<Paint>> IntoElementFill for Option<T> {
    fn into_element_fill(self) -> ElementFillRequest {
        ElementFillRequest::Override(match self {
            None => StyleOverride::Inherited,
            Some(paint) => StyleOverride::Set(paint.into()),
        })
    }
}

/// Conversion accepted by color convenience setters on a native element.
pub trait IntoElementPaintColor {
    #[doc(hidden)]
    fn into_element_color(self) -> ElementColorRequest;
}

#[doc(hidden)]
#[allow(
    clippy::large_enum_variant,
    reason = "conversion payload keeps expressions inline for color setters"
)]
pub enum ElementColorRequest {
    Fixed(Color),
    Expression(MappingExpression),
}

impl IntoElementPaintColor for Color {
    fn into_element_color(self) -> ElementColorRequest {
        ElementColorRequest::Fixed(self)
    }
}
impl IntoElementPaintColor for OpaqueColor {
    fn into_element_color(self) -> ElementColorRequest {
        ElementColorRequest::Fixed(self.into())
    }
}
impl IntoElementPaintColor for MappingExpression {
    fn into_element_color(self) -> ElementColorRequest {
        ElementColorRequest::Expression(self)
    }
}
impl IntoElementPaintColor for &MappingExpression {
    fn into_element_color(self) -> ElementColorRequest {
        ElementColorRequest::Expression(self.clone())
    }
}

/// Select the connection key of a statistical line.
///
/// Import this trait for the method form. The associated function
/// [`Element::group`] constructs a container of child elements.
pub trait LineGrouping {
    /// Connect the records of each ranked group across positions.
    #[must_use]
    fn group(self, expression: MappingExpression) -> Self;
}

impl LineGrouping for Element {
    fn group(self, expression: MappingExpression) -> Self {
        self.map_data_role(DataRole::Group, expression)
    }
}

impl Element {
    setters!(x=>X, y=>Y, lower=>Lower, middle=>Middle, upper=>Upper, notch_lower=>NotchLower, notch_upper=>NotchUpper);

    /// Inspect owned declarations, including defaults supplied by the enclosing layer.
    /// Resolving a snapshot here never installs a default as a local override.
    #[must_use]
    pub fn get_mappings(&self) -> Vec<ElementMapping> {
        let mut mappings = self.mappings.clone();
        let Some(env) = &self.closed_env else {
            return mappings;
        };
        let Some(layer) = &env.authored_layer else {
            return mappings;
        };
        let Ok(roles) = self.required_roles() else {
            return mappings;
        };
        for mapping in &mut mappings {
            input::visit_starts(&mut mapping.expression, &mut |start| {
                input::close_start(start, &env.data_values);
            });
        }
        self.inherited_mappings(layer, &env.data_values, roles, &mut mappings);
        mappings
    }

    fn inherited_expression(
        &self,
        layer: &AuthoredLayer,
        columns: &[crate::data::DataValue],
        coordinates: &[DataRole],
        target: MappingTarget,
        source: DataRole,
    ) -> Option<MappingExpression> {
        if let Some(stat) = &layer.stat {
            if source == DataRole::PointSize && stat.is_count() && layer.point_size.is_none() {
                return Some(after_stat(crate::stats::CountPointsField::WeightSum));
            }
            let field = if source == DataRole::Hue {
                let intervals = self.uses_intervals();
                stat.outputs()
                    .iter()
                    .map(crate::stats::StatFieldInfo::field)
                    .find(|field| {
                        field.is_hue() && matches!(field, StatField::Interval(_)) == intervals
                    })
            } else {
                stat.coordinate(source)
            };
            if let Some(field) = field {
                return Some(after_stat(field));
            }
            if coordinates.contains(&source) {
                return None;
            }
        }
        let original = columns.iter().find(|v| v.info().role() == Some(source))?;
        let reference = original.info().reference().clone();
        Some(match target {
            MappingTarget::Property(_) => stage(reference),
            MappingTarget::Data(_) => MappingExpression::input(reference),
        })
    }

    fn inherits_point_color(&self) -> bool {
        if self
            .point_shape
            .as_ref()
            .is_some_and(crate::style::PointShape::is_stroke_only)
        {
            matches!(self.point_outline, StyleOverride::Inherited)
                && matches!(self.stroke, StyleOverride::Inherited)
                && !self.mappings.iter().any(|m| {
                    matches!(
                        m.target,
                        MappingTarget::Property(
                            AestheticProperty::StrokePaint | AestheticProperty::PointColor
                        )
                    )
                })
        } else {
            matches!(self.fill, StyleOverride::Inherited)
                && !self.mappings.iter().any(|m| {
                    matches!(
                        m.target,
                        MappingTarget::Property(
                            AestheticProperty::FillPaint | AestheticProperty::PointColor
                        )
                    )
                })
        }
    }

    fn inherited_mappings(
        &self,
        layer: &AuthoredLayer,
        columns: &[crate::data::DataValue],
        coordinates: &[DataRole],
        mappings: &mut Vec<ElementMapping>,
    ) {
        use AestheticProperty as Property;
        use DataRole as Role;
        let stat = layer.stat.as_ref();
        let rank = stat.is_some_and(|stat| stat.rank_spec().is_some());
        let mut inherit = |target: MappingTarget, source: Role| {
            if mappings.iter().any(|m| m.target == target) {
                return;
            }
            let Some(expression) =
                self.inherited_expression(layer, columns, coordinates, target, source)
            else {
                return;
            };
            mappings.push(ElementMapping {
                target,
                expression,
                size: if source == Role::PointSize {
                    layer
                        .point_size
                        .as_ref()
                        .map(|(_, s)| s.clone())
                        .or_else(|| {
                            stat.filter(|s| s.is_count())
                                .map(|_| SizeScale::point_mass())
                        })
                        .map(Box::new)
                } else {
                    None
                },
                color_only: matches!(
                    target,
                    MappingTarget::Property(Property::PointColor | Property::StrokePaint)
                ),
                inherited: true,
            });
        };
        for &role in coordinates {
            inherit(role.into(), role);
        }
        let paint = match self.kind {
            ElementKind::Line { .. } => {
                // An ordinary polyline falls back to hue only without an explicit group.
                let key = if layer.group.is_some() || rank {
                    Role::Group
                } else {
                    Role::Hue
                };
                inherit(Role::Group.into(), key);
                if matches!(self.stroke, StyleOverride::Disabled) {
                    return;
                }
                inherit(Property::LineWidth.into(), Role::LineWidth);
                if !matches!(self.stroke, StyleOverride::Inherited) {
                    return;
                }
                Property::StrokePaint
            }
            ElementKind::Point { .. } => {
                inherit(Role::PointSize.into(), Role::PointSize);
                if !self.inherits_point_color() {
                    return;
                }
                Property::PointColor
            }
            ElementKind::Ribbon { .. } if matches!(self.fill, StyleOverride::Inherited) => {
                Property::FillPaint
            }
            _ => return,
        };
        if layer.point_color.is_some() && paint != Property::FillPaint {
            inherit(paint.into(), Role::PointColor);
        } else if !rank && layer.hue.is_some() {
            inherit(paint.into(), Role::Hue);
        }
    }

    /// Train marker size on a numeric output of this layer's producer.
    #[must_use]
    pub fn point_size(self, expression: MappingExpression, scale: SizeScale) -> Self {
        self.map_mapping(
            MappingTarget::Data(DataRole::PointSize),
            expression,
            Some(Box::new(scale)),
            false,
        )
    }

    /// Set or map the complete fill paint material.
    #[must_use]
    pub fn fill(mut self, fill: impl IntoElementFill) -> Self {
        match fill.into_element_fill() {
            ElementFillRequest::Override(value) => {
                self.remove_property_mapping(AestheticProperty::FillPaint);
                self.remove_property_mapping(AestheticProperty::PointColor);
                self.fill = value;
            }
            ElementFillRequest::Expression(expression) => {
                self.remove_property_mapping(AestheticProperty::PointColor);
                self.fill = StyleOverride::Inherited;
                return self.map_mapping(
                    MappingTarget::Property(AestheticProperty::FillPaint),
                    expression,
                    None,
                    false,
                );
            }
        }
        self
    }

    /// Map a color-valued expression into the fill paint slot.
    #[must_use]
    pub fn fill_color(mut self, color: impl IntoElementPaintColor) -> Self {
        match color.into_element_color() {
            ElementColorRequest::Fixed(color) => {
                self.remove_property_mapping(AestheticProperty::FillPaint);
                self.remove_property_mapping(AestheticProperty::PointColor);
                self.fill = StyleOverride::Set(Paint::Solid(color));
            }
            ElementColorRequest::Expression(expression) => {
                self.remove_property_mapping(AestheticProperty::PointColor);
                self.fill = StyleOverride::Inherited;
                return self.map_mapping(
                    MappingTarget::Property(AestheticProperty::FillPaint),
                    expression,
                    None,
                    true,
                );
            }
        }
        self
    }

    /// Map a color-valued expression into the main stroke paint slot.
    #[must_use]
    pub fn line_color(mut self, color: impl IntoElementPaintColor) -> Self {
        match color.into_element_color() {
            ElementColorRequest::Fixed(color) => {
                self.remove_property_mapping(AestheticProperty::StrokePaint);
                self.set_line_paint(Paint::Solid(color));
            }
            ElementColorRequest::Expression(expression) => {
                return self.map_mapping(
                    MappingTarget::Property(AestheticProperty::StrokePaint),
                    expression,
                    None,
                    true,
                );
            }
        }
        self
    }

    fn set_line_paint(&mut self, paint: Paint) {
        self.stroke = match &self.stroke {
            StyleOverride::Set(stroke) => StyleOverride::Set(stroke.clone().paint(paint)),
            StyleOverride::Disabled | StyleOverride::Inherited => StyleOverride::Set(
                crate::style::Stroke::new(paint, 1.5).expect("valid default stroke"),
            ),
        };
    }

    /// Map a color-valued expression into the point fill slot.
    #[must_use]
    pub fn point_color(mut self, color: impl IntoElementPaintColor) -> Self {
        match color.into_element_color() {
            ElementColorRequest::Fixed(color) => {
                self.remove_property_mapping(AestheticProperty::PointColor);
                self.remove_property_mapping(AestheticProperty::FillPaint);
                self.fill = StyleOverride::Set(Paint::Solid(color));
            }
            ElementColorRequest::Expression(expression) => {
                self.remove_property_mapping(AestheticProperty::FillPaint);
                self.fill = StyleOverride::Inherited;
                return self.map_mapping(
                    MappingTarget::Property(AestheticProperty::PointColor),
                    expression,
                    None,
                    true,
                );
            }
        }
        self
    }

    fn remove_property_mapping(&mut self, property: AestheticProperty) {
        self.mappings
            .retain(|m| m.target != MappingTarget::Property(property));
    }

    pub(crate) fn map_data_role(self, target: DataRole, expression: MappingExpression) -> Self {
        self.map_mapping(MappingTarget::Data(target), expression, None, false)
    }

    fn map_mapping(
        mut self,
        target: MappingTarget,
        expression: MappingExpression,
        size: Option<Box<SizeScale>>,
        color_only: bool,
    ) -> Self {
        if matches!(
            target,
            MappingTarget::Property(AestheticProperty::FillPaint | AestheticProperty::PointColor)
        ) {
            self.fill = StyleOverride::Inherited;
        }
        let next = ElementMapping {
            target,
            expression,
            size,
            color_only,
            inherited: false,
        };
        if let Some(mapping) = self.mappings.iter_mut().find(|m| m.target == target) {
            *mapping = next;
        } else {
            self.mappings.push(next);
        }
        self
    }

    pub(crate) fn has_paint_mapping(&self) -> bool {
        self.mappings
            .iter()
            .any(|m| matches!(m.target, MappingTarget::Property(_)))
    }

    fn coordinate(&self, stat: &Stat, target: DataRole) -> Option<MappingExpression> {
        self.mappings
            .iter()
            .find(|m| m.target == MappingTarget::Data(target))
            .map(|m| m.expression.clone())
            .or_else(|| stat.coordinate(target).map(after_stat))
    }

    fn fields(&self, stat: &Stat) -> Result<Vec<StatField>> {
        let mut fields = Vec::new();
        for role in self
            .required_roles()?
            .iter()
            .copied()
            .chain([DataRole::PointSize, DataRole::Group])
        {
            if let Some(expr) = self.coordinate(stat, role) {
                expr.visit_fields(&mut |field| fields.push(field.clone()));
            }
        }
        for mapping in &self.mappings {
            if matches!(mapping.target, MappingTarget::Property(_)) {
                mapping
                    .expression
                    .visit_fields(&mut |field| fields.push(field.clone()));
            }
        }
        Ok(fields)
    }

    pub(crate) fn uses_intervals(&self) -> bool {
        let mut intervals = false;
        for mapping in &self.mappings {
            mapping
                .expression
                .visit_fields(&mut |field| intervals |= matches!(field, StatField::Interval(_)));
        }
        intervals
    }

    fn mapped_domain(
        &self,
        stat: &Stat,
        result: &StatResult,
    ) -> Result<crate::stats::results::MappedDomain> {
        let mut fields = self.fields(stat)?.into_iter();
        let anchor = fields.next().ok_or_else(|| {
            Error::Data("a statistical mark needs an actual output domain".into())
        })?;
        result.mapped_domain(&anchor, fields)
    }

    fn required_roles(&self) -> Result<&'static [DataRole]> {
        match &self.kind {
            ElementKind::Point { x: None, y: None }
            | ElementKind::Line {
                x: None, y: None, ..
            } => Ok(&[DataRole::X, DataRole::Y]),
            ElementKind::Ribbon {
                x: None,
                lower: None,
                upper: None,
            } => Ok(&[DataRole::X, DataRole::Lower, DataRole::Upper]),
            ElementKind::Crossbar { spec } if !spec.has_inline_data() => Ok(&[
                DataRole::X,
                DataRole::Lower,
                DataRole::Middle,
                DataRole::Upper,
            ]),
            ElementKind::Segment {
                x0: None,
                y0: None,
                x1: None,
                y1: None,
            } => Ok(&[DataRole::X0, DataRole::Y0, DataRole::X1, DataRole::Y1]),
            _ if self.has_paint_mapping() => Err(Error::Data(
                "paint mappings require a point, line or ribbon template".into(),
            )),
            _ => Err(Error::Data(
                "statistical coordinates require a point, line, ribbon or segment template".into(),
            )),
        }
    }
}

fn axis_coordinate(role: DataRole) -> bool {
    matches!(
        role,
        DataRole::X | DataRole::Y | DataRole::X0 | DataRole::Y0 | DataRole::X1 | DataRole::Y1
    )
}

pub(super) fn validate_type(
    target: DataRole,
    output: &value::ValueType,
    field: Option<&StatField>,
) -> Result<()> {
    let axis = matches!(
        output.kind,
        DataValueType::Category
            | DataValueType::RawKeys
            | DataValueType::Date
            | DataValueType::Instant
            | DataValueType::Duration
            | DataValueType::Axis
    );
    if output.numeric() || axis && axis_coordinate(target) {
        return Ok(());
    }
    Err(Error::Data(
        format!(
            "{} cannot use {} field {}",
            target.as_str(),
            output.kind.as_str(),
            field.map_or("expression", StatField::name)
        )
        .into(),
    ))
}

pub(super) fn declared_output<'a>(
    stat: &'a Stat,
    target: DataRole,
    field: &StatField,
) -> Result<&'a crate::stats::StatFieldInfo<()>> {
    stat.outputs()
        .iter()
        .find(|info| &info.field() == field)
        .ok_or_else(|| {
            let available = stat
                .outputs()
                .iter()
                .map(crate::stats::StatFieldInfo::name)
                .collect::<Vec<_>>()
                .join(", ");
            Error::Data(
                format!(
                    "{}: undeclared statistical field {}; declared fields: {available}",
                    target.as_str(),
                    field.name()
                )
                .into(),
            )
        })
}

pub(super) fn declared_paint_output<'a>(
    stat: &'a Stat,
    property: AestheticProperty,
    field: &StatField,
) -> Result<&'a crate::stats::StatFieldInfo<()>> {
    stat.outputs()
        .iter()
        .find(|info| &info.field() == field)
        .ok_or_else(|| {
            let available = stat
                .outputs()
                .iter()
                .map(crate::stats::StatFieldInfo::name)
                .collect::<Vec<_>>()
                .join(", ");
            Error::Data(
                format!(
                    "{}: undeclared statistical field {}; declared fields: {available}",
                    property.as_str(),
                    field.name()
                )
                .into(),
            )
        })
}
impl AuthoredLayer {
    pub(crate) fn validate_mappings(&self, complete: bool) -> Result<()> {
        validation::validate_authored_mappings(self, complete)
    }

    /// Source row editing is only valid for an actual representative.
    pub(crate) fn original_record(&self, row: usize) -> Option<usize> {
        match &self.mapped_result {
            None => Some(row),
            Some(domain) => domain.representative(row),
        }
    }

    /// Inspect measured output types before computing any observations. An
    /// input column with the same role is not necessarily in the same units.
    pub(crate) fn stat_coordinates(&self) -> impl Iterator<Item = (usize, &str, value::ValueType)> {
        self.stat
            .iter()
            .filter(|_| self.visible)
            .flat_map(|producer| {
                self.elements
                    .iter()
                    .filter(|e| e.visible != Some(false))
                    .flat_map(move |element| {
                        element
                            .required_roles()
                            .unwrap_or_default()
                            .iter()
                            .filter_map(move |&role| {
                                let expr = element.coordinate(producer, role)?;
                                let output = expr.output(producer, role).ok()?;
                                let name = match &expr {
                                    MappingExpression::Stat(field) => {
                                        declared_output(producer, role, field).ok()?.name()
                                    }
                                    _ => role.as_str(),
                                };
                                let vertical = matches!(
                                    role,
                                    DataRole::Y
                                        | DataRole::Y0
                                        | DataRole::Y1
                                        | DataRole::Lower
                                        | DataRole::Upper
                                );
                                Some((usize::from(vertical), name, output))
                            })
                    })
            })
    }

    pub(crate) fn stat_axis_kind(
        &self,
        horizontal: bool,
        target: &crate::coordinates::AxisRef,
    ) -> Option<super::overlay::AxisDomainKind> {
        use super::overlay::AxisDomainKind as Kind;
        use crate::coordinates::time::TemporalKind;
        let side = usize::from(!horizontal);
        if !self.uses_axis(side, target).ok()? {
            return None;
        }
        self.stat_coordinates().find_map(|(direction, _, field)| {
            if direction != side {
                return None;
            }
            match field.kind {
                DataValueType::Numeric | DataValueType::Integer => Some(Kind::Numeric),
                DataValueType::Category | DataValueType::RawKeys => {
                    Some(Kind::Categorical { reversed: false })
                }
                DataValueType::Date => Some(Kind::Temporal(TemporalKind::Date)),
                DataValueType::Instant => Some(Kind::Temporal(TemporalKind::Instant)),
                DataValueType::Duration => Some(Kind::Temporal(TemporalKind::Duration)),
                _ => None,
            }
        })
    }

    pub(crate) fn mapped_element(
        &self,
        element: &Element,
        result: &StatResult,
        first: Option<usize>,
        computed: &Computed,
    ) -> Result<Option<Self>> {
        let stat = self.stat.as_ref().expect("statistical mapping");
        let roles = element.required_roles()?;
        let domain = element.mapped_domain(stat, result)?;
        if domain.info().shape() == [0] {
            return Ok(None);
        }
        let count = domain
            .info()
            .shape()
            .first()
            .copied()
            .ok_or_else(|| Error::Data("statistical result has an empty shape".into()))?;
        let mut mapped = self.closed_bindings();
        mapped.name.clone_from(&self.name);
        mapped.stat = None;
        let mut bound = element.try_snapshot()?;
        bound
            .mappings
            .retain(|m| matches!(m.target, MappingTarget::Property(_)));
        mapped.elements.push(bound);
        mapped.paint_columns = computed.paint_columns();
        mapped.source_rows = domain.info().source_rows().cloned();
        mapped.mapped_result = Some(domain);
        mapped.weights = None;
        mapped.sampling_units = None;
        mapped.compare_key = None;
        mapped.overlay_row_mask = None;
        mapped.x = None;
        mapped.y = None;
        mapped.lower = None;
        mapped.middle = None;
        mapped.upper = None;
        mapped.notch_lower = None;
        mapped.notch_upper = None;
        mapped.x0 = None;
        mapped.y0 = None;
        mapped.x1 = None;
        mapped.y1 = None;
        mapped.text = None;
        mapped.arc_radius = None;
        mapped.arc_start = None;
        mapped.arc_end = None;
        if let Some(slots) = result.record_slots() {
            if stat.rank_spec().is_some() {
                // Read the actual grouping key from the same domain as the
                // coordinates. Hue remains available for explicit color use.
                let key = crate::stats::RankField::Group;
                mapped.group = Some(match result.values(key)? {
                    DataPayload::Category(values) => values.clone(),
                    DataPayload::RawKeys(values) => values.to_categories()?,
                    _ => return Err(Error::Data("expected ranked group keys".into())),
                });
                mapped.hue = None;
            } else {
                mapped.bind_record_keys(result, slots)?;
            }
        }
        for &role in roles {
            let field = element
                .coordinate(stat, role)
                .expect("validated coordinate");
            let col = computed.axis(role, result, &field)?;
            if let MappingExpression::Stat(
                f @ StatField::CountPoints(crate::stats::CountPointsField::Prop),
            ) = &field
            {
                mapped.validate_numeric_mapping(
                    role,
                    f.name(),
                    col.as_numeric().expect("numeric share"),
                )?;
            }
            match role {
                DataRole::X => mapped.x = Some(col),
                DataRole::Y => mapped.y = Some(col),
                DataRole::X0 => mapped.x0 = Some(col),
                DataRole::Y0 => mapped.y0 = Some(col),
                DataRole::X1 => mapped.x1 = Some(col),
                DataRole::Y1 => mapped.y1 = Some(col),
                DataRole::Lower => mapped.lower = col.as_numeric().cloned(),
                DataRole::Middle => mapped.middle = col.as_numeric().cloned(),
                DataRole::Upper => mapped.upper = col.as_numeric().cloned(),
                DataRole::NotchLower => mapped.notch_lower = col.as_numeric().cloned(),
                DataRole::NotchUpper => mapped.notch_upper = col.as_numeric().cloned(),
                _ => unreachable!("validated statistical target"),
            }
        }
        // Partition keys are constant over the invocation. No observation-level
        // input may be paired with an output by accidental equality of lengths.
        if let Some(first) = first.filter(|_| mapped.hue.is_some() || mapped.group.is_some()) {
            let keys = crate::data::source::collect_source((0..count).map(|_| Ok(first)))?;
            mapped.hue = self.hue.as_ref().map(|v| v.select(&keys)).transpose()?;
            mapped.group = self.group.as_ref().map(|v| v.select(&keys)).transpose()?;
        }
        mapped.bind_point_size(stat, element, result, computed)?;
        mapped.validate_alignment()?;
        Ok(Some(mapped))
    }

    fn validate_numeric_mapping(
        &self,
        role: DataRole,
        field: &str,
        data: &crate::NumericValues,
    ) -> Result<()> {
        if let Some(row) = data
            .iter()
            .position(|value| value.is_none_or(|n| !n.is_finite()))
        {
            let group = self
                .group
                .as_ref()
                .or(self.hue.as_ref())
                .and_then(|v| v.key_at(row));
            return Err(Error::Data(
                format!(
                    "{}: {} undefined for group {group:?}, result row {row}",
                    role.as_str(),
                    field
                )
                .into(),
            ));
        }
        Ok(())
    }

    fn bind_point_size(
        &mut self,
        stat: &Stat,
        element: &Element,
        result: &StatResult,
        computed: &Computed,
    ) -> Result<()> {
        if let Some(mapping) = element
            .mappings
            .iter()
            .find(|m| m.target == MappingTarget::Data(DataRole::PointSize))
        {
            let field = mapping.stat_field().map_or("expression", StatField::name);
            let numbers = computed.axis(DataRole::PointSize, result, mapping.expression())?;
            let data = numbers
                .as_numeric()
                .ok_or_else(|| Error::Data("point_size requires numeric data".into()))?;
            self.validate_numeric_mapping(DataRole::PointSize, field, data)?;
            let scale = mapping.size_scale().expect("size scale");
            let values = if let Some(target) = scale.get_domain_unit() {
                data.converted(target)?
            } else {
                data.clone()
            };
            self.point_size = Some((values, scale.clone()));
        } else if stat.is_count()
            && matches!(element.kind, ElementKind::Point { .. })
            && self.point_size.is_none()
        {
            let DataPayload::Numeric(mass) =
                result.values(crate::stats::CountPointsField::WeightSum)?
            else {
                unreachable!()
            };
            let max = mass.iter().flatten().fold(0., f64::max);
            let scale = SizeScale::point_mass().domain(0., if max > 0. { max } else { 1. })?;
            self.point_size = Some((mass.clone(), scale));
        }
        Ok(())
    }

    fn bind_record_keys(&mut self, result: &StatResult, slots: &[usize]) -> Result<()> {
        // Preserve the original label projection, even when a panel
        // contains only one of several distinct keys with the same text.
        for keys in [&mut self.hue, &mut self.group].into_iter().flatten() {
            *keys = keys.select(slots)?;
        }
        if let Some(channel) = &mut self.point_color {
            match channel {
                ColorChannel::Numeric { values, .. } => {
                    *values = numeric_result(result, DataRole::PointColor)?;
                }
                ColorChannel::Categorical(values) => {
                    *values = values.select(slots)?;
                }
                ColorChannel::Literal(colors) => {
                    *colors =
                        crate::data::source::collect_source(slots.iter().map(|&i| Ok(colors[i])))?;
                }
                ColorChannel::Components { values, .. } => {
                    for v in values {
                        *v = v.select(slots)?;
                    }
                }
                ColorChannel::Fixed(_) => {}
            }
        }
        if let Some((v, _)) = &mut self.point_size {
            *v = numeric_result(result, DataRole::PointSize)?;
        }
        if let Some((v, _)) = &mut self.line_width {
            *v = numeric_result(result, DataRole::LineWidth)?;
        }
        Ok(())
    }
}

fn numeric_result(result: &StatResult, role: DataRole) -> Result<crate::NumericValues> {
    match result.values(role)? {
        DataPayload::Numeric(values) => Ok(values.clone()),
        _ => Err(Error::Data(
            format!("expected numeric output for {}", role.as_str()).into(),
        )),
    }
}

fn axis_value(result: &StatResult, field: &StatField) -> Result<AxisValues> {
    let (info, payload) = result.column(field)?;
    if let Some(axis) = payload.as_axis() {
        return Ok(axis);
    }
    Ok(match payload {
        DataPayload::Integer(values) => {
            let numbers = crate::data::source::collect_source(
                values
                    .iter()
                    .map(|v| v.map(value::exact_coordinate).transpose()),
            )?;
            let values = crate::NumericValues::nullable(values.name(), numbers);
            AxisValues::Numeric(match info.get_unit() {
                Some(unit) => values.unit(unit)?,
                None => values,
            })
        }
        _ => {
            return Err(Error::Data(
                "statistical field is not an axis column".into(),
            ))
        }
    })
}
