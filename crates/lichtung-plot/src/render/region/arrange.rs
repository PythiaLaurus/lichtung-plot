use std::collections::{BTreeMap, BTreeSet};

use kurbo::{BezPath, CubicBez, Line, PathEl, PathSeg, Point, QuadBez};

use crate::operation;
use crate::Error;
use crate::Result;

use super::curve_ops::{
    all_hits_on_collinear, classify_exact_curve, decompose_collinear_curve,
    find_cubic_self_intersection, find_noncollinear_intersections,
    intersect_collinear_noncollinear, AffineReparam, CoincidenceOutcome, CollinearDecomposition,
    CurveClass, LineRelation, SupportingLine,
};
use super::exact::{
    point_bits_key, try_push, try_vec_fill, try_vec_with, try_vec_with_capacity, Axis, BigRat,
    ExactCurve,
};
use super::roots::{
    find_line_coord_index, find_root_index, isolate_all_roots_in_unit, pullback_strict_interior,
    sort_and_dedup_line_coords, sort_and_dedup_roots, LineCoord, RealRoot,
};
use super::rotation::{sort_vertex_half_edges, HalfEdgeInput, RotationOutcome, TravelDir};
use super::spatial::{bvh_broadphase_pairs, exact_endpoint_matches, BBox2D};

const MAX_ENTITY_COUNT: usize = (u32::MAX / 2) as usize;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ComponentId(pub(super) u32);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SegId(pub(super) u32);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct VertexId(pub(super) u32);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct EdgeId(pub(super) u32);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct HalfEdgeId(pub(super) u32);

impl HalfEdgeId {
    #[inline]
    pub(super) const fn twin(self) -> Self {
        Self(self.0 ^ 1)
    }

    #[inline]
    pub(super) const fn edge(self) -> EdgeId {
        EdgeId(self.0 >> 1)
    }

    #[inline]
    pub(super) const fn is_forward(self) -> bool {
        (self.0 & 1) == 0
    }
}

pub(super) struct InputSegment {
    pub(super) id: SegId,
    pub(super) component: ComponentId,
    pub(super) curve: PathSeg,
}

pub(super) struct Vertex {
    pub(super) outgoing_ccw: Vec<HalfEdgeId>,
}

pub(super) struct EdgeContribution {
    pub(super) seg: SegId,
    pub(super) component: ComponentId,
    pub(super) t_lo: RealRoot,
    pub(super) t_hi: RealRoot,
    pub(super) same_orientation: bool,
}

pub(super) struct GeometricEdge {
    pub(super) rep_curve: PathSeg,
    pub(super) rep_t_lo: RealRoot,
    pub(super) rep_t_hi: RealRoot,
    pub(super) contributions: Vec<EdgeContribution>,
    pub(super) component_windings: Vec<(ComponentId, i32)>,
}

pub(super) struct HalfEdge {
    pub(super) id: HalfEdgeId,
    pub(super) origin: VertexId,
    pub(super) dest: VertexId,
    pub(super) curve: PathSeg,
    pub(super) t_origin: RealRoot,
    pub(super) t_dest: RealRoot,
    pub(super) dir: TravelDir,
}

pub(super) struct Arrangement {
    pub(super) segments: Vec<InputSegment>,
    pub(super) vertices: Vec<Vertex>,
    pub(super) edges: Vec<GeometricEdge>,
    pub(super) half_edges: Vec<HalfEdge>,
}

fn checked_id_u32(kind: &str, idx: usize) -> Result<u32> {
    if idx >= MAX_ENTITY_COUNT {
        return Err(Error::Render(
            format!("arrangement {kind} count {idx} exceeds compact ID limit {MAX_ENTITY_COUNT}")
                .into(),
        ));
    }
    u32::try_from(idx)
        .map_err(|_| Error::Render(format!("arrangement {kind} index {idx} overflows u32").into()))
}

// ---------------------------------------------------------------------------
// Strictly iterative Union-Find helpers
// ---------------------------------------------------------------------------

struct SimpleUf {
    parent: Vec<usize>,
}

impl SimpleUf {
    fn new(n: usize) -> Result<Self> {
        let mut parent = try_vec_with_capacity(n)?;
        for idx in 0..n {
            parent.push(idx);
        }
        Ok(Self { parent })
    }

    fn find(&mut self, mut x: usize) -> usize {
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        while self.parent[x] != root {
            let next = self.parent[x];
            self.parent[x] = root;
            x = next;
        }
        root
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

struct AffineUf {
    parent: Vec<usize>,
    to_parent: Vec<AffineReparam>,
}

impl AffineUf {
    fn new(n: usize) -> Result<Self> {
        let mut parent = try_vec_with_capacity(n)?;
        for idx in 0..n {
            parent.push(idx);
        }
        let to_parent = try_vec_fill(AffineReparam::identity(), n)?;
        Ok(Self { parent, to_parent })
    }

    fn find(&mut self, x: usize) -> Result<(usize, AffineReparam)> {
        let mut root = x;
        let mut path = Vec::new();
        while self.parent[root] != root {
            try_push(&mut path, root)?;
            root = self.parent[root];
        }
        let mut acc = AffineReparam::identity();
        for node in path.into_iter().rev() {
            acc = AffineReparam::compose(&self.to_parent[node], &acc);
            self.parent[node] = root;
            self.to_parent[node] = acc.clone();
        }
        Ok((root, acc))
    }

    fn union(&mut self, i: usize, j: usize, i_to_j: &AffineReparam) -> Result<()> {
        let (ri, i_to_ri) = self.find(i)?;
        let (rj, j_to_rj) = self.find(j)?;
        if ri == rj {
            return Ok(());
        }
        let root_i_to_i = i_to_ri.inverse();
        let root_i_to_j = AffineReparam::compose(&root_i_to_i, i_to_j);
        let root_i_to_root_j = AffineReparam::compose(&root_i_to_j, &j_to_rj);
        if rj < ri {
            self.parent[ri] = rj;
            self.to_parent[ri] = root_i_to_root_j;
        } else {
            self.parent[rj] = ri;
            self.to_parent[rj] = root_i_to_root_j.inverse();
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Internal builder structures
// ---------------------------------------------------------------------------

struct SegWork {
    meta: InputSegment,
    exact: ExactCurve,
    class: CurveClass,
    bbox: BBox2D,
    collinear_decomp: Option<CollinearDecomposition>,
}

struct PendingEdgeLocal {
    v_start: (usize, usize),
    v_end: (usize, usize),
    rep_seg: usize,
    rep_t_lo: RealRoot,
    rep_t_hi: RealRoot,
    contributions: Vec<EdgeContribution>,
}

struct CollinearExtHit {
    u: LineCoord,
    partner_seg: usize,
    partner_param: RealRoot,
}

type LocalVertexRef = (usize, usize);
type DeferredLocalUnion = (LocalVertexRef, LocalVertexRef);
type DeferredExtUnion = (LocalVertexRef, (usize, RealRoot));
type RawEquiv = ((usize, RealRoot), (usize, RealRoot));

struct FamilySpan {
    seg: usize,
    k_lo: usize,
    k_hi: usize,
    same_dir: bool,
}

struct PieceSpan {
    seg: usize,
    deg: u8,
    k_lo: usize,
    increasing: bool,
    k_to_local: Vec<(usize, RealRoot)>,
}

struct DistinctLineEquiv {
    seg_a: usize,
    u_a: LineCoord,
    seg_b: usize,
    u_b: LineCoord,
}

fn validate_point(orig_comp: usize, el_idx: usize, pt: Point) -> Result<()> {
    if !pt.x.is_finite() || !pt.y.is_finite() {
        return Err(Error::Render(
            format!(
                "component {orig_comp} element {el_idx} has non-finite point ({}, {})",
                pt.x, pt.y
            )
            .into(),
        ));
    }
    Ok(())
}

struct SubpathIngest<'a> {
    comp_id: ComponentId,
    segs: &'a mut Vec<SegWork>,
    raw_equivs: &'a mut Vec<RawEquiv>,
    cur_start: Option<Point>,
    cur_pt: Option<Point>,
    has_elems: bool,
    first_kept: Option<usize>,
    prev_kept: Option<usize>,
}

impl SubpathIngest<'_> {
    fn push_segment(&mut self, seg: PathSeg) -> Result<()> {
        let exact = ExactCurve::from_path_seg(seg)?;
        let class = classify_exact_curve(&exact);
        if matches!(class, CurveClass::Constant) {
            return Ok(());
        }
        let idx = self.segs.len();
        let seg_id = SegId(checked_id_u32("segment", idx)?);
        let bbox = BBox2D::from_path_seg(seg);
        try_push(
            self.segs,
            SegWork {
                meta: InputSegment {
                    id: seg_id,
                    component: self.comp_id,
                    curve: seg,
                },
                exact,
                class,
                bbox,
                collinear_decomp: None,
            },
        )?;
        if let Some(prev) = self.prev_kept {
            try_push(
                self.raw_equivs,
                (
                    (prev, RealRoot::Rational(BigRat::one())),
                    (idx, RealRoot::Rational(BigRat::zero())),
                ),
            )?;
        } else {
            self.first_kept = Some(idx);
        }
        self.prev_kept = Some(idx);
        Ok(())
    }

    /// Close the current subpath under fill semantics, inserting an implicit closing line
    /// whenever the subpath's current point differs from its starting point.
    fn finish_subpath(&mut self, keep_start_anchor: bool) -> Result<()> {
        let saved_start = self.cur_start;
        if let (Some(st), Some(cp)) = (self.cur_start, self.cur_pt) {
            if self.has_elems {
                if point_bits_key(cp) != point_bits_key(st) {
                    self.push_segment(PathSeg::Line(Line::new(cp, st)))?;
                }
                if let (Some(first), Some(last)) = (self.first_kept, self.prev_kept) {
                    try_push(
                        self.raw_equivs,
                        (
                            (last, RealRoot::Rational(BigRat::one())),
                            (first, RealRoot::Rational(BigRat::zero())),
                        ),
                    )?;
                }
            }
        }
        if keep_start_anchor {
            self.cur_start = saved_start;
            self.cur_pt = saved_start;
        } else {
            self.cur_start = None;
            self.cur_pt = None;
        }
        self.has_elems = false;
        self.first_kept = None;
        self.prev_kept = None;
        Ok(())
    }
}

fn ingest_components(
    paths: &[(ComponentId, usize, &BezPath)],
) -> Result<(Vec<SegWork>, Vec<RawEquiv>)> {
    let mut segs = Vec::new();
    let mut raw_equivs = Vec::new();

    for &(comp_id, orig_idx, path) in paths {
        operation::checkpoint()?;
        let mut ingest = SubpathIngest {
            comp_id,
            segs: &mut segs,
            raw_equivs: &mut raw_equivs,
            cur_start: None,
            cur_pt: None,
            has_elems: false,
            first_kept: None,
            prev_kept: None,
        };

        for (el_idx, el) in path.elements().iter().enumerate() {
            operation::checkpoint()?;
            match *el {
                PathEl::MoveTo(pt) => {
                    validate_point(orig_idx, el_idx, pt)?;
                    ingest.finish_subpath(false)?;
                    ingest.cur_start = Some(pt);
                    ingest.cur_pt = Some(pt);
                }
                PathEl::LineTo(pt) => {
                    validate_point(orig_idx, el_idx, pt)?;
                    let cp = ingest.cur_pt.ok_or_else(|| {
                        Error::Render(
                            format!("component {orig_idx} element {el_idx}: LineTo before MoveTo")
                                .into(),
                        )
                    })?;
                    ingest.has_elems = true;
                    ingest.push_segment(PathSeg::Line(Line::new(cp, pt)))?;
                    ingest.cur_pt = Some(pt);
                }
                PathEl::QuadTo(p1, p2) => {
                    validate_point(orig_idx, el_idx, p1)?;
                    validate_point(orig_idx, el_idx, p2)?;
                    let cp = ingest.cur_pt.ok_or_else(|| {
                        Error::Render(
                            format!("component {orig_idx} element {el_idx}: QuadTo before MoveTo")
                                .into(),
                        )
                    })?;
                    ingest.has_elems = true;
                    ingest.push_segment(PathSeg::Quad(QuadBez::new(cp, p1, p2)))?;
                    ingest.cur_pt = Some(p2);
                }
                PathEl::CurveTo(p1, p2, p3) => {
                    validate_point(orig_idx, el_idx, p1)?;
                    validate_point(orig_idx, el_idx, p2)?;
                    validate_point(orig_idx, el_idx, p3)?;
                    let cp = ingest.cur_pt.ok_or_else(|| {
                        Error::Render(
                            format!("component {orig_idx} element {el_idx}: CurveTo before MoveTo")
                                .into(),
                        )
                    })?;
                    ingest.has_elems = true;
                    ingest.push_segment(PathSeg::Cubic(CubicBez::new(cp, p1, p2, p3)))?;
                    ingest.cur_pt = Some(p3);
                }
                PathEl::ClosePath => {
                    ingest.finish_subpath(true)?;
                }
            }
        }
        ingest.finish_subpath(false)?;
    }

    Ok((segs, raw_equivs))
}

struct PairwiseOutput {
    noncol_overlaps: Vec<(usize, usize, AffineReparam)>,
    same_line_pairs: Vec<(usize, usize)>,
    collinear_ext_hits: Vec<Vec<CollinearExtHit>>,
    distinct_line_equivs: Vec<DistinctLineEquiv>,
}

fn resolve_noncollinear_pair(
    i: usize,
    j: usize,
    segs: &[SegWork],
    noncol_events: &mut [Vec<RealRoot>],
    raw_equivs: &mut Vec<RawEquiv>,
    noncol_overlaps: &mut Vec<(usize, usize, AffineReparam)>,
) -> Result<()> {
    let res = find_noncollinear_intersections(segs[i].meta.curve, segs[j].meta.curve)?;
    for (t, s) in res.isolated_pairs {
        try_push(&mut noncol_events[i], t.clone())?;
        try_push(&mut noncol_events[j], s.clone())?;
        try_push(raw_equivs, ((i, t), (j, s)))?;
    }
    match res.coincidence {
        CoincidenceOutcome::EndpointTouch { t_p, s_q, .. } => {
            let tp = RealRoot::Rational(t_p);
            let sq = RealRoot::Rational(s_q);
            try_push(&mut noncol_events[i], tp.clone())?;
            try_push(&mut noncol_events[j], sq.clone())?;
            try_push(raw_equivs, ((i, tp), (j, sq)))?;
        }
        CoincidenceOutcome::Overlap(ov) => {
            let p_lo_r = RealRoot::Rational(ov.p_lo);
            let p_hi_r = RealRoot::Rational(ov.p_hi);
            try_push(&mut noncol_events[i], p_lo_r.clone())?;
            try_push(&mut noncol_events[i], p_hi_r.clone())?;
            try_push(&mut noncol_events[j], RealRoot::Rational(ov.q_lo))?;
            try_push(&mut noncol_events[j], RealRoot::Rational(ov.q_hi))?;
            try_push(
                raw_equivs,
                ((i, p_lo_r), (j, RealRoot::Rational(ov.p_lo_to_q))),
            )?;
            try_push(
                raw_equivs,
                ((i, p_hi_r), (j, RealRoot::Rational(ov.p_hi_to_q))),
            )?;
            try_push(noncol_overlaps, (i, j, ov.reparam))?;
        }
        CoincidenceOutcome::Distinct | CoincidenceOutcome::SameUnderlyingDisjoint { .. } => {}
    }
    Ok(())
}

fn resolve_single_pair(
    i: usize,
    j: usize,
    segs: &[SegWork],
    noncol_events: &mut [Vec<RealRoot>],
    raw_equivs: &mut Vec<RawEquiv>,
    out: &mut PairwiseOutput,
) -> Result<()> {
    match (&segs[i].class, &segs[j].class) {
        (CurveClass::NonCollinear { .. }, CurveClass::NonCollinear { .. }) => {
            resolve_noncollinear_pair(
                i,
                j,
                segs,
                noncol_events,
                raw_equivs,
                &mut out.noncol_overlaps,
            )?;
        }
        (CurveClass::Collinear { .. }, CurveClass::NonCollinear { .. }) => {
            let decomp = segs[i]
                .collinear_decomp
                .as_ref()
                .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
            for (_, s_nc, u_coord) in
                intersect_collinear_noncollinear(&segs[i].exact, decomp, &segs[j].exact)?
            {
                try_push(&mut noncol_events[j], s_nc.clone())?;
                try_push(
                    &mut out.collinear_ext_hits[i],
                    CollinearExtHit {
                        u: u_coord,
                        partner_seg: j,
                        partner_param: s_nc,
                    },
                )?;
            }
        }
        (CurveClass::NonCollinear { .. }, CurveClass::Collinear { .. }) => {
            let decomp = segs[j]
                .collinear_decomp
                .as_ref()
                .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
            for (_, t_nc, u_coord) in
                intersect_collinear_noncollinear(&segs[j].exact, decomp, &segs[i].exact)?
            {
                try_push(&mut noncol_events[i], t_nc.clone())?;
                try_push(
                    &mut out.collinear_ext_hits[j],
                    CollinearExtHit {
                        u: u_coord,
                        partner_seg: i,
                        partner_param: t_nc,
                    },
                )?;
            }
        }
        (CurveClass::Collinear { line: lp, .. }, CurveClass::Collinear { line: lq, .. }) => {
            match lp.relation(lq)? {
                LineRelation::ParallelDistinct => {}
                LineRelation::SameLine => {
                    try_push(&mut out.same_line_pairs, (i, j))?;
                }
                LineRelation::IntersectPoint(ix, iy) => {
                    let u_a = match lp.axis {
                        Axis::X => LineCoord::from_rat(ix.clone(), 0),
                        Axis::Y => LineCoord::from_rat(iy.clone(), 0),
                    };
                    let u_b = match lq.axis {
                        Axis::X => LineCoord::from_rat(ix, 0),
                        Axis::Y => LineCoord::from_rat(iy, 0),
                    };
                    let decomp_a = segs[i]
                        .collinear_decomp
                        .as_ref()
                        .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
                    let decomp_b = segs[j]
                        .collinear_decomp
                        .as_ref()
                        .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
                    let hits_a = all_hits_on_collinear(&u_a, &segs[i].exact, decomp_a)?;
                    if !hits_a.is_empty()
                        && !all_hits_on_collinear(&u_b, &segs[j].exact, decomp_b)?.is_empty()
                    {
                        try_push(
                            &mut out.distinct_line_equivs,
                            DistinctLineEquiv {
                                seg_a: i,
                                u_a,
                                seg_b: j,
                                u_b,
                            },
                        )?;
                    }
                }
            }
        }
        _ => {
            return Err(Error::Render(
                "constant segment unexpectedly reached pair resolution".into(),
            ));
        }
    }
    Ok(())
}

fn resolve_all_pairs(
    segs: &[SegWork],
    noncol_events: &mut [Vec<RealRoot>],
    raw_equivs: &mut Vec<RawEquiv>,
) -> Result<PairwiseOutput> {
    let n_segs = segs.len();
    let mut raw_curves = try_vec_with_capacity(n_segs)?;
    let mut boxes = try_vec_with_capacity(n_segs)?;
    for s in segs {
        raw_curves.push(s.meta.curve);
        boxes.push(s.bbox);
    }
    let bp = bvh_broadphase_pairs(&raw_curves, &boxes)?;

    for (i, j) in bp.endpoint_pairs {
        operation::checkpoint()?;
        let (matches, count) = exact_endpoint_matches(segs[i].meta.curve, segs[j].meta.curve);
        for &(p_is_1, q_is_1) in &matches[..count] {
            let tp = if p_is_1 {
                RealRoot::Rational(BigRat::one())
            } else {
                RealRoot::Rational(BigRat::zero())
            };
            let sq = if q_is_1 {
                RealRoot::Rational(BigRat::one())
            } else {
                RealRoot::Rational(BigRat::zero())
            };
            try_push(raw_equivs, ((i, tp), (j, sq)))?;
        }
    }

    let mut out = PairwiseOutput {
        noncol_overlaps: Vec::new(),
        same_line_pairs: Vec::new(),
        collinear_ext_hits: try_vec_with(n_segs, Vec::new)?,
        distinct_line_equivs: Vec::new(),
    };
    for (i, j) in bp.resolve_pairs {
        operation::checkpoint()?;
        resolve_single_pair(i, j, segs, noncol_events, raw_equivs, &mut out)?;
    }
    Ok(out)
}

fn sweep_noncollinear_family_edges(
    segs: &[SegWork],
    spans: &[FamilySpan],
    starts: &[Vec<usize>],
    ends: &[Vec<usize>],
    local_events: &[Vec<RealRoot>],
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<()> {
    let n_u = starts.len();
    let mut active: BTreeSet<usize> = BTreeSet::new();
    for k in 0..n_u.saturating_sub(1) {
        operation::checkpoint()?;
        for &s_idx in &ends[k] {
            active.remove(&s_idx);
        }
        for &s_idx in &starts[k] {
            active.insert(s_idx);
        }
        let Some(&rep_idx) = active.first() else {
            continue;
        };
        let rep = &spans[rep_idx];
        let (rep_loc_lo, rep_loc_hi) = if rep.same_dir {
            (k - rep.k_lo, k + 1 - rep.k_lo)
        } else {
            (rep.k_hi - (k + 1), rep.k_hi - k)
        };
        let rep_t_lo = local_events[rep.seg][rep_loc_lo].clone();
        let rep_t_hi = local_events[rep.seg][rep_loc_hi].clone();

        let mut contributions = try_vec_with_capacity(active.len())?;
        for &s_idx in &active {
            let member = &spans[s_idx];
            let (m_loc_lo, m_loc_hi) = if member.same_dir {
                (k - member.k_lo, k + 1 - member.k_lo)
            } else {
                (member.k_hi - (k + 1), member.k_hi - k)
            };
            contributions.push(EdgeContribution {
                seg: segs[member.seg].meta.id,
                component: segs[member.seg].meta.component,
                t_lo: local_events[member.seg][m_loc_lo].clone(),
                t_hi: local_events[member.seg][m_loc_hi].clone(),
                same_orientation: member.same_dir == rep.same_dir,
            });
        }
        try_push(
            pending_edges_local,
            PendingEdgeLocal {
                v_start: (rep.seg, rep_loc_lo),
                v_end: (rep.seg, rep_loc_hi),
                rep_seg: rep.seg,
                rep_t_lo,
                rep_t_hi,
                contributions,
            },
        )?;
    }
    Ok(())
}

fn process_multi_noncollinear_family(
    segs: &[SegWork],
    members: &[usize],
    noncol_events: &[Vec<RealRoot>],
    affine_uf: &mut AffineUf,
    local_events: &mut [Vec<RealRoot>],
    deferred_local_unions: &mut Vec<DeferredLocalUnion>,
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<()> {
    let zero = BigRat::zero();
    let one = BigRat::one();
    let mut canon_u = Vec::new();
    let mut member_maps = try_vec_with_capacity(members.len())?;
    for &seg_i in members {
        let (_, map_to_root) = affine_uf.find(seg_i)?;
        for ev in &noncol_events[seg_i] {
            try_push(
                &mut canon_u,
                super::curve_ops::affine_map_root(ev, &map_to_root)?,
            )?;
        }
        member_maps.push((seg_i, map_to_root));
    }
    sort_and_dedup_roots(&mut canon_u)?;
    let n_u = canon_u.len();

    let mut spans = try_vec_with_capacity(member_maps.len())?;
    let mut u_holders = try_vec_fill(Vec::new(), n_u)?;
    let mut starts = try_vec_fill(Vec::new(), n_u)?;
    let mut ends = try_vec_fill(Vec::new(), n_u)?;

    for (seg_i, map_to_root) in member_maps {
        operation::checkpoint()?;
        let same_dir = map_to_root.a.is_positive();
        let u0 = RealRoot::Rational(map_to_root.eval_s(&zero));
        let u1 = RealRoot::Rational(map_to_root.eval_s(&one));
        let (u_lo, u_hi) = if same_dir { (u0, u1) } else { (u1, u0) };
        let k_lo = find_root_index(&mut canon_u, &u_lo)?;
        let k_hi = find_root_index(&mut canon_u, &u_hi)?;
        let count = k_hi - k_lo + 1;
        let inv_map = map_to_root.inverse();

        let mut seg_evs = try_vec_with_capacity(count)?;
        for (k, u_k) in canon_u.iter().enumerate().take(k_hi + 1).skip(k_lo) {
            let t_val = if k == k_lo {
                RealRoot::Rational(if same_dir { zero.clone() } else { one.clone() })
            } else if k == k_hi {
                RealRoot::Rational(if same_dir { one.clone() } else { zero.clone() })
            } else {
                super::curve_ops::affine_map_root(u_k, &inv_map)?
            };
            seg_evs.push(t_val);
        }
        if !same_dir {
            seg_evs.reverse();
        }
        for (k, holders) in u_holders.iter_mut().enumerate().take(k_hi + 1).skip(k_lo) {
            let loc = if same_dir { k - k_lo } else { k_hi - k };
            try_push(holders, (seg_i, loc))?;
        }
        local_events[seg_i] = seg_evs;

        let span_idx = spans.len();
        spans.push(FamilySpan {
            seg: seg_i,
            k_lo,
            k_hi,
            same_dir,
        });
        try_push(&mut starts[k_lo], span_idx)?;
        try_push(&mut ends[k_hi], span_idx)?;
    }

    for holders in &u_holders {
        if let Some(&first) = holders.first() {
            for &other in &holders[1..] {
                try_push(deferred_local_unions, (first, other))?;
            }
        }
    }

    sweep_noncollinear_family_edges(
        segs,
        &spans,
        &starts,
        &ends,
        local_events,
        pending_edges_local,
    )
}

fn build_noncollinear_families(
    segs: &[SegWork],
    noncol_events: &mut [Vec<RealRoot>],
    noncol_overlaps: &[(usize, usize, AffineReparam)],
    local_events: &mut [Vec<RealRoot>],
    deferred_local_unions: &mut Vec<DeferredLocalUnion>,
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<()> {
    let mut affine_uf = AffineUf::new(segs.len())?;
    for (i, j, reparam) in noncol_overlaps {
        operation::checkpoint()?;
        affine_uf.union(*i, *j, reparam)?;
    }

    let mut families: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, seg) in segs.iter().enumerate() {
        if matches!(seg.class, CurveClass::NonCollinear { .. }) {
            let (root, _) = affine_uf.find(idx)?;
            try_push(families.entry(root).or_default(), idx)?;
        }
    }

    for members in families.values() {
        operation::checkpoint()?;
        if members.len() == 1 {
            let seg_i = members[0];
            sort_and_dedup_roots(&mut noncol_events[seg_i])?;
            let evs = std::mem::take(&mut noncol_events[seg_i]);
            for k in 0..evs.len().saturating_sub(1) {
                let mut contributions = try_vec_with_capacity(1)?;
                contributions.push(EdgeContribution {
                    seg: segs[seg_i].meta.id,
                    component: segs[seg_i].meta.component,
                    t_lo: evs[k].clone(),
                    t_hi: evs[k + 1].clone(),
                    same_orientation: true,
                });
                try_push(
                    pending_edges_local,
                    PendingEdgeLocal {
                        v_start: (seg_i, k),
                        v_end: (seg_i, k + 1),
                        rep_seg: seg_i,
                        rep_t_lo: evs[k].clone(),
                        rep_t_hi: evs[k + 1].clone(),
                        contributions,
                    },
                )?;
            }
            local_events[seg_i] = evs;
        } else {
            process_multi_noncollinear_family(
                segs,
                members,
                noncol_events,
                &mut affine_uf,
                local_events,
                deferred_local_unions,
                pending_edges_local,
            )?;
        }
    }
    Ok(())
}

struct CollinearGroupInputs<'a> {
    segs: &'a [SegWork],
    same_line_pairs: &'a [(usize, usize)],
    collinear_ext_hits: &'a [Vec<CollinearExtHit>],
    distinct_line_equivs: &'a [DistinctLineEquiv],
}

fn sweep_collinear_group_edges(
    segs: &[SegWork],
    piece_spans: &[PieceSpan],
    starts: &[Vec<usize>],
    ends: &[Vec<usize>],
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<()> {
    let n_u = starts.len();
    let mut active: BTreeSet<(u8, usize, usize)> = BTreeSet::new();
    for k in 0..n_u.saturating_sub(1) {
        operation::checkpoint()?;
        for &s_idx in &ends[k] {
            let sp = &piece_spans[s_idx];
            active.remove(&(sp.deg, sp.seg, s_idx));
        }
        for &s_idx in &starts[k] {
            let sp = &piece_spans[s_idx];
            active.insert((sp.deg, sp.seg, s_idx));
        }
        let Some(&(_, _, rep_idx)) = active.first() else {
            continue;
        };
        let rep = &piece_spans[rep_idx];
        let rep_k = &rep.k_to_local[k - rep.k_lo];
        let rep_k1 = &rep.k_to_local[k + 1 - rep.k_lo];
        let (v_start, v_end, rep_t_lo, rep_t_hi) = if rep.increasing {
            (
                (rep.seg, rep_k.0),
                (rep.seg, rep_k1.0),
                rep_k.1.clone(),
                rep_k1.1.clone(),
            )
        } else {
            (
                (rep.seg, rep_k1.0),
                (rep.seg, rep_k.0),
                rep_k1.1.clone(),
                rep_k.1.clone(),
            )
        };

        let mut contributions = try_vec_with_capacity(active.len())?;
        for &(_, _, s_idx) in &active {
            let m = &piece_spans[s_idx];
            let m_k = &m.k_to_local[k - m.k_lo];
            let m_k1 = &m.k_to_local[k + 1 - m.k_lo];
            let (t_lo, t_hi) = if m.increasing {
                (m_k.1.clone(), m_k1.1.clone())
            } else {
                (m_k1.1.clone(), m_k.1.clone())
            };
            contributions.push(EdgeContribution {
                seg: segs[m.seg].meta.id,
                component: segs[m.seg].meta.component,
                t_lo,
                t_hi,
                same_orientation: m.increasing == rep.increasing,
            });
        }
        try_push(
            pending_edges_local,
            PendingEdgeLocal {
                v_start,
                v_end,
                rep_seg: rep.seg,
                rep_t_lo,
                rep_t_hi,
                contributions,
            },
        )?;
    }
    Ok(())
}

struct CollinearGroupResult {
    coords: Vec<LineCoord>,
    u_holders: Vec<Vec<LocalVertexRef>>,
}

struct CollinearMemberBufs<'a> {
    coords: &'a mut [LineCoord],
    piece_spans: &'a mut Vec<PieceSpan>,
    u_holders: &'a mut [Vec<LocalVertexRef>],
    starts: &'a mut [Vec<usize>],
    ends: &'a mut [Vec<usize>],
}

fn pullback_collinear_member(
    seg_i: usize,
    seg: &SegWork,
    axis: Axis,
    bufs: &mut CollinearMemberBufs<'_>,
) -> Result<Vec<RealRoot>> {
    let decomp = seg
        .collinear_decomp
        .as_ref()
        .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
    let (axis_poly, axis_scale) = seg.exact.axis_poly_and_scale(axis);
    let mut seg_evs = Vec::new();

    for (p_idx, piece) in decomp.pieces.iter().enumerate() {
        let k_lo = find_line_coord_index(bufs.coords, &piece.u_lo)?;
        let k_hi = find_line_coord_index(bufs.coords, &piece.u_hi)?;
        let count = k_hi - k_lo + 1;

        let mut t_by_offset = try_vec_with_capacity(count)?;
        for (k, coord_k) in bufs.coords.iter().enumerate().take(k_hi + 1).skip(k_lo) {
            let t_val = if k == k_lo {
                if piece.increasing {
                    piece.t_start.clone()
                } else {
                    piece.t_end.clone()
                }
            } else if k == k_hi {
                if piece.increasing {
                    piece.t_end.clone()
                } else {
                    piece.t_start.clone()
                }
            } else {
                pullback_strict_interior(
                    coord_k,
                    axis_poly,
                    axis_scale,
                    &piece.t_start,
                    &piece.t_end,
                    piece.increasing,
                )?
            };
            t_by_offset.push(t_val);
        }

        let mut k_to_local = try_vec_fill((0usize, RealRoot::Rational(BigRat::zero())), count)?;
        if piece.increasing {
            for (offset, t_val) in t_by_offset.iter().enumerate() {
                let local_idx = if p_idx > 0 && offset == 0 {
                    seg_evs.len() - 1
                } else {
                    let idx = seg_evs.len();
                    try_push(&mut seg_evs, t_val.clone())?;
                    idx
                };
                k_to_local[offset] = (local_idx, t_val.clone());
            }
        } else {
            for step in 0..count {
                let offset = count - 1 - step;
                let local_idx = if p_idx > 0 && step == 0 {
                    seg_evs.len() - 1
                } else {
                    let idx = seg_evs.len();
                    try_push(&mut seg_evs, t_by_offset[offset].clone())?;
                    idx
                };
                k_to_local[offset] = (local_idx, t_by_offset[offset].clone());
            }
        }

        for (offset, k) in (k_lo..=k_hi).enumerate() {
            try_push(&mut bufs.u_holders[k], (seg_i, k_to_local[offset].0))?;
        }

        let span_idx = bufs.piece_spans.len();
        try_push(
            bufs.piece_spans,
            PieceSpan {
                seg: seg_i,
                deg: decomp.algebraic_degree,
                k_lo,
                increasing: piece.increasing,
                k_to_local,
            },
        )?;
        try_push(&mut bufs.starts[k_lo], span_idx)?;
        try_push(&mut bufs.ends[k_hi], span_idx)?;
    }
    Ok(seg_evs)
}

fn process_collinear_group(
    input: &CollinearGroupInputs<'_>,
    members: &[usize],
    distinct_coords_by_seg: &[Vec<LineCoord>],
    local_events: &mut [Vec<RealRoot>],
    deferred_local_unions: &mut Vec<DeferredLocalUnion>,
    deferred_ext_unions: &mut Vec<DeferredExtUnion>,
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<CollinearGroupResult> {
    let line: SupportingLine = match &input.segs[members[0]].class {
        CurveClass::Collinear { line, .. } => line.clone(),
        _ => {
            return Err(Error::Render(
                "non-collinear segment found in collinear line group".into(),
            ));
        }
    };

    let mut coords = Vec::new();
    for &seg_i in members {
        let decomp = input.segs[seg_i]
            .collinear_decomp
            .as_ref()
            .ok_or_else(|| Error::Render("missing collinear decomposition".into()))?;
        for piece in &decomp.pieces {
            try_push(&mut coords, piece.u_lo.clone())?;
            try_push(&mut coords, piece.u_hi.clone())?;
        }
        for hit in &input.collinear_ext_hits[seg_i] {
            try_push(&mut coords, hit.u.clone())?;
        }
        for u in &distinct_coords_by_seg[seg_i] {
            try_push(&mut coords, u.clone())?;
        }
    }
    sort_and_dedup_line_coords(&mut coords)?;
    let n_u = coords.len();

    let mut piece_spans = Vec::new();
    let mut u_holders = try_vec_fill(Vec::new(), n_u)?;
    let mut starts = try_vec_fill(Vec::new(), n_u)?;
    let mut ends = try_vec_fill(Vec::new(), n_u)?;

    {
        let mut bufs = CollinearMemberBufs {
            coords: &mut coords,
            piece_spans: &mut piece_spans,
            u_holders: &mut u_holders,
            starts: &mut starts,
            ends: &mut ends,
        };
        for &seg_i in members {
            operation::checkpoint()?;
            local_events[seg_i] =
                pullback_collinear_member(seg_i, &input.segs[seg_i], line.axis, &mut bufs)?;
        }
    }

    for holders in &u_holders {
        if let Some(&first) = holders.first() {
            for &other in &holders[1..] {
                try_push(deferred_local_unions, (first, other))?;
            }
        }
    }
    for &seg_i in members {
        for hit in &input.collinear_ext_hits[seg_i] {
            let k = find_line_coord_index(&mut coords, &hit.u)?;
            if let Some(&first_col) = u_holders[k].first() {
                try_push(
                    deferred_ext_unions,
                    (first_col, (hit.partner_seg, hit.partner_param.clone())),
                )?;
            }
        }
    }

    sweep_collinear_group_edges(
        input.segs,
        &piece_spans,
        &starts,
        &ends,
        pending_edges_local,
    )?;

    Ok(CollinearGroupResult { coords, u_holders })
}

fn build_collinear_groups(
    input: &CollinearGroupInputs<'_>,
    local_events: &mut [Vec<RealRoot>],
    deferred_local_unions: &mut Vec<DeferredLocalUnion>,
    deferred_ext_unions: &mut Vec<DeferredExtUnion>,
    pending_edges_local: &mut Vec<PendingEdgeLocal>,
) -> Result<()> {
    let n_segs = input.segs.len();
    let mut line_uf = SimpleUf::new(n_segs)?;
    for &(i, j) in input.same_line_pairs {
        line_uf.union(i, j);
    }

    let mut line_groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, seg) in input.segs.iter().enumerate() {
        if matches!(seg.class, CurveClass::Collinear { .. }) {
            let root = line_uf.find(idx);
            try_push(line_groups.entry(root).or_default(), idx)?;
        }
    }

    let mut distinct_coords_by_seg = try_vec_fill(Vec::new(), n_segs)?;
    for de in input.distinct_line_equivs {
        try_push(&mut distinct_coords_by_seg[de.seg_a], de.u_a.clone())?;
        try_push(&mut distinct_coords_by_seg[de.seg_b], de.u_b.clone())?;
    }

    let mut group_sorted_coords: BTreeMap<usize, Vec<LineCoord>> = BTreeMap::new();
    let mut group_u_holders: BTreeMap<usize, Vec<Vec<LocalVertexRef>>> = BTreeMap::new();

    for (&group_root, members) in &line_groups {
        operation::checkpoint()?;
        let res = process_collinear_group(
            input,
            members,
            &distinct_coords_by_seg,
            local_events,
            deferred_local_unions,
            deferred_ext_unions,
            pending_edges_local,
        )?;
        group_sorted_coords.insert(group_root, res.coords);
        group_u_holders.insert(group_root, res.u_holders);
    }

    for de in input.distinct_line_equivs {
        operation::checkpoint()?;
        let ra = line_uf.find(de.seg_a);
        let rb = line_uf.find(de.seg_b);
        let ka = find_line_coord_index(
            group_sorted_coords
                .get_mut(&ra)
                .ok_or_else(|| Error::Render("missing collinear group coords".into()))?,
            &de.u_a,
        )?;
        let kb = find_line_coord_index(
            group_sorted_coords
                .get_mut(&rb)
                .ok_or_else(|| Error::Render("missing collinear group coords".into()))?,
            &de.u_b,
        )?;
        if let (Some(&ha), Some(&hb)) = (
            group_u_holders[&ra][ka].first(),
            group_u_holders[&rb][kb].first(),
        ) {
            try_push(deferred_local_unions, (ha, hb))?;
        }
    }

    Ok(())
}

fn build_sorted_vertices(n_verts: usize, half_edges: &[HalfEdge]) -> Result<Vec<Vertex>> {
    let mut vertex_outgoing = try_vec_fill(Vec::new(), n_verts)?;
    for he in half_edges {
        try_push(&mut vertex_outgoing[he.origin.0 as usize], he.id)?;
    }

    let mut vertices = try_vec_with_capacity(n_verts)?;
    for mut outgoing in vertex_outgoing {
        operation::checkpoint()?;
        let outgoing_ccw = if outgoing.len() <= 2 {
            outgoing
        } else {
            let mut rot_inputs = try_vec_with_capacity(outgoing.len())?;
            for &hid in &outgoing {
                let h = &half_edges[hid.0 as usize];
                rot_inputs.push(HalfEdgeInput {
                    id: hid.0 as usize,
                    curve: h.curve,
                    t_vertex: h.t_origin.clone(),
                    dir: h.dir,
                    t_next: h.t_dest.clone(),
                });
            }
            match sort_vertex_half_edges(&rot_inputs)? {
                RotationOutcome::Ordered(ids) => {
                    outgoing.clear();
                    for id in ids {
                        let raw = u32::try_from(id)
                            .map_err(|_| Error::Render("rotation half-edge id overflow".into()))?;
                        outgoing.push(HalfEdgeId(raw));
                    }
                    outgoing
                }
                RotationOutcome::DuplicateExit { edge_a, edge_b } => {
                    return Err(Error::Render(
                        format!(
                            "arrangement half-edges {edge_a} and {edge_b} shared an exit point"
                        )
                        .into(),
                    ));
                }
            }
        };
        vertices.push(Vertex { outgoing_ccw });
    }
    Ok(vertices)
}

fn finalize_arrangement(
    segs: Vec<SegWork>,
    pending_edges_local: Vec<PendingEdgeLocal>,
    seg_ev_offset: &[usize],
    mut vertex_uf: SimpleUf,
) -> Result<Arrangement> {
    let ev_global = |seg: usize, loc: usize| seg_ev_offset[seg] + loc;
    let mut root_to_vid: BTreeMap<usize, VertexId> = BTreeMap::new();
    let mut n_verts = 0usize;

    let mut get_or_alloc_vid = |ev: usize| -> Result<VertexId> {
        let root = vertex_uf.find(ev);
        if let Some(&vid) = root_to_vid.get(&root) {
            return Ok(vid);
        }
        let vid = VertexId(checked_id_u32("vertex", n_verts)?);
        n_verts += 1;
        root_to_vid.insert(root, vid);
        Ok(vid)
    };

    let n_edges = pending_edges_local.len();
    let _ = checked_id_u32("edge", n_edges)?;
    let n_he = n_edges
        .checked_mul(2)
        .ok_or_else(|| Error::Render("half-edge count overflow".into()))?;
    let _ = checked_id_u32("half-edge", n_he)?;

    let mut edges = try_vec_with_capacity(n_edges)?;
    let mut half_edges = try_vec_with_capacity(n_he)?;

    for (e_idx, pe) in pending_edges_local.into_iter().enumerate() {
        operation::checkpoint()?;
        let rep_curve = segs[pe.rep_seg].meta.curve;
        let v_start = get_or_alloc_vid(ev_global(pe.v_start.0, pe.v_start.1))?;
        let v_end = get_or_alloc_vid(ev_global(pe.v_end.0, pe.v_end.1))?;
        if v_start == v_end {
            return Err(Error::Render(
                "monotone arrangement edge collapsed into self-loop".into(),
            ));
        }

        let mut comp_map: BTreeMap<ComponentId, i32> = BTreeMap::new();
        for contrib in &pe.contributions {
            operation::checkpoint()?;
            let delta = if contrib.same_orientation {
                1i32
            } else {
                -1i32
            };
            let entry = comp_map.entry(contrib.component).or_insert(0);
            *entry = entry
                .checked_add(delta)
                .ok_or_else(|| Error::Render("component traversal multiplicity overflow".into()))?;
        }
        let mut component_windings = try_vec_with_capacity(comp_map.len())?;
        for pair in comp_map {
            component_windings.push(pair);
        }

        let fwd_raw =
            u32::try_from(2 * e_idx).map_err(|_| Error::Render("half-edge id overflow".into()))?;
        let rev_raw = fwd_raw
            .checked_add(1)
            .ok_or_else(|| Error::Render("half-edge id overflow".into()))?;

        half_edges.push(HalfEdge {
            id: HalfEdgeId(fwd_raw),
            origin: v_start,
            dest: v_end,
            curve: rep_curve,
            t_origin: pe.rep_t_lo.clone(),
            t_dest: pe.rep_t_hi.clone(),
            dir: TravelDir::Forward,
        });
        half_edges.push(HalfEdge {
            id: HalfEdgeId(rev_raw),
            origin: v_end,
            dest: v_start,
            curve: rep_curve,
            t_origin: pe.rep_t_hi.clone(),
            t_dest: pe.rep_t_lo.clone(),
            dir: TravelDir::Backward,
        });
        edges.push(GeometricEdge {
            rep_curve,
            rep_t_lo: pe.rep_t_lo,
            rep_t_hi: pe.rep_t_hi,
            contributions: pe.contributions,
            component_windings,
        });
    }

    let vertices = build_sorted_vertices(n_verts, &half_edges)?;
    let mut segments = try_vec_with_capacity(segs.len())?;
    for s in segs {
        segments.push(s.meta);
    }

    Ok(Arrangement {
        segments,
        vertices,
        edges,
        half_edges,
    })
}

/// Build an exact planar curve arrangement from component `BezPath`s (closing open subpaths
/// implicitly under fill semantics).
pub(super) fn build_arrangement(paths: &[(ComponentId, usize, &BezPath)]) -> Result<Arrangement> {
    operation::checkpoint()?;
    let (mut segs, mut raw_equivs) = ingest_components(paths)?;
    let n_segs = segs.len();
    if n_segs == 0 {
        return Ok(Arrangement {
            segments: Vec::new(),
            vertices: Vec::new(),
            edges: Vec::new(),
            half_edges: Vec::new(),
        });
    }

    let mut noncol_events = try_vec_fill(Vec::new(), n_segs)?;
    for seg_i in 0..n_segs {
        operation::checkpoint()?;
        match segs[seg_i].class.clone() {
            CurveClass::Constant => {
                return Err(Error::Render("constant segment was not discarded".into()));
            }
            CurveClass::Collinear {
                algebraic_degree,
                line,
            } => {
                let decomp =
                    decompose_collinear_curve(&segs[seg_i].exact, algebraic_degree, &line)?;
                segs[seg_i].collinear_decomp = Some(decomp);
            }
            CurveClass::NonCollinear { algebraic_degree } => {
                try_push(
                    &mut noncol_events[seg_i],
                    RealRoot::Rational(BigRat::zero()),
                )?;
                try_push(&mut noncol_events[seg_i], RealRoot::Rational(BigRat::one()))?;
                for dp in [segs[seg_i].exact.px.deriv(), segs[seg_i].exact.py.deriv()] {
                    if dp.degree().is_some_and(|d| d > 0) {
                        for (root, _) in isolate_all_roots_in_unit(&dp)? {
                            try_push(&mut noncol_events[seg_i], root)?;
                        }
                    }
                }
                if algebraic_degree == 3 {
                    if let Some((t1, t2)) = find_cubic_self_intersection(&segs[seg_i].exact)? {
                        try_push(&mut noncol_events[seg_i], t1.clone())?;
                        try_push(&mut noncol_events[seg_i], t2.clone())?;
                        try_push(&mut raw_equivs, ((seg_i, t1), (seg_i, t2)))?;
                    }
                }
            }
        }
    }

    let pw = resolve_all_pairs(&segs, &mut noncol_events, &mut raw_equivs)?;

    let mut local_events = try_vec_fill(Vec::new(), n_segs)?;
    let mut deferred_local_unions = Vec::new();
    let mut deferred_ext_unions = Vec::new();
    let mut pending_edges_local = Vec::new();

    build_noncollinear_families(
        &segs,
        &mut noncol_events,
        &pw.noncol_overlaps,
        &mut local_events,
        &mut deferred_local_unions,
        &mut pending_edges_local,
    )?;

    build_collinear_groups(
        &CollinearGroupInputs {
            segs: &segs,
            same_line_pairs: &pw.same_line_pairs,
            collinear_ext_hits: &pw.collinear_ext_hits,
            distinct_line_equivs: &pw.distinct_line_equivs,
        },
        &mut local_events,
        &mut deferred_local_unions,
        &mut deferred_ext_unions,
        &mut pending_edges_local,
    )?;

    let mut seg_ev_offset = try_vec_fill(0usize, n_segs)?;
    let mut total_local_events = 0usize;
    for (seg_i, evs) in local_events.iter().enumerate() {
        seg_ev_offset[seg_i] = total_local_events;
        total_local_events = total_local_events
            .checked_add(evs.len())
            .ok_or_else(|| Error::Render("arrangement local event count overflow".into()))?;
    }

    let ev_global = |seg: usize, loc: usize| seg_ev_offset[seg] + loc;
    let mut vertex_uf = SimpleUf::new(total_local_events)?;
    for &((sa, la), (sb, lb)) in &deferred_local_unions {
        vertex_uf.union(ev_global(sa, la), ev_global(sb, lb));
    }
    for ((col_seg, col_loc), (partner_seg, partner_t)) in deferred_ext_unions {
        operation::checkpoint()?;
        let p_loc = find_root_index(&mut local_events[partner_seg], &partner_t)?;
        vertex_uf.union(ev_global(col_seg, col_loc), ev_global(partner_seg, p_loc));
    }
    for ((sa, ta), (sb, tb)) in raw_equivs {
        operation::checkpoint()?;
        let la = find_root_index(&mut local_events[sa], &ta)?;
        let lb = find_root_index(&mut local_events[sb], &tb)?;
        vertex_uf.union(ev_global(sa, la), ev_global(sb, lb));
    }

    finalize_arrangement(segs, pending_edges_local, &seg_ev_offset, vertex_uf)
}
