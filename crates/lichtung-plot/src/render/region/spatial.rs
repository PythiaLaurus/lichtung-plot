use std::cmp::Ordering;

use kurbo::{PathSeg, Point};
use num_bigint::Sign;

use crate::operation;
use crate::Result;

use super::exact::{
    canonical_f64, point_bits_key, seg_end, seg_points, seg_start, try_push, try_vec_with_capacity,
    DyadicF64,
};

const LEAF_SIZE: usize = 8;

/// Conservative axis-aligned 2D bounding box in IEEE-754 `f64` coordinates.
/// May contain `±f64::INFINITY` for overflowed conservative bounds (never `NaN`).
#[derive(Clone, Copy, PartialEq)]
pub(super) struct BBox2D {
    pub(super) x_min: f64,
    pub(super) x_max: f64,
    pub(super) y_min: f64,
    pub(super) y_max: f64,
}

impl BBox2D {
    #[inline]
    pub(super) const fn new(x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> Self {
        Self {
            x_min,
            x_max,
            y_min,
            y_max,
        }
    }

    #[inline]
    pub(super) const fn empty() -> Self {
        Self {
            x_min: f64::INFINITY,
            x_max: f64::NEG_INFINITY,
            y_min: f64::INFINITY,
            y_max: f64::NEG_INFINITY,
        }
    }

    /// Exact Bernstein control-point bounding box of a finite `[0, 1]` Bézier segment.
    pub(super) fn from_path_seg(seg: PathSeg) -> Self {
        let (pts, count) = seg_points(seg);
        let mut x_min = pts[0].x;
        let mut x_max = pts[0].x;
        let mut y_min = pts[0].y;
        let mut y_max = pts[0].y;
        for &pt in &pts[1..count] {
            if pt.x < x_min {
                x_min = pt.x;
            }
            if pt.x > x_max {
                x_max = pt.x;
            }
            if pt.y < y_min {
                y_min = pt.y;
            }
            if pt.y > y_max {
                y_max = pt.y;
            }
        }
        Self {
            x_min,
            x_max,
            y_min,
            y_max,
        }
    }

    #[inline]
    pub(super) fn union(&self, other: &Self) -> Self {
        Self {
            x_min: self.x_min.min(other.x_min),
            x_max: self.x_max.max(other.x_max),
            y_min: self.y_min.min(other.y_min),
            y_max: self.y_max.max(other.y_max),
        }
    }

    #[inline]
    pub(super) fn intersect_supersets(&self, other: &Self) -> Self {
        let x_min = self.x_min.max(other.x_min);
        let x_max = self.x_max.min(other.x_max).max(x_min);
        let y_min = self.y_min.max(other.y_min);
        let y_max = self.y_max.min(other.y_max).max(y_min);
        Self {
            x_min,
            x_max,
            y_min,
            y_max,
        }
    }

    #[inline]
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        !(self.x_max < other.x_min
            || other.x_max < self.x_min
            || self.y_max < other.y_min
            || other.y_max < self.y_min)
    }

    #[inline]
    pub(super) fn contains_point_enclosure(&self, pt_x: (f64, f64), pt_y: (f64, f64)) -> bool {
        !(self.x_max < pt_x.0 || self.x_min > pt_x.1 || self.y_max < pt_y.0 || self.y_min > pt_y.1)
    }

    #[inline]
    pub(super) fn encloses_core(&self, core: &InnerCoreBox) -> bool {
        self.x_min <= core.x_min_hi
            && self.x_max >= core.x_max_lo
            && self.y_min <= core.y_min_hi
            && self.y_max >= core.y_max_lo
    }

    #[inline]
    pub(super) fn intersects_horiz_ray(&self, x_lo_ray: f64, y_lo: f64, y_hi: f64) -> bool {
        self.x_max >= x_lo_ray && self.y_max >= y_lo && self.y_min <= y_hi
    }

    #[inline]
    pub(super) fn intersects_vert_ray(&self, x_lo: f64, x_hi: f64, y_lo_ray: f64) -> bool {
        self.y_max >= y_lo_ray && self.x_max >= x_lo && self.x_min <= x_hi
    }

    #[inline]
    pub(super) fn intersects_y_band(&self, y_lo: f64, y_hi: f64) -> bool {
        self.y_max >= y_lo && self.y_min <= y_hi
    }
}

/// Guaranteed-occupied inward core bounds assembled exclusively from actual on-curve points.
#[derive(Clone, Copy)]
pub(super) struct InnerCoreBox {
    pub(super) x_min_hi: f64,
    pub(super) x_max_lo: f64,
    pub(super) y_min_hi: f64,
    pub(super) y_max_lo: f64,
}

impl InnerCoreBox {
    #[inline]
    pub(super) const fn empty() -> Self {
        Self {
            x_min_hi: f64::INFINITY,
            x_max_lo: f64::NEG_INFINITY,
            y_min_hi: f64::INFINITY,
            y_max_lo: f64::NEG_INFINITY,
        }
    }

    #[inline]
    pub(super) fn include_point_enclosure(&mut self, x: (f64, f64), y: (f64, f64)) {
        if x.1 < self.x_min_hi {
            self.x_min_hi = x.1;
        }
        if x.0 > self.x_max_lo {
            self.x_max_lo = x.0;
        }
        if y.1 < self.y_min_hi {
            self.y_min_hi = y.1;
        }
        if y.0 > self.y_max_lo {
            self.y_max_lo = y.0;
        }
    }

    #[inline]
    fn min_dx_lower(&self) -> f64 {
        conservative_lower_span(self.x_min_hi, self.x_max_lo)
    }

    #[inline]
    fn min_dy_lower(&self) -> f64 {
        conservative_lower_span(self.y_min_hi, self.y_max_lo)
    }
}

#[inline]
fn conservative_lower_span(lo_hi: f64, hi_lo: f64) -> f64 {
    if !lo_hi.is_finite() || !hi_lo.is_finite() || hi_lo <= lo_hi {
        return 0.0;
    }
    let diff = hi_lo - lo_hi;
    if diff.is_finite() {
        diff.next_down().max(0.0)
    } else {
        f64::MAX
    }
}

#[inline]
fn conservative_upper_span(lo: f64, hi: f64) -> f64 {
    if !lo.is_finite() || !hi.is_finite() {
        return f64::INFINITY;
    }
    if hi <= lo {
        return 0.0;
    }
    let diff = hi - lo;
    if diff.is_finite() {
        diff.next_up()
    } else {
        f64::INFINITY
    }
}

#[inline]
fn safe_midpoint(lo: f64, hi: f64) -> f64 {
    if lo.is_finite() && hi.is_finite() {
        f64::midpoint(lo, hi)
    } else if lo.is_finite() {
        lo
    } else if hi.is_finite() {
        hi
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
struct BvhNode {
    bbox: BBox2D,
    max_dx_upper: f64,
    max_dy_upper: f64,
    max_item_idx: usize,
    start_or_left: usize,
    count_or_right: usize,
    is_leaf: bool,
}

impl BvhNode {
    const fn placeholder() -> Self {
        Self {
            bbox: BBox2D::empty(),
            max_dx_upper: 0.0,
            max_dy_upper: 0.0,
            max_item_idx: 0,
            start_or_left: 0,
            count_or_right: 0,
            is_leaf: true,
        }
    }
}

struct BuildTask {
    node_idx: usize,
    start: usize,
    end: usize,
}

struct SliceBounds {
    bbox: BBox2D,
    max_span_x: f64,
    max_span_y: f64,
    max_item_idx: usize,
    split_x: bool,
}

fn summarize_bvh_slice(slice: &[(usize, BBox2D)]) -> SliceBounds {
    let mut bbox = BBox2D::empty();
    let mut max_span_x = 0.0_f64;
    let mut max_span_y = 0.0_f64;
    let mut max_item_idx = 0usize;
    let mut horiz_mid = (f64::INFINITY, f64::NEG_INFINITY);
    let mut vert_mid = (f64::INFINITY, f64::NEG_INFINITY);

    for &(id, item_box) in slice {
        bbox = bbox.union(&item_box);
        max_span_x = max_span_x.max(conservative_upper_span(item_box.x_min, item_box.x_max));
        max_span_y = max_span_y.max(conservative_upper_span(item_box.y_min, item_box.y_max));
        max_item_idx = max_item_idx.max(id);
        let cx = safe_midpoint(item_box.x_min, item_box.x_max);
        let cy = safe_midpoint(item_box.y_min, item_box.y_max);
        horiz_mid.0 = horiz_mid.0.min(cx);
        horiz_mid.1 = horiz_mid.1.max(cx);
        vert_mid.0 = vert_mid.0.min(cy);
        vert_mid.1 = vert_mid.1.max(cy);
    }

    let spread_x = conservative_upper_span(horiz_mid.0, horiz_mid.1);
    let spread_y = conservative_upper_span(vert_mid.0, vert_mid.1);
    let split_x = if spread_x.total_cmp(&spread_y) == Ordering::Equal {
        conservative_upper_span(bbox.x_min, bbox.x_max)
            >= conservative_upper_span(bbox.y_min, bbox.y_max)
    } else {
        spread_x > spread_y
    };

    SliceBounds {
        bbox,
        max_span_x,
        max_span_y,
        max_item_idx,
        split_x,
    }
}

/// Strictly iterative, flat-array 2D BVH over indexed `BBox2D` items (`0..N`).
#[derive(Clone)]
pub(super) struct Bvh2D {
    nodes: Vec<BvhNode>,
    entries: Vec<(usize, BBox2D)>,
}

impl Bvh2D {
    pub(super) fn build(boxes: &[BBox2D]) -> Result<Self> {
        operation::checkpoint()?;
        let n = boxes.len();
        if n == 0 {
            return Ok(Self {
                nodes: Vec::new(),
                entries: Vec::new(),
            });
        }

        let mut entries = try_vec_with_capacity(n)?;
        for (idx, &bbox) in boxes.iter().enumerate() {
            entries.push((idx, bbox));
        }
        let init_nodes = n.saturating_mul(2) / LEAF_SIZE + 5;
        let mut nodes = try_vec_with_capacity(init_nodes)?;
        try_push(&mut nodes, BvhNode::placeholder())?;

        let mut stack = try_vec_with_capacity::<BuildTask>(64)?;
        try_push(
            &mut stack,
            BuildTask {
                node_idx: 0,
                start: 0,
                end: n,
            },
        )?;

        while let Some(task) = stack.pop() {
            operation::checkpoint()?;
            let slice = &mut entries[task.start..task.end];
            let summary = summarize_bvh_slice(slice);
            let len = slice.len();
            if len <= LEAF_SIZE {
                nodes[task.node_idx] = BvhNode {
                    bbox: summary.bbox,
                    max_dx_upper: summary.max_span_x,
                    max_dy_upper: summary.max_span_y,
                    max_item_idx: summary.max_item_idx,
                    start_or_left: task.start,
                    count_or_right: len,
                    is_leaf: true,
                };
                continue;
            }

            let mid_rel = len / 2;
            if summary.split_x {
                slice.select_nth_unstable_by(mid_rel, |&(ia, ba), &(ib, bb)| {
                    safe_midpoint(ba.x_min, ba.x_max)
                        .total_cmp(&safe_midpoint(bb.x_min, bb.x_max))
                        .then_with(|| ba.x_min.total_cmp(&bb.x_min))
                        .then_with(|| ia.cmp(&ib))
                });
            } else {
                slice.select_nth_unstable_by(mid_rel, |&(ia, ba), &(ib, bb)| {
                    safe_midpoint(ba.y_min, ba.y_max)
                        .total_cmp(&safe_midpoint(bb.y_min, bb.y_max))
                        .then_with(|| ba.y_min.total_cmp(&bb.y_min))
                        .then_with(|| ia.cmp(&ib))
                });
            }

            let left_idx = nodes.len();
            let right_idx = left_idx + 1;
            try_push(&mut nodes, BvhNode::placeholder())?;
            try_push(&mut nodes, BvhNode::placeholder())?;

            nodes[task.node_idx] = BvhNode {
                bbox: summary.bbox,
                max_dx_upper: summary.max_span_x,
                max_dy_upper: summary.max_span_y,
                max_item_idx: summary.max_item_idx,
                start_or_left: left_idx,
                count_or_right: right_idx,
                is_leaf: false,
            };

            let mid = task.start + mid_rel;
            try_push(
                &mut stack,
                BuildTask {
                    node_idx: right_idx,
                    start: mid,
                    end: task.end,
                },
            )?;
            try_push(
                &mut stack,
                BuildTask {
                    node_idx: left_idx,
                    start: task.start,
                    end: mid,
                },
            )?;
        }

        Ok(Self { nodes, entries })
    }

    pub(super) fn query_overlap_greater<F>(
        &self,
        query_idx: usize,
        query_box: &BBox2D,
        stack: &mut Vec<usize>,
        mut on_hit: F,
    ) -> Result<()>
    where
        F: FnMut(usize) -> Result<()>,
    {
        if self.nodes.is_empty() {
            return Ok(());
        }
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if node.max_item_idx <= query_idx || !node.bbox.overlaps(query_box) {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if id > query_idx && item_box.overlaps(query_box) {
                        on_hit(id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }

    pub(super) fn query_point_enclosing_into(
        &self,
        pt_x: (f64, f64),
        pt_y: (f64, f64),
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if !node.bbox.contains_point_enclosure(pt_x, pt_y) {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if item_box.contains_point_enclosure(pt_x, pt_y) {
                        try_push(out, id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }

    pub(super) fn query_enclosing_core_into(
        &self,
        core: &InnerCoreBox,
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        let min_width = core.min_dx_lower();
        let min_height = core.min_dy_lower();
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if node.max_dx_upper < min_width
                || node.max_dy_upper < min_height
                || !node.bbox.encloses_core(core)
            {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if item_box.encloses_core(core) {
                        try_push(out, id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }

    pub(super) fn query_horiz_ray_into(
        &self,
        x_lo_ray: f64,
        y_band: (f64, f64),
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if !node.bbox.intersects_horiz_ray(x_lo_ray, y_band.0, y_band.1) {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if item_box.intersects_horiz_ray(x_lo_ray, y_band.0, y_band.1) {
                        try_push(out, id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }

    pub(super) fn query_vert_ray_into(
        &self,
        x_band: (f64, f64),
        y_lo_ray: f64,
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if !node.bbox.intersects_vert_ray(x_band.0, x_band.1, y_lo_ray) {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if item_box.intersects_vert_ray(x_band.0, x_band.1, y_lo_ray) {
                        try_push(out, id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }

    pub(super) fn query_y_band_into(
        &self,
        y_lo: f64,
        y_hi: f64,
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        stack.clear();
        try_push(stack, 0)?;
        while let Some(ni) = stack.pop() {
            operation::checkpoint()?;
            let node = self.nodes[ni];
            if !node.bbox.intersects_y_band(y_lo, y_hi) {
                continue;
            }
            if node.is_leaf {
                let slice =
                    &self.entries[node.start_or_left..node.start_or_left + node.count_or_right];
                for &(id, item_box) in slice {
                    if item_box.intersects_y_band(y_lo, y_hi) {
                        try_push(out, id)?;
                    }
                }
            } else {
                try_push(stack, node.count_or_right)?;
                try_push(stack, node.start_or_left)?;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Provable Bernstein box + convex-hull SAT broad-phase
// ---------------------------------------------------------------------------

enum PairBroadPhase {
    Apart,
    EndpointsOnly,
    Resolve,
}

fn orient2d_exact_sign(a: Point, b: Point, p: Point) -> i8 {
    let dx1 = b.x - a.x;
    let dy2 = p.y - a.y;
    let dy1 = b.y - a.y;
    let dx2 = p.x - a.x;
    let det_l = dx1 * dy2;
    let det_r = dy1 * dx2;
    let det = det_l - det_r;
    let det_sum = det_l.abs() + det_r.abs();
    if det_sum.is_finite() {
        let err = 8.0 * f64::EPSILON * det_sum + 16.0 * f64::MIN_POSITIVE;
        if det > err {
            return 1;
        }
        if det < -err {
            return -1;
        }
    }

    let (Some(xa), Some(xb), Some(xp)) = (
        DyadicF64::from_f64(a.x),
        DyadicF64::from_f64(b.x),
        DyadicF64::from_f64(p.x),
    ) else {
        return 0;
    };
    let (Some(ya), Some(yb), Some(yp)) = (
        DyadicF64::from_f64(a.y),
        DyadicF64::from_f64(b.y),
        DyadicF64::from_f64(p.y),
    ) else {
        return 0;
    };
    let ex = [xa, xb, xp]
        .iter()
        .filter(|d| d.mantissa != 0)
        .map(|d| d.exp)
        .min()
        .unwrap_or(0);
    let ey = [ya, yb, yp]
        .iter()
        .filter(|d| d.mantissa != 0)
        .map(|d| d.exp)
        .min()
        .unwrap_or(0);

    let ix1 = xb.to_scaled_bigint(ex) - xa.to_scaled_bigint(ex);
    let iy2 = yp.to_scaled_bigint(ey) - ya.to_scaled_bigint(ey);
    let iy1 = yb.to_scaled_bigint(ey) - ya.to_scaled_bigint(ey);
    let ix2 = xp.to_scaled_bigint(ex) - xa.to_scaled_bigint(ex);
    match (ix1 * iy2 - iy1 * ix2).sign() {
        Sign::Plus => 1,
        Sign::Minus => -1,
        Sign::NoSign => 0,
    }
}

fn check_sat_axes(src: &[Point], pts_p: &[Point], pts_q: &[Point], found_ep: &mut bool) -> bool {
    for i in 0..src.len() {
        for j in (i + 1)..src.len() {
            let a = src[i];
            let b = src[j];
            if point_bits_key(a) == point_bits_key(b) {
                continue;
            }
            let (mut p_neg, mut p_zero, mut p_pos) = (false, false, false);
            for &pt in pts_p {
                match orient2d_exact_sign(a, b, pt) {
                    -1 => p_neg = true,
                    0 => p_zero = true,
                    _ => p_pos = true,
                }
                if p_neg && p_pos {
                    break;
                }
            }
            if p_neg && p_pos {
                continue;
            }

            let (mut q_neg, mut q_zero, mut q_pos) = (false, false, false);
            for &pt in pts_q {
                match orient2d_exact_sign(a, b, pt) {
                    -1 => q_neg = true,
                    0 => q_zero = true,
                    _ => q_pos = true,
                }
                if q_neg && q_pos {
                    break;
                }
            }
            if q_neg && q_pos {
                continue;
            }

            if !p_pos && !q_neg {
                if (p_neg && !p_zero) || (q_pos && !q_zero) {
                    return true;
                }
                if p_neg && q_pos {
                    *found_ep = true;
                }
            }
            if !p_neg && !q_pos {
                if (p_pos && !p_zero) || (q_neg && !q_zero) {
                    return true;
                }
                if p_pos && q_neg {
                    *found_ep = true;
                }
            }
        }
    }
    false
}

fn classify_pair_broadphase(
    box_p: &BBox2D,
    seg_p: PathSeg,
    box_q: &BBox2D,
    seg_q: PathSeg,
) -> PairBroadPhase {
    if !box_p.overlaps(box_q) {
        return PairBroadPhase::Apart;
    }

    let eq_f64 = |a: f64, b: f64| canonical_f64(a).to_bits() == canonical_f64(b).to_bits();
    let x_touch_only = (eq_f64(box_p.x_max, box_q.x_min) || eq_f64(box_q.x_max, box_p.x_min))
        && box_p.x_min < box_p.x_max
        && box_q.x_min < box_q.x_max;
    let y_touch_only = (eq_f64(box_p.y_max, box_q.y_min) || eq_f64(box_q.y_max, box_p.y_min))
        && box_p.y_min < box_p.y_max
        && box_q.y_min < box_q.y_max;
    if x_touch_only || y_touch_only {
        return PairBroadPhase::EndpointsOnly;
    }

    let (first_pts, first_len) = seg_points(seg_p);
    let (second_pts, second_len) = seg_points(seg_q);
    let pts_p = &first_pts[..first_len];
    let pts_q = &second_pts[..second_len];

    let mut found_endpoints = false;
    if check_sat_axes(pts_p, pts_p, pts_q, &mut found_endpoints)
        || check_sat_axes(pts_q, pts_p, pts_q, &mut found_endpoints)
    {
        return PairBroadPhase::Apart;
    }
    if found_endpoints {
        PairBroadPhase::EndpointsOnly
    } else {
        PairBroadPhase::Resolve
    }
}

pub(super) fn exact_endpoint_matches(seg_p: PathSeg, seg_q: PathSeg) -> ([(bool, bool); 4], usize) {
    let p_ends = [(false, seg_start(seg_p)), (true, seg_end(seg_p))];
    let q_ends = [(false, seg_start(seg_q)), (true, seg_end(seg_q))];
    let mut out = [(false, false); 4];
    let mut len = 0usize;
    for &(pe, pp) in &p_ends {
        for &(qe, qp) in &q_ends {
            if point_bits_key(pp) == point_bits_key(qp) {
                out[len] = (pe, qe);
                len += 1;
            }
        }
    }
    (out, len)
}

pub(super) struct BroadPhasePairs {
    pub(super) endpoint_pairs: Vec<(usize, usize)>,
    pub(super) resolve_pairs: Vec<(usize, usize)>,
}

pub(super) fn bvh_broadphase_pairs(segs: &[PathSeg], boxes: &[BBox2D]) -> Result<BroadPhasePairs> {
    let bvh = Bvh2D::build(boxes)?;
    let mut endpoint_pairs = Vec::new();
    let mut resolve_pairs = Vec::new();
    let mut stack = try_vec_with_capacity::<usize>(64)?;

    for (i, box_i) in boxes.iter().enumerate() {
        bvh.query_overlap_greater(i, box_i, &mut stack, |j| {
            match classify_pair_broadphase(box_i, segs[i], &boxes[j], segs[j]) {
                PairBroadPhase::Apart => {}
                PairBroadPhase::EndpointsOnly => try_push(&mut endpoint_pairs, (i, j))?,
                PairBroadPhase::Resolve => try_push(&mut resolve_pairs, (i, j))?,
            }
            Ok(())
        })?;
    }

    endpoint_pairs.sort_unstable();
    resolve_pairs.sort_unstable();
    Ok(BroadPhasePairs {
        endpoint_pairs,
        resolve_pairs,
    })
}
