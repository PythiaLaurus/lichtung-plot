//! Standalone scientific roots share their layer body and bindings with Plot
//! attachments. Only the receiving owner supplies a slot.
use super::{
    capture_element_overrides, decode_added_layer, encode_added_layer, grammar, invalid,
    layer_variants, local, path_text, read_overrides, resolve_element_overrides, table, Capture,
    InlineTable, Inputs, Item, PendingAddedLayer, PlotDescription, PortableOverrideEntry, Resolver,
    Result, Schema, Value,
};
use crate::{elements::PanelRoot, recipe::boxes};
use serde_json::{json, Value as Json};

pub(crate) fn schema(ctx: &mut Schema) -> Json {
    ctx.named("StandaloneLayer", |ctx| {
        let [_, mut authored] = layer_variants(ctx);
        authored["properties"]
            .as_object_mut()
            .unwrap()
            .remove("slot");
        authored["required"] = json!(["elements"]);
        authored["properties"]["elements"]["minItems"] = json!(1);
        authored["properties"]["element_overrides"] = super::element_overrides_schema(ctx, false);
        authored
    })
}

pub(crate) fn element_schema(ctx: &mut Schema) -> Json {
    grammar::one_of([
        local::schema(ctx),
        grammar::object([("layer", schema(ctx))], &["layer"]),
    ])
}

pub(crate) struct Blueprint {
    layer: PendingAddedLayer,
    element: bool,
    links: path_text::Links,
    overrides: Vec<PortableOverrideEntry>,
    formulas: boxes::Formulas,
    path: String,
}

fn body(item: &Item, element: bool) -> Result<&Item> {
    if element {
        table(item, &["layer"])?
            .get("layer")
            .ok_or_else(|| invalid("expected an element's scientific layer"))
    } else {
        Ok(item)
    }
}

impl Blueprint {
    pub(crate) fn read(
        item: &Item,
        element: bool,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let item = body(item, element)?;
        let path = if element {
            format!("{path}.layer")
        } else {
            path.to_owned()
        };
        let formulas = boxes::ReadScope::begin();
        let mut links = path_text::Links::default();
        let mut row = item.clone();
        let fields = row
            .as_table_like_mut()
            .ok_or_else(|| invalid(format!("{path}: expected a layer declaration")))?;
        if fields.contains_key("slot") || fields.contains_key("plot") {
            return Err(invalid(format!(
                "{path}: standalone authored layers do not declare a slot or plot"
            )));
        }
        let count = fields
            .get("elements")
            .map(super::array_items)
            .transpose()?
            .map_or(0, Iterator::count);
        if count == 0 || (element && count != 1) {
            return Err(invalid(format!("{path}.elements: a Layer requires content and an Element requires exactly one root")));
        }
        let overrides = fields.remove("element_overrides");
        fields.insert("slot", toml_edit::value(0));
        let layer = decode_added_layer(&mut links, &row, &path, fallback, inputs)
            .map_err(|e| e.with_prefix(&path))?;
        let overrides = overrides
            .as_ref()
            .map(|rows| read_overrides(rows, false, &path, inputs))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            layer,
            element,
            links,
            overrides,
            formulas: formulas.finish(item, &path, &mut inputs.bindings)?,
            path,
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<PlotDescription> {
        let path = self.path.clone();
        self.build_host(resolver).map_err(|e| e.with_prefix(&path))
    }

    fn build_host(self, resolver: &mut Resolver<'_>) -> Result<PlotDescription> {
        self.formulas.resolve(resolver)?;
        let entry = self.layer.build(resolver)?;
        let layer = entry
            .as_authored()
            .ok_or_else(|| invalid("expected an authored layer"))?;
        layer.validate_panel_placement()?;
        let mut host = PlotDescription::training_host();
        host.panel_root = Some(PanelRoot::new(self.element));
        host.push_added_content(entry.content)?;
        path_text::install(&mut host, self.links)?;
        resolve_element_overrides(&mut host, self.overrides, resolver)?;
        Ok(host)
    }
}

fn insert(fields: &mut InlineTable, element: bool, value: Value) {
    if element {
        let mut wrapper = InlineTable::new();
        wrapper.insert("layer", value);
        fields.insert("element", wrapper.into());
    } else {
        fields.insert("layer", value);
    }
}

pub(crate) fn capture(
    host: &PlotDescription,
    fields: &mut InlineTable,
    context: &mut Capture,
    path: &str,
) -> Result<()> {
    let element = host.has_element_root();
    let root = if element {
        format!("{path}.element")
    } else {
        path.to_owned()
    };
    let path = format!("{root}.layer");
    let [entry] = host.added_layers_spec() else {
        return Err(invalid(format!("{path}: expected one scientific root")));
    };
    let layer = entry
        .as_authored()
        .ok_or_else(|| invalid(format!("{path}: expected an authored Layer")))?;
    for (i, el) in layer.elements.iter().enumerate() {
        let site = if element {
            root.clone()
        } else {
            format!("{path}.elements[{i}]")
        };
        local::check_programs(el, &site)?;
    }
    if layer.overlay_row_mask.is_some() {
        return Err(invalid(format!(
            "{path}: filtered source_view needs the original selection"
        )));
    }
    let value = boxes::capture(context, |context, mut writer| {
        let mut value = encode_added_layer(writer.as_deref_mut(), host, entry, 0, context, &path)?;
        let row = value.as_inline_table_mut().expect("layer table");
        row.remove("slot");
        if let Some(rows) = capture_element_overrides(host, writer, false)? {
            row.insert("element_overrides", rows);
        }
        Ok(value)
    })
    .map_err(|e| e.with_prefix(&path))?;
    insert(fields, element, value);
    Ok(())
}

use super::{
    apply_element_overrides, array_items, decode_element_overrides,
    project_style_overrides_from_source, Codec, ColorChannel, Encode,
};
use toml_edit::{Array, TableLike};

pub(crate) fn style_schema(ctx: &mut Schema) -> Json {
    ctx.named("StandaloneLayerStyle", |ctx| {
        grammar::object(
            [
                ("elements", grammar::array(local::style_schema(ctx))),
                ("point_color", ctx.reference::<crate::Color>()),
                (
                    "element_overrides",
                    super::element_overrides_schema(ctx, true),
                ),
            ],
            &["elements"],
        )
    })
}

pub(crate) fn element_style_schema(ctx: &mut Schema) -> Json {
    grammar::one_of([
        local::style_schema(ctx),
        grammar::object([("layer", style_schema(ctx))], &["layer"]),
    ])
}

pub(crate) struct Style {
    element: bool,
    nodes: Vec<local::Style>,
    color: Option<crate::Color>,
    overrides: Vec<PortableOverrideEntry>,
}

impl Style {
    pub(crate) fn capture(host: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
        let mut row = InlineTable::new();
        let layer = host
            .added_layers_spec()
            .first()
            .and_then(|e| e.as_authored())
            .ok_or_else(|| invalid("expected authored layer"))?;
        let nodes = layer
            .elements
            .iter()
            .enumerate()
            .map(|(i, e)| {
                local::Style::capture(e).map_err(|e| e.with_prefix(&format!("layer.elements[{i}]")))
            })
            .collect::<Result<Array>>()?;
        row.insert("elements", nodes.into());
        if let Some(ColorChannel::Fixed(color)) = &layer.point_color {
            row.insert("point_color", color.encode());
        }
        if let Some(edits) = capture_element_overrides(host, None, true)? {
            row.insert("element_overrides", edits);
        }
        insert(fields, host.has_element_root(), row.into());
        Ok(())
    }

    pub(crate) fn project(source: &dyn TableLike, fields: &mut InlineTable) -> Result<bool> {
        let element = source.contains_key("element");
        let Some(item) = source
            .get("layer")
            .or_else(|| source.get("element")?.get("layer"))
        else {
            return Ok(false);
        };
        let mut row = InlineTable::new();
        let nodes = array_items(
            item.get("elements")
                .ok_or_else(|| invalid("expected elements"))?,
        )?
        .map(local::Style::project)
        .collect::<Result<Array>>()?;
        row.insert("elements", nodes.into());
        if let Some(channel) = item
            .get("point_color")
            .filter(|c| c.get("kind").and_then(Item::as_str) == Some("fixed"))
        {
            row.insert(
                "point_color",
                super::field::<crate::Color>(
                    channel
                        .as_table_like()
                        .ok_or_else(|| invalid("expected color channel"))?,
                    "color",
                    None,
                )?
                .encode(),
            );
        }
        if let Some(edits) = project_style_overrides_from_source(
            item.as_table_like()
                .ok_or_else(|| invalid("expected layer"))?,
        )? {
            row.insert("element_overrides", edits);
        }
        insert(fields, element, row.into());
        Ok(true)
    }

    pub(crate) fn read(item: &Item, element: bool) -> Result<Self> {
        let fields = table(
            body(item, element)?,
            &["elements", "point_color", "element_overrides"],
        )?;
        let nodes = array_items(
            fields
                .get("elements")
                .ok_or_else(|| invalid("expected elements"))?,
        )?
        .map(local::Style::read)
        .collect::<Result<Vec<_>>>()?;
        let color = fields
            .get("point_color")
            .map(|c| crate::Color::decode(c, None))
            .transpose()?;
        let overrides = fields
            .get("element_overrides")
            .map(|v| decode_element_overrides(v, true))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            element,
            nodes,
            color,
            overrides,
        })
    }

    pub(crate) fn apply(mut self, host: &mut PlotDescription) -> Result<()> {
        if host.panel_root.is_none() || self.element != host.has_element_root() {
            return Err(invalid("incompatible Layer or Element root"));
        }
        let layer = host
            .payload_mut()
            .added_layers
            .first_mut()
            .and_then(|e| e.as_authored_mut())
            .ok_or_else(|| invalid("expected authored layer"))?;
        if layer.elements.len() != self.nodes.len() {
            return Err(invalid("incompatible layer element count"));
        }

        let mapped_size = layer.point_size.is_some();
        let mapped_width = layer.line_width.is_some();
        if let Some(color) = self.color {
            if matches!(layer.point_color,Some(ref c) if !matches!(c,ColorChannel::Fixed(_))) {
                return Err(invalid("fixed color would replace a mapped channel"));
            }
            layer.point_color = Some(ColorChannel::Fixed(color));
        }
        // Validate the tree before resolving any edit paths.
        for (node, el) in self.nodes.iter().zip(&layer.elements) {
            node.validate_tree(el)?;
        }
        for (i, node) in self.nodes.iter_mut().enumerate() {
            node.apply_scientific_paint(host, &mut vec![i])?;
        }
        let layer = host.payload_mut().added_layers[0]
            .as_authored_mut()
            .expect("checked authored layer");
        for (node, el) in self.nodes.into_iter().zip(&mut layer.elements) {
            node.apply_node(el)?;
        }
        apply_element_overrides(host, self.overrides)?;
        let layer = host.added_layers_spec()[0]
            .as_authored()
            .expect("checked authored layer");
        if (mapped_size && layer.point_size.is_none())
            || (mapped_width && layer.line_width.is_none())
        {
            return Err(invalid("style would replace a mapped size or width"));
        }
        Ok(())
    }
}
