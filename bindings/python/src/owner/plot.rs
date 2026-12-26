//! Mutable Python Plot handles over one exact-family native configuration.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::operation::{self, PyCancelToken};
use lichtung_plot::operation::OperationOptions;
use lichtung_plot::{self as core, kind};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::{
    annotations,
    components::{self, Owner as _},
    native_snapshot, policy, CallbackSlot, ComponentRoots, NativePlot, PlacementRoots, PlotRoots,
    RootCapture, TableRoots,
};
use crate::callbacks::{self, CallbackRoots};
use crate::input::{
    self, AlphaBinsArgs, AlphaInputArgs, AlphaMapArgs, AlphaRequestArgs, AlphaSourceArgs,
    AttachedArgs, BarPointLayerArgs, LinePointLayerArgs, PairwiseArgs, ResultMarksArgs,
    ResultScopeArgs, ResultSourceArgs, ResultTargetArgs,
};
use crate::output::PyOutput;
use crate::owner::composition::{PyComposite, PyPlacement};
use crate::values::component::{ComponentKind, ComponentSnapshot, FixedMedia, PyPlotComponent};
use crate::values::composition::{load_image_asset, PyImageAsset};
use crate::values::elements::{extract_geometry_snapshot, PyElement};
use crate::values::numeric::coords::PyAxisWindow2D;
use crate::values::numeric::scale::{extract_aspect, extract_axis_scale};
use crate::values::numeric::{
    PyAxis, PyAxisInterval, PyGridLines, PyMinorTicks, PyNumericFormat, PyTickGeneration, PyTicks,
    PyTimeTicks,
};
use crate::values::object_model::PyDrawnElement;
use crate::values::text_owners::PyTextPanel;
use crate::values::units::{extract_target, extract_unit, PyEquivalency, PyUnit, PyUnitTarget};
use crate::values::{
    self, PyAlphaEncoding, PyHistogramGeometry, PyInteractionStyle, PyLabels, PyLegend,
    PyLegendEntry, PyLegendGroup, PyLegendSymbol, PyRaincloudGeometry, PySignificanceMarkStyle,
    PyText, PyTextLayout, PyTheme, TextIntent,
};

type PhysicalLimits = ((f64, Option<PyUnit>), (f64, Option<PyUnit>));

mod matrix;
pub(super) use matrix::MatrixRoots;
mod regions;
pub(super) use regions::RegionBinding;

// There is one active color mapping per panel and layer. Callback ownership
// is independent of whether the caller used Color or its concrete channel.
// The original reference still goes to the core for channel validation.
fn color_format_slot(reference: &core::scales::ScaleRef) -> CallbackSlot {
    use core::scales::{ScaleChannel, ScaleRef};
    if reference.panel().is_root()
        && reference.slot() == core::elements::LayerSlot::Primary
        && reference.component_index().is_none()
    {
        return CallbackSlot::ColorFormat;
    }
    let mut key = ScaleRef::at(
        reference.panel().clone(),
        reference.slot(),
        ScaleChannel::Color,
    );
    if let Some(index) = reference.component_index() {
        key = key.component(index);
    }
    CallbackSlot::DynamicFormat(core::formatting::NumericTarget::color_label_for(key))
}

#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive target parser for all numeric format locations"
)]
fn numeric_target(
    name: &str,
    variable: Option<&Bound<'_, PyAny>>,
    owner: Option<&Bound<'_, PyAny>>,
) -> PyResult<(core::formatting::NumericTarget, CallbackSlot)> {
    use core::formatting::NumericTarget as Target;
    if name == "matrix_tick" {
        if owner.is_some() {
            return Err(PyValueError::new_err(
                "target='matrix_tick' uses variable=, not owner=",
            ));
        }
        let variable = variable.ok_or_else(|| {
            PyValueError::new_err("target='matrix_tick' requires an original variable key")
        })?;
        let key = values::data::capture_key(variable)?;
        return Ok((
            Target::matrix_tick(key.clone()),
            CallbackSlot::MatrixFormat(key),
        ));
    }
    if variable.is_some() {
        return Err(PyValueError::new_err(format!(
            "numeric format target {name:?} does not accept variable"
        )));
    }
    match name {
        "secondary_tick" | "secondary_minor_tick" => {
            let owner_obj = owner.ok_or_else(|| {
                PyValueError::new_err(format!("target={name:?} requires owner=AxisRef"))
            })?;
            let axis_ref = crate::values::numeric::coords::extract_axis_ref(owner_obj)?;
            let target = if name == "secondary_tick" {
                Target::secondary_tick(axis_ref)
            } else {
                Target::secondary_minor_tick(axis_ref)
            };
            return Ok((target.clone(), CallbackSlot::DynamicFormat(target)));
        }
        "floating_tick" | "floating_minor_tick" => {
            let owner_obj = owner.ok_or_else(|| {
                PyValueError::new_err(format!(
                    "target={name:?} requires owner=<name str | AxisRef.floating(name)>"
                ))
            })?;
            let fname = if let Ok(s) = owner_obj.extract::<String>() {
                s
            } else if let Ok(ar) =
                owner_obj.extract::<PyRef<'_, crate::values::numeric::coords::PyAxisRef>>()
            {
                match &ar.native {
                    core::coordinates::AxisRef::Floating(s) => s.clone(),
                    _ => {
                        return Err(PyValueError::new_err(
                            "floating target owner AxisRef must be AxisRef.floating(name)",
                        ));
                    }
                }
            } else {
                return Err(PyTypeError::new_err(
                    "floating target owner must be a str name or AxisRef.floating(name)",
                ));
            };
            let target = if name == "floating_tick" {
                Target::floating_tick(fname)
            } else {
                Target::floating_minor_tick(fname)
            };
            return Ok((target.clone(), CallbackSlot::DynamicFormat(target)));
        }
        "color_label" if owner.is_some() => {
            let sref = owner
                .expect("owner present")
                .extract::<PyRef<'_, crate::values::numeric::coords::PyScaleRef>>()?;
            let target = Target::color_label_for(sref.native.clone());
            return Ok((target, color_format_slot(&sref.native)));
        }
        "table_value" => {
            let owner_obj = owner.ok_or_else(|| {
                PyValueError::new_err(
                    "target='table_value' requires owner=<original table column key>",
                )
            })?;
            let key = values::data::capture_key(owner_obj)?;
            let target = Target::table_value(key.clone());
            return Ok((target.clone(), CallbackSlot::DynamicFormat(target)));
        }
        _ => {}
    }
    if owner.is_some() {
        return Err(PyValueError::new_err(format!(
            "numeric format target {name:?} does not accept owner"
        )));
    }
    Ok(match name {
        "x_tick" => (Target::X_TICK, CallbackSlot::XFormat),
        "y_tick" => (Target::Y_TICK, CallbackSlot::YFormat),
        "x_minor_tick" => (Target::X_MINOR_TICK, CallbackSlot::XMinorFormat),
        "y_minor_tick" => (Target::Y_MINOR_TICK, CallbackSlot::YMinorFormat),
        "color_label" => (Target::COLOR_LABEL, CallbackSlot::ColorFormat),
        "point_size_label" => (Target::POINT_SIZE_LABEL, CallbackSlot::PointSizeFormat),
        "line_width_label" => (Target::LINE_WIDTH_LABEL, CallbackSlot::LineWidthFormat),
        "cell_value" => (Target::CELL_VALUE, CallbackSlot::HeatmapValues),
        "confusion_proportion" => (
            Target::CONFUSION_PROPORTION,
            CallbackSlot::ConfusionProportion,
        ),
        "estimate_label" => (Target::ESTIMATE_LABEL, CallbackSlot::EstimateLabels),
        "bar_label" => (Target::BAR_LABEL, CallbackSlot::BarLabels),
        "indicator_number" => (Target::INDICATOR_NUMBER, CallbackSlot::IndicatorNumber),
        "indicator_delta" => (Target::INDICATOR_DELTA, CallbackSlot::IndicatorDelta),
        "total" => (Target::TOTAL, CallbackSlot::TotalFormat),
        "stage_value" => (Target::STAGE_VALUE, CallbackSlot::StageValueFormat),
        "stage_percent" => (Target::STAGE_PERCENT, CallbackSlot::StagePercentFormat),
        "point_alpha_label" => (Target::POINT_ALPHA_LABEL, CallbackSlot::PointAlphaFormat),
        "line_alpha_label" => (Target::LINE_ALPHA_LABEL, CallbackSlot::LineAlphaFormat),
        "fill_alpha_label" => (Target::FILL_ALPHA_LABEL, CallbackSlot::FillAlphaFormat),
        _ => {
            return Err(PyValueError::new_err(format!(
                "unknown numeric format target {name:?}"
            )))
        }
    })
}

fn inset_facet_panels(native: &NativePlot) -> PyResult<Option<Vec<core::layout::PanelPath>>> {
    macro_rules! selected {
        ([$($kind:ident),+] $native:expr) => {
            match $native {
                $(NativePlot::$kind(config) => {
                    if config.native.get_facet().is_none() {
                        Ok(None)
                    } else {
                        match config
                            .native
                            .select_panels(&core::layout::PanelSelection::new())
                            .map_err(crate::native_error)?
                        {
                            core::elements::ViewTarget::Members(paths) => Ok(Some(paths)),
                            _ => unreachable!("select_panels returns explicit member paths"),
                        }
                    }
                }),+,
                _ => Ok(None),
            }
        };
    }
    selected!(
        [
            Scatter, Strip, Histogram, Density, Ecdf, Stackplot, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem,
            Interaction, Coefficient, Forest, Dumbbell, Heatmap, CalendarHeatmap, Bar, HorizontalBar,
            StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Raincloud, Regression,
            Beeswarm, Waterfall, StageFunnel, Drawing
        ]
        native
    )
}

fn unique_panel_paths(
    paths: &[core::layout::PanelPath],
    keep: impl Fn(&core::layout::PanelPath) -> bool,
) -> PyResult<Vec<core::layout::PanelPath>> {
    let mut seen = HashSet::new();
    seen.try_reserve(paths.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    let mut selected = Vec::new();
    selected
        .try_reserve(paths.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for path in paths {
        if keep(path) && seen.insert(path) {
            selected.push(path.clone());
        }
    }
    Ok(selected)
}

fn parse_stage_funnel_denominators(
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<core::plots::StageFunnelDenominator>> {
    let Some(value) = value.filter(|v| !v.is_none()) else {
        return Ok(Vec::new());
    };
    if value.is_instance_of::<pyo3::types::PyBytes>() {
        return Err(PyTypeError::new_err(
            "percent_labels expects a denominator string or sequence of denominator strings, not bytes",
        ));
    }
    if let Ok(single) = value.extract::<String>() {
        let parsed = core::plots::StageFunnelDenominator::parse(&single)
            .map_err(|err| PyValueError::new_err(err.to_string()))?;
        return Ok(vec![parsed]);
    }
    let iter = value.try_iter().map_err(|_| {
        PyTypeError::new_err(
            "percent_labels expects None, a denominator string, or an iterable of denominator strings",
        )
    })?;
    let mut out = Vec::new();
    for item in iter {
        let item = item?;
        let name: String = item.extract().map_err(|_| {
            PyTypeError::new_err("each percent_labels entry must be a string denominator")
        })?;
        let parsed = core::plots::StageFunnelDenominator::parse(&name)
            .map_err(|err| PyValueError::new_err(err.to_string()))?;
        if !out.contains(&parsed) {
            out.push(parsed);
        }
    }
    Ok(out)
}

fn inset_options(
    connectors: bool,
    source_window: Option<core::coordinates::AxisWindow2D>,
    facet_present: bool,
    view_target: Option<core::elements::ViewTarget>,
) -> core::InsetOptions {
    let mut options = core::InsetOptions::default().connectors(connectors);
    if let Some(window) = source_window {
        options = options.source_window(window);
    }
    match (facet_present, view_target) {
        (true, Some(core::elements::ViewTarget::Facet(cell))) => options.facet(cell),
        (_, Some(target)) => options.target(target),
        (_, None) => options,
    }
}

fn inset_occurrence_selection(
    native: &NativePlot,
    target: Option<&core::elements::ViewTarget>,
) -> PyResult<(Vec<core::layout::PanelPath>, bool)> {
    match target {
        None => Ok((vec![core::layout::PanelPath::root()], false)),
        Some(core::elements::ViewTarget::Facet(cell)) => Ok((
            vec![core::layout::PanelPath::root().facet(cell.clone())],
            true,
        )),
        Some(core::elements::ViewTarget::Members(paths)) => {
            if !paths.is_empty() && paths.iter().all(core::layout::PanelPath::is_root) {
                Ok((vec![core::layout::PanelPath::root()], false))
            } else {
                Ok((unique_panel_paths(paths, |_| true)?, true))
            }
        }
        Some(core::elements::ViewTarget::Each) => match inset_facet_panels(native)? {
            Some(panels) => Ok((panels, true)),
            None => Ok((vec![core::layout::PanelPath::root()], false)),
        },
        _ => Ok((Vec::new(), false)),
    }
}

fn inset_selected_panels(
    occupied: Option<&[core::layout::PanelPath]>,
    occupied_index: Option<&HashSet<&core::layout::PanelPath>>,
    target: Option<&core::elements::ViewTarget>,
) -> PyResult<Vec<core::layout::PanelPath>> {
    match (occupied, occupied_index, target) {
        (None, _, None | Some(core::elements::ViewTarget::Each)) => {
            Ok(vec![core::layout::PanelPath::root()])
        }
        (Some(occupied), _, Some(core::elements::ViewTarget::Each)) => {
            let mut selected = Vec::new();
            selected
                .try_reserve(occupied.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            selected.extend_from_slice(occupied);
            Ok(selected)
        }
        (Some(_), Some(index), Some(core::elements::ViewTarget::Facet(cell))) => {
            let path = core::layout::PanelPath::root().facet(cell.clone());
            Ok(if index.contains(&path) {
                vec![path]
            } else {
                Vec::new()
            })
        }
        (Some(_), Some(index), Some(core::elements::ViewTarget::Members(paths))) => {
            unique_panel_paths(paths, |path| index.contains(path))
        }
        (None, _, Some(core::elements::ViewTarget::Members(paths))) => {
            if paths.iter().any(core::layout::PanelPath::is_root) {
                Ok(vec![core::layout::PanelPath::root()])
            } else {
                Ok(Vec::new())
            }
        }
        _ => Ok(Vec::new()),
    }
}

// Typed input preparation has a separate boundary from pure native edits. Each
// arm calls D's exact producer and wraps its matching Config<K>/roots together.
macro_rules! prepare_all {
    ([$($kind:ident),+] $native:expr, $config:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind($config) =>
                $body.map(|prepared| PreparedPlot::new(prepared, NativePlot::$kind))),+,
            NativePlot::MappedMarginal(_) | NativePlot::MappedMatrix(_) => Err(PyTypeError::new_err("expected a column collection")),
            NativePlot::Table($config) => $body.map(|prepared| PreparedPlot::new(prepared, NativePlot::Table)),
        }
    };
}

macro_rules! prepare_kinds {
    ($native:expr, [$($kind:ident),+], $config:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind($config) =>
                $body.map(|prepared| PreparedPlot::new(prepared, NativePlot::$kind))),+,
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support that input operation",
            )),
        }
    };
}

macro_rules! prepare_capability {
    (All, $native:expr, $config:ident => $body:expr) => {
        ordinary_families!(prepare_all, $native, $config => $body)
    };
    (ColumnLabels, $native:expr, $config:ident => $body:expr) => {
        match $native {
            NativePlot::MappedMatrix($config) =>
                $body.map(|prepared| PreparedPlot::new(prepared, NativePlot::MappedMatrix)),
            _ => ordinary_families!(prepare_all, $native, $config => $body),
        }
    };
    (Hue, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Area, Ribbon, FillBetween, Timeline, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem,
            Interaction, Marginal, Matrix, Drawing], $config => $body)
    };
    (Group, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Stackplot, Horizon, Area, Ribbon, FillBetween, Errorbar, Line, SummaryLine, Step, Stem, Marginal, Matrix, Dumbbell, Drawing], $config => $body)
    };
    (ObservationPoints, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Scatter, Strip], $config => $body)
    };
    (PathStroke, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native,[Line,LinePath],$config => $body)
    };
    (Markers, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Line, SummaryLine, Step, LinePath, Interaction], $config => $body)
    };
    (IntervalArms, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [PointInterval, Errorbar, Forest, Coefficient, Interaction, Bar, HorizontalBar], $config => $body)
    };
    (DistributionSamples, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Histogram, Density, Ecdf], $config => $body)
    };
    (SampleWeights, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Bar, HorizontalBar, SummaryLine, Dotplot], $config => $body)
    };
    (Series, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Bar, HorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Waterfall], $config => $body)
    };
    (Facet, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar,
            Line, SummaryLine, Step, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell,
            Heatmap, CalendarHeatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot,
            Violin, Ridgeline, Raincloud, Regression, Beeswarm, Waterfall, StageFunnel, Drawing], $config => $body)
    };
    (EstimateStatus, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [PointInterval, Coefficient, Forest], $config => $body)
    };
    (AttachedSignificance, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Bar, HorizontalBar, Coefficient], $config => $body)
    };
    (PairwiseSignificance, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Bar, HorizontalBar, StackedBar, StackedHorizontalBar,
            Boxplot, Boxenplot, Violin, Raincloud], $config => $body)
    };
    (PointAlpha, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Scatter, Strip, Dotplot, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem,
            Interaction, Coefficient, Forest, Dumbbell, Boxplot, Boxenplot, Violin, Raincloud,
            Regression, Marginal, MappedMarginal, Matrix, MappedMatrix, Beeswarm], $config => $body)
    };
    (LineAlpha, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Histogram, Density, Ecdf, Rugplot, Eventplot, Timeline, Ohlc, Qq, PointInterval, Errorbar, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory,
            LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell, Bar, HorizontalBar,
            Boxplot, Boxenplot, Violin, Raincloud, Regression], $config => $body)
    };
    (FillAlpha, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [Histogram, Density, Horizon, Area, Ribbon, FillBetween, Line, SummaryLine, LinePath, Stairs, Heatmap, ConfusionMatrix, CalendarHeatmap, Bar, HorizontalBar,
            StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Raincloud, Regression,
            Marginal, MappedMarginal, Matrix, MappedMatrix, Waterfall, StageFunnel, Timeline, Ohlc], $config => $body)
    };
    ($kind:ident, $native:expr, $config:ident => $body:expr) => {
        prepare_kinds!($native, [$kind], $config => $body)
    };
}

macro_rules! prepare_owner_input {
    (Facet, $slf:ident, $prepare:expr) => {
        Self::prepare_facet_input($slf, $prepare)
    };
    ($capability:ident, $slf:ident, $prepare:expr) => {
        Self::prepare_input($slf, $prepare)
    };
}

macro_rules! kde_kinds {
    ($dispatch:ident, $native:expr, $plot:ident => $body:expr) => {
        $dispatch!($native, [Density, Histogram, Violin, Ridgeline, Raincloud, Marginal, MappedMarginal, Matrix, MappedMatrix], $plot => $body)
    };
}

macro_rules! read_kde {
    ($native:expr, [$($kind:ident),+], $plot:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind(config) => {
                let $plot = &config.native;
                $body
            }),+,
            _ => return Err(PyTypeError::new_err("plot has no native kernel density estimator")),
        }
    };
}

macro_rules! matrix_measurement {
    ($owner:expr, $variable:expr, $getter:ident, $convert:expr) => {{
        let key = values::data::capture_key($variable)?;
        let native = native_snapshot($owner.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Matrix(config) => config.native.$getter(key),
            NativePlot::MappedMatrix(config) => config.native.$getter(key),
            _ => return Err(PyTypeError::new_err("expected a Matrix plot")),
        }
        .map_err(crate::native_error)?
        .map($convert)
    }};
}

// Compile-time method plumbing only. Signatures and exact Args fields remain
// explicit; there is no runtime keyword bag, role inference or builder protocol.
macro_rules! owner_api {
    (
        constructors {
            $(
                $(#[$attribute:meta])*
                fn $constructor:ident($first:ident: $first_type:ty $(, $argument:ident: $argument_type:ty)* $(,)?)
                    => $kind:ident, $args:ident { $($field:ident),* $(,)? };
            )*
        }
        inputs ($slf:ident, $native:ident, $config:ident, $roots:ident) {
            $(
                $(#[$method_attribute:meta])*
                fn $method:ident($($parameter:ident: $parameter_type:ty),* $(,)?)
                    : $capability:ident => $producer:expr;
            )*
        }
        api { $($api:tt)* }
        manual { $($manual:item)* }
    ) => {
        plot_api! {
            $($api)*
            manual {
                $(
                    #[staticmethod]
                    $(#[$attribute])*
                    fn $constructor(
                        data: Option<&Bound<'_, PyAny>>,
                        $first: $first_type $(, $argument: $argument_type)*
                    ) -> PyResult<Self> {
                        let default_theme = PyTheme::capture_default($first.py())?;
                        let prepared = input::$constructor(data, input::$args { $($field),* })?;
                        Ok(Self::from_initial(prepared,NativePlot::$kind,default_theme))
                    }
                )*
                $(
                    $(#[$method_attribute])*
                    fn $method(
                        $slf: &Bound<'_, Self>,
                        $($parameter: $parameter_type),*
                    ) -> PyResult<()> {
                        prepare_owner_input!($capability, $slf, |$native, $roots| {
                            prepare_capability!($capability, $native, $config => $producer)
                        })
                    }
                )*
                $($manual)*
            }
        }
    };
}

fn geometry_label(
    value: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<Option<TextIntent>> {
    if value.is(unset) {
        Ok(None)
    } else {
        // In particular None is not absence or a clear command at construction.
        values::text_intent(value, unset, unset, unset).map(Some)
    }
}

macro_rules! apply_label {
    ($plot:expr, $intent:expr, $setter:ident, $style:ident, $layout:ident) => {{
        let mut plot = $plot;
        if let Some(intent) = $intent {
            plot = plot.$setter(intent.native);
            if intent.clear_style {
                plot = plot.$style();
            }
            if intent.clear_layout {
                plot = plot.$layout();
            }
        }
        plot
    }};
}

fn attach_component_native(
    native: NativePlot,
    component: core::layout::PlotComponent,
    options: Option<core::layout::ComponentOptions>,
    target: Option<core::elements::ViewTarget>,
) -> PyResult<NativePlot> {
    Ok(all_families!(map_configs, native, config => {
        let mut config = config;
        config.native = match (options, target) {
            (Some(options), Some(target)) => config
                .native
                .component_with(component, options.target(target)),
            (Some(options), None) => config.native.component_with(component, options),
            (None, Some(target)) => config.native.component_with(component, target),
            (None, None) => config.native.component(component),
        }
        .map_err(crate::native_error)?;
        config
    }))
}

fn component_target(
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    native: &NativePlot,
) -> PyResult<Option<core::elements::ViewTarget>> {
    crate::values::object_model::extract_view_target_with_selection(facet, target, |selection| {
        all_families!(call_configs, native, config =>
            config.native.select_panels(selection).map_err(crate::native_error))
    })
}

fn fixed_component_snapshot(
    py: Python<'_>,
    item: &Bound<'_, PyAny>,
) -> PyResult<Option<ComponentSnapshot>> {
    if let Ok(asset) = item.extract::<PyRef<'_, PyImageAsset>>() {
        let native = asset.native.clone();
        drop(asset);
        return Ok(Some(ComponentSnapshot::new(ComponentKind::Fixed {
            source: FixedMedia::Image(native),
            roots: Vec::new(),
            options: None,
        })));
    }
    if let Ok(output) = item.extract::<PyRef<'_, PyOutput>>() {
        let (native, roots) = output.component_snapshot(py)?;
        drop(output);
        return Ok(Some(ComponentSnapshot::new(ComponentKind::Fixed {
            source: FixedMedia::Output(native),
            roots,
            options: None,
        })));
    }
    if let Ok(composite) = item.extract::<PyRef<'_, PyComposite>>() {
        let (native, roots) = composite.component_snapshot(py)?;
        drop(composite);
        return Ok(Some(ComponentSnapshot::new(ComponentKind::Fixed {
            source: FixedMedia::Composite(native),
            roots,
            options: None,
        })));
    }
    if let Ok(drawn) = item.extract::<PyRef<'_, PyDrawnElement>>() {
        let native = drawn.native.clone();
        drop(drawn);
        return Ok(Some(ComponentSnapshot::new(ComponentKind::Fixed {
            source: FixedMedia::Drawn(native),
            roots: Vec::new(),
            options: None,
        })));
    }
    Ok(None)
}

fn path_component_snapshot(
    py: Python<'_>,
    item: &Bound<'_, PyAny>,
) -> PyResult<Option<ComponentSnapshot>> {
    let is_path = if item.is_instance_of::<PyString>() {
        true
    } else {
        let path_like = py.import("os")?.getattr("PathLike")?;
        item.is_instance(&path_like)?
    };
    if !is_path {
        return Ok(None);
    }
    let path = item.extract::<PathBuf>()?;
    let asset = load_image_asset(py, path, OperationOptions::default())?;
    Ok(Some(ComponentSnapshot::new(ComponentKind::Fixed {
        source: FixedMedia::Image(asset),
        roots: Vec::new(),
        options: None,
    })))
}

#[expect(
    clippy::too_many_lines,
    reason = "routes every supported Python Plot component kind through one declaration snapshot path"
)]
fn component_snapshot(py: Python<'_>, item: &Bound<'_, PyAny>) -> PyResult<ComponentSnapshot> {
    if let Ok(grid) = item.extract::<PyRef<'_, PyGridLines>>() {
        let (native, roots) = grid.snapshot(py)?;
        drop(grid);
        return Ok(ComponentSnapshot::new(ComponentKind::GridLines {
            native,
            roots,
        }));
    }
    if let Ok(axis) = item.extract::<PyRef<'_, PyAxis>>() {
        let (native, roots) = axis.snapshot(py)?;
        drop(axis);
        let options = core::layout::ComponentOptions::side(native.side());
        return Ok(ComponentSnapshot::new(ComponentKind::Axis {
            native,
            roots,
            options: Some(options),
        }));
    }
    if let Ok(ticks) = item.extract::<PyRef<'_, PyTicks>>() {
        let (native, roots) = ticks.snapshot(py)?;
        drop(ticks);
        let options = core::layout::ComponentOptions::side(native.get_axis().side());
        return Ok(ComponentSnapshot::new(ComponentKind::Ticks {
            native,
            roots,
            options: Some(options),
        }));
    }
    if let Ok(placement) = item.extract::<PyRef<'_, PyPlacement>>() {
        let (native, roots, projection_roots, supplier_projection_roots) =
            placement.snapshot_canvas(py)?;
        drop(placement);
        return Ok(ComponentSnapshot::new(ComponentKind::Placement {
            native: Box::new(native),
            roots: PlacementRoots::new(roots, projection_roots, supplier_projection_roots),
        }));
    }
    if let Ok(component) = item.extract::<PyRef<'_, PyPlotComponent>>() {
        let snapshot = component.snapshot(py)?;
        drop(component);
        return Ok(snapshot);
    }
    if let Ok(cell) = item.extract::<PyRef<'_, crate::values::table::PyCell>>() {
        let native = cell.native.clone();
        drop(cell);
        return Ok(ComponentSnapshot::new(ComponentKind::Table {
            native: native.into_component_table().map_err(crate::native_error)?,
            roots: Box::new(TableRoots::empty()),
            options: None,
        }));
    }
    if let Ok(element) = item.extract::<PyRef<'_, PyElement>>() {
        let (native, roots) = element.snapshot(py)?;
        drop(element);
        return Ok(ComponentSnapshot::new(ComponentKind::Element {
            native: Box::new(native),
            roots,
            options: None,
        }));
    }
    if let Some(snapshot) = extract_geometry_snapshot(item)? {
        let Some(native) = snapshot.get_element().cloned() else {
            return Err(PyTypeError::new_err(
                "Plot.component geometry conversion did not produce an Element",
            ));
        };
        return Ok(ComponentSnapshot::new(ComponentKind::Element {
            native: Box::new(native),
            roots: Vec::new(),
            options: None,
        }));
    }
    if let Some(fixed) = fixed_component_snapshot(py, item)? {
        return Ok(fixed);
    }
    if let Ok(text) = item.extract::<PyRef<'_, PyText>>() {
        let native = text.native.clone();
        drop(text);
        return Ok(ComponentSnapshot::new(ComponentKind::Text {
            native,
            options: None,
        }));
    }
    if let Ok(panel) = item.extract::<PyRef<'_, PyTextPanel>>() {
        let native = panel.native.clone();
        drop(panel);
        return Ok(ComponentSnapshot::new(ComponentKind::TextPanel {
            native,
            options: None,
        }));
    }
    if let Ok(legend) = item.extract::<PyRef<'_, PyLegend>>() {
        let (native, roots) = legend.component_snapshot(py)?;
        drop(legend);
        return Ok(ComponentSnapshot::new(ComponentKind::Legend {
            native,
            roots,
            options: None,
        }));
    }
    if let Ok(group) = item.extract::<PyRef<'_, PyLegendGroup>>() {
        let (native, roots) = group.snapshot(py)?;
        drop(group);
        return Ok(ComponentSnapshot::new(ComponentKind::LegendGroup {
            native,
            roots,
            options: None,
        }));
    }
    if let Ok(entry) = item.extract::<PyRef<'_, PyLegendEntry>>() {
        let (native, roots) = entry.snapshot(py)?;
        drop(entry);
        return Ok(ComponentSnapshot::new(ComponentKind::LegendEntry {
            native,
            roots,
            options: None,
        }));
    }
    if let Ok(symbol) = item.extract::<PyRef<'_, PyLegendSymbol>>() {
        let (native, roots) = symbol.snapshot(py)?;
        drop(symbol);
        return Ok(ComponentSnapshot::new(ComponentKind::LegendSymbol {
            native,
            roots,
            options: None,
        }));
    }
    let owners = py.import("lichtung_plot._owners")?;
    if item.is_instance(&owners.getattr("Table")?)? {
        let owner = item.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (native, roots) = owner.try_borrow()?.table_component_snapshot(py)?;
        return Ok(ComponentSnapshot::new(ComponentKind::Table {
            native,
            roots: Box::new(roots),
            options: None,
        }));
    }
    if let Some(snapshot) = path_component_snapshot(py, item)? {
        return Ok(snapshot);
    }
    Err(PyTypeError::new_err(
        "Plot.component expects a coordinates.GridLines, coordinates.Axis, coordinates.Ticks, Element, Path2D, Polygon, MultiPolygon, Geometry2D, composition.ImageAsset, local image path (str or PathLike[str]), Output, composition.Composite, elements.DrawnElement, Text, TextPanel, Table, plots.Cell, guides.Legend, LegendGroup, LegendEntry, LegendSymbol, composition.Placement, or layout.PlotComponent",
    ))
}

#[pyclass(name = "_PlotOwner", module = "lichtung_plot._native")]
pub(crate) struct PyPlotOwner {
    // None has exactly one meaning: GC has cleared this owner.
    native: Option<Arc<NativePlot>>,
    roots: PlotRoots,
    inputs: input::InputRoots,
}

/// A prepared input transaction, never retained as a second configuration.
struct PreparedPlot {
    native: NativePlot,
    roots: input::InputRoots,
}

impl PreparedPlot {
    fn new<K: kind::Marker>(
        prepared: input::Prepared<K>,
        wrap: fn(input::Config<K>) -> NativePlot,
    ) -> Self {
        Self {
            native: wrap(prepared.config),
            roots: prepared.roots,
        }
    }
}

impl PyPlotOwner {
    pub(crate) fn from_recipe(
        py: Python<'_>,
        figure: core::recipe::RecipeFigure,
        retained: &crate::recipe::RetainedRoots,
    ) -> PyResult<Py<PyAny>> {
        use core::recipe::RecipeFigure;
        macro_rules! restored {
            ([$($kind:ident),+])=>{
                match figure {
                    $(RecipeFigure::$kind(native) => native.erase(),)+
                    _ => return Err(PyTypeError::new_err("recipe does not describe a plot")),
                }
            };
        }
        // A native recipe and a detached panel restore the same exact family,
        // including the fallible editing contract of mounted drawings.
        let plot = all_families!(restored,);
        let mut roots = PlotRoots::default();
        if retained.has_component_roots() {
            roots.restore_projections(
                py,
                plot.component_scopes().map_err(crate::native_error)?,
                retained,
            )?;
        }
        super::faceted::restore_panel(py, plot, roots, input::InputRoots::default())
    }

    fn from_initial<K: kind::Marker>(
        initial: impl Into<input::InitialPlot<K>>,
        wrap: fn(input::Config<K>) -> NativePlot,
        default_theme: Option<core::Theme>,
    ) -> Self {
        let initial = initial.into();
        let mut owner =
            Self::from_prepared(PreparedPlot::new(initial.prepared, wrap), default_theme);
        owner
            .roots
            .replace(CallbackSlot::SampleSummary, initial.summary);
        owner
            .roots
            .replace(CallbackSlot::SampleInterval, initial.interval);
        owner
    }

    fn from_prepared(prepared: PreparedPlot, default_theme: Option<core::Theme>) -> Self {
        let native =
            all_families!(map_all, prepared.native, plot => plot.default_theme(default_theme));
        Self {
            native: Some(Arc::new(native)),
            roots: PlotRoots::default(),
            inputs: prepared.roots,
        }
    }

    pub(super) fn snapshot(&self, py: Python<'_>) -> PyResult<(Arc<NativePlot>, CallbackRoots)> {
        Ok((native_snapshot(self.native.as_ref())?, self.roots.pins(py)?))
    }

    /// Snapshot one independent faceted occurrence: native declaration, callback
    /// roots and key registry, without retaining the Python source table.
    pub(super) fn faceted_snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<NativePlot>, PlotRoots, input::InputRoots)> {
        let native = native_snapshot(self.native.as_ref())?;
        let mut roots = PlotRoots::default();
        self.roots.clone_into(py, &mut roots)?;
        Ok((native, roots, self.inputs.detached(py)))
    }

    pub(super) fn from_faceted_panel(
        native: NativePlot,
        roots: PlotRoots,
        inputs: input::InputRoots,
    ) -> Self {
        Self {
            native: Some(Arc::new(native)),
            roots,
            inputs,
        }
    }

    fn input_snapshot(slf: &Bound<'_, Self>) -> PyResult<(Arc<NativePlot>, input::InputRoots)> {
        let owner = slf.try_borrow()?;
        let native = native_snapshot(owner.native.as_ref())?;
        let roots = owner.inputs.clone_ref(slf.py());
        Ok((native, roots))
    }

    fn prepare_input(
        slf: &Bound<'_, Self>,
        prepare: impl FnOnce(&NativePlot, &input::InputRoots) -> PyResult<PreparedPlot>,
    ) -> PyResult<()> {
        let (expected, roots) = Self::input_snapshot(slf)?;
        let prepared = prepare(expected.as_ref(), &roots)?;
        Self::commit_input(slf, &expected, prepared)
    }

    fn commit_input(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        prepared: PreparedPlot,
    ) -> PyResult<()> {
        let incoming = Arc::new(prepared.native);
        let mut inputs = Some(prepared.roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during input preparation; the stale binding was not committed",
                ));
            }
            retired = Some((
                owner.native.replace(incoming),
                std::mem::replace(
                    &mut owner.inputs,
                    inputs.take().expect("prepared inputs are committed once"),
                ),
            ));
            Ok(())
        })();
        // Both rejected and retired Python roots can run reentrant finalizers.
        drop(retired);
        drop(inputs);
        result
    }

    fn prepare_facet_input(
        slf: &Bound<'_, Self>,
        prepare: impl FnOnce(&NativePlot, &input::InputRoots) -> PyResult<PreparedPlot>,
    ) -> PyResult<()> {
        let (expected, roots) = Self::input_snapshot(slf)?;
        let prepared = prepare(expected.as_ref(), &roots)?;
        let incoming = Arc::new(prepared.native);
        let mut inputs = Some(prepared.roots);
        let py = slf.py();
        let updated = (|| -> PyResult<Option<PlotRoots>> {
            let owner = slf.try_borrow()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if Arc::ptr_eq(&current, &expected) && owner.roots.has_rebuildable_inset_roots() {
                let occupied = inset_facet_panels(incoming.as_ref())?;
                let occupied_index = match &occupied {
                    Some(panels) => {
                        let mut index = HashSet::new();
                        index
                            .try_reserve(panels.len())
                            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                        for panel in panels {
                            index.insert(panel);
                        }
                        Some(index)
                    }
                    None => None,
                };
                let roots = owner.roots.reconcile_facet_roots(py, |target| {
                    inset_selected_panels(occupied.as_deref(), occupied_index.as_ref(), target)
                })?;
                Ok(Some(roots))
            } else {
                Ok(None)
            }
        })();
        let mut updated_roots = updated?;
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            let old_roots = updated_roots
                .take()
                .map(|roots| std::mem::replace(&mut owner.roots, roots));
            retired = Some((
                owner.native.replace(incoming),
                std::mem::replace(
                    &mut owner.inputs,
                    inputs.take().expect("prepared inputs are committed once"),
                ),
                old_roots,
            ));
            Ok(())
        })();
        // Released input roots may run reentrant Python finalizers.
        drop(retired);
        drop(updated_roots);
        drop(inputs);
        result
    }

    fn prepare_input_with_callback(
        slf: &Bound<'_, Self>,
        slot: CallbackSlot,
        prepare: impl FnOnce(&NativePlot, &input::InputRoots) -> PyResult<(PreparedPlot, CallbackRoots)>,
    ) -> PyResult<()> {
        let (expected, roots) = Self::input_snapshot(slf)?;
        let (prepared, callback_roots) = prepare(expected.as_ref(), &roots)?;
        let incoming = Arc::new(prepared.native);
        let mut inputs = Some(prepared.roots);
        let mut incoming_roots = Some(callback_roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during input preparation; the stale binding was not committed",
                ));
            }
            owner.roots.prepare_slot(
                &slot,
                incoming_roots.as_ref().expect("prepared callback roots"),
            )?;
            let old_native = owner.native.replace(incoming);
            let old_inputs = std::mem::replace(
                &mut owner.inputs,
                inputs.take().expect("prepared inputs are committed once"),
            );
            let old_callbacks = owner.roots.replace(
                slot,
                incoming_roots
                    .take()
                    .expect("prepared callback roots are committed once"),
            );
            retired = Some((old_native, old_inputs, old_callbacks));
            Ok(())
        })();
        // Released input/callback roots may run reentrant Python finalizers.
        drop(retired);
        drop(inputs);
        drop(incoming_roots);
        result
    }

    fn update(
        slf: &Bound<'_, Self>,
        edit: impl FnOnce(NativePlot) -> PyResult<NativePlot>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let incoming = Arc::new(edit(expected.as_ref().clone())?);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            retired = owner.native.replace(incoming);
            Ok(())
        })();
        drop(retired);
        result
    }

    fn update_callback(
        slf: &Bound<'_, Self>,
        prepare: impl FnOnce(&NativePlot) -> PyResult<(CallbackSlot, CallbackRoots, NativePlot)>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let (slot, roots, edited) = prepare(expected.as_ref())?;
        let incoming = Arc::new(edited);
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            owner.roots.prepare_slot(
                &slot,
                incoming_roots.as_ref().expect("prepared callback roots"),
            )?;
            let native = owner.native.replace(incoming);
            let roots = owner.roots.replace(
                slot,
                incoming_roots
                    .take()
                    .expect("prepared callback roots are committed once"),
            );
            retired = Some((native, roots));
            Ok(())
        })();
        // A released callable may run a finalizer which reenters this owner.
        drop(retired);
        drop(incoming_roots);
        result
    }

    fn update_axis_in(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        incoming: NativePlot,
        axis: &core::coordinates::AxisRef,
        target: &core::elements::ViewTarget,
        changes: &super::axis::Changes<'_>,
    ) -> PyResult<()> {
        use core::elements::ViewTarget;
        let py = slf.py();
        let edits_policy = changes.iter().any(|(_, roots)| roots.is_some());
        if let ViewTarget::Members(paths) = target {
            if edits_policy
                && paths
                    .first()
                    .is_some_and(|p| regions::is_mounted(&incoming, p))
            {
                let mut staged = Self::copy(slf)?;
                for path in paths.iter().collect::<HashSet<_>>() {
                    let host = staged
                        .roots
                        .roots_at_mut_or_insert(path)?
                        .host_axes
                        .get_or_insert_with(Box::default);
                    host.apply(py, axis, &ViewTarget::Each, changes)?;
                }
                staged.native = Some(Arc::new(incoming));
                return regions::commit(slf, expected, staged);
            }
        }
        let mut pins = if edits_policy {
            let mut pins = slf.try_borrow()?.roots.root.local_axes.clone_refs(py)?;
            pins.apply(py, axis, target, changes)?;
            Some(pins)
        } else {
            None
        };
        let incoming = Arc::new(incoming);
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            owner.check_structure_version(expected)?;
            if let Some(pins) = &mut pins {
                std::mem::swap(&mut owner.roots.root.local_axes, pins);
            }
            owner.native.replace(incoming)
        };
        drop(retired);
        drop(pins);
        Ok(())
    }

    fn commit_component(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        incoming: Arc<NativePlot>,
        roots: ComponentRoots,
    ) -> PyResult<()> {
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            owner.roots.prepare_component()?;
            let native = owner.native.replace(incoming);
            owner.roots.push_component(
                incoming_roots
                    .take()
                    .expect("prepared component roots are committed once"),
            );
            retired = Some(native);
            Ok(())
        })();
        drop(retired);
        drop(incoming_roots);
        result
    }

    fn check_structure_version(&self, expected: &Arc<NativePlot>) -> PyResult<()> {
        if !Arc::ptr_eq(&native_snapshot(self.native.as_ref())?, expected) {
            return Err(PyRuntimeError::new_err(
                "plot changed during configuration preparation; the stale edit was not committed",
            ));
        }
        Ok(())
    }

    fn commit_component_snapshot(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        input: ComponentSnapshot,
        side: Option<&str>,
        gap: Option<f64>,
        target: Option<core::elements::ViewTarget>,
    ) -> PyResult<()> {
        let attachment = input.into_attachment(side, gap, target)?;
        let incoming = attach_component_native(
            expected.as_ref().clone(),
            attachment.component,
            attachment.options,
            attachment.target,
        )?;
        Self::commit_component(slf, expected, Arc::new(incoming), attachment.roots)
    }

    fn component_changes(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        incoming: &NativePlot,
        refs: &[core::elements::ElementRef],
        edit: components::Edit<'_>,
    ) -> PyResult<components::Changes> {
        let owner = slf.try_borrow()?;
        owner.check_structure_version(expected)?;
        let mut changes = components::Changes::default();
        for reference in refs.iter().filter(|r| r.layer_slot().is_none()) {
            changes.change(
                slf.py(),
                expected.as_ref(),
                incoming,
                &owner.roots,
                reference,
                edit,
            )?;
        }
        Ok(changes)
    }

    fn commit_structure(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        incoming: Arc<NativePlot>,
        mut changes: components::Changes,
        removed: &[core::elements::ElementRef],
    ) -> PyResult<()> {
        let mut layers: HashMap<core::layout::PanelPath, Vec<usize>> = HashMap::new();
        let mut children = HashMap::new();
        let mut removed_root_layer = false;
        for reference in removed {
            // A floating Layer has no host slot. Removing one must not
            // scan or reconcile the Plot's independent scientific layers.
            let Some(slot) = reference.layer_slot() else {
                continue;
            };
            let panel = reference.panel();
            if reference.role() != core::elements::ElementRole::Layer {
                let core::elements::LayerSlot::Added(id) = slot else {
                    continue;
                };
                let owner = slf.try_borrow()?;
                let Some(pins) = owner
                    .roots
                    .roots_at(panel)?
                    .and_then(|s| s.layer_extra.get(&id))
                else {
                    continue;
                };
                children
                    .try_reserve(1)
                    .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    children.entry((panel, id))
                {
                    entry.insert(incoming.added_layer_pins(slf.py(), panel, id, pins, &[])?);
                }
                continue;
            }
            if panel.is_root() {
                removed_root_layer = true;
            } else if let core::elements::LayerSlot::Added(id) = slot {
                layers
                    .try_reserve(1)
                    .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
                let slots = layers.entry(panel.clone()).or_default();
                slots
                    .try_reserve(1)
                    .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
                slots.push(id);
            }
        }
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            owner.check_structure_version(expected)?;
            if !layers.is_empty() {
                owner.roots.prepare_lookup()?;
            }
            let mut retired = changes.apply(slf.py(), &mut owner.roots)?;
            for ((panel, id), pins) in children {
                if let Some(scope) = owner.roots.roots_at_mut(panel)? {
                    retired.push(scope.replace(CallbackSlot::ReplaceLayerExtra(id), pins));
                }
            }
            if removed_root_layer {
                retired.extend(
                    owner
                        .roots
                        .retain_layers(&Self::active_layer_slots(&incoming)),
                );
            }
            for (panel, ids) in layers {
                if let Some(scope) = owner.roots.roots_at_mut(&panel)? {
                    retired.extend(scope.remove_layers(&ids));
                }
            }
            if !removed.is_empty() {
                owner.roots.prune_empty_insets();
            }
            owner.native.replace(incoming);
            retired
        };
        drop(retired);
        Ok(())
    }

    fn active_layer_slots(native: &NativePlot) -> Vec<usize> {
        macro_rules! slots_all {
            ([$($kind:ident),+] $val:expr) => {
                match $val {
                    $(NativePlot::$kind(config) => config.native.active_added_layer_slots(),)+
                }
            };
        }
        all_families!(slots_all, native)
    }

    fn update_added_layer_callback(
        slf: &Bound<'_, Self>,
        roots: CallbackRoots,
        edit: impl FnOnce(NativePlot) -> PyResult<NativePlot>,
    ) -> PyResult<()> {
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        Self::commit_added_layer(slf, &expected, roots, edit)
    }

    fn commit_added_layer(
        slf: &Bound<'_, Self>,
        expected: &Arc<NativePlot>,
        roots: CallbackRoots,
        edit: impl FnOnce(NativePlot) -> PyResult<NativePlot>,
    ) -> PyResult<()> {
        let before = Self::active_layer_slots(expected.as_ref());
        let incoming = Arc::new(edit(expected.as_ref().clone())?);
        let after = Self::active_layer_slots(incoming.as_ref());
        let slot = after
            .into_iter()
            .rev()
            .find(|id| !before.contains(id))
            .map_or(CallbackSlot::AppendExtra, CallbackSlot::LayerExtra);
        if matches!(slot, CallbackSlot::AppendExtra)
            && !roots.is_empty()
            && regions::install_overlay(slf, expected, &incoming, &roots)?
        {
            return Ok(());
        }
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            owner.roots.prepare_slot(
                &slot,
                incoming_roots.as_ref().expect("prepared callback roots"),
            )?;
            let native = owner.native.replace(incoming);
            let old_roots = owner.roots.replace(
                slot,
                incoming_roots
                    .take()
                    .expect("prepared callback roots are committed once"),
            );
            retired = Some((native, old_roots));
            Ok(())
        })();
        drop(retired);
        drop(incoming_roots);
        result
    }

    pub(super) fn table_component_snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::Plot<core::kind::Table>, TableRoots)> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Table(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "component source table must be a Table",
            ));
        };
        Ok((
            config.native.clone(),
            TableRoots::from_owner_parts(py, &self.roots, &self.inputs)?,
        ))
    }

    pub(crate) fn table_view(
        py: Python<'_>,
        native: &core::Plot<core::kind::Table>,
        roots: &TableRoots,
    ) -> PyResult<Py<PyAny>> {
        let copy = roots.snapshot(py)?;
        let (roots, inputs) = copy.into_parts();
        let config = input::Config::restored(native.clone())?;
        let owner = Py::new(
            py,
            Self {
                native: Some(Arc::new(NativePlot::Table(config))),
                roots,
                inputs,
            },
        )?;
        Ok(py
            .import("lichtung_plot._owners")?
            .getattr("Table")?
            .call_method1("_from_owner", (owner,))?
            .unbind())
    }

    pub(super) fn snapshot_split(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<NativePlot>, CallbackRoots, CallbackRoots)> {
        Ok((
            native_snapshot(self.native.as_ref())?,
            self.roots.non_projection_pins(py)?,
            self.roots.projection_pins(py)?,
        ))
    }

    pub(super) fn snapshot_embed(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<NativePlot>, RootCapture)> {
        let (native, roots, inputs) = self.faceted_snapshot(py)?;
        Ok((native, super::canvas::PanelBinding::capture(roots, inputs)?))
    }

    pub(super) fn snapshot_inset_forest(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<NativePlot>, super::PlotForest)> {
        let native = native_snapshot(self.native.as_ref())?;
        let forest = super::PlotForest::from_roots(py, &self.roots)?;
        Ok((native, forest))
    }

    pub(super) fn projection_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        self.roots.projection_pins(py)
    }

    pub(super) fn with_snapshot<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        operation: impl FnOnce(&NativePlot, &OperationOptions) -> core::Result<T> + Send,
    ) -> PyResult<T> {
        let (native, pins) = {
            let owner = slf.try_borrow()?;
            owner.snapshot(slf.py())?
        };
        let mut context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        if let Ok(primary) = all_families!(call_configs, native.as_ref(), config => config.native.element_ref(core::elements::LayerSlot::Primary))
        {
            context = context.with_element(primary);
        }
        callbacks::with_operation(
            slf.py(),
            pins,
            Some((slf.as_ptr() as usize, context)),
            options,
            move |options| operation(native.as_ref(), options),
        )
    }
}

owner_api! {
    constructors {
        #[pyo3(signature = (data=None, *, value, hue=None, group=None))]
        fn density(
            value: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
            group: Option<&Bound<'_, PyAny>>,
        ) => Density, DensityArgs { value, hue, group };
        #[pyo3(signature = (data=None, *, x, density, hue=None, group=None))]
        fn density_curve(
            x: &Bound<'_, PyAny>, density: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Density, DensityCurveArgs { x, density, hue, group };
        #[pyo3(signature = (data=None, *, samples, hue=None, group=None))]
        fn ecdf(
            samples: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
            group: Option<&Bound<'_, PyAny>>,
        ) => Ecdf, EcdfArgs { samples, hue, group };
        #[pyo3(signature = (data=None, *, grid, individual, individual_ids, average, weights,
                            rug_values, grid_data, average_data, rug_data))]
        #[expect(clippy::too_many_arguments, reason = "separate grid, average, individual and rug bindings on the Python constructor")]
        fn partial_dependence(
            grid: &Bound<'_, PyAny>, individual: &Bound<'_, PyAny>,
            individual_ids: &Bound<'_, PyAny>, average: &Bound<'_, PyAny>,
            weights: &Bound<'_, PyAny>, rug_values: &Bound<'_, PyAny>,
            grid_data: &Bound<'_, PyAny>, average_data: &Bound<'_, PyAny>,
            rug_data: &Bound<'_, PyAny>,
        ) => PartialDependence, DependenceArgs {
            grid, individual, individual_ids, average, weights, rug_values,
            grid_data, average_data, rug_data
        };
        #[pyo3(signature = (data=None, *, x, value, series, series_keys, thickness))]
        fn stackplot(
            x: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>,
            series_keys: &Bound<'_, PyAny>, thickness: &Bound<'_, PyAny>,
        ) => Stackplot, StackplotArgs { x, value, series, series_keys, thickness };
        #[pyo3(signature = (data=None, *, x, value, hue=None, group=None))]
        fn summary_line(
            x: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => SummaryLine, SummaryLineArgs { x, value, hue, group };
        #[pyo3(signature = (data=None, *, value))]
        fn qq(value: &Bound<'_, PyAny>) => Qq, QqArgs { value };
        #[pyo3(signature = (data=None, *, category, estimate, lower, upper))]
        fn point_interval(
            category: &Bound<'_, PyAny>, estimate: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
        ) => PointInterval, PointIntervalArgs { category, estimate, lower, upper };
        #[pyo3(signature = (data=None, *, x, y, hue=None, group=None,
            by_row_position=false, numeric_only=false, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete Line roles and two explicit modes")]
        fn line(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
            by_row_position: bool, numeric_only: bool, unset: &Bound<'_, PyAny>,
        ) => Line, LineArgs { x, y, hue, group, by_row_position, numeric_only, unset };
        #[pyo3(signature = (data=None, *, x, y, group, hue=None))]
        fn trajectory(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>, group: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>,
        ) => Trajectory, TrajectoryArgs { x, y, group, hue };
        #[pyo3(signature = (data=None, *, x, y, hue=None))]
        fn scatter_cells(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
        ) => Scatter, CoordinatePairArgs { x, y, hue };
        #[pyo3(signature = (data=None, *, x, y, hue=None))]
        fn line_path_columns(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
        ) => LinePath, CoordinatePairArgs { x, y, hue };
        #[pyo3(signature = (data=None, *, x, y, series, group=None, hue=None))]
        fn line_path(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>,
            group: Option<&Bound<'_, PyAny>>,
            hue: Option<&Bound<'_, PyAny>>,
        ) => LinePath, LinePathArgs { x, y, series, group, hue };
        #[pyo3(signature = (data=None, *, position, value, hue=None, group=None))]
        fn stem(
            position: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Stem, StemArgs { position, value, hue, group };
        #[pyo3(signature = (data=None, *, x, value, group=None))]
        fn horizon(
            x: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            group: Option<&Bound<'_, PyAny>>,
        ) => Horizon, HorizonArgs { x, value, group };
        #[pyo3(signature = (data=None, *, x, value, hue=None, group=None))]
        fn area(
            x: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Area, AreaArgs { x, value, hue, group };
        #[pyo3(signature = (data=None, *, value, hue=None, group=None))]
        fn rugplot(
            value: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Rugplot, RugplotArgs { value, hue, group };
        #[pyo3(signature = (data=None, *, category, value, hue=None, group=None))]
        fn strip(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Strip, StripArgs { category, value, hue, group };
        #[pyo3(signature = (data=None, *, condition, estimate, group, lower, upper, hue=None))]
        fn interaction(
            condition: &Bound<'_, PyAny>, estimate: &Bound<'_, PyAny>,
            group: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>,
            upper: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
        ) => Interaction, InteractionArgs { condition, estimate, group, lower, upper, hue };
        #[pyo3(signature = (data=None, *, term, estimate, lower, upper, unset))]
        fn coefficient(
            term: &Bound<'_, PyAny>, estimate: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ) => Coefficient, CoefficientArgs { term, estimate, lower, upper, unset };
        #[pyo3(signature = (data=None, *, term, estimate, lower, upper, reference))]
        fn forest(
            term: &Bound<'_, PyAny>, estimate: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>, reference: &Bound<'_, PyAny>,
        ) => Forest, ForestArgs { term, estimate, lower, upper, reference };
        #[pyo3(signature=(data=None,*,true_labels,predicted_labels,weights,labels,counts,mass,proportions,normalized_by,normalize,annotation,highlight_diagonal,mass_unit))]
        #[allow(clippy::too_many_arguments, reason="four mutually exclusive confusion matrix inputs")]
        fn confusion_matrix(
            true_labels:&Bound<'_,PyAny>,predicted_labels:&Bound<'_,PyAny>,weights:&Bound<'_,PyAny>,labels:&Bound<'_,PyAny>,
            counts:&Bound<'_,PyAny>,mass:&Bound<'_,PyAny>,proportions:&Bound<'_,PyAny>,normalized_by:&Bound<'_,PyAny>,
            normalize:&Bound<'_,PyAny>,annotation:&Bound<'_,PyAny>,highlight_diagonal:&Bound<'_,PyAny>,mass_unit:&Bound<'_,PyAny>,
        )=>ConfusionMatrix,ConfusionArgs{true_labels,predicted_labels,weights,labels,counts,mass,proportions,normalized_by,normalize,annotation,highlight_diagonal,mass_unit};
        #[pyo3(signature = (data=None, *, grid, x, y, fill, unset))]
        fn heatmap(
            grid: &Bound<'_, PyAny>, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>,
            fill: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ) => Heatmap, HeatmapArgs { grid, x, y, fill, unset };
        #[pyo3(signature = (data=None, *, category, samples, estimate, lower, upper, interval,
            error_bar, statistic, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete sample/estimate Bar alternatives")]
        fn bar(
            category: &Bound<'_, PyAny>, samples: &Bound<'_, PyAny>,
            estimate: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>,
            upper: &Bound<'_, PyAny>, interval: &Bound<'_, PyAny>, error_bar: &Bound<'_, PyAny>,
            statistic: &Bound<'_, PyAny>, series: Option<&Bound<'_, PyAny>>,
            unset: &Bound<'_, PyAny>,
        ) => Bar, BarArgs { category, samples, estimate, lower, upper, interval, error_bar, statistic, series, unset };
        #[pyo3(signature = (data=None, *, category, samples, estimate, lower, upper, interval,
            error_bar, statistic, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete sample/estimate HorizontalBar alternatives")]
        fn horizontal_bar(
            category: &Bound<'_, PyAny>, samples: &Bound<'_, PyAny>,
            estimate: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>,
            upper: &Bound<'_, PyAny>, interval: &Bound<'_, PyAny>, error_bar: &Bound<'_, PyAny>,
            statistic: &Bound<'_, PyAny>, series: Option<&Bound<'_, PyAny>>,
            unset: &Bound<'_, PyAny>,
        ) => HorizontalBar, HorizontalBarArgs {
            category, samples, estimate, lower, upper, interval, error_bar, statistic, series, unset
        };
        #[pyo3(signature = (data=None, *, category, weights=None, series=None))]
        fn bar_counts(
            category: &Bound<'_, PyAny>, weights: Option<&Bound<'_, PyAny>>,
            series: Option<&Bound<'_, PyAny>>,
        ) => Bar, BarCountsArgs { category, weights, series };
        #[pyo3(signature = (data=None, *, category, weights=None, series=None))]
        fn horizontal_bar_counts(
            category: &Bound<'_, PyAny>, weights: Option<&Bound<'_, PyAny>>,
            series: Option<&Bound<'_, PyAny>>,
        ) => HorizontalBar, BarCountsArgs { category, weights, series };
        #[pyo3(signature = (data=None, *, category, height, lower, upper, minus, plus, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete height-bar alternatives")]
        fn bar_heights(
            category: &Bound<'_, PyAny>, height: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, unset: &Bound<'_, PyAny>,
        ) => Bar, BarHeightsArgs { category, height, lower, upper, minus, plus, series, unset };
        #[pyo3(signature = (data=None, *, category, start, end, lower, upper, minus, plus, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete span-bar alternatives")]
        fn bar_spans(
            category: &Bound<'_, PyAny>, start: &Bound<'_, PyAny>, end: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, unset: &Bound<'_, PyAny>,
        ) => Bar, BarSpansArgs { category, start, end, lower, upper, minus, plus, series, unset };
        #[pyo3(signature = (data=None, *, category, height, lower, upper, minus, plus, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete horizontal height-bar alternatives")]
        fn horizontal_bar_heights(
            category: &Bound<'_, PyAny>, height: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, unset: &Bound<'_, PyAny>,
        ) => HorizontalBar, BarHeightsArgs { category, height, lower, upper, minus, plus, series, unset };
        #[pyo3(signature = (data=None, *, category, start, end, lower, upper, minus, plus, series=None, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete horizontal span-bar alternatives")]
        fn horizontal_bar_spans(
            category: &Bound<'_, PyAny>, start: &Bound<'_, PyAny>, end: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, unset: &Bound<'_, PyAny>,
        ) => HorizontalBar, BarSpansArgs { category, start, end, lower, upper, minus, plus, series, unset };
        #[pyo3(signature = (data=None, *, categories, series_keys, values, estimates=false, lower, upper, minus, plus, unset))]
        #[allow(clippy::too_many_arguments, reason = "complete matrix-bar alternatives")]
        fn bar_matrix(
            categories: &Bound<'_, PyAny>, series_keys: &Bound<'_, PyAny>,
            values: &Bound<'_, PyAny>, estimates: bool,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ) => Bar, BarMatrixArgs { categories, series_keys, values, estimates, lower, upper, minus, plus, unset };
        #[pyo3(signature = (data=None, *, category, value, series))]
        fn stacked_bar(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>,
        ) => StackedBar, StackedBarArgs { category, value, series };
        #[pyo3(signature = (data=None, *, category, value, series))]
        fn stacked_horizontal_bar(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>,
        ) => StackedHorizontalBar, StackedHorizontalBarArgs { category, value, series };
        #[pyo3(signature = (data=None, *, category, value, series=None,
            by_column_name=false, numeric_only=false, unset))]
        fn boxplot(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, by_column_name: bool,
            numeric_only: bool, unset: &Bound<'_, PyAny>,
        ) => Boxplot, BoxplotArgs { category, value, series, by_column_name, numeric_only, unset };
        #[pyo3(signature = (data=None, *, category, value, series=None,
            by_column_name=false, numeric_only=false, unset))]
        fn boxenplot(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, by_column_name: bool,
            numeric_only: bool, unset: &Bound<'_, PyAny>,
        ) => Boxenplot, BoxenplotArgs { category, value, series, by_column_name, numeric_only, unset };
        #[pyo3(signature = (data=None, *, category, level, lower, upper, median))]
        fn boxenplot_summary_data(
            category: &Bound<'_, PyAny>,
            level: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>,
            upper: &Bound<'_, PyAny>,
            median: &Bound<'_, PyAny>,
        ) => Boxenplot, BoxenplotSummaryArgs { category, level, lower, upper, median };
        #[expect(clippy::too_many_arguments, reason = "flat BoxSummary column bindings mirror BoxSummary fields")]
        #[pyo3(signature = (data=None, *, category, q1, median, q3, low, high,
            series=None, mean=None, notch_lower=None, notch_upper=None,
            lower_fence=None, upper_fence=None))]
        fn boxplot_summary_data(
            category: &Bound<'_, PyAny>,
            q1: &Bound<'_, PyAny>, median: &Bound<'_, PyAny>, q3: &Bound<'_, PyAny>,
            low: &Bound<'_, PyAny>, high: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>,
            mean: Option<&Bound<'_, PyAny>>,
            notch_lower: Option<&Bound<'_, PyAny>>, notch_upper: Option<&Bound<'_, PyAny>>,
            lower_fence: Option<&Bound<'_, PyAny>>, upper_fence: Option<&Bound<'_, PyAny>>,
        ) => Boxplot, BoxplotSummaryArgs {
            category, q1, median, q3, low, high, series, mean,
            notch_lower, notch_upper, lower_fence, upper_fence
        };
        #[pyo3(signature = (data=None, *, category, value, series=None,
            by_column_name=false, numeric_only=false, unset))]
        fn violin(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>, by_column_name: bool,
            numeric_only: bool, unset: &Bound<'_, PyAny>,
        ) => Violin, ViolinArgs { category, value, series, by_column_name, numeric_only, unset };
        #[pyo3(signature = (data=None, *, category, coordinate, density, series=None))]
        fn violin_curves_data(
            category: &Bound<'_, PyAny>, coordinate: &Bound<'_, PyAny>,
            density: &Bound<'_, PyAny>, series: Option<&Bound<'_, PyAny>>,
        ) => Violin, ViolinCurvesArgs { category, coordinate, density, series };
        #[pyo3(signature = (data=None, *, category, value, series=None))]
        fn ridgeline(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
            series: Option<&Bound<'_, PyAny>>,
        ) => Ridgeline, RidgelineArgs { category, value, series };
        #[pyo3(signature = (data=None, *, category, coordinate, density, series=None))]
        fn ridgeline_curves_data(
            category: &Bound<'_, PyAny>, coordinate: &Bound<'_, PyAny>,
            density: &Bound<'_, PyAny>, series: Option<&Bound<'_, PyAny>>,
        ) => Ridgeline, ViolinCurvesArgs { category, coordinate, density, series };
        #[allow(clippy::too_many_arguments,reason="explicit scientific method and solver arguments")]
        #[pyo3(signature=(data=None,*,x,y,method,level=None,radius=None,radius_unit=None,center=None,weights=None,group=None,nu=None,tolerance=None,max_iterations=None))]
        fn data_ellipse(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>, method: &str, level: Option<f64>,
            radius: Option<f64>, radius_unit: Option<&str>, center: Option<[f64; 2]>,
            weights: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
            nu: Option<f64>, tolerance: Option<f64>, max_iterations: Option<usize>,
        ) => DataEllipse, DataEllipseArgs {
            x,y,method,level,radius,radius_unit,center,weights,group,nu,tolerance,max_iterations
        };
        #[pyo3(signature=(data=None,*,x,y,n_std,weights=None,group=None))]
        fn covariance_ellipse(x:&Bound<'_,PyAny>,y:&Bound<'_,PyAny>,n_std:&Bound<'_,PyAny>,weights:Option<&Bound<'_,PyAny>>,group:Option<&Bound<'_,PyAny>>)=>CovarianceEllipse,CovarianceEllipseArgs{x,y,n_std,weights,group};
        #[pyo3(signature = (data=None, *, x, y))]
        fn regression(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>,
        ) => Regression, RegressionArgs { x, y };
        #[pyo3(signature = (data=None, *, x, y, hue=None, group=None))]
        fn marginal(
            x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>,
            hue: Option<&Bound<'_, PyAny>>, group: Option<&Bound<'_, PyAny>>,
        ) => Marginal, MarginalArgs { x, y, hue, group };
        #[expect(clippy::too_many_arguments, reason = "explicit square and rectangular Matrix selections and channel roles")]
        #[pyo3(signature = (data=None, *, variables, hue=None, group=None, numeric_only=false, x_vars, y_vars, corner=false, unset))]
        fn matrix(
            variables: &Bound<'_, PyAny>, hue: Option<&Bound<'_, PyAny>>,
            group: Option<&Bound<'_, PyAny>>, numeric_only: bool,
            x_vars: &Bound<'_, PyAny>, y_vars: &Bound<'_, PyAny>, corner: bool, unset: &Bound<'_, PyAny>,
        ) => Matrix, MatrixArgs { variables, hue, group, numeric_only, unset, x_vars, y_vars, corner };
        #[pyo3(signature = (data=None, *, category, value, color=None))]
        fn beeswarm(
            category: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>, color: Option<&Bound<'_, PyAny>>,
        ) => Beeswarm, BeeswarmArgs { category, value, color };
        #[pyo3(signature = (data=None, *, category, delta=None, value=None, measure=None, series=None, base=None))]
        fn waterfall(
            category: &Bound<'_, PyAny>,
            delta: Option<&Bound<'_, PyAny>>,
            value: Option<&Bound<'_, PyAny>>,
            measure: Option<&Bound<'_, PyAny>>,
            series: Option<&Bound<'_, PyAny>>,
            base: Option<&Bound<'_, PyAny>>,
        ) => Waterfall, WaterfallArgs { category, delta, value, measure, series, base };
    }
    inputs (slf, native, config, roots) {
        fn hue_cells(values: &Bound<'_, PyAny>): Hue => input::hue_cells(config, roots, values);
        fn hue_columns(): Hue => input::hue_columns(config, roots, slf.py());
        fn group_cells(values: &Bound<'_, PyAny>): Group => input::group_cells(config, roots, values);
        fn group_columns(): Group => input::group_columns(config, roots, slf.py());
        fn series_cells(values: &Bound<'_, PyAny>): Series => input::series_cells(config, roots, values);
        fn series_columns(): Series => input::series_columns(config, roots, slf.py());
        fn source_rows_cells(values: &Bound<'_, PyAny>): All => input::source_rows_cells(config, roots, values);
        fn column_labels(labels: &Bound<'_, PyAny>): ColumnLabels => input::column_labels(config, roots, labels);
        fn estimate_status(values: &Bound<'_, PyAny>): EstimateStatus => input::estimate_status(config, roots, values);
        fn estimate_status_boolean(values: &Bound<'_, PyAny>): EstimateStatus => input::estimate_status_boolean(config, roots, values);
        fn estimate_status_categorical(values: &Bound<'_, PyAny>, mapping: &Bound<'_, PyAny>): EstimateStatus =>
            input::estimate_status_categorical(config, roots, values, mapping);
        fn x_labels(labels: &Bound<'_, PyAny>): Heatmap => input::x_labels(config, roots, labels);
        fn y_labels(labels: &Bound<'_, PyAny>): Heatmap => input::y_labels(config, roots, labels);

        fn line_color(segments:bool,value:&Bound<'_,PyAny>): PathStroke =>
            input::line_color(config,roots,segments,value);
        fn markers_at(rule:&str,value:&Bound<'_,PyAny>,by_series:bool): Markers =>
            input::panel::markers_at(config,roots,rule,value,by_series);
        fn interval_selection(rule: &str, value: &Bound<'_, PyAny>, by_series: bool, drawn: bool): IntervalArms =>
            input::panel::interval_selection(config, roots, rule, value, by_series, drawn);
        fn interval_selection_on(axis: &Bound<'_, PyAny>, rule: &str, value: &Bound<'_, PyAny>, by_series: bool, drawn: bool): Errorbar => {
            let axis = crate::values::error_arms::extract_axis_xy(axis)?;
            input::panel::interval_selection_on(config, roots, axis, rule, value, by_series, drawn)
        };
        fn histogram_set_weights(values: &Bound<'_, PyAny>): Histogram =>
            input::set_weights(config,roots,values);
        fn distribution_weights(values: &Bound<'_, PyAny>): DistributionSamples =>
            input::panel::distribution_weights(config,roots,values);
        fn sample_weights(values: &Bound<'_, PyAny>, kind: &str): SampleWeights =>
            input::panel::sample_weights(config,roots,values,kind,|plot,binding| match binding{
                Some((values,kind))=>plot.weights(values,kind),
                None=>plot.clear_weights(),
            });
        fn summary_sampling_units(values: &Bound<'_, PyAny>): SummaryLine =>
            input::panel::summary_sampling_units(config, roots, values);
        fn highlight_cells(values: &Bound<'_, PyAny>): Heatmap => input::highlight_cells(config, roots, values);
        fn confusion_display_mask(values:&Bound<'_,PyAny>): ConfusionMatrix=>input::confusion::mask(config,roots,values);
        fn display_mask(values: &Bound<'_, PyAny>): Heatmap => input::display_mask(config, roots, values);
        fn annotation_values(values: &Bound<'_, PyAny>): Heatmap => input::annotation_values(config, roots, values);

        fn labels_at(
            values: &Bound<'_, PyAny>, layout: &Bound<'_, PyAny>, color: &Bound<'_, PyAny>,
            alpha: &Bound<'_, PyAny>, syntax: &Bound<'_, PyAny>, repel: &Bound<'_, PyAny>,
        ): ObservationPoints => input::labels::scatter(config, roots, values, input::labels::options(layout, color, alpha, syntax, repel)?);

        fn line_band(lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>): Line => input::line_band(config, roots, lower, upper);
        #[pyo3(signature = (bands=None, *, levels=None, lower=None, upper=None, unit=None))]
        fn line_band_levels(
            bands: Option<&Bound<'_, PyAny>>,
            levels: Option<&Bound<'_, PyAny>>,
            lower: Option<&Bound<'_, PyAny>>,
            upper: Option<&Bound<'_, PyAny>>,
            unit: Option<&Bound<'_, PyAny>>,
        ): Line => input::line_band_levels(config, roots, bands, levels, lower, upper, unit);
        fn facet_row(values: &Bound<'_, PyAny>): Facet => input::facet_row(config, roots, values);
        fn facet_column(values: &Bound<'_, PyAny>): Facet => input::facet_column(config, roots, values);
        fn facet_row_cells(values: &Bound<'_, PyAny>): Facet => input::facet_row_cells(config, roots, values);
        fn facet_column_cells(values: &Bound<'_, PyAny>): Facet => input::facet_column_cells(config, roots, values);
        fn facet_wrap(values: &Bound<'_, PyAny>, columns: usize): Facet => input::facet_wrap(config, roots, values, columns);
        fn facet_wrap_cells(values: &Bound<'_, PyAny>, columns: usize): Facet => input::facet_wrap_cells(config, roots, values, columns);
        fn facet_grid(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>): Facet => input::facet_grid(config, roots, row, column);
        fn facet_grid_row_cells(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>): Facet => input::facet_grid_row_cells(config, roots, row, column);
        fn facet_grid_column_cells(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>): Facet => input::facet_grid_column_cells(config, roots, row, column);
        fn facet_grid_cells(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>): Facet => input::facet_grid_cells(config, roots, row, column);
        fn facet_columns_row(): Facet => input::facet_columns_row(config, roots, slf.py());
        fn facet_columns_column(): Facet => input::facet_columns_column(config, roots, slf.py());
        fn facet_columns_wrap(columns: usize): Facet => input::facet_columns_wrap(config, roots, columns, slf.py());
        fn facet_grid_columns_row(column: &Bound<'_, PyAny>): Facet => input::facet_grid_columns_row(config, roots, column);
        fn facet_grid_columns_column(row: &Bound<'_, PyAny>): Facet => input::facet_grid_columns_column(config, roots, row);
        fn facet_grid_columns_row_cells(column: &Bound<'_, PyAny>): Facet => input::facet_grid_columns_row_cells(config, roots, column);
        fn facet_grid_columns_column_cells(row: &Bound<'_, PyAny>): Facet => input::facet_grid_columns_column_cells(config, roots, row);

        // Keep every presence-sensitive result/layer value as Bound. Only an
        // independent source's None becomes absence, never main-source lookup.
        #[allow(clippy::too_many_arguments, reason = "complete independent Line layer fields and legend presence markers")]
        fn line_point_layer(
            data: &Bound<'_, PyAny>, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>,
            labels: &Bound<'_, PyAny>, color: &Bound<'_, PyAny>, radius: &Bound<'_, PyAny>,
            alpha: &Bound<'_, PyAny>, legend_label: &Bound<'_, PyAny>,
            legend_label_style: &Bound<'_, PyAny>, legend_label_layout: &Bound<'_, PyAny>,
            label_text_layout: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
            labels_at: &Bound<'_, PyAny>, label_layout: &Bound<'_, PyAny>,
            label_color: &Bound<'_, PyAny>, label_alpha: &Bound<'_, PyAny>, label_syntax: &Bound<'_, PyAny>,
            label_repel: &Bound<'_, PyAny>,
            facet: &Bound<'_, PyAny>, target: &Bound<'_, PyAny>, split: &Bound<'_, PyAny>,
            split_row: &Bound<'_, PyAny>, split_column: &Bound<'_, PyAny>,
        ): Line => input::line_point_layer(slf.py(), config, roots, LinePointLayerArgs {
            data: (!data.is_none()).then_some(data), x, y, labels, color, radius, alpha,
            labels_at, label_options: if labels_at.is_none() {
                if [label_layout, label_color, label_alpha, label_syntax, label_repel].iter().any(|value| !value.is_none()) {
                    return Err(PyTypeError::new_err("label options require labels_at"));
                }
                None
            } else {
                if !labels.is_none() {
                    return Err(PyTypeError::new_err("labels and labels_at are mutually exclusive"));
                }
                Some(input::labels::options(label_layout, label_color, label_alpha, label_syntax, label_repel)?)
            },
            legend_label, legend_label_style, legend_label_layout, label_text_layout, unset,
            facet, target, split, split_row, split_column,
        });
        #[allow(clippy::too_many_arguments, reason = "exclusive source, attached target, marks and facet bindings")]
        fn significance_attached(
            data: &Bound<'_, PyAny>, target: &Bound<'_, PyAny>,
            target_value: &Bound<'_, PyAny>, target_series: &Bound<'_, PyAny>,
            marks: &Bound<'_, PyAny>, mapping: &Bound<'_, PyAny>, mark: &Bound<'_, PyAny>,
            facet: &Bound<'_, PyAny>, split: &Bound<'_, PyAny>,
            split_row: &Bound<'_, PyAny>, split_column: &Bound<'_, PyAny>,
            unset: &Bound<'_, PyAny>,
        ): AttachedSignificance => input::significance_attached(slf.py(), config, roots, AttachedArgs {
            source: ResultSourceArgs::new(data, unset),
            target: ResultTargetArgs { input: target, series: target_series, value: target_value },
            marks: ResultMarksArgs { marks, mapping, mark },
            scope: ResultScopeArgs { facet, split, split_row, split_column }, unset,
        });
        #[allow(clippy::too_many_arguments, reason = "exclusive source, pairwise targets, marks and facet bindings")]
        fn significance_pairwise(
            data: &Bound<'_, PyAny>, left: &Bound<'_, PyAny>, right: &Bound<'_, PyAny>,
            left_value: &Bound<'_, PyAny>, right_value: &Bound<'_, PyAny>,
            left_series: &Bound<'_, PyAny>, right_series: &Bound<'_, PyAny>,
            marks: &Bound<'_, PyAny>, mapping: &Bound<'_, PyAny>, mark: &Bound<'_, PyAny>,
            facet: &Bound<'_, PyAny>, split: &Bound<'_, PyAny>,
            split_row: &Bound<'_, PyAny>, split_column: &Bound<'_, PyAny>,
            unset: &Bound<'_, PyAny>,
        ): PairwiseSignificance => input::significance_pairwise(slf.py(), config, roots, PairwiseArgs {
            source: ResultSourceArgs::new(data, unset),
            left: ResultTargetArgs { input: left, series: left_series, value: left_value },
            right: ResultTargetArgs { input: right, series: right_series, value: right_value },
            marks: ResultMarksArgs { marks, mapping, mark },
            scope: ResultScopeArgs { facet, split, split_row, split_column }, unset,
        });

        // D receives the original values and presence markers, including opacity
        // coefficients and map settings. Collection fields stay Bound -> Some(field):
        // an explicit Python None is not the omitted empty keys/facets case.
        fn point_alpha(input: &Bound<'_, PyAny>): PointAlpha =>
            input::point_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Row(AlphaInputArgs::Raw(input)));
        fn point_alpha_cells(input: &Bound<'_, PyAny>): PointAlpha =>
            input::point_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Cells(AlphaInputArgs::Raw(input)));
        fn point_alpha_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn point_alpha_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Categories { input, mapper }));
        fn point_alpha_cells_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn point_alpha_cells_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Categories { input, mapper }));
        fn point_alpha_single(input: &Bound<'_, PyAny>): PointAlpha =>
            input::point_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Single(AlphaInputArgs::Raw(input)));
        fn point_alpha_single_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleMap {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            });
        fn point_alpha_single_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleCategories { input, mapper });
        fn point_alpha_keyed(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "complete keyed alpha scope and exclusive numeric map fields")]
        fn point_alpha_keyed_map(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn point_alpha_keyed_map_categories(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn point_alpha_keyed_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent keyed alpha scope and exclusive numeric map fields")]
        fn point_alpha_keyed_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn point_alpha_keyed_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn point_alpha_columns(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "generated-column alpha scope and exclusive numeric map fields")]
        fn point_alpha_columns_map(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn point_alpha_columns_map_categories(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn point_alpha_columns_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys), input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent generated-column scope and exclusive numeric map fields")]
        fn point_alpha_columns_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn point_alpha_columns_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): PointAlpha => input::point_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });

        fn line_alpha(input: &Bound<'_, PyAny>): LineAlpha =>
            input::line_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Row(AlphaInputArgs::Raw(input)));
        fn line_alpha_cells(input: &Bound<'_, PyAny>): LineAlpha =>
            input::line_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Cells(AlphaInputArgs::Raw(input)));
        fn line_alpha_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn line_alpha_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Categories { input, mapper }));
        fn line_alpha_cells_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn line_alpha_cells_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Categories { input, mapper }));
        fn line_alpha_single(input: &Bound<'_, PyAny>): LineAlpha =>
            input::line_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Single(AlphaInputArgs::Raw(input)));
        fn line_alpha_single_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleMap {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            });
        fn line_alpha_single_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleCategories { input, mapper });
        fn line_alpha_keyed(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "complete keyed alpha scope and exclusive numeric map fields")]
        fn line_alpha_keyed_map(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn line_alpha_keyed_map_categories(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn line_alpha_keyed_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent keyed alpha scope and exclusive numeric map fields")]
        fn line_alpha_keyed_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn line_alpha_keyed_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn line_alpha_columns(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "generated-column alpha scope and exclusive numeric map fields")]
        fn line_alpha_columns_map(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn line_alpha_columns_map_categories(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn line_alpha_columns_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys), input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent generated-column scope and exclusive numeric map fields")]
        fn line_alpha_columns_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn line_alpha_columns_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): LineAlpha => input::line_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });

        fn fill_alpha(input: &Bound<'_, PyAny>): FillAlpha =>
            input::fill_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Row(AlphaInputArgs::Raw(input)));
        fn fill_alpha_cells(input: &Bound<'_, PyAny>): FillAlpha =>
            input::fill_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Cells(AlphaInputArgs::Raw(input)));
        fn fill_alpha_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn fill_alpha_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Row(AlphaInputArgs::Categories { input, mapper }));
        fn fill_alpha_cells_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            }));
        fn fill_alpha_cells_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Cells(AlphaInputArgs::Categories { input, mapper }));
        fn fill_alpha_single(input: &Bound<'_, PyAny>): FillAlpha =>
            input::fill_alpha(slf.py(), config, roots,
                AlphaRequestArgs::Single(AlphaInputArgs::Raw(input)));
        fn fill_alpha_single_map(
            input: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleMap {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            });
        fn fill_alpha_single_map_categories(
            input: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::SingleCategories { input, mapper });
        fn fill_alpha_keyed(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "complete keyed alpha scope and exclusive numeric map fields")]
        fn fill_alpha_keyed_map(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn fill_alpha_keyed_map_categories(
            input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Main, keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn fill_alpha_keyed_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                keys, input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent keyed alpha scope and exclusive numeric map fields")]
        fn fill_alpha_keyed_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn fill_alpha_keyed_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>, keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Keyed {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)), keys,
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn fill_alpha_columns(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "generated-column alpha scope and exclusive numeric map fields")]
        fn fill_alpha_columns_map(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn fill_alpha_columns_map_categories(
            input: &Bound<'_, PyAny>, column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Main, column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });
        fn fill_alpha_columns_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys), input: AlphaInputArgs::Raw(input),
            });
        #[allow(clippy::too_many_arguments, reason = "independent generated-column scope and exclusive numeric map fields")]
        fn fill_alpha_columns_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Numeric {
                    input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
                },
            });
        fn fill_alpha_columns_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            column_key: &Bound<'_, PyAny>, other_keys: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): FillAlpha => input::fill_alpha(slf.py(), config, roots,
            AlphaRequestArgs::Columns {
                source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
                column_key, other_keys: Some(other_keys),
                input: AlphaInputArgs::Categories { input, mapper },
            });

        fn fill_alpha_bins(
            input: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            facets: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Main, lower, upper, facets: Some(facets),
            input: AlphaInputArgs::Raw(input),
        });
        #[allow(clippy::too_many_arguments, reason = "exact bin selectors and exclusive numeric map fields")]
        fn fill_alpha_bins_map(
            input: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            facets: &Bound<'_, PyAny>, linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Main, lower, upper, facets: Some(facets),
            input: AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            },
        });
        fn fill_alpha_bins_map_categories(
            input: &Bound<'_, PyAny>, lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>,
            facets: &Bound<'_, PyAny>, mapper: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Main, lower, upper, facets: Some(facets),
            input: AlphaInputArgs::Categories { input, mapper },
        });
        fn fill_alpha_bins_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>, facets: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
            lower, upper, facets: Some(facets), input: AlphaInputArgs::Raw(input),
        });
        #[allow(clippy::too_many_arguments, reason = "independent exact bin selectors and exclusive numeric map fields")]
        fn fill_alpha_bins_map_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>, facets: &Bound<'_, PyAny>,
            linear: &Bound<'_, PyAny>, log10: &Bound<'_, PyAny>,
            threshold: &Bound<'_, PyAny>, continuous: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
            lower, upper, facets: Some(facets),
            input: AlphaInputArgs::Numeric {
                input, map: AlphaMapArgs { linear, log10, threshold, continuous, unset },
            },
        });
        fn fill_alpha_bins_map_categories_from_data(
            data: &Bound<'_, PyAny>, input: &Bound<'_, PyAny>,
            lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>, facets: &Bound<'_, PyAny>,
            mapper: &Bound<'_, PyAny>,
        ): Histogram => input::fill_alpha_bins(slf.py(), config, roots, AlphaBinsArgs {
            source: AlphaSourceArgs::Independent((!data.is_none()).then_some(data)),
            lower, upper, facets: Some(facets),
            input: AlphaInputArgs::Categories { input, mapper },
        });
    }
    api {
    text {
        title, get_title: All => clear_title_style, clear_title_layout;
        subtitle, get_subtitle: All => clear_subtitle_style, clear_subtitle_layout;
        caption, get_caption: All => clear_caption_style, clear_caption_layout;
        x_label, get_x_label: All => clear_x_label_style, clear_x_label_layout;
        y_label, get_y_label: All => clear_y_label_style, clear_y_label_layout;
        color_label, get_color_label: ContinuousColor => clear_color_label_style, clear_color_label_layout;
        hue_label, get_hue_label: Raincloud => clear_hue_label_style, clear_hue_label_layout;
    }
    clear {
        clear_title_style: All;
        clear_title_layout: All;
        clear_subtitle_style: All;
        clear_subtitle_layout: All;
        clear_caption_style: All;
        clear_caption_layout: All;
        clear_x_label_style: All;
        clear_x_label_layout: All;
        clear_y_label_style: All;
        clear_y_label_layout: All;
        clear_color_label_style: ContinuousColor;
        clear_color_label_layout: ContinuousColor;
        clear_hue_label_style: Raincloud;
        clear_hue_label_layout: Raincloud;
        color_by_sign: HorizontalBar;
        zero_line: ZeroLine;
        hide_point_outline: PointOutline;
    }
    layout {
        x_tick_text_layout: XAxisText;
        y_tick_text_layout: YAxisText;
        facet_row_text_layout: Facet;
        facet_column_text_layout: Facet;
        estimate_detail_text_layout: EstimateDetailText;
        significance_text_layout: SignificanceStyle;
        matrix_row_text_layout: MatrixFamily;
        matrix_column_text_layout: MatrixFamily;
        value_text_layout: CellOptions;
        null_row_text_layout: Heatmap;
        total_text_layout: Waterfall;
    }
    format {
        x_tick_format: NumericX => XFormat;
        y_tick_format: NumericY => YFormat;
        x_minor_tick_format: NumericX => XMinorFormat;
        y_minor_tick_format: NumericY => YMinorFormat;
        color_label_format: ContinuousColor => ColorFormat;
        estimate_label_format: Coefficient => EstimateLabels;
        cell_value_format: CellOptions => HeatmapValues;
        proportion_format: ConfusionMatrix => ConfusionProportion;
        total_format: Waterfall => TotalFormat;
        value_format: StageFunnel => StageValueFormat;
        percent_format: StageFunnel => StagePercentFormat;
        point_alpha_label_format: PointAlpha => PointAlphaFormat;
        line_alpha_label_format: LineAlpha => LineAlphaFormat;
        fill_alpha_label_format: FillAlpha => FillAlphaFormat;
    }
    generation {
        x_tick_generation, get_x_tick_generation: NumericX => XTick;
        y_tick_generation, get_y_tick_generation: NumericY => YTick;
    }
    flag {
        show_markers: Markers;
        x_reversed: NumericX;
        y_reversed: NumericY;
        connectors: Connectors;
        show_values: StageFunnel;
        terminal_total: Waterfall;
        direction_cues: Waterfall;
        annotations: Heatmap;
        estimate_labels: Coefficient;
    }
    }
    manual {
    #[staticmethod]
    #[pyo3(signature = (data=None, *, function, domain=None, nodes=None, samples=None, sampling=None))]
    fn line_function(
        data: Option<&Bound<'_, PyAny>>,
        function: &Bound<'_, PyAny>,
        domain: Option<&Bound<'_, PyAny>>,
        nodes: Option<&Bound<'_, PyAny>>,
        samples: Option<&Bound<'_, PyAny>>,
        sampling: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let py = function.py();
        let default_theme = PyTheme::capture_default(py)?;
        let (func, func_roots) = values::curve::extract_scalar_function(function)?;
        let curve_domain = values::curve::extract_line_domain(data, domain, nodes)?;
        let curve_sampling = values::curve::extract_sampling(samples, sampling, curve_domain.get_nodes().is_some())?;
        let mut native = core::Plot::line_function(curve_domain, func).default_theme(default_theme);
        if let Some(s) = curve_sampling {
            native = native.sampling(s);
        }
        let mut roots = PlotRoots::default();
        if !func_roots.is_empty() {
            roots.prepare_slot(&CallbackSlot::CurveFunction, &func_roots)?;
            let _ = roots.replace(CallbackSlot::CurveFunction, func_roots);
        }
        Ok(Self {
            native: Some(Arc::new(NativePlot::Line(input::Config::restored(native)?))),
            roots,
            inputs: input::InputRoots::default(),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, function, parameter=None, nodes=None, samples=None, sampling=None, periodic=false, parameter_unit=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit 2D parametric curve constructor keywords match public Python API"
    )]
    fn line_path_function(
        data: Option<&Bound<'_, PyAny>>,
        function: &Bound<'_, PyAny>,
        parameter: Option<&Bound<'_, PyAny>>,
        nodes: Option<&Bound<'_, PyAny>>,
        samples: Option<&Bound<'_, PyAny>>,
        sampling: Option<&Bound<'_, PyAny>>,
        periodic: bool,
        parameter_unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let py = function.py();
        let default_theme = PyTheme::capture_default(py)?;
        let (func, func_roots) = values::curve::extract_parametric_function(function)?;
        let curve_domain =
            values::curve::extract_parametric_domain(data, parameter, nodes, periodic, parameter_unit)?;
        let curve_sampling = values::curve::extract_sampling(samples, sampling, curve_domain.get_nodes().is_some())?;
        let mut native =
            core::Plot::line_path_function(curve_domain, func).default_theme(default_theme);
        if let Some(s) = curve_sampling {
            native = native.sampling(s);
        }
        let mut roots = PlotRoots::default();
        if !func_roots.is_empty() {
            roots.prepare_slot(&CallbackSlot::CurveFunction, &func_roots)?;
            let _ = roots.replace(CallbackSlot::CurveFunction, func_roots);
        }
        Ok(Self {
            native: Some(Arc::new(NativePlot::LinePath(input::Config::restored(native)?))),
            roots,
            inputs: input::InputRoots::default(),
        })
    }

    fn curve_sampling(
        slf: &Bound<'_, Self>,
        sampling: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let parsed = sampling
            .extract::<PyRef<'_, values::curve::PyCurveSampling>>()?
            .native
            .clone();
        Self::update(slf, |native| match native {
            NativePlot::Line(config) => Ok(NativePlot::Line(
                config.map_native(|plot| plot.sampling(parsed)),
            )),
            NativePlot::LinePath(config) => Ok(NativePlot::LinePath(
                config.map_native(|plot| plot.sampling(parsed)),
            )),
            _ => Err(PyTypeError::new_err(
                "sampling() applies only to Line and LinePath",
            )),
        })
    }

    #[pyo3(signature = (domain=None, *, data=None, nodes=None))]
    fn curve_domain(
        slf: &Bound<'_, Self>,
        domain: Option<&Bound<'_, PyAny>>,
        data: Option<&Bound<'_, PyAny>>,
        nodes: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let parsed = values::curve::extract_line_domain(data, domain, nodes)?;
        Self::update(slf, |native| match native {
            NativePlot::Line(config) => Ok(NativePlot::Line(
                config.map_native(|plot| plot.domain(parsed)),
            )),
            _ => Err(PyTypeError::new_err("domain() applies only to Line")),
        })
    }

    #[pyo3(signature = (parameter=None, *, data=None, nodes=None))]
    fn curve_parameter(
        slf: &Bound<'_, Self>,
        parameter: Option<&Bound<'_, PyAny>>,
        data: Option<&Bound<'_, PyAny>>,
        nodes: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let parsed = values::curve::extract_parametric_domain(data, parameter, nodes, false, None)?;
        Self::update(slf, |native| match native {
            NativePlot::LinePath(config) => Ok(NativePlot::LinePath(
                config.map_native(|plot| plot.parameter(parsed)),
            )),
            _ => Err(PyTypeError::new_err("parameter() applies only to LinePath")),
        })
    }

    fn curve_periodic(slf: &Bound<'_, Self>, periodic: bool) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::LinePath(config) => Ok(NativePlot::LinePath(
                config.map_native(|plot| plot.periodic(periodic)),
            )),
            _ => Err(PyTypeError::new_err("periodic() applies only to LinePath")),
        })
    }

    fn curve_parameter_unit(slf: &Bound<'_, Self>, unit: &Bound<'_, PyAny>) -> PyResult<()> {
        let parsed = extract_unit(unit)?;
        Self::update(slf, |native| match native {
            NativePlot::LinePath(config) => {
                let plot = config
                    .native
                    .parameter_unit(parsed)
                    .map_err(crate::native_error)?;
                Ok(NativePlot::LinePath(input::Config {
                    native: plot,
                    origin: config.origin,
                }))
            }
            _ => Err(PyTypeError::new_err(
                "parameter_unit() applies only to LinePath",
            )),
        })
    }

    fn get_curve_domain(&self) -> PyResult<Option<values::curve::PyCurveDomain>> {
        let native = native_snapshot(self.native.as_ref())?;
        let domain = match native.as_ref() {
            NativePlot::Line(config) => config.native.get_domain().cloned(),
            NativePlot::LinePath(config) => config.native.get_domain().cloned(),
            _ => None,
        };
        Ok(domain.map(|native| values::curve::PyCurveDomain { native }))
    }

    fn get_curve_sampling(&self) -> PyResult<Option<values::curve::PyCurveSampling>> {
        let native = native_snapshot(self.native.as_ref())?;
        let sampling = match native.as_ref() {
            NativePlot::Line(config) => config.native.get_sampling().cloned(),
            NativePlot::LinePath(config) => config.native.get_sampling().cloned(),
            _ => None,
        };
        Ok(sampling.map(|native| values::curve::PyCurveSampling { native }))
    }

    fn get_curve_periodic(&self) -> PyResult<Option<bool>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(match native.as_ref() {
            NativePlot::LinePath(config) => config.native.get_periodic(),
            _ => None,
        })
    }

    fn get_curve_function(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Line(config) => {
                let Some(func) = config.native.get_function() else {
                    return Ok(py.None());
                };
                if func.is_portable() {
                    Ok(Py::new(py, values::curve::PyFunction { native: func.clone() })?.into_any())
                } else {
                    let slot_roots = self.roots.slot_roots(&CallbackSlot::CurveFunction);
                    if let Some(holder) = slot_roots.first() {
                        holder.try_borrow(py)?.callable(py)
                    } else {
                        Ok(Py::new(py, values::curve::PyFunction { native: func.clone() })?.into_any())
                    }
                }
            }
            NativePlot::LinePath(config) => {
                let Some(func) = config.native.get_function() else {
                    return Ok(py.None());
                };
                let slot_roots = self.roots.slot_roots(&CallbackSlot::CurveFunction);
                if func.custom_handle().is_some() {
                    if let Some(holder) = slot_roots.first() {
                        return holder.try_borrow(py)?.callable(py);
                    }
                }
                let roots = callbacks::clone_live_roots(py, slot_roots)?;
                Ok(Py::new(
                    py,
                    values::curve::PyParametricFunction {
                        native: func.clone(),
                        roots,
                    },
                )?
                .into_any())
            }
            _ => Ok(py.None()),
        }
    }

    #[pyo3(signature = (*, panel=None, cancel=None))]
    fn sample_result(
        slf: &Bound<'_, Self>,
        panel: Option<&values::data::access::PyPanelPath>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::curve::PySampleResult> {
        let panel = panel.map_or_else(core::layout::PanelPath::root, |p| p.native.clone());
        let result = Self::with_snapshot(slf, operation::options(cancel), move |native, options| {
            match native {
                NativePlot::Line(config) => {
                    config.native.sample_result_in_with_operation(&panel, options)
                }
                NativePlot::LinePath(config) => {
                    config.native.sample_result_in_with_operation(&panel, options)
                }
                _ => Err(core::Error::Data(
                    "sample_result() applies only to function-backed Line and LinePath".into(),
                )),
            }
        })?;
        Ok(values::curve::PySampleResult { native: result })
    }

    #[staticmethod]
    fn supplied_ellipse(
        py: Python<'_>,
        center: [f64; 2],
        covariance: [[f64; 2]; 2],
        n_std: f64,
    ) -> PyResult<Self> {
        let native = core::Plot::covariance_ellipse_from_covariance(center, covariance, n_std)
            .default_theme(PyTheme::capture_default(py)?);
        Ok(Self {
            native: Some(Arc::new(NativePlot::CovarianceEllipse(input::Config::restored(native)?))),
            roots: PlotRoots::default(),
            inputs: input::InputRoots::default(),
        })
    }

    #[staticmethod]
    fn geometry(py:Python<'_>,shapes:&values::elements::PyGeometry2D)->PyResult<Self>{
        let native=core::Plot::geometry(shapes.native.clone()).map_err(crate::native_error)?.default_theme(PyTheme::capture_default(py)?);
        Ok(Self{
            native:Some(Arc::new(NativePlot::Drawing(input::Config::restored(native)?))),
            roots:PlotRoots::default(),
            inputs:shapes.inputs.clone_ref(py),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (*, axes=None))]
    fn drawing(py: Python<'_>, axes: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let mut native = core::Drawing::new().default_theme(default_theme);
        if let Some(axes_obj) = axes {
            if axes_obj.is_instance_of::<pyo3::types::PyString>() {
                return Err(PyTypeError::new_err(
                    "Drawing axes= must be a sequence of 'x', 'y', or AxisRef, not a bare str",
                ));
            }
            let mut list = Vec::new();
            for item in axes_obj.try_iter()? {
                list.push(crate::values::numeric::coords::extract_axis_ref(&item?)?);
            }
            native = native.axes(list).map_err(crate::native_error)?;
        }
        Ok(Self {
            native: Some(Arc::new(NativePlot::Drawing(input::Config::restored(native)?))),
            roots: PlotRoots::default(),
            inputs: input::InputRoots::default(),
        })
    }

    fn set_drawing_axes(slf: &Bound<'_, Self>, axes: &Bound<'_, PyAny>) -> PyResult<()> {
        if axes.is_instance_of::<pyo3::types::PyString>() {
            return Err(PyTypeError::new_err(
                "axes() requires a sequence of 'x', 'y', or AxisRef, not a bare str",
            ));
        }
        let mut list = Vec::new();
        for item in axes.try_iter()? {
            list.push(crate::values::numeric::coords::extract_axis_ref(&item?)?);
        }
        Self::update(slf, |native| {
            let NativePlot::Drawing(mut config) = native else {
                return Err(PyTypeError::new_err("axes() is only valid on Drawing"));
            };
            config.native = config.native.axes(list).map_err(crate::native_error)?;
            Ok(NativePlot::Drawing(config))
        })
    }

    fn get_drawing_axes(&self, py: Python<'_>) -> PyResult<Vec<Py<crate::values::numeric::coords::PyAxisRef>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Drawing(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("get_axes() is only valid on Drawing"));
        };
        config
            .native
            .get_axes()
            .iter()
            .cloned()
            .map(|native| Py::new(py, crate::values::numeric::coords::PyAxisRef { native }))
            .collect()
    }

    fn as_drawing(slf: &Bound<'_, Self>) -> PyResult<Self> {
        let py = slf.py();
        let (native_arc, mut new_roots, new_inputs) = {
            let owner = slf.try_borrow()?;
            let arc = native_snapshot(owner.native.as_ref())?;
            let mut roots = PlotRoots::default();
            owner.roots.clone_into(py, &mut roots)?;
            let inputs = owner.inputs.clone_ref(py);
            (arc, roots, inputs)
        };
        macro_rules! into_drawing {
            ([$($kind:ident),+]) => {
                match (*native_arc).clone() {
                    $(NativePlot::$kind(config) => config.native.into_drawing(),)+
                    NativePlot::MappedMatrix(_) => return Err(PyTypeError::new_err(
                        "a Matrix with mounted scientific drawings cannot become a Drawing",
                    )),
                    NativePlot::MappedMarginal(_) => return Err(PyTypeError::new_err(
                        "a Marginal with mounted scientific drawings cannot become a Drawing",
                    )),
                    NativePlot::Table(_) => return Err(PyTypeError::new_err(
                        "Table has no scientific layers and cannot become a Drawing",
                    )),
                }
            };
        }
        let converted = ordinary_families!(into_drawing,);
        let _ = &mut new_roots;
        Ok(Self {
            native: Some(Arc::new(NativePlot::Drawing(input::Config::restored(
                converted,
            )?))),
            roots: new_roots,
            inputs: new_inputs,
        })
    }

    #[pyo3(signature = (child, *, rect, facet=None, target=None, connectors=false, source_window=None))]
    fn inset(
        slf: &Bound<'_, Self>,
        child: &Bound<'_, Self>,
        rect: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
        connectors: bool,
        source_window: Option<PyRef<'_, PyAxisWindow2D>>,
    ) -> PyResult<()> {
        let py = slf.py();
        // Conversions may edit either owner. Capture both without holding
        // a Python borrow through conversion or selection.
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let (child_native, child_forest) = child.try_borrow()?.snapshot_inset_forest(py)?;
        let source_window = source_window.map(|window| window.native.clone());
        let rect = crate::values::layout_report::parse_inset_rect(rect)?;
        let view_target = values::object_model::extract_view_target_with_selection(
            facet,
            target,
            |selection| {
                all_families!(call_configs, expected.as_ref(), config =>
                    config.native.select_panels(selection).map_err(crate::native_error))
            },
        )?;
        let options = inset_options(connectors, source_window, facet.is_some(), view_target);
        let child_plot = all_families!(
            call_configs,
            (*child_native).clone(),
            config => config.native.erase()
        );
        macro_rules! inset_all {
            ([$($kind:ident),+] $val:expr) => {
                match $val {
                    $(NativePlot::$kind(mut config) => {
                        config.native = config
                            .native
                            .inset_with(&child_plot, rect, options.clone())
                            .map_err(crate::native_error)?;
                        Ok::<NativePlot, PyErr>(NativePlot::$kind(config))
                    }),+
                }
            };
        }
        let incoming = Arc::new(all_families!(inset_all, expected.as_ref().clone())?);
        let (selected, retain_template) =
            inset_occurrence_selection(&expected, options.get_target())?;
        let slot = {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            owner.roots.next_inset_slot(&selected)
        };
        let (child_roots, child_template) =
            child_forest.into_occurrence_roots(py, &selected, slot, retain_template)?;
        let mut incoming_roots = Some(child_roots);
        let mut declaration = Some(super::PlotInsetDeclaration {
            slot,
            target: match options.get_target() {
                Some(core::elements::ViewTarget::Members(_)) =>
                    Some(core::elements::ViewTarget::Members(selected)),
                target => target.cloned(),
            },
            template: child_template,
        });
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during inset preparation; the stale inset was not committed",
                ));
            }
            owner.roots.prepare_inset(
                incoming_roots
                    .as_ref()
                    .expect("prepared inset roots are committed once"),
            )?;
            retired = owner.native.replace(incoming);
            owner.roots.push_inset(
                incoming_roots
                    .take()
                    .expect("prepared inset roots are committed once"),
                declaration
                    .take()
                    .expect("prepared inset declaration is committed once"),
            );
            Ok(())
        })();
        drop((retired, incoming_roots, declaration));
        result
    }

    #[pyo3(signature = (prepare, *, facet=None, target=None, split=None, split_row=None, split_column=None, source_view=None, x_axis=None, y_axis=None, order=None, before=None, after=None, domain=None, key=values::omitted(), clip=None, name=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "public Plot.add targeting and overlay keyword bundle"
    )]
    fn add_content(
        slf: &Bound<'_, Self>,
        prepare: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
        split: Option<&Bound<'_, PyAny>>,
        split_row: Option<&Bound<'_, PyAny>>,
        split_column: Option<&Bound<'_, PyAny>>,
        source_view: Option<&Bound<'_, PyAny>>,
        x_axis: Option<&Bound<'_, PyAny>>,
        y_axis: Option<&Bound<'_, PyAny>>,
        order: Option<&str>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        domain: Option<&str>,
        key: Py<PyAny>,
        clip: Option<&Bound<'_, PyAny>>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        // Conversion and layer binding may reenter the owner. Keep the original
        // version through attachment without holding a borrow across Python.
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let name = name.map(PyAnyMethods::extract::<String>).transpose()?;
        let content = &prepare.call0()?;
        let key = values::object_model::attachment_key(&key.into_bound(py))?;
        let mut layer_inputs: Option<crate::input::InputRoots> = None;
        let (snapshot, roots): (core::elements::ElementSnapshot, CallbackRoots) = if let Ok(drawn) =
            content.extract::<PyRef<'_, values::object_model::PyDrawnElement>>()
        {
            (drawn.native.clone().into(), Vec::new())
        } else if let Ok(layer) = content.extract::<PyRef<'_, values::data::access::PyLayer>>() {
            let (native, r, inp) = layer.snapshot_parts_with_inputs(py)?;
            layer_inputs = Some(inp);
            (native.into(), r)
        } else if let Ok(el) = content.extract::<PyRef<'_, values::elements::PyElement>>() {
            let (native, r) = el.snapshot(py)?;
            (native.into(), r)
        } else if let Ok(shapes)=content.extract::<PyRef<'_,values::elements::PyGeometry2D>>() {
            layer_inputs=Some(shapes.inputs.clone_ref(py));
            (core::Layer::geometry(shapes.native.clone()).map_err(crate::native_error)?.into(),Vec::new())
        } else if let Ok(geom) = values::elements::extract_geometry(content) {
            (geom.into(), Vec::new())
        } else {
            return Err(PyTypeError::new_err(
                "add() expects Layer, Element, Path2D, Polygon, MultiPolygon, Geometry2D, or DrawnElement",
            ));
        };
        let has_overlay_opts = facet.is_some()
            || target.is_some()
            || split.is_some()
            || split_row.is_some()
            || split_column.is_some()
            || source_view.is_some()
            || x_axis.is_some()
            || y_axis.is_some()
            || order.is_some()
            || before.is_some()
            || after.is_some()
            || domain.is_some()
            || key.is_some()
            || clip.is_some();
        Self::commit_added_layer(slf, &expected, roots, |native| {
            let overlay = if has_overlay_opts {
                let frozen_layer = match &snapshot {
                    core::elements::ElementSnapshot::Layer(layer) => Some(layer),
                    _ => None,
                };
                Some(values::object_model::build_overlay_options(
                    facet,
                    target,
                    split,
                    split_row,
                    split_column,
                    layer_inputs.as_ref(),
                    1,
                    false,
                    frozen_layer,
                    source_view,
                    x_axis,
                    y_axis,
                    order,
                    before,
                    after,
                    domain,
                    key,
                    clip,
                    name.clone(),
                    |selection| select_panel_target(expected.as_ref(), selection),
                )?)
            } else {
                None
            };
            macro_rules! add_all {
                ([$($kind:ident),+] $val:expr) => {
                    match $val {
                        $(NativePlot::$kind(mut config) => {
                            config.native = if let Some(opts) = overlay {
                                config.native.add_with(snapshot, opts).map_err(crate::native_error)?
                            } else if let Some(n) = name {
                                config.native.add_named(snapshot, n).map_err(crate::native_error)?
                            } else {
                                config.native.add(snapshot).map_err(crate::native_error)?
                            };
                            Ok(NativePlot::$kind(config))
                        }),+
                    }
                };
            }
            all_families!(add_all, native)
        })
    }

    #[pyo3(signature = (other, *, facet=None, target=None, split=None, split_row=None, split_column=None, source_view=None, x_axis=None, y_axis=None, order=None, before=None, after=None, domain=None, key=values::omitted(), clip=None, name=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "DF16 public Plot.overlay targeting and axis keyword bundle"
    )]
    fn overlay_plot(
        slf: &Bound<'_, Self>,
        other: &Bound<'_, Self>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
        split: Option<&Bound<'_, PyAny>>,
        split_row: Option<&Bound<'_, PyAny>>,
        split_column: Option<&Bound<'_, PyAny>>,
        source_view: Option<&Bound<'_, PyAny>>,
        x_axis: Option<&Bound<'_, PyAny>>,
        y_axis: Option<&Bound<'_, PyAny>>,
        order: Option<&str>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        domain: Option<&str>,
        key: Py<PyAny>,
        clip: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<()> {
        let py = slf.py();
        let key = values::object_model::attachment_key(&key.into_bound(py))?;
        let (other_native, other_roots, other_inputs) = {
            let borrowed = other.try_borrow()?;
            let (arc, pins) = borrowed.snapshot(py)?;
            (arc, pins, borrowed.inputs.clone_ref(py))
        };
        let (other_copies, other_cell_domain) = all_families!(call_configs,
            other_native.as_ref(), config => (config.row_copies(), config.has_cell_domain()));
        Self::update_added_layer_callback(slf, other_roots, |native| {
            let overlay = values::object_model::build_overlay_options(
                facet,
                target,
                split,
                split_row,
                split_column,
                Some(&other_inputs),
                other_copies,
                other_cell_domain,
                None,
                source_view,
                x_axis,
                y_axis,
                order,
                before,
                after,
                domain,
                key,
                clip,
                name,
                |selection| select_panel_target(&native, selection),
            )?;
            // A target iterator or split selector may reenter either owner.
            let current = native_snapshot(other.try_borrow()?.native.as_ref())?;
            if !Arc::ptr_eq(&current, &other_native) {
                return Err(PyRuntimeError::new_err(
                    "source plot changed during overlay preparation; the stale layer was not committed",
                ));
            }
            all_families!(try_map_all, native, host =>
                attach_overlay(host, other_native.as_ref(), overlay))
        })
    }

    #[pyo3(signature = (
        axis,
        *,
        facet=None,
        target=None,
        window=None,
        scale=None,
        reversed=None,
        major=None,
        ticks=None,
        minor=None,
        minor_ticks=None,
        breaks=None,
        format=None,
        clear_format=false,
        minor_format=None,
        clear_minor_format=false,
        title=None,
        visible=None,
        unit=None, target_unit=None, equivalency=None,
        clear_units=(false, false),
        result_unit=None,
        clear_result_unit=false,
    ))]
    #[expect(
        clippy::too_many_arguments,
        reason = "DF16 public Plot.axis_in local axis override keywords"
    )]
    fn axis_in(
        slf: &Bound<'_, Self>,
        axis: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
        window: Option<&Bound<'_, PyAny>>,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<bool>,
        major: Option<&Bound<'_, PyAny>>,
        ticks: Option<&Bound<'_, PyAny>>,
        minor: Option<&Bound<'_, PyAny>>,
        minor_ticks: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        clear_format: bool,
        minor_format: Option<&Bound<'_, PyAny>>,
        clear_minor_format: bool,
        title: Option<&Bound<'_, PyAny>>,
        visible: Option<bool>,
        unit: Option<&Bound<'_, PyAny>>,
        target_unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&crate::values::units::PyEquivalency>,
        clear_units: (bool, bool),
        result_unit: Option<&Bound<'_, PyAny>>,
        clear_result_unit: bool,
    ) -> PyResult<()> {
        // Target iteration and numeric conversions may edit this same plot.
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let axis_ref = values::object_model::extract_overlay_axis_ref(axis)?;
        let bare_side = axis
            .extract::<&str>()
            .ok()
            .and_then(|s| core::coordinates::AxisSide::parse(s).ok());
        if let Some(side) = bare_side {
            let count = all_families!(call_configs, expected.as_ref(), config =>
                config.native.secondary_axes().iter().filter(|s| s.1.side() == side).count());
            if count > 1 {
                return Err(PyValueError::new_err(format!(
                    "ambiguous bare axis side {side:?} in axis_in: {count} secondary axes exist; specify AxisRef.secondary({:?}, index)",
                    side.as_str()
                )));
            }
        }
        let view_target = values::object_model::extract_view_target_with_selection(
            facet,
            target,
            |selection| {
                all_families!(call_configs, expected.as_ref(), config =>
                    config.native.select_panels(selection).map_err(crate::native_error))
            },
        )?
        .unwrap_or_else(core::elements::ViewTarget::each);
        let (edit, roots) = values::object_model::extract_axis_options(
            window,
            scale,
            reversed,
            major,
            ticks,
            minor,
            minor_ticks,
            breaks,
            format,
            clear_format,
            minor_format,
            clear_minor_format,
            title,
            visible,
            unit, target_unit, equivalency, clear_units,
            result_unit,
            clear_result_unit,
        )?;
        let changes = roots.changes(
            &edit, scale.is_some(), major.or(ticks), clear_format, clear_minor_format,
        );
        let incoming: PyResult<_> = all_families!(try_map_all, expected.as_ref().clone(),
            plot => plot.axis_in(view_target.clone(), axis_ref.clone(), edit));
        Self::update_axis_in(slf, &expected, incoming?, &axis_ref, &view_target, &changes)
    }

    fn set_point_shape(slf: &Bound<'_, Self>, shape: &Bound<'_, PyAny>) -> PyResult<()> {
        let native_shape = if shape.is_none() {
            None
        } else {
            Some(values::elements::extract_point_shape(shape)?)
        };
        Self::update(slf, |native| {
            map_capability!(All, native, plot => match native_shape {
                Some(s) => plot.point_shape(s),
                None => plot.clear_point_shape(),
            })
        })
    }

    fn set_point_outline_stroke(slf: &Bound<'_, Self>, stroke: &Bound<'_, PyAny>) -> PyResult<()> {
        let ov = values::elements::extract_stroke_override(stroke)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.point_outline_stroke(ov))
        })
    }

    fn set_primary_path_effects(slf: &Bound<'_, Self>, effects: &Bound<'_, PyAny>) -> PyResult<()> {
        if effects.is_instance_of::<pyo3::types::PyString>()
            || effects.is_instance_of::<pyo3::types::PyBytes>()
        {
            return Err(PyTypeError::new_err(
                "primary_path_effects must be a sequence of PathEffect, not str or bytes",
            ));
        }
        let mut list = Vec::new();
        for item in effects.try_iter()? {
            let eff = item?.extract::<PyRef<'_, values::elements::PyPathEffect>>()?;
            list.push(eff.native.clone());
        }
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.primary_path_effects(list))
        })
    }

    #[pyo3(signature = (format, *, target, variable=None, owner=None))]
    fn numeric_format(
        slf: &Bound<'_, Self>,
        format: Option<&Bound<'_, PyAny>>,
        target: &str,
        variable: Option<&Bound<'_, PyAny>>,
        owner: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let (format, roots) = values::numeric::extract_optional_numeric_format(slf.py(), format)?;
        Self::update_callback(slf, move |native| {
            let (target, slot) = numeric_target(target, variable, owner)?;
            let edited = all_families!(map_configs, native.clone(), config => {
                let mut config = config;
                config.native = config.native.numeric_format(format.as_ref(), target)
                    .map_err(crate::native_error)?;
                config
            });
            Ok((slot, roots, edited))
        })
    }

    #[pyo3(signature = (*, target, variable=None, owner=None))]
    fn get_numeric_format(
        slf: &Bound<'_, Self>,
        py: Python<'_>,
        target: &str,
        variable: Option<&Bound<'_, PyAny>>,
        owner: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Option<PyNumericFormat>> {
        let (native, roots) = {
            let owner = slf.try_borrow()?;
            let native = native_snapshot(owner.native.as_ref())?;
            let mut roots = PlotRoots::default();
            owner.roots.clone_into(py, &mut roots)?;
            (native, roots)
        };
        let (target, slot) = numeric_target(target, variable, owner)?;
        let format = native.numeric_format(&target).map_err(crate::native_error)?;
        format.map(|format| {
            Ok(PyNumericFormat::from_parts(
                format.clone(),
                callbacks::clone_roots(py, roots.for_slot(&slot))?,
            ))
        }).transpose()
    }

    #[allow(clippy::too_many_arguments, reason = "complete independent bar point layer fields and routing")]
    fn bar_point_layer(
        slf: &Bound<'_, Self>,
        data: &Bound<'_, PyAny>,
        category: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
        color: &Bound<'_, PyAny>,
        radius: &Bound<'_, PyAny>,
        series: &Bound<'_, PyAny>,
        facet: &Bound<'_, PyAny>,
        target: &Bound<'_, PyAny>,
        split: &Bound<'_, PyAny>,
        split_row: &Bound<'_, PyAny>,
        split_column: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let args = BarPointLayerArgs {
                data: (!data.is_none()).then_some(data), category, value, series, color, radius,
                facet, target, split, split_row, split_column,
            };
            match native {
                NativePlot::Bar(config) => input::bar_point_layer(slf.py(), config, roots, args)
                    .map(|prepared| PreparedPlot::new(prepared, NativePlot::Bar)),
                NativePlot::HorizontalBar(config) =>
                    input::horizontal_bar_point_layer(slf.py(), config, roots, args)
                        .map(|prepared| PreparedPlot::new(prepared, NativePlot::HorizontalBar)),
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support that input operation",
                )),
            }
        })
    }

    fn point_alpha_encoding(slf: &Bound<'_, Self>, encoding: PyRef<'_, PyAlphaEncoding>) -> PyResult<()> {
        let declared = encoding.native.clone();
        drop(encoding);
        Self::update(slf, |native| {
            map_capability!(PointAlpha, native, plot =>
                plot.point_alpha(declared).expect("validated native alpha encoding"))
        })
    }

    fn get_point_alpha(&self) -> PyResult<PyAlphaEncoding> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            PyAlphaEncoding { native: config.native.get_point_alpha().clone() }))
    }

    fn line_alpha_encoding(slf: &Bound<'_, Self>, encoding: PyRef<'_, PyAlphaEncoding>) -> PyResult<()> {
        let declared = encoding.native.clone();
        drop(encoding);
        Self::update(slf, |native| {
            map_capability!(LineAlpha, native, plot =>
                plot.line_alpha(declared).expect("validated native alpha encoding"))
        })
    }

    fn get_line_alpha(&self) -> PyResult<PyAlphaEncoding> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            PyAlphaEncoding { native: config.native.get_line_alpha().clone() }))
    }

    fn fill_alpha_encoding(slf: &Bound<'_, Self>, encoding: PyRef<'_, PyAlphaEncoding>) -> PyResult<()> {
        let declared = encoding.native.clone();
        drop(encoding);
        Self::update(slf, |native| {
            map_capability!(FillAlpha, native, plot =>
                plot.fill_alpha(declared).expect("validated native alpha encoding"))
        })
    }

    fn get_fill_alpha(&self) -> PyResult<PyAlphaEncoding> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            PyAlphaEncoding { native: config.native.get_fill_alpha().clone() }))
    }

    #[pyo3(signature=(*, slot=None, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(clippy::too_many_arguments, reason = "complete ElementQuery keyword filters")]
    fn elements<'py>(
        &self,
        py: Python<'py>,
        slot: Option<&Bound<'_, PyAny>>,
        panel: Option<&values::data::access::PyPanelPath>,
        parent: Option<&values::data::access::PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        use values::{data::access::PyElementRef, object_model::extended_query};
        let query = extended_query(slot, panel, parent, name, role, axis, side)?;
        let native = native_snapshot(self.native.as_ref())?;
        let references = all_families!(call_configs, native.as_ref(), config => config.native.elements(query)).map_err(crate::native_error)?;
        PyTuple::new(py, references.into_iter().map(|native| PyElementRef { native }))
    }

    #[pyo3(signature=(target=None, /, *, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(clippy::too_many_arguments, reason = "complete ElementQuery keyword filters")]
    fn element_ref(
        &self,
        target: Option<&Bound<'_, PyAny>>,
        panel: Option<&values::data::access::PyPanelPath>,
        parent: Option<&values::data::access::PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<values::data::access::PyElementRef> {
        use values::{data::access::PyElementRef, object_model::extended_query};
        let query = extended_query(target, panel, parent, name, role, axis, side)?;
        let native = native_snapshot(self.native.as_ref())?;
        Ok(PyElementRef { native: all_families!(call_configs, native.as_ref(), config => config.native.element_ref(query)).map_err(crate::native_error)? })
    }

    fn element_info(&self, reference: &values::data::access::PyElementRef) -> PyResult<values::object_model::PyElementInfo> {
        let native = native_snapshot(self.native.as_ref())?;
        let info = all_families!(call_configs, native.as_ref(), config => config.native.element_info(&reference.native)).map_err(crate::native_error)?;
        Ok(values::object_model::PyElementInfo { native: info })
    }

    fn element_properties(
        &self,
        py: Python<'_>,
        reference: &values::data::access::PyElementRef,
    ) -> PyResult<values::object_model::PyElementProperties> {
        let native = native_snapshot(self.native.as_ref())?;
        let props = all_families!(call_configs, native.as_ref(), config => config.native.element_properties(&reference.native)).map_err(crate::native_error)?;
        let kept = callbacks::ElementCallbacks::properties(py, &props, || {
            let component = native.component_order(&reference.native)?;
            let declaration = reference.native.declaration();
            Ok(self.roots.roots_at(declaration.panel())?.into_iter()
                .flat_map(move |scope| scope.declaration_groups(&reference.native, component)).flatten())
        })?;
        Ok(values::object_model::PyElementProperties::from_parts(
            props, kept,
        ))
    }

    fn read_element(&self, py: Python<'_>, reference: &values::data::access::PyElementRef) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        native.read_declaration(py, &reference.native, |component| {
            let declaration = reference.native.declaration();
            Ok(self.roots.roots_at(declaration.panel())?.into_iter()
                .flat_map(move |scope| scope.declaration_groups(&reference.native, component)).flatten())
        })
    }

    fn edit_elements_dict(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        edits: &Bound<'_, pyo3::types::PyDict>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let refs = values::object_model::extract_target_refs(targets)?;
        let (edit_list, pc_roots) = values::object_model::extract_edits_dict(edits)?;
        let fields = components::Edit::fields(&edit_list, &pc_roots);
        let mut pc_targets: Vec<(core::layout::PanelPath, CallbackSlot)> = Vec::new();
        if matches!(fields, Some(components::Edit::Fields { color: Some(_) })) {
            pc_targets
                .try_reserve(refs.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for reference in &refs {
                if reference.selection().is_some() || reference.is_occurrence_restricted() {
                    continue;
                }
                let panel = reference.declaration().panel().clone();
                let slot = match reference.layer_slot() {
                    Some(core::elements::LayerSlot::Primary) => CallbackSlot::PointColor,
                    Some(core::elements::LayerSlot::Added(slot_id)) => {
                        CallbackSlot::LayerPointColor(slot_id)
                    }
                    None => continue,
                    Some(_) => CallbackSlot::AppendExtra,
                };
                pc_targets.push((panel, slot));
            }
        }
        macro_rules! edit_all {
            ([$($kind:ident),+] $val:expr) => {
                match $val {
                    $(NativePlot::$kind(mut config) => {
                        config.native = config.native.edit_elements(refs.iter().cloned(), edit_list).map_err(crate::native_error)?;
                        Ok::<NativePlot, PyErr>(NativePlot::$kind(config))
                    }),+
                }
            };
        }
        let mut payloads = Vec::new();
        payloads
            .try_reserve(pc_targets.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for _ in 0..pc_targets.len() {
            payloads.push(if pc_roots.is_empty() {
                Vec::new()
            } else {
                crate::callbacks::clone_roots(slf.py(), &pc_roots)?
            });
        }
        let incoming = Arc::new(all_families!(edit_all, expected.as_ref().clone())?);
        let mut components = match fields {
            Some(edit) => Self::component_changes(slf, &expected, &incoming, &refs, edit)?,
            None => components::Changes::default(),
        };
        let mut retired_components = Vec::new();
        let mut incoming_roots = Some(payloads);
        let mut retired_native = None;
        let mut retired_roots: Vec<CallbackRoots> = Vec::new();
        retired_roots
            .try_reserve(pc_targets.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            owner.check_structure_version(&expected)?;
            if pc_targets.iter().any(|(panel, _)| !panel.is_root()) {
                owner.roots.prepare_lookup()?;
            }
            if let Some(payloads) = incoming_roots.as_ref() {
                for ((panel, slot), payload) in pc_targets.iter().zip(payloads.iter()) {
                    if payload.is_empty() {
                        continue;
                    }
                    owner
                        .roots
                        .roots_at_mut_or_insert(panel)?
                        .prepare_slot(slot, payload)?;
                }
            }
            retired_components = components.apply(slf.py(), &mut owner.roots)?;
            retired_native = owner.native.replace(incoming);
            let payloads = incoming_roots
                .take()
                .expect("prepared element roots are committed once");
            for ((panel, slot), payload) in pc_targets.into_iter().zip(payloads) {
                let old = if let Some(scope) = owner.roots.roots_at_mut(&panel)? {
                    scope.replace(slot, payload)
                } else {
                    debug_assert!(payload.is_empty());
                    Vec::new()
                };
                if !old.is_empty() {
                    retired_roots.push(old);
                }
            }
            owner.roots.prune_empty_insets();
            Ok(())
        })();
        drop((retired_native, retired_roots, retired_components, incoming_roots));
        result
    }

    fn replace_element(
        slf: &Bound<'_, Self>,
        reference: &values::data::access::PyElementRef,
        replacement: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let target = reference.native.clone();
        let target_panel = target.declaration().panel().clone();
        let is_root = target.role() == core::elements::ElementRole::Layer;
        let slot_kind = target.layer_slot();
        let (snap, roots) = values::object_model::extract_replacement_snapshot(py, replacement)?;
        macro_rules! replace_all {
            ([$($kind:ident),+] $val:expr) => {
                match $val {
                    $(NativePlot::$kind(mut config) => {
                        config.native = config.native.replace_element(&target, snap).map_err(crate::native_error)?;
                        Ok::<NativePlot, PyErr>(NativePlot::$kind(config))
                    }),+
                }
            };
        }
        let incoming = Arc::new(all_families!(replace_all, expected.as_ref().clone())?);
        if slot_kind.is_none() {
            let changes = Self::component_changes(slf, &expected, &incoming, std::slice::from_ref(&target), components::Edit::Replace(&roots))?;
            return Self::commit_structure(slf, &expected, incoming, changes, &[]);
        }
        let roots = if let (Some(core::elements::LayerSlot::Added(id)), false) = (slot_kind, is_root) {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            let previous = owner.roots.roots_at(&target_panel)?
                .and_then(|s| s.layer_extra.get(&id)).map_or(&[][..], Vec::as_slice);
            incoming.added_layer_pins(py, &target_panel, id, previous, &roots)?
        } else {
            roots
        };
        let target_slot = match slot_kind {
            Some(core::elements::LayerSlot::Added(id)) => CallbackSlot::ReplaceLayerExtra(id),
            Some(core::elements::LayerSlot::Primary) => CallbackSlot::PointColor,
            _ => CallbackSlot::AppendExtra,
        };
        let clear_layer_pc = match (slot_kind, is_root) {
            (Some(core::elements::LayerSlot::Added(slot_id)), true) => Some(slot_id),
            _ => None,
        };
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during configuration preparation; the stale edit was not committed",
                ));
            }
            if !target_panel.is_root() {
                owner.roots.prepare_lookup()?;
            }
            if incoming_roots
                .as_ref()
                .is_some_and(|roots| !roots.is_empty())
            {
                owner
                    .roots
                    .roots_at_mut_or_insert(&target_panel)?
                    .prepare_slot(
                        &target_slot,
                        incoming_roots.as_ref().expect("prepared callback roots"),
                    )?;
            } else if let Some(scope) = owner.roots.roots_at_mut(&target_panel)? {
                scope.prepare_slot(
                    &target_slot,
                    incoming_roots.as_ref().expect("prepared callback roots"),
                )?;
            }
            let old_native = owner.native.replace(incoming);
            let payload = incoming_roots
                .take()
                .expect("prepared callback roots are committed once");
            let (old_roots, old_pc) = if let Some(scope) =
                owner.roots.roots_at_mut(&target_panel)?
            {
                let old_roots = scope.replace(target_slot, payload);
                let old_pc = clear_layer_pc
                    .map(|id| scope.replace(CallbackSlot::LayerPointColor(id), Vec::new()))
                    .unwrap_or_default();
                (old_roots, old_pc)
            } else {
                debug_assert!(payload.is_empty());
                (Vec::new(), Vec::new())
            };
            owner.roots.prune_empty_insets();
            retired = Some((old_native, old_roots, old_pc));
            Ok(())
        })();
        drop((retired, incoming_roots));
        result
    }

    #[pyo3(signature=(targets, *, before=None, after=None, to=None))]
    fn move_elements(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        to: Option<&str>,
    ) -> PyResult<()> {
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let refs = values::object_model::extract_target_refs(targets)?;
        let order = values::object_model::extract_layer_order(before, after, to)?;
        slf.try_borrow()?.check_structure_version(&expected)?;
        let first = refs.first().cloned();
        let incoming = Arc::new(all_families!(map_configs, expected.as_ref().clone(), config => {
            let mut config = config;
            config.native = config.native.move_elements(refs, order).map_err(crate::native_error)?;
            config
        }));
        let changes = components::Changes::movement(expected.as_ref(), incoming.as_ref(), first.as_ref())?;
        Self::commit_structure(slf, &expected, incoming, changes, &[])
    }

    fn remove_elements(slf: &Bound<'_, Self>, targets: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let refs = values::object_model::extract_target_refs(targets)?;
        slf.try_borrow()?.check_structure_version(&expected)?;
        let incoming = Arc::new(all_families!(map_configs, expected.as_ref().clone(), config => {
            let mut config = config;
            config.native = config.native.remove_elements(refs.iter().cloned()).map_err(crate::native_error)?;
            config
        }));
        let changes = Self::component_changes(slf, &expected, &incoming, &refs, components::Edit::Remove)?;
        Self::commit_structure(slf, &expected, incoming, changes, &refs)
    }

    #[pyo3(signature=(*, cancel=None))]
    fn render_for_picking(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::object_model::PyPickFrame> {
        let py = slf.py();
        let frame_roots = slf.try_borrow()?.projection_pins(py)?;
        let frame = Self::with_snapshot(slf, operation::options(cancel), move |native, options| {
            all_families!(call_configs, native, config => config.native.render_for_picking_with_operation(options))
        })?;
        let frame_roots =
            callbacks::retain_frozen_projection_roots(py, frame_roots, frame.output())?;
        Ok(values::object_model::PyPickFrame::with_roots(frame, frame_roots))
    }

    #[pyo3(signature=(*, target=None, panel=None, role=None))]
    fn data_roles<'py>(&self, py: Python<'py>, target: Option<&values::data::access::PyElementRef>, panel: Option<&values::data::access::PyPanelPath>, role: Option<&Bound<'_, PyAny>>) -> PyResult<Bound<'py, PyTuple>> {
        if target.is_some() && panel.is_some() {
            return Err(PyTypeError::new_err("target and panel are mutually exclusive"));
        }
        let native = native_snapshot(self.native.as_ref())?;
        let roles = all_families!(call_configs, native.as_ref(), config => match (&target,&panel) {
            (Some(target), None) => config.native.data_roles_at(&target.native),
            (None, Some(panel)) => config.native.data_roles_in(&panel.native),
            _ => config.native.data_roles(),
        }).map_err(crate::native_error)?;
        values::data::access::roles_tuple(py, roles, role)
    }

    fn data(&self, value: &Bound<'_, PyAny>) -> PyResult<values::data::access::PyDataValue> {
        let selector = values::data::access::selector(value)?;
        let native = native_snapshot(self.native.as_ref())?;
        all_families!(call_configs, native.as_ref(), config => config.native.data(selector))
            .map(|native| values::data::access::PyDataValue { native })
            .map_err(crate::native_error)
    }
    fn get_significance<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py,PyTuple>>> {
        let native = native_snapshot(self.native.as_ref())?;
        all_families!(call_configs,native.as_ref(),config => config.native.get_significance().map(|annotations| {
            PyTuple::new(py,annotations.iter().cloned().map(|native| values::significance::PySignificanceAnnotation {native}))
        }).transpose())
    }

    fn get_significance_layout(&self) -> PyResult<Option<values::significance::PySignificanceLayout>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_significance_layout().map(|native| values::significance::PySignificanceLayout { native })))
    }

    fn confusion_result(&self)->PyResult<values::results::PyConfusionResult>{
        let native=native_snapshot(self.native.as_ref())?;
        let NativePlot::ConfusionMatrix(config)=native.as_ref() else{return Err(PyTypeError::new_err("expected a ConfusionMatrix"))};
        Ok(values::results::PyConfusionResult{native:config.native.confusion_result().clone()})
    }

    fn confusion_normalize(slf:&Bound<'_,Self>,value:&Bound<'_,PyAny>)->PyResult<()>{
        let by=input::confusion::normalization(value)?;
        Self::update(slf,|native|try_map_kinds!(native,[ConfusionMatrix],plot=>plot.normalize(by)))
    }
    fn confusion_annotation(slf:&Bound<'_,Self>,value:&Bound<'_,PyAny>)->PyResult<()>{
        let mode=input::confusion::annotation(value)?;
        Self::update(slf,|native|try_map_kinds!(native,[ConfusionMatrix],plot=>plot.annotation(mode)))
    }
    fn highlight_diagonal(slf:&Bound<'_,Self>,enabled:bool)->PyResult<()>{
        Self::update(slf,|native|map_capability!(ConfusionMatrix,native,plot=>plot.highlight_diagonal(enabled)))
    }

    fn get_display_mask_table(&self)->PyResult<Option<input::PyCellValues>>{
        let native=native_snapshot(self.native.as_ref())?;
        if let NativePlot::ConfusionMatrix(config)=native.as_ref(){
            return Ok(config.native.get_display_mask_table().cloned().map(|native|input::PyCellValues{native}));
        }
        let NativePlot::Heatmap(config)=native.as_ref() else {
            return Err(PyTypeError::new_err("display_mask requires a Heatmap"));
        };
        Ok(config.native.get_display_mask_table().cloned().map(|native| input::PyCellValues{native}))
    }

    fn get_annotation_values_table(&self)->PyResult<Option<input::PyCellValues>>{
        let native=native_snapshot(self.native.as_ref())?;
        let NativePlot::Heatmap(config)=native.as_ref() else {
            return Err(PyTypeError::new_err("annotation_values requires a Heatmap"));
        };
        Ok(config.native.get_annotation_values_table().cloned().map(|native| input::PyCellValues{native}))
    }

    fn get_display_mask(&self)->PyResult<Option<values::data::PyBooleanValues>>{
        let native=native_snapshot(self.native.as_ref())?;
        if let NativePlot::ConfusionMatrix(config)=native.as_ref(){
            return Ok(config.native.get_display_mask().cloned().map(|native|values::data::PyBooleanValues{native}));
        }
        let NativePlot::Heatmap(config)=native.as_ref() else {
            return Err(PyTypeError::new_err("display_mask requires a Heatmap"));
        };
        Ok(config.native.get_display_mask().cloned().map(|native|values::data::PyBooleanValues{native}))
    }

    fn get_annotation_values(&self,py:Python<'_>)->PyResult<Option<Py<PyAny>>>{
        let native=native_snapshot(self.native.as_ref())?;
        let NativePlot::Heatmap(config)=native.as_ref() else {
            return Err(PyTypeError::new_err("annotation_values requires a Heatmap"));
        };
        match config.native.get_annotation_values().cloned(){
            None=>Ok(None),
            Some(core::AnnotationValues::Numeric(native))=>Ok(Some(Py::new(py,values::data::PyNumericValues{native})?.into_any())),
            Some(core::AnnotationValues::Text(native))=>Ok(Some(Py::new(py,values::data::PyTextValues{native})?.into_any())),
            _ => Err(PyTypeError::new_err("unsupported heatmap annotation source")),
        }
    }

    fn get_markers_at(&self,py:Python<'_>)->PyResult<Option<Py<PyAny>>>{
        use core::elements::MarkerSelection;
        let native=native_snapshot(self.native.as_ref())?;
        let rule=match native.as_ref(){
            NativePlot::Line(c)=>c.native.get_markers_at(),
            NativePlot::LinePath(c)=>c.native.get_markers_at(),
            NativePlot::Step(c)=>c.native.get_markers_at(),
            NativePlot::Interaction(c)=>c.native.get_markers_at(),
            NativePlot::SummaryLine(c)=>c.native.get_markers_at(),
            _=>return Err(PyTypeError::new_err("plot has no primary marker rule")),
        };
        match rule{
            Some(MarkerSelection::Distance(px))=>Ok(Some((*px).into_pyobject(py)?.into_any().unbind())),
            Some(MarkerSelection::Slots(selection))=>Ok(Some(Py::new(py,values::intervals::PyIntervalSelection{native:selection.clone()})?.into_any())),
            None=>Ok(None),
        }
    }

    fn line_segments(&self)->PyResult<Vec<(usize,usize)>>{
        let native=native_snapshot(self.native.as_ref())?;
        let pairs=match native.as_ref(){
            NativePlot::Line(c)=>c.native.line_segments(),
            NativePlot::LinePath(c)=>c.native.line_segments(),
            _=>return Err(PyTypeError::new_err("plot has no path stroke")),
        }.map_err(crate::native_error)?;
        Ok(pairs.into_iter().map(|[a,b]|(a,b)).collect())
    }

    fn get_interval_selection(&self) -> PyResult<Option<values::intervals::PyIntervalSelection>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_interval_selection().cloned().map(|native| values::intervals::PyIntervalSelection { native })))
    }

    fn get_interval_selection_on(
        &self,
        axis: &Bound<'_, PyAny>,
    ) -> PyResult<Option<values::intervals::PyIntervalSelection>> {
        let axis = crate::values::error_arms::extract_axis_xy(axis)?;
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "per-axis interval_selection requires an Errorbar",
            ));
        };
        Ok(config
            .native
            .get_interval_selection_on(axis)
            .map_err(crate::native_error)?
            .cloned()
            .map(|native| values::intervals::PyIntervalSelection { native }))
    }

    fn get_estimate_status(&self) -> PyResult<Option<values::data::PyEstimateStatusBinding>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_estimate_status().cloned().map(|native| values::data::PyEstimateStatusBinding { native })))
    }

    fn with_estimate_status(
        slf: &Bound<'_, Self>,
        binding: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let binding = binding
            .extract::<PyRef<'_, values::data::PyEstimateStatusBinding>>()?
            .native
            .clone();
        Self::update(slf, move |native| {
            map_kinds!(native, [PointInterval, Coefficient, Forest], plot =>
                plot.with_estimate_status(binding.clone()))
        })
    }

    fn get_histogram_geometry(&self) -> PyResult<Option<PyHistogramGeometry>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("histogram geometry requires a Histogram"));
        };
        Ok(config.native.get_geometry().cloned().map(|native| PyHistogramGeometry { native }))
    }

    fn get_kernel(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = kde_kinds!(read_kde, native.as_ref(), plot => plot.get_kernel());
        values::kernel_config(
            py,
            value,
            self.roots.for_slot(&CallbackSlot::Kernel),
        )
    }

    fn get_bandwidth(&self, py: Python<'_>) -> PyResult<values::PyBandwidth> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = kde_kinds!(read_kde, native.as_ref(), plot => plot.get_bandwidth());
        values::PyBandwidth::from_native(py, value, self.roots.for_slot(&CallbackSlot::Bandwidth))
    }

    fn get_distribution_weights(&self) -> PyResult<Option<values::data::PyNumericValues>> {
        let native = native_snapshot(self.native.as_ref())?;
        let weights = match native.as_ref() {
            NativePlot::Density(config) => config.native.get_weights(),
            NativePlot::Histogram(config) => config.native.get_weights(),
            NativePlot::Ecdf(config) => config.native.get_weights(),
            _ => return Err(PyTypeError::new_err("weights require a sample distribution")),
        };
        Ok(weights.cloned().map(|native| values::data::PyNumericValues {native}))
    }

    fn get_density_grid(&self) -> PyResult<Option<values::data::access::PyEvaluationGrid>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Density(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("evaluation grid requires a Density"));
        };
        Ok(config.native.get_grid().cloned().map(|native| {
            values::data::access::PyEvaluationGrid { native }
        }))
    }

    fn density_grid(slf: &Bound<'_, Self>, grid: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Density(mut config) = native else {
                return Err(PyTypeError::new_err("evaluation grid requires a Density"));
            };
            config.native = if grid.is_none() {
                config.native.clear_grid()
            } else {
                let points=values::distribution::grid(grid)?;
                config.native.grid(points).map_err(crate::native_error)?
            };
            Ok(NativePlot::Density(config))
        })
    }

    fn get_distribution_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let scope = match native.as_ref() {
            NativePlot::Density(config) => config.native.get_grid_scope(),
            NativePlot::Histogram(config) => config.native.get_bin_scope(),
            NativePlot::Dotplot(config) => config.native.get_bin_scope(),
            _ => return Err(PyTypeError::new_err("scope requires a sample distribution")),
        };
        values::distribution::get_scope(py,scope)
    }

    fn get_distribution_normalization(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let policy = match native.as_ref() {
            NativePlot::Density(config) => config.native.get_normalization(),
            NativePlot::Histogram(config) => config.native.get_normalization(),
            NativePlot::Ecdf(config) => config.native.get_normalization(),
            _ => return Err(PyTypeError::new_err("normalization requires a sample distribution")),
        };
        values::distribution::get_normalization(py,policy)
    }

    #[pyo3(signature = (scope, by))]
    fn distribution_scope(slf: &Bound<'_, Self>, scope: Option<&str>, by: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        Self::update(slf, |native| {
            let policy=values::distribution::scope(scope,by)?;
            match native {
                NativePlot::Density(mut config) => {
                    if config.native.is_supplied_density() {
                        return Err(crate::native_error(core::Error::Data(
                            "density_curve: supplied density curves do not accept sample option 'grid_scope'".into(),
                        )));
                    }
                    config.native = config.native.grid_scope(policy);
                    Ok(NativePlot::Density(config))
                }
                NativePlot::Histogram(mut config) => {
                    config.native = config.native.bin_scope(policy);
                    Ok(NativePlot::Histogram(config))
                }
                NativePlot::Dotplot(mut config) => {
                    if config.native.get_quantiles().is_some() {
                        return Err(crate::data_error(
                            "dotplot: bin_scope is mutually exclusive with quantiles(k)",
                        ));
                    }
                    config.native = config.native.bin_scope(policy);
                    Ok(NativePlot::Dotplot(config))
                }
                _ => Err(PyTypeError::new_err("scope requires a sample distribution")),
            }
        })
    }

    #[pyo3(signature = (scope, by))]
    fn distribution_normalization(slf: &Bound<'_, Self>, scope: Option<&str>, by: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        Self::update(slf, |native| {
            let policy=values::distribution::normalization(scope,by)?;
            match native {
                NativePlot::Density(mut config) => {
                    if config.native.is_supplied_density() {
                        return Err(crate::native_error(core::Error::Data(
                            "density_curve: supplied density curves do not accept sample option 'normalization'".into(),
                        )));
                    }
                    config.native = config.native.normalization(policy);
                    Ok(NativePlot::Density(config))
                }
                NativePlot::Histogram(mut config) => {
                    config.native = config.native.normalization(policy);
                    Ok(NativePlot::Histogram(config))
                }
                NativePlot::Ecdf(mut config) => {
                    config.native = config.native.normalization(policy);
                    Ok(NativePlot::Ecdf(config))
                }
                _ => Err(PyTypeError::new_err("normalization requires a sample distribution")),
            }
        })
    }

    fn get_density_support(&self) -> PyResult<Option<(f64, f64)>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Density(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("density support requires a Density"));
        };
        Ok(config.native.get_support())
    }

    fn get_density_boundary(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Density(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("density boundary requires a Density"));
        };
        values::distribution::get_boundary(config.native.get_boundary())
    }

    fn get_density_support_norm(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Density(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("density normalization requires a Density"));
        };
        values::distribution::get_support_norm(config.native.get_support_norm())
    }

    fn get_density_cumulative(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Density(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("cumulative density requires a Density"));
        };
        Ok(config.native.get_cumulative())
    }

    fn get_adjust(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = kde_kinds!(read_kde, native.as_ref(), plot => plot.get_adjust());
        Ok(value)
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, x, y, hue=None, by_row_position=false, numeric_only=false, unset, prepare_points=None))]
    #[expect(clippy::too_many_arguments, reason = "the unpacked point form defers user code until after theme capture")]
    fn scatter(
        data: Option<&Bound<'_, PyAny>>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
        hue: Option<&Bound<'_, PyAny>>,
        by_row_position: bool,
        numeric_only: bool,
        unset: &Bound<'_, PyAny>,
        prepare_points: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(x.py())?;
        let points;
        let (x, y) = if let Some(prepare) = prepare_points {
            points = prepare.call0()?.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            (&points.0, &points.1)
        } else {
            (x, y)
        };
        let prepared = input::scatter(data, x, y, hue, by_row_position, numeric_only, unset)?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Scatter), default_theme))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, category, left, right, left_label, left_color,
        right_label, right_color, group=None))]
    #[allow(clippy::too_many_arguments, reason = "complete endpoints are independent literal labels and RGBA paints")]
    fn dumbbell(
        data: Option<&Bound<'_, PyAny>>,
        category: &Bound<'_, PyAny>,
        left: &Bound<'_, PyAny>,
        right: &Bound<'_, PyAny>,
        left_label: String,
        left_color: &Bound<'_, PyAny>,
        right_label: String,
        right_color: &Bound<'_, PyAny>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(category.py())?;
        let native_left_color = values::color_scales::extract_color_any(left_color)?;
        let native_right_color = values::color_scales::extract_color_any(right_color)?;
        let endpoints = core::plots::DumbbellEndpoints::new(
            left_label, native_left_color, right_label, native_right_color,
        ).map_err(crate::native_error)?;
        let prepared = input::dumbbell(data, input::DumbbellArgs {
            category, left, right, endpoints, group,
        })?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Dumbbell), default_theme))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, time=None, lane=None, event_sets=None, line_offsets=None, line_lengths=None, hue=None, group=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python eventplot constructor exposes flat and ragged-set keyword arguments"
    )]
    fn eventplot(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        time: Option<&Bound<'_, PyAny>>,
        lane: Option<&Bound<'_, PyAny>>,
        event_sets: Option<&Bound<'_, PyAny>>,
        line_offsets: Option<&Bound<'_, PyAny>>,
        line_lengths: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::eventplot(
            data,
            input::EventplotArgs {
                time,
                lane,
                event_sets,
                line_offsets,
                line_lengths,
                hue,
                group,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Eventplot),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, start, end=None, duration=None, lane=None, lane_lower=None, lane_height=None, overlap="overlay", hue=None, group=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python timeline constructor exposes endpoints/durations and categorical/extent placement keywords"
    )]
    fn timeline(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        start: &Bound<'_, PyAny>,
        end: Option<&Bound<'_, PyAny>>,
        duration: Option<&Bound<'_, PyAny>>,
        lane: Option<&Bound<'_, PyAny>>,
        lane_lower: Option<&Bound<'_, PyAny>>,
        lane_height: Option<&Bound<'_, PyAny>>,
        overlap: &str,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let overlap = core::plots::TimelineOverlap::parse(overlap).map_err(|err| {
            pyo3::exceptions::PyValueError::new_err(err.to_string())
        })?;
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::timeline(
            data,
            input::TimelineArgs {
                start,
                end,
                duration,
                lane,
                lane_lower,
                lane_height,
                overlap,
                hue,
                group,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Timeline),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, membership=None, sets=None, set_keys=None, flags=None, intersections=None, intersection_mass=None, count_mode=None, unit=None, weights=None, source_rows=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python upset constructor exposes mutually exclusive membership, indicator, count, and mass inputs plus optional weights/source_rows"
    )]
    fn upset(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        membership: Option<&Bound<'_, PyAny>>,
        sets: Option<&Bound<'_, PyAny>>,
        set_keys: Option<&Bound<'_, PyAny>>,
        flags: Option<&Bound<'_, PyAny>>,
        intersections: Option<&Bound<'_, PyAny>>,
        intersection_mass: Option<&Bound<'_, PyAny>>,
        count_mode: Option<&Bound<'_, PyAny>>,
        unit: Option<&Bound<'_, PyAny>>,
        weights: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::membership_plot(
            data,
            input::MembershipArgs {
                membership,
                sets,
                set_keys,
                flags,
                intersections,
                intersection_mass,
                count_mode,
                unit,
                weights,
                source_rows,
            },
            |membership, weights, rows| {
                let mut plot = core::Plot::upset(membership);
                if let Some(values) = weights {
                    plot = plot.weights(values)?;
                }
                if let Some(rows) = rows {
                    plot = plot.source_rows(rows);
                }
                Ok(plot)
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Upset),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, time, open, high, low, close, style="candle", bar_width=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python ohlc constructor exposes time, four price roles, style, and optional bar_width"
    )]
    fn ohlc(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        time: &Bound<'_, PyAny>,
        open: &Bound<'_, PyAny>,
        high: &Bound<'_, PyAny>,
        low: &Bound<'_, PyAny>,
        close: &Bound<'_, PyAny>,
        style: &str,
        bar_width: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let style = core::plots::OhlcStyle::parse(style).map_err(|err| {
            pyo3::exceptions::PyValueError::new_err(err.to_string())
        })?;
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::ohlc(
            data,
            input::OhlcArgs {
                time,
                open,
                high,
                low,
                close,
                style,
                bar_width,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Ohlc),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, membership=None, sets=None, set_keys=None, flags=None, intersections=None, intersection_mass=None, count_mode=None, unit=None, weights=None, source_rows=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python euler constructor exposes mutually exclusive membership, indicator, count, and mass inputs plus optional weights/source_rows"
    )]
    fn euler(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        membership: Option<&Bound<'_, PyAny>>,
        sets: Option<&Bound<'_, PyAny>>,
        set_keys: Option<&Bound<'_, PyAny>>,
        flags: Option<&Bound<'_, PyAny>>,
        intersections: Option<&Bound<'_, PyAny>>,
        intersection_mass: Option<&Bound<'_, PyAny>>,
        count_mode: Option<&Bound<'_, PyAny>>,
        unit: Option<&Bound<'_, PyAny>>,
        weights: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::membership_plot(
            data,
            input::MembershipArgs {
                membership,
                sets,
                set_keys,
                flags,
                intersections,
                intersection_mass,
                count_mode,
                unit,
                weights,
                source_rows,
            },
            |membership, weights, rows| {
                let mut plot = core::Plot::euler(membership);
                if let Some(values) = weights {
                    plot = plot.weights(values)?;
                }
                if let Some(rows) = rows {
                    plot = plot.source_rows(rows);
                }
                Ok(plot)
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Euler),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, value=None, reference=None, delta=None, delta_value=None,
        delta_kind=None, reduction=None, reference_reduction=None, value_type=None, reference_type=None,
        unit=None, reference_unit=None, target_unit=None))]
    #[expect(clippy::too_many_arguments, reason = "mutually exclusive indicator inputs and units")]
    fn indicator(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        value: Option<&Bound<'_, PyAny>>,
        reference: Option<&Bound<'_, PyAny>>,
        delta: Option<&str>,
        delta_value: Option<&Bound<'_, PyAny>>,
        delta_kind: Option<&str>,
        reduction: Option<&Bound<'_, PyAny>>,
        reference_reduction: Option<&Bound<'_, PyAny>>,
        value_type: Option<&str>,
        reference_type: Option<&str>,
        unit: Option<&Bound<'_, PyAny>>,
        reference_unit: Option<&Bound<'_, PyAny>>,
        target_unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        if reference.is_none() && reference_unit.is_some() {
            return Err(PyTypeError::new_err("reference_unit requires reference"));
        }
        let mut prepared = input::indicator(data, input::IndicatorArgs {
            value, reference, delta, delta_value, delta_kind,
            reduction, reference_reduction, value_type, reference_type,
        })?;
        let mut plot = prepared.config.native;
        if let Some(unit) = unit {
            plot = plot.unit(extract_unit(unit)?).map_err(crate::native_error)?;
        }
        if let Some(unit) = reference_unit {
            plot = plot.reference_unit(extract_unit(unit)?).map_err(crate::native_error)?;
        }
        if let Some(unit) = target_unit {
            plot = plot.target_unit(extract_target(unit)?).map_err(crate::native_error)?;
        }
        prepared.config.native = plot;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Indicator),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, dates, values, week_start="monday", month_borders=true, aggregate=None, timezone=None, locale=None, show_values=false))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python calendar_heatmap constructor exposes dates, values, and calendar layout/aggregation keywords"
    )]
    fn calendar_heatmap(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        dates: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        week_start: &str,
        month_borders: bool,
        aggregate: Option<&str>,
        timezone: Option<&Bound<'_, PyAny>>,
        locale: Option<&str>,
        show_values: bool,
    ) -> PyResult<Self> {
        let week_start = core::plots::WeekStart::parse(week_start)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        let aggregate = aggregate
            .map(core::plots::CalendarAggregate::parse)
            .transpose()
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::calendar_heatmap(
            data,
            input::CalendarHeatmapArgs {
                dates,
                values,
                week_start,
                month_borders,
                aggregate,
                timezone,
                locale,
                show_values,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::CalendarHeatmap),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, stage, value, series=None, encoding="width", connectors=false, show_values=false, percent_labels=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python stage_funnel constructor exposes stage, value, optional series, encoding, connectors, show_values, and percent_labels"
    )]
    fn stage_funnel(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        stage: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        encoding: &str,
        connectors: bool,
        show_values: bool,
        percent_labels: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let encoding = core::plots::StageFunnelEncoding::parse(encoding)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        let percent_labels = parse_stage_funnel_denominators(percent_labels)?;
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::stage_funnel(
            data,
            input::StageFunnelArgs {
                stage,
                value,
                series,
                encoding,
                connectors,
                show_values,
                percent_labels,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::StageFunnel),
            default_theme,
        ))
    }

    fn series(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::StageFunnel(config) => input::stage_funnel_series(config, roots, values)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::StageFunnel)),
            other => prepare_capability!(
                Series,
                other,
                config => input::series(config, roots, values)
            ),
        })
    }

    fn stage_funnel_encoding(slf: &Bound<'_, Self>, encoding: &str) -> PyResult<()> {
        let encoding = core::plots::StageFunnelEncoding::parse(encoding)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        Self::update(slf, |native| {
            map_capability!(StageFunnel, native, plot => plot.encoding(encoding))
        })
    }

    fn get_stage_funnel_encoding(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::StageFunnel(config) => Ok(config.native.get_encoding().as_str()),
            _ => Err(PyTypeError::new_err(
                "encoding requires a StageFunnel plot",
            )),
        }
    }

    fn get_show_values(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::StageFunnel(config) => Ok(config.native.get_show_values()),
            _ => Err(PyTypeError::new_err(
                "get_show_values() requires a StageFunnel plot",
            )),
        }
    }

    fn stage_funnel_percent_labels(
        slf: &Bound<'_, Self>,
        denominators: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let denominators = parse_stage_funnel_denominators(denominators)?;
        Self::update(slf, |native| {
            map_capability!(StageFunnel, native, plot => plot.percent_labels(denominators))
        })
    }

    fn get_stage_funnel_percent_labels(&self) -> PyResult<Vec<&'static str>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::StageFunnel(config) => Ok(config
                .native
                .get_percent_labels()
                .iter()
                .map(|d| d.as_str())
                .collect()),
            _ => Err(PyTypeError::new_err(
                "get_percent_labels() requires a StageFunnel plot",
            )),
        }
    }


    #[staticmethod]
    #[pyo3(signature = (data=None, *, category, count=None, mass=None))]
    fn waffle(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        category: &Bound<'_, PyAny>,
        count: Option<&Bound<'_, PyAny>>,
        mass: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let theme = PyTheme::capture_default(py)?;
        let prepared = input::waffle(data, category, count, mass)?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Waffle), theme))
    }

    #[pyo3(signature = (*, rows=None, columns=None, unit_value=None, rounding=None, order=None, start=None, gap=None))]
    #[allow(clippy::too_many_arguments)]
    fn waffle_options(
        slf: &Bound<'_, Self>,
        rows: Option<usize>,
        columns: Option<usize>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] unit_value: Option<f64>,
        rounding: Option<&str>,
        order: Option<&str>,
        start: Option<&str>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] gap: Option<f64>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Waffle(mut config) = native else {
                return Err(PyTypeError::new_err("expected Waffle"));
            };
            let mut plot = config.native;
            if let Some(v) = rows {
                plot = plot.rows(v).map_err(crate::native_error)?;
            }
            if let Some(v) = columns {
                plot = plot.columns(v).map_err(crate::native_error)?;
            }
            if let Some(v) = unit_value {
                plot = plot.unit_value(v).map_err(crate::native_error)?;
            }
            if let Some(v) = gap {
                plot = plot.gap(v).map_err(crate::native_error)?;
            }
            if let Some(v) = rounding {
                plot = plot.rounding(core::plots::WaffleRounding::from_name(v)
                    .ok_or_else(|| PyValueError::new_err(format!("invalid waffle rounding: {v}")))?);
            }
            if let Some(v) = order {
                plot = plot.order(core::plots::WaffleOrder::from_name(v)
                    .ok_or_else(|| PyValueError::new_err(format!("invalid waffle order: {v}")))?);
            }
            if let Some(v) = start {
                plot = plot.start(core::plots::WaffleStart::from_name(v)
                    .ok_or_else(|| PyValueError::new_err(format!("invalid waffle start: {v}")))?);
            }
            config.native = plot;
            Ok(NativePlot::Waffle(config))
        })
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, value=None, centers=None, edges=None, counts=None, quantile_values=None, quantile_probabilities=None, hue=None, group=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "Python dotplot constructor exposes mutually exclusive sample, supplied-bin, and supplied-quantile modes"
    )]
    fn dotplot(
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
        value: Option<&Bound<'_, PyAny>>,
        centers: Option<&Bound<'_, PyAny>>,
        edges: Option<&Bound<'_, PyAny>>,
        counts: Option<&Bound<'_, PyAny>>,
        quantile_values: Option<&Bound<'_, PyAny>>,
        quantile_probabilities: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = input::dotplot(
            data,
            input::DotplotArgs {
                value,
                centers,
                edges,
                counts,
                quantile_values,
                quantile_probabilities,
                hue,
                group,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Dotplot),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (sets, weights=None))]
    fn histogram_sample_sets<'py>(
        sets: &Bound<'py, PyAny>, weights: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Self> {
        let theme = PyTheme::capture_default(sets.py())?;
        let prepared = input::sample_sets(sets, weights, |parts, weights| {
            let mut input = core::plots::HistogramInput::sample_sets(parts)?;
            if let Some(weights) = weights {
                input = input.sample_weights(weights)?;
            }
            Ok(core::Plot::histogram(input))
        })?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Histogram), theme))
    }

    #[staticmethod]
    fn boxplot_sample_sets(sets: &Bound<'_, PyAny>) -> PyResult<Self> {
        let theme = PyTheme::capture_default(sets.py())?;
        let prepared = input::sample_sets(sets, None, |parts, _| core::Plot::boxplot_sample_sets(parts))?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Boxplot), theme))
    }

    #[staticmethod]
    fn violin_sample_sets(sets: &Bound<'_, PyAny>) -> PyResult<Self> {
        let theme = PyTheme::capture_default(sets.py())?;
        let prepared = input::sample_sets(sets, None, |parts, _| core::Plot::violin_sample_sets(parts))?;
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Violin), theme))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, geometry=None, samples, bin_lower, bin_upper, bin_height, decade_widths, bin_stat,
        kde_x, kde_y, rug_x, rug_baseline, rug_top, kde_data, rug_data,
        value_dimension, height_dimension, value_label, density_label, unset))]
    #[allow(clippy::too_many_arguments, reason = "supplied bins and optional independent component contexts with real Text labels")]
    fn histogram(
        data: Option<&Bound<'_, PyAny>>,
        geometry: Option<&PyHistogramGeometry>,
        samples: &Bound<'_, PyAny>,
        bin_lower: &Bound<'_, PyAny>,
        bin_upper: &Bound<'_, PyAny>,
        bin_height: &Bound<'_, PyAny>,
        decade_widths: &Bound<'_, PyAny>,
        bin_stat: &Bound<'_, PyAny>,
        kde_x: &Bound<'_, PyAny>,
        kde_y: &Bound<'_, PyAny>,
        rug_x: &Bound<'_, PyAny>,
        rug_baseline: &Bound<'_, PyAny>,
        rug_top: &Bound<'_, PyAny>,
        kde_data: Option<&Bound<'_, PyAny>>,
        rug_data: Option<&Bound<'_, PyAny>>,
        value_dimension: Option<&str>,
        height_dimension: Option<&str>,
        value_label: &Bound<'_, PyAny>,
        density_label: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(samples.py())?;
        // Snapshot/validate authored content before D can touch any source.
        let value_label = geometry_label(value_label, unset)?;
        let density_label = geometry_label(density_label, unset)?;
        if !samples.is(unset) && (value_label.is_some() || density_label.is_some()) {
            return Err(PyTypeError::new_err(
                "constructor display labels belong to supplied histogram geometry",
            ));
        }
        let bin_stat = if bin_stat.is(unset) {
            None
        } else {
            Some(policy::histogram_stat(bin_stat.extract::<&str>()?)?)
        };
        let mut prepared = if let Some(geometry) = geometry {
            if data.is_some_and(|data| !data.is_none())
                || kde_data.is_some_and(|data| !data.is_none())
                || rug_data.is_some_and(|data| !data.is_none())
                || [samples, bin_lower, bin_upper, bin_height, decade_widths, kde_x, kde_y, rug_x, rug_baseline, rug_top].iter().any(|value| !value.is(unset))
                || bin_stat.is_some() || value_dimension.is_some() || height_dimension.is_some()
            {
                return Err(PyTypeError::new_err("geometry is exclusive with histogram samples and component inputs"));
            }
            input::Prepared {
                config: input::Config { native: core::Plot::histogram(core::plots::HistogramInput::geometry(geometry.native.clone())), origin: input::Origin::Core },
                roots: input::InputRoots::default(),
            }
        } else {
            input::histogram(data, input::HistogramArgs {
                samples, bin_lower, bin_upper, bin_height, decade_widths, bin_stat, value_dimension, height_dimension,
                kde_data, kde_x, kde_y, rug_data, rug_x, rug_baseline, rug_top, unset,
            })?
        };
        prepared.config = prepared.config.map_native(|plot| {
            let plot = apply_label!(plot, value_label, x_label, clear_x_label_style, clear_x_label_layout);
            apply_label!(plot, density_label, y_label, clear_y_label_style, clear_y_label_layout)
        });
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Histogram), default_theme))
    }

    fn get_raincloud_geometry(&self) -> PyResult<Option<PyRaincloudGeometry>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Raincloud(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("raincloud geometry requires a Raincloud"));
        };
        Ok(config.native.get_geometry().cloned().map(|native| PyRaincloudGeometry { native }))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, geometry=None, category, value, series=None, by_column_name=false,
        numeric_only=false, q1, median, q3, density_category, density_y, normalized_width,
        point_category, point_y, normalized_strip, hue=None, density_hue=None, point_hue=None,
        density_data, point_data, category_label, value_label, hue_label, unset))]
    #[allow(clippy::too_many_arguments, reason = "complete flat sample/geometry forms retain three independent alignment domains")]
    fn raincloud(
        data: Option<&Bound<'_, PyAny>>,
        geometry: Option<&PyRaincloudGeometry>,
        category: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        by_column_name: bool,
        numeric_only: bool,
        q1: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
        q3: &Bound<'_, PyAny>,
        density_category: &Bound<'_, PyAny>,
        density_y: &Bound<'_, PyAny>,
        normalized_width: &Bound<'_, PyAny>,
        point_category: &Bound<'_, PyAny>,
        point_y: &Bound<'_, PyAny>,
        normalized_strip: &Bound<'_, PyAny>,
        hue: Option<&Bound<'_, PyAny>>,
        density_hue: Option<&Bound<'_, PyAny>>,
        point_hue: Option<&Bound<'_, PyAny>>,
        density_data: Option<&Bound<'_, PyAny>>,
        point_data: Option<&Bound<'_, PyAny>>,
        category_label: &Bound<'_, PyAny>,
        value_label: &Bound<'_, PyAny>,
        hue_label: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(category.py())?;
        let category_label = geometry_label(category_label, unset)?;
        let value_label = geometry_label(value_label, unset)?;
        let hue_label = geometry_label(hue_label, unset)?;
        if (!value.is(unset) || by_column_name || numeric_only)
            && (category_label.is_some() || value_label.is_some() || hue_label.is_some())
        {
            return Err(PyTypeError::new_err(
                "constructor display labels belong to complete raincloud geometry",
            ));
        }
        let mut prepared = if let Some(geometry) = geometry {
            if [data, density_data, point_data, series, hue, density_hue, point_hue].iter().any(|value| value.is_some_and(|value| !value.is_none()))
                || [category, value, q1, median, q3, density_category, density_y, normalized_width, point_category, point_y, normalized_strip].iter().any(|value| !value.is(unset))
                || by_column_name || numeric_only
            {
                return Err(PyTypeError::new_err("geometry is exclusive with raincloud samples and component inputs"));
            }
            input::owned_raincloud(category.py(), &geometry.native)?
        } else {
            input::raincloud(data, input::RaincloudArgs {
                category, value, series, by_column_name, numeric_only, q1, median, q3,
                density_data, density_category, density_y, normalized_width,
                point_data, point_category, point_y, normalized_strip,
                hue, density_hue, point_hue, unset,
            })?
        };
        prepared.config = prepared.config.map_native(|plot| {
            let plot = apply_label!(plot, category_label, x_label, clear_x_label_style, clear_x_label_layout);
            let plot = apply_label!(plot, value_label, y_label, clear_y_label_style, clear_y_label_layout);
            // Raincloud's authored guide title is its real native slot, not an
            // alias or a replacement for raw hue dimension metadata.
            apply_label!(plot, hue_label, hue_label, clear_hue_label_style, clear_hue_label_layout)
        });
        Ok(Self::from_prepared(PreparedPlot::new(prepared, NativePlot::Raincloud), default_theme))
    }

    fn copy(slf: &Bound<'_, Self>) -> PyResult<Self> {
        let mut roots = PlotRoots::default();
        let (native, inputs) = {
            let owner = slf.try_borrow()?;
            let native = native_snapshot(owner.native.as_ref())?;
            owner.roots.clone_into(slf.py(), &mut roots)?;
            (native, owner.inputs.clone_ref(slf.py()))
        };
        Ok(Self {
            native: Some(native),
            roots,
            inputs,
        })
    }

    fn theme(slf: &Bound<'_, Self>, theme: Option<PyRef<'_, PyTheme>>) -> PyResult<()> {
        let native_theme = theme.map(|theme| theme.native.clone());
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.theme(native_theme))
        })
    }

    fn get_theme(&self) -> PyResult<Option<PyTheme>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_theme().cloned().map(|native| PyTheme { native })))
    }

    fn default_theme(slf: &Bound<'_, Self>, theme: Option<PyRef<'_, PyTheme>>) -> PyResult<()> {
        let native_theme = theme.map(|theme| theme.native.clone());
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.default_theme(native_theme))
        })
    }

    fn get_default_theme(&self) -> PyResult<Option<PyTheme>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_default_theme().cloned().map(|native| PyTheme { native })))
    }

    fn labels(slf: &Bound<'_, Self>, labels: PyRef<'_, PyLabels>) -> PyResult<()> {
        let labels_native = labels.native.clone();
        drop(labels);
        Self::update(slf, |native| {
            Ok(all_families!(map_configs, native, config => config.labels(labels_native)))
        })
    }

    fn width(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: u32,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.width(width))
        })
    }

    fn height(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: u32,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.height(height))
        })
    }

    fn clear_size(
        slf: &Bound<'_, Self>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.clear_size())
        })
    }

    fn get_size(&self, py: Python<'_>) -> PyResult<Option<Py<pyo3::types::PyDict>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let request = all_families!(call_configs, native.as_ref(), config => config.native.get_size());
        super::policy::size_request(py, request)
    }

    fn max_width(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] maximum: u32,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.max_width(maximum))
        })
    }

    fn size(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: u32,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: u32,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.size(width, height))
        })
    }

    fn size_with_unit(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: f64,
        unit: &str,
    ) -> PyResult<()> {
        let unit = policy::size_unit(unit)?;
        Self::update(slf, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = config.native.size_with_unit(width, height, unit)
                    .map_err(crate::native_error)?;
                config
            }))
        })
    }

    fn marginal_draws(slf: &Bound<'_, Self>, requests: &Bound<'_, PyTuple>) -> PyResult<()> {
        regions::mount(slf, requests)
    }

    fn matrix_draws(slf: &Bound<'_, Self>, requests: &Bound<'_, PyTuple>) -> PyResult<()> {
        matrix::mount(slf, requests)
    }

    fn clear_pair_mark(slf: &Bound<'_, Self>, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<()> {
        matrix::clear(slf, x, y)
    }

    fn get_panel(slf: &Bound<'_, Self>, path: &values::data::access::PyPanelPath) -> PyResult<Py<PyAny>> {
        regions::get(slf, &path.native)
    }

    fn source_rows(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        if regions::mapped(slf)? {
            return regions::rebind(slf, values, regions::Channel::SourceRows);
        }
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(All, native, config => input::source_rows(config, roots, values))
        })
    }

    fn group(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        if regions::mapped(slf)? {
            return regions::rebind(slf, values, regions::Channel::Group);
        }
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(Group, native, config => input::group(config, roots, values))
        })
    }

    fn hue(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        if regions::mapped(slf)? {
            return regions::rebind(slf, values, regions::Channel::Hue);
        }
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(Hue, native, config => input::hue(config, roots, values))
        })
    }

    fn map_facets(
        slf: &Bound<'_, Self>,
        request: &Bound<'_, PyAny>,
    ) -> PyResult<super::PyFacetedOwner> {
        let (native, roots) = Self::input_snapshot(slf)?;
        let projection = all_families!(call_configs, native.as_ref(), config => config.native.facet_projection())
            .map_err(crate::native_error)?;
        super::faceted::from_rows(projection, &roots, request)
    }

    fn facet_empty(slf: &Bound<'_, Self>, mode: &str) -> PyResult<()> {
        let mode = input::facet_empty_mode(mode)?;
        Self::update(slf, |native| {
            try_map_capability!(Facet, native, plot =>
                plot.get_facet().cloned()
                    .ok_or_else(|| core::Error::Data("select a facet layout before setting its empty-panel policy".into()))
                    .map(|spec|plot.facet(spec.empty(mode))))
        })
    }

    fn get_facet_empty(&self) -> PyResult<String> {
        let native = native_snapshot(self.native.as_ref())?;
        let empty = facet_kinds!(read_generation, native.as_ref(), get_facet)
        .ok_or_else(|| {
            PyTypeError::new_err("this exact plot family does not support that operation")
        })?
        .ok_or_else(|| {
            crate::data_error("select a facet layout before reading its empty-panel policy")
        })?
        .get_empty();
        Ok(input::facet_empty_name(empty).to_owned())
    }

    fn facet_scales(slf: &Bound<'_, Self>, scales: &str) -> PyResult<()> {
        let scales = match scales {
            "fixed" => core::layout::FacetScales::Fixed,
            "free_x" => core::layout::FacetScales::FreeX,
            "free_y" => core::layout::FacetScales::FreeY,
            "free" => core::layout::FacetScales::Free,
            _ => return Err(PyValueError::new_err("invalid facet scales")),
        };
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(Facet, native, config =>
                input::facet_scales(config, roots, scales, slf.py()))
        })
    }

    fn facet_space(slf: &Bound<'_, Self>, space: &str) -> PyResult<()> {
        let space = input::facet_space_mode(space)?;
        Self::update(slf, |native| {
            try_map_capability!(Facet, native, plot => input::facet_space(plot, space))
        })
    }

    fn get_facet_space(&self) -> PyResult<String> {
        let native = native_snapshot(self.native.as_ref())?;
        let space = facet_kinds!(read_generation, native.as_ref(), get_facet)
        .ok_or_else(|| {
            PyTypeError::new_err("this exact plot family does not support that operation")
        })?
        .ok_or_else(|| crate::data_error("select a facet layout before reading its space"))?
        .get_space();
        Ok(input::facet_space_name(space).to_owned())
    }

    fn corner(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        if regions::mapped(slf)? {
            return matrix::corner(slf, enabled);
        }
        Self::update(slf, |native| {
            map_capability!(Matrix, native, plot => plot.corner(enabled))
        })
    }

    fn facet_shrink(slf: &Bound<'_, Self>, shrink: &Bound<'_, PyAny>) -> PyResult<()> {
        let shrink = input::facet_shrink_bool(shrink)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.facet_shrink(shrink))
        })
    }

    fn get_facet_shrink(&self) -> PyResult<Option<bool>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_facet_shrink()))
    }

    #[pyo3(signature = (mode, labels = None))]
    fn facet_axes(slf: &Bound<'_, Self>, mode: &str, labels: Option<&str>) -> PyResult<()> {
        let axes = input::facet_axes_mode(mode, labels)?;
        Self::update(slf, |native| {
            try_map_capability!(Facet, native, plot => input::facet_axes(plot, axes))
        })
    }

    #[pyo3(signature = (*, rows = None, columns = None))]
    fn facet_order(
        slf: &Bound<'_, Self>,
        rows: Option<&Bound<'_, PyAny>>,
        columns: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            if rows.is_none() && columns.is_none() {
                return Ok(native);
            }
            let mut failure = None;
            let result = try_map_capability!(Facet, native, plot =>
                input::facet_order(plot, rows, columns, &mut failure));
            if let Some(error) = failure {
                return Err(error);
            }
            result
        })
    }

    #[pyo3(signature = (*, row = None, column = None, margins = true))]
    fn select_panels(
        &self,
        row: Option<&Bound<'_, PyAny>>,
        column: Option<&Bound<'_, PyAny>>,
        margins: bool,
    ) -> PyResult<values::data::access::PyPanelSelection> {
        let native = native_snapshot(self.native.as_ref())?;
        let selection = values::data::access::parse_panel_selection(row, column, margins)?;
        all_families!(call_configs, native.as_ref(), config =>
            config.native.select_panels(&selection).map_err(crate::native_error))?;
        Ok(values::data::access::PyPanelSelection { native: selection })
    }

    #[pyo3(signature = (theme, *, facet = None, target = None))]
    fn theme_in(
        slf: &Bound<'_, Self>,
        theme: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let theme = optional_panel_theme(theme)?;
            let destination = values::object_model::extract_view_target_with_selection(
                facet,
                target,
                |selection| {
                    all_families!(call_configs, &native, config =>
                        config.native.select_panels(selection).map_err(crate::native_error))
                },
            )?
            .ok_or_else(|| crate::data_error("theme_in requires facet= or target="))?;
            try_map_capability!(All, native, plot =>
                plot.theme_in(destination.clone(), theme.clone()))
        })
    }

    fn get_theme_in(
        &self,
        path: &values::data::access::PyPanelPath,
    ) -> PyResult<Option<PyTheme>> {
        let native = native_snapshot(self.native.as_ref())?;
        let theme = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_theme_in(&path.native).map_err(crate::native_error)?.cloned());
        Ok(theme.map(|native| PyTheme { native }))
    }

    fn composite_precomputed_kde(
        slf: &Bound<'_, Self>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(Histogram, native, config =>
                input::composite_precomputed_kde(config, roots, None, x, y))
        })
    }

    fn composite_precomputed_kde_from_data(
        slf: &Bound<'_, Self>,
        data: &Bound<'_, PyAny>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            prepare_capability!(Histogram, native, config =>
                input::composite_precomputed_kde(config, roots, Some(data), x, y))
        })
    }

    fn matrix_unit(
        slf: &Bound<'_, Self>, variable: &Bound<'_, PyAny>, unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let key = values::data::capture_key(variable)?;
        let unit = unit.map(extract_unit).transpose()?;
        Self::update(slf, |native| {
            try_map_kinds!(native, [Matrix, MappedMatrix], plot => match unit {
                Some(unit) => plot.matrix_unit(key, unit),
                None => plot.clear_matrix_unit(key),
            })
        })
    }

    #[pyo3(signature = (variable, unit, *, equivalency=None))]
    fn matrix_target_unit(
        slf: &Bound<'_, Self>, variable: &Bound<'_, PyAny>, unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<()> {
        let key = values::data::capture_key(variable)?;
        let target = unit.map(extract_target).transpose()?;
        Self::update(slf, |native| {
            try_map_kinds!(native, [Matrix, MappedMatrix], plot => match (target, equivalency) {
                (Some(core::units::UnitTarget::Fixed(unit)), Some(eq)) => plot.matrix_target_unit_with(key, unit, eq.0),
                (_, Some(_)) => return Err(PyValueError::new_err("equivalency requires a fixed target unit")),
                (Some(unit), None) => plot.matrix_target_unit(key, unit),
                (None, None) => plot.clear_matrix_target_unit(key),
            })
        })
    }

    fn get_matrix_unit(&self, variable: &Bound<'_, PyAny>) -> PyResult<Option<PyUnit>> {
        Ok(matrix_measurement!(self, variable, get_matrix_unit, Into::into))
    }

    fn get_matrix_target_unit(&self, variable: &Bound<'_, PyAny>) -> PyResult<Option<PyUnitTarget>> {
        Ok(matrix_measurement!(self, variable, get_matrix_target_unit, Into::into))
    }

    fn get_matrix_equivalency(&self, variable: &Bound<'_, PyAny>) -> PyResult<Option<PyEquivalency>> {
        Ok(matrix_measurement!(self, variable, get_matrix_equivalency, PyEquivalency))
    }

    fn x_unit(slf: &Bound<'_, Self>, unit: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let unit = unit.map(extract_unit).transpose()?;
        Self::update(slf, |native| {
            numeric_kinds!(NumericX, try_map_kinds, native, plot => match unit {
                Some(unit) => plot.x_unit(unit),
                None => plot.clear_x_unit(),
            })
        })
    }

    fn get_x_unit(&self) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_x_unit().map(Into::into)))
    }

    #[pyo3(signature = (unit, *, equivalency=None))]
    fn x_target_unit(
        slf: &Bound<'_, Self>,
        unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<()> {
        let target = unit.map(extract_target).transpose()?;
        Self::update(slf, |native| {
            numeric_kinds!(NumericX, try_map_kinds, native, plot => match (target, equivalency) {
                (Some(core::units::UnitTarget::Fixed(unit)), Some(eq)) => plot.x_target_unit_with(unit, eq.0),
                (_, Some(_)) => return Err(PyValueError::new_err("equivalency requires a fixed target unit")),
                (Some(unit), None) => plot.x_target_unit(unit),
                (None, None) => plot.clear_x_target_unit(),
            })
        })
    }

    fn get_x_equivalency(&self) -> PyResult<Option<PyEquivalency>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_x_equivalency().map(PyEquivalency)))
    }

    fn get_x_target_unit(&self) -> PyResult<Option<PyUnitTarget>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_x_target_unit().map(Into::into)))
    }

    fn get_x_unit_declaration(&self) -> PyResult<Option<String>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_x_unit_declaration().map(str::to_owned)))
    }

    fn get_x_physical_limits(&self) -> PyResult<Option<PhysicalLimits>> {
        let native = native_snapshot(self.native.as_ref())?;
        let limits = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_x_physical_limits());
        Ok(limits.map(|[(lo, a), (hi, b)]| ((lo, a.map(Into::into)), (hi, b.map(Into::into)))))
    }

    fn y_unit(slf: &Bound<'_, Self>, unit: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let unit = unit.map(extract_unit).transpose()?;
        Self::update(slf, |native| {
            numeric_kinds!(NumericY, try_map_kinds, native, plot => match unit {
                Some(unit) => plot.y_unit(unit),
                None => plot.clear_y_unit(),
            })
        })
    }

    fn get_y_unit(&self) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_y_unit().map(Into::into)))
    }

    #[pyo3(signature = (unit, *, equivalency=None))]
    fn y_target_unit(
        slf: &Bound<'_, Self>,
        unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<()> {
        let target = unit.map(extract_target).transpose()?;
        Self::update(slf, |native| {
            numeric_kinds!(NumericY, try_map_kinds, native, plot => match (target, equivalency) {
                (Some(core::units::UnitTarget::Fixed(unit)), Some(eq)) => plot.y_target_unit_with(unit, eq.0),
                (_, Some(_)) => return Err(PyValueError::new_err("equivalency requires a fixed target unit")),
                (Some(unit), None) => plot.y_target_unit(unit),
                (None, None) => plot.clear_y_target_unit(),
            })
        })
    }

    fn get_y_equivalency(&self) -> PyResult<Option<PyEquivalency>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_y_equivalency().map(PyEquivalency)))
    }

    fn get_y_target_unit(&self) -> PyResult<Option<PyUnitTarget>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_y_target_unit().map(Into::into)))
    }

    fn get_y_unit_declaration(&self) -> PyResult<Option<String>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_y_unit_declaration().map(str::to_owned)))
    }

    fn get_y_physical_limits(&self) -> PyResult<Option<PhysicalLimits>> {
        let native = native_snapshot(self.native.as_ref())?;
        let limits = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_y_physical_limits());
        Ok(limits.map(|[(lo, a), (hi, b)]| ((lo, a.map(Into::into)), (hi, b.map(Into::into)))))
    }

    fn x_limits(
        slf: &Bound<'_, Self>,
        minimum: &Bound<'_, PyAny>,
        maximum: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let minimum = values::data::capture_axis_bound(minimum)?;
        let maximum = values::data::capture_axis_bound(maximum)?;
        Self::update(slf, |native| {
            map_capability!(NumericX, native, plot => plot.x_limits(minimum, maximum))
        })
    }

    fn y_limits(
        slf: &Bound<'_, Self>,
        minimum: &Bound<'_, PyAny>,
        maximum: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let minimum = values::data::capture_axis_bound(minimum)?;
        let maximum = values::data::capture_axis_bound(maximum)?;
        Self::update(slf, |native| {
            map_capability!(NumericY, native, plot => plot.y_limits(minimum, maximum))
        })
    }

    fn x_ticks(slf: &Bound<'_, Self>, ticks: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let ticks = input::display_ticks(ticks)?;
            map_capability!(NumericX, native, plot => plot.x_ticks(ticks))
        })
    }

    fn y_ticks(slf: &Bound<'_, Self>, ticks: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let ticks = input::display_ticks(ticks)?;
            map_capability!(NumericY, native, plot => plot.y_ticks(ticks))
        })
    }

    fn title_alignment(slf: &Bound<'_, Self>, alignment: &str) -> PyResult<()> {
        let alignment = policy::alignment(alignment)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.title_alignment(alignment))
        })
    }

    fn subtitle_alignment(slf: &Bound<'_, Self>, alignment: &str) -> PyResult<()> {
        let alignment = policy::alignment(alignment)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.subtitle_alignment(alignment))
        })
    }

    fn guide_text_layout(
        slf: &Bound<'_, Self>,
        role: &str,
        layout: PyRef<'_, PyTextLayout>,
    ) -> PyResult<()> {
        let layout_native = layout.native.clone();
        drop(layout);
        let role = policy::guide_role(role)?;
        Self::update(slf, |native| {
            map_capability!(Legend, native, plot => plot.guide_text_layout(role, layout_native))
        })
    }

    fn legend(
        slf: &Bound<'_, Self>,
        policy: &str,
        position: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let policy = policy::legend(policy, position, unset)?;
        Self::update(slf, |native| {
            map_capability!(Legend, native, plot => plot.legend(policy))
        })
    }

    fn legend_composition(slf: &Bound<'_, Self>, composition: &str) -> PyResult<()> {
        let composition = policy::composition(composition)?;
        Self::update(slf, |native| {
            map_capability!(Legend, native, plot => plot.legend_composition(composition))
        })
    }

    fn legend_content(
        slf: &Bound<'_, Self>,
        prepend: &Bound<'_, PyAny>,
        append: &Bound<'_, PyAny>,
        edit: &Bound<'_, PyAny>,
        replace: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let (content, roots) =
            values::parse_legend_content(slf.py(), prepend, append, edit, replace, unset)?;
        let incoming: Arc<NativePlot> = Arc::new(map_capability!(
            Legend,
            expected.as_ref().clone(),
            plot => plot.legend_content(content)
        )?);
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "plot changed during legend content preparation; the stale edit was not committed",
                ));
            }
            let old_roots = std::mem::replace(
                &mut owner.roots.root.legend_content,
                incoming_roots
                    .take()
                    .expect("prepared legend content roots are committed once"),
            );
            let old_native = owner.native.replace(incoming);
            retired = Some((old_native, old_roots));
            Ok(())
        })();
        drop(retired);
        drop(incoming_roots);
        result
    }

    fn get_legend_content(&self, py: Python<'_>) -> PyResult<values::PyLegendContent> {
        let native = native_snapshot(self.native.as_ref())?;
        let content = native.mounted_guides(&core::layout::PanelPath::root()).map(|(content,_)| content).ok_or_else(|| {
            PyTypeError::new_err("this exact plot family does not support legend content")
        })?.clone();
        let roots = self.roots.root.legend_content.clone_roots(py)?;
        Ok(values::PyLegendContent::new(content, roots))
    }

    fn native_scale(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            position_kinds!(map_kinds, native, plot => plot.native_scale(enabled))
        })
    }

    fn get_native_scale(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        position_kinds!(read_generation, native.as_ref(), get_native_scale)
            .ok_or_else(|| PyTypeError::new_err("plot does not have grouped positions"))
    }

    fn category_order(slf: &Bound<'_, Self>, order: &Bound<'_, PyAny>) -> PyResult<()> {
        let order = policy::category_order(order)?;
        Self::update(slf, |native| {
            map_capability!(CategoryOrder, native, plot => plot.category_order(order))
        })
    }

    fn x_category_order(slf: &Bound<'_, Self>, order: &Bound<'_, PyAny>) -> PyResult<()> {
        let order = policy::category_order(order)?;
        Self::update(slf, |native| {
            map_capability!(CellOptions, native, plot => plot.x_category_order(order))
        })
    }

    fn y_category_order(slf: &Bound<'_, Self>, order: &Bound<'_, PyAny>) -> PyResult<()> {
        let order = policy::category_order(order)?;
        Self::update(slf, |native| {
            map_capability!(CellOptions, native, plot => plot.y_category_order(order))
        })
    }

    #[pyo3(signature = (*, every=1, offset=0, endpoints="none"))]
    fn x_category_labels(
        slf: &Bound<'_, Self>, every: usize, offset: usize, endpoints: &str,
    ) -> PyResult<()> {
        let selection = policy::category_labels(every, offset, endpoints)?;
        Self::update(slf, |native| {
            map_capability!(CategoricalX, native, plot => plot.x_category_labels(selection))
        })
    }

    #[pyo3(signature = (*, every=1, offset=0, endpoints="none"))]
    fn y_category_labels(
        slf: &Bound<'_, Self>, every: usize, offset: usize, endpoints: &str,
    ) -> PyResult<()> {
        let selection = policy::category_labels(every, offset, endpoints)?;
        Self::update(slf, |native| {
            map_capability!(CategoricalY, native, plot => plot.y_category_labels(selection))
        })
    }

    fn categorical_color_scale(
        slf: &Bound<'_, Self>, scale: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let scale_native = values::extract_categorical_color_scale(scale)?;
        Self::update(slf, |native| {
            map_capability!(CategoricalScale, native, plot => plot.categorical_color_scale(scale_native))
        })
    }

    fn color_range(slf: &Bound<'_,Self>,range:PyRef<'_,values::policy::PyColorRange>)->PyResult<()>{
        let policy=range.native;
        drop(range);
        Self::update(slf,|native|continuous_color!(try_map_kinds,native,plot=>plot.color_range(policy)))
    }

    fn get_color_range(&self)->PyResult<values::policy::PyColorRange>{
        macro_rules! read_range {
            ($native:expr,[$($kind:ident),+],$getter:ident)=>{
                match $native {
                    $(NativePlot::$kind(config)=>Ok(values::policy::PyColorRange{native:config.native.$getter()})),+,
                    _ => Err(PyTypeError::new_err("this family has no continuous color scale")),
                }
            }
        }
        let native=native_snapshot(self.native.as_ref())?;
        continuous_color!(read_range,native.as_ref(),get_color_range)
    }

    fn continuous_color_scale(
        slf: &Bound<'_, Self>, scale: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let (scale_native, scale_roots) = values::extract_continuous_color_scale(slf.py(), scale)?;
        Self::update_callback(slf, move |native| {
            let edited = map_capability!(ContinuousColor, native.clone(),
                plot => plot.continuous_color_scale(scale_native))?;
            Ok((CallbackSlot::ColorScale, scale_roots, edited))
        })
    }

    fn significance_mark_style(
        slf: &Bound<'_, Self>, style: PyRef<'_, PySignificanceMarkStyle>,
    ) -> PyResult<()> {
        let style_native = style.native;
        drop(style);
        Self::update(slf, |native| {
            map_capability!(SignificanceStyle, native, plot => plot.significance_mark_style(style_native))
        })
    }

    fn significance_layout(
        slf: &Bound<'_, Self>,
        layout: Option<PyRef<'_, values::significance::PySignificanceLayout>>,
    ) -> PyResult<()> {
        let layout = layout.map(|layout| layout.native);
        Self::update(slf, |native| {
            try_map_capability!(PairwiseSignificance, native, plot => plot.significance_layout(layout))
        })
    }

    fn styles(slf: &Bound<'_, Self>, entries: &Bound<'_, PyAny>) -> PyResult<()> {
        let entries = entries.extract::<Vec<PyRef<'_, PyInteractionStyle>>>()?;
        let styles = entries.iter().map(|entry| entry.native.clone()).collect::<Vec<_>>();
        drop(entries);
        Self::update(slf, |native| {
            map_capability!(Interaction, native, plot => plot.styles(styles))
        })
    }

    fn raw_overlay(slf: &Bound<'_, Self>, overlay: &str) -> PyResult<()> {
        let overlay = policy::raw_overlay(overlay)?;
        Self::update(slf, |native| {
            map_capability!(RawOverlay, native, plot => plot.raw_overlay(overlay))
        })
    }

    fn spacing(slf: &Bound<'_, Self>, spacing: &str) -> PyResult<()> {
        let spacing = policy::spacing(spacing)?;
        Self::update(slf, |native| {
            map_capability!(BarSpacing, native, plot => plot.spacing(spacing))
        })
    }

    fn get_sample_weights(&self,py:Python<'_>)->PyResult<Option<Py<PyAny>>>{
        let native=native_snapshot(self.native.as_ref())?;
        let weights=match native.as_ref(){
            NativePlot::Bar(config) => config.native.get_weights(),
            NativePlot::HorizontalBar(config) => config.native.get_weights(),
            NativePlot::SummaryLine(config) => config.native.get_weights(),
            NativePlot::Dotplot(config) => config.native.get_weights(),
            _ => return Err(PyTypeError::new_err("sample weights require an ordinary bar, summary_line, or dotplot plot")),
        };
        match weights{
            None=>Ok(None),
            Some(core::stats::FitWeights::Frequency(w))=>Ok(Some(Py::new(py,values::data::PyIntegerValues{native:w.clone()})?.into_any())),
            Some(core::stats::FitWeights::Numeric(w))=>Ok(Some(Py::new(py,values::data::PyNumericValues{native:w.clone()})?.into_any())),
            _ => Err(PyTypeError::new_err("unsupported weight type")),
        }
    }
    fn statistic(slf: &Bound<'_, Self>, statistic: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update_callback(slf, |native| {
            let (statistic, roots) = crate::values::summary(statistic)?;
            let edited = try_map_kinds!(native.clone(), [Bar, HorizontalBar, SummaryLine],
                plot => plot.statistic(statistic))?;
            Ok((CallbackSlot::SampleSummary, roots, edited))
        })
    }

    fn get_statistic(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let policy = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_statistic(),
            NativePlot::HorizontalBar(config) => config.native.get_statistic(),
            NativePlot::SummaryLine(config) => Some(config.native.get_statistic()),
            _ => return Err(PyTypeError::new_err(
                "statistic is supported only on bar, horizontal_bar, and summary_line plots",
            )),
        };
        let roots = self.roots.for_slot(&CallbackSlot::SampleSummary);
        policy.map(|p| crate::values::summary_value(py, p, roots)).transpose()
    }

    fn summary_interval(slf: &Bound<'_, Self>, interval: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update_callback(slf, |native| {
            let parsed = crate::values::results::interval::PyDisplayInterval::extract(interval)?;
            let edited = try_map_kinds!(native.clone(), [SummaryLine],
                plot => plot.interval(parsed.native))?;
            Ok((CallbackSlot::SampleInterval, parsed.roots, edited))
        })
    }

    fn get_summary_interval(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<crate::values::results::interval::PyDisplayInterval>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::SummaryLine(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "interval is supported only on summary_line plots",
            ));
        };
        let roots = self.roots.for_slot(&CallbackSlot::SampleInterval);
        crate::values::results::interval::PyDisplayInterval::from_native_and_roots(
            py,
            config.native.get_interval(),
            roots,
        )
    }

    fn summary_omit_null(slf: &Bound<'_, Self>, omit: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::SummaryLine(mut config) = native else {
                return Err(PyTypeError::new_err("missing requires a SummaryLine"));
            };
            config.native = config.native.omit_null(omit);
            Ok(NativePlot::SummaryLine(config))
        })
    }

    fn get_summary_omit_null(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::SummaryLine(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("missing requires a SummaryLine"));
        };
        Ok(config.native.get_omit_null())
    }

    fn summary_output_unit(
        slf: &Bound<'_, Self>,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let parsed = unit.map(crate::values::units::extract_unit).transpose()?;
        Self::update(slf, |native| {
            let NativePlot::SummaryLine(mut config) = native else {
                return Err(PyTypeError::new_err("output_unit requires a SummaryLine"));
            };
            config.native = match parsed {
                Some(u) => config.native.output_unit(u).map_err(crate::native_error)?,
                None => config.native.clear_output_unit(),
            };
            Ok(NativePlot::SummaryLine(config))
        })
    }

    fn get_summary_output_unit(&self) -> PyResult<Option<crate::values::units::PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::SummaryLine(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("output_unit requires a SummaryLine"));
        };
        Ok(config
            .native
            .get_output_unit()
            .cloned()
            .map(crate::values::units::PyUnit))
    }

    fn get_summary_sampling_units(
        &self,
    ) -> PyResult<Option<crate::values::data::PyCategoryValues>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::SummaryLine(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "sampling_units requires a SummaryLine",
            ));
        };
        Ok(config
            .native
            .get_sampling_units()
            .cloned()
            .map(|native| crate::values::data::PyCategoryValues { native }))
    }

    fn error_bar(slf: &Bound<'_, Self>, policy: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update_callback(slf, |native| {
            let (policy, roots) = crate::values::error_bar(policy)?;
            let edited = try_map_kinds!(native.clone(), [Bar, HorizontalBar],
                plot => plot.error_bar(policy))?;
            Ok((CallbackSlot::SampleInterval, roots, edited))
        })
    }

    fn get_error_bar(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let policy = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_error_bar(),
            NativePlot::HorizontalBar(config) => config.native.get_error_bar(),
            _ => return Err(PyTypeError::new_err(
                "error_bar is supported only on bar and horizontal_bar plots",
            )),
        };
        let roots = self.roots.for_slot(&CallbackSlot::SampleInterval);
        policy.map(|p| crate::values::error_bar_value(py, p, roots)).transpose()
    }

    #[expect(clippy::too_many_arguments, reason = "explicit, mutually exclusive histogram bin selectors")]
    fn bins(
        slf: &Bound<'_, Self>,
        count: &Bound<'_, PyAny>,
        width: &Bound<'_, PyAny>,
        edges: &Bound<'_, PyAny>,
        discrete: bool,
        center: &Bound<'_, PyAny>,
        boundary: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let (bins, roots) = values::bins::Rules {
            count: (!count.is(unset)).then_some(count),
            width: (!width.is(unset)).then_some(width),
            edges: (!edges.is(unset)).then_some(edges),
            center: (!center.is(unset)).then_some(center),
            boundary: (!boundary.is(unset)).then_some(boundary),
            discrete,
        }.parse()?;
        Self::update_callback(slf, move |native| {
            let edited = map_capability!(Histogram, native.clone(), plot => plot.bins(bins))?;
            Ok((CallbackSlot::HistogramBins, roots, edited))
        })
    }

    fn get_histogram_bins(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin selection requires a Histogram"));
        };
        values::bins::read(
            py,
            config.native.get_bins(),
            self.roots.for_slot(&CallbackSlot::HistogramBins),
        )
    }

    fn histogram_bin_space(slf: &Bound<'_, Self>, kind: &str, reference: Option<f64>) -> PyResult<()> {
        let space = values::bins::space(kind, reference)?;
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.bin_space(space))
        })
    }

    fn get_histogram_bin_space(&self) -> PyResult<(&'static str, Option<f64>)> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin space requires a Histogram"));
        };
        Ok(values::bins::get_space(config.native.get_bin_space()))
    }

    fn histogram_bin_measure(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        let measure = values::bins::measure(value)?;
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.bin_measure(measure))
        })
    }

    fn get_histogram_bin_measure(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin measure requires a Histogram"));
        };
        Ok(values::bins::get_measure(config.native.get_bin_measure()))
    }

    fn histogram_bin_closure(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        let closure = values::bins::closure(value)?;
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.bin_closure(closure))
        })
    }

    fn get_histogram_bin_closure(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin closure requires a Histogram"));
        };
        Ok(values::bins::get_closure(config.native.get_bin_closure()))
    }

    fn histogram_cumulative(slf: &Bound<'_, Self>, direction: &str) -> PyResult<()> {
        let direction = values::bins::cumulative(direction)?;
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.cumulative(direction))
        })
    }

    fn get_histogram_cumulative(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin accumulation requires a Histogram"));
        };
        Ok(config.native.get_cumulative().name())
    }

    fn get_histogram_stat(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("bin statistic requires a Histogram"));
        };
        Ok(config.native.get_stat().name())
    }

    fn stat(slf: &Bound<'_, Self>, stat: &str) -> PyResult<()> {
        let stat = policy::histogram_stat(stat)?;
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.stat(stat))
        })
    }

    fn composite(slf: &Bound<'_, Self>, composite: &str) -> PyResult<()> {
        let composite = match composite {
            "histogram_only" => core::plots::HistogramComposite::HistogramOnly,
            "kde_and_rug" => core::plots::HistogramComposite::KdeAndRug(core::plots::HistogramKde::Internal),
            _ => return Err(PyValueError::new_err(
                "composite must be 'histogram_only' or 'kde_and_rug'",
            )),
        };
        Self::update(slf, |native| {
            map_capability!(Histogram, native, plot => plot.composite(composite))
        })
    }

    fn histogram_kde_overlay(slf: &Bound<'_, Self>, mode: Option<&str>) -> PyResult<()> {
        let overlay = match mode {
            None => None,
            Some("match_area") => Some(core::plots::KdeOverlay::MatchArea),
            Some("expected_bin_mass") => Some(core::plots::KdeOverlay::ExpectedBinMass),
            Some(_) => {
                return Err(PyValueError::new_err(
                    "kde_overlay must be 'match_area' or 'expected_bin_mass'",
                ))
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Histogram(config) = native else {
                return Err(PyTypeError::new_err(
                    "kde_overlay requires a Histogram",
                ));
            };
            let mut config = config;
            config.native = if let Some(overlay) = overlay {
                config.native.kde_overlay(overlay)
            } else {
                config.native.clear_kde_overlay()
            };
            Ok(NativePlot::Histogram(config))
        })
    }

    fn get_histogram_kde_overlay(&self) -> PyResult<Option<&'static str>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("kde_overlay requires a Histogram"));
        };
        Ok(config.native.get_kde_overlay().map(core::plots::KdeOverlay::name))
    }

    fn histogram_element(slf: &Bound<'_, Self>, element: &str) -> PyResult<()> {
        let parsed = match element {
            "bars" => core::plots::HistogramElement::Bars,
            "step" => core::plots::HistogramElement::Step,
            "frequency_polygon" => core::plots::HistogramElement::FrequencyPolygon,
            _ => {
                return Err(PyValueError::new_err(
                    "element must be 'bars', 'step', or 'frequency_polygon'",
                ))
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Histogram(mut config) = native else {
                return Err(PyTypeError::new_err("element requires a Histogram"));
            };
            config.native = config.native.element(parsed);
            Ok(NativePlot::Histogram(config))
        })
    }

    fn get_histogram_element(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Histogram(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("element requires a Histogram"));
        };
        Ok(config.native.get_element().name())
    }

    fn kernel(slf: &Bound<'_, Self>, kernel: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update_callback(slf, |native| {
            if matches!(native, NativePlot::Density(config) if config.native.is_supplied_density()) {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'kernel'".into(),
                )));
            }
            if matches!(native, NativePlot::Ridgeline(config) if config.native.get_profiles().is_some()) {
                return Err(crate::native_error(core::Error::Data(
                    "ridgeline curves: supplied density profiles do not accept sample option 'kernel'".into(),
                )));
            }
            let (kernel,roots)=values::distribution::kernel(kernel)?;
            let edited = kde_kinds!(map_kinds, native.clone(), plot => plot.kernel(kernel))?;
            Ok((CallbackSlot::Kernel, roots, edited))
        })
    }

    fn bandwidth(slf: &Bound<'_, Self>, bandwidth: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update_callback(slf, |native| {
            if matches!(native, NativePlot::Density(config) if config.native.is_supplied_density()) {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'bandwidth'".into(),
                )));
            }
            if matches!(native, NativePlot::Ridgeline(config) if config.native.get_profiles().is_some()) {
                return Err(crate::native_error(core::Error::Data(
                    "ridgeline curves: supplied density profiles do not accept sample option 'bandwidth'".into(),
                )));
            }
            let (bandwidth, roots) = values::bandwidth(bandwidth)?;
            let edited = kde_kinds!(map_kinds, native.clone(), plot => plot.bandwidth(bandwidth))?;
            Ok((CallbackSlot::Bandwidth, roots, edited))
        })
    }

    fn adjust(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] adjust: f64,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            if matches!(&native, NativePlot::Density(config) if config.native.is_supplied_density()) {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'adjust'".into(),
                )));
            }
            if matches!(&native, NativePlot::Ridgeline(config) if config.native.get_profiles().is_some()) {
                return Err(crate::native_error(core::Error::Data(
                    "ridgeline curves: supplied density profiles do not accept sample option 'adjust'".into(),
                )));
            }
            kde_kinds!(map_kinds, native, plot => plot.adjust(adjust))
        })
    }

    fn density_support(slf: &Bound<'_, Self>, support: &Bound<'_, PyAny>) -> PyResult<()> {
        let limits=values::distribution::support(support)?;
        Self::update(slf, |native| {
            let NativePlot::Density(mut config) = native else {
                return Err(PyTypeError::new_err("density support requires a Density"));
            };
            if limits.is_some() && config.native.is_supplied_density() {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'support'".into(),
                )));
            }
            config.native = if let Some((lo,hi)) = limits {config.native.support(lo,hi)} else {config.native.clear_support()};
            Ok(NativePlot::Density(config))
        })
    }

    fn density_boundary(slf: &Bound<'_, Self>, boundary: &str) -> PyResult<()> {
        let policy=values::distribution::boundary(boundary)?;
        Self::update(slf, |native| {
            let NativePlot::Density(mut config) = native else {
                return Err(PyTypeError::new_err("density boundary requires a Density"));
            };
            if config.native.is_supplied_density() {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'boundary'".into(),
                )));
            }
            config.native = config.native.boundary(policy);
            Ok(NativePlot::Density(config))
        })
    }

    fn density_support_norm(slf: &Bound<'_, Self>, norm: &str) -> PyResult<()> {
        let policy=values::distribution::support_norm(norm)?;
        Self::update(slf, |native| {
            let NativePlot::Density(mut config) = native else {
                return Err(PyTypeError::new_err("density normalization requires a Density"));
            };
            if config.native.is_supplied_density() {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'support_norm'".into(),
                )));
            }
            config.native = config.native.support_norm(policy);
            Ok(NativePlot::Density(config))
        })
    }

    fn density_cumulative(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Density(mut config) = native else {
                return Err(PyTypeError::new_err("cumulative density requires a Density"));
            };
            if config.native.is_supplied_density() {
                return Err(crate::native_error(core::Error::Data(
                    "density_curve: supplied density curves do not accept sample option 'cumulative'".into(),
                )));
            }
            config.native = config.native.cumulative(enabled);
            Ok(NativePlot::Density(config))
        })
    }

    fn ecdf_complementary(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Ecdf(mut config) = native else {
                return Err(PyTypeError::new_err("complementary requires an Ecdf"));
            };
            config.native = config.native.complementary(enabled);
            Ok(NativePlot::Ecdf(config))
        })
    }

    fn ecdf_tail(slf: &Bound<'_, Self>, tail: &str) -> PyResult<()> {
        let tail = match tail {
            "at_or_below" => lichtung_plot::stats::EcdfTail::AtOrBelow,
            "above" => lichtung_plot::stats::EcdfTail::Above,
            "at_or_above" => lichtung_plot::stats::EcdfTail::AtOrAbove,
            _ => return Err(PyValueError::new_err(
                "tail must be 'at_or_below', 'above' or 'at_or_above'",
            )),
        };
        Self::update(slf, |native| {
            let NativePlot::Ecdf(mut config) = native else {
                return Err(PyTypeError::new_err("tail requires an Ecdf"));
            };
            config.native = config.native.tail(tail);
            Ok(NativePlot::Ecdf(config))
        })
    }

    fn ecdf_stat(slf: &Bound<'_, Self>, stat: &str) -> PyResult<()> {
        let stat = match stat {
            "proportion" => lichtung_plot::stats::EcdfStat::Proportion,
            "count" => lichtung_plot::stats::EcdfStat::Count,
            "percent" => lichtung_plot::stats::EcdfStat::Percent,
            _ => return Err(PyValueError::new_err(
                "stat must be 'proportion', 'count' or 'percent'",
            )),
        };
        Self::update(slf, |native| {
            let NativePlot::Ecdf(mut config) = native else {
                return Err(PyTypeError::new_err("stat requires an Ecdf"));
            };
            config.native = config.native.stat(stat);
            Ok(NativePlot::Ecdf(config))
        })
    }

    fn get_ecdf_tail(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ecdf(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("tail requires an Ecdf"));
        };
        Ok(config.native.get_tail().name())
    }

    fn get_ecdf_complementary(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ecdf(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("complementary requires an Ecdf"));
        };
        Ok(config.native.get_complementary())
    }

    fn get_ecdf_stat(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ecdf(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("stat requires an Ecdf"));
        };
        Ok(config.native.get_stat().name())
    }

    fn qq_reference_line(slf: &Bound<'_, Self>, line: &str) -> PyResult<()> {
        let line = policy::qq_line(line)?;
        Self::update(slf, |native| {
            map_capability!(Qq, native, plot => plot.reference_line(line))
        })
    }

    fn coefficient_reference_line(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] value: f64,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(Coefficient, native, plot => plot.reference_line(value))
        })
    }

    fn regression_band(slf: &Bound<'_, Self>, band: &str) -> PyResult<()> {
        let band = policy::regression_band(band)?;
        Self::update(slf, |native| {
            map_capability!(Regression, native, plot => plot.band(band))
        })
    }

    fn dependence_display_mode(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        use core::plots::DependenceDisplay as D;
        let value = match value {
            "individual" => D::Individual,
            "average" => D::Average,
            "both" => D::Both,
            _ => return Err(PyTypeError::new_err("display_mode requires individual, average or both")),
        };
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.display_mode(value);
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_display_mode(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(match config.native.get_display_mode() {
            core::plots::DependenceDisplay::Individual => "individual",
            core::plots::DependenceDisplay::Average => "average",
            core::plots::DependenceDisplay::Both => "both",
        })
    }

    fn dependence_centered(slf: &Bound<'_, Self>, value: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.centered(value).map_err(crate::native_error)?;
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_centered(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_centered())
    }

    fn dependence_reference(slf: &Bound<'_, Self>, value: usize) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.reference(value).map_err(crate::native_error)?;
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_reference(&self) -> PyResult<Option<usize>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_reference())
    }

    fn dependence_average_from_individual(slf: &Bound<'_, Self>, value: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.average_from_individual(value).map_err(crate::native_error)?;
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_average_from_individual(&self) -> PyResult<Option<bool>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_average_from_individual())
    }

    fn dependence_omit_null(slf: &Bound<'_, Self>, value: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.omit_null(value);
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_omit_null(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_omit_null())
    }

    fn dependence_rug_quantiles(slf: &Bound<'_, Self>, value: Vec<f64>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.rug_quantiles(value).map_err(crate::native_error)?;
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_rug_quantiles(&self) -> PyResult<Option<Vec<f64>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_rug_quantiles().map(<[f64]>::to_vec))
    }

    fn dependence_individual_name(slf: &Bound<'_, Self>, value: String) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.individual_name(value);
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_individual_name(&self) -> PyResult<String> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_individual_name().to_owned())
    }

    fn dependence_average_name(slf: &Bound<'_, Self>, value: String) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::PartialDependence(mut config) = native else {
                return Err(PyTypeError::new_err("expected PartialDependence"));
            };
            config.native = config.native.average_name(value);
            Ok(NativePlot::PartialDependence(config))
        })
    }

    fn get_dependence_average_name(&self) -> PyResult<String> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::PartialDependence(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected PartialDependence"));
        };
        Ok(config.native.get_average_name().to_owned())
    }

    fn stack_alignment(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        let mode = policy::stack_alignment(value)?;
        Self::update(slf, |native| {
            map_capability!(Stackplot, native, plot => plot.alignment(mode))
        })
    }

    fn get_stack_alignment(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stackplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Stackplot"));
        };
        Ok(match config.native.get_alignment() {
            core::plots::StackAlignment::Exact => "exact",
            core::plots::StackAlignment::Interpolate => "interpolate",
            core::plots::StackAlignment::UnionSupport => "union_support",
        })
    }

    fn stack_baseline(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        let mode = policy::stack_baseline(value)?;
        Self::update(slf, |native| {
            map_capability!(Stackplot, native, plot => plot.baseline(mode))
        })
    }

    fn get_stack_baseline(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stackplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Stackplot"));
        };
        Ok(match config.native.get_baseline() {
            core::plots::StackBaseline::Zero => "zero",
            core::plots::StackBaseline::Sym => "sym",
            core::plots::StackBaseline::Wiggle => "wiggle",
            core::plots::StackBaseline::WeightedWiggle => "weighted_wiggle",
        })
    }

    fn stack_normalization(slf: &Bound<'_, Self>, value: &str) -> PyResult<()> {
        let mode = policy::stack_normalization(value)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Stackplot, StackedBar, StackedHorizontalBar], plot => plot.normalization(mode))
        })
    }

    fn get_stack_normalization(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let mode = match native.as_ref() {
            NativePlot::Stackplot(config) => config.native.get_normalization(),
            NativePlot::StackedBar(config) => config.native.get_normalization(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_normalization(),
            _ => return Err(PyTypeError::new_err("expected a stacked area or stacked bar")),
        };
        Ok(match mode {
            core::plots::StackNorm::None => "none",
            core::plots::StackNorm::Total => "total",
            core::plots::StackNorm::Sign => "sign",
        })
    }

    fn style(slf: &Bound<'_, Self>, style: &str) -> PyResult<()> {
        let style = policy::line_path_style(style)?;
        Self::update(slf, |native| {
            map_capability!(LinePath, native, plot => plot.style(style))
        })
    }

    #[staticmethod]
    #[pyo3(signature = (
        data=None, *, x, y,
        arms=None,
        xerr=None, x_minus=None, x_plus=None, x_lower=None, x_upper=None,
        x_lower_only=None, x_upper_only=None, x_error_unit=None,
        yerr=None, y_minus=None, y_plus=None, y_lower=None, y_upper=None,
        y_lower_only=None, y_upper_only=None, y_error_unit=None,
        hue=None, group=None
    ))]
    #[allow(clippy::too_many_arguments, reason = "full 2D errorbar constructor kwargs")]
    fn errorbar(
        data: Option<&Bound<'_, PyAny>>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
        arms: Option<&Bound<'_, PyAny>>,
        xerr: Option<&Bound<'_, PyAny>>,
        x_minus: Option<&Bound<'_, PyAny>>,
        x_plus: Option<&Bound<'_, PyAny>>,
        x_lower: Option<&Bound<'_, PyAny>>,
        x_upper: Option<&Bound<'_, PyAny>>,
        x_lower_only: Option<&Bound<'_, PyAny>>,
        x_upper_only: Option<&Bound<'_, PyAny>>,
        x_error_unit: Option<&Bound<'_, PyAny>>,
        yerr: Option<&Bound<'_, PyAny>>,
        y_minus: Option<&Bound<'_, PyAny>>,
        y_plus: Option<&Bound<'_, PyAny>>,
        y_lower: Option<&Bound<'_, PyAny>>,
        y_upper: Option<&Bound<'_, PyAny>>,
        y_lower_only: Option<&Bound<'_, PyAny>>,
        y_upper_only: Option<&Bound<'_, PyAny>>,
        y_error_unit: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(x.py())?;
        let prepared = input::errorbar(
            data,
            input::ErrorbarArgs {
                x,
                y,
                arms,
                xerr,
                x_minus,
                x_plus,
                x_lower,
                x_upper,
                x_lower_only,
                x_upper_only,
                x_error_unit,
                yerr,
                y_minus,
                y_plus,
                y_lower,
                y_upper,
                y_lower_only,
                y_upper_only,
                y_error_unit,
                hue,
                group,
            },
        )?;
        Ok(Self::from_initial(prepared, NativePlot::Errorbar, default_theme))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, category, estimate, intervals))]
    fn point_interval_levels(
        data: Option<&Bound<'_, PyAny>>,
        category: &Bound<'_, PyAny>,
        estimate: &Bound<'_, PyAny>,
        intervals: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(category.py())?;
        let prepared = input::point_interval_levels(data, category, estimate, intervals)?;
        Ok(Self::from_initial(
            prepared,
            NativePlot::PointInterval,
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, x, y, r#where="post", group=None, hue=None))]
    fn step(
        data: Option<&Bound<'_, PyAny>>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
        r#where: &str,
        group: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(x.py())?;
        let where_ = policy::step_where(r#where)?;
        let prepared = input::step(
            data,
            input::StepArgs {
                x,
                y,
                where_,
                group,
                hue,
            },
        )?;
        Ok(Self::from_initial(
            prepared,
            NativePlot::Step,
            default_theme,
        ))
    }

    fn step_where(slf: &Bound<'_, Self>, r#where: &str) -> PyResult<()> {
        let where_ = policy::step_where(r#where)?;
        Self::update(slf, |native| {
            map_capability!(Step, native, plot => plot.step_where(where_))
        })
    }

    fn get_step_where(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Step(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("where requires a Step"));
        };
        Ok(config.native.get_step_where().name())
    }

    fn position(
        slf: &Bound<'_, Self>,
        position: Option<&crate::values::moves::PyPosition>,
    ) -> PyResult<()> {
        let declaration = position.map(|p| p.0.clone()).unwrap_or_default();
        let roots = match position {
            Some(p) => callbacks::clone_live_roots(slf.py(), &p.1)?,
            None => Vec::new(),
        };
        Self::update_callback(slf, |native| {
            let edited = map_kinds!(native.clone(), [Scatter, Strip, Errorbar, Histogram, Density, Dotplot, Bar, HorizontalBar, Violin], plot => plot.position(declaration))?;
            Ok((CallbackSlot::Position, roots, edited))
        })
    }

    fn get_position(&self, py: Python<'_>) -> PyResult<Option<crate::values::moves::PyPosition>> {
        let native = native_snapshot(self.native.as_ref())?;
        let declared = match native.as_ref() {
            NativePlot::Scatter(config) => config.native.get_position(),
            NativePlot::Strip(config) => config.native.get_position(),
            NativePlot::Errorbar(config) => config.native.get_position(),
            NativePlot::Histogram(config) => config.native.get_position(),
            NativePlot::Density(config) => config.native.get_position(),
            NativePlot::Dotplot(config) => config.native.get_position(),
            NativePlot::Bar(config) => config.native.get_position(),
            NativePlot::HorizontalBar(config) => config.native.get_position(),
            NativePlot::Violin(config) => config.native.get_position(),
            _ => None,
        };
        let roots = callbacks::clone_live_roots(py, self.roots.for_slot(&CallbackSlot::Position))?;
        Ok(declared.cloned().map(|v| crate::values::moves::PyPosition(v, roots)))
    }

    #[staticmethod]
    fn boxplot_summary(summary: &crate::values::results::PyBoxSummary) -> Self {
        let prepared = crate::input::owned_boxplot_summary(&summary.native);
        Self::from_initial(prepared, NativePlot::Boxplot, None)
    }

    fn boxplot_quartile_method(slf: &Bound<'_, Self>, method: &str) -> PyResult<()> {
        let parsed = lichtung_plot::plots::QuartileMethod::from_name(method).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown quartile_method {method:?}; expected 'linear', 'plotly_linear', 'inclusive', or 'exclusive'"
            ))
        })?;
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.quartile_method(parsed))
        })
    }

    fn get_boxplot_quartile_method(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "quartile_method requires a Boxplot plot",
            ));
        };
        Ok(config.native.get_quartile_method().as_str())
    }

    #[pyo3(signature = (whiskers, *, factor=None, lower=None, upper=None))]
    fn boxplot_whiskers(
        slf: &Bound<'_, Self>,
        whiskers: &Bound<'_, PyAny>,
        factor: Option<f64>,
        lower: Option<f64>,
        upper: Option<f64>,
    ) -> PyResult<()> {
        use lichtung_plot::plots::BoxWhiskers;
        let parsed = if let Ok(name) = whiskers.extract::<String>() {
            match name.as_str() {
                "iqr" => {
                    if lower.is_some() || upper.is_some() {
                        return Err(PyValueError::new_err(
                            "lower/upper are only valid with whiskers='percentiles'",
                        ));
                    }
                    BoxWhiskers::iqr(factor.unwrap_or(1.5)).map_err(crate::native_error)?
                }
                "theoretical_fences" => {
                    if lower.is_some() || upper.is_some() {
                        return Err(PyValueError::new_err(
                            "lower/upper are only valid with whiskers='percentiles'",
                        ));
                    }
                    BoxWhiskers::theoretical_fences_scale(factor.unwrap_or(1.5))
                        .map_err(crate::native_error)?
                }
                "percentiles" => {
                    if factor.is_some() {
                        return Err(PyValueError::new_err(
                            "factor is not valid with whiskers='percentiles'",
                        ));
                    }
                    let lo = lower.ok_or_else(|| {
                        PyValueError::new_err("whiskers='percentiles' requires lower and upper")
                    })?;
                    let hi = upper.ok_or_else(|| {
                        PyValueError::new_err("whiskers='percentiles' requires lower and upper")
                    })?;
                    BoxWhiskers::percentiles(lo, hi).map_err(crate::native_error)?
                }
                other => {
                    return Err(PyValueError::new_err(format!(
                        "unknown whiskers {other:?}; expected 'iqr', 'theoretical_fences', or 'percentiles'"
                    )));
                }
            }
        } else if let Ok((kind, f)) = whiskers.extract::<(String, f64)>() {
            match kind.as_str() {
                "iqr" => BoxWhiskers::iqr(f).map_err(crate::native_error)?,
                "theoretical_fences" => {
                    BoxWhiskers::theoretical_fences_scale(f).map_err(crate::native_error)?
                }
                other => {
                    return Err(PyValueError::new_err(format!(
                        "unknown whiskers tuple kind {other:?}"
                    )));
                }
            }
        } else if let Ok((kind, lo, hi)) = whiskers.extract::<(String, f64, f64)>() {
            if kind == "percentiles" {
                BoxWhiskers::percentiles(lo, hi).map_err(crate::native_error)?
            } else {
                return Err(PyValueError::new_err(format!(
                    "3-tuple whiskers requires kind 'percentiles', got {kind:?}"
                )));
            }
        } else {
            return Err(PyTypeError::new_err(
                "whiskers must be 'iqr', 'theoretical_fences', 'percentiles', ('iqr', factor), ('theoretical_fences', factor), or ('percentiles', lower, upper)",
            ));
        };
        Self::update(slf, |native| {
            try_map_kinds!(native, [Boxplot], plot => plot.whiskers(parsed))
        })
    }

    fn get_boxplot_whiskers(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use lichtung_plot::plots::BoxWhiskers;
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("whiskers requires a Boxplot plot"));
        };
        match config.native.get_whiskers() {
            BoxWhiskers::Iqr(f) if (f - 1.5).abs() == 0.0 => Ok("iqr".into_pyobject(py)?.into_any().unbind()),
            BoxWhiskers::Iqr(f) => {
                let d = pyo3::types::PyDict::new(py);
                d.set_item("kind", "iqr")?;
                d.set_item("factor", f)?;
                Ok(d.into_any().unbind())
            }
            BoxWhiskers::TheoreticalFences(f) if (f - 1.5).abs() == 0.0 => {
                Ok("theoretical_fences".into_pyobject(py)?.into_any().unbind())
            }
            BoxWhiskers::TheoreticalFences(f) => {
                let d = pyo3::types::PyDict::new(py);
                d.set_item("kind", "theoretical_fences")?;
                d.set_item("factor", f)?;
                Ok(d.into_any().unbind())
            }
            BoxWhiskers::Percentiles(lo, hi) => {
                let d = pyo3::types::PyDict::new(py);
                d.set_item("kind", "percentiles")?;
                d.set_item("lower", lo)?;
                d.set_item("upper", hi)?;
                Ok(d.into_any().unbind())
            }
        }
    }

    fn boxplot_auto_range(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.auto_range(enabled))
        })
    }

    fn get_boxplot_auto_range(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("auto_range requires a Boxplot plot"));
        };
        Ok(config.native.get_auto_range())
    }

    #[pyo3(signature = (notch, *, resamples=1000, seed=None))]
    fn boxplot_notch(
        slf: &Bound<'_, Self>,
        notch: &str,
        resamples: usize,
        seed: Option<u64>,
    ) -> PyResult<()> {
        use lichtung_plot::plots::BoxNotch;
        let parsed = match notch {
            "none" => BoxNotch::None,
            "asymptotic" => BoxNotch::Asymptotic,
            "supplied" => BoxNotch::Supplied,
            "bootstrap" => {
                let seed = seed.ok_or_else(|| {
                    PyValueError::new_err(
                        "notch='bootstrap' requires an explicit non-negative integer seed",
                    )
                })?;
                BoxNotch::bootstrap(resamples, seed).map_err(crate::native_error)?
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown notch {other:?}; expected 'none', 'asymptotic', 'bootstrap', or 'supplied'"
                )));
            }
        };
        Self::update(slf, |native| {
            try_map_kinds!(native, [Boxplot], plot => plot.notch(parsed))
        })
    }

    fn get_boxplot_notch(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use lichtung_plot::plots::BoxNotch;
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("notch requires a Boxplot plot"));
        };
        match config.native.get_notch() {
            BoxNotch::None => Ok("none".into_pyobject(py)?.into_any().unbind()),
            BoxNotch::Asymptotic => Ok("asymptotic".into_pyobject(py)?.into_any().unbind()),
            BoxNotch::Supplied => Ok("supplied".into_pyobject(py)?.into_any().unbind()),
            BoxNotch::Bootstrap { resamples, seed } => {
                let d = pyo3::types::PyDict::new(py);
                d.set_item("kind", "bootstrap")?;
                d.set_item("resamples", resamples)?;
                d.set_item("seed", seed)?;
                Ok(d.into_any().unbind())
            }
        }
    }

    fn boxplot_show_means(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.show_means(enabled))
        })
    }

    fn get_boxplot_show_means(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("show_means requires a Boxplot plot"));
        };
        Ok(config.native.get_show_means())
    }

    fn boxplot_mean_style(slf: &Bound<'_, Self>, style: &str) -> PyResult<()> {
        let parsed = lichtung_plot::plots::BoxMeanStyle::from_name(style).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown mean_style {style:?}; expected 'point' or 'line'"
            ))
        })?;
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.mean_style(parsed))
        })
    }

    fn get_boxplot_mean_style(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("mean_style requires a Boxplot plot"));
        };
        Ok(config.native.get_mean_style().as_str())
    }

    fn boxplot_show_fliers(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.show_fliers(enabled))
        })
    }

    fn get_boxplot_show_fliers(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("show_fliers requires a Boxplot plot"));
        };
        Ok(config.native.get_show_fliers())
    }

    fn boxplot_fliers(slf: &Bound<'_, Self>, fliers: &str) -> PyResult<()> {
        let parsed = lichtung_plot::plots::BoxFliers::from_name(fliers).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown fliers {fliers:?}; expected 'all', 'classified', or 'none'"
            ))
        })?;
        Self::update(slf, |native| {
            map_kinds!(native, [Boxplot], plot => plot.fliers(parsed))
        })
    }

    fn get_boxplot_fliers(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("fliers requires a Boxplot plot"));
        };
        Ok(config.native.get_fliers().as_str())
    }

    fn boxplot_get_summary(&self) -> PyResult<Option<crate::values::results::PyBoxSummary>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("get_summary requires a Boxplot plot"));
        };
        Ok(config
            .native
            .get_summary()
            .cloned()
            .map(|native| crate::values::results::PyBoxSummary { native }))
    }

    #[staticmethod]
    fn boxenplot_summary(summary: &crate::values::results::PyLetterValues) -> Self {
        let prepared = crate::input::owned_boxenplot_summary(&summary.native);
        Self::from_initial(prepared, NativePlot::Boxenplot, None)
    }

    #[pyo3(signature = (k_depth, *, outlier_prop=None, trust_alpha=None))]
    fn boxenplot_k_depth(
        slf: &Bound<'_, Self>,
        k_depth: &Bound<'_, PyAny>,
        outlier_prop: Option<f64>,
        trust_alpha: Option<f64>,
    ) -> PyResult<()> {
        if k_depth.is_instance_of::<pyo3::types::PyBool>() {
            return Err(PyTypeError::new_err("k_depth requires an integer or a depth method"));
        }
        let method = k_depth.extract::<String>().ok();
        if outlier_prop.is_some() && method.as_deref() != Some("proportion") {
            return Err(PyValueError::new_err("outlier_prop requires k_depth='proportion'"));
        }
        if trust_alpha.is_some() && method.as_deref() != Some("trustworthy") {
            return Err(PyValueError::new_err("trust_alpha requires k_depth='trustworthy'"));
        }
        let parsed = if let Ok(count) = k_depth.extract::<usize>() {
            core::plots::KDepth::count(count).map_err(crate::native_error)?
        } else if let Some(name) = method {
            match name.as_str() {
                "tukey" => core::plots::KDepth::Tukey,
                "full" => core::plots::KDepth::Full,
                "proportion" => match outlier_prop {
                    Some(p) => core::plots::KDepth::proportion(p).map_err(crate::native_error)?,
                    None => core::plots::KDepth::proportion_default(),
                },
                "trustworthy" => match trust_alpha {
                    Some(a) => core::plots::KDepth::trustworthy(a).map_err(crate::native_error)?,
                    None => core::plots::KDepth::trustworthy_default(),
                },
                other => {
                    return Err(PyValueError::new_err(format!(
                        "unknown k_depth {other:?}; expected 'tukey', 'full', 'proportion', 'trustworthy', or a positive integer"
                    )));
                }
            }
        } else {
            return Err(PyTypeError::new_err(
                "k_depth must be 'tukey', 'full', 'proportion', 'trustworthy', or a positive integer",
            ));
        };
        Self::update(slf, |native| {
            let NativePlot::Boxenplot(mut config) = native else {
                return Err(PyTypeError::new_err("k_depth requires a Boxenplot plot"));
            };
            config.native = config.native.k_depth(parsed).map_err(crate::native_error)?;
            Ok(NativePlot::Boxenplot(config))
        })
    }

    fn boxenplot_get_k_depth(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use pyo3::IntoPyObjectExt;
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxenplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("get_k_depth requires a Boxenplot plot"));
        };
        match config.native.get_k_depth() {
            core::plots::KDepth::Tukey => "tukey".into_py_any(py),
            core::plots::KDepth::Full => "full".into_py_any(py),
            core::plots::KDepth::Count(k) => k.into_py_any(py),
            core::plots::KDepth::Proportion(p) => ("proportion", p).into_py_any(py),
            core::plots::KDepth::Trustworthy(a) => ("trustworthy", a).into_py_any(py),
        }
    }

    fn boxenplot_width_method(slf: &Bound<'_, Self>, method: &str) -> PyResult<()> {
        let parsed = core::plots::BoxenWidthMethod::from_name(method).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown width_method {method:?}; expected 'exponential', 'linear', or 'area'"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Boxenplot(mut config) = native else {
                return Err(PyTypeError::new_err("width_method requires a Boxenplot plot"));
            };
            config.native = config.native.width_method(parsed);
            Ok(NativePlot::Boxenplot(config))
        })
    }

    fn boxenplot_get_width_method(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxenplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "get_width_method requires a Boxenplot plot",
            ));
        };
        Ok(config.native.get_width_method().as_str())
    }

    fn boxenplot_show_fliers(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Boxenplot(mut config) = native else {
                return Err(PyTypeError::new_err("show_fliers requires a Boxenplot plot"));
            };
            config.native = config.native.show_fliers(enabled);
            Ok(NativePlot::Boxenplot(config))
        })
    }

    fn boxenplot_get_show_fliers(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxenplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "get_show_fliers requires a Boxenplot plot",
            ));
        };
        Ok(config.native.get_show_fliers())
    }

    fn boxenplot_get_summary(&self) -> PyResult<Option<crate::values::results::PyLetterValues>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Boxenplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "get_summary requires a Boxenplot plot",
            ));
        };
        Ok(config
            .native
            .get_summary()
            .cloned()
            .map(|native| crate::values::results::PyLetterValues { native }))
    }

    #[staticmethod]
    fn violin_curves(profiles: &crate::values::results::PyDensityProfiles) -> Self {
        let prepared = crate::input::owned_violin_curves(&profiles.native);
        Self::from_initial(prepared, NativePlot::Violin, None)
    }

    #[pyo3(signature = (side, *, sides=None, spine=None))]
    fn violin_side(
        slf: &Bound<'_, Self>,
        side: &str,
        sides: Option<&Bound<'_, pyo3::types::PyDict>>,
        spine: Option<&str>,
    ) -> PyResult<()> {
        let parsed = match side {
            "both" => {
                if sides.is_some() || spine.is_some() {
                    return Err(PyValueError::new_err(
                        "sides and spine are only valid with side='split'",
                    ));
                }
                lichtung_plot::plots::ViolinSide::Both
            }
            "left" => {
                if sides.is_some() || spine.is_some() {
                    return Err(PyValueError::new_err(
                        "sides and spine are only valid with side='split'",
                    ));
                }
                lichtung_plot::plots::ViolinSide::Left
            }
            "right" => {
                if sides.is_some() || spine.is_some() {
                    return Err(PyValueError::new_err(
                        "sides and spine are only valid with side='split'",
                    ));
                }
                lichtung_plot::plots::ViolinSide::Right
            }
            "split" => {
                let mut vs = if let Some(map) = sides {
                    let mut pairs = Vec::with_capacity(map.len());
                    for (k, v) in map.iter() {
                        let key: String = k.extract()?;
                        let val: String = v.extract()?;
                        let s = lichtung_plot::plots::Side::from_name(&val).ok_or_else(|| {
                            PyValueError::new_err(format!(
                                "unknown side {val:?} for key {key:?}; expected 'left' or 'right'"
                            ))
                        })?;
                        pairs.push((key, s));
                    }
                    lichtung_plot::plots::ViolinSide::split_by(pairs).map_err(crate::native_error)?
                } else {
                    lichtung_plot::plots::ViolinSide::split()
                };
                if let Some(sp) = spine {
                    let parsed_spine =
                        lichtung_plot::plots::ViolinSpine::from_name(sp).ok_or_else(|| {
                            PyValueError::new_err(format!(
                                "unknown spine {sp:?}; expected 'slot_edge' or 'center'"
                            ))
                        })?;
                    vs = vs.spine(parsed_spine);
                }
                vs
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown violin side {other:?}; expected 'both', 'left', 'right', or 'split'"
                )));
            }
        };
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.side(parsed))
        })
    }

    fn get_violin_side(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("side requires a Violin plot"));
        };
        match config.native.get_side() {
            lichtung_plot::plots::ViolinSide::Both => {
                Ok("both".into_pyobject(py)?.into_any().unbind())
            }
            lichtung_plot::plots::ViolinSide::Left => {
                Ok("left".into_pyobject(py)?.into_any().unbind())
            }
            lichtung_plot::plots::ViolinSide::Right => {
                Ok("right".into_pyobject(py)?.into_any().unbind())
            }
            lichtung_plot::plots::ViolinSide::Split {
                sides: None,
                spine: lichtung_plot::plots::ViolinSpine::SlotEdge,
            } => Ok("split".into_pyobject(py)?.into_any().unbind()),
            lichtung_plot::plots::ViolinSide::Split { sides, spine } => {
                let d = pyo3::types::PyDict::new(py);
                d.set_item("mode", "split")?;
                d.set_item("spine", spine.as_str())?;
                if let Some(entries) = sides {
                    let sm = pyo3::types::PyDict::new(py);
                    for (k, s) in entries {
                        sm.set_item(k, s.as_str())?;
                    }
                    d.set_item("sides", sm)?;
                }
                Ok(d.into_any().unbind())
            }
        }
    }

    fn violin_inner(slf: &Bound<'_, Self>, inner: &str) -> PyResult<()> {
        let parsed = lichtung_plot::plots::ViolinInner::from_name(inner).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown violin inner {inner:?}; expected 'auto', 'box', 'quartiles', 'points', 'stick', or 'none'"
            ))
        })?;
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.inner(parsed))
        })
    }

    fn get_violin_inner(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("inner requires a Violin plot"));
        };
        Ok(config.native.get_inner().as_str())
    }

    fn violin_normalization(slf: &Bound<'_, Self>, normalization: &str) -> PyResult<()> {
        let parsed =
            lichtung_plot::plots::ViolinNormalization::from_name(normalization).ok_or_else(
                || {
                    PyValueError::new_err(format!(
                        "unknown violin normalization {normalization:?}; expected 'width', 'area', or 'count'"
                    ))
                },
            )?;
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.normalization(parsed))
        })
    }

    fn get_violin_normalization(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("normalization requires a Violin plot"));
        };
        Ok(config.native.get_normalization().as_str())
    }

    #[pyo3(signature = (scope, by))]
    fn violin_profile_scope(
        slf: &Bound<'_, Self>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let policy = values::distribution::scope(scope, by)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.profile_scope(policy))
        })
    }

    fn get_violin_profile_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("profile_scope requires a Violin plot"));
        };
        values::distribution::get_scope(py, config.native.get_profile_scope())
    }

    #[pyo3(signature = (scope, by))]
    fn violin_grid_scope(
        slf: &Bound<'_, Self>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let policy = values::distribution::scope(scope, by)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.grid_scope(policy))
        })
    }

    fn get_violin_grid_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("grid_scope requires a Violin plot"));
        };
        values::distribution::get_scope(py, config.native.get_grid_scope())
    }

    fn violin_gap(slf: &Bound<'_, Self>, gap: f64) -> PyResult<()> {
        Self::update(slf, |native| {
            try_map_kinds!(native, [Violin], plot => plot.gap(gap))
        })
    }

    fn get_violin_gap(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("gap requires a Violin plot"));
        };
        Ok(config.native.get_gap())
    }

    fn violin_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let parsed = match orientation {
            "vertical" => lichtung_plot::coordinates::Orientation::Vertical,
            "horizontal" => lichtung_plot::coordinates::Orientation::Horizontal,
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown orientation {other:?}; expected 'vertical' or 'horizontal'"
                )));
            }
        };
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.orientation(parsed))
        })
    }

    fn get_violin_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires a Violin plot"));
        };
        Ok(match config.native.get_orientation() {
            lichtung_plot::coordinates::Orientation::Vertical => "vertical",
            lichtung_plot::coordinates::Orientation::Horizontal => "horizontal",
        })
    }

    fn violin_series_order(slf: &Bound<'_, Self>, order: Option<Vec<String>>) -> PyResult<()> {
        Self::update(slf, |native| match order {
            Some(levels) => try_map_kinds!(native, [Violin], plot => plot.series_order(levels)),
            None => map_kinds!(native, [Violin], plot => plot.clear_series_order()),
        })
    }

    fn get_violin_series_order<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("series_order requires a Violin plot"));
        };
        config
            .native
            .get_series_order()
            .map(|levels| PyTuple::new(py, levels))
            .transpose()
    }

    fn violin_show_means(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.show_means(enabled))
        })
    }

    fn get_violin_show_means(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("show_means requires a Violin plot"));
        };
        Ok(config.native.get_show_means())
    }

    fn violin_show_extrema(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.show_extrema(enabled))
        })
    }

    fn get_violin_show_extrema(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("show_extrema requires a Violin plot"));
        };
        Ok(config.native.get_show_extrema())
    }

    fn violin_show_medians(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Violin], plot => plot.show_medians(enabled))
        })
    }

    fn get_violin_show_medians(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("show_medians requires a Violin plot"));
        };
        Ok(config.native.get_show_medians())
    }

    fn violin_quantiles(slf: &Bound<'_, Self>, probabilities: Vec<f64>) -> PyResult<()> {
        Self::update(slf, |native| {
            try_map_kinds!(native, [Violin], plot => plot.quantiles(probabilities))
        })
    }

    fn get_violin_quantiles<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("quantiles requires a Violin plot"));
        };
        PyTuple::new(py, config.native.get_quantiles())
    }

    fn violin_get_profiles(&self) -> PyResult<Option<crate::values::results::PyDensityProfiles>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Violin(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("get_profiles requires a Violin plot"));
        };
        Ok(config
            .native
            .get_profiles()
            .cloned()
            .map(|native| crate::values::results::PyDensityProfiles { native }))
    }

    #[staticmethod]
    fn ridgeline_curves(profiles: &crate::values::results::PyDensityProfiles) -> Self {
        let prepared = crate::input::owned_ridgeline_curves(&profiles.native);
        Self::from_initial(prepared, NativePlot::Ridgeline, None)
    }

    fn ridgeline_overlap(slf: &Bound<'_, Self>, overlap: f64) -> PyResult<()> {
        Self::update(slf, |native| {
            try_map_kinds!(native, [Ridgeline], plot => plot.overlap(overlap))
        })
    }

    fn get_ridgeline_overlap(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("overlap requires a Ridgeline plot"));
        };
        Ok(config.native.get_overlap())
    }

    fn ridgeline_normalization(slf: &Bound<'_, Self>, normalization: &str) -> PyResult<()> {
        let parsed =
            lichtung_plot::plots::ViolinNormalization::from_name(normalization).ok_or_else(
                || {
                    PyValueError::new_err(format!(
                        "unknown ridgeline normalization {normalization:?}; expected 'width', 'area', or 'count'"
                    ))
                },
            )?;
        Self::update(slf, |native| {
            map_kinds!(native, [Ridgeline], plot => plot.normalization(parsed))
        })
    }

    fn get_ridgeline_normalization(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "normalization requires a Ridgeline plot",
            ));
        };
        Ok(config.native.get_normalization().as_str())
    }

    #[pyo3(signature = (scope, by))]
    fn ridgeline_profile_scope(
        slf: &Bound<'_, Self>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let policy = values::distribution::scope(scope, by)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Ridgeline], plot => plot.profile_scope(policy))
        })
    }

    fn get_ridgeline_profile_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "profile_scope requires a Ridgeline plot",
            ));
        };
        values::distribution::get_scope(py, config.native.get_profile_scope())
    }

    #[pyo3(signature = (scope, by))]
    fn ridgeline_grid_scope(
        slf: &Bound<'_, Self>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let policy = values::distribution::scope(scope, by)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Ridgeline], plot => plot.grid_scope(policy))
        })
    }

    fn get_ridgeline_grid_scope(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("grid_scope requires a Ridgeline plot"));
        };
        config
            .native
            .get_grid_scope()
            .map(|s| values::distribution::get_scope(py, s))
            .transpose()
    }

    fn ridgeline_series_order(slf: &Bound<'_, Self>, order: Option<Vec<String>>) -> PyResult<()> {
        Self::update(slf, |native| match order {
            Some(levels) => try_map_kinds!(native, [Ridgeline], plot => plot.series_order(levels)),
            None => map_kinds!(native, [Ridgeline], plot => plot.clear_series_order()),
        })
    }

    fn get_ridgeline_series_order<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "series_order requires a Ridgeline plot",
            ));
        };
        config
            .native
            .get_series_order()
            .map(|levels| PyTuple::new(py, levels))
            .transpose()
    }

    fn ridgeline_get_profiles(&self) -> PyResult<Option<crate::values::results::PyDensityProfiles>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ridgeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "get_profiles requires a Ridgeline plot",
            ));
        };
        Ok(config
            .native
            .get_profiles()
            .cloned()
            .map(|native| crate::values::results::PyDensityProfiles { native }))
    }

    fn gaps(slf: &Bound<'_, Self>, policy: &str) -> PyResult<()> {
        let parsed = policy::gaps(policy)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Line, Trajectory, LinePath, Errorbar], plot => plot.gaps(parsed))
        })
    }

    fn get_gaps(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(match native.as_ref() {
            NativePlot::Line(config) => config.native.get_gaps(),
            NativePlot::Trajectory(config) => config.native.get_gaps(),
            NativePlot::LinePath(config) => config.native.get_gaps(),
            NativePlot::Errorbar(config) => config.native.get_gaps(),
            _ => return Err(PyTypeError::new_err("gaps requires Line, Trajectory, LinePath or Errorbar")),
        }.name())
    }

    fn connection(slf: &Bound<'_, Self>, connection: &Bound<'_, PyAny>) -> PyResult<()> {
        let template = crate::values::connection::extract(connection)?;
        Self::update(slf, |native| {
            try_map_kinds!(native, [Line, LinePath], plot => plot.connection(template.clone()))
        })
    }

    #[pyo3(signature = (error, metric = None, normals = None))]
    fn normal_band(
        slf: &Bound<'_, Self>,
        error: &Bound<'_, PyAny>,
        metric: Option<&Bound<'_, PyAny>>,
        normals: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let metric = values::normal_metric::extract(metric)?;
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::LinePath(config) => {
                input::normal_band(config, roots, error, metric, normals)
                    .map(|prepared| PreparedPlot::new(prepared, NativePlot::LinePath))
            }
            _ => Err(PyTypeError::new_err(
                "normal_band is only supported on LinePath",
            )),
        })
    }

    fn normals(slf: &Bound<'_, Self>, normals: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::LinePath(config) => input::normals(config, roots, normals)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::LinePath)),
            _ => Err(PyTypeError::new_err(
                "normals is only supported on LinePath",
            )),
        })
    }

    fn clear_normal_band(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::LinePath(config) => {
                Ok(NativePlot::LinePath(config.map_native(core::Plot::clear_normal_band)))
            }
            _ => Err(PyTypeError::new_err(
                "clear_normal_band is only supported on LinePath",
            )),
        })
    }

    fn clear_normals(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::LinePath(config) => {
                Ok(NativePlot::LinePath(config.map_native(core::Plot::clear_normals)))
            }
            _ => Err(PyTypeError::new_err(
                "clear_normals is only supported on LinePath",
            )),
        })
    }

    fn get_normal_metric(&self) -> PyResult<Option<values::normal_metric::PyNormalMetric>> {
        let native = native_snapshot(self.native.as_ref())?;
        let metric = match native.as_ref() {
            NativePlot::LinePath(config) => config.native.get_normal_metric(),
            _ => None,
        };
        Ok(metric.map(|native| values::normal_metric::PyNormalMetric { native }))
    }

    fn get_band_levels(&self) -> PyResult<Option<crate::values::data::access::PyIntervalBands>> {
        let native = native_snapshot(self.native.as_ref())?;
        let bands = match native.as_ref() {
            NativePlot::Line(config) => config.native.get_band_levels().cloned(),
            _ => None,
        };
        Ok(bands.map(|native| crate::values::data::access::PyIntervalBands { native }))
    }

    fn get_connection(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let declared = match native.as_ref() {
            NativePlot::Line(config) => config.native.get_connection(),
            NativePlot::LinePath(config) => config.native.get_connection(),
            _ => None,
        };
        declared
            .map(|template| crate::values::connection::to_object(py, template))
            .transpose()
    }

    fn x_scale(slf: &Bound<'_, Self>, scale: &Bound<'_, PyAny>) -> PyResult<()> {
        let (scale, roots) = extract_axis_scale(slf.py(), scale)?;
        Self::update_callback(slf, move |native| {
            let edited = map_capability!(NumericX, native.clone(), plot => plot.x_scale(scale))?;
            Ok((CallbackSlot::XScale, roots, edited))
        })
    }

    fn y_scale(slf: &Bound<'_, Self>, scale: &Bound<'_, PyAny>) -> PyResult<()> {
        let (scale, roots) = extract_axis_scale(slf.py(), scale)?;
        Self::update_callback(slf, move |native| {
            let edited = map_capability!(NumericY, native.clone(), plot => plot.y_scale(scale))?;
            Ok((CallbackSlot::YScale, roots, edited))
        })
    }

    fn x_breaks(slf: &Bound<'_, Self>, breaks: &Bound<'_, PyAny>) -> PyResult<()> {
        let items = callbacks::sequence_with_messages::<Py<PyAxisInterval>>(
            breaks,
            "axis breaks must not be str",
            "axis breaks must be an indexable sequence of AxisInterval",
        )?;
        let intervals: Vec<_> = items.iter().map(|item| item.get().native).collect();
        Self::update(slf, |native| {
            numeric_kinds!(NumericX, try_map_kinds, native, plot => plot.x_breaks(intervals))
        })
    }

    fn y_breaks(slf: &Bound<'_, Self>, breaks: &Bound<'_, PyAny>) -> PyResult<()> {
        let items = callbacks::sequence_with_messages::<Py<PyAxisInterval>>(
            breaks,
            "axis breaks must not be str",
            "axis breaks must be an indexable sequence of AxisInterval",
        )?;
        let intervals: Vec<_> = items.iter().map(|item| item.get().native).collect();
        Self::update(slf, |native| {
            numeric_kinds!(NumericY, try_map_kinds, native, plot => plot.y_breaks(intervals))
        })
    }

    fn x_minor_ticks(slf: &Bound<'_, Self>, minor: &PyMinorTicks) -> PyResult<()> {
        let (minor_native, roots) = minor.snapshot(slf.py())?;
        if minor_native.get_format().is_some() {
            Self::update_callback(slf, move |native| {
                let edited = map_capability!(NumericX, native.clone(),
                    plot => plot.x_minor_ticks(minor_native))?;
                Ok((CallbackSlot::XMinorFormat, roots, edited))
            })
        } else {
            Self::update(slf, |native| {
                map_capability!(NumericX, native, plot => plot.x_minor_ticks(minor_native))
            })
        }
    }

    fn y_minor_ticks(slf: &Bound<'_, Self>, minor: &PyMinorTicks) -> PyResult<()> {
        let (minor_native, roots) = minor.snapshot(slf.py())?;
        if minor_native.get_format().is_some() {
            Self::update_callback(slf, move |native| {
                let edited = map_capability!(NumericY, native.clone(),
                    plot => plot.y_minor_ticks(minor_native))?;
                Ok((CallbackSlot::YMinorFormat, roots, edited))
            })
        } else {
            Self::update(slf, |native| {
                map_capability!(NumericY, native, plot => plot.y_minor_ticks(minor_native))
            })
        }
    }

    fn aspect(slf: &Bound<'_, Self>, aspect: &Bound<'_, PyAny>) -> PyResult<()> {
        let aspect = extract_aspect(aspect)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.aspect(aspect))
        })
    }

    fn secondary_axis(
        slf: &Bound<'_, Self>,
        axis: &crate::values::numeric::coords::PySecondaryAxis,
    ) -> PyResult<()> {
        let (sec, roots) = axis.snapshot(slf.py())?;
        Self::update_callback(slf, move |native| {
            let edited = all_families!(map_configs, native.clone(), config => {
                let mut config = config;
                config.native = config.native.secondary_axis(sec).map_err(crate::native_error)?;
                config
            });
            Ok((CallbackSlot::AppendProjection, roots, edited))
        })
    }

    #[pyo3(signature = (axis, panel=None))]
    fn get_secondary_axis(
        &self,
        py: Python<'_>,
        axis: &Bound<'_, PyAny>,
        panel: Option<&crate::values::data::access::PyPanelPath>,
    ) -> PyResult<crate::values::numeric::coords::PySecondaryAxis> {
        let axis_ref = crate::values::numeric::coords::extract_axis_ref(axis)?;
        let native = native_snapshot(self.native.as_ref())?;
        let sec = if let Some(p) = panel {
            all_families!(call_configs, native.as_ref(), config =>
                config.native.get_secondary_axis_in(&p.native, &axis_ref))
        } else {
            all_families!(call_configs, native.as_ref(), config =>
                config.native.get_secondary_axis(&axis_ref).cloned())
        }.map_err(crate::native_error)?;
        Ok(crate::values::numeric::coords::PySecondaryAxis::from_parts(
            sec, callbacks::clone_roots(py, self.roots.for_slot(&CallbackSlot::AppendProjection))?,
        ))
    }

    fn coordinates(
        slf: &Bound<'_, Self>,
        coords: &crate::values::numeric::coords::PyCoordinates,
    ) -> PyResult<()> {
        let (native_coords, roots) = coords.snapshot(slf.py())?;
        Self::update_callback(slf, move |native| {
            let result: PyResult<NativePlot> = map_capability!(All, native.clone(),
                plot => plot.coordinates(native_coords));
            Ok((CallbackSlot::Coordinates, roots, result?))
        })
    }

    fn get_coordinates(
        &self,
        py: Python<'_>,
    ) -> PyResult<crate::values::numeric::coords::PyCoordinates> {
        let native = native_snapshot(self.native.as_ref())?;
        let coords = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_coordinates().clone());
        Ok(crate::values::numeric::coords::PyCoordinates::from_parts(
            coords,
            callbacks::clone_roots(py, self.roots.for_slot(&CallbackSlot::Coordinates))?,
        ))
    }

    #[pyo3(signature = (link, *, name=None))]
    fn add_connector(
        slf: &Bound<'_, Self>,
        link: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        // Snapshot the receiver before element/name conversion can run Python.
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let name = name.map(PyAnyMethods::extract::<String>).transpose()?;
        let element = link
            .extract::<PyRef<'_, PyElement>>()
            .map_err(|_| PyTypeError::new_err("add_connector() expects an Element"))?;
        let (mut native, roots) = element.snapshot(py)?;
        drop(element);
        if let Some(name) = name {
            native = native.name(name).map_err(crate::native_error)?;
        }
        let incoming: PyResult<NativePlot> = all_families!(
            try_map_all,
            expected.as_ref().clone(),
            plot => plot.add_connector(native)
        );
        Self::commit_component(
            slf,
            &expected,
            Arc::new(incoming?),
            ComponentRoots::Placement(PlacementRoots::new(roots, Vec::new(), Vec::new())),
        )
    }

    #[pyo3(signature = (item, *, side=None, gap=None, facet=None, target=None))]
    fn component(
        slf: &Bound<'_, Self>,
        item: &Bound<'_, PyAny>,
        side: Option<&str>,
        gap: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        // Snapshot the receiver before target iteration or item/numeric conversion.
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let gap = gap
            .map(crate::input::numeric_argument::<f64>)
            .transpose()?;
        let target = component_target(facet, target, expected.as_ref())?;
        let input = component_snapshot(py, item)?;
        Self::commit_component_snapshot(slf, &expected, input, side, gap, target)
    }

    #[pyo3(signature = (prepare, *, facet=None, target=None))]
    fn component_placement(
        slf: &Bound<'_, Self>,
        prepare: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        // Snapshot the receiver before placement or target conversion can run Python.
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let placement = prepare.call0()?;
        let target = component_target(facet, target, expected.as_ref())?;
        let input = component_snapshot(py, &placement)?;
        Self::commit_component_snapshot(slf, &expected, input, None, None, target)
    }

    fn get_components<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = native_snapshot(self.native.as_ref())?;
        let views = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_components());
        if views.len() != self.roots.component_count() {
            return Err(PyRuntimeError::new_err(
                "plot component declarations do not match retained callback roots",
            ));
        }
        let mut items = Vec::new();
        items
            .try_reserve(views.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (index, view) in views.into_iter().enumerate() {
            let roots = self.roots.component_roots(index).ok_or_else(|| {
                PyRuntimeError::new_err(
                    "plot component declarations do not match retained callback roots",
                )
            })?;
            let snapshot = ComponentSnapshot::from_view(py, view, roots)?;
            items.push(Py::new(py, PyPlotComponent::from_snapshot(snapshot))?);
        }
        PyTuple::new(py, items)
    }

    fn get_grid_lines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = native_snapshot(self.native.as_ref())?;
        let declarations = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_grid_lines());
        let grid_roots = self
            .roots
            .root
            .components
            .iter()
            .filter_map(ComponentRoots::grid_roots);
        if declarations.len() != grid_roots.clone().count() {
            return Err(PyRuntimeError::new_err(
                "plot gridline declarations do not match retained callback roots",
            ));
        }
        let mut items = Vec::new();
        items
            .try_reserve(declarations.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (declaration, roots) in declarations.iter().zip(grid_roots) {
            items.push(PyGridLines::from_parts(
                declaration.clone(),
                roots.snapshot(py)?,
            ));
        }
        PyTuple::new(py, items)
    }

    #[allow(clippy::too_many_arguments, reason = "overlay coordinate grid parameters")]
    fn coordinate_grid(
        slf: &Bound<'_, Self>,
        coordinates: &crate::values::numeric::coords::PyCoordinates,
        name: Option<String>,
        frame: Option<&str>,
        u_count: usize,
        v_count: usize,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<f32>,
        visible: bool,
    ) -> PyResult<()> {
        let (grid, roots) = crate::values::numeric::coords::build_coordinate_grid(
            slf.py(),
            coordinates,
            name,
            frame,
            u_count,
            v_count,
            color,
            width,
            visible,
        )?;
        Self::update_added_layer_callback(slf, roots, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = config.native.coordinate_grid(grid).map_err(crate::native_error)?;
                config
            }))
        })
    }

    #[allow(clippy::too_many_arguments, reason = "floating axis parameters")]
    #[pyo3(signature = (
        fixed,
        at,
        name=None,
        grid=None,
        extent=None,
        label=None,
        format=None,
        visible=true,
        scale=None,
        reversed=None,
        breaks=None,
        ticks=None,
        generation=None,
        minor_ticks=None,
        tick_side=None,
        label_side=None,
    ))]
    fn floating_axis(
        slf: &Bound<'_, Self>,
        fixed: &str,
        at: f64,
        name: Option<String>,
        grid: Option<String>,
        extent: Option<(f64, f64)>,
        label: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        visible: bool,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<bool>,
        breaks: Option<&Bound<'_, PyAny>>,
        ticks: Option<&Bound<'_, PyAny>>,
        generation: Option<&crate::values::numeric::PyTickGeneration>,
        minor_ticks: Option<&crate::values::numeric::scale::PyMinorTicks>,
        tick_side: Option<&str>,
        label_side: Option<&str>,
    ) -> PyResult<()> {
        let (axis, roots) = crate::values::numeric::coords::build_floating_axis(
            slf.py(),
            fixed,
            at,
            name,
            grid,
            extent,
            label,
            format,
            visible,
            scale,
            reversed,
            breaks,
            ticks,
            generation,
            minor_ticks,
            tick_side,
            label_side,
        )?;
        Self::update_added_layer_callback(slf, roots, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = config.native.floating_axis(axis).map_err(crate::native_error)?;
                config
            }))
        })
    }

    fn unproject_coordinates(
        slf: &Bound<'_, Self>,
        x: f64,
        y: f64,
    ) -> PyResult<crate::values::numeric::coords::PyInverse2D> {
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let result = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            OperationOptions::default(),
            move |_| {
                all_families!(call_configs, native.as_ref(), config =>
                    config.native.unproject_coordinates([x, y]))
            },
        )?;
        Ok(crate::values::numeric::coords::PyInverse2D::from_numeric(
            result,
        ))
    }

    fn scale_group(
        slf: &Bound<'_, Self>,
        members: Vec<PyRef<'_, crate::values::numeric::coords::PyScaleRef>>,
        mode: &str,
    ) -> PyResult<()> {
        let share = core::scales::ScaleShare::parse(mode).map_err(|_| {
            PyValueError::new_err(format!("scale_group mode must be 'full' or 'domain'; got {mode:?}"))
        })?;
        let refs: Vec<_> = members.iter().map(|m| m.native.clone()).collect();
        drop(members);
        Self::update(slf, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = config
                    .native
                    .scale_group_with(share, refs)
                    .map_err(crate::native_error)?;
                config
            }))
        })
    }

    #[pyo3(signature = (reference, unit, *, equivalency=None))]
    fn scale_target_unit(
        slf: &Bound<'_, Self>,
        reference: &crate::values::numeric::coords::PyScaleRef,
        unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<()> {
        let target = unit.map(extract_target).transpose()?;
        if equivalency.is_some()
            && target
                .as_ref()
                .and_then(core::units::UnitTarget::fixed_unit)
                .is_none()
        {
            return Err(PyValueError::new_err(
                "equivalency requires a fixed scale target",
            ));
        }
        let key = &reference.native;
        Self::update(slf, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = match (target, equivalency) {
                    (Some(core::units::UnitTarget::Fixed(unit)), Some(eq)) => {
                        config.native.scale_target_unit_with(key, unit, eq.0)
                    }
                    (Some(target), _) => config.native.scale_target_unit(key, target),
                    (None, _) => config.native.clear_scale_target_unit(key),
                }.map_err(crate::native_error)?;
                config
            }))
        })
    }

    fn get_scale_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_scale_unit(&reference.native))
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnit::from))
    }

    fn get_scale_target_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnitTarget>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_scale_target_unit(&reference.native))
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnitTarget::from))
    }

    fn get_scale_equivalency(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyEquivalency>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_scale_equivalency(&reference.native))
            .map_err(crate::native_error)?;
        Ok(value.map(PyEquivalency))
    }

    fn get_scale_physical_domain(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<crate::values::units::PyPhysicalDomain>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_scale_physical_domain(&reference.native))
            .map_err(crate::native_error)?;
        Ok(value.map(|(domain, unit)| (domain, unit.map(PyUnit::from))))
    }

    fn get_effective_scale_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = all_families!(call_configs, native.as_ref(), config =>
            config.native.get_effective_scale_unit(&reference.native))
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnit))
    }

    fn get_scale(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<(f64, f64)>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.get_scale(&reference.native)))
    }

    fn scale_groups(
        &self,
    ) -> PyResult<Vec<(String, Vec<crate::values::numeric::coords::PyScaleRef>)>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(all_families!(call_configs, native.as_ref(), config =>
            config.native.scale_groups().iter().map(|g| {
                (
                    g.share.as_str().to_owned(),
                    g.members.iter().cloned().map(|m| crate::values::numeric::coords::PyScaleRef { native: m }).collect(),
                )
            }).collect()))
    }

    #[pyo3(signature = (index=None))]
    fn clear_scale_group(slf: &Bound<'_, Self>, index: Option<usize>) -> PyResult<()> {
        Self::update(slf, |native| {
            Ok(all_families!(map_configs, native, config => {
                let mut config = config;
                config.native = match index {
                    Some(i) => config.native.clear_scale_group(i).map_err(crate::native_error)?,
                    None => config.native.clear_scale_groups(),
                };
                config
            }))
        })
    }

    #[pyo3(signature = (values=None, scale=None, *, radius=None, name=None))]
    fn point_size(
        slf: &Bound<'_, Self>,
        values: Option<&Bound<'_, PyAny>>,
        scale: Option<&crate::values::numeric::coords::PySizeScale>,
        radius: Option<&Bound<'_, PyAny>>,
        name: Option<&str>,
    ) -> PyResult<()> {
        if let Some(radius_obj) = radius {
            if values.is_some() || scale.is_some() || name.is_some() {
                return Err(PyTypeError::new_err(
                    "point_size(radius=...) cannot be combined with values, scale, or name",
                ));
            }
            let r: f64 = crate::input::numeric_argument(radius_obj)?;
            let py = slf.py();
            return Self::prepare_input(slf, |native, roots| match native {
                NativePlot::Scatter(config) => input::point_radius(py, config, roots, r)
                    .map(|prepared| PreparedPlot::new(prepared, NativePlot::Scatter)),
                NativePlot::Strip(config) => input::point_radius(py, config, roots, r)
                    .map(|prepared| PreparedPlot::new(prepared, NativePlot::Strip)),
                _ => Err(PyTypeError::new_err(
                    "point_size is only supported on Scatter or Strip",
                )),
            });
        }
        let Some(values) = values else {
            return Err(PyTypeError::new_err(
                "point_size requires either values or radius=",
            ));
        };
        let sc = scale.map_or_else(core::scales::SizeScale::default, |s| s.native.clone());
        let name = name.unwrap_or("");
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::Scatter(config) => input::point_size(config, roots, values, sc, name)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::Scatter)),
            NativePlot::Strip(config) => input::point_size(config, roots, values, sc, name)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::Strip)),
            _ => Err(PyTypeError::new_err(
                "point_size is only supported on Scatter or Strip",
            )),
        })
    }

    fn get_point_radius(&self) -> PyResult<Option<f64>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Scatter(config) => Ok(config.native.get_point_radius()),
            NativePlot::Strip(config) => Ok(config.native.get_point_radius()),
            _ => Err(PyTypeError::new_err(
                "get_point_radius is only supported on Scatter or Strip",
            )),
        }
    }

    fn show_point_size_legend(slf: &Bound<'_, Self>, visible: bool) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::Scatter(config) => Ok(NativePlot::Scatter(
                config.map_native(|plot| plot.show_point_size_legend(visible)),
            )),
            NativePlot::Strip(config) => Ok(NativePlot::Strip(
                config.map_native(|plot| plot.show_point_size_legend(visible)),
            )),
            _ => Err(PyTypeError::new_err(
                "show_point_size_legend is only supported on Scatter or Strip",
            )),
        })
    }

    fn get_show_point_size_legend(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Scatter(config) => Ok(config.native.get_show_point_size_legend()),
            NativePlot::Strip(config) => Ok(config.native.get_show_point_size_legend()),
            _ => Err(PyTypeError::new_err(
                "get_show_point_size_legend is only supported on Scatter or Strip",
            )),
        }
    }

    #[pyo3(signature = (values=None, title=None))]
    fn point_size_legend(
        slf: &Bound<'_, Self>,
        values: Option<&Bound<'_, PyAny>>,
        title: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        enum SampleInput {
            Clear,
            Measured(core::NumericValues),
            Bare(Vec<f64>),
        }
        let samples = match values {
            None => SampleInput::Clear,
            Some(obj) => {
                if let Ok(nv) = obj.extract::<PyRef<'_, crate::values::data::PyNumericValues>>() {
                    SampleInput::Measured(nv.native.clone())
                } else if obj.is_instance_of::<crate::values::data::PyBooleanValues>()
                    || obj.is_instance_of::<pyo3::types::PyString>()
                    || obj.is_instance_of::<pyo3::types::PyBytes>()
                    || obj.is_instance_of::<pyo3::types::PyByteArray>()
                    || obj.is_instance_of::<pyo3::types::PyDict>()
                {
                    return Err(PyTypeError::new_err(
                        "point_size_legend values must be a sequence or 1D iterable of real numbers",
                    ));
                } else {
                    let py = obj.py();
                    let iter = obj.try_iter()?;
                    let mut out = Vec::new();
                    for item in iter {
                        py.check_signals()?;
                        let item = item?;
                        let v: f64 = crate::input::numeric_argument(&item)?;
                        out.try_reserve(1).map_err(|error| {
                            pyo3::exceptions::PyMemoryError::new_err(error.to_string())
                        })?;
                        out.push(v);
                    }
                    SampleInput::Bare(out)
                }
            }
        };
        let title = title.map(values::text_value).transpose()?;
        Self::update(slf, |native| match (native, samples) {
            (NativePlot::Scatter(config), SampleInput::Measured(nv)) => Ok(NativePlot::Scatter(
                config.try_map_native(|plot| plot.point_size_legend(&nv, title))?,
            )),
            (NativePlot::Strip(config), SampleInput::Measured(nv)) => Ok(NativePlot::Strip(
                config.try_map_native(|plot| plot.point_size_legend(&nv, title))?,
            )),
            (NativePlot::Scatter(config), SampleInput::Bare(samples)) => Ok(NativePlot::Scatter(
                config.try_map_native(|plot| plot.point_size_legend(&samples, title))?,
            )),
            (NativePlot::Strip(config), SampleInput::Bare(samples)) => Ok(NativePlot::Strip(
                config.try_map_native(|plot| plot.point_size_legend(&samples, title))?,
            )),
            (NativePlot::Scatter(config), SampleInput::Clear) => {
                Ok(NativePlot::Scatter(config.map_native(|plot| {
                    let plot = plot.clear_point_size_legend_values();
                    match title {
                        Some(text) => plot.point_size_label(text),
                        None => plot,
                    }
                })))
            }
            (NativePlot::Strip(config), SampleInput::Clear) => {
                Ok(NativePlot::Strip(config.map_native(|plot| {
                    let plot = plot.clear_point_size_legend_values();
                    match title {
                        Some(text) => plot.point_size_label(text),
                        None => plot,
                    }
                })))
            }
            _ => Err(PyTypeError::new_err(
                "point_size_legend is only supported on Scatter or Strip",
            )),
        })
    }

    fn clear_point_size_legend_values(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::Scatter(config) => Ok(NativePlot::Scatter(
                config.map_native(core::Plot::clear_point_size_legend_values),
            )),
            NativePlot::Strip(config) => Ok(NativePlot::Strip(
                config.map_native(core::Plot::clear_point_size_legend_values),
            )),
            _ => Err(PyTypeError::new_err(
                "clear_point_size_legend_values is only supported on Scatter or Strip",
            )),
        })
    }

    fn get_point_size_legend_values(&self) -> PyResult<Option<Vec<f64>>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Scatter(config) => Ok(config
                .native
                .get_point_size_legend_values()
                .map(<[f64]>::to_vec)),
            NativePlot::Strip(config) => Ok(config
                .native
                .get_point_size_legend_values()
                .map(<[f64]>::to_vec)),
            _ => Err(PyTypeError::new_err(
                "get_point_size_legend_values is only supported on Scatter or Strip",
            )),
        }
    }

    fn series_key(slf: &Bound<'_, Self>, key: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let key = values::object_model::layer_key(key)?;
            map_kinds!(native, [Scatter, Strip, Line], plot => plot.series_key(key))
        })
    }

    fn get_series_key(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let key = match native.as_ref() {
            NativePlot::Scatter(config) => config.native.get_series_key(),
            NativePlot::Strip(config) => config.native.get_series_key(),
            NativePlot::Line(config) => config.native.get_series_key(),
            _ => return Err(PyTypeError::new_err("series_key requires Scatter, Strip or Line")),
        };
        values::object_model::layer_key_object(py, key)
    }

    fn get_alt_text(&self) -> PyResult<Option<values::PyText>> {
        let native = native_snapshot(self.native.as_ref())?;
        read_text!(All, native.as_ref(), get_alt_text)
    }

    fn alt_text(slf: &Bound<'_, Self>, text: &Bound<'_, PyAny>) -> PyResult<()> {
        let text = values::text_value(text)?;
        Self::update(slf, |native| {
            map_capability!(All, native, plot => plot.alt_text(text))
        })
    }

    fn get_point_size_label(&self) -> PyResult<Option<values::PyText>> {
        let native = native_snapshot(self.native.as_ref())?;
        read_text!(native.as_ref(), [Scatter, Strip], get_point_size_label)
    }

    fn point_size_label(slf: &Bound<'_, Self>, label: &Bound<'_, PyAny>) -> PyResult<()> {
        let label = values::text_value(label)?;
        Self::update(slf, |native| match native {
            NativePlot::Scatter(config) => {
                Ok(NativePlot::Scatter(config.map_native(|plot| plot.point_size_label(label))))
            }
            NativePlot::Strip(config) => {
                Ok(NativePlot::Strip(config.map_native(|plot| plot.point_size_label(label))))
            }
            _ => Err(PyTypeError::new_err("point_size_label is only supported on Scatter or Strip")),
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "supports fixed, numeric, categories, literal colors, or multi-component ColorChannel"
    )]
    #[pyo3(signature = (fixed=None, numeric=None, categories=None, colors=None, components=None, scale=None, unit=None, units=None, name=""))]
    fn point_color(
        slf: &Bound<'_, Self>,
        fixed: Option<&Bound<'_, PyAny>>,
        numeric: Option<&Bound<'_, PyAny>>,
        categories: Option<&Bound<'_, PyAny>>,
        colors: Option<&Bound<'_, PyAny>>,
        components: Option<&Bound<'_, PyAny>>,
        scale: Option<PyRef<'_, crate::values::color_scales::PyComponentColorScale>>,
        unit: Option<&Bound<'_,PyAny>>,
        units: Option<Vec<Option<Bound<'_,PyAny>>>>,
        name: &str,
    ) -> PyResult<()> {
        if unit.is_some() && numeric.is_none() || units.is_some() && components.is_none() {
            return Err(PyTypeError::new_err("unit requires numeric=; units requires components="));
        }
        let unit=unit.map(extract_unit).transpose()?;
        let units=crate::values::units::component_units(units)?;
        let count = usize::from(fixed.is_some())
            + usize::from(numeric.is_some())
            + usize::from(categories.is_some())
            + usize::from(colors.is_some())
            + usize::from(components.is_some());
        if count != 1 {
            return Err(PyTypeError::new_err(
                "point_color requires exactly one of fixed color, numeric=, categories=, colors=, or components=",
            ));
        }
        let py = slf.py();
        if let Some(c) = fixed {
            let channel = core::scales::ColorChannel::fixed(values::color_scales::extract_color_any(c)?);
            return Self::update_callback(slf, move |native| match native {
                NativePlot::Scatter(config) => Ok((
                    CallbackSlot::PointColor,
                    Vec::new(),
                    NativePlot::Scatter(config.clone().map_native(|plot| plot.point_color(channel))),
                )),
                NativePlot::Strip(config) => Ok((
                    CallbackSlot::PointColor,
                    Vec::new(),
                    NativePlot::Strip(config.clone().map_native(|plot| plot.point_color(channel))),
                )),
                _ => Err(PyTypeError::new_err(
                    "point_color is only supported on Scatter or Strip",
                )),
            });
        }
        if let Some(cols) = colors {
            if cols.is_instance_of::<PyString>() || cols.is_instance_of::<pyo3::types::PyBytes>() {
                return Err(PyTypeError::new_err(
                    "point_color colors= expects a sequence of colors, not str or bytes",
                ));
            }
            let parsed: Vec<core::Color> = cols
                .try_iter()?
                .map(|item| values::color_scales::extract_color_any(&item?))
                .collect::<PyResult<_>>()?;
            let channel = core::scales::ColorChannel::literal(parsed);
            return Self::update_callback(slf, move |native| {
                let edited = map_kinds!(native.clone(), [Scatter, Strip], plot => plot.point_color(channel))?;
                Ok((CallbackSlot::PointColor, Vec::new(), edited))
            });
        }
        Self::prepare_input_with_callback(slf, CallbackSlot::PointColor, |native, roots| {
            macro_rules! bind_point_color {
                ($config:expr, $variant:path) => {{
                    if let Some(comps) = components {
                        let Some(sc) = scale else {
                            return Err(PyTypeError::new_err(
                                "point_color(components=...) requires scale=ComponentColorScale",
                            ));
                        };
                        let (sc_native, sc_roots) = sc.snapshot(py)?;
                        drop(sc);
                        if comps.is_instance_of::<pyo3::types::PyString>()
                            || comps.is_instance_of::<pyo3::types::PyBytes>()
                        {
                            return Err(PyTypeError::new_err(
                                "point_color components must be a sequence of column selectors or numeric vectors, not str or bytes",
                            ));
                        }
                        let items: Vec<Bound<'_, PyAny>> =
                            comps.try_iter()?.collect::<PyResult<Vec<_>>>()?;
                        let prepared = input::point_color_components(
                            $config, roots, &items, sc_native, units, py,
                        )?;
                        Ok((PreparedPlot::new(prepared, $variant), sc_roots))
                    } else if let Some(num) = numeric {
                        let prepared = input::point_color_numeric($config, roots, num, unit, name)?;
                        Ok((PreparedPlot::new(prepared, $variant), Vec::new()))
                    } else {
                        let cats = categories.expect("categories present");
                        let prepared = input::point_color_categorical($config, roots, cats, name)?;
                        Ok((PreparedPlot::new(prepared, $variant), Vec::new()))
                    }
                }};
            }
            match native {
                NativePlot::Scatter(config) => bind_point_color!(config, NativePlot::Scatter),
                NativePlot::Strip(config) => bind_point_color!(config, NativePlot::Strip),
                _ => Err(PyTypeError::new_err(
                    "point_color is only supported on Scatter or Strip",
                )),
            }
        })
    }

    fn line_width(
        slf: &Bound<'_, Self>,
        values: &Bound<'_, PyAny>,
        scale: Option<&crate::values::numeric::coords::PyWidthScale>,
        name: &str,
    ) -> PyResult<()> {
        let sc = scale.map_or_else(core::scales::WidthScale::default, |s| s.native.clone());
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::Line(config) => input::line_width(config, roots, values, sc, name)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::Line)),
            _ => Err(PyTypeError::new_err(
                "line_width is only supported on Line",
            )),
        })
    }

    fn line_width_legend(slf: &Bound<'_, Self>, visible: bool) -> PyResult<()> {
        Self::update(slf, |native| match native {
            NativePlot::Line(config) => {
                Ok(NativePlot::Line(config.map_native(|plot| plot.line_width_legend(visible))))
            }
            _ => Err(PyTypeError::new_err("line_width_legend is only supported on Line")),
        })
    }

    fn get_line_width_label(&self) -> PyResult<Option<values::PyText>> {
        let native = native_snapshot(self.native.as_ref())?;
        read_text!(Line, native.as_ref(), get_line_width_label)
    }

    fn line_width_label(slf: &Bound<'_, Self>, label: &Bound<'_, PyAny>) -> PyResult<()> {
        let label = values::text_value(label)?;
        Self::update(slf, |native| match native {
            NativePlot::Line(config) => {
                Ok(NativePlot::Line(config.map_native(|plot| plot.line_width_label(label))))
            }
            _ => Err(PyTypeError::new_err("line_width_label is only supported on Line")),
        })
    }

    fn layout(
        slf: &Bound<'_, Self>,
        layout: &str,
        diagonal: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let layout = match layout {
            "cartesian" if diagonal.is(unset) => core::plots::HeatmapLayout::Cartesian,
            "cartesian" => return Err(PyTypeError::new_err(
                "cartesian layout does not accept diagonal",
            )),
            "lower_triangle" => core::plots::HeatmapLayout::LowerTriangle { diagonal: diagonal.extract()? },
            "upper_triangle" => core::plots::HeatmapLayout::UpperTriangle { diagonal: diagonal.extract()? },
            _ => return Err(PyValueError::new_err("invalid heatmap layout")),
        };
        Self::update(slf, |native| {
            map_capability!(Heatmap, native, plot => plot.layout(layout))
        })
    }

    fn heatmap_null_row_annotation(
        slf: &Bound<'_, Self>,
        row_label: &Bound<'_, PyAny>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let annotation = if let Ok(note) = row_label.extract::<PyRef<'_, values::text_owners::PyHeatmapNullRowAnnotation>>() {
            annotations::require_no_extra_text(text, style, layout, unset)?;
            note.native.clone()
        } else {
            let text = values::text_intent(text, style, layout, unset)?.native;
            core::plots::HeatmapNullRowAnnotation::new(row_label.extract::<String>()?, text)
                .map_err(crate::native_error)?
        };
        Self::update(slf, |native| {
            map_capability!(Heatmap, native, plot => plot.heatmap_null_row_annotation(annotation))
        })
    }

    fn waterfall_base(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        if !value.is_instance_of::<pyo3::types::PyBool>()
            && (value.is_instance_of::<pyo3::types::PyFloat>()
                || value.is_instance_of::<pyo3::types::PyInt>())
        {
            let scalar: f64 = value.extract()?;
            return Self::update(slf, |native| {
                map_capability!(Waterfall, native, plot => plot.base(scalar))
            });
        }
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::Waterfall(config) => input::waterfall_base(config, roots, value)
                .map(|prepared| PreparedPlot::new(prepared, NativePlot::Waterfall)),
            _ => Err(PyTypeError::new_err(
                "base() is only supported on Waterfall",
            )),
        })
    }

    fn get_connectors(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Waterfall(config) => Ok(config.native.get_connectors()),
            NativePlot::StageFunnel(config) => Ok(config.native.get_connectors()),
            _ => Err(PyTypeError::new_err(
                "get_connectors() requires a Waterfall or StageFunnel plot",
            )),
        }
    }

    fn get_terminal_total(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Waterfall(config) => Ok(config.native.get_terminal_total()),
            _ => Err(PyTypeError::new_err(
                "get_terminal_total() requires a Waterfall plot",
            )),
        }
    }

    fn get_direction_cues(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Waterfall(config) => Ok(config.native.get_direction_cues()),
            _ => Err(PyTypeError::new_err(
                "get_direction_cues() requires a Waterfall plot",
            )),
        }
    }

    fn total_labels(
        slf: &Bound<'_, Self>,
        base: &Bound<'_, PyAny>,
        terminal: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let labels = if let Ok(labels) = base.extract::<PyRef<'_, values::text_owners::PyWaterfallLabels>>() {
            if !terminal.is(unset) {
                return Err(PyTypeError::new_err("WaterfallLabels already supplies both labels"));
            }
            labels.native.clone()
        } else {
            core::plots::WaterfallLabels::new(values::text_value(base)?, values::text_value(terminal)?)
                .map_err(crate::native_error)?
        };
        Self::update(slf, |native| {
            map_capability!(Waterfall, native, plot => plot.total_labels(labels))
        })
    }

    #[pyo3(signature = (length, *, unit=None, anchor="bottom_left", axis="x", facet=None, target=None))]
    fn scale_bar(
        slf: &Bound<'_, Self>,
        length: &Bound<'_, PyAny>,
        unit: Option<&Bound<'_, PyAny>>,
        anchor: &str,
        axis: &str,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let (length, options) = annotations::scale_bar(
                length, unit, anchor, axis, facet, target,
                |selection| select_panel_target(&native, selection),
            )?;
            numeric_kinds!(NumericX, try_map_kinds, native, plot => plot.scale_bar_with(length, options))
        })
    }

    #[allow(clippy::too_many_arguments, reason = "scientific guide geometry, styling and facet targeting")]
    fn guide_horizontal(
        slf: &Bound<'_, Self>,
        y: &Bound<'_, PyAny>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::horizontal(
                    y, color, width, pattern, alpha, range_effect, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(clippy::too_many_arguments, reason = "scientific guide geometry, styling and facet targeting")]
    fn guide_vertical(
        slf: &Bound<'_, Self>,
        x: &Bound<'_, PyAny>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::vertical(
                    x, color, width, pattern, alpha, range_effect, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(clippy::too_many_arguments, reason = "scientific endpoints and independent visual overrides")]
    fn guide_segment(
        slf: &Bound<'_, Self>,
        x_start: &Bound<'_, PyAny>,
        y_start: &Bound<'_, PyAny>,
        x_end: &Bound<'_, PyAny>,
        y_end: &Bound<'_, PyAny>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::segment(
                    x_start, y_start, x_end, y_end, color, width, pattern, alpha, range_effect,
                    facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(clippy::too_many_arguments, reason = "infinite reference line definition, space, styling and facet targeting")]
    fn guide_line(
        slf: &Bound<'_, Self>,
        anchor: &Bound<'_, PyAny>,
        second: Option<&Bound<'_, PyAny>>,
        slope: Option<&Bound<'_, PyAny>>,
        direction: Option<&Bound<'_, PyAny>>,
        space: Option<&Bound<'_, PyAny>>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::line(
                    anchor, second, slope, direction, space, color, width, pattern, alpha,
                    range_effect, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(clippy::too_many_arguments, reason = "shaded reference band geometry, styling and facet targeting")]
    fn guide_x_band(
        slf: &Bound<'_, Self>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        fill: Option<&Bound<'_, PyAny>>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::x_band(
                    lower, upper, fill, color, width, pattern, alpha, range_effect, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(clippy::too_many_arguments, reason = "shaded reference band geometry, styling and facet targeting")]
    fn guide_y_band(
        slf: &Bound<'_, Self>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        fill: Option<&Bound<'_, PyAny>>,
        color: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::y_band(
                    lower, upper, fill, color, width, pattern, alpha, range_effect, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            append_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "positional text instructions and independent facet targeting"
    )]
    fn text_annotation(
        slf: &Bound<'_, Self>,
        position: &Bound<'_, PyAny>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let annotation = {
                let current = &native;
                annotations::annotation(
                    position, text, style, layout, unset, facet, target,
                    |selection| select_panel_target(current, selection),
                )?
            };
            try_map_capability!(TextAnnotation, native, plot =>
                annotation.validate_target(&plot).map(|()| plot.text_annotation(annotation)))
        })
    }

    #[staticmethod]
    #[pyo3(signature = (*, rows))]
    fn table(py: Python<'_>, rows: &Bound<'_, PyAny>) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let native = crate::input::table_rows(rows)?.default_theme(default_theme);
        let config = input::Config {
            native,
            origin: input::Origin::Core,
        };
        Ok(Self {
            native: Some(Arc::new(NativePlot::Table(config))),
            roots: PlotRoots::default(),
            inputs: input::InputRoots::default(),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (data, columns=None))]
    fn table_columns(
        py: Python<'_>,
        data: &Bound<'_, PyAny>,
        columns: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let prepared = crate::input::table_columns(py, data, columns)?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Table),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (rows, columns))]
    fn table_empty(
        py: Python<'_>,
        rows: &Bound<'_, PyAny>,
        columns: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let rows = crate::input::numeric_argument::<usize>(rows)?;
        let columns = crate::input::numeric_argument::<usize>(columns)?;
        let native = core::Plot::table_empty(rows, columns)
            .map_err(crate::native_error)?
            .default_theme(default_theme);
        let config = input::Config {
            native,
            origin: input::Origin::Core,
        };
        Ok(Self {
            native: Some(Arc::new(NativePlot::Table(config))),
            roots: PlotRoots::default(),
            inputs: input::InputRoots::default(),
        })
    }

    fn table_shape(&self) -> PyResult<(usize, usize)> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config.native.table_shape()),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn cell(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        column: &Bound<'_, PyAny>,
    ) -> PyResult<crate::values::table::PyCell> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row = crate::input::numeric_argument::<usize>(row)?;
        let column = crate::input::numeric_argument::<usize>(column)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(crate::values::table::PyCell::from_native(
                config.native.cell(row, column).map_err(crate::native_error)?,
            )),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (row, column, cell))]
    fn set_cell(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        column: &Bound<'_, PyAny>,
        cell: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let row = crate::input::numeric_argument::<usize>(row)?;
            let column = crate::input::numeric_argument::<usize>(column)?;
            let cell = crate::values::table::cell_from_python(cell)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .set_cell(row, column, cell)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    #[pyo3(signature = (row, column, value))]
    fn set_cell_value(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        column: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let row = crate::input::numeric_argument::<usize>(row)?;
            let column = crate::input::numeric_argument::<usize>(column)?;
            let value = crate::values::table::cell_value_from_python(value)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .set_cell_value(row, column, value)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn column_headers(slf: &Bound<'_, Self>, cells: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let cells = crate::values::table::cells_from_python(cells, "column headers")?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .column_headers(cells)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn row_headers(slf: &Bound<'_, Self>, cells: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let cells = crate::values::table::cells_from_python(cells, "row headers")?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .row_headers(cells)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    #[pyo3(signature = (column, cell))]
    fn set_column_header(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
        cell: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let column = crate::input::numeric_argument::<usize>(column)?;
            let cell = crate::values::table::cell_from_python(cell)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .set_column_header(column, cell)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    #[pyo3(signature = (row, cell))]
    fn set_row_header(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        cell: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let row = crate::input::numeric_argument::<usize>(row)?;
            let cell = crate::values::table::cell_from_python(cell)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .set_row_header(row, cell)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn column_header(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
    ) -> PyResult<crate::values::table::PyCell> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let column = crate::input::numeric_argument::<usize>(column)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(crate::values::table::PyCell::from_native(
                config
                    .native
                    .column_header(column)
                    .map_err(crate::native_error)?,
            )),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn row_header(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
    ) -> PyResult<crate::values::table::PyCell> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row = crate::input::numeric_argument::<usize>(row)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(crate::values::table::PyCell::from_native(
                config
                    .native
                    .row_header(row)
                    .map_err(crate::native_error)?,
            )),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn table_field(
        slf: &Bound<'_, Self>,
        slot: &Bound<'_, PyAny>,
    ) -> PyResult<Option<crate::values::table::PyTableField>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let slot = crate::input::numeric_argument::<usize>(slot)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .table_field(slot)
                .map_err(crate::native_error)?
                .map(crate::values::table::PyTableField::from_native)),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn column_key(slf: &Bound<'_, Self>, slot: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let slot = crate::input::numeric_argument::<usize>(slot)?;
        let key = match native.as_ref() {
            NativePlot::Table(config) => config
                .native
                .column_key(slot)
                .map_err(crate::native_error)?,
            _ => {
                return Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                ))
            }
        };
        crate::values::data::key_object(slf.py(), &key)
    }

    fn row_slot(slf: &Bound<'_, Self>, row_id: &Bound<'_, PyAny>) -> PyResult<usize> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row_id = crate::input::numeric_argument::<usize>(row_id)?;
        match native.as_ref() {
            NativePlot::Table(config) => config
                .native
                .row_slot(row_id)
                .map_err(crate::native_error),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn get_source_rows(&self, py: Python<'_>) -> PyResult<Option<Py<PyTuple>>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_source_rows()
                .map_err(crate::native_error)?
                .map(|rows| PyTuple::new(py, rows.iter()).map(Bound::unbind))
                .transpose()?),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn cell_by_key(
        slf: &Bound<'_, Self>,
        row_id: &Bound<'_, PyAny>,
        column_key: &Bound<'_, PyAny>,
    ) -> PyResult<crate::values::table::PyCell> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row_id = crate::input::numeric_argument::<usize>(row_id)?;
        let column_key = crate::values::data::capture_key(column_key)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(crate::values::table::PyCell::from_native(
                config
                    .native
                    .cell_by_key(row_id, column_key)
                    .map_err(crate::native_error)?,
            )),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (column, size))]
    fn column_track(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
        size: &values::PyTrackSize,
    ) -> PyResult<()> {
        let size = size.native;
        Self::update(slf, |native| {
            let column = crate::input::numeric_argument::<usize>(column)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .column_track(column, size)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_column_track(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
    ) -> PyResult<Option<values::PyTrackSize>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let column = crate::input::numeric_argument::<usize>(column)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_column_track(column)
                .map(|native| values::PyTrackSize { native })),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (row, size))]
    fn row_track(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        size: &values::PyTrackSize,
    ) -> PyResult<()> {
        let size = size.native;
        Self::update(slf, |native| {
            let row = crate::input::numeric_argument::<usize>(row)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .row_track(row, size)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_row_track(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
    ) -> PyResult<Option<values::PyTrackSize>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row = crate::input::numeric_argument::<usize>(row)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_row_track(row)
                .map(|native| values::PyTrackSize { native })),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (style))]
    fn table_style(slf: &Bound<'_, Self>, style: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let style = crate::values::table::style_from_python(style)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .table_style(style)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_table_style(&self) -> PyResult<Option<values::table::PyCellStyle>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_table_style()
                .cloned()
                .map(values::table::PyCellStyle::from_native)),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (row, style))]
    fn row_style(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let row = crate::input::numeric_argument::<usize>(row)?;
            let style = crate::values::table::style_from_python(style)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .row_style(row, style)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_row_style(
        slf: &Bound<'_, Self>,
        row: &Bound<'_, PyAny>,
    ) -> PyResult<Option<values::table::PyCellStyle>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let row = crate::input::numeric_argument::<usize>(row)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_row_style(row)
                .cloned()
                .map(values::table::PyCellStyle::from_native)),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (column, style))]
    fn column_style(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let column = crate::input::numeric_argument::<usize>(column)?;
            let style = crate::values::table::style_from_python(style)?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .column_style(column, style)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_column_style(
        slf: &Bound<'_, Self>,
        column: &Bound<'_, PyAny>,
    ) -> PyResult<Option<values::table::PyCellStyle>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let column = crate::input::numeric_argument::<usize>(column)?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_column_style(column)
                .cloned()
                .map(values::table::PyCellStyle::from_native)),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature = (path, axis, positions))]
    fn align_columns(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        axis: &Bound<'_, PyAny>,
        positions: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let panel = values::data::access::panel_selector(path)?;
            let axis = values::numeric::coords::extract_axis_ref(axis)?;
            let entries = input::entries(positions, "table column positions")?;
            let positions = entries
                .iter()
                .map(values::data::capture_axis_bound)
                .collect::<PyResult<Vec<_>>>()?;
            match native {
                NativePlot::Table(mut config) => {
                    config.native = config
                        .native
                        .align_columns(panel, axis, positions)
                        .map_err(crate::native_error)?;
                    Ok(NativePlot::Table(config))
                }
                _ => Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                )),
            }
        })
    }

    fn get_column_alignment(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let alignment = match native.as_ref() {
            NativePlot::Table(config) => config.native.get_column_alignment(),
            _ => {
                return Err(PyTypeError::new_err(
                    "this exact plot family does not support table operations",
                ))
            }
        };
        let Some((panel, axis, positions)) = alignment else {
            return Ok(None);
        };
        let positions = positions
            .iter()
            .map(|value| values::data::axis_value_object(py, value))
            .collect::<PyResult<Vec<_>>>()?;
        let positions = PyTuple::new(py, positions)?;
        let panel = Py::new(
            py,
            values::data::access::PyPanelPath {
                native: panel.clone(),
            },
        )?;
        let axis = Py::new(
            py,
            values::numeric::coords::PyAxisRef {
                native: axis.clone(),
            },
        )?;
        let result = PyTuple::new(
            py,
            [
                panel.into_any(),
                axis.into_any(),
                positions.into_any().unbind(),
            ],
        )?;
        Ok(Some(result.into_any().unbind()))
    }

    fn column_position_reference(slf: &Bound<'_, Self>, unit: &Bound<'_, PyAny>) -> PyResult<()> {
        let unit = extract_unit(unit)?;
        Self::update(slf, move |native| match native {
            NativePlot::Table(mut config) => {
                config.native = config
                    .native
                    .column_position_reference(unit)
                    .map_err(crate::native_error)?;
                Ok(NativePlot::Table(config))
            }
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        })
    }

    fn get_column_position_references<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Table(config) => config
                .native
                .get_column_position_references()
                .map(|units| PyTuple::new(py, units.iter().map(PyUnit::from)))
                .transpose(),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    fn column_position_unit(slf: &Bound<'_, Self>, unit: &Bound<'_, PyAny>) -> PyResult<()> {
        let unit = if let Ok(py_unit) = unit.cast::<PyUnit>() {
            py_unit.get().0.expression().to_owned()
        } else if let Ok(text) = unit.extract::<String>() {
            text
        } else {
            return Err(PyTypeError::new_err(
                "column_position_unit expects Unit or str",
            ));
        };
        Self::update(slf, move |native| match native {
            NativePlot::Table(mut config) => {
                config.native = config
                    .native
                    .column_position_unit(unit)
                    .map_err(crate::native_error)?;
                Ok(NativePlot::Table(config))
            }
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        })
    }

    fn get_column_position_unit(&self) -> PyResult<Option<String>> {
        let native = native_snapshot(self.native.as_ref())?;
        match native.as_ref() {
            NativePlot::Table(config) => Ok(config
                .native
                .get_column_position_unit()
                .map(str::to_owned)),
            _ => Err(PyTypeError::new_err(
                "this exact plot family does not support table operations",
            )),
        }
    }

    #[pyo3(signature=(*,scope="full",cancel=None))]
    fn get_recipe(slf:&Bound<'_,Self>,scope:&str,cancel:Option<PyRef<'_,PyCancelToken>>)->PyResult<crate::recipe::PyRecipe> {
        let scope=crate::recipe::plot_scope(scope)?;
        let (native,pins)=slf.try_borrow()?.snapshot(slf.py())?;
        let declaration=callbacks::with_operation(slf.py(),pins,None,operation::options(cancel),move |operation|{
            all_families!(call_configs,native.as_ref(),config=>config.native.get_recipe_with_scope_and_operation(scope,operation))
        })?;
        crate::recipe::PyRecipe::extracted(slf.py(),declaration)
    }

    #[pyo3(signature=(path,*,scope="full",cancel=None))]
    fn recipe(slf:&Bound<'_,Self>,path:&Bound<'_,PyAny>,scope:&str,cancel:Option<PyRef<'_,PyCancelToken>>)->PyResult<crate::recipe::PyRecipe> {
        let scope=crate::recipe::plot_scope(scope)?;
        let (native,pins)=slf.try_borrow()?.snapshot(slf.py())?;
        let path=path.extract::<std::path::PathBuf>()?;
        let declaration=callbacks::with_operation(slf.py(),pins,None,operation::options(cancel),move |operation|{
            all_families!(call_configs,native.as_ref(),config=>config.native.recipe_with_scope_and_operation(&path,scope,operation))
        })?;
        crate::recipe::PyRecipe::extracted(slf.py(),declaration)
    }

    #[pyo3(signature=(source,*,cancel=None))]
    fn apply_style(slf: &Bound<'_,Self>, source: &Bound<'_,PyAny>, cancel: Option<PyRef<'_,PyCancelToken>>) -> PyResult<()> {
        let (expected,pins)=slf.try_borrow()?.snapshot(slf.py())?;
        let source=crate::recipe::StyleArgument::parse(source)?;
        let snapshot=Arc::clone(&expected);
        let prepared=callbacks::with_operation(slf.py(),pins,None,operation::options(cancel),move |operation|{
            Ok(all_families!(map_configs,snapshot.as_ref().clone(),config=>{
                let mut config=config;
                config.native=config.native.apply_style_with_operation(source.source(),operation)?;
                config
            }))
        })?;
        let retired={
            let mut owner=slf.try_borrow_mut()?;
            let current=native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current,&expected){
                return Err(PyRuntimeError::new_err("plot changed during style preparation; the stale edit was not committed"));
            }
            let mut retired_roots = Vec::new();
            let mut legend = Vec::new();
            owner.roots.retire_styled_guides(
                &core::layout::PanelPath::root(),
                &|path| expected.mounted_guides(path).zip(prepared.mounted_guides(path)),
                &mut legend,
                &mut retired_roots,
            );
            (owner.native.replace(Arc::new(prepared)), retired_roots, legend)
        };
        drop(retired);
        Ok(())
    }

    #[pyo3(signature = (*, cancel = None))]
    fn preflight(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        Self::with_snapshot(slf, operation::options(cancel), |native, options| all_families!(call_configs, native, config => config.native.preflight_with_operation(options)))
    }

    #[pyo3(signature = (*, cancel = None))]
    fn layout_report(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::layout_report::PyLayoutReport> {
        let native = Self::with_snapshot(slf, operation::options(cancel), |native, options| all_families!(call_configs, native, config => config.native.layout_report_with_operation(options)))?;
        Ok(values::layout_report::PyLayoutReport { native })
    }

    #[pyo3(signature = (*, cancel = None))]
    fn render(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let out = Self::with_snapshot(slf, operation::options(cancel), |native, options| all_families!(call_configs, native, config => config.native.render_with_operation(options)))?;
        let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, &out)?;
        Ok(PyOutput::with_roots(out, out_roots))
    }

    #[pyo3(signature = (*, cancel=None))]
    fn render_with_results(
        slf: &Bound<'_, Self>, cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::results::PyRenderWithResults> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let native = Self::with_snapshot(slf, operation::options(cancel), |native, options| all_families!(call_configs, native, config => config.native.render_with_results_with_operation(options)))?;
        let out_roots =
            callbacks::retain_frozen_projection_roots(py, out_roots, native.output())?;
        Ok(values::results::PyRenderWithResults::with_roots(native, out_roots))
    }

    #[pyo3(signature = (*, panel=None, group=None, cancel=None))]
    fn stat_result(
        slf: &Bound<'_, Self>, panel: Option<&values::data::access::PyPanelPath>,
        group: Option<&values::data::access::PyGroupKey>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Py<PyAny>> {
        use core::stats::ScientificResult;
        let panel = panel.map_or_else(core::layout::PanelPath::root, |panel| panel.native.clone());
        let group = group.map(|group| group.native.clone());
        let result = Self::with_snapshot(slf, operation::options(cancel), move |native, options| {
            match native {
                NativePlot::Density(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Density),
                NativePlot::Marginal(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Density),
                NativePlot::MappedMarginal(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Density),
                NativePlot::Matrix(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Density),
                NativePlot::MappedMatrix(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Density),
                NativePlot::Indicator(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Indicator),
                NativePlot::Drawing(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::Histogram(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Histogram),
                NativePlot::Ecdf(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Ecdf),
                NativePlot::Horizon(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Horizon),
                NativePlot::PartialDependence(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::PartialDependence),
                NativePlot::Stackplot(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stackplot),
                NativePlot::Euler(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Euler),
                NativePlot::Upset(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Upset),
                NativePlot::CalendarHeatmap(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Calendar),
                NativePlot::SummaryLine(config) => match group {
                    Some(group) => config.native.stat_result_group_with_operation(&panel, &group, options),
                    None => config.native.stat_result_in_with_operation(&panel, options),
                }.map(ScientificResult::Stat),
                NativePlot::Qq(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::ProbabilityPlot),
                NativePlot::Regression(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Fit),
                NativePlot::Bar(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::HorizontalBar(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::StackedBar(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::StackedHorizontalBar(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::Interaction(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::Waffle(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Waffle),
                NativePlot::Waterfall(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::StageFunnel(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::StageFunnel),
                NativePlot::Boxplot(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Box),
                NativePlot::Boxenplot(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::LetterValues),
                NativePlot::Violin(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Profiles),
                NativePlot::Ridgeline(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Profiles),
                NativePlot::Raincloud(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Raincloud),
                NativePlot::PointInterval(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::Forest(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                NativePlot::Coefficient(config) if group.is_none() => config.native.stat_result_in_with_operation(&panel, options).map(ScientificResult::Stat),
                _ => Err(core::Error::Data("this exact plot family does not produce the selected scientific result".into())),
            }
        })?;
        values::results::result_object(slf.py(), &result)
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced", region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(clippy::too_many_arguments, reason = "explicit device and operation keywords are public")]
    fn png(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] dpi: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] scale: Option<f64>,
        compression: &str,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(slf.as_any(), path, crate::output::region::format_frame(crate::output::png_format(dpi, width, height, scale, compression)?, region, pad, transparent, matte)?, operation::options(cancel))
    }

    #[pyo3(signature = (path, *, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    fn png_preview(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(slf.as_any(), path, crate::output::region::format_frame(lichtung_plot::output::Format::png().sizing(lichtung_plot::output::PngSizing::Source), region, pad, transparent, matte)?, operation::options(cancel))
    }

    fn bar_width(slf: &Bound<'_, Self>, unit: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let (width, roots) = input::bar_controls::from_roots_width(roots, slf.py(), unit, value)?;
            let native = map_kinds!(native.clone(), [Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Ohlc],
                plot => plot.bar_width(width))?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn clear_bar_width(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let roots = roots.stage(slf.py())?;
            let native = map_kinds!(native.clone(), [Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Ohlc],
                plot => plot.clear_bar_width())?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn get_bar_width(&self) -> PyResult<Option<crate::values::bar::PyMarkWidth>> {
        let native = native_snapshot(self.native.as_ref())?;
        let width = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_bar_width().cloned(),
            NativePlot::HorizontalBar(config) => config.native.get_bar_width().cloned(),
            NativePlot::StackedBar(config) => config.native.get_bar_width().cloned(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_bar_width().cloned(),
            NativePlot::Ohlc(config) => config.native.get_bar_width().cloned(),
            _ => return Err(PyTypeError::new_err("this family has no bar width")),
        };
        Ok(width.map(|native| crate::values::bar::PyMarkWidth { native }))
    }

    #[pyo3(signature = (labels=None, *, value=None, anchor=None, text=None, padding=None, layout=None, color=None, alpha=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors Python Bar.bar_labels keyword surface"
    )]
    fn bar_labels(
        slf: &Bound<'_, Self>,
        labels: Option<&Bound<'_, PyAny>>,
        value: Option<&Bound<'_, PyAny>>,
        anchor: Option<&Bound<'_, PyAny>>,
        text: Option<&Bound<'_, PyAny>>,
        padding: Option<&Bound<'_, PyAny>>,
        layout: Option<&Bound<'_, PyAny>>,
        color: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let (spec, roots) = input::bar_controls::from_roots_bar_labels(
                roots,
                slf.py(),
                labels,
                value,
                anchor,
                text,
                padding,
                layout,
                color,
                alpha,
            )?;
            let native = map_kinds!(
                native.clone(),
                [Bar, HorizontalBar, StackedBar, StackedHorizontalBar],
                plot => plot.bar_labels(spec)
            )?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn clear_bar_labels(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let roots = roots.stage(slf.py())?;
            let native = map_kinds!(
                native.clone(),
                [Bar, HorizontalBar, StackedBar, StackedHorizontalBar],
                plot => plot.clear_bar_labels()
            )?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn get_bar_labels(&self) -> PyResult<Option<crate::values::bar::PyBarLabels>> {
        let native = native_snapshot(self.native.as_ref())?;
        let labels = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_bar_labels().cloned(),
            NativePlot::HorizontalBar(config) => config.native.get_bar_labels().cloned(),
            NativePlot::StackedBar(config) => config.native.get_bar_labels().cloned(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_bar_labels().cloned(),
            _ => return Err(PyTypeError::new_err("this family has no bar labels")),
        };
        Ok(labels.map(|native| crate::values::bar::PyBarLabels { native }))
    }

    fn bar_label_format(slf: &Bound<'_, Self>, format: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        Self::numeric_format(slf, format, "bar_label", None, None)
    }

    fn baseline(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let (baseline, roots) = input::bar_controls::from_roots_baseline(roots, slf.py(), value)?;
            let native = map_kinds!(native.clone(), [Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Stairs, Stem, Horizon, Area],
                plot => plot.baseline(baseline))?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn clear_baseline(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let roots = roots.stage(slf.py())?;
            let native = map_kinds!(native.clone(), [Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Stairs, Stem, Horizon, Area],
                plot => plot.clear_baseline())?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn get_baseline(&self) -> PyResult<Option<crate::values::bar::PyBaseline>> {
        let native = native_snapshot(self.native.as_ref())?;
        let baseline = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_baseline().cloned(),
            NativePlot::HorizontalBar(config) => config.native.get_baseline().cloned(),
            NativePlot::StackedBar(config) => config.native.get_baseline().cloned(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_baseline().cloned(),
            NativePlot::Stairs(config) => config.native.get_baseline().cloned(),
            NativePlot::Stem(config) => config.native.get_baseline().cloned(),
            NativePlot::Horizon(config) => config.native.get_baseline().cloned(),
            NativePlot::Area(config) => config.native.get_baseline().cloned(),
            _ => return Err(PyTypeError::new_err("this family has no baseline")),
        };
        Ok(baseline.map(|native| crate::values::bar::PyBaseline { native }))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, x, lower, upper, r#where=None, hue=None, group=None))]
    fn ribbon(
        data: Option<&Bound<'_, PyAny>>,
        x: &Bound<'_, PyAny>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        r#where: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(x.py())?;
        let prepared = input::ribbon(
            data,
            input::RibbonArgs {
                x,
                lower,
                upper,
                where_: r#where,
                hue,
                group,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::Ribbon),
            default_theme,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, x, first, second, condition=None, r#where=None, hue=None, group=None))]
    #[allow(clippy::too_many_arguments, reason = "complete FillBetween roles and options")]
    fn fill_between(
        data: Option<&Bound<'_, PyAny>>,
        x: &Bound<'_, PyAny>,
        first: &Bound<'_, PyAny>,
        second: &Bound<'_, PyAny>,
        condition: Option<&str>,
        r#where: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(x.py())?;
        let condition = condition.map(policy::fill_condition).transpose()?;
        let prepared = input::fill_between(
            data,
            input::FillBetweenArgs {
                x,
                first,
                second,
                condition,
                where_: r#where,
                hue,
                group,
            },
        )?;
        Ok(Self::from_prepared(
            PreparedPlot::new(prepared, NativePlot::FillBetween),
            default_theme,
        ))
    }

    fn horizon_bands(slf: &Bound<'_, Self>, count: usize) -> PyResult<()> {
        Self::update(slf, |native| {
            try_map_kinds!(native, [Horizon], plot => plot.bands(count))
        })
    }

    #[pyo3(signature = (width=None))]
    fn horizon_width(slf: &Bound<'_, Self>, width: Option<f64>) -> PyResult<()> {
        Self::update(slf, |native| match width {
            Some(w) => try_map_kinds!(native, [Horizon], plot => plot.band_width(w)),
            None => map_kinds!(native, [Horizon], plot => plot.clear_band_width()),
        })
    }

    fn horizon_negative(slf: &Bound<'_, Self>, negative: &str) -> PyResult<()> {
        use core::plots::HorizonNegative;
        let mode = match negative {
            "mirror" => HorizonNegative::Mirror,
            "below" => HorizonNegative::Below,
            _ => return Err(PyValueError::new_err("negative must be mirror or below")),
        };
        Self::update(slf, |native| {
            map_kinds!(native, [Horizon], plot => plot.negative(mode))
        })
    }

    fn horizon_saturate(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_kinds!(native, [Horizon], plot => plot.saturate(enabled))
        })
    }

    fn horizon_options(&self) -> PyResult<(usize, Option<f64>, &'static str, bool)> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Horizon(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Horizon"));
        };
        let plot = &config.native;
        let mode = match plot.get_negative() {
            core::plots::HorizonNegative::Mirror => "mirror",
            core::plots::HorizonNegative::Below => "below",
        };
        Ok((plot.get_bands(), plot.get_band_width(), mode, plot.get_saturate()))
    }

    fn fill_interpolate(slf: &Bound<'_, Self>, interpolate: &str) -> PyResult<()> {
        let interpolate = policy::fill_interpolate(interpolate)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Horizon, Area, Ribbon, FillBetween], plot => plot.interpolate(interpolate))
        })
    }

    fn get_fill_interpolate(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = match native.as_ref() {
            NativePlot::Horizon(config) => config.native.get_interpolate(),
            NativePlot::Area(config) => config.native.get_interpolate(),
            NativePlot::Ribbon(config) => config.native.get_interpolate(),
            NativePlot::FillBetween(config) => config.native.get_interpolate(),
            _ => return Err(PyTypeError::new_err("interpolate requires Horizon, Area, Ribbon, or FillBetween")),
        };
        Ok(value.name())
    }

    fn fill_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = policy::orientation(orientation)?;
        Self::update(slf, |native| {
            map_kinds!(native, [Area, Ribbon, FillBetween], plot => plot.orientation(orientation))
        })
    }

    fn get_fill_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = match native.as_ref() {
            NativePlot::Area(config) => config.native.get_orientation(),
            NativePlot::Ribbon(config) => config.native.get_orientation(),
            NativePlot::FillBetween(config) => config.native.get_orientation(),
            _ => return Err(PyTypeError::new_err("orientation requires Area, Ribbon, or FillBetween")),
        };
        Ok(value.name())
    }

    fn fill_where(slf: &Bound<'_, Self>, mask: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let Some(mask) = mask else {
            return Self::update(slf, |native| {
                match native {
                    NativePlot::Ribbon(mut config) => {
                        config.native = config.native.clear_where();
                        Ok(NativePlot::Ribbon(config))
                    }
                    NativePlot::FillBetween(mut config) => {
                        config.native = config.native.clear_condition();
                        Ok(NativePlot::FillBetween(config))
                    }
                    _ => Err(PyTypeError::new_err("where requires Ribbon or FillBetween")),
                }
            });
        };
        Self::prepare_input(slf, |native, roots| match native {
            NativePlot::Ribbon(config) => {
                let prepared = input::ribbon_where(config, roots, mask)?;
                Ok(PreparedPlot::new(prepared, NativePlot::Ribbon))
            }
            NativePlot::FillBetween(config) => {
                let prepared = input::fill_between_where(config, roots, mask)?;
                Ok(PreparedPlot::new(prepared, NativePlot::FillBetween))
            }
            _ => Err(PyTypeError::new_err("where requires Ribbon or FillBetween")),
        })
    }

    fn get_fill_where(&self) -> PyResult<Option<crate::values::data::PyBooleanValues>> {
        let native = native_snapshot(self.native.as_ref())?;
        let mask = match native.as_ref() {
            NativePlot::Ribbon(config) => config.native.get_where().cloned(),
            NativePlot::FillBetween(config) => config.native.get_where().cloned(),
            _ => return Err(PyTypeError::new_err("where requires Ribbon or FillBetween")),
        };
        Ok(mask.map(|native| crate::values::data::PyBooleanValues { native }))
    }

    fn fill_condition(slf: &Bound<'_, Self>, condition: Option<&str>) -> PyResult<()> {
        let condition = condition.map(policy::fill_condition).transpose()?;
        Self::update(slf, |native| {
            let NativePlot::FillBetween(mut config) = native else {
                return Err(PyTypeError::new_err("condition requires FillBetween"));
            };
            config.native = config.native.condition(condition);
            Ok(NativePlot::FillBetween(config))
        })
    }

    fn get_fill_condition(&self) -> PyResult<Option<&'static str>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::FillBetween(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("condition requires FillBetween"));
        };
        Ok(config.native.get_condition().map(core::plots::FillCondition::name))
    }

    #[staticmethod]
    #[pyo3(signature = (data=None, *, edges, values, baseline=None, fill=false, close_chord=false, orientation="vertical", indexed=false, unset))]
    #[allow(clippy::too_many_arguments, reason = "complete Stairs roles and options")]
    fn stairs(
        data: Option<&Bound<'_, PyAny>>,
        edges: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        baseline: Option<&Bound<'_, PyAny>>,
        fill: bool,
        close_chord: bool,
        orientation: &str,
        indexed: bool,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(values.py())?;
        let orientation = policy::orientation(orientation)?;
        let prepared = input::stairs(
            data,
            input::StairsArgs {
                edges,
                values,
                baseline,
                fill,
                close_chord,
                orientation,
                indexed,
                unset,
            },
        )?;
        Ok(Self::from_initial(
            prepared,
            NativePlot::Stairs,
            default_theme,
        ))
    }

    fn stairs_fill(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(Stairs, native, plot => plot.fill(enabled))
        })
    }

    fn get_stairs_fill(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stairs(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("fill requires a Stairs"));
        };
        Ok(config.native.get_fill())
    }

    fn stairs_close_chord(slf: &Bound<'_, Self>, enabled: bool) -> PyResult<()> {
        Self::update(slf, |native| {
            map_capability!(Stairs, native, plot => plot.close_chord(enabled))
        })
    }

    fn get_stairs_close_chord(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stairs(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("close_chord requires a Stairs"));
        };
        Ok(config.native.get_close_chord())
    }

    fn stairs_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = policy::orientation(orientation)?;
        Self::update(slf, |native| {
            map_capability!(Stairs, native, plot => plot.orientation(orientation))
        })
    }

    fn get_stairs_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stairs(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires a Stairs"));
        };
        Ok(config.native.get_orientation().name())
    }

    fn stem_head(slf: &Bound<'_, Self>, head: &str) -> PyResult<()> {
        let head = core::plots::StemHead::from_name(head).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "stem head must be 'circle' or 'none', got {head:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Stem(mut config) = native else {
                return Err(PyTypeError::new_err("head requires a Stem"));
            };
            config.native = config.native.head(head);
            Ok(NativePlot::Stem(config))
        })
    }

    fn get_stem_head(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stem(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("head requires a Stem"));
        };
        Ok(config.native.get_head().name())
    }

    fn stem_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = core::coordinates::Orientation::from_name(orientation).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "stem orientation must be 'vertical' or 'horizontal', got {orientation:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Stem(mut config) = native else {
                return Err(PyTypeError::new_err("orientation requires a Stem"));
            };
            config.native = config.native.orientation(orientation);
            Ok(NativePlot::Stem(config))
        })
    }

    fn get_stem_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Stem(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires a Stem"));
        };
        Ok(config.native.get_orientation().name())
    }

    fn errorbar_center(slf: &Bound<'_, Self>, center: &str) -> PyResult<()> {
        let parsed = core::plots::ErrorbarCenter::from_name(center).ok_or_else(|| {
            PyValueError::new_err(format!(
                "errorbar center must be 'point', 'line', 'line_points', or 'none', got {center:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("center requires an Errorbar"));
            };
            config.native = config.native.center(parsed);
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_center(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("center requires an Errorbar"));
        };
        Ok(config.native.get_center().name())
    }

    fn errorbar_caps(slf: &Bound<'_, Self>, caps: &Bound<'_, PyAny>) -> PyResult<()> {
        use pyo3::types::PyBool;
        let parsed = if let Ok(s) = caps.extract::<String>() {
            match s.as_str() {
                "theme" => core::plots::ErrorbarCaps::Theme,
                "none" => core::plots::ErrorbarCaps::None,
                _ => {
                    return Err(PyValueError::new_err(format!(
                        "errorbar caps must be 'theme', 'none', or a finite CSS pixel width, got {s:?}"
                    )));
                }
            }
        } else if caps.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "errorbar caps must be 'theme', 'none', or a numeric width in CSS px",
            ));
        } else {
            let px: f64 = caps.extract()?;
            core::plots::ErrorbarCaps::Px(px)
        };
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("caps requires an Errorbar"));
            };
            config.native = config.native.caps(parsed).map_err(crate::native_error)?;
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_caps(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("caps requires an Errorbar"));
        };
        match config.native.get_caps() {
            core::plots::ErrorbarCaps::Theme => Ok("theme".into_pyobject(py)?.into_any().unbind()),
            core::plots::ErrorbarCaps::None => Ok("none".into_pyobject(py)?.into_any().unbind()),
            core::plots::ErrorbarCaps::Px(px) => Ok(px.into_pyobject(py)?.into_any().unbind()),
        }
    }

    fn errorbar_arm_order(slf: &Bound<'_, Self>, order: &str) -> PyResult<()> {
        let parsed = core::plots::ErrorbarArmOrder::from_name(order).ok_or_else(|| {
            PyValueError::new_err(format!(
                "errorbar arm_order must be 'below_center' or 'above_center', got {order:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("arm_order requires an Errorbar"));
            };
            config.native = config.native.arm_order(parsed);
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_arm_order(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("arm_order requires an Errorbar"));
        };
        Ok(config.native.get_arm_order().name())
    }

    fn errorbar_arm_color(
        slf: &Bound<'_, Self>,
        color: Option<PyRef<'_, crate::values::PyColor>>,
    ) -> PyResult<()> {
        let color = color.map(|c| c.native);
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("arm_color requires an Errorbar"));
            };
            config.native = match color {
                Some(c) => config.native.arm_color(c),
                None => config.native.clear_arm_color(),
            };
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_arm_color(&self) -> PyResult<Option<crate::values::PyColor>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("arm_color requires an Errorbar"));
        };
        Ok(config
            .native
            .get_arm_color()
            .map(|native| crate::values::PyColor { native }))
    }

    fn errorbar_arm_width(slf: &Bound<'_, Self>, width_px: Option<f64>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("arm_width requires an Errorbar"));
            };
            config.native = match width_px {
                Some(w) => config.native.arm_width(w).map_err(crate::native_error)?,
                None => config.native.clear_arm_width(),
            };
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_arm_width(&self) -> PyResult<Option<f64>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("arm_width requires an Errorbar"));
        };
        Ok(config.native.get_arm_width())
    }

    fn errorbar_arm_pattern(
        slf: &Bound<'_, Self>,
        pattern: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let pattern = pattern
            .filter(|v| !v.is_none())
            .map(crate::values::elements::extract_line_pattern)
            .transpose()?;
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("arm_pattern requires an Errorbar"));
            };
            config.native = match pattern.clone() {
                Some(p) => config.native.arm_pattern(p),
                None => config.native.clear_arm_pattern(),
            };
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_arm_pattern(&self) -> PyResult<Option<crate::values::elements::PyLinePattern>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("arm_pattern requires an Errorbar"));
        };
        Ok(config
            .native
            .get_arm_pattern()
            .cloned()
            .map(|native| crate::values::elements::PyLinePattern { native }))
    }

    fn errorbar_cap_width(slf: &Bound<'_, Self>, width_px: Option<f64>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Errorbar(mut config) = native else {
                return Err(PyTypeError::new_err("cap_width requires an Errorbar"));
            };
            config.native = match width_px {
                Some(w) => config.native.cap_width(w).map_err(crate::native_error)?,
                None => config.native.clear_cap_width(),
            };
            Ok(NativePlot::Errorbar(config))
        })
    }

    fn get_errorbar_cap_width(&self) -> PyResult<Option<f64>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("cap_width requires an Errorbar"));
        };
        Ok(config.native.get_cap_width())
    }

    fn get_errorbar_arms(&self) -> PyResult<crate::values::error_arms::PyErrorArms> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Errorbar(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("get_arms requires an Errorbar"));
        };
        Ok(crate::values::error_arms::PyErrorArms {
            native: config.native.get_arms().clone(),
        })
    }

    fn rug_side(slf: &Bound<'_, Self>, side: &str) -> PyResult<()> {
        let side = match side {
            "bottom" => core::coordinates::AxisSide::Bottom,
            "top" => core::coordinates::AxisSide::Top,
            "left" => core::coordinates::AxisSide::Left,
            "right" => core::coordinates::AxisSide::Right,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "rugplot side must be 'bottom', 'top', 'left', or 'right', got {side:?}"
                )));
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Rugplot(mut config) = native else {
                return Err(PyTypeError::new_err("side requires a Rugplot"));
            };
            config.native = config.native.side(side);
            Ok(NativePlot::Rugplot(config))
        })
    }

    fn get_rug_side(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Rugplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("side requires a Rugplot"));
        };
        Ok(config.native.get_side().as_str())
    }

    fn rug_length(slf: &Bound<'_, Self>, length: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let parsed = match length {
            None => None,
            Some(obj) => {
                if obj.is_instance_of::<pyo3::types::PyBool>() {
                    return Err(PyTypeError::new_err("rugplot length cannot be boolean"));
                }
                if let Ok(text) = obj.extract::<String>() {
                    if text == "theme" {
                        None
                    } else {
                        return Err(pyo3::exceptions::PyValueError::new_err(format!(
                            "rugplot length string must be 'theme', got {text:?}"
                        )));
                    }
                } else {
                    let value = obj.extract::<f64>().map_err(|_| {
                        PyTypeError::new_err(
                            "rugplot length must be a float in [0, 1], 'theme', or None",
                        )
                    })?;
                    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                        return Err(pyo3::exceptions::PyValueError::new_err(format!(
                            "rugplot length must be within [0, 1], got {value}"
                        )));
                    }
                    Some(core::layout::RelativeSpacing::new(value).map_err(crate::native_error)?)
                }
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Rugplot(mut config) = native else {
                return Err(PyTypeError::new_err("length requires a Rugplot"));
            };
            config.native = config.native.length(parsed);
            Ok(NativePlot::Rugplot(config))
        })
    }

    fn get_rug_length(&self) -> PyResult<Option<f64>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Rugplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("length requires a Rugplot"));
        };
        Ok(config
            .native
            .get_length()
            .map(core::layout::RelativeSpacing::as_f64))
    }

    fn rug_baseline(slf: &Bound<'_, Self>, baseline: &Bound<'_, PyAny>) -> PyResult<()> {
        if baseline.is_instance_of::<pyo3::types::PyBool>() {
            return Err(PyTypeError::new_err("rugplot baseline cannot be boolean"));
        }
        let parsed = if let Ok(text) = baseline.extract::<String>() {
            if text == "edge" {
                core::plots::RugBaseline::Edge
            } else {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "rugplot baseline string must be 'edge', got {text:?}"
                )));
            }
        } else {
            let value = baseline.extract::<f64>().map_err(|_| {
                PyTypeError::new_err("rugplot baseline must be 'edge' or a finite float")
            })?;
            let b = core::plots::RugBaseline::Coordinate(value);
            b.validate().map_err(crate::native_error)?;
            b
        };
        Self::update(slf, |native| {
            let NativePlot::Rugplot(mut config) = native else {
                return Err(PyTypeError::new_err("baseline requires a Rugplot"));
            };
            config.native = config.native.baseline(parsed);
            Ok(NativePlot::Rugplot(config))
        })
    }

    fn get_rug_baseline(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Rugplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("baseline requires a Rugplot"));
        };
        match config.native.get_baseline() {
            core::plots::RugBaseline::Edge => Ok("edge".into_pyobject(py)?.into_any().unbind()),
            core::plots::RugBaseline::Coordinate(value) => {
                Ok(value.into_pyobject(py)?.into_any().unbind())
            }
        }
    }

    fn strip_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = core::coordinates::Orientation::from_name(orientation).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "strip orientation must be 'vertical' or 'horizontal', got {orientation:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Strip(mut config) = native else {
                return Err(PyTypeError::new_err("orientation requires a Strip"));
            };
            config.native = config.native.orientation(orientation);
            Ok(NativePlot::Strip(config))
        })
    }

    fn get_strip_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Strip(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires a Strip"));
        };
        Ok(config.native.get_orientation().name())
    }

    fn eventplot_lane(slf: &Bound<'_, Self>, lane: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let Some(lane) = lane else {
            return Self::update(slf, |native| {
                let NativePlot::Eventplot(mut config) = native else {
                    return Err(PyTypeError::new_err("lane requires an Eventplot"));
                };
                config.native = config.native.clear_lane();
                Ok(NativePlot::Eventplot(config))
            });
        };
        let (native, inputs) = {
            let owner = slf.try_borrow()?;
            (
                native_snapshot(owner.native.as_ref())?,
                owner.inputs.clone_ref(slf.py()),
            )
        };
        let NativePlot::Eventplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("lane requires an Eventplot"));
        };
        let prepared = input::eventplot_lane(config, &inputs, lane)?;
        let next = PreparedPlot::new(prepared, NativePlot::Eventplot);
        let mut owner = slf.try_borrow_mut()?;
        owner.native = Some(Arc::new(next.native));
        owner.inputs = next.roots;
        Ok(())
    }

    fn eventplot_line_offsets(
        slf: &Bound<'_, Self>,
        offsets: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let Some(offsets) = offsets else {
            return Self::update(slf, |native| {
                let NativePlot::Eventplot(mut config) = native else {
                    return Err(PyTypeError::new_err("line_offsets requires an Eventplot"));
                };
                config.native = config.native.clear_line_offsets();
                Ok(NativePlot::Eventplot(config))
            });
        };
        let (native, inputs) = {
            let owner = slf.try_borrow()?;
            (
                native_snapshot(owner.native.as_ref())?,
                owner.inputs.clone_ref(slf.py()),
            )
        };
        let NativePlot::Eventplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("line_offsets requires an Eventplot"));
        };
        let prepared = input::eventplot_line_offsets(config, &inputs, offsets)?;
        let next = PreparedPlot::new(prepared, NativePlot::Eventplot);
        let mut owner = slf.try_borrow_mut()?;
        owner.native = Some(Arc::new(next.native));
        owner.inputs = next.roots;
        Ok(())
    }

    fn eventplot_line_lengths(
        slf: &Bound<'_, Self>,
        lengths: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let Some(lengths) = lengths else {
            return Self::update(slf, |native| {
                let NativePlot::Eventplot(mut config) = native else {
                    return Err(PyTypeError::new_err("line_lengths requires an Eventplot"));
                };
                config.native = config.native.clear_line_lengths();
                Ok(NativePlot::Eventplot(config))
            });
        };
        let (native, inputs) = {
            let owner = slf.try_borrow()?;
            (
                native_snapshot(owner.native.as_ref())?,
                owner.inputs.clone_ref(slf.py()),
            )
        };
        let NativePlot::Eventplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("line_lengths requires an Eventplot"));
        };
        let prepared = input::eventplot_line_lengths(config, &inputs, lengths)?;
        let next = PreparedPlot::new(prepared, NativePlot::Eventplot);
        let mut owner = slf.try_borrow_mut()?;
        owner.native = Some(Arc::new(next.native));
        owner.inputs = next.roots;
        Ok(())
    }

    fn eventplot_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = match orientation {
            "horizontal" => core::coordinates::Orientation::Horizontal,
            "vertical" => core::coordinates::Orientation::Vertical,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "eventplot orientation must be 'horizontal' or 'vertical', got {orientation:?}"
                )));
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Eventplot(mut config) = native else {
                return Err(PyTypeError::new_err("orientation requires an Eventplot"));
            };
            config.native = config.native.orientation(orientation);
            Ok(NativePlot::Eventplot(config))
        })
    }

    fn get_eventplot_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Eventplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires an Eventplot"));
        };
        Ok(match config.native.get_orientation() {
            core::coordinates::Orientation::Horizontal => "horizontal",
            core::coordinates::Orientation::Vertical => "vertical",
        })
    }

    fn eventplot_length(slf: &Bound<'_, Self>, length: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let parsed = match length {
            None => None,
            Some(obj) => {
                if let Ok(text) = obj.extract::<String>() {
                    if text == "theme" {
                        None
                    } else {
                        return Err(pyo3::exceptions::PyValueError::new_err(format!(
                            "eventplot length string must be 'theme', got {text:?}"
                        )));
                    }
                } else {
                    let value = obj.extract::<f64>().map_err(|_| {
                        PyTypeError::new_err(
                            "eventplot length must be a float in [0, 1], 'theme', or None",
                        )
                    })?;
                    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                        return Err(pyo3::exceptions::PyValueError::new_err(format!(
                            "eventplot length must be within [0, 1], got {value}"
                        )));
                    }
                    Some(core::layout::RelativeSpacing::new(value).map_err(crate::native_error)?)
                }
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Eventplot(mut config) = native else {
                return Err(PyTypeError::new_err("length requires an Eventplot"));
            };
            config.native = config.native.length(parsed);
            Ok(NativePlot::Eventplot(config))
        })
    }

    fn get_eventplot_length(&self) -> PyResult<Option<f64>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Eventplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("length requires an Eventplot"));
        };
        Ok(config
            .native
            .get_length()
            .map(core::layout::RelativeSpacing::as_f64))
    }

    #[pyo3(signature = (method="dotdensity", *, bin_width=None, bin_edges=None, bin_closure=None))]
    fn dotplot_binning(
        slf: &Bound<'_, Self>,
        method: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] bin_width: Option<f64>,
        bin_edges: Option<&Bound<'_, PyAny>>,
        bin_closure: Option<&str>,
    ) -> PyResult<()> {
        let spec = match method {
            "dotdensity" => {
                if bin_edges.is_some() {
                    return Err(crate::data_error(
                        "dotplot: bin_edges applies only to binning='histodot', not 'dotdensity'",
                    ));
                }
                if bin_closure.is_some() {
                    return Err(crate::data_error(
                        "dotplot: bin_closure applies only to binning='histodot', not 'dotdensity'",
                    ));
                }
                match bin_width {
                    Some(w) => core::plots::DotplotBinning::dotdensity_width(w)
                        .map_err(crate::native_error)?,
                    None => core::plots::DotplotBinning::dotdensity(),
                }
            }
            "histodot" => {
                if bin_width.is_some() && bin_edges.is_some() {
                    return Err(crate::data_error(
                        "dotplot: histodot accepts either bin_width or bin_edges, not both",
                    ));
                }
                let mut spec = if let Some(w) = bin_width {
                    core::plots::DotplotBinning::histodot_width(w)
                        .map_err(crate::native_error)?
                } else if let Some(edges) = bin_edges {
                    let edge_vals = input::histogram_edge_values(edges)?;
                    core::plots::DotplotBinning::histodot_edges(edge_vals)
                        .map_err(crate::native_error)?
                } else {
                    core::plots::DotplotBinning::histodot(core::stats::HistogramBins::Auto)
                };
                if let Some(c) = bin_closure {
                    let closure = values::bins::closure(c)?;
                    spec = spec.closure(closure).map_err(crate::native_error)?;
                }
                spec
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "dotplot binning must be 'dotdensity' or 'histodot', got {other:?}"
                )));
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("binning requires a Dotplot"));
            };
            if config.native.get_quantiles().is_some() {
                return Err(crate::data_error(
                    "dotplot: binning is mutually exclusive with quantiles(k)",
                ));
            }
            config.native = config.native.binning(spec);
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_binning<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("binning requires a Dotplot"));
        };
        let dict = pyo3::types::PyDict::new(py);
        match config.native.get_binning() {
            core::plots::DotplotBinning::DotDensity { bin_width } => {
                dict.set_item("method", "dotdensity")?;
                dict.set_item("bin_width", *bin_width)?;
                dict.set_item("bin_edges", py.None())?;
                dict.set_item("bin_closure", py.None())?;
            }
            core::plots::DotplotBinning::Histodot { bins, closure } => {
                dict.set_item("method", "histodot")?;
                dict.set_item("bin_width", config.native.get_binning().bin_width())?;
                if let core::stats::HistogramBins::Edges(edges) = bins {
                    dict.set_item("bin_edges", pyo3::types::PyTuple::new(py, edges.as_slice().iter())?)?;
                } else {
                    dict.set_item("bin_edges", py.None())?;
                }
                dict.set_item("bin_closure", values::bins::get_closure(*closure))?;
            }
            _ => {
                return Err(PyTypeError::new_err("unsupported dotplot binning mode"));
            }
        }
        Ok(dict)
    }

    fn dotplot_quantiles(slf: &Bound<'_, Self>, count: usize) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("quantiles requires a Dotplot"));
            };
            config.native = config.native.quantiles(count).map_err(crate::native_error)?;
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_quantiles(&self) -> PyResult<Option<usize>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("quantiles requires a Dotplot"));
        };
        Ok(config.native.get_quantiles())
    }

    fn dotplot_layout(slf: &Bound<'_, Self>, layout: &str) -> PyResult<()> {
        let parsed = core::plots::QuantileDotLayout::from_name(layout).ok_or_else(|| {
            PyValueError::new_err(format!(
                "dotplot layout must be 'stack', 'weave', or 'swarm', got {layout:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("layout requires a Dotplot"));
            };
            config.native = config.native.layout(parsed);
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_layout(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("layout requires a Dotplot"));
        };
        Ok(config.native.get_layout().as_str())
    }

    fn dotplot_stack_direction(slf: &Bound<'_, Self>, direction: &str) -> PyResult<()> {
        let parsed = core::plots::StackDirection::from_name(direction).ok_or_else(|| {
            PyValueError::new_err(format!(
                "dotplot stack_direction must be 'up', 'down', 'center', or 'center_whole', got {direction:?}"
            ))
        })?;
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("stack_direction requires a Dotplot"));
            };
            config.native = config.native.stack_direction(parsed);
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_stack_direction(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("stack_direction requires a Dotplot"));
        };
        Ok(config.native.get_stack_direction().as_str())
    }

    fn dotplot_dot_size(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] size: f64,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("dot_size requires a Dotplot"));
            };
            config.native = config.native.dot_size(size).map_err(crate::native_error)?;
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_dot_size(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("dot_size requires a Dotplot"));
        };
        Ok(config.native.get_dot_size())
    }

    fn dotplot_stack_ratio(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] ratio: f64,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("stack_ratio requires a Dotplot"));
            };
            config.native = config.native.stack_ratio(ratio).map_err(crate::native_error)?;
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_stack_ratio(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("stack_ratio requires a Dotplot"));
        };
        Ok(config.native.get_stack_ratio())
    }

    fn dotplot_orientation(slf: &Bound<'_, Self>, orientation: &str) -> PyResult<()> {
        let orientation = match orientation {
            "horizontal" => core::coordinates::Orientation::Horizontal,
            "vertical" => core::coordinates::Orientation::Vertical,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "dotplot orientation must be 'horizontal' or 'vertical', got {orientation:?}"
                )));
            }
        };
        Self::update(slf, |native| {
            let NativePlot::Dotplot(mut config) = native else {
                return Err(PyTypeError::new_err("orientation requires a Dotplot"));
            };
            config.native = config.native.orientation(orientation);
            Ok(NativePlot::Dotplot(config))
        })
    }

    fn get_dotplot_orientation(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Dotplot(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("orientation requires a Dotplot"));
        };
        Ok(match config.native.get_orientation() {
            core::coordinates::Orientation::Horizontal => "horizontal",
            core::coordinates::Orientation::Vertical => "vertical",
        })
    }

    fn timeline_lane(slf: &Bound<'_, Self>, lane: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let Some(lane) = lane else {
            return Self::update(slf, |native| {
                let NativePlot::Timeline(mut config) = native else {
                    return Err(PyTypeError::new_err("lane requires a Timeline"));
                };
                config.native = config.native.clear_lane();
                Ok(NativePlot::Timeline(config))
            });
        };
        let (native, inputs) = {
            let owner = slf.try_borrow()?;
            (
                native_snapshot(owner.native.as_ref())?,
                owner.inputs.clone_ref(slf.py()),
            )
        };
        let NativePlot::Timeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("lane requires a Timeline"));
        };
        let prepared = input::timeline_lane(config, &inputs, lane)?;
        let next = PreparedPlot::new(prepared, NativePlot::Timeline);
        let mut owner = slf.try_borrow_mut()?;
        owner.native = Some(Arc::new(next.native));
        owner.inputs = next.roots;
        Ok(())
    }

    fn timeline_lane_extent(
        slf: &Bound<'_, Self>,
        lane_lower: Option<&Bound<'_, PyAny>>,
        lane_height: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        match (lane_lower, lane_height) {
            (None, None) => Self::update(slf, |native| {
                let NativePlot::Timeline(mut config) = native else {
                    return Err(PyTypeError::new_err("lane_extent requires a Timeline"));
                };
                config.native = config.native.clear_lane_extent();
                Ok(NativePlot::Timeline(config))
            }),
            (Some(lower), Some(height)) => {
                let (native, inputs) = {
                    let owner = slf.try_borrow()?;
                    (
                        native_snapshot(owner.native.as_ref())?,
                        owner.inputs.clone_ref(slf.py()),
                    )
                };
                let NativePlot::Timeline(config) = native.as_ref() else {
                    return Err(PyTypeError::new_err("lane_extent requires a Timeline"));
                };
                let prepared = input::timeline_lane_extent(config, &inputs, lower, height)?;
                let next = PreparedPlot::new(prepared, NativePlot::Timeline);
                let mut owner = slf.try_borrow_mut()?;
                owner.native = Some(Arc::new(next.native));
                owner.inputs = next.roots;
                Ok(())
            }
            _ => Err(PyTypeError::new_err(
                "timeline lane_extent requires both lane_lower and lane_height",
            )),
        }
    }

    fn timeline_overlap(slf: &Bound<'_, Self>, overlap: &str) -> PyResult<()> {
        let overlap = core::plots::TimelineOverlap::parse(overlap).map_err(|err| {
            pyo3::exceptions::PyValueError::new_err(err.to_string())
        })?;
        Self::update(slf, |native| {
            let NativePlot::Timeline(mut config) = native else {
                return Err(PyTypeError::new_err("overlap requires a Timeline"));
            };
            config.native = config.native.overlap(overlap);
            Ok(NativePlot::Timeline(config))
        })
    }

    fn get_timeline_overlap(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Timeline(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("overlap requires a Timeline"));
        };
        Ok(config.native.get_overlap().as_str())
    }

    fn euler_weights(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let py = slf.py();
        let mut staged = PyPlotOwner::copy(slf)?;
        let baseline = native_snapshot(staged.native.as_ref())?;
        let NativePlot::Euler(config) = baseline.as_ref() else {
            return Err(PyTypeError::new_err("weights requires an Euler plot"));
        };
        let input::PreparedWeights {
            values: weights,
            roots,
            aliases,
        } = input::membership_weights(&staged.inputs, values)?;
        staged.inputs = roots;
        let plot = config.native.clone();
        let (plot, events) =
            callbacks::draw_batch(py, vec![], move || plot.weights(weights))?;
        for event in events {
            let (path, ev_roots, ev_inputs, factory) = event.into_region();
            staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
            staged
                .roots
                .replace_region(path, ev_roots, ev_inputs, factory, false)?;
        }
        let next_config = input::defaults(input::Config::restored(plot)?, &staged.inputs, aliases);
        staged.native = Some(Arc::new(NativePlot::Euler(next_config)));
        regions::commit_draw(slf, &baseline, staged)
    }

    fn euler_missing(slf: &Bound<'_, Self>, policy: &Bound<'_, PyAny>) -> PyResult<()> {
        let raw = if let Ok(s) = policy.extract::<String>() {
            s
        } else {
            values::data::enum_value(policy, "lichtung_plot.plots", "SetMissingPolicy")?
        };
        let policy = core::plots::SetMissingPolicy::parse(&raw)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        regions::edit_euler(slf, move |plot| plot.missing(policy))
    }

    fn get_euler_missing(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("missing requires an Euler plot"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "SetMissingPolicy",
            config.native.get_missing().as_str(),
        )
    }

    fn euler_mode(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let name = if let Ok(s) = value.extract::<String>() {
            s
        } else {
            values::data::enum_value(value, "lichtung_plot.plots", "EulerMode")?
        };
        let v = match name.as_str() {
            "euler" => core::plots::EulerMode::Euler,
            "venn" => core::plots::EulerMode::Venn,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "invalid Euler mode",
                ))
            }
        };
        regions::edit_euler(slf, move |p| Ok(p.mode(v)))
    }
    fn get_euler_mode(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "EulerMode",
            if c.native.get_mode() == core::plots::EulerMode::Euler {
                "euler"
            } else {
                "venn"
            },
        )
    }

    fn euler_shape(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let name = if let Ok(s) = value.extract::<String>() {
            s
        } else {
            values::data::enum_value(value, "lichtung_plot.plots", "EulerShape")?
        };
        let v = match name.as_str() {
            "circle" => core::plots::EulerShape::Circle,
            "ellipse" => core::plots::EulerShape::Ellipse,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "invalid Euler shape",
                ))
            }
        };
        regions::edit_euler(slf, move |p| Ok(p.shape(v)))
    }
    fn get_euler_shape(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "EulerShape",
            if c.native.get_shape() == core::plots::EulerShape::Circle {
                "circle"
            } else {
                "ellipse"
            },
        )
    }

    fn euler_max_iterations(slf: &Bound<'_, Self>, value: usize) -> PyResult<()> {
        regions::edit_euler(slf, move |p| p.max_iterations(value))
    }
    fn get_euler_max_iterations(&self) -> PyResult<usize> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native.get_max_iterations())
    }

    fn euler_seed(slf: &Bound<'_, Self>, value: u64) -> PyResult<()> {
        regions::edit_euler(slf, move |p| Ok(p.seed(value)))
    }
    fn get_euler_seed(&self) -> PyResult<u64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native.get_seed())
    }

    fn euler_region_labels(slf: &Bound<'_, Self>, value: bool) -> PyResult<()> {
        regions::edit_euler(slf, move |p| Ok(p.region_labels(value)))
    }
    fn get_euler_region_labels(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native.get_region_labels())
    }

    fn euler_allow_approximate(slf: &Bound<'_, Self>, value: bool) -> PyResult<()> {
        regions::edit_euler(slf, move |p| Ok(p.allow_approximate(value)))
    }
    fn get_euler_allow_approximate(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native.get_allow_approximate())
    }

    fn euler_area_tolerance(slf: &Bound<'_, Self>, value: f64) -> PyResult<()> {
        regions::edit_euler(slf, move |p| p.area_tolerance(value))
    }
    fn get_euler_area_tolerance(&self) -> PyResult<f64> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native.get_area_tolerance())
    }

    fn euler_boundaries(
        slf: &Bound<'_, Self>,
        value: &values::elements::PyGeometry2D,
    ) -> PyResult<()> {
        let value = value.native.clone();
        regions::edit_euler(slf, move |p| p.boundaries(value))
    }
    fn get_euler_boundaries(&self) -> PyResult<Option<values::elements::PyGeometry2D>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Euler(c) = native.as_ref() else {
            return Err(PyTypeError::new_err("expected Euler"));
        };
        Ok(c.native
            .get_boundaries()
            .cloned()
            .map(values::elements::PyGeometry2D::owned))
    }

    fn upset_weights(slf: &Bound<'_, Self>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let py = slf.py();
        let mut staged = PyPlotOwner::copy(slf)?;
        let baseline = native_snapshot(staged.native.as_ref())?;
        let NativePlot::Upset(config) = baseline.as_ref() else {
            return Err(PyTypeError::new_err("weights requires an Upset plot"));
        };
        let input::PreparedWeights {
            values: weights,
            roots,
            aliases,
        } = input::membership_weights(&staged.inputs, values)?;
        staged.inputs = roots;
        let plot = config.native.clone();
        let (plot, events) =
            callbacks::draw_batch(py, vec![], move || plot.weights(weights))?;
        for event in events {
            let (path, ev_roots, ev_inputs, factory) = event.into_region();
            staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
            staged
                .roots
                .replace_region(path, ev_roots, ev_inputs, factory, false)?;
        }
        let next_config = input::defaults(input::Config::restored(plot)?, &staged.inputs, aliases);
        staged.native = Some(Arc::new(NativePlot::Upset(next_config)));
        regions::commit_draw(slf, &baseline, staged)
    }

    fn upset_intersection_mode(slf: &Bound<'_, Self>, mode: &Bound<'_, PyAny>) -> PyResult<()> {
        let raw = if let Ok(s) = mode.extract::<String>() {
            s
        } else {
            values::data::enum_value(mode, "lichtung_plot.plots", "IntersectionMode")?
        };
        let mode = core::plots::IntersectionMode::parse(&raw)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        regions::edit_upset(slf, move |plot| plot.intersection_mode(mode))
    }

    fn get_upset_intersection_mode(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("intersection_mode requires an Upset plot"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "IntersectionMode",
            config.native.get_intersection_mode().as_str(),
        )
    }

    fn upset_sort_by(slf: &Bound<'_, Self>, sort: &Bound<'_, PyAny>) -> PyResult<()> {
        let raw = if let Ok(s) = sort.extract::<String>() {
            s
        } else {
            values::data::enum_value(sort, "lichtung_plot.plots", "IntersectionSort")?
        };
        let sort = core::plots::IntersectionSort::parse(&raw)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        regions::edit_upset(slf, move |plot| plot.sort_by(sort))
    }

    fn get_upset_sort_by(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("sort_by requires an Upset plot"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "IntersectionSort",
            config.native.get_sort_by().as_str(),
        )
    }

    fn upset_min_intersection(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let threshold = if value.is_instance_of::<pyo3::types::PyBool>() {
            return Err(PyTypeError::new_err(
                "min_intersection requires a nonnegative integer or finite float, not bool",
            ));
        } else if value.is_instance_of::<pyo3::types::PyInt>() {
            core::plots::SetThreshold::Integer(values::data::exact_integer(value)?)
        } else if let Ok(v) = value.extract::<f64>() {
            core::plots::SetThreshold::Float(v)
        } else {
            return Err(PyTypeError::new_err(
                "min_intersection requires an integer or float",
            ));
        };
        regions::edit_upset(slf, move |plot| plot.min_intersection(threshold))
    }

    fn upset_clear_min_intersection(slf: &Bound<'_, Self>) -> PyResult<()> {
        regions::edit_upset(slf, core::Plot::clear_min_intersection)
    }

    fn get_upset_min_intersection(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("min_intersection requires an Upset plot"));
        };
        match config.native.get_min_intersection() {
            None => Ok(None),
            Some(core::plots::SetThreshold::Integer(i)) => {
                Ok(Some(values::data::integer_object(py, i)?))
            }
            Some(core::plots::SetThreshold::Float(f)) => {
                Ok(Some(f.into_pyobject(py)?.into_any().unbind()))
            }
        }
    }

    fn upset_max_intersections(slf: &Bound<'_, Self>, limit: Option<usize>) -> PyResult<()> {
        regions::edit_upset(slf, move |plot| plot.max_intersections(limit))
    }

    fn get_upset_max_intersections(&self) -> PyResult<Option<usize>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("max_intersections requires an Upset plot"));
        };
        Ok(config.native.get_max_intersections())
    }

    fn upset_include_outside(slf: &Bound<'_, Self>, include: bool) -> PyResult<()> {
        regions::edit_upset(slf, move |plot| plot.include_outside(include))
    }

    fn get_upset_include_outside(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("include_outside requires an Upset plot"));
        };
        Ok(config.native.get_include_outside())
    }

    fn upset_include_empty_subsets(slf: &Bound<'_, Self>, include: bool) -> PyResult<()> {
        regions::edit_upset(slf, move |plot| plot.include_empty_subsets(include))
    }

    fn get_upset_include_empty_subsets(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("include_empty_subsets requires an Upset plot"));
        };
        Ok(config.native.get_include_empty_subsets())
    }

    fn upset_missing(slf: &Bound<'_, Self>, policy: &Bound<'_, PyAny>) -> PyResult<()> {
        let raw = if let Ok(s) = policy.extract::<String>() {
            s
        } else {
            values::data::enum_value(policy, "lichtung_plot.plots", "SetMissingPolicy")?
        };
        let policy = core::plots::SetMissingPolicy::parse(&raw)
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        regions::edit_upset(slf, move |plot| plot.missing(policy))
    }

    fn get_upset_missing(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Upset(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("missing requires an Upset plot"));
        };
        values::data::enum_member(
            py,
            "lichtung_plot.plots",
            "SetMissingPolicy",
            config.native.get_missing().as_str(),
        )
    }

    fn upset_attribute_panel(slf: &Bound<'_, Self>, request: &Bound<'_, PyAny>) -> PyResult<()> {
        regions::mount_upset_attribute(slf, request)
    }

    fn ohlc_style(slf: &Bound<'_, Self>, style: &str) -> PyResult<()> {
        let style = core::plots::OhlcStyle::parse(style).map_err(|err| {
            pyo3::exceptions::PyValueError::new_err(err.to_string())
        })?;
        Self::update(slf, |native| {
            let NativePlot::Ohlc(mut config) = native else {
                return Err(PyTypeError::new_err("style requires an Ohlc plot"));
            };
            config.native = config.native.style(style);
            Ok(NativePlot::Ohlc(config))
        })
    }

    fn get_ohlc_style(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::Ohlc(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("style requires an Ohlc plot"));
        };
        Ok(config.native.get_style().as_str())
    }

    fn calendar_week_start(slf: &Bound<'_, Self>, week_start: Option<&str>) -> PyResult<()> {
        let parsed = week_start
            .map(core::plots::WeekStart::parse)
            .transpose()
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err(
                    "week_start requires a CalendarHeatmap",
                ));
            };
            config.native = match parsed {
                Some(ws) => config.native.week_start(ws),
                None => config.native.clear_week_start(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_week_start(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "week_start requires a CalendarHeatmap",
            ));
        };
        Ok(config.native.get_week_start().as_str())
    }

    fn calendar_month_borders(slf: &Bound<'_, Self>, month_borders: Option<bool>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err(
                    "month_borders requires a CalendarHeatmap",
                ));
            };
            config.native = match month_borders {
                Some(v) => config.native.month_borders(v),
                None => config.native.clear_month_borders(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_month_borders(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "month_borders requires a CalendarHeatmap",
            ));
        };
        Ok(config.native.get_month_borders())
    }

    fn calendar_aggregate(slf: &Bound<'_, Self>, aggregate: Option<&str>) -> PyResult<()> {
        let parsed = aggregate
            .map(core::plots::CalendarAggregate::parse)
            .transpose()
            .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))?;
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err(
                    "aggregate requires a CalendarHeatmap",
                ));
            };
            config.native = match parsed {
                Some(agg) => config.native.aggregate(agg),
                None => config.native.clear_aggregate(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_aggregate(&self) -> PyResult<Option<&'static str>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "aggregate requires a CalendarHeatmap",
            ));
        };
        Ok(config
            .native
            .get_aggregate()
            .map(core::plots::CalendarAggregate::as_str))
    }

    fn calendar_timezone(
        slf: &Bound<'_, Self>,
        timezone: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let parsed = timezone
            .map(input::parse_calendar_timezone)
            .transpose()?;
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err(
                    "timezone requires a CalendarHeatmap",
                ));
            };
            config.native = match parsed {
                Some(tz) => config.native.timezone(tz),
                None => config.native.clear_timezone(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_timezone(&self) -> PyResult<Option<values::data::PyTimeZone>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "timezone requires a CalendarHeatmap",
            ));
        };
        Ok(config
            .native
            .get_timezone()
            .cloned()
            .map(|native| values::data::PyTimeZone { native }))
    }

    fn calendar_locale(slf: &Bound<'_, Self>, locale: Option<&str>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err("locale requires a CalendarHeatmap"));
            };
            config.native = match locale {
                Some(loc) => config.native.locale(loc).map_err(crate::native_error)?,
                None => config.native.clear_locale(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_locale(&self) -> PyResult<Option<String>> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err("locale requires a CalendarHeatmap"));
        };
        Ok(config.native.get_locale().map(str::to_owned))
    }

    fn calendar_show_values(slf: &Bound<'_, Self>, show_values: Option<bool>) -> PyResult<()> {
        Self::update(slf, |native| {
            let NativePlot::CalendarHeatmap(mut config) = native else {
                return Err(PyTypeError::new_err(
                    "show_values requires a CalendarHeatmap",
                ));
            };
            config.native = match show_values {
                Some(v) => config.native.show_values(v),
                None => config.native.clear_show_values(),
            };
            Ok(NativePlot::CalendarHeatmap(config))
        })
    }

    fn get_calendar_show_values(&self) -> PyResult<bool> {
        let native = native_snapshot(self.native.as_ref())?;
        let NativePlot::CalendarHeatmap(config) = native.as_ref() else {
            return Err(PyTypeError::new_err(
                "show_values requires a CalendarHeatmap",
            ));
        };
        Ok(config.native.get_show_values())
    }

    fn bar_align(slf: &Bound<'_, Self>, align: &str) -> PyResult<()> {
        let align = match align {
            "center" => core::plots::BarAlign::Center,
            "start" => core::plots::BarAlign::Start,
            "end" => core::plots::BarAlign::End,
            other => return Err(PyTypeError::new_err(format!("bar_align must be center, start or end; got {other:?}"))),
        };
        Self::update(slf, |native| {
            map_kinds!(native, [Bar, HorizontalBar, StackedBar, StackedHorizontalBar],
                plot => plot.bar_align(align))
        })
    }

    fn get_bar_align(&self) -> PyResult<&'static str> {
        let native = native_snapshot(self.native.as_ref())?;
        let align = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_bar_align(),
            NativePlot::HorizontalBar(config) => config.native.get_bar_align(),
            NativePlot::StackedBar(config) => config.native.get_bar_align(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_bar_align(),
            _ => return Err(PyTypeError::new_err("this family has no bar alignment")),
        };
        Ok(align.name())
    }

    fn spacing_value(slf: &Bound<'_, Self>, unit: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::prepare_input(slf, |native, roots| {
            let (spacing, roots) = input::bar_controls::from_roots_spacing(roots, slf.py(), unit, value)?;
            let native = map_kinds!(native.clone(), [Bar, HorizontalBar],
                plot => plot.spacing(spacing))?;
            Ok(PreparedPlot { native, roots })
        })
    }

    fn get_spacing(&self) -> PyResult<crate::values::bar::PyBarSpacing> {
        let native = native_snapshot(self.native.as_ref())?;
        let spacing = match native.as_ref() {
            NativePlot::Bar(config) => config.native.get_spacing().clone(),
            NativePlot::HorizontalBar(config) => config.native.get_spacing().clone(),
            NativePlot::StackedBar(config) => config.native.get_spacing().clone(),
            NativePlot::StackedHorizontalBar(config) => config.native.get_spacing().clone(),
            _ => return Err(PyTypeError::new_err("this family has no bar spacing")),
        };
        Ok(crate::values::bar::PyBarSpacing { native: spacing })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.roots.traverse(&visit)?;
        self.inputs.traverse(&visit)
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            (
                owner.native.take(),
                std::mem::take(&mut owner.roots),
                std::mem::take(&mut owner.inputs),
            )
        };
        drop(retired);
        Ok(())
    }
    }
}

fn optional_panel_theme(value: &Bound<'_, PyAny>) -> PyResult<Option<core::Theme>> {
    if value.is_none() {
        return Ok(None);
    }
    Ok(Some(value.extract::<PyRef<'_, PyTheme>>()?.native.clone()))
}

// Keep the two exact-family matches in separate frames. Expanding every
// source inside every host arm reserves stack space for all pairs in debug builds.
fn attach_overlay<K: kind::ExactFamily>(
    host: core::Plot<K>,
    source: &NativePlot,
    options: core::elements::Overlay,
) -> core::Result<core::Plot<K>> {
    all_families!(call_configs, source, config =>
        host.overlay_with(config.native.clone(), options))
}

fn select_panel_target(
    native: &NativePlot,
    selection: &core::layout::PanelSelection,
) -> PyResult<core::elements::ViewTarget> {
    all_families!(call_configs, native, config =>
        config.native.select_panels(selection).map_err(crate::native_error))
}

fn append_guide(native: NativePlot, guide: core::elements::GuideSpec) -> PyResult<NativePlot> {
    try_map_capability!(Guides, native, plot =>
        guide.validate_target(&plot).map(|()| plot.guide(guide)))
}
