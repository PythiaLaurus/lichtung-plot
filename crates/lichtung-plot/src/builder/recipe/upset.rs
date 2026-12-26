//! Mounted UpSet attribute panel recipe codec (`attribute_panels`).

use toml_edit::Array;

use super::{
    grammar, invalid, mounted, overrides, Capture, InlineTable, Inputs, Item, PlotDescription,
    Resolver, Result, Schema,
};
use crate::{
    plots::upset::mount::UpsetAttributePanel,
    recipe::{
        codec::array_items,
        panel_codec::{DrawBlueprint, Projection},
    },
};

const DRAW: grammar::Field = grammar::custom("draw", true, DrawBlueprint::schema);

fn panel_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("UpsetAttributePanel", |ctx| {
        let mut schema = grammar::record(ctx, &[mounted::FIELDS, &[DRAW]].concat());
        schema["properties"]["draw"] = Projection::Either.schema(ctx);
        schema
    })
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(panel_schema(ctx))
}

pub(super) struct AttributePanel {
    index: usize,
    path: String,
    draw: DrawBlueprint,
    edits: mounted::Edits,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Vec<AttributePanel>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let fields_spec = [mounted::FIELDS, &[DRAW]].concat();
    let mut result = Vec::new();
    for (index, entry) in array_items(item)?.enumerate() {
        let panel_path = format!("{path}.attribute_panels[{index}]");
        let fields =
            grammar::record_fields(entry, &fields_spec).map_err(|e| e.with_prefix(&panel_path))?;
        let draw = Projection::Either.read(
            fields
                .get("draw")
                .ok_or_else(|| invalid(format!("{panel_path}.draw is required")))?,
            &format!("{panel_path}.draw"),
            fallback,
            inputs,
            domain,
        )?;
        let edits = mounted::Edits::read(fields, &panel_path, fallback, inputs)
            .map_err(|e| crate::recipe::codec::at_owner(e, &panel_path))?;
        result.push(AttributePanel {
            index,
            path: panel_path,
            draw,
            edits,
        });
    }
    Ok(result)
}

pub(super) fn install(
    panels: Vec<AttributePanel>,
    host: &mut PlotDescription,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    if panels.is_empty() {
        return Ok(());
    }
    host.validate_value_alignment()?;
    for spec in panels {
        let draw = spec
            .draw
            .build(resolver)
            .map_err(|e| e.with_prefix(&format!("{}.draw", spec.path)))?;
        let mut panel = UpsetAttributePanel::bind(host, spec.index, draw)
            .map_err(|e| e.with_prefix(&format!("{}.draw", spec.path)))?;
        let edits = spec
            .edits
            .install(&mut panel, resolver)
            .map_err(|e| e.with_prefix(&spec.path))?;
        host.payload_mut().upset_attributes.push(panel);
        let path = crate::layout::PanelPath::root().upset_attribute(spec.index);
        overrides::resolve_mount_edits(host, &path, edits, resolver)
            .map_err(|e| e.with_prefix(&spec.path))?;
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    ctx: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    if host.payload.upset_attributes.is_empty() {
        return Ok(());
    }
    let mut array = Array::new();
    for panel in &host.payload.upset_attributes {
        let index = panel.binding.index;
        let panel_path = format!("{path}.attribute_panels[{index}]");
        let scope_name = format!("attribute_{index}");
        let mut entry = InlineTable::new();
        entry.insert(
            "draw",
            DrawBlueprint::capture(
                &panel.binding.draw,
                &format!("{panel_path}.draw"),
                &scope_name,
                ctx,
            )?,
        );
        mounted::capture(panel, &panel_path, &scope_name, ctx, &mut entry)?;
        array.push(entry);
    }
    fields.insert("attribute_panels", array.into());
    Ok(())
}
