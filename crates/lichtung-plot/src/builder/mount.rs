//! A bound scientific child and edits made through its host.

use super::PlotDescription;
use crate::{
    data::InstanceId,
    elements::{Overlay, ViewTarget},
    Error, Result,
};

/// Parent edits are expressed in the receiving child's physical axes.
#[derive(Clone, Copy)]
pub(super) enum RegionalEdit<'a> {
    Axis(
        &'a crate::coordinates::AxisRef,
        &'a crate::coordinates::AxisOptions,
    ),
    Theme(Option<&'a crate::Theme>),
    Overlay(&'a PlotDescription, &'a Overlay),
}

impl RegionalEdit<'_> {
    fn apply<D>(&self, panel: &mut MountedPanel<D>) -> Result<()> {
        match *self {
            Self::Axis(axis, edit) => {
                let local = ViewTarget::Each;
                super::validate_axis_in_entry(&panel.child, &local, axis, edit)?;
                panel.child.payload_mut().local_axis_overrides.push((
                    local,
                    axis.clone(),
                    edit.clone(),
                ));
                panel.axis_edits += 1;
            }
            Self::Theme(theme) => {
                panel.child.payload_mut().theme = theme.cloned().map(std::sync::Arc::new);
                panel.theme_edited = true;
            }
            Self::Overlay(source, options) => {
                options.validate()?;
                let mut local = options.clone();
                local.target = None;
                panel.overlay(source.clone(), local)?;
            }
        }
        Ok(())
    }
}

impl PlotDescription {
    pub(super) fn edit_regions(
        &mut self,
        target: Option<&ViewTarget>,
        edit: RegionalEdit<'_>,
    ) -> Result<bool> {
        use crate::plots::marginal::MarginalStrip;
        if !self.payload.has_mounted_strips() {
            return self.edit_matrix_children(target, |cell| edit.apply(cell));
        }
        let Some(ViewTarget::Members(paths)) = target else {
            return Ok(false);
        };
        let mut selected = [false; MarginalStrip::ALL.len()];
        let mut other = None;
        for path in paths {
            crate::operation::check()?;
            if let Some(panel) = self.mounted_strip(path) {
                selected[panel.binding.strip.slot()] = true;
            } else {
                other = Some(path);
            }
        }
        if !selected.contains(&true) {
            return Ok(false);
        }
        if let Some(path) = other {
            return Err(Error::Data(
                format!("expected a mounted Marginal drawing at {path:?}").into(),
            ));
        }
        let panels = &mut self.payload_mut().strips;
        for strip in MarginalStrip::ALL {
            if selected[strip.slot()] {
                let panel = panels[strip.slot()].as_deref_mut().expect("selected mount");
                edit.apply(panel).map_err(|e| e.with_prefix(strip.name()))?;
            }
        }
        Ok(true)
    }
}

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

impl<K: crate::kind::Marker> super::Plot<K> {
    /// Live contributions of overlays installed by a regional host. Order is
    /// declaration then contribution, independent of child-local layer slots.
    #[doc(hidden)]
    pub fn regional_overlay_slots(
        &self,
    ) -> Result<std::collections::HashMap<crate::layout::PanelPath, Vec<usize>>> {
        use crate::layout::PanelPath;
        let mut slots = std::collections::HashMap::new();
        let host = &self.description;
        for strip in host.payload.strips.iter().flatten() {
            strip.collect_overlay_slots(&mut slots, || {
                PanelPath::root().marginal(strip.binding.strip.region())
            })?;
        }
        if let Some(regions) = &host.payload.matrix_regions {
            let vars = host.matrix_variables().expect("Matrix").variables();
            for (&(y, x), cell) in &regions.cells {
                cell.collect_overlay_slots(&mut slots, || {
                    PanelPath::root().matrix(vars[x].key.clone(), vars[y].key.clone())
                })?;
            }
        }
        Ok(slots)
    }
}

impl<D> MountedPanel<D> {
    fn collect_overlay_slots(
        &self,
        out: &mut std::collections::HashMap<crate::layout::PanelPath, Vec<usize>>,
        path: impl FnOnce() -> crate::layout::PanelPath,
    ) -> Result<()> {
        if self.overlays.is_empty() {
            return Ok(());
        }
        let mut active = std::collections::HashSet::new();
        let layers = self.child.added_layers_spec();
        active
            .try_reserve(layers.len())
            .map_err(|e| Error::Data(e.to_string().into()))?;
        active.extend(layers.iter().map(|layer| layer.slot));
        let slots = crate::data::source::collect_source(
            self.overlays
                .iter()
                .flat_map(|o| &o.slots)
                .filter(|id| active.contains(*id))
                .copied()
                .map(Ok),
        )?;
        if !slots.is_empty() {
            out.try_reserve(1)
                .map_err(|e| Error::Data(e.to_string().into()))?;
            out.insert(path(), slots);
        }
        Ok(())
    }
}
