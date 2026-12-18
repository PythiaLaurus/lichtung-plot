//! Optional measured background, distinct from glyph and rule outlines.

use super::{layout::Finite, TextLayout};
use crate::{
    layout::Insets,
    style::{Paint, Stroke, StyleOverride},
    Error, Result,
};

/// Corner treatment of a text block's background path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFrameShape {
    /// Right angles.
    #[default]
    Square,
    /// A fixed radius, capped at half the shorter measured side.
    Round,
    /// Half the shorter measured side.
    Pill,
}

/// Background of one whole text block. Omitted paint and spacing inherit
/// from the host's [`crate::theme::TextFrameTheme`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFrame {
    shape: TextFrameShape,
    radius: Option<Finite>,
    padding: Option<Insets>,
    fill: StyleOverride<Paint>,
    stroke: StyleOverride<Stroke>,
}

impl TextFrame {
    /// Square corners, with inherited spacing and paints.
    #[must_use]
    pub fn square() -> Self {
        Self::default()
    }

    /// Rounded corners, with a finite nonnegative CSS pixel radius.
    pub fn round(radius_px: f64) -> Result<Self> {
        if !radius_px.is_finite() || radius_px < 0. {
            return Err(Error::Data(
                "text frame radius must be finite and nonnegative".into(),
            ));
        }
        Ok(Self {
            shape: TextFrameShape::Round,
            radius: Some(Finite::new(radius_px)?),
            ..Self::default()
        })
    }

    /// Semicircular ends determined by the measured padded path.
    #[must_use]
    pub fn pill() -> Self {
        Self {
            shape: TextFrameShape::Pill,
            ..Self::default()
        }
    }

    /// Replace the four inner edges (local em or CSS pixels).
    #[must_use]
    pub fn padding(mut self, value: Insets) -> Self {
        self.padding = Some(value);
        self
    }

    /// Replace, disable or inherit the background paint.
    #[must_use]
    pub fn fill(mut self, value: impl Into<StyleOverride<Paint>>) -> Self {
        self.fill = value.into();
        self
    }

    /// Replace, disable or inherit the centered border stroke.
    #[must_use]
    pub fn stroke(mut self, value: impl Into<StyleOverride<Stroke>>) -> Self {
        self.stroke = value.into();
        self
    }

    /// Declared corner treatment.
    pub const fn get_shape(&self) -> TextFrameShape {
        self.shape
    }
    /// Authored radius before clamping, only for round corners.
    pub fn get_radius_px(&self) -> Option<f64> {
        self.radius.map(Finite::get)
    }
    /// Explicit edges, including an explicitly empty inset.
    pub const fn get_padding(&self) -> Option<&Insets> {
        self.padding.as_ref()
    }
    /// Declared fill directive.
    pub const fn get_fill(&self) -> &StyleOverride<Paint> {
        &self.fill
    }
    /// Declared border directive.
    pub const fn get_stroke(&self) -> &StyleOverride<Stroke> {
        &self.stroke
    }
}

// A tile paint can contain an Element, which itself can hold arbitrary
// text. Check Send + Sync at this shared declaration boundary rather
// than expanding that cycle through every owner's auto-trait proof.
#[derive(Clone)]
pub(super) struct SharedFrame(
    std::sync::Arc<dyn std::borrow::Borrow<TextFrame> + Send + Sync + std::panic::RefUnwindSafe>,
);

impl std::ops::Deref for SharedFrame {
    type Target = TextFrame;
    fn deref(&self) -> &TextFrame {
        self.0.as_ref().borrow()
    }
}

impl std::fmt::Debug for SharedFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl PartialEq for SharedFrame {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl Eq for SharedFrame {}

impl TextLayout {
    /// Frame the whole measured block.
    #[must_use]
    pub fn frame(mut self, frame: TextFrame) -> Self {
        self.edit_instructions().frame = Some(SharedFrame(std::sync::Arc::new(frame)));
        self
    }

    /// Borrow the authored frame, if enabled.
    pub fn get_frame(&self) -> Option<&TextFrame> {
        self.instructions().frame.as_deref()
    }

    /// Remove the background, retaining other layout instructions.
    #[must_use]
    pub fn clear_frame(mut self) -> Self {
        if self.get_frame().is_some() {
            self.edit_instructions().frame = None;
            if self.instructions() == &super::TextInstructions::default() {
                self.instructions = None;
            }
        }
        self
    }
}
