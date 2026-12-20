use super::*;
use std::time::Duration;
use std::{io::Cursor, num::NonZeroU16};

const DELAYS: [FrameDuration; 2] = [
    FrameDuration::from_duration(Duration::from_millis(200)),
    FrameDuration::from_duration(Duration::from_millis(350)),
];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn row(samples: &[[u8; 4]], dpi: Option<f64>) -> PixelBuffer {
    PixelBuffer::new(
        samples.as_flattened().to_vec(),
        u32::try_from(samples.len()).unwrap(),
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        dpi,
    )
}

fn frames(dpi: Option<f64>) -> [PixelBuffer; 2] {
    [
        row(&[RED, BLUE, RED], dpi),
        row(&[[0; 4], [0, 255, 0, 128], BLUE], dpi),
    ]
}

#[test]
fn one_thirtieth_is_an_exact_apng_hold_only() -> Result<()> {
    let dt = FrameDuration::from_ratio(1, 30)?;
    let pixels = frames(None);
    let bytes = apng(&pixels, &[dt; 2], 1, None)?;
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    for _ in 0..2 {
        reader.next_frame(&mut [0; 12]).unwrap();
        let fc = reader.info().frame_control.unwrap();
        assert_eq!((fc.delay_num, fc.delay_den), (1, 30));
    }
    assert!(gif(&pixels, &[dt; 2], 1, &Gif::default()).is_err());
    assert!(webp(&pixels, &[dt; 2], 1, Webp::default()).is_err());
    Ok(())
}

#[test]
fn apng_preserves_source_alpha_reduced_delays_and_play_count() -> Result<()> {
    let pixels = frames(Some(254.));
    for count in [0, 1, 3] {
        let bytes = apng(&pixels, &DELAYS, count, Some(PngCompression::High))?;
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let animation = reader.info().animation_control.unwrap();
        assert_eq!((animation.num_frames, animation.num_plays), (2, count));
        assert_eq!(reader.info().pixel_dims.unwrap().xppu, 10000);
        for (p, delay) in pixels.iter().zip([(1, 5), (7, 20)]) {
            let mut buf = [0; 12];
            reader.next_frame(&mut buf).unwrap();
            let control = reader.info().frame_control.unwrap();
            assert_eq!(control.blend_op, png::BlendOp::Source);
            assert_eq!((control.delay_num, control.delay_den), delay);
            assert_eq!(buf, p.as_bytes());
        }
    }
    Ok(())
}

#[test]
fn gif_repeats_are_additional_and_opaque_first_frame_clears() -> Result<()> {
    let pixels = [row(&[RED, BLUE], None), row(&[[0; 4], RED], None)];
    for (count, repeat) in [
        (0, gif::Repeat::Infinite),
        (1, gif::Repeat::Finite(0)),
        (3, gif::Repeat::Finite(2)),
        (65536, gif::Repeat::Finite(65535)),
    ] {
        let bytes = gif(&pixels, &DELAYS, count, &Gif::default())?;
        assert_eq!(bytes.windows(11).any(|w| w == b"NETSCAPE2.0"), count != 1);
        let mut decoder = gif::DecodeOptions::new();
        decoder.set_color_output(gif::ColorOutput::RGBA);
        let mut reader = decoder.read_info(&bytes[..]).unwrap();
        for (p, delay) in pixels.iter().zip([20, 35]) {
            let frame = reader.read_next_frame().unwrap().unwrap();
            assert_eq!(frame.delay, delay);
            assert_eq!(frame.dispose, gif::DisposalMethod::Background);
            assert!(frame.transparent.is_some());
            assert_eq!(frame.buffer.as_ref(), p.as_bytes());
        }
        assert!(reader.read_next_frame().unwrap().is_none());
        assert_eq!(reader.repeat(), repeat);
    }
    Ok(())
}

#[test]
fn webp_decodes_both_codecs_with_and_without_extended_static_headers() -> Result<()> {
    use image_webp::{LoopCount, WebPDecoder};
    for dpi in [None, Some(300.)] {
        let pixels = frames(dpi);
        for lossless in [false, true] {
            for count in [0, 1, 3] {
                let bytes = webp(
                    &pixels,
                    &DELAYS,
                    count,
                    Webp {
                        lossless,
                        quality: None,
                    },
                )?;
                let mut reader = WebPDecoder::new(Cursor::new(bytes)).unwrap();
                assert_eq!(reader.num_frames(), 2);
                assert_eq!(
                    reader.loop_count(),
                    NonZeroU16::new(u16::try_from(count).unwrap())
                        .map_or(LoopCount::Forever, LoopCount::Times)
                );
                assert_eq!(
                    reader.exif_metadata().unwrap(),
                    dpi.map(|d| super::super::density::exif(d).unwrap())
                );
                for (p, ms) in pixels.iter().zip([200, 350]) {
                    let mut buf = [0; 12];
                    assert_eq!(reader.read_frame(&mut buf).unwrap(), ms);
                    if lossless {
                        assert_eq!(buf, p.as_bytes());
                    } else {
                        assert_eq!(
                            [buf[3], buf[7], buf[11]],
                            [p.as_bytes()[3], p.as_bytes()[7], 255]
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn single_frame_still_has_timing() -> Result<()> {
    let pixels = [row(&[RED], None)];
    let bytes = apng(&pixels, &[Duration::from_micros(125).into()], 3, None)?;
    let reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    assert_eq!(reader.info().animation_control.unwrap().num_frames, 1);
    let frame = reader.info().frame_control.unwrap();
    assert_eq!((frame.delay_num, frame.delay_den), (1, 8000));
    let bytes = gif(&pixels, &DELAYS[..1], 1, &Gif::default())?;
    let mut reader = gif::DecodeOptions::new().read_info(&bytes[..]).unwrap();
    assert_eq!(reader.read_next_frame().unwrap().unwrap().delay, 20);
    let bytes = webp(&pixels, &DELAYS[..1], 3, Webp::default())?;
    let mut reader = image_webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
    assert!(reader.is_animated());
    assert_eq!(reader.num_frames(), 1);
    assert_eq!(reader.read_frame(&mut [0; 3]).unwrap(), 200);
    Ok(())
}

#[test]
fn rejects_invalid_canvas_inexact_delays_overflow_and_partial_gif_alpha() {
    let pixels = frames(None);
    let one = &pixels[..1];
    assert!(apng(&[], &[], 0, None).is_err());
    assert!(webp(one, &DELAYS, 0, Webp::default()).is_err());
    assert!(gif(&pixels, &DELAYS, 0, &Gif::default()).is_err());
    let mixed = [pixels[0].clone(), row(&[RED], None)];
    assert!(gif(&mixed, &DELAYS, 0, &Gif::default()).is_err());
    for d in [Duration::ZERO, Duration::from_nanos(1), Duration::MAX] {
        assert!(apng(one, &[d.into()], 0, None).is_err());
        assert!(gif(one, &[d.into()], 0, &Gif::default()).is_err());
        assert!(webp(one, &[d.into()], 0, Webp::default()).is_err());
    }
    assert!(gif(
        one,
        &[Duration::from_millis(655_360).into()],
        0,
        &Gif::default()
    )
    .is_err());
    assert!(webp(
        one,
        &[Duration::from_millis(16_777_216).into()],
        0,
        Webp::default()
    )
    .is_err());
    assert!(gif(one, &DELAYS[..1], 65537, &Gif::default()).is_err());
    assert!(webp(one, &DELAYS[..1], 65536, Webp::default()).is_err());
}

#[test]
fn gif_reserves_first_transparency_only_when_needed() -> Result<()> {
    let colors: Vec<_> = (0..=255).map(|c| [c, 0, 0, 255]).collect();
    let pixels = [
        row(&colors, None),
        row(&colors, None),
        row(&[[0; 4]; 256], None),
    ];
    let exact = Gif {
        palette: crate::output::GifPalette::Exact,
        ..Gif::default()
    };
    gif(&pixels[..2], &DELAYS, 1, &exact)?;
    let delays = [DELAYS[0]; 3];
    assert!(gif(&pixels, &delays, 1, &exact).is_err());
    let bytes = gif(&pixels, &delays, 1, &Gif::default())?;
    let mut reader = gif::DecodeOptions::new().read_info(&bytes[..]).unwrap();
    let first = reader.read_next_frame().unwrap().unwrap();
    assert!(!first.buffer.contains(&first.transparent.unwrap()));
    let middle = reader.read_next_frame().unwrap().unwrap();
    assert!(middle.transparent.is_none());
    assert_eq!(middle.dispose, gif::DisposalMethod::Previous);
    assert!(reader
        .read_next_frame()
        .unwrap()
        .unwrap()
        .transparent
        .is_some());
    Ok(())
}
