//! Animation options form a single device table. Only a ZIP contains a
//! second declaration, for the still-image format shared with page archives.
use super::{
    ArchiveOptions, Device, Format, FrameFormat, FrameHtmlOptions, PngSizing, VideoOptions,
};
use crate::{
    output::VideoFormat,
    recipe::{
        codec::{choice, field, invalid, table, Codec, Encode},
        schema::{self as grammar, Schema},
    },
    Result,
};
use serde_json::{json, Value as Shape};
use toml_edit::{InlineTable, Item, Table, TableLike, Value};

choice!(VideoFormat { Webm => "webm", Mp4 => "mp4" });

// Both projections keep Format's common constraints and closed device records.
fn image_records(schema: &mut Shape) -> &mut Vec<Shape> {
    schema["anyOf"]
        .as_array_mut()
        .expect("Format device records")
}

impl Codec for ArchiveOptions {
    fn schema(ctx: &mut Schema) -> Shape {
        // No suffix inside the ZIP: only PNG can omit its device.
        let mut image = Format::schema(ctx);
        for record in image_records(&mut image) {
            if record["properties"]["device"]["const"] != "png" {
                record["required"] = json!(["device"]);
            }
        }
        grammar::object([("device", grammar::literal("zip")), ("image", image)], &[])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["device", "image"])?;
        if fields
            .get("device")
            .is_some_and(|v| v.as_str() != Some("zip"))
        {
            return Err(invalid("archive device must be zip"));
        }
        Ok(Self::images(field(fields, "image", Some(Format::png()))?))
    }
}

impl Encode for ArchiveOptions {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("device", "zip".into());
        fields.insert("image", self.format.encode());
        fields.into()
    }
}

// Total plays, including the first. GIF and AVIF store extra repetitions.
fn images() -> [(&'static str, Format, u32); 4] {
    [
        ("apng", Format::png(), u32::MAX),
        ("gif", Format::gif(), u32::from(u16::MAX) + 1),
        ("webp", Format::webp(), u32::from(u16::MAX)),
        ("avif", Format::avif(), i32::MAX as u32 + 1),
    ]
}

fn timed_schema(ctx: &mut Schema) -> Shape {
    let mut schema = Format::schema(ctx);
    let devices = images();
    let records = image_records(&mut schema);
    records.retain_mut(|record| {
        let properties = &mut record["properties"];
        let Some((name, _, limit)) = devices
            .iter()
            .find(|(_, format, _)| properties["device"]["const"] == format.name())
        else {
            return false;
        };
        properties["device"] = grammar::literal(*name);
        properties["loop_count"] = json!({"type":"integer","minimum":0,"maximum":limit});
        true
    });

    // Both HTML modes expose PNG's sampling options without encoder controls.
    let mut frames = records
        .iter()
        .find(|r| r["properties"]["device"]["const"] == "apng")
        .expect("PNG sampling options")
        .clone();
    let props = frames["properties"].as_object_mut().expect("PNG fields");
    props.remove("compression");
    props.insert("device".into(), grammar::literal("html"));
    props.insert("playback".into(), grammar::literal("frames"));
    let mut video = frames.clone();
    video["properties"]["playback"] = grammar::literal("video");
    video["properties"]["video"] = ctx.reference::<VideoFormat>();
    video["required"] = json!(["playback", "video"]);
    records.extend([frames, video]);

    grammar::with(
        schema,
        json!({"properties":{
            "dpi":{"exclusiveMinimum":0}, "scale":{"exclusiveMinimum":0},
            "width":{"minimum":1}, "height":{"minimum":1}
        }}),
    )
}

fn still(fields: &dyn TableLike, format: Format, extra: &[&str]) -> Result<Format> {
    let image: Table = fields
        .iter()
        .filter(|(name, _)| !matches!(*name, "device" | "loop_count") && !extra.contains(name))
        .map(|(name, value)| (name, value.clone()))
        .collect();
    Format::decode(&Item::Table(image), Some(format))
}

fn animated(fields: &dyn TableLike, format: Format, limit: u32) -> Result<FrameFormat> {
    let count = field(fields, "loop_count", Some(1u32))?;
    if count > limit {
        return Err(invalid(format!(
            "loop_count exceeds {limit} plays for {}",
            format.suffix()
        )));
    }
    FrameFormat::animated(still(fields, format, &[])?, count)
}

fn html(fields: &dyn TableLike) -> Result<FrameFormat> {
    let mut options = match field(fields, "playback", Some(String::from("frames")))?.as_str() {
        "frames" if fields.get("video").is_none() => FrameHtmlOptions::frames(),
        "frames" => return Err(invalid("video requires playback=\"video\"")),
        "video" => FrameHtmlOptions::video(field(fields, "video", None)?),
        _ => return Err(invalid("playback must be frames or video")),
    };
    if fields.get("compression").is_some() {
        return Err(invalid("HTML playback does not accept compression"));
    }
    let png = still(fields, Format::png(), &["playback", "video"])?;
    let mut pixels = png.pixel_options(PngSizing::Source);
    // Rendering resolves missing sizes. Keep that omission distinct from an
    // explicit sizing="source" in the declaration.
    if !["sizing", "dpi", "width", "height", "scale"]
        .iter()
        .any(|k| fields.get(k).is_some())
    {
        pixels.sizing = None;
    }
    options.pixels = pixels;
    Ok(options
        .loop_count(field(fields, "loop_count", Some(1))?)
        .into())
}

fn timed_fields(format: &Format, name: &str, count: u32) -> InlineTable {
    let Value::InlineTable(mut fields) = format.encode() else {
        unreachable!("image declaration")
    };
    fields.insert("device", name.into());
    fields.insert("loop_count", count.encode());
    fields
}

fn encode_html(options: &FrameHtmlOptions) -> Value {
    let pixels = &options.pixels;
    let mut png = Format::png()
        .region(pixels.region.clone())
        .transparent(pixels.transparent);
    if let Some(size) = pixels.sizing {
        png = png.sizing(size);
    }
    if let Some(matte) = pixels.matte {
        png = png.matte(matte);
    }
    let mut fields = timed_fields(&png, "html", options.loops);
    if let Some(video) = options.video {
        fields.insert("playback", "video".into());
        fields.insert("video", video.encode());
    } else {
        fields.insert("playback", "frames".into());
    }
    fields.into()
}

impl Codec for FrameFormat {
    fn schema(ctx: &mut Schema) -> Shape {
        grammar::any_of([
            timed_schema(ctx),
            ctx.reference::<VideoOptions>(),
            ctx.reference::<ArchiveOptions>(),
        ])
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("expected animation options table"))?;
        let device = if let Some(value) = fields.get("device") {
            value
                .as_str()
                .ok_or_else(|| invalid("expected an animation device name"))?
        } else if let Some(format) = base {
            if let Device::Video(video) = format.0 {
                return VideoOptions::decode(item, Some(video)).map(Self::from);
            }
            &format.suffix()[1..]
        } else {
            // Structural validation only. Execution decodes the original
            // table again with the device inferred from the final path.
            return images()
                .into_iter()
                .find_map(|(_, format, limit)| animated(fields, format, limit).ok())
                .or_else(|| VideoOptions::decode(item, None).ok().map(Self::from))
                .or_else(|| ArchiveOptions::decode(item, None).ok().map(Self::from))
                .or_else(|| html(fields).ok())
                .ok_or_else(|| invalid("animation options do not match any supported device"));
        };
        match device {
            "zip" => ArchiveOptions::decode(item, None).map(Self::from),
            "html" => html(fields),
            "mp4" | "webm" | "mkv" | "mov" => VideoOptions::decode(item, None).map(Self::from),
            _ => {
                let (_, format, limit) = images()
                    .into_iter()
                    .find(|(name, _, _)| *name == device)
                    .ok_or_else(|| invalid(format!("unknown animation device {device:?}")))?;
                animated(fields, format, limit)
            }
        }
    }
}

impl Encode for FrameFormat {
    fn encode(&self) -> Value {
        match &self.0 {
            Device::Image { format, loop_count } => {
                timed_fields(format, &self.suffix()[1..], *loop_count).into()
            }
            Device::Video(video) => video.encode(),
            Device::Archive(archive) => archive.encode(),
            Device::Html(options) => encode_html(options),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toml_edit::DocumentMut;

    fn read(text: &str, base: Option<FrameFormat>) -> Result<FrameFormat> {
        FrameFormat::decode(text.parse::<DocumentMut>().unwrap().as_item(), base)
    }

    #[test]
    fn animation_devices_round_trip_with_and_without_a_destination() -> Result<()> {
        for (path, name, text) in [
            ("f.png", "apng", "compression='high'\nloop_count=3"),
            (
                "f.gif",
                "gif",
                "threshold=0.25\npalette='exact'\nloop_count=65536",
            ),
            ("f.webp", "webp", "lossless=true\nwidth=321\nloop_count=0"),
            ("f.avifs", "avif", "chroma='444'\nspeed=5\nquality=72"),
            ("f.mp4", "mp4", "codec='h264'\nmatte='#ffffff'"),
            ("f.webm", "webm", "alpha='preserve'\ncrf=24\nfps=30"),
            ("f.mkv", "mkv", "pixel_format='bgra8'"),
            ("f.mov", "mov", "profile='prores_4444'\nalpha='preserve'"),
            (
                "f.zip",
                "zip",
                "image={device='gif',dither='floyd_steinberg'}",
            ),
            (
                "f.htm",
                "html",
                "playback='frames'\nregion='tight'\npad='layout'\nloop_count=3",
            ),
            (
                "f.html",
                "html",
                "playback='video'\nvideo='webm'\nsizing='source'\ntransparent=true",
            ),
            (
                "f.html",
                "html",
                "playback='video'\nvideo='mp4'\nwidth=640\nmatte='#ffffff'",
            ),
        ] {
            // Admission without a destination must not bind a device.
            assert!(read(text, None).is_ok(), "{text}");
            let options = read(text, Some(FrameFormat::from_path(path)?))?;
            let encoded = Item::Value(options.encode());
            assert_eq!(encoded.get("device").and_then(Item::as_str), Some(name));
            assert_eq!(encoded.get("fps").is_some(), text.contains("fps="));
            assert_eq!(encoded.get("sizing").is_some(), text.contains("sizing="));
            let other = if name == "mp4" {
                "other.gif"
            } else {
                "other.mp4"
            };
            assert_eq!(
                FrameFormat::decode(&encoded, Some(FrameFormat::from_path(other)?))?,
                options
            );
        }
        Ok(())
    }

    #[test]
    fn archive_and_playback_defaults_preserve_omitted_sampling() -> Result<()> {
        let zip = ArchiveOptions::images(Format::png());
        assert_eq!(read("device='zip'", None)?, FrameFormat::from(zip.clone()));
        assert_eq!(
            ArchiveOptions::decode(&Item::Value(zip.encode()), None)?,
            zip
        );
        let image = "image={scale=1.5}".parse::<DocumentMut>().unwrap();
        assert_eq!(
            ArchiveOptions::decode(image.as_item(), None)?,
            ArchiveOptions::images(Format::png().sizing(PngSizing::Scale(1.5)))
        );
        assert_eq!(
            read("device='html'", None)?,
            FrameFormat::from(FrameHtmlOptions::frames())
        );
        assert_eq!(
            read(
                "device='html'\nplayback='video'\nvideo='webm'\nloop_count=0",
                None
            )?,
            FrameFormat::from(FrameHtmlOptions::video(VideoFormat::Webm).loop_count(0))
        );
        Ok(())
    }

    #[test]
    fn animation_options_are_closed_per_receiver() -> Result<()> {
        for text in [
            "device='png'",
            "device='apng'\nfps=20",
            "device='gif'\nloop_count=65537",
            "device='webp'\nloop_count=65536",
            "device='webp'\nlossless=true\nquality=90",
            "device='avif'\nloop_count=2147483649",
            "device='avif'\nprimary=0",
            "device='webm'\nloop_count=1",
            "device='zip'\nwidth=400",
            "device='zip'\nimage={device='gif',loop_count=3}",
            "device='zip'\nimage={quality=50}",
            "device='html'\ncompression='fast'",
            "device='html'\nplayback='frames'\nvideo='mp4'",
            "device='html'\nplayback='video'",
            "device='html'\nplayback='video'\nvideo='mkv'",
            "device='html'\nplayback='video'\nvideo='mp4'\nfps=20",
            "playback='frames'\nscale=1\nwidth=320",
            "loop_count=1\nfps=20",
        ] {
            assert!(read(text, None).is_err(), "{text}");
        }
        assert!(read("loop_count=3", Some(FrameFormat::from_path("f.mov")?)).is_err());
        assert!(read("crf=20", Some(FrameFormat::from_path("f.png")?)).is_err());
        Ok(())
    }
}
