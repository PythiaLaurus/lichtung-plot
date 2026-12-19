use super::{Bounds, ExportRegion, Format, Graphics, Picture, PngSizing, Rect, Result};
use crate::{
    composition::{read_data_uri, ImageAsset, Placement},
    coordinates::Transform2D,
    elements::Path2D,
    output::PictOptions,
    recipe::codec::{Codec, Encode},
    render::pixel_field::encode_rgba8_png_data_uri,
    style::{OpaqueColor, Stroke},
    Color, Drawing, Element,
};

fn word(data: &[u8], i: usize) -> usize {
    usize::from(u16::from_be_bytes([data[i], data[i + 1]]))
}

fn rect(data: &[u8], i: usize) -> Bounds {
    std::array::from_fn(|n| u16::from_be_bytes([data[i + n * 2], data[i + n * 2 + 1]]))
}

fn header(data: &[u8], bounds: Bounds) {
    assert_eq!(data[..512], [0; 512]);
    assert_eq!(rect(data, 514), bounds);
    assert_eq!(rect(data, 522), [0x11, 0x2ff, 0xc00, 0xfffe]);
    assert_eq!(rect(data, 532), [96, 0, 96, 0]);
    assert_eq!(rect(data, 540), bounds);
    assert_eq!(word(data, data.len() - 2), 255);
}

fn unpack(bytes: &[u8]) -> Vec<u8> {
    let mut src = bytes.iter().copied();
    let mut out = vec![];
    while let Some(n) = src.next() {
        match n {
            0..=127 => out.extend(src.by_ref().take(usize::from(n) + 1)),
            128 => panic!("unexpected no-op"),
            _ => out.extend(std::iter::repeat_n(
                src.next().unwrap(),
                257 - usize::from(n),
            )),
        }
    }
    out
}

fn direct(data: &[u8]) -> (usize, Vec<u8>) {
    assert_eq!(word(data, 0), 0x9a);
    let [_, _, h, w] = rect(data, 8);
    let w = usize::from(w);
    assert_eq!(word(data, 6), 0x8000 | (w * 4));
    assert_eq!(word(data, 18), if w == 1 { 1 } else { 4 });
    assert_eq!(rect(data, 32), [16, 32, 3, 8]);
    assert_eq!(rect(data, 52), rect(data, 8));
    let mut rgb = vec![];
    let mut i = 70;
    for _ in 0..h {
        if w == 1 {
            rgb.extend_from_slice(&data[i + 1..i + 4]);
            i += 4;
        } else {
            let n = if w >= 63 {
                let n = word(data, i);
                i += 2;
                n
            } else {
                i += 1;
                usize::from(data[i - 1])
            };
            let planes = unpack(&data[i..i + n]);
            assert_eq!(planes.len(), 3 * w);
            for x in 0..w {
                rgb.extend([planes[x], planes[x + w], planes[x + 2 * w]]);
            }
            i += n;
        }
    }
    (i.next_multiple_of(2), rgb)
}

#[test]
fn pict_pixmaps_round_trip_raw_short_long_and_tiled_rows() -> Result<()> {
    for width in [1_u16, 2, 3, 4, 62, 63, 64, 84, 251, 4095, 4096] {
        let frame = [0, 0, 3, width];
        let mut pic = Picture::new(frame);
        let w = usize::from(width);
        let rgba = (0..3 * w)
            .flat_map(|i| [i.to_le_bytes()[0], i.to_le_bytes()[1], 27, 255])
            .collect::<Vec<u8>>();
        pic.bitmap(frame, w, 3, &rgba)?;
        let data = pic.finish();
        header(&data, frame);
        let mut i = 564;
        let mut start = 0;
        while word(&data, i) != 255 {
            let [top, left, bottom, right] = rect(&data, i + 60);
            assert_eq!([top, left, bottom], [0, start, 3]);
            let (n, rgb) = direct(&data[i..]);
            let expected = rgba
                .chunks_exact(4 * w)
                .flat_map(|row| {
                    row[usize::from(left) * 4..usize::from(right) * 4]
                        .chunks_exact(4)
                        .flat_map(|p| &p[..3])
                })
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(rgb, expected);
            start = right;
            i += n;
        }
        assert_eq!(start, width);
        assert_eq!(i + 2, data.len());
    }
    Ok(())
}

#[test]
fn pict_vector_records_keep_geometry_glyphs_and_color() -> Result<()> {
    let px = Transform2D::figure_px();
    let out = Drawing::new()
        .size(120, 60)
        .add(
            Element::path(Path2D::rect(2., 2., 6., 6.)?)
                .transform(px.clone())
                .fill_paint(Color::rgb(255, 0, 0))
                .no_stroke(),
        )?
        .add(
            Element::path(Path2D::new().move_to(10., 15.5)?.line_to(21., 15.5)?)
                .transform(px.clone())
                .stroke(Stroke::new(Color::rgb(0, 0, 255), 1.)?),
        )?
        .add(Element::text("O").at((65., 35.), px)?)?
        .render()?;
    let data = out.encode(
        PictOptions::default()
            .transparent(true)
            .graphics(Graphics::VectorOnly),
    )?;
    header(&data, [0, 0, 60, 120]);
    let mut i = 552;
    let mut color = [0; 3];
    let mut marks = vec![];
    loop {
        let op = word(&data, i);
        i += 2;
        match op {
            1 => i += word(&data, i),
            7 => i += 4,
            8 => i += 2,
            0x1a => {
                color = std::array::from_fn(|k| word(&data, i + 2 * k));
                i += 6;
            }
            0x20 | 0x31 => {
                marks.push((op, color, rect(&data, i)));
                i += 8;
            }
            0x81 => {
                marks.push((op, color, rect(&data, i + 2)));
                i += word(&data, i);
            }
            255 => break,
            _ => panic!("unexpected op {op:x}"),
        }
    }
    assert_eq!(i, data.len());
    assert!(
        marks.contains(&(0x31, [65535, 0, 0], [2, 2, 8, 8])),
        "{marks:?}"
    );
    assert!(
        marks.contains(&(0x20, [0, 0, 65535], [15, 10, 15, 20])),
        "{marks:?}"
    );
    assert!(marks
        .iter()
        .any(|(op, _, bounds)| *op == 0x81 && bounds[1] > 40));
    Ok(())
}

fn image(w: u32, h: u32, rgba: &[u8]) -> Result<ImageAsset> {
    let uri = encode_rgba8_png_data_uri(w, h, rgba)?;
    ImageAsset::from_png_bytes(&read_data_uri(&uri)?.1)
}

#[test]
fn pict_mixed_local_photo_and_strict_preflight() -> Result<()> {
    let asset = image(2, 3, &[10, 20, 30, 255].repeat(6))?;
    let out = Drawing::new()
        .size(40, 30)
        .render()?
        .compose([Placement::at(&asset, (7., 9.))?])?;
    let mut writer = vec![];
    let strict = Format::pict().graphics(Graphics::VectorOnly);
    assert!(out.write_to(&mut writer, strict.clone()).is_err());
    assert!(writer.is_empty());
    out.encode(strict.region(ExportRegion::rect(Rect::new(20., 5., 10., 10.)?)))?;
    out.write_to(&mut writer, Format::pict().raster_dpi(192.))?;
    header(&writer, [0, 0, 30, 40]);
    let i = writer
        .windows(6)
        .position(|w| w == [0, 154, 0, 0, 0, 255])
        .unwrap();
    assert_eq!(rect(&writer, i + 60), [9, 7, 12, 9]);
    let (n, rgb) = direct(&writer[i..]);
    assert_eq!(rgb, [10, 20, 30].repeat(6));
    assert_eq!(i + n + 2, writer.len());
    Ok(())
}

#[test]
fn pict_matte_and_recipe_are_call_local() -> Result<()> {
    let base = Drawing::new().size(2, 3).render()?;
    let asset = image(2, 3, &[200, 0, 0, 128].repeat(6))?;
    let out = base.compose([Placement::at(&asset, (0., 0.))?])?;
    let format = Format::pict().transparent(true).raster_dpi(96.);
    let mut bytes = vec![];
    assert!(out.write_to(&mut bytes, format.clone()).is_err());
    assert!(bytes.is_empty());
    let format = format.matte(OpaqueColor::rgb(0, 0, 200));
    let item = toml_edit::Item::Value(format.encode());
    assert_eq!(Format::decode(&item, None)?, format);
    assert_eq!(Format::from_path("plate.PICT")?, Format::pict());
    assert!(Format::pict().sizing(PngSizing::Source).validate().is_err());
    assert!(format
        .clone()
        .graphics(Graphics::VectorOnly)
        .validate()
        .is_err());
    let data = out.encode(format)?;
    header(&data, [0, 0, 3, 2]);
    let i = data
        .windows(6)
        .position(|w| w == [0, 154, 0, 0, 0, 255])
        .unwrap();
    let (_, rgb) = direct(&data[i..]);
    assert_eq!(rgb, [100, 0, 100].repeat(6));
    Ok(())
}

#[test]
fn pict_clip_preserves_holes_and_frame_translation() -> Result<()> {
    use crate::{coordinates::DataClip, style::FillRule};
    let px = Transform2D::figure_px();
    let ring = Path2D::rect(2., 3., 10., 10.)?
        .extend_path(&Path2D::rect(4., 5., 6., 6.)?)
        .fill_rule(FillRule::EvenOdd);
    let clipped = Element::path(Path2D::rect(0., 0., 20., 20.)?)
        .transform(px.clone())
        .no_stroke()
        .fill_paint(Color::rgb(5, 10, 20))
        .clip(DataClip::path(ring)?.transform(px)?);
    let out = Drawing::new().size(20, 20).add(clipped)?.render()?;
    let format = Format::pict()
        .graphics(Graphics::VectorOnly)
        .transparent(true)
        .region(ExportRegion::rect(Rect::new(1., 2., 18., 17.)?));
    let data = out.encode(format.clone())?;
    header(&data, [0, 0, 17, 18]);
    let pos = data.windows(2).position(|w| w == [0, 0x81]).unwrap();
    assert_eq!(rect(&data, pos + 4), [1, 1, 11, 11]);
    // Apply the row transitions independently of the encoder.
    let mut cursor = pos + 12;
    let mut changes = std::collections::BTreeSet::new();
    let mut area = 0;
    let mut prev = 0;
    loop {
        let y = word(&data, cursor);
        cursor += 2;
        if y == 32767 {
            break;
        }
        let endpoints = changes.iter().copied().collect::<Vec<usize>>();
        for span in endpoints.chunks_exact(2) {
            area += (y - prev) * (span[1] - span[0]);
        }
        prev = y;
        while word(&data, cursor) != 32767 {
            let x = word(&data, cursor);
            if !changes.insert(x) {
                changes.remove(&x);
            }
            cursor += 2;
        }
        cursor += 2;
    }
    assert!(changes.is_empty());
    assert_eq!(area, 64);
    assert_eq!(cursor, pos + 2 + word(&data, pos + 2));
    let temp = tempfile::tempdir().unwrap();
    out.save_with(temp.path().join("ring"), format)?;
    assert_eq!(
        std::fs::read(temp.path().join("ring.pict")).unwrap(),
        data.as_ref()
    );
    Ok(())
}

#[test]
fn pict_geometry_and_recipe_limits_fail_before_writing() -> Result<()> {
    assert_eq!(super::bound(32767)?, 32767);
    assert!(super::bound(32768).is_err());
    assert!(super::bound(0).is_err());
    for text in [
        "device='pict'\ntext='outline'",
        "device='pict'\nwidth=10",
        "device='pict'\ncompression='rle'",
        "device='pict'\ngraphics='vector_only'\nraster_dpi=192",
    ] {
        let table = text.parse::<toml_edit::DocumentMut>().unwrap();
        assert!(Format::decode(table.as_item(), None).is_err(), "{text}");
    }
    let out = Drawing::new().size(10, 10).render()?;
    let mut bytes = vec![];
    let format = Format::pict().region(ExportRegion::rect(Rect::new(0., 0., 32768., 10.)?));
    assert!(out.write_to(&mut bytes, format).is_err());
    assert!(bytes.is_empty());
    Ok(())
}

#[test]
fn pict_translucent_ink_is_composited_over_the_actual_underlay() -> Result<()> {
    let px = Transform2D::figure_px();
    let fill = |path: Path2D, color: Color| {
        Element::path(path)
            .transform(px.clone())
            .fill_paint(color)
            .no_stroke()
    };
    let out = Drawing::new()
        .size(24, 18)
        .add(fill(Path2D::rect(2., 2., 16., 12.)?, Color::rgb(0, 0, 200)))?
        .add(fill(
            Path2D::rect(5., 4., 8., 6.)?,
            Color::rgba(200, 0, 0, 0.5)?,
        ))?
        .render()?;
    let options = PictOptions::default()
        .transparent(true)
        .matte(OpaqueColor::rgb(0, 255, 0));
    let mut stream = vec![];
    assert!(out
        .write_to(&mut stream, options.clone().graphics(Graphics::VectorOnly))
        .is_err());
    assert!(stream.is_empty());
    let data = out.encode(options.raster_dpi(192.))?;
    let start = data
        .windows(6)
        .position(|w| w == [0, 154, 0, 0, 0, 255])
        .unwrap();
    assert_eq!(rect(&data, start + 8), [0, 0, 12, 16]);
    assert_eq!(rect(&data, start + 60), [4, 5, 10, 13]);
    let (_, rgb) = direct(&data[start..]);
    for pixel in rgb.chunks_exact(3) {
        assert!(
            pixel[0].abs_diff(100) <= 1 && pixel[1] == 0 && pixel[2].abs_diff(100) <= 1,
            "{pixel:?}"
        );
    }
    Ok(())
}
