//! Re-express only the new declaration. A frozen supplier contributes axis
//! metadata and geometry and owns no observations accessible to the layer.
use super::{effective_transform_axis, layer_base_transform, walk_authored_projected_elements};
use crate::{
    builder::PlotDescription,
    data::AxisValues,
    elements::{
        drawn::CapturedPanelProjection,
        projection::{FrozenMeasurement, SelectedPanelAxes},
        AuthoredLayer,
    },
    layout::AuthoredAxisSpec,
    units::UnitTarget,
    Error, NumericValues, Result,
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

fn convert(values: &mut NumericValues, measurement: Option<&FrozenMeasurement>) -> Result<()> {
    match measurement {
        None if values.get_unit().is_some() || values.variable_units().is_some() => {
            Err(Error::Data("the frozen axis has no physical unit".into()))
        }
        None => Ok(()),
        Some(m) => {
            *values = match values.get_unit().or(m.default.as_ref()) {
                Some(source) => values.convert_in(source, &m.effective, m.equivalency)?,
                None => match m.equivalency {
                    Some(relation) => values.converted_with(&m.effective, relation)?,
                    None => values.converted(&m.effective)?,
                },
            };
            Ok(())
        }
    }
}

pub(super) fn authored<'a>(
    layer: &'a AuthoredLayer,
    captured: &CapturedPanelProjection,
    selected: &SelectedPanelAxes<'_>,
    borrowed: [bool; 2],
) -> Result<Cow<'a, AuthoredLayer>> {
    let mut result = Cow::Borrowed(layer);
    if !layer.visible {
        return Ok(result);
    }
    let transform = layer_base_transform(layer, true);
    for (side, role) in ["projection_from x", "projection_from y"]
        .into_iter()
        .enumerate()
    {
        if !borrowed[side] {
            continue;
        }
        let default = &selected.axes[side].axis;
        let coordinates = if side == 0 {
            [&layer.x, &layer.x0, &layer.x1]
        } else {
            [&layer.y, &layer.y0, &layer.y1]
        };
        let mut values = coordinates
            .into_iter()
            .flatten()
            .filter_map(AxisValues::as_numeric)
            .chain(
                [&layer.lower, &layer.upper]
                    .into_iter()
                    .flatten()
                    .filter(|_| side == 1),
            );
        let Some(first) = values.next() else { continue };
        let typed = std::iter::once(first)
            .chain(values)
            .any(|v| v.get_unit().is_some() || v.variable_units().is_some());
        if !typed && captured.metadata.measurements.is_empty() {
            continue;
        }

        let mut owner = effective_transform_axis(&transform, side, default);
        walk_authored_projected_elements(&layer.elements, &transform, |_, tf, _| {
            if let Some(axis) = effective_transform_axis(tf, side, default) {
                let previous = *owner.get_or_insert(axis);
                if previous != axis
                    && (typed
                        || captured.metadata.measurement(axis).is_some()
                        || captured.metadata.measurement(previous).is_some())
                {
                    return Err(Error::Data(
                        format!(
                            "{role}: a measured column cannot serve different axes in one layer"
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        })?;
        let Some(axis) = owner else { continue };
        let measurement = captured.metadata.measurement(axis);
        if measurement.is_none() && !typed {
            continue;
        }
        let output = result.to_mut();
        let adjust = |v: &mut NumericValues| {
            convert(v, measurement).map_err(|e| e.at_panel(role, &captured.panel))
        };
        let columns = if side == 0 {
            [&mut output.x, &mut output.x0, &mut output.x1]
        } else {
            [&mut output.y, &mut output.y0, &mut output.y1]
        };
        for column in columns.into_iter().flatten() {
            if let AxisValues::Numeric(v) = column {
                adjust(v)?;
            }
        }
        if side == 1 {
            for v in [&mut output.lower, &mut output.upper].into_iter().flatten() {
                adjust(v)?;
            }
        }
    }
    Ok(result)
}
