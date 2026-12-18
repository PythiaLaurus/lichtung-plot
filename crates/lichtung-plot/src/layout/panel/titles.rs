//! An axis assigns a span along its spine. Fit in that frame, then retain
//! the authored request and the actual screen rotation for placement.
use super::Axis;
use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::{PhysicalTextAlignment, ResolvedTextPlan};
use crate::text::{orientation::Orientation, TextAppearance, TextRequestContext, TextRotation};
use crate::{Error, Text};

fn parallel_rotation(
    theme: &TextRequestContext<'_, '_>,
    appearance: TextAppearance<'_>,
    vertical: bool,
) -> Result<Option<(TextRotation, TextRotation)>, Error> {
    let Some(orientation) = appearance
        .layout
        .filter(|_| vertical && !appearance.hidden())
        .and_then(|layout| layout.instructions().orientation.as_ref())
    else {
        return Ok(None);
    };
    let screen = match &orientation.0 {
        Orientation::Fixed(angle) => *angle,
        Orientation::Data(from, to) => {
            let Some(frame) = theme.reference.as_ref() else {
                return Ok(None);
            };
            frame.rotation(from, to, theme)?
        }
        Orientation::Automatic(_) => return Ok(None),
    };
    Ok(Some((
        screen,
        TextRotation::degrees(screen.get_degrees() + 90.)?,
    )))
}

impl Axis {
    pub(crate) fn title_minimum(
        theme: &TextRequestContext<'_, '_>,
        source: &Text,
        vertical: bool,
    ) -> Result<f64, Error> {
        Self::title_span(
            theme,
            source,
            source.appearance(&theme.typography.axes.axis_title),
            vertical,
        )
    }

    pub(crate) fn title_span(
        theme: &TextRequestContext<'_, '_>,
        source: &Text,
        appearance: TextAppearance<'_>,
        vertical: bool,
    ) -> Result<f64, Error> {
        Ok(Self::title_intrinsics(theme, source, appearance, vertical)?.0)
    }

    pub(crate) fn title_intrinsics(
        theme: &TextRequestContext<'_, '_>,
        source: &Text,
        appearance: TextAppearance<'_>,
        vertical: bool,
    ) -> Result<(f64, f64, f64), Error> {
        if appearance.hidden() {
            return Ok((0., 0., 0.));
        }
        let local;
        let appearance = if let Some((_, angle)) = parallel_rotation(theme, appearance, vertical)? {
            local = appearance
                .layout
                .expect("explicit direction")
                .clone()
                .rotation(angle);
            appearance.layout(Some(&local))
        } else {
            appearance
        };
        fit::authored_intrinsics(theme, source, appearance, "axis title intrinsic")
    }

    pub(crate) fn measure_title(
        theme: &TextRequestContext<'_, '_>,
        source: &Text,
        appearance: TextAppearance<'_>,
        span: f64,
        vertical: bool,
        owner: &str,
        scope: &FitScope,
    ) -> Result<Option<ResolvedTextPlan>, PlanError> {
        if appearance.hidden() {
            return Ok(None);
        }
        let measure = |appearance| {
            fit::measured(fit::single_authored(
                theme,
                source,
                appearance,
                span,
                PhysicalTextAlignment::Center,
                owner,
                scope,
            ))
        };
        let plan = if let Some((screen, angle)) = parallel_rotation(theme, appearance, vertical)? {
            let request = appearance.layout.expect("explicit direction");
            let local = request.clone().rotation(angle);
            let plan = measure(appearance.layout(Some(&local)))?;
            plan.with_request(Some(&request.clone().rotation(screen)))
                .with_request(Some(request))
                .freeze_orientation()?
        } else {
            measure(appearance)?
        };
        Ok((!plan.lines.is_empty()).then_some(plan))
    }
}
