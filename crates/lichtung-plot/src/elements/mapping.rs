//! Typed selections from a layer's statistical result.

use super::{AuthoredLayer, Element, ElementKind};
use crate::{
    data::{AxisValues, DataPayload, DataRole, DataValueType},
    stats::{Stat, StatField, StatResult},
    Error, Result,
};

/// A typed field selection applied after the layer's statistical operation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MappingExpression {
    /// A column of the layer's actual producer.
    Stat(StatField),
}

/// Select an output by its declaration, independently of input column names.
#[must_use]
pub fn after_stat(field: impl Into<StatField>) -> MappingExpression {
    MappingExpression::Stat(field.into())
}

/// An element's mapping of one coordinate to a producer output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementMapping {
    target: DataRole,
    expression: MappingExpression,
}

impl ElementMapping {
    /// Coordinate populated by the expression.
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
        }
    }
}

macro_rules! setters {
    ($($method:ident => $role:ident),+ $(,)?) => {$(
        #[doc = concat!("Populate `",stringify!($method),"` from a typed expression.")]
        #[must_use]
        pub fn $method(self, expression:MappingExpression) -> Self {
            self.map_coordinate(DataRole::$role,expression)
        }
    )+};
}

impl Element {
    setters!(x=>X, y=>Y, lower=>Lower, upper=>Upper);

    /// Mappings in declaration order. Editing a target replaces it in place.
    pub fn get_mappings(&self) -> &[ElementMapping] {
        &self.mappings
    }

    fn map_coordinate(mut self, target: DataRole, expression: MappingExpression) -> Self {
        if let Some(mapping) = self.mappings.iter_mut().find(|m| m.target == target) {
            mapping.expression = expression;
        } else {
            self.mappings.push(ElementMapping { target, expression });
        }
        self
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
            _ => Err(Error::Data(
                "statistical coordinates require a point, line or ribbon template".into(),
            )),
        }
    }

    fn validate_mappings(&self, stat: &Stat, complete: bool) -> Result<()> {
        let required = self.required_roles()?;
        for mapping in &self.mappings {
            let MappingExpression::Stat(field) = &mapping.expression;
            let target = mapping.target;
            if !required.contains(&target) {
                return Err(Error::Data(
                    format!("{} is not a coordinate of this element", target.as_str()).into(),
                ));
            }
            let output = stat
                .outputs()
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
                })?;
            let numeric = matches!(
                output.value_type(),
                DataValueType::Numeric | DataValueType::Integer
            );
            let axis = matches!(
                output.value_type(),
                DataValueType::Category
                    | DataValueType::RawKeys
                    | DataValueType::Date
                    | DataValueType::Instant
                    | DataValueType::Duration
                    | DataValueType::Axis
            );
            if !(numeric || axis && matches!(target, DataRole::X | DataRole::Y)) {
                return Err(Error::Data(
                    format!(
                        "{} cannot use {} field {}",
                        target.as_str(),
                        output.value_type().as_str(),
                        field.name()
                    )
                    .into(),
                ));
            }
        }
        if complete {
            for &role in required {
                if !self.mappings.iter().any(|m| m.target == role) {
                    return Err(Error::Data(
                        format!(
                            "statistical element requires an output mapping for {}",
                            role.as_str()
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }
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

    /// Inspect measured output types before computing any observations. An
    /// input column with the same role is not necessarily in the same units.
    pub(crate) fn stat_coordinates(
        &self,
    ) -> impl Iterator<Item = (usize, &crate::stats::StatFieldInfo<()>)> {
        self.stat
            .iter()
            .filter(|_| self.visible)
            .flat_map(|producer| {
                self.elements
                    .iter()
                    .filter(|element| element.visible != Some(false))
                    .flat_map(|element| &element.mappings)
                    .filter_map(move |mapping| {
                        let field = mapping.stat_field()?;
                        let output = producer
                            .outputs()
                            .iter()
                            .find(|info| &info.field() == field)?;
                        Some((usize::from(mapping.target != DataRole::X), output))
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
        self.stat_coordinates().find_map(|(direction, field)| {
            if direction != side {
                return None;
            }
            match field.value_type() {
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
        first: usize,
    ) -> Result<Self> {
        let mut mapped = self.closed_bindings();
        mapped.name.clone_from(&self.name);
        mapped.stat = None;
        let mut bound = element.try_snapshot()?;
        bound.mappings.clear();
        mapped.elements.push(bound);
        mapped.source_rows = None;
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
        for mapping in &element.mappings {
            let MappingExpression::Stat(field) = &mapping.expression;
            let col = axis_value(result.values(field)?)?;
            match mapping.target {
                DataRole::X => mapped.x = Some(col),
                DataRole::Y => mapped.y = Some(col),
                DataRole::Lower => mapped.lower = col.as_numeric().cloned(),
                DataRole::Upper => mapped.upper = col.as_numeric().cloned(),
                _ => unreachable!("validated statistical target"),
            }
        }
        // Partition keys are constant over the invocation. No observation-level
        // input may be paired with an output by accidental equality of lengths.
        let count = mapped.x.as_ref().expect("validated x mapping").len();
        if mapped.hue.is_some() || mapped.group.is_some() {
            let keys = crate::data::source::collect_source((0..count).map(|_| Ok(first)))?;
            mapped.hue = self.hue.as_ref().map(|v| v.select(&keys)).transpose()?;
            mapped.group = self.group.as_ref().map(|v| v.select(&keys)).transpose()?;
        }
        mapped.validate_alignment()?;
        Ok(mapped)
    }
}

fn axis_value(payload: &DataPayload) -> Result<AxisValues> {
    Ok(match payload {
        DataPayload::Axis(values) => values.clone(),
        DataPayload::Numeric(values) => AxisValues::Numeric(values.clone()),
        DataPayload::Category(values) => AxisValues::Category(values.clone()),
        DataPayload::RawKeys(values) => AxisValues::Keys(values.clone()),
        DataPayload::Date(values) => AxisValues::Date(values.clone()),
        DataPayload::Instant(values) => AxisValues::Instant(values.clone()),
        DataPayload::Duration(values) => AxisValues::Duration(values.clone()),
        DataPayload::Integer(values) => {
            let numbers = crate::data::source::collect_source(values.iter().map(|value| {
                value
                    .map(|n| {
                        let integer = n.to_i128().ok_or_else(precision_error)?;
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "only exactly representable coordinates are accepted"
                        )]
                        let number = integer as f64;
                        if num_traits::ToPrimitive::to_i128(&number) != Some(integer) {
                            return Err(precision_error());
                        }
                        Ok(number)
                    })
                    .transpose()
            }))?;
            AxisValues::Numeric(crate::NumericValues::nullable(values.name(), numbers))
        }
        _ => {
            return Err(Error::Data(
                "statistical field is not an axis column".into(),
            ))
        }
    })
}

fn precision_error() -> Error {
    Error::Data("statistical integer coordinate cannot be represented exactly as f64".into())
}
