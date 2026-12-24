//! Built-in publication themes and private appearance resolution.

pub(crate) mod annotation;
pub(crate) mod axis;
pub(crate) mod color;
pub(crate) mod color_spaces;
mod component;
pub(crate) mod composition;
pub(crate) mod contrast;
pub(crate) mod cvd;
pub(crate) mod guide;
pub(crate) mod mark;
mod mark_paint;
pub(crate) mod named_colors;
pub(crate) mod normalization;
pub(crate) mod ordered_color;
pub(crate) mod origin;
pub(crate) mod paint;
mod reading;
mod resolved;
mod scale;
pub(crate) mod scale_values;
pub(crate) mod spacing;
mod typography;
pub(crate) mod value;

pub use annotation::{
    AnnotationTheme, CellAnnotationGeometry, EstimateAnnotationGeometry, SignificanceGeometry,
    TextFrameTheme, ValueShelfSpacing,
};
pub(crate) use axis::AxisLengths;
pub use axis::{AxisSpacing, AxisTheme, FrameSides, FrameTheme, TickDirection, TickTheme};
pub use composition::{
    CompositionTheme, FacetStripSpacing, HeaderSpacing, RootTitleSpacing, TextPanelSpacing,
};
pub use guide::{GradientLengths, LegendFrameTheme, LegendSpacing, LegendTheme};
pub use mark::{
    BandFillRoles, BodyFillRoles, CategoryMarkGeometry, CellMarkRoles, ConnectorStrokeRoles,
    CurveStrokeRoles, DataLineRoles, DensityFillRoles, FillRoles, MarkExtentTheme, MarkTheme,
    NeutralPaintRoles, PointRadii, PointRoles, ReferenceStrokeRoles, SizedPointTheme, StrokeRoles,
    SummaryStrokeRoles, SupplementalPointTheme,
};
pub use typography::{
    AnnotationTextRoles, AxisTextRoles, CompositionTextRoles, ContrastTextRoles, GuideTextRoles,
    RootTextRoles, TypographyTheme,
};

pub use color_spaces::{
    ColorSpace, CubehelixOptions, DivergingHueOptions, GamutPolicy, HueDirection, PaletteHueOptions,
};
pub use normalization::{ColorExtremes, CustomNormalization, Normalization};
pub(crate) use scale::{
    select_automatic_categorical_scale, AccentColors, CategoryColors, ColorbarPaint,
    ContinuousColors, PaletteCache,
};
pub use scale_values::ColorScales;
pub(crate) use scale_values::{
    AccentPalette, CategoricalColorScale, ColorDomain, ColorStop, ContinuousColorScale,
    DivergingGradient, PaletteCapacity, QualitativePalette, SequentialGradient,
};
pub(crate) use scale_values::{
    ContinuousColorRole, HEATMAP_DIVERGING_STOPS, HEATMAP_SEQUENTIAL_STOPS,
};

pub use mark_paint::{
    DataFillTheme, DataLineTheme, DataOutlineTheme, FixedFillTheme, OutlineTheme,
    PointOutlineTheme, PointTheme, SolidStrokeTheme, StrokeTheme,
};
pub use reading::ReadingContext;
pub(crate) use resolved::{AuthoredSource, ResolvedTheme, TextService};
pub use resolved::{SurfaceTheme, TextTheme};

pub(crate) use paint::Color;
pub(crate) use paint::OpaqueColor;
pub(crate) use spacing::LocalMetric;
pub(crate) use spacing::RelativeSpacing;
pub(crate) use value::Theme;
pub use value::ThemeBuilder;

/// Convert the current RGB tuple inputs at their private paint boundary.
pub(crate) fn color_from_rgb((red, green, blue): (u8, u8, u8)) -> Color {
    OpaqueColor::rgb(red, green, blue).into()
}

pub(crate) use color::categorical::{
    CategoricalBackgrounds, CategoricalConditions, CategoricalUse,
};
