//! Supplied `DensityProfiles` preparation, shared KDE grid partitioning,
//! and real-key `PopulationKeys`/`Partition` normalization for Violin.

use std::collections::HashMap;

use crate::alpha::marks::ObservationAlpha;
use crate::builder::PlotDescription;
use crate::data::{AxisValues, GroupDimension, GroupDimensionRef, GroupKey, PlotData, RawKey};
use crate::plots::distribution_sample::{
    DistributionGroup, DistributionObservation, DistributionSample,
};
use crate::plots::{DensityProfiles, ViolinInner, ViolinNormalization};
use crate::stats::distribution::kde_support_range;
use crate::stats::{DistributionScope, Partition, PopulationKeys};
use crate::{Error, Result};

use super::geometry;
use super::{PreparedViolin, PreparedViolinProfile, ViolinSummary};
use crate::numeric::binary::{signed_ratio, units, BinarySum};
use num_bigint::BigInt;
use num_rational::BigRational;

/// Build the canonical `PopulationKeys` for a Violin or Ridgeline plot (sampled or supplied),
/// using real `RawKey` columns without stringification or synonym conflation.
pub(crate) fn violin_population_keys(chart: &PlotDescription) -> PopulationKeys<'_> {
    let facet = chart.facet_spec();
    let row = facet.and_then(|f| f.row_values());
    let column = facet.and_then(|f| f.column_values().or_else(|| f.wrap_values()));
    if let Some(profiles) = chart.supplied_profiles_input() {
        return PopulationKeys::for_group_keys_with_facets(row, column, profiles.groups());
    }
    let series = chart.series_values();
    let category = chart.input_ref().positions().map(|(pos, _)| {
        let values = pos.values();
        let name = match values {
            AxisValues::Category(c) => c.original_field(),
            _ => RawKey::from(values.name()),
        };
        (name, values)
    });
    PopulationKeys::for_categorical(row, column, series, category)
}

/// Precompute shared union 2-bandwidth 64-point KDE grids across the full plot
/// for `grid_scope = Plot` or `By(...)` on a faceted sampled Violin, without
/// re-evaluating KDEs more than once per group.
pub(crate) fn prepare_shared_violin_grids(
    chart: &PlotDescription,
    val_axis: usize,
) -> Result<HashMap<Vec<RawKey>, Vec<f64>>> {
    let pop_keys = violin_population_keys(chart);
    let mut group_part = Partition::new(&pop_keys, &DistributionScope::Group)?;
    let grid_part = Partition::new(&pop_keys, chart.profile_grid_scope())?;
    let family = chart.kind().name();

    let (crate::input::PlotInput::Violin { value, .. }
    | crate::input::PlotInput::Ridgeline { value, .. }) = chart.input_ref()
    else {
        return Err(Error::Render(
            "shared profile grids require sampled Violin or Ridgeline input".into(),
        ));
    };
    let n = value.len();
    let mut group_vals: Vec<(Vec<RawKey>, Vec<f64>, Vec<usize>)> = Vec::new();
    for slot in 0..n {
        let Some(v) = value.get(slot).flatten() else {
            continue;
        };
        if !v.is_finite() {
            continue;
        }
        let Ok(row) = pop_keys.row(slot) else {
            continue;
        };
        let g_idx = group_part.index(&row)?;
        if g_idx == group_vals.len() {
            group_vals.push((grid_part.key(&row), vec![v], vec![slot]));
        } else {
            group_vals[g_idx].1.push(v);
            group_vals[g_idx].2.push(slot);
        }
    }

    let fit = crate::plots::kde::WidthFit::axis(chart, val_axis);
    let mut buckets: HashMap<Vec<RawKey>, Vec<(Vec<f64>, f64)>> = HashMap::new();
    for (grid_key, vals, slots) in group_vals {
        let bw = fit.unweighted(&vals, slots.into_iter())?;
        buckets.entry(grid_key).or_default().push((vals, bw));
    }

    let mut grids = HashMap::with_capacity(buckets.len());
    for (grid_key, members) in buckets {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (vals, _) in &members {
            for &v in vals {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        let support =
            kde_support_range(members.iter().map(|(vals, bw)| (vals.as_slice(), *bw)), 2.0)?
                .ok_or_else(|| Error::Data(format!("{family}: no finite KDE support").into()))?;
        let support = (support.0.min(lo.next_down()), support.1.max(hi.next_up()));
        let grid = crate::plots::kde::grid::resolved_grid(
            members.iter().map(|(vals, bw)| (vals.as_slice(), *bw)),
            support.0,
            support.1,
            chart.density_kernel_spec(),
            64,
        )
        .map_err(|e| e.with_prefix(family))?;
        grids.insert(grid_key, grid);
    }
    Ok(grids)
}

pub(crate) fn series_dim_index(dims: &[GroupDimensionRef]) -> Option<usize> {
    if let Some(idx) = dims
        .iter()
        .position(|d| matches!(d, GroupDimensionRef::Role(GroupDimension::Series)))
    {
        return Some(idx);
    }
    dims.iter().enumerate().skip(1).find_map(|(i, d)| {
        (!matches!(
            d,
            GroupDimensionRef::Role(GroupDimension::FacetRow | GroupDimension::FacetColumn)
        ))
        .then_some(i)
    })
}

struct CurveGroupAcc {
    key: GroupKey,
    first_row: usize,
    source_rows: Vec<usize>,
    category_key: RawKey,
    category_label: String,
    series_key: Option<RawKey>,
    series_label: Option<String>,
    grid: Vec<f64>,
    densities: Vec<f64>,
}

pub(crate) fn prepare_curves(
    chart: &PlotDescription,
    profiles: &DensityProfiles,
    data: PlotData<'_, '_>,
    _facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedViolin, Vec<String>, Vec<String>)> {
    let is_ridgeline = chart.kind() == crate::plots::PlotKind::Ridgeline;
    let family = chart.kind().name();
    if chart.profile_grid_scope_explicit().is_some() {
        return Err(Error::Data(
            format!(
                "{family} curves: supplied density profiles retain their own grid nodes and do not accept grid_scope"
            )
            .into(),
        ));
    }
    if !is_ridgeline {
        geometry::resolve_placement(chart)?;
    }
    let val_axis = usize::from(
        !(is_ridgeline
            || chart.violin_orientation() == crate::coordinates::Orientation::Horizontal),
    );
    let measure = super::super::distribution_units::Measure::new(chart, val_axis)?;
    let pop_keys = violin_population_keys(chart);
    // Validate profile_scope up front even under default Width normalization.
    let _ = pop_keys.resolve(chart.profile_scope())?;

    let group_keys = profiles.groups();
    let dims = group_keys.dimensions();
    let cols = group_keys.columns();
    let series_idx = series_dim_index(dims);
    let n = group_keys.len();

    // Collect full-plot ordered series RawKeys so every facet panel shares the
    // exact global series order even when rows are interleaved, reversed, or
    // missing a series in a particular panel.
    let mut full_observed_series_keys: Vec<RawKey> = Vec::new();
    let mut full_observed_series_labels: Vec<String> = Vec::new();
    let mut full_observed_series_index: HashMap<RawKey, usize> = HashMap::new();
    if let Some(idx) = series_idx {
        for row in 0..n {
            let sk = cols[idx].position_key(row).ok_or_else(|| {
                Error::Data(format!("violin curves: missing series key at row {row}").into())
            })?;
            if !full_observed_series_index.contains_key(&sk) {
                let s_idx = full_observed_series_keys.len();
                full_observed_series_index.insert(sk.clone(), s_idx);
                full_observed_series_labels.push(crate::labels::format_raw_key_display(&sk));
                full_observed_series_keys.push(sk);
            }
        }
    }

    let mut groups_acc: Vec<CurveGroupAcc> = Vec::new();
    let mut group_map: HashMap<GroupKey, usize> = HashMap::new();
    let mut category_keys: Vec<RawKey> = Vec::new();
    let mut category_labels: Vec<String> = Vec::new();
    let mut category_index: HashMap<RawKey, usize> = HashMap::new();

    let use_selection = !data.is_full_plot() && data.height() > 0;
    let row_count = if use_selection { data.height() } else { n };

    for local in 0..row_count {
        let row = if use_selection {
            data.row_index(local)
        } else {
            local
        };
        let key = group_keys.keys()[row].clone();
        let cat_key = cols[0].position_key(row).ok_or_else(|| {
            Error::Data(format!("violin curves: missing category key at row {row}").into())
        })?;
        let cat_label = crate::labels::format_raw_key_display(&cat_key);
        let ser_key = series_idx
            .map(|idx| {
                cols[idx].position_key(row).ok_or_else(|| {
                    Error::Data(format!("violin curves: missing series key at row {row}").into())
                })
            })
            .transpose()?;
        let ser_label = ser_key.as_ref().map(crate::labels::format_raw_key_display);

        if !category_index.contains_key(&cat_key) {
            let idx = category_keys.len();
            category_index.insert(cat_key.clone(), idx);
            category_keys.push(cat_key.clone());
            category_labels.push(cat_label.clone());
        }
        let coord = profiles.coordinate().get(row).flatten().ok_or_else(|| {
            Error::Data(format!("violin curves: missing coordinate at row {row}").into())
        })?;
        let dens = profiles.density().get(row).flatten().ok_or_else(|| {
            Error::Data(format!("violin curves: missing density at row {row}").into())
        })?;
        if let Some(&gi) = group_map.get(&key) {
            groups_acc[gi].source_rows.push(row);
            groups_acc[gi].grid.push(coord);
            groups_acc[gi].densities.push(dens);
        } else {
            let gi = groups_acc.len();
            group_map.insert(key.clone(), gi);
            groups_acc.push(CurveGroupAcc {
                key,
                first_row: row,
                source_rows: vec![row],
                category_key: cat_key,
                category_label: cat_label,
                series_key: ser_key,
                series_label: ser_label,
                grid: vec![coord],
                densities: vec![dens],
            });
        }
    }

    let mut label_to_series_keys: HashMap<&str, Vec<&RawKey>> = HashMap::new();
    for (sk, sl) in full_observed_series_keys
        .iter()
        .zip(&full_observed_series_labels)
    {
        label_to_series_keys
            .entry(sl.as_str())
            .or_default()
            .push(sk);
    }

    if !is_ridgeline
        && matches!(
            chart.violin_spec().side,
            crate::plots::ViolinSide::Split { sides: Some(_), .. }
        )
    {
        if let Some((ambig_label, keys)) =
            label_to_series_keys.iter().find(|(_, keys)| keys.len() > 1)
        {
            return Err(Error::Data(
                format!(
                    "violin split_by: display label {ambig_label:?} is ambiguous across original series keys {keys:?}"
                )
                .into(),
            ));
        }
    }

    let (full_series_keys, full_series_levels, full_series_index_map): (
        Vec<RawKey>,
        Vec<String>,
        HashMap<RawKey, usize>,
    ) = if let Some(order) = chart.profile_series_order() {
        let mut keys = Vec::with_capacity(order.len());
        let mut labels = Vec::with_capacity(order.len());
        let mut index_map = HashMap::with_capacity(order.len());
        for label in order {
            let matched = label_to_series_keys.get(label.as_str());
            let rk = match matched.map(Vec::as_slice) {
                Some([single]) => (*single).clone(),
                Some(many) if many.len() > 1 => {
                    return Err(Error::Data(
                        format!(
                            "violin curves: series_order label {label:?} is ambiguous across multiple original series keys {many:?}"
                        )
                        .into(),
                    ));
                }
                _ => RawKey::from(label.as_str()),
            };
            if index_map.contains_key(&rk) {
                return Err(Error::Data(
                    format!("violin curves: duplicate series_order key {rk:?}").into(),
                ));
            }
            let idx = keys.len();
            index_map.insert(rk.clone(), idx);
            keys.push(rk);
            labels.push(label.clone());
        }
        for sk in &full_observed_series_keys {
            if !index_map.contains_key(sk) {
                return Err(Error::Data(
                    format!("violin series_order is missing observed series key {sk:?}").into(),
                ));
            }
        }
        (keys, labels, index_map)
    } else {
        (
            full_observed_series_keys,
            full_observed_series_labels,
            full_observed_series_index,
        )
    };

    if !is_ridgeline {
        geometry::validate_series_declarations(chart, &full_series_levels)?;
    }

    let mut summaries_by_key: HashMap<GroupKey, (usize, ViolinSummary)> = HashMap::new();
    if let Some(summaries) = profiles.get_summaries() {
        for row in 0..summaries.groups().len() {
            let key = summaries.groups().keys()[row].clone();
            let q1 = summaries.q1().get(row).flatten().unwrap_or(0.0);
            let median = summaries.median().get(row).flatten().unwrap_or(0.0);
            let q3 = summaries.q3().get(row).flatten().unwrap_or(0.0);
            let lo_whisker = summaries.low().get(row).flatten().unwrap_or(q1);
            let hi_whisker = summaries.high().get(row).flatten().unwrap_or(q3);
            let (lo_fence, hi_fence) =
                summaries
                    .get_fences()
                    .map_or((lo_whisker, hi_whisker), |f| {
                        (
                            f.lower().get(row).flatten().unwrap_or(lo_whisker),
                            f.upper().get(row).flatten().unwrap_or(hi_whisker),
                        )
                    });
            summaries_by_key.insert(
                key,
                (
                    row,
                    ViolinSummary {
                        q1,
                        median,
                        q3,
                        lo_whisker,
                        hi_whisker,
                        lo_fence,
                        hi_fence,
                    },
                ),
            );
        }
    }

    let mut obs_by_key: HashMap<GroupKey, Vec<DistributionObservation>> = HashMap::new();
    if let Some(obs) = profiles.get_observations() {
        for row in 0..obs.groups().len() {
            let key = obs.groups().keys()[row].clone();
            let val = obs.values().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing observation value at row {row}").into())
            })?;
            let source_row = obs.source_rows().and_then(|sr| sr.get(row)).unwrap_or(row);
            obs_by_key
                .entry(key)
                .or_default()
                .push(DistributionObservation {
                    alpha: ObservationAlpha {
                        slot: row,
                        source_row,
                        value: None,
                    },
                    value: val,
                });
        }
    }

    let mut counts_by_key: HashMap<GroupKey, u64> = HashMap::new();
    if let Some(counts) = profiles.get_counts() {
        for row in 0..counts.groups().len() {
            let key = counts.groups().keys()[row].clone();
            let raw = counts.counts().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing count at row {row}").into())
            })?;
            let count_u64 = raw
                .to_u128()
                .and_then(|v| u64::try_from(v).ok())
                .ok_or_else(|| {
                    Error::Data(
                        format!("violin curves: count out of u64 range at row {row}").into(),
                    )
                })?;
            counts_by_key.insert(key, count_u64);
        }
    }

    let mut means_by_key: HashMap<GroupKey, (usize, f64)> = HashMap::new();
    if let Some(means) = profiles.get_means() {
        for row in 0..means.groups().len() {
            let key = means.groups().keys()[row].clone();
            let val = means.means().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing mean at row {row}").into())
            })?;
            means_by_key.insert(key, (row, val));
        }
    }

    let mut extrema_by_key: HashMap<GroupKey, (usize, (f64, f64))> = HashMap::new();
    if let Some(extrema) = profiles.get_extrema() {
        for row in 0..extrema.groups().len() {
            let key = extrema.groups().keys()[row].clone();
            let lo = extrema.low().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing extrema low at row {row}").into())
            })?;
            let hi = extrema.high().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing extrema high at row {row}").into())
            })?;
            extrema_by_key.insert(key, (row, (lo, hi)));
        }
    }

    let mut quantiles_by_key: HashMap<GroupKey, Vec<(usize, f64, f64)>> = HashMap::new();
    if let Some(quantiles) = profiles.get_quantiles() {
        for row in 0..quantiles.groups().len() {
            let key = quantiles.groups().keys()[row].clone();
            let p = quantiles
                .probabilities()
                .get(row)
                .flatten()
                .ok_or_else(|| {
                    Error::Data(
                        format!("violin curves: missing quantile probability at row {row}").into(),
                    )
                })?;
            let v = quantiles.values().get(row).flatten().ok_or_else(|| {
                Error::Data(format!("violin curves: missing quantile value at row {row}").into())
            })?;
            quantiles_by_key.entry(key).or_default().push((row, p, v));
        }
    }

    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut prepared_profiles = Vec::with_capacity(groups_acc.len());
    let mut sample_groups = Vec::with_capacity(groups_acc.len());

    let mut group_indices: Vec<(usize, usize)> = Vec::with_capacity(groups_acc.len());
    let mut slot_members: HashMap<usize, Vec<usize>> = HashMap::new();
    for acc in &groups_acc {
        let x_idx = *category_index.get(&acc.category_key).ok_or_else(|| {
            Error::Render(
                format!(
                    "violin curves: category key {:?} missing from prepared category slots",
                    acc.category_key
                )
                .into(),
            )
        })?;
        let full_ser_idx = match &acc.series_key {
            Some(sk) => *full_series_index_map.get(sk).ok_or_else(|| {
                Error::Render(
                    format!("violin curves: series key {sk:?} missing from prepared series slots")
                        .into(),
                )
            })?,
            None => 0,
        };
        group_indices.push((x_idx, full_ser_idx));
        slot_members.entry(x_idx).or_default().push(full_ser_idx);
    }
    let mut slot_member_pos: HashMap<(usize, usize), usize> = HashMap::new();
    for (&x_idx, members) in &mut slot_members {
        members.sort_unstable();
        members.dedup();
        for (pos, &ser_idx) in members.iter().enumerate() {
            slot_member_pos.insert((x_idx, ser_idx), pos);
        }
    }

    let requested_quantiles: &[f64] = if is_ridgeline {
        &[]
    } else {
        &chart.violin_spec().quantiles
    };

    for (mut acc, (x_index, full_series_index)) in groups_acc.into_iter().zip(group_indices) {
        let present = &slot_members[&x_index];
        let slot_series_index = *slot_member_pos
            .get(&(x_index, full_series_index))
            .ok_or_else(|| {
                Error::Render("violin curves: group missing from slot membership".into())
            })?;
        let slot_series_count = if full_series_keys.is_empty() {
            0
        } else {
            present.len()
        };

        if acc.grid.len() < 2 {
            return Err(Error::Data(
                format!(
                    "density profiles: group {:?} requires at least two curve nodes",
                    acc.key
                )
                .into(),
            ));
        }
        for pair in acc.grid.windows(2) {
            if pair[0] >= pair[1] {
                return Err(Error::Data(
                    format!(
                        "density profiles: coordinates in group {:?} must be strictly increasing ({} >= {})",
                        acc.key, pair[0], pair[1]
                    )
                    .into(),
                ));
            }
        }
        if let Some(units) = measure.as_deref() {
            units.densities(&acc.grid, &mut acc.densities)?;
            units.grid(&mut acc.grid)?;
        }
        for &g in &acc.grid {
            min_y = min_y.min(g);
            max_y = max_y.max(g);
        }

        let mut slots = super::picking::ProfileSlots {
            nodes: acc.source_rows,
            ..Default::default()
        };
        let (summary_row, summary) = summaries_by_key.remove(&acc.key).unzip();
        slots.summary = summary_row;
        if let Some(s) = &summary {
            min_y = min_y.min(s.lo_whisker);
            max_y = max_y.max(s.hi_whisker);
        }
        let observations = obs_by_key.remove(&acc.key);
        if let Some(obs) = &observations {
            for o in obs {
                min_y = min_y.min(o.value);
                max_y = max_y.max(o.value);
            }
        }
        let count = counts_by_key.remove(&acc.key);
        let (mean_row, mean) = means_by_key.remove(&acc.key).unzip();
        slots.mean = mean_row;
        if let Some(m) = mean {
            min_y = min_y.min(m);
            max_y = max_y.max(m);
        }
        let (extrema_row, extrema) = extrema_by_key.remove(&acc.key).unzip();
        slots.extrema = extrema_row;
        if let Some((lo, hi)) = extrema {
            min_y = min_y.min(lo);
            max_y = max_y.max(hi);
        }

        let available_q = quantiles_by_key.remove(&acc.key).unwrap_or_default();
        let mut resolved_q = Vec::with_capacity(requested_quantiles.len());
        for &p in requested_quantiles {
            if let Some(&(row, _, v)) = available_q
                .iter()
                .find(|&&(_, qp, _)| qp.to_bits() == p.to_bits())
            {
                slots.quantiles.push(row);
                min_y = min_y.min(v);
                max_y = max_y.max(v);
                resolved_q.push((p, v));
            } else {
                return Err(Error::Data(
                    format!(
                        "violin curves: requested quantile {p} is unavailable for group {:?}",
                        acc.category_key
                    )
                    .into(),
                ));
            }
        }

        let peak = acc.densities.iter().copied().fold(0.0_f64, f64::max);
        if peak <= 0.0 {
            return Err(Error::Data(
                format!(
                    "violin curves: group {:?} has no positive density",
                    acc.category_key
                )
                .into(),
            ));
        }
        let display_widths: Vec<f64> = acc.densities.iter().map(|&d| d / peak).collect();
        let partition_row = pop_keys.row(acc.first_row)?;

        sample_groups.push(DistributionGroup {
            label: acc.category_label.clone(),
            group_label: acc.series_label.clone(),
            hue_label: acc.series_label.clone(),
            x_index,
            group_index: full_series_index,
            observations: observations.clone().unwrap_or_default(),
            line_alpha: None,
            fill_alpha: None,
        });

        prepared_profiles.push(PreparedViolinProfile {
            category_key: acc.category_key,
            category_label: acc.category_label,
            series_key: acc.series_key,
            series_label: acc.series_label.clone(),
            hue_label: acc.series_label,
            x_index,
            full_series_index,
            slot_series_index,
            slot_series_count,
            partition_row,
            slots,
            grid: acc.grid,
            densities: acc.densities,
            display_widths,
            display_maximum: peak,
            summary,
            observations,
            count,
            mean,
            extrema,
            quantiles: resolved_q,
            close_ends: false,
            line_alpha: None,
            fill_alpha: None,
        });
    }

    validate_profile_requirements(chart, &prepared_profiles, true)?;
    apply_panel_normalization(chart, &pop_keys, &mut prepared_profiles)?;

    let hue_levels = full_series_levels.clone();
    let sample = DistributionSample {
        group_levels: full_series_levels,
        groups: sample_groups,
    };

    Ok((
        PreparedViolin {
            sample,
            category_keys,
            series_keys: full_series_keys,
            support_range: (min_y, max_y),
            grid: Vec::new(),
            densities: Vec::new(),
            profiles: prepared_profiles,
            supplied: Some(profiles.clone()),
            measure,
        },
        category_labels,
        hue_levels,
    ))
}

/// Validate that all requested inner marks, summary cues, raw overlays, and
/// normalization modes have their required real data available.
pub(crate) fn validate_profile_requirements(
    chart: &PlotDescription,
    profiles: &[PreparedViolinProfile],
    is_supplied: bool,
) -> Result<()> {
    let is_ridgeline = chart.kind() == crate::plots::PlotKind::Ridgeline;
    let family = chart.kind().name();
    let norm = chart.profile_normalization();
    let spec = chart.violin_spec();
    for p in profiles {
        if !is_ridgeline {
            match spec.inner {
                ViolinInner::Box | ViolinInner::Quartiles if p.summary.is_none() => {
                    return Err(Error::Data(
                        format!(
                            "violin: inner {:?} requires summaries for group {:?} (attach DensityProfiles::summaries)",
                            spec.inner.as_str(),
                            p.category_label
                        )
                        .into(),
                    ));
                }
                ViolinInner::Points | ViolinInner::Stick if p.observations.is_none() => {
                    return Err(Error::Data(
                        format!(
                            "violin: inner {:?} requires real observations for group {:?} (attach DensityProfiles::observations)",
                            spec.inner.as_str(),
                            p.category_label
                        )
                        .into(),
                    ));
                }
                _ => {}
            }
            if spec.show_means && p.mean.is_none() {
                return Err(Error::Data(
                    format!(
                        "violin: show_means requires group means for group {:?} (attach DensityProfiles::means)",
                        p.category_label
                    )
                    .into(),
                ));
            }
            if spec.show_extrema && p.extrema.is_none() {
                return Err(Error::Data(
                    format!(
                        "violin: show_extrema requires group extrema for group {:?} (attach DensityProfiles::extrema)",
                        p.category_label
                    )
                    .into(),
                ));
            }
            if spec.show_medians && p.summary.is_none() {
                return Err(Error::Data(
                    format!(
                        "violin: show_medians requires summaries for group {:?} (attach DensityProfiles::summaries)",
                        p.category_label
                    )
                    .into(),
                ));
            }
            if is_supplied && chart.raw_overlay_spec().is_visible() && p.observations.is_none() {
                return Err(Error::Data(
                    format!(
                        "violin: raw_overlay requires real observations for group {:?} (attach DensityProfiles::observations)",
                        p.category_label
                    )
                    .into(),
                ));
            }
        }
        if norm == ViolinNormalization::Count && p.count.is_none() {
            return Err(Error::Data(
                format!(
                    "{family}: count normalization requires real observation counts for group {:?} (attach DensityProfiles::counts)",
                    p.category_label
                )
                .into(),
            ));
        }
    }
    Ok(())
}

/// Twice the trapezoidal integral in exact binary product units. The common
/// factor cancels when comparing profiles. Expand the products before
/// adding: even the sum of two adjacent finite ordinates can overflow.
fn profile_area(profile: &PreparedViolinProfile) -> Result<BigInt> {
    let mut total = BinarySum::new();
    for (x, y) in profile.grid.windows(2).zip(profile.densities.windows(2)) {
        crate::operation::check()?;
        for &height in y {
            total.add_product(x[1], height);
            total.add_product(-x[0], height);
        }
    }
    let area = total.finish();
    if area <= BigInt::ZERO {
        return Err(Error::Data(
            format!(
                "violin: area normalization requires positive curve area for group {:?}",
                profile.category_label
            )
            .into(),
        ));
    }
    Ok(area)
}

/// `numerator / denominator` is the display maximum in units of 2^-1074.
/// Round the reported maximum and each relative width independently.
fn scale_profile(
    profile: &mut PreparedViolinProfile,
    numerator: &BigInt,
    denominator: &BigInt,
) -> Result<()> {
    let maximum =
        signed_ratio(numerator.clone(), denominator.magnitude() << 1074_usize).map_err(|_| {
            Error::Data(
                format!(
                    "violin: display maximum exceeds finite binary64 for group {:?}",
                    profile.category_label
                )
                .into(),
            )
        })?;
    if maximum <= 0. {
        return Err(Error::Data(
            "violin: normalization requires a positive display maximum".into(),
        ));
    }
    let values = profile_display_values(profile);
    // Most profiles, including each comparison class's tallest profile,
    // have an exactly representable divisor.
    let widths = if units(maximum)? * denominator == *numerator {
        values.map(|v| v / maximum).collect()
    } else {
        crate::data::source::collect_source(values.map(|value| {
            crate::operation::check()?;
            signed_ratio(units(value)? * denominator, numerator.magnitude().clone())
        }))?
    };
    profile.display_maximum = maximum;
    profile.display_widths = widths;
    Ok(())
}

/// Normalize a flat slice of mutable profile references using `PopulationKeys`/`Partition`
/// directly from each profile's raw densities, raw area, and raw count.
fn normalize_profiles(
    normalization: ViolinNormalization,
    profile_scope: &DistributionScope,
    family: &str,
    pop_keys: &PopulationKeys<'_>,
    profiles: &mut [&mut PreparedViolinProfile],
) -> Result<()> {
    // Always validate profile_scope even under Width normalization!
    let mut part = Partition::new(pop_keys, profile_scope)?;
    match normalization {
        ViolinNormalization::Width => {
            for p in profiles.iter_mut() {
                let peak = profile_peak(p);
                if peak <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "{family}: group {:?} has no positive density",
                            p.category_label
                        )
                        .into(),
                    ));
                }
                p.display_maximum = peak;
                p.display_widths = profile_display_values(p).map(|v| v / peak).collect();
            }
        }
        ViolinNormalization::Count => {
            let mut classes = Vec::with_capacity(profiles.len());
            let mut max_by_class: HashMap<usize, u64> = HashMap::new();
            for p in profiles.iter() {
                let cls = part.index(&p.partition_row)?;
                let n = p.count.ok_or_else(|| {
                    Error::Data(
                        format!(
                            "{family}: count normalization requires real counts for group {:?}",
                            p.category_label
                        )
                        .into(),
                    )
                })?;
                let entry = max_by_class.entry(cls).or_insert(0);
                *entry = (*entry).max(n);
                classes.push(cls);
            }
            for (p, cls) in profiles.iter_mut().zip(classes) {
                let max_n = max_by_class[&cls];
                if max_n == 0 {
                    return Err(Error::Data(
                        format!(
                            "{family}: count normalization requires positive counts in comparison scope"
                        )
                        .into(),
                    ));
                }
                let n = p.count.expect("validated profile count");
                let peak = profile_peak(p);
                if n == 0 {
                    p.display_maximum = peak;
                    p.display_widths.fill(0.);
                } else {
                    scale_profile(p, &(units(peak)? * max_n), &BigInt::from(n))?;
                }
            }
        }
        ViolinNormalization::Area => {
            let mut groups = Vec::with_capacity(profiles.len());
            let mut maxima: HashMap<usize, BigRational> = HashMap::new();
            for p in profiles.iter() {
                let cls = part.index(&p.partition_row)?;
                let area = profile_area(p)?;
                let peak = BigRational::new(units(profile_peak(p))?, area.clone());
                let maximum = maxima.entry(cls).or_default();
                if peak > *maximum {
                    *maximum = peak;
                }
                groups.push((cls, area));
            }
            for (p, (cls, area)) in profiles.iter_mut().zip(groups) {
                let maximum = &maxima[&cls];
                scale_profile(p, &(area * maximum.numer()), maximum.denom())?;
            }
        }
    }
    Ok(())
}

/// Apply single-panel profile normalization via `PopulationKeys`/`Partition`.
pub(crate) fn apply_panel_normalization(
    chart: &PlotDescription,
    pop_keys: &PopulationKeys<'_>,
    profiles: &mut [PreparedViolinProfile],
) -> Result<()> {
    let mut refs: Vec<&mut PreparedViolinProfile> = profiles.iter_mut().collect();
    normalize_profiles(
        chart.profile_normalization(),
        chart.profile_scope(),
        chart.kind().name(),
        pop_keys,
        &mut refs,
    )
}

/// Apply cross-panel `profile_scope` (`Plot`, `By(...)`, etc.) normalization across
/// all panels of a faceted Violin or Ridgeline directly from raw counts/densities/areas
/// via `PopulationKeys`/`Partition`.
pub(crate) fn apply_cross_panel_normalization(
    chart: &PlotDescription,
    panels: &mut [&mut PreparedViolin],
) -> Result<()> {
    let pop_keys = violin_population_keys(chart);
    let mut refs: Vec<&mut PreparedViolinProfile> = panels
        .iter_mut()
        .flat_map(|prepared| prepared.profiles.iter_mut())
        .collect();
    normalize_profiles(
        chart.profile_normalization(),
        chart.profile_scope(),
        chart.kind().name(),
        &pop_keys,
        &mut refs,
    )
}

pub(crate) fn profile_peak(p: &PreparedViolinProfile) -> f64 {
    if p.close_ends && p.densities.len() > 2 {
        p.densities[1..p.densities.len() - 1]
            .iter()
            .copied()
            .fold(0.0_f64, f64::max)
    } else {
        p.densities.iter().copied().fold(0.0_f64, f64::max)
    }
}

pub(crate) fn profile_display_values(
    p: &PreparedViolinProfile,
) -> Box<dyn Iterator<Item = f64> + '_> {
    if p.close_ends {
        Box::new(crate::stats::distribution::closed_density(&p.densities))
    } else {
        Box::new(p.densities.iter().copied())
    }
}
