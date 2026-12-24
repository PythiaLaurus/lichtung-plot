//! The same bin policies apply to a histogram and a statistical layer.
use crate::{
    callbacks::{sample, CallbackHolder, CallbackRoots},
    input,
};
use lichtung_plot::stats::{BinClosure, BinMeasure, BinSpace, Cumulative, HistogramBins};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::PyTuple,
};

#[derive(Default)]
pub(crate) struct Rules<'a, 'py> {
    pub count: Option<&'a Bound<'py, PyAny>>,
    pub width: Option<&'a Bound<'py, PyAny>>,
    pub edges: Option<&'a Bound<'py, PyAny>>,
    pub discrete: bool,
    pub center: Option<&'a Bound<'py, PyAny>>,
    pub boundary: Option<&'a Bound<'py, PyAny>>,
}

impl<'a, 'py> Rules<'a, 'py> {
    pub fn parse(self) -> PyResult<(HistogramBins, CallbackRoots)> {
        use input::numeric_argument;
        let Self {
            count,
            width,
            edges,
            discrete,
            center,
            boundary,
        } = self;
        if (center.is_some() || boundary.is_some()) && width.is_none() {
            return Err(PyTypeError::new_err(
                "histogram center or boundary requires width",
            ));
        }
        let rule = match (count, width, edges, discrete) {
            (None, None, None, false) => HistogramBins::Auto,
            (None, None, None, true) => HistogramBins::integers(),
            (Some(n), None, None, false) => HistogramBins::Count(numeric_argument(n)?),
            (None, Some(w), None, false) => {
                if w.is_callable() {
                    if center.is_some() || boundary.is_some() {
                        return Err(PyTypeError::new_err(
                            "histogram center or boundary require a fixed numeric width",
                        ));
                    }
                    return sample::histogram_bin_width_function(w);
                }
                let bins = HistogramBins::width(numeric_argument(w)?);
                match (center, boundary) {
                    (Some(c), None) => bins.center(numeric_argument(c)?),
                    (None, Some(b)) => bins.boundary(numeric_argument(b)?),
                    (None, None) => bins.into(),
                    _ => {
                        return Err(PyTypeError::new_err(
                            "histogram center and boundary are mutually exclusive",
                        ))
                    }
                }
            }
            (None, None, Some(e), false) => {
                if e.is_callable() {
                    return sample::histogram_bin_edges_function(e);
                }
                HistogramBins::edges(input::histogram_edge_values(e)?)
                    .map_err(crate::native_error)?
            }
            _ => {
                return Err(PyTypeError::new_err(
                    "histogram count, width, discrete and edges are mutually exclusive",
                ))
            }
        };
        Ok((rule, Vec::new()))
    }

    pub fn with_bins(
        mut self,
        bins: Option<&'a Bound<'py, PyAny>>,
    ) -> PyResult<(HistogramBins, CallbackRoots)> {
        if let Some(value) = bins {
            if self.width.is_some() || self.edges.is_some() {
                return Err(PyTypeError::new_err("choose bins, width or edges alone"));
            }
            if let Ok(name) = value.extract::<&str>() {
                self.discrete = match name {
                    "auto" => false,
                    "integers" => true,
                    _ => {
                        return Err(PyValueError::new_err(
                            "bins must be 'auto', 'integers', a count or edges",
                        ))
                    }
                };
            } else if value.is_instance_of::<pyo3::types::PyInt>() {
                self.count = Some(value);
            } else if value.is_callable() {
                return Err(PyTypeError::new_err(
                    "specify width or edges for a callable bin rule",
                ));
            } else {
                self.edges = Some(value);
            }
        }
        self.parse()
    }
}

pub(crate) fn cumulative(direction: &str) -> PyResult<Cumulative> {
    match direction {
        "off" => Ok(Cumulative::Off),
        "forward" => Ok(Cumulative::Forward),
        "reverse" => Ok(Cumulative::Reverse),
        _ => Err(PyValueError::new_err(
            "histogram_cumulative must be one of: off forward reverse",
        )),
    }
}

pub(crate) fn read(
    py: Python<'_>,
    bins: &HistogramBins,
    roots: &[Py<CallbackHolder>],
) -> PyResult<Py<PyAny>> {
    use pyo3::IntoPyObjectExt;
    match bins {
        HistogramBins::Auto => "auto".into_py_any(py),
        HistogramBins::Count(n) => (*n).into_py_any(py),
        HistogramBins::Width(w) => (*w).into_py_any(py),
        HistogramBins::WidthFunction(_) | HistogramBins::EdgesFunction(_) => {
            crate::values::function_value(py, roots)
        }
        HistogramBins::Integers => "integers".into_py_any(py),
        HistogramBins::Anchored { width, anchor } => {
            use lichtung_plot::stats::HistogramAnchor;
            match anchor {
                HistogramAnchor::Center(value) => ("center", *width, *value).into_py_any(py),
                HistogramAnchor::Boundary(value) => ("boundary", *width, *value).into_py_any(py),
            }
        }
        HistogramBins::Edges(e) => Ok(PyTuple::new(py, e.as_slice().iter())?.into_any().unbind()),
    }
}

pub(crate) fn space(kind: &str, reference: Option<f64>) -> PyResult<BinSpace> {
    let space = match (kind, reference) {
        ("data", None) => BinSpace::Data,
        ("log10", Some(reference)) if reference.is_finite() && reference > 0. => {
            BinSpace::Log10 { reference }
        }
        _ => {
            return Err(PyValueError::new_err(
                "bin_space requires 'data' or 'log10' with a positive finite reference",
            ))
        }
    };
    Ok(space)
}

pub(crate) fn get_space(value: BinSpace) -> (&'static str, Option<f64>) {
    match value {
        BinSpace::Data => ("data", None),
        BinSpace::Log10 { reference } => ("log10", Some(reference)),
    }
}

pub(crate) fn measure(value: &str) -> PyResult<BinMeasure> {
    let measure = match value {
        "data" => BinMeasure::Data,
        "transformed" => BinMeasure::Transformed,
        _ => {
            return Err(PyValueError::new_err(
                "bin_measure must be data or transformed",
            ))
        }
    };
    Ok(measure)
}

pub(crate) fn get_measure(value: BinMeasure) -> &'static str {
    match value {
        BinMeasure::Data => "data",
        BinMeasure::Transformed => "transformed",
    }
}

pub(crate) fn closure(value: &str) -> PyResult<BinClosure> {
    let closure = match value {
        "left" => BinClosure::Left,
        "right" => BinClosure::Right,
        _ => return Err(PyValueError::new_err("bin_closure must be left or right")),
    };
    Ok(closure)
}

pub(crate) fn get_closure(value: BinClosure) -> &'static str {
    match value {
        BinClosure::Left => "left",
        BinClosure::Right => "right",
    }
}
