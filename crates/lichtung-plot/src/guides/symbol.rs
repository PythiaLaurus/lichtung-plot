//! Literal keys keep their declaration order and resolve against the host at preparation.

use crate::composition::{ImageAsset, ObjectFit, ObjectPosition};
use crate::style::{LinePattern, PointShape, StyleOverride};
use crate::theme::{OutlineTheme, PointOutlineTheme};
use crate::{Color, Error, Result};

/// Target key box for an image [`LegendSymbol`] part.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum KeySize {
    /// Use the owning theme's native legend key box.
    #[default]
    Native,
    /// Use the image's complete intrinsic CSS width and height.
    Intrinsic,
    /// Use explicit positive finite CSS-pixel width and height.
    Explicit {
        /// Key box width in CSS pixels.
        width: f64,
        /// Key box height in CSS pixels.
        height: f64,
    },
}

impl KeySize {
    /// Use the owning theme's native legend key box.
    #[must_use]
    pub const fn native() -> Self {
        Self::Native
    }

    /// Use the image's complete intrinsic CSS width and height.
    #[must_use]
    pub const fn intrinsic() -> Self {
        Self::Intrinsic
    }

    /// Use explicit positive finite CSS-pixel width and height.
    pub fn explicit(width: f64, height: f64) -> Result<Self> {
        validate_key_size(width, height)?;
        Ok(Self::Explicit { width, height })
    }

    /// Alias for [`Self::explicit`], emphasizing CSS pixels.
    pub fn css(width: f64, height: f64) -> Result<Self> {
        Self::explicit(width, height)
    }
}

impl From<(f64, f64)> for KeySize {
    fn from((width, height): (f64, f64)) -> Self {
        Self::Explicit { width, height }
    }
}

fn validate_key_size(width: f64, height: f64) -> Result<()> {
    if ![width, height]
        .into_iter()
        .all(|value| value.is_finite() && value > 0.)
    {
        return Err(Error::Data(
            "legend image key_size dimensions must be finite and positive".into(),
        ));
    }
    Ok(())
}

/// One native key or an ordered overlay of keys, independent of data mappings.
///
/// Pass a [`Color`] for literal RGBA or `None` for the owning Canvas theme.
/// Set individual parts before combining them.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendSymbol(pub(crate) Vec<SymbolPart>);

// Only validated positive finite widths (including those in OutlineTheme) are stored.
impl Eq for LegendSymbol {}

#[derive(Debug, Clone)]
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
    Image {
        asset: ImageAsset,
        fit: ObjectFit,
        position: ObjectPosition,
        key_size: KeySize,
    },
}

impl PartialEq for SymbolPart {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Point {
                    color: ac,
                    shape: ash,
                    radius: ar,
                    outline: ao,
                },
                Self::Point {
                    color: bc,
                    shape: bsh,
                    radius: br,
                    outline: bo,
                },
            ) => ac == bc && ash == bsh && ar == br && ao == bo,
            (
                Self::Line {
                    color: ac,
                    width: aw,
                    pattern: ap,
                },
                Self::Line {
                    color: bc,
                    width: bw,
                    pattern: bp,
                },
            ) => ac == bc && aw.map(f32::to_bits) == bw.map(f32::to_bits) && ap == bp,
            (
                Self::Fill {
                    color: ac,
                    outline: ao,
                },
                Self::Fill {
                    color: bc,
                    outline: bo,
                },
            ) => ac == bc && ao == bo,
            (
                Self::Image {
                    asset: aa,
                    fit: af,
                    position: ap,
                    key_size: ak,
                },
                Self::Image {
                    asset: ba,
                    fit: bf,
                    position: bp,
                    key_size: bk,
                },
            ) => aa.same_asset(ba) && af == bf && ap == bp && key_size_eq(ak, bk),
            _ => false,
        }
    }
}

impl Eq for SymbolPart {}

pub(crate) fn key_size_eq(left: &KeySize, right: &KeySize) -> bool {
    match (*left, *right) {
        (KeySize::Native, KeySize::Native) | (KeySize::Intrinsic, KeySize::Intrinsic) => true,
        (
            KeySize::Explicit {
                width: lw,
                height: lh,
            },
            KeySize::Explicit {
                width: rw,
                height: rh,
            },
        ) => lw.to_bits() == rw.to_bits() && lh.to_bits() == rh.to_bits(),
        _ => false,
    }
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

    /// One image key, fitted into its target key box.
    ///
    /// The default [`KeySize::Native`] target is the native legend key box,
    /// fit is `ObjectFit::Contain`, and position is centered. The image is
    /// clipped to the key box; explicit or intrinsic boxes larger than the
    /// native box reserve their actual space during legend layout.
    #[must_use]
    pub fn image(asset: impl Into<ImageAsset>) -> Self {
        Self(vec![SymbolPart::Image {
            asset: asset.into(),
            fit: ObjectFit::Contain,
            position: ObjectPosition::center(),
            key_size: KeySize::Native,
        }])
    }

    /// Set one image key's object-fit policy.
    pub fn fit(mut self, fit: ObjectFit) -> Result<Self> {
        let [SymbolPart::Image { fit: target, .. }] = self.0.as_mut_slice() else {
            return Err(Error::Data("fit requires a single legend image".into()));
        };
        *target = fit;
        Ok(self)
    }

    /// Set one image key's alignment inside its target key box.
    pub fn position(mut self, position: ObjectPosition) -> Result<Self> {
        let [SymbolPart::Image {
            position: target, ..
        }] = self.0.as_mut_slice()
        else {
            return Err(Error::Data(
                "position requires a single legend image".into(),
            ));
        };
        *target = position;
        Ok(self)
    }

    /// Set one image key's target box: native, explicit CSS pixels or intrinsic.
    pub fn key_size(mut self, size: impl Into<KeySize>) -> Result<Self> {
        let size = size.into();
        let [SymbolPart::Image {
            asset,
            key_size: target,
            ..
        }] = self.0.as_mut_slice()
        else {
            return Err(Error::Data(
                "key_size requires a single legend image".into(),
            ));
        };
        match &size {
            KeySize::Native => {}
            KeySize::Intrinsic => {
                if asset.complete_intrinsic_size().is_none() {
                    return Err(Error::Data(
                        "intrinsic legend image key_size requires an image with intrinsic CSS width and height".into(),
                    ));
                }
            }
            KeySize::Explicit { width, height } => validate_key_size(*width, *height)?,
        }
        *target = size;
        Ok(self)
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
