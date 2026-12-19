use std::sync::Arc;

use toml_edit::{InlineTable, TableLike, Value};

use crate::{
    builder::panel_themes::PanelThemes,
    layout::{PanelPath, PanelStep},
    recipe::{
        codec::{array_items, field, invalid, optional_at, table, Encode, TryEncode, Writer},
        schema::{self as grammar, Schema},
    },
    Result, Theme,
};

pub(super) type Entries = Vec<(PanelPath, Arc<Theme>)>;

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(
        ctx,
        &[
            grammar::custom("panel", true, |ctx| {
                let step = grammar::record(
                    ctx,
                    &[grammar::mandatory::<crate::layout::FacetCell>("facet")],
                );
                grammar::with(
                    grammar::array(step),
                    serde_json::json!({"minItems":1,"maxItems":1}),
                )
            }),
            grammar::mandatory::<Theme>("theme"),
        ],
    ))
}

pub(super) fn read(fields: &dyn TableLike, path: &str) -> Result<Entries> {
    let Some(item) = fields.get("panel_themes") else {
        return Ok(Vec::new());
    };
    let items = array_items(item).map_err(|e| e.with_prefix(&format!("{path}.panel_themes")))?;
    let mut seen = std::collections::HashSet::new();
    seen.try_reserve(items.len())
        .map_err(|e| invalid(format!("{path}.panel_themes: {e}")))?;
    crate::data::source::collect_source(items.enumerate().map(|(index, item)| {
        let mut read = || -> Result<_> {
            let entry = table(item, &["panel", "theme"])?;
            let panel: PanelPath = field(entry, "panel", None)?;
            if !matches!(panel.steps(), [PanelStep::Facet(_)]) {
                return Err(invalid("expected a local facet path"));
            }
            if !seen.insert(panel.clone()) {
                return Err(invalid("duplicate panel theme target"));
            }
            Ok((panel, entry))
        };
        let owner = format!("{path}.panel_themes[{index}]");
        let (panel, entry) = read().map_err(|e| e.with_prefix(&owner))?;
        let theme = optional_at(entry, &owner, "theme")?
            .ok_or_else(|| invalid(format!("{owner}.theme: missing declaration field")))?;
        Ok((panel, Arc::new(theme)))
    }))
}

pub(super) fn capture(
    fields: &mut InlineTable,
    themes: &PanelThemes,
    mut writer: Writer<'_>,
) -> Result<()> {
    let mut array = toml_edit::Array::new();
    for (index, (panel, theme)) in themes.entries().iter().enumerate() {
        crate::operation::check()?;
        for step in panel.steps() {
            if let PanelStep::Facet(cell) = step {
                cell.check_portable()
                    .map_err(|e| e.with_prefix(&format!("panel_themes[{index}].panel")))?;
            }
        }
        let mut item = InlineTable::new();
        item.insert("panel", panel.encode());
        item.insert(
            "theme",
            theme.encode_field(
                writer.as_deref_mut(),
                &format!("panel_themes[{index}].theme"),
            )?,
        );
        array.push(Value::from(item));
    }
    if !array.is_empty() {
        fields.insert("panel_themes", array.into());
    }
    Ok(())
}
