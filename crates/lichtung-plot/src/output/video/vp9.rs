use super::{
    codec, color,
    matroska::{self, Block},
    Result, Sample, WebmOptions,
};
use oxideav_core::{CodecId, CodecParameters, PixelFormat};
use rusty_vp9::{Vp9Encoder, Vp9EncoderConfig};

fn encoder(crf: u32) -> Result<Vp9Encoder> {
    let mut encoder = Vp9Encoder::default();
    encoder
        .configure(&Vp9EncoderConfig {
            crf: Some(crf),
            speed: Some(3),
            lag: Some(0),
            ..Default::default()
        })
        .map_err(codec)?;
    Ok(encoder)
}

pub(super) fn encode<'a>(
    samples: impl Iterator<Item = Sample<'a>>,
    width: u32,
    height: u32,
    options: &WebmOptions,
) -> Result<Vec<u8>> {
    let mut params = CodecParameters::video(CodecId::new("vp9"));
    params.width = Some(width);
    params.height = Some(height);
    params.pixel_format = Some(PixelFormat::Yuv420P);

    let mut color = encoder(options.crf)?;
    let mut alpha = options.preserve_alpha.then(|| encoder(10)).transpose()?;
    let stride = width as usize;
    let cw = stride.div_ceil(2);
    let strides = [stride, cw, cw];
    let neutral = vec![
        128;
        if options.preserve_alpha {
            cw * (height as usize).div_ceil(2)
        } else {
            0
        }
    ];
    matroska::mux(
        params,
        samples,
        options.fps,
        options.preserve_alpha,
        |pixels| {
            let [y, u, v] = color::yuv420(pixels);
            color
                .push_frame([&y, &u, &v], strides, width, height)
                .map_err(codec)?;
            let pkt = color.next_packet().map_err(codec)?;
            let mut block = Block {
                data: pkt.data,
                keyframe: pkt.keyframe,
                alpha: None,
            };
            if let Some(enc) = &mut alpha {
                // WebM BlockAddID 1 is a second VP9 picture whose luma
                // carries full-range straight alpha, independent of color.
                let mask: Vec<_> = pixels.as_bytes().chunks_exact(4).map(|p| p[3]).collect();
                enc.push_frame([&mask, &neutral, &neutral], strides, width, height)
                    .map_err(codec)?;
                let pkt = enc.next_packet().map_err(codec)?;
                block.keyframe &= pkt.keyframe;
                block.alpha = Some(pkt.data);
            }
            Ok(block)
        },
    )
}
