//! Portable recipe declarations for `PlotKind::Errorbar` (`ErrorArms` / `RangeErrors`).

use toml_edit::{InlineTable, Item, Value};

use crate::coordinates::AxisValue;
use crate::data::{BooleanBinding, DurationUnit, ErrorArms, QuantityValues, RangeErrors};
use crate::recipe::capture::Capture;
use crate::recipe::codec::{field, invalid, table};
use crate::recipe::declaration::{BindingRequirement, BindingValueType, Group};
use crate::recipe::plot_input::{
    axis_binding_type, capture_axis_at, read_duration_unit, resolve_axis, DURATION_UNITS,
};
use crate::recipe::resolve::Resolver;
use crate::recipe::schema::{self, Example, Field, Schema};
use crate::units::Unit;
use crate::Result;

const RANGE_ERROR_FIELDS: &[&str] = &[
    "binding",
    "symmetric",
    "minus",
    "plus",
    "lower",
    "upper",
    "value_type",
    "duration_unit",
    "unit",
    "reference_unit",
    "lower_only",
    "upper_only",
];

fn operand_schema(ctx: &mut Schema) -> serde_json::Value {
    let column = crate::recipe::resolve::DataReference::vector_schema(ctx);
    let scalar = crate::builder::recipe::axis_bound_schema(ctx);
    serde_json::json!({
        "anyOf": [scalar, column]
    })
}

fn limit_flag_schema(ctx: &mut Schema) -> serde_json::Value {
    let column = crate::recipe::resolve::DataReference::vector_schema(ctx);
    serde_json::json!({
        "anyOf": [
            { "type": "boolean" },
            column
        ]
    })
}

pub(crate) fn range_errors_schema(ctx: &mut Schema) -> serde_json::Value {
    let operand = operand_schema(ctx);
    let flag = limit_flag_schema(ctx);
    let unit = crate::recipe::units::unit_schema(ctx);
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "binding": { "type": "string", "minLength": 1 },
            "symmetric": operand,
            "minus": operand,
            "plus": operand,
            "lower": operand,
            "upper": operand,
            "value_type": { "enum": ["numeric", "date", "instant", "duration"] },
            "duration_unit": { "enum": DURATION_UNITS },
            "unit": unit.clone(),
            "reference_unit": unit,
            "lower_only": flag,
            "upper_only": flag
        },
        "not": { "required": ["unit", "reference_unit"] },
        "oneOf": [
            {
                "required": ["symmetric"],
                "not": { "anyOf": [
                    { "required": ["minus"] },
                    { "required": ["plus"] },
                    { "required": ["lower"] },
                    { "required": ["upper"] }
                ] }
            },
            {
                "required": ["minus", "plus"],
                "not": { "anyOf": [
                    { "required": ["symmetric"] },
                    { "required": ["lower"] },
                    { "required": ["upper"] }
                ] }
            },
            {
                "required": ["lower", "upper"],
                "not": { "anyOf": [
                    { "required": ["symmetric"] },
                    { "required": ["minus"] },
                    { "required": ["plus"] }
                ] }
            }
        ]
    })
}

pub(crate) const ERRORBAR_RECORDS: &[Field] = &[
    schema::custom(
        "x",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("horizontal center coordinate column")),
    schema::custom("x_type", false, |_| {
        schema::choices(&["numeric", "category", "date", "instant", "duration"])
    })
    .example(Example::Literal("\"numeric\"")),
    schema::optional::<crate::data::CfTimeReference>("x_cf_time"),
    schema::custom("x_duration_unit", false, |_| {
        schema::choices(DURATION_UNITS)
    }),
    schema::custom(
        "y",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("vertical center coordinate column")),
    schema::custom("y_type", false, |_| {
        schema::choices(&["numeric", "category", "date", "instant", "duration"])
    })
    .example(Example::Literal("\"numeric\"")),
    schema::optional::<crate::data::CfTimeReference>("y_cf_time"),
    schema::custom("y_duration_unit", false, |_| {
        schema::choices(DURATION_UNITS)
    }),
    schema::custom("x_error", false, range_errors_schema),
    schema::custom("y_error", false, range_errors_schema),
];

enum OperandRequest {
    Scalar(AxisValue),
    Vector {
        requirement: Box<BindingRequirement>,
        kind: String,
        duration: DurationUnit,
    },
}

impl OperandRequest {
    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<QuantityValues> {
        match self {
            Self::Scalar(value) => Ok(QuantityValues::Scalar(value)),
            Self::Vector {
                requirement,
                kind,
                duration,
            } => Ok(QuantityValues::Vector(resolve_axis(
                &requirement,
                &kind,
                duration,
                resolver,
            )?)),
        }
    }
}

enum LimitRequest {
    Fixed(bool),
    Vector(Box<BindingRequirement>),
}

impl LimitRequest {
    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<BooleanBinding> {
        match self {
            Self::Fixed(value) => Ok(BooleanBinding::Fixed(value)),
            Self::Vector(req) => Ok(BooleanBinding::Values(req.boolean(resolver)?)),
        }
    }
}

enum RangeKindRequest {
    Symmetric(OperandRequest),
    Offsets(OperandRequest, OperandRequest),
    Endpoints(OperandRequest, OperandRequest),
}

pub(crate) struct RangeErrorsRequest {
    kind: RangeKindRequest,
    lower_only: Option<LimitRequest>,
    upper_only: Option<LimitRequest>,
    unit: Option<Unit>,
    reference_unit: Option<Unit>,
}

impl RangeErrorsRequest {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<RangeErrors> {
        let mut range = match self.kind {
            RangeKindRequest::Symmetric(v) => RangeErrors::symmetric(v.resolve(resolver)?),
            RangeKindRequest::Offsets(m, p) => {
                RangeErrors::offsets(m.resolve(resolver)?, p.resolve(resolver)?)
            }
            RangeKindRequest::Endpoints(lo, hi) => {
                RangeErrors::endpoints(lo.resolve(resolver)?, hi.resolve(resolver)?)
            }
        };
        if let Some(lo) = self.lower_only {
            range = range.lower_only(lo.resolve(resolver)?);
        }
        if let Some(hi) = self.upper_only {
            range = range.upper_only(hi.resolve(resolver)?);
        }
        if let Some(unit) = self.unit {
            range = range.unit(unit)?;
        }
        if let Some(reference_unit) = self.reference_unit {
            range = range.with_reference_unit(reference_unit);
        }
        Ok(range)
    }
}

fn is_scalar_axis_item(item: &Item) -> bool {
    if let Some(val) = item.as_value() {
        if val.is_float() || val.is_integer() || val.is_datetime() {
            return true;
        }
        if let Some(tbl) = val.as_inline_table() {
            return tbl.contains_key("date")
                || tbl.contains_key("timestamp")
                || tbl.contains_key("duration_ns");
        }
    } else if let Some(tbl) = item.as_table_like() {
        return tbl.contains_key("date")
            || tbl.contains_key("timestamp")
            || tbl.contains_key("duration_ns");
    }
    false
}

fn read_operand(
    group: &mut Group<'_, '_>,
    name: &str,
    value_type: &str,
    duration_unit: DurationUnit,
) -> Result<OperandRequest> {
    let item = group
        .fields
        .get(name)
        .ok_or_else(|| invalid(format!("missing errorbar field {name:?}")))?;
    if is_scalar_axis_item(item) {
        let scalar = crate::builder::recipe::decode_axis_value(item)?;
        Ok(OperandRequest::Scalar(scalar))
    } else {
        let bt = axis_binding_type(value_type, false)?;
        let req = group.required(name, bt)?;
        Ok(OperandRequest::Vector {
            requirement: Box::new(req),
            kind: value_type.to_owned(),
            duration: duration_unit,
        })
    }
}

fn read_limit(group: &mut Group<'_, '_>, name: &str) -> Result<Option<LimitRequest>> {
    let Some(item) = group.fields.get(name) else {
        return Ok(None);
    };
    if let Some(b) = item.as_bool() {
        return Ok(Some(LimitRequest::Fixed(b)));
    }
    let req = group.required(name, BindingValueType::Boolean)?;
    Ok(Some(LimitRequest::Vector(Box::new(req))))
}

fn validate_reference_unit(
    field_name: &str,
    kind: &RangeKindRequest,
    reference_unit: Option<&Unit>,
) -> Result<()> {
    let Some(ru) = reference_unit else {
        return Ok(());
    };
    let has_numeric_scalar = match kind {
        RangeKindRequest::Symmetric(v) => {
            matches!(v, OperandRequest::Scalar(AxisValue::Numeric(_)))
        }
        RangeKindRequest::Offsets(m, p) => {
            matches!(m, OperandRequest::Scalar(AxisValue::Numeric(_)))
                || matches!(p, OperandRequest::Scalar(AxisValue::Numeric(_)))
        }
        RangeKindRequest::Endpoints(lo, hi) => {
            matches!(lo, OperandRequest::Scalar(AxisValue::Numeric(_)))
                || matches!(hi, OperandRequest::Scalar(AxisValue::Numeric(_)))
        }
    };
    if !has_numeric_scalar {
        return Err(invalid(format!(
            "{field_name}.reference_unit requires at least one numeric scalar operand"
        )));
    }
    if !matches!(kind, RangeKindRequest::Endpoints(_, _)) && ru.may_be_temperature_point() {
        return Err(invalid(format!(
            "{field_name}.reference_unit for offsets must be a difference unit, not temperature point {:?}",
            ru.expression()
        )));
    }
    Ok(())
}

pub(crate) fn read_range_errors(
    parent: &mut Group<'_, '_>,
    field_name: &str,
    axis_type: &str,
) -> Result<Option<RangeErrorsRequest>> {
    if !parent.fields.contains_key(field_name) {
        return Ok(None);
    }
    let mut group = parent.nested(field_name, RANGE_ERROR_FIELDS)?;
    let has_sym = group.fields.contains_key("symmetric");
    let has_minus = group.fields.contains_key("minus");
    let has_plus = group.fields.contains_key("plus");
    let has_lower = group.fields.contains_key("lower");
    let has_upper = group.fields.contains_key("upper");

    let branches = usize::from(has_sym)
        + usize::from(has_minus || has_plus)
        + usize::from(has_lower || has_upper);
    if branches != 1 {
        return Err(invalid(format!(
            "{field_name} requires exactly one of symmetric, minus+plus, or lower+upper"
        )));
    }
    if has_minus != has_plus {
        return Err(invalid(format!(
            "{field_name} requires both minus and plus offsets"
        )));
    }
    if has_lower != has_upper {
        return Err(invalid(format!(
            "{field_name} requires both lower and upper endpoints"
        )));
    }

    let default_vtype = if has_lower || has_upper {
        match axis_type {
            "date" | "instant" | "duration" => axis_type,
            _ => "numeric",
        }
    } else if matches!(axis_type, "date" | "instant" | "duration") {
        "duration"
    } else {
        "numeric"
    };
    let value_type: String = field(group.fields, "value_type", Some(default_vtype.to_owned()))?;
    let duration_unit = read_duration_unit(group.fields, "duration_unit", &value_type)?;
    let unit = group
        .fields
        .get("unit")
        .map(crate::recipe::units::decode_unit)
        .transpose()?;
    let reference_unit = group
        .fields
        .get("reference_unit")
        .map(crate::recipe::units::decode_unit)
        .transpose()?;
    if unit.is_some() && reference_unit.is_some() {
        return Err(invalid(format!(
            "{field_name} cannot specify both unit and reference_unit"
        )));
    }

    let kind = if has_sym {
        RangeKindRequest::Symmetric(read_operand(
            &mut group,
            "symmetric",
            &value_type,
            duration_unit,
        )?)
    } else if has_minus {
        let m = read_operand(&mut group, "minus", &value_type, duration_unit)?;
        let p = read_operand(&mut group, "plus", &value_type, duration_unit)?;
        RangeKindRequest::Offsets(m, p)
    } else {
        let lo = read_operand(&mut group, "lower", &value_type, duration_unit)?;
        let hi = read_operand(&mut group, "upper", &value_type, duration_unit)?;
        RangeKindRequest::Endpoints(lo, hi)
    };
    validate_reference_unit(field_name, &kind, reference_unit.as_ref())?;
    let lower_only = read_limit(&mut group, "lower_only")?;
    let upper_only = read_limit(&mut group, "upper_only")?;
    Ok(Some(RangeErrorsRequest {
        kind,
        lower_only,
        upper_only,
        unit,
        reference_unit,
    }))
}

pub(crate) fn build_error_arms(
    x: Option<RangeErrorsRequest>,
    y: Option<RangeErrorsRequest>,
    resolver: &mut Resolver<'_>,
) -> Result<ErrorArms> {
    match (x, y) {
        (Some(x), Some(y)) => Ok(ErrorArms::both(x.resolve(resolver)?, y.resolve(resolver)?)),
        (Some(x), None) => Ok(ErrorArms::horizontal(x.resolve(resolver)?)),
        (None, Some(y)) => Ok(ErrorArms::vertical(y.resolve(resolver)?)),
        (None, None) => Err(invalid(
            "errorbar recipe requires at least one of x_error or y_error",
        )),
    }
}

fn capture_operand(
    quantity: &QuantityValues,
    name: &str,
    field_path: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<Option<&'static str>> {
    match quantity {
        QuantityValues::Scalar(scalar) => {
            fields.insert(name, crate::builder::recipe::encode_axis_value(scalar)?);
            Ok(Some(match scalar {
                AxisValue::Numeric(_) => "numeric",
                AxisValue::Date(_) => "date",
                AxisValue::Instant(_) => "instant",
                AxisValue::Duration(_) => "duration",
            }))
        }
        QuantityValues::Vector(axis) => {
            let mut sub = InlineTable::new();
            capture_axis_at(axis, name, "_type", field_path, &mut sub, context)?;
            if let Some(val) = sub.get(name) {
                fields.insert(name, val.clone());
            }
            if let Some(dur) = sub.get(&format!("{name}_duration_unit")) {
                fields.insert("duration_unit", dur.clone());
            }
            Ok(Some(match axis {
                crate::data::AxisValues::Numeric(_) => "numeric",
                crate::data::AxisValues::Date(_) => "date",
                crate::data::AxisValues::Instant(_) => "instant",
                crate::data::AxisValues::Duration(_) => "duration",
                _ => {
                    return Err(invalid(
                        "errorbar cannot serialize categorical error column",
                    ))
                }
            }))
        }
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => Err(invalid(
            "errorbar recipe requires scalar or column error values",
        )),
    }
}

fn capture_limit(
    binding: &BooleanBinding,
    name: &str,
    field_path: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    match binding {
        BooleanBinding::Fixed(b) => {
            fields.insert(name, Value::from(*b));
            Ok(())
        }
        BooleanBinding::Values(col) => {
            fields.insert(name, context.boolean(col, name, field_path)?);
            Ok(())
        }
        BooleanBinding::Matrix(_) | BooleanBinding::Keyed(_) => Err(invalid(
            "errorbar recipe limit flags require a Boolean scalar or column",
        )),
    }
}

pub(crate) fn capture_range_errors(
    range: &RangeErrors,
    field_name: &str,
    parent_path: &str,
    axis_source_unit: Option<&Unit>,
    context: &mut Capture,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    let mut vtype: Option<&'static str> = None;
    if let Some(sym) = range.get_symmetric() {
        let p = format!("{parent_path}.{field_name}.symmetric");
        vtype = capture_operand(sym, "symmetric", &p, &mut fields, context)?;
    } else if let Some((minus, plus)) = range.get_offsets() {
        let pm = format!("{parent_path}.{field_name}.minus");
        let pp = format!("{parent_path}.{field_name}.plus");
        vtype = capture_operand(minus, "minus", &pm, &mut fields, context)?;
        let _ = capture_operand(plus, "plus", &pp, &mut fields, context)?;
    } else if let Some((lower, upper)) = range.get_endpoints() {
        let plo = format!("{parent_path}.{field_name}.lower");
        let phi = format!("{parent_path}.{field_name}.upper");
        vtype = capture_operand(lower, "lower", &plo, &mut fields, context)?;
        let _ = capture_operand(upper, "upper", &phi, &mut fields, context)?;
    }
    if let Some(vt) = vtype {
        if vt != "numeric" {
            fields.insert("value_type", Value::from(vt));
        }
    }
    if let Some(unit) = range.get_unit() {
        fields.insert("unit", crate::recipe::units::encode_unit(unit)?);
    } else if range.has_numeric_scalar() {
        let ref_unit = match range.get_reference_unit() {
            Some(u) => Some(u.clone()),
            None => axis_source_unit
                .map(|u| range.scalar_reference_for_axis(u))
                .transpose()?
                .flatten(),
        };
        if let Some(ref_unit) = ref_unit {
            fields.insert(
                "reference_unit",
                crate::recipe::units::encode_unit(&ref_unit)?,
            );
        }
    }
    if let Some(lo) = range.get_lower_only() {
        let p = format!("{parent_path}.{field_name}.lower_only");
        capture_limit(lo, "lower_only", &p, &mut fields, context)?;
    }
    if let Some(hi) = range.get_upper_only() {
        let p = format!("{parent_path}.{field_name}.upper_only");
        capture_limit(hi, "upper_only", &p, &mut fields, context)?;
    }
    let _ = table;
    Ok(Value::InlineTable(fields))
}
