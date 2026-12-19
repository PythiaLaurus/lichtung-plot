//! Big-endian QuickDraw v2 file records. All opcodes start on word boundaries.
use super::{failure, Bounds, Region};
use crate::{operation, output::packbits, Result};

pub(super) struct Picture {
    bytes: Vec<u8>,
    bottom: u16,
}

impl Picture {
    pub(super) fn new(frame: Bounds) -> Self {
        let mut file = Self {
            bytes: vec![0; 512],
            bottom: frame[2],
        };
        file.words(&[0]);
        file.words(&frame);
        // VersionOp, extended HeaderOp, 96 pixels/inch in 16.16 fixed point.
        file.words(&[0x11, 0x02ff, 0x0c00, 0xfffe, 0, 96, 0, 96, 0]);
        file.words(&frame);
        file.words(&[0, 0]);
        file.clip(frame);
        file
    }

    fn words(&mut self, words: &[u16]) {
        for w in words {
            self.bytes.extend_from_slice(&w.to_be_bytes());
        }
    }

    fn clip(&mut self, rect: Bounds) {
        self.words(&[1, 10]);
        self.words(&rect);
    }

    pub(super) fn color(&mut self, rgb: [u8; 3]) {
        self.words(&[0x1a]);
        self.words(&rgb.map(|c| u16::from(c) * 257));
    }

    pub(super) fn rect(&mut self, rect: Bounds) {
        // ImageIO uses the background colour for PaintRect. FillRect
        // with the solid default fill pattern uses RGBFgCol.
        self.words(&[0x34]);
        self.words(&rect);
    }

    pub(super) fn finish(mut self) -> Vec<u8> {
        self.words(&[0xff]);
        // v2 readers ignore picSize; large pictures cannot use the v1 field.
        let size = u16::try_from(self.bytes.len() - 512).unwrap_or(0);
        self.bytes[512..514].copy_from_slice(&size.to_be_bytes());
        self.bytes
    }

    pub(super) fn bitmap(
        &mut self,
        dst: Bounds,
        mask: &Region,
        width: usize,
        height: usize,
        rgba: &[u8],
    ) -> Result<()> {
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
        {
            return Err(failure("invalid PixMap dimensions or buffer"));
        }
        // ImageIO copies a PixMap at its source size, even when dstRect
        // specifies scaling. Resolve the grid before cropping or tiling.
        let samples = Samples {
            dst,
            width,
            height,
            rgba,
        };
        mask.rectangles(|[top, mut left, bottom, right]| {
            while left < right {
                operation::checkpoint()?;
                // A 32-bit PixMap has 14 bits of stride.
                let end = right.min(left + 4095);
                let mut limit = bottom;
                // With a nonzero x offset, a copy reaching the bottom of
                // the frame stops ImageIO playback, including later marks.
                if left != 0 && bottom == self.bottom {
                    limit -= 1;
                }
                if top < limit {
                    self.direct([top, left, limit, end], &samples)?;
                }
                if limit < bottom {
                    self.last_row(limit, left, end, &samples);
                }
                left = end;
            }
            Ok(())
        })
    }

    fn last_row(&mut self, y: u16, mut x: u16, right: u16, samples: &Samples<'_>) {
        while x < right {
            let rgb = samples.pixel(x, y);
            let mut end = x + 1;
            while end < right && samples.pixel(end, y) == rgb {
                end += 1;
            }
            self.color(rgb);
            self.rect([y, x, y + 1, end]);
            x = end;
        }
    }

    fn direct(&mut self, dst: Bounds, samples: &Samples<'_>) -> Result<()> {
        let [top, left, bottom, right] = dst;
        let width = right - left;
        let height = bottom - top;
        let src = [0, 0, height, width];
        let stride = width * 4;
        let pack = if stride < 8 { 1 } else { 4 };
        self.words(&[0x9a, 0, 255, 0x8000 | stride]);
        self.words(&src);
        // pmVersion, packType, packSize, resolution, RGBDirect, 32-bit,
        // three 8-bit components, planeBytes, pmTable, pmReserved.
        self.words(&[0, pack, 0, 0, 96, 0, 96, 0, 16, 32, 3, 8, 0, 0, 0, 0, 0, 0]);
        self.words(&src);
        self.words(&dst);
        self.words(&[0]); // srcCopy
        let mut plane = Vec::with_capacity(usize::from(width));
        let mut encoded = Vec::with_capacity(usize::from(stride));
        let mut line = Vec::with_capacity(usize::from(width));
        for y in top..bottom {
            operation::checkpoint()?;
            if pack == 1 {
                self.bytes.push(0);
                self.bytes.extend_from_slice(&samples.pixel(left, y));
                continue;
            }
            line.clear();
            line.extend((left..right).map(|x| samples.pixel(x, y)));
            encoded.clear();
            for channel in 0..3 {
                plane.clear();
                plane.extend(line.iter().map(|pixel| pixel[channel]));
                packbits::encode_rle(&plane, &mut encoded);
            }
            if stride > 250 {
                self.words(&[u16::try_from(encoded.len())
                    .map_err(|_| failure("long PackBits row exceeds u16"))?]);
            } else {
                self.bytes.push(
                    u8::try_from(encoded.len())
                        .map_err(|_| failure("short PackBits row exceeds u8"))?,
                );
            }
            self.bytes.extend_from_slice(&encoded);
        }
        if !self.bytes.len().is_multiple_of(2) {
            self.bytes.push(0);
        }
        Ok(())
    }
}

struct Samples<'a> {
    dst: Bounds,
    width: usize,
    height: usize,
    rgba: &'a [u8],
}

impl Samples<'_> {
    fn pixel(&self, x: u16, y: u16) -> [u8; 3] {
        let [top, left, bottom, right] = self.dst;
        let (dx, dy) = (right - left, bottom - top);
        let (x, y) = (x - left, y - top);
        if usize::from(dx) == self.width && usize::from(dy) == self.height {
            let i = (usize::from(y) * self.width + usize::from(x)) * 4;
            return [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]];
        }
        // Average opaque samples over each destination pixel. Express
        // overlap in integer units of 1/destination_length source pixels.
        let mut sums = [0_u64; 3];
        for (sy, wy) in overlaps(y, dy, self.height) {
            for (sx, wx) in overlaps(x, dx, self.width) {
                let i = (sy * self.width + sx) * 4;
                for (sum, &channel) in sums.iter_mut().zip(&self.rgba[i..i + 3]) {
                    *sum += u64::from(channel) * wx * wy;
                }
            }
        }
        let weight = (self.width * self.height) as u64;
        sums.map(|sum| u8::try_from((sum + weight / 2) / weight).expect("weighted byte average"))
    }
}

fn overlaps(index: u16, dst: u16, src: usize) -> impl Iterator<Item = (usize, u64)> {
    let step = u64::from(dst);
    let start = u64::from(index) * src as u64;
    let end = start + src as u64;
    (start / step..end.div_ceil(step)).map(move |i| {
        let weight = end.min((i + 1) * step) - start.max(i * step);
        (usize::try_from(i).expect("within source"), weight)
    })
}
