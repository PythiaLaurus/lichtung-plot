//! Exclusive areas by vertical integration of analytic ellipse branches.
//! Display polylines are never used in an area calculation.

use crate::{operation, Error, Result};
use kurbo::BezPath;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Ellipse {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) degrees: f64,
}

#[derive(Default)]
pub(crate) struct Face {
    pub(crate) area: f64,
    pub(crate) path: BezPath,
    correction: f64,
}

impl Face {
    pub(crate) fn polygon(area: f64, path: BezPath) -> Self {
        Self {
            area,
            path,
            correction: 0.,
        }
    }
}

pub(crate) struct Integral {
    pub(crate) faces: BTreeMap<usize, Face>,
    pub(crate) share_error: f64,
}

// An affine image of the unit disk: x = cx + w*u,
// y = cy + skew*u ± h*sqrt(1-u²). Use det/w, avoiding subtraction
// of nearly equal squares for eccentric rotated ellipses.
#[derive(Clone, Copy, PartialEq)]
struct Disk {
    cx: f64,
    cy: f64,
    w: f64,
    skew: f64,
    h: f64,
}

impl Disk {
    fn new(ellipse: Ellipse) -> Self {
        // Normalize only the working frame. Coincident boundaries with
        // exchanged semi-axes or half-turns must generate identical cuts.
        let (a, b, angle) = if ellipse.a < ellipse.b {
            (ellipse.b, ellipse.a, ellipse.degrees % 180. + 90.)
        } else {
            (ellipse.a, ellipse.b, ellipse.degrees % 180.)
        };
        let angle = angle.rem_euclid(180.);
        let (sin, cos) = if a.to_bits() == b.to_bits() || angle == 0. {
            (0., 1.)
        } else if angle.to_bits() == 90_f64.to_bits() {
            (1., 0.)
        } else {
            angle.to_radians().sin_cos()
        };
        let w = (a * cos).hypot(b * sin);
        Self {
            cx: ellipse.x,
            cy: ellipse.y,
            w,
            skew: (a - b) * (a + b) * sin * cos / w,
            h: a * b / w,
        }
    }

    fn at(self, x: f64) -> (f64, f64, f64) {
        let u = if x <= self.cx - self.w {
            -1.
        } else if x >= self.cx + self.w {
            1.
        } else {
            ((x - self.cx) / self.w).clamp(-1., 1.)
        };
        let v = ((1. - u) * (1. + u)).sqrt();
        (self.cy + self.skew * u, self.h * v, v.atan2(u))
    }
}

#[derive(Clone, Copy)]
struct Branch {
    disk: Disk,
    bit: usize,
    sign: f64,
    left: f64,
    right: f64,
    mid: f64,
    mean: f64,
    sag: f64,
    angles: [f64; 2],
}

fn arc_minus_sin(t: f64) -> f64 {
    if t.abs() >= 0.1 {
        return t - t.sin();
    }
    let z = t * t;
    t * z * (1. / 6. - z * (1. / 120. - z * (1. / 5040. - z * (1. / 362_880. - z / 39_916_800.))))
}

impl Branch {
    fn pair(disk: Disk, bit: usize, x: f64, y: f64) -> [Self; 2] {
        let (left_y, lh, start_angle) = disk.at(x);
        let (right_y, rh, end_angle) = disk.at(y);
        let (mid_y, mh, _) = disk.at(x.midpoint(y));
        // Unit-circle segment between chord and arc. The greatest
        // vertical chord deviation is at the parallel tangent.
        let span = start_angle - end_angle;
        let mean_gap = disk.h * disk.w * 0.5 * arc_minus_sin(span) / (y - x);
        let sag = 2. * disk.h * (0.25 * span).sin().powi(2)
            / start_angle.midpoint(end_angle).sin().max(f64::MIN_POSITIVE);
        [-1., 1.].map(|sign| {
            let left = left_y + sign * lh;
            let right = right_y + sign * rh;
            Self {
                disk,
                bit,
                sign,
                left,
                right,
                mid: mid_y + sign * mh,
                mean: left.midpoint(right) + sign * mean_gap,
                sag,
                angles: [start_angle, end_angle],
            }
        })
    }

    fn reversal(self, next: Self) -> f64 {
        if self.disk == next.disk {
            return 0.;
        }
        ((self.left - next.left).max(self.right - next.right)
            + if self.sign > 0. { self.sag } else { 0. }
            + if next.sign < 0. { next.sag } else { 0. })
        .max(0.)
    }

    fn append(self, path: &mut BezPath, reverse: bool) {
        let [a, b] = self.angles;
        let steps = (1..=128)
            .find(|&n| a - b <= f64::from(n) * 0.025)
            .unwrap_or(128);
        let (start, end) = if reverse { (b, a) } else { (a, b) };
        for step in 1..steps {
            let (sin, cos) = (start + (end - start) * f64::from(step) / f64::from(steps)).sin_cos();
            let disk = self.disk;
            path.line_to((
                disk.cx + disk.w * cos,
                disk.cy + disk.skew * cos + self.sign * disk.h * sin,
            ));
        }
    }
}

struct Sweep {
    integral: Integral,
    disks: Vec<(usize, Disk)>,
    local_limit: f64,
    delta: f64,
    remaining: usize,
    draw: bool,
}

impl Sweep {
    fn slab(&mut self, x: f64, y: f64, depth: u8) -> Result<()> {
        operation::checkpoint()?;
        self.remaining = self
            .remaining
            .checked_sub(self.disks.len())
            .ok_or_else(|| Error::Data("ellipse integration work budget exhausted".into()))?;
        let mut edges = Vec::with_capacity(self.disks.len() * 2);
        for &(bit, d) in &self.disks {
            if x >= d.cx - d.w && y <= d.cx + d.w {
                edges.extend(Branch::pair(d, bit, x, y));
            }
        }
        edges.sort_unstable_by(|a, b| a.mid.total_cmp(&b.mid).then(a.bit.cmp(&b.bit)));
        // Traverse vertical intervals in midpoint order. At another
        // abscissa only backwards steps can give a wrong membership.
        // Each backwards step retraces at most its envelope bound, once
        // in each direction. This bounds every region and the union.
        let err = 2. * (y - x) * edges.windows(2).map(|p| p[0].reversal(p[1])).sum::<f64>();
        let mid = x.midpoint(y);
        if err > self.local_limit && depth < 48 && mid > x && mid < y {
            self.slab(x, mid, depth + 1)?;
            return self.slab(mid, y, depth + 1);
        }
        self.delta += err;
        let mut mask = 0;
        for p in edges.windows(2) {
            let (lo, hi) = (p[0], p[1]);
            mask ^= lo.bit;
            if mask == 0 || hi.mean <= lo.mean {
                continue;
            }
            let area = (hi.mean - lo.mean) * (y - x);
            let face = self.integral.faces.entry(mask).or_default();
            let inc = area - face.correction;
            let sum = face.area + inc;
            face.correction = (sum - face.area) - inc;
            face.area = sum;
            if self.draw {
                let path = &mut face.path;
                path.move_to((x, lo.left));
                lo.append(path, false);
                path.line_to((y, lo.right));
                path.line_to((y, hi.right));
                hi.append(path, true);
                path.line_to((x, hi.left));
                path.close_path();
            }
        }
        Ok(())
    }
}

/// `goal` controls subdivision only. Check the accumulated error against
/// the requested tolerance before accepting a final geometry.
pub(crate) fn integrate(input: &[(usize, Ellipse)], goal: f64, draw: bool) -> Result<Integral> {
    let mut cuts = Vec::new();
    let mut disks = Vec::new();
    let mut rounding = 0.;
    let mut scale = 0_f64;
    for &(index, e) in input {
        let d = Disk::new(e);
        let radius = e.a.max(e.b);
        let extent = e.x.abs().max(e.y.abs()) + radius;
        if !(1e-140..=1e140).contains(&extent)
            || !(e.a * e.b).is_normal()
            || d.w <= 128. * f64::EPSILON * extent
            || d.h <= 128. * f64::EPSILON * extent
        {
            return Err(Error::Data(
                "ellipse coordinates or aspect ratio exceed integration precision".into(),
            ));
        }
        // Guard affine, angle reduction, endpoint and summation rounding
        // on the scale of the enclosing square, not the much smaller
        // ellipse area. Reject ill-conditioned share measurements.
        rounding += 2048. * f64::EPSILON * radius * extent;
        scale = scale.max(e.a * e.b);
        cuts.extend([d.cx - d.w, d.cx + d.w]);
        disks.push((1usize << index, d));
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut sweep = Sweep {
        integral: Integral {
            faces: BTreeMap::new(),
            share_error: 0.,
        },
        disks,
        local_limit: goal * scale / 1024.,
        delta: rounding,
        remaining: 262_144,
        draw,
    };
    for p in cuts.windows(2) {
        sweep.slab(p[0], p[1], 0)?;
    }
    let union = sweep.integral.faces.values().map(|r| r.area).sum::<f64>();
    if !union.is_normal() || !sweep.delta.is_finite() || union <= sweep.delta {
        return Err(Error::Data(
            "ellipse union has insufficient area precision".into(),
        ));
    }
    sweep.integral.share_error = 2. * sweep.delta / (union - sweep.delta);
    Ok(sweep.integral)
}
