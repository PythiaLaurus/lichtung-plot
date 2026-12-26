//! Logical requirements carried by numeric roles. An observation restricts
//! replacement metadata but never supplies a unit for bare measurements.

use std::{collections::HashSet, sync::Arc};

use toml_edit::{InlineTable, TableLike};

use crate::{
    data::{BindingSelector, RawKey},
    layout::AuthoredAxisSpec,
    spec::PlotKind,
    units::{Equivalency, IntoUnit, Unit, UnitTarget},
    NumericValues, Result,
};

use super::{
    codec::invalid,
    columns::ColumnOption,
    declaration::{BindingRequirement, BindingValueType},
    schema::Schema,
    units::{decode_unit, encode_unit},
};

pub(super) fn column_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("ColumnUnits", |ctx| ColumnOption::Unit.schema(ctx))
}

pub(super) fn declared_columns<K: Into<BindingSelector>, U: IntoUnit>(
    entries: impl IntoIterator<Item = (K, U)>,
) -> Result<Vec<(BindingSelector, Unit)>> {
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .map(|(key, unit)| {
            let selector = key.into();
            ColumnOption::Unit.check(&mut seen, &selector)?;
            let unit = unit
                .into_unit()
                .map_err(|e| e.with_prefix(&format!("column {selector:?}")))?;
            Ok((selector, unit))
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
pub(super) struct Measurements {
    source: Option<Unit>,
    target: Option<UnitTarget>,
    equivalency: Option<Equivalency>,
    // Secondary positions may be authored in a compatible unit of their
    // own. A bare endpoint or contribution inherits its role's reference.
    auxiliary: bool,
    // Distribution height target may belong to a post-fill share or
    // post-Jacobian inverse unit rather than the raw supplied density input.
    derived_target: bool,
    observed: Option<Unit>,
    columns: Vec<(BindingSelector, Unit)>,
}

impl Measurements {
    pub(super) fn read(fields: &dyn TableLike) -> Result<Option<Arc<Self>>> {
        match (
            fields.get("observed_unit"),
            fields.get("observed_column_units"),
        ) {
            (None, None) => Ok(None),
            (Some(unit), None) => Ok(Some(Arc::new(Self {
                observed: Some(decode_unit(unit)?),
                ..Self::default()
            }))),
            (None, Some(units)) => {
                let columns = ColumnOption::Unit.read(units, decode_unit)?;
                if columns.is_empty()
                    || columns
                        .iter()
                        .any(|(s, _)| matches!(s, BindingSelector::Index(i) if *i < 0))
                {
                    return Err(invalid(
                        "observed_column_units requires original keys or nonnegative positions",
                    ));
                }
                Ok(Some(Arc::new(Self {
                    columns,
                    ..Self::default()
                })))
            }
            _ => Err(invalid("conflicting unit observations for one role")),
        }
    }

    pub(super) fn encode(&self, fields: &mut InlineTable) -> Result<()> {
        if let Some(unit) = &self.observed {
            fields.insert("observed_unit", encode_unit(unit)?);
        }
        if !self.columns.is_empty() {
            let mut columns = toml_edit::Array::new();
            for (selector, unit) in &self.columns {
                columns.push(ColumnOption::Unit.record(selector, encode_unit(unit)?));
            }
            fields.insert("observed_column_units", columns.into());
        }
        Ok(())
    }

    pub(super) fn check(&self, actual: Option<&Unit>, column: Option<&Unit>) -> Result<()> {
        if let Some(source) = &self.source {
            if let Some(actual) = actual {
                if self.auxiliary {
                    actual.converter_to(source)?;
                } else if !actual.accepts_declaration(source) {
                    return Err(invalid(format!(
                        "declared source unit {} conflicts with column unit {}",
                        source.expression(),
                        actual.expression()
                    )));
                }
            }
            return Ok(());
        }
        if let Some(previous) = column.or(self.observed.as_ref()) {
            let actual = actual.ok_or_else(|| invalid(format!(
                "replacement requires source unit metadata compatible with {}; supply column_units or declare a source unit",
                previous.expression()
            )))?;
            actual.converter_to(previous)?;
        }
        if !self.derived_target {
            if let (Some(actual), Some(target)) = (
                actual,
                self.target.as_ref().and_then(UnitTarget::fixed_unit),
            ) {
                // A replacement has to remain an observation of the captured
                // physical quantity. Only the separate display conversion may
                // use the axis's explicit relation.
                actual.converter_in(target, self.equivalency)?;
            }
        }
        Ok(())
    }

    pub(super) fn check_columns(
        &self,
        columns: &[NumericValues],
        keys: &[RawKey],
        indices: Option<&[usize]>,
    ) -> Result<()> {
        let mut by_key = std::collections::HashMap::new();
        let mut by_index = std::collections::HashMap::new();
        for (selector, unit) in &self.columns {
            match selector {
                BindingSelector::Key(key) => {
                    by_key.insert(key, unit);
                }
                BindingSelector::Index(index) => {
                    by_index.insert(
                        usize::try_from(*index).expect("nonnegative observed index"),
                        unit,
                    );
                }
                _ => unreachable!("single column observation"),
            }
        }
        for (i, (column, key)) in columns.iter().zip(keys).enumerate() {
            let position = indices.and_then(|v| v.get(i)).copied().unwrap_or(i);
            let observed = match (by_key.get(key), by_index.get(&position)) {
                (Some(_), Some(_)) => {
                    return Err(invalid(format!("duplicate unit observations for {key:?}")))
                }
                (unit, index) => unit.or(index).copied(),
            };
            self.check(column.get_unit(), observed)
                .map_err(|e| e.with_prefix(&format!("column {key:?}")))?;
        }
        Ok(())
    }
}

impl BindingRequirement {
    /// Explicit source declaration on the owning axis or channel. Bare values use this
    /// representation; supplied metadata must agree with it.
    pub fn source_unit(&self) -> Option<&Unit> {
        self.reference.measurements.as_ref()?.source.as_ref()
    }

    /// Authored display target, independent of the supplied magnitudes.
    pub fn target_unit(&self) -> Option<&UnitTarget> {
        self.reference.measurements.as_ref()?.target.as_ref()
    }

    /// Relation selected for display on this role's owning axis or channel.
    pub fn equivalency(&self) -> Option<Equivalency> {
        self.reference.measurements.as_ref()?.equivalency
    }

    /// Unit observed on a homogeneous input at capture. Without an explicit
    /// source, replacement data must supply compatible metadata.
    pub fn observed_unit(&self) -> Option<&Unit> {
        self.reference.measurements.as_ref()?.observed.as_ref()
    }

    /// Observed units of independent or mixed columns in selection order.
    /// Keys and positional indices retain their distinct identities.
    pub fn observed_column_units(&self) -> &[(BindingSelector, Unit)] {
        self.reference
            .measurements
            .as_ref()
            .map_or(&[], |m| &m.columns)
    }

    /// Record the authored policy for binding inspection. Replacement checks
    /// still require the original physical quantity independently of display.
    pub(crate) fn set_scale_target(&mut self, target: &UnitTarget, relation: Option<Equivalency>) {
        let policy = Arc::make_mut(self.reference.measurements.get_or_insert_with(Arc::default));
        policy.target = Some(target.clone());
        policy.equivalency = relation;
    }

    pub(super) fn declare_scale_unit(&mut self, unit: &Unit) -> Result<()> {
        let policy = Arc::make_mut(self.reference.measurements.get_or_insert_with(Arc::default));
        if policy
            .observed
            .as_ref()
            .is_some_and(|u| !u.same_representation(unit))
        {
            return Err(invalid(
                "scale source unit conflicts with observed column unit",
            ));
        }
        policy.source = Some(unit.clone());
        policy.observed = None;
        Ok(())
    }

    pub(super) fn set_measurement_axis(
        &mut self,
        kind: Option<PlotKind>,
        axis: Option<&AuthoredAxisSpec>,
        key: &str,
    ) -> Result<()> {
        let measurements = &mut self.reference.measurements;
        if !matches!(
            self.value_type,
            BindingValueType::Numeric | BindingValueType::NumericVariables
        ) {
            if measurements.is_some() {
                return Err(invalid("unit observations require a numeric input"));
            }
            return Ok(());
        }
        let collection = self.value_type == BindingValueType::NumericVariables
            || matches!(
                self.reference.scope,
                Some(super::resolve::ValueScope::Cells | super::resolve::ValueScope::Wide)
            );
        if !collection && measurements.as_ref().is_some_and(|m| !m.columns.is_empty()) {
            return Err(invalid("observed_column_units requires a collection"));
        }
        if let Some(units) = axis.and_then(|axis| axis.units.as_deref()) {
            let policy = Arc::make_mut(measurements.get_or_insert_with(Arc::default));
            let difference = (kind == Some(PlotKind::Waterfall)
                && matches!(key, "deltas" | "value"))
                || (matches!(kind, Some(PlotKind::Bar | PlotKind::HorizontalBar))
                    && matches!(key, "heights" | "error_minus" | "error_plus"));
            policy.auxiliary = matches!(key, "lower" | "upper" | "right" | "deltas")
                || (kind == Some(PlotKind::Waterfall) && key == "baseline")
                || difference;
            policy.auxiliary |= kind == Some(PlotKind::PartialDependence)
                && matches!(key, "rug_values" | "average");
            // A dependence target may be an interval unit; the inputs remain points.
            policy.derived_target = key == "density"
                || kind == Some(PlotKind::PartialDependence)
                    && matches!(key, "individual" | "average");
            if difference {
                policy.source = units.source.as_ref().map(Unit::difference).transpose()?;
                policy.target = match &units.target {
                    Some(UnitTarget::Fixed(target)) => {
                        Some(UnitTarget::Fixed(target.difference()?))
                    }
                    other => other.clone(),
                };
            } else {
                policy.source.clone_from(&units.source);
                policy.target.clone_from(&units.target);
                policy.equivalency = units.equivalency;
            }
        }
        Ok(())
    }
}

/// Axis ownership in producer order. Auxiliary columns (e.g. colour) and
/// independent Matrix variables do not acquire either coordinate's source.
pub(super) fn input_axis(kind: PlotKind, key: &str) -> Option<usize> {
    use PlotKind as P;
    match (kind, key) {
        (P::HorizontalBar, "heights" | "estimates" | "error_minus" | "error_plus")
        | (P::PartialDependence, "grid" | "rug_values")
        | (_, "x")
        | (P::Density | P::Ecdf | P::Histogram, "values")
        | (P::PointInterval | P::Forest | P::Coefficient, "estimate" | "lower" | "upper")
        | (P::HorizontalBar | P::StackedHorizontalBar | P::Beeswarm, "value" | "lower" | "upper")
        | (P::Waterfall, "deltas" | "value" | "baseline")
        | (P::StageFunnel, "value")
        | (P::Ridgeline, "value" | "coordinate")
        | (P::Dumbbell, "left" | "right") => Some(0),
        (P::Bar, "heights" | "estimates" | "error_minus" | "error_plus")
        | (P::PartialDependence, "individual" | "average")
        | (_, "y")
        | (P::Density, "density")
        | (P::Stackplot, "value" | "thickness")
        | (P::Bar | P::StackedBar | P::Boxplot | P::Violin, "value" | "lower" | "upper")
        | (P::Interaction, "estimate" | "lower" | "upper")
        | (P::Raincloud | P::Qq, "values") => Some(1),
        _ => None,
    }
}
