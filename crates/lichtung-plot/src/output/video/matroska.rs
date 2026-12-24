use super::{codec, operation, PixelBuffer, Result, Sample};
use oxideav_core::{CodecParameters, Muxer as _, Packet, Rational, StreamInfo, TimeBase};
use oxideav_mkv::{
    demux::{AlphaMode, ColourRange, MatrixCoefficients, Primaries, TransferCharacteristics},
    mux::{BlockGroupOptions, MkvBlockAddition, MkvMuxer, MkvTrackTiming, MkvVideoColour},
};
use std::{
    io::{self, Cursor, Seek, SeekFrom, Write},
    sync::{Arc, Mutex},
};

// MkvMuxer owns its seekable writer. Reclaim the allocation after the
// trailer backpatches the duration and cues.
#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Cursor<Vec<u8>>>>);

impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("video buffer poisoned"))?
            .write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Buffer {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("video buffer poisoned"))?
            .seek(pos)
    }
}

pub(super) struct Block {
    pub data: Vec<u8>,
    pub keyframe: bool,
    pub alpha: Option<Vec<u8>>,
}

pub(super) fn mux<'a>(
    params: CodecParameters,
    samples: impl Iterator<Item = Sample<'a>>,
    fps: Option<super::FrameRate>,
    webm_alpha: bool,
    mut encode: impl FnMut(&PixelBuffer) -> Result<Block>,
) -> Result<Vec<u8>> {
    let webm = params.codec_id.as_str() == "vp9";
    let time_base = TimeBase(Rational::new(1, 1000));
    let stream = StreamInfo {
        index: 0,
        time_base,
        duration: None,
        start_time: Some(0),
        params,
    };
    let buf = Buffer::default();
    let writer = Box::new(buf.clone());
    let mut muxer = if webm {
        MkvMuxer::new_webm(writer, &[stream])
    } else {
        MkvMuxer::new_matroska(writer, &[stream])
    }
    .map_err(codec)?;
    muxer.with_duration_finalization().map_err(codec)?;
    if let Some(fps) = fps {
        // DefaultDuration is a nominal nanosecond hint. Actual block
        // boundaries come from the exact rate, never from this rounded value.
        let n = u64::from(fps.numerator());
        let timing = MkvTrackTiming {
            default_duration: Some((1_000_000_000 * u64::from(fps.denominator()) + n / 2) / n),
            ..Default::default()
        };
        muxer.set_track_timing(0, timing).map_err(codec)?;
    }
    muxer
        .set_video_colour(
            0,
            MkvVideoColour {
                matrix_coefficients: if webm {
                    MatrixCoefficients::BT470Bg
                } else {
                    MatrixCoefficients::Identity
                },
                bits_per_channel: 8,
                range: if webm {
                    ColourRange::Broadcast
                } else {
                    ColourRange::Full
                },
                transfer_characteristics: TransferCharacteristics::Iec61966_2_1,
                primaries: Primaries::BT709,
                ..Default::default()
            },
        )
        .map_err(codec)?;
    if webm_alpha {
        muxer.with_webm_lenient().map_err(codec)?;
        muxer
            .set_video_alpha_mode(0, AlphaMode::Present)
            .map_err(codec)?;
        muxer.set_max_block_addition_id(0, 1).map_err(codec)?;
    }
    muxer.write_header().map_err(codec)?;
    for sample in samples {
        operation::checkpoint()?;
        let block = encode(sample.pixels)?;
        let mut packet = Packet::new(0, time_base, block.data).with_keyframe(block.keyframe);
        packet.pts = Some(i64::from(sample.pts));
        packet.dts = packet.pts;
        packet.duration = Some(i64::from(sample.duration));
        let mut group = BlockGroupOptions::default();
        if let Some(alpha) = block.alpha {
            group.additions.push(MkvBlockAddition::codec_defined(alpha));
        }
        // A SimpleBlock would lose BlockDuration, including the final hold.
        muxer
            .write_packet_with_block_group(&packet, &group)
            .map_err(codec)?;
    }
    muxer.write_trailer().map_err(codec)?;
    drop(muxer);
    let buffer = Arc::into_inner(buf.0).ok_or_else(|| codec("Matroska writer still in use"))?;
    Ok(buffer.into_inner().map_err(codec)?.into_inner())
}
