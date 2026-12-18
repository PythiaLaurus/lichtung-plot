//! A symbol is an ordered, nonempty sequence, including transparent parts.
use super::{nonempty, optional};
use crate::{
    composition::{ObjectFit, ObjectPosition},
    guides::{
        symbol::{KeySpec, SymbolPart},
        KeySize, LegendSymbol,
    },
    recipe::{
        boxes,
        codec::{
            decode_override, field, invalid, put_override, try_array, Codec, Encode, TryEncode,
            Writer,
        },
        schema::{self as g, Schema},
    },
    style::{LinePattern, PointShape, StyleOverride},
    theme::{OutlineTheme, PointOutlineTheme},
    Color, Result,
};
use toml_edit::{InlineTable, Item, Value};

impl Encode for KeySize {
    fn encode(&self) -> Value {
        match self {
            Self::Native => "native".into(),
            Self::Intrinsic => "intrinsic".into(),
            Self::Explicit { width, height } => crate::recipe::codec::array(&[*width, *height]),
        }
    }
}
impl Codec for KeySize {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        g::one_of([
            g::choices(&["native", "intrinsic"]),
            g::pair(g::with(
                ctx.reference::<f64>(),
                serde_json::json!({"exclusiveMinimum":0}),
            )),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("native") => Ok(Self::Native),
            Some("intrinsic") => Ok(Self::Intrinsic),
            _ => {
                let [width, height] = super::pair(item)?;
                Self::explicit(width, height)
            }
        }
    }
}

const POINT: &[g::Field] = &[
    g::custom("kind", true, |_| g::literal("point")),
    g::optional::<Color>("color"),
    g::optional::<PointShape>("shape"),
    g::optional::<u32>("radius"),
    g::optional::<Option<PointOutlineTheme>>("outline"),
];
const LINE: &[g::Field] = &[
    g::custom("kind", true, |_| g::literal("line")),
    g::optional::<Color>("color"),
    g::optional::<f32>("width"),
    g::optional::<LinePattern>("pattern"),
];
const FILL: &[g::Field] = &[
    g::custom("kind", true, |_| g::literal("fill")),
    g::optional::<Color>("color"),
    g::optional::<Option<OutlineTheme>>("outline"),
];
const IMAGE: &[g::Field] = &[
    g::custom("kind", true, |_| g::literal("image")),
    g::optional::<ObjectFit>("fit"),
    g::optional::<ObjectPosition>("position"),
    g::optional::<KeySize>("key_size"),
];
const ASSET: g::Field = g::custom("asset", true, |ctx| {
    g::any_of([
        serde_json::json!({"type":"string","minLength":1}),
        crate::recipe::keys::object_reference_schema(ctx),
    ])
});

fn image_fields(style: bool) -> Vec<g::Field> {
    let mut fields = IMAGE.to_vec();
    if !style {
        fields.push(ASSET);
    }
    fields
}

fn part_schema(ctx: &mut Schema, style: bool) -> serde_json::Value {
    g::one_of([
        g::record(ctx, POINT),
        g::record(ctx, LINE),
        g::record(ctx, FILL),
        g::record(ctx, &image_fields(style)),
    ])
}

fn decode_part(item: &Item, style: bool) -> Result<SymbolPart> {
    let symbol = match item.get("kind").and_then(Item::as_str) {
        Some("point") => {
            let t = g::record_fields(item, POINT)?;
            let mut symbol = LegendSymbol::point(optional::<Color>(t, "color")?);
            if let Some(shape) = optional(t, "shape")? {
                symbol = symbol.shape(shape)?;
            }
            if let Some(radius) = optional(t, "radius")? {
                symbol = symbol.radius(radius)?;
            }
            if let Some(outline) = t.get("outline") {
                symbol = symbol.point_outline(decode_override::<PointOutlineTheme>(outline)?)?;
            }
            symbol
        }
        Some("line") => {
            let t = g::record_fields(item, LINE)?;
            let mut symbol = LegendSymbol::line(optional::<Color>(t, "color")?);
            if let Some(width) = optional(t, "width")? {
                symbol = symbol.width(width)?;
            }
            if let Some(pattern) = optional(t, "pattern")? {
                symbol = symbol.pattern(pattern)?;
            }
            symbol
        }
        Some("fill") => {
            let t = g::record_fields(item, FILL)?;
            // A literal fill normally starts disabled, but capture writes
            // false for Disabled. Omission always means inheritance.
            let outline = t
                .get("outline")
                .map(decode_override::<OutlineTheme>)
                .transpose()?
                .unwrap_or(StyleOverride::Inherited);
            LegendSymbol::fill(optional::<Color>(t, "color")?).fill_outline(outline)?
        }
        Some("image") => {
            let t = g::record_fields(item, &image_fields(style))?;
            let defaults = KeySpec::new();
            let key = KeySpec {
                fit: field(t, "fit", Some(defaults.fit))?,
                position: field(t, "position", Some(defaults.position))?,
                key_size: field(t, "key_size", Some(defaults.key_size))?,
            };
            let image = if style {
                crate::guides::symbol::ImagePart::pending(key)
            } else {
                boxes::image(
                    t.get("asset")
                        .ok_or_else(|| invalid("missing legend image asset"))?,
                    key,
                )?
            };
            return Ok(SymbolPart::Image(image));
        }
        _ => {
            return Err(invalid(
                "legend symbol kind must be point, line, fill or image",
            ))
        }
    };
    Ok(symbol.0.into_iter().next().expect("one native part"))
}

fn encode_part(part: &SymbolPart, writer: Writer<'_>, style: bool) -> Result<Value> {
    let mut t = InlineTable::new();
    let color = match part {
        SymbolPart::Point {
            color,
            shape,
            radius,
            outline,
        } => {
            t.insert("kind", "point".into());
            if let Some(shape) = shape {
                t.insert("shape", shape.encode());
            }
            if let Some(radius) = radius {
                t.insert("radius", radius.encode());
            }
            put_override(&mut t, "outline", outline, writer)?;
            *color
        }
        SymbolPart::Line {
            color,
            width,
            pattern,
        } => {
            t.insert("kind", "line".into());
            if let Some(width) = width {
                t.insert("width", width.encode());
            }
            if let Some(pattern) = pattern {
                t.insert("pattern", pattern.encode_field(writer, "pattern")?);
            }
            *color
        }
        SymbolPart::Fill { color, outline } => {
            t.insert("kind", "fill".into());
            put_override(&mut t, "outline", outline, writer)?;
            *color
        }
        SymbolPart::Image(image) => {
            t.insert("kind", "image".into());
            t.insert("fit", image.key.fit.encode());
            t.insert("position", image.key.position.encode());
            t.insert("key_size", image.key.key_size.encode());
            if !style {
                let input = image.input()?;
                let owner = writer.ok_or_else(|| invalid("image requires a full guide owner"))?;
                let asset = if let Some(origin) = &input.origin {
                    owner.content_reference(origin, "asset", "asset")?
                } else if let Some(path) = input.asset.source_path() {
                    path.to_str()
                        .ok_or_else(|| invalid("image paths require valid Unicode"))?
                        .into()
                } else {
                    owner.independent("asset")
                };
                t.insert("asset", asset);
            }
            None
        }
        SymbolPart::Build(_) => {
            return Err(invalid("LegendSymbol::build callback cannot be serialized"))
        }
    };
    if let Some(color) = color {
        t.insert("color", color.encode());
    }
    Ok(t.into())
}

impl Codec for SymbolPart {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        part_schema(ctx, false)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        decode_part(item, false)
    }
}
impl TryEncode for SymbolPart {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        encode_part(self, writer, false)
    }
}
impl Codec for LegendSymbol {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        nonempty(ctx.reference::<SymbolPart>())
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let parts = Vec::<SymbolPart>::decode(item, None)?;
        if parts.is_empty() {
            return Err(invalid("a legend symbol requires at least one part"));
        }
        Ok(Self(parts))
    }
}
impl TryEncode for LegendSymbol {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        try_array(&self.0, writer)
    }
}

pub(super) struct SymbolStyle(pub(super) Vec<SymbolPart>);
impl Codec for SymbolStyle {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        nonempty(part_schema(ctx, true))
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let parts = crate::recipe::codec::array_items(item)?
            .enumerate()
            .map(|(i, part)| {
                crate::operation::check()?;
                decode_part(part, true).map_err(|e| e.with_prefix(&format!("[{i}]")))
            })
            .collect::<Result<Vec<_>>>()?;
        if parts.is_empty() {
            return Err(invalid("missing legend symbol style parts"));
        }
        Ok(Self(parts))
    }
}
impl SymbolStyle {
    pub(super) fn capture(symbol: &LegendSymbol) -> Result<Value> {
        symbol
            .0
            .iter()
            .enumerate()
            .map(|(i, part)| {
                crate::operation::check()?;
                encode_part(part, None, true).map_err(|e| e.with_prefix(&format!("[{i}]")))
            })
            .collect::<Result<toml_edit::Array>>()
            .map(Value::from)
    }

    pub(super) fn apply(self, target: &mut LegendSymbol) -> Result<()> {
        if target.0.len() != self.0.len() {
            return Err(invalid("incompatible legend symbol part count"));
        }
        for (i, (part, role)) in self.0.into_iter().zip(&mut target.0).enumerate() {
            crate::operation::check()?;
            if std::mem::discriminant(&part) != std::mem::discriminant(role) {
                return Err(invalid(format!(
                    "symbol[{i}]: incompatible legend symbol part"
                )));
            }
            if let (SymbolPart::Image(style), SymbolPart::Image(image)) = (&part, &mut *role) {
                image
                    .apply_key(style.key.clone())
                    .map_err(|e| e.with_prefix(&format!("symbol[{i}].key_size")))?;
            } else {
                *role = part;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_fill_preserves_inherited_and_disabled_outline_roles() -> Result<()> {
        let plain = LegendSymbol::fill(Color::rgb(1, 2, 3));
        let inherited = plain.clone().fill_outline(StyleOverride::Inherited)?;
        assert_ne!(plain, inherited);
        for symbol in [plain, inherited] {
            let value = Item::Value(symbol.try_encode(None)?);
            assert_eq!(LegendSymbol::decode(&value, None)?, symbol);
            let mut target = LegendSymbol::fill(None);
            SymbolStyle::decode(&Item::Value(SymbolStyle::capture(&symbol)?), None)?
                .apply(&mut target)?;
            assert_eq!(target, symbol);
        }
        Ok(())
    }
}
