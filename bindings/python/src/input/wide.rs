//! Constructors and edits whose single/many/grid shape is adapter-owned.

use lichtung_plot::{self as core, data::AxisValues, kind, NumericValues, Plot};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use super::array::Role;
use super::binding::{self, Y};
use super::columns::{self, Scalar};
use super::families::{
    self, BoxenplotArgs, BoxenplotSummaryArgs, BoxplotArgs, BoxplotSummaryArgs, HeatmapArgs,
    LineArgs, MatrixArgs, RaincloudArgs, ViolinArgs, ViolinCurvesArgs,
};
use super::{Config, InputRoots, Origin, Prepared};

// The first role has already gone through the original row-repeat protocol.
// The actual series/collection remains ordinary, with native_slots=false.
macro_rules! wide_config {
    ($function:ident, $kind:ident, $first:ty, $indexed:ident, $indexed_from:ident, $role:literal) => {
        pub(super) fn $function(
            series: &Y,
            first: Option<$first>,
        ) -> PyResult<Config<kind::$kind>> {
            if !series.collection() {
                let first = first.ok_or_else(|| {
                    PyTypeError::new_err("generated-position mode requires a column collection")
                })?;
                let values = series.native_numeric($role)?;
                return match series {
                    Y::Native { polars: false, .. } | Y::NdSelected { .. } | Y::NdDirect { .. } => {
                        Ok(families::from_nd(
                            nd::$kind::new(first, values).map_err(super::nd_error)?,
                        ))
                    }
                    Y::Native { polars: true, .. } | Y::PlSelected { .. } | Y::PlDirect { .. } => {
                        Ok(families::from_pl(
                            pl::$kind::new(first, values).map_err(super::pl_error)?,
                        ))
                    }
                };
            }
            match series {
                Y::Native { .. } => Err(PyTypeError::new_err(
                    "this mode requires a column collection",
                )),
                Y::NdSelected { selected, columns } => columns.with_projection(|projection| {
                    let adapter = if let Some(first) = first {
                        nd::$kind::from_data(projection, first, selected.indices.as_slice())
                    } else {
                        nd::$kind::$indexed_from(projection, selected.indices.as_slice())
                    }
                    .map_err(super::nd_error)?;
                    Ok(families::from_nd(adapter))
                }),
                Y::NdDirect { values, origin, .. } => {
                    binding::with_direct_projection(values, origin, |projection| {
                        let adapter = if let Some(first) = first {
                            nd::$kind::new(first, &projection)
                        } else {
                            nd::$kind::$indexed(&projection)
                        }
                        .map_err(super::nd_error)?;
                        Ok(families::from_nd(adapter))
                    })
                }
                Y::PlSelected {
                    columns,
                    rows,
                    names,
                    origin,
                    ..
                } => {
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    let projection = pl::binding::ColumnProjection::new(*rows, &names, columns)
                        .map_err(super::pl_error)?
                        .with_origin(origin)
                        .map_err(super::pl_error)?;
                    let adapter = if let Some(first) = first {
                        pl::$kind::new(first, &projection)
                    } else {
                        pl::$kind::$indexed(&projection)
                    }
                    .map_err(super::pl_error)?;
                    Ok(families::from_pl(adapter))
                }
                Y::PlDirect {
                    columns,
                    names,
                    named_frame_rows,
                    origin,
                    ..
                } => {
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    let projection =
                        binding::pl_direct_projection(*named_frame_rows, &names, columns)?
                            .with_origin(origin)
                            .map_err(super::pl_error)?;
                    let adapter = if let Some(first) = first {
                        pl::$kind::new(first, &projection)
                    } else {
                        pl::$kind::$indexed(&projection)
                    }
                    .map_err(super::pl_error)?;
                    Ok(families::from_pl(adapter))
                }
            }
        }
    };
}
wide_config!(
    scatter_config,
    Scatter,
    AxisValues,
    indexed,
    indexed_from_data,
    "y"
);
wide_config!(
    line_config,
    Line,
    AxisValues,
    indexed,
    indexed_from_data,
    "y"
);
wide_config!(
    boxplot_config,
    Boxplot,
    AxisValues,
    columns,
    columns_from_data,
    "value"
);
wide_config!(
    boxenplot_config,
    Boxenplot,
    AxisValues,
    columns,
    columns_from_data,
    "value"
);
wide_config!(
    violin_config,
    Violin,
    AxisValues,
    columns,
    columns_from_data,
    "value"
);
wide_config!(
    raincloud_config,
    Raincloud,
    AxisValues,
    columns,
    columns_from_data,
    "value"
);

fn mode(
    data: Option<&Bound<'_, PyAny>>,
    first: &Bound<'_, PyAny>,
    values: &Bound<'_, PyAny>,
    generated: bool,
    discovery: bool,
    unset: &Bound<'_, PyAny>,
    first_name: &str,
) -> PyResult<()> {
    if generated {
        if families::present(first, unset) {
            return Err(PyTypeError::new_err(format!(
                "generated-position mode excludes {first_name}"
            )));
        }
    } else if !families::present(first, unset) {
        return Err(PyTypeError::new_err(format!(
            "ordinary form requires {first_name}"
        )));
    } else {
        families::required(&[(first_name, first)])?;
    }
    if discovery {
        if !generated || data.is_none_or(Bound::is_none) || families::present(values, unset) {
            return Err(PyTypeError::new_err(
                "numeric_only requires data, explicit generated-position mode and omitted variables",
            ));
        }
    } else if !families::present(values, unset) || values.is_none() {
        return Err(PyTypeError::new_err(
            "a non-None variable input is required",
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "handles numeric wide-expansion and single-series temporal line binding together"
)]
pub(crate) fn line(
    data: Option<&Bound<'_, PyAny>>,
    args: LineArgs<'_, '_>,
) -> PyResult<Prepared<kind::Line>> {
    mode(
        data,
        args.x,
        args.y,
        args.by_row_position,
        args.numeric_only,
        args.unset,
        "x",
    )?;
    let (source, mut roots) = families::context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[args.y, args.x])?;
    let mut aliases = Vec::new();
    if !args.by_row_position && !args.numeric_only {
        if let Some(y_temporal) =
            columns::try_temporal_axis(source.as_ref(), args.y, "y", 1, &mut roots, &mut aliases)?
        {
            let x_val = if let Some(temporal) = columns::try_temporal_axis(
                source.as_ref(),
                args.x,
                "x",
                1,
                &mut roots,
                &mut aliases,
            )? {
                temporal
            } else {
                let scalar = Scalar::prepare(
                    source.as_ref(),
                    args.x,
                    Role::Numeric,
                    "x",
                    &mut roots,
                    &mut aliases,
                )?;
                AxisValues::Numeric(scalar.adopt_rows(scalar.numeric_repeated("x", 1)?, false))
            };
            let config = Config {
                native: Plot::line(x_val, y_temporal),
                origin: Origin::Core,
            };
            let config = super::channels::initial_hue(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                args.hue,
            )?;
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
            return Ok(families::finish(config, roots, aliases));
        }
    }
    let mut y = binding::prepare_series(
        source.as_ref(),
        args.y,
        args.numeric_only,
        polars,
        &mut roots,
        &mut aliases,
        "y",
    )?;
    let copies = y.copies_for("y")?;
    let x = if args.by_row_position {
        None
    } else if let Some(temporal) = columns::try_temporal_axis_scoped(
        source.as_ref(),
        args.x,
        "x",
        copies,
        y.collection(),
        &mut roots,
        &mut aliases,
    )? {
        Some(temporal)
    } else {
        let scalar = Scalar::prepare(
            source.as_ref(),
            args.x,
            Role::Numeric,
            "x",
            &mut roots,
            &mut aliases,
        )?;
        Some(AxisValues::Numeric(scalar.adopt_rows(
            scalar.numeric_repeated("x", copies)?,
            y.collection(),
        )))
    };
    let config = if args.by_row_position && !y.collection() {
        let values = y.native_numeric("y")?;
        if polars {
            families::from_pl(pl::Line::indexed(values).map_err(super::pl_error)?)
        } else {
            families::from_nd(nd::Line::indexed(values).map_err(super::nd_error)?)
        }
    } else {
        line_config(&y, x)?
    };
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
    Ok(families::finish(config, roots, aliases))
}

macro_rules! distribution {
    ($function:ident, $args:ident, $kind:ident, $config:ident, $native:expr) => {
        pub(crate) fn $function(
            data: Option<&Bound<'_, PyAny>>,
            args: $args<'_, '_>,
        ) -> PyResult<Prepared<kind::$kind>> {
            mode(
                data,
                args.category,
                args.value,
                args.by_column_name,
                args.numeric_only,
                args.unset,
                "category",
            )?;
            distribution_samples(
                data,
                args.category,
                args.value,
                args.series,
                args.by_column_name,
                args.numeric_only,
                $config,
                $native,
            )
        }
    };
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared sample form keeps both explicit modes"
)]
fn distribution_samples<K: kind::Series<SeriesMode = ()>>(
    data: Option<&Bound<'_, PyAny>>,
    category: &Bound<'_, PyAny>,
    value: &Bound<'_, PyAny>,
    series: Option<&Bound<'_, PyAny>>,
    by_column_name: bool,
    numeric_only: bool,
    construct: fn(&Y, Option<AxisValues>) -> PyResult<Config<K>>,
    native: fn(AxisValues, NumericValues) -> Plot<K>,
) -> PyResult<Prepared<K>> {
    let core = data.is_none_or(Bound::is_none)
        && !by_column_name
        && binding::flat_native(category)?
        && binding::flat_native(value)?;
    let (source, mut roots) = families::context(data)?;
    let polars = columns::polars_route(source.as_ref(), &[value, category])?;
    let mut aliases = Vec::new();
    let mut values = binding::prepare_series(
        source.as_ref(),
        value,
        numeric_only,
        polars,
        &mut roots,
        &mut aliases,
        "value",
    )?;
    if by_column_name && !values.collection() {
        return Err(PyTypeError::new_err(
            "by_column_name requires a column collection or rectangle",
        ));
    }
    let copies = values.copies_for("value")?;
    let category = if by_column_name {
        None
    } else {
        Some(columns::bind_axis(
            source.as_ref(),
            category,
            "category",
            None,
            values.collection().then_some(copies),
            &mut roots,
            &mut aliases,
        )?)
    };
    let config = if core {
        Config {
            native: native(
                category.expect("ordinary sample form"),
                values.native_numeric("value")?,
            ),
            origin: Origin::Core,
        }
    } else {
        construct(&values, category)?
    };
    let config =
        super::channels::initial_series(config, source.as_ref(), &mut roots, &mut aliases, series)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

distribution!(boxplot, BoxplotArgs, Boxplot, boxplot_config, Plot::boxplot);
distribution!(
    boxenplot,
    BoxenplotArgs,
    Boxenplot,
    boxenplot_config,
    Plot::boxenplot
);
distribution!(violin, ViolinArgs, Violin, violin_config, Plot::violin);

#[expect(
    clippy::too_many_lines,
    reason = "binds required and optional BoxSummary columns in one capture pass"
)]
pub(crate) fn boxplot_summary_data(
    data: Option<&Bound<'_, PyAny>>,
    args: BoxplotSummaryArgs<'_, '_>,
) -> PyResult<Prepared<kind::Boxplot>> {
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let cat = columns::profile_axis_scoped(
        source.as_ref(),
        args.category,
        "category",
        &mut roots,
        &mut aliases,
    )?;
    let q1 =
        columns::profile_numeric_scoped(source.as_ref(), args.q1, "q1", &mut roots, &mut aliases)?;
    let median = columns::profile_numeric_scoped(
        source.as_ref(),
        args.median,
        "median",
        &mut roots,
        &mut aliases,
    )?;
    let q3 =
        columns::profile_numeric_scoped(source.as_ref(), args.q3, "q3", &mut roots, &mut aliases)?;
    let low = columns::profile_numeric_scoped(
        source.as_ref(),
        args.low,
        "low",
        &mut roots,
        &mut aliases,
    )?;
    let high = columns::profile_numeric_scoped(
        source.as_ref(),
        args.high,
        "high",
        &mut roots,
        &mut aliases,
    )?;
    let cat_dim = lichtung_plot::data::GroupDimensionRef::Named(lichtung_plot::data::RawKey::from(
        cat.name(),
    ));
    let mut dims = vec![cat_dim];
    let mut cols = vec![cat];
    if let Some(series) = args.series.filter(|s| !s.is_none()) {
        let ser = columns::key_axis(
            source.as_ref(),
            series,
            "series",
            false,
            &mut roots,
            &mut aliases,
        )?;
        dims.push(lichtung_plot::data::GroupDimension::Series.into());
        cols.push(ser);
    }
    let groups = lichtung_plot::data::GroupKeys::new(dims, cols).map_err(crate::native_error)?;
    let mut summary =
        lichtung_plot::plots::BoxSummary::from_groups(groups, q1, median, q3, low, high)
            .map_err(crate::native_error)?;
    if let Some(mean) = args.mean.filter(|m| !m.is_none()) {
        let m = columns::profile_numeric_scoped(
            source.as_ref(),
            mean,
            "mean",
            &mut roots,
            &mut aliases,
        )?;
        summary = summary.means(m).map_err(crate::native_error)?;
    }
    let nlo = args.notch_lower.filter(|v| !v.is_none());
    let nhi = args.notch_upper.filter(|v| !v.is_none());
    if nlo.is_some() != nhi.is_some() {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "notch_lower and notch_upper must be supplied together",
        ));
    }
    if let (Some(nlo), Some(nhi)) = (nlo, nhi) {
        let lo = columns::profile_numeric_scoped(
            source.as_ref(),
            nlo,
            "notch_lower",
            &mut roots,
            &mut aliases,
        )?;
        let hi = columns::profile_numeric_scoped(
            source.as_ref(),
            nhi,
            "notch_upper",
            &mut roots,
            &mut aliases,
        )?;
        summary = summary.notches(lo, hi).map_err(crate::native_error)?;
    }
    let flo = args.lower_fence.filter(|v| !v.is_none());
    let fhi = args.upper_fence.filter(|v| !v.is_none());
    if flo.is_some() != fhi.is_some() {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "lower_fence and upper_fence must be supplied together",
        ));
    }
    if let (Some(flo), Some(fhi)) = (flo, fhi) {
        let lo = columns::profile_numeric_scoped(
            source.as_ref(),
            flo,
            "lower_fence",
            &mut roots,
            &mut aliases,
        )?;
        let hi = columns::profile_numeric_scoped(
            source.as_ref(),
            fhi,
            "upper_fence",
            &mut roots,
            &mut aliases,
        )?;
        summary = summary.fences(lo, hi).map_err(crate::native_error)?;
    }
    let config = Config {
        native: Plot::boxplot_summary(summary),
        origin: Origin::Core,
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

pub(crate) fn boxenplot_summary_data(
    data: Option<&Bound<'_, PyAny>>,
    args: BoxenplotSummaryArgs<'_, '_>,
) -> PyResult<Prepared<kind::Boxenplot>> {
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let cat = columns::profile_axis_scoped(
        source.as_ref(),
        args.category,
        "category",
        &mut roots,
        &mut aliases,
    )?;
    let lower = columns::profile_numeric_scoped(
        source.as_ref(),
        args.lower,
        "lower",
        &mut roots,
        &mut aliases,
    )?;
    let upper = columns::profile_numeric_scoped(
        source.as_ref(),
        args.upper,
        "upper",
        &mut roots,
        &mut aliases,
    )?;
    let median = columns::profile_numeric_scoped(
        source.as_ref(),
        args.median,
        "median",
        &mut roots,
        &mut aliases,
    )?;
    let level_obj = if let Some(table) = data {
        if let Ok(col_name) = args.level.extract::<String>() {
            table.get_item(col_name)?
        } else {
            args.level.clone()
        }
    } else {
        args.level.clone()
    };
    let levels = crate::values::results::py_extract_letter_levels(&level_obj)?;
    let summary = lichtung_plot::plots::LetterValues::new(cat, levels, lower, upper, median)
        .map_err(crate::native_error)?;
    let config = Config {
        native: Plot::boxenplot_summary(summary),
        origin: Origin::Core,
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

fn bind_profile_curves<K: kind::ExactFamily>(
    data: Option<&Bound<'_, PyAny>>,
    args: ViolinCurvesArgs<'_, '_>,
    build: impl FnOnce(lichtung_plot::plots::DensityProfiles) -> Plot<K>,
) -> PyResult<Prepared<K>> {
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let cat = columns::profile_axis_scoped(
        source.as_ref(),
        args.category,
        "category",
        &mut roots,
        &mut aliases,
    )?;
    let coord = columns::profile_numeric_scoped(
        source.as_ref(),
        args.coordinate,
        "coordinate",
        &mut roots,
        &mut aliases,
    )?;
    let dens = columns::profile_numeric_scoped(
        source.as_ref(),
        args.density,
        "density",
        &mut roots,
        &mut aliases,
    )?;
    let cat_dim = lichtung_plot::data::GroupDimensionRef::Named(lichtung_plot::data::RawKey::from(
        cat.name(),
    ));
    let mut dims = vec![cat_dim];
    let mut cols = vec![cat];
    if let Some(series) = args.series.filter(|s| !s.is_none()) {
        let ser = columns::key_axis(
            source.as_ref(),
            series,
            "series",
            false,
            &mut roots,
            &mut aliases,
        )?;
        dims.push(lichtung_plot::data::GroupDimension::Series.into());
        cols.push(ser);
    }
    let groups = lichtung_plot::data::GroupKeys::new(dims, cols).map_err(crate::native_error)?;
    let profiles = lichtung_plot::plots::DensityProfiles::new(groups, coord, dens)
        .map_err(crate::native_error)?;
    let config = Config {
        native: build(profiles),
        origin: Origin::Core,
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

pub(crate) fn violin_curves_data(
    data: Option<&Bound<'_, PyAny>>,
    args: ViolinCurvesArgs<'_, '_>,
) -> PyResult<Prepared<kind::Violin>> {
    bind_profile_curves(data, args, Plot::violin_curves)
}

pub(crate) fn ridgeline_curves_data(
    data: Option<&Bound<'_, PyAny>>,
    args: ViolinCurvesArgs<'_, '_>,
) -> PyResult<Prepared<kind::Ridgeline>> {
    bind_profile_curves(data, args, Plot::ridgeline_curves)
}

pub(super) fn raincloud_samples(
    data: Option<&Bound<'_, PyAny>>,
    args: &RaincloudArgs<'_, '_>,
) -> PyResult<Prepared<kind::Raincloud>> {
    mode(
        data,
        args.category,
        args.value,
        args.by_column_name,
        args.numeric_only,
        args.unset,
        "category",
    )?;
    distribution_samples(
        data,
        args.category,
        args.value,
        args.series,
        args.by_column_name,
        args.numeric_only,
        raincloud_config,
        |category, values| Plot::raincloud(core::plots::RaincloudInput::samples(category, values)),
    )
}

macro_rules! collection_config {
    ($function:ident, $kind:ident) => {
        fn $function(series: &Y) -> PyResult<Config<kind::$kind>> {
            match series {
                Y::Native { .. } => Err(PyTypeError::new_err(
                    "this mode requires a column collection",
                )),
                Y::NdSelected { selected, columns } => columns.with_projection(|projection| {
                    let adapter = nd::$kind::from_data(projection, selected.indices.as_slice())
                        .map_err(super::nd_error)?;
                    Ok(families::from_nd(adapter))
                }),
                Y::NdDirect { values, origin, .. } => {
                    binding::with_direct_projection(values, origin, |projection| {
                        let adapter = nd::$kind::new(&projection).map_err(super::nd_error)?;
                        Ok(families::from_nd(adapter))
                    })
                }
                Y::PlSelected {
                    columns,
                    rows,
                    names,
                    origin,
                    ..
                } => {
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    let projection = pl::binding::ColumnProjection::new(*rows, &names, columns)
                        .map_err(super::pl_error)?
                        .with_origin(origin)
                        .map_err(super::pl_error)?;
                    Ok(families::from_pl(
                        pl::$kind::new(&projection).map_err(super::pl_error)?,
                    ))
                }
                Y::PlDirect {
                    columns,
                    names,
                    named_frame_rows,
                    origin,
                    ..
                } => {
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    let projection =
                        binding::pl_direct_projection(*named_frame_rows, &names, columns)?
                            .with_origin(origin)
                            .map_err(super::pl_error)?;
                    Ok(families::from_pl(
                        pl::$kind::new(&projection).map_err(super::pl_error)?,
                    ))
                }
            }
        }
    };
}
collection_config!(heatmap_grid, Heatmap);
collection_config!(matrix_config, Matrix);

pub(crate) fn heatmap(
    data: Option<&Bound<'_, PyAny>>,
    args: HeatmapArgs<'_, '_>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let grid = families::present(args.grid, args.unset);
    let records = [args.x, args.y, args.fill].map(|value| families::present(value, args.unset));
    if (grid && records.iter().any(|present| *present))
        || (!grid && !records.iter().all(|present| *present))
    {
        return Err(PyTypeError::new_err(
            "heatmap requires exactly grid or complete x, y, fill records",
        ));
    }
    if grid {
        families::required(&[("grid", args.grid)])?;
    } else {
        families::required(&[("x", args.x), ("y", args.y), ("fill", args.fill)])?;
    }
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let polars = if grid {
        columns::polars_route(source.as_ref(), &[args.grid])?
    } else {
        columns::polars_route(source.as_ref(), &[args.x, args.y, args.fill])?
    };
    let config = if grid {
        let values = binding::prepare_series(
            source.as_ref(),
            args.grid,
            false,
            polars,
            &mut roots,
            &mut aliases,
            "grid",
        )?;
        if !values.collection() {
            return Err(PyTypeError::new_err(
                "grid requires a rectangle or ordered column collection",
            ));
        }
        heatmap_grid(&values)?
    } else {
        let x = Scalar::prepare(
            source.as_ref(),
            args.x,
            Role::Category,
            "x",
            &mut roots,
            &mut aliases,
        )?
        .category("x")?;
        let y = Scalar::prepare(
            source.as_ref(),
            args.y,
            Role::Category,
            "y",
            &mut roots,
            &mut aliases,
        )?
        .category("y")?;
        let fill = Scalar::prepare(
            source.as_ref(),
            args.fill,
            Role::Numeric,
            "",
            &mut roots,
            &mut aliases,
        )?
        .numeric("fill")?;
        if data.is_none_or(Bound::is_none)
            && binding::flat_native(args.x)?
            && binding::flat_native(args.y)?
            && binding::flat_native(args.fill)?
        {
            Config {
                native: Plot::heatmap(x, y, fill),
                origin: Origin::Core,
            }
        } else if polars {
            families::from_pl(pl::Heatmap::records(x, y, fill).map_err(super::pl_error)?)
        } else {
            families::from_nd(nd::Heatmap::records(x, y, fill).map_err(super::nd_error)?)
        }
    };
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

fn matrix_pairs(
    source: &binding::Source<'_>,
    x: &Bound<'_, PyAny>,
    y: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Config<kind::Matrix>> {
    use std::collections::HashMap;
    let axis = |value: &Bound<'_, PyAny>, name| {
        source
            .resolve(value)?
            .filter(|v| v.collection)
            .ok_or_else(|| {
                PyTypeError::new_err(format!("matrix {name} requires a column collection"))
            })
    };
    let xs = axis(x, "x_vars")?;
    let ys = axis(y, "y_vars")?;
    let mut cache = HashMap::<usize, NumericValues>::new();
    let mut read = |selected: binding::Selected| -> PyResult<_> {
        let (names, origin) = source.capture_selection(&selected, roots, aliases)?;
        let mut values = Vec::with_capacity(names.len());
        let width = names.len();
        let rows = source.shape().0;
        rows.checked_mul(width)
            .ok_or_else(|| crate::data_error("Matrix selection size overflow"))?;
        for (slot, (name, index)) in names.into_iter().zip(selected.indices).enumerate() {
            // The variable directory deduplicates a shared key by its full
            // binding, including source slots. Keep the two selection rules
            // separately in the pair origins passed to captured_matrix_pairs.
            if let Some(column) = cache.get(&index) {
                values.push(column.clone());
                continue;
            }
            let raw = source.numpy_column(index, Role::Numeric)?;
            let numbers = if raw.unit().is_some() || matches!(source, binding::Source::External(_))
            {
                raw.measurement(&name)?
            } else {
                let column = raw
                    .view()
                    .numeric_column(0, "matrix variables")
                    .map_err(super::nd_error)?;
                NumericValues::nullable(name.clone(), column)
            };
            let (key, label) = origin
                .field(slot)
                .unwrap_or_else(|| (index.into(), name.clone()));
            let column = numbers
                .with_source_slots(
                    origin.clone(),
                    (0..rows).map(|row| row * width + slot).collect(),
                )
                .map_err(crate::native_error)?
                .with_field_key(key, label);
            cache.insert(index, column.clone());
            values.push(column);
        }
        Ok((values, origin))
    };
    let (columns, x_source) = read(xs)?;
    let (rows, y_source) = read(ys)?;
    Config::restored(
        Plot::captured_matrix_pairs(columns, rows, [x_source, y_source])
            .map_err(crate::native_error)?,
    )
}

pub(crate) fn matrix(
    data: Option<&Bound<'_, PyAny>>,
    args: MatrixArgs<'_, '_>,
) -> PyResult<Prepared<kind::Matrix>> {
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let config = if families::present(args.x_vars, args.unset)
        || families::present(args.y_vars, args.unset)
    {
        if args.numeric_only
            || families::present(args.variables, args.unset)
            || !families::present(args.x_vars, args.unset)
            || !families::present(args.y_vars, args.unset)
        {
            return Err(PyTypeError::new_err(
                "matrix requires both x_vars and y_vars, without variables or numeric_only",
            ));
        }
        let table = source
            .as_ref()
            .ok_or_else(|| PyTypeError::new_err("matrix x_vars and y_vars require data"))?;
        matrix_pairs(table, args.x_vars, args.y_vars, &mut roots, &mut aliases)?
    } else {
        if args.numeric_only {
            if data.is_none_or(Bound::is_none) || families::present(args.variables, args.unset) {
                return Err(PyTypeError::new_err(
                    "numeric_only requires data and omitted variables",
                ));
            }
        } else if !families::present(args.variables, args.unset) || args.variables.is_none() {
            return Err(PyTypeError::new_err(
                "matrix requires variables or explicit numeric discovery",
            ));
        }
        let polars = columns::polars_route(source.as_ref(), &[args.variables])?;
        let values = binding::prepare_series(
            source.as_ref(),
            args.variables,
            args.numeric_only,
            polars,
            &mut roots,
            &mut aliases,
            "variables",
        )?;
        if !values.collection() {
            return Err(PyTypeError::new_err(
                "matrix requires a rectangle or ordered column collection",
            ));
        }
        matrix_config(&values)?
    };
    let config = config.map_native(|plot| plot.corner(args.corner));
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
    Ok(families::finish(config, roots, aliases))
}

pub(crate) fn line_band(
    config: &Config<kind::Line>,
    roots: &InputRoots,
    lower: &Bound<'_, PyAny>,
    upper: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Line>> {
    families::required(&[("lower", lower), ("upper", upper)])?;
    let mut roots = roots.stage(lower.py())?;
    let mut aliases = Vec::new();
    let polars = matches!(config.origin, Origin::Polars(_));
    let mut lower = binding::fresh_series(&mut roots, lower, polars, &mut aliases, "lower")?;
    lower.copies_for("lower")?;
    let mut upper = binding::fresh_series(&mut roots, upper, polars, &mut aliases, "upper")?;
    upper.copies_for("upper")?;
    let expected = match &config.origin {
        Origin::Core => None,
        Origin::Nd(metadata) => metadata.wide_shape(),
        Origin::Polars(metadata) => metadata.wide_shape(),
    };
    for bound in [&lower, &upper] {
        let actual = if bound.collection() {
            let shape = bound.origin().selected_shape();
            Some((shape[0], shape[1]))
        } else {
            None
        };
        if actual != expected {
            return Err(crate::data_error(
                "bounds must match the line's single-variable or selected-column shape",
            ));
        }
    }
    let lower = lower.native_numeric("lower")?;
    let upper = upper.native_numeric("upper")?;
    let config = match &config.origin {
        Origin::Core => config
            .clone()
            .map_native(|native| native.band(core::data::Bounds::new(lower, upper))),
        Origin::Nd(metadata) => families::from_nd(
            nd::Line::from_parts(config.native.clone(), metadata.clone())
                .band(lower, upper)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => families::from_pl(
            pl::Line::from_parts(config.native.clone(), metadata.clone())
                .band(lower, upper)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}

// A native rectangle is indexed [level, observation]. Column selectors and
// bound columns keep the original vector sources, including null metadata.
fn interval_rows<'py>(value: &Bound<'py, PyAny>) -> PyResult<(Bound<'py, PyAny>, bool)> {
    use pyo3::types::{PyInt, PyList, PyString};
    if value.is_instance_of::<crate::values::data::PyNdArray>()
        || super::instance(value, "numpy", "ndarray")?
    {
        return Ok((value.clone(), false));
    }
    if value.is_instance_of::<PyString>() {
        return Err(crate::data_error(
            "interval_bands: supply one column per level",
        ));
    }
    let rows = value.try_iter()?.collect::<PyResult<Vec<_>>>()?;
    let wide = if let Some(first) = rows.first() {
        first.is_instance_of::<PyString>()
            || first.is_instance_of::<PyInt>()
            || first.is_instance_of::<crate::values::data::PyNumericValues>()
            || first.is_instance_of::<crate::values::data::access::PyAxisValues>()
            || super::selectors::description(first)?.is_some()
            || super::instance(first, "numpy", "integer")?
            || super::instance(first, "polars", "Series")?
            || super::instance(first, "pandas", "Series")?
    } else {
        false
    };
    Ok((PyList::new(value.py(), rows)?.into_any(), wide))
}

pub(crate) fn line_band_levels(
    config: &Config<kind::Line>,
    roots: &InputRoots,
    bands: Option<&Bound<'_, PyAny>>,
    levels: Option<&Bound<'_, PyAny>>,
    lower: Option<&Bound<'_, PyAny>>,
    upper: Option<&Bound<'_, PyAny>>,
    unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<Prepared<kind::Line>> {
    let py = bands
        .or(levels)
        .or(lower)
        .or(upper)
        .ok_or_else(|| {
            crate::data_error(
                "line.band_levels requires either an IntervalBands object or levels/lower/upper",
            )
        })?
        .py();
    let mut roots = roots.stage(py)?;
    let mut aliases = Vec::new();
    let interval_bands = if let Some(b) = bands.filter(|v| !v.is_none()) {
        if levels.is_some_and(|v| !v.is_none())
            || lower.is_some_and(|v| !v.is_none())
            || upper.is_some_and(|v| !v.is_none())
        {
            return Err(crate::data_error(
                "line.band_levels: pass either IntervalBands or (levels, lower, upper), not both",
            ));
        }
        let mut parsed = b
            .extract::<PyRef<'_, crate::values::data::access::PyIntervalBands>>()
            .map_err(|_| crate::data_error("line.band_levels: expected an IntervalBands instance"))?
            .native
            .clone();
        if let Some(u) = unit.filter(|v| !v.is_none()) {
            let parsed_unit = crate::values::units::extract_unit(u)?;
            parsed = parsed.unit(parsed_unit).map_err(crate::native_error)?;
        }
        parsed
    } else {
        let levels = levels
            .filter(|v| !v.is_none())
            .ok_or_else(|| crate::data_error("line.band_levels: levels is required"))?;
        let lower = lower
            .filter(|v| !v.is_none())
            .ok_or_else(|| crate::data_error("line.band_levels: lower is required"))?;
        let upper = upper
            .filter(|v| !v.is_none())
            .ok_or_else(|| crate::data_error("line.band_levels: upper is required"))?;
        let polars = matches!(config.origin, Origin::Polars(_));
        let lv = super::interval_levels(levels)?;
        let (lower, lo_wide) = interval_rows(lower)?;
        let (upper, hi_wide) = interval_rows(upper)?;
        let mut parsed = if lo_wide || hi_wide {
            let mut columns = |values: &Bound<'_, PyAny>,
                               role: &'static str|
             -> PyResult<Vec<NumericValues>> {
                values
                    .try_iter()?
                    .map(|item| {
                        let mut s =
                            binding::fresh_series(&mut roots, &item?, polars, &mut aliases, role)?;
                        s.copies_for(role)?;
                        s.native_numeric(role)
                    })
                    .collect()
            };
            core::data::IntervalBands::from_level_columns(
                lv,
                &columns(&lower, "lower")?,
                &columns(&upper, "upper")?,
            )
        } else {
            core::data::IntervalBands::new(
                lv,
                super::interval_matrix(&lower, "lower")?,
                super::interval_matrix(&upper, "upper")?,
            )
        }
        .map_err(crate::native_error)?;
        if let Some(u) = unit.filter(|v| !v.is_none()) {
            let parsed_unit = crate::values::units::extract_unit(u)?;
            parsed = parsed.unit(parsed_unit).map_err(crate::native_error)?;
        }
        parsed
    };
    let config = match &config.origin {
        Origin::Core => Config {
            native: config
                .native
                .clone()
                .band_levels(interval_bands)
                .map_err(crate::native_error)?,
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => families::from_nd(
            nd::Line::from_parts(config.native.clone(), metadata.clone())
                .band_levels(interval_bands)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => families::from_pl(
            pl::Line::from_parts(config.native.clone(), metadata.clone())
                .band_levels(interval_bands)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}
