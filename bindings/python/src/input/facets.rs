//! Complete facet replacements and cache-preserving scales-only edits.

use lichtung_plot::{
    kind,
    layout::{FacetKey, FacetScales, FacetSpec},
    Plot,
};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::prelude::*;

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

pub(crate) fn facet_order<K: kind::Facet>(
    plot: Plot<K>,
    rows: Option<&[FacetKey]>,
    columns: Option<&[FacetKey]>,
) -> lichtung_plot::Result<Plot<K>> {
    let facet = plot.get_facet().cloned().ok_or_else(|| {
        lichtung_plot::Error::Data("select a facet layout before setting its order".into())
    })?;
    let facet = match rows {
        Some(keys) => facet.row_order(keys.iter().cloned())?,
        None => facet,
    };
    let facet = match columns {
        Some(keys) => facet.column_order(keys.iter().cloned())?,
        None => facet,
    };
    Ok(plot.facet(facet))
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
