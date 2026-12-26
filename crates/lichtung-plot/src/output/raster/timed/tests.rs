use super::*;
use std::{io::Cursor, time::Duration};

fn pixel(alpha: u8) -> PixelBuffer {
    PixelBuffer::new(
        vec![255, 0, 0, alpha],
        1,
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    )
}

#[test]
fn a_single_apng_frame_keeps_its_exact_hold() -> Result<()> {
    let bytes = apng(&[pixel(255)], &[FrameDuration::from_ratio(1, 30)?], 1, None)?;
    let reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let frame = reader.info().frame_control.unwrap();
    assert_eq!((frame.delay_num, frame.delay_den), (1, 30));
    Ok(())
}

#[test]
fn gif_reserves_a_clear_background_before_a_transparent_frame() -> Result<()> {
    let delay = FrameDuration::from(Duration::from_millis(10));
    let bytes = gif(&[pixel(255), pixel(0)], &[delay; 2], 1, &Gif::default())?;
    let mut reader = gif::DecodeOptions::new().read_info(&bytes[..]).unwrap();
    let first = reader.read_next_frame().unwrap().unwrap();
    assert_ne!(first.buffer[0], first.transparent.unwrap());
    assert_eq!(first.dispose, gif::DisposalMethod::Background);
    let last = reader.read_next_frame().unwrap().unwrap();
    assert_eq!(Some(last.buffer[0]), last.transparent);
    Ok(())
}

#[test]
fn lossy_webp_keeps_partial_alpha_in_the_second_frame() -> Result<()> {
    let delay = FrameDuration::from(Duration::from_millis(10));
    let bytes = webp(
        &[pixel(255), pixel(128)],
        &[delay; 2],
        1,
        Webp {
            lossless: false,
            quality: None,
        },
    )?;
    let mut reader = image_webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
    let mut buf = [0; 4];
    reader.read_frame(&mut buf).unwrap();
    assert_eq!(buf[3], 255);
    reader.read_frame(&mut buf).unwrap();
    assert_eq!(buf[3], 128);
    Ok(())
}
