//! Typed caller-computed results through the original standalone producers.

use lichtung_plot::{
    self as core,
    data::{DataSourceInfo, KeyValues, RawKey, RawKeyValues},
    kind,
};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString, PyTuple};

use super::array::{self, Role};
use super::binding::{self, Selected, Source};
use super::columns::{self, Scalar};
use super::families;
use super::{pandas, Config, InputRoots, Prepared};

type Input<'a, 'py> = &'a Bound<'py, PyAny>;

#[derive(Clone, Copy)]
pub(crate) enum ResultSourceArgs<'a, 'py> {
    Main,
    Independent(Option<Input<'a, 'py>>),
}

impl<'a, 'py> ResultSourceArgs<'a, 'py> {
    pub(crate) fn new(data: Input<'a, 'py>, unset: Input<'a, 'py>) -> Self {
        if data.is(unset) {
            Self::Main
        } else {
            Self::Independent((!data.is_none()).then_some(data))
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ResultTargetArgs<'a, 'py> {
    pub(crate) input: Input<'a, 'py>,
    pub(crate) series: Input<'a, 'py>,
    pub(crate) value: Input<'a, 'py>,
}

#[derive(Clone, Copy)]
pub(crate) struct ResultMarksArgs<'a, 'py> {
    pub(crate) marks: Input<'a, 'py>,
    pub(crate) mapping: Input<'a, 'py>,
    pub(crate) mark: Input<'a, 'py>,
}

#[derive(Clone, Copy)]
pub(crate) struct ResultScopeArgs<'a, 'py> {
    pub(crate) facet: Input<'a, 'py>,
    pub(crate) split: Input<'a, 'py>,
    pub(crate) split_row: Input<'a, 'py>,
    pub(crate) split_column: Input<'a, 'py>,
}

#[derive(Clone, Copy)]
pub(crate) struct AttachedArgs<'a, 'py> {
    pub(crate) source: ResultSourceArgs<'a, 'py>,
    pub(crate) target: ResultTargetArgs<'a, 'py>,
    pub(crate) marks: ResultMarksArgs<'a, 'py>,
    pub(crate) scope: ResultScopeArgs<'a, 'py>,
    pub(crate) unset: Input<'a, 'py>,
}

#[derive(Clone, Copy)]
pub(crate) struct PairwiseArgs<'a, 'py> {
    pub(crate) source: ResultSourceArgs<'a, 'py>,
    pub(crate) left: ResultTargetArgs<'a, 'py>,
    pub(crate) right: ResultTargetArgs<'a, 'py>,
    pub(crate) marks: ResultMarksArgs<'a, 'py>,
    pub(crate) scope: ResultScopeArgs<'a, 'py>,
    pub(crate) unset: Input<'a, 'py>,
}

pub(crate) fn significance_attached<'py, K: kind::Significance<core::elements::Attached>>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: AttachedArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    append_attached(py, config, roots, args)
}

pub(crate) fn significance_pairwise<'py, K: kind::Significance<core::elements::Pairwise>>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: PairwiseArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    append_pairwise(py, config, roots, args)
}

// Each of these closed forms is call-local. Ordinary variables remain ordinary;
// only explicit literal branches become native scalar arguments.
enum Target<C> {
    Column(C),
    Series(C, C),
    Literal(core::elements::SignificanceTarget),
}

type Mapping = Vec<(String, core::elements::SignificanceMark)>;

enum Marks<C> {
    Numeric(C),
    Categorical(C, Mapping),
    Literal(core::elements::SignificanceMark),
}

enum Scope<C> {
    Unfaceted,
    Facet(C),
    Grid(C, C),
    Literal(core::layout::FacetCell),
}

fn validate_target(
    args: &ResultTargetArgs<'_, '_>,
    unset: &Bound<'_, PyAny>,
    name: &str,
) -> PyResult<()> {
    let column = !args.input.is(unset);
    let literal = !args.value.is(unset);
    if column == literal {
        return Err(PyTypeError::new_err(format!(
            "supply exactly one of {name} or {name}_value"
        )));
    }
    let series = !args.series.is(unset) && !args.series.is_none();
    if literal && series {
        return Err(PyTypeError::new_err(format!(
            "{name}_series modifies only the {name} column form"
        )));
    }
    families::required(&[(name, if column { args.input } else { args.value })])
}

fn validate_marks(args: &ResultMarksArgs<'_, '_>, unset: &Bound<'_, PyAny>) -> PyResult<()> {
    let column = !args.marks.is(unset);
    let literal = !args.mark.is(unset);
    let mapping = !args.mapping.is(unset);
    if column == literal || (literal && mapping) {
        return Err(PyTypeError::new_err(
            "supply numeric marks, categorical marks with mapping, or literal mark, exclusively",
        ));
    }
    if mapping && args.mapping.is_none() {
        return Err(PyTypeError::new_err("mapping cannot be None"));
    }
    families::required(&[(
        if column { "marks" } else { "mark" },
        if column { args.marks } else { args.mark },
    )])
}

fn target_form<'a, 'py>(
    args: ResultTargetArgs<'a, 'py>,
    unset: &Bound<'py, PyAny>,
) -> PyResult<Target<Input<'a, 'py>>> {
    if !args.value.is(unset) {
        use crate::values::{data::capture_key, significance::PySignificanceTarget};
        use core::elements::SignificanceTarget;
        let target = if let Ok(target) = args.value.extract::<PyRef<'_, PySignificanceTarget>>() {
            target.native.clone()
        } else if let Ok(pair) = args.value.cast::<PyTuple>() {
            if pair.len() != 2 {
                return Err(PyTypeError::new_err("a category/series target requires a pair; use SignificanceTarget.category for a tuple key"));
            }
            SignificanceTarget::category_series(
                capture_key(&pair.get_item(0)?)?,
                capture_key(&pair.get_item(1)?)?,
            )
        } else {
            SignificanceTarget::category(capture_key(args.value)?)
        };
        Ok(Target::Literal(target))
    } else if !args.series.is(unset) && !args.series.is_none() {
        Ok(Target::Series(args.input, args.series))
    } else {
        Ok(Target::Column(args.input))
    }
}

fn literal_mark(value: &Bound<'_, PyAny>) -> PyResult<core::elements::SignificanceMark> {
    use lichtung_plot::elements::SignificanceMark;
    if value.is_instance_of::<PyString>() {
        return match value.extract::<String>()?.as_str() {
            "ns" => Ok(SignificanceMark::NotSignificant),
            "*" => Ok(SignificanceMark::OneStar),
            "**" => Ok(SignificanceMark::TwoStars),
            "***" => Ok(SignificanceMark::ThreeStars),
            "****" => Ok(SignificanceMark::FourStars),
            _ => Err(PyTypeError::new_err(
                "a literal significance mark requires a number or ns/*/**/***/****",
            )),
        };
    }
    // Do not call glyph or check p-range/nonfinite values here, even for unused
    // mapping entries. Those remain native annotation/preflight decisions.
    Ok(SignificanceMark::PValue(columns::literal(
        value,
        "significance mark",
    )?))
}

fn mapping(value: &Bound<'_, PyAny>) -> PyResult<Mapping> {
    // Pin all Python entries before any mark conversion can reenter an owner.
    let pairs = if let Ok(mapping) = value.cast::<PyDict>() {
        mapping.iter().collect::<Vec<_>>()
    } else {
        let entries = if super::native_sequence(value) {
            super::entries(value, "significance mapping")?
        } else {
            let abc = PyModule::import(value.py(), "collections.abc")?;
            if !value.is_instance(&abc.getattr("Mapping")?)? {
                return Err(PyTypeError::new_err(
                    "mapping requires a Mapping or ordered pairs",
                ));
            }
            value
                .call_method0("items")?
                .try_iter()?
                .collect::<PyResult<Vec<_>>>()?
        };
        entries
            .iter()
            .map(|entry| {
                let pair = super::entries(entry, "significance mapping pair")?;
                if pair.len() != 2 {
                    return Err(PyTypeError::new_err(
                        "significance mapping pairs require exactly two entries",
                    ));
                }
                Ok((pair[0].clone(), pair[1].clone()))
            })
            .collect::<PyResult<Vec<_>>>()?
    };
    pairs
        .into_iter()
        .map(|(key, mark)| Ok((key.extract::<String>()?, literal_mark(&mark)?)))
        .collect()
}

fn marks_form<'a, 'py>(
    args: ResultMarksArgs<'a, 'py>,
    unset: &Bound<'py, PyAny>,
) -> PyResult<Marks<Input<'a, 'py>>> {
    if !args.mark.is(unset) {
        Ok(Marks::Literal(literal_mark(args.mark)?))
    } else if !args.mapping.is(unset) {
        Ok(Marks::Categorical(args.marks, mapping(args.mapping)?))
    } else {
        Ok(Marks::Numeric(args.marks))
    }
}

fn scope_form<'a, 'py>(
    args: ResultScopeArgs<'a, 'py>,
    unset: &Bound<'py, PyAny>,
) -> PyResult<Scope<Input<'a, 'py>>> {
    let facet = !args.facet.is(unset);
    let split = !args.split.is(unset);
    let row = !args.split_row.is(unset);
    let column = !args.split_column.is(unset);
    if row != column || usize::from(facet) + usize::from(split) + usize::from(row) > 1 {
        return Err(PyTypeError::new_err(
            "supply facet, split, or split_row and split_column together, exclusively",
        ));
    }
    if facet {
        families::required(&[("facet", args.facet)])?;
        let cell = crate::values::data::access::parse_facet_cell(args.facet)?;
        Ok(Scope::Literal(cell))
    } else if split {
        families::required(&[("split", args.split)])?;
        Ok(Scope::Facet(args.split))
    } else if row {
        families::required(&[
            ("split_row", args.split_row),
            ("split_column", args.split_column),
        ])?;
        Ok(Scope::Grid(args.split_row, args.split_column))
    } else {
        Ok(Scope::Unfaceted)
    }
}

enum LookupSource<'py> {
    Main(Option<Source<'py>>),
    Independent(Option<Source<'py>>),
}

impl<'py> LookupSource<'py> {
    fn source(&self) -> Option<&Source<'py>> {
        match self {
            Self::Main(source) | Self::Independent(source) => source.as_ref(),
        }
    }
}

struct Variable {
    scalar: Scalar,
    role: Role,
    name: &'static str,
}

/// Only call-local foreign lookup and Rust-owned variables. No result field IDs
/// or auxiliary Python roots are published to the owner.
struct Lookup<'py> {
    source: LookupSource<'py>,
    roots: InputRoots,
    aliases: Vec<(String, String)>,
    variables: Vec<Variable>,
    source_polars: Option<bool>,
    direct_polars: bool,
}

impl<'py> Lookup<'py> {
    fn new(py: Python<'py>, args: ResultSourceArgs<'_, 'py>, roots: &InputRoots) -> PyResult<Self> {
        let (source, local_roots, source_polars) = match args {
            ResultSourceArgs::Main => (LookupSource::Main(None), roots.stage(py)?, None),
            ResultSourceArgs::Independent(data) => {
                let (source, roots) = families::context(data)?;
                let polars = source
                    .as_ref()
                    .map(|source| matches!(source, Source::Polars { .. }));
                (LookupSource::Independent(source), roots, polars)
            }
        };
        Ok(Self {
            source,
            roots: local_roots,
            aliases: Vec::new(),
            variables: Vec::new(),
            source_polars,
            direct_polars: false,
        })
    }

    fn select(&mut self, value: &Bound<'py, PyAny>) -> PyResult<Option<Selected>> {
        match &mut self.source {
            LookupSource::Main(slot @ None) => {
                if let Some((source, selected)) = binding::fresh(&self.roots, value)? {
                    self.source_polars = Some(matches!(&source, Source::Polars { .. }));
                    *slot = Some(source);
                    Ok(Some(selected))
                } else {
                    Ok(None)
                }
            }
            LookupSource::Main(Some(source)) | LookupSource::Independent(Some(source)) => {
                source.resolve(value)
            }
            LookupSource::Independent(None) => Ok(None),
        }
    }

    fn scalar(
        &mut self,
        value: &Bound<'py, PyAny>,
        role: Role,
        name: &'static str,
    ) -> PyResult<usize> {
        let selected = if let Some(selected) = self.select(value)? {
            Some(Scalar::selected(
                self.source.source().expect("selected result source"),
                &selected,
                role,
                name,
                &mut self.roots,
                &mut self.aliases,
            )?)
        } else {
            None
        };
        let scalar = if let Some(scalar) = selected {
            scalar
        } else {
            self.direct_polars |= columns::polars_route(None, &[value])?;
            Scalar::prepare(None, value, role, name, &mut self.roots, &mut self.aliases)?
        };
        let slot = self.variables.len();
        self.variables.push(Variable { scalar, role, name });
        Ok(slot)
    }

    fn keys(&mut self, value: &Bound<'py, PyAny>, role: &'static str) -> PyResult<KeyValues> {
        use crate::values::data::{capture_key, PyCategoryValues, PyRawKeyValues};
        if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
            return Ok(values.native.key_values());
        }
        if let Ok(values) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
            return Ok(KeyValues::Raw(values.native.clone()));
        }
        let py = value.py();
        self.direct_polars |= columns::polars_route(None, &[value])?;
        let (cells, name, origin) = if let Some(selected) = self.select(value)? {
            if selected.collection {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires one variable"
                )));
            }
            let source = self.source.source().expect("selected result source");
            let index = selected.indices[0];
            let cells = match source {
                Source::Pandas(table) => table.raw_key_column(index)?,
                _ => array::raw_key_cells(py, &source.numpy_column(index, Role::Category)?)?,
            };
            let (names, origin) =
                source.capture_selection(&selected, &mut self.roots, &mut self.aliases)?;
            let name = origin
                .field(0)
                .map_or_else(|| names[0].clone(), |(_, name)| name);
            (cells, name, origin)
        } else if super::native_sequence(value) {
            let cells = super::entries(value, role)?;
            let origin = DataSourceInfo::direct(vec![cells.len()]);
            (cells, role.to_owned(), origin)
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
            (cells, label, origin)
        } else {
            let scalar = Scalar::prepare(
                None,
                value,
                Role::Category,
                role,
                &mut self.roots,
                &mut self.aliases,
            )?;
            let name = scalar
                .field
                .as_deref()
                .map_or_else(|| scalar.name.clone(), |(_, label)| label.clone());
            (
                array::raw_key_cells(py, &scalar.values)?,
                name,
                scalar.source,
            )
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
            Ok(KeyValues::Strings(
                core::CategoryValues::nullable(
                    name,
                    keys.into_iter().map(|key| {
                        key.map(|key| match key {
                            RawKey::String(value) => value,
                            _ => unreachable!("string key"),
                        })
                    }),
                )
                .and_then(|values| values.with_source(origin))
                .map_err(crate::native_error)?,
            ))
        } else {
            Ok(KeyValues::Raw(
                RawKeyValues::nullable(name, keys)
                    .and_then(|values| values.with_source(origin))
                    .map_err(crate::native_error)?,
            ))
        }
    }

    fn polars(&self) -> bool {
        self.source_polars.unwrap_or(self.direct_polars)
    }

    fn verify(&self) -> PyResult<()> {
        if let LookupSource::Main(Some(source)) | LookupSource::Independent(Some(source)) =
            &self.source
        {
            source.verify()?;
        }
        Ok(())
    }

    fn category(&self, slot: usize) -> PyResult<core::CategoryValues> {
        let variable = &self.variables[slot];
        debug_assert!(matches!(variable.role, Role::Category));
        variable
            .scalar
            .category_on_route(variable.name, 1, self.polars())
    }

    fn numeric(&self, slot: usize) -> PyResult<core::NumericValues> {
        let variable = &self.variables[slot];
        debug_assert!(matches!(variable.role, Role::Numeric));
        variable
            .scalar
            .numeric_on_route(variable.name, 1, self.polars())
    }
}

fn prepare_scope<'py>(
    scope: Scope<Input<'_, 'py>>,
    lookup: &mut Lookup<'py>,
) -> PyResult<Scope<KeyValues>> {
    Ok(match scope {
        Scope::Unfaceted => Scope::Unfaceted,
        Scope::Facet(facet) => Scope::Facet(lookup.keys(facet, "significance facet")?),
        Scope::Grid(row, column) => Scope::Grid(
            lookup.keys(row, "significance facet row")?,
            lookup.keys(column, "significance facet column")?,
        ),
        Scope::Literal(facet) => Scope::Literal(facet),
    })
}

fn prepare_target<'py>(
    target: Target<Input<'_, 'py>>,
    lookup: &mut Lookup<'py>,
) -> PyResult<Target<KeyValues>> {
    Ok(match target {
        Target::Column(category) => Target::Column(lookup.keys(category, "significance target")?),
        Target::Series(category, series) => Target::Series(
            lookup.keys(category, "significance category")?,
            lookup.keys(series, "significance series")?,
        ),
        Target::Literal(target) => Target::Literal(target),
    })
}

fn prepare_marks<'py>(
    marks: Marks<Input<'_, 'py>>,
    lookup: &mut Lookup<'py>,
) -> PyResult<Marks<usize>> {
    Ok(match marks {
        Marks::Numeric(values) => {
            Marks::Numeric(lookup.scalar(values, Role::Numeric, "significance p-values")?)
        }
        Marks::Categorical(values, mapping) => Marks::Categorical(
            lookup.scalar(values, Role::Category, "significance marks")?,
            mapping,
        ),
        Marks::Literal(mark) => Marks::Literal(mark),
    })
}

fn native_target(target: Target<KeyValues>) -> core::elements::SignificanceTargetInput {
    use core::elements::SignificanceTargetInput as Input;
    match target {
        Target::Column(values) => Input::Column(values),
        Target::Series(category, series) => Input::CategorySeries(category, series),
        Target::Literal(target) => Input::Fixed(target),
    }
}

fn native_marks(
    lookup: &Lookup<'_>,
    marks: &Marks<usize>,
) -> PyResult<core::elements::SignificanceMarkInput> {
    use core::elements::SignificanceMarkInput as Input;
    Ok(match marks {
        Marks::Numeric(slot) => Input::PValues(lookup.numeric(*slot)?),
        Marks::Categorical(slot, mapping) => Input::Categories {
            values: lookup.category(*slot)?,
            mapping: mapping.clone().into(),
        },
        Marks::Literal(mark) => Input::Fixed(*mark),
    })
}

fn native_scope(scope: Scope<KeyValues>) -> core::elements::SignificanceFacetInput {
    use core::{elements::SignificanceFacetInput as Input, layout::FacetBinding};
    match scope {
        Scope::Unfaceted => Input::Unfaceted,
        Scope::Literal(facet) => Input::Fixed(facet),
        Scope::Facet(values) => Input::Split(FacetBinding::Wrap(values)),
        Scope::Grid(row, column) => Input::Split(FacetBinding::Grid { row, column }),
    }
}

fn attached_results(
    lookup: &Lookup<'_>,
    target: Target<KeyValues>,
    marks: &Marks<usize>,
    scope: Scope<KeyValues>,
) -> PyResult<Vec<core::elements::Significance<core::elements::Attached>>> {
    let facets = native_scope(scope);
    let target = native_target(target);
    let marks = native_marks(lookup, marks)?;
    core::elements::significance_attached(target, marks, facets).map_err(crate::native_error)
}

fn pairwise_results(
    lookup: &Lookup<'_>,
    left: Target<KeyValues>,
    right: Target<KeyValues>,
    marks: &Marks<usize>,
    scope: Scope<KeyValues>,
) -> PyResult<Vec<core::elements::Significance<core::elements::Pairwise>>> {
    let facets = native_scope(scope);
    let left = native_target(left);
    let right = native_target(right);
    let marks = native_marks(lookup, marks)?;
    core::elements::significance_pairwise(left, right, marks, facets).map_err(crate::native_error)
}

fn append_attached<'py, K: kind::Significance<core::elements::Attached>>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: AttachedArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    // Finish the entire presence decision before parsing a Mapping or opening
    // either lookup context; malformed later fields cannot trigger an earlier
    // result-column lookup.
    validate_target(&args.target, args.unset, "target")?;
    validate_marks(&args.marks, args.unset)?;
    let scope = scope_form(args.scope, args.unset)?;
    let target = target_form(args.target, args.unset)?;
    let marks = marks_form(args.marks, args.unset)?;
    let mut lookup = Lookup::new(py, args.source, roots)?;
    let scope = prepare_scope(scope, &mut lookup)?;
    let target = prepare_target(target, &mut lookup)?;
    let marks = prepare_marks(marks, &mut lookup)?;
    lookup.verify()?;
    // Original producers bind facet(s), then target, marks and result count.
    let values = attached_results(&lookup, target, &marks, scope)?;
    Ok(Prepared {
        config: config
            .clone()
            .map_native(|native| native.significance(values)),
        roots: roots.clone_ref(py),
    })
}

fn append_pairwise<'py, K: kind::Significance<core::elements::Pairwise>>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: PairwiseArgs<'_, 'py>,
) -> PyResult<Prepared<K>> {
    validate_target(&args.left, args.unset, "left")?;
    validate_target(&args.right, args.unset, "right")?;
    validate_marks(&args.marks, args.unset)?;
    let scope = scope_form(args.scope, args.unset)?;
    let left = target_form(args.left, args.unset)?;
    let right = target_form(args.right, args.unset)?;
    let marks = marks_form(args.marks, args.unset)?;
    let mut lookup = Lookup::new(py, args.source, roots)?;
    let scope = prepare_scope(scope, &mut lookup)?;
    let left = prepare_target(left, &mut lookup)?;
    let right = prepare_target(right, &mut lookup)?;
    let marks = prepare_marks(marks, &mut lookup)?;
    lookup.verify()?;
    // No target materialization/broadcasting or scientific preflight here.
    let values = pairwise_results(&lookup, left, right, &marks, scope)?;
    // All call-local sources, registries, foreign-backed imports and native
    // source projections die on return, outside the caller's paired commit.
    Ok(Prepared {
        config: config
            .clone()
            .map_native(|native| native.significance(values)),
        roots: roots.clone_ref(py),
    })
}
