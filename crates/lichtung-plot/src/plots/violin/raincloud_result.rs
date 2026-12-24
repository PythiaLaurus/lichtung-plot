//! Scientific readback of the three independent raincloud geometry domains.

use crate::plots::categorical_distribution::result::{group_slots, sample_value};
use crate::{
    builder::PlotDescription,
    data::{DataRole, PlotData, SourceMembers},
    elements::ElementRef,
    plots::RaincloudGeometry,
    stats::results::numeric_column,
    Result,
};

impl super::PreparedViolin {
    pub(crate) fn raincloud_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<RaincloudGeometry> {
        let profiles = self.scientific_result(chart, owner)?;
        let summaries = profiles.get_summaries().expect("actual sampled summary");
        let points = profiles
            .get_observations()
            .expect("actual sampled observations");
        let input = sample_value(chart, owner)?;
        let (positions, _) = chart
            .input_ref()
            .positions()
            .expect("sampled raincloud positions");
        let category = positions.values();
        let slots = group_slots(&self.sample)?;
        let n = self.grid.len();
        let density_slots = crate::data::source::collect_source(
            slots
                .iter()
                .flat_map(|&slot| std::iter::repeat_n(slot, n).map(Ok)),
        )?;
        let observations = || {
            self.sample
                .groups
                .iter()
                .flat_map(|group| &group.observations)
        };
        let point_slots = crate::data::source::collect_source(
            observations().map(|observation| Ok(observation.alpha.slot)),
        )?;
        let category_dimension = category.name();
        let value_name = input.info().name().unwrap_or("value");
        let mut strip = numeric_column(
            "normalized_strip",
            observations().map(|observation| {
                crate::plots::distribution_sample::source_row_unit(observation.alpha.source_row)
            }),
        )?;
        if self.measure.is_some() {
            strip = strip.unit("1")?;
        }
        let geometry = RaincloudGeometry::new(
            if category_dimension.trim().is_empty() {
                "category"
            } else {
                category_dimension
            },
            if value_name.trim().is_empty() {
                "value"
            } else {
                value_name
            },
            category.select_positions(&slots)?,
            summaries.q1().clone(),
            summaries.median().clone(),
            summaries.q3().clone(),
            category.select_positions(&density_slots)?,
            profiles.coordinate().clone(),
            profiles.normalized_width().clone(),
            category.select_positions(&point_slots)?,
            points.values().clone(),
            strip,
        );
        let geometry = if let Some(series) = chart.legend_group_values() {
            geometry.with_hue(
                if series.original_name().trim().is_empty() {
                    "series"
                } else {
                    series.original_name()
                },
                series.select(&slots)?,
                series.select(&density_slots)?,
                series.select(&point_slots)?,
            )
        } else {
            geometry
        };
        let relation = |domain: &crate::data::DataDomainInfo| {
            crate::data::source::collect_source(
                profiles
                    .result_domains()
                    .relation(domain.reference())?
                    .iter()
                    .cloned()
                    .map(Ok),
            )
        };
        let members = [
            relation(&summaries.domains()[0])?,
            relation(&profiles.domains()[0])?,
            relation(&points.domains()[0])?,
        ];
        let source_rows = points.source_rows().cloned();
        geometry.with_result_domains(owner, members, source_rows.as_ref(), Some(profiles))
    }
}

pub(crate) fn supplied_result(
    prepared: &super::precomputed::PreparedRaincloud,
    chart: &PlotDescription,
    owner: &ElementRef,
) -> Result<RaincloudGeometry> {
    let originals = chart.primary_layer_data(&owner.declaration());
    let supplied = crate::data::select_value(&originals, DataRole::Geometry.into())?;
    let geometry = prepared.geometry.as_ref();
    let [summary, density, points] = supplied.info().domains() else {
        return Err(crate::Error::Render(
            "raincloud geometry has no three independent input domains".into(),
        ));
    };
    let relation = |domain: &crate::data::DataDomainInfo, slots: Option<&[usize]>| {
        crate::data::source::collect_source((0..domain.shape()[0]).map(|slot| {
            let source = slots.map_or(slot, |order| order[slot]);
            Ok(Some(SourceMembers::from_domains(&[domain], [source])?))
        }))
    };
    geometry.clone().with_result_domains(
        owner,
        [
            relation(summary, None)?,
            relation(density, prepared.density_slots.as_deref())?,
            relation(points, None)?,
        ],
        points.source_rows(),
        geometry.get_profiles().cloned(),
    )
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<RaincloudGeometry> {
    if chart.raincloud_geometry_input().is_some() {
        let (marks, _, _) = super::precomputed::prepare(chart)?;
        supplied_result(&marks, chart, owner)
    } else {
        super::prepare(chart, data, None)?
            .0
            .raincloud_result(chart, owner)
    }
}

crate::orchestrator::science::stat_result_api!(
    Raincloud,
    RaincloudGeometry,
    |source, data, layer| prepare_result(source, data, layer)
);

#[cfg(test)]
#[test]
fn raincloud_readback_uses_one_evaluation_and_native_supply_uses_none() {
    use crate::stats::distribution::KDE_CALLS;
    let plot = crate::Plot::raincloud(crate::plots::RaincloudInput::samples(
        crate::CategoryValues::new("category", ["a", "a", "a", "b", "b", "b"]).unwrap(),
        crate::NumericValues::new("value", [1., 2., 4., 3., 5., 6.]),
    ));
    KDE_CALLS.with(|count| count.set(0));
    let run = plot.render_with_results().unwrap();
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 2);
    let crate::stats::ScientificResult::Raincloud(geometry) = run.results()[0].value() else {
        panic!("actual raincloud")
    };
    let supplied = crate::Plot::raincloud(crate::plots::RaincloudInput::geometry(geometry.clone()));
    let result = supplied.stat_result().unwrap();
    supplied.render().unwrap();
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 2);
    assert_eq!(geometry, &result);
    assert_eq!(geometry.domains().len(), 3);
    assert_ne!(
        geometry.domains()[0].reference(),
        result.domains()[0].reference()
    );
}
