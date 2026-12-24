//! Process-local value mappings, referenced by allocation identity.
use super::value::ValueType;
use super::{AestheticProperty, MappingExpression as Expr, MappingTarget, MappingValue};
use crate::{
    data::{
        source::{collect_source, source_arc},
        DataRole, DataValueType as Kind, RawKey,
    },
    stats::Stat,
    Error, Result,
};
use std::sync::Arc;

type MapFn =
    dyn Fn(&[MappingValue]) -> Result<MappingValue> + Send + Sync + std::panic::RefUnwindSafe;

/// An owned mapping callback. Cloning the handle preserves its identity.
#[derive(Clone)]
pub struct MappingFunction(Arc<MapFn>);
impl std::fmt::Debug for MappingFunction {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("MappingFunction").finish_non_exhaustive()
    }
}
impl PartialEq for MappingFunction {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for MappingFunction {}
impl std::hash::Hash for MappingFunction {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0).cast::<()>(), state);
    }
}

impl MappingFunction {
    pub(super) fn apply(&self, values: &[MappingValue]) -> Result<MappingValue> {
        crate::operation::checkpoint()?;
        let value = (self.0)(values)?;
        crate::operation::checkpoint()?;
        Ok(value)
    }
}
impl Expr {
    /// Apply a callback to the ordered, defined inputs of each result row.
    /// Rows with a missing operand propagate the gap without a call.
    pub fn function(
        inputs: impl IntoIterator<Item = Self>,
        output: impl Into<MappingTarget>,
        function: impl Fn(&[MappingValue]) -> Result<MappingValue>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    ) -> Result<Self> {
        let inputs = collect_source(inputs.into_iter().take(4096).map(Ok))?;
        let expr = Self::Function {
            inputs: inputs.into(),
            output: output.into(),
            function: MappingFunction(source_arc(function)?),
        };
        expr.validate_tree()?;
        Ok(expr)
    }

    /// Inspect the original operands, target and callback without invoking it.
    pub fn get_function(&self) -> Option<(&[Self], MappingTarget, &MappingFunction)> {
        if let Self::Function {
            inputs,
            output,
            function,
        } = self
        {
            Some((inputs, *output, function))
        } else {
            None
        }
    }

    /// Whether the expression contains a process-local mapping callback.
    pub fn has_function(&self) -> bool {
        let mut found = false;
        self.visit(&mut |node| found |= node.get_function().is_some());
        found
    }
}

pub(super) fn declaration(
    stat: &Stat,
    target: DataRole,
    inputs: &[Expr],
    output: MappingTarget,
) -> Result<ValueType> {
    let expected = MappingTarget::Data(target);
    if output != expected {
        return Err(Error::Data(
            format!(
                "mapping function declares {} but is installed on {}",
                output.as_str(),
                expected.as_str()
            )
            .into(),
        ));
    }
    let mut types = inputs.iter().map(|expr| expr.output(stat, target));
    let first = types
        .next()
        .ok_or_else(|| Error::Data("a mapping function needs at least one input".into()))??;
    for ty in types {
        ty?;
    }
    // Resolve physical units before any callback. In the absence of a
    // default coordinate (e.g. a custom table), use the leading operand.
    let ty = if let Some(field) = stat.coordinate(target) {
        let info = super::declared_output(stat, target, &field)?;
        ValueType {
            kind: info.value_type(),
            unit: info.get_unit().cloned(),
        }
    } else {
        first
    };
    Ok(match ty.kind {
        Kind::Date | Kind::Duration | Kind::Instant if super::axis_coordinate(target) => ty,
        Kind::Category | Kind::RawKeys if super::axis_coordinate(target) => {
            ValueType::bare(Kind::RawKeys)
        }
        Kind::Numeric | Kind::Integer => ty,
        _ => ValueType::bare(Kind::Numeric),
    })
}

/// Reject temporal or boolean callback outputs on a paint color mapping.
pub(super) fn paint_declaration(
    stat: &Stat,
    installed: AestheticProperty,
    inputs: &[Expr],
    output: MappingTarget,
) -> Result<ValueType> {
    if !installed.is_paint() {
        return Err(Error::Data(
            format!(
                "{} does not accept a color mapping function",
                installed.as_str()
            )
            .into(),
        ));
    }
    let expected = MappingTarget::Property(installed);
    if output != expected {
        return Err(Error::Data(
            format!(
                "mapping function declares {} but is installed on {}",
                output.as_str(),
                expected.as_str()
            )
            .into(),
        ));
    }
    let mut types = inputs.iter().map(|expr| expr.paint_output(stat, installed));
    let first = types
        .next()
        .ok_or_else(|| Error::Data("a mapping function needs at least one input".into()))??;
    for ty in types {
        ty?;
    }
    match first.kind {
        Kind::Numeric | Kind::Integer => Ok(first),
        Kind::Category | Kind::RawKeys => Ok(ValueType::bare(Kind::RawKeys)),
        other => Err(Error::Data(
            format!(
                "paint mapping function inputs must be numbers or categorical keys, not {}",
                other.as_str()
            )
            .into(),
        )),
    }
}

impl ValueType {
    /// Checking happens before the next row. Keep population-wide consistency
    /// and accept compatible units only via their actual conversion.
    pub(super) fn accept(
        &self,
        value: MappingValue,
        target: MappingTarget,
    ) -> Result<(MappingValue, Kind)> {
        if self.kind == Kind::RawKeys {
            // Numeric and temporal objects on a categorical axis are keys.
            // In particular an integer must never round-trip through f64.
            return Ok((MappingValue::Key(key(value)?), Kind::RawKeys));
        }
        if let (MappingValue::Quantity(q), Some(unit)) = (&value, &self.unit) {
            if q.unit() != unit {
                return Ok((MappingValue::Quantity(q.to(unit)?), Kind::Numeric));
            }
        }
        let actual = value.declaration()?;
        let exact_number = actual.kind == Kind::Integer && self.kind == Kind::Integer;
        if !(actual.kind == self.kind || actual.numeric() && self.numeric())
            || (!exact_number && actual.unit != self.unit)
        {
            return Err(Error::Data(
                format!(
                    "mapping returned {} {:?}; {} expects {} {:?}",
                    actual.kind.as_str(),
                    actual.unit,
                    target.as_str(),
                    self.kind.as_str(),
                    self.unit
                )
                .into(),
            ));
        }
        Ok((value, actual.kind))
    }
}

fn key(value: MappingValue) -> Result<RawKey> {
    use crate::coordinates::AxisValue;
    fn validate(key: &RawKey) -> Result<()> {
        match key {
            RawKey::Float(n) if !n.is_finite() => {
                Err(Error::Data("mapping requires finite numeric keys".into()))
            }
            RawKey::Tuple(parts) => parts.iter().try_for_each(validate),
            RawKey::Interval(v) => {
                validate(v.left())?;
                validate(v.right())
            }
            _ => Ok(()),
        }
    }
    let key = match value {
        MappingValue::Key(key) => key,
        MappingValue::Integer(n) => RawKey::Integer(n),
        MappingValue::Boolean(b) => RawKey::Boolean(b),
        MappingValue::Axis(AxisValue::Numeric(n)) => RawKey::Float(n),
        MappingValue::Axis(AxisValue::Date(d)) => RawKey::Date(d),
        MappingValue::Axis(AxisValue::Instant(t)) => RawKey::Instant(t),
        MappingValue::Axis(AxisValue::Duration(d)) => RawKey::Duration(d),
        MappingValue::Quantity(_) => {
            return Err(Error::Data(
                "a measured quantity is not a category key".into(),
            ))
        }
    };
    validate(&key)?;
    Ok(key)
}
