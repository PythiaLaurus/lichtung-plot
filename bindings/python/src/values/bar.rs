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

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyMarkWidth>()?;
    m.add_class::<PyBaseline>()?;
    m.add_class::<PyBarSpacing>()?;
    m.add_class::<PyBarWidthUnit>()?;
    m.add_class::<PyBarGapUnit>()
}
