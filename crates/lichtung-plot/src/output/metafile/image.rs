//! Mixed GDI output. StretchDIB uses the same bottom-up BGR24 DIB as BMP.
//! Opaque supplied pictures keep their original pixels. Unsupported paint
//! samples only its own visible bounds against the actual frozen backdrop.
use super::{failure, rectangle, rectangular, ClipPath, Device, Painter};
use crate::{
    layout::{InkExtent, RootSize},
    operation,
    output::{
        format::BmpDepth, raster::bmp, ExportRegion, Format, PixelBuffer, PixelFormat, PngSizing,
        PublicationImage, RowOrder,
    },
    render::ink::geometry::{close_for_fill, contains, intersect_fill},
    style::FillRule,
    Color, Result,
};
use kurbo::{BezPath, Point, Rect, Shape};

pub(super) struct Dib {
    pub destination: Rect,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub operation: u32,
}

pub(super) fn paper_rgb(paper: Color, format: &Format) -> Result<Option<[u8; 3]>> {
    let alpha = paper.get_alpha();
    let rgb = [paper.red(), paper.green(), paper.blue()];
    if alpha <= 0. {
        return Ok(None);
    }
    if alpha >= 1. {
        return Ok(Some(rgb));
    }
    let matte = format
        .matte
        .ok_or_else(|| failure("translucent padding requires matte"))?;
    let back = [matte.red(), matte.green(), matte.blue()];
    Ok(Some(std::array::from_fn(|i| {
        crate::render::raster::sample_byte(
            (f64::from(rgb[i]) * alpha + f64::from(back[i]) * (1. - alpha)) / 255.,
        )
    })))
}

fn css(rect: Rect) -> Result<crate::layout::Rect> {
    crate::layout::Rect::new(rect.x0, rect.y0, rect.width(), rect.height())
}

impl<D: Device> Painter<'_, D> {
    pub(super) fn image(
        &mut self,
        image: &PublicationImage,
        rect: crate::layout::Rect,
    ) -> Result<()> {
        // Strict admission has already checked all effective image uses.
        let Some(dpi) = self.format.local_dpi() else {
            return Ok(());
        };
        let transform = self.state.transform;
        let path = transform * rectangle(rect).to_path(0.);
        let dest = path.bounding_box();
        if dest.intersect(self.state.clip).is_zero_area() {
            return Ok(());
        }
        let [xx, yx, xy, yy, _, _] = transform.as_coeffs();
        if !self.state.composite
            && xx > 0.
            && yy > 0.
            && xy == 0.
            && yx == 0.
            && image.mime_type() != "image/svg+xml"
            && self.masks.iter().all(|m| rectangular(&m.path).is_some())
        {
            let (width, height, rgba) = if let Some(field) = image.field() {
                let (width, height) = RootSize::css(dest.width(), dest.height())
                    .raster_dimensions(PngSizing::Dpi(dpi))?;
                field.bake_rgba8(width as usize, height as usize, rect.width(), rect.height())?
            } else {
                let (width, height, rgba) = image.decode_srgba8()?;
                let dim = |n| u32::try_from(n).map_err(|_| failure("image dimensions exceed u32"));
                (dim(width)?, dim(height)?, rgba)
            };
            if rgba.chunks_exact(4).all(|p| p[3] == 0) {
                return Ok(());
            }
            if rgba.chunks_exact(4).all(|p| p[3] == 255) {
                return self.dib(dest, width, height, rgba, 0x00cc_0020);
            }
        }
        self.local(&path, FillRule::NonZero)
    }

    pub(super) fn local(&mut self, path: &BezPath, rule: FillRule) -> Result<()> {
        let closed = close_for_fill(path);
        let mut bounds = path.bounding_box().intersect(self.state.clip);
        if bounds.is_zero_area() {
            return Ok(());
        }
        match intersect_fill(&closed, rule, css(bounds)?, &self.masks)? {
            InkExtent::Empty => return Ok(()),
            InkExtent::Bounds(r) => bounds = bounds.intersect(rectangle(r)),
            InkExtent::Unknown => {}
        }
        if bounds.is_zero_area() {
            return Ok(());
        }
        let dpi = self.format.local_dpi().ok_or_else(|| {
            failure("graphics=vector_only cannot express this paint or compositing group in classic GDI; select graphics=mixed")
        })?;
        let options = self
            .format
            .pixel_options(PngSizing::Dpi(dpi))
            .region(ExportRegion::rect(css(bounds - self.origin)?));
        let pixels = self.output.scene().pixels(&options, None)?;
        let mask = ClipPath { path: closed, rule };
        self.device.clip(&mask)?;
        self.composite(bounds, &mask, &pixels)?;
        self.device.restore()
    }

    // A sampled shape with holes must not replace the drawing outside its
    // support. WMF lacks path clips. A binary AND mask followed by OR with
    // the source preserves those holes without assuming a white background.
    fn composite(&mut self, bounds: Rect, mask: &ClipPath, pixels: &PixelBuffer) -> Result<()> {
        let (width, height) = (pixels.width(), pixels.height());
        let mut rgba = pixels.straight_rgba()?.into_owned();
        let shapes: Vec<_> = self
            .masks
            .iter()
            .chain([mask])
            .filter(|m| rectangular(&m.path).is_none())
            .collect();
        let mut clear = None;
        for (y, row) in (0..height).zip(rgba.chunks_exact_mut(width as usize * 4)) {
            operation::checkpoint()?;
            for (x, px) in (0..width).zip(row.chunks_exact_mut(4)) {
                let point = Point::new(
                    bounds.x0 + (f64::from(x) + 0.5) * bounds.width() / f64::from(width),
                    bounds.y0 + (f64::from(y) + 0.5) * bounds.height() / f64::from(height),
                );
                if px[3] == 0 || shapes.iter().any(|m| !contains(&m.path, m.rule, point)) {
                    let offset = (y as usize * width as usize + x as usize) * 4;
                    let mask = clear.get_or_insert_with(|| {
                        [0, 0, 0, 255].repeat(width as usize * height as usize)
                    });
                    mask[offset..offset + 4].fill(255);
                    px.copy_from_slice(&[0, 0, 0, 255]);
                } else if px[3] != 255 {
                    return Err(failure("partial alpha on an unknown background requires an opaque matte or a format with alpha"));
                }
            }
        }
        let operation = if let Some(mask) = clear {
            self.dib(bounds, width, height, mask, 0x0088_00c6)?; // SRCAND
            0x00ee_0086 // SRCPAINT
        } else {
            0x00cc_0020
        }; // SRCCOPY
        self.dib(bounds, width, height, rgba, operation)
    }

    fn dib(
        &mut self,
        destination: Rect,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        operation: u32,
    ) -> Result<()> {
        let pixels = PixelBuffer::new(
            rgba,
            width,
            height,
            PixelFormat::Rgba8,
            RowOrder::TopDown,
            None,
        );
        let mut data = bmp::encode(&pixels, BmpDepth::Rgb24)?;
        data.drain(..14);
        self.device.bitmap(Dib {
            destination,
            width,
            height,
            data,
            operation,
        })
    }
}
