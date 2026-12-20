//! Standalone playback of a finite sequence of frozen scenes.

use crate::animation::FrameDuration;
use std::{fmt::Write as _, sync::Arc};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use sha2::{Digest, Sha256};

use super::{ExportRegion, Mp4Options, PixelOptions, PngCompression, PngSizing, WebmOptions};
use crate::{operation, style::OpaqueColor, Error, Output, Result};

/// The actual media embedded in an HTML video player. Playback requires
/// browser support for the selected codec, including VP9 alpha when used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VideoFormat {
    /// VP9, with a separate alpha stream for non-opaque pictures.
    Webm,
    /// H.264, requiring even dimensions and opaque pictures.
    Mp4,
}

/// A single offline HTML document with play, pause, replay and seek controls.
/// Initially paused. Defaults to a single pass at the original frame timings.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct FrameHtmlOptions {
    pub(super) video: Option<VideoFormat>,
    pub(super) pixels: PixelOptions,
    pub(super) loops: u32,
}

impl Default for FrameHtmlOptions {
    fn default() -> Self {
        Self {
            video: None,
            pixels: PixelOptions::default(),
            loops: 1,
        }
    }
}

impl FrameHtmlOptions {
    /// Embed a PNG for each occurrence, by default at source resolution.
    pub fn frames() -> Self {
        Self::default()
    }

    /// Embed one silent video, without resampling time or changing formats.
    pub fn video(format: VideoFormat) -> Self {
        Self {
            video: Some(format),
            ..Self::frames()
        }
    }

    /// Total complete passes. Zero repeats indefinitely.
    pub const fn loop_count(mut self, count: u32) -> Self {
        self.loops = count;
        self
    }

    /// Select the common publication frame.
    pub fn region(mut self, region: ExportRegion) -> Self {
        self.pixels = self.pixels.region(region);
        self
    }

    /// Sample every frame at this size.
    pub fn sizing(mut self, sizing: PngSizing) -> Self {
        self.pixels = self.pixels.sizing(sizing);
        self
    }

    /// Remove structural paper before sampling.
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.pixels = self.pixels.transparent(transparent);
        self
    }

    /// Composite over this opaque sRGB background before encoding.
    pub fn matte(mut self, matte: OpaqueColor) -> Self {
        self.pixels = self.pixels.matte(matte);
        self
    }
}

const PLAYER: &str = include_str!("frame_html/player.js");
const STYLE: &str = "body{font:1rem system-ui}img,video{max-width:100%;height:auto}\
    fieldset{border:0;padding:0}button,input{font:inherit}input{width:min(28rem,90%)}";

// Only integer ratios, fixed markup and base64 enter the document. In particular,
// plot labels and asset URLs never enter HTML or executable script contexts.
pub(crate) fn encode(
    frames: &[(&Output, FrameDuration)],
    options: &FrameHtmlOptions,
) -> Result<Arc<[u8]>> {
    operation::checkpoint()?;
    let outputs = frames.iter().map(|&(output, _)| output).collect::<Vec<_>>();
    let mut pixels = options.pixels.clone();
    pixels.region = pixels.region.for_frames(&outputs)?;
    let mut html = header(frames, options.loops)?;
    if let Some(format) = options.video {
        embed_video(&mut html, frames, &pixels, format)
            .map_err(|e| e.with_prefix(&format!("HTML {format:?} video")))?;
    } else {
        for (index, &(output, _)) in frames.iter().enumerate() {
            operation::checkpoint()?;
            let at_frame = |e: Error| e.with_prefix(&format!("HTML frame {index}"));
            let png = output
                .scene()
                .encode_png(&pixels, PngCompression::default())
                .map_err(at_frame)?;
            let hidden = if index == 0 { "" } else { " hidden" };
            write!(
                html,
                r#"<img{hidden} alt="Frame {} of {}" src="data:image/png;base64,"#,
                index + 1,
                frames.len()
            )
            .unwrap();
            embed(&mut html, &png).map_err(at_frame)?;
            html.push_str("\">\n");
        }
    }
    write!(
        html,
        r#"<fieldset disabled>
<legend>Playback</legend>
<button id="toggle">Play</button> <button id="replay">Replay</button>
<label>Time (ms) <input id="seek" type="range" min="0" step="any" value="0"></label>
<p id="position"></p></fieldset>
<p role="status">Loading animation…</p>
<noscript>Enable JavaScript to play this animation.</noscript>
</main><script>{PLAYER}</script></body></html>"#
    )
    .unwrap();
    operation::checkpoint()?;
    Ok(Arc::from(html.into_bytes()))
}

fn header(frames: &[(&Output, FrameDuration)], loops: u32) -> Result<String> {
    let hash = |text: &str| STANDARD.encode(Sha256::digest(text));
    let mut html = format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; img-src data:; media-src data:; script-src 'sha256-{}'; style-src 'sha256-{}'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Plot animation</title><style>{STYLE}</style></head>
<body><main data-loops="{loops}" data-ends-seconds=""#,
        hash(PLAYER),
        hash(STYLE),
    );
    let mut total = FrameDuration::ZERO;
    for (i, &(_, duration)) in frames.iter().enumerate() {
        operation::check()?;
        if duration.is_zero() {
            return Err(Error::Data(
                format!("HTML frame {i} duration must be positive").into(),
            ));
        }
        total = total
            .checked_add(duration)
            .ok_or_else(|| Error::Data(format!("HTML duration overflow at frame {i}").into()))?;
        if i != 0 {
            html.push(' ');
        }
        write!(html, "{total}").unwrap();
    }
    html.push_str("\">\n");

    Ok(html)
}

fn embed_video(
    html: &mut String,
    frames: &[(&Output, FrameDuration)],
    pixels: &PixelOptions,
    format: VideoFormat,
) -> Result<()> {
    let mut samples = Vec::with_capacity(frames.len());
    let mut alpha = false;
    for (index, &(output, duration)) in frames.iter().enumerate() {
        operation::checkpoint()?;
        let sample = output
            .scene()
            .pixels(pixels, None)
            .map_err(|e| e.with_prefix(&format!("frame {index}")))?;
        if format == VideoFormat::Webm && !alpha {
            alpha = sample.as_bytes().chunks_exact(4).any(|px| px[3] != 255);
        }
        samples.push((sample, duration));
    }
    let codec: super::VideoOptions = match format {
        VideoFormat::Webm if alpha => WebmOptions::vp9().preserve_alpha().into(),
        VideoFormat::Webm => WebmOptions::vp9().into(),
        VideoFormat::Mp4 => Mp4Options::h264().into(),
    };
    let refs: Vec<_> = samples.iter().map(|(p, dt)| (p, *dt)).collect();
    let video = super::video::encode(&refs, &codec)?;
    write!(html, r#"<video muted playsinline preload="auto" aria-label="Plot animation" src="data:video/{};base64,"#, codec.name()).unwrap();
    embed(html, &video)?;
    html.push_str("\"></video>\n");
    Ok(())
}

fn embed(html: &mut String, bytes: &[u8]) -> Result<()> {
    let size = base64::encoded_len(bytes.len(), true)
        .ok_or_else(|| Error::Render("HTML media length overflow".into()))?;
    // Leave room for the data: prefix within a 512 MiB URL.
    if size > 512 * 1024 * 1024 - 32 {
        return Err(Error::Render(
            "embedded HTML media URL exceeds 512 MiB".into(),
        ));
    }
    html.try_reserve(size)
        .map_err(|e| Error::Render(format!("cannot embed HTML media: {e}").into()))?;
    STANDARD.encode_string(bytes, html);
    Ok(())
}

#[cfg(test)]
mod tests;
