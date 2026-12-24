use super::{bmp, PixelBuffer, Result};
use crate::{
    output::{format::BmpDepth, PixelFormat, PpmOptions, PpmTransfer, RowOrder},
    style::OpaqueColor,
    Drawing,
};

#[test]
fn bmp_auto_depth_keeps_the_translucent_bottom_pixel_straight() -> Result<()> {
    let pixels = PixelBuffer::new(
        vec![0, 0, 0, 255, 200, 100, 50, 64],
        1,
        2,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let bytes = bmp::encode(&pixels, BmpDepth::Auto)?;
    let start = u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize;
    assert_eq!(&bytes[66..70], &[0, 0, 0, 255]);
    assert_eq!(&bytes[start..start + 4], &[50, 100, 200, 64]);
    Ok(())
}

#[test]
fn ppm_writes_wide_samples_in_network_order() -> Result<()> {
    let bytes = Drawing::new().size(1, 1).render()?.encode(
        PpmOptions::p6()
            .maxval(1023)?
            .transfer(PpmTransfer::Srgb)
            .transparent(true)
            .matte(OpaqueColor::rgb(255, 85, 0)),
    )?;
    assert_eq!(&*bytes, b"P6\n1 1\n1023\n\x03\xff\x01\x55\x00\x00");
    Ok(())
}
