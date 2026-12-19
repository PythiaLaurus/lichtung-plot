use super::{Bounds, ExportRegion, Format, Graphics, Picture, PngSizing, Rect, Region, Result};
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
    let [top, left, bottom, right] = rect(data, 60);
    assert_eq!(rect(data, 8), [0, 0, bottom - top, right - left]);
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

// Replay only records whose colour and extent ImageIO honours. No clip
// or scale correction here: each payload must already fit its destination.
fn replay(data: &[u8], vector_only: bool) -> Vec<Option<[u8; 3]>> {
    let frame = rect(data, 514);
    header(data, frame);
    assert_eq!(word(data, 552), 1);
    assert_eq!(word(data, 554), 10);
    assert_eq!(rect(data, 556), frame);
    let [_, _, height, width] = frame.map(usize::from);
    let mut pixels = vec![None; height * width];
    let mut color = None;
    let mut i = 564;
    loop {
        let (bounds, samples) = match word(data, i) {
            0x1a => {
                color = Some(std::array::from_fn(|k| {
                    let channel = word(data, i + 2 + k * 2);
                    assert_eq!(channel % 257, 0);
                    u8::try_from(channel / 257).unwrap()
                }));
                i += 8;
                continue;
            }
            0x34 => {
                let bounds = rect(data, i + 2);
                i += 10;
                (bounds, None)
            }
            0x9a if !vector_only => {
                let bounds = rect(data, i + 60);
                assert!(bounds[1] == 0 || bounds[2] < frame[2]);
                let (n, rgb) = direct(&data[i..]);
                i += n;
                (bounds, Some(rgb))
            }
            255 => break,
            op => panic!("unexpected opcode {op:#x} at {i}"),
        };
        let [top, left, bottom, right] = bounds.map(usize::from);
        assert!(top < bottom && left < right && bottom <= height && right <= width);
        for y in top..bottom {
            for x in left..right {
                pixels[y * width + x] = Some(if let Some(rgb) = &samples {
                    let start = ((y - top) * (right - left) + x - left) * 3;
                    rgb[start..start + 3].try_into().unwrap()
                } else {
                    color.unwrap()
                });
            }
        }
    }
    assert_eq!(i + 2, data.len());
    pixels
}

#[test]
fn pict_pixmaps_round_trip_raw_short_long_and_tiled_rows() -> Result<()> {
    for width in [1_u16, 2, 3, 4, 62, 63, 64, 84, 251, 4095, 4096, 8193] {
        let frame = [0, 0, 3, width];
        let mut pic = Picture::new(frame);
        let w = usize::from(width);
        let rgba = (0..3 * w)
            .flat_map(|i| [i.to_le_bytes()[0], i.to_le_bytes()[1], 27, 255])
            .collect::<Vec<u8>>();
        pic.bitmap(frame, &Region::rect(frame), w, 3, &rgba)?;
        let data = pic.finish();
        assert_eq!(word(&data, 564), 0x9a);
        for (actual, expected) in replay(&data, false).iter().zip(rgba.chunks_exact(4)) {
            assert_eq!(actual.unwrap(), expected[..3]);
        }
    }
    Ok(())
}

#[test]
fn pict_clipped_pixmap_keeps_sampling_origin_and_bottom_row() -> Result<()> {
    use crate::style::FillRule;
    use kurbo::Shape;
    let frame = [0, 0, 4, 6];
    let mut pic = Picture::new(frame);
    let mut ring = kurbo::Rect::new(2., 1., 5., 4.).to_path(0.1);
    ring.extend(kurbo::Rect::new(3., 2., 4., 3.).path_elements(0.1));
    let mask = Region::rect(frame).shape(&ring, FillRule::EvenOdd)?;
    let rgba = (0..6)
        .flat_map(|y| (0..6).flat_map(move |x| [3 * x, 2 * y, 78, 255]))
        .collect::<Vec<_>>();
    // The first destination column is clipped. Each remaining pixel
    // averages a 1.5 by 2 footprint relative to the original image.
    pic.bitmap([1, 1, 4, 5], &mask, 6, 6, &rgba)?;
    pic.color([255, 0, 0]);
    pic.rect([0, 0, 1, 1]);
    let mut expected = vec![None; 24];
    expected[0] = Some([255, 0, 0]);
    for (y, green) in [1, 5, 9].into_iter().enumerate() {
        for (x, red) in [5, 10, 14].into_iter().enumerate() {
            if (x, y) != (1, 1) {
                expected[(y + 1) * 6 + x + 2] = Some([red, green, 78]);
            }
        }
    }
    assert_eq!(replay(&pic.finish(), false), expected);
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
        .add(
            Element::path(Path2D::new().move_to(10., 18.)?.line_to(21., 18.)?)
                .transform(px.clone())
                .stroke(Stroke::new(Color::rgb(0, 100, 0), 0.8)?),
        )?
        .add(Element::text("O").at((65., 35.), px)?)?
        .render()?;
    let data = out.encode(
        PictOptions::default()
            .transparent(true)
            .graphics(Graphics::VectorOnly),
    )?;
    header(&data, [0, 0, 60, 120]);
    let pixels = replay(&data, true);
    let count = |rgb| pixels.iter().filter(|p| **p == Some(rgb)).count();
    assert_eq!(count([255, 0, 0]), 36);
    assert_eq!(pixels[4 * 120 + 4], Some([255, 0, 0]));
    assert_eq!(count([0, 0, 255]), 11);
    assert_eq!(pixels[15 * 120 + 15], Some([0, 0, 255]));
    assert_eq!(count([0, 100, 0]), 11);
    assert!(pixels
        .chunks_exact(120)
        .any(|row| row[40..].iter().any(Option::is_some)));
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
    for (i, pixel) in replay(&data, true).iter().enumerate() {
        let (x, y) = (i % 18, i / 18);
        let inside = |range: std::ops::Range<usize>| range.contains(&x) && range.contains(&y);
        assert_eq!(
            *pixel,
            (inside(1..11) && !inside(3..9)).then_some([5, 10, 20])
        );
    }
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
    assert_eq!(rect(&data, start + 8), [0, 0, 6, 8]);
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
