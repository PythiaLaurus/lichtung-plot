//! Typed local fit outcomes. Fatal producer errors never select another layout.

use crate::layout::{AddressRole, ComponentAddress};
use crate::layout::{PhysicalTextAlignment, ResolvedTextPlan};
use crate::Error;

#[allow(
    dead_code,
    reason = "the complete canonical diagnostic order is shared by migrated and native owners"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
/// Reason a particular layout component could not fit.
#[non_exhaustive]
pub enum FitKind {
    /// Constraint component.
    Constraint,
    /// Text component.
    Text,
    /// Tick component.
    Tick,
    /// Legend or guide component.
    LegendOrGuide,
    /// Track or residual component.
    TrackOrResidual,
    /// Overlay collision component.
    OverlayCollision,
    /// Specialized geometry component.
    SpecializedGeometry,
    /// Assigned child component.
    AssignedChild,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
/// Typed reason and actual component location for an unsuccessful layout.
pub struct FitReason {
    /// Kind of constraint that failed.
    pub kind: FitKind,
    /// Actual failed component.
    pub address: ComponentAddress,
    /// Failure ordinal within the component.
    pub ordinal: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FitFailure {
    pub(crate) reason: FitReason,
    pub(crate) message: String,
}

impl std::fmt::Display for FitFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "layout fit {:?}: {}", self.reason, self.message)
    }
}

impl FitFailure {
    pub(crate) fn into_error(self) -> Error {
        use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
        let message = self.to_string();
        Error::Render(
            Diagnostic::new(
                DiagnosticKind::LayoutConflict {
                    reason: self.reason,
                },
                message,
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Layout)),
        )
    }

    pub(crate) fn retain_least(slot: &mut Option<Self>, failure: Self) {
        if slot
            .as_ref()
            .is_none_or(|current| failure.reason < current.reason)
        {
            *slot = Some(failure);
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FitScope {
    pub(crate) address: ComponentAddress,
    pub(crate) ordinal: u32,
}

impl FitScope {
    pub(crate) fn new(address: &ComponentAddress, ordinal: u32) -> Self {
        Self {
            address: address.clone(),
            ordinal,
        }
    }
    pub(crate) fn root() -> Self {
        Self::new(&ComponentAddress::root(), 0)
    }
    pub(crate) fn child(&self, role: AddressRole, index: usize) -> Result<Self, Error> {
        let index = u32::try_from(index)
            .map_err(|_| Error::Render("fit address index overflowed".into()))?;
        Ok(Self {
            address: self.address.child(role, index)?,
            ordinal: 0,
        })
    }
    pub(crate) fn failure(&self, kind: FitKind, message: impl Into<String>) -> FitFailure {
        FitFailure {
            reason: FitReason {
                kind,
                address: self.address.clone(),
                ordinal: self.ordinal,
            },
            message: message.into(),
        }
    }
}

pub(crate) enum FitOutcome<T> {
    Measured(T),
    Miss(FitFailure),
}

pub(crate) static ROOT_SCOPE: std::sync::LazyLock<FitScope> =
    std::sync::LazyLock::new(FitScope::root);

#[derive(Debug)]
pub(crate) enum PlanError {
    Fatal(Error),
    Fit(FitFailure),
}

impl From<Error> for PlanError {
    fn from(error: Error) -> Self {
        Self::Fatal(error)
    }
}

impl From<FitFailure> for PlanError {
    fn from(failure: FitFailure) -> Self {
        Self::Fit(failure)
    }
}

impl PlanError {
    pub(crate) fn into_error(self) -> Error {
        match self {
            Self::Fatal(error) => error,
            Self::Fit(failure) => failure.into_error(),
        }
    }
}

pub(crate) fn outcome<T>(result: Result<T, PlanError>) -> Result<FitOutcome<T>, Error> {
    match result {
        Ok(value) => Ok(FitOutcome::Measured(value)),
        Err(PlanError::Fit(failure)) => Ok(FitOutcome::Miss(failure)),
        Err(PlanError::Fatal(error)) => Err(error),
    }
}

pub(crate) fn measured<T>(result: Result<FitOutcome<T>, Error>) -> Result<T, PlanError> {
    match result? {
        FitOutcome::Measured(value) => Ok(value),
        FitOutcome::Miss(failure) => Err(PlanError::Fit(failure)),
    }
}

pub(crate) fn text<'a>(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: impl Into<crate::text::TextAppearance<'a>>,
    width: f64,
    alignment: PhysicalTextAlignment,
    owner: &str,
    scope: &FitScope,
) -> Result<FitOutcome<ResolvedTextPlan>, Error> {
    let appearance = appearance.into();
    if !appearance.hidden() {
        theme.text.prepare_font_environment()?;
    }
    if width.is_finite() && width < 0.0 {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::Constraint,
            format!("{owner}: negative assigned text width"),
        )));
    }
    super::text::request::measure(theme, source, appearance, width, alignment, owner, scope)
}

pub(crate) fn single_authored(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &crate::Text,
    appearance: crate::text::TextAppearance<'_>,
    width: f64,
    alignment: PhysicalTextAlignment,
    owner: &str,
    scope: &FitScope,
) -> Result<FitOutcome<ResolvedTextPlan>, Error> {
    let authored = theme.authored(source, appearance)?;
    let (request, display) = authored.bind(theme);
    single_text(
        &request, display, appearance, width, alignment, owner, scope,
    )
}

pub(crate) fn authored_widths(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &crate::Text,
    appearance: crate::text::TextAppearance<'_>,
    owner: &str,
) -> Result<(f64, f64), Error> {
    let (hard, preferred, _) = authored_intrinsics(theme, source, appearance, owner)?;
    Ok((hard, preferred))
}

pub(crate) fn authored_intrinsics(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &crate::Text,
    appearance: crate::text::TextAppearance<'_>,
    owner: &str,
) -> Result<(f64, f64, f64), Error> {
    let authored = theme.authored(source, appearance)?;
    let (request, display) = authored.bind(theme);
    intrinsic_extents(&request, display, appearance, owner)
}

/// Independent authored slots accept All/Hidden; reduction programs require a real label group.
pub(crate) fn single_text<'a>(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: impl Into<crate::text::TextAppearance<'a>>,
    width: f64,
    alignment: PhysicalTextAlignment,
    owner: &str,
    scope: &FitScope,
) -> Result<FitOutcome<ResolvedTextPlan>, Error> {
    let appearance = appearance.into().require_single()?;
    text(theme, source, appearance, width, alignment, owner, scope)
}

pub(crate) fn reserve<T>(values: &mut Vec<T>, count: usize, owner: &str) -> Result<(), Error> {
    crate::operation::check()?;
    values
        .try_reserve_exact(count)
        .map_err(|error| Error::Render(format!("{owner} allocation: {error}").into()))
}

pub(crate) fn reserve_growth<T>(
    values: &mut Vec<T>,
    additional: usize,
    owner: &str,
) -> Result<(), Error> {
    crate::operation::check()?;
    if values.try_reserve(additional).is_err() {
        values
            .try_reserve_exact(additional)
            .map_err(|error| Error::Render(format!("{owner} allocation: {error}").into()))?;
    }
    Ok(())
}

/// Complete constructible siblings before choosing their least recoverable miss.
pub(crate) fn collect<T>(
    owner: &str,
    values: impl Iterator<Item = Result<T, PlanError>>,
) -> Result<Vec<T>, PlanError> {
    let mut output = Vec::new();
    let count = values.size_hint().1.ok_or_else(|| {
        Error::Render(format!("{owner}: sibling collection has no finite admission bound").into())
    })?;
    reserve(&mut output, count, owner)?;
    let mut miss = None;
    for value in values {
        match value {
            Ok(value) => output.push(value),
            Err(PlanError::Fit(failure)) => FitFailure::retain_least(&mut miss, failure),
            Err(error) => return Err(error),
        }
    }
    match miss {
        Some(failure) => Err(failure.into()),
        None => Ok(output),
    }
}

pub(crate) fn intrinsic_widths<'a>(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: impl Into<crate::text::TextAppearance<'a>>,
    owner: &str,
) -> Result<(f64, f64), Error> {
    let (hard, natural, _) = intrinsic_extents(theme, source, appearance, owner)?;
    Ok((hard, natural))
}

#[expect(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "intrinsic quantum widths and minimum height share one unwrapped analysis pass"
)]
fn intrinsic_extents<'a>(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: impl Into<crate::text::TextAppearance<'a>>,
    owner: &str,
) -> Result<(f64, f64, f64), Error> {
    let appearance = appearance.into();
    if appearance.hidden() {
        return Ok((0.0, 0.0, 0.0));
    }
    let instructions = appearance.layout.map(crate::text::TextLayout::instructions);
    // Analyze prepared paragraphs with the same bidi direction as their
    // assigned-width trials. Leave the foundational literal probe unchanged.
    let direction = theme
        .trial
        .styles
        .and(instructions)
        .and_then(|i| i.direction)
        .unwrap_or_default();
    let analyze = |style: &crate::theme::TextTheme| {
        theme
            .plan_text_quanta_scoped(
                source,
                crate::text::TextAppearance {
                    theme: style,
                    ..appearance
                },
                i64::MAX,
                PhysicalTextAlignment::Start,
                owner,
                direction,
                &ROOT_SCOPE,
            )
            .map_err(PlanError::into_error)
    };
    let unwrapped = analyze(appearance.theme)?;
    let requirements = unwrapped
        .intrinsic_from_analysis(1)
        .map_err(|error| Error::from(error).with_prefix(owner))?;
    let floor_appearance = instructions
        .and_then(|i| i.fit)
        .map(|policy| {
            policy
                .bounds(appearance.theme.get_font_size())
                .and_then(|(minimum, _)| appearance.theme.clone().font_size(minimum))
        })
        .transpose()?;
    let floor_plan = floor_appearance.as_ref().map(analyze).transpose()?;
    let floor_requirements = if let Some(plan) = &floor_plan {
        plan.intrinsic_from_analysis(1)
            .map_err(|error| Error::from(error).with_prefix(owner))?
    } else {
        requirements
    };
    let reduces = instructions.is_some_and(|request| {
        request
            .visibility
            .as_ref()
            .is_some_and(crate::text::TextVisibility::reduces)
            || request.overflow.as_ref().is_some_and(|overflow| {
                overflow.failure != crate::text::TextFailure::Error || overflow.ellipsis.is_some()
            })
    });
    let min_height = if reduces
        || instructions.is_some_and(|request| {
            request
                .bounds
                .is_some_and(|bounds| bounds.height.is_some() || bounds.lines.is_some())
                || request.orientation.is_some()
        }) {
        0.0
    } else {
        floor_plan.as_ref().unwrap_or(&unwrapped).occupied_size().1
    };
    let hard = if reduces {
        0.0
    } else if instructions.and_then(|i| i.wrapping) == Some(crate::text::TextWrapping::NoSoftWrap) {
        floor_requirements.natural_width_quanta as f64 / 1024.0
    } else {
        floor_requirements.hard_width_quanta as f64 / 1024.0
    };
    let hard = instructions
        .and_then(|i| i.bounds)
        .and_then(|bounds| bounds.width)
        .map_or(hard, |maximum| hard.min(maximum.get()));
    let natural = requirements
        .natural_width_quanta
        .max(requirements.preferred_width_quanta) as f64
        / 1024.0;
    if let Some(orientation) = instructions.and_then(|i| i.orientation.as_ref()) {
        let project = |angle: crate::text::TextRotation| {
            let (sine, cosine) = crate::text::orientation::components(angle.0.get());
            (
                hard * cosine.abs() + unwrapped.height() * sine.abs(),
                natural * cosine.abs() + unwrapped.height() * sine.abs(),
                min_height,
            )
        };
        return match &orientation.0 {
            crate::text::orientation::Orientation::Fixed(angle) => Ok(project(*angle)),
            crate::text::orientation::Orientation::Automatic(angles) => Ok(angles
                .iter()
                .map(|&angle| project(angle))
                .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), min_height))
                .unwrap_or((0.0, natural, min_height))),
            crate::text::orientation::Orientation::Data(from, to) => theme
                .reference
                .as_ref()
                .map_or(Ok((0.0, natural, min_height)), |frame| {
                    frame.rotation(from, to, theme).map(project)
                }),
        };
    }
    Ok((hard, natural, min_height))
}
