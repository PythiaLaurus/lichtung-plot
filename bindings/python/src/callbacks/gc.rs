//! One GC object owns each cell's one physical callable reference.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use lichtung_plot as core;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyWeakrefMethods, PyWeakrefReference};
use pyo3::{PyTraverseError, PyVisit};

use super::interpreter::{self, InterpreterId};
use super::CallbackRoots;

// Native handles identify callback allocations across copies and remounts.
// Their closures capture weak cells only, so these keys do not pin Python.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum ElementCallback {
    Stat(core::stats::Stat),
    Mapping(core::elements::MappingFunction),
    Summary(core::stats::SummaryFunction),
    Bandwidth(core::stats::BandwidthFunction),
    BinWidth(core::stats::HistogramWidthFunction),
    BinEdges(core::stats::HistogramEdgesFunction),
    Kernel(KernelId, usize),
    Interval(core::stats::IntervalFunction),
    Build(core::elements::CustomElementCallback),
    Forward(core::scales::CustomNormalization),
    Inverse(core::scales::CustomNormalization),
    ScalarFunction(core::stats::ScalarFunctionHandle),
    ParametricFunction(core::stats::ParametricFunctionHandle),
}

// Kernel configurations contain floating-point data. Identify the allocation
// shared by every snapshot of one Python declaration, including its CDF.
#[derive(Clone)]
pub(super) struct KernelId(pub(super) Arc<core::stats::KernelFunction>);

impl PartialEq for KernelId {
    fn eq(&self, rhs: &Self) -> bool {
        Arc::ptr_eq(&self.0, &rhs.0)
    }
}
impl Eq for KernelId {}
impl std::hash::Hash for KernelId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}

enum Origin {
    NumericFormat,
    Projection(core::coordinates::ProjectionTransformId),
    Element(ElementCallback),
    // A layout or panel draw can recover this exact GC holder from its weak
    // cell, even after the declaration was cloned into another mount.
    Recoverable(Py<PyWeakrefReference>),
}

pub(super) struct CallbackCell {
    origin: OnceLock<Origin>,
    interpreter: InterpreterId,
    callable: Mutex<Option<Py<PyAny>>>,
}

impl CallbackCell {
    fn lock(&self) -> MutexGuard<'_, Option<Py<PyAny>>> {
        // Poisoning never conceals an edge from GC. All locked operations below
        // are reference inspection/movement; none calls Python.
        self.callable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) const fn interpreter(&self) -> InterpreterId {
        self.interpreter
    }

    pub(super) fn callable(&self, py: Python<'_>) -> core::Result<Py<PyAny>> {
        self.lock()
            .as_ref()
            .map(|callable| callable.clone_ref(py))
            .ok_or_else(|| core::Error::Render("Python callback has been cleared".into()))
    }
}

/// There is exactly one Python holder per cell. Copies clone this Python handle;
/// they must not create another holder around a cloned Arc of the same cell.
#[pyclass(name = "_CallbackHolder", module = "lichtung_plot._native", weakref)]
pub(crate) struct CallbackHolder {
    cell: Arc<CallbackCell>,
}

impl CallbackHolder {
    pub(crate) fn callable(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.ensure_live(py)?;
        self.cell.callable(py).map_err(crate::native_error)
    }
    pub(super) fn is_numeric_format(&self) -> bool {
        matches!(self.cell.origin.get(), Some(Origin::NumericFormat))
    }

    pub(super) fn set_projection_identity(
        &self,
        identity: &core::coordinates::ProjectionTransformId,
    ) {
        let _ = self.cell.origin.set(Origin::Projection(identity.clone()));
    }

    pub(super) fn projection_identity(&self) -> Option<core::coordinates::ProjectionTransformId> {
        match self.cell.origin.get() {
            Some(Origin::Projection(id)) => Some(id.clone()),
            _ => None,
        }
    }

    pub(super) fn bind_element(&self, key: ElementCallback) {
        let _ = self.cell.origin.set(Origin::Element(key));
    }

    pub(super) fn element_callback(&self) -> Option<&ElementCallback> {
        match self.cell.origin.get() {
            Some(Origin::Element(key)) => Some(key),
            _ => None,
        }
    }

    pub(super) fn ensure_live(&self, py: Python<'_>) -> PyResult<()> {
        if interpreter::current(py)? != self.cell.interpreter {
            return Err(PyRuntimeError::new_err(
                "callback belongs to another Python interpreter",
            ));
        }
        if self.cell.lock().is_none() {
            return Err(PyRuntimeError::new_err(
                "callback has been cleared by garbage collection",
            ));
        }
        Ok(())
    }
}

#[pymethods]
impl CallbackHolder {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        // No attach, Python calls, clone_ref, try_lock, or recursive traversal.
        // Native closures hold Weak only, so this is the callable's sole visitor.
        if let Some(Origin::Recoverable(weak)) = self.cell.origin.get() {
            visit.call(weak)?;
        }
        visit.call(&*self.cell.lock())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let holder = slf.try_borrow()?;
            let mut callable = holder.cell.lock();
            let retired = callable.take();
            drop(callable);
            retired
        };
        // Both the PyO3 borrow and mutex guard are gone before DECREF can run a
        // callable finalizer and reenter this holder or a configuration owner.
        drop(retired);
        Ok(())
    }
}

fn object_holder(
    py: Python<'_>,
    object: &Bound<'_, PyAny>,
) -> PyResult<(Weak<CallbackCell>, Py<CallbackHolder>)> {
    let cell = Arc::new(CallbackCell {
        origin: OnceLock::new(),
        interpreter: interpreter::current(py)?,
        callable: Mutex::new(Some(object.clone().unbind())),
    });
    let target = Arc::downgrade(&cell);
    let holder = Py::new(py, CallbackHolder { cell })?;
    Ok((target, holder))
}

pub(super) fn recoverable_holder(
    py: Python<'_>,
    object: &Bound<'_, PyAny>,
) -> PyResult<(Weak<CallbackCell>, Py<CallbackHolder>)> {
    let (target, holder) = object_holder(py, object)?;
    let weak = PyWeakrefReference::new(holder.bind(py))?;
    let _ = holder
        .try_borrow(py)?
        .cell
        .origin
        .set(Origin::Recoverable(weak.unbind()));
    Ok((target, holder))
}

pub(super) fn pin_holder(
    py: Python<'_>,
    target: &Weak<CallbackCell>,
) -> PyResult<Py<CallbackHolder>> {
    let cleared = || PyRuntimeError::new_err("callback has been cleared by garbage collection");
    let cell = target.upgrade().ok_or_else(cleared)?;
    if cell.interpreter != interpreter::current(py)? {
        return Err(PyRuntimeError::new_err(
            "callback belongs to another Python interpreter",
        ));
    }
    let Some(Origin::Recoverable(weak)) = cell.origin.get() else {
        return Err(cleared());
    };
    let holder = weak
        .bind(py)
        .upgrade_as::<CallbackHolder>()?
        .ok_or_else(cleared)?;
    holder.try_borrow()?.ensure_live(py)?;
    Ok(holder.unbind())
}

pub(super) fn numeric_holder(
    py: Python<'_>,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(Weak<CallbackCell>, CallbackRoots)> {
    let (target, roots) = holder(py, callable)?;
    let _ = roots[0]
        .try_borrow(py)?
        .cell
        .origin
        .set(Origin::NumericFormat);
    Ok((target, roots))
}

pub(super) fn holder(
    py: Python<'_>,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(Weak<CallbackCell>, CallbackRoots)> {
    if !callable.is_callable() {
        return Err(PyTypeError::new_err("callback must be callable"));
    }
    let mut roots = Vec::new();
    roots
        .try_reserve(1)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    let (target, holder) = object_holder(py, callable)?;
    roots.push(holder);
    Ok((target, roots))
}
