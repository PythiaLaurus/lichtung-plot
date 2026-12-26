//! Shared preparation pass for `Area`, `Ribbon`, and `FillBetween`.

use std::collections::HashMap;

use super::geometry::{build_pair_faces, SignFilter, SourceCoord, SourcePoint};
use super::{
    AxisCurve, FillCondition, FillGroup, FillInterpolate, FillSpan, PreparedFill,
    PreparedFillResult,
};
use crate::alpha::{AlphaTarget, AlphaUnitKind};
use crate::builder::PlotDescription;
use crate::coordinates::{AxisScale, AxisValue, Orientation};
use crate::data::category::CategoryKey;
use crate::data::{AxisValues, CollectivePair, PlotData, QuantityValues, RawKey};
use crate::input::PlotInput;
use crate::orchestrator::registration::PreparedCategorySource;
use crate::units::{Converter, Unit};
use crate::{BooleanValues, Error, NumericValues, Result};

fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
}

fn validate_scale_domain(
    family: &str,
    scale: &AxisScale,
    value: f64,
    what: &str,
    default_zero_baseline: bool,
) -> Result<()> {
    if scale.forward(value).is_err() {
        if default_zero_baseline {
            return Err(Error::Data(
                format!(
                    "{family}: nonlinear value axis cannot use default baseline {value}; specify an explicit in-domain baseline"
                )
                .into(),
            ));
        }
        return Err(Error::Data(
            format!("{family}: {what} {value} is outside the configured axis scale domain").into(),
        ));
    }
    Ok(())
}

/// Read one optional response observation (`±inf` errors, `None` and `NaN` yield `None`).
pub(super) fn read_optional_response(
    col: &NumericValues,
    parent_slot: usize,
    source_row: usize,
    family: &str,
    role: &str,
) -> Result<Option<f64>> {
    match col.get(parent_slot) {
        Some(Some(value)) if value.is_infinite() => Err(Error::Data(
            format!("{family}: {role} contains infinite value {value} at source row {source_row}")
                .into(),
        )),
        Some(Some(value)) if value.is_nan() => Ok(None),
        Some(value) => Ok(value),
        None => Err(Error::Data(
            format!("{family}: {role} is shorter than source row {source_row}").into(),
        )),
    }
}

pub(super) fn convert_to_common_source(
    chart: &PlotDescription,
    resp_side: usize,
    family: &str,
    role: &str,
    from: Option<&Unit>,
    common: Option<&Unit>,
) -> Result<Option<Converter>> {
    match (from, common) {
        (Some(from), Some(common)) => {
            if from.same_representation(common) || from.completes_temperature_with(common) {
                Ok(None)
            } else {
                Ok(Some(
                    from.converter_in(common, chart.axis_equivalency(resp_side))?,
                ))
            }
        }
        (Some(from), None) => Err(Error::Data(
            format!(
                "{family}: {role} has unit {}, but the value axis has no declared unit",
                from.expression()
            )
            .into(),
        )),
        (None, _) => Ok(None),
    }
}

fn resolve_display_converter(
    chart: &PlotDescription,
    side: usize,
    common_source: Option<&Unit>,
) -> Result<Option<Converter>> {
    let Some(target) = chart.payload.axes[side].effective_unit() else {
        return Ok(None);
    };
    let Some(source) = common_source.or_else(|| chart.source_unit(side)) else {
        return Ok(None);
    };
    if source.same_representation(target) {
        return Ok(None);
    }
    let map = source.converter_in(target, chart.axis_equivalency(side))?;
    Ok(Some(map))
}

fn resolve_scalar_baseline(
    chart: &PlotDescription,
    resp_side: usize,
    common_source: Option<&Unit>,
    family: &str,
    value: &AxisValue,
    unit: Option<&Unit>,
) -> Result<f64> {
    let AxisValue::Numeric(raw) = value else {
        return Err(Error::Data(
            format!(
                "{family}: baseline requires numeric values, got {}",
                value.type_name()
            )
            .into(),
        ));
    };
    if !raw.is_finite() {
        return Err(Error::Data(
            format!("{family}: baseline constant must be finite, got {raw}").into(),
        ));
    }
    let conv = convert_to_common_source(chart, resp_side, family, "baseline", unit, common_source)?;
    match conv {
        Some(conv) => conv.convert(*raw),
        None => Ok(*raw),
    }
}

pub(super) fn resolve_area_baseline_column(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    resp_side: usize,
    common_source: Option<&Unit>,
    family: &str,
) -> Result<(Vec<Option<f64>>, bool)> {
    let count = data.height();
    let Some(declaration) = chart.bar_baseline_spec() else {
        return Ok((vec![Some(0.0); count], true));
    };

    if let Some(constant) = declaration.get_constant() {
        let val = resolve_scalar_baseline(
            chart,
            resp_side,
            common_source,
            family,
            constant,
            declaration.get_unit(),
        )?;
        return Ok((vec![Some(val); count], false));
    }

    let Some(values) = declaration.get_values() else {
        return Err(Error::Data(
            format!("{family}: baseline has neither constant nor bound values").into(),
        ));
    };

    match values {
        QuantityValues::Scalar(value) => {
            let val = resolve_scalar_baseline(
                chart,
                resp_side,
                common_source,
                family,
                value,
                declaration.get_unit(),
            )?;
            Ok((vec![Some(val); count], false))
        }
        QuantityValues::Vector(axis) => {
            let AxisValues::Numeric(column) = axis else {
                return Err(Error::Data(
                    format!(
                        "{family}: baseline requires numeric values, got {}",
                        axis.name()
                    )
                    .into(),
                ));
            };
            let parent_len = chart.row_count();
            if column.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "{family}: baseline has {} rows for {} observations",
                        column.len(),
                        parent_len
                    )
                    .into(),
                ));
            }
            let base_conv = convert_to_common_source(
                chart,
                resp_side,
                family,
                "baseline",
                column.get_unit(),
                common_source,
            )?;
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let val = read_optional_response(
                    column,
                    parent_slot,
                    data.source_row(row),
                    family,
                    "baseline",
                )?;
                let converted = match (val, &base_conv) {
                    (Some(v), Some(conv)) => Some(conv.convert(v)?),
                    (v, _) => v,
                };
                out.push(converted);
            }
            Ok((out, false))
        }
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => Err(Error::Data(
            format!(
                "{family}: baseline accepts a scalar constant or observation-aligned numeric values"
            )
            .into(),
        )),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "validated category indices are bounded source level counts"
)]
fn categorical_center(index: usize) -> f64 {
    index as f64 + 0.5
}

struct ExtractedFills<'a> {
    x: &'a AxisValues,
    first: &'a NumericValues,
    second: Option<&'a NumericValues>,
    mask: Option<&'a BooleanValues>,
    filter: SignFilter,
    ordered_bounds: bool,
    first_role: &'static str,
    second_role: &'static str,
}

fn extract_input(chart: &PlotDescription) -> Result<ExtractedFills<'_>> {
    match chart.input_ref() {
        PlotInput::Horizon { x, value } | PlotInput::Area { x, value } => Ok(ExtractedFills {
            x,
            first: value,
            second: None,
            mask: None,
            filter: SignFilter::All,
            ordered_bounds: false,
            first_role: "value",
            second_role: "baseline",
        }),
        PlotInput::Ribbon {
            x,
            lower,
            upper,
            mask,
        } => Ok(ExtractedFills {
            x,
            first: upper,
            second: Some(lower),
            mask: mask.as_ref(),
            filter: SignFilter::All,
            ordered_bounds: true,
            first_role: "upper",
            second_role: "lower",
        }),
        PlotInput::FillBetween {
            x,
            first,
            second,
            condition,
        } => {
            let (filter, mask) = match condition {
                None => (SignFilter::All, None),
                Some(FillCondition::Above) => (SignFilter::Above, None),
                Some(FillCondition::Below) => (SignFilter::Below, None),
                Some(FillCondition::Mask(mask)) => (SignFilter::All, Some(mask)),
            };
            Ok(ExtractedFills {
                x,
                first,
                second: Some(second),
                mask,
                filter,
                ordered_bounds: false,
                first_role: "first",
                second_role: "second",
            })
        }
        _ => Err(Error::Render(
            "fills preparation requires Horizon, Area, Ribbon, or FillBetween input".into(),
        )),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "unified preparation resolves axes, units, groups, source-space spans, and display conversion in one pass"
)]
pub(super) fn prepare_fills(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    facet_conditions: Option<&[String]>,
    collectives: Option<&[CollectivePair]>,
    trained: &mut Option<std::sync::Arc<super::HorizonResult>>,
) -> Result<PreparedFillResult> {
    data.validate_row_source()?;
    let kind = chart.kind();
    let family = kind.name();
    let extracted = extract_input(chart)?;
    let orientation = chart.fill_orientation_spec();
    let interpolate = chart.fill_interpolate_spec();
    let order = chart.payload.axis_order;

    let parent_len = extracted.x.len();
    if extracted.first.len() != parent_len {
        return Err(Error::Data(
            format!(
                "{family}: x has {parent_len} rows but {} has {} rows",
                extracted.first_role,
                extracted.first.len()
            )
            .into(),
        ));
    }
    if let Some(second) = extracted.second {
        if second.len() != parent_len {
            return Err(Error::Data(
                format!(
                    "{family}: x has {parent_len} rows but {} has {} rows",
                    extracted.second_role,
                    second.len()
                )
                .into(),
            ));
        }
    }
    if let Some(mask) = extracted.mask {
        if mask.len() != parent_len {
            return Err(Error::Data(
                format!(
                    "{family}: where mask has {} rows for {parent_len} observations",
                    mask.len()
                )
                .into(),
            ));
        }
    }

    let height = data.height();
    if height == 0 {
        return Err(Error::Data(format!("{family}: no rows").into()));
    }

    // Physical axis sides: logical predictor is 0 (Vertical) or 1 (Horizontal), then axis_order.
    let pred_logical = usize::from(orientation == Orientation::Horizontal);
    let resp_logical = 1 - pred_logical;
    let pred_side = order.pair([0, 1])[pred_logical];
    let resp_side = order.pair([0, 1])[resp_logical];

    // Validate optional group/hue channels via the shared collective engine.
    let channels =
        crate::data::observed_collectives(data, chart.group_col(), chart.hue_col(), None, family)?;
    if channels.rows.len() != height {
        return Err(Error::Data(
            format!("{family}: aligned columns must have equal non-zero lengths").into(),
        ));
    }
    if chart.legend_group_values().is_some() {
        crate::data::group_key::StatisticalGroups::new(
            chart.legend_group_values(),
            chart.legend_hue_values(),
        )
        .validate_alias(
            chart.payload.overlay_row_mask.as_deref(),
            chart.source_row_map(),
        )?;
    }
    let hues = crate::data::source::collect_source(channels.hue_levels.iter().map(|label| {
        let source = chart.legend_hue_values().expect("prepared hue source");
        Ok(CategoryKey::from_raw(
            source.raw_field(),
            source.raw_category(label)?,
        ))
    }))?;
    chart.validate_categorical_colors(channels.hue_levels.iter().map(String::as_str))?;

    // Resolve predictor coordinates (numeric, temporal, or categorical/RawKey).
    let mut pred_coords: Vec<SourceCoord> = Vec::new();
    crate::data::source::reserve_source(&mut pred_coords, height)?;
    let mut category_source: Option<PreparedCategorySource> = None;

    match extracted.x {
        AxisValues::Numeric(col) => {
            for row in 0..height {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let raw = col.get(parent_slot).flatten().ok_or_else(|| {
                    Error::Data(
                        format!(
                            "{family}: x contains missing value at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    )
                })?;
                if !raw.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "{family}: x must be finite, got {raw} at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                pred_coords.push(SourceCoord::Numeric(raw));
            }
        }
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
            let owned = if data.temporal_axis(pred_side).is_none() {
                chart.prepared_temporal_axis(pred_side)?
            } else {
                None
            };
            let temporal = data
                .temporal_axis(pred_side)
                .or(owned.as_ref())
                .ok_or_else(|| {
                    Error::Render(format!("{family}: missing prepared temporal axis").into())
                })?;
            for row in 0..height {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let missing = || {
                    Error::Data(
                        format!(
                            "{family}: temporal x is missing at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    )
                };
                let exact = match extracted.x {
                    AxisValues::Date(col) => col
                        .get(parent_slot)
                        .flatten()
                        .map(|d| i128::from(d.days_since_epoch()))
                        .ok_or_else(missing)?,
                    AxisValues::Instant(col) => col
                        .get(parent_slot)
                        .flatten()
                        .map(crate::data::Timestamp::unix_ns)
                        .ok_or_else(missing)?,
                    AxisValues::Duration(col) => col
                        .get(parent_slot)
                        .flatten()
                        .map(crate::data::Duration::nanoseconds)
                        .ok_or_else(missing)?,
                    _ => unreachable!(),
                };
                let display = temporal.to_display(exact)?;
                if !display.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "{family}: temporal x at source row {} is not finite on display axis",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                pred_coords.push(SourceCoord::Temporal {
                    display,
                    exact,
                    origin: temporal.origin,
                    divisor: temporal.divisor,
                });
            }
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => {
            if interpolate == FillInterpolate::StepMid {
                return Err(Error::Data(
                    format!(
                        "{family}: interpolate=\"step_mid\" requires a numeric or temporal predictor axis; use \"linear\", \"step_pre\", or \"step_post\" on a categorical axis"
                    )
                    .into(),
                ));
            }
            let labels_cfg = chart.get_labels();
            let mut raw_levels: Vec<String> = Vec::new();
            let mut keys: Vec<RawKey> = Vec::new();
            let mut source_displays: Vec<Option<String>> = Vec::new();
            let mut index_by_raw: HashMap<String, usize> = HashMap::new();

            if let Some(shared) = facet_conditions {
                crate::data::source::reserve_source(&mut raw_levels, shared.len())?;
                for level in shared {
                    if !index_by_raw.contains_key(level.as_str()) {
                        let idx = raw_levels.len();
                        let copied = crate::data::source::copy_source_string(level)?;
                        let key = match extracted.x {
                            AxisValues::Category(cat) => cat
                                .key_for_level(level)
                                .or_else(|| {
                                    labels_cfg.captured_identity(level).map(|(k, _)| k.clone())
                                })
                                .unwrap_or_else(|| RawKey::from(level.as_str())),
                            AxisValues::Keys(kv) => kv
                                .levels()
                                .iter()
                                .find(|k| crate::labels::format_raw_key_identity(k) == *level)
                                .cloned()
                                .unwrap_or_else(|| RawKey::from(level.as_str())),
                            _ => RawKey::from(level.as_str()),
                        };
                        let display = labels_cfg
                            .source_explicit_display(&copied, &key)
                            .map(str::to_owned);
                        index_by_raw.insert(copied.clone(), idx);
                        raw_levels.push(copied);
                        keys.push(key);
                        source_displays.push(display);
                    }
                }
            }

            for row in 0..height {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let (raw_label, key) = match extracted.x {
                    AxisValues::Category(cat) => {
                        let raw = crate::data::strict_category_at(
                            cat,
                            parent_slot,
                            data.source_row(row),
                            family,
                        )?;
                        let key = cat
                            .key_at(parent_slot)
                            .or_else(|| labels_cfg.captured_identity(raw).map(|(k, _)| k.clone()))
                            .unwrap_or_else(|| RawKey::from(raw));
                        (raw.to_owned(), key)
                    }
                    AxisValues::Keys(kv) => {
                        let key = kv
                            .get(parent_slot)
                            .flatten()
                            .ok_or_else(|| {
                                Error::Data(
                                    format!(
                                        "{family}: x contains missing key at source row {}",
                                        data.source_row(row)
                                    )
                                    .into(),
                                )
                            })?
                            .clone();
                        let raw = crate::labels::format_raw_key_identity(&key);
                        (raw, key)
                    }
                    _ => unreachable!(),
                };
                let idx = if let Some(&existing) = index_by_raw.get(&raw_label) {
                    existing
                } else {
                    let idx = raw_levels.len();
                    let copied = crate::data::source::copy_source_string(&raw_label)?;
                    let display = labels_cfg
                        .source_explicit_display(&copied, &key)
                        .map(str::to_owned);
                    index_by_raw.insert(copied.clone(), idx);
                    raw_levels.push(copied);
                    keys.push(key);
                    source_displays.push(display);
                    idx
                };
                pred_coords.push(SourceCoord::Categorical(categorical_center(idx)));
            }
            category_source = Some(PreparedCategorySource {
                added_levels: 0,
                raw: raw_levels,
                keys,
                source_displays,
                ticks: Vec::new(),
            });
        }
    }

    // Resolve common source unit on the response axis and read both response curves.
    let resp_source_unit = chart
        .source_unit(resp_side)
        .or_else(|| extracted.first.get_unit())
        .or_else(|| extracted.second.and_then(NumericValues::get_unit))
        .cloned();

    let horizon = if kind == crate::plots::PlotKind::Horizon {
        if !matches!(axis_spec(chart, resp_side).scale, AxisScale::Linear) {
            return Err(Error::Data(
                "horizon: folded height requires a linear axis".into(),
            ));
        }
        if trained.is_none() {
            *trained = Some(crate::data::source::source_arc(super::horizon::train(
                chart,
                resp_side,
                resp_source_unit.as_ref(),
            )?)?);
        }
        trained.clone()
    } else {
        None
    };
    let first_to_common = convert_to_common_source(
        chart,
        resp_side,
        family,
        extracted.first_role,
        extracted.first.get_unit(),
        resp_source_unit.as_ref(),
    )?;
    let second_to_common = if let Some(second) = extracted.second {
        convert_to_common_source(
            chart,
            resp_side,
            family,
            extracted.second_role,
            second.get_unit(),
            resp_source_unit.as_ref(),
        )?
    } else {
        None
    };

    let mut y1_source: Vec<Option<f64>> = Vec::new();
    crate::data::source::reserve_source(&mut y1_source, height)?;
    for row in 0..height {
        crate::operation::check()?;
        let parent_slot = data.row_index(row);
        let raw = read_optional_response(
            extracted.first,
            parent_slot,
            data.source_row(row),
            family,
            extracted.first_role,
        )?;
        let converted = match (raw, &first_to_common) {
            (Some(v), Some(conv)) => Some(conv.convert(v)?),
            (v, _) => v,
        };
        y1_source.push(converted);
    }

    let (y2_source, default_zero_baseline) = if let Some(second) = extracted.second {
        let mut out = Vec::new();
        crate::data::source::reserve_source(&mut out, height)?;
        for row in 0..height {
            crate::operation::check()?;
            let parent_slot = data.row_index(row);
            let raw = read_optional_response(
                second,
                parent_slot,
                data.source_row(row),
                family,
                extracted.second_role,
            )?;
            let converted = match (raw, &second_to_common) {
                (Some(v), Some(conv)) => Some(conv.convert(v)?),
                (v, _) => v,
            };
            out.push(converted);
        }
        (out, false)
    } else {
        resolve_area_baseline_column(chart, data, resp_side, resp_source_unit.as_ref(), family)?
    };

    // Enforce Ribbon ordered bounds (`lower <= upper`) in original source units!
    if extracted.ordered_bounds {
        for row in 0..height {
            if let (Some(upper), Some(lower)) = (y1_source[row], y2_source[row]) {
                if lower > upper {
                    return Err(Error::Data(
                        format!(
                            "ribbon: source row {} must satisfy lower <= upper (got lower={lower}, upper={upper})",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
            }
        }
    }

    // Display unit converters (applied AFTER source-space crossings & midpoints!).
    let pred_source_unit = chart
        .source_unit(pred_side)
        .or_else(|| extracted.x.as_numeric().and_then(NumericValues::get_unit))
        .cloned();
    let pred_converter = if extracted.x.as_numeric().is_some() {
        resolve_display_converter(chart, pred_side, pred_source_unit.as_ref())?
    } else {
        None
    };
    let resp_converter = resolve_display_converter(chart, resp_side, resp_source_unit.as_ref())?;

    if horizon.is_some()
        && resp_converter
            .as_ref()
            .is_some_and(|c| !c.is_affine() || c.is_decreasing())
    {
        return Err(Error::Data(
            "horizon: folded differences require an increasing affine unit conversion".into(),
        ));
    }
    let pred_curve = match &pred_converter {
        Some(map) if !map.is_affine() => Some(AxisCurve {
            map: map.clone(),
            inverse: map.inverse()?,
        }),
        _ => None,
    };
    let resp_curve = match &resp_converter {
        Some(map) if !map.is_affine() => Some(AxisCurve {
            map: map.clone(),
            inverse: map.inverse()?,
        }),
        _ => None,
    };

    let convert_pred = |v: f64| -> Result<f64> {
        match &pred_converter {
            Some(conv) => conv.convert(v),
            None => Ok(v),
        }
    };
    let convert_resp = |v: f64| -> Result<f64> {
        match &resp_converter {
            Some(conv) if horizon.is_some() => conv.signed_difference(v),
            Some(conv) => conv.convert(v),
            None => Ok(v),
        }
    };

    let pred_scale = &axis_spec(chart, pred_side).scale;
    let resp_scale = &axis_spec(chart, resp_side).scale;

    // Group partitioning using the shared collective pattern from Line.
    let identities = if horizon.is_some() {
        channels.identities.as_slice()
    } else {
        collectives.unwrap_or(&channels.identities)
    };
    let group_levels = &channels.group_levels;
    let collective = chart.line_uses_hue_partition();
    let group_count = if collective {
        identities.len()
    } else if chart.group_col().is_none() {
        1
    } else {
        group_levels.len()
    };

    let compare_pred = |a: usize, b: usize| -> std::cmp::Ordering {
        match (pred_coords[a], pred_coords[b]) {
            (SourceCoord::Temporal { exact: ea, .. }, SourceCoord::Temporal { exact: eb, .. }) => {
                ea.cmp(&eb)
            }
            (ca, cb) => ca
                .value()
                .partial_cmp(&cb.value())
                .expect("finite predictor"),
        }
    };

    let fill_alpha = chart.prepare_collective_alpha(
        AlphaTarget::Fill,
        AlphaUnitKind::Series,
        true,
        data.facet_selector()?,
    )?;

    let mut buckets: Vec<Vec<usize>> = Vec::new();
    crate::data::source::reserve_source(&mut buckets, group_count)?;
    for _ in 0..group_count {
        buckets.push(Vec::new());
    }
    if !collective && chart.group_col().is_none() {
        if let Some(bucket) = buckets.first_mut() {
            crate::data::source::reserve_source(bucket, height)?;
            for row in 0..height {
                crate::operation::check()?;
                bucket.push(row);
            }
        }
    } else {
        let mut bucket_index: HashMap<(Option<&str>, Option<&str>), usize> =
            HashMap::with_capacity(group_count);
        for index in 0..group_count {
            crate::operation::check()?;
            let key = if collective {
                let identity = identities.get(index).expect("collective fill group");
                (identity.group.as_deref(), identity.hue.as_deref())
            } else {
                (group_levels.get(index).map(String::as_str), None)
            };
            bucket_index.insert(key, index);
        }
        for row in 0..height {
            crate::operation::check()?;
            let key = (
                channels.rows[row].group.as_deref(),
                collective
                    .then(|| channels.rows[row].hue.as_deref())
                    .flatten(),
            );
            if let Some(&index) = bucket_index.get(&key) {
                crate::data::source::push_source(&mut buckets[index], row)?;
            }
        }
    }

    let mut caps = Vec::new();
    if let Some(h) = &horizon {
        for (i, pred) in pred_coords.iter().enumerate() {
            crate::operation::check()?;
            let slot = data.row_index(i);
            if let Ok(j) = h
                .observations
                .binary_search_by_key(&slot, |r| r.parent_slot)
            {
                let row = &h.observations[j];
                if row.saturated {
                    let band = super::horizon::Band {
                        index: h.spec.bands - 1,
                        negative: row.deviation < 0.,
                    };
                    crate::data::source::push_source(
                        &mut caps,
                        (
                            convert_pred(pred.value())?,
                            convert_resp(h.band_width)? * band.direction(h),
                            slot,
                            band,
                        ),
                    )?;
                }
            }
        }
    }
    let mut groups = Vec::new();
    crate::data::source::reserve_source(&mut groups, group_count)?;
    let mut pred_min = f64::INFINITY;
    let mut pred_max = f64::NEG_INFINITY;
    let mut resp_min = f64::INFINITY;
    let mut resp_max = f64::NEG_INFINITY;
    let mut complete_count = 0_usize;

    for (index, mut rows) in buckets.into_iter().enumerate() {
        crate::operation::check()?;
        if rows.is_empty() {
            continue;
        }
        let (group_label, hue_label) = if collective {
            let identity = identities.get(index).expect("collective fill group");
            (identity.group.as_deref(), identity.hue.as_deref())
        } else {
            (group_levels.get(index).map(String::as_str), None)
        };
        crate::data::source::sort_source_by(&mut rows, |a, b| compare_pred(*a, *b))?;

        let identity = CollectivePair {
            group: group_label
                .map(crate::data::source::copy_source_string)
                .transpose()?,
            hue: hue_label
                .map(crate::data::source::copy_source_string)
                .transpose()?,
        };
        if let Some(pair) = rows
            .windows(2)
            .find(|pair| compare_pred(pair[0], pair[1]).is_eq())
        {
            return Err(Error::Data(
                format!(
                    "{family}: duplicate x value within series {} at source rows {} and {}",
                    identity.description(channels.collapsed),
                    data.source_row(pair[0]),
                    data.source_row(pair[1]),
                )
                .into(),
            ));
        }

        // Split into contiguous valid runs separated by missing responses (`None` / `NaN`).
        let mut runs: Vec<Vec<SourcePoint>> = Vec::new();
        let mut current_run: Vec<SourcePoint> = Vec::new();
        for &row in &rows {
            crate::operation::check()?;
            let (Some(y1), Some(y2)) = (y1_source[row], y2_source[row]) else {
                if !current_run.is_empty() {
                    runs.push(std::mem::take(&mut current_run));
                }
                continue;
            };
            let parent_slot = data.row_index(row);
            let disp_x = convert_pred(pred_coords[row].value())?;
            let (disp_y1, disp_y2) = if let Some(h) = &horizon {
                let w = convert_resp(h.band_width)?;
                (
                    w,
                    if h.spec.negative == super::HorizonNegative::Below {
                        -w
                    } else {
                        0.
                    },
                )
            } else {
                (convert_resp(y1)?, convert_resp(y2)?)
            };
            if category_source.is_none() {
                validate_scale_domain(family, pred_scale, disp_x, "x", false)?;
            }
            validate_scale_domain(family, resp_scale, disp_y1, extracted.first_role, false)?;
            validate_scale_domain(
                family,
                resp_scale,
                disp_y2,
                extracted.second_role,
                default_zero_baseline,
            )?;

            pred_min = pred_min.min(disp_x);
            pred_max = pred_max.max(disp_x);
            resp_min = resp_min.min(disp_y1).min(disp_y2);
            resp_max = resp_max.max(disp_y1).max(disp_y2);
            complete_count += 1;

            let mask_true = extracted
                .mask
                .is_none_or(|mask| mask.get(parent_slot).flatten() == Some(true));
            current_run.push(SourcePoint {
                x: pred_coords[row],
                y1,
                y2,
                mask_true,
                parent_slot,
            });
        }
        if !current_run.is_empty() {
            runs.push(current_run);
        }

        let mut source_faces = Vec::new();
        for run in &runs {
            for pair in run.windows(2) {
                crate::operation::check()?;
                if let Some(h) = &horizon {
                    h.faces([&pair[0], &pair[1]], interpolate, &mut source_faces)?;
                } else {
                    build_pair_faces(
                        &pair[0],
                        &pair[1],
                        interpolate,
                        extracted.filter,
                        extracted.mask.is_some(),
                        &mut source_faces,
                    )?;
                }
            }
        }

        let mut spans = Vec::new();
        crate::data::source::reserve_source(&mut spans, source_faces.len())?;
        let keep_source = pred_curve.is_some() || resp_curve.is_some();
        for face in source_faces {
            let mut display_face = Vec::with_capacity(face.vertices.len());
            let mut curve_face = keep_source.then(|| Vec::with_capacity(face.vertices.len()));
            for &[sx, sy] in &face.vertices {
                let dx = convert_pred(sx)?;
                let dy = convert_resp(sy)?;
                if category_source.is_none() {
                    validate_scale_domain(family, pred_scale, dx, "x", false)?;
                }
                validate_scale_domain(family, resp_scale, dy, "value", false)?;
                pred_min = pred_min.min(dx);
                pred_max = pred_max.max(dx);
                resp_min = resp_min.min(dy);
                resp_max = resp_max.max(dy);
                display_face.push([dx, dy]);
                if let Some(cf) = &mut curve_face {
                    cf.push([
                        if pred_curve.is_some() { sx } else { dx },
                        if resp_curve.is_some() { sy } else { dy },
                    ]);
                }
            }
            spans.push(FillSpan {
                band: face.band,
                display_face,
                source_face: curve_face,
                parent_slots: face.parent_slots,
            });
        }

        let key = crate::elements::ops::primary_row_group_key(chart, data.row_index(rows[0]));
        let hue_key = identity
            .hue
            .as_ref()
            .and_then(|h| hues.iter().find(|k| k.as_ref().value == h).cloned());
        let alpha = fill_alpha.collective(chart, &identity)?;
        groups.push(FillGroup {
            key,
            identity,
            hue_key,
            spans,
            fill_alpha: alpha,
        });
    }

    if let Some(h) = &horizon {
        let w = convert_resp(h.band_width)?;
        resp_min = if h.spec.negative == super::HorizonNegative::Below {
            -w
        } else {
            0.
        };
        resp_max = w;
        if complete_count == 0 {
            for x in &pred_coords {
                crate::operation::check()?;
                let v = convert_pred(x.value())?;
                pred_min = pred_min.min(v);
                pred_max = pred_max.max(v);
            }
        }
    } else if complete_count == 0 {
        return Err(Error::Data(
            format!("{family}: no complete observations").into(),
        ));
    }

    let pred_range = if let Some(cats) = &category_source {
        #[expect(
            clippy::cast_precision_loss,
            reason = "validated category count fits f64"
        )]
        (0.0, cats.raw.len() as f64)
    } else {
        (pred_min, pred_max)
    };
    let resp_range = (resp_min, resp_max);
    let logical_ranges = match orientation {
        Orientation::Vertical => [pred_range, resp_range],
        Orientation::Horizontal => [resp_range, pred_range],
    };
    let ranges = order.pair(logical_ranges);

    let logical_cats = match orientation {
        Orientation::Vertical => [category_source, None],
        Orientation::Horizontal => [None, category_source],
    };
    let categories = order.pair(logical_cats);

    let prepared = PreparedFill {
        caps,
        horizon,
        kind,
        orientation,
        order,
        groups,
        ranges,
        pred_curve,
        resp_curve,
    };

    Ok((prepared, ranges, categories, hues))
}
