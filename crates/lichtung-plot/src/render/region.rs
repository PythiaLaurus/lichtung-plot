//! Exact planar Bézier region boolean kernel (`union_i (shape_i AND clips_i...)`).
//!
//! Evaluates per-component `NonZero` and `EvenOdd` fill rules, implicitly closes
//! open subpaths under fill semantics, preserves true `Line`, `QuadBez`, and
//! `CubicBez` curves and holes without polyline flattening, and certifies
//! post-rounding `f64` orientation, `{0, 1}` winding, and face-nesting topology
//! before returning.

mod arrange;
mod curve_ops;
mod exact;
mod extract;
mod reconstruct;
mod roots;
mod rotation;
mod spatial;
mod verify;

use kurbo::{BezPath, PathEl, Point, Shape};

use crate::operation;
use crate::style::FillRule;
use crate::{Error, Result};

use self::arrange::{build_arrangement, ComponentId};
use self::exact::{try_vec_fill, try_vec_with_capacity};
use self::extract::{extract_disjoint_regions, extract_region_boundary};
use self::reconstruct::reconstruct_verified_bez_path;

/// One geometric input component interpreted under its own fill rule.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RegionComponent<'a> {
    pub(crate) path: &'a BezPath,
    pub(crate) fill_rule: FillRule,
}

/// One boolean target term: `shape AND clip_0 AND clip_1 AND ...`, referencing indices
/// into the `components` slice passed to [`union_clipped_regions`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct RegionTarget<'a> {
    pub(crate) shape: usize,
    pub(crate) clips: &'a [usize],
}

fn validate_path_finite(comp_idx: usize, path: &BezPath) -> Result<()> {
    let check_pt = |el_idx: usize, pt: Point| -> Result<()> {
        if !pt.x.is_finite() || !pt.y.is_finite() {
            return Err(Error::Render(
                format!(
                    "component {comp_idx} element {el_idx} has non-finite point ({}, {})",
                    pt.x, pt.y
                )
                .into(),
            ));
        }
        Ok(())
    };
    let mut has_current = false;
    for (el_idx, el) in path.elements().iter().enumerate() {
        operation::checkpoint()?;
        match *el {
            PathEl::MoveTo(pt) => {
                check_pt(el_idx, pt)?;
                has_current = true;
            }
            PathEl::LineTo(pt) => {
                check_pt(el_idx, pt)?;
                if !has_current {
                    return Err(Error::Render(
                        format!("component {comp_idx} element {el_idx}: LineTo before MoveTo")
                            .into(),
                    ));
                }
            }
            PathEl::QuadTo(p1, p2) => {
                check_pt(el_idx, p1)?;
                check_pt(el_idx, p2)?;
                if !has_current {
                    return Err(Error::Render(
                        format!("component {comp_idx} element {el_idx}: QuadTo before MoveTo")
                            .into(),
                    ));
                }
            }
            PathEl::CurveTo(p1, p2, p3) => {
                check_pt(el_idx, p1)?;
                check_pt(el_idx, p2)?;
                check_pt(el_idx, p3)?;
                if !has_current {
                    return Err(Error::Render(
                        format!("component {comp_idx} element {el_idx}: CurveTo before MoveTo")
                            .into(),
                    ));
                }
            }
            PathEl::ClosePath => {}
        }
    }
    Ok(())
}

/// Compute the exact union across `targets` of each target's `shape` intersected with all
/// of its `clips`, where every component is interpreted under its own [`FillRule`].
///
/// - Open subpaths are implicitly closed under fill semantics.
/// - Empty shapes and empty results return `Ok(BezPath::new())`.
/// - All component indices and input coordinates are validated.
/// - Post-rounding `f64` topology verification (orientation, `{left = 1, right = 0}` winding,
///   vertex cyclic order, contact/lens integrity, and face-nesting isomorphism) is always
///   enforced and returns `Err` on fatal `f64` representation degradation.
pub(crate) fn union_clipped_regions(
    components: &[RegionComponent<'_>],
    targets: &[RegionTarget<'_>],
) -> Result<BezPath> {
    operation::check()?;

    let comp_count = components.len();
    for (target_idx, target) in targets.iter().enumerate() {
        operation::checkpoint()?;
        if target.shape >= comp_count {
            return Err(Error::Render(
                format!(
                    "region target {target_idx} shape index {} out of bounds for {comp_count} components",
                    target.shape
                )
                .into(),
            ));
        }
        for &clip_idx in target.clips {
            operation::checkpoint()?;
            if clip_idx >= comp_count {
                return Err(Error::Render(
                    format!(
                        "region target {target_idx} clip index {clip_idx} out of bounds for {comp_count} components"
                    )
                    .into(),
                ));
            }
        }
    }

    if components.is_empty() || targets.is_empty() {
        for (comp_idx, comp) in components.iter().enumerate() {
            validate_path_finite(comp_idx, comp.path)?;
        }
        return Ok(BezPath::new());
    }

    // Compact only components referenced by at least one target in deterministic original order.
    let mut used = try_vec_fill(false, comp_count)?;
    for target in targets {
        operation::checkpoint()?;
        used[target.shape] = true;
        for &clip_idx in target.clips {
            operation::checkpoint()?;
            used[clip_idx] = true;
        }
    }

    let used_count = used.iter().filter(|&&flag| flag).count();
    let mut remap = try_vec_fill(usize::MAX, comp_count)?;
    let mut comp_paths = try_vec_with_capacity(used_count)?;
    let mut fill_rules = try_vec_with_capacity(used_count)?;
    for (orig_idx, comp) in components.iter().enumerate() {
        operation::checkpoint()?;
        if !used[orig_idx] {
            // Validate unused components once; used components are validated in a single
            // ingestion pass inside `build_arrangement`.
            validate_path_finite(orig_idx, comp.path)?;
            continue;
        }
        let dense = comp_paths.len();
        let dense_u32 = u32::try_from(dense)
            .map_err(|_| Error::Render(format!("component index {dense} overflows u32").into()))?;
        remap[orig_idx] = dense;
        comp_paths.push((ComponentId(dense_u32), orig_idx, comp.path));
        fill_rules.push(comp.fill_rule);
    }

    let mut remapped_clips = try_vec_with_capacity::<Vec<usize>>(targets.len())?;
    for target in targets {
        operation::checkpoint()?;
        let mut clips = try_vec_with_capacity(target.clips.len())?;
        for &clip_idx in target.clips {
            operation::checkpoint()?;
            clips.push(remap[clip_idx]);
        }
        remapped_clips.push(clips);
    }

    let mut target_pairs = try_vec_with_capacity::<(usize, &[usize])>(targets.len())?;
    for (target, clips) in targets.iter().zip(remapped_clips.iter()) {
        operation::checkpoint()?;
        target_pairs.push((remap[target.shape], clips.as_slice()));
    }

    let arrangement = build_arrangement(&comp_paths)?;
    let boundary_loops = extract_region_boundary(&arrangement, &fill_rules, &target_pairs)?;
    reconstruct_verified_bez_path(&arrangement, &boundary_loops, false)
}

/// One mutually exclusive region extracted from an exact planar arrangement.
#[derive(Debug, Clone)]
#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
pub(crate) struct DisjointRegion {
    /// Sorted indices into the input `components` slice that contain this region.
    pub(crate) members: Vec<usize>,
    /// Verified closed boundary contours (exterior rings and holes) of this region.
    pub(crate) path: BezPath,
    /// Exact unsigned planar area of `path`.
    pub(crate) area: f64,
}

/// Decompose `components` into all non-empty mutually exclusive regions
/// `(∩_{i ∈ S} C_i) \ (∪_{j ∉ S} C_j)` using the exact arrangement and winding
/// kernel. Empty components are skipped without losing index identity.
#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
pub(crate) fn decompose_disjoint_regions(
    components: &[RegionComponent<'_>],
) -> Result<Vec<DisjointRegion>> {
    operation::check()?;
    let mut comp_paths = Vec::new();
    let mut fill_rules = Vec::new();
    let mut original_index = Vec::new();
    for (idx, comp) in components.iter().enumerate() {
        operation::checkpoint()?;
        validate_path_finite(idx, comp.path)?;
        if comp.path.elements().is_empty() {
            continue;
        }
        let local_id = u32::try_from(comp_paths.len())
            .map_err(|_| Error::Render("too many region components".into()))?;
        comp_paths.push((ComponentId(local_id), comp_paths.len(), comp.path));
        fill_rules.push(comp.fill_rule);
        original_index.push(idx);
    }
    if comp_paths.is_empty() {
        return Ok(Vec::new());
    }

    let arrangement = build_arrangement(&comp_paths)?;
    let raw_regions = extract_disjoint_regions(&arrangement, &fill_rules)?;
    let mut regions = Vec::with_capacity(raw_regions.len());
    for (local_members, loops) in raw_regions {
        operation::checkpoint()?;
        let path = reconstruct_verified_bez_path(&arrangement, &loops, false)?;
        let area = path.area().abs();
        if !area.is_finite() {
            return Err(Error::Data(
                "disjoint region area overflowed finite f64 range".into(),
            ));
        }
        let mut members: Vec<usize> = local_members
            .into_iter()
            .map(|local| original_index[local])
            .collect();
        members.sort_unstable();
        regions.push(DisjointRegion {
            members,
            path,
            area,
        });
    }
    regions.sort_by(|a, b| a.members.cmp(&b.members));
    Ok(regions)
}

/// Certified analytic ellipse descriptor for disjoint-region evaluation.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
pub(crate) struct AnalyticEllipse {
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    pub(crate) rx: f64,
    pub(crate) ry: f64,
    pub(crate) rotation_deg: f64,
}

#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
impl AnalyticEllipse {
    /// Exact analytic area `π · rx · ry`.
    #[must_use]
    pub(crate) fn exact_area(self) -> f64 {
        std::f64::consts::PI * self.rx * self.ry
    }

    /// Axis-aligned bounding box `(min_x, min_y, max_x, max_y)` of the rotated ellipse.
    #[must_use]
    pub(crate) fn bbox(self) -> (f64, f64, f64, f64) {
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let half_w = (self.rx * c).hypot(self.ry * s);
        let half_h = (self.rx * s).hypot(self.ry * c);
        (
            self.cx - half_w,
            self.cy - half_h,
            self.cx + half_w,
            self.cy + half_h,
        )
    }

    /// Exact inscribed `n`-gon (`P_in(n) ⊂ E`) as a closed `BezPath`.
    pub(crate) fn inscribed_polygon(self, n: usize) -> BezPath {
        let (sin_t, cos_t) = self.rotation_deg.to_radians().sin_cos();
        let mut path = BezPath::new();
        #[expect(clippy::cast_precision_loss, reason = "bounded polygon vertex count")]
        let step = std::f64::consts::TAU / (n as f64);
        for k in 0..n {
            #[expect(clippy::cast_precision_loss, reason = "bounded polygon vertex count")]
            let phi = (k as f64) * step;
            let (sin_p, cos_p) = phi.sin_cos();
            let lx = self.rx * cos_p;
            let ly = self.ry * sin_p;
            let x = self.cx + lx * cos_t - ly * sin_t;
            let y = self.cy + lx * sin_t + ly * cos_t;
            if k == 0 {
                path.move_to((x, y));
            } else {
                path.line_to((x, y));
            }
        }
        path.close_path();
        path
    }

    /// Smooth 4-cubic-arc `BezPath` for visual boundary rendering.
    pub(crate) fn to_bez_path(self) -> BezPath {
        let mut cmds = Vec::with_capacity(6);
        crate::elements::path::append_analytic_ellipse(
            &mut cmds,
            self.cx,
            self.cy,
            self.rx,
            self.ry,
            self.rotation_deg,
        );
        let mut path = BezPath::new();
        for cmd in cmds {
            match cmd {
                crate::elements::PathCommand::MoveTo(x, y) => path.move_to((x, y)),
                crate::elements::PathCommand::CubicTo(x1, y1, x2, y2, x, y) => {
                    path.curve_to((x1, y1), (x2, y2), (x, y));
                }
                crate::elements::PathCommand::Close => path.close_path(),
                _ => {}
            }
        }
        path
    }
}

/// Certified disjoint-region evaluation result for analytic ellipses.
#[derive(Debug, Clone)]
#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
pub(crate) struct CertifiedEllipseDecomposition {
    pub(crate) regions: Vec<DisjointRegion>,
    /// Certified rigorous upper bound on the relative share error `|A_i/ΣA - Â_i/ΣÂ|`
    /// across every exclusive region (combining inscribed/circumscribed discretization
    /// gap and floating-point rounding margin).
    pub(crate) share_error_bound: f64,
}

/// Decompose analytic ellipses into mutually exclusive regions with a mathematically
/// certified share-error upper bound `<= max_share_error`.
///
/// - For pairwise-disjoint ellipses (non-overlapping bounding boxes), exact analytic
///   areas `π·rx·ry` are used directly with zero discretization gap.
/// - For overlapping ellipses, inscribed `n`-gons (`P_in(n) ⊂ E`) are refined
///   adaptively (`n ∈ {64, 128, 256, 512, 1024}`) while bounding the symmetric
///   difference `Area(E \ P_in(n)) = rx·ry·(π - (n/2)·sin(2π/n))` plus floating-point
///   vertex-rounding perimeter error. Rejects when geometric scale or precision makes
///   the error bound uncertifiable.
#[allow(dead_code, reason = "consumed by Euler disjoint-region decomposition")]
#[expect(
    clippy::too_many_lines,
    reason = "single certified decomposition with disjoint fast path and adaptive inscribed n-gon refinement"
)]
pub(crate) fn decompose_certified_ellipses(
    ellipses: &[Option<AnalyticEllipse>],
    max_share_error: f64,
) -> Result<CertifiedEllipseDecomposition> {
    const CANDIDATE_N: [usize; 5] = [64, 128, 256, 512, 1024];
    const MAX_TOTAL_VERTICES: usize = 8192;
    operation::check()?;
    let active: Vec<(usize, AnalyticEllipse)> = ellipses
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.map(|el| (i, el)))
        .collect();
    if active.is_empty() {
        return Ok(CertifiedEllipseDecomposition {
            regions: Vec::new(),
            share_error_bound: 0.0,
        });
    }

    // Validate scale and compute floating-point rounding area margin per ellipse.
    let mut round_margin = 0.0_f64;
    let mut exact_area_sum = 0.0_f64;
    for &(_, el) in &active {
        let area = el.exact_area();
        if !area.is_finite() || area <= 0.0 {
            return Err(Error::Data(
                "analytic ellipse area overflowed or underflowed finite f64 range".into(),
            ));
        }
        let max_axis = el.rx.max(el.ry);
        let coord_scale = el.cx.abs().max(el.cy.abs()) + max_axis;
        // Vertex rounding shift <= 2 * eps * coord_scale over perimeter <= 2*pi*max_axis.
        let perim_err = 4.0 * std::f64::consts::PI * f64::EPSILON * coord_scale * max_axis;
        let area_err = 64.0 * f64::EPSILON * area;
        round_margin += perim_err + area_err;
        exact_area_sum += area;
        if !round_margin.is_finite() || !exact_area_sum.is_finite() {
            return Err(Error::Data(
                "analytic ellipse geometric scale is too large to certify area precision".into(),
            ));
        }
    }

    // Fast exact path: check if all active ellipses are pairwise disjoint via exact bbox separation.
    let bboxes: Vec<(f64, f64, f64, f64)> = active.iter().map(|&(_, e)| e.bbox()).collect();
    let mut pairwise_disjoint = true;
    'outer: for i in 0..bboxes.len() {
        let (ax0, ay0, ax1, ay1) = bboxes[i];
        for &(bx0, by0, bx1, by1) in bboxes.iter().skip(i + 1) {
            if ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1 {
                pairwise_disjoint = false;
                break 'outer;
            }
        }
    }

    if pairwise_disjoint {
        let share_bound = if exact_area_sum > 2.0 * round_margin {
            (2.0 * round_margin) / (exact_area_sum - round_margin)
        } else {
            f64::INFINITY
        };
        if !share_bound.is_finite() || share_bound > max_share_error {
            return Err(Error::Data(
                format!(
                    "analytic ellipse geometric scale prevents certifying share error <= {max_share_error:.3e} (bound {share_bound:.3e})"
                )
                .into(),
            ));
        }
        let regions = active
            .into_iter()
            .map(|(orig_idx, el)| DisjointRegion {
                members: vec![orig_idx],
                path: el.to_bez_path(),
                area: el.exact_area(),
            })
            .collect();
        return Ok(CertifiedEllipseDecomposition {
            regions,
            share_error_bound: share_bound,
        });
    }

    // Adaptive inscribed n-gon refinement with certified symmetric-difference area bound.
    // Total polygon vertices across all sets are capped to prevent unbounded allocation.
    let mut chosen_n = None;
    for &n in &CANDIDATE_N {
        if n.saturating_mul(active.len()) > MAX_TOTAL_VERTICES && n > CANDIDATE_N[0] {
            break;
        }
        #[expect(clippy::cast_precision_loss, reason = "bounded polygon vertex count")]
        let nf = n as f64;
        // Exact area gap of inscribed n-gon vs true ellipse: rx*ry*(pi - (n/2)*sin(2*pi/n)).
        let gap_factor = std::f64::consts::PI - 0.5 * nf * (std::f64::consts::TAU / nf).sin();
        let geom_gap = (exact_area_sum / std::f64::consts::PI) * gap_factor;
        let delta = geom_gap + round_margin;
        // Conservative lower bound on union area is the largest single inscribed ellipse area.
        let min_union = active
            .iter()
            .map(|&(_, e)| e.exact_area() - (e.rx * e.ry) * gap_factor)
            .fold(0.0_f64, f64::max);
        if min_union > 2.0 * delta && (2.0 * delta) / (min_union - delta) <= max_share_error {
            chosen_n = Some((n, delta));
            break;
        }
        chosen_n = Some((n, delta));
    }

    let (n, delta) = chosen_n.expect("non-empty candidate n");
    let poly_paths: Vec<BezPath> = active
        .iter()
        .map(|&(_, el)| el.inscribed_polygon(n))
        .collect();
    let comps: Vec<RegionComponent<'_>> = poly_paths
        .iter()
        .map(|p| RegionComponent {
            path: p,
            fill_rule: FillRule::NonZero,
        })
        .collect();

    let mut regions = decompose_disjoint_regions(&comps)?;
    let mut total_area = 0.0_f64;
    for reg in &mut regions {
        total_area += reg.area;
        reg.members = reg.members.iter().map(|&local| active[local].0).collect();
        reg.members.sort_unstable();
    }
    regions.sort_by(|a, b| a.members.cmp(&b.members));

    let share_bound = if total_area > 2.0 * delta {
        (2.0 * delta) / (total_area - delta)
    } else {
        f64::INFINITY
    };
    if !share_bound.is_finite() || share_bound > max_share_error {
        return Err(Error::Data(
            format!(
                "cannot certify analytic ellipse intersection share error <= {max_share_error:.3e} (certified bound {share_bound:.3e} at n={n}; geometry scale or overlap is too extreme)"
            )
            .into(),
        ));
    }

    Ok(CertifiedEllipseDecomposition {
        regions,
        share_error_bound: share_bound,
    })
}

/// Retain separate nonzero paints, but split them at the same exact
/// intersections before a nonlinear map. Otherwise independent Hermite
/// subdivisions can turn a shared edge into a sequence of narrow lenses.
pub(crate) fn align_paints(paths: &mut [&mut BezPath]) -> Result<()> {
    if paths.len() < 2 {
        return Ok(());
    }
    let mut inputs = try_vec_with_capacity(paths.len())?;
    for (i, path) in paths.iter().enumerate() {
        operation::check()?;
        let id = u32::try_from(i).map_err(|_| Error::Render("too many SVG paints".into()))?;
        inputs.push((ComponentId(id), i, &**path));
    }
    let arr = build_arrangement(&inputs)?;
    let mut touched = try_vec_fill(false, paths.len())?;
    for vertex in &arr.vertices {
        operation::check()?;
        if vertex.outgoing_ccw.len() > 2 {
            for id in &vertex.outgoing_ccw {
                for edge in &arr.edges[id.edge().0 as usize].contributions {
                    touched[edge.component.0 as usize] = true;
                }
            }
        }
    }
    let rules = try_vec_fill(FillRule::NonZero, paths.len())?;
    for (i, path) in paths.iter_mut().enumerate() {
        if !touched[i] {
            continue;
        }
        let loops = extract_region_boundary(&arr, &rules, &[(i, &[])])?;
        **path = reconstruct_verified_bez_path(&arr, &loops, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use kurbo::{BezPath, PathEl, Point, Shape};

    use super::{union_clipped_regions, RegionComponent, RegionTarget};
    use crate::operation::{self, CancelToken, OperationOptions};
    use crate::style::FillRule;
    use crate::{Error, Result};

    fn rect_ccw(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        p
    }

    fn rect_cw(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x0, y1));
        p.line_to((x1, y1));
        p.line_to((x1, y0));
        p.close_path();
        p
    }

    fn append_path(dst: &mut BezPath, src: &BezPath) {
        for &el in src.elements() {
            dst.push(el);
        }
    }

    fn count_subpaths(path: &BezPath) -> usize {
        path.elements()
            .iter()
            .filter(|el| matches!(el, PathEl::MoveTo(_)))
            .count()
    }

    #[test]
    fn mixed_fill_rules_holed_clip_and_curved_preservation() {
        // EvenOdd O-ring [0,10]^2 with same-winding [3,7]^2 hole + CW NonZero bar [4,6]x[0,10]
        // intersected with a curved quadratic NonZero clip having an opposite-winding inner hole.
        let mut o_ring = rect_ccw(0.0, 0.0, 10.0, 10.0);
        append_path(&mut o_ring, &rect_ccw(3.0, 3.0, 7.0, 7.0));
        let bar = rect_cw(4.0, 0.0, 6.0, 10.0);

        let mut curved_clip = BezPath::new();
        curved_clip.move_to((1.0, 1.0));
        curved_clip.quad_to((5.0, -0.5), (9.0, 1.0));
        curved_clip.line_to((9.0, 9.0));
        curved_clip.line_to((1.0, 9.0));
        curved_clip.close_path();
        append_path(&mut curved_clip, &rect_cw(4.5, 4.0, 5.5, 6.0));

        let out = union_clipped_regions(
            &[
                RegionComponent {
                    path: &o_ring,
                    fill_rule: FillRule::EvenOdd,
                },
                RegionComponent {
                    path: &bar,
                    fill_rule: FillRule::NonZero,
                },
                RegionComponent {
                    path: &curved_clip,
                    fill_rule: FillRule::NonZero,
                },
            ],
            &[
                RegionTarget {
                    shape: 0,
                    clips: &[2],
                },
                RegionTarget {
                    shape: 1,
                    clips: &[2],
                },
            ],
        )
        .unwrap();

        assert!(
            out.elements()
                .iter()
                .any(|el| matches!(el, PathEl::QuadTo(_, _))),
            "curved clip boundary must stay quadratic without flattening"
        );
        // 1 outer contour + 3 holes ([3,4]x[3,7], [6,7]x[3,7], and clip hole [4.5,5.5]x[4,6]).
        assert_eq!(count_subpaths(&out), 4);
        assert_eq!(out.winding(Point::new(2.0, 5.0)), 1);
        assert_eq!(out.winding(Point::new(5.0, 2.0)), 1);
        assert_eq!(out.winding(Point::new(3.5, 5.0)), 0);
        assert_eq!(out.winding(Point::new(6.5, 5.0)), 0);
        assert_eq!(out.winding(Point::new(5.0, 5.0)), 0);
        // Parabolic bump on y in [0.25, 1.0] adds integral_1^9 (1 - y(x)) dx = 4.0 above y = 1.
        assert!((out.area() - 58.0).abs() < 1e-10, "area={}", out.area());
    }

    #[test]
    fn rejects_orientation_inversion_under_f64_rounding() {
        let ulp = f64::EPSILON;
        let y_at = |n: f64| 1.5 + n * ulp;
        let halfplane = |a: f64, b: f64, top: f64| {
            let mut p = BezPath::new();
            p.move_to((a, y_at(if a < -0.9 { -1.0 } else { 0.0 })));
            p.line_to((b, y_at(2.0)));
            p.line_to((b, y_at(top)));
            p.line_to((a, y_at(top)));
            p.close_path();
            p
        };

        let p0 = halfplane(-0.75, 5.25, 5.0);
        let p1 = halfplane(-1.0, 2.75, 5.0);
        let p2 = halfplane(-0.5, 3.5, -4.0);

        let err = union_clipped_regions(
            &[
                RegionComponent {
                    path: &p0,
                    fill_rule: FillRule::NonZero,
                },
                RegionComponent {
                    path: &p1,
                    fill_rule: FillRule::NonZero,
                },
                RegionComponent {
                    path: &p2,
                    fill_rule: FillRule::NonZero,
                },
            ],
            &[RegionTarget {
                shape: 0,
                clips: &[1, 2],
            }],
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("orientation") || msg.contains("winding"),
            "expected orientation/winding rejection, got: {msg}"
        );
    }

    fn rotated_island_case(thin: bool) -> Result<BezPath> {
        let ulp = f64::EPSILON * if thin { 4.0 } else { 16.0 };
        let poly = |pts: &[(f64, f64)]| {
            let mut p = BezPath::new();
            for (i, &(x, v)) in pts.iter().enumerate() {
                if i == 0 {
                    p.move_to((6.0 - ulp * v, x + 8.0));
                } else {
                    p.line_to((6.0 - ulp * v, x + 8.0));
                }
            }
            p.close_path();
            p
        };

        let mut shell = poly(&[
            (-6.0, -3.0),
            (-3.0 + 1.0 / 32.0, -3.0),
            (6.0 + 1.0 / 32.0, 6.0),
            (-6.0, 6.0),
        ]);
        let hole = poly(&[(-5.0, -2.0), (-2.0, -2.0), (5.0, 5.0), (-5.0, 5.0)]);
        append_path(&mut shell, &hole);

        let side = |slope: f64, offset: f64, end: f64| {
            poly(&[
                (-slope + offset, -1.0),
                (4.0 * slope + offset, 4.0),
                (end, 4.0),
                (end, -1.0),
            ])
        };
        let s1 = side(1.0, -0.125, 7.0);
        let s2 = side(17.0 / 16.0, -13.0 / 64.0, 7.0);
        let s3 = side(33.0 / 32.0, -17.0 / 128.0, -7.0);

        union_clipped_regions(
            &[
                RegionComponent {
                    path: &shell,
                    fill_rule: FillRule::EvenOdd,
                },
                RegionComponent {
                    path: &s1,
                    fill_rule: FillRule::NonZero,
                },
                RegionComponent {
                    path: &s2,
                    fill_rule: FillRule::NonZero,
                },
                RegionComponent {
                    path: &s3,
                    fill_rule: FillRule::NonZero,
                },
            ],
            &[
                RegionTarget {
                    shape: 0,
                    clips: &[],
                },
                RegionTarget {
                    shape: 1,
                    clips: &[2, 3],
                },
            ],
        )
    }

    #[test]
    fn rejects_face_nesting_migration_and_accepts_stable_island() {
        let stable = rotated_island_case(false).unwrap();
        assert_eq!(count_subpaths(&stable), 3);

        let err = rotated_island_case(true).unwrap_err();
        assert!(
            err.to_string().contains("nesting"),
            "expected nesting migration rejection, got: {err}"
        );
    }

    #[test]
    fn honors_mid_flight_cancellation() {
        let mut cubic = BezPath::new();
        cubic.move_to((0.0, 0.0));
        cubic.line_to((4.0, 0.0));
        cubic.line_to((4.0, 4.0));
        cubic.curve_to((3.0, 0.5), (1.0, 3.5), (0.0, 0.0));
        cubic.close_path();
        let clip = rect_ccw(0.5, 0.5, 3.5, 3.5);

        let token = CancelToken::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let token_cb = token.clone();
        let hits_cb = Arc::clone(&hits);
        let options = OperationOptions::default()
            .cancellation(token)
            .with_interrupt_check(move |_| {
                if hits_cb.fetch_add(1, Ordering::Relaxed) >= 40 {
                    token_cb.cancel();
                }
                Ok(())
            });

        let result = operation::run(&options, || {
            union_clipped_regions(
                &[
                    RegionComponent {
                        path: &cubic,
                        fill_rule: FillRule::NonZero,
                    },
                    RegionComponent {
                        path: &clip,
                        fill_rule: FillRule::NonZero,
                    },
                ],
                &[RegionTarget {
                    shape: 0,
                    clips: &[1],
                }],
            )
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(hits.load(Ordering::Relaxed) >= 40);
    }
}
