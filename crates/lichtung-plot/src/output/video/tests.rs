use super::*;
use oxideav_core::{Demuxer, NullCodecResolver};
use std::io::Cursor;
use std::time::Duration;

fn fixture(w: u32, h: u32, swap: bool, alpha: bool) -> PixelBuffer {
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let mut color = if (y < h / 2) == swap {
                [240, 20, 30]
            } else {
                [20, 80, 200]
            };
            if x == 5 {
                color = [255, 0, 0];
            }
            if x == w - 6 {
                color = [0, 0, 255];
            }
            if y > h - 9 {
                color = [128, 128, 128];
            }
            data.extend(color);
            let pos = if swap { w - 1 - x } else { x };
            data.push(if alpha {
                [0, 128, 255][(pos * 3 / w) as usize]
            } else {
                255
            });
        }
    }
    PixelBuffer::new(data, w, h, PixelFormat::Rgba8, RowOrder::TopDown, None)
}

const A: FrameDuration = FrameDuration::from_duration(Duration::from_millis(200));
const B: FrameDuration = FrameDuration::from_duration(Duration::from_millis(350));

#[test]
fn rational_cadence_uses_exact_source_boundaries_and_absolute_block_rounding() -> Result<()> {
    let dt = FrameDuration::from_ratio(1001, 30000)?;
    let fps = FrameRate::from_ratio(60000, 2002)?;
    assert_eq!((fps.numerator(), fps.denominator()), (30000, 1001));
    let a = fixture(32, 32, false, false);
    let b = fixture(32, 32, true, false);
    let frames = [(&a, dt), (&b, dt), (&a, dt), (&b, dt)];
    for options in [
        VideoOptions::from(Mp4Options::h264().fps(fps)),
        MovOptions::prores_422_hq().fps(fps).into(),
        MkvOptions::ffv1().fps(fps).into(),
        WebmOptions::vp9().fps(fps).into(),
    ] {
        let timing = options.timing([dt; 4])?;
        assert_eq!(
            timing.source_duration,
            FrameDuration::from_ratio(1001, 7500)?
        );
        assert_eq!(timing.sample_count, 4);
        let samples = timing.samples(&frames, options.fps()).collect::<Vec<_>>();
        assert_eq!(samples.len(), 4);
        for (sample, frame) in samples.iter().zip(&frames) {
            assert!(std::ptr::eq(sample.pixels, frame.0));
        }
        if matches!(options, VideoOptions::Mkv(_) | VideoOptions::Webm(_)) {
            assert_eq!((timing.timescale, timing.duration_ticks), (1000, 133));
            assert_eq!(
                samples
                    .iter()
                    .map(|s| (s.pts, s.duration))
                    .collect::<Vec<_>>(),
                [(0, 33), (33, 34), (67, 33), (100, 33)]
            );
        } else {
            assert_eq!((timing.timescale, timing.duration_ticks), (30000, 4004));
            assert!(samples.iter().all(|s| s.duration == 1001));
        }
    }
    let mode = VideoOptions::from(Mp4Options::h264());
    let timing = mode.timing([FrameDuration::from_ratio(1, 30)?, dt])?;
    assert_eq!((timing.timescale, timing.duration_ticks), (30000, 2001));
    assert!(mode
        .timing([
            FrameDuration::from_ratio(1, 65537)?,
            FrameDuration::from_ratio(1, 65539)?
        ])
        .is_err());
    assert!(VideoOptions::from(MkvOptions::ffv1()).timing([dt]).is_err());
    assert!(VideoOptions::from(Mp4Options::h264().fps(fps))
        .timing([Duration::MAX])
        .is_err());
    Ok(())
}

#[test]
fn source_intervals_are_half_open_and_rounding_is_absolute() {
    let a = fixture(32, 32, false, false);
    let b = fixture(32, 32, true, false);
    let frames = [(&a, A), (&b, B)];
    let options = VideoOptions::from(WebmOptions::vp9().fps(30));
    let timing = options.timing([A, B]).unwrap();
    assert_eq!(
        (timing.sample_count, timing.duration_ticks, timing.timescale),
        (17, 567, 1000)
    );
    let samples: Vec<_> = timing.samples(&frames, options.fps()).collect();
    assert!(samples[..6]
        .iter()
        .all(|s| s.pixels.as_bytes() == a.as_bytes()));
    assert!(samples[6..]
        .iter()
        .all(|s| s.pixels.as_bytes() == b.as_bytes()));
    assert_eq!(samples[6].pts, 200);
    assert_eq!(samples[16].pts + samples[16].duration, 567);
    let tiny = FrameDuration::from(Duration::from_nanos(1));
    let frames = [(&a, tiny), (&b, tiny), (&a, A)];
    let timing = options.timing([tiny, tiny, A]).unwrap();
    let samples: Vec<_> = timing.samples(&frames, options.fps()).collect();
    assert_eq!(samples.len(), 7);
    assert!(samples.iter().all(|s| s.pixels.as_bytes() == a.as_bytes()));
    assert!(VideoOptions::from(WebmOptions::vp9())
        .timing([tiny])
        .is_err());
    assert_eq!(
        VideoOptions::from(Mp4Options::h264())
            .timing([tiny])
            .unwrap()
            .timescale,
        1_000_000_000
    );
    for durations in [
        [Duration::ZERO, Duration::from_secs(1)],
        [Duration::MAX, Duration::from_secs(1)],
    ] {
        assert!(options.timing(durations).is_err());
    }
}

#[test]
fn invalid_modes_fail_before_encoding() {
    let odd = fixture(33, 31, false, false);
    let opaque = fixture(32, 32, false, false);
    let alpha = fixture(32, 32, true, true);
    assert!(encode(&[(&odd, A)], &Mp4Options::h264().into()).is_err());
    assert!(encode(&[(&opaque, A), (&odd, B)], &MkvOptions::ffv1().into()).is_err());
    for options in [
        Mp4Options::h264().into(),
        WebmOptions::vp9().into(),
        MovOptions::prores_422_hq().into(),
    ] {
        assert!(encode(&[(&opaque, A), (&alpha, B)], &options)
            .unwrap_err()
            .to_string()
            .contains("alpha"));
    }
    for options in [
        MovOptions::prores_422_hq().preserve_alpha().into(),
        WebmOptions::vp9().crf(64).into(),
        WebmOptions::vp9()
            .preserve_alpha()
            .matte(crate::style::OpaqueColor::rgb(0, 0, 0))
            .into(),
        Mp4Options::h264().fps(0).into(),
        MkvOptions::ffv1()
            .pixel_format(PixelFormat::PremultipliedBgra8)
            .into(),
    ] {
        assert!(encode(&[(&opaque, A)], &options).is_err());
    }
}

#[test]
fn matroska_blocks_keep_odd_display_size_alpha_and_final_hold() {
    let a = fixture(65, 49, false, true);
    let b = fixture(65, 49, true, true);
    for options in [
        MkvOptions::ffv1().pixel_format(PixelFormat::Bgra8).into(),
        WebmOptions::vp9().crf(24).preserve_alpha().into(),
    ] {
        let bytes = encode(&[(&a, A), (&b, B)], &options).unwrap();
        let mut reader =
            oxideav_mkv::demux::open_typed(Box::new(Cursor::new(bytes)), &NullCodecResolver)
                .unwrap();
        let params = &reader.streams()[0].params;
        assert_eq!((params.width, params.height), (Some(65), Some(49)));
        let webm = matches!(options, VideoOptions::Webm(_));
        let config = (!webm)
            .then(|| oxideav_ffv1::parse_quantization_table_sets(&params.extradata).unwrap());
        for (pixels, start, duration) in [(&a, 0, 200), (&b, 200, 350)] {
            let pkt = reader.next_packet().unwrap();
            assert_eq!((pkt.pts, pkt.duration), (Some(start), Some(duration)));
            if let Some(ref cfg) = config {
                let frame = oxideav_ffv1::decode_frame_rgb(
                    &pkt.data,
                    &cfg.record,
                    &cfg.quant_table_sets,
                    oxideav_ffv1::FramePixelDimensions::new(65, 49).unwrap(),
                    true,
                )
                .unwrap();
                assert_eq!(frame.planes.len(), 4);
                for (i, px) in pixels.as_bytes().chunks_exact(4).enumerate() {
                    for (plane, &value) in frame.planes.iter().zip(px) {
                        assert_eq!(plane.samples[i], i32::from(value));
                    }
                }
            } else {
                assert!(reader.video_alpha_mode(0).unwrap().has_alpha());
                assert_eq!(reader.block_additions()[0].block_add_id(), 1);
            }
        }
    }
}

#[test]
fn movie_tables_describe_real_samples_and_prores_alpha() {
    let a = fixture(64, 48, false, false);
    let b = fixture(64, 48, true, false);
    let frames = [(&a, A), (&b, B)];
    let bytes = encode(&frames, &Mp4Options::h264().into()).unwrap();
    let mut reader = mp4::Mp4Reader::read_header(Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(reader.sample_count(1).unwrap(), 2);
    assert_eq!(reader.tracks()[&1].timescale(), 20);
    assert_eq!(reader.read_sample(1, 1).unwrap().unwrap().duration, 4);
    assert_eq!(reader.read_sample(1, 2).unwrap().unwrap().duration, 7);
    let bytes = encode(&frames, &Mp4Options::h264().fps(20).into()).unwrap();
    let mut reader = mp4::Mp4Reader::read_header(Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(reader.sample_count(1).unwrap(), 11);
    assert_eq!(reader.tracks()[&1].timescale(), 20);
    assert_eq!(reader.read_sample(1, 11).unwrap().unwrap().duration, 1);
    let transparent = fixture(64, 48, true, true);
    for (mode, alpha) in [
        (MovOptions::prores_422_hq(), 0),
        (MovOptions::prores_4444().preserve_alpha(), 2),
    ] {
        let last = if alpha == 0 { &b } else { &transparent };
        let bytes = encode(&[(&a, A), (last, B)], &mode.into()).unwrap();
        let mut reader = oxideav_mov::MovDemuxer::open(Box::new(Cursor::new(bytes))).unwrap();
        for (pts, duration) in [(0, 4), (4, 7)] {
            let (_, sample, data) = reader.read_next().unwrap();
            assert_eq!((sample.pts(), sample.duration), (pts, duration));
            let (header, _) = oxideav_prores::frame::parse_frame(&data).unwrap();
            assert_eq!(header.alpha_channel_type, alpha);
        }
    }
}

#[test]
fn video_recipe_keeps_timing_sampling_and_device_identity() -> Result<()> {
    use crate::{
        output::{ExportRegion, PngSizing},
        recipe::codec::{Codec, Encode},
        style::OpaqueColor,
    };
    use toml_edit::{DocumentMut, Item};

    for mode in [
        VideoOptions::from(Mp4Options::h264().fps(FrameRate::from_ratio(30000, 1001)?)),
        VideoOptions::from(Mp4Options::h264().matte(OpaqueColor::rgb(1, 2, 3))),
        WebmOptions::vp9()
            .fps(30)
            .crf(24)
            .preserve_alpha()
            .transparent(true)
            .sizing(PngSizing::Dpi(192.))
            .region(ExportRegion::tight().pad_layout())
            .into(),
        MkvOptions::ffv1().sizing(PngSizing::Source).into(),
        MovOptions::prores_422_hq()
            .sizing(PngSizing::Width(512))
            .into(),
        MovOptions::prores_4444()
            .preserve_alpha()
            .sizing(PngSizing::Scale(1.5))
            .fps(20)
            .into(),
    ] {
        let mut item = Item::Value(mode.encode());
        assert_eq!(item.get("fps").is_some(), mode.fps().is_some());
        assert_eq!(VideoOptions::decode(&item, None)?, mode);
        item.as_table_like_mut().unwrap().remove("device");
        let base = match mode {
            VideoOptions::Mp4(_) => Mp4Options::default().into(),
            VideoOptions::Webm(_) => WebmOptions::default().into(),
            VideoOptions::Mkv(_) => MkvOptions::default().into(),
            VideoOptions::Mov(_) => MovOptions::default().into(),
        };
        assert_eq!(VideoOptions::decode(&item, Some(base))?, mode);
    }
    let input = "device='webm'\nregion='tight'\npad='layout'\nheight=501"
        .parse::<DocumentMut>()
        .unwrap();
    let mode = VideoOptions::decode(input.as_item(), Some(Mp4Options::h264().into()))?;
    assert_eq!(
        mode,
        WebmOptions::vp9()
            .region(ExportRegion::tight().pad_layout())
            .sizing(PngSizing::Height(501))
            .into()
    );
    assert_eq!(mode.timing([A, B])?.sample_count, 2);
    Ok(())
}

#[test]
fn video_recipe_rejects_incompatible_fields_and_sampling() {
    use crate::recipe::codec::Codec;
    use toml_edit::DocumentMut;
    for text in [
        "device='mp4'\nloop_count=0",
        "device='mp4'\nalpha='preserve'",
        "device='mp4'\ncodec='vp9'",
        "device='mp4'\nfps=0",
        "device='webm'\nfps='2001/2'",
        "device='mov'\nfps='1/0'",
        "device='mp4'\nfps=29.97",
        "device='webm'\nfps=1001",
        "device='webm'\ncrf=64",
        "device='webm'\nalpha='preserve'\nmatte='#ffffff'",
        "device='mkv'\npixel_format='rgba8'",
        "device='mkv'\ncrf=24",
        "device='mov'\nprofile='prores_422_hq'\nalpha='preserve'",
        "device='mov'\nalpha='preserve'",
        "device='mov'\nwidth=123\nscale=1",
        "device='mkv'\nregion={kind='tight',pad=2}\npad=1",
        "device='mov'\ndpi=0",
    ] {
        let doc = text.parse::<DocumentMut>().unwrap();
        assert!(VideoOptions::decode(doc.as_item(), None).is_err(), "{text}");
    }
}
