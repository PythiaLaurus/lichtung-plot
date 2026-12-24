use crate::{Error, Result};
use std::{fmt, time::Duration};

pub(crate) const fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Exact seconds for one occurrence or a cumulative frame boundary.
///
/// Supply a positive [`Duration`] directly to frame constructors, or use
/// `FrameDuration::from_ratio(1, 30)?` for a hold that needs fractional
/// nanoseconds. The upper bound remains [`Duration::MAX`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDuration {
    numerator: u128,
    denominator: u64,
}

impl FrameDuration {
    pub(crate) const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    /// Convert whole nanoseconds without losing precision, including in constants.
    pub const fn from_duration(value: Duration) -> Self {
        Self::reduced(value.as_nanos(), 1_000_000_000)
    }

    /// Construct positive seconds, reducing the fraction to lowest terms.
    pub fn from_ratio(numerator: u128, denominator: u64) -> Result<Self> {
        if numerator == 0 || denominator == 0 {
            return Err(Error::Data(
                "frame duration needs a positive numerator and denominator".into(),
            ));
        }
        Self::bounded(numerator, denominator)
            .ok_or_else(|| Error::Data("frame duration exceeds Duration::MAX".into()))
    }

    fn bounded(numerator: u128, denominator: u64) -> Option<Self> {
        // MAX = 2^64 - 1/10^9 seconds. Both products fit even at u64::MAX.
        let d = u128::from(denominator);
        if numerator > (d << 64) - d.div_ceil(1_000_000_000) {
            return None;
        }
        Some(Self::reduced(numerator, denominator))
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the gcd divides the nonzero u64 denominator"
    )]
    const fn reduced(n: u128, d: u64) -> Self {
        let factor = gcd(n, d as u128);
        Self {
            numerator: n / factor,
            denominator: d / factor as u64,
        }
    }

    /// Numerator of the reduced duration in seconds.
    pub const fn numerator(self) -> u128 {
        self.numerator
    }
    /// Denominator of the reduced duration in seconds.
    pub const fn denominator(self) -> u64 {
        self.denominator
    }
    /// Whether this is zero. Frame constructors reject zero holds.
    pub const fn is_zero(self) -> bool {
        self.numerator == 0
    }

    /// Approximate seconds for display. Use the integer components for timing.
    #[expect(
        clippy::cast_precision_loss,
        reason = "explicit floating-point readback"
    )]
    pub fn as_secs_f64(self) -> f64 {
        let d = u128::from(self.denominator);
        (self.numerator / d) as f64 + (self.numerator % d) as f64 / self.denominator as f64
    }

    /// Exact whole nanoseconds. Fails if conversion would round.
    pub fn as_nanos(self) -> Result<u128> {
        self.ticks(1_000_000_000).ok_or_else(|| {
            Error::Data(
                format!("frame duration {self}s is not a whole number of nanoseconds").into(),
            )
        })
    }

    /// Exact conversion to a standard duration, with no rounding.
    pub fn to_duration(self) -> Result<Duration> {
        let ns = self.as_nanos()?;
        Ok(Duration::new(
            u64::try_from(ns / 1_000_000_000).expect("bounded duration"),
            u32::try_from(ns % 1_000_000_000).expect("subsecond remainder"),
        ))
    }

    pub(crate) fn checked_add(self, other: Self) -> Option<Self> {
        let d = self.denominator;
        let e = other.denominator;
        let factor = u64::try_from(gcd(d.into(), e.into())).ok()?;
        let Some(common) = (d / factor).checked_mul(e) else {
            // Cancellation in the sum can still leave a representable
            // boundary even when its unreduced denominator exceeds u64.
            use num_rational::BigRational;
            use num_traits::ToPrimitive;
            let rational = |t: Self| BigRational::new_raw(t.numerator.into(), t.denominator.into());
            let sum = rational(self) + rational(other);
            return Self::bounded(sum.numer().to_u128()?, sum.denom().to_u64()?);
        };
        let a = self.numerator.checked_mul((e / factor).into())?;
        let b = other.numerator.checked_mul((d / factor).into())?;
        Self::bounded(a.checked_add(b)?, common)
    }

    // For reduced fractions an integral sample delta exists iff the
    // denominator divides the timescale. Divide first to keep products small.
    pub(crate) fn ticks(self, scale: u32) -> Option<u128> {
        let scale = u64::from(scale);
        scale
            .is_multiple_of(self.denominator)
            .then(|| self.numerator * u128::from(scale / self.denominator))
    }

    pub(crate) fn common_scale(self, scale: u32) -> Option<u32> {
        let d = u32::try_from(self.denominator).ok()?;
        (scale / u32::try_from(gcd(scale.into(), d.into())).ok()?).checked_mul(d)
    }
}

impl From<Duration> for FrameDuration {
    fn from(value: Duration) -> Self {
        Self::from_duration(value)
    }
}

impl TryFrom<FrameDuration> for Duration {
    type Error = Error;
    fn try_from(value: FrameDuration) -> Result<Self> {
        value.to_duration()
    }
}

impl fmt::Display for FrameDuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}
