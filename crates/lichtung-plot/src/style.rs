//! Shared mark styles, strokes, paints, blend modes, and multi-pass effects.

mod paint;

pub use paint::{
    ArrowEnds, ArrowHead, ArrowStyle, BlendMode, ColorStop, DashPattern, DashUnit, FillRule,
    HatchPaint, Isolation, LineCap, LineJoin, LinearPaint, Paint, PaintSpace, PathEffect,
    RadialPaint, SpreadMode, Stroke, StrokeSpace, StyleOverride, TilePaint, TileSource,
};

use std::borrow::Cow;

use crate::Result;

/// Named and custom dash patterns used by all stroke roles (`03`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum LinePattern {
    /// Continuous stroke.
    #[default]
    Solid,
    /// Fixed `3 2` dash and gap lengths in CSS pixels.
    ShortDash,
    /// Fixed `4 3` dash and gap lengths in CSS pixels.
    MediumDash,
    /// Fixed `5 3` dash and gap lengths in CSS pixels.
    Dashed,
    /// Custom validated dash/gap sequence, phase offset, unit, and optional gap paint.
    Dashes(Box<DashPattern>),
}

impl LinePattern {
    /// Construct a custom dash pattern (`[]` normalizes to [`Self::Solid`]).
    ///
    /// Lengths must be finite and non-negative; non-empty all-zero sequences are
    /// rejected. Odd-length sequences are duplicated once; `offset` is normalized
    /// modulo the full cycle period (including negative values).
    pub fn dashes(lengths: impl IntoIterator<Item = f64>, offset: f64) -> Result<Self> {
        Ok(match DashPattern::new(lengths, offset)? {
            Some(pattern) => Self::Dashes(Box::new(pattern)),
            None => Self::Solid,
        })
    }

    /// Select the length unit (`Px` or `LineWidth`) on a custom dash pattern.
    #[must_use]
    pub fn dash_unit(self, unit: DashUnit) -> Self {
        match self {
            Self::Dashes(p) => Self::Dashes(Box::new(p.with_unit(unit))),
            other => other,
        }
    }

    /// Attach a paint used to fill the gaps on a dashed line pattern (`Solid` has no gaps).
    #[must_use]
    pub fn gap_paint(self, paint: impl Into<Paint>) -> Self {
        let p = paint.into();
        match self {
            Self::Dashes(dp) => Self::Dashes(Box::new(dp.with_gap_paint(p))),
            Self::ShortDash => DashPattern::new([3.0, 2.0], 0.0)
                .ok()
                .flatten()
                .map_or(Self::ShortDash, |dp| {
                    Self::Dashes(Box::new(dp.with_gap_paint(p)))
                }),
            Self::MediumDash => DashPattern::new([4.0, 3.0], 0.0)
                .ok()
                .flatten()
                .map_or(Self::MediumDash, |dp| {
                    Self::Dashes(Box::new(dp.with_gap_paint(p)))
                }),
            Self::Dashed => DashPattern::new([5.0, 3.0], 0.0)
                .ok()
                .flatten()
                .map_or(Self::Dashed, |dp| {
                    Self::Dashes(Box::new(dp.with_gap_paint(p)))
                }),
            Self::Solid => Self::Solid,
        }
    }

    /// Inspect custom dash details when `self` is [`Self::Dashes`].
    #[must_use]
    pub fn dash_pattern(&self) -> Option<&DashPattern> {
        match self {
            Self::Dashes(p) => Some(p.as_ref()),
            _ => None,
        }
    }

    /// Return the SVG `stroke-dasharray` string for default 1px/CSS unit callers.
    pub(crate) fn svg_dasharray(&self) -> Option<Cow<'static, str>> {
        match self {
            Self::Solid => None,
            Self::ShortDash => Some(Cow::Borrowed("3 2")),
            Self::MediumDash => Some(Cow::Borrowed("4 3")),
            Self::Dashed => Some(Cow::Borrowed("5 3")),
            Self::Dashes(p) => Some(Cow::Owned(p.svg_for_width(1.0).0)),
        }
    }

    /// Return `(dasharray, dashoffset)` scaled appropriately for `stroke_width`.
    #[must_use]
    pub fn svg_dasharray_for_width(&self, stroke_width: f64) -> Option<(String, f64)> {
        match self {
            Self::Solid => None,
            Self::ShortDash => Some(("3 2".to_owned(), 0.0)),
            Self::MediumDash => Some(("4 3".to_owned(), 0.0)),
            Self::Dashed => Some(("5 3".to_owned(), 0.0)),
            Self::Dashes(p) => Some(p.svg_for_width(stroke_width)),
        }
    }

    /// Optional gap paint when this pattern is custom `Dashes` with a gap paint.
    #[must_use]
    pub fn get_gap_paint(&self) -> Option<&Paint> {
        self.dash_pattern().and_then(DashPattern::gap_paint)
    }
}

pub use crate::spec::PointShape;
pub use crate::theme::paint::OpaqueColor;
