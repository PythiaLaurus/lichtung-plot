//! Whole channels owned by one mounted declaration. The draw keeps its own
//! input contract, and member overrides never acquire a data binding.
use super::{
    array_items, color_channel_schema, decode_selector, decode_size_scale, decode_width_scale,
    encode_size_scale, encode_width_scale, grammar, invalid, ops, paths, plot_line_width_schema,
    plot_point_size_schema, read_color_channel, record_field_to_edit, BindingValueType, Capture,
    ElementEdit, ElementEditField as Field, ElementEditValue, Group, InlineTable, Inputs, Item,
    LocalEditRecord, PlotDescription, PortableOverrideEntry, PortableSelector, Result, Schema,
    Value,
};
use crate::builder::{
    mount::MountEdits,
    recipe::{extras::Supply, opacity},
};
use toml_edit::Array;

const CHANNELS: [Field; 6] = [
    Field::PointColor,
    Field::PointSize,
    Field::LineWidth,
    Field::PointAlpha,
    Field::LineAlpha,
    Field::FillAlpha,
];

pub(in crate::builder::recipe) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("MountedChannels", |ctx| {
        let mut selector = super::element_overrides_schema(ctx, false)["items"]["properties"]["selector"].take();
        for name in ["panel", "row_slot", "row_id", "group", "member"] {
            selector["properties"][name] = false.into();
        }
        let alpha = grammar::with(opacity::schema(ctx), grammar::primitive("object"));
        let mapped = grammar::required(&["values"]);
        let row = serde_json::json!({
            "type":"object", "required":["selector"], "minProperties":2,
            "additionalProperties":false,
            "properties":{
                "selector":selector,
                "point_color":grammar::with(color_channel_schema(ctx, false),grammar::forbidden(&["color"])),
                "point_size":grammar::with(plot_point_size_schema(ctx),mapped.clone()),
                "line_width":grammar::with(plot_line_width_schema(ctx),mapped),
                "point_alpha":alpha, "line_alpha":alpha, "fill_alpha":alpha
            }
        });
        grammar::with(grammar::array(row), serde_json::json!({"minItems":1}))
    })
}

pub(super) fn mapped(values: &LocalEditRecord) -> impl Iterator<Item = ElementEdit> + '_ {
    CHANNELS
        .into_iter()
        .filter_map(|field| record_field_to_edit(values, field))
        .filter(ops::edit_is_mapped)
}

pub(in crate::builder::recipe) fn capture(
    child: &PlotDescription,
    edits: &MountEdits,
    parent: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut owners = Vec::new();
    for (key, state) in &edits.properties {
        let mut channels = mapped(&state.values).peekable();
        if channels.peek().is_none() {
            continue;
        }
        let selector = PortableSelector::from_key(child, key, false)
            .ok_or_else(|| invalid("channels: missing mounted declaration"))?
            .encode()?;
        owners.push((selector, channels));
    }
    // Allocate binding names only after ordering the actual owners.
    owners.sort_by_cached_key(|(selector, _)| selector.to_string());
    let mut rows = Array::new();
    for (selector, channels) in owners {
        let mut row = InlineTable::new();
        row.insert("selector", selector.into());
        for edit in channels {
            let name = edit.field.as_str();
            let path = format!("{parent}.channels[{}].{name}", rows.len());
            let value = capture_channel(ctx, edit, &path)?;
            row.insert(name, value);
        }
        rows.push(row);
    }
    if !rows.is_empty() {
        fields.insert("channels", rows.into());
    }
    Ok(())
}

pub(in crate::builder::recipe) fn read(
    item: &Item,
    parent: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    entries: &mut Vec<PortableOverrideEntry>,
) -> Result<()> {
    let rows = array_items(item)?;
    if rows.len() == 0 {
        return Err(invalid("channels requires at least one declaration"));
    }
    for (index, row) in rows.enumerate() {
        let owner = format!("{parent}.channels[{index}]");
        let row = super::table_checked(row, |name| {
            name == "selector" || CHANNELS.iter().any(|f| f.as_str() == name)
        })
        .map_err(|e| e.with_prefix(&owner))?;
        let selector = decode_selector(
            row.get("selector")
                .ok_or_else(|| invalid(format!("{owner}: missing selector")))?,
            false,
        )
        .map_err(|e| e.with_prefix(&owner))?;
        if selector.selection.is_some() || selector.panel.is_some() || row.len() == 1 {
            return Err(invalid(format!(
                "{owner}: expected channels on a whole local declaration"
            )));
        }
        let entry = if let Some(entry) = entries.iter_mut().find(|e| e.selector == selector) {
            entry
        } else {
            entries.push(PortableOverrideEntry {
                selector,
                style_only: false,
                text_appearance: None,
                paths: paths::Fields::default(),
                record: LocalEditRecord::default(),
                set_fields: Vec::new(),
                channels: Vec::new(),
            });
            entries.last_mut().expect("pushed owner")
        };
        for field in CHANNELS {
            let Some(item) = row.get(field.as_str()) else {
                continue;
            };
            let path = format!("{owner}.{}", field.as_str());
            if entry.set_fields.contains(&field) {
                return Err(invalid(format!("{path}: duplicate owning field")));
            }
            if field == Field::PointColor
                && item.get("kind").and_then(Item::as_str) == Some("fixed")
            {
                return Err(invalid(format!("{path}: use properties for a fixed color")));
            }
            let build = read_channel(item, field, &owner, &path, fallback, inputs)
                .map_err(|e| e.with_prefix(&path))?;
            entry.channels.push((index, build));
            entry.set_fields.push(field);
        }
        entry
            .set_fields
            .sort_by_key(|f| super::restoration_order(*f));
    }
    Ok(())
}

fn read_channel(
    item: &Item,
    field: Field,
    owner: &str,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Supply<ElementEdit>> {
    let domain = format!("{owner}.rows");
    let requirements = &mut inputs.bindings;
    match field {
        Field::PointColor => {
            let color =
                read_color_channel(item, path, owner, &domain, false, fallback, requirements)?;
            Ok(Box::new(move |r| Ok(ElementEdit::point_color(color(r)?))))
        }
        Field::PointSize | Field::LineWidth => {
            let mut group = Group::new(
                item,
                &["binding", "values", "scale"],
                path,
                &domain,
                fallback,
                requirements,
            )?;
            let values = group.required("values", BindingValueType::Numeric)?;
            let scale = group.fields.get("scale");
            if field == Field::PointSize {
                let scale = scale
                    .map(decode_size_scale)
                    .transpose()?
                    .unwrap_or_default();
                Ok(Box::new(move |r| {
                    Ok(ElementEdit::point_size_mapped(values.numeric(r)?, scale))
                }))
            } else {
                let scale = scale
                    .map(decode_width_scale)
                    .transpose()?
                    .unwrap_or_default();
                Ok(Box::new(move |r| {
                    Ok(ElementEdit::line_width_mapped(values.numeric(r)?, scale))
                }))
            }
        }
        Field::PointAlpha | Field::LineAlpha | Field::FillAlpha => {
            if item.as_table_like().is_none() {
                return Err(invalid("expected an Alpha mapping"));
            }
            let alpha = opacity::read(item, path, &domain, None, fallback, fallback, requirements)?;
            Ok(Box::new(move |r| {
                Ok(ElementEdit {
                    field,
                    value: ElementEditValue::Alpha(alpha(r)?),
                })
            }))
        }
        _ => Err(invalid("unsupported mounted channel")),
    }
}

fn capture_channel(ctx: &mut Capture, edit: ElementEdit, path: &str) -> Result<Value> {
    let name = edit.field.as_str();
    let numeric =
        |ctx: &mut Capture, values: &crate::NumericValues, scale: Value| -> Result<Value> {
            let mut channel = InlineTable::new();
            channel.insert(
                "values",
                ctx.numeric(values, name, &format!("{path}.values"))?,
            );
            channel.insert("scale", scale);
            Ok(channel.into())
        };
    match edit.value {
        ElementEditValue::ColorChannel(color) => super::capture_color_channel(&color, ctx, path),
        ElementEditValue::SizeMapped(values, scale) => {
            numeric(ctx, &values, encode_size_scale(&scale)?)
        }
        ElementEditValue::WidthMapped(values, scale) => {
            numeric(ctx, &values, encode_width_scale(&scale)?)
        }
        ElementEditValue::Alpha(alpha) => opacity::capture(&alpha, ctx, name, path),
        _ => return Err(invalid(format!("{path}: unsupported mapped channel"))),
    }
    .map_err(|e| e.with_prefix(path))
}

pub(in crate::builder::recipe) const LAYER_CHANNELS: grammar::Field =
    grammar::custom("layer_channels", false, |ctx| {
        ctx.named("MountedLayerChannels", |ctx| {
            let mapped = |schema| grammar::with(schema, grammar::required(&["values"]));
            let input = |schema| grammar::one_of([grammar::literal(false), schema]);
            let row = grammar::object(
                [
                    ("layer", ctx.reference::<usize>()),
                    ("point_color", input(color_channel_schema(ctx, false))),
                    ("point_size", input(mapped(plot_point_size_schema(ctx)))),
                    ("line_width", input(mapped(plot_line_width_schema(ctx)))),
                ],
                &["layer"],
            );
            grammar::with(
                grammar::array(grammar::with(row, serde_json::json!({"minProperties":2}))),
                serde_json::json!({"minItems":1}),
            )
        })
    });

pub(super) type LayerInputs = std::collections::BTreeMap<usize, Vec<Supply<ElementEdit>>>;

pub(super) fn read_layers(
    item: &Item,
    parent: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<LayerInputs> {
    let mut layers = LayerInputs::new();
    for (i, row) in array_items(item)?.enumerate() {
        let owner = format!("{parent}.layer_channels[{i}]");
        let fields = super::table(row, &["layer", "point_color", "point_size", "line_width"])?;
        let slot = super::field(fields, "layer", None)?;
        let mut values: Vec<Supply<ElementEdit>> = Vec::new();
        for field in [Field::PointColor, Field::PointSize, Field::LineWidth] {
            let Some(item) = fields.get(field.as_str()) else {
                continue;
            };
            let path = format!("{owner}.{}", field.as_str());
            if item.as_bool() == Some(false) {
                values.push(Box::new(move |_| Ok(ElementEdit::clear(field))));
            } else {
                values.push(
                    read_channel(item, field, &owner, &path, fallback, inputs)
                        .map_err(|e| e.with_prefix(&path))?,
                );
            }
        }
        if values.is_empty() || layers.insert(slot, values).is_some() {
            return Err(invalid(format!(
                "{owner}: expected one set of inputs per layer"
            )));
        }
    }
    if layers.is_empty() {
        return Err(invalid("empty layer_channels"));
    }
    Ok(layers)
}

pub(super) fn capture_layers(
    layers: std::collections::BTreeMap<usize, Vec<ElementEdit>>,
    parent: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    use crate::recipe::codec::Encode;
    let mut rows = Array::new();
    for (slot, mut inputs) in layers {
        let mut row = InlineTable::new();
        row.insert("layer", slot.encode());
        inputs.sort_by_key(|edit| edit.field.as_str());
        for edit in inputs {
            let name = edit.field.as_str();
            let path = format!("{parent}.layer_channels[{}].{name}", rows.len());
            let value = if matches!(edit.value, ElementEditValue::Clear) {
                false.into()
            } else {
                capture_channel(ctx, edit, &path)?
            };
            row.insert(name, value);
        }
        rows.push(row);
    }
    if !rows.is_empty() {
        fields.insert("layer_channels", rows.into());
    }
    Ok(())
}
