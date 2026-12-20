//! Finite sequences capture each declaration and its callback owners together.
use super::{
    duration::duration,
    frame_format,
    pages::{copy_figure, page_selector, Slot},
    Kwargs, PyOutput, PyWriter,
};
use crate::{
    callbacks::{self, CallbackRoots},
    operation::{self, PyCancelToken},
    output::pixels::owned_bytes,
};
use lichtung_plot::{
    animation::{FrameDomains, FrameDuration, FrameItem, FrameLayout, Frames, TimedOutput},
    operation::OperationOptions,
    output::{FrameFormat, PageSnapshot},
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBytes, PyDict, PyTuple},
    PyTraverseError, PyVisit,
};
use std::{path::PathBuf, sync::Arc};

/// A frozen frame, including the exact duration of this occurrence.
#[pyclass(name = "TimedOutput", module = "lichtung_plot.animation")]
pub(super) struct PyTimedOutput {
    name: Option<String>,
    output: Option<Py<PyOutput>>,
    time: FrameDuration,
}
#[pymethods]
impl PyTimedOutput {
    #[new]
    fn new(output: Py<PyOutput>, duration: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            name: None,
            output: Some(output),
            time: super::duration::duration(duration)?,
        })
    }
    #[getter]
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    #[getter]
    fn output(&self, py: Python<'_>) -> PyResult<Py<PyOutput>> {
        self.output
            .as_ref()
            .map(|o| o.clone_ref(py))
            .ok_or_else(cleared)
    }
    #[getter]
    fn duration_ns(&self) -> PyResult<u128> {
        self.time.as_nanos().map_err(crate::native_error)
    }
    #[getter]
    fn duration_fraction(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::duration::fraction(py, self.time)
    }
    #[getter]
    fn duration(&self) -> f64 {
        self.time.as_secs_f64()
    }
    #[expect(clippy::needless_pass_by_value, reason = "owned PyO3 visit")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.output)
    }
    fn __clear__(&mut self) {
        self.output = None;
    }
}

/// One editable configuration. The figure getter returns a fresh copy.
#[pyclass(name = "ConfiguredFrame", module = "lichtung_plot.animation")]
pub(super) struct PyConfiguredFrame {
    name: Option<String>,
    figure: Option<Py<PyAny>>,
    time: FrameDuration,
}
#[pymethods]
impl PyConfiguredFrame {
    #[getter]
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    #[getter]
    fn figure(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        copy_figure(self.figure.as_ref().ok_or_else(cleared)?.bind(py))
    }
    #[getter]
    fn duration_ns(&self) -> PyResult<u128> {
        self.time.as_nanos().map_err(crate::native_error)
    }
    #[getter]
    fn duration_fraction(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::duration::fraction(py, self.time)
    }
    #[getter]
    fn duration(&self) -> f64 {
        self.time.as_secs_f64()
    }
    #[expect(clippy::needless_pass_by_value, reason = "owned PyO3 visit")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.figure)
    }
    fn __clear__(&mut self) {
        self.figure = None;
    }
}

fn cleared() -> PyErr {
    crate::data_error("frame callbacks have been cleared")
}

impl Slot {
    fn restore(py: Python<'_>, item: &FrameItem, roots: CallbackRoots) -> PyResult<Self> {
        let figure = match item {
            FrameItem::Output(_) => None,
            FrameItem::Configured(frame) => {
                let retained = crate::recipe::RetainedRoots::for_occurrence(
                    py,
                    callbacks::clone_live_roots(py, &roots)?,
                )?;
                Some(crate::recipe::restore_figure(py, frame.figure(), retained)?)
            }
        };
        Ok(Self { figure, roots })
    }
}

fn source(
    value: &Bound<'_, PyAny>,
    seconds: Option<&Bound<'_, PyAny>>,
    previous: Option<FrameDuration>,
) -> PyResult<(PageSnapshot, FrameDuration, Slot)> {
    let py = value.py();
    let already_timed =
        value.is_instance_of::<PyTimedOutput>() || value.is_instance_of::<PyConfiguredFrame>();
    if already_timed && seconds.is_some() {
        return Err(PyTypeError::new_err("a timed frame already has a duration"));
    }
    let (figure, time) = if let Ok(timed) = value.cast::<PyTimedOutput>() {
        let frame = timed.try_borrow()?;
        (frame.output(py)?.into_any(), frame.time)
    } else if let Ok(timed) = value.cast::<PyConfiguredFrame>() {
        let frame = timed.try_borrow()?;
        (
            frame.figure.as_ref().ok_or_else(cleared)?.clone_ref(py),
            frame.time,
        )
    } else {
        let time = seconds
            .map(duration)
            .transpose()?
            .or(previous)
            .ok_or_else(|| PyTypeError::new_err("a figure requires a duration"))?;
        (value.clone().unbind(), time)
    };
    let (snapshot, mut slot) = Slot::capture(figure.bind(py), true)?;
    if figure
        .bind(py)
        .is_instance_of::<super::pages::PyPageSnapshot>()
        && slot.figure.is_none()
    {
        let item = FrameItem::from_figure(&snapshot, time).map_err(crate::native_error)?;
        slot = Slot::restore(py, &item, slot.roots)?;
    }
    Ok((snapshot, time, slot))
}

fn item(value: &Bound<'_, PyAny>) -> PyResult<(PageSnapshot, FrameDuration, Slot)> {
    if let Ok(pair) = value.cast::<PyTuple>() {
        let (figure, seconds) = pair.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
        return source(&figure, Some(&seconds), None);
    }
    source(value, None, None)
}

fn frozen(
    py: Python<'_>,
    frame: &TimedOutput,
    roots: CallbackRoots,
    name: Option<String>,
) -> PyResult<PyTimedOutput> {
    let output = frame.output();
    let roots = callbacks::retain_frozen_projection_roots(py, roots, output)?;
    Ok(PyTimedOutput {
        time: frame.duration(),
        name,
        output: Some(Py::new(py, PyOutput::with_roots(output.clone(), roots))?),
    })
}

/// An ordered finite sequence. Each duration belongs to its occurrence.
#[pyclass(name = "Frames", module = "lichtung_plot.animation", weakref)]
pub(crate) struct PyFrames {
    native: Arc<Frames>,
    slots: Vec<Slot>,
}

impl PyFrames {
    pub(crate) fn from_recipe(
        py: Python<'_>,
        native: Frames,
        roots: Vec<CallbackRoots>,
    ) -> PyResult<Self> {
        let slots = roots
            .into_iter()
            .enumerate()
            .map(|(i, roots)| {
                Slot::restore(py, native.frame(i).map_err(crate::native_error)?, roots)
            })
            .collect::<PyResult<_>>()?;
        Ok(Self {
            native: Arc::new(native),
            slots,
        })
    }
    fn run<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        action: impl FnOnce(&Frames, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let py = slf.py();
        let (frames, pins) = {
            let guard = slf.try_borrow()?;
            if guard.slots.len() != guard.native.len() {
                return Err(cleared());
            }
            let mut pins = Vec::new();
            for slot in &guard.slots {
                pins.extend(callbacks::clone_live_roots(py, &slot.roots)?);
            }
            (Arc::clone(&guard.native), pins)
        };
        callbacks::with_operation(
            py,
            pins,
            Some((
                slf.as_ptr() as usize,
                lichtung_plot::errors::ErrorContext::new(),
            )),
            options,
            move |op| action(&frames, op),
        )
    }
    fn deliver<T: Send>(
        slf: &Bound<'_, Self>,
        format: &str,
        kwargs: Option<&Bound<'_, PyDict>>,
        action: impl FnOnce(&Frames, FrameFormat, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let options = Kwargs(kwargs).operation()?;
        let device = frame_format(slf.py(), format, kwargs)?;
        Self::run(slf, options, move |frames, op| action(frames, device, op))
    }
}

#[pymethods]
impl PyFrames {
    #[new]
    #[pyo3(signature=(frames,/))]
    fn new(frames: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut sources = Vec::new();
        let mut slots = Vec::new();
        for value in frames.try_iter()? {
            let (snapshot, dt, slot) = item(&value?)?;
            sources.push((snapshot, dt));
            slots.push(slot);
        }
        Ok(Self {
            native: Arc::new(Frames::from_figures(sources).map_err(crate::native_error)?),
            slots,
        })
    }
    fn __len__(&self) -> usize {
        self.native.len()
    }
    fn frame(&self, selector: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let py = selector.py();
        let index = self
            .native
            .frame_index(page_selector(selector)?)
            .map_err(crate::native_error)?;
        let frame = self.native.frame(index).map_err(crate::native_error)?;
        let slot = self.slots.get(index).ok_or_else(cleared)?;
        let name = self
            .native
            .frame_name(index)
            .map_err(crate::native_error)?
            .map(str::to_owned);
        if let Some(figure) = &slot.figure {
            Ok(Py::new(
                py,
                PyConfiguredFrame {
                    name,
                    figure: Some(figure.clone_ref(py)),
                    time: frame.duration(),
                },
            )?
            .into_any())
        } else {
            let roots = callbacks::clone_live_roots(py, &slot.roots)?;
            Ok(Py::new(
                py,
                frozen(
                    py,
                    match frame {
                        FrameItem::Output(frame) => frame,
                        FrameItem::Configured(_) => return Err(cleared()),
                    },
                    roots,
                    name,
                )?,
            )?
            .into_any())
        }
    }
    #[pyo3(signature=(figure,duration=None,*,name=None))]
    fn push<'py>(
        slf: &Bound<'py, Self>,
        figure: &Bound<'_, PyAny>,
        duration: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Bound<'py, Self>> {
        let (snapshot, time, slot) = source(figure, duration, None)?;
        let mut guard = slf.try_borrow_mut()?;
        if guard.slots.len() != guard.native.len() {
            return Err(cleared());
        }
        let native = Arc::make_mut(&mut guard.native);
        if let Some(name) = name {
            native.push_named(name, snapshot, time)
        } else {
            native.push(snapshot, time)
        }
        .map_err(crate::native_error)?;
        guard.slots.push(slot);
        Ok(slf.clone())
    }
    #[pyo3(signature=(selector,figure,*,duration=None))]
    fn replace<'py>(
        slf: &Bound<'py, Self>,
        selector: &Bound<'_, PyAny>,
        figure: &Bound<'_, PyAny>,
        duration: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, Self>> {
        let selector = page_selector(selector)?;
        let (index, native) = {
            let guard = slf.try_borrow()?;
            let index = guard
                .native
                .frame_index(selector)
                .map_err(crate::native_error)?;
            (index, Arc::clone(&guard.native))
        };
        let previous = native.frame(index).map_err(crate::native_error)?.duration();
        let (snapshot, time, slot) = source(figure, duration, Some(previous))?;
        let mut guard = slf.try_borrow_mut()?;
        if !Arc::ptr_eq(&native, &guard.native) {
            return Err(crate::data_error(
                "frames changed while capturing a replacement",
            ));
        }
        if guard.slots.len() != guard.native.len() {
            return Err(cleared());
        }
        let updated = guard
            .native
            .as_ref()
            .clone()
            .replace_frame(
                index,
                FrameItem::from_figure(snapshot, time).map_err(crate::native_error)?,
            )
            .map_err(crate::native_error)?;
        let old = std::mem::replace(&mut guard.slots[index], slot);
        guard.native = Arc::new(updated);
        drop(guard);
        drop(old);
        Ok(slf.clone())
    }
    fn domains<'py>(slf: &Bound<'py, Self>, policy: &str) -> PyResult<Bound<'py, Self>> {
        let policy = match policy {
            "shared" => FrameDomains::Shared,
            "per_frame" => FrameDomains::PerFrame,
            _ => return Err(crate::data_error("domains requires shared or per_frame")),
        };
        let mut guard = slf.try_borrow_mut()?;
        guard.native = Arc::new(guard.native.as_ref().clone().domains(policy));
        Ok(slf.clone())
    }
    fn layout<'py>(slf: &Bound<'py, Self>, policy: &str) -> PyResult<Bound<'py, Self>> {
        let policy = match policy {
            "fixed" => FrameLayout::Fixed,
            "per_frame" => FrameLayout::PerFrame,
            _ => return Err(crate::data_error("layout requires fixed or per_frame")),
        };
        let mut guard = slf.try_borrow_mut()?;
        guard.native = Arc::new(guard.native.as_ref().clone().layout(policy));
        Ok(slf.clone())
    }
    #[pyo3(signature=(*,cancel=None))]
    fn render(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Py<PyTuple>> {
        let py = slf.py();
        let roots = {
            let guard = slf.try_borrow()?;
            guard
                .slots
                .iter()
                .enumerate()
                .map(|(i, slot)| {
                    Ok((
                        callbacks::clone_live_roots(py, &slot.roots)?,
                        guard
                            .native
                            .frame_name(i)
                            .map_err(crate::native_error)?
                            .map(str::to_owned),
                    ))
                })
                .collect::<PyResult<Vec<_>>>()?
        };
        let frames = Self::run(
            slf,
            operation::options(cancel),
            Frames::render_with_operation,
        )?;
        let items = frames
            .iter()
            .zip(roots)
            .map(|(frame, (pins, name))| frozen(py, frame, pins, name))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(PyTuple::new(py, items)?.unbind())
    }
    #[pyo3(signature=(format,**kwargs))]
    fn encode<'py>(
        slf: &Bound<'py, Self>,
        format: &str,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = Self::deliver(slf, format, kwargs, |frames, fmt, op| {
            frames.encode_with_operation(fmt, op)
        })?;
        owned_bytes(slf.py(), &bytes)
    }
    #[pyo3(signature=(path,format,**kwargs))]
    fn save_with(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        format: &str,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::deliver(slf, format, kwargs, move |frames, fmt, op| {
            frames.save_with_operation(path, fmt, op)
        })
    }
    #[pyo3(signature=(writer,format,**kwargs))]
    fn write_to(
        slf: &Bound<'_, Self>,
        writer: &Bound<'_, PyAny>,
        format: &str,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let mut stream = PyWriter::new(writer)?;
        Self::deliver(slf, format, kwargs, move |frames, fmt, op| {
            frames.write_to_with_operation(&mut stream, fmt, op)
        })
    }
    /// Capture this sequence without laying out its figures.
    #[pyo3(signature=(*,cancel=None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let recipe = Self::run(
            slf,
            operation::options(cancel),
            Frames::get_recipe_with_operation,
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
    /// Install one ZIP with an ordered manifest and one image per frame.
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
        let count = slf.try_borrow()?.native.len();
        let (targets, format) = super::delivery::sequence(paths, count, format, options)?;
        Self::run(slf, operation, move |pages, op| {
            pages.write_sequence_with_operation(targets, format, op)
        })
    }

    #[pyo3(signature=(path,**kwargs))]
    fn apng(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "apng", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn gif(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "gif", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn webp(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "webp", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn avif(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "avif", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn mp4(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "mp4", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn webm(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "webm", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn mkv(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "mkv", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn mov(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "mov", kwargs)
    }

    #[pyo3(signature=(path,**kwargs))]
    fn html(
        slf: &Bound<'_, Self>,
        path: PathBuf,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        Self::save_with(slf, path, "html", kwargs)
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned PyO3 visit")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for slot in &self.slots {
            slot.visit(&visit)?;
        }
        Ok(())
    }
    fn __clear__(slf: &Bound<'_, Self>) {
        let old = slf
            .try_borrow_mut()
            .ok()
            .map(|mut inner| std::mem::take(&mut inner.slots));
        drop(old);
    }
}
