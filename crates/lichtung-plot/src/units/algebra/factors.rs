//! Cancel shared factors of deferred positive rational powers. Factoring
//! into primes is unnecessary: pairwise coprime bases suffice.
use super::{integer, Power, Scale, Q};
use crate::Result;
use num_bigint::BigInt;
use num_traits::{One, ToPrimitive, Zero};
use std::collections::BTreeMap;

#[derive(Default)]
struct Product(BTreeMap<BigInt, Q>);

impl Product {
    fn push(&mut self, base: BigInt, exponent: Q) {
        if base.is_one() || exponent.is_zero() {
            return;
        }
        let combined = self.0.entry(base).or_insert_with(Q::zero);
        *combined += exponent;
    }

    fn rational(&mut self, q: &Q, exponent: Power) {
        let power = Q::new((*exponent.numer()).into(), (*exponent.denom()).into());
        self.push(q.numer().clone(), power.clone());
        self.push(q.denom().clone(), -power);
    }

    // Pull out all whole copies of a common divisor in logarithmically
    // many steps, even when one operand already contains a large power.
    fn split(&mut self, mut n: BigInt, power: &Q, divisor: &BigInt) -> Result<()> {
        let mut powers = vec![divisor.clone()];
        while powers.last().expect("first factor").bits() <= n.bits() / 2 + 1 {
            crate::operation::check()?;
            let next = powers.last().expect("first factor").pow(2);
            if (&n % &next) != BigInt::ZERO {
                break;
            }
            powers.push(next);
        }
        let mut count = BigInt::ZERO;
        for factor in powers.into_iter().rev() {
            crate::operation::check()?;
            count <<= 1;
            if (&n % &factor).is_zero() {
                n /= factor;
                count += 1;
            }
        }
        self.push(n, power.clone());
        self.push(divisor.clone(), power * count);
        Ok(())
    }

    fn reduce(mut self) -> Result<Self> {
        let mut done = Self::default();
        'next: while let Some((a, p)) = self.0.pop_first() {
            if p.is_zero() {
                continue;
            }
            for b in done.0.keys() {
                crate::operation::check()?;
                // Reduction of a/b divides both integers by their gcd.
                let ratio = Q::new(a.clone(), b.clone());
                if ratio.numer() != &a {
                    let divisor = &a / ratio.numer();
                    let (b, q) = done.0.remove_entry(&b.clone()).expect("existing base");
                    self.split(a, &p, &divisor)?;
                    self.split(b, &q, &divisor)?;
                    continue 'next;
                }
            }
            done.push(a, p);
        }
        Ok(done)
    }
}

impl Scale {
    pub(in crate::units) fn cancel_factors(&mut self) -> Result<()> {
        if self.deferred.is_empty() || (self.deferred.len() == 1 && self.radicand.is_one()) {
            return Ok(());
        }
        let mut product = Product::default();
        product.rational(&self.radicand, Power::new(1, self.degree));
        for (base, &power) in &self.deferred {
            product.rational(base, power);
        }
        let mut reduced = Self::rational(integer(1));
        for (base, exponent) in product.reduce()?.0 {
            // Splitting a composite base may need wider powers than the
            // original expression. In that case keep the original factors.
            let (Some(n), Some(d)) = (exponent.numer().to_i32(), exponent.denom().to_i32()) else {
                return Ok(());
            };
            if n == i32::MIN {
                return Ok(());
            }
            reduced.multiply_power(&Q::from_integer(base), Power::new(n.into(), d.into()))?;
        }
        self.degree = reduced.degree;
        self.radicand = reduced.radicand;
        self.deferred = reduced.deferred;
        Ok(())
    }
}
