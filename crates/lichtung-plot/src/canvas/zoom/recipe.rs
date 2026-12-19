//! Full Canvas declarations for directed zoom relationships and explicit
//! source windows. Captured geometry and derived paint marks are never stored.

use toml_edit::{Array, InlineTable, Item, Value};

use crate::{
    builder::recipe::{axis_bound_schema, decode_axis_value, encode_axis_value},
    canvas::{Canvas, ZoomRegion},
    coordinates::{AxisBound, AxisRef, AxisWindow, AxisWindow2D},
    layout::PanelPath,
    recipe::units::{decode_unit, encode_unit, unit_schema},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode, Writer},
        schema::{self as grammar, Schema},
    },
    Result,
};

fn bound_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::any_of([
        axis_bound_schema(ctx),
        grammar::object(
            [
                ("value", ctx.reference::<f64>()),
                ("unit", unit_schema(ctx)),
            ],
            &["value", "unit"],
        ),
    ])
}

const WINDOW_FIELDS: &[grammar::Field] = &[
    grammar::custom("x", true, |ctx| grammar::pair(bound_schema(ctx))),
    grammar::custom("y", true, |ctx| grammar::pair(bound_schema(ctx))),
];

fn encode_window(window: &AxisWindow) -> Result<Value> {
    let mut values = Array::new();
    for (value, unit) in [window.lower(), window.upper()]
        .into_iter()
        .zip(window.units())
    {
        if let Some(unit) = unit {
            let mut fields = InlineTable::new();
            fields.insert("value", encode_axis_value(value)?);
            fields.insert("unit", encode_unit(unit)?);
            values.push(fields);
        } else {
            values.push(encode_axis_value(value)?);
        }
    }
    Ok(values.into())
}

fn decode_window(item: &Item) -> Result<AxisWindow> {
    let values = item
        .as_array()
        .ok_or_else(|| invalid("axis window requires a two-element array"))?;
    if values.len() != 2 {
        return Err(invalid("axis window requires a two-element array"));
    }
    let bound = |index: usize| -> Result<AxisBound> {
        let item = item.get(index).expect("two endpoints");
        if let Some(unit) = item.get("unit") {
            let fields = crate::recipe::codec::table(item, &["value", "unit"])?;
            Ok(crate::units::Quantity::new(
                field::<f64>(fields, "value", None)?,
                decode_unit(unit)?,
            )?
            .into())
        } else {
            decode_axis_value(item).map(Into::into)
        }
    };
    AxisWindow::from_bounds(bound(0)?, bound(1)?)
}

impl Codec for AxisWindow2D {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, WINDOW_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, WINDOW_FIELDS)?;
        let decode = |name| -> Result<AxisWindow> {
            let item = fields
                .get(name)
                .ok_or_else(|| invalid(format!("missing source_window {name:?}")))?;
            decode_window(item)
        };
        Ok(Self::from_windows(decode("x")?, decode("y")?))
    }
}

const ZOOM_REGION_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<PanelPath>("context"),
    grammar::mandatory::<PanelPath>("zoom"),
    grammar::custom("inherit_axes", false, |_| {
        serde_json::json!({
            "type": "array",
            "items": { "enum": ["x", "y"] },
            "uniqueItems": true,
            "maxItems": 2
        })
    }),
    grammar::optional::<Option<AxisWindow2D>>("source_window"),
    grammar::optional::<bool>("show_region"),
    grammar::optional::<bool>("connectors"),
];

impl Codec for ZoomRegion {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, ZOOM_REGION_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, ZOOM_REGION_FIELDS)?;
        let context: PanelPath = field(fields, "context", None)?;
        let zoom: PanelPath = field(fields, "zoom", None)?;
        let inherit: Vec<AxisRef> = field(fields, "inherit_axes", Some(Vec::new()))?;
        let source_window: Option<AxisWindow2D> = field(fields, "source_window", Some(None))?;
        let show_region: bool = field(fields, "show_region", Some(true))?;
        let connectors: bool = field(fields, "connectors", Some(true))?;
        Ok(ZoomRegion::new(context, zoom)
            .inherit_axes(inherit)?
            .source_window(source_window)
            .show_region(show_region)
            .connectors(connectors))
    }
}

pub(in crate::canvas) const LIST: grammar::Field = grammar::custom("zoom_regions", false, |ctx| {
    grammar::array(ctx.reference::<ZoomRegion>())
});

pub(in crate::canvas) fn decode_list(item: &Item, path: &str) -> Result<Vec<ZoomRegion>> {
    array_items(item)
        .map_err(|error| error.with_prefix(path))?
        .enumerate()
        .map(|(index, entry)| {
            crate::operation::check()?;
            ZoomRegion::decode(entry, None)
                .map_err(|error| error.with_prefix(&format!("{path}[{index}]")))
        })
        .collect()
}

pub(in crate::canvas) fn encode_list(canvas: &Canvas) -> Result<Value> {
    canvas.validate_zoom_dependencies()?;
    crate::recipe::codec::try_array(canvas.get_zoom_regions(), None)
}

pub(in crate::canvas) fn install(
    mut canvas: Canvas,
    regions: Vec<ZoomRegion>,
    path: &str,
) -> Result<Canvas> {
    for (index, region) in regions.into_iter().enumerate() {
        crate::operation::check()?;
        let prefix = format!("{path}[{index}]");
        if canvas
            .region_index(region.get_context(), region.get_zoom())
            .map_err(|error| error.with_prefix(&prefix))?
            .is_some()
        {
            return Err(invalid(format!(
                "{prefix}: duplicate zoom relationship for the same context and zoom panels"
            )));
        }
        canvas = canvas
            .set_zoom_region(region)
            .map_err(|error| error.with_prefix(&prefix))?;
    }
    Ok(canvas)
}

impl TryEncode for AxisWindow2D {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("x", encode_window(self.get_x())?);
        fields.insert("y", encode_window(self.get_y())?);
        Ok(fields.into())
    }
}

impl TryEncode for ZoomRegion {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("context", self.get_context().encode());
        fields.insert("zoom", self.get_zoom().encode());
        let mut axes = Array::new();
        for axis in self.get_inherit_axes() {
            axes.push(axis.encode());
        }
        fields.insert("inherit_axes", Value::from(axes));
        if let Some(window) = self.get_source_window() {
            fields.insert(
                "source_window",
                window.encode_field(writer, "source_window")?,
            );
        }
        fields.insert("show_region", self.get_show_region().encode());
        fields.insert("connectors", self.get_connectors().encode());
        Ok(fields.into())
    }
}

// Resolve names and coordinates to the same mounted occurrence. Only linked
// plots may reuse implicit bindings; an unrelated clone stays independent.
#[derive(Default)]
pub(in crate::canvas) struct SourceGroups {
    owners: std::collections::HashMap<PanelPath, crate::data::InstanceId>,
}

impl SourceGroups {
    pub(in crate::canvas) fn collect(canvas: &Canvas) -> Result<Self> {
        use crate::canvas::reserve_canvas_range_map;
        use crate::canvas::{collect_canvas_nodes, scale::resolve_range_path};
        use crate::layout::fit;
        const OWNER: &str = "Canvas zoom binding groups";
        let nodes = collect_canvas_nodes(canvas)?;
        let mut edges = std::collections::HashMap::<PanelPath, Vec<PanelPath>>::new();
        for (level, node) in nodes.iter().enumerate() {
            for region in node.canvas.get_zoom_regions() {
                crate::operation::check()?;
                let resolve = |path| -> Result<PanelPath> {
                    let (level, index, _) = resolve_range_path(&nodes, level, path)?;
                    let node = &nodes[level];
                    Ok(node
                        .canvas
                        .placements
                        .owner_path_prefixed(&node.prefix_path, index))
                };
                let a = resolve(region.get_context())?;
                let b = resolve(region.get_zoom())?;
                reserve_canvas_range_map(&mut edges, 2, OWNER)?;
                for (from, to) in [(a.clone(), b.clone()), (b, a)] {
                    let adjacent = edges.entry(from).or_default();
                    fit::reserve_growth(adjacent, 1, OWNER)?;
                    adjacent.push(to);
                }
            }
        }
        let mut groups = Self::default();
        reserve_canvas_range_map(&mut groups.owners, edges.len(), OWNER)?;
        let mut pending = Vec::new();
        fit::reserve(&mut pending, edges.len(), OWNER)?;
        for start in edges.keys() {
            if groups.owners.contains_key(start) {
                continue;
            }
            let id = crate::data::InstanceId::new();
            pending.push(start);
            groups.owners.insert(start.clone(), id.clone());
            while let Some(path) = pending.pop() {
                crate::operation::check()?;
                for next in &edges[path] {
                    crate::operation::check()?;
                    if let std::collections::hash_map::Entry::Vacant(entry) =
                        groups.owners.entry(next.clone())
                    {
                        entry.insert(id.clone());
                        pending.push(next);
                    }
                }
            }
        }
        Ok(groups)
    }

    pub(in crate::canvas) fn group(&self, path: &PanelPath) -> Option<crate::data::InstanceId> {
        self.owners.get(path).cloned()
    }
}
