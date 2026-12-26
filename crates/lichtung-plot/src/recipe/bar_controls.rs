//! Portable declarations for bar entity width, baseline, alignment and spacing.

use toml_edit::{InlineTable, Item, TableLike, Value};

use super::{
    capture::Capture,
    codec::{field, invalid, table, Encode},
    declaration::{BindingRequirement, Group},
    plot_input::{axis_binding_type, read_duration_unit, resolve_axis},
    resolve::Resolver,
    schema::Schema,
};
use crate::{
    builder::PlotDescription,
    coordinates::AxisValue,
    data::{
        ArrayValues, AxisValues, CellValueData, CellValues, DurationUnit, GroupDimensionRef,
        GroupKeys, NdArray, QuantityValues, RawKey,
    },
    plots::{BarAlign, BarSpacing, Baseline, GapUnit, MarkWidth, WidthUnit},
    Result,
};

const QUANTITY_FIELDS: &[&str] = &[
    "unit",
    "kind",
    "value",
    "value_type",
    "value_unit",
    "value_cf_time",
    "value_duration_unit",
];

fn scalar_kind(value: &AxisValue) -> &'static str {
    match value {
        AxisValue::Numeric(_) => "numeric",
        AxisValue::Date(_) => "date",
        AxisValue::Instant(_) => "instant",
        AxisValue::Duration(_) => "duration",
    }
}

fn axis_kind(values: &AxisValues) -> &'static str {
    match values {
        AxisValues::Numeric(_) => "numeric",
        AxisValues::Category(_) => "category",
        AxisValues::Keys(_) => "keys",
        AxisValues::Date(_) => "date",
        AxisValues::Instant(_) => "instant",
        AxisValues::Duration(_) => "duration",
    }
}

fn array_kind(values: &ArrayValues) -> Result<&'static str> {
    match values {
        ArrayValues::F64D2(_) => Ok("numeric"),
        ArrayValues::DurationD2(_) => Ok("duration"),
        ArrayValues::DateD2(_) => Ok("date"),
        ArrayValues::InstantD2(_) => Ok("instant"),
        _ => Err(invalid(
            "bar control matrix requires a rank-two numeric or temporal array",
        )),
    }
}

fn quantity_schema(ctx: &mut Schema) -> serde_json::Value {
    let _ = ctx;
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["value"],
        "properties": {
            "kind": { "enum": ["scalar", "vector", "matrix", "keyed"] },
            "value": {},
            "value_type": {
                "enum": ["numeric", "category", "date", "instant", "duration"]
            },
            "value_cf_time": { "type": "object" },
            "value_duration_unit": { "enum": super::plot_input::DURATION_UNITS }
        }
    })
}

pub(crate) fn width_schema(ctx: &mut Schema) -> serde_json::Value {
    let mut schema = quantity_schema(ctx);
    let properties = schema["properties"]
        .as_object_mut()
        .expect("quantity schema");
    properties.insert(
        "unit".into(),
        serde_json::json!({ "enum": ["slot", "data", "duration", "px"] }),
    );
    properties.insert("value_unit".into(), crate::recipe::units::unit_schema(ctx));
    schema["required"] = serde_json::json!(["unit", "value"]);
    schema
}

pub(crate) fn spacing_schema(ctx: &mut Schema) -> serde_json::Value {
    let mut gap = quantity_schema(ctx);
    let properties = gap["properties"].as_object_mut().expect("quantity schema");
    properties.insert(
        "unit".into(),
        serde_json::json!({ "enum": ["fraction", "data", "duration", "px"] }),
    );
    gap["required"] = serde_json::json!(["unit", "value"]);
    serde_json::json!({
        "anyOf": [
            { "enum": ["comfort", "compact"] },
            gap
        ]
    })
}

pub(crate) fn baseline_schema(ctx: &mut Schema) -> serde_json::Value {
    let scalar_quantity = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["value", "unit"],
        "properties": {
            "kind": { "const": "scalar" },
            "value": ctx.reference::<f64>(),
            "value_type": { "const": "numeric" },
            "unit": crate::recipe::units::unit_schema(ctx),
        }
    });
    let mut values = quantity_schema(ctx);
    values["required"] = serde_json::json!(["value"]);
    serde_json::json!({
        "anyOf": [
            crate::builder::recipe::axis_bound_schema(ctx),
            scalar_quantity,
            values
        ]
    })
}

pub(crate) fn align_schema(_: &mut Schema) -> serde_json::Value {
    serde_json::json!({ "enum": ["center", "start", "end"] })
}

enum QuantityRequest {
    Scalar(AxisValue),
    Vector {
        requirement: BindingRequirement,
        kind: String,
        duration: DurationUnit,
    },
    Matrix(ArrayValues),
    Keyed {
        dimensions: Vec<String>,
        columns: Vec<(String, BindingRequirement, String, DurationUnit)>,
        values: Box<QuantityRequest>,
    },
}

impl QuantityRequest {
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
            Self::Matrix(values) => Ok(QuantityValues::Matrix(values)),
            Self::Keyed {
                dimensions,
                columns,
                values,
            } => {
                let mut key_columns = Vec::with_capacity(columns.len());
                for (_, requirement, kind, duration) in columns {
                    key_columns.push(resolve_axis(&requirement, &kind, duration, resolver)?);
                }
                let dimensions = dimensions
                    .into_iter()
                    .map(GroupDimensionRef::from)
                    .collect();
                let keys = GroupKeys::new(dimensions, key_columns)?;
                let QuantityValues::Vector(values) = values.resolve(resolver)? else {
                    return Err(invalid("keyed bar control values must be a vector"));
                };
                let cell_values = match values {
                    AxisValues::Numeric(values) => CellValueData::Numeric(values),
                    AxisValues::Date(values) => CellValueData::Axis(AxisValues::Date(values)),
                    AxisValues::Instant(values) => CellValueData::Axis(AxisValues::Instant(values)),
                    AxisValues::Duration(values) => CellValueData::Duration(values),
                    AxisValues::Category(_) | AxisValues::Keys(_) => {
                        return Err(invalid(
                            "keyed bar control values require numeric or temporal values",
                        ))
                    }
                };
                Ok(QuantityValues::Keyed(CellValues::keyed(keys, cell_values)?))
            }
        }
    }
}

fn scalar_from_item(item: &Item) -> Result<AxisValue> {
    crate::builder::recipe::decode_axis_value(item)
}

fn parse_vector(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<(BindingRequirement, String, DurationUnit)> {
    let mut group = Group::new(item, QUANTITY_FIELDS, path, domain, fallback, requirements)?;
    let kind: String = field(group.fields, "value_type", Some("numeric".to_owned()))?;
    let duration = read_duration_unit(group.fields, "value_duration_unit", &kind)?;
    let requirement = group.required("value", axis_binding_type(&kind, true)?)?;
    Ok((requirement, kind, duration))
}

fn parse_matrix(item: &Item, kind: &str) -> Result<ArrayValues> {
    let rows = item
        .as_array()
        .ok_or_else(|| invalid("bar control matrix value must be a two-dimensional array"))?;
    let mut decoded: Vec<Vec<AxisValue>> = Vec::with_capacity(rows.len());
    for row in rows {
        let entries = row
            .as_array()
            .ok_or_else(|| invalid("bar control matrix rows must be arrays"))?;
        let mut row_values = Vec::with_capacity(entries.len());
        for entry in entries {
            row_values.push(scalar_from_item(&Item::Value(entry.clone()))?);
        }
        decoded.push(row_values);
    }
    let width = decoded.first().map_or(0, Vec::len);
    if decoded.iter().any(|row| row.len() != width) {
        return Err(invalid("bar control matrix rows must have equal length"));
    }
    let shape = [decoded.len(), width];
    match kind {
        "numeric" => {
            let mut flat = Vec::with_capacity(shape[0] * shape[1]);
            for row in &decoded {
                for value in row {
                    let AxisValue::Numeric(value) = value else {
                        return Err(invalid(
                            "numeric bar control matrix requires numeric values",
                        ));
                    };
                    flat.push(*value);
                }
            }
            Ok(ArrayValues::F64D2(NdArray::new(shape, flat)?))
        }
        "duration" => {
            let mut flat = Vec::with_capacity(shape[0] * shape[1]);
            for row in &decoded {
                for value in row {
                    let AxisValue::Duration(value) = value else {
                        return Err(invalid(
                            "duration bar control matrix requires duration values",
                        ));
                    };
                    flat.push(*value);
                }
            }
            Ok(ArrayValues::DurationD2(NdArray::new(shape, flat)?))
        }
        "date" => {
            let mut flat = Vec::with_capacity(shape[0] * shape[1]);
            for row in &decoded {
                for value in row {
                    let AxisValue::Date(value) = value else {
                        return Err(invalid("date bar control matrix requires date values"));
                    };
                    flat.push(*value);
                }
            }
            Ok(ArrayValues::DateD2(NdArray::new(shape, flat)?))
        }
        "instant" => {
            let mut flat = Vec::with_capacity(shape[0] * shape[1]);
            for row in &decoded {
                for value in row {
                    let AxisValue::Instant(value) = value else {
                        return Err(invalid(
                            "instant bar control matrix requires timestamp values",
                        ));
                    };
                    flat.push(value.clone());
                }
            }
            Ok(ArrayValues::InstantD2(NdArray::new(shape, flat)?))
        }
        other => Err(invalid(format!(
            "unsupported bar control matrix value_type {other:?}"
        ))),
    }
}

fn infer_kind(item: &Item) -> &'static str {
    let Some(fields) = item.as_table_like() else {
        return "scalar";
    };
    if fields.contains_key("keys")
        && fields.contains_key("columns")
        && fields.contains_key("values")
    {
        return "keyed";
    }
    if fields.contains_key("binding")
        || fields.contains_key("key")
        || fields.contains_key("index")
        || fields.contains_key("indices")
        || fields.contains_key("slice")
        || fields.contains_key("all")
        || fields.contains_key("numeric_only")
    {
        return "vector";
    }
    "scalar"
}

fn parse_keyed(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<QuantityRequest> {
    let fields = table(item, &["keys", "columns", "values"])?;
    let keys = fields
        .get("keys")
        .ok_or_else(|| invalid(format!("{path}.keys is required")))?
        .as_array()
        .ok_or_else(|| invalid(format!("{path}.keys must be an array of names")))?;
    let mut dimensions = Vec::with_capacity(keys.len());
    for key in keys {
        dimensions.push(
            key.as_str()
                .ok_or_else(|| invalid(format!("{path}.keys entries must be strings")))?
                .to_owned(),
        );
    }
    let columns_item = fields
        .get("columns")
        .ok_or_else(|| invalid(format!("{path}.columns is required")))?;
    let columns_fields = columns_item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path}.columns must be a table")))?;
    if columns_fields.len() != dimensions.len()
        || columns_fields
            .iter()
            .any(|(name, _)| !dimensions.iter().any(|key| key == name))
    {
        return Err(invalid(format!(
            "{path}.columns must have exactly the declared keys"
        )));
    }
    let allowed: Vec<&str> = dimensions.iter().map(String::as_str).collect();
    let mut group = Group::new(
        columns_item,
        &allowed,
        format!("{path}.columns"),
        domain,
        fallback,
        requirements,
    )?;
    // Read columns in the authored key order so GroupKeys dimensions match.
    let _ = &mut group;
    let mut columns = Vec::with_capacity(dimensions.len());
    for name in &dimensions {
        let column_path = format!("{path}.columns.{name}");
        let column_item = columns_fields
            .get(name)
            .ok_or_else(|| invalid(format!("{path}: missing key column {name:?}")))?;
        let (requirement, kind, duration) =
            parse_vector(column_item, &column_path, domain, fallback, requirements)?;
        columns.push((name.clone(), requirement, kind, duration));
    }
    let values_item = fields
        .get("values")
        .ok_or_else(|| invalid(format!("{path}.values is required")))?;
    let value_fields = values_item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path}.values must be a table")))?;
    let value_kind = value_fields
        .get("kind")
        .and_then(Item::as_str)
        .unwrap_or("vector");
    if value_kind != "vector" {
        return Err(invalid(format!(
            "{path}.values must be a vector quantity declaration"
        )));
    }
    let values_path = format!("{path}.values");
    let values = parse_vector(values_item, &values_path, domain, fallback, requirements)?;
    Ok(QuantityRequest::Keyed {
        dimensions,
        columns,
        values: Box::new(QuantityRequest::Vector {
            requirement: values.0,
            kind: values.1,
            duration: values.2,
        }),
    })
}

fn parse_quantity(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<QuantityRequest> {
    let fields = item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path} must be a table")))?;
    let kind = fields
        .get("kind")
        .and_then(Item::as_str)
        .map_or_else(|| infer_kind(item).to_owned(), str::to_owned);
    match kind.as_str() {
        "scalar" => {
            let value = fields
                .get("value")
                .ok_or_else(|| invalid(format!("{path}.value is required")))?;
            Ok(QuantityRequest::Scalar(scalar_from_item(value)?))
        }
        "vector" => {
            let (requirement, kind, duration) =
                parse_vector(item, path, domain, fallback, requirements)?;
            Ok(QuantityRequest::Vector {
                requirement,
                kind,
                duration,
            })
        }
        "matrix" => {
            let value = fields
                .get("value")
                .ok_or_else(|| invalid(format!("{path}.value is required")))?;
            let kind: String = field(fields, "value_type", Some("numeric".to_owned()))?;
            Ok(QuantityRequest::Matrix(parse_matrix(value, &kind)?))
        }
        "keyed" => {
            let value = fields
                .get("value")
                .ok_or_else(|| invalid(format!("{path}.value is required")))?;
            parse_keyed(
                value,
                &format!("{path}.value"),
                domain,
                fallback,
                requirements,
            )
        }
        other => Err(invalid(format!(
            "{path}.kind must be scalar, vector, matrix or keyed; got {other:?}"
        ))),
    }
}

pub(crate) struct WidthPlan {
    unit: WidthUnit,
    quantity: QuantityRequest,
    physical_unit: Option<crate::units::Unit>,
}

impl WidthPlan {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<MarkWidth> {
        let value = self.quantity.resolve(resolver)?;
        let width = match self.unit {
            WidthUnit::Slot => MarkWidth::slot(value)?,
            WidthUnit::Data => MarkWidth::data(value)?,
            WidthUnit::Duration => MarkWidth::duration(value)?,
            WidthUnit::Px => MarkWidth::px(value)?,
        };
        Ok(width.with_physical_unit(self.physical_unit))
    }
}

pub(crate) struct BaselinePlan {
    constant: Option<AxisValue>,
    values: Option<QuantityRequest>,
    unit: Option<crate::units::Unit>,
}

impl BaselinePlan {
    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<Baseline> {
        let baseline = if let Some(constant) = self.constant {
            Baseline::constant(constant)
        } else {
            Baseline::values(
                self.values
                    .expect("checked baseline values")
                    .resolve(resolver)?,
            )
        };
        Ok(baseline.with_unit(self.unit))
    }
}

pub(crate) struct SpacingPlan {
    value: SpacingValue,
}

enum SpacingValue {
    Static(BarSpacing),
    Gap(GapUnit, QuantityRequest),
}

impl SpacingPlan {
    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<BarSpacing> {
        match self.value {
            SpacingValue::Static(spacing) => Ok(spacing),
            SpacingValue::Gap(unit, quantity) => {
                let value = quantity.resolve(resolver)?;
                match unit {
                    GapUnit::Fraction => BarSpacing::gap_fraction(value),
                    GapUnit::Data => BarSpacing::gap_data(value),
                    GapUnit::Duration => BarSpacing::gap_duration(value),
                    GapUnit::Px => BarSpacing::gap_px(value),
                }
            }
        }
    }
}

pub(crate) struct Plans {
    width: Option<WidthPlan>,
    baseline: Option<BaselinePlan>,
    spacing: Option<SpacingPlan>,
    align: Option<BarAlign>,
}

impl Plans {
    pub(crate) fn install(
        self,
        description: &mut PlotDescription,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        let width = self.width.map(|plan| plan.resolve(resolver)).transpose()?;
        let baseline = self
            .baseline
            .map(|plan| plan.resolve(resolver))
            .transpose()?;
        let spacing = self
            .spacing
            .map(|plan| plan.resolve(resolver))
            .transpose()?;
        if let Some(baseline) = &baseline {
            if baseline.get_unit().is_some() && description.kind() != crate::plots::PlotKind::Area {
                return Err(invalid(
                    "baseline.unit is supported only for numeric scalar Area baselines",
                ));
            }
        }
        let payload = description.payload_mut();
        if let Some(width) = width {
            payload.bar_width = Some(width);
        }
        if let Some(baseline) = baseline {
            payload.bar_baseline = Some(baseline);
        }
        if let Some(spacing) = spacing {
            payload.bar_spacing = spacing;
        }
        if let Some(align) = self.align {
            payload.bar_align = align;
        }
        Ok(())
    }
}

fn read_baseline(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BaselinePlan> {
    let Some(tbl) = item.as_table_like() else {
        return Ok(BaselinePlan {
            constant: Some(scalar_from_item(item)?),
            values: None,
            unit: None,
        });
    };
    if tbl.contains_key("unit") {
        let qty_fields = table(item, &["kind", "value", "value_type", "unit"])?;
        if let Some(kind_item) = qty_fields.get("kind") {
            let kind = kind_item.as_str().ok_or_else(|| {
                invalid("baseline.kind must be \"scalar\" when baseline.unit is present")
            })?;
            if kind != "scalar" {
                return Err(invalid(format!(
                    "baseline.unit is only valid on a numeric scalar baseline, not kind {kind:?}"
                )));
            }
        }
        if let Some(vt_item) = qty_fields.get("value_type") {
            let vt = vt_item.as_str().ok_or_else(|| {
                invalid("baseline.value_type must be \"numeric\" when baseline.unit is present")
            })?;
            if vt != "numeric" {
                return Err(invalid(format!(
                    "baseline.unit requires value_type \"numeric\", got {vt:?}"
                )));
            }
        }
        let value_item = qty_fields
            .get("value")
            .ok_or_else(|| invalid("baseline.value is required when baseline.unit is present"))?;
        let raw = <f64 as super::codec::Codec>::decode(value_item, None).map_err(|_| {
            invalid("baseline.value must be a finite numeric scalar when baseline.unit is present")
        })?;
        if !raw.is_finite() {
            return Err(invalid(format!(
                "baseline.value must be finite when baseline.unit is present, got {raw}"
            )));
        }
        let unit =
            crate::recipe::units::decode_unit(qty_fields.get("unit").expect("checked unit"))?;
        return if qty_fields.contains_key("kind") {
            Ok(BaselinePlan {
                constant: None,
                values: Some(QuantityRequest::Scalar(AxisValue::Numeric(raw))),
                unit: Some(unit),
            })
        } else {
            Ok(BaselinePlan {
                constant: Some(AxisValue::Numeric(raw)),
                values: None,
                unit: Some(unit),
            })
        };
    }
    if tbl.contains_key("value") || tbl.contains_key("kind") || tbl.contains_key("value_type") {
        let quantity = parse_quantity(
            item,
            &format!("{path}.baseline"),
            domain,
            fallback,
            requirements,
        )?;
        Ok(BaselinePlan {
            constant: None,
            values: Some(quantity),
            unit: None,
        })
    } else {
        Ok(BaselinePlan {
            constant: Some(scalar_from_item(item)?),
            values: None,
            unit: None,
        })
    }
}

fn decode_width_unit(value: &str) -> Result<WidthUnit> {
    match value {
        "slot" => Ok(WidthUnit::Slot),
        "data" => Ok(WidthUnit::Data),
        "duration" => Ok(WidthUnit::Duration),
        "px" => Ok(WidthUnit::Px),
        _ => Err(invalid(format!(
            "bar_width.unit must be slot, data, duration or px; got {value:?}"
        ))),
    }
}

fn decode_gap_unit(value: &str) -> Result<GapUnit> {
    match value {
        "fraction" => Ok(GapUnit::Fraction),
        "data" => Ok(GapUnit::Data),
        "duration" => Ok(GapUnit::Duration),
        "px" => Ok(GapUnit::Px),
        _ => Err(invalid(format!(
            "bar_spacing.unit must be fraction, data, duration or px; got {value:?}"
        ))),
    }
}

fn decode_align(value: &str) -> Result<BarAlign> {
    match value {
        "center" => Ok(BarAlign::Center),
        "start" => Ok(BarAlign::Start),
        "end" => Ok(BarAlign::End),
        _ => Err(invalid(format!(
            "bar_align must be center, start or end; got {value:?}"
        ))),
    }
}

pub(crate) fn read_width(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<WidthPlan> {
    let table_fields = table(
        item,
        &[
            "unit",
            "kind",
            "value",
            "value_type",
            "value_cf_time",
            "value_duration_unit",
        ],
    )?;
    let unit: String = field(table_fields, "unit", None)?;
    let unit = decode_width_unit(&unit)?;
    let quantity = parse_quantity(item, path, domain, fallback, requirements)?;
    Ok(WidthPlan { unit, quantity })
}

pub(crate) fn capture_width(
    width: &MarkWidth,
    path: &str,
    role: &str,
    context: &mut Capture,
) -> Result<Value> {
    let mut table = capture_quantity(width.get_value(), path, role, context)?;
    table.insert("unit", Value::from(width.get_unit().name()));
    Ok(Value::InlineTable(table))
}

pub(crate) fn read(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Plans> {
    let domain = format!("{path}.rows");
    let width = if let Some(item) = fields.get("bar_width") {
        let table_fields = table(
            item,
            &[
                "unit",
                "kind",
                "value",
                "value_type",
                "value_unit",
                "value_cf_time",
                "value_duration_unit",
            ],
        )?;
        let unit: String = field(table_fields, "unit", None)?;
        let unit = decode_width_unit(&unit)?;
        let physical_unit = table_fields
            .get("value_unit")
            .map(crate::recipe::units::decode_unit)
            .transpose()?;
        let quantity = parse_quantity(
            item,
            &format!("{path}.bar_width"),
            &domain,
            fallback,
            requirements,
        )?;
        Some(WidthPlan {
            unit,
            quantity,
            physical_unit,
        })
    } else {
        None
    };
    let baseline = if let Some(item) = fields.get("baseline") {
        Some(read_baseline(item, path, &domain, fallback, requirements)?)
    } else {
        None
    };
    let spacing = if let Some(item) = fields.get("bar_spacing") {
        if let Some(value) = item.as_str() {
            let spacing = match value {
                "comfort" => BarSpacing::Comfort,
                "compact" => BarSpacing::Compact,
                _ => {
                    return Err(invalid(format!(
                        "bar_spacing must be comfort, compact or a gap declaration; got {value:?}"
                    )))
                }
            };
            Some(SpacingPlan {
                value: SpacingValue::Static(spacing),
            })
        } else {
            let table_fields = table(
                item,
                &[
                    "unit",
                    "kind",
                    "value",
                    "value_type",
                    "value_cf_time",
                    "value_duration_unit",
                ],
            )?;
            let unit: String = field(table_fields, "unit", None)?;
            let unit = decode_gap_unit(&unit)?;
            let quantity = parse_quantity(
                item,
                &format!("{path}.bar_spacing"),
                &domain,
                fallback,
                requirements,
            )?;
            Some(SpacingPlan {
                value: SpacingValue::Gap(unit, quantity),
            })
        }
    } else {
        None
    };
    let align = fields
        .get("bar_align")
        .map(|item| {
            item.as_str()
                .ok_or_else(|| invalid("bar_align must be a string"))
                .and_then(decode_align)
        })
        .transpose()?;
    Ok(Plans {
        width,
        baseline,
        spacing,
        align,
    })
}

fn array_element(value: &AxisValue) -> Result<Value> {
    crate::builder::recipe::encode_axis_value(value)
}

fn capture_axis_table(
    values: &AxisValues,
    path: &str,
    role: &str,
    context: &mut Capture,
) -> Result<InlineTable> {
    let mut fields = InlineTable::new();
    match values {
        AxisValues::Numeric(values) => {
            fields.insert(
                "value",
                context.numeric(values, role, &format!("{path}.value"))?,
            );
        }
        AxisValues::Category(values) => {
            fields.insert(
                "value",
                context.category(values, role, &format!("{path}.value"))?,
            );
        }
        AxisValues::Date(values) => {
            fields.insert(
                "value",
                context.temporal_dates(values, role, &format!("{path}.value"))?,
            );
        }
        AxisValues::Instant(values) => {
            fields.insert(
                "value",
                context.temporal_instants(values, role, &format!("{path}.value"))?,
            );
            if let Some(reference) = values.cf_reference() {
                fields.insert("value_cf_time", super::codec::Encode::encode(reference));
            }
        }
        AxisValues::Duration(values) => {
            fields.insert(
                "value",
                context.temporal_durations(values, role, &format!("{path}.value"))?,
            );
            if values.unit() != DurationUnit::Nanosecond {
                fields.insert("value_duration_unit", Value::from(values.unit().as_str()));
            }
        }
        AxisValues::Keys(_) => {
            return Err(invalid(
                "raw-key vectors are not supported for bar controls",
            ))
        }
    }
    fields.insert("value_type", Value::from(axis_kind(values)));
    Ok(fields)
}

#[expect(
    clippy::too_many_lines,
    reason = "bar control capture preserves scalar, vector, matrix and keyed quantity branches"
)]
fn capture_quantity(
    quantity: &QuantityValues,
    path: &str,
    role: &str,
    context: &mut Capture,
) -> Result<InlineTable> {
    match quantity {
        QuantityValues::Scalar(value) => {
            let mut fields = InlineTable::new();
            fields.insert("kind", Value::from("scalar"));
            fields.insert("value_type", Value::from(scalar_kind(value)));
            fields.insert("value", array_element(value)?);
            Ok(fields)
        }
        QuantityValues::Vector(values) => {
            let mut fields = capture_axis_table(values, path, role, context)?;
            fields.insert("kind", Value::from("vector"));
            Ok(fields)
        }
        QuantityValues::Matrix(array) => {
            let mut rows = toml_edit::Array::new();
            let kind = array_kind(array)?;
            match array {
                ArrayValues::F64D2(values) => {
                    for row in 0..values.shape()[0] {
                        let mut entries = toml_edit::Array::new();
                        for column in 0..values.shape()[1] {
                            entries.push(
                                values
                                    .get([row, column])
                                    .flatten()
                                    .copied()
                                    .ok_or_else(|| invalid("bar control matrix contains null"))?
                                    .encode(),
                            );
                        }
                        rows.push(Value::Array(entries));
                    }
                }
                ArrayValues::DurationD2(values) => {
                    for row in 0..values.shape()[0] {
                        let mut entries = toml_edit::Array::new();
                        for column in 0..values.shape()[1] {
                            let value = values
                                .get([row, column])
                                .flatten()
                                .copied()
                                .ok_or_else(|| invalid("bar control matrix contains null"))?;
                            entries.push(array_element(&AxisValue::Duration(value))?);
                        }
                        rows.push(Value::Array(entries));
                    }
                }
                ArrayValues::DateD2(values) => {
                    for row in 0..values.shape()[0] {
                        let mut entries = toml_edit::Array::new();
                        for column in 0..values.shape()[1] {
                            let value = values
                                .get([row, column])
                                .flatten()
                                .copied()
                                .ok_or_else(|| invalid("bar control matrix contains null"))?;
                            entries.push(array_element(&AxisValue::Date(value))?);
                        }
                        rows.push(Value::Array(entries));
                    }
                }
                ArrayValues::InstantD2(values) => {
                    for row in 0..values.shape()[0] {
                        let mut entries = toml_edit::Array::new();
                        for column in 0..values.shape()[1] {
                            let value = values
                                .get([row, column])
                                .flatten()
                                .cloned()
                                .ok_or_else(|| invalid("bar control matrix contains null"))?;
                            entries.push(array_element(&AxisValue::Instant(value))?);
                        }
                        rows.push(Value::Array(entries));
                    }
                }
                _ => return Err(invalid("unsupported bar control matrix")),
            }
            let mut fields = InlineTable::new();
            fields.insert("kind", Value::from("matrix"));
            fields.insert("value_type", Value::from(kind));
            fields.insert("value", Value::Array(rows));
            Ok(fields)
        }
        QuantityValues::Keyed(cells) => {
            let mut keyed = InlineTable::new();
            let mut names = toml_edit::Array::new();
            let mut dimensions = Vec::with_capacity(cells.keys().dimensions().len());
            for dimension in cells.keys().dimensions() {
                let GroupDimensionRef::Named(name) = dimension else {
                    return Err(invalid("keyed bar controls require named key dimensions"));
                };
                let RawKey::String(name) = name else {
                    return Err(invalid("keyed bar control dimension names must be strings"));
                };
                names.push(name.as_str());
                dimensions.push(name.clone());
            }
            keyed.insert("keys", Value::Array(names));
            let mut columns = InlineTable::new();
            for (name, column) in dimensions.iter().zip(cells.keys().columns().iter()) {
                let row_path = format!("{path}.value.columns.{name}");
                let column_fields = capture_axis_table(column, &row_path, name, context)?;
                columns.insert(name.as_str(), Value::InlineTable(column_fields));
            }
            keyed.insert("columns", Value::InlineTable(columns));
            let values_axis = match cells.values() {
                CellValueData::Numeric(values) => AxisValues::Numeric(values.clone()),
                CellValueData::Duration(values) => AxisValues::Duration(values.clone()),
                CellValueData::Axis(values) => values.clone(),
                CellValueData::Boolean(_) | CellValueData::Text(_) => {
                    return Err(invalid(
                        "keyed bar controls require numeric or temporal values",
                    ))
                }
            };
            let values_path = format!("{path}.value.values");
            let mut value_fields = capture_axis_table(&values_axis, &values_path, role, context)?;
            value_fields.insert("kind", Value::from("vector"));
            keyed.insert("values", Value::InlineTable(value_fields));
            let mut fields = InlineTable::new();
            fields.insert("kind", Value::from("keyed"));
            fields.insert("value", Value::InlineTable(keyed));
            Ok(fields)
        }
    }
}

fn scalar_quantity_value(item: &Item, path: &str) -> Result<AxisValue> {
    let Some(fields) = item.as_table_like() else {
        return scalar_from_item(item);
    };
    let kind = fields
        .get("kind")
        .and_then(Item::as_str)
        .unwrap_or("scalar");
    if kind != "scalar" {
        return Err(invalid(format!(
            "{path}: style declarations require one scalar value"
        )));
    }
    let value = fields
        .get("value")
        .ok_or_else(|| invalid(format!("{path}.value is required")))?;
    scalar_from_item(value)
}

pub(crate) fn decode_static_width(item: &Item) -> Result<MarkWidth> {
    let fields = table(
        item,
        &[
            "unit",
            "kind",
            "value",
            "value_type",
            "value_unit",
            "value_cf_time",
            "value_duration_unit",
        ],
    )?;
    let unit: String = field(fields, "unit", None)?;
    let unit = decode_width_unit(&unit)?;
    let physical_unit = fields
        .get("value_unit")
        .map(crate::recipe::units::decode_unit)
        .transpose()?;
    let value = fields
        .get("value")
        .ok_or_else(|| invalid("bar_width requires a value"))?;
    let value = QuantityValues::Scalar(scalar_quantity_value(value, "bar_width.value")?);
    let width = match unit {
        WidthUnit::Slot => MarkWidth::slot(value)?,
        WidthUnit::Data => MarkWidth::data(value)?,
        WidthUnit::Duration => MarkWidth::duration(value)?,
        WidthUnit::Px => MarkWidth::px(value)?,
    };
    Ok(width.with_physical_unit(physical_unit))
}

pub(crate) fn decode_static_align(item: &Item) -> Result<BarAlign> {
    decode_align(
        item.as_str()
            .ok_or_else(|| invalid("bar_align must be a string"))?,
    )
}

pub(crate) fn decode_static_spacing(item: &Item) -> Result<BarSpacing> {
    if let Some(value) = item.as_str() {
        return match value {
            "comfort" => Ok(BarSpacing::Comfort),
            "compact" => Ok(BarSpacing::Compact),
            _ => Err(invalid(format!(
                "bar_spacing must be comfort, compact or a scalar gap declaration; got {value:?}"
            ))),
        };
    }
    let fields = table(
        item,
        &[
            "unit",
            "kind",
            "value",
            "value_type",
            "value_cf_time",
            "value_duration_unit",
        ],
    )?;
    let unit: String = field(fields, "unit", None)?;
    let unit = decode_gap_unit(&unit)?;
    let value = fields
        .get("value")
        .ok_or_else(|| invalid("bar_spacing requires a value"))?;
    let value = QuantityValues::Scalar(scalar_quantity_value(value, "bar_spacing.value")?);
    match unit {
        GapUnit::Fraction => BarSpacing::gap_fraction(value),
        GapUnit::Data => BarSpacing::gap_data(value),
        GapUnit::Duration => BarSpacing::gap_duration(value),
        GapUnit::Px => BarSpacing::gap_px(value),
    }
}

fn captured_width_physical_unit(
    description: &PlotDescription,
    width: &MarkWidth,
) -> Result<Option<crate::units::Unit>> {
    if width.get_unit() != WidthUnit::Data {
        return Ok(None);
    }
    if let Some(unit) = width.get_physical_unit() {
        return Ok(Some(unit.clone()));
    }
    if description.kind() == crate::plots::PlotKind::Ohlc {
        if let QuantityValues::Vector(AxisValues::Numeric(col)) = width.get_value() {
            if let Some(unit) = col.get_unit() {
                return Ok(Some(unit.clone()));
            }
        }
        let x_unit = match description.input_ref() {
            crate::input::PlotInput::Ohlc { time, .. } => time
                .as_numeric()
                .and_then(crate::NumericValues::get_unit)
                .or_else(|| {
                    description
                        .x_axis_spec()
                        .units
                        .as_deref()
                        .and_then(|u| u.source.as_ref())
                }),
            _ => None,
        };
        if let Some(unit) = x_unit {
            return Ok(Some(unit.difference()?));
        }
    }
    Ok(None)
}

pub(crate) fn capture_style(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &description.payload;
    if payload.bar_spacing != BarSpacing::default() {
        if let BarSpacing::Gap { unit, value } = &payload.bar_spacing {
            if let Some(scalar) = value.get_scalar() {
                let mut table = InlineTable::new();
                table.insert("unit", Value::from(unit.name()));
                table.insert("kind", Value::from("scalar"));
                table.insert("value", array_element(scalar)?);
                fields.insert("bar_spacing", Value::InlineTable(table));
            }
        } else {
            fields.insert("bar_spacing", payload.bar_spacing.encode());
        }
    }
    if let Some(width) = &payload.bar_width {
        if let Some(scalar) = width.get_value().get_scalar() {
            let mut table = InlineTable::new();
            table.insert("unit", Value::from(width.get_unit().name()));
            table.insert("kind", Value::from("scalar"));
            table.insert("value", array_element(scalar)?);
            if let Some(physical_unit) = captured_width_physical_unit(description, width)? {
                table.insert(
                    "value_unit",
                    crate::recipe::units::encode_unit(&physical_unit)?,
                );
            }
            fields.insert("bar_width", Value::InlineTable(table));
        }
    }
    if payload.bar_align != BarAlign::default() {
        fields.insert("bar_align", Value::from(payload.bar_align.name()));
    }
    Ok(())
}

pub(crate) fn capture(
    description: &PlotDescription,
    fields: &mut InlineTable,
    context: &mut Capture,
    path: &str,
) -> Result<()> {
    let payload = &description.payload;
    if payload.bar_spacing != BarSpacing::default() {
        match &payload.bar_spacing {
            BarSpacing::Comfort | BarSpacing::Compact => {
                fields.insert("bar_spacing", payload.bar_spacing.encode());
            }
            BarSpacing::Gap { unit, value } => {
                let spacing_path = format!("{path}.bar_spacing");
                let mut table = capture_quantity(value, &spacing_path, "bar_spacing", context)?;
                table.insert("unit", Value::from(unit.name()));
                fields.insert("bar_spacing", Value::InlineTable(table));
            }
        }
    }
    if let Some(width) = &payload.bar_width {
        let width_path = format!("{path}.bar_width");
        let mut table = capture_quantity(width.get_value(), &width_path, "bar_width", context)?;
        table.insert("unit", Value::from(width.get_unit().name()));
        if let Some(physical_unit) = captured_width_physical_unit(description, width)? {
            table.insert(
                "value_unit",
                crate::recipe::units::encode_unit(&physical_unit)?,
            );
        }
        fields.insert("bar_width", Value::InlineTable(table));
    }
    if let Some(baseline) = &payload.bar_baseline {
        let scalar_unit = baseline.get_unit().or_else(|| {
            (description.kind() == crate::plots::PlotKind::Area && baseline.is_numeric_scalar())
                .then(|| description.area_configuration_unit())
                .flatten()
        });
        if let Some(value) = baseline.get_constant() {
            if let Some(unit) = scalar_unit {
                let mut tbl = InlineTable::new();
                tbl.insert("value", array_element(value)?);
                tbl.insert("unit", crate::recipe::units::encode_unit(unit)?);
                fields.insert("baseline", Value::InlineTable(tbl));
            } else {
                fields.insert("baseline", array_element(value)?);
            }
        } else if let Some(values) = baseline.get_values() {
            let baseline_path = format!("{path}.baseline");
            let mut tbl = capture_quantity(values, &baseline_path, "baseline", context)?;
            if let Some(unit) = scalar_unit {
                tbl.insert("unit", crate::recipe::units::encode_unit(unit)?);
            }
            fields.insert("baseline", Value::InlineTable(tbl));
        }
    }
    if payload.bar_align != BarAlign::default() {
        fields.insert("bar_align", Value::from(payload.bar_align.name()));
    }
    Ok(())
}
