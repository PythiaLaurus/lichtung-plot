//! Whole-plot installation. Mint identities while copying declarations,
//! then bind edges only after the host has assigned its real slots.
use super::{AddedLayerContent, LayerSlot, Overlay, PanelPath, PlotDescription};
use crate::data::InstanceId;
use crate::elements::{
    model::{LocalEditRecord, OverrideKey},
    ops::path_text,
    ElementKind, ElementRef, ElementSelection, PathTextCarrier,
};
use crate::{Error, Result};
use std::collections::HashMap;

type Births = HashMap<InstanceId, InstanceId>;
type Edits = HashMap<OverrideKey, LocalEditRecord>;

pub(crate) struct OverlayBatch {
    pub(crate) items: Vec<(AddedLayerContent, bool)>,
    pub(crate) transfer: Option<Transfer>,
}

impl OverlayBatch {
    pub(crate) fn single(content: AddedLayerContent) -> Self {
        Self {
            items: vec![(content, true)],
            transfer: None,
        }
    }

    pub(super) fn from_plot(
        source: &PlotDescription,
        mut items: Vec<(AddedLayerContent, bool)>,
        options: &Overlay,
    ) -> Result<Self> {
        let panel = options
            .source_view
            .as_ref()
            .map(|c| PanelPath::root().facet(c.clone()))
            .or_else(|| options.source_region.clone());
        let mut authored = Births::new();
        let mut scientific = Births::new();
        let mut references = false;
        for (content, _) in &mut items {
            match content {
                AddedLayerContent::Authored(layer) => {
                    // Validate against the source owner even when a host clone
                    // happens to contain a declaration with the very same ID.
                    path_text::bind_layer(source, layer)?;
                    if panel.is_some() {
                        layer.facet_target = None;
                    }
                    references |= path_text::has_reference(layer);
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
        Ok(Self {
            items,
            transfer: (references || !edits.is_empty()).then_some(Transfer {
                births: authored,
                edits,
                slots: HashMap::new(),
                references,
            }),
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
    references: bool,
}

impl Transfer {
    pub(crate) fn installed(&mut self, id: &InstanceId, slot: usize) {
        if self.references {
            self.slots.insert(id.clone(), slot);
        }
    }

    /// The plot builder owns this unpublished host until every edge is valid.
    pub(crate) fn finish(mut self, host: &mut PlotDescription) -> Result<()> {
        host.payload_mut()
            .element_overrides
            .extend(self.edits.drain());
        if !self.references {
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
            for el in &mut layer.elements {
                let ElementKind::PathText { guide, text } = &mut el.kind else {
                    continue;
                };
                if let PathTextCarrier::Element(r) = &mut guide.carrier {
                    *r = self.relocate(host, r).map_err(|e| {
                        e.with_prefix(&format!("overlay pathtext {:?}", text.as_str()))
                    })?;
                }
            }
            path_text::bind_layer(host, &mut layer)?;
            for el in &layer.elements {
                if let Some((slot, sci)) = path_text::installed(host, el) {
                    validate_filtered_route(host, slot, sci, el)?;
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
        let slot = *self.slots.get(parent).ok_or_else(missing)?;
        let root = PanelPath::root();
        let reference = ElementRef::child(
            &host.identity,
            &host.identity,
            parent,
            leaf,
            LayerSlot::Added(slot),
            old.role(),
            old.side(),
            &root,
            &root,
            None,
        )
        .with_line_domain(old.line_group_domain().cloned().map(Into::into));
        Ok(match old.selection() {
            Some(ElementSelection::Group(key)) => reference.group(key.clone()),
            _ => reference,
        })
    }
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
fn validate_filtered_route(
    host: &PlotDescription,
    slot: usize,
    sci: &super::ScientificLayer,
    el: &crate::Element,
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
        required.extend((0..first.len()).filter_map(|i| cell_at(first, second, i)));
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
