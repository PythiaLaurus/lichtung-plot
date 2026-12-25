//! Pair numeric rectangles without inferring a layout from their flattened length.

use super::{AxisValues, PlotInput};
use crate::{
    data::{
        ArrayValues, BindingGeneration, CapturedValue, DataSourceInfo, GeneratedColumns,
        QuantityValues, RawKey,
    },
    Error, NumericValues, Result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pairing {
    Both,
    SharedX,
    SharedY,
}

fn operand(input: QuantityValues, role: &str) -> Result<NumericValues> {
    match input {
        QuantityValues::Matrix(ArrayValues::F64D2(array)) => {
            let source = array
                .get_source()
                .clone()
                .generated(BindingGeneration::WideExpansion, array.shape().to_vec());
            NumericValues::nullable(role, array.iter().map(Option::<&f64>::copied))
                .with_source(source)
        }
        QuantityValues::Vector(AxisValues::Numeric(values)) => Ok(values),
        _ => Err(Error::Data(
            format!("{role}: expected a numeric rectangle or shared vector").into(),
        )),
    }
}

fn shape(values: &NumericValues, role: &str) -> Result<Option<[usize; 2]>> {
    let source = values.get_source();
    if source.generation() != Some(BindingGeneration::WideExpansion) {
        return Ok(None);
    }
    let [rows, cols] = source.selected_shape() else {
        return Err(Error::Data(format!("{role}: expected a rectangle").into()));
    };
    if *cols == 0 || rows.checked_mul(*cols) != Some(values.len()) {
        return Err(Error::Data(
            format!("{role}: expected a rectangle with at least one column").into(),
        ));
    }
    Ok(Some([*rows, *cols]))
}

fn identities(origin: &DataSourceInfo, width: usize, other: &str) -> Result<GeneratedColumns> {
    let mut policy = GeneratedColumns::default_columns();
    while policy.field == other
        || origin.selected_keys().is_some_and(|keys| {
            keys.iter()
                .any(|k| matches!(k,RawKey::String(s) if *s==policy.field))
        })
    {
        policy.field.push('_');
    }
    policy.local_positions =
        origin.selected_keys().is_none() && origin.selected_indices().is_none();
    policy.verbatim_labels = origin.selected_names().is_some();
    for i in 0..width {
        crate::operation::check()?;
        let key = origin.selected_keys().map_or_else(
            || RawKey::from(origin.selected_indices().map_or(i, |v| v[i])),
            |v| v[i].clone(),
        );
        let token = match &key {
            RawKey::String(s) if !policy.verbatim_labels => s.clone(),
            _ => format!("__lichtung_variable_{i}"),
        };
        crate::data::source::push_source(&mut policy.tokens, token)?;
        crate::data::source::push_source(&mut policy.keys, key)?;
    }
    Ok(policy)
}

impl PlotInput {
    pub(crate) fn paired_shape(&self) -> Option<[usize; 2]> {
        if !matches!(
            self,
            Self::Scatter { cells: true, .. }
                | Self::LinePath {
                    layout: super::series::PathLayout::Columns(_),
                    ..
                }
        ) {
            return None;
        }
        self.wide_primary()?
            .1
            .get_source()
            .selected_shape()
            .try_into()
            .ok()
    }

    pub(crate) fn cell_member(&self, slot: usize) -> Result<Option<crate::elements::MemberKey>> {
        let Some([_, width]) = self.paired_shape() else {
            return Ok(None);
        };
        let (_, values) = self.wide_primary().expect("paired primary");
        let cell = values.vector_source().slot(slot);
        crate::elements::MemberKey::index([cell / width, cell % width]).map(Some)
    }

    pub(crate) fn pair(x: QuantityValues, y: QuantityValues, paths: bool) -> Result<Self> {
        let mut x = operand(x, "x")?;
        let mut y = operand(y, "y")?;
        let (pairing, primary, other) = match (shape(&x, "x")?, shape(&y, "y")?) {
            (Some(a), Some(b)) if a == b => (Pairing::Both, &mut y, x.name()),
            (Some(a), Some(b)) => {
                return Err(Error::Data(
                    format!("expected matching rectangles, got x {a:?} and y {b:?}").into(),
                ))
            }
            (None, Some([rows, cols])) if paths && x.len() == rows => {
                x = x.repeat_rows(cols)?;
                (Pairing::SharedX, &mut y, x.name())
            }
            (Some([rows, cols]), None) if paths && y.len() == rows => {
                y = y.repeat_rows(cols)?;
                (Pairing::SharedY, &mut x, y.name())
            }
            _ => {
                let message = if paths {
                    "line_path columns require matching matrices or one common vector aligned to the matrix rows"
                } else {
                    "scatter cells require two matching matrices"
                };
                return Err(Error::Data(message.into()));
            }
        };
        if primary.get_source().column_generation().is_none() {
            let origin = primary.get_source();
            let policy = identities(origin, origin.selected_shape()[1], other)?;
            *primary = primary
                .clone()
                .with_source(origin.clone().with_column_generation(policy))?;
        }
        Self::paired(x, y, paths, pairing)
    }

    pub(crate) fn paired(
        x: NumericValues,
        y: NumericValues,
        paths: bool,
        pairing: Pairing,
    ) -> Result<Self> {
        let primary = if pairing == Pairing::SharedY { &x } else { &y };
        let shape = primary.get_source().selected_shape();
        if x.len() != y.len()
            || (pairing == Pairing::Both && x.get_source().selected_shape() != shape)
        {
            return Err(Error::Data(
                format!(
                    "incompatible coordinate shapes x {:?}, y {:?}",
                    x.get_source().selected_shape(),
                    y.get_source().selected_shape()
                )
                .into(),
            ));
        }
        if paths {
            let mut group = primary
                .get_source()
                .column_values_for_rows(primary.len() / shape[1])?;
            if let Some(rows) = primary.vector_source().panel() {
                group.bind_panel(rows);
            }
            Ok(Self::LinePath {
                x: x.into(),
                y: y.into(),
                group: Some(group),
                layout: super::series::PathLayout::Columns(pairing),
            })
        } else {
            Ok(Self::Scatter {
                x: x.into(),
                y: y.into(),
                cells: true,
            })
        }
    }
}
