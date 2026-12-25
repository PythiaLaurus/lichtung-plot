//! Caller-supplied `LetterValues` preparation without sample depth estimation.

use std::collections::{HashMap, HashSet};

use crate::alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind};
use crate::builder::PlotDescription;
use crate::data::{GroupDimension, GroupDimensionRef, GroupKey, PlotData, RawKey};
use crate::plots::boxenplot::letter_values::{common_unit_converter, LetterValues};
use crate::plots::boxenplot::stats::{assign_layer_widths, BoxenLayer};
use crate::plots::boxenplot::{BoxenGroupStats, PreparedBoxenplot};
use crate::plots::categorical_distribution::result::check_compatible_group_dimensions;
use crate::plots::distribution_sample::{
    DistributionGroup, DistributionObservation, DistributionSample,
};
use crate::plots::violin::curves::series_dim_index;
use crate::{Error, Result};

#[expect(
    clippy::too_many_lines,
    reason = "validates supplied LetterValues center/layer/outlier domains, authored-unit nesting, and target-unit conversion in one pass"
)]
pub(crate) fn prepare_summary(
    chart: &PlotDescription,
    summary: &LetterValues,
    data: PlotData<'_, '_>,
) -> Result<(PreparedBoxenplot, Vec<String>, Vec<String>)> {
    let spec = chart.boxenplot_spec();
    if chart.series_values().is_some() {
        return Err(Error::Data(
            "boxenplot summary: supply series as part of the LetterValues group keys".into(),
        ));
    }
    if spec.has_sample_estimation_options() {
        return Err(Error::Data(
            "boxenplot summary: supplied LetterValues cannot be combined with sample k_depth"
                .into(),
        ));
    }
    if chart.raw_overlay_spec().is_visible() {
        return Err(Error::Data(
            "boxenplot summary: raw_overlay requires sample observations; supplied LetterValues does not fabricate samples"
                .into(),
        ));
    }

    let centers = summary.get_centers();
    let layers = summary.get_layers();
    check_compatible_group_dimensions(
        centers.groups().dimensions(),
        layers.groups().dimensions(),
        "boxenplot summary layers",
    )?;
    if let Some(outliers) = summary.get_outliers() {
        check_compatible_group_dimensions(
            centers.groups().dimensions(),
            outliers.groups().dimensions(),
            "boxenplot summary outliers",
        )?;
    }

    let position = chart.distribution_position(1)?;
    let authored_unit = chart
        .input_unit(1)
        .or_else(|| position.as_ref().map(crate::units::Converter::source))
        .or_else(|| {
            [centers.median(), layers.lower(), layers.upper()]
                .into_iter()
                .chain(
                    summary
                        .get_outliers()
                        .map(crate::data::GroupedObservations::values),
                )
                .find_map(crate::NumericValues::get_unit)
        });

    let med_auth =
        common_unit_converter(authored_unit, centers.median(), "boxenplot summary median")?;
    let lo_auth = common_unit_converter(authored_unit, layers.lower(), "boxenplot summary lower")?;
    let hi_auth = common_unit_converter(authored_unit, layers.upper(), "boxenplot summary upper")?;

    let convert_opt = |conv: Option<&crate::units::Converter>, v: f64| -> Result<f64> {
        match conv {
            Some(c) => c.convert(v),
            None => Ok(v),
        }
    };

    let group_keys = centers.groups();
    let dims = group_keys.dimensions();
    let cols = group_keys.columns();
    let series_idx = series_dim_index(dims);
    let n = group_keys.len();

    // Validate explicit facet dimensions on LetterValues against active plot-level facet bindings,
    // and reject multiple facet levels when no matching plot-level facet split exists.
    let facet_spec = chart.facet_spec();
    for (dim_role, plot_field) in [
        (
            GroupDimension::FacetRow,
            facet_spec.and_then(|f| f.row_values()),
        ),
        (
            GroupDimension::FacetColumn,
            facet_spec.and_then(|f| f.column_values().or_else(|| f.wrap_values())),
        ),
    ] {
        let target_dim = GroupDimensionRef::Role(dim_role);
        if let Some(dim_idx) = dims.iter().position(|d| *d == target_dim) {
            if let Some(field) = plot_field {
                if field.len() != n {
                    return Err(Error::Data(
                        format!(
                            "boxenplot summary: plot {dim_role:?} length ({}) differs from LetterValues centers ({n})",
                            field.len()
                        )
                        .into(),
                    ));
                }
                for row in 0..n {
                    if row % 1024 == 0 {
                        crate::operation::checkpoint()?;
                    }
                    if cols[dim_idx].position_key(row) != field.key_at(row) {
                        return Err(Error::Data(
                            format!(
                                "boxenplot summary: {dim_role:?} key mismatch at center row {row} between LetterValues and plot facet"
                            )
                            .into(),
                        ));
                    }
                }
            } else {
                let mut distinct = HashSet::new();
                for row in 0..n {
                    if row % 1024 == 0 {
                        crate::operation::checkpoint()?;
                    }
                    if let Some(k) = cols[dim_idx].position_key(row) {
                        distinct.insert(k);
                        if distinct.len() > 1 {
                            return Err(Error::Data(
                                format!(
                                    "boxenplot summary: carries multiple {dim_role:?} levels without a matching plot facet"
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
        }
    }

    // Global ordered series keys so faceted panels keep consistent series colors and slots.
    let mut full_series_keys: Vec<RawKey> = Vec::new();
    let mut full_series_labels: Vec<String> = Vec::new();
    let mut full_series_index: HashMap<RawKey, usize> = HashMap::new();
    if let Some(idx) = series_idx {
        for row in 0..n {
            let sk = cols[idx].position_key(row).ok_or_else(|| {
                Error::Data(format!("boxenplot summary: missing series key at row {row}").into())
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

    let mut selected_center_rows: Vec<usize> = Vec::new();
    crate::data::source::reserve_source(&mut selected_center_rows, row_count)?;
    for local in 0..row_count {
        selected_center_rows.push(if use_selection {
            data.row_index(local)
        } else {
            local
        });
    }

    let mut category_keys: Vec<RawKey> = Vec::new();
    let mut category_labels: Vec<String> = Vec::new();
    let mut category_index: HashMap<RawKey, usize> = HashMap::new();

    let mut panel_key_to_stat: HashMap<GroupKey, usize> = HashMap::new();
    let mut all_center_keys: HashSet<GroupKey> = HashSet::with_capacity(n);
    for row in 0..n {
        all_center_keys.insert(group_keys.keys()[row].clone());
    }

    let mut groups: Vec<DistributionGroup> = Vec::new();
    let mut stats: Vec<BoxenGroupStats> = Vec::new();
    crate::data::source::reserve_source(&mut groups, selected_center_rows.len())?;
    crate::data::source::reserve_source(&mut stats, selected_center_rows.len())?;

    for &row in &selected_center_rows {
        let key = group_keys.keys()[row].clone();
        let cat_key = cols[0].position_key(row).ok_or_else(|| {
            Error::Data(format!("boxenplot summary: missing category key at row {row}").into())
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
                Error::Data(format!("boxenplot summary: missing series key at row {row}").into())
            })?;
            let s_idx = *full_series_index.get(&sk).expect("indexed series key");
            (s_idx, Some(full_series_labels[s_idx].clone()))
        } else {
            (0, None)
        };
        let median = convert_opt(
            med_auth.as_ref(),
            centers
                .median()
                .get(row)
                .flatten()
                .expect("validated median"),
        )?;

        let stat_idx = stats.len();
        panel_key_to_stat.insert(key.clone(), stat_idx);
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
        stats.push(BoxenGroupStats {
            x_index,
            group_index,
            actual_group_key: key,
            median,
            layers: Vec::new(),
            layer_source_rows: Vec::new(),
            fliers: Vec::new(),
        });
    }

    if groups.is_empty() {
        return Err(Error::Data("boxenplot summary: no groups in panel".into()));
    }

    // Attach supplied layers to their panel groups in authored analysis units.
    let layer_keys = layers.groups();
    for l_row in 0..layers.len() {
        if l_row % 1024 == 0 {
            crate::operation::checkpoint()?;
        }
        let key = &layer_keys.keys()[l_row];
        if !all_center_keys.contains(key) {
            return Err(Error::Data(
                format!("boxenplot summary: layer at row {l_row} references unknown center group")
                    .into(),
            ));
        }
        if let Some(&stat_idx) = panel_key_to_stat.get(key) {
            let lo = convert_opt(
                lo_auth.as_ref(),
                layers
                    .lower()
                    .get(l_row)
                    .flatten()
                    .expect("validated lower"),
            )?;
            let hi = convert_opt(
                hi_auth.as_ref(),
                layers
                    .upper()
                    .get(l_row)
                    .flatten()
                    .expect("validated upper"),
            )?;
            if lo > hi {
                return Err(Error::Data(
                    format!(
                        "boxenplot summary: inverted layer endpoints ({lo}, {hi}) in common units at row {l_row}"
                    )
                    .into(),
                ));
            }
            crate::data::source::reserve_source(&mut stats[stat_idx].layers, 1)?;
            crate::data::source::reserve_source(&mut stats[stat_idx].layer_source_rows, 1)?;
            stats[stat_idx].layers.push(BoxenLayer {
                level: layers.levels()[l_row].clone(),
                lower: lo,
                upper: hi,
                lower_coincident: false,
                upper_coincident: false,
                lower_width_ratio: 1.0,
                upper_width_ratio: 1.0,
            });
            stats[stat_idx].layer_source_rows.push(l_row);
        }
    }

    // Sort layers innermost -> outermost per group and validate nesting in common units.
    for stat in &mut stats {
        if stat.layers.is_empty() {
            return Err(Error::Data(
                "boxenplot summary: group has no layers in panel".into(),
            ));
        }
        let mut order: Vec<usize> = (0..stat.layers.len()).collect();
        order.sort_by(|&a, &b| {
            let la = &stat.layers[a].level;
            let lb = &stat.layers[b].level;
            la.mass()
                .total_cmp(&lb.mass())
                .then_with(|| lb.lower_probability().total_cmp(&la.lower_probability()))
                .then_with(|| la.upper_probability().total_cmp(&lb.upper_probability()))
        });
        let sorted_layers: Vec<BoxenLayer> =
            order.iter().map(|&i| stat.layers[i].clone()).collect();
        let sorted_rows: Vec<usize> = order.iter().map(|&i| stat.layer_source_rows[i]).collect();
        for pair in sorted_layers.windows(2) {
            let inner = &pair[0];
            let outer = &pair[1];
            if outer.lower > inner.lower || outer.upper < inner.upper {
                return Err(Error::Data(
                    format!(
                        "boxenplot summary: crossing layer endpoints [{}, {}] and [{}, {}] in common units",
                        inner.lower, inner.upper, outer.lower, outer.upper
                    )
                    .into(),
                ));
            }
        }
        for layer in &sorted_layers {
            if layer.level.lower_probability() <= 0.5
                && 0.5 <= layer.level.upper_probability()
                && (stat.median < layer.lower || stat.median > layer.upper)
            {
                return Err(Error::Data(
                    format!(
                        "boxenplot summary: median {} falls outside enclosing layer [{}, {}] in common units",
                        stat.median, layer.lower, layer.upper
                    )
                    .into(),
                ));
            }
        }
        stat.layers = sorted_layers;
        stat.layer_source_rows = sorted_rows;
    }

    // Attach supplied outliers without synthesizing missing source_rows.
    if let Some(outliers) = summary.get_outliers() {
        let out_auth = common_unit_converter(
            authored_unit,
            outliers.values(),
            "boxenplot summary outliers",
        )?;
        let out_keys = outliers.groups();
        let out_vals = outliers.values();
        let out_rows = outliers.source_rows();
        for o_idx in 0..out_vals.len() {
            if o_idx % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let full_key = &out_keys.keys()[o_idx];
            if !all_center_keys.contains(full_key) {
                return Err(Error::Data(
                    format!(
                        "boxenplot summary outliers: outlier at row {o_idx} references unknown center group"
                    )
                    .into(),
                ));
            }
            if let Some(&stat_idx) = panel_key_to_stat.get(full_key) {
                let raw_v = out_vals.get(o_idx).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("boxenplot summary outliers: missing value at row {o_idx}").into(),
                    )
                })?;
                if !raw_v.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "boxenplot summary outliers: non-finite value {raw_v} at row {o_idx}"
                        )
                        .into(),
                    ));
                }
                let v_authored = convert_opt(out_auth.as_ref(), raw_v)?;
                let source_row = out_rows.and_then(|sr| sr.get(o_idx)).unwrap_or(o_idx);
                crate::data::source::reserve_source(&mut stats[stat_idx].fliers, 1)?;
                stats[stat_idx].fliers.push(DistributionObservation {
                    alpha: ObservationAlpha {
                        slot: o_idx,
                        source_row,
                        value: None,
                    },
                    value: v_authored,
                });
            }
        }
    }

    // Stage 2: convert median, nested layer intervals, and outliers into target display units.
    let target_unit = position.as_ref().map(|c| c.target().clone());
    if let Some(convert) = &position {
        for stat in &mut stats {
            stat.median = convert.convert(stat.median)?;
            for layer in &mut stat.layers {
                let (lo, hi) = convert.convert_interval((layer.lower, layer.upper))?;
                layer.lower = lo;
                layer.upper = hi;
            }
            for flier in &mut stat.fliers {
                flier.value = convert.convert(flier.value)?;
            }
        }
    }

    for stat in &mut stats {
        assign_layer_widths(
            &mut stat.layers,
            spec.width_method,
            position
                .as_ref()
                .is_some_and(crate::units::Converter::is_decreasing),
        )?;
        crate::data::source::sort_source_by(&mut stat.fliers, |a, b| {
            a.value
                .total_cmp(&b.value)
                .then_with(|| a.alpha.slot.cmp(&b.alpha.slot))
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

    let range = super::compute_display_range(&stats, spec);
    let sample = DistributionSample {
        group_levels: full_series_labels.clone(),
        groups,
    };

    Ok((
        PreparedBoxenplot {
            sample,
            stats,
            unit: target_unit,
            range,
            supplied: Some(summary.clone()),
            selected_center_rows,
            category_keys,
            series_keys: full_series_keys,
        },
        category_labels,
        full_series_labels,
    ))
}
