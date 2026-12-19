//! Work in a unit axial or radial frame. PGF shadings are centred boxes;
//! the colour pass and optional luminosity mask share exactly one matrix.
use std::io::Write;

use super::{path, pattern, Area, Paint, Writer};
use crate::{
    style::{ColorStop, SpreadMode},
    Color, Error, Result,
};
use kurbo::{Affine, Point, Rect, Vec2};
mod sample;

struct Gradient<'a> {
    frame: Affine,
    focus: Option<Vec2>,
    stops: &'a [ColorStop],
    spread: SpreadMode,
}

type Stop = (f64, Color);

impl Writer<'_, '_> {
    pub(super) fn gradient(&mut self, paint: &Paint, area: &Area) -> Result<()> {
        let (axis, focus, user, transform, spread, stops) = match *paint {
            Paint::Linear {
                start,
                end,
                user_space,
                transform,
                spread,
                ref stops,
            } => {
                let (dx, dy) = (end.0 - start.0, end.1 - start.1);
                (
                    Affine::new([dx, dy, -dy, dx, start.0, start.1]),
                    None,
                    user_space,
                    transform,
                    spread,
                    stops,
                )
            }
            Paint::Radial {
                center,
                radius,
                focus,
                user_space,
                transform,
                spread,
                ref stops,
            } => {
                let mut offset =
                    (Point::from(focus.unwrap_or(center)) - Point::from(center)) / radius;
                if offset.hypot() >= 1. {
                    offset = offset.normalize() * 0.999_999;
                }
                (
                    Affine::translate(center) * Affine::scale(radius),
                    Some(offset),
                    user_space,
                    transform,
                    spread,
                    stops,
                )
            }
            _ => unreachable!(),
        };
        let Some(last) = stops.last() else {
            return Ok(());
        };
        let object = area.object;
        let units = if user {
            Affine::IDENTITY
        } else {
            if object.width() <= 0. || object.height() <= 0. {
                return Ok(());
            }
            Affine::translate((object.x0, object.y0))
                * Affine::scale_non_uniform(object.width(), object.height())
        };
        if stops.len() == 1 || axis.determinant() == 0. {
            return pattern::fill_rect(self.src, last.color(), area);
        }
        let frame = units * Affine::new(transform.unwrap_or_default().coeffs()) * axis;
        if !frame.inverse().is_finite() {
            return Err(Error::Render(
                "non-invertible PGF gradient transform".into(),
            ));
        }
        let gradient = Gradient {
            frame,
            focus,
            stops,
            spread,
        };
        let bounds = frame.inverse().transform_rect_bbox(area.bounds);
        let runs = match gradient.runs(bounds) {
            Ok(runs) => runs,
            Err(why) => return gradient.sample(self, area, why),
        };
        if !runs
            .iter()
            .all(|r| gradient.fits(area.map * frame, bounds, r))
        {
            return gradient.sample(self, area, "gradient transform outside TeX range");
        }
        for run in runs {
            crate::operation::checkpoint()?;
            gradient.shade(self.src, area.map * frame, bounds, &run)?;
        }
        Ok(())
    }
}

impl Gradient<'_> {
    // Solve |p - (1-t) focus| = t, taking the positive root. The
    // sublevel sets are nested discs, so the farthest corner suffices.
    fn parameter(&self, p: Point) -> f64 {
        let Some(focus) = self.focus else { return p.x };
        let delta = p.to_vec2() - focus;
        let dot = -delta.dot(focus);
        let norm = delta.hypot2();
        let coeff = 1. - focus.hypot2();
        let root = (dot * dot + norm * coeff).sqrt();
        if dot > 0. {
            norm / (root + dot)
        } else {
            (root - dot) / coeff
        }
    }

    // Do not perturb repeated offsets to force strict stitch bounds.
    // The left limit ends one box and the right limit starts the next.
    fn runs(&self, bounds: Rect) -> std::result::Result<Vec<Vec<Stop>>, &'static str> {
        let (mut lo, mut hi) = if self.focus.is_some() {
            let mut last: f64 = 1.;
            for x in [bounds.x0, bounds.x1] {
                for y in [bounds.y0, bounds.y1] {
                    last = last.max(self.parameter(Point::new(x, y)));
                }
            }
            (0., last)
        } else {
            (bounds.x0, bounds.x1)
        };
        let pad = self.spread == SpreadMode::Pad;
        if pad {
            lo = lo.min(0.);
            hi = hi.max(1.);
        } else {
            lo = lo.floor();
            hi = hi.ceil();
        }
        // Bound PGF's stop parser and TeX dimension resolution.
        let periods = if pad { 1. } else { hi - lo };
        let count = u32::try_from(self.stops.len()).map_err(|_| "too many gradient stops")?;
        if !bounds.is_finite()
            || hi <= lo
            || periods > 1024.
            || lo.abs().max(hi.abs()) > 1e8
            || periods * (f64::from(count) + 2.) > 1026.
        {
            return Err("gradient exceeds PGF shading range or stop limit");
        }
        let mut runs = Vec::new();
        let mut run: Vec<Stop> = Vec::new();
        let mut period = if pad { 0. } else { lo };
        let mut cycle = Vec::new();
        let start = if pad { lo } else { 0. };
        let end = if pad { hi } else { 1. };
        // An inverse transform can place the projected edge a few ulps
        // beyond an endpoint. Such a pad has no representable width.
        let first = self.stops[0];
        let last = self.stops[self.stops.len() - 1];
        if first.offset() - start > 16. * f64::EPSILON {
            cycle.push((start, first.color()));
        }
        cycle.extend(self.stops.iter().map(|s| (s.offset(), s.color())));
        if end - last.offset() > 16. * f64::EPSILON {
            cycle.push((end, last.color()));
        }
        loop {
            let reverse = self.spread == SpreadMode::Reflect && period.rem_euclid(2.) > 0.;
            for i in 0..cycle.len() {
                let (offset, color) = if reverse {
                    cycle[cycle.len() - 1 - i]
                } else {
                    cycle[i]
                };
                let t = period + if reverse { 1. - offset } else { offset };
                if let Some(&(prev, ink)) = run.last() {
                    if t <= prev {
                        if ink == color {
                            continue;
                        }
                        if run.len() > 1 {
                            runs.push(std::mem::take(&mut run));
                        } else {
                            run.clear();
                        }
                    }
                }
                run.push((t, color));
            }
            period += 1.;
            if pad || period >= hi {
                break;
            }
        }
        if run.len() > 1 {
            runs.push(run);
        }
        for run in &runs {
            let size = run[run.len() - 1].0 - if self.focus.is_some() { 0. } else { run[0].0 };
            if run.windows(2).any(|p| p[1].0 - p[0].0 < size * 1e-6) {
                return Err("distinct stops below PGF dimension resolution");
            }
        }
        Ok(runs)
    }

    fn placement(&self, map: Affine, bounds: Rect, run: &[Stop]) -> Affine {
        let (lo, hi) = (run[0].0, run[run.len() - 1].0);
        if let Some(focus) = self.focus {
            map * Affine::translate(focus * (1. - hi)) * Affine::scale(hi / 100.)
        } else {
            map * Affine::translate(((lo + hi) * 0.5, bounds.center().y))
                * Affine::scale_non_uniform((hi - lo) / 100., bounds.height() / 100.)
        }
    }

    fn fits(&self, map: Affine, bounds: Rect, run: &[Stop]) -> bool {
        let transform = self.placement(map, bounds, run);
        let coefficients = transform.as_coeffs();
        if coefficients.iter().any(|&v| path::dimension(v).is_err()) {
            return false;
        }
        // PGF stores matrix entries as fixed-point TeX lengths. Reject a
        // collapsed axis before a paper can silently lose a narrow ramp.
        let rounded = coefficients.map(|v| (v * 65_536.).round());
        Affine::new(rounded).determinant() != 0.
    }

    fn shade(&self, src: &mut Vec<u8>, map: Affine, bounds: Rect, run: &[Stop]) -> Result<()> {
        let (lo, hi) = (run[0].0, run[run.len() - 1].0);
        let alpha = run[0].1.get_alpha();
        let varying = run
            .iter()
            .any(|s| s.1.get_alpha().to_bits() != alpha.to_bits());
        let id = src.len();
        writeln!(src, r"\begin{{pgfscope}}%")?;
        let placement = self.placement(map, bounds, run);
        let (offset, scale, kind) = if let Some(focus) = self.focus {
            let scale = 100. / hi;
            let origin = path::point((100. * focus).to_point())?;
            (
                0.,
                scale,
                format!(r"radialshading{{lichtungshade}}{{{origin}}}"),
            )
        } else {
            (
                lo,
                100. / (hi - lo),
                r"horizontalshading{lichtungshade}{100bp}".to_owned(),
            )
        };
        // PGF's stitched subfunctions use a [0,1] encoding but inherit
        // the shading domain. Extend the first colour to radius zero so
        // the encoded values are valid; the inner clip removes that disc.
        let mut padded;
        let run = if self.focus.is_some() && lo > 0. {
            padded = Vec::with_capacity(run.len() + 1);
            padded.push((0., run[0].1));
            padded.extend_from_slice(run);
            padded.as_slice()
        } else {
            run
        };
        if varying {
            declare(src, &kind, run, offset, scale, true)?;
            writeln!(
                src,
                r"\pgfdeclarefading{{lichtungmask\pgfpictureid-{id}}}{{\pgfpicturefalse\pgfuseshading{{lichtungshade}}}}%"
            )?;
        } else if alpha < 1. {
            writeln!(src, r"\pgfsetfillopacity{{{alpha}}}%")?;
        }
        declare(src, &kind, run, offset, scale, false)?;
        let [a, b, c, d, tx, ty] = placement.as_coeffs();
        path::matrix(src, [a, b, c, d], Point::new(tx, ty))?;
        writeln!(src, r"\pgflowlevelsynccm%")?;
        if let Some(focus) = self.focus.filter(|_| lo > 0.) {
            // The driver extends the first colour inward. Cut out the
            // preceding disc, even when the current interval is transparent.
            path::rectangle(src, -100., -100., 200., 200.)?;
            let center = path::point(((hi - lo) * scale * focus).to_point())?;
            writeln!(
                src,
                r"\pgfpathcircle{{{center}}}{{{}bp}}\pgfseteorule\pgfusepath{{clip}}%",
                lo * scale
            )?;
        }
        if varying {
            // The xdvipdfmx PGF mask installer can typeset its object number
            // in nullfont. Discard that box, retaining the resource registration.
            // Limit the workaround to this fading's own scope.
            writeln!(
                src,
                r"\ifdefined\XeTeXversion\ifcsname pgf@sys@pdf@install@mask\endcsname%
\expandafter\let\expandafter\lichtunginstall\csname pgf@sys@pdf@install@mask\endcsname%
\expandafter\def\csname pgf@sys@pdf@install@mask\endcsname#1{{\setbox0=\hbox{{\pgfinterruptpicture\lichtunginstall{{#1}}\endpgfinterruptpicture}}}}%
\fi\fi%
\pgfsetfading{{lichtungmask\pgfpictureid-{id}}}{{}}%"
            )?;
        }
        writeln!(src, r"\pgfuseshading{{lichtungshade}}\end{{pgfscope}}%")?;
        Ok(())
    }
}

fn declare(
    src: &mut Vec<u8>,
    kind: &str,
    run: &[Stop],
    offset: f64,
    scale: f64,
    alpha: bool,
) -> Result<()> {
    writeln!(src, r"\pgfdeclare{kind}{{%")?;
    for (i, &(t, ink)) in run.iter().enumerate() {
        if i > 0 {
            writeln!(src, ";")?;
        }
        let [red, green, blue] = if alpha {
            [ink.get_alpha(); 3]
        } else {
            [ink.red(), ink.green(), ink.blue()].map(|c| f64::from(c) / 255.)
        };
        let pos = (t - offset) * scale;
        write!(src, "rgb({pos}bp)=({red},{green},{blue})")?;
    }
    writeln!(src, "}}%")?;
    Ok(())
}
