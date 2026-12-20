use super::{codec, color, operation, MovOptions, MovProfile, Result, Sample};
use oxideav_core::{CodecId, CodecParameters, Frame, PixelFormat, Rational, VideoFrame};
use oxideav_mov::{
    read_atom_header, ColorParameters, ColorParametersKind, MovMuxer, MuxSample, MuxTrackKind,
    VisualExtensions,
};
use oxideav_prores::{
    alpha::AlphaChannelType,
    encoder::{make_encoder_with_config, EncoderConfig},
    frame::{frame_rate_code_from_rational, FrameMeta, Profile},
};
use std::io::Cursor;

pub(super) fn encode<'a>(
    samples: impl Iterator<Item = Sample<'a>>,
    w: u32,
    h: u32,
    timescale: u32,
    options: &MovOptions,
) -> Result<Vec<u8>> {
    let alpha = options.profile == MovProfile::ProRes4444;
    let (profile, format, layout) = if alpha {
        (Profile::Prores4444, *b"ap4h", PixelFormat::Yuva444P10Le)
    } else {
        (Profile::Hq, *b"apch", PixelFormat::Yuv422P10Le)
    };
    let mut params = CodecParameters::video(CodecId::new("prores"));
    params.width = Some(w);
    params.height = Some(h);
    params.pixel_format = Some(layout);
    params.frame_rate = options
        .fps
        .map(|fps| Rational::new(i64::from(fps.numerator()), i64::from(fps.denominator())));
    let meta = FrameMeta::default()
        .with_aspect_ratio_information(1)
        .with_frame_rate_code(params.frame_rate.map_or(0, frame_rate_code_from_rational))
        .with_color_primaries(1)
        .with_transfer_characteristic(1)
        .with_matrix_coefficients(1);
    let mut cfg = EncoderConfig::signature_for_profile(profile).with_meta(meta);
    if alpha {
        cfg.quantization_index = Some(1);
        cfg.alpha_channel_type = Some(AlphaChannelType::Sixteen);
    }
    let mut encoder = make_encoder_with_config(&params, cfg).map_err(codec)?;
    let mut track = Vec::new();
    for sample in samples {
        operation::checkpoint()?;
        encoder
            .send_frame(&Frame::Video(VideoFrame {
                pts: Some(i64::from(sample.pts)),
                planes: color::prores(sample.pixels, alpha),
            }))
            .map_err(codec)?;
        let packet = encoder.receive_packet().map_err(codec)?;
        track.push(MuxSample {
            data: packet.data,
            duration: sample.duration,
            keyframe: true,
            composition_offset: 0,
        });
    }
    let mut mux = MovMuxer::new().with_movie_timescale(timescale);
    let id = mux.add_track(
        MuxTrackKind::Video {
            format,
            width: u16::try_from(w).map_err(codec)?,
            height: u16::try_from(h).map_err(codec)?,
        },
        timescale,
        track,
        &[],
    );
    mux.set_visual_extensions(
        id,
        VisualExtensions {
            colr: Some(ColorParameters {
                kind: ColorParametersKind::Nclc {
                    primaries: 1,
                    transfer: 1,
                    matrix: 1,
                },
            }),
            ..Default::default()
        },
    )
    .map_err(codec)?;
    let mut out = Cursor::new(Vec::new());
    mux.write_to(&mut out).map_err(codec)?;
    let mut bytes = out.into_inner();
    if alpha {
        mark_alpha(&mut bytes)?;
    }
    Ok(bytes)
}

fn child(mut bytes: &mut [u8], fourcc: [u8; 4]) -> Result<&mut [u8]> {
    while let Some(atom) = read_atom_header(&mut Cursor::new(&*bytes)).map_err(codec)? {
        let end = usize::try_from(atom.total_size.unwrap_or(bytes.len() as u64)).map_err(codec)?;
        let start = usize::try_from(atom.header_len).map_err(codec)?;
        if start >= end || end > bytes.len() {
            return Err(codec("invalid MOV atom size"));
        }
        if atom.fourcc == fourcc {
            return Ok(&mut bytes[start..end]);
        }
        bytes = &mut bytes[end..];
    }
    Err(codec(format!(
        "missing MOV atom {}",
        String::from_utf8_lossy(&fourcc)
    )))
}

// oxideav-mov 0.0.7 emits depth 24 for every visual entry. Verify the
// single ap4h description before marking its real fourth channel (QTFF).
fn mark_alpha(mut bytes: &mut [u8]) -> Result<()> {
    for id in [*b"moov", *b"trak", *b"mdia", *b"minf", *b"stbl", *b"stsd"] {
        bytes = child(bytes, id)?;
    }
    if !bytes.starts_with(&[0, 0, 0, 0, 0, 0, 0, 1]) {
        return Err(codec("expected one MOV sample description"));
    }
    let entries = &mut bytes[8..];
    let entry = child(entries, *b"ap4h")?;
    if entry.len() < 78 || entry[74..76] != 24_u16.to_be_bytes() {
        return Err(codec("unexpected ProRes 4444 sample description depth"));
    }
    entry[74..76].copy_from_slice(&32_u16.to_be_bytes());
    Ok(())
}
