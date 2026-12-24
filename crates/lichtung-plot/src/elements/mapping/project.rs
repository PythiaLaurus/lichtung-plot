//! Project expressions over one layer occurrence. Direct selections preserve
//! their native columns; intermediate scalars never enter the result table.
use super::{
    value::{Arithmetic, ValueType},
    AestheticProperty, AuthoredLayer, MappingExpression as Expr, MappingOp, MappingTarget,
    MappingValue as Scalar, PaintLeaf,
};
use crate::{
    coordinates::AxisValue,
    data::{
        source::{collect_source, push_source},
        AxisValues, DataPayload, DataRole, DataValueType as Kind, DateValues, DurationUnit,
        DurationValues, TimeValues,
    },
    stats::{DistributionScope, Partition, PopulationKeys, StatField, StatResult},
    Error, NumericValues, Result,
};
use std::collections::HashMap;

pub(crate) struct MappingTable<'a> {
    pub(crate) result: &'a StatResult,
    pub(crate) first: Option<usize>,
    pub(crate) keys: &'a PopulationKeys<'a>,
}

/// Computed columns for one mark on one table. A direct selection needs no
/// scratch column and is bound directly to the producer in `mapped_element`.
#[derive(Default)]
pub(crate) struct Computed {
    axes: Vec<(DataRole, AxisValues)>,
    paints: Vec<(AestheticProperty, Vec<Option<AxisValues>>)>,
}

impl Computed {
    pub(super) fn axis(
        &self,
        role: DataRole,
        result: &StatResult,
        expression: &Expr,
    ) -> Result<AxisValues> {
        if let Expr::Stat(field) = expression {
            return super::axis_value(result, field);
        }
        self.axes
            .iter()
            .find(|(r, _)| *r == role)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| {
                Error::Data(format!("missing computed {} mapping", role.as_str()).into())
            })
    }

    pub(crate) fn paint_columns(&self) -> HashMap<AestheticProperty, Vec<Option<AxisValues>>> {
        self.paints.iter().cloned().collect()
    }
}

pub(crate) fn project_mappings(
    layer: &AuthoredLayer,
    tables: &[MappingTable<'_>],
) -> Result<Vec<Vec<Computed>>> {
    let stat = layer.stat.as_ref().expect("statistical projection");
    let mut output = collect_source(tables.iter().map(|_| Ok(Vec::new())))?;
    if tables.is_empty() || !layer.has_computed_mappings() {
        return Ok(output);
    }
    for element in &layer.elements {
        if element.visible == Some(false) {
            continue;
        }
        let lengths = collect_source(
            tables
                .iter()
                .map(|t| Ok(element.mapped_domain(stat, t.result)?.info().shape()[0])),
        )?;
        let batch = Batch {
            stat,
            tables,
            lengths,
        };
        for marks in &mut output {
            push_source(marks, Computed::default())?;
        }
        for mapping in &element.mappings {
            match mapping.target() {
                MappingTarget::Data(target) => {
                    if matches!(mapping.expression(), Expr::Stat(_)) {
                        continue;
                    }
                    let column = batch
                        .evaluate(mapping.expression())
                        .map_err(|e| e.with_prefix(target.as_str()))?;
                    for (marks, values) in output.iter_mut().zip(column.values) {
                        let axis = axis(MappingTarget::Data(target), &column.ty, values)?;
                        push_source(&mut marks.last_mut().expect("mark").axes, (target, axis))?;
                    }
                }
                MappingTarget::Property(property) => {
                    let mut leaves = Vec::new();
                    super::collect_paint_leaves(mapping.expression(), &mut leaves);
                    let mut pending = Vec::new();
                    for (index, leaf) in leaves.iter().enumerate() {
                        match leaf {
                            PaintLeaf::Input(_) => {}
                            PaintLeaf::Stat(field) => {
                                pending.push((index, Expr::Stat((*field).clone())));
                            }
                            PaintLeaf::Derived(expression) => {
                                pending.push((index, (*expression).clone()));
                            }
                        }
                    }
                    if pending.is_empty() {
                        continue;
                    }
                    for marks in &mut output {
                        push_source(
                            &mut marks.last_mut().expect("mark").paints,
                            (property, vec![None; leaves.len()]),
                        )?;
                    }
                    for (leaf_index, expression) in pending {
                        crate::operation::checkpoint()?;
                        let column = batch
                            .evaluate(&expression)
                            .map_err(|e| e.with_prefix(property.as_str()))?;
                        for (marks, values) in output.iter_mut().zip(column.values) {
                            let values =
                                axis(MappingTarget::Property(property), &column.ty, values)?;
                            let computed = marks.last_mut().expect("mark");
                            let entry = computed
                                .paints
                                .iter_mut()
                                .find(|(target, _)| *target == property)
                                .expect("paint column entry");
                            entry.1[leaf_index] = Some(values);
                        }
                    }
                }
            }
        }
    }
    Ok(output)
}

impl AuthoredLayer {
    /// Resolve names and aliases before invoking an estimator, even when
    /// the selected panel ultimately contains no observations.
    pub(crate) fn validate_mapping_scopes(&self, keys: &PopulationKeys<'_>) -> Result<()> {
        for element in self.elements.iter().filter(|el| el.visible != Some(false)) {
            for mapping in &element.mappings {
                let mut valid = Ok(());
                mapping.expression().visit(&mut |node| {
                    if let Expr::NormalizeMax { scope, .. } = node {
                        if valid.is_ok() {
                            valid = keys.resolve(scope).map(|_| ());
                        }
                    }
                });
                valid.map_err(|e| e.with_prefix(mapping.target().as_str()))?;
            }
        }
        Ok(())
    }

    pub(crate) fn has_computed_mappings(&self) -> bool {
        self.elements.iter().any(|e| {
            e.visible != Some(false)
                && e.mappings.iter().any(|m| match m.target() {
                    MappingTarget::Data(_) => !matches!(m.expression(), Expr::Stat(_)),
                    MappingTarget::Property(_) => {
                        super::expression::paint_has_projected_leaves(m.expression())
                    }
                })
        })
    }
}

type Values = Vec<Option<Scalar>>;
struct Column {
    ty: ValueType,
    values: Vec<Values>,
}

struct Batch<'a> {
    stat: &'a crate::stats::Stat,
    tables: &'a [MappingTable<'a>],
    lengths: Vec<usize>,
}

impl Batch<'_> {
    fn evaluate(&self, expr: &Expr) -> Result<Column> {
        crate::operation::checkpoint()?;
        match expr {
            Expr::Stat(field) => self.read(field),
            Expr::Function {
                inputs,
                output,
                function,
            } => self.function(inputs, *output, function),
            Expr::Literal(value) => Ok(Column {
                ty: value.declaration()?,
                values: collect_source(
                    self.lengths
                        .iter()
                        .map(|&n| collect_source((0..n).map(|_| Ok(Some(value.clone()))))),
                )?,
            }),
            Expr::Binary { op, left, right } => {
                let mut left = self.evaluate(left)?;
                let right = self.evaluate(right)?;
                let plan = Arithmetic::new(*op, &left.ty, &right.ty)?;
                for (values, other) in left.values.iter_mut().zip(right.values) {
                    for (row, (a, b)) in values.iter_mut().zip(other).enumerate() {
                        crate::operation::check()?;
                        *a = match (a.as_ref(), b) {
                            (Some(a), Some(b)) => Some(plan.apply(a, &b).map_err(|e| {
                                e.with_prefix(&format!("{} at result row {row}", op.as_str()))
                            })?),
                            _ => None,
                        };
                    }
                }
                left.ty = plan.output;
                Ok(left)
            }
            Expr::NormalizeMax { value, scope } => {
                let mut column = self.evaluate(value)?;
                column.normalize(self.tables, scope)?;
                Ok(column)
            }
            Expr::Input(_)
            | Expr::Property(_)
            | Expr::WithAlpha { .. }
            | Expr::Mix { .. }
            | Expr::Stage { .. } => Err(Error::Data(
                "nested paint-stage expression was not evaluated at its own stage".into(),
            )),
        }
    }

    fn function(
        &self,
        inputs: &[Expr],
        output: MappingTarget,
        function: &super::MappingFunction,
    ) -> Result<Column> {
        let ty = match output {
            MappingTarget::Data(role) => {
                super::function::declaration(self.stat, role, inputs, output)?
            }
            MappingTarget::Property(property) => {
                super::function::paint_declaration(self.stat, property, inputs, output)?
            }
        };
        let columns = collect_source(inputs.iter().map(|input| self.evaluate(input)))?;
        let mut args = Vec::new();
        crate::data::source::reserve_source(&mut args, columns.len())?;
        let mut returned = None;
        let values = collect_source(self.lengths.iter().enumerate().map(|(index, &n)| {
            collect_source((0..n).map(|row| {
                args.clear();
                for column in &columns {
                    let Some(value) = &column.values[index][row] else {
                        return Ok(None);
                    };
                    args.push(value.argument(&column.ty)?);
                }
                let (value, kind) = function
                    .apply(&args)
                    .and_then(|value| ty.accept(value, output))
                    .map_err(|e| e.with_prefix(&format!("mapping at result row {row}")))?;
                if returned
                    .replace(kind)
                    .is_some_and(|previous| previous != kind)
                {
                    return Err(Error::Data(
                        format!("mapping result type changed at result row {row}").into(),
                    ));
                }
                Ok(Some(value))
            }))
        }))?;
        Ok(Column {
            ty: ValueType {
                kind: returned.unwrap_or(ty.kind),
                ..ty
            },
            values,
        })
    }

    fn read(&self, field: &StatField) -> Result<Column> {
        let (info, _) = self.tables[0].result.column(field)?;
        let ty = ValueType {
            kind: info.value_type(),
            unit: info.get_unit().cloned(),
        };
        let values = collect_source(self.tables.iter().zip(&self.lengths).map(
            |(table, &length)| {
                let (info, data) = table.result.column(field)?;
                if info.value_type() != ty.kind || info.get_unit() != ty.unit.as_ref() {
                    return Err(Error::Data(
                        "statistical field changes type or unit between groups".into(),
                    ));
                }
                collect_source((0..length).map(|row| {
                    let value = match data {
                        DataPayload::Boolean(v) => v.get(row).flatten().map(Scalar::Boolean),
                        DataPayload::Category(v) => v.key_at(row).map(Scalar::Key),
                        DataPayload::RawKeys(v) => v.get(row).flatten().cloned().map(Scalar::Key),
                        DataPayload::Numeric(v) => v.get(row).flatten().map(Scalar::from),
                        DataPayload::Integer(v) => v.get(row).flatten().cloned().map(Scalar::from),
                        DataPayload::Date(v) => v.get(row).flatten().map(Scalar::from),
                        DataPayload::Instant(v) => v.get(row).flatten().cloned().map(Scalar::from),
                        DataPayload::Duration(v) => v.get(row).flatten().map(Scalar::from),
                        _ => {
                            return Err(Error::Data(
                                format!("unsupported operand {}", field.name()).into(),
                            ))
                        }
                    };
                    if let Some(v) = &value {
                        v.declaration()?;
                    }
                    if value.is_none()
                        && matches!(
                            field,
                            StatField::CountPoints(crate::stats::CountPointsField::Prop)
                        )
                    {
                        return Err(Error::Data(
                            format!("prop undefined at result row {row}").into(),
                        ));
                    }
                    Ok(value)
                }))
            },
        ))?;
        Ok(Column { ty, values })
    }
}

impl Column {
    fn normalize(&mut self, tables: &[MappingTable<'_>], scope: &DistributionScope) -> Result<()> {
        let output = self.ty.normalized()?;
        let mut partition = Partition::new(tables[0].keys, scope)?;
        let mut maxima: Vec<Option<Scalar>> = Vec::new();
        let mut classes = Vec::new();
        for (table, values) in tables.iter().zip(&self.values) {
            let slots = table.result.record_slots();
            let mut class = None;
            for (row, value) in values.iter().enumerate() {
                crate::operation::check()?;
                let index = if let Some(index) = class {
                    index
                } else {
                    let slot = table
                        .first
                        .or_else(|| slots?.get(row).copied())
                        .ok_or_else(|| Error::Data("missing original group position".into()))?;
                    let index = partition.index(&table.keys.row(slot)?)?;
                    if table.first.is_some() {
                        class = Some(index);
                    }
                    index
                };
                if index == maxima.len() {
                    push_source(&mut maxima, None)?;
                }
                push_source(&mut classes, index)?;
                if let Some(v) = value {
                    let larger = match &maxima[index] {
                        None => true,
                        Some(previous) => v.greater(previous)?,
                    };
                    if larger {
                        maxima[index] = Some(v.clone());
                    }
                }
            }
        }
        let plan = Arithmetic::new(MappingOp::Divide, &self.ty, &self.ty)?;
        for (value, index) in self.values.iter_mut().flatten().zip(classes) {
            crate::operation::check()?;
            let peak = maxima[index]
                .as_ref()
                .ok_or_else(|| Error::Data("normalize_max has no defined denominator".into()))?;
            if let Some(n) = value {
                *n = plan
                    .apply(n, peak)
                    .map_err(|e| e.with_prefix("normalize_max"))?;
            }
        }
        self.ty = output;
        Ok(())
    }
}

fn axis(target: MappingTarget, ty: &ValueType, values: Values) -> Result<AxisValues> {
    let name = target.as_str();
    let invalid = || Error::Data(format!("invalid {name} result type").into());
    macro_rules! temporal {
        ($variant:ident) => {
            values.into_iter().map(|v| {
                v.map(|v| match v {
                    Scalar::Axis(AxisValue::$variant(v)) => Ok(v),
                    _ => Err(invalid()),
                })
                .transpose()
            })
        };
    }
    Ok(match ty.kind {
        Kind::Numeric | Kind::Integer => {
            let data = collect_source(
                values
                    .iter()
                    .map(|v| v.as_ref().map(Scalar::number).transpose()),
            )?;
            let column = NumericValues::nullable(name, data);
            AxisValues::Numeric(if let Some(unit) = &ty.unit {
                column.unit(unit)?
            } else {
                column
            })
        }
        Kind::RawKeys | Kind::Category => AxisValues::Keys(crate::data::RawKeyValues::nullable(
            name,
            collect_source(values.into_iter().map(|value| match value {
                None => Ok(None),
                Some(Scalar::Key(key)) => Ok(Some(key)),
                Some(_) => Err(invalid()),
            }))?,
        )?),
        Kind::Date => AxisValues::Date(DateValues::nullable(
            name,
            collect_source(temporal!(Date))?,
        )?),
        Kind::Instant => AxisValues::Instant(TimeValues::nullable(
            name,
            collect_source(temporal!(Instant))?,
        )?),
        Kind::Duration => AxisValues::Duration(DurationValues::nullable(
            name,
            DurationUnit::Nanosecond,
            collect_source(temporal!(Duration))?,
        )?),
        _ => return Err(invalid()),
    })
}
