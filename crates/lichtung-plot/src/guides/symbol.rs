//! Literal keys keep their declaration order and resolve against the host at preparation.

use crate::style::{LinePattern, PointShape, StyleOverride};
use crate::theme::{OutlineTheme, PointOutlineTheme};
use crate::{Color, Error, Result};

/// One native key or an ordered overlay of keys, independent of data mappings.
///
/// Pass a [`Color`] for literal RGBA or `None` for the owning Canvas theme.
/// Set individual parts before combining them.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendSymbol(pub(crate) Vec<SymbolPart>);

// Only validated positive finite widths (including those in OutlineTheme) are stored.
impl Eq for LegendSymbol {}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SymbolPart {
    Point {
        color: Option<Color>,
        shape: Option<PointShape>,
        radius: Option<u32>,
        outline: StyleOverride<PointOutlineTheme>,
    },
    Line {
        color: Option<Color>,
        width: Option<f32>,
        pattern: Option<LinePattern>,
    },
    Fill {
        color: Option<Color>,
        outline: StyleOverride<OutlineTheme>,
    },
}

impl LegendSymbol {
    /// Primary marker with the theme's scatter radius, shape and outline.
    #[must_use]
    pub fn point(color: impl Into<Option<Color>>) -> Self {
        Self(vec![SymbolPart::Point {
            color: color.into(),
            shape: None,
            radius: None,
            outline: StyleOverride::Inherited,
        }])
    }

    /// Series line with the theme's width and pattern.
    #[must_use]
    pub fn line(color: impl Into<Option<Color>>) -> Self {
        Self(vec![SymbolPart::Line {
            color: color.into(),
            width: None,
            pattern: None,
        }])
    }

    /// A literal RGBA swatch without an outline, or the theme's bar body for `None`.
    #[must_use]
    pub fn fill(color: impl Into<Option<Color>>) -> Self {
        let color = color.into();
        Self(vec![SymbolPart::Fill {
            color,
            outline: if color.is_some() {
                StyleOverride::Disabled
            } else {
                StyleOverride::Inherited
            },
        }])
    }

    /// Overlay a nonempty sequence at one key center, back to front.
    /// Nested overlays flatten in order, retaining repeats and transparent parts.
    pub fn combine(parts: impl IntoIterator<Item = Self>) -> Result<Self> {
        let flat = crate::data::source::collect_source(
            parts.into_iter().flat_map(|symbol| symbol.0).map(Ok),
        )?;
        if flat.is_empty() {
            return Err(Error::Data(
                "a combined legend key needs at least one part".into(),
            ));
        }
        Ok(Self(flat))
    }

    /// Select a native circle or upward triangle on one point.
    pub fn shape(mut self, shape: PointShape) -> Result<Self> {
        let [SymbolPart::Point { shape: target, .. }] = self.0.as_mut_slice() else {
            return Err(Error::Data("shape requires a single legend point".into()));
        };
        check_shape(&shape)?;
        *target = Some(shape);
        Ok(self)
    }

    /// Set one point's positive integral radius in CSS pixels.
    pub fn radius(mut self, radius: u32) -> Result<Self> {
        let [SymbolPart::Point { radius: target, .. }] = self.0.as_mut_slice() else {
            return Err(Error::Data("radius requires a single legend point".into()));
        };
        if radius == 0 {
            return Err(Error::Data("legend point radius must be positive".into()));
        }
        *target = Some(radius);
        Ok(self)
    }

    /// Set one point's radius-relative outline, or disable it with `StyleOverride::Disabled`.
    pub fn point_outline(
        mut self,
        outline: impl Into<StyleOverride<PointOutlineTheme>>,
    ) -> Result<Self> {
        let [SymbolPart::Point {
            outline: target, ..
        }] = self.0.as_mut_slice()
        else {
            return Err(Error::Data(
                "point_outline requires a single legend point".into(),
            ));
        };
        *target = outline.into();
        Ok(self)
    }

    /// Set one line's positive finite width in CSS pixels.
    pub fn width(mut self, width: f32) -> Result<Self> {
        let [SymbolPart::Line { width: target, .. }] = self.0.as_mut_slice() else {
            return Err(Error::Data("width requires a single legend line".into()));
        };
        if !(width.is_finite() && width > 0.) {
            return Err(Error::Data(
                "legend line width must be finite and positive".into(),
            ));
        }
        *target = Some(width);
        Ok(self)
    }

    /// Set one line's dash pattern. Native series lines have unpainted gaps.
    pub fn pattern(mut self, pattern: LinePattern) -> Result<Self> {
        let [SymbolPart::Line {
            pattern: target, ..
        }] = self.0.as_mut_slice()
        else {
            return Err(Error::Data("pattern requires a single legend line".into()));
        };
        check_pattern(&pattern)?;
        *target = Some(pattern);
        Ok(self)
    }

    /// Set one fill's independent solid outline, or disable it with `StyleOverride::Disabled`.
    pub fn fill_outline(mut self, outline: impl Into<StyleOverride<OutlineTheme>>) -> Result<Self> {
        let [SymbolPart::Fill {
            outline: target, ..
        }] = self.0.as_mut_slice()
        else {
            return Err(Error::Data(
                "fill_outline requires a single legend fill".into(),
            ));
        };
        *target = outline.into();
        Ok(self)
    }
}

pub(crate) fn check_shape(shape: &PointShape) -> Result<()> {
    if matches!(shape, PointShape::Path(_)) {
        return Err(Error::Data(
            "legend points do not support path markers".into(),
        ));
    }
    Ok(())
}

pub(crate) fn check_pattern(pattern: &LinePattern) -> Result<()> {
    if pattern.get_gap_paint().is_some() {
        return Err(Error::Data(
            "legend lines do not support a separate gap paint".into(),
        ));
    }
    Ok(())
}
