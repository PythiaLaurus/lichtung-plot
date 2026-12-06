//! Addresses of actual, independently configurable numeric consumers.

use crate::alpha::AlphaTarget;
use crate::data::RawKey;

/// Select one numeric presentation policy on a configured plot.
///
/// Targets identify the original consumer, rather than a particular formatted
/// value or the role reported by a formatter callback.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NumericTarget(pub(crate) Target);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    XTick,
    YTick,
    XMinorTick,
    YMinorTick,
    ColorLabel,
    CellValue,
    EstimateLabel,
    Total,
    AlphaLabel(AlphaTarget),
    MatrixTick(RawKey),
}

impl NumericTarget {
    /// Generated numeric horizontal ticks.
    pub const X_TICK: Self = Self(Target::XTick);
    /// Generated numeric vertical ticks.
    pub const Y_TICK: Self = Self(Target::YTick);
    /// Generated numeric horizontal minor ticks.
    pub const X_MINOR_TICK: Self = Self(Target::XMinorTick);
    /// Generated numeric vertical minor ticks.
    pub const Y_MINOR_TICK: Self = Self(Target::YMinorTick);
    /// The constructor-owned continuous color guide.
    pub const COLOR_LABEL: Self = Self(Target::ColorLabel);
    /// Heatmap cell value annotations.
    pub const CELL_VALUE: Self = Self(Target::CellValue);
    /// Point-only Coefficient estimate labels.
    pub const ESTIMATE_LABEL: Self = Self(Target::EstimateLabel);
    /// Waterfall base and terminal totals.
    pub const TOTAL: Self = Self(Target::Total);
    /// Original numeric values of the point-opacity guide.
    pub const POINT_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Point));
    /// Original numeric values of the line-opacity guide.
    pub const LINE_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Line));
    /// Original numeric values of the fill-opacity guide.
    pub const FILL_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Fill));

    /// Generated horizontal and vertical ticks belonging to one original
    /// Matrix variable. Display labels and declaration positions are not keys.
    pub fn matrix_tick(variable: impl Into<RawKey>) -> Self {
        Self(Target::MatrixTick(variable.into()))
    }
}
