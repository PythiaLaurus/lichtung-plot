//! Independent axes use the same native policies as Plot.axis_in.

use lichtung_plot::coordinates::{Axis, AxisOptions, MajorTicks};
use lichtung_plot::layout::PanelContent;
use pyo3::exceptions::{PyMemoryError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

mod bands;
mod categories;

use self::categories::PyCategoryLabelSelection;
use super::coords::{extract_axis_ref, PyAxisRef};
use super::scale::PyAxisScale;
use super::{
    is_omitted, omitted, tick_policy_object, PyAxisInterval, PyMinorTicks, PyNumericFormat, PyText,
    PyTickGeneration, PyTimeTicks,
};
use crate::callbacks::{self, CallbackRoots};
use crate::values::{
    data::{
        access::{axis_object, panel_selector, PyPanelPath},
        axis_value_object, capture_key, key_tuple, key_values_object,
    },
    object_model::{extract_axis_options, measured_window},
    units::{PyEquivalency, PyUnit, PyUnitTarget},
    PyLabels,
};
use crate::{input, native_error};
pub(crate) use bands::{PyGridLines, PyTicks};

/// Keep policies separate: reading back a locator must not pin a formatter.
#[derive(Default)]
pub(crate) struct AxisRoots {
    pub(crate) scale: CallbackRoots,
    pub(crate) generation: CallbackRoots,
    pub(crate) format: CallbackRoots,
    pub(crate) minor: CallbackRoots,
}

impl AxisRoots {
    pub(crate) fn groups(&self) -> [&CallbackRoots; 4] {
        [&self.scale, &self.generation, &self.format, &self.minor]
    }

    fn check_live(&self, py: Python<'_>) -> PyResult<()> {
        for group in self.groups() {
            callbacks::ensure_live(py, group)?;
        }
        Ok(())
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            scale: policy_roots(py, &self.scale)?,
            generation: policy_roots(py, &self.generation)?,
            format: policy_roots(py, &self.format)?,
            minor: policy_roots(py, &self.minor)?,
        })
    }

    pub(crate) fn clone_refs(&self, py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            scale: callbacks::clone_roots(py, &self.scale)?,
            generation: callbacks::clone_roots(py, &self.generation)?,
            format: callbacks::clone_roots(py, &self.format)?,
            minor: callbacks::clone_roots(py, &self.minor)?,
        })
    }

    pub(super) fn pinned_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self
            .groups()
            .into_iter()
            .try_fold(0_usize, |count, group| {
                count
                    .checked_add(group.len())
                    .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
            })?;
        let mut roots = Vec::new();
        roots
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for group in self.groups() {
            callbacks::ensure_live(py, group)?;
            for root in group {
                roots.push(root.clone_ref(py));
            }
        }
        Ok(roots)
    }
}

fn policy_roots(py: Python<'_>, roots: &CallbackRoots) -> PyResult<CallbackRoots> {
    callbacks::ensure_live(py, roots)?;
    callbacks::clone_roots(py, roots)
}

/// A numeric, temporal or categorical ruler with its own domain, for placement in a Canvas grid.
#[pyclass(name = "Axis", module = "lichtung_plot.coordinates", frozen, weakref)]
pub(crate) struct PyAxis {
    native: Axis,
    roots: AxisRoots,
}

impl PyAxis {
    pub(crate) fn from_parts(native: Axis, roots: AxisRoots) -> Self {
        Self { native, roots }
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let content = PanelContent::try_from(&self.native).map_err(native_error)?;
        Ok((content, self.roots.pinned_roots(py)?))
    }

    pub(crate) fn composition_snapshot(&self, py: Python<'_>) -> PyResult<(Axis, CallbackRoots)> {
        let roots = self.roots.pinned_roots(py)?;
        Ok((self.native.clone(), roots))
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Axis, AxisRoots)> {
        Ok((self.native.clone(), self.roots.snapshot(py)?))
    }
}

// Generate real keyword signatures for all four native constructors.
macro_rules! axis_factories {
    ($($side:ident),+) => {
        #[pymethods]
        impl PyAxis {
            $(
                /// Capture category bands, quantitative values, or explicit limits.
                #[staticmethod]
                #[pyo3(signature = (*, window=None, values=None, scale=None, reversed=None, major=None, ticks=None,
                    minor=None, minor_ticks=None, breaks=None, format=None, minor_format=omitted(),
                    title=None, visible=None, unit=None, target_unit=None, equivalency=None, category_order=None,
                    category_label=None, category_labels=None, labels=None))]
                #[allow(clippy::too_many_arguments, reason = "shared axis_in keywords")]
                fn $side(
                    py: Python<'_>,
                    window: Option<&Bound<'_, PyTuple>>,
                    values: Option<&Bound<'_, PyAny>>,
                    scale: Option<&Bound<'_, PyAny>>,
                    reversed: Option<bool>,
                    major: Option<&Bound<'_, PyAny>>,
                    ticks: Option<&Bound<'_, PyAny>>,
                    minor: Option<&Bound<'_, PyAny>>,
                    minor_ticks: Option<&Bound<'_, PyAny>>,
                    breaks: Option<&Bound<'_, PyAny>>,
                    format: Option<&Bound<'_, PyAny>>,
                    minor_format: Py<PyAny>,
                    title: Option<&Bound<'_, PyAny>>,
                    visible: Option<bool>,
                    unit: Option<&Bound<'_, PyAny>>,
                    target_unit: Option<&Bound<'_, PyAny>>,
                    equivalency: Option<&PyEquivalency>,
                    category_order: Option<&Bound<'_, PyAny>>,
                    category_label: Option<&Bound<'_, PyAny>>,
                    category_labels: Option<&PyCategoryLabelSelection>,
                    labels: Option<&PyLabels>,
                ) -> PyResult<Self> {
                    // Values train the native axis; only an additional window is an options edit.
                    let (axis, limits) = match (values, window) {
                        (Some(values), window) => (
                            Axis::$side(input::direct_axis(values)?),
                            window.map(Bound::as_any),
                        ),
                        (None, Some(window)) => (Axis::$side(measured_window(window)?), None),
                        (None, None) => return Err(PyTypeError::new_err(
                            "Axis requires values or a window",
                        )),
                    };
                    let mut axis = categories::apply(
                        axis.map_err(native_error)?, category_order, category_label, category_labels, labels,
                    )?;
                    if major.is_some() && ticks.is_some() {
                        return Err(PyValueError::new_err("pass at most one of `major` or `ticks`"));
                    }
                    let policy = match major.or(ticks) {
                        Some(value) if value.is_instance_of::<PyString>() => Some(value),
                        Some(value) if major.is_some() && (value.is_instance_of::<PyTickGeneration>()
                            || value.is_instance_of::<PyTimeTicks>()) => Some(value),
                        Some(value) => {
                            // Unlike axis_in, independent axes retain rich labels.
                            axis = axis.major(MajorTicks::exact(input::display_ticks(value)?));
                            None
                        }
                        None => None,
                    };
                    let minor_format = &minor_format.into_bound(py);
                    let (options, roots) = extract_axis_options(
                        limits, scale, reversed, policy, None, minor, minor_ticks, breaks,
                        format, false, (!is_omitted(minor_format)).then_some(minor_format),
                        minor_format.is_none(), title, visible, unit, target_unit, equivalency, (false, false), None, false,
                    )?;
                    Ok(Self { native: axis.options(options), roots })
                }
            )+

            /// Borrow one placed Plot's effective axis in a Canvas panel.
            #[staticmethod]
            fn from_panel(path: &Bound<'_, PyAny>, axis: &Bound<'_, PyAny>) -> PyResult<Self> {
                Ok(Self {
                    native: Axis::from_panel(panel_selector(path)?, extract_axis_ref(axis)?),
                    roots: AxisRoots::default(),
                })
            }

            /// Read the declared panel source and axis reference, or None for a standalone axis.
            fn get_source(&self, py: Python<'_>) -> PyResult<Option<(Py<PyPanelPath>, PyAxisRef)>> {
                self.native
                    .get_source()
                    .map(|(path, axis)| {
                        Ok((
                            Py::new(py, PyPanelPath { native: path.clone() })?,
                            PyAxisRef { native: axis.clone() },
                        ))
                    })
                    .transpose()
            }

            #[getter]
            fn side(&self) -> &'static str {
                self.native.side().as_str()
            }

            /// Original values, including nulls and source metadata, or None for a window alone.
            fn get_values(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
                self.native.get_values().map(|values| {
                    if let Some(column) = values.get_category() {
                        return key_values_object(py, &column.key_values());
                    }
                    axis_object(py, values)
                }).transpose()
            }

            /// Original keys in tick order, before visual reversal, or None for a continuous axis.
            fn get_category_keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
                self.native.get_category_keys().map(|keys| key_tuple(py, keys)).transpose()
            }

            /// Read the authored override, without resolving automatic displays.
            fn get_category_label(&self, key: &Bound<'_, PyAny>) -> PyResult<Option<PyText>> {
                Ok(self.native.get_category_label(&capture_key(key)?).map(PyText::from))
            }

            /// Read the immutable declaration, before tick selection and layout.
            fn get_options(&self, py: Python<'_>) -> PyResult<PyAxisOptions> {
                Ok(PyAxisOptions { options: self.native.get_options().clone(), roots: self.roots.snapshot(py)? })
            }

            /// Return a new declaration with tick labels requested or hidden.
            fn show_labels(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
                let (native, roots) = self.snapshot(py)?;
                Ok(Self {
                    native: native.show_labels(visible),
                    roots,
                })
            }

            /// Whether tick labels are requested, before whole-axis visibility.
            #[getter]
            fn labels_visible(&self) -> bool {
                self.native.labels_visible()
            }

            /// Return a new declaration with tick strokes requested or hidden.
            fn show_ticks(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
                let (native, roots) = self.snapshot(py)?;
                Ok(Self {
                    native: native.show_ticks(visible),
                    roots,
                })
            }

            /// Whether tick strokes are requested, before whole-axis visibility.
            #[getter]
            fn ticks_visible(&self) -> bool {
                self.native.ticks_visible()
            }

            /// Return a new declaration with the spine and break marks requested or hidden.
            fn show_spine(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
                let (native, roots) = self.snapshot(py)?;
                Ok(Self {
                    native: native.show_spine(visible),
                    roots,
                })
            }

            /// Whether the spine and break marks are requested, before whole-axis visibility.
            #[getter]
            fn spine_visible(&self) -> bool {
                self.native.spine_visible()
            }

            /// Return a new declaration with the title requested or hidden.
            fn show_title(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
                let (native, roots) = self.snapshot(py)?;
                Ok(Self {
                    native: native.show_title(visible),
                    roots,
                })
            }

            /// Whether the title is requested, before whole-axis visibility.
            #[getter]
            fn title_visible(&self) -> bool {
                self.native.title_visible()
            }

            #[allow(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
            fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
                for root in self.roots.groups().into_iter().flatten() {
                    visit.call(root)?;
                }
                Ok(())
            }
        }
    };
}

axis_factories!(bottom, top, left, right);

/// Read-only view of the native declaration. No generated positions or fitted text.
#[pyclass(name = "AxisOptions", module = "lichtung_plot.coordinates", frozen)]
pub(super) struct PyAxisOptions {
    pub(super) options: AxisOptions,
    pub(super) roots: AxisRoots,
}

impl PyAxisOptions {
    fn native(&self) -> &AxisOptions {
        &self.options
    }
}

type PhysicalLimits = ((f64, Option<PyUnit>), (f64, Option<PyUnit>));

#[pymethods]
impl PyAxisOptions {
    #[new]
    #[expect(
        clippy::too_many_arguments,
        reason = "same declaration keywords as axis_in"
    )]
    #[pyo3(signature = (*, window=None, scale=None, reversed=None, major=None, ticks=None, minor=None, minor_ticks=None,
        breaks=None, format=None, minor_format=None, title=None, visible=None, unit=None, target_unit=None, equivalency=None, result_unit=None))]
    fn new(
        window: Option<&Bound<'_, PyAny>>,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<bool>,
        major: Option<&Bound<'_, PyAny>>,
        ticks: Option<&Bound<'_, PyAny>>,
        minor: Option<&Bound<'_, PyAny>>,
        minor_ticks: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        minor_format: Option<&Bound<'_, PyAny>>,
        title: Option<&Bound<'_, PyAny>>,
        visible: Option<bool>,
        unit: Option<&Bound<'_, PyAny>>,
        target_unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
        result_unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (options, roots) = extract_axis_options(
            window,
            scale,
            reversed,
            major,
            ticks,
            minor,
            minor_ticks,
            breaks,
            format,
            false,
            minor_format,
            false,
            title,
            visible,
            unit,
            target_unit,
            equivalency,
            (false, false),
            result_unit,
            false,
        )?;
        Ok(Self { options, roots })
    }

    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native().get_unit().map(Into::into)
    }

    #[getter]
    fn unit_declaration(&self) -> Option<&str> {
        self.native().get_unit_declaration()
    }

    #[getter]
    fn target_unit(&self) -> Option<PyUnitTarget> {
        self.native().get_target_unit().map(Into::into)
    }

    #[getter]
    fn equivalency(&self) -> Option<PyEquivalency> {
        self.native().get_equivalency().map(PyEquivalency)
    }

    #[getter]
    fn physical_limits(&self) -> Option<PhysicalLimits> {
        self.native()
            .get_physical_limits()
            .map(|[(lo, a), (hi, b)]| ((lo, a.map(Into::into)), (hi, b.map(Into::into))))
    }

    #[getter]
    fn window(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        self.native()
            .get_axis_limits()
            .map(|(lo, hi)| Ok((axis_value_object(py, &lo)?, axis_value_object(py, &hi)?)))
            .transpose()
    }

    #[getter]
    fn scale(&self, py: Python<'_>) -> PyResult<PyAxisScale> {
        Ok(PyAxisScale::from_parts(
            self.native().scale.clone(),
            policy_roots(py, &self.roots.scale)?,
        ))
    }

    #[getter]
    fn reversed(&self) -> bool {
        self.native().reversed
    }

    #[getter]
    fn breaks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native()
                .breaks
                .iter()
                .copied()
                .map(|native| PyAxisInterval { native }),
        )
    }

    /// Explicit positions and full Text labels in declaration order, or None.
    #[getter]
    fn exact_ticks<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native()
            .get_major()
            .map(|ticks| {
                let pairs = ticks
                    .into_iter()
                    .map(|(pos, native)| Ok((axis_value_object(py, &pos)?, PyText { native })))
                    .collect::<PyResult<Vec<_>>>()?;
                PyTuple::new(py, pairs)
            })
            .transpose()
    }

    #[getter]
    fn generation(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        tick_policy_object(
            py,
            self.native().get_tick_generation(),
            policy_roots(py, &self.roots.generation)?,
        )
    }

    #[getter]
    fn format(&self, py: Python<'_>) -> PyResult<Option<PyNumericFormat>> {
        self.native()
            .format
            .as_deref()
            .map(|fmt| {
                Ok(PyNumericFormat::from_parts(
                    fmt.clone(),
                    policy_roots(py, &self.roots.format)?,
                ))
            })
            .transpose()
    }

    #[getter]
    fn minor_ticks(&self, py: Python<'_>) -> PyResult<PyMinorTicks> {
        Ok(PyMinorTicks::from_parts(
            self.native().minor_ticks.clone(),
            policy_roots(py, &self.roots.minor)?,
        ))
    }

    #[getter]
    fn title(&self) -> Option<PyText> {
        self.native().label.clone().map(|native| PyText { native })
    }

    #[getter]
    fn visible(&self) -> bool {
        self.native().visible
    }

    #[getter]
    fn result_unit(&self) -> Option<PyUnit> {
        self.native().get_result_unit().map(Into::into)
    }

    #[expect(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self.roots.groups().into_iter().flatten() {
            visit.call(root)?;
        }
        Ok(())
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCategoryLabelSelection>()?;
    module.add_class::<PyAxis>()?;
    module.add_class::<PyTicks>()?;
    module.add_class::<PyGridLines>()?;
    module.add_class::<PyAxisOptions>()
}
