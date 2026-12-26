//! Complete normalized policies retained by upstream child and height owners.
//! Prepared scientific sets are immutable within each root-local source owner;
//! domain-dependent selections additionally use that owner's range/feedback key.

use std::sync::Arc;

use super::format::NumericFormat;
use crate::orchestrator::registration::PlotRegistration;

#[derive(Debug, Clone, PartialEq, Eq)]
enum CanvasOwnerTopology {
    Grid([usize; 6]),
    Facet(crate::layout::FacetCell, [usize; 6]),
    Free(usize, [u64; 5]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NumericInputs {
    scale: crate::coordinates::AxisScale,
    y_scale: crate::coordinates::AxisScale,
    axes: [Option<Arc<NumericFormat>>; 2],
    minor_axes: [Option<Arc<NumericFormat>>; 2],
    color: Option<Arc<NumericFormat>>,
    cells: (bool, Option<Arc<NumericFormat>>),
    estimates: (bool, Option<Arc<NumericFormat>>),
    totals: Option<Arc<NumericFormat>>,
    stage_values: Option<Arc<NumericFormat>>,
    stage_percents: Option<Arc<NumericFormat>>,
    indicator: [Option<Arc<NumericFormat>>; 2],
    alpha: [Option<Arc<NumericFormat>>; 3],
    matrix: std::collections::HashMap<crate::data::RawKey, Arc<NumericFormat>>,
    owner: Option<CanvasOwnerTopology>,
}

impl NumericInputs {
    fn owner(
        registered: &PlotRegistration<'_>,
        canvas: Option<&crate::Canvas>,
    ) -> Option<CanvasOwnerTopology> {
        let canvas = canvas?;
        if let Some(cell) = &registered.scope.numeric_owner.original_facet {
            let slot = registered.scope.canvas_slot?;
            return Some(CanvasOwnerTopology::Facet(
                cell.clone(),
                canvas.owner_topology(slot)?,
            ));
        }
        if let Some(cell) = registered.scope.numeric_owner.canvas {
            return canvas
                .owner_topology_at(cell)
                .map(CanvasOwnerTopology::Grid);
        }
        let id = registered.scope.numeric_owner.free_panel?;
        canvas
            .free_owner_rect_bits(id)
            .map(|bits| CanvasOwnerTopology::Free(id, bits))
    }

    pub(crate) fn new(registered: &PlotRegistration<'_>, canvas: Option<&crate::Canvas>) -> Self {
        let source = registered.source;
        Self {
            scale: source.axis_scale_spec(),
            y_scale: source.y_axis_spec().scale.clone(),
            axes: [
                source.x_axis_spec().format.clone(),
                source.y_axis_spec().format.clone(),
            ],
            minor_axes: [
                source.x_axis_spec().minor_ticks.format.clone(),
                source.y_axis_spec().minor_ticks.format.clone(),
            ],
            color: {
                let primary_ch = source.primary_color_channel();
                registered
                    .scope
                    .scales
                    .color_format(crate::elements::LayerSlot::Primary, primary_ch, None)
                    .cloned()
                    .or_else(|| source.color_label_format_spec().cloned())
            },
            cells: (
                source.heatmap_annotations_spec(),
                source.cell_value_format_spec().cloned(),
            ),
            estimates: (
                source.estimate_labels_spec(),
                source.estimate_label_format_spec().cloned(),
            ),
            totals: source.total_format_spec().cloned(),
            stage_values: source.stage_value_format_spec().cloned(),
            stage_percents: source.stage_percent_format_spec().cloned(),
            indicator: [
                source.indicator_number_format_spec().cloned(),
                source.indicator_delta_format_spec().cloned(),
            ],
            alpha: source.alpha_label_formats().clone(),
            matrix: source.matrix_tick_formats().clone(),
            owner: Self::owner(registered, canvas),
        }
    }

    pub(crate) fn matches(
        &self,
        registered: &PlotRegistration<'_>,
        canvas: Option<&crate::Canvas>,
    ) -> bool {
        let source = registered.source;
        self.scale == source.axis_scale_spec()
            && self.owner == Self::owner(registered, canvas)
            && self.axes[0] == source.x_axis_spec().format
            && self.axes[1] == source.y_axis_spec().format
            && self.color.as_ref() == {
                let primary_ch = source.primary_color_channel();
                registered
                    .scope
                    .scales
                    .color_format(crate::elements::LayerSlot::Primary, primary_ch, None)
                    .or_else(|| source.color_label_format_spec())
            }
            && self.cells.0 == source.heatmap_annotations_spec()
            && self.cells.1.as_ref() == source.cell_value_format_spec()
            && self.estimates.0 == source.estimate_labels_spec()
            && self.estimates.1.as_ref() == source.estimate_label_format_spec()
            && self.totals.as_ref() == source.total_format_spec()
            && self.stage_values.as_ref() == source.stage_value_format_spec()
            && self.stage_percents.as_ref() == source.stage_percent_format_spec()
            && self.indicator[0].as_ref() == source.indicator_number_format_spec()
            && self.indicator[1].as_ref() == source.indicator_delta_format_spec()
            && &self.alpha == source.alpha_label_formats()
            && &self.matrix == source.matrix_tick_formats()
    }
}
