//! Scalar snapshots and small call-local projection helpers, not retained inputs.

use std::sync::Arc;

use lichtung_plot::{
    data::{AxisValues, DataSourceInfo, KeyValues, RawKey, RawKeyValues},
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

pub(super) enum ScalarValues {
    Imported(Scratch),
    Numeric(NumericValues),
    Category(CategoryValues),
}

fn scalar_from_owned_category(categories: CategoryValues, roots: &mut InputRoots) -> Scalar {
    let name = categories.original_name().to_owned();
    let source = categories.get_source().clone();
    let field = categories
        .field_key()
        .cloned()
        .map(|key| Arc::new((key, name.clone())));
    roots.retain_field_label(categories.name(), categories.field_key(), &name);
    Scalar {
        name,
        named: true,
        source,
        field,
        values: ScalarValues::Category(categories),
    }
}

fn owned_raw_keys_category(
    py: Python<'_>,
    keys: RawKeyValues,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    use crate::values::data::{key_display, key_object};
    let mut projection = Vec::with_capacity(keys.len());
    // Reuse the ordinary raw-key registration, comparing exact captured keys.
    // Equal display text never identifies two different original keys.
    let source = keys.get_source();
    for (slot, key) in keys.iter().enumerate() {
        projection.push(
            key.map(|key| {
                let object = key_object(py, key)?;
                let display = key_display(py, &keys, slot, key)?;
                binding::registered_native_key(object.bind(py), key, display, roots, aliases)
            })
            .transpose()?,
        );
    }
    let field = source
        .selected_keys()
        .filter(|keys| keys.len() == 1 && source.generation().is_none())
        .and_then(|_| source.field(0));
    let values = CategoryValues::nullable(keys.name(), projection)
        .map_err(crate::native_error)?
        .with_raw_key_values(keys)
        .map_err(crate::native_error)?;
    Ok(if let Some((key, name)) = field {
        values.with_field_key(key, name)
    } else {
        values
    })
}

fn owned_scalar(
    value: &Bound<'_, PyAny>,
    role: Role,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<Scalar>> {
    use crate::values::data::{
        access::PyAxisValues, PyBooleanValues, PyCategoryValues, PyIntegerValues, PyNumericValues,
        PyRawKeyValues,
    };
    if role == Role::DiscreteKey {
        if let Ok(values) = value.extract::<PyRef<'_, PyBooleanValues>>() {
            let categories =
                CategoryValues::from_boolean_keys(&values.native).map_err(crate::native_error)?;
            return Ok(Some(scalar_from_owned_category(categories, roots)));
        }
        if let Ok(values) = value.extract::<PyRef<'_, PyIntegerValues>>() {
            let categories =
                CategoryValues::from_integer_keys(&values.native).map_err(crate::native_error)?;
            return Ok(Some(scalar_from_owned_category(categories, roots)));
        }
    }
    let native = if let Ok(values) = value.extract::<PyRef<'_, PyNumericValues>>() {
        AxisValues::Numeric(values.native.clone())
    } else if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
        AxisValues::Category(values.native.clone())
    } else if let Ok(values) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        AxisValues::Keys(values.native.clone())
    } else if let Ok(values) = value.extract::<PyRef<'_, PyAxisValues>>() {
        values.native.clone()
    } else {
        return Ok(None);
    };
    let values = match native {
        AxisValues::Numeric(values) if role == Role::DiscreteKey => {
            if values.get_unit().is_some() {
                return Err(PyTypeError::new_err(
                    "measured NumericValues with a physical unit cannot be used as a discrete key",
                ));
            }
            ScalarValues::Category(
                CategoryValues::from_numeric_keys(&values, "discrete key")
                    .map_err(crate::native_error)?,
            )
        }
        AxisValues::Numeric(values) if role != Role::Ids => ScalarValues::Numeric(values),
        AxisValues::Category(values) if matches!(role, Role::Category | Role::DiscreteKey) => {
            if role == Role::DiscreteKey {
                values
                    .validate_discrete_keys("discrete key")
                    .map_err(crate::native_error)?;
            }
            ScalarValues::Category(values)
        }
        AxisValues::Keys(keys) if matches!(role, Role::Category | Role::DiscreteKey) => {
            if role == Role::DiscreteKey {
                keys.validate_discrete_keys("discrete key")
                    .map_err(crate::native_error)?;
            }
            ScalarValues::Category(owned_raw_keys_category(value.py(), keys, roots, aliases)?)
        }
        _ => {
            return Err(PyTypeError::new_err(
                "owned variable has an incompatible native type for this role",
            ))
        }
    };
    let (name, source, field, raw) = match &values {
        ScalarValues::Numeric(values) => (
            values.name(),
            values.get_source(),
            values.field_key(),
            values.raw_name(),
        ),
        ScalarValues::Category(values) => (
            values.original_name(),
            values.get_source(),
            values.field_key(),
            values.name(),
        ),
        ScalarValues::Imported(_) => unreachable!("owned variable"),
    };
    roots.retain_field_label(raw, field, name);
    Ok(Some(Scalar {
        name: name.to_owned(),
        named: true,
        source: source.clone(),
        field: field.cloned().map(|key| Arc::new((key, name.to_owned()))),
        values,
    }))
}

pub(super) struct Scalar {
    pub(super) values: ScalarValues,
    pub(super) name: String,
    pub(super) named: bool,
    pub(super) field: Option<Arc<(RawKey, String)>>,
    pub(super) source: DataSourceInfo,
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
        if let Some(owned) = owned_scalar(value, role, roots, aliases)? {
            return Ok(owned);
        }
        if let Some(selected) = source
            .map(|source| source.resolve(value))
            .transpose()?
            .flatten()
        {
            let source = source.expect("selection has a source");
            return Self::selected(source, &selected, role, name, roots, aliases);
        }
        let mut direct = Direct::new(value, role, name, roots, aliases)?;
        if direct.rank != 1 {
            return Err(PyTypeError::new_err(format!(
                "{name} requires a one-dimensional variable"
            )));
        }
        direct.bind_name(value.py(), roots, aliases)?;
        let named = direct.pandas_name.is_some() || matches!(&direct.data, Data::Polars(_));
        let name = direct.names[0].clone();
        let origin = direct.origin(roots)?;
        let field = origin.field(0).map(Arc::new);
        let values = match direct.data {
            Data::Nd(values) => values,
            Data::Polars(columns) => array::from_polars(&columns[0], role)?,
            Data::NdColumns(_) => unreachable!("scalar direct input has rank one"),
        };

        Ok(Self {
            values: ScalarValues::Imported(values),
            name,
            named,
            field,
            source: origin,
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
        if role == Role::Numeric && matches!(source, Source::External(_)) {
            values.ensure_precision()?;
        }
        Self::selected_values(source, selected, values, roots, aliases)
    }

    fn selected_values(
        source: &Source<'_>,
        selected: &Selected,
        values: Scratch,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let (mut names, origin) = source.capture_selection(selected, roots, aliases)?;
        let field = origin.field(0).map(Arc::new);
        Ok(Self {
            values: ScalarValues::Imported(values),
            name: names.remove(0),
            named: true,
            field,
            source: origin,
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

    fn with_nd<R>(
        &self,
        apply: impl FnOnce(nd::binding::ColumnProjection<'_>) -> PyResult<R>,
    ) -> PyResult<R> {
        let ScalarValues::Imported(values) = &self.values else {
            return Err(PyTypeError::new_err(
                "owned native variables use direct binding",
            ));
        };
        binding::with_nd_identity(values.view().as_ref(), &self.name, apply)
    }

    fn column(&self) -> PyResult<Column> {
        let ScalarValues::Imported(values) = &self.values else {
            return Err(PyTypeError::new_err(
                "owned native variables use direct binding",
            ));
        };
        Ok(values.columns(std::slice::from_ref(&self.name)).remove(0))
    }

    // An inferred axis first accepts categories. Preserve integer identities
    // in key roles, but enforce numeric precision once an axis is requested.
    fn check_axis_precision(&self) -> PyResult<()> {
        if let ScalarValues::Imported(data) = &self.values {
            data.ensure_precision()?;
        }
        Ok(())
    }

    pub(super) fn admit_numeric(&mut self) -> PyResult<()> {
        match &self.values {
            ScalarValues::Imported(values) => {
                if values.unit().is_some() {
                    values.ensure_precision()?;
                } else {
                    self.values = ScalarValues::Imported(Scratch::F64(values.numeric()?));
                }
            }
            ScalarValues::Numeric(_) => {}
            ScalarValues::Category(_) => {
                return Err(PyTypeError::new_err(
                    "numeric variable requires native numeric values",
                ))
            }
        }
        Ok(())
    }

    pub(super) fn admit_category(&mut self) -> PyResult<()> {
        match &self.values {
            ScalarValues::Imported(values) => {
                let cells = values.category()?;
                let matrix = ndarray::Array2::from_shape_vec((cells.len(), 1), cells)
                    .map_err(|error| crate::data_error(error.to_string()))?;
                self.values = ScalarValues::Imported(Scratch::String(matrix));
            }
            ScalarValues::Category(_) => {}
            ScalarValues::Numeric(_) => {
                return Err(PyTypeError::new_err(
                    "category variable requires native category values",
                ))
            }
        }
        Ok(())
    }

    pub(super) fn raw_key_cells<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyAny>>> {
        match &self.values {
            ScalarValues::Imported(values) => array::raw_key_cells(py, values),
            ScalarValues::Numeric(values) => values
                .iter()
                .map(|value| Ok(value.into_pyobject(py)?.into_any()))
                .collect(),
            ScalarValues::Category(values) => match values.key_values() {
                lichtung_plot::data::KeyValues::Strings(values) => values
                    .iter()
                    .map(|value| Ok(value.into_pyobject(py)?.into_any()))
                    .collect(),
                lichtung_plot::data::KeyValues::Raw(values) => values
                    .iter()
                    .map(|value| {
                        value.map_or_else(
                            || Ok(py.None().into_bound(py)),
                            |key| {
                                crate::values::data::key_object(py, key)
                                    .map(|key| key.into_bound(py))
                            },
                        )
                    })
                    .collect(),
                _ => Err(PyTypeError::new_err("unsupported native category key type")),
            },
        }
    }

    pub(super) fn dimension(&self, fallback: &str) -> String {
        if self.named && !self.name.trim().is_empty() {
            self.name.clone()
        } else {
            fallback.to_owned()
        }
    }

    pub(super) fn adopt_rows<V: lichtung_plot::data::CapturedValue>(
        &self,
        values: V,
        rows: bool,
    ) -> V {
        if rows && matches!(self.values, ScalarValues::Imported(_)) {
            values.row_scoped()
        } else {
            values
        }
    }

    pub(super) fn retain_numeric(
        &self,
        values: NumericValues,
        copies: usize,
    ) -> PyResult<NumericValues> {
        // External columns are row-scoped inputs. Preserve that distinction
        // from an owned vector of already expanded slots until after binding.
        let mut values = values
            .with_repeated_source(self.source.clone(), copies)
            .map_err(crate::native_error)?;
        if let ScalarValues::Imported(raw) = &self.values {
            if let Some(unit) = raw.unit() {
                raw.ensure_precision()?;
                values = values.unit(unit.clone()).map_err(crate::native_error)?;
            }
        }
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
        let values = values.with_repeated_source(self.source.clone(), copies)?;
        Ok(if let Some((key, name)) = self.field.as_deref() {
            values.with_field_key(key.clone(), name.clone())
        } else {
            values
        })
    }

    pub(super) fn numeric_on_route(
        &self,
        role: &'static str,
        copies: usize,
        polars: bool,
    ) -> PyResult<NumericValues> {
        if let ScalarValues::Numeric(values) = &self.values {
            return if polars {
                lichtung_plot_polars::binding::NumericInput::bind_numeric_repeated(
                    values.clone(),
                    None,
                    role,
                    copies,
                )
                .map_err(super::pl_error)
            } else {
                self.numeric_repeated(role, copies)
            };
        }
        if polars {
            let column = self.column()?;
            let values = lichtung_plot_polars::binding::NumericInput::bind_numeric_repeated(
                &column, None, role, copies,
            )
            .map_err(super::pl_error)?;
            self.retain_numeric(values, copies)
        } else {
            self.numeric_repeated(role, copies)
        }
    }

    pub(super) fn category_on_route(
        &self,
        role: &'static str,
        copies: usize,
        polars: bool,
    ) -> PyResult<CategoryValues> {
        if let ScalarValues::Category(values) = &self.values {
            return if polars {
                lichtung_plot_polars::binding::CategoryInput::bind_category_repeated(
                    values.clone(),
                    None,
                    role,
                    copies,
                )
                .map_err(super::pl_error)
            } else {
                self.category_repeated(role, copies)
            };
        }
        if polars {
            let column = self.column()?;
            let values = lichtung_plot_polars::binding::CategoryInput::bind_category_repeated(
                &column, None, role, copies,
            )
            .map_err(super::pl_error)?;
            self.retain_category(values, copies)
                .map_err(crate::native_error)
        } else {
            self.category_repeated(role, copies)
        }
    }

    pub(super) fn discrete_key_on_route(
        &self,
        role: &'static str,
        copies: usize,
        polars: bool,
    ) -> PyResult<CategoryValues> {
        if let ScalarValues::Imported(raw) = &self.values {
            if raw.unit().is_some() {
                return Err(PyTypeError::new_err(format!(
                    "{role}: measured values with a physical unit cannot be used as a discrete key"
                )));
            }
        }
        if let ScalarValues::Category(values) = &self.values {
            return if polars {
                lichtung_plot_polars::binding::DiscreteKeyInput::bind_discrete_key_repeated(
                    values.clone(),
                    None,
                    role,
                    copies,
                )
                .map_err(super::pl_error)
            } else {
                self.discrete_key_repeated(role, copies)
            };
        }
        if polars {
            let column = self.column()?;
            let values =
                lichtung_plot_polars::binding::DiscreteKeyInput::bind_discrete_key_repeated(
                    &column, None, role, copies,
                )
                .map_err(super::pl_error)?;
            self.retain_category(values, copies)
                .map_err(crate::native_error)
        } else {
            self.discrete_key_repeated(role, copies)
        }
    }

    pub(super) fn discrete_key(&self, role: &'static str) -> PyResult<CategoryValues> {
        self.discrete_key_repeated(role, 1)
    }

    pub(super) fn discrete_key_repeated(
        &self,
        role: &'static str,
        copies: usize,
    ) -> PyResult<CategoryValues> {
        if let ScalarValues::Imported(raw) = &self.values {
            if raw.unit().is_some() {
                return Err(PyTypeError::new_err(format!(
                    "{role}: measured values with a physical unit cannot be used as a discrete key"
                )));
            }
        }
        if let ScalarValues::Category(values) = &self.values {
            return nd::binding::DiscreteKeyInput::bind_discrete_key_repeated(
                values.clone(),
                None,
                role,
                copies,
            )
            .map_err(super::nd_error);
        }
        let values = self.with_nd(|projection| {
            nd::binding::DiscreteKeyInput::bind_discrete_key_repeated(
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
        if let ScalarValues::Category(values) = &self.values {
            return nd::binding::CategoryInput::bind_category_repeated(
                values.clone(),
                None,
                role,
                copies,
            )
            .map_err(super::nd_error);
        }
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
        if let ScalarValues::Numeric(values) = &self.values {
            return nd::binding::NumericInput::bind_numeric_repeated(
                values.clone(),
                None,
                role,
                copies,
            )
            .map_err(super::nd_error);
        }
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
    }
}

pub(super) fn key_values_with_source<'py>(
    value: &Bound<'py, PyAny>,
    role: &'static str,
    selected: Option<Selected>,
    source: Option<&Source<'py>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<KeyValues> {
    use crate::values::data::capture_key;
    let py = value.py();
    let (cells, name, origin, field) = if let Some(selected) = selected {
        if selected.collection {
            return Err(PyTypeError::new_err(format!(
                "{role} requires one variable"
            )));
        }
        let source = source.expect("selected source");
        let index = selected.indices[0];
        let cells = match source {
            Source::Pandas(table) => table.raw_key_column(index)?,
            _ => array::raw_key_cells(py, &source.numpy_column(index, Role::Category)?)?,
        };
        let (names, origin) = source.capture_selection(&selected, roots, aliases)?;
        let field = origin.field(0);
        let name = field
            .as_ref()
            .map_or_else(|| names[0].clone(), |(_, name)| name.clone());
        (cells, name, origin, field)
    } else if super::native_sequence(value) {
        let cells = super::entries(value, role)?;
        let origin = DataSourceInfo::direct(vec![cells.len()]);
        (cells, role.to_owned(), origin, None)
    } else if super::instance(value, "pandas", "Series")? {
        let cells = pandas::series_keys(value)?;
        let name = value.getattr("name")?;
        let (keys, names, label) = if name.is_none() {
            (None, Vec::new(), role.to_owned())
        } else {
            let label = name.str()?.extract::<String>()?;
            (Some(vec![capture_key(&name)?]), vec![label.clone()], label)
        };
        let mut origin = DataSourceInfo::direct_fields(vec![cells.len()], keys);
        if !names.is_empty() {
            origin = origin
                .with_selected_names(names)
                .map_err(crate::native_error)?;
        }
        let field = origin.field(0);
        (cells, label, origin, field)
    } else {
        let scalar = Scalar::prepare(None, value, Role::Category, role, roots, aliases)?;
        let field = scalar
            .field
            .as_deref()
            .map(|(key, name)| (key.clone(), name.clone()));
        let name = field
            .as_ref()
            .map_or_else(|| scalar.name.clone(), |(_, label)| label.clone());
        (scalar.raw_key_cells(py)?, name, scalar.source, field)
    };
    let keys = cells
        .iter()
        .map(|cell| {
            if cell.is_none() {
                Ok(None)
            } else {
                capture_key(cell).map(Some)
            }
        })
        .collect::<PyResult<Vec<_>>>()?;
    if keys
        .iter()
        .all(|key| matches!(key, None | Some(RawKey::String(_))))
    {
        let values = CategoryValues::nullable(
            name,
            keys.into_iter().map(|key| {
                key.map(|key| match key {
                    RawKey::String(value) => value,
                    _ => unreachable!("string key"),
                })
            }),
        )
        .and_then(|values| values.with_source(origin))
        .map_err(crate::native_error)?;
        Ok(KeyValues::Strings(match field {
            Some((key, name)) => values.with_field_key(key, name),
            None => values,
        }))
    } else {
        Ok(KeyValues::Raw(
            RawKeyValues::nullable(name, keys)
                .and_then(|values| values.with_source(origin))
                .map_err(crate::native_error)?,
        ))
    }
}

pub(super) fn point_split_keys<'py>(
    source: Option<&Source<'py>>,
    value: &Bound<'py, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<KeyValues> {
    use crate::values::data::{PyCategoryValues, PyRawKeyValues};
    if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
        return Ok(values.native.key_values());
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        return Ok(KeyValues::Raw(values.native.clone()));
    }
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    key_values_with_source(value, role, selected, source, roots, aliases)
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
fn owned_temporal(value: &Bound<'_, PyAny>) -> Option<AxisValues> {
    use crate::values::data::{access::PyAxisValues, PyDateValues, PyDurationValues, PyTimeValues};
    if let Ok(values) = value.extract::<PyRef<'_, PyDateValues>>() {
        return Some(AxisValues::Date(values.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyTimeValues>>() {
        return Some(AxisValues::Instant(values.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyDurationValues>>() {
        return Some(AxisValues::Duration(values.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyAxisValues>>() {
        if values.native.get_date().is_some()
            || values.native.get_instant().is_some()
            || values.native.get_duration().is_some()
        {
            return Some(values.native.clone());
        }
    }

    None
}

pub(super) fn try_temporal_axis(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &str,
    copies: usize,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<AxisValues>> {
    try_temporal_axis_scoped(source, value, role, copies, false, roots, aliases)
}

#[allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "handles Polars/pandas selected and direct temporal inputs with uniform row-scope provenance"
)]
pub(super) fn try_temporal_axis_scoped(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &str,
    copies: usize,
    expanded: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<AxisValues>> {
    use crate::values::data::{capture_key, temporal_date, temporal_duration, temporal_instant};
    use lichtung_plot::data::{
        CapturedValue, DataSourceInfo, Date, DateValues, Duration, DurationUnit, DurationValues,
        TimeValues, TimeZone, Timestamp,
    };

    if let Ok(prepared) = value.cast::<super::panel::PreparedTemporal>() {
        return Ok(Some(prepared.get().0.clone()));
    }
    let finish = |axis: AxisValues| -> PyResult<Option<AxisValues>> {
        let rows = axis.len();
        let repeated = axis.repeat_rows(copies).map_err(crate::native_error)?;
        if expanded || copies > 1 {
            let origin = DataSourceInfo::direct(vec![rows]);
            let retained = repeated
                .retain(origin, copies, None)
                .map_err(crate::native_error)?;
            return Ok(Some(retained.row_scoped()));
        }
        Ok(Some(repeated))
    };

    if let Some(axis) = owned_temporal(value) {
        return finish(axis);
    }

    // Avoid running user __index__ hooks twice on ordinary numeric arrays.
    let temporal_source = match source {
        Some(Source::Numpy { object, .. }) => object.getattr("dtype")?.getattr("kind")?.eq("M")?,
        _ => true,
    };
    if let Some(source) = source.filter(|_| temporal_source) {
        if let Some(selected) = source.resolve(value)? {
            if selected.collection {
                return Ok(None);
            }
            return temporal_selected_scoped(
                value.py(),
                source,
                &selected,
                role,
                copies,
                expanded,
                roots,
                aliases,
            );
        }
    }

    if super::arrow::is_vector(value)? {
        return match super::arrow::temporal_vector(value, role)? {
            Some(axis) => finish(axis),
            None => Ok(None),
        };
    }
    if super::instance(value, "polars", "Series")? {
        if let Some(axis) = try_polars_temporal_series(value, role)? {
            return finish(axis);
        }
        return Ok(None);
    }
    if super::instance(value, "pandas", "Series")? {
        if let Some(axis) = try_pandas_temporal_series(value, role)? {
            return finish(axis);
        }
        return Ok(None);
    }
    if super::instance(value, "numpy", "ndarray")? {
        let dtype = value.getattr("dtype")?;
        let kind = dtype.getattr("kind")?.extract::<String>()?;
        if kind == "M" {
            return finish(numpy_dates(value, role)?);
        }
        if kind == "m" {
            let py = value.py();
            let np = PyModule::import(py, "numpy")?;
            let info = np.call_method1("datetime_data", (&dtype,))?;
            let unit_str: String = info.get_item(0)?.extract()?;
            let step: i128 = info.get_item(1)?.extract()?;
            let (unit, mult): (DurationUnit, i128) = match unit_str.as_str() {
                "ns" => (DurationUnit::Nanosecond, 1),
                "us" => (DurationUnit::Microsecond, 1_000),
                "ms" => (DurationUnit::Millisecond, 1_000_000),
                "s" => (DurationUnit::Second, 1_000_000_000),
                "m" => (DurationUnit::Minute, 60_000_000_000),
                "h" => (DurationUnit::Hour, 3_600_000_000_000),
                "D" => (DurationUnit::Day, 86_400_000_000_000),
                "W" => (DurationUnit::Week, 604_800_000_000_000),
                _ => {
                    return Err(PyTypeError::new_err(format!(
                        "{role}: unsupported NumPy timedelta64 unit {unit_str:?}"
                    )));
                }
            };
            // Keep the original byte order and mask on the integer view. The
            // ordinary array reader normalizes endianness and logical strides.
            let order: String = dtype.getattr("byteorder")?.extract()?;
            let view = value.call_method1("view", (format!("{order}i8"),))?;
            let (Scratch::I64(ints), 1) = array::numpy(&view)? else {
                return Err(PyTypeError::new_err(format!(
                    "{role}: timedelta64 array must be 1D"
                )));
            };
            let mut out = Vec::with_capacity(ints.len());
            for raw in ints {
                let Some(raw) = raw.filter(|&v| v != i64::MIN) else {
                    out.push(None);
                    continue;
                };
                let ns = i128::from(raw)
                    .checked_mul(step)
                    .and_then(|v| v.checked_mul(mult))
                    .ok_or_else(|| crate::data_error("timedelta64 duration overflow"))?;
                out.push(Some(Duration::from_nanos(ns)));
            }
            return finish(AxisValues::Duration(
                DurationValues::nullable(role, unit, out).map_err(crate::native_error)?,
            ));
        }
        return Ok(None);
    }

    if super::native_sequence(value) {
        let entries = super::entries(value, role)?;
        let Some(first) = entries.iter().find(|entry| !entry.is_none()) else {
            return Ok(None);
        };
        let is_date;
        let is_instant;
        let is_duration;
        match capture_key(first)? {
            RawKey::Date(_) => {
                is_date = true;
                is_instant = false;
                is_duration = false;
            }
            RawKey::Instant(_) => {
                is_date = false;
                is_instant = true;
                is_duration = false;
            }
            RawKey::Duration(_) => {
                is_date = false;
                is_instant = false;
                is_duration = true;
            }
            RawKey::LocalTimestamp(_) => {
                return Err(PyTypeError::new_err(format!(
                    "{role}: naive datetime without timezone cannot be plotted as an instant; attach a timezone or use TimeValues.local"
                )));
            }
            _ => return Ok(None),
        }
        if is_date {
            let values = entries
                .iter()
                .map(|entry| {
                    if entry.is_none() {
                        Ok(None)
                    } else {
                        temporal_date(entry).map(Some)
                    }
                })
                .collect::<PyResult<Vec<Option<Date>>>>()?;
            return finish(AxisValues::Date(
                DateValues::nullable(role, values).map_err(crate::native_error)?,
            ));
        }
        if is_instant {
            let values = entries
                .iter()
                .map(|entry| {
                    if entry.is_none() {
                        Ok(None)
                    } else {
                        temporal_instant(entry).map(Some)
                    }
                })
                .collect::<PyResult<Vec<Option<Timestamp>>>>()?;
            return finish(AxisValues::Instant(
                TimeValues::nullable(role, values).map_err(crate::native_error)?,
            ));
        }
        if is_duration {
            let values = entries
                .iter()
                .map(|entry| {
                    if entry.is_none() {
                        Ok(None)
                    } else {
                        temporal_duration(entry).map(Some)
                    }
                })
                .collect::<PyResult<Vec<Option<Duration>>>>()?;
            let _ = TimeZone::utc();
            return finish(AxisValues::Duration(
                DurationValues::nullable(role, DurationUnit::Nanosecond, values)
                    .map_err(crate::native_error)?,
            ));
        }
    }
    Ok(None)
}

/// A NumPy calendar day or week has no wall clock or timezone. Interpret
/// the physical integer only in its declared unit, preserving strides and masks.
fn numpy_dates(value: &Bound<'_, PyAny>, role: &str) -> PyResult<AxisValues> {
    use lichtung_plot::data::{Date, DateValues};
    let dtype = value.getattr("dtype")?;
    let np = PyModule::import(value.py(), "numpy")?;
    let (unit, step): (String, i128) = np.call_method1("datetime_data", (&dtype,))?.extract()?;
    let days = match unit.as_str() {
        "D" => 1,
        "W" => 7,
        _ => return Err(PyTypeError::new_err(format!(
            "{role}: NumPy datetime64[{unit}] is not a day or week date; convert to dates or supply instants with an explicit timezone"
        ))),
    };
    let order: String = dtype.getattr("byteorder")?.extract()?;
    let view = value.call_method1("view", (format!("{order}i8"),))?;
    let (Scratch::I64(ints), 1) = array::numpy(&view)? else {
        return Err(PyTypeError::new_err(format!(
            "{role}: datetime64 array must be 1D"
        )));
    };
    let values = ints
        .into_iter()
        .map(|raw| {
            raw.filter(|&v| v != i64::MIN)
                .map(|count| {
                    let days = i128::from(count)
                        .checked_mul(step)
                        .and_then(|n| n.checked_mul(days))
                        .and_then(|n| i64::try_from(n).ok())
                        .ok_or_else(|| crate::data_error("NumPy datetime64 day overflow"))?;
                    Date::from_days_since_epoch(days).map_err(crate::native_error)
                })
                .transpose()
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(AxisValues::Date(
        DateValues::nullable(role, values).map_err(crate::native_error)?,
    ))
}

pub(super) fn numpy_date_column(
    object: &Bound<'_, PyAny>,
    index: usize,
    role: &str,
) -> PyResult<Option<AxisValues>> {
    if !object.getattr("dtype")?.getattr("kind")?.eq("M")? {
        return Ok(None);
    }
    let column = object.get_item((pyo3::types::PySlice::full(object.py()), index))?;
    numpy_dates(&column, role).map(Some)
}

/// Snapshot one selected table column as its exact temporal axis, retaining
/// its original selector, field identity and row-slot relation.
#[allow(
    clippy::too_many_arguments,
    reason = "converts one selected temporal column together with its exact source relation"
)]
pub(super) fn temporal_selected_scoped(
    py: Python<'_>,
    source: &Source<'_>,
    selected: &Selected,
    role: &str,
    copies: usize,
    expanded: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<AxisValues>> {
    use lichtung_plot::data::CapturedValue;
    let extracted = match source {
        Source::Polars { .. } => {
            if let Some(frame) = roots.source.as_ref() {
                let series = frame
                    .bind(py)
                    .call_method1("to_series", (selected.indices[0],))?;
                try_polars_temporal_series(&series, role)?
            } else {
                None
            }
        }
        Source::Pandas(_) => {
            if let Some(frame) = roots.source.as_ref() {
                let slice_all = pyo3::types::PySlice::new(py, 0, isize::MAX, 1);
                let series = frame
                    .bind(py)
                    .getattr("iloc")?
                    .get_item((slice_all, selected.indices[0]))?;
                try_pandas_temporal_series(&series, role)?
            } else {
                None
            }
        }
        Source::External(table) => table.temporal(selected.indices[0])?,
        Source::Numpy { object, .. } => numpy_date_column(object, selected.indices[0], role)?,
    };
    let Some(axis) = extracted else {
        return Ok(None);
    };
    if axis.len() != source.shape().0 {
        return Err(crate::data_error(
            "selected temporal column changed length during preparation",
        ));
    }
    let (_, origin) = source.capture_selection(selected, roots, aliases)?;
    let field = origin.field(0);
    let repeated = axis.repeat_rows(copies).map_err(crate::native_error)?;
    let retained = repeated
        .retain(origin, copies, field)
        .map_err(crate::native_error)?;
    let retained = if expanded {
        retained.row_scoped()
    } else {
        retained
    };
    Ok(Some(retained))
}

pub(super) fn parse_tz_name(raw: &str) -> PyResult<lichtung_plot::data::TimeZone> {
    use lichtung_plot::data::TimeZone;
    if raw == "UTC" || raw == "Etc/UTC" {
        return Ok(TimeZone::Iana(raw.to_owned()));
    }
    if let Some(rest) = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')) {
        let sign = if raw.starts_with('-') { -1 } else { 1 };
        let parts: Vec<&str> = rest.split(':').collect();
        if (parts.len() == 2 || parts.len() == 3)
            && parts[0].parse::<i32>().is_ok()
            && parts[1].parse::<i32>().is_ok()
        {
            let h = parts[0].parse::<i32>().unwrap_or(0);
            let m = parts[1].parse::<i32>().unwrap_or(0);
            let s = if parts.len() == 3 {
                parts[2].parse::<i32>().unwrap_or(-1)
            } else {
                0
            };
            if (0..24).contains(&h) && (0..60).contains(&m) && (0..60).contains(&s) {
                return TimeZone::fixed_offset(sign * (h * 3600 + m * 60 + s))
                    .map_err(crate::native_error);
            }
        }
    }
    TimeZone::iana(raw).map_err(crate::native_error)
}

#[expect(
    clippy::too_many_lines,
    reason = "converts Polars Date, timezone-aware Datetime and Duration series in one place"
)]
pub(super) fn try_polars_temporal_series(
    series: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<Option<AxisValues>> {
    use lichtung_plot::data::{
        Date, DateValues, Duration, DurationUnit, DurationValues, TimeValues, Timestamp,
    };
    let py = series.py();
    let dtype = series.getattr("dtype")?;
    let pl = PyModule::import(py, "polars")?;
    let name: String = series.getattr("name")?.extract()?;
    let label = if name.is_empty() {
        role.to_owned()
    } else {
        name
    };
    if dtype.eq(pl.getattr("Date")?)? || dtype.is_instance(&pl.getattr("Date")?)? {
        let raw: Vec<Option<i64>> = series
            .call_method0("to_physical")?
            .call_method0("to_list")?
            .extract()?;
        let out = raw
            .into_iter()
            .map(|item| {
                item.map(|days| Date::from_days_since_epoch(days).map_err(crate::native_error))
                    .transpose()
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(Some(AxisValues::Date(
            DateValues::nullable(label, out).map_err(crate::native_error)?,
        )));
    }
    if dtype.is_instance(&pl.getattr("Datetime")?)? {
        let tz = dtype.getattr("time_zone")?;
        if tz.is_none() {
            return Err(PyTypeError::new_err(format!(
                "{role}: Polars Datetime column {label:?} is naive (time_zone=None); attach an explicit timezone or use TimeValues.local"
            )));
        }
        let tz_name: String = tz.extract()?;
        let zone = parse_tz_name(&tz_name)?;
        let unit_str: String = dtype.getattr("time_unit")?.extract()?;
        let mult: i128 = match unit_str.as_str() {
            "ns" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            _ => {
                return Err(PyTypeError::new_err(format!(
                    "{role}: unsupported Polars time_unit {unit_str:?}"
                )));
            }
        };
        let raw: Vec<Option<i64>> = series
            .call_method0("to_physical")?
            .call_method0("to_list")?
            .extract()?;
        let out = raw
            .into_iter()
            .map(|item| {
                item.map(|ticks| {
                    let ns = i128::from(ticks)
                        .checked_mul(mult)
                        .ok_or_else(|| crate::data_error("Polars datetime timestamp overflow"))?;
                    Timestamp::from_unix_ns(ns)
                        .and_then(|ts| ts.with_zone(Some(zone.clone())))
                        .map_err(crate::native_error)
                })
                .transpose()
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(Some(AxisValues::Instant(
            TimeValues::nullable(label, out).map_err(crate::native_error)?,
        )));
    }
    if dtype.is_instance(&pl.getattr("Duration")?)? {
        let unit_str: String = dtype.getattr("time_unit")?.extract()?;
        let (unit, mult): (DurationUnit, i128) = match unit_str.as_str() {
            "ns" => (DurationUnit::Nanosecond, 1),
            "us" => (DurationUnit::Microsecond, 1_000),
            "ms" => (DurationUnit::Millisecond, 1_000_000),
            _ => {
                return Err(PyTypeError::new_err(format!(
                    "{role}: unsupported Polars duration time_unit {unit_str:?}"
                )));
            }
        };
        let raw: Vec<Option<i64>> = series
            .call_method0("to_physical")?
            .call_method0("to_list")?
            .extract()?;
        let out = raw
            .into_iter()
            .map(|item| {
                item.map(|ticks| {
                    i128::from(ticks)
                        .checked_mul(mult)
                        .map(Duration::from_nanos)
                        .ok_or_else(|| crate::data_error("Polars duration overflow"))
                })
                .transpose()
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(Some(AxisValues::Duration(
            DurationValues::nullable(label, unit, out).map_err(crate::native_error)?,
        )));
    }
    Ok(None)
}

pub(super) fn try_pandas_temporal_series(
    series: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<Option<AxisValues>> {
    use crate::values::data::{temporal_duration, temporal_instant};
    use lichtung_plot::data::{DurationUnit, DurationValues, TimeValues};
    let py = series.py();
    let dtype = series.getattr("dtype")?;
    let dtype_str: String = dtype.str()?.extract()?;
    let label = match series.getattr("name") {
        Ok(name) if !name.is_none() => name.str()?.extract::<String>()?,
        _ => role.to_owned(),
    };
    let pd = PyModule::import(py, "pandas")?;
    let api_types = pd.getattr("api")?.getattr("types")?;
    let is_dt_tz: bool = dtype.hasattr("tz")? && !dtype.getattr("tz")?.is_none();
    let is_dt: bool = api_types
        .call_method1("is_datetime64_any_dtype", (&dtype,))?
        .extract()?;
    if is_dt && !is_dt_tz {
        return Err(PyTypeError::new_err(format!(
            "{role}: pandas datetime column {label:?} ({dtype_str}) is naive without timezone; localize with tz_localize or use TimeValues.local"
        )));
    }
    if is_dt_tz {
        let mut out = Vec::with_capacity(series.len()?);
        for item in series.try_iter()? {
            let item = item?;
            let missing: bool = pd.call_method1("isna", (&item,))?.extract()?;
            if missing {
                out.push(None);
            } else {
                out.push(Some(temporal_instant(&item)?));
            }
        }
        return Ok(Some(AxisValues::Instant(
            TimeValues::nullable(label, out).map_err(crate::native_error)?,
        )));
    }
    let is_td: bool = api_types
        .call_method1("is_timedelta64_dtype", (&dtype,))?
        .extract()?;
    if is_td {
        let mut out = Vec::with_capacity(series.len()?);
        for item in series.try_iter()? {
            let item = item?;
            let missing: bool = pd.call_method1("isna", (&item,))?.extract()?;
            if missing {
                out.push(None);
            } else {
                out.push(Some(temporal_duration(&item)?));
            }
        }
        let unit = if dtype_str.contains("[s]") {
            DurationUnit::Second
        } else if dtype_str.contains("[ms]") {
            DurationUnit::Millisecond
        } else if dtype_str.contains("[us]") {
            DurationUnit::Microsecond
        } else {
            DurationUnit::Nanosecond
        };
        return Ok(Some(AxisValues::Duration(
            DurationValues::nullable(label, unit, out).map_err(crate::native_error)?,
        )));
    }
    Ok(None)
}

/// Keep an owned key vector intact: a Plot's string projection is not
/// needed for an independent axis. Other columns use the normal axis binder.
pub(crate) fn direct_axis(value: &Bound<'_, PyAny>) -> PyResult<AxisValues> {
    use crate::values::data::{access::PyAxisValues, PyRawKeyValues};
    if let Ok(keys) = value.cast::<PyRawKeyValues>() {
        return Ok(AxisValues::Keys(keys.get().native.clone()));
    }
    if let Ok(axis) = value.cast::<PyAxisValues>() {
        return Ok(axis.get().native.clone());
    }
    super::channels::reject_dataframe(value, "values")?;
    // Untyped empty vectors historically go through numeric admission.
    // Let AxisInput report a missing domain even with an explicit window.
    bind_axis(
        None,
        value,
        "values",
        Some(Role::Numeric),
        None,
        &mut InputRoots::default(),
        &mut Vec::new(),
    )
}

/// The first profile dimension can also supply a physical axis.
pub(crate) fn direct_profile_axis(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<AxisValues> {
    profile_axis_scoped(
        None,
        value,
        role,
        &mut InputRoots::default(),
        &mut Vec::new(),
    )
}

/// Series and facet labels are grouping keys, never inferred coordinates.
pub(crate) fn direct_group_axis(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<AxisValues> {
    key_axis(
        None,
        value,
        role,
        false,
        &mut InputRoots::default(),
        &mut Vec::new(),
    )
}

fn profile_native_sequence(
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    use crate::values::data::capture_key;
    let entries = super::entries(value, role)?;
    let mut has_non_none = false;
    let mut all_strings = true;
    let mut all_numeric = true;
    for entry in &entries {
        if entry.is_none() {
            continue;
        }
        has_non_none = true;
        if !entry.is_instance_of::<PyString>() {
            all_strings = false;
        }
        let is_num = !entry.is_instance_of::<PyBool>()
            && (entry.is_instance_of::<pyo3::types::PyInt>()
                || entry.is_instance_of::<pyo3::types::PyFloat>());
        if !is_num {
            all_numeric = false;
        }
    }
    if has_non_none && all_numeric {
        let scalar = Scalar::prepare(None, value, Role::Numeric, role, roots, aliases)?;
        return Ok(AxisValues::Numeric(
            scalar.adopt_rows(scalar.numeric(role)?, false),
        ));
    }
    if has_non_none && !all_strings {
        let keys = entries
            .iter()
            .map(|entry| {
                if entry.is_none() {
                    Ok(None)
                } else {
                    capture_key(entry).map(Some)
                }
            })
            .collect::<PyResult<Vec<_>>>()?;
        let raw =
            lichtung_plot::data::RawKeyValues::nullable(role, keys).map_err(crate::native_error)?;
        return Ok(AxisValues::Keys(raw));
    }
    let scalar = Scalar::prepare(None, value, Role::Category, role, roots, aliases)?;
    Ok(AxisValues::Category(
        scalar.adopt_rows(scalar.category(role)?, false),
    ))
}

/// Bind a formal grouping/key column for `DensityProfiles` or `Plot::violin_curves`,
/// preserving native numeric/temporal axis types for `native_scale=True` while keeping
/// exact `RawKey` identities for `RawKeyValues`, mixed Python sequences, booleans,
/// and pandas `object` columns.
pub(super) fn profile_axis_scoped(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    use crate::values::data::{
        access::PyAxisValues, PyCategoryValues, PyNumericValues, PyRawKeyValues,
    };
    if let Ok(keys) = value.cast::<PyRawKeyValues>() {
        return Ok(AxisValues::Keys(keys.get().native.clone()));
    }
    if let Ok(axis) = value.cast::<PyAxisValues>() {
        return Ok(axis.get().native.clone());
    }
    if let Ok(cat) = value.cast::<PyCategoryValues>() {
        return Ok(AxisValues::Category(cat.get().native.clone()));
    }
    if let Ok(num) = value.cast::<PyNumericValues>() {
        return Ok(AxisValues::Numeric(num.get().native.clone()));
    }
    if source.is_none() {
        super::channels::reject_dataframe(value, role)?;
    }
    if let Some(temporal) = try_temporal_axis_scoped(source, value, role, 1, false, roots, aliases)?
    {
        return Ok(temporal);
    }
    if source.is_none() && super::native_sequence(value) {
        return profile_native_sequence(value, role, roots, aliases);
    }
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    if pandas_object_axis(source, selected.as_ref(), value, roots)? {
        let keys = key_values_with_source(value, role, selected, source, roots, aliases)?;
        return match keys {
            KeyValues::Strings(values) => Ok(AxisValues::Category(values)),
            KeyValues::Raw(values) => Ok(AxisValues::Keys(values)),
            _ => Err(PyTypeError::new_err(format!(
                "{role}: unsupported object key representation"
            ))),
        };
    }
    let scalar = Scalar::prepare(source, value, Role::Category, role, roots, aliases)?;
    if let ScalarValues::Imported(scratch) = &scalar.values {
        match scratch {
            Scratch::String(_) => {}
            Scratch::Bool(_) => {
                let col_name = if scalar.name.is_empty() {
                    role
                } else {
                    scalar.name.as_str()
                };
                let raw = scratch
                    .raw_keys(col_name)?
                    .with_source(scalar.source.clone())
                    .map_err(crate::native_error)?;
                return Ok(AxisValues::Keys(raw));
            }
            _ => {
                if matches!(source, Some(Source::External(_)))
                    || (source.is_none()
                        && (super::arrow::is_vector(value)? || super::quantity::is_vector(value)?))
                {
                    scalar.check_axis_precision()?;
                }
                return axis_values(&scalar, role, false, None);
            }
        }
    }
    let polars = matches!(source, Some(Source::Polars { .. }));
    let cat = scalar.adopt_rows(scalar.category_on_route(role, 1, polars)?, false);
    Ok(AxisValues::Category(cat))
}

/// Bind a standalone numeric column for `DensityProfiles` / `BoxSummary`.
pub(crate) fn direct_profile_numeric(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<NumericValues> {
    profile_numeric_scoped(
        None,
        value,
        role,
        &mut InputRoots::default(),
        &mut Vec::new(),
    )
}

/// Bind a formal numeric column for `DensityProfiles` / `BoxSummary` / `Plot::violin_curves`,
/// accepting `NumericValues`, pandas, Polars, NumPy (including non-contiguous slices),
/// Arrow, and Python lists/tuples.
pub(super) fn profile_numeric_scoped(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<NumericValues> {
    if source.is_none() {
        if let Ok(num) = value.cast::<crate::values::data::PyNumericValues>() {
            return Ok(num.get().native.clone());
        }
        super::channels::reject_dataframe(value, role)?;
    }
    let scalar = Scalar::prepare(source, value, Role::Numeric, role, roots, aliases)?;
    Ok(scalar.adopt_rows(scalar.numeric(role)?, false))
}

fn numeric_from_float_keys(keys: &RawKeyValues) -> PyResult<AxisValues> {
    let name = keys.name().to_owned();
    let source = keys.get_source().clone();
    let field = source.field(0);
    let values = keys
        .iter()
        .map(|key| match key {
            None => Ok(None),
            Some(RawKey::Float(value)) => Ok(Some(*value)),
            Some(_) => unreachable!("all keys are floats"),
        })
        .collect::<PyResult<Vec<_>>>()?;
    let mut numeric = NumericValues::nullable(name, values)
        .with_source(source)
        .map_err(crate::native_error)?;
    if let Some((key, name)) = field {
        numeric = numeric.with_field_key(key, name);
    }
    Ok(AxisValues::Numeric(numeric))
}

/// Bind an ordinal axis or discrete group, retaining exact key types.
/// Only bar-matrix category axes infer a coordinate from all-float keys.
pub(super) fn key_axis(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &'static str,
    infer_float_axis: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    use crate::values::data::{
        access::PyAxisValues, PyCategoryValues, PyNumericValues, PyRawKeyValues,
    };
    if let Ok(keys) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        return Ok(AxisValues::Keys(keys.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
        return Ok(AxisValues::Category(values.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyNumericValues>>() {
        return Ok(AxisValues::Numeric(values.native.clone()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyAxisValues>>() {
        return Ok(values.native.clone());
    }
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    if let Some(temporal) = resolved_temporal_axis(
        source.zip(selected.as_ref()),
        value,
        role,
        None,
        roots,
        aliases,
    )? {
        return Ok(temporal);
    }
    let keys = key_values_with_source(value, role, selected, source, roots, aliases)?;
    match keys {
        KeyValues::Strings(values) => Ok(AxisValues::Category(values)),
        KeyValues::Raw(values) => {
            let all_floats = values.iter().flatten().next().is_some()
                && values
                    .iter()
                    .all(|key| matches!(key, None | Some(RawKey::Float(_))));
            if infer_float_axis && all_floats {
                numeric_from_float_keys(&values)
            } else {
                Ok(AxisValues::Keys(values))
            }
        }
        _ => Err(PyTypeError::new_err(format!(
            "{role}: unsupported key representation"
        ))),
    }
}

pub(super) fn axis(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    bind_axis(source, value, role, None, None, roots, aliases)
}

// Classification and projection must use the same resolved column. In
// particular, resolving a selector may call a stateful Python __index__.
fn resolved_temporal_axis(
    binding: Option<(&Source<'_>, &Selected)>,
    value: &Bound<'_, PyAny>,
    role: &str,
    copies: Option<usize>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<AxisValues>> {
    match binding {
        Some((_, selected)) if selected.collection => Err(PyTypeError::new_err(format!(
            "{role} requires one variable, not a collection"
        ))),
        Some((source, selected)) => temporal_selected_scoped(
            value.py(),
            source,
            selected,
            role,
            copies.unwrap_or(1),
            copies.is_some(),
            roots,
            aliases,
        ),
        None => try_temporal_axis_scoped(
            None,
            value,
            role,
            copies.unwrap_or(1),
            copies.is_some(),
            roots,
            aliases,
        ),
    }
}

pub(super) fn bind_axis(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &str,
    untyped: Option<Role>,
    copies: Option<usize>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    // Owned vectors already address expanded slots. Selections and
    // ordinary array values address original rows.
    if copies.is_some() {
        if let Some(axis) = owned_temporal(value) {
            return Ok(axis);
        }
    }
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    let temporal = resolved_temporal_axis(
        source.zip(selected.as_ref()),
        value,
        role,
        copies,
        roots,
        aliases,
    )?;
    if let Some(temporal) = temporal {
        return Ok(temporal);
    }
    let object = pandas_object_axis(source, selected.as_ref(), value, roots)?;
    if let Some(selected) = &selected {
        if let Some(source @ Source::Polars { .. }) = source {
            let column = source.polars_column(selected.indices[0], Role::Category)?;
            if column.dtype() == &DataType::Null {
                return Err(PyTypeError::new_err(format!(
                    "untyped Null {role} is ambiguous; provide a typed variable"
                )));
            }
            let values = Scalar::selected_values(
                source,
                selected,
                array::from_polars(&column, Role::Category)?,
                roots,
                aliases,
            )?;
            return axis_values(&values, role, false, copies);
        }
        let values = Scalar::selected(
            source.expect("selection has a source"),
            selected,
            Role::Category,
            role,
            roots,
            aliases,
        )?;
        if object != pandas_object_axis(source, Some(selected), value, roots)? {
            return Err(crate::data_error(format!(
                "pandas {role} dtype changed during axis admission"
            )));
        }
        if matches!(source, Some(Source::External(_))) {
            values.check_axis_precision()?;
        }
        return axis_values(&values, role, object, copies);
    } else if super::native_sequence(value) {
        let entries = super::entries(value, role)?;
        let kind = match entries.iter().find(|entry| !entry.is_none()) {
            Some(first) if first.is_instance_of::<PyString>() => Role::Category,
            Some(_) => Role::Numeric,
            None => untyped.ok_or_else(|| {
                PyTypeError::new_err(format!(
                    "empty or all-missing {role} is ambiguous; provide a typed variable"
                ))
            })?,
        };
        return axis_values(
            &Scalar::prepare(None, value, kind, role, roots, aliases)?,
            role,
            false,
            copies,
        );
    } else if super::instance(value, "polars", "Series")? {
        return polars_axis(value, role, untyped, copies);
    }
    // Category permits admitted pandas object-string carriers without coercing
    // numeric dtypes. The native ArraySource axis method distinguishes both.
    let values = Scalar::prepare(None, value, Role::Category, role, roots, aliases)?;
    if object != pandas_object_axis(None, None, value, roots)? {
        return Err(crate::data_error(format!(
            "pandas {role} dtype changed during axis admission"
        )));
    }
    if super::arrow::is_vector(value)? || super::quantity::is_vector(value)? {
        values.check_axis_precision()?;
    }
    axis_values(&values, role, object, copies)
}

fn polars_axis(
    value: &Bound<'_, PyAny>,
    role: &str,
    untyped: Option<Role>,
    copies: Option<usize>,
) -> PyResult<AxisValues> {
    let column = super::polars::import_series(value, role)?;
    let kind = if column.dtype() == &DataType::Null {
        untyped.ok_or_else(|| {
            PyTypeError::new_err(format!(
                "untyped Null {role} is ambiguous; provide a typed variable"
            ))
        })?
    } else {
        Role::Category
    };
    let values = Scalar {
        name: column.name().to_string(),
        values: ScalarValues::Imported(array::from_polars(&column, kind)?),
        named: true,
        field: Some(Arc::new((
            RawKey::from(column.name().as_str()),
            column.name().to_string(),
        ))),
        source: DataSourceInfo::direct_fields(
            vec![column.len()],
            Some(vec![RawKey::from(column.name().as_str())]),
        ),
    };
    axis_values(&values, role, false, copies)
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

fn axis_values(
    values: &Scalar,
    role: &str,
    untyped_object: bool,
    copies: Option<usize>,
) -> PyResult<AxisValues> {
    match &values.values {
        ScalarValues::Numeric(values) => return Ok(AxisValues::Numeric(values.clone())),
        ScalarValues::Category(values) => return Ok(AxisValues::Category(values.clone())),
        ScalarValues::Imported(_) => {}
    }
    if untyped_object
        && matches!(&values.values, ScalarValues::Imported(Scratch::String(values)) if values.iter().all(Option::is_none))
    {
        return Err(PyTypeError::new_err(format!(
            "empty or all-missing object {role} is ambiguous; provide a typed variable"
        )));
    }
    let channel = match role {
        "x" => "x",
        "y" => "y",
        _ => "axis",
    };
    let repeat = copies.unwrap_or(1);
    let axis = values.with_nd(|projection| {
        match copies {
            Some(copies) => nd::binding::AxisInput::bind_axis_repeated(
                0usize,
                Some(&projection),
                channel,
                copies,
            ),
            None => nd::binding::AxisInput::bind_axis(0usize, Some(&projection), channel),
        }
        .map_err(super::nd_error)
    })?;
    let axis = match axis {
        AxisValues::Numeric(column) => AxisValues::Numeric(values.retain_numeric(column, repeat)?),
        AxisValues::Category(column) => AxisValues::Category(
            values
                .retain_category(column, repeat)
                .map_err(crate::native_error)?,
        ),
        _ => return Err(PyTypeError::new_err("unsupported coordinate input type")),
    };
    Ok(values.adopt_rows(axis, copies.is_some()))
}

pub(crate) fn discrete_key_layer_column(
    value: &Bound<'_, PyAny>,
    name: &str,
    role: &'static str,
) -> PyResult<CategoryValues> {
    use crate::values::data::PyRawKeyValues;
    if let Ok(raw) = value.cast::<PyRawKeyValues>() {
        let keys = raw.get().native.clone();
        keys.validate_discrete_keys(role)
            .map_err(crate::native_error)?;
        return keys.to_categories().map_err(crate::native_error);
    }
    let mut roots = InputRoots::default();
    let mut aliases = Vec::new();
    let scalar = Scalar::prepare(
        None,
        value,
        Role::DiscreteKey,
        name,
        &mut roots,
        &mut aliases,
    )?;
    let polars = super::instance(value, "polars", "Series")?;
    scalar.discrete_key_on_route(role, 1, polars)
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
