//! Native tiling patterns, coloured hatches and opaque padded shadings.
//! `makepattern` fixes the paint frame before the pen changes the CTM.
use std::fmt::Write;

use crate::{
    output::{PrintText, PublicationPaint as Paint},
    style::{ColorStop, SpreadMode},
    Color, Result,
};
use kurbo::{Affine, BezPath, Shape};

use super::{
    plan::{Cell, Ink},
    Stream,
};

/// Tiles need their own recursive admission before their native status is known.
pub(super) fn direct(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => c.get_alpha() >= 1.,
        Paint::Hatch {
            color, background, ..
        } => color.get_alpha() >= 1. && background.is_none_or(|c| c.get_alpha() >= 1.),
        Paint::Linear { stops, spread, .. } | Paint::Radial { stops, spread, .. } => {
            *spread == SpreadMode::Pad
                && (1..=128).contains(&stops.len())
                && stops.iter().all(|s| s.color().get_alpha() >= 1.)
                && stops
                    .windows(2)
                    .all(|pair| pair[0].offset() < pair[1].offset())
        }
        Paint::Tile(_) => false,
    }
}

impl Stream {
    pub(super) fn ink(
        &mut self,
        ink: &Ink<'_>,
        path: &BezPath,
        map: Affine,
        text: PrintText,
    ) -> Result<()> {
        let pattern = match ink {
            Ink::Direct(Paint::Solid(color)) => {
                self.color(*color);
                return Ok(());
            }
            Ink::Direct(paint @ (Paint::Linear { stops, .. } | Paint::Radial { stops, .. }))
                if stops.len() == 1
                    || matches!(paint, Paint::Linear { start, end, .. } if start == end) =>
            {
                self.color(stops.last().expect("nonempty stops").color());
                return Ok(());
            }
            Ink::Direct(paint) => self.pattern(paint, path, map),
            Ink::Pattern(cell) => {
                self.cell(cell, text)?;
                cell.matrix
            }
        };
        self.matrix(pattern.as_coeffs())?;
        self.0.push_str(" makepattern setpattern\n");
        Ok(())
    }

    fn cell(&mut self, cell: &Cell<'_>, text: PrintText) -> Result<()> {
        let (width, height) = cell.size;
        super::writer::number(width)?;
        super::writer::number(height)?;
        self.0
            .push_str("<< /PatternType 1 /PaintType 1 /TilingType 1\n");
        writeln!(
            self.0,
            "/BBox [0 0 {width} {height}] /XStep {width} /YStep {height}"
        )
        .unwrap();
        writeln!(
            self.0,
            "/PaintProc {{ pop gsave 0 0 {width} {height} rectclip"
        )
        .unwrap();
        for mark in &cell.marks {
            crate::operation::check()?;
            self.vector(mark, text, true)?;
        }
        self.0.push_str("grestore } bind >>\n");
        Ok(())
    }

    fn pattern(&mut self, paint: &Paint, path: &BezPath, map: Affine) -> Affine {
        match *paint {
            Paint::Hatch {
                angle,
                spacing,
                width,
                color,
                background,
                origin,
                transform,
            } => {
                let band = width.min(spacing);
                writeln!(self.0,"<< /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 {spacing} {spacing}]\n/XStep {spacing} /YStep {spacing} /PaintProc {{ pop").unwrap();
                if let Some(bg) = background {
                    self.color(bg);
                    writeln!(self.0, "0 0 {spacing} {spacing} rectfill").unwrap();
                }
                self.color(color);
                writeln!(
                    self.0,
                    "0 {} {spacing} {band} rectfill }} bind >>",
                    (spacing - band) * 0.5
                )
                .unwrap();
                map * Affine::new(transform.unwrap_or_default().coeffs())
                    * Affine::translate(origin)
                    * Affine::rotate(angle.to_radians())
            }
            Paint::Linear {
                user_space,
                transform,
                ref stops,
                ..
            }
            | Paint::Radial {
                user_space,
                transform,
                ref stops,
                ..
            } => {
                self.0.push_str(
                    "<< /PatternType 2 /Shading << /ColorSpace /DeviceRGB /Extend [true true]\n",
                );
                match *paint {
                    Paint::Linear {
                        start: (x, y),
                        end: (u, v),
                        ..
                    } => writeln!(self.0, "/ShadingType 2 /Coords [{x} {y} {u} {v}]").unwrap(),
                    Paint::Radial {
                        center: (x, y),
                        radius,
                        focus,
                        ..
                    } => {
                        let (mut u, mut v) = focus.unwrap_or((x, y));
                        let length = (u - x).hypot(v - y);
                        if length >= radius {
                            let scale = radius * 0.999_999 / length;
                            u = x + (u - x) * scale;
                            v = y + (v - y) * scale;
                        }
                        writeln!(
                            self.0,
                            "/ShadingType 3 /Coords [{u} {v} 0 {x} {y} {radius}]"
                        )
                        .unwrap();
                    }
                    _ => unreachable!(),
                }
                self.stops(stops);
                let mut local = map;
                if !user_space {
                    let b = path.bounding_box();
                    local *= Affine::translate((b.x0, b.y0))
                        * Affine::scale_non_uniform(b.width(), b.height());
                }
                local * Affine::new(transform.unwrap_or_default().coeffs())
            }
            Paint::Tile(_) | Paint::Solid(_) => unreachable!("only gradients and hatches"),
        }
    }

    fn stops(&mut self, stops: &[ColorStop]) {
        let mut colors = vec![(0., stops[0].color())];
        colors.extend(
            stops
                .iter()
                .filter(|s| s.offset() > 0.)
                .map(|s| (s.offset(), s.color())),
        );
        if let Some(&(t, color)) = colors.last() {
            if t < 1. {
                colors.push((1., color));
            }
        }
        self.0
            .push_str("/Function << /FunctionType 3 /Domain [0 1] /Functions [\n");
        let rgb = |c: Color| [c.red(), c.green(), c.blue()].map(|v| f64::from(v) / 255.);
        for pair in colors.windows(2) {
            let [r, g, b] = rgb(pair[0].1);
            let [red, green, blue] = rgb(pair[1].1);
            writeln!(self.0,"<< /FunctionType 2 /Domain [0 1] /C0 [{r} {g} {b}] /C1 [{red} {green} {blue}] /N 1 >>").unwrap();
        }
        self.0.push_str("] /Bounds [");
        for &(t, _) in &colors[1..colors.len() - 1] {
            write!(self.0, "{t} ").unwrap();
        }
        self.0.push_str("] /Encode [");
        for _ in 1..colors.len() {
            self.0.push_str("0 1 ");
        }
        self.0.push_str("] >> >> >>\n");
    }
}
