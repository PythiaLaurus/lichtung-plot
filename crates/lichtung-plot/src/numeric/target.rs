//! Addresses of actual, independently configurable numeric consumers.

/// Select one numeric presentation policy on a configured plot.
///
/// Targets identify the original consumer, rather than a particular formatted
/// value or the role reported by a formatter callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NumericTarget(pub(crate) Target);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    XTick,
    YTick,
    ColorLabel,
    CellValue,
    EstimateLabel,
    Total,
}

impl NumericTarget {
    /// Generated numeric horizontal ticks.
    pub const X_TICK: Self = Self(Target::XTick);
    /// Generated numeric vertical ticks.
    pub const Y_TICK: Self = Self(Target::YTick);
    /// The constructor-owned continuous color guide.
    pub const COLOR_LABEL: Self = Self(Target::ColorLabel);
    /// Heatmap cell value annotations.
    pub const CELL_VALUE: Self = Self(Target::CellValue);
    /// Point-only Coefficient estimate labels.
    pub const ESTIMATE_LABEL: Self = Self(Target::EstimateLabel);
    /// Waterfall base and terminal totals.
    pub const TOTAL: Self = Self(Target::Total);
}
