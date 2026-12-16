//! Authored rectangular frames for free Canvas panels.

use std::sync::Arc;

use super::PanelPath;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayoutRectKind {
    Fraction,
    Pixels,
}

fn normalize_zero(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// An authored free-panel rectangle relative to its parent content box.
///
/// Fractional rectangles express `(left, top, width, height)` as shares of the
/// parent content span in `[0, 1]`. Pixel rectangles express fixed offsets and
/// positive extents in CSS pixels from the parent content box's top-left origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    kind: LayoutRectKind,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl LayoutRect {
    /// Construct a fractional rectangle within the parent content box (`[0, 1]`).
    pub fn fraction(left: f64, top: f64, width: f64, height: f64) -> Result<Self> {
        if ![left, top, width, height].into_iter().all(f64::is_finite) {
            return Err(Error::Data(
                "LayoutRect::fraction coordinates must be finite".into(),
            ));
        }
        let left = normalize_zero(left);
        let top = normalize_zero(top);
        let width = normalize_zero(width);
        let height = normalize_zero(height);
        if width <= 0.0 || height <= 0.0 {
            return Err(Error::Data(
                "LayoutRect::fraction width and height must be positive".into(),
            ));
        }
        if left < 0.0
            || top < 0.0
            || left >= 1.0
            || top >= 1.0
            || left + width > 1.0
            || top + height > 1.0
        {
            return Err(Error::Data(
                "LayoutRect::fraction must lie within [0, 1] along both parent content axes".into(),
            ));
        }
        Ok(Self {
            kind: LayoutRectKind::Fraction,
            left,
            top,
            width,
            height,
        })
    }

    /// Construct a fixed CSS-pixel rectangle from the parent content box's top-left origin.
    pub fn pixels(left: f64, top: f64, width: f64, height: f64) -> Result<Self> {
        if ![left, top, width, height, left + width, top + height]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(Error::Data(
                "LayoutRect::pixels coordinates must be finite".into(),
            ));
        }
        let left = normalize_zero(left);
        let top = normalize_zero(top);
        let width = normalize_zero(width);
        let height = normalize_zero(height);
        if width <= 0.0 || height <= 0.0 {
            return Err(Error::Data(
                "LayoutRect::pixels width and height must be positive".into(),
            ));
        }
        if left < 0.0 || top < 0.0 {
            return Err(Error::Data(
                "LayoutRect::pixels left and top must be nonnegative within the parent content box"
                    .into(),
            ));
        }
        Ok(Self {
            kind: LayoutRectKind::Pixels,
            left,
            top,
            width,
            height,
        })
    }

    /// Left coordinate in fractions or CSS pixels.
    #[must_use]
    pub const fn left(self) -> f64 {
        self.left
    }

    /// Top coordinate in fractions or CSS pixels.
    #[must_use]
    pub const fn top(self) -> f64 {
        self.top
    }

    /// Width extent in fractions or CSS pixels.
    #[must_use]
    pub const fn width(self) -> f64 {
        self.width
    }

    /// Height extent in fractions or CSS pixels.
    #[must_use]
    pub const fn height(self) -> f64 {
        self.height
    }

    /// Whether this rectangle is expressed as fractions of the parent content box.
    #[must_use]
    pub const fn is_fraction(self) -> bool {
        matches!(self.kind, LayoutRectKind::Fraction)
    }

    /// Whether this rectangle is expressed in CSS pixels from the parent content origin.
    #[must_use]
    pub const fn is_pixels(self) -> bool {
        matches!(self.kind, LayoutRectKind::Pixels)
    }

    pub(crate) const fn kind(self) -> LayoutRectKind {
        self.kind
    }

    pub(crate) const fn bits(self) -> [u64; 5] {
        [
            self.kind as u64,
            self.left.to_bits(),
            self.top.to_bits(),
            self.width.to_bits(),
            self.height.to_bits(),
        ]
    }
}

impl From<&LayoutRect> for LayoutRect {
    fn from(value: &LayoutRect) -> Self {
        *value
    }
}

impl TryFrom<(f64, f64, f64, f64)> for LayoutRect {
    type Error = Error;

    fn try_from((left, top, width, height): (f64, f64, f64, f64)) -> Result<Self> {
        Self::fraction(left, top, width, height)
    }
}

/// Placement target for a free Canvas panel: a [`LayoutRect`] alone or paired
/// with a panel name unique within its Canvas level.
#[derive(Debug, Clone, PartialEq)]
pub struct FreePanelTarget {
    name: Option<String>,
    rect: LayoutRect,
}

impl FreePanelTarget {
    /// Construct an unnamed free-panel target.
    #[must_use]
    pub const fn new(rect: LayoutRect) -> Self {
        Self { name: None, rect }
    }

    /// Construct a named free-panel target.
    pub fn named(name: impl AsRef<str>, rect: LayoutRect) -> Result<Self> {
        let name = name.as_ref();
        if name.is_empty() {
            return Err(Error::Data("Canvas panel name must not be empty".into()));
        }
        Ok(Self {
            name: Some(crate::data::source::copy_source_string(name)?),
            rect,
        })
    }

    /// The optional authored panel name.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The declared free-panel rectangle.
    #[must_use]
    pub const fn rect(&self) -> LayoutRect {
        self.rect
    }

    pub(crate) fn into_parts(self) -> (Option<String>, LayoutRect) {
        (self.name, self.rect)
    }
}

impl From<LayoutRect> for FreePanelTarget {
    fn from(rect: LayoutRect) -> Self {
        Self::new(rect)
    }
}

impl From<&LayoutRect> for FreePanelTarget {
    fn from(rect: &LayoutRect) -> Self {
        Self::new(*rect)
    }
}

impl TryFrom<(f64, f64, f64, f64)> for FreePanelTarget {
    type Error = Error;

    fn try_from(value: (f64, f64, f64, f64)) -> Result<Self> {
        Ok(Self::new(LayoutRect::try_from(value)?))
    }
}

impl<S, R> TryFrom<(S, R)> for FreePanelTarget
where
    S: AsRef<str>,
    R: TryInto<LayoutRect>,
    R::Error: Into<Error>,
{
    type Error = Error;

    fn try_from((name, rect): (S, R)) -> Result<Self> {
        let rect = rect.try_into().map_err(Into::into)?;
        Self::named(name, rect)
    }
}

/// One declared free item in a Canvas, retaining its stable canonical path,
/// optional unique name, and declared [`LayoutRect`] when it was registered
/// with one.
#[derive(Debug, Clone, PartialEq)]
pub struct FreePanel {
    path: PanelPath,
    name: Option<Arc<str>>,
    rect: Option<LayoutRect>,
}

impl FreePanel {
    pub(crate) fn new(path: PanelPath, name: Option<Arc<str>>, rect: Option<LayoutRect>) -> Self {
        Self { path, name, rect }
    }

    /// Stable canonical path of this free panel.
    #[must_use]
    pub fn path(&self) -> &PanelPath {
        &self.path
    }

    /// Optional authored name, unique within its Canvas level.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Declared [`LayoutRect`] relative to the parent content box, if this
    /// free item was registered through [`LayoutRect`].
    #[must_use]
    pub const fn rect(&self) -> Option<LayoutRect> {
        self.rect
    }
}
