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
        source: Option<&dyn crate::binding::ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<LabelValues>;
}

impl<T: CategoryInput> LabelInput for T {
    fn bind_labels(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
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
            fn bind_labels(self, _: Option<&dyn crate::binding::ArraySource>, _: Option<&DataSourceRef>) -> BindingResult<LabelValues> {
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

use crate::Text;
use ndarray::ArrayView1;

macro_rules! recipe_view {
    ($view:ty) => {
        impl crate::recipe::BindingInput<crate::NdarrayBinding> for $view {
            fn binding_object(&self) -> crate::Result<crate::recipe::BindingObject<'_>> {
                crate::recipe_input::labels(*self)
            }
        }
    };
}

macro_rules! text_views {
    ($($ty:ty),+) => {$(
        recipe_view!(ArrayView1<'_, $ty>);
        recipe_view!((ArrayView1<'_, $ty>, ArrayView1<'_, bool>));

        impl LabelInput for ArrayView1<'_, $ty> {
            fn bind_labels(self, _: Option<&dyn crate::binding::ArraySource>, _: Option<&DataSourceRef>) -> BindingResult<LabelValues> {
                Ok(self.iter().into_label_values()?)
            }
        }
        impl LabelInput for (ArrayView1<'_, $ty>, ArrayView1<'_, bool>) {
            fn bind_labels(self, _: Option<&dyn crate::binding::ArraySource>, _: Option<&DataSourceRef>) -> BindingResult<LabelValues> {
                let (values, valid) = self;
                if values.len() != valid.len() {
                    return Err(crate::AdapterError::Shape {
                        operation: "labels_at",
                        expected: values.shape().to_vec(),
                        actual: valid.shape().to_vec(),
                    });
                }
                Ok(values.iter().zip(valid.iter()).map(|(text, &present)| present.then_some(text)).into_label_values()?)
            }
        }
    )+};
}
text_views!(Text, &Text, Option<Text>, Option<&Text>);
