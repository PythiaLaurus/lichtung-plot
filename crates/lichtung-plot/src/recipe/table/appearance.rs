//! Appearance declarations shared by body anchors, headers and axis rules.
use super::{grammar, Codec, InlineTable, Item, Result, Schema, Value};
use crate::{
    builder::recipe::overrides::{decode_paint, decode_stroke, encode_paint, encode_stroke},
    layout::Insets,
    plots::{CellSide, CellStyle},
    style::StyleOverride,
    text::TextAlignment,
    theme::TextTheme,
};

const SIDES: [(&str, CellSide); 4] = [
    ("top", CellSide::Top),
    ("right", CellSide::Right),
    ("bottom", CellSide::Bottom),
    ("left", CellSide::Left),
];

pub(super) fn has_edges(style: &CellStyle) -> bool {
    SIDES
        .iter()
        .any(|(_, side)| !matches!(style.get_edge(*side), StyleOverride::Inherited))
}

fn paint(ctx: &mut Schema) -> serde_json::Value {
    grammar::any_of([
        ctx.reference::<crate::Color>(),
        serde_json::json!({"type":"object","required":["kind"],"properties":{"kind":{"enum":["solid","linear","radial","hatch","tile"]}}}),
    ])
}

fn stroke(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("CellStroke", |ctx| {
        grammar::any_of([
            grammar::literal(false),
            grammar::record(
                ctx,
                &[
                    grammar::custom("paint", true, paint),
                    grammar::mandatory::<f64>("width"),
                    grammar::optional::<crate::style::LinePattern>("pattern"),
                    grammar::optional::<String>("cap"),
                    grammar::optional::<String>("join"),
                    grammar::optional::<f64>("miter_limit"),
                    grammar::custom("space", false, |_| grammar::choices(&["screen", "local"])),
                ],
            ),
        ])
    })
}
const STYLE: &[grammar::Field] = &[
    grammar::optional::<TextTheme>("text_style"),
    grammar::optional::<TextAlignment>("alignment"),
    grammar::optional::<Insets>("padding"),
    grammar::custom("fill", false, |ctx| {
        grammar::any_of([grammar::literal(false), paint(ctx)])
    }),
    grammar::custom("top", false, stroke),
    grammar::custom("right", false, stroke),
    grammar::custom("bottom", false, stroke),
    grammar::custom("left", false, stroke),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("CellStyle", |ctx| grammar::record(ctx, STYLE))
}

fn put_override<T>(
    fields: &mut InlineTable,
    key: &str,
    value: &StyleOverride<T>,
    encode: fn(&T) -> Result<Value>,
) -> Result<()> {
    let item = match value {
        StyleOverride::Inherited => return Ok(()),
        StyleOverride::Disabled => false.into(),
        StyleOverride::Set(value) => encode(value)?,
    };
    fields.insert(key, item);
    Ok(())
}

fn read_override<T>(item: &Item, decode: fn(&Item) -> Result<T>) -> Result<StyleOverride<T>> {
    if item.as_bool() == Some(false) {
        Ok(StyleOverride::Disabled)
    } else {
        decode(item).map(StyleOverride::Set)
    }
}

pub(super) fn encode(style: &CellStyle) -> Result<Value> {
    let mut fields = InlineTable::new();
    if let Some(text) = style.get_text_style() {
        fields.insert("text_style", text.encode());
    }
    if let Some(align) = style.get_alignment() {
        fields.insert("alignment", align.encode());
    }
    if let Some(padding) = style.get_padding() {
        fields.insert("padding", padding.encode());
    }
    put_override(&mut fields, "fill", style.get_fill(), encode_paint)?;
    for (name, side) in SIDES {
        put_override(&mut fields, name, style.get_edge(side), encode_stroke)?;
    }
    Ok(fields.into())
}

pub(super) fn read(item: &Item) -> Result<CellStyle> {
    let fields = grammar::record_fields(item, STYLE)?;
    let mut style = CellStyle::new();
    if let Some(text) = fields.get("text_style") {
        style = style.text_style(TextTheme::decode(text, None)?);
    }
    if let Some(align) = fields.get("alignment") {
        style = style.alignment(TextAlignment::decode(align, None)?);
    }
    if let Some(padding) = fields.get("padding") {
        style = style.padding(Insets::decode(padding, None)?);
    }
    if let Some(fill) = fields.get("fill") {
        style = style.fill(read_override(fill, decode_paint)?);
    }
    for (name, side) in SIDES {
        if let Some(edge) = fields.get(name) {
            style = style.edge(side, read_override(edge, decode_stroke)?);
        }
    }
    style.validate()?;
    Ok(style)
}
