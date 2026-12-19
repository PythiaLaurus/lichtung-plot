//! Retain each live physical overlay source, including the declaration slots
//! assigned before any partial layer deletions.
use super::{
    array_items, collect_source, field, grammar, invalid, overrides, Array, Blueprint, Capture,
    Codec, InlineTable, Inputs, Item, LayerSlot, MountedPanel, Resolver, Result, Schema, Value,
};
use crate::recipe::codec::{Encode, TryEncode};
use crate::{
    builder::{mount::MountedOverlay, recipe::paths},
    coordinates::{AxisRef, DataClip, SecondaryAxis},
    elements::{DomainUse, LayerAnchor, LayerKey, LayerOrder, Overlay},
    layout::{FacetCell, PanelPath},
    recipe::codec::choice,
};

choice!(DomainUse {Include=>"include", Ignore=>"ignore", XOnly=>"x_only", YOnly=>"y_only"});

const FIELDS: &[grammar::Field] = &[
    grammar::custom("plot", true, crate::builder::recipe::schema),
    grammar::optional::<usize>("slot"),
    grammar::optional::<Vec<usize>>("removed_slots"),
    grammar::optional::<String>("name"),
    grammar::optional::<LayerKey>("key"),
    grammar::optional::<DomainUse>("domain"),
    grammar::custom("clip", false, overrides::clip_schema),
    grammar::optional::<FacetCell>("source_view"),
    grammar::optional::<PanelPath>("source_region"),
    grammar::optional::<AxisRef>("x_axis"),
    grammar::optional::<AxisRef>("y_axis"),
    grammar::optional::<bool>("x_axis_bare_side"),
    grammar::optional::<bool>("y_axis_bare_side"),
    grammar::custom("order", false, |_| grammar::choices(&["above", "below"])),
    grammar::optional::<LayerSlot>("before"),
    grammar::optional::<LayerSlot>("after"),
];

const AXIS: &[grammar::Field] = &[
    grammar::custom("secondary_axis", true, |ctx| {
        grammar::with(
            SecondaryAxis::schema(ctx),
            serde_json::json!({"properties":{"kind":{"const":"independent"}}, "not":{"required":["transform"]}}),
        )
    }),
    grammar::mandatory::<usize>("index"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::one_of([
        grammar::record(ctx, AXIS),
        grammar::with(
            grammar::record(ctx, FIELDS),
            grammar::at_most_one(&["order", "before", "after"]),
        ),
    ]))
}

pub(super) enum Attachment {
    Axis(usize, Box<SecondaryAxis>),
    Layer(Box<Layer>),
}

pub(super) struct Layer {
    source: Blueprint,
    options: Overlay,
    clip: Option<paths::Input<DataClip>>,
    slot: Option<usize>,
    removed: Vec<usize>,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Vec<Attachment>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    collect_source(array_items(item)?.enumerate().map(|(i, item)| {
        let path = format!("{path}.overlays[{i}]");
        if let Some(axis) = item.get("secondary_axis") {
            let fields = grammar::record_fields(item, AXIS)?;
            return Ok(Attachment::Axis(
                field(fields, "index", None)?,
                Box::new(SecondaryAxis::from_recipe_item(axis)?),
            ));
        }
        let fields = grammar::record_fields(item, FIELDS)?;
        let source = Blueprint::read(
            fields
                .get("plot")
                .ok_or_else(|| invalid(format!("{path}.plot is required")))?,
            &format!("{path}.plot"),
            fallback,
            inputs,
        )?;
        let order = match (
            fields.get("order"),
            fields.get("before"),
            fields.get("after"),
        ) {
            (None, None, None) => None,
            (Some(v), None, None) if v.as_str() == Some("above") => Some(LayerOrder::Above),
            (Some(v), None, None) if v.as_str() == Some("below") => Some(LayerOrder::Below),
            (None, Some(v), None) => Some(LayerOrder::before(LayerSlot::decode(v, None)?)),
            (None, None, Some(v)) => Some(LayerOrder::after(LayerSlot::decode(v, None)?)),
            _ => {
                return Err(invalid(format!(
                    "{path}: invalid or conflicting overlay order"
                )))
            }
        };
        let options = Overlay {
            name: field(fields, "name", Some(None))?,
            key: field(fields, "key", Some(None))?,
            domain: field(fields, "domain", Some(DomainUse::Include))?,
            source_view: field(fields, "source_view", Some(None))?,
            source_region: field(fields, "source_region", Some(None))?,
            x_axis: field(fields, "x_axis", Some(None))?,
            y_axis: field(fields, "y_axis", Some(None))?,
            x_axis_bare_side: field(fields, "x_axis_bare_side", Some(false))?,
            y_axis_bare_side: field(fields, "y_axis_bare_side", Some(false))?,
            order,
            ..Overlay::default()
        };
        for (bare, axis) in [
            (options.x_axis_bare_side, &options.x_axis),
            (options.y_axis_bare_side, &options.y_axis),
        ] {
            if bare && !matches!(axis, Some(AxisRef::Secondary { index: 0, .. })) {
                return Err(invalid(format!(
                    "{path}: bare side requires a secondary axis at index zero"
                )));
            }
        }
        options.validate()?;
        Ok(Attachment::Layer(Box::new(Layer {
            source,
            options,
            clip: fields
                .get("clip")
                .map(|v| overrides::read_clip(v, &format!("{path}.clip"), inputs))
                .transpose()?,
            slot: field(fields, "slot", Some(None))?,
            removed: field(fields, "removed_slots", Some(Vec::new()))?,
        })))
    }))
}

impl Attachment {
    pub(super) fn install<D>(
        self,
        panel: &mut MountedPanel<D>,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        match self {
            Self::Axis(index, axis) => {
                panel
                    .overlays
                    .push(MountedOverlay::axis_only(&mut panel.child, index, *axis)?);
                Ok(())
            }
            Self::Layer(layer) => layer.install(panel, resolver),
        }
    }
}

impl Layer {
    pub(super) fn install<D>(
        mut self,
        panel: &mut MountedPanel<D>,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        let source = resolver.with_nested_plot(|r| self.source.build_description(r))?;
        self.options.clip = self.clip.map(|c| c.build(resolver)).transpose()?;
        if let Some(slot) = self.slot {
            let next = &mut panel.child.payload_mut().next_added_slot;
            if slot < *next {
                return Err(invalid("overlay slot overlaps an earlier declaration"));
            }
            *next = slot;
        }
        panel.overlay(source, self.options)?;
        if !self.removed.is_empty() {
            let slots = &panel.overlays.last().expect("installed overlay").slots;
            let removed: super::HashSet<_> = self.removed.iter().copied().collect();
            if removed.len() != self.removed.len()
                || removed.len() >= slots.len()
                || !removed.iter().all(|s| slots.binary_search(s).is_ok())
            {
                return Err(invalid(
                    "removed_slots must name a distinct proper subset of this overlay",
                ));
            }
            crate::builder::strip_layers(&mut panel.child, |s| removed.contains(&s));
        }
        Ok(())
    }
}

pub(super) fn capture<D>(
    panel: &MountedPanel<D>,
    path: &str,
    owner: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    if panel.overlays.is_empty() {
        return Ok(());
    }
    let active: super::HashSet<_> = panel
        .child
        .added_layers_spec()
        .iter()
        .map(|e| e.slot)
        .collect();
    let mut layers = Array::new();
    let order = panel.child.layer_draw_order_spec();
    for layer in &panel.overlays {
        crate::operation::check()?;
        let removed = collect_source(
            layer
                .slots
                .iter()
                .copied()
                .filter(|s| !active.contains(s))
                .map(Ok),
        )?;
        if removed.len() == layer.slots.len() {
            for (index, axis) in layer.axes(&panel.child) {
                let mut row = InlineTable::new();
                row.insert("index", index.encode());
                row.insert(
                    "secondary_axis",
                    axis.recipe_value(None).map_err(|e| {
                        e.with_prefix(&format!("{path}.overlays[{}].secondary_axis", layers.len()))
                    })?,
                );
                layers.push(row);
            }
            continue;
        }
        let key = format!("{path}.overlays[{}]", layers.len());
        let mut row = encode(&layer.options, order, fields).map_err(|e| e.with_prefix(&key))?;
        let slot = layer.slots[0];
        row.insert("slot", slot.encode());
        if !removed.is_empty() {
            row.insert("removed_slots", removed.encode());
        }
        let owner = format!("{owner}_overlay_{slot}");
        row.insert(
            "plot",
            ctx.owner(&owner, |ctx| {
                ctx.with_nested_plot(|ctx| {
                    layer
                        .source
                        .as_ref()
                        .expect("live overlay")
                        .capture_recipe(ctx, &format!("{key}.plot"))
                })
            })?,
        );
        layers.push(row);
    }
    if !layers.is_empty() {
        fields.insert("overlays", layers.into());
    }
    Ok(())
}

fn encode(options: &Overlay, active: &[LayerSlot], strip: &mut InlineTable) -> Result<InlineTable> {
    let mut row = InlineTable::new();
    if let Some(name) = &options.name {
        row.insert("name", name.encode());
    }
    if let Some(key) = &options.key {
        row.insert("key", key.try_encode(None)?);
    }
    if let Some(view) = &options.source_view {
        row.insert("source_view", view.portable_value()?);
    }
    if let Some(region) = &options.source_region {
        row.insert("source_region", region.encode());
    }
    if let Some(clip) = &options.clip {
        row.insert("clip", overrides::encode_clip(clip));
    }
    if let Some(x) = &options.x_axis {
        row.insert("x_axis", x.encode());
    }
    if let Some(y) = &options.y_axis {
        row.insert("y_axis", y.encode());
    }
    if options.x_axis_bare_side {
        row.insert("x_axis_bare_side", true.into());
    }
    if options.y_axis_bare_side {
        row.insert("y_axis_bare_side", true.into());
    }
    if options.domain != DomainUse::Include {
        row.insert("domain", options.domain.encode());
    }
    if let Some(order) = &options.order {
        let slot = |anchor: &LayerAnchor| match anchor {
            LayerAnchor::Slot(slot) => Ok(*slot),
            LayerAnchor::Ref(reference) => reference.scientific_slot(),
        };
        let (key, value) = match order {
            LayerOrder::Above => ("order", "above".into()),
            LayerOrder::Below => ("order", "below".into()),
            LayerOrder::Before(a) | LayerOrder::After(a) => {
                let anchor = slot(a)?;
                if !active.contains(&anchor) {
                    // Keep the surviving order without restoring a deleted anchor.
                    strip.insert("layer_draw_order", crate::recipe::codec::array(active));
                    return Ok(row);
                }
                let key = if matches!(order, LayerOrder::Before(_)) {
                    "before"
                } else {
                    "after"
                };
                (key, anchor.encode())
            }
        };
        row.insert(key, value);
    }
    Ok(row)
}
