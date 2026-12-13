use std::cmp::Ordering;

use kurbo::PathSeg;
use num_bigint::BigInt;

use crate::operation;
use crate::Error;
use crate::Result;

use super::exact::{
    scale_rat_pow2, scale_step_for_coord, simplest_dyadic_in_open, try_push, try_vec_with_capacity,
    Axis, BigRat, ExactCurve, PolyZ,
};
use super::roots::{
    certify_poly_monotone_on_open, compare_roots, extract_interior_witness,
    materialize_poly_image_root, shift_root_pow2, RealRoot,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TravelDir {
    Forward,
    Backward,
}

pub(super) struct HalfEdgeInput {
    pub(super) id: usize,
    pub(super) curve: PathSeg,
    pub(super) t_vertex: RealRoot,
    pub(super) dir: TravelDir,
    pub(super) t_next: RealRoot,
}

pub(super) enum RotationOutcome {
    Ordered(Vec<usize>),
    DuplicateExit { edge_a: usize, edge_b: usize },
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BoxSide {
    Right = 0,
    Top = 1,
    Left = 2,
    Bottom = 3,
}

struct RationalBox {
    x_min: BigRat,
    x_max: BigRat,
    y_min: BigRat,
    y_max: BigRat,
}

impl RationalBox {
    fn strictly_contains_point(&self, x: &BigRat, y: &BigRat) -> bool {
        x > &self.x_min && x < &self.x_max && y > &self.y_min && y < &self.y_max
    }

    fn disjoint_from_rect(&self, rect: &(BigRat, BigRat, BigRat, BigRat)) -> bool {
        rect.1 < self.x_min || rect.0 > self.x_max || rect.3 < self.y_min || rect.2 > self.y_max
    }
}

struct PreparedEdge {
    id: usize,
    curve: ExactCurve,
    t_vertex: RealRoot,
    dir: TravelDir,
    sx: i8,
    sy: i8,
    witness_t: BigRat,
    witness_pt: (BigRat, BigRat),
}

struct ExitState {
    id: usize,
    curve: ExactCurve,
    side: BoxSide,
    hit_corner: bool,
    sx: i8,
    sy: i8,
    exit_t: RealRoot,
    exact_unscaled_coord: Option<RealRoot>,
}

impl ExitState {
    fn coord_axis(&self) -> Axis {
        match self.side {
            BoxSide::Right | BoxSide::Left => Axis::Y,
            BoxSide::Top | BoxSide::Bottom => Axis::X,
        }
    }

    fn coord_mono_sign(&self) -> i8 {
        match self.coord_axis() {
            Axis::Y => self.sy,
            Axis::X => self.sx,
        }
    }

    fn eval_coord(&self, t: &BigRat) -> BigRat {
        match self.coord_axis() {
            Axis::Y => self.curve.eval_y(t),
            Axis::X => self.curve.eval_x(t),
        }
    }

    fn exact_coord_enclosure(&self) -> (BigRat, BigRat, bool) {
        if self.coord_mono_sign() == 0 {
            let v = self.eval_coord(&BigRat::zero());
            return (v.clone(), v, true);
        }
        match &self.exit_t {
            RealRoot::Rational(r) => {
                let v = self.eval_coord(r);
                (v.clone(), v, true)
            }
            RealRoot::Algebraic { lo, hi, .. } => {
                let a = self.eval_coord(lo);
                let b = self.eval_coord(hi);
                if a <= b {
                    (a, b, false)
                } else {
                    (b, a, false)
                }
            }
        }
    }
}

fn rects_disjoint(
    a: &(BigRat, BigRat, BigRat, BigRat),
    b: &(BigRat, BigRat, BigRat, BigRat),
) -> bool {
    a.1 < b.0 || b.1 < a.0 || a.3 < b.2 || b.3 < a.2
}

fn witness_outside_vertex_rect(edge: &PreparedEdge, rv: &(BigRat, BigRat, BigRat, BigRat)) -> bool {
    let (wx, wy) = &edge.witness_pt;
    (edge.sx > 0 && wx > &rv.1)
        || (edge.sx < 0 && wx < &rv.0)
        || (edge.sy > 0 && wy > &rv.3)
        || (edge.sy < 0 && wy < &rv.2)
}

fn update_min(slot: &mut Option<BigRat>, val: &BigRat) {
    if slot.as_ref().is_none_or(|cur| val < cur) {
        *slot = Some(val.clone());
    }
}

fn update_max(slot: &mut Option<BigRat>, val: &BigRat) {
    if slot.as_ref().is_none_or(|cur| val > cur) {
        *slot = Some(val.clone());
    }
}

fn build_witness_box(
    prepared: &[PreparedEdge],
    rv: &(BigRat, BigRat, BigRat, BigRat),
) -> RationalBox {
    let (left_v, right_v, bot_v, top_v) = rv;
    let zero = BigRat::zero();

    let mut x_right_assigned = None;
    let mut x_left_assigned = None;
    let mut y_top_assigned = None;
    let mut y_bot_assigned = None;

    let mut x_right_any = None;
    let mut x_left_any = None;
    let mut y_top_any = None;
    let mut y_bot_any = None;

    for edge in prepared {
        let (wx, wy) = &edge.witness_pt;
        let dx = if edge.sx > 0 && wx > right_v {
            update_max(&mut x_right_any, wx);
            wx - right_v
        } else if edge.sx < 0 && wx < left_v {
            update_min(&mut x_left_any, wx);
            left_v - wx
        } else {
            zero.clone()
        };
        let dy = if edge.sy > 0 && wy > top_v {
            update_max(&mut y_top_any, wy);
            wy - top_v
        } else if edge.sy < 0 && wy < bot_v {
            update_min(&mut y_bot_any, wy);
            bot_v - wy
        } else {
            zero.clone()
        };

        if dx >= dy {
            if edge.sx > 0 {
                update_min(&mut x_right_assigned, wx);
            } else {
                update_max(&mut x_left_assigned, wx);
            }
        } else if edge.sy > 0 {
            update_min(&mut y_top_assigned, wy);
        } else {
            update_max(&mut y_bot_assigned, wy);
        }
    }

    let x_right_lim = match (&x_right_assigned, &x_right_any, &x_left_assigned) {
        (Some(xr), _, _) => xr.clone(),
        (None, Some(xmax), _) => xmax + &(xmax - right_v),
        (None, None, Some(xl)) => right_v + &(left_v - xl),
        (None, None, None) => right_v + &scale_step_for_coord(right_v),
    };
    let x_left_lim = match (&x_left_assigned, &x_left_any, &x_right_assigned) {
        (Some(xl), _, _) => xl.clone(),
        (None, Some(xmin), _) => xmin - &(left_v - xmin),
        (None, None, Some(xr)) => left_v - &(xr - right_v),
        (None, None, None) => left_v - &scale_step_for_coord(left_v),
    };
    let y_top_lim = match (&y_top_assigned, &y_top_any, &y_bot_assigned) {
        (Some(yt), _, _) => yt.clone(),
        (None, Some(ymax), _) => ymax + &(ymax - top_v),
        (None, None, Some(yb)) => top_v + &(bot_v - yb),
        (None, None, None) => top_v + &scale_step_for_coord(top_v),
    };
    let y_bot_lim = match (&y_bot_assigned, &y_bot_any, &y_top_assigned) {
        (Some(yb), _, _) => yb.clone(),
        (None, Some(ymin), _) => ymin - &(bot_v - ymin),
        (None, None, Some(yt)) => bot_v - &(yt - top_v),
        (None, None, None) => bot_v - &scale_step_for_coord(bot_v),
    };

    RationalBox {
        x_min: simplest_dyadic_in_open(&x_left_lim, left_v),
        x_max: simplest_dyadic_in_open(right_v, &x_right_lim),
        y_min: simplest_dyadic_in_open(&y_bot_lim, bot_v),
        y_max: simplest_dyadic_in_open(top_v, &y_top_lim),
    }
}

fn solve_monotone_wall_crossing(
    curve: &ExactCurve,
    axis: Axis,
    wall: &BigRat,
    start_t: &BigRat,
    witness_t: &BigRat,
) -> Result<RealRoot> {
    let val_w = match axis {
        Axis::X => curve.eval_x(witness_t),
        Axis::Y => curve.eval_y(witness_t),
    };
    if &val_w == wall {
        return Ok(RealRoot::Rational(witness_t.clone()));
    }

    let poly = curve.axis_minus_wall(axis, wall);
    let factors = poly.square_free_factors()?;
    let mut f_sf = PolyZ::constant(BigInt::from(1u8));
    for (fac, _) in &factors {
        f_sf = f_sf.mul(fac).primitive_pos_lead();
    }
    if f_sf.degree() == Some(1) {
        let r = BigRat::from_ratio(-f_sf.coeffs[0].clone(), f_sf.coeffs[1].clone());
        return Ok(RealRoot::Rational(r));
    }

    let (j_lo, j_hi) = if start_t < witness_t {
        (start_t.clone(), witness_t.clone())
    } else {
        (witness_t.clone(), start_t.clone())
    };
    let sign_lo = f_sf.sign_at_rat(&j_lo);
    let sign_hi = f_sf.sign_at_rat(&j_hi);
    if sign_lo == 0 || sign_hi == 0 || sign_lo == sign_hi {
        return Err(Error::Render(
            "monotone wall crossing failed to bracket unique simple root".into(),
        ));
    }
    Ok(RealRoot::Algebraic {
        poly: f_sf,
        lo: j_lo,
        hi: j_hi,
        sign_lo,
        sign_hi,
    })
}

enum ExitCmp {
    Ord(Ordering),
    Duplicate(usize, usize),
}

fn compare_same_side_exits(a: &mut ExitState, b: &mut ExitState) -> Result<ExitCmp> {
    match (a.hit_corner, b.hit_corner) {
        (true, true) => return Ok(ExitCmp::Duplicate(a.id, b.id)),
        (true, false) => return Ok(ExitCmp::Ord(Ordering::Less)),
        (false, true) => return Ok(ExitCmp::Ord(Ordering::Greater)),
        (false, false) => {}
    }

    let ascending = matches!(a.side, BoxSide::Right | BoxSide::Bottom);
    let orient = |ord: Ordering| if ascending { ord } else { ord.reverse() };

    for _ in 0..8 {
        operation::checkpoint()?;
        let (a_lo, a_hi, a_pt) = a.exact_coord_enclosure();
        let (b_lo, b_hi, b_pt) = b.exact_coord_enclosure();

        if a_hi < b_lo || (a_hi == b_lo && (!a_pt || !b_pt)) {
            return Ok(ExitCmp::Ord(orient(Ordering::Less)));
        }
        if b_hi < a_lo || (b_hi == a_lo && (!a_pt || !b_pt)) {
            return Ok(ExitCmp::Ord(orient(Ordering::Greater)));
        }
        if a_pt && b_pt {
            return Ok(ExitCmp::Duplicate(a.id, b.id));
        }

        let wa = &a_hi - &a_lo;
        let wb = &b_hi - &b_lo;
        if !a_pt && (b_pt || wa >= wb) {
            a.exit_t.bisect_once()?;
        } else {
            b.exit_t.bisect_once()?;
        }
    }

    let axis = a.coord_axis();
    let (_, scale_a) = a.curve.axis_poly_and_scale(axis);
    let (_, scale_b) = b.curve.axis_poly_and_scale(axis);

    if a.exact_unscaled_coord.is_none() {
        let poly_a = a.curve.axis_poly_and_scale(axis).0.clone();
        a.exact_unscaled_coord = Some(materialize_poly_image_root(&mut a.exit_t, &poly_a)?);
    }
    if b.exact_unscaled_coord.is_none() {
        let poly_b = b.curve.axis_poly_and_scale(axis).0.clone();
        b.exact_unscaled_coord = Some(materialize_poly_image_root(&mut b.exit_t, &poly_b)?);
    }

    let root_a = a
        .exact_unscaled_coord
        .as_ref()
        .ok_or_else(|| Error::Render("missing materialized exit coordinate".into()))?;
    let root_b = b
        .exact_unscaled_coord
        .as_ref()
        .ok_or_else(|| Error::Render("missing materialized exit coordinate".into()))?;

    let (mut cmp_a, mut cmp_b) = match (root_a, root_b) {
        (RealRoot::Rational(ra), _) => {
            let scaled = scale_rat_pow2(ra, scale_a - scale_b);
            (RealRoot::Rational(scaled), root_b.clone())
        }
        (_, RealRoot::Rational(rb)) => {
            let scaled = scale_rat_pow2(rb, scale_b - scale_a);
            (root_a.clone(), RealRoot::Rational(scaled))
        }
        _ => {
            let common = scale_a.min(scale_b);
            (
                shift_root_pow2(root_a, scale_a.abs_diff(common))?,
                shift_root_pow2(root_b, scale_b.abs_diff(common))?,
            )
        }
    };

    match compare_roots(&mut cmp_a, &mut cmp_b)? {
        Ordering::Equal => Ok(ExitCmp::Duplicate(a.id, b.id)),
        other => Ok(ExitCmp::Ord(orient(other))),
    }
}

fn compare_two_exits(ia: usize, ib: usize, exits: &mut [ExitState]) -> Result<ExitCmp> {
    let side_ord = exits[ia].side.cmp(&exits[ib].side);
    if side_ord != Ordering::Equal {
        return Ok(ExitCmp::Ord(side_ord));
    }
    if ia < ib {
        let (left, right) = exits.split_at_mut(ib);
        compare_same_side_exits(&mut left[ia], &mut right[0])
    } else {
        let (left, right) = exits.split_at_mut(ia);
        compare_same_side_exits(&mut right[0], &mut left[ib])
    }
}

/// Strictly iterative bottom-up merge sort on exit indices (zero input-size recursion).
fn sort_exit_indices(
    indices: &mut [usize],
    exits: &mut [ExitState],
) -> Result<Option<(usize, usize)>> {
    let len = indices.len();
    if len <= 1 {
        return Ok(None);
    }
    let mut scratch = try_vec_with_capacity::<usize>(len)?;
    let mut width = 1usize;
    while width < len {
        let mut left = 0usize;
        while left < len {
            operation::checkpoint()?;
            let mid = left.saturating_add(width).min(len);
            let right = mid.saturating_add(width).min(len);
            scratch.clear();
            let mut idx_l = left;
            let mut idx_r = mid;
            while idx_l < mid && idx_r < right {
                match compare_two_exits(indices[idx_l], indices[idx_r], exits)? {
                    ExitCmp::Duplicate(edge_a, edge_b) => return Ok(Some((edge_a, edge_b))),
                    ExitCmp::Ord(Ordering::Less) => {
                        scratch.push(indices[idx_l]);
                        idx_l += 1;
                    }
                    ExitCmp::Ord(_) => {
                        scratch.push(indices[idx_r]);
                        idx_r += 1;
                    }
                }
            }
            scratch.extend_from_slice(&indices[idx_l..mid]);
            scratch.extend_from_slice(&indices[idx_r..right]);
            indices[left..right].copy_from_slice(&scratch);
            left = right;
        }
        width = width.saturating_mul(2);
    }
    Ok(None)
}

fn prepare_edges(edges: &[HalfEdgeInput]) -> Result<Vec<PreparedEdge>> {
    let mut prepared = try_vec_with_capacity(edges.len())?;
    for edge in edges {
        operation::checkpoint()?;
        let curve = ExactCurve::from_path_seg(edge.curve)?;
        if curve.is_constant() {
            return Err(Error::Render(
                format!(
                    "degenerate constant half-edge {} in rotation solver",
                    edge.id
                )
                .into(),
            ));
        }

        let mut t_vertex = edge.t_vertex.clone();
        let mut t_next = edge.t_next.clone();
        let cmp = compare_roots(&mut t_vertex, &mut t_next)?;
        let (dir_sign, mut t_lo, mut t_hi) = match (edge.dir, cmp) {
            (TravelDir::Forward, Ordering::Less) => (1i8, t_vertex, t_next),
            (TravelDir::Backward, Ordering::Greater) => (-1i8, t_next, t_vertex),
            _ => {
                return Err(Error::Render(
                    format!(
                        "half-edge {} has invalid event interval for travel direction",
                        edge.id
                    )
                    .into(),
                ));
            }
        };

        let witness_param = extract_interior_witness(&t_lo, &t_hi)?;
        let mono_x =
            certify_poly_monotone_on_open(&curve.px, &mut t_lo, &mut t_hi, &witness_param)?
                .ok_or_else(|| {
                    Error::Render(
                        format!("half-edge {} is not x-monotone on open interval", edge.id).into(),
                    )
                })?;
        let mono_y =
            certify_poly_monotone_on_open(&curve.py, &mut t_lo, &mut t_hi, &witness_param)?
                .ok_or_else(|| {
                    Error::Render(
                        format!("half-edge {} is not y-monotone on open interval", edge.id).into(),
                    )
                })?;

        let sx = mono_x * dir_sign;
        let sy = mono_y * dir_sign;
        if sx == 0 && sy == 0 {
            return Err(Error::Render(
                format!(
                    "half-edge {} has zero velocity across open interval",
                    edge.id
                )
                .into(),
            ));
        }

        let t_vertex_updated = match edge.dir {
            TravelDir::Forward => t_lo,
            TravelDir::Backward => t_hi,
        };
        let witness_pt = curve.eval_point(&witness_param);
        try_push(
            &mut prepared,
            PreparedEdge {
                id: edge.id,
                curve,
                t_vertex: t_vertex_updated,
                dir: edge.dir,
                sx,
                sy,
                witness_t: witness_param,
                witness_pt,
            },
        )?;
    }
    Ok(prepared)
}

fn tighten_vertex_rect(prepared: &mut [PreparedEdge]) -> Result<(BigRat, BigRat, BigRat, BigRat)> {
    let rep_idx = prepared
        .iter()
        .enumerate()
        .min_by_key(|(_, edge)| match &edge.t_vertex {
            RealRoot::Rational(_) => 0usize,
            RealRoot::Algebraic { poly, .. } => poly.degree().unwrap_or(10),
        })
        .map_or(0, |(idx, _)| idx);

    loop {
        operation::checkpoint()?;
        let (r_lo, r_hi) = prepared[rep_idx].t_vertex.bracket();
        let rv = prepared[rep_idx].curve.enclose_bracket(&r_lo, &r_hi);

        for (idx, pe) in prepared.iter().enumerate() {
            if idx == rep_idx {
                continue;
            }
            let (e_lo, e_hi) = pe.t_vertex.bracket();
            let ev = pe.curve.enclose_bracket(&e_lo, &e_hi);
            if rects_disjoint(&rv, &ev) {
                return Err(Error::Render(
                    format!("half-edge {} does not share the vertex point", pe.id).into(),
                ));
            }
        }

        if prepared
            .iter()
            .all(|pe| witness_outside_vertex_rect(pe, &rv))
        {
            return Ok(rv);
        }

        if matches!(prepared[rep_idx].t_vertex, RealRoot::Rational(_)) {
            return Err(Error::Render(
                "incident half-edge witness failed to separate from rational vertex".into(),
            ));
        }

        prepared[rep_idx].t_vertex.bisect_once()?;
        for (idx, pe) in prepared.iter_mut().enumerate() {
            if idx != rep_idx
                && !witness_outside_vertex_rect(pe, &rv)
                && matches!(pe.t_vertex, RealRoot::Algebraic { .. })
            {
                pe.t_vertex.bisect_once()?;
            }
        }
    }
}

fn find_entry_param(pe: &mut PreparedEdge, box_rect: &RationalBox) -> Result<BigRat> {
    match &pe.t_vertex {
        RealRoot::Rational(r) => {
            let (vx, vy) = pe.curve.eval_point(r);
            if !box_rect.strictly_contains_point(&vx, &vy) {
                return Err(Error::Render(
                    format!("half-edge {} vertex outside certified box", pe.id).into(),
                ));
            }
            Ok(r.clone())
        }
        RealRoot::Algebraic { .. } => loop {
            operation::checkpoint()?;
            if let RealRoot::Rational(r) = &pe.t_vertex {
                let (vx, vy) = pe.curve.eval_point(r);
                if !box_rect.strictly_contains_point(&vx, &vy) {
                    return Err(Error::Render(
                        format!("half-edge {} vertex outside certified box", pe.id).into(),
                    ));
                }
                return Ok(r.clone());
            }
            let (lo, hi) = pe.t_vertex.bracket();
            let ev = pe.curve.enclose_bracket(&lo, &hi);
            if box_rect.disjoint_from_rect(&ev) {
                return Err(Error::Render(
                    format!("half-edge {} enclosure disjoint from certified box", pe.id).into(),
                ));
            }
            let cand = match pe.dir {
                TravelDir::Forward => hi,
                TravelDir::Backward => lo,
            };
            let strictly_before_w = match pe.dir {
                TravelDir::Forward => cand < pe.witness_t,
                TravelDir::Backward => cand > pe.witness_t,
            };
            if strictly_before_w {
                let (cx, cy) = pe.curve.eval_point(&cand);
                if box_rect.strictly_contains_point(&cx, &cy) {
                    return Ok(cand);
                }
            }
            pe.t_vertex.bisect_once()?;
        },
    }
}

fn compute_edge_exit(mut pe: PreparedEdge, box_rect: &RationalBox) -> Result<ExitState> {
    let start_t = find_entry_param(&mut pe, box_rect)?;

    let (wx, wy) = &pe.witness_pt;
    let x_wall = match pe.sx.cmp(&0) {
        Ordering::Greater => Some(&box_rect.x_max),
        Ordering::Less => Some(&box_rect.x_min),
        Ordering::Equal => None,
    };
    let y_wall = match pe.sy.cmp(&0) {
        Ordering::Greater => Some(&box_rect.y_max),
        Ordering::Less => Some(&box_rect.y_min),
        Ordering::Equal => None,
    };

    let hits_x = x_wall.is_some_and(|xw| if pe.sx > 0 { wx >= xw } else { wx <= xw });
    let hits_y = y_wall.is_some_and(|yw| if pe.sy > 0 { wy >= yw } else { wy <= yw });

    let (side, hit_corner, exit_t) = match (hits_x, hits_y) {
        (true, false) => {
            let xw = x_wall.ok_or_else(|| Error::Render("missing x wall".into()))?;
            let tx = solve_monotone_wall_crossing(&pe.curve, Axis::X, xw, &start_t, &pe.witness_t)?;
            let side = if pe.sx > 0 {
                BoxSide::Right
            } else {
                BoxSide::Left
            };
            (side, false, tx)
        }
        (false, true) => {
            let yw = y_wall.ok_or_else(|| Error::Render("missing y wall".into()))?;
            let ty = solve_monotone_wall_crossing(&pe.curve, Axis::Y, yw, &start_t, &pe.witness_t)?;
            let side = if pe.sy > 0 {
                BoxSide::Top
            } else {
                BoxSide::Bottom
            };
            (side, false, ty)
        }
        (true, true) => {
            let xw = x_wall.ok_or_else(|| Error::Render("missing x wall".into()))?;
            let yw = y_wall.ok_or_else(|| Error::Render("missing y wall".into()))?;
            let mut tx =
                solve_monotone_wall_crossing(&pe.curve, Axis::X, xw, &start_t, &pe.witness_t)?;
            let mut ty =
                solve_monotone_wall_crossing(&pe.curve, Axis::Y, yw, &start_t, &pe.witness_t)?;
            let raw_cmp = compare_roots(&mut tx, &mut ty)?;
            let travel_cmp = match pe.dir {
                TravelDir::Forward => raw_cmp,
                TravelDir::Backward => raw_cmp.reverse(),
            };
            match travel_cmp {
                Ordering::Less => {
                    let side = if pe.sx > 0 {
                        BoxSide::Right
                    } else {
                        BoxSide::Left
                    };
                    (side, false, tx)
                }
                Ordering::Greater => {
                    let side = if pe.sy > 0 {
                        BoxSide::Top
                    } else {
                        BoxSide::Bottom
                    };
                    (side, false, ty)
                }
                Ordering::Equal => {
                    let side = match (pe.sx > 0, pe.sy > 0) {
                        (true, false) => BoxSide::Right,
                        (true, true) => BoxSide::Top,
                        (false, true) => BoxSide::Left,
                        (false, false) => BoxSide::Bottom,
                    };
                    (side, true, tx)
                }
            }
        }
        (false, false) => {
            return Err(Error::Render(
                "exterior witness failed to cross certified box boundary".into(),
            ));
        }
    };

    Ok(ExitState {
        id: pe.id,
        curve: pe.curve,
        side,
        hit_corner,
        sx: pe.sx,
        sy: pe.sy,
        exit_t,
        exact_unscaled_coord: None,
    })
}

/// Certify the exact strict CCW cyclic order of incident half-edges around a shared vertex.
pub(super) fn sort_vertex_half_edges(edges: &[HalfEdgeInput]) -> Result<RotationOutcome> {
    operation::checkpoint()?;
    if edges.is_empty() {
        return Ok(RotationOutcome::Ordered(Vec::new()));
    }

    let mut prepared = prepare_edges(edges)?;
    let rv = tighten_vertex_rect(&mut prepared)?;
    let box_rect = build_witness_box(&prepared, &rv);

    let mut exits = try_vec_with_capacity(prepared.len())?;
    for pe in prepared {
        operation::checkpoint()?;
        try_push(&mut exits, compute_edge_exit(pe, &box_rect)?)?;
    }

    let mut order = try_vec_with_capacity(exits.len())?;
    for idx in 0..exits.len() {
        order.push(idx);
    }
    if let Some((edge_a, edge_b)) = sort_exit_indices(&mut order, &mut exits)? {
        return Ok(RotationOutcome::DuplicateExit { edge_a, edge_b });
    }

    let mut ccw_ids = try_vec_with_capacity(order.len())?;
    for idx in order {
        ccw_ids.push(exits[idx].id);
    }
    Ok(RotationOutcome::Ordered(ccw_ids))
}
