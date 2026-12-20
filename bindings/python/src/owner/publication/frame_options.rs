//! Python keyword arguments for timed files and offline playback.
use lichtung_plot::output::{
    FrameFormat, FrameHtmlOptions, FrameRate, MkvOptions, MovOptions, Mp4Options, PngSizing,
    VideoFormat, WebmOptions,
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyDict};

use super::{png_sizing, region, Kwargs};

// Runtime callers obtain OperationOptions separately, via Kwargs::operation.
pub(super) fn frame_format(
    py: Python<'_>,
    name: &str,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<FrameFormat> {
    let args = Kwargs(kwargs);
    match name {
        "apng" | "gif" | "webp" | "avif" => animated(py, name, &args),
        "mp4" | "webm" | "mkv" | "mov" => video(name, &args),
        "html" => html(&args),
        "zip" => super::delivery::zip(kwargs).map(FrameFormat::from),
        _ => Err(crate::data_error(format!("unknown frame format {name:?}"))),
    }
}

pub(crate) fn declared_frame_format(
    py: Python<'_>,
    name: &str,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<FrameFormat> {
    if let Some(fields) = kwargs {
        if fields.contains("cancel")? {
            return Err(PyTypeError::new_err("cancel is not a declaration option"));
        }
    }
    frame_format(py, name, kwargs)
}

fn loop_count(args: &Kwargs<'_, '_>) -> PyResult<u32> {
    if let Some(fields) = args.0 {
        if let Some(value) = fields.get_item("loop_count")? {
            return crate::input::numeric_argument(&value);
        }
    }
    Ok(1)
}

fn animated(py: Python<'_>, name: &str, args: &Kwargs<'_, '_>) -> PyResult<FrameFormat> {
    // Check names before extracting any value, including a one-shot GIF palette.
    // The still-image parser owns all value conversions and format validation.
    let mut fields = vec![
        "loop_count",
        "matte",
        "width",
        "height",
        "scale",
        "region",
        "pad",
        "transparent",
    ];
    let extra: &[&str] = match name {
        "apng" => &["dpi", "compression"],
        "gif" => &["palette", "dither", "threshold", "comment"],
        "webp" => &["dpi", "quality", "lossless"],
        "avif" => &[
            "dpi",
            "alpha",
            "icc",
            "exif",
            "xmp",
            "quality",
            "lossless",
            "speed",
            "chroma",
            "full_range",
            "pasp",
        ],
        _ => unreachable!(),
    };
    fields.extend_from_slice(extra);
    args.validate(&fields)?;
    let count = loop_count(args)?;
    if name == "avif" && i32::try_from(count.saturating_sub(1)).is_err() {
        return Err(crate::data_error("AVIF loop_count exceeds repetitionCount"));
    }
    let still = match args.0 {
        Some(kwargs) => kwargs.copy()?,
        None => PyDict::new(py),
    };
    if still.contains("loop_count")? {
        still.del_item("loop_count")?;
    }
    let format = Kwargs(Some(&still)).format(if name == "apng" { "png" } else { name })?;
    FrameFormat::animated(format, count).map_err(crate::native_error)
}

fn sizing(args: &Kwargs<'_, '_>) -> PyResult<Option<PngSizing>> {
    let size = png_sizing(
        args.number("dpi")?,
        args.number("width")?,
        args.number("height")?,
        args.number("scale")?,
    )?;
    match size {
        Some(PngSizing::Width(0) | PngSizing::Height(0)) => {
            return Err(crate::data_error("width and height must be positive"));
        }
        Some(PngSizing::Dpi(v) | PngSizing::Scale(v)) if !v.is_finite() || v <= 0.0 => {
            return Err(crate::data_error(
                "dpi and scale must be finite and positive",
            ));
        }
        _ => {}
    }
    match args.value::<String>("sizing")?.as_deref() {
        None => Ok(size),
        Some("source") if size.is_none() => Ok(Some(PngSizing::Source)),
        Some("source") => Err(crate::data_error(
            "sizing='source' excludes dpi, width, height and scale",
        )),
        Some(_) => Err(crate::data_error("sizing must be 'source'")),
    }
}

// All five native builders expose these same four sampling setters.
macro_rules! sampled {
    ($args:ident, $base:expr) => {{
        let mut options = $base
            .region(region::region(
                $args.get("region")?.as_ref(),
                $args.get("pad")?.as_ref(),
            )?)
            .transparent($args.value("transparent")?.unwrap_or(false));
        if let Some(size) = sizing($args)? {
            options = options.sizing(size);
        }
        if let Some(color) = $args.get("matte")? {
            options = options.matte(region::matte(&color)?);
        }
        options
    }};
}

fn frame_rate(name: &str, args: &Kwargs<'_, '_>, limit: u32) -> PyResult<Option<FrameRate>> {
    let fps = args
        .get("fps")?
        .as_ref()
        .map(super::duration::fps)
        .transpose()?;
    if fps.is_some_and(|rate| {
        rate.numerator() == 0
            || u64::from(rate.numerator()) > u64::from(limit) * u64::from(rate.denominator())
    }) {
        return Err(crate::data_error(format!(
            "{name} fps must be positive and at most {limit}"
        )));
    }
    Ok(fps)
}

fn video(name: &str, args: &Kwargs<'_, '_>) -> PyResult<FrameFormat> {
    let mut fields = vec![
        "codec",
        "fps",
        "sizing",
        "dpi",
        "width",
        "height",
        "scale",
        "region",
        "pad",
        "transparent",
        "matte",
    ];
    let (codec, extra, limit): (&str, &[&str], u32) = match name {
        "mp4" => ("h264", &[], 1_000_000_000),
        "webm" => ("vp9", &["crf", "alpha"], 1000),
        "mkv" => ("ffv1", &["pixel_format"], 1000),
        "mov" => ("prores", &["profile", "alpha"], 1_000_000_000),
        _ => unreachable!(),
    };
    fields.extend_from_slice(extra);
    args.validate(&fields)?;
    if args.value::<String>("codec")?.is_some_and(|s| s != codec) {
        return Err(crate::data_error(format!("{name} codec must be {codec}")));
    }
    let fps = frame_rate(name, args, limit)?;
    let preserve = match args.value::<String>("alpha")?.as_deref() {
        None => false,
        Some("preserve") => true,
        Some(_) => return Err(crate::data_error("video alpha must be 'preserve'")),
    };
    if preserve && args.get("matte")?.is_some() {
        return Err(crate::data_error(
            "cannot preserve video alpha with a matte",
        ));
    }
    macro_rules! finish {
        ($base:expr) => {{
            let mut options = sampled!(args, $base);
            if let Some(rate) = fps {
                options = options.fps(rate);
            }
            Ok(options.into())
        }};
    }
    match name {
        "mp4" => finish!(Mp4Options::h264()),
        "webm" => {
            let mut options = WebmOptions::vp9();
            if let Some(crf) = args.number::<u32>("crf")? {
                if crf > 63 {
                    return Err(crate::data_error("WebM VP9 crf must be in 0..=63"));
                }
                options = options.crf(crf);
            }
            if preserve {
                options = options.preserve_alpha();
            }
            finish!(options)
        }
        "mkv" => {
            if args
                .value::<String>("pixel_format")?
                .is_some_and(|s| s != "bgra8")
            {
                return Err(crate::data_error("MKV FFV1 requires bgra8"));
            }
            finish!(MkvOptions::ffv1())
        }
        "mov" => {
            let options = match args.value::<String>("profile")?.as_deref() {
                Some("prores_4444") if preserve => MovOptions::prores_4444().preserve_alpha(),
                Some("prores_4444") => MovOptions::prores_4444(),
                None | Some("prores_422_hq") if preserve => {
                    return Err(crate::data_error(
                        "MOV alpha='preserve' requires prores_4444",
                    ));
                }
                None | Some("prores_422_hq") => MovOptions::prores_422_hq(),
                Some(_) => {
                    return Err(crate::data_error(
                        "MOV profile must be 'prores_422_hq' or 'prores_4444'",
                    ))
                }
            };
            finish!(options)
        }
        _ => unreachable!(),
    }
}

fn html(args: &Kwargs<'_, '_>) -> PyResult<FrameFormat> {
    let mut fields = vec![
        "playback",
        "loop_count",
        "dpi",
        "width",
        "height",
        "scale",
        "region",
        "pad",
        "transparent",
        "matte",
    ];
    let playback = args.value::<String>("playback")?;
    if playback.as_deref() == Some("video") {
        fields.push("video");
    }
    args.validate(&fields)?;
    let options = match playback.as_deref() {
        None | Some("frames") => FrameHtmlOptions::frames(),
        Some("video") => {
            let video = match args.value::<String>("video")?.as_deref() {
                Some("webm") => VideoFormat::Webm,
                Some("mp4") => VideoFormat::Mp4,
                _ => {
                    return Err(crate::data_error(
                        "playback='video' requires video='webm' or video='mp4'",
                    ))
                }
            };
            FrameHtmlOptions::video(video)
        }
        Some(_) => return Err(crate::data_error("playback must be 'frames' or 'video'")),
    };
    Ok(sampled!(args, options).loop_count(loop_count(args)?).into())
}
