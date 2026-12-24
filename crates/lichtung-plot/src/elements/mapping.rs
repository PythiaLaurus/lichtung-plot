//! Typed selections from a layer's statistical result.

use super::{AuthoredLayer, Element, ElementKind};
use crate::scales::{ColorChannel, SizeScale};
use crate::{
    data::{AxisValues, DataPayload, DataRole, DataValueType},
    stats::{Stat, StatField, StatResult},
    Error, Result,
};

mod expression;
mod function;
pub use function::{MappingFunction, MappingTarget};
mod project;
mod value;
pub(crate) use project::{project_mappings, Computed, MappingTable};
use std::sync::Arc;
pub use value::{MappingOp, MappingValue};

/// A typed expression evaluated on one domain of a statistical result.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum MappingExpression {
    /// A column of the layer's actual producer.
    Stat(StatField),
    /// A fixed typed operand.
    Literal(MappingValue),
    /// Arithmetic over aligned values.
    Binary {
        /// Operation in the represented units.
        op: MappingOp,
        /// Left operand.
        left: Arc<Self>,
        /// Right operand.
        right: Arc<Self>,
    },
    /// A process-local mapping evaluated on aligned cells.
    Function {
        /// Ordered inputs on the same domain.
        inputs: Arc<[Self]>,
        /// The mark slot for which the function was declared.
        output: MappingTarget,
        /// Shared function identity, retained across snapshots.
        function: MappingFunction,
    },
    /// Ratio to the observed maximum.
    NormalizeMax {
        /// Unnormalized expression.
        value: Arc<Self>,
        /// Keys defining a shared maximum.
        scope: crate::stats::DistributionScope,
    },
}

/// Select an output by its declaration, independently of input column names.
#[must_use]
pub fn after_stat(field: impl Into<StatField>) -> MappingExpression {
    MappingExpression::Stat(field.into())
}

/// An element's mapping of one coordinate to a producer output.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementMapping {
    target: DataRole,
    expression: MappingExpression,
    size: Option<Box<SizeScale>>,
}

impl ElementMapping {
    /// Point-size scale supplied with an explicit size mapping.
    pub fn size_scale(&self) -> Option<&SizeScale> {
        self.size.as_deref()
    }

    /// Role populated by the expression.
    pub const fn target(&self) -> DataRole {
        self.target
    }

    /// The expression supplied to the coordinate setter.
    pub const fn expression(&self) -> &MappingExpression {
        &self.expression
    }

    /// Field identity used by a direct statistical mapping.
    pub const fn stat_field(&self) -> Option<&StatField> {
        match &self.expression {
            MappingExpression::Stat(field) => Some(field),
            _ => None,
        }
    }
}

macro_rules! setters {
    ($($method:ident => $role:ident),+ $(,)?) => {$(
        #[doc = concat!("Populate `",stringify!($method),"` from a typed expression.")]
        #[must_use]
        pub fn $method(self, expression:MappingExpression) -> Self {
            self.map_role(DataRole::$role,expression,None)
        }
    )+};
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
        self.map_role(DataRole::Group, expression, None)
    }
}

impl Element {
    setters!(x=>X, y=>Y, lower=>Lower, upper=>Upper);

    /// Mappings in declaration order. Editing a target replaces it in place.
    pub fn get_mappings(&self) -> &[ElementMapping] {
        &self.mappings
    }

    /// Train marker size on a numeric output of this layer's producer.
    #[must_use]
    pub fn point_size(self, expression: MappingExpression, scale: SizeScale) -> Self {
        self.map_role(DataRole::PointSize, expression, Some(Box::new(scale)))
    }

    pub(crate) fn map_role(
        mut self,
        target: DataRole,
        expression: MappingExpression,
        size: Option<Box<SizeScale>>,
    ) -> Self {
        let next = ElementMapping {
            target,
            expression,
            size,
        };
        if let Some(mapping) = self.mappings.iter_mut().find(|m| m.target == target) {
            *mapping = next;
        } else {
            self.mappings.push(next);
        }
        self
    }

    fn coordinate(&self, stat: &Stat, target: DataRole) -> Option<MappingExpression> {
        self.mappings
            .iter()
            .find(|m| m.target == target)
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
            ElementKind::Point { x: None, y: None } | ElementKind::Line { x: None, y: None } => {
                Ok(&[DataRole::X, DataRole::Y])
            }
            ElementKind::Ribbon {
                x: None,
                lower: None,
                upper: None,
            } => Ok(&[DataRole::X, DataRole::Lower, DataRole::Upper]),
            ElementKind::Segment {
                x0: None,
                y0: None,
                x1: None,
                y1: None,
            } => Ok(&[DataRole::X0, DataRole::Y0, DataRole::X1, DataRole::Y1]),
            _ => Err(Error::Data(
                "statistical coordinates require a point, line, ribbon or segment template".into(),
            )),
        }
    }

    fn validate_mappings(&self, stat: &Stat, complete: bool) -> Result<()> {
        let required = self.required_roles()?;
        for mapping in &self.mappings {
            let target = mapping.target;
            let expr = mapping.expression();
            expr.validate_tree()?;
            if target == DataRole::Group {
                if !matches!(self.kind, ElementKind::Line { .. })
                    || !matches!(
                        mapping.stat_field(),
                        Some(StatField::Rank(crate::stats::RankField::Group))
                    )
                    || stat.coordinate(target).as_ref() != mapping.stat_field()
                {
                    return Err(Error::Data(
                        "a ranked line connects records by RankField::Group".into(),
                    ));
                }
                continue;
            }
            let size =
                target == DataRole::PointSize && matches!(self.kind, ElementKind::Point { .. });
            if !size && !required.contains(&target) {
                return Err(Error::Data(
                    format!("{} is not a coordinate of this element", target.as_str()).into(),
                ));
            }
            // Some declarations depend on original columns which can still
            // be bound on a detached layer. Validate all other leaves now.
            let mut unresolved = false;
            let mut seen = Vec::new();
            expr.visit_fields(&mut |field| seen.push(field.clone()));
            for field in &seen {
                if !complete && stat.may_bind(field) {
                    unresolved = true;
                    continue;
                }
                let output = declared_output(stat, target, field)?;
                unresolved |= !complete && output.value_type() == DataValueType::Axis;
            }
            if !unresolved && (complete || mapping.stat_field().is_some()) {
                validate_type(target, &expr.output(stat, target)?, mapping.stat_field())?;
            }
        }
        let fields = self.fields(stat)?;
        if self.uses_intervals() {
            if !matches!(
                self.kind,
                ElementKind::Ribbon { .. } | ElementKind::Segment { .. }
            ) {
                return Err(Error::Data(
                    "interval fields require a ribbon or segment".into(),
                ));
            }
            if fields
                .iter()
                .any(|field| !matches!(field, StatField::Interval(_)))
            {
                return Err(Error::Data("after_stat: summary and interval fields belong to different result domains; use separate marks".into()));
            }
        }
        if complete {
            for &role in required {
                if self.coordinate(stat, role).is_none() {
                    return Err(Error::Data(
                        format!(
                            "statistical element requires an output mapping for {}",
                            role.as_str()
                        )
                        .into(),
                    ));
                }
            }
            if fields.is_empty() {
                return Err(Error::Data(
                    "a statistical mark needs an actual output domain".into(),
                ));
            }
        }
        Ok(())
    }
}

fn axis_coordinate(role: DataRole) -> bool {
    matches!(
        role,
        DataRole::X | DataRole::Y | DataRole::X0 | DataRole::Y0 | DataRole::X1 | DataRole::Y1
    )
}

fn validate_type(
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

fn declared_output<'a>(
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

impl AuthoredLayer {
    pub(crate) fn validate_mappings(&self, complete: bool) -> Result<()> {
        if let Some(stat) = &self.stat {
            for element in &self.elements {
                element.validate_mappings(stat, complete)?;
            }
        } else if super::ops::authored_declarations(&self.elements).any(|e| !e.mappings.is_empty())
        {
            return Err(Error::Data(
                "after_stat requires a statistical producer on this layer".into(),
            ));
        }
        Ok(())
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
        bound.mappings.clear();
        mapped.elements.push(bound);
        mapped.source_rows = domain.info().source_rows().cloned();
        mapped.mapped_result = Some(domain);
        mapped.weights = None;
        mapped.sampling_units = None;
        mapped.compare_key = None;
        mapped.overlay_row_mask = None;
        mapped.x = None;
        mapped.y = None;
        mapped.lower = None;
        mapped.upper = None;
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
                DataRole::Upper => mapped.upper = col.as_numeric().cloned(),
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
            .find(|m| m.target == DataRole::PointSize)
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
            let scale = SizeScale::area(0., SizeScale::default().radius_range().1)?
                .domain(0., if max > 0. { max } else { 1. })?;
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
