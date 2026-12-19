use super::{bmp, sgi, PixelBuffer, Result};
use crate::{
    operation::{CancelToken, OperationOptions},
    output::{
        format::BmpDepth, BmpOptions, Format, PixelFormat, PngCompression, PngSizing, PpmOptions,
        PpmTransfer, RowOrder, SgiCompression, SgiOptions,
    },
    recipe::codec::{Codec, Encode},
    style::OpaqueColor,
    Drawing,
};

#[test]
fn bottom_up_samples_keep_straight_alpha_in_masks_and_planes() -> Result<()> {
    let pixels = PixelBuffer::new(
        vec![
            255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 255, 0, 200, 100, 50, 64,
        ],
        2,
        2,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        Some(300.),
    );
    let bytes = bmp::encode(&pixels, BmpDepth::Auto)?;
    assert_eq!(bytes[14], 124);
    assert_eq!(bytes[30], 3);
    assert_eq!(&bytes[38..42], &11811i32.to_le_bytes());
    assert_eq!(&bytes[66..74], &[0, 0, 0, 255, b'B', b'G', b'R', b's']);
    assert_eq!(&bytes[138..146], &[255, 0, 0, 0, 50, 100, 200, 64]);
    let raw = sgi::encode(&pixels, SgiCompression::None)?;
    assert_eq!(
        &raw[512..],
        &[0, 200, 255, 0, 0, 100, 0, 255, 255, 50, 0, 0, 0, 64, 128, 255]
    );
    let packed = sgi::encode(&pixels, SgiCompression::Rle)?;
    let word = |i: usize| u32::from_be_bytes(packed[i..i + 4].try_into().unwrap()) as usize;
    for (i, row) in raw[512..].chunks_exact(2).enumerate() {
        let start = word(512 + 4 * i);
        let length = word(544 + 4 * i);
        assert_eq!(&packed[start..start + length], &[0x82, row[0], row[1], 0]);
    }
    Ok(())
}

#[test]
fn publish_composited_pixels_and_reject_conflicts_before_first_write() -> Result<()> {
    let out = Drawing::new().size(3, 2).render()?;
    let mut writer = Vec::new();
    for format in [
        Format::from(BmpOptions::rgb24().transparent(true)),
        Format::ppm().transparent(true),
        Format::sgi().sizing(PngSizing::Dpi(300.)),
        Format::bmp().compression(PngCompression::High),
        Format::ppm().sizing(PngSizing::Width(u32::MAX)),
    ] {
        assert!(out.write_to(&mut writer, format).is_err());
        assert!(writer.is_empty());
    }
    let cancel = CancelToken::new();
    let options = OperationOptions::default()
        .cancellation(cancel.clone())
        .with_interrupt_check(move |_| {
            cancel.cancel();
            Ok(())
        });
    assert!(out
        .write_to_with_operation(&mut writer, Format::sgi(), &options)
        .is_err());
    assert!(writer.is_empty());
    let matte = OpaqueColor::rgb(255, 85, 0);
    let bmp = out.encode(Format::bmp().transparent(true).matte(matte))?;
    assert_eq!(&bmp[54..66], &[0, 85, 255, 0, 85, 255, 0, 85, 255, 0, 0, 0]);
    let rle = out.encode(
        SgiOptions::default()
            .compression(SgiCompression::Rle)
            .transparent(true)
            .matte(matte),
    )?;
    assert_eq!(&rle[576..579], &[3, 255, 0]);
    let gray = out.encode(
        Format::ppm()
            .transparent(true)
            .matte(OpaqueColor::rgb(128, 128, 128)),
    )?;
    assert_eq!(&gray[11..], &[115; 18]);
    let wide = out.encode(PpmOptions::p6().maxval(256)?.transparent(true).matte(matte))?;
    assert_eq!(wide.len(), 11 + 36);
    assert_eq!(&wide[11..13], &[1, 0]);
    out.write_to(
        &mut writer,
        PpmOptions::p6()
            .maxval(1023)?
            .transfer(PpmTransfer::Srgb)
            .transparent(true)
            .matte(matte),
    )?;
    assert_eq!(&writer[12..], &[3, 255, 1, 85, 0, 0].repeat(6));
    let plain = out.encode(
        PpmOptions::p3()
            .maxval(65535)?
            .transfer(PpmTransfer::Srgb)
            .transparent(true)
            .matte(matte),
    )?;
    let text = std::str::from_utf8(&plain).unwrap();
    assert!(text.lines().all(|line| line.len() <= 70));
    assert_eq!(
        text.split_ascii_whitespace().skip(4).collect::<Vec<_>>(),
        ["65535", "21845", "0"].repeat(6)
    );
    Ok(())
}

#[test]
fn recipe_options_round_trip_and_reject_incompatible_devices() -> Result<()> {
    use toml_edit::{DocumentMut, Item};
    for format in [
        Format::from(BmpOptions::rgba32().sizing(PngSizing::Dpi(96.))),
        Format::from(PpmOptions::p3().maxval(1)?.transfer(PpmTransfer::Srgb)),
        Format::from(SgiOptions::default().compression(SgiCompression::Rle)),
    ] {
        let inferred = Format::from_path(format!("test{}", format.suffix().to_uppercase()))?;
        let item = Item::Value(format.encode());
        assert_eq!(Format::decode(&item, None)?, format);
        let mut item = item;
        item.as_table_like_mut().unwrap().remove("device");
        assert_eq!(Format::decode(&item, Some(inferred))?, format);
    }
    for text in [
        "device='bmp'\nbit_depth=16",
        "device='ppm'\ndpi=96",
        "device='sgi'\ncompression='fast'",
        "device='png'\ncompression='rle'",
        "device='ppm'\nmaxval=0",
        "device='ppm'\nmaxval=65536",
        "device='bmp'\nencoding='p3'",
    ] {
        assert!(
            Format::decode(text.parse::<DocumentMut>().unwrap().as_item(), None).is_err(),
            "{text}"
        );
    }
    Ok(())
}
