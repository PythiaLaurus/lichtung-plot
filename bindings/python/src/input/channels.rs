//! Capability-gated input edits. No function borrows a Python owner.

use lichtung_plot::{self as core, kind, Plot};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use ndarray::Array2;
use polars_core::prelude::{Column, DataType};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict};

use super::array::{self, Role, Scratch};
use super::binding::{self, Data, Direct};
use super::columns::Scalar;
use super::families::{self, from_nd, from_pl};
use super::{Config, InputRoots, Origin, Prepared};

#[derive(Clone, Copy)]
pub(super) enum CategoryScope {
    Rows,
    Cells,
}

#[expect(
    clippy::too_many_arguments,
    reason = "one captured category is forwarded through the three existing owners"
)]
pub(super) fn one_category<K: kind::Marker>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    scope: CategoryScope,
    native: impl FnOnce(Plot<K>, core::CategoryValues) -> PyResult<Plot<K>>,
    ndarray: impl FnOnce(
        nd::PlotAdapter<'static, K>,
        core::CategoryValues,
    ) -> Result<nd::PlotAdapter<'static, K>, nd::AdapterError>,
    polars: impl FnOnce(
        pl::PlotAdapter<'static, K>,
        core::CategoryValues,
    ) -> Result<pl::PlotAdapter<'static, K>, pl::AdapterError>,
) -> PyResult<Prepared<K>> {
    let mut roots = roots.stage(value.py())?;
    let copies = if matches!(scope, CategoryScope::Cells) {
        1
    } else {
        config.row_copies()
    };
    let mut aliases = Vec::new();
    let scalar = Scalar::fresh(&mut roots, value, Role::Category, role, &mut aliases)?;
    let values = scalar.adopt_rows(
        scalar.category_on_route(role, copies, matches!(&config.origin, Origin::Polars(_)))?,
        matches!(scope, CategoryScope::Rows) && config.has_cell_domain(),
    );
    let config = apply_category(config.clone(), values, native, ndarray, polars)?;
    Ok(families::finish(config, roots, aliases))
}

fn apply_category<K: kind::Marker>(
    config: Config<K>,
    values: core::CategoryValues,
    native: impl FnOnce(Plot<K>, core::CategoryValues) -> PyResult<Plot<K>>,
    ndarray: impl FnOnce(
        nd::PlotAdapter<'static, K>,
        core::CategoryValues,
    ) -> Result<nd::PlotAdapter<'static, K>, nd::AdapterError>,
    polars: impl FnOnce(
        pl::PlotAdapter<'static, K>,
        core::CategoryValues,
    ) -> Result<pl::PlotAdapter<'static, K>, pl::AdapterError>,
) -> PyResult<Config<K>> {
    Ok(match config.origin {
        Origin::Core => Config {
            native: native(config.native, values)?,
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            ndarray(nd::PlotAdapter::from_parts(config.native, metadata), values)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            polars(pl::PlotAdapter::from_parts(config.native, metadata), values)
                .map_err(super::pl_error)?,
        ),
    })
}

macro_rules! category_channel {
    ($function:ident, $method:ident, $capability:ident, $native:ident, $scope:ident) => {
        pub(crate) fn $function<K: kind::$capability>(
            config: &Config<K>,
            roots: &InputRoots,
            value: &Bound<'_, PyAny>,
        ) -> PyResult<Prepared<K>> {
            one_category(
                config,
                roots,
                value,
                stringify!($native),
                CategoryScope::$scope,
                |plot, values| Ok(plot.$native(values)),
                |adapter, input| adapter.$method(input),
                |adapter, input| adapter.$method(input),
            )
        }
    };
}
category_channel!(hue, hue, Hue, hue, Rows);
category_channel!(group, group, Group, group, Rows);
category_channel!(series, series, Series, series, Rows);
category_channel!(hue_cells, hue_cells, Hue, hue, Cells);
category_channel!(group_cells, group_cells, Group, group, Cells);
category_channel!(series_cells, series_cells, Series, series, Cells);

// Constructor channels are part of the same pinned source capture as the
// required variables. Do not reopen or recapture that table during attachment.
macro_rules! initial_category {
    ($function:ident, $capability:ident, $method:ident) => {
        pub(super) fn $function<K: kind::$capability>(
            config: Config<K>,
            source: Option<&binding::Source<'_>>,
            roots: &mut InputRoots,
            aliases: &mut Vec<(String, String)>,
            value: Option<&Bound<'_, PyAny>>,
        ) -> PyResult<Config<K>> {
            let Some(value) = value.filter(|value| !value.is_none()) else {
                return Ok(config);
            };
            let role = stringify!($method);
            let scalar = Scalar::prepare(source, value, Role::Category, role, roots, aliases)?;
            let values = scalar.adopt_rows(
                scalar.category_on_route(
                    role,
                    config.row_copies(),
                    matches!(&config.origin, Origin::Polars(_)),
                )?,
                config.has_cell_domain(),
            );
            apply_category(
                config,
                values,
                |plot, values| Ok(plot.$method(values)),
                |adapter, values| adapter.$method(values),
                |adapter, values| adapter.$method(values),
            )
        }
    };
}
initial_category!(initial_hue, Hue, hue);
initial_category!(initial_group, Group, group);
initial_category!(initial_series, Series, series);

pub(super) fn no_input<K: kind::Marker>(
    config: &Config<K>,
    roots: &InputRoots,
    py: Python<'_>,
    ndarray: impl FnOnce(
        nd::PlotAdapter<'static, K>,
    ) -> Result<nd::PlotAdapter<'static, K>, nd::AdapterError>,
    polars: impl FnOnce(
        pl::PlotAdapter<'static, K>,
    ) -> Result<pl::PlotAdapter<'static, K>, pl::AdapterError>,
    core_error: &str,
) -> PyResult<Prepared<K>> {
    let roots = roots.stage(py)?;
    let config = match &config.origin {
        Origin::Core => return Err(crate::data_error(core_error.to_owned())),
        Origin::Nd(metadata) => from_nd(
            ndarray(nd::PlotAdapter::from_parts(
                config.native.clone(),
                metadata.clone(),
            ))
            .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            polars(pl::PlotAdapter::from_parts(
                config.native.clone(),
                metadata.clone(),
            ))
            .map_err(super::pl_error)?,
        ),
    };
    Ok(Prepared { config, roots })
}

macro_rules! generated_channel {
    ($function:ident, $capability:ident) => {
        pub(crate) fn $function<K: kind::$capability>(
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
generated_channel!(hue_columns, Hue);
generated_channel!(group_columns, Group);
generated_channel!(series_columns, Series);

pub(crate) fn column_labels<K: kind::Marker>(
    config: &Config<K>,
    roots: &InputRoots,
    labels: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    let py = labels.py();
    let labels = strings(labels, "column labels")?;
    no_input(
        config,
        roots,
        py,
        |adapter| adapter.column_labels(labels.clone()),
        |adapter| adapter.column_labels(labels.clone()),
        "no generated column dimension",
    )
}

pub(super) fn strings(value: &Bound<'_, PyAny>, role: &str) -> PyResult<Vec<String>> {
    super::entries(value, role)?
        .iter()
        .map(pyo3::types::PyAnyMethods::extract::<String>)
        .collect()
}

pub(crate) fn x_labels(
    config: &Config<kind::Heatmap>,
    roots: &InputRoots,
    labels: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let py = labels.py();
    let labels = strings(labels, "x labels")?;
    no_input(
        config,
        roots,
        py,
        |adapter| adapter.x_labels(labels.clone()),
        |adapter| adapter.x_labels(labels.clone()),
        "axis metadata requires a rectangular heatmap",
    )
}

pub(crate) fn y_labels(
    config: &Config<kind::Heatmap>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let values = Scalar::fresh(
        &mut staged,
        value,
        Role::Category,
        "row labels",
        &mut aliases,
    )?
    .category_on_route("row labels", 1, matches!(&config.origin, Origin::Polars(_)))?;
    let original = values.key_values();
    let labels = (0..values.len())
        .map(|slot| {
            let missing = || crate::data_error(format!("row labels: missing label at slot {slot}"));
            match &original {
                core::data::KeyValues::Strings(keys) => keys
                    .get(slot)
                    .flatten()
                    .map(str::to_owned)
                    .ok_or_else(missing),
                core::data::KeyValues::Raw(keys) => {
                    let key = keys.get(slot).flatten().ok_or_else(missing)?;
                    let token = values.get(slot).flatten().expect("aligned original key");
                    if let Some(captured) =
                        staged.field_keys.get(token).filter(|field| &field.0 == key)
                    {
                        Ok(captured.1.clone())
                    } else {
                        crate::values::data::key_display(value.py(), keys, slot, key)
                    }
                }
                _ => Err(PyTypeError::new_err("unsupported row label type")),
            }
        })
        .collect::<PyResult<Vec<_>>>()?;
    if super::native_sequence(value) {
        no_input(
            config,
            roots,
            value.py(),
            |adapter| adapter.y_labels(labels.clone()),
            |adapter| adapter.y_labels(labels.clone()),
            "axis metadata requires a rectangular heatmap",
        )
    } else {
        let roots = staged;
        let config = match &config.origin {
            Origin::Core => {
                return Err(crate::data_error(
                    "axis metadata requires a rectangular heatmap".to_owned(),
                ))
            }
            Origin::Nd(metadata) => from_nd(
                nd::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                    .bound_row_labels(values, labels)
                    .map_err(super::nd_error)?,
            ),
            Origin::Polars(metadata) => from_pl(
                pl::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                    .bound_row_labels(values, labels)
                    .map_err(super::pl_error)?,
            ),
        };
        Ok(Prepared { config, roots })
    }
}

/// Strict Boolean preparation without extending the frozen importer's Role enum.
/// Native lists get the one explicit Boolean role; typed arrays retain their dtype.
pub(super) struct Booleans {
    values: Scratch,
    rank: usize,
    name: String,
    origin: core::data::DataSourceInfo,
}

impl Booleans {
    #[allow(
        clippy::too_many_lines,
        reason = "Boolean scalar/grid admission preserves each four-route shape"
    )]
    pub(super) fn prepare(
        roots: &mut InputRoots,
        value: &Bound<'_, PyAny>,
        scalar: bool,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if let Some((source, selected)) = binding::fresh(roots, value)? {
            if scalar && selected.collection {
                return Err(PyTypeError::new_err(
                    "estimate status requires one Boolean variable",
                ));
            }
            let mut columns = Vec::new();
            for index in &selected.indices {
                columns.push(if matches!(&source, binding::Source::Polars { .. }) {
                    Self::polars_column(&source.polars_column(*index, Role::Numeric)?)?
                } else {
                    source.numpy_column(*index, Role::Numeric)?
                });
            }
            let (names, origin) = source.capture_selection(&selected, roots, aliases)?;
            let name = if selected.collection {
                "Boolean input".to_owned()
            } else {
                names[0].clone()
            };
            return Self::columns(
                columns,
                if selected.collection { 2 } else { 1 },
                name,
                origin,
            );
        }
        if super::native_sequence(value) {
            let entries = super::entries(value, "Boolean input")?;
            let matrix = entries.first().is_some_and(super::native_sequence);
            if scalar && matrix {
                return Err(PyTypeError::new_err(
                    "estimate status requires one Boolean variable",
                ));
            }
            let rows = entries.len();
            let width = if matrix {
                super::entries(&entries[0], "Boolean row")?.len()
            } else {
                1
            };
            let mut values = Vec::new();
            for entry in entries {
                let cells = if matrix {
                    super::entries(&entry, "Boolean row")?
                } else {
                    vec![entry]
                };
                if cells.len() != width {
                    return Err(crate::data_error(
                        "Boolean matrix rows must have equal widths",
                    ));
                }
                for cell in cells {
                    values.push(if cell.is_none() {
                        None
                    } else if cell.is_instance_of::<PyBool>() {
                        Some(cell.extract::<bool>()?)
                    } else {
                        return Err(PyTypeError::new_err("Boolean inputs require bool or None"));
                    });
                }
            }
            let values = Array2::from_shape_vec((rows, width), values)
                .map_err(|error| crate::data_error(error.to_string()))?;
            let shape = if matrix {
                vec![rows, width]
            } else {
                vec![rows]
            };
            return Ok(Self {
                values: Scratch::Bool(values),
                rank: if matrix { 2 } else { 1 },
                name: "Boolean input".to_owned(),
                origin: core::data::DataSourceInfo::direct(shape),
            });
        }
        // A direct pandas rectangle must not run the numeric rectangle coercion.
        if super::instance(value, "pandas", "DataFrame")? {
            if scalar {
                return Err(PyTypeError::new_err(
                    "estimate status requires one Boolean variable",
                ));
            }
            let source = binding::Source::new(value)?;
            let binding::Source::Pandas(table) = &source else {
                unreachable!()
            };
            let mut columns = Vec::new();
            for (index, key) in table.keys.iter().enumerate() {
                if table.require(key)? != index {
                    return Err(crate::data_error("pandas Boolean column identity changed"));
                }
                columns.push(source.numpy_column(index, Role::Numeric)?);
            }
            let keys = table
                .keys
                .iter()
                .map(crate::values::data::capture_key)
                .collect::<PyResult<Vec<_>>>()?;
            source.verify()?;
            let (rows, width) = table.shape;
            let origin = core::data::DataSourceInfo::direct_fields(vec![rows, width], Some(keys));
            return Self::columns(columns, 2, "Boolean input".to_owned(), origin);
        }
        let mut direct = Direct::new(value, Role::Numeric, "Boolean input", roots, aliases)?;
        if scalar && direct.rank != 1 {
            return Err(PyTypeError::new_err(
                "estimate status requires one Boolean variable",
            ));
        }
        direct.bind_name(value.py(), roots, aliases)?;
        let origin = direct.origin(roots)?;
        let columns = match direct.data {
            Data::Nd(values) => vec![values],
            Data::NdColumns(values) => values,
            Data::Polars(columns) => columns
                .iter()
                .map(Self::polars_column)
                .collect::<PyResult<Vec<_>>>()?,
        };
        Self::columns(
            columns,
            direct.rank,
            direct
                .names
                .first()
                .cloned()
                .unwrap_or_else(|| "Boolean input".to_owned()),
            origin,
        )
    }

    fn polars_column(column: &Column) -> PyResult<Scratch> {
        if column.dtype() == &DataType::Null {
            // The native Boolean role explicitly admits Null. This is not axis
            // inference or a numeric-to-Boolean coercion.
            Ok(Scratch::Bool(Array2::from_elem((column.len(), 1), None)))
        } else {
            array::from_polars(column, Role::Numeric)
        }
    }

    fn columns(
        columns: Vec<Scratch>,
        rank: usize,
        name: String,
        origin: core::data::DataSourceInfo,
    ) -> PyResult<Self> {
        let rows = columns.first().map_or(0, |column| column.shape().0);
        let mut boolean = Vec::new();
        for column in columns {
            let Scratch::Bool(values) = column else {
                return Err(PyTypeError::new_err(
                    "Boolean input requires a Boolean logical dtype",
                ));
            };
            if values.nrows() != rows {
                return Err(crate::data_error(
                    "Boolean columns have different row counts",
                ));
            }
            boolean.push(values);
        }
        let width = boolean.iter().map(Array2::ncols).sum();
        let mut cells = Vec::new();
        for row in 0..rows {
            for column in &boolean {
                cells.extend(column.row(row).iter().copied());
            }
        }
        let values = Array2::from_shape_vec((rows, width), cells)
            .map_err(|error| crate::data_error(error.to_string()))?;
        Ok(Self {
            values: Scratch::Bool(values),
            rank,
            name,
            origin,
        })
    }

    fn native(&self) -> PyResult<core::BooleanValues> {
        let mut values = core::BooleanValues::nullable(&self.name, self.bools().iter().copied())
            .with_source(self.origin.clone())
            .map_err(crate::native_error)?;
        if self.rank == 1 {
            if let Some((key, name)) = self.origin.field(0) {
                values = values.with_field_key(key, name);
            }
        }
        Ok(values)
    }

    fn bools(&self) -> &Array2<Option<bool>> {
        let Scratch::Bool(values) = &self.values else {
            unreachable!("Boolean preparation is typed")
        };
        values
    }
}

pub(crate) fn highlight_cells(
    config: &Config<kind::Heatmap>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let mut roots = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let values =
        if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyBooleanValues>>() {
            values.native.clone()
        } else {
            let values = Booleans::prepare(&mut roots, value, false, &mut aliases)?;
            if values.rank == 2 {
                let expected = match &config.origin {
                    Origin::Core => None,
                    Origin::Nd(metadata) => metadata.cell_shape(),
                    Origin::Polars(metadata) => metadata.cell_shape(),
                };
                if expected != Some(values.bools().dim()) {
                    return Err(crate::data_error(format!(
                        "heatmap highlights require cell shape {expected:?}, got {:?}",
                        values.bools().dim(),
                    )));
                }
            }
            values.native()?
        };
    let config = match &config.origin {
        Origin::Core => config
            .clone()
            .map_native(|native| native.highlight_cells(values)),
        Origin::Nd(metadata) => from_nd(
            nd::Heatmap::from_parts(config.native.clone(), metadata.clone())
                .highlight_cells(values)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::Heatmap::from_parts(config.native.clone(), metadata.clone())
                .highlight_cells(values)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}

fn status(value: &Bound<'_, PyAny>) -> PyResult<core::data::EstimateStatus> {
    match value.extract::<String>()?.as_str() {
        "estimated" => Ok(core::data::EstimateStatus::Estimated),
        "not_estimable" => Ok(core::data::EstimateStatus::NotEstimable),
        _ => Err(PyTypeError::new_err(
            "status must be estimated or not_estimable",
        )),
    }
}

pub(crate) fn estimate_status<K: kind::EstimateStatus>(
    config: &Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    let roots = roots.stage(values.py())?;
    let values = super::entries(values, "estimate statuses")?
        .iter()
        .map(status)
        .collect::<PyResult<Vec<_>>>()?;
    Ok(Prepared {
        config: config
            .clone()
            .map_native(|native| native.estimate_status(values)),
        roots,
    })
}

pub(crate) fn estimate_status_boolean<K: kind::EstimateStatus>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    let mut roots = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let values =
        if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyBooleanValues>>() {
            values.native.clone()
        } else {
            Booleans::prepare(&mut roots, value, true, &mut aliases)?.native()?
        };
    let config = match &config.origin {
        Origin::Core => Config {
            native: config
                .native
                .clone()
                .estimate_status_boolean(values)
                .map_err(crate::native_error)?,
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .estimate_status_boolean(values)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .estimate_status_boolean(values)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}

pub(crate) fn estimate_status_categorical<K: kind::EstimateStatus>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
    mapping: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    let entries = if let Ok(mapping) = mapping.cast::<PyDict>() {
        mapping.iter().collect::<Vec<_>>()
    } else {
        let entries = if super::native_sequence(mapping) {
            super::entries(mapping, "status mapping")?
        } else {
            let abc = PyModule::import(mapping.py(), "collections.abc")?;
            if !mapping.is_instance(&abc.getattr("Mapping")?)? {
                return Err(PyTypeError::new_err(
                    "status mapping requires a Mapping or ordered pairs",
                ));
            }
            mapping
                .call_method0("items")?
                .try_iter()?
                .collect::<PyResult<Vec<_>>>()?
        };
        entries
            .iter()
            .map(|entry| {
                let pair = super::entries(entry, "status mapping pair")?;
                if pair.len() != 2 {
                    return Err(PyTypeError::new_err(
                        "status mapping entries need two values",
                    ));
                }
                Ok((pair[0].clone(), pair[1].clone()))
            })
            .collect::<PyResult<Vec<_>>>()?
    };
    let mapping = entries
        .iter()
        .map(|(key, value)| Ok((key.extract::<String>()?, status(value)?)))
        .collect::<PyResult<Vec<_>>>()?;
    one_category(
        config,
        roots,
        value,
        "estimate status",
        CategoryScope::Cells,
        |plot, values| {
            plot.estimate_status_categorical(values, mapping.clone())
                .map_err(crate::native_error)
        },
        |adapter, input| adapter.estimate_status_categorical(input, mapping.clone()),
        |adapter, input| adapter.estimate_status_categorical(input, mapping.clone()),
    )
}
