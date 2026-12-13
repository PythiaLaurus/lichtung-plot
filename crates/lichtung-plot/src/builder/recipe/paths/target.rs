//! Portable selectors for frozen text. The recipe retains the declaration;
//! element identities come only from the selected frozen scene.

use toml_edit::{Item, TableLike, Value};

use crate::{
    composition::recipe::{drawn_selector_schema, read_drawn_selector},
    coordinates::AxisRef,
    elements::{DrawnSelector, Path2D},
    guides::GuideTextRole,
    layout::PanelPath,
    recipe::{
        codec::{choice, field, invalid, Codec},
        schema::{self as grammar, Schema},
    },
    scales::ScaleRef,
    text::OutlineSpace,
    Output, Result, TextTarget,
};

pub(super) enum Target {
    Layout(TextTarget),
    Element(DrawnSelector),
}

impl Target {
    pub(super) fn outline(
        &self,
        output: &Output,
        panel: Option<&PanelPath>,
        space: OutlineSpace,
    ) -> Result<Path2D> {
        match self {
            Self::Layout(target) => output.read_text_outline(target, panel, space),
            Self::Element(selector) => {
                let canonical = panel
                    .map(|p| output.layout_report()?.canonical_panel(p))
                    .transpose()?;
                let registry = output
                    .scene()
                    .drawn_registry()
                    .ok_or_else(|| invalid("output has no native element declarations"))?;
                registry
                    .text_reference(selector, canonical.as_ref())
                    .and_then(|reference| {
                        output.read_text_outline(&TextTarget::Element(reference), panel, space)
                    })
                    .map_err(|e| e.with_prefix("target.selector"))
            }
        }
    }
}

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
    read: fn(&dyn TableLike) -> Result<Target>,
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
            read: |fields| Ok(Target::Layout(TextTarget::$variant($(field::<$ty>(fields, stringify!($key), None)?),+))),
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
    Kind {
        name: "element",
        fields: &[
            grammar::custom("kind", true, |_| grammar::literal("element")),
            grammar::custom("selector", true, |ctx| {
                grammar::with(drawn_selector_schema(ctx), grammar::forbidden(&["panel"]))
            }),
        ],
        read: |fields| {
            let item = fields
                .get("selector")
                .ok_or_else(|| invalid("missing element selector"))?;
            if item.get("panel").is_some() {
                return Err(invalid("selector.panel: set panel only on text_outline"));
            }
            read_drawn_selector(item)
                .map(Target::Element)
                .map_err(|e| e.with_prefix("selector"))
        },
    },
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

pub(super) fn read(item: &Item) -> Result<Target> {
    if let Some(name) = item.as_str() {
        return NAMES
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, target)| Target::Layout(target.clone()))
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
        Target::Layout(
            TextTarget::Guide(_, GuideTextRole::Title, _)
                | TextTarget::Scale(_, GuideTextRole::Title, _)
        )
    ) && item.get("index").and_then(Item::as_integer) != Some(0)
    {
        return Err(invalid("a guide title requires index 0"));
    }
    Ok(target)
}
