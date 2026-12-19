//! Reacquire a producer without treating a reused child slot as a declaration.
use super::{LayerSlot, MountEdits, MountedOverlay, MountedPanel, PlotDescription};
use crate::{
    elements::{overlay::OverlayBatch, LayerOrder, Overlay},
    Error, Result,
};
use std::collections::{HashMap, HashSet};

impl MountEdits {
    pub(crate) fn retain_slots(&mut self, keep: impl Fn(LayerSlot) -> bool) {
        self.properties.retain(|_, record| keep(record.slot));
        self.inputs.retain(|&slot, _| keep(LayerSlot::Added(slot)));
        self.structure
            .retain(|&slot, _| keep(LayerSlot::Added(slot)));
        self.removed.retain(|&slot| keep(slot));
        self.unsupported.retain(|(slot, _)| slot.is_some_and(&keep));
    }

    // Only an unchanged projected recipe supplies stable draw declarations.
    // Its observations and membership are resolved anew, never copied.
    pub(crate) fn rebind_declarations(
        &self,
        previous: &PlotDescription,
        child: &mut PlotDescription,
        edits: &mut MountEdits,
        include: impl Fn(usize) -> bool,
    ) -> Result<()> {
        let mut plot = crate::Plot::<crate::kind::Any>::from_recipe_description(child.clone());
        if !self.removed.is_empty() {
            let refs = crate::data::source::collect_source(
                self.removed.iter().map(|s| plot.element_ref(*s)),
            )?;
            plot = plot.remove_elements(refs)?;
            edits.removed.clone_from(&self.removed);
        }
        let plan = super::structure::Plan::from_live(previous, self, &include)?;
        plan.remember(plot.description(), edits)?;
        crate::builder::recipe::overrides::structure::rebind(
            previous,
            &mut plot.description,
            plan,
        )?;
        let current = self.current(previous);
        // Compare membership only after restoring the observation channels.
        let properties = &current.properties;
        let declarations = properties.iter().filter(|(key, _)| key.selection.is_none());
        let members = properties.iter().filter(|(key, _)| key.selection.is_some());
        for (key, record) in declarations.chain(members) {
            let slot = &record.slot;
            if key.occurrence.is_some()
                || record.is_empty()
                || self.unsupported.iter().any(|(s, _)| *s == Some(*slot))
                || matches!(slot, LayerSlot::Added(s) if !include(*s))
            {
                continue;
            }
            crate::operation::check()?;
            let Some((target, actions)) = crate::builder::recipe::overrides::rebind_declaration(
                previous, key, &plot, *slot, record,
            )?
            else {
                continue;
            };
            edits.record(
                plot.description(),
                &[],
                super::MountEdit::Properties(std::slice::from_ref(&target), &actions),
            )?;
            crate::elements::ops::restore_properties(&mut plot.description, &target, &actions)?;
        }
        *child = plot.into_description();
        Ok(())
    }
}

impl<D> MountedPanel<D> {
    pub(super) fn reattach_overlays(
        &self,
        child: &mut PlotDescription,
        edits: &mut MountEdits,
        same_recipe: bool,
    ) -> Result<Vec<MountedOverlay>> {
        let mut retained = Vec::new();
        let mut rebound = HashMap::new();
        let mut restore_order = self.edits.reordered;
        let active: HashMap<_, _> = self
            .child
            .added_layers_spec()
            .iter()
            .map(|entry| (entry.slot, &entry.content))
            .collect();
        for overlay in &self.overlays {
            crate::operation::check()?;
            if !overlay.slots.iter().any(|s| active.contains_key(s)) {
                for (index, axis) in overlay.axes(&self.child) {
                    retained.push(MountedOverlay::axis_only(child, index, axis.clone())?);
                }
                continue;
            }
            // Reserve the whole declaration, even when its first contribution
            // was deleted. Full capture uses the same ordinal gaps.
            let first = child.payload.next_added_slot;
            let end = first
                .checked_add(overlay.slots.len())
                .ok_or_else(|| Error::Data("mounted overlay slot overflow".into()))?;
            let mut items = Vec::new();
            let mut live = Vec::new();
            for (&old, new) in overlay.slots.iter().zip(first..end) {
                if let Some(&content) = active.get(&old) {
                    items.push((content.clone(), false));
                    live.push(new);
                    rebound.insert(old, new);
                }
            }
            // A surviving guide must not become a new single-guide attachment
            // with a different automatic position after a partial deletion.
            restore_order |= live.len() != overlay.slots.len();
            let mut options = overlay.options.clone();
            if matches!(
                options.order,
                Some(LayerOrder::Before(_) | LayerOrder::After(_))
            ) {
                // A relative anchor may itself have moved, been deleted, or
                // belonged to the retired producer. Preserve the resolved order.
                options.order = None;
                restore_order = true;
            }
            let axes = child.secondary_axes_spec().len();
            // The source view was already selected at attachment. Mint fresh
            // identities for the edited content and its sparse member records.
            let batch =
                OverlayBatch::from_plot(&self.child, items, &Overlay::default(), Some(live))?;
            self.transfer_edits(overlay, &batch, &rebound, edits);
            child.install_plot_overlay(
                overlay.source.as_ref().expect("live overlay"),
                &options,
                batch,
            )?;
            child.payload_mut().next_added_slot = end;
            retained.push(MountedOverlay {
                axes: axes..child.secondary_axes_spec().len(),
                source: overlay.source.clone(),
                options,
                slots: (first..end).collect(),
            });
        }
        for (slot, reason) in &self.edits.unsupported {
            if let Some(LayerSlot::Added(old)) = slot {
                if let Some(&new) = rebound.get(old) {
                    restore_order = true;
                    edits.reject_capture(Some(LayerSlot::Added(new)), reason);
                }
            }
        }
        if restore_order && (same_recipe || !rebound.is_empty()) {
            self.restore_order(child, &rebound, same_recipe)?;
            edits.reordered = true;
        }
        Ok(retained)
    }

    fn transfer_edits(
        &self,
        overlay: &MountedOverlay,
        batch: &OverlayBatch,
        rebound: &HashMap<usize, usize>,
        edits: &mut MountEdits,
    ) {
        let transfer = batch.transfer.as_ref().expect("retained contributions");
        for old in &overlay.slots {
            if let (Some(inputs), Some(&new)) = (self.edits.inputs.get(old), rebound.get(old)) {
                let mut inputs = inputs.clone();
                for input in &mut inputs {
                    input.delegate = input
                        .delegate
                        .as_ref()
                        .and_then(|id| transfer.rebound(id).cloned());
                }
                edits.inputs.insert(new, inputs);
            }
            if let (Some(origin), Some(&new)) = (self.edits.structure.get(old), rebound.get(old)) {
                edits
                    .structure
                    .insert(new, origin.rebound(new, |id| transfer.rebound(id).cloned()));
            }
        }
        for (key, record) in &self.edits.properties {
            let slot = &record.slot;
            if let (LayerSlot::Added(old), Some(id)) = (slot, transfer.rebound(&key.instance)) {
                let mut key = key.clone();
                key.instance.clone_from(id);
                edits.properties.insert(
                    key,
                    super::MountProperties {
                        slot: LayerSlot::Added(rebound[old]),
                        ..record.clone()
                    },
                );
            }
        }
    }

    fn restore_order(
        &self,
        child: &mut PlotDescription,
        rebound: &HashMap<usize, usize>,
        same_recipe: bool,
    ) -> Result<()> {
        let mut order = Vec::new();
        let mut below = 0;
        for &slot in self.child.layer_draw_order_spec() {
            match slot {
                LayerSlot::Added(old) if rebound.contains_key(&old) => {
                    order.push(LayerSlot::Added(rebound[&old]));
                }
                _ if same_recipe => order.push(slot),
                LayerSlot::Primary => below = order.len(),
                _ => {}
            }
        }
        if !same_recipe {
            // Keep the replacement's own layers together in their native order.
            let independent: HashSet<_> = order.iter().copied().collect();
            order.splice(
                below..below,
                child
                    .layer_draw_order_spec()
                    .iter()
                    .copied()
                    .filter(|s| !independent.contains(s)),
            );
        }
        crate::builder::recipe::mounted::install_order(child, order)
    }
}
