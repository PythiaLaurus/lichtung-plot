//! Re-express only the new declaration. A frozen supplier contributes axis
//! metadata and geometry and owns no observations accessible to the layer.
use crate::{
    builder::PlotDescription,
    elements::{
        drawn::CapturedPanelProjection, measurements::Plan, projection::SelectedPanelAxes,
        AuthoredLayer, ElementKind,
    },
    layout::AuthoredAxisSpec,
    units::{Unit, UnitTarget},
    Error, Result,
};
use std::borrow::Cow;

/// Discard the donor's display choices before conversion. Its source roles
/// remain authoritative. Only an explicit supplier default can type bare data.
pub(super) fn primary(
    plot: &mut PlotDescription,
    captured: &CapturedPanelProjection,
    selected: &SelectedPanelAxes<'_>,
) -> Result<()> {
    for (side, axis) in selected.axes.iter().enumerate() {
        let original = &plot.payload.axes[side];
        let mut spec = AuthoredAxisSpec {
            category_labels: original.category_labels.clone(),
            ..Default::default()
        };
        let source = original.units.as_ref().and_then(|u| u.source.clone());
        if let Some(measurement) = captured.metadata.measurement(&axis.axis) {
            let inherit = plot.source_unit(side).is_none();
            let units = spec.units_mut();
            units.source =
                source.or_else(|| measurement.default.as_ref().filter(|_| inherit).cloned());
            units.target = Some(UnitTarget::Fixed(measurement.effective.clone()));
            units.equivalency = measurement.equivalency;
        } else if source.is_some() {
            spec.units_mut().source = source;
        }
        // The statistical coordinate belongs to the samples, even if the
        // donor's display policy is replaced by a frozen panel.
        if let Some(unit) = original.units.as_ref().and_then(|u| u.analysis.as_ref()) {
            spec.units_mut().analysis = Some(unit.clone());
        }
        plot.payload_mut().axes[side] = spec;
    }
    if let Some(copy) = plot
        .measured_copy()
        .map_err(|e| e.at_panel("projection_from", &captured.panel))?
    {
        for (side, axis) in selected.axes.iter().enumerate() {
            if copy.payload.axes[side].effective_unit().is_some()
                && captured.metadata.measurement(&axis.axis).is_none()
            {
                return Err(Error::Data(
                    format!(
                        "projection_from: frozen {:?} axis has no physical unit",
                        axis.axis
                    )
                    .into(),
                ));
            }
        }
        *plot = *copy;
    }
    Ok(())
}

/// Geometry uses the effective coordinate of the selected axis; bare
/// observations require a source declaration. A locally trained side has
/// no relationship to the same side of the supplier.
pub(super) fn authored<'a>(
    layer: &'a AuthoredLayer,
    captured: &CapturedPanelProjection,
    selected: &SelectedPanelAxes<'_>,
    local: Option<(usize, Option<&Unit>)>,
) -> Result<Cow<'a, AuthoredLayer>> {
    if !layer.visible || (captured.metadata.measurements.is_empty() && !layer.has_measurements()) {
        return Ok(Cow::Borrowed(layer));
    }
    let axes = selected
        .axes
        .each_ref()
        .map(|a| captured.metadata.measurement(&a.axis));
    let mut plan = Plan {
        relations: axes.map(|m| m.and_then(|m| m.equivalency)),
        training: None,
        sources: axes.map(|m| m.and_then(|m| m.default.as_ref())),
        targets: axes.map(|m| m.map(|m| &m.effective)),
    };
    if let Some((side, unit)) = local {
        plan.targets[side] = unit;
        plan.relations[side] = None;
        plan.sources[side] = None;
    }
    let mut copy = layer.try_snapshot()?;
    // A donor's captured relations authorize changes on its own panel.
    // They cannot enable an equivalency on an unrelated destination.
    copy.coordinate_refs.relations = [None; 2];
    crate::elements::ops::visit_authored_mut(&mut copy.elements, |element| {
        if let Some(r) = &mut element.references {
            r.geometry.relations = [None; 2];
        }
        if let ElementKind::Guide { guide } = &mut element.kind {
            guide.references.relations = [None; 2];
        }
        Ok(())
    })?;
    copy.capture_coordinates(plan.targets, [None; 2]);
    plan.apply(&mut copy)
        .map_err(|e| e.at_panel("projection_from", &captured.panel))?;
    Ok(Cow::Owned(copy))
}
