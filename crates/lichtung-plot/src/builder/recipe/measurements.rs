//! A physical reference belongs to the authored coordinate. A later change
//! of target cannot be reconstructed from the numeric coordinate alone.
use crate::{
    builder::measurements::AxisUnits,
    layout::AuthoredAxisSpec,
    recipe::{
        codec::{invalid, Codec, Encode},
        schema::{self as grammar, Schema},
        units::{decode_target, decode_unit, encode_target, encode_unit, unit_schema},
    },
    units::Equivalency,
    Result,
};
use toml_edit::{InlineTable, Item, TableLike, Value};

const REFERENCES: &[grammar::Field] = &[
    grammar::optional::<Equivalency>("window_equivalency"),
    grammar::optional::<Equivalency>("ticks_equivalency"),
    grammar::optional::<Equivalency>("minor_ticks_equivalency"),
    grammar::optional::<Equivalency>("breaks_equivalency"),
    grammar::optional::<Equivalency>("generation_equivalency"),
    grammar::custom("lower", false, unit_schema),
    grammar::custom("upper", false, unit_schema),
    grammar::custom("ticks", false, unit_schema),
    grammar::custom("minor_ticks", false, unit_schema),
    grammar::custom("breaks", false, unit_schema),
    grammar::custom("generation", false, unit_schema),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("AxisMeasurementReferences", |ctx| {
        grammar::record(ctx, REFERENCES)
    })
}

pub(super) fn read(fields: &dyn TableLike, spec: &mut AuthoredAxisSpec) -> Result<()> {
    let read = |table: &dyn TableLike, key: &str| {
        table
            .get(key)
            .map(decode_unit)
            .transpose()
            .map_err(|e| e.with_prefix(key))
    };
    let mut units = AxisUnits {
        source: read(fields, "source_unit")?,
        analysis: read(fields, "analysis_unit")?,
        equivalency: fields
            .get("equivalency")
            .map(|value| crate::units::Equivalency::decode(value, None))
            .transpose()
            .map_err(|e| e.with_prefix("equivalency"))?,
        target: fields
            .get("target_unit")
            .map(decode_target)
            .transpose()
            .map_err(|e| e.with_prefix("target_unit"))?,
        ..AxisUnits::default()
    };
    if let Some(item) = fields.get("references") {
        read_references(item, spec, &mut units).map_err(|e| e.with_prefix("references"))?;
    }
    if units == AxisUnits::default() {
        return Ok(());
    }
    if spec.temporal_window.is_some()
        || spec.temporal_exact_ticks.is_some()
        || spec.time_generation.is_some()
    {
        return Err(invalid(
            "a temporal axis cannot carry a numeric measurement declaration",
        ));
    }
    let target = units
        .target
        .as_ref()
        .and_then(crate::units::UnitTarget::fixed_unit);
    if units.equivalency.is_some() && target.is_none() {
        return Err(invalid("equivalency requires a fixed target_unit"));
    }
    spec.units = Some(Box::new(units));
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct AxisUnitContext {
    pub kind: crate::plots::PlotKind,
    pub axis_order: crate::builder::AxisOrder,
    pub fills: bool,
    pub density_cumulative: bool,
    pub share_axis: Option<usize>,
    pub difference_axis: Option<usize>,
}

pub(super) fn validate_axes(axes: &[AuthoredAxisSpec; 2], context: AxisUnitContext) -> Result<()> {
    use crate::plots::PlotKind;
    use crate::units::{Unit, UnitTarget};

    let height_side = matches!(
        context.kind,
        PlotKind::Histogram | PlotKind::Density | PlotKind::Ecdf
    )
    .then(|| context.axis_order.pair([0, 1])[1]);
    for (side, (axis, key)) in axes.iter().zip(["x", "y"]).enumerate() {
        let Some(units) = axis.units.as_deref() else {
            continue;
        };
        let target = units.target.as_ref().and_then(UnitTarget::fixed_unit);
        let check = |from: &Unit, to: &Unit| -> Result<()> {
            if let Some(relation) = units.equivalency {
                from.converter_to_with(to, relation)?;
            } else {
                from.converter_to(to)?;
            }
            Ok(())
        };
        if context.share_axis == Some(side) {
            if let Some(to) = target {
                crate::plots::stack::share_converter(to, units.equivalency)
                    .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
            }
            continue;
        }
        if height_side != Some(side) {
            if let (Some(from), Some(to)) = (&units.source, target) {
                let converted = if context.difference_axis == Some(side) {
                    from.difference().and_then(|delta| check(&delta, to))
                } else {
                    check(from, to)
                };
                converted.map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
            }
            continue;
        }
        let pos_units = axes[1 - side].units.as_deref();
        if context.kind == PlotKind::Density {
            if let Some(y_src) = &units.source {
                if context.density_cumulative {
                    y_src
                        .converter_to(&Unit::parse("1")?)
                        .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
                } else if let Some(x_src) = pos_units.and_then(|u| u.source.as_ref()) {
                    let expected = x_src
                        .difference()
                        .and_then(|d| d.pow(-1))
                        .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
                    y_src
                        .converter_to(&expected)
                        .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
                }
            }
            if let Some(to) = target {
                let displayed = if context.fills || context.density_cumulative {
                    Some(Unit::parse("1")?)
                } else {
                    pos_units
                        .and_then(|u| {
                            u.target
                                .as_ref()
                                .and_then(UnitTarget::fixed_unit)
                                .or(u.source.as_ref())
                        })
                        .map(|u| u.difference().and_then(|d| d.pow(-1)))
                        .transpose()
                        .map_err(|e| e.with_prefix(&format!("axes.{key}")))?
                };
                if let Some(from) = displayed.as_ref().or(units.source.as_ref()) {
                    check(from, to).map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
                }
            }
        } else if context.fills {
            if let Some(to) = target {
                check(&Unit::parse("1")?, to).map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
            }
        } else if pos_units.is_none_or(|u| u.equivalency.is_none()) {
            if let (Some(from), Some(to)) = (&units.source, target) {
                check(from, to).map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
            }
        }
    }
    Ok(())
}

pub(super) fn read_references(
    item: &Item,
    spec: &AuthoredAxisSpec,
    units: &mut AxisUnits,
) -> Result<()> {
    let refs = grammar::record_fields(item, REFERENCES)?;
    let read = |key: &str, applicable: bool| {
        let Some(value) = refs.get(key) else {
            return Ok(None);
        };
        if !applicable {
            return Err(invalid(format!(
                "reference {key} has no corresponding numeric setting"
            )));
        }
        decode_unit(value).map(Some).map_err(|e| e.with_prefix(key))
    };
    units.window = [
        read("lower", spec.window.is_some())?,
        read("upper", spec.window.is_some())?,
    ];
    units.ticks = read("ticks", spec.exact_ticks.is_some())?;
    units.minor_ticks = read(
        "minor_ticks",
        matches!(
            spec.minor_ticks.kind,
            crate::coordinates::scale::MinorTickKind::Positions(_)
        ),
    )?;
    units.breaks = read("breaks", !spec.breaks.is_empty())?;
    units.generation = read("generation", spec.generation.has_data_positions())?;
    let transport = |key: &str, exists: bool| {
        let Some(item) = refs.get(key) else {
            return Ok(None);
        };
        if !exists {
            return Err(invalid(format!(
                "{key} requires a matching coordinate reference"
            )));
        }
        Equivalency::decode(item, None)
            .map(Some)
            .map_err(|e| e.with_prefix(key))
    };
    units.captured.window = transport(
        "window_equivalency",
        units.window.iter().all(Option::is_some),
    )?;
    units.captured.ticks = transport("ticks_equivalency", units.ticks.is_some())?;
    units.captured.minor_ticks = transport("minor_ticks_equivalency", units.minor_ticks.is_some())?;
    units.captured.breaks = transport("breaks_equivalency", units.breaks.is_some())?;
    units.captured.generation = transport("generation_equivalency", units.generation.is_some())?;
    Ok(())
}

pub(super) fn write(spec: &AuthoredAxisSpec, table: &mut InlineTable) -> Result<()> {
    let Some(units) = spec.units.as_ref() else {
        return Ok(());
    };
    if let Some(unit) = &units.source {
        table.insert("source_unit", encode_unit(unit)?);
    }
    if let Some(policy) = &units.target {
        table.insert("target_unit", encode_target(policy)?);
    }
    write_references(units, table)
}

pub(super) fn write_references(units: &AxisUnits, table: &mut InlineTable) -> Result<()> {
    if let Some(relation) = units.equivalency {
        table.insert("equivalency", relation.encode());
    }
    let mut references = InlineTable::new();
    for (key, unit) in [
        ("lower", &units.window[0]),
        ("upper", &units.window[1]),
        ("ticks", &units.ticks),
        ("minor_ticks", &units.minor_ticks),
        ("breaks", &units.breaks),
        ("generation", &units.generation),
    ] {
        if let Some(unit) = unit {
            references.insert(key, encode_unit(unit)?);
        }
    }
    for (key, relation) in [
        ("window_equivalency", units.captured.window),
        ("ticks_equivalency", units.captured.ticks),
        ("minor_ticks_equivalency", units.captured.minor_ticks),
        ("breaks_equivalency", units.captured.breaks),
        ("generation_equivalency", units.captured.generation),
    ] {
        if let Some(relation) = relation {
            references.insert(key, relation.encode());
        }
    }
    if !references.is_empty() {
        table.insert("references", Value::from(references));
    }
    Ok(())
}
