//! JSON projection of accepted geometry. Semantic references use the same
//! portable values as native recipe declarations.

use serde_json::{json, Value};

use crate::{
    layout::{GridCellReport, GridCellState, InkExtent, LayoutNode, LayoutReport, PanelSlot, Rect},
    recipe::codec::{json_value, Encode},
    Result,
};

fn encoded(value: &impl Encode) -> Value {
    json_value(value.encode())
}

fn ink(extent: InkExtent) -> Value {
    match extent {
        InkExtent::Empty => json!({"kind":"empty"}),
        InkExtent::Unknown => json!({"kind":"unknown"}),
        InkExtent::Bounds(rect) => json!({"kind":"bounds","bounds":encoded(&rect)}),
    }
}

fn rects(rects: &[Rect]) -> Vec<Value> {
    rects.iter().map(encoded).collect()
}

fn node(node: &LayoutNode) -> Value {
    let mut out = json!({
        "owner": encoded(node.owner()),
        "role": encoded(&node.role()),
        "allocated": encoded(&node.allocated()),
        "measured": node.measured(),
        "ink": ink(node.ink()),
        "clips": rects(node.clips()),
        "rect_ref": node.rect_ref().map(encoded),
        "children": node.children().iter().map(self::node).collect::<Vec<_>>(),
    });
    if let Some(tag) = node.panel_tag() {
        out["panel_tag"] = json!(tag.as_str());
    }
    out
}

fn slot(slot: &PanelSlot) -> Value {
    json!({
        "name": slot.name(),
        "row": slot.row(),
        "column": slot.column(),
        "row_span": slot.row_span(),
        "column_span": slot.column_span(),
        "is_filled": slot.is_filled(),
        "reservation": slot.reservation(),
    })
}

fn cell(cell: &GridCellReport) -> Value {
    let state = match cell.state() {
        GridCellState::Empty => "empty",
        GridCellState::Filled => "filled",
        GridCellState::Reserved => "reserved",
        GridCellState::Vacant => "vacant",
        GridCellState::Covered => "covered",
    };
    json!({
        "row": cell.row(),
        "column": cell.column(),
        "state": state,
        "anchor": cell.anchor(),
        "slot": cell.slot().map(slot),
        "allocated": encoded(&cell.allocated()),
    })
}

fn label_reference(reference: &crate::elements::ElementRef) -> Value {
    use crate::elements::ElementSelection;
    let mut selector = json!({"panel":encoded(reference.panel()),"role":reference.role().as_str()});
    if let Some(slot) = reference.layer_slot() {
        selector["layer"] = encoded(&slot);
    }
    match reference.selection() {
        Some(ElementSelection::RowSlot(slot)) => selector["row_slot"] = json!(slot),
        Some(ElementSelection::RowId(id)) => selector["row_id"] = json!(id),
        _ => {}
    }
    selector
}

fn label_repel(report: &super::LabelRepelReport) -> Result<Value> {
    use super::LabelHideReason;
    let reason = report.hide_reason().map(|reason| match reason {
        LabelHideReason::Visibility => "visibility",
        LabelHideReason::OverlapLimit => "overlap_limit",
        LabelHideReason::UnresolvedConflict => "unresolved_conflict",
    });
    let conflicts = crate::data::source::collect_source(report.conflicts().iter().map(|c| {
        Ok(json!({
            "reference":c.reference().map(label_reference),
            "obstacle_rect":encoded(&c.obstacle_rect()),
            "overlap":encoded(&c.overlap()),
        }))
    }))?;
    Ok(json!({
        "reference":label_reference(report.reference()),
        "panel":encoded(report.panel()),
        "anchor":report.anchor(),
        "box_rect":report.box_rect().as_ref().map(encoded),
        "offset":report.offset(),
        "leader":report.leader().map(|p|json_value(crate::builder::recipe::overrides::encode_path2d(p))),
        "hidden":report.hidden(),"hide_reason":reason,"conflicts":conflicts,
    }))
}

impl LayoutReport {
    /// Serialize the actual accepted geometry as indented JSON. Rectangular
    /// and paint references use the corresponding portable Recipe structure.
    /// Unknown ink and definitely empty ink have distinct kinds.
    pub fn to_json(&self) -> Result<String> {
        crate::operation::checkpoint()?;
        let [left, right, top, bottom] = self.root_padding();
        let mut value = json!({
            "viewport": encoded(&self.viewport()),
            "root_padding": {"left":left,"right":right,"top":top,"bottom":bottom},
            "nodes": self.nodes().iter().map(node).collect::<Vec<_>>(),
            "grid_cells": self.grid_cells().iter().map(cell).collect::<Vec<_>>(),
            "paint_order": self.paint_order().iter().map(|batch| json!({
                "reference":encoded(batch.reference()),
                "ink":ink(batch.ink()),
                "clips":rects(batch.clips()),
            })).collect::<Vec<_>>(),
            "boundaries": self.boundaries().iter().map(encoded).collect::<Vec<_>>(),
        });
        crate::operation::checkpoint()?;
        if !self.label_repels().is_empty() {
            value["label_repels"] = Value::Array(crate::data::source::collect_source(
                self.label_repels().iter().map(label_repel),
            )?);
        }
        if !self.axis_collections().is_empty() {
            use crate::layout::AxisCollectionKind;
            value["axis_collections"] = Value::Array(crate::data::source::collect_source(
                self.axis_collections().iter().map(|group| {
                    crate::operation::checkpoint()?;
                    let members = crate::data::source::collect_source(group.members().iter().map(
                        |member| {
                            crate::operation::check()?;
                            Ok(encoded(member))
                        },
                    ))?;
                    Ok(json!({
                        "axis": encoded(group.axis()),
                        "kind": match group.kind() {
                            AxisCollectionKind::Ticks => "ticks",
                            AxisCollectionKind::Title => "title",
                        },
                        "owner": encoded(group.owner()),
                        "members": members,
                    }))
                }),
            )?);
        }
        serde_json::to_string_pretty(&value)
            .map_err(|error| crate::Error::Render(format!("layout report JSON: {error}").into()))
    }
}
