//! Exact real algebraic root isolation, comparison, monotone pullback, `LineCoord`
//! representation, and iterative `O(M log M)` root sorting.

use std::cmp::Ordering;

use num_bigint::{BigInt, Sign};

use super::exact::{
    poly_scaled_minus_rat, poly_scaled_minus_rat_keep_sign, rat_coeffs_to_poly_z, scale_rat_pow2,
    simplest_dyadic_in_open, try_push, try_vec_with_capacity, Axis, BigRat, ExactCurve, PolyZ,
};
use crate::operation::checkpoint;
use crate::{Error, Result};

/// Sturm sequence for a square-free primitive polynomial `f_0 in Z[t]`.
#[derive(Clone, Debug)]
pub(super) struct SturmChain {
    chain: Vec<PolyZ>,
}

impl SturmChain {
    pub(super) fn build(sf_poly: &PolyZ) -> Result<Self> {
        let f0 = sf_poly.primitive_pos_lead();
        if f0.degree().is_none_or(|d| d == 0) {
            return Ok(Self { chain: vec![f0] });
        }
        let f1 = f0.deriv().primitive_keep_sign();
        let mut chain = vec![f0, f1];
        while chain
            .last()
            .is_some_and(|p| p.degree().is_some_and(|d| d > 0))
        {
            checkpoint()?;
            let n = chain.len();
            let rem = chain[n - 2].pseudo_rem_pos_scale(&chain[n - 1]);
            if rem.is_zero() {
                break;
            }
            chain.push(rem.neg().primitive_keep_sign());
        }
        Ok(Self { chain })
    }

    fn sign_variations(&self, x: &BigRat) -> usize {
        let mut prev: i8 = 0;
        let mut var = 0usize;
        for p in &self.chain {
            let s = p.sign_at_rat(x);
            if s != 0 {
                if prev != 0 && s != prev {
                    var += 1;
                }
                prev = s;
            }
        }
        var
    }

    /// Exact number of real roots in `(a, b)` assuming `f_0(a) != 0` and `f_0(b) != 0`.
    pub(super) fn roots_in_open(&self, a: &BigRat, b: &BigRat) -> usize {
        debug_assert!(a < b);
        let va = self.sign_variations(a);
        let vb = self.sign_variations(b);
        debug_assert!(va >= vb);
        va - vb
    }
}

/// Exact representation of a real algebraic number.
#[derive(Clone, Debug)]
pub(super) enum RealRoot {
    Rational(BigRat),
    /// Unique root of square-free primitive `poly` (`deg >= 2`) in `(lo, hi)` where
    /// `poly(lo)` and `poly(hi)` have opposite non-zero signs.
    Algebraic {
        poly: PolyZ,
        lo: BigRat,
        hi: BigRat,
        sign_lo: i8,
        sign_hi: i8,
    },
}

impl RealRoot {
    pub(super) fn bracket(&self) -> (BigRat, BigRat) {
        match self {
            Self::Rational(r) => (r.clone(), r.clone()),
            Self::Algebraic { lo, hi, .. } => (lo.clone(), hi.clone()),
        }
    }

    pub(super) fn is_exact_zero(&self) -> bool {
        matches!(self, Self::Rational(q) if *q == BigRat::zero())
    }

    pub(super) fn is_exact_one(&self) -> bool {
        matches!(self, Self::Rational(q) if *q == BigRat::one())
    }

    /// Returns `Some(false)` if `self == 0`, `Some(true)` if `self == 1`, `None` otherwise.
    pub(super) fn endpoint_flag(&self) -> Option<bool> {
        match self {
            Self::Rational(q) if *q == BigRat::zero() => Some(false),
            Self::Rational(q) if *q == BigRat::one() => Some(true),
            _ => None,
        }
    }

    /// Refine an algebraic root by one exact bisection step (collapses to `Rational` on exact hit).
    pub(super) fn bisect_once(&mut self) -> Result<()> {
        let Self::Algebraic {
            poly,
            lo,
            hi,
            sign_lo,
            sign_hi,
        } = self
        else {
            return Ok(());
        };
        checkpoint()?;
        let mid = &(&*lo + &*hi) / &BigRat::from_i64(2);
        let sm = poly.sign_at_rat(&mid);
        if sm == 0 {
            *self = Self::Rational(mid);
            return Ok(());
        }
        if sm == *sign_lo {
            *lo = mid;
        } else {
            debug_assert_eq!(sm, *sign_hi);
            *hi = mid;
        }
        Ok(())
    }

    /// Exact sign of `h(self)` for any polynomial `h in Z[t]`, in `{-1, 0, +1}`.
    pub(super) fn sign_of_poly(&mut self, h: &PolyZ) -> Result<i8> {
        if h.is_zero() {
            return Ok(0);
        }
        match self {
            Self::Rational(r) => Ok(h.sign_at_rat(r)),
            Self::Algebraic { poly, lo, hi, .. } => {
                let g = PolyZ::gcd(poly, h)?;
                if g.degree().is_some_and(|d| d > 0) {
                    let s_lo = g.sign_at_rat(lo);
                    let s_hi = g.sign_at_rat(hi);
                    debug_assert!(s_lo != 0 && s_hi != 0);
                    if s_lo != s_hi {
                        return Ok(0);
                    }
                }
                let h_factors = h.square_free_factors()?;
                let mut h_sf = PolyZ::constant(BigInt::from(1u8));
                for (fac, _) in &h_factors {
                    h_sf = h_sf.mul(fac).primitive_pos_lead();
                }
                let h_sturm = SturmChain::build(&h_sf)?;
                loop {
                    let (cur_lo, cur_hi) = self.bracket();
                    if let Self::Rational(r) = self {
                        return Ok(h.sign_at_rat(r));
                    }
                    let sl = h.sign_at_rat(&cur_lo);
                    let sh = h.sign_at_rat(&cur_hi);
                    if sl != 0 && sl == sh && h_sturm.roots_in_open(&cur_lo, &cur_hi) == 0 {
                        return Ok(sl);
                    }
                    self.bisect_once()?;
                }
            }
        }
    }
}

fn compare_rat_vs_alg(ra: &BigRat, alg: &mut RealRoot) -> Ordering {
    let RealRoot::Algebraic {
        poly,
        lo,
        hi,
        sign_lo,
        ..
    } = alg
    else {
        unreachable!("expected algebraic root");
    };
    if ra <= lo {
        return Ordering::Less;
    }
    if ra >= hi {
        return Ordering::Greater;
    }
    let s = poly.sign_at_rat(ra);
    if s == 0 {
        *alg = RealRoot::Rational(ra.clone());
        return Ordering::Equal;
    }
    if s == *sign_lo {
        *lo = ra.clone();
        Ordering::Less
    } else {
        *hi = ra.clone();
        Ordering::Greater
    }
}

/// Exact comparison of two `RealRoot`s (strictly iterative; exact equality via GCD).
pub(super) fn compare_roots(a: &mut RealRoot, b: &mut RealRoot) -> Result<Ordering> {
    loop {
        match (&mut *a, &mut *b) {
            (RealRoot::Rational(ra), RealRoot::Rational(rb)) => return Ok((*ra).cmp(rb)),
            (RealRoot::Rational(ra), RealRoot::Algebraic { .. }) => {
                return Ok(compare_rat_vs_alg(ra, b));
            }
            (RealRoot::Algebraic { .. }, RealRoot::Rational(rb)) => {
                return Ok(compare_rat_vs_alg(rb, a).reverse());
            }
            (
                RealRoot::Algebraic {
                    poly: pa,
                    lo: la,
                    hi: ha,
                    ..
                },
                RealRoot::Algebraic {
                    poly: pb,
                    lo: lb,
                    hi: hb,
                    ..
                },
            ) => {
                if ha <= lb {
                    return Ok(Ordering::Less);
                }
                if hb <= la {
                    return Ok(Ordering::Greater);
                }
                let g = PolyZ::gcd(pa, pb)?;
                if g.degree().is_some_and(|d| d > 0) {
                    let ov_lo = if *la > *lb { la.clone() } else { lb.clone() };
                    let ov_hi = if *ha < *hb { ha.clone() } else { hb.clone() };
                    let s_lo = g.sign_at_rat(&ov_lo);
                    let s_hi = g.sign_at_rat(&ov_hi);
                    debug_assert!(s_lo != 0 && s_hi != 0);
                    if s_lo != s_hi {
                        return Ok(Ordering::Equal);
                    }
                }
                let wa = &*ha - &*la;
                let wb = &*hb - &*lb;
                if wa >= wb {
                    a.bisect_once()?;
                } else {
                    b.bisect_once()?;
                }
            }
        }
    }
}

struct IsoWorkItem {
    poly: PolyZ,
    sturm: SturmChain,
    lo: BigRat,
    hi: BigRat,
    cnt: usize,
}

fn push_deflated_midpoint(
    item: IsoWorkItem,
    mid: BigRat,
    roots: &mut Vec<RealRoot>,
    stack: &mut Vec<IsoWorkItem>,
) -> Result<()> {
    let lin = PolyZ::from_coeffs(vec![-mid.num().clone(), mid.den().clone()]);
    let deflated = item.poly.exact_div_primitive(&lin);
    roots.push(RealRoot::Rational(mid));
    match deflated.degree() {
        None | Some(0) => {}
        Some(1) => {
            let r = BigRat::from_ratio(-deflated.coeffs[0].clone(), deflated.coeffs[1].clone());
            if r > item.lo && r < item.hi {
                roots.push(RealRoot::Rational(r));
            }
        }
        Some(_) => {
            let st = SturmChain::build(&deflated)?;
            let c = st.roots_in_open(&item.lo, &item.hi);
            if c > 0 {
                stack.push(IsoWorkItem {
                    poly: deflated,
                    sturm: st,
                    lo: item.lo,
                    hi: item.hi,
                    cnt: c,
                });
            }
        }
    }
    Ok(())
}

/// Isolate all roots of a square-free polynomial on an open interval `(a, b)` where `f(a) != 0`
/// and `f(b) != 0`, strictly iteratively (no recursion on exact midpoint deflation).
fn isolate_square_free_open(sf_poly: &PolyZ, a: &BigRat, b: &BigRat) -> Result<Vec<RealRoot>> {
    let mut roots = Vec::new();
    let f = sf_poly.primitive_pos_lead();
    let Some(deg) = f.degree() else {
        return Ok(roots);
    };
    if deg == 0 {
        return Ok(roots);
    }
    if deg == 1 {
        let r = BigRat::from_ratio(-f.coeffs[0].clone(), f.coeffs[1].clone());
        if &r > a && &r < b {
            roots.push(RealRoot::Rational(r));
        }
        return Ok(roots);
    }

    let sturm0 = SturmChain::build(&f)?;
    let cnt0 = sturm0.roots_in_open(a, b);
    if cnt0 == 0 {
        return Ok(roots);
    }

    let mut stack = vec![IsoWorkItem {
        poly: f,
        sturm: sturm0,
        lo: a.clone(),
        hi: b.clone(),
        cnt: cnt0,
    }];

    while let Some(item) = stack.pop() {
        checkpoint()?;
        if item.cnt == 0 {
            continue;
        }
        if item.cnt == 1 {
            let s_lo = item.poly.sign_at_rat(&item.lo);
            let s_hi = item.poly.sign_at_rat(&item.hi);
            debug_assert!(s_lo != 0 && s_hi != 0 && s_lo != s_hi);
            roots.push(RealRoot::Algebraic {
                poly: item.poly,
                lo: item.lo,
                hi: item.hi,
                sign_lo: s_lo,
                sign_hi: s_hi,
            });
            continue;
        }
        let mid = &(&item.lo + &item.hi) / &BigRat::from_i64(2);
        if item.poly.sign_at_rat(&mid) == 0 {
            push_deflated_midpoint(item, mid, &mut roots, &mut stack)?;
            continue;
        }
        let c_left = item.sturm.roots_in_open(&item.lo, &mid);
        let c_right = item.cnt - c_left;
        if c_right > 0 {
            stack.push(IsoWorkItem {
                poly: item.poly.clone(),
                sturm: item.sturm.clone(),
                lo: mid.clone(),
                hi: item.hi,
                cnt: c_right,
            });
        }
        if c_left > 0 {
            stack.push(IsoWorkItem {
                poly: item.poly,
                sturm: item.sturm,
                lo: item.lo,
                hi: mid,
                cnt: c_left,
            });
        }
    }

    sort_and_dedup_roots(&mut roots)?;
    Ok(roots)
}

/// Isolate all roots of square-free `sf_poly` in `[0, 1]`, strictly ascending.
pub(super) fn isolate_square_free_in_unit(sf_poly: &PolyZ) -> Result<Vec<RealRoot>> {
    let f = sf_poly.primitive_pos_lead();
    let Some(deg) = f.degree() else {
        return Ok(Vec::new());
    };
    if deg == 0 {
        return Ok(Vec::new());
    }
    let zero = BigRat::zero();
    let one = BigRat::one();
    if deg == 1 {
        let r = BigRat::from_ratio(-f.coeffs[0].clone(), f.coeffs[1].clone());
        return Ok(if r >= zero && r <= one {
            vec![RealRoot::Rational(r)]
        } else {
            Vec::new()
        });
    }

    let mut rem = f;
    let mut has_zero = false;
    let mut has_one = false;
    if rem.sign_at_rat(&zero) == 0 {
        has_zero = true;
        let x_poly = PolyZ::from_coeffs(vec![BigInt::ZERO, BigInt::from(1u8)]);
        rem = rem.exact_div_primitive(&x_poly);
    }
    if rem.degree().is_some_and(|d| d > 0) && rem.sign_at_rat(&one) == 0 {
        has_one = true;
        let xm1 = PolyZ::from_coeffs(vec![BigInt::from(-1i8), BigInt::from(1u8)]);
        rem = rem.exact_div_primitive(&xm1);
    }

    let mut roots = Vec::new();
    if has_zero {
        roots.push(RealRoot::Rational(zero.clone()));
    }
    roots.extend(isolate_square_free_open(&rem, &zero, &one)?);
    if has_one {
        roots.push(RealRoot::Rational(one));
    }
    Ok(roots)
}

/// Isolate all distinct real roots of `poly` in `[0, 1]` as `(root, multiplicity)`, ascending.
pub(super) fn isolate_all_roots_in_unit(poly: &PolyZ) -> Result<Vec<(RealRoot, usize)>> {
    let factors = poly.square_free_factors()?;
    let mut all: Vec<(RealRoot, usize)> = Vec::new();
    for (fac, mult) in factors {
        for r in isolate_square_free_in_unit(&fac)? {
            all.push((r, mult));
        }
    }
    // At most <= 9 roots from a curve polynomial; insertion sort is optimal here.
    for i in 1..all.len() {
        let mut j = i;
        while j > 0 {
            let (left, right) = all.split_at_mut(j);
            if compare_roots(&mut left[j - 1].0, &mut right[0].0)? == Ordering::Greater {
                all.swap(j - 1, j);
                j -= 1;
            } else {
                break;
            }
        }
    }
    Ok(all)
}

/// Strictly iterative `O(M log M)` bottom-up merge sort + exact deduplication for `RealRoot`.
pub(super) fn sort_and_dedup_roots(roots: &mut Vec<RealRoot>) -> Result<()> {
    let len = roots.len();
    if len <= 1 {
        return Ok(());
    }
    let mut buf: Vec<Option<RealRoot>> = try_vec_with_capacity(len)?;
    for r in roots.drain(..) {
        buf.push(Some(r));
    }
    let mut next_buf: Vec<Option<RealRoot>> = try_vec_with_capacity(len)?;
    next_buf.resize_with(len, || None);

    let mut width = 1usize;
    while width < len {
        let mut left = 0usize;
        while left < len {
            checkpoint()?;
            let mid = left.saturating_add(width).min(len);
            let right = mid.saturating_add(width).min(len);
            let mut idx_l = left;
            let mut idx_r = mid;
            let mut out = left;
            while idx_l < mid && idx_r < right {
                let ord = {
                    let (lo_slice, hi_slice) = buf.split_at_mut(mid);
                    let lhs = lo_slice[idx_l].as_mut().expect("merge slot populated");
                    let rhs = hi_slice[idx_r - mid]
                        .as_mut()
                        .expect("merge slot populated");
                    compare_roots(lhs, rhs)?
                };
                if ord == Ordering::Greater {
                    next_buf[out] = buf[idx_r].take();
                    idx_r += 1;
                } else {
                    next_buf[out] = buf[idx_l].take();
                    idx_l += 1;
                }
                out += 1;
            }
            while idx_l < mid {
                next_buf[out] = buf[idx_l].take();
                idx_l += 1;
                out += 1;
            }
            while idx_r < right {
                next_buf[out] = buf[idx_r].take();
                idx_r += 1;
                out += 1;
            }
            left = right;
        }
        std::mem::swap(&mut buf, &mut next_buf);
        width = width.saturating_mul(2);
    }

    for item in buf {
        let mut r = item.expect("sorted root populated");
        if let Some(last) = roots.last_mut() {
            if compare_roots(last, &mut r)? == Ordering::Equal {
                continue;
            }
        }
        try_push(roots, r)?;
    }
    Ok(())
}

/// Exact binary search for `target` in strictly sorted `events`.
pub(super) fn find_root_index(events: &mut [RealRoot], target: &RealRoot) -> Result<usize> {
    if let RealRoot::Rational(q) = target {
        if matches!(events.first(), Some(RealRoot::Rational(f)) if f == q) {
            return Ok(0);
        }
        if matches!(events.last(), Some(RealRoot::Rational(l)) if l == q) {
            return Ok(events.len() - 1);
        }
    }
    let mut t = target.clone();
    let mut lo = 0usize;
    let mut hi = events.len();
    while lo < hi {
        checkpoint()?;
        let mid = lo + (hi - lo) / 2;
        match compare_roots(&mut events[mid], &mut t)? {
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
            Ordering::Equal => return Ok(mid),
        }
    }
    Err(Error::Render(
        "internal invariant: parameter event missing from sorted segment events".into(),
    ))
}

/// Extract an exact rational open sub-interval `(ra, rb)` strictly inside `(t_lo, t_hi)`.
pub(super) fn rational_open_subinterval(
    t_lo: &RealRoot,
    t_hi: &RealRoot,
) -> Result<(BigRat, BigRat)> {
    let mut a = t_lo.clone();
    let mut b = t_hi.clone();
    loop {
        checkpoint()?;
        let (a_lo, a_hi) = a.bracket();
        let (b_lo, b_hi) = b.bracket();
        if a_hi < b_lo {
            return Ok((a_hi, b_lo));
        }
        let wa = &a_hi - &a_lo;
        let wb = &b_hi - &b_lo;
        if !wa.is_zero() && (wb.is_zero() || wa >= wb) {
            a.bisect_once()?;
        } else if !wb.is_zero() {
            b.bisect_once()?;
        } else {
            return Err(Error::Render(
                "internal invariant: degenerate monotone parameter interval".into(),
            ));
        }
    }
}

/// Extract a low-bit-width exact rational witness strictly inside `(t_lo, t_hi)`.
pub(super) fn extract_interior_witness(t_lo: &RealRoot, t_hi: &RealRoot) -> Result<BigRat> {
    let (ra, rb) = rational_open_subinterval(t_lo, t_hi)?;
    Ok(simplest_dyadic_in_open(&ra, &rb))
}

/// Certify that `p` (`deg <= 3`) has no derivative zero strictly inside `(t_lo, t_hi)`.
/// Returns `Ok(Some(sign))` (`0` if constant, `+1`/`-1` if strictly monotone), or `Ok(None)`.
pub(super) fn certify_poly_monotone_on_open(
    p: &PolyZ,
    t_lo: &mut RealRoot,
    t_hi: &mut RealRoot,
    witness: &BigRat,
) -> Result<Option<i8>> {
    let dp = p.deriv();
    let Some(deg) = dp.degree() else {
        return Ok(Some(0));
    };
    if deg == 0 {
        let s = match dp.coeffs[0].sign() {
            Sign::Plus => 1,
            Sign::Minus => -1,
            Sign::NoSign => 0,
        };
        return Ok(Some(s));
    }

    let mut crit_roots: Vec<RealRoot> = Vec::new();
    if deg == 1 {
        let r = BigRat::from_ratio(-dp.coeffs[0].clone(), dp.coeffs[1].clone());
        crit_roots.push(RealRoot::Rational(r));
    } else {
        debug_assert_eq!(deg, 2);
        let q = dp.primitive_pos_lead();
        let c0 = &q.coeffs[0];
        let c1 = &q.coeffs[1];
        let c2 = &q.coeffs[2];
        let disc = c1 * c1 - BigInt::from(4u8) * c2 * c0;
        match disc.sign() {
            Sign::Minus => {}
            Sign::NoSign => {
                let r = BigRat::from_ratio(-c1.clone(), BigInt::from(2u8) * c2);
                crit_roots.push(RealRoot::Rational(r));
            }
            Sign::Plus => {
                let v = BigRat::from_ratio(-c1.clone(), BigInt::from(2u8) * c2);
                let max_c = if c0.magnitude() >= c1.magnitude() {
                    BigInt::from(c0.magnitude().clone())
                } else {
                    BigInt::from(c1.magnitude().clone())
                };
                let bound_int = BigInt::from(2u8) + (&max_c / c2);
                let neg_m = BigRat::from_ratio(-bound_int.clone(), BigInt::from(1u8));
                let pos_m = BigRat::from_ratio(bound_int, BigInt::from(1u8));
                let s_neg = q.sign_at_rat(&neg_m);
                let s_v = q.sign_at_rat(&v);
                let s_pos = q.sign_at_rat(&pos_m);
                crit_roots.push(RealRoot::Algebraic {
                    poly: q.clone(),
                    lo: neg_m,
                    hi: v.clone(),
                    sign_lo: s_neg,
                    sign_hi: s_v,
                });
                crit_roots.push(RealRoot::Algebraic {
                    poly: q,
                    lo: v,
                    hi: pos_m,
                    sign_lo: s_v,
                    sign_hi: s_pos,
                });
            }
        }
    }

    for mut r in crit_roots {
        if compare_roots(t_lo, &mut r)? == Ordering::Less
            && compare_roots(&mut r, t_hi)? == Ordering::Less
        {
            return Ok(None);
        }
    }
    Ok(Some(dp.sign_at_rat(witness)))
}

/// Exact comparison of `axis(t_root)` against rational `target` (`<`, `=`, `>`).
pub(super) fn eval_axis_cmp_rat(
    exact: &ExactCurve,
    axis: Axis,
    t_root: &RealRoot,
    target: &BigRat,
) -> Result<Ordering> {
    let (poly, scale) = exact.axis_poly_and_scale(axis);
    let f_keep = poly_scaled_minus_rat_keep_sign(poly, scale, target);
    let sign = match t_root {
        RealRoot::Rational(r) => f_keep.sign_at_rat(r),
        RealRoot::Algebraic { .. } => {
            let mut t_mut = t_root.clone();
            let mut resolved: Option<i8> = None;
            for _ in 0..4 {
                if let RealRoot::Rational(r) = &t_mut {
                    resolved = Some(f_keep.sign_at_rat(r));
                    break;
                }
                let (lo, hi) = t_mut.bracket();
                let (e_lo, e_hi) = f_keep.eval_centered_enclosure_deg3(&lo, &hi);
                if e_lo.is_positive() {
                    resolved = Some(1);
                    break;
                }
                if e_hi.is_negative() {
                    resolved = Some(-1);
                    break;
                }
                t_mut.bisect_once()?;
            }
            if let Some(s) = resolved {
                s
            } else {
                t_mut.sign_of_poly(&f_keep)?
            }
        }
    };
    Ok(sign.cmp(&0))
}

/// Isolate the unique strict interior root `t* in (t_lo, t_hi)` of `axis(t) == target` on a
/// strictly `axis`-monotone arc where `sign(axis(t_lo) - target) != sign(axis(t_hi) - target)`
/// (both non-zero). Sturm-free and zero-bisection for rational endpoints!
pub(super) fn isolate_unique_monotone_axis_root(
    exact: &ExactCurve,
    axis: Axis,
    target: &BigRat,
    t_lo: &RealRoot,
    t_hi: &RealRoot,
) -> Result<RealRoot> {
    let (poly, scale) = exact.axis_poly_and_scale(axis);
    let p_diff = poly_scaled_minus_rat(poly, scale, target);
    if p_diff.degree() == Some(1) {
        return Ok(RealRoot::Rational(BigRat::from_ratio(
            -p_diff.coeffs[0].clone(),
            p_diff.coeffs[1].clone(),
        )));
    }
    let f = p_diff.primitive_pos_lead();
    let g = PolyZ::gcd(&f, &f.deriv())?;
    let p_sf = f.exact_div_primitive(&g);
    if p_sf.degree() == Some(1) {
        return Ok(RealRoot::Rational(BigRat::from_ratio(
            -p_sf.coeffs[0].clone(),
            p_sf.coeffs[1].clone(),
        )));
    }

    let mut lo_r = t_lo.clone();
    let mut hi_r = t_hi.clone();
    let s_lo_sf = lo_r.sign_of_poly(&p_sf)?;
    let s_hi_sf = hi_r.sign_of_poly(&p_sf)?;
    if s_lo_sf == 0 || s_hi_sf == 0 || s_lo_sf == s_hi_sf {
        return Err(Error::Render(
            "internal invariant: monotone crossing polynomial did not change sign across arc"
                .into(),
        ));
    }

    loop {
        checkpoint()?;
        let (a_lo, a_hi) = lo_r.bracket();
        let (b_lo, b_hi) = hi_r.bracket();
        if a_hi < b_lo {
            break;
        }
        let wa = &a_hi - &a_lo;
        let wb = &b_hi - &b_lo;
        if !wa.is_zero() && (wb.is_zero() || wa >= wb) {
            lo_r.bisect_once()?;
        } else {
            hi_r.bisect_once()?;
        }
    }

    let r_lo = loop {
        checkpoint()?;
        let cand = lo_r.bracket().1;
        let sc = p_sf.sign_at_rat(&cand);
        if sc == 0 {
            return Ok(RealRoot::Rational(cand));
        }
        if sc == s_lo_sf {
            break cand;
        }
        lo_r.bisect_once()?;
    };

    let r_hi = loop {
        checkpoint()?;
        let cand = hi_r.bracket().0;
        let sc = p_sf.sign_at_rat(&cand);
        if sc == 0 {
            return Ok(RealRoot::Rational(cand));
        }
        if sc == s_hi_sf {
            break cand;
        }
        hi_r.bisect_once()?;
    };

    Ok(RealRoot::Algebraic {
        poly: p_sf,
        lo: r_lo,
        hi: r_hi,
        sign_lo: s_lo_sf,
        sign_hi: s_hi_sf,
    })
}

/// Exact 1D coordinate along a supporting line `L`: value is `root * 2^scale_exp`.
#[derive(Debug, Clone)]
pub(super) struct LineCoord {
    pub(super) root: RealRoot,
    pub(super) scale_exp: i32,
}

impl LineCoord {
    pub(super) fn from_rat(val: BigRat, scale_exp: i32) -> Self {
        Self {
            root: RealRoot::Rational(val),
            scale_exp,
        }
    }
}

/// Shift `root` by `2^shift` (`shift >= 0`).
pub(super) fn shift_root_pow2(root: &RealRoot, shift: u32) -> Result<RealRoot> {
    if shift == 0 {
        return Ok(root.clone());
    }
    let s = i32::try_from(shift)
        .map_err(|_| Error::Render("exponent shift overflow in line coordinate".into()))?;
    let shift_usize = usize::try_from(shift)
        .map_err(|_| Error::Render("exponent shift overflow in line coordinate".into()))?;
    match root {
        RealRoot::Rational(r) => Ok(RealRoot::Rational(scale_rat_pow2(r, s))),
        RealRoot::Algebraic {
            poly,
            lo,
            hi,
            sign_lo,
            sign_hi,
        } => {
            let deg = poly.degree().unwrap_or(0);
            let mut shifted_coeffs = Vec::with_capacity(poly.coeffs.len());
            for (k, c) in poly.coeffs.iter().enumerate() {
                let bit_shift = (deg - k)
                    .checked_mul(shift_usize)
                    .ok_or_else(|| Error::Render("shift bit width overflow".into()))?;
                shifted_coeffs.push(c << bit_shift);
            }
            let g = PolyZ::from_coeffs(shifted_coeffs).primitive_pos_lead();
            Ok(RealRoot::Algebraic {
                poly: g,
                lo: scale_rat_pow2(lo, s),
                hi: scale_rat_pow2(hi, s),
                sign_lo: *sign_lo,
                sign_hi: *sign_hi,
            })
        }
    }
}

/// Exact comparison of two `LineCoord`s (cancelling shared binary exponent).
pub(super) fn compare_line_coords(a: &mut LineCoord, b: &mut LineCoord) -> Result<Ordering> {
    if a.scale_exp == b.scale_exp {
        return compare_roots(&mut a.root, &mut b.root);
    }
    let diff = i64::from(a.scale_exp) - i64::from(b.scale_exp);
    match (&mut a.root, &mut b.root) {
        (RealRoot::Rational(ra), RealRoot::Rational(rb)) => {
            let d = i32::try_from(diff)
                .map_err(|_| Error::Render("scale difference overflow".into()))?;
            Ok(scale_rat_pow2(ra, d).cmp(rb))
        }
        (RealRoot::Rational(ra), _) => {
            let d = i32::try_from(diff)
                .map_err(|_| Error::Render("scale difference overflow".into()))?;
            let mut scaled_a = RealRoot::Rational(scale_rat_pow2(ra, d));
            compare_roots(&mut scaled_a, &mut b.root)
        }
        (_, RealRoot::Rational(rb)) => {
            let d = i32::try_from(-diff)
                .map_err(|_| Error::Render("scale difference overflow".into()))?;
            let mut scaled_b = RealRoot::Rational(scale_rat_pow2(rb, d));
            compare_roots(&mut a.root, &mut scaled_b)
        }
        _ => {
            let common = a.scale_exp.min(b.scale_exp);
            let left_shift = a.scale_exp.abs_diff(common);
            let right_shift = b.scale_exp.abs_diff(common);
            let mut sa = shift_root_pow2(&a.root, left_shift)?;
            let mut sb = shift_root_pow2(&b.root, right_shift)?;
            compare_roots(&mut sa, &mut sb)
        }
    }
}

/// Strictly iterative `O(M log M)` bottom-up merge sort + exact deduplication for `LineCoord`.
pub(super) fn sort_and_dedup_line_coords(coords: &mut Vec<LineCoord>) -> Result<()> {
    let len = coords.len();
    if len <= 1 {
        return Ok(());
    }
    let mut buf: Vec<Option<LineCoord>> = try_vec_with_capacity(len)?;
    for c in coords.drain(..) {
        buf.push(Some(c));
    }
    let mut next_buf: Vec<Option<LineCoord>> = try_vec_with_capacity(len)?;
    next_buf.resize_with(len, || None);

    let mut width = 1usize;
    while width < len {
        let mut left = 0usize;
        while left < len {
            checkpoint()?;
            let mid = left.saturating_add(width).min(len);
            let right = mid.saturating_add(width).min(len);
            let mut idx_l = left;
            let mut idx_r = mid;
            let mut out = left;
            while idx_l < mid && idx_r < right {
                let ord = {
                    let (lo_slice, hi_slice) = buf.split_at_mut(mid);
                    let lhs = lo_slice[idx_l].as_mut().expect("merge slot populated");
                    let rhs = hi_slice[idx_r - mid]
                        .as_mut()
                        .expect("merge slot populated");
                    compare_line_coords(lhs, rhs)?
                };
                if ord == Ordering::Greater {
                    next_buf[out] = buf[idx_r].take();
                    idx_r += 1;
                } else {
                    next_buf[out] = buf[idx_l].take();
                    idx_l += 1;
                }
                out += 1;
            }
            while idx_l < mid {
                next_buf[out] = buf[idx_l].take();
                idx_l += 1;
                out += 1;
            }
            while idx_r < right {
                next_buf[out] = buf[idx_r].take();
                idx_r += 1;
                out += 1;
            }
            left = right;
        }
        std::mem::swap(&mut buf, &mut next_buf);
        width = width.saturating_mul(2);
    }

    for item in buf {
        let mut c = item.expect("sorted coord populated");
        if let Some(last) = coords.last_mut() {
            if compare_line_coords(last, &mut c)? == Ordering::Equal {
                continue;
            }
        }
        try_push(coords, c)?;
    }
    Ok(())
}

/// Exact binary search for `target` in strictly sorted `coords`.
pub(super) fn find_line_coord_index(coords: &mut [LineCoord], target: &LineCoord) -> Result<usize> {
    let mut t = target.clone();
    let mut lo = 0usize;
    let mut hi = coords.len();
    while lo < hi {
        checkpoint()?;
        let mid = lo + (hi - lo) / 2;
        match compare_line_coords(&mut coords[mid], &mut t)? {
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
            Ordering::Equal => return Ok(mid),
        }
    }
    Err(Error::Render(
        "internal invariant: line coordinate missing from sorted group coordinates".into(),
    ))
}

fn poly_rem_monic_rat(p: &[BigRat], f_monic: &[BigRat]) -> Vec<BigRat> {
    let d = f_monic.len() - 1;
    let mut rem = p.to_vec();
    while rem.len() > d {
        let top = rem.pop().expect("non-empty remainder");
        if !top.is_zero() {
            let offset = rem.len() - d;
            for (k, fk) in f_monic[..d].iter().enumerate() {
                if !fk.is_zero() {
                    rem[offset + k] = &rem[offset + k] - &(&top * fk);
                }
            }
        }
    }
    rem.resize_with(d, BigRat::zero);
    rem
}

fn mat_mul_rat(a: &[Vec<BigRat>], b: &[Vec<BigRat>]) -> Result<Vec<Vec<BigRat>>> {
    let d = a.len();
    let mut out = vec![vec![BigRat::zero(); d]; d];
    for i in 0..d {
        checkpoint()?;
        for k in 0..d {
            if a[i][k].is_zero() {
                continue;
            }
            for j in 0..d {
                if !b[k][j].is_zero() {
                    out[i][j] = &out[i][j] + &(&a[i][k] * &b[k][j]);
                }
            }
        }
    }
    Ok(out)
}

fn char_poly_faddeev_leverrier(mat: &[Vec<BigRat>]) -> Result<Vec<BigRat>> {
    let dim = mat.len();
    let mut coeffs = vec![BigRat::zero(); dim + 1];
    coeffs[dim] = BigRat::one();
    if dim == 1 {
        coeffs[0] = -&mat[0][0];
        return Ok(coeffs);
    }
    let mut cur_mat = vec![vec![BigRat::zero(); dim]; dim];
    for (row_idx, row) in cur_mat.iter_mut().enumerate() {
        row[row_idx] = BigRat::one();
    }
    for k in 1..=dim {
        checkpoint()?;
        let prod = mat_mul_rat(mat, &cur_mat)?;
        let mut trace = BigRat::zero();
        for (diag, row) in prod.iter().enumerate() {
            trace = &trace + &row[diag];
        }
        let k_i64 = i64::try_from(k).expect("small algebraic degree fits i64");
        let ck = &(-&trace) / &BigRat::from_i64(k_i64);
        coeffs[dim - k] = ck.clone();
        if k < dim {
            cur_mat = prod;
            for (diag, row) in cur_mat.iter_mut().enumerate() {
                row[diag] = &row[diag] + &ck;
            }
        }
    }
    Ok(coeffs)
}

enum ImageFacChecker {
    Linear(BigRat),
    Higher { poly: PolyZ, sturm: SturmChain },
}

fn find_unique_image_root(
    checkers: &[ImageFacChecker],
    v_lo: &BigRat,
    v_hi: &BigRat,
) -> Option<RealRoot> {
    let mut total_roots = 0usize;
    let mut winner: Option<RealRoot> = None;
    for chk in checkers {
        match chk {
            ImageFacChecker::Linear(r) => {
                if r == v_lo || r == v_hi {
                    return None;
                }
                if r > v_lo && r < v_hi {
                    total_roots += 1;
                    winner = Some(RealRoot::Rational(r.clone()));
                }
            }
            ImageFacChecker::Higher { poly: fp, sturm } => {
                let sl = fp.sign_at_rat(v_lo);
                let sh = fp.sign_at_rat(v_hi);
                if sl == 0 || sh == 0 {
                    return None;
                }
                let cnt = sturm.roots_in_open(v_lo, v_hi);
                total_roots += cnt;
                if cnt == 1 {
                    winner = Some(RealRoot::Algebraic {
                        poly: fp.clone(),
                        lo: v_lo.clone(),
                        hi: v_hi.clone(),
                        sign_lo: sl,
                        sign_hi: sh,
                    });
                }
            }
        }
        if total_roots > 1 {
            return None;
        }
    }
    if total_roots == 1 {
        winner
    } else {
        None
    }
}

/// Exact algebraic representation (`RealRoot`) of `v = poly(t_root)` (`deg(poly) <= 3`).
pub(super) fn materialize_poly_image_root(t_root: &mut RealRoot, poly: &PolyZ) -> Result<RealRoot> {
    if poly.degree().is_none_or(|d| d == 0) {
        let c0 = poly.coeff(0);
        return Ok(RealRoot::Rational(BigRat::from_ratio(
            c0,
            BigInt::from(1u8),
        )));
    }
    if let RealRoot::Rational(r) = t_root {
        return Ok(RealRoot::Rational(poly.eval_rat(r)));
    }

    let RealRoot::Algebraic { poly: f, .. } = t_root else {
        unreachable!()
    };
    let f = f.clone();
    let d = f.degree().expect("algebraic root poly has deg >= 2");
    let lead = &f.coeffs[d];
    let f_monic: Vec<BigRat> = f
        .coeffs
        .iter()
        .map(|c| BigRat::from_ratio(c.clone(), lead.clone()))
        .collect();
    let p_rat: Vec<BigRat> = poly
        .coeffs
        .iter()
        .map(|c| BigRat::from_ratio(c.clone(), BigInt::from(1u8)))
        .collect();

    let mut cols: Vec<Vec<BigRat>> = Vec::with_capacity(d);
    cols.push(poly_rem_monic_rat(&p_rat, &f_monic));
    for j in 1..d {
        checkpoint()?;
        let mut shifted = Vec::with_capacity(d + 1);
        shifted.push(BigRat::zero());
        shifted.extend(cols[j - 1].iter().cloned());
        cols.push(poly_rem_monic_rat(&shifted, &f_monic));
    }
    let mut mat = vec![vec![BigRat::zero(); d]; d];
    for r in 0..d {
        for c in 0..d {
            mat[r][c] = cols[c][r].clone();
        }
    }

    let chi_rat = char_poly_faddeev_leverrier(&mat)?;
    let m_raw = rat_coeffs_to_poly_z(&chi_rat);
    let sq_factors = m_raw.square_free_factors()?;

    if sq_factors.len() == 1 && sq_factors[0].0.degree() == Some(1) {
        let lin = &sq_factors[0].0;
        let r = BigRat::from_ratio(-lin.coeffs[0].clone(), lin.coeffs[1].clone());
        return Ok(RealRoot::Rational(r));
    }

    let mut checkers = Vec::with_capacity(sq_factors.len());
    for (fac, _) in sq_factors {
        let fd = fac.degree().unwrap_or(0);
        if fd == 1 {
            let r = BigRat::from_ratio(-fac.coeffs[0].clone(), fac.coeffs[1].clone());
            checkers.push(ImageFacChecker::Linear(r));
        } else if fd >= 2 {
            let sturm = SturmChain::build(&fac)?;
            checkers.push(ImageFacChecker::Higher { poly: fac, sturm });
        }
    }

    loop {
        checkpoint()?;
        if let RealRoot::Rational(r) = t_root {
            return Ok(RealRoot::Rational(poly.eval_rat(r)));
        }
        let (t_lo, t_hi) = t_root.bracket();
        let (v_lo, v_hi) = poly.eval_centered_enclosure_deg3(&t_lo, &t_hi);
        if let Some(winner) = find_unique_image_root(&checkers, &v_lo, &v_hi) {
            return Ok(winner);
        }
        t_root.bisect_once()?;
    }
}

fn compose_poly(outer: &PolyZ, inner: &PolyZ) -> PolyZ {
    if outer.is_zero() {
        return PolyZ::zero();
    }
    let mut acc = PolyZ::zero();
    for c in outer.coeffs.iter().rev() {
        acc = acc.mul(inner).add(&PolyZ::constant(c.clone()));
    }
    acc.primitive_pos_lead()
}

fn extract_monotone_start_rat(
    ts: &mut RealRoot,
    te: &mut RealRoot,
    ut: &mut LineCoord,
    curve_poly: &PolyZ,
    curve_scale: i32,
    increasing: bool,
) -> Result<BigRat> {
    loop {
        checkpoint()?;
        if let RealRoot::Rational(r) = ts {
            return Ok(r.clone());
        }
        let (_, hi) = ts.bracket();
        let mut hi_root = RealRoot::Rational(hi.clone());
        if compare_roots(&mut hi_root, te)? == Ordering::Less {
            let mut u_hi = LineCoord::from_rat(curve_poly.eval_rat(&hi), curve_scale);
            let ord = compare_line_coords(&mut u_hi, ut)?;
            let on_start = if increasing {
                ord == Ordering::Less
            } else {
                ord == Ordering::Greater
            };
            if on_start {
                return Ok(hi);
            }
        }
        ts.bisect_once()?;
    }
}

fn extract_monotone_end_rat(
    te: &mut RealRoot,
    lo_t: &BigRat,
    ut: &mut LineCoord,
    curve_poly: &PolyZ,
    curve_scale: i32,
    increasing: bool,
) -> Result<BigRat> {
    loop {
        checkpoint()?;
        if let RealRoot::Rational(r) = te {
            return Ok(r.clone());
        }
        let (lo, _) = te.bracket();
        if &lo > lo_t {
            let mut u_lo = LineCoord::from_rat(curve_poly.eval_rat(&lo), curve_scale);
            let ord = compare_line_coords(&mut u_lo, ut)?;
            let on_end = if increasing {
                ord == Ordering::Greater
            } else {
                ord == Ordering::Less
            };
            if on_end {
                return Ok(lo);
            }
        }
        te.bisect_once()?;
    }
}

fn solve_rational_pullback(
    curve_poly: &PolyZ,
    curve_scale: i32,
    u_rat: &BigRat,
    u_scale: i32,
    lo_t: BigRat,
    hi_t: BigRat,
) -> Result<RealRoot> {
    let exp_diff = i32::try_from(i64::from(curve_scale) - i64::from(u_scale))
        .map_err(|_| Error::Render("scale exponent overflow during pullback".into()))?;
    let f = poly_scaled_minus_rat(curve_poly, exp_diff, u_rat);
    let factors = f.square_free_factors()?;
    let mut f_sf = PolyZ::constant(BigInt::from(1u8));
    for (fac, _) in &factors {
        f_sf = f_sf.mul(fac).primitive_pos_lead();
    }
    if f_sf.degree() == Some(1) {
        let r = BigRat::from_ratio(-f_sf.coeffs[0].clone(), f_sf.coeffs[1].clone());
        return Ok(RealRoot::Rational(r));
    }
    let s_lo = f_sf.sign_at_rat(&lo_t);
    let s_hi = f_sf.sign_at_rat(&hi_t);
    debug_assert!(s_lo != 0 && s_hi != 0 && s_lo != s_hi);
    Ok(RealRoot::Algebraic {
        poly: f_sf,
        lo: lo_t,
        hi: hi_t,
        sign_lo: s_lo,
        sign_hi: s_hi,
    })
}

/// Sturm-free pullback of exact `LineCoord` `u_target` strictly inside the open image of a
/// strictly monotone piece `[t_start, t_end]`.
pub(super) fn pullback_strict_interior(
    u_target: &LineCoord,
    curve_poly: &PolyZ,
    curve_scale: i32,
    t_start: &RealRoot,
    t_end: &RealRoot,
    increasing: bool,
) -> Result<RealRoot> {
    let mut ts = t_start.clone();
    let mut te = t_end.clone();
    let mut ut = u_target.clone();

    let mut lo_t = extract_monotone_start_rat(
        &mut ts,
        &mut te,
        &mut ut,
        curve_poly,
        curve_scale,
        increasing,
    )?;
    let mut hi_t =
        extract_monotone_end_rat(&mut te, &lo_t, &mut ut, curve_poly, curve_scale, increasing)?;
    debug_assert!(lo_t < hi_t);

    if let RealRoot::Rational(r) = &ut.root {
        return solve_rational_pullback(curve_poly, curve_scale, r, ut.scale_exp, lo_t, hi_t);
    }

    let common = curve_scale.min(ut.scale_exp);
    let shift_c = usize::try_from(curve_scale.abs_diff(common))
        .map_err(|_| Error::Render("exponent shift overflow during pullback".into()))?;
    let p_aligned = if shift_c == 0 {
        curve_poly.clone()
    } else {
        PolyZ::from_coeffs(curve_poly.coeffs.iter().map(|c| c << shift_c).collect())
    };
    let mut u_aligned = shift_root_pow2(&ut.root, ut.scale_exp.abs_diff(common))?;

    let (m_aligned, orig_w_lo, orig_w_hi) = match &u_aligned {
        RealRoot::Algebraic { poly, lo, hi, .. } => (poly.clone(), lo.clone(), hi.clone()),
        RealRoot::Rational(r) => {
            return solve_rational_pullback(curve_poly, curve_scale, r, common, lo_t, hi_t);
        }
    };

    let two = BigRat::from_i64(2);
    loop {
        checkpoint()?;
        if let RealRoot::Rational(r) = &u_aligned {
            return solve_rational_pullback(curve_poly, curve_scale, r, common, lo_t, hi_t);
        }
        let wa = p_aligned.eval_rat(&lo_t);
        let wb = p_aligned.eval_rat(&hi_t);
        if wa > orig_w_lo && wa < orig_w_hi && wb > orig_w_lo && wb < orig_w_hi {
            break;
        }
        let mid = &(&lo_t + &hi_t) / &two;
        let mut w_mid_root = RealRoot::Rational(p_aligned.eval_rat(&mid));
        match compare_roots(&mut w_mid_root, &mut u_aligned)? {
            Ordering::Equal => return Ok(RealRoot::Rational(mid)),
            Ordering::Less => {
                if increasing {
                    lo_t = mid;
                } else {
                    hi_t = mid;
                }
            }
            Ordering::Greater => {
                if increasing {
                    hi_t = mid;
                } else {
                    lo_t = mid;
                }
            }
        }
    }

    let h = compose_poly(&m_aligned, &p_aligned);
    let h_factors = h.square_free_factors()?;
    for (fac, _) in &h_factors {
        let sl = fac.sign_at_rat(&lo_t);
        let sh = fac.sign_at_rat(&hi_t);
        if sl != 0 && sh != 0 && sl != sh {
            if fac.degree() == Some(1) {
                let r = BigRat::from_ratio(-fac.coeffs[0].clone(), fac.coeffs[1].clone());
                return Ok(RealRoot::Rational(r));
            }
            return Ok(RealRoot::Algebraic {
                poly: fac.clone(),
                lo: lo_t,
                hi: hi_t,
                sign_lo: sl,
                sign_hi: sh,
            });
        }
    }

    let mut h_sf = PolyZ::constant(BigInt::from(1u8));
    for (fac, _) in &h_factors {
        h_sf = h_sf.mul(fac).primitive_pos_lead();
    }
    let sl = h_sf.sign_at_rat(&lo_t);
    let sh = h_sf.sign_at_rat(&hi_t);
    Ok(RealRoot::Algebraic {
        poly: h_sf,
        lo: lo_t,
        hi: hi_t,
        sign_lo: sl,
        sign_hi: sh,
    })
}
