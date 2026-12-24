//! Membership proofs for a fresh projection of the same regional recipe.
//! Both the mount and its layers have new births.
use super::{
    element_at_path, group_key_columns, path_text, polyline, AuthoredLayer, CategoryValues,
    ElementSelection, LayerSlot, PlotDescription,
};
use crate::data::{DataSourceInfo, SourceRows};

#[derive(Default)]
struct Domain<'a> {
    ids: Option<&'a SourceRows>,
    slots: Option<&'a [usize]>,
    count: usize,
    groups: [Option<&'a CategoryValues>; 3],
}

impl<'a> Domain<'a> {
    fn scientific(plot: &'a PlotDescription) -> Self {
        Self {
            ids: plot.source_row_map(),
            slots: plot.payload.panel_rows.as_ref().map(|p| p.slots.as_ref()),
            count: plot.row_count(),
            groups: group_key_columns(plot),
        }
    }

    // A recipe may supply its own IDs on any layer, including a marker
    // leaf. Only the effective binding of the selected declaration matters.
    fn at(plot: &'a PlotDescription, slot: LayerSlot, path: &[usize]) -> Option<Self> {
        let LayerSlot::Added(slot) = slot else {
            return Some(Self::scientific(plot));
        };
        let p = &plot.payload;
        if let Some(entry) = p.added_layers.iter().find(|entry| entry.slot == slot) {
            if let Some(sci) = entry.as_scientific() {
                return Some(Self::scientific(&sci.source));
            }
            let layer = entry.as_authored()?;
            let marker = layer.markers_at_path(path);
            let ids = if path.is_empty() {
                layer
                    .source_rows
                    .as_ref()
                    .or_else(|| layer.single_markers()?.2)
            } else {
                marker
                    .and_then(|(_, _, ids)| ids)
                    .or(layer.source_rows.as_ref())
            };
            return Some(Self {
                ids,
                count: marker.map_or_else(|| layer.row_count().unwrap_or(0), |(x, _, _)| x.len()),
                groups: authored_groups(plot, layer, path)?,
                ..Self::default()
            });
        }
        let (count, series) = if let Some(i) = p.point_layer_slots.iter().position(|&s| s == slot) {
            (p.point_layers[i].x_values().len(), None)
        } else {
            let i = p.bar_point_layer_slots.iter().position(|&s| s == slot)?;
            let layer = &p.bar_point_layers[i];
            (layer.values().len(), layer.series_values())
        };
        Some(Self {
            count,
            groups: [None, None, series],
            ..Self::default()
        })
    }

    fn same_slots(&self, next: &Self) -> bool {
        self.count == next.count
            && self.slots == next.slots
            && match (self.ids, next.ids) {
                (None, None) => true,
                (Some(a), Some(b)) => a.get_source() == b.get_source() && a == b,
                _ => false,
            }
    }

    fn same_groups(&self, next: &Self) -> bool {
        self.groups
            .iter()
            .zip(next.groups)
            .all(|(a, b)| match (a, b) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.original_field() == b.original_field()
                        && same_field(a.get_source(), b.get_source())
                }
                _ => false,
            })
    }
}

// A repeated label borrows the carrier's connection domain. A native
// polyline with an explicit Group uses Hue only as paint.
fn authored_groups<'a>(
    plot: &'a PlotDescription,
    layer: &'a AuthoredLayer,
    path: &[usize],
) -> Option<[Option<&'a CategoryValues>; 3]> {
    if layer.stat.is_some() {
        return Some([layer.hue.as_ref(), layer.group.as_ref(), None]);
    }
    let leaf = element_at_path(layer, path);
    let label = if path.is_empty() {
        path_text::label(layer)
    } else {
        leaf.filter(|el| path_text::repeated(el))
    };
    let line = if let Some(label) = label {
        if let Some(source) = path_text::line_source(plot, label) {
            return Some(group_key_columns(source));
        }
        path_text::native_line(plot, label)?.layer
    } else if leaf.map_or_else(|| polyline::line_layer(layer), polyline::leaf) {
        layer
    } else {
        return Some([layer.hue.as_ref(), layer.group.as_ref(), None]);
    };
    Some(if let Some(group) = &line.group {
        [None, Some(group), None]
    } else {
        [line.hue.as_ref(), None, None]
    })
}

// Recapture can renew a batch without changing the original key namespace.
// Conversely two columns of one table may contain exactly the same integers.
fn same_field(a: &DataSourceInfo, b: &DataSourceInfo) -> bool {
    a.reference().same_source(b.reference())
        && a.generation() == b.generation()
        && match (a.selected_keys(), b.selected_keys()) {
            (Some(x), Some(y)) => x == y,
            (None, None) => {
                a.selected_indices() == b.selected_indices() && a.selector() == b.selector()
            }
            _ => false,
        }
}

pub(crate) fn retained(
    previous: &PlotDescription,
    current: &PlotDescription,
    slot: LayerSlot,
    path: &[usize],
    selection: &ElementSelection,
) -> bool {
    let (Some(old), Some(new)) = (
        Domain::at(previous, slot, path),
        Domain::at(current, slot, path),
    ) else {
        return false;
    };
    match selection {
        ElementSelection::RowId(id) => old.ids.zip(new.ids).is_some_and(|(a, b)| {
            same_field(a.get_source(), b.get_source()) && b.slot(*id).is_some()
        }),
        ElementSelection::RowSlot(_) => old.same_slots(&new),
        ElementSelection::Group(_) => old.same_groups(&new),
        ElementSelection::Member(_) => old.same_slots(&new) && old.same_groups(&new),
    }
}
