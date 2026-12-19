//! A synchronous portal from Python keys to borrowed public native contexts.
//!
//! Unsafe edges are limited to the tagged pointer dereferences below.
//! Python objects contain only an Arc identity and selectors, never a pointer.
//! Mutable component contexts carry distinct `*mut ()` provenance and a
//! per-key exclusive borrow guard preventing reentrant aliasing.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, ThreadId};

use lichtung_plot as core;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError};
use pyo3::prelude::*;

use super::context::{self, OwnedReply, Request};
use super::interpreter;
use super::operation::{self, OperationToken};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Value,
    Set,
    Tick,
    ComponentIntrinsic,
    ComponentMeasure,
    DeviceWriter,
}

#[derive(Clone, Copy)]
enum RawPointer {
    Shared(*const ()),
    Exclusive(*mut ()),
}

#[derive(Clone, Copy)]
pub(super) enum ComponentIntrinsicRequest {
    Len,
    Child(usize),
    Badge,
}

pub(super) enum ComponentIntrinsicReply {
    Len(usize),
    Requirements(core::layout::Requirements),
}

pub(super) enum ComponentMeasureRequest<'a> {
    Len,
    Child(usize),
    MeasureChild(usize, core::layout::Constraints),
    Place(usize, (f64, f64)),
    Miss(core::errors::FitKind, String),
    MissChild(usize, core::errors::FitKind, String),
    CheckSize((f64, f64)),
    Finish((f64, f64), &'a [core::layout::ComponentPlacement]),
    Badge(core::layout::Constraints),
}

pub(super) enum ComponentMeasureReply {
    Len(usize),
    Requirements(core::layout::Requirements),
    Outcome(core::layout::ComponentOutcome),
    Placement(core::layout::ComponentPlacement),
    SizeChecked {
        count: usize,
        miss: Option<core::layout::ComponentFitMiss>,
    },
}

struct ExclusiveBorrowGuard<'a>(&'a AtomicBool);

impl Drop for ExclusiveBorrowGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct KeyState {
    thread: ThreadId,
    operation: Option<OperationToken>,
    kind: Kind,
    active: AtomicBool,
    borrowed: AtomicBool,
    allocation_failed: bool,
}

/// Arc identity cannot be reused while an escaped context still holds this key.
#[derive(Clone)]
pub(crate) struct ContextKey(Arc<KeyState>);

impl ContextKey {
    pub(super) fn same_identity(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn check(&self, py: Python<'_>) -> PyResult<()> {
        if self.0.thread != thread::current().id() {
            return Err(PyRuntimeError::new_err(
                "callback context belongs to another thread",
            ));
        }
        if self.0.allocation_failed {
            return Err(PyMemoryError::new_err(
                "cannot reserve a native callback context scope",
            ));
        }
        if !self.0.active.load(Ordering::Acquire) {
            return Err(expired());
        }
        let token = self.0.operation.as_ref().ok_or_else(expired)?;
        if interpreter::current(py)? != token.interpreter || !operation::is_active(token) {
            return Err(expired());
        }
        Ok(())
    }

    fn borrow_exclusive(&self) -> PyResult<ExclusiveBorrowGuard<'_>> {
        if self
            .0
            .borrowed
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return Err(PyRuntimeError::new_err(
                "callback context is already borrowed on this thread",
            ));
        }
        Ok(ExclusiveBorrowGuard(&self.0.borrowed))
    }

    pub(super) fn read(&self, py: Python<'_>, request: Request) -> PyResult<OwnedReply> {
        self.check(py)?;
        let entry = ENTRIES.with(|entries| {
            entries
                .borrow()
                .iter()
                .find(|entry| Arc::ptr_eq(&entry.key.0, &self.0))
                .cloned()
        });
        // No TLS borrow survives this lookup or any native getter/helper call.
        let entry = entry.ok_or_else(expired)?;
        if entry.kind != self.0.kind {
            return Err(expired());
        }
        let RawPointer::Shared(pointer) = entry.pointer else {
            return Err(expired());
        };
        // SAFETY, for each of the shared-context lifetime-erasure edges:
        // - only the matching with_* function can create this private tag/pointer;
        // - pointer addresses the original immovably borrowed callback argument,
        //   not a temporary child view or a cloned context;
        // - the !Send guard unregisters/deactivates before that borrow can end,
        //   on both return and unwind;
        // - check above verifies thread, interpreter, operation identity and
        //   liveness, and lookup matches the unique retained Arc identity;
        // - native dispatch is synchronous, does not call Python, and returns
        //   OwnedReply with no borrowed fields. Python allocation happens later.
        let reply = unsafe {
            match entry.kind {
                Kind::Value => context::read_value(
                    &*pointer.cast::<core::formatting::NumericValueContext<'_>>(),
                    request,
                ),
                Kind::Set => context::read_set(
                    &*pointer.cast::<core::formatting::NumericSetContext<'_>>(),
                    request,
                ),
                Kind::Tick => context::read_tick(
                    &*pointer.cast::<core::coordinates::TickContext<'_>>(),
                    request,
                ),
                Kind::ComponentIntrinsic | Kind::ComponentMeasure | Kind::DeviceWriter => {
                    return Err(expired());
                }
            }
        };
        reply.map_err(crate::native_error)
    }

    pub(super) fn call_component_intrinsic(
        &self,
        py: Python<'_>,
        request: ComponentIntrinsicRequest,
    ) -> PyResult<ComponentIntrinsicReply> {
        self.check(py)?;
        if self.0.kind != Kind::ComponentIntrinsic {
            return Err(expired());
        }
        let _borrow = self.borrow_exclusive()?;
        let entry = ENTRIES.with(|entries| {
            entries
                .borrow()
                .iter()
                .find(|entry| Arc::ptr_eq(&entry.key.0, &self.0))
                .cloned()
        });
        // No TLS borrow survives this lookup or any native call.
        let entry = entry.ok_or_else(expired)?;
        let RawPointer::Exclusive(pointer) = entry.pointer else {
            return Err(expired());
        };
        if entry.kind != Kind::ComponentIntrinsic {
            return Err(expired());
        }
        // SAFETY:
        // - only with_component_intrinsic_context creates a Kind::ComponentIntrinsic
        //   RawPointer::Exclusive entry directly from `&mut ComponentIntrinsicContext<'_>`;
        // - pointer preserves mutable provenance via std::ptr::from_mut and addresses
        //   the original immovably borrowed callback argument;
        // - the !Send ScopeGuard unregisters and deactivates before that borrow can
        //   end, on both normal return and unwind;
        // - check() verifies thread, interpreter, operation identity and liveness,
        //   and lookup matches the unique retained Arc identity;
        // - ExclusiveBorrowGuard prevents any reentrant borrow of this context
        //   (including via Python signal handlers run from operation::check()) until
        //   after `&mut *pointer` ends;
        // - every request is a closed native call taking and returning owned Rust values.
        let reply = unsafe {
            let context = &mut *pointer.cast::<core::layout::ComponentIntrinsicContext<'_>>();
            match request {
                ComponentIntrinsicRequest::Len => Ok(ComponentIntrinsicReply::Len(context.len())),
                ComponentIntrinsicRequest::Child(index) => context
                    .child(index)
                    .map(ComponentIntrinsicReply::Requirements),
                ComponentIntrinsicRequest::Badge => {
                    <core::layout::BadgeLayout as core::layout::ComponentLayout>::intrinsic(
                        &core::layout::BadgeLayout,
                        context,
                    )
                    .map(ComponentIntrinsicReply::Requirements)
                }
            }
        };
        reply.map_err(crate::native_error)
    }

    pub(super) fn call_component_measure(
        &self,
        py: Python<'_>,
        request: ComponentMeasureRequest<'_>,
    ) -> PyResult<ComponentMeasureReply> {
        self.check(py)?;
        if self.0.kind != Kind::ComponentMeasure {
            return Err(expired());
        }
        let _borrow = self.borrow_exclusive()?;
        let entry = ENTRIES.with(|entries| {
            entries
                .borrow()
                .iter()
                .find(|entry| Arc::ptr_eq(&entry.key.0, &self.0))
                .cloned()
        });
        // No TLS borrow survives this lookup or any native call.
        let entry = entry.ok_or_else(expired)?;
        let RawPointer::Exclusive(pointer) = entry.pointer else {
            return Err(expired());
        };
        if entry.kind != Kind::ComponentMeasure {
            return Err(expired());
        }
        // SAFETY:
        // - only with_component_measure_context creates a Kind::ComponentMeasure
        //   RawPointer::Exclusive entry directly from `&mut ComponentMeasureContext<'_>`;
        // - pointer preserves mutable provenance via std::ptr::from_mut and addresses
        //   the original immovably borrowed callback argument;
        // - the !Send ScopeGuard unregisters and deactivates before that borrow can
        //   end, on both normal return and unwind;
        // - check() verifies thread, interpreter, operation identity and liveness,
        //   and lookup matches the unique retained Arc identity;
        // - ExclusiveBorrowGuard prevents any reentrant borrow of this context
        //   (including via Python signal handlers run from operation::check()) until
        //   after `&mut *pointer` ends;
        // - every request is a closed native call taking and returning owned Rust values.
        let reply = unsafe {
            let context = &mut *pointer.cast::<core::layout::ComponentMeasureContext<'_>>();
            match request {
                ComponentMeasureRequest::Len => Ok(ComponentMeasureReply::Len(context.len())),
                ComponentMeasureRequest::Child(index) => context
                    .child(index)
                    .map(ComponentMeasureReply::Requirements),
                ComponentMeasureRequest::MeasureChild(index, constraints) => context
                    .measure_child(index, constraints)
                    .map(ComponentMeasureReply::Outcome),
                ComponentMeasureRequest::Place(index, position) => context
                    .place(index, position)
                    .map(ComponentMeasureReply::Placement),
                ComponentMeasureRequest::Miss(kind, message) => {
                    Ok(ComponentMeasureReply::Outcome(context.miss(kind, message)))
                }
                ComponentMeasureRequest::MissChild(index, kind, message) => context
                    .miss_child(index, kind, message)
                    .map(ComponentMeasureReply::Outcome),
                ComponentMeasureRequest::CheckSize(size) => {
                    let count = context.len();
                    context
                        .check_size(size)
                        .map(|miss| ComponentMeasureReply::SizeChecked { count, miss })
                }
                ComponentMeasureRequest::Finish(size, placements) => context
                    .finish(size, placements)
                    .map(ComponentMeasureReply::Outcome),
                ComponentMeasureRequest::Badge(constraints) => {
                    <core::layout::BadgeLayout as core::layout::ComponentLayout>::measure(
                        &core::layout::BadgeLayout,
                        context,
                        constraints,
                    )
                    .map(ComponentMeasureReply::Outcome)
                }
            }
        };
        reply.map_err(crate::native_error)
    }
}

fn expired() -> PyErr {
    PyRuntimeError::new_err("callback context is no longer active in its originating operation")
}

#[derive(Clone)]
struct RawEntry {
    key: ContextKey,
    pointer: RawPointer,
    kind: Kind,
}

thread_local! {
    static ENTRIES: RefCell<Vec<RawEntry>> = const { RefCell::new(Vec::new()) };
}

struct ScopeGuard {
    key: ContextKey,
    registered: bool,
    _not_send: PhantomData<Rc<()>>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        self.key.0.active.store(false, Ordering::Release);
        if self.registered {
            ENTRIES.with(|entries| {
                let mut entries = entries.borrow_mut();
                if let Some(index) = entries
                    .iter()
                    .position(|entry| Arc::ptr_eq(&entry.key.0, &self.key.0))
                {
                    entries.remove(index);
                }
            });
        }
    }
}

fn enter(pointer: RawPointer, kind: Kind) -> ScopeGuard {
    // Failure remains a key that check() rejects before constructing/calling a
    // Python context. This keeps the safe with_* API generic in its result R.
    ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        let allocation_failed = entries.try_reserve(1).is_err();
        let key = ContextKey(Arc::new(KeyState {
            thread: thread::current().id(),
            operation: operation::current_token(),
            kind,
            active: AtomicBool::new(!allocation_failed),
            borrowed: AtomicBool::new(false),
            allocation_failed,
        }));
        if !allocation_failed {
            entries.push(RawEntry {
                key: key.clone(),
                pointer,
                kind,
            });
        }
        ScopeGuard {
            key,
            registered: !allocation_failed,
            _not_send: PhantomData,
        }
    })
}

pub(crate) fn with_value_context<R>(
    context: &core::formatting::NumericValueContext<'_>,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let guard = enter(
        RawPointer::Shared(std::ptr::from_ref(context).cast()),
        Kind::Value,
    );
    call(guard.key.clone())
}

pub(crate) fn with_set_context<R>(
    context: &core::formatting::NumericSetContext<'_>,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let guard = enter(
        RawPointer::Shared(std::ptr::from_ref(context).cast()),
        Kind::Set,
    );
    call(guard.key.clone())
}

pub(crate) fn with_tick_context<R>(
    context: &core::coordinates::TickContext<'_>,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let guard = enter(
        RawPointer::Shared(std::ptr::from_ref(context).cast()),
        Kind::Tick,
    );
    call(guard.key.clone())
}

pub(crate) fn with_component_intrinsic_context<R>(
    context: &mut core::layout::ComponentIntrinsicContext<'_>,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let guard = enter(
        RawPointer::Exclusive(std::ptr::from_mut(context).cast()),
        Kind::ComponentIntrinsic,
    );
    call(guard.key.clone())
}

pub(crate) fn with_component_measure_context<R>(
    context: &mut core::layout::ComponentMeasureContext<'_>,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let guard = enter(
        RawPointer::Exclusive(std::ptr::from_mut(context).cast()),
        Kind::ComponentMeasure,
    );
    call(guard.key.clone())
}

/// Install only for the duration of one device method. The same Python
/// writer can be rebound on the next method without keeping a live pointer.
pub(crate) fn with_device_writer<R>(
    writer: &mut dyn std::io::Write,
    call: impl FnOnce(ContextKey) -> R,
) -> R {
    let mut slot = writer;
    let guard = enter(
        RawPointer::Exclusive(std::ptr::from_mut(&mut slot).cast()),
        Kind::DeviceWriter,
    );
    call(guard.key.clone())
}

impl ContextKey {
    pub(crate) fn write_all(&self, py: Python<'_>, bytes: &[u8]) -> PyResult<()> {
        self.check(py)?;
        let _borrow = self.borrow_exclusive()?;
        let entry = ENTRIES
            .with_borrow(|entries| {
                entries
                    .iter()
                    .find(|entry| self.same_identity(&entry.key))
                    .cloned()
            })
            .ok_or_else(expired)?;
        let RawPointer::Exclusive(pointer) = entry.pointer else {
            return Err(expired());
        };
        if entry.kind != Kind::DeviceWriter {
            return Err(expired());
        }
        // SAFETY: only with_device_writer registers this tag. The pointer
        // targets its stack slot holding the exclusive writer borrow. The
        // slot is untouched until the !Send scope guard invalidates the key
        // on return or unwind. check() and the identity lookup prove this
        // operation, thread, interpreter and slot are live. _borrow prevents
        // nested Python code from reborrowing it, even inside Write::write.
        // Neither the slot nor the writer escapes this synchronous call.
        let result = unsafe { (&mut *pointer.cast::<&mut dyn std::io::Write>()).write_all(bytes) };
        result.map_err(|error| crate::native_error(error.into()))
    }
}
