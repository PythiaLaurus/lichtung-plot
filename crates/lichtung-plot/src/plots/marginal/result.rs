//! Actual independent marginal KDEs in their consuming regions.

use crate::{
    builder::PlotDescription,
    data::{DataRole, GroupKey, PlotData, SourceMembers},
    elements::ElementRef,
    layout::{MarginalRegion, PanelPath, PanelStep},
    operation::OperationOptions,
    plots::{
        density::result::{DensityDisplay, DensityValues},
        DensityResult,
    },
    Result,
};

impl super::PreparedMarginal {
    pub(crate) fn scientific_results(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
        side: usize,
    ) -> Result<Vec<DensityResult>> {
        let (grid, densities) = self.curves.region(side);
        region_results(
            chart,
            owner,
            side,
            &self.groups,
            (grid, densities),
            &self.measures[side].units,
            None,
        )
    }
}

fn region_results(
    chart: &PlotDescription,
    owner: &ElementRef,
    side: usize,
    groups: &[super::HueGroup],
    (grid, densities): (&[f64], &[Vec<f64>]),
    units: &crate::plots::kde_units::KdeUnits,
    selected: Option<usize>,
) -> Result<Vec<DensityResult>> {
    let originals = chart.primary_layer_data(&owner.declaration());
    let role = if side == 0 { DataRole::X } else { DataRole::Y };
    let input = crate::data::select_value(&originals, role.into())?;
    let name = input
        .info()
        .name()
        .unwrap_or(if side == 0 { "x" } else { "y" });
    let divisor = super::display_maximum(densities);
    let mut results = Vec::new();
    for (index, (group, density)) in groups.iter().zip(densities).enumerate() {
        if selected.is_some_and(|requested| requested != index) {
            continue;
        }
        let members = SourceMembers::from_slots(&[&input], group.density_slots.iter().copied())?;
        let display = crate::data::source::collect_source(
            crate::stats::distribution::closed_density(density).map(Ok),
        )?;
        let result = DensityResult::from_curve(
            DensityValues {
                cumulative: None,
                measure: units.measure.as_ref(),
                name,
                density_name: "density",
                grid,
                densities: density,
                bandwidth: Some(group.distribution(side).1),
                kernel: Some(chart.density_kernel_spec().clone()),
                weight_sum: None,
                denominator: Some(group.density_slots.len()),
                display: Some(DensityDisplay {
                    values: &display,
                    divisor: Some(divisor),
                    weight: None,
                    common_count: None,
                }),
            },
            chart,
            owner,
            &group.identity,
            crate::plots::density::result::DensityMembers::Group(&members),
        )?;
        crate::data::source::reserve_source(&mut results, 1)?;
        results.push(result);
    }
    Ok(results)
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
    side: usize,
    selected: Option<&GroupKey>,
) -> Result<Vec<DensityResult>> {
    let paired = super::paired_rows(chart, data)?;
    let index =
        crate::data::group_key::resolve_group(chart, owner, &paired.channels.identities, selected)?;
    // The display divisor is the maximum across all curves on this strip.
    let (mut groups, _) = super::build_groups(chart, data, paired, [side == 0, side == 1])?;
    let measure = super::measurements::StripMeasure::prepare(
        chart,
        &groups,
        side,
        data.primary_input(side).window,
        true,
    )?;
    let (grid, densities) = measure.finish(
        &mut groups,
        side,
        measure.display_range.expect("active strip"),
    )?;
    region_results(
        chart,
        owner,
        side,
        &groups,
        (&grid, &densities),
        &measure.units,
        Some(index),
    )
}

pub(crate) fn region(panel: &PanelPath) -> Result<usize> {
    match panel.steps() {
        [PanelStep::Marginal(MarginalRegion::Top)] => Ok(0),
        [PanelStep::Marginal(MarginalRegion::Right)] => Ok(1),
        _ => Err(crate::Error::Data(
            "select the actual Top or Right marginal density region".into(),
        )),
    }
}

impl<K: crate::kind::MarginalFamily> crate::Plot<K> {
    /// Prepare one group's density in an actual marginal region without drawing.
    pub fn stat_result_in(&self, panel: &PanelPath) -> Result<DensityResult> {
        self.stat_result_in_with_operation(panel, &OperationOptions::default())
    }

    /// Prepare an actual marginal region with per-call operation limits.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &PanelPath,
        options: &OperationOptions,
    ) -> Result<DensityResult> {
        self.stat_result_selected(panel, None, options)
    }

    /// Prepare the selected region's density for an explicit original group.
    pub fn stat_result_group(&self, panel: &PanelPath, group: &GroupKey) -> Result<DensityResult> {
        self.stat_result_group_with_operation(panel, group, &OperationOptions::default())
    }

    /// Prepare an explicit original group with per-call operation limits.
    pub fn stat_result_group_with_operation(
        &self,
        panel: &PanelPath,
        group: &GroupKey,
        options: &OperationOptions,
    ) -> Result<DensityResult> {
        self.stat_result_selected(panel, Some(group), options)
    }

    fn stat_result_selected(
        &self,
        panel: &PanelPath,
        group: Option<&GroupKey>,
        options: &OperationOptions,
    ) -> Result<DensityResult> {
        let side = region(panel)?;
        let chart = self.description();
        if let Some(mounted) = &chart.payload.strips[side] {
            return Err(crate::Error::Data(
                format!(
                    "{} uses its own scientific results; select the mounted plot",
                    mounted.binding.strip.name()
                )
                .into(),
            ));
        }
        crate::orchestrator::science::with_scope(chart, panel, options, |chart, data, owner| {
            DensityResult::only(prepare_result(chart, data, owner, side, group)?)
        })
    }
}
