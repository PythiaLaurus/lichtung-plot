//! Color checks share the renderer's validated observer and composition rules.
use lichtung_plot::{
    scales::{self, CvdSpec},
    Color,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

use super::{is_omitted, omitted, PyColor, PyOpaqueColor};
use crate::{data_error, native_error};

#[pyclass(
    name = "CvdSpec",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyCvdSpec(CvdSpec);

fn severity(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    if is_omitted(value) {
        Ok(1.0)
    } else {
        crate::input::numeric_argument(value)
    }
}

#[pymethods]
impl PyCvdSpec {
    #[staticmethod]
    #[pyo3(signature=(severity=omitted()), text_signature="(severity=1.0)")]
    fn protan(py: Python<'_>, severity: Py<PyAny>) -> PyResult<Self> {
        CvdSpec::protan(self::severity(&severity.into_bound(py))?)
            .map(Self)
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature=(severity=omitted()), text_signature="(severity=1.0)")]
    fn deutan(py: Python<'_>, severity: Py<PyAny>) -> PyResult<Self> {
        CvdSpec::deutan(self::severity(&severity.into_bound(py))?)
            .map(Self)
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature=(severity=omitted()), text_signature="(severity=1.0)")]
    fn tritan(py: Python<'_>, severity: Py<PyAny>) -> PyResult<Self> {
        CvdSpec::tritan(self::severity(&severity.into_bound(py))?)
            .map(Self)
            .map_err(native_error)
    }

    #[staticmethod]
    fn grayscale() -> Self {
        Self(CvdSpec::grayscale())
    }

    #[getter]
    fn mode(&self) -> &'static str {
        self.0.mode()
    }

    #[getter]
    fn severity(&self) -> Option<f64> {
        self.0.severity()
    }
}

pub(crate) fn parse(mode: &Bound<'_, PyAny>, severity: Py<PyAny>) -> PyResult<CvdSpec> {
    let py = mode.py();
    if let Ok(spec) = mode.cast::<PyCvdSpec>() {
        if !is_omitted(severity.bind(py)) {
            return Err(PyTypeError::new_err("CvdSpec already specifies severity"));
        }
        return Ok(spec.get().0);
    }
    match mode.extract::<&str>()? {
        "protan" => PyCvdSpec::protan(py, severity),
        "deutan" => PyCvdSpec::deutan(py, severity),
        "tritan" => PyCvdSpec::tritan(py, severity),
        "grayscale" if is_omitted(severity.bind(py)) => Ok(PyCvdSpec::grayscale()),
        "grayscale" => Err(PyTypeError::new_err("grayscale has no severity")),
        _ => Err(data_error(
            "mode must be protan, deutan, tritan or grayscale",
        )),
    }
    .map(|spec| spec.0)
}

fn color(value: &Bound<'_, PyAny>) -> PyResult<Color> {
    if let Ok(opaque) = value.cast::<PyOpaqueColor>() {
        Ok(opaque.get().native.into())
    } else {
        Ok(value.cast::<PyColor>()?.get().native)
    }
}

#[pyfunction(signature=(foreground, background, *, backdrop=None))]
fn contrast_ratio(
    foreground: &Bound<'_, PyAny>,
    background: &Bound<'_, PyAny>,
    backdrop: Option<&Bound<'_, PyAny>>,
) -> PyResult<f64> {
    let fg = color(foreground)?;
    let bg = color(background)?;
    match backdrop {
        None => scales::contrast_ratio(fg, bg),
        Some(base) => {
            scales::contrast_ratio_with_backdrop(fg, bg, crate::output::region::matte(base)?)
        }
    }
    .map_err(native_error)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyCvdSpec>()?;
    m.add_function(wrap_pyfunction!(contrast_ratio, m)?)
}
