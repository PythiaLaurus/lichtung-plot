//! All strings in the PostScript program are device-owned. No user text,
//! identifiers, or font file names are interpolated into executable code.
use super::{Mark, Source};
use crate::{
    composition::ImageRendering,
    output::{PrintText, PublicationGlyph, PublicationStroke},
    style::{FillRule, LineCap, LineJoin},
    Color, Error, Result,
};
use kurbo::{Affine, BezPath, PathEl, Point, Shape};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Stream(pub String);

pub(super) fn number(v: f64) -> Result<f64> {
    if v != 0. && !(f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&v.abs()) {
        return Err(Error::Render(
            format!("unrepresentable PostScript operand {v}").into(),
        ));
    }
    Ok(v)
}

impl Stream {
    pub fn color(&mut self, c: Color) {
        let [r, g, b] = [c.red(), c.green(), c.blue()].map(|n| f64::from(n) / 255.);
        writeln!(self.0, "{r} {g} {b} setrgbcolor").unwrap();
    }

    pub fn concat(&mut self, map: [f64; 6]) -> Result<()> {
        self.matrix(map)?;
        self.0.push_str(" concat\n");
        Ok(())
    }

    pub(super) fn matrix(&mut self, map: [f64; 6]) -> Result<()> {
        self.0.push('[');
        for x in map {
            write!(self.0, "{} ", number(x)?).unwrap();
        }
        self.0.push(']');
        Ok(())
    }

    fn path(&mut self, curves: &BezPath) -> Result<()> {
        self.0.push_str("newpath\n");
        let mut start = Point::ZERO;
        let mut current = start;
        for elem in curves.iter() {
            crate::operation::check()?;
            match elem {
                PathEl::MoveTo(p) => {
                    writeln!(self.0, "{} {} moveto", number(p.x)?, number(p.y)?).unwrap();
                    start = p;
                    current = p;
                }
                PathEl::LineTo(p) => {
                    writeln!(self.0, "{} {} lineto", number(p.x)?, number(p.y)?).unwrap();
                    current = p;
                }
                PathEl::QuadTo(q, p) => {
                    self.cubic(current.lerp(q, 2. / 3.), p.lerp(q, 2. / 3.), p)?;
                    current = p;
                }
                PathEl::CurveTo(a, b, p) => {
                    self.cubic(a, b, p)?;
                    current = p;
                }
                PathEl::ClosePath => {
                    self.0.push_str("closepath\n");
                    current = start;
                }
            }
        }
        Ok(())
    }

    fn cubic(&mut self, a: Point, b: Point, p: Point) -> Result<()> {
        for v in [a.x, a.y, b.x, b.y, p.x, p.y] {
            write!(self.0, "{} ", number(v)?).unwrap();
        }
        self.0.push_str("curveto\n");
        Ok(())
    }

    fn pen(&mut self, s: &PublicationStroke) -> Result<()> {
        let cap = match s.cap {
            LineCap::Butt => 0,
            LineCap::Round => 1,
            LineCap::Square => 2,
        };
        let join = match s.join {
            LineJoin::Miter => 0,
            LineJoin::Round => 1,
            LineJoin::Bevel => 2,
        };
        writeln!(
            self.0,
            "{} setlinewidth {} setmiterlimit {cap} setlinecap {join} setlinejoin",
            number(s.width)?,
            number(s.miter_limit)?
        )
        .unwrap();
        self.0.push('[');
        for &dash in &s.dashes {
            write!(self.0, "{} ", number(dash)?).unwrap();
        }
        writeln!(self.0, "] {} setdash", number(s.dash_offset)?).unwrap();
        Ok(())
    }

    pub fn vector(&mut self, mark: &Mark<'_>, text: PrintText, in_cell: bool) -> Result<()> {
        self.0.push_str("gsave\n");
        for mask in &*mark.clips {
            self.path(&mask.path)?;
            self.0.push_str(match mask.rule {
                FillRule::EvenOdd => "eoclip newpath\n",
                FillRule::NonZero => "clip newpath\n",
            });
        }
        match &mark.source {
            Source::Path {
                curves,
                map,
                ink,
                pen,
                rule,
                ..
            } => {
                self.ink(ink, curves, *map, text)?;
                if let Some(style) = pen {
                    self.concat(map.as_coeffs())?;
                    self.pen(style)?;
                    self.path(curves)?;
                    self.0.push_str("stroke\n");
                } else {
                    let mut path = *map * curves;
                    crate::output::page::bound_rectangle(&mut path, mark.bounds);
                    self.path(&path)?;
                    self.0.push_str(match rule {
                        FillRule::EvenOdd => "eofill\n",
                        FillRule::NonZero => "fill\n",
                    });
                }
            }
            Source::Text {
                font,
                glyphs,
                map,
                color,
            } => {
                self.color(*color);
                if text == PrintText::Embedded {
                    if font.embedding_bytes().is_none() || !font.allows_subsetting() {
                        let layer = mark.layer.unwrap_or("<unnamed>");
                        let message = format!("text=embedded: layer {layer} requires permission for a printable font subset");
                        return Err(Error::Render(message.into()));
                    }
                    for chunk in glyphs.chunks(255) {
                        self.font(chunk, *map)?;
                    }
                } else {
                    for glyph in *glyphs {
                        self.path(
                            &(*map
                                * Affine::new(glyph.transform.coeffs())
                                * glyph.outline.curves()),
                        )?;
                        self.0.push_str("fill\n");
                    }
                }
            }
            Source::Image {
                width,
                height,
                rgba,
                placement,
                sampling,
                ..
            } => {
                self.concat(placement.as_coeffs())?;
                let interpolate = *sampling == ImageRendering::Auto;
                if in_cell {
                    self.cell_image(*width, *height, rgba, interpolate)?;
                } else {
                    self.image(*width, *height, rgba, interpolate)?;
                }
            }
            Source::Group { .. } => unreachable!("isolated group in vector stream"),
        }
        self.0.push_str("grestore\n");
        Ok(())
    }

    // One 8-bit Type 3 font per run chunk. The character program is in
    // design units; each show uses the actual shaped position and matrix.
    fn font(&mut self, glyphs: &[PublicationGlyph], map: Affine) -> Result<()> {
        let bounds = glyphs
            .iter()
            .map(|g| g.outline.curves().bounding_box())
            .reduce(|a, b| a.union(b))
            .unwrap_or_default();
        self.0.push_str(
            "save\n/LPFont 10 dict begin\n/FontType 3 def\n/FontMatrix [1 0 0 1 0 0] def\n",
        );
        writeln!(
            self.0,
            "/FontBBox [{} {} {} {}] def",
            bounds.x0, bounds.y0, bounds.x1, bounds.y1
        )
        .unwrap();
        self.0
            .push_str("/Encoding 256 array def\n0 1 255 { Encoding exch /.notdef put } for\n");
        let mut codes = std::collections::BTreeMap::new();
        let mut subset = Vec::new();
        for glyph in glyphs {
            if let std::collections::btree_map::Entry::Vacant(entry) = codes.entry(glyph.glyph_id) {
                subset.push(glyph);
                let code = subset.len();
                entry.insert(code);
                writeln!(self.0, "Encoding {code} /g{} put", glyph.glyph_id).unwrap();
            }
        }
        self.0.push_str("/Glyphs [ { 0 0 setcharwidth }\n");
        for g in subset {
            self.0.push_str("{ 0 0 setcharwidth\n");
            self.path(&g.outline.curves())?;
            self.0.push_str("fill } bind\n");
        }
        self.0.push_str("] def\n/BuildChar { exch /Glyphs get exch get exec } bind def\ncurrentdict end definefont setfont\n");
        for g in glyphs {
            self.0.push_str("gsave\n");
            self.concat((map * Affine::new(g.transform.coeffs())).as_coeffs())?;
            writeln!(
                self.0,
                "0 0 moveto <{:02x}> show grestore",
                codes[&g.glyph_id]
            )
            .unwrap();
        }
        self.0.push_str("restore\n");
        Ok(())
    }

    // PaintProc may run repeatedly after the interpreter has consumed
    // the page stream. Use literal RGB strings below the 65535-byte
    // PostScript string limit and restart their cursor on every invocation.
    fn cell_image(&mut self, w: usize, h: usize, rgba: &[u8], interpolate: bool) -> Result<()> {
        const BLOCK: usize = 16_384 * 4;
        self.0.push_str("/DeviceRGB setcolorspace\n2 dict begin\n");
        writeln!(
            self.0,
            "/data {} array def /indexRGB 0 def",
            rgba.len().div_ceil(BLOCK)
        )
        .unwrap();
        for (index, block) in rgba.chunks(BLOCK).enumerate() {
            crate::operation::checkpoint()?;
            writeln!(self.0, "data {index} <").unwrap();
            self.rgb(block);
            self.0.push_str("> put\n");
        }
        writeln!(
            self.0,
            "<< /ImageType 1 /Width {w} /Height {h} /ImageMatrix [{w} 0 0 {h} 0 0]"
        )
        .unwrap();
        writeln!(
            self.0,
            "/BitsPerComponent 8 /Decode [0 1 0 1 0 1] /Interpolate {interpolate}"
        )
        .unwrap();
        self.0.push_str(
            "/DataSource { data indexRGB get /indexRGB indexRGB 1 add def } >> image\nend\n",
        );
        Ok(())
    }

    // A Level 3 explicit binary mask leaves gaps between painted samples
    // untouched. Rows alternate mask then RGB (InterleaveType 2).
    pub fn image(&mut self, w: usize, h: usize, rgba: &[u8], interpolate: bool) -> Result<()> {
        let masked = rgba.chunks_exact(4).any(|p| p[3] == 0);
        let geometry = format!("/Width {w} /Height {h} /ImageMatrix [{w} 0 0 {h} 0 0]");
        self.0.push_str("/DeviceRGB setcolorspace\n");
        if masked {
            writeln!(self.0,"<< /ImageType 3 /InterleaveType 2\n/MaskDict << /ImageType 1 {geometry} /BitsPerComponent 1 /Decode [0 1] >>\n/DataDict").unwrap();
        }
        writeln!(self.0,"<< /ImageType 1 {geometry} /BitsPerComponent 8 /Decode [0 1 0 1 0 1]\n/Interpolate {interpolate} /DataSource currentfile /ASCIIHexDecode filter >>{} image",if masked{" >>"}else{""}).unwrap();
        for row in rgba.chunks_exact(4 * w) {
            crate::operation::checkpoint()?;
            if masked {
                for (index, chunk) in row.chunks(32).enumerate() {
                    if index > 0 && index.is_multiple_of(48) {
                        self.0.push('\n');
                    }
                    let mut byte = 0;
                    for (bit, pixel) in chunk.chunks_exact(4).enumerate() {
                        if pixel[3] == 0 {
                            byte |= 128 >> bit;
                        }
                    }
                    self.hex(byte);
                }
                self.0.push('\n');
            }
            self.rgb(row);
        }
        self.0.push_str(">\n");
        Ok(())
    }

    fn rgb(&mut self, rgba: &[u8]) {
        for chunk in rgba.chunks(64) {
            for pixel in chunk.chunks_exact(4) {
                for &v in &pixel[..3] {
                    self.hex(v);
                }
            }
            self.0.push('\n');
        }
    }

    fn hex(&mut self, byte: u8) {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        self.0.push(char::from(DIGITS[usize::from(byte >> 4)]));
        self.0.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
}
