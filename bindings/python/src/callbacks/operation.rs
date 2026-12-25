//! Nested renders own separate scoped callback failures and real Python pins.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread::{self, ThreadId};

use core::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
use core::operation::OperationOptions;
use lichtung_plot as core;
use pyo3::exceptions::PyMemoryError;
use pyo3::prelude::*;

use super::interpreter::{self, InterpreterId};
use super::CallbackRoots;

pub(super) struct OperationKey;

#[derive(Clone)]
pub(super) struct OperationToken {
    pub(super) key: Arc<OperationKey>,
    pub(super) interpreter: InterpreterId,
    pub(super) thread: ThreadId,
}

#[derive(Debug)]
pub(super) enum CallbackKind {
    NumericValue,
    NumericSet,
    Tick,
    TimeTick,
    Scale,
    Coordinate,
    CustomElement,
    LegendBuild,
    Normalization,
    ComponentLayout,
    PanelDraw,
    Stat,
    Mapping,
    SampleSummary,
    SampleInterval,
    Bandwidth,
    Kernel,
    HistogramBins,
    Position,
    CurveFunction,
}

pub(super) struct CallbackSite(String);

impl CallbackSite {
    pub(super) fn position(ctx: &core::plots::PositionContext<'_>) -> Self {
        Self(format!(
            "scatter primary position {:?} in panel {:?}",
            ctx.space(),
            ctx.panel()
        ))
    }

    pub(super) fn kernel(role: &str, x: f64) -> Self {
        Self(format!("kernel {role} at {x}"))
    }

    pub(super) fn curve_function(role: &str, coord: f64) -> Self {
        Self(format!("{role} at {coord}"))
    }

    pub(super) fn bandwidth(view: &core::stats::SampleView<'_>) -> Self {
        use core::data::GroupDimension::{FacetColumn, FacetRow, Group, Hue};
        Self(format!(
            "density bandwidth at row {:?}, column {:?}, group {:?}, hue {:?}",
            view.dimension(FacetRow),
            view.dimension(FacetColumn),
            view.dimension(Group),
            view.dimension(Hue)
        ))
    }

    pub(super) fn sample(view: &core::stats::SampleView<'_>) -> Self {
        Self(format!(
            "sample category {:?}, series {:?}",
            view.category(),
            view.series()
        ))
    }

    pub(super) fn histogram_bins(view: &core::stats::SampleView<'_>) -> Self {
        use core::data::GroupDimension::{FacetColumn, FacetRow, Group, Hue};
        Self(format!(
            "histogram bin selector at facets ({:?}, {:?}), group {:?}, hue {:?}",
            view.dimension(FacetRow),
            view.dimension(FacetColumn),
            view.dimension(Group),
            view.dimension(Hue)
        ))
    }
    pub(super) fn mapping(target: core::elements::MappingTarget) -> Self {
        Self(format!("mapping {}", target.as_str()))
    }
    pub(super) fn stat(key: Option<&core::data::GroupKey>) -> Self {
        Self(format!("statistical group {key:?}"))
    }

    pub(super) fn numeric(context: &core::formatting::NumericSetContext<'_>) -> Self {
        let owner = context.owner();
        Self(format!(
            "{:?} {:?}, plot {:?}, Canvas {:?}",
            context.role(),
            context.purpose(),
            owner.plot_kind(),
            owner.canvas_cell()
        ))
    }

    pub(super) fn tick(context: &core::coordinates::TickContext<'_>) -> Self {
        let owner = context.owner();
        Self(format!(
            "{:?} positions, plot {:?}, Canvas {:?}",
            context.axis(),
            owner.plot_kind(),
            owner.canvas_cell()
        ))
    }

    pub(super) fn time_tick(context: &core::coordinates::TimeTickContext<'_>) -> Self {
        let owner = context.owner();
        Self(format!(
            "{:?} temporal positions, plot {:?}, Canvas {:?}",
            context.axis(),
            owner.plot_kind(),
            owner.canvas_cell()
        ))
    }

    pub(super) fn scale(direction: &'static str) -> Self {
        Self(format!("custom axis scale {direction}"))
    }

    pub(super) fn coordinate(direction: &'static str) -> Self {
        Self(format!("custom coordinate {direction}"))
    }

    pub(super) fn custom_element(scope: core::elements::CustomElementScope) -> Self {
        Self(format!("Element.custom(per={:?})", scope.as_str()))
    }

    pub(super) fn legend_build() -> Self {
        Self("LegendSymbol.build callback".into())
    }

    pub(super) fn normalization(direction: &'static str) -> Self {
        Self(format!("custom normalization {direction}"))
    }

    pub(super) fn panel(path: &core::layout::PanelPath) -> Self {
        Self(format!("panel draw at {path:?}"))
    }

    pub(super) fn component_layout(method: &'static str) -> Self {
        Self(format!("ComponentLayout.{method}"))
    }
}

struct CallbackFailure {
    kind: CallbackKind,
    site: CallbackSite,
    error: PyErr,
}

impl CallbackFailure {
    fn into_error(self) -> PyErr {
        // Context is owned diagnostic data, not a borrowed renderer view. Do not
        // mutate the application's cause/context/traceback while restoring it.
        drop((self.kind, self.site.0));
        self.error
    }
}

enum Failure {
    Callback(CallbackFailure),
    Interrupt(PyErr),
}

impl Failure {
    fn into_error(self) -> PyErr {
        match self {
            Self::Callback(failure) => failure.into_error(),
            Self::Interrupt(error) => error,
        }
    }
}

pub(super) struct OperationFrame {
    token: OperationToken,
    owner: Option<usize>,
    phase: Mutex<OperationPhase>,
    failure: Mutex<Option<Failure>>,
    pub(super) panels: Mutex<Vec<crate::owner::DrawnPanel>>,
}

impl OperationFrame {
    pub(super) const fn interpreter(&self) -> InterpreterId {
        self.token.interpreter
    }

    pub(super) fn check_callback(&self, interpreter: InterpreterId) -> core::Result<()> {
        if thread::current().id() != self.token.thread || interpreter != self.token.interpreter {
            return Err(core::Error::Render(
                "Python callback left its originating operation thread or interpreter".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn record_failure(&self, kind: CallbackKind, site: CallbackSite, error: PyErr) {
        self.record(Failure::Callback(CallbackFailure { kind, site, error }));
    }

    fn record(&self, failure: Failure) {
        let mut incoming = Some(failure);
        {
            let mut failure = self
                .failure
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if failure.is_none() {
                *failure = incoming.take();
            }
        }
        // In the defensive multiple-failure case, DECREF outside the mutex.
        drop(incoming);
    }

    fn check_interrupt(&self, phase: OperationPhase) -> core::Result<()> {
        *self
            .phase
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = phase;
        // The core invokes this hook only on the calling thread at lock-free
        // checkpoints. A Python signal handler can execute arbitrary code.
        if thread::current().id() != self.token.thread {
            return Err(core::Error::Render(
                "interrupt check left its operation thread".into(),
            ));
        }
        let result = Python::attach(|py| {
            if interpreter::current(py)? != self.token.interpreter {
                return Err(pyo3::exceptions::PyRuntimeError::new_err(
                    "interrupt check left its interpreter",
                ));
            }
            py.check_signals()
        });
        if let Err(error) = result {
            self.record(Failure::Interrupt(error));
            return Err(core::Error::Cancelled);
        }
        Ok(())
    }

    fn take_failure(&self) -> Option<Failure> {
        self.failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

thread_local! {
    static FRAMES: RefCell<Vec<Arc<OperationFrame>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn current_frame() -> core::Result<Arc<OperationFrame>> {
    let frame = FRAMES.with(|frames| frames.borrow().last().cloned());
    frame.ok_or_else(|| {
        core::Error::Render("Python callback requires an active render operation".into())
    })
}

pub(super) fn current_token() -> Option<OperationToken> {
    FRAMES.with(|frames| frames.borrow().last().map(|frame| frame.token.clone()))
}

pub(super) fn is_active(token: &OperationToken) -> bool {
    if thread::current().id() != token.thread {
        return false;
    }
    FRAMES.with(|frames| {
        frames
            .borrow()
            .iter()
            .any(|frame| Arc::ptr_eq(&frame.token.key, &token.key))
    })
}

struct OperationGuard {
    key: Arc<OperationKey>,
    // detach stays on this thread; this guard cannot be moved to a worker.
    _not_send: PhantomData<Rc<()>>,
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        let removed = FRAMES.with(|frames| {
            let mut frames = frames.borrow_mut();
            frames
                .iter()
                .position(|frame| Arc::ptr_eq(&frame.token.key, &self.key))
                .map(|index| frames.remove(index))
        });
        // A frame may own a PyErr. Never destroy it under the TLS borrow.
        drop(removed);
    }
}

/// Caller has already fixed its native version and released every PyO3 borrow.
/// Pins must have been acquired with actual INCREFs from that same version.
pub(crate) fn with_operation<T: Send>(
    py: Python<'_>,
    pins: CallbackRoots,
    owner: Option<(usize, ErrorContext)>,
    options: OperationOptions,
    render: impl FnOnce(&OperationOptions) -> core::Result<T> + Send,
) -> PyResult<T> {
    super::ensure_live(py, &pins)?;
    let owner = if let Some((key, context)) = owner {
        let active = FRAMES.with_borrow(|frames| {
            frames
                .iter()
                .rev()
                .find(|frame| frame.owner == Some(key))
                .map(|frame| {
                    *frame
                        .phase
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                })
        });
        if let Some(active) = active {
            return Err(crate::native_error(core::Error::Render(
                Diagnostic::new(
                    DiagnosticKind::ReentrantOperation {
                        active,
                        attempted: OperationPhase::Prepare,
                    },
                    "the same figure already has an active render or preflight on this thread",
                )
                .with_context(context.with_operation(OperationPhase::Check)),
            )));
        }
        Some(key)
    } else {
        None
    };
    let token = OperationToken {
        key: Arc::new(OperationKey),
        interpreter: interpreter::current(py)?,
        thread: thread::current().id(),
    };
    let frame = Arc::new(OperationFrame {
        token,
        owner,
        phase: Mutex::new(OperationPhase::Check),
        failure: Mutex::new(None),
        panels: Mutex::new(Vec::new()),
    });
    FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        frames
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        frames.push(Arc::clone(&frame));
        Ok::<_, PyErr>(())
    })?;
    let guard = OperationGuard {
        key: Arc::clone(&frame.token.key),
        _not_send: PhantomData,
    };

    // PyO3 reattaches before returning or unwinding. The frame guard was created
    // after frame, and pins are an argument: unwind also unregisters first.
    let options = options.with_interrupt_check({
        let frame = Arc::clone(&frame);
        move |phase| frame.check_interrupt(phase)
    });
    let result = py.detach(move || render(&options));
    let failure = frame.take_failure();
    drop(guard);
    drop(frame);
    // DECREF may execute Python. The original interpreter is attached and there
    // are no TLS/mutex/PyO3 borrows; the old operation has already been removed.
    drop(pins);
    match (failure, result) {
        (Some(failure), Err(core::Error::Operation(effect))) => {
            // A Python interrupt after a confirmed external write still has
            // its actual prefix/pixel effect. Retain the original exception
            // as the cause, rather than discarding that effect.
            let cause = core::Error::Io(std::io::Error::other(failure.into_error()));
            Err(crate::native_error(core::Error::Operation(Box::new(
                core::errors::OperationFailure::new(
                    effect.phase(),
                    effect.context().clone(),
                    effect.effect().clone(),
                    cause,
                ),
            ))))
        }
        (Some(failure), _) => Err(failure.into_error()),
        (None, result) => result.map_err(crate::native_error),
    }
}
