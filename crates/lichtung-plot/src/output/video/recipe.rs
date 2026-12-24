//! Flatten the native sample and codec settings into one animation declaration.
use super::{FrameRate, MkvOptions, MovOptions, MovProfile, Mp4Options, VideoOptions, WebmOptions};
use crate::{
    output::{region::pad_schema, ExportRegion, PixelOptions, PngSizing},
    recipe::{
        codec::{choice, field, invalid, Codec, Encode},
        schema::{self as grammar, Field, Schema},
    },
    style::OpaqueColor,
    Result,
};
use serde_json::json;
use toml_edit::{InlineTable, Item, Table, TableLike, Value};

choice!(MovProfile {
    ProRes422Hq => "prores_422_hq",
    ProRes4444 => "prores_4444",
});

const SIZING: &[Field] = &[
    grammar::custom("sizing", false, |_| grammar::literal("source")),
    grammar::optional::<f64>("dpi"),
    grammar::optional::<f64>("scale"),
    grammar::optional::<u32>("width"),
    grammar::optional::<u32>("height"),
];

fn pixels(fields: &dyn TableLike) -> Result<PixelOptions> {
    // Project only the sampling fields into the shared, mutually exclusive
    // PngSizing declaration. Absence differs from explicit source sizing.
    let mut size = Table::new();
    for key in SIZING {
        if let Some(item) = fields.get(key.name) {
            size.insert(key.name, item.clone());
        }
    }
    let sizing = (!size.is_empty())
        .then(|| PngSizing::decode(&Item::Table(size), None))
        .transpose()?;
    let mut region = field(fields, "region", Some(ExportRegion::full()))?;
    if let Some(pad) = fields.get("pad") {
        region = region.read_pad(pad).map_err(|e| e.with_prefix("pad"))?;
    }
    region.validate()?;
    Ok(PixelOptions {
        sizing,
        region,
        transparent: field(fields, "transparent", Some(false))?,
        matte: field(fields, "matte", Some(None))?,
        ..PixelOptions::default()
    })
}

fn frame_rate(item: &Item) -> Result<FrameRate> {
    if let Some(text) = item.as_str() {
        let bad = || invalid("expected a positive fps ratio such as 30000/1001");
        let (n, d) = text.split_once('/').ok_or_else(bad)?;
        if !n.bytes().chain(d.bytes()).all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        return FrameRate::from_ratio(n.parse().map_err(|_| bad())?, d.parse().map_err(|_| bad())?)
            .map_err(|_| bad());
    }
    u32::decode(item, None).map(FrameRate::from)
}

impl VideoOptions {
    fn devices() -> [Self; 4] {
        [
            Mp4Options::h264().into(),
            WebmOptions::vp9().into(),
            MkvOptions::ffv1().into(),
            MovOptions::prores_422_hq().into(),
        ]
    }

    fn codec_name(&self) -> &'static str {
        match self {
            Self::Mp4(_) => "h264",
            Self::Webm(_) => "vp9",
            Self::Mkv(_) => "ffv1",
            Self::Mov(_) => "prores",
        }
    }

    fn fields(&self) -> Vec<Field> {
        let mut fields = vec![
            grammar::optional::<String>("device"),
            grammar::optional::<String>("codec"),
            grammar::optional::<u32>("fps"),
            grammar::optional::<ExportRegion>("region"),
            grammar::custom("pad", false, pad_schema),
            grammar::optional::<bool>("transparent"),
            grammar::optional::<Option<OpaqueColor>>("matte"),
        ];
        fields.extend_from_slice(SIZING);
        if matches!(self, Self::Webm(_) | Self::Mov(_)) {
            fields.push(grammar::custom("alpha", false, |_| {
                grammar::literal("preserve")
            }));
        }
        match self {
            Self::Mp4(_) => {}
            Self::Webm(_) => fields.push(grammar::custom(
                "crf",
                false,
                |_| json!({"type":"integer","minimum":0,"maximum":WebmOptions::MAX_CRF}),
            )),
            Self::Mkv(_) => fields.push(grammar::custom("pixel_format", false, |_| {
                grammar::literal("bgra8")
            })),
            Self::Mov(_) => fields.push(grammar::optional::<MovProfile>("profile")),
        }
        fields
    }

    fn read_device(mut self, item: &Item) -> Result<Self> {
        let fields = grammar::record_fields(item, &self.fields())?;
        if let Some(codec) = fields.get("codec") {
            if codec.as_str() != Some(self.codec_name()) {
                return Err(invalid(format!(
                    "{} codec must be {}",
                    self.name(),
                    self.codec_name()
                )));
            }
        }
        let fps = fields
            .get("fps")
            .map(|value| frame_rate(value).map_err(|e| e.with_prefix("fps")))
            .transpose()?;
        let pixels = pixels(fields)?;
        let preserve_alpha = match fields.get("alpha") {
            None => false,
            Some(value) if value.as_str() == Some("preserve") => true,
            Some(_) => return Err(invalid("video alpha must be preserve")),
        };
        match &mut self {
            Self::Mp4(o) => *o = Mp4Options { pixels, fps },
            Self::Webm(o) => {
                o.pixels = pixels;
                o.fps = fps;
                o.crf = field(fields, "crf", Some(o.crf))?;
                o.preserve_alpha = preserve_alpha;
            }
            Self::Mkv(o) => {
                o.pixels = pixels;
                o.fps = fps;
                if let Some(format) = fields.get("pixel_format") {
                    o.pixel_format = format
                        .as_str()
                        .ok_or_else(|| invalid("pixel_format requires bgra8"))?
                        .parse()
                        .map_err(|e: crate::Error| e.with_prefix("pixel_format"))?;
                }
            }
            Self::Mov(o) => {
                o.pixels = pixels;
                o.fps = fps;
                o.profile = field(fields, "profile", Some(o.profile))?;
                o.preserve_alpha = preserve_alpha;
            }
        }
        self.validate_fps()?;
        self.supports_alpha()?;
        Ok(self)
    }
}

impl Codec for VideoOptions {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let devices = grammar::any_of(Self::devices().map(|device| {
            let mut shape = grammar::record(ctx, &device.fields());
            shape["properties"]["device"] = grammar::literal(device.name());
            shape["properties"]["codec"] = grammar::literal(device.codec_name());
            shape["properties"]["fps"] = json!({"anyOf":[
                {"type":"integer","minimum":1,"maximum":device.max_fps()},
                {"type":"string","pattern":"^0*[1-9][0-9]*/0*[1-9][0-9]*$"}
            ]});
            if matches!(device, Self::Mov(_)) {
                shape = grammar::with(shape, json!({
                    "if":{"required":["alpha"]},
                    "then":{"required":["profile"],"properties":{"profile":{"const":"prores_4444"}}}
                }));
            }
            shape
        }));
        let names = grammar::names(SIZING);
        grammar::with(
            devices,
            json!({
                "allOf":[
                    grammar::at_most_one(&names),
                    {"properties":{"dpi":{"exclusiveMinimum":0},"scale":{"exclusiveMinimum":0},
                                   "width":{"minimum":1},"height":{"minimum":1}}},
                    {"not":{"required":["pad","region"],"properties":{"region":{"type":"object","required":["pad"]}}}},
                    {"if":{"required":["alpha"]},"then":{"properties":{"matte":{"const":false}}}}
                ]
            }),
        )
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("expected video options table"))?;
        let name = if let Some(device) = fields.get("device") {
            device
                .as_str()
                .ok_or_else(|| invalid("expected a video device name"))?
        } else if let Some(device) = base {
            device.name()
        } else {
            // Structural checking before the destination is known. Resolve
            // again with the actual path's device when executing the action.
            return Self::devices()
                .into_iter()
                .find_map(|device| device.read_device(item).ok())
                .ok_or_else(|| invalid("video options do not match any supported device"));
        };
        Self::devices()
            .into_iter()
            .find(|device| device.name() == name)
            .ok_or_else(|| invalid(format!("unknown video device {name:?}")))?
            .read_device(item)
    }
}

impl Encode for VideoOptions {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("device", self.name().into());
        fields.insert("codec", self.codec_name().into());
        if let Some(fps) = self.fps() {
            fields.insert(
                "fps",
                if fps.denominator() == 1 {
                    fps.numerator().encode()
                } else {
                    format!("{}/{}", fps.numerator(), fps.denominator()).into()
                },
            );
        }
        let preserve_alpha = match self {
            Self::Mp4(_) => false,
            Self::Webm(o) => {
                fields.insert("crf", o.crf.encode());
                o.preserve_alpha
            }
            Self::Mkv(o) => {
                fields.insert("pixel_format", o.pixel_format.name().into());
                false
            }
            Self::Mov(o) => {
                fields.insert("profile", o.profile.encode());
                o.preserve_alpha
            }
        };
        if preserve_alpha {
            fields.insert("alpha", "preserve".into());
        }
        let pixels = self.pixels();
        if let Some(size) = pixels.sizing {
            let Value::InlineTable(size) = size.encode() else {
                unreachable!("sampling declaration")
            };
            for (key, value) in size {
                fields.insert(&key, value);
            }
        }
        if pixels.region != ExportRegion::full() {
            fields.insert("region", pixels.region.encode());
        }
        if pixels.transparent {
            fields.insert("transparent", true.into());
        }
        if let Some(matte) = pixels.matte {
            fields.insert("matte", matte.encode());
        }
        fields.into()
    }
}
