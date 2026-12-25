//! Structured diagnostics from actual binding, preparation and publication.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    data::{
        DataDomainRef, DataRole, DataRoleRef, DataValueType, ExactInteger, MemberAddress, RawKey,
    },
    elements::{ElementRef, LayerSlot},
    layout::PanelPath,
    Error, Result,
};

pub use crate::font::canonical::GlyphPaint;
pub use crate::layout::fit::{FitKind, FitReason};
pub use crate::layout::kernel::{AddressRole, AddressSegment, ComponentAddress};

/// Actual phase of a native operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OperationPhase {
    /// Binding or editing a declaration.
    Bind,
    /// Checking inputs or references.
    Check,
    /// Preparing scientific values and resources.
    Prepare,
    /// Assigning and measuring layout.
    Layout,
    /// Capturing an immutable result.
    Freeze,
    /// Beginning an output operation.
    Begin,
    /// Writing or encoding an output.
    Write,
    /// Completing one output page.
    EndPage,
    /// Finishing an output operation.
    Finish,
    /// Installing a completed artifact.
    Install,
    /// Publishing an immutable result.
    Publish,
    /// Presenting a result to a host.
    Present,
}

/// An actual UTF-8 source span, with zero-based half-open byte offsets and
/// one-based line and Unicode-character column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSpan {
    start: usize,
    end: usize,
    line: usize,
    column: usize,
}

impl TextSpan {
    /// Locate a valid source range at UTF-8 character boundaries.
    pub fn new(source: &str, start: usize, end: usize) -> Result<Self> {
        if start > end
            || end > source.len()
            || !source.is_char_boundary(start)
            || !source.is_char_boundary(end)
        {
            return Err(Error::Data(
                "text span must name a valid UTF-8 byte range".into(),
            ));
        }
        let prefix = &source[..start];
        let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        Ok(Self {
            start,
            end,
            line,
            column,
        })
    }

    /// First byte offset in the original text.
    pub const fn start(&self) -> usize {
        self.start
    }
    /// Exclusive ending byte offset in the original text.
    pub const fn end(&self) -> usize {
        self.end
    }
    /// One-based source line.
    pub const fn line(&self) -> usize {
        self.line
    }
    /// One-based Unicode character column.
    pub const fn column(&self) -> usize {
        self.column
    }
}

/// A reference involved in an actual lookup, ambiguity or stale declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticReference {
    /// A scientific layer or element.
    Element(ElementRef),
    /// An actual original input role.
    Role(DataRoleRef),
    /// An actual original member domain.
    Domain(DataDomainRef),
    /// A logical member in the addressed domain.
    Member {
        /// The actual member domain, when one is available.
        domain: Option<DataDomainRef>,
        /// Original logical member address.
        address: MemberAddress,
    },
}

/// A concrete resource whose local limit was exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BudgetResource {
    /// Root layout feedback rounds.
    LayoutRounds,
    /// Encoded or parser-input bytes.
    Bytes,
    /// Raster pixels.
    Pixels,
    /// Maximum raster side length.
    RasterDimension,
    /// Dash count estimated for a native raster stroke.
    RasterDashes,
    /// Function evaluations performed while sampling a curve or field.
    FunctionEvaluations,
}

/// Known reason that an iterative process did not finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NonConvergenceReason {
    /// An actual observed state repeated before convergence.
    Cycle,
    /// The iteration did not meet its stopping criterion.
    IterationLimit,
}

/// A concrete required resource that was not available.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MissingResource {
    /// A reached font request had no admitted candidate.
    FontFamily {
        /// The actual prepared font-request ordinal.
        pair_ordinal: u32,
        /// The actual requested font stack, when available.
        requested: Option<crate::text::FontStack>,
    },
    /// No admitted face covered a required Unicode scalar.
    FontGlyph {
        /// The actual prepared font-request ordinal.
        pair_ordinal: u32,
        /// The actual requested font stack, when available.
        requested: Option<crate::text::FontStack>,
        /// The required Unicode scalar.
        scalar: u32,
    },
}

/// Exact data and circumstances of a detected failure.
///
/// The set grows with the actual supported producers. Message is also
/// available for caller-authored errors without a native reason.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// Caller-authored or general message with no additional typed reason.
    Message,
    /// A syntax error in the original input.
    Parse {
        /// The grammar selected by the caller.
        syntax: String,
        /// Offending range in the unmodified source.
        span: TextSpan,
    },
    /// A required key or declaration could not be found.
    UnknownKey {
        /// Original key when the lookup used a key; other selectors appear in context.
        key: Option<RawKey>,
    },
    /// An invalid logical position, including addresses outside machine-word range.
    IndexOutOfBounds {
        /// Original index, before machine-word conversion.
        index: Vec<ExactInteger>,
        /// Actual logical domain shape, when the address has a selected domain.
        shape: Option<Vec<usize>>,
    },
    /// An actual role cannot supply the requested native payload type.
    WrongType {
        /// Requested value type.
        expected: DataValueType,
        /// Actual value type.
        actual: DataValueType,
    },
    /// A singular query matched multiple declarations or members.
    Ambiguous {
        /// All actual matching references or member addresses.
        candidates: Vec<DiagnosticReference>,
    },
    /// A value does not satisfy a declared constraint.
    InvalidValue {
        /// The actual value, or None for a missing value.
        value: Option<RawKey>,
        /// The constraint imposed by the producer.
        constraint: String,
    },
    /// Actual logical shape differs from the required shape.
    ShapeMismatch {
        /// Required shape.
        expected: Vec<usize>,
        /// Actual shape.
        actual: Vec<usize>,
    },
    /// An actual previous reference is no longer valid for this owner.
    StaleReference {
        /// The requested reference, including its original declaration identity.
        reference: Box<DiagnosticReference>,
        /// The current matching declaration, when present.
        current: Option<Box<DiagnosticReference>>,
    },
    /// An attempted operation conflicts with an active operation of the same owner.
    ReentrantOperation {
        /// Currently active phase.
        active: OperationPhase,
        /// Attempted phase.
        attempted: OperationPhase,
    },
    /// Actual iterative process did not converge.
    NonConvergence {
        /// The actual algorithm.
        algorithm: &'static str,
        /// Number of iterations executed.
        iterations: usize,
        /// Observed termination reason.
        reason: NonConvergenceReason,
    },
    /// A concrete resource or iteration limit was exceeded.
    BudgetExceeded {
        /// The affected resource.
        resource: BudgetResource,
        /// Required usage in that resource's units.
        required: u128,
        /// Allowed usage in those same units.
        limit: u128,
    },
    /// A measured layout constraint failed at its real component address.
    LayoutConflict {
        /// Actual typed fit failure reason and address.
        reason: FitReason,
    },
    /// A selected glyph requires paint that cannot be represented by the native
    /// outline contract.
    Unrepresentable {
        /// Exact identity of the retained font bytes.
        face_sha256: [u8; 32],
        /// Actual face in the retained font.
        face_index: u32,
        /// Selected glyph index.
        glyph_id: u16,
        /// Actual required paint.
        paint: GlyphPaint,
    },
    /// A required resource was unavailable.
    MissingResource(MissingResource),
}

impl DiagnosticKind {
    /// Canonical snake-case identifier for language bindings.
    #[doc(hidden)]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Parse { .. } => "parse",
            Self::UnknownKey { .. } => "unknown_key",
            Self::IndexOutOfBounds { .. } => "index_out_of_bounds",
            Self::WrongType { .. } => "wrong_type",
            Self::Ambiguous { .. } => "ambiguous",
            Self::InvalidValue { .. } => "invalid_value",
            Self::ShapeMismatch { .. } => "shape_mismatch",
            Self::StaleReference { .. } => "stale_reference",
            Self::ReentrantOperation { .. } => "reentrant_operation",
            Self::NonConvergence { .. } => "non_convergence",
            Self::BudgetExceeded { .. } => "budget_exceeded",
            Self::LayoutConflict { .. } => "layout_conflict",
            Self::Unrepresentable { .. } => "unrepresentable",
            Self::MissingResource(_) => "missing_resource",
        }
    }
}

/// Context that is known at the actual point of a failure. Absent properties
/// are not inferred from error message text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorContext {
    frame: Option<usize>,
    operation: Option<OperationPhase>,
    panel: Option<PanelPath>,
    layer: Option<LayerSlot>,
    element: Option<ElementRef>,
    role: Option<DataRole>,
    member: Option<MemberAddress>,
    binding: Option<RawKey>,
    path: Option<PathBuf>,
    span: Option<TextSpan>,
}

impl ErrorContext {
    /// Empty context.
    pub fn new() -> Self {
        Self::default()
    }
    /// Attach the zero-based frame occurrence.
    #[must_use]
    pub fn with_frame(mut self, index: usize) -> Self {
        self.frame = Some(index);
        self
    }

    /// Zero-based frame occurrence, when known.
    pub const fn frame(&self) -> Option<usize> {
        self.frame
    }

    /// Attach a known operation phase.
    #[must_use]
    pub fn with_operation(mut self, value: OperationPhase) -> Self {
        self.operation = Some(value);
        self
    }
    /// Attach the actual selected panel address.
    #[must_use]
    pub fn with_panel(mut self, value: PanelPath) -> Self {
        self.panel = Some(value);
        self
    }
    /// Attach the actual layer slot.
    #[must_use]
    pub fn with_layer(mut self, value: LayerSlot) -> Self {
        self.layer = Some(value);
        self
    }
    /// Attach the known owning element and its structural addresses.
    #[must_use]
    pub fn with_element(mut self, value: ElementRef) -> Self {
        self.layer = value.layer_slot();
        self.panel = Some(value.panel().clone());
        self.element = Some(value);
        self
    }
    /// Attach the actual scientific input role.
    #[must_use]
    pub fn with_role(mut self, value: DataRole) -> Self {
        self.role = Some(value);
        self
    }
    /// Attach an actual original member address.
    #[must_use]
    pub fn with_member(mut self, value: MemberAddress) -> Self {
        self.member = Some(value);
        self
    }
    /// Attach an original binding field key.
    #[must_use]
    pub fn with_binding(mut self, value: RawKey) -> Self {
        self.binding = Some(value);
        self
    }
    /// Attach an actual file path.
    #[must_use]
    pub fn with_path(mut self, value: PathBuf) -> Self {
        self.path = Some(value);
        self
    }
    /// Attach a source-text span.
    #[must_use]
    pub fn with_span(mut self, value: TextSpan) -> Self {
        self.span = Some(value);
        self
    }
    /// Actual operation phase, when known.
    pub const fn operation(&self) -> Option<OperationPhase> {
        self.operation
    }
    /// Actual selected panel, when known.
    pub const fn panel(&self) -> Option<&PanelPath> {
        self.panel.as_ref()
    }
    /// Actual selected layer slot, when known.
    pub const fn layer(&self) -> Option<LayerSlot> {
        self.layer
    }
    /// Actual owning element, when known.
    pub const fn element(&self) -> Option<&ElementRef> {
        self.element.as_ref()
    }
    /// Actual scientific role, when known.
    pub const fn role(&self) -> Option<DataRole> {
        self.role
    }
    /// Actual member address, when known.
    pub const fn member(&self) -> Option<&MemberAddress> {
        self.member.as_ref()
    }
    /// Original binding field key, when known.
    pub const fn binding(&self) -> Option<&RawKey> {
        self.binding.as_ref()
    }
    /// Actual file path, when known.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    /// Actual source span, when known.
    pub const fn span(&self) -> Option<TextSpan> {
        self.span
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DiagnosticData {
    kind: DiagnosticKind,
    context: ErrorContext,
    message: String,
}

/// An immutable native diagnostic that retains its actual typed cause and
/// context independently of its human-readable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic(Arc<DiagnosticData>);

/// Report a parser's original byte range without guessing a location if it is invalid.
pub(crate) fn parse_error(
    syntax: &str,
    source: &str,
    start: usize,
    end: usize,
    message: impl Into<String>,
) -> Error {
    let span = match TextSpan::new(source, start, end) {
        Ok(span) => span,
        Err(error) => return error.with_prefix(&message.into()),
    };
    Error::Data(Diagnostic::new(
        DiagnosticKind::Parse {
            syntax: syntax.to_owned(),
            span,
        },
        message,
    ))
}

impl Diagnostic {
    /// Create a diagnostic with a known reason.
    pub fn new(kind: DiagnosticKind, message: impl Into<String>) -> Self {
        let mut context = ErrorContext::new();
        if let DiagnosticKind::Parse { span, .. } = &kind {
            context = context.with_span(*span);
        }
        Self(Arc::new(DiagnosticData {
            kind,
            context,
            message: message.into(),
        }))
    }
    /// Attach known context, retaining the original location of a syntax error.
    #[must_use]
    pub fn with_context(mut self, mut context: ErrorContext) -> Self {
        if let DiagnosticKind::Parse { span, .. } = self.kind() {
            context = context.with_span(*span);
        }
        Arc::make_mut(&mut self.0).context = context;
        self
    }
    /// Add human-readable context without replacing the typed reason.
    #[must_use]
    pub fn with_prefix(mut self, prefix: &str) -> Self {
        let data = Arc::make_mut(&mut self.0);
        data.message = format!("{prefix}: {}", data.message);
        self
    }
    pub(crate) fn map_message(mut self, transform: impl FnOnce(&str) -> String) -> Self {
        let data = Arc::make_mut(&mut self.0);
        data.message = transform(&data.message);
        self
    }

    /// Actual typed cause.
    pub fn kind(&self) -> &DiagnosticKind {
        &self.0.kind
    }
    /// Actual known failure context.
    pub fn context(&self) -> &ErrorContext {
        &self.0.context
    }
    /// Human-readable message.
    pub fn message(&self) -> &str {
        &self.0.message
    }
}

impl From<String> for Diagnostic {
    fn from(message: String) -> Self {
        Self::new(DiagnosticKind::Message, message)
    }
}
impl From<&str> for Diagnostic {
    fn from(message: &str) -> Self {
        Self::new(DiagnosticKind::Message, message)
    }
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for Diagnostic {}

/// Observable effect of a failed operation at a write or presentation boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OperationEffect {
    /// The relevant external target is known not to have changed.
    Unchanged,
    /// A stream may contain a partially written prefix.
    StreamPrefix {
        /// Number of bytes confirmed written by the writer.
        confirmed_bytes: u64,
        /// Whether additional bytes might have been written.
        may_have_more: bool,
    },
    /// A sequence stopped at a particular destination.
    SequencePartial {
        /// Successfully installed files in order, with completed suffixes.
        installed: Vec<std::path::PathBuf>,
        /// Zero-based occurrence that failed.
        failed_index: usize,
        /// Completed destination of the failed occurrence.
        failed_path: std::path::PathBuf,
    },
    /// The active pixel region may have been partially written.
    PixelTargetIndeterminate,
    /// A device may have published a subset of pages.
    DevicePartial {
        /// Number of fully completed pages.
        completed_pages: usize,
        /// The actual active page, if any.
        active_page: Option<usize>,
    },
}

/// A failure that must also report the actual externally observable effect.
#[derive(Debug, thiserror::Error)]
#[error("operation failed during {phase:?}{}: {cause}", effect.sequence_context())]
pub struct OperationFailure {
    phase: OperationPhase,
    context: ErrorContext,
    effect: OperationEffect,
    #[source]
    cause: Error,
    cleanup: Option<Error>,
}

impl OperationEffect {
    fn sequence_context(&self) -> String {
        if let OperationEffect::SequencePartial {
            installed,
            failed_index,
            failed_path,
        } = self
        {
            format!(
                " at item {} ({}), installed {installed:?}",
                failed_index + 1,
                failed_path.display()
            )
        } else {
            String::new()
        }
    }
}

impl OperationFailure {
    /// Record an actual failure and its observed effect.
    pub fn new(
        phase: OperationPhase,
        context: ErrorContext,
        effect: OperationEffect,
        cause: Error,
    ) -> Self {
        Self {
            phase,
            context,
            effect,
            cause,
            cleanup: None,
        }
    }
    /// Actual failing phase.
    pub const fn phase(&self) -> OperationPhase {
        self.phase
    }
    /// Known context of the failure.
    pub const fn context(&self) -> &ErrorContext {
        &self.context
    }
    /// Observable effect of the failed action.
    pub const fn effect(&self) -> &OperationEffect {
        &self.effect
    }
    /// The original error.
    pub const fn cause(&self) -> &Error {
        &self.cause
    }
    /// A secondary error from aborting the session, if cleanup also failed.
    pub const fn cleanup_error(&self) -> Option<&Error> {
        self.cleanup.as_ref()
    }

    pub(crate) fn record_cleanup(&mut self, error: Error) {
        self.cleanup = Some(error);
    }

    /// Consume the report without losing a secondary cleanup failure.
    pub fn into_causes(self) -> (Error, Option<Error>) {
        (self.cause, self.cleanup)
    }

    /// Consume this report and return the original error.
    pub fn into_cause(self) -> Error {
        self.cause
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formatting::TimeFormat;

    #[test]
    fn parse_diagnostic_locates_first_invalid_strftime_field() {
        for (pattern, field) in [
            ("温%%Q%F\nα+%温 next %Q", "%温"),
            ("温%%Q%F\nα+%.3Q next", "%.3Q"),
            ("温%%Q%F\nα+%#z", "%#z"),
            ("温%%Q%F\nα+%", "%"),
        ] {
            let Error::Data(diagnostic) = TimeFormat::pattern(pattern).unwrap_err() else {
                panic!("expected a data error");
            };
            let DiagnosticKind::Parse { syntax, span } = diagnostic.kind() else {
                panic!("expected a parse diagnostic: {diagnostic:?}");
            };
            assert_eq!(syntax, "strftime");
            assert_eq!((span.start(), span.line(), span.column()), (12, 2, 3));
            assert_eq!(&pattern[span.start()..span.end()], field);
            assert_eq!(diagnostic.context().span(), Some(*span));
            let outer = diagnostic
                .clone()
                .with_context(ErrorContext::new().with_operation(OperationPhase::Bind));
            assert_eq!(outer.context().operation(), Some(OperationPhase::Bind));
            assert_eq!(outer.context().span(), Some(*span));
        }
    }

    #[test]
    fn parse_error_does_not_invent_a_span_for_invalid_parser_offsets() {
        for (start, end) in [(0, 1), (2, 3), (3, 0), (0, usize::MAX)] {
            let error = parse_error("strftime", "温", start, end, "invalid directive");
            let diagnostic = error.diagnostic().unwrap();
            assert!(diagnostic.message().contains("invalid directive"));
            assert_eq!(diagnostic.context().span(), None);
        }
    }
}
