use super::{
    codec,
    matroska::{self, Block},
    Result, Sample,
};
use oxideav_core::{CodecId, CodecParameters};
use oxideav_ffv1::{
    encode_configuration_record_with_quant_tables, encode_frame_rgb, ColorspaceType, DecodedFrame,
    DecodedFramePlane, Ffv1ConfigurationRecord, Ffv1SliceHeader, Ffv1Version, PictureStructure,
    QuantizationTableSet,
};

// RFC 9043 §4.1: quantize only prediction contexts. Three active
// differences with 11 signed bins each, two flat tables.
fn contexts() -> QuantizationTableSet {
    let mut tables = [[0; 256]; 5];
    for (table, scale) in tables.iter_mut().zip([1, 11, 121]) {
        for (value, range) in (0..).zip([0..1, 1..3, 3..7, 7..15, 15..31, 31..128]) {
            table[range].fill(value * scale);
        }
        for k in 1..128 {
            table[256 - k] = -table[k];
        }
        table[128] = -table[127];
    }
    QuantizationTableSet {
        tables,
        context_count: 11_u32.pow(3).div_ceil(2),
    }
}

pub(super) fn encode<'a>(
    samples: impl Iterator<Item = Sample<'a>>,
    w: u32,
    h: u32,
    fps: Option<super::FrameRate>,
) -> Result<Vec<u8>> {
    let tables = [contexts()];
    let cols = w.min(2);
    let rows = h.min(2);
    let record = Ffv1ConfigurationRecord {
        version: Ffv1Version::V3,
        micro_version: Some(4),
        coder_type: 1,
        state_transition_delta: [0; 256],
        colorspace_type: ColorspaceType::Rgb,
        bits_per_raw_sample: 8,
        chroma_planes: true,
        log2_h_chroma_subsample: 0,
        log2_v_chroma_subsample: 0,
        extra_plane: true,
        num_h_slices: Some(cols),
        num_v_slices: Some(rows),
        quant_table_set_count: Some(1),
        ec: Some(1),
        intra: Some(true),
        initial_state_delta: None,
    };
    let mut params = CodecParameters::video(CodecId::new("ffv1"));
    params.width = Some(w);
    params.height = Some(h);
    params.extradata =
        encode_configuration_record_with_quant_tables(&record, &tables).map_err(codec)?;
    let mut headers = Vec::new();
    for slice_y in 0..rows {
        for slice_x in 0..cols {
            headers.push(Ffv1SliceHeader {
                slice_x,
                slice_y,
                slice_width: 1,
                slice_height: 1,
                quant_table_set_index_count: 3,
                quant_table_set_index: [0; 3],
                picture_structure: PictureStructure::Progressive,
                picture_structure_raw: 0,
                sar_num: 0,
                sar_den: 0,
            });
        }
    }
    matroska::mux(params, samples, fps, false, |pixels| {
        // The RGB encoder consumes R,G,B,A planes and applies the reversible
        // color transform itself. Preserve RGB even at zero alpha.
        let planes = (0..4)
            .map(|plane_index| DecodedFramePlane {
                plane_index,
                width: w,
                height: h,
                samples: pixels
                    .as_bytes()
                    .chunks_exact(4)
                    .map(|p| i32::from(p[plane_index as usize]))
                    .collect(),
            })
            .collect();
        let frame = DecodedFrame {
            planes,
            width: w,
            height: h,
            bits_per_raw_sample: 8,
            colorspace: ColorspaceType::Rgb,
            keyframe: true,
            slice_headers: headers.clone(),
        };
        let data = encode_frame_rgb(&frame, &record, &tables, &headers, true).map_err(codec)?;
        Ok(Block {
            data,
            keyframe: true,
            alpha: None,
        })
    })
}
