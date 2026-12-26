//! The actual native wide and generated-position input modes are recoverable
//! from their captured source rules, never from the number of flattened slots.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    data::{AxisValues, BindingGeneration, GeneratedColumns},
    input::{PlotInput, RaincloudInput},
    recipe::{
        capture::{group_record, with_scope, Capture},
        codec::{field, invalid, Encode},
        declaration::{BindingValueType, Group},
        resolve::ValueScope,
    },
    spec::PlotKind,
    NumericValues, Result,
};

use super::BuildInput;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CollectionMode {
    Wide,
    Indexed,
    ColumnSamples,
    Paired,
    Grid,
}

pub(crate) fn mode(input: &Item, kind: PlotKind) -> Option<CollectionMode> {
    if kind == PlotKind::Heatmap && input.get("grid").is_some() {
        Some(CollectionMode::Grid)
    } else if (kind == PlotKind::LinePath && input.get("columns").is_some())
        || (kind == PlotKind::Scatter && input.get("cells").is_some())
    {
        Some(CollectionMode::Paired)
    } else if input.get("wide").is_some() {
        Some(CollectionMode::Wide)
    } else if input.get("indexed").is_some() {
        Some(CollectionMode::Indexed)
    } else if matches!(
        kind,
        PlotKind::Boxplot | PlotKind::Boxenplot | PlotKind::Violin | PlotKind::Raincloud
    ) && input.get("columns").is_some()
    {
        Some(CollectionMode::ColumnSamples)
    } else {
        None
    }
}

pub(super) fn read(mut group: Group<'_, '_>, kind: PlotKind, mode: &str) -> Result<BuildInput> {
    if (kind == PlotKind::LinePath && mode == "columns")
        || (kind == PlotKind::Scatter && mode == "cells")
    {
        return read_pair(group, kind == PlotKind::LinePath);
    }
    if kind == PlotKind::Heatmap {
        return read_grid(group);
    }
    let xy = matches!(kind, PlotKind::Line | PlotKind::Scatter);
    let values_role = if xy {
        "y"
    } else if kind == PlotKind::Raincloud {
        "values"
    } else {
        "value"
    };
    let has_first = mode == "wide";
    let identity = field(
        group.fields,
        "column_identity",
        Some(GeneratedColumns::default_columns()),
    )?;
    let values = group.required(values_role, BindingValueType::NumericVariables)?;
    if xy {
        let (x, x_type, x_unit) = if has_first {
            let x_type = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let binding_type = super::axis_binding_type(&x_type, false)?;
            let x_unit = super::read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            (
                Some(group.required_rows("x", binding_type)?),
                x_type,
                x_unit,
            )
        } else {
            (
                None,
                "numeric".to_owned(),
                crate::data::DurationUnit::Nanosecond,
            )
        };
        return Ok(Box::new(move |resolver| {
            let y = values.primary_rectangle(resolver, "y", Some(identity))?;
            let x = if let Some(x) = x {
                super::resolve_axis(&x, &x_type, x_unit, resolver)?
            } else {
                AxisValues::Numeric(resolver.row_positions()?)
            };
            Ok(if kind == PlotKind::Line {
                PlotInput::Line {
                    x,
                    y: AxisValues::Numeric(y),
                }
            } else {
                PlotInput::Scatter {
                    cells: false,
                    x,
                    y: AxisValues::Numeric(y),
                }
            })
        }));
    }
    let category = has_first
        .then(|| super::Position::read(&mut group, true))
        .transpose()?;
    Ok(Box::new(move |resolver| {
        let value = values.primary_rectangle(resolver, "value", Some(identity))?;
        let category = if let Some(category) = category {
            category.resolve(resolver)?
        } else {
            AxisValues::Category(resolver.generated_categories()?)
        };
        Ok(match kind {
            PlotKind::Boxplot => PlotInput::Boxplot {
                sets: None,
                category: crate::input::Positions::new(category),
                value,
            },
            PlotKind::Boxenplot => PlotInput::Boxenplot {
                category: crate::input::Positions::new(category),
                value,
            },
            PlotKind::Violin => PlotInput::Violin {
                sets: None,
                category: crate::input::Positions::new(category),
                value,
            },
            PlotKind::Raincloud => PlotInput::Raincloud {
                input: RaincloudInput::samples(category, value),
            },
            _ => unreachable!("actual column distribution family"),
        })
    }))
}

fn actual_wide(values: &NumericValues) -> bool {
    values.get_source().generation() == Some(BindingGeneration::WideExpansion)
}

fn explicit_records(mut value: Value) -> Value {
    if !value
        .as_inline_table()
        .is_some_and(|fields| fields.contains_key("scope"))
    {
        value = with_scope(value, Some(ValueScope::Records));
    }
    value
}

fn insert_identity(fields: &mut InlineTable, values: &NumericValues) -> Result<()> {
    let identity = values
        .get_source()
        .column_generation()
        .ok_or_else(|| invalid("wide input lacks its actual generated-column identity policy"))?;
    fields.insert("column_identity", identity.encode());
    Ok(())
}

fn capture_xy(
    x: &AxisValues,
    y: &NumericValues,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let indexed_x = match x {
        AxisValues::Numeric(xn)
            if xn.get_source().generation() == Some(BindingGeneration::RowPosition) =>
        {
            Some(xn)
        }
        _ => None,
    };
    let mode = if indexed_x.is_some() {
        "indexed"
    } else {
        "wide"
    };
    let prefix = format!("{path}.input.{mode}");
    let mut fields = InlineTable::new();
    fields.insert(
        "y",
        context.primary_rectangle(y, "y", &format!("{prefix}.y"))?,
    );
    insert_identity(&mut fields, y)?;
    if let Some(x) = indexed_x {
        let x_source = x.get_source();
        let y_source = y.get_source();
        if x_source.reference() != y_source.reference()
            || x_source.selector() != y_source.selector()
            || x_source.selected_shape() != y_source.selected_shape()
        {
            return Err(invalid(
                "generated row positions belong to another collection",
            ));
        }
        let [rows, columns] = y_source.selected_shape() else {
            return Err(invalid("indexed coordinates require a rectangle"));
        };
        let projection = x.vector_source();
        if rows.checked_mul(*columns) != Some(x.len())
            || !(projection.row_repetition() == Some(*columns)
                || (*columns == 1 && projection.is_identity()))
        {
            return Err(invalid(
                "indexed coordinates must retain the complete row projection",
            ));
        }
    } else {
        if matches!(x, AxisValues::Category(_)) {
            return Err(invalid(format!(
                "{prefix}.x: wide Scatter/Line does not accept categorical x"
            )));
        }
        super::capture_axis_at(
            x,
            "x",
            "x_type",
            &format!("{prefix}.x"),
            &mut fields,
            context,
        )?;
        if let Some(slot) = fields.get_mut("x") {
            let updated = explicit_records(slot.clone());
            *slot = updated;
        }
    }
    Ok(group_record(mode, fields))
}

fn capture_distribution(
    category: &crate::input::Positions,
    values: &NumericValues,
    role: &str,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let generated = category
        .values()
        .as_category()
        .is_some_and(|v| v.get_source().generation() == Some(BindingGeneration::ColumnNames));
    let mode = if generated { "columns" } else { "wide" };
    let prefix = format!("{path}.input.{mode}");
    let mut fields = InlineTable::new();
    fields.insert(
        role,
        context.primary_rectangle(values, role, &format!("{prefix}.{role}"))?,
    );
    insert_identity(&mut fields, values)?;
    if generated {
        // Verify that the constructor-owned category generation belongs to
        // this same declaration even though the mode already implies it.
        context.category(
            category.groups(false)?,
            "category",
            &format!("{prefix}.category"),
        )?;
    } else {
        super::position::capture(category, &prefix, &mut fields, context)?;
        if let Some(slot) = fields.get_mut("category") {
            *slot = explicit_records(slot.clone());
        }
    }
    Ok(group_record(mode, fields))
}

pub(super) fn capture(
    input: &PlotInput,
    context: &mut Capture,
    path: &str,
) -> Result<Option<Value>> {
    if let Some(fill) = input.grid_primary()? {
        let mut fields = InlineTable::new();
        fields.insert(
            "fill",
            context.primary_rectangle(fill, "fill", &format!("{path}.input.grid.fill"))?,
        );
        return Ok(Some(group_record("grid", fields)));
    }
    match input {
        PlotInput::LinePath {
            x: AxisValues::Numeric(x),
            y: AxisValues::Numeric(y),
            layout: crate::input::series::PathLayout::Columns(pairing),
            ..
        } => capture_pair(x, y, "columns", *pairing, context, path).map(Some),
        PlotInput::Scatter {
            x: AxisValues::Numeric(x),
            y: AxisValues::Numeric(y),
            cells: true,
        } => capture_pair(
            x,
            y,
            "cells",
            crate::input::paired::Pairing::Both,
            context,
            path,
        )
        .map(Some),
        PlotInput::Scatter {
            cells: false,
            x,
            y: AxisValues::Numeric(y),
        }
        | PlotInput::Line {
            x,
            y: AxisValues::Numeric(y),
        } if actual_wide(y) => capture_xy(x, y, context, path).map(Some),
        PlotInput::Boxplot {
            category, value, ..
        }
        | PlotInput::Violin {
            category, value, ..
        } if actual_wide(value) => {
            capture_distribution(category, value, "value", context, path).map(Some)
        }
        PlotInput::Raincloud { input } => {
            if let Some((category, values)) = input
                .samples_input()
                .filter(|(_, values)| actual_wide(values))
            {
                return capture_distribution(category, values, "values", context, path).map(Some);
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn read_pair(mut group: Group<'_, '_>, paths: bool) -> Result<BuildInput> {
    use crate::input::paired::Pairing;
    let shared = |key| {
        group
            .fields
            .get(key)
            .and_then(|item| item.get("scope"))
            .and_then(Item::as_str)
            == Some("rows")
    };
    let pairing = match (shared("x"), shared("y")) {
        (true, false) if paths => Pairing::SharedX,
        (false, true) if paths => Pairing::SharedY,
        (false, false) => Pairing::Both,
        _ => return Err(invalid("only paths accept a single shared row vector")),
    };
    let identity = field(
        group.fields,
        "column_identity",
        Some(GeneratedColumns::default_columns()),
    )?;
    let role = |is_vector| {
        if is_vector {
            BindingValueType::Numeric
        } else {
            BindingValueType::NumericVariables
        }
    };
    let x = group.required("x", role(pairing == Pairing::SharedX))?;
    let y = group.required("y", role(pairing == Pairing::SharedY))?;
    Ok(Box::new(move |r| {
        let (x, y) = match pairing {
            Pairing::SharedY => (x.primary_rectangle(r, "x", Some(identity))?, y.numeric(r)?),
            Pairing::SharedX => {
                let y = y.primary_rectangle(r, "y", Some(identity))?;
                (x.numeric(r)?, y)
            }
            Pairing::Both => {
                let mut x =
                    x.primary_rectangle(r, "x", Some(GeneratedColumns::default_columns()))?;
                let y = y.primary_rectangle(r, "y", Some(identity))?;
                // Two separately projected rectangles still describe the same
                // observations. Keep their original field slots independent.
                if let (Some(a), Some(b)) = (x.vector_source().panel(), y.vector_source().panel()) {
                    if a.slots != b.slots {
                        return Err(invalid("paired coordinates must project the same cells"));
                    }
                    x.bind_panel(b);
                }
                (x, y)
            }
        };
        PlotInput::paired(x, y, paths, pairing)
    }))
}

fn capture_pair(
    x: &NumericValues,
    y: &NumericValues,
    mode: &str,
    pairing: crate::input::paired::Pairing,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    use crate::input::paired::Pairing;
    let mut fields = InlineTable::new();
    let prefix = format!("{path}.input.{mode}");
    let (base, primary, other, second) = if pairing == Pairing::SharedY {
        ("x", x, "y", y)
    } else {
        ("y", y, "x", x)
    };
    if pairing == Pairing::Both {
        fields.insert(
            other,
            context.primary_rectangle(second, other, &format!("{prefix}.{other}"))?,
        );
    }
    fields.insert(
        base,
        context.primary_rectangle(primary, base, &format!("{prefix}.{base}"))?,
    );
    insert_identity(&mut fields, primary)?;
    if pairing != Pairing::Both {
        let vector = context.numeric(second, other, &format!("{prefix}.{other}"))?;
        fields.insert(other, with_scope(vector, Some(ValueScope::Rows)));
    }
    Ok(group_record(mode, fields))
}

fn read_grid(mut group: Group<'_, '_>) -> Result<BuildInput> {
    let fill = group.required("fill", BindingValueType::NumericVariables)?;
    Ok(Box::new(move |resolver| {
        let fill = fill.primary_rectangle(resolver, "Value", None)?;
        let (x, y) = resolver.grid_axes(&fill)?;
        Ok(PlotInput::Heatmap {
            x,
            y,
            fill,
            confusion: None,
        })
    }))
}
