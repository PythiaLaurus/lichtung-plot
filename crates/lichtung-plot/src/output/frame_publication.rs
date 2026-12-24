//! Publication consumes the output and duration from the same prepared occurrence.
use crate::animation::FrameDuration;
use std::{io::Write, path::Path, sync::Arc};

use super::{
    format::Encoding,
    frame_format::Device,
    publication,
    raster::{images, timed},
    video, Format, FrameFormat, PixelBuffer, PixelOptions, PngSizing,
};
use crate::{
    animation::{Frames, TimedOutput},
    errors::OperationPhase,
    operation::{self, OperationOptions},
    Output, Result,
};

fn samples(frames: &[TimedOutput], mut options: PixelOptions) -> Result<Vec<PixelBuffer>> {
    let outputs = frames.iter().map(TimedOutput::output).collect::<Vec<_>>();
    options.region = options.region.for_frames(&outputs)?;
    outputs
        .into_iter()
        .enumerate()
        .map(|(i, output)| {
            operation::checkpoint()?;
            output
                .scene()
                .pixels(&options, None)
                .map_err(|e| e.with_prefix(&format!("frame {i}")))
        })
        .collect()
}

fn animated(frames: &[TimedOutput], format: &Format, loop_count: u32) -> Result<Arc<[u8]>> {
    let durations = frames.iter().map(TimedOutput::duration).collect::<Vec<_>>();
    let pixels = samples(frames, format.pixel_options(PngSizing::Source))?;
    let bytes = match format.encoding {
        Encoding::Png => timed::apng(&pixels, &durations, loop_count, format.compression)?,
        Encoding::Gif => timed::gif(
            &pixels,
            &durations,
            loop_count,
            format
                .gif
                .as_deref()
                .unwrap_or(&super::format::Gif::default()),
        )?,
        Encoding::Webp(settings) => timed::webp(&pixels, &durations, loop_count, settings)?,
        Encoding::Avif(_) => {
            return images::avif(
                &pixels,
                format,
                images::Mode::Timed {
                    durations: &durations,
                    loop_count,
                },
            )
        }
        _ => unreachable!("validated timed image"),
    };
    Ok(bytes.into())
}

fn pairs(frames: &[TimedOutput]) -> Vec<(&Output, FrameDuration)> {
    frames.iter().map(|f| (f.output(), f.duration())).collect()
}

fn validate_sampling(pixels: &PixelOptions) -> Result<()> {
    pixels.region.validate()?;
    if let Some(size) = pixels.sizing {
        crate::render::svg_backend::validate_png_sizing(size)?;
    }
    Ok(())
}

impl FrameFormat {
    pub(crate) fn preflight(&self) -> Result<()> {
        match &self.0 {
            Device::Image { format, loop_count } => {
                Self::validate_image(format, *loop_count)?;
            }
            Device::Video(options) => {
                options.validate_fps()?;
                options.supports_alpha()?;
                validate_sampling(options.pixels())?;
            }
            Device::Archive(options) => options.validate()?,
            Device::Html(options) => validate_sampling(&options.pixels)?,
        }
        Ok(())
    }

    // Reject unrepresentable timing before any scientific callbacks or sampling.
    fn preflight_timing(&self, frames: &Frames) -> Result<()> {
        let times = frames.items.iter().map(|entry| entry.item.duration());
        match &self.0 {
            Device::Video(options) => {
                options.timing(times)?;
            }
            Device::Html(options) => {
                if let Some(format) = options.video {
                    let codec: super::VideoOptions = match format {
                        super::VideoFormat::Mp4 => super::Mp4Options::h264().into(),
                        super::VideoFormat::Webm => super::WebmOptions::vp9().into(),
                    };
                    codec.timing(times)?;
                }
            }
            Device::Image { format, loop_count } => {
                if matches!(format.encoding, Encoding::Avif(_)) {
                    images::Timing::new(&times.collect::<Vec<_>>(), *loop_count)?;
                } else {
                    for (i, dt) in times.enumerate() {
                        operation::check()?;
                        match format.encoding {
                            Encoding::Png => {
                                timed::fraction(i, dt)?;
                            }
                            Encoding::Gif => {
                                timed::gif_delay(i, dt)?;
                            }
                            Encoding::Webp(_) => {
                                timed::webp_delay(i, dt)?;
                            }
                            _ => unreachable!("validated timed image"),
                        }
                    }
                }
            }
            Device::Archive(_) => {}
        }
        Ok(())
    }

    fn encode_sequence(&self, frames: &[TimedOutput]) -> Result<Arc<[u8]>> {
        operation::phase(OperationPhase::Write)?;
        match &self.0 {
            Device::Image { format, loop_count } => animated(frames, format, *loop_count),
            Device::Video(options) => {
                let pixels = samples(frames, options.pixels().clone())?;
                let inputs = pixels
                    .iter()
                    .zip(frames.iter().map(TimedOutput::duration))
                    .collect::<Vec<_>>();
                Ok(video::encode(&inputs, options)?.into())
            }
            Device::Archive(options) => {
                let (outputs, durations): (Vec<_>, Vec<_>) = frames
                    .iter()
                    .map(|f| (f.output().clone(), f.duration()))
                    .unzip();
                super::delivery::archive(&outputs, Some(&durations), options, None)
            }
            Device::Html(options) => super::frame_html::encode(&pairs(frames), options),
        }
    }
}

macro_rules! save_frames {
    ($name:ident,$with:ident,$ty:ident,$description:literal) => {
        #[doc=$description]
        pub fn $name(&self, path: impl AsRef<Path>) -> Result<()> {
            self.save_with(path, super::$ty::default())
        }
        #[doc=concat!("Like [`Self::",stringify!($name),"`], with explicit settings.")]
        pub fn $with(&self, path: impl AsRef<Path>, options: super::$ty) -> Result<()> {
            self.save_with(path, options)
        }
    };
}

impl Frames {
    /// Write each occurrence to a separate image. Earlier files remain in
    /// place if installing a subsequent occurrence fails.
    pub fn write_sequence(
        &self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
        format: impl Into<Format>,
    ) -> Result<()> {
        self.write_sequence_with_operation(paths, format, &OperationOptions::default())
    }

    /// Validate names and install the independent images under one operation.
    pub fn write_sequence_with_operation(
        &self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
        format: impl Into<Format>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || {
            let format = format.into();
            format.validate_single()?;
            let outputs = self
                .freeze()?
                .into_iter()
                .map(|f| f.output().clone())
                .collect::<Vec<_>>();
            super::delivery::write_sequence(&outputs, paths, &format, None)
        })
    }

    save_frames!(
        apng,
        apng_with_options,
        ApngOptions,
        "Write an animated PNG, preserving the original durations."
    );
    save_frames!(
        gif,
        gif_with_options,
        GifAnimationOptions,
        "Write an animated GIF with centisecond delays."
    );
    save_frames!(
        webp,
        webp_with_options,
        WebpAnimationOptions,
        "Write an animated WebP with millisecond delays."
    );
    save_frames!(
        avif,
        avif_with_options,
        AvifAnimationOptions,
        "Write a timed AVIF sequence."
    );
    save_frames!(
        mp4,
        mp4_with_options,
        Mp4Options,
        "Write H.264 video in MP4."
    );
    save_frames!(
        webm,
        webm_with_options,
        WebmOptions,
        "Write VP9 video in WebM."
    );
    save_frames!(
        mkv,
        mkv_with_options,
        MkvOptions,
        "Write lossless FFV1 video in Matroska."
    );
    save_frames!(
        mov,
        mov_with_options,
        MovOptions,
        "Write ProRes video in QuickTime."
    );
    save_frames!(
        html,
        html_with_options,
        FrameHtmlOptions,
        "Write a standalone offline player."
    );
    save_frames!(
        archive,
        archive_with_options,
        ArchiveOptions,
        "Write the ordered frames and exact durations as an image archive."
    );

    /// Encode all occurrences without touching a destination.
    pub fn encode(&self, format: impl Into<FrameFormat>) -> Result<Arc<[u8]>> {
        self.encode_with_operation(format, &OperationOptions::default())
    }

    /// Encode all occurrences under one cancellation and progress observer.
    pub fn encode_with_operation(
        &self,
        format: impl Into<FrameFormat>,
        options: &OperationOptions,
    ) -> Result<Arc<[u8]>> {
        operation::run(options, || self.encode_inner(&format.into()))
    }

    fn encode_inner(&self, format: &FrameFormat) -> Result<Arc<[u8]>> {
        format.preflight()?;
        format.preflight_timing(self)?;
        format.encode_sequence(&self.freeze()?)
    }

    /// Write an entire frame collection at the stream's current position.
    pub fn write_to(&self, writer: &mut dyn Write, format: impl Into<FrameFormat>) -> Result<()> {
        self.write_to_with_operation(writer, format, &OperationOptions::default())
    }

    /// Prepare and encode before handing any bytes to the caller's writer.
    pub fn write_to_with_operation(
        &self,
        writer: &mut dyn Write,
        format: impl Into<FrameFormat>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || {
            publication::write_stream(writer, &self.encode_inner(&format.into())?)
        })
    }

    /// Atomically publish the complete animation or collection.
    /// The parent directory must exist. A matching suffix or alias is kept
    /// regardless of ASCII case; otherwise the default suffix is appended.
    /// Use [`FrameFormat::from_path`] to infer the device before saving.
    pub fn save_with(&self, path: impl AsRef<Path>, format: impl Into<FrameFormat>) -> Result<()> {
        self.save_with_operation(path, format, &OperationOptions::default())
    }

    /// Publish under one operation, including the final atomic replacement.
    pub fn save_with_operation(
        &self,
        path: impl AsRef<Path>,
        format: impl Into<FrameFormat>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || self.save_frames(path.as_ref(), &format.into()))
    }

    pub(crate) fn save_frames(&self, path: &Path, format: &FrameFormat) -> Result<()> {
        let bytes = self.encode_inner(format)?;
        publication::install(path, format.suffixes(), &bytes)
    }
}
