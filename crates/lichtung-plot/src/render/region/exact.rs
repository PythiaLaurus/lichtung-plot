//! Unified exact scalar (`DyadicF64`, `BigRat`), univariate integer polynomial (`PolyZ`),
//! power-basis curve (`ExactCurve` over `kurbo::PathSeg`), and exact IEEE-754 `f64` rounding
//! primitives shared across all region boolean stages.

use std::cmp::Ordering;
use std::ops::{Add, Div, Mul, Neg, Sub};

use kurbo::{PathSeg, Point};
use num_bigint::{BigInt, BigUint, Sign};

use crate::data::source::reserve_source;
use crate::operation::checkpoint;
use crate::{Error, Result};

/// Coordinate axis selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Axis {
    X,
    Y,
}

/// Fallible checked vector allocation with exact capacity `len`.
pub(super) fn try_vec_with_capacity<T>(cap: usize) -> Result<Vec<T>> {
    let mut values = Vec::new();
    if cap > 0 {
        reserve_source(&mut values, cap)?;
    }
    Ok(values)
}

/// Fallible checked vector filled with `len` copies of `value`.
pub(super) fn try_vec_fill<T: Clone>(value: T, len: usize) -> Result<Vec<T>> {
    let mut values = try_vec_with_capacity(len)?;
    values.resize(len, value);
    Ok(values)
}

pub(super) fn try_vec_with<T>(len: usize, mut make: impl FnMut() -> T) -> Result<Vec<T>> {
    let mut values = try_vec_with_capacity(len)?;
    for _ in 0..len {
        values.push(make());
    }
    Ok(values)
}

/// Fallible amortized-`O(1)` push backed by `crate::data::source::reserve_source`.
#[inline]
pub(super) fn try_push<T>(values: &mut Vec<T>, item: T) -> Result<()> {
    if values.len() == values.capacity() {
        let grow = values.capacity().max(8);
        reserve_source(values, grow)?;
    }
    values.push(item);
    Ok(())
}

/// Stack-allocated control points of a `kurbo::PathSeg` (zero heap allocation).
#[inline]
pub(super) fn seg_points(seg: PathSeg) -> ([Point; 4], usize) {
    let z = Point::ZERO;
    match seg {
        PathSeg::Line(l) => ([l.p0, l.p1, z, z], 2),
        PathSeg::Quad(q) => ([q.p0, q.p1, q.p2, z], 3),
        PathSeg::Cubic(c) => ([c.p0, c.p1, c.p2, c.p3], 4),
    }
}

#[inline]
pub(super) fn seg_start(seg: PathSeg) -> Point {
    match seg {
        PathSeg::Line(l) => l.p0,
        PathSeg::Quad(q) => q.p0,
        PathSeg::Cubic(c) => c.p0,
    }
}

#[inline]
pub(super) fn seg_end(seg: PathSeg) -> Point {
    match seg {
        PathSeg::Line(l) => l.p1,
        PathSeg::Quad(q) => q.p2,
        PathSeg::Cubic(c) => c.p3,
    }
}

#[inline]
pub(super) fn seg_degree_rank(seg: PathSeg) -> u8 {
    match seg {
        PathSeg::Line(_) => 0,
        PathSeg::Quad(_) => 1,
        PathSeg::Cubic(_) => 2,
    }
}

#[inline]
pub(super) fn canonical_f64(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

#[inline]
pub(super) fn canonical_point(p: Point) -> Point {
    Point::new(canonical_f64(p.x), canonical_f64(p.y))
}

#[inline]
pub(super) fn point_bits_key(p: Point) -> (u64, u64) {
    (canonical_f64(p.x).to_bits(), canonical_f64(p.y).to_bits())
}

/// Exact decomposition of a finite IEEE-754 `f64` as `mantissa * 2^exp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DyadicF64 {
    pub(super) mantissa: i64,
    pub(super) exp: i32,
}

impl DyadicF64 {
    pub(super) fn from_f64(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        if value == 0.0 {
            return Some(Self {
                mantissa: 0,
                exp: 0,
            });
        }
        let bits = value.to_bits();
        let neg = (bits >> 63) != 0;
        let exp_bits = i32::try_from((bits >> 52) & 0x7ff).ok()?;
        let frac = bits & ((1u64 << 52) - 1);
        let (raw_m, raw_e) = if exp_bits == 0 {
            (frac, -1074_i32)
        } else {
            ((1u64 << 52) | frac, exp_bits - 1075)
        };
        let tz = raw_m.trailing_zeros();
        let mag = i64::try_from(raw_m >> tz).ok()?;
        let exp = raw_e + i32::try_from(tz).ok()?;
        Some(Self {
            mantissa: if neg { -mag } else { mag },
            exp,
        })
    }

    /// Exact integer `mantissa * 2^(exp - base_exp)` (`mantissa == 0 || exp >= base_exp`).
    pub(super) fn to_scaled_bigint(self, base_exp: i32) -> BigInt {
        if self.mantissa == 0 {
            return BigInt::ZERO;
        }
        debug_assert!(self.exp >= base_exp);
        let shift = usize::try_from(self.exp - base_exp).expect("non-negative exponent delta");
        BigInt::from(self.mantissa) << shift
    }
}

pub(super) fn gcd_biguint(mut a: BigUint, mut b: BigUint) -> BigUint {
    while b != BigUint::ZERO {
        let r = a % &b;
        a = b;
        b = r;
    }
    a
}

pub(super) fn lcm_biguint(a: &BigUint, b: &BigUint) -> BigUint {
    if *a == BigUint::ZERO || *b == BigUint::ZERO {
        return BigUint::ZERO;
    }
    let g = gcd_biguint(a.clone(), b.clone());
    (a / g) * b
}

/// Exact canonical rational `num / den` (`den > 0`, `gcd(|num|, den) == 1`; zero is `0 / 1`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct BigRat {
    num: BigInt,
    den: BigInt,
}

impl BigRat {
    pub(super) fn zero() -> Self {
        Self {
            num: BigInt::ZERO,
            den: BigInt::from(1u8),
        }
    }

    pub(super) fn one() -> Self {
        Self {
            num: BigInt::from(1u8),
            den: BigInt::from(1u8),
        }
    }

    pub(super) fn from_i64(n: i64) -> Self {
        Self {
            num: BigInt::from(n),
            den: BigInt::from(1u8),
        }
    }

    pub(super) fn from_ratio(num: BigInt, den: BigInt) -> Self {
        assert!(den != BigInt::ZERO, "BigRat denominator must be non-zero");
        if num == BigInt::ZERO {
            return Self::zero();
        }
        let (num, den) = if den.sign() == Sign::Minus {
            (-num, -den)
        } else {
            (num, den)
        };
        let g = gcd_biguint(num.magnitude().clone(), den.magnitude().clone());
        let g_int = BigInt::from(g);
        Self {
            num: num / &g_int,
            den: den / g_int,
        }
    }

    pub(super) fn num(&self) -> &BigInt {
        &self.num
    }

    pub(super) fn den(&self) -> &BigInt {
        &self.den
    }

    pub(super) fn is_zero(&self) -> bool {
        self.num == BigInt::ZERO
    }

    pub(super) fn is_positive(&self) -> bool {
        self.num.sign() == Sign::Plus
    }

    pub(super) fn is_negative(&self) -> bool {
        self.num.sign() == Sign::Minus
    }

    pub(super) fn recip(&self) -> Self {
        assert!(!self.is_zero(), "cannot invert zero BigRat");
        Self::from_ratio(self.den.clone(), self.num.clone())
    }

    pub(super) fn abs(&self) -> Self {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }
}

impl Ord for BigRat {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

impl PartialOrd for BigRat {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Neg for &BigRat {
    type Output = BigRat;
    fn neg(self) -> BigRat {
        BigRat {
            num: -&self.num,
            den: self.den.clone(),
        }
    }
}

impl Add for &BigRat {
    type Output = BigRat;
    fn add(self, rhs: &BigRat) -> BigRat {
        BigRat::from_ratio(
            &self.num * &rhs.den + &rhs.num * &self.den,
            &self.den * &rhs.den,
        )
    }
}

impl Sub for &BigRat {
    type Output = BigRat;
    fn sub(self, rhs: &BigRat) -> BigRat {
        BigRat::from_ratio(
            &self.num * &rhs.den - &rhs.num * &self.den,
            &self.den * &rhs.den,
        )
    }
}

impl Mul for &BigRat {
    type Output = BigRat;
    fn mul(self, rhs: &BigRat) -> BigRat {
        BigRat::from_ratio(&self.num * &rhs.num, &self.den * &rhs.den)
    }
}

impl Div for &BigRat {
    type Output = BigRat;
    fn div(self, rhs: &BigRat) -> BigRat {
        assert!(!rhs.is_zero(), "division by zero BigRat");
        BigRat::from_ratio(&self.num * &rhs.den, &self.den * &rhs.num)
    }
}

/// Multiply a `BigRat` by `2^exp` exactly.
pub(super) fn scale_rat_pow2(r: &BigRat, exp: i32) -> BigRat {
    if r.is_zero() || exp == 0 {
        return r.clone();
    }
    if let Ok(shift) = usize::try_from(exp) {
        BigRat::from_ratio(r.num() << shift, r.den().clone())
    } else {
        let shift = usize::try_from(exp.unsigned_abs()).expect("exponent fits usize");
        BigRat::from_ratio(r.num().clone(), r.den() << shift)
    }
}

/// Exact rational `q * 2^exp`.
pub(super) fn rat_from_dyadic(q: &BigInt, exp: i32) -> BigRat {
    if *q == BigInt::ZERO {
        return BigRat::zero();
    }
    if let Ok(shift) = usize::try_from(exp) {
        BigRat::from_ratio(q << shift, BigInt::from(1u8))
    } else {
        let shift = usize::try_from(exp.unsigned_abs()).expect("exponent fits usize");
        BigRat::from_ratio(q.clone(), BigInt::from(1u8) << shift)
    }
}

/// Exact univariate polynomial in `Z[t]`: `coeffs[0] + coeffs[1]*t + ... + coeffs[d]*t^d`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PolyZ {
    pub(super) coeffs: Vec<BigInt>,
}

impl PolyZ {
    pub(super) fn zero() -> Self {
        Self { coeffs: Vec::new() }
    }

    pub(super) fn constant(c: BigInt) -> Self {
        if c == BigInt::ZERO {
            Self::zero()
        } else {
            Self { coeffs: vec![c] }
        }
    }

    pub(super) fn from_coeffs(mut coeffs: Vec<BigInt>) -> Self {
        while coeffs.last().is_some_and(|c| *c == BigInt::ZERO) {
            coeffs.pop();
        }
        Self { coeffs }
    }

    pub(super) fn is_zero(&self) -> bool {
        self.coeffs.is_empty()
    }

    pub(super) fn degree(&self) -> Option<usize> {
        self.coeffs.len().checked_sub(1)
    }

    pub(super) fn coeff(&self, idx: usize) -> BigInt {
        self.coeffs.get(idx).cloned().unwrap_or(BigInt::ZERO)
    }

    pub(super) fn lead(&self) -> &BigInt {
        self.coeffs.last().expect("non-zero poly has leading coeff")
    }

    pub(super) fn neg(&self) -> Self {
        Self {
            coeffs: self.coeffs.iter().map(|c| -c).collect(),
        }
    }

    pub(super) fn scale(&self, k: &BigInt) -> Self {
        if *k == BigInt::ZERO || self.is_zero() {
            return Self::zero();
        }
        Self {
            coeffs: self.coeffs.iter().map(|c| c * k).collect(),
        }
    }

    pub(super) fn add(&self, rhs: &Self) -> Self {
        let n = self.coeffs.len().max(rhs.coeffs.len());
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(self.coeff(i) + rhs.coeff(i));
        }
        Self::from_coeffs(out)
    }

    pub(super) fn sub(&self, rhs: &Self) -> Self {
        let n = self.coeffs.len().max(rhs.coeffs.len());
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(self.coeff(i) - rhs.coeff(i));
        }
        Self::from_coeffs(out)
    }

    pub(super) fn mul(&self, rhs: &Self) -> Self {
        if self.is_zero() || rhs.is_zero() {
            return Self::zero();
        }
        let mut out = vec![BigInt::ZERO; self.coeffs.len() + rhs.coeffs.len() - 1];
        for (i, ca) in self.coeffs.iter().enumerate() {
            if *ca == BigInt::ZERO {
                continue;
            }
            for (j, cb) in rhs.coeffs.iter().enumerate() {
                if *cb == BigInt::ZERO {
                    continue;
                }
                out[i + j] += ca * cb;
            }
        }
        Self::from_coeffs(out)
    }

    pub(super) fn deriv(&self) -> Self {
        if self.coeffs.len() <= 1 {
            return Self::zero();
        }
        let mut out = Vec::with_capacity(self.coeffs.len() - 1);
        for (i, c) in self.coeffs.iter().enumerate().skip(1) {
            out.push(c * BigInt::from(i));
        }
        Self::from_coeffs(out)
    }

    /// Divide out positive content `gcd(|c_i|) > 0`, preserving polynomial sign.
    pub(super) fn primitive_keep_sign(&self) -> Self {
        if self.is_zero() {
            return Self::zero();
        }
        let mut g = BigUint::ZERO;
        for c in &self.coeffs {
            if *c != BigInt::ZERO {
                g = if g == BigUint::ZERO {
                    c.magnitude().clone()
                } else {
                    gcd_biguint(g, c.magnitude().clone())
                };
                if g == BigUint::from(1u8) {
                    return self.clone();
                }
            }
        }
        let g_int = BigInt::from(g);
        Self {
            coeffs: self.coeffs.iter().map(|c| c / &g_int).collect(),
        }
    }

    /// Canonical primitive part with strictly positive leading coefficient.
    pub(super) fn primitive_pos_lead(&self) -> Self {
        let p = self.primitive_keep_sign();
        if !p.is_zero() && p.lead().sign() == Sign::Minus {
            p.neg()
        } else {
            p
        }
    }

    /// Exact sign of `self(r)` for rational `r`, in `{-1, 0, +1}`.
    pub(super) fn sign_at_rat(&self, r: &BigRat) -> i8 {
        if self.is_zero() {
            return 0;
        }
        let n = self.coeffs.len() - 1;
        let p = r.num();
        let q = r.den();
        let mut acc = self.coeffs[n].clone();
        let mut q_pow = BigInt::from(1u8);
        for k in (0..n).rev() {
            q_pow *= q;
            acc = &acc * p + &self.coeffs[k] * &q_pow;
        }
        match acc.sign() {
            Sign::Minus => -1,
            Sign::NoSign => 0,
            Sign::Plus => 1,
        }
    }

    /// Exact rational value `self(r)`.
    pub(super) fn eval_rat(&self, r: &BigRat) -> BigRat {
        if self.is_zero() {
            return BigRat::zero();
        }
        let n = self.coeffs.len() - 1;
        let p = r.num();
        let q = r.den();
        let mut acc = self.coeffs[n].clone();
        let mut q_pow = BigInt::from(1u8);
        for k in (0..n).rev() {
            q_pow *= q;
            acc = &acc * p + &self.coeffs[k] * &q_pow;
        }
        BigRat::from_ratio(acc, q_pow)
    }

    /// Sign-preserving pseudo-remainder: `K * self = q * divisor + r` with `K > 0`.
    pub(super) fn pseudo_rem_pos_scale(&self, divisor: &Self) -> Self {
        assert!(!divisor.is_zero(), "pseudo_rem division by zero");
        let db = divisor.degree().unwrap_or(0);
        if db == 0 {
            return Self::zero();
        }
        let mut rem = self.clone();
        let lead_b = divisor.lead();
        let abs_lead_b = BigInt::from(lead_b.magnitude().clone());
        let neg_lead = lead_b.sign() == Sign::Minus;

        while let Some(dr) = rem.degree() {
            if dr < db {
                break;
            }
            let diff = dr - db;
            let lead_r = rem.lead().clone();
            let factor = if neg_lead { -lead_r } else { lead_r };
            for c in &mut rem.coeffs {
                *c *= &abs_lead_b;
            }
            for (j, cj) in divisor.coeffs.iter().enumerate() {
                rem.coeffs[j + diff] -= &factor * cj;
            }
            while rem.coeffs.last().is_some_and(|c| *c == BigInt::ZERO) {
                rem.coeffs.pop();
            }
        }
        rem
    }

    /// Exact polynomial division in `Z[t]` assuming `divisor | self` in `Q[t]`.
    pub(super) fn exact_div_primitive(&self, divisor: &Self) -> Self {
        assert!(!divisor.is_zero(), "exact_div by zero");
        if self.is_zero() {
            return Self::zero();
        }
        let da = self.degree().unwrap_or(0);
        let db = divisor.degree().unwrap_or(0);
        assert!(da >= db, "exact_div degree mismatch");

        let mut rem = self.clone();
        let lead_b = divisor.lead().clone();
        let mut q_coeffs = vec![BigInt::ZERO; da - db + 1];
        for step in (0..=(da - db)).rev() {
            for qc in q_coeffs.iter_mut().skip(step + 1) {
                *qc *= &lead_b;
            }
            let cur_coeff = rem.coeff(step + db);
            q_coeffs[step].clone_from(&cur_coeff);
            for c in &mut rem.coeffs {
                *c *= &lead_b;
            }
            for (j, cj) in divisor.coeffs.iter().enumerate() {
                if step + j < rem.coeffs.len() {
                    rem.coeffs[step + j] -= &cur_coeff * cj;
                }
            }
            while rem.coeffs.last().is_some_and(|c| *c == BigInt::ZERO) {
                rem.coeffs.pop();
            }
        }
        debug_assert!(rem.is_zero(), "exact_div_primitive expected zero remainder");
        Self::from_coeffs(q_coeffs).primitive_pos_lead()
    }

    /// Primitive polynomial GCD with positive leading coefficient.
    pub(super) fn gcd(lhs: &Self, rhs: &Self) -> Result<Self> {
        checkpoint()?;
        if lhs.is_zero() {
            return Ok(rhs.primitive_pos_lead());
        }
        if rhs.is_zero() {
            return Ok(lhs.primitive_pos_lead());
        }
        let mut poly_u = lhs.primitive_pos_lead();
        let mut poly_v = rhs.primitive_pos_lead();
        if poly_u.degree() < poly_v.degree() {
            std::mem::swap(&mut poly_u, &mut poly_v);
        }
        while !poly_v.is_zero() {
            checkpoint()?;
            if poly_v.degree() == Some(0) {
                return Ok(Self::constant(BigInt::from(1u8)));
            }
            let rem = poly_u.pseudo_rem_pos_scale(&poly_v).primitive_pos_lead();
            poly_u = poly_v;
            poly_v = rem;
        }
        Ok(poly_u.primitive_pos_lead())
    }

    /// Square-free factorization: `(factor, multiplicity)` pairs, primitive and pairwise coprime.
    pub(super) fn square_free_factors(&self) -> Result<Vec<(Self, usize)>> {
        let base = self.primitive_pos_lead();
        if base.degree().is_none_or(|deg| deg == 0) {
            return Ok(Vec::new());
        }
        let deriv = base.deriv();
        let mut common = Self::gcd(&base, &deriv)?;
        let mut cur_w = base.exact_div_primitive(&common);
        let mut factors = Vec::new();
        let mut mult = 1usize;
        while cur_w.degree().is_some_and(|deg| deg > 0) {
            checkpoint()?;
            let shared = Self::gcd(&cur_w, &common)?;
            let factor = cur_w.exact_div_primitive(&shared);
            if factor.degree().is_some_and(|deg| deg > 0) {
                factors.push((factor, mult));
            }
            cur_w = shared;
            common = common.exact_div_primitive(&cur_w);
            mult += 1;
        }
        Ok(factors)
    }

    /// Exact centered Taylor enclosure of `self([lo, hi])` for polynomials of degree <= 3.
    pub(super) fn eval_centered_enclosure_deg3(
        &self,
        lo: &BigRat,
        hi: &BigRat,
    ) -> (BigRat, BigRat) {
        assert!(
            self.coeffs.len() <= 4,
            "centered enclosure expects deg <= 3"
        );
        let two = BigRat::from_i64(2);
        let mid = &(lo + hi) / &two;
        let rad = &(hi - lo) / &two;

        let rat_c = |i: usize| BigRat::from_ratio(self.coeff(i), BigInt::from(1u8));
        let a0 = rat_c(0);
        let a1 = rat_c(1);
        let a2 = rat_c(2);
        let a3 = rat_c(3);
        let m2 = &mid * &mid;
        let m3 = &m2 * &mid;

        let t0 = &(&(&a0 + &(&a1 * &mid)) + &(&a2 * &m2)) + &(&a3 * &m3);
        let t1 = &(&a1 + &(&(&two * &a2) * &mid)) + &(&(&BigRat::from_i64(3) * &a3) * &m2);
        let t2 = &a2 + &(&(&BigRat::from_i64(3) * &a3) * &mid);
        let t3 = a3;

        let r2 = &rad * &rad;
        let r3 = &r2 * &rad;
        let bound = &(&(&t1.abs() * &rad) + &(&t2.abs() * &r2)) + &(&t3.abs() * &r3);
        (&t0 - &bound, &t0 + &bound)
    }
}

/// Convert rational polynomial coefficients into a canonical primitive integer polynomial.
pub(super) fn rat_coeffs_to_poly_z(coeffs: &[BigRat]) -> PolyZ {
    let mut den = BigInt::from(1u8);
    for c in coeffs {
        den = BigInt::from(lcm_biguint(den.magnitude(), c.den().magnitude()));
    }
    let z: Vec<BigInt> = coeffs.iter().map(|c| c.num() * (&den / c.den())).collect();
    PolyZ::from_coeffs(z).primitive_pos_lead()
}

/// Exact power-basis curve `C(t) = (px(t) * 2^scale_x, py(t) * 2^scale_y)` (`deg <= 3`).
#[derive(Debug, Clone)]
pub(super) struct ExactCurve {
    pub(super) px: PolyZ,
    pub(super) scale_x: i32,
    pub(super) py: PolyZ,
    pub(super) scale_y: i32,
}

fn axis_power_poly(coords: &[f64]) -> Result<(PolyZ, i32)> {
    let mut dyadics = [DyadicF64 {
        mantissa: 0,
        exp: 0,
    }; 4];
    let n = coords.len();
    for (idx, &v) in coords.iter().enumerate() {
        dyadics[idx] = DyadicF64::from_f64(v)
            .ok_or_else(|| Error::Render(format!("non-finite curve coordinate: {v}").into()))?;
    }
    let slice = &dyadics[..n];
    let min_exp = slice
        .iter()
        .filter(|d| d.mantissa != 0)
        .map(|d| d.exp)
        .min()
        .unwrap_or(0);

    let s: [BigInt; 4] = [
        if n > 0 {
            slice[0].to_scaled_bigint(min_exp)
        } else {
            BigInt::ZERO
        },
        if n > 1 {
            slice[1].to_scaled_bigint(min_exp)
        } else {
            BigInt::ZERO
        },
        if n > 2 {
            slice[2].to_scaled_bigint(min_exp)
        } else {
            BigInt::ZERO
        },
        if n > 3 {
            slice[3].to_scaled_bigint(min_exp)
        } else {
            BigInt::ZERO
        },
    ];

    let coeffs = match n {
        2 => vec![s[0].clone(), &s[1] - &s[0]],
        3 => {
            let two = BigInt::from(2u8);
            vec![
                s[0].clone(),
                &two * (&s[1] - &s[0]),
                &s[0] - &two * &s[1] + &s[2],
            ]
        }
        4 => {
            let two = BigInt::from(2u8);
            let three = BigInt::from(3u8);
            vec![
                s[0].clone(),
                &three * (&s[1] - &s[0]),
                &three * (&s[0] - &two * &s[1] + &s[2]),
                -&s[0] + &three * &s[1] - &three * &s[2] + &s[3],
            ]
        }
        _ => unreachable!("PathSeg has 2, 3, or 4 control points"),
    };

    Ok((PolyZ::from_coeffs(coeffs), min_exp))
}

impl ExactCurve {
    pub(super) fn from_path_seg(seg: PathSeg) -> Result<Self> {
        let (pts, count) = seg_points(seg);
        let xs = [pts[0].x, pts[1].x, pts[2].x, pts[3].x];
        let ys = [pts[0].y, pts[1].y, pts[2].y, pts[3].y];
        let (px, scale_x) = axis_power_poly(&xs[..count])?;
        let (py, scale_y) = axis_power_poly(&ys[..count])?;
        Ok(Self {
            px,
            scale_x,
            py,
            scale_y,
        })
    }

    pub(super) fn is_constant(&self) -> bool {
        self.px.deriv().is_zero() && self.py.deriv().is_zero()
    }

    pub(super) fn axis_poly_and_scale(&self, axis: Axis) -> (&PolyZ, i32) {
        match axis {
            Axis::X => (&self.px, self.scale_x),
            Axis::Y => (&self.py, self.scale_y),
        }
    }

    pub(super) fn eval_x(&self, t: &BigRat) -> BigRat {
        scale_rat_pow2(&self.px.eval_rat(t), self.scale_x)
    }

    pub(super) fn eval_y(&self, t: &BigRat) -> BigRat {
        scale_rat_pow2(&self.py.eval_rat(t), self.scale_y)
    }

    pub(super) fn eval_point(&self, t: &BigRat) -> (BigRat, BigRat) {
        (self.eval_x(t), self.eval_y(t))
    }

    pub(super) fn enclose_bracket(
        &self,
        lo: &BigRat,
        hi: &BigRat,
    ) -> (BigRat, BigRat, BigRat, BigRat) {
        if lo == hi {
            let (x, y) = self.eval_point(lo);
            return (x.clone(), x, y.clone(), y);
        }
        let (xlo, xhi) = self.px.eval_centered_enclosure_deg3(lo, hi);
        let (ylo, yhi) = self.py.eval_centered_enclosure_deg3(lo, hi);
        (
            scale_rat_pow2(&xlo, self.scale_x),
            scale_rat_pow2(&xhi, self.scale_x),
            scale_rat_pow2(&ylo, self.scale_y),
            scale_rat_pow2(&yhi, self.scale_y),
        )
    }

    pub(super) fn axis_minus_wall(&self, axis: Axis, wall: &BigRat) -> PolyZ {
        let (poly, scale) = self.axis_poly_and_scale(axis);
        poly_scaled_minus_rat(poly, scale, wall)
    }
}

/// Sign-preserving primitive integer polynomial `F(t)` with `sign(F(t)) == sign(poly(t)*2^scale - wall)`.
pub(super) fn poly_scaled_minus_rat_keep_sign(
    poly: &PolyZ,
    scale_exp: i32,
    wall: &BigRat,
) -> PolyZ {
    if wall.is_zero() {
        return poly.primitive_keep_sign();
    }
    let wn = wall.num();
    let wd = wall.den();
    let tz_n = i64::try_from(wn.trailing_zeros().unwrap_or(0)).unwrap_or(0);
    let tz_d = i64::try_from(wd.trailing_zeros().unwrap_or(0)).unwrap_or(0);
    let num_odd = wn >> usize::try_from(tz_n).expect("non-negative trailing zeros");
    let den_odd = wd >> usize::try_from(tz_d).expect("non-negative trailing zeros");
    let diff = i64::from(scale_exp) - (tz_n - tz_d);

    let mut coeffs = if poly.is_zero() {
        vec![BigInt::ZERO]
    } else {
        poly.coeffs.clone()
    };

    if let Ok(shift) = usize::try_from(diff) {
        for c in &mut coeffs {
            *c = (&*c * &den_odd) << shift;
        }
        coeffs[0] -= num_odd;
    } else {
        let shift = usize::try_from(diff.unsigned_abs()).expect("exponent shift fits usize");
        for c in &mut coeffs {
            *c = &*c * &den_odd;
        }
        coeffs[0] -= num_odd << shift;
    }

    PolyZ::from_coeffs(coeffs).primitive_keep_sign()
}

/// Positive-leading primitive polynomial whose roots are `poly(t) * 2^scale_exp == wall`.
pub(super) fn poly_scaled_minus_rat(poly: &PolyZ, scale_exp: i32, wall: &BigRat) -> PolyZ {
    poly_scaled_minus_rat_keep_sign(poly, scale_exp, wall).primitive_pos_lead()
}

fn floor_div_pow2(a: &BigRat, exp: i32) -> BigInt {
    if a.is_zero() {
        return BigInt::ZERO;
    }
    let (num_s, den_s) = if let Ok(shift) = usize::try_from(exp) {
        (a.num().clone(), a.den() << shift)
    } else {
        let shift = usize::try_from(exp.unsigned_abs()).expect("shift fits usize");
        (a.num() << shift, a.den().clone())
    };
    let q = &num_s / &den_s;
    let r = &num_s % &den_s;
    if r.sign() == Sign::Minus {
        q - BigInt::from(1u8)
    } else {
        q
    }
}

/// Low-bit-width dyadic rational `k * 2^e` strictly inside `(a, b)` (`a < b`).
pub(super) fn simplest_dyadic_in_open(a: &BigRat, b: &BigRat) -> BigRat {
    assert!(a < b, "simplest_dyadic_in_open requires a < b");
    let zero = BigRat::zero();
    if a < &zero && &zero < b {
        return zero;
    }
    let diff = b - a;
    let n_bits = i64::try_from(diff.num().bits()).unwrap_or(i64::MAX);
    let d_bits = i64::try_from(diff.den().bits()).unwrap_or(i64::MAX);
    let exp =
        i32::try_from((n_bits - d_bits).clamp(i64::from(i32::MIN + 4), i64::from(i32::MAX - 4)))
            .unwrap_or(0);

    for e in [exp + 1, exp, exp - 1, exp - 2] {
        let q = floor_div_pow2(a, e) + BigInt::from(1u8);
        let cand = rat_from_dyadic(&q, e);
        if &cand > a && &cand < b {
            return cand;
        }
    }
    &(a + b) / &BigRat::from_i64(2)
}

/// Positive power of 2 at the rough magnitude of `x` (or `1` if `x == 0`).
pub(super) fn scale_step_for_coord(x: &BigRat) -> BigRat {
    if x.is_zero() {
        return BigRat::one();
    }
    let n_bits = i64::try_from(x.num().bits()).unwrap_or(0);
    let d_bits = i64::try_from(x.den().bits()).unwrap_or(0);
    let exp =
        i32::try_from((n_bits - d_bits).clamp(i64::from(i32::MIN + 1), i64::from(i32::MAX - 1)))
            .unwrap_or(0);
    rat_from_dyadic(&BigInt::from(1u8), exp)
}

/// Convert any finite `f64` to its exact `BigRat` value.
pub(super) fn f64_to_bigrat_exact(v: f64) -> BigRat {
    let d = DyadicF64::from_f64(v).expect("finite f64");
    rat_from_dyadic(&BigInt::from(d.mantissa), d.exp)
}

fn cmp_ratio_vs_pow2(n: &BigUint, d: &BigUint, exp: i64) -> Ordering {
    if let Ok(shift) = usize::try_from(exp) {
        n.cmp(&(d << shift))
    } else {
        let shift = usize::try_from(exp.unsigned_abs()).expect("shift fits usize");
        (n << shift).cmp(d)
    }
}

/// Outcome of exact single-rounding IEEE-754 `BigRat -> f64` conversion.
#[derive(Debug, Clone, Copy)]
pub(super) struct ExactF64Round {
    pub(super) value: f64,
    pub(super) exact_hit: bool,
}

/// Exact single-rounding IEEE-754 round-to-nearest-even conversion of any `BigRat` to finite `f64`.
/// Returns `None` iff `|r| >= (2^53 - 0.5) * 2^971` (overflows finite `f64`).
pub(super) fn bigrat_to_f64_exact(r: &BigRat) -> Option<ExactF64Round> {
    if r.is_zero() {
        return Some(ExactF64Round {
            value: 0.0,
            exact_hit: true,
        });
    }
    let neg = r.is_negative();
    let n = r.num().magnitude();
    let d = r.den().magnitude();

    let n_bits = i64::try_from(n.bits()).ok()?;
    let d_bits = i64::try_from(d.bits()).ok()?;
    let approx_e = n_bits - d_bits;
    let exp = if cmp_ratio_vs_pow2(n, d, approx_e) == Ordering::Less {
        approx_e - 1
    } else {
        approx_e
    };

    if exp > 1023 {
        return None;
    }
    if exp < -1075 {
        return Some(ExactF64Round {
            value: 0.0,
            exact_hit: false,
        });
    }

    let ulp_exp = if exp >= -1022 { exp - 52 } else { -1074 };
    let (num_s, den_s) = if let Ok(shift) = usize::try_from(ulp_exp) {
        (n.clone(), d << shift)
    } else {
        let shift = usize::try_from(ulp_exp.unsigned_abs()).expect("shift fits usize");
        (n << shift, d.clone())
    };
    let q = &num_s / &den_s;
    let rem = &num_s % &den_s;
    let exact_hit = rem == BigUint::ZERO;

    let mut q_u64 = q.to_u64_digits().first().copied().unwrap_or(0);
    if !exact_hit {
        let twice_rem = &rem << 1usize;
        let round_up = match twice_rem.cmp(&den_s) {
            Ordering::Greater => true,
            Ordering::Equal => (q_u64 & 1) == 1,
            Ordering::Less => false,
        };
        if round_up {
            q_u64 += 1;
        }
    }

    let sign_bit = if neg { 1u64 << 63 } else { 0u64 };
    let value = if exp >= -1022 {
        let mut e_out = exp;
        if q_u64 == (1u64 << 53) {
            q_u64 >>= 1;
            e_out += 1;
        }
        if e_out > 1023 {
            return None;
        }
        let exp_bits = u64::try_from(e_out + 1023).ok()? << 52;
        let frac_bits = q_u64 & ((1u64 << 52) - 1);
        f64::from_bits(sign_bit | exp_bits | frac_bits)
    } else if q_u64 == 0 {
        0.0
    } else if q_u64 == (1u64 << 52) {
        f64::from_bits(sign_bit | (1u64 << 52))
    } else {
        f64::from_bits(sign_bit | q_u64)
    };

    Some(ExactF64Round {
        value: canonical_f64(value),
        exact_hit,
    })
}

/// Conservative outward `f64` enclosure `(lo, hi)` guaranteed to satisfy `lo <= r <= hi` in `R`.
pub(super) fn bigrat_to_f64_enclosure(r: &BigRat) -> (f64, f64) {
    if let Some(rc) = bigrat_to_f64_exact(r) {
        if rc.exact_hit {
            (rc.value, rc.value)
        } else {
            (rc.value.next_down(), rc.value.next_up())
        }
    } else if r.is_positive() {
        (f64::MAX, f64::INFINITY)
    } else {
        (f64::NEG_INFINITY, -f64::MAX)
    }
}
