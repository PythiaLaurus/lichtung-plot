//! Occurrence policy is separate from authored intent and prepared axis storage.

pub(crate) struct LinkedAxis {
    pub(crate) owner: crate::layout::ComponentAddress,
    pub(crate) local: Option<(crate::layout::AuthoredAxisSpec, bool)>,
}

pub(crate) struct PlotScopePolicy {
    pub(crate) auto_tag: Option<Box<crate::Element>>,
    pub(crate) matrix_measurements: [bool; 2],
    /// A mounted measurement axis publishes clearance to its actual owner.
    pub(crate) linked_axes: [Option<Box<LinkedAxis>>; 2],
    pub(crate) labels: crate::formatting::Labels,
    pub(crate) significance_indices: Vec<usize>,
    pub(crate) tick_marks: [bool; 2],
    pub(crate) axis_text: AxisTextVisibility,
    /// Supplier occurrences in borrowed rail declaration order.
    pub(crate) rail_targets: Box<[crate::orchestrator::root::BorrowedAxisTarget]>,
    pub(crate) borrowed_axes: [bool; 2],
    pub(crate) borrowed_secondary_axes: Vec<(crate::coordinates::AxisSide, usize)>,
    pub(crate) replace_default_grid: [bool; 2],
    pub(crate) grid_lines: Option<Box<crate::orchestrator::root::PreparedPlotGridLines>>,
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
    pub(crate) fn is_measurement(&self, side: usize) -> bool {
        self.matrix_measurements[side] || self.linked_axes[side].is_some()
    }

    pub(crate) fn request_secondary(
        &mut self,
        reference: &crate::coordinates::AxisRef,
    ) -> crate::Result<()> {
        let crate::coordinates::AxisRef::Secondary { side, index } = *reference else {
            return Ok(());
        };
        if !self.borrowed_secondary_axes.contains(&(side, index)) {
            crate::data::source::reserve_source(&mut self.borrowed_secondary_axes, 1)?;
            self.borrowed_secondary_axes.push((side, index));
        }
        Ok(())
    }

    pub(crate) fn for_source(
        source: &crate::builder::PlotDescription,
        original_facet: Option<&crate::layout::FacetCell>,
    ) -> Self {
        let guide_use = if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
            crate::decorations::legend::discrete::scoped::GuideUse::Hidden
        } else {
            crate::decorations::legend::discrete::scoped::GuideUse::Local
        };
        Self {
            auto_tag: None,
            matrix_measurements: [false; 2],
            linked_axes: [None, None],
            labels: source.get_labels().clone(),
            significance_indices: source
                .significance_annotations()
                .iter()
                .enumerate()
                .filter(|(_, annotation)| {
                    original_facet.is_none_or(|cell| annotation.facet_cell() == Some(cell))
                })
                .map(|(index, _)| index)
                .collect(),
            tick_marks: [true; 2],
            axis_text: AxisTextVisibility {
                tick_labels: [true; 2],
                titles: [!source.has_facets(); 2],
            },
            rail_targets: Box::default(),
            borrowed_axes: [false; 2],
            borrowed_secondary_axes: Vec::new(),
            replace_default_grid: [false; 2],
            grid_lines: None,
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

/// The envelope of the *occupied* cells, computed in physical coordinates.
/// An empty intersection cannot take a label from a scientific panel.
pub(crate) struct FacetEdges {
    mode: crate::layout::FacetAxes,
    bottom: Vec<usize>,
    left: Vec<usize>,
}

impl FacetEdges {
    pub(crate) fn new(
        mode: crate::layout::FacetAxes,
        rows: usize,
        columns: usize,
        cells: impl Iterator<Item = (usize, usize)>,
    ) -> crate::Result<Self> {
        let mut edges = Self {
            mode,
            bottom: Vec::new(),
            left: Vec::new(),
        };
        if mode != crate::layout::FacetAxes::All {
            crate::data::source::reserve_source(&mut edges.bottom, columns)?;
            crate::data::source::reserve_source(&mut edges.left, rows)?;
            edges.bottom.resize(columns, 0);
            edges.left.resize(rows, usize::MAX);
            for (r, c) in cells {
                crate::operation::check()?;
                edges.bottom[c] = edges.bottom[c].max(r);
                edges.left[r] = edges.left[r].min(c);
            }
        }
        Ok(edges)
    }

    pub(crate) fn apply(&self, policy: &mut PlotScopePolicy, row: usize, column: usize) {
        use crate::layout::FacetAxes;
        if self.mode == FacetAxes::All {
            return;
        }
        for (side, outer) in [row == self.bottom[column], column == self.left[row]]
            .into_iter()
            .enumerate()
        {
            policy.axis_text.tick_labels[side] &= outer;
            policy.tick_marks[side] &= outer || self.mode == FacetAxes::OuterLabels;
        }
    }
}
