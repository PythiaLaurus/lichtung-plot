//! Readback of actual owning scientific declarations.

use std::sync::Arc;

use super::{
    ArrayValues, AxisValues, DateValues, DurationValues, EstimateStatus, ExactInteger,
    IntegerValues, KeyColumns, RawKeyValues, TimeValues, VariableValues, WaterfallMeasure,
};
use crate::{
    plots::{
        BarSpacing, Baseline, BoxSummary, DensityProfiles, HistogramGeometry, HistogramKde,
        LetterValues, MarkWidth, RaincloudGeometry,
    },
    scales::AlphaEncoding,
    BooleanValues, CategoryValues, NumericValues,
};

macro_rules! payloads {
    ($($variant:ident($ty:ty) => $name:literal),+ $(,)?) => {
        /// Owned original values as supplied to the native declaration.
        #[derive(Debug, Clone)]
        #[non_exhaustive]
        #[expect(clippy::large_enum_variant, reason = "own the exact public native payload types through the shared DataValue snapshot")]
        pub enum DataPayload {
            $(#[doc = concat!("Actual ", $name, " values.")] $variant($ty),)+
        }

        /// Discriminant of the actual native payload, independent of its role.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum DataValueType {
            $(#[doc = concat!("Actual ", $name, " payload.")] $variant,)+
        }

        impl DataPayload {
            /// The actual payload type.
            pub const fn value_type(&self) -> DataValueType {
                match self {
                    $(Self::$variant(_) => DataValueType::$variant,)+
                }
            }
        }

        impl DataValueType {
            /// Canonical spelling for typed language bindings.
            #[doc(hidden)]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }
        }
    };
}

payloads!(
    Colors(Arc<[crate::Color]>) => "colors",
    NumericScalar(f64) => "numeric_scalar",
    IntegerScalar(ExactInteger) => "integer_scalar",
    LabeledMatrix(super::LabeledMatrix)=>"labeled_matrix",
    Numeric(NumericValues) => "numeric",
    Category(CategoryValues) => "category",
    TextValues(super::TextValues) => "text_values",
    RawKeys(RawKeyValues) => "raw_keys",
    Boolean(BooleanValues) => "boolean",
    Integer(IntegerValues) => "integer",
    Date(DateValues) => "date",
    Instant(TimeValues) => "instant",
    Duration(DurationValues) => "duration",
    Axis(AxisValues) => "axis",
    Array(ArrayValues) => "array",
    EstimateStatuses(Arc<[EstimateStatus]>) => "estimate_statuses",
    Measures(Arc<[WaterfallMeasure]>) => "measures",
    EvaluationGrid(super::EvaluationGrid) => "evaluation_grid",
    HistogramKde(HistogramKde) => "histogram_kde",
    Geometry2D(crate::elements::Geometry2D) => "geometry_2d",
    Path2D(crate::elements::Path2D) => "path_2d",
    MultiPolygon(crate::elements::MultiPolygon) => "multi_polygon",
    HistogramGeometry(HistogramGeometry) => "histogram_geometry",
    RaincloudGeometry(RaincloudGeometry) => "raincloud_geometry",
    BoxSummary(BoxSummary) => "box_summary",
    LetterValues(LetterValues) => "letter_values",
    DensityProfiles(DensityProfiles) => "density_profiles",
    Variables(VariableValues) => "variables",
    KeyColumns(KeyColumns) => "key_columns",
    AlphaEncoding(AlphaEncoding) => "alpha_encoding",
    MarkWidth(MarkWidth) => "mark_width",
    Baseline(Baseline) => "baseline",
    BarSpacing(BarSpacing) => "bar_spacing",
    ErrorArms(super::ErrorArms) => "error_arms",
    IntervalBands(super::IntervalBands) => "interval_bands",
    SetMembership(super::SetMembership) => "set_membership",
);
