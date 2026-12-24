//! Ordered data-stage and after-scale evaluation of native paint mappings.

use super::super::AuthoredLayerScaleContext;
use super::{
    proportion_alpha, replace_or_scale_alpha, BaselinePaints, PaintMappingResult, PaintSkips,
};
use crate::elements::mapping::count_paint_leaves;
use crate::elements::{
    AestheticProperty, AuthoredLayer, Element, MappingExpression, MappingTarget,
};
use crate::style::Paint;
use crate::{Color, Error, Result};

/// Evaluate all property mappings for one row/group against the given baseline.
#[expect(
    clippy::too_many_arguments,
    reason = "one ordered evaluator receives the resolved row context, baseline and alpha overrides"
)]
pub(crate) fn evaluate_paint_mappings(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    row: usize,
    baseline: &BaselinePaints,
    skips: PaintSkips,
    fill_alpha_override: Option<f64>,
    stroke_alpha_override: Option<f64>,
) -> Result<PaintMappingResult> {
    struct Plan<'a> {
        target: AestheticProperty,
        expression: &'a MappingExpression,
        color_only: bool,
        prepared: Option<&'a crate::orchestrator::paint_scales::PreparedPaintMapping>,
    }
    let mut plans = Vec::new();
    for mapping in &el.mappings {
        let MappingTarget::Property(target) = mapping.target() else {
            continue;
        };
        let skip = match target {
            AestheticProperty::FillPaint => skips.fill,
            AestheticProperty::StrokePaint => skips.stroke,
            AestheticProperty::PointColor => skips.point_color || skips.fill,
            _ => false,
        };
        if skip {
            continue;
        }
        let prepared = scales.and_then(|context| context.paint_mapping(&el.id, target));
        plans.push(Plan {
            target,
            expression: mapping.expression(),
            color_only: mapping.is_color_only(),
            prepared,
        });
    }
    let mut snapshot = baseline.clone();
    if let Some(alpha) = fill_alpha_override {
        snapshot.fill = snapshot
            .fill
            .map(|paint| replace_or_scale_alpha(&paint, alpha));
        snapshot.point_color = snapshot.fill.as_ref().and_then(Paint::as_solid);
    }
    if let Some(alpha) = stroke_alpha_override {
        snapshot.stroke = snapshot
            .stroke
            .map(|paint| replace_or_scale_alpha(&paint, alpha));
    }
    let mut data_results: Vec<Option<Paint>> = vec![None; plans.len()];
    // Resolve every data-stage branch first. These contributions form the one
    // frozen baseline read by every after_scale derivation on this element.
    for (index, plan) in plans.iter().enumerate() {
        let parts = mapping_parts(plan.expression);
        let data = parts.data;
        let Some((expression, leaf_base)) = data else {
            continue;
        };
        let value = eval_expression(
            expression,
            leaf_base,
            plan.target,
            layer,
            scales,
            row,
            EvalMode::Data,
            plan.prepared,
        )?;
        let mut paint = into_paint(value, plan.color_only, plan.target)?;
        if let Some(alpha) = target_alpha(plan.target, fill_alpha_override, stroke_alpha_override) {
            paint = replace_or_scale_alpha(&paint, alpha);
        }
        store_snapshot(&mut snapshot, plan.target, paint.clone());
        data_results[index] = Some(paint);
    }
    let frozen = snapshot;
    let mut result = PaintMappingResult::default();
    for (index, plan) in plans.iter().enumerate() {
        let derivative = mapping_parts(plan.expression).derivative;
        if let Some((expression, leaf_base)) = derivative {
            let value = eval_expression(
                expression,
                leaf_base,
                plan.target,
                layer,
                scales,
                row,
                EvalMode::Derivative(&frozen),
                plan.prepared,
            )?;
            let mut paint = into_paint(value, plan.color_only, plan.target)?;
            if let Some(alpha) =
                target_alpha(plan.target, fill_alpha_override, stroke_alpha_override)
            {
                paint = replace_or_scale_alpha(&paint, alpha);
            }
            store_result(&mut result, plan.target, paint);
        } else if let Some(paint) = data_results[index].clone() {
            store_result(&mut result, plan.target, paint);
        }
    }
    Ok(result)
}

fn target_alpha(
    target: AestheticProperty,
    fill_alpha: Option<f64>,
    stroke_alpha: Option<f64>,
) -> Option<f64> {
    match target {
        AestheticProperty::FillPaint | AestheticProperty::PointColor => fill_alpha,
        AestheticProperty::StrokePaint => stroke_alpha,
        _ => None,
    }
}

struct MappingParts<'a> {
    data: Option<(&'a MappingExpression, usize)>,
    derivative: Option<(&'a MappingExpression, usize)>,
}

fn mapping_parts(expression: &MappingExpression) -> MappingParts<'_> {
    if let MappingExpression::Stage {
        start,
        after_stat,
        after_scale,
    } = expression
    {
        let start_leaves = start.as_deref().map_or(0, count_paint_leaves);
        let stat_leaves = after_stat.as_deref().map_or(0, count_paint_leaves);
        let data = if let Some(branch) = after_stat.as_deref() {
            Some((branch, start_leaves))
        } else {
            start.as_deref().map(|branch| (branch, 0))
        };
        let derivative = after_scale
            .as_deref()
            .map(|branch| (branch, start_leaves + stat_leaves));
        return MappingParts { data, derivative };
    }
    if contains_property(expression) {
        MappingParts {
            data: None,
            derivative: Some((expression, 0)),
        }
    } else {
        MappingParts {
            data: Some((expression, 0)),
            derivative: None,
        }
    }
}

fn store_snapshot(snapshot: &mut BaselinePaints, target: AestheticProperty, paint: Paint) {
    match target {
        AestheticProperty::FillPaint => {
            if let Some(color) = paint.as_solid() {
                snapshot.point_color = Some(color);
            }
            snapshot.fill = Some(paint);
        }
        AestheticProperty::StrokePaint => snapshot.stroke = Some(paint),
        AestheticProperty::PointColor => {
            if let Some(color) = paint.as_solid() {
                snapshot.point_color = Some(color);
                snapshot.fill = Some(Paint::Solid(color));
            }
        }
        _ => {}
    }
}

fn store_result(result: &mut PaintMappingResult, target: AestheticProperty, paint: Paint) {
    match target {
        AestheticProperty::FillPaint => {
            result.fill = Some(paint);
            result.fill_mapped = true;
        }
        AestheticProperty::StrokePaint => {
            result.stroke = Some(paint);
            result.stroke_mapped = true;
        }
        AestheticProperty::PointColor => {
            result.point_color = Some(paint);
            result.point_mapped = true;
        }
        _ => {}
    }
}

#[derive(Clone)]
enum Evaluated {
    Paint(Paint),
    Color(Color),
}

fn into_paint(value: Evaluated, color_only: bool, target: AestheticProperty) -> Result<Paint> {
    match value {
        Evaluated::Color(color) => Ok(Paint::Solid(color)),
        Evaluated::Paint(paint) => {
            if color_only && !matches!(paint, Paint::Solid(_)) {
                return Err(Error::Data(
                    format!(
                        "{} color mapping produced a non-solid Paint material; use fill for complete paints",
                        target.as_str()
                    )
                    .into(),
                ));
            }
            Ok(paint)
        }
    }
}

fn contains_property(expression: &MappingExpression) -> bool {
    match expression {
        MappingExpression::Property(_) => true,
        MappingExpression::WithAlpha { value, .. } => contains_property(value),
        MappingExpression::Mix { left, right, .. } => {
            contains_property(left) || contains_property(right)
        }
        MappingExpression::Stage {
            start,
            after_stat,
            after_scale,
        } => {
            start.as_deref().is_some_and(contains_property)
                || after_stat.as_deref().is_some_and(contains_property)
                || after_scale.as_deref().is_some_and(contains_property)
        }
        MappingExpression::Input(_)
        | MappingExpression::Stat(_)
        | MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => false,
    }
}

#[derive(Clone, Copy)]
enum EvalMode<'a> {
    Data,
    Derivative(&'a BaselinePaints),
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one evaluator receives the resolved material context and evaluates every recursive expression node"
)]
fn eval_expression(
    expression: &MappingExpression,
    leaf_base: usize,
    target: AestheticProperty,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    row: usize,
    mode: EvalMode<'_>,
    prepared: Option<&crate::orchestrator::paint_scales::PreparedPaintMapping>,
) -> Result<Evaluated> {
    match expression {
        MappingExpression::Property(property) => {
            let EvalMode::Derivative(snapshot) = mode else {
                return Err(Error::Data(
                    format!(
                        "{} is not available before the after_scale stage",
                        property.as_str()
                    )
                    .into(),
                ));
            };
            match property {
                AestheticProperty::StrokePaint => snapshot
                    .stroke
                    .clone()
                    .map(Evaluated::Paint)
                    .ok_or_else(|| missing_material("stroke_paint", "stroke")),
                AestheticProperty::FillPaint => snapshot
                    .fill
                    .clone()
                    .map(Evaluated::Paint)
                    .ok_or_else(|| missing_material("fill_paint", "fill")),
                AestheticProperty::PointColor => snapshot
                    .point_color
                    .map(Evaluated::Color)
                    .ok_or_else(|| missing_material("point_color", "point fill")),
                other => Err(Error::Data(
                    format!(
                        "after_scale {} is not a paint or color value",
                        other.as_str()
                    )
                    .into(),
                )),
            }
        }
        MappingExpression::Input(_)
        | MappingExpression::Stat(_)
        | MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => {
            if matches!(mode, EvalMode::Derivative(_)) {
                return Err(Error::Data(
                    "after_scale stage cannot reference a data mapping expression".into(),
                ));
            }
            let mapping = prepared;
            let prepared = mapping
                .and_then(|mapping| mapping.leaf(leaf_base))
                .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "paint mapping leaf {leaf_base} for {} was not prepared",
                            target.as_str()
                        )
                        .into(),
                    )
                })?;
            let color = match expression {
                MappingExpression::Input(_) => {
                    let view = layer.ok_or_else(|| {
                        Error::Data("mapping input requires a bound layer".into())
                    })?;
                    let original = match scales {
                        Some(context) => context.original_layer().unwrap_or(view),
                        None => view,
                    };
                    let values = mapping.and_then(|m| m.input(leaf_base)).ok_or_else(|| {
                        Error::Data("prepared mapping has no original input column".into())
                    })?;
                    let input_row = if std::ptr::eq(original, view) {
                        row
                    } else if let Some(domain) = &view.mapped_result {
                        domain.representative(row).ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "stage start input cannot be aligned to aggregated statistical row {row}"
                                )
                                .into(),
                            )
                        })?
                    } else {
                        row
                    };
                    prepared.resolve_axis(values, input_row)?
                }
                MappingExpression::Stat(_)
                | MappingExpression::Literal(_)
                | MappingExpression::Binary { .. }
                | MappingExpression::Function { .. }
                | MappingExpression::NormalizeMax { .. } => {
                    let view = layer.ok_or_else(|| {
                        Error::Data(
                            "paint mapping data requires a prepared statistical view".into(),
                        )
                    })?;
                    let columns = view.paint_columns.get(&target).ok_or_else(|| {
                        Error::Data(
                            format!(
                                "paint mapping field {} was not prepared for {}",
                                prepared.field(),
                                target.as_str()
                            )
                            .into(),
                        )
                    })?;
                    let axis =
                        columns
                            .get(leaf_base)
                            .and_then(Option::as_ref)
                            .ok_or_else(|| {
                                Error::Data(
                                    format!(
                                        "paint mapping field {} leaf {leaf_base} was not computed",
                                        prepared.field()
                                    )
                                    .into(),
                                )
                            })?;
                    prepared.resolve_axis(axis, row)?
                }
                _ => unreachable!("data leaf matched above"),
            };
            Ok(Evaluated::Color(color))
        }
        MappingExpression::WithAlpha { value, alpha } => {
            let inner =
                eval_expression(value, leaf_base, target, layer, scales, row, mode, prepared)?;
            Ok(match inner {
                Evaluated::Paint(paint) => Evaluated::Paint(proportion_alpha(&paint, *alpha)),
                Evaluated::Color(color) => Evaluated::Color(color.alpha(*alpha).unwrap_or(color)),
            })
        }
        MappingExpression::Mix {
            left,
            right,
            fraction,
        } => {
            let left_value =
                eval_expression(left, leaf_base, target, layer, scales, row, mode, prepared)?;
            let right_base = leaf_base + count_paint_leaves(left);
            let right_value = eval_expression(
                right, right_base, target, layer, scales, row, mode, prepared,
            )?;
            let left = solid_color(&left_value)?;
            let right = solid_color(&right_value)?;
            Ok(Evaluated::Color(left.mix(right, *fraction)?))
        }
        MappingExpression::Stage { .. } => Err(Error::Data(
            "nested stage is not valid at runtime; declare one stage at the mapping root".into(),
        )),
    }
}

fn solid_color(value: &Evaluated) -> Result<Color> {
    match value {
        Evaluated::Color(color) | Evaluated::Paint(Paint::Solid(color)) => Ok(*color),
        Evaluated::Paint(_) => Err(Error::Data("mix requires two usable solid colors".into())),
    }
}

fn missing_material(property: &str, material: &str) -> Error {
    Error::Data(format!("after_scale {property} requires an enabled {material} material").into())
}
