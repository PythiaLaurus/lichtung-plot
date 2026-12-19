//! Composite a repeating paint as one source. A cell owns a transparent
//! surface; only the resulting samples see the enclosing path's coverage,
//! clips and backdrop. Never flatten a cell against a fixed paper colour.
use std::collections::BTreeMap;

use super::{over, sk, Affine, Pixel, Rect, Result, Tile, TILE};
use crate::{output::postscript::plan::Cell, Error};
use kurbo::Point;

impl Tile {
    pub(super) fn pattern(
        &self,
        cell: &Cell<'_>,
        coverage: &sk::Mask,
        pixels: &mut [Pixel],
        touched: &mut [bool],
    ) -> Result<()> {
        let transform = self.css_to_pixel * cell.matrix;
        let inverse = transform.inverse();
        if !inverse.is_finite() {
            return Err(Error::Render(
                "unrepresentable PostScript tile transform".into(),
            ));
        }
        // Resolve the two local axes at the patch's actual sample density.
        // The cell origin is independent of both the crop and this tile.
        let [xx, yx, xy, yy, _, _] = transform.as_coeffs();
        let (width, height) = cell.size;
        let cols = axis(width * xx.hypot(yx))?;
        let rows = axis(height * xy.hypot(yy))?;
        let sx = f64::from(cols) / width;
        let sy = f64::from(rows) / height;

        // Bucket only the requested samples. A large transformed cell behind
        // a small clipped mark must not demand a cell-sized allocation.
        let mut requests = BTreeMap::new();
        for (index, &alpha) in coverage.data().iter().enumerate() {
            if alpha == 0 {
                continue;
            }
            let point = inverse * self.center(index);
            let col = address(point.x, width, cols);
            let row = address(point.y, height, rows);
            let block = (col / TILE * TILE, row / TILE * TILE);
            requests
                .entry(block)
                .or_insert_with(Vec::new)
                .push((index, col, row));
        }
        for ((left, top), samples) in requests {
            crate::operation::checkpoint()?;
            let size = sk::IntSize::from_wh((cols - left).min(TILE), (rows - top).min(TILE))
                .expect("requested cell block");
            let offset = Point::new(f64::from(left), f64::from(top));
            let block = Self {
                size,
                bounds: Rect::new(
                    offset.x / sx,
                    offset.y / sy,
                    f64::from(size.width()) / sx,
                    f64::from(size.height()) / sy,
                )?,
                css_to_pixel: Affine::translate(-offset.to_vec2())
                    * Affine::scale_non_uniform(sx, sy),
            };
            let count = (size.width() * size.height()) as usize;
            let mut source = vec![[0.; 4]; count];
            block.draw(&cell.marks, &mut source, &mut vec![false; count], false)?;
            for (index, col, row) in samples {
                let sample = source[((row - top) * size.width() + (col - left)) as usize];
                if sample[3] > 0. {
                    let factor = f64::from(coverage.data()[index]) / 255.;
                    over(&mut pixels[index], sample.map(|c| c * factor));
                    touched[index] = true;
                }
            }
        }
        Ok(())
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "finite nonnegative sample counts checked against u32 capacity"
)]
fn axis(length: f64) -> Result<u32> {
    if !(0.0..=f64::from(u32::MAX)).contains(&length) {
        return Err(Error::Render(
            "unrepresentable PostScript tile sampling extent".into(),
        ));
    }
    Ok((length.round() as u32).max(1))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Euclidean remainder maps to one nonnegative cell period"
)]
fn address(local: f64, period: f64, count: u32) -> u32 {
    ((local.rem_euclid(period) / period * f64::from(count)) as u32).min(count - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        coordinates::Affine2D,
        elements::Path2D,
        output::{
            postscript::plan::prepare, Format, PublicationItem as Item, PublicationPaint,
            PublicationPath,
        },
        style::{BlendMode, FillRule, Isolation},
        Color,
    };

    #[test]
    fn isolated_cell_group_is_applied_once_to_overlapping_shapes() -> Result<()> {
        // Use the same item iterator as a publication cell. The current
        // element front end only accepts flat paths inside a tile.
        let left = PublicationPath::from(Path2D::rect(0., 0., 6., 4.)?);
        let right = PublicationPath::from(Path2D::rect(2., 0., 6., 4.)?);
        let ink = PublicationPaint::Solid(Color::rgb(255, 0, 0).alpha(0.5)?);
        let fill = |path| Item::Fill {
            path,
            paint: &ink,
            rule: FillRule::NonZero,
            crisp_edges: false,
            layer: None,
        };
        let items = [
            Item::PushGroup {
                opacity: 0.5,
                blend: BlendMode::Normal,
                isolation: Isolation::Isolate,
            },
            fill(&left),
            fill(&right),
            Item::Pop,
        ];
        let marks = prepare(
            items.into_iter(),
            Rect::new(0., 0., 8., 4.)?,
            &Format::ps(),
            Affine2D::identity(),
        )?;
        assert!(marks[0].patch);
        let cell = Cell {
            size: (8., 4.),
            matrix: Affine::IDENTITY,
            marks,
        };
        let tile = Tile {
            size: sk::IntSize::from_wh(16, 4).unwrap(),
            bounds: Rect::new(0., 0., 16., 4.)?,
            css_to_pixel: Affine::IDENTITY,
        };
        let mut coverage = sk::Mask::new(16, 4).unwrap();
        coverage.data_mut().fill(255);
        let mut pixels = [[0., 0., 1., 1.]; 64];
        tile.pattern(&cell, &coverage, &mut pixels, &mut [false; 64])?;
        for (index, sample) in pixels.into_iter().enumerate() {
            // Two half-opacity paths overlap at 2..6. Group opacity
            // takes their combined alpha from 0.75 to 0.375 there.
            let expected = if (2..6).contains(&(index % 8)) {
                [96, 0, 159, 255]
            } else {
                [64, 0, 191, 255]
            };
            assert_eq!(sample.map(crate::render::raster::sample_byte), expected);
        }
        Ok(())
    }
}
