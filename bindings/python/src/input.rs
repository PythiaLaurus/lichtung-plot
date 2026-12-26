//! Binding-time input snapshots; foreign work never borrows a Python owner.

pub(crate) mod alpha;
mod array;
mod arrow;
pub(crate) mod bar_controls;
mod binding;
mod external;
pub(crate) use binding::defaults;
mod cells;
mod channels;
pub(crate) use cells::{annotation_values, display_mask, PyCellValues};
pub(crate) use channels::Booleans;
mod columns;
mod facets;
mod families;
mod geometry;
pub(crate) mod labels;
mod layers;
mod pandas;
pub(crate) mod panel;
pub(crate) mod polars;
mod quantity;
pub(crate) mod recipe;
mod selectors;
mod significance;
mod table;
mod wide;

pub(crate) use alpha::{
    alpha_number, fill_alpha, fill_alpha_bins, line_alpha, point_alpha, AlphaBinsArgs,
    AlphaInputArgs, AlphaMapArgs, AlphaRequestArgs, AlphaSourceArgs,
};
pub(crate) use binding::{scatter, source_rows, source_rows_cells};

pub(crate) fn independent_rows(
    value: &pyo3::Bound<'_, pyo3::PyAny>,
) -> pyo3::PyResult<lichtung_plot::data::SourceRows> {
    binding::capture_rows(&mut InputRoots::default(), value, &mut Vec::new(), |_| {
        Ok(())
    })
}
pub(crate) use channels::{
    bound_numeric, column_labels, direct_numeric, estimate_status, estimate_status_boolean,
    estimate_status_categorical, group, group_cells, group_columns, highlight_cells, hue,
    hue_cells, hue_columns, line_color, line_width, normal_band, normals, point_color_categorical,
    point_color_components, point_color_numeric, point_radius, point_size, series, series_cells,
    series_columns, stage_funnel_series, waterfall_base, x_labels, y_labels, LayerBinder,
};
pub(crate) use columns::{
    bootstrap_units, direct_axis, direct_group_axis, direct_profile_axis, direct_profile_numeric,
    discrete_key_layer_column,
};
pub(crate) use facets::{
    facet_axes, facet_axes_mode, facet_column, facet_column_cells, facet_columns_column,
    facet_columns_row, facet_columns_wrap, facet_empty_mode, facet_empty_name, facet_grid,
    facet_grid_cells, facet_grid_column_cells, facet_grid_columns_column,
    facet_grid_columns_column_cells, facet_grid_columns_row, facet_grid_columns_row_cells,
    facet_grid_row_cells, facet_order, facet_order_keys, facet_row, facet_row_cells, facet_scales,
    facet_shrink_bool, facet_space, facet_space_mode, facet_space_name, facet_wrap,
    facet_wrap_cells,
};
pub(crate) use families::{
    area, bar, bar_counts, bar_heights, bar_matrix, bar_spans, beeswarm, calendar_heatmap,
    coefficient, covariance_ellipse, data_ellipse, density, density_curve, dotplot, dumbbell, ecdf,
    errorbar, eventplot, eventplot_lane, eventplot_line_lengths, eventplot_line_offsets,
    fill_between, fill_between_where, forest, horizon, horizontal_bar, horizontal_bar_counts,
    horizontal_bar_heights, horizontal_bar_spans, indicator, interaction, line_path,
    line_path_columns, marginal, membership_plot, membership_weights, ohlc,
    parse_calendar_timezone, partial_dependence, point_interval, point_interval_levels, qq,
    regression, ribbon, ribbon_where, ridgeline, rugplot, sample_sets, scatter_cells, set_weights,
    stacked_bar, stacked_horizontal_bar, stackplot, stage_funnel, stairs, stem, step, strip,
    summary_line, timeline, timeline_lane, timeline_lane_extent, trajectory, waffle, waterfall,
    AreaArgs, BarArgs, BarCountsArgs, BarHeightsArgs, BarMatrixArgs, BarSpansArgs, BeeswarmArgs,
    BoxenplotArgs, BoxenplotSummaryArgs, BoxplotArgs, BoxplotSummaryArgs, CalendarHeatmapArgs,
    CoefficientArgs, CoordinatePairArgs, CovarianceEllipseArgs, DataEllipseArgs, DensityArgs,
    DensityCurveArgs, DependenceArgs, DotplotArgs, DumbbellArgs, EcdfArgs, ErrorbarArgs,
    EventplotArgs, FillBetweenArgs, ForestArgs, HeatmapArgs, HistogramArgs, HorizonArgs,
    HorizontalBarArgs, IndicatorArgs, InteractionArgs, LineArgs, LinePathArgs, MarginalArgs,
    MatrixArgs, MembershipArgs, OhlcArgs, PointIntervalArgs, PreparedWeights, QqArgs,
    RaincloudArgs, RegressionArgs, RibbonArgs, RidgelineArgs, RugplotArgs, StackedBarArgs,
    StackedHorizontalBarArgs, StackplotArgs, StageFunnelArgs, StairsArgs, StemArgs, StepArgs,
    StripArgs, SummaryLineArgs, TimelineArgs, TrajectoryArgs, ViolinArgs, ViolinCurvesArgs,
    WaterfallArgs,
};
pub(crate) use geometry::{
    composite_precomputed_kde, histogram, owned_boxenplot_summary, owned_boxplot_summary,
    owned_raincloud, owned_ridgeline_curves, owned_violin_curves, raincloud,
};
pub(crate) use layers::{
    bar_point_layer, horizontal_bar_point_layer, line_point_layer, BarPointLayerArgs,
    LinePointLayerArgs,
};
pub(crate) use selectors::{mapping_start, register};
pub(crate) use significance::{
    significance_attached, significance_pairwise, AttachedArgs, PairwiseArgs, ResultMarksArgs,
    ResultScopeArgs, ResultSourceArgs, ResultTargetArgs,
};
pub(crate) use table::columns as table_columns;
pub(crate) use table::rows as table_rows;
pub(crate) mod confusion;
pub(crate) use confusion::{confusion_matrix, ConfusionArgs};
pub(crate) use wide::{
    boxenplot, boxenplot_summary_data, boxplot, boxplot_summary_data, heatmap, line, line_band,
    line_band_levels, matrix, ridgeline_curves_data, violin, violin_curves_data,
};

use lichtung_plot::{
    coordinates::{AxisTick, AxisValue},
    data::{DataSourceRef, RawKey},
    CategoryValues, NumericValues, Text,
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

    pub(crate) fn try_map_native(
        self,
        edit: impl FnOnce(Plot<K>) -> lichtung_plot::Result<Plot<K>>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: edit(self.native).map_err(crate::native_error)?,
            origin: self.origin,
        })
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
    auxiliary: Vec<Self>,
    source: Option<Py<PyAny>>,
    keys: Option<Py<PyDict>>,
    source_ref: Option<DataSourceRef>,
    field_keys: std::collections::BTreeMap<String, std::sync::Arc<(RawKey, String)>>,
}

impl InputRoots {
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
            auxiliary: self.auxiliary.iter().map(|r| r.clone_ref(py)).collect(),
            source: self.source.as_ref().map(|source| source.clone_ref(py)),
            keys: self.keys.as_ref().map(|keys| keys.clone_ref(py)),
            source_ref: self.source_ref.clone(),
            field_keys: self.field_keys.clone(),
        }
    }

    /// Clone the Python key registry without retaining the source table.
    pub(crate) fn detached(&self, py: Python<'_>) -> Self {
        Self {
            auxiliary: self.auxiliary.iter().map(|r| r.detached(py)).collect(),
            source: None,
            keys: self.keys.as_ref().map(|keys| keys.clone_ref(py)),
            source_ref: self.source_ref.clone(),
            field_keys: self.field_keys.clone(),
        }
    }

    /// Canvas panels keep native selectors and display labels for readback,
    /// without the foreign lookup table or its original Python key objects.
    pub(crate) fn into_panel(mut self) -> Self {
        for root in self.auxiliary.drain(..) {
            self.field_keys.extend(root.field_keys);
        }
        self.source = None;
        self.keys = None;
        self
    }

    pub(crate) fn from_source_with_ref(
        data: Option<&Bound<'_, PyAny>>,
        source_ref: Option<DataSourceRef>,
    ) -> Self {
        Self {
            auxiliary: Vec::new(),
            source: data.map(|d| d.clone().unbind()),
            keys: None,
            source_ref,
            field_keys: std::collections::BTreeMap::new(),
        }
    }

    /// Resolve a categorical `split` argument strictly against `self.source` (never
    /// consulting another plot's data source!), using the shared selector protocol for
    /// 2D NumPy / pandas / Polars tables, or snapshot an explicit direct vector verbatim.
    pub(crate) fn resolve_category_strict(
        &self,
        value: &Bound<'_, PyAny>,
        role: &'static str,
        copies: usize,
        row_scoped: bool,
    ) -> PyResult<CategoryValues> {
        let py = value.py();
        let is_direct = binding::direct_container(value)?
            || value.is_instance_of::<crate::values::data::PyCategoryValues>();
        if is_direct {
            let mut staged = self.stage(py)?;
            let mut aliases = Vec::new();
            let scalar = columns::Scalar::prepare(
                None,
                value,
                array::Role::Category,
                role,
                &mut staged,
                &mut aliases,
            )?;
            return scalar.category(role);
        }
        let Some(src) = self.source.as_ref() else {
            if let Ok(col_name) = value.extract::<&str>() {
                return Err(crate::data_error(format!(
                    "{role}: column name {col_name:?} cannot be resolved because the overlaid source has no bound data table (it never falls back to the host plot's data)"
                )));
            }
            let mut staged = self.stage(py)?;
            let mut aliases = Vec::new();
            let scalar = columns::Scalar::prepare(
                None,
                value,
                array::Role::Category,
                role,
                &mut staged,
                &mut aliases,
            )?;
            return scalar.category(role);
        };
        let src_bound = src.bind(py);
        if is_table_source(src_bound)? {
            let mut staged = self.stage(py)?;
            let mut aliases = Vec::new();
            let table = binding::Source::new(src_bound)?;
            let result = resolve_table_category(
                &table,
                value,
                role,
                copies,
                row_scoped,
                &mut staged,
                &mut aliases,
            )?;
            table.verify()?;
            return Ok(result);
        }
        let mut staged = self.stage(py)?;
        resolve_mapping_category(src_bound, value, role, &mut staged)
    }

    /// Resolve a crossed `(split_row, split_column)` pair against one staged batch of `self.source`.
    pub(crate) fn resolve_category_pair_strict(
        &self,
        first: &Bound<'_, PyAny>,
        first_role: &'static str,
        second: &Bound<'_, PyAny>,
        second_role: &'static str,
        copies: usize,
        row_scoped: bool,
    ) -> PyResult<(CategoryValues, CategoryValues)> {
        let py = first.py();
        let first_direct = binding::direct_container(first)?
            || first.is_instance_of::<crate::values::data::PyCategoryValues>();
        let second_direct = binding::direct_container(second)?
            || second.is_instance_of::<crate::values::data::PyCategoryValues>();
        if !first_direct && !second_direct {
            if let Some(src) = self.source.as_ref() {
                let src_bound = src.bind(py);
                if is_table_source(src_bound)? {
                    let mut staged = self.stage(py)?;
                    let mut aliases = Vec::new();
                    let table = binding::Source::new(src_bound)?;
                    let a = resolve_table_category(
                        &table,
                        first,
                        first_role,
                        copies,
                        row_scoped,
                        &mut staged,
                        &mut aliases,
                    )?;
                    let b = resolve_table_category(
                        &table,
                        second,
                        second_role,
                        copies,
                        row_scoped,
                        &mut staged,
                        &mut aliases,
                    )?;
                    table.verify()?;
                    return Ok((a, b));
                }
                let mut staged = self.stage(py)?;
                let a = resolve_mapping_category(src_bound, first, first_role, &mut staged)?;
                let b = resolve_mapping_category(src_bound, second, second_role, &mut staged)?;
                return Ok((a, b));
            }
        }
        let a = self.resolve_category_strict(first, first_role, copies, row_scoped)?;
        let b = self.resolve_category_strict(second, second_role, copies, row_scoped)?;
        Ok((a, b))
    }

    fn capture_source(&mut self) -> DataSourceRef {
        self.source_ref
            .get_or_insert_with(DataSourceRef::capture)
            .clone()
    }

    pub(crate) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.auxiliary {
            root.traverse(visit)?;
        }
        if let Some(source) = &self.source {
            visit.call(source)?;
        }
        if let Some(keys) = &self.keys {
            // The dict, not this Rust object, owns/traverses its key/value edges.
            visit.call(keys)?;
        }
        Ok(())
    }

    pub(crate) fn stage(&self, py: Python<'_>) -> PyResult<Self> {
        self.stage_capture(py, true)
    }

    fn stage_capture(&self, py: Python<'_>, recapture: bool) -> PyResult<Self> {
        // This is deliberately separate from the borrow-safe INCREF-only snapshot.
        Ok(Self {
            auxiliary: self.auxiliary.iter().map(|r| r.clone_ref(py)).collect(),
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

fn is_table_source(src_bound: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(external::is_table(src_bound)?
        || instance(src_bound, "pandas", "DataFrame")?
        || instance(src_bound, "polars", "DataFrame")?
        || (instance(src_bound, "numpy", "ndarray")?
            && src_bound
                .getattr("ndim")
                .and_then(|n| n.extract::<usize>())
                .ok()
                == Some(2)))
}

fn resolve_table_category(
    table: &binding::Source<'_>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    copies: usize,
    row_scoped: bool,
    staged: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    let py = value.py();
    let polars = matches!(table, binding::Source::Polars { .. });
    let scalar = columns::Scalar::prepare(
        Some(table),
        value,
        array::Role::Category,
        role,
        staged,
        aliases,
    )
    .map_err(|err| {
        if err.is_instance_of::<pyo3::exceptions::PyKeyError>(py) {
            if let Ok(col_name) = value.extract::<&str>() {
                return crate::data_error(format!(
                    "{role}: column {col_name:?} was not found in the overlaid plot's own data source (never resolved from the host plot)"
                ));
            }
        }
        err
    })?;
    Ok(scalar.adopt_rows(scalar.category_on_route(role, copies, polars)?, row_scoped))
}

fn resolve_mapping_category(
    src_bound: &Bound<'_, PyAny>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    staged: &mut InputRoots,
) -> PyResult<CategoryValues> {
    let py = value.py();
    let mapping = PyModule::import(py, "collections.abc")?.getattr("Mapping")?;
    let is_mapping = src_bound.is_instance(&mapping)?;
    let (target, selection) = if let Ok(col_name) = value.extract::<&str>() {
        let col = src_bound.get_item(col_name).map_err(|_| {
            crate::data_error(format!(
                "{role}: column {col_name:?} was not found in the overlaid plot's own data source (never resolved from the host plot)"
            ))
        })?;
        let sel = if is_mapping {
            mapping_key_slot(src_bound, value, col_name)?
        } else {
            None
        };
        (col, sel)
    } else if is_mapping
        && !value.is_instance_of::<pyo3::types::PyList>()
        && src_bound.contains(value).unwrap_or(false)
    {
        let col = src_bound.get_item(value)?;
        let label = value.str()?.to_string();
        let sel = mapping_key_slot(src_bound, value, &label)?;
        (col, sel)
    } else {
        (value.clone(), None)
    };
    let mut aliases = Vec::new();
    let scalar = columns::Scalar::prepare(
        None,
        &target,
        array::Role::Category,
        role,
        staged,
        &mut aliases,
    )?;
    let values = scalar.category(role)?;
    if let Some((key, label, slot, width)) = selection {
        let len = values.len();
        let origin = lichtung_plot::data::DataSourceInfo::selected(
            staged.capture_source(),
            lichtung_plot::data::BindingSelector::Key(key.clone()),
            Some(vec![key.clone()]),
            vec![slot],
            vec![len, width],
            vec![len],
        )
        .with_selected_names(vec![label.clone()])
        .map_err(crate::native_error)?;
        return lichtung_plot::data::CapturedValue::retain(values, origin, 1, Some((key, label)))
            .map_err(crate::native_error);
    }
    Ok(values)
}

fn mapping_key_slot(
    table: &Bound<'_, PyAny>,
    key_obj: &Bound<'_, PyAny>,
    label: &str,
) -> PyResult<Option<(RawKey, String, usize, usize)>> {
    let raw_key = crate::values::data::capture_key(key_obj)?;
    let keys_iter = table.call_method0("keys")?.try_iter()?;
    let mut slot = None;
    let mut total = 0_usize;
    for entry in keys_iter {
        let entry = entry?;
        if slot.is_none() && entry.eq(key_obj).unwrap_or(false) {
            slot = Some(total);
        }
        total += 1;
    }
    Ok(slot.map(|idx| (raw_key, label.to_owned(), idx, total)))
}

pub(crate) fn mapping_source_ref(data: &Bound<'_, PyAny>) -> PyResult<Option<DataSourceRef>> {
    let mapping = PyModule::import(data.py(), "collections.abc")?.getattr("Mapping")?;
    if data.is_instance(&mapping)? {
        Ok(Some(DataSourceRef::capture()))
    } else {
        Ok(None)
    }
}

pub(crate) fn try_direct_temporal_axis(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<Option<lichtung_plot::data::AxisValues>> {
    let mut roots = InputRoots::default();
    let mut aliases = Vec::new();
    columns::try_temporal_axis(None, value, role, 1, &mut roots, &mut aliases)
}

/// Constructor-only callback pins travel with the first native declaration.
/// Subsequent input transactions leave independent policy slots unchanged.
pub(crate) struct InitialPlot<K: kind::Marker> {
    pub(crate) prepared: Prepared<K>,
    pub(crate) summary: crate::callbacks::CallbackRoots,
    pub(crate) interval: crate::callbacks::CallbackRoots,
}

impl<K: kind::Marker> From<Prepared<K>> for InitialPlot<K> {
    fn from(prepared: Prepared<K>) -> Self {
        Self {
            prepared,
            summary: Vec::new(),
            interval: Vec::new(),
        }
    }
}

pub(crate) struct Prepared<K: kind::Marker> {
    pub(crate) config: Config<K>,
    pub(crate) roots: InputRoots,
}

pub(crate) fn interval_matrix(
    value: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<lichtung_plot::data::NdArray<f64, 2>> {
    if let Ok(arr) = value.cast::<crate::values::data::PyNdArray>() {
        if let lichtung_plot::data::ArrayValues::F64D2(nd) = &arr.try_borrow()?.native {
            return Ok(nd.clone());
        }
        return Err(crate::data_error(format!(
            "interval_bands: {role} NdArray must be a 2D float64 array"
        )));
    }
    if instance(value, "numpy", "ndarray")? {
        let (scratch, rank) = array::numpy(value)?;
        if rank != 2 {
            return Err(crate::data_error(format!(
                "interval_bands: {role} must be a 2D array"
            )));
        }
        let values = scratch.numeric()?;
        return lichtung_plot::data::NdArray::nullable(
            [values.nrows(), values.ncols()],
            values.into_iter().collect(),
        )
        .map_err(crate::native_error);
    }
    let mut cells = Vec::new();
    let mut rows = 0;
    let mut columns = None;
    for row in value.try_iter()? {
        let start = cells.len();
        for cell in row?.try_iter()? {
            let cell = cell?;
            if cell.is_instance_of::<pyo3::types::PyBool>() || instance(&cell, "numpy", "bool_")? {
                return Err(crate::data_error(format!(
                    "interval_bands: {role} entries must be numeric, not Boolean"
                )));
            }
            cells.push(cell.extract::<Option<f64>>()?);
        }
        let width = cells.len() - start;
        if columns.get_or_insert(width) != &width {
            return Err(crate::data_error(format!(
                "interval_bands: {role} row {rows} has inconsistent length {width}"
            )));
        }
        rows += 1;
    }
    lichtung_plot::data::NdArray::nullable([rows, columns.unwrap_or(0)], cells)
        .map_err(crate::native_error)
}

pub(crate) fn interval_levels(value: &Bound<'_, PyAny>) -> PyResult<lichtung_plot::NumericValues> {
    if value.is_instance_of::<pyo3::types::PyList>()
        || value.is_instance_of::<pyo3::types::PyTuple>()
        || value.is_instance_of::<crate::values::data::PyNumericValues>()
        || value.is_instance_of::<crate::values::data::access::PyAxisValues>()
        || instance(value, "numpy", "ndarray")?
        || instance(value, "polars", "Series")?
        || instance(value, "pandas", "Series")?
    {
        return direct_numeric(value, "levels", "levels");
    }
    let items = value.try_iter()?.collect::<PyResult<Vec<_>>>()?;
    direct_numeric(
        pyo3::types::PyList::new(value.py(), items)?.as_any(),
        "levels",
        "levels",
    )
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

pub(crate) fn histogram_edge_values(value: &Bound<'_, PyAny>) -> PyResult<Vec<f64>> {
    let mut edges = Vec::new();
    for edge in value.try_iter()? {
        if edges.len() > lichtung_plot::stats::HistogramBins::MAX_BINS {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "histogram has too many bin edges",
            ));
        }
        edges
            .try_reserve(1)
            .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
        edges.push(numeric_argument(&edge?)?);
    }
    Ok(edges)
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

pub(crate) fn integer_cells(
    cells: Vec<Bound<'_, PyAny>>,
    alias: &str,
    role: &str,
) -> PyResult<lichtung_plot::data::IntegerValues> {
    use lichtung_plot::data::IntegerValues;
    let mut values = Vec::with_capacity(cells.len());
    for (slot, cell) in cells.into_iter().enumerate() {
        if cell.is_none() {
            values.push(None);
        } else {
            match crate::values::data::capture_key(&cell)? {
                RawKey::Integer(value) => values.push(Some(value)),
                _ => {
                    return Err(PyTypeError::new_err(format!(
                        "{role} requires exact integer values; got {} at slot {slot}",
                        cell.repr()?
                    )));
                }
            }
        }
    }
    IntegerValues::nullable(alias, values).map_err(crate::native_error)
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

pub(crate) type PixelNumericGrid = (usize, usize, Vec<Option<f64>>);

pub(crate) fn extract_pixel_numeric_grid(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<PixelNumericGrid>> {
    if instance(value, "numpy", "ndarray")? {
        let (scratch, rank) = array::numpy(value)?;
        if rank != 2 {
            return Err(crate::data_error(format!(
                "numeric PixelData array must be two-dimensional; got rank {rank}"
            )));
        }
        let grid = scratch.numeric()?;
        let (rows, cols) = grid.dim();
        let mut flat = Vec::new();
        let total = rows
            .checked_mul(cols)
            .ok_or_else(|| crate::data_error("numeric PixelData size overflow"))?;
        flat.try_reserve_exact(total)
            .map_err(|error| crate::data_error(format!("pixel grid reservation: {error}")))?;
        for r in 0..rows {
            for c in 0..cols {
                flat.push(grid[[r, c]]);
            }
        }
        return Ok(Some((rows, cols, flat)));
    }
    if instance(value, "pandas", "DataFrame")? || instance(value, "polars", "DataFrame")? {
        let source = binding::Source::new(value)?;
        let (rows, cols) = source.shape();
        if rows == 0 || cols == 0 {
            return Err(crate::data_error(format!(
                "numeric PixelData table must be non-empty; got [{rows}, {cols}]"
            )));
        }
        let mut columns = Vec::with_capacity(cols);
        for j in 0..cols {
            columns.push(source.numpy_column(j, array::Role::Numeric)?.numeric()?);
        }
        let total = rows
            .checked_mul(cols)
            .ok_or_else(|| crate::data_error("numeric PixelData size overflow"))?;
        let mut flat = Vec::new();
        flat.try_reserve_exact(total)
            .map_err(|error| crate::data_error(format!("pixel grid reservation: {error}")))?;
        for r in 0..rows {
            for col in &columns {
                flat.push(col[[r, 0]]);
            }
        }
        return Ok(Some((rows, cols, flat)));
    }
    Ok(None)
}

pub(crate) fn extract_pixel_rgba8_array(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<(usize, usize, Vec<u8>)>> {
    if instance(value, "numpy", "ndarray")? {
        return array::numpy_rgba8(value).map(Some);
    }
    Ok(None)
}

pub(crate) fn display_ticks(value: &Bound<'_, PyAny>) -> PyResult<Vec<(AxisValue, Text)>> {
    tick_entries(value, |position, label| {
        Ok((position, crate::values::text_value(label)?))
    })
}

/// Floating and local axis options still require literal labels.
pub(crate) fn ticks(value: &Bound<'_, PyAny>) -> PyResult<Vec<AxisTick<AxisValue>>> {
    tick_entries(value, |position, label| {
        Ok(AxisTick::new(position, label.extract::<String>()?))
    })
}

fn tick_entries<T>(
    value: &Bound<'_, PyAny>,
    capture: impl Fn(AxisValue, &Bound<'_, PyAny>) -> PyResult<T>,
) -> PyResult<Vec<T>> {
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
            capture(position, &pair.get_item(1)?)
        })
        .collect()
}
