//! Appearance declarations shared by body anchors, headers and axis rules.
use super::{grammar, Codec, Encode, InlineTable, Item, Result, Schema, TryEncode, Value, Writer};
use crate::{
    layout::Insets,
    plots::{CellSide, CellStyle},
    recipe::codec::{decode_override, put_override},
    style::{Paint, Stroke, StyleOverride},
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

const STYLE: &[grammar::Field] = &[
    grammar::optional::<TextTheme>("text_style"),
    grammar::optional::<TextAlignment>("alignment"),
    grammar::optional::<Insets>("padding"),
    grammar::optional::<Option<Paint>>("fill"),
    grammar::optional::<Option<Stroke>>("top"),
    grammar::optional::<Option<Stroke>>("right"),
    grammar::optional::<Option<Stroke>>("bottom"),
    grammar::optional::<Option<Stroke>>("left"),
];

impl TryEncode for CellStyle {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(text) = self.get_text_style() {
            fields.insert("text_style", text.encode());
        }
        if let Some(align) = self.get_alignment() {
            fields.insert("alignment", align.encode());
        }
        if let Some(padding) = self.get_padding() {
            fields.insert("padding", padding.encode());
        }
        put_override(&mut fields, "fill", self.get_fill(), writer.as_deref_mut())?;
        for (name, side) in SIDES {
            put_override(
                &mut fields,
                name,
                self.get_edge(side),
                writer.as_deref_mut(),
            )?;
        }
        Ok(fields.into())
    }
}

impl Codec for CellStyle {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, STYLE)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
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
            style = style.fill(decode_override::<Paint>(fill)?);
        }
        for (name, side) in SIDES {
            if let Some(edge) = fields.get(name) {
                style = style.edge(side, decode_override::<Stroke>(edge)?);
            }
        }
        style.validate()?;
        Ok(style)
    }
}
