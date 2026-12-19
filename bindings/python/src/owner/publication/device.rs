//! Bind the native device lifecycle to a synchronous Python device and session.
mod host;
mod writer;

use std::io;

use lichtung_plot::{
    output::{
        DeviceCapabilities, DeviceSession, DeviceTarget, JobInfo, PageInfo, PublicationDevice,
        PublicationItem, PublicationJob,
    },
    Error, Result,
};
use pyo3::{
    exceptions::{PyAttributeError, PyTypeError},
    prelude::*,
    types::PyTuple,
};

use writer::{PyDeviceWriter, Sink};

#[pyclass(frozen, name = "DeviceCapabilities", module = "lichtung_plot.output")]
pub(super) struct PyCapabilities(DeviceCapabilities);

#[pymethods]
impl PyCapabilities {
    #[staticmethod]
    fn byte_page(suffix: &str, mime_type: &str) -> Self {
        Self(DeviceCapabilities::byte_page(suffix, mime_type))
    }
    #[staticmethod]
    fn byte_pages(suffix: &str, mime_type: &str) -> Self {
        Self(DeviceCapabilities::byte_pages(suffix, mime_type))
    }
    #[staticmethod]
    fn native_page() -> Self {
        Self(DeviceCapabilities::native_page())
    }
    #[staticmethod]
    fn native_pages() -> Self {
        Self(DeviceCapabilities::native_pages())
    }

    fn bookmarks(&self, enabled: bool) -> Self {
        Self(self.0.clone().bookmarks(enabled))
    }

    #[getter]
    fn supports_bookmarks(&self) -> bool {
        self.0.supports_bookmarks()
    }

    fn polygon_fills(&self, colors: &Bound<'_, PyAny>) -> PyResult<Self> {
        let colors = colors
            .try_iter()?
            .map(|color| {
                let color = color?;
                let [r, g, b] = color.extract::<[Bound<'_, PyAny>; 3]>()?;
                Ok([
                    crate::input::numeric_argument::<u8>(&r)?,
                    crate::input::numeric_argument(&g)?,
                    crate::input::numeric_argument(&b)?,
                ])
            })
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Self(self.0.clone().polygon_fills(colors)))
    }

    #[getter]
    fn suffix(&self) -> Option<&str> {
        self.0.suffix()
    }
    #[getter]
    fn mime_type(&self) -> Option<&str> {
        self.0.mime_type()
    }
    #[getter]
    fn supports_multiple_pages(&self) -> bool {
        self.0.supports_multiple_pages()
    }
}

#[pyclass(frozen, name = "DeviceTarget", module = "lichtung_plot.output")]
struct PyTarget {
    #[pyo3(get)]
    writer: Option<Py<PyDeviceWriter>>,
    contact: Option<Py<host::Contact>>,
}

#[pyclass(frozen, name = "PublicationJob", module = "lichtung_plot.output")]
struct PyJob {
    #[pyo3(get)]
    bookmarks: Py<PyTuple>,
    #[pyo3(get)]
    pages: Py<PyTuple>,
    #[pyo3(get)]
    page_info: Py<PyTuple>,
}

#[pyclass(frozen, name = "JobInfo", module = "lichtung_plot.output")]
struct PyJobInfo {
    #[pyo3(get)]
    bookmarks: Py<PyTuple>,
    #[pyo3(get)]
    page_count: usize,
}

#[pyclass(frozen, name = "PageInfo", module = "lichtung_plot.output")]
struct PyPageInfo(PageInfo);

#[pymethods]
impl PyPageInfo {
    #[getter]
    fn index(&self) -> usize {
        self.0.index()
    }

    #[getter]
    fn size_css_px(&self) -> (f64, f64) {
        self.0.size_css_px()
    }

    fn point_frame(&self) -> PyResult<PyPointFrame> {
        self.0
            .point_frame()
            .map(PyPointFrame)
            .map_err(crate::native_error)
    }
}

#[pyclass(frozen, name = "PointFrame", module = "lichtung_plot.output")]
struct PyPointFrame(lichtung_plot::output::PointFrame);

#[pymethods]
impl PyPointFrame {
    #[getter]
    fn page_box(&self) -> (f64, f64, f64, f64) {
        self.0.page_box.into()
    }

    #[getter]
    fn css_to_pt(&self) -> (f64, f64, f64, f64, f64, f64) {
        self.0.css_to_pt.into()
    }

    #[getter]
    fn clip_css_px(&self) -> Option<crate::values::layout_report::PyRect> {
        self.0
            .clip_css_px
            .map(|native| crate::values::layout_report::PyRect { native })
    }
}

pub(super) struct Device {
    factory: Py<PyAny>,
    capabilities: DeviceCapabilities,
}

fn original(error: PyErr) -> Error {
    Error::Io(io::Error::other(error))
}

fn optional<'py>(object: &Bound<'py, PyAny>, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    match object.getattr(name) {
        Ok(method) => Ok(Some(method)),
        Err(error) if error.is_instance_of::<PyAttributeError>(object.py()) => Ok(None),
        Err(error) => Err(error),
    }
}

impl Device {
    pub(super) fn new(factory: &Bound<'_, PyAny>) -> PyResult<Self> {
        let caps = factory.call_method0("capabilities")?;
        let capabilities = caps.cast::<PyCapabilities>()?.get().0.clone();
        Ok(Self {
            factory: factory.clone().unbind(),
            capabilities,
        })
    }
}

impl PublicationDevice for Device {
    fn capabilities(&self) -> DeviceCapabilities {
        self.capabilities.clone()
    }

    fn check(&self, job: &PublicationJob<'_>) -> Result<()> {
        Python::attach(|py| -> PyResult<()> {
            if let Some(check) = optional(self.factory.bind(py), "check")? {
                let pages = job
                    .pages()
                    .map(|page| {
                        Py::new(
                            py,
                            crate::output::page::PyPublicationPage::from_native(page),
                        )
                    })
                    .collect::<PyResult<Vec<_>>>()?;
                let page_info = job
                    .page_info()
                    .map(|page| Py::new(py, PyPageInfo(page)))
                    .collect::<PyResult<Vec<_>>>()?;
                check.call1((PyJob {
                    bookmarks: super::pages::bookmark_tuple(py, job.bookmarks())?,
                    pages: PyTuple::new(py, pages)?.unbind(),
                    page_info: PyTuple::new(py, page_info)?.unbind(),
                },))?;
            }
            Ok(())
        })
        .map_err(original)
    }

    fn begin<'a>(
        &'a mut self,
        target: DeviceTarget<'a>,
        job: &JobInfo,
    ) -> Result<Box<dyn DeviceSession + 'a>> {
        let session = Python::attach(|py| -> PyResult<_> {
            let (mut sink, host) = match target {
                DeviceTarget::Writer(w) => (Some(Sink::new(py, w)?), None),
                DeviceTarget::Native(native) => (None, Some(host::Host::new(py, native)?)),
            };
            let target = PyTarget {
                writer: sink.as_ref().map(|s| s.proxy(py)),
                contact: host.as_ref().map(|h| h.proxy(py)),
            };
            let info = PyJobInfo {
                bookmarks: super::pages::bookmark_tuple(py, job.bookmarks())?,
                page_count: job.page_count(),
            };
            let begin = || {
                self.factory
                    .bind(py)
                    .call_method1("begin", (target, info))
                    .map(Bound::unbind)
            };
            let object = if let Some(output) = sink.as_mut() {
                output.during(begin)
            } else {
                begin()
            }?;
            if let Some(h) = &host {
                h.end_begin();
            }
            if object.is_none(py) {
                return Err(PyTypeError::new_err("device.begin must return a session"));
            }
            Ok(Session {
                object,
                sink,
                _host: host,
            })
        })
        .map_err(original)?;
        Ok(Box::new(session))
    }
}

struct Session<'a> {
    object: Py<PyAny>,
    sink: Option<Sink<'a>>,
    _host: Option<host::Host<'a>>,
}

impl Session<'_> {
    fn invoke(&mut self, f: impl FnOnce(&Bound<'_, PyAny>) -> PyResult<()>) -> Result<()> {
        let call = || Python::attach(|py| f(self.object.bind(py)));
        if let Some(output) = &mut self.sink {
            output.during(call)
        } else {
            call()
        }
        .map_err(original)
    }
}

impl DeviceSession for Session<'_> {
    fn begin_page(&mut self, info: &PageInfo) -> Result<()> {
        self.invoke(|session| {
            let page = PyPageInfo(*info);
            session.call_method1("begin_page", (page,))?;
            Ok(())
        })
    }
    fn draw_items(&mut self, items: &[PublicationItem<'_>]) -> Result<()> {
        self.invoke(|session| {
            let py = session.py();
            let items = items
                .iter()
                .map(|item| crate::output::page::item(py, item.clone()))
                .collect::<PyResult<Vec<_>>>()?;
            session.call_method1("draw_items", (PyTuple::new(py, items)?,))?;
            Ok(())
        })
    }
    fn end_page(&mut self) -> Result<()> {
        self.invoke(|session| session.call_method0("end_page").map(drop))
    }
    fn finish(&mut self) -> Result<()> {
        self.invoke(|session| session.call_method0("finish").map(drop))
    }
    fn abort(&mut self) -> Result<()> {
        // The last method's scope is already invalid. Cleanup can release
        // resources but cannot resume writing a failed document.
        Python::attach(|py| -> PyResult<()> {
            if let Some(abort) = optional(self.object.bind(py), "abort")? {
                abort.call0()?;
            }
            Ok(())
        })
        .map_err(original)
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCapabilities>()?;
    module.add_class::<PyDeviceWriter>()?;
    module.add_class::<PyTarget>()?;
    module.add_class::<PyJob>()?;
    module.add_class::<PyJobInfo>()?;
    module.add_class::<PyPointFrame>()?;
    module.add_class::<PyPageInfo>()
}
