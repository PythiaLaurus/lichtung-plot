//! Read the actual prepared letter values (centers, nested layers, and outliers).

use crate::plots::boxenplot::letter_values::{
    LetterLevel, LetterValueCenters, LetterValueLayers, LetterValues,
};
use crate::plots::categorical_distribution::result::{
    group_members, group_slots, keys_for_slots, observations, sample_value,
};
use crate::{
    builder::PlotDescription,
    data::{
        AxisValues, DataRole, GroupDimension, GroupDimensionRef, GroupKeys, GroupedObservations,
        PlotData, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    stats::results::numeric_column,
    Result,
};

impl super::PreparedBoxenplot {
    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<LetterValues> {
        if let Some(supplied) = &self.supplied {
            return self.supplied_scientific_result(chart, supplied, owner);
        }
        let input = sample_value(chart, owner)?;
        let center_groups = keys_for_slots(chart, &group_slots(&self.sample)?)?;
        let center_members = group_members(&self.sample, &input)?;
        let mut median_col = numeric_column("median", self.stats.iter().map(|stat| stat.median))?;
        if let Some(unit) = &self.unit {
            median_col = median_col.unit(unit)?;
        }

        let mut layer_group_indices: Vec<usize> = Vec::new();
        let mut layer_levels: Vec<LetterLevel> = Vec::new();
        let mut layer_lowers: Vec<f64> = Vec::new();
        let mut layer_uppers: Vec<f64> = Vec::new();
        let mut layer_members: Vec<Option<SourceMembers>> = Vec::new();

        for (g_idx, stat) in self.stats.iter().enumerate() {
            for layer in &stat.layers {
                layer_group_indices.push(g_idx);
                layer_levels.push(layer.level.clone());
                layer_lowers.push(layer.lower);
                layer_uppers.push(layer.upper);
                layer_members.push(center_members[g_idx].clone());
            }
        }

        let layer_cols: Vec<AxisValues> = center_groups
            .columns()
            .iter()
            .map(|c| c.select_positions(&layer_group_indices))
            .collect::<Result<Vec<_>>>()?;
        let layer_groups = GroupKeys::new(center_groups.dimensions().to_vec(), layer_cols)?;
        let mut lower_col = numeric_column("lower", layer_lowers.into_iter())?;
        let mut upper_col = numeric_column("upper", layer_uppers.into_iter())?;
        if let Some(unit) = &self.unit {
            lower_col = lower_col.unit(unit)?;
            upper_col = upper_col.unit(unit)?;
        }

        let outliers = observations(
            chart,
            owner,
            &input,
            self.unit.as_ref(),
            self.stats.iter().flat_map(|stat| stat.fliers.iter()),
        )?;

        let centers = LetterValueCenters::from_parts(center_groups, median_col);
        let layers =
            LetterValueLayers::from_parts(layer_groups, layer_levels, lower_col, upper_col);
        LetterValues::from_result(
            owner,
            centers,
            layers,
            center_members,
            layer_members,
            Some(outliers),
        )
    }

    fn supplied_scientific_result(
        &self,
        chart: &PlotDescription,
        supplied: &LetterValues,
        owner: &ElementRef,
    ) -> Result<LetterValues> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let supplied_value = crate::data::select_value(&originals, DataRole::Summary.into())?;
        let center_domain = supplied_value.info().domains().first();
        let layer_domain = supplied_value.info().domains().get(1);
        let outliers_domain = supplied_value.info().domains().get(2);

        let c_rows = &self.selected_center_rows;
        let orig_centers = supplied.get_centers().groups();
        let mut c_dims = orig_centers.dimensions().to_vec();
        let mut c_cols: Vec<AxisValues> = orig_centers
            .columns()
            .iter()
            .map(|c| c.select_positions(c_rows))
            .collect::<Result<Vec<_>>>()?;

        if let Some(facet) = chart.facet_spec() {
            for (dim, field) in [
                (
                    GroupDimensionRef::Role(GroupDimension::FacetRow),
                    facet.row_values(),
                ),
                (
                    GroupDimensionRef::Role(GroupDimension::FacetColumn),
                    facet.column_values().or_else(|| facet.wrap_values()),
                ),
            ] {
                if let Some(field) = field {
                    if !c_dims.contains(&dim) && field.len() == orig_centers.len() {
                        c_dims.push(dim);
                        c_cols.push(AxisValues::Category(field.select(c_rows)?));
                    }
                }
            }
        }
        let center_groups = GroupKeys::new(c_dims, c_cols)?;

        let mut median_col = numeric_column("median", self.stats.iter().map(|stat| stat.median))?;
        if let Some(unit) = &self.unit {
            median_col = median_col.unit(unit)?;
        }

        let mut layer_orig_rows: Vec<usize> = Vec::new();
        let mut layer_levels: Vec<LetterLevel> = Vec::new();
        let mut layer_lowers: Vec<f64> = Vec::new();
        let mut layer_uppers: Vec<f64> = Vec::new();
        for stat in &self.stats {
            for (layer, &orig_row) in stat.layers.iter().zip(&stat.layer_source_rows) {
                layer_orig_rows.push(orig_row);
                layer_levels.push(layer.level.clone());
                layer_lowers.push(layer.lower);
                layer_uppers.push(layer.upper);
            }
        }
        let orig_layers = supplied.get_layers().groups();
        let l_cols: Vec<AxisValues> = orig_layers
            .columns()
            .iter()
            .map(|c| c.select_positions(&layer_orig_rows))
            .collect::<Result<Vec<_>>>()?;
        let layer_groups = GroupKeys::new(orig_layers.dimensions().to_vec(), l_cols)?;
        let mut lower_col = numeric_column("lower", layer_lowers.into_iter())?;
        let mut upper_col = numeric_column("upper", layer_uppers.into_iter())?;
        if let Some(unit) = &self.unit {
            lower_col = lower_col.unit(unit)?;
            upper_col = upper_col.unit(unit)?;
        }

        let center_members = if let Some(flat_rows) = supplied.flat_center_rows() {
            if let Some(domain) = layer_domain {
                crate::data::source::collect_source(c_rows.iter().map(|&row| {
                    Ok(Some(SourceMembers::from_domains(
                        &[domain],
                        flat_rows[row].iter().copied(),
                    )?))
                }))?
            } else {
                vec![None; c_rows.len()]
            }
        } else if let Some(domain) = center_domain {
            crate::data::source::collect_source(
                c_rows
                    .iter()
                    .map(|&row| Ok(Some(SourceMembers::from_domains(&[domain], [row])?))),
            )?
        } else {
            vec![None; c_rows.len()]
        };

        let layer_members = if let Some(domain) = layer_domain {
            crate::data::source::collect_source(
                layer_orig_rows
                    .iter()
                    .map(|&row| Ok(Some(SourceMembers::from_domains(&[domain], [row])?))),
            )?
        } else {
            vec![None; layer_orig_rows.len()]
        };

        let outliers = if let Some(orig_outliers) = supplied.get_outliers() {
            let mut slots = Vec::new();
            let mut vals = Vec::new();
            for stat in &self.stats {
                for flier in &stat.fliers {
                    slots.push(flier.alpha.slot);
                    vals.push(flier.value);
                }
            }
            let o_cols: Vec<AxisValues> = orig_outliers
                .groups()
                .columns()
                .iter()
                .map(|c| c.select_positions(&slots))
                .collect::<Result<Vec<_>>>()?;
            let o_groups = GroupKeys::new(orig_outliers.groups().dimensions().to_vec(), o_cols)?;
            let mut o_vals = numeric_column(orig_outliers.values().name(), vals.into_iter())?;
            if let Some(unit) = &self.unit {
                o_vals = o_vals.unit(unit)?;
            }
            let o_sr = orig_outliers
                .source_rows()
                .map(|sr| {
                    SourceRows::new(
                        slots
                            .iter()
                            .map(|&s| sr.get(s).expect("aligned outlier source row")),
                    )
                })
                .transpose()?;
            let o_members = if let Some(domain) = outliers_domain {
                crate::data::source::collect_source(
                    slots
                        .iter()
                        .map(|&slot| Ok(Some(SourceMembers::from_domains(&[domain], [slot])?))),
                )?
            } else {
                vec![None; slots.len()]
            };
            Some(GroupedObservations::from_result(
                owner, o_groups, o_vals, o_sr, o_members,
            )?)
        } else {
            None
        };

        let centers = LetterValueCenters::from_parts(center_groups, median_col);
        let layers =
            LetterValueLayers::from_parts(layer_groups, layer_levels, lower_col, upper_col);
        LetterValues::from_result(
            owner,
            centers,
            layers,
            center_members,
            layer_members,
            outliers,
        )
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<LetterValues> {
    super::prepare(chart, data, None)?
        .0
        .scientific_result(chart, owner)
}

crate::orchestrator::science::stat_result_api!(Boxenplot, LetterValues, |source, data, layer| {
    prepare_result(source, data, layer)
});
