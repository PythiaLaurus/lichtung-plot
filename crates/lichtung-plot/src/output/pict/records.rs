//! Big-endian QuickDraw v2 file records. All opcodes start on word boundaries.
use super::{failure, Bounds};
use crate::{operation, output::packbits, Result};

pub(super) struct Picture(Vec<u8>);

impl Picture {
    pub(super) fn new(frame: Bounds) -> Self {
        let mut file = Self(vec![0; 512]);
        file.words(&[0]);
        file.words(&frame);
        // VersionOp, extended HeaderOp, 96 pixels/inch in 16.16 fixed point.
        file.words(&[0x11, 0x02ff, 0x0c00, 0xfffe, 0, 96, 0, 96, 0]);
        file.words(&frame);
        file.words(&[0, 0]);
        file.clip(frame);
        file
    }

    pub(super) fn words(&mut self, words: &[u16]) {
        for w in words {
            self.0.extend_from_slice(&w.to_be_bytes());
        }
    }

    pub(super) fn clip(&mut self, rect: Bounds) {
        self.words(&[1, 10]);
        self.words(&rect);
    }

    pub(super) fn color(&mut self, rgb: [u8; 3]) {
        self.words(&[0x1a]);
        self.words(&rgb.map(|c| u16::from(c) * 257));
    }

    pub(super) fn rect(&mut self, rect: Bounds) {
        self.words(&[0x31]);
        self.words(&rect);
    }

    pub(super) fn finish(mut self) -> Vec<u8> {
        self.words(&[0xff]);
        // v2 readers ignore picSize; large pictures cannot use the v1 field.
        let size = u16::try_from(self.0.len() - 512).unwrap_or(0);
        self.0[512..514].copy_from_slice(&size.to_be_bytes());
        self.0
    }

    pub(super) fn bitmap(
        &mut self,
        dst: Bounds,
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
        // A PixMap has 14 bits of stride and signed 16-bit bounds. Partition
        // source and destination at common edges so no column is duplicated.
        let [top, left, bottom, right] = dst;
        let rows = height.div_ceil(32767);
        let cols = width.div_ceil(4095);
        let dx = usize::from(right - left);
        let dy = usize::from(bottom - top);
        if cols > dx || rows > dy {
            return Err(failure("PixMap tiles exceed destination grid"));
        }
        for row in 0..rows {
            let y0 = row * height / rows;
            let y1 = (row + 1) * height / rows;
            for col in 0..cols {
                let x0 = col * width / cols;
                let x1 = (col + 1) * width / cols;
                let edge = |i: usize, n: usize, len: usize| {
                    u16::try_from(i * len / n).expect("within signed destination")
                };
                let tile = [
                    top + edge(row, rows, dy),
                    left + edge(col, cols, dx),
                    top + edge(row + 1, rows, dy),
                    left + edge(col + 1, cols, dx),
                ];
                let lines = rgba[y0 * width * 4..y1 * width * 4]
                    .chunks_exact(width * 4)
                    .map(|line| &line[x0 * 4..x1 * 4]);
                self.direct(
                    tile,
                    u16::try_from(x1 - x0).expect("bounded tile width"),
                    lines,
                )?;
            }
        }
        Ok(())
    }

    fn direct<'a>(
        &mut self,
        dst: Bounds,
        width: u16,
        lines: impl ExactSizeIterator<Item = &'a [u8]>,
    ) -> Result<()> {
        let height = u16::try_from(lines.len()).expect("bounded tile height");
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
        for line in lines {
            operation::checkpoint()?;
            if pack == 1 {
                self.0.extend_from_slice(&[0, line[0], line[1], line[2]]);
                continue;
            }
            encoded.clear();
            for channel in 0..3 {
                plane.clear();
                plane.extend(line.chunks_exact(4).map(|pixel| pixel[channel]));
                packbits::encode_rle(&plane, &mut encoded);
            }
            if stride > 250 {
                self.words(&[u16::try_from(encoded.len())
                    .map_err(|_| failure("long PackBits row exceeds u16"))?]);
            } else {
                self.0.push(
                    u8::try_from(encoded.len())
                        .map_err(|_| failure("short PackBits row exceeds u8"))?,
                );
            }
            self.0.extend_from_slice(&encoded);
        }
        if !self.0.len().is_multiple_of(2) {
            self.0.push(0);
        }
        Ok(())
    }
}
