//! Regional declarations reuse the native scientific drawing codecs. An
//! unchanged sibling is a reference to the draw, never a second data input.
use super::{
    array_items, capture_element, decode_added_layer, encode_added_layer, field, grammar, invalid,
    path_text, read_element, table, Capture, Codec, ElementOwner, Encode, InlineTable, Inputs,
    LayerSlot, PendingAddedLayer, PendingElement, PlotDescription, Resolver, Result, TableLike,
};
use crate::{
    builder::{
        mount::{
            structure::{Branch, Child, Layer, Plan},
            MountEdit, MountEdits,
        },
        recipe::extras,
    },
    elements::{BarPointLayer, PointLayer},
    layout::PanelPath,
};
use std::collections::HashSet;
use toml_edit::Array;

pub(in crate::builder::recipe) const REPLACEMENTS: grammar::Field =
    grammar::custom("replacements", false, |ctx| {
        ctx.named("MountedReplacements", |ctx| {
            let single =
                |schema| grammar::with(schema, serde_json::json!({"minItems":1,"maxItems":1}));
            let row = grammar::object(
                [
                    ("target", ctx.reference::<LayerSlot>()),
                    ("layer", super::added_layers_schema(ctx)["items"].take()),
                    ("point_layers", single(extras::point_layers_schema(ctx))),
                    ("bar_point_layers", single(extras::bar_points_schema(ctx))),
                ],
                &["target"],
            );
            grammar::with(
                grammar::array(grammar::with(
                    row,
                    grammar::exclusive(&["layer", "point_layers", "bar_point_layers"]),
                )),
                serde_json::json!({"minItems":1}),
            )
        })
    });

pub(in crate::builder::recipe) const CHILDREN: grammar::Field =
    grammar::custom("siblings", false, |ctx| {
        ctx.named("MountedSiblings", |ctx| {
            let row = grammar::object(
                [
                    ("layer", ctx.reference::<usize>()),
                    ("path", grammar::array(ctx.reference::<usize>())),
                    (
                        "children",
                        grammar::array(grammar::one_of([
                            ctx.reference::<usize>(),
                            super::element_schema(ctx),
                        ])),
                    ),
                ],
                &["layer", "path", "children"],
            );
            grammar::with(grammar::array(row), serde_json::json!({"minItems":1}))
        })
    });

enum Replacement {
    Added(PendingAddedLayer),
    Points(extras::Supply<PointLayer>),
    Bars(extras::Supply<BarPointLayer>),
}

#[derive(Default)]
pub(crate) struct Changes {
    inputs: super::channels::LayerInputs,
    layers: Vec<(LayerSlot, Replacement)>,
    branches: Vec<Branch<PendingElement>>,
    links: path_text::Links,
}

impl Changes {
    pub(in crate::builder::recipe) fn read(
        fields: &dyn TableLike,
        parent: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let mut changes = Self::default();
        let mut targets = HashSet::new();
        if let Some(list) = fields.get("replacements") {
            for (i, row) in array_items(list)?.enumerate() {
                let path = format!("{parent}.replacements[{i}]");
                let fields = table(
                    row,
                    &["target", "layer", "point_layers", "bar_point_layers"],
                )?;
                let target = field(fields, "target", None)?;
                if fields.len() != 2 || !targets.insert(target) {
                    return Err(invalid(format!(
                        "{path}: expected one replacement per target"
                    )));
                }
                let layer = if let Some(item) = fields.get("layer") {
                    Replacement::Added(decode_added_layer(
                        &mut changes.links,
                        item,
                        super::LayerSite::Attached,
                        &format!("{path}.layer"),
                        fallback,
                        inputs,
                    )?)
                } else {
                    let name = if fields.contains_key("point_layers") {
                        "point_layers"
                    } else {
                        "bar_point_layers"
                    };
                    let mut items = array_items(
                        fields
                            .get(name)
                            .ok_or_else(|| invalid("missing replacement"))?,
                    )?;
                    if items.len() != 1 {
                        return Err(invalid(format!("{path}: expected one point layer")));
                    }
                    let item = items.next().expect("one item");
                    let path = format!("{path}.{name}[0]");
                    if name == "point_layers" {
                        Replacement::Points(extras::read_point_layer(
                            item,
                            &path,
                            fallback,
                            &mut inputs.bindings,
                        )?)
                    } else {
                        Replacement::Bars(extras::read_bar_point_layer(
                            item,
                            &path,
                            fallback,
                            &mut inputs.bindings,
                        )?)
                    }
                };
                changes.layers.push((target, layer));
            }
            if changes.layers.is_empty() {
                return Err(invalid("empty replacements"));
            }
        }
        if let Some(item) = fields.get("layer_channels") {
            changes.inputs = super::channels::read_layers(item, parent, fallback, inputs)?;
            if changes
                .inputs
                .keys()
                .any(|s| targets.contains(&LayerSlot::Added(*s)))
            {
                return Err(invalid("replacement already owns layer channels"));
            }
        }
        if let Some(list) = fields.get("siblings") {
            let mut seen = HashSet::new();
            for (i, row) in array_items(list)?.enumerate() {
                let fields = table(row, &["layer", "path", "children"])?;
                let slot = field(fields, "layer", None)?;
                let path: Vec<usize> = field(fields, "path", None)?;
                let owner = format!("{parent}.siblings[{i}]");
                if targets.contains(&LayerSlot::Added(slot)) || !seen.insert((slot, path.clone())) {
                    return Err(invalid(format!(
                        "{owner}: overlapping sibling declarations"
                    )));
                }
                let mut children = Vec::new();
                for (j, child) in array_items(
                    fields
                        .get("children")
                        .ok_or_else(|| invalid("missing children"))?,
                )?
                .enumerate()
                {
                    children.push(if child.is_integer() {
                        Child::Original(usize::decode(child, None)?)
                    } else {
                        Child::Replacement(Box::new(read_element(
                            child,
                            &format!("{owner}.children[{j}]"),
                            fallback,
                            inputs,
                            // Validate the receiving layer once its projected bindings exist.
                            &mut ElementOwner::Layer {
                                producer: None,
                                has_xy: true,
                                grouped: false,
                                links: &mut changes.links,
                            },
                        )?))
                    });
                }
                changes.branches.push(Branch {
                    slot,
                    path,
                    children,
                });
            }
            if changes.branches.is_empty() {
                return Err(invalid("empty siblings"));
            }
        }
        Ok(changes)
    }

    fn build(self, r: &mut Resolver<'_>) -> Result<(Plan, path_text::Links)> {
        let mut plan = Plan::default();
        for (target, layer) in self.layers {
            let (slot, layer) = match (layer, target) {
                (Replacement::Added(pending), _) => {
                    let entry = pending.build(r)?;
                    (entry.slot, Layer::Added(entry))
                }
                (Replacement::Points(build), LayerSlot::Added(s)) => (s, Layer::Points(build(r)?)),
                (Replacement::Bars(build), LayerSlot::Added(s)) => (s, Layer::Bars(build(r)?)),
                _ => return Err(invalid("expected added slot for point layer")),
            };
            if plan.layers.insert(slot, (target, layer)).is_some() {
                return Err(invalid("duplicate replacement slot"));
            }
        }
        for (slot, inputs) in self.inputs {
            plan.inputs.insert(
                slot,
                inputs
                    .into_iter()
                    .map(|build| build(r))
                    .collect::<Result<_>>()?,
            );
        }
        for branch in self.branches {
            let mut children = Vec::new();
            for child in branch.children {
                children.push(match child {
                    Child::Original(i) => Child::Original(i),
                    Child::Replacement(element) => Child::Replacement(Box::new(element.build(r)?)),
                });
            }
            plan.branches.push(Branch {
                slot: branch.slot,
                path: branch.path,
                children,
            });
        }
        Ok((plan, self.links))
    }

    pub(in crate::builder::recipe) fn install(
        self,
        plot: &mut PlotDescription,
        edits: &mut MountEdits,
        r: &mut Resolver<'_>,
    ) -> Result<()> {
        let (plan, links) = self.build(r)?;
        plan.remember(plot, edits)?;
        install(plot, plan, links)
    }

    pub(crate) fn install_at(
        self,
        host: &mut PlotDescription,
        panel: &PanelPath,
        r: &mut Resolver<'_>,
        record: impl FnOnce(&PlotDescription, MountEdit<'_>) -> Result<()>,
    ) -> Result<()> {
        let (plan, links) = self.build(r)?;
        if plan.is_empty() {
            return Ok(());
        }
        let change = MountEdit::Structure(&plan);
        let child = host.inset_child_mut(panel, change)?;
        record(child, change)?;
        install(child, plan, links)
    }
}

pub(in crate::builder) fn rebind(
    previous: &PlotDescription,
    child: &mut PlotDescription,
    plan: Plan,
) -> Result<()> {
    if plan.is_empty() {
        return Ok(());
    }
    plan.install(child, true)?;
    let live = child.clone();
    for layer in child
        .added_layers_mut()
        .iter_mut()
        .filter_map(super::AddedLayerEntry::as_authored_mut)
    {
        super::ops::path_text::visit_labels_mut(&mut layer.elements, &mut |guide, _| {
            if let crate::elements::PathTextCarrier::Element(reference) = &mut guide.carrier {
                if super::PortableSelector::carrier(&live, reference).is_err() {
                    *reference = super::PortableSelector::carrier(previous, reference)?
                        .resolve_carrier(&live)?;
                }
            }
            Ok(())
        })?;
        super::ops::path_text::bind_layer(&live, layer)?;
    }
    super::validate_rebuilt_added_layers(child)
}

fn install(child: &mut PlotDescription, plan: Plan, links: path_text::Links) -> Result<()> {
    if plan.is_empty() {
        return Ok(());
    }
    plan.install(child, false)?;
    path_text::install(child, links)?;
    super::validate_rebuilt_added_layers(child)
}

pub(in crate::builder::recipe) fn capture(
    plot: &PlotDescription,
    edits: &MountEdits,
    parent: &str,
    ctx: &mut Capture,
    fields: &mut InlineTable,
) -> Result<()> {
    let plan = Plan::from_live(plot, edits, |_| true)?;
    super::channels::capture_layers(plan.inputs, parent, ctx, fields)?;
    let mut layers = Array::new();
    for (slot, (target, layer)) in plan.layers {
        let path = format!("{parent}.replacements[{}]", layers.len());
        let mut row = InlineTable::new();
        row.insert("target", target.encode());
        match layer {
            Layer::Added(entry) => {
                row.insert(
                    "layer",
                    encode_added_layer(None, plot, &entry, slot, ctx, &format!("{path}.layer"))?,
                );
            }
            Layer::Points(layer) => {
                let value = extras::capture_point_layer(
                    &layer,
                    ctx,
                    None,
                    &format!("{path}.point_layers[0]"),
                )?;
                let mut list = Array::new();
                list.push(value);
                row.insert("point_layers", list.into());
            }
            Layer::Bars(layer) => {
                let value = extras::capture_bar_point_layer(
                    &layer,
                    ctx,
                    &format!("{path}.bar_point_layers[0]"),
                )?;
                let mut list = Array::new();
                list.push(value);
                row.insert("bar_point_layers", list.into());
            }
        }
        layers.push(row);
    }
    if !layers.is_empty() {
        fields.insert("replacements", layers.into());
    }
    let mut branches = Array::new();
    for branch in plan.branches {
        let mut row = InlineTable::new();
        row.insert("layer", branch.slot.encode());
        row.insert("path", branch.path.encode());
        let mut children = Array::new();
        for child in branch.children {
            let path = format!(
                "{parent}.siblings[{}].children[{}]",
                branches.len(),
                children.len()
            );
            children.push(match child {
                Child::Original(i) => i.encode(),
                Child::Replacement(el) => {
                    capture_element(&el, Some(plot), Some(ctx), None, &path, false)?
                }
            });
        }
        row.insert("children", children.into());
        branches.push(row);
    }
    if !branches.is_empty() {
        fields.insert("siblings", branches.into());
    }
    Ok(())
}
