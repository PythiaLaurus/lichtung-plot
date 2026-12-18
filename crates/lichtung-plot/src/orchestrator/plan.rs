//! Owning selected root content, independent of the operation that measured it.

pub(crate) struct MeasuredOwnedPlan {
    #[expect(
        dead_code,
        reason = "retains the initial root allocation separately from completion; Figure uses the selected plot dimensions"
    )]
    pub(crate) measurement: super::assignment::RootAssignment,
    pub(crate) size: crate::layout::RootSize,
    pub(crate) frame: std::sync::Arc<crate::layout::RootFramePlan>,
    pub(crate) root_paint: crate::Color,
    pub(crate) content: MeasuredRootContent,
    pub(crate) inset_levels: Vec<crate::orchestrator::insets::MeasuredInsetPlan>,
    pub(crate) inset_roots: crate::orchestrator::insets::InsetRootIndex,
}

impl MeasuredOwnedPlan {
    pub(crate) fn inset_roots_for(
        &self,
        id: &crate::orchestrator::registration::PlotOccurrenceId,
    ) -> &[usize] {
        self.inset_roots.roots_for(id)
    }

    pub(crate) fn inset_plan(
        &self,
        index: usize,
    ) -> &crate::orchestrator::insets::MeasuredInsetPlan {
        &self.inset_levels[index]
    }
}

pub(crate) enum MeasuredRootContent {
    Table(crate::canvas::table::TablePlan),
    Single {
        plot: std::sync::Arc<crate::decorations::plan::MeasuredPlotPlan>,
        legend: Option<(String, crate::decorations::legend::LegendDrawPlan)>,
    },
    Facets(super::facets::OwnedFacetPlan),
    Canvas(Box<crate::canvas::OwnedCanvasPlan>),
}
