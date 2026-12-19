//! Device-specific recipe fields. Binary metadata is base64; XMP remains text.
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::Arc;
use toml_edit::{InlineTable, TableLike};

use crate::{
    output::format::{Avif, AvifChroma, Encoding, ImageMetadata, Jp2},
    recipe::{
        codec::{field, invalid, Codec, Encode},
        schema as grammar,
    },
    Result,
};

pub(super) fn fields(encoding: Encoding) -> Vec<grammar::Field> {
    let mut fields = vec![
        grammar::optional::<bool>("lossless"),
        grammar::optional::<bool>("alpha"),
        grammar::optional::<String>("icc"),
    ];
    if matches!(encoding, Encoding::Avif(_)) {
        fields.extend([
            grammar::custom("quality", false, |_| serde_json::json!({"type":"integer","minimum":0,"maximum":100})),
            grammar::custom("speed", false, |_| serde_json::json!({"type":"integer","minimum":0,"maximum":10})),
            grammar::optional::<AvifChroma>("chroma"),
            grammar::optional::<bool>("full_range"),
            grammar::custom("pasp", false, |_| serde_json::json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":u32::MAX}})),
            grammar::optional::<String>("exif"),
            grammar::optional::<String>("xmp"),
        ]);
    } else {
        fields.push(grammar::custom(
            "ratio",
            false,
            |_| serde_json::json!({"type":"number","exclusiveMinimum":1}),
        ));
    }
    fields
}

pub(super) fn constrain(shape: serde_json::Value, encoding: Encoding) -> serde_json::Value {
    use serde_json::json;
    match encoding {
        Encoding::Avif(_) => grammar::with(
            shape,
            json!({
                "allOf":[
                    grammar::at_most_one(&["dpi","exif"]),
                    {
                        "if":{"required":["lossless"],"properties":{"lossless":{"const":true}}},
                        "then":{
                            "not":{"required":["quality"]},
                            "properties":{"full_range":{"const":true},"chroma":{"const":"444"}}
                        }
                    }
                ]
            }),
        ),
        Encoding::Jp2(_) => grammar::with(
            shape,
            json!({
                "if":{"required":["ratio"]},
                "then":{"properties":{"lossless":{"const":false}}},
                "else":{"properties":{"lossless":{"const":true}}}
            }),
        ),
        _ => shape,
    }
}

pub(super) fn encode(
    fields: &mut InlineTable,
    encoding: Encoding,
    metadata: Option<&ImageMetadata>,
) {
    match encoding {
        Encoding::Avif(avif) => {
            fields.insert("lossless", avif.lossless.encode());
            fields.insert("alpha", avif.alpha.encode());
            fields.insert("speed", avif.speed.encode());
            fields.insert("full_range", avif.full_range.encode());
            if let Some(primary) = avif.primary {
                fields.insert("primary", primary.encode());
            }
            if let Some(quality) = avif.quality {
                fields.insert("quality", quality.encode());
            }
            if let Some(chroma) = avif.chroma {
                fields.insert("chroma", chroma.encode());
            }
            if let Some((h, v)) = avif.pasp {
                fields.insert("pasp", vec![h, v].encode());
            }
        }
        Encoding::Jp2(jp2) => {
            fields.insert("lossless", jp2.ratio.is_none().encode());
            fields.insert("alpha", jp2.alpha.encode());
            if let Some(ratio) = jp2.ratio {
                fields.insert("ratio", ratio.encode());
            }
        }
        _ => return,
    }
    if let Some(meta) = metadata {
        for (name, value) in [("icc", &meta.icc), ("exif", &meta.exif)] {
            if let Some(bytes) = value {
                fields.insert(name, STANDARD.encode(bytes).into());
            }
        }
        if let Some(xml) = &meta.xmp {
            fields.insert("xmp", xml.as_ref().into());
        }
    }
}

fn optional<T: Codec>(fields: &dyn TableLike, name: &str) -> Result<Option<T>> {
    fields
        .get(name)
        .map(|item| T::decode(item, None).map_err(|e| e.with_prefix(name)))
        .transpose()
}

pub(super) fn metadata(fields: &dyn TableLike) -> Result<Option<Arc<ImageMetadata>>> {
    let binary = |name: &str| -> Result<Option<Arc<[u8]>>> {
        optional::<String>(fields, name)?
            .map(|text| {
                STANDARD
                    .decode(text)
                    .map(Arc::from)
                    .map_err(|_| invalid(format!("{name} requires base64 bytes")))
            })
            .transpose()
    };
    let data = ImageMetadata {
        icc: binary("icc")?,
        exif: binary("exif")?,
        xmp: optional::<String>(fields, "xmp")?.map(Arc::from),
    };
    Ok((data != ImageMetadata::default()).then(|| Arc::new(data)))
}

pub(super) fn avif(fields: &dyn TableLike) -> Result<Avif> {
    let pasp = optional::<Vec<u32>>(fields, "pasp")?
        .map(|v| match v.as_slice() {
            [h, v] => Ok((*h, *v)),
            _ => Err(invalid("AVIF pasp requires two spacings")),
        })
        .transpose()?;
    Ok(Avif {
        quality: optional(fields, "quality")?,
        chroma: optional(fields, "chroma")?,
        full_range: field(fields, "full_range", Some(true))?,
        lossless: field(fields, "lossless", Some(false))?,
        speed: field(fields, "speed", Some(Avif::DEFAULT.speed))?,
        alpha: field(fields, "alpha", Some(true))?,
        pasp,
        primary: optional(fields, "primary")?,
    })
}

pub(super) fn jp2(fields: &dyn TableLike) -> Result<Jp2> {
    let ratio = optional::<f32>(fields, "ratio")?;
    if field(fields, "lossless", Some(ratio.is_none()))? == ratio.is_some() {
        return Err(invalid("JP2 ratio is required only in lossy mode"));
    }
    Ok(Jp2 {
        ratio,
        alpha: field(fields, "alpha", Some(true))?,
    })
}
