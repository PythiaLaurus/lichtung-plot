//! Validated compound paints, independent of backend geometry and operation state.

use crate::render::backend::{FillStyle, LineStyle, PointOutline, PointStyle};
use crate::style::LinePattern;
use crate::{style::PointShape, Error, Result};

use super::{color_from_rgb, Color, RelativeSpacing};
use super::{component::sourced_component, origin::Source};

fn validate_width(width: f32) -> Result<()> {
    if width.is_finite() && width > 0.0 {
        Ok(())
    } else {
        Err(Error::Data(
            "present stroke width must be finite and positive CSS pixels".into(),
        ))
    }
}

/// Complete solid bracket stroke; its topology has no pattern edit.
#[derive(Debug, Clone, PartialEq)]
pub struct SolidStrokeTheme {
    pub(crate) paint: Color,
    pub(crate) width: f32,
}

impl SolidStrokeTheme {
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

sourced_component!(
    /// Complete independent outline paint and positive CSS width.
    OutlineTheme, OutlineOrigins {
        copy color: Color => get_color,
        copy width: f32 => get_width,
    } validate |value| { validate_width(value.width)?; }
);

sourced_component!(
    /// Complete stroke with the renderer's one closed dash vocabulary.
    StrokeTheme, StrokeOrigins {
        copy color: Color => get_color,
        copy width: f32 => get_width,
        cloned pattern: LinePattern => get_pattern,
    } validate |value| { validate_width(value.width)?; }
);

impl StrokeTheme {
    pub(crate) fn inherit_width(&mut self, other: &Self) {
        self.width = other.width;
        self.origins.width = other.origins.width;
    }

    pub(crate) fn backend_style(&self) -> LineStyle {
        LineStyle {
            color: self.get_color(),
            width: self.get_width(),
            pattern: self.get_pattern(),
        }
    }
}

sourced_component!(
    /// A point outline owns one exact relationship to the selected point radius.
    PointOutlineTheme, PointOutlineOrigins {
        copy color: Color => get_color,
        borrow width_ratio: RelativeSpacing => get_width_ratio,
    } validate |value| {
        if value.width_ratio.is_zero() {
            return Err(Error::Data("point outline width ratio must be positive".into()));
        }
    }
);

impl Eq for PointOutlineTheme {}

impl PointOutlineTheme {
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
    pub(crate) width_source: Option<Source>,
    pub(crate) alpha_source: Option<Source>,
}

#[derive(Debug, Clone, PartialEq)]
enum DataOutline {
    Fixed(OutlineTheme),
    Mapped { width: f32, alpha: f64 },
}

impl DataOutlineTheme {
    pub(super) fn inherit(&mut self, source: Source) {
        match &mut self.choice {
            DataOutline::Fixed(stroke) => stroke.inherit(source),
            DataOutline::Mapped { .. } => {
                self.width_source = Some(source);
                self.alpha_source = Some(source);
            }
        }
    }

    pub(super) fn resize(&mut self, width: f32, source: Option<Source>) {
        match &mut self.choice {
            DataOutline::Fixed(stroke) => {
                stroke.width = width;
                stroke.origins.width = source;
            }
            DataOutline::Mapped { width: w, .. } => {
                *w = width;
                self.width_source = source;
            }
        }
    }

    /// Edit only supplied mapped outline fields. A fixed outline has no mapped payload.
    pub fn copy_with_mapped(mut self, width: Option<f32>, alpha: Option<f64>) -> Result<Self> {
        let DataOutline::Mapped { width: w, alpha: a } = &mut self.choice else {
            return Err(Error::Data("fixed outline has no mapped payload".into()));
        };
        if let Some(width) = width {
            *w = width;
            self.width_source = None;
        }
        if let Some(alpha) = alpha {
            *a = crate::alpha::validated_alpha(alpha)?;
            self.alpha_source = None;
        }
        self.validate()?;
        Ok(self)
    }

    /// Select a complete independent fixed outline.
    pub fn fixed(stroke: OutlineTheme) -> Self {
        Self {
            width_source: None,
            alpha_source: None,
            choice: DataOutline::Fixed(stroke),
        }
    }

    /// Select mapped RGB with positive CSS width and an independent alpha coefficient.
    pub fn mapped(width: f32, alpha: f64) -> Result<Self> {
        validate_width(width)?;
        Ok(Self {
            width_source: None,
            alpha_source: None,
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

sourced_component!(
    /// Mapped fill alpha and a structural optional outline.
    DataFillTheme, FillOrigins {
        alpha fill_alpha: f64 => get_fill_alpha,
        optional outline: DataOutlineTheme => get_outline,
    } validate |value| {
        if let Some(outline) = value.get_outline() { outline.validate()?; }
    }
);

impl DataFillTheme {
    pub(crate) fn backend_style(&self, rgb: (u8, u8, u8)) -> FillStyle {
        let color = color_from_rgb(rgb);
        let (stroke, width) = self
            .get_outline()
            .map_or((Color::TRANSPARENT, 0.0), |outline| outline.operands(color));
        FillStyle::new(color.with_alpha(self.get_fill_alpha()), stroke, width)
    }
}

sourced_component!(
    /// Complete fixed fill paint and an independent structural optional outline.
    FixedFillTheme, FixedFillOrigins {
        copy color: Color => get_color,
        optional outline: OutlineTheme => get_outline,
    } validate |value| {
        if let Some(outline) = value.get_outline() { outline.validate()?; }
    }
);

impl FixedFillTheme {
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

sourced_component!(
    /// Shared point appearance before selecting its final integral radius.
    PointTheme, PointOrigins {
        alpha fill_alpha: f64 => get_fill_alpha,
        cloned shape: PointShape => get_shape,
        optional outline: PointOutlineTheme => get_outline,
    } validate |value| {
        if let Some(outline) = value.get_outline() { outline.validate()?; }
    }
);

impl PointTheme {
    /// Only an authored role can override the default opaque RGB lookup paint.
    pub(crate) fn lookup_rgb_alpha(&self) -> Option<f64> {
        self.origins
            .fill_alpha
            .is_none()
            .then(|| self.get_fill_alpha())
    }

    /// Inherited preset outline whose presence, paint and width ratio were
    /// all left automatic (not authored, even at equal values).
    pub(crate) fn inherited_outline(&self) -> Option<&PointOutlineTheme> {
        self.origins.outline?;
        let outline = self.get_outline()?;
        (outline.origins.color.is_some() && outline.origins.width_ratio.is_some())
            .then_some(outline)
    }

    /// Resolve the operational outline against an optional known opaque
    /// backdrop. An inherited preset outline adapts its paint to `backdrop`
    /// when known (retaining its white fallback when `backdrop` is unknown);
    /// any authored outline retains the author's exact color.
    pub(crate) fn resolved_outline(
        &self,
        outline_visible: bool,
        backdrop: Option<super::OpaqueColor>,
    ) -> Option<PointOutline> {
        if !outline_visible {
            return None;
        }
        let outline = self.get_outline()?;
        let mut style = outline.backend_style();
        if self.inherited_outline().is_some() {
            if let Some(bg) = backdrop {
                style.color = Color::from(bg);
            }
        }
        Some(style)
    }

    pub(crate) fn backend_style(
        &self,
        rgb: (u8, u8, u8),
        radius: u32,
        outline_visible: bool,
        backdrop: Option<super::OpaqueColor>,
    ) -> PointStyle {
        PointStyle {
            color: color_from_rgb(rgb).with_alpha(self.get_fill_alpha()),
            radius,
            shape: self.get_shape(),
            outline: self.resolved_outline(outline_visible, backdrop),
        }
    }
}

sourced_component!(
    /// Data-colored line with one independent alpha and the closed pattern input.
    DataLineTheme, LineOrigins {
        copy width: f32 => get_width,
        alpha alpha: f64 => get_alpha,
        cloned pattern: LinePattern => get_pattern,
    } validate |value| { validate_width(value.width)?; }
);

impl DataLineTheme {
    pub(crate) fn inherit_width(&mut self, other: &Self) {
        self.width = other.width;
        self.origins.width = other.origins.width;
    }

    pub(crate) fn backend_style(&self, rgb: (u8, u8, u8)) -> LineStyle {
        LineStyle {
            color: color_from_rgb(rgb).with_alpha(self.get_alpha()),
            width: self.get_width(),
            pattern: self.get_pattern(),
        }
    }
}
