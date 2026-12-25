//! Read the actual prepared box statistics and identified outliers.

use crate::plots::categorical_distribution::result::{
    group_members, group_slots, keys_for_slots, observations, sample_value, BoxColumns, BoxSummary,
};
use crate::{
    builder::PlotDescription,
    data::{
        AxisValues, Bounds, DataRole, GroupDimension, GroupDimensionRef, GroupKeys,
        GroupedObservations, PlotData, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    stats::results::numeric_column,
    Result,
};

impl super::PreparedBoxplot {
    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<BoxSummary> {
        if let Some(supplied) = &self.supplied {
            return self.supplied_scientific_result(chart, supplied, owner);
        }
        let input = sample_value(chart, owner)?;
        let groups = keys_for_slots(chart, &group_slots(&self.sample)?)?;
        let members = group_members(&self.sample, &input)?;
        let has_fences = self.stats.iter().all(|s| s.fences.is_some());
        let has_notches = self.stats.iter().all(|s| s.notch.is_some());
        let has_means = self.stats.iter().all(|s| s.mean.is_some());
        let fields = BoxColumns {
            q1: numeric_column("q1", self.stats.iter().map(|stat| stat.q1))?,
            median: numeric_column("median", self.stats.iter().map(|stat| stat.median))?,
            q3: numeric_column("q3", self.stats.iter().map(|stat| stat.q3))?,
            low: numeric_column("low", self.stats.iter().map(|stat| stat.lo_whisker))?,
            high: numeric_column("high", self.stats.iter().map(|stat| stat.hi_whisker))?,
            means: if has_means {
                Some(numeric_column(
                    "mean",
                    self.stats.iter().map(|stat| stat.mean.unwrap()),
                )?)
            } else {
                None
            },
            notches: if has_notches {
                Some(Bounds::new(
                    numeric_column(
                        "notch_lower",
                        self.stats.iter().map(|stat| stat.notch.unwrap().0),
                    )?,
                    numeric_column(
                        "notch_upper",
                        self.stats.iter().map(|stat| stat.notch.unwrap().1),
                    )?,
                ))
            } else {
                None
            },
            fences: if has_fences {
                Some(Bounds::new(
                    numeric_column(
                        "lower_fence",
                        self.stats.iter().map(|stat| stat.fences.unwrap().0),
                    )?,
                    numeric_column(
                        "upper_fence",
                        self.stats.iter().map(|stat| stat.fences.unwrap().1),
                    )?,
                ))
            } else {
                None
            },
        };
        let outliers = observations(
            chart,
            owner,
            &input,
            self.unit.as_ref(),
            self.stats
                .iter()
                .flat_map(|stat| stat.fliers.iter().map(|f| &f.obs)),
        )?;
        let far_outliers = observations(
            chart,
            owner,
            &input,
            self.unit.as_ref(),
            self.stats
                .iter()
                .flat_map(|stat| stat.fliers.iter().filter_map(|f| f.far.then_some(&f.obs))),
        )?;
        BoxSummary::from_result(
            owner,
            groups,
            fields.measured(self.unit.as_ref())?,
            members,
            Some(outliers),
            Some(far_outliers),
        )
    }

    fn supplied_scientific_result(
        &self,
        chart: &PlotDescription,
        supplied: &BoxSummary,
        owner: &ElementRef,
    ) -> Result<BoxSummary> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let supplied_value = crate::data::select_value(&originals, DataRole::Summary.into())?;
        let summary_domain = supplied_value.info().domains().first();
        let outliers_domain = supplied_value.info().domains().get(1);

        let rows = &self.selected_rows;
        let orig_groups = supplied.groups();
        let mut dims = orig_groups.dimensions().to_vec();
        let mut cols: Vec<AxisValues> = orig_groups
            .columns()
            .iter()
            .map(|c| c.select_positions(rows))
            .collect::<Result<Vec<_>>>()?;

        // Append active plot-level facet dimensions when not already carried on the summary keys.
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
                    if !dims.contains(&dim) && field.len() == orig_groups.len() {
                        dims.push(dim);
                        cols.push(AxisValues::Category(field.select(rows)?));
                    }
                }
            }
        }
        let groups = GroupKeys::new(dims, cols)?;

        let has_fences = self.stats.iter().all(|s| s.fences.is_some());
        let has_notches = self.stats.iter().all(|s| s.notch.is_some());
        let has_means = self.stats.iter().all(|s| s.mean.is_some());
        let fields = BoxColumns {
            q1: numeric_column("q1", self.stats.iter().map(|stat| stat.q1))?,
            median: numeric_column("median", self.stats.iter().map(|stat| stat.median))?,
            q3: numeric_column("q3", self.stats.iter().map(|stat| stat.q3))?,
            low: numeric_column("low", self.stats.iter().map(|stat| stat.lo_whisker))?,
            high: numeric_column("high", self.stats.iter().map(|stat| stat.hi_whisker))?,
            means: if has_means {
                Some(numeric_column(
                    "mean",
                    self.stats.iter().map(|stat| stat.mean.unwrap()),
                )?)
            } else {
                None
            },
            notches: if has_notches {
                Some(Bounds::new(
                    numeric_column(
                        "notch_lower",
                        self.stats.iter().map(|stat| stat.notch.unwrap().0),
                    )?,
                    numeric_column(
                        "notch_upper",
                        self.stats.iter().map(|stat| stat.notch.unwrap().1),
                    )?,
                ))
            } else {
                None
            },
            fences: if has_fences {
                Some(Bounds::new(
                    numeric_column(
                        "lower_fence",
                        self.stats.iter().map(|stat| stat.fences.unwrap().0),
                    )?,
                    numeric_column(
                        "upper_fence",
                        self.stats.iter().map(|stat| stat.fences.unwrap().1),
                    )?,
                ))
            } else {
                None
            },
        };

        let (outliers, far_outliers) = if let Some(orig_outliers) = supplied.get_outliers() {
            let build_obs = |only_far: bool| -> Result<GroupedObservations> {
                let mut slots = Vec::new();
                let mut vals = Vec::new();
                for stat in &self.stats {
                    for flier in &stat.fliers {
                        if !only_far || flier.far {
                            slots.push(flier.obs.alpha.slot);
                            vals.push(flier.obs.value);
                        }
                    }
                }
                let o_cols: Vec<_> = orig_outliers
                    .groups()
                    .columns()
                    .iter()
                    .map(|c| c.select_positions(&slots))
                    .collect::<Result<Vec<_>>>()?;
                let o_groups =
                    GroupKeys::new(orig_outliers.groups().dimensions().to_vec(), o_cols)?;
                let mut o_vals = numeric_column(orig_outliers.values().name(), vals.into_iter())?;
                if let Some(unit) = &self.unit {
                    o_vals = o_vals.unit(unit)?;
                }
                // Only preserve explicit source_rows when supplied; never synthesize row IDs.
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
                let o_members =
                    if let Some(domain) = outliers_domain {
                        crate::data::source::collect_source(slots.iter().map(|&slot| {
                            Ok(Some(SourceMembers::from_domains(&[domain], [slot])?))
                        }))?
                    } else {
                        vec![None; slots.len()]
                    };
                GroupedObservations::from_result(owner, o_groups, o_vals, o_sr, o_members)
            };
            (Some(build_obs(false)?), Some(build_obs(true)?))
        } else {
            (None, None)
        };

        let summary_members = if let Some(domain) = summary_domain {
            crate::data::source::collect_source(
                rows.iter()
                    .map(|&row| Ok(Some(SourceMembers::from_domains(&[domain], [row])?))),
            )?
        } else {
            vec![None; rows.len()]
        };
        BoxSummary::from_result(
            owner,
            groups,
            fields.measured(self.unit.as_ref())?,
            summary_members,
            outliers,
            far_outliers,
        )
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<BoxSummary> {
    super::prepare(chart, data, None)?
        .0
        .scientific_result(chart, owner)
}

crate::orchestrator::science::stat_result_api!(Boxplot, BoxSummary, |source, data, layer| {
    prepare_result(source, data, layer)
});
