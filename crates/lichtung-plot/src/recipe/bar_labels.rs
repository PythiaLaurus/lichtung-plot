//! Portable recipe codec, capture, resolution, and schema for [`BarLabels`].

use toml_edit::{InlineTable, Item, TableLike, Value};

use super::{
    capture::Capture,
    codec::{field, invalid, table, Codec, Encode, TryEncode, Writer},
    declaration::{BindingRequirement, BindingValueType, Group},
    plot_input::{axis_binding_type, read_duration_unit, resolve_axis},
    resolve::{DataReference, Resolver},
    schema::Schema,
};
use crate::data::{
    AxisValues, CellValueData, CellValues, DurationUnit, GroupDimensionRef, GroupKeys, RawKey,
};
use crate::spec::{BarLabelAnchor, BarLabelPaddingValues, BarLabelText, BarLabelValue, BarLabels};
use crate::text::TextLayout;
use crate::{Color, Result};

const FIELDS: &[&str] = &[
    "value",
    "anchor",
    "text",
    "keyed_text",
    "padding",
    "padding_values",
    "keyed_padding",
    "layout",
    "color",
    "alpha",
];

const KEYED_AXIS_FIELDS: &[&str] = &[
    "kind",
    "value",
    "value_type",
    "value_cf_time",
    "value_duration_unit",
];

fn keyed_table_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["keys", "columns", "values"],
        "properties": {
            "keys": {
                "type": "array",
                "items": { "type": "string" }
            },
            "columns": {
                "type": "object",
                "additionalProperties": { "type": "object" }
            },
            "values": {}
        }
    })
}

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "value": { "enum": ["endpoint", "segment"] },
            "anchor": { "enum": ["center", "edge", "error_end"] },
            "text": DataReference::vector_schema(ctx),
            "keyed_text": keyed_table_schema(),
            "padding": ctx.reference::<f64>(),
            "padding_values": DataReference::vector_schema(ctx),
            "keyed_padding": keyed_table_schema(),
            "layout": ctx.reference::<TextLayout>(),
            "color": ctx.reference::<Color>(),
            "alpha": { "type": "number", "minimum": 0.0, "maximum": 1.0 }
        }
    })
}

pub(crate) fn style_schema(ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "value": { "enum": ["endpoint", "segment"] },
            "anchor": { "enum": ["center", "edge", "error_end"] },
            "padding": ctx.reference::<f64>(),
            "layout": ctx.reference::<TextLayout>(),
            "color": ctx.reference::<Color>(),
            "alpha": { "type": "number", "minimum": 0.0, "maximum": 1.0 }
        }
    })
}

enum KeyedValueKind {
    Text,
    Numeric,
}

struct KeyedPlan {
    dimensions: Vec<String>,
    columns: Vec<(BindingRequirement, String, DurationUnit)>,
    values: BindingRequirement,
    kind: KeyedValueKind,
}

impl KeyedPlan {
    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<CellValues> {
        let mut key_columns = Vec::with_capacity(self.columns.len());
        for (requirement, kind, duration) in self.columns {
            key_columns.push(resolve_axis(&requirement, &kind, duration, resolver)?);
        }
        let dimensions = self
            .dimensions
            .into_iter()
            .map(GroupDimensionRef::from)
            .collect();
        let keys = GroupKeys::new(dimensions, key_columns)?;
        let cell_values = match self.kind {
            KeyedValueKind::Text => CellValueData::Text(
                resolver
                    .literal_text(&self.values.reference)
                    .map_err(|error| self.values.context(error))?,
            ),
            KeyedValueKind::Numeric => CellValueData::Numeric(self.values.numeric(resolver)?),
        };
        CellValues::keyed(keys, cell_values)
    }
}

enum ContentPlan {
    Value(BarLabelValue),
    Text(BindingRequirement),
    KeyedText(KeyedPlan),
}

enum PaddingPlan {
    Default,
    Fixed(f64),
    Values(BindingRequirement),
    Keyed(KeyedPlan),
}

pub(crate) struct Plan {
    content: ContentPlan,
    anchor: BarLabelAnchor,
    padding: PaddingPlan,
    layout: Option<TextLayout>,
    color: Option<Color>,
    alpha: Option<f64>,
}

impl Plan {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<BarLabels> {
        let mut labels = match self.content {
            ContentPlan::Value(BarLabelValue::Endpoint) => BarLabels::endpoint(),
            ContentPlan::Value(BarLabelValue::Segment) => BarLabels::segment(),
            ContentPlan::Text(req) => {
                let text = resolver
                    .literal_text(&req.reference)
                    .map_err(|error| req.context(error))?;
                BarLabels::text(text)
            }
            ContentPlan::KeyedText(keyed) => BarLabels::text_keyed(keyed.resolve(resolver)?)?,
        };
        labels = labels.anchor(self.anchor);
        labels = match self.padding {
            PaddingPlan::Default => labels,
            PaddingPlan::Fixed(px) => labels.padding(px)?,
            PaddingPlan::Values(req) => labels.padding_values(req.numeric(resolver)?),
            PaddingPlan::Keyed(keyed) => labels.padding_keyed(keyed.resolve(resolver)?)?,
        };
        if let Some(layout) = self.layout {
            labels = labels.layout(layout);
        }
        if let Some(color) = self.color {
            labels = labels.color(color);
        }
        if let Some(alpha) = self.alpha {
            labels = labels.alpha(alpha)?;
        }
        Ok(labels)
    }
}

fn parse_keyed_axis_column(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<(BindingRequirement, String, DurationUnit)> {
    let mut group = Group::new(
        item,
        KEYED_AXIS_FIELDS,
        path,
        domain,
        fallback,
        requirements,
    )?;
    let kind: String = field(group.fields, "value_type", Some("category".to_owned()))?;
    let duration = read_duration_unit(group.fields, "value_duration_unit", &kind)?;
    let requirement = group.required("value", axis_binding_type(&kind, true)?)?;
    Ok((requirement, kind, duration))
}

fn parse_keyed_table(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    kind: KeyedValueKind,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<KeyedPlan> {
    let fields = table(item, &["keys", "columns", "values"])?;
    let keys = fields
        .get("keys")
        .ok_or_else(|| invalid(format!("{path}.keys is required")))?
        .as_array()
        .ok_or_else(|| invalid(format!("{path}.keys must be an array of strings")))?;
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
    let mut columns = Vec::with_capacity(dimensions.len());
    for name in &dimensions {
        let column_path = format!("{path}.columns.{name}");
        let column_item = columns_fields
            .get(name)
            .ok_or_else(|| invalid(format!("{path}: missing key column {name:?}")))?;
        columns.push(parse_keyed_axis_column(
            column_item,
            &column_path,
            domain,
            fallback,
            requirements,
        )?);
    }
    let value_type = match kind {
        KeyedValueKind::Text => BindingValueType::TextValues,
        KeyedValueKind::Numeric => BindingValueType::Numeric,
    };
    let mut value_group = Group::new(
        item,
        &["keys", "columns", "values"],
        path,
        domain,
        fallback,
        requirements,
    )?;
    let values = value_group.required("values", value_type)?;
    Ok(KeyedPlan {
        dimensions,
        columns,
        values,
        kind,
    })
}

pub(crate) fn read(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Option<Plan>> {
    let Some(item) = fields.get("bar_labels") else {
        return Ok(None);
    };
    let label_path = format!("{path}.bar_labels");
    let entity_domain = format!("{path}.bar_labels");
    let label_fields = table(item, FIELDS)?;

    let has_value = label_fields.contains_key("value");
    let has_text = label_fields.contains_key("text");
    let has_keyed_text = label_fields.contains_key("keyed_text");
    if usize::from(has_value) + usize::from(has_text) + usize::from(has_keyed_text) > 1 {
        return Err(invalid(
            "bar_labels accepts at most one of value, text, or keyed_text",
        ));
    }
    let content = if has_value {
        let name: String = field(label_fields, "value", None)?;
        ContentPlan::Value(BarLabelValue::parse(&name)?)
    } else if has_text {
        let mut group = Group::new(
            item,
            FIELDS,
            &label_path,
            &entity_domain,
            fallback,
            requirements,
        )?;
        ContentPlan::Text(group.required("text", BindingValueType::TextValues)?)
    } else if let Some(keyed) = label_fields.get("keyed_text") {
        ContentPlan::KeyedText(parse_keyed_table(
            keyed,
            &format!("{label_path}.keyed_text"),
            &format!("{entity_domain}.text"),
            None,
            KeyedValueKind::Text,
            requirements,
        )?)
    } else {
        ContentPlan::Value(BarLabelValue::Endpoint)
    };

    let anchor = if let Some(anchor_item) = label_fields.get("anchor") {
        let name = anchor_item
            .as_str()
            .ok_or_else(|| invalid("bar_labels.anchor must be a string"))?;
        BarLabelAnchor::parse(name)?
    } else {
        BarLabelAnchor::Edge
    };

    let has_padding = label_fields.contains_key("padding");
    let has_padding_values = label_fields.contains_key("padding_values");
    let has_keyed_padding = label_fields.contains_key("keyed_padding");
    if usize::from(has_padding) + usize::from(has_padding_values) + usize::from(has_keyed_padding)
        > 1
    {
        return Err(invalid(
            "bar_labels accepts at most one of padding, padding_values, or keyed_padding",
        ));
    }
    let padding = if has_padding {
        let px: f64 = field(label_fields, "padding", None)?;
        if !px.is_finite() {
            return Err(invalid("bar_labels.padding must be finite CSS px"));
        }
        PaddingPlan::Fixed(px)
    } else if has_padding_values {
        let mut group = Group::new(
            item,
            FIELDS,
            &label_path,
            &entity_domain,
            fallback,
            requirements,
        )?;
        PaddingPlan::Values(group.required("padding_values", BindingValueType::Numeric)?)
    } else if let Some(keyed) = label_fields.get("keyed_padding") {
        PaddingPlan::Keyed(parse_keyed_table(
            keyed,
            &format!("{label_path}.keyed_padding"),
            &format!("{entity_domain}.padding"),
            None,
            KeyedValueKind::Numeric,
            requirements,
        )?)
    } else {
        PaddingPlan::Default
    };

    let layout: Option<TextLayout> = field(label_fields, "layout", Some(None))?;
    let color: Option<Color> = field(label_fields, "color", Some(None))?;
    let alpha: Option<f64> = field(label_fields, "alpha", Some(None))?;
    if let Some(alpha) = alpha {
        crate::alpha::validated_alpha(alpha)?;
    }

    Ok(Some(Plan {
        content,
        anchor,
        padding,
        layout,
        color,
        alpha,
    }))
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

fn capture_key_axis(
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
                "raw-key vectors are not supported for keyed bar label keys",
            ))
        }
    }
    fields.insert("value_type", Value::from(axis_kind(values)));
    Ok(fields)
}

fn capture_keyed_table(
    cells: &CellValues,
    path: &str,
    role: &str,
    context: &mut Capture,
) -> Result<InlineTable> {
    let mut keyed = InlineTable::new();
    let mut names = toml_edit::Array::new();
    let mut dimensions = Vec::with_capacity(cells.keys().dimensions().len());
    for dimension in cells.keys().dimensions() {
        let GroupDimensionRef::Named(name) = dimension else {
            return Err(invalid(
                "keyed bar label tables require named key dimensions",
            ));
        };
        let RawKey::String(name) = name else {
            return Err(invalid("keyed bar label dimension names must be strings"));
        };
        names.push(name.as_str());
        dimensions.push(name.clone());
    }
    keyed.insert("keys", Value::Array(names));
    let mut columns = InlineTable::new();
    for (name, column) in dimensions.iter().zip(cells.keys().columns().iter()) {
        let col_path = format!("{path}.columns.{name}");
        let col_fields = capture_key_axis(column, &col_path, name, context)?;
        columns.insert(name.as_str(), Value::InlineTable(col_fields));
    }
    keyed.insert("columns", Value::InlineTable(columns));
    let val_path = format!("{path}.values");
    let value = match cells.values() {
        CellValueData::Text(values) => context.text_values(values, role, &val_path)?,
        CellValueData::Numeric(values) => context.numeric(values, role, &val_path)?,
        _ => {
            return Err(invalid(
                "keyed bar label values must be text or numeric CSS px",
            ))
        }
    };
    keyed.insert("values", value);
    Ok(keyed)
}

pub(crate) fn capture(
    spec: &BarLabels,
    context: &mut Capture,
    path: &str,
    writer: Writer<'_>,
) -> Result<Value> {
    let label_path = format!("{path}.bar_labels");
    let mut fields = InlineTable::new();
    if let Some(value) = spec.get_value() {
        fields.insert("value", Value::from(value.name()));
    } else if let Some(text) = spec.get_text() {
        match text {
            BarLabelText::Values(values) => {
                fields.insert(
                    "text",
                    context.text_values(values, "text", &format!("{label_path}.text"))?,
                );
            }
            BarLabelText::Keyed(cells) => {
                fields.insert(
                    "keyed_text",
                    Value::InlineTable(capture_keyed_table(
                        cells,
                        &format!("{label_path}.keyed_text"),
                        "text",
                        context,
                    )?),
                );
            }
        }
    }
    fields.insert("anchor", Value::from(spec.get_anchor().name()));
    if let Some(px) = spec.get_padding() {
        fields.insert("padding", px.encode());
    } else if let Some(padding) = spec.get_padding_values() {
        match padding {
            BarLabelPaddingValues::Values(values) => {
                fields.insert(
                    "padding_values",
                    context.numeric(values, "padding", &format!("{label_path}.padding_values"))?,
                );
            }
            BarLabelPaddingValues::Keyed(cells) => {
                fields.insert(
                    "keyed_padding",
                    Value::InlineTable(capture_keyed_table(
                        cells,
                        &format!("{label_path}.keyed_padding"),
                        "padding",
                        context,
                    )?),
                );
            }
        }
    }
    if let Some(layout) = spec.get_layout() {
        fields.insert("layout", layout.encode_field(writer, "layout")?);
    }
    if let Some(color) = spec.get_color() {
        fields.insert("color", color.encode());
    }
    if let Some(alpha) = spec.get_alpha() {
        fields.insert("alpha", alpha.encode());
    }
    Ok(Value::InlineTable(fields))
}

pub(crate) fn decode_static(item: &Item) -> Result<BarLabels> {
    let fields = table(
        item,
        &["value", "anchor", "padding", "layout", "color", "alpha"],
    )?;
    let mut labels = if let Some(item) = fields.get("value") {
        let name = item
            .as_str()
            .ok_or_else(|| invalid("bar_labels.value must be a string"))?;
        match BarLabelValue::parse(name)? {
            BarLabelValue::Endpoint => BarLabels::endpoint(),
            BarLabelValue::Segment => BarLabels::segment(),
        }
    } else {
        BarLabels::endpoint()
    };
    if let Some(item) = fields.get("anchor") {
        let name = item
            .as_str()
            .ok_or_else(|| invalid("bar_labels.anchor must be a string"))?;
        labels = labels.anchor(BarLabelAnchor::parse(name)?);
    }
    if let Some(item) = fields.get("padding") {
        let px = <f64 as Codec>::decode(item, None)?;
        labels = labels.padding(px)?;
    }
    if let Some(layout) = field::<Option<TextLayout>>(fields, "layout", Some(None))? {
        labels = labels.layout(layout);
    }
    if let Some(color) = field::<Option<Color>>(fields, "color", Some(None))? {
        labels = labels.color(color);
    }
    if let Some(alpha) = field::<Option<f64>>(fields, "alpha", Some(None))? {
        labels = labels.alpha(alpha)?;
    }
    Ok(labels)
}
