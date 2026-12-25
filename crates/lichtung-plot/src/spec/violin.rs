//! Violin plot side, spine, inner mark, and normalization declarations.

use std::collections::HashSet;

use crate::{coordinates::Orientation, stats::DistributionScope, Error, Result};

/// Direction in which a half-violin body extends along the position axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Extend toward smaller position-axis coordinates (left when vertical, low when horizontal).
    Left,
    /// Extend toward larger position-axis coordinates (right when vertical, high when horizontal).
    Right,
}

impl Side {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Parse a canonical side name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Reference spine for half-violin bodies in split mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ViolinSpine {
    /// Flat edge lies on the inner subslot edge (`c + w/2` for left, `c - w/2` for right).
    #[default]
    SlotEdge,
    /// Flat edge lies on the allocated slot center (`c`).
    Center,
}

impl ViolinSpine {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SlotEdge => "slot_edge",
            Self::Center => "center",
        }
    }

    /// Parse a canonical spine name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "slot_edge" => Some(Self::SlotEdge),
            "center" => Some(Self::Center),
            _ => None,
        }
    }
}

/// Which side(s) of each violin body are painted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ViolinSide {
    /// Full mirrored violin around its center (default).
    #[default]
    Both,
    /// Half-violin extending toward smaller position coordinates from the slot center.
    Left,
    /// Half-violin extending toward larger position coordinates from the slot center.
    Right,
    /// Split half-violins alternating by declared series order or explicit key mapping.
    Split {
        /// Optional explicit series-level-to-side mapping.
        sides: Option<Vec<(String, Side)>>,
        /// Flat-edge spine reference.
        spine: ViolinSpine,
    },
}

impl ViolinSide {
    /// Full mirrored violin.
    #[must_use]
    pub const fn both() -> Self {
        Self::Both
    }

    /// Center-spined low-side half-violin.
    #[must_use]
    pub const fn left() -> Self {
        Self::Left
    }

    /// Center-spined high-side half-violin.
    #[must_use]
    pub const fn right() -> Self {
        Self::Right
    }

    /// Split half-violins alternating by full declared series order with slot-edge spines.
    #[must_use]
    pub const fn split() -> Self {
        Self::Split {
            sides: None,
            spine: ViolinSpine::SlotEdge,
        }
    }

    /// Split half-violins with an explicit mapping from series level names to sides.
    pub fn split_by(sides: impl IntoIterator<Item = (impl Into<String>, Side)>) -> Result<Self> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        for (key, side) in sides {
            let key = key.into();
            if !seen.insert(key.clone()) {
                return Err(Error::Data(
                    format!("violin split_by: duplicate series key {key:?}").into(),
                ));
            }
            entries.push((key, side));
        }
        if entries.is_empty() {
            return Err(Error::Data(
                "violin split_by requires at least one series-side mapping".into(),
            ));
        }
        Ok(Self::Split {
            sides: Some(entries),
            spine: ViolinSpine::SlotEdge,
        })
    }

    /// Select the flat-edge spine for a split violin declaration.
    #[must_use]
    pub fn spine(self, spine: ViolinSpine) -> Self {
        match self {
            Self::Split { sides, .. } => Self::Split { sides, spine },
            other => other,
        }
    }

    /// Canonical mode name.
    #[must_use]
    pub const fn mode_name(&self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Left => "left",
            Self::Right => "right",
            Self::Split { .. } => "split",
        }
    }

    /// Configured spine when in split mode, or `ViolinSpine::Center` for `Left`/`Right`.
    #[must_use]
    pub const fn get_spine(&self) -> ViolinSpine {
        match self {
            Self::Split { spine, .. } => *spine,
            Self::Left | Self::Right | Self::Both => ViolinSpine::Center,
        }
    }

    /// Explicit side assignments when configured via [`Self::split_by`].
    #[must_use]
    pub fn get_sides(&self) -> Option<&[(String, Side)]> {
        match self {
            Self::Split { sides, .. } => sides.as_deref(),
            _ => None,
        }
    }
}

/// Inner representation drawn inside each violin body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ViolinInner {
    /// Sampled violins draw a box-and-whisker; supplied curves draw a box only when summaries are present.
    #[default]
    Auto,
    /// Inner IQR box, whiskers, caps, and median line.
    Box,
    /// Inner Q1, median, and Q3 lines spanning the active violin profile.
    Quartiles,
    /// Real observations plotted along the active violin spine.
    Points,
    /// Real observations drawn as horizontal/vertical sticks spanning the active violin profile.
    Stick,
    /// No inner summary mark.
    None,
}

impl ViolinInner {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Box => "box",
            Self::Quartiles => "quartiles",
            Self::Points => "points",
            Self::Stick => "stick",
            Self::None => "none",
        }
    }

    /// Parse a canonical inner mark name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "box" => Some(Self::Box),
            "quartiles" => Some(Self::Quartiles),
            "points" => Some(Self::Points),
            "stick" => Some(Self::Stick),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Width scaling rule across violin profiles within `profile_scope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ViolinNormalization {
    /// Scale each violin independently to peak width 1 (default).
    #[default]
    Width,
    /// Scale profiles so equal-width slots have equal displayed area across `profile_scope`.
    Area,
    /// Scale each violin's peak width proportionally to its real observation count across `profile_scope`.
    Count,
}

impl ViolinNormalization {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Width => "width",
            Self::Area => "area",
            Self::Count => "count",
        }
    }

    /// Parse a canonical normalization name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "width" => Some(Self::Width),
            "area" => Some(Self::Area),
            "count" => Some(Self::Count),
            _ => None,
        }
    }
}

/// Complete violin-specific configuration stored on `PlotDescriptionPayload`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ViolinSpec {
    pub(crate) side: ViolinSide,
    pub(crate) inner: ViolinInner,
    pub(crate) normalization: ViolinNormalization,
    pub(crate) profile_scope: DistributionScope,
    pub(crate) grid_scope: Option<DistributionScope>,
    pub(crate) gap: f64,
    pub(crate) orientation: Orientation,
    pub(crate) series_order: Option<Vec<String>>,
    pub(crate) show_means: bool,
    pub(crate) show_extrema: bool,
    pub(crate) show_medians: bool,
    pub(crate) quantiles: Vec<f64>,
}

impl ViolinSpec {
    pub(crate) fn quantile_levels(levels: impl IntoIterator<Item = f64>) -> Result<Vec<f64>> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for p in levels {
            crate::operation::check()?;
            if !(0.0..=1.0).contains(&p) {
                return Err(Error::Data(
                    format!("violin quantiles: probability {p} must be finite and in [0, 1]")
                        .into(),
                ));
            }
            if seen.insert(p.to_bits()) {
                crate::data::source::reserve_source(&mut result, 1)?;
                result.push(p);
            }
        }
        Ok(result)
    }

    pub(crate) fn has_quantile(&self, p: f64) -> bool {
        self.quantiles.iter().any(|q| q.to_bits() == p.to_bits())
            || (self.inner == ViolinInner::Quartiles && [0.25, 0.75].contains(&p))
    }

    pub(crate) fn effective_grid_scope(&self) -> &DistributionScope {
        self.grid_scope
            .as_ref()
            .unwrap_or(&DistributionScope::Panel)
    }
}

impl Default for ViolinSpec {
    fn default() -> Self {
        Self {
            side: ViolinSide::Both,
            inner: ViolinInner::Auto,
            normalization: ViolinNormalization::Width,
            profile_scope: DistributionScope::Panel,
            grid_scope: None,
            gap: 0.0,
            orientation: Orientation::Vertical,
            series_order: None,
            show_means: false,
            show_extrema: false,
            show_medians: false,
            quantiles: Vec::new(),
        }
    }
}
