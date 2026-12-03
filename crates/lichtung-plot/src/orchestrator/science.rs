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

pub(crate) fn collect(
    source: RootSource<'_>,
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
        let mut panel = PanelPath::root();
        if let Some((row, column)) = registered.scope.numeric_owner.canvas {
            panel = panel.panel(row, column);
        }
        if let Some(facet) = &registered.scope.numeric_owner.facet {
            panel = panel.facet(facet.clone());
        }
        if let PreparedFamily::Histogram(marks) = &registered.family {
            let layer = primary(source, &panel)?;
            let data = registered.data(operation)?;
            let value = marks.scientific_result(registered.source, data, &layer)?;
            crate::data::source::reserve_source(&mut results, 1)?;
            results.push(ScientificResultEntry::new(
                layer,
                None,
                ScientificResult::Histogram(value),
            ));
        }
    }
    Ok(results.into())
}

/// Select the exact original scientific occurrence without a font environment,
/// root assignment, guide measurement or backend.
pub(crate) fn with_scope<T>(
    source: &PlotDescription,
    panel: &PanelPath,
    options: &OperationOptions,
    compute: impl FnOnce(PlotData<'_, '_>, &ElementRef) -> Result<T>,
) -> Result<T> {
    crate::operation::run(options, || {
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
            (super::facets::scientific_rows(source, cell)?, Some(cell))
        } else {
            if !panel.is_root() {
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
            facet,
            None,
        )?;
        let row_source = crate::data::source::RowSourceContext::new(source, &scope, &operation);
        let data = PlotData::checked(source, &scope, &row_source, &operation)?;
        let value = compute(data, &layer)?;
        crate::operation::checkpoint()?;
        Ok(value)
    })
}
