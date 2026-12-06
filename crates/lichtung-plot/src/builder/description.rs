//! Owned native inputs and authored configuration, separate from an operation.

use super::{
    Arc, AuthoredAxisSpec, BarPointLayer, BarSpacing, BooleanValues, Bounds, CategoryOrders,
    CategoryValues, FacetSpec, GuideSpec, HeatmapLayout, HeatmapNullRowAnnotation, HistogramBins,
    HistogramComposite, HistogramStat, Labels, LegendPolicy, LinePathStyle, NumericFormat,
    PlotInput, PlotKind, PlotTextAnnotation, PointLayer, QqLine, RawOverlay, RegressionBand,
    SourceRows, Theme, WaterfallLabels,
};

/// One monotonically addressed attached authored layer (`LayerSlot::Added(slot)`).
#[derive(Clone)]
pub(crate) struct AddedLayerEntry {
    pub(crate) slot: usize,
    pub(crate) layer: crate::elements::AuthoredLayer,
}

#[derive(Clone)]
pub(crate) struct PlotDescription {
    pub(crate) identity: crate::data::InstanceId,
    pub(crate) kind: PlotKind,
    pub(super) root_size: crate::layout::RootRequest,
    pub(super) title: crate::Text,
    pub(super) subtitle: crate::Text,
    pub(crate) significance_mark_style: Option<crate::elements::SignificanceMarkStyle>,
    pub(super) legend_composition: crate::guides::LegendComposition,
    pub(crate) raw_overlay: RawOverlay,
    pub(crate) regression_band: RegressionBand,
    pub(super) line_path_style: LinePathStyle,
    pub(crate) interaction_connectors: Option<bool>,
    pub(crate) payload: Arc<SharedPayload>,
}

#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent authored chart switches"
)]
pub(crate) struct SharedPayload {
    pub(crate) input: Arc<PlotInput>,
    pub(super) binding_revisions:
        std::collections::HashMap<crate::data::DataRole, crate::data::InstanceId>,
    pub(crate) domain_revisions:
        std::collections::HashMap<crate::data::DomainSlot, crate::data::InstanceId>,
    pub(crate) alpha: crate::alpha::AlphaInputs,
    pub(super) alpha_label_formats: [Option<Arc<NumericFormat>>; 3],
    pub(super) matrix_tick_formats:
        std::collections::HashMap<crate::data::RawKey, Arc<NumericFormat>>,
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) series: Option<CategoryValues>,
    pub(crate) hue: Option<CategoryValues>,
    pub(crate) group: Option<CategoryValues>,
    pub(super) caption: crate::Text,
    pub(super) x_label: crate::Text,
    pub(super) y_label: crate::Text,
    pub(super) labels: Labels,
    pub(super) axes: [AuthoredAxisSpec; 2],
    pub(super) text_layouts: crate::text::roles::TextRoles,
    pub(super) theme: Option<Arc<Theme>>,
    pub(super) default_theme: Option<Arc<Theme>>,
    pub(crate) significance: Vec<crate::significance::SignificanceAnnotation>,
    pub(super) bar_spacing: BarSpacing,
    pub(super) histogram_bins: HistogramBins,
    pub(super) histogram_stat: Option<HistogramStat>,
    pub(crate) histogram_composite: Arc<HistogramComposite>,
    pub(crate) qq_line: QqLine,
    pub(crate) point_outline_visible: bool,
    pub(super) legend_policy: LegendPolicy,
    pub(super) color_label: crate::Text,
    pub(super) raincloud_hue_label: crate::Text,
    pub(super) color_label_format: Option<Arc<NumericFormat>>,
    pub(super) continuous_color_scale: Option<crate::theme::ContinuousColorScale>,
    pub(super) heatmap_layout: HeatmapLayout,
    pub(crate) heatmap_annotations: bool,
    pub(super) cell_value_format: Option<Arc<NumericFormat>>,
    pub(crate) heatmap_null_row_annotations: Vec<HeatmapNullRowAnnotation>,
    pub(super) highlight_cells: Option<BooleanValues>,
    pub(crate) estimate_labels: bool,
    pub(super) estimate_label_format: Option<Arc<NumericFormat>>,
    pub(super) category_orders: CategoryOrders,
    pub(super) color_by_sign: bool,
    pub(crate) zero_line: bool,
    pub(crate) line_band: Option<Bounds>,
    pub(crate) estimate_status: Option<crate::data::EstimateStatusBinding>,
    pub(crate) markers_visible: bool,
    pub(crate) coefficient_reference_line: Option<f64>,
    pub(super) aspect: crate::coordinates::Aspect,
    pub(super) secondary_axes: Vec<crate::coordinates::SecondaryAxis>,
    pub(super) coordinates: crate::coordinates::Coordinates,
    pub(super) coordinate_grids: Vec<crate::coordinates::CoordinateGrid>,
    pub(super) floating_axes: Vec<crate::coordinates::FloatingAxis>,
    pub(crate) point_size: Option<(crate::NumericValues, crate::scales::SizeScale)>,
    pub(super) point_size_legend: bool,
    pub(super) point_size_label: crate::Text,
    pub(super) point_size_label_format: Option<Arc<NumericFormat>>,
    pub(crate) point_color: Option<crate::scales::ColorChannel>,
    pub(crate) line_width: Option<(crate::NumericValues, crate::scales::WidthScale)>,
    pub(super) line_width_legend: bool,
    pub(super) line_width_label: crate::Text,
    pub(super) line_width_label_format: Option<Arc<NumericFormat>>,
    pub(super) scale_color_formats:
        std::collections::HashMap<crate::scales::ScaleRef, Arc<NumericFormat>>,
    pub(super) scale_groups: Vec<crate::scales::ScaleGroup>,
    pub(super) shared_channel_domains:
        std::collections::HashMap<crate::scales::ScaleChannel, (f64, f64)>,
    pub(super) facet: Option<FacetSpec>,
    pub(super) interaction_styles: Option<Vec<crate::plots::InteractionStyle>>,
    pub(super) categorical_color_scale: Option<crate::theme::CategoricalColorScale>,
    pub(crate) waterfall_labels: Option<WaterfallLabels>,
    pub(super) total_format: Option<Arc<NumericFormat>>,
    pub(super) guides: Vec<GuideSpec>,
    pub(crate) point_layers: Vec<PointLayer>,
    pub(crate) point_layer_slots: Vec<usize>,
    pub(crate) bar_point_layers: Vec<BarPointLayer>,
    pub(crate) bar_point_layer_slots: Vec<usize>,
    pub(super) panel_text_annotations: Vec<PlotTextAnnotation>,
    pub(crate) added_layers: Vec<AddedLayerEntry>,
    pub(crate) next_added_slot: usize,
    pub(crate) primary_present: bool,
    pub(crate) primary_visible: bool,
    pub(crate) drawing_editable: bool,
    pub(crate) primary_child_ids: crate::elements::model::PrimaryChildIds,
    pub(crate) layer_draw_order: Vec<crate::elements::LayerSlot>,
    pub(crate) element_overrides: std::collections::HashMap<
        crate::elements::model::OverrideKey,
        crate::elements::model::LocalEditRecord,
    >,
    pub(super) drawing_axes: Vec<crate::coordinates::AxisRef>,
    pub(crate) point_shape_override: Option<crate::style::PointShape>,
    pub(crate) point_outline_stroke: crate::style::StyleOverride<crate::style::Stroke>,
    pub(crate) primary_path_effects: Vec<crate::style::PathEffect>,
}

impl PlotDescription {
    pub(crate) const fn legend_composition_spec(&self) -> crate::guides::LegendComposition {
        self.legend_composition
    }

    #[allow(
        clippy::too_many_lines,
        reason = "initializes every independent PlotDescription field to its explicit default"
    )]
    pub(super) fn new(input: PlotInput, kind: PlotKind) -> Self {
        Self {
            identity: crate::data::InstanceId::new(),
            kind,
            root_size: crate::layout::RootRequest::Natural,
            title: crate::Text::UNSET,
            subtitle: crate::Text::UNSET,
            significance_mark_style: None,
            legend_composition: crate::guides::LegendComposition::Combined,
            raw_overlay: RawOverlay::default(),
            regression_band: RegressionBand::default(),
            line_path_style: LinePathStyle::default(),
            interaction_connectors: None,
            payload: Arc::new(SharedPayload {
                input: Arc::new(input),
                binding_revisions: std::collections::HashMap::new(),
                domain_revisions: std::collections::HashMap::new(),
                alpha: crate::alpha::AlphaInputs::default(),
                alpha_label_formats: [None, None, None],
                matrix_tick_formats: std::collections::HashMap::new(),
                source_rows: None,
                series: None,
                hue: None,
                group: None,
                caption: crate::Text::UNSET,
                x_label: crate::Text::UNSET,
                y_label: crate::Text::UNSET,
                labels: Labels::default(),
                axes: [AuthoredAxisSpec::default(), AuthoredAxisSpec::default()],
                text_layouts: crate::text::roles::TextRoles::default(),
                theme: None,
                default_theme: Theme::captured_default(),
                significance: Vec::new(),
                bar_spacing: BarSpacing::default(),
                histogram_bins: HistogramBins::default(),
                histogram_stat: None,
                histogram_composite: Arc::new(HistogramComposite::default()),
                qq_line: QqLine::default(),
                point_outline_visible: true,
                legend_policy: LegendPolicy::Automatic,
                color_label: crate::Text::UNSET,
                raincloud_hue_label: crate::Text::UNSET,
                color_label_format: None,
                continuous_color_scale: None,
                heatmap_layout: HeatmapLayout::default(),
                heatmap_annotations: false,
                cell_value_format: None,
                heatmap_null_row_annotations: Vec::new(),
                highlight_cells: None,
                estimate_labels: false,
                estimate_label_format: None,
                category_orders: CategoryOrders::default(),
                color_by_sign: false,
                zero_line: false,
                line_band: None,
                estimate_status: None,
                markers_visible: true,
                coefficient_reference_line: None,
                aspect: crate::coordinates::Aspect::Auto,
                secondary_axes: Vec::new(),
                coordinates: crate::coordinates::Coordinates::cartesian(),
                coordinate_grids: Vec::new(),
                floating_axes: Vec::new(),
                point_size: None,
                point_size_legend: true,
                point_size_label: crate::Text::UNSET,
                point_size_label_format: None,
                point_color: None,
                line_width: None,
                line_width_legend: true,
                line_width_label: crate::Text::UNSET,
                line_width_label_format: None,
                scale_color_formats: std::collections::HashMap::new(),
                scale_groups: Vec::new(),
                shared_channel_domains: std::collections::HashMap::new(),
                facet: None,
                interaction_styles: None,
                categorical_color_scale: None,
                waterfall_labels: None,
                total_format: None,
                guides: Vec::new(),
                point_layers: Vec::new(),
                point_layer_slots: Vec::new(),
                bar_point_layers: Vec::new(),
                bar_point_layer_slots: Vec::new(),
                panel_text_annotations: Vec::new(),
                added_layers: Vec::new(),
                next_added_slot: 0,
                primary_present: kind != PlotKind::Drawing,
                primary_visible: true,
                drawing_editable: kind == PlotKind::Drawing,
                primary_child_ids: crate::elements::model::PrimaryChildIds::seed_for_kind(kind),
                layer_draw_order: if kind == PlotKind::Drawing {
                    Vec::new()
                } else {
                    vec![crate::elements::LayerSlot::Primary]
                },
                element_overrides: std::collections::HashMap::new(),
                drawing_axes: Vec::new(),
                point_shape_override: None,
                point_outline_stroke: crate::style::StyleOverride::Inherited,
                primary_path_effects: Vec::new(),
            }),
        }
    }

    pub(crate) fn payload_mut(&mut self) -> &mut SharedPayload {
        Arc::make_mut(&mut self.payload)
    }

    pub(crate) fn added_layers_spec(&self) -> &[AddedLayerEntry] {
        &self.payload.added_layers
    }

    #[allow(dead_code, reason = "used by Step 7 element edits and Step 8 overlays")]
    pub(crate) fn added_layers_mut(&mut self) -> &mut Vec<AddedLayerEntry> {
        &mut self.payload_mut().added_layers
    }

    pub(crate) fn push_added_layer(
        &mut self,
        layer: crate::elements::AuthoredLayer,
    ) -> crate::Result<usize> {
        if let Some(name) = &layer.name {
            if self
                .payload
                .added_layers
                .iter()
                .any(|e| e.layer.name.as_deref() == Some(name.as_str()))
            {
                return Err(crate::Error::Data(
                    format!("duplicate sibling layer name {name:?}").into(),
                ));
            }
        }
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot
            .checked_add(1)
            .ok_or_else(|| crate::Error::Data("added layer slot counter overflow".into()))?;
        payload.added_layers.push(AddedLayerEntry { slot, layer });
        payload
            .layer_draw_order
            .push(crate::elements::LayerSlot::Added(slot));
        Ok(slot)
    }

    pub(crate) fn push_point_layer(&mut self, layer: PointLayer) {
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot.saturating_add(1);
        payload.point_layers.push(layer);
        payload.point_layer_slots.push(slot);
        payload
            .layer_draw_order
            .push(crate::elements::LayerSlot::Added(slot));
    }

    pub(crate) fn push_bar_point_layer(&mut self, layer: BarPointLayer) {
        let payload = self.payload_mut();
        let slot = payload.next_added_slot;
        payload.next_added_slot = slot.saturating_add(1);
        payload.bar_point_layers.push(layer);
        payload.bar_point_layer_slots.push(slot);
        payload
            .layer_draw_order
            .push(crate::elements::LayerSlot::Added(slot));
    }

    pub(crate) fn primary_present_spec(&self) -> bool {
        self.payload.primary_present
    }

    pub(crate) fn primary_visible_spec(&self) -> bool {
        self.payload.primary_visible
    }

    pub(crate) fn layer_draw_order_spec(&self) -> &[crate::elements::LayerSlot] {
        &self.payload.layer_draw_order
    }

    pub(crate) fn primary_child_ids_spec(&self) -> &crate::elements::model::PrimaryChildIds {
        &self.payload.primary_child_ids
    }

    pub(crate) fn prune_source_row_overrides(&mut self, rows: &SourceRows) {
        let valid: std::collections::HashSet<usize> = rows.as_slice().iter().copied().collect();
        let primary_root = self.identity.clone();
        let payload = self.payload_mut();
        let primary_children: std::collections::HashSet<crate::data::InstanceId> =
            payload.primary_child_ids.all_ids().collect();
        payload.element_overrides.retain(|key, _| {
            let is_primary_target =
                key.instance == primary_root || primary_children.contains(&key.instance);
            if !is_primary_target {
                return true;
            }
            match &key.selection {
                Some(crate::elements::ElementSelection::RowId(id)) => valid.contains(id),
                Some(crate::elements::ElementSelection::RowSlot(_)) => false,
                _ => true,
            }
        });
    }

    pub(crate) fn drawing_axes_spec(&self) -> &[crate::coordinates::AxisRef] {
        &self.payload.drawing_axes
    }

    pub(crate) fn x_label_provided(&self) -> Option<&str> {
        self.payload
            .x_label
            .provided()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty())
    }

    pub(crate) fn y_label_provided(&self) -> Option<&str> {
        self.payload
            .y_label
            .provided()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty())
    }

    pub(crate) fn point_shape_override_spec(&self) -> Option<&crate::style::PointShape> {
        self.payload.point_shape_override.as_ref()
    }

    pub(crate) fn point_outline_stroke_spec(
        &self,
    ) -> &crate::style::StyleOverride<crate::style::Stroke> {
        &self.payload.point_outline_stroke
    }

    pub(crate) fn primary_path_effects_spec(&self) -> &[crate::style::PathEffect] {
        &self.payload.primary_path_effects
    }
}
