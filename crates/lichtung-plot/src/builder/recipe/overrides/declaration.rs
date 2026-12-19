//! Standalone scientific roots share their layer body and bindings with Plot
//! attachments. Only the receiving owner supplies a slot.
use super::{
    apply_element_overrides, array_items, decode_element_overrides,
    project_style_overrides_from_source, Codec, ColorChannel, Encode,
};
use toml_edit::{Array, TableLike};

use super::{
    capture_element_overrides, decode_added_layer, encode_added_layer, grammar, invalid,
    layer_variants, local, path_text, read_overrides, resolve_element_overrides, table, Capture,
    InlineTable, Inputs, Item, PendingAddedLayer, PlotDescription, PortableOverrideEntry, Resolver,
    Result, Schema, Value,
};
use crate::{
    builder::recipe::style::{self, PlotStyle},
    elements::PanelRoot,
    recipe::boxes,
};
use serde_json::{json, Value as Json};
use std::sync::Arc;

const PRIMARY_FIELDS: &[&str] = &[
    "kind",
    "plot",
    "name",
    "binding",
    "visible",
    "source_view",
    "source_filters",
    "from_read_element",
    "element_overrides",
];

pub(crate) fn schema(ctx: &mut Schema) -> Json {
    ctx.named("StandaloneLayer", |ctx| {
        let [mut primary, mut authored] = layer_variants(ctx);
        authored["properties"]
            .as_object_mut()
            .unwrap()
            .remove("slot");
        authored["required"] = json!(["elements"]);
        authored["properties"]["elements"]["minItems"] = json!(1);
        authored["properties"]["element_overrides"] = super::element_overrides_schema(ctx, false);
        primary["properties"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| PRIMARY_FIELDS.contains(&key.as_str()));
        primary["required"] = json!(["kind", "plot"]);
        primary["properties"]["element_overrides"] = super::element_overrides_schema(ctx, false);
        grammar::one_of([authored, primary])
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
        if fields.contains_key("slot") {
            return Err(invalid(format!(
                "{path}: standalone layers do not declare a slot"
            )));
        }
        if fields.get("kind").and_then(Item::as_str) == Some("scientific") {
            table(item, PRIMARY_FIELDS)?;
        } else {
            let count = fields
                .get("elements")
                .map(super::array_items)
                .transpose()?
                .map_or(0, Iterator::count);
            if count == 0 || (element && count != 1) {
                return Err(invalid(format!("{path}.elements: a Layer requires content and an Element requires exactly one root")));
            }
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
        let mut entry = self.layer.build(resolver)?;
        let mut host = PlotDescription::training_host();
        if let Some(primary) = entry.as_scientific_mut() {
            if let Some(cell) = &primary.source_view {
                let spec = primary
                    .source
                    .facet_spec()
                    .ok_or_else(|| invalid("source_view requires a faceted source layer"))?;
                crate::elements::overlay::validate_facet_cell_exists(spec, cell, "source_view")?;
            }
            let source = &mut primary.source;
            if !source.added_layers_spec().is_empty()
                || !source.payload.point_layers.is_empty()
                || !source.payload.bar_point_layers.is_empty()
            {
                return Err(invalid("a primary snapshot cannot include sibling layers"));
            }
            if self.element {
                let labels = source
                    .payload_mut()
                    .point_labels
                    .as_mut()
                    .ok_or_else(|| invalid("a scientific Element requires labels_at"))?;
                Arc::make_mut(labels).standalone = true;
            }
            host.inherit_panel_projection(source);
        } else {
            entry
                .as_authored()
                .expect("authored layer")
                .validate_panel_placement()?;
        }
        host.panel_root = Some(PanelRoot::new(self.element));
        host.push_added_content(entry.content)?;
        path_text::install(&mut host, self.links)?;
        apply_at_attachment(&mut host, |host| {
            resolve_element_overrides(host, self.overrides, resolver)
        })?;
        Ok(host)
    }
}

// The portable selectors address the private attachment. Public panel
// queries deliberately hide this slot, including for Element roots.
fn apply_at_attachment(
    host: &mut PlotDescription,
    apply: impl FnOnce(&mut PlotDescription) -> Result<()>,
) -> Result<()> {
    let root = host.panel_root.take();
    let result = apply(host);
    host.panel_root = root;
    result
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
    // labels_at is encoded with its original anchor inputs. The Element
    // wrapper restores the labels-only drawing policy on admission.
    let mut labels;
    let entry = if let Some(primary) = entry.as_scientific() {
        if primary.source.is_label_collection() {
            labels = entry.clone();
            let source = &mut labels.as_scientific_mut().expect("scientific").source;
            Arc::make_mut(
                source
                    .payload_mut()
                    .point_labels
                    .as_mut()
                    .expect("label collection"),
            )
            .standalone = false;
            &labels
        } else {
            entry
        }
    } else {
        entry
    };
    if let Some(layer) = entry.as_authored() {
        for (i, el) in layer.elements.iter().enumerate() {
            let site = if element {
                root.clone()
            } else {
                format!("{path}.elements[{i}]")
            };
            local::check_programs(el, &site)?;
        }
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

pub(crate) fn style_schema(ctx: &mut Schema) -> Json {
    ctx.named("StandaloneLayerStyle", |ctx| {
        grammar::one_of([
            grammar::object(
                [
                    ("plot", style::schema(ctx, false)),
                    (
                        "element_overrides",
                        super::element_overrides_schema(ctx, true),
                    ),
                ],
                &["plot"],
            ),
            grammar::object(
                [
                    ("elements", grammar::array(local::scientific_schema(ctx))),
                    ("point_color", ctx.reference::<crate::Color>()),
                    (
                        "element_overrides",
                        super::element_overrides_schema(ctx, true),
                    ),
                ],
                &["elements"],
            ),
        ])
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
    content: Appearance,
    overrides: Vec<PortableOverrideEntry>,
}

enum Appearance {
    Primary(Box<PlotStyle>),
    Authored {
        nodes: Vec<local::Style>,
        color: Option<crate::Color>,
    },
}

impl Style {
    pub(crate) fn capture(host: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
        let mut row = InlineTable::new();
        if let Some(edits) = capture_element_overrides(host, None, true)? {
            row.insert("element_overrides", edits);
        }
        if let Some(primary) = host
            .added_layers_spec()
            .first()
            .and_then(|e| e.as_scientific())
        {
            row.insert("plot", primary.source.capture_style(false)?);
            insert(fields, host.has_element_root(), row.into());
            return Ok(());
        }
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
        if let Some(edits) = project_style_overrides_from_source(
            item.as_table_like()
                .ok_or_else(|| invalid("expected layer"))?,
        )? {
            row.insert("element_overrides", edits);
        }
        if let Some(plot) = item.get("plot") {
            row.insert("plot", style::project(plot, None, false)?);
            insert(fields, element, row.into());
            return Ok(true);
        }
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
        insert(fields, element, row.into());
        Ok(true)
    }

    pub(crate) fn read(item: &Item, element: bool) -> Result<Self> {
        let item = body(item, element)?;
        let overrides = item
            .get("element_overrides")
            .map(|v| decode_element_overrides(v, true))
            .transpose()?
            .unwrap_or_default();
        if let Some(plot) = item.get("plot") {
            table(item, &["plot", "element_overrides"])?;
            return Ok(Self {
                element,
                content: Appearance::Primary(Box::new(PlotStyle::read(plot, "layer.plot", false)?)),
                overrides,
            });
        }
        let fields = table(item, &["elements", "point_color", "element_overrides"])?;
        let nodes = array_items(
            fields
                .get("elements")
                .ok_or_else(|| invalid("expected elements"))?,
        )?
        .map(local::Style::read_scientific)
        .collect::<Result<Vec<_>>>()?;
        let color = fields
            .get("point_color")
            .map(|c| crate::Color::decode(c, None))
            .transpose()?;
        Ok(Self {
            element,
            content: Appearance::Authored { nodes, color },
            overrides,
        })
    }

    pub(crate) fn apply(self, host: &mut PlotDescription) -> Result<()> {
        if host.panel_root.is_none() || self.element != host.has_element_root() {
            return Err(invalid("incompatible Layer or Element root"));
        }
        let (mut nodes, color) = match self.content {
            Appearance::Authored { nodes, color } => (nodes, color),
            Appearance::Primary(style) => {
                let primary = host
                    .payload_mut()
                    .added_layers
                    .first_mut()
                    .and_then(|e| e.as_scientific_mut())
                    .ok_or_else(|| invalid("expected scientific primary"))?;
                style.apply(&mut primary.source)?;
                return apply_at_attachment(host, |host| {
                    apply_element_overrides(host, self.overrides)
                });
            }
        };
        let layer = host
            .payload_mut()
            .added_layers
            .first_mut()
            .and_then(|e| e.as_authored_mut())
            .ok_or_else(|| invalid("expected authored layer"))?;
        if layer.elements.len() != nodes.len() {
            return Err(invalid("incompatible layer element count"));
        }

        let mapped_size = layer.point_size.is_some();
        let mapped_width = layer.line_width.is_some();
        if let Some(color) = color {
            if !matches!(layer.point_color, None | Some(ColorChannel::Fixed(_))) {
                return Err(invalid("fixed color would replace a mapped channel"));
            }
            layer.point_color = Some(ColorChannel::Fixed(color));
        }
        // Validate the tree before resolving any edit paths.
        for (node, el) in nodes.iter().zip(&layer.elements) {
            node.validate_tree(el)?;
        }
        for (i, node) in nodes.iter_mut().enumerate() {
            node.apply_scientific_paint(host, &mut vec![i])?;
        }
        let layer = host.payload_mut().added_layers[0]
            .as_authored_mut()
            .expect("checked authored layer");
        for (node, el) in nodes.into_iter().zip(&mut layer.elements) {
            node.apply_node(el)?;
        }
        apply_at_attachment(host, |host| apply_element_overrides(host, self.overrides))?;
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
