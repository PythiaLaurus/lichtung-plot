//! Explicit, non-painting guides for rigid path labels.

use super::{Element, ElementKind, ElementSnapshot, GuideRangeEffect, Path2D};
use crate::coordinates::Transform2D;
use crate::text::{PathAlign, PathStation};
use crate::{Error, Result, Text};

/// Original path and placement instructions, before page projection.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathTextGuide {
    /// Explicit carrier, never painted or trained by the label.
    pub path: Path2D,
    /// Anchor on the advance.
    pub align: PathAlign,
    /// Explicit anchor station, if supplied.
    pub at: Option<PathStation>,
    /// Zero-based continuous part in source order.
    pub part: usize,
    /// Restrict the projected centerline to the panel before selecting a part.
    pub visible_only: bool,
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
    /// Place a single shaped line of clusters and inline boxes on a projected path.
    /// The guide is measured in page CSS pixels, including on smooth portions
    /// of built-in primary scales. Axis breaks and invalid scale inputs
    /// split the guide. Selecting an unbounded part fails placement.
    /// The default is start alignment on the first continuous part.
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

    /// Select a continuous part after domain, break and optional viewport cuts.
    /// Counting starts at zero and includes parts with unbounded ends.
    pub fn part(mut self, part: usize) -> Self {
        self.guide.part = part;
        self
    }

    /// Measure only continuous portions of the centerline inside the panel.
    /// This precedes part selection, reversal and normal offset. By default
    /// measure the full projectable part and clip ink only after placement.
    pub fn visible_only(mut self, visible: bool) -> Self {
        self.guide.visible_only = visible;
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
