//! Complete facet replacements and cache-preserving scales-only edits.

use lichtung_plot::{
    kind,
    layout::{FacetAxes, FacetEmpty, FacetKey, FacetScales, FacetSpace, FacetSpec},
    Plot,
};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyByteArray, PyBytes, PyIterator, PyString},
    PyErr,
};

use super::array::Role;
use super::channels::{no_input, one_category, CategoryScope};
use super::columns::Scalar;
use super::families::{self, from_nd, from_pl};
use super::{Config, InputRoots, Origin, Prepared};

macro_rules! one_facet {
    ($function:ident, $native:ident, $scope:ident) => {
        pub(crate) fn $function<K: kind::Facet>(
            config: &Config<K>,
            roots: &InputRoots,
            value: &Bound<'_, PyAny>,
        ) -> PyResult<Prepared<K>> {
            one_category(
                config,
                roots,
                value,
                stringify!($function),
                CategoryScope::$scope,
                |plot, values| Ok(plot.facet(FacetSpec::$native(values))),
                |adapter, input| adapter.$function(input),
                |adapter, input| adapter.$function(input),
            )
        }
    };
}
one_facet!(facet_row, row, Rows);
one_facet!(facet_column, column, Rows);
one_facet!(facet_row_cells, row, Cells);
one_facet!(facet_column_cells, column, Cells);

macro_rules! wrapped_facet {
    ($function:ident, $scope:ident) => {
        pub(crate) fn $function<K: kind::Facet>(
            config: &Config<K>,
            roots: &InputRoots,
            value: &Bound<'_, PyAny>,
            columns: usize,
        ) -> PyResult<Prepared<K>> {
            one_category(
                config,
                roots,
                value,
                "facet wrap",
                CategoryScope::$scope,
                |plot, values| {
                    Ok(plot.facet(FacetSpec::wrap(values, columns).map_err(crate::native_error)?))
                },
                |adapter, input| adapter.$function(input, columns),
                |adapter, input| adapter.$function(input, columns),
            )
        }
    };
}
wrapped_facet!(facet_wrap, Rows);
wrapped_facet!(facet_wrap_cells, Cells);

#[derive(Clone, Copy)]
enum GridScope {
    Rows,
    RowCells,
    ColumnCells,
    Cells,
}

macro_rules! grid_entry {
    ($function:ident, $scope:ident) => {
        pub(crate) fn $function<K: kind::Facet>(
            config: &Config<K>,
            roots: &InputRoots,
            row: &Bound<'_, PyAny>,
            column: &Bound<'_, PyAny>,
        ) -> PyResult<Prepared<K>> {
            grid(config, roots, row, column, GridScope::$scope)
        }
    };
}
grid_entry!(facet_grid, Rows);
grid_entry!(facet_grid_row_cells, RowCells);
grid_entry!(facet_grid_column_cells, ColumnCells);
grid_entry!(facet_grid_cells, Cells);

fn grid<K: kind::Facet>(
    config: &Config<K>,
    roots: &InputRoots,
    row: &Bound<'_, PyAny>,
    column: &Bound<'_, PyAny>,
    scope: GridScope,
) -> PyResult<Prepared<K>> {
    families::required(&[("facet row", row), ("facet column", column)])?;
    let mut roots = roots.stage(row.py())?;
    let mut aliases = Vec::new();
    let row = Scalar::fresh(&mut roots, row, Role::Category, "facet row", &mut aliases)?;
    let column = Scalar::fresh(
        &mut roots,
        column,
        Role::Category,
        "facet column",
        &mut aliases,
    )?;
    let copies = config.row_copies();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let row_copies = if matches!(scope, GridScope::Rows | GridScope::ColumnCells) {
        copies
    } else {
        1
    };
    let column_copies = if matches!(scope, GridScope::Rows | GridScope::RowCells) {
        copies
    } else {
        1
    };
    let row = row.adopt_rows(
        row.category_on_route("facet row", row_copies, polars)?,
        config.has_cell_domain() && matches!(scope, GridScope::Rows | GridScope::ColumnCells),
    );
    let column = column.adopt_rows(
        column.category_on_route("facet column", column_copies, polars)?,
        config.has_cell_domain() && matches!(scope, GridScope::Rows | GridScope::RowCells),
    );
    let config = match &config.origin {
        Origin::Core => {
            let facet = FacetSpec::grid(row, column).map_err(crate::native_error)?;
            config.clone().map_native(|native| native.facet(facet))
        }
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .facet_grid(row, column)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .facet_grid(row, column)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}

macro_rules! generated_facet {
    ($function:ident) => {
        pub(crate) fn $function<K: kind::Facet>(
            config: &Config<K>,
            roots: &InputRoots,
            py: Python<'_>,
        ) -> PyResult<Prepared<K>> {
            no_input(
                config,
                roots,
                py,
                |adapter| adapter.$function(),
                |adapter| adapter.$function(),
                "this plot has no generated wide-column dimension",
            )
        }
    };
}
generated_facet!(facet_columns_row);
generated_facet!(facet_columns_column);

pub(crate) fn facet_columns_wrap<K: kind::Facet>(
    config: &Config<K>,
    roots: &InputRoots,
    columns: usize,
    py: Python<'_>,
) -> PyResult<Prepared<K>> {
    no_input(
        config,
        roots,
        py,
        |adapter| adapter.facet_columns_wrap(columns),
        |adapter| adapter.facet_columns_wrap(columns),
        "this plot has no generated wide-column dimension",
    )
}

macro_rules! generated_grid {
    ($function:ident, $scope:ident) => {
        pub(crate) fn $function<K: kind::Facet>(
            config: &Config<K>,
            roots: &InputRoots,
            other: &Bound<'_, PyAny>,
        ) -> PyResult<Prepared<K>> {
            if config.is_core() {
                return Err(crate::data_error(
                    "this plot has no generated wide-column dimension",
                ));
            }
            one_category(
                config,
                roots,
                other,
                "facet",
                CategoryScope::$scope,
                |_, _| {
                    Err(crate::data_error(
                        "this plot has no generated wide-column dimension",
                    ))
                },
                |adapter, input| adapter.$function(input),
                |adapter, input| adapter.$function(input),
            )
        }
    };
}
generated_grid!(facet_grid_columns_row, Rows);
generated_grid!(facet_grid_columns_column, Rows);
generated_grid!(facet_grid_columns_row_cells, Cells);
generated_grid!(facet_grid_columns_column_cells, Cells);

/// Lazily parse one Python order iterable. The first Python error is retained
/// for the caller to return ahead of any partial native resolution.
pub(crate) fn facet_order_keys<'py, 'a>(
    value: &'a Bound<'py, PyAny>,
    failure: &'a mut Option<PyErr>,
) -> impl Iterator<Item = FacetKey> + 'a {
    let mut source = Some(value);
    let mut iterator: Option<Bound<'py, PyIterator>> = None;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        if iterator.is_none() {
            let Some(value) = source.take() else {
                done = true;
                return None;
            };
            if value.is_instance_of::<PyString>()
                || value.is_instance_of::<PyBytes>()
                || value.is_instance_of::<PyByteArray>()
            {
                *failure = Some(PyTypeError::new_err(
                    "facet_order requires an ordered iterable of facet keys, not str or bytes",
                ));
                done = true;
                return None;
            }
            match value.try_iter() {
                Ok(next) => iterator = Some(next),
                Err(error) => {
                    *failure = Some(error);
                    done = true;
                    return None;
                }
            }
        }
        match iterator
            .as_mut()
            .expect("facet order iterator initialized")
            .next()
        {
            Some(Ok(item)) => match crate::values::data::access::parse_facet_key(&item) {
                Ok(key) => Some(key),
                Err(error) => {
                    *failure = Some(error);
                    done = true;
                    None
                }
            },
            Some(Err(error)) => {
                *failure = Some(error);
                done = true;
                None
            }
            None => {
                done = true;
                None
            }
        }
    })
}

pub(crate) fn facet_order<K: kind::Facet>(
    plot: Plot<K>,
    rows: Option<&Bound<'_, PyAny>>,
    columns: Option<&Bound<'_, PyAny>>,
    failure: &mut Option<PyErr>,
) -> lichtung_plot::Result<Plot<K>> {
    if rows.is_none() && columns.is_none() {
        return Ok(plot);
    }
    let mut facet = plot.get_facet().cloned().ok_or_else(|| {
        lichtung_plot::Error::Data("select a facet layout before setting its order".into())
    })?;
    if let Some(rows) = rows {
        let updated = {
            let keys = facet_order_keys(rows, failure);
            facet.row_order(keys)
        };
        if failure.is_some() {
            return Ok(plot);
        }
        facet = updated?;
    }
    if let Some(columns) = columns {
        let updated = {
            let keys = facet_order_keys(columns, failure);
            facet.column_order(keys)
        };
        if failure.is_some() {
            return Ok(plot);
        }
        facet = updated?;
    }
    Ok(plot.facet(facet))
}

pub(crate) fn facet_axes<K: kind::Facet>(
    plot: Plot<K>,
    axes: FacetAxes,
) -> lichtung_plot::Result<Plot<K>> {
    let facet = plot.get_facet().cloned().ok_or_else(|| {
        lichtung_plot::Error::Data("select a facet layout before setting its axes".into())
    })?;
    Ok(plot.facet(facet.axes(axes)))
}

pub(crate) fn facet_axes_mode(mode: &str, labels: Option<&str>) -> PyResult<FacetAxes> {
    let labels = match mode {
        "all" | "outer" => labels.unwrap_or(mode),
        other => {
            return Err(PyValueError::new_err(format!(
                "facet_axes mode must be 'all' or 'outer'; got {other:?}"
            )));
        }
    };
    match (mode, labels) {
        ("all", "all") => Ok(FacetAxes::All),
        ("all", "outer") => Ok(FacetAxes::OuterLabels),
        ("outer", "outer") => Ok(FacetAxes::Outer),
        ("outer", "all") => Err(PyValueError::new_err(
            "facet_axes(mode='outer') cannot use labels='all'",
        )),
        _ => Err(PyValueError::new_err(format!(
            "facet_axes labels must be 'all', 'outer', or None; got {labels:?}"
        ))),
    }
}

pub(crate) fn facet_space<K: kind::Facet>(
    plot: Plot<K>,
    space: FacetSpace,
) -> lichtung_plot::Result<Plot<K>> {
    let facet = plot.get_facet().cloned().ok_or_else(|| {
        lichtung_plot::Error::Data("select a facet layout before setting its space".into())
    })?;
    Ok(plot.facet(facet.space(space)))
}

pub(crate) fn facet_space_mode(space: &str) -> PyResult<FacetSpace> {
    match space {
        "equal" => Ok(FacetSpace::Equal),
        "by_x_span" => Ok(FacetSpace::ByXSpan),
        "by_y_span" => Ok(FacetSpace::ByYSpan),
        "by_both" => Ok(FacetSpace::ByBoth),
        other => Err(PyValueError::new_err(format!(
            "facet_space must be 'equal', 'by_x_span', 'by_y_span', or 'by_both'; got {other:?}"
        ))),
    }
}

pub(crate) const fn facet_space_name(space: FacetSpace) -> &'static str {
    match space {
        FacetSpace::Equal => "equal",
        FacetSpace::ByXSpan => "by_x_span",
        FacetSpace::ByYSpan => "by_y_span",
        FacetSpace::ByBoth => "by_both",
    }
}

pub(crate) fn facet_empty_mode(mode: &str) -> PyResult<FacetEmpty> {
    match mode {
        "drop" => Ok(FacetEmpty::Drop),
        "keep" => Ok(FacetEmpty::Keep),
        _ => Err(PyValueError::new_err(
            "facet_empty expects 'drop' or 'keep'",
        )),
    }
}

pub(crate) const fn facet_empty_name(empty: FacetEmpty) -> &'static str {
    match empty {
        FacetEmpty::Drop => "drop",
        FacetEmpty::Keep => "keep",
    }
}

/// Accept only an exact Python bool for position-training selection.
pub(crate) fn facet_shrink_bool(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("facet_shrink expects a bool"));
    }
    Ok(value.cast::<PyBool>()?.is_true())
}

pub(crate) fn facet_scales<K: kind::Facet>(
    config: &Config<K>,
    roots: &InputRoots,
    scales: FacetScales,
    py: Python<'_>,
) -> PyResult<Prepared<K>> {
    let roots = roots.stage(py)?;
    let config = match &config.origin {
        Origin::Core => {
            let facet = config
                .native
                .get_facet()
                .ok_or_else(|| {
                    crate::data_error("select a facet layout before setting its scales")
                })?
                .clone()
                .scales(scales);
            config.clone().map_native(|native| native.facet(facet))
        }
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .facet_scales(scales)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .facet_scales(scales)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(Prepared { config, roots })
}
