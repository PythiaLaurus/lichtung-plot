//! One snapshot per label input. Only a mixed Python sequence needs per-item import.
use lichtung_plot::{
    data::{DataRole, LabelValues, MemberAddress, SourceRows, TextValues},
    elements::PointLabels,
    errors::{Diagnostic, DiagnosticKind, ErrorContext},
    kind, CategoryValues, Error, Text, TextSyntax,
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyString};

use super::{array::Role, columns::Scalar, families, Config, InputRoots, Origin, Prepared};
use crate::{
    native_error,
    values::{
        color_scales::extract_color_any, data::PyTextValues, text_syntax, PyText, PyTextLayout,
    },
};

pub(crate) fn options(
    layout: &Bound<'_, PyAny>,
    color: &Bound<'_, PyAny>,
    alpha: &Bound<'_, PyAny>,
    syntax: &Bound<'_, PyAny>,
    repel: &Bound<'_, PyAny>,
) -> PyResult<PointLabels> {
    let mut options = PointLabels::default();
    if !layout.is_none() {
        options = options.layout(layout.extract::<PyRef<'_, PyTextLayout>>()?.native.clone());
    }
    if !color.is_none() {
        options = options.color(extract_color_any(color)?);
    }
    if !alpha.is_none() {
        options = options
            .alpha(super::alpha_number(alpha)?)
            .map_err(native_error)?;
    }
    if !syntax.is_none() {
        options = options.syntax(text_syntax(&syntax.extract::<String>()?)?);
    }
    if !repel.is_none() {
        options = options.repel(
            repel
                .extract::<PyRef<'_, crate::values::PyLabelRepel>>()?
                .native
                .clone(),
        );
    }
    Ok(options)
}

pub(crate) fn scatter<K: kind::ObservationPoints>(
    config: &Config<K>,
    roots: &InputRoots,
    input: &Bound<'_, PyAny>,
    options: PointLabels,
) -> PyResult<Prepared<K>> {
    let mut staged = roots.stage(input.py())?;
    let mut aliases = Vec::new();
    let values = capture(
        input,
        &options,
        || {
            let x = config.native.data(DataRole::X).map_err(native_error)?;
            let Some(&[len]) = x.info().shape() else {
                return Err(crate::data_error("labels_at requires one observation axis"));
            };
            Ok((len, x.source_rows().cloned()))
        },
        || {
            Scalar::fresh(
                &mut staged,
                input,
                Role::Category,
                "labels_at",
                &mut aliases,
            )?
            .category_on_route(
                "labels_at",
                1,
                matches!(config.origin, Origin::Polars(_)),
            )
        },
    )?;
    let mut config = config.clone();
    config.native = config
        .native
        .labels_at(values, options)
        .map_err(native_error)?;
    Ok(families::finish(config, staged, aliases))
}

pub(super) fn capture(
    input: &Bound<'_, PyAny>,
    options: &PointLabels,
    domain: impl FnOnce() -> PyResult<(usize, Option<SourceRows>)>,
    column: impl FnOnce() -> PyResult<CategoryValues>,
) -> PyResult<LabelValues> {
    if let Ok(values) = input.extract::<PyRef<'_, PyTextValues>>() {
        return Ok(LabelValues::Text(values.native.clone()));
    }
    if !super::native_sequence(input) {
        return column().map(LabelValues::Strings);
    }
    let entries = super::entries(input, "labels_at")?;
    if !entries.iter().any(Bound::is_instance_of::<PyText>) {
        let strings = entries
            .iter()
            .enumerate()
            .map(|(i, item)| item.extract::<Option<String>>().map_err(|_| invalid(i)))
            .collect::<PyResult<Vec<_>>>()?;
        return CategoryValues::nullable("labels", strings)
            .map(LabelValues::Strings)
            .map_err(native_error);
    }

    // A string-only column is parsed by core. A mixed sequence must import just
    // the string entries before handing its typed column to the same validator.
    let mut rows = None;
    if options.get_syntax().is_some() && entries.iter().any(Bound::is_instance_of::<PyString>) {
        let (expected, ids) = domain()?;
        rows = ids;
        let actual = entries.len();
        if expected != actual {
            return Err(native_error(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::ShapeMismatch {
                        expected: vec![expected],
                        actual: vec![actual],
                    },
                    format!("labels_at: expected {expected} labels, got {actual}"),
                )
                .with_context(ErrorContext::new().with_role(DataRole::Labels)),
            )));
        }
    }
    text_values("labels", &entries, options.get_syntax(), rows.as_ref()).map(LabelValues::Text)
}

pub(super) fn text_values(
    name: &str,
    entries: &[Bound<'_, PyAny>],
    syntax: Option<TextSyntax>,
    rows: Option<&SourceRows>,
) -> PyResult<TextValues> {
    let values = entries
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if item.is_none() {
                return Ok(None);
            }
            if let Ok(text) = item.extract::<PyRef<'_, PyText>>() {
                return Ok(Some(text.native.clone()));
            }
            let string = item.extract::<String>().map_err(|_| invalid(i))?;
            match syntax {
                None => Ok(Some(Text::new(string))),
                Some(syntax) => Text::from_markup(string, syntax)
                    .map(Some)
                    .map_err(|error| import_error(error, i, rows)),
            }
        })
        .collect::<PyResult<Vec<_>>>()?;
    TextValues::nullable(name, values).map_err(native_error)
}

fn invalid(index: usize) -> PyErr {
    PyTypeError::new_err(format!("labels_at[{index}] must be str, Text or None"))
}

fn import_error(error: Error, slot: usize, rows: Option<&SourceRows>) -> PyErr {
    let annotate = |d: Diagnostic| {
        let id = rows.and_then(|rows| rows.get(slot));
        let member = id.map_or(MemberAddress::Slot(slot), MemberAddress::RowId);
        let context = d
            .context()
            .clone()
            .with_role(DataRole::Labels)
            .with_member(member);
        let prefix = match id {
            Some(id) => format!("labels_at[{slot}] (row_id {id})"),
            None => format!("labels_at[{slot}]"),
        };
        d.with_context(context).with_prefix(&prefix)
    };
    native_error(match error {
        Error::Data(d) => Error::Data(annotate(d)),
        Error::Render(d) => Error::Render(annotate(d)),
        other => other,
    })
}
