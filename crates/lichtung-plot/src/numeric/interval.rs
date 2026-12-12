//! Directed binary64 enclosures for local geometric calculations.

#[derive(Clone, Copy)]
pub(crate) struct Interval {
    pub(crate) low: f64,
    pub(crate) high: f64,
}

impl Interval {
    pub(crate) const ZERO: Self = Self {
        low: 0.0,
        high: 0.0,
    };
    pub(crate) const ONE: Self = Self {
        low: 1.0,
        high: 1.0,
    };

    pub(crate) fn neg(self) -> Self {
        Self {
            low: -self.high,
            high: -self.low,
        }
    }

    pub(crate) fn add(self, other: Self) -> Self {
        if other.low == 0.0 && other.high == 0.0 {
            return self;
        }
        if self.low == 0.0 && self.high == 0.0 {
            return other;
        }
        Self {
            low: (self.low + other.low).next_down(),
            high: (self.high + other.high).next_up(),
        }
    }

    #[expect(
        clippy::float_cmp,
        reason = "only exact singleton identities preserve interval endpoints"
    )]
    pub(crate) fn mul(self, other: Self) -> Self {
        if (self.low == 0.0 && self.high == 0.0) || (other.low == 0.0 && other.high == 0.0) {
            return Self::ZERO;
        }
        if self.low == 1.0 && self.high == 1.0 {
            return other;
        }
        if other.low == 1.0 && other.high == 1.0 {
            return self;
        }
        if self.low == -1.0 && self.high == -1.0 {
            return other.neg();
        }
        if other.low == -1.0 && other.high == -1.0 {
            return self.neg();
        }
        let products = [
            self.low * other.low,
            self.low * other.high,
            self.high * other.low,
            self.high * other.high,
        ];
        Self {
            low: products
                .into_iter()
                .fold(f64::INFINITY, f64::min)
                .next_down(),
            high: products
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max)
                .next_up(),
        }
    }

    #[expect(
        clippy::float_cmp,
        reason = "only an exact singleton identity preserves interval endpoints"
    )]
    pub(crate) fn div_positive(self, other: Self) -> Self {
        debug_assert!(other.low > 0.0);
        if other.low == 1.0 && other.high == 1.0 {
            return self;
        }
        self.mul(Self {
            low: (1.0 / other.high).next_down(),
            high: (1.0 / other.low).next_up(),
        })
    }

    pub(crate) fn sqrt(self) -> Self {
        Self {
            low: self.low.sqrt().next_down(),
            high: self.high.sqrt().next_up(),
        }
    }
}
