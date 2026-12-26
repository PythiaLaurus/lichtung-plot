//! Supplied box bounds and middle line (`Element::crossbar`).
//!
//! Each entity supplies its own `(x, lower, middle, upper)` and optional
//! `(notch_lower, notch_upper)`. The supplied middle value is drawn directly
//! without estimating a median, whiskers, or outliers.

use super::{Element, ElementKind};
use crate::coordinates::Orientation;
use crate::data::AxisValues;
use crate::plots::{MarkWidth, Positions};
use crate::style::{Stroke, StyleOverride};
use crate::{Error, NumericValues, Result};

/// Default waist width fraction for notched crossbars (`0.5` of the full box width).
pub const DEFAULT_NOTCH_WIDTH_RATIO: f64 = 0.5;

/// Original scientific declaration of a crossbar element.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossbarSpec {
    /// Inline position values, or `None` to read `x` from the owning [`super::Layer`].
    pub x: Option<AxisValues>,
    /// Inline lower bound values, or `None` to read `lower` from the owning [`super::Layer`].
    pub lower: Option<NumericValues>,
    /// Inline middle line values, or `None` to read `middle` from the owning [`super::Layer`].
    pub middle: Option<NumericValues>,
    /// Inline upper bound values, or `None` to read `upper` from the owning [`super::Layer`].
    pub upper: Option<NumericValues>,
    /// Optional inline lower notch values.
    pub notch_lower: Option<NumericValues>,
    /// Optional inline upper notch values.
    pub notch_upper: Option<NumericValues>,
    /// Orientation (`Vertical` by default; `Horizontal` swaps value/position axes while preserving original units and row keys).
    pub orientation: Orientation,
    /// Optional explicit full box body width (`MarkWidth`).
    pub body_width: Option<MarkWidth>,
    /// Waist width fraction when notches are active (`(0.0, 1.0]`, default `0.5`).
    pub notch_width_ratio: f64,
    /// Whether supplied notches indent the box body (disabling preserves the middle line).
    pub notches_enabled: bool,
    /// Independent stroke override for the `MiddleLine` role.
    pub middle_stroke: StyleOverride<Stroke>,
    /// Independent visibility override for the `MiddleLine` role.
    pub middle_visible: Option<bool>,
    /// Optional position adjustment (such as `Position::dodge()`).
    pub position: Option<Positions>,
}

impl Default for CrossbarSpec {
    fn default() -> Self {
        Self {
            x: None,
            lower: None,
            middle: None,
            upper: None,
            notch_lower: None,
            notch_upper: None,
            orientation: Orientation::Vertical,
            body_width: None,
            notch_width_ratio: DEFAULT_NOTCH_WIDTH_RATIO,
            notches_enabled: true,
            middle_stroke: StyleOverride::Inherited,
            middle_visible: None,
            position: None,
        }
    }
}

impl CrossbarSpec {
    /// Whether this crossbar carries inline data rather than reading from its owning layer.
    #[must_use]
    pub const fn has_inline_data(&self) -> bool {
        self.x.is_some()
    }

    /// Declared orientation.
    #[must_use]
    pub const fn get_orientation(&self) -> Orientation {
        self.orientation
    }

    /// Explicit `MarkWidth` declaration, if set.
    #[must_use]
    pub const fn get_body_width(&self) -> Option<&MarkWidth> {
        self.body_width.as_ref()
    }

    /// Waist width ratio for active notches (`(0.0, 1.0]`).
    #[must_use]
    pub const fn get_notch_width_ratio(&self) -> f64 {
        self.notch_width_ratio
    }

    /// Whether notches are enabled when notch bounds are supplied.
    #[must_use]
    pub const fn get_notches_enabled(&self) -> bool {
        self.notches_enabled
    }

    /// Independent middle line stroke override.
    #[must_use]
    pub const fn get_middle_stroke(&self) -> &StyleOverride<Stroke> {
        &self.middle_stroke
    }

    /// Optional position adjustment.
    #[must_use]
    pub const fn get_position(&self) -> Option<&Positions> {
        self.position.as_ref()
    }

    /// Validate that inline notch bounds are paired and all inline columns have equal length.
    pub(crate) fn validate_inline_lengths(&self) -> Result<()> {
        if self.notch_lower.is_some() != self.notch_upper.is_some() {
            let missing = if self.notch_lower.is_none() {
                "notch_lower"
            } else {
                "notch_upper"
            };
            return Err(Error::Data(
                format!(
                    "crossbar notches require both notch_lower and notch_upper (missing role `{missing}`)"
                )
                .into(),
            ));
        }
        let Some(x) = &self.x else {
            if self.lower.is_some()
                || self.middle.is_some()
                || self.upper.is_some()
                || self.notch_lower.is_some()
                || self.notch_upper.is_some()
            {
                return Err(Error::Data(
                    "crossbar inline columns require x, lower, middle, and upper together".into(),
                ));
            }
            return Ok(());
        };
        let n = x.len();
        let (Some(lo), Some(mid), Some(hi)) = (&self.lower, &self.middle, &self.upper) else {
            return Err(Error::Data(
                "crossbar inline columns require x, lower, middle, and upper together".into(),
            ));
        };
        for (role, len) in [
            ("lower", lo.len()),
            ("middle", mid.len()),
            ("upper", hi.len()),
        ] {
            if len != n {
                return Err(Error::Data(
                    format!("crossbar role `{role}` length {len} does not match `x` length {n}")
                        .into(),
                ));
            }
        }
        if let (Some(nlo), Some(nhi)) = (&self.notch_lower, &self.notch_upper) {
            for (role, len) in [("notch_lower", nlo.len()), ("notch_upper", nhi.len())] {
                if len != n {
                    return Err(Error::Data(
                        format!(
                            "crossbar role `{role}` length {len} does not match `x` length {n}"
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn check_notch_width_ratio(ratio: f64) -> Result<f64> {
    if !ratio.is_finite() || ratio <= 0.0 || ratio > 1.0 {
        return Err(Error::Data(
            format!("crossbar notch_width_ratio must be finite and in (0, 1]; got {ratio}").into(),
        ));
    }
    Ok(ratio)
}

impl Element {
    /// Construct a crossbar element from explicit `(x, lower, middle, upper)` columns.
    ///
    /// Draws a `BoxBody` spanning `[lower, upper]` and a `MiddleLine` at the supplied
    /// `middle` value, without estimating medians, whiskers, or outliers.
    pub fn crossbar(
        x: impl Into<AxisValues>,
        lower: NumericValues,
        middle: NumericValues,
        upper: NumericValues,
    ) -> Result<Self> {
        let spec = CrossbarSpec {
            x: Some(x.into()),
            lower: Some(lower),
            middle: Some(middle),
            upper: Some(upper),
            ..CrossbarSpec::default()
        };
        spec.validate_inline_lengths()?;
        Ok(Self::new(ElementKind::Crossbar {
            spec: Box::new(spec),
        }))
    }

    /// Unbound crossbar template reading `x`, `lower`, `middle`, `upper`, and optional
    /// `notch_lower`/`notch_upper` from the owning [`super::Layer`] or `after_stat` mappings.
    #[must_use]
    pub fn crossbar_template() -> Self {
        Self::new(ElementKind::Crossbar {
            spec: Box::default(),
        })
    }

    /// Borrow the crossbar declaration, if this element is a crossbar.
    #[must_use]
    pub fn get_crossbar(&self) -> Option<&CrossbarSpec> {
        match &self.kind {
            ElementKind::Crossbar { spec } => Some(spec),
            _ => None,
        }
    }

    fn crossbar_mut(&mut self) -> Result<&mut CrossbarSpec> {
        match &mut self.kind {
            ElementKind::Crossbar { spec } => Ok(spec),
            _ => Err(Error::Data(
                "expected an Element::crossbar declaration".into(),
            )),
        }
    }

    /// Attach explicit `(notch_lower, notch_upper)` columns to an inline crossbar.
    pub fn notches(mut self, lower: NumericValues, upper: NumericValues) -> Result<Self> {
        let spec = self.crossbar_mut()?;
        if !spec.has_inline_data() {
            return Err(Error::Data(
                "Element::notches requires inline crossbar data; bind notches on Layer for a crossbar template".into(),
            ));
        }
        spec.notch_lower = Some(lower);
        spec.notch_upper = Some(upper);
        spec.validate_inline_lengths()?;
        Ok(self)
    }

    /// Set the waist width fraction for active notches (`(0.0, 1.0]`, default `0.5`).
    pub fn notch_width_ratio(mut self, ratio: f64) -> Result<Self> {
        self.crossbar_mut()?.notch_width_ratio = check_notch_width_ratio(ratio)?;
        Ok(self)
    }

    /// Enable or disable notch indentation while preserving the supplied middle line.
    pub fn notches_enabled(mut self, enabled: bool) -> Result<Self> {
        self.crossbar_mut()?.notches_enabled = enabled;
        Ok(self)
    }

    /// Set the explicit full body width (`MarkWidth`) for this crossbar.
    pub fn body_width(mut self, width: MarkWidth) -> Result<Self> {
        self.crossbar_mut()?.body_width = Some(width);
        Ok(self)
    }

    /// Choose vertical (default) or horizontal crossbar orientation.
    pub fn orientation(mut self, orientation: Orientation) -> Result<Self> {
        self.crossbar_mut()?.orientation = orientation;
        Ok(self)
    }

    /// Set, disable, or inherit an independent stroke for the `MiddleLine` role.
    pub fn middle_stroke(mut self, stroke: impl Into<StyleOverride<Stroke>>) -> Result<Self> {
        self.crossbar_mut()?.middle_stroke = stroke.into();
        Ok(self)
    }

    /// Attach a position adjustment (such as `Position::dodge()`) to this crossbar.
    pub fn position(mut self, position: impl Into<Positions>) -> Result<Self> {
        self.crossbar_mut()?.position = Some(position.into());
        Ok(self)
    }

    /// Bind resolved per-element columns onto a crossbar template while preserving
    /// its configured orientation, notches, width, stroke, and position options.
    #[doc(hidden)]
    pub fn bind_crossbar_data(
        mut self,
        x: AxisValues,
        lower: NumericValues,
        middle: NumericValues,
        upper: NumericValues,
        notches: Option<(NumericValues, NumericValues)>,
        body_width: Option<MarkWidth>,
    ) -> Result<Self> {
        let spec = self.crossbar_mut()?;
        spec.x = Some(x);
        spec.lower = Some(lower);
        spec.middle = Some(middle);
        spec.upper = Some(upper);
        if let Some((nlo, nhi)) = notches {
            spec.notch_lower = Some(nlo);
            spec.notch_upper = Some(nhi);
        }
        if let Some(bw) = body_width {
            spec.body_width = Some(bw);
        }
        spec.validate_inline_lengths()?;
        Ok(self)
    }
}
