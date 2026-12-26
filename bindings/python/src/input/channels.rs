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

/// Keep the capture role and its adapter conversion paired for constructors
/// and for later row and cell edits.
#[derive(Clone, Copy)]
enum CategoryKind {
    Text,
    Discrete,
}

impl CategoryKind {
    fn role(self) -> Role {
        match self {
            Self::Text => Role::Category,
            Self::Discrete => Role::DiscreteKey,
        }
    }

    fn values(
        self,
        scalar: &Scalar,
        name: &'static str,
        copies: usize,
        polars: bool,
    ) -> PyResult<core::CategoryValues> {
        match self {
            Self::Text => scalar.category_on_route(name, copies, polars),
            Self::Discrete => scalar.discrete_key_on_route(name, copies, polars),
        }
    }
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
    one_category_named(
        config,
        roots,
        value,
        role,
        role,
        scope,
        CategoryKind::Text,
        native,
        ndarray,
        polars,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "retains the consumed role and the separate fallback name for unnamed direct inputs"
)]
fn one_category_named<K: kind::Marker>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    fallback_name: &str,
    scope: CategoryScope,
    kind: CategoryKind,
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
    let scalar = Scalar::fresh(&mut roots, value, kind.role(), fallback_name, &mut aliases)?;
    let values = scalar.adopt_rows(
        kind.values(
            &scalar,
            role,
            copies,
            matches!(&config.origin, Origin::Polars(_)),
        )?,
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
    ($function:ident, $method:ident, $capability:ident, $native:ident, $scope:ident, $kind:ident) => {
        pub(crate) fn $function<K: kind::$capability>(
            config: &Config<K>,
            roots: &InputRoots,
            value: &Bound<'_, PyAny>,
        ) -> PyResult<Prepared<K>> {
            one_category_named(
                config,
                roots,
                value,
                stringify!($native),
                stringify!($native),
                CategoryScope::$scope,
                CategoryKind::$kind,
                |plot, values| Ok(plot.$native(values)),
                |adapter, input| adapter.$method(input),
                |adapter, input| adapter.$method(input),
            )
        }
    };
}
category_channel!(hue, hue, Hue, hue, Rows, Discrete);
category_channel!(group, group, Group, group, Rows, Discrete);
category_channel!(hue_cells, hue_cells, Hue, hue, Cells, Discrete);
category_channel!(group_cells, group_cells, Group, group, Cells, Discrete);
category_channel!(series_cells, series_cells, Series, series, Cells, Text);

pub(crate) fn series<K: kind::Series<SeriesMode = ()>>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    one_category_named(
        config,
        roots,
        value,
        "series",
        "series",
        CategoryScope::Rows,
        CategoryKind::Text,
        |plot, values| Ok(plot.series(values)),
        lichtung_plot_ndarray::PlotAdapter::<K>::series,
        lichtung_plot_polars::PlotAdapter::<K>::series,
    )
}

pub(crate) fn stage_funnel_series(
    config: &Config<kind::StageFunnel>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::StageFunnel>> {
    one_category_named(
        config,
        roots,
        value,
        "series",
        "series",
        CategoryScope::Rows,
        CategoryKind::Discrete,
        |plot, values| Ok(plot.series(values)),
        lichtung_plot_ndarray::PlotAdapter::<kind::StageFunnel>::series,
        lichtung_plot_polars::PlotAdapter::<kind::StageFunnel>::series,
    )
}

// Constructor channels are part of the same pinned source capture as the
// required variables. Do not reopen or recapture that table during attachment.
macro_rules! initial_category {
    ($function:ident, $capability:ident, $method:ident, $kind:ident) => {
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
            let kind = CategoryKind::$kind;
            let scalar = Scalar::prepare(source, value, kind.role(), role, roots, aliases)?;
            let values = scalar.adopt_rows(
                kind.values(
                    &scalar,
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
initial_category!(initial_hue, Hue, hue, Discrete);
initial_category!(initial_group, Group, group, Discrete);

pub(super) fn initial_series<K: kind::Series<SeriesMode = ()>>(
    config: Config<K>,
    source: Option<&binding::Source<'_>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Config<K>> {
    let Some(value) = value.filter(|value| !value.is_none()) else {
        return Ok(config);
    };
    let role = "series";
    let kind = CategoryKind::Text;
    let scalar = Scalar::prepare(source, value, kind.role(), role, roots, aliases)?;
    let values = scalar.adopt_rows(
        kind.values(
            &scalar,
            role,
            config.row_copies(),
            matches!(&config.origin, Origin::Polars(_)),
        )?,
        config.has_cell_domain(),
    );
    apply_category(
        config,
        values,
        |plot, values| Ok(plot.series(values)),
        lichtung_plot_ndarray::PlotAdapter::<K>::series,
        lichtung_plot_polars::PlotAdapter::<K>::series,
    )
}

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
pub(crate) struct Booleans {
    values: Scratch,
    rank: usize,
    name: String,
    origin: core::data::DataSourceInfo,
}

impl Booleans {
    pub(super) fn prepare(
        roots: &mut InputRoots,
        value: &Bound<'_, PyAny>,
        scalar: bool,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        Self::prepare_for(
            roots,
            value,
            scalar,
            "Boolean input",
            "estimate status",
            aliases,
        )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Boolean scalar/grid admission preserves each four-route shape"
    )]
    pub(super) fn prepare_for(
        roots: &mut InputRoots,
        value: &Bound<'_, PyAny>,
        scalar: bool,
        fallback: &str,
        role: &str,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if let Some((source, selected)) = binding::fresh(roots, value)? {
            if scalar && selected.collection {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires one Boolean variable"
                )));
            }
            return Self::selected(&source, &selected, fallback, roots, aliases);
        }
        if super::native_sequence(value) {
            let entries = super::entries(value, fallback)?;
            let matrix = entries.first().is_some_and(super::native_sequence);
            if scalar && matrix {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires one Boolean variable"
                )));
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
                name: fallback.to_owned(),
                origin: core::data::DataSourceInfo::direct(shape),
            });
        }
        // A direct pandas rectangle must not run the numeric rectangle coercion.
        if super::instance(value, "pandas", "DataFrame")? {
            if scalar {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires one Boolean variable"
                )));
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
            return Self::columns(columns, 2, fallback.to_owned(), origin);
        }
        let mut direct = Direct::new(value, Role::Numeric, fallback, roots, aliases)?;
        if scalar && direct.rank != 1 {
            return Err(PyTypeError::new_err(format!(
                "{role} requires one Boolean variable"
            )));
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
                .unwrap_or_else(|| fallback.to_owned()),
            origin,
        )
    }

    pub(super) fn selected(
        source: &binding::Source<'_>,
        selected: &binding::Selected,
        fallback: &str,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let mut columns = Vec::new();
        for index in &selected.indices {
            columns.push(if matches!(source, binding::Source::Polars { .. }) {
                Self::polars_column(&source.polars_column(*index, Role::Numeric)?)?
            } else {
                source.numpy_column(*index, Role::Numeric)?
            });
        }
        let (names, origin) = source.capture_selection(selected, roots, aliases)?;
        let name = if selected.collection {
            fallback.to_owned()
        } else {
            names[0].clone()
        };
        Self::columns(
            columns,
            if selected.collection { 2 } else { 1 },
            name,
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

    pub(super) fn unnamed_when_empty(mut self, fallback: &str) -> Self {
        if self
            .origin
            .field(0)
            .is_some_and(|(_, name)| name.is_empty())
        {
            let length = self.origin.selected_shape().first().copied().unwrap_or(0);
            fallback.clone_into(&mut self.name);
            self.origin = core::data::DataSourceInfo::direct(vec![length]);
        }
        self
    }

    pub(super) fn native(&self) -> PyResult<core::BooleanValues> {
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

    pub(super) fn grid_shape(&self) -> Option<(usize, usize)> {
        (self.rank == 2).then(|| self.bools().dim())
    }

    pub(crate) fn matrix(&self) -> &Array2<Option<bool>> {
        self.bools()
    }

    pub(crate) fn origin(&self) -> &core::data::DataSourceInfo {
        &self.origin
    }

    pub(crate) fn prepare_matrix(
        roots: &mut InputRoots,
        value: &Bound<'_, PyAny>,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let booleans = Self::prepare(roots, value, false, aliases)?;
        if booleans.rank != 2 {
            return Err(PyTypeError::new_err(
                "SetMembership indicators require a 2D boolean matrix",
            ));
        }
        Ok(booleans)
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

pub(super) fn status(value: &Bound<'_, PyAny>) -> PyResult<core::data::EstimateStatus> {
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

pub(super) fn status_mapping(
    mapping: &Bound<'_, PyAny>,
) -> PyResult<Vec<(String, core::data::EstimateStatus)>> {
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
    entries
        .iter()
        .map(|(key, value)| Ok((key.extract::<String>()?, status(value)?)))
        .collect()
}

pub(crate) fn estimate_status_categorical<K: kind::EstimateStatus>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
    mapping: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    let mapping = status_mapping(mapping)?;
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

pub(super) fn reject_dataframe(value: &Bound<'_, PyAny>, name: &str) -> PyResult<()> {
    if super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "DataFrame")?
    {
        return Err(PyTypeError::new_err(format!(
            "{name} requires one variable, not a DataFrame",
        )));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "resolves an ordered batch of numeric channel inputs against one pinned source snapshot"
)]
fn prepare_numeric_batch<'py>(
    py: Python<'py>,
    staged: &mut InputRoots,
    items: &[(&Bound<'py, PyAny>, &str)],
    role: &'static str,
    copies: usize,
    row_scoped: bool,
    polars: bool,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Vec<core::NumericValues>> {
    let mut source: Option<binding::Source<'py>> = None;
    let mut out = Vec::with_capacity(items.len());
    for &(item, label) in items {
        let context = if label.is_empty() { role } else { label };
        if item.is_none() {
            return Err(PyTypeError::new_err(format!("{context} cannot be None")));
        }
        reject_dataframe(item, context)?;
        let scalar = if binding::direct_container(item)? {
            Scalar::prepare(None, item, Role::Numeric, label, staged, aliases)?
        } else {
            if source.is_none() {
                if let Some(retained) = staged.source.as_ref() {
                    source = Some(binding::Source::new(retained.bind(py))?);
                }
            }
            Scalar::prepare(source.as_ref(), item, Role::Numeric, label, staged, aliases)?
        };
        let values = scalar.adopt_rows(scalar.numeric_on_route(role, copies, polars)?, row_scoped);
        out.push(values);
    }
    if let Some(src) = &source {
        src.verify()?;
    }
    Ok(out)
}

pub(crate) fn direct_numeric(
    value: &Bound<'_, PyAny>,
    name: &str,
    role: &'static str,
) -> PyResult<core::NumericValues> {
    bound_numeric(None, value, name, role)
}

pub(crate) fn bound_numeric(
    data: Option<&Bound<'_, PyAny>>,
    value: &Bound<'_, PyAny>,
    name: &str,
    role: &'static str,
) -> PyResult<core::NumericValues> {
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{name} cannot be None")));
    }
    reject_dataframe(value, name)?;
    let source = data.map(binding::Source::new).transpose()?;
    let mut roots = InputRoots::default();
    let mut aliases = Vec::new();
    let scalar = Scalar::prepare(
        source.as_ref(),
        value,
        Role::Numeric,
        name,
        &mut roots,
        &mut aliases,
    )?;
    let out = scalar.numeric(role)?;
    if let Some(src) = &source {
        src.verify()?;
    }
    Ok(out)
}

pub(crate) fn point_size<K: kind::ObservationPoints>(
    config: &Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
    scale: core::scales::SizeScale,
    name: &str,
) -> PyResult<Prepared<K>> {
    let py = values.py();
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let nv = prepare_numeric_batch(
        py,
        &mut staged,
        &[(values, name)],
        "point size",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?
    .pop()
    .expect("single numeric input");
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config.native.clone().point_size(nv, scale),
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_size(nv, scale)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_size(nv, scale)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, staged, aliases))
}

pub(crate) fn point_radius<K: kind::ObservationPoints>(
    py: Python<'_>,
    config: &Config<K>,
    roots: &InputRoots,
    radius: f64,
) -> PyResult<Prepared<K>> {
    let staged = roots.stage(py)?;
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config
                .native
                .clone()
                .point_radius(radius)
                .map_err(crate::native_error)?,
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_radius(radius)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_radius(radius)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, staged, Vec::new()))
}

pub(crate) fn line_color<K: kind::PathStroke>(
    config: &Config<K>,
    roots: &InputRoots,
    segments: bool,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    use core::scales::ColorChannel;
    let py = value.py();
    let mut staged = roots.stage(py)?;
    let mut aliases = Vec::new();
    let mut next = config.clone();
    if value.is_none() {
        next.native = next.native.clear_line_color();
        return Ok(families::finish(next, staged, aliases));
    }
    let channel =
        if let Ok(ch) = value.extract::<PyRef<'_, crate::values::object_model::PyColorChannel>>() {
            let native = ch.live_native(py)?;
            if matches!(native, ColorChannel::Components { .. }) {
                return Err(PyTypeError::new_err(
                    "line_color requires one scalar, categorical or literal color channel",
                ));
            }
            native.clone()
        } else {
            let copies = if segments { 1 } else { config.row_copies() };
            let rows = !segments && config.has_cell_domain();
            let polars = matches!(&config.origin, Origin::Polars(_));
            match prepare_numeric_batch(
                py,
                &mut staged,
                &[(value, "line_color")],
                "line color",
                copies,
                rows,
                polars,
                &mut aliases,
            ) {
                Ok(mut values) => ColorChannel::numeric(values.pop().expect("one color input")),
                Err(numeric) => {
                    staged = roots.stage(py)?;
                    aliases.clear();
                    let scalar = Scalar::fresh(
                        &mut staged,
                        value,
                        Role::Category,
                        "line_color",
                        &mut aliases,
                    )
                    .map_err(|_| numeric)?;
                    let cats = scalar.adopt_rows(
                        scalar.category_on_route("line color", copies, polars)?,
                        rows,
                    );
                    ColorChannel::categorical(cats)
                }
            }
        };
    next.native = next.native.line_color(if segments {
        ColorChannel::segments(channel)
    } else {
        ColorChannel::vertices(channel)
    });
    Ok(families::finish(next, staged, aliases))
}

pub(crate) fn point_color_numeric<K: kind::ObservationPoints>(
    config: &Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
    unit: Option<core::units::Unit>,
    name: &str,
) -> PyResult<Prepared<K>> {
    let py = values.py();
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let nv = prepare_numeric_batch(
        py,
        &mut staged,
        &[(values, name)],
        "point color",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?
    .pop()
    .expect("single numeric input");
    let mut channel = core::scales::ColorChannel::numeric(nv.clone());
    if let Some(u) = unit {
        channel = channel.unit(u).map_err(crate::native_error)?;
    }
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config.native.clone().point_color(channel),
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_color_numeric(nv)
                .map_err(super::nd_error)?
                .point_color(channel),
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_color_numeric(nv)
                .map_err(super::pl_error)?
                .point_color(channel),
        ),
    };
    Ok(families::finish(config, staged, aliases))
}

pub(crate) fn point_color_categorical<K: kind::ObservationPoints>(
    config: &Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
    name: &str,
) -> PyResult<Prepared<K>> {
    reject_dataframe(values, "point color")?;
    one_category_named(
        config,
        roots,
        values,
        "point color",
        name,
        CategoryScope::Rows,
        CategoryKind::Text,
        |plot, vals| Ok(plot.point_color(core::scales::ColorChannel::categorical(vals))),
        nd::PlotAdapter::point_color_categorical,
        pl::PlotAdapter::point_color_categorical,
    )
}

pub(crate) fn point_color_components<K: kind::ObservationPoints>(
    config: &Config<K>,
    roots: &InputRoots,
    items: &[Bound<'_, PyAny>],
    scale: core::scales::ComponentColorScale,
    units: Option<Vec<Option<core::units::Unit>>>,
    py: Python<'_>,
) -> PyResult<Prepared<K>> {
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let pairs: Vec<_> = items.iter().map(|item| (item, "")).collect();
    let cols = prepare_numeric_batch(
        py,
        &mut staged,
        &pairs,
        "point color",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?;
    let mut channel = core::scales::ColorChannel::components(cols.clone(), scale.clone())
        .map_err(crate::native_error)?;
    if let Some(u) = units {
        channel = channel.component_units(u).map_err(crate::native_error)?;
    }
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config.native.clone().point_color(channel),
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_color_components(cols, scale)
                .map_err(super::nd_error)?
                .point_color(channel),
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .point_color_components(cols, scale)
                .map_err(super::pl_error)?
                .point_color(channel),
        ),
    };
    Ok(families::finish(config, staged, aliases))
}

pub(crate) fn line_width(
    config: &Config<kind::Line>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
    scale: core::scales::WidthScale,
    name: &str,
) -> PyResult<Prepared<kind::Line>> {
    let py = values.py();
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let nv = prepare_numeric_batch(
        py,
        &mut staged,
        &[(values, name)],
        "line width",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?
    .pop()
    .expect("single numeric input");
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config.native.clone().line_width(nv, scale),
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .line_width(nv, scale)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .line_width(nv, scale)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, staged, aliases))
}

fn prepare_normals_array(
    py: Python<'_>,
    staged: &mut InputRoots,
    value: &Bound<'_, PyAny>,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::data::NdArray<f64, 2>> {
    use core::data::BindingSelector as S;
    if let Ok(array) = value.extract::<PyRef<'_, crate::values::data::PyNdArray>>() {
        return match &array.native {
            core::data::ArrayValues::F64D2(values) => Ok(values.clone()),
            _ => Err(PyTypeError::new_err(
                "normals requires a rank-two numeric NdArray of shape [n, 2]",
            )),
        };
    }
    let is_ndarray = super::instance(value, "numpy", "ndarray")?;
    if !is_ndarray && super::native_sequence(value) {
        let entries = super::entries(value, "normals")?;
        let looks_like_2d = entries.first().is_some_and(|entry| {
            super::native_sequence(entry)
                || super::instance(entry, "numpy", "ndarray").unwrap_or(false)
        });
        if !looks_like_2d {
            if entries.len() != 2 {
                return Err(crate::native_error(core::Error::Data(
                    format!(
                        "line path normals: expected 2 column selectors [nx, ny], got {}",
                        entries.len()
                    )
                    .into(),
                )));
            }
            let retained = staged
                .source
                .as_ref()
                .ok_or_else(|| PyTypeError::new_err("normal column selectors require a table"))?;
            let source = binding::Source::new(retained.bind(py))?;
            let column = |item: &Bound<'_, PyAny>| {
                source
                    .resolve(item)?
                    .filter(|s| !s.collection)
                    .ok_or_else(|| {
                        PyTypeError::new_err(
                            "each normal component must select one original column",
                        )
                    })
            };
            let x = column(&entries[0])?;
            let y = column(&entries[1])?;
            let query = match (x.selector, y.selector) {
                (S::Key(a), S::Key(b)) => S::Keys(vec![a, b]),
                (S::Index(a), S::Index(b)) => S::Indices(vec![a, b]),
                _ => {
                    return Err(PyTypeError::new_err(
                        "expected two normal component selectors",
                    ))
                }
            };
            let selection = binding::Selected::collection(vec![x.indices[0], y.indices[0]], query);
            let bound = binding::selected_series(&source, selection, false, staged, aliases)?;
            let matrix = bound.numeric_matrix()?;
            source.verify()?;
            return Ok(core::data::NdArray::nullable(
                [matrix.nrows(), matrix.ncols()],
                matrix.iter().copied().collect(),
            )
            .map_err(crate::native_error)?
            .with_source(bound.origin().clone()));
        }
    }
    let mut direct = binding::Direct::new(
        value,
        super::array::Role::Numeric,
        "normals",
        staged,
        aliases,
    )?;
    if direct.rank != 2 {
        return Err(PyTypeError::new_err(
            "normals requires a two-dimensional [n, 2] numeric array or two column selectors",
        ));
    }
    direct.bind_name(py, staged, aliases)?;
    let matrix = direct.numeric()?;
    let shape = [matrix.nrows(), matrix.ncols()];
    let values = matrix.iter().copied().collect::<Vec<_>>();
    let source = direct.origin(staged)?;
    Ok(core::data::NdArray::nullable(shape, values)
        .map_err(crate::native_error)?
        .with_source(source))
}

pub(crate) fn normal_band(
    config: &Config<kind::LinePath>,
    roots: &InputRoots,
    error: &Bound<'_, PyAny>,
    metric: core::plots::NormalMetric,
    normals_arg: Option<&Bound<'_, PyAny>>,
) -> PyResult<Prepared<kind::LinePath>> {
    let py = error.py();
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let err = prepare_numeric_batch(
        py,
        &mut staged,
        &[(error, "normal_error")],
        "normal_band",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?
    .pop()
    .expect("single normal_error input");
    let resolved_normals = normals_arg
        .filter(|value| !value.is_none())
        .map(|value| prepare_normals_array(py, &mut staged, value, &mut aliases))
        .transpose()?;
    let mut native = config.native.clone().normal_band(err, metric);
    if let Some(arr) = resolved_normals {
        native = native.normals(arr).map_err(crate::native_error)?;
    }
    let config = Config {
        native,
        origin: config.origin.clone(),
    };
    Ok(families::finish(config, staged, aliases))
}

pub(crate) fn normals(
    config: &Config<kind::LinePath>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::LinePath>> {
    let py = value.py();
    let mut staged = roots.stage(py)?;
    let mut aliases = Vec::new();
    let arr = prepare_normals_array(py, &mut staged, value, &mut aliases)?;
    let native = config
        .native
        .clone()
        .normals(arr)
        .map_err(crate::native_error)?;
    let config = Config {
        native,
        origin: config.origin.clone(),
    };
    Ok(families::finish(config, staged, aliases))
}

/// Shared single-snapshot table binder for authored `Layer(data=...)` when given
/// a real 2D NumPy, pandas, or eager Polars table.
pub(crate) struct LayerBinder<'py> {
    source: binding::Source<'py>,
    polars: bool,
    roots: InputRoots,
    aliases: Vec<(String, String)>,
}

impl<'py> LayerBinder<'py> {
    pub(crate) fn try_new(data: &Bound<'py, PyAny>) -> PyResult<Option<Self>> {
        let is_table = super::external::is_table(data)?
            || super::instance(data, "pandas", "DataFrame")?
            || super::instance(data, "polars", "DataFrame")?
            || (super::instance(data, "numpy", "ndarray")?
                && data.getattr("ndim").and_then(|n| n.extract::<usize>()).ok() == Some(2));
        if !is_table {
            return Ok(None);
        }
        let source = binding::Source::new(data)?;
        let polars = matches!(&source, binding::Source::Polars { .. });
        let roots = InputRoots {
            source: Some(data.clone().unbind()),
            source_ref: Some(core::data::DataSourceRef::capture()),
            ..InputRoots::default()
        };
        Ok(Some(Self {
            source,
            polars,
            roots,
            aliases: Vec::new(),
        }))
    }

    pub(crate) fn numeric(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::NumericValues> {
        reject_dataframe(value, role)?;
        let scalar = Scalar::prepare(
            Some(&self.source),
            value,
            Role::Numeric,
            role,
            &mut self.roots,
            &mut self.aliases,
        )?;
        scalar.numeric_on_route(role, 1, self.polars)
    }

    pub(crate) fn frequency(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::data::IntegerValues> {
        crate::input::panel::capture_id(
            Some(&self.source),
            value,
            role,
            role,
            &mut self.roots,
            &mut self.aliases,
        )
    }

    pub(crate) fn category(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::CategoryValues> {
        reject_dataframe(value, role)?;
        let scalar = Scalar::prepare(
            Some(&self.source),
            value,
            Role::Category,
            role,
            &mut self.roots,
            &mut self.aliases,
        )?;
        scalar.category_on_route(role, 1, self.polars)
    }

    pub(crate) fn discrete_key(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::CategoryValues> {
        reject_dataframe(value, role)?;
        let scalar = Scalar::prepare(
            Some(&self.source),
            value,
            Role::DiscreteKey,
            role,
            &mut self.roots,
            &mut self.aliases,
        )?;
        scalar.discrete_key_on_route(role, 1, self.polars)
    }

    pub(crate) fn sampling_units(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::CategoryValues> {
        capture_sampling_units_with_role(
            Some(&self.source),
            value,
            role,
            &mut self.roots,
            &mut self.aliases,
        )
    }
}

pub(crate) fn capture_sampling_units<'py>(
    source: Option<&super::binding::Source<'py>>,
    value: &Bound<'py, PyAny>,
    roots: &mut super::InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::CategoryValues> {
    capture_sampling_units_with_role(source, value, "sampling_units", roots, aliases)
}

fn capture_sampling_units_with_role<'py>(
    source: Option<&super::binding::Source<'py>>,
    value: &Bound<'py, PyAny>,
    role: &'static str,
    roots: &mut super::InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<core::CategoryValues> {
    use crate::values::data::{PyCategoryValues, PyRawKeyValues};
    if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
        return Ok(values.native.clone());
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        return values
            .native
            .clone()
            .to_categories()
            .map_err(crate::native_error);
    }
    let selected = source.map(|src| src.resolve(value)).transpose()?;
    let keys = super::columns::key_values_with_source(
        value,
        role,
        selected.flatten(),
        source,
        roots,
        aliases,
    )?;
    match keys {
        core::data::KeyValues::Strings(values) => Ok(values),
        core::data::KeyValues::Raw(values) => {
            let field = values.get_source().field(0);
            let categories = values.to_categories().map_err(crate::native_error)?;
            Ok(match field {
                Some((key, name)) => categories.with_field_key(key, name),
                None => categories,
            })
        }
        _ => Err(PyTypeError::new_err(format!(
            "{role}: unsupported sampling-unit key representation"
        ))),
    }
}

impl<'py> LayerBinder<'py> {
    pub(crate) fn axis(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: &'static str,
    ) -> PyResult<core::data::AxisValues> {
        reject_dataframe(value, role)?;
        super::columns::axis(
            Some(&self.source),
            value,
            role,
            &mut self.roots,
            &mut self.aliases,
        )
    }

    pub(crate) fn source_rows(
        &mut self,
        value: &Bound<'py, PyAny>,
    ) -> PyResult<core::data::SourceRows> {
        let (origin, ids) = if let Some(selected) = self.source.resolve(value)? {
            if selected.collection {
                return Err(PyTypeError::new_err(
                    "source_rows requires one variable, not a collection",
                ));
            }
            let (_, origin) =
                self.source
                    .capture_selection(&selected, &mut self.roots, &mut self.aliases)?;
            let ids = if matches!(&self.source, binding::Source::Polars { .. }) {
                let col = self.source.polars_column(selected.indices[0], Role::Ids)?;
                binding::capture_ids_pl(&[col], false)?
            } else {
                let col = self.source.numpy_column(selected.indices[0], Role::Ids)?;
                binding::capture_ids_nd(&[col])?
            };
            (origin, ids)
        } else {
            let mut direct = Direct::new(
                value,
                Role::Ids,
                "source rows",
                &mut self.roots,
                &mut self.aliases,
            )?;
            if direct.rank != 1 {
                return Err(PyTypeError::new_err(
                    "source_rows requires a one-dimensional variable",
                ));
            }
            direct.bind_name(value.py(), &mut self.roots, &mut self.aliases)?;
            let origin = direct.origin(&self.roots)?;
            let ids = match &direct.data {
                Data::Nd(values) => binding::capture_ids_nd(std::slice::from_ref(values))?,
                Data::NdColumns(values) => binding::capture_ids_nd(values)?,
                Data::Polars(columns) => binding::capture_ids_pl(columns, false)?,
            };
            (origin, ids)
        };
        ids.with_source(origin).map_err(crate::native_error)
    }

    pub(crate) fn finish(self) -> PyResult<InputRoots> {
        self.source.verify()?;
        Ok(self.roots)
    }
}

pub(crate) fn waterfall_base(
    config: &Config<kind::Waterfall>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Waterfall>> {
    let py = values.py();
    let mut staged = roots.stage(py)?;
    let copies = config.row_copies();
    let row_scoped = config.has_cell_domain();
    let polars = matches!(&config.origin, Origin::Polars(_));
    let mut aliases = Vec::new();
    let nv = prepare_numeric_batch(
        py,
        &mut staged,
        &[(values, "baseline")],
        "waterfall baseline",
        copies,
        row_scoped,
        polars,
        &mut aliases,
    )?
    .pop()
    .expect("single numeric input");
    let config = match config.clone().origin {
        Origin::Core => Config {
            native: config.native.clone().base_values(nv),
            origin: Origin::Core,
        },
        Origin::Nd(metadata) => from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata)
                .base_values(nv)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata)
                .base_values(nv)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, staged, aliases))
}
