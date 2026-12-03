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
        region_results(chart, owner, side, &self.groups, grid, densities)
    }
}

fn region_results(
    chart: &PlotDescription,
    owner: &ElementRef,
    side: usize,
    groups: &[super::HueGroup],
    grid: &[f64],
    densities: &[Vec<f64>],
) -> Result<Vec<DensityResult>> {
    let originals = chart.primary_layer_data(&owner.declaration());
    let role = if side == 0 { DataRole::X } else { DataRole::Y };
    let input = crate::data::select_value(&originals, role.into())?;
    let name = input
        .info()
        .name()
        .unwrap_or(if side == 0 { "x" } else { "y" });
    let divisor = super::display_maximum(densities);
    crate::data::source::collect_source(groups.iter().zip(densities).map(|(group, density)| {
        let members =
            SourceMembers::from_slots(&[&input], group.alphas.iter().map(|alpha| alpha.slot))?;
        let display = crate::data::source::collect_source(
            crate::stats::distribution::closed_density(density).map(Ok),
        )?;
        DensityResult::from_curve(
            DensityValues {
                name,
                grid,
                densities: density,
                bandwidth: if side == 0 {
                    group.x_bandwidth
                } else {
                    group.y_bandwidth
                },
                denominator: group.alphas.len(),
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
            &members,
        )
    }))
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
    side: usize,
) -> Result<Vec<DensityResult>> {
    let (groups, _) = super::build_groups(chart, data)?;
    let range = super::range_from_groups(chart, &groups, side)?;
    let (grid, densities) = super::region_curves(&groups, range, side)?;
    region_results(chart, owner, side, &groups, &grid, &densities)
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

impl crate::Plot<crate::kind::Marginal> {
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
        crate::orchestrator::science::with_scope(chart, panel, options, |data, owner| {
            DensityResult::select(prepare_result(chart, data, owner, side)?, group)
        })
    }
}
