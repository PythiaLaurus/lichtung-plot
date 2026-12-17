//! Safe, borrowed descriptors; selecting a column snapshots only that column.
use std::cell::RefCell;
use std::collections::HashMap;

use ndarray::{ArrayView2, Axis};

use crate::error::{unsupported_column, BindingResult};
use crate::input::sealed;
use crate::{binding::ArrayElement, data::AxisValues, CategoryValues, NumericValues};

/// Sealed array-table inputs: two-dimensional views, `(values, present)` pairs
/// and explicit [`crate::binding::ColumnProjection`] descriptors.
/// Rows are observations and selectors always address logical columns.
pub trait ArraySource: sealed::Sealed {
    #[doc(hidden)]
    fn validate(&self) -> BindingResult<()>;
    #[doc(hidden)]
    fn shape(&self) -> (usize, usize);
    #[doc(hidden)]
    fn numeric_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<Option<f64>>>;
    #[doc(hidden)]
    fn category_column(
        &self,
        index: usize,
        role: &'static str,
    ) -> BindingResult<Vec<Option<String>>>;
    #[doc(hidden)]
    fn boolean_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<Option<bool>>>;
    #[doc(hidden)]
    fn id_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<usize>>;
    #[doc(hidden)]
    fn integer_column(
        &self,
        index: usize,
        role: &'static str,
    ) -> BindingResult<Vec<Option<crate::data::ExactInteger>>>;
    #[doc(hidden)]
    fn axis_column(&self, index: usize, role: &'static str) -> BindingResult<AxisValues>;
}

/// Snapshot each requested numeric column once for a multi-axis binding.
pub(crate) struct CachedNumericSource<'a> {
    inner: &'a dyn ArraySource,
    columns: RefCell<HashMap<usize, Vec<Option<f64>>>>,
}

impl<'a> CachedNumericSource<'a> {
    pub(crate) fn new(inner: &'a dyn ArraySource) -> Self {
        Self {
            inner,
            columns: RefCell::new(HashMap::new()),
        }
    }
}

impl sealed::Sealed for CachedNumericSource<'_> {
    fn binding_origin(&self) -> Option<&crate::data::DataSourceInfo> {
        sealed::Sealed::binding_origin(self.inner)
    }

    fn column_identities(&self) -> Option<&[(usize, &str)]> {
        sealed::Sealed::column_identities(self.inner)
    }
}

impl ArraySource for CachedNumericSource<'_> {
    fn validate(&self) -> BindingResult<()> {
        self.inner.validate()
    }

    fn shape(&self) -> (usize, usize) {
        self.inner.shape()
    }

    fn numeric_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<Option<f64>>> {
        if let Some(values) = self.columns.borrow().get(&index) {
            return Ok(values.clone());
        }
        let values = self.inner.numeric_column(index, role)?;
        self.columns.borrow_mut().insert(index, values.clone());
        Ok(values)
    }

    fn category_column(
        &self,
        index: usize,
        role: &'static str,
    ) -> BindingResult<Vec<Option<String>>> {
        self.inner.category_column(index, role)
    }

    fn boolean_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<Option<bool>>> {
        self.inner.boolean_column(index, role)
    }

    fn id_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<usize>> {
        self.inner.id_column(index, role)
    }

    fn integer_column(
        &self,
        index: usize,
        role: &'static str,
    ) -> BindingResult<Vec<Option<crate::data::ExactInteger>>> {
        self.inner.integer_column(index, role)
    }

    fn axis_column(&self, index: usize, role: &'static str) -> BindingResult<AxisValues> {
        self.inner.axis_column(index, role)
    }
}

pub(crate) fn name(index: usize) -> String {
    index.checked_add(1).map_or_else(
        || format!("Column index {index}"),
        |position| format!("Column {position}"),
    )
}
pub(crate) fn identity(
    source: Option<&dyn ArraySource>,
    index: usize,
    role: &'static str,
) -> BindingResult<String> {
    let Some(identities) = source.and_then(sealed::Sealed::column_identities) else {
        return Ok(name(index));
    };
    lookup(source, index, role)?;
    identities
        .iter()
        .find(|(column, _)| *column == index)
        .map(|(_, identity)| (*identity).to_owned())
        .ok_or_else(|| {
            crate::error::binding(
                role,
                format!("no raw identity supplied for logical column {index}"),
            )
        })
}
pub(crate) fn lookup<'a>(
    source: Option<&'a dyn ArraySource>,
    index: usize,
    role: &'static str,
) -> BindingResult<&'a dyn ArraySource> {
    let source = source.ok_or(crate::AdapterError::MissingSource { role, index })?;
    let (_, columns) = source.shape();
    if index >= columns {
        return Err(crate::AdapterError::Column {
            role,
            index,
            columns,
        });
    }
    Ok(source)
}

fn check<T>(
    values: ArrayView2<'_, T>,
    present: Option<ArrayView2<'_, bool>>,
    index: usize,
    role: &'static str,
) -> BindingResult<()> {
    if let Some(present) = present {
        if values.shape() != present.shape() {
            return Err(crate::AdapterError::Shape {
                operation: role,
                expected: values.shape().to_vec(),
                actual: present.shape().to_vec(),
            });
        }
    }
    if index >= values.ncols() {
        return Err(crate::AdapterError::Column {
            role,
            index,
            columns: values.ncols(),
        });
    }
    Ok(())
}

macro_rules! source_method {
    ($method:ident, $ty:ty, $supported:ident, $convert:expr) => {
        fn $method(&self, index: usize, role: &'static str) -> BindingResult<Vec<Option<$ty>>> {
            let (values, present) = self.parts();
            check(values, present, index, role)?;
            if !T::$supported {
                return Err(unsupported_column::<T>(role, index));
            }
            crate::snapshot::values(
                values.index_axis(Axis(1), index),
                present.as_ref().map(|mask| mask.index_axis(Axis(1), index)),
                $convert,
                role,
            )
        }
    };
}

trait Parts<T> {
    fn parts(&self) -> (ArrayView2<'_, T>, Option<ArrayView2<'_, bool>>);
}
impl<T> Parts<T> for ArrayView2<'_, T> {
    fn parts(&self) -> (ArrayView2<'_, T>, Option<ArrayView2<'_, bool>>) {
        (self.view(), None)
    }
}
impl<T> Parts<T> for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn parts(&self) -> (ArrayView2<'_, T>, Option<ArrayView2<'_, bool>>) {
        (self.0.view(), Some(self.1.view()))
    }
}

macro_rules! array_source {
    ($ty:ty) => {
        impl<T: ArrayElement> ArraySource for $ty {
            fn validate(&self) -> BindingResult<()> {
                let (values, present) = self.parts();
                if let Some(present) = present {
                    if values.shape() != present.shape() {
                        return Err(crate::AdapterError::Shape {
                            operation: "source validity",
                            expected: values.shape().to_vec(),
                            actual: present.shape().to_vec(),
                        });
                    }
                }
                Ok(())
            }
            fn shape(&self) -> (usize, usize) {
                let (values, _) = self.parts();
                values.dim()
            }
            source_method!(numeric_column, f64, NUMERIC, ArrayElement::numeric);
            source_method!(category_column, String, CATEGORY, |value| value
                .category()
                .map(str::to_owned));
            source_method!(boolean_column, bool, BOOLEAN, ArrayElement::boolean);
            fn id_column(&self, index: usize, role: &'static str) -> BindingResult<Vec<usize>> {
                let (values, present) = self.parts();
                check(values, present, index, role)?;
                if !T::ID {
                    return Err(unsupported_column::<T>(role, index));
                }
                let values = values.index_axis(Axis(1), index);
                let present = present.as_ref().map(|mask| mask.index_axis(Axis(1), index));
                crate::input::ids(values, present, role).map_err(|error| match error {
                    crate::AdapterError::SourceRow { slot, value, .. } => {
                        crate::AdapterError::SourceRow {
                            slot,
                            value,
                            column: Some(index),
                        }
                    }
                    other => other,
                })
            }
            fn integer_column(
                &self,
                index: usize,
                role: &'static str,
            ) -> BindingResult<Vec<Option<crate::data::ExactInteger>>> {
                let (values, present) = self.parts();
                check(values, present, index, role)?;
                if !T::ID {
                    return Err(unsupported_column::<T>(role, index));
                }
                crate::snapshot::values(
                    values.index_axis(Axis(1), index),
                    present.as_ref().map(|mask| mask.index_axis(Axis(1), index)),
                    ArrayElement::exact_integer,
                    role,
                )
            }
            fn axis_column(&self, index: usize, role: &'static str) -> BindingResult<AxisValues> {
                if T::NUMERIC {
                    Ok(AxisValues::Numeric(NumericValues::nullable(
                        name(index),
                        self.numeric_column(index, role)?,
                    )))
                } else if T::CATEGORY {
                    Ok(AxisValues::Category(CategoryValues::nullable(
                        name(index),
                        self.category_column(index, role)?,
                    )?))
                } else {
                    Err(unsupported_column::<T>(role, index))
                }
            }
        }
    };
}
array_source!(ArrayView2<'_, T>);
array_source!((ArrayView2<'_, T>, ArrayView2<'_, bool>));
