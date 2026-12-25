//! Sample dotdensity/histodot binning and supplied-bin expansion (`27bo`).

use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, push_source, reserve_source, sort_source_by},
        GroupDimension, RawKey,
    },
    input::dotplot::{
        checked_exact_count, checked_numeric_frequency, DotplotBinning, DotplotInput,
        MAX_DOTPLOT_DOTS,
    },
    plots::histogram,
    spec::{BinClosure, HistogramBins},
    stats::{DistributionScope, DistributionSource, FitWeights, Partition, SampleView},
    Error, Result,
};

/// One trained bin assignment for a single sample slot in original author units.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssignedBin {
    pub(crate) bin_id: usize,
    pub(crate) center: f64,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
}

/// Cross-panel binning plan trained across the full sample declaration in original units.
#[derive(Debug)]
pub(crate) struct DotplotPlan {
    /// Per-parent-slot bin assignment (`None` when outside explicit histodot edges).
    assignments: Vec<Option<AssignedBin>>,
    /// Per-parent-slot index into `histodot_scopes` when histodot binning is active.
    slot_histodot_scope: Vec<Option<usize>>,
    /// `(base_bin_id, edges)` for each histodot partition so empty bins are preserved in results.
    histodot_scopes: Vec<(usize, Vec<f64>)>,
    /// Resolved bin width when uniform across the plan.
    pub(crate) explicit_width: Option<f64>,
}

impl DotplotPlan {
    /// Train dotdensity or histodot bins across the entire plot declaration according to `bin_scope`.
    pub(crate) fn train(source: &PlotDescription) -> Result<Option<Self>> {
        let crate::input::PlotInput::Dotplot(DotplotInput::Samples { values, .. }) =
            source.input_ref()
        else {
            return Ok(None);
        };
        let spec = &source.payload.dotplot;
        if spec.quantiles.is_some() {
            return Ok(None);
        }
        let raw_values =
            crate::data::strict_source_f64(values, source.source_row_map(), "dotplot")?;
        let keys = source.keys();
        let mut partition = Partition::new(&keys, &spec.bin_scope)?;
        let mut members: Vec<Vec<usize>> = Vec::new();
        let mut class_dims: Vec<Vec<(GroupDimension, RawKey)>> = Vec::new();
        let needs_dims = matches!(
            &spec.binning,
            DotplotBinning::Histodot {
                bins: HistogramBins::WidthFunction(_) | HistogramBins::EdgesFunction(_),
                ..
            }
        );
        for slot in 0..raw_values.len() {
            crate::operation::check()?;
            let key = keys.row(slot)?;
            let idx = partition.index(&key)?;
            if idx == members.len() {
                push_source(&mut members, Vec::new())?;
                if needs_dims {
                    push_source(
                        &mut class_dims,
                        keys.partition_roles(partition.dimensions().iter().copied(), &key),
                    )?;
                }
            }
            push_source(&mut members[idx], slot)?;
        }

        let mut assignments = Vec::new();
        reserve_source(&mut assignments, raw_values.len())?;
        assignments.resize(raw_values.len(), None);
        let mut slot_histodot_scope = Vec::new();
        reserve_source(&mut slot_histodot_scope, raw_values.len())?;
        slot_histodot_scope.resize(raw_values.len(), None);
        let mut histodot_scopes: Vec<(usize, Vec<f64>)> = Vec::new();
        let mut next_bin_id = 0usize;
        let mut explicit_width = spec.binning.bin_width();

        for (part_idx, scope_slots) in members.iter().enumerate() {
            crate::operation::check()?;
            if scope_slots.is_empty() {
                continue;
            }
            let scope_values = collect_source(scope_slots.iter().map(|&s| Ok(raw_values[s])))?;
            match &spec.binning {
                DotplotBinning::DotDensity { bin_width } => {
                    let width = resolve_dotdensity_width(&scope_values, *bin_width)?;
                    if explicit_width.is_none() && members.len() == 1 {
                        explicit_width = Some(width);
                    }
                    let assigned =
                        bin_dotdensity_slots(scope_slots, &raw_values, width, &mut next_bin_id)?;
                    for (slot, bin) in assigned {
                        assignments[slot] = Some(bin);
                    }
                }
                DotplotBinning::Histodot { bins, closure } => {
                    let edges = train_histodot_edges(
                        source,
                        scope_slots,
                        &scope_values,
                        bins,
                        class_dims.get(part_idx).map(Vec::as_slice),
                    )?;
                    let base_bin_id = next_bin_id;
                    assign_histodot_scope(
                        &edges,
                        *closure,
                        matches!(
                            bins,
                            HistogramBins::Edges(_) | HistogramBins::EdgesFunction(_)
                        ),
                        scope_slots,
                        &raw_values,
                        &mut next_bin_id,
                        &mut assignments,
                    )?;
                    let scope_idx = histodot_scopes.len();
                    for &slot in scope_slots {
                        slot_histodot_scope[slot] = Some(scope_idx);
                    }
                    push_source(&mut histodot_scopes, (base_bin_id, edges))?;
                }
            }
        }

        Ok(Some(Self {
            assignments,
            slot_histodot_scope,
            histodot_scopes,
            explicit_width,
        }))
    }

    pub(crate) fn assignment(&self, parent_slot: usize) -> Option<AssignedBin> {
        self.assignments.get(parent_slot).copied().flatten()
    }

    pub(crate) fn histodot_bins_for_slot(&self, parent_slot: usize) -> Option<(usize, &[f64])> {
        let idx = self
            .slot_histodot_scope
            .get(parent_slot)
            .copied()
            .flatten()?;
        let (base, edges) = self.histodot_scopes.get(idx)?;
        Some((*base, edges.as_slice()))
    }
}

fn assign_histodot_scope(
    edges: &[f64],
    closure: BinClosure,
    explicit: bool,
    scope_slots: &[usize],
    raw_values: &[f64],
    next_bin_id: &mut usize,
    assignments: &mut [Option<AssignedBin>],
) -> Result<()> {
    let base_bin_id = *next_bin_id;
    let bin_count = edges.len().saturating_sub(1);
    *next_bin_id = next_bin_id
        .checked_add(bin_count)
        .ok_or_else(|| Error::Data("dotplot: bin count overflow".into()))?;
    for &slot in scope_slots {
        crate::operation::check()?;
        let value = raw_values[slot];
        match histogram::assign_edge_bin(edges, value, closure) {
            Some(local_bin) => {
                let lo = edges[local_bin];
                let hi = edges[local_bin + 1];
                assignments[slot] = Some(AssignedBin {
                    bin_id: base_bin_id + local_bin,
                    center: lo.midpoint(hi),
                    lower: lo,
                    upper: hi,
                });
            }
            None if explicit => {
                assignments[slot] = None;
            }
            None => {
                return Err(Error::Data(
                    format!(
                        "dotplot: value {value} falls outside computed histodot edges {}..{}",
                        edges[0],
                        edges[edges.len() - 1]
                    )
                    .into(),
                ));
            }
        }
    }
    Ok(())
}

/// Resolve positive dot-density bin width: explicit width or exact `(max - min) / 30`
/// within the scope, without overflowing intermediate `max - min` spans.
pub(crate) fn resolve_dotdensity_width(values: &[f64], requested: Option<f64>) -> Result<f64> {
    if let Some(width) = requested {
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::Data(
                format!("dotplot: bin_width must be positive and finite, got {width}").into(),
            ));
        }
        return Ok(width);
    }
    let (minimum, maximum) = crate::data::min_max(values.iter().copied(), "dotplot")?;
    if minimum.total_cmp(&maximum).is_ge() {
        return Err(Error::Data(
            "dotplot: automatic dotdensity bin_width (span / 30) requires nonzero span; supply a positive bin_width"
                .into(),
        ));
    }
    let mut span = crate::numeric::binary::BinarySum::new();
    span.add_value(maximum);
    span.add_value(-minimum);
    let denom = num_bigint::BigUint::from(30_u32) << 1074_usize;
    let width = crate::numeric::binary::signed_ratio(span.finish(), denom)?;
    if !width.is_finite() || width <= 0.0 {
        return Err(Error::Data(
            "dotplot: automatic dotdensity bin_width underflowed; supply a positive bin_width"
                .into(),
        ));
    }
    Ok(width)
}

/// Exact comparison `x >= bin_start + width` for finite `x >= bin_start` and `width > 0`.
///
/// IEEE-754 monotonic rounding decides `diff != width` in `O(1)` without heap allocation;
/// exact boundary ties fall back to the stack-allocated `BinarySum` accumulator.
fn dotdensity_starts_new_bin(x: f64, bin_start: f64, width: f64) -> bool {
    debug_assert!(x.is_finite() && bin_start.is_finite() && width.is_finite() && width > 0.0);
    if x.total_cmp(&bin_start).is_le() {
        return false;
    }
    let diff = x - bin_start;
    if !diff.is_finite() || diff > width {
        return true;
    }
    if diff < width {
        return false;
    }
    let mut sum = crate::numeric::binary::BinarySum::new();
    sum.add_value(x);
    sum.add_value(-bin_start);
    sum.add_value(-width);
    sum.cmp_zero().is_ge()
}

/// Wilkinson dot-density scan (matching ggplot2 `StatBindot`):
/// sort ascending by `(value, original_slot)`; start a new bin when exact `x >= bin_start + width`;
/// each bin's center is the midpoint of its minimum and maximum observations.
pub(crate) fn bin_dotdensity_slots(
    slots: &[usize],
    all_values: &[f64],
    width: f64,
    next_bin_id: &mut usize,
) -> Result<Vec<(usize, AssignedBin)>> {
    let mut ordered = collect_source(slots.iter().copied().map(Ok))?;
    sort_source_by(&mut ordered, |&a, &b| {
        all_values[a]
            .total_cmp(&all_values[b])
            .then_with(|| a.cmp(&b))
    })?;
    let mut out = Vec::new();
    reserve_source(&mut out, ordered.len())?;

    let mut run_start_idx = 0usize;
    while run_start_idx < ordered.len() {
        crate::operation::check()?;
        let bin_start = all_values[ordered[run_start_idx]];
        let mut run_end_idx = run_start_idx + 1;
        while run_end_idx < ordered.len() {
            crate::operation::check()?;
            let x = all_values[ordered[run_end_idx]];
            if dotdensity_starts_new_bin(x, bin_start, width) {
                break;
            }
            run_end_idx += 1;
        }
        let bin_min = bin_start;
        let bin_max = all_values[ordered[run_end_idx - 1]];
        let center = bin_min.midpoint(bin_max);
        let bin_id = *next_bin_id;
        *next_bin_id = next_bin_id
            .checked_add(1)
            .ok_or_else(|| Error::Data("dotplot: bin count overflow".into()))?;
        let bin = AssignedBin {
            bin_id,
            center,
            lower: bin_min,
            upper: bin_max,
        };
        for &slot in &ordered[run_start_idx..run_end_idx] {
            out.push((slot, bin));
        }
        run_start_idx = run_end_idx;
    }
    Ok(out)
}

fn train_histodot_edges(
    source: &PlotDescription,
    scope_slots: &[usize],
    scope_values: &[f64],
    bins: &HistogramBins,
    dims: Option<&[(GroupDimension, RawKey)]>,
) -> Result<Vec<f64>> {
    let side = source.payload.axis_order.pair([0, 1])[0];
    let unit = source.source_unit(side);
    match bins {
        HistogramBins::WidthFunction(rule) => {
            let rows = source.sample_rows(scope_slots)?;
            let view = SampleView {
                values: scope_values,
                rows: &rows,
                category: None,
                position: None,
                series: None,
                estimate: None,
                dimensions: dims.unwrap_or(&[]),
                unit,
            };
            let width = rule.apply(&view)?;
            histogram::prepare_edges(scope_values, &HistogramBins::Width(width))
        }
        HistogramBins::EdgesFunction(rule) => {
            let rows = source.sample_rows(scope_slots)?;
            let view = SampleView {
                values: scope_values,
                rows: &rows,
                category: None,
                position: None,
                series: None,
                estimate: None,
                dimensions: dims.unwrap_or(&[]),
                unit,
            };
            let edges = rule.apply(&view)?;
            if !histogram::valid_edges(&edges) {
                return Err(Error::Data(
                    "dotplot: histodot edges function must return strictly increasing finite edges"
                        .into(),
                ));
            }
            Ok(edges)
        }
        other => histogram::prepare_edges(scope_values, other),
    }
}

/// Resolve the exact nonnegative integer frequency for one sample row in binned dotplot mode.
pub(crate) fn row_frequency(
    weights: Option<&FitWeights>,
    parent_slot: usize,
    row_id: Option<usize>,
) -> Result<usize> {
    let Some(weights) = weights else {
        return Ok(1);
    };
    let identity = row_id.map_or_else(String::new, |id| format!(" (row ID {id})"));
    let context = format!("dotplot weights at slot {parent_slot}{identity}");
    match weights {
        FitWeights::Frequency(ints) => {
            let value = ints
                .get(parent_slot)
                .flatten()
                .ok_or_else(|| Error::Data(format!("{context}: missing frequency").into()))?;
            checked_exact_count(value, &context)
        }
        FitWeights::Numeric(nums) => {
            let value = nums
                .get(parent_slot)
                .flatten()
                .ok_or_else(|| Error::Data(format!("{context}: missing weight").into()))?;
            checked_numeric_frequency(value, &context)
        }
    }
}

/// Checked addition against `MAX_DOTPLOT_DOTS` before allocating per-dot vectors.
pub(crate) fn add_dot_budget(total: &mut usize, count: usize) -> Result<()> {
    *total = total
        .checked_add(count)
        .filter(|&sum| sum <= MAX_DOTPLOT_DOTS)
        .ok_or_else(|| {
            Error::Data(
                format!("dotplot: total dots exceeds the safety limit of {MAX_DOTPLOT_DOTS}")
                    .into(),
            )
        })?;
    Ok(())
}

/// Compute closure metadata for scientific readback (`None` for dotdensity / supplied bins).
pub(crate) const fn active_closure(
    input: &DotplotInput,
    binning: &DotplotBinning,
    quantiles: Option<usize>,
) -> Option<BinClosure> {
    if quantiles.is_some() || !input.is_samples() {
        return None;
    }
    match binning {
        DotplotBinning::Histodot { closure, .. } => Some(*closure),
        DotplotBinning::DotDensity { .. } => None,
    }
}

/// Compute stack axis sign/offset in units of `step_px = dot_diameter_px * stack_ratio`
/// from the stack baseline (positive means upward / positive perpendicular direction).
pub(crate) fn stack_center_offset_px(
    index_in_stack: usize,
    stack_count: usize,
    diameter_px: f64,
    step_px: f64,
    direction: crate::input::dotplot::StackDirection,
) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "stack counts are bounded by MAX_DOTPLOT_DOTS = 1_000_000"
    )]
    let k = index_in_stack as f64;
    #[expect(
        clippy::cast_precision_loss,
        reason = "stack counts are bounded by MAX_DOTPLOT_DOTS = 1_000_000"
    )]
    let m = stack_count as f64;
    match direction {
        crate::input::dotplot::StackDirection::Up => 0.5 * diameter_px + k * step_px,
        crate::input::dotplot::StackDirection::Down => -(0.5 * diameter_px + k * step_px),
        crate::input::dotplot::StackDirection::Center => (k - 0.5 * (m - 1.0)) * step_px,
        crate::input::dotplot::StackDirection::CenterWhole => {
            (k - (m / 2.0).floor() + 0.5) * step_px
        }
    }
}

/// Required total pixel height (from baseline outward) for a maximum stack height `max_count`.
pub(crate) fn stack_extent_px(
    max_count: usize,
    diameter_px: f64,
    step_px: f64,
    direction: crate::input::dotplot::StackDirection,
) -> (f64, f64) {
    if max_count == 0 {
        return (0.0, diameter_px);
    }
    let first = stack_center_offset_px(0, max_count, diameter_px, step_px, direction);
    let last = stack_center_offset_px(max_count - 1, max_count, diameter_px, step_px, direction);
    let radius = 0.5 * diameter_px;
    let lo = first.min(last) - radius;
    let hi = first.max(last) + radius;
    (lo, hi)
}

#[allow(dead_code)]
pub(crate) fn is_shared_bin_scope(scope: &DistributionScope) -> bool {
    !matches!(scope, DistributionScope::Group)
}
