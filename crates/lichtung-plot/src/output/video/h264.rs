use super::{codec, color, operation, Result, Sample};
use mp4::{AvcConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig};
use openh264::{
    encoder::{
        ColorPrimaries, Encoder, EncoderConfig, MatrixCoefficients, RateControlMode,
        TransferCharacteristics, VuiConfig,
    },
    formats::YUVSlices,
    OpenH264API,
};
use std::io::Cursor;

pub(super) fn encode<'a>(
    samples: impl Iterator<Item = Sample<'a>>,
    w: u32,
    h: u32,
    timescale: u32,
) -> Result<Vec<u8>> {
    let vui = VuiConfig::bt601()
        .color_primaries(ColorPrimaries::Bt709)
        .transfer_characteristics(TransferCharacteristics::Srgb)
        .matrix_coefficients(MatrixCoefficients::Smpte170M)
        .full_range(false);
    let mut encoder = Encoder::with_api_config(
        OpenH264API::from_source(),
        EncoderConfig::new()
            .vui(vui)
            .rate_control_mode(RateControlMode::Off)
            .skip_frames(false),
    )
    .map_err(codec)?;
    let mut avc = AvcConfig {
        width: u16::try_from(w).map_err(codec)?,
        height: u16::try_from(h).map_err(codec)?,
        ..Default::default()
    };
    let config = Mp4Config {
        major_brand: "isom".parse().map_err(codec)?,
        minor_version: 0,
        compatible_brands: vec![
            "isom".parse().map_err(codec)?,
            "avc1".parse().map_err(codec)?,
        ],
        timescale,
    };
    let mut writer = Mp4Writer::write_start(Cursor::new(Vec::new()), &config).map_err(codec)?;
    let width = w as usize;
    for sample in samples {
        operation::checkpoint()?;
        let [luma, cb, cr] = color::yuv420(sample.pixels);
        let yuv = YUVSlices::new(
            (&luma, &cb, &cr),
            (width, h as usize),
            (width, width / 2, width / 2),
        );
        let stream = encoder.encode(&yuv).map_err(codec)?;
        let mut bytes = Vec::new();
        let mut is_sync = false;
        let mut picture = false;
        // avc1 stores the parameter sets in avcC; each sample contains
        // length-prefixed NALs in place of Annex B start codes.
        for i in 0..stream.num_layers() {
            let layer = stream
                .layer(i)
                .ok_or_else(|| codec("missing H.264 layer"))?;
            for j in 0..layer.nal_count() {
                let raw = layer
                    .nal_unit(j)
                    .ok_or_else(|| codec("missing H.264 NAL"))?;
                let nal = raw
                    .strip_prefix(&[0, 0, 0, 1])
                    .or_else(|| raw.strip_prefix(&[0, 0, 1]))
                    .filter(|unit| !unit.is_empty())
                    .ok_or_else(|| codec("invalid Annex B NAL"))?;
                match nal[0] & 31 {
                    7 => parameter_set(&mut avc.seq_param_set, nal)?,
                    8 => parameter_set(&mut avc.pic_param_set, nal)?,
                    kind => {
                        is_sync |= kind == 5;
                        picture |= matches!(kind, 1 | 5);
                        bytes.extend(u32::try_from(nal.len()).map_err(codec)?.to_be_bytes());
                        bytes.extend_from_slice(nal);
                    }
                }
            }
        }
        if !picture {
            return Err(codec("OpenH264 did not emit a picture"));
        }
        if sample.pts == 0 {
            if avc.seq_param_set.len() < 4 || avc.pic_param_set.is_empty() || !is_sync {
                return Err(codec("missing initial H.264 parameter sets or IDR"));
            }
            let mut track = TrackConfig::from(avc.clone());
            track.timescale = timescale;
            writer.add_track(&track).map_err(codec)?;
        }
        writer
            .write_sample(
                1,
                &Mp4Sample {
                    start_time: u64::from(sample.pts),
                    duration: sample.duration,
                    rendering_offset: 0,
                    is_sync,
                    bytes: bytes.into(),
                },
            )
            .map_err(codec)?;
    }
    writer.write_end().map_err(codec)?;
    Ok(writer.into_writer().into_inner())
}

fn parameter_set(set: &mut Vec<u8>, nal: &[u8]) -> Result<()> {
    if set.is_empty() {
        set.extend_from_slice(nal);
    } else if set != nal {
        return Err(codec("H.264 parameter set changed within one avc1 track"));
    }
    Ok(())
}
