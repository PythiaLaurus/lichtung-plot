//! Scalar snapshots and small call-local projection helpers, not retained inputs.

use std::sync::Arc;

use lichtung_plot::{
    data::{AxisValues, BindingSelector, DataSourceInfo, RawKey},
    CategoryValues, NumericValues,
};
use lichtung_plot_ndarray as nd;
use polars_core::prelude::{Column, DataType};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyString};

use super::array::{self, Role, Scratch};
use super::binding::{self, Data, Direct, Selected, Source};
use super::{pandas, InputRoots};

pub(super) struct Scalar {
    pub(super) values: Scratch,
    pub(super) name: String,
    pub(super) named: bool,
    pub(super) field: Option<Arc<(RawKey, String)>>,
    pub(super) source: Arc<DataSourceInfo>,
}

impl Scalar {
    pub(super) fn prepare(
        source: Option<&Source<'_>>,
        value: &Bound<'_, PyAny>,
        role: Role,
        name: &str,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if value.is_none() {
            return Err(PyTypeError::new_err(format!("{name} cannot be None")));
        }
        if let Some(selected) = source
            .map(|source| source.resolve(value))
            .transpose()?
            .flatten()
        {
            let source = source.expect("selection has a source");
            return Self::selected(source, &selected, role, name, roots, aliases);
        }
        let mut direct = Direct::new(value, role, name)?;
        if direct.rank != 1 {
            return Err(PyTypeError::new_err(format!(
                "{name} requires a one-dimensional variable"
            )));
        }
        direct.bind_name(value.py(), roots, aliases)?;
        let named = direct.pandas_name.is_some() || matches!(&direct.data, Data::Polars(_));
        let name = direct.names[0].clone();
        let field = if direct.pandas_name.is_some() {
            roots.field_keys.get(&name).cloned()
        } else if named {
            Some(Arc::new((RawKey::from(name.as_str()), name.clone())))
        } else {
            None
        };
        let values = match direct.data {
            Data::Nd(values) => values,
            Data::Polars(columns) => array::from_polars(&columns[0], role)?,
            Data::NdColumns(_) => unreachable!("scalar direct input has rank one"),
        };
        let source = Arc::new(DataSourceInfo::direct(vec![values.shape().0]));
        Ok(Self {
            values,
            name,
            named,
            field,
            source,
        })
    }

    pub(super) fn selected(
        source: &Source<'_>,
        selected: &Selected,
        role: Role,
        name: &str,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if selected.collection {
            return Err(PyTypeError::new_err(format!(
                "{name} requires one variable, not a collection"
            )));
        }
        let values = source.numpy_column(selected.indices[0], role)?;
        Self::selected_values(source, selected, values, roots, aliases)
    }

    fn selected_values(
        source: &Source<'_>,
        selected: &Selected,
        values: Scratch,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let index = selected.indices[0];
        let name = match source {
            Source::Numpy { .. } => format!("Column {}", index + 1),
            Source::Pandas(table) => binding::key_identity(table, index, roots, aliases)?,
            Source::Polars { names, .. } => names[index].clone(),
        };
        let field = match source {
            Source::Numpy { .. } => None,
            Source::Pandas(_) => roots.field_keys.get(&name).cloned(),
            Source::Polars { .. } => Some(Arc::new((RawKey::from(name.as_str()), name.clone()))),
        };
        let mut selector = selected.selector.clone();
        if matches!(selector.get_key(), Some(RawKey::Unavailable(_))) {
            if let Some((key @ RawKey::Unavailable(_), _)) = field.as_deref() {
                selector = BindingSelector::Key(key.clone());
            }
        }
        let shape = source.shape();
        let captured = DataSourceInfo::selected(
            roots.capture_source(),
            selector,
            field.as_deref().map(|(key, _)| vec![key.clone()]),
            vec![index],
            vec![shape.0, shape.1],
            vec![shape.0],
        );
        Ok(Self {
            values,
            name,
            named: true,
            field,
            source: Arc::new(captured),
        })
    }

    pub(super) fn fresh(
        roots: &mut InputRoots,
        value: &Bound<'_, PyAny>,
        role: Role,
        name: &str,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if let Some((source, selected)) = binding::fresh(roots, value)? {
            Self::selected(&source, &selected, role, name, roots, aliases)
        } else {
            Self::prepare(None, value, role, name, roots, aliases)
        }
    }

    pub(super) fn with_nd<R>(
        &self,
        apply: impl FnOnce(nd::binding::ColumnProjection<'_>) -> PyResult<R>,
    ) -> PyResult<R> {
        binding::with_nd_identity(self.values.view().as_ref(), &self.name, apply)
    }

    pub(super) fn column(&self) -> Column {
        self.values
            .columns(std::slice::from_ref(&self.name))
            .remove(0)
    }

    pub(super) fn dimension(&self, fallback: &str) -> String {
        if self.named {
            self.name.clone()
        } else {
            fallback.to_owned()
        }
    }

    pub(super) fn retain_numeric(
        &self,
        values: NumericValues,
        copies: usize,
    ) -> lichtung_plot::Result<NumericValues> {
        let values = values.with_repeated_source(self.source.as_ref().clone(), copies)?;
        Ok(if let Some((key, name)) = self.field.as_deref() {
            values.with_field_key(key.clone(), name.clone())
        } else {
            values
        })
    }

    pub(super) fn retain_category(
        &self,
        values: CategoryValues,
        copies: usize,
    ) -> lichtung_plot::Result<CategoryValues> {
        let values = values.with_repeated_source(self.source.as_ref().clone(), copies)?;
        Ok(if let Some((key, name)) = self.field.as_deref() {
            values.with_field_key(key.clone(), name.clone())
        } else {
            values
        })
    }

    pub(super) fn numeric(&self, role: &'static str) -> PyResult<NumericValues> {
        self.numeric_repeated(role, 1)
    }

    pub(super) fn category(&self, role: &'static str) -> PyResult<CategoryValues> {
        self.category_repeated(role, 1)
    }

    pub(super) fn category_repeated(
        &self,
        role: &'static str,
        copies: usize,
    ) -> PyResult<CategoryValues> {
        let values = self.with_nd(|projection| {
            nd::binding::CategoryInput::bind_category_repeated(
                0usize,
                Some(&projection),
                role,
                copies,
            )
            .map_err(super::nd_error)
        })?;
        self.retain_category(values, copies)
            .map_err(crate::native_error)
    }

    pub(super) fn numeric_repeated(
        &self,
        role: &'static str,
        copies: usize,
    ) -> PyResult<NumericValues> {
        let values = self.with_nd(|projection| {
            nd::binding::NumericInput::bind_numeric_repeated(
                0usize,
                Some(&projection),
                role,
                copies,
            )
            .map_err(super::nd_error)
        })?;
        self.retain_numeric(values, copies)
            .map_err(crate::native_error)
    }
}

pub(super) fn polars_route(
    source: Option<&Source<'_>>,
    values: &[&Bound<'_, PyAny>],
) -> PyResult<bool> {
    if let Some(source) = source {
        return Ok(matches!(source, Source::Polars { .. }));
    }
    for value in values {
        if super::instance(value, "polars", "Series")?
            || super::instance(value, "polars", "DataFrame")?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn literal(value: &Bound<'_, PyAny>, role: &str) -> PyResult<f64> {
    if value.is_none()
        || value.is_instance_of::<PyBool>()
        || super::instance(value, "numpy", "bool_")?
    {
        return Err(PyTypeError::new_err(format!(
            "{role} requires a literal number, not bool or None"
        )));
    }
    value.extract::<f64>()
}

/// Axis classification uses dtype/elements before the one selected native
/// protocol. In particular a Null import must not turn into numeric F64 scratch.
pub(super) fn axis(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    let object = pandas_object_axis(source, selected.as_ref(), value, roots)?;
    if let Some(selected) = &selected {
        if selected.collection {
            return Err(PyTypeError::new_err(
                "x requires one variable, not a collection",
            ));
        }
        if let Some(source @ Source::Polars { .. }) = source {
            let column = source.polars_column(selected.indices[0], Role::Category)?;
            if column.dtype() == &DataType::Null {
                return Err(PyTypeError::new_err(
                    "untyped Null x is ambiguous; provide a typed variable",
                ));
            }
            let values = Scalar::selected_values(
                source,
                selected,
                array::from_polars(&column, Role::Category)?,
                roots,
                aliases,
            )?;
            return axis_values(&values, false);
        }
        let values = Scalar::selected(
            source.expect("selection has a source"),
            selected,
            Role::Category,
            "x",
            roots,
            aliases,
        )?;
        if object != pandas_object_axis(source, Some(selected), value, roots)? {
            return Err(crate::DataError::new_err(
                "pandas x dtype changed during axis admission",
            ));
        }
        return axis_values(&values, object);
    } else if super::native_sequence(value) {
        let entries = super::entries(value, "x")?;
        let Some(first) = entries.iter().find(|entry| !entry.is_none()) else {
            return Err(PyTypeError::new_err(
                "empty or all-missing x is ambiguous; provide a typed variable",
            ));
        };
        let role = if first.is_instance_of::<PyString>() {
            Role::Category
        } else {
            Role::Numeric
        };
        return axis_values(
            &Scalar::prepare(None, value, role, "x", roots, aliases)?,
            false,
        );
    } else if super::instance(value, "polars", "Series")? {
        let column = super::polars::import_series(value, "x")?;
        if column.dtype() == &DataType::Null {
            return Err(PyTypeError::new_err(
                "untyped Null x is ambiguous; provide a typed variable",
            ));
        }
        let values = Scalar {
            name: column.name().to_string(),
            values: array::from_polars(&column, Role::Category)?,
            named: true,
            field: Some(Arc::new((
                RawKey::from(column.name().as_str()),
                column.name().to_string(),
            ))),
            source: Arc::new(DataSourceInfo::direct(vec![column.len()])),
        };
        return axis_values(&values, false);
    }
    // Category permits admitted pandas object-string carriers without coercing
    // numeric dtypes. The native ArraySource axis method distinguishes both.
    let values = Scalar::prepare(None, value, Role::Category, "x", roots, aliases)?;
    if object != pandas_object_axis(None, None, value, roots)? {
        return Err(crate::DataError::new_err(
            "pandas x dtype changed during axis admission",
        ));
    }
    axis_values(&values, object)
}

fn pandas_object_axis(
    source: Option<&Source<'_>>,
    selected: Option<&Selected>,
    value: &Bound<'_, PyAny>,
    roots: &InputRoots,
) -> PyResult<bool> {
    let dtype = if let (Some(Source::Pandas(_)), Some(selected)) = (source, selected) {
        let object = roots
            .source
            .as_ref()
            .expect("constructor source is retained")
            .bind(value.py());
        object
            .getattr("dtypes")?
            .getattr("iloc")?
            .get_item(selected.indices[0])?
    } else if selected.is_none() && super::instance(value, "pandas", "Series")? {
        value.getattr("dtype")?
    } else {
        return Ok(false);
    };
    Ok(pandas::logical_dtype(&dtype)?.is_none()
        && dtype.getattr("kind")?.extract::<String>()? == "O")
}

fn axis_values(values: &Scalar, untyped_object: bool) -> PyResult<AxisValues> {
    if untyped_object
        && matches!(&values.values, Scratch::String(values) if values.iter().all(Option::is_none))
    {
        return Err(PyTypeError::new_err(
            "empty or all-missing object x is ambiguous; provide a typed variable",
        ));
    }
    let axis = values.with_nd(|projection| {
        nd::binding::AxisInput::bind_axis(0usize, Some(&projection), "x").map_err(super::nd_error)
    })?;
    Ok(match axis {
        AxisValues::Numeric(column) => AxisValues::Numeric(
            values
                .retain_numeric(column, 1)
                .map_err(crate::native_error)?,
        ),
        AxisValues::Category(column) => AxisValues::Category(
            values
                .retain_category(column, 1)
                .map_err(crate::native_error)?,
        ),
    })
}

pub(crate) fn bootstrap_units(
    data: Option<&Bound<'_, PyAny>>,
    units: &Bound<'_, PyAny>,
) -> PyResult<CategoryValues> {
    let (source, mut roots) = super::families::context(data)?;
    let mut aliases = Vec::new();
    Scalar::prepare(
        source.as_ref(),
        units,
        Role::Category,
        "bootstrap units",
        &mut roots,
        &mut aliases,
    )?
    .category("bootstrap units")
}
