//! Python view of a prepared position step. Every view shares the lifetime
//! of the invocation, including individual items retained by Python.
use std::sync::Arc;

use lichtung_plot::{
    layout::PanelPath,
    plots::{
        Position, PositionContext, PositionDeltas, PositionItem, PositionPlacement,
        PositionProjection, PositionSpace,
    },
    units::Unit,
};
use pyo3::{
    exceptions::{PyMemoryError, PyTypeError},
    prelude::*,
    types::PyTuple,
};

use super::{gc, invoke, CallbackKind, CallbackRoots, CallbackSite, ScopedView};
use crate::values::{
    data::{
        access::{PyGroupKey, PyPanelPath},
        axis_value_object,
    },
    moves::PyPositionOffset,
    units::PyUnit,
};

struct Inputs {
    items: Vec<PositionItem>,
    space: PositionSpace,
    units: [Option<Unit>; 2],
    panel: PanelPath,
    ranges: [(f64, f64); 2],
    projection: Option<PositionProjection>,
}

pub(crate) fn space_name(space: PositionSpace) -> &'static str {
    match space {
        PositionSpace::Data => "data",
        PositionSpace::CssPx => "css_px",
    }
}

#[pyclass(name = "PositionContext", module = "lichtung_plot.plots", frozen)]
struct PyPositionContext(ScopedView<Inputs>);

#[pymethods]
impl PyPositionContext {
    #[getter]
    fn items<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let inputs = self.0.live(py)?;
        let mut items = Vec::new();
        items
            .try_reserve_exact(inputs.items.len())
            .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
        for index in 0..inputs.items.len() {
            items.push(PyPositionItem {
                inputs: ScopedView::new(&inputs, "position item")?,
                index,
            });
        }
        PyTuple::new(py, items)
    }

    #[getter]
    fn space(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(space_name(self.0.live(py)?.space))
    }
    #[getter]
    fn units(&self, py: Python<'_>) -> PyResult<(Option<PyUnit>, Option<PyUnit>)> {
        let v = self.0.live(py)?;
        Ok((
            v.units[0].clone().map(PyUnit),
            v.units[1].clone().map(PyUnit),
        ))
    }
    #[getter]
    fn panel(&self, py: Python<'_>) -> PyResult<PyPanelPath> {
        Ok(PyPanelPath {
            native: self.0.live(py)?.panel.clone(),
        })
    }
    #[getter]
    fn ranges(&self, py: Python<'_>) -> PyResult<((f64, f64), (f64, f64))> {
        let [x, y] = self.0.live(py)?.ranges;
        Ok((x, y))
    }
    #[getter]
    fn panel_size(&self, py: Python<'_>) -> PyResult<Option<(f64, f64)>> {
        Ok(self
            .0
            .live(py)?
            .projection
            .as_ref()
            .map(PositionProjection::panel_size))
    }
    fn project(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] y: f64,
    ) -> PyResult<Option<(f64, f64)>> {
        let inputs = self.0.live(py)?;
        let Some(projection) = &inputs.projection else {
            return Err(PyTypeError::new_err(
                "a position projection requires space='css_px'",
            ));
        };
        Ok(projection.project(x, y))
    }
}

#[pyclass(name = "PositionItem", module = "lichtung_plot.plots", frozen)]
struct PyPositionItem {
    inputs: ScopedView<Inputs>,
    index: usize,
}

#[pymethods]
impl PyPositionItem {
    #[getter]
    fn slot(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(self.inputs.live(py)?.items[self.index].slot())
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.inputs.live(py)?.items[self.index].source_rows())
    }

    #[getter]
    fn group_key(&self, py: Python<'_>) -> PyResult<Option<PyGroupKey>> {
        Ok(self.inputs.live(py)?.items[self.index]
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native }))
    }

    #[getter]
    fn original(&self, py: Python<'_>) -> PyResult<(Py<PyAny>, Py<PyAny>)> {
        let inputs = self.inputs.live(py)?;
        let [x, y] = inputs.items[self.index].original();
        Ok((axis_value_object(py, x)?, axis_value_object(py, y)?))
    }

    #[getter]
    fn anchor(&self, py: Python<'_>) -> PyResult<(f64, f64)> {
        Ok(self.inputs.live(py)?.items[self.index].anchor())
    }

    #[getter]
    fn ink_radius(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(self.inputs.live(py)?.items[self.index].ink_radius())
    }

    fn shift(
        &self,
        py: Python<'_>,
        x: &PyPositionOffset,
        y: &PyPositionOffset,
    ) -> PyResult<PyPositionPlacement> {
        Ok(PyPositionPlacement(
            self.inputs.live(py)?.items[self.index].shift(x.0, y.0),
        ))
    }
}

#[pyclass(name = "PositionPlacement", module = "lichtung_plot.plots", frozen)]
struct PyPositionPlacement(PositionPlacement);

#[pymethods]
impl PyPositionPlacement {
    #[getter]
    fn slot(&self) -> usize {
        self.0.slot()
    }
    #[getter]
    fn offsets(&self) -> (PyPositionOffset, PyPositionOffset) {
        let [x, y] = self.0.offsets();
        (PyPositionOffset(x), PyPositionOffset(y))
    }
}

fn returned(value: &Bound<'_, PyAny>, count: usize) -> PyResult<PositionDeltas> {
    let mut ordered = Vec::new();
    let mut keyed = Vec::new();
    for (index, v) in value.try_iter()?.enumerate() {
        if index >= count {
            return Err(PyTypeError::new_err(format!(
                "expected {count} position displacements, got more"
            )));
        }
        let v = v?;
        if let Ok(p) = v.extract::<PyRef<'_, PyPositionPlacement>>() {
            if index == 0 {
                keyed
                    .try_reserve_exact(count)
                    .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            }
            if !ordered.is_empty() {
                return Err(PyTypeError::new_err(
                    "cannot mix keyed and ordered displacements",
                ));
            }
            keyed.push(p.0.clone());
        } else {
            if index == 0 {
                ordered
                    .try_reserve_exact(count)
                    .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            }
            if !keyed.is_empty() {
                return Err(PyTypeError::new_err(
                    "cannot mix keyed and ordered displacements",
                ));
            }
            if v.len()? != 2 {
                return Err(PyTypeError::new_err(format!(
                    "position displacement {index} needs exactly two numbers"
                )));
            }
            ordered.push((
                crate::input::numeric_argument(&v.get_item(0)?)?,
                crate::input::numeric_argument(&v.get_item(1)?)?,
            ));
        }
    }
    Ok(if keyed.is_empty() {
        PositionDeltas::Ordered(ordered)
    } else {
        PositionDeltas::Keyed(keyed)
    })
}

fn call(
    py: Python<'_>,
    callback: &Bound<'_, PyAny>,
    ctx: &PositionContext<'_>,
) -> PyResult<PositionDeltas> {
    let mut items = Vec::new();
    items
        .try_reserve_exact(ctx.items().len())
        .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
    items.extend_from_slice(ctx.items());
    let live = Arc::new(Inputs {
        items,
        units: ctx.units().map(Option::<&Unit>::cloned),
        ranges: ctx.ranges(),
        projection: ctx.projection().cloned(),
        panel: ctx.panel().clone(),
        space: ctx.space(),
    });
    let view = Py::new(
        py,
        PyPositionContext(ScopedView::new(&live, "position context")?),
    )?;
    let result = callback.call1((view,))?;
    returned(&result, live.items.len())
}

pub(crate) fn function(
    space: PositionSpace,
    callback: &Bound<'_, PyAny>,
) -> PyResult<(Position, CallbackRoots)> {
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = Position::function(space, move |ctx| {
        invoke(
            &target,
            CallbackKind::Position,
            CallbackSite::position(ctx),
            |py, func| call(py, func, ctx),
        )
    });
    Ok((native, roots))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPositionContext>()?;
    module.add_class::<PyPositionItem>()?;
    module.add_class::<PyPositionPlacement>()
}
