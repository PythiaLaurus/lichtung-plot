use std::cmp::Ordering;

use kurbo::PathSeg;
use num_bigint::{BigInt, BigUint, Sign};

use crate::operation;
use crate::Error;
use crate::Result;

use super::exact::{
    gcd_biguint, lcm_biguint, poly_scaled_minus_rat, seg_points, Axis, BigRat, DyadicF64,
    ExactCurve, PolyZ,
};
use super::roots::{
    compare_line_coords, compare_roots, isolate_all_roots_in_unit, isolate_square_free_in_unit,
    materialize_poly_image_root, pullback_strict_interior, LineCoord, RealRoot,
};

#[derive(Clone, PartialEq, Eq)]
struct Vec2Int {
    x: BigInt,
    y: BigInt,
}

impl Vec2Int {
    fn zero() -> Self {
        Self {
            x: BigInt::ZERO,
            y: BigInt::ZERO,
        }
    }

    fn is_zero(&self) -> bool {
        self.x == BigInt::ZERO && self.y == BigInt::ZERO
    }

    fn add(&self, rhs: &Self) -> Self {
        Self {
            x: &self.x + &rhs.x,
            y: &self.y + &rhs.y,
        }
    }

    fn sub(&self, rhs: &Self) -> Self {
        Self {
            x: &self.x - &rhs.x,
            y: &self.y - &rhs.y,
        }
    }

    fn scale(&self, k: &BigInt) -> Self {
        Self {
            x: &self.x * k,
            y: &self.y * k,
        }
    }

    fn scale_i64(&self, k: i64) -> Self {
        let factor = BigInt::from(k);
        self.scale(&factor)
    }

    fn cross(&self, rhs: &Self) -> BigInt {
        &self.x * &rhs.y - &self.y * &rhs.x
    }

    fn nonzero_axis(&self) -> Option<Axis> {
        if self.x != BigInt::ZERO {
            Some(Axis::X)
        } else if self.y != BigInt::ZERO {
            Some(Axis::Y)
        } else {
            None
        }
    }

    fn coord(&self, axis: Axis) -> &BigInt {
        match axis {
            Axis::X => &self.x,
            Axis::Y => &self.y,
        }
    }
}

struct PolyVecInt {
    c: [Vec2Int; 4],
    deg: u8,
}

impl PolyVecInt {
    fn cross_with(&self, v: &Vec2Int) -> PolyZ {
        PolyZ::from_coeffs(vec![
            self.c[0].cross(v),
            self.c[1].cross(v),
            self.c[2].cross(v),
            self.c[3].cross(v),
        ])
    }

    fn coord_poly(&self, axis: Axis) -> PolyZ {
        PolyZ::from_coeffs(vec![
            self.c[0].coord(axis).clone(),
            self.c[1].coord(axis).clone(),
            self.c[2].coord(axis).clone(),
            self.c[3].coord(axis).clone(),
        ])
    }
}

/// Exact affine parameter mapping `s = a * t + b` (`a != 0`) satisfying `Q(a*t + b) == P(t)`.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct AffineReparam {
    pub(super) a: BigRat,
    pub(super) b: BigRat,
}

impl AffineReparam {
    pub(super) fn identity() -> Self {
        Self {
            a: BigRat::one(),
            b: BigRat::zero(),
        }
    }

    pub(super) fn eval_s(&self, t: &BigRat) -> BigRat {
        &(&self.a * t) + &self.b
    }

    pub(super) fn eval_t(&self, s: &BigRat) -> BigRat {
        &(s - &self.b) / &self.a
    }

    pub(super) fn inverse(&self) -> Self {
        let inv_a = self.a.recip();
        let inv_b = -&(&self.b * &inv_a);
        Self { a: inv_a, b: inv_b }
    }

    /// Compose `second(first(t))`.
    pub(super) fn compose(first: &Self, second: &Self) -> Self {
        Self {
            a: &second.a * &first.a,
            b: &(&second.a * &first.b) + &second.b,
        }
    }
}

/// Exact affine image `u = map.a * t + map.b` of a `RealRoot` (`deg(G) == deg(F)`).
pub(super) fn affine_map_root(root: &RealRoot, map: &AffineReparam) -> Result<RealRoot> {
    operation::checkpoint()?;
    match root {
        RealRoot::Rational(r) => Ok(RealRoot::Rational(map.eval_s(r))),
        RealRoot::Algebraic { poly, lo, hi, .. } => {
            let deg = poly
                .degree()
                .ok_or_else(|| Error::Render("algebraic root polynomial is zero".into()))?;
            let inv = map.inverse();
            let common_den = BigInt::from(lcm_biguint(
                inv.a.den().magnitude(),
                inv.b.den().magnitude(),
            ));
            let p_coef = inv.a.num() * (&common_den / inv.a.den());
            let q_coef = inv.b.num() * (&common_den / inv.b.den());
            // t = (p_coef * u + q_coef) / common_den
            // G(u) = sum_{k=0}^deg c_k * (p_coef*u + q_coef)^k * common_den^{deg-k}
            let lin = PolyZ::from_coeffs(vec![q_coef, p_coef]);
            let mut lin_pows = Vec::with_capacity(deg + 1);
            lin_pows.push(PolyZ::constant(BigInt::from(1u8)));
            for k in 1..=deg {
                operation::checkpoint()?;
                lin_pows.push(lin_pows[k - 1].mul(&lin));
            }
            let mut m_pows = Vec::with_capacity(deg + 1);
            m_pows.push(BigInt::from(1u8));
            for k in 1..=deg {
                m_pows.push(&m_pows[k - 1] * &common_den);
            }
            let mut mapped = PolyZ::zero();
            for k in 0..=deg {
                if poly.coeffs[k] != BigInt::ZERO {
                    let scalar = &poly.coeffs[k] * &m_pows[deg - k];
                    mapped = mapped.add(&lin_pows[k].scale(&scalar));
                }
            }
            let mapped = mapped.primitive_pos_lead();
            let u0 = map.eval_s(lo);
            let u1 = map.eval_s(hi);
            let (new_lo, new_hi) = if map.a.is_positive() {
                (u0, u1)
            } else {
                (u1, u0)
            };
            let sign_lo = mapped.sign_at_rat(&new_lo);
            let sign_hi = mapped.sign_at_rat(&new_hi);
            if sign_lo == 0 || sign_hi == 0 || sign_lo == sign_hi {
                return Err(Error::Render(
                    "affine root image lost sign change across isolating bracket".into(),
                ));
            }
            Ok(RealRoot::Algebraic {
                poly: mapped,
                lo: new_lo,
                hi: new_hi,
                sign_lo,
                sign_hi,
            })
        }
    }
}

pub(super) struct OverlapData {
    pub(super) reparam: AffineReparam,
    pub(super) p_lo: BigRat,
    pub(super) p_hi: BigRat,
    pub(super) q_lo: BigRat,
    pub(super) q_hi: BigRat,
    pub(super) p_lo_to_q: BigRat,
    pub(super) p_hi_to_q: BigRat,
}

/// Exact coincidence classification for two non-collinear quadratic/cubic segments.
pub(super) enum CoincidenceOutcome {
    Distinct,
    SameUnderlyingDisjoint {
        reparam: AffineReparam,
    },
    EndpointTouch {
        reparam: AffineReparam,
        t_p: BigRat,
        s_q: BigRat,
    },
    Overlap(Box<OverlapData>),
}

pub(super) struct NonCollinearIntersectionResult {
    pub(super) coincidence: CoincidenceOutcome,
    pub(super) isolated_pairs: Vec<(RealRoot, RealRoot)>,
}

struct DecomposedCurve {
    pts: [(DyadicF64, DyadicF64); 4],
    count: usize,
    is_cubic: bool,
}

fn decompose_nonline_pts(seg: PathSeg) -> Result<DecomposedCurve> {
    let is_cubic = match seg {
        PathSeg::Quad(_) => false,
        PathSeg::Cubic(_) => true,
        PathSeg::Line(_) => {
            return Err(Error::Render(
                "line segment passed to non-collinear intersection solver".into(),
            ));
        }
    };
    let (pts, count) = seg_points(seg);
    let zero_d = DyadicF64 {
        mantissa: 0,
        exp: 0,
    };
    let mut out = [(zero_d, zero_d); 4];
    for (idx, pt) in pts.iter().take(count).enumerate() {
        let dx = DyadicF64::from_f64(pt.x)
            .ok_or_else(|| Error::Render(format!("non-finite x coordinate {}", pt.x).into()))?;
        let dy = DyadicF64::from_f64(pt.y)
            .ok_or_else(|| Error::Render(format!("non-finite y coordinate {}", pt.y).into()))?;
        out[idx] = (dx, dy);
    }
    Ok(DecomposedCurve {
        pts: out,
        count,
        is_cubic,
    })
}

fn per_axis_min_exp(a: &[(DyadicF64, DyadicF64)], b: &[(DyadicF64, DyadicF64)]) -> (i32, i32) {
    let mut min_x: Option<i32> = None;
    let mut min_y: Option<i32> = None;
    for &(x, y) in a.iter().chain(b.iter()) {
        if x.mantissa != 0 {
            min_x = Some(min_x.map_or(x.exp, |cur| cur.min(x.exp)));
        }
        if y.mantissa != 0 {
            min_y = Some(min_y.map_or(y.exp, |cur| cur.min(y.exp)));
        }
    }
    (min_x.unwrap_or(0), min_y.unwrap_or(0))
}

fn build_poly_vec(pts: &[(DyadicF64, DyadicF64)], is_cubic: bool, exps: (i32, i32)) -> PolyVecInt {
    let (ex, ey) = exps;
    let scaled = |idx: usize| Vec2Int {
        x: pts[idx].0.to_scaled_bigint(ex),
        y: pts[idx].1.to_scaled_bigint(ey),
    };
    let c = if is_cubic {
        let v0 = scaled(0);
        let v1 = scaled(1);
        let v2 = scaled(2);
        let v3 = scaled(3);
        let c1 = v1.sub(&v0).scale_i64(3);
        let c2 = v0.sub(&v1.scale_i64(2)).add(&v2).scale_i64(3);
        let c3 = v3.sub(&v2.scale_i64(3)).add(&v1.scale_i64(3)).sub(&v0);
        [v0, c1, c2, c3]
    } else {
        let v0 = scaled(0);
        let v1 = scaled(1);
        let v2 = scaled(2);
        let c1 = v1.sub(&v0).scale_i64(2);
        let c2 = v0.sub(&v1.scale_i64(2)).add(&v2);
        [v0, c1, c2, Vec2Int::zero()]
    };
    let deg = if !c[3].is_zero() {
        3
    } else if !c[2].is_zero() {
        2
    } else {
        u8::from(!c[1].is_zero())
    };
    PolyVecInt { c, deg }
}

fn verify_reparam_exact(p: &PolyVecInt, q: &PolyVecInt, deg: u8, a: &BigRat, b: &BigRat) -> bool {
    let pa = a.num();
    let qa = a.den();
    let pb = b.num();
    let qb = b.den();

    let pa2 = pa * pa;
    let qa2 = qa * qa;
    let pb2 = pb * pb;
    let qb2 = qb * qb;

    match deg {
        2 => {
            if q.c[2].scale(&pa2) != p.c[2].scale(&qa2) {
                return false;
            }
            let lhs1 = q.c[1]
                .scale(&(pa * qb))
                .add(&q.c[2].scale(&(BigInt::from(2u8) * pa * pb)));
            if lhs1 != p.c[1].scale(&(qa * qb)) {
                return false;
            }
            let lhs0 = q.c[0]
                .scale(&qb2)
                .add(&q.c[1].scale(&(pb * qb)))
                .add(&q.c[2].scale(&pb2));
            lhs0 == p.c[0].scale(&qb2)
        }
        3 => {
            let pa3 = &pa2 * pa;
            let qa3 = &qa2 * qa;
            let pb3 = &pb2 * pb;
            let qb3 = &qb2 * qb;
            let three = BigInt::from(3u8);
            let two = BigInt::from(2u8);

            if q.c[3].scale(&pa3) != p.c[3].scale(&qa3) {
                return false;
            }
            let lhs2 = q.c[2]
                .scale(qb)
                .add(&q.c[3].scale(&(&three * pb)))
                .scale(&pa2);
            if lhs2 != p.c[2].scale(&(&qa2 * qb)) {
                return false;
            }
            let lhs1 = q.c[1]
                .scale(&qb2)
                .add(&q.c[2].scale(&(&two * pb * qb)))
                .add(&q.c[3].scale(&(&three * &pb2)))
                .scale(pa);
            if lhs1 != p.c[1].scale(&(qa * &qb2)) {
                return false;
            }
            let lhs0 = q.c[0]
                .scale(&qb3)
                .add(&q.c[1].scale(&(pb * &qb2)))
                .add(&q.c[2].scale(&(&pb2 * qb)))
                .add(&q.c[3].scale(&pb3));
            lhs0 == p.c[0].scale(&qb3)
        }
        _ => false,
    }
}

fn solve_unique_affine(p: &PolyVecInt, q: &PolyVecInt, deg: u8) -> Option<AffineReparam> {
    let (a, b) = match deg {
        2 => {
            let denom_a = q.c[1].cross(&q.c[2]);
            if denom_a == BigInt::ZERO {
                return None;
            }
            let numer_a = p.c[1].cross(&q.c[2]);
            if numer_a == BigInt::ZERO {
                return None;
            }
            let a = BigRat::from_ratio(numer_a, denom_a);
            let axis = q.c[2].nonzero_axis()?;
            let c1k = BigRat::from_ratio(p.c[1].coord(axis).clone(), BigInt::from(1u8));
            let d1k = BigRat::from_ratio(q.c[1].coord(axis).clone(), BigInt::from(1u8));
            let d2k = BigRat::from_ratio(q.c[2].coord(axis).clone(), BigInt::from(1u8));
            let denom_b = &(&BigRat::from_i64(2) * &a) * &d2k;
            let b = &(&c1k - &(&a * &d1k)) / &denom_b;
            (a, b)
        }
        3 => {
            if p.c[3].cross(&q.c[3]) != BigInt::ZERO {
                return None;
            }
            let axis = q.c[3].nonzero_axis()?;
            let r3 = BigRat::from_ratio(p.c[3].coord(axis).clone(), q.c[3].coord(axis).clone());
            if r3.is_zero() {
                return None;
            }
            let d2_x_d3 = q.c[2].cross(&q.c[3]);
            let a = if d2_x_d3 == BigInt::ZERO {
                let d1_x_d3 = q.c[1].cross(&q.c[3]);
                if d1_x_d3 == BigInt::ZERO {
                    return None;
                }
                let c1_x_d3 = p.c[1].cross(&q.c[3]);
                if c1_x_d3 == BigInt::ZERO {
                    return None;
                }
                BigRat::from_ratio(c1_x_d3, d1_x_d3)
            } else {
                let c2_x_d3 = p.c[2].cross(&q.c[3]);
                let r2 = BigRat::from_ratio(c2_x_d3, d2_x_d3);
                if !r2.is_positive() {
                    return None;
                }
                &r3 / &r2
            };
            if a.is_zero() {
                return None;
            }
            let a2 = &a * &a;
            let c2k = BigRat::from_ratio(p.c[2].coord(axis).clone(), BigInt::from(1u8));
            let d2k = BigRat::from_ratio(q.c[2].coord(axis).clone(), BigInt::from(1u8));
            let d3k = BigRat::from_ratio(q.c[3].coord(axis).clone(), BigInt::from(1u8));
            let denom_b = &(&BigRat::from_i64(3) * &a2) * &d3k;
            let b = &(&c2k - &(&a2 * &d2k)) / &denom_b;
            (a, b)
        }
        _ => return None,
    };

    verify_reparam_exact(p, q, deg, &a, &b).then_some(AffineReparam { a, b })
}

fn classify_noncollinear_coincidence(p: &PolyVecInt, q: &PolyVecInt) -> CoincidenceOutcome {
    if p.deg != q.deg {
        return CoincidenceOutcome::Distinct;
    }
    let Some(reparam) = solve_unique_affine(p, q, p.deg) else {
        return CoincidenceOutcome::Distinct;
    };

    let zero = BigRat::zero();
    let one = BigRat::one();
    let t_q0 = reparam.eval_t(&zero);
    let t_q1 = reparam.eval_t(&one);
    let (q_in_p_lo, q_in_p_hi) = if t_q0 <= t_q1 {
        (t_q0, t_q1)
    } else {
        (t_q1, t_q0)
    };
    let t_lo = if q_in_p_lo > zero { q_in_p_lo } else { zero };
    let t_hi = if q_in_p_hi < one { q_in_p_hi } else { one };

    match t_lo.cmp(&t_hi) {
        Ordering::Greater => CoincidenceOutcome::SameUnderlyingDisjoint { reparam },
        Ordering::Equal => {
            let s_q = reparam.eval_s(&t_lo);
            CoincidenceOutcome::EndpointTouch {
                reparam,
                t_p: t_lo,
                s_q,
            }
        }
        Ordering::Less => {
            let p_lo_to_q = reparam.eval_s(&t_lo);
            let p_hi_to_q = reparam.eval_s(&t_hi);
            let (q_lo, q_hi) = if p_lo_to_q <= p_hi_to_q {
                (p_lo_to_q.clone(), p_hi_to_q.clone())
            } else {
                (p_hi_to_q.clone(), p_lo_to_q.clone())
            };
            CoincidenceOutcome::Overlap(Box::new(OverlapData {
                reparam,
                p_lo: t_lo,
                p_hi: t_hi,
                q_lo,
                q_hi,
                p_lo_to_q,
                p_hi_to_q,
            }))
        }
    }
}

struct Elimination {
    r_poly: PolyZ,
    d_poly: PolyZ,
    n_poly: PolyZ,
    singular_s_quad: Option<PolyZ>,
}

fn build_elimination(p: &PolyVecInt, q: &PolyVecInt) -> Result<Elimination> {
    operation::checkpoint()?;
    let mut delta_c = p.c.clone();
    delta_c[0] = delta_c[0].sub(&q.c[0]);
    let delta = PolyVecInt {
        c: delta_c,
        deg: p.deg,
    };

    let (r_poly, d_poly, n_poly, singular_s_quad) = match q.deg {
        2 => {
            let d1_x_d2 = q.c[1].cross(&q.c[2]);
            let n_poly = delta.cross_with(&q.c[2]);
            let d_poly = PolyZ::constant(d1_x_d2.clone());
            let delta_x_d1 = delta.cross_with(&q.c[1]);
            let r_poly = n_poly.mul(&n_poly).add(&delta_x_d1.scale(&d1_x_d2));
            (r_poly, d_poly, n_poly, None)
        }
        3 => {
            let alpha2 = q.c[2].cross(&q.c[3]);
            let alpha1 = q.c[1].cross(&q.c[3]);
            let axis = q.c[3]
                .nonzero_axis()
                .ok_or_else(|| Error::Render("degree-3 curve missing cubic term".into()))?;
            let beta3 = q.c[3].coord(axis);
            let beta2 = q.c[2].coord(axis);
            let beta1 = q.c[1].coord(axis);
            let u = delta.cross_with(&q.c[3]);
            let v = delta.coord_poly(axis);

            if alpha2 == BigInt::ZERO {
                let a1_2 = &alpha1 * &alpha1;
                let a1_3 = &a1_2 * &alpha1;
                let u2 = u.mul(&u);
                let u3 = u2.mul(&u);
                let r_poly = u3
                    .scale(beta3)
                    .add(&u2.scale(&(beta2 * &alpha1)))
                    .add(&u.scale(&(beta1 * &a1_2)))
                    .sub(&v.scale(&a1_3));
                (r_poly, PolyZ::constant(alpha1), u, None)
            } else {
                let a2_2 = &alpha2 * &alpha2;
                let gamma = &alpha2 * beta2 - &alpha1 * beta3;
                let d_const = &a2_2 * beta1 - &gamma * &alpha1;
                let d_poly = PolyZ::constant(d_const.clone()).add(&u.scale(&(&alpha2 * beta3)));
                let n_poly = v.scale(&a2_2).sub(&u.scale(&gamma));

                let n2 = n_poly.mul(&n_poly);
                let nd = n_poly.mul(&d_poly);
                let d2 = d_poly.mul(&d_poly);
                let r_poly = n2.scale(&alpha2).add(&nd.scale(&alpha1)).sub(&u.mul(&d2));

                let a_s =
                    PolyZ::from_coeffs(vec![d_const, &alpha1 * &alpha2 * beta3, &a2_2 * beta3])
                        .primitive_pos_lead();
                (r_poly, d_poly, n_poly, Some(a_s))
            }
        }
        _ => {
            return Err(Error::Render(
                "non-collinear curve must have algebraic degree 2 or 3".into(),
            ));
        }
    };

    Ok(Elimination {
        r_poly: r_poly.primitive_pos_lead(),
        d_poly,
        n_poly,
        singular_s_quad,
    })
}

fn rational_quotient_enclosure(
    n_poly: &PolyZ,
    d_poly: &PolyZ,
    lo: &BigRat,
    hi: &BigRat,
) -> Option<(BigRat, BigRat)> {
    let (d_lo, d_hi) = d_poly.eval_centered_enclosure_deg3(lo, hi);
    if !(d_lo.is_positive() || d_hi.is_negative()) {
        return None;
    }
    let (n_lo, n_hi) = n_poly.eval_centered_enclosure_deg3(lo, hi);
    let q1 = &n_lo / &d_lo;
    let q2 = &n_lo / &d_hi;
    let q3 = &n_hi / &d_lo;
    let q4 = &n_hi / &d_hi;
    let mut s_min = q1.clone();
    let mut s_max = q1;
    for q in [q2, q3, q4] {
        if q < s_min {
            s_min = q.clone();
        }
        if q > s_max {
            s_max = q;
        }
    }
    Some((s_min, s_max))
}

fn pair_algebraic_t_to_s(
    t_root: &mut RealRoot,
    n_poly: &PolyZ,
    d_poly: &PolyZ,
    s_candidates: &mut [RealRoot],
) -> Result<RealRoot> {
    loop {
        operation::checkpoint()?;
        if let RealRoot::Rational(tr) = t_root {
            let s_val = &n_poly.eval_rat(tr) / &d_poly.eval_rat(tr);
            return Ok(RealRoot::Rational(s_val));
        }
        let (t_lo, t_hi) = t_root.bracket();
        if let Some((s_lo, s_hi)) = rational_quotient_enclosure(n_poly, d_poly, &t_lo, &t_hi) {
            let mut matching = Vec::new();
            for (idx, sc) in s_candidates.iter().enumerate() {
                let (c_lo, c_hi) = sc.bracket();
                if c_hi >= s_lo && s_hi >= c_lo {
                    matching.push(idx);
                }
            }
            if matching.is_empty() {
                return Err(Error::Render(
                    "regular intersection parameter failed to match any partner root".into(),
                ));
            }
            if matching.len() == 1 {
                return Ok(s_candidates[matching[0]].clone());
            }
            let t_w = &t_hi - &t_lo;
            let mut best_s_idx: Option<usize> = None;
            let mut best_s_w = BigRat::zero();
            for &idx in &matching {
                let (c_lo, c_hi) = s_candidates[idx].bracket();
                let width = &c_hi - &c_lo;
                if width > best_s_w {
                    best_s_w = width;
                    best_s_idx = Some(idx);
                }
            }
            if let Some(s_idx) = best_s_idx {
                if best_s_w > t_w {
                    s_candidates[s_idx].bisect_once()?;
                    continue;
                }
            }
        }
        t_root.bisect_once()?;
    }
}

fn isolate_singular_s_roots(a_q: &PolyZ) -> Result<Vec<RealRoot>> {
    if a_q.degree() != Some(2) {
        return Ok(Vec::new());
    }
    let disc =
        &a_q.coeffs[1] * &a_q.coeffs[1] - BigInt::from(4u8) * &a_q.coeffs[2] * &a_q.coeffs[0];
    match disc.sign() {
        Sign::Minus => Ok(Vec::new()),
        Sign::NoSign => {
            let s_cusp =
                BigRat::from_ratio(-a_q.coeffs[1].clone(), BigInt::from(2u8) * &a_q.coeffs[2]);
            if s_cusp >= BigRat::zero() && s_cusp <= BigRat::one() {
                Ok(vec![RealRoot::Rational(s_cusp)])
            } else {
                Ok(Vec::new())
            }
        }
        Sign::Plus => isolate_square_free_in_unit(a_q),
    }
}

fn find_same_curve_off_diagonal_nodes(
    reparam: &AffineReparam,
    elim_pq: &Elimination,
    elim_qp: &Elimination,
) -> Result<Vec<(RealRoot, RealRoot)>> {
    let mut pairs = Vec::new();
    let (Some(a_q), Some(a_p)) = (&elim_pq.singular_s_quad, &elim_qp.singular_s_quad) else {
        return Ok(pairs);
    };
    if a_q.degree() != Some(2) || a_p.degree() != Some(2) {
        return Ok(pairs);
    }
    let disc =
        &a_q.coeffs[1] * &a_q.coeffs[1] - BigInt::from(4u8) * &a_q.coeffs[2] * &a_q.coeffs[0];
    if disc.sign() != Sign::Plus {
        return Ok(pairs);
    }
    let q_nodes = isolate_square_free_in_unit(a_q)?;
    let p_nodes = isolate_square_free_in_unit(a_p)?;
    for t_node in &p_nodes {
        let mut mapped_s = affine_map_root(t_node, reparam)?;
        for s_node in &q_nodes {
            let mut s_copy = s_node.clone();
            if compare_roots(&mut mapped_s, &mut s_copy)? != Ordering::Equal {
                pairs.push((t_node.clone(), s_copy));
            }
        }
    }
    Ok(pairs)
}

/// Exact single-edge self-intersection (crunode) of a non-collinear cubic in `[0, 1]^2`.
pub(super) fn find_cubic_self_intersection(
    ec: &ExactCurve,
) -> Result<Option<(RealRoot, RealRoot)>> {
    operation::checkpoint()?;
    let x1 = ec.px.coeff(1);
    let y1 = ec.py.coeff(1);
    let x2 = ec.px.coeff(2);
    let y2 = ec.py.coeff(2);
    let x3 = ec.px.coeff(3);
    let y3 = ec.py.coeff(3);

    let alpha2 = &x2 * &y3 - &y2 * &x3;
    if alpha2 == BigInt::ZERO {
        return Ok(None);
    }
    let c1x3 = &x1 * &y3 - &y1 * &x3;
    let c1x2 = &x1 * &y2 - &y1 * &x2;

    let sum_roots = BigRat::from_ratio(-c1x3, alpha2.clone());
    let prod_roots = &(&sum_roots * &sum_roots) - &BigRat::from_ratio(c1x2, alpha2);

    let den = BigInt::from(lcm_biguint(
        sum_roots.den().magnitude(),
        prod_roots.den().magnitude(),
    ));
    let coef_a = den.clone();
    let coef_b = -(sum_roots.num() * (&den / sum_roots.den()));
    let coef_c = prod_roots.num() * (&den / prod_roots.den());
    if &coef_b * &coef_b - BigInt::from(4u8) * &coef_a * &coef_c <= BigInt::ZERO {
        return Ok(None);
    }

    let q_node = PolyZ::from_coeffs(vec![coef_c, coef_b, coef_a]).primitive_pos_lead();
    let roots = isolate_all_roots_in_unit(&q_node)?;
    if roots.len() == 2 {
        Ok(Some((roots[0].0.clone(), roots[1].0.clone())))
    } else {
        Ok(None)
    }
}

/// Provably enumerate all coincidence and isolated intersections in `[0, 1]^2` between
/// two non-collinear quadratic/cubic `PathSeg` curves.
pub(super) fn find_noncollinear_intersections(
    p_seg: PathSeg,
    q_seg: PathSeg,
) -> Result<NonCollinearIntersectionResult> {
    operation::checkpoint()?;
    let p_dec = decompose_nonline_pts(p_seg)?;
    let q_dec = decompose_nonline_pts(q_seg)?;
    let exps = per_axis_min_exp(&p_dec.pts[..p_dec.count], &q_dec.pts[..q_dec.count]);
    let p_poly = build_poly_vec(&p_dec.pts[..p_dec.count], p_dec.is_cubic, exps);
    let q_poly = build_poly_vec(&q_dec.pts[..q_dec.count], q_dec.is_cubic, exps);

    let coincidence = classify_noncollinear_coincidence(&p_poly, &q_poly);
    let elim_pq = build_elimination(&p_poly, &q_poly)?;
    let elim_qp = build_elimination(&q_poly, &p_poly)?;

    let maybe_reparam = match &coincidence {
        CoincidenceOutcome::Overlap(ov) => Some(&ov.reparam),
        CoincidenceOutcome::EndpointTouch { reparam, .. }
        | CoincidenceOutcome::SameUnderlyingDisjoint { reparam } => Some(reparam),
        CoincidenceOutcome::Distinct => None,
    };
    if let Some(reparam) = maybe_reparam {
        let isolated_pairs = find_same_curve_off_diagonal_nodes(reparam, &elim_pq, &elim_qp)?;
        return Ok(NonCollinearIntersectionResult {
            coincidence,
            isolated_pairs,
        });
    }

    let t_roots = isolate_all_roots_in_unit(&elim_pq.r_poly)?;
    let mut s_roots: Vec<RealRoot> = isolate_all_roots_in_unit(&elim_qp.r_poly)?
        .into_iter()
        .map(|(root, _)| root)
        .collect();
    let q_singular_s = match &elim_pq.singular_s_quad {
        Some(a_q) => isolate_singular_s_roots(a_q)?,
        None => Vec::new(),
    };

    let d_minus_n = elim_pq.d_poly.sub(&elim_pq.n_poly);
    let mut pairs = Vec::new();
    for (mut t_root, _) in t_roots {
        operation::checkpoint()?;
        let d_sign = t_root.sign_of_poly(&elim_pq.d_poly)?;
        if d_sign == 0 {
            for s_node in &q_singular_s {
                pairs.push((t_root.clone(), s_node.clone()));
            }
        } else {
            let n_sign = t_root.sign_of_poly(&elim_pq.n_poly)?;
            let dmn_sign = t_root.sign_of_poly(&d_minus_n)?;
            let in_unit = if d_sign > 0 {
                n_sign >= 0 && dmn_sign >= 0
            } else {
                n_sign <= 0 && dmn_sign <= 0
            };
            if !in_unit {
                continue;
            }
            let s_root =
                pair_algebraic_t_to_s(&mut t_root, &elim_pq.n_poly, &elim_pq.d_poly, &mut s_roots)?;
            pairs.push((t_root, s_root));
        }
    }

    Ok(NonCollinearIntersectionResult {
        coincidence,
        isolated_pairs: pairs,
    })
}

// ---------------------------------------------------------------------------
// Exact collinear classification, supporting lines, and monotone decomposition
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(super) struct SupportingLine {
    pub(super) x0: BigInt,
    pub(super) y0: BigInt,
    pub(super) vx: BigInt,
    pub(super) vy: BigInt,
    pub(super) scale_x: i32,
    pub(super) scale_y: i32,
    pub(super) axis: Axis,
}

pub(super) enum LineRelation {
    SameLine,
    ParallelDistinct,
    IntersectPoint(BigRat, BigRat),
}

fn shift_poly_nonneg(poly: &PolyZ, shift: u32) -> PolyZ {
    if shift == 0 || poly.is_zero() {
        return poly.clone();
    }
    let bits = usize::try_from(shift).unwrap_or(usize::MAX);
    PolyZ::from_coeffs(poly.coeffs.iter().map(|c| c << bits).collect())
}

impl SupportingLine {
    /// Primitive integer polynomial `F(s)` (`deg <= 3`) whose roots satisfy `Q(s) in L`.
    pub(super) fn eval_on_curve(&self, q: &ExactCurve) -> PolyZ {
        if self.vy == BigInt::ZERO {
            return poly_scaled_minus_rat(
                &q.py,
                q.scale_y - self.scale_y,
                &BigRat::from_ratio(self.y0.clone(), BigInt::from(1u8)),
            );
        }
        if self.vx == BigInt::ZERO {
            return poly_scaled_minus_rat(
                &q.px,
                q.scale_x - self.scale_x,
                &BigRat::from_ratio(self.x0.clone(), BigInt::from(1u8)),
            );
        }

        let ex = q.scale_x.min(self.scale_x);
        let horiz_q = shift_poly_nonneg(&q.px, q.scale_x.abs_diff(ex));
        let x0_shift = usize::try_from(self.scale_x.abs_diff(ex)).unwrap_or(usize::MAX);
        let x0_s = &self.x0 << x0_shift;
        let term1 = horiz_q.sub(&PolyZ::constant(x0_s)).scale(&self.vy);
        let e1 = i64::from(ex) + i64::from(self.scale_y);

        let ey = q.scale_y.min(self.scale_y);
        let vert_q = shift_poly_nonneg(&q.py, q.scale_y.abs_diff(ey));
        let y0_shift = usize::try_from(self.scale_y.abs_diff(ey)).unwrap_or(usize::MAX);
        let y0_s = &self.y0 << y0_shift;
        let term2 = vert_q.sub(&PolyZ::constant(y0_s)).scale(&self.vx);
        let e2 = i64::from(ey) + i64::from(self.scale_x);

        let diff = if e1 >= e2 {
            let delta = u32::try_from(e1 - e2).unwrap_or(u32::MAX);
            shift_poly_nonneg(&term1, delta).sub(&term2)
        } else {
            let delta = u32::try_from(e2 - e1).unwrap_or(u32::MAX);
            term1.sub(&shift_poly_nonneg(&term2, delta))
        };
        diff.primitive_pos_lead()
    }

    pub(super) fn relation(&self, other: &Self) -> Result<LineRelation> {
        let synth = ExactCurve {
            px: PolyZ::from_coeffs(vec![self.x0.clone(), self.vx.clone()]),
            scale_x: self.scale_x,
            py: PolyZ::from_coeffs(vec![self.y0.clone(), self.vy.clone()]),
            scale_y: self.scale_y,
        };
        let f = other.eval_on_curve(&synth);
        match f.degree() {
            None => Ok(LineRelation::SameLine),
            Some(0) => Ok(LineRelation::ParallelDistinct),
            Some(1) => {
                let u = BigRat::from_ratio(-f.coeffs[0].clone(), f.coeffs[1].clone());
                let (ix, iy) = synth.eval_point(&u);
                Ok(LineRelation::IntersectPoint(ix, iy))
            }
            _ => Err(Error::Render(
                "line evaluated on line unexpectedly exceeded degree 1".into(),
            )),
        }
    }
}

#[derive(Clone)]
pub(super) enum CurveClass {
    Constant,
    Collinear {
        algebraic_degree: u8,
        line: SupportingLine,
    },
    NonCollinear {
        algebraic_degree: u8,
    },
}

pub(super) fn classify_exact_curve(ec: &ExactCurve) -> CurveClass {
    let dx = ec.px.degree().unwrap_or(0);
    let dy = ec.py.degree().unwrap_or(0);
    let deg = u8::try_from(dx.max(dy)).unwrap_or(3);
    if deg == 0 {
        return CurveClass::Constant;
    }

    let x1 = ec.px.coeff(1);
    let y1 = ec.py.coeff(1);
    let x2 = ec.px.coeff(2);
    let y2 = ec.py.coeff(2);
    let x3 = ec.px.coeff(3);
    let y3 = ec.py.coeff(3);

    let collinear =
        (&x1 * &y2 == &y1 * &x2) && (&x1 * &y3 == &y1 * &x3) && (&x2 * &y3 == &y2 * &x3);
    if !collinear {
        return CurveClass::NonCollinear {
            algebraic_degree: deg,
        };
    }

    let (mut vx, mut vy) = if x3 != BigInt::ZERO || y3 != BigInt::ZERO {
        (x3, y3)
    } else if x2 != BigInt::ZERO || y2 != BigInt::ZERO {
        (x2, y2)
    } else {
        (x1, y1)
    };
    let g = gcd_biguint(vx.magnitude().clone(), vy.magnitude().clone());
    if g > BigUint::from(1u8) {
        let gi = BigInt::from(g);
        vx /= &gi;
        vy /= &gi;
    }
    let axis = if vx == BigInt::ZERO { Axis::Y } else { Axis::X };
    CurveClass::Collinear {
        algebraic_degree: deg,
        line: SupportingLine {
            x0: ec.px.coeff(0),
            y0: ec.py.coeff(0),
            vx,
            vy,
            scale_x: ec.scale_x,
            scale_y: ec.scale_y,
            axis,
        },
    }
}

#[derive(Clone)]
pub(super) struct MonotonePiece {
    pub(super) t_start: RealRoot,
    pub(super) t_end: RealRoot,
    pub(super) increasing: bool,
    pub(super) u_lo: LineCoord,
    pub(super) u_hi: LineCoord,
}

#[derive(Clone)]
pub(super) struct CollinearDecomposition {
    pub(super) algebraic_degree: u8,
    pub(super) line: SupportingLine,
    pub(super) pieces: Vec<MonotonePiece>,
}

pub(super) fn decompose_collinear_curve(
    ec: &ExactCurve,
    algebraic_degree: u8,
    line: &SupportingLine,
) -> Result<CollinearDecomposition> {
    operation::checkpoint()?;
    let (poly, scale) = ec.axis_poly_and_scale(line.axis);
    let dp = poly.deriv();
    let crit_raw = if dp.degree().is_some_and(|d| d > 0) {
        isolate_all_roots_in_unit(&dp)?
    } else {
        Vec::new()
    };

    let zero = BigRat::zero();
    let one = BigRat::one();
    let mut bp_t = Vec::with_capacity(crit_raw.len() + 2);
    let mut bp_u = Vec::with_capacity(crit_raw.len() + 2);
    bp_t.push(RealRoot::Rational(zero.clone()));
    bp_u.push(LineCoord::from_rat(poly.eval_rat(&zero), scale));

    for (mut r, _) in crit_raw {
        if r.endpoint_flag().is_some() {
            continue;
        }
        let u_root = materialize_poly_image_root(&mut r, poly)?;
        bp_t.push(r);
        bp_u.push(LineCoord {
            root: u_root,
            scale_exp: scale,
        });
    }

    bp_t.push(RealRoot::Rational(one.clone()));
    bp_u.push(LineCoord::from_rat(poly.eval_rat(&one), scale));

    let mut pieces = Vec::with_capacity(bp_t.len().saturating_sub(1));
    for k in 0..bp_t.len().saturating_sub(1) {
        let mut ua = bp_u[k].clone();
        let mut ub = bp_u[k + 1].clone();
        let (increasing, u_lo, u_hi) = match compare_line_coords(&mut ua, &mut ub)? {
            Ordering::Less => (true, ua, ub),
            Ordering::Greater => (false, ub, ua),
            Ordering::Equal => {
                return Err(Error::Render(
                    "monotone collinear piece had equal endpoint coordinates".into(),
                ));
            }
        };
        pieces.push(MonotonePiece {
            t_start: bp_t[k].clone(),
            t_end: bp_t[k + 1].clone(),
            increasing,
            u_lo,
            u_hi,
        });
    }

    Ok(CollinearDecomposition {
        algebraic_degree,
        line: line.clone(),
        pieces,
    })
}

/// Find all exact `[0, 1]` parameters on a decomposed collinear curve where `u(t) == u_target`.
pub(super) fn all_hits_on_collinear(
    u_target: &LineCoord,
    ec: &ExactCurve,
    decomp: &CollinearDecomposition,
) -> Result<Vec<RealRoot>> {
    let (poly, scale) = ec.axis_poly_and_scale(decomp.line.axis);
    let mut hits = Vec::new();
    let mut ut = u_target.clone();
    let n_pieces = decomp.pieces.len();

    for (k, piece) in decomp.pieces.iter().enumerate() {
        operation::checkpoint()?;
        let mut u_start = if piece.increasing {
            piece.u_lo.clone()
        } else {
            piece.u_hi.clone()
        };
        if compare_line_coords(&mut ut, &mut u_start)? == Ordering::Equal {
            hits.push(piece.t_start.clone());
        }

        let mut u_lo = piece.u_lo.clone();
        let mut u_hi = piece.u_hi.clone();
        if compare_line_coords(&mut ut, &mut u_lo)? == Ordering::Greater
            && compare_line_coords(&mut ut, &mut u_hi)? == Ordering::Less
        {
            let t_hit = pullback_strict_interior(
                &ut,
                poly,
                scale,
                &piece.t_start,
                &piece.t_end,
                piece.increasing,
            )?;
            hits.push(t_hit);
        }

        if k + 1 == n_pieces {
            let mut u_end = if piece.increasing {
                piece.u_hi.clone()
            } else {
                piece.u_lo.clone()
            };
            if compare_line_coords(&mut ut, &mut u_end)? == Ordering::Equal {
                hits.push(piece.t_end.clone());
            }
        }
    }
    Ok(hits)
}

/// Intersect a decomposed collinear curve with a non-collinear curve, returning `(t_col, s_noncol, u)`.
pub(super) fn intersect_collinear_noncollinear(
    col_ec: &ExactCurve,
    col_decomp: &CollinearDecomposition,
    noncol_ec: &ExactCurve,
) -> Result<Vec<(RealRoot, RealRoot, LineCoord)>> {
    let f_noncol = col_decomp.line.eval_on_curve(noncol_ec);
    let noncol_roots = isolate_all_roots_in_unit(&f_noncol)?;
    let (nc_poly, nc_scale) = noncol_ec.axis_poly_and_scale(col_decomp.line.axis);

    let mut out = Vec::new();
    for (mut r_nc, _) in noncol_roots {
        operation::checkpoint()?;
        let u_root = materialize_poly_image_root(&mut r_nc, nc_poly)?;
        let u_coord = LineCoord {
            root: u_root,
            scale_exp: nc_scale,
        };
        for t_col in all_hits_on_collinear(&u_coord, col_ec, col_decomp)? {
            out.push((t_col, r_nc.clone(), u_coord.clone()));
        }
    }
    Ok(out)
}

/// For two collinear curves on the same supporting line, check whether they have any
/// positive-length overlap, or otherwise return all exact single-point contact pairs `(t_p, s_q)`.
pub(super) enum SameLineCheck {
    HasOverlap,
    SinglePointContacts(Vec<(RealRoot, RealRoot)>),
}

pub(super) fn check_same_line_overlap_or_contacts(
    p_decomp: &CollinearDecomposition,
    q_decomp: &CollinearDecomposition,
) -> Result<SameLineCheck> {
    let mut contacts: Vec<(RealRoot, RealRoot)> = Vec::new();
    for pp in &p_decomp.pieces {
        for qp in &q_decomp.pieces {
            operation::checkpoint()?;
            let mut p_lo = pp.u_lo.clone();
            let mut p_hi = pp.u_hi.clone();
            let mut q_lo = qp.u_lo.clone();
            let mut q_hi = qp.u_hi.clone();

            let mut ov_lo = if compare_line_coords(&mut p_lo, &mut q_lo)? == Ordering::Greater {
                p_lo
            } else {
                q_lo
            };
            let mut ov_hi = if compare_line_coords(&mut p_hi, &mut q_hi)? == Ordering::Less {
                p_hi
            } else {
                q_hi
            };

            match compare_line_coords(&mut ov_lo, &mut ov_hi)? {
                Ordering::Less => return Ok(SameLineCheck::HasOverlap),
                Ordering::Greater => {}
                Ordering::Equal => {
                    let t_touch = if compare_line_coords(&mut ov_lo.clone(), &mut pp.u_lo.clone())?
                        == Ordering::Equal
                    {
                        if pp.increasing {
                            pp.t_start.clone()
                        } else {
                            pp.t_end.clone()
                        }
                    } else if pp.increasing {
                        pp.t_end.clone()
                    } else {
                        pp.t_start.clone()
                    };
                    let s_touch = if compare_line_coords(&mut ov_lo.clone(), &mut qp.u_lo.clone())?
                        == Ordering::Equal
                    {
                        if qp.increasing {
                            qp.t_start.clone()
                        } else {
                            qp.t_end.clone()
                        }
                    } else if qp.increasing {
                        qp.t_end.clone()
                    } else {
                        qp.t_start.clone()
                    };
                    contacts.push((t_touch, s_touch));
                }
            }
        }
    }
    Ok(SameLineCheck::SinglePointContacts(contacts))
}
