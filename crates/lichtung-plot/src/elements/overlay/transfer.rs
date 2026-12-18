//! Whole-plot installation. Mint identities while copying declarations,
//! then bind edges only after the host has assigned its real slots.
use super::{AddedLayerContent, LayerSlot, Overlay, PanelPath, PlotDescription};
use crate::coordinates::{AxisRef, SecondaryAxis, SecondaryAxisKind, Transform2D};
use crate::data::InstanceId;
use crate::elements::{
    model::{LocalEditRecord, OverrideKey},
    ops::{authored_declarations, path_text, record},
    ElementKind, ElementRef, ElementSelection, PathTextCarrier,
};
use crate::{Error, Result};
use std::collections::HashMap;

type Births = HashMap<InstanceId, InstanceId>;
type Edits = HashMap<OverrideKey, LocalEditRecord>;

pub(crate) struct OverlayBatch {
    pub(crate) items: Vec<(AddedLayerContent, bool)>,
    pub(crate) transfer: Option<Transfer>,
    /// Already attached contributions, including gaps left by removals.
    pub(crate) retained_slots: Option<Vec<usize>>,
}

impl OverlayBatch {
    pub(crate) fn single(content: AddedLayerContent) -> Self {
        Self {
            items: vec![(content, true)],
            transfer: None,
            retained_slots: None,
        }
    }

    pub(crate) fn from_plot(
        source: &PlotDescription,
        mut items: Vec<(AddedLayerContent, bool)>,
        options: &Overlay,
        retained_slots: Option<Vec<usize>>,
    ) -> Result<Self> {
        let panel = options
            .source_view
            .as_ref()
            .map(|c| PanelPath::root().facet(c.clone()))
            .or_else(|| options.source_region.clone());
        // Resolve both ends in the original owner. A label can precede its
        // carrier, and even a host clone can contain the same original IDs.
        let mut carriers = HashMap::new();
        for (content, _) in &mut items {
            if let AddedLayerContent::Authored(layer) = content {
                path_text::bind_layer(source, layer)?;
                for reference in
                    authored_declarations(&layer.elements).filter_map(path_text::dependency)
                {
                    // A nested path's direct parent is a Group. Only its
                    // owning layer receives a slot in the destination.
                    let owner = match reference.scientific_slot()? {
                        LayerSlot::Primary => &source.identity,
                        LayerSlot::Added(slot) => source
                            .added_layers_spec()
                            .iter()
                            .find(|entry| entry.slot == slot)
                            .expect("validated carrier slot")
                            .id(),
                    };
                    carriers.insert(reference.instance().clone(), owner.clone());
                }
            }
        }
        let references = !carriers.is_empty();
        let mut authored = Births::new();
        let mut scientific = Births::new();
        let mut axes = Vec::new();
        for (content, primary) in &mut items {
            if references {
                collect_axes(
                    source,
                    content,
                    *primary,
                    &carriers,
                    options,
                    panel.as_ref(),
                    &mut axes,
                )?;
            }
            match content {
                AddedLayerContent::Authored(layer) => {
                    if panel.is_some() {
                        layer.facet_target = None;
                        if let [element] = layer.elements.as_mut_slice() {
                            if let ElementKind::Guide { guide } = &mut element.kind {
                                guide.take_target();
                            }
                        }
                    }
                    if let Some(cell) = &options.source_view {
                        if layer.split.is_some()
                            && authored_declarations(&layer.elements).any(|el| {
                                record::leaf(el)
                                    || matches!(el.kind, ElementKind::Line { .. })
                                    || el.kind.layer_xy_guide()
                            })
                        {
                            let mask = layer.row_mask(Some(cell)).ok_or_else(|| Error::Data(
                                "overlay: native carrier split does not match the selected source facet".into(),
                            ))?;
                            layer.overlay_row_mask = Some(mask.into());
                            layer.split = None;
                            layer.split_col = None;
                        }
                    }
                    layer.refresh_identity(|old, new| {
                        authored.insert(old, new);
                    });
                }
                AddedLayerContent::Scientific(sci) => {
                    scientific.extend(sci.source.refresh_scientific_identity());
                    if let Some(panel) = &panel {
                        sci.facet_target = None;
                        if let Some(cell) = &options.source_view {
                            retain_split(sci, cell)?;
                        }
                        let edits = &mut sci.source.payload_mut().element_overrides;
                        *edits = selected_edits(edits, Some(panel), |id| Some(id.clone()));
                    }
                }
            }
        }
        let edits = selected_edits(&source.payload.element_overrides, panel.as_ref(), |id| {
            authored.get(id).cloned()
        });
        authored.extend(scientific);
        let transfer = references || !edits.is_empty() || retained_slots.is_some();
        Ok(Self {
            items,
            transfer: transfer.then_some(Transfer {
                births: authored,
                edits,
                slots: HashMap::new(),
                carriers,
                axes,
            }),
            retained_slots,
        })
    }
}

/// A selected source occurrence becomes the shared declaration in the
/// destination. Merge it last, independent of hash iteration order.
fn selected_edits(
    original: &Edits,
    panel: Option<&PanelPath>,
    map: impl Fn(&InstanceId) -> Option<InstanceId>,
) -> Edits {
    let mut edits = Edits::new();
    for occurrence in std::iter::once(None).chain(panel.map(Some)) {
        for (key, value) in original {
            if key.occurrence.as_ref() != occurrence {
                continue;
            }
            let Some(instance) = map(&key.instance) else {
                continue;
            };
            let new = OverrideKey {
                instance,
                occurrence: None,
                selection: key.selection.clone(),
            };
            edits.entry(new).or_default().merge_from(value);
        }
    }
    edits
}

pub(crate) struct Transfer {
    births: Births,
    edits: Edits,
    slots: HashMap<InstanceId, usize>,
    carriers: HashMap<InstanceId, InstanceId>,
    axes: Vec<CarrierAxis>,
}

impl Transfer {
    pub(crate) fn rebound(&self, instance: &InstanceId) -> Option<&InstanceId> {
        self.births.get(instance)
    }

    pub(crate) fn install_axes(&mut self, existing: &mut Vec<SecondaryAxis>) -> Result<()> {
        // A higher index may only follow a real lower index, not a placeholder.
        self.axes.sort_by_key(|a| a.index);
        for axis in self.axes.drain(..) {
            let binding = AxisRef::secondary(axis.source.side(), axis.index);
            if let Some(created) = super::plan_secondary_axis_for_overlay(
                existing,
                Some(&binding),
                false,
                axis.horizontal,
                Some(axis.source.get_options()),
            )? {
                existing.push(created);
            }
        }
        Ok(())
    }

    pub(crate) fn installed(&mut self, id: &InstanceId, slot: usize) {
        if !self.carriers.is_empty() {
            self.slots.insert(id.clone(), slot);
        }
    }

    /// The plot builder owns this unpublished host until every edge is valid.
    pub(crate) fn finish(mut self, host: &mut PlotDescription) -> Result<()> {
        host.payload_mut()
            .element_overrides
            .extend(self.edits.drain());
        if self.carriers.is_empty() {
            return Ok(());
        }
        let mut rebound = HashMap::new();
        for entry in host.added_layers_spec() {
            if !self.slots.contains_key(entry.id()) {
                continue;
            }
            let Some(layer) = entry.as_authored().filter(|l| path_text::has_reference(l)) else {
                continue;
            };
            let mut layer = layer.clone();
            path_text::visit_labels_mut(&mut layer.elements, &mut |guide, text| {
                if let PathTextCarrier::Element(r) = &mut guide.carrier {
                    *r = self.relocate(host, r).map_err(|e| {
                        e.with_prefix(&format!("overlay pathtext {:?}", text.as_str()))
                    })?;
                }
                Ok(())
            })?;
            path_text::bind_layer(host, &mut layer)?;
            for el in authored_declarations(&layer.elements) {
                if let Some((slot, sci)) = path_text::installed(host, el) {
                    validate_filtered_route(host, slot, sci, el, layer.facet_target.as_ref())?;
                }
            }
            rebound.insert(layer.id.clone(), layer);
        }
        for layer in host
            .added_layers_mut()
            .iter_mut()
            .filter_map(|entry| entry.as_authored_mut())
        {
            if let Some(bound) = rebound.remove(&layer.id) {
                *layer = bound;
            }
        }
        Ok(())
    }

    fn relocate(&self, host: &PlotDescription, old: &ElementRef) -> Result<ElementRef> {
        let missing = || {
            Error::Data(
                format!(
                    "carrier {:?} {:?} is absent from the selected source view",
                    old.layer_slot(),
                    old.role()
                )
                .into(),
            )
        };
        let parent = old
            .parent_id()
            .and_then(|id| self.births.get(id))
            .ok_or_else(missing)?;
        let leaf = self.births.get(old.instance()).ok_or_else(missing)?;
        let owner = self
            .carriers
            .get(old.instance())
            .and_then(|id| self.births.get(id))
            .ok_or_else(missing)?;
        let slot = *self.slots.get(owner).ok_or_else(missing)?;
        let root = PanelPath::root();
        let reference = ElementRef::child(
            &host.identity,
            &crate::elements::AncestorChain::EMPTY,
            &host.identity,
            parent,
            leaf,
            LayerSlot::Added(slot),
            old.role(),
            old.side(),
            &root,
            &root,
            Some(owner.clone()),
        )
        .with_line_domain(old.line_group_domain().cloned().map(Into::into));
        Ok(reference.with_carrier_selection(old))
    }
}

struct CarrierAxis {
    source: SecondaryAxis,
    index: usize,
    horizontal: bool,
}

/// Plan only axes actually read by retained carriers. The outer option
/// already has its own B08 plan, including orientation and kind checks.
fn collect_axes(
    source: &PlotDescription,
    content: &AddedLayerContent,
    primary: bool,
    carriers: &HashMap<InstanceId, InstanceId>,
    options: &Overlay,
    panel: Option<&PanelPath>,
    axes: &mut Vec<CarrierAxis>,
) -> Result<()> {
    let outer = [options.x_axis.as_ref(), options.y_axis.as_ref()];
    let mut inherit = |bindings: [Option<&AxisRef>; 2]| -> Result<()> {
        for (i, axis) in bindings.into_iter().enumerate() {
            let Some(binding @ AxisRef::Secondary { side, index }) = axis else {
                continue;
            };
            if outer[i] == axis
                || axes
                    .iter()
                    .any(|a| a.source.side() == *side && a.index == *index)
            {
                continue;
            }
            let sec = source.get_secondary_axis_spec(binding).ok_or_else(|| {
                Error::Data(
                    format!("overlay pathtext carrier has no source axis {binding:?}").into(),
                )
            })?;
            if !matches!(sec.kind(), SecondaryAxisKind::Independent) {
                return Err(Error::Data("overlay pathtext cannot inherit a converted carrier axis as an independent axis".into()));
            }
            axes.push(CarrierAxis {
                source: source.effective_secondary_axis(
                    sec,
                    *index,
                    options.source_view.as_ref(),
                    panel.unwrap_or(&PanelPath::root()),
                )?,
                index: *index,
                horizontal: i == 0,
            });
        }
        Ok(())
    };
    let mut base = [content.x_axis(), content.y_axis()];
    for (binding, option) in base.iter_mut().zip(outer) {
        if primary || binding.is_none() {
            *binding = option.or(*binding);
        }
    }
    match content {
        AddedLayerContent::Scientific(sci) => {
            if sci
                .source
                .payload
                .primary_child_ids
                .get(crate::elements::ElementRole::Line, None, 0)
                .is_some_and(|id| carriers.contains_key(id))
            {
                inherit(base)?;
            }
        }
        AddedLayerContent::Authored(layer) => {
            let edited = |id: &InstanceId| {
                panel.into_iter().map(Some).chain([None]).find_map(|occ| {
                    source
                        .payload
                        .element_overrides
                        .get(&OverrideKey {
                            instance: id.clone(),
                            occurrence: occ.cloned(),
                            selection: None,
                        })?
                        .transform
                        .as_ref()
                })
            };
            for (leaf, owner) in carriers {
                if owner != &layer.id {
                    continue;
                }
                let path = path_text::NativePath::by_id(layer, leaf)?;
                let mut bindings = base;
                let mut transform = edited(&layer.id).or(layer.transform.as_ref());
                let mut local = false;
                for el in path.chain(layer) {
                    let explicit = edited(&el.id).or_else(|| el.get_transform());
                    if explicit.is_some() || local {
                        bindings = [None, None];
                        transform = explicit;
                    }
                    if let Some((_, at)) = &el.at {
                        if matches!(el.kind, ElementKind::Group { .. }) {
                            inherit(std::array::from_fn(|i| native_axis(at, i, None)))?;
                            local = true;
                        }
                    }
                }
                let inherited = transform.map_or(bindings, |tf| {
                    std::array::from_fn(|i| native_axis(tf, i, bindings[i]))
                });
                if record::leaf(path.leaf) {
                    record_axes(source, &path, options, panel, inherited, &mut inherit)?;
                } else {
                    inherit(inherited)?;
                }
            }
        }
    }
    Ok(())
}

/// A row may replace its declaration's transform, including either axis.
/// Collect once per referenced collection, not once per label.
fn record_axes(
    source: &PlotDescription,
    path: &path_text::NativePath<'_>,
    options: &Overlay,
    panel: Option<&PanelPath>,
    inherited: [Option<&AxisRef>; 2],
    inherit: &mut impl FnMut([Option<&AxisRef>; 2]) -> Result<()>,
) -> Result<()> {
    use crate::elements::ops::authored_row_override;
    let edits = &source.payload.element_overrides;
    if !edits.iter().any(|(k, edit)| {
        k.selection.is_some()
            && edit.transform.is_some()
            && (k.instance == path.layer.id || k.instance == path.leaf.id)
            && (k.occurrence.is_none() || k.occurrence.as_ref() == panel)
    }) {
        return inherit(inherited);
    }
    let mask = path.layer.row_mask(options.source_view.as_ref());
    for slot in 0..record::count(path.leaf, Some(path.layer)).unwrap_or(0) {
        crate::operation::check()?;
        if mask.as_ref().is_some_and(|m| m.get(slot) != Some(&true)) {
            continue;
        }
        let edit = authored_row_override(edits, panel, &path.leaf.id, Some(path.layer), slot);
        if let Some(tf) = edit.and_then(|e| e.transform) {
            inherit(std::array::from_fn(|i| native_axis(&tf, i, None)))?;
        } else {
            inherit(inherited)?;
        }
    }
    Ok(())
}

/// Match component projection: only a data coordinate consumes a binding;
/// an explicit blend child replaces the binding from its parent.
fn native_axis<'a>(
    mut tf: &'a Transform2D,
    i: usize,
    root: Option<&'a AxisRef>,
) -> Option<&'a AxisRef> {
    let axis = |t: &'a Transform2D| [t.get_x_axis(), t.get_y_axis()][i];
    let mut binding = root.or_else(|| axis(tf));
    while let Some((x, y)) = tf.blended_parts() {
        tf = [x, y][i];
        binding = axis(tf).or(binding);
    }
    binding.filter(|_| [tf.uses_data_x(), tf.uses_data_y()][i])
}

/// A child's split belongs to the source plot, not to a future host with
/// coincident facet keys. Keep the slot predicate alongside its source view.
fn retain_split(sci: &mut super::ScientificLayer, cell: &super::FacetCell) -> Result<()> {
    if sci.split.is_none()
        || !matches!(
            sci.source.kind(),
            super::PlotKind::Line | super::PlotKind::LinePath
        )
    {
        return Ok(());
    }
    let mut mask = super::split_mask_for_cols(sci.split.as_ref(), sci.split_col.as_ref(), cell)
        .ok_or_else(|| {
            Error::Data("overlay: split does not match the selected source facet".into())
        })?;
    if let Some(previous) = &sci.source.payload.overlay_row_mask {
        for (i, keep) in mask.iter_mut().enumerate() {
            *keep &= previous.get(i) == Some(&true);
        }
    }
    sci.source.payload_mut().overlay_row_mask = Some(mask.into());
    sci.split = None;
    sci.split_col = None;
    Ok(())
}

fn cell_at(
    first: &crate::CategoryValues,
    second: Option<&crate::CategoryValues>,
    i: usize,
) -> Option<super::FacetCell> {
    let key = first.key_at(i)?;
    Some(match second {
        Some(col) => super::FacetCell::grid(key, col.key_at(i)?),
        None => super::FacetCell::single(key),
    })
}

/// Check only concrete filtering decisions here. Usable projected segments,
/// ambiguity and part numbers remain properties of the measured panel plan.
pub(crate) fn validate_filtered_route(
    host: &PlotDescription,
    slot: usize,
    sci: &super::ScientificLayer,
    el: &crate::Element,
    target: Option<&super::ViewTarget>,
) -> Result<()> {
    let source = &sci.source;
    let retained = source.payload.overlay_row_mask.as_deref();
    if retained.is_none() && sci.source_view.is_none() && sci.split.is_none() {
        return Ok(());
    }
    let key = match path_text::dependency(el).and_then(ElementRef::selection) {
        Some(ElementSelection::Group(key)) => Some(key),
        _ => None,
    };
    let error = |panel: Option<super::FacetCell>| {
        let view = &sci.source_view;
        Error::Data(format!(
            "overlay pathtext: filtering removes carrier Added({slot}) group {key:?} in panel {panel:?} (source_view {view:?})"
        ).into())
    };
    let mut required = std::collections::HashSet::new();
    if sci.split.is_some() {
        let spec = host.facet_spec().ok_or_else(|| error(None))?;
        let mut fields = spec.values();
        let first = fields.next().expect("facet field");
        let second = fields.next();
        required.extend(
            (0..first.len())
                .filter_map(|i| cell_at(first, second, i))
                .filter(|cell| {
                    target.is_none_or(|t| {
                        t.matches_panel(Some(cell), &PanelPath::root().facet(cell.clone()))
                    })
                }),
        );
    }
    let view = source
        .facet_spec()
        .zip(sci.source_view.as_ref())
        .map(|(spec, cell)| super::facet_mask_for_spec(spec, cell));
    for i in 0..source.row_count() {
        if retained.is_some_and(|m| m.get(i) != Some(&true))
            || view.as_ref().is_some_and(|m| m.get(i) != Some(&true))
            || key.is_some_and(|k| {
                crate::elements::ops::primary_row_group_key(source, i).as_ref() != Some(k)
            })
        {
            continue;
        }
        let Some(split) = &sci.split else {
            return Ok(());
        };
        if let Some(cell) = cell_at(split, sci.split_col.as_ref(), i) {
            required.remove(&cell);
            if required.is_empty() {
                return Ok(());
            }
        }
    }
    Err(error(required.into_iter().next()))
}
