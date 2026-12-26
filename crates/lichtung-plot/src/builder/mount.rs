//! A bound scientific child and edits made through its host.

mod rebind;
pub(crate) mod structure;

use super::PlotDescription;
use crate::{
    coordinates::Orientation,
    data::{DomainSlot, InstanceId},
    elements::{
        model::{LocalEditRecord, OverrideKey},
        ElementEdit, ElementEditField, ElementRef, ElementRole, ElementSelection, LayerSlot,
        Overlay, ViewTarget,
    },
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
            Self::Axis(axis, edit) => panel.axis(axis.clone(), edit.clone())?,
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
    // Erasure (including a Full rebuild) can recover the scientific marker
    // of a converted plot. Mounting would give it a fallible member contract.
    pub(super) fn validate_mapping(&self) -> Result<()> {
        if self.payload.drawing_editable && !self.kind().admits_into_drawing(true) {
            return Err(Error::Data(
                "a plot with Drawing edits enabled cannot acquire regional rules".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn edit_regions(
        &mut self,
        target: Option<&ViewTarget>,
        edit: RegionalEdit<'_>,
    ) -> Result<bool> {
        use crate::plots::marginal::MarginalStrip;
        if !self.payload.has_mounted_strips() {
            if !self.payload.upset_attributes.is_empty() {
                let Some(ViewTarget::Members(paths)) = target else {
                    return Ok(false);
                };
                let mut selected = Vec::new();
                let mut other = None;
                for path in paths {
                    crate::operation::check()?;
                    if let [crate::layout::PanelStep::UpsetAttribute(index)] = path.steps() {
                        if *index < self.payload.upset_attributes.len() {
                            if !selected.contains(index) {
                                selected.push(*index);
                            }
                            continue;
                        }
                    }
                    other = Some(path);
                }
                if selected.is_empty() {
                    return Ok(false);
                }
                if let Some(path) = other {
                    return Err(Error::Data(
                        format!("expected a mounted UpSet attribute panel at {path:?}").into(),
                    ));
                }
                let panels = &mut self.payload_mut().upset_attributes;
                for index in selected {
                    edit.apply(&mut panels[index])
                        .map_err(|e| e.with_prefix(&format!("upset.attribute_panel[{index}]")))?;
                }
                return Ok(true);
            }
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
    /// Exchange performed on this acquisition, not the child's final order.
    pub(crate) axes_swapped: bool,
    pub(crate) identity: InstanceId,
    // Only edits installed by the parent survive regeneration. The draw
    // supplies its own axes, layers and theme afresh on every binding.
    pub(crate) axis_edits: usize,
    pub(crate) theme_edited: bool,
    pub(crate) overlays: Vec<MountedOverlay>,
    pub(crate) edits: MountEdits,
    pub(crate) inset_edits: InsetEdits,
}

#[derive(Clone)]
pub(crate) struct MountedOverlay {
    pub(crate) source: Option<PlotDescription>,
    pub(crate) options: Overlay,
    pub(crate) slots: Vec<usize>,
    pub(crate) axes: std::ops::Range<usize>,
}

impl MountedOverlay {
    pub(crate) fn axes<'a>(
        &'a self,
        child: &'a PlotDescription,
    ) -> impl Iterator<Item = (usize, &'a crate::coordinates::SecondaryAxis)> {
        let declarations = child.secondary_axes_spec();
        self.axes.clone().map(|position| {
            let axis = &declarations[position];
            let index = declarations[..position]
                .iter()
                .filter(|a| a.side() == axis.side())
                .count();
            (index, axis)
        })
    }

    // An independent axis remains addressable after the last layer using
    // it disappears. It no longer needs a drawing or any data bindings.
    pub(crate) fn axis_only(
        child: &mut PlotDescription,
        index: usize,
        axis: crate::coordinates::SecondaryAxis,
    ) -> Result<Self> {
        let declarations = &mut child.payload_mut().secondary_axes;
        if axis.is_converted()
            || declarations
                .iter()
                .filter(|a| a.side() == axis.side())
                .count()
                != index
        {
            return Err(Error::Data(
                format!(
                    "expected the next independent secondary axis on {:?}, got index {index}",
                    axis.side()
                )
                .into(),
            ));
        }
        let start = declarations.len();
        declarations.push(axis);
        Ok(Self {
            source: None,
            options: Overlay::default(),
            slots: Vec::new(),
            axes: start..declarations.len(),
        })
    }
}

/// Sparse edits below a keyed mount, indexed by the original path through
/// that occurrence. A new acquisition starts with no inherited child edits.
pub(crate) type InsetEdits = std::collections::HashMap<crate::layout::PanelPath, MountEdits>;

/// Parent edits are separate from the producer, even when the property
/// writes directly to a scientific input rather than a sparse override.
#[derive(Clone, Default)]
pub(crate) struct MountEdits {
    pub(crate) properties: std::collections::HashMap<OverrideKey, MountProperties>,
    pub(crate) removed: Vec<LayerSlot>,
    pub(crate) inputs: std::collections::BTreeMap<usize, Vec<structure::Input>>,
    pub(crate) structure: std::collections::BTreeMap<usize, structure::Origin>,
    pub(crate) reordered: bool,
    pub(crate) unsupported: Vec<(Option<LayerSlot>, &'static str)>,
}

/// Only producer-owned fields need a distinction between absence of a
/// regional request and a regional request to inherit. Never retain their
/// previous values (in particular their data bindings).
#[derive(Clone)]
pub(crate) struct MountProperties {
    pub(crate) slot: LayerSlot,
    pub(crate) values: LocalEditRecord,
    pub(crate) producer: Vec<ElementEditField>,
    row_revision: Option<InstanceId>,
}

impl MountProperties {
    // Mirror prune_source_row_overrides. A channel change can drop or
    // restore the projected rows without changing the layer identity.
    // Only explicit source IDs survive that change of observation domain.
    fn row_revision<'a>(
        child: &'a PlotDescription,
        slot: LayerSlot,
        key: &OverrideKey,
    ) -> Option<&'a InstanceId> {
        let selection = key.selection.as_ref()?;
        let source = match slot {
            LayerSlot::Primary => child,
            LayerSlot::Added(slot) => {
                &child
                    .added_layers_spec()
                    .iter()
                    .find(|e| e.slot == slot)?
                    .as_scientific()?
                    .source
            }
        };
        match selection {
            ElementSelection::RowSlot(_) => {}
            ElementSelection::RowId(_) if source.payload.source_rows.is_none() => {}
            _ => return None,
        }
        source
            .payload
            .domain_revisions
            .get(&DomainSlot::Observations)
    }

    fn current_row(&self, child: &PlotDescription, key: &OverrideKey) -> bool {
        Self::row_revision(child, self.slot, key) == self.row_revision.as_ref()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.producer.is_empty() && self.values.is_empty()
    }

    fn apply(&mut self, before: &LocalEditRecord, edit: &ElementEdit) {
        use super::recipe::overrides::record_field_to_edit as value;
        // A complete Stroke, Paint or Text block can also withdraw finer
        // directives. Include only the fields it actually displaces.
        let mut after = before.clone();
        after.apply(edit);
        for field in ElementEditField::ALL {
            if (field == edit.field
                || field.conflicts_with(edit.field)
                || edit.field == ElementEditField::Text)
                && value(before, field).is_some()
                && (field == edit.field || value(&after, field).is_none())
                && value(&self.values, field).is_none()
                && !self.producer.contains(&field)
            {
                self.producer.push(field);
            }
        }
        self.values.apply(edit);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum MountEdit<'a> {
    FacetControl,
    RestoreOrder,
    Properties(&'a [ElementRef], &'a [ElementEdit]),
    Move(&'a [ElementRef]),
    Remove(&'a [ElementRef]),
    Replace(&'a ElementRef),
    Structure(&'a structure::Plan),
}

impl MountEdits {
    fn reject_capture(&mut self, slot: Option<LayerSlot>, reason: &'static str) {
        if !self.unsupported.iter().any(|(s, _)| *s == slot) {
            self.unsupported.push((slot, reason));
        }
    }

    pub(crate) fn record(
        &mut self,
        child: &PlotDescription,
        overlays: &[MountedOverlay],
        edit: MountEdit<'_>,
    ) -> Result<()> {
        match edit {
            MountEdit::FacetControl => {}
            MountEdit::RestoreOrder => self.reordered = true,
            MountEdit::Properties(refs, edits) => {
                for r in refs {
                    let Some(slot) = r.layer_slot() else {
                        self.reject_capture(None, "editing non-layer content");
                        continue;
                    };
                    let before = crate::elements::ops::element_properties(
                        child,
                        r.root_id(),
                        r.ancestors(),
                        r.placement_id(),
                        r.declaring_panel(),
                        r,
                    )?;
                    for edit in edits {
                        let key = OverrideKey {
                            instance: crate::elements::ops::declaration_edit_instance(
                                child, r, edit.field,
                            ),
                            occurrence: r.local_occurrence(),
                            selection: r.selection().cloned(),
                        };
                        self.track_input(child, slot, &key, edit);
                        let fresh = || MountProperties {
                            slot,
                            values: LocalEditRecord::default(),
                            producer: Vec::new(),
                            row_revision: MountProperties::row_revision(child, slot, &key).cloned(),
                        };
                        let record = self.properties.entry(key.clone()).or_insert_with(fresh);
                        if !record.current_row(child, &key) {
                            *record = fresh();
                        }
                        record.apply(&before.record, edit);
                        if record.is_empty() {
                            self.properties.remove(&key);
                        }
                    }
                }
            }
            MountEdit::Move(refs) if refs.iter().all(|r| r.role() == ElementRole::Layer) => {
                self.reordered |= !refs.is_empty();
            }
            MountEdit::Remove(refs) => {
                for r in refs {
                    let Some(slot) = r.layer_slot() else {
                        self.reject_capture(None, "removing non-layer content");
                        continue;
                    };
                    if let LayerSlot::Added(s) = slot {
                        if r.role() != ElementRole::Layer {
                            self.remember_children(child, s)?;
                            continue;
                        }
                        self.inputs.remove(&s);
                        if let Some(structure::Origin::Replacement(LayerSlot::Primary)) =
                            self.structure.remove(&s)
                        {
                            self.properties.retain(|_, state| state.slot != slot);
                            self.removed.push(LayerSlot::Primary);
                            continue;
                        }
                    }
                    self.properties.retain(|_, state| state.slot != slot);
                    self.unsupported.retain(|(s, _)| *s != Some(slot));
                    // Overlay ownership (including partial deletions) is tracked
                    // by the live contributed slots, not by the draw.
                    if !matches!(slot, LayerSlot::Added(s) if overlays.iter().any(|o| o.slots.contains(&s)))
                    {
                        self.removed.push(slot);
                    }
                }
            }
            MountEdit::Move(refs) => {
                for r in refs {
                    if let Some(LayerSlot::Added(s)) = r.layer_slot() {
                        self.remember_children(child, s)?;
                    } else {
                        self.reject_capture(None, "moving non-layer content");
                    }
                }
            }
            MountEdit::Replace(r) => match r.layer_slot() {
                Some(LayerSlot::Added(s)) if r.role() != ElementRole::Layer => {
                    self.remember_children(child, s)?;
                }
                Some(slot) => self.remember_layer(
                    slot,
                    match slot {
                        LayerSlot::Primary => child.payload.next_added_slot,
                        LayerSlot::Added(s) => s,
                    },
                ),
                None => self.reject_capture(None, "replacing non-layer content"),
            },
            MountEdit::Structure(plan) => plan.remember(child, self)?,
        }
        Ok(())
    }
}

impl<D> MountedPanel<D> {
    pub(crate) fn record(&mut self, edit: MountEdit<'_>) -> Result<()> {
        self.edits.record(&self.child, &self.overlays, edit)
    }

    pub(crate) fn axis(
        &mut self,
        axis: crate::coordinates::AxisRef,
        edit: crate::coordinates::AxisOptions,
    ) -> Result<()> {
        super::validate_axis_in_entry(&self.child, &ViewTarget::Each, &axis, &edit)?;
        self.child
            .merge_parent_axis(&mut self.axis_edits, axis, edit)
    }

    pub(crate) fn release(self, pending: &mut Vec<crate::composition::release::Pending>) -> D {
        use crate::composition::release::Pending;
        pending.push(Pending::Plot(self.child.into_payload()));
        for overlay in self.overlays {
            if let Some(source) = overlay.source {
                pending.push(Pending::Plot(source.into_payload()));
            }
        }
        self.binding
    }

    pub(crate) fn overlay(&mut self, source: PlotDescription, options: Overlay) -> Result<()> {
        let axes = self.child.secondary_axes_spec().len();
        let slots = self.child.apply_plot_overlay(&source, &options)?;
        crate::data::source::reserve_source(&mut self.overlays, 1)?;
        self.overlays.push(MountedOverlay {
            axes: axes..self.child.secondary_axes_spec().len(),
            source: Some(source),
            options,
            slots,
        });
        Ok(())
    }

    pub(crate) fn acquire(
        mut child: PlotDescription,
        binding: D,
        measurement: Option<Orientation>,
        previous: Option<&Self>,
        same_recipe: bool,
    ) -> Result<Self> {
        child.validate_value_alignment()?;
        let axes_swapped = match measurement {
            Some(axis) => child.orient_measurement(axis)?,
            None => false,
        };
        let mut overlays = Vec::new();
        let mut edits = MountEdits::default();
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
            if same_recipe {
                previous.edits.rebind_declarations(
                    &previous.child,
                    &mut child,
                    &mut edits,
                    |slot| !previous.overlays.iter().any(|o| o.slots.contains(&slot)),
                )?;
            }
            overlays = previous.reattach_overlays(&mut child, &mut edits, same_recipe)?;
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
            inset_edits: InsetEdits::default(),
            edits,
            overlays,
            axis_edits,
            theme_edited,
            binding,
            child,
            axes_swapped,
            identity: InstanceId::new(),
        })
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
