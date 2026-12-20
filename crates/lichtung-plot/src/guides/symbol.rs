//! Literal keys keep their declaration order and resolve against the host at preparation.

use std::fmt;
use std::sync::Arc;

use crate::composition::{ImageAsset, ObjectFit, ObjectPosition};
use crate::data::InstanceId;
use crate::style::{LinePattern, PointShape, StyleOverride};
use crate::theme::{OutlineTheme, PointOutlineTheme};
use crate::{Color, Element, Error, Result};

/// Target key box for an image or callback-built legend key part.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum KeySize {
    /// Use the owning theme's native legend key box.
    #[default]
    Native,
    /// Use complete intrinsic CSS width and height from the image or local element.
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
    /// Use explicit positive finite CSS-pixel width and height.
    pub fn explicit(width: f64, height: f64) -> Result<Self> {
        validate_key_size(width, height)?;
        Ok(Self::Explicit { width, height })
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

/// Shared key-box controls for image and callback-built parts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeySpec {
    pub(crate) fit: ObjectFit,
    pub(crate) position: ObjectPosition,
    pub(crate) key_size: KeySize,
}

impl KeySpec {
    pub(crate) fn new() -> Self {
        Self {
            fit: ObjectFit::Contain,
            position: ObjectPosition::center(),
            key_size: KeySize::Native,
        }
    }
}

/// One image symbol part; shared by declaration and resolution.
#[derive(Debug, Clone)]
pub(crate) struct ImagePart {
    // Decoded before binding inventory is complete. Clones in the native
    // declaration share exactly one adoption of the selected image.
    input: Arc<std::sync::OnceLock<ImageInput>>,
    pub(crate) key: KeySpec,
}

#[derive(Debug)]
pub(crate) struct ImageInput {
    pub(crate) asset: ImageAsset,
    pub(crate) origin: Option<crate::data::DataSourceInfo>,
}

impl ImagePart {
    pub(crate) fn pending(key: KeySpec) -> Self {
        Self {
            input: Arc::default(),
            key,
        }
    }

    pub(crate) fn supply(&self, input: ImageInput) -> Result<()> {
        Self::validate_size(self.key.key_size, &input.asset)?;
        self.input
            .set(input)
            .map_err(|_| Error::Data("legend image already supplied".into()))
    }

    pub(crate) fn input(&self) -> Result<&ImageInput> {
        self.input
            .get()
            .ok_or_else(|| Error::Data("unresolved legend image".into()))
    }

    fn validate_size(size: KeySize, asset: &ImageAsset) -> Result<()> {
        if matches!(size, KeySize::Intrinsic) && asset.complete_intrinsic_size().is_none() {
            return Err(Error::Data("intrinsic legend image key_size requires an image with intrinsic CSS width and height".into()));
        }
        Ok(())
    }

    pub(crate) fn apply_key(&mut self, key: KeySpec) -> Result<()> {
        Self::validate_size(key.key_size, &self.input()?.asset)?;
        self.key = key;
        Ok(())
    }
}

impl PartialEq for ImagePart {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && (Arc::ptr_eq(&self.input, &other.input)
                || self
                    .input
                    .get()
                    .zip(other.input.get())
                    .is_some_and(|(a, b)| a.asset.same_asset(&b.asset)))
    }
}

type BuildFn = dyn Fn() -> Result<Element> + Send + Sync + 'static;

/// Opaque callback backing one LegendSymbol::build declaration.
#[derive(Clone)]
pub(crate) struct BuildCallback {
    func: Option<Arc<BuildFn>>,
    identity: InstanceId,
}

impl BuildCallback {
    fn new(func: impl Fn() -> Result<Element> + Send + Sync + 'static) -> Self {
        let func: Arc<BuildFn> = Arc::new(func);
        Self {
            func: Some(func),
            identity: InstanceId::new(),
        }
    }

    pub(crate) fn call(&self) -> Result<Element> {
        let func = self.func.as_ref().ok_or_else(|| {
            Error::Render("detached legend build callback cannot be invoked".into())
        })?;
        (func)()
    }

    pub(crate) fn identity(&self) -> &InstanceId {
        &self.identity
    }

    pub(crate) fn detached(&self) -> Self {
        Self {
            func: None,
            identity: self.identity.clone(),
        }
    }
}

impl PartialEq for BuildCallback {
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity
    }
}
impl Eq for BuildCallback {}

impl fmt::Debug for BuildCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BuildCallback(<fn>)")
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BuildPart {
    pub(crate) callback: BuildCallback,
    pub(crate) key: KeySpec,
}

impl PartialEq for BuildPart {
    fn eq(&self, other: &Self) -> bool {
        self.callback == other.callback && self.key == other.key
    }
}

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
    Image(ImagePart),
    Build(BuildPart),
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
        Self(vec![SymbolPart::Image(ImagePart {
            input: Arc::new(std::sync::OnceLock::from(ImageInput {
                asset: asset.into(),
                origin: None,
            })),
            key: KeySpec::new(),
        })])
    }

    /// One callback-built local key, evaluated once per declaration identity per operation.
    ///
    /// The returned local Element is retained only for that operation and prepared
    /// anew for each effective theme. The callback runs before measurement with no
    /// backend or mutable scene reference and must return a standalone local Element.
    /// Returned text, markers, custom callbacks, frozen fragments, host-bound
    /// elements and data-bound or non-local geometry are rejected explicitly.
    #[must_use]
    pub fn build(callback: impl Fn() -> Result<Element> + Send + Sync + 'static) -> Self {
        Self(vec![SymbolPart::Build(BuildPart {
            callback: BuildCallback::new(callback),
            key: KeySpec::new(),
        })])
    }

    fn single_key(&mut self, operation: &str) -> Result<&mut KeySpec> {
        let [part] = self.0.as_mut_slice() else {
            return Err(Error::Data(
                format!("{operation} requires a single legend image or callback key").into(),
            ));
        };
        match part {
            SymbolPart::Image(image) => Ok(&mut image.key),
            SymbolPart::Build(build) => Ok(&mut build.key),
            _ => Err(Error::Data(
                format!("{operation} requires a single legend image or callback key").into(),
            )),
        }
    }

    /// Set one image or callback key's object-fit policy.
    pub fn fit(mut self, fit: ObjectFit) -> Result<Self> {
        self.single_key("fit")?.fit = fit;
        Ok(self)
    }

    /// Set one image or callback key's alignment inside its target key box.
    pub fn position(mut self, position: ObjectPosition) -> Result<Self> {
        self.single_key("position")?.position = position;
        Ok(self)
    }

    /// Set one image or callback key's target box: native, explicit CSS pixels or intrinsic.
    pub fn key_size(mut self, size: impl Into<KeySize>) -> Result<Self> {
        let size = size.into();
        if let KeySize::Explicit { width, height } = size {
            validate_key_size(width, height)?;
        }
        let [part] = self.0.as_mut_slice() else {
            return Err(Error::Data(
                "key_size requires a single legend image or callback key".into(),
            ));
        };
        let key = match part {
            SymbolPart::Image(image) => {
                ImagePart::validate_size(size, &image.input()?.asset)?;
                &mut image.key
            }
            SymbolPart::Build(build) => &mut build.key,
            _ => {
                return Err(Error::Data(
                    "key_size requires a single legend image or callback key".into(),
                ))
            }
        };
        key.key_size = size;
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

    /// Select a native circle, square, diamond, or upward/downward triangle on one point.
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
