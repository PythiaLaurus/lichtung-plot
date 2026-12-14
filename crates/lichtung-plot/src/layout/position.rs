use crate::{Error, Result};

/// One physical position component combining a fractional span share and a CSS-pixel offset.
///
/// For [`crate::composition::ObjectPosition`], the fraction applies to the spare
/// space between frame and drawn object. For [`crate::Canvas::split`], the fraction
/// applies to the parent content box span from its leading edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionComponent {
    fraction: f64,
    offset: f64,
}

impl PositionComponent {
    /// A fraction of the target span (for example `0.5` for the midpoint).
    pub fn fraction(value: f64) -> Result<Self> {
        Self::new(value, 0.)
    }

    /// A percentage of the target span.
    pub fn percent(value: f64) -> Result<Self> {
        Self::new(value / 100., 0.)
    }

    /// An offset from the leading edge, in CSS pixels.
    pub fn px(value: f64) -> Result<Self> {
        Self::new(0., value)
    }

    /// Combine a fractional position with a CSS-pixel offset.
    pub fn new(fraction: f64, offset: f64) -> Result<Self> {
        if !fraction.is_finite() || !offset.is_finite() {
            return Err(Error::Data("position component must be finite".into()));
        }
        Ok(Self { fraction, offset })
    }

    /// Read the declared fractional share.
    #[must_use]
    pub const fn get_fraction(self) -> f64 {
        self.fraction
    }

    /// Read the declared CSS-pixel offset.
    #[must_use]
    pub const fn get_offset(self) -> f64 {
        self.offset
    }

    pub(crate) const fn aligned(fraction: f64) -> Self {
        Self {
            fraction,
            offset: 0.,
        }
    }

    pub(crate) fn components(self) -> (f64, f64) {
        (self.fraction, self.offset)
    }

    pub(crate) fn resolve(self, spare: f64) -> f64 {
        self.fraction * spare + self.offset
    }
}

impl TryFrom<f64> for PositionComponent {
    type Error = Error;

    fn try_from(value: f64) -> Result<Self> {
        Self::px(value)
    }
}

impl TryFrom<&f64> for PositionComponent {
    type Error = Error;

    fn try_from(value: &f64) -> Result<Self> {
        Self::px(*value)
    }
}

impl From<&PositionComponent> for PositionComponent {
    fn from(value: &PositionComponent) -> Self {
        *value
    }
}
