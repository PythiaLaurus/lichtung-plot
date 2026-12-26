//! Native PiCTeX. Dimension mode avoids accumulating the rounding of a
//! single 1bp coordinate unit over the entire width of a picture.
mod rules;
#[cfg(test)]
mod tests;

use super::{
    Format, PictexMode, PublicationGlyph, PublicationItem as Item, PublicationPaint as Paint,
    PublicationStroke,
};
use crate::{
    layout::InkExtent,
    operation,
    render::ink::{dash_ink, dash_phase_is_on, dot_outline, stroke_outline},
    style::{BlendMode, FillRule, LineCap},
    Color, Error, Output, Result,
};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use std::{fmt::Write, sync::Arc};

pub(super) fn encode(outputs: &[Output], format: &Format, mode: PictexMode) -> Result<Arc<[u8]>> {
    let mut tex = String::new();
    for (index, output) in outputs.iter().enumerate() {
        operation::checkpoint()?;
        picture(&mut tex, output, format, mode)
            .map_err(|e| e.with_prefix(&format!("PiCTeX page {}", index + 1)))?;
    }
    Ok(Arc::from(tex.into_bytes()))
}

fn unsupported(reason: &str) -> Error {
    Error::Render(format!("{reason}; consider PGF").into())
}

fn dimension(bp: f64) -> Result<()> {
    if !(0.000_016..16_322.78).contains(&bp) {
        return Err(unsupported("dimension outside the TeX range"));
    }
    Ok(())
}

fn picture(tex: &mut String, output: &Output, format: &Format, mode: PictexMode) -> Result<()> {
    let frame = format.region.resolve(output.scene())?.point_frame()?;
    let [_, _, w, h] = frame.page_box;
    dimension(w)?;
    dimension(h)?;
    tex.push_str(
        "\\hbox{\\beginpicture\n\\setdimensionmode\n\\setcoordinatesystem point at 0bp 0bp\n",
    );
    writeln!(
        tex,
        "\\setplotarea x from 0bp to {w:.6}bp, y from 0bp to {h:.6}bp"
    )
    .unwrap();
    let sheet = Rect::new(0., 0., w, h);
    let map = Affine::new(frame.css_to_pt);
    let mut writer = Writer {
        tex,
        mode,
        blank: true,
        count: 0,
    };
    let mut state = State {
        map,
        clip: sheet,
        problem: None,
    };
    if let Some(matte) = format.matte {
        writer
            .rule(state, matte.into(), sheet)
            .map_err(|e| e.with_prefix("matte"))?;
    }
    if let Some(clip) = frame.clip_css_px {
        state.clip = sheet.intersect(map.transform_rect_bbox(rect(clip)));
        let page = output.device_page(format.transparent)?;
        let mut stack = Vec::new();
        for (index, item) in page.items().enumerate() {
            operation::checkpoint()?;
            writer
                .item(&mut state, &mut stack, item)
                .map_err(|e| e.with_prefix(&format!("item {}", index + 1)))?;
        }
    }
    tex.push_str("\\endpicture}%\n");
    Ok(())
}

fn rect(r: crate::layout::Rect) -> Rect {
    Rect::new(
        r.left(),
        r.top(),
        r.left() + r.width(),
        r.top() + r.height(),
    )
}

#[derive(Clone, Copy)]
struct State {
    map: Affine,
    clip: Rect,
    problem: Option<&'static str>,
}

struct Writer<'a> {
    tex: &'a mut String,
    mode: PictexMode,
    blank: bool,
    count: usize,
}

fn stationary_cap(contour: &[PathEl]) -> Option<Point> {
    let [PathEl::MoveTo(start), rest @ ..] = contour else {
        return None;
    };
    // Coincident endpoints alone do not imply a stationary curve.
    let stationary = !rest.is_empty()
        && rest.iter().all(|el| match el {
            PathEl::MoveTo(_) => false,
            PathEl::LineTo(p) => p == start,
            PathEl::QuadTo(p, q) => p == start && q == start,
            PathEl::CurveTo(p, q, r) => p == start && q == start && r == start,
            PathEl::ClosePath => true,
        });
    stationary.then_some(*start)
}

impl Writer<'_> {
    fn item(&mut self, state: &mut State, stack: &mut Vec<State>, item: Item<'_>) -> Result<()> {
        match item {
            Item::PushTransform(matrix) => {
                stack.push(*state);
                state.map *= Affine::new(matrix.coeffs());
            }
            Item::PushGroup { opacity, blend, .. } => {
                stack.push(*state);
                if opacity == 0. {
                    state.clip = Rect::ZERO;
                } else if opacity < 1. {
                    state.problem = Some("partial group opacity");
                } else if blend != BlendMode::Normal {
                    state.problem = Some("non-normal blending");
                }
            }
            Item::PushClip { path, .. } => {
                stack.push(*state);
                let mask = state.map * path.curves();
                state.clip = state.clip.intersect(mask.bounding_box());
                if !rules::rectangle(&mask) {
                    state.problem = Some("non-rectangular clip");
                }
            }
            Item::Pop => *state = stack.pop().expect("balanced publication page"),
            _ if state.clip.is_zero_area() => {}
            Item::Image { rect: dest, .. } => {
                if !state
                    .clip
                    .intersect(state.map.transform_rect_bbox(rect(dest)))
                    .is_zero_area()
                {
                    return Err(unsupported("image paint"));
                }
            }
            Item::Fill {
                path, paint, rule, ..
            } => {
                self.fill(*state, &(state.map * path.curves()), paint, rule)?;
            }
            Item::Stroke {
                path, paint, style, ..
            } => {
                if style.width > 0. && !matches!(paint, Paint::Solid(c) if c.get_alpha() == 0.) {
                    self.stroke(*state, &path.curves(), paint, style)?;
                }
            }
            Item::GlyphRun {
                glyphs,
                source,
                span,
                font_size,
                paint,
                bidi_level,
                construction_part,
                ..
            } => {
                if paint.get_alpha() > 0. && !glyphs.is_empty() {
                    self.label(
                        *state,
                        glyphs,
                        &source[span],
                        font_size,
                        paint,
                        construction_part || bidi_level != 0,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn stroke(
        &mut self,
        state: State,
        path: &BezPath,
        paint: &Paint,
        pen: &PublicationStroke,
    ) -> Result<()> {
        // Isolate explicitly stationary contours before stroke expansion.
        // Depending on the Kurbo version, stroking can drop them or paint
        // them a second time. Preserve the original path in the common case.
        let mut travelling = None;
        if pen.cap != LineCap::Butt {
            let on = dash_phase_is_on(&pen.dashes, pen.dash_offset);
            let mut offset = 0;
            for contour in path.subpaths() {
                operation::check()?;
                let cap = stationary_cap(contour);
                if contour.len() == 1 || cap.is_some() {
                    travelling.get_or_insert_with(|| {
                        BezPath::from_vec(path.elements()[..offset].to_vec())
                    });
                    if let Some(point) = cap.filter(|_| on) {
                        let cap = dot_outline(point, pen.width, pen.cap);
                        self.fill(state, &(state.map * cap), paint, FillRule::NonZero)?;
                    }
                } else if let Some(other) = &mut travelling {
                    other.extend(contour.iter().copied());
                }
                offset += contour.len();
            }
        }
        let path = travelling.as_ref().unwrap_or(path);
        let mut draw = |run: &BezPath| {
            let outline = stroke_outline(run.iter(), pen.width, pen.cap, pen.join, pen.miter_limit);
            if outline.is_empty() && !run.is_empty() && pen.cap != LineCap::Butt {
                return Err(unsupported("degenerate stroke cap"));
            }
            self.fill(state, &(state.map * outline), paint, FillRule::NonZero)?;
            Ok(InkExtent::Empty)
        };
        if pen.dashes.is_empty() {
            draw(path)?;
        } else if pen.dashes.contains(&0.)
            || dash_ink(path, pen.dash_offset, &pen.dashes, draw)? == InkExtent::Unknown
        {
            return Err(unsupported("zero-length or excessive dash pattern"));
        }
        Ok(())
    }

    fn fill(&mut self, state: State, path: &BezPath, paint: &Paint, rule: FillRule) -> Result<()> {
        if !path.is_finite() {
            return Err(unsupported("non-finite path"));
        }
        let bounds = state.clip.intersect(path.bounding_box());
        if bounds.is_zero_area() {
            return Ok(());
        }
        let Paint::Solid(color) = paint else {
            return Err(unsupported("gradient or pattern paint"));
        };
        if color.get_alpha() == 0. {
            return Ok(());
        }
        if rules::rectangle(path) {
            return self.rule(state, *color, bounds);
        }
        // Symmetric outlines can reach the same crossing a few ulps apart.
        // Such a strip has zero width or height at the six decimals emitted
        // below. Do not let a collapsed subdivision invalidate its neighbours,
        // or silently omit a mark consisting entirely of such strips.
        let mut collapsed = None;
        let mut painted = false;
        rules::decompose(path, rule, bounds, |r| {
            if r.width().min(r.height()) < 0.000_000_5 {
                collapsed = Some(r);
                return Ok(());
            }
            painted = true;
            self.rule(state, *color, r)
        })?;
        if let Some(r) = collapsed.filter(|_| !painted) {
            return self.rule(state, *color, r);
        }
        Ok(())
    }

    fn begin_put(&mut self, state: State, color: Color) -> Result<()> {
        if let Some(problem) = state.problem {
            return Err(unsupported(problem));
        }
        if color.get_alpha() < 1. {
            return Err(unsupported("partial alpha"));
        }
        self.blank = false;
        // PiCTeX saves the object in a box. An inner group keeps xcolor's
        // aftergroup reset inside that box, after the ink at shipout.
        self.tex.push_str("\\put {{");
        let (r, g, b) = (color.red(), color.green(), color.blue());
        match self.mode {
            PictexMode::Pure if (r, g, b) != (0, 0, 0) => {
                return Err(unsupported("color requires mode=color_package"))
            }
            PictexMode::Pure => {}
            PictexMode::ColorPackage => write!(self.tex, "\\color[RGB]{{{r},{g},{b}}}").unwrap(),
        }
        Ok(())
    }

    fn rule(&mut self, state: State, color: Color, r: Rect) -> Result<()> {
        // Bare paper can supply initial white, never a white overpaint.
        if self.blank && self.mode == PictexMode::Pure && color == Color::rgb(255, 255, 255) {
            return Ok(());
        }
        self.count += 1;
        if self.count > 100_000 {
            return Err(unsupported("picture exceeds 100000 TeX rules"));
        }
        if self.count.is_multiple_of(256) {
            operation::checkpoint()?;
        }
        dimension(r.width())?;
        dimension(r.height())?;
        self.begin_put(state, color)?;
        writeln!(
            self.tex,
            "\\vrule width {:.6}bp height {:.6}bp depth 0bp}}}} [lb] at {:.6}bp {:.6}bp",
            r.width(),
            r.height(),
            r.x0,
            r.y0
        )
        .unwrap();
        Ok(())
    }

    fn label(
        &mut self,
        state: State,
        glyphs: &[PublicationGlyph],
        text: &str,
        size: f64,
        color: Color,
        complex: bool,
    ) -> Result<()> {
        let mut ink = Rect::ZERO;
        let mut visible = false;
        let mut upright = true;
        let (x, y) = glyphs[0].position();
        let [sx, b, c, sy, _, _] = state.map.as_coeffs();
        for glyph in glyphs {
            operation::check()?;
            let path = glyph.outline.curves();
            if path.is_empty() {
                continue;
            }
            let map = state.map * Affine::new(glyph.transform.coeffs());
            let [scale_x, skew_y, skew_x, scale_y, _, _] = map.as_coeffs();
            upright &= scale_x > 0.
                && scale_y > 0.
                && skew_y == 0.
                && skew_x == 0.
                && (scale_x - scale_y).abs() < 1e-9
                && (glyph.position().1 - y).abs() < 1e-6;
            let bounds = (map * path).bounding_box();
            ink = if visible { ink.union(bounds) } else { bounds };
            visible = true;
        }
        if !visible || state.clip.intersect(ink).is_zero_area() {
            return Ok(());
        }
        if state.clip.intersect(ink) != ink {
            return Err(unsupported("clipped document text"));
        }
        if complex || !upright || sx <= 0. || b != 0. || c != 0. || (sx + sy).abs() > 1e-9 {
            return Err(unsupported("transformed or complex document text"));
        }
        let size = size * sx;
        dimension(size)?;
        let pos = state.map * Point::new(x, y);
        self.begin_put(state, color)?;
        // Document font metrics must not alter the reserved picture dimensions.
        write!(
            self.tex,
            "\\smash{{\\rlap{{\\fontsize{{{size:.6}bp}}{{{size:.6}bp}}\\selectfont "
        )
        .unwrap();
        literal(self.tex, text)?;
        writeln!(self.tex, "}}}}}}}} [Bl] at {:.6}bp {:.6}bp", pos.x, pos.y).unwrap();
        Ok(())
    }
}

fn literal(out: &mut String, text: &str) -> Result<()> {
    for (index, ch) in text.chars().enumerate() {
        if index != 0 && index.is_multiple_of(128) {
            operation::check()?;
            out.push_str("%\n");
        }
        out.push_str(match ch {
            '\\' => "\\textbackslash{}",
            '{' => "\\{",
            '}' => "\\}",
            '$' => "\\$",
            '&' => "\\&",
            '#' => "\\#",
            '^' => "\\textasciicircum{}",
            '_' => "\\_",
            '~' => "\\textasciitilde{}",
            '%' => "\\%",
            ' ' => "\\space{}",
            '<' => "\\textless{}",
            '>' => "\\textgreater{}",
            '|' => "\\textbar{}",
            ch if ch.is_ascii_graphic() => {
                out.push(ch);
                continue;
            }
            _ => {
                return Err(unsupported(
                    "non-ASCII or control character in document text",
                ))
            }
        });
    }
    Ok(())
}
