//! Portable selectors for frozen text. The recipe retains the declaration;
//! only the native layout address is needed while preparing a path.

use toml_edit::{Item, TableLike, Value};

use crate::{
    coordinates::AxisRef,
    guides::GuideTextRole,
    recipe::{
        codec::{choice, field, invalid, Codec},
        schema::{self as grammar, Schema},
    },
    scales::ScaleRef,
    Result, TextTarget,
};

choice!(GuideTextRole { Title => "title", Entry => "entry", Number => "number" });

const NAMES: &[(&str, TextTarget)] = &[
    ("title", TextTarget::Title),
    ("subtitle", TextTarget::Subtitle),
    ("caption", TextTarget::Caption),
    ("text_panel_title", TextTarget::TextPanelTitle),
    ("text_panel_body", TextTarget::TextPanelBody),
    ("value_explanation", TextTarget::ValueExplanation),
];

struct Kind {
    name: &'static str,
    fields: &'static [grammar::Field],
    read: fn(&dyn TableLike) -> Result<TextTarget>,
}

// Keep each constructor's required keys and types identical in the reader
// and schema. A bare name never has a second, table-shaped spelling.
macro_rules! kind {
    ($kind:ident($($key:ident: $ty:ty),+) => $variant:ident) => {
        Kind {
            name: stringify!($kind),
            fields: &[
                grammar::custom("kind", true, |_| grammar::literal(stringify!($kind))),
                $(grammar::mandatory::<$ty>(stringify!($key)),)+
            ],
            read: |fields| Ok(TextTarget::$variant($(field::<$ty>(fields, stringify!($key), None)?),+)),
        }
    };
}

const KINDS: &[Kind] = &[
    kind!(column_header(column: usize) => ColumnHeader),
    kind!(row_header(row: usize) => RowHeader),
    kind!(row_title(row: usize) => RowTitle),
    kind!(facet_strip(index: usize) => FacetStrip),
    kind!(axis_title(axis: AxisRef) => AxisTitle),
    kind!(tick_label(axis: AxisRef, index: usize) => TickLabel),
    kind!(minor_tick_label(axis: AxisRef, index: usize) => MinorTickLabel),
    kind!(axis_explanation(axis: AxisRef) => AxisExplanation),
    kind!(minor_tick_explanation(axis: AxisRef) => MinorTickExplanation),
    kind!(time_context(axis: AxisRef) => TimeContext),
    kind!(guide(section: usize, role: GuideTextRole, index: usize) => Guide),
    kind!(guide_explanation(section: usize) => GuideExplanation),
    kind!(guide_missing(section: usize) => GuideMissing),
    kind!(scale(scale: ScaleRef, role: GuideTextRole, index: usize) => Scale),
    kind!(scale_explanation(scale: ScaleRef) => ScaleExplanation),
    kind!(scale_combination(scale: ScaleRef) => ScaleCombination),
    kind!(panel_annotation(index: usize) => PanelAnnotation),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TextTarget", |ctx| {
        let names = grammar::choices(&NAMES.iter().map(|(name, _)| *name).collect::<Vec<_>>());
        let tables = KINDS.iter().map(|kind| {
            let record = grammar::record(ctx, kind.fields);
            if matches!(kind.name, "guide" | "scale") {
                grammar::with(
                    record,
                    serde_json::json!({
                        "if": {"properties":{"role":{"const":"title"}}},
                        "then": {"properties":{"index":{"const":0}}}
                    }),
                )
            } else {
                record
            }
        });
        grammar::one_of(std::iter::once(names).chain(tables))
    })
}

pub(super) fn read(item: &Item) -> Result<TextTarget> {
    if let Some(name) = item.as_str() {
        return NAMES
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, target)| target.clone())
            .ok_or_else(|| invalid(format!("unknown text target {name:?}")));
    }
    let name = item
        .get("kind")
        .and_then(Item::as_str)
        .ok_or_else(|| invalid("expected a text target name or a table with kind"))?;
    let kind = KINDS
        .iter()
        .find(|kind| kind.name == name)
        .ok_or_else(|| invalid(format!("unknown text target kind {name:?}")))?;
    let target = (kind.read)(grammar::record_fields(item, kind.fields)?)?;
    if matches!(
        target,
        TextTarget::Guide(_, GuideTextRole::Title, _)
            | TextTarget::Scale(_, GuideTextRole::Title, _)
    ) && item.get("index").and_then(Item::as_integer) != Some(0)
    {
        return Err(invalid("a guide title requires index 0"));
    }
    Ok(target)
}
