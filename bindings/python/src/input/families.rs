//! Exact-family constructor calls. Argument records exist only during preparation.

use lichtung_plot::{self as core, kind, Plot};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use super::binding::{self, Source};
use super::columns::{self, Scalar};
use super::{Config, InputRoots, Origin, Prepared};

macro_rules! arguments {
    ($name:ident {
        $first:ident: &$a:lifetime Bound<$py:lifetime, PyAny>
        $(, $field:ident: $ty:ty)* $(,)?
    }) => {
        #[derive(Clone, Copy)]
        pub(crate) struct $name<$a, $py> {
            pub(crate) $first: &$a Bound<$py, PyAny>,
            $(pub(crate) $field: $ty,)*
        }
    };
}

arguments!(DensityArgs {
    value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>,
    group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(DensityCurveArgs {
    x: &'a Bound<'py, PyAny>,
    density: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>,
    group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(EcdfArgs {
    samples: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>,
    group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(SummaryLineArgs {
    x: &'a Bound<'py, PyAny>,
    value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>,
    group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(QqArgs { value: &'a Bound<'py, PyAny> });
arguments!(PointIntervalArgs {
    category: &'a Bound<'py, PyAny>, estimate: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>, upper: &'a Bound<'py, PyAny>,
});
arguments!(LineArgs {
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
    by_row_position: bool, numeric_only: bool, unset: &'a Bound<'py, PyAny>,
});
arguments!(TrajectoryArgs {
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>, group: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>,
});
arguments!(CoordinatePairArgs {
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>, hue: Option<&'a Bound<'py, PyAny>>,
});
arguments!(LinePathArgs {
    series: &'a Bound<'py, PyAny>,
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>, group: Option<&'a Bound<'py, PyAny>>,
    hue: Option<&'a Bound<'py, PyAny>>,
});
#[derive(Clone, Copy)]
pub(crate) struct StepArgs<'a, 'py> {
    pub(crate) x: &'a Bound<'py, PyAny>,
    pub(crate) y: &'a Bound<'py, PyAny>,
    pub(crate) where_: core::plots::StepWhere,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct StairsArgs<'a, 'py> {
    pub(crate) edges: &'a Bound<'py, PyAny>,
    pub(crate) values: &'a Bound<'py, PyAny>,
    pub(crate) baseline: Option<&'a Bound<'py, PyAny>>,
    pub(crate) fill: bool,
    pub(crate) close_chord: bool,
    pub(crate) orientation: core::coordinates::Orientation,
    pub(crate) indexed: bool,
    pub(crate) unset: &'a Bound<'py, PyAny>,
}
arguments!(StemArgs {
    position: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(HorizonArgs {
    x: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(AreaArgs {
    x: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
});
#[derive(Clone, Copy)]
pub(crate) struct RibbonArgs<'a, 'py> {
    pub(crate) x: &'a Bound<'py, PyAny>,
    pub(crate) lower: &'a Bound<'py, PyAny>,
    pub(crate) upper: &'a Bound<'py, PyAny>,
    pub(crate) where_: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone)]
pub(crate) struct FillBetweenArgs<'a, 'py> {
    pub(crate) x: &'a Bound<'py, PyAny>,
    pub(crate) first: &'a Bound<'py, PyAny>,
    pub(crate) second: &'a Bound<'py, PyAny>,
    pub(crate) condition: Option<core::plots::FillCondition>,
    pub(crate) where_: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct ErrorbarArgs<'a, 'py> {
    pub(crate) x: &'a Bound<'py, PyAny>,
    pub(crate) y: &'a Bound<'py, PyAny>,
    pub(crate) arms: Option<&'a Bound<'py, PyAny>>,
    pub(crate) xerr: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_minus: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_plus: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_lower: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_upper: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_lower_only: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_upper_only: Option<&'a Bound<'py, PyAny>>,
    pub(crate) x_error_unit: Option<&'a Bound<'py, PyAny>>,
    pub(crate) yerr: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_minus: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_plus: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_lower: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_upper: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_lower_only: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_upper_only: Option<&'a Bound<'py, PyAny>>,
    pub(crate) y_error_unit: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
arguments!(StripArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(RugplotArgs {
    value: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
});
#[derive(Clone, Copy)]
pub(crate) struct EventplotArgs<'a, 'py> {
    pub(crate) time: Option<&'a Bound<'py, PyAny>>,
    pub(crate) lane: Option<&'a Bound<'py, PyAny>>,
    pub(crate) event_sets: Option<&'a Bound<'py, PyAny>>,
    pub(crate) line_offsets: Option<&'a Bound<'py, PyAny>>,
    pub(crate) line_lengths: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct DotplotArgs<'a, 'py> {
    pub(crate) value: Option<&'a Bound<'py, PyAny>>,
    pub(crate) centers: Option<&'a Bound<'py, PyAny>>,
    pub(crate) edges: Option<&'a Bound<'py, PyAny>>,
    pub(crate) counts: Option<&'a Bound<'py, PyAny>>,
    pub(crate) quantile_values: Option<&'a Bound<'py, PyAny>>,
    pub(crate) quantile_probabilities: Option<&'a Bound<'py, PyAny>>,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct TimelineArgs<'a, 'py> {
    pub(crate) start: &'a Bound<'py, PyAny>,
    pub(crate) end: Option<&'a Bound<'py, PyAny>>,
    pub(crate) duration: Option<&'a Bound<'py, PyAny>>,
    pub(crate) lane: Option<&'a Bound<'py, PyAny>>,
    pub(crate) lane_lower: Option<&'a Bound<'py, PyAny>>,
    pub(crate) lane_height: Option<&'a Bound<'py, PyAny>>,
    pub(crate) overlap: core::plots::TimelineOverlap,
    pub(crate) hue: Option<&'a Bound<'py, PyAny>>,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct MembershipArgs<'a, 'py> {
    pub(crate) membership: Option<&'a Bound<'py, PyAny>>,
    pub(crate) sets: Option<&'a Bound<'py, PyAny>>,
    pub(crate) set_keys: Option<&'a Bound<'py, PyAny>>,
    pub(crate) flags: Option<&'a Bound<'py, PyAny>>,
    pub(crate) intersections: Option<&'a Bound<'py, PyAny>>,
    pub(crate) intersection_mass: Option<&'a Bound<'py, PyAny>>,
    pub(crate) count_mode: Option<&'a Bound<'py, PyAny>>,
    pub(crate) unit: Option<&'a Bound<'py, PyAny>>,
    pub(crate) weights: Option<&'a Bound<'py, PyAny>>,
    pub(crate) source_rows: Option<&'a Bound<'py, PyAny>>,
}
#[derive(Clone, Copy)]
pub(crate) struct OhlcArgs<'a, 'py> {
    pub(crate) time: &'a Bound<'py, PyAny>,
    pub(crate) open: &'a Bound<'py, PyAny>,
    pub(crate) high: &'a Bound<'py, PyAny>,
    pub(crate) low: &'a Bound<'py, PyAny>,
    pub(crate) close: &'a Bound<'py, PyAny>,
    pub(crate) style: core::plots::OhlcStyle,
    pub(crate) bar_width: Option<&'a Bound<'py, PyAny>>,
}
arguments!(InteractionArgs {
    condition: &'a Bound<'py, PyAny>, estimate: &'a Bound<'py, PyAny>,
    group: &'a Bound<'py, PyAny>, lower: &'a Bound<'py, PyAny>,
    upper: &'a Bound<'py, PyAny>, hue: Option<&'a Bound<'py, PyAny>>,
});
arguments!(CoefficientArgs {
    term: &'a Bound<'py, PyAny>, estimate: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>, upper: &'a Bound<'py, PyAny>,
    unset: &'a Bound<'py, PyAny>,
});
arguments!(ForestArgs {
    term: &'a Bound<'py, PyAny>, estimate: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>, upper: &'a Bound<'py, PyAny>,
    reference: &'a Bound<'py, PyAny>,
});
pub(crate) struct DumbbellArgs<'a, 'py> {
    pub(crate) category: &'a Bound<'py, PyAny>,
    pub(crate) left: &'a Bound<'py, PyAny>,
    pub(crate) right: &'a Bound<'py, PyAny>,
    pub(crate) endpoints: core::plots::DumbbellEndpoints,
    pub(crate) group: Option<&'a Bound<'py, PyAny>>,
}
arguments!(HeatmapArgs {
    grid: &'a Bound<'py, PyAny>, x: &'a Bound<'py, PyAny>,
    y: &'a Bound<'py, PyAny>, fill: &'a Bound<'py, PyAny>,
    unset: &'a Bound<'py, PyAny>,
});
#[derive(Clone, Copy)]
pub(crate) struct CalendarHeatmapArgs<'a, 'py> {
    pub(crate) dates: &'a Bound<'py, PyAny>,
    pub(crate) values: &'a Bound<'py, PyAny>,
    pub(crate) week_start: core::plots::WeekStart,
    pub(crate) month_borders: bool,
    pub(crate) aggregate: Option<core::plots::CalendarAggregate>,
    pub(crate) timezone: Option<&'a Bound<'py, PyAny>>,
    pub(crate) locale: Option<&'a str>,
    pub(crate) show_values: bool,
}
arguments!(BarArgs {
    category: &'a Bound<'py, PyAny>, samples: &'a Bound<'py, PyAny>,
    estimate: &'a Bound<'py, PyAny>, lower: &'a Bound<'py, PyAny>,
    upper: &'a Bound<'py, PyAny>, interval: &'a Bound<'py, PyAny>, error_bar: &'a Bound<'py, PyAny>,
    statistic: &'a Bound<'py, PyAny>, series: Option<&'a Bound<'py, PyAny>>,
    unset: &'a Bound<'py, PyAny>,
});
arguments!(HorizontalBarArgs {
    category: &'a Bound<'py, PyAny>, samples: &'a Bound<'py, PyAny>,
    estimate: &'a Bound<'py, PyAny>, lower: &'a Bound<'py, PyAny>,
    upper: &'a Bound<'py, PyAny>, interval: &'a Bound<'py, PyAny>, error_bar: &'a Bound<'py, PyAny>,
    statistic: &'a Bound<'py, PyAny>, series: Option<&'a Bound<'py, PyAny>>,
    unset: &'a Bound<'py, PyAny>,
});
arguments!(BarCountsArgs {
    category: &'a Bound<'py, PyAny>,
    weights: Option<&'a Bound<'py, PyAny>>,
    series: Option<&'a Bound<'py, PyAny>>,
});
arguments!(BarHeightsArgs {
    category: &'a Bound<'py, PyAny>, height: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>, upper: &'a Bound<'py, PyAny>,
    minus: &'a Bound<'py, PyAny>, plus: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, unset: &'a Bound<'py, PyAny>,
});
arguments!(BarSpansArgs {
    category: &'a Bound<'py, PyAny>, start: &'a Bound<'py, PyAny>,
    end: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>, upper: &'a Bound<'py, PyAny>,
    minus: &'a Bound<'py, PyAny>, plus: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, unset: &'a Bound<'py, PyAny>,
});
arguments!(StackedBarArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: &'a Bound<'py, PyAny>,
});
arguments!(StackedHorizontalBarArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: &'a Bound<'py, PyAny>,
});
arguments!(BoxplotArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, by_column_name: bool,
    numeric_only: bool, unset: &'a Bound<'py, PyAny>,
});
arguments!(BoxplotSummaryArgs {
    category: &'a Bound<'py, PyAny>,
    q1: &'a Bound<'py, PyAny>, median: &'a Bound<'py, PyAny>, q3: &'a Bound<'py, PyAny>,
    low: &'a Bound<'py, PyAny>, high: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>,
    mean: Option<&'a Bound<'py, PyAny>>,
    notch_lower: Option<&'a Bound<'py, PyAny>>, notch_upper: Option<&'a Bound<'py, PyAny>>,
    lower_fence: Option<&'a Bound<'py, PyAny>>, upper_fence: Option<&'a Bound<'py, PyAny>>,
});
arguments!(BoxenplotArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, by_column_name: bool,
    numeric_only: bool, unset: &'a Bound<'py, PyAny>,
});
arguments!(BoxenplotSummaryArgs {
    category: &'a Bound<'py, PyAny>,
    level: &'a Bound<'py, PyAny>,
    lower: &'a Bound<'py, PyAny>,
    upper: &'a Bound<'py, PyAny>,
    median: &'a Bound<'py, PyAny>,
});
arguments!(ViolinArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, by_column_name: bool,
    numeric_only: bool, unset: &'a Bound<'py, PyAny>,
});
arguments!(ViolinCurvesArgs {
    category: &'a Bound<'py, PyAny>, coordinate: &'a Bound<'py, PyAny>,
    density: &'a Bound<'py, PyAny>, series: Option<&'a Bound<'py, PyAny>>,
});
arguments!(RidgelineArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>,
});
arguments!(RaincloudArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    series: Option<&'a Bound<'py, PyAny>>, by_column_name: bool, numeric_only: bool,
    q1: &'a Bound<'py, PyAny>, median: &'a Bound<'py, PyAny>, q3: &'a Bound<'py, PyAny>,
    density_data: Option<&'a Bound<'py, PyAny>>,
    density_category: &'a Bound<'py, PyAny>, density_y: &'a Bound<'py, PyAny>,
    normalized_width: &'a Bound<'py, PyAny>,
    point_data: Option<&'a Bound<'py, PyAny>>,
    point_category: &'a Bound<'py, PyAny>, point_y: &'a Bound<'py, PyAny>,
    normalized_strip: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, density_hue: Option<&'a Bound<'py, PyAny>>,
    point_hue: Option<&'a Bound<'py, PyAny>>, unset: &'a Bound<'py, PyAny>,
});
arguments!(HistogramArgs {
    samples: &'a Bound<'py, PyAny>,
    bin_lower: &'a Bound<'py, PyAny>, bin_upper: &'a Bound<'py, PyAny>,
    bin_height: &'a Bound<'py, PyAny>, decade_widths: &'a Bound<'py, PyAny>, bin_stat: Option<core::stats::HistogramStat>,
    value_dimension: Option<&'a str>, height_dimension: Option<&'a str>,
    kde_data: Option<&'a Bound<'py, PyAny>>,
    kde_x: &'a Bound<'py, PyAny>, kde_y: &'a Bound<'py, PyAny>,
    rug_data: Option<&'a Bound<'py, PyAny>>,
    rug_x: &'a Bound<'py, PyAny>, rug_baseline: &'a Bound<'py, PyAny>,
    rug_top: &'a Bound<'py, PyAny>, unset: &'a Bound<'py, PyAny>,
});
arguments!(DataEllipseArgs {
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>, weights: Option<&'a Bound<'py, PyAny>>,
    group: Option<&'a Bound<'py, PyAny>>, method: &'a str, level: Option<f64>,
    radius: Option<f64>, radius_unit: Option<&'a str>, center: Option<[f64; 2]>,
    nu: Option<f64>, tolerance: Option<f64>, max_iterations: Option<usize>,
});
arguments!(CovarianceEllipseArgs{x:&'a Bound<'py,PyAny>,y:&'a Bound<'py,PyAny>,n_std:&'a Bound<'py,PyAny>,weights:Option<&'a Bound<'py,PyAny>>,group:Option<&'a Bound<'py,PyAny>>});
arguments!(RegressionArgs { x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny> });
arguments!(MarginalArgs {
    x: &'a Bound<'py, PyAny>, y: &'a Bound<'py, PyAny>,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
});
arguments!(MatrixArgs {
    variables: &'a Bound<'py, PyAny>, numeric_only: bool,
    x_vars: &'a Bound<'py, PyAny>, y_vars: &'a Bound<'py, PyAny>, corner: bool,
    hue: Option<&'a Bound<'py, PyAny>>, group: Option<&'a Bound<'py, PyAny>>,
    unset: &'a Bound<'py, PyAny>,
});
arguments!(BeeswarmArgs {
    category: &'a Bound<'py, PyAny>, value: &'a Bound<'py, PyAny>,
    color: Option<&'a Bound<'py, PyAny>>,
});
arguments!(WaterfallArgs {
    category: &'a Bound<'py, PyAny>,
    delta: Option<&'a Bound<'py, PyAny>>,
    value: Option<&'a Bound<'py, PyAny>>,
    measure: Option<&'a Bound<'py, PyAny>>,
    series: Option<&'a Bound<'py, PyAny>>,
    base: Option<&'a Bound<'py, PyAny>>,
});

pub(super) fn required(values: &[(&str, &Bound<'_, PyAny>)]) -> PyResult<()> {
    for (name, value) in values {
        if value.is_none() {
            return Err(PyTypeError::new_err(format!(
                "{name} is required and cannot be None"
            )));
        }
    }
    Ok(())
}

pub(super) fn present(value: &Bound<'_, PyAny>, unset: &Bound<'_, PyAny>) -> bool {
    !value.is(unset)
}

pub(super) fn pair(
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    if present(lower, unset) != present(upper, unset) {
        return Err(PyTypeError::new_err(
            "lower and upper must be supplied together",
        ));
    }
    if present(lower, unset) {
        required(&[("lower", lower), ("upper", upper)])?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(super) fn context<'py>(
    data: Option<&Bound<'py, PyAny>>,
) -> PyResult<(Option<Source<'py>>, InputRoots)> {
    let data = data.filter(|data| !data.is_none());
    let source = data.map(Source::new).transpose()?;
    Ok((
        source,
        InputRoots {
            source: data.map(|data| data.clone().unbind()),
            source_ref: data.map(|_| lichtung_plot::data::DataSourceRef::capture()),
            ..InputRoots::default()
        },
    ))
}

pub(super) fn finish<K: kind::Marker>(
    config: Config<K>,
    roots: InputRoots,
    aliases: Vec<(String, String)>,
) -> Prepared<K> {
    Prepared {
        config: binding::defaults(config, &roots, aliases),
        roots,
    }
}

pub(super) fn from_nd<K: kind::Marker>(adapter: nd::PlotAdapter<'_, K>) -> Config<K> {
    let (native, metadata) = adapter.into_parts();
    Config {
        native,
        origin: Origin::Nd(metadata),
    }
}

pub(super) fn from_pl<K: kind::Marker>(adapter: pl::PlotAdapter<'_, K>) -> Config<K> {
    let (native, metadata) = adapter.into_parts();
    Config {
        native,
        origin: Origin::Polars(metadata),
    }
}

fn native_call(data: Option<&Bound<'_, PyAny>>, values: &[&Bound<'_, PyAny>]) -> PyResult<bool> {
    if data.is_some_and(|data| !data.is_none()) {
        return Ok(false);
    }
    for value in values {
        if !binding::flat_native(value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// Only scalar records use prebound native columns. Each role was admitted as a
// single variable; these constructors have no wide/grid repetition to bypass.
// Shape-owning constructors and row/shape-sensitive edits use ordinary inputs.
macro_rules! bind_role {
    ($source:expr, $value:expr, $roots:expr, $aliases:expr, $role:ident, numeric) => {
        Scalar::prepare(
            $source,
            $value,
            super::array::Role::Numeric,
            stringify!($role),
            $roots,
            $aliases,
        )?
        .numeric(stringify!($role))
    };
    ($source:expr, $value:expr, $roots:expr, $aliases:expr, $role:ident, category) => {
        Scalar::prepare(
            $source,
            $value,
            super::array::Role::Category,
            stringify!($role),
            $roots,
            $aliases,
        )?
        .category(stringify!($role))
    };
    ($source:expr, $value:expr, $roots:expr, $aliases:expr, $role:ident, discrete_key) => {
        Scalar::prepare(
            $source,
            $value,
            super::array::Role::DiscreteKey,
            stringify!($role),
            $roots,
            $aliases,
        )?
        .discrete_key(stringify!($role))
    };
    ($source:expr, $value:expr, $roots:expr, $aliases:expr, $role:ident, axis) => {
        columns::axis($source, $value, stringify!($role), $roots, $aliases)
    };
}

macro_rules! record {
    ($function:ident, $args:ident, $kind:ident, $method:ident,
        ($($field:ident: $role:ident),+), ($($policy:ident),*), $native:expr,
        ($($optional:ident => $attach:ident),*)) => {
        pub(crate) fn $function(
            data: Option<&Bound<'_, PyAny>>, args: $args<'_, '_>,
        ) -> PyResult<Prepared<kind::$kind>> {
            required(&[$((stringify!($field), args.$field)),+])?;
            $(let $policy = columns::literal(args.$policy, stringify!($policy))?;)*
            let native = native_call(data, &[$(args.$field),+])?;
            let (source, mut roots) = context(data)?;
            let polars = columns::polars_route(source.as_ref(), &[$(args.$field),+])?;
            let mut aliases = Vec::new();
            $(let $field = bind_role!(source.as_ref(), args.$field, &mut roots,
                &mut aliases, $field, $role)?;)+
            let config = if native {
                Config { native: $native, origin: Origin::Core }
            } else if polars {
                from_pl(pl::$kind::$method($($field,)+ $($policy),*).map_err(super::pl_error)?)
            } else {
                from_nd(nd::$kind::$method($($field,)+ $($policy),*).map_err(super::nd_error)?)
            };
            $(let config = super::channels::$attach(config, source.as_ref(), &mut roots, &mut aliases, args.$optional)?;)*
            if let Some(source) = &source { source.verify()?; }
            Ok(finish(config, roots, aliases))
        }
    };
}

record!(density, DensityArgs, Density, new, (value: numeric), (), Plot::density(value), (hue => initial_hue, group => initial_group));
record!(density_curve, DensityCurveArgs, Density, curve, (x: numeric, density: numeric), (), Plot::density_curve(x, density), (hue => initial_hue, group => initial_group));
record!(ecdf, EcdfArgs, Ecdf, new, (samples: numeric), (), Plot::ecdf(samples), (hue => initial_hue, group => initial_group));
record!(rugplot, RugplotArgs, Rugplot, new, (value: axis), (), Plot::rugplot(value), (hue => initial_hue, group => initial_group));
record!(horizon,HorizonArgs,Horizon,new,(x:axis,value:numeric),(),Plot::horizon(x,value),(group=>initial_group));
record!(area, AreaArgs, Area, new, (x: axis, value: numeric), (), Plot::area(x, value), (hue => initial_hue, group => initial_group));

fn bind_where_mask(
    roots: &mut InputRoots,
    value: &Bound<'_, PyAny>,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::BooleanValues> {
    if let Ok(native) = value.extract::<PyRef<'_, crate::values::data::PyBooleanValues>>() {
        return Ok(native.native.clone());
    }
    super::channels::Booleans::prepare_for(roots, value, true, "where", "where", aliases)?.native()
}

pub(crate) fn ribbon(
    data: Option<&Bound<'_, PyAny>>,
    args: RibbonArgs<'_, '_>,
) -> PyResult<Prepared<kind::Ribbon>> {
    required(&[("x", args.x), ("lower", args.lower), ("upper", args.upper)])?;
    let native = native_call(data, &[args.x, args.lower, args.upper])?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[args.x, args.lower, args.upper])?;
    let mut aliases = Vec::new();
    let x = bind_role!(source.as_ref(), args.x, &mut roots, &mut aliases, x, axis)?;
    let lower = bind_role!(
        source.as_ref(),
        args.lower,
        &mut roots,
        &mut aliases,
        lower,
        numeric
    )?;
    let upper = bind_role!(
        source.as_ref(),
        args.upper,
        &mut roots,
        &mut aliases,
        upper,
        numeric
    )?;
    let mut config = if native {
        Config {
            native: Plot::ribbon(x, lower, upper),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::Ribbon::new(x, lower, upper).map_err(super::pl_error)?)
    } else {
        from_nd(nd::Ribbon::new(x, lower, upper).map_err(super::nd_error)?)
    };
    if let Some(mask_arg) = args.where_ {
        let mask = bind_where_mask(&mut roots, mask_arg, &mut aliases)?;
        config.native = config.native.where_true(mask);
    }
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn fill_between(
    data: Option<&Bound<'_, PyAny>>,
    args: FillBetweenArgs<'_, '_>,
) -> PyResult<Prepared<kind::FillBetween>> {
    if args.condition.is_some() && args.where_.is_some() {
        return Err(crate::data_error(
            "fill_between: choose either condition or where, not both",
        ));
    }
    required(&[
        ("x", args.x),
        ("first", args.first),
        ("second", args.second),
    ])?;
    let native = native_call(data, &[args.x, args.first, args.second])?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[args.x, args.first, args.second])?;
    let mut aliases = Vec::new();
    let x = bind_role!(source.as_ref(), args.x, &mut roots, &mut aliases, x, axis)?;
    let first = bind_role!(
        source.as_ref(),
        args.first,
        &mut roots,
        &mut aliases,
        first,
        numeric
    )?;
    let second = bind_role!(
        source.as_ref(),
        args.second,
        &mut roots,
        &mut aliases,
        second,
        numeric
    )?;
    let mut config = if native {
        Config {
            native: Plot::fill_between(x, first, second),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::FillBetween::new(x, first, second).map_err(super::pl_error)?)
    } else {
        from_nd(nd::FillBetween::new(x, first, second).map_err(super::nd_error)?)
    };
    if let Some(cond) = args.condition {
        config.native = config.native.condition(cond);
    } else if let Some(mask_arg) = args.where_ {
        let mask = bind_where_mask(&mut roots, mask_arg, &mut aliases)?;
        config.native = config.native.where_true(mask);
    }
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn ribbon_where(
    config: &Config<kind::Ribbon>,
    roots: &InputRoots,
    mask: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Ribbon>> {
    let mut staged = roots.stage(mask.py())?;
    let mut aliases = Vec::new();
    let values = bind_where_mask(&mut staged, mask, &mut aliases)?;
    let mut next = config.clone();
    next.native = next.native.where_true(values);
    Ok(finish(next, staged, aliases))
}

pub(crate) fn fill_between_where(
    config: &Config<kind::FillBetween>,
    roots: &InputRoots,
    mask: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::FillBetween>> {
    let mut staged = roots.stage(mask.py())?;
    let mut aliases = Vec::new();
    let values = bind_where_mask(&mut staged, mask, &mut aliases)?;
    let mut next = config.clone();
    next.native = next.native.where_true(values);
    Ok(finish(next, staged, aliases))
}

fn bind_event_set_times(
    table: Option<&Source<'_>>,
    times: &Bound<'_, PyAny>,
    local: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::AxisValues> {
    if table.is_none()
        && (times.is_instance_of::<pyo3::types::PyList>()
            || times.is_instance_of::<pyo3::types::PyTuple>())
        && times.len()? == 0
    {
        return Ok(core::data::AxisValues::Numeric(core::NumericValues::new(
            "time",
            Vec::<f64>::new(),
        )));
    }
    bind_role!(table, times, local, aliases, time, axis)
}

fn bind_event_sets<'py>(
    sets: &Bound<'py, PyAny>,
    inputs: &mut KeyedBindings<'py>,
) -> PyResult<Vec<(core::data::RawKey, core::data::AxisValues)>> {
    let items = sets
        .hasattr("items")?
        .then(|| sets.call_method0("items"))
        .transpose()?;
    inputs.bind(
        items.as_ref().unwrap_or(sets),
        "event_sets",
        bind_event_set_times,
    )
}

pub(crate) fn eventplot(
    data: Option<&Bound<'_, PyAny>>,
    args: EventplotArgs<'_, '_>,
) -> PyResult<Prepared<kind::Eventplot>> {
    let EventplotArgs {
        time,
        lane,
        event_sets,
        line_offsets,
        line_lengths,
        hue,
        group,
    } = args;
    let mut inputs = KeyedBindings::default();
    let (table, mut roots) = context(data)?;
    let mut native = if let Some(sets) = event_sets {
        if table.is_some() || time.is_some() || lane.is_some() {
            return Err(PyTypeError::new_err(
                "event_sets supplies its own data, time, and lanes; do not also pass data, time, or lane",
            ));
        }
        Plot::eventplot_sets(bind_event_sets(sets, &mut inputs)?).map_err(crate::native_error)?
    } else {
        let time = time.ok_or_else(|| {
            PyTypeError::new_err("eventplot requires either time=... or event_sets=...")
        })?;
        let times = bind_role!(
            table.as_ref(),
            time,
            &mut roots,
            &mut inputs.aliases,
            time,
            axis
        )?;
        let mut plot = Plot::eventplot(times);
        if let Some(lane) = lane {
            let lanes = bind_role!(
                table.as_ref(),
                lane,
                &mut roots,
                &mut inputs.aliases,
                lane,
                category
            )?;
            plot = plot.lane(lanes).map_err(crate::native_error)?;
        }
        plot
    };
    if let Some(offsets) = line_offsets {
        let values = bind_role!(
            None,
            offsets,
            &mut InputRoots::default(),
            &mut inputs.aliases,
            line_offsets,
            axis
        )?;
        native = native.line_offsets(values).map_err(crate::native_error)?;
    }
    if let Some(lengths) = line_lengths {
        let values = bind_role!(
            None,
            lengths,
            &mut InputRoots::default(),
            &mut inputs.aliases,
            line_lengths,
            axis
        )?;
        native = native.line_lengths(values).map_err(crate::native_error)?;
    }
    let config = Config {
        native,
        origin: Origin::Core,
    };
    let config =
        super::channels::initial_hue(config, table.as_ref(), &mut roots, &mut inputs.aliases, hue)?;
    let config = super::channels::initial_group(
        config,
        table.as_ref(),
        &mut roots,
        &mut inputs.aliases,
        group,
    )?;
    if let Some(source) = table {
        source.verify()?;
    }
    inputs.finish(config, roots)
}

pub(crate) fn eventplot_lane(
    config: &Config<kind::Eventplot>,
    roots: &InputRoots,
    lane: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Eventplot>> {
    let mut staged = roots.stage(lane.py())?;
    let table = staged
        .source
        .as_ref()
        .map(|obj| Source::new(obj.bind(lane.py())))
        .transpose()?;
    let mut aliases = Vec::new();
    let lanes = bind_role!(
        table.as_ref(),
        lane,
        &mut staged,
        &mut aliases,
        lane,
        category
    )?;
    if let Some(table) = table {
        table.verify()?;
    }
    let mut next = config.clone();
    next.native = next.native.lane(lanes).map_err(crate::native_error)?;
    Ok(finish(next, staged, aliases))
}

pub(crate) fn eventplot_line_offsets(
    config: &Config<kind::Eventplot>,
    roots: &InputRoots,
    offsets: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Eventplot>> {
    let staged = roots.stage(offsets.py())?;
    let mut local = InputRoots::default();
    let mut aliases = Vec::new();
    let offsets = bind_role!(None, offsets, &mut local, &mut aliases, line_offsets, axis)?;
    let mut next = config.clone();
    next.native = next
        .native
        .line_offsets(offsets)
        .map_err(crate::native_error)?;
    Ok(finish(next, staged, aliases))
}

pub(crate) fn eventplot_line_lengths(
    config: &Config<kind::Eventplot>,
    roots: &InputRoots,
    lengths: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Eventplot>> {
    let staged = roots.stage(lengths.py())?;
    let mut local = InputRoots::default();
    let mut aliases = Vec::new();
    let lengths = bind_role!(None, lengths, &mut local, &mut aliases, line_lengths, axis)?;
    let mut next = config.clone();
    next.native = next
        .native
        .line_lengths(lengths)
        .map_err(crate::native_error)?;
    Ok(finish(next, staged, aliases))
}

pub(crate) fn waffle(
    data: Option<&Bound<'_, PyAny>>,
    category: &Bound<'_, PyAny>,
    count: Option<&Bound<'_, PyAny>>,
    mass: Option<&Bound<'_, PyAny>>,
) -> PyResult<Prepared<kind::Waffle>> {
    required(&[("category", category)])?;
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let source = source.as_ref();
    let category = Scalar::prepare(
        source,
        category,
        super::array::Role::DiscreteKey,
        "category",
        &mut roots,
        &mut aliases,
    )?
    .discrete_key("category")?;
    let input = match (count, mass) {
        (Some(n), None) => core::plots::WaffleInput::counts(
            category,
            super::panel::capture_id(source, n, "count", "count", &mut roots, &mut aliases)?,
        ),
        (None, Some(v)) => core::plots::WaffleInput::mass(
            category,
            bind_role!(source, v, &mut roots, &mut aliases, mass, numeric)?,
        ),
        _ => {
            return Err(PyTypeError::new_err(
                "waffle requires exactly one of count or mass",
            ))
        }
    };
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(finish(
        Config {
            native: Plot::waffle(input),
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}

fn dotplot_config(
    data: Option<&Bound<'_, PyAny>>,
    source: Option<&Source<'_>>,
    args: DotplotArgs<'_, '_>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Config<kind::Dotplot>> {
    let DotplotArgs {
        value,
        centers,
        edges,
        counts,
        quantile_values,
        quantile_probabilities,
        ..
    } = args;
    if let Some(val_arg) = value {
        if counts.is_some() {
            return Err(crate::data_error(
                "dotplot: counts applies only to supplied centers or edges; use weights=... with weight_kind='frequency' for sample observations",
            ));
        }
        let native = native_call(data, &[val_arg])?;
        let polars = columns::polars_route(source, &[val_arg])?;
        let bound = bind_role!(source, val_arg, roots, aliases, value, numeric)?;
        return Ok(if native {
            Config {
                native: Plot::dotplot(bound),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(pl::Dotplot::new(bound).map_err(super::pl_error)?)
        } else {
            from_nd(nd::Dotplot::new(bound).map_err(super::nd_error)?)
        });
    }
    if let Some(centers_arg) = centers {
        let counts_arg = counts
            .ok_or_else(|| PyTypeError::new_err("dotplot: centers=... requires counts=..."))?;
        let centers_bound = bind_role!(source, centers_arg, roots, aliases, centers, numeric)?;
        let counts_bound =
            super::panel::capture_id(source, counts_arg, "counts", "counts", roots, aliases)?;
        return Ok(Config {
            native: Plot::dotplot_bins(centers_bound, counts_bound),
            origin: Origin::Core,
        });
    }
    if let Some(edges_arg) = edges {
        let counts_arg =
            counts.ok_or_else(|| PyTypeError::new_err("dotplot: edges=... requires counts=..."))?;
        if source.is_some() {
            return Err(crate::data_error(
                "dotplot: supplied edges (length b + 1) and counts (length b) cannot be selected from one tabular data source; pass direct sequences or arrays",
            ));
        }
        let edges_bound = bind_role!(None, edges_arg, roots, aliases, edges, numeric)?;
        let counts_bound =
            super::panel::capture_id(None, counts_arg, "counts", "counts", roots, aliases)?;
        return Ok(Config {
            native: Plot::dotplot_bin_edges(edges_bound, counts_bound),
            origin: Origin::Core,
        });
    }
    if counts.is_some() {
        return Err(crate::data_error(
            "dotplot: counts cannot be combined with quantile_values/quantile_probabilities",
        ));
    }
    let probs_arg = quantile_probabilities.ok_or_else(|| {
        PyTypeError::new_err("dotplot: quantile_values=... requires quantile_probabilities=...")
    })?;
    let values_arg = quantile_values.ok_or_else(|| {
        PyTypeError::new_err("dotplot: quantile_probabilities=... requires quantile_values=...")
    })?;
    let probs_bound = bind_role!(
        source,
        probs_arg,
        roots,
        aliases,
        quantile_probabilities,
        numeric
    )?;
    let values_bound = bind_role!(source, values_arg, roots, aliases, quantile_values, numeric)?;
    let plot = Plot::dotplot_quantiles(probs_bound, values_bound).map_err(crate::native_error)?;
    Ok(Config {
        native: plot,
        origin: Origin::Core,
    })
}

pub(crate) fn dotplot(
    data: Option<&Bound<'_, PyAny>>,
    args: DotplotArgs<'_, '_>,
) -> PyResult<Prepared<kind::Dotplot>> {
    let has_value = args.value.is_some();
    let has_centers = args.centers.is_some();
    let has_edges = args.edges.is_some();
    let has_quantiles = args.quantile_values.is_some() || args.quantile_probabilities.is_some();
    let mode_count = usize::from(has_value)
        + usize::from(has_centers)
        + usize::from(has_edges)
        + usize::from(has_quantiles);
    if mode_count > 1 {
        return Err(crate::data_error(
            "dotplot: value, centers+counts, edges+counts, and quantile_values+quantile_probabilities are mutually exclusive",
        ));
    }
    if mode_count == 0 {
        return Err(PyTypeError::new_err(
            "dotplot requires value=..., (centers=..., counts=...), (edges=..., counts=...), or (quantile_values=..., quantile_probabilities=...)",
        ));
    }
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let config = dotplot_config(data, source.as_ref(), args, &mut roots, &mut aliases)?;
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

#[expect(
    clippy::too_many_lines,
    reason = "timeline constructor binds start/end or start/duration plus optional lane or paired lane_extent and hue/group in one atomic pass"
)]
pub(crate) fn timeline(
    data: Option<&Bound<'_, PyAny>>,
    args: TimelineArgs<'_, '_>,
) -> PyResult<Prepared<kind::Timeline>> {
    let TimelineArgs {
        start,
        end,
        duration,
        lane,
        lane_lower,
        lane_height,
        overlap,
        hue,
        group,
    } = args;
    if end.is_some() && duration.is_some() {
        return Err(PyTypeError::new_err(
            "timeline accepts either end=... or duration=..., not both",
        ));
    }
    if end.is_none() && duration.is_none() {
        return Err(PyTypeError::new_err(
            "timeline requires either end=... or duration=...",
        ));
    }
    if lane_lower.is_some() != lane_height.is_some() {
        return Err(PyTypeError::new_err(
            "timeline lane_lower and lane_height must be supplied together as a pair",
        ));
    }
    let mut inputs = KeyedBindings::default();
    let (table, mut roots) = context(data)?;
    let starts = bind_role!(
        table.as_ref(),
        start,
        &mut roots,
        &mut inputs.aliases,
        start,
        axis
    )?;
    let mut native = if let Some(end) = end {
        let ends = bind_role!(
            table.as_ref(),
            end,
            &mut roots,
            &mut inputs.aliases,
            end,
            axis
        )?;
        Plot::timeline(starts, ends)
    } else {
        let duration = duration.expect("checked above");
        let durs = bind_role!(
            table.as_ref(),
            duration,
            &mut roots,
            &mut inputs.aliases,
            duration,
            axis
        )?;
        Plot::timeline_durations(starts, durs)
    };
    native = native.overlap(overlap);
    if let Some(lane) = lane {
        let lanes = bind_role!(
            table.as_ref(),
            lane,
            &mut roots,
            &mut inputs.aliases,
            lane,
            category
        )?;
        native = native.lane(lanes).map_err(crate::native_error)?;
    }
    if let (Some(lower), Some(height)) = (lane_lower, lane_height) {
        let lo = bind_role!(
            table.as_ref(),
            lower,
            &mut roots,
            &mut inputs.aliases,
            lane_lower,
            axis
        )?;
        let ht = bind_role!(
            table.as_ref(),
            height,
            &mut roots,
            &mut inputs.aliases,
            lane_height,
            axis
        )?;
        native = native.lane_extent(lo, ht).map_err(crate::native_error)?;
    }
    let config = Config {
        native,
        origin: Origin::Core,
    };
    let config =
        super::channels::initial_hue(config, table.as_ref(), &mut roots, &mut inputs.aliases, hue)?;
    let config = super::channels::initial_group(
        config,
        table.as_ref(),
        &mut roots,
        &mut inputs.aliases,
        group,
    )?;
    if let Some(source) = table {
        source.verify()?;
    }
    inputs.finish(config, roots)
}

pub(crate) fn parse_calendar_timezone(value: &Bound<'_, PyAny>) -> PyResult<core::data::TimeZone> {
    if let Ok(tz) = value.cast::<crate::values::data::PyTimeZone>() {
        return Ok(tz.get().native.clone());
    }
    if let Ok(raw) = value.extract::<String>() {
        return super::columns::parse_tz_name(&raw);
    }
    if let Ok(key) = value.getattr("key").and_then(|k| k.extract::<String>()) {
        return super::columns::parse_tz_name(&key);
    }
    if let Ok(offset) = value.call_method1("utcoffset", (value.py().None(),)) {
        if !offset.is_none() {
            let secs: f64 = offset.call_method0("total_seconds")?.extract()?;
            if secs.is_finite() && secs.fract() == 0.0 {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "validated integral finite UTC offset in seconds"
                )]
                let whole = secs as i32;
                return core::data::TimeZone::fixed_offset(whole).map_err(crate::native_error);
            }
        }
    }
    Err(PyTypeError::new_err(
        "timezone must be a TimeZone, IANA/offset string, ZoneInfo, or fixed-offset tzinfo",
    ))
}

pub(crate) fn calendar_heatmap(
    data: Option<&Bound<'_, PyAny>>,
    args: CalendarHeatmapArgs<'_, '_>,
) -> PyResult<Prepared<kind::CalendarHeatmap>> {
    let CalendarHeatmapArgs {
        dates,
        values,
        week_start,
        month_borders,
        aggregate,
        timezone,
        locale,
        show_values,
    } = args;
    required(&[("dates", dates), ("values", values)])?;
    let mut inputs = KeyedBindings::default();
    let (table, mut roots) = context(data)?;
    let dates_col = bind_role!(
        table.as_ref(),
        dates,
        &mut roots,
        &mut inputs.aliases,
        dates,
        axis
    )?;
    let values_col = bind_role!(
        table.as_ref(),
        values,
        &mut roots,
        &mut inputs.aliases,
        values,
        numeric
    )?;
    let mut native = Plot::calendar_heatmap(dates_col, values_col)
        .week_start(week_start)
        .month_borders(month_borders)
        .show_values(show_values);
    if let Some(agg) = aggregate {
        native = native.aggregate(agg);
    }
    if let Some(tz) = timezone {
        native = native.timezone(parse_calendar_timezone(tz)?);
    }
    if let Some(loc) = locale {
        native = native.locale(loc).map_err(crate::native_error)?;
    }
    let config = Config {
        native,
        origin: Origin::Core,
    };
    if let Some(source) = table {
        source.verify()?;
    }
    inputs.finish(config, roots)
}

pub(crate) fn timeline_lane(
    config: &Config<kind::Timeline>,
    roots: &InputRoots,
    lane: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Timeline>> {
    let mut staged = roots.stage(lane.py())?;
    let table = staged
        .source
        .as_ref()
        .map(|obj| Source::new(obj.bind(lane.py())))
        .transpose()?;
    let mut aliases = Vec::new();
    let lanes = bind_role!(
        table.as_ref(),
        lane,
        &mut staged,
        &mut aliases,
        lane,
        category
    )?;
    if let Some(table) = table {
        table.verify()?;
    }
    let mut next = config.clone();
    next.native = next.native.lane(lanes).map_err(crate::native_error)?;
    Ok(finish(next, staged, aliases))
}

pub(crate) fn timeline_lane_extent(
    config: &Config<kind::Timeline>,
    roots: &InputRoots,
    lane_lower: &Bound<'_, PyAny>,
    lane_height: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Timeline>> {
    let mut staged = roots.stage(lane_lower.py())?;
    let table = staged
        .source
        .as_ref()
        .map(|obj| Source::new(obj.bind(lane_lower.py())))
        .transpose()?;
    let mut aliases = Vec::new();
    let lower = bind_role!(
        table.as_ref(),
        lane_lower,
        &mut staged,
        &mut aliases,
        lane_lower,
        axis
    )?;
    let height = bind_role!(
        table.as_ref(),
        lane_height,
        &mut staged,
        &mut aliases,
        lane_height,
        axis
    )?;
    if let Some(table) = table {
        table.verify()?;
    }
    let mut next = config.clone();
    next.native = next
        .native
        .lane_extent(lower, height)
        .map_err(crate::native_error)?;
    Ok(finish(next, staged, aliases))
}

pub(crate) fn ohlc(
    data: Option<&Bound<'_, PyAny>>,
    args: OhlcArgs<'_, '_>,
) -> PyResult<Prepared<kind::Ohlc>> {
    let OhlcArgs {
        time,
        open,
        high,
        low,
        close,
        style,
        bar_width,
    } = args;
    let mut inputs = KeyedBindings::default();
    let (table, mut roots) = context(data)?;
    let times = bind_role!(
        table.as_ref(),
        time,
        &mut roots,
        &mut inputs.aliases,
        time,
        axis
    )?;
    let opens = bind_role!(
        table.as_ref(),
        open,
        &mut roots,
        &mut inputs.aliases,
        open,
        numeric
    )?;
    let highs = bind_role!(
        table.as_ref(),
        high,
        &mut roots,
        &mut inputs.aliases,
        high,
        numeric
    )?;
    let lows = bind_role!(
        table.as_ref(),
        low,
        &mut roots,
        &mut inputs.aliases,
        low,
        numeric
    )?;
    let closes = bind_role!(
        table.as_ref(),
        close,
        &mut roots,
        &mut inputs.aliases,
        close,
        numeric
    )?;
    let mut native = Plot::ohlc(times, opens, highs, lows, closes).style(style);
    if let Some(width_any) = bar_width {
        let width = width_any
            .extract::<PyRef<'_, crate::values::bar::PyMarkWidth>>()
            .map_err(|_| {
                PyTypeError::new_err(
                    "ohlc bar_width expects a MarkWidth (e.g. MarkWidth.px(8), MarkWidth.data(0.5), MarkWidth.duration(...)) or None",
                )
            })?;
        native = native.bar_width(width.native.clone());
    }
    let config = Config {
        native,
        origin: Origin::Core,
    };
    if let Some(source) = table {
        source.verify()?;
    }
    inputs.finish(config, roots)
}

pub(crate) struct StageFunnelArgs<'a, 'py> {
    pub(crate) stage: &'a Bound<'py, PyAny>,
    pub(crate) value: &'a Bound<'py, PyAny>,
    pub(crate) series: Option<&'a Bound<'py, PyAny>>,
    pub(crate) encoding: core::plots::StageFunnelEncoding,
    pub(crate) connectors: bool,
    pub(crate) show_values: bool,
    pub(crate) percent_labels: Vec<core::plots::StageFunnelDenominator>,
}

pub(crate) fn stage_funnel(
    data: Option<&Bound<'_, PyAny>>,
    args: StageFunnelArgs<'_, '_>,
) -> PyResult<Prepared<kind::StageFunnel>> {
    required(&[("stage", args.stage), ("value", args.value)])?;
    let mut check_inputs = vec![args.stage, args.value];
    if let Some(series) = args.series.filter(|v| !v.is_none()) {
        check_inputs.push(series);
    }
    let native = native_call(data, &check_inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &check_inputs)?;
    let mut aliases = Vec::new();
    let stage = bind_role!(
        source.as_ref(),
        args.stage,
        &mut roots,
        &mut aliases,
        stage,
        discrete_key
    )?;
    let value = bind_role!(
        source.as_ref(),
        args.value,
        &mut roots,
        &mut aliases,
        value,
        numeric
    )?;
    let series = match args.series.filter(|v| !v.is_none()) {
        Some(series_arg) => Some(bind_role!(
            source.as_ref(),
            series_arg,
            &mut roots,
            &mut aliases,
            series,
            discrete_key
        )?),
        None => None,
    };
    let config = if native {
        let mut plot = Plot::stage_funnel(stage, value)
            .encoding(args.encoding)
            .connectors(args.connectors)
            .show_values(args.show_values)
            .percent_labels(args.percent_labels);
        if let Some(series) = series {
            plot = plot.series(series);
        }
        Config {
            native: plot,
            origin: Origin::Core,
        }
    } else if polars {
        let mut adapter = pl::StageFunnel::new(stage, value)
            .map_err(super::pl_error)?
            .encoding(args.encoding)
            .connectors(args.connectors)
            .show_values(args.show_values)
            .percent_labels(args.percent_labels);
        if let Some(series) = series {
            adapter = adapter.series(series).map_err(super::pl_error)?;
        }
        from_pl(adapter)
    } else {
        let mut adapter = nd::StageFunnel::new(stage, value)
            .map_err(super::nd_error)?
            .encoding(args.encoding)
            .connectors(args.connectors)
            .show_values(args.show_values)
            .percent_labels(args.percent_labels);
        if let Some(series) = series {
            adapter = adapter.series(series).map_err(super::nd_error)?;
        }
        from_nd(adapter)
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}
record!(stem, StemArgs, Stem, new, (position: axis, value: numeric), (), Plot::stem(position, value), (hue => initial_hue, group => initial_group));
record!(strip, StripArgs, Strip, new, (category: axis, value: numeric), (), Plot::strip(category, value), (hue => initial_hue, group => initial_group));
record!(ridgeline, RidgelineArgs, Ridgeline, new, (category: axis, value: numeric), (), Plot::ridgeline(category, value), (series => initial_series));
record!(summary_line, SummaryLineArgs, SummaryLine, new, (x: axis, value: numeric), (), Plot::summary_line(x, value), (hue => initial_hue, group => initial_group));
record!(qq, QqArgs, Qq, new, (value: numeric), (), Plot::qq(value), ());
record!(point_interval, PointIntervalArgs, PointInterval, new,
    (category: axis, estimate: numeric, lower: numeric, upper: numeric), (),
    Plot::point_interval(category, estimate, core::data::Bounds::new(lower, upper)), ());

pub(crate) fn point_interval_levels(
    data: Option<&Bound<'_, PyAny>>,
    category: &Bound<'_, PyAny>,
    estimate: &Bound<'_, PyAny>,
    intervals: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::PointInterval>> {
    required(&[
        ("category", category),
        ("estimate", estimate),
        ("intervals", intervals),
    ])?;
    let bands = intervals
        .extract::<PyRef<'_, crate::values::data::access::PyIntervalBands>>()
        .map_err(|_| {
            crate::data_error("point_interval_levels: intervals must be an IntervalBands instance")
        })?
        .native
        .clone();
    let inputs = vec![category, estimate];
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let category = bind_role!(
        source.as_ref(),
        category,
        &mut roots,
        &mut aliases,
        category,
        axis
    )?;
    let estimate = bind_role!(
        source.as_ref(),
        estimate,
        &mut roots,
        &mut aliases,
        estimate,
        numeric
    )?;
    let config = if native {
        Config {
            native: Plot::point_interval_levels(category, estimate, bands),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::PointInterval::levels(category, estimate, bands).map_err(super::pl_error)?)
    } else {
        from_nd(nd::PointInterval::levels(category, estimate, bands).map_err(super::nd_error)?)
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

fn capture_errorbar_quantity(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::QuantityValues> {
    use pyo3::types::{PyBool, PyFloat, PyInt, PyString};
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(format!(
            "{role} does not accept a Boolean value"
        )));
    }
    if super::selectors::description(value)?.is_some() || value.is_instance_of::<PyString>() {
        if source.is_none() {
            return Err(crate::data_error(format!(
                "{role} column selector requires a data source"
            )));
        }
        let axis = columns::axis(source, value, role, roots, aliases)?;
        return Ok(core::data::QuantityValues::Vector(axis));
    }
    let is_scalar = !binding::direct_container(value)?
        && (value.is_instance_of::<PyFloat>()
            || value.is_instance_of::<PyInt>()
            || crate::input::instance(value, "numpy", "integer")?
            || crate::input::instance(value, "numpy", "floating")?
            || crate::values::data::is_temporal_like(value)?);
    if is_scalar {
        let scalar = crate::values::data::capture_axis_value(value)?;
        return Ok(core::data::QuantityValues::Scalar(scalar));
    }
    let axis = columns::axis(source, value, role, roots, aliases)?;
    Ok(core::data::QuantityValues::Vector(axis))
}

fn capture_errorbar_boolean(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::BooleanBinding> {
    use pyo3::types::PyBool;
    if let Ok(existing) = value.extract::<PyRef<'_, crate::values::error_arms::PyBooleanBinding>>()
    {
        return Ok(existing.native.clone());
    }
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Ok(core::data::BooleanBinding::Fixed(value.extract::<bool>()?));
    }
    let values = super::panel::capture_boolean(source, value, role, role, roots, aliases)?;
    Ok(core::data::BooleanBinding::Values(values))
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "validates mutually exclusive symmetric/offsets/endpoints and optional limit flags for one errorbar axis"
)]
fn build_errorbar_range(
    axis_name: &'static str,
    source: Option<&Source<'_>>,
    sym: Option<&Bound<'_, PyAny>>,
    minus: Option<&Bound<'_, PyAny>>,
    plus: Option<&Bound<'_, PyAny>>,
    lower: Option<&Bound<'_, PyAny>>,
    upper: Option<&Bound<'_, PyAny>>,
    lower_only: Option<&Bound<'_, PyAny>>,
    upper_only: Option<&Bound<'_, PyAny>>,
    unit: Option<&Bound<'_, PyAny>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<core::data::RangeErrors>> {
    let sym = sym.filter(|v| !v.is_none());
    let minus = minus.filter(|v| !v.is_none());
    let plus = plus.filter(|v| !v.is_none());
    let lower = lower.filter(|v| !v.is_none());
    let upper = upper.filter(|v| !v.is_none());
    let lower_only = lower_only.filter(|v| !v.is_none());
    let upper_only = upper_only.filter(|v| !v.is_none());
    let unit = unit.filter(|v| !v.is_none());

    let has_sym = sym.is_some();
    let has_off = minus.is_some() || plus.is_some();
    let has_end = lower.is_some() || upper.is_some();
    let branches = usize::from(has_sym) + usize::from(has_off) + usize::from(has_end);
    if branches > 1 {
        return Err(PyTypeError::new_err(format!(
            "errorbar {axis_name}-axis accepts only one of {axis_name}err, {axis_name}_minus+{axis_name}_plus, or {axis_name}_lower+{axis_name}_upper"
        )));
    }
    if branches == 0 {
        if lower_only.is_some() || upper_only.is_some() || unit.is_some() {
            return Err(PyTypeError::new_err(format!(
                "errorbar {axis_name}_lower_only, {axis_name}_upper_only, and {axis_name}_error_unit require a {axis_name}-axis error specification"
            )));
        }
        return Ok(None);
    }
    if has_off && (minus.is_none() || plus.is_none()) {
        return Err(PyTypeError::new_err(format!(
            "errorbar requires both {axis_name}_minus and {axis_name}_plus"
        )));
    }
    if has_end && (lower.is_none() || upper.is_none()) {
        return Err(PyTypeError::new_err(format!(
            "errorbar requires both {axis_name}_lower and {axis_name}_upper"
        )));
    }

    let mut range = if let Some(v) = sym {
        if let Ok(existing) = v.extract::<PyRef<'_, crate::values::error_arms::PyRangeErrors>>() {
            existing.native.clone()
        } else {
            let role = if axis_name == "x" { "xerr" } else { "yerr" };
            core::data::RangeErrors::symmetric(capture_errorbar_quantity(
                source, v, role, roots, aliases,
            )?)
        }
    } else if let (Some(m), Some(p)) = (minus, plus) {
        let m_role = if axis_name == "x" {
            "x_minus"
        } else {
            "y_minus"
        };
        let p_role = if axis_name == "x" { "x_plus" } else { "y_plus" };
        core::data::RangeErrors::offsets(
            capture_errorbar_quantity(source, m, m_role, roots, aliases)?,
            capture_errorbar_quantity(source, p, p_role, roots, aliases)?,
        )
    } else if let (Some(lo), Some(hi)) = (lower, upper) {
        let lo_role = if axis_name == "x" {
            "x_lower"
        } else {
            "y_lower"
        };
        let hi_role = if axis_name == "x" {
            "x_upper"
        } else {
            "y_upper"
        };
        core::data::RangeErrors::endpoints(
            capture_errorbar_quantity(source, lo, lo_role, roots, aliases)?,
            capture_errorbar_quantity(source, hi, hi_role, roots, aliases)?,
        )
    } else {
        unreachable!("validated single errorbar branch")
    };

    if let Some(lo_flag) = lower_only {
        let role = if axis_name == "x" {
            "x_lower_only"
        } else {
            "y_lower_only"
        };
        range = range.lower_only(capture_errorbar_boolean(
            source, lo_flag, role, roots, aliases,
        )?);
    }
    if let Some(hi_flag) = upper_only {
        let role = if axis_name == "x" {
            "x_upper_only"
        } else {
            "y_upper_only"
        };
        range = range.upper_only(capture_errorbar_boolean(
            source, hi_flag, role, roots, aliases,
        )?);
    }
    if let Some(u) = unit {
        let parsed = if let Ok(py_unit) = u.extract::<PyRef<'_, crate::values::units::PyUnit>>() {
            py_unit.0.clone()
        } else if let Ok(s) = u.extract::<String>() {
            core::units::Unit::parse(&s).map_err(crate::native_error)?
        } else {
            return Err(PyTypeError::new_err(format!(
                "{axis_name}_error_unit must be a Unit or unit expression string"
            )));
        };
        range = range.unit(parsed).map_err(crate::native_error)?;
    }
    Ok(Some(range))
}

#[allow(
    clippy::too_many_lines,
    reason = "binds 2D errorbar centers, per-axis ErrorArms/RangeErrors, hue, and group"
)]
pub(crate) fn errorbar(
    data: Option<&Bound<'_, PyAny>>,
    args: ErrorbarArgs<'_, '_>,
) -> PyResult<Prepared<kind::Errorbar>> {
    required(&[("x", args.x), ("y", args.y)])?;
    let mut inputs = vec![args.x, args.y];
    for opt in [
        args.xerr,
        args.x_minus,
        args.x_plus,
        args.x_lower,
        args.x_upper,
        args.x_lower_only,
        args.x_upper_only,
        args.yerr,
        args.y_minus,
        args.y_plus,
        args.y_lower,
        args.y_upper,
        args.y_lower_only,
        args.y_upper_only,
        args.hue,
        args.group,
    ]
    .into_iter()
    .flatten()
    .filter(|v| !v.is_none())
    {
        inputs.push(opt);
    }
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let x = bind_role!(source.as_ref(), args.x, &mut roots, &mut aliases, x, axis)?;
    let y = bind_role!(source.as_ref(), args.y, &mut roots, &mut aliases, y, axis)?;

    let arms_arg = args.arms.filter(|v| !v.is_none());
    let x_range = build_errorbar_range(
        "x",
        source.as_ref(),
        args.xerr,
        args.x_minus,
        args.x_plus,
        args.x_lower,
        args.x_upper,
        args.x_lower_only,
        args.x_upper_only,
        args.x_error_unit,
        &mut roots,
        &mut aliases,
    )?;
    let y_range = build_errorbar_range(
        "y",
        source.as_ref(),
        args.yerr,
        args.y_minus,
        args.y_plus,
        args.y_lower,
        args.y_upper,
        args.y_lower_only,
        args.y_upper_only,
        args.y_error_unit,
        &mut roots,
        &mut aliases,
    )?;
    let arms = if let Some(py_arms) = arms_arg {
        if x_range.is_some() || y_range.is_some() {
            return Err(PyTypeError::new_err(
                "errorbar arms cannot be combined with xerr/yerr keyword arguments",
            ));
        }
        py_arms
            .extract::<PyRef<'_, crate::values::error_arms::PyErrorArms>>()
            .map_err(|_| PyTypeError::new_err("errorbar arms must be an ErrorArms instance"))?
            .native
            .clone()
    } else {
        match (x_range, y_range) {
            (Some(xr), Some(yr)) => core::data::ErrorArms::both(xr, yr),
            (Some(xr), None) => core::data::ErrorArms::horizontal(xr),
            (None, Some(yr)) => core::data::ErrorArms::vertical(yr),
            (None, None) => {
                return Err(PyTypeError::new_err(
                    "errorbar requires at least one error axis (xerr/x_minus+x_plus/x_lower+x_upper or yerr/y_minus+y_plus/y_lower+y_upper)",
                ));
            }
        }
    };

    let config = if native {
        let expected = x.len();
        if y.len() != expected {
            return Err(crate::data_error(format!(
                "errorbar y has length {}, expected {expected}",
                y.len()
            )));
        }
        Config {
            native: Plot::errorbar(x, y, arms),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::Errorbar::new(x, y, arms).map_err(super::pl_error)?)
    } else {
        from_nd(nd::Errorbar::new(x, y, arms).map_err(super::nd_error)?)
    };
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}
record!(trajectory, TrajectoryArgs, Trajectory, new,
    (x: axis, y: numeric, group: discrete_key), (), Plot::trajectory(x, y, group), (hue => initial_hue));

pub(crate) fn step(
    data: Option<&Bound<'_, PyAny>>,
    args: StepArgs<'_, '_>,
) -> PyResult<Prepared<kind::Step>> {
    required(&[("x", args.x), ("y", args.y)])?;
    let mut inputs = vec![args.x, args.y];
    if let Some(group) = args.group.filter(|value| !value.is_none()) {
        inputs.push(group);
    }
    if let Some(hue) = args.hue.filter(|value| !value.is_none()) {
        inputs.push(hue);
    }
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let x = bind_role!(source.as_ref(), args.x, &mut roots, &mut aliases, x, axis)?;
    let y = bind_role!(
        source.as_ref(),
        args.y,
        &mut roots,
        &mut aliases,
        y,
        numeric
    )?;
    let config = if native {
        Config {
            native: Plot::step(x, y).step_where(args.where_),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(
            pl::Step::new(x, y)
                .map_err(super::pl_error)?
                .step_where(args.where_),
        )
    } else {
        from_nd(
            nd::Step::new(x, y)
                .map_err(super::nd_error)?
                .step_where(args.where_),
        )
    };
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn stairs(
    data: Option<&Bound<'_, PyAny>>,
    args: StairsArgs<'_, '_>,
) -> PyResult<Prepared<kind::Stairs>> {
    required(&[("values", args.values)])?;
    let has_edges = present(args.edges, args.unset);
    if args.indexed && has_edges {
        return Err(PyTypeError::new_err("indexed=True excludes explicit edges"));
    }
    if !args.indexed && !has_edges {
        return Err(PyTypeError::new_err(
            "stairs requires edges or indexed=True",
        ));
    }
    if has_edges {
        required(&[("edges", args.edges)])?;
    }
    let mut inputs = vec![args.values];
    if has_edges {
        inputs.push(args.edges);
    }
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let values = bind_role!(
        source.as_ref(),
        args.values,
        &mut roots,
        &mut aliases,
        values,
        numeric
    )?;
    let mut config = if args.indexed {
        if native {
            Config {
                native: Plot::stairs_indexed(values),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(pl::Stairs::indexed(values).map_err(super::pl_error)?)
        } else {
            from_nd(nd::Stairs::indexed(values).map_err(super::nd_error)?)
        }
    } else {
        let edges = bind_role!(
            source.as_ref(),
            args.edges,
            &mut roots,
            &mut aliases,
            edges,
            axis
        )?;
        if native {
            Config {
                native: Plot::stairs(edges, values),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(pl::Stairs::new(edges, values).map_err(super::pl_error)?)
        } else {
            from_nd(nd::Stairs::new(edges, values).map_err(super::nd_error)?)
        }
    };
    if let Some(baseline_obj) = args.baseline.filter(|v| !v.is_none()) {
        let (baseline, next_roots) =
            super::bar_controls::from_roots_baseline(&roots, baseline_obj.py(), baseline_obj)?;
        roots = next_roots;
        config = config.map_native(|plot| plot.baseline(baseline));
    }
    config = config.map_native(|plot| {
        plot.fill(args.fill)
            .close_chord(args.close_chord)
            .orientation(args.orientation)
    });
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

fn coordinate_pair<K: kind::Hue>(
    data: Option<&Bound<'_, PyAny>>,
    args: CoordinatePairArgs<'_, '_>,
    make: impl FnOnce(core::NumericValues, core::NumericValues) -> core::Result<Plot<K>>,
) -> PyResult<Prepared<K>> {
    required(&[("x", args.x), ("y", args.y)])?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[args.x, args.y])?;
    let mut aliases = Vec::new();
    let mut read = |value: &Bound<'_, PyAny>, role| {
        binding::prepare_series(
            source.as_ref(),
            value,
            false,
            polars,
            &mut roots,
            &mut aliases,
            role,
        )?
        .native_numeric(role)
    };
    let plot = make(read(args.x, "x")?, read(args.y, "y")?).map_err(crate::native_error)?;
    let config = super::channels::initial_hue(
        Config::restored(plot)?,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.hue,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn scatter_cells(
    data: Option<&Bound<'_, PyAny>>,
    args: CoordinatePairArgs<'_, '_>,
) -> PyResult<Prepared<kind::Scatter>> {
    coordinate_pair(data, args, Plot::scatter_cells)
}

pub(crate) fn line_path_columns(
    data: Option<&Bound<'_, PyAny>>,
    args: CoordinatePairArgs<'_, '_>,
) -> PyResult<Prepared<kind::LinePath>> {
    coordinate_pair(data, args, Plot::line_path_columns)
}

type SampleVectors = Vec<(core::data::RawKey, core::NumericValues)>;

// Keep each table alive for the duration of one call, including iteration
// over multiple sets and weights. Equal but distinct tables keep separate sources.
#[derive(Default)]
struct KeyedBindings<'py> {
    tables: std::collections::HashMap<usize, (Source<'py>, InputRoots)>,
    aliases: Vec<(String, String)>,
}

impl<'py> KeyedBindings<'py> {
    fn vectors(&mut self, sets: &Bound<'py, PyAny>, role: &'static str) -> PyResult<SampleVectors> {
        self.bind(sets, role, |source, values, roots, aliases| {
            Scalar::prepare(
                source,
                values,
                super::array::Role::Numeric,
                role,
                roots,
                aliases,
            )?
            .numeric(role)
        })
    }

    fn bind<T>(
        &mut self,
        sets: &Bound<'py, PyAny>,
        role: &'static str,
        read: impl Fn(
            Option<&Source<'py>>,
            &Bound<'py, PyAny>,
            &mut InputRoots,
            &mut Vec<(String, String)>,
        ) -> PyResult<T>,
    ) -> PyResult<Vec<(core::data::RawKey, T)>> {
        use std::collections::hash_map::Entry;
        let mut parts = Vec::new();
        for row in sets.try_iter()? {
            let items = super::entries(&row?, role)?;
            let (key, table, values) = match items.as_slice() {
                [key, v] => (key, None, v),
                [key, table, v] if !table.is_none() => (key, Some(table), v),
                _ => {
                    return Err(PyTypeError::new_err(format!(
                        "{role} expects (key, values) or (key, table, column)"
                    )))
                }
            };
            let key = crate::values::data::capture_key(key)?;
            let mut standalone = InputRoots::default();
            let (source, roots) = if let Some(table) = table {
                let entry = self.tables.entry(table.as_ptr() as usize);
                let (source, roots) = match entry {
                    Entry::Occupied(item) => item.into_mut(),
                    Entry::Vacant(item) => {
                        let (source, roots) = context(Some(table))?;
                        item.insert((source.expect("non-null table"), roots))
                    }
                };
                (Some(&*source), roots)
            } else {
                (None, &mut standalone)
            };
            let values = read(source, values, roots, &mut self.aliases)?;
            parts.push((key, values));
        }
        Ok(parts)
    }
    fn finish<K: kind::Marker>(
        self,
        config: Config<K>,
        roots: InputRoots,
    ) -> PyResult<Prepared<K>> {
        for (table, _) in self.tables.values() {
            table.verify()?;
        }
        Ok(finish(config, roots, self.aliases))
    }
}

pub(crate) fn sample_sets<'py, K: kind::Marker>(
    sets: &Bound<'py, PyAny>,
    weights: Option<&Bound<'py, PyAny>>,
    build: impl FnOnce(SampleVectors, Option<SampleVectors>) -> core::Result<Plot<K>>,
) -> PyResult<Prepared<K>> {
    let mut inputs = KeyedBindings::default();
    let parts = inputs.vectors(sets, "values")?;
    let weights = weights.map(|w| inputs.vectors(w, "weights")).transpose()?;
    let native = build(parts, weights).map_err(crate::native_error)?;
    inputs.finish(
        Config {
            native,
            origin: Origin::Core,
        },
        InputRoots::default(),
    )
}

pub(crate) fn set_weights(
    config: &Config<kind::Histogram>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Histogram>> {
    let staged = roots.stage(values.py())?;
    let mut inputs = KeyedBindings::default();
    let mut next = config.clone();
    next.native = next
        .native
        .sample_weights(inputs.vectors(values, "weights")?)
        .map_err(crate::native_error)?;
    inputs.finish(next, staged)
}

fn independent_paths(args: LinePathArgs<'_, '_>) -> PyResult<Prepared<kind::LinePath>> {
    let mut aliases = Vec::new();
    let mut parts = Vec::new();
    for row in args.series.try_iter()? {
        let items = super::entries(&row?, "line_path series")?;
        let (key, table, x, y) = match items.as_slice() {
            [key, x, y] => (key, None, x, y),
            [key, table, x, y] => (key, Some(table), x, y),
            _ => {
                return Err(PyTypeError::new_err(
                    "line_path series expects (key, x, y) or (key, table, x, y)",
                ))
            }
        };
        let key = crate::values::data::capture_key(key)?;
        let (table, mut local) = context(table)?;
        let x = bind_role!(table.as_ref(), x, &mut local, &mut aliases, x, axis)?;
        let y = bind_role!(table.as_ref(), y, &mut local, &mut aliases, y, axis)?;
        if let Some(table) = table {
            table.verify()?;
        }
        parts.push((key, x, y));
    }
    let config = Config {
        native: Plot::line_path_series(parts).map_err(crate::native_error)?,
        origin: Origin::Core,
    };
    let mut roots = InputRoots::default();
    let config = super::channels::initial_hue(config, None, &mut roots, &mut aliases, args.hue)?;
    Ok(finish(config, roots, aliases))
}

pub(crate) fn line_path(
    data: Option<&Bound<'_, PyAny>>,
    args: LinePathArgs<'_, '_>,
) -> PyResult<Prepared<kind::LinePath>> {
    if !args.series.is_none() {
        if data.is_some_and(|v| !v.is_none())
            || !args.x.is_none()
            || !args.y.is_none()
            || args.group.is_some_and(|v| !v.is_none())
        {
            return Err(PyTypeError::new_err(
                "line_path series supplies its own data, x, y and group",
            ));
        }
        return independent_paths(args);
    }
    required(&[("x", args.x), ("y", args.y)])?;
    let group = args.group.filter(|value| !value.is_none());
    let mut inputs = vec![args.x, args.y];
    inputs.extend(group);
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let x = match columns::try_temporal_axis(
        source.as_ref(),
        args.x,
        "x",
        1,
        &mut roots,
        &mut aliases,
    )? {
        Some(temporal) => temporal,
        None => core::data::AxisValues::Numeric(bind_role!(
            source.as_ref(),
            args.x,
            &mut roots,
            &mut aliases,
            x,
            numeric
        )?),
    };
    let y = match columns::try_temporal_axis(
        source.as_ref(),
        args.y,
        "y",
        1,
        &mut roots,
        &mut aliases,
    )? {
        Some(temporal) => temporal,
        None => core::data::AxisValues::Numeric(bind_role!(
            source.as_ref(),
            args.y,
            &mut roots,
            &mut aliases,
            y,
            numeric
        )?),
    };
    let group = group
        .map(|value| {
            bind_role!(
                source.as_ref(),
                value,
                &mut roots,
                &mut aliases,
                group,
                discrete_key
            )
        })
        .transpose()?;
    let config = if native {
        Config {
            native: match group {
                Some(group) => Plot::line_path_grouped(x, y, group),
                None => Plot::line_path(x, y),
            },
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(
            match group {
                Some(group) => pl::LinePath::grouped(x, y, group),
                None => pl::LinePath::new(x, y),
            }
            .map_err(super::pl_error)?,
        )
    } else {
        from_nd(
            match group {
                Some(group) => nd::LinePath::grouped(x, y, group),
                None => nd::LinePath::new(x, y),
            }
            .map_err(super::nd_error)?,
        )
    };
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, args.hue)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

record!(interaction, InteractionArgs, Interaction, new,
    (condition: category, estimate: numeric, group: discrete_key, lower: numeric, upper: numeric), (),
    Plot::interaction(condition, estimate, group, core::data::Bounds::new(lower, upper)), (hue => initial_hue));
record!(forest, ForestArgs, Forest, new,
    (term: category, estimate: numeric, lower: numeric, upper: numeric), (reference),
    Plot::forest(term, estimate, core::data::Bounds::new(lower, upper), reference), ());
record!(stacked_bar, StackedBarArgs, StackedBar, new,
    (category: axis, value: numeric, series: category), (),
    Plot::stacked_bar(category, value, series), ());
record!(stacked_horizontal_bar, StackedHorizontalBarArgs, StackedHorizontalBar, new,
    (category: axis, value: numeric, series: category), (),
    Plot::stacked_horizontal_bar(category, value, series), ());
macro_rules! ellipse_input {
    ($constructor:ident,$family:ident,$args:ident,$spec:ident,$data:ident) => {{
        let native = native_call($data, &[$args.x, $args.y])?;
        let (source, mut roots) = context($data)?;
        let polars = columns::polars_route(source.as_ref(), &[$args.x, $args.y])?;
        let mut aliases = Vec::new();
        let x = bind_role!(
            source.as_ref(),
            $args.x,
            &mut roots,
            &mut aliases,
            x,
            numeric
        )?;
        let y = bind_role!(
            source.as_ref(),
            $args.y,
            &mut roots,
            &mut aliases,
            y,
            numeric
        )?;
        let mut config = if native {
            Config {
                native: Plot::$constructor(x, y, $spec),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(pl::$family::new(x, y, $spec).map_err(super::pl_error)?)
        } else {
            from_nd(nd::$family::new(x, y, $spec).map_err(super::nd_error)?)
        };
        if let Some(w) = $args.weights {
            let weights = bind_role!(
                source.as_ref(),
                w,
                &mut roots,
                &mut aliases,
                weights,
                numeric
            )?;
            config.native = config.native.weights(weights);
        }
        let config = super::channels::initial_group(
            config,
            source.as_ref(),
            &mut roots,
            &mut aliases,
            $args.group,
        )?;
        if let Some(source) = &source {
            source.verify()?;
        }
        Ok(finish(config, roots, aliases))
    }};
}
pub(crate) fn covariance_ellipse(
    data: Option<&Bound<'_, PyAny>>,
    args: CovarianceEllipseArgs<'_, '_>,
) -> PyResult<Prepared<kind::CovarianceEllipse>> {
    required(&[("x", args.x), ("y", args.y)])?;
    let n_std = columns::literal(args.n_std, "n_std")?;
    ellipse_input!(covariance_ellipse, CovarianceEllipse, args, n_std, data)
}

pub(crate) fn data_ellipse(
    data: Option<&Bound<'_, PyAny>>,
    args: DataEllipseArgs<'_, '_>,
) -> PyResult<Prepared<kind::DataEllipse>> {
    use core::stats::EllipseSpec;
    required(&[("x", args.x), ("y", args.y)])?;
    let mut spec = match (args.method, args.level, args.radius) {
        ("norm", p, None) => EllipseSpec::norm(p.unwrap_or(0.95)),
        ("t", p, None) => EllipseSpec::student_t(p.unwrap_or(0.95)),
        ("euclid", None, Some(radius)) => EllipseSpec::euclid(radius),
        _ => {
            return Err(PyTypeError::new_err(
                "choose t/norm with level or euclid with radius",
            ))
        }
    }
    .map_err(crate::native_error)?;
    if let Some(center) = args.center {
        spec = spec.center(center).map_err(crate::native_error)?;
    }
    if let Some(unit) = args.radius_unit {
        let unit = core::units::Unit::parse(unit).map_err(crate::native_error)?;
        spec = spec.radius_unit(unit).map_err(crate::native_error)?;
    }
    if let Some(value) = args.nu {
        spec = spec.nu(value).map_err(crate::native_error)?;
    }
    if let Some(value) = args.tolerance {
        spec = spec.tolerance(value).map_err(crate::native_error)?;
    }
    if let Some(value) = args.max_iterations {
        spec = spec.max_iterations(value).map_err(crate::native_error)?;
    }
    ellipse_input!(data_ellipse, DataEllipse, args, spec, data)
}

record!(regression, RegressionArgs, Regression, new,
    (x: numeric, y: numeric), (), Plot::regression(x, y), ());
record!(marginal, MarginalArgs, Marginal, new,
    (x: numeric, y: numeric), (), Plot::marginal(x, y), (hue => initial_hue, group => initial_group));
pub(crate) fn beeswarm(
    data: Option<&Bound<'_, PyAny>>,
    args: BeeswarmArgs<'_, '_>,
) -> PyResult<Prepared<kind::Beeswarm>> {
    use crate::values::PyColor;
    use core::scales::ColorSource;

    required(&[("category", args.category), ("value", args.value)])?;
    let color = args.color.filter(|value| !value.is_none());
    let fixed = color
        .filter(|value| value.is_instance_of::<PyColor>())
        .map(|value| {
            value
                .extract::<PyRef<'_, PyColor>>()
                .map(|color| color.native)
        })
        .transpose()?;
    let numeric_color = color.filter(|_| fixed.is_none());
    let mut inputs = vec![args.category, args.value];
    inputs.extend(numeric_color);
    let native = native_call(data, &inputs)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &inputs)?;
    let mut aliases = Vec::new();
    let category = bind_role!(
        source.as_ref(),
        args.category,
        &mut roots,
        &mut aliases,
        category,
        axis
    )?;
    let value = bind_role!(
        source.as_ref(),
        args.value,
        &mut roots,
        &mut aliases,
        value,
        numeric
    )?;
    let color = if let Some(fixed) = fixed {
        Some(ColorSource::Fixed(fixed))
    } else {
        numeric_color
            .map(|input| {
                Scalar::prepare(
                    source.as_ref(),
                    input,
                    super::array::Role::Numeric,
                    "",
                    &mut roots,
                    &mut aliases,
                )?
                .numeric("color")
                .map(ColorSource::Numeric)
            })
            .transpose()?
    };
    let config = if native {
        Config {
            native: match color {
                Some(color) => Plot::beeswarm_colored(category, value, color),
                None => Plot::beeswarm(category, value),
            },
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(
            match color {
                Some(color) => pl::Beeswarm::colored(category, value, color),
                None => pl::Beeswarm::new(category, value),
            }
            .map_err(super::pl_error)?,
        )
    } else {
        from_nd(
            match color {
                Some(color) => nd::Beeswarm::colored(category, value, color),
                None => nd::Beeswarm::new(category, value),
            }
            .map_err(super::nd_error)?,
        )
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

fn parse_waterfall_measures(
    cats: &core::CategoryValues,
    category: &core::CategoryValues,
) -> PyResult<Vec<core::plots::WaterfallMeasure>> {
    let mut out = Vec::with_capacity(cats.len());
    for i in 0..cats.len() {
        let stage = match category.key_values() {
            core::data::KeyValues::Raw(raw) => raw.get(i).map(|k| format!("{k:?}")),
            core::data::KeyValues::Strings(s) => s.get(i).flatten().map(|k| format!("{k:?}")),
            _ => None,
        }
        .unwrap_or_else(|| format!("row {i}"));
        let raw = cats.get(i).flatten().ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "waterfall_stages: missing measure at stage {stage} (row {i})"
            ))
        })?;
        let m = core::plots::WaterfallMeasure::parse(raw).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "waterfall_stages: unknown measure {raw:?} at stage {stage} (row {i}); expected 'relative', 'absolute', or 'total'"
            ))
        })?;
        out.push(m);
    }
    Ok(out)
}

fn is_scalar_number(obj: &Bound<'_, PyAny>) -> bool {
    !obj.is_instance_of::<pyo3::types::PyBool>()
        && (obj.is_instance_of::<pyo3::types::PyFloat>()
            || obj.is_instance_of::<pyo3::types::PyInt>())
}

#[expect(
    clippy::too_many_lines,
    reason = "handles both legacy delta and staged multi-series waterfall bindings"
)]
pub(crate) fn waterfall(
    data: Option<&Bound<'_, PyAny>>,
    args: WaterfallArgs<'_, '_>,
) -> PyResult<Prepared<kind::Waterfall>> {
    required(&[("category", args.category)])?;
    let has_delta = args.delta.is_some();
    let has_stages = args.value.is_some() || args.measure.is_some();
    if has_delta && has_stages {
        return Err(PyTypeError::new_err(
            "waterfall() accepts either delta= (legacy mode) or value= and measure= (staged mode), not both",
        ));
    }
    if has_delta {
        if args.series.is_some() {
            return Err(PyTypeError::new_err(
                "waterfall() series= requires staged mode (value= and measure=)",
            ));
        }
        let delta_arg = args.delta.expect("delta present");
        let base_arg = args.base.ok_or_else(|| {
            PyTypeError::new_err("waterfall(category=..., delta=...) requires base=")
        })?;
        if !is_scalar_number(base_arg) {
            return Err(PyTypeError::new_err(
                "waterfall(category=..., delta=...) requires a scalar float base=",
            ));
        }
        let base_val: f64 = base_arg.extract()?;
        let native = native_call(data, &[args.category, delta_arg])?;
        let (source, mut roots) = context(data)?;
        let polars = columns::polars_route(source.as_ref(), &[args.category, delta_arg])?;
        let mut aliases = Vec::new();
        let category = bind_role!(
            source.as_ref(),
            args.category,
            &mut roots,
            &mut aliases,
            category,
            category
        )?;
        let delta = bind_role!(
            source.as_ref(),
            delta_arg,
            &mut roots,
            &mut aliases,
            delta,
            numeric
        )?;
        let config = if native {
            Config {
                native: Plot::waterfall(category, delta, base_val),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(pl::Waterfall::new(category, delta, base_val).map_err(super::pl_error)?)
        } else {
            from_nd(nd::Waterfall::new(category, delta, base_val).map_err(super::nd_error)?)
        };
        if let Some(source) = &source {
            source.verify()?;
        }
        return Ok(finish(config, roots, aliases));
    }

    let value_arg = args.value.ok_or_else(|| {
        PyTypeError::new_err("waterfall() requires either delta= and base=, or value= and measure=")
    })?;
    let measure_arg = args
        .measure
        .ok_or_else(|| PyTypeError::new_err("waterfall() staged mode requires measure="))?;
    let mut all_args = vec![args.category, value_arg, measure_arg];
    if let Some(s) = args.series {
        all_args.push(s);
    }
    let base_col_arg = args.base.filter(|b| !is_scalar_number(b));
    if let Some(b) = base_col_arg {
        all_args.push(b);
    }
    let native = native_call(data, &all_args)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &all_args)?;
    let mut aliases = Vec::new();
    let category = bind_role!(
        source.as_ref(),
        args.category,
        &mut roots,
        &mut aliases,
        category,
        category
    )?;
    let value = bind_role!(
        source.as_ref(),
        value_arg,
        &mut roots,
        &mut aliases,
        value,
        numeric
    )?;
    let measure_cats = bind_role!(
        source.as_ref(),
        measure_arg,
        &mut roots,
        &mut aliases,
        measure,
        category
    )?;
    if measure_cats.len() != category.len() {
        return Err(pyo3::exceptions::PyValueError::new_err(format!(
            "waterfall_stages: measure length ({}) does not match category length ({})",
            measure_cats.len(),
            category.len()
        )));
    }
    let measures = parse_waterfall_measures(&measure_cats, &category)?;
    let mut config = if native {
        Config {
            native: Plot::waterfall_stages(category, value, measures),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::Waterfall::stages(category, value, measures).map_err(super::pl_error)?)
    } else {
        from_nd(nd::Waterfall::stages(category, value, measures).map_err(super::nd_error)?)
    };
    config.native = config.native.with_measure_source(measure_cats);
    let mut config = super::channels::initial_series(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.series,
    )?;
    if let Some(base_arg) = args.base {
        if is_scalar_number(base_arg) {
            let scalar: f64 = base_arg.extract()?;
            config.native = config.native.base(scalar);
        } else {
            let baseline = bind_role!(
                source.as_ref(),
                base_arg,
                &mut roots,
                &mut aliases,
                baseline,
                numeric
            )?;
            config.native = config.native.base_values(baseline);
        }
    }
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn dumbbell(
    data: Option<&Bound<'_, PyAny>>,
    args: DumbbellArgs<'_, '_>,
) -> PyResult<Prepared<kind::Dumbbell>> {
    required(&[
        ("category", args.category),
        ("left", args.left),
        ("right", args.right),
    ])?;
    let native = native_call(data, &[args.category, args.left, args.right])?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[args.category, args.left, args.right])?;
    let mut aliases = Vec::new();
    let category = bind_role!(
        source.as_ref(),
        args.category,
        &mut roots,
        &mut aliases,
        category,
        axis
    )?;
    let left = bind_role!(
        source.as_ref(),
        args.left,
        &mut roots,
        &mut aliases,
        left,
        numeric
    )?;
    let right = bind_role!(
        source.as_ref(),
        args.right,
        &mut roots,
        &mut aliases,
        right,
        numeric
    )?;
    let config = if native {
        Config {
            native: Plot::dumbbell(category, left, right, args.endpoints),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::Dumbbell::new(category, left, right, args.endpoints).map_err(super::pl_error)?)
    } else {
        from_nd(nd::Dumbbell::new(category, left, right, args.endpoints).map_err(super::nd_error)?)
    };
    let config = super::channels::initial_group(
        config,
        source.as_ref(),
        &mut roots,
        &mut aliases,
        args.group,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

pub(crate) fn coefficient(
    data: Option<&Bound<'_, PyAny>>,
    args: CoefficientArgs<'_, '_>,
) -> PyResult<Prepared<kind::Coefficient>> {
    required(&[("term", args.term), ("estimate", args.estimate)])?;
    let intervals = pair(args.lower, args.upper, args.unset)?;
    let mut values = vec![args.term, args.estimate];
    if intervals {
        values.extend([args.lower, args.upper]);
    }
    let native = native_call(data, &values)?;
    let (source, mut roots) = context(data)?;
    let polars = columns::polars_route(source.as_ref(), &values)?;
    let mut aliases = Vec::new();
    let term = bind_role!(
        source.as_ref(),
        args.term,
        &mut roots,
        &mut aliases,
        term,
        category
    )?;
    let estimate = bind_role!(
        source.as_ref(),
        args.estimate,
        &mut roots,
        &mut aliases,
        estimate,
        numeric
    )?;
    let config = if intervals {
        let lower = bind_role!(
            source.as_ref(),
            args.lower,
            &mut roots,
            &mut aliases,
            lower,
            numeric
        )?;
        let upper = bind_role!(
            source.as_ref(),
            args.upper,
            &mut roots,
            &mut aliases,
            upper,
            numeric
        )?;
        if native {
            Config {
                native: Plot::coefficient(
                    term,
                    core::plots::CoefficientInput::estimates_with_intervals(
                        estimate,
                        core::data::Bounds::new(lower, upper),
                    ),
                ),
                origin: Origin::Core,
            }
        } else if polars {
            from_pl(
                pl::Coefficient::with_intervals(term, estimate, lower, upper)
                    .map_err(super::pl_error)?,
            )
        } else {
            from_nd(
                nd::Coefficient::with_intervals(term, estimate, lower, upper)
                    .map_err(super::nd_error)?,
            )
        }
    } else if native {
        Config {
            native: Plot::coefficient(term, core::plots::CoefficientInput::estimates(estimate)),
            origin: Origin::Core,
        }
    } else if polars {
        from_pl(pl::Coefficient::new(term, estimate).map_err(super::pl_error)?)
    } else {
        from_nd(nd::Coefficient::new(term, estimate).map_err(super::nd_error)?)
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(finish(config, roots, aliases))
}

macro_rules! bar {
    ($function:ident, $args:ident, $kind:ident, $native:ident) => {
        #[allow(
            clippy::too_many_lines,
            reason = "complete Bar alternatives share one presence decision"
        )]
        pub(crate) fn $function(
            data: Option<&Bound<'_, PyAny>>,
            args: $args<'_, '_>,
        ) -> PyResult<super::InitialPlot<kind::$kind>> {
            required(&[("category", args.category)])?;
            let samples = present(args.samples, args.unset);
            if samples == present(args.estimate, args.unset) {
                return Err(PyTypeError::new_err(
                    "supply exactly one of samples and estimate",
                ));
            }
            let endpoints = if present(args.interval, args.unset) {
                if present(args.lower, args.unset) || present(args.upper, args.unset) {
                    return Err(PyTypeError::new_err(
                        "interval and lower/upper are mutually exclusive",
                    ));
                }
                Some(
                    args.interval
                        .extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()
                        .map_err(|_| {
                            PyTypeError::new_err("interval must be a (lower, upper) tuple")
                        })?,
                )
            } else {
                None
            };
            let (lo, hi) = endpoints
                .as_ref()
                .map_or((args.lower, args.upper), |(lo, hi)| (lo, hi));
            let intervals = pair(lo, hi, args.unset)?;
            let policy = present(args.error_bar, args.unset);
            if (samples && intervals) || (!samples && policy) {
                return Err(PyTypeError::new_err(
                    "error_bar is sample-only; endpoints are estimate-only",
                ));
            }
            let statistic_present = present(args.statistic, args.unset);
            if statistic_present && !samples {
                return Err(PyTypeError::new_err(
                    "statistic is sample-only; supplied estimates and intervals retain their values",
                ));
            }
            let value = if samples { args.samples } else { args.estimate };
            required(&[("value", value)])?;
            let (policy,interval)=if policy{
                let (value,roots)=crate::values::error_bar(args.error_bar)?;
                (Some(value),roots)
            }else{(None,Vec::new())};
            let (statistic,summary)=if statistic_present{
                let (value,roots)=crate::values::summary(args.statistic)?;
                (Some(value),roots)
            }else{(None,Vec::new())};
            let mut values = vec![args.category, value];
            if intervals {
                values.extend([lo, hi]);
            }
            let native = native_call(data, &values)?;
            let (source, mut roots) = context(data)?;
            let polars = columns::polars_route(source.as_ref(), &values)?;
            let mut aliases = Vec::new();
            let category = bind_role!(
                source.as_ref(),
                args.category,
                &mut roots,
                &mut aliases,
                category,
                axis
            )?;
            let role = if samples { "samples" } else { "estimate" };
            let value = Scalar::prepare(
                source.as_ref(),
                value,
                super::array::Role::Numeric,
                role,
                &mut roots,
                &mut aliases,
            )?
            .numeric(role)?;
            let config = if samples {
                if native {
                    let mut input = core::plots::BarInput::samples(value);
                    if let Some(policy) = policy {
                        input = input.error_bar(policy);
                    }
                    if let Some(statistic) = statistic {
                        input = input.statistic(statistic);
                    }
                    Config {
                        native: Plot::$native(category, input),
                        origin: Origin::Core,
                    }
                } else if polars {
                    let mut adapted = if let Some(policy) = policy {
                        pl::$kind::with_error_bar(category, value, policy)
                    } else {
                        pl::$kind::new(category, value)
                    }
                    .map_err(super::pl_error)?;
                    if let Some(statistic) = statistic {
                        adapted = adapted.statistic(statistic).map_err(crate::native_error)?;
                    }
                    from_pl(adapted)
                } else {
                    let mut adapted = if let Some(policy) = policy {
                        nd::$kind::with_error_bar(category, value, policy)
                    } else {
                        nd::$kind::new(category, value)
                    }
                    .map_err(super::nd_error)?;
                    if let Some(statistic) = statistic {
                        adapted = adapted.statistic(statistic).map_err(crate::native_error)?;
                    }
                    from_nd(adapted)
                }
            } else if intervals {
                let lower = bind_role!(
                    source.as_ref(),
                    lo,
                    &mut roots,
                    &mut aliases,
                    lower,
                    numeric
                )?;
                let upper = bind_role!(
                    source.as_ref(),
                    hi,
                    &mut roots,
                    &mut aliases,
                    upper,
                    numeric
                )?;
                if native {
                    Config {
                        native: Plot::$native(
                            category,
                            if endpoints.is_some() {
                                core::plots::BarInput::estimates_with_intervals(value, lower, upper)
                            } else {
                                core::plots::BarInput::estimates_with_error_bars(
                                    value,
                                    core::data::Bounds::new(lower, upper),
                                )
                            },
                        ),
                        origin: Origin::Core,
                    }
                } else if polars {
                    from_pl(
                        if endpoints.is_some() {
                            pl::$kind::estimates_with_intervals(category, value, lower, upper)
                        } else {
                            pl::$kind::estimates_with_error_bars(category, value, lower, upper)
                        }
                        .map_err(super::pl_error)?,
                    )
                } else {
                    from_nd(
                        if endpoints.is_some() {
                            nd::$kind::estimates_with_intervals(category, value, lower, upper)
                        } else {
                            nd::$kind::estimates_with_error_bars(category, value, lower, upper)
                        }
                        .map_err(super::nd_error)?,
                    )
                }
            } else if native {
                Config {
                    native: Plot::$native(category, core::plots::BarInput::estimates(value)),
                    origin: Origin::Core,
                }
            } else if polars {
                from_pl(pl::$kind::estimates(category, value).map_err(super::pl_error)?)
            } else {
                from_nd(nd::$kind::estimates(category, value).map_err(super::nd_error)?)
            };
            let config = super::channels::initial_series(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                args.series,
            )?;
            if let Some(source) = &source {
                source.verify()?;
            }
            Ok(super::InitialPlot{prepared:finish(config, roots, aliases),summary,interval})
        }
    };
}
bar!(bar, BarArgs, Bar, bar);
bar!(
    horizontal_bar,
    HorizontalBarArgs,
    HorizontalBar,
    horizontal_bar
);

#[derive(Clone, Copy)]
pub(crate) struct BarMatrixArgs<'a, 'py> {
    pub(crate) categories: &'a Bound<'py, PyAny>,
    pub(crate) series_keys: &'a Bound<'py, PyAny>,
    pub(crate) values: &'a Bound<'py, PyAny>,
    pub(crate) estimates: bool,
    pub(crate) lower: &'a Bound<'py, PyAny>,
    pub(crate) upper: &'a Bound<'py, PyAny>,
    pub(crate) minus: &'a Bound<'py, PyAny>,
    pub(crate) plus: &'a Bound<'py, PyAny>,
    pub(crate) unset: &'a Bound<'py, PyAny>,
}

struct BarErrors {
    bounds: Option<(core::NumericValues, core::NumericValues)>,
    offsets: Option<(core::NumericValues, core::NumericValues)>,
}

fn error_pairs(
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
    minus: &Bound<'_, PyAny>,
    plus: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<(bool, bool)> {
    let has_bounds = present(lower, unset) || present(upper, unset);
    let has_offsets = present(minus, unset) || present(plus, unset);
    if present(lower, unset) != present(upper, unset) {
        return Err(PyTypeError::new_err(
            "lower and upper must be supplied together",
        ));
    }
    if present(minus, unset) != present(plus, unset) {
        return Err(PyTypeError::new_err(
            "minus and plus must be supplied together",
        ));
    }
    if has_bounds && has_offsets {
        return Err(PyTypeError::new_err(
            "bar errors cannot be both lower/upper and minus/plus",
        ));
    }
    Ok((has_bounds, has_offsets))
}

#[expect(
    clippy::too_many_arguments,
    reason = "lower/upper and minus/plus alternatives share one optional error input pass"
)]
fn optional_error_inputs(
    source: Option<&Source<'_>>,
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
    minus: &Bound<'_, PyAny>,
    plus: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<BarErrors> {
    let (has_bounds, has_offsets) = error_pairs(lower, upper, minus, plus, unset)?;
    let bounds = if has_bounds {
        Some((
            Scalar::prepare(
                source,
                lower,
                super::array::Role::Numeric,
                "lower",
                roots,
                aliases,
            )?
            .numeric("lower")?,
            Scalar::prepare(
                source,
                upper,
                super::array::Role::Numeric,
                "upper",
                roots,
                aliases,
            )?
            .numeric("upper")?,
        ))
    } else {
        None
    };
    let offsets = if has_offsets {
        Some((
            Scalar::prepare(
                source,
                minus,
                super::array::Role::Numeric,
                "minus",
                roots,
                aliases,
            )?
            .numeric("minus")?,
            Scalar::prepare(
                source,
                plus,
                super::array::Role::Numeric,
                "plus",
                roots,
                aliases,
            )?
            .numeric("plus")?,
        ))
    } else {
        None
    };
    Ok(BarErrors { bounds, offsets })
}

macro_rules! extent_bar {
    ($heights_fn:ident, $spans_fn:ident, $kind:ident, $native:ident) => {
        #[allow(
            clippy::too_many_arguments,
            reason = "complete supplied height/span bar options"
        )]
        pub(crate) fn $heights_fn(
            data: Option<&Bound<'_, PyAny>>,
            args: BarHeightsArgs<'_, '_>,
        ) -> PyResult<super::InitialPlot<kind::$kind>> {
            required(&[("category", args.category), ("height", args.height)])?;
            let mut inputs = vec![args.category, args.height];
            if present(args.lower, args.unset) {
                inputs.push(args.lower);
                inputs.push(args.upper);
            }
            if present(args.minus, args.unset) {
                inputs.push(args.minus);
                inputs.push(args.plus);
            }
            if let Some(series) = args.series {
                inputs.push(series);
            }
            let native = native_call(data, &inputs)?;
            let (source, mut roots) = context(data)?;
            let polars = columns::polars_route(source.as_ref(), &inputs)?;
            let mut aliases = Vec::new();
            let category = bind_role!(
                source.as_ref(),
                args.category,
                &mut roots,
                &mut aliases,
                category,
                axis
            )?;
            let height = columns::axis(
                source.as_ref(),
                args.height,
                "height",
                &mut roots,
                &mut aliases,
            )?;
            let errors = optional_error_inputs(
                source.as_ref(),
                args.lower,
                args.upper,
                args.minus,
                args.plus,
                args.unset,
                &mut roots,
                &mut aliases,
            )?;
            let config = if native {
                let input = if let Some((lower, upper)) = errors.bounds {
                    core::plots::BarInput::heights_with_error_bars(
                        height,
                        core::data::Bounds::new(lower, upper),
                    )
                } else if let Some((minus, plus)) = errors.offsets {
                    core::plots::BarInput::heights_with_offsets(height, minus, plus)
                } else {
                    core::plots::BarInput::heights(height)
                };
                Config {
                    native: Plot::$native(category, input),
                    origin: Origin::Core,
                }
            } else if polars {
                let adapted = if let Some((lower, upper)) = errors.bounds {
                    pl::$kind::heights_with_error_bars(category, height, lower, upper)
                } else if let Some((minus, plus)) = errors.offsets {
                    pl::$kind::heights_with_offsets(category, height, minus, plus)
                } else {
                    pl::$kind::heights(category, height)
                }
                .map_err(super::pl_error)?;
                from_pl(adapted)
            } else {
                let adapted = if let Some((lower, upper)) = errors.bounds {
                    nd::$kind::heights_with_error_bars(category, height, lower, upper)
                } else if let Some((minus, plus)) = errors.offsets {
                    nd::$kind::heights_with_offsets(category, height, minus, plus)
                } else {
                    nd::$kind::heights(category, height)
                }
                .map_err(super::nd_error)?;
                from_nd(adapted)
            };
            let config = super::channels::initial_series(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                args.series,
            )?;
            if let Some(source) = &source {
                source.verify()?;
            }
            Ok(super::InitialPlot::from(finish(config, roots, aliases)))
        }

        #[allow(
            clippy::too_many_arguments,
            reason = "complete supplied span bar options"
        )]
        pub(crate) fn $spans_fn(
            data: Option<&Bound<'_, PyAny>>,
            args: BarSpansArgs<'_, '_>,
        ) -> PyResult<super::InitialPlot<kind::$kind>> {
            required(&[
                ("category", args.category),
                ("start", args.start),
                ("end", args.end),
            ])?;
            let mut inputs = vec![args.category, args.start, args.end];
            if present(args.lower, args.unset) {
                inputs.push(args.lower);
                inputs.push(args.upper);
            }
            if present(args.minus, args.unset) {
                inputs.push(args.minus);
                inputs.push(args.plus);
            }
            if let Some(series) = args.series {
                inputs.push(series);
            }
            let native = native_call(data, &inputs)?;
            let (source, mut roots) = context(data)?;
            let polars = columns::polars_route(source.as_ref(), &inputs)?;
            let mut aliases = Vec::new();
            let category = bind_role!(
                source.as_ref(),
                args.category,
                &mut roots,
                &mut aliases,
                category,
                axis
            )?;
            let start = columns::axis(
                source.as_ref(),
                args.start,
                "start",
                &mut roots,
                &mut aliases,
            )?;
            let end = columns::axis(source.as_ref(), args.end, "end", &mut roots, &mut aliases)?;
            let errors = optional_error_inputs(
                source.as_ref(),
                args.lower,
                args.upper,
                args.minus,
                args.plus,
                args.unset,
                &mut roots,
                &mut aliases,
            )?;
            let config = if native {
                let input = if let Some((lower, upper)) = errors.bounds {
                    core::plots::BarInput::spans_with_error_bars(
                        start,
                        end,
                        core::data::Bounds::new(lower, upper),
                    )
                } else if let Some((minus, plus)) = errors.offsets {
                    core::plots::BarInput::spans_with_offsets(start, end, minus, plus)
                } else {
                    core::plots::BarInput::spans(start, end)
                };
                Config {
                    native: Plot::$native(category, input),
                    origin: Origin::Core,
                }
            } else if polars {
                let adapted = if let Some((lower, upper)) = errors.bounds {
                    pl::$kind::spans_with_error_bars(category, start, end, lower, upper)
                } else if let Some((minus, plus)) = errors.offsets {
                    pl::$kind::spans_with_offsets(category, start, end, minus, plus)
                } else {
                    pl::$kind::spans(category, start, end)
                }
                .map_err(super::pl_error)?;
                from_pl(adapted)
            } else {
                let adapted = if let Some((lower, upper)) = errors.bounds {
                    nd::$kind::spans_with_error_bars(category, start, end, lower, upper)
                } else if let Some((minus, plus)) = errors.offsets {
                    nd::$kind::spans_with_offsets(category, start, end, minus, plus)
                } else {
                    nd::$kind::spans(category, start, end)
                }
                .map_err(super::nd_error)?;
                from_nd(adapted)
            };
            let config = super::channels::initial_series(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                args.series,
            )?;
            if let Some(source) = &source {
                source.verify()?;
            }
            Ok(super::InitialPlot::from(finish(config, roots, aliases)))
        }
    };
}
macro_rules! counts_bar {
    ($fn_name:ident, $kind:ident, $native:ident) => {
        pub(crate) fn $fn_name(
            data: Option<&Bound<'_, PyAny>>,
            args: BarCountsArgs<'_, '_>,
        ) -> PyResult<super::InitialPlot<kind::$kind>> {
            required(&[("category", args.category)])?;
            let mut inputs = vec![args.category];
            if let Some(weights) = args.weights {
                inputs.push(weights);
            }
            if let Some(series) = args.series {
                inputs.push(series);
            }
            let native = native_call(data, &inputs)?;
            let (source, mut roots) = context(data)?;
            let polars = columns::polars_route(source.as_ref(), &inputs)?;
            let mut aliases = Vec::new();
            // Count cells are partitioned by the original category. Only
            // floating columns infer a continuous position, as in bar matrices.
            let category = columns::key_axis(
                source.as_ref(),
                args.category,
                "category",
                true,
                &mut roots,
                &mut aliases,
            )?;
            let weights = args
                .weights
                .map(|weights| {
                    Scalar::prepare(
                        source.as_ref(),
                        weights,
                        super::array::Role::Numeric,
                        "weights",
                        &mut roots,
                        &mut aliases,
                    )?
                    .numeric("weights")
                })
                .transpose()?;
            let config = if native {
                let mut counts = core::plots::BarInput::counts();
                if let Some(weights) = weights {
                    counts = counts.weights(weights);
                }
                Config {
                    native: Plot::$native(category, counts),
                    origin: Origin::Core,
                }
            } else if polars {
                let adapted = if let Some(weights) = weights {
                    pl::$kind::counts_weighted(category, weights)
                } else {
                    pl::$kind::counts(category)
                }
                .map_err(super::pl_error)?;
                from_pl(adapted)
            } else {
                let adapted = if let Some(weights) = weights {
                    nd::$kind::counts_weighted(category, weights)
                } else {
                    nd::$kind::counts(category)
                }
                .map_err(super::nd_error)?;
                from_nd(adapted)
            };
            let config = super::channels::initial_series(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                args.series,
            )?;
            if let Some(source) = &source {
                source.verify()?;
            }
            Ok(super::InitialPlot::from(finish(config, roots, aliases)))
        }
    };
}
counts_bar!(bar_counts, Bar, bar);
counts_bar!(horizontal_bar_counts, HorizontalBar, horizontal_bar);

extent_bar!(bar_heights, bar_spans, Bar, bar);
extent_bar!(
    horizontal_bar_heights,
    horizontal_bar_spans,
    HorizontalBar,
    horizontal_bar
);

pub(crate) fn bar_matrix(
    data: Option<&Bound<'_, PyAny>>,
    args: BarMatrixArgs<'_, '_>,
) -> PyResult<super::InitialPlot<kind::Bar>> {
    required(&[
        ("categories", args.categories),
        ("series_keys", args.series_keys),
        ("heights/estimates", args.values),
    ])?;
    let (bounds, offsets) = error_pairs(args.lower, args.upper, args.minus, args.plus, args.unset)?;
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let categories = columns::key_axis(
        source.as_ref(),
        args.categories,
        "categories",
        true,
        &mut roots,
        &mut aliases,
    )?;
    categories
        .validate_unique_keys("categories (category)")
        .map_err(crate::native_error)?;
    let series_keys = columns::key_axis(
        source.as_ref(),
        args.series_keys,
        "series_keys",
        false,
        &mut roots,
        &mut aliases,
    )?;
    series_keys
        .validate_unique_keys("series_keys (series)")
        .map_err(crate::native_error)?;
    let mut capture = |value: &Bound<'_, PyAny>, name| {
        super::bar_controls::capture_matrix(source.as_ref(), value, name, &mut roots, &mut aliases)
    };
    let values = capture(
        args.values,
        if args.estimates {
            "estimates"
        } else {
            "heights"
        },
    )?;
    let plot = Plot::captured_bar_matrix(categories, series_keys, values, !args.estimates)
        .map_err(crate::native_error)?;
    let plot = if bounds {
        plot.captured_matrix_errors(
            [capture(args.lower, "lower")?, capture(args.upper, "upper")?],
            false,
        )
        .map_err(crate::native_error)?
    } else if offsets {
        plot.captured_matrix_errors(
            [capture(args.minus, "minus")?, capture(args.plus, "plus")?],
            true,
        )
        .map_err(crate::native_error)?
    } else {
        plot
    };
    let config = Config {
        native: plot,
        origin: Origin::Core,
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(super::InitialPlot::from(finish(config, roots, aliases)))
}

arguments!(DependenceArgs {
    grid: &'a Bound<'py, PyAny>,
    individual: &'a Bound<'py, PyAny>,
    individual_ids: &'a Bound<'py, PyAny>,
    average: &'a Bound<'py, PyAny>,
    weights: &'a Bound<'py, PyAny>,
    rug_values: &'a Bound<'py, PyAny>,
    grid_data: &'a Bound<'py, PyAny>,
    average_data: &'a Bound<'py, PyAny>,
    rug_data: &'a Bound<'py, PyAny>,
});

fn individual_responses(
    source: Option<&Source<'_>>,
    args: DependenceArgs<'_, '_>,
    grid: core::data::AxisValues,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::plots::DependenceInput> {
    let ids = columns::key_axis(
        source,
        args.individual_ids,
        "individual_ids",
        false,
        roots,
        aliases,
    )?;
    let polars = columns::polars_route(source, &[args.individual])?;
    let ice = binding::prepare_series(
        source,
        args.individual,
        false,
        polars,
        roots,
        aliases,
        "individual",
    )?;
    let columns = ice.dependence_columns()?;
    core::plots::DependenceInput::individual_columns(grid, columns, ids)
        .map_err(crate::native_error)
}

pub(crate) fn partial_dependence(
    data: Option<&Bound<'_, PyAny>>,
    args: DependenceArgs<'_, '_>,
) -> PyResult<Prepared<kind::PartialDependence>> {
    use core::plots::DependenceInput;
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let mut auxiliary_tables = Vec::new();
    macro_rules! auxiliary {
        ($table:ident,$field:ident,$role:ident) => {{
            if args.$table.is_none() || data.is_some_and(|d| d.is(args.$table)) {
                bind_role!(
                    source.as_ref(),
                    args.$field,
                    &mut roots,
                    &mut aliases,
                    $field,
                    $role
                )?
            } else {
                let table = args.$table;
                let position = roots.auxiliary.iter().position(|input| {
                    input
                        .source
                        .as_ref()
                        .is_some_and(|d| d.bind(table.py()).is(table))
                });
                let index = if let Some(i) = position {
                    i
                } else {
                    let (other, local) = context(Some(table))?;
                    auxiliary_tables.push(other);
                    roots.auxiliary.push(local);
                    roots.auxiliary.len() - 1
                };
                bind_role!(
                    auxiliary_tables[index].as_ref(),
                    args.$field,
                    &mut roots.auxiliary[index],
                    &mut aliases,
                    $field,
                    $role
                )?
            }
        }};
    }
    if args.individual.is_none() != args.individual_ids.is_none()
        || (args.average.is_none() && !args.average_data.is_none())
        || (args.rug_values.is_none() && !args.rug_data.is_none())
    {
        return Err(PyTypeError::new_err("individual and individual_ids must occur together; auxiliary tables require their corresponding values"));
    }
    let grid = auxiliary!(grid_data, grid, axis);
    let mean = if args.average.is_none() {
        None
    } else {
        Some(auxiliary!(average_data, average, numeric))
    };
    let mut native = if args.individual.is_none() {
        let average = mean.ok_or_else(|| {
            PyTypeError::new_err("partial_dependence requires individual or average")
        })?;
        Plot::partial_dependence(
            DependenceInput::average(grid, average).map_err(crate::native_error)?,
        )
    } else {
        let input = individual_responses(source.as_ref(), args, grid, &mut roots, &mut aliases)?;
        let mut plot = Plot::partial_dependence(input);
        if let Some(a) = mean {
            plot = plot.average(a).map_err(crate::native_error)?;
        }
        plot
    };
    if !args.weights.is_none() {
        let w = bind_role!(
            source.as_ref(),
            args.weights,
            &mut roots,
            &mut aliases,
            weights,
            numeric
        )?;
        native = native.weights(w).map_err(crate::native_error)?;
    }
    if !args.rug_values.is_none() {
        native = native.rug_values(auxiliary!(rug_data, rug_values, axis));
    }
    for table in auxiliary_tables.into_iter().flatten() {
        table.verify()?;
    }
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(finish(
        Config {
            native,
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}
arguments!(StackplotArgs {
    x: &'a Bound<'py, PyAny>,
    value: &'a Bound<'py, PyAny>,
    series: &'a Bound<'py, PyAny>,
    series_keys: &'a Bound<'py, PyAny>,
    thickness: &'a Bound<'py, PyAny>,
});

fn independent_stack(
    args: StackplotArgs<'_, '_>,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Plot<kind::Stackplot>> {
    let mut parts = Vec::new();
    for row in args.series.try_iter()? {
        let items = super::entries(&row?, "stackplot series")?;
        let (key, table, x, v) = match items.as_slice() {
            [key, x, v] => (key, None, x, v),
            [key, table, x, v] => (key, Some(table), x, v),
            _ => {
                return Err(PyTypeError::new_err(
                    "expected (level, x, value) or (level, table, x, value)",
                ))
            }
        };
        let key = crate::values::data::capture_key(key)?;
        let (table, mut local) = context(table)?;
        let x = bind_role!(table.as_ref(), x, &mut local, aliases, x, axis)?;
        let value = bind_role!(table.as_ref(), v, &mut local, aliases, value, numeric)?;
        if let Some(table) = table {
            table.verify()?;
        }
        parts.push((key, x, value));
    }
    Plot::stackplot_series(parts).map_err(crate::native_error)
}
pub(crate) fn stackplot(
    data: Option<&Bound<'_, PyAny>>,
    args: StackplotArgs<'_, '_>,
) -> PyResult<Prepared<kind::Stackplot>> {
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let native = if args.x.is_none()
        && args.value.is_none()
        && !args.series.is_none()
        && args.series_keys.is_none()
        && args.thickness.is_none()
        && source.is_none()
    {
        independent_stack(args, &mut aliases)?
    } else {
        required(&[("x", args.x)])?;
        let x = bind_role!(source.as_ref(), args.x, &mut roots, &mut aliases, x, axis)?;
        if !args.thickness.is_none()
            && !args.series_keys.is_none()
            && args.value.is_none()
            && args.series.is_none()
        {
            let keys = args
                .series_keys
                .try_iter()?
                .map(|k| crate::values::data::capture_key(&k?))
                .collect::<PyResult<Vec<_>>>()?;
            let polars = columns::polars_route(source.as_ref(), &[args.thickness])?;
            let values = binding::prepare_series(
                source.as_ref(),
                args.thickness,
                false,
                polars,
                &mut roots,
                &mut aliases,
                "thickness",
            )?;
            if values.origin().selected_shape().len() != 2 {
                return Err(PyTypeError::new_err(
                    "thickness must be a [series, x] matrix",
                ));
            }
            let values = values.native_numeric("thickness")?;
            Plot::captured_stackplot_matrix(x, keys, values, false).map_err(crate::native_error)?
        } else if args.thickness.is_none()
            && args.series_keys.is_none()
            && !args.value.is_none()
            && !args.series.is_none()
        {
            let value = bind_role!(
                source.as_ref(),
                args.value,
                &mut roots,
                &mut aliases,
                value,
                numeric
            )?;
            let series = bind_role!(
                source.as_ref(),
                args.series,
                &mut roots,
                &mut aliases,
                series,
                category
            )?;
            if x.len() != value.len() || x.len() != series.len() {
                return Err(crate::data_error(format!(
                    "stackplot: x length {}, value length {}, series length {}",
                    x.len(),
                    value.len(),
                    series.len()
                )));
            }
            Plot::stackplot(x, value, series)
        } else {
            return Err(PyTypeError::new_err("stackplot requires x, value, series; independent series; or x, series_keys, thickness"));
        }
    };
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(finish(
        Config {
            native,
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "upset constructor dispatches mutually exclusive membership, table indicator, direct indicator, count, and mass inputs in one atomic pass"
)]
pub(crate) fn membership_plot<K: kind::Marker>(
    data: Option<&Bound<'_, PyAny>>,
    args: MembershipArgs<'_, '_>,
    build: impl FnOnce(
        core::data::SetMembership,
        Option<core::NumericValues>,
        Option<core::data::SourceRows>,
    ) -> core::Result<Plot<K>>,
) -> PyResult<Prepared<K>> {
    use crate::values::data::access::{
        parse_counts_membership, parse_indicators_membership, parse_mass_membership,
        parse_set_keys, PySetMembership,
    };

    let MembershipArgs {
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
    } = args;

    // Allow passing a SetMembership as the positional first argument `membership plot (membership)`.
    let (data, membership) = match (data, membership) {
        (Some(first), None) if first.is_instance_of::<PySetMembership>() => (None, Some(first)),
        other => other,
    };

    let data = data.filter(|d| !d.is_none());
    let membership = membership.filter(|v| !v.is_none());
    let sets = sets.filter(|v| !v.is_none());
    let set_keys = set_keys.filter(|v| !v.is_none());
    let flags = flags.filter(|v| !v.is_none());
    let intersections = intersections.filter(|v| !v.is_none());
    let intersection_mass = intersection_mass.filter(|v| !v.is_none());
    let weights = weights.filter(|v| !v.is_none());
    let source_rows = source_rows.filter(|v| !v.is_none());

    let mode_count = usize::from(membership.is_some())
        + usize::from(intersections.is_some())
        + usize::from(intersection_mass.is_some())
        + usize::from(flags.is_some())
        + usize::from(data.is_some());
    if mode_count == 0 {
        return Err(PyTypeError::new_err(
            "membership plot requires data, membership, (set_keys, flags), (set_keys, intersections), or (set_keys, intersection_mass)",
        ));
    }

    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();

    let resolved_membership = if let Some(m) = membership {
        if data.is_some()
            || sets.is_some()
            || set_keys.is_some()
            || flags.is_some()
            || intersections.is_some()
            || intersection_mass.is_some()
            || count_mode.is_some()
            || unit.is_some()
        {
            return Err(PyTypeError::new_err(
                "membership plot (membership) cannot be combined with data, sets, set_keys, flags, intersections, intersection_mass, count_mode, or unit",
            ));
        }
        m.extract::<PyRef<'_, PySetMembership>>()?.native.clone()
    } else if let Some(counts) = intersections {
        if data.is_some()
            || sets.is_some()
            || flags.is_some()
            || intersection_mass.is_some()
            || unit.is_some()
        {
            return Err(PyTypeError::new_err(
                "membership plot counts mode accepts set_keys, intersections, and optional count_mode",
            ));
        }
        let sk = set_keys.ok_or_else(|| {
            PyTypeError::new_err(
                "membership plot counts mode requires set_keys alongside intersections",
            )
        })?;
        let py = sk.py();
        let default_mode = pyo3::types::PyString::new(py, "exclusive");
        let mode = count_mode.unwrap_or(default_mode.as_any());
        parse_counts_membership(sk, counts, mode)?
    } else if let Some(mass) = intersection_mass {
        if data.is_some() || sets.is_some() || flags.is_some() || intersections.is_some() {
            return Err(PyTypeError::new_err(
                "membership plot mass mode accepts set_keys, intersection_mass, optional count_mode, and optional unit",
            ));
        }
        let sk = set_keys.ok_or_else(|| {
            PyTypeError::new_err(
                "membership plot mass mode requires set_keys alongside intersection_mass",
            )
        })?;
        let py = sk.py();
        let default_mode = pyo3::types::PyString::new(py, "exclusive");
        let mode = count_mode.unwrap_or(default_mode.as_any());
        parse_mass_membership(sk, mass, mode, unit)?
    } else if let Some(flags_arg) = flags {
        if data.is_some() || sets.is_some() || count_mode.is_some() || unit.is_some() {
            return Err(PyTypeError::new_err(
                "membership plot direct indicator mode accepts set_keys and flags (with optional weights/source_rows)",
            ));
        }
        let sk = set_keys.ok_or_else(|| {
            PyTypeError::new_err("membership plot indicator mode requires set_keys alongside flags")
        })?;
        parse_indicators_membership(sk, flags_arg)?
    } else {
        if count_mode.is_some() || unit.is_some() {
            return Err(PyTypeError::new_err(
                "count_mode and unit apply only to supplied counts/mass modes",
            ));
        }
        let table = source.as_ref().ok_or_else(|| {
            PyTypeError::new_err("membership plot table mode requires a data source")
        })?;
        let selected = table.table_selection(sets)?;
        let mut columns = Vec::with_capacity(selected.indices.len());
        let mut inferred_keys = Vec::with_capacity(selected.indices.len());
        for &col_idx in &selected.indices {
            let selector = match table {
                Source::Numpy { .. } => {
                    let signed = isize::try_from(col_idx)
                        .map_err(|_| crate::data_error("column index out of supported range"))?;
                    core::data::BindingSelector::Index(signed)
                }
                Source::Polars { names, .. } => core::data::BindingSelector::Key(
                    core::data::RawKey::from(names[col_idx].as_str()),
                ),
                Source::Pandas(t) => core::data::BindingSelector::Key(
                    crate::values::data::capture_key(&t.keys[col_idx])?,
                ),
                Source::External(t) => core::data::BindingSelector::Key(core::data::RawKey::from(
                    t.names[col_idx].as_str(),
                )),
            };
            let single = binding::Selected::column(col_idx, selector);
            let col_bool = super::channels::Booleans::selected(
                table,
                &single,
                "sets",
                &mut roots,
                &mut aliases,
            )?;
            let col_values = col_bool.native()?;
            if let Some((key, _)) = col_bool.origin().field(0) {
                inferred_keys.push(key);
            } else {
                let idx = i128::try_from(col_idx).unwrap_or_default();
                inferred_keys.push(core::data::RawKey::Integer(core::data::ExactInteger::from(
                    idx,
                )));
            }
            columns.push(col_values);
        }
        let raw_keys = if let Some(sk) = set_keys {
            parse_set_keys(sk)?
        } else {
            core::data::RawKeyValues::new("set_keys", inferred_keys).map_err(crate::native_error)?
        };
        core::data::SetMembership::from_indicator_columns(raw_keys, columns)
            .map_err(crate::native_error)?
    };

    let weights = weights
        .map(|w| {
            Scalar::prepare(
                source.as_ref(),
                w,
                super::array::Role::Numeric,
                "weights",
                &mut roots,
                &mut aliases,
            )?
            .numeric("weights")
        })
        .transpose()?;
    let ids = source_rows
        .map(|sr| binding::capture_rows(&mut roots, sr, &mut aliases, |_| Ok(())))
        .transpose()?;
    let native = build(resolved_membership, weights, ids).map_err(crate::native_error)?;
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(finish(
        Config {
            native,
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}

#[derive(Clone, Copy)]
pub(crate) struct IndicatorArgs<'a, 'py> {
    pub(crate) value: Option<&'a Bound<'py, PyAny>>,
    pub(crate) reference: Option<&'a Bound<'py, PyAny>>,
    pub(crate) delta: Option<&'a str>,
    pub(crate) delta_value: Option<&'a Bound<'py, PyAny>>,
    pub(crate) delta_kind: Option<&'a str>,
    pub(crate) reduction: Option<&'a Bound<'py, PyAny>>,
    pub(crate) reference_reduction: Option<&'a Bound<'py, PyAny>>,
    pub(crate) value_type: Option<&'a str>,
    pub(crate) reference_type: Option<&'a str>,
}

fn indicator_scalar(value: &Bound<'_, PyAny>) -> PyResult<core::IndicatorScalar> {
    use pyo3::types::{PyBool, PyInt};
    if let Ok(quantity) = value.cast::<crate::values::units::PyQuantity>() {
        return Ok(core::IndicatorScalar::from(&quantity.get().0));
    }
    if value.is_instance_of::<PyBool>()
        || value.hasattr("__len__")? && !value.is_instance_of::<PyInt>()
    {
        return Err(PyTypeError::new_err(
            "indicator requires a scalar; columns require an explicit reduction",
        ));
    }
    if value.hasattr("__index__")? {
        let integer = value.call_method0("__index__")?;
        return Ok(core::IndicatorScalar::integer(
            crate::values::data::exact_integer(&integer)?,
        ));
    }
    core::IndicatorScalar::new(value.extract()?).map_err(crate::native_error)
}

fn indicator_reduction(value: &Bound<'_, PyAny>) -> PyResult<core::IndicatorReduction> {
    use core::IndicatorReduction as R;
    if let Ok(name) = value.extract::<String>() {
        return match name.as_str() {
            "last_valid" => Ok(R::LastValid),
            "mean" => Ok(R::mean()),
            "median" => Ok(R::median()),
            "sum" => Ok(R::sum()),
            _ => Err(PyTypeError::new_err(
                "expected last_valid, mean, median, sum or a quantile probability",
            )),
        };
    }
    if value.is_instance_of::<pyo3::types::PyBool>() {
        return Err(PyTypeError::new_err(
            "quantile probability cannot be boolean",
        ));
    }
    R::quantile(value.extract()?).map_err(crate::native_error)
}

enum IndicatorOperand {
    Scalar(core::IndicatorScalar),
    Numeric(core::NumericValues, core::IndicatorReduction),
    Integer(core::data::IntegerValues, core::IndicatorReduction),
}

fn indicator_operand(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    reduction: Option<&Bound<'_, PyAny>>,
    ty: Option<&str>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<IndicatorOperand> {
    let Some(reduction) = reduction else {
        if ty.is_some() {
            return Err(PyTypeError::new_err(
                "column type requires an explicit reduction",
            ));
        }
        return indicator_scalar(value).map(IndicatorOperand::Scalar);
    };
    let reduction = indicator_reduction(reduction)?;
    match ty {
        Some("integer") => Ok(IndicatorOperand::Integer(
            super::panel::capture_id(source, value, role, role, roots, aliases)?,
            reduction,
        )),
        Some("numeric") | None => {
            let bound = Scalar::prepare(
                source,
                value,
                super::array::Role::Numeric,
                role,
                roots,
                aliases,
            )?
            .numeric(role)?;
            Ok(IndicatorOperand::Numeric(bound, reduction))
        }
        _ => Err(PyTypeError::new_err(
            "expected numeric or integer column type",
        )),
    }
}

pub(crate) fn indicator(
    data: Option<&Bound<'_, PyAny>>,
    args: IndicatorArgs<'_, '_>,
) -> PyResult<Prepared<kind::Indicator>> {
    let (source, mut roots) = context(data)?;
    let mut aliases = Vec::new();
    let parse = |name| core::Delta::parse(name).map_err(crate::native_error);
    if args.reference.is_none()
        && (args.reference_type.is_some() || args.reference_reduction.is_some())
    {
        return Err(PyTypeError::new_err(
            "reference column options require reference",
        ));
    }
    if source.is_some() && args.reduction.is_none() && args.reference_reduction.is_none() {
        return Err(PyTypeError::new_err(
            "indicator data requires a column reduction",
        ));
    }
    let native = match (args.value, args.delta_value, args.delta_kind) {
        (None, Some(d), Some(kind))
            if args.reference.is_none()
                && args.delta.is_none()
                && args.reduction.is_none()
                && args.value_type.is_none() =>
        {
            Plot::indicator_delta(indicator_scalar(d)?, parse(kind)?)
        }
        (Some(value), None, None) => {
            let plot = match indicator_operand(
                source.as_ref(),
                value,
                args.reduction,
                args.value_type,
                "value",
                &mut roots,
                &mut aliases,
            )? {
                IndicatorOperand::Scalar(v) => Plot::indicator(v),
                IndicatorOperand::Numeric(v, r) => Plot::indicator_values(v, r),
                IndicatorOperand::Integer(v, r) => Plot::indicator_integers(v, r),
            };
            match (args.reference, args.delta) {
                (None, None) => plot,
                (None, Some(kind)) => plot.delta_kind(parse(kind)?),
                (Some(_), None) => return Err(PyTypeError::new_err("reference requires delta")),
                (Some(reference), Some(kind)) => {
                    let kind = parse(kind)?;
                    match indicator_operand(
                        source.as_ref(),
                        reference,
                        args.reference_reduction,
                        args.reference_type,
                        "reference",
                        &mut roots,
                        &mut aliases,
                    )? {
                        IndicatorOperand::Scalar(v) => plot.delta(v, kind),
                        IndicatorOperand::Numeric(v, r) => plot.delta_values(v, r, kind),
                        IndicatorOperand::Integer(v, r) => plot.delta_integers(v, r, kind),
                    }
                }
            }
        }
        _ => {
            return Err(PyTypeError::new_err(
                "supply value with optional delta, or delta_value with delta_kind",
            ))
        }
    };
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(finish(
        Config {
            native,
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}

pub(crate) struct PreparedWeights {
    pub(crate) values: core::NumericValues,
    pub(crate) roots: InputRoots,
    pub(crate) aliases: Vec<(String, String)>,
}

pub(crate) fn membership_weights(
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<PreparedWeights> {
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let scalar = Scalar::fresh(
        &mut staged,
        value,
        super::array::Role::Numeric,
        "weights",
        &mut aliases,
    )?;
    let values = scalar.numeric("weights")?;
    Ok(PreparedWeights {
        values,
        roots: staged,
        aliases,
    })
}
