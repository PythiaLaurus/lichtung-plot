use super::{density, webp, PixelBuffer, Result};
use crate::{
    composition::decode_raster_rgba8,
    output::{
        format::Webp, Format, JpegOptions, Pages, PixelFormat, PngSizing, RowOrder,
        TiffCompression, TiffOptions, WebpOptions,
    },
    recipe::codec::{Codec, Encode},
    style::OpaqueColor,
    Drawing,
};
use ::tiff::{
    decoder::{Decoder, DecodingResult},
    tags::Tag,
};
use std::io::Cursor;
use toml_edit::{DocumentMut, Item};

#[test]
fn webp_preserves_alpha_and_exact_hidden_colour() -> Result<()> {
    let samples = vec![
        220, 60, 2, 0, 1, 200, 2, 64, 0, 1, 255, 128, 21, 100, 240, 255,
    ];
    for dpi in [None, Some(147.5)] {
        let pixels = PixelBuffer::new(
            samples.clone(),
            2,
            2,
            PixelFormat::Rgba8,
            RowOrder::TopDown,
            dpi,
        );
        for lossless in [true, false] {
            let bytes = webp::encode(
                &pixels,
                Webp {
                    lossless,
                    quality: None,
                },
            )?;
            assert_eq!(
                &bytes[4..8],
                &u32::try_from(bytes.len() - 8).unwrap().to_le_bytes()
            );
            let (w, h, decoded) = decode_raster_rgba8("webp", &bytes)?;
            assert_eq!((w, h), (2, 2));
            assert!(samples
                .iter()
                .skip(3)
                .step_by(4)
                .eq(decoded.iter().skip(3).step_by(4)));
            if lossless {
                assert_eq!(samples, decoded);
            }
            if let Some(dpi) = dpi {
                assert_eq!(&bytes[12..16], b"VP8X");
                assert_eq!(bytes[20], 0x18);
                assert!(bytes.ends_with(&density::exif(dpi)?));
            } else {
                assert!(!bytes.windows(4).any(|v| v == b"EXIF"));
            }
        }
    }
    Ok(())
}

#[test]
fn tiff_pages_keep_order_density_straight_alpha_and_compression() -> Result<()> {
    let a = Drawing::new().size(4, 2).render()?;
    let b = Drawing::new().size(2, 6).render()?;
    let pages = Pages::new(&[&a, &b, &a])?;
    for (mode, tag) in [
        (TiffCompression::None, 1),
        (TiffCompression::Deflate, 8),
        (TiffCompression::Lzw, 5),
    ] {
        let options = TiffOptions::default()
            .compression(mode)
            .transparent(true)
            .sizing(PngSizing::Dpi(144.));
        let bytes = pages.encode(options.clone())?;
        let mut writer = vec![];
        pages.write_to(&mut writer, options)?;
        assert_eq!(&*bytes, writer);
        let mut reader = Decoder::new(Cursor::new(bytes)).unwrap();
        for (i, (w, h)) in [(6, 3), (3, 9), (6, 3)].into_iter().enumerate() {
            if i > 0 {
                reader.next_image().unwrap();
            }
            assert_eq!(reader.dimensions().unwrap(), (w, h));
            for (key, value) in [
                (Tag::ExtraSamples, 2),
                (Tag::Compression, tag),
                (Tag::SamplesPerPixel, 4),
                (Tag::ResolutionUnit, 2),
            ] {
                assert_eq!(reader.get_tag_unsigned::<u16>(key).unwrap(), value);
            }
            assert_eq!(reader.get_tag_u32_vec(Tag::XResolution).unwrap(), [144, 1]);
            assert_eq!(reader.get_tag_u32_vec(Tag::YResolution).unwrap(), [144, 1]);
            let DecodingResult::U8(samples) = reader.read_image().unwrap() else {
                panic!()
            };
            assert_eq!(samples, vec![0; (w * h * 4) as usize]);
        }
        assert!(!reader.more_images());
    }
    Ok(())
}

#[test]
fn defaults_aliases_and_atomic_errors() -> Result<()> {
    let out = Drawing::new().size(16, 8).render()?;
    let dir = tempfile::tempdir()?;
    let jpg = dir.path().join("a.JPG");
    let tif = dir.path().join("a.TiF");
    out.jpeg(&jpg)?;
    out.tiff(&tif)?;
    assert_eq!(Format::from_path(&jpg)?, Format::jpeg());
    assert_eq!(Format::from_path(&tif)?, Format::tiff());
    let bytes = std::fs::read(&jpg)?;
    assert_eq!(bytes, &*out.encode(JpegOptions::default().quality(75)?)?);
    assert_eq!(&bytes[13..18], &[1, 1, 44, 1, 44]);
    let (w, h, _) = decode_raster_rgba8("jpeg", &bytes)?;
    assert_eq!((w, h), (50, 25));
    assert_eq!(
        out.encode(Format::webp())?,
        out.encode(WebpOptions::default().quality(80)?)?
    );
    assert_eq!(
        std::fs::read(tif)?,
        &*out.encode(TiffOptions::default().compression(TiffCompression::Deflate))?
    );
    assert!(out
        .jpeg_with_options(&jpg, JpegOptions::default().transparent(true))
        .is_err());
    assert_eq!(std::fs::read(jpg)?, bytes);
    let matte = OpaqueColor::rgb(233, 41, 17);
    let data = out.encode(
        JpegOptions::default()
            .transparent(true)
            .matte(matte)
            .sizing(PngSizing::Source),
    )?;
    assert_eq!(data[13], 0);
    let (w, h, pixels) = decode_raster_rgba8("jpeg", &data)?;
    assert_eq!((w, h), (16, 8));
    assert!(pixels
        .chunks_exact(4)
        .all(|p| p[0].abs_diff(233) <= 3 && p[1].abs_diff(41) <= 3 && p[2].abs_diff(17) <= 3));
    let fractional = out.encode(Format::jpeg().sizing(PngSizing::Dpi(147.5)))?;
    let exif = density::exif(147.5)?;
    assert!(fractional.windows(exif.len()).any(|part| part == exif));
    let (n, d) = density::rational(147.5)?;
    assert_eq!(2 * u64::from(n), 295 * u64::from(d));
    let mut stream = Vec::new();
    for bad in [
        Format::jpeg().transparent(true),
        WebpOptions::default().quality(0)?.lossless(true).into(),
        Format::webp().sizing(PngSizing::Width(16384)),
    ] {
        assert!(out.write_to(&mut stream, bad).is_err());
        assert!(stream.is_empty());
    }
    Ok(())
}

#[test]
fn explicit_matte_reaches_stills_frames_and_pages() -> Result<()> {
    use crate::{animation::Frames, output::WebpAnimationOptions};
    use std::time::Duration;

    let sheet = Drawing::new().size(4, 2);
    let out = sheet.render()?;
    let matte = OpaqueColor::rgb(12, 34, 56);
    let webp = WebpOptions::default()
        .lossless(true)
        .transparent(true)
        .sizing(PngSizing::Source);
    let tiff = TiffOptions::default()
        .transparent(true)
        .sizing(PngSizing::Source)
        .matte(matte);
    let expected = [12, 34, 56, 255].repeat(8);
    let bytes = out.encode(webp.clone().matte(matte))?;
    assert_eq!(decode_raster_rgba8("webp", &bytes)?.2, expected);
    let frames = Frames::from_figures([(&sheet, Duration::from_millis(20)); 2])?;
    let bytes = frames.encode(WebpAnimationOptions::from(webp).matte(matte))?;
    let mut reader = image_webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
    let mut rgb = [0; 24];
    for _ in 0..2 {
        assert_eq!(reader.read_frame(&mut rgb).unwrap(), 20);
        assert_eq!(rgb.as_slice(), [12, 34, 56].repeat(8));
    }
    let pages = Pages::new(&[&out, &out])?;
    for (bytes, count) in [(out.encode(tiff.clone())?, 1), (pages.encode(tiff)?, 2)] {
        let mut reader = Decoder::new(Cursor::new(bytes)).unwrap();
        for i in 0..count {
            if i > 0 {
                reader.next_image().unwrap();
            }
            let DecodingResult::U8(data) = reader.read_image().unwrap() else {
                panic!()
            };
            assert_eq!(data, expected);
        }
    }
    Ok(())
}

#[test]
fn continuous_recipe_roundtrip_and_validation() -> Result<()> {
    for format in [
        Format::from(JpegOptions::default().quality(0)?),
        TiffOptions::default()
            .compression(TiffCompression::Lzw)
            .into(),
        WebpOptions::default().quality(100)?.into(),
        WebpOptions::default().lossless(true).into(),
    ] {
        let item = Item::Value(format.encode());
        assert_eq!(Format::decode(&item, None)?, format);
    }
    for text in [
        "device='jpeg'\nquality=101",
        "device='webp'\nquality=-1",
        "device='webp'\nquality=80\nlossless=true",
        "device='tiff'\nquality=70",
        "device='tiff'\ncompression='high'",
        "device='jpeg'\nlossless=false",
        "device='webp'\ncompression=false",
        "device='webp'\nmatte='#11223380'",
    ] {
        assert!(
            Format::decode(text.parse::<DocumentMut>().unwrap().as_item(), None).is_err(),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn flat_composite_keeps_source_sampling_until_explicitly_resized() -> Result<()> {
    use crate::composition::{Composite, ImageAsset};
    let native = Drawing::new().size(16, 8).render()?;
    let flat = Composite::new(ImageAsset::from_pixels(native.pixels()?)?, [])?;
    for (name, format) in [("jpeg", Format::jpeg()), ("webp", Format::webp())] {
        let bytes = flat.encode(format.clone())?;
        let (w, h, _) = decode_raster_rgba8(name, &bytes)?;
        assert_eq!((w, h), (16, 8));
        assert_eq!(bytes, flat.encode(format.sizing(PngSizing::Source))?);
    }
    let pages = Pages::new(&[&flat, &native, &flat])?;
    let mut stream = Vec::new();
    assert!(pages.write_to(&mut stream, Format::webp()).is_err());
    assert!(pages.write_to(&mut stream, Format::jpeg()).is_err());
    assert!(stream.is_empty());
    let mut doc = Decoder::new(Cursor::new(pages.encode(Format::tiff())?)).unwrap();
    for (i, (size, unit)) in [((16, 8), 1), ((50, 25), 2), ((16, 8), 1)]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            doc.next_image().unwrap();
        }
        assert_eq!(doc.dimensions().unwrap(), size);
        assert_eq!(
            doc.get_tag_unsigned::<u16>(Tag::ResolutionUnit).unwrap(),
            unit
        );
    }
    Ok(())
}
