//! Data-facet declarations. Keep selectors and draws, never a grid of the
//! original table's projected child results.
use std::sync::Arc;

use toml_edit::{Array, InlineTable, Item, Value};

use super::{FacetLayout, Faceted, Mapping};
use crate::{
    data::{
        source::{collect_source, source_arc},
        RawKey,
    },
    layout::FacetMarginMode,
    recipe::{
        capture::{check_portable_key, portable_key, with_value_name, Capture},
        codec::{array_items, field, invalid, Codec, Encode},
        collection::CategoryRequest,
        declaration::{Group, Inputs},
        panel_codec::{DrawBlueprint, InputsBlueprint, PanelDomain},
        resolve::{DataReference, Resolver},
        schema::{self as grammar, Schema},
    },
    spec::FacetDimensions,
    CategoryValues, Plot, Result,
};

mod edits;

const DIMENSION: &[grammar::Field] = &[
    grammar::optional::<String>("binding"),
    grammar::mandatory::<RawKey>("key"),
    grammar::custom("field", true, CategoryRequest::schema),
];
const MARGIN: &[grammar::Field] = &[
    grammar::custom("over", true, |ctx| {
        grammar::with(
            grammar::array(ctx.reference::<RawKey>()),
            serde_json::json!({"minItems":1}),
        )
    }),
    grammar::custom("mode", false, |_| {
        grammar::choices(&["nested", "independent"])
    }),
    grammar::custom("draw", false, DrawBlueprint::schema),
];
const FIELDS: &[grammar::Field] = &[
    grammar::custom("rows", false, dimensions_schema),
    grammar::custom("columns", false, dimensions_schema),
    grammar::custom("inputs", true, InputsBlueprint::schema),
    grammar::custom("draw", true, DrawBlueprint::schema),
    grammar::optional::<bool>("shrink"),
    grammar::custom("margins", false, |ctx| {
        grammar::array(grammar::record(ctx, MARGIN))
    }),
    grammar::custom("edits", false, edits::schema),
];

fn dimensions_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::array(grammar::record(ctx, DIMENSION)),
        serde_json::json!({"minItems":1}),
    )
}

pub(crate) struct Blueprint {
    rows: Vec<Dimension>,
    columns: Vec<Dimension>,
    inputs: InputsBlueprint,
    draw: DrawBlueprint,
    shrink: Option<bool>,
    margins: Vec<Margin>,
    edits: Vec<edits::Edit>,
}

struct Dimension {
    key: RawKey,
    field: CategoryRequest,
}

struct Margin {
    over: Vec<RawKey>,
    mode: FacetMarginMode,
    draw: Option<DrawBlueprint>,
}

impl Blueprint {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        use serde_json::json;
        // Without a primary collection, all projections retain the ordinary
        // vector grammar, including draws attached to subtotals or edits.
        let vector = DataReference::vector_schema(ctx);
        let side = json!({"items":{"properties":{"field":vector}}});
        let unscoped = ctx.named("PanelVectorFields", |_| {
            json!({
                "properties":{
                    "fields":{"items":{
                        "if":{"properties":{"kind":{"const":"estimate_status"}}},
                        "then":{"properties":{"values":{"properties":{"values":vector}}}},
                        "else":{"properties":{"values":vector}}
                    }},
                    "source_rows":vector
                }
            })
        });
        grammar::with(
            grammar::record(ctx, FIELDS),
            json!({
                "anyOf":[{"required":["rows"]},{"required":["columns"]}],
                "if":{"properties":{"inputs":{"oneOf":[
                    {"required":["grid"]},
                    {"required":["fields"],"properties":{"fields":{"contains":{"required":["column_identity"]}}}}
                ]}}},
                "else":{"properties":{
                    "rows":side, "columns":side, "inputs":unscoped, "draw":unscoped,
                    "margins":{"items":{"properties":{"draw":unscoped}}},
                    "edits":{"items":{"properties":{
                        "replace":unscoped,"overlay":{"items":unscoped}
                    }}}
                }}
            }),
        )
    }

    pub(crate) fn read(
        item: &Item,
        layout: FacetLayout,
        owner: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)
            .map_err(|e| e.with_prefix(&format!("{owner}.map")))?;
        let base_item = fields
            .get("inputs")
            .ok_or_else(|| invalid(format!("missing {owner}.map.inputs")))?;
        let row_domain = format!("{owner}.rows");
        let domain = PanelDomain::read(base_item, owner, &row_domain)?;
        let mut side = |name: &str, required: bool| -> Result<Vec<Dimension>> {
            let path = format!("{owner}.map.{name}");
            let Some(side) = fields.get(name) else {
                if required {
                    return Err(invalid(format!("missing {path}")));
                }
                return Ok(Vec::new());
            };
            let items = array_items(side)?;
            if !required || items.len() == 0 {
                return Err(invalid(format!("{path} does not match {layout:?}")));
            }
            collect_source(items.enumerate().map(|(i, entry)| {
                let group = Group::new(
                    entry,
                    &["key", "field"],
                    format!("{path}[{i}]"),
                    domain.observations(),
                    fallback,
                    &mut inputs.bindings,
                )?;
                let mut group = domain.scope(group);
                let key = field(group.fields, "key", None)?;
                check_portable_key(&key)?;
                Ok(Dimension {
                    key,
                    field: CategoryRequest::panel(&mut group, "field")?,
                })
            }))
        };
        let rows = side(
            "rows",
            matches!(layout, FacetLayout::Row | FacetLayout::Grid),
        )?;
        let columns = side("columns", layout != FacetLayout::Row)?;
        let base = InputsBlueprint::read(
            base_item,
            &format!("{owner}.map.inputs"),
            fallback,
            inputs,
            domain,
        )?;
        let draw = DrawBlueprint::read(
            fields
                .get("draw")
                .ok_or_else(|| invalid(format!("missing {owner}.map.draw")))?,
            &format!("{owner}.map.draw"),
            fallback,
            inputs,
            domain,
        )?;
        let margins = fields
            .get("margins")
            .map(|items| read_margins(items, owner, fallback, inputs, domain))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            rows,
            columns,
            inputs: base,
            draw,
            shrink: fields
                .get("shrink")
                .map(|v| bool::decode(v, None))
                .transpose()?,
            margins,
            edits: edits::read(fields.get("edits"), owner, fallback, inputs, domain)?,
        })
    }

    pub(crate) fn build(
        self,
        layout: FacetLayout,
        owner: &str,
        resolver: &mut Resolver<'_>,
    ) -> Result<Faceted> {
        resolver.begin_plot();
        let primary = self.inputs.primary(resolver)?;
        let mut side = |fields: Vec<Dimension>| {
            collect_source(fields.into_iter().map(|d| {
                let values = d.field.panel_values(resolver)?;
                let name = values.original_name().to_owned();
                Ok(values.with_field_key(d.key, name))
            }))
        };
        let dimensions =
            FacetDimensions::from_fields(layout, &side(self.rows)?, &side(self.columns)?)?;
        let inputs = self.inputs.build(resolver, dimensions.len(), primary)?;
        let draw = self
            .draw
            .build(resolver)
            .map_err(|e| e.with_prefix(&format!("{owner}.map.draw")))?;
        let mut root = Plot::mapped_root(source_arc(dimensions)?, inputs, draw)
            .map_err(|e| e.with_prefix(&format!("{owner}.map.draw")))?;
        if let Some(shrink) = self.shrink {
            root = root.facet_shrink(shrink)?;
        }
        for (i, m) in self.margins.into_iter().enumerate() {
            let draw = m.draw.map(|d| d.build(resolver)).transpose()?;
            root = root
                .add_margins(m.over, m.mode, draw)
                .map_err(|e| e.with_prefix(&format!("{owner}.map.margins[{i}]")))?;
        }
        edits::apply(root, self.edits, owner, resolver)
    }
}

impl Mapping {
    pub(crate) fn capture(
        &self,
        root: &crate::Canvas,
        owner: &str,
        ctx: &mut Capture,
    ) -> Result<Value> {
        self.draw
            .draw
            .reject_function(&format!("{owner}.map.draw"))?;
        ctx.table_group("data", |ctx| {
            let mut fields = InlineTable::new();
            ctx.begin_panel(&self.inputs);
            let (rows, columns) = self.dimensions.fields();
            capture_side(&mut fields, owner, "rows", rows, ctx)?;
            capture_side(&mut fields, owner, "columns", columns, ctx)?;
            fields.insert(
                "inputs",
                InputsBlueprint::capture(&self.inputs, &format!("{owner}.map.inputs"), ctx)?,
            );
            fields.insert(
                "draw",
                DrawBlueprint::capture(&self.draw.draw, &format!("{owner}.map.draw"), "draw", ctx)?,
            );
            if let Some(shrink) = self.shrink {
                fields.insert("shrink", shrink.into());
            }
            if !self.margins.is_empty() {
                let mut list = Array::new();
                for (i, m) in self.margins.iter().enumerate() {
                    crate::operation::check()?;
                    let mut entry = InlineTable::new();
                    for key in m.over.iter() {
                        check_portable_key(key)?;
                    }
                    entry.insert("over", m.over.encode());
                    if m.mode == FacetMarginMode::Independent {
                        entry.insert("mode", "independent".into());
                    }
                    if !Arc::ptr_eq(&m.draw, &self.draw) {
                        let path = format!("{owner}.map.margins[{i}].draw");
                        let prefix = format!("margin_{i}");
                        entry.insert(
                            "draw",
                            DrawBlueprint::capture(&m.draw.draw, &path, &prefix, ctx)?,
                        );
                    }
                    list.push(Value::from(entry));
                }
                fields.insert("margins", list.into());
            }
            edits::capture(self, root, owner, ctx, &mut fields)?;
            Ok(fields.into())
        })
    }
}

fn capture_side(
    fields: &mut InlineTable,
    owner: &str,
    name: &str,
    columns: &[CategoryValues],
    ctx: &mut Capture,
) -> Result<()> {
    if !columns.is_empty() {
        let mut list = Array::new();
        for (i, c) in columns.iter().enumerate() {
            let mut item = InlineTable::new();
            item.insert("key", portable_key(&c.original_field())?);
            item.insert(
                "field",
                with_value_name(
                    ctx.category(
                        c,
                        &format!("facet_{name}_{i}"),
                        &format!("{owner}.map.{name}[{i}].field"),
                    )?,
                    c.original_name(),
                ),
            );
            list.push(Value::from(item));
        }
        fields.insert(name, list.into());
    }
    Ok(())
}

fn read_margins(
    items: &Item,
    owner: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    domain: PanelDomain<'_>,
) -> Result<Vec<Margin>> {
    collect_source(array_items(items)?.enumerate().map(|(i, entry)| {
        let path = format!("{owner}.map.margins[{i}]");
        let table = grammar::record_fields(entry, MARGIN)?;
        let over: Vec<RawKey> = field(table, "over", None)?;
        if over.is_empty() {
            return Err(invalid(format!(
                "{path}.over must name at least one dimension"
            )));
        }
        let mode = match table.get("mode") {
            None => FacetMarginMode::Nested,
            Some(m) => match m.as_str() {
                Some("independent") => FacetMarginMode::Independent,
                Some("nested") => FacetMarginMode::Nested,
                _ => {
                    return Err(invalid(format!(
                        "{path}.mode must be nested or independent"
                    )))
                }
            },
        };
        let draw = table
            .get("draw")
            .map(|d| DrawBlueprint::read(d, &format!("{path}.draw"), fallback, inputs, domain))
            .transpose()?;
        Ok(Margin { over, mode, draw })
    }))
}
