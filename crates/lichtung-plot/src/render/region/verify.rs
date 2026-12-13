use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use kurbo::PathSeg;

use crate::operation;
use crate::Error;
use crate::Result;

use super::arrange::{Arrangement, HalfEdgeId, VertexId};
use super::curve_ops::{
    all_hits_on_collinear, check_same_line_overlap_or_contacts, classify_exact_curve,
    decompose_collinear_curve, find_cubic_self_intersection, find_noncollinear_intersections,
    intersect_collinear_noncollinear, CoincidenceOutcome, CollinearDecomposition, CurveClass,
    LineRelation, SameLineCheck,
};
use super::exact::{
    bigrat_to_f64_enclosure, scale_rat_pow2, seg_degree_rank, seg_end, seg_start, try_push,
    try_vec_fill, try_vec_with_capacity, Axis, BigRat, ExactCurve,
};
use super::extract::{conservative_monotone_subarc_bbox, eval_axis_enclosure_f64};
use super::roots::{
    compare_roots, eval_axis_cmp_rat, isolate_all_roots_in_unit, isolate_unique_monotone_axis_root,
    rational_open_subinterval, sort_and_dedup_roots, LineCoord, RealRoot,
};
use super::rotation::{sort_vertex_half_edges, HalfEdgeInput, RotationOutcome, TravelDir};
use super::spatial::{bvh_broadphase_pairs, exact_endpoint_matches, BBox2D, Bvh2D, InnerCoreBox};

const LARGE_COMP_ARC_THRESHOLD: usize = 16;

/// Minimal provenance carried per reconstructed `f64` segment for mandatory post-rounding verification.
pub(super) struct ReconstructedSegment {
    pub(super) curve: PathSeg,
    pub(super) v_start: VertexId,
    pub(super) v_end: VertexId,
    pub(super) start_half_edge: HalfEdgeId,
    pub(super) end_half_edge: HalfEdgeId,
    pub(super) orig_half_edges: Vec<HalfEdgeId>,
}

// ---------------------------------------------------------------------------
// Post-rounding steps 1-3: self-intersections, pairwise BVH contacts, deg>=3 rotation
// ---------------------------------------------------------------------------

struct FlatSeg {
    curve: PathSeg,
    exact: ExactCurve,
    class: CurveClass,
    bbox: BBox2D,
    v_start: VertexId,
    v_end: VertexId,
    start_orig_he: HalfEdgeId,
    end_orig_he: HalfEdgeId,
    collinear_decomp: Option<CollinearDecomposition>,
}

fn ensure_decomp(seg: &mut FlatSeg) -> Result<&CollinearDecomposition> {
    if seg.collinear_decomp.is_none() {
        let CurveClass::Collinear {
            algebraic_degree,
            line,
        } = &seg.class
        else {
            return Err(Error::Render(
                "expected collinear segment during topology verification".into(),
            ));
        };
        seg.collinear_decomp = Some(decompose_collinear_curve(
            &seg.exact,
            *algebraic_degree,
            line,
        )?);
    }
    seg.collinear_decomp
        .as_ref()
        .ok_or_else(|| Error::Render("missing cached collinear decomposition".into()))
}

fn first_event_from_endpoint(ec: &ExactCurve, dir: TravelDir) -> Result<RealRoot> {
    let mut best = match dir {
        TravelDir::Forward => RealRoot::Rational(BigRat::one()),
        TravelDir::Backward => RealRoot::Rational(BigRat::zero()),
    };
    let mut origin = match dir {
        TravelDir::Forward => RealRoot::Rational(BigRat::zero()),
        TravelDir::Backward => RealRoot::Rational(BigRat::one()),
    };
    for dp in [ec.px.deriv(), ec.py.deriv()] {
        if dp.degree().is_some_and(|d| d > 0) {
            for (mut r, _) in isolate_all_roots_in_unit(&dp)? {
                let cmp_orig = compare_roots(&mut r, &mut origin)?;
                let ahead = match dir {
                    TravelDir::Forward => cmp_orig == Ordering::Greater,
                    TravelDir::Backward => cmp_orig == Ordering::Less,
                };
                if !ahead {
                    continue;
                }
                let cmp_best = compare_roots(&mut r, &mut best)?;
                let closer = match dir {
                    TravelDir::Forward => cmp_best == Ordering::Less,
                    TravelDir::Backward => cmp_best == Ordering::Greater,
                };
                if closer {
                    best = r;
                }
            }
        }
    }
    Ok(best)
}

fn cyclic_eq(got: &[usize], expected: &[usize]) -> bool {
    if got.len() != expected.len() {
        return false;
    }
    if got.is_empty() {
        return true;
    }
    let Some(start) = got.iter().position(|&id| id == expected[0]) else {
        return false;
    };
    (0..got.len()).all(|k| got[(start + k) % got.len()] == expected[k])
}

fn check_allowed_hit(
    flat: &[FlatSeg],
    seg_a: usize,
    seg_b: usize,
    t: &RealRoot,
    s: &RealRoot,
) -> Result<()> {
    let Some(p_end) = t.endpoint_flag() else {
        return Err(Error::Render(
            format!("f64 rounding created interior contact between segments {seg_a} and {seg_b}")
                .into(),
        ));
    };
    let Some(q_end) = s.endpoint_flag() else {
        return Err(Error::Render(
            format!("f64 rounding created interior contact between segments {seg_a} and {seg_b}")
                .into(),
        ));
    };
    let vi = if p_end {
        flat[seg_a].v_end
    } else {
        flat[seg_a].v_start
    };
    let vj = if q_end {
        flat[seg_b].v_end
    } else {
        flat[seg_b].v_start
    };
    if vi != vj {
        return Err(Error::Render(format!(
            "f64 rounding caused distinct endpoints {} and {} to collide on segments {seg_a}/{seg_b}",
            vi.0, vj.0
        ).into()));
    }
    Ok(())
}

fn audit_single_segments(flat: &[FlatSeg]) -> Result<()> {
    for (idx, seg) in flat.iter().enumerate() {
        operation::checkpoint()?;
        match seg.class {
            CurveClass::NonCollinear {
                algebraic_degree: 3,
            } => {
                if let Some((t1, t2)) = find_cubic_self_intersection(&seg.exact)? {
                    let valid_teardrop = t1.endpoint_flag() == Some(false)
                        && t2.endpoint_flag() == Some(true)
                        && seg.v_start == seg.v_end;
                    if !valid_teardrop {
                        return Err(Error::Render(format!(
                            "f64 rounding introduced a single-edge cubic self-intersection on segment {idx}"
                        ).into()));
                    }
                }
            }
            CurveClass::Collinear { .. } => {
                let du = if seg.exact.px.degree().is_some_and(|d| d > 0) {
                    seg.exact.px.deriv()
                } else {
                    seg.exact.py.deriv()
                };
                if du.degree().is_some_and(|d| d > 0) {
                    for (r, mult) in isolate_all_roots_in_unit(&du)? {
                        if r.endpoint_flag().is_none() && (mult % 2) == 1 {
                            return Err(Error::Render(format!(
                                "f64 rounding folded segment {idx} into a collinear backtracking spike"
                            ).into()));
                        }
                    }
                }
            }
            CurveClass::Constant => {
                return Err(Error::Render(
                    format!("reconstructed boundary segment {idx} collapsed to a constant point")
                        .into(),
                ));
            }
            CurveClass::NonCollinear { .. } => {}
        }
    }
    Ok(())
}

fn audit_resolve_pair(flat: &mut [FlatSeg], i: usize, j: usize) -> Result<()> {
    let i_nc = matches!(flat[i].class, CurveClass::NonCollinear { .. });
    let j_nc = matches!(flat[j].class, CurveClass::NonCollinear { .. });

    if i_nc && j_nc {
        let res = find_noncollinear_intersections(flat[i].curve, flat[j].curve)?;
        match res.coincidence {
            CoincidenceOutcome::Overlap(_) => {
                return Err(Error::Render(format!(
                    "distinct boundary segments {i} and {j} collapsed onto coincident geometry in f64"
                ).into()));
            }
            CoincidenceOutcome::EndpointTouch { t_p, s_q, .. } => {
                check_allowed_hit(
                    flat,
                    i,
                    j,
                    &RealRoot::Rational(t_p),
                    &RealRoot::Rational(s_q),
                )?;
            }
            CoincidenceOutcome::Distinct | CoincidenceOutcome::SameUnderlyingDisjoint { .. } => {}
        }
        for (t, s) in &res.isolated_pairs {
            check_allowed_hit(flat, i, j, t, s)?;
        }
    } else if !i_nc && j_nc {
        let decomp = ensure_decomp(&mut flat[i])?.clone();
        let hits = intersect_collinear_noncollinear(&flat[i].exact, &decomp, &flat[j].exact)?;
        for (t, s, _) in &hits {
            check_allowed_hit(flat, i, j, t, s)?;
        }
    } else if i_nc && !j_nc {
        let decomp = ensure_decomp(&mut flat[j])?.clone();
        let hits = intersect_collinear_noncollinear(&flat[j].exact, &decomp, &flat[i].exact)?;
        for (s, t, _) in &hits {
            check_allowed_hit(flat, i, j, t, s)?;
        }
    } else {
        let (lp, lq) = match (&flat[i].class, &flat[j].class) {
            (CurveClass::Collinear { line: lp, .. }, CurveClass::Collinear { line: lq, .. }) => {
                (lp.clone(), lq.clone())
            }
            _ => {
                return Err(Error::Render(
                    format!("reconstructed boundary segment {i} or {j} is degenerate").into(),
                ));
            }
        };
        match lp.relation(&lq)? {
            LineRelation::ParallelDistinct => {}
            LineRelation::SameLine => {
                let p_decomp = ensure_decomp(&mut flat[i])?.clone();
                let q_decomp = ensure_decomp(&mut flat[j])?.clone();
                match check_same_line_overlap_or_contacts(&p_decomp, &q_decomp)? {
                    SameLineCheck::HasOverlap => {
                        return Err(Error::Render(format!(
                            "distinct collinear boundary segments {i} and {j} collapsed to overlap in f64"
                        ).into()));
                    }
                    SameLineCheck::SinglePointContacts(contacts) => {
                        for (t, s) in &contacts {
                            check_allowed_hit(flat, i, j, t, s)?;
                        }
                    }
                }
            }
            LineRelation::IntersectPoint(ix, iy) => {
                let p_decomp = ensure_decomp(&mut flat[i])?.clone();
                let q_decomp = ensure_decomp(&mut flat[j])?.clone();
                let u_p = match lp.axis {
                    Axis::X => LineCoord::from_rat(ix.clone(), 0),
                    Axis::Y => LineCoord::from_rat(iy.clone(), 0),
                };
                let u_q = match lq.axis {
                    Axis::X => LineCoord::from_rat(ix, 0),
                    Axis::Y => LineCoord::from_rat(iy, 0),
                };
                let p_hits = all_hits_on_collinear(&u_p, &flat[i].exact, &p_decomp)?;
                if !p_hits.is_empty() {
                    let q_hits = all_hits_on_collinear(&u_q, &flat[j].exact, &q_decomp)?;
                    for t in &p_hits {
                        for s in &q_hits {
                            check_allowed_hit(flat, i, j, t, s)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn audit_pairwise_contacts(flat: &mut [FlatSeg]) -> Result<()> {
    let mut raw_curves = try_vec_with_capacity(flat.len())?;
    let mut boxes = try_vec_with_capacity(flat.len())?;
    for seg in flat.iter() {
        raw_curves.push(seg.curve);
        boxes.push(seg.bbox);
    }
    let bp = bvh_broadphase_pairs(&raw_curves, &boxes)?;

    for (i, j) in bp.endpoint_pairs {
        operation::checkpoint()?;
        let (matches, count) = exact_endpoint_matches(flat[i].curve, flat[j].curve);
        for &(p_is_1, q_is_1) in &matches[..count] {
            let vi = if p_is_1 {
                flat[i].v_end
            } else {
                flat[i].v_start
            };
            let vj = if q_is_1 {
                flat[j].v_end
            } else {
                flat[j].v_start
            };
            if vi != vj {
                let pt = if p_is_1 {
                    seg_end(flat[i].curve)
                } else {
                    seg_start(flat[i].curve)
                };
                return Err(Error::Render(format!(
                    "distinct vertices {} and {} collapsed to identical f64 point ({:.17e}, {:.17e})",
                    vi.0, vj.0, pt.x, pt.y
                ).into()));
            }
        }
    }

    for (i, j) in bp.resolve_pairs {
        operation::checkpoint()?;
        audit_resolve_pair(flat, i, j)?;
    }
    Ok(())
}

fn audit_vertex_rotations(arr: &Arrangement, flat: &[FlatSeg]) -> Result<()> {
    let mut by_vertex: BTreeMap<VertexId, Vec<(usize, TravelDir, HalfEdgeId)>> = BTreeMap::new();
    for (idx, seg) in flat.iter().enumerate() {
        operation::checkpoint()?;
        try_push(
            by_vertex.entry(seg.v_start).or_default(),
            (idx, TravelDir::Forward, seg.start_orig_he),
        )?;
        try_push(
            by_vertex.entry(seg.v_end).or_default(),
            (idx, TravelDir::Backward, seg.end_orig_he.twin()),
        )?;
    }

    for (vid, incidents) in by_vertex {
        operation::checkpoint()?;
        if incidents.len() < 3 {
            continue;
        }
        let orig_v = &arr.vertices[vid.0 as usize];
        let mut expected_with_pos = try_vec_with_capacity(incidents.len())?;
        for (local_id, &(_, _, orig_he)) in incidents.iter().enumerate() {
            let pos = orig_v
                .outgoing_ccw
                .iter()
                .position(|&h| h == orig_he)
                .ok_or_else(|| {
                    Error::Render("boundary half-edge missing from arrangement vertex".into())
                })?;
            expected_with_pos.push((pos, local_id));
        }
        expected_with_pos.sort_unstable_by_key(|&(pos, id)| (pos, id));
        let mut expected_ccw = try_vec_with_capacity(expected_with_pos.len())?;
        for (_, id) in expected_with_pos {
            expected_ccw.push(id);
        }

        let mut rot_inputs = try_vec_with_capacity(incidents.len())?;
        for (local_id, &(f_idx, dir, _)) in incidents.iter().enumerate() {
            let t_vertex = match dir {
                TravelDir::Forward => RealRoot::Rational(BigRat::zero()),
                TravelDir::Backward => RealRoot::Rational(BigRat::one()),
            };
            let t_next = first_event_from_endpoint(&flat[f_idx].exact, dir)?;
            rot_inputs.push(HalfEdgeInput {
                id: local_id,
                curve: flat[f_idx].curve,
                t_vertex,
                dir,
                t_next,
            });
        }
        match sort_vertex_half_edges(&rot_inputs)? {
            RotationOutcome::Ordered(got_ccw) => {
                if !cyclic_eq(&got_ccw, &expected_ccw) {
                    return Err(Error::Render(
                        format!(
                            "f64 rounding inverted CCW cyclic order around boundary vertex {}",
                            vid.0
                        )
                        .into(),
                    ));
                }
            }
            RotationOutcome::DuplicateExit { edge_a, edge_b } => {
                return Err(Error::Render(
                    format!(
                        "f64 rounding collapsed boundary segments {} and {} at vertex {}",
                        incidents[edge_a].0, incidents[edge_b].0, vid.0
                    )
                    .into(),
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Post-rounding step 4: Exact orientation, {0, 1} winding, and face-nesting audit
// ---------------------------------------------------------------------------

struct CombinatorialGraph {
    num_comps: usize,
    num_faces: usize,
    comp_of_seg: Vec<usize>,
    left_face_of_he: Vec<usize>,
    face_adj: Vec<Vec<(usize, i64)>>,
}

fn find_combinatorial_components(
    flat_segs: &[ReconstructedSegment],
    ccw_lists: &BTreeMap<VertexId, Vec<usize>>,
) -> Result<(Vec<usize>, usize)> {
    let mut comp_of_seg = try_vec_fill(usize::MAX, flat_segs.len())?;
    let mut num_comps = 0usize;
    let mut queue = try_vec_with_capacity::<usize>(flat_segs.len())?;
    for start_seg in 0..flat_segs.len() {
        if comp_of_seg[start_seg] != usize::MAX {
            continue;
        }
        operation::checkpoint()?;
        let cid = num_comps;
        num_comps += 1;
        comp_of_seg[start_seg] = cid;
        queue.clear();
        queue.push(start_seg);
        let mut head = 0usize;
        while head < queue.len() {
            let s = queue[head];
            head += 1;
            operation::checkpoint()?;
            for vid in [flat_segs[s].v_start, flat_segs[s].v_end] {
                for &he in &ccw_lists[&vid] {
                    let nb_seg = he / 2;
                    if comp_of_seg[nb_seg] == usize::MAX {
                        comp_of_seg[nb_seg] = cid;
                        queue.push(nb_seg);
                    }
                }
            }
        }
    }
    Ok((comp_of_seg, num_comps))
}

fn build_combinatorial_graph(
    arr: &Arrangement,
    flat_segs: &[ReconstructedSegment],
) -> Result<CombinatorialGraph> {
    let seg_count = flat_segs.len();
    let num_he = seg_count
        .checked_mul(2)
        .ok_or_else(|| Error::Render("combinatorial half-edge count overflow".into()))?;

    let mut outgoing: BTreeMap<VertexId, Vec<(usize, HalfEdgeId)>> = BTreeMap::new();
    for (k, seg) in flat_segs.iter().enumerate() {
        operation::checkpoint()?;
        try_push(
            outgoing.entry(seg.v_start).or_default(),
            (2 * k, seg.start_half_edge),
        )?;
        try_push(
            outgoing.entry(seg.v_end).or_default(),
            (2 * k + 1, seg.end_half_edge.twin()),
        )?;
    }

    let mut ccw_pos_at_origin = try_vec_fill(0usize, num_he)?;
    let mut ccw_lists: BTreeMap<VertexId, Vec<usize>> = BTreeMap::new();
    for (vid, inc) in outgoing {
        operation::checkpoint()?;
        let orig_v = &arr.vertices[vid.0 as usize];
        let mut with_pos = try_vec_with_capacity(inc.len())?;
        for (he, orig_he) in inc {
            let pos = orig_v
                .outgoing_ccw
                .iter()
                .position(|&h| h == orig_he)
                .ok_or_else(|| {
                    Error::Render("boundary half-edge missing from arrangement vertex".into())
                })?;
            with_pos.push((pos, he));
        }
        with_pos.sort_unstable_by_key(|&(pos, he)| (pos, he));
        let mut ordered = try_vec_with_capacity(with_pos.len())?;
        for (_, he) in with_pos {
            ordered.push(he);
        }
        for (idx, &he) in ordered.iter().enumerate() {
            ccw_pos_at_origin[he] = idx;
        }
        ccw_lists.insert(vid, ordered);
    }

    let mut face_next = try_vec_fill(0usize, num_he)?;
    for (k, seg) in flat_segs.iter().enumerate() {
        if k.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let list_end = &ccw_lists[&seg.v_end];
        let d_end = list_end.len();
        face_next[2 * k] = list_end[(ccw_pos_at_origin[2 * k + 1] + d_end - 1) % d_end];

        let list_start = &ccw_lists[&seg.v_start];
        let d_start = list_start.len();
        face_next[2 * k + 1] = list_start[(ccw_pos_at_origin[2 * k] + d_start - 1) % d_start];
    }

    let mut left_face_of_he = try_vec_fill(usize::MAX, num_he)?;
    let mut num_faces = 0usize;
    for start_he in 0..num_he {
        if left_face_of_he[start_he] != usize::MAX {
            continue;
        }
        operation::checkpoint()?;
        let fid = num_faces;
        num_faces += 1;
        let mut cur = start_he;
        while left_face_of_he[cur] == usize::MAX {
            left_face_of_he[cur] = fid;
            cur = face_next[cur];
        }
    }

    let (comp_of_seg, num_comps) = find_combinatorial_components(flat_segs, &ccw_lists)?;
    let mut face_adj = try_vec_fill(Vec::new(), num_faces)?;
    for k in 0..seg_count {
        if k.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let fl = left_face_of_he[2 * k];
        let fr = left_face_of_he[2 * k + 1];
        try_push(&mut face_adj[fr], (fl, 1i64))?;
        try_push(&mut face_adj[fl], (fr, -1i64))?;
    }

    Ok(CombinatorialGraph {
        num_comps,
        num_faces,
        comp_of_seg,
        left_face_of_he,
        face_adj,
    })
}

#[derive(Clone, Copy)]
struct ArcFaces {
    comp_id: usize,
    left_face: usize,
    right_face: usize,
}

struct MonotoneArc {
    exact: ExactCurve,
    t_lo: RealRoot,
    t_hi: RealRoot,
    comp_id: usize,
    left_face: usize,
    right_face: usize,
    x_lo_f64: (f64, f64),
    x_hi_f64: (f64, f64),
    y_lo_f64: (f64, f64),
    y_hi_f64: (f64, f64),
    subarc_bbox: BBox2D,
    y_dir: i8,
}

fn eval_x_enclosure_rat(ec: &ExactCurve, t: &RealRoot) -> (BigRat, BigRat) {
    let (r_lo, r_hi) = t.bracket();
    let (e_lo, e_hi) = ec.px.eval_centered_enclosure_deg3(&r_lo, &r_hi);
    (
        scale_rat_pow2(&e_lo, ec.scale_x),
        scale_rat_pow2(&e_hi, ec.scale_x),
    )
}

fn compare_curve_y_to_rat(
    ec: &ExactCurve,
    t: &RealRoot,
    y_t_f64: (f64, f64),
    y0: &BigRat,
    y0_f64: (f64, f64),
) -> Result<Ordering> {
    if y_t_f64.1 < y0_f64.0 {
        return Ok(Ordering::Less);
    }
    if y_t_f64.0 > y0_f64.1 {
        return Ok(Ordering::Greater);
    }
    eval_axis_cmp_rat(ec, Axis::Y, t, y0)
}

fn make_monotone_arc(
    exact: ExactCurve,
    seg: PathSeg,
    t_lo: RealRoot,
    t_hi: RealRoot,
    forward: bool,
    faces: ArcFaces,
) -> Result<MonotoneArc> {
    let x_lo_f64 = eval_axis_enclosure_f64(&exact, seg, Axis::X, &t_lo);
    let x_hi_f64 = eval_axis_enclosure_f64(&exact, seg, Axis::X, &t_hi);
    let y_lo_f64 = eval_axis_enclosure_f64(&exact, seg, Axis::Y, &t_lo);
    let y_hi_f64 = eval_axis_enclosure_f64(&exact, seg, Axis::Y, &t_hi);
    let subarc_bbox = conservative_monotone_subarc_bbox(&exact, seg, &t_lo, &t_hi);
    let y_dir = if exact.py.degree().is_none_or(|d| d == 0) {
        0i8
    } else {
        let (ra, rb) = rational_open_subinterval(&t_lo, &t_hi)?;
        let mid = &(&ra + &rb) / &BigRat::from_i64(2);
        let dy_sign = exact.py.deriv().sign_at_rat(&mid);
        if dy_sign == 0 {
            return Err(Error::Render(
                "non-constant monotone arc has zero y-derivative at interior rational point".into(),
            ));
        }
        if forward {
            dy_sign
        } else {
            -dy_sign
        }
    };
    Ok(MonotoneArc {
        exact,
        t_lo,
        t_hi,
        comp_id: faces.comp_id,
        left_face: faces.left_face,
        right_face: faces.right_face,
        x_lo_f64,
        x_hi_f64,
        y_lo_f64,
        y_hi_f64,
        subarc_bbox,
        y_dir,
    })
}

fn build_exact_monotone_arcs(
    arr: &Arrangement,
    flat_segs: &[ReconstructedSegment],
    comb: &CombinatorialGraph,
) -> Result<Vec<MonotoneArc>> {
    let mut exact_cache: BTreeMap<usize, ExactCurve> = BTreeMap::new();
    let mut arcs = Vec::new();
    for (k, seg) in flat_segs.iter().enumerate() {
        let faces = ArcFaces {
            comp_id: comb.comp_of_seg[k],
            left_face: comb.left_face_of_he[2 * k],
            right_face: comb.left_face_of_he[2 * k + 1],
        };
        for &hid in &seg.orig_half_edges {
            operation::checkpoint()?;
            let edge = &arr.edges[hid.edge().0 as usize];
            let contrib = edge
                .contributions
                .iter()
                .min_by_key(|c| {
                    let rat_rank = u8::from(
                        !(matches!(c.t_lo, RealRoot::Rational(_))
                            && matches!(c.t_hi, RealRoot::Rational(_))),
                    );
                    let deg_rank = seg_degree_rank(arr.segments[c.seg.0 as usize].curve);
                    (rat_rank, deg_rank, c.seg.0)
                })
                .ok_or_else(|| Error::Render("arrangement edge has no contributions".into()))?;
            let seg_idx = contrib.seg.0 as usize;
            let orig_curve = arr.segments[seg_idx].curve;
            let ec = if let Some(cached) = exact_cache.get(&seg_idx) {
                cached.clone()
            } else {
                let built = ExactCurve::from_path_seg(orig_curve)?;
                exact_cache.insert(seg_idx, built.clone());
                built
            };
            let forward = hid.is_forward() == contrib.same_orientation;
            try_push(
                &mut arcs,
                make_monotone_arc(
                    ec,
                    orig_curve,
                    contrib.t_lo.clone(),
                    contrib.t_hi.clone(),
                    forward,
                    faces,
                )?,
            )?;
        }
    }
    Ok(arcs)
}

fn build_rounded_monotone_arcs(
    flat: &[FlatSeg],
    comb: &CombinatorialGraph,
) -> Result<Vec<MonotoneArc>> {
    let mut arcs = Vec::new();
    for (k, seg) in flat.iter().enumerate() {
        operation::checkpoint()?;
        let faces = ArcFaces {
            comp_id: comb.comp_of_seg[k],
            left_face: comb.left_face_of_he[2 * k],
            right_face: comb.left_face_of_he[2 * k + 1],
        };
        let ec = &seg.exact;
        let mut splits = vec![
            RealRoot::Rational(BigRat::zero()),
            RealRoot::Rational(BigRat::one()),
        ];
        for dp in [ec.px.deriv(), ec.py.deriv()] {
            if dp.degree().is_some_and(|d| d > 0) {
                for (r, _) in isolate_all_roots_in_unit(&dp)? {
                    if r.endpoint_flag().is_none() {
                        splits.push(r);
                    }
                }
            }
        }
        sort_and_dedup_roots(&mut splits)?;
        for win in splits.windows(2) {
            try_push(
                &mut arcs,
                make_monotone_arc(
                    ec.clone(),
                    seg.curve,
                    win[0].clone(),
                    win[1].clone(),
                    true,
                    faces,
                )?,
            )?;
        }
    }
    Ok(arcs)
}

struct ScanHit {
    arc_idx: usize,
    comp_id: usize,
    left_face: usize,
    right_face: usize,
    goes_up: bool,
    t_hit: RealRoot,
    x_lo: BigRat,
    x_hi: BigRat,
}

fn compare_scan_hits(a: &mut ScanHit, b: &mut ScanHit, arcs: &[MonotoneArc]) -> Result<Ordering> {
    loop {
        operation::checkpoint()?;
        if a.x_hi < b.x_lo {
            return Ok(Ordering::Less);
        }
        if b.x_hi < a.x_lo {
            return Ok(Ordering::Greater);
        }
        let wa = &a.x_hi - &a.x_lo;
        let wb = &b.x_hi - &b.x_lo;
        let a_can = matches!(a.t_hit, RealRoot::Algebraic { .. }) && !wa.is_zero();
        let b_can = matches!(b.t_hit, RealRoot::Algebraic { .. }) && !wb.is_zero();
        if !a_can && !b_can {
            return Err(Error::Render(
                "two distinct arcs crossed vertex-free scanline at identical x".into(),
            ));
        }
        if a_can && (!b_can || wa >= wb) {
            a.t_hit.bisect_once()?;
            let (xl, xh) = eval_x_enclosure_rat(&arcs[a.arc_idx].exact, &a.t_hit);
            a.x_lo = xl;
            a.x_hi = xh;
        } else {
            b.t_hit.bisect_once()?;
            let (xl, xh) = eval_x_enclosure_rat(&arcs[b.arc_idx].exact, &b.t_hit);
            b.x_lo = xl;
            b.x_hi = xh;
        }
    }
}

fn sort_scan_hits_by_x(hits: &mut Vec<ScanHit>, arcs: &[MonotoneArc]) -> Result<()> {
    let len = hits.len();
    if len <= 1 {
        return Ok(());
    }
    let mut buf = try_vec_with_capacity::<Option<ScanHit>>(len)?;
    for h in hits.drain(..) {
        buf.push(Some(h));
    }
    let mut next_buf = try_vec_with_capacity::<Option<ScanHit>>(len)?;
    for _ in 0..len {
        next_buf.push(None);
    }

    let mut width = 1usize;
    while width < len {
        let mut left = 0usize;
        while left < len {
            operation::checkpoint()?;
            let mid = left.saturating_add(width).min(len);
            let right = mid.saturating_add(width).min(len);
            let mut idx_l = left;
            let mut idx_r = mid;
            let mut out = left;
            while idx_l < mid && idx_r < right {
                let ord = {
                    let (lo_slice, hi_slice) = buf.split_at_mut(mid);
                    let lhs = lo_slice[idx_l]
                        .as_mut()
                        .ok_or_else(|| Error::Render("missing scan hit".into()))?;
                    let rhs = hi_slice[idx_r - mid]
                        .as_mut()
                        .ok_or_else(|| Error::Render("missing scan hit".into()))?;
                    compare_scan_hits(lhs, rhs, arcs)?
                };
                if ord == Ordering::Less {
                    next_buf[out] = buf[idx_l].take();
                    idx_l += 1;
                } else {
                    next_buf[out] = buf[idx_r].take();
                    idx_r += 1;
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

    for hit in buf.into_iter().flatten() {
        try_push(hits, hit)?;
    }
    Ok(())
}

struct ActiveArcQuery<'a> {
    arcs: &'a [MonotoneArc],
    comp_arcs: &'a [Vec<usize>],
    lazy_arc_bvhs: &'a mut [Option<Bvh2D>],
    bvh_stack: &'a mut Vec<usize>,
    local_hits: &'a mut Vec<usize>,
}

impl ActiveArcQuery<'_> {
    fn collect_y_band(
        &mut self,
        active_comps: &[usize],
        y_lo: f64,
        y_hi: f64,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        out.clear();
        for &cid in active_comps {
            operation::checkpoint()?;
            let c_arcs = &self.comp_arcs[cid];
            if c_arcs.len() <= LARGE_COMP_ARC_THRESHOLD {
                for &ai in c_arcs {
                    if self.arcs[ai].subarc_bbox.intersects_y_band(y_lo, y_hi) {
                        try_push(out, ai)?;
                    }
                }
            } else {
                if self.lazy_arc_bvhs[cid].is_none() {
                    let mut boxes = try_vec_with_capacity(c_arcs.len())?;
                    for &ai in c_arcs {
                        boxes.push(self.arcs[ai].subarc_bbox);
                    }
                    self.lazy_arc_bvhs[cid] = Some(Bvh2D::build(&boxes)?);
                }
                self.local_hits.clear();
                let abvh = self.lazy_arc_bvhs[cid]
                    .as_ref()
                    .ok_or_else(|| Error::Render("missing arc BVH".into()))?;
                abvh.query_y_band_into(y_lo, y_hi, self.bvh_stack, self.local_hits)?;
                for &li in self.local_hits.iter() {
                    try_push(out, c_arcs[li])?;
                }
            }
        }
        Ok(())
    }
}

struct ScanlineChoice {
    y0: BigRat,
    y0_f64: (f64, f64),
    band_arcs: Vec<usize>,
}

fn pick_vertex_free_scanline_y(
    witness_idx: usize,
    active_comps: &[usize],
    arc_query: &mut ActiveArcQuery<'_>,
) -> Result<ScanlineChoice> {
    let witness = &arc_query.arcs[witness_idx];
    let (mut ra, mut rb) = rational_open_subinterval(&witness.t_lo, &witness.t_hi)?;
    let two = BigRat::from_i64(2);
    let mut band_arcs = Vec::new();
    let mut span_arcs = Vec::new();

    loop {
        operation::checkpoint()?;
        let witness = &arc_query.arcs[witness_idx];
        let t_mid = &(&ra + &rb) / &two;
        let y0 = scale_rat_pow2(&witness.exact.py.eval_rat(&t_mid), witness.exact.scale_y);
        let y0_f64 = bigrat_to_f64_enclosure(&y0);

        arc_query.collect_y_band(active_comps, y0_f64.0, y0_f64.1, &mut band_arcs)?;

        let mut hits_vertex = false;
        for &ai in &band_arcs {
            operation::checkpoint()?;
            let a = &arc_query.arcs[ai];
            if compare_curve_y_to_rat(&a.exact, &a.t_lo, a.y_lo_f64, &y0, y0_f64)?
                == Ordering::Equal
                || compare_curve_y_to_rat(&a.exact, &a.t_hi, a.y_hi_f64, &y0, y0_f64)?
                    == Ordering::Equal
            {
                hits_vertex = true;
                break;
            }
        }
        if !hits_vertex {
            return Ok(ScanlineChoice {
                y0,
                y0_f64,
                band_arcs,
            });
        }

        let witness = &arc_query.arcs[witness_idx];
        let lower_y_enc = bigrat_to_f64_enclosure(&scale_rat_pow2(
            &witness.exact.py.eval_rat(&ra),
            witness.exact.scale_y,
        ));
        let upper_y_enc = bigrat_to_f64_enclosure(&scale_rat_pow2(
            &witness.exact.py.eval_rat(&rb),
            witness.exact.scale_y,
        ));
        let lo_left = lower_y_enc.0.min(y0_f64.0);
        let hi_left = lower_y_enc.1.max(y0_f64.1);
        let lo_right = upper_y_enc.0.min(y0_f64.0);
        let hi_right = upper_y_enc.1.max(y0_f64.1);
        let span_lo = lo_left.min(lo_right);
        let span_hi = hi_left.max(hi_right);

        arc_query.collect_y_band(active_comps, span_lo, span_hi, &mut span_arcs)?;
        let mut count_left = 0usize;
        let mut count_right = 0usize;
        for &ai in &span_arcs {
            let a = &arc_query.arcs[ai];
            for (ep_lo, ep_hi) in [a.y_lo_f64, a.y_hi_f64] {
                if ep_hi >= lo_left && ep_lo <= hi_left {
                    count_left += 1;
                }
                if ep_hi >= lo_right && ep_lo <= hi_right {
                    count_right += 1;
                }
            }
        }
        if count_left <= count_right {
            rb = t_mid;
        } else {
            ra = t_mid;
        }
    }
}

struct EmbeddingReport {
    ext_face: Vec<usize>,
    parent_face: Vec<Option<usize>>,
    face_winding: Vec<i64>,
}

fn propagate_face_windings(
    comb: &CombinatorialGraph,
    ext_face: &[usize],
    ext_winding: &[i64],
) -> Result<Vec<i64>> {
    let mut face_winding = try_vec_fill(None, comb.num_faces)?;
    let mut queue = try_vec_with_capacity::<usize>(comb.num_faces)?;
    for c in 0..comb.num_comps {
        operation::checkpoint()?;
        let start_f = ext_face[c];
        if let Some(prev) = face_winding[start_f] {
            if prev != ext_winding[c] {
                return Err(Error::Render(
                    format!("conflicting exterior winding anchor on boundary component {c}").into(),
                ));
            }
            continue;
        }
        face_winding[start_f] = Some(ext_winding[c]);
        queue.clear();
        queue.push(start_f);
        let mut head = 0usize;
        while head < queue.len() {
            let f = queue[head];
            head += 1;
            operation::checkpoint()?;
            let wf = face_winding[f]
                .ok_or_else(|| Error::Render("missing queued face winding".into()))?;
            for &(nf, delta) in &comb.face_adj[f] {
                let expected = wf
                    .checked_add(delta)
                    .ok_or_else(|| Error::Render("face winding propagation overflow".into()))?;
                match face_winding[nf] {
                    None => {
                        face_winding[nf] = Some(expected);
                        queue.push(nf);
                    }
                    Some(prev) if prev == expected => {}
                    Some(_) => {
                        return Err(Error::Render(
                            format!(
                                "inconsistent winding propagation across boundary component {c}"
                            )
                            .into(),
                        ));
                    }
                }
            }
        }
    }

    let mut resolved = try_vec_with_capacity(comb.num_faces)?;
    for w in face_winding {
        let val = w.ok_or_else(|| {
            Error::Render("unvisited combinatorial face during embedding audit".into())
        })?;
        resolved.push(val);
    }
    Ok(resolved)
}

struct ComponentScanResult {
    ext_face: usize,
    ext_winding: i64,
    first_hits_right: Vec<(usize, usize)>,
}

fn scan_component_exterior(
    comp_id: usize,
    arcs: &[MonotoneArc],
    active_comps: &[usize],
    arc_query: &mut ActiveArcQuery<'_>,
) -> Result<ComponentScanResult> {
    let witness_idx = arc_query.comp_arcs[comp_id]
        .iter()
        .copied()
        .filter(|&ai| arcs[ai].y_dir != 0)
        .max_by(|&ia, &ib| {
            let a = &arcs[ia];
            let b = &arcs[ib];
            let a_rat =
                matches!(a.t_lo, RealRoot::Rational(_)) && matches!(a.t_hi, RealRoot::Rational(_));
            let b_rat =
                matches!(b.t_lo, RealRoot::Rational(_)) && matches!(b.t_hi, RealRoot::Rational(_));
            let a_span = (a.y_hi_f64.1 - a.y_lo_f64.0)
                .abs()
                .max((a.y_lo_f64.1 - a.y_hi_f64.0).abs());
            let b_span = (b.y_hi_f64.1 - b.y_lo_f64.0)
                .abs()
                .max((b.y_lo_f64.1 - b.y_hi_f64.0).abs());
            a_rat.cmp(&b_rat).then_with(|| a_span.total_cmp(&b_span))
        })
        .ok_or_else(|| {
            Error::Render(
                format!("boundary component {comp_id} collapsed to zero vertical extent in f64")
                    .into(),
            )
        })?;

    let ScanlineChoice {
        y0,
        y0_f64,
        band_arcs,
    } = pick_vertex_free_scanline_y(witness_idx, active_comps, arc_query)?;

    let mut hits = Vec::new();
    for a_idx in band_arcs {
        operation::checkpoint()?;
        let a = &arcs[a_idx];
        if a.y_dir == 0 {
            continue;
        }
        let s_lo = compare_curve_y_to_rat(&a.exact, &a.t_lo, a.y_lo_f64, &y0, y0_f64)?;
        let s_hi = compare_curve_y_to_rat(&a.exact, &a.t_hi, a.y_hi_f64, &y0, y0_f64)?;
        if s_lo == Ordering::Equal || s_hi == Ordering::Equal {
            return Err(Error::Render(
                "vertex-free scanline unexpectedly hit an arc endpoint".into(),
            ));
        }
        if s_lo == s_hi {
            continue;
        }
        let t_hit = isolate_unique_monotone_axis_root(&a.exact, Axis::Y, &y0, &a.t_lo, &a.t_hi)?;
        let (x_lo, x_hi) = eval_x_enclosure_rat(&a.exact, &t_hit);
        try_push(
            &mut hits,
            ScanHit {
                arc_idx: a_idx,
                comp_id: a.comp_id,
                left_face: a.left_face,
                right_face: a.right_face,
                goes_up: a.y_dir > 0,
                t_hit,
                x_lo,
                x_hi,
            },
        )?;
    }

    sort_scan_hits_by_x(&mut hits, arcs)?;
    let r_idx = hits
        .iter()
        .rposition(|h| h.comp_id == comp_id)
        .ok_or_else(|| Error::Render("witness component missed its own scanline".into()))?;
    let h_r = &hits[r_idx];
    let ext_face = if h_r.goes_up {
        h_r.right_face
    } else {
        h_r.left_face
    };

    let mut w_right = 0i64;
    let mut seen_other: BTreeSet<usize> = BTreeSet::new();
    let mut first_hits_right = Vec::new();
    for h in &hits[r_idx + 1..] {
        operation::checkpoint()?;
        w_right = w_right
            .checked_add(if h.goes_up { 1 } else { -1 })
            .ok_or_else(|| Error::Render("exterior winding accumulation overflow".into()))?;
        if h.comp_id != comp_id && seen_other.insert(h.comp_id) {
            let minus_x_face = if h.goes_up { h.left_face } else { h.right_face };
            try_push(&mut first_hits_right, (h.comp_id, minus_x_face))?;
        }
    }

    Ok(ComponentScanResult {
        ext_face,
        ext_winding: w_right,
        first_hits_right,
    })
}

fn analyze_monotone_embedding(
    arcs: &[MonotoneArc],
    comb: &CombinatorialGraph,
) -> Result<EmbeddingReport> {
    let num_comps = comb.num_comps;
    let mut comp_arcs = try_vec_fill(Vec::new(), num_comps)?;
    let mut comp_outer_bboxes = try_vec_fill(BBox2D::empty(), num_comps)?;
    let mut comp_inner_cores = try_vec_fill(InnerCoreBox::empty(), num_comps)?;

    for (ai, a) in arcs.iter().enumerate() {
        operation::checkpoint()?;
        try_push(&mut comp_arcs[a.comp_id], ai)?;
        comp_outer_bboxes[a.comp_id] = comp_outer_bboxes[a.comp_id].union(&a.subarc_bbox);
        comp_inner_cores[a.comp_id].include_point_enclosure(a.x_lo_f64, a.y_lo_f64);
        comp_inner_cores[a.comp_id].include_point_enclosure(a.x_hi_f64, a.y_hi_f64);
    }

    let comp_bvh = Bvh2D::build(&comp_outer_bboxes)?;
    let mut lazy_arc_bvhs = try_vec_fill(None, num_comps)?;
    let mut bvh_stack = try_vec_with_capacity::<usize>(64)?;
    let mut local_hits = Vec::new();
    let mut anc_hits = Vec::new();
    let mut active_comps = Vec::new();

    let mut ext_face = try_vec_fill(0usize, num_comps)?;
    let mut ext_winding = try_vec_fill(0i64, num_comps)?;
    let mut first_hits_right = try_vec_fill(Vec::new(), num_comps)?;

    for c in 0..num_comps {
        operation::checkpoint()?;
        anc_hits.clear();
        comp_bvh.query_enclosing_core_into(&comp_inner_cores[c], &mut bvh_stack, &mut anc_hits)?;
        active_comps.clear();
        try_push(&mut active_comps, c)?;
        for &other_c in &anc_hits {
            if other_c != c {
                try_push(&mut active_comps, other_c)?;
            }
        }

        let mut arc_query = ActiveArcQuery {
            arcs,
            comp_arcs: &comp_arcs,
            lazy_arc_bvhs: &mut lazy_arc_bvhs,
            bvh_stack: &mut bvh_stack,
            local_hits: &mut local_hits,
        };
        let scan = scan_component_exterior(c, arcs, &active_comps, &mut arc_query)?;
        ext_face[c] = scan.ext_face;
        ext_winding[c] = scan.ext_winding;
        first_hits_right[c] = scan.first_hits_right;
    }

    let mut parent_face = try_vec_fill(None, num_comps)?;
    for c in 0..num_comps {
        operation::checkpoint()?;
        for &(other_c, minus_x_face) in &first_hits_right[c] {
            if minus_x_face != ext_face[other_c] {
                parent_face[c] = Some(minus_x_face);
                break;
            }
        }
    }

    let face_winding = propagate_face_windings(comb, &ext_face, &ext_winding)?;
    Ok(EmbeddingReport {
        ext_face,
        parent_face,
        face_winding,
    })
}

fn verify_orientation_and_nesting(
    arr: &Arrangement,
    flat_segs: &[ReconstructedSegment],
    flat: &[FlatSeg],
) -> Result<()> {
    if flat_segs.is_empty() {
        return Ok(());
    }
    let comb = build_combinatorial_graph(arr, flat_segs)?;
    let arcs_exact = build_exact_monotone_arcs(arr, flat_segs, &comb)?;
    let arcs_f64 = build_rounded_monotone_arcs(flat, &comb)?;

    let emb_exact = analyze_monotone_embedding(&arcs_exact, &comb)?;
    let emb_f64 = analyze_monotone_embedding(&arcs_f64, &comb)?;

    for k in 0..flat_segs.len() {
        if k.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let wl = emb_exact.face_winding[comb.left_face_of_he[2 * k]];
        let wr = emb_exact.face_winding[comb.left_face_of_he[2 * k + 1]];
        if wl != 1 || wr != 0 {
            return Err(Error::Render(
                "exact region boundary violated left=1/right=0 winding invariant".into(),
            ));
        }
    }

    for k in 0..flat_segs.len() {
        if k.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let wl = emb_f64.face_winding[comb.left_face_of_he[2 * k]];
        let wr = emb_f64.face_winding[comb.left_face_of_he[2 * k + 1]];
        if wl != 1 || wr != 0 {
            return Err(Error::Render(
                format!(
                    "f64 rounding inverted orientation/winding on boundary component {} (expected left=1/right=0, got {wl}/{wr})",
                    comb.comp_of_seg[k]
                )
                .into(),
            ));
        }
    }

    for c in 0..comb.num_comps {
        if c.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        if emb_f64.ext_face[c] != emb_exact.ext_face[c] {
            return Err(Error::Render(
                format!("f64 rounding inverted unbounded exterior face on boundary component {c}")
                    .into(),
            ));
        }
        if emb_f64.parent_face[c] != emb_exact.parent_face[c] {
            return Err(Error::Render(
                format!(
                    "f64 rounding changed face-nesting parent attachment of boundary component {c}"
                )
                .into(),
            ));
        }
    }

    Ok(())
}

/// Mandatory post-rounding topology verification (always executed).
pub(super) fn verify_rounded_topology(
    arr: &Arrangement,
    flat_segs: &[ReconstructedSegment],
) -> Result<()> {
    operation::checkpoint()?;
    let mut flat = try_vec_with_capacity(flat_segs.len())?;
    for (idx, seg) in flat_segs.iter().enumerate() {
        operation::checkpoint()?;
        let exact = ExactCurve::from_path_seg(seg.curve)?;
        let class = classify_exact_curve(&exact);
        if matches!(class, CurveClass::Constant) {
            return Err(Error::Render(
                format!(
                    "reconstructed boundary segment {idx} collapsed to a constant point in f64"
                )
                .into(),
            ));
        }
        flat.push(FlatSeg {
            curve: seg.curve,
            exact,
            class,
            bbox: BBox2D::from_path_seg(seg.curve),
            v_start: seg.v_start,
            v_end: seg.v_end,
            start_orig_he: seg.start_half_edge,
            end_orig_he: seg.end_half_edge,
            collinear_decomp: None,
        });
    }

    audit_single_segments(&flat)?;
    audit_pairwise_contacts(&mut flat)?;
    audit_vertex_rotations(arr, &flat)?;
    verify_orientation_and_nesting(arr, flat_segs, &flat)
}
