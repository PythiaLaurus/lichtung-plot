//! Standalone Dotplot (`27bo`) and Equal-Probability Quantile Dotplot (`G13`) family.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{
    alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind},
    builder::PlotDescription,
    coordinates::{DataCoordinate, DataPosition, NumericCoordinate, Orientation},
    data::{
        category::CategoryKey,
        group_key::CollectiveKeys,
        source::{push_source, reserve_source, sort_source_by},
        CollectivePair, DataRole, GroupKey, PlotData, RawKey, SourceMembers,
    },
    decorations::legend::source::{GuideSourceKey, PointRole},
    elements::{
        model::LocalEditRecord,
        primary_emit::{with_mark_tag, PrimaryMarkTag},
        ElementRole, MemberKey, RepeatBase,
    },
    input::{
        dotplot::{checked_exact_count, DotplotInput, QuantileDotLayout, StackDirection},
        samples::SampleSources,
        PlotInput,
    },
    layout::{interior::MeasuredCoordinateMarks, panel::AxisSide},
    orchestrator::elements_draw::build_marker_path_css,
    plots::position::PositionKind,
    render::{
        backend::{with_clip, Backend},
        vector::{CanonicalSvgPaint, CanonicalVectorPath, FrozenPath},
    },
    spec::{BinClosure, PlotMeasureContext},
    stats::{FitWeights, ScientificResult},
    style::{PointShape, Stroke, StyleOverride},
    theme::{AccentColors, CategoryColors},
    units::{Converter, Unit},
    Color, Error, NumericValues, Result,
};

pub(crate) mod binning;
pub(crate) mod quantiles;
pub(crate) mod result;

pub(crate) use binning::DotplotPlan;
pub use result::{DotplotResult, QuantileDotResult};

/// Value axis logical index (`0` for horizontal dotplot, `1` for vertical dotplot).
pub(crate) const fn value_axis_index(orientation: Orientation) -> usize {
    match orientation {
        Orientation::Horizontal => 0,
        Orientation::Vertical => 1,
    }
}

#[derive(Debug)]
struct PreparedDot {
    display_value: f64,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    member_key: Option<MemberKey>,
    source_bin_slot: Option<usize>,
    alpha: ObservationAlpha,
}

#[derive(Debug)]
struct PreparedBin {
    center_display: f64,
    bounds_display: Option<(f64, f64)>,
    dots: Vec<PreparedDot>,
    source_slots: Vec<usize>,
}

#[derive(Debug)]
struct BinnedGroup {
    group_key: Option<GroupKey>,
    hue_label: Option<String>,
    bins: Vec<PreparedBin>,
}

#[derive(Debug)]
struct PreparedQuantileDot {
    probability: f64,
    display_value: f64,
    mass: f64,
    member_key: MemberKey,
    supplied_slot: Option<usize>,
    alpha: ObservationAlpha,
}

#[derive(Debug)]
struct QuantileGroup {
    group_key: Option<GroupKey>,
    hue_label: Option<String>,
    sample_count: Option<usize>,
    sample_slots: Vec<usize>,
    dots: Vec<PreparedQuantileDot>,
}

#[derive(Debug)]
enum PreparedMode {
    Binned(Vec<BinnedGroup>),
    Quantiles(Vec<QuantileGroup>),
}

/// Minimum distinct dot radius (CSS px) before reporting a specialized geometry fit failure.
const MIN_DOT_RADIUS_PX: f64 = 0.5;

#[derive(Debug)]
pub(crate) struct PreparedDotplot {
    orientation: Orientation,
    mode: PreparedMode,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
    max_stack: usize,
    stack_direction: StackDirection,
    dot_size: f64,
    stack_ratio: f64,
    layout: QuantileDotLayout,
    position: Option<PositionKind>,
    display_unit: Option<Unit>,
    bin_width: Option<f64>,
    closure: Option<BinClosure>,
    has_supplied_bins: bool,
    has_supplied_edges: bool,
    has_supplied_quantiles: bool,
}

type PreparedDotplotOutput = (PreparedDotplot, Vec<CategoryKey>);
type GroupedRows = Vec<(CollectivePair, Vec<usize>)>;

fn strict_numeric_at(
    values: &NumericValues,
    slot: usize,
    row_id: Option<usize>,
    label: &str,
) -> Result<f64> {
    let val = values.get(slot).flatten().ok_or_else(|| {
        let id = row_id.map_or_else(String::new, |r| format!(" (row ID {r})"));
        Error::Data(format!("{label}: missing value at slot {slot}{id}").into())
    })?;
    if !val.is_finite() {
        let id = row_id.map_or_else(String::new, |r| format!(" (row ID {r})"));
        return Err(Error::Data(
            format!("{label}: value must be finite at slot {slot}{id}, got {val}").into(),
        ));
    }
    Ok(val)
}

fn dotplot_converter(chart: &PlotDescription, value_side: usize) -> Result<Option<Converter>> {
    let target = chart.payload.axes[value_side].effective_unit();
    let Some(source) = chart.source_unit(value_side) else {
        if target.is_some() {
            return Err(Error::Data(
                "dotplot requires a source unit before converting to a target unit".into(),
            ));
        }
        return Ok(None);
    };
    source
        .converter_in(target.unwrap_or(source), chart.axis_equivalency(value_side))
        .map(Some)
}

fn convert_value(converter: Option<&Converter>, value: f64) -> Result<f64> {
    match converter {
        Some(c) => c.convert(value),
        None => Ok(value),
    }
}

fn validate_axis_scale(chart: &PlotDescription, side: usize, value: f64) -> Result<()> {
    chart.payload.axes[side]
        .scale
        .forward(value)
        .map_err(|err| Error::Data(format!("dotplot value axis: {err}").into()))?;
    Ok(())
}

fn collective_pair_at(
    chart: &PlotDescription,
    parent_slot: usize,
    row_id: Option<usize>,
) -> Result<(CollectivePair, Option<CategoryKey>)> {
    let group = chart
        .legend_group_values()
        .map(|col| {
            crate::data::strict_category_at(
                col,
                parent_slot,
                row_id.unwrap_or(parent_slot),
                "dotplot group",
            )
            .map(str::to_owned)
        })
        .transpose()?;
    let (hue, hue_key) = if let Some(col) = chart.legend_hue_values() {
        let label = crate::data::strict_category_at(
            col,
            parent_slot,
            row_id.unwrap_or(parent_slot),
            "dotplot hue",
        )?;
        let key = CategoryKey::from_raw(col.raw_field(), col.raw_category(label)?);
        (Some(label.to_owned()), Some(key))
    } else {
        (None, None)
    };
    Ok((CollectivePair { group, hue }, hue_key))
}

fn build_group_order(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
) -> Result<(GroupedRows, Vec<CategoryKey>)> {
    let mut buckets: HashMap<CollectivePair, usize> = HashMap::new();
    let mut groups: Vec<(CollectivePair, Vec<usize>)> = Vec::new();
    let mut hues: Vec<CategoryKey> = Vec::new();
    let mut seen_hues: HashSet<String> = HashSet::new();

    for local_row in 0..data.height() {
        crate::operation::check()?;
        let parent_slot = data.row_index(local_row);
        let row_id = chart.source_row_map().and_then(|sr| sr.get(parent_slot));
        let (id, hue_key) = collective_pair_at(chart, parent_slot, row_id)?;
        if let Some(hk) = hue_key {
            if seen_hues.insert(hk.token().to_owned()) {
                push_source(&mut hues, hk)?;
            }
        }
        if let Some(&idx) = buckets.get(&id) {
            push_source(&mut groups[idx].1, local_row)?;
        } else {
            let idx = groups.len();
            buckets.insert(id.clone(), idx);
            push_source(&mut groups, (id, vec![local_row]))?;
        }
    }
    Ok((groups, hues))
}

fn max_quantile_tie_count(dots: &[PreparedQuantileDot]) -> usize {
    let mut counts: HashMap<u64, usize> = HashMap::new();
    let mut best = 1usize;
    for dot in dots {
        let entry = counts.entry(dot.display_value.to_bits()).or_insert(0);
        *entry += 1;
        best = best.max(*entry);
    }
    best
}

fn single_obs_alpha(chart: &PlotDescription) -> Result<ObservationAlpha> {
    let prepared = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Single, &[])?;
    Ok(ObservationAlpha {
        slot: 0,
        source_row: 0,
        value: prepared.single()?,
    })
}

impl PreparedDotplot {
    #[expect(
        clippy::too_many_lines,
        reason = "prepares binned samples, supplied bins, sample quantiles, and supplied quantiles coherently"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        plan: Option<&DotplotPlan>,
    ) -> Result<PreparedDotplotOutput> {
        data.validate_row_source()?;
        let PlotInput::Dotplot(input) = chart.input_ref() else {
            return Err(Error::Render("dotplot: mismatched plot input".into()));
        };
        let spec = &chart.payload.dotplot;
        let rows_map = chart.configured_source_rows()?;
        spec.validate(input, rows_map)?;
        if !input.is_samples() && rows_map.is_some() {
            return Err(Error::Data(
                "dotplot: source_rows applies only to sample observations, not supplied bins or supplied quantiles"
                    .into(),
            ));
        }

        let orientation = spec.orientation;
        let value_side = value_axis_index(orientation);
        let stack_side = 1 - value_side;
        let converter = dotplot_converter(chart, value_side)?;
        let display_unit = converter.as_ref().map(|c| c.target().clone());
        let position = chart
            .payload
            .position
            .steps()
            .last()
            .map(crate::plots::Position::kind);

        let (grouped_rows, hues) = build_group_order(chart, data)?;
        let mut val_min = f64::INFINITY;
        let mut val_max = f64::NEG_INFINITY;
        let mut max_stack = 0usize;
        let mut update_bounds = |v: f64| -> Result<()> {
            validate_axis_scale(chart, value_side, v)?;
            val_min = val_min.min(v);
            val_max = val_max.max(v);
            Ok(())
        };

        let (mode, bin_width) = match input {
            DotplotInput::Samples { values, weights } if spec.quantiles.is_some() => {
                let k = spec.quantiles.expect("validated quantiles count");
                let alpha_single = single_obs_alpha(chart)?;
                let mut total_dots = 0usize;
                let mut q_groups = Vec::new();
                reserve_source(&mut q_groups, grouped_rows.len())?;

                for (identity, local_rows) in grouped_rows {
                    crate::operation::check()?;
                    binning::add_dot_budget(&mut total_dots, k)?;
                    let keys = CollectiveKeys::new(chart, &identity)?;
                    let group_key = keys.key();
                    let hue_label = identity.hue.clone();
                    let mut group_values = Vec::new();
                    let mut parent_slots = Vec::new();
                    reserve_source(&mut group_values, local_rows.len())?;
                    reserve_source(&mut parent_slots, local_rows.len())?;
                    for &local_row in &local_rows {
                        crate::operation::check()?;
                        let parent_slot = data.row_index(local_row);
                        let row_id = chart.source_row_map().and_then(|sr| sr.get(parent_slot));
                        let raw = strict_numeric_at(values, parent_slot, row_id, "dotplot value")?;
                        group_values.push(raw);
                        parent_slots.push(parent_slot);
                    }
                    let selected_weights: Option<FitWeights> = match weights {
                        Some(w) => Some(w.select(&parent_slots)?),
                        None => None,
                    };
                    let q_points = quantiles::compute_sample_quantiles(
                        &group_values,
                        selected_weights.as_ref(),
                        k,
                    )?;
                    let mut dots = Vec::new();
                    reserve_source(&mut dots, q_points.len())?;
                    for pt in q_points {
                        let disp = convert_value(converter.as_ref(), pt.value)?;
                        update_bounds(disp)?;
                        let mut mk = MemberKey::level(RawKey::Float(pt.probability))?;
                        if let Some(ref gk) = group_key {
                            mk = mk.group(gk.clone());
                        }
                        dots.push(PreparedQuantileDot {
                            probability: pt.probability,
                            display_value: disp,
                            mass: pt.mass,
                            member_key: mk,
                            supplied_slot: None,
                            alpha: alpha_single,
                        });
                    }
                    max_stack = max_stack.max(max_quantile_tie_count(&dots));
                    q_groups.push(QuantileGroup {
                        group_key,
                        hue_label,
                        sample_count: Some(parent_slots.len()),
                        sample_slots: parent_slots,
                        dots,
                    });
                }
                (PreparedMode::Quantiles(q_groups), None)
            }
            DotplotInput::Quantiles {
                probabilities,
                values,
            } => {
                let alpha_single = single_obs_alpha(chart)?;
                let mut total_dots = 0usize;
                let mut q_groups = Vec::new();
                reserve_source(&mut q_groups, grouped_rows.len())?;

                for (identity, local_rows) in grouped_rows {
                    crate::operation::check()?;
                    binning::add_dot_budget(&mut total_dots, local_rows.len())?;
                    let keys = CollectiveKeys::new(chart, &identity)?;
                    let group_key = keys.key();
                    let hue_label = identity.hue.clone();
                    let mut parent_slots = Vec::new();
                    let mut probs = Vec::new();
                    let mut vals = Vec::new();
                    reserve_source(&mut parent_slots, local_rows.len())?;
                    reserve_source(&mut probs, local_rows.len())?;
                    reserve_source(&mut vals, local_rows.len())?;
                    for &local_row in &local_rows {
                        crate::operation::check()?;
                        let parent_slot = data.row_index(local_row);
                        let p = probabilities.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "dotplot_quantiles: missing probability at slot {parent_slot}"
                                )
                                .into(),
                            )
                        })?;
                        let v = values.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!("dotplot_quantiles: missing value at slot {parent_slot}")
                                    .into(),
                            )
                        })?;
                        parent_slots.push(parent_slot);
                        probs.push(p);
                        vals.push(v);
                    }
                    let ctx_label = group_key.as_ref().map_or_else(
                        || "dotplot_quantiles".to_owned(),
                        |g| format!("dotplot_quantiles group {g:?}"),
                    );
                    let q_points = quantiles::prepare_supplied_group(
                        &parent_slots,
                        &probs,
                        &vals,
                        &ctx_label,
                    )?;
                    let mut dots = Vec::new();
                    reserve_source(&mut dots, q_points.len())?;
                    for pt in q_points {
                        let disp = convert_value(converter.as_ref(), pt.value)?;
                        update_bounds(disp)?;
                        let mut mk = MemberKey::level(RawKey::Float(pt.probability))?;
                        if let Some(ref gk) = group_key {
                            mk = mk.group(gk.clone());
                        }
                        dots.push(PreparedQuantileDot {
                            probability: pt.probability,
                            display_value: disp,
                            mass: pt.mass,
                            member_key: mk,
                            supplied_slot: pt.supplied_slot,
                            alpha: alpha_single,
                        });
                    }
                    max_stack = max_stack.max(max_quantile_tie_count(&dots));
                    q_groups.push(QuantileGroup {
                        group_key,
                        hue_label,
                        sample_count: None,
                        sample_slots: Vec::new(),
                        dots,
                    });
                }
                (PreparedMode::Quantiles(q_groups), None)
            }
            DotplotInput::Samples { values, weights } => {
                let local_plan = if plan.is_some() {
                    None
                } else {
                    DotplotPlan::train(chart)?
                };
                let active_plan = plan
                    .or(local_plan.as_ref())
                    .ok_or_else(|| Error::Render("dotplot: missing sample binning plan".into()))?;
                let alpha_prepared =
                    chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
                let is_freq = weights.is_some();
                let mut total_dots = 0usize;
                let mut b_groups = Vec::new();
                reserve_source(&mut b_groups, grouped_rows.len())?;

                for (identity, local_rows) in grouped_rows {
                    crate::operation::check()?;
                    let keys = CollectiveKeys::new(chart, &identity)?;
                    let group_key = keys.key();
                    let hue_label = identity.hue.clone();

                    let mut by_bin: BTreeMap<usize, (binning::AssignedBin, Vec<(usize, usize)>)> =
                        BTreeMap::new();
                    if let Some(&first_local) = local_rows.first() {
                        let first_parent = data.row_index(first_local);
                        if let Some((base_id, edges)) =
                            active_plan.histodot_bins_for_slot(first_parent)
                        {
                            for (j, win) in edges.windows(2).enumerate() {
                                let bin_id = base_id + j;
                                by_bin.entry(bin_id).or_insert_with(|| {
                                    (
                                        binning::AssignedBin {
                                            bin_id,
                                            center: win[0].midpoint(win[1]),
                                            lower: win[0],
                                            upper: win[1],
                                        },
                                        Vec::new(),
                                    )
                                });
                            }
                        }
                    }
                    for &local_row in &local_rows {
                        crate::operation::check()?;
                        let parent_slot = data.row_index(local_row);
                        let Some(assigned) = active_plan.assignment(parent_slot) else {
                            continue;
                        };
                        by_bin
                            .entry(assigned.bin_id)
                            .or_insert_with(|| (assigned, Vec::new()))
                            .1
                            .push((local_row, parent_slot));
                    }

                    let mut bins = Vec::new();
                    reserve_source(&mut bins, by_bin.len())?;
                    for (_bin_id, (assigned, mut members)) in by_bin {
                        crate::operation::check()?;
                        sort_source_by(&mut members, |a, b| {
                            let va = values.get(a.1).flatten().unwrap_or(0.0);
                            let vb = values.get(b.1).flatten().unwrap_or(0.0);
                            va.total_cmp(&vb).then_with(|| a.1.cmp(&b.1))
                        })?;
                        let center_display = convert_value(converter.as_ref(), assigned.center)?;
                        let lo_disp = convert_value(converter.as_ref(), assigned.lower)?;
                        let hi_disp = convert_value(converter.as_ref(), assigned.upper)?;
                        let bounds_display = Some((lo_disp.min(hi_disp), lo_disp.max(hi_disp)));
                        update_bounds(center_display)?;
                        update_bounds(lo_disp)?;
                        update_bounds(hi_disp)?;

                        let mut dots = Vec::new();
                        let mut source_slots = Vec::new();
                        for (local_row, parent_slot) in members {
                            crate::operation::check()?;
                            let row_id = chart.source_row_map().and_then(|sr| sr.get(parent_slot));
                            let freq =
                                binning::row_frequency(weights.as_ref(), parent_slot, row_id)?;
                            binning::add_dot_budget(&mut total_dots, freq)?;
                            // Zero-frequency rows participated in bin assignment, so retain
                            // them in the bin's scientific source_slots while drawing 0 dots.
                            push_source(&mut source_slots, parent_slot)?;
                            if freq == 0 {
                                continue;
                            }
                            let original_value =
                                strict_numeric_at(values, parent_slot, row_id, "dotplot value")?;
                            let display_value = convert_value(converter.as_ref(), original_value)?;
                            let alpha =
                                ObservationAlpha::resolve(data, &alpha_prepared, local_row)?;
                            for ordinal in 0..freq {
                                crate::operation::check()?;
                                let member_key = if is_freq {
                                    let base = match row_id {
                                        Some(id) => RepeatBase::RowId(id),
                                        None => RepeatBase::Member(Box::new(MemberKey::index([
                                            parent_slot,
                                        ])?)),
                                    };
                                    Some(MemberKey::repeat(base, ordinal)?)
                                } else {
                                    None
                                };
                                push_source(
                                    &mut dots,
                                    PreparedDot {
                                        display_value,
                                        row_slot: Some(parent_slot),
                                        row_id,
                                        member_key,
                                        source_bin_slot: None,
                                        alpha,
                                    },
                                )?;
                            }
                        }
                        source_slots.sort_unstable();
                        if !source_slots.is_empty()
                            || matches!(
                                spec.binning,
                                crate::input::dotplot::DotplotBinning::Histodot { .. }
                            )
                        {
                            max_stack = max_stack.max(dots.len());
                            bins.push(PreparedBin {
                                center_display,
                                bounds_display,
                                dots,
                                source_slots,
                            });
                        }
                    }
                    b_groups.push(BinnedGroup {
                        group_key,
                        hue_label,
                        bins,
                    });
                }
                let converted_width = active_plan.explicit_width.map(|w| {
                    if let Some(conv) = &converter {
                        if conv.is_affine() {
                            conv.source()
                                .difference()
                                .and_then(|s| {
                                    let t = conv.target().difference()?;
                                    s.converter_to(&t)?.convert(w)
                                })
                                .unwrap_or(w)
                        } else {
                            w
                        }
                    } else {
                        w
                    }
                });
                (PreparedMode::Binned(b_groups), converted_width)
            }
            DotplotInput::BinCenters { centers, counts } => {
                let alpha_single = single_obs_alpha(chart)?;
                let mut total_dots = 0usize;
                let mut b_groups = Vec::new();
                reserve_source(&mut b_groups, grouped_rows.len())?;

                for (identity, local_rows) in grouped_rows {
                    crate::operation::check()?;
                    let keys = CollectiveKeys::new(chart, &identity)?;
                    let group_key = keys.key();
                    let hue_label = identity.hue.clone();
                    let mut bins = Vec::new();
                    reserve_source(&mut bins, local_rows.len())?;
                    for &local_row in &local_rows {
                        crate::operation::check()?;
                        let parent_slot = data.row_index(local_row);
                        let raw_center = centers.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!("dotplot_bins: missing center at bin {parent_slot}").into(),
                            )
                        })?;
                        let raw_count = counts.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!("dotplot_bins: missing count at bin {parent_slot}").into(),
                            )
                        })?;
                        let count = checked_exact_count(
                            raw_count,
                            &format!("dotplot_bins bin {parent_slot}"),
                        )?;
                        binning::add_dot_budget(&mut total_dots, count)?;
                        let center_display = convert_value(converter.as_ref(), raw_center)?;
                        update_bounds(center_display)?;
                        let base_key = MemberKey::index([parent_slot])?;
                        let mut dots = Vec::new();
                        reserve_source(&mut dots, count)?;
                        for ordinal in 0..count {
                            crate::operation::check()?;
                            let mut mk = MemberKey::repeat(base_key.clone(), ordinal)?;
                            if let Some(ref gk) = group_key {
                                mk = mk.group(gk.clone());
                            }
                            dots.push(PreparedDot {
                                display_value: center_display,
                                row_slot: None,
                                row_id: None,
                                member_key: Some(mk),
                                source_bin_slot: Some(parent_slot),
                                alpha: alpha_single,
                            });
                        }
                        max_stack = max_stack.max(count);
                        bins.push(PreparedBin {
                            center_display,
                            bounds_display: None,
                            dots,
                            source_slots: vec![parent_slot],
                        });
                    }
                    b_groups.push(BinnedGroup {
                        group_key,
                        hue_label,
                        bins,
                    });
                }
                (PreparedMode::Binned(b_groups), None)
            }
            DotplotInput::BinEdges { edges, counts } => {
                let alpha_single = single_obs_alpha(chart)?;
                let mut total_dots = 0usize;
                let mut b_groups = Vec::new();
                reserve_source(&mut b_groups, grouped_rows.len())?;

                for (identity, local_rows) in grouped_rows {
                    crate::operation::check()?;
                    let keys = CollectiveKeys::new(chart, &identity)?;
                    let group_key = keys.key();
                    let hue_label = identity.hue.clone();
                    let mut bins = Vec::new();
                    reserve_source(&mut bins, local_rows.len())?;
                    for &local_row in &local_rows {
                        crate::operation::check()?;
                        let parent_slot = data.row_index(local_row);
                        let raw_lo = edges.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "dotplot_bin_edges: missing lower edge at bin {parent_slot}"
                                )
                                .into(),
                            )
                        })?;
                        let raw_hi = edges.get(parent_slot + 1).flatten().ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "dotplot_bin_edges: missing upper edge at bin {parent_slot}"
                                )
                                .into(),
                            )
                        })?;
                        let raw_center = raw_lo.midpoint(raw_hi);
                        let raw_count = counts.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!("dotplot_bin_edges: missing count at bin {parent_slot}")
                                    .into(),
                            )
                        })?;
                        let count = checked_exact_count(
                            raw_count,
                            &format!("dotplot_bin_edges bin {parent_slot}"),
                        )?;
                        binning::add_dot_budget(&mut total_dots, count)?;
                        let lo_disp = convert_value(converter.as_ref(), raw_lo)?;
                        let hi_disp = convert_value(converter.as_ref(), raw_hi)?;
                        let center_display = convert_value(converter.as_ref(), raw_center)?;
                        update_bounds(lo_disp)?;
                        update_bounds(hi_disp)?;
                        update_bounds(center_display)?;
                        let base_key = MemberKey::bin(raw_lo, raw_hi)?;
                        let mut dots = Vec::new();
                        reserve_source(&mut dots, count)?;
                        for ordinal in 0..count {
                            crate::operation::check()?;
                            let mut mk = MemberKey::repeat(base_key.clone(), ordinal)?;
                            if let Some(ref gk) = group_key {
                                mk = mk.group(gk.clone());
                            }
                            dots.push(PreparedDot {
                                display_value: center_display,
                                row_slot: None,
                                row_id: None,
                                member_key: Some(mk),
                                source_bin_slot: Some(parent_slot),
                                alpha: alpha_single,
                            });
                        }
                        max_stack = max_stack.max(count);
                        bins.push(PreparedBin {
                            center_display,
                            bounds_display: Some((lo_disp.min(hi_disp), lo_disp.max(hi_disp))),
                            dots,
                            source_slots: vec![parent_slot],
                        });
                    }
                    b_groups.push(BinnedGroup {
                        group_key,
                        hue_label,
                        bins,
                    });
                }
                (PreparedMode::Binned(b_groups), None)
            }
        };

        if let PreparedMode::Binned(ref b_groups) = mode {
            let stacking_across_groups =
                b_groups.len() > 1 && matches!(position, None | Some(PositionKind::Stack));
            if stacking_across_groups {
                let mut combined: HashMap<u64, usize> = HashMap::new();
                for g in b_groups {
                    for b in &g.bins {
                        let key = b.center_display.to_bits();
                        let entry = combined.entry(key).or_insert(0);
                        *entry = entry.saturating_add(b.dots.len());
                        max_stack = max_stack.max(*entry);
                    }
                }
            }
        }

        if !val_min.is_finite() || !val_max.is_finite() {
            val_min = 0.0;
            val_max = 1.0;
        } else if (val_max - val_min).abs() == 0.0 {
            let pad = if val_min.abs() > 0.0 {
                val_min.abs() * 0.1
            } else {
                0.5
            };
            val_min -= pad;
            val_max += pad;
        }
        let mut ranges = [None, None];
        ranges[value_side] = Some((val_min, val_max));
        // The stacking axis is virtual/unmeasured so it never pollutes independent
        // overlay host ranges or pretends to be a physical measurement.
        let _ = stack_side;

        Ok((
            Self {
                orientation,
                mode,
                ranges,
                max_stack,
                stack_direction: spec.stack_direction,
                dot_size: spec.dot_size,
                stack_ratio: spec.stack_ratio,
                layout: spec.layout,
                position,
                display_unit,
                bin_width,
                closure: binning::active_closure(input, &spec.binning, spec.quantiles),
                has_supplied_bins: input.is_supplied_bins(),
                has_supplied_edges: matches!(input, DotplotInput::BinEdges { .. }),
                has_supplied_quantiles: input.is_supplied_quantiles(),
            },
            hues,
        ))
    }

    pub(crate) fn primary_mark_count(&self) -> usize {
        match &self.mode {
            PreparedMode::Binned(groups) => groups
                .iter()
                .flat_map(|g| g.bins.iter())
                .map(|b| b.dots.len())
                .sum(),
            PreparedMode::Quantiles(groups) => groups.iter().map(|g| g.dots.len()).sum(),
        }
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::AlphaGlyphRole;
        let radius = (f64::from(theme.marks.get_points().get_radii().get_scatter()) * self.dot_size)
            .round()
            .max(1.0) as u32;
        let point = chart.legend_point_style(theme, (0, 0, 0), radius);
        match &self.mode {
            PreparedMode::Binned(groups) => {
                for group in groups {
                    for bin in &group.bins {
                        for dot in &bin.dots {
                            guide.point(
                                AlphaGlyphRole::Primary,
                                dot.alpha,
                                point.clone(),
                                false,
                            )?;
                        }
                    }
                }
            }
            PreparedMode::Quantiles(groups) => {
                for group in groups {
                    for dot in &group.dots {
                        guide.point(AlphaGlyphRole::Primary, dot.alpha, point.clone(), false)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn hue_levels(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let labels: Vec<&str> = match &self.mode {
            PreparedMode::Binned(groups) => groups
                .iter()
                .filter_map(|g| g.hue_label.as_deref())
                .collect(),
            PreparedMode::Quantiles(groups) => groups
                .iter()
                .filter_map(|g| g.hue_label.as_deref())
                .collect(),
        };
        for label in labels {
            if seen.insert(label) {
                keys.push(label);
            }
        }
        keys
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>> {
        binding.resolve(self.hue_levels().into_iter(), theme, operation)
    }

    pub(crate) fn guide_entries(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        let map = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let labels: Vec<&str> = match &self.mode {
            PreparedMode::Binned(groups) => groups
                .iter()
                .filter_map(|g| g.hue_label.as_deref())
                .collect(),
            PreparedMode::Quantiles(groups) => groups
                .iter()
                .filter_map(|g| g.hue_label.as_deref())
                .collect(),
        };
        let radius = (f64::from(theme.marks.get_points().get_radii().get_scatter()) * self.dot_size)
            .round()
            .max(1.0) as u32;
        for label in labels {
            if !seen.insert(label) {
                continue;
            }
            let color = map.color(label)?;
            let style = chart.legend_point_style(theme, color, radius);
            let key = GuideSourceKey::hue_only(chart.point_legend_identity(label)?)?
                .with_point(style, PointRole::Primary);
            entries.push(key);
        }
        Ok(entries)
    }

    /// Build same-operation scientific results for `render_with_results()`.
    pub(crate) fn scientific_results(
        &self,
        chart: &PlotDescription,
        owner: &crate::elements::ElementRef,
    ) -> Result<Vec<(Option<GroupKey>, ScientificResult)>> {
        let originals = chart.primary_layer_data(&owner.declaration());
        match &self.mode {
            PreparedMode::Binned(groups) => self.binned_results(&originals, owner, groups),
            PreparedMode::Quantiles(groups) => self.quantile_results(&originals, owner, groups),
        }
    }

    fn binned_results(
        &self,
        originals: &[crate::data::DataValue],
        owner: &crate::elements::ElementRef,
        groups: &[BinnedGroup],
    ) -> Result<Vec<(Option<GroupKey>, ScientificResult)>> {
        let mut out = Vec::new();
        let sample_sources = if self.has_supplied_bins {
            None
        } else {
            Some(SampleSources::new(
                originals,
                &[DataRole::Value, DataRole::Weights],
            )?)
        };
        let supplied_sources = if self.has_supplied_bins {
            let roles: &[DataRole] = if self.has_supplied_edges {
                &[DataRole::Count]
            } else {
                &[DataRole::Center, DataRole::Count]
            };
            Some(SampleSources::new(originals, roles)?)
        } else {
            None
        };

        for group in groups {
            crate::operation::check()?;
            let mut centers = Vec::new();
            let mut lowers = Vec::new();
            let mut uppers = Vec::new();
            let mut has_bounds = true;
            let mut counts = Vec::new();
            let mut members = Vec::new();
            reserve_source(&mut centers, group.bins.len())?;
            reserve_source(&mut counts, group.bins.len())?;
            reserve_source(&mut members, group.bins.len())?;

            for bin in &group.bins {
                centers.push(bin.center_display);
                counts.push(bin.dots.len());
                if let Some((lo, hi)) = bin.bounds_display {
                    push_source(&mut lowers, lo)?;
                    push_source(&mut uppers, hi)?;
                } else {
                    has_bounds = false;
                }
                let relation = if let Some(ref sources) = sample_sources {
                    (!bin.source_slots.is_empty())
                        .then(|| sources.members(bin.source_slots.iter().copied()))
                        .transpose()?
                } else if let Some(ref sources) = supplied_sources {
                    (!bin.source_slots.is_empty())
                        .then(|| sources.members(bin.source_slots.iter().copied()))
                        .transpose()?
                } else {
                    None
                };
                members.push(relation);
            }
            let bounds = (has_bounds && !group.bins.is_empty()).then_some((lowers, uppers));
            let res = DotplotResult::build(
                owner,
                group.group_key.as_ref(),
                centers,
                bounds,
                counts,
                self.display_unit.as_ref(),
                self.bin_width,
                self.closure,
                members,
            )?;
            push_source(
                &mut out,
                (group.group_key.clone(), ScientificResult::Dotplot(res)),
            )?;
        }
        Ok(out)
    }

    fn quantile_results(
        &self,
        originals: &[crate::data::DataValue],
        owner: &crate::elements::ElementRef,
        groups: &[QuantileGroup],
    ) -> Result<Vec<(Option<GroupKey>, ScientificResult)>> {
        let mut out = Vec::new();
        let sample_sources = if self.has_supplied_quantiles {
            None
        } else {
            Some(SampleSources::new(
                originals,
                &[DataRole::Value, DataRole::Weights],
            )?)
        };
        let supplied_sources = if self.has_supplied_quantiles {
            Some(SampleSources::new(
                originals,
                &[DataRole::QuantileProbabilities, DataRole::QuantileValues],
            )?)
        } else {
            None
        };

        for group in groups {
            crate::operation::check()?;
            let mut probs = Vec::new();
            let mut vals = Vec::new();
            let mut masses = Vec::new();
            let mut members = Vec::new();
            reserve_source(&mut probs, group.dots.len())?;
            reserve_source(&mut vals, group.dots.len())?;
            reserve_source(&mut masses, group.dots.len())?;
            reserve_source(&mut members, group.dots.len())?;

            let shared_sample_members = sample_sources
                .as_ref()
                .map(|sources| sources.members(group.sample_slots.iter().copied()))
                .transpose()?;
            for dot in &group.dots {
                probs.push(dot.probability);
                vals.push(dot.display_value);
                masses.push(dot.mass);
                let rel = if let Some(ref full) = shared_sample_members {
                    Some(full.clone())
                } else if let (Some(ref sources), Some(slot)) =
                    (&supplied_sources, dot.supplied_slot)
                {
                    Some(sources.members([slot])?)
                } else {
                    None
                };
                members.push(rel);
            }
            let res = QuantileDotResult::build(
                owner,
                group.group_key.as_ref(),
                probs,
                vals,
                masses,
                self.display_unit.as_ref(),
                group.sample_count,
                members,
            )?;
            push_source(
                &mut out,
                (group.group_key.clone(), ScientificResult::QuantileDots(res)),
            )?;
        }
        Ok(out)
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let reg = registered
        .ok_or_else(|| Error::Render("Dotplot intrinsic requires root-prepared marks".into()))?;
    let crate::orchestrator::registration::FamilyRef::Dotplot(prepared) = reg.family.as_ref()
    else {
        return Err(Error::Render(
            "Dotplot intrinsic requires root-prepared marks".into(),
        ));
    };
    let base_r = f64::from(theme.marks.get_points().get_radii().get_scatter()) * prepared.dot_size;
    let min_r = base_r.min(MIN_DOT_RADIUS_PX);
    let min_diameter = 2.0 * min_r;
    let min_step = min_diameter * prepared.stack_ratio;
    let (lo, hi) = binning::stack_extent_px(
        prepared.max_stack.max(1),
        min_diameter,
        min_step,
        prepared.stack_direction,
    );
    let band_multiplier = match &prepared.mode {
        PreparedMode::Quantiles(groups)
            if groups.len() > 1 && matches!(prepared.position, Some(PositionKind::Dodge)) =>
        {
            groups.len() as f64
        }
        _ => 1.0,
    };
    let stack_min = (hi - lo).max(min_diameter) * band_multiplier + 4.0;
    let value_min = min_diameter + 4.0;
    let raw_windows = reg.raw_windows();
    let (w_min, h_min) = match prepared.orientation {
        Orientation::Horizontal => (value_min, stack_min),
        Orientation::Vertical => (stack_min, value_min),
    };
    Ok((
        if raw_windows[0].is_none() { w_min } else { 0.0 },
        if raw_windows[1].is_none() { h_min } else { 0.0 },
    ))
}

struct DrawDot<'a> {
    x_px: f64,
    y_px: f64,
    radius_px: f64,
    color: Color,
    alpha: ObservationAlpha,
    data_pos: [f64; 2],
    row_slot: Option<usize>,
    row_id: Option<usize>,
    group_key: Option<&'a GroupKey>,
    member_key: Option<&'a MemberKey>,
    source_members: Option<std::sync::Arc<SourceMembers>>,
}

#[derive(Debug)]
struct ResolvedDotMark {
    vec_path: CanonicalVectorPath,
    tag: PrimaryMarkTag,
    bounds: crate::render::geometry::GeometryBox,
}

#[derive(Debug)]
pub(crate) struct DotplotPayload {
    clip: crate::layout::PixelRect,
    measured_height: f64,
    dots: Vec<ResolvedDotMark>,
}

impl DotplotPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        let dy = backend
            .canvas_height()
            .filter(|h| h.is_finite())
            .map_or(0.0, |h| h - self.measured_height);
        with_clip(backend, self.clip, |b| {
            for dot in &self.dots {
                crate::operation::check()?;
                if dy == 0.0 {
                    with_mark_tag(b, &dot.tag, |b| b.draw_vector_path(&dot.vec_path))?;
                } else {
                    let shifted =
                        crate::orchestrator::elements_draw::translate_canonical_vector_path(
                            &dot.vec_path,
                            0.0,
                            dy,
                        );
                    with_mark_tag(b, &dot.tag, |b| b.draw_vector_path(&shifted))?;
                }
            }
            Ok(())
        })
    }

    fn geometry(
        &self,
        clip: Option<crate::layout::PixelRect>,
    ) -> Result<crate::render::geometry::GeometrySnapshot> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        for dot in &self.dots {
            geometry.record(Some(dot.bounds), clip)?;
        }
        Ok(geometry)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "resolves dot appearance overrides, vector marker stroke/fill, and picking tag coherently"
)]
#[allow(clippy::too_many_arguments)]
fn resolve_dot_mark(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    projection: &crate::layout::Projection,
    root_size: (f64, f64),
    facet_panel: Option<&crate::layout::PanelPath>,
    has_overrides: bool,
    display_unit: Option<&Unit>,
    orientation: Orientation,
    dot: &DrawDot<'_>,
) -> Result<Option<ResolvedDotMark>> {
    let row_override = if has_overrides {
        crate::elements::ops::resolve_primary_mark_override(
            chart,
            None,
            ElementRole::Point,
            None,
            dot.row_slot,
            dot.row_id,
            dot.group_key,
            dot.member_key,
            facet_panel,
        )
    } else {
        LocalEditRecord::default()
    };
    if row_override.visible == Some(false) {
        return Ok(None);
    }
    let mut fill_color = dot.color;
    if let Some(a) = dot.alpha.value {
        fill_color = fill_color.with_alpha(a.alpha);
    }
    if let Some(col) = row_override
        .point_color
        .as_ref()
        .and_then(crate::scales::ColorChannel::fixed_color)
    {
        fill_color = if dot.alpha.value.is_some() {
            col.with_alpha(fill_color.get_alpha())
        } else {
            col
        };
    }
    if let Some(a) = row_override
        .point_alpha
        .as_ref()
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
    {
        fill_color = fill_color.with_alpha(a);
    }
    if let Some(op) = row_override.opacity {
        fill_color = fill_color.with_alpha((fill_color.get_alpha() * op).clamp(0.0, 1.0));
    }
    let radius = row_override.point_size.unwrap_or(dot.radius_px);
    if !radius.is_finite() || radius <= 0.0 {
        return Ok(None);
    }
    let (off_x, off_y) = row_override.placement_offset.unwrap_or((0.0, 0.0));
    let px = dot.x_px + off_x;
    let py = dot.y_px - off_y;
    let cy = root_size.1 - py;
    if !px.is_finite() || !cy.is_finite() {
        return Ok(None);
    }

    let shape = row_override
        .point_shape
        .clone()
        .or_else(|| chart.point_shape_override_spec().cloned())
        .unwrap_or(PointShape::Circle);
    let marker_path = build_marker_path_css(&shape, px, cy, radius, false, row_override.rotation)?;
    let outline_spec = match &row_override.point_outline {
        StyleOverride::Inherited => chart.point_outline_stroke_spec().clone(),
        other => other.clone(),
    };
    let default_outline = theme
        .marks
        .get_points()
        .get_primary()
        .backend_style(
            (0, 0, 0),
            radius.round().max(1.0) as u32,
            chart.payload.point_outline_visible,
            None,
        )
        .outline;
    let stroke = match outline_spec {
        StyleOverride::Disabled => None,
        StyleOverride::Set(s) => (!s.is_invisible()).then_some(s),
        StyleOverride::Inherited => default_outline
            .and_then(|o| {
                let width = radius * o.width_ratio.as_f64();
                (width > 0.0 && o.color.get_alpha() > 0.0).then(|| Stroke::new(o.color, width))
            })
            .transpose()?,
    };
    let fill = (marker_path.has_closed_contour() && fill_color.get_alpha() > 0.0)
        .then_some(CanonicalSvgPaint::Solid(fill_color));
    let stroke_outset = stroke.as_ref().map_or(0.0, |s| 0.5 * s.get_width());
    let frame = crate::coordinates::space::FrameContext::from_projection(
        projection,
        root_size.0,
        root_size.1,
    );
    let tf = crate::coordinates::Transform2D::figure_px();
    let canonical_stroke = stroke
        .as_ref()
        .map(|s| crate::orchestrator::elements_draw::resolve_stroke(s, &tf, &frame, theme))
        .transpose()?;
    let fill_rule = row_override
        .fill_rule
        .unwrap_or_else(|| marker_path.get_fill_rule());
    let vec_path = CanonicalVectorPath {
        contour: FrozenPath::marker(marker_path),
        fill,
        fill_rule,
        stroke: canonical_stroke,
    };

    let (x_unit, y_unit) = match orientation {
        Orientation::Horizontal => (display_unit.cloned(), None),
        Orientation::Vertical => (None, display_unit.cloned()),
    };
    let data_pos = DataPosition::new(
        DataCoordinate::numeric(NumericCoordinate(dot.data_pos[0], x_unit))?,
        DataCoordinate::numeric(NumericCoordinate(dot.data_pos[1], y_unit))?,
    );
    let mut tag = PrimaryMarkTag::role(ElementRole::Point).with_group(dot.group_key.cloned());
    tag.row_slot = dot.row_slot;
    tag.row_id = dot.row_id;
    tag.data_pos = Some(data_pos);
    if let Some(mk) = dot.member_key {
        tag = tag.with_member(mk.clone());
    }
    if let Some(ref sm) = dot.source_members {
        tag = tag.with_source_members(std::sync::Arc::clone(sm));
    }
    let reach = radius + stroke_outset;
    let bounds = crate::render::geometry::GeometryBox {
        left: px - reach,
        right: px + reach,
        bottom: py - reach,
        top: py + reach,
        weight: 1.0,
    };
    Ok(Some(ResolvedDotMark {
        vec_path,
        tag,
        bounds,
    }))
}

fn dot_outline_outset(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    radius: f64,
) -> f64 {
    match chart.point_outline_stroke_spec() {
        StyleOverride::Disabled => 0.0,
        StyleOverride::Set(s) => {
            if s.is_invisible() {
                0.0
            } else {
                0.5 * s.get_width()
            }
        }
        StyleOverride::Inherited => theme
            .marks
            .get_points()
            .get_primary()
            .backend_style(
                (0, 0, 0),
                radius.round().max(1.0) as u32,
                chart.payload.point_outline_visible,
                None,
            )
            .outline
            .filter(|o| o.color.get_alpha() > 0.0)
            .map_or(0.0, |o| 0.5 * radius * o.width_ratio.as_f64()),
    }
}

fn stack_fit_error(
    context: &PlotMeasureContext<'_, '_>,
    orientation: Orientation,
    required_px: f64,
    available_px: f64,
) -> crate::layout::fit::PlanError {
    let axis = match orientation {
        Orientation::Horizontal => "y",
        Orientation::Vertical => "x",
    };
    context
        .fit_scope()
        .failure(
            crate::layout::fit::FitKind::SpecializedGeometry,
            format!(
                "Dotplot stack along {axis} requires {required_px:.2} CSS px in panel {:?}, but the panel provides {available_px:.2} CSS px; increase the plot size, reduce dot_size/stack_ratio, or adjust binning/quantiles",
                context.registered.scope.panel_path()
            ),
        )
        .into()
}

fn place_in_band(
    band_v0: f64,
    band_v1: f64,
    direction: StackDirection,
    outset: f64,
    stack_offset: f64,
) -> f64 {
    let sign = if band_v1 >= band_v0 { 1.0 } else { -1.0 };
    let inner_v0 = band_v0 + sign * outset;
    let inner_v1 = band_v1 - sign * outset;
    match direction {
        StackDirection::Up => inner_v0 + sign * stack_offset,
        StackDirection::Down => inner_v1 + sign * stack_offset,
        StackDirection::Center | StackDirection::CenterWhole => {
            0.5 * (inner_v0 + inner_v1) + sign * stack_offset
        }
    }
}

fn binned_stack_required_px(
    max_stack: usize,
    radius: f64,
    stack_ratio: f64,
    direction: StackDirection,
    outset: f64,
) -> f64 {
    if max_stack == 0 {
        return 0.0;
    }
    let d = 2.0 * radius;
    let step = d * stack_ratio;
    let (lo, hi) = binning::stack_extent_px(max_stack, d, step, direction);
    match direction {
        StackDirection::Center | StackDirection::CenterWhole => {
            2.0 * (lo.abs().max(hi.abs()) + outset)
        }
        StackDirection::Up | StackDirection::Down => (hi - lo).max(d) + 2.0 * outset,
    }
}

fn quantile_placed_required_px(
    placed: &[(f64, f64)],
    radius: f64,
    direction: StackDirection,
    value_clip: Option<(f64, f64)>,
) -> f64 {
    let mut worst = 0.0_f64;
    for &(val_px, stack_off) in placed {
        if let Some((vlo, vhi)) = value_clip {
            if val_px < vlo || val_px > vhi {
                continue;
            }
        }
        let req = match direction {
            StackDirection::Up => (stack_off + radius).max((-stack_off + radius).max(0.0)),
            StackDirection::Down => (-stack_off + radius).max((stack_off + radius).max(0.0)),
            StackDirection::Center | StackDirection::CenterWhole => {
                2.0 * (stack_off.abs() + radius)
            }
        };
        worst = worst.max(req);
    }
    worst
}

#[allow(clippy::too_many_arguments)]
fn fit_binned_radius(
    context: &PlotMeasureContext<'_, '_>,
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    prepared: &PreparedDotplot,
    max_stack: usize,
    base_radius: f64,
    band_span: f64,
    dodge_clearance: Option<(usize, f64)>,
    has_explicit_stack_window: bool,
) -> std::result::Result<f64, crate::layout::fit::PlanError> {
    if max_stack == 0 {
        return Ok(base_radius);
    }
    let mut eff = base_radius;
    for _ in 0..4 {
        let outset = dot_outline_outset(chart, theme, eff);
        let req = binned_stack_required_px(
            max_stack,
            eff,
            prepared.stack_ratio,
            prepared.stack_direction,
            outset,
        );
        let mut scale = if req > band_span && band_span > 0.0 {
            (band_span / req) * 0.995
        } else {
            1.0
        };
        if let Some((group_count, clearance)) = dodge_clearance {
            let dodge_req = (group_count as f64) * eff + outset;
            if dodge_req > clearance && clearance > 0.0 {
                scale = scale.min((clearance / dodge_req) * 0.995);
            }
        }
        if scale >= 1.0 - 1e-6 {
            return Ok(eff);
        }
        if has_explicit_stack_window && dodge_clearance.is_none() {
            return Ok(eff);
        }
        let next = eff * scale;
        if next < MIN_DOT_RADIUS_PX {
            eff = MIN_DOT_RADIUS_PX;
            break;
        }
        eff = next;
    }
    if !has_explicit_stack_window {
        let outset = dot_outline_outset(chart, theme, eff);
        let req = binned_stack_required_px(
            max_stack,
            eff,
            prepared.stack_ratio,
            prepared.stack_direction,
            outset,
        );
        if req > band_span + 1e-3 {
            return Err(stack_fit_error(
                context,
                prepared.orientation,
                req,
                band_span,
            ));
        }
    }
    Ok(eff)
}

type QuantilePlacements = Vec<Vec<(f64, f64)>>;

#[allow(clippy::too_many_arguments)]
fn fit_quantile_groups(
    context: &PlotMeasureContext<'_, '_>,
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    prepared: &PreparedDotplot,
    group_val_pxs: &[Vec<f64>],
    base_radius: f64,
    sub_span: f64,
    value_clip: Option<(f64, f64)>,
    has_explicit_stack_window: bool,
) -> std::result::Result<(f64, QuantilePlacements), crate::layout::fit::PlanError> {
    let mut eff = base_radius;
    let mut placed_all: Vec<Vec<(f64, f64)>> = Vec::new();
    for _ in 0..8 {
        let outset = dot_outline_outset(chart, theme, eff);
        let inner_span = (sub_span - 2.0 * outset).max(0.0);
        let eff_diameter = 2.0 * eff;
        let eff_step = eff_diameter * prepared.stack_ratio;
        placed_all.clear();
        let mut worst_req = 0.0_f64;
        for val_pxs in group_val_pxs {
            let placed = quantiles::place_quantile_group(
                val_pxs,
                eff_diameter,
                eff_step,
                prepared.layout,
                prepared.stack_direction,
            )?;
            let req =
                quantile_placed_required_px(&placed, eff, prepared.stack_direction, value_clip);
            worst_req = worst_req.max(req);
            placed_all.push(placed);
        }
        if worst_req <= inner_span + 1e-4 || has_explicit_stack_window {
            return Ok((eff, placed_all));
        }
        if eff <= MIN_DOT_RADIUS_PX + 1e-9 {
            return Err(stack_fit_error(
                context,
                prepared.orientation,
                worst_req + 2.0 * outset,
                sub_span,
            ));
        }
        let target = if worst_req > 0.0 {
            eff * (inner_span / worst_req) * 0.99
        } else {
            MIN_DOT_RADIUS_PX
        };
        eff = target.max(MIN_DOT_RADIUS_PX).min(eff * 0.95);
    }
    let outset = dot_outline_outset(chart, theme, eff);
    let inner_span = (sub_span - 2.0 * outset).max(0.0);
    let worst_req = placed_all
        .iter()
        .map(|p| quantile_placed_required_px(p, eff, prepared.stack_direction, value_clip))
        .fold(0.0_f64, f64::max);
    if !has_explicit_stack_window && worst_req > inner_span + 1e-3 {
        return Err(stack_fit_error(
            context,
            prepared.orientation,
            worst_req + 2.0 * outset,
            sub_span,
        ));
    }
    Ok((eff, placed_all))
}

#[expect(
    clippy::too_many_lines,
    reason = "computes exact dot positions for binned and quantile dotplot layouts and builds the dotplot mark payload"
)]
pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    _request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let registered = context.registered;
    let chart = registered.source;
    let crate::orchestrator::registration::FamilyRef::Dotplot(prepared) =
        registered.family.as_ref()
    else {
        return Err(Error::Render("Dotplot marks require prepared semantics".into()).into());
    };
    let theme = &registered.appearance;
    let projection = &layout.projection;
    let panel = projection.panel_box();
    let root_size = context
        .assignment
        .local
        .dimensions
        .canvas_size()
        .layout_dimensions()?;
    let facet_panel = Some(&registered.scope.panel_path());
    let has_overrides = !chart.payload.element_overrides.is_empty();
    let base_color_rgb = AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
    let hue_colors = registered
        .categorical
        .as_ref()
        .map(|binding| prepared.resolved_colors(binding, theme, context.operation))
        .transpose()?;
    let base_radius =
        f64::from(theme.marks.get_points().get_radii().get_scatter()) * prepared.dot_size;

    let value_side = value_axis_index(prepared.orientation);
    let stack_side = 1 - value_side;
    let (value_breaks, stack_axis_side, panel_stack_lo, panel_stack_hi, panel_val_lo, panel_val_hi) =
        match prepared.orientation {
            Orientation::Horizontal => (
                projection.x_breaks(),
                AxisSide::Left,
                panel.y0,
                panel.y1,
                panel.x0,
                panel.x1,
            ),
            Orientation::Vertical => (
                projection.y_breaks(),
                AxisSide::Bottom,
                panel.x0,
                panel.x1,
                panel.y0,
                panel.y1,
            ),
        };
    let stack_reversed = projection.frozen_axis_input(stack_axis_side).reversed;
    let raw_windows = registered.raw_windows();
    let has_explicit_stack_window = raw_windows[stack_side].is_some();
    let has_explicit_value_window = raw_windows[value_side].is_some();

    let default_band = if stack_reversed {
        (panel_stack_hi, panel_stack_lo)
    } else {
        (panel_stack_lo, panel_stack_hi)
    };
    let (band_v0, band_v1) = if has_explicit_stack_window {
        match (
            projection.try_project_axis(stack_axis_side, 0.0),
            projection.try_project_axis(stack_axis_side, 1.0),
        ) {
            (Ok(p0), Ok(p1)) if p0.is_finite() && p1.is_finite() && (p1 - p0).abs() > 0.0 => {
                (p0, p1)
            }
            _ => default_band,
        }
    } else {
        default_band
    };
    let full_band_span = (band_v1 - band_v0).abs();

    let pick_owner_inputs = if context.operation.pick_collector.is_some() {
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        Some(chart.primary_layer_data(&owner.declaration()))
    } else {
        None
    };

    let color_for_group = |hue_label: Option<&str>| -> Result<Color> {
        if let Some(label) = hue_label {
            let map = hue_colors
                .as_ref()
                .ok_or_else(|| Error::Render("dotplot hue color binding missing".into()))?;
            let (r, g, b) = map.color(label)?;
            Ok(Color::rgb(r, g, b))
        } else {
            Ok(Color::rgb(
                base_color_rgb.0,
                base_color_rgb.1,
                base_color_rgb.2,
            ))
        }
    };

    let project_value_px = |v: f64| -> Result<Option<f64>> {
        if value_breaks.iter().any(|gap| gap.contains_open(v)) {
            return Ok(None);
        }
        let side = match prepared.orientation {
            Orientation::Horizontal => AxisSide::Bottom,
            Orientation::Vertical => AxisSide::Left,
        };
        match projection.try_project_axis(side, v) {
            Ok(px) if px.is_finite() => Ok(Some(px)),
            _ => Ok(None),
        }
    };

    let mut pending_dots: Vec<DrawDot<'_>> = Vec::new();
    match &prepared.mode {
        PreparedMode::Binned(groups) => {
            let sample_sources = if prepared.has_supplied_bins {
                None
            } else {
                pick_owner_inputs
                    .as_deref()
                    .map(|inputs| SampleSources::new(inputs, &[DataRole::Value, DataRole::Weights]))
                    .transpose()?
            };
            let supplied_sources = if prepared.has_supplied_bins {
                let roles: &[DataRole] = if prepared.has_supplied_edges {
                    &[DataRole::Count]
                } else {
                    &[DataRole::Center, DataRole::Count]
                };
                pick_owner_inputs
                    .as_deref()
                    .map(|inputs| SampleSources::new(inputs, roles))
                    .transpose()?
            } else {
                None
            };

            let stack_across_groups =
                groups.len() > 1 && matches!(prepared.position, None | Some(PositionKind::Stack));
            let dodge_groups =
                groups.len() > 1 && matches!(prepared.position, Some(PositionKind::Dodge));

            let mut combined_totals: HashMap<u64, usize> = HashMap::new();
            let mut combined_cursors: HashMap<u64, usize> = HashMap::new();
            let mut active_max_stack = 0usize;
            let mut min_val_clearance = f64::INFINITY;
            for g in groups {
                for b in &g.bins {
                    let Some(vpx) = project_value_px(b.center_display)? else {
                        continue;
                    };
                    if b.dots.is_empty() {
                        continue;
                    }
                    if vpx >= panel_val_lo && vpx <= panel_val_hi {
                        min_val_clearance =
                            min_val_clearance.min((vpx - panel_val_lo).min(panel_val_hi - vpx));
                    }
                    if stack_across_groups {
                        let entry = combined_totals
                            .entry(b.center_display.to_bits())
                            .or_insert(0);
                        *entry += b.dots.len();
                        active_max_stack = active_max_stack.max(*entry);
                    } else {
                        active_max_stack = active_max_stack.max(b.dots.len());
                    }
                }
            }

            let dodge_clearance = if dodge_groups
                && !has_explicit_value_window
                && min_val_clearance.is_finite()
                && min_val_clearance > 0.0
            {
                Some((groups.len(), min_val_clearance))
            } else {
                None
            };
            let eff_radius = fit_binned_radius(
                context,
                chart,
                theme,
                prepared,
                active_max_stack,
                base_radius,
                full_band_span,
                dodge_clearance,
                has_explicit_stack_window,
            )?;
            let eff_diameter = 2.0 * eff_radius;
            let eff_step = eff_diameter * prepared.stack_ratio;
            let eff_outset = dot_outline_outset(chart, theme, eff_radius);

            let group_count = groups.len();
            for (group_idx, group) in groups.iter().enumerate() {
                let color = color_for_group(group.hue_label.as_deref())?;
                let dodge_shift_px = if dodge_groups {
                    ((group_idx as f64) - 0.5 * ((group_count - 1) as f64)) * eff_diameter
                } else {
                    0.0
                };
                for bin in &group.bins {
                    let Some(val_px) = project_value_px(bin.center_display)? else {
                        continue;
                    };
                    let val_px = val_px + dodge_shift_px;
                    let key_bits = bin.center_display.to_bits();
                    let total_in_stack = if stack_across_groups {
                        combined_totals
                            .get(&key_bits)
                            .copied()
                            .unwrap_or(bin.dots.len())
                    } else {
                        bin.dots.len()
                    };
                    let start_k = if stack_across_groups {
                        let cursor = combined_cursors.entry(key_bits).or_insert(0);
                        let start = *cursor;
                        *cursor += bin.dots.len();
                        start
                    } else {
                        0
                    };
                    for (local_k, dot) in bin.dots.iter().enumerate() {
                        crate::operation::check()?;
                        let stack_offset = binning::stack_center_offset_px(
                            start_k + local_k,
                            total_in_stack,
                            eff_diameter,
                            eff_step,
                            prepared.stack_direction,
                        );
                        let stack_px = place_in_band(
                            band_v0,
                            band_v1,
                            prepared.stack_direction,
                            eff_outset,
                            stack_offset,
                        );
                        let (x_px, y_px, data_pos) = match prepared.orientation {
                            Orientation::Horizontal => (val_px, stack_px, [dot.display_value, 0.0]),
                            Orientation::Vertical => (stack_px, val_px, [0.0, dot.display_value]),
                        };
                        let source_members =
                            if let (Some(ref src), Some(slot)) = (&sample_sources, dot.row_slot) {
                                Some(src.shared([slot])?)
                            } else if let (Some(ref src), Some(slot)) =
                                (&supplied_sources, dot.source_bin_slot)
                            {
                                Some(src.shared([slot])?)
                            } else {
                                None
                            };
                        pending_dots.push(DrawDot {
                            x_px,
                            y_px,
                            radius_px: eff_radius,
                            color,
                            alpha: dot.alpha,
                            data_pos,
                            row_slot: dot.row_slot,
                            row_id: dot.row_id,
                            group_key: group.group_key.as_ref(),
                            member_key: dot.member_key.as_ref(),
                            source_members,
                        });
                    }
                }
            }
        }
        PreparedMode::Quantiles(groups) => {
            let sample_sources = if prepared.has_supplied_quantiles {
                None
            } else {
                pick_owner_inputs
                    .as_deref()
                    .map(|inputs| SampleSources::new(inputs, &[DataRole::Value, DataRole::Weights]))
                    .transpose()?
            };
            let supplied_sources = if prepared.has_supplied_quantiles {
                pick_owner_inputs
                    .as_deref()
                    .map(|inputs| {
                        SampleSources::new(
                            inputs,
                            &[DataRole::QuantileProbabilities, DataRole::QuantileValues],
                        )
                    })
                    .transpose()?
            } else {
                None
            };

            let dodge_groups =
                groups.len() > 1 && matches!(prepared.position, Some(PositionKind::Dodge));
            let band_count = if dodge_groups { groups.len().max(1) } else { 1 };
            let sub_span = full_band_span / (band_count as f64);

            let mut group_visible: Vec<Vec<usize>> = Vec::new();
            let mut group_val_pxs: Vec<Vec<f64>> = Vec::new();
            for group in groups {
                let mut visible_indices = Vec::new();
                let mut val_pxs = Vec::new();
                for (i, dot) in group.dots.iter().enumerate() {
                    if let Some(px) = project_value_px(dot.display_value)? {
                        visible_indices.push(i);
                        val_pxs.push(px);
                    }
                }
                group_visible.push(visible_indices);
                group_val_pxs.push(val_pxs);
            }

            let value_clip = has_explicit_value_window.then_some((panel_val_lo, panel_val_hi));
            let (eff_radius, placed_all) = fit_quantile_groups(
                context,
                chart,
                theme,
                prepared,
                &group_val_pxs,
                base_radius,
                sub_span,
                value_clip,
                has_explicit_stack_window,
            )?;
            let eff_outset = dot_outline_outset(chart, theme, eff_radius);

            for (group_idx, group) in groups.iter().enumerate() {
                let visible_indices = &group_visible[group_idx];
                if visible_indices.is_empty() {
                    continue;
                }
                let color = color_for_group(group.hue_label.as_deref())?;
                let (sub_v0, sub_v1) = if dodge_groups {
                    let g0 = (group_idx as f64) / (band_count as f64);
                    let g1 = ((group_idx + 1) as f64) / (band_count as f64);
                    (
                        band_v0 + g0 * (band_v1 - band_v0),
                        band_v0 + g1 * (band_v1 - band_v0),
                    )
                } else {
                    (band_v0, band_v1)
                };
                let placed = &placed_all[group_idx];
                let shared_sample = if let Some(ref src) = sample_sources {
                    if group.sample_slots.is_empty() {
                        None
                    } else {
                        Some(src.shared(group.sample_slots.iter().copied())?)
                    }
                } else {
                    None
                };
                for (vis_idx, &dot_idx) in visible_indices.iter().enumerate() {
                    let dot = &group.dots[dot_idx];
                    let (placed_val_px, stack_off) = placed[vis_idx];
                    let stack_px = place_in_band(
                        sub_v0,
                        sub_v1,
                        prepared.stack_direction,
                        eff_outset,
                        stack_off,
                    );
                    let (x_px, y_px, data_pos) = match prepared.orientation {
                        Orientation::Horizontal => (
                            placed_val_px,
                            stack_px,
                            [dot.display_value, dot.probability],
                        ),
                        Orientation::Vertical => (
                            stack_px,
                            placed_val_px,
                            [dot.probability, dot.display_value],
                        ),
                    };
                    let source_members = if let Some(ref full) = shared_sample {
                        Some(std::sync::Arc::clone(full))
                    } else if let (Some(ref src), Some(slot)) =
                        (&supplied_sources, dot.supplied_slot)
                    {
                        Some(src.shared([slot])?)
                    } else {
                        None
                    };
                    pending_dots.push(DrawDot {
                        x_px,
                        y_px,
                        radius_px: eff_radius,
                        color,
                        alpha: dot.alpha,
                        data_pos,
                        row_slot: None,
                        row_id: None,
                        group_key: group.group_key.as_ref(),
                        member_key: Some(&dot.member_key),
                        source_members,
                    });
                }
            }
        }
    }

    let mut resolved = Vec::new();
    reserve_source(&mut resolved, pending_dots.len())?;
    for dot in &pending_dots {
        crate::operation::check()?;
        if let Some(mark) = resolve_dot_mark(
            chart,
            theme,
            projection,
            root_size,
            facet_panel,
            has_overrides,
            prepared.display_unit.as_ref(),
            prepared.orientation,
            dot,
        )? {
            resolved.push(mark);
        }
    }
    let payload = DotplotPayload {
        clip: panel,
        measured_height: root_size.1,
        dots: resolved,
    };
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let geometry = payload.geometry(Some(clip))?;
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Dotplot(payload),
            geometry,
        })?,
    ))
}
