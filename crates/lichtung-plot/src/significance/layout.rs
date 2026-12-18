//! Local presentation of caller-supplied pairwise comparisons.

use crate::{Error, Result};

/// Which side of the scientific frame contains the comparisons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignificancePlacement {
    /// Allow automatic data limits to expand for the comparisons.
    #[default]
    Inside,
    /// Reserve a measured band beyond the increasing end of the value axis.
    Outside,
}

/// Order used to assign comparisons to the first unoccupied shelf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignificanceOrder {
    /// Sort by the two positioned anchors, then by the mark.
    #[default]
    Anchor,
    /// Start with the shortest projected span, breaking ties by anchor order.
    SpanAscending,
}

/// Local bracket layout. Omitted lengths use the owning panel's theme.
///
/// This changes the presentation of pairwise results, not their values,
/// declaration indices, or attached marks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[must_use]
pub struct SignificanceLayout {
    placement: SignificancePlacement,
    order: SignificanceOrder,
    hide_ns: bool,
    step_px: Option<f64>,
    tick_height_px: Option<f64>,
}

impl SignificanceLayout {
    /// Place comparisons inside the data panel (the default).
    pub fn inside() -> Self {
        Self::default()
    }

    /// Keep the value window unchanged and lay out a separate bracket band.
    pub fn outside() -> Self {
        Self {
            placement: SignificancePlacement::Outside,
            ..Self::default()
        }
    }

    /// Requested position relative to the scientific frame.
    pub const fn get_placement(&self) -> SignificancePlacement {
        self.placement
    }

    /// Set the order used to pack overlapping comparisons.
    pub const fn order(mut self, order: SignificanceOrder) -> Self {
        self.order = order;
        self
    }

    /// Omit brackets whose supplied result displays as `ns`.
    pub const fn hide_ns(mut self, hide: bool) -> Self {
        self.hide_ns = hide;
        self
    }

    /// Set a minimum shelf separation in CSS pixels. `None` restores the theme.
    pub fn step_px(mut self, value: impl Into<Option<f64>>) -> Result<Self> {
        self.step_px = length("step_px", value.into())?;
        Ok(self)
    }

    /// Set both end ticks' lengths in CSS pixels. `None` restores the theme.
    pub fn tick_height_px(mut self, value: impl Into<Option<f64>>) -> Result<Self> {
        self.tick_height_px = length("tick_height_px", value.into())?;
        Ok(self)
    }

    pub(crate) fn hides(self, annotation: &super::SignificanceAnnotation) -> bool {
        self.hide_ns && annotation.endpoints().is_some() && annotation.mark().is_ns()
    }

    /// Requested packing order.
    pub const fn get_order(&self) -> SignificanceOrder {
        self.order
    }

    /// Whether nonsignificant comparisons are omitted from the display.
    pub const fn get_hide_ns(&self) -> bool {
        self.hide_ns
    }

    /// Local shelf separation, before enforcing the actual ink clearance.
    pub const fn get_step_px(&self) -> Option<f64> {
        self.step_px
    }

    /// Local end tick height, if specified.
    pub const fn get_tick_height_px(&self) -> Option<f64> {
        self.tick_height_px
    }
}

fn length(field: &str, value: Option<f64>) -> Result<Option<f64>> {
    if value.is_some_and(|v| !v.is_finite() || v < 0.0) {
        return Err(Error::Data(
            format!("significance_layout.{field} must be finite and nonnegative").into(),
        ));
    }
    Ok(value)
}
