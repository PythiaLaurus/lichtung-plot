//! Mutations on one resolved Plot occurrence. Component order is an address
//! only inside this batch: resolve births before touching the staged payload.
use super::{structure::Siblings, LocalIndex, LocalTree, Target};
use crate::builder::description::{ComponentOrder, SharedPayload};
use crate::builder::PlotDescription;
use crate::canvas::element_panel::ElementPanelSource;
use crate::elements::ops::path_text::Scope;
use crate::elements::{ops, ElementEdit, ElementRef, ElementSnapshot, LayerOrder};
use crate::{Error, Result};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

impl SharedPayload {
    fn component_source_mut(&mut self, order: usize) -> Result<&mut ElementPanelSource> {
        match self.component_order[order] {
            ComponentOrder::Element(index) => {
                let rail = &mut self.element_components[index];
                rail.origin = None;
                Some(Arc::make_mut(&mut rail.source))
            }
            ComponentOrder::Placement(index) => {
                self.floating_components[index].placement.local_source_mut()
            }
            _ => None,
        }
        .ok_or_else(|| Error::Data("expected a local Element component on this Plot".into()))
    }

    fn placement_mut(&mut self, order: usize) -> Result<&mut crate::composition::Placement> {
        let Some(&ComponentOrder::Placement(index)) = self.component_order.get(order) else {
            return Err(Error::Data("expected a floating Plot component".into()));
        };
        Ok(&mut self.floating_components[index].placement)
    }

    // Both dense vectors follow their corresponding entries in the mixed
    // view. Every placement advances the float ordinal, even a bare legend.
    fn reindex_components(&mut self) -> Result<()> {
        let (mut rails, mut floats) = (0, 0);
        for (order, entry) in self.component_order.iter_mut().enumerate() {
            crate::operation::check()?;
            let birth = match entry {
                ComponentOrder::Element(index) => {
                    *index = rails;
                    rails += 1;
                    &self.element_components[*index].declaration().id
                }
                ComponentOrder::Placement(index) => {
                    *index = floats;
                    floats += 1;
                    let Some(id) = self.floating_components[*index].placement.component_birth()
                    else {
                        continue;
                    };
                    id
                }
                _ => continue,
            };
            *self
                .element_component_orders
                .get_mut(birth)
                .ok_or_else(|| Error::Data("missing installed component".into()))? = order;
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
            float
                .placement
                .component_birth()
                .is_none_or(|id| self.element_component_orders.contains_key(id))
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
pub(crate) struct Batch {
    local: BTreeMap<usize, Vec<Target>>,
    scientific: BTreeMap<usize, Vec<ElementRef>>,
}

impl Batch {
    /// Resolve each component once in the outer transaction. Scientific
    /// batches then use the ordinary single-host checks, including overlap
    /// between a Layer, its children and their original row selections.
    pub(crate) fn collect(
        &mut self,
        desc: &PlotDescription,
        scope: Scope<'_>,
        reference: &ElementRef,
        edits: Option<&[ElementEdit]>,
    ) -> Result<bool> {
        let Some(id) = reference.component_root() else {
            return Ok(false);
        };
        if desc.component_birth().is_some() {
            return Ok(false);
        }
        if let Some((order, _)) = desc.scientific_component(id) {
            if reference.is_occurrence_restricted() {
                return Err(Error::Data(
                    "use .declaration() to modify a floating component".into(),
                ));
            }
            let targets = self.scientific.entry(order).or_default();
            crate::layout::fit::reserve_growth(targets, 1, "scientific Plot component targets")?;
            targets.push(reference.clone());
            return Ok(true);
        }
        let Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        } = scope;
        let tree =
            LocalTree::component(desc, root, ancestors, placement, declaring_panel, reference)?
                .ok_or_else(|| ops::stale_ref_error(reference))?;
        let target = match edits {
            Some(edits) => tree.target(reference, edits)?,
            None => tree.declaration(reference)?,
        };
        let targets = self.local.entry(tree.order).or_default();
        crate::layout::fit::reserve_growth(targets, 1, "Plot component targets")?;
        targets.push(target);
        Ok(true)
    }

    pub(crate) fn edit(
        self,
        desc: &mut PlotDescription,
        scope: Scope<'_>,
        edits: &[ElementEdit],
    ) -> Result<()> {
        let Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        } = scope;
        for (order, targets) in self.scientific {
            desc.payload_mut()
                .placement_mut(order)?
                .edit_scientific(|host| {
                    ops::edit_elements(
                        host,
                        root,
                        ancestors,
                        placement,
                        declaring_panel,
                        &targets,
                        edits,
                    )
                })?;
        }
        for (order, mut targets) in self.local {
            let source = desc.payload_mut().component_source_mut(order)?;
            super::edit(&mut source.layer.elements[0], &mut targets, edits)?;
        }
        Ok(())
    }

    pub(crate) fn remove(self, desc: &mut PlotDescription, scope: Scope<'_>) -> Result<()> {
        let Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        } = scope;
        let mut removed = HashSet::new();
        removed
            .try_reserve(self.local.len() + self.scientific.len())
            .map_err(|e| Error::Render(format!("Plot component removal: {e}").into()))?;
        for (order, targets) in self.scientific {
            let float = desc.payload_mut().placement_mut(order)?;
            float.edit_scientific(|host| {
                ops::remove_elements(host, root, ancestors, placement, declaring_panel, &targets)
            })?;
            if float.empty_scientific_panel() {
                removed.insert(order);
            }
        }
        for (order, mut targets) in self.local {
            crate::operation::check()?;
            if targets.iter().any(|target| target.path.is_empty()) {
                super::edits::check_targets(&mut targets)?;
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
    let source = payload.component_source_mut(tree.order)?;
    source.replace(&target, replacement)?;
    let element = ops::descendant_mut(&mut source.layer.elements[0], &target.path)
        .expect("replaced declaration");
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

pub(crate) fn replace_scientific(
    desc: &mut PlotDescription,
    scope: Scope<'_>,
    order: usize,
    reference: &ElementRef,
    replacement: ElementSnapshot,
) -> Result<ElementRef> {
    let Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    } = scope;
    let payload = desc.payload_mut();
    let float = payload.placement_mut(order)?;
    if reference.parent_id().is_some() {
        return float.edit_scientific(|host| {
            ops::replace_element(
                host,
                root,
                ancestors,
                placement,
                declaring_panel,
                reference,
                replacement,
            )
        });
    }
    float.edit_scientific(|host| {
        ops::replace_placement_root(host, scope, reference, replacement, false)
    })?;
    let host = float
        .scientific_host()
        .ok_or_else(|| ops::stale_ref_error(reference))?;
    let (fresh, _) = ops::root_layer_refs(
        host,
        root,
        ancestors,
        placement,
        declaring_panel,
        declaring_panel,
    )
    .pop()
    .ok_or_else(|| ops::stale_ref_error(reference))?;
    payload
        .element_component_orders
        .remove(reference.instance());
    payload
        .element_component_orders
        .insert(fresh.instance().clone(), order);
    Ok(fresh)
}

pub(crate) fn move_elements(
    desc: &mut PlotDescription,
    scope: Scope<'_>,
    refs: &[ElementRef],
    order: &LayerOrder,
) -> Result<()> {
    let Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    } = scope;
    let first_ref = &refs[0];
    if first_ref.parent_id().is_some() {
        if let Some((position, _)) = first_ref
            .component_root()
            .and_then(|id| desc.scientific_component(id))
        {
            return desc
                .payload_mut()
                .placement_mut(position)?
                .edit_scientific(|host| {
                    ops::move_elements(
                        host,
                        root,
                        ancestors,
                        placement,
                        declaring_panel,
                        refs,
                        order,
                    )
                });
        }
        let tree =
            LocalTree::component(desc, root, ancestors, placement, declaring_panel, first_ref)?
                .ok_or_else(|| ops::stale_ref_error(first_ref))?;
        let movement = tree.movement(refs, order)?;
        let position = tree.order;
        let source = desc.payload_mut().component_source_mut(position)?;
        if movement.apply(&mut source.layer.elements[0]) {
            source.index = LocalIndex::default();
        }
        return Ok(());
    }

    let sibling = |reference: &ElementRef| {
        if reference.parent_id().is_some()
            || reference.component_root() != Some(reference.instance())
        {
            return Err(Error::Data("expected a sibling component root".into()));
        }
        ops::validate_move_anchor(desc, root, ancestors, placement, declaring_panel, reference)?;
        let position = desc
            .payload
            .element_component_orders
            .get(reference.instance())
            .ok_or_else(|| ops::stale_ref_error(reference))?;
        Ok(desc.payload.component_order[*position])
    };
    // Only floats with actual declaration roots participate. Other
    // placements (such as a legend) keep their original paint slots.
    let first = sibling(first_ref)?;
    let mut slots = Vec::new();
    if let ComponentOrder::Placement(first_index) = first {
        // Layout connectors paint after child panels. Ordinary floats have
        // earlier slots, and cannot move across that boundary.
        let connector = desc.floating_components_spec()[first_index]
            .placement
            .get_connector()
            .is_some();
        for (i, float) in desc.floating_components_spec().iter().enumerate() {
            crate::operation::check()?;
            if float.placement.component_birth().is_some()
                && float.placement.get_connector().is_some() == connector
            {
                crate::layout::fit::reserve_growth(&mut slots, 1, "floating declaration slots")?;
                slots.push(i);
            }
        }
    }
    let rank = |entry| match (first, entry) {
        (ComponentOrder::Element(_), ComponentOrder::Element(i)) => Ok(i),
        (ComponentOrder::Placement(_), ComponentOrder::Placement(i)) => {
            slots.binary_search(&i).map_err(|_| {
                Error::Data("connectors and ordinary floats have separate sibling orders".into())
            })
        }
        _ => Err(Error::Data(
            "Element rails and floating placements have separate sibling orders".into(),
        )),
    };
    let siblings = Siblings::new(rank(first)?, &refs[1..], order, |r| rank(sibling(r)?))?;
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
