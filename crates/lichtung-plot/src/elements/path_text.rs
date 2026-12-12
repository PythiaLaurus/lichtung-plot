//! Explicit, non-painting guides for rigid path labels.

use super::{Element, ElementKind, ElementSnapshot, GuideRangeEffect, Path2D};
use crate::coordinates::Transform2D;
use crate::{Error, Result, Text};

/// Which point of the selected advance meets the anchor station.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PathAlign {
    /// First pen position; defaults to the start of the part.
    #[default]
    Start,
    /// Advance midpoint; defaults to halfway along the part.
    Center,
    /// Final pen position; defaults to the end of the part.
    End,
}

/// Distance along the directed, offset baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathStation {
    /// CSS pixels from the start of the part.
    Px(f64),
    /// Fraction of the part's length, from zero to one.
    Fraction(f64),
}

impl From<f64> for PathStation {
    fn from(value: f64) -> Self {
        Self::Px(value)
    }
}

/// Original path and placement instructions, before page projection.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathTextGuide {
    /// Explicit carrier, never painted or trained by the label.
    pub path: Path2D,
    /// Anchor on the advance.
    pub align: PathAlign,
    /// Explicit anchor station, if supplied.
    pub at: Option<PathStation>,
    /// Original zero-based contour.
    pub part: usize,
    /// Travel from the original end.
    pub reverse: bool,
    /// Signed CSS pixels to the left of travel.
    pub normal_offset: f64,
    /// Read rightwards when the middle tangent points left.
    pub upright: bool,
}

/// Typed builder for [`Element::pathtext`]. Pass directly to [`crate::Plot::add`]
/// or convert to [`Element`] to use general element operations.
#[derive(Debug, Clone)]
#[must_use]
pub struct PathText {
    guide: PathTextGuide,
    text: Text,
    transform: Option<Transform2D>,
}

impl Element {
    /// Place one shaped cluster or indivisible inline box on an affine path.
    /// The default is start alignment on the first contour. Multiple independent
    /// clusters and multiline labels require separate declarations.
    pub fn pathtext(path: Path2D, text: impl Into<Text>) -> PathText {
        PathText {
            guide: PathTextGuide {
                path,
                ..Default::default()
            },
            text: text.into(),
            transform: None,
        }
    }
}

impl PathText {
    /// Set the guide frame. By default the element inherits its layer's frame.
    pub fn transform(mut self, transform: Transform2D) -> Self {
        self.transform = Some(transform);
        self
    }

    /// Select the point of the advance to align.
    pub fn align(mut self, align: PathAlign) -> Self {
        self.guide.align = align;
        self
    }

    /// Anchor at a CSS pixel distance or [`PathStation::Fraction`].
    pub fn at(mut self, station: impl Into<PathStation>) -> Result<Self> {
        let station = station.into();
        match station {
            PathStation::Px(s) if s.is_finite() && s >= 0. => (),
            PathStation::Fraction(f) if (0. ..=1.).contains(&f) => (),
            _ => {
                return Err(Error::Data(
                    "pathtext at requires finite nonnegative pixels or a fraction in [0, 1]".into(),
                ))
            }
        }
        self.guide.at = Some(station);
        Ok(self)
    }

    /// Select the original zero-based contour, before reversing.
    pub fn part(mut self, part: usize) -> Self {
        self.guide.part = part;
        self
    }

    /// Reverse travel before applying the offset, preserving source order.
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.guide.reverse = reverse;
        self
    }

    /// Shift the baseline towards the left of travel in CSS pixels.
    pub fn normal_offset(mut self, distance: f64) -> Result<Self> {
        if !distance.is_finite() {
            return Err(Error::Data("pathtext normal_offset must be finite".into()));
        }
        self.guide.normal_offset = distance;
        Ok(self)
    }

    /// Flip reading direction for a leftward tangent without changing sides.
    pub fn upright(mut self, upright: bool) -> Self {
        self.guide.upright = upright;
        self
    }
}

impl From<PathText> for Element {
    fn from(value: PathText) -> Self {
        let mut element = Self::new(ElementKind::PathText {
            text: value.text,
            guide: Box::new(value.guide),
        })
        .range_effect(GuideRangeEffect::Exclude);
        element.transform = value.transform;
        element
    }
}

impl From<PathText> for ElementSnapshot {
    fn from(value: PathText) -> Self {
        Element::from(value).into()
    }
}
