//! A coloured PDF tiling pattern retains a single cell, independent of
//! how many times it is used across the painted path.
use super::{
    numbers, Affine2D, Document, Name, Pass, PublicationPaint, PublicationPath, Rect, Ref, Stream,
};
use crate::output::pdf::{
    data,
    writer::types::{PaintType, TilingType},
};
use crate::{Error, Result};

impl Stream {
    pub(super) fn pattern(
        &mut self,
        doc: &mut Document,
        path: &PublicationPath,
        paint: &PublicationPaint,
        pass: Pass<'_>,
        transform: Affine2D,
    ) -> Result<()> {
        if matches!(pass, Pass::Stroke(style) if style.width == 0.) {
            return Ok(());
        }
        let mut cell = Stream::default();
        let (size, local) = match *paint {
            PublicationPaint::Hatch {
                angle,
                spacing,
                width,
                color,
                background,
                origin,
                transform: outer,
            } => {
                let local = Affine2D::rotate_degrees(angle)?
                    .then(Affine2D::translate(origin.0, origin.1)?)?
                    .then(outer.unwrap_or_default())?;
                if let Some(bg) = background {
                    cell.content.save_state();
                    cell.color(doc, bg, false)?;
                    cell.content
                        .op("re")
                        .operands(numbers([0., 0., spacing, spacing])?);
                    cell.content.fill_nonzero().restore_state();
                }
                // The exact clipped outline of the butt-ended hatch line.
                // Filling it avoids device stroke adjustment changing the
                // width (e.g. a 6 px band becoming 7 px in Ghostscript).
                let band = width.min(spacing);
                cell.color(doc, color, false)?;
                cell.content.op("re").operands(numbers([
                    0.,
                    (spacing - band) * 0.5,
                    spacing,
                    band,
                ])?);
                cell.content.fill_nonzero();
                ((spacing, spacing), local)
            }
            PublicationPaint::Tile(ref tile) => {
                if tile.items().len() == 0 {
                    return Err(Error::Render(
                        "PDF pattern tile has no frozen paths or image to paint".into(),
                    ));
                }
                let local = tile
                    .transform
                    .unwrap_or_default()
                    .then(Affine2D::translate(tile.origin.0, tile.origin.1)?)?;
                cell.to_page = local.then(transform)?.then(self.to_page)?;
                let bounds = Rect::new(0., 0., tile.size.0, tile.size.1)?;
                cell.items(doc, tile.items(), bounds, false)?;
                (tile.size, local)
            }
            _ => unreachable!("only repeating paints have a cell"),
        };
        let matrix = local.then(transform)?.then(self.initial)?;
        let id = cell.tiling_pattern(doc, size, matrix)?;
        let index = self.resources.patterns.len();
        self.resources.patterns.push(id);
        let stroke = matches!(pass, Pass::Stroke(_));
        self.content
            .op(if stroke { "CS" } else { "cs" })
            .operand(Name(b"Pattern"));
        self.content
            .op(if stroke { "SCN" } else { "scn" })
            .operand(Name(format!("P{index}").as_bytes()));
        pass.draw(&mut self.content, path)
    }

    fn tiling_pattern(
        self,
        doc: &mut Document,
        (width, height): (f64, f64),
        map: Affine2D,
    ) -> Result<Ref> {
        let matrix = numbers(map.coeffs())?;
        let [a, b, c, d, _, _] = matrix;
        if a * d - b * c == 0. {
            return Err(Error::Render("singular PDF pattern transform".into()));
        }
        let bounds = numbers([0., 0., width, height])?;
        if width <= 0. || height <= 0. {
            return Err(Error::Render("invalid PDF pattern dimensions".into()));
        }
        let bytes = self.content.finish();
        let id = doc.id()?;
        let mut pattern = doc.pdf.tiling_pattern(id, data(bytes.as_slice())?);
        pattern
            .paint_type(PaintType::Colored)
            .tiling_type(TilingType::NoDistortion);
        // The PDF cell BBox is also the clipping boundary. Wider pens and
        // children crossing an edge must not bleed into adjacent cells.
        pattern.insert(Name(b"BBox")).array().items(bounds);
        pattern.insert(Name(b"Matrix")).array().items(matrix);
        pattern
            .pair(Name(b"XStep"), width)
            .pair(Name(b"YStep"), height);
        self.resources.write(pattern.resources());
        Ok(id)
    }
}
