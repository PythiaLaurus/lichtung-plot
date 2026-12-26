//! One scientific preparation's owning readback, before any scene replay.

use std::sync::Arc;

use crate::{
    builder::PlotDescription,
    data::PlotData,
    elements::{ElementQuery, ElementRef, LayerSlot},
    errors::OperationPhase,
    layout::{PanelPath, PanelStep},
    operation::OperationOptions,
    stats::{ScientificResult, ScientificResultEntry},
    Error, Result,
};

use super::registration::{PlotRegistration, RowSelection, Scope};

pub(crate) fn primary(registered: &PlotRegistration<'_>, panel: &PanelPath) -> Result<ElementRef> {
    let occurrence = &registered.scope.occurrence;
    let rel = panel
        .steps()
        .strip_prefix(occurrence.declaring_panel.steps())
        .ok_or_else(|| {
            Error::Render("scientific result panel lies outside its declaration".into())
        })?;
    registered.source.check_panel(rel)?;
    let query = ElementQuery::root()
        .slot(LayerSlot::Primary)
        .panel(panel.clone());
    let mut found = crate::elements::ops::query_elements(
        registered.source,
        &occurrence.root,
        &occurrence.ancestors,
        &occurrence.placement,
        &occurrence.declaring_panel,
        panel,
        &query,
    )?;
    if found.len() == 1 {
        Ok(found.remove(0))
    } else {
        Err(Error::Render(
            "prepared scientific primary layer reference missing or ambiguous".into(),
        ))
    }
}

pub(crate) fn picked_intervals<'a>(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    chart: &'a PlotDescription,
) -> Result<Option<crate::data::IntervalSources<'a>>> {
    if context.operation.pick_collector.is_none() || !chart.primary_present_spec() {
        return Ok(None);
    }
    let Some(bands) = chart.interval_bands() else {
        return Ok(None);
    };
    let owner = primary(context.registered, &context.registered.scope.panel_path())?;
    let inputs = chart.primary_layer_data(&owner.declaration());
    crate::data::IntervalSources::new(&inputs, bands).map(Some)
}

pub(crate) fn collect(
    plots: &[PlotRegistration<'_>],
    operation: &crate::font::canonical::OperationContext,
) -> Result<Arc<[ScientificResultEntry]>> {
    use super::registration::PreparedFamily;
    if !operation.captures_results() {
        return Ok(Arc::from([]));
    }
    let mut results = Vec::new();
    for registered in plots {
        crate::operation::checkpoint()?;
        let panel = registered.scope.panel_path();
        match &registered.family {
            PreparedFamily::Marginal(marks) => {
                for (side, region) in [
                    crate::layout::MarginalRegion::Top,
                    crate::layout::MarginalRegion::Right,
                ]
                .into_iter()
                .enumerate()
                {
                    if registered.source.payload.strips[side].is_some() {
                        // A mounted plot contributes its own primary results below.
                        continue;
                    }
                    let layer = primary(registered, &panel.clone().marginal(region))?;
                    for value in marks.scientific_results(registered.source, &layer, side)? {
                        let group = crate::stats::results::layer_group(&layer, value.domains())?;
                        push_result(
                            &mut results,
                            layer.clone(),
                            group,
                            ScientificResult::Density(value),
                        )?;
                    }
                }
            }
            PreparedFamily::Matrix(marks) => {
                let grid = registered
                    .source
                    .matrix_variables()
                    .expect("actual Matrix variables");
                for &column in grid
                    .rows()
                    .iter()
                    .filter(|&&i| registered.source.matrix_density(i))
                {
                    let variable = &grid.variables()[column];
                    let layer = primary(
                        registered,
                        &panel
                            .clone()
                            .matrix(variable.key.clone(), variable.key.clone()),
                    )?;
                    for value in marks.scientific_results(registered.source, &layer, column)? {
                        let group = crate::stats::results::layer_group(&layer, value.domains())?;
                        push_result(
                            &mut results,
                            layer.clone(),
                            group,
                            ScientificResult::Density(value),
                        )?;
                    }
                }
            }
            _ => {
                if registered.source.primary_present_spec()
                    && family_produces_result(&registered.family)
                {
                    let layer = primary(registered, &panel)?;
                    collect_family_results(registered, &layer, operation, &mut results)?;
                }
            }
        }
    }
    super::scientific_overlay::collect_scientific_overlay_results(plots, operation, &mut results)?;
    Ok(results.into())
}

fn family_produces_result(family: &super::registration::PreparedFamily) -> bool {
    use super::registration::PreparedFamily;
    matches!(
        family,
        PreparedFamily::Histogram(_)
            | PreparedFamily::CalendarHeatmap(_)
            | PreparedFamily::Density(_)
            | PreparedFamily::Ecdf(_)
            | PreparedFamily::Dotplot(_)
            | PreparedFamily::Stackplot(_)
            | PreparedFamily::SummaryLine(_)
            | PreparedFamily::Qq(_)
            | PreparedFamily::DataEllipse(_)
            | PreparedFamily::CovarianceEllipse(_)
            | PreparedFamily::Regression(_)
            | PreparedFamily::Bars { .. }
            | PreparedFamily::Interaction(_)
            | PreparedFamily::Waffle(_)
            | PreparedFamily::Waterfall(_)
            | PreparedFamily::Euler(_)
            | PreparedFamily::Upset(_)
            | PreparedFamily::StageFunnel(_)
            | PreparedFamily::Indicator(_)
            | PreparedFamily::Distribution { .. }
            | PreparedFamily::Estimate { .. }
    ) || matches!(family, PreparedFamily::Fills { marks, .. } if marks.horizon.is_some())
        || matches!(family, PreparedFamily::Line { marks, .. } if marks.sample_result().is_some() || marks.dependence.is_some())
}

#[expect(
    clippy::too_many_lines,
    reason = "closed prepared scientific family result dispatch shared by primary and overlay layers"
)]
pub(crate) fn collect_family_results(
    registered: &PlotRegistration<'_>,
    layer: &ElementRef,
    operation: &crate::font::canonical::OperationContext,
    results: &mut Vec<ScientificResultEntry>,
) -> Result<()> {
    use super::registration::PreparedFamily;
    match &registered.family {
        PreparedFamily::Histogram(marks) => {
            let data = registered.data(operation)?;
            for value in marks.scientific_results(registered.source, data, layer)? {
                let group = crate::stats::results::layer_group(layer, value.domains())?;
                push_result(
                    results,
                    layer.clone(),
                    group,
                    ScientificResult::Histogram(value),
                )?;
            }
        }
        PreparedFamily::Density(marks) => {
            for value in marks.scientific_results(registered.source, layer)? {
                let group = crate::stats::results::layer_group(layer, value.domains())?;
                push_result(
                    results,
                    layer.clone(),
                    group,
                    ScientificResult::Density(value),
                )?;
            }
        }
        PreparedFamily::Ecdf(marks) => {
            for value in marks.scientific_results(registered.source, layer)? {
                let group = crate::stats::results::layer_group(layer, value.domains())?;
                push_result(results, layer.clone(), group, ScientificResult::Ecdf(value))?;
            }
        }
        PreparedFamily::Euler(marks) => {
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Euler(marks.scientific_result()),
            )?;
        }
        PreparedFamily::Upset(marks) => {
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Upset(marks.scientific_result()),
            )?;
        }
        PreparedFamily::Dotplot(marks) => {
            for (group, value) in marks.scientific_results(registered.source, layer)? {
                push_result(results, layer.clone(), group, value)?;
            }
        }
        PreparedFamily::Fills { marks, .. } if marks.horizon.is_some() => {
            let value = marks
                .horizon
                .as_ref()
                .expect("checked Horizon training")
                .bind(registered.source, registered.data(operation)?, layer)?;
            let group = crate::stats::results::layer_group(layer, value.domains())?;
            push_result(
                results,
                layer.clone(),
                group,
                ScientificResult::Horizon(value),
            )?;
        }
        PreparedFamily::Stackplot(marks) => push_result(
            results,
            layer.clone(),
            None,
            ScientificResult::Stackplot(marks.result.bind(registered.source, layer)?),
        )?,
        PreparedFamily::SummaryLine(marks) => {
            for (group, value) in marks.scientific_results() {
                push_result(results, layer.clone(), group, ScientificResult::Stat(value))?;
            }
        }
        PreparedFamily::Qq(marks) => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::ProbabilityPlot(value),
            )?;
        }
        PreparedFamily::DataEllipse(marks) | PreparedFamily::CovarianceEllipse(marks) => {
            for v in &marks.results {
                push_result(
                    results,
                    layer.clone(),
                    v.geometry.group.clone(),
                    v.capture(registered.source, layer)?,
                )?;
            }
        }
        PreparedFamily::Regression(marks) => {
            let value =
                marks.scientific_result(registered.source, registered.data(operation)?, layer)?;
            push_result(results, layer.clone(), None, ScientificResult::Fit(value))?;
        }
        PreparedFamily::Bars { kind, marks, .. } => {
            let axis = usize::from(matches!(
                kind,
                crate::plots::PlotKind::HorizontalBar
                    | crate::plots::PlotKind::StackedHorizontalBar
            ));
            let categories = &registered
                .axes
                .groups(axis)
                .expect("actual bar categories")
                .raw;
            let value = marks.scientific_result(
                registered.source,
                registered.data(operation)?,
                layer,
                categories,
                &marks.series,
            )?;
            push_result(results, layer.clone(), None, ScientificResult::Stat(value))?;
        }
        PreparedFamily::Interaction(marks) => {
            let conditions = &registered
                .axes
                .categories(0)
                .expect("actual interaction conditions")
                .raw;
            let value = marks.scientific_result(registered.source, layer, conditions)?;
            push_result(results, layer.clone(), None, ScientificResult::Stat(value))?;
        }
        PreparedFamily::Indicator(marks) => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Indicator(value),
            )?;
        }
        PreparedFamily::Waffle(marks) => push_result(
            results,
            layer.clone(),
            None,
            ScientificResult::Waffle(marks.build_result(registered.source, layer)?),
        )?,
        PreparedFamily::Waterfall(marks) => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(results, layer.clone(), None, ScientificResult::Stat(value))?;
        }
        PreparedFamily::StageFunnel(marks) => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::StageFunnel(value),
            )?;
        }
        PreparedFamily::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Boxplot(marks),
            ..
        } => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(results, layer.clone(), None, ScientificResult::Box(value))?;
        }
        PreparedFamily::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Boxenplot(marks),
            ..
        } => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::LetterValues(value),
            )?;
        }
        PreparedFamily::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(marks),
            ..
        } if matches!(
            registered.source.kind(),
            crate::plots::PlotKind::Violin | crate::plots::PlotKind::Ridgeline
        ) =>
        {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Profiles(value),
            )?;
        }
        PreparedFamily::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(marks),
            ..
        } => {
            let value = marks.raincloud_result(registered.source, layer)?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Raincloud(value),
            )?;
        }
        PreparedFamily::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Supplied(marks),
            ..
        } => {
            let value = crate::plots::violin::raincloud_result::supplied_result(
                marks,
                registered.source,
                layer,
            )?;
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Raincloud(value),
            )?;
        }
        PreparedFamily::Estimate { marks, .. } => {
            let value = marks.scientific_result(registered.source, layer)?;
            push_result(results, layer.clone(), None, ScientificResult::Stat(value))?;
        }
        PreparedFamily::Line { marks, .. } => {
            if let Some(result) = &marks.dependence {
                push_result(
                    results,
                    layer.clone(),
                    None,
                    ScientificResult::PartialDependence(result.clone()),
                )?;
            }
            if let Some(sample) = marks.sample_result() {
                let bound = sample.bind_owner(layer)?;
                push_result(
                    results,
                    layer.clone(),
                    None,
                    ScientificResult::Sample(bound),
                )?;
            }
        }
        PreparedFamily::CalendarHeatmap(marks) => {
            push_result(
                results,
                layer.clone(),
                None,
                ScientificResult::Calendar(marks.result().clone()),
            )?;
        }
        _ => {}
    }
    Ok(())
}

fn push_result(
    results: &mut Vec<ScientificResultEntry>,
    layer: ElementRef,
    group: Option<crate::data::GroupKey>,
    value: ScientificResult,
) -> Result<()> {
    crate::data::source::reserve_source(results, 1)?;
    results.push(ScientificResultEntry::new(layer, group, value));
    Ok(())
}

/// Select the exact original scientific occurrence without a font environment,
/// root assignment, guide measurement or backend.
pub(crate) fn with_scope<T>(
    source: &PlotDescription,
    panel: &PanelPath,
    options: &OperationOptions,
    compute: impl FnOnce(&PlotDescription, PlotData<'_, '_>, &ElementRef) -> Result<T>,
) -> Result<T> {
    crate::operation::run(options, || {
        crate::operation::phase(OperationPhase::Prepare)?;
        // Native regional statistics resolve their own selected variable
        // or strip. A full render still prepares every mounted measurement.
        let measured = match (source.kind(), panel.steps()) {
            (crate::plots::PlotKind::Matrix, [PanelStep::Matrix(..)]) => None,
            (crate::plots::PlotKind::Marginal, [PanelStep::Marginal(_)]) => {
                source.measured_strip(crate::plots::marginal::result::region(panel)?)?
            }
            _ => source.measured_copy()?,
        };
        let source = measured.as_deref().unwrap_or(source);
        let base = crate::elements::OccurrenceIdentity::root_plot(source);
        let resolved = source.resolve_inset_path(&base, panel.steps())?;
        let leaf = resolved.plot;
        let occurrence = resolved.occurrence;
        leaf.validate_value_alignment()?;
        leaf.validate_channel_configuration(leaf.kind())?;
        let rel = panel
            .steps()
            .strip_prefix(occurrence.declaring_panel.steps())
            .ok_or_else(|| {
                Error::Render("scientific result panel lies outside its declaration".into())
            })?;
        leaf.check_panel(rel)?;
        let query = ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(panel.clone());
        let mut found = crate::elements::ops::query_elements(
            leaf,
            &occurrence.root,
            &occurrence.ancestors,
            &occurrence.placement,
            &occurrence.declaring_panel,
            panel,
            &query,
        )?;
        if found.len() != 1 {
            return Err(Error::Render(
                "prepared scientific primary layer reference missing or ambiguous".into(),
            ));
        }
        let layer = found.remove(0);
        // Horizon strips share one scientific training domain. The root
        // query returns every group; panel queries retain the common width.
        let all_strips = leaf.kind() == crate::plots::PlotKind::Horizon && panel.steps().is_empty();
        let (rows, facet) = if leaf.has_facets() && !all_strips {
            let [PanelStep::Facet(cell)] = panel.steps() else {
                return Err(Error::Data(
                    "select the actual facet panel for a scientific result".into(),
                ));
            };
            let (actual, rows) = super::facets::scientific_rows(leaf, cell)?;
            (rows, Some(actual))
        } else {
            if !rel.is_empty()
                && !matches!(
                    leaf.kind(),
                    crate::plots::PlotKind::Marginal | crate::plots::PlotKind::Matrix
                )
            {
                return Err(Error::Data(
                    "this scientific result belongs to the root panel".into(),
                ));
            }
            (RowSelection::Full, None)
        };
        let operation = crate::font::canonical::OperationContext::with_results(true);
        let scope = Scope::new(
            leaf,
            &operation,
            0,
            crate::layout::ComponentAddress::root(),
            rows,
            facet.as_ref(),
            None,
        )?;
        let row_source = crate::data::source::RowSourceContext::new(leaf, &scope, &operation);
        let data = PlotData::checked(leaf, &scope, &row_source, &operation)?;
        let value = compute(leaf, data, &layer)?;
        crate::operation::checkpoint()?;
        Ok(value)
    })
}

/// Exact-family no-figure operations share the same occurrence selector.
macro_rules! stat_result_api {
    ($kind:ident, $result:ty, |$source:ident, $data:ident, $layer:ident| $compute:expr) => {
        impl crate::Plot<crate::kind::$kind> {
            /// Prepare actual scientific values without fonts, layout or a scene.
            pub fn stat_result(&self) -> crate::Result<$result> {
                self.stat_result_with_operation(&crate::operation::OperationOptions::default())
            }

            /// Prepare with explicit per-call resource options.
            pub fn stat_result_with_operation(
                &self,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<$result> {
                self.stat_result_in_with_operation(&crate::layout::PanelPath::root(), options)
            }

            /// Prepare the actual selected scientific panel.
            pub fn stat_result_in(
                &self,
                panel: &crate::layout::PanelPath,
            ) -> crate::Result<$result> {
                self.stat_result_in_with_operation(
                    panel,
                    &crate::operation::OperationOptions::default(),
                )
            }

            /// Prepare the selected panel with explicit per-call options.
            pub fn stat_result_in_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<$result> {
                crate::orchestrator::science::with_scope(
                    self.description(),
                    panel,
                    options,
                    |$source, $data, $layer| $compute,
                )
            }
        }
    };
}
pub(crate) use stat_result_api;

stat_result_api!(
    Indicator,
    crate::plots::IndicatorResult,
    |source, data, layer| {
        let binding = data.numeric_binding()?;
        let prepared = crate::plots::indicator::prepare(source, data, binding)?;
        prepared.scientific_result(source, layer)
    }
);

macro_rules! sample_result_api {
    ($kind:ident) => {
        impl crate::Plot<crate::kind::$kind> {
            /// Sample the declared function curve without fonts, layout, or a scene.
            ///
            /// Each call performs an independent sampling pass in source quantity space.
            pub fn sample_result(&self) -> crate::Result<crate::stats::SampleResult> {
                self.sample_result_with_operation(&crate::operation::OperationOptions::default())
            }

            /// Sample the declared function curve with explicit per-call resource options.
            pub fn sample_result_with_operation(
                &self,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::stats::SampleResult> {
                self.sample_result_in_with_operation(&crate::layout::PanelPath::root(), options)
            }

            /// Sample the declared function curve in the selected panel.
            pub fn sample_result_in(
                &self,
                panel: &crate::layout::PanelPath,
            ) -> crate::Result<crate::stats::SampleResult> {
                self.sample_result_in_with_operation(
                    panel,
                    &crate::operation::OperationOptions::default(),
                )
            }

            /// Sample the selected panel with explicit per-call resource and cancellation options.
            pub fn sample_result_in_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::stats::SampleResult> {
                crate::orchestrator::science::with_scope(
                    self.description(),
                    panel,
                    options,
                    |source, _data, layer| {
                        crate::plots::line::sample_curve(source, None, Some(layer))
                    },
                )
            }
        }
    };
}
sample_result_api!(Line);
sample_result_api!(LinePath);
stat_result_api!(Euler, crate::plots::EulerResult, |source, _data, layer| {
    Ok(crate::plots::euler::prepare(source, layer)?.scientific_result())
});
stat_result_api!(Upset, crate::plots::UpsetResult, |source, _data, layer| {
    Ok(crate::plots::upset::prepare(source, layer)?.scientific_result())
});

impl crate::Plot<crate::kind::Drawing> {
    /// Compute the drawing's single unambiguous statistical result without
    /// measuring text or rendering.
    ///
    /// Multiple statistical producers require selecting a layer; several
    /// observed groups of one producer require that layer's
    /// `stat_result_group`.
    pub fn stat_result(&self) -> Result<crate::stats::StatResult> {
        self.stat_result_with_operation(&OperationOptions::default())
    }

    /// Compute one statistical result with explicit resource and cancellation limits.
    pub fn stat_result_with_operation(
        &self,
        options: &OperationOptions,
    ) -> Result<crate::stats::StatResult> {
        self.stat_result_in_with_operation(&PanelPath::root(), options)
    }

    /// Compute the selected panel's statistical result without drawing it.
    pub fn stat_result_in(&self, panel: &PanelPath) -> Result<crate::stats::StatResult> {
        self.stat_result_in_with_operation(panel, &OperationOptions::default())
    }

    /// Compute a single panel result with this call's operation policy.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &PanelPath,
        options: &OperationOptions,
    ) -> Result<crate::stats::StatResult> {
        crate::operation::run(options, || {
            crate::operation::phase(OperationPhase::Prepare)?;
            let source = self.description();
            let base = crate::elements::OccurrenceIdentity::root_plot(source);
            let resolved = source.resolve_inset_path(&base, panel.steps())?;
            let leaf = resolved.plot;
            let panel = &resolved.canonical_panel;
            let local = panel.local_to(&resolved.occurrence.declaring_panel);
            leaf.check_panel(local.steps())?;
            let facet = if leaf.has_facets() {
                let [PanelStep::Facet(cell)] = local.steps() else {
                    return Err(Error::Data(
                        "select the actual facet panel for the drawing result".into(),
                    ));
                };
                super::facets::scientific_rows(leaf, cell)?;
                Some(cell)
            } else {
                None
            };
            let mut candidates = leaf.added_layers_spec().iter().filter_map(|entry| {
                let layer = entry.as_authored()?;
                let stat = layer.stat.as_ref()?;
                (layer.visible && layer.matches_destination(leaf, facet, &local))
                    .then_some((entry.slot, layer, stat))
            });
            let Some((slot, layer, stat)) = candidates.next() else {
                return Err(Error::Data(
                    "no statistical layer on this drawing panel".into(),
                ));
            };
            if candidates.next().is_some() {
                return Err(Error::Data("multiple statistical layers; select a layer with read_element before computing".into()));
            }
            let owner = self.element_ref(
                ElementQuery::root()
                    .slot(LayerSlot::Added(slot))
                    .panel(panel.clone()),
            )?;
            let inputs = crate::elements::ops::authored_layer_data(layer, &owner, Some(leaf));
            stat.prepare_one(layer, &owner, inputs, facet.zip(leaf.facet_spec()), None)
        })
    }
}
