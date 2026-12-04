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

use super::{
    registration::{PlotRegistration, RowSelection, Scope},
    root::RootSource,
};

fn primary(source: RootSource<'_>, panel: &PanelPath) -> Result<ElementRef> {
    match source {
        RootSource::Plot(source) => {
            source.check_panel(panel.steps())?;
            Ok(source
                .layer_refs(
                    &source.identity,
                    &source.identity,
                    &PanelPath::root(),
                    panel,
                    Some(LayerSlot::Primary),
                )
                .remove(0))
        }
        RootSource::Canvas(canvas) => canvas.element_ref(
            ElementQuery::root()
                .slot(LayerSlot::Primary)
                .panel(panel.clone()),
        ),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "actual prepared family dispatch retains each producer result"
)]
pub(crate) fn collect(
    source: RootSource<'_>,
    plots: &[PlotRegistration<'_>],
    operation: &crate::font::canonical::OperationContext,
) -> Result<Arc<[ScientificResultEntry]>> {
    use super::registration::PreparedFamily;
    if !operation.captures_results() {
        return Ok(Arc::from([]));
    }
    let _scientific = crate::operation::scientific_preparation();
    let mut results = Vec::new();
    for registered in plots {
        crate::operation::checkpoint()?;
        let mut panel = PanelPath::root();
        if let Some((row, column)) = registered.scope.numeric_owner.canvas {
            panel = panel.panel(row, column);
        }
        if let Some(facet) = &registered.scope.numeric_owner.original_facet {
            panel = panel.facet(facet.clone());
        }
        match &registered.family {
            PreparedFamily::Histogram(marks) => {
                let layer = primary(source, &panel)?;
                let data = registered.data(operation)?;
                let value = marks.scientific_result(registered.source, data, &layer)?;
                push_result(
                    &mut results,
                    layer,
                    None,
                    ScientificResult::Histogram(value),
                )?;
            }
            PreparedFamily::Density(marks) => {
                let layer = primary(source, &panel)?;
                for value in marks.scientific_results(registered.source, &layer)? {
                    let group = value.domains()[0].reference().group_key().cloned();
                    push_result(
                        &mut results,
                        layer.clone(),
                        group,
                        ScientificResult::Density(value),
                    )?;
                }
            }
            PreparedFamily::Qq(marks) => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(registered.source, &layer)?;
                push_result(
                    &mut results,
                    layer,
                    None,
                    ScientificResult::ProbabilityPlot(value),
                )?;
            }
            PreparedFamily::Regression(marks) => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(
                    registered.source,
                    registered.data(operation)?,
                    &layer,
                )?;
                push_result(&mut results, layer, None, ScientificResult::Fit(value))?;
            }
            PreparedFamily::Bars { kind, marks, .. } => {
                let layer = primary(source, &panel)?;
                let axis = usize::from(matches!(
                    kind,
                    crate::plots::PlotKind::HorizontalBar
                        | crate::plots::PlotKind::StackedHorizontalBar
                ));
                let categories = &registered
                    .axes
                    .categories(axis)
                    .expect("actual bar categories")
                    .raw;
                let value = marks.scientific_result(
                    registered.source,
                    registered.data(operation)?,
                    &layer,
                    categories,
                    &marks.series,
                )?;
                push_result(&mut results, layer, None, ScientificResult::Stat(value))?;
            }
            PreparedFamily::Interaction(marks) => {
                let layer = primary(source, &panel)?;
                let conditions = &registered
                    .axes
                    .categories(0)
                    .expect("actual interaction conditions")
                    .raw;
                let value = marks.scientific_result(registered.source, &layer, conditions)?;
                push_result(&mut results, layer, None, ScientificResult::Stat(value))?;
            }
            PreparedFamily::Waterfall(marks) => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(registered.source, &layer)?;
                push_result(&mut results, layer, None, ScientificResult::Stat(value))?;
            }
            PreparedFamily::Distribution {
                marks: crate::plots::categorical_distribution::PreparedDistribution::Boxplot(marks),
                ..
            } => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(registered.source, &layer)?;
                push_result(&mut results, layer, None, ScientificResult::Box(value))?;
            }
            PreparedFamily::Distribution {
                marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(marks),
                ..
            } if registered.source.kind() == crate::plots::PlotKind::Violin => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(registered.source, &layer)?;
                push_result(&mut results, layer, None, ScientificResult::Profiles(value))?;
            }
            PreparedFamily::Distribution {
                marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(marks),
                ..
            } => {
                let layer = primary(source, &panel)?;
                let value = marks.raincloud_result(registered.source, &layer)?;
                push_result(
                    &mut results,
                    layer,
                    None,
                    ScientificResult::Raincloud(value),
                )?;
            }
            PreparedFamily::Distribution {
                marks: crate::plots::categorical_distribution::PreparedDistribution::Supplied(_),
                ..
            } => {
                let layer = primary(source, &panel)?;
                let value = crate::plots::violin::raincloud_result::supplied_result(
                    registered.source,
                    &layer,
                )?;
                push_result(
                    &mut results,
                    layer,
                    None,
                    ScientificResult::Raincloud(value),
                )?;
            }
            PreparedFamily::Marginal(marks) => {
                for (side, region) in [
                    crate::layout::MarginalRegion::Top,
                    crate::layout::MarginalRegion::Right,
                ]
                .into_iter()
                .enumerate()
                {
                    let layer = primary(source, &panel.clone().marginal(region))?;
                    for value in marks.scientific_results(registered.source, &layer, side)? {
                        let group = value.domains()[0].reference().group_key().cloned();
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
                for (column, variable) in registered
                    .source
                    .matrix_variables()
                    .expect("actual Matrix variables")
                    .variables()
                    .iter()
                    .enumerate()
                {
                    let layer = primary(
                        source,
                        &panel
                            .clone()
                            .matrix(variable.key.clone(), variable.key.clone()),
                    )?;
                    for value in marks.scientific_results(registered.source, &layer, column)? {
                        let group = value.domains()[0].reference().group_key().cloned();
                        push_result(
                            &mut results,
                            layer.clone(),
                            group,
                            ScientificResult::Density(value),
                        )?;
                    }
                }
            }
            PreparedFamily::Estimate { marks, .. } => {
                let layer = primary(source, &panel)?;
                let value = marks.scientific_result(registered.source, &layer)?;
                push_result(&mut results, layer, None, ScientificResult::Stat(value))?;
            }
            _ => {}
        }
    }
    Ok(results.into())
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
    compute: impl FnOnce(PlotData<'_, '_>, &ElementRef) -> Result<T>,
) -> Result<T> {
    crate::operation::run_scientific(options, || {
        crate::operation::phase(OperationPhase::Prepare)?;
        source.validate_value_alignment()?;
        source.validate_channel_configuration(source.kind())?;
        let layer = primary(RootSource::Plot(source), panel)?;
        let (rows, facet) = if source.has_facets() {
            let [PanelStep::Facet(cell)] = panel.steps() else {
                return Err(Error::Data(
                    "select the actual facet panel for a scientific result".into(),
                ));
            };
            let (actual, rows) = super::facets::scientific_rows(source, cell)?;
            (rows, Some(actual))
        } else {
            if !panel.is_root()
                && !matches!(
                    source.kind(),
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
            source,
            &operation,
            0,
            crate::layout::ComponentAddress::root(),
            rows,
            facet.as_ref(),
            None,
        )?;
        let row_source = crate::data::source::RowSourceContext::new(source, &scope, &operation);
        let data = PlotData::checked(source, &scope, &row_source, &operation)?;
        let value = compute(data, &layer)?;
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
                let $source = self.description();
                crate::orchestrator::science::with_scope(
                    $source,
                    panel,
                    options,
                    |$data, $layer| $compute,
                )
            }
        }
    };
}
pub(crate) use stat_result_api;
