use super::{Format, PngSizing, PsdCompression, Result};
use crate::{
    composition::{read_data_uri, ImageAsset},
    coordinates::{DataClip, Transform2D},
    elements::Path2D,
    operation::{CancelToken, OperationOptions},
    output::PsdOptions,
    recipe::codec::{Codec, Encode},
    render::pixel_field::encode_rgba8_png_data_uri,
    style::BlendMode,
    Color, Drawing, Element,
};

fn short(bytes: &[u8], at: usize) -> usize {
    u16::from_be_bytes(bytes[at..at + 2].try_into().unwrap()).into()
}
fn long(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn unpack(data: &[u8], rows: usize) -> Vec<u8> {
    if short(data, 0) == 0 {
        return data[2..].to_vec();
    }
    assert_eq!(short(data, 0), 1);
    let mut result = vec![];
    let mut i = 2 + rows * 2;
    for y in 0..rows {
        let end = i + short(data, 2 + 2 * y);
        while i < end {
            let n = usize::from(data[i]);
            i += 1;
            if n < 128 {
                result.extend_from_slice(&data[i..=i + n]);
                i += n + 1;
            } else if n > 128 {
                result.extend(std::iter::repeat_n(data[i], 257 - n));
                i += 1;
            }
        }
        assert_eq!(i, end);
    }
    assert_eq!(i, data.len());
    result
}

#[test]
fn straight_layer_and_white_matted_preview_are_distinct() -> Result<()> {
    let uri = encode_rgba8_png_data_uri(4, 2, &[200, 100, 50, 128].repeat(8))?;
    let flat = ImageAsset::from_png_bytes(&read_data_uri(&uri)?.1)?.compose([])?;
    let mut sink = vec![];
    assert!(flat
        .write_to(&mut sink, PsdOptions::native_layers())
        .is_err());
    assert!(sink.is_empty());
    for compression in [PsdCompression::None, PsdCompression::Rle] {
        let data = flat.encode(PsdOptions::merged().compression(compression))?;
        assert_eq!(&data[..6], b"8BPS\0\x01");
        assert_eq!(short(&data, 12), 4);
        assert_eq!(&data[34..40], b"8BIM\x04\x0f");
        let icc = moxcms::ColorProfile::new_from_slice(&data[46..46 + long(&data, 42)]).unwrap();
        assert_eq!(icc.color_space, moxcms::DataColorSpace::Rgb);
        let section = 34 + long(&data, 30);
        assert_eq!(short(&data, section + 8), 65535);
        let record = section + 10;
        let mut pos = record + 58 + long(&data, record + 54);
        for (c, value) in [200, 100, 50, 128].into_iter().enumerate() {
            let end = pos + long(&data, record + 20 + 6 * c);
            assert_eq!(
                short(&data, pos),
                usize::from(compression == PsdCompression::Rle)
            );
            assert_eq!(unpack(&data[pos..end], 2), [value; 8]);
            pos = end;
        }
        let preview = section + 4 + long(&data, section);
        assert_eq!(
            unpack(&data[preview..], 8),
            [[227; 8], [177; 8], [152; 8], [128; 8]].concat()
        );
    }
    Ok(())
}

fn rect(x: f64, w: f64, color: Color) -> Result<Element> {
    Ok(Element::path(Path2D::rect(x, 0., w, 8.)?)
        .transform(Transform2D::figure_px())
        .fill_paint(color)
        .no_stroke())
}

fn check_native_layers(data: &[u8], section: usize) {
    let count = 65536 - short(data, section + 8);
    let mut at = section + 10;
    let mut records = vec![];
    let mut sections = vec![];
    for _ in 0..count {
        let channels = short(data, at + 16);
        let blend = at + 18 + 6 * channels;
        assert_eq!(&data[blend..blend + 8], b"8BIMnorm");
        let extra = blend + 16;
        let end = extra + long(data, blend + 12);
        if let Some(k) = data[extra..end].windows(8).position(|s| s == b"8BIMlsct") {
            sections.push((long(data, extra + k + 12), data[blend + 8]));
        }
        records.push((at, channels, extra));
        at = end;
    }
    assert!(sections.contains(&(1, 128)) && sections.contains(&(3, 255)));
    // Both overlapping red marks and the obscured blue backdrop must be
    // present at the same point in the actual layer channels.
    let mut samples = vec![];
    let mut clipped = false;
    for (record, channels, extra) in records {
        let mut rgba = vec![];
        for c in 0..channels {
            let end = at + long(data, record + 20 + 6 * c);
            let mask = short(data, record + 18 + 6 * c) == 65534;
            let bounds = if mask { extra + 4 } else { record };
            let top = long(data, bounds);
            let left = long(data, bounds + 4);
            let height = long(data, bounds + 8) - top;
            let width = long(data, bounds + 12) - left;
            if height != 0 {
                let bytes = unpack(&data[at..end], height);
                let row = (4 - top) * width;
                if mask {
                    assert_eq!(bytes[row + 1 - left], 0);
                    assert_eq!(bytes[row + 7 - left], 255);
                    clipped = true;
                } else {
                    rgba.push(bytes[row + 7 - left]);
                }
            }
            at = end;
        }
        if !rgba.is_empty() {
            samples.push(rgba);
        }
    }
    assert!(clipped);
    assert_eq!(
        samples,
        [[20, 60, 220, 255], [220, 30, 30, 255], [220, 30, 30, 255]]
    );
}

#[test]
fn clipped_group_opacity_applies_once_over_independent_backdrop() -> Result<()> {
    let red = Color::rgb(220, 30, 30);
    let clip = DataClip::path(Path2D::rect(3., 0., 8., 8.)?)?.transform(Transform2D::figure_px())?;
    let out = Drawing::new()
        .size(16, 8)
        .add(rect(0., 16., Color::rgb(20, 60, 220))?)?
        .add(
            Element::group([rect(1., 8., red)?, rect(6., 8., red)?])
                .opacity(0.5)?
                .clip(clip),
        )?
        .render()?;
    let format = Format::from(PsdOptions::native_layers().transparent(true));
    let item = toml_edit::Item::Value(format.encode());
    assert_eq!(Format::decode(&item, None)?, format);
    assert_eq!(Format::from_path("test.PSD")?, Format::psd());
    let data = out.encode(format)?;
    let section = 34 + long(&data, 30);
    check_native_layers(&data, section);
    let preview = section + 4 + long(&data, section);
    let merged = unpack(&data[preview..], 32);
    for x in [1, 4, 7, 10, 12] {
        let rgb: [u8; 3] = std::array::from_fn(|c| merged[c * 128 + 64 + x]);
        let expected = if (3..11).contains(&x) {
            [120, 45, 125]
        } else {
            [20, 60, 220]
        };
        assert_eq!(rgb, expected);
    }
    Ok(())
}

#[test]
fn unsupported_blending_limits_and_interruption_precede_first_byte() -> Result<()> {
    let out = Drawing::new()
        .size(8, 8)
        .add(rect(0., 8., Color::rgb(10, 20, 30))?.blend(BlendMode::Multiply))?
        .render()?;
    let mut sink = vec![];
    for f in [
        Format::from(PsdOptions::native_layers()),
        Format::psd().sizing(PngSizing::Width(30_001)),
        Format::psd().sizing(PngSizing::Dpi(65536.)),
    ] {
        assert!(out.write_to(&mut sink, f).is_err());
        assert!(sink.is_empty());
    }
    let token = CancelToken::new();
    let operation = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |_| {
            token.cancel();
            Ok(())
        });
    assert!(out
        .write_to_with_operation(&mut sink, Format::psd(), &operation)
        .is_err());
    assert!(sink.is_empty());
    out.write_to(&mut sink, Format::psd())?;
    Ok(())
}
