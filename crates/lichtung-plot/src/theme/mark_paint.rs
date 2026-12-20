//! Validated compound paints, independent of backend geometry and operation state.

use crate::render::backend::{FillStyle, LineStyle, PointOutline, PointStyle};
use crate::style::LinePattern;
use crate::{style::PointShape, Error, Result};

use super::{color_from_rgb, Color, RelativeSpacing};

fn validate_width(width: f32) -> Result<()> {
    if width.is_finite() && width > 0.0 {
        Ok(())
    } else {
        Err(Error::Data(
            "present stroke width must be finite and positive CSS pixels".into(),
        ))
    }
}

// Solid outlines and solid bracket strokes share scalar validation, not roles.
macro_rules! solid_paint {
    ($name:ident, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            pub(crate) paint: Color,
            pub(crate) width: f32,
        }

        impl $name {
            /// Construct a complete paint and positive finite CSS stroke width.
            pub fn new(color: Color, width: f32) -> Result<Self> {
                let value = Self {
                    paint: color,
                    width,
                };
                value.validate()?;
                Ok(value)
            }

            pub(crate) fn validate(&self) -> Result<()> {
                validate_width(self.get_width())
            }

            /// Inspect the complete stroke paint.
            pub fn get_color(&self) -> Color {
                self.paint
            }
            /// Inspect the positive width in CSS pixels.
            pub fn get_width(&self) -> f32 {
                self.width
            }

            /// Replace only the complete stroke paint.
            pub fn color(self, color: Color) -> Result<Self> {
                Self::new(color, self.width)
            }

            /// Replace only the positive CSS width.
            pub fn width(self, width: f32) -> Result<Self> {
                Self::new(self.paint, width)
            }
        }
    };
}

solid_paint!(
    SolidStrokeTheme,
    "Complete solid bracket stroke; its topology has no pattern edit."
);
solid_paint!(
    OutlineTheme,
    "Complete independent outline paint and positive CSS width."
);

/// Complete stroke with the renderer's one closed dash vocabulary.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeTheme {
    pub(crate) paint: Color,
    pub(crate) width: f32,
    pub(crate) pattern: LinePattern,
}

impl StrokeTheme {
    pub(crate) fn validate(&self) -> Result<()> {
        validate_width(self.get_width())
    }
    /// Construct a complete stroke with positive finite CSS width and a closed pattern.
    pub fn new(color: Color, width: f32, pattern: LinePattern) -> Result<Self> {
        validate_width(width)?;
        Ok(Self {
            paint: color,
            width,
            pattern,
        })
    }

    /// Inspect the complete stroke paint.
    pub fn get_color(&self) -> Color {
        self.paint
    }
    /// Inspect the positive CSS width.
    pub fn get_width(&self) -> f32 {
        self.width
    }
    /// Inspect the stroke pattern.
    pub fn get_pattern(&self) -> LinePattern {
        self.pattern.clone()
    }

    /// Replace only the complete stroke paint.
    pub fn color(self, color: Color) -> Result<Self> {
        Self::new(color, self.width, self.pattern)
    }
    /// Replace only the positive CSS width.
    pub fn width(self, width: f32) -> Result<Self> {
        Self::new(self.paint, width, self.pattern)
    }
    /// Replace only the closed stroke pattern.
    pub fn pattern(self, pattern: LinePattern) -> Result<Self> {
        Self::new(self.paint, self.width, pattern)
    }

    pub(crate) fn backend_style(&self) -> LineStyle {
        LineStyle {
            color: self.get_color(),
            width: self.get_width(),
            pattern: self.get_pattern(),
        }
    }
}

/// A point outline owns one exact relationship to the selected point radius.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointOutlineTheme {
    pub(crate) color: Color,
    pub(crate) width_ratio: RelativeSpacing,
}

impl PointOutlineTheme {
    /// Construct independent outline paint and a positive radius-relative width.
    pub fn new(color: Color, width_ratio: RelativeSpacing) -> Result<Self> {
        if width_ratio.is_zero() {
            return Err(Error::Data(
                "point outline width ratio must be positive".into(),
            ));
        }
        Ok(Self { color, width_ratio })
    }

    fn validate(&self) -> Result<()> {
        if self.width_ratio.is_zero() {
            Err(Error::Data(
                "point outline width ratio must be positive".into(),
            ))
        } else {
            Ok(())
        }
    }

    /// Inspect the independent outline paint.
    pub fn get_color(&self) -> Color {
        self.color
    }
    /// Borrow the exact positive width-to-radius ratio.
    pub fn get_width_ratio(&self) -> &RelativeSpacing {
        &self.width_ratio
    }
    /// Replace only the independent outline paint.
    pub fn color(self, color: Color) -> Result<Self> {
        Self::new(color, self.width_ratio)
    }
    /// Replace only the positive radius-relative width.
    pub fn width_ratio(self, width_ratio: RelativeSpacing) -> Result<Self> {
        Self::new(self.color, width_ratio)
    }

    pub(crate) fn publication() -> Result<Self> {
        Self::new(Color::rgb(255, 255, 255), RelativeSpacing::new(0.1)?)
    }

    /// Materialize the operational outline by sharing the same immutable ratio.
    pub(crate) fn backend_style(&self) -> PointOutline {
        PointOutline {
            color: self.get_color(),
            width_ratio: self.get_width_ratio().clone(),
        }
    }
}

/// Fixed paint or mapped RGB with an independent outline alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct DataOutlineTheme {
    choice: DataOutline,
}

#[derive(Debug, Clone, PartialEq)]
enum DataOutline {
    Fixed(OutlineTheme),
    Mapped { width: f32, alpha: f64 },
}

impl DataOutlineTheme {
    pub(super) fn resized(&self, width: f32) -> Result<Self> {
        match &self.choice {
            DataOutline::Fixed(stroke) => Ok(Self::fixed(stroke.clone().width(width)?)),
            DataOutline::Mapped { alpha, .. } => Self::mapped(width, *alpha),
        }
    }

    /// Select a complete independent fixed outline.
    pub fn fixed(stroke: OutlineTheme) -> Self {
        Self {
            choice: DataOutline::Fixed(stroke),
        }
    }

    /// Select mapped RGB with positive CSS width and an independent alpha coefficient.
    pub fn mapped(width: f32, alpha: f64) -> Result<Self> {
        validate_width(width)?;
        Ok(Self {
            choice: DataOutline::Mapped {
                width,
                alpha: crate::alpha::validated_alpha(alpha)?,
            },
        })
    }

    /// Borrow the fixed outline, or None for mapped RGB.
    pub fn fixed_stroke(&self) -> Option<&OutlineTheme> {
        match &self.choice {
            DataOutline::Fixed(stroke) => Some(stroke),
            DataOutline::Mapped { .. } => None,
        }
    }
    /// Inspect the mapped width, or None for a fixed outline.
    pub fn mapped_width(&self) -> Option<f32> {
        match self.choice {
            DataOutline::Fixed(_) => None,
            DataOutline::Mapped { width, .. } => Some(width),
        }
    }
    /// Inspect mapped alpha, or None for a fixed outline.
    pub fn mapped_alpha(&self) -> Option<f64> {
        match self.choice {
            DataOutline::Fixed(_) => None,
            DataOutline::Mapped { alpha, .. } => Some(alpha),
        }
    }

    fn validate(&self) -> Result<()> {
        match &self.choice {
            DataOutline::Fixed(stroke) => stroke.validate(),
            DataOutline::Mapped { width, .. } => validate_width(*width),
        }
    }

    fn operands(&self, mapped: Color) -> (Color, f32) {
        if let Some(stroke) = self.fixed_stroke() {
            (stroke.get_color(), stroke.get_width())
        } else {
            (
                mapped.with_alpha(self.mapped_alpha().expect("validated mapped outline")),
                self.mapped_width().expect("validated mapped outline"),
            )
        }
    }
}

/// Mapped fill alpha and a structural optional outline.
#[derive(Debug, Clone, PartialEq)]
pub struct DataFillTheme {
    pub(crate) fill_alpha: f64,
    pub(crate) outline: Option<DataOutlineTheme>,
}

impl DataFillTheme {
    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(outline) = self.get_outline() {
            outline.validate()?;
        }
        Ok(())
    }
    /// Construct mapped fill alpha and its independently owned optional outline.
    pub fn new(fill_alpha: f64, outline: Option<DataOutlineTheme>) -> Result<Self> {
        let value = Self {
            fill_alpha: crate::alpha::validated_alpha(fill_alpha)?,
            outline,
        };
        value.validate()?;
        Ok(value)
    }
    /// Inspect fill alpha, including transparent and opaque endpoints.
    pub fn get_fill_alpha(&self) -> f64 {
        self.fill_alpha
    }
    /// Borrow the optional independent outline.
    pub fn get_outline(&self) -> Option<&DataOutlineTheme> {
        self.outline.as_ref()
    }
    /// Replace only fill alpha.
    pub fn fill_alpha(self, fill_alpha: f64) -> Result<Self> {
        Self::new(fill_alpha, self.outline)
    }
    /// Replace the complete optional outline without changing fill alpha.
    pub fn outline(self, outline: Option<DataOutlineTheme>) -> Result<Self> {
        Self::new(self.fill_alpha, outline)
    }
    pub(crate) fn backend_style(&self, rgb: (u8, u8, u8)) -> FillStyle {
        let color = color_from_rgb(rgb);
        let (stroke, width) = self
            .get_outline()
            .map_or((Color::TRANSPARENT, 0.0), |outline| outline.operands(color));
        FillStyle::new(color.with_alpha(self.get_fill_alpha()), stroke, width)
    }
}

/// Complete fixed fill paint and an independent structural optional outline.
#[derive(Debug, Clone, PartialEq)]
pub struct FixedFillTheme {
    pub(crate) paint: Color,
    pub(crate) outline: Option<OutlineTheme>,
}

impl FixedFillTheme {
    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(outline) = self.get_outline() {
            outline.validate()?;
        }
        Ok(())
    }
    /// Construct complete fixed fill and independent optional outline paints.
    pub fn new(color: Color, outline: Option<OutlineTheme>) -> Result<Self> {
        let value = Self {
            paint: color,
            outline,
        };
        value.validate()?;
        Ok(value)
    }
    /// Inspect the complete fill paint.
    pub fn get_color(&self) -> Color {
        self.paint
    }
    /// Borrow the optional independent outline.
    pub fn get_outline(&self) -> Option<&OutlineTheme> {
        self.outline.as_ref()
    }
    /// Replace only the complete fill paint.
    pub fn color(self, color: Color) -> Result<Self> {
        Self::new(color, self.outline)
    }
    /// Replace the complete optional outline without changing fill paint.
    pub fn outline(self, outline: Option<OutlineTheme>) -> Result<Self> {
        Self::new(self.paint, outline)
    }
    pub(crate) fn backend_style(&self) -> FillStyle {
        self.get_outline().map_or_else(
            || FillStyle::new(self.get_color(), Color::TRANSPARENT, 0.0),
            |outline| outline.backend_style(self.get_color()),
        )
    }
}

impl OutlineTheme {
    pub(crate) fn backend_style(&self, fill: Color) -> FillStyle {
        FillStyle::new(fill, self.get_color(), self.get_width())
    }
}

/// Shared point appearance before selecting its final integral radius.
#[derive(Debug, Clone, PartialEq)]
pub struct PointTheme {
    pub(crate) fill_alpha: f64,
    pub(crate) shape: PointShape,
    pub(crate) outline: Option<PointOutlineTheme>,
}

impl PointTheme {
    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(outline) = self.get_outline() {
            outline.validate()?;
        }
        Ok(())
    }
    /// Construct mapped fill alpha, closed shape and an independent optional outline.
    pub fn new(
        fill_alpha: f64,
        shape: PointShape,
        outline: Option<PointOutlineTheme>,
    ) -> Result<Self> {
        let value = Self {
            fill_alpha: crate::alpha::validated_alpha(fill_alpha)?,
            shape,
            outline,
        };
        value.validate()?;
        Ok(value)
    }
    /// Inspect the mapped point fill alpha.
    pub fn get_fill_alpha(&self) -> f64 {
        self.fill_alpha
    }
    /// Inspect the point shape.
    pub fn get_shape(&self) -> PointShape {
        self.shape.clone()
    }
    /// Borrow the optional independent outline.
    pub fn get_outline(&self) -> Option<&PointOutlineTheme> {
        self.outline.as_ref()
    }
    /// Replace only mapped fill alpha.
    pub fn fill_alpha(self, fill_alpha: f64) -> Result<Self> {
        Self::new(fill_alpha, self.shape, self.outline)
    }
    /// Replace only the closed point shape.
    pub fn shape(self, shape: PointShape) -> Result<Self> {
        Self::new(self.fill_alpha, shape, self.outline)
    }
    /// Replace the optional independent outline without changing fill or shape.
    pub fn outline(self, outline: Option<PointOutlineTheme>) -> Result<Self> {
        Self::new(self.fill_alpha, self.shape, outline)
    }
    pub(crate) fn backend_style(
        &self,
        rgb: (u8, u8, u8),
        radius: u32,
        outline_visible: bool,
    ) -> PointStyle {
        PointStyle {
            color: color_from_rgb(rgb).with_alpha(self.get_fill_alpha()),
            radius,
            shape: self.get_shape(),
            outline: self
                .get_outline()
                .filter(|_| outline_visible)
                .map(PointOutlineTheme::backend_style),
        }
    }
}

/// Data-colored line with one independent alpha and the closed pattern input.
#[derive(Debug, Clone, PartialEq)]
pub struct DataLineTheme {
    pub(crate) width: f32,
    pub(crate) alpha: f64,
    pub(crate) pattern: LinePattern,
}

impl DataLineTheme {
    pub(crate) fn validate(&self) -> Result<()> {
        validate_width(self.get_width())
    }
    /// Construct positive finite CSS width, mapped alpha coefficient and a closed pattern.
    pub fn new(width: f32, alpha: f64, pattern: LinePattern) -> Result<Self> {
        let value = Self {
            width,
            alpha: crate::alpha::validated_alpha(alpha)?,
            pattern,
        };
        value.validate()?;
        Ok(value)
    }
    /// Inspect the positive CSS width.
    pub fn get_width(&self) -> f32 {
        self.width
    }
    /// Inspect mapped stroke alpha.
    pub fn get_alpha(&self) -> f64 {
        self.alpha
    }
    /// Inspect the stroke pattern.
    pub fn get_pattern(&self) -> LinePattern {
        self.pattern.clone()
    }
    /// Replace only the positive CSS width.
    pub fn width(self, width: f32) -> Result<Self> {
        Self::new(width, self.alpha, self.pattern)
    }
    /// Replace only mapped stroke alpha.
    pub fn alpha(self, alpha: f64) -> Result<Self> {
        Self::new(self.width, alpha, self.pattern)
    }
    /// Replace only the closed stroke pattern.
    pub fn pattern(self, pattern: LinePattern) -> Result<Self> {
        Self::new(self.width, self.alpha, pattern)
    }
    pub(crate) fn backend_style(&self, rgb: (u8, u8, u8)) -> LineStyle {
        LineStyle {
            color: color_from_rgb(rgb).with_alpha(self.get_alpha()),
            width: self.get_width(),
            pattern: self.get_pattern(),
        }
    }
}
