//! A merged-row note belongs to its original row key within one Heatmap.
//! Neither the display alias nor the row's current position is an address.

use std::collections::HashSet;

use toml_edit::{Array, InlineTable, TableLike, Value};

use crate::{
    recipe::{
        codec::{field, invalid, Codec},
        schema::{self as grammar, Schema},
    },
    spec::HeatmapNullRowAnnotation,
    Result,
};

use super::{layers::ordered, PlotDescription, ProseStyle};

pub(super) const FIELD: &str = "heatmap_null_row_annotations";
const ROW: &[grammar::Field] = &[
    grammar::custom("row", true, |_| {
        serde_json::json!({
            "type": "string", "pattern": r"^\S(?:.*\S)?$", "not":{"pattern":r"[\u0000-\u001F\u007F-\u009F]"}
        })
    }),
    grammar::mandatory::<ProseStyle>("text"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("NullRowStyles", |ctx| {
        grammar::array(grammar::record(ctx, ROW))
    })
}

pub(super) fn capture(rows: &[HeatmapNullRowAnnotation], fields: &mut InlineTable) -> Result<()> {
    let mut seen = HashSet::new();
    let mut requests = Array::new();
    for (index, note) in rows.iter().enumerate() {
        let row = note.row_label();
        if !seen.insert(row) {
            return Err(invalid(format!("{FIELD}[{index}]: duplicate row {row:?}")));
        }
        let mut request = InlineTable::new();
        ProseStyle::insert(&mut request, "text", note.content())
            .map_err(|e| e.with_prefix(&format!("{FIELD}[{index}] ({row:?})")))?;
        if !request.is_empty() {
            request.insert("row", row.into());
            requests.push(Value::from(request));
        }
    }
    if !requests.is_empty() {
        fields.insert(FIELD, requests.into());
    }
    Ok(())
}

pub(super) fn project(source: &dyn TableLike, target: &mut InlineTable) -> Result<()> {
    let rows = ordered(source, FIELD, |item| {
        HeatmapNullRowAnnotation::decode(item, None)
    })?;
    capture(&rows, target)
}

pub(super) struct NullRows(Vec<(String, ProseStyle)>);

impl NullRows {
    pub(super) fn read(fields: &dyn TableLike) -> Result<Self> {
        let mut seen = HashSet::new();
        ordered(fields, FIELD, |item| {
            let fields = grammar::record_fields(item, ROW)?;
            let row: String = field(fields, "row", None)?;
            HeatmapNullRowAnnotation::validate_row_label(&row)?;
            if !seen.insert(row.clone()) {
                return Err(invalid(format!("duplicate row {row:?}")));
            }
            Ok((row, field(fields, "text", None)?))
        })
        .map(Self)
    }

    pub(super) fn apply(self, plot: &mut PlotDescription) -> Result<()> {
        for (index, (row, style)) in self.0.into_iter().enumerate() {
            let path = format!("{FIELD}[{index}] ({row:?})");
            if !plot.primary_present_spec() {
                return Err(invalid(format!("{path}: missing Heatmap primary")));
            }
            let payload = plot.payload_mut();
            let mut matches = payload
                .heatmap_null_row_annotations
                .iter_mut()
                .filter(|note| note.row_label() == row);
            let note = matches
                .next()
                .ok_or_else(|| invalid(format!("{path}: missing row annotation")))?;
            if matches.next().is_some() {
                return Err(invalid(format!("{path}: ambiguous row annotation")));
            }
            style.apply_with_fallback(
                note.content_mut(),
                &format!("{path}.text"),
                payload.text_layouts.null_row.as_ref(),
            )?;
        }
        Ok(())
    }
}
