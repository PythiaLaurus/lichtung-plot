//! Live path-label dependencies. Only terminal Path declarations can be
//! carriers, so references cannot form chains or cycles.

use super::{
    element_at_path, resolve_ref, AuthoredLayer, Element, ElementKind, ElementRef, Error,
    InstanceId, PanelPath, PlotDescription, ResolvedTarget, Result,
};
use crate::elements::{
    path_text::conflicting_layout, ElementEditField, ElementRole, ElementSnapshot,
    LayerDeclaration, PathTextCarrier,
};
use std::collections::HashSet;

pub(super) fn dependency(el: &Element) -> Option<&ElementRef> {
    if let ElementKind::PathText { guide, .. } = &el.kind {
        if let PathTextCarrier::Element(reference) = &guide.carrier {
            return Some(reference);
        }
    }
    None
}

fn contains_dependency(el: &Element) -> bool {
    match &el.kind {
        ElementKind::Group { children } => children.iter().any(contains_dependency),
        ElementKind::Markers { symbol, .. } => contains_dependency(symbol),
        _ => dependency(el).is_some(),
    }
}

pub(crate) fn reject_relocation(desc: &PlotDescription) -> Result<()> {
    if desc
        .added_layers_spec()
        .iter()
        .filter_map(|entry| entry.as_authored())
        .any(|layer| layer.elements.iter().any(contains_dependency))
    {
        return Err(Error::Data("pathtext carrier references require direct Plot attachment; relocating the plot requires rebinding".into()));
    }
    Ok(())
}

/// Resolve through the same owner/placement/parent checks as read_element.
/// Never interpret a slot alone as the identity of a path.
pub(crate) fn resolve<'a>(
    desc: &'a PlotDescription,
    reference: &ElementRef,
) -> Result<(&'a AuthoredLayer, &'a Element)> {
    let id = &desc.identity;
    let (target, _) = resolve_ref(desc, id, id, &PanelPath::root(), reference)
        .map_err(|e| e.with_prefix("pathtext carrier"))?;
    if reference.selection().is_some() || reference.is_occurrence_restricted() {
        return Err(Error::Data(
            "pathtext requires a declaration-level carrier on this Plot".into(),
        ));
    }
    let (index, path) = match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => (vec_index, None),
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } if path.len() == 1 => (vec_index, Some(path)),
        ResolvedTarget::AuthoredElement { .. } => {
            return Err(Error::Data(
                "pathtext carrier under a group ancestor is unsupported".into(),
            ))
        }
        _ => return Err(Error::Data(
            "pathtext requires a native Element::path carrier; scientific carriers are unsupported"
                .into(),
        )),
    };
    let layer = desc.payload.added_layers[index]
        .as_authored()
        .expect("resolved authored layer");
    let el = if let Some(path) = path {
        element_at_path(layer, &path).expect("resolved path")
    } else {
        let mut candidates = layer.elements.iter().filter(|el| {
            matches!(
                el.kind,
                ElementKind::Path { .. }
                    | ElementKind::Group { .. }
                    | ElementKind::Line { .. }
                    | ElementKind::Segment { .. }
                    | ElementKind::Arc { .. }
                    | ElementKind::Curve { .. }
            )
        });
        let first = candidates.next();
        if candidates.next().is_some() {
            return Err(Error::Data(
                "ambiguous pathtext carrier layer; select a single path leaf".into(),
            ));
        }
        first.ok_or_else(|| Error::Data("pathtext carrier layer has no native path".into()))?
    };
    if !matches!(el.kind, ElementKind::Path { .. }) {
        return Err(Error::Data(
            "pathtext carrier must be a native Element::path leaf".into(),
        ));
    }
    if layer.facet_target.is_some()
        || layer.split.is_some()
        || layer.split_col.is_some()
        || el.viewport.is_some()
    {
        return Err(Error::Data(
            "pathtext carrier with panel targeting, splitting or a local viewport is unsupported"
                .into(),
        ));
    }
    Ok((layer, el))
}

/// A layer is input shorthand only. Store the leaf's birth identity even
/// in detached snapshots: a sibling fork can replace it under the same layer.
fn bind(desc: &PlotDescription, el: &mut Element) -> Result<()> {
    let ElementKind::PathText { text, guide } = &mut el.kind else {
        return Ok(());
    };
    if let PathTextCarrier::Element(reference) = &mut guide.carrier {
        let (owner, path) = resolve(desc, reference)
            .map_err(|e| e.with_prefix(&format!("pathtext {:?}", text.as_str())))?;
        if reference.role() == ElementRole::Layer {
            *reference = ElementRef::child(
                &desc.identity,
                &desc.identity,
                &owner.id,
                &path.id,
                reference.layer_slot(),
                path.role(),
                None,
                reference.panel(),
                reference.declaring_panel(),
                Some(owner.id.clone()),
            );
        }
    }
    Ok(())
}

pub(crate) fn bind_layer(desc: &PlotDescription, layer: &mut AuthoredLayer) -> Result<()> {
    for el in &mut layer.elements {
        bind(desc, el)?;
    }
    validate_placement(desc, layer)
}

pub(super) fn bind_replacement(
    desc: &PlotDescription,
    replacement: &mut ElementSnapshot,
) -> Result<()> {
    match replacement {
        ElementSnapshot::Element(el) => bind(desc, el),
        ElementSnapshot::Layer(layer) => {
            if let LayerDeclaration::Authored(layer) = &mut layer.declaration {
                bind_layer(desc, layer)?;
            }
            Ok(())
        }
    }
}

pub(super) fn restrict_fields(fields: &mut Vec<ElementEditField>) {
    fields.retain(|f| {
        !matches!(
            f,
            ElementEditField::Transform
                | ElementEditField::PlacementOffset
                | ElementEditField::PlacementAnchor
        )
    });
}

pub(super) fn validate_placement(desc: &PlotDescription, layer: &AuthoredLayer) -> Result<()> {
    for el in &layer.elements {
        if dependency(el).is_none() {
            if contains_dependency(el) {
                return Err(Error::Data(
                    "referenced pathtext cannot be nested in a group or marker".into(),
                ));
            }
            continue;
        }
        let text = el.kind.declared_text().expect("pathtext");
        if layer.transform.is_some()
            || layer.x_axis.is_some()
            || layer.y_axis.is_some()
            || layer.split.is_some()
            || layer.split_col.is_some()
            || el.transform.is_some()
            || el.offset.is_some()
            || el.at.is_some()
            || el.anchor.is_some()
            || el.rotation.is_some()
            || el.viewport.is_some()
            || text.get_layout().is_some_and(conflicting_layout)
            || desc.payload.element_overrides.iter().any(|(key, rec)| {
                (key.instance == layer.id || key.instance == el.id)
                    && (rec.transform.is_some()
                        || rec.placement_offset.is_some()
                        || rec.placement_anchor.is_some()
                        || rec.rotation.is_some()
                        || rec.text_anchor.is_some()
                        || rec.text_offset.is_some()
                        || rec.text_layout.as_ref().is_some_and(conflicting_layout)
                        || rec
                            .text
                            .as_ref()
                            .and_then(crate::Text::get_layout)
                            .is_some_and(conflicting_layout))
            })
        {
            return Err(Error::Data(
                "referenced pathtext takes its placement, transform and axes from the carrier"
                    .into(),
            ));
        }
    }
    Ok(())
}

/// Check only dependencies that survive the entire atomic removal. This
/// also catches a replacement that would refer to its own predecessor.
pub(super) fn validate_change(
    before: &PlotDescription,
    after: &PlotDescription,
    root: &InstanceId,
    dead: &HashSet<InstanceId>,
) -> Result<()> {
    if root != &after.identity {
        return reject_relocation(after);
    }
    for layer in after
        .added_layers_spec()
        .iter()
        .filter_map(|entry| entry.as_authored())
    {
        for el in &layer.elements {
            let Some(reference) = dependency(el) else {
                continue;
            };
            if dead.contains(reference.instance()) {
                let (owner, _) = resolve(before, reference)?;
                return Err(Error::Data(format!(
                    "cannot remove or replace pathtext carrier {:?} ({:?}); still required by pathtext {:?}",
                    owner.name, reference.layer_slot(), el.kind.declared_text().expect("pathtext").as_str()
                ).into()));
            }
        }
        validate_placement(after, layer)?;
    }
    Ok(())
}
