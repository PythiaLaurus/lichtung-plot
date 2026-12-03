//! Original significance declarations and their actual captured result variables.

use lichtung_plot::{
    data::{DataSourceInfo, KeyValues},
    elements::{
        SignificanceAnnotation, SignificanceBinding, SignificanceFacetInput, SignificanceMark,
        SignificanceMarkInput, SignificanceTarget, SignificanceTargetInput,
    },
    layout::FacetBinding,
};
use pyo3::{prelude::*, types::PyTuple};

use super::data::{
    access::PyFacetCell, capture_key, key_object, key_values_object, source::PyDataSourceInfo,
    PyCategoryValues, PyNumericValues,
};

macro_rules! value {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name=$name,module=$module,frozen,skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

value!(
    PySignificanceTarget,
    "SignificanceTarget",
    "lichtung_plot.elements",
    SignificanceTarget
);
value!(
    PySignificanceAnnotation,
    "SignificanceAnnotation",
    "lichtung_plot.elements",
    SignificanceAnnotation
);
value!(
    PySignificanceBinding,
    "SignificanceBinding",
    "lichtung_plot.elements",
    SignificanceBinding
);
value!(
    PySignificanceTargetInput,
    "SignificanceTargetInput",
    "lichtung_plot.elements",
    SignificanceTargetInput
);
value!(
    PySignificanceMarkInput,
    "SignificanceMarkInput",
    "lichtung_plot.elements",
    SignificanceMarkInput
);
value!(
    PySignificanceFacetInput,
    "SignificanceFacetInput",
    "lichtung_plot.elements",
    SignificanceFacetInput
);
value!(
    PyFacetBinding,
    "FacetBinding",
    "lichtung_plot.layout",
    FacetBinding
);

fn mark_object(py: Python<'_>, mark: SignificanceMark) -> PyResult<Py<PyAny>> {
    Ok(match mark {
        SignificanceMark::PValue(value) => value.into_pyobject(py)?.into_any().unbind(),
        SignificanceMark::NotSignificant => "ns".into_pyobject(py)?.into_any().unbind(),
        SignificanceMark::OneStar => "*".into_pyobject(py)?.into_any().unbind(),
        SignificanceMark::TwoStars => "**".into_pyobject(py)?.into_any().unbind(),
        SignificanceMark::ThreeStars => "***".into_pyobject(py)?.into_any().unbind(),
        SignificanceMark::FourStars => "****".into_pyobject(py)?.into_any().unbind(),
    })
}

fn sources_tuple<'py>(
    py: Python<'py>,
    sources: Vec<&DataSourceInfo>,
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        sources.into_iter().map(|native| PyDataSourceInfo {
            native: native.clone(),
        }),
    )
}

fn key_source(values: &KeyValues) -> &DataSourceInfo {
    match values {
        KeyValues::Strings(values) => values.get_source(),
        KeyValues::Raw(values) => values.get_source(),
        _ => unreachable!("all current key columns"),
    }
}

#[pymethods]
impl PySignificanceTarget {
    #[staticmethod]
    fn category(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: SignificanceTarget::category(capture_key(key)?),
        })
    }
    #[staticmethod]
    fn category_series(category: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: SignificanceTarget::category_series(
                capture_key(category)?,
                capture_key(series)?,
            ),
        })
    }
    fn get_category(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, self.native.get_category())
    }
    fn get_series(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_series()
            .map(|key| key_object(py, key))
            .transpose()
    }
}

#[pymethods]
impl PySignificanceAnnotation {
    #[getter]
    fn mark(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        mark_object(py, self.native.mark())
    }
    fn at_target(&self) -> Option<PySignificanceTarget> {
        self.native
            .at_target()
            .cloned()
            .map(|native| PySignificanceTarget { native })
    }
    fn endpoints(&self) -> Option<(PySignificanceTarget, PySignificanceTarget)> {
        self.native.endpoints().map(|(left, right)| {
            (
                PySignificanceTarget {
                    native: left.clone(),
                },
                PySignificanceTarget {
                    native: right.clone(),
                },
            )
        })
    }
    #[getter]
    fn facet_cell(&self) -> Option<PyFacetCell> {
        self.native
            .facet_cell()
            .cloned()
            .map(|native| PyFacetCell { native })
    }
    #[getter]
    fn binding(&self) -> Option<PySignificanceBinding> {
        self.native
            .binding()
            .cloned()
            .map(|native| PySignificanceBinding { native })
    }
    #[getter]
    fn binding_row(&self) -> Option<usize> {
        self.native.binding_row()
    }
    fn get_significance_split(&self) -> Option<PyFacetBinding> {
        self.native
            .get_significance_split()
            .cloned()
            .map(|native| PyFacetBinding { native })
    }
}

#[pymethods]
impl PySignificanceBinding {
    fn get_attached(&self) -> Option<PySignificanceTargetInput> {
        self.native
            .get_attached()
            .cloned()
            .map(|native| PySignificanceTargetInput { native })
    }
    fn get_pairwise(&self) -> Option<(PySignificanceTargetInput, PySignificanceTargetInput)> {
        self.native.get_pairwise().map(|(left, right)| {
            (
                PySignificanceTargetInput {
                    native: left.clone(),
                },
                PySignificanceTargetInput {
                    native: right.clone(),
                },
            )
        })
    }
    #[getter]
    fn marks(&self) -> PySignificanceMarkInput {
        PySignificanceMarkInput {
            native: self.native.marks().clone(),
        }
    }
    #[getter]
    fn facets(&self) -> PySignificanceFacetInput {
        PySignificanceFacetInput {
            native: self.native.facets().clone(),
        }
    }
}

#[pymethods]
impl PySignificanceTargetInput {
    fn get_column(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.native {
            SignificanceTargetInput::Column(values) => Ok(Some(key_values_object(py, values)?)),
            _ => Ok(None),
        }
    }
    fn get_category_series(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        match &self.native {
            SignificanceTargetInput::CategorySeries(category, series) => Ok(Some((
                key_values_object(py, category)?,
                key_values_object(py, series)?,
            ))),
            _ => Ok(None),
        }
    }
    fn get_fixed(&self) -> Option<PySignificanceTarget> {
        match &self.native {
            SignificanceTargetInput::Fixed(target) => Some(PySignificanceTarget {
                native: target.clone(),
            }),
            _ => None,
        }
    }
    fn get_values<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match &self.native {
            SignificanceTargetInput::Values(targets) => Ok(Some(PyTuple::new(
                py,
                targets
                    .iter()
                    .cloned()
                    .map(|native| PySignificanceTarget { native }),
            )?)),
            _ => Ok(None),
        }
    }
    #[getter]
    fn sources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        sources_tuple(
            py,
            match &self.native {
                SignificanceTargetInput::Column(values) => vec![key_source(values)],
                SignificanceTargetInput::CategorySeries(category, series) => {
                    vec![key_source(category), key_source(series)]
                }
                _ => vec![],
            },
        )
    }
}

#[pymethods]
impl PySignificanceMarkInput {
    fn get_p_values(&self) -> Option<PyNumericValues> {
        match &self.native {
            SignificanceMarkInput::PValues(values) => Some(PyNumericValues {
                native: values.clone(),
            }),
            _ => None,
        }
    }
    fn get_categories<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(PyCategoryValues, Bound<'py, PyTuple>)>> {
        match &self.native {
            SignificanceMarkInput::Categories { values, mapping } => {
                let mapping = mapping
                    .iter()
                    .map(|(key, mark)| Ok((key.as_str(), mark_object(py, *mark)?)))
                    .collect::<PyResult<Vec<_>>>()?;
                Ok(Some((
                    PyCategoryValues {
                        native: values.clone(),
                    },
                    PyTuple::new(py, mapping)?,
                )))
            }
            _ => Ok(None),
        }
    }
    fn get_fixed(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.native {
            SignificanceMarkInput::Fixed(mark) => Ok(Some(mark_object(py, *mark)?)),
            _ => Ok(None),
        }
    }
    fn get_values<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match &self.native {
            SignificanceMarkInput::Values(values) => Ok(Some(PyTuple::new(
                py,
                values
                    .iter()
                    .map(|mark| mark_object(py, *mark))
                    .collect::<PyResult<Vec<_>>>()?,
            )?)),
            _ => Ok(None),
        }
    }
    #[getter]
    fn sources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        sources_tuple(
            py,
            match &self.native {
                SignificanceMarkInput::PValues(values) => vec![values.get_source()],
                SignificanceMarkInput::Categories { values, .. } => vec![values.get_source()],
                _ => vec![],
            },
        )
    }
}

#[pymethods]
impl PySignificanceFacetInput {
    fn get_fixed(&self) -> Option<PyFacetCell> {
        match &self.native {
            SignificanceFacetInput::Fixed(facet) => Some(PyFacetCell {
                native: facet.clone(),
            }),
            _ => None,
        }
    }
    fn get_values<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match &self.native {
            SignificanceFacetInput::Values(facets) => Ok(Some(PyTuple::new(
                py,
                facets.iter().cloned().map(|native| PyFacetCell { native }),
            )?)),
            _ => Ok(None),
        }
    }
    fn get_split(&self) -> Option<PyFacetBinding> {
        match &self.native {
            SignificanceFacetInput::Split(binding) => Some(PyFacetBinding {
                native: binding.clone(),
            }),
            _ => None,
        }
    }
}

#[pymethods]
impl PyFacetBinding {
    fn get_wrap(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_wrap()
            .map(|values| key_values_object(py, values))
            .transpose()
    }
    fn get_grid(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        self.native
            .get_grid()
            .map(|(row, column)| Ok((key_values_object(py, row)?, key_values_object(py, column)?)))
            .transpose()
    }
    #[getter]
    fn sources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        sources_tuple(
            py,
            match &self.native {
                FacetBinding::Wrap(values) => vec![key_source(values)],
                FacetBinding::Grid { row, column } => vec![key_source(row), key_source(column)],
            },
        )
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PySignificanceTarget>()?;
    module.add_class::<PySignificanceAnnotation>()?;
    module.add_class::<PySignificanceBinding>()?;
    module.add_class::<PySignificanceTargetInput>()?;
    module.add_class::<PySignificanceMarkInput>()?;
    module.add_class::<PySignificanceFacetInput>()?;
    module.add_class::<PyFacetBinding>()
}
