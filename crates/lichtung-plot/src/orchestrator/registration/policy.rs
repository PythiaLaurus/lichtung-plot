//! Occurrence policy is separate from authored intent and prepared axis storage.

pub(crate) struct PlotScopePolicy {
    pub(crate) labels: crate::formatting::Labels,
    pub(crate) significance_indices: Vec<usize>,
    pub(crate) axis_text: AxisTextVisibility,
    /// Supplier occurrences in borrowed rail declaration order.
    pub(crate) rail_targets: Box<[crate::orchestrator::root::BorrowedAxisTarget]>,
    pub(crate) borrowed_axes: [bool; 2],
    pub(crate) borrowed_secondary_axes: Vec<(crate::coordinates::AxisSide, usize)>,
    pub(crate) replace_default_grid: [bool; 2],
    pub(crate) defer_grid_lines: bool,
    pub(crate) gutter_owner: GutterOwner,
    pub(crate) discrete_guide_use: crate::decorations::legend::discrete::scoped::GuideUse,
    pub(crate) continuous_guide_use: crate::decorations::legend::discrete::scoped::GuideUse,
    pub(crate) guide_composition: crate::guides::LegendComposition,
    pub(crate) continuous_materialization: ContinuousMaterialization,
    pub(crate) facet_scales: Option<crate::layout::FacetScales>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GutterOwner {
    Root,
    /// The Plot owns its decoration space inside its Canvas assignment.
    LocalPanel,
    Composition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContinuousMaterialization {
    Local,
    SharedFinal,
    Suppressed,
}

pub(crate) struct AxisTextVisibility {
    pub(crate) tick_labels: [bool; 2],
    pub(crate) titles: [bool; 2],
}

impl PlotScopePolicy {
    pub(crate) fn for_source(
        source: &crate::builder::PlotDescription,
        facet: Option<&crate::layout::FacetCell>,
    ) -> Self {
        let guide_use = if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
            crate::decorations::legend::discrete::scoped::GuideUse::Hidden
        } else {
            crate::decorations::legend::discrete::scoped::GuideUse::Local
        };
        Self {
            labels: source.get_labels().clone(),
            significance_indices: source
                .significance_annotations()
                .iter()
                .enumerate()
                .filter(|(_, annotation)| match facet {
                    Some(facet) => annotation.facet_cell().is_some_and(|authored| {
                        source
                            .facet_spec()
                            .is_some_and(|spec| spec.matches_original_cell(facet, authored))
                    }),
                    None => true,
                })
                .map(|(index, _)| index)
                .collect(),
            axis_text: AxisTextVisibility {
                tick_labels: [true; 2],
                titles: [!source.has_facets(); 2],
            },
            rail_targets: Box::default(),
            borrowed_axes: [false; 2],
            borrowed_secondary_axes: Vec::new(),
            replace_default_grid: [false; 2],
            defer_grid_lines: false,
            gutter_owner: if source.has_facets() {
                GutterOwner::Composition
            } else {
                GutterOwner::Root
            },
            discrete_guide_use: guide_use,
            continuous_guide_use: guide_use,
            guide_composition: source.legend_composition_spec(),
            continuous_materialization: ContinuousMaterialization::Local,
            facet_scales: source.has_facets().then(|| source.facet_scales_spec()),
        }
    }
}
