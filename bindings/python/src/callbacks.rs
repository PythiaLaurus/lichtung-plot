//! Python references live at GC-visible holders, never inside native closures.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use lichtung_plot as core;
use pyo3::conversion::FromPyObjectOwned;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString};

mod component;
mod context;
pub(crate) mod curve;
mod element;
mod gc;
mod interpreter;
mod operation;
mod panel;
pub(crate) use panel::{draw_batch, panel_function};
pub(crate) mod position;
pub(crate) mod sample;
mod scope;
pub(crate) use scope::{with_device_writer, ContextKey};

pub(crate) use component::attach_component_layout;
pub(crate) use context::PyNumericOperand;
pub(crate) use element::ElementCallbacks;
pub(crate) use gc::CallbackHolder;
pub(crate) use operation::with_operation;

use gc::CallbackCell;
use operation::{CallbackKind, CallbackSite};

/// Every element is a real Python strong reference belonging to this root set.
pub(crate) type CallbackRoots = Vec<Py<CallbackHolder>>;

/// Copy actual references, not a shared Rust container hiding their multiplicity.
pub(crate) fn clone_roots(py: Python<'_>, roots: &[Py<CallbackHolder>]) -> PyResult<CallbackRoots> {
    let mut copied = Vec::new();
    copied
        .try_reserve(roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    copied.extend(roots.iter().map(|root| root.clone_ref(py)));
    Ok(copied)
}

pub(crate) fn ensure_live(py: Python<'_>, roots: &[Py<CallbackHolder>]) -> PyResult<()> {
    for root in roots {
        root.try_borrow(py)?.ensure_live(py)?;
    }
    Ok(())
}

/// Clone one root set after confirming every holder in it is still live.
pub(crate) fn clone_live_roots(
    py: Python<'_>,
    roots: &[Py<CallbackHolder>],
) -> PyResult<CallbackRoots> {
    ensure_live(py, roots)?;
    clone_roots(py, roots)
}

/// Clone a per-group root table without changing liveness semantics.
pub(crate) fn clone_root_groups(
    py: Python<'_>,
    groups: &[CallbackRoots],
) -> PyResult<Vec<CallbackRoots>> {
    let mut copied = Vec::new();
    copied
        .try_reserve(groups.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for group in groups {
        copied.push(clone_roots(py, group)?);
    }
    Ok(copied)
}

/// Clone a per-group root table after confirming every group is still live.
pub(crate) fn snapshot_root_groups(
    py: Python<'_>,
    groups: &[CallbackRoots],
) -> PyResult<Vec<CallbackRoots>> {
    for group in groups {
        ensure_live(py, group)?;
    }
    clone_root_groups(py, groups)
}

/// Snapshot every source once, handing off owned natives and cloned roots separately.
pub(crate) fn snapshot_many<Source, T>(
    py: Python<'_>,
    sources: &[Source],
    mut snapshot: impl FnMut(&Source, Python<'_>) -> PyResult<(T, CallbackRoots)>,
) -> PyResult<(Vec<T>, CallbackRoots)> {
    let mut natives = Vec::new();
    natives
        .try_reserve(sources.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    let mut roots = Vec::new();
    for source in sources {
        let (native, incoming) = snapshot(source, py)?;
        roots
            .try_reserve(incoming.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        roots.extend(incoming);
        natives.push(native);
    }
    Ok((natives, roots))
}

/// Associate every root of one custom projection transform with its opaque identity.
pub(crate) fn bind_projection_identity(
    py: Python<'_>,
    roots: &[Py<CallbackHolder>],
    identity: Option<&core::coordinates::ProjectionTransformId>,
) -> PyResult<()> {
    if let Some(identity) = identity {
        for root in roots {
            root.try_borrow(py)?.set_projection_identity(identity);
        }
    }
    Ok(())
}

/// Retain only roots whose custom projection identity is referenced by the frozen output.
pub(crate) fn retain_frozen_projection_roots(
    py: Python<'_>,
    roots: CallbackRoots,
    output: &core::Output,
) -> PyResult<CallbackRoots> {
    if roots.is_empty() {
        return Ok(roots);
    }
    retain_projection_roots(py, roots, output.projection_transform_ids().cloned())
}

/// Collect the custom projection identities currently retained by callback roots.
pub(crate) fn projection_root_identities(
    py: Python<'_>,
    roots: &[Py<CallbackHolder>],
) -> PyResult<std::collections::HashSet<core::coordinates::ProjectionTransformId>> {
    let mut identities = std::collections::HashSet::new();
    identities
        .try_reserve(roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for root in roots {
        let identity = root.try_borrow(py)?.projection_identity();
        if let Some(identity) = identity {
            identities.insert(identity);
        }
    }
    Ok(identities)
}

/// Retain only roots whose custom projection identity is in `wanted`.
pub(crate) fn retain_projection_roots(
    py: Python<'_>,
    roots: CallbackRoots,
    wanted: impl IntoIterator<Item = core::coordinates::ProjectionTransformId>,
) -> PyResult<CallbackRoots> {
    if roots.is_empty() {
        return Ok(roots);
    }
    let mut wanted_set = std::collections::HashSet::new();
    for identity in wanted {
        if wanted_set.contains(&identity) {
            continue;
        }
        if wanted_set.len() == wanted_set.capacity() {
            wanted_set
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        }
        wanted_set.insert(identity);
    }
    let mut kept = Vec::new();
    kept.try_reserve(roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for root in roots {
        let keep = {
            let holder = root.try_borrow(py)?;
            holder
                .projection_identity()
                .is_some_and(|identity| wanted_set.contains(&identity))
        };
        if keep {
            kept.push(root);
        }
    }
    Ok(kept)
}

struct ProjectionRootIndex {
    by_identity: HashMap<core::coordinates::ProjectionTransformId, Vec<usize>>,
}

impl ProjectionRootIndex {
    fn build(py: Python<'_>, roots: &[Py<CallbackHolder>]) -> PyResult<Self> {
        let mut by_identity: HashMap<core::coordinates::ProjectionTransformId, Vec<usize>> =
            HashMap::new();
        for (root_index, root) in roots.iter().enumerate() {
            let identity = {
                let holder = root.try_borrow(py)?;
                holder.projection_identity()
            };
            let Some(identity) = identity else {
                continue;
            };
            if let Some(indices) = by_identity.get_mut(&identity) {
                indices
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                indices.push(root_index);
            } else {
                if by_identity.len() == by_identity.capacity() {
                    by_identity
                        .try_reserve(1)
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                }
                let mut indices = Vec::new();
                indices
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                indices.push(root_index);
                by_identity.insert(identity, indices);
            }
        }
        Ok(Self { by_identity })
    }
}

/// Lazy sparse index from custom projection identities to output root indices.
///
/// The cache owns only identity keys and integer positions into the output's
/// existing callback roots; it adds no Python ownership and is not traversed by GC.
#[derive(Default)]
pub(crate) struct ProjectionRootCache {
    index: Mutex<Option<Arc<ProjectionRootIndex>>>,
}

impl ProjectionRootCache {
    fn index(
        &self,
        py: Python<'_>,
        roots: &[Py<CallbackHolder>],
    ) -> PyResult<Arc<ProjectionRootIndex>> {
        {
            let guard = self
                .index
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = guard.as_ref() {
                return Ok(Arc::clone(index));
            }
        }
        let built = Arc::new(ProjectionRootIndex::build(py, roots)?);
        let mut guard = self
            .index
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = guard.as_ref() {
            return Ok(Arc::clone(index));
        }
        *guard = Some(Arc::clone(&built));
        Ok(built)
    }

    pub(crate) fn retain<'a>(
        &self,
        py: Python<'_>,
        roots: &[Py<CallbackHolder>],
        wanted: impl IntoIterator<Item = &'a core::coordinates::ProjectionTransformId>,
    ) -> PyResult<CallbackRoots> {
        if roots.is_empty() {
            return Ok(Vec::new());
        }
        let mut wanted = wanted.into_iter();
        let Some(first) = wanted.next() else {
            return Ok(Vec::new());
        };
        let index = self.index(py, roots)?;
        let mut selected = Vec::new();
        for identity in std::iter::once(first).chain(wanted) {
            let Some(indices) = index.by_identity.get(identity) else {
                continue;
            };
            selected
                .try_reserve(indices.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            selected.extend_from_slice(indices);
        }
        selected.sort_unstable();
        selected.dedup();
        let mut kept = Vec::new();
        kept.try_reserve(selected.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for root_index in selected {
            let Some(root) = roots.get(root_index) else {
                return Err(PyRuntimeError::new_err(
                    "projection root index does not match retained output roots",
                ));
            };
            kept.push(root.clone_ref(py));
        }
        Ok(kept)
    }

    pub(crate) fn clear(&mut self) {
        let retired = self
            .index
            .get_mut()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        drop(retired);
    }
}

/// Callback result conversion must not suppress a sequence's Python length
/// exception or panic on an unchecked first-party capacity hint.
pub(crate) fn sequence<'py, T: FromPyObjectOwned<'py>>(
    value: &Bound<'py, PyAny>,
) -> PyResult<Vec<T>> {
    sequence_with_messages(
        value,
        "numeric callback sequences must not be str",
        "numeric callback values must be indexable sequences, not mappings or iterator-only inputs",
    )
}

/// Reuse the same fallible indexed protocol for immutable configuration inputs.
pub(crate) fn sequence_with_messages<'py, T: FromPyObjectOwned<'py>>(
    value: &Bound<'py, PyAny>,
    string_error: &'static str,
    sequence_error: &'static str,
) -> PyResult<Vec<T>> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(string_error));
    }
    if value.is_instance_of::<PyDict>() {
        return Err(PyTypeError::new_err(sequence_error));
    }
    // PySequence's positive cast requires ABC registration. Instead, exclude
    // registered mappings with a fallible check, then use the indexed protocol.
    // Special methods live on the type; hasattr must preserve metaclass errors.
    let mapping = PyModule::import(value.py(), "collections.abc")?.getattr("Mapping")?;
    if value.is_instance(&mapping)? || !value.get_type().hasattr("__getitem__")? {
        return Err(PyTypeError::new_err(sequence_error));
    }
    let length = value.len()?;
    let mut values = Vec::new();
    values
        .try_reserve(length)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in value.try_iter()? {
        let value = item?.extract::<T>().map_err(Into::into)?;
        values
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        values.push(value);
    }
    Ok(values)
}

fn invoke<T>(
    target: &Weak<CallbackCell>,
    kind: CallbackKind,
    site: CallbackSite,
    call: impl for<'py> FnOnce(Python<'py>, &Bound<'py, PyAny>) -> PyResult<T>,
) -> core::Result<T> {
    // No attachment, Python reference access, or weak upgrade substitutes for the
    // operation's actual strong holder pins.
    let frame = operation::current_frame()?;
    let callback_cell = target
        .upgrade()
        .ok_or_else(|| core::Error::Render("Python callback has been cleared".into()))?;
    frame.check_callback(callback_cell.interpreter())?;
    Python::attach(|py| {
        let interpreter = interpreter::current(py)
            .map_err(|_| core::Error::Render("cannot identify the callback interpreter".into()))?;
        if interpreter != frame.interpreter() {
            // Do not bind, clone, or destroy a foreign-interpreter Python object.
            return Err(core::Error::Render(
                "Python callback attachment changed the originating interpreter".into(),
            ));
        }
        let callable = callback_cell.callable(py)?;
        match call(py, callable.bind(py)) {
            Ok(value) => Ok(value),
            Err(error) => {
                frame.record_failure(kind, site, error);
                Err(core::Error::Render("Python callback failed".into()))
            }
        }
    })
}

/// Keep an escaped view inert after the callback returns, including on unwind.
pub(crate) struct ScopedView<T> {
    name: &'static str,
    token: operation::OperationToken,
    group: Weak<T>,
}

impl<T> ScopedView<T> {
    pub(crate) fn new(group: &Arc<T>, name: &'static str) -> PyResult<Self> {
        Ok(Self {
            name,
            token: operation::current_token().ok_or_else(|| {
                PyRuntimeError::new_err(format!("{name} requires an active operation"))
            })?,
            group: Arc::downgrade(group),
        })
    }

    pub(crate) fn live(&self, py: Python<'_>) -> PyResult<Arc<T>> {
        if self.token.thread != std::thread::current().id() {
            return Err(PyRuntimeError::new_err(format!(
                "{} belongs to another thread",
                self.name
            )));
        }
        let expired = || PyRuntimeError::new_err(format!("{} is no longer active", self.name));
        if self.token.interpreter != interpreter::current(py)? || !operation::is_active(&self.token)
        {
            return Err(expired());
        }
        self.group.upgrade().ok_or_else(expired)
    }
}

pub(crate) fn mapping_function(
    inputs: Vec<core::elements::MappingExpression>,
    target: core::elements::MappingTarget,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::elements::MappingExpression, CallbackRoots)> {
    let (holder, roots) = gc::holder(callable.py(), callable)?;
    let holder = std::panic::AssertUnwindSafe(holder);
    let native = core::elements::MappingExpression::function(inputs, target, move |values| {
        invoke(
            &holder,
            CallbackKind::Mapping,
            CallbackSite::mapping(target),
            |py, callback| {
                use crate::values::elements::mapping;
                let args = values
                    .iter()
                    .map(|v| mapping::to_py(py, v))
                    .collect::<PyResult<Vec<_>>>()?;
                let result = callback.call1((pyo3::types::PyTuple::new(py, args)?,))?;
                mapping::returned(&result)
            },
        )
    })
    .map_err(crate::native_error)?;
    let (_, _, function) = native.get_function().expect("function node");
    roots[0]
        .try_borrow(callable.py())?
        .bind_element(gc::ElementCallback::Mapping(function.clone()));
    Ok((native, roots))
}

pub(crate) fn stat_function(
    fields: impl IntoIterator<Item = core::stats::StatField>,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::stats::Stat, CallbackRoots)> {
    let (target, roots) = gc::holder(callable.py(), callable)?;
    // The closure only keeps a weak reference. An unwind drops the operation
    // frame and its pins; the next invocation rechecks the cell and interpreter.
    let target = std::panic::AssertUnwindSafe(target);
    let native = core::stats::Stat::function(fields, move |group| {
        invoke(
            &target,
            CallbackKind::Stat,
            CallbackSite::stat(group.key()),
            |_, callback| crate::values::results::function::call(callback, group),
        )
    })
    .map_err(crate::native_error)?;
    roots[0]
        .try_borrow(callable.py())?
        .bind_element(gc::ElementCallback::Stat(native.clone()));
    Ok((native, roots))
}

pub(crate) fn value_function(
    py: Python<'_>,
    format: core::NumericFormat,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::NumericFormat, CallbackRoots)> {
    let (target, roots) = gc::numeric_holder(py, callable)?;
    let native = format.value_function(move |view| {
        invoke(
            &target,
            CallbackKind::NumericValue,
            CallbackSite::numeric(view.set()),
            |py, callable| {
                scope::with_value_context(view, |key| {
                    key.check(py)?;
                    let context = Py::new(py, context::PyNumericValueContext::new(key))?;
                    callable.call1((context,))?.extract::<String>()
                })
            },
        )
    });
    Ok((native, roots))
}

pub(crate) fn set_function(
    py: Python<'_>,
    format: core::NumericFormat,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::NumericFormat, CallbackRoots)> {
    let (target, roots) = gc::numeric_holder(py, callable)?;
    let native = format.set_function(move |view| {
        invoke(
            &target,
            CallbackKind::NumericSet,
            CallbackSite::numeric(view),
            |py, callable| {
                scope::with_set_context(view, |key| {
                    key.check(py)?;
                    let context = Py::new(py, context::PyNumericSetContext::new(key))?;
                    let returned = callable.call1((context,))?;
                    if returned.is_instance_of::<crate::values::numeric::PyNumericLabels>() {
                        return Ok(returned
                            .extract::<PyRef<'_, crate::values::numeric::PyNumericLabels>>()?
                            .native
                            .clone());
                    }
                    if returned.is_instance_of::<PyString>() {
                        return Err(PyTypeError::new_err(
                            "a set callback must return NumericLabels or a sequence of str",
                        ));
                    }
                    // Cardinality, label spelling and explanation validation
                    // remain native, after Python result extraction succeeds.
                    sequence::<String>(&returned).map(core::formatting::NumericLabels::new)
                })
            },
        )
    });
    Ok((native, roots))
}

pub(crate) fn tick_function(
    py: Python<'_>,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::coordinates::TickGeneration, CallbackRoots)> {
    let (target, roots) = gc::holder(py, callable)?;
    let native = core::coordinates::TickGeneration::function(move |view| {
        invoke(
            &target,
            CallbackKind::Tick,
            CallbackSite::tick(view),
            |py, callable| {
                scope::with_tick_context(view, |key| {
                    key.check(py)?;
                    let context = Py::new(py, context::PyTickContext::new(key))?;
                    let returned = callable.call1((context,))?;
                    if returned.is_instance_of::<crate::values::numeric::PyTickPositions>() {
                        return Ok(returned
                            .extract::<PyRef<'_, crate::values::numeric::PyTickPositions>>()?
                            .native
                            .clone());
                    }
                    sequence::<f64>(&returned).map(core::coordinates::TickPositions::Data)
                })
            },
        )
    });
    Ok((native, roots))
}

pub(crate) fn time_tick_function(
    py: Python<'_>,
    callable: &Bound<'_, PyAny>,
) -> PyResult<(core::coordinates::TimeTicks, CallbackRoots)> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    struct RevokeGuard(Arc<AtomicBool>);
    impl Drop for RevokeGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let (target, roots) = gc::holder(py, callable)?;
    let native = core::coordinates::TimeTicks::function(move |view| {
        invoke(
            &target,
            CallbackKind::TimeTick,
            CallbackSite::time_tick(view),
            |py, callable| {
                let active = Arc::new(AtomicBool::new(true));
                let _guard = RevokeGuard(Arc::clone(&active));
                let context = Py::new(
                    py,
                    crate::values::numeric::time::PyTimeTickContext::new(view, active),
                )?;
                let returned = callable.call1((context,))?;
                let items = sequence_with_messages::<Py<PyAny>>(
                    &returned,
                    "temporal tick callback sequences must not be str",
                    "temporal tick callback must return an indexable sequence of temporal values",
                )?;
                match view.domain().0 {
                    core::coordinates::AxisValue::Date(_) => {
                        let dates = items
                            .iter()
                            .map(|item| crate::values::data::temporal_date(item.bind(py)))
                            .collect::<PyResult<Vec<_>>>()?;
                        Ok(core::coordinates::TimeTickPositions::Dates(dates))
                    }
                    core::coordinates::AxisValue::Instant(_) => {
                        let instants = items
                            .iter()
                            .map(|item| crate::values::data::temporal_instant(item.bind(py)))
                            .collect::<PyResult<Vec<_>>>()?;
                        Ok(core::coordinates::TimeTickPositions::Instants(instants))
                    }
                    core::coordinates::AxisValue::Duration(_) => {
                        let durations = items
                            .iter()
                            .map(|item| crate::values::data::temporal_duration(item.bind(py)))
                            .collect::<PyResult<Vec<_>>>()?;
                        Ok(core::coordinates::TimeTickPositions::Durations(durations))
                    }
                    core::coordinates::AxisValue::Numeric(_) | _ => Err(PyTypeError::new_err(
                        "temporal tick callback invoked on numeric domain",
                    )),
                }
            },
        )
    });
    Ok((native, roots))
}

pub(crate) fn scale_functions(
    py: Python<'_>,
    forward: &Bound<'_, PyAny>,
    inverse: &Bound<'_, PyAny>,
) -> PyResult<(core::coordinates::AxisScale, CallbackRoots)> {
    let (fwd_target, mut roots) = gc::holder(py, forward)?;
    let (inv_target, inv_roots) = gc::holder(py, inverse)?;
    roots
        .try_reserve(inv_roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    roots.extend(inv_roots);
    let native = core::coordinates::AxisScale::function(
        move |value| {
            invoke(
                &fwd_target,
                CallbackKind::Scale,
                CallbackSite::scale("forward"),
                |_py, callable| {
                    let result = callable.call1((value,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
        move |value| {
            invoke(
                &inv_target,
                CallbackKind::Scale,
                CallbackSite::scale("inverse"),
                |_py, callable| {
                    let result = callable.call1((value,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
    );
    bind_projection_identity(py, &roots, native.transform_identity())?;
    Ok((native, roots))
}

pub(crate) fn unit_transform_functions(
    py: Python<'_>,
    forward: &Bound<'_, PyAny>,
    inverse: &Bound<'_, PyAny>,
) -> PyResult<(core::coordinates::UnitTransform, CallbackRoots)> {
    let (fwd_target, mut roots) = gc::holder(py, forward)?;
    let (inv_target, inv_roots) = gc::holder(py, inverse)?;
    roots
        .try_reserve(inv_roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    roots.extend(inv_roots);
    let native = core::coordinates::UnitTransform::function(
        move |value| {
            invoke(
                &fwd_target,
                CallbackKind::Scale,
                CallbackSite::scale("secondary forward"),
                |_py, callable| {
                    let result = callable.call1((value,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
        move |value| {
            invoke(
                &inv_target,
                CallbackKind::Scale,
                CallbackSite::scale("secondary inverse"),
                |_py, callable| {
                    let result = callable.call1((value,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
    );
    bind_projection_identity(py, &roots, native.transform_identity())?;
    Ok((native, roots))
}

fn extract_pair_no_bool(res: &Bound<'_, PyAny>, msg: &'static str) -> PyResult<(f64, f64)> {
    if res.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(msg));
    }
    let items: Vec<Bound<'_, PyAny>> = res
        .try_iter()
        .map_err(|_| PyTypeError::new_err(msg))?
        .collect::<PyResult<_>>()?;
    if items.len() != 2 {
        return Err(PyTypeError::new_err(msg));
    }
    let a: f64 = crate::input::numeric_argument(&items[0])?;
    let b: f64 = crate::input::numeric_argument(&items[1])?;
    Ok((a, b))
}

pub(crate) fn normalization_functions(
    py: Python<'_>,
    forward: &Bound<'_, PyAny>,
    inverse: &Bound<'_, PyAny>,
) -> PyResult<(core::scales::Normalization, CallbackRoots)> {
    let (fwd_target, mut roots) = gc::holder(py, forward)?;
    let (inv_target, inv_roots) = gc::holder(py, inverse)?;
    roots
        .try_reserve(inv_roots.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    roots.extend(inv_roots);
    let native = core::scales::Normalization::function(
        move |x| {
            invoke(
                &fwd_target,
                CallbackKind::Normalization,
                CallbackSite::normalization("forward"),
                |_py, callable| {
                    let result = callable.call1((x,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
        move |y| {
            invoke(
                &inv_target,
                CallbackKind::Normalization,
                CallbackSite::normalization("inverse"),
                |_py, callable| {
                    let result = callable.call1((y,))?;
                    crate::input::numeric_argument::<f64>(&result)
                },
            )
        },
    );
    if let core::scales::Normalization::Function(function) = &native {
        roots[0]
            .try_borrow(py)?
            .bind_element(gc::ElementCallback::Forward(function.clone()));
        roots[1]
            .try_borrow(py)?
            .bind_element(gc::ElementCallback::Inverse(function.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn curvilinear_functions(
    py: Python<'_>,
    domain: core::coordinates::Domain2D,
    forward: &Bound<'_, PyAny>,
    inverse: Option<&Bound<'_, PyAny>>,
) -> PyResult<(core::coordinates::Coordinates, CallbackRoots)> {
    let (fwd_target, mut roots) = gc::holder(py, forward)?;
    let fwd = move |[u, v]: [f64; 2]| {
        invoke(
            &fwd_target,
            CallbackKind::Coordinate,
            CallbackSite::coordinate("forward"),
            |_py, callable| {
                let res = callable.call1((u, v))?;
                let (x, y) = extract_pair_no_bool(
                    &res,
                    "coordinate forward must return a numeric (x, y) pair (bool is not numeric)",
                )?;
                Ok([x, y])
            },
        )
    };
    let coords = if let Some(inv_obj) = inverse {
        let (inv_target, inv_roots) = gc::holder(py, inv_obj)?;
        roots
            .try_reserve(inv_roots.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        roots.extend(inv_roots);
        core::coordinates::Coordinates::curvilinear(domain, fwd, move |[x, y]: [f64; 2]| {
            invoke(
                &inv_target,
                CallbackKind::Coordinate,
                CallbackSite::coordinate("inverse"),
                |_py, callable| {
                    let res = callable.call1((x, y))?;
                    if res.is_none() {
                        return Ok(core::coordinates::Inverse2D::None);
                    }
                    if let Ok(inv) =
                        res.extract::<PyRef<'_, crate::values::numeric::coords::PyInverse2D>>()
                    {
                        return inv.to_numeric().ok_or_else(|| {
                            PyTypeError::new_err(
                                "coordinate inverse callback must return a numeric Inverse2D",
                            )
                        });
                    }
                    if let Ok((u, v)) = extract_pair_no_bool(&res, "expected numeric (u, v) pair") {
                        return Ok(core::coordinates::Inverse2D::Unique([u, v]));
                    }
                    if !res.is_instance_of::<PyString>() && !res.is_instance_of::<PyDict>() {
                        if let Ok(iter) = res.try_iter() {
                            let mut pts = Vec::new();
                            let mut ok = true;
                            for item in iter {
                                let item = item?;
                                if let Ok((u, v)) = extract_pair_no_bool(&item, "expected (u, v)") {
                                    pts.push([u, v]);
                                } else {
                                    ok = false;
                                    break;
                                }
                            }
                            if ok {
                                return Ok(core::coordinates::Inverse2D::many(pts));
                            }
                        }
                    }
                    Err(PyTypeError::new_err(
                        "coordinate inverse must return Inverse2D, numeric (u, v), list[(u, v)], or None (bool is not numeric)",
                    ))
                },
            )
        })
        .map_err(crate::native_error)?
    } else {
        core::coordinates::Coordinates::curvilinear_forward_only(domain, fwd)
            .map_err(crate::native_error)?
    };
    bind_projection_identity(py, &roots, coords.transform_identity())?;
    Ok((coords, roots))
}

struct RevokeGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for RevokeGuard {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

pub(crate) fn custom_element_function(
    py: Python<'_>,
    build: &Bound<'_, PyAny>,
) -> PyResult<(core::elements::CustomElementCallback, CallbackRoots)> {
    let (target, roots) = gc::holder(py, build)?;
    let cb = core::elements::CustomElementCallback::new(move |ctx| {
        invoke(
            &target,
            CallbackKind::CustomElement,
            CallbackSite::custom_element(ctx.scope),
            |py, callable| {
                let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
                let _guard = RevokeGuard(std::sync::Arc::clone(&alive));
                let py_ctx = Py::new(
                    py,
                    crate::values::elements::PyCustomElementContext {
                        native: ctx.clone(),
                        alive,
                        thread: std::thread::current().id(),
                    },
                )?;
                let res = callable.call1((py_ctx,))?;
                if res.is_none() {
                    return Ok(Vec::new());
                }
                if let Ok(el) = res.extract::<PyRef<'_, crate::values::elements::PyElement>>() {
                    let (native, _) = el.snapshot(py)?;
                    if native.has_custom_callback() {
                        return Err(PyTypeError::new_err(
                            "Element.custom callback may not return nested Element.custom elements",
                        ));
                    }
                    return Ok(vec![native]);
                }
                let mut out = Vec::new();
                for item in res.try_iter().map_err(|_| {
                    PyTypeError::new_err(
                        "Element.custom build callback must return Element, sequence of Element, or None",
                    )
                })? {
                    let el = item?.extract::<PyRef<'_, crate::values::elements::PyElement>>()?;
                    let (native, _) = el.snapshot(py)?;
                    if native.has_custom_callback() {
                        return Err(PyTypeError::new_err(
                            "Element.custom callback may not return nested Element.custom elements",
                        ));
                    }
                    out.push(native);
                }
                Ok(out)
            },
        )
    });
    roots[0]
        .try_borrow(py)?
        .bind_element(gc::ElementCallback::Build(cb.clone()));
    Ok((cb, roots))
}

pub(crate) fn legend_build_function(
    py: Python<'_>,
    callback: &Bound<'_, PyAny>,
) -> PyResult<(core::guides::LegendSymbol, CallbackRoots)> {
    let (target, roots) = gc::holder(py, callback)?;
    let native = core::guides::LegendSymbol::build(move || {
        invoke(
            &target,
            CallbackKind::LegendBuild,
            CallbackSite::legend_build(),
            |py, callable| {
                let returned = callable.call0()?;
                let element = returned
                    .extract::<PyRef<'_, crate::values::elements::PyElement>>()
                    .map_err(|_| {
                        PyTypeError::new_err("LegendSymbol.build callback must return Element")
                    })?;
                let (native, _) = element.snapshot(py)?;
                Ok(native)
            },
        )
    });
    Ok((native, roots))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<CallbackHolder>()?;
    sample::register(module)?;
    position::register(module)?;
    component::register(module)?;
    context::register(module)
}
