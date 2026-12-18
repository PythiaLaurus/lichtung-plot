//! Original-key edits to generated members. A replacement is one independent
//! plot or a new projection, never a snapshot of the previous generated plot.
use crate::recipe::codec::{Encode, TryEncode};
use std::{collections::HashSet, sync::Arc};

use super::{
    array_items, collect_source, field, grammar, invalid, Capture, Codec, DrawBlueprint, Faceted,
    Inputs, Mapping, PanelDomain, Resolver, Result, Schema,
};
use crate::canvas::faceted::recipe::regions;
use crate::{
    builder::{
        recipe::{overrides, Blueprint as PlotBlueprint},
        AddedLayerContent,
    },
    coordinates::{AxisOptions, AxisRef},
    elements::{GuideSpec, LayerSlot, PlotTextAnnotation},
    layout::{FacetCell, FacetMapMode, PanelPath},
    Plot, Theme,
};
use toml_edit::{Array, InlineTable, Item, Value};

const AXIS: &[grammar::Field] = &[
    grammar::mandatory::<AxisRef>("axis"),
    grammar::custom("options", true, overrides::axis_options_portable_schema),
];
const FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    regions::FIELD,
    grammar::custom("plot", false, crate::builder::recipe::schema),
    grammar::custom("replace", false, DrawBlueprint::schema),
    grammar::custom("overlay", false, |ctx| {
        grammar::array(DrawBlueprint::schema(ctx))
    }),
    grammar::optional::<Vec<usize>>("contribution_slots"),
    grammar::optional::<Vec<usize>>("removed_overlay_slots"),
    grammar::optional::<Vec<LayerSlot>>("layer_draw_order"),
    grammar::custom("element_overrides", false, |ctx| {
        overrides::element_overrides_schema(ctx, false)
    }),
    grammar::optional::<Theme>("theme"),
    grammar::custom("inherit", false, |_| grammar::literal(true)),
    grammar::custom("axes", false, |ctx| {
        grammar::array(grammar::record(ctx, AXIS))
    }),
    grammar::custom("annotations", false, |ctx| {
        grammar::array(grammar::one_of([
            ctx.reference::<GuideSpec>(),
            ctx.reference::<PlotTextAnnotation>(),
        ]))
    }),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::with(
        grammar::record(ctx, FIELDS),
        serde_json::json!({
            "minProperties":2,
            "dependentRequired":{"removed_overlay_slots":["overlay"]},
            "allOf":[{"not":{"required":["plot","replace"]}},{"not":{"required":["theme","inherit"]}}]
        }),
    ))
}

enum ThemeEdit {
    Retain,
    Set(Option<Box<Theme>>),
}

enum Annotation {
    Guide(GuideSpec),
    Text(PlotTextAnnotation),
}

pub(super) struct Edit {
    cell: FacetCell,
    regions: Vec<regions::Region>,
    plot: Option<PlotBlueprint>,
    replace: Option<DrawBlueprint>,
    overlay: Vec<DrawBlueprint>,
    theme: ThemeEdit,
    axes: Vec<(AxisRef, AxisOptions)>,
    notes: Vec<Annotation>,
    slots: Option<Vec<usize>>,
    removed: Vec<usize>,
    order: Option<Vec<LayerSlot>>,
    overrides: Vec<overrides::PortableOverrideEntry>,
}

fn read_annotation(v: &Item) -> Result<Annotation> {
    let annotation = if v.get("text").is_some() {
        let mut note = PlotTextAnnotation::decode(v, None)?;
        if note.take_target().is_some() {
            return Err(invalid("mapped annotation already has a target"));
        }
        Annotation::Text(note)
    } else {
        let mut guide = GuideSpec::decode(v, None)?;
        if guide.take_target().is_some() {
            return Err(invalid("mapped guide already has a target"));
        }
        Annotation::Guide(guide)
    };
    Ok(annotation)
}

pub(super) fn read(
    item: Option<&Item>,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    domain: PanelDomain<'_>,
) -> Result<Vec<Edit>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    let items = array_items(item)?;
    seen.try_reserve(items.len())
        .map_err(|e| invalid(format!("mapped edits: {e}")))?;
    collect_source(items.enumerate().map(|(i, item)| {
        let path = format!("faceted.map.edits[{i}]");
        let fields = grammar::record_fields(item, FIELDS)?;
        let cell: FacetCell = field(fields, "facet", None)?;
        if fields.len() == 1 || !seen.insert(cell.try_copy()?) {
            return Err(invalid(format!(
                "{path}: empty or duplicate edit for {cell:?}"
            )));
        }
        if fields.contains_key("plot") && fields.contains_key("replace") {
            return Err(invalid(format!("{path}: conflicting replacement types")));
        }
        let plot = fields
            .get("plot")
            .map(|p| PlotBlueprint::read(p, &format!("{path}.plot"), fallback, inputs))
            .transpose()?;
        let replace = fields
            .get("replace")
            .map(|d| DrawBlueprint::read(d, &format!("{path}.replace"), fallback, inputs, domain))
            .transpose()?;
        let overlay = fields
            .get("overlay")
            .map(|a| {
                collect_source(array_items(a)?.enumerate().map(|(j, d)| {
                    DrawBlueprint::read(
                        d,
                        &format!("{path}.overlay[{j}]"),
                        fallback,
                        inputs,
                        domain,
                    )
                }))
            })
            .transpose()?
            .unwrap_or_default();
        let removed = field::<Vec<usize>>(fields, "removed_overlay_slots", Some(Vec::new()))?;
        if fields.contains_key("removed_overlay_slots") && overlay.is_empty() {
            return Err(invalid(format!(
                "{path}: removed_overlay_slots requires an overlay"
            )));
        }
        let theme = if let Some(value) = fields.get("inherit") {
            if value.as_bool() != Some(true) || fields.contains_key("theme") {
                return Err(invalid(format!(
                    "{path}: expected inherit=true without theme"
                )));
            }
            ThemeEdit::Set(None)
        } else if let Some(v) = fields.get("theme") {
            ThemeEdit::Set(Some(Box::new(Theme::decode(v, None)?)))
        } else {
            ThemeEdit::Retain
        };
        let axes = fields
            .get("axes")
            .map(|a| {
                collect_source(array_items(a)?.map(|v| {
                    let axis = grammar::record_fields(v, AXIS)?;
                    let opts = axis
                        .get("options")
                        .ok_or_else(|| invalid("missing axis options"))?;
                    Ok((
                        field(axis, "axis", None)?,
                        overrides::decode_axis_options_portable(opts)?,
                    ))
                }))
            })
            .transpose()?
            .unwrap_or_default();
        let notes = fields
            .get("annotations")
            .map(|a| collect_source(array_items(a)?.map(read_annotation)))
            .transpose()?
            .unwrap_or_default();
        Ok(Edit {
            cell,
            regions: regions::read(fields.get("regions"), &path, inputs)?,
            plot,
            replace,
            overlay,
            theme,
            axes,
            notes,
            slots: field(fields, "contribution_slots", Some(None))?,
            removed,
            order: field(fields, "layer_draw_order", Some(None))?,
            overrides: fields
                .get("element_overrides")
                .map(|v| overrides::read_overrides(v, false, &path, inputs))
                .transpose()?
                .unwrap_or_default(),
        })
    }))
}

// Contributions may interleave. Slot gaps record removals, not new layers.
enum Contribution {
    Overlay(DrawBlueprint),
    Note(Annotation),
}

impl Contribution {
    fn install(
        self,
        mut root: Faceted,
        cell: &FacetCell,
        resolver: &mut Resolver<'_>,
    ) -> Result<Faceted> {
        let cell = cell.try_copy()?;
        match self {
            Self::Overlay(draw) => root.map_facets(
                draw.build(resolver)?,
                crate::elements::ViewTarget::facet(cell),
                FacetMapMode::Overlay,
            ),
            Self::Note(Annotation::Guide(g)) => {
                root.install_guide(g.facet(cell))?;
                Ok(root)
            }
            Self::Note(Annotation::Text(t)) => root.text_annotation(t.facet(cell)),
        }
    }
}

pub(super) fn apply(
    mut root: Faceted,
    edits: Vec<Edit>,
    resolver: &mut Resolver<'_>,
) -> Result<Faceted> {
    for (i, edit) in edits.into_iter().enumerate() {
        crate::operation::check()?;
        let path = PanelPath::root().facet(edit.cell.try_copy()?);
        let index = root
            .index(&path)
            .map_err(|e| e.with_prefix(&format!("faceted.map.edits[{i}]")))?;
        if let Some(plot) = edit.plot {
            let plot = resolver.with_nested_plot(|r| plot.build_mounted_description(r, None))?;
            root = root.replace_panel(
                &path,
                Plot::<crate::kind::Any>::from_recipe_description(plot),
            )?;
        }
        if let Some(draw) = edit.replace {
            root = draw
                .build(resolver)
                .and_then(|draw| root.map_facets(draw, path.clone(), FacetMapMode::Replace))
                .map_err(|e| e.with_prefix(&format!("faceted.map.edits[{i}].replace")))?;
        }
        root = regions::apply(root, index, edit.regions, resolver)?;
        if let ThemeEdit::Set(theme) = edit.theme {
            root = root.theme_in(path.clone(), theme.map(|t| *t))?;
        }
        for (axis, opts) in edit.axes {
            root = root.axis_in(path.clone(), axis, opts)?;
        }
        let layers = edit
            .overlay
            .into_iter()
            .map(Contribution::Overlay)
            .chain(edit.notes.into_iter().map(Contribution::Note));
        let mut layers = collect_source(layers.map(Ok))?;
        if let Some(slots) = edit.slots {
            if slots.len() != layers.len() {
                return Err(invalid("mapped contribution slot count mismatch"));
            }
            let mut indexed = collect_source(slots.into_iter().zip(layers).map(Ok))?;
            indexed.sort_unstable_by_key(|e| e.0);
            for (slot, layer) in indexed {
                let plot = root.mapped_plot_mut(index).payload_mut();
                if slot < plot.next_added_slot || slot == usize::MAX {
                    return Err(invalid("invalid mapped contribution slot"));
                }
                plot.next_added_slot = slot;
                root = layer.install(root, &edit.cell, resolver)?;
            }
        } else {
            for layer in layers.drain(..) {
                root = layer.install(root, &edit.cell, resolver)?;
            }
        }
        if !edit.removed.is_empty() {
            let mut removed = HashSet::new();
            removed
                .try_reserve(edit.removed.len())
                .map_err(|e| invalid(format!("removed overlay slots: {e}")))?;
            removed.extend(edit.removed.iter().copied());
            let mut matched = 0;
            for (_, group) in root.mapped_overlay_draws(&path)? {
                let count = group.iter().filter(|slot| removed.contains(slot)).count();
                if count == group.len() {
                    return Err(invalid("omit a fully removed overlay from the recipe"));
                }
                matched += count;
            }
            if matched != edit.removed.len() {
                return Err(invalid(
                    "removed_overlay_slots must identify distinct overlay layers",
                ));
            }
            crate::canvas::faceted::strip_layers(root.mapped_plot_mut(index), |id| {
                removed.contains(&id)
            });
        }
        let plot = root.mapped_plot_mut(index);
        if let Some(order) = edit.order {
            let current = plot.layer_draw_order_spec();
            let mut missing: HashSet<_> = current.iter().collect();
            if order.len() != current.len() || !order.iter().all(|s| missing.remove(s)) {
                return Err(invalid(
                    "mapped layer_draw_order must contain each active layer once",
                ));
            }
            plot.payload_mut().layer_draw_order = order;
        }
        overrides::resolve_element_overrides(plot, edit.overrides, resolver)?;
    }
    Ok(root)
}

pub(super) fn capture(
    mapping: &Mapping,
    root: &Faceted,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut entries = Array::new();
    let mut initial = &mapping.draw;
    let mut margins = mapping.margins.iter().peekable();
    for (ordinal, member) in mapping.members.iter().enumerate() {
        crate::operation::check()?;
        if let Some(margin) = margins.next_if(|m| m.start == ordinal) {
            initial = &margin.draw;
        }
        let index = root.positions().authored[ordinal];
        let cell = &member.group.cell;
        let path = format!("faceted.map.edits[{}]", entries.len());
        let mut edit = InlineTable::new();
        let mut slots = Vec::new();
        let mut overlays = Array::new();
        let mut removed = Vec::new();
        let plot = root.canvas.placements.plot(index).expect("mounted plot");
        let mut active = HashSet::new();
        if !member.overlays.is_empty() {
            active
                .try_reserve(plot.added_layers_spec().len())
                .map_err(|e| invalid(format!("{path}: {e}")))?;
            active.extend(plot.added_layers_spec().iter().map(|e| e.slot));
        }
        for layer in &member.overlays {
            let live = layer.slots.iter().filter(|s| active.contains(s)).count();
            if live == 0 {
                continue;
            }
            if live != layer.slots.len() {
                removed
                    .try_reserve(layer.slots.len() - live)
                    .map_err(|e| invalid(format!("{path}: {e}")))?;
                removed.extend(layer.slots.iter().copied().filter(|s| !active.contains(s)));
            }
            slots.push(layer.slots[0]);
            let key = format!("{path}.overlay[{}]", overlays.len());
            let owner = format!("facet_{ordinal}_overlay_{}", layer.slots[0]);
            overlays.push(DrawBlueprint::capture(&layer.draw.draw, &key, &owner, ctx)?);
        }
        match &member.primary {
            None => {
                let mut child = plot.clone();
                if let Some(owner) = root.positions().edits.get(&index) {
                    child = owner.snapshot(child)?;
                }
                crate::canvas::faceted::strip_layers(&mut child, |slot| {
                    member.overlays.iter().any(|a| a.slots.contains(&slot))
                });
                child.payload_mut().element_overrides.clear();
                let role = format!("{path}.plot");
                child.validate_recipe_components(&role)?;
                edit.insert(
                    "plot",
                    ctx.owner(&format!("facet_{ordinal}"), |ctx| {
                        ctx.with_nested_plot(|ctx| child.capture_recipe(ctx, &role))
                    })?,
                );
            }
            Some(draw) if !Arc::ptr_eq(draw, initial) => {
                edit.insert(
                    "replace",
                    DrawBlueprint::capture(
                        &draw.draw,
                        &format!("{path}.replace"),
                        &format!("facet_{ordinal}"),
                        ctx,
                    )?,
                );
            }
            Some(_) => {}
        }
        if !overlays.is_empty() {
            edit.insert("overlay", overlays.into());
        }
        if !removed.is_empty() {
            edit.insert("removed_overlay_slots", removed.encode());
        }
        if let Some(owner) = root.positions().edits.get(&index) {
            regions::capture(owner, plot, member.primary.is_some(), &path, &mut edit)?;
        }
        capture_controls(root, index, &mut edit, &mut slots)?;
        if !slots.is_empty() {
            edit.insert("contribution_slots", slots.encode());
            edit.insert(
                "layer_draw_order",
                crate::recipe::codec::array(plot.layer_draw_order_spec()),
            );
        }
        if let Some(value) = overrides::capture_element_overrides(plot, None, false)? {
            edit.insert("element_overrides", value);
        }
        if !edit.is_empty() {
            edit.insert("facet", cell.portable_value()?);
            entries.push(Value::from(edit));
        }
    }
    if !entries.is_empty() {
        fields.insert("edits", entries.into());
    }
    Ok(())
}

fn capture_controls(
    root: &Faceted,
    index: usize,
    edit: &mut InlineTable,
    slots: &mut Vec<usize>,
) -> Result<()> {
    let Some(owner) = root.positions().edits.get(&index) else {
        return Ok(());
    };
    let plot = root.canvas.placements.plot(index).expect("mounted member");
    if owner.root.theme {
        if let Some(theme) = &plot.payload.theme {
            edit.insert("theme", theme.encode_field(None, "faceted theme")?);
        } else {
            edit.insert("inherit", true.into());
        }
    }
    if owner.root.axes > 0 {
        let mut axes = Array::new();
        for (_, axis, opts) in
            &plot.local_axis_overrides_spec()[owner.root.child_axis_count(plot)?..]
        {
            let mut row = InlineTable::new();
            row.insert("axis", axis.encode());
            row.insert(
                "options",
                overrides::encode_axis_options_portable(opts, None)?,
            );
            axes.push(Value::from(row));
        }
        edit.insert("axes", axes.into());
    }
    let mut notes = Array::new();
    for entry in plot
        .added_layers_spec()
        .iter()
        .filter(|e| owner.owns_annotation(e.slot))
    {
        slots.push(entry.slot);
        if let Some(guide) = entry.guide() {
            let mut guide = guide.clone();
            guide.take_target();
            notes.push(guide.try_encode(None)?);
        } else if let AddedLayerContent::Authored(layer) = &entry.content {
            let e = layer
                .panel_annotation()
                .ok_or_else(|| invalid("expected a panel annotation"))?;
            let pos = e.get_at().expect("note position").clone();
            let text = e.kind.declared_text().expect("note text").clone();
            let note = PlotTextAnnotation::at(pos, text)?;
            let note = if e.role() == crate::elements::ElementRole::PanelTag {
                note.into_panel_tag()?
            } else {
                note
            };
            notes.push(note.try_encode(None)?);
        }
    }
    if !notes.is_empty() {
        edit.insert("annotations", notes.into());
    }
    Ok(())
}
