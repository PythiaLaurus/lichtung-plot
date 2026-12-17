//! Keep the logical producer separate from physical edits to its mounted occurrence.
use std::collections::HashSet;

use super::{
    array_items, field, grammar, invalid, overrides, Blueprint, Capture, Codec, InlineTable,
    Inputs, Item, PlotDescription, Resolver, Result, Schema, Theme, Value,
};
use crate::{
    data::source::collect_source,
    elements::{LayerSlot, ViewTarget},
    plots::marginal::{MarginalStrip, StripPanel},
    recipe::{
        panel_codec::{DrawBlueprint, PanelDomain},
        resolve::DataReference,
    },
};
use toml_edit::Array;

mod overlay;

const SIDES: &[grammar::Field] = &[
    grammar::custom(MarginalStrip::Top.field(), false, strip_schema),
    grammar::custom(MarginalStrip::Right.field(), false, strip_schema),
];
const FIELDS: &[grammar::Field] = &[
    grammar::custom("draw", true, |ctx| {
        grammar::with(
            DrawBlueprint::schema(ctx),
            serde_json::json!({
                "properties":{
                    "fields":{"items":{"if":{"properties":{"kind":{"const":"estimate_status"}}},"else":{"properties":{"values":DataReference::vector_schema(ctx)}}}},
                    "bind":grammar::dictionary(grammar::choices(&["value", "data"]))
                }
            }),
        )
    }),
    grammar::optional::<Option<Theme>>("theme"),
    grammar::custom("local_axis_overrides", false, |ctx| {
        grammar::with(
            overrides::local_axis_overrides_schema(ctx),
            serde_json::json!({"items":{"properties":{"target":{"const":{"kind":"each"}}}}}),
        )
    }),
    grammar::optional::<Vec<LayerSlot>>("removed_layers"),
    grammar::custom("overlays", false, overlay::schema),
    grammar::optional::<Vec<LayerSlot>>("layer_draw_order"),
    grammar::custom("element_overrides", false, |ctx| {
        overrides::element_overrides_schema(ctx, false)
    }),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::record(ctx, SIDES),
        serde_json::json!({"minProperties":1}),
    )
}

fn strip_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("MarginalStrip", |ctx| grammar::record(ctx, FIELDS))
}

enum ThemeEdit {
    Retain,
    Set(Option<std::sync::Arc<Theme>>),
}

pub(super) struct Strip {
    side: MarginalStrip,
    path: String,
    draw: DrawBlueprint,
    theme: ThemeEdit,
    axes: Vec<overrides::LocalAxisOverride>,
    removed: Vec<LayerSlot>,
    overlays: Vec<overlay::Attachment>,
    order: Option<Vec<LayerSlot>>,
    edits: Vec<overrides::PortableOverrideEntry>,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Vec<Strip>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let sides = grammar::record_fields(item, SIDES)
        .map_err(|e| e.with_prefix(&format!("{path}.marginal")))?;
    if sides.is_empty() {
        return Err(invalid(format!("{path}.marginal requires top or right")));
    }
    let mut result = Vec::new();
    for side in MarginalStrip::ALL {
        let Some(item) = sides.get(side.field()) else {
            continue;
        };
        let path = format!("{path}.{}", side.name());
        let fields = grammar::record_fields(item, FIELDS).map_err(|e| e.with_prefix(&path))?;
        let draw = DrawBlueprint::read(
            fields
                .get("draw")
                .ok_or_else(|| invalid(format!("{path}.draw is required")))?,
            &format!("{path}.draw"),
            fallback,
            inputs,
            PanelDomain::Rows(domain),
        )?;
        draw.require_univariate(&format!("{path}.draw"))?;
        let theme = fields
            .get("theme")
            .map(|v| {
                Option::<Theme>::decode(v, None).map(|t| ThemeEdit::Set(t.map(std::sync::Arc::new)))
            })
            .transpose()?
            .unwrap_or(ThemeEdit::Retain);
        let axes = overrides::read_local_axis_overrides(fields)?;
        if axes
            .iter()
            .any(|(target, _, _)| *target != ViewTarget::Each)
        {
            return Err(invalid(format!(
                "{path}: strip axis edits must target the mounted child"
            )));
        }
        let overlays = overlay::read(fields.get("overlays"), &path, fallback, inputs)?;
        let edits = fields
            .get("element_overrides")
            .map(|v| overrides::read_overrides(v, false, &path, inputs))
            .transpose()?
            .unwrap_or_default();
        result.push(Strip {
            side,
            path,
            draw,
            theme,
            axes,
            overlays,
            removed: field(fields, "removed_layers", Some(Vec::new()))?,
            edits,
            order: fields
                .get("layer_draw_order")
                .map(|v| Vec::decode(v, None))
                .transpose()?,
        });
    }
    Ok(result)
}

pub(super) fn install(
    strips: Vec<Strip>,
    host: &mut PlotDescription,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    if !strips.is_empty() {
        host.validate_value_alignment()?;
    }
    for strip in strips {
        let draw = strip.draw.build(resolver)?;
        // This is the sole exchange of logical axes on Right. All following
        // edits already refer to physical coordinates.
        let mut panel = StripPanel::bind(host, strip.side, draw)
            .map_err(|e| e.with_prefix(&format!("{}.draw", strip.path)))?;
        if let ThemeEdit::Set(theme) = strip.theme {
            panel.child.payload_mut().theme = theme;
            panel.theme_edited = true;
        }
        if !strip.removed.is_empty() {
            let child = crate::Plot::<crate::kind::Any>::from_recipe_description(panel.child);
            let refs = collect_source(strip.removed.iter().map(|slot| child.element_ref(*slot)))?;
            panel.child = child.remove_elements(refs)?.into_description();
            panel.edits.removed = strip.removed;
        }
        for attachment in strip.overlays {
            attachment
                .install(&mut panel, resolver)
                .map_err(|e| e.with_prefix(&strip.path))?;
        }
        for (_, axis, options) in strip.axes {
            panel.axis(axis, options)?;
        }
        if let Some(order) = strip.order {
            let current = panel.child.layer_draw_order_spec();
            let mut missing: HashSet<_> = current.iter().collect();
            if current.len() != order.len() || !order.iter().all(|s| missing.remove(s)) {
                return Err(invalid(format!(
                    "{}.layer_draw_order must contain each active layer once",
                    strip.path
                )));
            }
            panel.child.payload_mut().layer_draw_order = order;
            panel.edits.reordered = true;
        }
        host.payload_mut().strips[strip.side.slot()] = Some(panel);
        let path = crate::layout::PanelPath::root().marginal(strip.side.region());
        overrides::resolve_mount_edits(host, &path, strip.edits, resolver)
            .map_err(|e| e.with_prefix(&format!("{}.element_overrides", strip.path)))?;
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    ctx: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut sides = InlineTable::new();
    for panel in host.payload.strips.iter().flatten() {
        let path = format!("{path}.{}", panel.binding.strip.name());
        let side = panel.binding.strip.field();
        let mut strip = InlineTable::new();
        strip.insert(
            "draw",
            DrawBlueprint::capture(&panel.binding.draw, &format!("{path}.draw"), side, ctx)?,
        );
        if panel.theme_edited {
            strip.insert(
                "theme",
                panel
                    .child
                    .payload
                    .theme
                    .as_deref()
                    .map_or_else(|| false.into(), Codec::encode),
            );
        }
        if panel.axis_edits != 0 {
            let axes = panel.child.local_axis_overrides_spec();
            strip.insert(
                "local_axis_overrides",
                overrides::encode_local_axis_overrides(&axes[axes.len() - panel.axis_edits..])
                    .map_err(|e| e.with_prefix(&path))?,
            );
        }
        if !panel.edits.removed.is_empty() {
            strip.insert("removed_layers", panel.edits.removed.encode());
        }
        overlay::capture(panel, &path, ctx, &mut strip)?;
        if panel.edits.reordered {
            strip.insert(
                "layer_draw_order",
                crate::recipe::codec::array(panel.child.layer_draw_order_spec()),
            );
        }
        if let Some(value) =
            overrides::capture_mount_edits(panel).map_err(|e| e.with_prefix(&path))?
        {
            strip.insert("element_overrides", value);
        }
        sides.insert(side, strip.into());
    }
    if !sides.is_empty() {
        fields.insert("marginal", sides.into());
    }
    Ok(())
}
