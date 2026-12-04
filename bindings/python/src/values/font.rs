//! Native font preferences and operation-local discovery results.

use crate::operation::{self, PyCancelToken};
use lichtung_plot::text::{
    self as core, FontDiscovery, FontFamily, FontFamilyReport, FontScope, FontSourceIssue,
    FontStack, FontStyle, FontSupport, FontVariantReport,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyList, PyString},
};

pub(super) fn font_stack(family: &Bound<'_, PyAny>) -> PyResult<FontStack> {
    let selections = if let Ok(name) = family.cast::<PyString>() {
        vec![name.extract::<String>()?]
    } else if let Ok(names) = family.cast::<PyList>() {
        names
            .iter()
            .map(|name| name.extract::<String>())
            .collect::<PyResult<Vec<_>>>()?
    } else {
        return Err(PyTypeError::new_err(
            "family requires a string or a list of strings",
        ));
    };
    FontStack::new(
        selections
            .iter()
            .map(|name| FontFamily::parse_selection(name))
            .collect::<lichtung_plot::Result<Vec<_>>>()
            .map_err(crate::native_error)?,
    )
    .map_err(crate::native_error)
}

macro_rules! report {
    ($class:ident, $name:literal, $native:ty) => {
        #[pyclass(name=$name,module="lichtung_plot.text",frozen,eq,skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq)]
        pub(crate) struct $class {
            native: $native,
        }
    };
}

report!(PyFontFamilyReport, "FontFamilyReport", FontFamilyReport);
report!(PyFontVariantReport, "FontVariantReport", FontVariantReport);
report!(PyFontSourceIssue, "FontSourceIssue", FontSourceIssue);

#[pymethods]
impl PyFontFamilyReport {
    #[getter]
    fn requested(&self) -> &str {
        &self.native.requested
    }
    #[getter]
    fn family(&self) -> Option<&str> {
        self.native.family.as_deref()
    }
    #[getter]
    fn discovery(&self) -> &'static str {
        match self.native.discovery {
            FontDiscovery::Found => "found",
            FontDiscovery::NotFound => "not_found",
            FontDiscovery::Undetermined => "undetermined",
        }
    }
    #[getter]
    fn support(&self) -> &'static str {
        match self.native.support {
            FontSupport::Full => "full",
            FontSupport::Partial => "partial",
            FontSupport::None => "none",
            FontSupport::NotChecked => "not_checked",
        }
    }
    #[getter]
    fn variants(&self) -> Vec<PyFontVariantReport> {
        self.native
            .variants
            .iter()
            .cloned()
            .map(|native| PyFontVariantReport { native })
            .collect()
    }
    #[getter]
    fn source_issues(&self) -> Vec<PyFontSourceIssue> {
        self.native
            .source_issues
            .iter()
            .cloned()
            .map(|native| PyFontSourceIssue { native })
            .collect()
    }
    #[getter]
    fn reason(&self) -> Option<&str> {
        self.native.reason.as_deref()
    }
}

#[pymethods]
impl PyFontVariantReport {
    #[getter]
    fn style(&self) -> &'static str {
        match self.native.style {
            FontStyle::Normal => "normal",
            FontStyle::Oblique => "oblique",
            FontStyle::Italic => "italic",
        }
    }
    #[getter]
    fn weight(&self) -> u16 {
        self.native.weight
    }
    #[getter]
    fn width(&self) -> u16 {
        self.native.width
    }
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name.as_deref()
    }
    #[getter]
    fn supported(&self) -> bool {
        self.native.supported
    }
    #[getter]
    fn reason(&self) -> Option<&str> {
        self.native.reason.as_deref()
    }
}

#[pymethods]
impl PyFontSourceIssue {
    #[getter]
    fn path(&self) -> std::path::PathBuf {
        self.native.path.clone()
    }
    #[getter]
    fn face_index(&self) -> Option<u32> {
        self.native.face_index
    }
    #[getter]
    fn reason(&self) -> &str {
        &self.native.reason
    }
}

#[pyfunction]
#[pyo3(signature=(*,cancel=None,memory_limit_bytes=None,work_limit=None))]
fn font_families(
    py: Python<'_>,
    cancel: Option<PyRef<'_, PyCancelToken>>,
    #[pyo3(from_py_with = crate::input::numeric_argument)] memory_limit_bytes: Option<u64>,
    #[pyo3(from_py_with = crate::input::numeric_argument)] work_limit: Option<u64>,
) -> PyResult<Vec<String>> {
    crate::callbacks::with_operation(
        py,
        Vec::new(),
        None,
        operation::options(cancel, memory_limit_bytes, work_limit),
        core::font_families_with_operation,
    )
}

#[pyfunction]
#[pyo3(signature=(families=None,*,all=false,cancel=None,memory_limit_bytes=None,work_limit=None))]
fn check_fonts(
    py: Python<'_>,
    families: Option<&Bound<'_, PyAny>>,
    all: bool,
    cancel: Option<PyRef<'_, PyCancelToken>>,
    #[pyo3(from_py_with = crate::input::numeric_argument)] memory_limit_bytes: Option<u64>,
    #[pyo3(from_py_with = crate::input::numeric_argument)] work_limit: Option<u64>,
) -> PyResult<Vec<PyFontFamilyReport>> {
    let scope = match (families, all) {
        (None, true) => FontScope::All,
        (Some(families), false) => FontScope::Selected(font_stack(families)?.families().to_vec()),
        _ => {
            return Err(PyTypeError::new_err(
                "choose a nonempty family selection or all=True",
            ))
        }
    };
    let reports = crate::callbacks::with_operation(
        py,
        Vec::new(),
        None,
        operation::options(cancel, memory_limit_bytes, work_limit),
        move |options| core::check_fonts_with_operation(scope, options),
    )?;
    Ok(reports
        .into_iter()
        .map(|native| PyFontFamilyReport { native })
        .collect())
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyFontFamilyReport>()?;
    module.add_class::<PyFontVariantReport>()?;
    module.add_class::<PyFontSourceIssue>()?;
    module.add_function(wrap_pyfunction!(font_families, module)?)?;
    module.add_function(wrap_pyfunction!(check_fonts, module)?)
}
