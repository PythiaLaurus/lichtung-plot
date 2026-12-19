//! Recipe encoding of the actual publication device and its native options.

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    recipe::codec::{choice, field, invalid, Codec, Encode},
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{Encoding, Format, Graphics, PngCompression, PngSizing};

choice!(Graphics {Mixed=>"mixed",VectorOnly=>"vector_only"});
choice!(Encoding {Svg=>"svg",Png=>"png",Pdf=>"pdf"});
choice!(PngCompression {None=>"none",Fast=>"fast",Balanced=>"balanced",High=>"high"});

impl std::str::FromStr for Graphics {
    type Err = crate::Error;

    fn from_str(value: &str) -> Result<Self> {
        Self::decode(&Item::Value(value.into()), None)
    }
}

impl std::str::FromStr for PngCompression {
    type Err = crate::Error;

    fn from_str(value: &str) -> Result<Self> {
        Self::decode(&Item::Value(value.into()), None)
    }
}

const SIZING_FIELDS: &[grammar::Field] = &[
    grammar::custom("sizing", false, |_| grammar::literal("source")),
    grammar::optional::<f64>("dpi"),
    grammar::optional::<f64>("scale"),
    grammar::optional::<u32>("width"),
    grammar::optional::<u32>("height"),
];
const FORMAT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Encoding>("device"),
    grammar::optional::<Graphics>("graphics"),
    grammar::optional::<f64>("raster_dpi"),
    grammar::optional::<bool>("preserve_text"),
    grammar::optional::<Option<PngCompression>>("compression"),
    grammar::optional::<crate::output::ExportRegion>("region"),
    grammar::custom("pad", false, crate::output::region::pad_schema),
    grammar::optional::<bool>("transparent"),
    grammar::optional::<Option<crate::style::OpaqueColor>>("matte"),
];

fn sizing(fields: &dyn TableLike) -> Result<Option<PngSizing>> {
    let mut choices = SIZING_FIELDS
        .iter()
        .filter_map(|name| fields.get(name.name).map(|item| (name.name, item)));
    let Some((name, item)) = choices.next() else {
        return Ok(None);
    };
    if choices.next().is_some() {
        return Err(invalid(
            "PNG sizing, dpi, scale, width and height are mutually exclusive",
        ));
    }
    let sizing = match name {
        "sizing" if item.as_str() == Some("source") => PngSizing::Source,
        "dpi" => PngSizing::Dpi(f64::decode(item, None)?),
        "scale" => PngSizing::Scale(f64::decode(item, None)?),
        "width" => PngSizing::Width(u32::decode(item, None)?),
        "height" => PngSizing::Height(u32::decode(item, None)?),
        _ => return Err(invalid("explicit sizing must be source")),
    };
    crate::render::svg_backend::validate_png_sizing(sizing)
        .map_err(|error| invalid(error.to_string()))?;
    Ok(Some(sizing))
}

impl Encode for PngSizing {
    fn encode(&self) -> Value {
        let (key, value) = match *self {
            Self::Source => ("sizing", "source".into()),
            Self::Dpi(value) => ("dpi", value.encode()),
            Self::Scale(value) => ("scale", value.encode()),
            Self::Width(value) => ("width", value.encode()),
            Self::Height(value) => ("height", value.encode()),
        };
        let mut fields = InlineTable::new();
        fields.insert(key, value);
        fields.into()
    }
}

impl Codec for PngSizing {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, SIZING_FIELDS),
            grammar::exclusive(
                &SIZING_FIELDS
                    .iter()
                    .map(|field| field.name)
                    .collect::<Vec<_>>(),
            ),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        sizing(grammar::record_fields(item, SIZING_FIELDS)?)?
            .ok_or_else(|| invalid("explicit PNG sampling is required"))
    }
}

impl Encode for Format {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("device", self.encoding.encode());
        if let Some(graphics) = self.graphics {
            fields.insert("graphics", graphics.encode());
        }
        if let Some(dpi) = self.raster_dpi {
            fields.insert("raster_dpi", dpi.into());
        }
        if let Some(preserve) = self.preserve_text {
            fields.insert("preserve_text", preserve.encode());
        }
        if let Some(sizing) = &self.sizing {
            let Value::InlineTable(sizing) = sizing.encode() else {
                unreachable!("sampling declaration")
            };
            for (key, value) in sizing {
                fields.insert(&key, value);
            }
        }
        if let Some(compression) = &self.compression {
            fields.insert("compression", compression.encode());
        }
        if self.region != crate::output::ExportRegion::full() {
            fields.insert("region", self.region.encode());
        }
        if self.transparent {
            fields.insert("transparent", true.into());
        }
        if let Some(matte) = &self.matte {
            fields.insert("matte", matte.encode());
        }
        fields.into()
    }
}

impl Codec for Format {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let mut fields = SIZING_FIELDS.to_vec();
        fields.extend_from_slice(FORMAT_FIELDS);
        let names = SIZING_FIELDS
            .iter()
            .map(|field| field.name)
            .collect::<Vec<_>>();
        let shape = grammar::with(grammar::record(ctx, &fields), grammar::at_most_one(&names));
        let png=names.iter().map(|name|grammar::required(&[name])).chain(std::iter::once(serde_json::json!({"required":["compression"],"properties":{"compression":{"not":{"const":false}}}}))).collect::<Vec<_>>();
        let constraints = serde_json::json!({
            "allOf":[
                {"if":{"required":["device"],"properties":{"device":{"enum":["svg","pdf"]}}},"then":{"not":{"anyOf":png}}},
                {"if":{"required":["device"],"properties":{"device":{"enum":["png","pdf"]}}},"then":{"not":{"required":["preserve_text"]}}},
                {"not":{"allOf":[{"required":["preserve_text"]},{"anyOf":png}]}},
                {"if":{"required":["device"],"properties":{"device":{"const":"png"}}},"then":{"not":{"anyOf":[{"required":["graphics"]},{"required":["raster_dpi"]}]}}},
                {"not":{"required":["graphics","raster_dpi"],"properties":{"graphics":{"const":"vector_only"}}}},
                {"properties":{"raster_dpi":{"exclusiveMinimum":0}}},
                {"not":{"allOf":[{"anyOf":[{"required":["graphics"]},{"required":["raster_dpi"]}]},{"anyOf":png}]}},
                {"not":{"required":["pad","region"],"properties":{"region":{"type":"object","required":["pad"]}}}},
            ]
        });
        grammar::with(shape, constraints)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let mut allowed = SIZING_FIELDS.to_vec();
        allowed.extend_from_slice(FORMAT_FIELDS);
        let fields = grammar::record_fields(item, &allowed)?;
        let sampling = sizing(fields)?;
        let compression = field(fields, "compression", Some(None))?;
        let preserve_text = fields
            .get("preserve_text")
            .map(|item| bool::decode(item, None))
            .transpose()?;
        // If no filename or device was declared yet, only validate the native
        // option structure. Execution will supply the actual selected device.
        let implicit = if sampling.is_some() || compression.is_some() {
            Encoding::Png
        } else {
            Encoding::Svg
        };
        let encoding = field(
            fields,
            "device",
            Some(base.map_or(implicit, |format| format.encoding)),
        )?;
        let mut region = field::<crate::output::ExportRegion>(
            fields,
            "region",
            Some(crate::output::ExportRegion::full()),
        )?;
        if let Some(pad) = fields.get("pad") {
            region = region.read_pad(pad)?;
        }
        let format = Self {
            encoding,
            preserve_text,
            sizing: sampling,
            compression,
            region,
            transparent: field(fields, "transparent", Some(false))?,
            matte: field(fields, "matte", Some(None))?,
            graphics: fields
                .get("graphics")
                .map(|item| Graphics::decode(item, None))
                .transpose()?,
            raster_dpi: fields
                .get("raster_dpi")
                .map(|item| f64::decode(item, None))
                .transpose()?,
        };
        format.validate()?;
        format.region.validate()?;
        Ok(format)
    }
}
