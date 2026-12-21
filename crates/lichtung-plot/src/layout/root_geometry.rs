//! Exact authored paper sizes, layout budgets and device sampling geometry.

use num_bigint::{BigInt, BigUint};

use crate::{output::PngSizing, Error, Result};

const CSS_PIXELS_PER_INCH: u32 = 96;

/// Absolute publication units. A point is 1/72 inch (CSS/PDF point).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeUnit {
    /// International inch.
    Inch,
    /// Centimeter (2.54 per inch).
    Centimeter,
    /// Millimeter (25.4 per inch).
    Millimeter,
    /// CSS or PDF point, not a TeX point.
    Point,
}

impl SizeUnit {
    const fn css_ratio(self) -> (u32, u32) {
        match self {
            Self::Inch => (CSS_PIXELS_PER_INCH, 1),
            Self::Centimeter => (4800, 127),
            Self::Millimeter => (480, 127),
            Self::Point => (4, 3),
        }
    }

    pub(crate) const fn suffix(self) -> &'static str {
        match self {
            Self::Inch => "in",
            Self::Centimeter => "cm",
            Self::Millimeter => "mm",
            Self::Point => "pt",
        }
    }
}

/// The original physical size request of an uncropped frozen page.
///
/// Width and height are the exact represented author inputs, in the selected
/// unit. They are independent of layout quantization and raster density.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicalSize {
    width: u64,
    height: u64,
    unit: SizeUnit,
}

impl PhysicalSize {
    /// The authored width in `unit()`.
    #[must_use]
    pub const fn width(&self) -> f64 {
        f64::from_bits(self.width)
    }

    /// The authored height in `unit()`.
    #[must_use]
    pub const fn height(&self) -> f64 {
        f64::from_bits(self.height)
    }

    /// The authored absolute publication unit.
    #[must_use]
    pub const fn unit(&self) -> SizeUnit {
        self.unit
    }

    fn exact_lengths(self, [left, right, top, bottom]: [f64; 4]) -> Result<[ExactLength; 2]> {
        let (numerator, denominator) = self.unit.css_ratio();
        let length = |value, before, after| -> Result<ExactLength> {
            let mut length = ExactLength::binary64(value)?;
            length.numerator *= numerator;
            // CSS padding and the authored binary64 value share the same
            // 2^-1074 quantum. Add both edges before any device rounding.
            for edge in [before, after] {
                if edge != 0. {
                    length.numerator += ExactLength::binary64(edge)?.numerator * denominator;
                }
            }
            length.denominator *= denominator;
            Ok(length)
        };
        Ok([
            length(self.width(), left, right)?,
            length(self.height(), top, bottom)?,
        ])
    }
}

/// Exact mathematical CSS length; scratch arithmetic is bounded by the
/// original finite binary64 operands and the small absolute-unit ratios.
struct ExactLength {
    numerator: BigUint,
    denominator: BigUint,
}

impl ExactLength {
    fn binary64(value: f64) -> Result<Self> {
        if !value.is_finite() || value <= 0.0 {
            return Err(Error::Render(
                "page and device dimensions must be positive and finite".into(),
            ));
        }
        Ok(Self {
            numerator: crate::numeric::binary::units(value)?.into_parts().1,
            denominator: BigUint::from(1_u8) << 1074,
        })
    }

    fn rounded(&self) -> Result<f64> {
        crate::numeric::binary::signed_ratio(
            BigInt::from(self.numerator.clone()),
            self.denominator.clone(),
        )
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the layout budget is bounded by u32::MAX CSS pixels in spatial quanta"
    )]
    fn layout_budget(&self) -> Result<f64> {
        if self.numerator > &self.denominator * u32::MAX {
            return Err(Error::Render(
                "physical page exceeds the layout coordinate range".into(),
            ));
        }
        let quanta =
            u64::try_from((&self.numerator << 10_usize) / &self.denominator).map_err(|_| {
                Error::Render("physical page exceeds the layout coordinate range".into())
            })?;
        Ok(quanta as f64 / 1024.0)
    }

    fn raster_dimension(&self, scale: &Self, dpi: bool) -> Result<u32> {
        let numerator = &self.numerator * &scale.numerator;
        let mut denominator = &self.denominator * &scale.denominator;
        if dpi {
            denominator *= CSS_PIXELS_PER_INCH;
        }
        round_pixels(numerator, &denominator, false)
    }

    fn companion(&self, fixed: &Self, pixels: u32) -> Result<u32> {
        let numerator = &self.numerator * &fixed.denominator * pixels;
        let denominator = &self.denominator * &fixed.numerator;
        round_pixels(numerator, &denominator, true)
    }
}

fn round_pixels(numerator: BigUint, denominator: &BigUint, ceil: bool) -> Result<u32> {
    let quotient = &numerator / denominator;
    let remainder = numerator % denominator;
    let increment = if ceil {
        remainder.bits() != 0
    } else {
        (&remainder << 1_usize) >= *denominator
    };
    u32::try_from(quotient + u32::from(increment))
        .map_err(|_| Error::Render("computed PNG dimensions exceed the conversion limit".into()))
}

/// PNG pHYs is integer pixels per meter. An inch is exactly 127/5000 m.
pub(crate) fn dpi_to_pixels_per_meter(dpi: f64) -> Result<u32> {
    let density = ExactLength::binary64(dpi)?;
    let pixels = round_pixels(
        density.numerator * 5000_u32,
        &(density.denominator * 127_u32),
        false,
    )
    .map_err(|_| Error::Render(format!("png dpi is too large to encode: {dpi}").into()))?;
    if pixels == 0 {
        return Err(Error::Render(
            format!("png dpi is too small to encode: {dpi}").into(),
        ));
    }
    Ok(pixels)
}

/// Authored page sizing before layout. CSS requests retain recipe precision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeRequest {
    /// Exact CSS width with measured height.
    Width(f64),
    /// Exact CSS height at natural width.
    Height(f64),
    /// Upper bound on natural CSS width.
    MaxWidth(u32),
    /// Exact CSS width and height.
    Size(f64, f64),
    /// Exact physical page, in the original publication unit.
    Physical(PhysicalSize),
}

impl super::RootRequest {
    pub(crate) fn authored(self) -> Option<SizeRequest> {
        Some(match self {
            Self::Natural => return None,
            Self::ExactWidth(w) => SizeRequest::Width(f64::from_bits(w)),
            Self::ExactHeight(h) => SizeRequest::Height(f64::from_bits(h)),
            Self::MaxWidth(w) => SizeRequest::MaxWidth(w),
            Self::ExactSize(size) => {
                if let Some(page) = size.physical_size() {
                    SizeRequest::Physical(page)
                } else {
                    let [w, h] = size.viewport.map(f64::from_bits);
                    SizeRequest::Size(w, h)
                }
            }
        })
    }
}

/// One immutable root geometry. The viewport is the actual CSS page size;
/// the layout budget is the largest inward quantum-aligned rectangle. The
/// residual belongs to the root, never to a raster target or child allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RootSize {
    viewport: [u64; 2],
    budget: [u64; 2],
    source: PageSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PageSource {
    Css,
    Physical(PhysicalSize),
    Padded(PhysicalSize, [u64; 4]),
}

impl RootSize {
    pub(crate) fn new(width: impl Into<f64>, height: impl Into<f64>) -> Self {
        Self::css(width.into(), height.into())
    }

    pub(crate) const fn css(width: f64, height: f64) -> Self {
        Self {
            viewport: [width.to_bits(), height.to_bits()],
            budget: [
                ((width * 1024.0).floor() / 1024.0).to_bits(),
                ((height * 1024.0).floor() / 1024.0).to_bits(),
            ],
            source: PageSource::Css,
        }
    }

    pub(crate) fn with_unit(width: f64, height: f64, unit: SizeUnit) -> Result<Self> {
        let physical = PhysicalSize {
            width: width.to_bits(),
            height: height.to_bits(),
            unit,
        };
        Self::from_physical(physical, [0.; 4])
    }

    fn from_physical(physical: PhysicalSize, padding: [f64; 4]) -> Result<Self> {
        let [x, y] = physical.exact_lengths(padding)?;
        let size = Self {
            viewport: [x.rounded()?.to_bits(), y.rounded()?.to_bits()],
            budget: [x.layout_budget()?.to_bits(), y.layout_budget()?.to_bits()],
            source: if padding.iter().all(|&value| value == 0.) {
                PageSource::Physical(physical)
            } else {
                PageSource::Padded(physical, padding.map(f64::to_bits))
            },
        };
        size.dimensions()?;
        Ok(size)
    }

    pub(crate) fn dimensions(self) -> Result<(f64, f64)> {
        let [width, height] = self.viewport.map(f64::from_bits);
        let valid = |value: f64| value.is_finite() && value > 0.0 && value <= f64::from(u32::MAX);
        if !valid(width)
            || !valid(height)
            || !self.budget.map(f64::from_bits).into_iter().all(valid)
        {
            return Err(Error::Render(
                "layout root dimensions must be finite, positive and representable".into(),
            ));
        }
        Ok((width, height))
    }

    pub(crate) fn layout_dimensions(self) -> Result<(f64, f64)> {
        self.dimensions()?;
        let [width, height] = self.budget.map(f64::from_bits);
        Ok((width, height))
    }

    /// Finish a root's content-driven height, or retain its original exact
    /// viewport after proving the measured frame stays inside its inward budget.
    pub(crate) fn finish_height(self, height: f64, automatic: bool) -> Result<Self> {
        if automatic {
            return Ok(Self::new(
                self.dimensions()?.0,
                super::kernel::root_dimension(height)?,
            ));
        }
        let budget = self.layout_dimensions()?.1;
        if height <= 0.0
            || super::kernel::ceil_spatial_quanta(height)?
                > super::kernel::ceil_spatial_quanta(budget)?
        {
            return Err(Error::Render(
                "measured content exceeds the exact root height".into(),
            ));
        }
        Ok(self)
    }

    pub(crate) const fn physical_size(self) -> Option<PhysicalSize> {
        match self.source {
            PageSource::Physical(size) => Some(size),
            _ => None,
        }
    }

    /// Preserve original unit ratios when publication extends the full page.
    pub(crate) fn padded(self, padding: [f64; 4]) -> Result<Self> {
        if padding.iter().all(|&value| value == 0.) {
            return Ok(self);
        }
        if let Some(physical) = self.physical_size() {
            return Self::from_physical(physical, padding);
        }
        let [width, height] = self.viewport.map(f64::from_bits);
        let [left, right, top, bottom] = padding;
        Ok(Self::css(width + left + right, height + top + bottom))
    }

    fn exact_lengths(self) -> Result<[ExactLength; 2]> {
        match self.source {
            PageSource::Physical(size) => size.exact_lengths([0.; 4]),
            PageSource::Padded(size, padding) => size.exact_lengths(padding.map(f64::from_bits)),
            PageSource::Css => {
                let (width, height) = self.dimensions()?;
                Ok([
                    ExactLength::binary64(width)?,
                    ExactLength::binary64(height)?,
                ])
            }
        }
    }

    /// Equal rounded CSS viewports can still straddle a device rounding tie.
    pub(crate) fn same_dimensions(self, other: Self) -> Result<bool> {
        if self == other {
            return Ok(true);
        }
        Ok(self
            .exact_lengths()?
            .into_iter()
            .zip(other.exact_lengths()?)
            .all(|(a, b)| a.numerator * b.denominator == b.numerator * a.denominator))
    }

    /// Convert the exact lengths (including any padding) before rounding
    /// either dimension to binary64. The CSS viewport is already rounded.
    pub(crate) fn point_dimensions(self) -> Result<(f64, f64)> {
        let (css, points) = SizeUnit::Point.css_ratio();
        let convert = |mut length: ExactLength| {
            length.numerator *= points;
            length.denominator *= css;
            length.rounded()
        };
        let [width, height] = self.exact_lengths()?;
        Ok((convert(width)?, convert(height)?))
    }

    /// Sample this exact aspect ratio at a new physical width. Keep both the
    /// device width and the proportional height unrounded until the last step.
    pub(crate) fn raster_dimensions_at_width(
        self,
        width: f64,
        unit: SizeUnit,
        dpi: f64,
    ) -> Result<(u32, u32)> {
        let [x, y] = self.exact_lengths()?;
        let (num, den) = unit.css_ratio();
        let mut target = ExactLength::binary64(width)?;
        target.numerator *= num;
        target.denominator *= den;
        let height = ExactLength {
            numerator: &target.numerator * y.numerator * x.denominator,
            denominator: &target.denominator * y.denominator * x.numerator,
        };
        let density = ExactLength::binary64(dpi)?;
        Ok((
            target.raster_dimension(&density, true)?,
            height.raster_dimension(&density, true)?,
        ))
    }

    pub(crate) fn raster_dimensions(self, sizing: PngSizing) -> Result<(u32, u32)> {
        let [x, y] = self.exact_lengths()?;
        match sizing {
            PngSizing::Width(width) => Ok((width, y.companion(&x, width)?)),
            PngSizing::Height(height) => Ok((x.companion(&y, height)?, height)),
            PngSizing::Source | PngSizing::Scale(_) | PngSizing::Dpi(_) => {
                let scale = match sizing {
                    PngSizing::Source => 1.0,
                    PngSizing::Scale(scale) | PngSizing::Dpi(scale) => scale,
                    _ => unreachable!("scale-based raster sizing"),
                };
                let scale = ExactLength::binary64(scale)?;
                let dpi = matches!(sizing, PngSizing::Dpi(_));
                Ok((
                    x.raster_dimension(&scale, dpi)?,
                    y.raster_dimension(&scale, dpi)?,
                ))
            }
        }
    }

    // The target supplies both rounded dimensions. Admit a pair if a
    // uniform sampling scale can give it, or if it is the exact pair from
    // one dimension plus the existing outward companion rounding.
    pub(crate) fn supports_raster_dimensions(self, width: u32, height: u32) -> Result<bool> {
        let [x_length, y_length] = self.exact_lengths()?;
        let x = &x_length.numerator * &y_length.denominator;
        let y = &y_length.numerator * &x_length.denominator;
        let w = u64::from(width);
        let h = u64::from(height);
        if w == 0 || h == 0 {
            return Ok(false);
        }
        let nearest = &y * (2 * w - 1) < &x * (2 * h + 1) && &x * (2 * h - 1) < &y * (2 * w + 1);
        let by_width = &x * (h - 1) < &y * w && &y * w <= &x * h;
        let by_height = &y * (w - 1) < &x * h && &x * h <= &y * w;
        Ok(nearest || by_width || by_height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_mathematical_units_and_inward_budget_preserve_exact_ratios() {
        let reference = RootSize::with_unit(50.0, 100.0, SizeUnit::Inch).unwrap();
        for (width, height, unit) in [
            (127.0, 254.0, SizeUnit::Centimeter),
            (1270.0, 2540.0, SizeUnit::Millimeter),
            (3600.0, 7200.0, SizeUnit::Point),
        ] {
            let size = RootSize::with_unit(width, height, unit).unwrap();
            assert_eq!(size.dimensions().unwrap(), reference.dimensions().unwrap());
            assert_eq!(
                size.raster_dimensions(PngSizing::Width(700)).unwrap(),
                (700, 1400)
            );
        }
        let below_inch = f64::from_bits(72.0_f64.to_bits() - 1);
        let size = RootSize::with_unit(below_inch, 144.0, SizeUnit::Point).unwrap();
        assert!(size.layout_dimensions().unwrap().0 < 96.0);
        assert_eq!(
            size.raster_dimensions(PngSizing::Source).unwrap(),
            (96, 192)
        );
        assert!(size.finish_height(192.0 + 1.0 / 1024.0, false).is_err());
    }

    #[test]
    fn exact_pixel_and_density_ties_do_not_use_epsilon() {
        for (width, expected) in [
            (f64::from_bits(769.0_f64.to_bits() - 1), 1922),
            (769.0, 1923),
            (f64::from_bits(769.0_f64.to_bits() + 1), 1923),
        ] {
            let size = RootSize::with_unit(width, 288.0, SizeUnit::Point).unwrap();
            assert_eq!(
                size.raster_dimensions(PngSizing::Dpi(180.0)).unwrap(),
                (expected, 720)
            );
        }
        let density_tie = 7.9375_f64;
        assert_eq!(
            dpi_to_pixels_per_meter(f64::from_bits(density_tie.to_bits() - 1)).unwrap(),
            312
        );
        assert_eq!(dpi_to_pixels_per_meter(density_tie).unwrap(), 313);
    }
}
