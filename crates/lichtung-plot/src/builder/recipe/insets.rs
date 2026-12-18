//! One scientific child per original declaration slot. Regional projections
//! are installed by the native host after its drawings have been acquired.

use super::{
    array_items, field, grammar, invalid, style, Blueprint, Capture, Codec, Encode, InlineTable,
    Inputs, Item, PlotDescription, Resolver, Result, Schema, TryEncode, Value,
};
use crate::{
    builder::description::PlotInset,
    coordinates::AxisWindow2D,
    data::source::collect_source,
    elements::ViewTarget,
    layout::{FacetCell, LayoutRect, PanelPath, PanelStep},
    recipe::{capture::check_portable_key, style::copy_fields},
    InsetOptions,
};
use toml_edit::{Array, TableLike};

mod edits;
pub(super) use edits::{style_edits_schema, EDITS};

const COMMON: &[grammar::Field] = &[
    grammar::optional::<usize>("slot"),
    grammar::optional::<FacetCell>("facet"),
    grammar::custom("target", false, ViewTarget::annotation_schema),
];
const FULL: &[grammar::Field] = &[
    grammar::mandatory::<LayoutRect>("rect"),
    grammar::optional::<AxisWindow2D>("source_window"),
    grammar::optional::<bool>("connectors"),
    grammar::custom("plot", true, super::schema),
];
const STYLE: &[grammar::Field] = &[grammar::custom("plot", true, |ctx| {
    style::schema(ctx, false)
})];

fn schema(ctx: &mut Schema, fields: &[grammar::Field]) -> serde_json::Value {
    let mut row = grammar::record(ctx, &[COMMON, fields].concat());
    row["properties"]["plot"] = grammar::with(
        row["properties"]["plot"].take(),
        serde_json::json!({"properties":{"kind":{"not":{"const":"table"}}}}),
    );
    grammar::array(grammar::with(
        row,
        grammar::at_most_one(&["facet", "target"]),
    ))
}

pub(super) const LIST: grammar::Field = grammar::custom("insets", false, |ctx| schema(ctx, FULL));

pub(super) fn style_schema(ctx: &mut Schema) -> serde_json::Value {
    schema(ctx, STYLE)
}

struct Attachment {
    path: String,
    slot: Option<usize>,
    rect: LayoutRect,
    options: InsetOptions,
    child: Blueprint,
}

pub(super) struct Plan {
    declarations: Vec<Attachment>,
    edits: Vec<edits::Change>,
}

fn nested<T>(visit: impl FnOnce() -> Result<T>) -> Result<T> {
    crate::operation::check()?;
    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, visit)
}

fn declarations<'a, T>(
    fields: &'a dyn TableLike,
    path: &str,
    spec: &[grammar::Field],
    mut read: impl FnMut(&'a dyn TableLike, &'a Item, &str) -> Result<T>,
) -> Result<Vec<T>> {
    let Some(list) = fields.get("insets") else {
        return Ok(Vec::new());
    };
    let names = [COMMON, spec].concat();
    collect_source(array_items(list)?.enumerate().map(|(index, row)| {
        let path = format!("{path}.insets[{index}]");
        nested(|| {
            let fields = grammar::record_fields(row, &names)?;
            let plot = fields
                .get("plot")
                .ok_or_else(|| invalid("missing child plot"))?;
            if plot.get("kind").and_then(Item::as_str) == Some("table") {
                return Err(invalid("a table cannot be a scientific inset"));
            }
            read(fields, plot, &path)
        })
        .map_err(|e| e.with_prefix(&path))
    }))
}

impl Plan {
    pub(super) fn read(
        fields: &dyn TableLike,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let declarations = declarations(fields, path, FULL, |row, plot, path| {
            Ok(Attachment {
                path: path.to_owned(),
                slot: row
                    .get("slot")
                    .map(|v| usize::decode(v, None))
                    .transpose()?,
                rect: field(row, "rect", None)?,
                options: InsetOptions {
                    target: ViewTarget::decode_annotation(row, "inset")?,
                    source_window: row
                        .get("source_window")
                        .map(|v| AxisWindow2D::decode(v, None))
                        .transpose()
                        .map_err(|e| e.with_prefix("source_window"))?,
                    connectors: field(row, "connectors", Some(false))?,
                },
                child: Blueprint::read(plot, &format!("{path}.plot"), fallback, inputs)?,
            })
        })?;
        Ok(Self {
            declarations,
            edits: edits::read(fields, path, Some(inputs))?,
        })
    }

    pub(super) fn install(
        self,
        host: &mut PlotDescription,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        for entry in self.declarations {
            nested(|| {
                let child = resolver.with_nested_plot(|r| entry.child.build_description(r))?;
                host.push_inset_at(child, entry.rect, entry.options, entry.slot)
            })
            .map_err(|e| e.with_prefix(&entry.path))?;
        }
        edits::install(self.edits, host, Some(resolver))
    }
}

fn target(inset: &PlotInset) -> Option<ViewTarget> {
    if inset.regions.is_empty() {
        inset.target.as_ref().map(|t| t.declaration().clone())
    } else {
        Some(ViewTarget::Members(
            inset.regions.values().map(|(p, _)| p.clone()).collect(),
        ))
    }
}

fn check_path(path: &PanelPath) -> Result<()> {
    for step in path.steps() {
        match step {
            PanelStep::Matrix(x, y) => {
                check_portable_key(x)?;
                check_portable_key(y)?;
            }
            PanelStep::Facet(cell) => cell.check_portable()?,
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    fields: &mut InlineTable,
    mut context: Option<&mut Capture>,
    path: &str,
) -> Result<()> {
    let mut rows = Array::new();
    for (i, inset) in host.insets_spec().iter().enumerate() {
        let path = format!("{path}.insets[{i}]");
        let row = nested(|| {
            host.validate_inset(inset)?;
            let mut row = InlineTable::new();
            row.insert("slot", inset.slot.encode());
            if let Some(target) = target(inset) {
                match &target {
                    ViewTarget::Facet(cell) => cell.check_portable()?,
                    ViewTarget::Members(paths) => {
                        for panel in paths {
                            check_path(panel)?;
                        }
                    }
                    ViewTarget::Each => {}
                }
                target.encode_annotation(&mut row);
            }
            let value = if let Some(ctx) = context.as_deref_mut() {
                row.insert("rect", inset.rect.encode());
                if let Some(window) = &inset.source_window {
                    row.insert("source_window", window.encode_field(None, "source_window")?);
                }
                if inset.connectors {
                    row.insert("connectors", true.into());
                }
                ctx.owner(&format!("inset_{}", inset.slot), |ctx| {
                    ctx.with_nested_plot(|ctx| {
                        inset.child.capture_recipe(ctx, &format!("{path}.plot"))
                    })
                })?
            } else {
                inset.child.capture_style(false)?
            };
            row.insert("plot", value);
            Ok(row)
        })
        .map_err(|e| e.with_prefix(&path))?;
        rows.push(row);
    }
    if !rows.is_empty() {
        fields.insert("insets", rows.into());
    }
    edits::capture(host, fields, context.is_none(), path)
}

pub(super) fn project(source: &dyn TableLike, style: &mut InlineTable) -> Result<()> {
    let rows = declarations(source, "plot", FULL, |fields, plot, _| {
        let mut row = InlineTable::new();
        copy_fields(fields, &mut row, &["slot", "target", "facet"])?;
        row.insert("plot", style::project(plot, None, false)?);
        Ok(row)
    })?;
    if !rows.is_empty() {
        style.insert("insets", Value::Array(rows.into_iter().collect()));
    }
    edits::project(source, style)
}

fn matches_target(inset: &PlotInset, expected: Option<ViewTarget>) -> bool {
    match (target(inset), expected) {
        (Some(ViewTarget::Members(actual)), Some(ViewTarget::Members(expected))) => {
            let set = |paths: Vec<_>| paths.into_iter().collect::<std::collections::HashSet<_>>();
            set(actual) == set(expected)
        }
        (actual, expected) => actual == expected,
    }
}

pub(super) fn read_style(fields: &dyn TableLike, path: &str) -> Result<style::StyleEdit> {
    let entries = declarations(fields, path, STYLE, |fields, plot, path| {
        let slot = fields
            .get("slot")
            .map(|v| usize::decode(v, None))
            .transpose()?;
        let target = ViewTarget::decode_annotation(fields, "inset")?;
        let child = style::PlotStyle::read(plot, path, false)?;
        // Native style edits are consumed. Keep the request only when
        // independent copies may need their own transaction.
        let copy = target.as_ref().map(|_| plot.clone());
        Ok((slot, target, child, copy, path.to_owned()))
    })?;
    let changes = edits::read(fields, path, None)?;
    Ok(Box::new(move |host| {
        let mut slots = std::collections::HashSet::new();
        let mut styled = std::collections::HashSet::new();
        for (index, (slot, expected, child, copy, path)) in entries.into_iter().enumerate() {
            nested(|| {
                let index = match slot {
                    Some(slot) => host
                        .insets_spec()
                        .binary_search_by_key(&slot, |i| i.slot)
                        .map_err(|_| invalid(format!("missing inset slot {slot}")))?,
                    None => index,
                };
                let inset = host
                    .insets_spec()
                    .get(index)
                    .filter(|inset| matches_target(inset, expected))
                    .ok_or_else(|| invalid("missing or incompatible inset slot or target"))?;
                let slot = inset.slot;
                if !slots.insert(slot) {
                    return Err(invalid("duplicate inset style slot"));
                }
                let regions = inset
                    .regions
                    .values()
                    .map(|(path, _)| path.clone())
                    .collect::<Vec<_>>();
                let inset = &mut host.payload_mut().insets[index];
                child.apply(&mut inset.child)?;
                let Some(copy) = copy else { return Ok(()) };
                let apply_copy = |child: &mut PlotDescription| {
                    style::PlotStyle::read(&copy, &path, false)?.apply(child)
                };
                for (key, edited) in &mut inset.edits {
                    styled.insert(PanelPath::from_steps(std::slice::from_ref(key)).inset(slot));
                    apply_copy(edited)?;
                }
                for panel in regions {
                    if host.region_drawing(&panel)?.is_some() {
                        let path = panel.inset(slot);
                        styled.insert(path.clone());
                        let child = host.inset_child_mut(
                            &path,
                            crate::builder::mount::MountEdit::FacetControl,
                        )?;
                        apply_copy(child)?;
                    }
                }
                Ok(())
            })
            .map_err(|e| e.with_prefix(&path))?;
        }
        edits::restore_local(host, &styled)?;
        edits::install(changes, host, None)
    }))
}
