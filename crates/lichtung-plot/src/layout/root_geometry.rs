//! Exact authored paper sizes, layout budgets and device sampling geometry.

use num_bigint::{BigInt, BigUint};

use crate::{output::PngSizing, Error, Result};

const CSS_PIXELS_PER_INCH: u32 = 96;

/// Absolute publication units. A point is 1/72 inch (CSS/PDF point).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    fn exact_lengths(self) -> Result<[ExactLength; 2]> {
        let (numerator, denominator) = self.unit.css_ratio();
        let length = |value| -> Result<ExactLength> {
            let mut length = ExactLength::binary64(value)?;
            length.numerator *= numerator;
            length.denominator *= denominator;
            Ok(length)
        };
        Ok([length(self.width())?, length(self.height())?])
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

/// One immutable root geometry. The viewport is the actual CSS page size;
/// the layout budget is the largest inward quantum-aligned rectangle. The
/// residual belongs to the root, never to a raster target or child allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RootSize {
    viewport: [u64; 2],
    budget: [u64; 2],
    physical: Option<PhysicalSize>,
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
            physical: None,
        }
    }

    pub(crate) fn with_unit(width: f64, height: f64, unit: SizeUnit) -> Result<Self> {
        let physical = PhysicalSize {
            width: width.to_bits(),
            height: height.to_bits(),
            unit,
        };
        let [x, y] = physical.exact_lengths()?;
        let size = Self {
            viewport: [x.rounded()?.to_bits(), y.rounded()?.to_bits()],
            budget: [x.layout_budget()?.to_bits(), y.layout_budget()?.to_bits()],
            physical: Some(physical),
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
        self.physical
    }

    fn exact_lengths(self) -> Result<[ExactLength; 2]> {
        if let Some(physical) = self.physical {
            physical.exact_lengths()
        } else {
            let (width, height) = self.dimensions()?;
            Ok([
                ExactLength::binary64(width)?,
                ExactLength::binary64(height)?,
            ])
        }
    }

    pub(crate) fn validate_raster_source(self, max_axis: u32, max_pixels: u32) -> Result<()> {
        use crate::errors::{
            BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase,
        };
        let [x, y] = self.exact_lengths()?;
        let ceiling = |numerator: &BigUint, denominator: &BigUint| -> Result<u128> {
            u128::try_from((numerator + denominator - 1_u32) / denominator).map_err(|_| {
                Error::Render("PNG source extent exceeds integer resource accounting".into())
            })
        };
        let refused = |resource, required, limit, message| {
            Error::Render(
                Diagnostic::new(
                    DiagnosticKind::BudgetExceeded {
                        resource,
                        required,
                        limit,
                    },
                    message,
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Write)),
            )
        };
        if x.numerator > &x.denominator * max_axis || y.numerator > &y.denominator * max_axis {
            let (width, height) = self.dimensions()?;
            let required =
                ceiling(&x.numerator, &x.denominator)?.max(ceiling(&y.numerator, &y.denominator)?);
            return Err(refused(BudgetResource::RasterDimension, required, u128::from(max_axis),
                format!("PNG scene dimensions {width}x{height} exceed the {max_axis}-pixel conversion limit")));
        }
        let numerator = &x.numerator * &y.numerator;
        let denominator = &x.denominator * &y.denominator;
        if numerator > &denominator * max_pixels {
            return Err(refused(
                BudgetResource::Pixels,
                ceiling(&numerator, &denominator)?,
                u128::from(max_pixels),
                format!("PNG scene work exceeds the {max_pixels}-pixel conversion limit"),
            ));
        }
        Ok(())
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
    fn exact_pixel_ties_and_source_boundaries_do_not_use_epsilon() {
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
        let limit = RootSize::with_unit(24_576.0, 72.0, SizeUnit::Point).unwrap();
        limit.validate_raster_source(32_768, 100_000_000).unwrap();
        let beyond = RootSize::with_unit(
            f64::from_bits(24_576.0_f64.to_bits() + 1),
            72.0,
            SizeUnit::Point,
        )
        .unwrap();
        assert!(beyond.validate_raster_source(32_768, 100_000_000).is_err());
        let density_tie = 7.9375_f64;
        assert_eq!(
            dpi_to_pixels_per_meter(f64::from_bits(density_tie.to_bits() - 1)).unwrap(),
            312
        );
        assert_eq!(dpi_to_pixels_per_meter(density_tie).unwrap(), 313);
    }
}
