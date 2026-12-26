//! Only post-mount changes cross this boundary. Both native regions and
//! drawing-backed regions use the same original panel and declaration slot.

use std::collections::HashSet;

use super::{
    array_items, check_path, collect_source, field, grammar, invalid, Array, Encode, InlineTable,
    Inputs, PanelPath, PanelStep, PlotDescription, Resolver, Result, Schema, TableLike,
};
use crate::{
    builder::{
        mount::{MountEdit, MountEdits},
        recipe::{mounted, overrides},
    },
    elements::{ElementQuery, LayerSlot, OccurrenceIdentity},
    Plot,
};

const PANEL: grammar::Field = grammar::custom("panel", true, |ctx| {
    grammar::with(
        ctx.reference::<PanelPath>(),
        serde_json::json!({
            "type":"array", "minItems":2,
            "prefixItems":[
                {"oneOf":[{"required":["facet"]},{"required":["matrix"]},{"required":["marginal"]}]},
                {"required":["inset"]}
            ]
        }),
    )
});

const FULL: &[grammar::Field] = &[
    PANEL,
    grammar::optional::<Vec<LayerSlot>>("removed_layers"),
    grammar::optional::<Vec<LayerSlot>>("layer_draw_order"),
    mounted::ELEMENT_OVERRIDES,
    grammar::custom("channels", false, overrides::channels::schema),
    overrides::structure::REPLACEMENTS,
    overrides::structure::CHILDREN,
    overrides::channels::LAYER_CHANNELS,
];
const STYLE: &[grammar::Field] = &[
    PANEL,
    grammar::custom("element_overrides", true, |ctx| {
        overrides::element_overrides_schema(ctx, true)
    }),
];

pub(in crate::builder::recipe) const EDITS: grammar::Field =
    grammar::custom("inset_edits", false, |ctx| {
        grammar::array(grammar::with(
            grammar::record(ctx, FULL),
            serde_json::json!({"minProperties":2}),
        ))
    });

pub(in crate::builder::recipe) fn style_edits_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(ctx, STYLE))
}

pub(super) struct Change {
    path: String,
    panel: PanelPath,
    removed: Vec<LayerSlot>,
    order: Option<Vec<LayerSlot>>,
    structure: overrides::structure::Changes,
    properties: Vec<overrides::PortableOverrideEntry>,
}

pub(super) fn read(
    fields: &dyn TableLike,
    path: &str,
    mut inputs: Option<&mut Inputs>,
) -> Result<Vec<Change>> {
    let Some(list) = fields.get("inset_edits") else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    collect_source(array_items(list)?.enumerate().map(|(i, item)| {
        let path = format!("{path}.inset_edits[{i}]");
        let mut read = || {
            let row = grammar::record_fields(item, if inputs.is_some() { FULL } else { STYLE })?;
            let panel: PanelPath = field(row, "panel", None)?;
            if !matches!(
                panel.steps(),
                [
                    PanelStep::Facet(_)
                        | PanelStep::Matrix(..)
                        | PanelStep::Marginal(_)
                        | PanelStep::UpsetAttribute(_),
                    PanelStep::Inset(_),
                    ..
                ]
            ) || row.len() < 2
                || !seen.insert(panel.clone())
            {
                return Err(invalid("expected one edit per keyed inset path"));
            }
            let (removed, order, structure, properties) =
                if let Some(inputs) = inputs.as_deref_mut() {
                    let edits = mounted::Edits::read(row, &path, None, inputs)?;
                    (
                        edits.removed,
                        edits.order,
                        edits.structure,
                        edits.properties,
                    )
                } else {
                    let props = row
                        .get("element_overrides")
                        .ok_or_else(|| invalid("missing inset element_overrides"))?;
                    (
                        Vec::new(),
                        None,
                        overrides::structure::Changes::default(),
                        overrides::decode_element_overrides(props, true)?,
                    )
                };
            Ok(Change {
                path: path.clone(),
                panel,
                removed,
                order,
                structure,
                properties,
            })
        };
        read().map_err(|e| e.with_prefix(&path))
    }))
}

pub(super) fn install(
    changes: Vec<Change>,
    host: &mut PlotDescription,
    mut resolver: Option<&mut Resolver<'_>>,
) -> Result<()> {
    for Change {
        path,
        panel,
        removed,
        order,
        structure,
        properties,
    } in changes
    {
        let apply = || {
            crate::operation::check()?;
            let target =
                host.resolve_inset_path(&OccurrenceIdentity::root_plot(host), panel.steps())?;
            if target.inset_slots != panel {
                return Err(invalid("expected a child declaration path"));
            }
            if !removed.is_empty() {
                let plot = Plot::<crate::kind::Any>::from_recipe_description(host.clone());
                let refs = collect_source(removed.into_iter().map(|slot| {
                    plot.element_ref(ElementQuery::root().panel(panel.clone()).slot(slot))
                }))?;
                *host = plot.remove_elements(refs)?.into_description();
            }
            if let Some(r) = resolver.as_deref_mut() {
                structure.install_at(host, &panel, r, |_, _| Ok(()))?;
            }
            if let Some(order) = order {
                mounted::install_order(
                    host.inset_child_mut(&panel, MountEdit::RestoreOrder)?,
                    order,
                )?;
            }
            overrides::apply_inset_edits(host, &panel, properties, resolver.as_deref_mut())
        };
        apply().map_err(|e| e.with_prefix(&format!("{path} at {panel:?}")))?;
    }
    Ok(())
}

fn recorded(host: &PlotDescription) -> impl Iterator<Item = (&PanelPath, &MountEdits)> {
    let native = host.insets_spec().iter().map(|inset| &inset.changes);
    let strips = host.payload.strips.iter().flatten().map(|p| &p.inset_edits);
    let cells = host
        .payload
        .matrix_regions
        .iter()
        .flat_map(|grid| grid.cells.values().map(|p| &p.inset_edits));
    native.chain(strips).chain(cells).flatten()
}

// Base Plot style can write directly to a channel, e.g. scatter point
// size. Reapply the receiver's more specific declarations before installing
// the incoming keyed edits. Selected members retain their own overrides.
pub(super) fn restore_local(host: &mut PlotDescription, styled: &HashSet<PanelPath>) -> Result<()> {
    if styled.is_empty() {
        return Ok(());
    }
    let affected = collect_source(
        recorded(host)
            .filter(|(path, changes)| {
                styled.contains(&path.steps()[..2]) && !changes.properties.is_empty()
            })
            .map(|(panel, changes)| {
                let child = host
                    .resolve_inset_path(&OccurrenceIdentity::root_plot(host), panel.steps())?
                    .plot;
                Ok((
                    panel.try_clone()?,
                    changes.current(child).properties.clone(),
                ))
            }),
    )?;
    for (panel, properties) in affected {
        let child = host.inset_child_mut(&panel, MountEdit::FacetControl)?;
        let mut plot = Plot::<crate::kind::Any>::from_recipe_description(child.clone());
        for (key, record) in properties {
            if key.selection.is_some() || key.occurrence.is_some() || record.is_empty() {
                continue;
            }
            if let Some((target, edits)) =
                overrides::rebind_declaration(child, &key, &plot, record.slot, &record)?
            {
                crate::elements::ops::restore_properties(&mut plot.description, &target, &edits)?;
            }
        }
        *child = plot.into_description();
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    fields: &mut InlineTable,
    mut context: Option<&mut super::Capture>,
    path: &str,
) -> Result<()> {
    let mut rows = collect_source(recorded(host).map(|(panel, edits)| {
        check_path(panel)?;
        Ok((panel.encode(), panel, edits))
    }))?;
    rows.sort_by_cached_key(|(key, _, _)| key.to_string());
    let mut array = Array::new();
    for (key, panel, edits) in rows {
        crate::operation::check()?;
        let child = host
            .resolve_inset_path(&OccurrenceIdentity::root_plot(host), panel.steps())?
            .plot;
        let mut row = InlineTable::new();
        let path = format!("{path}.inset_edits[{}]", array.len());
        let current = edits.current(child);
        let edits = current.as_ref();
        let scope = if let Some(ctx) = context.as_deref_mut() {
            ctx.owner(&format!("inset_edit_{}", array.len()), |ctx| {
                mounted::capture_declarations(child, edits, &path, ctx, &mut row)
            })?;
            overrides::MountScope::Inset
        } else {
            overrides::MountScope::InsetStyle
        };
        if let Some(properties) =
            overrides::capture_mount_edits(child, edits, scope).map_err(|e| e.with_prefix(&path))?
        {
            row.insert("element_overrides", properties);
        }
        if !row.is_empty() {
            row.insert("panel", key);
            array.push(row);
        }
    }
    if !array.is_empty() {
        fields.insert("inset_edits", array.into());
    }
    Ok(())
}

pub(super) fn project(source: &dyn TableLike, style: &mut InlineTable) -> Result<()> {
    let Some(list) = source.get("inset_edits") else {
        return Ok(());
    };
    let mut rows = Array::new();
    for item in array_items(list)? {
        let fields = grammar::record_fields(item, FULL)?;
        if let Some(properties) = overrides::project_mounted_properties(fields)? {
            let mut row = InlineTable::new();
            row.insert("panel", field::<PanelPath>(fields, "panel", None)?.encode());
            row.insert("element_overrides", properties);
            rows.push(row);
        }
    }
    if !rows.is_empty() {
        style.insert("inset_edits", rows.into());
    }
    Ok(())
}
