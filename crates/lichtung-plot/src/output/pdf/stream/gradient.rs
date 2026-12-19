//! A shading pattern is positioned relative to its content stream's initial
//! coordinates. Give each gradient mark its own local Form so the parent's
//! CTM (including placements and page conversion) applies exactly once.
mod function;
mod geometry;

use super::{numbers, path, Document, Stream};
use crate::output::pdf::{
    data,
    writer::{types::MaskType, Content, Finish, Name, Ref},
};
use crate::{
    output::{PublicationPaint, PublicationPath, PublicationStroke},
    style::{BlendMode, ColorStop, FillRule, SpreadMode},
    Error, Result,
};
use geometry::{Axis, Geometry};
use kurbo::Shape;

#[derive(Clone, Copy)]
pub(super) enum Pass<'a> {
    Fill(FillRule),
    Stroke(&'a PublicationStroke),
}

impl Pass<'_> {
    fn draw(self, content: &mut Content, path: &PublicationPath) -> Result<()> {
        if let Self::Stroke(style) = self {
            path::pen(content, style)?;
        }
        path::contours(content, path)?;
        match self {
            Self::Fill(rule) => path::fill(content, rule),
            Self::Stroke(_) => {
                content.stroke();
            }
        }
        Ok(())
    }
}

impl Stream {
    pub(super) fn paint_path(
        &mut self,
        doc: &mut Document,
        path: &PublicationPath,
        paint: &PublicationPaint,
        pass: Pass<'_>,
        layer: Option<&str>,
    ) -> Result<()> {
        if let PublicationPaint::Solid(color) = paint {
            self.color(doc, *color, matches!(pass, Pass::Stroke(_)))?;
            return pass.draw(&mut self.content, path);
        }
        self.gradient(doc, path, paint, pass)
            .map_err(|e| e.with_prefix(&format!("PDF layer {}", layer.unwrap_or("<unnamed>"))))
    }

    fn gradient(
        &mut self,
        doc: &mut Document,
        path: &PublicationPath,
        paint: &PublicationPaint,
        pass: Pass<'_>,
    ) -> Result<()> {
        let (axis, user_space, transform, spread, stops) = match *paint {
            PublicationPaint::Linear {
                start,
                end,
                user_space,
                transform,
                spread,
                ref stops,
            } => (
                Axis::Linear { start, end },
                user_space,
                transform,
                spread,
                stops,
            ),
            PublicationPaint::Radial {
                center,
                radius,
                focus,
                user_space,
                transform,
                spread,
                ref stops,
            } => (
                Axis::radial(center, radius, focus),
                user_space,
                transform,
                spread,
                stops,
            ),
            _ => return Err(Error::Render("PDF pattern paint is unsupported".into())),
        };
        let Some(last) = stops.last() else {
            return Ok(());
        };
        let bounds = path.curves().bounding_box();
        if bounds.width() == 0. || bounds.height() == 0. {
            if !user_space && stops.len() == 1 {
                return Err(Error::Render(
                    "single-stop gradient on a zero-area object box is ambiguous".into(),
                ));
            }
            if !user_space || matches!(pass, Pass::Fill(_)) {
                return Ok(());
            }
        }
        if matches!(pass, Pass::Stroke(style) if style.width == 0.) {
            return Ok(());
        }
        if stops.len() == 1 || matches!(axis, Axis::Linear { start, end } if start == end) {
            self.color(doc, last.color(), matches!(pass, Pass::Stroke(_)))?;
            return pass.draw(&mut self.content, path);
        }
        let geometry = Geometry::new(axis, bounds, user_space, transform, pass, spread, stops)?;
        let gradient = Gradient {
            geometry,
            stops,
            spread,
        };
        // Apply opacity to the isolated colour result. Attaching a soft
        // mask directly to a pattern fill can apply it twice in readers
        // that internally clip and paint the shading (Ghostscript).
        let opacity = gradient.opacity(doc)?;
        let form = gradient.form(doc, path, pass, opacity.is_some())?;
        if let Some(state) = opacity {
            self.apply_state(state);
        }
        self.object(form);
        Ok(())
    }
}

// PDF 1.7 readers can limit arrays to 8191 entries. Each stitched
// interval uses two /Encode entries. Bound both stops and repetitions.
const MAX_INTERVALS: u16 = 4095;

struct Gradient<'a> {
    geometry: Geometry,
    stops: &'a [ColorStop],
    spread: SpreadMode,
}

impl Gradient<'_> {
    fn shading(&self, doc: &mut Document, alpha: bool) -> Result<Ref> {
        let function = self.function(doc, alpha)?;
        let id = doc.id()?;
        let mut shading = doc.pdf.function_shading(id);
        self.geometry.write(&mut shading)?;
        if alpha {
            shading.color_space().device_gray();
        } else {
            shading.color_space().device_rgb();
        }
        shading.function(function).extend([true, true]);
        Ok(id)
    }

    // Straight RGB and opacity interpolate independently. The luminosity
    // mask covers the mark's whole envelope: the actual path, dash and edge
    // coverage are applied only once, by the colour pass.
    fn opacity(&self, doc: &mut Document) -> Result<Option<Ref>> {
        let alpha = self.stops[0].color().get_alpha();
        if self
            .stops
            .iter()
            .all(|s| s.color().get_alpha().to_bits() == alpha.to_bits())
        {
            return if alpha >= 1. {
                Ok(None)
            } else {
                doc.state(alpha, BlendMode::Normal).map(Some)
            };
        }
        let shade = self.shading(doc, true)?;
        let mask = doc.id()?;
        let mut content = Content::new();
        content.op("cm").operands(self.geometry.matrix);
        content.shading(Name(b"A"));
        let bytes = content.finish();
        let mut form = doc.pdf.form_xobject(mask, data(bytes.as_slice())?);
        form.insert(Name(b"BBox"))
            .array()
            .items(self.geometry.bounds);
        form.group()
            .transparency()
            .isolated(true)
            .color_space()
            .device_gray();
        form.resources().shadings().pair(Name(b"A"), shade);
        form.finish();
        let state = doc.id()?;
        doc.pdf
            .ext_graphics(state)
            .soft_mask()
            .subtype(MaskType::Luminosity)
            .group(mask);
        Ok(Some(state))
    }

    fn form(
        &self,
        doc: &mut Document,
        path: &PublicationPath,
        pass: Pass<'_>,
        isolated: bool,
    ) -> Result<Ref> {
        let shade = self.shading(doc, false)?;
        let pattern = doc.id()?;
        doc.pdf
            .shading_pattern(pattern)
            .shading_ref(shade)
            .insert(Name(b"Matrix"))
            .array()
            .items(self.geometry.matrix);
        let mut content = Content::new();
        let stroke = matches!(pass, Pass::Stroke(_));
        content
            .op(if stroke { "CS" } else { "cs" })
            .operand(Name(b"Pattern"));
        content
            .op(if stroke { "SCN" } else { "scn" })
            .operand(Name(b"Color"));
        pass.draw(&mut content, path)?;
        let bytes = content.finish();
        let id = doc.id()?;
        let mut form = doc.pdf.form_xobject(id, data(bytes.as_slice())?);
        form.insert(Name(b"BBox"))
            .array()
            .items(self.geometry.bounds);
        if isolated {
            form.group()
                .transparency()
                .isolated(true)
                .color_space()
                .device_rgb();
        }
        form.resources().patterns().pair(Name(b"Color"), pattern);
        Ok(id)
    }
}
