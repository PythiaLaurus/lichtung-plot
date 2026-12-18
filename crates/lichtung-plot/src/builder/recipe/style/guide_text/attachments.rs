//! Attachment names and native slots, never array indices or displayed keys.
use std::collections::HashSet;

use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    builder::{
        recipe::{admission, overrides},
        AddedLayerContent, AddedLayerEntry,
    },
    recipe::{
        codec::{array_items, field, invalid, Encode},
        figure::{plot_kind, FAMILIES},
        schema::{self as grammar, Schema},
    },
    spec::PlotKind,
    Result,
};

use super::{
    super::{
        layers::{PointText, POINT_TEXT},
        native, null_rows,
    },
    apply_key, capture_channels, capture_key, point_labels, project_channels, project_key,
    Channels, PlotDescription, ProseStyle, StyleEdit,
};

const ROW: &[grammar::Field] = &[
    grammar::custom(
        "name",
        false,
        |_| serde_json::json!({"type":"string","minLength":1,"pattern":r"^[^\u0000-\u001F\u007F-\u009F]+$"}),
    ),
    grammar::optional::<usize>("slot"),
    grammar::custom("kind", true, |_| grammar::choices(&kinds(|_| true))),
    grammar::optional::<ProseStyle>("layer_key"),
    grammar::custom("elements", false, native::schema),
    grammar::custom("element_overrides", false, |ctx| {
        overrides::element_overrides_schema(ctx, true)
    }),
    grammar::optional::<ProseStyle>("color_label"),
    grammar::optional::<ProseStyle>("raincloud_hue_label"),
    grammar::optional::<ProseStyle>("point_size_label"),
    grammar::optional::<ProseStyle>("line_width_label"),
    grammar::custom("labels_at", false, point_labels::style_schema),
    grammar::custom(null_rows::FIELD, false, null_rows::schema),
    grammar::custom("point_layers", false, |ctx| {
        grammar::array(grammar::record(ctx, POINT_TEXT))
    }),
];

fn kinds(accept: impl Fn(PlotKind) -> bool) -> Vec<&'static str> {
    std::iter::once("authored")
        .chain(
            FAMILIES
                .iter()
                .filter_map(|&(kind, name)| accept(kind).then_some(name)),
        )
        .collect()
}

pub(in super::super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("AttachedGuideStyles", |ctx| {
        let mut row = grammar::with(
            grammar::record(ctx, ROW),
            grammar::exclusive(&["name", "slot"]),
        );
        for field in &ROW[4..] {
            let forbidden = if field.name == "elements" {
                kinds(|_| true).into_iter().skip(1).collect()
            } else {
                kinds(|kind| !admission::permits(kind, field.name))
            };
            row = grammar::with(
                row,
                serde_json::json!({
                    "if":{"properties":{"kind":grammar::choices(&forbidden)}},
                    "then":grammar::forbidden(&[field.name])
                }),
            );
        }
        grammar::array(grammar::with(row, serde_json::json!({"minProperties":3})))
    })
}

#[derive(PartialEq, Eq, Hash)]
enum Address {
    Name(String),
    Slot(usize),
}

impl Address {
    fn read(fields: &dyn TableLike) -> Result<Self> {
        match (fields.get("name"), fields.get("slot")) {
            (Some(_), None) => {
                let name = field::<String>(fields, "name", None)?;
                if name.is_empty() || name.chars().any(char::is_control) {
                    return Err(invalid("invalid attachment name"));
                }
                Ok(Self::Name(name))
            }
            (None, Some(_)) => field(fields, "slot", None).map(Self::Slot),
            _ => Err(invalid("expected exactly one attachment name or slot")),
        }
    }
    fn matches(&self, entry: &AddedLayerEntry) -> bool {
        match self {
            Self::Name(name) => entry.name() == Some(name),
            Self::Slot(slot) => entry.name().is_none() && entry.slot == *slot,
        }
    }
}

fn push(rows: &mut Array, mut row: InlineTable, kind: &str, name: Option<&str>, slot: usize) {
    if row.is_empty() {
        return;
    }
    if let Some(name) = name {
        row.insert("name", name.into());
    } else {
        row.insert("slot", slot.encode());
    }
    row.insert("kind", kind.into());
    rows.push(Value::from(row));
}

fn points<T>(
    items: impl Iterator<Item = T>,
    fields: &mut InlineTable,
    encode: impl Fn(T, &mut InlineTable) -> Result<()>,
) -> Result<()> {
    let mut layers = Array::new();
    for (i, item) in items.enumerate() {
        let mut point = InlineTable::new();
        encode(item, &mut point).map_err(|e| e.with_prefix(&format!("point_layers[{i}]")))?;
        if point.is_empty() {
            continue;
        }
        while layers.len() < i {
            layers.push(Value::from(InlineTable::new()));
        }
        layers.push(Value::from(point));
    }
    if !layers.is_empty() {
        fields.insert("point_layers", layers.into());
    }
    Ok(())
}

fn capture_row(entry: &AddedLayerEntry, rows: &mut Array) -> Result<()> {
    let mut row = InlineTable::new();
    let kind = if let Some(sci) = entry.as_scientific() {
        let source = &sci.source;
        // Both inherited and explicit keys live in this single effective slot.
        capture_key(&source.payload.series_key, "layer_key", &mut row)?;
        capture_channels(source, &mut row)?;
        null_rows::capture(source.heatmap_null_row_annotations_spec(), &mut row)?;
        points(source.point_layers().iter(), &mut row, PointText::capture)?;
        if let Some(styles) = overrides::capture_element_overrides(source, None, true)? {
            row.insert("element_overrides", styles);
        }
        source.kind().name()
    } else {
        let layer = entry.as_authored().expect("authored attachment");
        capture_key(&layer.layer_key, "layer_key", &mut row)?;
        native::capture(layer, &mut row)?;
        "authored"
    };
    push(rows, row, kind, entry.name(), entry.slot);
    Ok(())
}

pub(super) fn capture(plot: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let mut rows = Array::new();
    for (i, entry) in plot.added_layers_spec().iter().enumerate() {
        capture_row(entry, &mut rows).map_err(|e| e.with_prefix(&format!("added_layers[{i}]")))?;
    }
    if !rows.is_empty() {
        fields.insert("added_layers", rows.into());
    }
    Ok(())
}

fn project_row(item: &Item, rows: &mut Array) -> Result<()> {
    let mut row = InlineTable::new();
    let source = item.get("plot");
    // Even an explicit Auto or Hidden wins over the source's declaration.
    let key = item.get("layer_key").or_else(|| source?.get("series_key"));
    project_key(key, "layer_key", &mut row)?;
    let kind = if let Some(plot) = source {
        crate::builder::recipe::paths::check_plot_markers(plot)?;
        project_channels(plot, &mut row)?;
        let source = plot
            .as_table_like()
            .ok_or_else(|| invalid("expected a plot"))?;
        null_rows::project(source, &mut row)?;
        if let Some(items) = plot.get("point_layers") {
            points(array_items(items)?, &mut row, PointText::project)?;
        }
        if let Some(styles) = overrides::project_style_overrides_from_source(source)? {
            row.insert("element_overrides", styles);
        }
        plot.get("kind")
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("missing scientific plot kind"))?
    } else {
        native::project(item, &mut row)?;
        "authored"
    };
    let slot = field(
        item.as_table_like()
            .ok_or_else(|| invalid("expected layer"))?,
        "slot",
        None,
    )?;
    push(
        rows,
        row,
        kind,
        item.get("name").and_then(Item::as_str),
        slot,
    );
    Ok(())
}

pub(super) fn project(item: &Item, fields: &mut InlineTable) -> Result<()> {
    let mut rows = Array::new();
    if let Some(items) = item.get("added_layers") {
        for (i, entry) in array_items(items)?.enumerate() {
            project_row(entry, &mut rows)
                .map_err(|e| e.with_prefix(&format!("added_layers[{i}]")))?;
        }
    }
    if !rows.is_empty() {
        fields.insert("added_layers", rows.into());
    }
    Ok(())
}

struct Request {
    key: ProseStyle,
    source: Option<(PlotKind, Channels)>,
    points: Vec<(usize, PointText)>,
    rows: null_rows::NullRows,
    elements: native::Elements,
    overrides: Vec<overrides::PortableOverrideEntry>,
}

impl Request {
    fn read(item: &Item) -> Result<(Address, Self)> {
        let fields = grammar::record_fields(item, ROW)?;
        let address = Address::read(fields)?;
        if fields.len() < 3 {
            return Err(invalid("missing attachment text appearance"));
        }
        let kind = field::<String>(fields, "kind", None)?;
        let source = if kind == "authored" {
            if ROW[5..].iter().any(|f| fields.contains_key(f.name)) {
                return Err(invalid(
                    "authored layers accept only layer_key and elements",
                ));
            }
            None
        } else {
            if fields.contains_key("elements") {
                return Err(invalid("elements require an authored layer"));
            }
            let kind = plot_kind(&kind)?;
            admission::validate_family(fields, kind, "plot")?;
            Some((kind, Channels::read(fields)?))
        };
        let mut points = Vec::new();
        if let Some(items) = fields.get("point_layers") {
            for (i, p) in array_items(items)?.enumerate() {
                let fields = grammar::record_fields(p, POINT_TEXT)
                    .map_err(|e| e.with_prefix(&format!("point_layers[{i}]")))?;
                if !fields.is_empty() {
                    points.push((
                        i,
                        PointText::read(fields)
                            .map_err(|e| e.with_prefix(&format!("point_layers[{i}]")))?,
                    ));
                }
            }
        }
        Ok((
            address,
            Self {
                key: ProseStyle::read(fields, "layer_key")?,
                source,
                points,
                rows: null_rows::NullRows::read(fields)?,
                elements: native::Elements::read(fields)?,
                overrides: fields
                    .get("element_overrides")
                    .map(|item| overrides::decode_element_overrides(item, true))
                    .transpose()?
                    .unwrap_or_default(),
            },
        ))
    }

    fn apply(self, entry: &mut AddedLayerEntry) -> Result<()> {
        match (self.source, &mut entry.content) {
            (None, AddedLayerContent::Authored(layer)) => {
                if !self.key.is_empty() {
                    apply_key(&self.key, &mut layer.layer_key, "layer_key")?;
                }
                self.elements.apply(layer)
            }
            (Some((kind, channels)), AddedLayerContent::Scientific(layer))
                if layer.source.kind() == kind =>
            {
                let plot = &mut layer.source;
                if !self.key.is_empty() {
                    apply_key(&self.key, &mut plot.payload_mut().series_key, "layer_key")?;
                }
                channels.apply(plot)?;
                self.rows.apply(plot)?;
                for (i, point) in self.points {
                    let path = format!("point_layers[{i}]");
                    let target =
                        plot.payload_mut().point_layers.get_mut(i).ok_or_else(|| {
                            invalid(format!("{path}: missing target point layer"))
                        })?;
                    point.apply(target).map_err(|e| e.with_prefix(&path))?;
                }
                overrides::apply_element_overrides(plot, self.overrides)
            }
            _ => Err(invalid("incompatible attachment kind")),
        }
    }
}

pub(super) fn read(fields: &dyn TableLike) -> Result<StyleEdit> {
    let mut requests = Vec::new();
    if let Some(rows) = fields.get("added_layers") {
        for (i, item) in array_items(rows)?.enumerate() {
            let path = format!("added_layers[{i}]");
            let (address, request) = Request::read(item).map_err(|e| e.with_prefix(&path))?;
            requests.push((address, request, path));
        }
    }
    let mut seen = HashSet::new();
    for (address, _, path) in &requests {
        if !seen.insert(address) {
            return Err(invalid(format!("{path}: duplicate layer address")));
        }
    }
    Ok(Box::new(move |plot| {
        for (address, request, path) in requests {
            let mut matches = plot
                .added_layers_mut()
                .iter_mut()
                .filter(|e| address.matches(e));
            let target = matches
                .next()
                .ok_or_else(|| invalid(format!("{path}: missing target layer")))?;
            if matches.next().is_some() {
                return Err(invalid(format!("{path}: ambiguous target layer")));
            }
            request.apply(target).map_err(|e| e.with_prefix(&path))?;
        }
        Ok(())
    }))
}
