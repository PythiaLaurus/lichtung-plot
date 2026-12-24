//! Publication width presets independent of themes and reading context.

use crate::layout::{RootSize, SizeUnit};
use crate::style::OpaqueColor;
use crate::{Error, Result};

/// Target publication preset for final-size preflight review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PublicationPreset {
    /// Nature portfolio print column presets (89 mm / 183 mm, 170 mm max height).
    Nature,
    /// Science (AAAS) print column presets (57 mm / 121 mm / 184 mm).
    Science,
    /// ACM CHI (`sigconf`) column presets (3.42 in / 7 in), without mandatory
    /// figure font thresholds.
    Chi,
    /// Caller-supplied target width in millimeters without preset thresholds.
    Custom,
}

impl PublicationPreset {
    /// Stable lowercase preset identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nature => "nature",
            Self::Science => "science",
            Self::Chi => "chi",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Sampling {
    Disabled,
    DpiBits(u64),
    Width(u32),
}

/// Target final-size publication specification, independent of [`crate::Theme`].
///
/// Use [`Self::width_mm`] with `size_with_unit(..., SizeUnit::Millimeter)` when
/// authoring at final print size, or pass a specification to
/// [`crate::Output::publication_report`] to inspect a frozen output scaled
/// proportionally to that target width. Reports sample the full page at
/// 450 DPI for Nature main figures and CHI, 300 DPI for Science and custom
/// widths, retaining native paper and adding no matte. CHI uses the higher
/// sampling setting by library choice. Sampling changes neither exports nor
/// the effective resolution of fixed raster placements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicationSpec {
    preset: PublicationPreset,
    columns: Option<u8>,
    width_mm_bits: u64,
    width_in_bits: Option<u64>,
    sampling: Sampling,
    transparent: bool,
    matte: Option<OpaqueColor>,
}

impl PublicationSpec {
    fn new(
        preset: PublicationPreset,
        columns: Option<u8>,
        width_mm: f64,
        width_in: Option<f64>,
    ) -> Self {
        let dpi: f64 = match preset {
            PublicationPreset::Nature | PublicationPreset::Chi => 450.,
            PublicationPreset::Science | PublicationPreset::Custom => 300.,
        };
        Self {
            preset,
            columns,
            width_mm_bits: width_mm.to_bits(),
            width_in_bits: width_in.map(f64::to_bits),
            sampling: Sampling::DpiBits(dpi.to_bits()),
            transparent: false,
            matte: None,
        }
    }

    /// Nature column width preset: 1 column (89 mm) or 2 columns (183 mm).
    pub fn nature(columns: u8) -> Result<Self> {
        let width_mm: f64 = match columns {
            1 => 89.0,
            2 => 183.0,
            _ => {
                return Err(Error::Data(
                    format!(
                        "Nature publication preset supports 1 (89 mm) or 2 (183 mm) columns; got {columns}"
                    )
                    .into(),
                ))
            }
        };
        Ok(Self::new(
            PublicationPreset::Nature,
            Some(columns),
            width_mm,
            None,
        ))
    }

    /// Science column width preset: 1 (57 mm), 2 (121 mm), or 3 (184 mm) columns.
    pub fn science(columns: u8) -> Result<Self> {
        let width_mm: f64 = match columns {
            1 => 57.0,
            2 => 121.0,
            3 => 184.0,
            _ => {
                return Err(Error::Data(
                    format!(
                        "Science publication preset supports 1 (57 mm), 2 (121 mm) or 3 (184 mm) columns; got {columns}"
                    )
                    .into(),
                ))
            }
        };
        Ok(Self::new(
            PublicationPreset::Science,
            Some(columns),
            width_mm,
            None,
        ))
    }

    /// ACM CHI (`sigconf`) column width preset: 1 column (3.42 in) or 2 columns (7 in).
    pub fn chi(columns: u8) -> Result<Self> {
        let (width_in, width_mm): (f64, f64) = match columns {
            1 => (3.42, 86.868),
            2 => (7.0, 177.8),
            _ => {
                return Err(Error::Data(
                    format!(
                        "CHI (sigconf) publication preset supports 1 (3.42 in) or 2 (7 in) columns; got {columns}"
                    )
                    .into(),
                ))
            }
        };
        Ok(Self::new(
            PublicationPreset::Chi,
            Some(columns),
            width_mm,
            Some(width_in),
        ))
    }

    /// Generic publication target width in millimeters, without preset thresholds.
    pub fn custom(width_mm: f64) -> Result<Self> {
        if !width_mm.is_finite() || width_mm <= 0.0 {
            return Err(Error::Data(
                format!("custom publication width must be finite and positive; got {width_mm}")
                    .into(),
            ));
        }
        RootSize::with_unit(width_mm, width_mm, SizeUnit::Millimeter).map_err(|_| {
            Error::Data(
                format!(
                    "custom publication width must be representable in millimeters; got {width_mm}"
                )
                .into(),
            )
        })?;
        Ok(Self::new(PublicationPreset::Custom, None, width_mm, None))
    }

    /// Sample at a positive finite DPI at the final physical width, replacing
    /// any previous sampling request. Each dimension rounds independently.
    pub fn dpi(mut self, dpi: f64) -> Result<Self> {
        if !dpi.is_finite() || dpi <= 0.0 {
            return Err(Error::Data(
                "publication dpi must be positive and finite".into(),
            ));
        }
        self.sampling = Sampling::DpiBits(dpi.to_bits());
        Ok(self)
    }

    /// Sample at a fixed positive pixel width, replacing any previous sampling
    /// request. The proportional height rounds up.
    pub fn raster_width_px(mut self, width: u32) -> Result<Self> {
        if width == 0 {
            return Err(Error::Data(
                "publication raster_width_px must be positive".into(),
            ));
        }
        self.sampling = Sampling::Width(width);
        Ok(self)
    }

    /// Skip rasterization while retaining all frozen-page measurements.
    #[must_use]
    pub const fn without_sampling(mut self) -> Self {
        self.sampling = Sampling::Disabled;
        self
    }

    /// Remove native structural paper before sampling.
    #[must_use]
    pub const fn transparent(mut self, value: bool) -> Self {
        self.transparent = value;
        self
    }

    /// Composite the sampled page over this opaque sRGB background.
    #[must_use]
    pub const fn matte(mut self, value: Option<OpaqueColor>) -> Self {
        self.matte = value;
        self
    }

    /// Requested final-size density, if sampling by DPI.
    pub const fn get_dpi(self) -> Option<f64> {
        match self.sampling {
            Sampling::DpiBits(bits) => Some(f64::from_bits(bits)),
            _ => None,
        }
    }

    /// Requested width, if sampling at a fixed device width.
    pub const fn get_raster_width_px(self) -> Option<u32> {
        match self.sampling {
            Sampling::Width(width) => Some(width),
            _ => None,
        }
    }

    /// Whether sampling removes native structural paper.
    pub const fn get_transparent(self) -> bool {
        self.transparent
    }

    /// Background used for final compositing, if requested.
    pub const fn get_matte(self) -> Option<OpaqueColor> {
        self.matte
    }

    /// Selected preset.
    #[must_use]
    pub const fn preset(self) -> PublicationPreset {
        self.preset
    }

    /// Selected column count for named presets, or `None` for [`Self::custom`].
    #[must_use]
    pub const fn columns(self) -> Option<u8> {
        self.columns
    }

    /// Target publication width in millimeters, suitable for `size_with_unit`.
    #[must_use]
    pub const fn width_mm(self) -> f64 {
        f64::from_bits(self.width_mm_bits)
    }

    /// Target publication width in international inches (1 in = 25.4 mm).
    #[must_use]
    pub fn width_in(self) -> f64 {
        self.width_in_bits
            .map_or_else(|| self.width_mm() / 25.4, f64::from_bits)
    }

    /// Documented maximum figure height in millimeters when the preset specifies one.
    #[must_use]
    pub const fn max_height_mm(self) -> Option<f64> {
        match self.preset {
            PublicationPreset::Nature => Some(170.0),
            PublicationPreset::Science | PublicationPreset::Chi | PublicationPreset::Custom => None,
        }
    }

    pub(super) const fn authored_inches(self) -> Option<f64> {
        match self.width_in_bits {
            Some(bits) => Some(f64::from_bits(bits)),
            None => None,
        }
    }
}
