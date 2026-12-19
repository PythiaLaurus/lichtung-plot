//! Big-endian PSD v1 sections. Reserve length fields in place so a channel
//! needs only a scanline of scratch space, including for non-seekable clients.
use super::{operation, Arc, Content, Error, IntRect, Layer, PsdCompression, Result};
use crate::output::packbits::encode_rle;

// Little CMS built-in sRGB v4 profile. Its cprt tag reads
// "No copyright, use freely". Freeze the creation timestamp for repeatability.
const SRGB: &[u8; 588] = include_bytes!("srgb.icc");

pub(super) fn check_size(len: usize) -> Result<()> {
    if len > i32::MAX as usize {
        return Err(Error::Render("PSD v1 file exceeds the 2 GiB limit".into()));
    }
    Ok(())
}

fn reserve(out: &mut Vec<u8>, len: usize) -> Result<()> {
    check_size(out.len().saturating_add(len))?;
    out.try_reserve(len)
        .map_err(|error| Error::Render(format!("PSD storage: {error}").into()))
}

fn length(out: &mut [u8], pos: usize, n: usize) -> Result<()> {
    let n = u32::try_from(n).map_err(|_| Error::Render("PSD section exceeds u32".into()))?;
    out[pos..pos + 4].copy_from_slice(&n.to_be_bytes());
    Ok(())
}

fn header(rect: IntRect, dpi: Option<u32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(700);
    out.extend_from_slice(b"8BPS\0\x01");
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&rect.height().to_be_bytes());
    out.extend_from_slice(&rect.width().to_be_bytes());
    out.extend_from_slice(&[0, 8, 0, 3]); // 8-bit RGB
    out.extend_from_slice(&0u32.to_be_bytes()); // color mode data
    let resources = 12 + 588u32 + if dpi.is_some() { 28 } else { 0 };
    out.extend_from_slice(&resources.to_be_bytes());
    out.extend_from_slice(b"8BIM\x04\x0f\0\0");
    out.extend_from_slice(&588u32.to_be_bytes());
    out.extend_from_slice(SRGB);
    if let Some(dpi) = dpi {
        out.extend_from_slice(b"8BIM\x03\xed\0\0");
        out.extend_from_slice(&16u32.to_be_bytes());
        for _ in 0..2 {
            out.extend_from_slice(&dpi.to_be_bytes());
            out.extend_from_slice(&[0, 1, 0, 1]); // pixels/inch; inches
        }
    }
    out
}

#[derive(Clone, Copy)]
enum Record<'a> {
    Pixels(IntRect, &'a [u8]),
    Folder(u8, Option<(IntRect, &'a [u8])>),
    Divider,
}

struct Plane<'a> {
    length_at: usize,
    rect: Option<IntRect>,
    samples: &'a [u8],
    channel: Option<usize>,
}

#[derive(Default)]
struct Records<'a> {
    planes: Vec<Plane<'a>>,
    count: i16,
}

impl<'a> Records<'a> {
    fn layers(&mut self, out: &mut Vec<u8>, layers: &'a [Layer]) -> Result<()> {
        for layer in layers {
            match &layer.content {
                Content::Pixels(bytes) => {
                    self.record(out, &layer.name, Record::Pixels(layer.rect, bytes))?;
                }
                Content::Group {
                    opacity,
                    mask,
                    children,
                } => {
                    self.record(out, "</Layer group>", Record::Divider)?;
                    self.layers(out, children)?;
                    let mask = mask.as_deref().map(|bytes| (layer.rect, bytes));
                    self.record(out, &layer.name, Record::Folder(*opacity, mask))?;
                }
            }
        }
        Ok(())
    }

    fn record(&mut self, out: &mut Vec<u8>, name: &str, record: Record<'a>) -> Result<()> {
        operation::checkpoint()?;
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| Error::Render("PSD layer count exceeds i16".into()))?;
        let (rect, pixels, opacity, mask) = match record {
            Record::Pixels(rect, bytes) => (Some(rect), bytes, 255, None),
            Record::Folder(opacity, mask) => (None, &[][..], opacity, mask),
            Record::Divider => (None, &[][..], 255, None),
        };
        if name.encode_utf16().count() > 255 {
            return Err(Error::Render(
                "PSD layer name exceeds 255 UTF-16 code units".into(),
            ));
        }
        out.try_reserve(144 + name.len() * 3)
            .map_err(|error| Error::Render(format!("PSD layer record: {error}").into()))?;
        if let Some(rect) = rect {
            bounds(out, rect);
        } else {
            out.extend_from_slice(&[0; 16]);
        }
        out.extend_from_slice(&(4 + u16::from(mask.is_some())).to_be_bytes());
        for (index, id) in [0i16, 1, 2, -1].into_iter().enumerate() {
            out.extend_from_slice(&id.to_be_bytes());
            self.planes.push(Plane {
                length_at: out.len(),
                rect,
                samples: pixels,
                channel: Some(index),
            });
            out.extend_from_slice(&[0; 4]);
        }
        if let Some((rect, samples)) = mask {
            out.extend_from_slice(&(-2i16).to_be_bytes());
            self.planes.push(Plane {
                length_at: out.len(),
                rect: Some(rect),
                samples,
                channel: None,
            });
            out.extend_from_slice(&[0; 4]);
        }
        out.extend_from_slice(b"8BIMnorm");
        out.extend_from_slice(&[opacity, 0, if rect.is_none() { 0x18 } else { 0 }, 0]);
        let at = out.len();
        out.extend_from_slice(&[0; 4]);
        if let Some((rect, _)) = mask {
            out.extend_from_slice(&20u32.to_be_bytes());
            bounds(out, rect);
            out.extend_from_slice(&[0; 4]); // black outside, enabled, two padding bytes
        } else {
            out.extend_from_slice(&[0; 4]);
        }
        out.extend_from_slice(&[0; 4]); // blending ranges
        layer_name(out, name);
        match record {
            Record::Divider => out.extend_from_slice(b"8BIMlsct\0\0\0\x04\0\0\0\x03"),
            Record::Folder(..) => out.extend_from_slice(b"8BIMlsct\0\0\0\x0c\0\0\0\x018BIMnorm"),
            Record::Pixels(..) => {}
        }
        check_size(out.len())?;
        let extra = out.len() - at - 4;
        length(out, at, extra)
    }
}

fn bounds(out: &mut Vec<u8>, rect: IntRect) {
    for n in [rect.top(), rect.left(), rect.bottom(), rect.right()] {
        out.extend_from_slice(&n.to_be_bytes());
    }
}

fn layer_name(out: &mut Vec<u8>, name: &str) {
    let start = out.len();
    out.push(u8::try_from(name.chars().count()).expect("validated name"));
    out.extend(
        name.chars()
            .map(|c| if c.is_ascii() { c as u8 } else { b'?' }),
    );
    out.resize(start + (out.len() - start).next_multiple_of(4), 0);
    if !name.is_ascii() {
        out.extend_from_slice(b"8BIMluni");
        let units = u32::try_from(name.encode_utf16().count()).expect("validated name");
        let len = (4 + 2 * units).next_multiple_of(4);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&units.to_be_bytes());
        out.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
        if !units.is_multiple_of(2) {
            out.extend_from_slice(&[0; 2]);
        }
    }
}

struct Rows {
    raw: Vec<u8>,
    packed: Vec<u8>,
    table: Option<usize>,
}

impl Rows {
    fn start(out: &mut Vec<u8>, compression: PsdCompression, rows: usize) -> Result<Self> {
        let packed = compression == PsdCompression::Rle && rows != 0;
        let table_len = if packed { rows * 2 } else { 0 };
        reserve(out, 2 + table_len)?;
        out.extend_from_slice(&u16::from(packed).to_be_bytes());
        let table = packed.then_some(out.len());
        out.resize(out.len() + table_len, 0);
        Ok(Self {
            raw: Vec::new(),
            packed: Vec::new(),
            table,
        })
    }

    fn plane(
        &mut self,
        out: &mut Vec<u8>,
        rect: IntRect,
        data: &[u8],
        channel: Option<usize>,
        merged: bool,
    ) -> Result<()> {
        let stride = rect.width() as usize * if channel.is_some() { 4 } else { 1 };
        for row in data.chunks_exact(stride) {
            operation::checkpoint()?;
            self.raw.clear();
            if let Some(c) = channel {
                self.raw.extend(row.chunks_exact(4).map(|px| {
                    if merged && c != 3 {
                        let inverse = 255 - u16::from(px[c]);
                        let ink = (inverse * u16::from(px[3]) + 127) / 255;
                        255 - u8::try_from(ink).expect("normalized white matte")
                    } else {
                        px[c]
                    }
                }));
            } else {
                self.raw.extend_from_slice(row);
            }
            let bytes = if let Some(at) = &mut self.table {
                self.packed.clear();
                encode_rle(&self.raw, &mut self.packed);
                let count = u16::try_from(self.packed.len())
                    .map_err(|_| Error::Render("PSD PackBits row exceeds u16".into()))?;
                out[*at..*at + 2].copy_from_slice(&count.to_be_bytes());
                *at += 2;
                &self.packed
            } else {
                &self.raw
            };
            reserve(out, bytes.len())?;
            out.extend_from_slice(bytes);
        }
        Ok(())
    }
}

pub(super) fn document(
    viewport: IntRect,
    merged: &[u8],
    layers: &[Layer],
    compression: PsdCompression,
    dpi: Option<u32>,
) -> Result<Arc<[u8]>> {
    let mut out = header(viewport, dpi);
    let section = out.len();
    out.extend_from_slice(&[0; 10]); // layer-and-mask size, layer info size, signed count
    let mut records = Records::default();
    if layers.is_empty() {
        records.record(&mut out, "Merged", Record::Pixels(viewport, merged))?;
    } else {
        records.layers(&mut out, layers)?;
    }
    // Negative count identifies channel four as composite transparency.
    out[section + 8..section + 10].copy_from_slice(&(-records.count).to_be_bytes());
    for plane in records.planes {
        let start = out.len();
        let height = plane.rect.map_or(0, |r| r.height() as usize);
        let mut rows = Rows::start(&mut out, compression, height)?;
        if let Some(rect) = plane.rect {
            rows.plane(&mut out, rect, plane.samples, plane.channel, false)?;
        }
        let len = out.len() - start;
        length(&mut out, plane.length_at, len)?;
    }
    let padding = out.len() % 2;
    reserve(&mut out, 4 + padding)?;
    if padding != 0 {
        out.push(0);
    }
    let info = out.len() - section - 8;
    length(&mut out, section + 4, info)?;
    length(&mut out, section, info + 8)?;
    out.extend_from_slice(&[0; 4]); // no global layer mask
    let mut rows = Rows::start(&mut out, compression, 4 * viewport.height() as usize)?;
    for c in 0..4 {
        rows.plane(&mut out, viewport, merged, Some(c), true)?;
    }
    operation::checkpoint()?;
    Ok(out.into())
}
