//! Author-supplied document properties, independent of a figure's labels.
use crate::values::data::PyTimestamp;
use lichtung_plot::output::DocumentMetadata;
use pyo3::{prelude::*, types::PyTuple};

#[pyclass(
    name = "DocumentMetadata",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyDocumentMetadata {
    pub(crate) native: DocumentMetadata,
}

#[pymethods]
impl PyDocumentMetadata {
    #[new]
    #[pyo3(signature=(*, title=None, author=None, subject=None, keywords=None, creator=None, creation_time=None))]
    fn new(
        title: Option<String>,
        author: Option<String>,
        subject: Option<String>,
        keywords: Option<Vec<String>>,
        creator: Option<String>,
        creation_time: Option<PyRef<'_, PyTimestamp>>,
    ) -> Self {
        Self {
            native: DocumentMetadata {
                title,
                author,
                subject,
                keywords: keywords.unwrap_or_default(),
                creator,
                creation_time: creation_time.map(|time| time.native.clone()),
            },
        }
    }

    #[getter]
    fn title(&self) -> Option<&str> {
        self.native.title.as_deref()
    }
    #[getter]
    fn author(&self) -> Option<&str> {
        self.native.author.as_deref()
    }
    #[getter]
    fn subject(&self) -> Option<&str> {
        self.native.subject.as_deref()
    }
    #[getter]
    fn creator(&self) -> Option<&str> {
        self.native.creator.as_deref()
    }
    #[getter]
    fn keywords<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.keywords.iter())
    }
    #[getter]
    fn creation_time(&self) -> Option<PyTimestamp> {
        self.native
            .creation_time
            .clone()
            .map(|native| PyTimestamp { native })
    }
}
