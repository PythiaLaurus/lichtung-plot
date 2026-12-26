//! Addresses of actual, independently configurable numeric consumers.

use crate::alpha::AlphaTarget;
use crate::coordinates::AxisRef;
use crate::data::RawKey;
use crate::scales::ScaleRef;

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
    SecondaryTick(AxisRef),
    SecondaryMinorTick(AxisRef),
    FloatingTick(String),
    FloatingMinorTick(String),
    ColorLabel,
    ColorLabelFor(ScaleRef),
    PointSizeLabel,
    LineWidthLabel,
    ConfusionProportion,
    CellValue,
    TableValue(RawKey),
    EstimateLabel,
    BarLabel,
    Total,
    StageValue,
    StagePercent,
    IndicatorNumber,
    IndicatorDelta,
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
    /// The primary continuous color guide.
    pub const COLOR_LABEL: Self = Self(Target::ColorLabel);
    /// Point-size guide representative numeric values.
    pub const POINT_SIZE_LABEL: Self = Self(Target::PointSizeLabel);
    /// Line-width guide representative numeric values.
    pub const LINE_WIDTH_LABEL: Self = Self(Target::LineWidthLabel);
    /// Heatmap cell value annotations.
    pub const CELL_VALUE: Self = Self(Target::CellValue);
    /// Fractions on a confusion matrix, independent of its count or mass format.
    pub const CONFUSION_PROPORTION: Self = Self(Target::ConfusionProportion);
    /// Point-only Coefficient estimate labels.
    pub const ESTIMATE_LABEL: Self = Self(Target::EstimateLabel);
    /// Numeric value labels attached to bar entities.
    pub const BAR_LABEL: Self = Self(Target::BarLabel);
    /// Waterfall base and terminal totals.
    pub const TOTAL: Self = Self(Target::Total);
    /// Stage funnel value labels.
    pub const STAGE_VALUE: Self = Self(Target::StageValue);
    /// Stage funnel percentage labels.
    pub const STAGE_PERCENT: Self = Self(Target::StagePercent);
    /// Single-metric indicator primary numeric value display.
    pub const INDICATOR_NUMBER: Self = Self(Target::IndicatorNumber);
    /// Single-metric indicator absolute or relative delta display.
    pub const INDICATOR_DELTA: Self = Self(Target::IndicatorDelta);
    /// Original numeric values of the point-opacity guide.
    pub const POINT_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Point));
    /// Original numeric values of the line-opacity guide.
    pub const LINE_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Line));
    /// Original numeric values of the fill-opacity guide.
    pub const FILL_ALPHA_LABEL: Self = Self(Target::AlphaLabel(AlphaTarget::Fill));

    /// Generated major ticks of an addressed secondary axis (`AxisRef::secondary(side, index)`).
    #[must_use]
    pub const fn secondary_tick(axis: AxisRef) -> Self {
        Self(Target::SecondaryTick(axis))
    }

    /// Generated minor ticks of an addressed secondary axis (`AxisRef::secondary(side, index)`).
    #[must_use]
    pub const fn secondary_minor_tick(axis: AxisRef) -> Self {
        Self(Target::SecondaryMinorTick(axis))
    }

    /// Generated major ticks of a named floating axis.
    #[must_use]
    pub fn floating_tick(name: impl Into<String>) -> Self {
        Self(Target::FloatingTick(name.into()))
    }

    /// Generated minor ticks of a named floating axis.
    #[must_use]
    pub fn floating_minor_tick(name: impl Into<String>) -> Self {
        Self(Target::FloatingMinorTick(name.into()))
    }

    /// Numeric color guide values for a specific scale (or multi-component scale axis).
    #[must_use]
    pub const fn color_label_for(owner: ScaleRef) -> Self {
        Self(Target::ColorLabelFor(owner))
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn color_label_scale(&self) -> Option<&ScaleRef> {
        match &self.0 {
            Target::ColorLabelFor(owner) => Some(owner),
            _ => None,
        }
    }

    /// Numeric body values in a table column selected by its original key.
    #[must_use]
    pub fn table_value(column: impl Into<RawKey>) -> Self {
        Self(Target::TableValue(column.into()))
    }

    /// Generated horizontal and vertical ticks belonging to one original
    /// Matrix variable. Display labels and declaration positions are not keys.
    pub fn matrix_tick(variable: impl Into<RawKey>) -> Self {
        Self(Target::MatrixTick(variable.into()))
    }
}
