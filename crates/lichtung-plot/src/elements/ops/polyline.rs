//! A native line's connection column is independent of its representative paint.
use super::{
    authored_declarations, element_at_path, AuthoredLayer, CategoryValues, Element,
    ElementEditField, ElementKind, GroupDimension, GroupDimensionRef, GroupKey, PlotDescription,
    ResolvedTarget,
};
use crate::data::group_key::LineGroupDomain;
use std::{collections::HashSet, sync::Arc};

pub(crate) fn column(layer: &AuthoredLayer) -> Option<&CategoryValues> {
    layer.group.as_ref().or(layer.hue.as_ref())
}

pub(crate) fn rows(layer: &AuthoredLayer, el: &Element) -> usize {
    match &el.kind {
        ElementKind::Line {
            x: Some(x),
            y: Some(y),
            ..
        } => x.len().min(y.len()),
        ElementKind::Line { .. } => layer
            .x
            .as_ref()
            .zip(layer.y.as_ref())
            .map_or(0, |(x, y)| x.len().min(y.len())),
        _ => 0,
    }
}

pub(crate) fn groups(
    layer: &AuthoredLayer,
    line: Option<&Element>,
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    if layer.statistical_groups().is_some() {
        return layer.authored_group_keys();
    }
    let Some(col) = column(layer) else {
        return (Vec::new(), Vec::new());
    };
    let dimension = if layer.group.is_some() {
        GroupDimension::Group
    } else {
        GroupDimension::Hue
    };
    // Inline declarations can be shorter than the owning layer's columns.
    let n = line.map_or_else(
        || {
            authored_declarations(&layer.elements)
                .map(|el| rows(layer, el))
                .max()
                .unwrap_or(0)
        },
        |el| rows(layer, el),
    );
    let mut seen = HashSet::new();
    let keys = (0..n.min(col.len()))
        .filter(|&i| {
            layer
                .overlay_row_mask
                .as_ref()
                .is_none_or(|mask| mask.get(i) == Some(&true))
        })
        .filter_map(|i| col.key_at(i))
        .filter(|k| seen.insert(k.clone()))
        .map(GroupKey::single)
        .collect();
    (vec![dimension.into()], keys)
}

/// A mixed layer keeps its ordinary row domain; only line leaves narrow
/// (hue, group) to group. Visual groups don't introduce a row domain.
pub(crate) fn line_layer(layer: &AuthoredLayer) -> bool {
    let mut found = false;
    for el in authored_declarations(&layer.elements) {
        match el.kind {
            ElementKind::Group { .. } => {}
            ElementKind::Line { .. } => found = true,
            _ => return false,
        }
    }
    found
}

pub(crate) fn shared(layer: &AuthoredLayer) -> bool {
    layer.statistical_groups().is_some()
        || layer.group.is_none()
        || layer.hue.is_none()
        || line_layer(layer)
}

pub(crate) fn domain(layer: &AuthoredLayer) -> Option<Arc<LineGroupDomain>> {
    let field = column(layer)?.original_field();
    Some(Arc::new(LineGroupDomain {
        fields: if layer.statistical_groups().is_some() {
            [
                layer.hue.as_ref().map(CategoryValues::original_field),
                layer.group.as_ref().map(CategoryValues::original_field),
            ]
        } else if layer.group.is_some() {
            [None, Some(field)]
        } else {
            [Some(field), None]
        },
        label: None,
    }))
}

pub(super) fn owner<'a>(
    desc: &'a PlotDescription,
    target: &ResolvedTarget,
) -> Option<(&'a AuthoredLayer, Option<&'a Element>)> {
    match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let layer = desc.added_layers_spec()[*vec_index].as_authored()?;
            line_layer(layer).then_some((layer, None))
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let layer = desc.added_layers_spec()[*vec_index].as_authored()?;
            let el = element_at_path(layer, path)?;
            leaf(el).then_some((layer, Some(el)))
        }
        _ => None,
    }
}

pub(super) fn member_field(field: ElementEditField) -> bool {
    use ElementEditField as F;
    matches!(
        field,
        F::Stroke
            | F::LineColor
            | F::LineWidth
            | F::LinePattern
            | F::LineAlpha
            | F::Visible
            | F::LineCap
            | F::LineJoin
            | F::MiterLimit
    )
}

pub(crate) fn leaf(el: &Element) -> bool {
    matches!(el.kind, ElementKind::Line { .. })
}

pub(crate) fn partitions(
    n: usize,
    layer: &AuthoredLayer,
    mask: Option<&[bool]>,
) -> crate::Result<Vec<(Vec<usize>, Option<GroupKey>)>> {
    let statistical = layer.statistical_groups();
    super::grouped_indices(n, mask, |i| match statistical {
        Some(groups) => groups.key_at(i),
        None => column(layer)
            .and_then(|c| c.key_at(i))
            .map(GroupKey::single),
    })
}

pub(crate) fn extend_connection(
    layer: &AuthoredLayer,
    template: &crate::plots::ConnectionTemplate,
    horizontal: bool,
    mask: Option<&[bool]>,
    scale: Option<&crate::coordinates::AxisScale>,
    mut include: impl FnMut(f64),
) -> crate::Result<()> {
    use crate::plots::connection::ConnectionCoordinate;
    let Some(extent) = template.extrapolation(layer.axis_order, usize::from(!horizontal))? else {
        return Ok(());
    };
    let (Some(x), Some(y)) = (&layer.x, &layer.y) else {
        return Ok(());
    };
    let side = usize::from(!horizontal);
    let Some(values) = (if horizontal { x } else { y }).as_numeric() else {
        return Ok(());
    };
    let source_conv = layer.connection_sources[side].as_ref();
    for (rows, group) in partitions(x.len().min(y.len()), layer, mask)? {
        let mut previous = None;
        for row in rows {
            if !crate::input::axis_value_present(x, row)
                || !crate::input::axis_value_present(y, row)
            {
                previous = None;
                continue;
            }
            let display = values.get(row).flatten().expect("present line value");
            let coord = match source_conv {
                Some((src_col, converter)) => {
                    if let Some(source) = src_col.get(row).flatten().filter(|v| v.is_finite()) {
                        ConnectionCoordinate::converted_numeric(display, source, converter)
                    } else {
                        ConnectionCoordinate::numeric(display)
                    }
                }
                None => ConnectionCoordinate::numeric(display),
            };
            if let Some((start, from)) = previous {
                extent
                    .include(from, coord, scale, &mut include)
                    .map_err(|error| {
                        error.with_prefix(&format!("line group {group:?} segment {start}->{row}"))
                    })?;
            }
            previous = Some((row, coord));
        }
    }
    Ok(())
}
