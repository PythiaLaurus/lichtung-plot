//! Repeat a frozen cell in its own coordinate system. PGF driver patterns
//! cannot carry nested resources on every driver; a clipped TeX box can.
use std::io::Write;

use super::{path, Area, Frame, Paint, Writer, BP};
use crate::{coordinates::Affine2D, layout, operation, output::PublicationTile, Error, Result};
use kurbo::{Affine, Point, Rect, Shape};

// Bound expansion before emitting anything, including products of nested cells.
fn periods(lo: f64, hi: f64, step: f64) -> Result<std::ops::Range<i32>> {
    let first = (lo / step).floor();
    let end = (hi / step).ceil();
    if !(first >= f64::from(i32::MIN)
        && end <= f64::from(i32::MAX)
        && end > first
        && end - first <= 65_536.)
    {
        return Err(Error::Render(
            "PGF pattern exceeds the supported range of periods".into(),
        ));
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "checked integral limits above"
    )]
    Ok(first as i32..end as i32)
}

fn extent(frame: Affine, bounds: Rect) -> Result<Rect> {
    let inverse = frame.inverse();
    if !inverse.is_finite() {
        return Err(Error::Render("non-invertible PGF pattern transform".into()));
    }
    Ok(inverse.transform_rect_bbox(bounds))
}

pub(super) fn fill_rect(src: &mut Vec<u8>, ink: crate::Color, area: &Area) -> Result<()> {
    writeln!(src, r"\begin{{pgfscope}}%")?;
    path::color(src, ink, false)?;
    path::curves(src, &area.bounds.to_path(0.), area.map)?;
    writeln!(src, r"\pgfusepath{{fill}}\end{{pgfscope}}%")?;
    Ok(())
}

pub(super) fn hatch(src: &mut Vec<u8>, paint: &Paint, area: &Area) -> Result<()> {
    let Paint::Hatch {
        angle,
        spacing,
        width,
        color,
        background,
        origin,
        transform,
    } = *paint
    else {
        unreachable!()
    };
    let frame = Affine::new(transform.unwrap_or_default().coeffs())
        * Affine::translate(origin)
        * Affine::rotate(angle.to_radians());
    let bounds = extent(frame, area.bounds)?;
    if let Some(bg) = background {
        fill_rect(src, bg, area)?;
    }
    if width >= spacing {
        return fill_rect(src, color, area);
    }
    // A single compound fill applies the band's opacity only once. Join
    // adjacent cells along a line so there are no internal end seams.
    path::color(src, color, false)?;
    for row in periods(bounds.y0, bounds.y1, spacing)? {
        operation::check()?;
        let top = f64::from(row) * spacing + (spacing - width) * 0.5;
        let rect = Rect::new(bounds.x0, top, bounds.x1, top + width);
        path::curves(src, &rect.to_path(0.), area.map * frame)?;
    }
    writeln!(src, r"\pgfusepath{{fill}}%")?;
    Ok(())
}

impl<'a> Writer<'_, 'a> {
    pub(super) fn tile(&mut self, tile: &'a PublicationTile, area: &Area) -> Result<()> {
        if tile.items().len() == 0 {
            // Freezing skips hidden and zero-opacity children.
            return Ok(());
        }
        let placement = tile
            .transform
            .unwrap_or_default()
            .then(Affine2D::translate(tile.origin.0, tile.origin.1)?)?;
        self.repeat_cell(tile.items(), tile.size, placement, area)
    }

    fn repeat_cell(
        &mut self,
        items: impl Iterator<Item = super::Item<'a>>,
        (width, height): (f64, f64),
        placement: Affine2D,
        area: &Area,
    ) -> Result<()> {
        let frame = Affine::new(placement.coeffs());
        let bounds = extent(frame, area.bounds)?;
        let columns = periods(bounds.x0, bounds.x1, width)?;
        let rows = periods(bounds.y0, bounds.y1, height)?;
        let copies =
            area.copies * f64::from(columns.end - columns.start) * f64::from(rows.end - rows.start);
        if copies > 65_536. {
            return Err(Error::Render(
                "PGF pattern exceeds 65536 visible cell placements".into(),
            ));
        }

        // Local assignments let nested tiles share one box register. The
        // inner picture has its own bounding box for transparency groups.
        writeln!(
            self.src,
            r"\ifdefined\lichtungcellbox\else\csname newbox\endcsname\lichtungcellbox\fi%"
        )?;
        writeln!(
            self.src,
            r"\setbox\lichtungcellbox=\hbox{{\pgfinterruptpicture\begin{{pgfpicture}}%"
        )?;
        path::rectangle(self.src, 0., 0., width * BP, height * BP)?;
        writeln!(self.src, r"\pgfusepath{{use as bounding box}}%")?;
        path::rectangle(self.src, 0., 0., width * BP, height * BP)?;
        writeln!(self.src, r"\pgfusepath{{clip}}%")?;
        let cell = Frame {
            clip: layout::Rect::new(0., 0., width, height)?,
            sheet: Affine::new([BP, 0., 0., -BP, 0., height * BP]),
            to_page: placement.then(area.to_page)?,
            copies,
        };
        self.paint(items, cell, None)?;
        writeln!(self.src, r"\end{{pgfpicture}}\endpgfinterruptpicture}}%")?;
        let map = area.map * frame;
        let [a, b, c, d, _, _] = map.as_coeffs();
        for row in rows {
            for col in columns.clone() {
                operation::check()?;
                let origin =
                    map * Point::new(f64::from(col) * width, (f64::from(row) + 1.) * height);
                writeln!(self.src, r"\begin{{pgfscope}}%")?;
                path::matrix(self.src, [a / BP, b / BP, -c / BP, -d / BP], origin)?;
                writeln!(
                    self.src,
                    r"\pgftext[left,bottom]{{\copy\lichtungcellbox}}\end{{pgfscope}}%"
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        elements::Path2D,
        output::{Format, PublicationItem as Item, PublicationPath},
        style::{BlendMode, FillRule, Isolation},
        Color,
    };

    #[test]
    fn cell_keeps_balanced_group_opacity_around_overlapping_paths() -> Result<()> {
        let mut src = Vec::new();
        let mut assets = super::super::bundle::Assets::default();
        let format = Format::pgf();
        let red = Paint::Solid(Color::rgb(255, 0, 0));
        let blue = Paint::Solid(Color::rgb(0, 0, 255));
        let left = PublicationPath::from(Path2D::rect(0., 0., 12., 16.)?);
        let right = PublicationPath::from(Path2D::rect(4., 0., 12., 16.)?);
        let items = [
            Item::PushGroup {
                opacity: 0.5,
                blend: BlendMode::Normal,
                isolation: Isolation::Isolate,
            },
            Item::Fill {
                path: &left,
                paint: &red,
                rule: FillRule::NonZero,
                crisp_edges: false,
                layer: None,
            },
            Item::Fill {
                path: &right,
                paint: &blue,
                rule: FillRule::NonZero,
                crisp_edges: false,
                layer: None,
            },
            Item::Pop,
        ];
        let bounds = Rect::new(0., 0., 192., 192.);
        let area = Area {
            bounds,
            object: bounds,
            map: Affine::new([BP, 0., 0., -BP, 0., 144.]),
            to_page: Affine2D::identity(),
            copies: 1.,
        };
        writeln!(src, r"\begin{{pgfpicture}}%")?;
        path::rectangle(&mut src, 0., 0., 144., 144.)?;
        writeln!(src, r"\pgfusepath{{use as bounding box}}%")?;
        Writer {
            src: &mut src,
            assets: &mut assets,
            format: &format,
        }
        .repeat_cell(items.into_iter(), (16., 16.), Affine2D::identity(), &area)?;
        writeln!(src, r"\end{{pgfpicture}}%")?;
        let source = String::from_utf8(src).unwrap();
        let (cell, placements) = source.split_once(r"\endpgfinterruptpicture").unwrap();
        let (_, group) = cell.split_once(r"\begin{pgftransparencygroup}").unwrap();
        let (inside, _) = group.split_once(r"\end{pgftransparencygroup}").unwrap();
        assert_eq!(inside.matches(r"\pgfusepath{fill}").count(), 2);
        assert_eq!(cell.matches(r"\pgfsetfillopacity{0.5}").count(), 1);
        assert!(!placements.contains("opacity"));
        Ok(())
    }
}
