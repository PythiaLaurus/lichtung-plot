//! Recipe encoding of the actual publication device and its native options.

mod document;
mod images;
use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    recipe::codec::{choice, field, invalid, Codec, Encode},
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    continuous::quality, AvifChroma, BmpDepth, Encoding, Format, Gif, GifDither, GifPalette,
    Graphics, MetafileText, OpaqueColor, PdfText, PgfText, PngCompression, PngSizing, Ppm,
    PpmEncoding, PpmTransfer, PrintText, Psd, PsdCompression, PsdLayers, SgiCompression,
    TiffCompression, Webp,
};

choice!(GifDither {None=>"none", FloydSteinberg=>"floyd_steinberg"});

fn gif_settings(fields: &dyn TableLike) -> Result<Gif> {
    Ok(Gif {
        palette: field(fields, "palette", Some(GifPalette::Auto))?,
        dither: field(fields, "dither", Some(GifDither::None))?,
        threshold: fields
            .get("threshold")
            .map(|i| f64::decode(i, None))
            .transpose()?,
        comment: fields
            .get("comment")
            .map(|i| String::decode(i, None))
            .transpose()?,
    })
}

impl Encode for GifPalette {
    fn encode(&self) -> Value {
        match self {
            Self::Auto => "auto".into(),
            Self::Exact => "exact".into(),
            Self::Supplied(colors) => colors.encode(),
        }
    }
}

impl Codec for GifPalette {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        serde_json::json!({"anyOf":[{"enum":["auto","exact"]},
            {"type":"array","minItems":1,"maxItems":256,"items":OpaqueColor::schema(ctx)}]})
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("auto") => Ok(Self::Auto),
            Some("exact") => Ok(Self::Exact),
            Some(_) => Err(invalid(
                "GIF palette must be auto, exact or an array of colors",
            )),
            None => Ok(Self::Supplied(Vec::<OpaqueColor>::decode(item, None)?)),
        }
    }
}

choice!(TiffCompression {None=>"none",Deflate=>"deflate",Lzw=>"lzw"});
choice!(MetafileText {Outline=>"outline"});
choice!(PrintText {Outline=>"outline",Embedded=>"embedded"});
choice!(AvifChroma {Yuv444=>"444",Yuv422=>"422",Yuv420=>"420",Yuv400=>"400"});
choice!(super::PictexMode {Pure=>"pure",ColorPackage=>"color_package"});
choice!(super::PictexText {Document=>"document"});
choice!(PgfText {Outline=>"outline",Document=>"document"});
choice!(PdfText {Outline=>"outline",Embedded=>"embedded"});
choice!(Graphics {Mixed=>"mixed",VectorOnly=>"vector_only"});
choice!(PpmEncoding {P3=>"p3",P6=>"p6"});
choice!(PpmTransfer {Bt709=>"bt709",Srgb=>"srgb"});
choice!(PsdLayers {Merged=>"merged",Native=>"native"});
choice!(PsdCompression {None=>"none",Rle=>"rle"});
choice!(SgiCompression {None=>"none",Rle=>"rle"});
choice!(PngCompression {None=>"none",Fast=>"fast",Balanced=>"balanced",High=>"high"});

macro_rules! parse_choice {
    ($($ty:ty),+ $(,)?) => {$(
        impl std::str::FromStr for $ty {
            type Err = crate::Error;

            fn from_str(value: &str) -> Result<Self> {
                Self::decode(&Item::Value(value.into()), None)
            }
        }
    )+};
}

parse_choice!(
    super::PictexMode,
    super::PictexText,
    AvifChroma,
    MetafileText,
    PrintText,
    GifDither,
    GifPalette,
    Graphics,
    PgfText,
    PdfText,
    TiffCompression,
    PngCompression,
    PpmTransfer,
    SgiCompression,
    PsdCompression
);

const SIZING_FIELDS: &[grammar::Field] = &[
    grammar::custom("sizing", false, |_| grammar::literal("source")),
    grammar::optional::<f64>("dpi"),
    grammar::optional::<f64>("scale"),
    grammar::optional::<u32>("width"),
    grammar::optional::<u32>("height"),
];
fn vector_fields(encoding: Encoding, fields: &mut Vec<grammar::Field>) {
    fields.push(grammar::optional::<Graphics>("graphics"));
    fields.push(grammar::optional::<f64>("raster_dpi"));
    if matches!(encoding, Encoding::Svg | Encoding::Svgz) {
        fields.push(grammar::optional::<bool>("preserve_text"));
        fields.push(grammar::optional::<bool>("emit_element_ids"));
    } else if matches!(encoding, Encoding::Emf(_) | Encoding::Wmf(..)) {
        fields.push(grammar::optional::<MetafileText>("text"));
        if matches!(encoding, Encoding::Wmf(..)) {
            fields.push(grammar::custom(
                "units_per_inch",
                false,
                |_| serde_json::json!({"type":"integer","minimum":1,"maximum":65535}),
            ));
        }
    } else if matches!(encoding, Encoding::Pgf | Encoding::PgfBundle) {
        fields.push(grammar::optional::<PgfText>("text"));
    } else if encoding == Encoding::Pdf {
        fields.push(grammar::optional::<bool>("tagged"));
        fields.push(grammar::optional::<PdfText>("text"));
        fields.push(grammar::optional::<super::DocumentMetadata>("metadata"));
    } else if matches!(encoding, Encoding::Ps | Encoding::Eps) {
        fields.push(grammar::optional::<PrintText>("text"));
    }
}

// A missing device can be supplied by the destination at execution.
// Each alternative admits exactly its own fields, including its compression vocabulary.
fn device_fields(encoding: Encoding, pages: bool) -> Vec<grammar::Field> {
    let mut fields = vec![
        grammar::optional::<String>("device"),
        grammar::optional::<crate::output::ExportRegion>("region"),
        grammar::custom("pad", false, crate::output::region::pad_schema),
        grammar::optional::<bool>("transparent"),
        grammar::optional::<Option<crate::style::OpaqueColor>>("matte"),
    ];
    if matches!(encoding, Encoding::Webp(_) | Encoding::Tiff(_)) {
        fields.retain(|f| f.name != "matte");
    }
    if matches!(encoding, Encoding::Jpeg(_) | Encoding::Webp(_)) {
        fields.push(grammar::custom(
            "quality",
            false,
            |_| serde_json::json!({"type":"integer","minimum":0,"maximum":100}),
        ));
    }
    if matches!(encoding, Encoding::Webp(_)) {
        fields.push(grammar::optional::<bool>("lossless"));
    }
    if !matches!(
        encoding,
        Encoding::Jpeg(_) | Encoding::Webp(_) | Encoding::Avif(_) | Encoding::Jp2(_)
    ) {
        fields.push(match encoding {
            Encoding::Tiff(_) => grammar::optional::<TiffCompression>("compression"),
            Encoding::Png => grammar::optional::<Option<PngCompression>>("compression"),
            Encoding::Psd(_) => grammar::optional::<Option<PsdCompression>>("compression"),
            Encoding::Sgi(_) => grammar::optional::<Option<SgiCompression>>("compression"),
            _ => grammar::custom("compression", false, |_| grammar::literal(false)),
        });
    }
    if matches!(encoding, Encoding::Pictex(..)) {
        fields.extend([
            grammar::optional::<super::PictexMode>("mode"),
            grammar::optional::<super::PictexText>("text"),
        ]);
    } else if encoding.is_vector() {
        vector_fields(encoding, &mut fields);
    } else {
        fields.extend_from_slice(SIZING_FIELDS);
        if matches!(
            encoding,
            Encoding::Gif | Encoding::Rgba | Encoding::Sgi(_) | Encoding::Ppm(_) | Encoding::Jp2(_)
        ) {
            fields.retain(|f| f.name != "dpi");
        }
    }
    match encoding {
        Encoding::Avif(_) | Encoding::Jp2(_) => {
            fields.extend(images::fields(encoding));
            if pages && matches!(encoding, Encoding::Avif(_)) {
                fields.push(grammar::optional::<usize>("primary"));
            }
        }
        Encoding::Svgz => fields.push(grammar::custom(
            "compression_level",
            false,
            |_| serde_json::json!({"type":"integer","minimum":0,"maximum":9}),
        )),
        Encoding::Gif => fields.extend([
            grammar::optional::<GifPalette>("palette"),
            grammar::optional::<GifDither>("dither"),
            grammar::optional::<String>("comment"),
            grammar::custom(
                "threshold",
                false,
                |_| serde_json::json!({"type":"number","minimum":0,"maximum":1}),
            ),
        ]),
        Encoding::Psd(_) => fields.push(grammar::optional::<PsdLayers>("layers")),
        Encoding::Bmp(_) => fields.push(grammar::custom(
            "bit_depth",
            false,
            |_| serde_json::json!({"enum":[24,32]}),
        )),
        Encoding::Ppm(_) => fields.extend([
            grammar::optional::<PpmEncoding>("encoding"),
            grammar::optional::<PpmTransfer>("transfer"),
            grammar::custom(
                "maxval",
                false,
                |_| serde_json::json!({"type":"integer","minimum":1,"maximum":65535}),
            ),
        ]),
        _ => {}
    }
    fields
}

fn sizing(fields: &dyn TableLike) -> Result<Option<PngSizing>> {
    let mut choices = SIZING_FIELDS
        .iter()
        .filter_map(|name| fields.get(name.name).map(|item| (name.name, item)));
    let Some((name, item)) = choices.next() else {
        return Ok(None);
    };
    if choices.next().is_some() {
        return Err(invalid(
            "sizing, dpi, scale, width and height are mutually exclusive",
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

impl Format {
    fn encode_device(&self, fields: &mut InlineTable) {
        match self.encoding {
            Encoding::Jpeg(q) => {
                fields.insert("quality", i64::from(q).into());
            }
            Encoding::Avif(_) | Encoding::Jp2(_) => {
                images::encode(fields, self.encoding, self.image_metadata.as_deref());
            }
            Encoding::Webp(webp) => {
                fields.insert("lossless", webp.lossless.into());
                if let Some(q) = webp.quality {
                    fields.insert("quality", i64::from(q).into());
                }
            }
            Encoding::Tiff(mode) => {
                fields.insert("compression", mode.encode());
            }
            Encoding::Bmp(BmpDepth::Rgb24) => {
                fields.insert("bit_depth", 24.into());
            }
            Encoding::Bmp(BmpDepth::Rgba32) => {
                fields.insert("bit_depth", 32.into());
            }
            Encoding::Ppm(ppm) => {
                fields.insert("encoding", ppm.encoding.encode());
                fields.insert("maxval", i64::from(ppm.maxval).into());
                fields.insert("transfer", ppm.transfer.encode());
            }
            Encoding::Psd(psd) => {
                fields.insert("layers", psd.layers.encode());
                fields.insert("compression", psd.compression.encode());
            }
            Encoding::Emf(text) | Encoding::Wmf(text, _) => {
                fields.insert("text", text.encode());
                if let Encoding::Wmf(_, units) = self.encoding {
                    fields.insert("units_per_inch", i64::from(units).into());
                }
            }
            Encoding::Pgf | Encoding::PgfBundle => {
                if let Some(text) = self.pgf_text {
                    fields.insert("text", text.encode());
                }
            }
            Encoding::Pictex(mode, text) => {
                fields.insert("mode", mode.encode());
                fields.insert("text", text.encode());
            }
            Encoding::Sgi(compression) => {
                fields.insert("compression", compression.encode());
            }
            _ => {}
        }
    }
}

impl Encode for Format {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("device", self.name().into());
        self.encode_device(&mut fields);
        if let Some(text) = self.print_text {
            fields.insert("text", text.encode());
        }
        if let Some(text) = self.text {
            fields.insert("text", text.encode());
        }
        if let Some(tagged) = self.tagged {
            fields.insert("tagged", tagged.encode());
        }
        if let Some(gif) = &self.gif {
            fields.insert("palette", gif.palette.encode());
            fields.insert("dither", gif.dither.encode());
            if let Some(k) = gif.threshold {
                fields.insert("threshold", k.encode());
            }
            if let Some(comment) = &gif.comment {
                fields.insert("comment", comment.encode());
            }
        }
        if let Some(metadata) = &self.metadata {
            fields.insert("metadata", metadata.encode());
        }
        if let Some(graphics) = self.graphics {
            fields.insert("graphics", graphics.encode());
        }
        if let Some(dpi) = self.raster_dpi {
            fields.insert("raster_dpi", dpi.into());
        }
        if let Some(level) = self.compression_level {
            fields.insert("compression_level", level.encode());
        }
        if let Some(emit) = self.emit_element_ids {
            fields.insert("emit_element_ids", emit.encode());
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

fn decode_encoding(device: Encoding, fields: &dyn TableLike) -> Result<Encoding> {
    Ok(match device {
        Encoding::Pictex(mode, text) => Encoding::Pictex(
            field(fields, "mode", Some(mode))?,
            field(fields, "text", Some(text))?,
        ),
        Encoding::Jpeg(q) => {
            Encoding::Jpeg(quality(field(fields, "quality", Some(u32::from(q)))?)?)
        }
        Encoding::Avif(_) => Encoding::Avif(images::avif(fields)?),
        Encoding::Jp2(_) => Encoding::Jp2(images::jp2(fields)?),
        Encoding::Webp(default) => Encoding::Webp(Webp {
            lossless: field(fields, "lossless", Some(default.lossless))?,
            quality: fields
                .get("quality")
                .map(|v| quality(u32::decode(v, None)?))
                .transpose()?,
        }),
        Encoding::Tiff(mode) => Encoding::Tiff(field(fields, "compression", Some(mode))?),
        Encoding::Emf(text) => Encoding::Emf(field(fields, "text", Some(text))?),
        Encoding::Wmf(text, units) => Encoding::Wmf(
            field(fields, "text", Some(text))?,
            u16::try_from(field(fields, "units_per_inch", Some(u32::from(units)))?)
                .map_err(|_| invalid("WMF units_per_inch must be in 1..=65535"))?,
        ),
        Encoding::Bmp(_) if fields.get("bit_depth").is_some() => {
            Encoding::Bmp(match field::<u32>(fields, "bit_depth", None)? {
                24 => BmpDepth::Rgb24,
                32 => BmpDepth::Rgba32,
                _ => return Err(invalid("BMP bit_depth must be 24 or 32")),
            })
        }
        Encoding::Ppm(default) => Encoding::Ppm(Ppm {
            encoding: field(fields, "encoding", Some(default.encoding))?,
            transfer: field(fields, "transfer", Some(default.transfer))?,
            maxval: Ppm::checked_maxval(field(fields, "maxval", Some(u32::from(default.maxval)))?)?,
        }),
        Encoding::Psd(default) => Encoding::Psd(Psd {
            layers: field(fields, "layers", Some(default.layers))?,
            compression: field::<Option<PsdCompression>>(fields, "compression", Some(None))?
                .unwrap_or(default.compression),
        }),
        Encoding::Sgi(_) => Encoding::Sgi(
            field::<Option<SgiCompression>>(fields, "compression", Some(None))?.unwrap_or_default(),
        ),
        encoding => encoding,
    })
}

impl Format {
    fn supports_pages(&self) -> bool {
        matches!(
            self.encoding,
            Encoding::Pdf
                | Encoding::Pictex(..)
                | Encoding::Ps
                | Encoding::Tiff(_)
                | Encoding::Avif(_)
        )
    }

    pub(crate) fn validate_pages(&self) -> Result<()> {
        self.validate()?;
        if self.supports_pages() {
            Ok(())
        } else {
            Err(invalid(format!(
                "{} format does not support a page collection",
                self.name()
            )))
        }
    }

    pub(crate) fn pages_schema(ctx: &mut Schema) -> serde_json::Value {
        Self::device_schema(
            ctx,
            Self::devices().into_iter().filter(Self::supports_pages),
            true,
        )
    }

    fn device_schema(
        ctx: &mut Schema,
        devices: impl Iterator<Item = Self>,
        pages: bool,
    ) -> serde_json::Value {
        let devices = grammar::any_of(devices.map(|format| {
            let mut shape = grammar::record(ctx, &device_fields(format.encoding, pages));
            shape["properties"]["device"] = grammar::literal(format.name());
            images::constrain(shape, format.encoding)
        }));
        let names = SIZING_FIELDS.iter().map(|f| f.name).collect::<Vec<_>>();
        let constraints = serde_json::json!({
            "allOf":[
                grammar::at_most_one(&names),
                {"not":{"required":["threshold","matte"],"properties":{"matte":{"type":"string"}}}},
                {"not":{"required":["quality","lossless"],"properties":{"lossless":{"const":true}}}},
                {"not":{"required":["graphics","raster_dpi"],"properties":{"graphics":{"const":"vector_only"}}}},
                {"properties":{"raster_dpi":{"exclusiveMinimum":0}}},
                {"not":{"required":["pad","region"],"properties":{"region":{"type":"object","required":["pad"]}}}},
            ]
        });
        grammar::with(devices, constraints)
    }

    pub(crate) fn decode_pages(item: &Item, base: Option<Self>) -> Result<Self> {
        Self::decode_device(item, base, true)
    }
}

impl Codec for Format {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        Self::device_schema(ctx, Self::devices().into_iter(), false)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        Self::decode_device(item, base, false)
    }
}

fn device_text<T: Codec>(fields: &dyn TableLike, applies: bool) -> Result<Option<T>> {
    fields
        .get("text")
        .filter(|_| applies)
        .map(|item| T::decode(item, None))
        .transpose()
}

impl Format {
    fn decode_device(item: &Item, base: Option<Self>, pages: bool) -> Result<Self> {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("expected image options table"))?;
        let device = if let Some(name) = fields.get("device") {
            Self::devices()
                .into_iter()
                .find(|f| Some(f.name()) == name.as_str())
                .ok_or_else(|| invalid(format!("unknown image device {name}")))?
        } else if let Some(base) = base {
            base
        } else {
            // Check options without a destination against the same alternatives
            // as the schema. Execution decodes again with the actual suffix.
            return Self::devices()
                .into_iter()
                .filter(|device| !pages || device.supports_pages())
                .find_map(|device| Self::decode_device(item, Some(device), pages).ok())
                .ok_or_else(|| invalid("image options do not match any supported device"));
        };
        let fields = grammar::record_fields(item, &device_fields(device.encoding, pages))?;
        let sampling = sizing(fields)?;
        let preserve_text = fields
            .get("preserve_text")
            .map(|item| bool::decode(item, None))
            .transpose()?;
        let compression = if matches!(
            device.encoding,
            Encoding::Psd(_) | Encoding::Sgi(_) | Encoding::Tiff(_)
        ) {
            None
        } else {
            field(fields, "compression", Some(None))?
        };
        let encoding = decode_encoding(device.encoding, fields)?;
        let mut region = field::<crate::output::ExportRegion>(
            fields,
            "region",
            Some(crate::output::ExportRegion::full()),
        )?;
        if let Some(pad) = fields.get("pad") {
            region = region.read_pad(pad)?;
        }
        let format = Self {
            image_metadata: images::metadata(fields)?,
            gif: if encoding == Encoding::Gif {
                gif_settings(fields)?.stored()
            } else {
                None
            },
            encoding,
            preserve_text,
            pgf_text: device_text(
                fields,
                matches!(encoding, Encoding::Pgf | Encoding::PgfBundle),
            )?,
            print_text: device_text(fields, matches!(encoding, Encoding::Ps | Encoding::Eps))?,
            text: device_text(fields, encoding == Encoding::Pdf)?,
            tagged: fields
                .get("tagged")
                .map(|item| bool::decode(item, None))
                .transpose()?,
            metadata: fields
                .get("metadata")
                .map(|item| super::DocumentMetadata::decode(item, None).map(std::sync::Arc::new))
                .transpose()?,
            compression_level: fields
                .get("compression_level")
                .map(|item| u32::decode(item, None))
                .transpose()?,
            emit_element_ids: fields
                .get("emit_element_ids")
                .map(|item| bool::decode(item, None))
                .transpose()?,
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
        if pages {
            format.validate_pages()?;
        } else {
            format.validate_single()?;
        }
        format.region.validate()?;
        Ok(format)
    }
}
