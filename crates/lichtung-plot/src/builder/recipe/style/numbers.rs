//! Axis and numeric presentation, independent of scientific windows.

use std::sync::Arc;
use toml_edit::{InlineTable, Item, TableLike};

use crate::{
    coordinates::{time::TemporalKind, TickGeneration, TimeTicks},
    kind::Capability,
    numeric::format::NumericFormatStyle,
    recipe::codec::{field, invalid, table},
    NumericFormat, Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{axis_text, time, PlotDescription, ProseStyle, StyleEdit};

fn capture_format(
    fields: &mut InlineTable,
    key: &str,
    format: Option<&NumericFormat>,
    retain_unit_reference: bool,
) -> Result<()> {
    if let Some(format) = format {
        fields.insert(
            key,
            format
                .style_recipe_value(retain_unit_reference)
                .map_err(|error| error.with_prefix(key))?,
        );
    }
    Ok(())
}

fn capture_numeric_axis(
    axis: &crate::layout::AuthoredAxisSpec,
    axis_fields: &mut InlineTable,
    key: &str,
) -> Result<()> {
    let mut value = InlineTable::new();
    // Exact ticks are the actual authored coordinates and labels, and
    // suppress both the generator and numeric formatter for this axis.
    if !axis.has_exact() {
        if !axis.generation.is_automatic() {
            value.insert(
                "generation",
                axis.generation
                    .recipe_value()
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.generation")))?,
            );
        }
        capture_format(&mut value, "format", axis.format.as_deref(), false)
            .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
    }
    capture_format(
        &mut value,
        "minor_format",
        axis.minor_ticks
            .format
            .as_deref()
            .filter(|format| axis.minor_ticks.show_labels || format.is_declarative()),
        false,
    )
    .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
    if !axis.has_exact() || !value.is_empty() {
        axis_fields.insert(key, value.into());
    }
    Ok(())
}

fn finish_axes(
    specs: &[crate::layout::AuthoredAxisSpec; 2],
    secondary: &[crate::coordinates::SecondaryAxis],
    floating: &[crate::coordinates::FloatingAxis],
    edits: &[super::super::overrides::LocalAxisOverride],
    mut primary: InlineTable,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut indices = std::collections::HashMap::new();
    let roles: Vec<_> = secondary
        .iter()
        .map(|sec| {
            let index = indices.entry(sec.side()).or_insert(0);
            let role = crate::coordinates::AxisRef::secondary(sec.side(), *index);
            *index += 1;
            (role, sec)
        })
        .collect();
    time::collect(specs, &roles, edits, &mut primary, fields)?;
    axis_text::capture(specs, &roles, floating, edits, &mut primary, fields)?;
    if !primary.is_empty() {
        fields.insert("axes", primary.into());
    }
    Ok(())
}

fn capture_axes(source: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &source.payload;
    let mut axis_fields = InlineTable::new();
    for (index, key) in ["x", "y"].into_iter().enumerate() {
        let axis = &payload.axes[index];
        let temporal = source.temporal_axis_kind(index == 0);
        if temporal.is_some() || axis.time_generation.is_some() {
            source.validate_primary_temporal_spec(index, temporal)?;
            continue;
        }
        if !source.numeric_axis(index) {
            continue;
        }
        capture_numeric_axis(axis, &mut axis_fields, key)?;
    }
    finish_axes(
        &payload.axes,
        source.secondary_axes_spec(),
        source.floating_axes_spec(),
        source.local_axis_overrides_spec(),
        axis_fields,
        fields,
    )?;
    Ok(())
}

pub(super) fn capture(source: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &source.payload;
    capture_axes(source, fields)?;
    for (key, format, reference) in [
        (
            "color_label_format",
            payload.color_label_format.as_deref(),
            true,
        ),
        (
            "estimate_label_format",
            payload
                .estimate_label_format
                .as_deref()
                .filter(|format| payload.estimate_labels || format.is_declarative()),
            false,
        ),
        (
            "bar_label_format",
            payload
                .bar_label_format
                .as_deref()
                .filter(|format| payload.bar_labels.is_some() || format.is_declarative()),
            false,
        ),
        (
            "cell_value_format",
            payload
                .cell_value_format
                .as_deref()
                .filter(|format| source.heatmap_annotations_spec() || format.is_declarative()),
            false,
        ),
        (
            "proportion_format",
            payload.proportion_format.as_deref(),
            false,
        ),
        ("total_format", payload.total_format.as_deref(), false),
        (
            "stage_value_format",
            payload.stage_value_format.as_deref(),
            false,
        ),
        (
            "stage_percent_format",
            payload.stage_percent_format.as_deref(),
            false,
        ),
        (
            "number_format",
            payload.indicator.number_format.as_deref(),
            false,
        ),
        (
            "delta_format",
            payload.indicator.delta_format.as_deref(),
            false,
        ),
    ] {
        capture_format(fields, key, format, reference)?;
    }
    for (target, key) in [
        (crate::alpha::AlphaTarget::Point, "point_alpha_label_format"),
        (crate::alpha::AlphaTarget::Line, "line_alpha_label_format"),
        (crate::alpha::AlphaTarget::Fill, "fill_alpha_label_format"),
    ] {
        let visible = payload.legend_policy != crate::guides::LegendPolicy::Hidden;
        let numeric = source
            .alpha_inputs()
            .get(target)
            .values()
            .is_some_and(crate::alpha::AlphaValues::has_numeric_guide);
        capture_format(
            fields,
            key,
            payload.alpha_label_formats[target.index()]
                .as_deref()
                .filter(|format| (visible && numeric) || format.is_declarative()),
            false,
        )?;
    }
    super::super::matrix_numbers::capture(source, fields, true, None)?;
    super::authored(
        fields,
        "heatmap_annotations",
        &payload.heatmap_annotations,
        &false,
    );
    super::authored(fields, "estimate_labels", &payload.estimate_labels, &false);
    Ok(())
}

fn read_format(fields: &dyn TableLike, key: &str) -> Result<Option<NumericFormatStyle>> {
    fields
        .get(key)
        .map(NumericFormat::from_style_value)
        .transpose()
        .map_err(|error| error.with_prefix(key))
}

const STYLE_AXIS_FIELDS: &[grammar::Field] = &[
    grammar::custom("generation", false, TickGeneration::schema),
    grammar::custom("format", false, NumericFormat::style_schema),
    grammar::custom("minor_format", false, NumericFormat::style_schema),
];
const EXACT_AXIS_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<ProseStyle>("tick_label"),
    grammar::custom("minor_format", false, NumericFormat::style_schema),
];
const TIME_AXIS_FIELDS: &[grammar::Field] =
    &[grammar::custom("time_generation", true, time::schema)];

pub(super) fn schema(ctx: &mut Schema, kind: crate::spec::PlotKind) -> serde_json::Value {
    grammar::object(
        [("x", Capability::NumericX), ("y", Capability::NumericY)]
            .into_iter()
            .filter(|(_, cap)| cap.admits(kind))
            .map(|(name, _)| {
                let mut variants = vec![
                    ctx.named("NumericAxisStyle", |ctx| {
                        grammar::record(ctx, STYLE_AXIS_FIELDS)
                    }),
                    ctx.named("ExactTickStyle", |ctx| {
                        grammar::record(ctx, EXACT_AXIS_FIELDS)
                    }),
                ];
                if time::supported(kind) {
                    variants.push(grammar::record(ctx, TIME_AXIS_FIELDS));
                }
                (name, grammar::one_of(variants))
            }),
        &[],
    )
}

#[derive(Default)]
struct NumericAxisStyle {
    generation: TickGeneration,
    format: Option<NumericFormatStyle>,
    minor_format: Option<NumericFormatStyle>,
}

enum AxisStyle {
    Numeric(Box<NumericAxisStyle>),
    Time(TimeTicks),
    Exact(ProseStyle, Option<Box<NumericFormatStyle>>),
}

fn read_axes(item: Option<&Item>, kind: crate::spec::PlotKind) -> Result<[Option<AxisStyle>; 2]> {
    let mut axes = [None, None];
    if let Some(item) = item {
        let fields = table(item, &["x", "y"])?;
        for (index, key) in ["x", "y"].into_iter().enumerate() {
            let Some(item) = fields.get(key) else {
                continue;
            };
            if ![Capability::NumericX, Capability::NumericY][index].admits(kind) {
                return Err(invalid(format!("axes.{key}: unsupported axis")));
            }
            if item.get("tick_label").is_some() {
                let read = || {
                    let fields = grammar::record_fields(item, EXACT_AXIS_FIELDS)?;
                    Ok(AxisStyle::Exact(
                        field(fields, "tick_label", None)?,
                        read_format(fields, "minor_format")?.map(Box::new),
                    ))
                };
                axes[index] =
                    Some(read().map_err(|e: crate::Error| e.with_prefix(&format!("axes.{key}")))?);
                continue;
            }
            if let Some(ticks) = item.get("time_generation") {
                if !time::supported(kind) {
                    return Err(invalid(format!("axes.{key}: unsupported temporal axis")));
                }
                grammar::record_fields(item, TIME_AXIS_FIELDS)
                    .map_err(|error| error.with_prefix(&format!("axes.{key}")))?;
                axes[index] = Some(AxisStyle::Time(time::read(ticks).map_err(|error| {
                    error.with_prefix(&format!("axes.{key}.time_generation"))
                })?));
                continue;
            }
            let fields = grammar::record_fields(item, STYLE_AXIS_FIELDS)?;
            axes[index] = Some(AxisStyle::Numeric(Box::new(NumericAxisStyle {
                format: read_format(fields, "format")
                    .map_err(|e| e.with_prefix(&format!("axes.{key}")))?,
                minor_format: read_format(fields, "minor_format")
                    .map_err(|e| e.with_prefix(&format!("axes.{key}")))?,
                generation: fields
                    .get("generation")
                    .map(TickGeneration::from_recipe_value)
                    .transpose()
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.generation")))?
                    .unwrap_or_default(),
            })));
        }
    }
    Ok(axes)
}

fn apply_format(
    style: Option<NumericFormatStyle>,
    target: Option<&NumericFormat>,
    key: &str,
) -> Result<Option<NumericFormat>> {
    NumericFormat::apply_recipe_style(style, target).map_err(|error| error.with_prefix(key))
}

fn apply_axes(source: &mut PlotDescription, styles: [Option<AxisStyle>; 2]) -> Result<()> {
    for (index, style) in styles.into_iter().enumerate() {
        let key = ["x", "y"][index];
        let style = match style {
            Some(AxisStyle::Exact(label, minor)) => {
                if minor.is_some() && !source.numeric_axis(index) {
                    return Err(invalid(format!(
                        "axes.{key}.minor_format: expected a numeric axis"
                    )));
                }
                let role = [
                    crate::coordinates::AxisRef::X,
                    crate::coordinates::AxisRef::Y,
                ];
                if axis_text::masked(source.local_axis_overrides_spec(), &role[index]) {
                    return Err(invalid(format!(
                        "axes.{key}.tick_label: exact labels superseded by a local axis override"
                    )));
                }
                let payload = source.payload_mut();
                let axis = &mut payload.axes[index];
                axis_text::apply_ticks(
                    axis,
                    &label,
                    payload.text_layouts.ticks[index].as_ref(),
                    key,
                )?;
                if let Some(style) = minor {
                    axis.minor_ticks.format = apply_format(
                        Some(*style),
                        axis.minor_ticks.format.as_deref(),
                        &format!("axes.{key}.minor_format"),
                    )?
                    .map(Arc::new);
                }
                continue;
            }
            Some(AxisStyle::Time(ticks)) => {
                time::apply(source, index, key, &ticks)?;
                continue;
            }
            Some(AxisStyle::Numeric(style)) if source.numeric_axis(index) => *style,
            Some(AxisStyle::Numeric(_)) => {
                return Err(invalid(format!(
                    "axes.{key}: target has no compatible numeric axis"
                )))
            }
            None if source.numeric_axis(index) => NumericAxisStyle::default(),
            None => continue,
        };
        let axis = &mut source.payload_mut().axes[index];
        if !axis.has_exact() || style.format.is_some() || !style.generation.is_automatic() {
            axis.generation = style.generation;
            axis.format = apply_format(
                style.format,
                axis.format.as_deref(),
                &format!("axes.{key}.format"),
            )?
            .map(Arc::new);
        }
        axis.minor_ticks.format = apply_format(
            style.minor_format,
            axis.minor_ticks.format.as_deref(),
            &format!("axes.{key}.minor_format"),
        )?
        .map(Arc::new);
        axis.validate(key)?;
    }
    Ok(())
}

pub(super) fn read(fields: &dyn TableLike, kind: crate::spec::PlotKind) -> Result<StyleEdit> {
    let axes = read_axes(fields.get("axes"), kind)?;
    let local = time::read_local(fields, kind)?;
    let text = axis_text::read(fields)?;
    let color = read_format(fields, "color_label_format")?;
    let estimate_labels = field(fields, "estimate_labels", Some(false))?;
    let estimates = read_format(fields, "estimate_label_format")?;
    let bar_labels_fmt = read_format(fields, "bar_label_format")?;
    let totals = read_format(fields, "total_format")?;
    let stage_values = read_format(fields, "stage_value_format")?;
    let stage_percents = read_format(fields, "stage_percent_format")?;
    let indicator_number = read_format(fields, "number_format")?;
    let indicator_delta = read_format(fields, "delta_format")?;
    let heatmap_annotations = field(fields, "heatmap_annotations", Some(false))?;
    let proportions = read_format(fields, "proportion_format")?;
    let cells = read_format(fields, "cell_value_format")?;
    let alpha = [
        read_format(fields, "point_alpha_label_format")?,
        read_format(fields, "line_alpha_label_format")?,
        read_format(fields, "fill_alpha_label_format")?,
    ];
    let matrix =
        super::super::matrix_numbers::read_style(fields.get(super::super::matrix_numbers::FIELD))?;
    Ok(Box::new(move |description| {
        let overrides = time::prepare_local(description, local)?;
        apply_axes(description, axes)?;
        text(description)?;
        overrides(description)?;
        super::super::matrix_numbers::apply_style(description, matrix)?;
        let payload = description.payload_mut();
        payload.color_label_format = apply_format(
            color,
            payload.color_label_format.as_deref(),
            "color_label_format",
        )?
        .map(Arc::new);
        payload.estimate_label_format = apply_format(
            estimates,
            payload.estimate_label_format.as_deref(),
            "estimate_label_format",
        )?
        .map(Arc::new);
        payload.bar_label_format = apply_format(
            bar_labels_fmt,
            payload.bar_label_format.as_deref(),
            "bar_label_format",
        )?
        .map(Arc::new);
        payload.total_format =
            apply_format(totals, payload.total_format.as_deref(), "total_format")?.map(Arc::new);
        payload.stage_value_format = apply_format(
            stage_values,
            payload.stage_value_format.as_deref(),
            "stage_value_format",
        )?
        .map(Arc::new);
        payload.stage_percent_format = apply_format(
            stage_percents,
            payload.stage_percent_format.as_deref(),
            "stage_percent_format",
        )?
        .map(Arc::new);
        payload.indicator.number_format = apply_format(
            indicator_number,
            payload.indicator.number_format.as_deref(),
            "number_format",
        )?
        .map(Arc::new);
        payload.indicator.delta_format = apply_format(
            indicator_delta,
            payload.indicator.delta_format.as_deref(),
            "delta_format",
        )?
        .map(Arc::new);
        payload.proportion_format = apply_format(
            proportions,
            payload.proportion_format.as_deref(),
            "proportion_format",
        )?
        .map(Arc::new);
        payload.cell_value_format = apply_format(
            cells,
            payload.cell_value_format.as_deref(),
            "cell_value_format",
        )?
        .map(Arc::new);
        payload.heatmap_annotations = heatmap_annotations;
        payload.estimate_labels = estimate_labels;
        for ((slot, format), key) in payload.alpha_label_formats.iter_mut().zip(alpha).zip([
            "point_alpha_label_format",
            "line_alpha_label_format",
            "fill_alpha_label_format",
        ]) {
            *slot = apply_format(format, slot.as_deref(), key)?.map(Arc::new);
        }
        Ok(())
    }))
}

fn temporal_type(item: Option<&Item>) -> Option<TemporalKind> {
    match item.and_then(Item::as_str)? {
        "date" => Some(TemporalKind::Date),
        "instant" => Some(TemporalKind::Instant),
        "duration" => Some(TemporalKind::Duration),
        _ => None,
    }
}

fn is_temporal_type(item: Option<&Item>) -> bool {
    temporal_type(item).is_some()
}

fn transform_targets_secondary(item: Option<&Item>, horizontal: bool) -> bool {
    let key = if horizontal { "x_axis" } else { "y_axis" };
    item.and_then(Item::as_table_like)
        .and_then(|t| t.get(key))
        .and_then(Item::as_table_like)
        .and_then(|ax| ax.get("kind"))
        .and_then(Item::as_str)
        == Some("secondary")
}

fn element_has_non_numeric_axis(item: &Item, horizontal: bool, parent_secondary: bool) -> bool {
    let Some(t) = item.as_table_like() else {
        return false;
    };
    if t.get("visible").and_then(Item::as_bool) == Some(false) {
        return false;
    }
    let secondary = if t.contains_key("transform") {
        transform_targets_secondary(t.get("transform"), horizontal)
    } else {
        parent_secondary
    };
    match t.get("kind").and_then(Item::as_str) {
        Some("markers") if !secondary => {
            let key = if horizontal { "x_type" } else { "y_type" };
            is_temporal_type(t.get(key))
        }
        Some("group") => t
            .get("children")
            .and_then(Item::as_array)
            .is_some_and(|arr| {
                arr.iter().any(|child| {
                    element_has_non_numeric_axis(&Item::Value(child.clone()), horizontal, secondary)
                })
            }),
        _ => false,
    }
}

fn drawing_layer_non_numeric(source: &dyn TableLike, horizontal: bool) -> bool {
    let axis_key = if horizontal { "x_axis" } else { "y_axis" };
    let type_key = if horizontal { "x_type" } else { "y_type" };
    let Some(layers) = source.get("added_layers") else {
        return false;
    };
    let check_layer = |layer: &dyn TableLike| -> bool {
        if layer.get("visible").and_then(Item::as_bool) == Some(false) {
            return false;
        }
        let layer_secondary = layer
            .get(axis_key)
            .and_then(Item::as_table_like)
            .and_then(|ax| ax.get("kind"))
            .and_then(Item::as_str)
            == Some("secondary")
            || transform_targets_secondary(layer.get("transform"), horizontal);
        match layer.get("kind").and_then(Item::as_str) {
            None | Some("authored") => {
                if !layer_secondary && is_temporal_type(layer.get(type_key)) {
                    return true;
                }
                if let Some(arr) = layer.get("elements").and_then(Item::as_array) {
                    return arr.iter().any(|el| {
                        element_has_non_numeric_axis(
                            &Item::Value(el.clone()),
                            horizontal,
                            layer_secondary,
                        )
                    });
                }
                if let Some(aot) = layer.get("elements").and_then(Item::as_array_of_tables) {
                    return aot.iter().any(|el| {
                        element_has_non_numeric_axis(
                            &Item::Table(el.clone()),
                            horizontal,
                            layer_secondary,
                        )
                    });
                }
                false
            }
            Some("scientific") if !layer_secondary => {
                let sub_input = layer.get("plot").and_then(|p| p.get("input"));
                is_temporal_type(
                    sub_input
                        .and_then(|i| i.get("xy"))
                        .and_then(|i| i.get(type_key)),
                ) || (horizontal
                    && is_temporal_type(
                        sub_input
                            .and_then(|i| i.get("wide"))
                            .and_then(|i| i.get("x_type")),
                    ))
            }
            _ => false,
        }
    };
    if let Some(arr) = layers.as_array() {
        arr.iter()
            .filter_map(toml_edit::Value::as_inline_table)
            .any(|t| check_layer(t))
    } else if let Some(aot) = layers.as_array_of_tables() {
        aot.iter().any(|t| check_layer(t))
    } else {
        false
    }
}

fn project_axes(
    source: &dyn TableLike,
    kind: crate::spec::PlotKind,
    target: &mut InlineTable,
) -> Result<()> {
    let specs = source
        .get("axes")
        .map(super::super::read_axes)
        .transpose()?
        .unwrap_or_default();
    let input = source.get("input");
    let columns = input.and_then(|item| item.get("xy").or_else(|| item.get("wide")));
    let mut axis_fields = InlineTable::new();
    for (index, key) in ["x", "y"].into_iter().enumerate() {
        if ![Capability::NumericX, Capability::NumericY][index].admits(kind) {
            continue;
        }
        let axis = source
            .get("axes")
            .and_then(|item| item.get(key))
            .and_then(Item::as_table_like);
        let position = Capability::NativeScale.admits(kind)
            && [Capability::CategoricalX, Capability::CategoricalY][index].admits(kind);
        let column_type = if position {
            if source.get("native_scale").and_then(Item::as_bool) != Some(true) {
                continue;
            }
            // Only the summary position locates supplied geometry.
            let fields = input
                .and_then(Item::as_table_like)
                .and_then(|table| table.iter().next())
                .map(|(_, mode)| mode.get("summary").unwrap_or(mode));
            let Some(ty) = fields.and_then(|item| item.get("category_type")) else {
                continue;
            };
            Some(ty)
        } else {
            columns.and_then(|item| item.get(["x_type", "y_type"][index]))
        };
        let spec = &specs[index];
        let temporal = if kind == crate::spec::PlotKind::Drawing {
            spec.temporal_window
                .as_ref()
                .map(crate::coordinates::time::TemporalWindow::kind)
                .or_else(|| {
                    spec.temporal_exact_ticks
                        .as_ref()?
                        .first()?
                        .position
                        .temporal_kind()
                })
        } else {
            temporal_type(column_type)
        };
        let drawing_time = kind == crate::spec::PlotKind::Drawing
            && temporal.is_none()
            && drawing_layer_non_numeric(source, index == 0);
        if (temporal.is_some() || drawing_time)
            && axis.is_some_and(|fields| {
                fields.contains_key("format") || fields.contains_key("generation")
            })
        {
            return Err(invalid(format!(
                "axes.{key}: numeric presentation on a temporal axis"
            )));
        }
        if let Some(ticks) = &spec.time_generation {
            let path = format!("axes.{key}.time_generation");
            if let Some(kind) = temporal {
                ticks.validate_for(kind, &path)?;
            } else if !drawing_time {
                return Err(invalid(format!("{path}: expected a temporal axis")));
            }
            continue;
        }
        if temporal.is_some()
            || drawing_time
            || column_type.and_then(Item::as_str) == Some("category")
        {
            continue;
        }
        capture_numeric_axis(spec, &mut axis_fields, key)?;
    }
    let secondary = super::super::read_secondary_axes(source.get("secondary_axes"))?;
    let edits = super::super::overrides::read_local_axis_overrides(source)?;
    let floating = super::super::overrides::read_floating_axes(source)?;
    finish_axes(&specs, &secondary, &floating, &edits, axis_fields, target)?;
    Ok(())
}

pub(super) fn project(
    source: &dyn TableLike,
    kind: crate::spec::PlotKind,
    target: &mut InlineTable,
) -> Result<()> {
    project_axes(source, kind, target)?;
    for (key, reference_unit) in [
        ("color_label_format", true),
        ("estimate_label_format", false),
        ("bar_label_format", false),
        ("total_format", false),
        ("stage_value_format", false),
        ("stage_percent_format", false),
        ("number_format", false),
        ("delta_format", false),
        ("proportion_format", false),
        ("cell_value_format", false),
        ("point_alpha_label_format", false),
        ("line_alpha_label_format", false),
        ("fill_alpha_label_format", false),
    ] {
        if let Some(item) = source.get(key) {
            let format = NumericFormat::from_recipe_value(item)?;
            capture_format(target, key, Some(&format), reference_unit)?;
        }
    }
    crate::recipe::style::copy_fields(source, target, &["heatmap_annotations", "estimate_labels"])?;
    super::super::matrix_numbers::project(source, target)?;
    Ok(())
}
