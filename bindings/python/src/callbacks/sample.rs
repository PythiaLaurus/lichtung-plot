//! Short-lived, read-only numerical sequences for sample callbacks.
use std::sync::Arc;

use lichtung_plot::{
    data::{GroupDimension, RawKey},
    stats::{Bandwidth, ErrorBar, HistogramBins, SampleView, Summary},
    units::Unit,
};
use pyo3::{
    exceptions::{PyMemoryError, PyTypeError},
    prelude::*,
    types::PyTuple,
};

use super::{gc, invoke, CallbackKind, CallbackRoots, CallbackSite, ScopedView};
use crate::{
    input::numeric_argument,
    values::{data::key_object, units::PyUnit},
};

struct Sample {
    weights: Option<lichtung_plot::stats::FitWeights>,
    values: Vec<f64>,
    slots: Vec<usize>,
    row_ids: Option<Vec<usize>>,
    sampling_units: Option<Vec<RawKey>>,
    unit: Option<Unit>,
    category: Option<RawKey>,
    position: Option<RawKey>,
    keys: Vec<(GroupDimension, RawKey)>,
    series: Option<RawKey>,
    estimate: Option<f64>,
}

fn copy_column<T: Clone>(values: &[T]) -> PyResult<Vec<T>> {
    let mut copied = Vec::new();
    copied
        .try_reserve_exact(values.len())
        .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
    copied.extend_from_slice(values);
    Ok(copied)
}

#[pyclass(name = "SampleView", module = "lichtung_plot.stats", frozen, sequence)]
struct PySampleView {
    sample: ScopedView<Sample>,
}

#[pymethods]
impl PySampleView {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(self.sample.live(py)?.values.len())
    }

    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyIterator>> {
        self.values(py)?.try_iter()
    }

    fn __getitem__(&self, index: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let py = index.py();
        let sample = self.sample.live(py)?;
        if index.is_instance_of::<pyo3::types::PySlice>() {
            return Ok(PyTuple::new(py, &sample.values)?
                .as_any()
                .get_item(index)?
                .unbind());
        }
        let i = index.extract::<isize>()?;
        let idx = if i < 0 {
            sample.values.len().checked_sub(i.unsigned_abs())
        } else {
            usize::try_from(i).ok()
        };
        let value = idx
            .and_then(|i| sample.values.get(i))
            .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("sample index out of range"))?;
        Ok(pyo3::types::PyFloat::new(py, *value).into_any().unbind())
    }

    #[getter]
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.sample.live(py)?.values)
    }

    #[getter]
    fn weights<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        use lichtung_plot::stats::FitWeights;
        let sample = self.sample.live(py)?;
        match &sample.weights {
            None => Ok(None),
            Some(FitWeights::Numeric(v)) => PyTuple::new(py, v.iter()).map(Some),
            Some(FitWeights::Frequency(v)) => {
                let ints = v
                    .iter()
                    .map(|n| {
                        crate::values::data::integer_object(py, n.expect("validated frequency"))
                    })
                    .collect::<PyResult<Vec<_>>>()?;
                PyTuple::new(py, ints).map(Some)
            }
            _ => Err(PyTypeError::new_err("unsupported weight type")),
        }
    }

    #[getter]
    fn weight_kind(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self.sample.live(py)?.weights.as_ref().map(|w| {
            if w.get_frequency().is_some() {
                "frequency"
            } else {
                "case"
            }
        }))
    }

    #[getter]
    fn slots<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.sample.live(py)?.slots)
    }

    #[getter]
    fn row_ids<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.sample
            .live(py)?
            .row_ids
            .as_ref()
            .map(|v| PyTuple::new(py, v))
            .transpose()
    }

    #[getter]
    fn sampling_units<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.sample
            .live(py)?
            .sampling_units
            .as_ref()
            .map(|v| {
                let keys = v
                    .iter()
                    .map(|k| key_object(py, k))
                    .collect::<PyResult<Vec<_>>>()?;
                PyTuple::new(py, keys)
            })
            .transpose()
    }

    #[getter]
    fn position(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.sample
            .live(py)?
            .position
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }
    #[getter]
    fn category(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.sample
            .live(py)?
            .category
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }

    fn dimension(&self, role: &Bound<'_, PyAny>) -> PyResult<Option<Py<PyAny>>> {
        let py = role.py();
        let sample = self.sample.live(py)?;
        let role = crate::values::data::access::group_dimension(role)?;
        sample
            .keys
            .iter()
            .find(|(key, _)| *key == role)
            .map(|(_, v)| key_object(py, v))
            .transpose()
    }

    #[getter]
    fn series(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.sample
            .live(py)?
            .series
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Option<PyUnit>> {
        Ok(self.sample.live(py)?.unit.as_ref().map(Into::into))
    }

    #[getter]
    fn estimate(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(self.sample.live(py)?.estimate)
    }
}

fn call<'py>(callback: &Bound<'py, PyAny>, view: &SampleView<'_>) -> PyResult<Bound<'py, PyAny>> {
    let live = Arc::new(Sample {
        weights: view.weights().cloned(),
        values: copy_column(view.values())?,
        slots: copy_column(view.slots())?,
        row_ids: view.row_ids().map(copy_column).transpose()?,
        sampling_units: view.sampling_units().map(copy_column).transpose()?,
        unit: view.get_unit().cloned(),
        category: view.category().cloned(),
        position: view.position().cloned(),
        keys: [
            GroupDimension::FacetRow,
            GroupDimension::FacetColumn,
            GroupDimension::Group,
            GroupDimension::Hue,
            GroupDimension::Series,
        ]
        .into_iter()
        .filter_map(|r| view.dimension(r).map(|v| (r, v.clone())))
        .collect(),
        series: view.series().cloned(),
        estimate: view.estimate(),
    });
    callback.call1((PySampleView {
        sample: ScopedView::new(&live, "sample")?,
    },))
}

pub(crate) fn bind_kernel(
    py: Python<'_>,
    native: &Arc<lichtung_plot::stats::KernelFunction>,
    roots: &CallbackRoots,
) -> PyResult<()> {
    for (index, root) in roots.iter().enumerate() {
        root.try_borrow(py)?
            .bind_element(gc::ElementCallback::Kernel(
                gc::KernelId(native.clone()),
                index,
            ));
    }
    Ok(())
}

pub(crate) fn kernel_function(
    callback: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut CallbackRoots,
) -> PyResult<
    impl Fn(f64) -> lichtung_plot::Result<f64> + Send + Sync + std::panic::RefUnwindSafe + 'static,
> {
    let (target, pins) = gc::holder(callback.py(), callback)?;
    roots.extend(pins);
    let target = std::panic::AssertUnwindSafe(target);
    Ok(move |x| {
        invoke(
            &target,
            CallbackKind::Kernel,
            CallbackSite::kernel(role, x),
            |_, cb| numeric_argument(&cb.call1((x,))?),
        )
    })
}

pub(crate) fn bandwidth_function(
    callback: &Bound<'_, PyAny>,
    factor: bool,
) -> PyResult<(Bandwidth, CallbackRoots)> {
    if !callback.is_callable() {
        return Err(PyTypeError::new_err("bandwidth function must be callable"));
    }
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let evaluate = move |view: &SampleView<'_>| {
        invoke(
            &target,
            CallbackKind::Bandwidth,
            CallbackSite::bandwidth(view),
            |_, cb| numeric_argument(&call(cb, view)?),
        )
    };
    let native = if factor {
        Bandwidth::factor_function(evaluate)
    } else {
        Bandwidth::function(evaluate)
    };
    if let Bandwidth::Function(f) | Bandwidth::FactorFunction(f) = &native {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::Bandwidth(f.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn histogram_bin_width_function(
    callback: &Bound<'_, PyAny>,
) -> PyResult<(HistogramBins, CallbackRoots)> {
    if !callback.is_callable() {
        return Err(PyTypeError::new_err(
            "histogram width function must be callable",
        ));
    }
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = HistogramBins::width_function(move |view: &SampleView<'_>| {
        invoke(
            &target,
            CallbackKind::HistogramBins,
            CallbackSite::histogram_bins(view),
            |_, cb| numeric_argument(&call(cb, view)?),
        )
    });
    if let HistogramBins::WidthFunction(f) = &native {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::BinWidth(f.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn histogram_bin_edges_function(
    callback: &Bound<'_, PyAny>,
) -> PyResult<(HistogramBins, CallbackRoots)> {
    if !callback.is_callable() {
        return Err(PyTypeError::new_err(
            "histogram edges function must be callable",
        ));
    }
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = HistogramBins::edges_function(move |view: &SampleView<'_>| {
        invoke(
            &target,
            CallbackKind::HistogramBins,
            CallbackSite::histogram_bins(view),
            |_, cb| crate::input::histogram_edge_values(&call(cb, view)?),
        )
    });
    if let HistogramBins::EdgesFunction(f) = &native {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::BinEdges(f.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn summary_function(callback: &Bound<'_, PyAny>) -> PyResult<(Summary, CallbackRoots)> {
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = Summary::function(move |view| {
        invoke(
            &target,
            CallbackKind::SampleSummary,
            CallbackSite::sample(view),
            |_, cb| numeric_argument(&call(cb, view)?),
        )
    });
    if let Summary::Function(f) = &native {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::Summary(f.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn interval_function(
    callback: &Bound<'_, PyAny>,
) -> PyResult<(ErrorBar, CallbackRoots)> {
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = ErrorBar::function(move |view| {
        invoke(
            &target,
            CallbackKind::SampleInterval,
            CallbackSite::sample(view),
            |_, cb| {
                let v = call(cb, view)?;
                if v.is_none() {
                    return Ok(None);
                }
                let invalid =
                    || PyTypeError::new_err("sample interval must return (lower, upper) or None");
                let pair = v.cast::<PyTuple>().map_err(|_| invalid())?;
                if pair.len() != 2 {
                    return Err(invalid());
                }
                Ok(Some((
                    numeric_argument(&pair.get_item(0)?)?,
                    numeric_argument(&pair.get_item(1)?)?,
                )))
            },
        )
    });
    if let lichtung_plot::stats::ErrorBarKind::Function(f) = native.kind() {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::Interval(f.clone()));
    }
    Ok((native, roots))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PySampleView>()
}
