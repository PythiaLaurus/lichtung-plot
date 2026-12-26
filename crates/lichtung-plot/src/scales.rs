//! Scientific color and opacity encodings.

use crate::{Color, NumericValues};

/// Configured scale limits and the unit in which they were specified.
/// A missing unit denotes bare limits without a captured physical reference.
pub type PhysicalDomain<'a> = ((f64, f64), Option<&'a crate::units::Unit>);

/// A complete authored color source: one fixed paint or aligned numeric values.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ColorSource {
    /// A fixed complete color, with no data-scale or guide.
    Fixed(Color),
    /// Numeric observations to be mapped through a continuous scale.
    Numeric(NumericValues),
}

impl From<Color> for ColorSource {
    fn from(color: Color) -> Self {
        Self::Fixed(color)
    }
}

impl From<NumericValues> for ColorSource {
    fn from(values: NumericValues) -> Self {
        Self::Numeric(values)
    }
}

pub(crate) mod channels;
pub(crate) mod color_plan;
pub(crate) mod components;
pub(crate) mod resolve;

pub use crate::alpha::{
    AlphaEncoding, AlphaMapping, AlphaSemantics, AlphaTarget, AlphaUnitKind, AlphaValues,
};
pub use crate::spec::CategoricalColorMap;
pub use crate::theme::color_spaces::{
    ColorSpace, CubehelixOptions, DivergingHueOptions, GamutPolicy, HueDirection, PaletteHueOptions,
};
pub use crate::theme::cvd::{contrast_ratio, contrast_ratio_with_backdrop, CvdSpec};
pub use crate::theme::normalization::{ColorExtremes, CustomNormalization, Normalization};
pub use crate::theme::scale_values::{
    AccentPalette, CategoricalColorScale, ColorDomain, ColorRange, ColorRangeRule, ColorStop,
    ContinuousColorScale, ContinuousScaleKind, DivergingGradient, PaletteCapacity,
    QualitativePalette, SequentialGradient,
};
pub use channels::{
    ColorChannel, PathColor, PointSizeLegendInput, RangeShare, ScaleChannel, ScaleGroup, ScaleRef,
    ScaleShare, SizeMode, SizeScale, WidthScale,
};
pub use components::{
    ColorCombination, ColorLut, ComponentColorScale, OutsidePolicy, TableSampling, TableShape,
};
