//! Retain original addresses, never old drawing values. On a fresh draw,
//! surviving siblings come from its newly bound layer at those addresses.
use super::{InstanceId, LayerSlot, MountEdits, MountProperties, PlotDescription};
use crate::{
    builder::AddedLayerEntry,
    elements::{
        model::{ElementEditValue as Value, OverrideKey},
        ops, AuthoredLayer, BarPointLayer, Element, ElementEdit, ElementEditField as Field,
        ElementKind, PointLayer,
    },
    layers::SupplementalLayer,
    recipe::codec::invalid,
    Result,
};
use std::collections::{BTreeMap, HashMap, HashSet};

// A unique Point or Line accepts an edit on behalf of the enclosing
// layer. Replacing that leaf retires its appearance, but the layer's
// vector (or the request to inherit) has a longer lifetime.
#[derive(Clone)]
pub(crate) struct Input {
    pub(crate) field: Field,
    pub(crate) delegate: Option<InstanceId>,
    producer: bool,
}

impl MountEdits {
    pub(super) fn track_input(
        &mut self,
        plot: &PlotDescription,
        slot: LayerSlot,
        key: &OverrideKey,
        edit: &ElementEdit,
    ) {
        let LayerSlot::Added(slot) = slot else {
            return;
        };
        if key.selection.is_some()
            || key.occurrence.is_some()
            || !matches!(
                edit.field,
                Field::PointColor | Field::PointSize | Field::LineWidth | Field::Stroke
            )
        {
            return;
        }
        let Some(layer) = plot
            .added_layers_spec()
            .iter()
            .find(|e| e.slot == slot)
            .and_then(AddedLayerEntry::as_authored)
        else {
            return;
        };
        let Some(el) = ops::authored_declarations(&layer.elements).find(|el| el.id == key.instance)
        else {
            return;
        };
        let field = match edit.field {
            Field::PointColor | Field::PointSize
                if ops::is_unique_authored_point_owner(layer, el) =>
            {
                edit.field
            }
            Field::LineWidth | Field::Stroke if ops::is_unique_authored_line_owner(layer, el) => {
                Field::LineWidth
            }
            _ => return,
        };
        let existed = layer_input(layer, field).is_some();
        let set = matches!(
            edit.value,
            Value::SizeMapped(..) | Value::WidthMapped(..) | Value::ColorChannel(_)
        );
        if !set && !existed {
            return;
        }
        self.track(slot, field, Some(key.instance.clone()), existed, set);
    }

    fn track(
        &mut self,
        slot: usize,
        field: Field,
        delegate: Option<InstanceId>,
        existed: bool,
        set: bool,
    ) {
        let inputs = self.inputs.entry(slot).or_default();
        let producer = inputs
            .iter()
            .find(|i| i.field == field)
            .map_or(existed, |i| i.producer);
        inputs.retain(|i| i.field != field);
        if producer || set {
            inputs.push(Input {
                field,
                delegate,
                producer,
            });
        }
    }
}

fn layer_input(layer: &AuthoredLayer, field: Field) -> Option<ElementEdit> {
    match field {
        Field::PointColor => Some(ElementEdit::point_color(layer.point_color.clone()?)),
        Field::PointSize => {
            let (values, scale) = layer.point_size.clone()?;
            Some(ElementEdit::point_size_mapped(values, scale))
        }
        Field::LineWidth => {
            let (values, scale) = layer.line_width.clone()?;
            Some(ElementEdit::line_width_mapped(values, scale))
        }
        _ => None,
    }
}

fn delegated(layer: &AuthoredLayer, input: &Input) -> bool {
    input.delegate.as_ref().is_some_and(|id| {
        ops::authored_declarations(&layer.elements).any(|el| {
            &el.id == id
                && match input.field {
                    Field::PointColor | Field::PointSize => {
                        ops::is_unique_authored_point_owner(layer, el)
                    }
                    _ => ops::is_unique_authored_line_owner(layer, el),
                }
        })
    })
}

fn bind_inputs(layer: &mut AuthoredLayer, inputs: Vec<ElementEdit>) -> Result<()> {
    for edit in inputs {
        match (edit.field, edit.value) {
            (Field::PointSize, Value::SizeMapped(v, s)) => layer.point_size = Some((v, s)),
            (Field::LineWidth, Value::WidthMapped(v, s)) => layer.line_width = Some((v, s)),
            (Field::PointColor, Value::ColorChannel(c)) => layer.point_color = Some(c),
            (Field::PointSize, Value::Clear) => layer.point_size = None,
            (Field::LineWidth, Value::Clear) => layer.line_width = None,
            (Field::PointColor, Value::Clear) => layer.point_color = None,
            _ => return Err(invalid("invalid authored layer channel")),
        }
    }
    layer.validate_alignment()
}

#[derive(Clone)]
pub(crate) enum Origin {
    Replacement(LayerSlot),
    Tree(HashMap<InstanceId, Position>),
}

#[derive(Clone, Copy)]
pub(crate) struct Position {
    index: usize,
    count: usize,
}

impl Origin {
    pub(super) fn rebound(
        &self,
        slot: usize,
        mut birth: impl FnMut(&InstanceId) -> Option<InstanceId>,
    ) -> Self {
        match self {
            Self::Replacement(_) => Self::Replacement(LayerSlot::Added(slot)),
            Self::Tree(tree) => Self::Tree(
                tree.iter()
                    .filter_map(|(id, pos)| Some((birth(id)?, *pos)))
                    .collect(),
            ),
        }
    }
}

fn authored(plot: &PlotDescription, slot: usize) -> Result<&AuthoredLayer> {
    plot.added_layers_spec()
        .iter()
        .find(|e| e.slot == slot)
        .and_then(AddedLayerEntry::as_authored)
        .ok_or_else(|| invalid(format!("expected authored layer at slot {slot}")))
}

impl MountEdits {
    pub(super) fn remember_children(&mut self, plot: &PlotDescription, slot: usize) -> Result<()> {
        if self.structure.contains_key(&slot) {
            return Ok(());
        }
        let layer = authored(plot, slot)?;
        let mut tree = HashMap::new();
        tree.insert(
            layer.id.clone(),
            Position {
                index: 0,
                count: layer.elements.len(),
            },
        );
        let mut pending = vec![layer.elements.as_slice()];
        while let Some(children) = pending.pop() {
            for (index, el) in children.iter().enumerate() {
                crate::operation::check()?;
                let count = if let ElementKind::Group { children } = &el.kind {
                    pending.push(children);
                    children.len()
                } else {
                    0
                };
                tree.insert(el.id.clone(), Position { index, count });
            }
        }
        self.structure.insert(slot, Origin::Tree(tree));
        Ok(())
    }

    pub(super) fn remember_layer(&mut self, target: LayerSlot, slot: usize) {
        let original = match self.structure.get(&slot) {
            Some(Origin::Replacement(origin)) => *origin,
            _ => target,
        };
        self.inputs.remove(&slot);
        self.structure.insert(slot, Origin::Replacement(original));
        self.properties.retain(|_, state| state.slot != target);
    }

    // A replacement supplies its own native fields. Only its sparse records
    // belong outside that declaration. Prune retired descendants, including
    // delegated member records retired by the native structural operation.
    pub(crate) fn current<'a>(&'a self, plot: &PlotDescription) -> std::borrow::Cow<'a, Self> {
        if self.structure.is_empty()
            && self
                .properties
                .iter()
                .all(|(key, state)| state.current_row(plot, key))
        {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut current = self.clone();
        let mut live = HashMap::new();
        for (&slot, origin) in &self.structure {
            if let Some(entry) = plot.added_layers_spec().iter().find(|e| e.slot == slot) {
                if let Some(layer) = entry.as_authored() {
                    live.insert(layer.id.clone(), slot);
                    for input in self
                        .inputs
                        .get(&slot)
                        .into_iter()
                        .flatten()
                        .filter(|i| !delegated(layer, i))
                    {
                        if let Some(id) = &input.delegate {
                            let key = OverrideKey {
                                instance: id.clone(),
                                selection: None,
                                occurrence: None,
                            };
                            if let Some(state) = current.properties.get_mut(&key) {
                                state.values.apply(&ElementEdit::clear(input.field));
                                state.producer.retain(|f| *f != input.field);
                            }
                        }
                    }
                    for el in ops::authored_declarations(&layer.elements) {
                        live.insert(el.id.clone(), slot);
                    }
                }
            } else if let Some(i) = plot
                .payload
                .point_layer_slots
                .iter()
                .position(|&s| s == slot)
            {
                live.insert(plot.payload.point_layers[i].identity.clone(), slot);
            } else if let Some(i) = plot
                .payload
                .bar_point_layer_slots
                .iter()
                .position(|&s| s == slot)
            {
                live.insert(plot.payload.bar_point_layers[i].identity.clone(), slot);
            }
            if matches!(origin, Origin::Replacement(_)) {
                current
                    .properties
                    .retain(|_, state| state.slot != LayerSlot::Added(slot));
            }
        }
        current.properties.retain(|key, state| {
            if !state.current_row(plot, key) {
                return false;
            }
            let LayerSlot::Added(slot) = state.slot else {
                return true;
            };
            !self.structure.contains_key(&slot)
                || (live.contains_key(&key.instance)
                    && (key.selection.is_none()
                        || plot.payload.element_overrides.contains_key(key)
                        || !state.producer.is_empty()))
        });
        for (key, values) in &plot.payload.element_overrides {
            let Some(&slot) = live.get(&key.instance) else {
                continue;
            };
            if matches!(&self.structure[&slot],Origin::Tree(tree) if tree.contains_key(&key.instance))
            {
                continue;
            }
            current
                .properties
                .entry(key.clone())
                .or_insert_with(|| MountProperties {
                    slot: LayerSlot::Added(slot),
                    values: values.clone(),
                    producer: Vec::new(),
                    row_revision: None,
                });
        }
        std::borrow::Cow::Owned(current)
    }
}

pub(crate) enum Layer {
    Added(AddedLayerEntry),
    Points(PointLayer),
    Bars(BarPointLayer),
}

pub(crate) enum Child<T> {
    Original(usize),
    Replacement(Box<T>),
}

pub(crate) struct Branch<T> {
    pub(crate) slot: usize,
    pub(crate) path: Vec<usize>,
    pub(crate) children: Vec<Child<T>>,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) inputs: BTreeMap<usize, Vec<ElementEdit>>,
    pub(crate) layers: BTreeMap<usize, (LayerSlot, Layer)>,
    pub(crate) branches: Vec<Branch<Element>>,
}

impl Plan {
    pub(crate) fn from_live(
        plot: &PlotDescription,
        edits: &MountEdits,
        include: impl Fn(usize) -> bool,
    ) -> Result<Self> {
        let mut plan = Self::default();
        for (&slot, origin) in &edits.structure {
            if !include(slot) {
                continue;
            }
            match origin {
                Origin::Replacement(target) => {
                    let layer = if let Some(entry) =
                        plot.added_layers_spec().iter().find(|e| e.slot == slot)
                    {
                        Layer::Added(entry.clone())
                    } else if let Some(i) = plot
                        .payload
                        .point_layer_slots
                        .iter()
                        .position(|&s| s == slot)
                    {
                        Layer::Points(plot.payload.point_layers[i].clone())
                    } else if let Some(i) = plot
                        .payload
                        .bar_point_layer_slots
                        .iter()
                        .position(|&s| s == slot)
                    {
                        Layer::Bars(plot.payload.bar_point_layers[i].clone())
                    } else {
                        return Err(invalid("missing mounted replacement"));
                    };
                    plan.layers.insert(slot, (*target, layer));
                }
                Origin::Tree(tree) => {
                    let layer = authored(plot, slot)?;
                    plan.visit(slot, tree, &layer.id, &layer.elements, &mut Vec::new())?;
                    for input in edits
                        .inputs
                        .get(&slot)
                        .into_iter()
                        .flatten()
                        .filter(|i| !delegated(layer, i))
                    {
                        plan.inputs.entry(slot).or_default().push(
                            layer_input(layer, input.field)
                                .unwrap_or_else(|| ElementEdit::clear(input.field)),
                        );
                    }
                }
            }
        }
        Ok(plan)
    }

    fn visit(
        &mut self,
        slot: usize,
        tree: &HashMap<InstanceId, Position>,
        parent: &InstanceId,
        children: &[Element],
        path: &mut Vec<usize>,
    ) -> Result<()> {
        crate::operation::check()?;
        let mut changed = tree[parent].count != children.len();
        let mut order = Vec::new();
        for (i, el) in children.iter().enumerate() {
            if let Some(pos) = tree.get(&el.id) {
                changed |= pos.index != i;
                order.push(Child::Original(pos.index));
                if let ElementKind::Group { children } = &el.kind {
                    path.push(pos.index);
                    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, || {
                        self.visit(slot, tree, &el.id, children, path)
                    })?;
                    path.pop();
                }
            } else {
                changed = true;
                order.push(Child::Replacement(Box::new(el.clone())));
            }
        }
        if changed {
            self.branches.push(Branch {
                slot,
                path: path.clone(),
                children: order,
            });
        }
        Ok(())
    }

    pub(crate) fn remember(&self, plot: &PlotDescription, edits: &mut MountEdits) -> Result<()> {
        for (&slot, (target, _)) in &self.layers {
            edits.remember_layer(*target, slot);
        }
        for (&slot, inputs) in &self.inputs {
            edits.remember_children(plot, slot)?;
            let layer = authored(plot, slot)?;
            for edit in inputs {
                edits.track(
                    slot,
                    edit.field,
                    None,
                    layer_input(layer, edit.field).is_some(),
                    !matches!(edit.value, Value::Clear),
                );
            }
        }
        for branch in &self.branches {
            edits.remember_children(plot, branch.slot)?;
        }
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.layers.is_empty() && self.branches.is_empty() && self.inputs.is_empty()
    }

    pub(crate) fn install(mut self, plot: &mut PlotDescription, fresh: bool) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let before = plot.clone();
        let mut dead = HashSet::new();
        for (slot, (target, layer)) in self.layers {
            replace(plot, slot, target, layer, fresh, &mut dead)?;
        }
        // Original paths refer to the unmodified parent. Install descendants
        // before their ancestors regardless of document order.
        self.branches
            .sort_by_key(|branch| std::cmp::Reverse(branch.path.len()));
        for branch in self.branches {
            let layer = plot
                .added_layers_mut()
                .iter_mut()
                .find(|e| e.slot == branch.slot)
                .and_then(AddedLayerEntry::as_authored_mut)
                .ok_or_else(|| invalid("missing authored layer"))?;
            let mut siblings = &mut layer.elements;
            for i in &branch.path {
                let Some(ElementKind::Group { children }) =
                    siblings.get_mut(*i).map(|el| &mut el.kind)
                else {
                    return Err(invalid("unknown original group path"));
                };
                siblings = children;
            }
            if branch.children.len() > siblings.len()
                || (branch.path.is_empty() && branch.children.is_empty())
            {
                return Err(invalid("invalid mounted sibling count"));
            }
            let mut original: Vec<_> = siblings.drain(..).map(Some).collect();
            for child in branch.children {
                siblings.push(match child {
                    Child::Original(i) => original
                        .get_mut(i)
                        .and_then(Option::take)
                        .ok_or_else(|| invalid("unknown or duplicate original sibling"))?,
                    Child::Replacement(el) => {
                        if fresh {
                            el.with_fresh_identity()
                        } else {
                            *el
                        }
                    }
                });
            }
            for el in original.into_iter().flatten() {
                dead.extend(
                    ops::authored_declarations(std::slice::from_ref(&el)).map(|el| el.id.clone()),
                );
            }
        }
        for (slot, inputs) in self.inputs {
            let layer = plot
                .added_layers_mut()
                .iter_mut()
                .find(|e| e.slot == slot)
                .and_then(AddedLayerEntry::as_authored_mut)
                .ok_or_else(|| invalid("missing layer_channels owner"))?;
            bind_inputs(layer, inputs)?;
        }
        ops::finish_structure(
            &before,
            plot,
            ops::path_text::Scope {
                root: &before.identity,
                ancestors: &crate::elements::AncestorChain::EMPTY,
                placement: &before.identity,
                declaring_panel: &crate::layout::PanelPath::root(),
            },
            &dead,
        )
    }
}

fn replace(
    plot: &mut PlotDescription,
    slot: usize,
    target: LayerSlot,
    layer: Layer,
    fresh: bool,
    dead: &mut HashSet<InstanceId>,
) -> Result<()> {
    if !plot.layer_draw_order_spec().contains(&target) {
        return Err(invalid("missing replacement target"));
    }
    match &layer {
        Layer::Points(points) => points.check_route(plot)?,
        Layer::Bars(points) => points.check_route(plot)?,
        Layer::Added(_) => {}
    }
    let root = plot.identity.clone();
    let p = plot.payload_mut();
    if target == LayerSlot::Primary {
        if !p.drawing_editable
            || !p.primary_present
            || p.layer_draw_order.contains(&LayerSlot::Added(slot))
        {
            return Err(invalid("invalid primary replacement on mounted drawing"));
        }
        dead.insert(root);
        dead.extend(p.primary_child_ids.all_ids());
        p.primary_present = false;
        p.next_added_slot = p.next_added_slot.max(
            slot.checked_add(1)
                .ok_or_else(|| invalid("replacement slot overflow"))?,
        );
        for s in &mut p.layer_draw_order {
            if *s == target {
                *s = LayerSlot::Added(slot);
            }
        }
    } else if target != LayerSlot::Added(slot) {
        return Err(invalid("replacement must preserve original slot"));
    } else if let Some(i) = p.point_layer_slots.iter().position(|&s| s == slot) {
        dead.insert(p.point_layers[i].identity.clone());
        if let Layer::Points(mut points) = layer {
            if fresh {
                points.identity = InstanceId::new();
            }
            p.point_layers[i] = points;
            return Ok(());
        }
        p.point_layers.remove(i);
        p.point_layer_slots.remove(i);
    } else if let Some(i) = p.bar_point_layer_slots.iter().position(|&s| s == slot) {
        let Layer::Bars(mut points) = layer else {
            return Err(invalid("expected a bar point replacement"));
        };
        dead.insert(p.bar_point_layers[i].identity.clone());
        if fresh {
            points.identity = InstanceId::new();
        }
        p.bar_point_layers[i] = points;
        return Ok(());
    } else {
        let entry = p
            .added_layers
            .iter_mut()
            .find(|e| e.slot == slot)
            .ok_or_else(|| invalid("unknown added slot"))?;
        ops::collect_added_content_subtree_ids(&entry.content, dead);
        let Layer::Added(mut new) = layer else {
            return Err(invalid("expected added layer replacement"));
        };
        if fresh {
            new.content.refresh_identity();
        }
        *entry = new;
        return Ok(());
    }
    let Layer::Added(mut new) = layer else {
        return Err(invalid("expected added layer replacement"));
    };
    if fresh {
        new.content.refresh_identity();
    }
    p.added_layers.push(new);
    Ok(())
}
