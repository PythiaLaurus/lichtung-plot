//! Explicit selection of a currently implemented publication device.

use super::{PngCompression, PngOptions, PngSizing};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Svg,
    Png,
}

/// One single-image device and its call-local options. An omitted PNG size
/// is resolved by the actual receiver at publication time.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Format {
    pub(crate) encoding: Encoding,
    preserve_text: Option<bool>,
    sizing: Option<PngSizing>,
    compression: Option<PngCompression>,
}

impl Format {
    /// Outlined SVG by default.
    pub const fn svg() -> Self {
        Self {
            encoding: Encoding::Svg,
            preserve_text: None,
            sizing: None,
            compression: None,
        }
    }

    /// PNG with balanced compression and receiver-dependent default sizing.
    pub const fn png() -> Self {
        Self {
            encoding: Encoding::Png,
            ..Self::svg()
        }
    }

    /// Select actual retained text instead of frozen glyph outlines in SVG.
    pub const fn preserve_text(mut self, preserve: bool) -> Self {
        self.preserve_text = Some(preserve);
        self
    }

    /// Explicit PNG sampling, independent of the receiver's default.
    pub const fn sizing(mut self, sizing: PngSizing) -> Self {
        self.sizing = Some(sizing);
        self
    }

    /// Set PNG compression independently of sampling.
    pub const fn compression(mut self, compression: PngCompression) -> Self {
        self.compression = Some(compression);
        self
    }

    /// Conventional extension of the selected encoder, including its dot.
    pub const fn suffix(&self) -> &'static str {
        match self.encoding {
            Encoding::Svg => ".svg",
            Encoding::Png => ".png",
        }
    }

    /// Internet media type of the resulting complete byte stream.
    pub const fn mime_type(&self) -> &'static str {
        match self.encoding {
            Encoding::Svg => "image/svg+xml",
            Encoding::Png => "image/png",
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match self.encoding {
            Encoding::Svg if self.sizing.is_some() || self.compression.is_some() => Err(
                Error::Data("PNG sizing and compression require Format::png()".into()),
            ),
            Encoding::Png if self.preserve_text.is_some() => {
                Err(Error::Data("preserve_text requires Format::svg()".into()))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn retains_text(&self) -> bool {
        self.preserve_text.unwrap_or(false)
    }

    pub(crate) fn png_options(&self, default: PngSizing) -> PngOptions {
        PngOptions {
            sizing: self.sizing.unwrap_or(default),
            compression: self.compression.unwrap_or_default(),
        }
    }
}

impl From<PngOptions> for Format {
    fn from(options: PngOptions) -> Self {
        Self::png()
            .sizing(options.sizing)
            .compression(options.compression)
    }
}
