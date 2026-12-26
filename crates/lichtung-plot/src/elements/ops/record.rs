//! Independent native records are addressed by original slot, never by
//! the ordinal of a visible stroke or of a projected path part.
use super::{
    authored_declarations, element_at_path, stale_ref_error, unknown_key_error, AuthoredLayer,
    Element, ElementEditField, ElementKind, ElementRef, ElementSelection, InstanceId,
    PlotDescription, ResolvedTarget,
};
use crate::{Error, Result};

pub(crate) fn leaf(el: &Element) -> bool {
    el.get_bracket().is_some()
        || carrier(el)
        || matches!(el.kind, ElementKind::Rects)
        || matches!(&el.kind,ElementKind::Geometry{geometry} if geometry.independent())
}

pub(crate) fn carrier(el: &Element) -> bool {
    matches!(
        el.kind,
        ElementKind::Segment { .. } | ElementKind::Arc { .. } | ElementKind::Curve { .. }
    )
}

pub(crate) fn name(el: &Element) -> &'static str {
    match el.kind {
        ElementKind::Bracket { .. } => "bracket",
        ElementKind::Arc { .. } => "arc",
        ElementKind::Curve { .. } => "curve",
        ElementKind::Segment { .. } => "segment",
        ElementKind::Rects => "rectangle",
        ElementKind::Geometry { .. } => "geometry",
        _ => unreachable!("independent record"),
    }
}

pub(super) fn bracket_text_field(field: ElementEditField) -> bool {
    use ElementEditField as F;
    matches!(
        field,
        F::Text
            | F::TextStyle
            | F::TextLayout
            | F::TextColor
            | F::TextAlpha
            | F::Family
            | F::FontSize
            | F::Weight
            | F::LineHeight
            | F::TextOffset
            | F::TextAnchor
            | F::Rotation
    )
}

pub(super) fn member_field(el: &Element, field: ElementEditField) -> bool {
    use ElementEditField as F;
    super::polyline::member_field(field)
        || field == F::Transform
        || (el.get_bracket().is_some()
            && (bracket_text_field(field)
                || matches!(field, F::BracketOffsetPx | F::BracketDepthPx)))
        || (carrier(el) && field == F::Arrow)
        || (matches!(el.kind, ElementKind::Rects | ElementKind::Geometry { .. })
            && matches!(
                field,
                F::Outline | F::EdgeWidth | F::EdgeColor | F::EdgeAlpha
            ))
        || (matches!(
            el.kind,
            ElementKind::Arc { .. } | ElementKind::Rects | ElementKind::Geometry { .. }
        ) && matches!(
            field,
            F::Fill | F::FillColor | F::FillPattern | F::FillAlpha | F::HatchSpacing | F::FillRule
        ))
}

pub(crate) fn count(el: &Element, layer: Option<&AuthoredLayer>) -> Option<usize> {
    match &el.kind {
        ElementKind::Geometry { geometry } if geometry.independent() => Some(geometry.len()),
        ElementKind::Rects => Some(layer?.x0.as_ref()?.len()),
        ElementKind::Bracket { spec } if spec.endpoints.is_some() => Some(1),
        ElementKind::Segment { x0: Some(x), .. } | ElementKind::Curve { x0: Some(x), .. } => {
            Some(x.len())
        }
        ElementKind::Bracket { .. } | ElementKind::Segment { .. } | ElementKind::Curve { .. } => {
            Some(layer?.x0.as_ref()?.len())
        }
        ElementKind::Arc { cx: Some(x), .. } => Some(x.len()),
        ElementKind::Arc { .. } => Some(layer?.arc_radius.as_ref()?.len()),
        _ => None,
    }
}

/// Record shorthand follows the leaf birth, never the public role. A
/// second source remains ambiguous even when one has no ink in a panel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Domain<T = InstanceId> {
    Other,
    One(T),
    Ambiguous,
}

// A sibling that also emits row members would receive the same layer
// edit and be merged into the same frozen selection. Require leaf addresses.
fn other_rows(el: &Element) -> bool {
    match &el.kind {
        ElementKind::Markers { .. }
        | ElementKind::Point { .. }
        | ElementKind::Custom {
            scope: crate::elements::CustomElementScope::Row,
            ..
        } => true,
        ElementKind::Text {
            text,
            position: None,
            ..
        } => !text.needs_prose() && text.as_str().is_empty(),
        _ => false,
    }
}

fn delegate(layer: &AuthoredLayer) -> Domain<&Element> {
    let mut source = None;
    let mut other = false;
    for el in authored_declarations(&layer.elements) {
        if leaf(el) {
            if source.is_some() || other {
                return Domain::Ambiguous;
            }
            source = Some(el);
        } else if other_rows(el) {
            if source.is_some() {
                return Domain::Ambiguous;
            }
            other = true;
        }
    }
    source.map_or(Domain::Other, Domain::One)
}

pub(crate) fn domain(layer: &AuthoredLayer) -> Domain {
    match delegate(layer) {
        Domain::One(el) => Domain::One(el.id.clone()),
        Domain::Other => Domain::Other,
        Domain::Ambiguous => Domain::Ambiguous,
    }
}

pub(super) fn owner<'a>(
    desc: &'a PlotDescription,
    target: &ResolvedTarget,
) -> Option<(&'a AuthoredLayer, &'a Element)> {
    match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let layer = desc.added_layers_spec()[*vec_index].as_authored()?;
            let Domain::One(el) = delegate(layer) else {
                return None;
            };
            Some((layer, el))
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
    let kind = name(el);
    let n = count(el, Some(layer)).ok_or_else(|| {
        Error::Data(match el.kind {
            ElementKind::Arc { .. } => {
                "Element::arc requires layer arc_stop or arc_sweep bindings".into()
            }
            _ => format!("{kind}_template requires layer endpoints (x0, y0, x1, y1)").into(),
        })
    })?;
    let Some(selection) = reference.selection() else {
        return Ok(None);
    };
    if reference.domain_revision() != Some(&layer.id) {
        return Err(stale_ref_error(reference));
    }
    reference.check_record_domain()?;
    let slot = match selection {
        ElementSelection::RowSlot(slot) => *slot,
        ElementSelection::RowId(id) => {
            let Some(slot) = layer.source_rows.as_ref().and_then(|rows| rows.slot(*id)) else {
                return Err(unknown_key_error(format!(
                    "{kind} row_id({id}) requires a matching bound source_rows identity"
                )));
            };
            slot
        }
        _ => {
            return Err(Error::Data(
                format!("{kind} carrier requires row_id or row_slot").into(),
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
            "{kind} {selection:?} has no original row_slot({slot}) in this source view ({n} records)"
        )));
    }
    Ok(Some(slot))
}

pub(crate) fn carrier_slot(
    layer: &AuthoredLayer,
    el: &Element,
    reference: &ElementRef,
) -> Result<usize> {
    if let Some(slot) = selected(layer, el, reference)? {
        return Ok(slot);
    }
    let kind = name(el);
    let n = count(el, Some(layer)).expect("validated record");
    if n > 1 {
        return Err(Error::Data(format!(
            "ambiguous native {kind} carrier: {n} independent records; select row_id or row_slot before choosing part"
        ).into()));
    }
    if n == 0
        || layer
            .overlay_row_mask
            .as_ref()
            .is_some_and(|mask| mask.first() != Some(&true))
    {
        return Err(Error::Data(
            format!("native {kind} carrier has no record in this source view").into(),
        ));
    }
    Ok(0)
}
