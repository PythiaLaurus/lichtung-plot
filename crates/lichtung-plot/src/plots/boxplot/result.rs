//! Read the actual prepared box statistics and identified outliers.

use crate::plots::categorical_distribution::result::{
    group_members, group_slots, keys_for_slots, observations, sample_value, BoxColumns, BoxSummary,
};
use crate::{
    builder::PlotDescription,
    data::{Bounds, PlotData},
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
        let input = sample_value(chart, owner)?;
        let groups = keys_for_slots(chart, &group_slots(&self.sample)?)?;
        let members = group_members(&self.sample, &input)?;
        let fields = BoxColumns {
            q1: numeric_column("q1", self.stats.iter().map(|stat| stat.q1))?,
            median: numeric_column("median", self.stats.iter().map(|stat| stat.median))?,
            q3: numeric_column("q3", self.stats.iter().map(|stat| stat.q3))?,
            low: numeric_column("low", self.stats.iter().map(|stat| stat.lo_whisker))?,
            high: numeric_column("high", self.stats.iter().map(|stat| stat.hi_whisker))?,
            fences: Some(Bounds::new(
                numeric_column("lower_fence", self.stats.iter().map(|stat| stat.lo_fence))?,
                numeric_column("upper_fence", self.stats.iter().map(|stat| stat.hi_fence))?,
            )),
        };
        let outliers = observations(
            chart,
            owner,
            &input,
            self.unit.as_ref(),
            self.stats.iter().flat_map(|stat| &stat.fliers),
        )?;
        BoxSummary::from_result(
            owner,
            groups,
            fields.measured(self.unit.as_ref())?,
            members,
            Some(outliers),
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
