//! Caller-supplied `BoxSummary` preparation without sample estimation (DF16 §27g, §27ce).

use std::collections::{HashMap, HashSet};

use crate::alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind};
use crate::builder::PlotDescription;
use crate::data::{GroupKey, PlotData, RawKey};
use crate::plots::boxplot::{BoxStats, PreparedBoxplot};
use crate::plots::distribution_sample::{
    DistributionGroup, DistributionObservation, DistributionSample,
};
use crate::plots::violin::curves::series_dim_index;
use crate::plots::BoxSummary;
use crate::spec::{BoxFliers, BoxNotch};
use crate::{Error, Result};

use super::stats::is_far_outlier;

pub(crate) fn prepare_summary(
    chart: &PlotDescription,
    summary: &BoxSummary,
    data: PlotData<'_, '_>,
) -> Result<(PreparedBoxplot, Vec<String>, Vec<String>)> {
    let spec = chart.boxplot_spec();
    if chart.raw_overlay_spec().is_visible() {
        return Err(Error::Data(
            "boxplot summary: raw_overlay requires sample observations; supplied BoxSummary does not fabricate samples"
                .into(),
        ));
    }
    match spec.notch {
        Some(BoxNotch::Asymptotic) => {
            return Err(Error::Data(
                "boxplot summary: supplied BoxSummary does not estimate asymptotic notches; attach BoxSummary::notches or disable notch"
                    .into(),
            ));
        }
        Some(BoxNotch::Bootstrap { .. }) => {
            return Err(Error::Data(
                "boxplot summary: supplied BoxSummary does not run bootstrap resampling; attach BoxSummary::notches or disable notch"
                    .into(),
            ));
        }
        Some(BoxNotch::Supplied) if summary.get_notches().is_none() => {
            return Err(Error::Data(
                "boxplot summary: notch requires BoxSummary::notches (attach notches or disable notch)"
                    .into(),
            ));
        }
        _ => {}
    }
    if spec.show_means && summary.get_means().is_none() {
        return Err(Error::Data(
            "boxplot summary: show_means requires BoxSummary::means (attach means or set show_means(false))"
                .into(),
        ));
    }
    if spec.fliers == BoxFliers::Classified && summary.get_outliers().is_none() {
        return Err(Error::Data(
            "boxplot summary: classified fliers require BoxSummary::outliers (attach outliers or change fliers mode)"
                .into(),
        ));
    }

    let position = chart.distribution_position(1)?;
    let group_keys = summary.groups();
    let dims = group_keys.dimensions();
    let cols = group_keys.columns();
    let series_idx = series_dim_index(dims);
    let n = group_keys.len();

    // Global ordered series keys so faceted panels preserve consistent series colors/slots.
    let mut full_series_keys: Vec<RawKey> = Vec::new();
    let mut full_series_labels: Vec<String> = Vec::new();
    let mut full_series_index: HashMap<RawKey, usize> = HashMap::new();
    if let Some(idx) = series_idx {
        for row in 0..n {
            let sk = cols[idx].position_key(row).ok_or_else(|| {
                Error::Data(format!("boxplot summary: missing series key at row {row}").into())
            })?;
            if !full_series_index.contains_key(&sk) {
                let s_idx = full_series_keys.len();
                full_series_index.insert(sk.clone(), s_idx);
                full_series_labels.push(crate::labels::format_raw_key_display(&sk));
                full_series_keys.push(sk);
            }
        }
    }

    let use_selection = !data.is_full_plot() && data.height() > 0;
    let row_count = if use_selection { data.height() } else { n };

    let mut selected_rows: Vec<usize> = Vec::new();
    crate::data::source::reserve_source(&mut selected_rows, row_count)?;
    for local in 0..row_count {
        selected_rows.push(if use_selection {
            data.row_index(local)
        } else {
            local
        });
    }

    let mut category_keys: Vec<RawKey> = Vec::new();
    let mut category_labels: Vec<String> = Vec::new();
    let mut category_index: HashMap<RawKey, usize> = HashMap::new();

    let mut panel_key_to_stat: HashMap<GroupKey, usize> = HashMap::new();
    let mut all_summary_keys: HashSet<GroupKey> = HashSet::with_capacity(n);
    for row in 0..n {
        all_summary_keys.insert(group_keys.keys()[row].clone());
    }

    // Build converter helper for auxiliary columns that might carry a compatible unit.
    let target_unit = position.as_ref().map(|c| c.target().clone());
    let aux_converter = |col: &crate::NumericValues| -> Result<Option<crate::units::Converter>> {
        if let Some(target) = &target_unit {
            let source = col
                .get_unit()
                .or_else(|| position.as_ref().map(crate::units::Converter::source));
            if let Some(source) = source {
                return source
                    .converter_in(target, chart.axis_equivalency(1))
                    .map(Some);
            }
        }
        Ok(None)
    };

    let q1_conv = aux_converter(summary.q1())?;
    let med_conv = aux_converter(summary.median())?;
    let q3_conv = aux_converter(summary.q3())?;
    let low_conv = aux_converter(summary.low())?;
    let high_conv = aux_converter(summary.high())?;
    let mean_conv = summary
        .get_means()
        .map(&aux_converter)
        .transpose()?
        .flatten();
    let notch_lo_conv = summary
        .get_notches()
        .map(|b| aux_converter(b.lower()))
        .transpose()?
        .flatten();
    let notch_hi_conv = summary
        .get_notches()
        .map(|b| aux_converter(b.upper()))
        .transpose()?
        .flatten();
    let fence_lo_conv = summary
        .get_fences()
        .map(|b| aux_converter(b.lower()))
        .transpose()?
        .flatten();
    let fence_hi_conv = summary
        .get_fences()
        .map(|b| aux_converter(b.upper()))
        .transpose()?
        .flatten();

    let convert_opt = |conv: Option<&crate::units::Converter>, v: f64| -> Result<f64> {
        match conv {
            Some(c) => c.convert(v),
            None => Ok(v),
        }
    };
    let convert_pair = |lo_c: Option<&crate::units::Converter>,
                        hi_c: Option<&crate::units::Converter>,
                        lo: f64,
                        hi: f64|
     -> Result<(f64, f64)> {
        let a = convert_opt(lo_c, lo)?;
        let b = convert_opt(hi_c, hi)?;
        if a <= b {
            Ok((a, b))
        } else {
            Ok((b, a))
        }
    };

    let draw_notch = match spec.notch {
        Some(BoxNotch::None) => false,
        Some(BoxNotch::Supplied) | None => summary.get_notches().is_some(),
        Some(BoxNotch::Asymptotic | BoxNotch::Bootstrap { .. }) => unreachable!(),
    };

    let mut groups: Vec<DistributionGroup> = Vec::new();
    let mut stats: Vec<BoxStats> = Vec::new();
    crate::data::source::reserve_source(&mut groups, selected_rows.len())?;
    crate::data::source::reserve_source(&mut stats, selected_rows.len())?;

    for &row in &selected_rows {
        let key = group_keys.keys()[row].clone();
        let cat_key = cols[0].position_key(row).ok_or_else(|| {
            Error::Data(format!("boxplot summary: missing category key at row {row}").into())
        })?;
        let x_index = if let Some(&idx) = category_index.get(&cat_key) {
            idx
        } else {
            let idx = category_keys.len();
            category_index.insert(cat_key.clone(), idx);
            category_labels.push(crate::labels::format_raw_key_display(&cat_key));
            category_keys.push(cat_key.clone());
            idx
        };
        let (group_index, series_label) = if let Some(idx) = series_idx {
            let sk = cols[idx].position_key(row).ok_or_else(|| {
                Error::Data(format!("boxplot summary: missing series key at row {row}").into())
            })?;
            let s_idx = *full_series_index.get(&sk).expect("indexed series key");
            (s_idx, Some(full_series_labels[s_idx].clone()))
        } else {
            (0, None)
        };

        let q1_raw = summary.q1().get(row).flatten().expect("validated q1");
        let med_raw = summary
            .median()
            .get(row)
            .flatten()
            .expect("validated median");
        let q3_raw = summary.q3().get(row).flatten().expect("validated q3");
        let low_raw = summary.low().get(row).flatten().expect("validated low");
        let high_raw = summary.high().get(row).flatten().expect("validated high");

        let (q1, q3) = convert_pair(q1_conv.as_ref(), q3_conv.as_ref(), q1_raw, q3_raw)?;
        let median = convert_opt(med_conv.as_ref(), med_raw)?;
        let (lo_whisker, hi_whisker) =
            convert_pair(low_conv.as_ref(), high_conv.as_ref(), low_raw, high_raw)?;
        let fences = if let Some(f) = summary.get_fences() {
            let flo = f.lower().get(row).flatten().expect("validated fence lower");
            let fhi = f.upper().get(row).flatten().expect("validated fence upper");
            Some(convert_pair(
                fence_lo_conv.as_ref(),
                fence_hi_conv.as_ref(),
                flo,
                fhi,
            )?)
        } else {
            None
        };
        let mean = if let Some(m) = summary.get_means() {
            let mv = m.get(row).flatten().expect("validated mean");
            Some(convert_opt(mean_conv.as_ref(), mv)?)
        } else {
            None
        };
        let notch = if let Some(nt) = summary.get_notches() {
            let nlo = nt
                .lower()
                .get(row)
                .flatten()
                .expect("validated notch lower");
            let nhi = nt
                .upper()
                .get(row)
                .flatten()
                .expect("validated notch upper");
            Some(convert_pair(
                notch_lo_conv.as_ref(),
                notch_hi_conv.as_ref(),
                nlo,
                nhi,
            )?)
        } else {
            None
        };

        let stat_idx = stats.len();
        panel_key_to_stat.insert(key, stat_idx);
        groups.push(DistributionGroup {
            label: category_labels[x_index].clone(),
            group_label: series_label.clone(),
            hue_label: series_label,
            x_index,
            group_index,
            observations: Vec::new(),
            line_alpha: None,
            fill_alpha: None,
        });
        stats.push(BoxStats {
            fences,
            x_index,
            group_index,
            lo_whisker,
            q1,
            median,
            q3,
            hi_whisker,
            mean,
            notch,
            draw_notch,
            fliers: Vec::new(),
            far_flier_flags: Vec::new(),
        });
    }

    if groups.is_empty() {
        return Err(Error::Data("boxplot summary: no groups in panel".into()));
    }

    // Attach supplied outliers to their matching summary groups without inventing any.
    if let Some(outliers) = summary.get_outliers() {
        let out_conv = aux_converter(outliers.values())?;
        let out_keys = outliers.groups();
        let out_vals = outliers.values();
        let out_rows = outliers.source_rows();
        let summary_dim_count = group_keys.dimensions().len();
        let out_dim_count = out_keys.dimensions().len();
        for o_idx in 0..out_vals.len() {
            let full_key = &out_keys.keys()[o_idx];
            // Match either full GroupKey or prefix (when summary includes facet dimensions
            // or outlier keys match summary's group dimensions).
            let lookup_key = if out_dim_count == summary_dim_count {
                full_key.clone()
            } else {
                return Err(Error::Data(
                    format!(
                        "boxplot summary outliers: group key dimension count ({out_dim_count}) \
                         does not match summary ({summary_dim_count})"
                    )
                    .into(),
                ));
            };
            if !all_summary_keys.contains(&lookup_key) {
                return Err(Error::Data(
                    format!(
                        "boxplot summary outliers: outlier at row {o_idx} references unknown summary group"
                    )
                    .into(),
                ));
            }
            if let Some(&stat_idx) = panel_key_to_stat.get(&lookup_key) {
                let raw_v = out_vals.get(o_idx).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("boxplot summary outliers: missing value at row {o_idx}").into(),
                    )
                })?;
                if !raw_v.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "boxplot summary outliers: non-finite value {raw_v} at row {o_idx}"
                        )
                        .into(),
                    ));
                }
                let v = convert_opt(out_conv.as_ref(), raw_v)?;
                let source_row = out_rows.and_then(|sr| sr.get(o_idx)).unwrap_or(o_idx);
                let obs = DistributionObservation {
                    alpha: ObservationAlpha {
                        slot: o_idx,
                        source_row,
                        value: None,
                    },
                    value: v,
                };
                stats[stat_idx].fliers.push(obs);
            }
        }
        // Sort fliers per group and classify far outliers against q1/q3.
        for stat in &mut stats {
            crate::data::source::sort_source_by(&mut stat.fliers, |a, b| {
                a.value
                    .total_cmp(&b.value)
                    .then_with(|| a.alpha.slot.cmp(&b.alpha.slot))
            })?;
            stat.far_flier_flags = stat
                .fliers
                .iter()
                .map(|obs| is_far_outlier(obs.value, stat.q1, stat.q3))
                .collect();
        }
    }

    // Resolve aggregate line/fill alpha when configured.
    if let Some(cat_col) = cols[0].as_category() {
        let series_values = chart.legend_group_values();
        let mut fields = Vec::new();
        crate::data::source::reserve_source(&mut fields, 2)?;
        fields.push(cat_col.original_field());
        fields.extend(series_values.map(crate::CategoryValues::original_field));
        let line_alpha = chart.prepare_scoped_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Aggregate,
            &fields,
            data.facet_selector()?,
        )?;
        let fill_alpha = chart.prepare_scoped_alpha(
            AlphaTarget::Fill,
            AlphaUnitKind::Aggregate,
            &fields,
            data.facet_selector()?,
        )?;
        for group in &mut groups {
            let key = (cat_col, group.label.as_str());
            let series = series_values.zip(group.group_label.as_deref());
            group.line_alpha = line_alpha.aggregate(key, series)?;
            group.fill_alpha = fill_alpha.aggregate(key, series)?;
        }
    }

    let range = super::compute_display_range(&stats, spec, false);

    let sample = DistributionSample {
        group_levels: full_series_labels.clone(),
        groups,
    };

    Ok((
        PreparedBoxplot {
            sample,
            stats,
            unit: target_unit,
            range,
            supplied: Some(summary.clone()),
            selected_rows,
            category_keys,
            series_keys: full_series_keys,
        },
        category_labels,
        full_series_labels,
    ))
}
