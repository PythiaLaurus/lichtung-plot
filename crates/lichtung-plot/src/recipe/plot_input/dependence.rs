//! Separate row scopes for grid, ICE, supplied population curve and feature sample.
use super::{
    capture_axis_at, field, group_record, invalid, optional_axis_role, read_axis_role,
    resolve_axis, BindingRequirement, BuildInput, Capture, Encode, Group, InlineTable, Item,
    Numeric, NumericVariables, PlotInput, Result, Value, VariableValues,
};
use crate::plots::{DependenceDisplay, DependenceInput};
use crate::recipe::codec::{choice, optional_at, Codec};

choice!(DependenceDisplay {
    Individual => "individual",
    Average => "average",
    Both => "both",
});

pub(super) fn read(
    item: &Item,
    mode: &str,
    allowed: &[&str],
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    axes: [&crate::layout::AuthoredAxisSpec; 2],
) -> Result<BuildInput> {
    macro_rules! group {
        ($role:literal) => {
            Group::new(
                item,
                allowed,
                path,
                format!("{path}.{}", $role),
                fallback,
                requirements,
            )?
            .input_axes(crate::plots::PlotKind::PartialDependence, axes)
        };
    }
    let (grid, kind, duration) = read_axis_role(&mut group!("grid"), "grid", false)?;
    let rug = optional_axis_role(&mut group!("rug_values"), "rug_values", false)?;
    let mean = group!("average").optional("average", Numeric)?;
    let mut group = group!("individual");
    let fields = group.fields;
    let ice = if mode == "individual" {
        let kind: String = field(fields, "individual_ids_type", Some("category".to_owned()))?;
        let dur = super::read_duration_unit(fields, "individual_ids_duration_unit", &kind)?;
        let ids = group.required("individual_ids", super::axis_binding_type(&kind, true)?)?;
        Some((
            ids,
            kind,
            dur,
            group.required("individual", NumericVariables)?,
            group.optional("weights", Numeric)?,
        ))
    } else {
        None
    };
    let display = optional_at(fields, path, "display_mode")?;
    let compute = optional_at(fields, path, "average_from_individual")?;
    let reference = optional_at(fields, path, "reference")?;
    let centered = field(fields, "centered", Some(false))?;
    let omit = match field::<String>(fields, "missing", Some("error".into()))?.as_str() {
        "error" => false,
        "omit_null" => true,
        _ => return Err(invalid("missing must be error or omit_null")),
    };
    let quantiles = optional_at(fields, path, "rug_quantiles")?;
    let individual_name = field(fields, "individual_name", Some("Individual".to_owned()))?;
    let average_name = field(fields, "average_name", Some("Average".to_owned()))?;
    Ok(Box::new(move |resolver| {
        let grid = resolve_axis(&grid, &kind, duration, resolver)?;
        let mean = mean
            .map(|b| resolver.with_nested_layer(|r| b.numeric(r)))
            .transpose()?;
        let mut input = if let Some((ids, kind, dur, columns, w)) = ice {
            resolver.with_nested_layer(|r| {
                let ids = resolve_axis(&ids, &kind, dur, r)?;
                let (_, columns) = r.variables(&columns, None)?;
                let mut input = DependenceInput::individual_columns(grid, columns, ids)?;
                if let Some(a) = mean {
                    input.set_average(a)?;
                }
                input.weights = w.map(|b| b.numeric(r)).transpose()?;
                Ok(input)
            })?
        } else {
            DependenceInput::average(
                grid,
                mean.ok_or_else(|| invalid("average mode requires average"))?,
            )?
        };
        input.rug = rug
            .map(|(b, k, d)| resolver.with_nested_layer(|r| resolve_axis(&b, &k, d, r)))
            .transpose()?;
        input.compute = compute;
        input.mode = display;
        input.centered = centered;
        input.reference = reference;
        input.omit = omit;
        input.individual_name = individual_name;
        input.average_name = average_name;
        if let Some(values) = quantiles {
            input.set_probabilities(values)?;
        }
        input.validate()?;
        Ok(PlotInput::PartialDependence(Box::new(input)))
    }))
}

pub(super) fn capture(input: &DependenceInput, ctx: &mut Capture, path: &str) -> Result<Value> {
    input.validate()?;
    let mut fields = InlineTable::new();
    let mode = if input.ice.is_some() {
        "individual"
    } else {
        "average"
    };
    let p = format!("{path}.input.{mode}");
    capture_axis_at(
        &input.grid,
        "grid",
        "grid_type",
        &format!("{p}.grid"),
        &mut fields,
        ctx,
    )?;
    if let Some(ice) = &input.ice {
        capture_axis_at(
            ice.row_ids(),
            "individual_ids",
            "individual_ids_type",
            &format!("{p}.individual_ids"),
            &mut fields,
            ctx,
        )?;
        if ice.row_ids().get_numeric().is_some() {
            fields.insert("individual_ids_type", Value::from("numeric"));
        }
        let columns = VariableValues::from_columns(ice.columns().to_vec());
        fields.insert(
            "individual",
            ctx.matrix_values_reference(&columns, "individual", &format!("{p}.individual"))?,
        );
    }
    if let Some(a) = &input.mean {
        fields.insert(
            "average",
            ctx.numeric(a, "average", &format!("{p}.average"))?,
        );
    }
    if let Some(w) = &input.weights {
        fields.insert(
            "weights",
            ctx.numeric(w, "weights", &format!("{p}.weights"))?,
        );
    }
    if let Some(r) = &input.rug {
        capture_axis_at(
            r,
            "rug_values",
            "rug_values_type",
            &format!("{p}.rug_values"),
            &mut fields,
            ctx,
        )?;
    }
    if let Some(v) = &input.probabilities {
        fields.insert("rug_quantiles", v.encode());
    }
    if let Some(v) = input.mode {
        fields.insert("display_mode", v.encode());
    }
    if let Some(v) = input.compute {
        fields.insert("average_from_individual", v.encode());
    }
    if let Some(v) = input.reference {
        fields.insert("reference", v.encode());
    }
    if input.centered {
        fields.insert("centered", true.into());
    }
    if input.omit {
        fields.insert("missing", "omit_null".into());
    }
    fields.insert("individual_name", input.individual_name.clone().into());
    fields.insert("average_name", input.average_name.clone().into());
    Ok(group_record(mode, fields))
}
