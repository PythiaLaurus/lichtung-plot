//! Resolve all start-stage selections through the same original-input inventory
//! used by `Layer::values`. Only a retained vector owns data independently.

use super::{AuthoredLayer, Element, MappingExpression as Expr, MappingInput};
use crate::{
    data::{
        AxisValues, BindingSelector, DataPayload, DataRole, DataValue, InstanceId, RawKey,
        RawKeyValues,
    },
    Error, Result,
};

fn columns(layer: &AuthoredLayer) -> Vec<DataValue> {
    crate::builder::data_access::authored_layer_data(layer, &layer.local_owner(), None)
}

fn select<'a>(input: &MappingInput, columns: &'a [DataValue]) -> Result<&'a DataValue> {
    let mut candidates = columns.iter().filter(|v| {
        let info = v.info();
        match input {
            MappingInput::Role(role) => info.role() == Some(*role),
            MappingInput::Bound(reference) => reference.same_binding(info.reference()),
            MappingInput::Named(name) => info.name() == Some(name.as_str())
                || matches!(v.value(), DataPayload::Category(values) if values.original_name() == name),
            MappingInput::Selector(selector) => match (selector, info.selector()) {
                // Before a source is known, col[i] holds the exact integer.
                // For an array the original selection is a signed index.
                (BindingSelector::Key(RawKey::Integer(key)), Some(BindingSelector::Index(i))) =>
                    key == &crate::data::ExactInteger::from(*i),
                (_, Some(actual)) => actual == selector,
                _ => false,
            },
        }
    });
    let Some(first) = candidates.next() else {
        let message = match input {
            MappingInput::Bound(_) => {
                "mapping start belongs to a different or replaced binding".to_owned()
            }
            MappingInput::Role(role) => format!(
                "mapping start role {} is not bound on this layer",
                role.as_str()
            ),
            MappingInput::Named(name) => {
                format!("mapping start column {name:?} is not a selected column of this layer")
            }
            MappingInput::Selector(selector) => {
                format!("mapping start selector {selector:?} does not match a selected column")
            }
        };
        return Err(Error::Data(message.into()));
    };
    if candidates.next().is_some() {
        return Err(Error::Data(
            "ambiguous mapping start: select one role or its bound reference".into(),
        ));
    }
    Ok(first)
}

/// Select once at scale preparation; drawing individual rows uses the resulting column.
pub(crate) fn resolve_mapping_input(
    layer: &AuthoredLayer,
    input: &MappingInput,
) -> Result<(Option<DataRole>, AxisValues)> {
    let (role, axis) = match input {
        MappingInput::Bound(reference) if reference.direct_axis().is_some() => (
            None,
            reference.direct_axis().expect("retained input").clone(),
        ),
        _ => {
            let columns = columns(layer);
            let value = select(input, &columns)?;
            let axis = if let DataPayload::Integer(weights) = value.value() {
                AxisValues::Keys(RawKeyValues::nullable(
                    "weights",
                    weights
                        .iter()
                        .map(|value| value.map(|v| RawKey::Integer(v.clone()))),
                )?)
            } else {
                value.axis()?
            };
            (value.info().role(), axis)
        }
    };
    let rows = layer.row_count().ok_or_else(|| {
        Error::Data("mapping start requires bound input columns on this layer".into())
    })?;
    if axis.len() != rows {
        return Err(Error::Data(
            format!(
                "mapping start input has length {} but this layer's bound columns have {rows} rows",
                axis.len()
            )
            .into(),
        ));
    }
    Ok((role, axis))
}

pub(crate) fn validate_mapping_input(layer: &AuthoredLayer, input: &MappingInput) -> Result<()> {
    resolve_mapping_input(layer, input).map(|_| ())
}

/// Visit only branches which may contain an original input.
pub(super) fn visit_starts(expression: &mut Expr, visit: &mut impl FnMut(&mut MappingInput)) {
    match expression {
        Expr::Stage {
            start: Some(start), ..
        }
        | Expr::WithAlpha { value: start, .. } => visit_starts(start, visit),
        Expr::Mix { left, right, .. } => {
            visit_starts(left, visit);
            visit_starts(right, visit);
        }
        Expr::Input(input) => visit(input),
        _ => {}
    }
}

pub(super) fn close_start(input: &mut MappingInput, columns: &[DataValue]) {
    if let Ok(column) = select(input, columns) {
        *input = MappingInput::Bound(column.info().reference().clone());
    }
}

impl Element {
    pub(crate) fn visit_direct_inputs(&self, mut visit: impl FnMut(DataValue)) {
        let mut seen = std::collections::HashSet::new();
        for mapping in &self.mappings {
            mapping.expression().visit(&mut |node| {
                let Expr::Input(MappingInput::Bound(reference)) = node else {
                    return;
                };
                if reference.direct_axis().is_none() || !seen.insert(reference.clone()) {
                    return;
                }
                if let Some(value) = reference.direct_value() {
                    visit(value);
                }
            });
        }
    }
}

impl AuthoredLayer {
    // A mounted copy has a new instance ID. Move only references which belong
    // to the copied layer and still have the original binding revision.
    pub(crate) fn refresh_mapping_owner(&mut self) {
        let mut bound = false;
        for element in &self.elements {
            for mapping in &element.mappings {
                mapping.expression().visit(&mut |node| {
                    bound |= matches!(node,Expr::Input(MappingInput::Bound(r)) if r.owner().is_some());
                });
            }
        }
        let original = bound.then(|| columns(self));
        self.id = InstanceId::new();
        let Some(original) = original else { return };
        let fresh = columns(self);
        for element in &mut self.elements {
            for mapping in &mut element.mappings {
                visit_starts(&mut mapping.expression, &mut |input| {
                    let MappingInput::Bound(_) = input else {
                        return;
                    };
                    let Ok(old) = select(input, &original) else {
                        return;
                    };
                    let Some(role) = old.info().role() else {
                        return;
                    };
                    if let Ok(new) = select(&MappingInput::Role(role), &fresh) {
                        *input = MappingInput::Bound(new.info().reference().clone());
                    }
                });
            }
        }
    }
}
