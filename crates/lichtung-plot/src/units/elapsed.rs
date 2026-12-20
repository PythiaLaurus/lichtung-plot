//! Fixed elapsed measurements on the native integer nanosecond grid.
use super::{error, IntoUnit, Quantity, Result, Unit};
use crate::data::{Duration, ExactInteger};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
use std::sync::LazyLock;

static NANOS: LazyLock<Unit> =
    LazyLock::new(|| Unit::parse("ns").expect("standard nanosecond definition"));

impl Unit {
    fn duration_scale(&self) -> Result<BigRational> {
        let form = &self.0.form;
        // A logarithmic level can share the dimension and kind of its
        // reference. Its numeric readings are never linear elapsed counts.
        if self.log_kind().is_some() || !self.is_compatible(&NANOS) || !form.offset.is_zero() {
            return Err(error(format!(
                "expected a fixed elapsed time unit, got {:?}",
                self.expression()
            )));
        }
        form.scale
            .quotient(&NANOS.0.form.scale)?
            .as_rational()
            .cloned()
            .ok_or_else(|| {
                error(format!(
                    "duration requires a rational scale: {:?}",
                    self.expression()
                ))
            })
    }
}

impl Duration {
    // At a half tick the final coordinate (origin + elapsed) must be even.
    // A nonzero interval must never silently become a zero step.
    pub(crate) fn rounded_offset(nanos: &BigRational, origin: i128) -> Result<Self> {
        let mut whole = nanos.to_integer();
        let remainder = nanos.numer() % nanos.denom();
        let twice = remainder.abs() << 1_usize;
        if twice > *nanos.denom() || (twice == *nanos.denom() && whole.bit(0) != (origin & 1 != 0))
        {
            whole += remainder.signum();
        }
        if whole.is_zero() && !nanos.is_zero() {
            return Err(error("nonzero duration rounds to zero nanoseconds"));
        }
        whole
            .to_i128()
            .map(Duration::from_nanos)
            .ok_or_else(|| error("elapsed duration exceeds exact nanosecond range"))
    }

    /// Convert an integral measurement without passing through binary64.
    /// Fractional nanoseconds round once to nearest, ties to even. A nonzero
    /// interval rounding to zero or a result outside the signed range fails.
    pub fn from_unit(value: i128, unit: impl IntoUnit) -> Result<Self> {
        Self::from_ratio(value, 1, unit)
    }

    /// Convert a signed fraction in a fixed rational time unit using the
    /// same rounding rule as [`Self::from_unit`].
    pub fn from_ratio(numerator: i128, denominator: i128, unit: impl IntoUnit) -> Result<Self> {
        if denominator == 0 {
            return Err(error("duration denominator cannot be zero"));
        }
        let ratio = BigRational::new(numerator.into(), denominator.into());
        Self::rounded_offset(&(ratio * unit.into_unit()?.duration_scale()?), 0)
    }

    /// Return the exact integer count, rejecting fractional or out-of-range counts.
    pub fn whole_units(self, unit: impl IntoUnit) -> Result<i128> {
        let scale = unit.into_unit()?.duration_scale()?;
        let count = BigInt::from(self.nanoseconds()) * scale.denom();
        if !(&count % scale.numer()).is_zero() {
            return Err(error(
                "duration is not a whole number of the requested unit",
            ));
        }
        (count / scale.numer())
            .to_i128()
            .ok_or_else(|| error("elapsed count exceeds signed 128-bit range"))
    }

    /// Convert the exact nanosecond count directly to the requested unit.
    /// Only the final quantity is rounded to binary64.
    pub fn to_quantity(self, unit: impl IntoUnit) -> Result<Quantity> {
        let unit = unit.into_unit()?;
        unit.duration_scale()?;
        let value = NANOS
            .converter_to(&unit)?
            .convert_integer(&ExactInteger::from(self.nanoseconds()))?;
        Quantity::new(value, unit)
    }
}

impl Quantity {
    /// Convert a fixed elapsed measurement to the nearest native nanosecond
    /// (ties to even). The original binary64 value enters as an exact fraction.
    pub fn to_duration(&self) -> Result<Duration> {
        let ratio = BigRational::from_float(self.value()).expect("finite quantity");
        Duration::rounded_offset(&(ratio * self.unit().duration_scale()?), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{Equivalency, UnitRegistry};

    #[test]
    fn elapsed_counts_reject_logarithmic_seconds_in_both_directions() -> Result<()> {
        let level = Unit::log_level(
            "dB",
            Quantity::new(1., "s")?,
            crate::units::LogKind::Amplitude,
        )?;
        let second = Duration::from_secs(1);
        assert!(level.is_compatible(&NANOS));
        assert!(Duration::from_unit(1, &level).is_err());
        assert!(Duration::from_ratio(1, 2, &level).is_err());
        assert!(second.whole_units(&level).is_err());
        assert!(second.to_quantity(&level).is_err());
        assert!(Quantity::new(0., &level)?.to_duration().is_err());
        assert_eq!(Quantity::new(0., &level)?.to("s")?.to_duration()?, second);
        Ok(())
    }

    #[test]
    fn fixed_years_and_calendar_units_are_distinct() -> Result<()> {
        let month = Unit::parse("month")?;
        let day = Duration::from_secs(86_400);
        assert!(Duration::from_unit(1, &month).is_err());
        assert!(Duration::from_ratio(1, 2, &month).is_err());
        assert!(day.whole_units(&month).is_err());
        assert!(day.to_quantity(&month).is_err());
        assert!(Quantity::new(1., &month)?.to_duration().is_err());
        assert!(Unit::parse("year").is_err());
        for name in ["yr", "julian_year"] {
            let year = Duration::from_unit(1, name)?;
            assert_eq!(year.whole_units("s")?, 31_557_600);
            assert_eq!(year.whole_units(name)?, 1);
            assert_eq!(year.to_quantity(name)?.to_duration()?, year);
            assert_eq!(year, Duration::from_ratio(1461, 4, "day")?);
        }
        Ok(())
    }

    #[test]
    fn exact_elapsed_counts_and_the_final_binary_rounding() -> Result<()> {
        let raw = 1_800_000_000_000_000_120;
        let elapsed = Duration::from_unit(raw, "ns")?;
        assert_eq!(elapsed.whole_units("ns")?, raw);
        assert_eq!(
            elapsed.to_quantity("s")?.value().to_bits(),
            1_800_000_000.000_000_2_f64.to_bits()
        );
        assert!(elapsed.whole_units("s").is_err());
        for n in [i128::MIN, i128::MAX] {
            assert_eq!(Duration::from_unit(n, "ns")?.nanoseconds(), n);
            assert!(Duration::from_unit(n, "ms").is_err());
        }
        let registry = UnitRegistry::standard().define("sample", Quantity::new(0.125, "ms")?)?;
        let step = registry.parse("sample")?;
        let period = Duration::from_unit(8, &step)?;
        assert_eq!(period.whole_units(step)?, 8);
        assert_eq!(
            period,
            Quantity::new(1., "kHz")?
                .to_with("ms", Equivalency::period_frequency())?
                .to_duration()?
        );
        assert_eq!(Duration::from_unit(1, "day")?, Duration::from_secs(86_400));
        Ok(())
    }

    #[test]
    fn rational_measurements_round_once_and_reject_invalid_steps() -> Result<()> {
        for (n, rounded) in [(3, 2), (5, 2), (-3, -2), (-5, -2), (7, 4)] {
            assert_eq!(Duration::from_ratio(n, 2, "ns")?.nanoseconds(), rounded);
        }
        // The represented binary64 is slightly above the 2.5 ns midpoint.
        assert_eq!(Quantity::new(2.5e-9, "s")?.to_duration()?.nanoseconds(), 3);
        assert_eq!(
            Duration::from_ratio(1, -3, "min")?,
            Duration::from_secs(-20)
        );
        assert!(Duration::from_ratio(1, 0, "s").is_err());
        assert!(Duration::from_ratio(1, 2, "ns").is_err());
        assert!(Quantity::new(f64::MAX, "h")?.to_duration().is_err());
        for bad in ["Hz", "m", "month", "year", "UTC", "days since 1970-01-01"] {
            assert!(Duration::from_unit(1, bad).is_err(), "{bad}");
            assert!(Duration::from_secs(1).to_quantity(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
