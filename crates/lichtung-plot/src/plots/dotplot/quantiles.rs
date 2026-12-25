//! Equal-probability quantile dot preparation and screen-space layouts (`G13`).

use crate::{
    data::source::{collect_source, push_source, reserve_source, sort_source_by},
    input::dotplot::{
        validate_equal_probability_midpoint_group, QuantileDotLayout, StackDirection,
    },
    plots::beeswarm::packing::{self, PackInput},
    stats::{FitWeights, OrderedSample},
    Error, Result,
};

use super::binning::stack_center_offset_px;

/// One computed or supplied equal-probability quantile dot in original units.
#[derive(Debug, Clone)]
pub(crate) struct QuantileDotPoint {
    pub(crate) probability: f64,
    pub(crate) value: f64,
    pub(crate) mass: f64,
    /// Original slot in `quantile_probabilities`/`quantile_values` for supplied mode;
    /// `None` for sample-estimated quantiles (which link to the entire group sample).
    pub(crate) supplied_slot: Option<usize>,
}

/// Compute `k` equal-probability midpoint quantiles at `(i + 0.5) / k` for one sample group
/// using the shared `OrderedSample` kernel (unweighted type-7 or weighted cumulative mass inverse).
pub(crate) fn compute_sample_quantiles(
    values: &[f64],
    weights: Option<&FitWeights>,
    k: usize,
) -> Result<Vec<QuantileDotPoint>> {
    let sample = OrderedSample::new(values, weights)?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "k <= MAX_QUANTILE_DOTS = 1_000_000 is exact in f64"
    )]
    let k_f64 = k as f64;
    let mass = 1.0 / k_f64;
    let mut out = Vec::new();
    reserve_source(&mut out, k)?;
    for i in 0..k {
        crate::operation::check()?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "i < k <= MAX_QUANTILE_DOTS is exact in f64"
        )]
        let probability = (i as f64 + 0.5) / k_f64;
        let value = sample.equal_probability_quantile(i, k)?;
        if !value.is_finite() {
            return Err(Error::Data(
                format!("dotplot quantiles: non-finite quantile at probability {probability}")
                    .into(),
            ));
        }
        out.push(QuantileDotPoint {
            probability,
            value,
            mass,
            supplied_slot: None,
        });
    }
    Ok(out)
}

/// Validate and build supplied equal-probability quantile dots for one group while
/// preserving the author's original order.
pub(crate) fn prepare_supplied_group(
    slots: &[usize],
    probs: &[f64],
    values: &[f64],
    context: &str,
) -> Result<Vec<QuantileDotPoint>> {
    validate_equal_probability_midpoint_group(probs, values, context)?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "k <= MAX_QUANTILE_DOTS is exact in f64"
    )]
    let mass = 1.0 / (probs.len() as f64);
    let mut out = Vec::new();
    reserve_source(&mut out, probs.len())?;
    for ((&slot, &probability), &value) in slots.iter().zip(probs).zip(values) {
        crate::operation::check()?;
        out.push(QuantileDotPoint {
            probability,
            value,
            mass,
            supplied_slot: Some(slot),
        });
    }
    Ok(out)
}

/// Placed screen offsets for one group of quantile dots:
/// `(value_axis_px, stack_offset_px_from_baseline)`.
pub(crate) fn place_quantile_group(
    value_px: &[f64],
    diameter_px: f64,
    step_px: f64,
    layout: QuantileDotLayout,
    direction: StackDirection,
) -> Result<Vec<(f64, f64)>> {
    let n = value_px.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut order: Vec<usize> = collect_source((0..n).map(Ok))?;
    sort_source_by(&mut order, |&a, &b| {
        value_px[a].total_cmp(&value_px[b]).then_with(|| a.cmp(&b))
    })?;

    match layout {
        QuantileDotLayout::Stack => place_stack(&order, value_px, diameter_px, step_px, direction),
        QuantileDotLayout::Weave => place_weave(&order, value_px, diameter_px, step_px, direction),
        QuantileDotLayout::Swarm => place_swarm(&order, value_px, diameter_px, step_px, direction),
    }
}

fn place_stack(
    order: &[usize],
    value_px: &[f64],
    diameter_px: f64,
    step_px: f64,
    direction: StackDirection,
) -> Result<Vec<(f64, f64)>> {
    let mut placed = vec![(0.0, 0.0); value_px.len()];
    let mut start = 0usize;
    while start < order.len() {
        crate::operation::check()?;
        let x0 = value_px[order[start]];
        let mut end = start + 1;
        while end < order.len() && value_px[order[end]] - x0 < diameter_px {
            crate::operation::check()?;
            end += 1;
        }
        let x_last = value_px[order[end - 1]];
        let center_x = 0.5 * (x0 + x_last);
        let stack_len = end - start;
        for (stack_idx, &orig_idx) in order[start..end].iter().enumerate() {
            let offset =
                stack_center_offset_px(stack_idx, stack_len, diameter_px, step_px, direction);
            placed[orig_idx] = (center_x, offset);
        }
        start = end;
    }
    Ok(placed)
}

fn place_weave(
    order: &[usize],
    value_px: &[f64],
    diameter_px: f64,
    step_px: f64,
    direction: StackDirection,
) -> Result<Vec<(f64, f64)>> {
    let mut placed = vec![(0.0, 0.0); value_px.len()];
    // Keep exact value-axis positions; weave colliding dots into rows where
    // consecutive dots on the same row are at least `diameter_px` apart.
    let mut row_last_x: Vec<f64> = Vec::new();
    let mut assigned_row: Vec<usize> = vec![0; value_px.len()];
    for &orig_idx in order {
        crate::operation::check()?;
        let x = value_px[orig_idx];
        let mut chosen = None;
        for (row_idx, last_x) in row_last_x.iter_mut().enumerate() {
            if x - *last_x >= diameter_px {
                *last_x = x;
                chosen = Some(row_idx);
                break;
            }
        }
        let row = if let Some(r) = chosen {
            r
        } else {
            let r = row_last_x.len();
            push_source(&mut row_last_x, x)?;
            r
        };
        assigned_row[orig_idx] = row;
    }
    let total_rows = row_last_x.len().max(1);
    for &orig_idx in order {
        let row = assigned_row[orig_idx];
        let offset = stack_center_offset_px(row, total_rows, diameter_px, step_px, direction);
        placed[orig_idx] = (value_px[orig_idx], offset);
    }
    Ok(placed)
}

fn place_swarm(
    order: &[usize],
    value_px: &[f64],
    diameter_px: f64,
    step_px: f64,
    direction: StackDirection,
) -> Result<Vec<(f64, f64)>> {
    let mut placed = vec![(0.0, 0.0); value_px.len()];
    if order.len() == 1 {
        let idx = order[0];
        placed[idx] = (
            value_px[idx],
            stack_center_offset_px(0, 1, diameter_px, step_px, direction),
        );
        return Ok(placed);
    }
    // Reuse the shared beeswarm collision-packing engine in spatial quanta.
    // `fixed` is the value axis (preserved exactly); `start` is the stacking baseline 0.
    let radius = packing::radius_quanta(0.5 * diameter_px.max(step_px))?;
    let mut inputs = Vec::new();
    reserve_source(&mut inputs, order.len())?;
    for (rank, &orig_idx) in order.iter().enumerate() {
        crate::operation::check()?;
        inputs.push(PackInput {
            start: 0,
            fixed: crate::layout::kernel::nearest_spatial_quanta(value_px[orig_idx])?,
            radius,
            key: rank,
        });
    }
    let groups = packing::collision_groups(&inputs)?;
    let placements = packing::pack_swarm_positions(&inputs, &groups)?;
    // Apply stack_direction to the packed symmetric offsets.
    let min_off = placements
        .iter()
        .map(|p| p.offset as f64 / 1024.0)
        .fold(f64::INFINITY, f64::min);
    let max_off = placements
        .iter()
        .map(|p| p.offset as f64 / 1024.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let half_d = 0.5 * diameter_px;
    for (rank, &orig_idx) in order.iter().enumerate() {
        let raw = placements[rank].offset as f64 / 1024.0;
        let offset = match direction {
            StackDirection::Up => (raw - min_off) + half_d,
            StackDirection::Down => -((max_off - raw) + half_d),
            StackDirection::Center | StackDirection::CenterWhole => raw,
        };
        placed[orig_idx] = (value_px[orig_idx], offset);
    }
    Ok(placed)
}
