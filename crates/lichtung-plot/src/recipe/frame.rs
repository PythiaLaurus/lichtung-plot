//! The selected block's optional measured background travels with TextLayout.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    layout::Insets,
    recipe::{
        codec::{
            choice, decode_override, invalid, put_override, table, Codec, Encode, TryEncode, Writer,
        },
        schema::{self as grammar, Schema},
    },
    style::{Paint, Stroke},
    text::{TextFrame, TextFrameShape},
    Result,
};

choice!(TextFrameShape {
    Square => "square",
    Round => "round",
    Pill => "pill",
});

impl TryEncode for TextFrame {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("shape", self.get_shape().encode());
        if let Some(radius) = self.get_radius_px() {
            fields.insert("radius_px", radius.encode());
        }
        if let Some(padding) = self.get_padding() {
            padding
                .validate_em_px()
                .map_err(|e| e.with_prefix("padding"))?;
            fields.insert("padding", padding.encode());
        }
        put_override(&mut fields, "fill", self.get_fill(), writer.as_deref_mut())?;
        put_override(&mut fields, "stroke", self.get_stroke(), writer)?;
        Ok(fields.into())
    }
}

impl Codec for TextFrame {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let shape = ctx.reference::<TextFrameShape>();
        let padding = ctx.reference::<Insets>();
        let fill = ctx.reference::<Paint>();
        let stroke = ctx.reference::<Stroke>();
        grammar::with(
            grammar::object(
                [
                    ("shape", shape),
                    (
                        "radius_px",
                        serde_json::json!({ "type": "number", "minimum": 0.0 }),
                    ),
                    ("padding", padding),
                    ("fill", grammar::any_of([grammar::literal(false), fill])),
                    ("stroke", grammar::any_of([grammar::literal(false), stroke])),
                ],
                &[],
            ),
            serde_json::json!({
                "if": {
                    "properties": { "shape": { "const": "round" } },
                    "required": ["shape"]
                },
                "then": { "required": ["radius_px"] },
                "else": { "properties": { "radius_px": false } }
            }),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["shape", "radius_px", "padding", "fill", "stroke"])?;
        let shape = match fields.get("shape") {
            Some(value) => {
                TextFrameShape::decode(value, None).map_err(|e| e.with_prefix("shape"))?
            }
            None => TextFrameShape::Square,
        };
        let mut frame = match (shape, fields.get("radius_px")) {
            (TextFrameShape::Round, Some(radius)) => f64::decode(radius, None)
                .and_then(TextFrame::round)
                .map_err(|e| e.with_prefix("radius_px"))?,
            (TextFrameShape::Round, None) => {
                return Err(invalid("round text frame requires radius_px"))
            }
            (_, Some(_)) => return Err(invalid("radius_px is only valid for a round text frame")),
            (TextFrameShape::Square, None) => TextFrame::square(),
            (TextFrameShape::Pill, None) => TextFrame::pill(),
        };
        if let Some(value) = fields.get("padding") {
            let padding = Insets::decode(value, None).map_err(|e| e.with_prefix("padding"))?;
            padding
                .validate_em_px()
                .map_err(|e| e.with_prefix("padding"))?;
            frame = frame.padding(padding);
        }
        if let Some(value) = fields.get("fill") {
            frame = frame.fill(decode_override::<Paint>(value).map_err(|e| e.with_prefix("fill"))?);
        }
        if let Some(value) = fields.get("stroke") {
            frame = frame
                .stroke(decode_override::<Stroke>(value).map_err(|e| e.with_prefix("stroke"))?);
        }
        Ok(frame)
    }
}
