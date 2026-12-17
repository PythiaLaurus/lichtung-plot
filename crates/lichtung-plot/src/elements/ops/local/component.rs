//! Mutations on one resolved Plot occurrence. Component order is an address
//! only inside this batch: resolve births before touching the staged payload.
use super::{structure::Siblings, LocalIndex, LocalTree, Target};
use crate::builder::description::{ComponentOrder, SharedPayload};
use crate::builder::PlotDescription;
use crate::canvas::element_panel::ElementPanelSource;
use crate::elements::{ops, ElementEdit, ElementRef, ElementSnapshot, LayerOrder};
use crate::{Error, Result};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

impl SharedPayload {
    fn rail_index(&self, order: usize) -> Result<usize> {
        match self.component_order[order] {
            ComponentOrder::Element(index) => Ok(index),
            _ => Err(Error::Data(
                "expected a local Element rail on this Plot".into(),
            )),
        }
    }

    fn component_source_mut(&mut self, order: usize) -> Result<&mut ElementPanelSource> {
        let index = self.rail_index(order)?;
        Ok(Arc::make_mut(&mut self.element_components[index].source))
    }

    // The dense rail vector stays in query order. Other component kinds keep
    // their own indices, even when earlier Element entries have disappeared.
    fn reindex_rails(&mut self) -> Result<()> {
        let mut next = 0;
        for (order, entry) in self.component_order.iter_mut().enumerate() {
            crate::operation::check()?;
            if let ComponentOrder::Element(index) = entry {
                *index = next;
                let root = self.element_components[next].declaration();
                *self
                    .element_component_orders
                    .get_mut(&root.id)
                    .expect("installed rail") = order;
                next += 1;
            } else if let ComponentOrder::Placement(index) = entry {
                if let Some(id) = self.floating_components[*index].component_birth() {
                    let position = self
                        .element_component_orders
                        .get_mut(id)
                        .ok_or_else(|| Error::Data("missing installed Plot placement".into()))?;
                    *position = order;
                }
            }
        }
        debug_assert_eq!(next, self.element_components.len());
        Ok(())
    }

    fn remove_rails(&mut self, removed: &HashSet<usize>) -> Result<()> {
        for &index in removed {
            let root = self.element_components[index].declaration();
            self.element_component_orders.remove(&root.id);
        }
        self.element_components.retain(|rail| {
            self.element_component_orders
                .contains_key(&rail.declaration().id)
        });
        self.component_order
            .retain(|entry| !matches!(entry, ComponentOrder::Element(i) if removed.contains(i)));
        self.reindex_rails()
    }
}

#[derive(Default)]
pub(crate) struct Batch(BTreeMap<usize, Vec<Target>>);

impl Batch {
    pub(crate) fn push(&mut self, order: usize, target: Target) -> Result<()> {
        let targets = self.0.entry(order).or_default();
        crate::layout::fit::reserve_growth(targets, 1, "Plot component targets")?;
        targets.push(target);
        Ok(())
    }

    pub(crate) fn edit(self, desc: &mut PlotDescription, edits: &[ElementEdit]) -> Result<()> {
        for (order, mut targets) in self.0 {
            let source = desc.payload_mut().component_source_mut(order)?;
            super::edit(&mut source.layer.elements[0], &mut targets, edits)?;
        }
        Ok(())
    }

    pub(crate) fn remove(self, desc: &mut PlotDescription) -> Result<()> {
        let mut removed = HashSet::new();
        for (order, mut targets) in self.0 {
            crate::operation::check()?;
            if targets.iter().any(|target| target.path.is_empty()) {
                super::edits::check_targets(&mut targets)?;
                removed
                    .try_reserve(1)
                    .map_err(|e| Error::Render(format!("Plot rail removal: {e}").into()))?;
                removed.insert(desc.payload.rail_index(order)?);
            } else {
                let source = desc.payload_mut().component_source_mut(order)?;
                super::remove(&mut source.layer.elements[0], &mut targets)?;
                source.index = LocalIndex::default();
            }
        }
        if !removed.is_empty() {
            desc.payload_mut().remove_rails(&removed)?;
        }
        Ok(())
    }
}

pub(crate) fn replace(
    desc: &mut PlotDescription,
    tree: &LocalTree<'_>,
    reference: &ElementRef,
    replacement: ElementSnapshot,
) -> Result<ElementRef> {
    let target = tree.declaration(reference)?;
    let payload = desc.payload_mut();
    let source = payload.component_source_mut(tree.order)?;
    source.replace(&target, replacement)?;
    let element = ops::descendant_mut(&mut source.layer.elements[0], &target.path)
        .expect("replaced declaration");
    // Only the inserted branch needs the rail-specific kind check. The
    // enclosing responsive layout was checked by the shared source edit.
    crate::canvas::element_panel::validate_rail_kinds(element)?;
    let fresh = tree
        .scope()
        .element(source.mount.clone(), reference.parent_id(), element);
    if target.path.is_empty() {
        payload.element_component_orders.remove(&tree.root.id);
        payload
            .element_component_orders
            .insert(fresh.instance().clone(), tree.order);
    }
    Ok(fresh)
}

pub(crate) fn move_elements(
    desc: &mut PlotDescription,
    tree: &LocalTree<'_>,
    refs: &[ElementRef],
    order: &LayerOrder,
) -> Result<()> {
    if refs[0].parent_id().is_some() {
        let movement = tree.movement(refs, order)?;
        let source = desc.payload_mut().component_source_mut(tree.order)?;
        if movement.apply(&mut source.layer.elements[0]) {
            source.index = LocalIndex::default();
        }
        return Ok(());
    }

    // Move whole attachments (including side and gap) among Element rail
    // positions only. No scientific slot or other component is an anchor.
    tree.declaration(&refs[0])?;
    let owner = &tree.owner;
    let sibling = |reference: &ElementRef| {
        let sibling = LocalTree::component(
            desc,
            &owner.root,
            &owner.ancestors,
            &owner.placement,
            &owner.declaring_panel,
            reference,
        )?
        .ok_or_else(|| Error::Data("expected a sibling Element component".into()))?;
        if !sibling.declaration(reference)?.path.is_empty() {
            return Err(Error::Data(
                "a component root cannot move with a group child".into(),
            ));
        }
        desc.payload.rail_index(sibling.order)
    };
    let siblings = Siblings::new(
        desc.payload.rail_index(tree.order)?,
        &refs[1..],
        order,
        sibling,
    )?;
    let payload = desc.payload_mut();
    if siblings.apply(&mut payload.element_components) {
        payload.reindex_rails()?;
    }
    Ok(())
}
