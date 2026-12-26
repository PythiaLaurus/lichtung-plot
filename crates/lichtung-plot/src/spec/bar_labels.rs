//! Declarative bar-entity value and text labels (`Bar`, `HorizontalBar`,
//! `StackedBar`, `StackedHorizontalBar`).

use crate::data::{CellValueData, CellValues, TextValues};
use crate::text::TextLayout;
use crate::{Color, Error, NumericValues, Result};

/// Default outward CSS pixel padding for labels anchored on `Edge` or `ErrorEnd`.
pub(crate) const DEFAULT_OUTSIDE_PADDING_PX: f64 = 4.0;

/// Prepared scientific value displayed by a numeric bar label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BarLabelValue {
    /// Display each prepared bar's resolved endpoint on the value axis.
    #[default]
    Endpoint,
    /// Display each prepared bar's signed segment span on the value axis.
    Segment,
}

impl BarLabelValue {
    /// Canonical lowercase serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Endpoint => "endpoint",
            Self::Segment => "segment",
        }
    }

    /// Parse a canonical lowercase value-mode spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "endpoint" => Ok(Self::Endpoint),
            "segment" => Ok(Self::Segment),
            _ => Err(Error::Data(
                format!("unknown bar label value {name:?}; expected \"endpoint\" or \"segment\"")
                    .into(),
            )),
        }
    }
}

/// Position along each prepared bar where its label is anchored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BarLabelAnchor {
    /// Anchor at the geometric midpoint of the prepared bar segment.
    Center,
    /// Anchor at the prepared bar's resolved endpoint.
    #[default]
    Edge,
    /// Anchor at the directed outer end of the bar's drawn error bar,
    /// falling back to [`BarLabelAnchor::Edge`] when no error bar is drawn.
    ErrorEnd,
}

impl BarLabelAnchor {
    /// Canonical lowercase serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Edge => "edge",
            Self::ErrorEnd => "error_end",
        }
    }

    /// Parse a canonical lowercase anchor spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "center" => Ok(Self::Center),
            "edge" => Ok(Self::Edge),
            "error_end" => Ok(Self::ErrorEnd),
            _ => Err(Error::Data(
                format!(
                    "unknown bar label anchor {name:?}; expected \"center\", \"edge\", or \"error_end\""
                )
                .into(),
            )),
        }
    }
}

/// Authored per-entity text input for bar labels, retaining original slots or keys.
#[derive(Debug, Clone)]
pub enum BarLabelText {
    /// One text entry per prepared bar entity in original entity slot order.
    Values(TextValues),
    /// Independently keyed auxiliary table matching `(facet..., position[, series])`.
    Keyed(CellValues),
}

impl BarLabelText {
    /// Construct a keyed bar-label text binding after validating text payloads.
    pub fn keyed(cells: CellValues) -> Result<Self> {
        if !matches!(cells.values(), CellValueData::Text(_)) {
            return Err(Error::Data(
                "keyed bar label text requires a CellValues table with text values".into(),
            ));
        }
        Ok(Self::Keyed(cells))
    }

    /// Borrow the flat entity text vector, if supplied.
    #[must_use]
    pub const fn get_values(&self) -> Option<&TextValues> {
        match self {
            Self::Values(values) => Some(values),
            Self::Keyed(_) => None,
        }
    }

    /// Borrow the keyed text cell table, if supplied.
    #[must_use]
    pub const fn get_keyed(&self) -> Option<&CellValues> {
        match self {
            Self::Values(_) => None,
            Self::Keyed(cells) => Some(cells),
        }
    }
}

impl From<TextValues> for BarLabelText {
    fn from(values: TextValues) -> Self {
        Self::Values(values)
    }
}

impl PartialEq for BarLabelText {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Values(a), Self::Values(b)) => {
                a.name() == b.name()
                    && a.len() == b.len()
                    && a.get_source() == b.get_source()
                    && a.iter().zip(b.iter()).all(|(x, y)| x == y)
            }
            (Self::Keyed(a), Self::Keyed(b)) => a == b,
            _ => false,
        }
    }
}

/// Per-entity CSS pixel padding input for bar labels, retaining original slots or keys.
#[derive(Debug, Clone, PartialEq)]
pub enum BarLabelPaddingValues {
    /// One CSS pixel offset per prepared bar entity in original entity slot order.
    Values(NumericValues),
    /// Independently keyed auxiliary table matching `(facet..., position[, series])`.
    Keyed(CellValues),
}

impl BarLabelPaddingValues {
    /// Construct a keyed per-entity CSS pixel padding binding.
    pub fn keyed(cells: CellValues) -> Result<Self> {
        if !matches!(cells.values(), CellValueData::Numeric(_)) {
            return Err(Error::Data(
                "keyed bar label padding requires a CellValues table with numeric CSS pixel values"
                    .into(),
            ));
        }
        Ok(Self::Keyed(cells))
    }

    /// Borrow the flat entity padding vector, if supplied.
    #[must_use]
    pub const fn get_values(&self) -> Option<&NumericValues> {
        match self {
            Self::Values(values) => Some(values),
            Self::Keyed(_) => None,
        }
    }

    /// Borrow the keyed padding cell table, if supplied.
    #[must_use]
    pub const fn get_keyed(&self) -> Option<&CellValues> {
        match self {
            Self::Values(_) => None,
            Self::Keyed(cells) => Some(cells),
        }
    }
}

impl From<NumericValues> for BarLabelPaddingValues {
    fn from(values: NumericValues) -> Self {
        Self::Values(values)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum BarLabelContent {
    Value(BarLabelValue),
    Text(BarLabelText),
}

#[derive(Debug, Clone, PartialEq)]
enum BarLabelPadding {
    Default,
    Fixed(f64),
    Values(BarLabelPaddingValues),
}

/// Attached bar-label declaration for `Bar`, `HorizontalBar`, `StackedBar`,
/// and `StackedHorizontalBar`.
///
/// The displayed quantity (`endpoint`, `segment`, or authored `text`) and the
/// geometric reference anchor (`center`, `edge`, or `error_end`) are configured
/// independently. Omitting options defaults to `endpoint` + `edge`.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct BarLabels {
    content: BarLabelContent,
    anchor: BarLabelAnchor,
    padding: BarLabelPadding,
    layout: Option<TextLayout>,
    color: Option<Color>,
    alpha: Option<f64>,
}

impl Default for BarLabels {
    fn default() -> Self {
        Self::new()
    }
}

impl BarLabels {
    /// Default bar labels: resolved endpoint value anchored at the bar edge.
    pub const fn new() -> Self {
        Self::endpoint()
    }

    /// Label each prepared bar with its resolved endpoint on the value axis.
    pub const fn endpoint() -> Self {
        Self {
            content: BarLabelContent::Value(BarLabelValue::Endpoint),
            anchor: BarLabelAnchor::Edge,
            padding: BarLabelPadding::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Label each prepared bar with its signed segment span on the value axis.
    pub const fn segment() -> Self {
        Self {
            content: BarLabelContent::Value(BarLabelValue::Segment),
            anchor: BarLabelAnchor::Edge,
            padding: BarLabelPadding::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Label each prepared bar entity with authored text aligned to real entities.
    pub fn text(values: impl Into<BarLabelText>) -> Self {
        Self {
            content: BarLabelContent::Text(values.into()),
            anchor: BarLabelAnchor::Edge,
            padding: BarLabelPadding::Default,
            layout: None,
            color: None,
            alpha: None,
        }
    }

    /// Label each prepared bar entity using a keyed auxiliary text table.
    pub fn text_keyed(cells: CellValues) -> Result<Self> {
        Ok(Self::text(BarLabelText::keyed(cells)?))
    }

    /// Select where each label is anchored relative to its prepared bar.
    pub const fn anchor(mut self, anchor: BarLabelAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Set a constant outward offset in CSS pixels from the chosen anchor.
    pub fn padding(mut self, px: f64) -> Result<Self> {
        if !px.is_finite() {
            return Err(Error::Data(
                format!("bar label padding must be a finite CSS pixel value, got {px}").into(),
            ));
        }
        self.padding = BarLabelPadding::Fixed(px);
        Ok(self)
    }

    /// Bind per-entity outward CSS pixel offsets aligned to real bar entities.
    pub fn padding_values(mut self, values: impl Into<BarLabelPaddingValues>) -> Self {
        self.padding = BarLabelPadding::Values(values.into());
        self
    }

    /// Bind per-entity outward CSS pixel offsets from a keyed auxiliary table.
    pub fn padding_keyed(mut self, cells: CellValues) -> Result<Self> {
        self.padding = BarLabelPadding::Values(BarLabelPaddingValues::keyed(cells)?);
        Ok(self)
    }

    /// Restore the default CSS pixel padding (`0` for `center`, `4` for `edge`/`error_end`).
    pub fn clear_padding(mut self) -> Self {
        self.padding = BarLabelPadding::Default;
        self
    }

    /// Set the shared [`TextLayout`] applied to bar labels before element overrides.
    pub fn layout(mut self, layout: TextLayout) -> Self {
        self.layout = Some(layout);
        self
    }

    /// Clear the explicit bar-label [`TextLayout`].
    pub fn clear_layout(mut self) -> Self {
        self.layout = None;
        self
    }

    /// Override the bar-label text color independently of bar fills.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Clear the explicit bar-label text color.
    pub const fn clear_color(mut self) -> Self {
        self.color = None;
        self
    }

    /// Override the bar-label opacity with a finite coefficient in `0..=1`.
    pub fn alpha(mut self, alpha: f64) -> Result<Self> {
        self.alpha = Some(crate::alpha::validated_alpha(alpha)?);
        Ok(self)
    }

    /// Clear the explicit bar-label opacity override.
    pub const fn clear_alpha(mut self) -> Self {
        self.alpha = None;
        self
    }

    /// Configured numeric value mode, or `None` when authored text is bound.
    #[must_use]
    pub const fn get_value(&self) -> Option<BarLabelValue> {
        match self.content {
            BarLabelContent::Value(value) => Some(value),
            BarLabelContent::Text(_) => None,
        }
    }

    /// Configured authored text binding, or `None` for numeric value labels.
    #[must_use]
    pub const fn get_text(&self) -> Option<&BarLabelText> {
        match &self.content {
            BarLabelContent::Value(_) => None,
            BarLabelContent::Text(text) => Some(text),
        }
    }

    /// Configured geometric anchor along each bar.
    #[must_use]
    pub const fn get_anchor(&self) -> BarLabelAnchor {
        self.anchor
    }

    /// Configured constant CSS pixel padding, or `None` when default or per-entity.
    #[must_use]
    pub const fn get_padding(&self) -> Option<f64> {
        match self.padding {
            BarLabelPadding::Fixed(px) => Some(px),
            BarLabelPadding::Default | BarLabelPadding::Values(_) => None,
        }
    }

    /// Configured per-entity CSS pixel padding binding, if supplied.
    #[must_use]
    pub const fn get_padding_values(&self) -> Option<&BarLabelPaddingValues> {
        match &self.padding {
            BarLabelPadding::Values(values) => Some(values),
            BarLabelPadding::Default | BarLabelPadding::Fixed(_) => None,
        }
    }

    /// Configured [`TextLayout`] override, if any.
    #[must_use]
    pub const fn get_layout(&self) -> Option<&TextLayout> {
        self.layout.as_ref()
    }

    /// Configured color override, if any.
    #[must_use]
    pub const fn get_color(&self) -> Option<Color> {
        self.color
    }

    /// Configured opacity override, if any.
    #[must_use]
    pub const fn get_alpha(&self) -> Option<f64> {
        self.alpha
    }

    pub(crate) const fn default_padding_px(&self) -> f64 {
        match self.anchor {
            BarLabelAnchor::Center => 0.0,
            BarLabelAnchor::Edge | BarLabelAnchor::ErrorEnd => DEFAULT_OUTSIDE_PADDING_PX,
        }
    }

    pub(crate) const fn has_authored_text(&self) -> bool {
        matches!(self.content, BarLabelContent::Text(_))
    }
}
