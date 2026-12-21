//! Publication width presets independent of themes and reading context.

use crate::layout::{RootSize, SizeUnit};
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

/// Target final-size publication specification, independent of [`crate::Theme`].
///
/// Use [`Self::width_mm`] with `size_with_unit(..., SizeUnit::Millimeter)` when
/// authoring at final print size, or pass a specification to
/// [`crate::Output::publication_report`] to inspect a frozen output scaled
/// proportionally to that target width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicationSpec {
    preset: PublicationPreset,
    columns: Option<u8>,
    width_mm_bits: u64,
    width_in_bits: Option<u64>,
}

impl PublicationSpec {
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
        Ok(Self {
            preset: PublicationPreset::Nature,
            columns: Some(columns),
            width_mm_bits: width_mm.to_bits(),
            width_in_bits: None,
        })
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
        Ok(Self {
            preset: PublicationPreset::Science,
            columns: Some(columns),
            width_mm_bits: width_mm.to_bits(),
            width_in_bits: None,
        })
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
        Ok(Self {
            preset: PublicationPreset::Chi,
            columns: Some(columns),
            width_mm_bits: width_mm.to_bits(),
            width_in_bits: Some(width_in.to_bits()),
        })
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
        Ok(Self {
            preset: PublicationPreset::Custom,
            columns: None,
            width_mm_bits: width_mm.to_bits(),
            width_in_bits: None,
        })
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
