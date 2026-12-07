//! Binding-time input snapshots; foreign work never borrows a Python owner.

pub(crate) mod alpha;
mod array;
mod binding;
mod channels;
mod columns;
mod facets;
mod families;
mod geometry;
mod layers;
mod pandas;
pub(crate) mod polars;
pub(crate) mod recipe;
mod selectors;
mod significance;
mod wide;

pub(crate) use alpha::{
    alpha_number, fill_alpha, fill_alpha_bins, line_alpha, point_alpha, AlphaBinsArgs,
    AlphaInputArgs, AlphaMapArgs, AlphaRequestArgs, AlphaSourceArgs,
};
pub(crate) use binding::{scatter, source_rows, source_rows_cells};
pub(crate) use channels::{
    column_labels, estimate_status, estimate_status_boolean, estimate_status_categorical, group,
    group_cells, group_columns, highlight_cells, hue, hue_cells, hue_columns, series, series_cells,
    series_columns, x_labels, y_labels,
};
pub(crate) use columns::bootstrap_units;
pub(crate) use facets::{
    facet_column, facet_column_cells, facet_columns_column, facet_columns_row, facet_columns_wrap,
    facet_grid, facet_grid_cells, facet_grid_column_cells, facet_grid_columns_column,
    facet_grid_columns_column_cells, facet_grid_columns_row, facet_grid_columns_row_cells,
    facet_grid_row_cells, facet_row, facet_row_cells, facet_scales, facet_wrap, facet_wrap_cells,
};
pub(crate) use families::{
    bar, beeswarm, coefficient, density, dumbbell, forest, horizontal_bar, interaction, line_path,
    marginal, point_interval, qq, regression, stacked_bar, stacked_horizontal_bar, trajectory,
    waterfall, BarArgs, BeeswarmArgs, BoxplotArgs, CoefficientArgs, DensityArgs, DumbbellArgs,
    ForestArgs, HeatmapArgs, HistogramArgs, HorizontalBarArgs, InteractionArgs, LineArgs,
    LinePathArgs, MarginalArgs, MatrixArgs, PointIntervalArgs, QqArgs, RaincloudArgs,
    RegressionArgs, StackedBarArgs, StackedHorizontalBarArgs, TrajectoryArgs, ViolinArgs,
    WaterfallArgs,
};
pub(crate) use geometry::{composite_precomputed_kde, histogram, owned_raincloud, raincloud};
pub(crate) use layers::{
    bar_point_layer, horizontal_bar_point_layer, line_point_layer, BarPointLayerArgs,
    LinePointLayerArgs,
};
pub(crate) use selectors::register;
pub(crate) use significance::{
    significance_attached, significance_pairwise, AttachedArgs, PairwiseArgs, ResultMarksArgs,
    ResultScopeArgs, ResultSourceArgs, ResultTargetArgs,
};
pub(crate) use wide::{boxplot, heatmap, line, line_band, matrix, violin};

use lichtung_plot::{
    coordinates::AxisTick,
    data::{DataSourceRef, RawKey},
    CategoryValues, NumericValues,
};
use lichtung_plot::{formatting::Labels, kind, Plot};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

#[derive(Clone)]
pub(crate) struct Config<K: kind::Marker> {
    pub(crate) native: Plot<K>,
    pub(crate) origin: Origin<K>,
}

#[derive(Clone)]
pub(crate) enum Origin<K: kind::Marker> {
    Core,
    Nd(nd::binding::BindingMetadata<K>),
    Polars(pl::binding::BindingMetadata<K>),
}

impl<K: kind::Marker> Config<K> {
    pub(crate) fn restored(native: Plot<K>) -> PyResult<Self> {
        let origin = nd::binding::BindingMetadata::restore_collection(&native)
            .map_err(nd_error)?
            .map_or(Origin::Core, Origin::Nd);
        Ok(Self { native, origin })
    }

    pub(crate) fn map_native(self, edit: impl FnOnce(Plot<K>) -> Plot<K>) -> Self {
        Self {
            native: edit(self.native),
            origin: self.origin,
        }
    }

    pub(crate) fn labels(self, labels: Labels) -> Self {
        match self.origin {
            Origin::Core => Self {
                native: self.native.labels(labels),
                origin: Origin::Core,
            },
            Origin::Nd(metadata) => {
                let adapter = nd::PlotAdapter::from_parts(self.native, metadata).labels(labels);
                let (native, metadata) = adapter.into_parts();
                Self {
                    native,
                    origin: Origin::Nd(metadata),
                }
            }
            Origin::Polars(metadata) => {
                let adapter = pl::PlotAdapter::from_parts(self.native, metadata).labels(labels);
                let (native, metadata) = adapter.into_parts();
                Self {
                    native,
                    origin: Origin::Polars(metadata),
                }
            }
        }
    }

    pub(crate) fn row_copies(&self) -> usize {
        match &self.origin {
            Origin::Core => 1,
            Origin::Nd(metadata) => metadata.row_copies(),
            Origin::Polars(metadata) => metadata.row_copies(),
        }
    }

    pub(crate) fn has_cell_domain(&self) -> bool {
        match &self.origin {
            Origin::Core => false,
            Origin::Nd(metadata) => metadata.cell_shape().is_some(),
            Origin::Polars(metadata) => metadata.cell_shape().is_some(),
        }
    }

    pub(crate) fn is_core(&self) -> bool {
        matches!(self.origin, Origin::Core)
    }
}

/// Actual owner-local Python edges. The dict maps opaque raw IDs to original keys;
/// it contains no Labels, cached observations or native configuration.
#[derive(Default)]
pub(crate) struct InputRoots {
    source: Option<Py<PyAny>>,
    keys: Option<Py<PyDict>>,
    source_ref: Option<DataSourceRef>,
    field_keys: std::collections::BTreeMap<String, std::sync::Arc<(RawKey, String)>>,
}

pub(crate) type ResolvedCategory = (CategoryValues, InputRoots, Vec<(String, String)>);

impl InputRoots {
    pub(crate) fn from_source_opt(data: Option<&Bound<'_, PyAny>>) -> Self {
        Self {
            source: data.map(|d| d.clone().unbind()),
            keys: None,
            source_ref: None,
            field_keys: std::collections::BTreeMap::new(),
        }
    }

    fn retain_field_label(&mut self, raw: &str, key: Option<&RawKey>, display: &str) {
        if raw != display {
            if let Some(key) = key {
                self.field_keys.insert(
                    raw.to_owned(),
                    std::sync::Arc::new((key.clone(), display.to_owned())),
                );
            }
        }
    }

    pub(crate) fn clone_ref(&self, py: Python<'_>) -> Self {
        Self {
            source: self.source.as_ref().map(|source| source.clone_ref(py)),
            keys: self.keys.as_ref().map(|keys| keys.clone_ref(py)),
            source_ref: self.source_ref.clone(),
            field_keys: self.field_keys.clone(),
        }
    }

    /// Resolve a categorical `split` argument strictly against `self.source` when passed
    /// a string column name (never consulting another plot's data source!), or adopt an
    /// explicit sequence/Series/ndarray vector verbatim.
    pub(crate) fn resolve_category_strict(
        &self,
        value: &Bound<'_, PyAny>,
        role: &'static str,
    ) -> PyResult<CategoryValues> {
        self.resolve_category_strict_with_aliases(value, role)
            .map(|(cv, _, _)| cv)
    }

    pub(crate) fn resolve_category_strict_with_aliases(
        &self,
        value: &Bound<'_, PyAny>,
        role: &'static str,
    ) -> PyResult<ResolvedCategory> {
        let py = value.py();
        let target = if let Ok(col_name) = value.extract::<&str>() {
            let Some(src) = self.source.as_ref() else {
                return Err(crate::data_error(format!(
                    "{role}: column name {col_name:?} cannot be resolved because the overlaid source has no bound data table (it never falls back to the host plot's data)"
                )));
            };
            let src_bound = src.bind(py);
            src_bound.get_item(col_name).map_err(|_| {
                crate::data_error(format!(
                    "{role}: column {col_name:?} was not found in the overlaid plot's own data source (never resolved from the host plot)"
                ))
            })?
        } else {
            value.clone()
        };
        if target.is_instance_of::<PyList>() || target.is_instance_of::<PyTuple>() {
            return Ok((category(&target, role)?, Self::default(), Vec::new()));
        }
        let mut staged = self.stage(py)?;
        let mut aliases = Vec::new();
        let scalar = columns::Scalar::prepare(
            None,
            &target,
            array::Role::Category,
            role,
            &mut staged,
            &mut aliases,
        )?;
        Ok((scalar.category(role)?, staged, aliases))
    }

    pub(crate) fn apply_category_aliases<K: lichtung_plot::kind::Marker>(
        &self,
        config: Config<K>,
        aliases: Vec<(String, String)>,
    ) -> Config<K> {
        binding::defaults(config, self, aliases)
    }

    /// Resolve a numeric column strictly against `self.source` when passed a string column name,
    /// or snapshot an explicit numeric sequence/Series/ndarray/`NumericValues`.
    pub(crate) fn resolve_numeric_strict(
        &self,
        value: &Bound<'_, PyAny>,
        fallback_name: &str,
        role: &'static str,
    ) -> PyResult<NumericValues> {
        let py = value.py();
        let (target, col_label) = if let Ok(col_name) = value.extract::<&str>() {
            let Some(src) = self.source.as_ref() else {
                return Err(crate::data_error(format!(
                    "{role}: column name {col_name:?} cannot be resolved because the plot has no bound data table"
                )));
            };
            let col = src.bind(py).get_item(col_name).map_err(|_| {
                crate::data_error(format!(
                    "{role}: column {col_name:?} was not found in the plot's bound data table"
                ))
            })?;
            (col, col_name.to_owned())
        } else {
            (value.clone(), fallback_name.to_owned())
        };
        if let Ok(nv) = target.extract::<PyRef<'_, crate::values::data::PyNumericValues>>() {
            return Ok(nv.native.clone());
        }
        if target.is_instance_of::<PyList>() || target.is_instance_of::<PyTuple>() {
            let vals = entries(&target, role)?
                .into_iter()
                .enumerate()
                .map(|(index, entry)| {
                    if entry.is_none() {
                        return Ok(None);
                    }
                    if entry.is_instance_of::<PyBool>()
                        || !(entry.is_instance_of::<PyInt>() || entry.is_instance_of::<PyFloat>())
                    {
                        return Err(PyTypeError::new_err(format!(
                            "{role}[{index}] must be int, float, or None; bool is not numeric"
                        )));
                    }
                    entry.extract::<f64>().map(Some)
                })
                .collect::<PyResult<Vec<_>>>()?;
            return Ok(NumericValues::nullable(col_label, vals));
        }
        let mut staged = self.stage(py)?;
        let mut aliases = Vec::new();
        let scalar = columns::Scalar::prepare(
            None,
            &target,
            array::Role::Numeric,
            role,
            &mut staged,
            &mut aliases,
        )?;
        scalar.numeric(role)
    }

    fn capture_source(&mut self) -> DataSourceRef {
        self.source_ref
            .get_or_insert_with(DataSourceRef::capture)
            .clone()
    }

    pub(crate) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        if let Some(source) = &self.source {
            visit.call(source)?;
        }
        if let Some(keys) = &self.keys {
            // The dict, not this Rust object, owns/traverses its key/value edges.
            visit.call(keys)?;
        }
        Ok(())
    }

    fn stage(&self, py: Python<'_>) -> PyResult<Self> {
        self.stage_capture(py, true)
    }

    fn stage_capture(&self, py: Python<'_>, recapture: bool) -> PyResult<Self> {
        // This is deliberately separate from the borrow-safe INCREF-only snapshot.
        Ok(Self {
            source: self.source.as_ref().map(|source| source.clone_ref(py)),
            keys: self
                .keys
                .as_ref()
                .map(|keys| keys.bind(py).copy().map(Bound::unbind))
                .transpose()?,
            source_ref: if recapture {
                self.source_ref.as_ref().map(DataSourceRef::recapture)
            } else {
                self.source_ref.clone()
            },
            field_keys: self.field_keys.clone(),
        })
    }
}

pub(crate) struct Prepared<K: kind::Marker> {
    pub(crate) config: Config<K>,
    pub(crate) roots: InputRoots,
}

/// Optional containers are recognized through their already-loaded public module.
/// Native inputs do not import NumPy, pandas, Polars or PyArrow as a prerequisite.
pub(crate) fn instance(value: &Bound<'_, PyAny>, module: &str, class: &str) -> PyResult<bool> {
    let modules = PyModule::import(value.py(), "sys")?.getattr("modules")?;
    let Some(module) = modules.cast::<pyo3::types::PyDict>()?.get_item(module)? else {
        return Ok(false);
    };
    // Inspect the real container type, not an arbitrary object's __class__
    // property. Type-only route selection must not run x-role code before y.
    value.get_type().is_subclass(&module.getattr(class)?)
}

pub(crate) fn native_sequence(value: &Bound<'_, PyAny>) -> bool {
    value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>()
}

/// Numeric arguments must not silently accept Python or NumPy Boolean values.
pub(crate) fn numeric_argument<'a, 'py, T: FromPyObject<'a, 'py>>(
    value: &'a Bound<'py, PyAny>,
) -> PyResult<T> {
    if value.is_instance_of::<PyBool>() || instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(
            "Boolean values are not numeric arguments",
        ));
    }
    value.extract().map_err(Into::into)
}

fn nd_error(error: lichtung_plot_ndarray::AdapterError) -> PyErr {
    use lichtung_plot_ndarray::AdapterError;
    let message = error.to_string();
    match error {
        AdapterError::Native(error) => crate::native_error(error),
        AdapterError::Shape {
            expected, actual, ..
        } => crate::errors::shape_error(expected, actual, message),
        AdapterError::Column { index, columns, .. } => crate::errors::index_failure(
            vec![index.into()],
            Some(vec![columns]),
            lichtung_plot::errors::OperationPhase::Bind,
            &message,
        ),
        error @ AdapterError::UnsupportedElement { .. } => PyTypeError::new_err(error.to_string()),
        _ => crate::data_error(message),
    }
}

fn pl_error(error: lichtung_plot_polars::AdapterError) -> PyErr {
    use lichtung_plot_polars::AdapterError;
    let message = error.to_string();
    match error {
        AdapterError::Native { source, .. } | AdapterError::Plot(source) => {
            crate::native_error(source)
        }
        AdapterError::Length {
            expected, actual, ..
        } => crate::errors::shape_error(vec![expected], vec![actual], message),
        AdapterError::Lookup { name, .. } => {
            use lichtung_plot::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
            crate::native_error(lichtung_plot::Error::Data(
                Diagnostic::new(
                    DiagnosticKind::UnknownKey {
                        key: Some(name.into()),
                    },
                    message,
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
            ))
        }
        error @ AdapterError::UnsupportedDtype { .. } => PyTypeError::new_err(error.to_string()),
        _ => crate::data_error(message),
    }
}

/// Retain the actual sequence entries before conversions can run Python code.
pub(crate) fn entries<'py>(
    value: &Bound<'py, PyAny>,
    role: &str,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    if let Ok(values) = value.cast::<PyList>() {
        Ok(values.iter().collect())
    } else if let Ok(values) = value.cast::<PyTuple>() {
        Ok(values.iter().collect())
    } else {
        Err(PyTypeError::new_err(format!(
            "{role} requires a Python list or tuple in this package's native-data interface"
        )))
    }
}

pub(crate) fn numeric(value: &Bound<'_, PyAny>, role: &str) -> PyResult<NumericValues> {
    let values = entries(value, role)?
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            if value.is_none() {
                return Ok(None);
            }
            if value.is_instance_of::<PyBool>()
                || !(value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
            {
                return Err(PyTypeError::new_err(format!(
                    "{role}[{index}] must be int, float, or None; bool is not numeric"
                )));
            }
            value.extract::<f64>().map(Some)
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(NumericValues::nullable(role, values))
}

pub(crate) fn category(value: &Bound<'_, PyAny>, role: &str) -> PyResult<CategoryValues> {
    let values = entries(value, role)?
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            if value.is_none() {
                Ok(None)
            } else {
                value.extract::<String>().map(Some).map_err(|_| {
                    PyTypeError::new_err(format!("{role}[{index}] must be str or None"))
                })
            }
        })
        .collect::<PyResult<Vec<_>>>()?;
    CategoryValues::nullable(role, values).map_err(crate::native_error)
}

pub(crate) fn ticks(
    value: &Bound<'_, PyAny>,
) -> PyResult<Vec<AxisTick<lichtung_plot::coordinates::AxisValue>>> {
    entries(value, "ticks")?
        .into_iter()
        .map(|entry| {
            let pair = entry.cast::<PyTuple>()?;
            if pair.len() != 2 {
                return Err(PyTypeError::new_err(
                    "each exact tick must be a (position, label) tuple",
                ));
            }
            let position = crate::values::data::capture_axis_value(&pair.get_item(0)?)?;
            Ok(AxisTick::new(
                position,
                pair.get_item(1)?.extract::<String>()?,
            ))
        })
        .collect()
}
