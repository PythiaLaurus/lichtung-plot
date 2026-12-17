//! Physical parent controls and sparse occurrence edits, independent of the draw.
use super::{
    array_items, field, grammar, invalid, overrides, Blueprint, Capture, Codec, InlineTable,
    Inputs, Item, Resolver, Result, Schema, Theme, Value,
};
use crate::{
    builder::mount::MountedPanel,
    data::source::collect_source,
    elements::{LayerSlot, ViewTarget},
};
use std::collections::HashSet;
use toml_edit::{Array, TableLike};

mod overlay;

pub(super) const FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<Theme>>("theme"),
    grammar::custom("local_axis_overrides", false, |ctx| {
        ctx.named("MountedAxes", |ctx| {
            grammar::with(
                overrides::local_axis_overrides_schema(ctx),
                serde_json::json!({"items":{"properties":{"target":{"const":{"kind":"each"}}}}}),
            )
        })
    }),
    grammar::optional::<Vec<LayerSlot>>("removed_layers"),
    grammar::custom("overlays", false, |ctx| {
        ctx.named("MountedOverlays", overlay::schema)
    }),
    grammar::optional::<Vec<LayerSlot>>("layer_draw_order"),
    grammar::custom("element_overrides", false, |ctx| {
        ctx.named("MountedElementOverrides", |ctx| {
            let local = grammar::forbidden(&["panel"]);
            grammar::with(
                overrides::element_overrides_schema(ctx, false),
                serde_json::json!({"items":{"properties":{"selector":local}}}),
            )
        })
    }),
];

enum ThemeEdit {
    Retain,
    Set(Option<std::sync::Arc<Theme>>),
}

pub(super) struct Edits {
    theme: ThemeEdit,
    axes: Vec<overrides::LocalAxisOverride>,
    removed: Vec<LayerSlot>,
    overlays: Vec<overlay::Attachment>,
    order: Option<Vec<LayerSlot>>,
    properties: Vec<overrides::PortableOverrideEntry>,
}

impl Edits {
    pub(super) fn read(
        fields: &dyn TableLike,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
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
            return Err(invalid(
                "local_axis_overrides must target the mounted child",
            ));
        }
        let overlays = overlay::read(fields.get("overlays"), path, fallback, inputs)?;
        let properties = fields
            .get("element_overrides")
            .map(|v| overrides::read_overrides(v, false, path, inputs))
            .transpose()?
            .unwrap_or_default();

        Ok(Self {
            theme,
            axes,
            overlays,
            removed: field(fields, "removed_layers", Some(Vec::new()))?,
            properties,
            order: fields
                .get("layer_draw_order")
                .map(|v| Vec::decode(v, None))
                .transpose()?,
        })
    }

    pub(super) fn install<D>(
        self,
        panel: &mut MountedPanel<D>,
        resolver: &mut Resolver<'_>,
    ) -> Result<Vec<overrides::PortableOverrideEntry>> {
        if let ThemeEdit::Set(theme) = self.theme {
            panel.child.payload_mut().theme = theme;
            panel.theme_edited = true;
        }
        if !self.removed.is_empty() {
            let child =
                crate::Plot::<crate::kind::Any>::from_recipe_description(panel.child.clone());
            let refs = collect_source(self.removed.iter().map(|slot| child.element_ref(*slot)))?;
            panel.child = child.remove_elements(refs)?.into_description();
            panel.edits.removed = self.removed;
        }
        for attachment in self.overlays {
            attachment.install(panel, resolver)?;
        }
        for (_, axis, options) in self.axes {
            panel.axis(axis, options)?;
        }
        if let Some(order) = self.order {
            let current = panel.child.layer_draw_order_spec();
            let mut missing: HashSet<_> = current.iter().collect();
            if current.len() != order.len() || !order.iter().all(|s| missing.remove(s)) {
                return Err(invalid(
                    "layer_draw_order must contain each active layer once",
                ));
            }
            panel.child.payload_mut().layer_draw_order = order;
            panel.edits.reordered = true;
        }

        Ok(self.properties)
    }
}

pub(super) fn capture<D>(
    panel: &MountedPanel<D>,
    path: &str,
    owner: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    if panel.theme_edited {
        fields.insert(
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
        fields.insert(
            "local_axis_overrides",
            overrides::encode_local_axis_overrides(&axes[axes.len() - panel.axis_edits..])
                .map_err(|e| e.with_prefix(path))?,
        );
    }
    if !panel.edits.removed.is_empty() {
        fields.insert("removed_layers", panel.edits.removed.encode());
    }
    overlay::capture(panel, path, owner, ctx, fields)?;
    if panel.edits.reordered {
        fields.insert(
            "layer_draw_order",
            crate::recipe::codec::array(panel.child.layer_draw_order_spec()),
        );
    }
    if let Some(value) = overrides::capture_mount_edits(panel).map_err(|e| e.with_prefix(path))? {
        fields.insert("element_overrides", value);
    }

    Ok(())
}
