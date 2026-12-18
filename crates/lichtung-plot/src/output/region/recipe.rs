//! Portable framing options using the same rectangle and paint references.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    layout::{Insets, Length, PaintBatchRef, Rect, RectRef},
    recipe::codec::{field, invalid, Codec, Encode},
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{absolute_insets, ExportRegion, Padding, RegionTarget, Selection};

impl Encode for RegionTarget {
    fn encode(&self) -> Value {
        match self {
            Self::Rect(rect) => rect.encode(),
            Self::Reference(reference) => reference.encode(),
        }
    }
}

impl Codec for RegionTarget {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::with(
                ctx.reference::<Rect>(),
                serde_json::json!({"properties":{"width":{"exclusiveMinimum":0},"height":{"exclusiveMinimum":0}}}),
            ),
            ctx.reference::<RectRef>(),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("role").is_some() {
            RectRef::decode(item, None).map(Self::Reference)
        } else {
            let rect = Rect::decode(item, None)?;
            if rect.width() <= 0. || rect.height() <= 0. {
                return Err(invalid("publication rectangle requires positive extents"));
            }
            Ok(Self::Rect(rect))
        }
    }
}

pub(in crate::output) fn pad_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.reference::<Padding>()
}

impl Encode for Padding {
    fn encode(&self) -> Value {
        match self {
            Self::Fixed(insets) => insets.encode(),
            Self::Layout => "layout".into(),
        }
    }
}

impl Codec for Padding {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::literal("layout"),
            serde_json::json!({"type":"number","minimum":0}),
            crate::recipe::theme::absolute_insets_schema(ctx),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("layout") {
            return Ok(Self::Layout);
        }
        let insets = if item.is_integer() || item.is_float() {
            Insets::all(Length::px(f64::decode(item, None)?)?)
        } else {
            Insets::decode(item, None)?
        };
        absolute_insets(&insets)?;
        Ok(Self::Fixed(insets))
    }
}

impl ExportRegion {
    pub(in crate::output) fn read_pad(mut self, item: &Item) -> Result<Self> {
        if self.has_padding() {
            return Err(invalid("publication padding was specified twice"));
        }
        self.padding = Some(Padding::decode(item, None)?);
        Ok(self)
    }
}

const REGION_FIELDS: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&["full", "rect", "tight"])
    }),
    grammar::optional::<RegionTarget>("target"),
    grammar::optional::<Padding>("pad"),
    grammar::optional::<Vec<RectRef>>("include"),
    grammar::optional::<Vec<PaintBatchRef>>("exclude"),
    grammar::optional::<Option<RegionTarget>>("within"),
    grammar::optional::<Option<crate::output::PngSizing>>("pixel_coverage"),
];
impl Encode for ExportRegion {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(padding) = &self.padding {
            fields.insert("pad", padding.encode());
        }
        if !self.include.is_empty() {
            fields.insert("include", self.include.encode());
        }
        if !self.exclude.is_empty() {
            fields.insert("exclude", self.exclude.encode());
        }
        if let Some(within) = &self.within {
            fields.insert("within", within.encode());
        }
        if let Some(coverage) = &self.coverage {
            fields.insert("pixel_coverage", coverage.encode());
        }
        let kind = match &self.selection {
            Selection::Full => "full",
            Selection::Tight => "tight",
            Selection::Rect(target) if fields.is_empty() => return target.encode(),
            Selection::Rect(target) => {
                fields.insert("target", target.encode());
                "rect"
            }
        };
        if fields.is_empty() {
            return kind.into();
        }
        fields.insert("kind", kind.into());
        fields.into()
    }
}

impl Codec for ExportRegion {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let structured = grammar::with(
            grammar::record(ctx, REGION_FIELDS),
            serde_json::json!({
                "allOf":[
                    {"if":{"properties":{"kind":{"const":"rect"}}},"then":{"required":["target"]},"else":{"not":{"required":["target"]}}},
                    {"if":{"properties":{"kind":{"not":{"const":"tight"}}}},"then":{
                        "properties":{
                            "include":{"maxItems":0},
                            "exclude":{"maxItems":0},
                            "within":{"const":false},
                            "pixel_coverage":{"const":false}
                        }
                    }}
                ]
            }),
        );
        grammar::one_of([
            grammar::choices(&["full", "tight"]),
            ctx.reference::<RegionTarget>(),
            structured,
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("full") => return Ok(Self::full()),
            Some("tight") => return Ok(Self::tight()),
            Some(_) => {
                return Err(invalid(
                    "publication region requires full, tight or a rectangle",
                ))
            }
            None => {}
        }
        if item.get("kind").is_none() {
            return RegionTarget::decode(item, None).map(Self::rect);
        }
        let fields = grammar::record_fields(item, REGION_FIELDS)?;
        let mut region = match field::<String>(fields, "kind", None)?.as_str() {
            "full" if !fields.contains_key("target") => Self::full(),
            "tight" if !fields.contains_key("target") => Self::tight(),
            "rect" => Self::rect(field::<RegionTarget>(fields, "target", None)?),
            _ => return Err(invalid("invalid publication region kind or target")),
        };
        if let Some(pad) = fields.get("pad") {
            region = region.read_pad(pad)?;
        }
        region.include = field::<Vec<RectRef>>(fields, "include", Some(Vec::new()))?;
        region.exclude = field::<Vec<PaintBatchRef>>(fields, "exclude", Some(Vec::new()))?;
        region.within = field(fields, "within", Some(None))?;
        region.coverage = field(fields, "pixel_coverage", Some(None))?;
        region.validate()?;
        Ok(region)
    }
}
