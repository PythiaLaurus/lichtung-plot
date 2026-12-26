use super::*;
use crate::{coordinates::Transform2D, output::Format, Color, Element, Plot};
use std::time::Duration;

fn picture(color: Color) -> Result<Output> {
    Plot::drawing()
        .size(64, 48)
        .add(
            Element::rect(0., 0., 48., 48.)?
                .transform(Transform2D::figure_px())
                .fill_paint(color)
                .no_stroke(),
        )?
        .render()
}

const A: FrameDuration = FrameDuration::from_duration(Duration::from_millis(200));
const B: FrameDuration = FrameDuration::from_duration(Duration::from_millis(350));

#[test]
fn offline_frames_keep_each_occurrence_and_exact_boundaries() -> Result<()> {
    let a = picture(Color::rgb(255, 0, 0))?;
    let b = picture(Color::rgb(0, 0, 255))?;
    let frames = [(&a, A), (&b, B), (&a, Duration::from_nanos(1).into())];
    let html = encode(&frames, &FrameHtmlOptions::frames())?;
    let text = std::str::from_utf8(&html).unwrap();
    assert!(text.contains(r#"data-loops="1" data-ends-seconds="1/5 11/20 550000001/1000000000""#));
    let images: Vec<_> = text
        .split("data:image/png;base64,")
        .skip(1)
        .map(|s| STANDARD.decode(s.split('"').next().unwrap()).unwrap())
        .collect();
    assert_eq!(images.len(), 3);
    let png = Format::png().sizing(PngSizing::Source);
    assert_eq!(images[0].as_slice(), a.encode(png.clone())?.as_ref());
    assert_eq!(images[1].as_slice(), b.encode(png)?.as_ref());
    assert_eq!(images[2], images[0]);
    Ok(())
}

#[test]
fn video_embeds_one_pass_and_rejects_unrepresentable_frames() -> Result<()> {
    use oxideav_core::{Demuxer, NullCodecResolver};
    let a = picture(Color::rgb(255, 0, 0))?;
    let b = picture(Color::rgb(0, 0, 255))?;
    let frames = [(&a, A), (&b, B)];
    let webm = FrameHtmlOptions::video(VideoFormat::Webm)
        .transparent(true)
        .loop_count(3);
    let html = encode(&frames, &webm)?;
    let text = std::str::from_utf8(&html).unwrap();
    assert!(text.contains(r#"data-loops="3""#));
    let media = text.split_once("data:video/webm;base64,").unwrap().1;
    let data = STANDARD.decode(media.split('"').next().unwrap()).unwrap();
    let mut reader =
        oxideav_mkv::demux::open_typed(Box::new(std::io::Cursor::new(data)), &NullCodecResolver)
            .unwrap();
    assert!(reader.video_alpha_mode(0).unwrap().has_alpha());
    for (start, length) in [(0, 200), (200, 350)] {
        let packet = reader.next_packet().unwrap();
        assert_eq!((packet.pts, packet.duration), (Some(start), Some(length)));
    }
    // The player repeats one pass. The embedded file must stop after B.
    assert!(matches!(
        reader.next_packet(),
        Err(oxideav_core::Error::Eof)
    ));
    let mp4 = FrameHtmlOptions::video(VideoFormat::Mp4).transparent(true);
    assert!(encode(&frames, &mp4)
        .unwrap_err()
        .to_string()
        .contains("alpha"));
    for invalid in [Duration::ZERO, Duration::from_nanos(1), Duration::MAX] {
        assert!(encode(&[(&a, A), (&b, invalid.into())], &webm)
            .unwrap_err()
            .to_string()
            .contains("frame 1"));
    }
    Ok(())
}
