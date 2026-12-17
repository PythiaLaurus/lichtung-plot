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
    fn component_source_mut(&mut self, order: usize) -> Result<&mut ElementPanelSource> {
        match self.component_order[order] {
            ComponentOrder::Element(index) => {
                Some(Arc::make_mut(&mut self.element_components[index].source))
            }
            ComponentOrder::Placement(index) => self.floating_components[index].local_source_mut(),
            _ => None,
        }
        .ok_or_else(|| Error::Data("expected a local Element component on this Plot".into()))
    }

    // Both dense vectors follow their corresponding entries in the mixed
    // view. Every placement advances the float ordinal, even a bare legend.
    fn reindex_components(&mut self) -> Result<()> {
        let (mut rails, mut floats) = (0, 0);
        for (order, entry) in self.component_order.iter_mut().enumerate() {
            crate::operation::check()?;
            let root = match entry {
                ComponentOrder::Element(index) => {
                    *index = rails;
                    rails += 1;
                    self.element_components[*index].declaration()
                }
                ComponentOrder::Placement(index) => {
                    *index = floats;
                    floats += 1;
                    let Some(source) = self.floating_components[*index].local_source() else {
                        continue;
                    };
                    source.root()
                }
                _ => continue,
            };
            *self
                .element_component_orders
                .get_mut(&root.id)
                .expect("installed component") = order;
        }
        debug_assert_eq!(rails, self.element_components.len());
        debug_assert_eq!(floats, self.floating_components.len());
        Ok(())
    }

    fn remove_components(&mut self, removed: &HashSet<usize>) -> Result<()> {
        self.element_component_orders
            .retain(|_, order| !removed.contains(order));
        self.element_components.retain(|rail| {
            self.element_component_orders
                .contains_key(&rail.declaration().id)
        });
        self.floating_components.retain(|float| {
            float.local_source().is_none_or(|source| {
                self.element_component_orders
                    .contains_key(&source.root().id)
            })
        });
        let mut order = 0;
        self.component_order.retain(|_| {
            let keep = !removed.contains(&order);
            order += 1;
            keep
        });
        self.reindex_components()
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
                    .map_err(|e| Error::Render(format!("Plot component removal: {e}").into()))?;
                removed.insert(order);
            } else {
                let source = desc.payload_mut().component_source_mut(order)?;
                super::remove(&mut source.layer.elements[0], &mut targets)?;
                source.index = LocalIndex::default();
            }
        }
        if !removed.is_empty() {
            desc.payload_mut().remove_components(&removed)?;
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
    let rail = matches!(
        payload.component_order[tree.order],
        ComponentOrder::Element(_)
    );
    let source = payload.component_source_mut(tree.order)?;
    source.replace(&target, replacement)?;
    let element = ops::descendant_mut(&mut source.layer.elements[0], &target.path)
        .expect("replaced declaration");
    if rail {
        crate::canvas::element_panel::validate_rail_kinds(element)?;
    }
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

    tree.declaration(&refs[0])?;
    // Rail storage is already dense. For floats, leave every non-Element
    // placement in its physical paint slot and swap whole placements.
    let first = desc.payload.component_order[tree.order];
    let mut slots = Vec::new();
    if matches!(first, ComponentOrder::Placement(_)) {
        for (i, float) in desc.floating_components_spec().iter().enumerate() {
            crate::operation::check()?;
            if float.local_source().is_some() {
                crate::layout::fit::reserve_growth(&mut slots, 1, "floating Element slots")?;
                slots.push(i);
            }
        }
    }
    let rank = |entry| match (first, entry) {
        (ComponentOrder::Element(_), ComponentOrder::Element(i)) => Ok(i),
        (ComponentOrder::Placement(_), ComponentOrder::Placement(i)) => {
            Ok(slots.binary_search(&i).expect("installed local float"))
        }
        _ => Err(Error::Data(
            "Element rails and floating placements have separate sibling orders".into(),
        )),
    };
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
        rank(desc.payload.component_order[sibling.order])
    };
    let siblings = Siblings::new(rank(first)?, &refs[1..], order, sibling)?;
    let payload = desc.payload_mut();
    let moved = match first {
        ComponentOrder::Element(_) => siblings.apply(&mut payload.element_components),
        ComponentOrder::Placement(_) => siblings.apply_at(&mut payload.floating_components, &slots),
        _ => unreachable!("resolved Element component"),
    };
    if moved {
        payload.reindex_components()?;
    }
    Ok(())
}
