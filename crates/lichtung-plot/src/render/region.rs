//! Exact planar Bézier region boolean kernel (`union_i (shape_i AND clips_i...)`).
//!
//! Evaluates per-component `NonZero` and `EvenOdd` fill rules, implicitly closes
//! open subpaths under fill semantics, preserves true `Line`, `QuadBez`, and
//! `CubicBez` curves and holes without polyline flattening, and certifies
//! post-rounding `f64` orientation, `{0, 1}` winding, and face-nesting topology
//! before returning.

mod arrange;
mod curve_ops;
pub(crate) mod ellipses;
mod exact;
mod extract;
mod reconstruct;
mod roots;
mod rotation;
mod spatial;
mod verify;

use kurbo::{BezPath, PathEl, Point};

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

/// Check each original ring independently before merging its winding with
/// the other rings of the same set. This prevents a stray exterior "hole"
/// from silently becoming another filled island under the parity rule.
pub(crate) fn validate_polygon_set(mp: &crate::elements::MultiPolygon) -> Result<()> {
    let mut rings = Vec::new();
    let mut parents = Vec::new();
    for p in mp.polygons() {
        let exterior = rings.len();
        for (i, ring) in std::iter::once(p.exterior())
            .chain(p.hole_rings().iter().map(Vec::as_slice))
            .enumerate()
        {
            operation::checkpoint()?;
            let mut path = BezPath::new();
            path.move_to(ring[0]);
            for &v in &ring[1..] {
                path.line_to(v);
            }
            path.close_path();
            parents.push(if i == 0 { None } else { Some(exterior) });
            rings.push(path);
        }
    }
    if rings.is_empty() {
        return Ok(());
    }
    let inputs = rings
        .iter()
        .enumerate()
        .map(|(i, path)| {
            Ok((
                ComponentId(
                    u32::try_from(i).map_err(|_| Error::Data("too many polygon rings".into()))?,
                ),
                i,
                path,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let arrangement = build_arrangement(&inputs)?;
    if arrangement
        .vertices
        .iter()
        .any(|v| v.outgoing_ccw.len() != 2)
        || arrangement.edges.iter().any(|e| e.contributions.len() != 1)
    {
        return Err(Error::Data(
            "each set requires simple, separate polygon rings".into(),
        ));
    }
    extract::validate_ring_nesting(&arrangement, &parents, mp.get_fill_rule())
}

/// One mutually exclusive region extracted from an exact planar arrangement.
#[derive(Debug, Clone)]
pub(crate) struct DisjointRegion {
    /// Sorted indices into the input `components` slice that contain this region.
    pub(crate) members: Vec<usize>,
    /// Verified closed boundary contours (exterior rings and holes) of this region.
    pub(crate) path: BezPath,
    /// Original rational face area, rounded once to binary64.
    pub(crate) area: f64,
}

/// Decompose `components` into all non-empty mutually exclusive regions
/// `(∩_{i ∈ S} C_i) \ (∪_{j ∉ S} C_j)` using the exact arrangement and winding
/// kernel. Empty components are skipped without losing index identity.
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
        // Use rational vertices before drawing coordinates are rounded.
        // Opposite orientations subtract holes.
        let mut twice = exact::BigRat::zero();
        for id in loops.iter().flatten() {
            operation::checkpoint()?;
            let edge = &arrangement.half_edges[id.0 as usize];
            let (
                roots::RealRoot::Rational(t),
                roots::RealRoot::Rational(u),
                kurbo::PathSeg::Line(_),
            ) = (&edge.t_origin, &edge.t_dest, edge.curve)
            else {
                return Err(Error::Data("expected linear polygon boundaries".into()));
            };
            let curve = exact::ExactCurve::from_path_seg(edge.curve)?;
            let (x0, y0) = curve.eval_point(t);
            let (x1, y1) = curve.eval_point(u);
            twice = &twice + &(&(&x0 * &y1) - &(&y0 * &x1));
            if twice.den().bits() > 65_536 {
                return Err(Error::Data(
                    "polygon intersection exceeds rational area budget".into(),
                ));
            }
        }
        let area = exact::bigrat_to_f64_exact(&exact::scale_rat_pow2(&twice.abs(), -1))
            .filter(|r| r.value.is_normal())
            .ok_or_else(|| Error::Data("polygon area outside normal f64 range".into()))?
            .value;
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
