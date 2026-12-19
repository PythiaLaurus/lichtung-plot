//! Physical parent controls and sparse occurrence edits, independent of the draw.
use super::{
    array_items, field, grammar, invalid, overrides, Blueprint, Capture, Codec, InlineTable,
    Inputs, Item, Resolver, Result, Schema, Theme, Value,
};
use crate::recipe::codec::{Encode, TryEncode};
use crate::{
    builder::mount::MountedPanel,
    data::source::collect_source,
    elements::{LayerSlot, ViewTarget},
};
use std::collections::HashSet;
use toml_edit::{Array, TableLike};

mod overlay;

pub(super) const ELEMENT_OVERRIDES: grammar::Field = grammar::custom(
    "element_overrides",
    false,
    |ctx| {
        ctx.named("MountedElementOverrides", |ctx| {
            let local = grammar::forbidden(&["panel"]);
            let mut schema = overrides::element_overrides_schema(ctx, false);
            let row = &mut schema["items"];
            row["properties"]["fields"] = serde_json::json!({
                "type":"array","minItems":1,"uniqueItems":true,
                "items":{"enum":crate::elements::ElementEditField::ALL.map(crate::elements::ElementEditField::as_str).as_slice()}
            });
            row["properties"]["properties"]["minProperties"] = 0.into();
            row["anyOf"] = serde_json::json!([
                {"required":["fields"]},{"properties":{"properties":{"minProperties":1}}}
            ]);
            grammar::with(
                schema,
                serde_json::json!({"items":{"properties":{"selector":local}}}),
            )
        })
    },
);

pub(crate) const FIELDS: &[grammar::Field] = &[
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
    grammar::custom("channels", false, overrides::channels::schema),
    overrides::structure::REPLACEMENTS,
    overrides::structure::CHILDREN,
    overrides::channels::LAYER_CHANNELS,
    ELEMENT_OVERRIDES,
];

#[derive(Default)]
pub(crate) enum ThemeEdit {
    #[default]
    Retain,
    Set(Option<std::sync::Arc<Theme>>),
}

#[derive(Default)]
pub(crate) struct Edits {
    pub(crate) theme: ThemeEdit,
    pub(crate) axes: Vec<overrides::LocalAxisOverride>,
    pub(crate) removed: Vec<LayerSlot>,
    overlays: Vec<overlay::Attachment>,
    pub(crate) order: Option<Vec<LayerSlot>>,
    pub(crate) structure: overrides::structure::Changes,
    pub(crate) properties: Vec<overrides::PortableOverrideEntry>,
}

impl Edits {
    pub(crate) fn read(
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
        let mut properties = fields
            .get("element_overrides")
            .map(|v| overrides::read_mounted_overrides(v, path, inputs))
            .transpose()?
            .unwrap_or_default();

        if let Some(channels) = fields.get("channels") {
            overrides::channels::read(channels, path, fallback, inputs, &mut properties)?;
        }
        Ok(Self {
            structure: overrides::structure::Changes::read(fields, path, fallback, inputs)?,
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
        self.structure
            .install(&mut panel.child, &mut panel.edits, resolver)?;
        for (_, axis, options) in self.axes {
            panel.axis(axis, options)?;
        }
        if let Some(order) = self.order {
            install_order(&mut panel.child, order)?;
            panel.edits.reordered = true;
        }

        Ok(self.properties)
    }
}

pub(crate) fn install_order(
    child: &mut crate::builder::PlotDescription,
    order: Vec<LayerSlot>,
) -> Result<()> {
    let current = child.layer_draw_order_spec();
    let mut missing: HashSet<_> = current.iter().collect();
    if current.len() != order.len() || !order.iter().all(|s| missing.remove(s)) {
        return Err(invalid(
            "layer_draw_order must contain each active layer once",
        ));
    }
    child.payload_mut().layer_draw_order = order;
    Ok(())
}

pub(super) fn capture<D>(
    panel: &MountedPanel<D>,
    path: &str,
    owner: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    capture_controls(
        &panel.child,
        panel.theme_edited,
        panel.axis_edits,
        path,
        fields,
    )?;
    overlay::capture(panel, path, owner, ctx, fields)?;
    ctx.owner(owner, |ctx| {
        capture_elements(&panel.child, &panel.edits, path, ctx, fields)
    })
}

pub(crate) fn capture_controls(
    child: &crate::builder::PlotDescription,
    theme: bool,
    axis_count: usize,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    if theme {
        fields.insert(
            "theme",
            child
                .payload
                .theme
                .as_deref()
                .map(|theme| theme.try_encode(None))
                .transpose()?
                .unwrap_or_else(|| false.into()),
        );
    }
    if axis_count != 0 {
        let axes = child.local_axis_overrides_spec();
        let start = axes
            .len()
            .checked_sub(axis_count)
            .ok_or_else(|| invalid(format!("{path}: missing mounted axes")))?;
        fields.insert(
            "local_axis_overrides",
            overrides::encode_local_axis_overrides(&axes[start..], None)
                .map_err(|e| e.with_prefix(path))?,
        );
    }
    Ok(())
}

pub(crate) fn capture_elements(
    child: &crate::builder::PlotDescription,
    edits: &crate::builder::mount::MountEdits,
    path: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    let current = edits.current(child);
    let edits = current.as_ref();
    capture_declarations(child, edits, path, ctx, fields)?;
    if let Some(value) = overrides::capture_mount_edits(child, edits, overrides::MountScope::Draw)
        .map_err(|e| e.with_prefix(path))?
    {
        fields.insert("element_overrides", value);
    }

    Ok(())
}

pub(super) fn capture_declarations(
    child: &crate::builder::PlotDescription,
    edits: &crate::builder::mount::MountEdits,
    path: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    if !edits.removed.is_empty() {
        fields.insert("removed_layers", edits.removed.encode());
    }
    if edits.reordered {
        fields.insert(
            "layer_draw_order",
            crate::recipe::codec::array(child.layer_draw_order_spec()),
        );
    }
    ctx.with_nested_plot(|ctx| {
        overrides::structure::capture(child, edits, path, ctx, fields)?;
        overrides::channels::capture(child, edits, path, ctx, fields)
    })
}
