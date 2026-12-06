//! Recipe encoding of the actual publication device and its native options.

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    recipe::codec::{choice, field, invalid, table, Codec},
    Result,
};

use super::{Encoding, Format, PngCompression, PngSizing};

choice!(Encoding {Svg=>"svg",Png=>"png"});
choice!(PngCompression {None=>"none",Fast=>"fast",Balanced=>"balanced",High=>"high"});

const SIZING_FIELDS: &[&str] = &["sizing", "dpi", "scale", "width", "height"];

fn sizing(fields: &dyn TableLike) -> Result<Option<PngSizing>> {
    let mut choices = SIZING_FIELDS
        .iter()
        .filter_map(|name| fields.get(name).map(|item| (*name, item)));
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

impl Codec for PngSizing {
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

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        sizing(table(item, SIZING_FIELDS)?)?
            .ok_or_else(|| invalid("explicit PNG sampling is required"))
    }
}

impl Codec for Format {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("device", self.encoding.encode());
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

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let mut allowed = SIZING_FIELDS.to_vec();
        allowed.extend([
            "device",
            "preserve_text",
            "compression",
            "region",
            "pad",
            "transparent",
            "matte",
        ]);
        let fields = table(item, &allowed)?;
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
        };
        format.validate()?;
        format.region.validate()?;
        Ok(format)
    }
}
