//! Own each page's native declaration and pin its Python callbacks independently.
use std::sync::Arc;

use lichtung_plot::{
    operation::OperationOptions,
    output::{ItemSelector, PageSnapshot, PageSource, Pages, PdfBookmark, Publication},
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBytes, PyDict, PyString, PyTuple},
    PyTraverseError, PyVisit,
};

use super::{
    device::Device, Kwargs, NativePlot, PyCanvasOwner, PyComposite, PyFacetedOwner, PyOutput,
    PyPlotOwner, PyWriter,
};
use crate::{
    callbacks::{self, CallbackRoots},
    operation::{self, PyCancelToken},
    output::pixels::owned_bytes,
    values::{text_value, PyText},
};

pub(crate) fn page_selector(selector: &Bound<'_, PyAny>) -> PyResult<ItemSelector> {
    if let Ok(name) = selector.cast::<PyString>() {
        let name = name.to_str()?;
        if name.is_empty() {
            return Err(crate::data_error("occurrence name must be nonempty"));
        }
        return Ok(name.into());
    }
    Ok(crate::input::numeric_argument::<usize>(selector)?.into())
}

pub(super) fn copy_figure(figure: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    let owner = figure.getattr("_owner")?.call_method0("copy")?;
    Ok(figure
        .get_type()
        .call_method1("_from_owner", (owner,))?
        .unbind())
}

// Keep a detached editable owner only for configured figures. Frozen outputs
// have no mutable Python source; only their projection callbacks can survive.
#[derive(Default)]
pub(super) struct Slot {
    pub(super) figure: Option<Py<PyAny>>,
    pub(super) roots: CallbackRoots,
}

impl Slot {
    fn duplicate(&self, py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            figure: self.figure.as_ref().map(|f| f.clone_ref(py)),
            roots: callbacks::clone_live_roots(py, &self.roots)?,
        })
    }

    pub(super) fn visit(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.figure)?;
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    // A live callback may belong to an axis, layer or other editable slot.
    // Keep its detached owner when a page might later become a configured frame.
    pub(super) fn capture(
        value: &Bound<'_, PyAny>,
        editable: bool,
    ) -> PyResult<(PageSnapshot, Self)> {
        if let Ok(snapshot) = value.cast::<PyPageSnapshot>() {
            let guard = snapshot.try_borrow()?;
            return Ok((
                guard.native.snapshot_page().map_err(crate::native_error)?,
                guard.slot.duplicate(value.py())?,
            ));
        }
        let (snapshot, roots) = capture(value)?;
        let figure = if (!editable && roots.is_empty())
            || value.is_instance_of::<PyOutput>()
            || value.is_instance_of::<PyComposite>()
        {
            None
        } else {
            Some(copy_figure(value)?)
        };
        Ok((snapshot, Self { figure, roots }))
    }
}

/// A captured declaration or frozen page independent of the book.
#[pyclass(name = "PageSnapshot", module = "lichtung_plot.output")]
pub(super) struct PyPageSnapshot {
    native: PageSnapshot,
    slot: Slot,
}

#[pymethods]
impl PyPageSnapshot {
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }

    /// Prepare only this page, or return its existing frozen scene.
    #[pyo3(signature=(*,cancel=None))]
    fn render(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        let py = slf.py();
        let (page, roots) = {
            let guard = slf.try_borrow()?;
            (
                guard.native.clone(),
                callbacks::clone_live_roots(py, &guard.slot.roots)?,
            )
        };
        let pins = callbacks::clone_roots(py, &roots)?;
        let output = callbacks::with_operation(
            py,
            pins,
            Some((
                slf.as_ptr() as usize,
                lichtung_plot::errors::ErrorContext::new(),
            )),
            operation::options(cancel),
            move |op| page.render_with_operation(op),
        )?;
        let roots = callbacks::retain_frozen_projection_roots(py, roots, &output)?;
        Ok(PyOutput::with_roots(output, roots))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal takes an owned PyVisit"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.slot.visit(&visit)
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = slf
            .try_borrow_mut()
            .ok()
            .map(|mut s| std::mem::take(&mut s.slot));
        drop(dropped);
    }
}

fn capture(value: &Bound<'_, PyAny>) -> PyResult<(PageSnapshot, CallbackRoots)> {
    let py = value.py();
    if let Ok(output) = value.cast::<PyOutput>() {
        let guard = output.try_borrow()?;
        return Ok((
            guard.native.snapshot_page().map_err(crate::native_error)?,
            callbacks::clone_live_roots(py, &guard.roots)?,
        ));
    }
    if let Ok(composite) = value.cast::<PyComposite>() {
        let guard = composite.try_borrow()?;
        return Ok((
            guard.native.snapshot_page().map_err(crate::native_error)?,
            callbacks::clone_live_roots(py, &guard.roots)?,
        ));
    }
    let owners = py.import("lichtung_plot._owners")?;
    if value.is_instance(&owners.getattr("Faceted")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyFacetedOwner>()?;
        let (native, roots) = owner.try_borrow()?.snapshot(py)?;
        return Ok((native.snapshot_page().map_err(crate::native_error)?, roots));
    }
    if value.is_instance(&owners.getattr("Plot")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (native, roots) = owner.try_borrow()?.snapshot(py)?;
        let page =
            all_families!(call_configs,native.as_ref(),config=>config.native.snapshot_page())
                .map_err(crate::native_error)?;
        return Ok((page, roots));
    }
    if value.is_instance(&owners.getattr("Canvas")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyCanvasOwner>()?;
        let (native, roots) = owner.try_borrow()?.snapshot(py)?;
        return Ok((native.snapshot_page().map_err(crate::native_error)?, roots));
    }
    Err(PyTypeError::new_err(
        "expected a Plot, Canvas, Faceted, Output, Composite or PageSnapshot",
    ))
}

#[pyclass(frozen, name = "PdfBookmark", module = "lichtung_plot.output")]
pub(super) struct PyPdfBookmark(PdfBookmark);

#[pymethods]
impl PyPdfBookmark {
    #[getter]
    fn page(&self) -> usize {
        self.0.page()
    }

    #[getter]
    fn title(&self) -> PyText {
        PyText {
            native: self.0.title().clone(),
        }
    }

    #[getter]
    fn logical_title(&self) -> &str {
        self.0.logical_title()
    }
}

pub(super) fn bookmark_tuple(py: Python<'_>, marks: &[PdfBookmark]) -> PyResult<Py<PyTuple>> {
    Ok(PyTuple::new(py, marks.iter().cloned().map(PyPdfBookmark))?.unbind())
}

#[pyclass(name = "Pages", module = "lichtung_plot.output", weakref)]
pub(crate) struct PyPages {
    native: Arc<Pages>,
    slots: Vec<Slot>,
}

impl PyPages {
    pub(crate) fn from_recipe(native: Pages, roots: Vec<CallbackRoots>) -> Self {
        Self {
            native: Arc::new(native),
            slots: roots
                .into_iter()
                .map(|roots| Slot {
                    figure: None,
                    roots,
                })
                .collect(),
        }
    }

    fn run<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        action: impl FnOnce(&Pages, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let py = slf.py();
        let (pages, pins) = {
            let guard = slf.try_borrow()?;
            let mut pins = Vec::new();
            for slot in &guard.slots {
                pins.extend(callbacks::clone_live_roots(py, &slot.roots)?);
            }
            (Arc::clone(&guard.native), pins)
        };
        let context = lichtung_plot::errors::ErrorContext::new();
        callbacks::with_operation(
            py,
            pins,
            Some((slf.as_ptr() as usize, context)),
            options,
            move |op| action(&pages, op),
        )
    }

    fn deliver<T: Send>(
        slf: &Bound<'_, Self>,
        factory: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, PyDict>>,
        action: impl FnOnce(&Pages, Publication<'_>, &OperationOptions) -> lichtung_plot::Result<T>
            + Send,
    ) -> PyResult<T> {
        let kwargs = Kwargs(kwargs);
        let options = kwargs.operation()?;
        if let Ok(name) = factory.cast::<PyString>() {
            let name = name.to_str()?;
            if name == "zip" {
                let archive = super::delivery::zip(kwargs.0)?;
                return Self::run(slf, options, move |pages, op| {
                    action(pages, archive.into(), op)
                });
            }
            let format = kwargs.format(name)?;
            Self::run(slf, options, move |pages, op| {
                action(pages, format.into(), op)
            })
        } else {
            let mut device = kwargs.device(factory)?;
            Self::run(slf, options, move |pages, op| {
                action(pages, (&mut device).into(), op)
            })
        }
    }
}

#[pymethods]
impl PyPages {
    #[new]
    fn new(figures: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut slots = Vec::new();
        let mut pages = Vec::new();
        for figure in figures.try_iter()? {
            let (page, slot) = Slot::capture(&figure?, false)?;
            pages.push(page);
            slots.push(slot);
        }
        Ok(Self {
            native: Arc::new(Pages::from_figures(pages).map_err(crate::native_error)?),
            slots,
        })
    }

    /// Return the snapshot at the given zero-based position or exact page name.
    fn page(&self, selector: &Bound<'_, PyAny>) -> PyResult<PyPageSnapshot> {
        let index = self
            .native
            .page_index(page_selector(selector)?)
            .map_err(crate::native_error)?;
        let group = self
            .slots
            .get(index)
            .ok_or_else(|| crate::data_error("page callbacks have been cleared"))?;
        let slot = group.duplicate(selector.py())?;
        Ok(PyPageSnapshot {
            native: self.native.snapshots()[index].clone(),
            slot,
        })
    }

    /// Replace one occurrence, keeping its name and bookmark destinations.
    fn replace<'py>(
        slf: &Bound<'py, Self>,
        selector: &Bound<'_, PyAny>,
        figure: &Bound<'_, PyAny>,
    ) -> PyResult<Bound<'py, Self>> {
        let selector = page_selector(selector)?;
        let (page, pins) = Slot::capture(figure, false)?;
        let mut guard = slf.try_borrow_mut()?;
        let index = guard
            .native
            .page_index(selector)
            .map_err(crate::native_error)?;
        let updated = guard
            .native
            .as_ref()
            .clone()
            .replace(index, page)
            .map_err(crate::native_error)?;
        let slot = guard
            .slots
            .get_mut(index)
            .ok_or_else(|| crate::data_error("page callbacks have been cleared"))?;
        let old = std::mem::replace(slot, pins);
        guard.native = Arc::new(updated);
        drop(guard);
        drop(old);
        Ok(slf.clone())
    }

    fn bookmark<'py>(
        slf: &Bound<'py, Self>,
        page: &Bound<'_, PyAny>,
        title: &Bound<'_, PyAny>,
    ) -> PyResult<Bound<'py, Self>> {
        let page = crate::input::numeric_argument(page)?;
        let title = text_value(title)?;
        let mut guard = slf.try_borrow_mut()?;
        let updated = guard
            .native
            .as_ref()
            .clone()
            .bookmark(page, title)
            .map_err(crate::native_error)?;
        guard.native = Arc::new(updated);
        Ok(slf.clone())
    }

    /// Capture this ordered book without laying out its figures.
    #[pyo3(signature=(*,cancel=None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let recipe = Self::run(
            slf,
            operation::options(cancel),
            Pages::get_recipe_with_operation,
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), recipe)
    }
    /// Write the captured declaration and return the same recipe.
    #[pyo3(signature=(path,*,cancel=None))]
    fn recipe(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let recipe = Self::run(slf, operation::options(cancel), move |pages, op| {
            pages.recipe_with_operation(path, op)
        })?;
        crate::recipe::PyRecipe::extracted(slf.py(), recipe)
    }
    fn bookmarks(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        bookmark_tuple(py, self.native.bookmarks())
    }

    fn clear_bookmarks<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, Self>> {
        let mut guard = slf.try_borrow_mut()?;
        guard.native = Arc::new(guard.native.as_ref().clone().clear_bookmarks());
        Ok(slf.clone())
    }

    /// Install one ZIP with an ordered manifest and one image per page.
    #[pyo3(signature=(path, *, format="png", cancel=None, **image_options))]
    fn archive(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        format: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
        image_options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let archive = super::delivery::archive(format, image_options)?;
        Self::run(slf, operation::options(cancel), move |pages, op| {
            pages.save_with_operation(path, archive, op)
        })
    }

    /// Preflight all paths, then atomically install each occurrence in order.
    #[pyo3(signature=(paths, format, **options))]
    fn write_sequence(
        slf: &Bound<'_, Self>,
        paths: &Bound<'_, PyAny>,
        format: &str,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let operation = Kwargs(options).operation()?;
        let count = slf.try_borrow()?.native.snapshots().len();
        let (targets, format) = super::delivery::sequence(paths, count, format, options)?;
        Self::run(slf, operation, move |pages, op| {
            pages.write_sequence_with_operation(targets, format, op)
        })
    }

    #[pyo3(signature=(path,**kwargs))]
    fn ps(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, PyString::new(slf.py(), "ps").as_any(), kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn avif(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, PyString::new(slf.py(), "avif").as_any(), kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn pdf(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, PyString::new(slf.py(), "pdf").as_any(), kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn tiff(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, PyString::new(slf.py(), "tiff").as_any(), kwargs)
    }

    #[pyo3(signature=(format,**kwargs))]
    fn encode<'py>(
        slf: &Bound<'py, Self>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = Self::deliver(slf, format, kwargs, |pages, d, op| {
            pages.encode_with_operation(d, op)
        })?;
        owned_bytes(slf.py(), &bytes)
    }

    #[pyo3(signature=(path,format,**kwargs))]
    fn save_with(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::deliver(slf, format, kwargs, move |pages, d, op| {
            pages.save_with_operation(path, d, op)
        })
    }

    #[pyo3(signature=(writer,format,**kwargs))]
    fn write_to(
        slf: &Bound<'_, Self>,
        writer: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let mut stream = PyWriter::new(writer)?;
        Self::deliver(slf, format, kwargs, move |pages, d, op| {
            pages.write_to_with_operation(&mut stream, d, op)
        })
    }

    #[pyo3(signature=(device,*,cancel=None))]
    fn draw_to(
        slf: &Bound<'_, Self>,
        device: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let mut device = Device::new(device)?;
        Self::run(slf, operation::options(cancel), move |pages, op| {
            pages.draw_to_with_operation(&mut device, op)
        })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for slot in &self.slots {
            slot.visit(&visit)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = slf
            .try_borrow_mut()
            .ok()
            .map(|mut inner| std::mem::take(&mut inner.slots));
        drop(dropped);
    }
}
