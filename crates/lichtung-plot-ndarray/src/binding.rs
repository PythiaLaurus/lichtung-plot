//! Types and traits for native bindings to ndarray data.

pub use crate::alpha::{AlphaInput, AlphaValuesInput};
pub use crate::bar_labels::{
    BarLabelPaddingInput, BarLabelTextInput, BarLabelsInput, BarLabelsSpec,
};
pub use crate::element::{
    ArrayElement, BooleanElement, CategoryElement, NumericElement, SourceRowElement,
};
pub use crate::error_arms::{
    BooleanBindingInput, ErrorArmsInput, ErrorArmsSpec, QuantityInput, RangeErrorsInput,
    RangeErrorsSpec,
};
pub use crate::frontend::{
    cell_values, BindingMetadata, CellAnnotations, CellMask, EvaluationGridInput, WeightInput,
};
pub use crate::input::{
    AnnotationInput, AxisInput, AxisSeriesInput, BarWidthInput, BaselineInput, BooleanInput,
    CategoryInput, ColorSourceInput, ColumnsInput, DiscreteKeyInput, GapInput, MeasureInput,
    NumericInput, NumericSeriesInput, SourceRowsInput,
};
pub use crate::labels::LabelInput;
pub use crate::projection::ColumnProjection;
pub use crate::significance::{SignificanceFacets, SignificanceMarks, SignificanceTargets};
pub use crate::source::ArraySource;

pub use crate::unit_input::{with_unit, WithUnit};
#[cfg(feature = "uom")]
pub use crate::uom_input::{uom_values, UomValue};
