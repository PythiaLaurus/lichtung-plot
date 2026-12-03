//! Scientific color and opacity encodings.

pub use crate::alpha::{AlphaEncoding, AlphaSemantics, AlphaValues};
pub use crate::spec::CategoricalColorMap;
pub use crate::theme::scale_values::{
    AccentPalette, CategoricalColorScale, ColorDomain, ColorStop, ContinuousColorScale,
    ContinuousScaleKind, DivergingGradient, PaletteCapacity, QualitativePalette,
    SequentialGradient,
};
