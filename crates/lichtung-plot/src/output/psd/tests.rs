use super::{PsdCompression, Result};
use crate::{
    composition::{read_data_uri, ImageAsset},
    coordinates::{DataClip, Transform2D},
    elements::Path2D,
    output::PsdOptions,
    render::pixel_field::encode_rgba8_png_data_uri,
    style::BlendMode,
    Color, Drawing, Element,
};

fn long(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

#[test]
fn straight_layer_and_white_matted_preview_are_distinct() -> Result<()> {
    let uri = encode_rgba8_png_data_uri(1, 1, &[200, 100, 50, 128])?;
    let flat = ImageAsset::from_png_bytes(&read_data_uri(&uri)?.1)?.compose([])?;
    let data = flat.encode(PsdOptions::merged().compression(PsdCompression::None))?;
    let section = 34 + long(&data, 30);
    // One four-channel layer. The first raw plane starts after the extra
    // data and the two-byte compression field.
    let record = section + 10;
    let first = record + 58 + long(&data, record + 54) + 2;
    let preview = section + 4 + long(&data, section) + 2;
    let layer: [u8; 4] = std::array::from_fn(|index| data[first + 3 * index]);
    assert_eq!(layer, [200, 100, 50, 128]);
    assert_eq!(&data[preview..preview + 4], &[227, 177, 152, 128]);
    Ok(())
}

fn rect(x: f64, w: f64, color: Color) -> Result<Element> {
    Ok(Element::path(Path2D::rect(x, 0., w, 8.)?)
        .transform(Transform2D::figure_px())
        .fill_paint(color)
        .no_stroke())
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
    let data = out.encode(PsdOptions::native_layers().compression(PsdCompression::None))?;
    let section = 34 + long(&data, 30);
    let preview = section + 4 + long(&data, section) + 2;
    // Red channel halfway down the page: outside the clip, then where
    // both red children overlap. Applying opacity to each would give 170.
    let row = &data[preview + 64..][..16];
    assert_eq!(
        [row[1], row[4], row[7], row[10], row[12]],
        [20, 120, 120, 120, 20]
    );
    Ok(())
}

#[test]
fn unsupported_layer_blend_leaves_the_sink_empty() -> Result<()> {
    let out = Drawing::new()
        .size(8, 8)
        .add(rect(0., 8., Color::rgb(10, 20, 30))?.blend(BlendMode::Multiply))?
        .render()?;
    let mut sink = vec![];
    assert!(out
        .write_to(&mut sink, PsdOptions::native_layers())
        .is_err());
    assert!(sink.is_empty());
    Ok(())
}
