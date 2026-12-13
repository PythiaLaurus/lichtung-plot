use std::cmp::Ordering;
use std::collections::BTreeMap;

use kurbo::{BezPath, CubicBez, Line, PathEl, PathSeg, Point, QuadBez};
use num_bigint::BigInt;

use crate::operation;
use crate::Error;
use crate::Result;

use super::arrange::{Arrangement, HalfEdgeId, SegId, VertexId};
use super::exact::{
    bigrat_to_f64_exact, canonical_f64, canonical_point, f64_to_bigrat_exact, point_bits_key,
    rat_coeffs_to_poly_z, rat_from_dyadic, scale_rat_pow2, seg_degree_rank, seg_end, seg_start,
    try_push, try_vec_fill, try_vec_with_capacity, BigRat, ExactCurve, PolyZ,
};
use super::roots::{compare_roots, RealRoot};
use super::rotation::TravelDir;
use super::verify::{verify_rounded_topology, ReconstructedSegment};

// ---------------------------------------------------------------------------
// Exact IEEE-754 coordinate & de Casteljau / blossom rounding
// ---------------------------------------------------------------------------

fn try_certify_enclosure(lo: &BigRat, hi: &BigRat, context: &str) -> Result<Option<f64>> {
    if lo == hi {
        return bigrat_to_f64_exact(lo)
            .map(|r| Some(r.value))
            .ok_or_else(|| Error::Render(format!("f64 overflow while rounding {context}").into()));
    }

    let sub_half = rat_from_dyadic(&BigInt::from(1u8), -1075);
    let neg_sub_half = -&sub_half;
    if lo >= &neg_sub_half && hi <= &sub_half {
        return Ok(Some(0.0));
    }

    match (bigrat_to_f64_exact(lo), bigrat_to_f64_exact(hi)) {
        (None, _) if lo.is_positive() => Err(Error::Render(
            format!("f64 overflow while rounding {context}").into(),
        )),
        (_, None) if hi.is_negative() => Err(Error::Render(
            format!("f64 overflow while rounding {context}").into(),
        )),
        (None, _) | (_, None) => {
            let ulp_max = rat_from_dyadic(&BigInt::from(1u8), 971);
            let width = hi - lo;
            if &width + &width <= ulp_max {
                let mid = &(lo + hi) / &BigRat::from_i64(2);
                let cm = bigrat_to_f64_exact(&mid).ok_or_else(|| {
                    Error::Render(format!("f64 overflow while rounding {context}").into())
                })?;
                return Ok(Some(cm.value));
            }
            Ok(None)
        }
        (Some(cl), Some(ch)) => {
            let fl = cl.value;
            let fh = ch.value;
            if fl.to_bits() == fh.to_bits() {
                return Ok(Some(fl));
            }
            if canonical_f64(fl.next_up()).to_bits() == fh.to_bits() {
                let gap = &f64_to_bigrat_exact(fh) - &f64_to_bigrat_exact(fl);
                let width = hi - lo;
                if &width + &width <= gap {
                    let mid = &(lo + hi) / &BigRat::from_i64(2);
                    let cm = bigrat_to_f64_exact(&mid).ok_or_else(|| {
                        Error::Render(format!("f64 overflow while rounding {context}").into())
                    })?;
                    return Ok(Some(cm.value));
                }
            }
            Ok(None)
        }
    }
}

fn round_axis_at_root(
    poly: &PolyZ,
    scale_exp: i32,
    t_root: &RealRoot,
    context: &str,
) -> Result<f64> {
    if poly.is_zero() {
        return Ok(0.0);
    }
    if let RealRoot::Rational(r) = t_root {
        let exact = scale_rat_pow2(&poly.eval_rat(r), scale_exp);
        return bigrat_to_f64_exact(&exact)
            .map(|res| res.value)
            .ok_or_else(|| Error::Render(format!("f64 overflow while rounding {context}").into()));
    }

    let mut t = t_root.clone();
    let mut checked_zero = false;
    loop {
        operation::checkpoint()?;
        if let RealRoot::Rational(r) = &t {
            let exact = scale_rat_pow2(&poly.eval_rat(r), scale_exp);
            return bigrat_to_f64_exact(&exact)
                .map(|res| res.value)
                .ok_or_else(|| {
                    Error::Render(format!("f64 overflow while rounding {context}").into())
                });
        }
        let (t_lo, t_hi) = t.bracket();
        let (e_lo, e_hi) = poly.eval_centered_enclosure_deg3(&t_lo, &t_hi);
        let lo = scale_rat_pow2(&e_lo, scale_exp);
        let hi = scale_rat_pow2(&e_hi, scale_exp);

        if let Some(val) = try_certify_enclosure(&lo, &hi, context)? {
            return Ok(val);
        }
        if !checked_zero && lo.is_negative() && hi.is_positive() {
            checked_zero = true;
            if t.sign_of_poly(poly)? == 0 {
                return Ok(0.0);
            }
        }
        t.bisect_once()?;
    }
}

fn poly_coeff_rat(poly: &PolyZ, idx: usize) -> BigRat {
    BigRat::from_ratio(poly.coeff(idx), BigInt::from(1u8))
}

fn enclose_blossom_quad(
    poly: &PolyZ,
    a_lo: &BigRat,
    a_hi: &BigRat,
    b_lo: &BigRat,
    b_hi: &BigRat,
) -> (BigRat, BigRat) {
    let two = BigRat::from_i64(2);
    let ma = &(a_lo + a_hi) / &two;
    let ra = &(a_hi - a_lo) / &two;
    let mb = &(b_lo + b_hi) / &two;
    let rb = &(b_hi - b_lo) / &two;

    let c0 = poly_coeff_rat(poly, 0);
    let c1 = poly_coeff_rat(poly, 1);
    let c2 = poly_coeff_rat(poly, 2);
    let half_c1 = &c1 / &two;

    let center = &(&c0 + &(&half_c1 * &(&ma + &mb))) + &(&c2 * &(&ma * &mb));
    if ra.is_zero() && rb.is_zero() {
        return (center.clone(), center);
    }
    let da = &half_c1 + &(&c2 * &mb);
    let db = &half_c1 + &(&c2 * &ma);
    let bound = &(&(&da.abs() * &ra) + &(&db.abs() * &rb)) + &(&c2.abs() * &(&ra * &rb));
    (&center - &bound, &center + &bound)
}

fn enclose_blossom_cubic(
    poly: &PolyZ,
    a_lo: &BigRat,
    a_hi: &BigRat,
    b_lo: &BigRat,
    b_hi: &BigRat,
) -> (BigRat, BigRat) {
    let two = BigRat::from_i64(2);
    let three = BigRat::from_i64(3);
    let ma = &(a_lo + a_hi) / &two;
    let ra = &(a_hi - a_lo) / &two;
    let mb = &(b_lo + b_hi) / &two;
    let rb = &(b_hi - b_lo) / &two;

    let c0 = poly_coeff_rat(poly, 0);
    let c1 = poly_coeff_rat(poly, 1);
    let c2 = poly_coeff_rat(poly, 2);
    let c3 = poly_coeff_rat(poly, 3);

    let ma2 = &ma * &ma;
    let mab = &ma * &mb;
    let c1_3 = &c1 / &three;
    let c2_3 = &c2 / &three;

    let term1 = &c1_3 * &(&(&two * &ma) + &mb);
    let term2 = &c2_3 * &(&ma2 + &(&two * &mab));
    let term3 = &c3 * &(&ma2 * &mb);
    let center = &(&(&c0 + &term1) + &term2) + &term3;

    if ra.is_zero() && rb.is_zero() {
        return (center.clone(), center);
    }

    let fa = &(&(&two * &c1_3) + &(&(&two * &c2_3) * &(&ma + &mb))) + &(&(&two * &c3) * &mab);
    let fb = &(&c1_3 + &(&(&two * &c2_3) * &ma)) + &(&c3 * &ma2);
    let faa = &c2_3 + &(&c3 * &mb);
    let fab = &(&two * &c2_3) + &(&(&two * &c3) * &ma);

    let ra2 = &ra * &ra;
    let bound = &(&(&(&(&fa.abs() * &ra) + &(&fb.abs() * &rb)) + &(&faa.abs() * &ra2))
        + &(&fab.abs() * &(&ra * &rb)))
        + &(&c3.abs() * &(&ra2 * &rb));
    (&center - &bound, &center + &bound)
}

fn exact_linear_blossom_is_zero(
    n_poly: &PolyZ,
    d_poly: &PolyZ,
    a: &mut RealRoot,
    b: &mut RealRoot,
) -> Result<bool> {
    match b {
        RealRoot::Rational(rb) => {
            let pz = n_poly.scale(rb.den()).add(&d_poly.scale(rb.num()));
            Ok(a.sign_of_poly(&pz)? == 0)
        }
        RealRoot::Algebraic {
            poly: pb,
            lo: b_lo,
            hi: b_hi,
            ..
        } => {
            if let RealRoot::Rational(ra) = a {
                let k0 = n_poly.eval_rat(ra);
                let k1 = d_poly.eval_rat(ra);
                let lin = rat_coeffs_to_poly_z(&[k0, k1]);
                return Ok(b.sign_of_poly(&lin)? == 0);
            }
            let s_d = a.sign_of_poly(d_poly)?;
            if s_d == 0 {
                return Ok(a.sign_of_poly(n_poly)? == 0);
            }
            let low_p = d_poly.scale(b_lo.num()).add(&n_poly.scale(b_lo.den()));
            let high_p = d_poly.scale(b_hi.num()).add(&n_poly.scale(b_hi.den()));
            let s_lo = a.sign_of_poly(&low_p)?;
            let s_hi = a.sign_of_poly(&high_p)?;
            let in_bracket = if s_d > 0 {
                s_lo <= 0 && s_hi >= 0
            } else {
                s_lo >= 0 && s_hi <= 0
            };
            if !in_bracket {
                return Ok(false);
            }
            let deg_b = pb.degree().unwrap_or(0);
            let neg_n = n_poly.neg();
            let mut neg_n_pows = try_vec_with_capacity(deg_b + 1)?;
            neg_n_pows.push(PolyZ::constant(BigInt::from(1u8)));
            for k in 1..=deg_b {
                operation::checkpoint()?;
                neg_n_pows.push(neg_n_pows[k - 1].mul(&neg_n));
            }
            let mut d_pows = try_vec_with_capacity(deg_b + 1)?;
            d_pows.push(PolyZ::constant(BigInt::from(1u8)));
            for k in 1..=deg_b {
                operation::checkpoint()?;
                d_pows.push(d_pows[k - 1].mul(d_poly));
            }
            let mut h_poly = PolyZ::zero();
            for (k, c) in pb.coeffs.iter().enumerate() {
                if *c == BigInt::ZERO {
                    continue;
                }
                operation::checkpoint()?;
                h_poly = h_poly.add(&neg_n_pows[k].mul(&d_pows[deg_b - k]).scale(c));
            }
            let h_prim = h_poly.primitive_pos_lead();
            Ok(a.sign_of_poly(&h_prim)? == 0)
        }
    }
}

fn round_blossom_quad(
    poly: &PolyZ,
    scale_exp: i32,
    a_root: &RealRoot,
    b_root: &RealRoot,
    context: &str,
) -> Result<f64> {
    if poly.is_zero() {
        return Ok(0.0);
    }
    let mut a = a_root.clone();
    let mut b = b_root.clone();
    let mut checked_zero = false;
    loop {
        operation::checkpoint()?;
        let (a_lo, a_hi) = a.bracket();
        let (b_lo, b_hi) = b.bracket();
        let (e_lo, e_hi) = enclose_blossom_quad(poly, &a_lo, &a_hi, &b_lo, &b_hi);
        let lo = scale_rat_pow2(&e_lo, scale_exp);
        let hi = scale_rat_pow2(&e_hi, scale_exp);

        if let Some(val) = try_certify_enclosure(&lo, &hi, context)? {
            return Ok(val);
        }
        if !checked_zero && lo.is_negative() && hi.is_positive() {
            checked_zero = true;
            let c0 = poly.coeff(0);
            let c1 = poly.coeff(1);
            let c2 = poly.coeff(2);
            let n_poly = PolyZ::from_coeffs(vec![BigInt::from(2u8) * &c0, c1.clone()]);
            let d_poly = PolyZ::from_coeffs(vec![c1, BigInt::from(2u8) * &c2]);
            if exact_linear_blossom_is_zero(&n_poly, &d_poly, &mut a, &mut b)? {
                return Ok(0.0);
            }
        }
        let wa = &a_hi - &a_lo;
        let wb = &b_hi - &b_lo;
        if !wa.is_zero() && (wb.is_zero() || wa >= wb) {
            a.bisect_once()?;
        } else {
            b.bisect_once()?;
        }
    }
}

fn round_blossom_cubic(
    poly: &PolyZ,
    scale_exp: i32,
    a_root: &RealRoot,
    b_root: &RealRoot,
    context: &str,
) -> Result<f64> {
    if poly.is_zero() {
        return Ok(0.0);
    }
    let mut a = a_root.clone();
    let mut b = b_root.clone();
    let mut checked_zero = false;
    loop {
        operation::checkpoint()?;
        let (a_lo, a_hi) = a.bracket();
        let (b_lo, b_hi) = b.bracket();
        let (e_lo, e_hi) = enclose_blossom_cubic(poly, &a_lo, &a_hi, &b_lo, &b_hi);
        let lo = scale_rat_pow2(&e_lo, scale_exp);
        let hi = scale_rat_pow2(&e_hi, scale_exp);

        if let Some(val) = try_certify_enclosure(&lo, &hi, context)? {
            return Ok(val);
        }
        if !checked_zero && lo.is_negative() && hi.is_positive() {
            checked_zero = true;
            let c0 = poly.coeff(0);
            let c1 = poly.coeff(1);
            let c2 = poly.coeff(2);
            let c3 = poly.coeff(3);
            let n_poly = PolyZ::from_coeffs(vec![
                BigInt::from(3u8) * &c0,
                BigInt::from(2u8) * &c1,
                c2.clone(),
            ]);
            let d_poly =
                PolyZ::from_coeffs(vec![c1, BigInt::from(2u8) * &c2, BigInt::from(3u8) * &c3]);
            if exact_linear_blossom_is_zero(&n_poly, &d_poly, &mut a, &mut b)? {
                return Ok(0.0);
            }
        }
        let wa = &a_hi - &a_lo;
        let wb = &b_hi - &b_lo;
        if !wa.is_zero() && (wb.is_zero() || wa >= wb) {
            a.bisect_once()?;
        } else {
            b.bisect_once()?;
        }
    }
}

// ---------------------------------------------------------------------------
// Extremum-split coalescing, unified vertex rounding, & BezPath assembly
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct OrientedContrib {
    seg: SegId,
    dir: TravelDir,
    t_start: RealRoot,
    t_end: RealRoot,
}

fn oriented_contribs_for_he(arr: &Arrangement, hid: HalfEdgeId) -> Result<Vec<OrientedContrib>> {
    let edge = &arr.edges[hid.edge().0 as usize];
    let he_fwd = hid.is_forward();
    let mut out = try_vec_with_capacity(edge.contributions.len())?;
    for c in &edge.contributions {
        if he_fwd == c.same_orientation {
            out.push(OrientedContrib {
                seg: c.seg,
                dir: TravelDir::Forward,
                t_start: c.t_lo.clone(),
                t_end: c.t_hi.clone(),
            });
        } else {
            out.push(OrientedContrib {
                seg: c.seg,
                dir: TravelDir::Backward,
                t_start: c.t_hi.clone(),
                t_end: c.t_lo.clone(),
            });
        }
    }
    Ok(out)
}

struct CoalescedRun {
    v_start: VertexId,
    v_end: VertexId,
    start_he: HalfEdgeId,
    end_he: HalfEdgeId,
    orig_half_edges: Vec<HalfEdgeId>,
    candidates: Vec<OrientedContrib>,
}

struct SelectedRun {
    v_start: VertexId,
    v_end: VertexId,
    start_he: HalfEdgeId,
    end_he: HalfEdgeId,
    orig_half_edges: Vec<HalfEdgeId>,
    chosen: OrientedContrib,
}

fn is_uncut(c: &OrientedContrib) -> bool {
    match c.dir {
        TravelDir::Forward => c.t_start.is_exact_zero() && c.t_end.is_exact_one(),
        TravelDir::Backward => c.t_start.is_exact_one() && c.t_end.is_exact_zero(),
    }
}

fn try_extend_candidates(
    active: &[OrientedContrib],
    next_contribs: &[OrientedContrib],
) -> Result<Vec<OrientedContrib>> {
    let mut extended = Vec::new();
    for a in active {
        for b in next_contribs {
            if a.seg == b.seg && a.dir == b.dir {
                let mut a_end = a.t_end.clone();
                let mut b_start = b.t_start.clone();
                if compare_roots(&mut a_end, &mut b_start)? == Ordering::Equal {
                    try_push(
                        &mut extended,
                        OrientedContrib {
                            seg: a.seg,
                            dir: a.dir,
                            t_start: a.t_start.clone(),
                            t_end: b.t_end.clone(),
                        },
                    )?;
                }
            }
        }
    }
    Ok(extended)
}

fn choose_best_candidate(
    arr: &Arrangement,
    candidates: &[OrientedContrib],
) -> Result<OrientedContrib> {
    candidates
        .iter()
        .min_by_key(|c| {
            let uncut_rank = u8::from(!is_uncut(c));
            let deg_rank = seg_degree_rank(arr.segments[c.seg.0 as usize].curve);
            (uncut_rank, deg_rank, c.seg.0)
        })
        .cloned()
        .ok_or_else(|| Error::Render("coalesced boundary run had no source candidates".into()))
}

fn canonicalize_curve_verbatim(seg: PathSeg) -> PathSeg {
    match seg {
        PathSeg::Line(l) => PathSeg::Line(Line::new(canonical_point(l.p0), canonical_point(l.p1))),
        PathSeg::Quad(q) => PathSeg::Quad(QuadBez::new(
            canonical_point(q.p0),
            canonical_point(q.p1),
            canonical_point(q.p2),
        )),
        PathSeg::Cubic(c) => PathSeg::Cubic(CubicBez::new(
            canonical_point(c.p0),
            canonical_point(c.p1),
            canonical_point(c.p2),
            canonical_point(c.p3),
        )),
    }
}

fn reverse_curve_verbatim(seg: PathSeg) -> PathSeg {
    match seg {
        PathSeg::Line(l) => PathSeg::Line(Line::new(canonical_point(l.p1), canonical_point(l.p0))),
        PathSeg::Quad(q) => PathSeg::Quad(QuadBez::new(
            canonical_point(q.p2),
            canonical_point(q.p1),
            canonical_point(q.p0),
        )),
        PathSeg::Cubic(c) => PathSeg::Cubic(CubicBez::new(
            canonical_point(c.p3),
            canonical_point(c.p2),
            canonical_point(c.p1),
            canonical_point(c.p0),
        )),
    }
}

fn coalesce_boundary_loops(
    arr: &Arrangement,
    boundary_loops: &[Vec<HalfEdgeId>],
    keep_contacts: bool,
) -> Result<Vec<Vec<SelectedRun>>> {
    let mut b_out_deg = try_vec_fill(0usize, arr.vertices.len())?;
    let mut b_in_deg = try_vec_fill(0usize, arr.vertices.len())?;
    for loop_hes in boundary_loops {
        operation::checkpoint()?;
        for &hid in loop_hes {
            operation::checkpoint()?;
            let he = &arr.half_edges[hid.0 as usize];
            b_out_deg[he.origin.0 as usize] += 1;
            b_in_deg[he.dest.0 as usize] += 1;
        }
    }
    let can_coalesce_at = |vid: VertexId| {
        let i = vid.0 as usize;
        b_out_deg[i] == 1
            && b_in_deg[i] == 1
            && (!keep_contacts || arr.vertices[i].outgoing_ccw.len() == 2)
    };

    let mut loop_runs = try_vec_with_capacity(boundary_loops.len())?;
    for loop_hes in boundary_loops {
        operation::checkpoint()?;
        let mut runs: Vec<CoalescedRun> = Vec::new();
        for &hid in loop_hes {
            operation::checkpoint()?;
            let he = &arr.half_edges[hid.0 as usize];
            let next_c = oriented_contribs_for_he(arr, hid)?;
            if let Some(last) = runs.last_mut() {
                if can_coalesce_at(last.v_end) {
                    let extended = try_extend_candidates(&last.candidates, &next_c)?;
                    if !extended.is_empty() {
                        last.v_end = he.dest;
                        last.end_he = hid;
                        try_push(&mut last.orig_half_edges, hid)?;
                        last.candidates = extended;
                        continue;
                    }
                }
            }
            let mut orig_half_edges = try_vec_with_capacity(1)?;
            orig_half_edges.push(hid);
            try_push(
                &mut runs,
                CoalescedRun {
                    v_start: he.origin,
                    v_end: he.dest,
                    start_he: hid,
                    end_he: hid,
                    orig_half_edges,
                    candidates: next_c,
                },
            )?;
        }

        if runs.len() >= 2 && can_coalesce_at(runs[0].v_start) {
            let last_idx = runs.len() - 1;
            let extended = try_extend_candidates(&runs[last_idx].candidates, &runs[0].candidates)?;
            if !extended.is_empty() {
                let first = runs.remove(0);
                let last = runs
                    .last_mut()
                    .ok_or_else(|| Error::Render("empty run list after wrap coalescing".into()))?;
                last.v_end = first.v_end;
                last.end_he = first.end_he;
                for hid in first.orig_half_edges {
                    try_push(&mut last.orig_half_edges, hid)?;
                }
                last.candidates = extended;
            }
        }

        let mut selected = try_vec_with_capacity(runs.len())?;
        for r in runs {
            let chosen = choose_best_candidate(arr, &r.candidates)?;
            selected.push(SelectedRun {
                v_start: r.v_start,
                v_end: r.v_end,
                start_he: r.start_he,
                end_he: r.end_he,
                orig_half_edges: r.orig_half_edges,
                chosen,
            });
        }
        loop_runs.push(selected);
    }
    Ok(loop_runs)
}

fn get_exact_cached<'a>(
    cache: &'a mut BTreeMap<SegId, ExactCurve>,
    arr: &Arrangement,
    seg: SegId,
) -> Result<&'a ExactCurve> {
    if let std::collections::btree_map::Entry::Vacant(entry) = cache.entry(seg) {
        let built = ExactCurve::from_path_seg(arr.segments[seg.0 as usize].curve)?;
        entry.insert(built);
    }
    cache
        .get(&seg)
        .ok_or_else(|| Error::Render("missing exact curve cache entry".into()))
}

fn round_active_vertices(
    arr: &Arrangement,
    loop_runs: &[Vec<SelectedRun>],
    exact_curves: &mut BTreeMap<SegId, ExactCurve>,
) -> Result<BTreeMap<VertexId, Point>> {
    let mut vertex_best_ref: BTreeMap<VertexId, (u8, SegId, RealRoot)> = BTreeMap::new();
    let mut consider = |vid: VertexId, seg: SegId, t: &RealRoot| {
        let rank: u8 = match t {
            RealRoot::Rational(_) if t.endpoint_flag().is_some() => 0,
            RealRoot::Rational(_) => 1,
            RealRoot::Algebraic { poly, .. } => {
                2u8.saturating_add(u8::try_from(poly.degree().unwrap_or(9)).unwrap_or(9))
            }
        };
        if vertex_best_ref
            .get(&vid)
            .is_none_or(|(cur_rank, _, _)| rank < *cur_rank)
        {
            vertex_best_ref.insert(vid, (rank, seg, t.clone()));
        }
    };

    for runs in loop_runs {
        operation::checkpoint()?;
        for r in runs {
            operation::checkpoint()?;
            consider(r.v_start, r.chosen.seg, &r.chosen.t_start);
            consider(r.v_end, r.chosen.seg, &r.chosen.t_end);
        }
    }

    let mut rounded_vertices = BTreeMap::new();
    let mut occupied_points: BTreeMap<(u64, u64), VertexId> = BTreeMap::new();
    for (vid, (rank, seg, t)) in vertex_best_ref {
        operation::checkpoint()?;
        let pt = if rank == 0 {
            let curve = arr.segments[seg.0 as usize].curve;
            let raw = if t.is_exact_zero() {
                seg_start(curve)
            } else {
                seg_end(curve)
            };
            canonical_point(raw)
        } else {
            let ec = get_exact_cached(exact_curves, arr, seg)?;
            let rx = round_axis_at_root(&ec.px, ec.scale_x, &t, "vertex x-coordinate")?;
            let ry = round_axis_at_root(&ec.py, ec.scale_y, &t, "vertex y-coordinate")?;
            Point::new(rx, ry)
        };

        let key = point_bits_key(pt);
        if let Some(&other_vid) = occupied_points.get(&key) {
            return Err(Error::Render(format!(
                "distinct exact vertices {} and {} collapsed to identical f64 point ({:.17e}, {:.17e})",
                other_vid.0, vid.0, pt.x, pt.y
            ).into()));
        }
        occupied_points.insert(key, vid);
        rounded_vertices.insert(vid, pt);
    }
    Ok(rounded_vertices)
}

fn build_reconstructed_seg(
    arr: &Arrangement,
    r: &SelectedRun,
    p_start: Point,
    p_end: Point,
    exact_curves: &mut BTreeMap<SegId, ExactCurve>,
) -> Result<PathSeg> {
    let orig_curve = arr.segments[r.chosen.seg.0 as usize].curve;
    if is_uncut(&r.chosen) {
        return Ok(match r.chosen.dir {
            TravelDir::Forward => canonicalize_curve_verbatim(orig_curve),
            TravelDir::Backward => reverse_curve_verbatim(orig_curve),
        });
    }

    let ec = get_exact_cached(exact_curves, arr, r.chosen.seg)?;
    match orig_curve {
        PathSeg::Line(_) => Ok(PathSeg::Line(Line::new(p_start, p_end))),
        PathSeg::Quad(_) => {
            let q1x = round_blossom_quad(
                &ec.px,
                ec.scale_x,
                &r.chosen.t_start,
                &r.chosen.t_end,
                "quadratic blossom x",
            )?;
            let q1y = round_blossom_quad(
                &ec.py,
                ec.scale_y,
                &r.chosen.t_start,
                &r.chosen.t_end,
                "quadratic blossom y",
            )?;
            Ok(PathSeg::Quad(QuadBez::new(
                p_start,
                Point::new(q1x, q1y),
                p_end,
            )))
        }
        PathSeg::Cubic(_) => {
            let q1x = round_blossom_cubic(
                &ec.px,
                ec.scale_x,
                &r.chosen.t_start,
                &r.chosen.t_end,
                "cubic blossom Q1 x",
            )?;
            let q1y = round_blossom_cubic(
                &ec.py,
                ec.scale_y,
                &r.chosen.t_start,
                &r.chosen.t_end,
                "cubic blossom Q1 y",
            )?;
            let q2x = round_blossom_cubic(
                &ec.px,
                ec.scale_x,
                &r.chosen.t_end,
                &r.chosen.t_start,
                "cubic blossom Q2 x",
            )?;
            let q2y = round_blossom_cubic(
                &ec.py,
                ec.scale_y,
                &r.chosen.t_end,
                &r.chosen.t_start,
                "cubic blossom Q2 y",
            )?;
            Ok(PathSeg::Cubic(CubicBez::new(
                p_start,
                Point::new(q1x, q1y),
                Point::new(q2x, q2y),
                p_end,
            )))
        }
    }
}

/// Reconstruct a verified, watertight `kurbo::BezPath` from exact directed boundary loops.
///
/// Always executes full post-rounding topology verification (orientation, `{0, 1}` winding,
/// face-nesting isomorphism, cyclic vertex order, and absence of collapsed/new contacts)
/// before returning `Ok`.
pub(super) fn reconstruct_verified_bez_path(
    arr: &Arrangement,
    boundary_loops: &[Vec<HalfEdgeId>],
    keep_contacts: bool,
) -> Result<BezPath> {
    operation::checkpoint()?;
    if boundary_loops.is_empty() {
        return Ok(BezPath::new());
    }

    let loop_runs = coalesce_boundary_loops(arr, boundary_loops, keep_contacts)?;
    let mut exact_curves: BTreeMap<SegId, ExactCurve> = BTreeMap::new();
    let rounded_vertices = round_active_vertices(arr, &loop_runs, &mut exact_curves)?;

    let total_segs = loop_runs
        .iter()
        .try_fold(0usize, |acc, r| acc.checked_add(r.len()))
        .ok_or_else(|| Error::Render("reconstructed segment count overflow".into()))?;
    let mut flat_segs = try_vec_with_capacity(total_segs)?;
    let mut loop_slices = try_vec_with_capacity(loop_runs.len())?;

    for runs in loop_runs {
        operation::checkpoint()?;
        let start_idx = flat_segs.len();
        for r in runs {
            operation::checkpoint()?;
            let p_start = rounded_vertices[&r.v_start];
            let p_end = rounded_vertices[&r.v_end];
            let curve = build_reconstructed_seg(arr, &r, p_start, p_end, &mut exact_curves)?;
            flat_segs.push(ReconstructedSegment {
                curve,
                v_start: r.v_start,
                v_end: r.v_end,
                start_half_edge: r.start_he,
                end_half_edge: r.end_he,
                orig_half_edges: r.orig_half_edges,
            });
        }
        loop_slices.push(start_idx..flat_segs.len());
    }

    // Mandatory always-on post-rounding topology & embedding verification.
    verify_rounded_topology(arr, &flat_segs)?;

    let mut el_count = 0usize;
    for range in &loop_slices {
        if !range.is_empty() {
            el_count = el_count
                .checked_add(range.len())
                .and_then(|n| n.checked_add(2))
                .ok_or_else(|| Error::Render("output BezPath element count overflow".into()))?;
        }
    }
    let mut elements = try_vec_with_capacity::<PathEl>(el_count)?;
    for range in loop_slices {
        operation::checkpoint()?;
        let segs = &flat_segs[range];
        if let Some(first) = segs.first() {
            elements.push(PathEl::MoveTo(seg_start(first.curve)));
            for seg in segs {
                elements.push(match seg.curve {
                    PathSeg::Line(l) => PathEl::LineTo(l.p1),
                    PathSeg::Quad(q) => PathEl::QuadTo(q.p1, q.p2),
                    PathSeg::Cubic(c) => PathEl::CurveTo(c.p1, c.p2, c.p3),
                });
            }
            elements.push(PathEl::ClosePath);
        }
    }

    Ok(BezPath::from_vec(elements))
}
