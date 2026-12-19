//! Own each page's native declaration and pin its Python callbacks independently.
use std::sync::Arc;

use lichtung_plot::{
    operation::OperationOptions,
    output::{PageSnapshot, PageSource, Pages},
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyBytes, PyTraverseError, PyVisit};

use super::{
    device::Device, NativePlot, PyCanvasOwner, PyComposite, PyFacetedOwner, PyOutput, PyPlotOwner,
    PyWriter,
};
use crate::{
    callbacks::{self, CallbackRoots},
    operation::{self, PyCancelToken},
    output::pixels::owned_bytes,
};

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
        "expected a Plot, Canvas, Faceted, Output or Composite page",
    ))
}

#[pyclass(name = "Pages", module = "lichtung_plot.output", weakref)]
pub(super) struct PyPages {
    native: Arc<Pages>,
    roots: CallbackRoots,
}

impl PyPages {
    fn run<T: Send>(
        slf: &Bound<'_, Self>,
        factory: &Bound<'_, PyAny>,
        options: OperationOptions,
        action: impl FnOnce(&Pages, &mut Device, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let py = slf.py();
        let (pages, pins) = {
            let guard = slf.try_borrow()?;
            (
                Arc::clone(&guard.native),
                callbacks::clone_live_roots(py, &guard.roots)?,
            )
        };
        let mut device = Device::new(factory)?;
        let context = lichtung_plot::errors::ErrorContext::new();
        callbacks::with_operation(
            py,
            pins,
            Some((slf.as_ptr() as usize, context)),
            options,
            move |op| action(&pages, &mut device, op),
        )
    }
}

#[pymethods]
impl PyPages {
    #[new]
    fn new(figures: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut roots = Vec::new();
        let mut pages = Vec::new();
        for figure in figures.try_iter()? {
            let (page, pins) = capture(&figure?)?;
            pages.push(page);
            roots.extend(pins);
        }
        Ok(Self {
            native: Arc::new(Pages::from_figures(pages).map_err(crate::native_error)?),
            roots,
        })
    }

    #[pyo3(signature=(format,*,cancel=None))]
    fn encode<'py>(
        slf: &Bound<'py, Self>,
        format: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = Self::run(slf, format, operation::options(cancel), |pages, d, op| {
            pages.encode_with_operation(d, op)
        })?;
        owned_bytes(slf.py(), &bytes)
    }

    #[pyo3(signature=(path,format,*,cancel=None))]
    fn save_with(
        slf: &Bound<'_, Self>,
        path: std::path::PathBuf,
        format: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        Self::run(
            slf,
            format,
            operation::options(cancel),
            move |pages, d, op| pages.save_with_operation(path, d, op),
        )
    }

    #[pyo3(signature=(writer,format,*,cancel=None))]
    fn write_to(
        slf: &Bound<'_, Self>,
        writer: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let mut stream = PyWriter::new(writer)?;
        Self::run(
            slf,
            format,
            operation::options(cancel),
            move |pages, d, op| pages.write_to_with_operation(&mut stream, d, op),
        )
    }

    #[pyo3(signature=(device,*,cancel=None))]
    fn draw_to(
        slf: &Bound<'_, Self>,
        device: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        Self::run(slf, device, operation::options(cancel), |pages, d, op| {
            pages.draw_to_with_operation(d, op)
        })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = slf
            .try_borrow_mut()
            .ok()
            .map(|mut inner| std::mem::take(&mut inner.roots));
        drop(dropped);
    }
}
