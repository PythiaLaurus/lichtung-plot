//! Call-local alpha declarations. Foreign preparation never borrows a plot owner.
//!
//! Native declarations own mapping and selector validation. Adapter metadata
//! supplies the same actual row/cell alignment and generated-field resolution.

use lichtung_plot::{
    self as core,
    data::{DataSourceInfo, DataSourceRef, KeyValues, RawKey, RawKeyValues},
    kind,
    scales::{AlphaEncoding, AlphaValues},
    CategoryValues, NumericValues,
};
use lichtung_plot_ndarray as nd;
use polars_core::prelude::{Column, DataType, IntoColumn, Series};
use pyo3::exceptions::{PyKeyError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyString};

use super::array::{self, Role, Scratch};
use super::binding::{self, Data, Direct, Source};
use super::columns::{self, Scalar, ScalarValues};
use super::families;
use super::selectors::{self, Selection};
use super::{pandas, Config, InputRoots, Origin, Prepared};

type Input<'a, 'py> = &'a Bound<'py, PyAny>;

pub(crate) enum AlphaSourceArgs<'a, 'py> {
    Main,
    Independent(Option<Input<'a, 'py>>),
}

pub(crate) struct AlphaMapArgs<'a, 'py> {
    pub(crate) linear: Input<'a, 'py>,
    pub(crate) log10: Input<'a, 'py>,
    pub(crate) threshold: Input<'a, 'py>,
    pub(crate) continuous: Input<'a, 'py>,
    pub(crate) unset: Input<'a, 'py>,
}

pub(crate) enum AlphaInputArgs<'a, 'py> {
    Raw(Input<'a, 'py>),
    Numeric {
        input: Input<'a, 'py>,
        map: AlphaMapArgs<'a, 'py>,
    },
    Categories {
        input: Input<'a, 'py>,
        mapper: Input<'a, 'py>,
    },
}

pub(crate) enum AlphaRequestArgs<'a, 'py> {
    Row(AlphaInputArgs<'a, 'py>),
    Cells(AlphaInputArgs<'a, 'py>),
    Single(AlphaInputArgs<'a, 'py>),
    SingleMap {
        input: Input<'a, 'py>,
        map: AlphaMapArgs<'a, 'py>,
    },
    SingleCategories {
        input: Input<'a, 'py>,
        mapper: Input<'a, 'py>,
    },
    Keyed {
        source: AlphaSourceArgs<'a, 'py>,
        keys: Input<'a, 'py>,
        input: AlphaInputArgs<'a, 'py>,
    },
    Columns {
        source: AlphaSourceArgs<'a, 'py>,
        column_key: Input<'a, 'py>,
        other_keys: Option<Input<'a, 'py>>,
        input: AlphaInputArgs<'a, 'py>,
    },
}

pub(crate) struct AlphaBinsArgs<'a, 'py> {
    pub(crate) source: AlphaSourceArgs<'a, 'py>,
    pub(crate) lower: Input<'a, 'py>,
    pub(crate) upper: Input<'a, 'py>,
    pub(crate) facets: Option<Input<'a, 'py>>,
    pub(crate) input: AlphaInputArgs<'a, 'py>,
}

pub(crate) fn point_alpha<'py, K: kind::PointAlpha>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: AlphaRequestArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    apply_point(py, config, Call::prepare(py, roots, args, &config.origin)?)
}

pub(crate) fn line_alpha<'py, K: kind::LineAlpha>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: AlphaRequestArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    apply_line(py, config, Call::prepare(py, roots, args, &config.origin)?)
}

pub(crate) fn fill_alpha<'py, K: kind::FillAlpha>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: AlphaRequestArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    apply_fill(py, config, Call::prepare(py, roots, args, &config.origin)?)
}

pub(crate) fn fill_alpha_bins<'py>(
    py: Python<'py>,
    config: &Config<kind::Histogram>,
    roots: &InputRoots,
    args: AlphaBinsArgs<'_, 'py>,
) -> PyResult<Prepared<kind::Histogram>> {
    apply_bins(py, config, Call::prepare_bins(py, roots, args)?)
}

enum NumericFactory<'py> {
    Linear((f64, f64), (f64, f64)),
    Log10((f64, f64), (f64, f64)),
    Threshold(Vec<f64>, Vec<f64>),
    Continuous((f64, f64), Bound<'py, PyAny>),
}

enum Mapping<'py> {
    Raw,
    Numeric(NumericFactory<'py>),
    Categories(Bound<'py, PyAny>),
}

pub(crate) fn materialize_alpha_binding(
    py: Python<'_>,
    binding: &Bound<'_, PyAny>,
) -> PyResult<AlphaEncoding> {
    let scope: String = binding.getattr("scope")?.extract()?;
    let value = binding.getattr("value")?;
    let keys_any = binding.getattr("keys")?;
    let keys = keys_any.cast::<pyo3::types::PyTuple>()?;
    let source_obj = binding.getattr("source")?;
    let unset = py.import("lichtung_plot.data")?.getattr("_UNSET")?;
    let is_unset = source_obj.is(&unset);
    let source = if is_unset || source_obj.is_none() {
        AlphaSourceArgs::Independent(None)
    } else {
        AlphaSourceArgs::Independent(Some(&source_obj))
    };
    let empty_roots = InputRoots::default();
    let fields = Fields::new(py, &empty_roots)?;
    let call = match scope.as_str() {
        "keyed" => {
            if keys.len() != 1 {
                return Err(PyTypeError::new_err(
                    "Alpha.keyed binding expects one keys entry",
                ));
            }
            let key_arg = keys.get_item(0)?;
            let req = Request::parse(
                AlphaRequestArgs::Keyed {
                    source,
                    keys: &key_arg,
                    input: AlphaInputArgs::Raw(&value),
                },
                &fields,
            )?;
            Call::snapshot(py, &empty_roots, req, None)?
        }
        "bins" => {
            if keys.len() != 3 {
                return Err(PyTypeError::new_err(
                    "Alpha.bins binding expects (lower, upper, facets)",
                ));
            }
            let lower = keys.get_item(0)?;
            let upper = keys.get_item(1)?;
            let facets = keys.get_item(2)?;
            let req = Request::bins(
                AlphaBinsArgs {
                    source,
                    lower: &lower,
                    upper: &upper,
                    facets: Some(&facets),
                    input: AlphaInputArgs::Raw(&value),
                },
                &fields,
            )?;
            Call::snapshot(py, &empty_roots, req, None)?
        }
        "columns" => {
            return Err(PyTypeError::new_err(
                "Alpha.columns(...) requires the plot's generated variable dimension; use point_alpha()/line_alpha()/fill_alpha() instead of edit_elements()",
            ));
        }
        other => {
            return Err(PyTypeError::new_err(format!(
                "unsupported Alpha binding scope {other:?}"
            )));
        }
    };
    let variable = call.variable();
    let mut failure = None;
    let enc = match &call.scope {
        Scope::Keyed(k) => AlphaEncoding::keyed(k.native(), variable.mapped(&mut failure)?)
            .map_err(crate::native_error),
        Scope::Bins {
            lower,
            upper,
            facets,
        } => {
            let bounds =
                core::data::Bounds::new(lower.numeric("bin lower")?, upper.numeric("bin upper")?);
            let vals = variable.raw()?;
            AlphaEncoding::bins(bounds, facets.native(), vals).map_err(crate::native_error)
        }
        _ => unreachable!("handled keyed/bins above"),
    };
    if let Some(err) = failure {
        return Err(err);
    }
    enc
}

pub(crate) fn alpha_literal(value: &Bound<'_, PyAny>, role: &str) -> PyResult<f64> {
    columns::literal(value, role)
}

pub(crate) fn alpha_number(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    alpha_literal(value, "alpha coefficient")
}

pub(crate) fn alpha_numbers(value: &Bound<'_, PyAny>, role: &str) -> PyResult<Vec<f64>> {
    crate::values::map_ordered_sequence(value, |item| alpha_literal(item, role))
}

pub(crate) fn pair<'py>(value: &Bound<'py, PyAny>, role: &str) -> PyResult<[Bound<'py, PyAny>; 2]> {
    crate::values::map_ordered_sequence(value, |item| Ok(item.clone()))?
        .try_into()
        .map_err(|_| PyTypeError::new_err(format!("{role} requires exactly two entries")))
}

pub(crate) fn domain(value: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    let [lower, upper] = pair(value, "alpha domain")?;
    Ok((
        alpha_literal(&lower, "alpha domain endpoint")?,
        alpha_literal(&upper, "alpha domain endpoint")?,
    ))
}

pub(crate) fn alpha_range(value: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    let [lower, upper] = pair(value, "alpha coefficient range")?;
    Ok((alpha_number(&lower)?, alpha_number(&upper)?))
}

pub(crate) fn callable<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    if !value.is_callable() {
        return Err(PyTypeError::new_err("alpha mapper must be callable"));
    }
    Ok(value.clone())
}

impl<'py> NumericFactory<'py> {
    fn parse(args: &AlphaMapArgs<'_, 'py>) -> PyResult<Self> {
        let options = [args.linear, args.log10, args.threshold, args.continuous];
        if options.iter().filter(|value| !value.is(args.unset)).count() != 1 {
            return Err(PyTypeError::new_err(
                "supply exactly one of linear, log10, threshold or continuous",
            ));
        }
        if !args.linear.is(args.unset) {
            let [limits, range] = pair(args.linear, "linear alpha mapping")?;
            Ok(Self::Linear(domain(&limits)?, alpha_range(&range)?))
        } else if !args.log10.is(args.unset) {
            let [limits, range] = pair(args.log10, "log10 alpha mapping")?;
            Ok(Self::Log10(domain(&limits)?, alpha_range(&range)?))
        } else if !args.threshold.is(args.unset) {
            let [boundaries, alphas] = pair(args.threshold, "threshold alpha mapping")?;
            Ok(Self::Threshold(
                alpha_numbers(&boundaries, "alpha threshold")?,
                alpha_numbers(&alphas, "alpha coefficient")?,
            ))
        } else {
            let [limits, mapper] = pair(args.continuous, "continuous alpha mapping")?;
            Ok(Self::Continuous(domain(&limits)?, callable(&mapper)?))
        }
    }

    fn apply(
        &self,
        values: NumericValues,
        failure: &mut Option<PyErr>,
    ) -> core::Result<AlphaValues> {
        match self {
            Self::Linear(domain, range) => AlphaValues::linear(values, *domain, *range),
            Self::Log10(domain, range) => AlphaValues::log10(values, *domain, *range),
            Self::Threshold(boundaries, alphas) => {
                AlphaValues::threshold(values, boundaries.iter().copied(), alphas.iter().copied())
            }
            Self::Continuous(domain, mapper) => AlphaValues::continuous(values, *domain, |value| {
                if failure.is_some() {
                    return 0.0;
                }
                callback_alpha(mapper.call1((value,)), failure)
            }),
        }
    }
}

pub(crate) fn callback_alpha(
    result: PyResult<Bound<'_, PyAny>>,
    failure: &mut Option<PyErr>,
) -> f64 {
    match result.and_then(|value| alpha_number(&value)) {
        Ok(value) => value,
        Err(error) => {
            *failure = Some(error);
            0.0
        }
    }
}

fn map_categories(
    mapper: &Bound<'_, PyAny>,
    values: CategoryValues,
    failure: &mut Option<PyErr>,
) -> core::Result<AlphaValues> {
    AlphaValues::categorical(values, |value| {
        if failure.is_some() {
            return 0.0;
        }
        callback_alpha(mapper.call1((value,)), failure)
    })
}

struct InputArgs<'a, 'py> {
    value: Input<'a, 'py>,
    mapping: Mapping<'py>,
}

impl<'a, 'py> InputArgs<'a, 'py> {
    fn parse(args: AlphaInputArgs<'a, 'py>) -> PyResult<Self> {
        let (value, mapping) = match args {
            AlphaInputArgs::Raw(value) => (value, Mapping::Raw),
            AlphaInputArgs::Numeric { input, map } => {
                (input, Mapping::Numeric(NumericFactory::parse(&map)?))
            }
            AlphaInputArgs::Categories { input, mapper } => {
                (input, Mapping::Categories(callable(mapper)?))
            }
        };
        families::required(&[("alpha input", value)])?;
        Ok(Self { value, mapping })
    }
}

struct FieldArg<'py> {
    name: String,
    original: Option<(RawKey, String)>,
    value: Bound<'py, PyAny>,
}
type FieldArgs<'py> = Vec<FieldArg<'py>>;

/// A pinned snapshot of the original owner's registry, never the staged additions.
struct Fields<'py>(Vec<FieldIdentity<'py>>);

struct FieldIdentity<'py> {
    token: String,
    key: Bound<'py, PyAny>,
    original: std::sync::Arc<(RawKey, String)>,
}

impl<'py> Fields<'py> {
    fn new(py: Python<'py>, roots: &InputRoots) -> PyResult<Self> {
        let entries = roots
            .keys
            .as_ref()
            .map(|keys| {
                keys.bind(py)
                    .iter()
                    .map(|(raw, key)| {
                        let raw = raw.extract::<String>()?;
                        let original = roots
                            .field_keys
                            .get(&raw)
                            .expect("registered key metadata")
                            .clone();
                        Ok(FieldIdentity {
                            token: raw,
                            key,
                            original,
                        })
                    })
                    .collect::<PyResult<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        Ok(Self(entries))
    }

    fn field(&self, value: &Bound<'_, PyAny>) -> PyResult<(String, Option<(RawKey, String)>)> {
        if value.is_instance_of::<PyString>() {
            return Ok((value.extract()?, None));
        }
        let Some(Selection::One(query)) = selectors::description(value)? else {
            return Err(PyTypeError::new_err(
                "an alpha semantic field must be a raw string or col[original_key]",
            ));
        };
        let query = query.bind(value.py());
        let mut matched: Option<&FieldIdentity<'_>> = None;
        for field in &self.0 {
            if pandas::same_key(&field.key, query)? {
                if matched.is_some_and(|prior| prior.original.0 != field.original.0) {
                    return Err(PyKeyError::new_err(
                        "the alpha semantic pandas key has more than one bound identity",
                    ));
                }
                matched = Some(field);
            }
        }
        matched
            .map(|field| (field.token.clone(), Some(field.original.as_ref().clone())))
            .ok_or_else(|| PyKeyError::new_err("the alpha semantic pandas key is not bound"))
    }

    fn pairs(&self, value: Option<&Bound<'py, PyAny>>) -> PyResult<FieldArgs<'py>> {
        let Some(value) = value else {
            return Ok(Vec::new());
        };
        super::entries(value, "alpha selector pairs")?
            .iter()
            .map(|value| {
                let [field, input] = pair(value, "alpha selector pair")?;
                let (name, original) = self.field(&field)?;
                Ok(FieldArg {
                    name,
                    original,
                    value: input,
                })
            })
            .collect()
    }
}

enum ScopeArgs<'a, 'py> {
    Row,
    Cells,
    Single,
    Keyed(FieldArgs<'py>),
    Columns {
        column_key: Input<'a, 'py>,
        other_keys: FieldArgs<'py>,
    },
    Bins {
        lower: Input<'a, 'py>,
        upper: Input<'a, 'py>,
        facets: FieldArgs<'py>,
    },
}

struct Request<'a, 'py> {
    source: AlphaSourceArgs<'a, 'py>,
    input: Option<InputArgs<'a, 'py>>,
    scope: ScopeArgs<'a, 'py>,
}

impl<'a, 'py> Request<'a, 'py> {
    fn parse(args: AlphaRequestArgs<'a, 'py>, fields: &Fields<'py>) -> PyResult<Self> {
        match args {
            AlphaRequestArgs::Row(input) => Self::main(input, ScopeArgs::Row),
            AlphaRequestArgs::Cells(input) => Self::main(input, ScopeArgs::Cells),
            AlphaRequestArgs::Single(input) => Self::main(input, ScopeArgs::Single),
            AlphaRequestArgs::SingleMap { input, map } => {
                Self::main(AlphaInputArgs::Numeric { input, map }, ScopeArgs::Single)
            }
            AlphaRequestArgs::SingleCategories { input, mapper } => Self::main(
                AlphaInputArgs::Categories { input, mapper },
                ScopeArgs::Single,
            ),
            AlphaRequestArgs::Keyed {
                source,
                keys,
                input,
            } => {
                let input = InputArgs::parse(input)?;
                Ok(Self {
                    source,
                    input: Some(input),
                    scope: ScopeArgs::Keyed(fields.pairs(Some(keys))?),
                })
            }
            AlphaRequestArgs::Columns {
                source,
                column_key,
                other_keys,
                input,
            } => {
                let input = InputArgs::parse(input)?;
                families::required(&[("column_key", column_key)])?;
                Ok(Self {
                    source,
                    input: Some(input),
                    scope: ScopeArgs::Columns {
                        column_key,
                        other_keys: fields.pairs(other_keys)?,
                    },
                })
            }
        }
    }

    fn main(input: AlphaInputArgs<'a, 'py>, scope: ScopeArgs<'a, 'py>) -> PyResult<Self> {
        Ok(Self {
            source: AlphaSourceArgs::Main,
            input: Some(InputArgs::parse(input)?),
            scope,
        })
    }

    fn bins(args: AlphaBinsArgs<'a, 'py>, fields: &Fields<'py>) -> PyResult<Self> {
        let input = InputArgs::parse(args.input)?;
        families::required(&[("lower", args.lower), ("upper", args.upper)])?;
        Ok(Self {
            source: args.source,
            input: Some(input),
            scope: ScopeArgs::Bins {
                lower: args.lower,
                upper: args.upper,
                facets: fields.pairs(args.facets)?,
            },
        })
    }
}

struct Variable<'py> {
    values: Scalar,
    mapping: Mapping<'py>,
}

fn scalar(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: Role,
    name: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Scalar> {
    if super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "DataFrame")?
    {
        // Scalar alpha roles do not admit collections. Never enter the frozen
        // numeric rectangle transport merely to reject its rank afterwards.
        return Err(PyTypeError::new_err(format!(
            "{name} requires one variable, not a DataFrame",
        )));
    }
    Scalar::prepare(source, value, role, name, roots, aliases)
}

fn numeric_scalar(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    name: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Scalar> {
    let mut values = scalar(source, value, Role::Numeric, name, roots, aliases)?;
    // Ordinary numeric admission only: nulls and present nonfinite values survive
    // unchanged for the native factory/bounds producer. This is not AlphaValues.
    values.admit_numeric()?;
    Ok(values)
}

fn category_scalar(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    name: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Scalar> {
    let mut values = scalar(source, value, Role::Category, name, roots, aliases)?;
    // Decode the ordinary category role without checking alpha selector nulls,
    // lengths, duplicate fields/tuples, schemas or coverage.
    values.admit_category()?;
    Ok(values)
}

impl<'py> Variable<'py> {
    fn prepare(
        args: InputArgs<'_, 'py>,
        source: Option<&Source<'_>>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let values = match &args.mapping {
            Mapping::Raw => numeric_scalar(source, args.value, "Alpha", roots, aliases)?,
            Mapping::Numeric(_) => numeric_scalar(source, args.value, "alpha map", roots, aliases)?,
            Mapping::Categories(_) => {
                category_scalar(source, args.value, "alpha map", roots, aliases)?
            }
        };
        Ok(Self {
            values,
            mapping: args.mapping,
        })
    }

    fn raw(&self) -> PyResult<AlphaValues> {
        AlphaValues::try_from(self.values.numeric("Alpha")?).map_err(crate::native_error)
    }

    fn mapped(&self, failure: &mut Option<PyErr>) -> PyResult<AlphaValues> {
        match &self.mapping {
            Mapping::Numeric(factory) => factory
                .apply(self.values.numeric("alpha map")?, failure)
                .map_err(crate::native_error),
            Mapping::Categories(mapper) => {
                map_categories(mapper, self.values.category("alpha map")?, failure)
                    .map_err(crate::native_error)
            }
            Mapping::Raw => self.raw(),
        }
    }
}

struct Keys(Vec<CategoryValues>);

impl Keys {
    fn prepare(
        args: FieldArgs<'_>,
        source: Option<&Source<'_>>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        args.into_iter()
            .map(|arg| {
                let values = category_scalar(source, &arg.value, "alpha selector", roots, aliases)?
                    .category("alpha selector")?
                    .with_field_name(&arg.name);
                Ok(match arg.original {
                    Some((key, label)) => values.with_field_key(key, label),
                    None => values,
                })
            })
            .collect::<PyResult<Vec<_>>>()
            .map(Self)
    }

    fn native(&self) -> Vec<CategoryValues> {
        self.0.clone()
    }
}

type NamedColumns<'a> = (&'a str, &'a [String], &'a [RawKey]);

/// A named expansion already owns its actual generated field and original
/// column keys. The supplier can only provide the key cells and values.
fn named_column_key(
    columns: NamedColumns<'_>,
    owner: &InputRoots,
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    let (field, generated_tokens, generated_keys) = columns;
    let fields = Fields::new(value.py(), owner)?;
    let (cells, origin) = column_selector_cells(source, value, roots, aliases)?;
    let mut originals = Vec::with_capacity(cells.len());
    let keys = cells
        .into_iter()
        .map(|key| {
            if key.is_none() {
                originals.push(None);
                return Ok(None);
            }
            key.hash()?;
            // Generated keys address the original plot's column domain, even
            // when their selector values come from an independent table.
            // In particular, an unavailable key can only be reused when it
            // is the same captured object, not an equal foreign description.
            let captured = crate::values::data::capture_key(&key)?;
            if let Some(position) = generated_keys.iter().position(|actual| actual == &captured) {
                originals.push(Some(generated_keys[position].clone()));
                return Ok(Some(generated_tokens[position].clone()));
            }
            for known in &fields.0 {
                if let Some(position) = generated_keys
                    .iter()
                    .position(|actual| actual == &known.original.0)
                {
                    if pandas::same_captured_key(&known.key, &key, pandas::KeyMatch::Identity)? {
                        originals.push(Some(generated_keys[position].clone()));
                        return Ok(Some(generated_tokens[position].clone()));
                    }
                }
            }
            let token = binding::registered_key(
                &key,
                roots,
                aliases,
                |other| pandas::same_captured_key(other, &key, pandas::KeyMatch::Identity),
                || Ok(()),
            )?;
            let original = roots
                .field_keys
                .get(&token)
                .expect("registered key identity")
                .0
                .clone();
            originals.push(Some(original));
            Ok(Some(token))
        })
        .collect::<PyResult<Vec<_>>>()?;
    let original = if originals
        .iter()
        .all(|key| matches!(key, None | Some(RawKey::String(_))))
    {
        KeyValues::Strings(
            CategoryValues::nullable(
                field,
                originals.into_iter().map(|key| {
                    key.map(|key| match key {
                        RawKey::String(value) => value,
                        _ => unreachable!("string key"),
                    })
                }),
            )
            .map_err(crate::native_error)?,
        )
    } else {
        KeyValues::Raw(RawKeyValues::nullable(field, originals).map_err(crate::native_error)?)
    };
    CategoryValues::nullable(field, keys)
        .and_then(|keys| keys.with_key_values(original))
        .and_then(|keys| keys.with_source(origin))
        .map_err(crate::native_error)
}

fn column_selector_cells<'py>(
    source: Option<&Source<'py>>,
    value: &Bound<'py, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<(Vec<Bound<'py, PyAny>>, DataSourceInfo)> {
    let selected = source
        .map(|source| source.resolve(value))
        .transpose()?
        .flatten();
    Ok(if let Some(selected) = selected {
        if selected.collection {
            return Err(PyTypeError::new_err("column_key requires one variable"));
        }
        let source = source.expect("selected key variable has a source");
        let index = selected.indices[0];
        let cells = match source {
            Source::Pandas(table) => table.raw_key_column(index)?,
            _ => array::raw_key_cells(value.py(), &source.numpy_column(index, Role::Category)?)?,
        };
        let (_, origin) = source.capture_selection(&selected, roots, aliases)?;
        (cells, origin)
    } else if super::native_sequence(value) {
        let cells = super::entries(value, "column alpha selector")?;
        let origin = DataSourceInfo::direct(vec![cells.len()]);
        (cells, origin)
    } else if super::instance(value, "pandas", "Series")? {
        let cells = pandas::series_keys(value)?;
        let name = value.getattr("name")?;
        let keys = (!name.is_none())
            .then(|| crate::values::data::capture_key(&name))
            .transpose()?
            .map(|key| vec![key]);
        let origin = DataSourceInfo::direct_fields(vec![cells.len()], keys);
        let origin = if name.is_none() {
            origin
        } else {
            origin
                .with_selected_names(vec![name.str()?.extract()?])
                .map_err(crate::native_error)?
        };
        (cells, origin)
    } else {
        let scalar = Scalar::prepare(
            None,
            value,
            Role::Category,
            "column alpha selector",
            roots,
            aliases,
        )?;
        (scalar.raw_key_cells(value.py())?, scalar.source)
    })
}

/// Raw typed cells and their original rank; no IDs or generated keys are resolved
/// here. In particular, a same-product rectangle cannot become a scalar variable.
struct ColumnKey {
    data: Vec<Scratch>,
    names: Vec<String>,
    nulls: Vec<bool>,
    rank: usize,
    origin: DataSourceInfo,
}

impl ColumnKey {
    fn prepare(
        source: Option<&Source<'_>>,
        value: &Bound<'_, PyAny>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if let Some(selected) = source
            .map(|source| source.resolve(value))
            .transpose()?
            .flatten()
        {
            let source = source.expect("a resolved selection has a source");
            let mut data = Vec::new();
            let mut nulls = Vec::new();
            for &index in &selected.indices {
                if matches!(source, Source::Polars { .. }) {
                    let column = source.polars_column(index, Role::Numeric)?;
                    nulls.push(column.dtype() == &DataType::Null);
                    data.push(array::from_polars(&column, Role::Numeric)?);
                } else {
                    nulls.push(false);
                    let role = if matches!(source, Source::Pandas(_)) {
                        Role::Category
                    } else {
                        Role::Numeric
                    };
                    data.push(source.numpy_column(index, role)?);
                }
            }
            let (names, origin) = source.capture_selection(&selected, roots, aliases)?;
            return Ok(Self {
                data,
                names,
                nulls,
                rank: if selected.collection { 2 } else { 1 },
                origin,
            });
        }
        let (role, untyped_null) = native_column_key_role(value)?;
        let mut direct = Direct::new(value, role, "column alpha selector", roots, aliases)?;
        direct.bind_name(value.py(), roots, aliases)?;
        let origin = direct.origin(roots)?;
        let (data, nulls) = match direct.data {
            Data::Nd(values) => (vec![values], vec![untyped_null]),
            Data::NdColumns(values) => {
                let nulls = vec![false; values.len()];
                (values, nulls)
            }
            Data::Polars(columns) => {
                let nulls = columns
                    .iter()
                    .map(|column| column.dtype() == &DataType::Null)
                    .collect();
                let data = columns
                    .iter()
                    .map(|column| array::from_polars(column, Role::Numeric))
                    .collect::<PyResult<Vec<_>>>()?;
                (data, nulls)
            }
        };
        Ok(Self {
            data,
            names: direct.names,
            nulls,
            rank: direct.rank,
            origin,
        })
    }

    fn column(&self) -> PyResult<Column> {
        if self.rank != 1 {
            return Err(PyTypeError::new_err(
                "column_key requires one variable, not a rectangle",
            ));
        }
        let name = &self.names[0];
        if self.nulls[0] {
            Ok(Series::full_null(
                name.as_str().into(),
                self.data[0].shape().0,
                &DataType::Null,
            )
            .into_column())
        } else {
            Ok(self.data[0].columns(std::slice::from_ref(name)).remove(0))
        }
    }
}

fn native_column_key_role(value: &Bound<'_, PyAny>) -> PyResult<(Role, bool)> {
    if !super::native_sequence(value) {
        let role = if super::instance(value, "pandas", "Series")? {
            Role::Category
        } else {
            Role::Ids
        };
        return Ok((role, false));
    }
    let cells = super::entries(value, "column alpha selector")?;
    let first = cells.iter().find(|value| !value.is_none());
    Ok((
        if first.is_some_and(pyo3::types::PyAnyMethods::is_instance_of::<PyString>) {
            Role::Category
        } else if first.is_some_and(pyo3::types::PyAnyMethods::is_instance_of::<PyFloat>) {
            Role::Numeric
        } else {
            Role::Ids
        },
        first.is_none(),
    ))
}

#[expect(
    clippy::large_enum_variant,
    reason = "the short-lived bin request retains two independently captured native scalar bindings"
)]
enum Scope {
    Row,
    Cells,
    Single,
    Keyed(Keys),
    Columns {
        column_key: ColumnKey,
        other_keys: Keys,
    },
    Bins {
        lower: Scalar,
        upper: Scalar,
        facets: Keys,
    },
}

struct Call<'py> {
    roots: InputRoots,
    aliases: Vec<(String, String)>,
    variable: Option<Variable<'py>>,
    scope: Scope,
}

impl<'py> Call<'py> {
    fn prepare<K: kind::Marker>(
        py: Python<'py>,
        roots: &InputRoots,
        args: AlphaRequestArgs<'_, 'py>,
        origin: &Origin<K>,
    ) -> PyResult<Self> {
        let fields = Fields::new(py, roots)?;
        let named_column_field = match origin {
            Origin::Nd(metadata) => metadata.named_generated_columns(),
            Origin::Polars(metadata) => metadata.named_generated_columns(),
            Origin::Core => None,
        };
        Self::snapshot(
            py,
            roots,
            Request::parse(args, &fields)?,
            named_column_field,
        )
    }

    fn prepare_bins(
        py: Python<'py>,
        roots: &InputRoots,
        args: AlphaBinsArgs<'_, 'py>,
    ) -> PyResult<Self> {
        let fields = Fields::new(py, roots)?;
        Self::snapshot(py, roots, Request::bins(args, &fields)?, None)
    }

    fn snapshot(
        py: Python<'py>,
        original: &InputRoots,
        request: Request<'_, 'py>,
        named_column_field: Option<NamedColumns<'_>>,
    ) -> PyResult<Self> {
        let mut roots = original.stage(py)?;
        let mut aliases = Vec::new();
        let independent = matches!(&request.source, AlphaSourceArgs::Independent(_));
        let source = request.source(py, original)?;
        let retained_roots = if independent {
            let retained = roots.stage_capture(py, false)?;
            roots.keys = None;
            roots.field_keys.clear();
            roots.source_ref = source.as_ref().map(|_| DataSourceRef::capture());
            Some(retained)
        } else {
            None
        };
        let variable = request
            .input
            .map(|input| Variable::prepare(input, source.as_ref(), &mut roots, &mut aliases))
            .transpose()?;
        let scope = prepare_scope(
            request.scope,
            source.as_ref(),
            &mut roots,
            &mut aliases,
            named_column_field,
            original,
        )?;
        if let Some(source) = &source {
            source.verify()?;
        }
        // All Source/Table objects, borrowed NumPy views, imported C-data handles
        // and capsules are gone before the caller can enter any Python mapper.
        drop(source);
        let roots = if let Some(mut retained) = retained_roots {
            // Keep the actual native display projection of the independent
            // binding without retaining its foreign table or key registry.
            for (token, field) in roots.field_keys {
                retained.field_keys.entry(token).or_insert(field);
            }
            retained
        } else {
            roots
        };
        Ok(Self {
            roots,
            aliases,
            variable,
            scope,
        })
    }

    fn variable(&self) -> &Variable<'py> {
        self.variable
            .as_ref()
            .expect("a data-bearing alpha scope has an input")
    }

    fn finish<K: kind::Marker>(self, config: Config<K>) -> Prepared<K> {
        families::finish(config, self.roots, self.aliases)
    }
}

fn prepare_scope(
    args: ScopeArgs<'_, '_>,
    source: Option<&Source<'_>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    named_column_field: Option<NamedColumns<'_>>,
    owner: &InputRoots,
) -> PyResult<Scope> {
    Ok(match args {
        ScopeArgs::Row => Scope::Row,
        ScopeArgs::Cells => Scope::Cells,
        ScopeArgs::Single => Scope::Single,
        ScopeArgs::Keyed(keys) => Scope::Keyed(Keys::prepare(keys, source, roots, aliases)?),
        ScopeArgs::Columns {
            column_key,
            other_keys,
        } => {
            let mut keys = Keys::prepare(other_keys, source, roots, aliases)?;
            if let Some(columns) = named_column_field {
                let column = named_column_key(columns, owner, source, column_key, roots, aliases)?;
                keys.0.push(column);
                Scope::Keyed(keys)
            } else {
                Scope::Columns {
                    column_key: ColumnKey::prepare(source, column_key, roots, aliases)?,
                    other_keys: keys,
                }
            }
        }
        ScopeArgs::Bins {
            lower,
            upper,
            facets,
        } => Scope::Bins {
            lower: numeric_scalar(source, lower, "bin lower", roots, aliases)?,
            upper: numeric_scalar(source, upper, "bin upper", roots, aliases)?,
            facets: Keys::prepare(facets, source, roots, aliases)?,
        },
    })
}

impl<'py> Request<'_, 'py> {
    fn source(&self, py: Python<'py>, roots: &InputRoots) -> PyResult<Option<Source<'py>>> {
        match &self.source {
            AlphaSourceArgs::Independent(data) => data
                .filter(|data| !data.is_none())
                .map(Source::new)
                .transpose(),
            AlphaSourceArgs::Main => {
                let lookup = self.needs_lookup()?;
                if lookup {
                    roots
                        .source
                        .as_ref()
                        .map(|source| Source::new(source.bind(py)))
                        .transpose()
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn needs_lookup(&self) -> PyResult<bool> {
        let mut values: Vec<&Bound<'_, PyAny>> = Vec::new();
        if let Some(input) = &self.input {
            values.push(input.value);
        }
        match &self.scope {
            ScopeArgs::Keyed(keys) => values.extend(keys.iter().map(|field| &field.value)),
            ScopeArgs::Columns {
                column_key,
                other_keys,
            } => {
                values.push(column_key);
                values.extend(other_keys.iter().map(|field| &field.value));
            }
            ScopeArgs::Bins {
                lower,
                upper,
                facets,
            } => {
                values.extend([*lower, *upper]);
                values.extend(facets.iter().map(|field| &field.value));
            }
            _ => {}
        }
        for value in values {
            if !binding::direct_container(value)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn no_generated_dimension() -> PyErr {
    super::nd_error(nd::AdapterError::Binding {
        role: "column alpha",
        detail: "no generated variable dimension".to_owned(),
    })
}

// SourceRowsInput deliberately sees the original integer dtype and rank. Its
// native column_key implementation, not this bridge, checks exact IDs and grids.
macro_rules! nd_column_key {
    ($key:expr, |$input:ident| $body:expr) => {{
        let key = $key;
        macro_rules! bind {
            ($values:expr) => {{
                if key.rank == 1 {
                    let $input = $values.column(0);
                    $body
                } else {
                    let $input = $values.view();
                    $body
                }
            }};
        }
        match key.data.as_slice() {
            [Scratch::I8(values)] => bind!(values),
            [Scratch::I16(values)] => bind!(values),
            [Scratch::I32(values)] => bind!(values),
            [Scratch::I64(values)] => bind!(values),
            [Scratch::I128(values)] => bind!(values),
            [Scratch::U8(values)] => bind!(values),
            [Scratch::U16(values)] => bind!(values),
            [Scratch::U32(values)] => bind!(values),
            [Scratch::U64(values)] => bind!(values),
            [Scratch::U128(values)] => bind!(values),
            [Scratch::F32(values)] => bind!(values),
            [Scratch::F64(values)] => bind!(values),
            [Scratch::Bool(values)] => bind!(values),
            [Scratch::String(values)] => bind!(values),
            _ => {
                // A heterogeneous rectangle remains a collection. The original
                // producer rejects selected_columns before attempting ID reads.
                let indices = (0..key.names.len()).collect::<Vec<_>>();
                let $input = indices.as_slice();
                $body
            }
        }
    }};
}

fn generated_key<K: kind::Marker>(config: &Config<K>, key: &ColumnKey) -> PyResult<CategoryValues> {
    let result = match &config.origin {
        Origin::Core => return Err(no_generated_dimension()),
        Origin::Nd(metadata) => nd_column_key!(key, |input| {
            metadata
                .column_alpha_key(None, input)
                .map_err(super::nd_error)
        })?,
        Origin::Polars(metadata) => metadata
            .column_alpha_key(None, &key.column()?)
            .map_err(super::pl_error)?,
    };
    let mut origin = key.origin.clone();
    if let Some(columns) = result.get_source().column_key_source() {
        origin = origin
            .with_column_key_source(columns.indices.clone(), columns.lookup.clone())
            .map_err(crate::native_error)?;
    }
    result.with_source(origin).map_err(crate::native_error)
}

fn encoding<K: kind::Marker>(
    config: &Config<K>,
    call: &Call<'_>,
    failure: &mut Option<PyErr>,
) -> PyResult<AlphaEncoding> {
    let variable = call.variable();
    match &call.scope {
        Scope::Row | Scope::Cells => {
            let values = variable.mapped(failure)?;
            let rows = matches!(&call.scope, Scope::Row)
                && matches!(&variable.values.values, ScalarValues::Imported(_));
            let values = match &config.origin {
                Origin::Core => values,
                Origin::Nd(metadata) => metadata
                    .expand_alpha(values, rows)
                    .map_err(super::nd_error)?,
                Origin::Polars(metadata) => metadata
                    .expand_alpha(values, rows)
                    .map_err(super::pl_error)?,
            };
            Ok(AlphaEncoding::observations(values))
        }
        Scope::Single => {
            AlphaEncoding::single(variable.mapped(failure)?).map_err(crate::native_error)
        }
        Scope::Keyed(keys) => AlphaEncoding::keyed(keys.native(), variable.mapped(failure)?)
            .map_err(crate::native_error),
        Scope::Columns {
            column_key,
            other_keys,
        } => {
            // A mapped callback retains its original exception before the
            // generated-column resolution and other selector validation.
            let mapped = if matches!(&variable.mapping, Mapping::Raw) {
                None
            } else {
                Some(variable.mapped(failure)?)
            };
            let mut keys = other_keys.native();
            keys.push(generated_key(config, column_key)?);
            let values = mapped.map_or_else(|| variable.raw(), Ok)?;
            AlphaEncoding::keyed(keys, values).map_err(crate::native_error)
        }
        Scope::Bins {
            lower,
            upper,
            facets,
        } => {
            let mapped = if matches!(&variable.mapping, Mapping::Raw) {
                None
            } else {
                Some(variable.mapped(failure)?)
            };
            let bounds =
                core::data::Bounds::new(lower.numeric("bin lower")?, upper.numeric("bin upper")?);
            let values = mapped.map_or_else(|| variable.raw(), Ok)?;
            AlphaEncoding::bins(bounds, facets.native(), values).map_err(crate::native_error)
        }
    }
}

macro_rules! alpha_target {
    ($cap:ident, $apply:ident, $method:ident) => {
        fn $apply<K: kind::$cap>(
            _py: Python<'_>,
            config: &Config<K>,
            call: Call<'_>,
        ) -> PyResult<Prepared<K>> {
            let mut failure = None;
            let candidate = encoding(config, &call, &mut failure);
            // Neither a native error nor a reentrant edit replaces the
            // original callback exception.
            if let Some(error) = failure {
                return Err(error);
            }
            let native = config
                .native
                .clone()
                .$method(candidate?)
                .map_err(crate::native_error)?;
            Ok(call.finish(Config {
                native,
                origin: config.origin.clone(),
            }))
        }
    };
}
alpha_target!(PointAlpha, apply_point, point_alpha);
alpha_target!(LineAlpha, apply_line, line_alpha);
alpha_target!(FillAlpha, apply_fill, fill_alpha);

fn apply_bins(
    py: Python<'_>,
    config: &Config<kind::Histogram>,
    call: Call<'_>,
) -> PyResult<Prepared<kind::Histogram>> {
    apply_fill(py, config, call)
}
