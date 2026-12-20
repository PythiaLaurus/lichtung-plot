//! Actual-view position materialization, ordinary filtering and complete-set text.

use super::{AxisSide, NumericTickPlan, Projection, SourceKind, TickSource};
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::numeric::{operand::Operand, source::AxisRequest};
use crate::{coordinates::TickPositions, Error};

fn materialize(request: &AxisRequest<'_>) -> Result<std::sync::Arc<TickPositions>, Error> {
    let view = request.position_view()?;
    crate::spec::ticks::function::PositionTable::materialize(
        &request.binding.operation.tick_positions,
        request.generation,
        view,
    )
}

pub(super) fn plan(
    view: super::LocatorView<'_>,
    projection: &Projection,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
    request: Option<&AxisRequest<'_>>,
    scope: &FitScope,
) -> Result<NumericTickPlan, PlanError> {
    let request = request
        .ok_or_else(|| Error::Render("position function lacks its operation-bound owner".into()))?;
    let returned = materialize(request)?;
    let (values, power) = match returned.as_ref() {
        TickPositions::Data(values) => (values, false),
        TickPositions::Log10Exponents(values) if view.log => (values, true),
        TickPositions::Log10Exponents(_) => {
            return Err(Error::Data(
                format!(
                    "position exponents require a Log10 axis for {:?}",
                    request.binding.owner
                )
                .into(),
            )
            .into())
        }
    };
    let coordinate = |value| coordinate(value, view, power, request.binding.owner);
    let mut count = 0_usize;
    for &value in values {
        crate::operation::check()?;
        if coordinate(value)?.is_some() {
            count = count
                .checked_add(1)
                .ok_or_else(|| Error::Render("position occurrence count overflow".into()))?;
        }
    }
    if count > request.generation.get_maximum_count().unwrap_or(usize::MAX) {
        return Err(Error::Render(
            format!(
                "position count exceeds configured maximum for {:?}",
                request.binding.owner
            )
            .into(),
        )
        .into());
    }
    let source = TickSource {
        kind: SourceKind::Function,
        ordinal: 0,
        cap: 1,
        precision: None,
    };
    let mut positions = Vec::new();
    let mut operands = Vec::new();
    let mut indices = Vec::new();
    super::reserve(&mut positions, count)?;
    super::reserve(&mut operands, count)?;
    super::reserve(&mut indices, count)?;
    for (index, &value) in values.iter().enumerate() {
        crate::operation::check()?;
        if let Some(position) = coordinate(value)? {
            positions.push(position);
            operands.push(Operand::number(value, power));
            indices.push(index);
        }
    }
    if count == 0 || view.positions_only {
        return Ok(view.unlabelled(&positions, operands, Some(indices), source)?);
    }
    let selected = if request.format.is_some() {
        NumericTickPlan::formatted(
            &positions,
            &operands,
            request,
            theme,
            side,
            source,
            Some(&indices),
        )?
    } else {
        NumericTickPlan::omitted(&positions, &operands, false, source)?
    };
    if let Some(mut selected) = selected {
        if request.format.is_none() {
            let mut set = selected
                .numeric
                .as_ref()
                .ok_or_else(|| Error::Render("omitted function text lost its members".into()))?
                .try_copy()?;
            set.context = Some(crate::data::source::source_arc(
                request.actual_context(&operands, Some(&indices))?,
            )?);
            selected.numeric = Some(crate::data::source::source_arc(set)?);
        }
        view.physical_ticks(&mut selected.ticks, &operands)?;
        if super::labels_fit(&selected, projection, side, theme)? {
            return Ok(selected);
        }
    }
    Err(scope
        .failure(
            FitKind::Tick,
            "complete function positions cannot fit their selected text",
        )
        .into())
}

fn coordinate(
    value: f64,
    view: super::LocatorView<'_>,
    power: bool,
    owner: &crate::numeric::context::OwnerInfo,
) -> Result<Option<f64>, Error> {
    if !value.is_finite() {
        return Err(Error::Render(
            format!("unprojectable position for {owner:?}").into(),
        ));
    }
    let position = if view.log && !power {
        if value <= 0.0
            || (view.projected_log() && view.raw.is_some_and(|(lo, hi)| value < lo || value > hi))
        {
            return Ok(None);
        }
        crate::numeric::log10(value)?
    } else {
        value
    };
    Ok((position >= view.range.0
        && position <= view.range.1
        && view.visible(position, (!power).then_some(value))?)
    .then_some(position))
}
