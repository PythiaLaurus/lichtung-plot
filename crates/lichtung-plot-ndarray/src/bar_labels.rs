//! Source-aware bar-label bindings for `lichtung-plot-ndarray`.

use crate::binding::{ArraySource, LabelInput, NumericInput};
use crate::capture::Capture;
use crate::data::{DataSourceRef, LabelValues, TextValues};
use crate::error::{binding, BindingResult};
use crate::input::sealed;
use crate::plots::{BarLabelAnchor, BarLabelPaddingValues, BarLabelText, BarLabelValue, BarLabels};
use crate::text::TextLayout;
use crate::{CellValues, Color};

/// Authored text vector, source column selector, or keyed cell table for [`BarLabelsSpec`].
pub trait BarLabelTextInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_bar_label_text(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelText>;
}

impl<T: LabelInput> BarLabelTextInput for T {
    fn bind_bar_label_text(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelText> {
        let values = self.bind_labels(source, reference)?;
        let text = match values {
            LabelValues::Text(text) => text,
            LabelValues::Strings(strings) => TextValues::try_from(&strings)
                .map_err(|error| binding("bar_labels.text", error.to_string()))?,
        };
        Ok(BarLabelText::Values(text))
    }
}

impl sealed::Sealed for CellValues {}
impl BarLabelTextInput for CellValues {
    fn bind_bar_label_text(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelText> {
        BarLabelText::keyed(self).map_err(|error| binding("bar_labels.text", error.to_string()))
    }
}

impl BarLabelTextInput for BarLabelText {
    fn bind_bar_label_text(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelText> {
        Ok(self)
    }
}
impl sealed::Sealed for BarLabelText {}

/// Per-entity CSS pixel padding vector, source column selector, or keyed cell table.
pub trait BarLabelPaddingInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_bar_label_padding(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelPaddingValues>;
}

impl<T: NumericInput> BarLabelPaddingInput for T {
    fn bind_bar_label_padding(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelPaddingValues> {
        let capture = Capture::existing(source, reference);
        let values = capture.bind(self, 1, |input, src| {
            input.bind_numeric(src, "bar_labels.padding")
        })?;
        Ok(BarLabelPaddingValues::Values(values))
    }
}

impl BarLabelPaddingInput for CellValues {
    fn bind_bar_label_padding(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelPaddingValues> {
        BarLabelPaddingValues::keyed(self)
            .map_err(|error| binding("bar_labels.padding", error.to_string()))
    }
}

impl BarLabelPaddingInput for BarLabelPaddingValues {
    fn bind_bar_label_padding(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabelPaddingValues> {
        Ok(self)
    }
}
impl sealed::Sealed for BarLabelPaddingValues {}

type TextBinder<'a> = Box<
    dyn FnOnce(Option<&dyn ArraySource>, Option<&DataSourceRef>) -> BindingResult<BarLabelText>
        + 'a,
>;
type PaddingBinder<'a> = Box<
    dyn FnOnce(
            Option<&dyn ArraySource>,
            Option<&DataSourceRef>,
        ) -> BindingResult<BarLabelPaddingValues>
        + 'a,
>;

enum ContentSpec<'a> {
    Value(BarLabelValue),
    Text(TextBinder<'a>),
}

enum PaddingSpec<'a> {
    Default,
    Fixed(f64),
    Values(PaddingBinder<'a>),
}

/// Source-aware builder for binding local ndarray views or source columns into [`BarLabels`].
#[must_use]
pub struct BarLabelsSpec<'a> {
    content: ContentSpec<'a>,
    anchor: BarLabelAnchor,
    padding: PaddingSpec<'a>,
    layout: Option<TextLayout>,
    color: Option<Color>,
    alpha: Option<f64>,
}

impl Default for BarLabelsSpec<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> BarLabelsSpec<'a> {
    /// Default bar labels: resolved endpoint value anchored at the bar edge.
    pub fn new() -> Self {
        Self::endpoint()
    }

    /// Label each prepared bar with its resolved endpoint value.
    pub fn endpoint() -> Self {
        Self {
            content: ContentSpec::Value(BarLabelValue::Endpoint),
            anchor: BarLabelAnchor::Edge,
            padding: PaddingSpec::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Label each prepared bar with its signed segment span.
    pub fn segment() -> Self {
        Self {
            content: ContentSpec::Value(BarLabelValue::Segment),
            anchor: BarLabelAnchor::Edge,
            padding: PaddingSpec::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Label each prepared bar entity with a local ndarray view, source column index,
    /// `TextValues`, or keyed `CellValues`.
    pub fn text(values: impl BarLabelTextInput + 'a) -> Self {
        Self {
            content: ContentSpec::Text(Box::new(move |source, reference| {
                values.bind_bar_label_text(source, reference)
            })),
            anchor: BarLabelAnchor::Edge,
            padding: PaddingSpec::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Select where each label is anchored relative to its prepared bar.
    pub const fn anchor(mut self, anchor: BarLabelAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Set a constant outward CSS pixel padding from the chosen anchor.
    pub fn padding(mut self, px: f64) -> Self {
        self.padding = PaddingSpec::Fixed(px);
        self
    }

    /// Bind per-entity outward CSS pixel padding from a local ndarray view, source column index,
    /// `NumericValues`, or keyed `CellValues`.
    pub fn padding_values(mut self, values: impl BarLabelPaddingInput + 'a) -> Self {
        self.padding = PaddingSpec::Values(Box::new(move |source, reference| {
            values.bind_bar_label_padding(source, reference)
        }));
        self
    }

    /// Set the shared [`TextLayout`] applied to bar labels.
    pub fn layout(mut self, layout: TextLayout) -> Self {
        self.layout = Some(layout);
        self
    }

    /// Override the bar-label text color.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Override the bar-label opacity with a coefficient in `0..=1`.
    pub const fn alpha(mut self, alpha: f64) -> Self {
        self.alpha = Some(alpha);
        self
    }
}

/// Native [`BarLabels`] or source-aware [`BarLabelsSpec`] input for bar adapters.
pub trait BarLabelsInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_bar_labels(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabels>;
}

impl sealed::Sealed for BarLabels {}
impl BarLabelsInput for BarLabels {
    fn bind_bar_labels(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabels> {
        Ok(self)
    }
}

impl sealed::Sealed for BarLabelsSpec<'_> {}
impl BarLabelsInput for BarLabelsSpec<'_> {
    fn bind_bar_labels(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<BarLabels> {
        let mut labels = match self.content {
            ContentSpec::Value(BarLabelValue::Endpoint) => BarLabels::endpoint(),
            ContentSpec::Value(BarLabelValue::Segment) => BarLabels::segment(),
            ContentSpec::Text(binder) => BarLabels::text(binder(source, reference)?),
        };
        labels = labels.anchor(self.anchor);
        labels = match self.padding {
            PaddingSpec::Default => labels,
            PaddingSpec::Fixed(px) => labels
                .padding(px)
                .map_err(|error| binding("bar_labels.padding", error.to_string()))?,
            PaddingSpec::Values(binder) => labels.padding_values(binder(source, reference)?),
        };
        if let Some(layout) = self.layout {
            labels = labels.layout(layout);
        }
        if let Some(color) = self.color {
            labels = labels.color(color);
        }
        if let Some(alpha) = self.alpha {
            labels = labels
                .alpha(alpha)
                .map_err(|error| binding("bar_labels.alpha", error.to_string()))?;
        }
        Ok(labels)
    }
}
