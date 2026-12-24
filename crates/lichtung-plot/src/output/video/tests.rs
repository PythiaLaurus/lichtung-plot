use super::*;
use oxideav_core::{Demuxer, NullCodecResolver};
use std::io::Cursor;
use std::time::Duration;

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> PixelBuffer {
    PixelBuffer::new(
        rgba.repeat((width * height) as usize),
        width,
        height,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    )
}

const A: FrameDuration = FrameDuration::from_duration(Duration::from_millis(200));
const B: FrameDuration = FrameDuration::from_duration(Duration::from_millis(350));

#[test]
fn consecutive_rational_holds_end_at_rounded_absolute_boundaries() -> Result<()> {
    let dt = FrameDuration::from_ratio(1001, 30000)?;
    let fps = FrameRate::from_ratio(30000, 1001)?;
    let first = solid(1, 1, [0, 0, 0, 255]);
    let second = solid(1, 1, [255; 4]);
    let frames = [(&first, dt), (&second, dt)];
    let options = VideoOptions::from(MkvOptions::ffv1().fps(fps));
    let timing = options.timing([dt, dt])?;
    let samples: Vec<_> = timing
        .samples(&frames, options.fps())
        .map(|s| (s.pixels.as_bytes()[0], s.pts, s.duration))
        .collect();
    // Rounding each source hold on its own would end the second frame at 66 ms.
    assert_eq!(samples, [(0, 0, 33), (255, 33, 34)]);
    Ok(())
}

#[test]
fn later_transparency_is_not_silently_discarded_by_h264() {
    let opaque = solid(16, 16, [255; 4]);
    let translucent = solid(16, 16, [0, 0, 0, 128]);
    let error = encode(
        &[(&opaque, A), (&translucent, B)],
        &Mp4Options::h264().into(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("frame 1 has residual alpha"));
}

#[test]
fn webm_alpha_is_attached_to_the_last_block_for_its_entire_hold() {
    let first = solid(17, 17, [255; 4]);
    let last = solid(17, 17, [255, 0, 0, 128]);
    let options = WebmOptions::vp9().preserve_alpha().into();
    let bytes = encode(&[(&first, A), (&last, B)], &options).unwrap();
    let mut reader =
        oxideav_mkv::demux::open_typed(Box::new(Cursor::new(bytes)), &NullCodecResolver).unwrap();
    assert!(reader.video_alpha_mode(0).unwrap().has_alpha());
    reader.next_packet().unwrap();
    let packet = reader.next_packet().unwrap();
    assert_eq!((packet.pts, packet.duration), (Some(200), Some(350)));
    assert_eq!(reader.block_additions()[0].block_add_id(), 1);
}

#[test]
fn mp4_sample_table_keeps_unequal_holds_without_a_forced_rate() {
    let a = solid(16, 16, [0, 0, 0, 255]);
    let b = solid(16, 16, [255; 4]);
    let bytes = encode(&[(&a, A), (&b, B)], &Mp4Options::h264().into()).unwrap();
    let mut reader = mp4::Mp4Reader::read_header(Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(reader.sample_count(1).unwrap(), 2);
    let scale = reader.tracks()[&1].timescale();
    let first = reader.read_sample(1, 1).unwrap().unwrap();
    let last = reader.read_sample(1, 2).unwrap().unwrap();
    assert_eq!(first.duration * 5, scale);
    assert_eq!(last.duration * 20, scale * 7);
}

#[test]
fn explicit_webm_overrides_the_mp4_fallback_before_checking_timing() -> Result<()> {
    use crate::recipe::codec::Codec;
    use toml_edit::DocumentMut;

    let input = "device='webm'".parse::<DocumentMut>().unwrap();
    let mode = VideoOptions::decode(input.as_item(), Some(Mp4Options::h264().into()))?;
    let hold = FrameDuration::from_ratio(1, 30)?;
    // MP4 can keep this duration exactly. WebM without resampling cannot.
    assert!(VideoOptions::from(Mp4Options::h264())
        .timing([hold])
        .is_ok());
    assert!(mode.timing([hold]).is_err());
    Ok(())
}
