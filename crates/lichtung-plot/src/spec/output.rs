//! Call-local PNG publication options.

/// PNG export options. Defaults to 300 DPI and balanced compression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PngOptions {
    /// How the output PNG pixel dimensions are chosen.
    pub sizing: PngSizing,
    /// PNG encoder compression preset.
    pub compression: PngCompression,
}

impl Default for PngOptions {
    fn default() -> Self {
        Self {
            sizing: PngSizing::Dpi(300.0),
            compression: PngCompression::Balanced,
        }
    }
}

/// Mutually exclusive sampling modes for raster images, pixels and frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PngSizing {
    /// Use the source dimensions at one sample per CSS pixel.
    Source,
    /// Sample at the requested DPI using 96 CSS pixels per inch.
    /// Still PNG files also store the density. Device support varies.
    Dpi(f64),
    /// Multiply the source width and height by this scale factor.
    Scale(f64),
    /// Set the output width in pixels and preserve aspect ratio.
    Width(u32),
    /// Set the output height in pixels and preserve aspect ratio.
    Height(u32),
}

/// High-level PNG compression presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PngCompression {
    /// Do not compress. Fastest, largest files.
    None,
    /// Prefer encoding speed over file size.
    Fast,
    /// Balance encoding speed and file size.
    #[default]
    Balanced,
    /// Spend more time for smaller files.
    High,
}
