//! Caller-supplied result variables bind once into actual native annotation declarations.

use crate::{
    binding::{CategoryInput, NumericInput},
    capture::Capture,
    data::DataSourceRef,
    elements::{
        Attached, Pairwise, Significance, SignificanceFacetInput, SignificanceMark,
        SignificanceMarkInput, SignificanceTarget, SignificanceTargetInput,
    },
    error::BindingResult,
    input::sealed,
    layout::{FacetBinding, FacetCell},
    AdapterError, CategoryValues, NumericValues,
};
use polars_core::prelude::{Column, DataFrame, Series};

/// Category variables, category/series pairs and actual native target declarations.
pub trait SignificanceTargets: sealed::Sealed {
    #[doc(hidden)]
    fn bind_targets(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceTargetInput>;
}

/// Supplied p-values, typed marks or an explicit categorical mapping.
pub trait SignificanceMarks: sealed::Sealed {
    #[doc(hidden)]
    fn bind_marks(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceMarkInput>;
}

/// An actual facet variable, crossed fields or explicitly native facet addresses.
pub trait SignificanceFacets: sealed::Sealed {
    #[doc(hidden)]
    fn bind_facets(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceFacetInput>;
}

fn category(
    input: impl CategoryInput,
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
    role: &'static str,
) -> BindingResult<CategoryValues> {
    Capture::existing(source, reference)
        .bind(input, 1, |input, source| input.bind_category(source, role))
}

fn numeric(
    input: impl NumericInput,
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
) -> BindingResult<SignificanceMarkInput> {
    Ok(SignificanceMarkInput::PValues(
        Capture::existing(source, reference).bind(input, 1, |input, source| {
            input.bind_numeric(source, "significance p-values")
        })?,
    ))
}

macro_rules! category_input {
    ($($ty:ty),+) => {$(
        impl SignificanceTargets for $ty {
            fn bind_targets(self, source: Option<&DataFrame>, reference: Option<&DataSourceRef>) -> BindingResult<SignificanceTargetInput> {
                Ok(SignificanceTargetInput::Column(category(self,source,reference,"significance target")?.key_values()))
            }
        }
        impl SignificanceFacets for $ty {
            fn bind_facets(self, source: Option<&DataFrame>, reference: Option<&DataSourceRef>) -> BindingResult<SignificanceFacetInput> {
                Ok(SignificanceFacetInput::Split(FacetBinding::Wrap(category(self,source,reference,"significance facet")?.key_values())))
            }
        }
    )+};
}
macro_rules! numeric_input {
    ($($ty:ty),+) => {$(
        impl SignificanceMarks for $ty {
            fn bind_marks(self, source: Option<&DataFrame>, reference: Option<&DataSourceRef>) -> BindingResult<SignificanceMarkInput> {
                numeric(self,source,reference)
            }
        }
    )+};
}
category_input!(&str, &String, &Column, &Series);
numeric_input!(&str, &String, &Column, &Series);
category_input!(CategoryValues);
numeric_input!(NumericValues);

impl<C: CategoryInput, S: CategoryInput> sealed::Sealed for (C, S) {}
impl<C: CategoryInput, S: CategoryInput> SignificanceTargets for (C, S) {
    fn bind_targets(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceTargetInput> {
        Ok(SignificanceTargetInput::CategorySeries(
            category(self.0, source, reference, "significance category")?.key_values(),
            category(self.1, source, reference, "significance series")?.key_values(),
        ))
    }
}
impl<C: CategoryInput, S: CategoryInput> SignificanceFacets for (C, S) {
    fn bind_facets(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceFacetInput> {
        Ok(SignificanceFacetInput::Split(FacetBinding::Grid {
            row: category(self.0, source, reference, "significance facet row")?.key_values(),
            column: category(self.1, source, reference, "significance facet column")?.key_values(),
        }))
    }
}

fn mapped_marks<B, I, S>(
    input: B,
    mapping: I,
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
) -> BindingResult<SignificanceMarkInput>
where
    B: CategoryInput,
    I: IntoIterator<Item = (S, SignificanceMark)>,
    S: AsRef<str>,
{
    let mapping = mapping
        .into_iter()
        .map(|(key, mark)| (key.as_ref().to_owned(), mark))
        .collect();
    let values = category(input, source, reference, "significance marks")?;
    Ok(SignificanceMarkInput::Categories { values, mapping })
}

impl<B: CategoryInput, S: AsRef<str>, const N: usize> sealed::Sealed
    for (B, [(S, SignificanceMark); N])
{
}
impl<B: CategoryInput, S: AsRef<str>, const N: usize> SignificanceMarks
    for (B, [(S, SignificanceMark); N])
{
    fn bind_marks(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceMarkInput> {
        mapped_marks(self.0, self.1, source, reference)
    }
}
impl<B: CategoryInput, S: AsRef<str>> sealed::Sealed for (B, Vec<(S, SignificanceMark)>) {}
impl<B: CategoryInput, S: AsRef<str>> SignificanceMarks for (B, Vec<(S, SignificanceMark)>) {
    fn bind_marks(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceMarkInput> {
        mapped_marks(self.0, self.1, source, reference)
    }
}
impl<B: CategoryInput, S: AsRef<str>> sealed::Sealed for (B, &[(S, SignificanceMark)]) {}
impl<B: CategoryInput, S: AsRef<str>> SignificanceMarks for (B, &[(S, SignificanceMark)]) {
    fn bind_marks(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<SignificanceMarkInput> {
        mapped_marks(
            self.0,
            self.1.iter().map(|(key, mark)| (key, *mark)),
            source,
            reference,
        )
    }
}

macro_rules! native_sequence {
    ($ty:ty, $trait:ident, $method:ident, $native:ident) => {
        impl sealed::Sealed for $ty {}
        impl $trait for $ty {
            fn $method(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
            ) -> BindingResult<$native> {
                Ok($native::Fixed(self))
            }
        }
        impl sealed::Sealed for Vec<$ty> {}
        impl $trait for Vec<$ty> {
            fn $method(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
            ) -> BindingResult<$native> {
                Ok($native::Values(self.into()))
            }
        }
        impl sealed::Sealed for &[$ty] {}
        impl $trait for &[$ty] {
            fn $method(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
            ) -> BindingResult<$native> {
                Ok($native::Values(self.to_vec().into()))
            }
        }
        impl<const N: usize> sealed::Sealed for [$ty; N] {}
        impl<const N: usize> $trait for [$ty; N] {
            fn $method(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
            ) -> BindingResult<$native> {
                Ok($native::Values(self.into()))
            }
        }
        impl sealed::Sealed for $native {}
        impl $trait for $native {
            fn $method(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
            ) -> BindingResult<$native> {
                Ok(self)
            }
        }
    };
}
native_sequence!(
    SignificanceTarget,
    SignificanceTargets,
    bind_targets,
    SignificanceTargetInput
);
native_sequence!(
    SignificanceMark,
    SignificanceMarks,
    bind_marks,
    SignificanceMarkInput
);
native_sequence!(
    FacetCell,
    SignificanceFacets,
    bind_facets,
    SignificanceFacetInput
);

fn pairwise(
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
    left: impl SignificanceTargets,
    right: impl SignificanceTargets,
    marks: impl SignificanceMarks,
    facets: SignificanceFacetInput,
) -> BindingResult<Vec<Significance<Pairwise>>> {
    let left = left.bind_targets(source, reference)?;
    let right = right.bind_targets(source, reference)?;
    let marks = marks.bind_marks(source, reference)?;
    Ok(lichtung_plot::elements::significance_pairwise(
        left, right, marks, facets,
    )?)
}
fn attached(
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
    target: impl SignificanceTargets,
    marks: impl SignificanceMarks,
    facets: SignificanceFacetInput,
) -> BindingResult<Vec<Significance<Attached>>> {
    let target = target.bind_targets(source, reference)?;
    let marks = marks.bind_marks(source, reference)?;
    Ok(lichtung_plot::elements::significance_attached(
        target, marks, facets,
    )?)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "uniform fallible facet input in the adapter API"
)]
fn no_facet(
    _: Option<&DataFrame>,
    _: Option<&DataSourceRef>,
) -> BindingResult<SignificanceFacetInput> {
    Ok(SignificanceFacetInput::Unfaceted)
}
fn one_facet(
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
    facet: impl SignificanceFacets,
) -> BindingResult<SignificanceFacetInput> {
    facet.bind_facets(source, reference)
}
fn grid_facet(
    source: Option<&DataFrame>,
    reference: Option<&DataSourceRef>,
    row: impl CategoryInput,
    column: impl CategoryInput,
) -> BindingResult<SignificanceFacetInput> {
    (row, column).bind_facets(source, reference)
}

macro_rules! results_api {
    ($placement:ident, $produce:ident, ($($field:ident),+), $name:ident, $from:ident, ($($arg:ident:$ty:ident),*), $facets:ident) => {
        /// Bind reusable native significance results from direct supplied variables.
        pub fn $name($($field:impl SignificanceTargets,)+ marks:impl SignificanceMarks,$($arg:impl $ty),*) -> std::result::Result<Vec<Significance<$placement>>,AdapterError> {
            $produce(None,None,$($field,)+marks,$facets(None,None,$($arg),*)?)
        }
        /// Bind reusable results from an independent supplied source.
        pub fn $from(source:&DataFrame, $($field:impl SignificanceTargets,)+ marks:impl SignificanceMarks,$($arg:impl $ty),*) -> std::result::Result<Vec<Significance<$placement>>,AdapterError> {
            let source=Some(source);
            let reference = Capture::new(source).reference();
            $produce(source,reference.as_ref(),$($field,)+marks,$facets(source,reference.as_ref(),$($arg),*)?)
        }
        impl<K: crate::kind::Significance<$placement>> crate::PlotAdapter<'_,K> {
            /// Bind results independently of the primary observation count and append in supplied order.
            pub fn $name(self,$($field:impl SignificanceTargets,)+marks:impl SignificanceMarks,$($arg:impl $ty),*) -> std::result::Result<Self,AdapterError> {
                let source = self.source;
                let reference = self.capture().reference();
                let values = $produce(source,reference.as_ref(),$($field,)+marks,$facets(source,reference.as_ref(),$($arg),*)?)?;
                Ok(self.significance(values))
            }
            /// Append results from a separate actual source capture.
            pub fn $from(self,source:&DataFrame, $($field:impl SignificanceTargets,)+marks:impl SignificanceMarks,$($arg:impl $ty),*) -> std::result::Result<Self,AdapterError> {
                Ok(self.significance($from(source,$($field,)+marks,$($arg),*)?))
            }
        }
    };
}

results_api!(
    Attached,
    attached,
    (target),
    significance_attached,
    significance_attached_from_data,
    (),
    no_facet
);
results_api!(Attached,attached,(target),significance_attached_in_facet,significance_attached_in_facet_from_data,(facet:SignificanceFacets),one_facet);
results_api!(Attached,attached,(target),significance_attached_in_grid,significance_attached_in_grid_from_data,(row:CategoryInput,column:CategoryInput),grid_facet);
results_api!(
    Pairwise,
    pairwise,
    (left, right),
    significance_pairwise,
    significance_pairwise_from_data,
    (),
    no_facet
);
results_api!(Pairwise,pairwise,(left,right),significance_pairwise_in_facet,significance_pairwise_in_facet_from_data,(facet:SignificanceFacets),one_facet);
results_api!(Pairwise,pairwise,(left,right),significance_pairwise_in_grid,significance_pairwise_in_grid_from_data,(row:CategoryInput,column:CategoryInput),grid_facet);

#[cfg(test)]
mod tests {
    use super::*;
    use polars_core::df;

    #[test]
    fn result_bindings_retain_actual_source_batches_and_ordered_mapping() {
        let table =
            df!("category"=>["A","B"], "site"=>["one","two"], "grade"=>["hit","miss"]).unwrap();
        let values = significance_attached_in_facet_from_data(
            &table,
            "category",
            (
                "grade",
                [
                    ("unused", SignificanceMark::FourStars),
                    ("hit", SignificanceMark::OneStar),
                    ("miss", SignificanceMark::NotSignificant),
                ],
            ),
            "site",
        )
        .unwrap();
        let annotation = values[0].get_annotation();
        let binding = annotation.binding().unwrap();
        let SignificanceTargetInput::Column(category) = binding.get_attached().unwrap() else {
            panic!("expected actual target column");
        };
        let category = category.get_strings().unwrap();
        let SignificanceMarkInput::Categories {
            values: grade,
            mapping,
        } = binding.marks()
        else {
            panic!("expected actual mapped category");
        };
        let facet = annotation
            .get_significance_split()
            .unwrap()
            .get_wrap()
            .unwrap()
            .get_strings()
            .unwrap();
        assert_eq!(
            category.get_source().reference(),
            grade.get_source().reference()
        );
        assert_eq!(
            category.get_source().reference(),
            facet.get_source().reference()
        );
        assert_eq!(
            grade.get_source().selected_keys().unwrap(),
            &[crate::data::RawKey::from("grade")]
        );
        assert_eq!(mapping[0].0, "unused");
        assert_eq!(annotation.mark(), SignificanceMark::OneStar);
        drop(table);
        assert_eq!(grade.get(1), Some(Some("miss")));
    }
}
