use super::{AxisSide, Projection};
use crate::layout::PixelRect;

#[cfg(test)]
thread_local! {
    static PROJECT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Projection {
    #[cfg(test)]
    pub(crate) fn test_projection_calls() -> usize {
        PROJECT_CALLS.with(std::cell::Cell::get)
    }
    /// Construct a new `Projection` for arbitrary data ranges
    /// and a custom pixel box. Used by plot renderers (e.g.
    /// `marginal`) that need to control the panel's exact pixel
    /// placement on the canvas.
    #[must_use]
    pub fn new(x_range: (f64, f64), y_range: (f64, f64), pixel_box: (f64, f64, f64, f64)) -> Self {
        Self {
            x_range,
            y_range,
            pixel_box,
            category_counts: [None; 2],
            transforms: None,
        }
    }

    pub(crate) fn with_transforms_from(mut self, other: &Self) -> Self {
        if let Some(t) = &other.transforms {
            if let Ok(updated) = self.clone().with_axis_transforms(
                t.x_scale.clone(),
                t.y_scale.clone(),
                t.x_reversed,
                t.y_reversed,
                t.x_breaks.clone(),
                t.y_breaks.clone(),
                t.aspect,
            ) {
                return updated;
            }
            self.transforms = Some(std::sync::Arc::clone(t));
        }
        self
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "attaches coherent x/y scale, direction, break and aspect state in one pass"
    )]
    pub(crate) fn with_axis_transforms(
        mut self,
        x_scale: crate::coordinates::AxisScale,
        y_scale: crate::coordinates::AxisScale,
        x_reversed: bool,
        y_reversed: bool,
        x_breaks: Vec<crate::coordinates::AxisInterval>,
        y_breaks: Vec<crate::coordinates::AxisInterval>,
        aspect: crate::coordinates::Aspect,
    ) -> Result<Self, crate::Error> {
        let is_default = x_scale.is_linear()
            && y_scale.is_linear()
            && !x_reversed
            && !y_reversed
            && x_breaks.is_empty()
            && y_breaks.is_empty()
            && aspect == crate::coordinates::Aspect::Auto;
        if is_default {
            self.transforms = None;
            return Ok(self);
        }
        let x_scaled_range = x_scale.validate_range(self.x_range, "x-axis")?;
        let y_scaled_range = y_scale.validate_range(self.y_range, "y-axis")?;
        let x_break_map =
            crate::coordinates::scale::PiecewiseBreakMap::build(self.x_range, &x_scale, &x_breaks)?;
        let y_break_map =
            crate::coordinates::scale::PiecewiseBreakMap::build(self.y_range, &y_scale, &y_breaks)?;
        self.pixel_box = aspect.apply_to_box(
            self.pixel_box,
            x_scaled_range.1 - x_scaled_range.0,
            y_scaled_range.1 - y_scaled_range.0,
        );
        self.transforms = Some(std::sync::Arc::new(super::ProjectionTransforms {
            x_scale,
            y_scale,
            x_scaled_range,
            y_scaled_range,
            x_reversed,
            y_reversed,
            x_breaks,
            y_breaks,
            x_break_map,
            y_break_map,
            aspect,
        }));
        Ok(self)
    }

    pub(crate) fn x_scale(&self) -> crate::coordinates::AxisScale {
        self.transforms
            .as_ref()
            .map_or(crate::coordinates::AxisScale::Linear, |t| t.x_scale.clone())
    }

    pub(crate) fn y_scale(&self) -> crate::coordinates::AxisScale {
        self.transforms
            .as_ref()
            .map_or(crate::coordinates::AxisScale::Linear, |t| t.y_scale.clone())
    }

    pub(crate) fn x_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        self.transforms.as_ref().map_or(&[], |t| &t.x_breaks)
    }

    pub(crate) fn y_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        self.transforms.as_ref().map_or(&[], |t| &t.y_breaks)
    }

    pub(crate) fn x_reversed(&self) -> bool {
        self.transforms.as_ref().is_some_and(|t| t.x_reversed)
    }

    pub(crate) fn y_reversed(&self) -> bool {
        self.transforms.as_ref().is_some_and(|t| t.y_reversed)
    }

    pub(crate) fn x_gap_fractions(&self) -> &[(f64, f64)] {
        self.transforms
            .as_ref()
            .and_then(|t| t.x_break_map.as_ref())
            .map_or(&[], crate::coordinates::scale::PiecewiseBreakMap::gaps)
    }

    pub(crate) fn y_gap_fractions(&self) -> &[(f64, f64)] {
        self.transforms
            .as_ref()
            .and_then(|t| t.y_break_map.as_ref())
            .map_or(&[], crate::coordinates::scale::PiecewiseBreakMap::gaps)
    }

    /// Invert a math-style canvas pixel position `(px, py)` back into raw scientific `(x, y)`.
    /// Returns `None` if outside the panel box, inside an open axis break gap, or outside the inverse domain.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "shared projection inverse consumed by custom coordinates and hit-test picking"
        )
    )]
    #[must_use]
    pub fn unproject(&self, px: f64, py: f64) -> Option<(f64, f64)> {
        if !px.is_finite() || !py.is_finite() {
            return None;
        }
        let (x0, x1, y0, y1) = self.pixel_box;
        let w = x1 - x0;
        let h = y1 - y0;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let mut fx = (px - x0) / w;
        let mut fy = (py - y0) / h;
        if let Some(t) = &self.transforms {
            if t.x_reversed {
                fx = 1.0 - fx;
            }
            if t.y_reversed {
                fy = 1.0 - fy;
            }
            let sx = match &t.x_break_map {
                Some(map) => map.unproject_fraction(fx)?,
                None => t.x_scaled_range.0 + fx * (t.x_scaled_range.1 - t.x_scaled_range.0),
            };
            let sy = match &t.y_break_map {
                Some(map) => map.unproject_fraction(fy)?,
                None => t.y_scaled_range.0 + fy * (t.y_scaled_range.1 - t.y_scaled_range.0),
            };
            let x = t.x_scale.inverse(sx).ok()?;
            let y = t.y_scale.inverse(sy).ok()?;
            Some((x, y))
        } else {
            let x = self.x_range.0 + fx * (self.x_range.1 - self.x_range.0);
            let y = self.y_range.0 + fy * (self.y_range.1 - self.y_range.0);
            (x.is_finite() && y.is_finite()).then_some((x, y))
        }
    }

    pub(crate) fn with_categories(mut self, counts: [Option<usize>; 2]) -> Self {
        self.category_counts = counts;
        self
    }

    pub(crate) fn category_counts(&self) -> [Option<usize>; 2] {
        self.category_counts
    }

    /// Project a single data point to pixel coordinates.
    ///
    /// Returns `(px, py)` in math-style canvas space: data `y_max` maps
    /// to `pixel_box.y1` (top of the plot area), and data `y_min` maps
    /// to `pixel_box.y0` (bottom). Backends perform any native coordinate
    /// conversion at the final drawing boundary.
    pub fn project(&self, x: f64, y: f64) -> (f64, f64) {
        #[cfg(test)]
        PROJECT_CALLS.with(|calls| calls.set(calls.get() + 1));
        let (x_min, x_max) = self.x_range;
        let (y_min, y_max) = self.y_range;
        let (x0, x1, y0, y1) = self.pixel_box;
        if let Some(t) = &self.transforms {
            let px = project_transformed_axis(
                x,
                &t.x_scale,
                t.x_scaled_range,
                t.x_reversed,
                t.x_break_map.as_ref(),
                x0,
                x1,
                self.category_counts[0],
            );
            let py = project_transformed_axis(
                y,
                &t.y_scale,
                t.y_scaled_range,
                t.y_reversed,
                t.y_break_map.as_ref(),
                y0,
                y1,
                self.category_counts[1],
            );
            return (px, py);
        }

        let px = project_axis(x, (x_min, x_max), x0, x1, self.category_counts[0]);
        let py = project_axis(y, (y_min, y_max), y0, y1, self.category_counts[1]);
        (px, py)
    }

    /// Preserve a required scientific extent before retaining quantized operands.
    /// `nonzero` comes from the scientific aggregate, before cumulative addition.
    #[expect(
        clippy::float_cmp,
        reason = "exact projected endpoint identity, not a tolerance"
    )]
    pub(crate) fn validate_span(
        &self,
        axis: AxisSide,
        source: (f64, f64),
        projected: (f64, f64),
        nonzero: bool,
        context: &str,
    ) -> Result<(), crate::Error> {
        let range = match axis {
            AxisSide::Bottom => self.x_range,
            AxisSide::Left => self.y_range,
        };
        // Wholly off-domain spans are not quantized by project_axis. Keep their
        // existing backend validation, without treating clipping as degeneracy.
        if nonzero
            && source.0.min(source.1) <= range.1
            && source.0.max(source.1) >= range.0
            && projected.0.is_finite()
            && projected.0 == projected.1
        {
            return Err(crate::Error::Render(format!(
                "{context}: nonzero span endpoints collapse at 1/1024 CSS-pixel coordinate precision"
            ).into()));
        }
        Ok(())
    }

    /// The data range of the x-axis.
    #[must_use]
    pub fn x_range(&self) -> (f64, f64) {
        self.x_range
    }

    /// The data range of the y-axis.
    #[must_use]
    pub fn y_range(&self) -> (f64, f64) {
        self.y_range
    }

    /// The pixel bounding box of the plot area.
    #[must_use]
    pub fn pixel_box(&self) -> (f64, f64, f64, f64) {
        self.pixel_box
    }

    /// The resolved plot panel in math-style canvas coordinates.
    #[must_use]
    pub fn panel_box(&self) -> PixelRect {
        let (x0, x1, y0, y1) = self.pixel_box;
        PixelRect::new(x0, x1, y0, y1)
    }

    /// Whether a data-space point lies within both resolved axis ranges.
    #[must_use]
    pub fn contains_data(&self, x: f64, y: f64) -> bool {
        x.is_finite()
            && y.is_finite()
            && x >= self.x_range.0
            && x <= self.x_range.1
            && y >= self.y_range.0
            && y <= self.y_range.1
    }
}

#[allow(clippy::float_cmp, reason = "exact domain endpoint identity")]
fn fraction(value: f64, range: (f64, f64)) -> f64 {
    if !value.is_finite() || !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        f64::NAN
    } else if value == range.0 {
        0.0
    } else if value == range.1 {
        1.0
    } else {
        let difference = range.1 - range.0;
        let offset = value - range.0;
        if difference.is_finite() && offset.is_finite() {
            offset / difference
        } else {
            let scale = value.abs().max(range.0.abs()).max(range.1.abs());
            ((value / scale) - (range.0 / scale)) / ((range.1 / scale) - (range.0 / scale))
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "single transformed 1D projection step for nonlinear scales, breaks and reversal"
)]
fn project_transformed_axis(
    value: f64,
    scale: &crate::coordinates::AxisScale,
    scaled_range: (f64, f64),
    reversed: bool,
    break_map: Option<&crate::coordinates::scale::PiecewiseBreakMap>,
    start: f64,
    end: f64,
    categories: Option<usize>,
) -> f64 {
    let Ok(scaled) = scale.forward(value) else {
        return f64::NAN;
    };
    let mut unit = if let Some(map) = break_map {
        let Some(f) = map.project_scaled(scaled) else {
            return f64::NAN;
        };
        f
    } else if !reversed && scale.is_linear() {
        return project_axis(value, scaled_range, start, end, categories);
    } else {
        fraction(scaled, scaled_range)
    };
    if !unit.is_finite() {
        return f64::NAN;
    }
    if reversed {
        unit = 1.0 - unit;
    }
    if !(0.0..=1.0).contains(&unit) {
        return start + unit * (end - start);
    }
    let position = (|| {
        let key = projection_key(unit, (0.0, 1.0))?;
        let (origin, span) = axis_quanta(start, end).ok()?;
        ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
    })();
    position.map_or(f64::NAN, |pos| pos as f64 / 1024.0)
}

#[allow(
    clippy::float_cmp,
    reason = "exact semantic band-edge and midpoint identity"
)]
fn project_axis(
    value: f64,
    range: (f64, f64),
    start: f64,
    end: f64,
    categories: Option<usize>,
) -> f64 {
    // Clipped marks still need extrapolated coordinates outside the data domain.
    if value < range.0 || value > range.1 {
        return start + fraction(value, range) * (end - start);
    }
    let position = (|| {
        let key = projection_key(value, range)?;
        let (origin, span) = axis_quanta(start, end).ok()?;
        if let Some(count) = categories {
            let denominator = (count as u128).checked_mul(2)?;
            let half_index = (fraction(value, range) * denominator as f64).round_ties_even();
            // Multiply before dividing: canonical category inputs i/2 in [0,n]
            // then reconstruct exactly. Jittered positions are not snapped to bands.
            let band_position = range.0 + half_index * (range.1 - range.0) / denominator as f64;
            if value == band_position {
                return ratio_position(origin, span, half_index as u128, denominator);
            }
        }
        ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
    })();
    // This public infallible API propagates invalid geometry to backend validation.
    position.map_or(f64::NAN, |position| position as f64 / 1024.0)
}

pub(super) fn axis_quanta(start: f64, end: f64) -> Result<(i64, i64), crate::Error> {
    let origin = crate::layout::kernel::nearest_spatial_quanta(start)?;
    let end = crate::layout::kernel::nearest_spatial_quanta(end)?;
    let span = end
        .checked_sub(origin)
        .filter(|span| *span >= 0)
        .ok_or_else(|| crate::Error::Render("axis span overflow or reversed edges".into()))?;
    Ok((origin, span))
}

#[allow(clippy::float_cmp, reason = "exact unit fraction endpoint")]
pub(super) fn projection_key(value: f64, range: (f64, f64)) -> Option<u64> {
    let fraction = fraction(value, range);
    if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    if fraction == 1.0 {
        return Some(u64::MAX);
    }
    let bits = fraction.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = (bits & ((1_u64 << 52) - 1)) | if exponent == 0 { 0 } else { 1_u64 << 52 };
    let shift = (1075 - exponent.max(1)) as u32;
    let numerator = u128::from(mantissa) * u128::from(u64::MAX);
    if shift >= 128 {
        return Some(0);
    }
    let quotient = numerator >> shift;
    let remainder = numerator & ((1_u128 << shift) - 1);
    let halfway = 1_u128 << (shift - 1);
    u64::try_from(
        quotient
            + u128::from(
                remainder > halfway || (remainder == halfway && !quotient.is_multiple_of(2)),
            ),
    )
    .ok()
}

/// Round the complete position, including the origin's parity at exact ties.
pub(super) fn ratio_position(
    origin: i64,
    span: i64,
    numerator: u128,
    denominator: u128,
) -> Option<i64> {
    let product = u128::try_from(span).ok()?.checked_mul(numerator)?;
    let quotient = product.checked_div(denominator)?;
    let remainder = product % denominator;
    let position = i128::from(origin).checked_add(i128::try_from(quotient).ok()?)?;
    let complement = denominator - remainder;
    i64::try_from(
        position
            + i128::from(remainder > complement || (remainder == complement && position % 2 != 0)),
    )
    .ok()
}

#[cfg(test)]
mod unproject_tests {
    use super::Projection;
    use crate::coordinates::{Aspect, AxisInterval, AxisScale};

    #[test]
    fn unproject_inverts_log_reversed_and_breaks() {
        let base = Projection::new((1.0, 100.0), (0.0, 10.0), (10.0, 210.0, 20.0, 120.0));
        let proj = base
            .with_axis_transforms(
                AxisScale::Log10,
                AxisScale::Linear,
                false,
                true,
                Vec::new(),
                vec![AxisInterval::open(4.0, 6.0).expect("open break")],
                Aspect::Auto,
            )
            .expect("valid axis transforms");
        let (px, py) = proj.project(10.0, 2.0);
        let (ux, uy) = proj.unproject(px, py).expect("invertible outside break");
        assert!((ux - 10.0).abs() < 1e-9);
        assert!((uy - 2.0).abs() < 1e-9);
        let gap = proj.y_gap_fractions()[0];
        let mid_gap_frac = 1.0 - f64::midpoint(gap.0, gap.1);
        let mid_gap_py = 20.0 + 100.0 * mid_gap_frac;
        assert!(proj.unproject(px, mid_gap_py).is_none());
    }
}
