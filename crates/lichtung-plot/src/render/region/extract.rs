use std::cmp::Ordering;
use std::collections::BTreeMap;

use kurbo::PathSeg;

use crate::operation;
use crate::style::FillRule;
use crate::Error;
use crate::Result;

use super::arrange::{Arrangement, ComponentId, HalfEdgeId};
use super::exact::{
    bigrat_to_f64_enclosure, poly_scaled_minus_rat_keep_sign, scale_rat_pow2, seg_degree_rank,
    seg_end, seg_start, try_push, try_vec_fill, try_vec_with_capacity, Axis, BigRat, ExactCurve,
};
use super::roots::{
    eval_axis_cmp_rat, extract_interior_witness, isolate_unique_monotone_axis_root, RealRoot,
};
use super::spatial::{BBox2D, Bvh2D};

const LARGE_COMP_EDGE_THRESHOLD: usize = 16;

type SparseWinding = Vec<(ComponentId, i32)>;

/// Conservative outward `f64` enclosure `(lo, hi)` guaranteed to contain exact `axis(t_root)`.
pub(super) fn eval_axis_enclosure_f64(
    exact: &ExactCurve,
    seg: PathSeg,
    axis: Axis,
    t: &RealRoot,
) -> (f64, f64) {
    match t {
        RealRoot::Rational(q) if *q == BigRat::zero() => {
            let p = seg_start(seg);
            let v = match axis {
                Axis::X => p.x,
                Axis::Y => p.y,
            };
            (v, v)
        }
        RealRoot::Rational(q) if *q == BigRat::one() => {
            let p = seg_end(seg);
            let v = match axis {
                Axis::X => p.x,
                Axis::Y => p.y,
            };
            (v, v)
        }
        RealRoot::Rational(r) => {
            let (poly, scale) = exact.axis_poly_and_scale(axis);
            let val = scale_rat_pow2(&poly.eval_rat(r), scale);
            bigrat_to_f64_enclosure(&val)
        }
        RealRoot::Algebraic { .. } => {
            let (r_lo, r_hi) = t.bracket();
            let (poly, scale) = exact.axis_poly_and_scale(axis);
            let (e_lo, e_hi) = poly.eval_centered_enclosure_deg3(&r_lo, &r_hi);
            let (lo_f, _) = bigrat_to_f64_enclosure(&scale_rat_pow2(&e_lo, scale));
            let (_, hi_f) = bigrat_to_f64_enclosure(&scale_rat_pow2(&e_hi, scale));
            (lo_f, hi_f)
        }
    }
}

/// Mathematically conservative `f64` AABB for a monotone sub-arc `[t_lo, t_hi]` of `seg`.
pub(super) fn conservative_monotone_subarc_bbox(
    exact: &ExactCurve,
    seg: PathSeg,
    t_lo: &RealRoot,
    t_hi: &RealRoot,
) -> BBox2D {
    let x0 = eval_axis_enclosure_f64(exact, seg, Axis::X, t_lo);
    let x1 = eval_axis_enclosure_f64(exact, seg, Axis::X, t_hi);
    let y0 = eval_axis_enclosure_f64(exact, seg, Axis::Y, t_lo);
    let y1 = eval_axis_enclosure_f64(exact, seg, Axis::Y, t_hi);
    let mono_box = BBox2D::new(
        x0.0.min(x1.0),
        x0.1.max(x1.1),
        y0.0.min(y1.0),
        y0.1.max(y1.1),
    );
    mono_box.intersect_supersets(&BBox2D::from_path_seg(seg))
}

struct EdgeRayMeta {
    exact: ExactCurve,
    subarc_bbox: BBox2D,
    sx: i8,
    sy: i8,
}

fn build_edge_ray_meta(arr: &Arrangement) -> Result<Vec<EdgeRayMeta>> {
    let mut metas = try_vec_with_capacity(arr.edges.len())?;
    let zero = BigRat::zero();
    let one = BigRat::one();

    for edge in &arr.edges {
        operation::checkpoint()?;
        let exact = ExactCurve::from_path_seg(edge.rep_curve)?;
        let subarc_bbox = conservative_monotone_subarc_bbox(
            &exact,
            edge.rep_curve,
            &edge.rep_t_lo,
            &edge.rep_t_hi,
        );

        let (sx, sy) = match (&edge.rep_t_lo, &edge.rep_t_hi) {
            (RealRoot::Rational(a), RealRoot::Rational(b)) if *a == zero && *b == one => {
                let p0 = seg_start(edge.rep_curve);
                let p1 = seg_end(edge.rep_curve);
                let sx = match p1.x.total_cmp(&p0.x) {
                    Ordering::Greater => 1,
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                };
                let sy = match p1.y.total_cmp(&p0.y) {
                    Ordering::Greater => 1,
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                };
                (sx, sy)
            }
            (RealRoot::Rational(a), RealRoot::Rational(b)) => {
                let (xa, ya) = exact.eval_point(a);
                let (xb, yb) = exact.eval_point(b);
                let sx = match xb.cmp(&xa) {
                    Ordering::Greater => 1,
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                };
                let sy = match yb.cmp(&ya) {
                    Ordering::Greater => 1,
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                };
                (sx, sy)
            }
            _ => {
                let witness = extract_interior_witness(&edge.rep_t_lo, &edge.rep_t_hi)?;
                let dpx = exact.px.deriv();
                let dpy = exact.py.deriv();
                let sx = if dpx.is_zero() {
                    0
                } else {
                    dpx.sign_at_rat(&witness)
                };
                let sy = if dpy.is_zero() {
                    0
                } else {
                    dpy.sign_at_rat(&witness)
                };
                (sx, sy)
            }
        };

        metas.push(EdgeRayMeta {
            exact,
            subarc_bbox,
            sx,
            sy,
        });
    }
    Ok(metas)
}

fn eval_monotone_axis_cmp_rat(
    exact: &ExactCurve,
    axis: Axis,
    t_cross: &mut RealRoot,
    target: &BigRat,
) -> Result<Ordering> {
    let (poly, scale) = exact.axis_poly_and_scale(axis);
    let f_keep = poly_scaled_minus_rat_keep_sign(poly, scale, target);
    if f_keep.is_zero() {
        return Ok(Ordering::Equal);
    }
    if let RealRoot::Rational(r) = t_cross {
        return Ok(f_keep.sign_at_rat(r).cmp(&0));
    }

    for _ in 0..6 {
        operation::checkpoint()?;
        if let RealRoot::Rational(r) = t_cross {
            return Ok(f_keep.sign_at_rat(r).cmp(&0));
        }
        let (lo, hi) = t_cross.bracket();
        let sl = f_keep.sign_at_rat(&lo);
        let sh = f_keep.sign_at_rat(&hi);
        if sl != 0 && sl == sh {
            return Ok(sl.cmp(&0));
        }
        if sl == 0 && sh != 0 {
            return Ok(sh.cmp(&0));
        }
        if sh == 0 && sl != 0 {
            return Ok(sl.cmp(&0));
        }
        t_cross.bisect_once()?;
    }

    Ok(t_cross.sign_of_poly(&f_keep)?.cmp(&0))
}

fn add_checked_windings(
    acc: &mut BTreeMap<ComponentId, i32>,
    edge_windings: &[(ComponentId, i32)],
    sign: i32,
) -> Result<()> {
    for &(comp, w) in edge_windings {
        let delta = w
            .checked_mul(sign)
            .ok_or_else(|| Error::Render("winding multiplication overflow".into()))?;
        if delta != 0 {
            let entry = acc.entry(comp).or_insert(0);
            *entry = entry
                .checked_add(delta)
                .ok_or_else(|| Error::Render("winding accumulation overflow".into()))?;
        }
    }
    Ok(())
}

/// Shoot exact `+x` horizontal ray `(x > x_w, y == y_w)` using half-open `y_bot <= y_w < y_top`.
fn cast_horizontal_ray_seed(
    arr: &Arrangement,
    metas: &[EdgeRayMeta],
    cand_edges: &[usize],
    skip_edge: usize,
    x_w: &BigRat,
    y_w: &BigRat,
) -> Result<SparseWinding> {
    let x_f64 = bigrat_to_f64_enclosure(x_w);
    let y_f64 = bigrat_to_f64_enclosure(y_w);
    let mut acc: BTreeMap<ComponentId, i32> = BTreeMap::new();

    for &e_idx in cand_edges {
        operation::checkpoint()?;
        if e_idx == skip_edge {
            continue;
        }
        let edge = &arr.edges[e_idx];
        let meta = &metas[e_idx];
        if meta.sy == 0
            || !meta
                .subarc_bbox
                .intersects_horiz_ray(x_f64.0, y_f64.0, y_f64.1)
        {
            continue;
        }

        let upward = meta.sy > 0;
        let (t_bot, t_top) = if upward {
            (&edge.rep_t_lo, &edge.rep_t_hi)
        } else {
            (&edge.rep_t_hi, &edge.rep_t_lo)
        };

        let cmp_bot = eval_axis_cmp_rat(&meta.exact, Axis::Y, t_bot, y_w)?;
        if cmp_bot == Ordering::Greater {
            continue;
        }
        let cmp_top = eval_axis_cmp_rat(&meta.exact, Axis::Y, t_top, y_w)?;
        if cmp_top != Ordering::Greater {
            continue;
        }

        let is_crossing = if meta.subarc_bbox.x_min > x_f64.1 {
            true
        } else if cmp_bot == Ordering::Equal {
            match eval_axis_cmp_rat(&meta.exact, Axis::X, t_bot, x_w)? {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => {
                    return Err(Error::Render(
                        "interior edge witness unexpectedly collided with another edge".into(),
                    ));
                }
            }
        } else {
            let mut t_cross = isolate_unique_monotone_axis_root(
                &meta.exact,
                Axis::Y,
                y_w,
                &edge.rep_t_lo,
                &edge.rep_t_hi,
            )?;
            match eval_monotone_axis_cmp_rat(&meta.exact, Axis::X, &mut t_cross, x_w)? {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => {
                    return Err(Error::Render(
                        "interior edge witness unexpectedly collided with another edge".into(),
                    ));
                }
            }
        };

        if is_crossing {
            let up_sign = if upward { 1 } else { -1 };
            add_checked_windings(&mut acc, &edge.component_windings, up_sign)?;
        }
    }

    let mut sparse = try_vec_with_capacity(acc.len())?;
    for (comp, w) in acc {
        if w != 0 {
            sparse.push((comp, w));
        }
    }
    Ok(sparse)
}

/// Shoot exact `+y` vertical ray `(x == x_w, y > y_w)` fallback when an entire component is horizontal.
fn cast_vertical_ray_seed(
    arr: &Arrangement,
    metas: &[EdgeRayMeta],
    cand_edges: &[usize],
    skip_edge: usize,
    x_w: &BigRat,
    y_w: &BigRat,
) -> Result<SparseWinding> {
    let x_f64 = bigrat_to_f64_enclosure(x_w);
    let y_f64 = bigrat_to_f64_enclosure(y_w);
    let mut acc: BTreeMap<ComponentId, i32> = BTreeMap::new();

    for &e_idx in cand_edges {
        operation::checkpoint()?;
        if e_idx == skip_edge {
            continue;
        }
        let edge = &arr.edges[e_idx];
        let meta = &metas[e_idx];
        if meta.sx == 0
            || !meta
                .subarc_bbox
                .intersects_vert_ray(x_f64.0, x_f64.1, y_f64.0)
        {
            continue;
        }

        let rightward = meta.sx > 0;
        let (t_left, t_right) = if rightward {
            (&edge.rep_t_lo, &edge.rep_t_hi)
        } else {
            (&edge.rep_t_hi, &edge.rep_t_lo)
        };

        let cmp_left = eval_axis_cmp_rat(&meta.exact, Axis::X, t_left, x_w)?;
        if cmp_left == Ordering::Greater {
            continue;
        }
        let cmp_right = eval_axis_cmp_rat(&meta.exact, Axis::X, t_right, x_w)?;
        if cmp_right != Ordering::Greater {
            continue;
        }

        let is_crossing = if meta.subarc_bbox.y_min > y_f64.1 {
            true
        } else if cmp_left == Ordering::Equal {
            match eval_axis_cmp_rat(&meta.exact, Axis::Y, t_left, y_w)? {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => {
                    return Err(Error::Render(
                        "horizontal component witness collided with another edge".into(),
                    ));
                }
            }
        } else {
            let mut t_cross = isolate_unique_monotone_axis_root(
                &meta.exact,
                Axis::X,
                x_w,
                &edge.rep_t_lo,
                &edge.rep_t_hi,
            )?;
            match eval_monotone_axis_cmp_rat(&meta.exact, Axis::Y, &mut t_cross, y_w)? {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => {
                    return Err(Error::Render(
                        "horizontal component witness collided with another edge".into(),
                    ));
                }
            }
        };

        if is_crossing {
            let left_sign = if rightward { -1 } else { 1 };
            add_checked_windings(&mut acc, &edge.component_windings, left_sign)?;
        }
    }

    let mut sparse = try_vec_with_capacity(acc.len())?;
    for (comp, w) in acc {
        if w != 0 {
            sparse.push((comp, w));
        }
    }
    Ok(sparse)
}

fn sparse_winding_step(
    cur: &[(ComponentId, i32)],
    edge_windings: &[(ComponentId, i32)],
    dir_sign: i32,
) -> Result<SparseWinding> {
    let cap = cur
        .len()
        .checked_add(edge_windings.len())
        .ok_or_else(|| Error::Render("sparse winding vector length overflow".into()))?;
    let mut out = try_vec_with_capacity(cap)?;
    let mut i = 0usize;
    let mut j = 0usize;
    while i < cur.len() && j < edge_windings.len() {
        if (i + j).is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let (ci, wi) = cur[i];
        let (cj, wj) = edge_windings[j];
        match ci.cmp(&cj) {
            Ordering::Less => {
                if wi != 0 {
                    out.push((ci, wi));
                }
                i += 1;
            }
            Ordering::Greater => {
                let delta = wj
                    .checked_mul(dir_sign)
                    .and_then(i32::checked_neg)
                    .ok_or_else(|| Error::Render("winding step overflow".into()))?;
                if delta != 0 {
                    out.push((cj, delta));
                }
                j += 1;
            }
            Ordering::Equal => {
                let delta = wj
                    .checked_mul(dir_sign)
                    .ok_or_else(|| Error::Render("winding step overflow".into()))?;
                let val = wi
                    .checked_sub(delta)
                    .ok_or_else(|| Error::Render("winding step overflow".into()))?;
                if val != 0 {
                    out.push((ci, val));
                }
                i += 1;
                j += 1;
            }
        }
    }
    while i < cur.len() {
        if cur[i].1 != 0 {
            out.push(cur[i]);
        }
        i += 1;
    }
    while j < edge_windings.len() {
        let delta = edge_windings[j]
            .1
            .checked_mul(dir_sign)
            .and_then(i32::checked_neg)
            .ok_or_else(|| Error::Render("winding step overflow".into()))?;
        if delta != 0 {
            out.push((edge_windings[j].0, delta));
        }
        j += 1;
    }
    Ok(out)
}

fn sparse_lookup(winding: &[(ComponentId, i32)], comp: ComponentId) -> i32 {
    winding
        .binary_search_by_key(&comp, |&(c, _)| c)
        .map_or(0, |idx| winding[idx].1)
}

#[inline]
fn rule_is_inside(rule: FillRule, winding: i32) -> bool {
    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => (winding & 1) != 0,
    }
}

struct CompiledPredicate<'a> {
    fill_rules: &'a [FillRule],
    targets: &'a [(usize, &'a [usize])],
    targets_by_shape: Vec<Vec<usize>>,
}

impl<'a> CompiledPredicate<'a> {
    fn new(fill_rules: &'a [FillRule], targets: &'a [(usize, &'a [usize])]) -> Result<Self> {
        let mut targets_by_shape = try_vec_fill(Vec::new(), fill_rules.len())?;
        for (t_idx, &(shape, _)) in targets.iter().enumerate() {
            operation::checkpoint()?;
            try_push(&mut targets_by_shape[shape], t_idx)?;
        }
        Ok(Self {
            fill_rules,
            targets,
            targets_by_shape,
        })
    }

    fn is_filled(&self, winding: &[(ComponentId, i32)]) -> Result<bool> {
        for &(comp, w) in winding {
            operation::checkpoint()?;
            let comp_idx = comp.0 as usize;
            if !rule_is_inside(self.fill_rules[comp_idx], w) {
                continue;
            }
            for &t_idx in &self.targets_by_shape[comp_idx] {
                operation::checkpoint()?;
                let mut all_clips_ok = true;
                for &clip_idx in self.targets[t_idx].1 {
                    operation::checkpoint()?;
                    let clip_id = ComponentId(u32::try_from(clip_idx).unwrap_or(u32::MAX));
                    if !rule_is_inside(self.fill_rules[clip_idx], sparse_lookup(winding, clip_id)) {
                        all_clips_ok = false;
                        break;
                    }
                }
                if all_clips_ok {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

struct DcelCycles {
    pos_in_origin: Vec<usize>,
    half_edge_cycle: Vec<usize>,
    cycle_half_edges: Vec<Vec<HalfEdgeId>>,
}

fn extract_dcel_cycles(arr: &Arrangement) -> Result<DcelCycles> {
    let num_he = arr.half_edges.len();
    let mut pos_in_origin = try_vec_fill(0usize, num_he)?;
    for v in &arr.vertices {
        operation::checkpoint()?;
        for (pos, &hid) in v.outgoing_ccw.iter().enumerate() {
            pos_in_origin[hid.0 as usize] = pos;
        }
    }

    let mut next_left = try_vec_fill(HalfEdgeId(0), num_he)?;
    for (h_idx, he) in arr.half_edges.iter().enumerate() {
        operation::checkpoint()?;
        let dest_v = &arr.vertices[he.dest.0 as usize];
        let deg = dest_v.outgoing_ccw.len();
        let twin_pos = pos_in_origin[he.id.twin().0 as usize];
        next_left[h_idx] = dest_v.outgoing_ccw[(twin_pos + deg - 1) % deg];
    }

    let mut half_edge_cycle = try_vec_fill(usize::MAX, num_he)?;
    let mut cycle_half_edges = Vec::new();
    for start in 0..num_he {
        operation::checkpoint()?;
        if half_edge_cycle[start] != usize::MAX {
            continue;
        }
        let cid = cycle_half_edges.len();
        let mut cyc = Vec::new();
        let start_u32 =
            u32::try_from(start).map_err(|_| Error::Render("half-edge index overflow".into()))?;
        let mut cur = HalfEdgeId(start_u32);
        loop {
            if half_edge_cycle[cur.0 as usize] != usize::MAX {
                return Err(Error::Render(
                    "DCEL face boundary cycle failed to close cleanly".into(),
                ));
            }
            half_edge_cycle[cur.0 as usize] = cid;
            try_push(&mut cyc, cur)?;
            cur = next_left[cur.0 as usize];
            if cur.0 as usize == start {
                break;
            }
        }
        try_push(&mut cycle_half_edges, cyc)?;
    }

    Ok(DcelCycles {
        pos_in_origin,
        half_edge_cycle,
        cycle_half_edges,
    })
}

struct RaySearchState<'a> {
    comp_bvh: &'a Bvh2D,
    comp_edges_all: &'a [Vec<usize>],
    metas: &'a [EdgeRayMeta],
    lazy_edge_bvhs: Vec<Option<Bvh2D>>,
    bvh_stack: Vec<usize>,
    cand_comps: Vec<usize>,
    local_hits: Vec<usize>,
    cand_edges: Vec<usize>,
}

impl RaySearchState<'_> {
    fn collect_candidates(
        &mut self,
        comp_idx: usize,
        is_vertical: bool,
        pt_x: (f64, f64),
        pt_y: (f64, f64),
    ) -> Result<()> {
        self.cand_comps.clear();
        self.comp_bvh.query_point_enclosing_into(
            pt_x,
            pt_y,
            &mut self.bvh_stack,
            &mut self.cand_comps,
        )?;
        if !self.cand_comps.contains(&comp_idx) {
            try_push(&mut self.cand_comps, comp_idx)?;
        }

        self.cand_edges.clear();
        for &c_id in &self.cand_comps {
            let c_edges = &self.comp_edges_all[c_id];
            if c_edges.len() <= LARGE_COMP_EDGE_THRESHOLD {
                for &ei in c_edges {
                    try_push(&mut self.cand_edges, ei)?;
                }
            } else {
                if self.lazy_edge_bvhs[c_id].is_none() {
                    let mut e_boxes = try_vec_with_capacity(c_edges.len())?;
                    for &ei in c_edges {
                        e_boxes.push(self.metas[ei].subarc_bbox);
                    }
                    self.lazy_edge_bvhs[c_id] = Some(Bvh2D::build(&e_boxes)?);
                }
                self.local_hits.clear();
                let ebvh = self.lazy_edge_bvhs[c_id]
                    .as_ref()
                    .ok_or_else(|| Error::Render("missing edge BVH".into()))?;
                if is_vertical {
                    ebvh.query_vert_ray_into(
                        pt_x,
                        pt_y.0,
                        &mut self.bvh_stack,
                        &mut self.local_hits,
                    )?;
                } else {
                    ebvh.query_horiz_ray_into(
                        pt_x.0,
                        pt_y,
                        &mut self.bvh_stack,
                        &mut self.local_hits,
                    )?;
                }
                for &li in &self.local_hits {
                    try_push(&mut self.cand_edges, c_edges[li])?;
                }
            }
        }
        Ok(())
    }
}

fn stitch_boundary_loops(
    arr: &Arrangement,
    dcel: &DcelCycles,
    face_cycle_filled: &[bool],
) -> Result<Vec<Vec<HalfEdgeId>>> {
    let num_he = arr.half_edges.len();
    let mut is_boundary_he = try_vec_fill(false, num_he)?;
    for (h_idx, flag) in is_boundary_he.iter_mut().enumerate() {
        if h_idx.is_multiple_of(64) {
            operation::checkpoint()?;
        }
        let left_c = dcel.half_edge_cycle[h_idx];
        let right_c = dcel.half_edge_cycle[h_idx ^ 1];
        if face_cycle_filled[left_c] && !face_cycle_filled[right_c] {
            *flag = true;
        }
    }

    let mut visited = try_vec_fill(false, num_he)?;
    let mut loops = Vec::new();
    for start in 0..num_he {
        operation::checkpoint()?;
        if !is_boundary_he[start] || visited[start] {
            continue;
        }
        let mut loop_hes = Vec::new();
        let start_u32 =
            u32::try_from(start).map_err(|_| Error::Render("half-edge index overflow".into()))?;
        let mut cur = HalfEdgeId(start_u32);
        loop {
            operation::checkpoint()?;
            if visited[cur.0 as usize] {
                return Err(Error::Render(
                    "boundary stitching visited half-edge twice before closing".into(),
                ));
            }
            visited[cur.0 as usize] = true;
            try_push(&mut loop_hes, cur)?;

            let dest_v = &arr.vertices[arr.half_edges[cur.0 as usize].dest.0 as usize];
            let deg = dest_v.outgoing_ccw.len();
            let start_pos = dcel.pos_in_origin[cur.twin().0 as usize];
            let mut pos = start_pos;
            let next_he = loop {
                pos = (pos + deg - 1) % deg;
                if pos == start_pos {
                    return Err(Error::Render(
                        "no matching outgoing boundary half-edge around vertex".into(),
                    ));
                }
                let cand = dest_v.outgoing_ccw[pos];
                if !face_cycle_filled[dcel.half_edge_cycle[cand.0 as usize]] {
                    return Err(Error::Render(
                        "CW boundary turn crossed an empty sector".into(),
                    ));
                }
                if is_boundary_he[cand.0 as usize] {
                    break cand;
                }
            };
            cur = next_he;
            if cur.0 as usize == start {
                break;
            }
        }
        try_push(&mut loops, loop_hes)?;
    }

    Ok(loops)
}

fn discover_components(
    arr: &Arrangement,
    dcel: &DcelCycles,
    metas: &[EdgeRayMeta],
) -> Result<(Vec<Vec<usize>>, Vec<BBox2D>)> {
    let num_cycles = dcel.cycle_half_edges.len();
    let mut comp_discovered = try_vec_fill(false, num_cycles)?;
    let mut edge_seen = try_vec_fill(false, arr.edges.len())?;
    let mut comp_edges_all = Vec::new();
    let mut comp_bboxes = Vec::new();
    let mut queue = try_vec_with_capacity::<usize>(num_cycles)?;

    for seed_root in 0..num_cycles {
        operation::checkpoint()?;
        if comp_discovered[seed_root] {
            continue;
        }
        let mut comp_edges = Vec::new();
        let mut comp_bbox = BBox2D::empty();
        comp_discovered[seed_root] = true;
        queue.clear();
        queue.push(seed_root);
        let mut head = 0usize;
        while head < queue.len() {
            let cyc_idx = queue[head];
            head += 1;
            operation::checkpoint()?;
            for &hid in &dcel.cycle_half_edges[cyc_idx] {
                let e_idx = hid.edge().0 as usize;
                if !edge_seen[e_idx] {
                    edge_seen[e_idx] = true;
                    try_push(&mut comp_edges, e_idx)?;
                    comp_bbox = comp_bbox.union(&metas[e_idx].subarc_bbox);
                }
                let nb = dcel.half_edge_cycle[hid.twin().0 as usize];
                if !comp_discovered[nb] {
                    comp_discovered[nb] = true;
                    queue.push(nb);
                }
            }
        }
        try_push(&mut comp_edges_all, comp_edges)?;
        try_push(&mut comp_bboxes, comp_bbox)?;
    }

    Ok((comp_edges_all, comp_bboxes))
}

fn seed_component_winding(
    arr: &Arrangement,
    dcel: &DcelCycles,
    comp_idx: usize,
    ray_state: &mut RaySearchState<'_>,
) -> Result<(usize, SparseWinding)> {
    let comp_edges = &ray_state.comp_edges_all[comp_idx];
    let mut best_non_horiz: Option<(u8, usize)> = None;
    let mut any_edge: Option<usize> = None;
    for &e_idx in comp_edges {
        operation::checkpoint()?;
        any_edge = Some(e_idx);
        if ray_state.metas[e_idx].sy != 0 {
            let edge = &arr.edges[e_idx];
            let rational_ends = matches!(
                (&edge.rep_t_lo, &edge.rep_t_hi),
                (RealRoot::Rational(_), RealRoot::Rational(_))
            );
            let score = seg_degree_rank(edge.rep_curve) + if rational_ends { 0 } else { 4 };
            if best_non_horiz.is_none_or(|(best_s, _)| score < best_s) {
                best_non_horiz = Some((score, e_idx));
            }
        }
    }

    let (e_idx, is_vertical) = match best_non_horiz {
        Some((_, idx)) => (idx, false),
        None => (
            any_edge.ok_or_else(|| Error::Render("empty connected component".into()))?,
            true,
        ),
    };
    let edge = &arr.edges[e_idx];
    let meta = &ray_state.metas[e_idx];
    let w_t = extract_interior_witness(&edge.rep_t_lo, &edge.rep_t_hi)?;
    let (x_w, y_w) = meta.exact.eval_point(&w_t);
    let pt_x = bigrat_to_f64_enclosure(&x_w);
    let pt_y = bigrat_to_f64_enclosure(&y_w);

    ray_state.collect_candidates(comp_idx, is_vertical, pt_x, pt_y)?;
    if is_vertical {
        let w_vec = cast_vertical_ray_seed(
            arr,
            ray_state.metas,
            &ray_state.cand_edges,
            e_idx,
            &x_w,
            &y_w,
        )?;
        let h_right_idx = if ray_state.metas[e_idx].sx > 0 {
            2 * e_idx
        } else {
            2 * e_idx + 1
        };
        Ok((dcel.half_edge_cycle[h_right_idx], w_vec))
    } else {
        let w_vec = cast_horizontal_ray_seed(
            arr,
            ray_state.metas,
            &ray_state.cand_edges,
            e_idx,
            &x_w,
            &y_w,
        )?;
        let h_up_idx = if ray_state.metas[e_idx].sy > 0 {
            2 * e_idx
        } else {
            2 * e_idx + 1
        };
        Ok((dcel.half_edge_cycle[h_up_idx ^ 1], w_vec))
    }
}

fn compute_cycle_windings(arr: &Arrangement, dcel: &DcelCycles) -> Result<Vec<SparseWinding>> {
    let metas = build_edge_ray_meta(arr)?;
    let num_cycles = dcel.cycle_half_edges.len();

    let (comp_edges_all, comp_bboxes) = discover_components(arr, dcel, &metas)?;
    let num_comps = comp_edges_all.len();
    let comp_bvh = Bvh2D::build(&comp_bboxes)?;
    let mut ray_state = RaySearchState {
        comp_bvh: &comp_bvh,
        comp_edges_all: &comp_edges_all,
        metas: &metas,
        lazy_edge_bvhs: try_vec_fill(None, num_comps)?,
        bvh_stack: try_vec_with_capacity::<usize>(64)?,
        cand_comps: Vec::new(),
        local_hits: Vec::new(),
        cand_edges: Vec::new(),
    };

    let mut cycle_winding: Vec<Option<SparseWinding>> = try_vec_fill(None, num_cycles)?;
    let mut queue = try_vec_with_capacity::<usize>(num_cycles)?;

    for comp_idx in 0..num_comps {
        operation::checkpoint()?;
        let (seed_cycle, seed_winding) =
            seed_component_winding(arr, dcel, comp_idx, &mut ray_state)?;
        cycle_winding[seed_cycle] = Some(seed_winding);
        queue.clear();
        queue.push(seed_cycle);
        let mut head = 0usize;

        while head < queue.len() {
            let c = queue[head];
            head += 1;
            operation::checkpoint()?;
            for &hid in &dcel.cycle_half_edges[c] {
                let c_nb = dcel.half_edge_cycle[hid.twin().0 as usize];
                let edge = &arr.edges[hid.edge().0 as usize];
                let dir_sign = if hid.is_forward() { 1 } else { -1 };
                let cur_w = cycle_winding[c]
                    .as_ref()
                    .ok_or_else(|| Error::Render("missing seeded cycle winding".into()))?;
                let expected = sparse_winding_step(cur_w, &edge.component_windings, dir_sign)?;
                if let Some(existing) = &cycle_winding[c_nb] {
                    if existing != &expected {
                        return Err(Error::Render(
                            "inconsistent winding across adjacent arrangement face cycles".into(),
                        ));
                    }
                } else {
                    cycle_winding[c_nb] = Some(expected);
                    queue.push(c_nb);
                }
            }
        }
    }

    let mut resolved = try_vec_with_capacity::<SparseWinding>(num_cycles)?;
    for w_opt in cycle_winding {
        operation::checkpoint()?;
        let w = w_opt.ok_or_else(|| Error::Render("unvisited arrangement face cycle".into()))?;
        resolved.push(w);
    }
    Ok(resolved)
}

/// Extract exact directed boundary loops (`left` filled, `right` empty) for
/// `union_i (shape_i AND clips_i...)` with independent per-component `FillRule`s.
pub(super) fn extract_region_boundary(
    arr: &Arrangement,
    fill_rules: &[FillRule],
    targets: &[(usize, &[usize])],
) -> Result<Vec<Vec<HalfEdgeId>>> {
    operation::checkpoint()?;
    if arr.half_edges.is_empty() || targets.is_empty() {
        return Ok(Vec::new());
    }

    let predicate = CompiledPredicate::new(fill_rules, targets)?;
    let dcel = extract_dcel_cycles(arr)?;
    let cycle_winding = compute_cycle_windings(arr, &dcel)?;

    let mut face_cycle_filled = try_vec_fill(false, cycle_winding.len())?;
    for (cid, w) in cycle_winding.iter().enumerate() {
        operation::checkpoint()?;
        face_cycle_filled[cid] = predicate.is_filled(w)?;
    }

    stitch_boundary_loops(arr, &dcel, &face_cycle_filled)
}

pub(super) type DisjointRegionLoops = (Vec<usize>, Vec<Vec<HalfEdgeId>>);

/// Partition every non-empty face of the arrangement by its exact component
/// membership set (including every component whose fill rule holds and excluding
/// all remaining components), returning directed boundary loops per subset.
pub(super) fn extract_disjoint_regions(
    arr: &Arrangement,
    fill_rules: &[FillRule],
) -> Result<Vec<DisjointRegionLoops>> {
    operation::checkpoint()?;
    if arr.half_edges.is_empty() || fill_rules.is_empty() {
        return Ok(Vec::new());
    }

    let dcel = extract_dcel_cycles(arr)?;
    let cycle_winding = compute_cycle_windings(arr, &dcel)?;
    let num_cycles = cycle_winding.len();

    let mut cycles_by_subset: std::collections::BTreeMap<Vec<usize>, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (cid, w) in cycle_winding.iter().enumerate() {
        operation::checkpoint()?;
        let mut members = Vec::new();
        for &(comp, winding) in w {
            let comp_idx = comp.0 as usize;
            if rule_is_inside(fill_rules[comp_idx], winding) {
                members.push(comp_idx);
            }
        }
        if members.is_empty() {
            continue;
        }
        members.sort_unstable();
        members.dedup();
        cycles_by_subset.entry(members).or_default().push(cid);
    }

    let mut out = Vec::new();
    for (members, cids) in cycles_by_subset {
        operation::checkpoint()?;
        let mut face_cycle_filled = try_vec_fill(false, num_cycles)?;
        for cid in cids {
            face_cycle_filled[cid] = true;
        }
        let loops = stitch_boundary_loops(arr, &dcel, &face_cycle_filled)?;
        if !loops.is_empty() {
            try_push(&mut out, (members, loops))?;
        }
    }
    Ok(out)
}

pub(super) fn validate_ring_nesting(
    arr: &Arrangement,
    parents: &[Option<usize>],
    rule: FillRule,
) -> Result<()> {
    let dcel = extract_dcel_cycles(arr)?;
    let mut seen = vec![false; parents.len()];
    for winding in compute_cycle_windings(arr, &dcel)? {
        let mut filled = 0;
        for &(id, w) in &winding {
            if w == 0 {
                continue;
            }
            let i = id.0 as usize;
            seen[i] = true;
            if let Some(parent) = parents[i] {
                if !winding.iter().any(|&(outer, v)| {
                    outer.0 as usize == parent && v != 0 && (rule == FillRule::EvenOdd || w == -v)
                }) {
                    return Err(Error::Data(
                        "polygon hole must lie inside its exterior with compatible winding".into(),
                    ));
                }
                filled -= 1;
            } else {
                filled += 1;
            }
        }
        if !(0..=1).contains(&filled) {
            return Err(Error::Data(
                "overlapping faces or nested holes within one polygon set".into(),
            ));
        }
    }
    if seen.contains(&false) {
        return Err(Error::Data("degenerate polygon ring".into()));
    }
    Ok(())
}
