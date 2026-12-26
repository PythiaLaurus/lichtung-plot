//! Operation-local occurrence identity and selected input rows.

use crate::{builder::PlotDescription, Error};

mod axes;
mod colors;
mod policy;
pub(crate) use axes::{
    prepare_axis_labels, prepare_axis_source, AxisIntentRef, AxisSlot, AxisSourceWitness,
    AxisSpace, BaseAxisRef, CanvasAxisMember, DisplayExtent, ExactTicksRef, MarginalStrip,
    PreparedAxes, PreparedAxesOwner, PreparedAxisSource, PreparedCategorySource, PrimaryInput,
    SharedUnit,
};
pub(crate) use colors::{
    bar_auxiliary_hatch_allowed, channel_guides_visible, line_auxiliary_pattern_allowed,
    local_category_count, member_categorical_conditions, prepare_paint_category_channel,
    prepare_panel_categorical_colors, prepare_panel_categorical_colors_over,
    prepare_scope_categorical_colors, prepare_shared_legend_categorical_colors,
    scatter_auxiliary_shape_allowed, CategoricalBinding, CategoricalDomainSource, CategoryRows,
    PreparedCategoryChannel,
};
pub(crate) use policy::{
    ContinuousMaterialization, FacetEdges, GutterOwner, LinkedAxis, PlotScopePolicy,
};

#[derive(Debug, Clone)]
pub(crate) struct RootIdentity(pub(crate) std::sync::Arc<()>);

impl PartialEq for RootIdentity {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for RootIdentity {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CandidateId {
    pub(crate) root: RootIdentity,
    pub(crate) serial: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlotOccurrenceId {
    pub(crate) root: RootIdentity,
    pub(crate) slot: usize,
    pub(crate) layer_slot: Option<usize>,
}

/// Operation-local resolved scale overrides installed once during root registration.
/// On a [`PreparedScientificOverlay`](crate::orchestrator::scientific_overlay::PreparedScientificOverlay),
/// entries for the host's `LayerSlot::Added(slot)` are remapped to `LayerSlot::Primary`.
#[derive(Debug, Clone, Default)]
pub(crate) struct EffectiveScaleOverrides {
    pub(crate) numeric_domains:
        std::collections::HashMap<crate::scales::resolve::SharedScaleKey, (f64, f64)>,
    pub(crate) categorical_orders: std::collections::HashMap<
        crate::scales::resolve::SharedScaleKey,
        std::sync::Arc<Vec<crate::data::RawKey>>,
    >,
    pub(crate) full_groups:
        std::collections::HashMap<crate::scales::resolve::SharedScaleKey, usize>,
    pub(crate) categorical_scales: std::collections::HashMap<
        crate::scales::resolve::SharedScaleKey,
        std::sync::Arc<crate::scales::CategoricalColorScale>,
    >,
    pub(crate) categorical_auxiliary_cues:
        std::collections::HashSet<crate::scales::resolve::SharedScaleKey>,
    pub(crate) continuous_scales: std::collections::HashMap<
        crate::scales::resolve::SharedScaleKey,
        std::sync::Arc<crate::scales::ContinuousColorScale>,
    >,
    pub(crate) categorical_channels: std::collections::HashMap<
        crate::scales::resolve::SharedScaleKey,
        std::sync::Arc<PreparedCategoryChannel>,
    >,
    pub(crate) color_formats: std::collections::HashMap<
        crate::scales::resolve::SharedScaleKey,
        std::sync::Arc<crate::numeric::format::NumericFormat>,
    >,
    pub(crate) paint_mappings: std::collections::HashMap<
        crate::elements::LayerSlot,
        std::sync::Arc<crate::orchestrator::paint_scales::PaintMappingPreparations>,
    >,
}

impl EffectiveScaleOverrides {
    #[must_use]
    pub(crate) fn numeric_domain(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<(f64, f64)> {
        self.numeric_domains
            .get(&(slot, channel, component))
            .copied()
    }

    #[must_use]
    pub(crate) fn categorical_order(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&[crate::data::RawKey]> {
        self.categorical_orders
            .get(&(slot, channel, component))
            .map(|order| order.as_slice())
    }

    #[must_use]
    pub(crate) fn full_group(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<usize> {
        self.full_groups.get(&(slot, channel, component)).copied()
    }

    #[must_use]
    pub(crate) fn categorical_scale(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&crate::scales::CategoricalColorScale> {
        self.categorical_scales
            .get(&(slot, channel, component))
            .map(std::sync::Arc::as_ref)
    }

    #[must_use]
    pub(crate) fn categorical_auxiliary_cue(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> bool {
        self.categorical_auxiliary_cues
            .contains(&(slot, channel, component))
    }

    #[must_use]
    pub(crate) fn primary_categorical_auxiliary_cue(&self) -> bool {
        self.categorical_auxiliary_cues
            .iter()
            .any(|(slot, _, component)| {
                *slot == crate::elements::LayerSlot::Primary && component.is_none()
            })
    }

    #[must_use]
    pub(crate) fn categorical_channel(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&std::sync::Arc<PreparedCategoryChannel>> {
        self.categorical_channels.get(&(slot, channel, component))
    }

    #[must_use]
    pub(crate) fn categorical_colors(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&std::sync::Arc<crate::theme::CategoryColors>> {
        self.categorical_channels
            .get(&(slot, channel, component))
            .map(|channel| channel.colors_arc())
    }

    pub(crate) fn insert_categorical_channel(
        &mut self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
        prepared: std::sync::Arc<PreparedCategoryChannel>,
    ) {
        self.categorical_channels
            .insert((slot, channel, component), prepared);
    }

    #[must_use]
    pub(crate) fn primary_categorical_scale_arc(
        &self,
    ) -> Option<&std::sync::Arc<crate::scales::CategoricalColorScale>> {
        self.categorical_scales
            .iter()
            .find_map(|((slot, _, component), scale)| {
                (*slot == crate::elements::LayerSlot::Primary && component.is_none())
                    .then_some(scale)
            })
    }

    #[must_use]
    pub(crate) fn primary_categorical_order(
        &self,
    ) -> Option<&std::sync::Arc<Vec<crate::data::RawKey>>> {
        self.categorical_orders
            .iter()
            .find_map(|((slot, _, component), order)| {
                (*slot == crate::elements::LayerSlot::Primary && component.is_none())
                    .then_some(order)
            })
    }

    pub(crate) fn continuous_scale(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
    ) -> Option<&crate::scales::ContinuousColorScale> {
        self.continuous_scales
            .get(&(slot, channel, None))
            .map(std::sync::Arc::as_ref)
    }

    pub(crate) fn continuous_selection(
        &self,
        source: &PlotDescription,
        owner: &crate::theme::ColorScales,
        channel: crate::scales::ScaleChannel,
    ) -> Result<crate::scales::ContinuousColorScale, Error> {
        self.continuous_scale(crate::elements::LayerSlot::Primary, channel)
            .map_or_else(
                || source.continuous_selection_in(owner),
                |scale| Ok(scale.clone()),
            )
    }

    fn native_numeric_color_channel(
        source: &PlotDescription,
    ) -> Option<crate::scales::ScaleChannel> {
        source
            .scalar_color()
            .map(|_| source.primary_color_channel())
    }

    /// Install unconstrained continuous selections at the same boundary as
    /// coordinated selections, including native layers on a borrowed projection.
    pub(crate) fn install_local_continuous(
        &mut self,
        source: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        destination: Option<&crate::theme::ResolvedTheme>,
    ) -> Result<(), Error> {
        use crate::{
            elements::LayerSlot,
            scales::{ColorChannel, ScaleChannel},
        };
        if let Some(channel) = Self::native_numeric_color_channel(source) {
            if let std::collections::hash_map::Entry::Vacant(slot) =
                self.continuous_scales
                    .entry((LayerSlot::Primary, channel, None))
            {
                let selection = source.continuous_selection_in(theme.color_scales())?;
                let point_use = crate::scales::color_plan::native_point_use(
                    &selection,
                    source,
                    theme,
                    destination,
                );
                let selection = crate::scales::color_plan::choose_local(selection, point_use)?;
                slot.insert(std::sync::Arc::new(selection));
            }
        }
        for entry in source.added_layers_spec() {
            crate::operation::check()?;
            let Some(layer) = entry.as_authored().filter(|layer| layer.visible) else {
                continue;
            };
            if !matches!(layer.point_color, Some(ColorChannel::Numeric { .. })) {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(slot) = self.continuous_scales.entry((
                LayerSlot::Added(entry.slot),
                ScaleChannel::PointColor,
                None,
            )) {
                let default = crate::scales::ContinuousColorScale::sequential(None, None)?;
                let selection = layer
                    .continuous_color_scale
                    .as_ref()
                    .or_else(|| source.continuous_color_scale_spec())
                    .unwrap_or(&default);
                let theme_is_explicit = match selection.kind() {
                    crate::scales::ContinuousScaleKind::Diverging => {
                        theme.color_scales().diverging_is_explicit()
                    }
                    _ => theme.color_scales().sequential_is_explicit(),
                };
                if selection.has_gradient() || theme_is_explicit {
                    continue;
                }
                let Some(point_use) = crate::scales::color_plan::authored_point_use(
                    selection,
                    source,
                    layer,
                    destination,
                ) else {
                    continue;
                };
                let selection = selection.resolved_in(theme.color_scales())?;
                let selection =
                    crate::scales::color_plan::choose_local(selection, Some(point_use))?;
                slot.insert(std::sync::Arc::new(selection));
            }
        }
        Ok(())
    }

    #[must_use]
    pub(crate) fn color_format(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&std::sync::Arc<crate::numeric::format::NumericFormat>> {
        self.color_formats
            .get(&(slot, channel, component))
            .or_else(|| component.and_then(|_| self.color_formats.get(&(slot, channel, None))))
    }

    pub(crate) fn set_paint_mappings(
        &mut self,
        slot: crate::elements::LayerSlot,
        mappings: std::sync::Arc<crate::orchestrator::paint_scales::PaintMappingPreparations>,
    ) {
        self.paint_mappings.insert(slot, mappings);
    }

    pub(crate) fn paint_mappings(
        &self,
        slot: crate::elements::LayerSlot,
    ) -> Option<&std::sync::Arc<crate::orchestrator::paint_scales::PaintMappingPreparations>> {
        self.paint_mappings.get(&slot)
    }

    pub(crate) fn from_reconciled(
        reconciled: &crate::scales::resolve::ReconciledScales,
        panel_idx: usize,
        local_panel: &crate::layout::PanelPath,
        host_source: &PlotDescription,
    ) -> Self {
        let mut out = Self::default();
        let root = crate::layout::PanelPath::root();
        let mut apply_panel = |target: &crate::layout::PanelPath| {
            if let Some(entries) = reconciled.numeric_domains.get(&panel_idx) {
                for ((panel, slot, ch, comp), &dom) in entries {
                    if panel == target {
                        out.numeric_domains.insert((*slot, *ch, *comp), dom);
                    }
                }
            }
            if let Some(entries) = reconciled.categorical_orders.get(&panel_idx) {
                for ((panel, slot, ch, comp), order) in entries {
                    if panel == target {
                        out.categorical_orders
                            .insert((*slot, *ch, *comp), std::sync::Arc::clone(order));
                    }
                }
            }
            if let Some(entries) = reconciled.full_groups.get(&panel_idx) {
                for ((panel, slot, ch, comp), &gid) in entries {
                    if panel == target {
                        out.full_groups.insert((*slot, *ch, *comp), gid);
                        if let Some(scale) = reconciled.categorical_full_scale(gid) {
                            out.categorical_scales
                                .insert((*slot, *ch, *comp), std::sync::Arc::clone(scale));
                        }
                        if reconciled.categorical_full_auxiliary_cue(gid) {
                            out.categorical_auxiliary_cues.insert((*slot, *ch, *comp));
                        }
                    }
                }
            }
            if let Some(entries) = reconciled.continuous_scales.get(&panel_idx) {
                for ((panel, slot, ch, comp), scale) in entries {
                    if panel == target {
                        out.continuous_scales
                            .insert((*slot, *ch, *comp), std::sync::Arc::clone(scale));
                    }
                }
            }
            host_source.collect_normalized_color_formats_for_panel(target, &mut out.color_formats);
        };
        apply_panel(&root);
        if local_panel != &root {
            apply_panel(local_panel);
        }
        out
    }

    #[must_use]
    pub(crate) fn for_added_slot(&self, slot_id: usize, child_source: &PlotDescription) -> Self {
        let target = crate::elements::LayerSlot::Added(slot_id);
        let primary = crate::elements::LayerSlot::Primary;
        let mut out = Self::default();
        for (&(slot, ch, comp), &dom) in &self.numeric_domains {
            if slot == target {
                out.numeric_domains.insert((primary, ch, comp), dom);
            }
        }
        for ((slot, ch, comp), order) in &self.categorical_orders {
            if *slot == target {
                out.categorical_orders
                    .insert((primary, *ch, *comp), std::sync::Arc::clone(order));
            }
        }
        for (&(slot, ch, comp), &gid) in &self.full_groups {
            if slot == target {
                out.full_groups.insert((primary, ch, comp), gid);
            }
        }
        for ((slot, ch, comp), scale) in &self.categorical_scales {
            if *slot == target {
                out.categorical_scales
                    .insert((primary, *ch, *comp), std::sync::Arc::clone(scale));
            }
        }
        for &(slot, ch, comp) in &self.categorical_auxiliary_cues {
            if slot == target {
                out.categorical_auxiliary_cues.insert((primary, ch, comp));
            }
        }
        for ((slot, ch, comp), scale) in &self.continuous_scales {
            if *slot == target {
                out.continuous_scales
                    .insert((primary, *ch, *comp), std::sync::Arc::clone(scale));
            }
        }
        for ((slot, ch, comp), channel) in &self.categorical_channels {
            if *slot == target {
                out.categorical_channels
                    .insert((primary, *ch, *comp), std::sync::Arc::clone(channel));
            }
        }
        child_source.collect_normalized_color_formats_for_panel(
            &crate::layout::PanelPath::root(),
            &mut out.color_formats,
        );
        for ((slot, ch, comp), fmt) in &self.color_formats {
            if *slot == target {
                out.color_formats
                    .insert((primary, *ch, *comp), std::sync::Arc::clone(fmt));
            }
        }
        out
    }
}

pub(crate) struct Scope {
    pub(crate) id: PlotOccurrenceId,
    pub(crate) address: crate::layout::ComponentAddress,
    pub(crate) panel_prefix: crate::layout::PanelPath,
    pub(crate) canvas_slot: Option<usize>,
    pub(crate) inset_partition: Option<usize>,
    pub(crate) occurrence: crate::elements::OccurrenceIdentity,
    pub(crate) numeric_owner: crate::numeric::context::OwnerInfo,
    pub(crate) axis_numeric_owner: crate::numeric::context::OwnerInfo,
    pub(crate) rows: RowSelection,
    pub(crate) facet_shrink: Option<bool>,
    pub(crate) render_name: Option<String>,
    pub(crate) temporal_axes: [Option<crate::coordinates::time::PreparedTemporalAxis>; 2],
    pub(crate) scales: EffectiveScaleOverrides,
}

impl Scope {
    // The overlay's destination can be unrelated to the split of its source.
    pub(crate) fn source_facet_path(
        &self,
        source: &PlotDescription,
    ) -> Option<crate::layout::PanelPath> {
        self.rows
            .original_cell(source)
            .map(|cell| crate::layout::PanelPath::root().facet(cell))
    }
    pub(crate) fn local_panel_path(&self) -> crate::layout::PanelPath {
        let mut panel = crate::layout::PanelPath::root();
        // A row partition has a local facet even under a Canvas placement.
        // An independent series key belongs to the parent alone.
        if self.canvas_slot.is_none() || self.numeric_owner.facet.is_some() {
            if let Some(facet) = &self.numeric_owner.original_facet {
                panel = panel.facet(facet.clone());
            }
        }
        panel
    }
    pub(crate) fn panel_path(&self) -> crate::layout::PanelPath {
        let mut panel = self.panel_prefix.clone();
        if let Some((row, column)) = self.numeric_owner.canvas {
            panel = panel.panel(row, column);
        } else if let Some(id) = self.numeric_owner.free_panel {
            panel = panel.free_panel(id);
        }
        if let Some(facet) = &self.numeric_owner.original_facet {
            panel = panel.facet(facet.clone());
        }
        panel
    }
    pub(crate) fn set_render_name(&mut self, render_name: String) -> Result<(), Error> {
        self.axis_numeric_owner.scope =
            Some(crate::data::source::copy_source_string(&render_name)?);
        self.render_name = Some(render_name);
        Ok(())
    }

    pub(crate) fn new(
        source: &PlotDescription,
        operation: &crate::font::canonical::OperationContext,
        slot: usize,
        address: crate::layout::ComponentAddress,
        rows: RowSelection,
        facet: Option<&crate::layout::FacetCell>,
        render_name: Option<String>,
    ) -> Result<Self, Error> {
        let facet = facet
            .map(|level| {
                rows.original_cell(source)
                    .map(|key| (level, key))
                    .ok_or_else(|| {
                        Error::Render("prepared facet occurrence has no original key".into())
                    })
            })
            .transpose()?;
        let numeric_owner = crate::numeric::context::OwnerInfo::for_source(source, facet)?;
        let mut axis_numeric_owner = numeric_owner.try_copy()?;
        axis_numeric_owner.scope = render_name
            .as_deref()
            .map(crate::data::source::copy_source_string)
            .transpose()?;
        Ok(Self {
            id: PlotOccurrenceId {
                root: operation.root_identity(),
                slot,
                layer_slot: None,
            },
            address,
            panel_prefix: crate::layout::PanelPath::root(),
            canvas_slot: None,
            inset_partition: None,
            occurrence: crate::elements::OccurrenceIdentity::root_plot(source),
            numeric_owner,
            axis_numeric_owner,
            rows,
            facet_shrink: source.facet_shrink,
            render_name,
            temporal_axes: [None, None],
            scales: EffectiveScaleOverrides::default(),
        })
    }

    pub(crate) fn numeric_binding<'src, 'v>(
        &'v self,
        source: &'src PlotDescription,
        row_source: &'v crate::data::source::RowSourceContext<'src>,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::numeric::source::NumericBinding<'v>, Error>
    where
        'src: 'v,
    {
        row_source.check(source, self, operation)?;
        Ok(crate::numeric::source::NumericBinding {
            operation,
            owner: &self.numeric_owner,
            plot_id: Some(&self.id),
        })
    }

    pub(crate) fn axis_numeric_binding<'src, 'v>(
        &'v self,
        source: &'src PlotDescription,
        row_source: &'v crate::data::source::RowSourceContext<'src>,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::numeric::source::NumericBinding<'v>, Error>
    where
        'src: 'v,
    {
        row_source.check(source, self, operation)?;
        Ok(crate::numeric::source::NumericBinding {
            operation,
            owner: &self.axis_numeric_owner,
            plot_id: Some(&self.id),
        })
    }
}

pub(crate) struct PlotRegistration<'src> {
    pub(crate) native_lines: super::elements_draw::NativePartitions,
    pub(crate) source: &'src PlotDescription,
    pub(crate) scope: Scope,
    pub(crate) row_source: crate::data::source::RowSourceContext<'src>,
    pub(crate) policy: PlotScopePolicy,
    pub(crate) appearance: crate::theme::ResolvedTheme,
    pub(crate) parent_orders: ParentOrders,
    pub(crate) categorical: Option<CategoricalBinding>,
    pub(crate) axes: PreparedAxesOwner,
    pub(crate) family: PreparedFamily,
    pub(crate) guide: GuideContribution,
    pub(crate) scientific_overlays:
        Vec<crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'src>>,
    pub(crate) shared_secondary_ranges: crate::orchestrator::root::CanvasSecondaryRangeList,
    pub(crate) secondary_auto_ranges:
        std::collections::HashMap<crate::coordinates::AxisRef, (f64, f64)>,
    pub(crate) secondary_temporal: std::collections::HashMap<
        crate::coordinates::AxisRef,
        crate::coordinates::time::PreparedTemporalAxis,
    >,
    /// Frozen content-provider axes have fixed domains; measurement must not
    /// treat their unset source windows as automatic expansion opportunities.
    pub(crate) fixed_raw_windows: Option<[crate::layout::RawWindow; 2]>,
}

impl PlotRegistration<'_> {
    fn surface_stack(&self, legend_inside: bool) -> crate::output::audit::FrozenSurfaceStack {
        crate::output::audit::FrozenSurfaceStack {
            canvas: self
                .appearance
                .canvas_surface_override
                .unwrap_or(self.appearance.surfaces.get_canvas_root()),
            panel: self.appearance.surfaces.get_plot_panel(),
            legend_frame: self
                .appearance
                .legend
                .get_frame()
                .map(crate::theme::LegendFrameTheme::get_fill),
            legend_inside,
        }
    }

    fn discrete_legend_inside(&self) -> bool {
        let pos = self.source.legend_position_spec();
        !matches!(pos, crate::guides::LegendPosition::Auto)
            && !crate::decorations::plan::is_outside(pos)
    }

    fn numeric_alpha_state(
        registered: &Self,
        channel: crate::scales::ScaleChannel,
        scale: Option<&crate::scales::ContinuousColorScale>,
    ) -> (Option<f64>, Option<f64>, bool) {
        use crate::alpha::AlphaTarget;
        let target = if channel == crate::scales::ScaleChannel::FillColor {
            AlphaTarget::Fill
        } else {
            AlphaTarget::Point
        };
        let encoding = registered.source.alpha_inputs().get(target);
        if !encoding.is_theme() && encoding.get_fixed().is_none() {
            return (None, None, true);
        }
        if let Some(fixed) = encoding.get_fixed() {
            return (Some(fixed), None, false);
        }
        let mark_alpha = if target == AlphaTarget::Point
            && scale.is_none_or(|s| s.get_alpha_range().is_none())
        {
            registered
                .appearance
                .marks
                .get_points()
                .get_primary()
                .lookup_rgb_alpha()
        } else {
            None
        };
        (mark_alpha, None, false)
    }

    fn categorical_hue_channel(kind: crate::plots::PlotKind) -> crate::scales::ScaleChannel {
        use crate::plots::PlotKind;
        use crate::scales::ScaleChannel;
        match kind {
            PlotKind::Scatter
            | PlotKind::Strip
            | PlotKind::Dotplot
            | PlotKind::Matrix
            | PlotKind::Marginal => ScaleChannel::PointColor,
            PlotKind::Line
            | PlotKind::Step
            | PlotKind::PartialDependence
            | PlotKind::SummaryLine
            | PlotKind::Trajectory
            | PlotKind::LinePath
            | PlotKind::Stem
            | PlotKind::Errorbar
            | PlotKind::Interaction
            | PlotKind::Ecdf
            | PlotKind::Rugplot
            | PlotKind::Eventplot => ScaleChannel::LineColor,
            _ => ScaleChannel::FillColor,
        }
    }

    fn categorical_alphas(registered: &Self) -> (Option<f64>, Option<f64>, bool) {
        use crate::alpha::AlphaTarget;
        use crate::plots::PlotKind;

        let marks = &registered.appearance.marks;
        let (target, role) = match registered.source.kind() {
            PlotKind::Scatter
            | PlotKind::Strip
            | PlotKind::Dotplot
            | PlotKind::Matrix
            | PlotKind::Marginal => {
                let mark = marks.get_points().get_primary().get_fill_alpha();
                (AlphaTarget::Point, mark)
            }
            PlotKind::Line
            | PlotKind::Step
            | PlotKind::PartialDependence
            | PlotKind::SummaryLine
            | PlotKind::Trajectory
            | PlotKind::LinePath
            | PlotKind::Stem
            | PlotKind::Errorbar
            | PlotKind::Rugplot
            | PlotKind::Eventplot
            | PlotKind::Interaction => {
                let a = marks.get_data_lines().get_series_line().get_alpha();
                (AlphaTarget::Line, a)
            }
            PlotKind::Boxplot | PlotKind::Boxenplot => {
                let a = marks
                    .get_fills()
                    .get_bodies()
                    .get_box_body()
                    .get_fill_alpha();
                (AlphaTarget::Fill, a)
            }
            PlotKind::Violin | PlotKind::Raincloud => {
                let a = marks
                    .get_fills()
                    .get_bodies()
                    .get_violin_body()
                    .get_fill_alpha();
                (AlphaTarget::Fill, a)
            }
            PlotKind::Histogram => {
                let a = match registered.source.histogram_element_spec() {
                    crate::spec::HistogramElement::Bars => marks
                        .get_fills()
                        .get_bodies()
                        .get_histogram_bin()
                        .get_fill_alpha(),
                    crate::spec::HistogramElement::Step
                    | crate::spec::HistogramElement::FrequencyPolygon => {
                        marks.get_data_lines().get_density_line().get_alpha()
                    }
                };
                (AlphaTarget::Fill, a)
            }
            PlotKind::Density
            | PlotKind::Ridgeline
            | PlotKind::Stairs
            | PlotKind::Horizon
            | PlotKind::Area
            | PlotKind::FillBetween => {
                let a = marks
                    .get_fills()
                    .get_densities()
                    .get_density_area()
                    .get_fill_alpha();
                (AlphaTarget::Fill, a)
            }
            PlotKind::Ribbon => {
                let a = marks
                    .get_fills()
                    .get_bands()
                    .get_line_band()
                    .get_fill_alpha();
                (AlphaTarget::Fill, a)
            }
            PlotKind::Ecdf => {
                let a = marks.get_data_lines().get_density_line().get_alpha();
                (AlphaTarget::Line, a)
            }
            _ => {
                let a = marks
                    .get_fills()
                    .get_bodies()
                    .get_bar_body()
                    .get_fill_alpha();
                (AlphaTarget::Fill, a)
            }
        };
        let encoding = registered.source.alpha_inputs().get(target);
        let key = encoding.discrete_key_alpha(role);
        let independent = encoding.values().is_some();
        ((!independent).then_some(key), Some(key), independent)
    }

    fn categorical_auxiliary_cues(
        registered: &Self,
        cat_colors: &crate::theme::CategoryColors,
    ) -> (bool, Option<usize>) {
        use crate::plots::PlotKind;

        if let Some(styles) = registered.source.interaction_styles_spec() {
            let mut distinct = Vec::new();
            for style in styles {
                let pair = (style.get_point_shape(), style.get_line_pattern());
                if !distinct.contains(&pair) {
                    distinct.push(pair);
                }
            }
            if distinct.len() > 1 {
                return (true, Some(distinct.len()));
            }
        }
        match registered.source.kind() {
            PlotKind::Scatter | PlotKind::Strip => {
                let use_aux = cat_colors.uses_auxiliary_cue()
                    && scatter_auxiliary_shape_allowed(registered.source, &registered.appearance);
                (
                    use_aux,
                    use_aux.then_some(crate::theme::CategoryColors::AUXILIARY_POINT_SHAPE_COUNT),
                )
            }
            PlotKind::Line => {
                let use_aux = cat_colors.uses_auxiliary_cue()
                    && line_auxiliary_pattern_allowed(registered.source, &registered.appearance);
                (
                    use_aux,
                    use_aux.then_some(crate::theme::CategoryColors::AUXILIARY_LINE_PATTERN_COUNT),
                )
            }
            PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar => {
                let use_aux = cat_colors.uses_auxiliary_cue()
                    && bar_auxiliary_hatch_allowed(registered.source, &registered.appearance);
                (
                    use_aux,
                    use_aux.then_some(crate::theme::CategoryColors::AUXILIARY_AREA_HATCH_COUNT),
                )
            }
            _ => (cat_colors.uses_auxiliary_cue(), None),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "captures static scope summaries across primary, scientific overlay and authored layers in one pass"
    )]
    pub(crate) fn capture_color_scales(
        &self,
        panel: &crate::layout::PanelPath,
        legends: Option<&crate::decorations::legend::CapturedLegends>,
        summary: &mut Vec<crate::output::audit::FrozenColorScale>,
    ) -> Result<(), Error> {
        use crate::{
            builder::AddedLayerContent,
            decorations::legend::discrete::GuideSectionBody,
            elements::{LayerKey, LayerSlot},
            guides::LegendPolicy,
            output::audit::{FrozenColorKind, FrozenColorScale, FrozenColorSummary, ScaleEvidence},
            scales::{ColorChannel, ScaleChannel},
        };

        let mut push = |layer, channel, evidence, scope_summary| {
            crate::layout::fit::reserve_growth(summary, 1, "frozen color scale summaries")?;
            summary.push(FrozenColorScale {
                panel: panel.clone(),
                layer: self.source.layer_mount(layer).layer_slot(),
                channel,
                evidence,
                summary: scope_summary,
            });
            Ok::<_, Error>(())
        };
        let numeric_channel = |source: &PlotDescription| {
            EffectiveScaleOverrides::native_numeric_color_channel(source).or_else(|| {
                matches!(
                    source.point_color_spec(),
                    Some(ColorChannel::Numeric { .. } | ColorChannel::Components { .. })
                )
                .then_some(ScaleChannel::PointColor)
            })
        };
        let panel_legend = legends
            .map(|legends| legends.panel(panel))
            .transpose()?
            .flatten();
        let shared_legend = legends.and_then(crate::decorations::legend::CapturedLegends::shared);
        let has_continuous_legend = |ch: ScaleChannel| -> bool {
            let check_leg = |leg: &crate::decorations::legend::FrozenLegend| {
                leg.descriptor.sections.iter().any(|section| {
                    matches!(
                        &section.body,
                        GuideSectionBody::ContinuousColor(g)
                            if g.channel.is_none() || g.channel == Some(ch)
                    )
                })
            };
            panel_legend.is_some_and(check_leg) || shared_legend.is_some_and(check_leg)
        };
        let has_discrete_legend = || panel_legend.is_some() || shared_legend.is_some();

        let capture_numeric_scope =
            |registered: &Self,
             host: &Self,
             layer: LayerSlot,
             channel: ScaleChannel,
             guide_allowed: bool|
             -> Result<(ScaleEvidence, Option<FrozenColorSummary>), Error> {
                let surfaces = host.surface_stack(false);
                if let Some(ColorChannel::Components { scale, .. }) =
                    registered.source.point_color_spec()
                {
                    let (mark_alpha, guide_alpha, has_independent_alpha) =
                        Self::numeric_alpha_state(registered, channel, None);
                    let kind = scale.audit_summary_kind(registered.appearance.color_scales())?;
                    return Ok((
                        ScaleEvidence::Unsupported,
                        Some(FrozenColorSummary {
                            surfaces,
                            has_guide: guide_allowed,
                            mark_alpha,
                            guide_alpha,
                            has_independent_alpha,
                            kind,
                        }),
                    ));
                }
                let Some(selected) = registered.scope.scales.continuous_scale(layer, channel)
                else {
                    return Ok((ScaleEvidence::Missing, None));
                };
                let paint = Self::captured_bin_paint(panel_legend, selected, channel);
                let evidence = crate::theme::ContinuousColors::source_evidence(selected, paint)?;
                let kind = crate::theme::ContinuousColors::audit_summary_kind(selected, paint)?;
                let has_guide = if !guide_allowed {
                    false
                } else if registered.source.kind().has_colorbar_track() {
                    if legends.is_some() {
                        has_continuous_legend(channel)
                    } else {
                        true
                    }
                } else {
                    true
                };
                let (mark_alpha, guide_alpha, has_independent_alpha) =
                    Self::numeric_alpha_state(registered, channel, Some(selected));
                let scope_summary = kind.map(|kind| FrozenColorSummary {
                    surfaces,
                    has_guide,
                    mark_alpha,
                    guide_alpha,
                    has_independent_alpha,
                    kind,
                });
                Ok((evidence, scope_summary))
            };

        let capture_categorical_scope = |registered: &Self,
                                         host: &Self,
                                         guide_allowed: bool|
         -> Result<
            Option<(ScaleChannel, FrozenColorSummary)>,
            Error,
        > {
            if let Some(ColorChannel::Categorical(_)) = registered.source.primary_color_spec() {
                let Some(channel) = registered.scope.scales.categorical_channel(
                    LayerSlot::Primary,
                    registered.source.primary_color_channel(),
                    None,
                ) else {
                    return Ok(None);
                };
                let mut colors = Vec::new();
                crate::layout::fit::reserve_growth(
                    &mut colors,
                    channel.entries().len(),
                    "frozen categorical point colors",
                )?;
                for entry in channel.entries() {
                    crate::operation::check()?;
                    let (r, g, b) = channel.colors_arc().color_at(entry.slot)?;
                    colors.push(crate::style::OpaqueColor::rgb(r, g, b));
                }
                let (mark_alpha, _, has_independent_alpha) = Self::categorical_alphas(registered);
                let use_aux = channel.colors_arc().uses_auxiliary_cue()
                    && scatter_auxiliary_shape_allowed(registered.source, &registered.appearance);
                return Ok(Some((
                    registered.source.primary_color_channel(),
                    FrozenColorSummary {
                        surfaces: host.surface_stack(false),
                        has_guide: guide_allowed && !colors.is_empty(),
                        mark_alpha,
                        guide_alpha: Some(channel.key_alpha),
                        has_independent_alpha,
                        kind: FrozenColorKind::Categorical {
                            colors,
                            has_auxiliary_cue: use_aux,
                            auxiliary_cue_count: use_aux.then_some(
                                crate::theme::CategoryColors::AUXILIARY_POINT_SHAPE_COUNT,
                            ),
                        },
                    },
                )));
            }
            if registered.source.primary_color_spec().is_some()
                || registered.source.colors_by_sign()
            {
                return Ok(None);
            }
            let Some(cat_colors) = registered
                .categorical
                .as_ref()
                .and_then(CategoricalBinding::resolved_colors)
            else {
                return Ok(None);
            };
            if cat_colors.is_position_accent() {
                return Ok(None);
            }
            let mut colors = Vec::new();
            for color in cat_colors.resolved_colors() {
                crate::operation::check()?;
                crate::layout::fit::reserve_growth(&mut colors, 1, "frozen categorical colors")?;
                colors.push(color);
            }
            if colors.is_empty() {
                return Ok(None);
            }
            let (mark_alpha, guide_alpha, has_independent_alpha) =
                Self::categorical_alphas(registered);
            let (has_auxiliary_cue, auxiliary_cue_count) =
                Self::categorical_auxiliary_cues(registered, cat_colors);
            let has_guide = guide_allowed
                && if legends.is_some() {
                    has_discrete_legend()
                } else {
                    true
                };
            Ok(Some((
                Self::categorical_hue_channel(registered.source.kind()),
                FrozenColorSummary {
                    surfaces: host.surface_stack(host.discrete_legend_inside()),
                    has_guide,
                    mark_alpha,
                    guide_alpha,
                    has_independent_alpha,
                    kind: FrozenColorKind::Categorical {
                        colors,
                        has_auxiliary_cue,
                        auxiliary_cue_count,
                    },
                },
            )))
        };

        let host_guides_allowed = legend_policy(self.source, Some(self)) != LegendPolicy::Hidden;
        if self.source.primary_visible_spec() {
            if let Some(channel) = numeric_channel(self.source) {
                let (evidence, scope_summary) = capture_numeric_scope(
                    self,
                    self,
                    LayerSlot::Primary,
                    channel,
                    host_guides_allowed,
                )?;
                push(LayerSlot::Primary, channel, Some(evidence), scope_summary)?;
            } else if let Some((channel, scope_summary)) =
                capture_categorical_scope(self, self, host_guides_allowed)?
            {
                push(LayerSlot::Primary, channel, None, Some(scope_summary))?;
            }
        }
        for overlay in self
            .scientific_overlays
            .iter()
            .filter_map(super::scientific_overlay::ScientificOverlaySlot::prepared)
        {
            crate::operation::check()?;
            let registered = &overlay.registration;
            if overlay.target_panels.contains(panel)
                && overlay.has_visible_target(self)
                && registered.source.primary_visible_spec()
            {
                let overlay_key_hidden = self
                    .source
                    .added_layers_spec()
                    .iter()
                    .find(|entry| entry.slot == overlay.slot)
                    .is_some_and(|entry| matches!(entry.content.layer_key(), LayerKey::Hidden));
                let overlay_guides_allowed = host_guides_allowed
                    && registered.source.legend_policy_spec() != LegendPolicy::Hidden
                    && !overlay_key_hidden;
                if let Some(channel) = numeric_channel(registered.source) {
                    let (evidence, scope_summary) = capture_numeric_scope(
                        registered,
                        self,
                        LayerSlot::Primary,
                        channel,
                        overlay_guides_allowed,
                    )?;
                    push(
                        LayerSlot::Added(overlay.slot),
                        channel,
                        Some(evidence),
                        scope_summary,
                    )?;
                } else if let Some((channel, scope_summary)) =
                    capture_categorical_scope(registered, self, overlay_guides_allowed)?
                {
                    push(
                        LayerSlot::Added(overlay.slot),
                        channel,
                        None,
                        Some(scope_summary),
                    )?;
                }
            }
        }
        let local_panel = self.scope.local_panel_path();
        let facet = self.scope.numeric_owner.original_facet.as_ref();
        for entry in self.source.added_layers_spec() {
            crate::operation::check()?;
            if let AddedLayerContent::Authored(layer) = &entry.content {
                if layer.visible && layer.matches_destination(self.source, facet, &local_panel) {
                    let slot = LayerSlot::Added(entry.slot);
                    let layer_guides_allowed = host_guides_allowed
                        && !matches!(entry.content.layer_key(), LayerKey::Hidden);
                    let surfaces = self.surface_stack(false);
                    let element_opacity = match layer.elements.as_slice() {
                        [elem] => elem.get_opacity(),
                        _ => None,
                    };
                    match &layer.point_color {
                        Some(ColorChannel::Numeric { .. }) => {
                            let selected = self
                                .scope
                                .scales
                                .continuous_scale(slot, ScaleChannel::PointColor);
                            let (evidence, scope_summary) = if let Some(selected) = selected {
                                let paint = Self::captured_bin_paint(
                                    panel_legend,
                                    selected,
                                    ScaleChannel::PointColor,
                                );
                                let ev = crate::theme::ContinuousColors::source_evidence(
                                    selected, paint,
                                )?;
                                let kind = crate::theme::ContinuousColors::audit_summary_kind(
                                    selected, paint,
                                )?;
                                let scope = kind.map(|kind| FrozenColorSummary {
                                    surfaces,
                                    has_guide: layer_guides_allowed,
                                    mark_alpha: element_opacity.filter(|&op| op < 1.0),
                                    guide_alpha: None,
                                    has_independent_alpha: false,
                                    kind,
                                });
                                (ev, scope)
                            } else {
                                (ScaleEvidence::Missing, None)
                            };
                            push(
                                slot,
                                ScaleChannel::PointColor,
                                Some(evidence),
                                scope_summary,
                            )?;
                        }
                        Some(ColorChannel::Components { scale, .. }) => {
                            let kind = scale.audit_summary_kind(self.appearance.color_scales())?;
                            push(
                                slot,
                                ScaleChannel::PointColor,
                                Some(ScaleEvidence::Unsupported),
                                Some(FrozenColorSummary {
                                    surfaces,
                                    has_guide: layer_guides_allowed,
                                    mark_alpha: element_opacity.filter(|&op| op < 1.0),
                                    guide_alpha: None,
                                    has_independent_alpha: false,
                                    kind,
                                }),
                            )?;
                        }
                        Some(ColorChannel::Categorical(_)) | None
                            if layer.point_color.is_some() || layer.hue.is_some() =>
                        {
                            if let Some(channel) = self.scope.scales.categorical_channel(
                                slot,
                                ScaleChannel::PointColor,
                                None,
                            ) {
                                let mut colors = Vec::new();
                                crate::layout::fit::reserve_growth(
                                    &mut colors,
                                    channel.entries().len(),
                                    "frozen authored categorical colors",
                                )?;
                                for item in channel.entries() {
                                    crate::operation::check()?;
                                    let (r, g, b) = channel.colors_arc().color_at(item.slot)?;
                                    colors.push(crate::style::OpaqueColor::rgb(r, g, b));
                                }
                                if !colors.is_empty() {
                                    let use_aux = channel.colors_arc().uses_auxiliary_cue();
                                    push(
                                        slot,
                                        ScaleChannel::PointColor,
                                        None,
                                        Some(FrozenColorSummary {
                                            surfaces,
                                            has_guide: layer_guides_allowed
                                                && layer.point_color.is_some(),
                                            mark_alpha: Some(element_opacity.unwrap_or(1.0)),
                                            guide_alpha: Some(1.0),
                                            has_independent_alpha: false,
                                            kind: FrozenColorKind::Categorical {
                                                colors,
                                                has_auxiliary_cue: use_aux,
                                                auxiliary_cue_count: None,
                                            },
                                        }),
                                    )?;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    fn captured_bin_paint<'a>(
        legend: Option<&'a crate::decorations::legend::FrozenLegend>,
        selection: &crate::theme::ContinuousColorScale,
        channel: crate::scales::ScaleChannel,
    ) -> Option<&'a crate::theme::ColorbarPaint> {
        use crate::decorations::legend::discrete::GuideSectionBody;
        // Detachment substitutes linear normalization for a callback. Only
        // reuse exact, data-only bin paint for the very same selection.
        if !matches!(
            selection.get_normalization(),
            crate::theme::Normalization::Binned { .. }
        ) {
            return None;
        }
        legend?.descriptor.sections.iter().find_map(|section| {
            let GuideSectionBody::ContinuousColor(guide) = &section.body else {
                return None;
            };
            (guide.channel == Some(channel) && guide.selection == *selection)
                .then_some(&guide.paint)
        })
    }
}

#[derive(Debug)]
pub(crate) struct GuideContribution {
    pub(crate) descriptor:
        Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
    pub(crate) alpha: std::sync::Arc<crate::decorations::legend::alpha::PreparedAlphaInputs>,
}

#[derive(Debug, Default)]
pub(crate) struct ParentOrders {
    pub(crate) groups: Option<std::sync::Arc<Vec<String>>>,
    pub(crate) hues: Option<std::sync::Arc<crate::data::category::CategoryDomain>>,
    pub(crate) collectives: Option<std::sync::Arc<Vec<crate::data::CollectivePair>>>,
}

pub(crate) fn render_name<'v>(registered: Option<&'v PlotRegistration<'_>>) -> Option<&'v str> {
    registered?.scope.render_name.as_deref()
}

pub(crate) fn guide_descriptor(
    registered: Option<&PlotRegistration<'_>>,
) -> Result<Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>, Error> {
    Ok(registered
        .ok_or_else(|| Error::Render("discrete guide semantics were not prepared".into()))?
        .guide
        .descriptor
        .clone())
}

pub(crate) fn axis_tick_labels_visible(
    registered: Option<&PlotRegistration<'_>>,
    side: usize,
) -> bool {
    registered.is_none_or(|registered| registered.policy.axis_text.tick_labels[side])
}

pub(crate) fn continuous_guide_suppressed(registered: Option<&PlotRegistration<'_>>) -> bool {
    registered.is_some_and(|registered| {
        registered.policy.continuous_materialization != ContinuousMaterialization::Local
    })
}

pub(crate) fn discrete_guide_use(
    source: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
) -> crate::decorations::legend::discrete::scoped::GuideUse {
    use crate::decorations::legend::discrete::scoped::GuideUse;
    if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        GuideUse::Hidden
    } else {
        registered.map_or(GuideUse::Local, |registered| {
            registered.policy.discrete_guide_use
        })
    }
}

pub(crate) fn continuous_guide_use(
    source: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
) -> crate::decorations::legend::discrete::scoped::GuideUse {
    use crate::decorations::legend::discrete::scoped::GuideUse;
    if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        GuideUse::Hidden
    } else {
        registered.map_or(GuideUse::Local, |registered| {
            registered.policy.continuous_guide_use
        })
    }
}

/// Preserve the old effective legend operand at its original snapshot readers.
pub(crate) fn legend_policy(
    source: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
) -> crate::guides::LegendPolicy {
    if discrete_guide_use(source, registered)
        == crate::decorations::legend::discrete::scoped::GuideUse::Hidden
    {
        crate::guides::LegendPolicy::Hidden
    } else {
        source.legend_policy_spec()
    }
}

pub(crate) fn collective_pairs<'v>(
    registered: Option<&'v PlotRegistration<'_>>,
) -> Option<&'v [crate::data::CollectivePair]> {
    registered?
        .parent_orders
        .collectives
        .as_deref()
        .map(Vec::as_slice)
}

pub(crate) fn line_condition_levels<'v>(
    registered: Option<&'v PlotRegistration<'_>>,
) -> Option<&'v [String]> {
    let registered = registered?;
    (registered.source.kind() == crate::plots::PlotKind::Trajectory
        && registered.source.has_facets())
    .then(|| {
        registered
            .axes
            .categories(0)
            .map(|categories| categories.raw.as_slice())
    })
    .flatten()
}

/// The original optional global operand, not a family's mandatory local order.
pub(crate) fn composed_group_levels<'v>(
    registered: Option<&'v PlotRegistration<'_>>,
) -> Option<crate::data::category::CategoryOrderRef<'v>> {
    let registered = registered?;
    composed_groups(
        registered.source,
        &registered.parent_orders,
        registered.categorical.as_ref(),
    )
}

fn composed_groups<'v>(
    source: &PlotDescription,
    orders: &'v ParentOrders,
    binding: Option<&'v CategoricalBinding>,
) -> Option<crate::data::category::CategoryOrderRef<'v>> {
    use crate::data::category::CategoryOrderRef;
    if matches!(
        source.kind(),
        crate::plots::PlotKind::Bar
            | crate::plots::PlotKind::HorizontalBar
            | crate::plots::PlotKind::StackedBar
            | crate::plots::PlotKind::StackedHorizontalBar
            | crate::plots::PlotKind::Boxplot
            | crate::plots::PlotKind::Boxenplot
            | crate::plots::PlotKind::Violin
            | crate::plots::PlotKind::Ridgeline
            | crate::plots::PlotKind::Raincloud
    ) && (!source.has_facets() || source.group_col().is_none())
    {
        return None;
    }
    if source.kind() == crate::plots::PlotKind::Interaction && source.hue_dimension_key().is_none()
    {
        if let Some(parent) = binding.and_then(|binding| binding.parent.as_deref()) {
            return Some(CategoryOrderRef::Keys(parent));
        }
    }
    orders
        .groups
        .as_deref()
        .map(|values| CategoryOrderRef::Raw(values.as_slice()))
}

pub(crate) fn group_order_levels<'v>(
    registered: Option<&'v PlotRegistration<'_>>,
) -> Option<&'v [String]> {
    registered?
        .parent_orders
        .groups
        .as_deref()
        .map(Vec::as_slice)
}

pub(crate) fn parent_hues<'v>(
    registered: Option<&'v PlotRegistration<'_>>,
) -> Option<&'v crate::data::category::CategoryDomain> {
    registered?.parent_orders.hues.as_deref()
}

impl std::fmt::Debug for PlotRegistration<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlotRegistration")
            .field("kind", &self.source.kind())
            .field("id", &self.scope.id)
            .finish_non_exhaustive()
    }
}

impl<'src> PlotRegistration<'src> {
    pub(crate) const fn kind(&self) -> crate::plots::PlotKind {
        self.source.kind()
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the family reader preserves its fallible measurement boundary without adding a validation stage"
    )]
    pub(crate) const fn family(&self) -> Result<FamilyRef<'_>, Error> {
        Ok(self.family.as_ref())
    }

    pub(crate) fn significance_annotations(
        &self,
    ) -> impl Iterator<Item = &crate::significance::SignificanceAnnotation> + Clone {
        self.policy
            .significance_indices
            .iter()
            .map(|&index| &self.source.significance_annotations()[index])
    }

    /// Measured group positions participate in the same automatic ink
    /// clearance as other continuous axes, including exact time windows.
    pub(crate) fn position_can_expand(&self, side: usize) -> bool {
        self.axes.sources()[side].positions.is_some()
            && self.fixed_raw_windows.is_none()
            && self.axes.axis(self.source, side).can_expand()
    }

    pub(crate) fn raw_windows(&self) -> [Option<&crate::layout::RawWindow>; 2] {
        if let Some([x_window, y_window]) = &self.fixed_raw_windows {
            return [Some(x_window), Some(y_window)];
        }
        if let Some(axes) = self.axes.coordinate() {
            return [0, 1].map(|side| axes.axis(self.source, side).raw_window());
        }
        [self.source.x_axis_spec(), self.source.y_axis_spec()].map(|axis| axis.window.as_ref())
    }

    pub(crate) fn local_guide_slot(
        &self,
    ) -> Result<Option<crate::decorations::legend::discrete::GuideSlot>, Error> {
        self.guide
            .descriptor
            .as_ref()
            .map(|descriptor| {
                crate::decorations::legend::discrete::GuideSlot::new(
                    std::sync::Arc::clone(descriptor),
                    &self.scope.address,
                    // Match the native track used by the source font census.
                    match self.kind() {
                        kind if kind.has_colorbar_track() => {
                            crate::guides::LegendPosition::OutsideRight
                        }
                        _ => self.source.legend_position_spec(),
                    },
                )
            })
            .transpose()
    }

    pub(crate) fn data<'op>(
        &'op self,
        operation: &'op crate::font::canonical::OperationContext,
    ) -> Result<crate::data::PlotData<'src, 'op>, Error> {
        crate::data::PlotData::checked(self.source, &self.scope, &self.row_source, operation)
    }

    pub(crate) fn axis_numeric_binding<'v>(
        &'v self,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::numeric::source::NumericBinding<'v>, Error> {
        self.scope
            .axis_numeric_binding(self.source, &self.row_source, operation)
    }

    pub(crate) fn numeric_binding<'v>(
        &'v self,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::numeric::source::NumericBinding<'v>, Error> {
        self.scope
            .numeric_binding(self.source, &self.row_source, operation)
    }
}

pub(crate) struct PlotRegistrationBuild<'src> {
    /// Moved to the prepared axes after the family consumes its resolved inputs.
    pub(crate) canvas_axes: [Option<CanvasAxisMember>; 2],
    pub(crate) source: &'src PlotDescription,
    pub(crate) scope: Scope,
    pub(crate) row_source: crate::data::source::RowSourceContext<'src>,
    pub(crate) policy: PlotScopePolicy,
    pub(crate) appearance: crate::theme::ResolvedTheme,
    pub(crate) parent_orders: ParentOrders,
    pub(crate) categorical: Option<CategoricalBinding>,
    pub(crate) family: Option<PreparedFamily>,
    pub(crate) axes: Option<PreparedAxesOwner>,
    pub(crate) guide: Option<GuideContribution>,
    pub(crate) scientific_overlays:
        Vec<crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'src>>,
    pub(crate) shared_secondary_ranges: crate::orchestrator::root::CanvasSecondaryRangeList,
    pub(crate) secondary_auto_ranges:
        std::collections::HashMap<crate::coordinates::AxisRef, (f64, f64)>,
    pub(crate) secondary_temporal: std::collections::HashMap<
        crate::coordinates::AxisRef,
        crate::coordinates::time::PreparedTemporalAxis,
    >,
}

impl<'src> PlotRegistrationBuild<'src> {
    /// Both standalone plots and mounted panels install the selected mappings
    /// before any family consumes the source or resolves its palette.
    pub(crate) fn install_scales(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
        scales: &crate::scales::resolve::ReconciledScales,
        occurrence: usize,
    ) -> Result<(), Error> {
        self.scope.scales = EffectiveScaleOverrides::from_reconciled(
            scales,
            occurrence,
            &self.scope.local_panel_path(),
            self.source,
        );
        if let Some(frame) = &operation.frame {
            frame.install(self);
        }
        self.scope.scales.install_local_continuous(
            self.source,
            &self.appearance,
            Some(&self.appearance),
        )?;
        if let Some(binding) = self.categorical.as_mut() {
            binding.install_shared(
                self.scope.scales.primary_categorical_scale_arc().cloned(),
                self.scope.scales.primary_categorical_order().cloned(),
                self.scope.scales.primary_categorical_auxiliary_cue(),
            );
        }
        Ok(())
    }

    pub(crate) fn has_canvas_axis(&self) -> bool {
        self.axes
            .as_ref()
            .and_then(PreparedAxesOwner::coordinate)
            .is_some_and(|axes| axes.sources().iter().any(|axis| axis.canvas.is_some()))
    }

    pub(crate) fn set_parent_colors(
        &mut self,
        domain: std::sync::Arc<crate::data::category::CategoryDomain>,
    ) {
        if !(self.source.kind() == crate::plots::PlotKind::Interaction
            && self.source.hue_dimension_key().is_none())
        {
            self.parent_orders.hues = Some(std::sync::Arc::clone(&domain));
        }
        self.categorical
            .as_mut()
            .expect("prepared color binding")
            .parent = Some(domain);
    }

    pub(crate) fn data<'v>(
        &'v self,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::data::PlotData<'src, 'v>, Error> {
        let mut data =
            crate::data::PlotData::checked(self.source, &self.scope, &self.row_source, operation)?;
        data.canvas_axes = Some(&self.canvas_axes);
        Ok(data)
    }

    pub(crate) fn significance_annotations(
        &self,
    ) -> impl Iterator<Item = &crate::significance::SignificanceAnnotation> + Clone {
        self.policy
            .significance_indices
            .iter()
            .map(|&index| &self.source.significance_annotations()[index])
    }
}

pub(crate) struct PlotRegistryBuilder<'src> {
    identity: RootIdentity,
    pub(crate) panels: Vec<PlotRegistrationBuild<'src>>,
}

impl<'src> PlotRegistryBuilder<'src> {
    pub(crate) fn new(identity: RootIdentity) -> Self {
        Self {
            identity,
            panels: Vec::new(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each occurrence moves its original scope, policy and resolved appearance into one build"
    )]
    pub(crate) fn reserve(
        &mut self,
        source: &'src PlotDescription,
        address: crate::layout::ComponentAddress,
        numeric_owner: crate::numeric::context::OwnerInfo,
        axis_numeric_owner: crate::numeric::context::OwnerInfo,
        rows: RowSelection,
        render_name: Option<String>,
        policy: PlotScopePolicy,
        appearance: crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<PlotOccurrenceId, Error> {
        let scope = Scope {
            id: PlotOccurrenceId {
                root: self.identity.clone(),
                slot: self.panels.len(),
                layer_slot: None,
            },
            address,
            panel_prefix: crate::layout::PanelPath::root(),
            canvas_slot: None,
            inset_partition: None,
            occurrence: crate::elements::OccurrenceIdentity::root_plot(source),
            numeric_owner,
            axis_numeric_owner,
            rows,
            facet_shrink: source.facet_shrink,
            render_name,
            temporal_axes: [None, None],
            scales: EffectiveScaleOverrides::default(),
        };
        let row_source = crate::data::source::RowSourceContext::new(source, &scope, operation);
        row_source.check(source, &scope, operation)?;
        let id = scope.id.clone();
        crate::data::source::reserve_source(&mut self.panels, 1)?;
        self.panels.push(PlotRegistrationBuild {
            canvas_axes: Default::default(),
            source,
            scope,
            row_source,
            policy,
            appearance,
            parent_orders: ParentOrders::default(),
            categorical: CategoricalBinding::for_source(source),
            family: None,
            axes: None,
            guide: None,
            scientific_overlays: Vec::new(),
            shared_secondary_ranges: std::collections::HashMap::new(),
            secondary_auto_ranges: std::collections::HashMap::new(),
            secondary_temporal: std::collections::HashMap::new(),
        });
        Ok(id)
    }

    #[cfg(test)]
    pub(crate) fn data<'v>(
        &'v self,
        id: &PlotOccurrenceId,
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<crate::data::PlotData<'src, 'v>, Error> {
        let panel = self
            .panels
            .get(id.slot)
            .filter(|panel| panel.scope.id == *id)
            .ok_or_else(|| {
                Error::Render("row source belongs to a different source or operation".into())
            })?;
        panel.data(operation)
    }

    pub(crate) fn finish(self) -> Result<Vec<PlotRegistration<'src>>, Error> {
        crate::data::source::collect_source(self.panels.into_iter().map(|panel| {
            let family = panel
                .family
                .ok_or_else(|| Error::Render("prepared family is missing".into()))?;
            Ok(PlotRegistration {
                native_lines: super::elements_draw::NativePartitions::prepare(
                    panel.source,
                    panel.scope.numeric_owner.original_facet.as_ref(),
                )?,
                source: panel.source,
                scope: panel.scope,
                row_source: panel.row_source,
                policy: panel.policy,
                appearance: panel.appearance,
                parent_orders: panel.parent_orders,
                categorical: panel.categorical,
                axes: panel.axes.expect("completed occurrence axes"),
                family,
                guide: panel
                    .guide
                    .expect("completed occurrence guide contribution"),
                scientific_overlays: panel.scientific_overlays,
                shared_secondary_ranges: panel.shared_secondary_ranges,
                secondary_auto_ranges: panel.secondary_auto_ranges,
                secondary_temporal: panel.secondary_temporal,
                fixed_raw_windows: None,
            })
        }))
    }
}

#[derive(Debug)]
pub(crate) enum PreparedFamily {
    Scatter(crate::plots::scatter::PreparedScatter),
    Strip(crate::plots::scatter::PreparedScatter),
    Line {
        kind: crate::plots::PlotKind,
        marks: crate::plots::line::PreparedLine,
    },
    Stem(crate::plots::stem::PreparedStem),
    Errorbar(crate::plots::errorbar::PreparedErrorbar),
    Histogram(crate::plots::histogram::HistogramSemantics),
    SummaryLine(crate::plots::summary_line::PreparedSummaryLine),
    Density(crate::plots::density::PreparedDensity),
    Ecdf(crate::plots::ecdf::PreparedEcdf),
    Rugplot(crate::plots::rugplot::PreparedRugplot),
    Eventplot(crate::plots::eventplot::PreparedEventplot),
    Dotplot(crate::plots::dotplot::PreparedDotplot),
    Timeline(crate::plots::timeline::PreparedTimeline),
    DataEllipse(crate::plots::ellipse::PreparedEllipse),
    CovarianceEllipse(crate::plots::ellipse::PreparedEllipse),
    Ohlc(crate::plots::ohlc::PreparedOhlc),
    Stackplot(crate::plots::stackplot::PreparedStack),
    Fills {
        kind: crate::plots::PlotKind,
        marks: Box<crate::plots::fills::PreparedFill>,
    },
    Stairs(crate::plots::stairs::PreparedStairs),
    Qq(crate::plots::qq::PreparedQq),
    Regression(crate::plots::regression::PreparedRegression),
    Bars {
        kind: crate::plots::PlotKind,
        mode: crate::plots::bar_data::BarMode,
        marks: crate::plots::bar_data::PreparedBars,
    },
    Estimate {
        kind: crate::plots::PlotKind,
        marks: crate::plots::interval_estimate::PreparedEstimate,
    },
    Dumbbell(crate::plots::dumbbell::DumbbellData),
    Distribution {
        kind: crate::plots::PlotKind,
        marks: crate::plots::categorical_distribution::PreparedDistribution,
    },
    Interaction(crate::plots::interaction::PreparedInteraction),
    Heatmap(crate::plots::heatmap::HeatmapData),
    CalendarHeatmap(Box<crate::plots::calendar_heatmap::PreparedCalendarHeatmap>),
    Beeswarm(crate::plots::beeswarm::PreparedBeeswarm),
    Waffle(Box<crate::plots::waffle::PreparedWaffle>),
    Waterfall(crate::plots::waterfall::PreparedWaterfall),
    Euler(Box<crate::plots::euler::PreparedEuler>),
    Upset(Box<crate::plots::upset::PreparedUpset>),
    StageFunnel(crate::plots::stage_funnel::PreparedStageFunnel),
    Indicator(crate::plots::indicator::PreparedIndicator),
    Drawing(crate::plots::drawing::PreparedDrawing),
    Marginal(crate::plots::marginal::PreparedMarginal),
    Matrix(crate::plots::matrix::PreparedMatrixAxes),
}

impl PreparedFamily {
    /// Physical position seeds, before padding or viewport selection. The
    /// producer owns the correspondence: e.g. Q-Q observations are on y and
    /// histogram observations are already inside the x edges. Supplied
    /// estimate axes have their own availability and exponent-space policy.
    pub(crate) fn statistical_extent(&self, side: usize) -> Option<(f64, f64)> {
        use crate::plots::PlotKind;
        match self {
            Self::Histogram(marks) => Some(marks.source_ranges[side]),
            Self::Line {
                kind: PlotKind::LinePath,
                marks,
            } if marks.has_normal_band() => Some(marks.mark_ranges[side]),
            Self::SummaryLine(marks) => Some(marks.mark_ranges()[side]),
            Self::Density(marks) => Some(marks.mark_ranges()[side]),
            Self::Ecdf(marks) => Some(marks.mark_ranges()[side]),
            Self::DataEllipse(marks) | Self::CovarianceEllipse(marks) => marks.ranges[side],
            Self::Dotplot(marks) => marks.ranges[side],
            Self::Stackplot(marks) => Some(marks.ranges[side]),
            Self::Fills { marks, .. } => Some(marks.ranges[side]),
            Self::Stairs(marks) => Some(marks.mark_ranges()[side]),
            Self::Qq(marks) => Some(marks.mark_ranges()[side]),
            Self::Regression(marks) => Some(marks.mark_ranges[side]),
            Self::Bars { kind, marks, .. } => {
                let horizontal = matches!(
                    kind,
                    PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
                );
                (side == usize::from(!horizontal)).then(|| marks.training_range())
            }
            Self::Distribution { marks, .. } if side == 1 => Some(marks.range()),
            Self::Interaction(marks) if side == 1 => Some(marks.range),
            Self::Waterfall(marks) if side == 0 => Some(marks.range),
            Self::StageFunnel(marks) if side == 0 => Some(marks.x_range),
            _ => None,
        }
    }

    pub(crate) const fn as_ref(&self) -> FamilyRef<'_> {
        match self {
            Self::Scatter(marks) => FamilyRef::Scatter(marks),
            Self::Strip(marks) => FamilyRef::Strip(marks),
            Self::Line { kind, marks } => FamilyRef::Line { kind: *kind, marks },
            Self::Stem(marks) => FamilyRef::Stem(marks),
            Self::Errorbar(marks) => FamilyRef::Errorbar(marks),
            Self::Histogram(marks) => FamilyRef::Histogram(marks),
            Self::SummaryLine(marks) => FamilyRef::SummaryLine(marks),
            Self::Density(marks) => FamilyRef::Density(marks),
            Self::Ecdf(marks) => FamilyRef::Ecdf(marks),
            Self::Rugplot(marks) => FamilyRef::Rugplot(marks),
            Self::Eventplot(marks) => FamilyRef::Eventplot(marks),
            Self::Dotplot(marks) => FamilyRef::Dotplot(marks),
            Self::Timeline(marks) => FamilyRef::Timeline(marks),
            Self::DataEllipse(marks) => FamilyRef::DataEllipse(marks),
            Self::CovarianceEllipse(marks) => FamilyRef::CovarianceEllipse(marks),
            Self::Ohlc(marks) => FamilyRef::Ohlc(marks),
            Self::Stackplot(marks) => FamilyRef::Stackplot(marks),
            Self::Fills { kind, marks } => FamilyRef::Fills { kind: *kind, marks },
            Self::Stairs(marks) => FamilyRef::Stairs(marks),
            Self::Qq(marks) => FamilyRef::Qq(marks),
            Self::Regression(marks) => FamilyRef::Regression(marks),
            Self::Bars { kind, marks, .. } => FamilyRef::Bars { kind: *kind, marks },
            Self::Estimate { kind, marks } => FamilyRef::Estimate { kind: *kind, marks },
            Self::Dumbbell(marks) => FamilyRef::Dumbbell(marks),
            Self::Distribution { kind, marks } => FamilyRef::Distribution { kind: *kind, marks },
            Self::Interaction(marks) => FamilyRef::Interaction(marks),
            Self::Heatmap(marks) => FamilyRef::Heatmap(marks),
            Self::CalendarHeatmap(marks) => FamilyRef::CalendarHeatmap(marks),
            Self::Beeswarm(marks) => FamilyRef::Beeswarm(marks),
            Self::Waffle(marks) => FamilyRef::Waffle(marks),
            Self::Waterfall(marks) => FamilyRef::Waterfall(marks),
            Self::Euler(marks) => FamilyRef::Euler(marks),
            Self::Upset(marks) => FamilyRef::Upset(marks),
            Self::StageFunnel(marks) => FamilyRef::StageFunnel(marks),
            Self::Indicator(marks) => FamilyRef::Indicator(marks),
            Self::Drawing(marks) => FamilyRef::Drawing(marks),
            Self::Marginal(marks) => FamilyRef::Marginal(marks),
            Self::Matrix(marks) => FamilyRef::Matrix(marks),
        }
    }

    pub(crate) const fn kind(&self) -> crate::plots::PlotKind {
        self.as_ref().kind()
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum FamilyRef<'v> {
    Scatter(&'v crate::plots::scatter::PreparedScatter),
    Strip(&'v crate::plots::scatter::PreparedScatter),
    Line {
        kind: crate::plots::PlotKind,
        marks: &'v crate::plots::line::PreparedLine,
    },
    Stem(&'v crate::plots::stem::PreparedStem),
    Errorbar(&'v crate::plots::errorbar::PreparedErrorbar),
    Histogram(&'v crate::plots::histogram::HistogramSemantics),
    SummaryLine(&'v crate::plots::summary_line::PreparedSummaryLine),
    Density(&'v crate::plots::density::PreparedDensity),
    Ecdf(&'v crate::plots::ecdf::PreparedEcdf),
    Rugplot(&'v crate::plots::rugplot::PreparedRugplot),
    Eventplot(&'v crate::plots::eventplot::PreparedEventplot),
    Dotplot(&'v crate::plots::dotplot::PreparedDotplot),
    Timeline(&'v crate::plots::timeline::PreparedTimeline),
    DataEllipse(&'v crate::plots::ellipse::PreparedEllipse),
    CovarianceEllipse(&'v crate::plots::ellipse::PreparedEllipse),
    Ohlc(&'v crate::plots::ohlc::PreparedOhlc),
    Stackplot(&'v crate::plots::stackplot::PreparedStack),
    Fills {
        kind: crate::plots::PlotKind,
        marks: &'v crate::plots::fills::PreparedFill,
    },
    Stairs(&'v crate::plots::stairs::PreparedStairs),
    Qq(&'v crate::plots::qq::PreparedQq),
    Regression(&'v crate::plots::regression::PreparedRegression),
    Bars {
        kind: crate::plots::PlotKind,
        marks: &'v crate::plots::bar_data::PreparedBars,
    },
    Estimate {
        kind: crate::plots::PlotKind,
        marks: &'v crate::plots::interval_estimate::PreparedEstimate,
    },
    Dumbbell(&'v crate::plots::dumbbell::DumbbellData),
    Distribution {
        kind: crate::plots::PlotKind,
        marks: &'v crate::plots::categorical_distribution::PreparedDistribution,
    },
    Interaction(&'v crate::plots::interaction::PreparedInteraction),
    Heatmap(&'v crate::plots::heatmap::HeatmapData),
    CalendarHeatmap(&'v crate::plots::calendar_heatmap::PreparedCalendarHeatmap),
    Beeswarm(&'v crate::plots::beeswarm::PreparedBeeswarm),
    Waffle(&'v crate::plots::waffle::PreparedWaffle),
    Waterfall(&'v crate::plots::waterfall::PreparedWaterfall),
    Euler(&'v crate::plots::euler::PreparedEuler),
    Upset(&'v crate::plots::upset::PreparedUpset),
    StageFunnel(&'v crate::plots::stage_funnel::PreparedStageFunnel),
    Indicator(&'v crate::plots::indicator::PreparedIndicator),
    Drawing(&'v crate::plots::drawing::PreparedDrawing),
    Marginal(&'v crate::plots::marginal::PreparedMarginal),
    Matrix(&'v crate::plots::matrix::PreparedMatrixAxes),
}

impl<'v> FamilyRef<'v> {
    pub(crate) const fn is_axisless(self) -> bool {
        matches!(self, Self::Indicator(_) | Self::Waffle(_))
    }

    pub(crate) fn positioned_groups(self) -> Option<&'v [String]> {
        match self {
            Self::Bars { marks, .. } => Some(&marks.series),
            Self::Distribution { marks, .. } => marks.positioned_groups(),
            Self::Waterfall(marks) => marks.positioned_groups(),
            Self::StageFunnel(marks) => (!marks.series.is_empty()).then_some(&marks.series),
            _ => None,
        }
    }
    pub(crate) const fn kind(self) -> crate::plots::PlotKind {
        match self {
            Self::Scatter(_) => crate::plots::PlotKind::Scatter,
            Self::Strip(_) => crate::plots::PlotKind::Strip,
            Self::Histogram(_) => crate::plots::PlotKind::Histogram,
            Self::SummaryLine(_) => crate::plots::PlotKind::SummaryLine,
            Self::Density(_) => crate::plots::PlotKind::Density,
            Self::Ecdf(_) => crate::plots::PlotKind::Ecdf,
            Self::Rugplot(_) => crate::plots::PlotKind::Rugplot,
            Self::Eventplot(_) => crate::plots::PlotKind::Eventplot,
            Self::Dotplot(_) => crate::plots::PlotKind::Dotplot,
            Self::Timeline(_) => crate::plots::PlotKind::Timeline,
            Self::DataEllipse(_) => crate::plots::PlotKind::DataEllipse,
            Self::CovarianceEllipse(_) => crate::plots::PlotKind::CovarianceEllipse,
            Self::Ohlc(_) => crate::plots::PlotKind::Ohlc,
            Self::Stackplot(_) => crate::plots::PlotKind::Stackplot,
            Self::Stairs(_) => crate::plots::PlotKind::Stairs,
            Self::Qq(_) => crate::plots::PlotKind::Qq,
            Self::Regression(_) => crate::plots::PlotKind::Regression,
            Self::Line { kind, .. }
            | Self::Fills { kind, .. }
            | Self::Bars { kind, .. }
            | Self::Estimate { kind, .. }
            | Self::Distribution { kind, .. } => kind,
            Self::Dumbbell(_) => crate::plots::PlotKind::Dumbbell,
            Self::Stem(_) => crate::plots::PlotKind::Stem,
            Self::Errorbar(_) => crate::plots::PlotKind::Errorbar,
            Self::Interaction(_) => crate::plots::PlotKind::Interaction,
            Self::Heatmap(marks) => marks.kind,
            Self::CalendarHeatmap(_) => crate::plots::PlotKind::CalendarHeatmap,
            Self::Beeswarm(_) => crate::plots::PlotKind::Beeswarm,
            Self::Waffle(_) => crate::plots::PlotKind::Waffle,
            Self::Waterfall(_) => crate::plots::PlotKind::Waterfall,
            Self::Euler(_) => crate::plots::PlotKind::Euler,
            Self::Upset(_) => crate::plots::PlotKind::Upset,
            Self::StageFunnel(_) => crate::plots::PlotKind::StageFunnel,
            Self::Indicator(_) => crate::plots::PlotKind::Indicator,
            Self::Drawing(_) => crate::plots::PlotKind::Drawing,
            Self::Marginal(_) => crate::plots::PlotKind::Marginal,
            Self::Matrix(_) => crate::plots::PlotKind::Matrix,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum FacetRole {
    Row,
    Column,
    Wrap,
}

#[derive(Clone, Copy)]
pub(crate) struct FacetSelector<'src, 'op> {
    schema: &'src crate::layout::FacetSpec,
    levels: &'op crate::layout::FacetCell,
}

impl<'src, 'op> FacetSelector<'src, 'op> {
    pub(crate) fn checked(
        schema: &'src crate::layout::FacetSpec,
        levels: &'op crate::layout::FacetCell,
    ) -> Result<Self, Error> {
        let dimensions = schema.values().count();
        if dimensions != levels.dimensions() {
            return Err(Error::Render(
                "significance FacetCell shape does not match the configured facet layout".into(),
            ));
        }
        Ok(Self { schema, levels })
    }

    pub(crate) fn fields(&self) -> Vec<(FacetRole, &'src crate::CategoryValues, &'op str)> {
        if let Some((row, column)) = self.levels.prepared_grid() {
            [
                (FacetRole::Row, self.schema.row_values(), row),
                (FacetRole::Column, self.schema.column_values(), column),
            ]
            .into_iter()
            .filter_map(|(role, values, level)| values.map(|values| (role, values, level)))
            .collect()
        } else {
            let level = self.levels.prepared_single().expect("checked single facet");
            [
                (FacetRole::Row, self.schema.row_values()),
                (FacetRole::Column, self.schema.column_values()),
                (FacetRole::Wrap, self.schema.wrap_values()),
            ]
            .into_iter()
            .filter_map(|(role, values)| values.map(|values| (role, values, level)))
            .collect()
        }
    }
}

pub(crate) enum RowSelection {
    Full,
    Selected {
        input_slots: Vec<usize>,
        diagnostic_rows: Vec<usize>,
    },
}

impl RowSelection {
    pub(super) fn original_cell(
        &self,
        source: &PlotDescription,
    ) -> Option<crate::layout::FacetCell> {
        let (slots, _) = self.selected()?;
        source.facet_spec()?.original_cell_at(*slots.first()?)
    }

    pub(crate) fn selected(&self) -> Option<(&[usize], &[usize])> {
        match self {
            Self::Full => None,
            Self::Selected {
                input_slots,
                diagnostic_rows,
            } => Some((input_slots, diagnostic_rows)),
        }
    }
}

pub(crate) fn select_rows(
    source: &PlotDescription,
    input_slots: Vec<usize>,
) -> Result<RowSelection, Error> {
    let rows = source.source_row_map();
    let diagnostic_rows = crate::data::source::collect_source(input_slots.iter().map(|index| {
        Ok(rows.map_or_else(
            || source.observation_slot(*index),
            |rows| rows.as_slice()[*index],
        ))
    }))?;
    Ok(RowSelection::Selected {
        input_slots,
        diagnostic_rows,
    })
}
