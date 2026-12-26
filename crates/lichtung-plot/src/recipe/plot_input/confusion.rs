//! Retain the original binding mode; re-run validation against replacement inputs.
use super::{
    choice, field, group_record, invalid, BuildInput, Capture, Category, Codec, Encode, Group,
    InlineTable, Item, Numeric, NumericVariables, Result, Value,
};
use crate::{ConfusionAnnotation, ConfusionInput, ConfusionNormalization};

choice!(ConfusionNormalization {None=>"none",True=>"true",Pred=>"pred",All=>"all"});
choice!(ConfusionAnnotation {None=>"none",Count=>"count",Mass=>"mass",Proportion=>"proportion",Both=>"both"});

pub(super) fn read(mut group: Group<'_, '_>, mode: &str) -> Result<BuildInput> {
    let annotation = group
        .fields
        .get("annotation")
        .map(|v| ConfusionAnnotation::decode(v, None))
        .transpose()?;
    let diagonal = field(group.fields, "highlight_diagonal", Some(false))?;
    let by = field(
        group.fields,
        if mode == "proportions" {
            "normalized_by"
        } else {
            "normalize"
        },
        (mode != "proportions").then_some(ConfusionNormalization::None),
    )?;
    let unit = group
        .fields
        .get("mass_unit")
        .map(crate::recipe::units::decode_unit)
        .transpose()?;
    let labels = group.optional("labels", Category)?;
    let pairs = if mode == "predictions" {
        Some((
            group.required("true_labels", Category)?,
            group.required("predicted_labels", Category)?,
            group.optional("weights", Numeric)?,
        ))
    } else {
        None
    };
    let matrix = if pairs.is_none() {
        if labels.is_none() {
            return Err(invalid("supplied confusion matrices require labels"));
        }
        Some(group.required(mode, NumericVariables)?)
    } else {
        None
    };
    let supplied = mode == "proportions";
    if supplied && by == ConfusionNormalization::None {
        return Err(invalid("normalized_by must be true, pred or all"));
    }
    let counts = mode == "counts";
    Ok(Box::new(move |resolver| {
        let labels = labels.map(|v| v.discrete_keys(resolver)).transpose()?;
        let mut input = if let Some((actual, predicted, weights)) = pairs {
            ConfusionInput::records(
                actual.discrete_keys(resolver)?,
                predicted.discrete_keys(resolver)?,
                weights.map(|w| w.numeric(resolver)).transpose()?,
                labels,
            )?
        } else {
            let matrix = matrix.expect("matrix mode");
            let labels = labels.expect("required labels");
            if counts {
                let values = resolver
                    .integer_matrix_2d(&matrix.reference)
                    .map_err(|e| matrix.context(e))?;
                ConfusionInput::counts(labels, values)?
            } else {
                let (values, observed) = resolver
                    .numeric_matrix_2d(&matrix.reference)
                    .map_err(|e| matrix.context(e))?;
                if supplied {
                    if observed.is_some() {
                        return Err(invalid("proportions require plain fractions"));
                    }
                    ConfusionInput::proportions(labels, values, by)?
                } else {
                    if let (Some(a), Some(b)) = (&unit, &observed) {
                        if !a.same_representation(b) {
                            return Err(invalid("mass_unit conflicts with matrix unit"));
                        }
                    }
                    let input = ConfusionInput::mass(labels, values)?;
                    if let Some(unit) = unit.or(observed) {
                        input.mass_unit(unit)?
                    } else {
                        input
                    }
                }
            }
        };
        if !supplied && by != ConfusionNormalization::None {
            input = input.normalized(by)?;
        }
        input.annotation = annotation;
        input.diagonal = diagonal;
        input.check_annotation()?;
        Ok(input.into_input())
    }))
}

pub(super) fn capture(input: &ConfusionInput, context: &mut Capture, path: &str) -> Result<Value> {
    let mut fields = InlineTable::new();
    let r = &input.result;
    let mode = if input.pairs.is_some() {
        "predictions"
    } else if r.counts().is_some() {
        "counts"
    } else if r.mass().is_some() {
        "mass"
    } else {
        "proportions"
    };
    let at = |key: &str| format!("{path}.input.{mode}.{key}");
    if let Some(labels) = &input.domain {
        fields.insert("labels", context.category(labels, "labels", &at("labels"))?);
    }
    if let Some(pairs) = &input.pairs {
        fields.insert(
            "true_labels",
            context.category(&pairs.actual, "true_labels", &at("true_labels"))?,
        );
        fields.insert(
            "predicted_labels",
            context.category(
                &pairs.predicted,
                "predicted_labels",
                &at("predicted_labels"),
            )?,
        );
        if let Some(weights) = &pairs.weights {
            fields.insert(
                "weights",
                context.numeric(weights, "weights", &at("weights"))?,
            );
        }
    } else if let Some(counts) = r.counts() {
        fields.insert(mode, context.integer_matrix_2d(counts, mode, &at(mode))?);
    } else {
        let matrix = r.mass().or(r.proportions()).expect("supplied values");
        fields.insert(mode, context.numeric_matrix_2d(matrix, mode, &at(mode))?);
        if let Some(unit) = r.mass_unit() {
            fields.insert("mass_unit", crate::recipe::units::encode_unit(unit)?);
        }
    }
    if r.normalized_by() != ConfusionNormalization::None {
        fields.insert(
            if mode == "proportions" {
                "normalized_by"
            } else {
                "normalize"
            },
            r.normalized_by().encode(),
        );
    }
    if let Some(annotation) = input.annotation {
        fields.insert("annotation", annotation.encode());
    }
    if input.diagonal {
        fields.insert("highlight_diagonal", true.into());
    }
    Ok(group_record(mode, fields))
}
