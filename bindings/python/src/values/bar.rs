#![allow(clippy::trivially_copy_pass_by_ref)]
//! Native bar width, baseline and spacing values read and authored in Python.

use lichtung_plot as core;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use crate::input::bar_controls;
use crate::native_error;
use crate::values::data::{enum_member, enum_value};

pub(crate) fn quantity_object(
    py: Python<'_>,
    values: &core::data::QuantityValues,
) -> PyResult<Py<PyAny>> {
    use core::data::QuantityValues;
    match values {
        QuantityValues::Scalar(value) => crate::values::data::axis_value_object(py, value),
        QuantityValues::Vector(axis) => crate::values::data::access::axis_object(py, axis),
        QuantityValues::Matrix(array) => Ok(Py::new(
            py,
            crate::values::data::PyNdArray {
                native: array.clone(),
            },
        )?
        .into_any()),
        QuantityValues::Keyed(cells) => Ok(Py::new(
            py,
            crate::input::PyCellValues {
                native: cells.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported bar quantity")),
    }
}

fn width_unit_name(unit: core::plots::WidthUnit) -> &'static str {
    unit.name()
}

fn gap_unit_name(unit: core::plots::GapUnit) -> &'static str {
    unit.name()
}

fn parse_width_unit(value: &Bound<'_, PyAny>) -> PyResult<core::plots::WidthUnit> {
    let unit = if let Ok(unit) = value.extract::<PyRef<'_, PyBarWidthUnit>>() {
        unit.native
    } else {
        match enum_value(value, "lichtung_plot.plots", "WidthUnit")?.as_str() {
            "slot" => core::plots::WidthUnit::Slot,
            "data" => core::plots::WidthUnit::Data,
            "duration" => core::plots::WidthUnit::Duration,
            "px" => core::plots::WidthUnit::Px,
            _ => return Err(PyTypeError::new_err("unsupported WidthUnit")),
        }
    };
    Ok(unit)
}

fn parse_gap_unit(value: &Bound<'_, PyAny>) -> PyResult<core::plots::GapUnit> {
    let unit = if let Ok(unit) = value.extract::<PyRef<'_, PyBarGapUnit>>() {
        unit.native
    } else {
        match enum_value(value, "lichtung_plot.plots", "GapUnit")?.as_str() {
            "fraction" => core::plots::GapUnit::Fraction,
            "data" => core::plots::GapUnit::Data,
            "duration" => core::plots::GapUnit::Duration,
            "px" => core::plots::GapUnit::Px,
            _ => return Err(PyTypeError::new_err("unsupported GapUnit")),
        }
    };
    Ok(unit)
}

#[pyclass(
    name = "WidthUnit",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PyBarWidthUnit {
    pub(crate) native: core::plots::WidthUnit,
}

#[pymethods]
impl PyBarWidthUnit {
    #[getter]
    fn value(&self) -> &'static str {
        width_unit_name(self.native)
    }
    fn __str__(&self) -> &'static str {
        width_unit_name(self.native)
    }
    fn __repr__(&self) -> String {
        format!(
            "WidthUnit.{}",
            width_unit_name(self.native).to_ascii_uppercase()
        )
    }
}

#[pyclass(
    name = "GapUnit",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PyBarGapUnit {
    pub(crate) native: core::plots::GapUnit,
}

#[pymethods]
impl PyBarGapUnit {
    #[getter]
    fn value(&self) -> &'static str {
        gap_unit_name(self.native)
    }
    fn __str__(&self) -> &'static str {
        gap_unit_name(self.native)
    }
    fn __repr__(&self) -> String {
        format!(
            "GapUnit.{}",
            gap_unit_name(self.native).to_ascii_uppercase()
        )
    }
}

#[pyclass(
    name = "MarkWidth",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyMarkWidth {
    pub(crate) native: core::plots::MarkWidth,
}

#[pymethods]
impl PyMarkWidth {
    #[staticmethod]
    fn slot(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "slot width")?;
        Ok(Self {
            native: core::plots::MarkWidth::slot(values).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn data(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "data width")?;
        Ok(Self {
            native: core::plots::MarkWidth::data(values).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn duration(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "duration width")?;
        Ok(Self {
            native: core::plots::MarkWidth::duration(values).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn px(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "px width")?;
        Ok(Self {
            native: core::plots::MarkWidth::px(values).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn from_unit(unit: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let unit = parse_width_unit(unit)?;
        let values = bar_controls::direct_quantity(value, "width")?;
        let native = match unit {
            core::plots::WidthUnit::Slot => core::plots::MarkWidth::slot(values),
            core::plots::WidthUnit::Data => core::plots::MarkWidth::data(values),
            core::plots::WidthUnit::Duration => core::plots::MarkWidth::duration(values),
            core::plots::WidthUnit::Px => core::plots::MarkWidth::px(values),
        }
        .map_err(native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "WidthUnit",
            width_unit_name(self.native.get_unit()),
        )
    }

    fn get_value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        quantity_object(py, self.native.get_value())
    }

    fn __repr__(&self) -> String {
        format!(
            "MarkWidth(unit={:?}, value={:?})",
            width_unit_name(self.native.get_unit()),
            self.native.get_value()
        )
    }
}

#[pyclass(
    name = "Baseline",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBaseline {
    pub(crate) native: core::plots::Baseline,
}

#[pymethods]
impl PyBaseline {
    #[staticmethod]
    fn constant(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(quantity) = value.cast::<crate::values::units::PyQuantity>() {
            return Ok(Self {
                native: core::plots::Baseline::quantity(&quantity.get().0),
            });
        }
        let value = crate::values::data::capture_axis_value(value)?;
        Ok(Self {
            native: core::plots::Baseline::constant(value),
        })
    }

    #[staticmethod]
    fn values(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "baseline")?;
        Ok(Self {
            native: core::plots::Baseline::values(values),
        })
    }

    fn get_constant(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_constant()
            .map(|value| crate::values::data::axis_value_object(py, value))
            .transpose()
    }

    fn get_values(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_values()
            .map(|values| quantity_object(py, values))
            .transpose()
    }

    fn get_unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.get_unit().map(Into::into)
    }

    fn __repr__(&self) -> String {
        format!("Baseline({:?})", self.native)
    }
}

#[pyclass(
    name = "BarSpacing",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBarSpacing {
    pub(crate) native: core::plots::BarSpacing,
}

fn gap_spacing(
    unit: core::plots::GapUnit,
    values: core::data::QuantityValues,
) -> PyResult<core::plots::BarSpacing> {
    let spacing = match unit {
        core::plots::GapUnit::Fraction => core::plots::BarSpacing::gap_fraction(values),
        core::plots::GapUnit::Data => core::plots::BarSpacing::gap_data(values),
        core::plots::GapUnit::Duration => core::plots::BarSpacing::gap_duration(values),
        core::plots::GapUnit::Px => core::plots::BarSpacing::gap_px(values),
    };
    spacing.map_err(native_error)
}

#[pymethods]
impl PyBarSpacing {
    #[staticmethod]
    fn comfort() -> Self {
        Self {
            native: core::plots::BarSpacing::Comfort,
        }
    }

    #[staticmethod]
    fn compact() -> Self {
        Self {
            native: core::plots::BarSpacing::Compact,
        }
    }

    #[staticmethod]
    fn gap_fraction(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "fraction gap")?;
        Ok(Self {
            native: gap_spacing(core::plots::GapUnit::Fraction, values)?,
        })
    }

    #[staticmethod]
    fn gap_data(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "data gap")?;
        Ok(Self {
            native: gap_spacing(core::plots::GapUnit::Data, values)?,
        })
    }

    #[staticmethod]
    fn gap_duration(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "duration gap")?;
        Ok(Self {
            native: gap_spacing(core::plots::GapUnit::Duration, values)?,
        })
    }

    #[staticmethod]
    fn gap_px(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_quantity(value, "px gap")?;
        Ok(Self {
            native: gap_spacing(core::plots::GapUnit::Px, values)?,
        })
    }

    #[staticmethod]
    fn gap(unit: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let unit = parse_gap_unit(unit)?;
        let values = bar_controls::direct_quantity(value, "bar gap")?;
        Ok(Self {
            native: gap_spacing(unit, values)?,
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native {
            core::plots::BarSpacing::Comfort => "comfort",
            core::plots::BarSpacing::Compact => "compact",
            core::plots::BarSpacing::Gap { .. } => "gap",
        }
    }

    fn get_gap(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        let Some((unit, values)) = self.native.get_gap() else {
            return Ok(None);
        };
        let unit = enum_member(py, "lichtung_plot.plots", "GapUnit", gap_unit_name(unit))?;
        Ok(Some((unit, quantity_object(py, values)?)))
    }

    #[getter]
    fn gap_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        Ok(self.get_gap(py)?.map(|(_, value)| value))
    }

    fn __repr__(&self) -> String {
        format!("BarSpacing({:?})", self.native)
    }
}

pub(crate) fn parse_bar_label_value(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::plots::BarLabelValue> {
    let name = if value.is_instance_of::<pyo3::types::PyString>() {
        value.extract::<String>()?
    } else {
        enum_value(value, "lichtung_plot.plots", "BarLabelValue")?
    };
    core::plots::BarLabelValue::parse(&name).map_err(native_error)
}

pub(crate) fn parse_bar_label_anchor(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::plots::BarLabelAnchor> {
    let name = if value.is_instance_of::<pyo3::types::PyString>() {
        value.extract::<String>()?
    } else {
        enum_value(value, "lichtung_plot.plots", "BarLabelAnchor")?
    };
    core::plots::BarLabelAnchor::parse(&name).map_err(native_error)
}

#[pyclass(
    name = "BarLabels",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBarLabels {
    pub(crate) native: core::plots::BarLabels,
}

#[pymethods]
impl PyBarLabels {
    #[new]
    #[pyo3(signature = (*, value=None, anchor=None, text=None, padding=None, layout=None, color=None, alpha=None))]
    fn new(
        value: Option<&Bound<'_, PyAny>>,
        anchor: Option<&Bound<'_, PyAny>>,
        text: Option<&Bound<'_, PyAny>>,
        padding: Option<&Bound<'_, PyAny>>,
        layout: Option<&Bound<'_, PyAny>>,
        color: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native =
            bar_controls::direct_bar_labels(value, anchor, text, padding, layout, color, alpha)?;
        Ok(Self { native })
    }

    #[staticmethod]
    fn endpoint() -> Self {
        Self {
            native: core::plots::BarLabels::endpoint(),
        }
    }

    #[staticmethod]
    fn segment() -> Self {
        Self {
            native: core::plots::BarLabels::segment(),
        }
    }

    #[staticmethod]
    fn text(values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let text = bar_controls::direct_bar_label_text(values)?;
        Ok(Self {
            native: core::plots::BarLabels::text(text),
        })
    }

    fn anchor(&self, anchor: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().anchor(parse_bar_label_anchor(anchor)?),
        })
    }

    fn padding(&self, px: &Bound<'_, PyAny>) -> PyResult<Self> {
        if px.is_instance_of::<pyo3::types::PyBool>()
            || crate::input::instance(px, "numpy", "bool_")?
        {
            return Err(PyTypeError::new_err(
                "bar label padding must be a finite CSS pixel number, not bool",
            ));
        }
        let px = px.extract::<f64>()?;
        Ok(Self {
            native: self.native.clone().padding(px).map_err(native_error)?,
        })
    }

    fn padding_values(&self, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = bar_controls::direct_bar_label_padding_values(values)?;
        Ok(Self {
            native: self.native.clone().padding_values(values),
        })
    }

    fn clear_padding(&self) -> Self {
        Self {
            native: self.native.clone().clear_padding(),
        }
    }

    fn layout(&self, layout: &Bound<'_, crate::values::PyTextLayout>) -> Self {
        Self {
            native: self.native.clone().layout(layout.borrow().native.clone()),
        }
    }

    fn clear_layout(&self) -> Self {
        Self {
            native: self.native.clone().clear_layout(),
        }
    }

    fn color(&self, color: &Bound<'_, PyAny>) -> PyResult<Self> {
        let color = crate::values::color_scales::extract_color_any(color)?;
        Ok(Self {
            native: self.native.clone().color(color),
        })
    }

    fn clear_color(&self) -> Self {
        Self {
            native: self.native.clone().clear_color(),
        }
    }

    fn alpha(&self, alpha: &Bound<'_, PyAny>) -> PyResult<Self> {
        let alpha = crate::input::alpha_number(alpha)?;
        Ok(Self {
            native: self.native.clone().alpha(alpha).map_err(native_error)?,
        })
    }

    fn clear_alpha(&self) -> Self {
        Self {
            native: self.native.clone().clear_alpha(),
        }
    }

    fn get_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_value()
            .map(|value| enum_member(py, "lichtung_plot.plots", "BarLabelValue", value.name()))
            .transpose()
    }

    fn get_text(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let Some(text) = self.native.get_text() else {
            return Ok(None);
        };
        match text {
            core::plots::BarLabelText::Values(values) => Ok(Some(
                Py::new(
                    py,
                    crate::values::data::PyTextValues {
                        native: values.clone(),
                    },
                )?
                .into_any(),
            )),
            core::plots::BarLabelText::Keyed(cells) => Ok(Some(
                Py::new(
                    py,
                    crate::input::PyCellValues {
                        native: cells.clone(),
                    },
                )?
                .into_any(),
            )),
        }
    }

    fn get_anchor(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "BarLabelAnchor",
            self.native.get_anchor().name(),
        )
    }

    fn get_padding(&self) -> Option<f64> {
        self.native.get_padding()
    }

    fn get_padding_values(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let Some(padding) = self.native.get_padding_values() else {
            return Ok(None);
        };
        match padding {
            core::plots::BarLabelPaddingValues::Values(values) => Ok(Some(
                Py::new(
                    py,
                    crate::values::data::PyNumericValues {
                        native: values.clone(),
                    },
                )?
                .into_any(),
            )),
            core::plots::BarLabelPaddingValues::Keyed(cells) => Ok(Some(
                Py::new(
                    py,
                    crate::input::PyCellValues {
                        native: cells.clone(),
                    },
                )?
                .into_any(),
            )),
        }
    }

    fn get_layout(&self) -> Option<crate::values::PyTextLayout> {
        self.native
            .get_layout()
            .cloned()
            .map(|native| crate::values::PyTextLayout { native })
    }

    fn get_color(&self) -> Option<crate::values::PyColor> {
        self.native
            .get_color()
            .map(|native| crate::values::PyColor { native })
    }

    fn get_alpha(&self) -> Option<f64> {
        self.native.get_alpha()
    }

    fn __repr__(&self) -> String {
        format!("BarLabels({:?})", self.native)
    }
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyMarkWidth>()?;
    m.add_class::<PyBaseline>()?;
    m.add_class::<PyBarSpacing>()?;
    m.add_class::<PyBarLabels>()?;
    m.add_class::<PyBarWidthUnit>()?;
    m.add_class::<PyBarGapUnit>()
}
