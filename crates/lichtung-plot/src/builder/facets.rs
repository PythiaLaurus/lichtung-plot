use super::{ComposedInputs, Plot, PlotDescription};
use crate::data::category::CategoryOrderRef;
use crate::data::{IntoPanelDraw, FACET_COLUMN, FACET_ROW, FACET_WRAP};
use crate::decorations::legend::discrete::scoped::ScopedGuideInputs;
use crate::decorations::plan::children::MeasurementPhase;
use crate::layout::kernel::{FeedbackKind, FeedbackRound};
use crate::layout::RangeProvenance;
use crate::spec::{AxisScale, FacetScales, FacetSpec, PlotKind, PlotMeasureContext};
use crate::{Error, Faceted};

#[cfg(test)]
mod generation_tests;

impl<K: crate::kind::Marker> Plot<K> {
    /// Train automatic position ranges on statistical outputs, intervals and
    /// required geometry (`true`). With `false`, also include observations of
    /// the same quantity, e.g. the samples behind a bar mean.
    ///
    /// Applies equally to an individual plot and each of its facets. Explicit
    /// limits still take precedence and never filter statistical inputs.
    #[must_use]
    pub fn facet_shrink(mut self, shrink: bool) -> Self {
        self.description.facet_shrink = Some(shrink);
        self
    }

    /// Return the declared training policy, or `None` for family defaults.
    #[must_use]
    pub fn get_facet_shrink(&self) -> Option<bool> {
        self.description.facet_shrink
    }

    /// Apply one complete generic-facet layout.
    #[must_use]
    pub fn facet(mut self, facet: FacetSpec) -> Self
    where
        K: crate::kind::Facet,
    {
        // Changing controls on the existing declaration leaves the bindings
        // and per-occurrence edits alive. A fresh split replaces both.
        let retained = self
            .description
            .facet_spec()
            .is_some_and(|old| old.same_binding(&facet));
        self.description.payload_mut().facet = Some(facet);
        if retained {
            return self;
        }
        self.description.payload_mut().panel_themes = super::panel_themes::PanelThemes::default();
        self.description.prune_facet_occurrence_overrides();
        for inset in &mut self.description.payload_mut().insets {
            inset.edits.clear();
            inset.changes.clear();
        }
        for role in [
            crate::data::DataRole::FacetRow,
            crate::data::DataRole::FacetColumn,
            crate::data::DataRole::FacetWrap,
        ] {
            self.description.renew_role(role);
        }
        self
    }

    /// Convert this row-faceted configuration into data facets using the
    /// original grouping, roles, source slots and observation identities.
    ///
    /// The source plot is only borrowed. Independent added layers and
    /// independent geometry domains are not mixed into panel inputs.
    pub fn map_facets(&self, draw: impl IntoPanelDraw) -> crate::Result<Faceted> {
        self.facet_projection()?.draw(draw)
    }

    /// Snapshot the existing row split for a language binding's draw resolver.
    #[doc(hidden)]
    pub fn facet_projection(&self) -> crate::Result<crate::data::FacetProjection> {
        let spec = self
            .description
            .facet_spec()
            .cloned()
            .ok_or_else(|| Error::Data("map_facets requires an existing facet spec".into()))?;
        Ok(crate::data::FacetProjection {
            spec,
            inputs: self.description.primary_panel_inputs()?,
            shrink: self.description.facet_shrink,
        })
    }
}

impl PlotDescription {
    pub(crate) fn facet_spec(&self) -> Option<&FacetSpec> {
        self.payload.facet.as_ref()
    }

    /// A fresh split renews all facet roles together. Reordering an existing
    /// binding preserves the role and therefore all child mount identities.
    pub(crate) fn facet_birth(&self) -> &crate::data::InstanceId {
        use crate::data::DataRole;
        let facet = self.facet_spec().expect("facet parent");
        let role = if facet.row_values().is_some() {
            DataRole::FacetRow
        } else if facet.wrap_values().is_some() {
            DataRole::FacetWrap
        } else {
            DataRole::FacetColumn
        };
        self.payload
            .binding_revisions
            .get(&role)
            .unwrap_or(&self.identity)
    }

    pub(crate) fn facet_scales_spec(&self) -> FacetScales {
        self.payload
            .facet
            .as_ref()
            .map_or(FacetScales::Fixed, FacetSpec::scale_policy)
    }

    pub(crate) fn facet_columns(
        &self,
    ) -> (
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
        Option<usize>,
    ) {
        (
            self.payload
                .facet
                .as_ref()
                .and_then(FacetSpec::row_values)
                .map(|_| FACET_ROW),
            self.payload
                .facet
                .as_ref()
                .and_then(FacetSpec::column_values)
                .map(|_| FACET_COLUMN),
            self.payload
                .facet
                .as_ref()
                .and_then(FacetSpec::wrap_values)
                .map(|_| FACET_WRAP),
            self.payload
                .facet
                .as_ref()
                .and_then(FacetSpec::wrap_columns),
        )
    }

    pub(crate) fn has_facets(&self) -> bool {
        self.payload.facet.is_some()
    }
}

fn same_values<T: PartialEq>(a: Option<&[T]>, b: Option<&[T]>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) if a.len() == b.len() => a.iter().zip(b).all(|(a, b)| a == b),
        _ => false,
    }
}

fn same_order(order: Option<CategoryOrderRef<'_>>, values: Option<&[String]>) -> bool {
    match (order, values) {
        (None, None) => true,
        (Some(order), Some(values)) if order.len() == values.len() => {
            order.values().zip(values).all(|(a, b)| a == b)
        }
        _ => false,
    }
}

/// Recover the old working-window snapshot, not merely its selected display
/// extent. Forest's resolved-x override deliberately remains a separate value.
#[expect(
    clippy::type_complexity,
    reason = "three original narrow snapshot operands, without another owner"
)]
fn working_axes(
    context: &PlotMeasureContext<'_, '_>,
    round: &FeedbackRound,
    measurement_phase: Option<MeasurementPhase>,
) -> (
    [Option<(f64, f64)>; 2],
    [RangeProvenance; 2],
    Option<(f64, f64)>,
) {
    let registered = context.registered;
    let source = registered.source;
    let authored = [source.x_axis_spec(), source.y_axis_spec()];
    let mut windows = authored.map(|axis| axis.window.map(crate::layout::RawWindow::pair));
    let mut provenance = authored.map(|axis| {
        if axis.window.is_some() {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Automatic
        }
    });
    let mut resolved_x = None;
    let forest = source.kind() == PlotKind::Forest && source.axis_scale_spec() == AxisScale::Log10;
    if context.canvas.is_none() && registered.policy.facet_scales.is_none() {
        return (windows, provenance, resolved_x);
    }
    let Some(ranges) = context.assignment.local.ranges() else {
        return (windows, provenance, resolved_x);
    };
    let preflight = registered.policy.facet_scales.is_some()
        && matches!(
            measurement_phase,
            Some(MeasurementPhase::Probe | MeasurementPhase::Hue)
        );
    let initial = registered.policy.facet_scales.is_none()
        && measurement_phase == Some(MeasurementPhase::Legend)
        && !registered.has_tree_ticks();
    for (side, kind) in [
        FeedbackKind::AutomaticDomainX,
        FeedbackKind::AutomaticDomainY,
    ]
    .into_iter()
    .enumerate()
    {
        let axis = &registered.axes.sources()[side];
        if axis.canvas.is_some() {
            provenance[side] = axis.base_provenance;
            let shared = if initial {
                axis.base_seed.expect("prepared shared Canvas seed").pair()
            } else {
                ranges[side]
            };
            if side == 0 && forest {
                resolved_x = Some(shared);
            } else {
                windows[side] = Some(shared);
            }
            continue;
        }
        if initial || preflight {
            continue;
        }
        let fixed = registered
            .policy
            .facet_scales
            .is_some_and(|scales| scales.shared()[side]);
        if fixed && registered.axes.categories(side).is_none() {
            let shared = axis.base_seed.expect("prepared shared facet seed").pair();
            if authored[side].window.is_none() {
                provenance[side] = RangeProvenance::Shared;
            }
            if side == 0 && forest {
                resolved_x = Some(shared);
            } else {
                windows[side] = Some(shared);
            }
        }
        let feedback = if fixed {
            round.facet_feedback_domain(&registered.scope.address, kind)
        } else {
            round.feedback_domain(&registered.scope.address, kind)
        };
        if let Some(range) = feedback {
            windows[side] = Some(range);
        }
    }
    (windows, provenance, resolved_x)
}

impl ComposedInputs {
    /// Compare only the original computed inputs of a root-local child owner.
    pub(crate) fn matches(
        &self,
        context: &PlotMeasureContext<'_, '_>,
        round: &FeedbackRound,
        guides: &ScopedGuideInputs,
        measurement_phase: Option<MeasurementPhase>,
    ) -> bool {
        let registration = context.registered;
        let registered = Some(registration);
        let source = registration.source;
        let (windows, provenance, resolved_x) = working_axes(context, round, measurement_phase);
        for (side, other) in [&self.x_axis_spec, &self.y_axis_spec]
            .into_iter()
            .enumerate()
        {
            let axis = &source.payload.axes[side];
            if windows[side] != other.0
                || provenance[side] != other.1
                || axis.generation != other.2
                || !same_values(axis.exact_ticks.as_deref(), other.5.as_deref())
                || !same_values(axis.temporal_exact_ticks.as_deref(), other.6.as_deref())
            {
                return false;
            }
        }
        let range = |value: Option<(f64, f64)>| value.map(|(a, b)| (a.to_bits(), b.to_bits()));
        source.same_prose(&self.prose)
            && source.same_axis_titles(&self.axis_titles)
            && range(windows[0]) == range(self.x_axis_spec.0)
            && range(windows[1]) == range(self.y_axis_spec.0)
            && range(resolved_x) == range(self.resolved_facet_x_range)
            && same_order(
                crate::orchestrator::registration::parent_hues(registered)
                    .map(CategoryOrderRef::Keys),
                self.global_hue_levels.as_deref(),
            )
            && same_order(
                crate::orchestrator::registration::composed_group_levels(registered),
                self.global_group_levels.as_deref(),
            )
            && same_values(
                crate::orchestrator::registration::collective_pairs(registered),
                self.global_collective_pairs.as_deref(),
            )
            && same_values(
                crate::orchestrator::registration::line_condition_levels(registered),
                self.global_line_condition_levels.as_deref(),
            )
            && registration.policy.gutter_owner == self.axis_gutter_owner
            && registration.policy.axis_text.tick_labels[1] == self.y_tick_labels_visible
            && registration.scope.render_name.as_deref() == self.render_scope.as_deref()
            && crate::orchestrator::registration::legend_policy(source, registered)
                == self.legend_policy
            && crate::orchestrator::registration::continuous_guide_suppressed(registered)
                == self.suppress_continuous_guide
            && context.assignment.local.dimensions.canvas == self.root_size
            && self.numeric.matches(registration, context.canvas)
            && source.payload.alpha == self.alpha
            && source.payload.text_layouts == self.text_layouts
            && context
                .assignment
                .local
                .dimensions
                .output_override
                .map(|size| size.dimensions().expect("assigned output dimensions"))
                == self.output_dimensions
            && guides.matches_source(registration)
            && *guides == self.guides
    }

    #[expect(
        clippy::too_many_lines,
        reason = "original narrow copies retain their fallible order"
    )]
    pub(crate) fn retain(
        context: &PlotMeasureContext<'_, '_>,
        round: &FeedbackRound,
        guides: ScopedGuideInputs,
        measurement_phase: Option<MeasurementPhase>,
    ) -> Result<Self, crate::Error> {
        let registration = context.registered;
        let registered = Some(registration);
        let source = registration.source;
        if !guides.matches_source(registration) {
            return Err(crate::Error::Render(
                "retained guide inputs do not belong to their computed source".into(),
            ));
        }
        let copy = |source: &str| -> Result<String, crate::Error> {
            let mut value = String::new();
            value
                .try_reserve_exact(source.len())
                .map_err(|error| crate::Error::Render(error.to_string().into()))?;
            value.push_str(source);
            Ok(value)
        };
        let (windows, provenance, resolved_x) = working_axes(context, round, measurement_phase);
        let mut axes = std::array::from_fn::<_, 2, _>(|_| {
            (
                None,
                RangeProvenance::Automatic,
                crate::coordinates::TickGeneration::automatic(),
                crate::coordinates::CategoryLabelSelection::all(),
                None,
                None,
                None,
            )
        });
        for (side, (target, axis)) in axes.iter_mut().zip(&source.payload.axes).enumerate() {
            target.0 = windows[side];
            target.1 = provenance[side];
            target.2.clone_from(&axis.generation);
            target.3.clone_from(&axis.category_labels);
            target.4.clone_from(&axis.format);
            target.5 = axis
                .exact_ticks
                .as_ref()
                .map(|ticks| {
                    crate::data::source::collect_source(
                        ticks.iter().map(crate::layout::DisplayTick::try_copy),
                    )
                })
                .transpose()?;
            target.6 = axis
                .temporal_exact_ticks
                .as_ref()
                .map(|ticks| {
                    crate::data::source::collect_source(
                        ticks.iter().map(crate::layout::DisplayTick::try_copy),
                    )
                })
                .transpose()?;
        }
        let mut levels = [None, None, None];
        for (target, source) in levels.iter_mut().zip([
            crate::orchestrator::registration::parent_hues(registered).map(CategoryOrderRef::Keys),
            crate::orchestrator::registration::composed_group_levels(registered),
            crate::orchestrator::registration::line_condition_levels(registered)
                .map(CategoryOrderRef::Raw),
        ]) {
            if let Some(source) = source {
                let mut retained = Vec::new();
                crate::render::backend::reserve_text_records(&mut retained, source.len())?;
                for value in source.values() {
                    retained.push(copy(value)?);
                }
                *target = Some(retained);
            }
        }
        let pairs =
            if let Some(source) = crate::orchestrator::registration::collective_pairs(registered) {
                let mut retained = Vec::new();
                crate::render::backend::reserve_text_records(&mut retained, source.len())?;
                for pair in source {
                    retained.push(crate::data::CollectivePair {
                        group: pair.group.as_deref().map(&copy).transpose()?,
                        hue: pair.hue.as_deref().map(&copy).transpose()?,
                    });
                }
                Some(retained)
            } else {
                None
            };
        let [x_axis_spec, y_axis_spec] = axes;
        let [global_hue_levels, global_group_levels, global_line_condition_levels] = levels;
        let dimensions = context.assignment.local.dimensions;
        Ok(Self {
            text_layouts: source.payload.text_layouts.clone(),
            output_dimensions: dimensions
                .output_override
                .map(|size| size.dimensions().expect("assigned output dimensions")),
            prose: source.copy_prose()?,
            axis_titles: source.copy_axis_titles()?,
            x_axis_spec,
            y_axis_spec,
            global_hue_levels,
            global_group_levels,
            global_line_condition_levels,
            global_collective_pairs: pairs,
            resolved_facet_x_range: resolved_x,
            axis_gutter_owner: registration.policy.gutter_owner,
            y_tick_labels_visible: registration.policy.axis_text.tick_labels[1],
            render_scope: registration
                .scope
                .render_name
                .as_deref()
                .map(copy)
                .transpose()?,
            legend_policy: crate::orchestrator::registration::legend_policy(source, registered),
            suppress_continuous_guide:
                crate::orchestrator::registration::continuous_guide_suppressed(registered),
            root_size: context.assignment.local.dimensions.canvas,
            numeric: crate::numeric::inputs::NumericInputs::new(registration, context.canvas),
            alpha: source.payload.alpha.clone(),
            guides,
        })
    }
}
