//! Capture original operands only. No interpolated coordinate is a binding.
use super::{
    axis_binding_type, capture_axis_at, field, group_record, invalid, read_duration_unit,
    resolve_axis, BindingRequirement, BuildInput, Capture, Category, Encode, Group, InlineTable,
    Item, Numeric, NumericVariables, PlotInput, PlotKind, Result, Value,
};
use crate::{
    data::RawKey,
    plots::stackplot::{Origin, StackInput},
};

pub(super) fn read(
    item: &Item,
    mode: &str,
    allowed: &[&str],
    path: &str,
    fallback: Option<&str>,
    req: &mut Vec<BindingRequirement>,
    axes: [&crate::layout::AuthoredAxisSpec; 2],
) -> Result<BuildInput> {
    let operand = |group: &mut Group<'_, '_>| {
        let ty: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
        let unit = read_duration_unit(group.fields, "x_duration_unit", &ty)?;
        let x = group.required("x", axis_binding_type(&ty, false)?)?;
        Ok::<_, crate::Error>((x, ty, unit))
    };
    if mode == "series" {
        let mut series = Vec::new();
        for (i, entry) in crate::recipe::codec::array_items(item)?.enumerate() {
            let p = format!("{path}[{i}]");
            let mut group = Group::new(entry, allowed, &p, &p, fallback, req)?
                .input_axes(PlotKind::Stackplot, axes);
            let key = field::<RawKey>(group.fields, "level", None)?;
            series.push((key, operand(&mut group)?, group.required("value", Numeric)?));
        }
        if series.is_empty() {
            return Err(invalid("stackplot requires at least one series"));
        }
        return Ok(Box::new(move |resolver| {
            let mut parts = Vec::new();
            for (key, (x, ty, unit), v) in series {
                parts.push(resolver.with_nested_layer(|r| {
                    Ok((key, resolve_axis(&x, &ty, unit, r)?, v.numeric(r)?))
                })?);
            }
            Ok(PlotInput::Stackplot(Box::new(StackInput::independent(
                parts.into_iter(),
            )?)))
        }));
    }
    let mut group =
        Group::new(item, allowed, path, path, fallback, req)?.input_axes(PlotKind::Stackplot, axes);
    let (x, ty, unit) = operand(&mut group)?;
    if mode == "long" {
        let v = group.required("value", Numeric)?;
        let g = group.required("series", Category)?;
        return Ok(Box::new(move |resolver| {
            Ok(PlotInput::Stackplot(Box::new(StackInput::long(
                resolve_axis(&x, &ty, unit, resolver)?,
                v.numeric(resolver)?,
                g.category(resolver)?,
            ))))
        }));
    }
    let keys = field::<Vec<RawKey>>(group.fields, "series_keys", None)?;
    let rows = group
        .rectangular(path)
        .required("thickness", NumericVariables)?;
    Ok(Box::new(move |resolver| {
        let x = resolve_axis(&x, &ty, unit, resolver)?;
        let values =
            resolver.with_nested_layer(|r| rows.primary_rectangle(r, "thickness", None))?;
        let input = StackInput::captured_matrix(x, keys, values, false)?;
        Ok(PlotInput::Stackplot(Box::new(input)))
    }))
}

pub(super) fn capture(input: &StackInput, ctx: &mut Capture, path: &str) -> Result<Value> {
    let mut fields = InlineTable::new();
    match &input.origin {
        Origin::Long => {
            let p = format!("{path}.input.long");
            capture_axis_at(&input.x, "x", "x_type", &format!("{p}.x"), &mut fields, ctx)?;
            fields.insert(
                "value",
                ctx.numeric(&input.value, "value", &format!("{p}.value"))?,
            );
            fields.insert(
                "series",
                ctx.category(&input.series, "series", &format!("{p}.series"))?,
            );
            Ok(group_record("long", fields))
        }
        Origin::Series(parts) => {
            let mut entries = toml_edit::Array::new();
            for (i, (key, x, v)) in parts.iter().enumerate() {
                crate::recipe::capture::check_portable_key(key)?;
                let p = format!("{path}.input.series[{i}]");
                let mut row = InlineTable::new();
                row.insert("level", key.encode());
                capture_axis_at(x, "x", "x_type", &format!("{p}.x"), &mut row, ctx)?;
                row.insert("value", ctx.numeric(v, "value", &format!("{p}.value"))?);
                entries.push(row);
            }
            fields.insert("series", entries.into());
            Ok(fields.into())
        }
        Origin::Matrix(x, keys, ..) => {
            let p = format!("{path}.input.matrix");
            let keys = keys.iter().flatten().cloned().collect::<Vec<_>>();
            for k in &keys {
                crate::recipe::capture::check_portable_key(k)?;
            }
            capture_axis_at(x, "x", "x_type", &format!("{p}.x"), &mut fields, ctx)?;
            fields.insert("series_keys", keys.encode());
            fields.insert(
                "thickness",
                ctx.with_nested_plot(|c| {
                    c.primary_rectangle(&input.value, "thickness", &format!("{p}.thickness"))
                })?,
            );
            Ok(group_record("matrix", fields))
        }
    }
}
