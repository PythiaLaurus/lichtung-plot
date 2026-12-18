//! Sparse run appearance is independent of the complete block TextTheme.

use crate::{
    recipe::{
        codec::{array_items, choice, field, invalid, Codec, Encode},
        schema::{self as grammar, Schema},
    },
    text::{FontStack, FontStyle, TextRunSize, TextRunStyle, TextWeight},
    Color, Result,
};
use toml_edit::{InlineTable, Item, Value};

choice!(FontStyle {Normal=>"normal",Oblique=>"oblique",Italic=>"italic"});

const FEATURE: &[grammar::Field] = &[
    grammar::custom(
        "tag",
        true,
        |_| serde_json::json!({"type":"string","pattern":"^[ -~]{4}$"}),
    ),
    grammar::mandatory::<u32>("value"),
];

const STYLE: &[grammar::Field] = &[
    grammar::optional::<Color>("color"),
    grammar::optional::<FontStack>("family"),
    grammar::optional::<FontStack>("math_family"),
    grammar::optional::<TextWeight>("weight"),
    grammar::optional::<FontStyle>("font_style"),
    grammar::custom("font_size", false, positive),
    grammar::custom("relative_size", false, positive),
    grammar::optional::<bool>("underline"),
    grammar::optional::<bool>("strikethrough"),
    grammar::custom("offset", false, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::optional::<String>("language"),
    grammar::custom("features", false, |ctx| {
        grammar::array(grammar::record(ctx, FEATURE))
    }),
];

fn positive(_: &mut Schema) -> serde_json::Value {
    serde_json::json!({"type":"number","exclusiveMinimum":0})
}

impl Encode for TextRunStyle {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (key, value) in [
            ("color", self.get_color().map(|v| v.encode())),
            ("family", self.family_ref().map(Encode::encode)),
            ("math_family", self.math_family_ref().map(Encode::encode)),
            ("weight", self.get_weight().map(|v| v.encode())),
            ("font_style", self.get_font_style().map(|v| v.encode())),
            ("underline", self.get_underline().map(|v| v.encode())),
            (
                "strikethrough",
                self.get_strikethrough().map(|v| v.encode()),
            ),
            ("language", self.get_language().map(Value::from)),
        ] {
            if let Some(value) = value {
                fields.insert(key, value);
            }
        }
        if let Some(size) = self.get_font_size() {
            let (key, value) = match size {
                TextRunSize::Px(px) => ("font_size", px),
                TextRunSize::Em(em) => ("relative_size", em),
            };
            fields.insert(key, value.encode());
        }
        if let Some((x, y)) = self.get_offset() {
            fields.insert("offset", crate::recipe::codec::array(&[x, y]));
        }
        if let Some(features) = self.get_features() {
            let values = features.iter().map(|(tag, value)| {
                let mut pair = InlineTable::new();
                pair.insert("tag", tag.encode());
                pair.insert("value", value.encode());
                Value::from(pair)
            });
            fields.insert("features", Value::Array(values.collect()));
        }
        fields.into()
    }
}

impl Codec for TextRunStyle {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, STYLE),
            grammar::at_most_one(&["font_size", "relative_size"]),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, STYLE)?;
        if fields.contains_key("font_size") && fields.contains_key("relative_size") {
            return Err(invalid(
                "font_size and relative_size are mutually exclusive",
            ));
        }
        let mut style = Self::default();
        for (key, item) in fields.iter() {
            style = match key {
                "color" => style.color(Color::decode(item, None)?),
                "family" => style.family(FontStack::decode(item, None)?),
                "math_family" => style.math_family(FontStack::decode(item, None)?),
                "weight" => style.weight(TextWeight::decode(item, None)?),
                "font_style" => style.font_style(FontStyle::decode(item, None)?),
                "underline" => style.underline(bool::decode(item, None)?),
                "strikethrough" => style.strikethrough(bool::decode(item, None)?),
                "font_size" => style.font_size(f64::decode(item, None)?)?,
                "relative_size" => style.relative_size(f64::decode(item, None)?)?,
                "language" => style.language(String::decode(item, None)?)?,
                "offset" => {
                    let [x, y] = <[f64; 2]>::try_from(Vec::<f64>::decode(item, None)?)
                        .map_err(|_| invalid("offset requires horizontal and baseline values"))?;
                    style.offset(x, y)?
                }
                "features" => {
                    let pairs = array_items(item)?
                        .map(|pair| {
                            let pair = grammar::record_fields(pair, FEATURE)?;
                            Ok((
                                field::<String>(pair, "tag", None)?,
                                field::<u32>(pair, "value", None)?,
                            ))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    style.features(pairs)?
                }
                _ => unreachable!("checked style field"),
            };
        }
        Ok(style)
    }
}
