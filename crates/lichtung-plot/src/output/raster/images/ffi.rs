//! The only unsafe boundary for native image publication. Layouts and
//! signatures mirror `native/images.h`; the libraries never retain inputs.
use std::{ffi::c_char, ptr, sync::Arc};

use super::{operation, Error, PixelBuffer, Result, Timing};
use crate::output::{
    format::{Avif, ImageMetadata, Jp2},
    AvifChroma, PixelFormat, RowOrder,
};

#[repr(C)]
struct Frame {
    rgba: *const u8,
    width: u32,
    height: u32,
    duration_ticks: u64,
}

#[repr(C)]
struct Options {
    quality: i32,
    quality_alpha: i32,
    speed: i32,
    max_threads: i32,
    pixel_format: i32,
    ignore_alpha: i32,
    color_primaries: u16,
    transfer_characteristics: u16,
    matrix_coefficients: u16,
    full_range: i32,
    single_image: i32,
    timescale: u64,
    repetition_count: i32,
    icc_ptr: *const u8,
    icc_len: usize,
    exif_ptr: *const u8,
    exif_len: usize,
    xmp_ptr: *const u8,
    xmp_len: usize,
    pasp_h_spacing: u32,
    pasp_v_spacing: u32,
}

unsafe extern "C" {
    fn modern_avif_encode(
        frames: *const Frame,
        count: usize,
        opts: *const Options,
        out: *mut *mut u8,
        len: *mut usize,
        error: *mut c_char,
        cap: usize,
    ) -> i32;
    fn modern_avif_encode_collection(
        frames: *const Frame,
        count: usize,
        primary: usize,
        opts: *const Options,
        out: *mut *mut u8,
        len: *mut usize,
        error: *mut c_char,
        cap: usize,
    ) -> i32;
    fn modern_avif_free(ptr: *mut u8);
    fn modern_jp2_encode(
        pixels: *const u8,
        width: u32,
        height: u32,
        channels: u32,
        reversible: i32,
        lossy_ratio: f32,
        icc: *const u8,
        icc_len: usize,
        out: *mut *mut u8,
        len: *mut usize,
        error: *mut c_char,
        cap: usize,
    ) -> i32;
    fn modern_jp2_free(ptr: *mut u8);
}

struct Allocation {
    data: *mut u8,
    free: unsafe extern "C" fn(*mut u8),
}

impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: the matching deallocator accepts null; C transfers sole
        // ownership on success. This also runs on cancellation and unwind.
        unsafe { (self.free)(self.data) }
    }
}

/// # Safety
/// The synchronous call must return a null pointer or transfer a single
/// allocation to the caller. On success its first len bytes must be initialized.
/// The supplied free function must accept that allocation and null.
unsafe fn encode(
    name: &str,
    free: unsafe extern "C" fn(*mut u8),
    finish: impl FnOnce(&[u8]) -> Result<Arc<[u8]>>,
    call: impl FnOnce(*mut *mut u8, *mut usize, *mut c_char, usize) -> i32,
) -> Result<Arc<[u8]>> {
    let mut output = Allocation {
        data: ptr::null_mut(),
        free,
    };
    let mut len = 0;
    let mut error = [0u8; 512];
    operation::checkpoint()?;
    let status = call(
        &raw mut output.data,
        &raw mut len,
        error.as_mut_ptr().cast(),
        error.len(),
    );
    operation::checkpoint()?;
    if status != 0 || output.data.is_null() || len == 0 || len > isize::MAX as usize {
        let end = error.iter().position(|b| *b == 0).unwrap_or(error.len());
        let message = String::from_utf8_lossy(&error[..end]);
        return Err(Error::Render(
            format!("{name} encoding failed: {message}").into(),
        ));
    }
    // SAFETY: on success the bridge supplies exactly len initialized bytes
    // in a single live allocation. finish returns owned data before the guard drops.
    let bytes = unsafe { std::slice::from_raw_parts(output.data, len) };
    let result = finish(bytes)?;
    operation::checkpoint()?;
    Ok(result)
}

fn checked(pixels: &PixelBuffer, format: PixelFormat) -> Result<&[u8]> {
    let len = (pixels.width() as usize)
        .checked_mul(pixels.height() as usize)
        .and_then(|n| n.checked_mul(format.channels()));
    if pixels.width() > 32_768
        || pixels.height() > 32_768
        || u64::from(pixels.width()) * u64::from(pixels.height()) > 100_000_000
        || pixels.pixel_format() != format
        || pixels.row_order() != RowOrder::TopDown
        || len != Some(pixels.as_bytes().len())
        || len == Some(0)
    {
        return Err(Error::Render(
            format!("invalid packed {} buffer", format.name()).into(),
        ));
    }
    Ok(pixels.as_bytes())
}

pub(super) fn jp2(pixels: &PixelBuffer, settings: Jp2, icc: &[u8]) -> Result<Arc<[u8]>> {
    let (format, channels) = if settings.alpha {
        (PixelFormat::Rgba8, 4)
    } else {
        (PixelFormat::Rgb8, 3)
    };
    let bytes = checked(pixels, format)?;
    let resolution = pixels.dpi().map(super::jp2::resolution).transpose()?;
    let finish = |bytes: &[u8]| match resolution {
        Some(fields) => super::jp2::with_resolution(bytes, fields),
        None => Ok(Arc::from(bytes)),
    };
    // SAFETY: the checked RGB(A) and ICC slices outlive this synchronous
    // call. encode supplies distinct writable outputs. The JP2 bridge
    // transfers its result to us for release by modern_jp2_free.
    unsafe {
        encode("JP2", modern_jp2_free, finish, |out, len, error, cap| {
            modern_jp2_encode(
                bytes.as_ptr(),
                pixels.width(),
                pixels.height(),
                channels,
                i32::from(settings.ratio.is_none()),
                settings.ratio.unwrap_or(0.),
                icc.as_ptr(),
                icc.len(),
                out,
                len,
                error,
                cap,
            )
        })
    }
}

fn options(
    settings: Avif,
    meta: Option<&ImageMetadata>,
    exif: &[u8],
    timing: Option<&Timing>,
) -> Options {
    let icc = meta.and_then(|m| m.icc.as_deref()).unwrap_or_default();
    let xmp = meta.and_then(|m| m.xmp.as_deref()).unwrap_or_default();
    let (h, v) = settings.pasp.unwrap_or_default();
    let default_chroma = if settings.lossless {
        AvifChroma::Yuv444
    } else {
        AvifChroma::Yuv420
    };
    Options {
        quality: if settings.lossless {
            100
        } else {
            i32::from(settings.quality.unwrap_or(75))
        },
        quality_alpha: 100,
        speed: settings.speed.into(),
        max_threads: 1,
        pixel_format: match settings.chroma.unwrap_or(default_chroma) {
            AvifChroma::Yuv444 => 1,
            AvifChroma::Yuv422 => 2,
            AvifChroma::Yuv420 => 3,
            AvifChroma::Yuv400 => 4,
        },
        ignore_alpha: i32::from(!settings.alpha),
        color_primaries: 1,
        transfer_characteristics: 13,
        matrix_coefficients: if settings.lossless { 0 } else { 6 },
        full_range: i32::from(settings.full_range),
        single_image: i32::from(timing.is_none()),
        timescale: timing.map_or(0, |t| t.timescale),
        repetition_count: timing.map_or(0, |t| t.repetitions),
        icc_ptr: icc.as_ptr(),
        icc_len: icc.len(),
        exif_ptr: exif.as_ptr(),
        exif_len: exif.len(),
        xmp_ptr: xmp.as_ptr(),
        xmp_len: xmp.len(),
        pasp_h_spacing: h,
        pasp_v_spacing: v,
    }
}

pub(super) fn avif(
    pixels: &[PixelBuffer],
    settings: Avif,
    meta: Option<&ImageMetadata>,
    exif: &[u8],
    timing: Option<&Timing>,
) -> Result<Arc<[u8]>> {
    let mut frames = Vec::with_capacity(pixels.len());
    for (index, pixel) in pixels.iter().enumerate() {
        operation::checkpoint()?;
        let bytes = checked(pixel, PixelFormat::Rgba8)?;
        if timing.is_some()
            && (pixel.width(), pixel.height()) != (pixels[0].width(), pixels[0].height())
        {
            return Err(Error::Data(
                format!(
                    "AVIF frame {} dimensions differ from the first frame",
                    index + 1
                )
                .into(),
            ));
        }
        if !settings.alpha {
            for row in bytes.chunks_exact(pixel.stride()) {
                operation::check()?;
                if row.chunks_exact(4).any(|p| p[3] != 255) {
                    return Err(Error::Render(
                        format!(
                            "AVIF image {} requires a matte to omit residual alpha",
                            index + 1
                        )
                        .into(),
                    ));
                }
            }
        }
        frames.push(Frame {
            rgba: bytes.as_ptr(),
            width: pixel.width(),
            height: pixel.height(),
            duration_ticks: timing.map_or(0, |t| u64::from(t.ticks[index])),
        });
    }
    let opts = options(settings, meta, exif, timing);
    let finish = |bytes: &[u8]| Ok(Arc::from(bytes));
    // SAFETY: pixels own the checked RGBA slices, and meta/exif borrow
    // the payloads in opts. All stay alive through the call. encode supplies
    // distinct writable outputs. C reads exactly frames.len() descriptors
    // and transfers its result for release by modern_avif_free.
    unsafe {
        encode("AVIF", modern_avif_free, finish, |out, len, error, cap| {
            if let Some(primary) = settings.primary {
                modern_avif_encode_collection(
                    frames.as_ptr(),
                    frames.len(),
                    primary,
                    &raw const opts,
                    out,
                    len,
                    error,
                    cap,
                )
            } else {
                modern_avif_encode(
                    frames.as_ptr(),
                    frames.len(),
                    &raw const opts,
                    out,
                    len,
                    error,
                    cap,
                )
            }
        })
    }
}
