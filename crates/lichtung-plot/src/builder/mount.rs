//! A bound scientific child and edits made through its host.

use super::PlotDescription;
use crate::{data::InstanceId, elements::Overlay, Error, Result};

#[derive(Clone)]
pub(crate) struct MountedPanel<D> {
    pub(crate) binding: D,
    pub(crate) child: PlotDescription,
    pub(crate) identity: InstanceId,
    // Only edits installed by the parent survive regeneration. The draw
    // supplies its own axes, layers and theme afresh on every binding.
    pub(crate) axis_edits: usize,
    pub(crate) theme_edited: bool,
    overlays: Vec<MountedOverlay>,
}

#[derive(Clone)]
struct MountedOverlay {
    source: PlotDescription,
    options: Overlay,
    slots: Vec<usize>,
}

impl<D> MountedPanel<D> {
    pub(crate) fn release(self, pending: &mut Vec<crate::composition::release::Pending>) -> D {
        use crate::composition::release::Pending;
        pending.push(Pending::Plot(self.child.into_payload()));
        for overlay in self.overlays {
            pending.push(Pending::Plot(overlay.source.into_payload()));
        }
        self.binding
    }

    pub(crate) fn overlay(&mut self, source: PlotDescription, options: Overlay) -> Result<()> {
        let slots = self.child.apply_plot_overlay(&source, &options)?;
        crate::data::source::reserve_source(&mut self.overlays, 1)?;
        self.overlays.push(MountedOverlay {
            source,
            options,
            slots,
        });
        Ok(())
    }

    pub(crate) fn acquire(
        mut child: PlotDescription,
        binding: D,
        previous: Option<&Self>,
    ) -> Result<Self> {
        let mut overlays = Vec::new();
        let mut axis_edits = 0;
        let mut theme_edited = false;
        if let Some(previous) = previous {
            theme_edited = previous.theme_edited;
            if theme_edited {
                child
                    .payload_mut()
                    .theme
                    .clone_from(&previous.child.payload.theme);
            }
            overlays = previous.reattach_overlays(&mut child)?;
            axis_edits = previous.axis_edits;
            let axes = previous.child.local_axis_overrides_spec();
            for (target, axis, options) in &axes[axes.len() - axis_edits..] {
                crate::builder::validate_axis_in_entry(&child, target, axis, options)?;
                child.payload_mut().local_axis_overrides.push((
                    target.clone(),
                    axis.clone(),
                    options.clone(),
                ));
            }
        }
        Ok(Self {
            overlays,
            axis_edits,
            theme_edited,
            binding,
            child,
            identity: InstanceId::new(),
        })
    }

    fn reattach_overlays(&self, child: &mut PlotDescription) -> Result<Vec<MountedOverlay>> {
        let mut retained = Vec::new();
        crate::data::source::reserve_source(&mut retained, self.overlays.len())?;
        for overlay in &self.overlays {
            let live = |slot: &usize| {
                self.child
                    .added_layers_spec()
                    .iter()
                    .any(|e| e.slot == *slot)
            };
            if !overlay.slots.iter().any(live) {
                continue;
            }
            let slots = child.apply_plot_overlay(&overlay.source, &overlay.options)?;
            // A new child can start numbering at a different slot. Preserve
            // deletions by the source layer's ordinal in this overlay.
            if slots.len() != overlay.slots.len() {
                return Err(Error::Data(
                    "mounted overlay changed its layer count".into(),
                ));
            }
            if !overlay.slots.iter().all(live) {
                crate::builder::strip_layers(child, |slot| {
                    slots
                        .binary_search(&slot)
                        .is_ok_and(|i| !live(&overlay.slots[i]))
                });
            }
            retained.push(MountedOverlay {
                source: overlay.source.clone(),
                options: overlay.options.clone(),
                slots,
            });
        }
        Ok(retained)
    }
}
