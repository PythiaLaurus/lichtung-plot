//! Facet-owned controls address a single local scientific mount. Generated
//! members also need the edits made after the draw produced that occurrence.
use super::{
    array_items, collect_source, field, grammar, invalid, Faceted, HashSet, InlineTable, Inputs,
    Item, PanelEdits, PlotDescription, Resolver, Result, Schema,
};
use crate::recipe::codec::Encode;
use crate::{
    builder::{
        mount::MountEdit,
        recipe::{mounted, overrides},
    },
    canvas::faceted::controls::region,
    elements::ElementQuery,
    layout::{PanelPath, PanelStep},
    recipe::capture::check_portable_key,
};
use toml_edit::Array;

pub(in crate::canvas::faceted) const FIELD: grammar::Field =
    grammar::custom("regions", false, |ctx| ctx.named("FacetRegions", schema));

fn fields() -> Vec<grammar::Field> {
    let mut fields = vec![grammar::custom("panel", true, |ctx| {
        grammar::with(
            ctx.reference::<PanelPath>(),
            serde_json::json!({
                "type":"array", "minItems":1,"maxItems":1,
                "items":{"oneOf":[{"required":["marginal"]},{"required":["matrix"]}]}
            }),
        )
    })];
    fields.extend(
        mounted::FIELDS
            .iter()
            .copied()
            .filter(|f| f.name != "overlays"),
    );
    fields
}

fn schema(ctx: &mut Schema) -> serde_json::Value {
    let entry = grammar::with(
        grammar::record(ctx, &fields()),
        serde_json::json!({"minProperties":2}),
    );
    grammar::with(grammar::array(entry), serde_json::json!({"minItems":1}))
}

pub(in crate::canvas::faceted) struct Region {
    local: PanelPath,
    edits: mounted::Edits,
    path: String,
}

fn validate(local: &PanelPath) -> Result<()> {
    match local.steps() {
        [PanelStep::Matrix(x, y)] => {
            check_portable_key(x)?;
            check_portable_key(y)
        }
        [PanelStep::Marginal(_)] => Ok(()),
        _ => Err(invalid("expected one Matrix or Marginal region")),
    }
}

pub(in crate::canvas::faceted) fn read(
    item: Option<&Item>,
    parent: &str,
    inputs: &mut Inputs,
) -> Result<Vec<Region>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let fields = fields();
    let mut seen = HashSet::new();
    let entries = array_items(item).map_err(|e| e.with_prefix(&format!("{parent}.regions")))?;
    if entries.len() == 0 {
        return Err(invalid(format!(
            "{parent}.regions requires at least one edit"
        )));
    }
    collect_source(entries.enumerate().map(|(i, item)| {
        let path = format!("{parent}.regions[{i}]");
        let table = grammar::record_fields(item, &fields).map_err(|e| e.with_prefix(&path))?;
        let local: PanelPath = field(table, "panel", None).map_err(|e| e.with_prefix(&path))?;
        validate(&local).map_err(|e| e.with_prefix(&path))?;
        if table.len() == 1 || !seen.insert(local.clone()) {
            return Err(invalid(format!(
                "{path}: empty or duplicate region edit {local:?}"
            )));
        }
        let edits = mounted::Edits::read(table, &path, None, inputs)
            .map_err(|e| crate::recipe::codec::at_owner(e, &path))?;
        Ok(Region { local, edits, path })
    }))
}

pub(in crate::canvas::faceted) fn apply(
    mut root: Faceted,
    index: usize,
    entries: Vec<Region>,
    resolver: &mut Resolver<'_>,
) -> Result<Faceted> {
    for Region { local, edits, path } in entries {
        crate::operation::check()?;
        let facet = &root.positions().cells[index].cell;
        let target = PanelPath::root().facet(facet.try_copy()?).prefixed(&local);
        root = install(root, index, &local, &target, edits, resolver)
            .map_err(|e| e.with_prefix(&format!("{path} at {target:?}")))?;
    }
    Ok(root)
}

pub(in crate::canvas::faceted) fn install(
    mut root: Faceted,
    index: usize,
    local: &PanelPath,
    target: &PanelPath,
    edits: mounted::Edits,
    resolver: &mut Resolver<'_>,
) -> Result<Faceted> {
    if !local.is_root() {
        region(
            root.canvas.placements.plot(index).expect("occupied facet"),
            local,
        )?;
    }
    if let mounted::ThemeEdit::Set(theme) = edits.theme {
        root = root.theme_in(target.clone(), theme.map(std::sync::Arc::unwrap_or_clone))?;
    }
    for (_, axis, options) in edits.axes {
        root = root.axis_in(target.clone(), axis, options)?;
    }
    if !edits.removed.is_empty() {
        let refs =
            collect_source(edits.removed.into_iter().map(|slot| {
                root.element_ref(ElementQuery::root().panel(target.clone()).slot(slot))
            }))?;
        root = root.remove_elements(refs)?;
    }
    {
        let placements = std::sync::Arc::make_mut(&mut root.canvas.placements);
        let (plot, owner) = placements.facet_edit(index);
        edits
            .structure
            .install_at(plot, local, resolver, |child, change| {
                owner.record_elements(local.clone(), child, change)
            })?;
    }
    if let Some(order) = edits.order {
        let placements = std::sync::Arc::make_mut(&mut root.canvas.placements);
        let (plot, owner) = placements.facet_edit(index);
        let slots = if local.is_root() {
            PanelPath::root()
        } else {
            region(plot, local)?.inset_slots
        };
        let child = plot.inset_child_mut(&slots, MountEdit::RestoreOrder)?;
        mounted::install_order(child, order)?;
        owner.record_elements(local.clone(), child, MountEdit::RestoreOrder)?;
    }
    let placements = std::sync::Arc::make_mut(&mut root.canvas.placements);
    let (plot, owner) = placements.facet_edit(index);
    apply_properties(plot, owner, local, edits.properties, resolver)?;
    Ok(root)
}

pub(in crate::canvas::faceted) fn apply_properties(
    plot: &mut PlotDescription,
    owner: &mut PanelEdits,
    local: &PanelPath,
    edits: Vec<overrides::PortableOverrideEntry>,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    overrides::apply_mount_edits(plot, local, edits, resolver, |child, change| {
        owner.record_elements(local.clone(), child, change)
    })
}

pub(in crate::canvas::faceted) fn capture(
    owner: &PanelEdits,
    plot: &PlotDescription,
    mut generated: Option<(&mut crate::recipe::capture::Capture, usize)>,
    parent: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut entries = Array::new();
    let mut regions = collect_source(owner.regions.iter().map(|(local, region)| {
        validate(local).map_err(|e| e.with_prefix(&format!("{parent}.regions")))?;
        Ok((local.encode(), local, region))
    }))?;
    regions.sort_by_cached_key(|(value, _, _)| value.to_string());
    for (panel, local, entry) in regions {
        crate::operation::check()?;
        let path = format!("{parent}.regions[{}]", entries.len());
        let child = region(plot, local).map_err(|e| e.with_prefix(&path))?.plot;
        let mut row = InlineTable::new();
        mounted::capture_controls(
            child,
            entry.controls.theme,
            entry.controls.axes,
            &path,
            &mut row,
        )?;
        if let (Some(edits), Some((ctx, ordinal))) = (entry.elements.as_deref(), generated.as_mut())
        {
            ctx.owner(&format!("facet_{ordinal}"), |ctx| {
                mounted::capture_elements(child, edits, &path, ctx, &mut row)
            })?;
        }
        if !row.is_empty() {
            row.insert("panel", panel);
            entries.push(row);
        }
    }
    if !entries.is_empty() {
        fields.insert("regions", entries.into());
    }
    Ok(())
}
