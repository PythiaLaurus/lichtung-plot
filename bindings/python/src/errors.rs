//! Native diagnostic snapshots and original Python error classification.

use lichtung_plot::{
    data::{ExactInteger, RawKey},
    elements::LayerSlot,
    errors::{
        AddressRole, BudgetResource, Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext,
        FitKind, GlyphPaint, MissingResource, NonConvergenceReason, OperationEffect,
        OperationPhase, TextSpan,
    },
    Error,
};
use pyo3::{
    exceptions::{PyIndexError, PyKeyError, PyOSError, PyTypeError},
    prelude::*,
    types::PyTuple,
};

use crate::values::data::{
    access::{PyDataDomainRef, PyDataRoleRef, PyElementRef, PyMemberAddress, PyPanelPath},
    enum_member, integer_object, key_object,
};

const MODULE: &str = "lichtung_plot.errors";

macro_rules! native_record {
    ($class:ident, $name:literal, $($field:ident: $ty:ty),* $(,)?) => {
        #[pyclass(name = $name, module = "lichtung_plot.errors", frozen, skip_from_py_object)]
        struct $class {
            $(#[pyo3(get)]
            $field: $ty,)*
        }
    };
}

native_record!(PyParse, "Parse", syntax: String, span: Py<PyTextSpan>);
native_record!(PyUnknownKey, "UnknownKey", key: Option<Py<PyAny>>);
native_record!(PyIndexOutOfBounds, "IndexOutOfBounds", index: Py<PyTuple>, shape: Option<Py<PyTuple>>);
native_record!(PyWrongType, "WrongType", expected: Py<PyAny>, actual: Py<PyAny>);
native_record!(PyAmbiguous, "Ambiguous", candidates: Py<PyTuple>);
native_record!(PyInvalidValue, "InvalidValue", value: Option<Py<PyAny>>, constraint: String);
native_record!(PyShapeMismatch, "ShapeMismatch", expected: Py<PyTuple>, actual: Py<PyTuple>);
native_record!(PyStaleReference, "StaleReference", reference: Py<PyAny>, current: Option<Py<PyAny>>);
native_record!(PyReentrantOperation, "ReentrantOperation", active: Py<PyAny>, attempted: Py<PyAny>);
native_record!(PyNonConvergence, "NonConvergence", algorithm: &'static str, iterations: usize, reason: Py<PyAny>);
native_record!(PyBudgetExceeded, "BudgetExceeded", resource: Py<PyAny>, required: u128, limit: u128);
native_record!(PyLayoutConflict, "LayoutConflict", kind: Py<PyAny>, address: Py<PyTuple>, ordinal: u32);
native_record!(PyUnrepresentable, "Unrepresentable", face_sha256: Py<pyo3::types::PyBytes>, face_index: u32, glyph_id: u16, paint: Py<PyAny>);
native_record!(PyMissingResource, "MissingResource", kind: Py<PyAny>, pair_ordinal: u32, scalar: Option<u32>, requested: Option<Py<PyTuple>>);
native_record!(PyAddressSegment, "AddressSegment", role: Py<PyAny>, slot_index: u32);
native_record!(PyMemberReference, "MemberReference", domain: Option<Py<PyDataDomainRef>>, address: Py<PyMemberAddress>);
native_record!(PyUnchanged, "Unchanged",);
native_record!(PyStreamPrefix, "StreamPrefix", confirmed_bytes: u64, may_have_more: bool);
native_record!(PyPixelTargetIndeterminate, "PixelTargetIndeterminate",);
native_record!(PySequencePartial, "SequencePartial", installed: Py<PyTuple>, failed_index: usize, failed_path: std::path::PathBuf);
native_record!(PyDevicePartial, "DevicePartial", completed_pages: usize, active_page: Option<usize>);

#[pyclass(
    name = "TextSpan",
    module = "lichtung_plot.errors",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
pub(crate) struct PyTextSpan {
    pub(crate) native: TextSpan,
}

#[pymethods]
impl PyTextSpan {
    #[getter]
    fn start(&self) -> usize {
        self.native.start()
    }
    #[getter]
    fn end(&self) -> usize {
        self.native.end()
    }
    #[getter]
    fn line(&self) -> usize {
        self.native.line()
    }
    #[getter]
    fn column(&self) -> usize {
        self.native.column()
    }
}

#[pyclass(
    name = "ErrorContext",
    module = "lichtung_plot.errors",
    frozen,
    skip_from_py_object
)]
struct PyErrorContext {
    native: ErrorContext,
}

#[pymethods]
impl PyErrorContext {
    #[getter]
    fn frame(&self) -> Option<usize> {
        self.native.frame()
    }

    #[getter]
    fn operation(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .operation()
            .map(|phase| phase_object(py, phase))
            .transpose()
    }
    #[getter]
    fn panel(&self) -> Option<PyPanelPath> {
        self.native
            .panel()
            .cloned()
            .map(|native| PyPanelPath { native })
    }
    #[getter]
    fn layer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .layer()
            .map(|slot| match slot {
                LayerSlot::Primary => {
                    enum_member(py, "lichtung_plot.elements", "LayerSlot", "primary")
                }
                LayerSlot::Added(index) => Ok(index.into_pyobject(py)?.into_any().unbind()),
                _ => Err(PyTypeError::new_err("unsupported native layer slot")),
            })
            .transpose()
    }
    #[getter]
    fn element(&self) -> Option<PyElementRef> {
        self.native
            .element()
            .cloned()
            .map(|native| PyElementRef { native })
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .role()
            .map(|role| enum_member(py, "lichtung_plot.data", "DataRole", role.as_str()))
            .transpose()
    }
    #[getter]
    fn member(&self) -> Option<PyMemberAddress> {
        self.native
            .member()
            .cloned()
            .map(|native| PyMemberAddress { native })
    }
    #[getter]
    fn binding(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        optional_key(py, self.native.binding())
    }
    #[getter]
    fn path(&self) -> Option<std::path::PathBuf> {
        self.native.path().map(std::path::Path::to_path_buf)
    }
    #[getter]
    fn span(&self) -> Option<PyTextSpan> {
        self.native.span().map(|native| PyTextSpan { native })
    }
}

#[pyclass(
    name = "Diagnostic",
    module = "lichtung_plot.errors",
    frozen,
    skip_from_py_object
)]
struct PyDiagnostic {
    native: Diagnostic,
}

fn optional_key(py: Python<'_>, key: Option<&RawKey>) -> PyResult<Option<Py<PyAny>>> {
    key.map(|key| key_object(py, key)).transpose()
}

fn reference_object(py: Python<'_>, reference: &DiagnosticReference) -> PyResult<Py<PyAny>> {
    Ok(match reference {
        DiagnosticReference::Element(native) => Py::new(
            py,
            PyElementRef {
                native: native.clone(),
            },
        )?
        .into_any(),
        DiagnosticReference::Role(native) => Py::new(
            py,
            PyDataRoleRef {
                native: native.clone(),
            },
        )?
        .into_any(),
        DiagnosticReference::Domain(native) => Py::new(
            py,
            PyDataDomainRef {
                native: native.clone(),
            },
        )?
        .into_any(),
        DiagnosticReference::Member { domain, address } => Py::new(
            py,
            PyMemberReference {
                domain: domain
                    .as_ref()
                    .map(|native| {
                        Py::new(
                            py,
                            PyDataDomainRef {
                                native: native.clone(),
                            },
                        )
                    })
                    .transpose()?,
                address: Py::new(
                    py,
                    PyMemberAddress {
                        native: address.clone(),
                    },
                )?,
            },
        )?
        .into_any(),
        _ => {
            return Err(PyTypeError::new_err(
                "unsupported native diagnostic reference",
            ))
        }
    })
}

fn indices(py: Python<'_>, index: &[ExactInteger]) -> PyResult<Py<PyTuple>> {
    let values = index
        .iter()
        .map(|value| integer_object(py, value))
        .collect::<PyResult<Vec<_>>>()?;
    Ok(PyTuple::new(py, values)?.unbind())
}

#[pymethods]
impl PyDiagnostic {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(py, MODULE, "DiagnosticKind", self.native.kind().as_str())
    }
    #[getter]
    fn context(&self) -> PyErrorContext {
        PyErrorContext {
            native: self.native.context().clone(),
        }
    }
    #[getter]
    fn message(&self) -> &str {
        self.native.message()
    }

    #[getter]
    #[expect(
        clippy::too_many_lines,
        reason = "each actual native diagnostic variant produces its one exact immutable record"
    )]
    fn details(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let shape =
            |values: &[usize]| Ok::<_, PyErr>(PyTuple::new(py, values.iter().copied())?.unbind());
        Ok(match self.native.kind() {
            DiagnosticKind::Message => py.None(),
            DiagnosticKind::Parse { syntax, span } => Py::new(
                py,
                PyParse {
                    syntax: syntax.clone(),
                    span: Py::new(py, PyTextSpan { native: *span })?,
                },
            )?
            .into_any(),
            DiagnosticKind::UnknownKey { key } => Py::new(
                py,
                PyUnknownKey {
                    key: optional_key(py, key.as_ref())?,
                },
            )?
            .into_any(),
            DiagnosticKind::IndexOutOfBounds {
                index,
                shape: actual,
            } => Py::new(
                py,
                PyIndexOutOfBounds {
                    index: indices(py, index)?,
                    shape: actual.as_deref().map(shape).transpose()?,
                },
            )?
            .into_any(),
            DiagnosticKind::WrongType { expected, actual } => Py::new(
                py,
                PyWrongType {
                    expected: enum_member(
                        py,
                        "lichtung_plot.data",
                        "DataValueType",
                        expected.as_str(),
                    )?,
                    actual: enum_member(
                        py,
                        "lichtung_plot.data",
                        "DataValueType",
                        actual.as_str(),
                    )?,
                },
            )?
            .into_any(),
            DiagnosticKind::Ambiguous { candidates } => {
                let candidates = candidates
                    .iter()
                    .map(|reference| reference_object(py, reference))
                    .collect::<PyResult<Vec<_>>>()?;
                Py::new(
                    py,
                    PyAmbiguous {
                        candidates: PyTuple::new(py, candidates)?.unbind(),
                    },
                )?
                .into_any()
            }
            DiagnosticKind::InvalidValue { value, constraint } => Py::new(
                py,
                PyInvalidValue {
                    value: optional_key(py, value.as_ref())?,
                    constraint: constraint.clone(),
                },
            )?
            .into_any(),
            DiagnosticKind::ShapeMismatch { expected, actual } => Py::new(
                py,
                PyShapeMismatch {
                    expected: shape(expected)?,
                    actual: shape(actual)?,
                },
            )?
            .into_any(),
            DiagnosticKind::StaleReference { reference, current } => Py::new(
                py,
                PyStaleReference {
                    reference: reference_object(py, reference)?,
                    current: current
                        .as_ref()
                        .map(|reference| reference_object(py, reference))
                        .transpose()?,
                },
            )?
            .into_any(),
            DiagnosticKind::ReentrantOperation { active, attempted } => Py::new(
                py,
                PyReentrantOperation {
                    active: phase_object(py, *active)?,
                    attempted: phase_object(py, *attempted)?,
                },
            )?
            .into_any(),
            DiagnosticKind::NonConvergence {
                algorithm,
                iterations,
                reason,
            } => Py::new(
                py,
                PyNonConvergence {
                    algorithm,
                    iterations: *iterations,
                    reason: convergence_object(py, *reason)?,
                },
            )?
            .into_any(),
            DiagnosticKind::BudgetExceeded {
                resource,
                required,
                limit,
            } => Py::new(
                py,
                PyBudgetExceeded {
                    resource: budget_object(py, *resource)?,
                    required: *required,
                    limit: *limit,
                },
            )?
            .into_any(),
            DiagnosticKind::LayoutConflict { reason } => Py::new(
                py,
                PyLayoutConflict {
                    kind: fit_object(py, reason.kind)?,
                    address: address_segments(py, &reason.address)?,
                    ordinal: reason.ordinal,
                },
            )?
            .into_any(),
            DiagnosticKind::Unrepresentable {
                face_sha256,
                face_index,
                glyph_id,
                paint,
            } => {
                let paint = match paint {
                    GlyphPaint::RasterImage => "raster_image",
                    GlyphPaint::SvgImage => "svg_image",
                    GlyphPaint::ColorLayers => "color_layers",
                    _ => return Err(PyTypeError::new_err("unsupported native glyph paint")),
                };
                Py::new(
                    py,
                    PyUnrepresentable {
                        face_sha256: pyo3::types::PyBytes::new(py, face_sha256).unbind(),
                        face_index: *face_index,
                        glyph_id: *glyph_id,
                        paint: enum_member(py, MODULE, "GlyphPaint", paint)?,
                    },
                )?
                .into_any()
            }
            DiagnosticKind::MissingResource(resource) => {
                let (name, pair_ordinal, scalar, requested) = match resource {
                    MissingResource::FontFamily {
                        pair_ordinal,
                        requested,
                    } => ("font_family", *pair_ordinal, None, requested),
                    MissingResource::FontGlyph {
                        pair_ordinal,
                        scalar,
                        requested,
                    } => ("font_glyph", *pair_ordinal, Some(*scalar), requested),
                    _ => return Err(PyTypeError::new_err("unsupported native resource")),
                };
                Py::new(
                    py,
                    PyMissingResource {
                        kind: enum_member(py, MODULE, "ResourceKind", name)?,
                        pair_ordinal,
                        scalar,
                        requested: requested
                            .as_ref()
                            .map(|stack| {
                                PyTuple::new(
                                    py,
                                    stack
                                        .families()
                                        .iter()
                                        .map(lichtung_plot::text::FontFamily::selection),
                                )
                                .map(Bound::unbind)
                            })
                            .transpose()?,
                    },
                )?
                .into_any()
            }
            _ => return Err(PyTypeError::new_err("unsupported native diagnostic")),
        })
    }
}

pub(crate) fn into_python_error(error: Error) -> PyErr {
    Python::attach(|py| match error_object(py, error) {
        Ok(error) | Err(error) => error,
    })
}

fn error_object(py: Python<'_>, error: Error) -> PyResult<PyErr> {
    match error {
        Error::Io(error) => {
            if let Some(code) = error.raw_os_error() {
                // Python derives the appropriate OSError subclass from errno
                // (or from the original Win32 error code on Windows).
                #[cfg(not(windows))]
                let exception = PyOSError::new_err((code, error.to_string()));
                #[cfg(windows)]
                let exception =
                    PyOSError::new_err((0, error.to_string(), Option::<String>::None, code));
                Ok(exception)
            } else {
                // PyO3 retains a wrapped original Python exception unchanged.
                Ok(error.into())
            }
        }
        Error::InputIo {
            context,
            path,
            source,
        } => {
            let error = error_object(py, Error::Io(source))?;
            let instance = error.value(py);
            instance.setattr("filename", path)?;
            instance.setattr("recipe_context", context)?;
            Ok(error)
        }
        Error::Data(diagnostic) => diagnostic_error(py, diagnostic, true),
        Error::Render(diagnostic) => diagnostic_error(py, diagnostic, false),
        Error::Cancelled => Ok(PyErr::from_value(
            PyModule::import(py, MODULE)?
                .getattr("CancelledError")?
                .call1(("operation cancelled",))?,
        )),
        Error::Operation(failure) => {
            let message = failure.to_string();
            let phase = phase_object(py, failure.phase())?;
            let effect = effect_object(py, failure.effect())?;
            let context = PyErrorContext {
                native: failure.context().clone(),
            };
            let (cause, cleanup) = failure.into_causes();
            // On older CPython the traceback is separate from the exception
            // value. Transfer both when nesting either error in OperationError.
            let cause = error_object(py, cause)?.into_value(py);
            let cleanup = cleanup.map(|error| {
                error_object(py, error)
                    .unwrap_or_else(|error| error)
                    .into_value(py)
            });
            Ok(PyErr::from_value(
                PyModule::import(py, MODULE)?
                    .getattr("OperationError")?
                    .call1((message, phase, effect, context, cause, cleanup))?,
            ))
        }
        _ => diagnostic_error(py, error.to_string().into(), false),
    }
}

fn diagnostic_error(py: Python<'_>, diagnostic: Diagnostic, data: bool) -> PyResult<PyErr> {
    let inspection = diagnostic.context().operation() == Some(OperationPhase::Check);
    let message = diagnostic.message().to_owned();
    let (error, field) = match diagnostic.kind() {
        DiagnosticKind::UnknownKey { key }
            if data
                && (key.is_some()
                    || ((inspection
                        || diagnostic.context().operation() == Some(OperationPhase::Bind))
                        && diagnostic.context().role().is_some())) =>
        {
            let key = if let Some(key) = key {
                key_object(py, key)?
            } else {
                diagnostic
                    .context()
                    .role()
                    .expect("actual role lookup")
                    .as_str()
                    .into_pyobject(py)?
                    .into_any()
                    .unbind()
            };
            (PyKeyError::new_err((key,)), "diagnostic")
        }
        DiagnosticKind::IndexOutOfBounds { .. } if data => {
            (PyIndexError::new_err(message), "diagnostic")
        }
        DiagnosticKind::WrongType { .. } if data && inspection => {
            (PyTypeError::new_err(message), "diagnostic")
        }
        _ if data => (crate::DataError::new_err(message), "_diagnostic"),
        _ => (crate::RenderError::new_err(message), "_diagnostic"),
    };
    error
        .value(py)
        .setattr(field, PyDiagnostic { native: diagnostic })?;
    Ok(error)
}

#[pyfunction]
fn exception_diagnostic(error: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    match error.getattr("_diagnostic") {
        Ok(value) => Ok(value.unbind()),
        Err(missing)
            if missing.is_instance_of::<pyo3::exceptions::PyAttributeError>(error.py()) =>
        {
            Ok(error.py().None())
        }
        Err(other) => Err(other),
    }
}

fn effect_object(py: Python<'_>, effect: &OperationEffect) -> PyResult<Py<PyAny>> {
    Ok(match effect {
        OperationEffect::Unchanged => Py::new(py, PyUnchanged {})?.into_any(),
        OperationEffect::StreamPrefix {
            confirmed_bytes,
            may_have_more,
        } => Py::new(
            py,
            PyStreamPrefix {
                confirmed_bytes: *confirmed_bytes,
                may_have_more: *may_have_more,
            },
        )?
        .into_any(),
        OperationEffect::PixelTargetIndeterminate => {
            Py::new(py, PyPixelTargetIndeterminate {})?.into_any()
        }
        OperationEffect::SequencePartial {
            installed,
            failed_index,
            failed_path,
        } => Py::new(
            py,
            PySequencePartial {
                installed: PyTuple::new(py, installed.iter())?.unbind(),
                failed_index: *failed_index,
                failed_path: failed_path.clone(),
            },
        )?
        .into_any(),
        OperationEffect::DevicePartial {
            completed_pages,
            active_page,
        } => Py::new(
            py,
            PyDevicePartial {
                completed_pages: *completed_pages,
                active_page: *active_page,
            },
        )?
        .into_any(),
        _ => return Err(PyTypeError::new_err("unsupported native operation effect")),
    })
}

pub(crate) fn index_failure(
    index: Vec<ExactInteger>,
    shape: Option<Vec<usize>>,
    phase: OperationPhase,
    message: &str,
) -> PyErr {
    crate::native_error(Error::Data(
        Diagnostic::new(DiagnosticKind::IndexOutOfBounds { index, shape }, message)
            .with_context(ErrorContext::new().with_operation(phase)),
    ))
}

pub(crate) fn index_error(value: &Bound<'_, PyAny>, shape: Vec<usize>) -> PyErr {
    let index = match crate::values::data::exact_integer(value) {
        Ok(value) => value,
        Err(error) => return error,
    };
    index_failure(
        vec![index],
        Some(shape),
        OperationPhase::Check,
        "value index out of bounds",
    )
}

pub(crate) fn key_error(value: &Bound<'_, PyAny>, phase: OperationPhase, message: &str) -> PyErr {
    let key = match crate::values::data::capture_key(value) {
        Ok(key) => key,
        Err(error) => return error,
    };
    crate::native_error(Error::Data(
        Diagnostic::new(DiagnosticKind::UnknownKey { key: Some(key) }, message)
            .with_context(ErrorContext::new().with_operation(phase)),
    ))
}

pub(crate) fn shape_error(
    expected: Vec<usize>,
    actual: Vec<usize>,
    message: impl Into<String>,
) -> PyErr {
    crate::native_error(Error::Data(
        Diagnostic::new(DiagnosticKind::ShapeMismatch { expected, actual }, message)
            .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
    ))
}

fn phase_object(py: Python<'_>, value: OperationPhase) -> PyResult<Py<PyAny>> {
    let name = match value {
        OperationPhase::Bind => "bind",
        OperationPhase::Check => "check",
        OperationPhase::Prepare => "prepare",
        OperationPhase::Layout => "layout",
        OperationPhase::Freeze => "freeze",
        OperationPhase::Begin => "begin",
        OperationPhase::Write => "write",
        OperationPhase::EndPage => "end_page",
        OperationPhase::Finish => "finish",
        OperationPhase::Install => "install",
        OperationPhase::Publish => "publish",
        OperationPhase::Present => "present",
        _ => return Err(PyTypeError::new_err("unsupported native OperationPhase")),
    };
    enum_member(py, MODULE, "OperationPhase", name)
}

fn budget_object(py: Python<'_>, value: BudgetResource) -> PyResult<Py<PyAny>> {
    let name = match value {
        BudgetResource::LayoutRounds => "layout_rounds",
        BudgetResource::Bytes => "bytes",
        BudgetResource::Pixels => "pixels",
        BudgetResource::RasterDimension => "raster_dimension",
        BudgetResource::RasterDashes => "raster_dashes",
        BudgetResource::FunctionEvaluations => "function_evaluations",
        _ => return Err(PyTypeError::new_err("unsupported native BudgetResource")),
    };
    enum_member(py, MODULE, "BudgetResource", name)
}

fn convergence_object(py: Python<'_>, value: NonConvergenceReason) -> PyResult<Py<PyAny>> {
    let name = match value {
        NonConvergenceReason::Cycle => "cycle",
        NonConvergenceReason::IterationLimit => "iteration_limit",
        _ => {
            return Err(PyTypeError::new_err(
                "unsupported native NonConvergenceReason",
            ))
        }
    };
    enum_member(py, MODULE, "NonConvergenceReason", name)
}

fn address_object(py: Python<'_>, value: AddressRole) -> PyResult<Py<PyAny>> {
    let name = match value {
        AddressRole::Root => "root",
        AddressRole::RootTitle => "root_title",
        AddressRole::RootSubtitle => "root_subtitle",
        AddressRole::RootBody => "root_body",
        AddressRole::RootCaption => "root_caption",
        AddressRole::PlotBody => "plot_body",
        AddressRole::CanvasBody => "canvas_body",
        AddressRole::CanvasGrid => "canvas_grid",
        AddressRole::FacetGrid => "facet_grid",
        AddressRole::CanvasSharedLegend => "canvas_shared_legend",
        AddressRole::CanvasHeader => "canvas_header",
        AddressRole::CanvasRowTitle => "canvas_row_title",
        AddressRole::CanvasRangeGroup => "canvas_range_group",
        AddressRole::CanvasCell => "canvas_cell",
        AddressRole::CanvasFreePanel => "canvas_free_panel",
        AddressRole::FacetHeader => "facet_header",
        AddressRole::FacetRowTitle => "facet_row_title",
        AddressRole::FacetRangeGroup => "facet_range_group",
        AddressRole::FacetCell => "facet_cell",
        AddressRole::DataPanel => "data_panel",
        AddressRole::PanelInterior => "panel_interior",
        AddressRole::SpecializedInterior => "specialized_interior",
        AddressRole::MarkLayer => "mark_layer",
        AddressRole::MarkItem => "mark_item",
        AddressRole::HeatmapCell => "heatmap_cell",
        AddressRole::HeatmapMergedRow => "heatmap_merged_row",
        AddressRole::HeatmapValueLabel => "heatmap_value_label",
        AddressRole::HeatmapHighlight => "heatmap_highlight",
        AddressRole::BeeswarmCategory => "beeswarm_category",
        AddressRole::BeeswarmPoint => "beeswarm_point",
        AddressRole::MarginalCentral => "marginal_central",
        AddressRole::MarginalTop => "marginal_top",
        AddressRole::MarginalRight => "marginal_right",
        AddressRole::MatrixCell => "matrix_cell",
        AddressRole::MatrixMark => "matrix_mark",
        AddressRole::CategoricalCategory => "categorical_category",
        AddressRole::CategoricalSeriesSlot => "categorical_series_slot",
        AddressRole::CategoricalBodyMark => "categorical_body_mark",
        AddressRole::CategoricalInterval => "categorical_interval",
        AddressRole::CategoricalValueLabel => "categorical_value_label",
        AddressRole::WaterfallBar => "waterfall_bar",
        AddressRole::WaterfallConnector => "waterfall_connector",
        AddressRole::WaterfallBaseLabel => "waterfall_base_label",
        AddressRole::WaterfallTerminalLabel => "waterfall_terminal_label",
        AddressRole::StageFunnelLabel => "stage_funnel_label",
        AddressRole::LegendSection => "legend_section",
        AddressRole::LegendTitle => "legend_title",
        AddressRole::LegendEntry => "legend_entry",
        AddressRole::LegendKey => "legend_key",
        AddressRole::LegendLabel => "legend_label",
        AddressRole::GuideTitle => "guide_title",
        AddressRole::GuideGradient => "guide_gradient",
        AddressRole::GuideLabel => "guide_label",
        AddressRole::GuideMissingBlock => "guide_missing_block",
        AddressRole::Surface => "surface",
        AddressRole::TextPanelContent => "text_panel_content",
        AddressRole::TextPanelTitle => "text_panel_title",
        AddressRole::TextPanelBody => "text_panel_body",
        AddressRole::InsideGuide => "inside_guide",
        AddressRole::Annotation => "annotation",
        AddressRole::AnnotationTarget => "annotation_target",
        AddressRole::OtherOverlay => "other_overlay",
        AddressRole::AxisTop => "axis_top",
        AddressRole::AxisRight => "axis_right",
        AddressRole::AxisBottom => "axis_bottom",
        AddressRole::AxisLeft => "axis_left",
        AddressRole::AxisTitle => "axis_title",
        AddressRole::OutsideGuideTop => "outside_guide_top",
        AddressRole::OutsideGuideRight => "outside_guide_right",
        AddressRole::OutsideGuideBottom => "outside_guide_bottom",
        AddressRole::OutsideGuideLeft => "outside_guide_left",
        AddressRole::OutsideGuideAuto => "outside_guide_auto",
        AddressRole::PreferenceMetric => "preference_metric",
        AddressRole::Text => "text",
        AddressRole::Glyph => "glyph",
        AddressRole::ComponentChild => "component_child",
        _ => return Err(PyTypeError::new_err("unsupported native AddressRole")),
    };
    enum_member(py, MODULE, "AddressRole", name)
}

pub(crate) fn address_segments(
    py: Python<'_>,
    address: &lichtung_plot::errors::ComponentAddress,
) -> PyResult<Py<PyTuple>> {
    let parts = address
        .segments()
        .map(|segment| {
            Py::new(
                py,
                PyAddressSegment {
                    role: address_object(py, segment.role)?,
                    slot_index: segment.slot_index,
                },
            )
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(PyTuple::new(py, parts)?.unbind())
}

pub(crate) fn fit_object(py: Python<'_>, value: FitKind) -> PyResult<Py<PyAny>> {
    let name = match value {
        FitKind::Constraint => "constraint",
        FitKind::Text => "text",
        FitKind::Tick => "tick",
        FitKind::LegendOrGuide => "legend_or_guide",
        FitKind::TrackOrResidual => "track_or_residual",
        FitKind::OverlayCollision => "overlay_collision",
        FitKind::SpecializedGeometry => "specialized_geometry",
        FitKind::AssignedChild => "assigned_child",
        _ => return Err(PyTypeError::new_err("unsupported native FitKind")),
    };
    enum_member(py, MODULE, "FitKind", name)
}

pub(crate) fn parse_fit_kind(value: &Bound<'_, PyAny>) -> PyResult<FitKind> {
    let py = value.py();
    let enum_cls = py.import(MODULE)?.getattr("FitKind")?;
    if !value.is_instance(&enum_cls)? {
        return Err(PyTypeError::new_err(
            "fit kind must be a FitKind enum member",
        ));
    }
    let raw = value.getattr("value")?.extract::<String>()?;
    match raw.as_str() {
        "constraint" => Ok(FitKind::Constraint),
        "text" => Ok(FitKind::Text),
        "tick" => Ok(FitKind::Tick),
        "legend_or_guide" => Ok(FitKind::LegendOrGuide),
        "track_or_residual" => Ok(FitKind::TrackOrResidual),
        "overlay_collision" => Ok(FitKind::OverlayCollision),
        "specialized_geometry" => Ok(FitKind::SpecializedGeometry),
        "assigned_child" => Ok(FitKind::AssignedChild),
        other => Err(PyTypeError::new_err(format!(
            "unsupported FitKind member {other:?}"
        ))),
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    let getter = wrap_pyfunction!(exception_diagnostic, module)?;
    let property = PyModule::import(py, "builtins")?
        .getattr("property")?
        .call1((getter,))?;
    py.get_type::<crate::DataError>()
        .setattr("diagnostic", &property)?;
    py.get_type::<crate::RenderError>()
        .setattr("diagnostic", &property)?;
    module.add_class::<PyParse>()?;
    module.add_class::<PyUnknownKey>()?;
    module.add_class::<PyIndexOutOfBounds>()?;
    module.add_class::<PyWrongType>()?;
    module.add_class::<PyAmbiguous>()?;
    module.add_class::<PyInvalidValue>()?;
    module.add_class::<PyShapeMismatch>()?;
    module.add_class::<PyStaleReference>()?;
    module.add_class::<PyReentrantOperation>()?;
    module.add_class::<PyNonConvergence>()?;
    module.add_class::<PyBudgetExceeded>()?;
    module.add_class::<PyLayoutConflict>()?;
    module.add_class::<PyMissingResource>()?;
    module.add_class::<PyUnrepresentable>()?;
    module.add_class::<PyAddressSegment>()?;
    module.add_class::<PyMemberReference>()?;
    module.add_class::<PyUnchanged>()?;
    module.add_class::<PyStreamPrefix>()?;
    module.add_class::<PyPixelTargetIndeterminate>()?;
    module.add_class::<PySequencePartial>()?;
    module.add_class::<PyDevicePartial>()?;
    module.add_class::<PyTextSpan>()?;
    module.add_class::<PyErrorContext>()?;
    module.add_class::<PyDiagnostic>()?;
    Ok(())
}
