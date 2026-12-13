//! Independent native records are addressed by original slot, never by
//! the ordinal of a visible stroke or of a projected path part.
use super::{
    authored_declarations, element_at_path, stale_ref_error, unknown_key_error, AuthoredLayer,
    Element, ElementKind, ElementRef, ElementSelection, PlotDescription, ResolvedTarget,
};
use crate::{Error, Result};

pub(crate) fn leaf(el: &Element) -> bool {
    matches!(el.kind, ElementKind::Segment { .. })
}

pub(crate) fn endpoint_count(el: &Element, layer: Option<&AuthoredLayer>) -> Option<usize> {
    match &el.kind {
        ElementKind::Segment { x0: Some(x), .. } | ElementKind::Curve { x0: Some(x), .. } => {
            Some(x.len())
        }
        ElementKind::Segment { .. } | ElementKind::Curve { .. } => Some(layer?.x0.as_ref()?.len()),
        _ => None,
    }
}

pub(crate) fn delegate(layer: &AuthoredLayer) -> Option<&Element> {
    let mut segments = authored_declarations(&layer.elements).filter(|el| leaf(el));
    let first = segments.next()?;
    segments.next().is_none().then_some(first)
}

pub(super) fn owner<'a>(
    desc: &'a PlotDescription,
    target: &ResolvedTarget,
) -> Option<(&'a AuthoredLayer, &'a Element)> {
    match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let layer = desc.added_layers_spec()[*vec_index].as_authored()?;
            Some((layer, delegate(layer)?))
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let layer = desc.added_layers_spec()[*vec_index].as_authored()?;
            let el = element_at_path(layer, path)?;
            leaf(el).then_some((layer, el))
        }
        _ => None,
    }
}

pub(super) fn selected(
    layer: &AuthoredLayer,
    el: &Element,
    reference: &ElementRef,
) -> Result<Option<usize>> {
    let Some(n) = endpoint_count(el, Some(layer)) else {
        return Err(Error::Data(
            "segment_template requires layer endpoints (x0, y0, x1, y1)".into(),
        ));
    };
    let Some(selection) = reference.selection() else {
        return Ok(None);
    };
    let root = reference.parent_id().is_none();
    if reference.domain_revision() != Some(&layer.id) {
        return Err(stale_ref_error(reference));
    }
    if root
        && authored_declarations(&layer.elements).any(|el| {
            matches!(
                &el.kind,
                ElementKind::Markers {
                    source_rows: Some(_),
                    ..
                }
            )
        })
    {
        return Err(Error::Data(
            "ambiguous layer row domains; select the segment leaf".into(),
        ));
    }
    let slot = match selection {
        ElementSelection::RowSlot(slot) => *slot,
        ElementSelection::RowId(id) => {
            let Some(slot) = layer.source_rows.as_ref().and_then(|rows| rows.slot(*id)) else {
                return Err(unknown_key_error(format!(
                    "segment row_id({id}) requires a matching bound source_rows identity"
                )));
            };
            slot
        }
        _ => {
            return Err(Error::Data(
                "segment carrier requires row_id or row_slot".into(),
            ))
        }
    };
    if slot >= n
        || layer
            .overlay_row_mask
            .as_ref()
            .is_some_and(|m| m.get(slot) != Some(&true))
    {
        return Err(unknown_key_error(format!(
            "segment {selection:?} has no original row_slot({slot}) in this source view ({n} records)"
        )));
    }
    Ok(Some(slot))
}

pub(super) fn carrier_slot(
    layer: &AuthoredLayer,
    el: &Element,
    reference: &ElementRef,
) -> Result<usize> {
    if let Some(slot) = selected(layer, el, reference)? {
        return Ok(slot);
    }
    let n = endpoint_count(el, Some(layer)).expect("validated segment");
    if n > 1 {
        return Err(Error::Data(format!(
            "ambiguous native segment carrier: {n} independent records; select row_id or row_slot before choosing part"
        ).into()));
    }
    if n == 0
        || layer
            .overlay_row_mask
            .as_ref()
            .is_some_and(|mask| mask.first() != Some(&true))
    {
        return Err(Error::Data(
            "native segment carrier has no record in this source view".into(),
        ));
    }
    Ok(0)
}
