//! Errorbar family configuration: center mark mode, cap length, arm ordering, and explicit stroke styling.

use crate::style::LinePattern;
use crate::{Color, Error, Result};

/// How observation centers are drawn on an errorbar plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ErrorbarCenter {
    /// Draw a point marker at each valid center (default).
    #[default]
    Point,
    /// Connect centers with a line within each group, omitting point markers.
    Line,
    /// Connect centers with a line and draw a point marker at each center.
    LinePoints,
    /// Omit center points and connecting lines, drawing only error arms, caps, and limit markers.
    None,
}

impl ErrorbarCenter {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Line => "line",
            Self::LinePoints => "line_points",
            Self::None => "none",
        }
    }

    /// Parse canonical lowercase spelling (`"point"`, `"line"`, `"line_points"`, or `"none"`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "point" => Some(Self::Point),
            "line" => Some(Self::Line),
            "line_points" => Some(Self::LinePoints),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    /// Whether center point markers are drawn.
    #[must_use]
    pub const fn draws_points(self) -> bool {
        matches!(self, Self::Point | Self::LinePoints)
    }

    /// Whether connecting center lines are drawn.
    #[must_use]
    pub const fn draws_line(self) -> bool {
        matches!(self, Self::Line | Self::LinePoints)
    }
}

/// Cap policy for non-limit error bar endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ErrorbarCaps {
    /// Use the active theme's full cap length in CSS pixels (default).
    #[default]
    Theme,
    /// Omit endpoint caps on normal error arms (directional limit markers still render when declared).
    None,
    /// Explicit full cap length in CSS pixels (must be finite and positive).
    Px(f64),
}

impl ErrorbarCaps {
    /// Construct an explicit full cap length in CSS pixels.
    pub fn px(length: f64) -> Result<Self> {
        if !length.is_finite() || length <= 0.0 {
            return Err(Error::Data(
                format!("errorbar cap length must be finite and greater than zero, got {length}")
                    .into(),
            ));
        }
        Ok(Self::Px(length))
    }

    /// Validate this cap declaration.
    pub fn validate(self) -> Result<()> {
        if let Self::Px(length) = self {
            Self::px(length)?;
        }
        Ok(())
    }

    /// Explicit full cap length in CSS pixels, if configured.
    #[must_use]
    pub const fn get_px(self) -> Option<f64> {
        match self {
            Self::Px(length) => Some(length),
            Self::Theme | Self::None => None,
        }
    }
}

/// Draw order of error arms and caps relative to center lines and points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ErrorbarArmOrder {
    /// Draw error arms, caps, and limit markers underneath center lines and points (default).
    #[default]
    BelowCenter,
    /// Draw error arms, caps, and limit markers above center lines and points.
    AboveCenter,
}

impl ErrorbarArmOrder {
    /// Canonical lowercase spelling (`"below_center"` or `"above_center"`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BelowCenter => "below_center",
            Self::AboveCenter => "above_center",
        }
    }

    /// Parse canonical lowercase spelling (`"below"` or `"above"`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "below" | "below_center" => Some(Self::BelowCenter),
            "above" | "above_center" => Some(Self::AboveCenter),
            _ => None,
        }
    }
}

/// Complete errorbar presentation policy retained on [`crate::builder::PlotDescription`].
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ErrorbarSpec {
    pub(crate) center: ErrorbarCenter,
    pub(crate) caps: ErrorbarCaps,
    pub(crate) arm_order: ErrorbarArmOrder,
    pub(crate) arm_color: Option<Color>,
    pub(crate) arm_width: Option<f64>,
    pub(crate) arm_pattern: Option<LinePattern>,
    pub(crate) cap_width: Option<f64>,
}

impl ErrorbarSpec {
    pub(crate) fn validate_stroke_width(name: &str, width: f64) -> Result<f64> {
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::Data(
                format!("errorbar {name} must be finite and greater than zero, got {width}").into(),
            ));
        }
        Ok(width)
    }
}
