//! Local fallback for shadings outside TeX's representable range. Keep
//! the exact path clip and any enclosing vector groups on the PGF side.
use super::{Area, Gradient, SpreadMode, Writer};
use crate::{
    layout::{Rect, RootSize},
    output::{format::Encoding, PngSizing},
    render::{
        pixel_field::{allocate_rgba8_buffer, encode_rgba8_png},
        raster::sample_byte,
    },
    Color, Error, Result,
};
use std::borrow::Cow;

impl Gradient<'_> {
    pub(super) fn sample(&self, writer: &mut Writer<'_, '_>, area: &Area, why: &str) -> Result<()> {
        let Some(dpi) = writer
            .format
            .local_dpi()
            .filter(|_| writer.format.encoding == Encoding::PgfBundle)
        else {
            return Err(Error::Render(
                format!("{why}; local sampling requires pgf_bundle with graphics=mixed").into(),
            ));
        };
        let bounds = area.bounds;
        let [xx, yx, xy, yy, _, _] = area.to_page.coeffs();
        let size = RootSize::css(
            bounds.width() * xx.hypot(yx),
            bounds.height() * xy.hypot(yy),
        );
        let (width, height) = size.raster_dimensions(PngSizing::Dpi(dpi))?;
        let (width, height, mut data) =
            allocate_rgba8_buffer(width.max(1) as usize, height.max(1) as usize)?;
        let inverse = self.frame.inverse();
        let mut bytes = data.chunks_exact_mut(4);
        for row in 0..height {
            crate::operation::checkpoint()?;
            let y = bounds.y0 + (f64::from(row) + 0.5) * bounds.height() / f64::from(height);
            for column in 0..width {
                let x = bounds.x0 + (f64::from(column) + 0.5) * bounds.width() / f64::from(width);
                let t = self.parameter(inverse * kurbo::Point::new(x, y));
                if !t.is_finite() {
                    return Err(Error::Render("non-finite gradient sample".into()));
                }
                bytes.next().unwrap().copy_from_slice(&self.rgba(t));
            }
        }
        let name = writer
            .assets
            .insert(Cow::Owned(encode_rgba8_png(width, height, &data)?), "png");
        let rect = Rect::new(bounds.x0, bounds.y0, bounds.width(), bounds.height())?;
        super::super::bundle::place(writer.src, name, rect, area.map)
    }

    fn rgba(&self, t: f64) -> [u8; 4] {
        let t = match self.spread {
            SpreadMode::Pad => t,
            SpreadMode::Repeat => t.rem_euclid(1.),
            SpreadMode::Reflect => 1. - (t.rem_euclid(2.) - 1.).abs(),
        };
        let components = |ink: Color| {
            [
                f64::from(ink.red()) / 255.,
                f64::from(ink.green()) / 255.,
                f64::from(ink.blue()) / 255.,
                ink.get_alpha(),
            ]
        };
        let split = self.stops.partition_point(|s| s.offset() <= t);
        let left = self.stops[split.saturating_sub(1)];
        let start = components(left.color());
        if split == 0 || split == self.stops.len() {
            return start.map(sample_byte);
        }
        let right = self.stops[split];
        let end = components(right.color());
        let mix = (t - left.offset()) / (right.offset() - left.offset());
        std::array::from_fn(|i| sample_byte(start[i] + mix * (end[i] - start[i])))
    }
}
