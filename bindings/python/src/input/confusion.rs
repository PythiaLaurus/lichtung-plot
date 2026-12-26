//! Snapshot exact class keys and the active data source once per construction.
use super::{
    array::Role, binding::Source, channels::Booleans, columns::Scalar, families, Config,
    InputRoots, Origin, Prepared,
};
use crate::{
    data_error, native_error,
    values::data::{capture_key, PyNdArray},
};
use lichtung_plot::{
    data::{ArrayValues, ExactInteger, NdArray, RawKey},
    kind, ConfusionAnnotation as Label, ConfusionInput, ConfusionNormalization as Norm, Plot,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

#[derive(Clone, Copy)]
pub(crate) struct ConfusionArgs<'a, 'py> {
    pub(crate) true_labels: &'a Bound<'py, PyAny>,
    pub(crate) predicted_labels: &'a Bound<'py, PyAny>,
    pub(crate) labels: &'a Bound<'py, PyAny>,
    pub(crate) weights: &'a Bound<'py, PyAny>,
    pub(crate) counts: &'a Bound<'py, PyAny>,
    pub(crate) mass: &'a Bound<'py, PyAny>,
    pub(crate) proportions: &'a Bound<'py, PyAny>,
    pub(crate) normalized_by: &'a Bound<'py, PyAny>,
    pub(crate) normalize: &'a Bound<'py, PyAny>,
    pub(crate) annotation: &'a Bound<'py, PyAny>,
    pub(crate) highlight_diagonal: &'a Bound<'py, PyAny>,
    pub(crate) mass_unit: &'a Bound<'py, PyAny>,
}

pub(crate) fn normalization(value: &Bound<'_, PyAny>) -> PyResult<Norm> {
    if value.is_none() {
        return Ok(Norm::None);
    }
    match value.extract::<&str>()? {
        "true" => Ok(Norm::True),
        "pred" => Ok(Norm::Pred),
        "all" => Ok(Norm::All),
        _ => Err(PyTypeError::new_err("expected true, pred, all or None")),
    }
}
pub(crate) fn annotation(value: &Bound<'_, PyAny>) -> PyResult<Option<Label>> {
    if value.is_none() {
        return Ok(None);
    }
    Ok(Some(match value.extract::<&str>()? {
        "none" => Label::None,
        "count" => Label::Count,
        "mass" => Label::Mass,
        "proportion" => Label::Proportion,
        "both" => Label::Both,
        _ => return Err(PyTypeError::new_err("invalid confusion annotation")),
    }))
}

fn integer(value: RawKey) -> PyResult<ExactInteger> {
    if let RawKey::Integer(n) = value {
        Ok(n)
    } else {
        Err(PyTypeError::new_err("counts require exact integers"))
    }
}

type Columns = (
    Vec<super::array::Scratch>,
    lichtung_plot::data::DataSourceInfo,
);
fn table(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: Role,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Option<Columns>> {
    if let Some(source) = source {
        if let Some(selected) = source.resolve(value)? {
            if !selected.collection {
                return Err(PyTypeError::new_err("expected ordered matrix columns"));
            }
            let (_, origin) = source.capture_selection(&selected, roots, aliases)?;
            let columns = selected
                .indices
                .iter()
                .map(|&i| source.numpy_column(i, role))
                .collect::<PyResult<_>>()?;
            return Ok(Some((columns, origin)));
        }
    }
    if super::is_table_source(value)? && !super::instance(value, "numpy", "ndarray")? {
        let table = Source::new(value)?;
        let (rows, width) = table.shape();
        let columns = (0..width)
            .map(|i| table.numpy_column(i, role))
            .collect::<PyResult<_>>()?;
        table.verify()?;
        return Ok(Some((
            columns,
            lichtung_plot::data::DataSourceInfo::direct(vec![rows, width]),
        )));
    }
    Ok(None)
}

fn counts(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<NdArray<ExactInteger, 2>> {
    if let Ok(array) = value.cast::<PyNdArray>() {
        if let ArrayValues::IntegerD2(v) = &array.try_borrow()?.native {
            return Ok(v.clone());
        }
        return Err(PyTypeError::new_err("counts require an integer matrix"));
    }
    if let Some((fields, origin)) = table(source, value, Role::DiscreteKey, roots, aliases)? {
        let columns = fields
            .iter()
            .map(|v| {
                if v.unit().is_some() {
                    return Err(data_error("counts must be unitless"));
                }
                v.raw_keys("counts")
            })
            .collect::<PyResult<Vec<_>>>()?;
        let rows = origin.selected_shape()[0];
        let mut cells = Vec::new();
        for r in 0..rows {
            for c in &columns {
                let key = c
                    .get(r)
                    .flatten()
                    .ok_or_else(|| data_error("missing count"))?;
                cells.push(integer(key.clone())?);
            }
        }
        return NdArray::new([rows, columns.len()], cells)
            .and_then(|v| v.with_array_source(origin))
            .map_err(native_error);
    }
    let mut cells = Vec::new();
    let mut rows = 0;
    let mut width = None;
    for row in value.try_iter()? {
        let start = cells.len();
        for v in row?.try_iter()? {
            cells.push(integer(capture_key(&v?)?)?);
        }
        let len = cells.len() - start;
        if *width.get_or_insert(len) != len {
            return Err(data_error("ragged count matrix"));
        }
        rows += 1;
    }
    NdArray::new([rows, width.unwrap_or(0)], cells).map_err(native_error)
}

type RealMatrix = (NdArray<f64, 2>, Option<lichtung_plot::units::Unit>);
fn real(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<RealMatrix> {
    if let Some((fields, origin)) = table(source, value, Role::Numeric, roots, aliases)? {
        let mut unit: Option<lichtung_plot::units::Unit> = None;
        let mut columns = Vec::new();
        for v in fields {
            v.ensure_precision()?;
            if columns.is_empty() {
                unit = v.unit().cloned();
            } else if !match (&unit, v.unit()) {
                (None, None) => true,
                (Some(a), Some(b)) => a.same_representation(b),
                _ => false,
            } {
                return Err(data_error("matrix units disagree"));
            }
            columns.push(v.numeric()?);
        }
        let rows = origin.selected_shape()[0];
        let cells = (0..rows)
            .flat_map(|r| columns.iter().map(move |c| c[[r, 0]]))
            .collect();
        let matrix = NdArray::nullable([rows, columns.len()], cells)
            .and_then(|v| v.with_array_source(origin))
            .map_err(native_error)?;
        return Ok((matrix, unit));
    }
    Ok((super::interval_matrix(value, "confusion matrix")?, None))
}

fn predictions(a: &ConfusionArgs<'_, '_>) -> PyResult<bool> {
    let supplied = [a.counts, a.mass, a.proportions]
        .iter()
        .filter(|v| !v.is_none())
        .count();
    if (supplied == 0 && (a.true_labels.is_none() || a.predicted_labels.is_none()))
        || (supplied != 0
            && (supplied != 1
                || a.labels.is_none()
                || !a.true_labels.is_none()
                || !a.predicted_labels.is_none()
                || !a.weights.is_none()))
        || a.proportions.is_none() != a.normalized_by.is_none()
        || (!a.proportions.is_none() && !a.normalize.is_none())
        || (a.mass.is_none() && !a.mass_unit.is_none())
    {
        return Err(PyTypeError::new_err("supply paired labels with optional weights or a labeled counts, mass or proportions matrix; only proportions require normalized_by"));
    }
    Ok(supplied == 0)
}

pub(crate) fn confusion_matrix(
    data: Option<&Bound<'_, PyAny>>,
    a: ConfusionArgs<'_, '_>,
) -> PyResult<Prepared<kind::ConfusionMatrix>> {
    let (source, mut roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let pairs = predictions(&a)?;
    let mut key = |v: &Bound<'_, PyAny>, name: &'static str| {
        Scalar::prepare(
            source.as_ref(),
            v,
            Role::DiscreteKey,
            name,
            &mut roots,
            &mut aliases,
        )?
        .discrete_key(name)
    };
    let labels = if a.labels.is_none() {
        None
    } else {
        Some(key(a.labels, "labels")?)
    };
    let input = if pairs {
        let actual = key(a.true_labels, "true_labels")?;
        let predicted = key(a.predicted_labels, "predicted_labels")?;
        let weights = if a.weights.is_none() {
            None
        } else {
            Some(
                Scalar::prepare(
                    source.as_ref(),
                    a.weights,
                    Role::Numeric,
                    "weights",
                    &mut roots,
                    &mut aliases,
                )?
                .numeric("weights")?,
            )
        };
        ConfusionInput::records(actual, predicted, weights, labels)
    } else {
        let labels = labels.expect("validated supplied labels");
        if !a.counts.is_none() {
            ConfusionInput::counts(
                labels,
                counts(source.as_ref(), a.counts, &mut roots, &mut aliases)?,
            )
        } else if !a.mass.is_none() {
            let (values, observed) = real(source.as_ref(), a.mass, &mut roots, &mut aliases)?;
            let unit = if a.mass_unit.is_none() {
                observed
            } else {
                let unit = crate::values::units::extract_unit(a.mass_unit)?;
                if observed.is_some_and(|v| !v.same_representation(&unit)) {
                    return Err(data_error("conflicting mass unit"));
                }
                Some(unit)
            };
            let input = ConfusionInput::mass(labels, values).map_err(native_error)?;
            if let Some(unit) = unit {
                input.mass_unit(unit)
            } else {
                Ok(input)
            }
        } else {
            let (values, unit) = real(source.as_ref(), a.proportions, &mut roots, &mut aliases)?;
            if unit.is_some() {
                return Err(data_error("proportions must be plain fractions"));
            }
            ConfusionInput::proportions(labels, values, normalization(a.normalized_by)?)
        }
    }
    .map_err(native_error)?;
    let mut native = Plot::confusion_matrix(input);
    if !a.normalize.is_none() {
        native = native
            .normalize(normalization(a.normalize)?)
            .map_err(native_error)?;
    }
    native = native
        .annotation(annotation(a.annotation)?)
        .map_err(native_error)?
        .highlight_diagonal(a.highlight_diagonal.extract()?);
    if let Some(source) = source {
        source.verify()?;
    }
    Ok(families::finish(
        Config {
            native,
            origin: Origin::Core,
        },
        roots,
        aliases,
    ))
}

pub(crate) fn mask(
    config: &Config<kind::ConfusionMatrix>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::ConfusionMatrix>> {
    let mut roots = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let mut config = config.clone();
    config.native = if let Ok(table) = value.cast::<super::PyCellValues>() {
        config.native.display_mask(table.get().native.clone())
    } else {
        let mask = if value.is_none() {
            None
        } else if let Ok(v) = value.cast::<crate::values::data::PyBooleanValues>() {
            Some(v.get().native.clone())
        } else {
            let values = Booleans::prepare_for(
                &mut roots,
                value,
                false,
                "display_mask",
                "display_mask",
                &mut aliases,
            )?;
            let k = config.native.confusion_result().labels().len();
            if values.grid_shape().is_some_and(|shape| shape != (k, k)) {
                return Err(data_error("display_mask shape must match the class matrix"));
            }
            Some(values.native()?)
        };
        config.native.display_mask(mask)
    }
    .map_err(native_error)?;
    Ok(families::finish(config, roots, aliases))
}
