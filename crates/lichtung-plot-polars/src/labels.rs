//! Resolve strings through the category binder, preserving their original selectors.
use crate::{
    binding::CategoryInput,
    capture::Capture,
    data::{DataSourceRef, IntoLabelValues, LabelValues, TextValues},
    error::BindingResult,
    input::sealed,
};

/// Original string columns or native text declarations for per-point labels.
pub trait LabelInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_labels(
        self,
        source: Option<&polars_core::prelude::DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<LabelValues>;
}

impl<T: CategoryInput> LabelInput for T {
    fn bind_labels(
        self,
        source: Option<&polars_core::prelude::DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<LabelValues> {
        let capture = Capture::existing(source, reference);
        capture
            .bind(self, 1, |input, source| {
                input.bind_category(source, "labels_at")
            })
            .map(LabelValues::Strings)
    }
}

macro_rules! native_labels {
    ($($ty:ty),+) => {$(
        impl sealed::Sealed for $ty {}
        impl LabelInput for $ty {
            fn bind_labels(self, _: Option<&polars_core::prelude::DataFrame>, _: Option<&DataSourceRef>) -> BindingResult<LabelValues> {
                Ok(self.into_label_values()?)
            }
        }
    )+};
}
native_labels!(
    TextValues,
    &TextValues,
    LabelValues,
    &LabelValues,
    &crate::CategoryValues
);
