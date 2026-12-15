//! Owned native opacity bindings, without source lookups or retained callbacks.

use super::data::{index, key_object, key_values_object, PyBounds, PyKeyColumns, PyNumericValues};
use super::{is_omitted, omitted};
use lichtung_plot::scales::{AlphaEncoding, AlphaMapping, AlphaSemantics, AlphaValues};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

#[pyclass(
    name = "AlphaValues",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAlphaValues {
    native: AlphaValues,
}

#[pymethods]
impl PyAlphaValues {
    #[new]
    fn new(name: &str, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: AlphaValues::new(
                name,
                crate::input::entries(values, "alpha coefficients")?
                    .iter()
                    .map(crate::input::alpha_number)
                    .collect::<PyResult<Vec<_>>>()?,
            )
            .map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn name(&self) -> &str {
        self.native.name()
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    fn __getitem__(&self, value: &Bound<'_, PyAny>) -> PyResult<f64> {
        let at = index(value, self.native.len())?;
        Ok(self.native.get(at).expect("checked alpha index"))
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(PyTuple::new(py, self.native.values().iter().copied())?
            .try_iter()?
            .into_any()
            .unbind())
    }

    #[getter]
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.values().iter().copied())
    }

    #[getter]
    fn semantics(&self) -> &'static str {
        match self.native.semantics() {
            AlphaSemantics::Undeclared => "undeclared",
            AlphaSemantics::Continuous => "continuous",
            AlphaSemantics::Categorical => "categorical",
            AlphaSemantics::Threshold => "threshold",
        }
    }

    fn get(&self, index: usize) -> Option<f64> {
        self.native.get(index)
    }

    fn select(&self, indices: Vec<usize>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.select(indices).map_err(crate::native_error)?,
        })
    }

    fn get_numeric_source(&self) -> Option<PyNumericValues> {
        self.native
            .get_numeric_source()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    fn get_category_source(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_category_source()
            .map(|values| key_values_object(py, values))
            .transpose()
    }

    fn get_threshold_indices<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .get_threshold_indices()
            .map(|indices| PyTuple::new(py, indices.iter().copied()))
            .transpose()
    }

    fn get_mapping(&self) -> PyAlphaMapping {
        PyAlphaMapping {
            native: self.native.get_mapping().clone(),
        }
    }

    fn examples<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.examples().iter().copied())
    }
}

type Pair = (f64, f64);

#[pyclass(
    name = "AlphaMapping",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyAlphaMapping {
    pub(crate) native: AlphaMapping,
}

impl PyAlphaMapping {
    fn validated(native: AlphaMapping) -> PyResult<Self> {
        native.validate_authored().map_err(crate::native_error)?;
        Ok(Self { native })
    }
}

#[pymethods]
impl PyAlphaMapping {
    #[staticmethod]
    fn linear(domain: &Bound<'_, PyAny>, range: &Bound<'_, PyAny>) -> PyResult<Self> {
        let domain = crate::input::alpha::domain(domain)?;
        let range = crate::input::alpha::alpha_range(range)?;
        Self::validated(AlphaMapping::Linear {
            domain: [domain.0, domain.1],
            range: [range.0, range.1],
        })
    }

    #[staticmethod]
    fn log10(domain: &Bound<'_, PyAny>, range: &Bound<'_, PyAny>) -> PyResult<Self> {
        let domain = crate::input::alpha::domain(domain)?;
        let range = crate::input::alpha::alpha_range(range)?;
        Self::validated(AlphaMapping::Log10 {
            domain: [domain.0, domain.1],
            range: [range.0, range.1],
        })
    }

    #[staticmethod]
    fn categorical(entries: &Bound<'_, PyAny>) -> PyResult<Self> {
        let entries = super::map_ordered_sequence(entries, |entry| {
            let [key, alpha] = crate::input::alpha::pair(entry, "categorical alpha entry")?;
            Ok((
                super::data::capture_key(&key)?,
                crate::input::alpha::alpha_number(&alpha)?,
            ))
        })?;
        Self::validated(AlphaMapping::Categorical(entries))
    }

    #[staticmethod]
    fn threshold(boundaries: &Bound<'_, PyAny>, alphas: &Bound<'_, PyAny>) -> PyResult<Self> {
        let boundaries = crate::input::alpha::alpha_numbers(boundaries, "alpha threshold")?;
        let alphas = crate::input::alpha::alpha_numbers(alphas, "alpha coefficient")?;
        Self::validated(AlphaMapping::Threshold { boundaries, alphas })
    }

    #[staticmethod]
    #[pyo3(signature = (domain, evaluated_or_mapper, *, samples = omitted()))]
    fn continuous(
        py: Python<'_>,
        domain: &Bound<'_, PyAny>,
        evaluated_or_mapper: &Bound<'_, PyAny>,
        samples: Py<PyAny>,
    ) -> PyResult<Self> {
        let domain = crate::input::alpha::domain(domain)?;
        let samples = &samples.into_bound(py);
        if evaluated_or_mapper.is_callable() {
            let mapper = crate::input::alpha::callable(evaluated_or_mapper)?;
            let samples = if is_omitted(samples) {
                Vec::new()
            } else {
                crate::input::alpha::alpha_numbers(samples, "alpha sample")?
            };
            let mut failure = None;
            let result = AlphaMapping::continuous(domain, samples, |value| {
                if failure.is_some() {
                    return 0.0;
                }
                crate::input::alpha::callback_alpha(mapper.call1((value,)), &mut failure)
            });
            if let Some(error) = failure {
                return Err(error);
            }
            Ok(Self {
                native: result.map_err(crate::native_error)?,
            })
        } else {
            if !is_omitted(samples) {
                return Err(PyTypeError::new_err(
                    "samples require a callable alpha mapper",
                ));
            }
            let evaluated = super::map_ordered_sequence(evaluated_or_mapper, |entry| {
                let [coordinate, alpha] =
                    crate::input::alpha::pair(entry, "alpha evaluated entry")?;
                Ok((
                    crate::input::alpha::alpha_literal(&coordinate, "alpha evaluated coordinate")?,
                    crate::input::alpha::alpha_number(&alpha)?,
                ))
            })?;
            Self::validated(AlphaMapping::Continuous {
                domain: [domain.0, domain.1],
                evaluated,
            })
        }
    }

    fn get_linear(&self) -> Option<(Pair, Pair)> {
        if let AlphaMapping::Linear {
            domain: [a, b],
            range: [lo, hi],
        } = self.native
        {
            Some(((a, b), (lo, hi)))
        } else {
            None
        }
    }

    fn get_log10(&self) -> Option<(Pair, Pair)> {
        if let AlphaMapping::Log10 {
            domain: [a, b],
            range: [lo, hi],
        } = self.native
        {
            Some(((a, b), (lo, hi)))
        } else {
            None
        }
    }

    fn get_continuous<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(Pair, Bound<'py, PyTuple>)>> {
        if let AlphaMapping::Continuous {
            domain: [a, b],
            evaluated,
        } = &self.native
        {
            Ok(Some((
                (*a, *b),
                PyTuple::new(py, evaluated.iter().copied())?,
            )))
        } else {
            Ok(None)
        }
    }

    fn get_categorical<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        if let AlphaMapping::Categorical(entries) = &self.native {
            let entries = entries
                .iter()
                .map(|(key, alpha)| Ok((key_object(py, key)?, *alpha)))
                .collect::<PyResult<Vec<_>>>()?;
            Ok(Some(PyTuple::new(py, entries)?))
        } else {
            Ok(None)
        }
    }

    fn get_threshold<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(Bound<'py, PyTuple>, Bound<'py, PyTuple>)>> {
        if let AlphaMapping::Threshold { boundaries, alphas } = &self.native {
            Ok(Some((
                PyTuple::new(py, boundaries.iter().copied())?,
                PyTuple::new(py, alphas.iter().copied())?,
            )))
        } else {
            Ok(None)
        }
    }
}

#[pyclass(
    name = "_AlphaEncoding",
    module = "lichtung_plot._native",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAlphaEncoding {
    pub(crate) native: AlphaEncoding,
}

#[pymethods]
impl PyAlphaEncoding {
    #[staticmethod]
    fn theme() -> Self {
        Self {
            native: AlphaEncoding::theme(),
        }
    }

    #[staticmethod]
    fn fixed(alpha: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: AlphaEncoding::fixed(crate::input::alpha_number(alpha)?)
                .map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn observations(values: PyRef<'_, PyAlphaValues>) -> Self {
        let native = values.native.clone();
        drop(values);
        Self {
            native: AlphaEncoding::observations(native),
        }
    }

    #[staticmethod]
    fn single(values: PyRef<'_, PyAlphaValues>) -> PyResult<Self> {
        let native = values.native.clone();
        drop(values);
        Ok(Self {
            native: AlphaEncoding::single(native).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn values(&self) -> Option<PyAlphaValues> {
        self.native
            .values()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn get_fixed(&self) -> Option<f64> {
        self.native.get_fixed()
    }

    fn get_observations(&self) -> Option<PyAlphaValues> {
        self.native
            .get_observations()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn get_single(&self) -> Option<PyAlphaValues> {
        self.native
            .get_single()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn get_keyed(&self) -> Option<(PyKeyColumns, PyAlphaValues)> {
        self.native.get_keyed().map(|(keys, values)| {
            (
                PyKeyColumns {
                    native: keys.clone(),
                },
                PyAlphaValues {
                    native: values.clone(),
                },
            )
        })
    }

    fn get_bins(&self) -> Option<(PyBounds, PyKeyColumns, PyAlphaValues)> {
        self.native.get_bins().map(|(bounds, keys, values)| {
            (
                PyBounds {
                    native: bounds.clone(),
                },
                PyKeyColumns {
                    native: keys.clone(),
                },
                PyAlphaValues {
                    native: values.clone(),
                },
            )
        })
    }

    fn is_theme(&self) -> bool {
        self.native.is_theme()
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyAlphaValues>()?;
    module.add_class::<PyAlphaMapping>()?;
    module.add_class::<PyAlphaEncoding>()
}
