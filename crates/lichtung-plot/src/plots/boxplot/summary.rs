//! Caller-supplied `BoxSummary` preparation without sample estimation.

use std::collections::{HashMap, HashSet};

use crate::alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind};
use crate::builder::PlotDescription;
use crate::data::{GroupKey, PlotData, RawKey};
use crate::plots::boxplot::{BoxOutlier, BoxStats, PreparedBoxplot};
use crate::plots::distribution_sample::{
    DistributionGroup, DistributionObservation, DistributionSample,
};
use crate::plots::violin::curves::series_dim_index;
use crate::plots::BoxSummary;
use crate::spec::{BoxFliers, BoxNotch};
use crate::{Error, Result};

use super::stats::is_far_outlier;

#[expect(
    clippy::too_many_lines,
    reason = "validates supplied BoxSummary domains, authored-unit classification, and target-unit conversion in one pass"
)]
pub(crate) fn prepare_summary(
    chart: &PlotDescription,
    summary: &BoxSummary,
    data: PlotData<'_, '_>,
) -> Result<(PreparedBoxplot, Vec<String>, Vec<String>)> {
    let spec = chart.boxplot_spec();
    if chart.series_values().is_some() {
        return Err(Error::Data(
            "boxplot summary: supply series as part of the BoxSummary group keys".into(),
        ));
    }
    if spec.has_sample_estimation_options() {
        return Err(Error::Data(
            "boxplot summary: supplied BoxSummary cannot be combined with sample quartile_method, whiskers, or auto_range"
                .into(),
        ));
    }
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
    let authored_unit = chart
        .input_unit(1)
        .or_else(|| position.as_ref().map(crate::units::Converter::source))
        .or_else(|| {
            [
                summary.q1(),
                summary.median(),
                summary.q3(),
                summary.low(),
                summary.high(),
            ]
            .into_iter()
            .chain(summary.get_means())
            .chain(
                summary
                    .get_notches()
                    .into_iter()
                    .flat_map(|b| [b.lower(), b.upper()]),
            )
            .chain(
                summary
                    .get_fences()
                    .into_iter()
                    .flat_map(|b| [b.lower(), b.upper()]),
            )
            .chain(
                summary
                    .get_outliers()
                    .map(crate::data::GroupedObservations::values),
            )
            .find_map(crate::NumericValues::get_unit)
        });

    // Stage 1 converters align every supplied numeric column into the common authored
    // analysis unit using strictly compatible affine conversions (no nonlinear equivalency).
    let authored_conv = |col: &crate::NumericValues| -> Result<Option<crate::units::Converter>> {
        if let (Some(base), Some(u)) = (authored_unit, col.get_unit()) {
            if !u.same_representation(base) {
                return u.converter_to(base).map(Some);
            }
        }
        Ok(None)
    };

    let q1_auth = authored_conv(summary.q1())?;
    let med_auth = authored_conv(summary.median())?;
    let q3_auth = authored_conv(summary.q3())?;
    let low_auth = authored_conv(summary.low())?;
    let high_auth = authored_conv(summary.high())?;
    let mean_auth = summary
        .get_means()
        .map(&authored_conv)
        .transpose()?
        .flatten();
    let notch_lo_auth = summary
        .get_notches()
        .map(|b| authored_conv(b.lower()))
        .transpose()?
        .flatten();
    let notch_hi_auth = summary
        .get_notches()
        .map(|b| authored_conv(b.upper()))
        .transpose()?
        .flatten();
    let fence_lo_auth = summary
        .get_fences()
        .map(|b| authored_conv(b.lower()))
        .transpose()?
        .flatten();
    let fence_hi_auth = summary
        .get_fences()
        .map(|b| authored_conv(b.upper()))
        .transpose()?
        .flatten();

    let convert_opt = |conv: Option<&crate::units::Converter>, v: f64| -> Result<f64> {
        match conv {
            Some(c) => c.convert(v),
            None => Ok(v),
        }
    };

    let group_keys = summary.groups();
    let dims = group_keys.dimensions();
    let cols = group_keys.columns();
    let series_idx = series_dim_index(dims);
    let n = group_keys.len();

    // Validate explicit facet dimensions on BoxSummary against active plot-level facet bindings.
    let facet_spec = chart.facet_spec();
    for (dim_role, plot_field) in [
        (
            crate::data::GroupDimension::FacetRow,
            facet_spec.and_then(|f| f.row_values()),
        ),
        (
            crate::data::GroupDimension::FacetColumn,
            facet_spec.and_then(|f| f.column_values().or_else(|| f.wrap_values())),
        ),
    ] {
        let target_dim = crate::data::GroupDimensionRef::Role(dim_role);
        if let Some(dim_idx) = dims.iter().position(|d| *d == target_dim) {
            if let Some(field) = plot_field {
                if field.len() != n {
                    return Err(Error::Data(
                        format!(
                            "boxplot summary: plot {dim_role:?} length ({}) differs from summary rows ({n})",
                            field.len()
                        )
                        .into(),
                    ));
                }
                for row in 0..n {
                    if row % 1024 == 0 {
                        crate::operation::checkpoint()?;
                    }
                    let sum_key = cols[dim_idx].position_key(row);
                    let plot_key = field.key_at(row);
                    if sum_key != plot_key {
                        return Err(Error::Data(
                            format!(
                                "boxplot summary: {dim_role:?} key mismatch at row {row} between summary and plot facet"
                            )
                            .into(),
                        ));
                    }
                }
            } else {
                // Reject multiple distinct facet values when no matching plot-level facet split exists.
                let mut distinct = HashSet::new();
                for row in 0..n {
                    if let Some(k) = cols[dim_idx].position_key(row) {
                        distinct.insert(k);
                        if distinct.len() > 1 {
                            return Err(Error::Data(
                                format!(
                                    "boxplot summary: carries multiple {dim_role:?} levels without a matching plot facet"
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
        }
    }

    // Global ordered series keys so faceted panels preserve consistent series colors and slots.
    let mut full_series_keys: Vec<RawKey> = Vec::new();
    let mut full_series_labels: Vec<String> = Vec::new();
    let mut full_series_index: HashMap<RawKey, usize> = HashMap::new();
    if let Some(idx) = series_idx {
        for row in 0..n {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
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

    let use_selection = !data.is_full_plot();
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

    let draw_notch = match spec.notch {
        Some(BoxNotch::None) => false,
        Some(BoxNotch::Supplied) | None => summary.get_notches().is_some(),
        Some(BoxNotch::Asymptotic | BoxNotch::Bootstrap { .. }) => unreachable!(),
    };

    let mut groups: Vec<DistributionGroup> = Vec::new();
    let mut stats: Vec<BoxStats> = Vec::new();
    crate::data::source::reserve_source(&mut groups, selected_rows.len())?;
    crate::data::source::reserve_source(&mut stats, selected_rows.len())?;

    // Stage 1: assemble every panel summary in the common authored analysis unit.
    for &row in &selected_rows {
        crate::operation::check()?;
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

        let q1 = convert_opt(
            q1_auth.as_ref(),
            summary.q1().get(row).flatten().expect("validated q1"),
        )?;
        let median = convert_opt(
            med_auth.as_ref(),
            summary
                .median()
                .get(row)
                .flatten()
                .expect("validated median"),
        )?;
        let q3 = convert_opt(
            q3_auth.as_ref(),
            summary.q3().get(row).flatten().expect("validated q3"),
        )?;
        let lo_whisker = convert_opt(
            low_auth.as_ref(),
            summary.low().get(row).flatten().expect("validated low"),
        )?;
        let hi_whisker = convert_opt(
            high_auth.as_ref(),
            summary.high().get(row).flatten().expect("validated high"),
        )?;
        if !(lo_whisker <= q1 && q1 <= median && median <= q3 && q3 <= hi_whisker) {
            return Err(Error::Data(
                format!(
                    "boxplot summary: row {row} must satisfy low <= q1 <= median <= q3 <= high in common units \
                     (got {lo_whisker}, {q1}, {median}, {q3}, {hi_whisker})"
                )
                .into(),
            ));
        }

        let fences = if let Some(f) = summary.get_fences() {
            let flo = convert_opt(
                fence_lo_auth.as_ref(),
                f.lower().get(row).flatten().expect("validated fence lower"),
            )?;
            let fhi = convert_opt(
                fence_hi_auth.as_ref(),
                f.upper().get(row).flatten().expect("validated fence upper"),
            )?;
            if flo > fhi {
                return Err(Error::Data(
                    format!("boxplot summary fences: inverted bounds ({flo}, {fhi}) at row {row}")
                        .into(),
                ));
            }
            Some((flo, fhi))
        } else {
            None
        };
        let mean = if let Some(m) = summary.get_means() {
            Some(convert_opt(
                mean_auth.as_ref(),
                m.get(row).flatten().expect("validated mean"),
            )?)
        } else {
            None
        };
        let notch = if let Some(nt) = summary.get_notches() {
            let nlo = convert_opt(
                notch_lo_auth.as_ref(),
                nt.lower()
                    .get(row)
                    .flatten()
                    .expect("validated notch lower"),
            )?;
            let nhi = convert_opt(
                notch_hi_auth.as_ref(),
                nt.upper()
                    .get(row)
                    .flatten()
                    .expect("validated notch upper"),
            )?;
            if nlo > nhi {
                return Err(Error::Data(
                    format!("boxplot summary notches: inverted bounds ({nlo}, {nhi}) at row {row}")
                        .into(),
                ));
            }
            Some((nlo, nhi))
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
        });
    }

    if groups.is_empty() {
        return Err(Error::Data("boxplot summary: no groups in panel".into()));
    }

    // Attach supplied outliers and classify far outliers in the authored analysis unit
    // BEFORE any nonlinear target-unit conversion. Never synthesize missing source_rows.
    if let Some(outliers) = summary.get_outliers() {
        crate::plots::categorical_distribution::result::check_compatible_group_dimensions(
            group_keys.dimensions(),
            outliers.groups().dimensions(),
            "boxplot summary outliers",
        )?;
        let out_auth = authored_conv(outliers.values())?;
        let out_keys = outliers.groups();
        let out_vals = outliers.values();
        let out_rows = outliers.source_rows();
        for o_idx in 0..out_vals.len() {
            if o_idx % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let full_key = &out_keys.keys()[o_idx];
            if !all_summary_keys.contains(full_key) {
                return Err(Error::Data(
                    format!(
                        "boxplot summary outliers: outlier at row {o_idx} references unknown summary group"
                    )
                    .into(),
                ));
            }
            if let Some(&stat_idx) = panel_key_to_stat.get(full_key) {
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
                let v_authored = convert_opt(out_auth.as_ref(), raw_v)?;
                let far = is_far_outlier(v_authored, stats[stat_idx].q1, stats[stat_idx].q3);
                // Preserve real explicit source_row when present; otherwise keep source_row == slot
                // so scatter_tagged emits row_id = None without synthesizing an ID.
                let source_row = out_rows.and_then(|sr| sr.get(o_idx)).unwrap_or(o_idx);
                let obs = DistributionObservation {
                    alpha: ObservationAlpha {
                        slot: o_idx,
                        source_row,
                        value: None,
                    },
                    value: v_authored,
                };
                crate::data::source::push_source(
                    &mut stats[stat_idx].fliers,
                    BoxOutlier { obs, far },
                )?;
            }
        }
    }

    // Stage 2: map authored-unit summaries and outliers into the target display unit,
    // preserving each outlier's authored-unit far classification through sorting.
    let target_unit = position.as_ref().map(|c| c.target().clone());
    if let Some(convert) = &position {
        for stat in &mut stats {
            let mut lo_f = stat.fences.map_or(stat.lo_whisker, |f| f.0);
            let mut hi_f = stat.fences.map_or(stat.hi_whisker, |f| f.1);
            crate::plots::distribution_units::summary(
                convert,
                &mut stat.median,
                [
                    (&mut stat.q1, &mut stat.q3),
                    (&mut stat.lo_whisker, &mut stat.hi_whisker),
                    (&mut lo_f, &mut hi_f),
                ],
            )?;
            if stat.fences.is_some() {
                stat.fences = Some((lo_f, hi_f));
            }
            if let Some(mean) = &mut stat.mean {
                *mean = convert.convert(*mean)?;
            }
            if let Some((n_lo, n_hi)) = &mut stat.notch {
                (*n_lo, *n_hi) = convert.convert_interval((*n_lo, *n_hi))?;
            }
            for flier in &mut stat.fliers {
                flier.obs.value = convert.convert(flier.obs.value)?;
            }
        }
    }

    for stat in &mut stats {
        crate::data::source::sort_source_by(&mut stat.fliers, |a, b| {
            a.obs
                .value
                .total_cmp(&b.obs.value)
                .then_with(|| a.obs.alpha.slot.cmp(&b.obs.alpha.slot))
        })?;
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
