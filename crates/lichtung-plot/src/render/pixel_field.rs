//! Immutable, callback-free frozen pixel fields and single-stage binary64 resampling.
//!
//! Scalar `PixelData` with `InterpolationStage::Values` retains its validated scalar
//! grid, callback-free color mapping, and placement inverse so both 1x portable SVG
//! embedding and arbitrary-DPI/scale PNG/`pixels()` publication filter raw scalar values
//! exactly once before colormapping — without forced upsampling, arbitrary fixed size
//! clamps, double RGBA filtering, or replay-time user callback invocation.

use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD, Engine as _};

use crate::coordinates::{Affine2D, Inverse2D};
use crate::elements::ImageSampling;
use crate::layout::Projection;
use crate::theme::ContinuousColors;
use crate::{Color, Error, Result};

/// Premultiplied binary64 sRGB pixel `[r * a, g * a, b * a, a]`.
pub(crate) type PremulPixel = [f64; 4];

/// Callback-free frozen scalar-to-color mapping retained inside [`FrozenPixelImage`].
#[derive(Debug, Clone)]
pub(crate) enum FrozenScalarScale {
    /// Grid contains only missing (`None`) samples with no explicit domain.
    AllMissing,
    /// Validated continuous color scale whose normalization is strictly callback-free.
    Continuous(Box<ContinuousColors>),
}

impl FrozenScalarScale {
    #[inline]
    pub(crate) fn eval_premul(&self, value: f64, missing: PremulPixel) -> Result<PremulPixel> {
        match self {
            Self::AllMissing => Ok(missing),
            Self::Continuous(scale) => Ok(color_to_premul(scale.color_rgba(Some(value))?)),
        }
    }
}

/// Immutable pixel data backing a deferred inline image field.
#[derive(Debug, Clone)]
pub(crate) enum FrozenPixelSource {
    /// Row-major `height * width` validated finite scalar values (`row = 0` is first input row).
    Scalar {
        values: Arc<[Option<f64>]>,
        scale: FrozenScalarScale,
        missing: PremulPixel,
    },
    /// Row-major `height * width * 4` straight `RGBA8` pixels (`row = 0` is first input row).
    Rgba8 { pixels: Arc<[u8]> },
}

/// Exact mapping from `<image>` local CSS coordinates `(lx, ly)` in `[0, img_w] x [0, img_h]`
/// to raw source normalized coordinates `(u, v)` in `[0, 1] x [0, 1]` (where `u = 0` is the
/// left edge of column `0` and `v = 0` is the top edge of input row `0`).
#[derive(Debug, Clone)]
pub(crate) enum FrozenPixelMapping {
    /// Affine image placement; signed `u_span`/`v_span` encode axis reversals and sub-rect clipping.
    Affine {
        img_w: f64,
        img_h: f64,
        u_start: f64,
        u_span: f64,
        v_start: f64,
        v_span: f64,
    },
    /// Nonlinear portable `Projection` inverse (built-in 1D scales, axis breaks, portable 2D coords).
    Nonlinear {
        box_left: f64,
        box_top: f64,
        figure_height: f64,
        projection: Box<Projection>,
        before_inv: Option<Affine2D>,
        after_inv: Option<Affine2D>,
        extent: (f64, f64, f64, f64),
        row0_at_ey1: bool,
    },
}

/// Callback-free deferred pixel field shared by portable SVG generation, exact binary64
/// rasterization (`pixels()`, `encode("png")`, `sampled_ink()`), and exact picking.
#[derive(Debug, Clone)]
pub(crate) struct FrozenPixelImage {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) sampling: ImageSampling,
    pub(crate) source: FrozenPixelSource,
    pub(crate) mapping: FrozenPixelMapping,
}

// `FrozenPixelImage` is only retained inside `CanonicalInlineImage::deferred` after
// callback-bearing `Normalization::Function` is frozen into `ControlPoints` and when
// `Projection::has_callbacks()` is false, so retained instances hold pure immutable data
// with zero user closures or interior mutability.
impl std::panic::UnwindSafe for FrozenPixelImage {}
impl std::panic::RefUnwindSafe for FrozenPixelImage {}

#[inline]
pub(crate) fn color_to_premul(color: Color) -> PremulPixel {
    let a = color.get_alpha().clamp(0.0, 1.0);
    [
        (f64::from(color.red()) / 255.0) * a,
        (f64::from(color.green()) / 255.0) * a,
        (f64::from(color.blue()) / 255.0) * a,
        a,
    ]
}

#[inline]
pub(crate) fn color_to_rgba8_ties_even(color: Color) -> [u8; 4] {
    let a = super::raster::sample_byte(color.get_alpha());
    if a == 0 {
        [0, 0, 0, 0]
    } else {
        [color.red(), color.green(), color.blue(), a]
    }
}

#[inline]
pub(crate) fn premul_to_rgba8_ties_even(pixel: PremulPixel) -> [u8; 4] {
    let alpha = super::raster::sample_byte(pixel[3]);
    if alpha == 0 {
        [0, 0, 0, 0]
    } else {
        [
            super::raster::sample_byte(pixel[0] / pixel[3]),
            super::raster::sample_byte(pixel[1] / pixel[3]),
            super::raster::sample_byte(pixel[2] / pixel[3]),
            alpha,
        ]
    }
}

#[inline]
fn lerp_premul(a: PremulPixel, b: PremulPixel, t: f64) -> PremulPixel {
    let inv = 1.0 - t;
    [
        a[0] * inv + b[0] * t,
        a[1] * inv + b[1] * t,
        a[2] * inv + b[2] * t,
        a[3] * inv + b[3] * t,
    ]
}

/// Resolve the 1x CSS pixel count for one embedded SVG axis, snapping within floating-point
/// epsilon of exact integers (e.g. `142.3 - 42.3`) and keeping 1-cell affine strips at length `1`.
pub(crate) fn resolve_css_axis_pixels(
    css_span: f64,
    source_len: usize,
    collapse_singleton: bool,
) -> Result<u32> {
    if !css_span.is_finite() || css_span <= 0.0 {
        return Err(Error::Render(
            "pixel image CSS target dimension must be finite and positive".into(),
        ));
    }
    if collapse_singleton && source_len == 1 {
        return Ok(1);
    }
    let nearest = css_span.round();
    let snapped = if nearest >= 1.0 && (css_span - nearest).abs() <= 1e-9 * css_span.max(1.0) {
        nearest
    } else {
        (css_span + 0.5).floor().max(1.0)
    };
    if !snapped.is_finite() || snapped > f64::from(u32::MAX) {
        // Defer to `validate_png_target_dimensions` for structured `BudgetExceeded`.
        crate::scene::validate_png_target_dimensions(u32::MAX, 1)?;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "snapped is validated finite and within 1..=u32::MAX"
    )]
    Ok(snapped as u32)
}

/// Allocate a fallible RGBA8 buffer after checking the canonical raster dimension/pixel limits.
pub(crate) fn allocate_rgba8_buffer(width: usize, height: usize) -> Result<(u32, u32, Vec<u8>)> {
    let w32 = u32::try_from(width).unwrap_or(u32::MAX);
    let h32 = u32::try_from(height).unwrap_or(u32::MAX);
    if width == 0 || height == 0 {
        return Err(Error::Data(
            "pixel image dimensions must be at least 1x1".into(),
        ));
    }
    crate::scene::validate_png_target_dimensions(w32, h32)?;
    let byte_len = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| Error::Render("pixel image byte count overflow".into()))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(byte_len).map_err(|_| {
        Error::Render(
            format!(
                "unable to allocate {width}x{height} RGBA8 pixel image buffer ({byte_len} bytes)"
            )
            .into(),
        )
    })?;
    buf.resize(byte_len, 0);
    Ok((w32, h32, buf))
}

/// Encode straight RGBA8 pixels with cooperative cancellation between rows.
pub(crate) fn encode_rgba8_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write as _;

    crate::scene::validate_png_target_dimensions(width, height)?;
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| Error::Render("pixel image byte count overflow".into()))?;
    if rgba.len() != expected {
        return Err(Error::Render(
            "pixel image buffer length does not match dimensions".into(),
        ));
    }
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| Error::Render(format!("encode pixel image header: {e}").into()))?;
        let row_bytes = width as usize * 4;
        let mut stream = writer
            .stream_writer_with_size(64 * 1024)
            .map_err(|e| Error::Render(format!("encode pixel image stream: {e}").into()))?;
        for row in rgba.chunks_exact(row_bytes) {
            crate::operation::checkpoint()?;
            stream
                .write_all(row)
                .map_err(|e| Error::Render(format!("encode pixel image body: {e}").into()))?;
        }
        stream
            .finish()
            .map_err(|e| Error::Render(format!("finish pixel image stream: {e}").into()))?;
        writer
            .finish()
            .map_err(|e| Error::Render(format!("finish pixel image PNG: {e}").into()))?;
    }
    crate::operation::checkpoint()?;
    Ok(png_bytes)
}

pub(crate) fn encode_rgba8_png_data_uri(width: u32, height: u32, rgba: &[u8]) -> Result<String> {
    let png_bytes = encode_rgba8_png(width, height, rgba)?;
    let encoded_len = png_bytes.len().div_ceil(3).saturating_mul(4);
    let prefix = "data:image/png;base64,";
    let mut uri = String::new();
    uri.try_reserve_exact(prefix.len().saturating_add(encoded_len))
        .map_err(|_| Error::Render("unable to reserve inline PNG data URI".into()))?;
    uri.push_str(prefix);
    STANDARD.encode_string(&png_bytes, &mut uri);
    Ok(uri)
}

#[inline]
fn affine_axis_coord(local: f64, img_span: f64, start: f64, span: f64, src_len: usize) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "bounded image grid dimension")]
    let len_f = src_len as f64;
    let is_unit_fwd = start == 0.0 && span.to_bits() == 1.0_f64.to_bits();
    let is_unit_rev =
        start.to_bits() == 1.0_f64.to_bits() && span.to_bits() == (-1.0_f64).to_bits();
    if is_unit_fwd && img_span.to_bits() == len_f.to_bits() {
        return local - 0.5;
    }
    if is_unit_rev && img_span.to_bits() == len_f.to_bits() {
        return (len_f - 0.5) - local;
    }
    if is_unit_fwd {
        return (local * len_f) / img_span - 0.5;
    }
    if is_unit_rev {
        return (len_f - (local * len_f) / img_span) - 0.5;
    }
    let u = start + (local / img_span) * span;
    u * len_f - 0.5
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper borrowing FrozenPixelMapping::Nonlinear fields directly"
)]
fn invert_nonlinear_css(
    css: (f64, f64),
    figure_height: f64,
    projection: &Projection,
    before_inv: Option<Affine2D>,
    after_inv: Option<Affine2D>,
    extent: (f64, f64, f64, f64),
    row0_at_ey1: bool,
    width: usize,
    height: usize,
) -> Option<(f64, f64)> {
    let mut c = css;
    if let Some(inv) = after_inv {
        c = inv.apply(c);
        if !c.0.is_finite() || !c.1.is_finite() {
            return None;
        }
    }
    let py = figure_height - c.1;
    let inv = projection.unproject_2d(c.0, py).ok()?;
    let candidates: small_candidates::Candidates = match inv {
        Inverse2D::Unique(p) => small_candidates::Candidates::One(p),
        Inverse2D::Multiple(pts) => small_candidates::Candidates::Many(pts),
        Inverse2D::None | Inverse2D::Continuous | Inverse2D::Unsupported => return None,
    };
    let (ex0, ex1, ey0, ey1) = extent;
    let x_span = ex1 - ex0;
    let y_span = ey1 - ey0;
    if x_span == 0.0 || y_span == 0.0 {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "bounded image grid dimensions")]
    let (wf, hf) = (width as f64, height as f64);
    for raw in candidates.as_slice() {
        let mut p = (raw[0], raw[1]);
        if let Some(binv) = before_inv {
            p = binv.apply(p);
        }
        if !p.0.is_finite() || !p.1.is_finite() {
            continue;
        }
        let u = (p.0 - ex0) / x_span;
        let v_raw = (p.1 - ey0) / y_span;
        if (-1e-12..=1.0 + 1e-12).contains(&u) && (-1e-12..=1.0 + 1e-12).contains(&v_raw) {
            let u = u.clamp(0.0, 1.0);
            let v = if row0_at_ey1 {
                1.0 - v_raw.clamp(0.0, 1.0)
            } else {
                v_raw.clamp(0.0, 1.0)
            };
            return Some((u * wf - 0.5, v * hf - 0.5));
        }
    }
    None
}

mod small_candidates {
    pub(super) enum Candidates {
        One([f64; 2]),
        Many(Vec<[f64; 2]>),
    }
    impl Candidates {
        pub(super) fn as_slice(&self) -> &[[f64; 2]] {
            match self {
                Self::One(p) => std::slice::from_ref(p),
                Self::Many(v) => v.as_slice(),
            }
        }
    }
}

enum AxisFilter {
    Taps {
        count: usize,
        items: [(usize, f64); 2],
    },
    Box {
        start: usize,
        end: usize,
        a: f64,
        b: f64,
    },
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "indices are clamped to validated 0..len grid bounds"
)]
fn axis_filter(coord: f64, step: f64, len: usize) -> AxisFilter {
    if len == 1 {
        return AxisFilter::Taps {
            count: 1,
            items: [(0, 1.0), (0, 0.0)],
        };
    }
    if !step.is_finite() || step <= 1.0 + 1e-12 {
        let max_idx = (len - 1) as f64;
        let clamped = coord.clamp(0.0, max_idx);
        let i0 = clamped.floor() as usize;
        let i1 = (i0 + 1).min(len - 1);
        let w = (clamped - i0 as f64).clamp(0.0, 1.0);
        if i0 == i1 || w == 0.0 {
            AxisFilter::Taps {
                count: 1,
                items: [(i0, 1.0), (0, 0.0)],
            }
        } else if w.to_bits() == 1.0_f64.to_bits() {
            AxisFilter::Taps {
                count: 1,
                items: [(i1, 1.0), (0, 0.0)],
            }
        } else {
            AxisFilter::Taps {
                count: 2,
                items: [(i0, 1.0 - w), (i1, w)],
            }
        }
    } else {
        let half = 0.5 * step;
        let a = (coord - half).max(-0.5);
        let b = (coord + half).min(len as f64 - 0.5);
        if b <= a {
            let idx = if coord <= 0.0 { 0 } else { len - 1 };
            return AxisFilter::Taps {
                count: 1,
                items: [(idx, 1.0), (0, 0.0)],
            };
        }
        let start = (a + 0.5).floor().clamp(0.0, (len - 1) as f64) as usize;
        let end = ((b + 0.5).ceil().clamp(1.0, len as f64) as usize) - 1;
        AxisFilter::Box { start, end, a, b }
    }
}

impl AxisFilter {
    #[inline]
    fn for_each(&self, mut f: impl FnMut(usize, f64)) {
        match *self {
            Self::Taps { count, items } => {
                for &(idx, w) in &items[..count] {
                    if w > 0.0 {
                        f(idx, w);
                    }
                }
            }
            Self::Box { start, end, a, b } => {
                for idx in start..=end {
                    #[expect(clippy::cast_precision_loss, reason = "bounded grid index")]
                    let cf = idx as f64;
                    let w = (b.min(cf + 0.5) - a.max(cf - 0.5)).max(0.0);
                    if w > 0.0 {
                        f(idx, w);
                    }
                }
            }
        }
    }
}

impl FrozenPixelImage {
    /// Bound paint from the frozen source, independently of preview resolution.
    /// Affine crops retain adjacent bilinear taps; box filters stay inside the
    /// crop. For nonlinear inverses conservatively include the entire grid.
    pub(crate) fn may_paint(&self) -> Result<bool> {
        let (cols, rows) = match self.mapping {
            FrozenPixelMapping::Affine {
                u_start,
                u_span,
                v_start,
                v_span,
                ..
            } => {
                let support = |start: f64, span: f64, len: usize| {
                    let end = start + span;
                    let extra = if self.sampling == ImageSampling::Nearest {
                        0.
                    } else {
                        0.5
                    };
                    #[expect(
                        clippy::cast_precision_loss,
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "bounded grid dimensions; saturating casts clamp negative tap indices"
                    )]
                    {
                        let lo = (start.min(end) * len as f64 - extra).floor() as usize;
                        let hi = (start.max(end) * len as f64 + extra).ceil() as usize;
                        lo.min(len - 1)..hi.clamp(1, len)
                    }
                };
                (
                    support(u_start, u_span, self.width),
                    support(v_start, v_span, self.height),
                )
            }
            FrozenPixelMapping::Nonlinear { .. } => (0..self.width, 0..self.height),
        };
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for row in rows {
            let offset = row * self.width;
            let range = offset + cols.start..offset + cols.end;
            match &self.source {
                FrozenPixelSource::Rgba8 { pixels } => {
                    for chunk in pixels[range.start * 4..range.end * 4].chunks(4096 * 4) {
                        crate::operation::checkpoint()?;
                        if chunk.chunks_exact(4).any(|p| p[3] != 0) {
                            return Ok(true);
                        }
                    }
                }
                FrozenPixelSource::Scalar {
                    values, missing, ..
                } => {
                    for chunk in values[range].chunks(4096) {
                        crate::operation::checkpoint()?;
                        for &value in chunk {
                            if let Some(v) = value {
                                low = low.min(v);
                                high = high.max(v);
                            } else if missing[3] > 0. {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
        // Only Values + bilinear retains scalars. Both filters clamp the
        // weighted mean to the extrema of their non-missing taps.
        if let FrozenPixelSource::Scalar {
            scale: FrozenScalarScale::Continuous(scale),
            ..
        } = &self.source
        {
            if low <= high {
                return scale.may_paint_interval(low, high);
            }
        }
        Ok(false)
    }

    /// Sample exact premultiplied binary64 sRGB color at `<image>`-local coordinates `(lx, ly)`
    /// with per-device-pixel local footprint Jacobian `(dlx_dx, dlx_dy, dly_dx, dly_dy)`.
    #[expect(
        clippy::similar_names,
        reason = "standard 2D Jacobian derivative notation (lx/ly and fx/fy wrt x/y)"
    )]
    pub(crate) fn sample_local(
        &self,
        lx: f64,
        ly: f64,
        dlx_dx: f64,
        dlx_dy: f64,
        dly_dx: f64,
        dly_dy: f64,
    ) -> Result<PremulPixel> {
        let (fx, fy, step_x, step_y) = match &self.mapping {
            FrozenPixelMapping::Affine {
                img_w,
                img_h,
                u_start,
                u_span,
                v_start,
                v_span,
            } => {
                let fx = affine_axis_coord(lx, *img_w, *u_start, *u_span, self.width);
                let fy = affine_axis_coord(ly, *img_h, *v_start, *v_span, self.height);
                #[expect(clippy::cast_precision_loss, reason = "bounded image grid dimensions")]
                let (sx_scale, sy_scale) = (
                    (u_span.abs() * self.width as f64) / *img_w,
                    (v_span.abs() * self.height as f64) / *img_h,
                );
                let step_x = (dlx_dx * sx_scale).hypot(dlx_dy * sx_scale);
                let step_y = (dly_dx * sy_scale).hypot(dly_dy * sy_scale);
                (fx, fy, step_x, step_y)
            }
            FrozenPixelMapping::Nonlinear {
                box_left,
                box_top,
                figure_height,
                projection,
                before_inv,
                after_inv,
                extent,
                row0_at_ey1,
            } => {
                let Some((fx, fy)) = invert_nonlinear_css(
                    (box_left + lx, box_top + ly),
                    *figure_height,
                    projection,
                    *before_inv,
                    *after_inv,
                    *extent,
                    *row0_at_ey1,
                    self.width,
                    self.height,
                ) else {
                    return Ok([0.0, 0.0, 0.0, 0.0]);
                };
                let (mut dfx_dx, mut dfy_dx) = (0.0, 0.0);
                let (mut dfx_dy, mut dfy_dy) = (0.0, 0.0);
                let eps = 0.5;
                if let Some((nx, ny)) = invert_nonlinear_css(
                    (box_left + lx + dlx_dx * eps, box_top + ly + dly_dx * eps),
                    *figure_height,
                    projection,
                    *before_inv,
                    *after_inv,
                    *extent,
                    *row0_at_ey1,
                    self.width,
                    self.height,
                ) {
                    dfx_dx = (nx - fx) / eps;
                    dfy_dx = (ny - fy) / eps;
                }
                if let Some((nx, ny)) = invert_nonlinear_css(
                    (box_left + lx + dlx_dy * eps, box_top + ly + dly_dy * eps),
                    *figure_height,
                    projection,
                    *before_inv,
                    *after_inv,
                    *extent,
                    *row0_at_ey1,
                    self.width,
                    self.height,
                ) {
                    dfx_dy = (nx - fx) / eps;
                    dfy_dy = (ny - fy) / eps;
                }
                let step_x = dfx_dx.hypot(dfx_dy);
                let step_y = dfy_dx.hypot(dfy_dy);
                (fx, fy, step_x, step_y)
            }
        };
        self.sample_source(fx, fy, step_x, step_y)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        clippy::too_many_lines,
        reason = "clamped indices lie within validated 0..width and 0..height; unified scalar/rgba nearest/bilinear/box sampling"
    )]
    pub(crate) fn sample_source(
        &self,
        fx: f64,
        fy: f64,
        step_x: f64,
        step_y: f64,
    ) -> Result<PremulPixel> {
        match &self.source {
            FrozenPixelSource::Scalar {
                values,
                scale,
                missing,
            } => {
                if self.sampling == ImageSampling::Nearest {
                    let c = (fx + 0.5).floor().clamp(0.0, (self.width - 1) as f64) as usize;
                    let r = (fy + 0.5).floor().clamp(0.0, (self.height - 1) as f64) as usize;
                    return match values[r * self.width + c] {
                        Some(v) => scale.eval_premul(v, *missing),
                        None => Ok(*missing),
                    };
                }
                if step_x <= 1.0 + 1e-12 && step_y <= 1.0 + 1e-12 {
                    let cx = fx.clamp(0.0, (self.width - 1) as f64);
                    let cy = fy.clamp(0.0, (self.height - 1) as f64);
                    let x0 = cx.floor() as usize;
                    let x1 = (x0 + 1).min(self.width - 1);
                    let y0 = cy.floor() as usize;
                    let y1 = (y0 + 1).min(self.height - 1);
                    let wx = (cx - x0 as f64).clamp(0.0, 1.0);
                    let wy = (cy - y0 as f64).clamp(0.0, 1.0);
                    if (x0 == x1 || wx == 0.0) && (y0 == y1 || wy == 0.0) {
                        return match values[y0 * self.width + x0] {
                            Some(v) => scale.eval_premul(v, *missing),
                            None => Ok(*missing),
                        };
                    }
                    let mut sum = 0.0;
                    let mut w_valid = 0.0;
                    let mut vmin = f64::INFINITY;
                    let mut vmax = f64::NEG_INFINITY;
                    for (r, ry) in [(y0, 1.0 - wy), (y1, wy)] {
                        if ry == 0.0 {
                            continue;
                        }
                        let row_off = r * self.width;
                        for (c, rx) in [(x0, 1.0 - wx), (x1, wx)] {
                            if rx == 0.0 {
                                continue;
                            }
                            if let Some(v) = values[row_off + c] {
                                let w = rx * ry;
                                sum += v * w;
                                w_valid += w;
                                vmin = vmin.min(v);
                                vmax = vmax.max(v);
                            }
                        }
                    }
                    if w_valid <= 0.0 {
                        return Ok(*missing);
                    }
                    let v_hat = (sum / w_valid).clamp(vmin, vmax);
                    let mapped = scale.eval_premul(v_hat, *missing)?;
                    if w_valid >= 1.0 - 1e-15 {
                        Ok(mapped)
                    } else {
                        Ok(lerp_premul(*missing, mapped, w_valid.clamp(0.0, 1.0)))
                    }
                } else {
                    let xf = axis_filter(fx, step_x, self.width);
                    let yf = axis_filter(fy, step_y, self.height);
                    let mut sum = 0.0;
                    let mut w_valid = 0.0;
                    let mut w_total = 0.0;
                    let mut vmin = f64::INFINITY;
                    let mut vmax = f64::NEG_INFINITY;
                    yf.for_each(|r, ry| {
                        let row_off = r * self.width;
                        xf.for_each(|c, rx| {
                            let w = rx * ry;
                            w_total += w;
                            if let Some(v) = values[row_off + c] {
                                sum += v * w;
                                w_valid += w;
                                vmin = vmin.min(v);
                                vmax = vmax.max(v);
                            }
                        });
                    });
                    if w_valid <= 0.0 || w_total <= 0.0 {
                        return Ok(*missing);
                    }
                    let v_hat = (sum / w_valid).clamp(vmin, vmax);
                    let mapped = scale.eval_premul(v_hat, *missing)?;
                    let cov = (w_valid / w_total).clamp(0.0, 1.0);
                    if cov >= 1.0 - 1e-15 {
                        Ok(mapped)
                    } else {
                        Ok(lerp_premul(*missing, mapped, cov))
                    }
                }
            }
            FrozenPixelSource::Rgba8 { pixels } => {
                let at = |r: usize, c: usize| -> PremulPixel {
                    let off = (r * self.width + c) * 4;
                    let a = f64::from(pixels[off + 3]) / 255.0;
                    [
                        (f64::from(pixels[off]) / 255.0) * a,
                        (f64::from(pixels[off + 1]) / 255.0) * a,
                        (f64::from(pixels[off + 2]) / 255.0) * a,
                        a,
                    ]
                };
                if self.sampling == ImageSampling::Nearest {
                    let c = (fx + 0.5).floor().clamp(0.0, (self.width - 1) as f64) as usize;
                    let r = (fy + 0.5).floor().clamp(0.0, (self.height - 1) as f64) as usize;
                    return Ok(at(r, c));
                }
                let xf = axis_filter(fx, step_x, self.width);
                let yf = axis_filter(fy, step_y, self.height);
                let mut acc = [0.0; 4];
                let mut w_total = 0.0;
                yf.for_each(|r, ry| {
                    xf.for_each(|c, rx| {
                        let w = rx * ry;
                        w_total += w;
                        let s = at(r, c);
                        for ch in 0..4 {
                            acc[ch] += s[ch] * w;
                        }
                    });
                });
                if w_total > 0.0 {
                    for ch in &mut acc {
                        *ch /= w_total;
                    }
                }
                Ok(acc)
            }
        }
    }

    /// Rasterize this field once onto an `ow x oh` straight-RGBA8 PNG data URI covering
    /// `<image>` local coordinates `[0, img_w] x [0, img_h]`.
    pub(crate) fn bake_png_data_uri(
        &self,
        ow: usize,
        oh: usize,
        img_w: f64,
        img_h: f64,
    ) -> Result<String> {
        let (w32, h32, rgba) = self.bake_rgba8(ow, oh, img_w, img_h)?;
        encode_rgba8_png_data_uri(w32, h32, &rgba)
    }

    pub(crate) fn bake_rgba8(
        &self,
        ow: usize,
        oh: usize,
        img_w: f64,
        img_h: f64,
    ) -> Result<(u32, u32, Vec<u8>)> {
        let (w32, h32, mut rgba) = allocate_rgba8_buffer(ow, oh)?;
        #[expect(clippy::cast_precision_loss, reason = "validated raster dimensions")]
        let (dlx_dx, dly_dy) = (img_w / ow as f64, img_h / oh as f64);
        for row in 0..oh {
            crate::operation::checkpoint()?;
            #[expect(clippy::cast_precision_loss, reason = "validated raster dimensions")]
            let ly = if (oh as f64).to_bits() == img_h.to_bits() {
                row as f64 + 0.5
            } else {
                (row as f64 + 0.5) * dly_dy
            };
            let row_off = row * ow * 4;
            for col in 0..ow {
                #[expect(clippy::cast_precision_loss, reason = "validated raster dimensions")]
                let lx = if (ow as f64).to_bits() == img_w.to_bits() {
                    col as f64 + 0.5
                } else {
                    (col as f64 + 0.5) * dlx_dx
                };
                let premul = self.sample_local(lx, ly, dlx_dx, 0.0, 0.0, dly_dy)?;
                let px = premul_to_rgba8_ties_even(premul);
                let d = row_off + col * 4;
                rgba[d..d + 4].copy_from_slice(&px);
            }
        }
        Ok((w32, h32, rgba))
    }

    /// Sample this field at a point `(lx, ly)` in `<image>`-local CSS space for exact `radius=0` picking.
    #[allow(
        dead_code,
        reason = "shared exact alpha sampler consumed by picking in phase 3"
    )]
    pub(crate) fn alpha_at_local(&self, lx: f64, ly: f64) -> f64 {
        self.sample_local(lx, ly, 1.0, 0.0, 0.0, 1.0)
            .map_or(0.0, |px| px[3].clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use crate::coordinates::{Affine2D, AxisRef, AxisScale, DataClip, Transform2D};
    use crate::elements::{
        Element, ImageOrigin, ImageSampling, InterpolationStage, Layer, PixelData,
    };
    use crate::errors::DiagnosticKind;
    use crate::output::{Format, PixelOptions, PngSizing};
    use crate::scales::{
        ColorDomain, ColorExtremes, ColorSpace, ColorStop, ContinuousColorScale, Normalization,
        SequentialGradient,
    };
    use crate::style::OpaqueColor;
    use crate::{Canvas, Color, Drawing};

    fn bw_srgb_scale(norm: Normalization, domain: (f64, f64)) -> ContinuousColorScale {
        let grad = SequentialGradient::new([
            ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0)).expect("s0"),
            ColorStop::new(1.0, OpaqueColor::rgb(255, 255, 255)).expect("s1"),
        ])
        .expect("grad")
        .in_space(ColorSpace::Srgb);
        ContinuousColorScale::sequential(
            Some(grad),
            Some(ColorDomain::exact(domain.0, domain.1).expect("dom")),
        )
        .expect("scale")
        .normalization(norm)
        .expect("norm")
    }

    fn embedded_png_dimensions(svg: &str) -> (u32, u32) {
        let marker = "data:image/png;base64,";
        let start = svg.find(marker).expect("embedded png uri") + marker.len();
        let end = svg[start..].find('"').expect("closing quote");
        let b64 = &svg[start..start + end];
        let raw = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64)
            .expect("valid base64 png");
        let dec = png::Decoder::new(std::io::Cursor::new(raw));
        let reader = dec.read_info().expect("png info");
        let info = reader.info();
        (info.width, info.height)
    }

    #[test]
    fn exact_sample_centers_and_svg_dimensions_100_and_3000() {
        let scale = bw_srgb_scale(Normalization::linear(), (0.0, 1.0));
        for n in [100_usize, 3000_usize] {
            let vals: Vec<Option<f64>> = (0..n)
                .map(|i| Some(if i % 2 == 0 { 0.0 } else { 1.0 }))
                .collect();
            let render_stage = |stage: InterpolationStage| {
                #[expect(clippy::cast_precision_loss, reason = "n <= 3000")]
                let nf = n as f64;
                let pixels = PixelData::scalar(n, 1, vals.clone())
                    .expect("scalar")
                    .color_scale(scale.clone())
                    .expect("cs")
                    .extent(0.0, nf, 0.0, 80.0)
                    .expect("extent")
                    .sampling(ImageSampling::Bilinear)
                    .interpolation_stage(stage)
                    .expect("stage");
                let out = Drawing::new()
                    .size(u32::try_from(n).expect("u32"), 100)
                    .add(Element::image(pixels).transform(Transform2D::figure_px()))
                    .expect("add")
                    .render()
                    .expect("render");
                let svg = String::from_utf8(out.encode(Format::svg()).expect("svg").to_vec())
                    .expect("utf8");
                let buf = out
                    .pixels_with_options(PixelOptions::default().transparent(true))
                    .expect("pixels");
                let row: Vec<u8> = buf.as_bytes()[40 * n * 4..41 * n * 4]
                    .chunks_exact(4)
                    .map(|px| px[0])
                    .collect();
                (row, embedded_png_dimensions(&svg))
            };
            let expected: Vec<u8> = (0..n).map(|i| if i % 2 == 0 { 0 } else { 255 }).collect();
            let (rgba_row, rgba_dims) = render_stage(InterpolationStage::Rgba);
            let (val_row, val_dims) = render_stage(InterpolationStage::Values);
            assert_eq!(rgba_row, expected);
            assert_eq!(
                val_row, expected,
                "n={n}: values stage altered native centers"
            );
            assert_eq!(rgba_dims, (u32::try_from(n).expect("u32"), 1));
            // RGBA is a supplied bitmap. The value field is sampled at
            // the final physical size, even along a singleton source axis.
            let width = u32::try_from(n).expect("u32");
            assert_eq!(val_dims, ((width * 300 + 48) / 96, 250));
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "end-to-end nonlinear Power/Oklab/Binned/extremes assertions"
    )]
    fn nonlinear_power_log_oklab_binned_and_extremes_diverge_from_rgba_across_dpi() {
        // Power(2.0): C(z) = z^2 on [0, 1] -> midpoint 0.5 maps to 0.25 (~64) in values vs 128 in rgba.
        let pow_scale = bw_srgb_scale(Normalization::power(2.0).expect("pow"), (0.0, 1.0));
        let make_out = |stage| {
            let pd = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
                .expect("scalar")
                .color_scale(pow_scale.clone())
                .expect("cs")
                .extent(0.0, 100.0, 0.0, 20.0)
                .expect("extent")
                .sampling(ImageSampling::Bilinear)
                .interpolation_stage(stage)
                .expect("stage");
            Drawing::new()
                .size(100, 60)
                .add(Element::image(pd).transform(Transform2D::figure_px()))
                .expect("add")
                .render()
                .expect("render")
        };
        let out_val = make_out(InterpolationStage::Values);
        let out_rgba = make_out(InterpolationStage::Rgba);
        for scale in [1.0_f64, 2.0_f64] {
            let opts = PixelOptions::default()
                .transparent(true)
                .sizing(PngSizing::Scale(scale));
            let bv = out_val.pixels_with_options(opts.clone()).expect("val px");
            let br = out_rgba.pixels_with_options(opts).expect("rgba px");
            let mid = (bv.width() as usize) / 2;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "scale is 1.0 or 2.0"
            )]
            let row = (10.0 * scale) as usize;
            let rv = bv.as_bytes()[(row * bv.width() as usize + mid) * 4];
            let rr = br.as_bytes()[(row * br.width() as usize + mid) * 4];
            assert!((i16::from(rv) - 64).abs() <= 3, "scale={scale}: got {rv}");
            assert!((i16::from(rr) - 128).abs() <= 3, "scale={scale}: got {rr}");
        }

        // Binned threshold stays crisp at 300 DPI (3.125x) with zero intermediate gray bleed.
        let binned_scale = bw_srgb_scale(
            Normalization::binned([0.0, 0.5, 1.0], false).expect("bin"),
            (0.0, 1.0),
        );
        let pd_bin = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(binned_scale)
            .expect("cs")
            .extent(0.0, 100.0, 0.0, 20.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let out_bin = Drawing::new()
            .size(100, 60)
            .add(Element::image(pd_bin).transform(Transform2D::figure_px()))
            .expect("add")
            .render()
            .expect("render");
        let dpi_buf = out_bin
            .pixels_with_options(
                PixelOptions::default()
                    .transparent(true)
                    .sizing(PngSizing::Dpi(300.0)),
            )
            .expect("dpi px");
        let row = 10;
        let w = dpi_buf.width() as usize;
        for c in 0..w {
            let r = dpi_buf.as_bytes()[(row * w + c) * 4];
            assert!(
                r == 0 || r == 255,
                "binned values stage bled gray {r} at col {c}"
            );
        }

        // Oklab linear scale: midpoint L=0.5 maps to sRGB ~99 in values vs ~128 in rgba.
        let oklab_grad = SequentialGradient::new([
            ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0)).expect("s0"),
            ColorStop::new(1.0, OpaqueColor::rgb(255, 255, 255)).expect("s1"),
        ])
        .expect("grad")
        .in_space(ColorSpace::Oklab);
        let oklab_scale = ContinuousColorScale::sequential(
            Some(oklab_grad),
            Some(ColorDomain::exact(0.0, 1.0).expect("dom")),
        )
        .expect("scale");
        let oklab_mid = |stage| {
            let pd = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
                .expect("scalar")
                .color_scale(oklab_scale.clone())
                .expect("cs")
                .extent(0.0, 100.0, 0.0, 20.0)
                .expect("extent")
                .sampling(ImageSampling::Bilinear)
                .interpolation_stage(stage)
                .expect("stage");
            let buf = Drawing::new()
                .size(100, 60)
                .add(Element::image(pd).transform(Transform2D::figure_px()))
                .expect("add")
                .render()
                .expect("render")
                .pixels_with_options(PixelOptions::default().transparent(true))
                .expect("px");
            buf.as_bytes()[(10 * 100 + 50) * 4]
        };
        let ov = oklab_mid(InterpolationStage::Values);
        let or = oklab_mid(InterpolationStage::Rgba);
        assert!(ov < 110 && or >= 124, "oklab values={ov} rgba={or}");

        // Extremes under/over on [-5, 15] with domain [0, 10]: midpoint value is 5.0 (inside domain!), not blend of under/over.
        let ext_scale =
            bw_srgb_scale(Normalization::linear(), (0.0, 10.0)).extremes(ColorExtremes {
                under: Some(Color::rgb(255, 0, 0)),
                over: Some(Color::rgb(0, 0, 255)),
                missing: None,
            });
        let pd_ext = PixelData::scalar(2, 1, vec![Some(-5.0), Some(15.0)])
            .expect("scalar")
            .color_scale(ext_scale)
            .expect("cs")
            .extent(0.0, 100.0, 0.0, 20.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let out_ext = Drawing::new()
            .size(100, 60)
            .add(Element::image(pd_ext).transform(Transform2D::figure_px()))
            .expect("add")
            .render()
            .expect("render");
        let eb = out_ext
            .pixels_with_options(PixelOptions::default().transparent(true))
            .expect("ext px");
        let px = &eb.as_bytes()[(10 * 100 + 50) * 4..(10 * 100 + 51) * 4];
        // Midpoint near x=50.5 -> v ~ 5.2 -> grayscale (r == g == b, not purple blend of red+blue).
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert!(px[0] > 100 && px[0] < 160, "expected mid-gray, got {px:?}");
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "end-to-end mask, all-None log, and zero-callback replay assertions"
    )]
    fn missing_mask_preserved_and_all_none_log_allowed_and_zero_replay_callbacks() {
        // [0.0, None, 1.0] at 2x preserves missing center and matches linear sRGB RGBA stage across masked edges.
        let scale = bw_srgb_scale(Normalization::linear(), (0.0, 1.0));
        let make = |stage| {
            let pd = PixelData::scalar(3, 1, vec![Some(0.0), None, Some(1.0)])
                .expect("scalar")
                .color_scale(scale.clone())
                .expect("cs")
                .extent(0.0, 3.0, 0.0, 10.0)
                .expect("extent")
                .sampling(ImageSampling::Bilinear)
                .interpolation_stage(stage)
                .expect("stage");
            Drawing::new()
                .size(60, 60)
                .add(Element::image(pd).transform(Transform2D::figure_px()))
                .expect("add")
                .render()
                .expect("render")
                .pixels_with_options(
                    PixelOptions::default()
                        .transparent(true)
                        .sizing(PngSizing::Scale(2.0)),
                )
                .expect("px")
        };
        let bv = make(InterpolationStage::Values);
        let br = make(InterpolationStage::Rgba);
        let stride = bv.width() as usize * 4;
        let row_v = &bv.as_bytes()[10 * stride..10 * stride + 6 * 4];
        let row_r = &br.as_bytes()[10 * stride..10 * stride + 6 * 4];
        for (idx, (a, b)) in row_v.iter().zip(row_r.iter()).enumerate() {
            assert!(
                (i16::from(*a) - i16::from(*b)).abs() <= 1,
                "byte {idx}: values={a} rgba={b}"
            );
        }
        // Center two pixels at 2x must have reduced alpha (hole not erased!).
        assert!(row_v[2 * 4 + 3] < 128 && row_v[3 * 4 + 3] < 128);

        // All-None grid with Normalization::Log succeeds without spurious (0, 1) domain error.
        let log_scale = ContinuousColorScale::sequential(None, None)
            .expect("seq")
            .normalization(Normalization::log(10.0).expect("log"))
            .expect("norm");
        let all_none = PixelData::scalar(2, 2, vec![None; 4])
            .expect("scalar")
            .color_scale(log_scale)
            .expect("cs")
            .extent(0.0, 20.0, 0.0, 20.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let none_out = Drawing::new()
            .size(60, 60)
            .add(Element::image(all_none).transform(Transform2D::figure_px()))
            .expect("add")
            .render()
            .expect("all-None log render");
        assert_eq!(
            none_out
                .pixels_with_options(PixelOptions::default().transparent(true))
                .expect("px")
                .as_bytes()[3],
            0
        );

        // Normalization::function runs zero callbacks on Output replay across SVG/1x/2x/300dpi.
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_fwd = Arc::clone(&calls);
        let norm = Normalization::function(
            move |x| {
                calls_fwd.fetch_add(1, Ordering::SeqCst);
                Ok(x * x)
            },
            |y| Ok(y.max(0.0).sqrt()),
        );
        let fn_scale = bw_srgb_scale(norm, (0.0, 1.0));
        let pd_fn = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(fn_scale)
            .expect("cs")
            .extent(0.0, 100.0, 0.0, 20.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let out_fn = Drawing::new()
            .size(100, 60)
            .add(Element::image(pd_fn).transform(Transform2D::figure_px()))
            .expect("add")
            .render()
            .expect("render");
        let after_render = calls.load(Ordering::SeqCst);
        assert!(after_render > 0);
        let _ = out_fn.encode(Format::svg()).expect("svg");
        let b2 = out_fn
            .pixels_with_options(
                PixelOptions::default()
                    .transparent(true)
                    .sizing(PngSizing::Scale(2.0)),
            )
            .expect("2x");
        let _ = out_fn
            .pixels_with_options(
                PixelOptions::default()
                    .transparent(true)
                    .sizing(PngSizing::Dpi(300.0)),
            )
            .expect("300dpi");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            after_render,
            "replay must invoke zero user normalization callbacks"
        );
        let mid_r = b2.as_bytes()[(20 * 200 + 100) * 4];
        assert!((i16::from(mid_r) - 64).abs() <= 3, "got {mid_r}");
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "end-to-end log axis, rotation, canvas namespace, and budget assertions"
    )]
    fn nonlinear_axis_rotation_canvas_namespace_and_budget_limit() {
        let scale = bw_srgb_scale(Normalization::linear(), (0.0, 1.0));

        // 1. Log10 x-axis warps a 2x1 [0, 1] field nonlinearly (v=0.5 sits at x=50.5, not x=10).
        let pd_log = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(scale.clone())
            .expect("cs")
            .extent(1.0, 100.0, 0.0, 1.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let log_plot = Drawing::new()
            .axes([AxisRef::X, AxisRef::Y])
            .expect("axes")
            .size(200, 100)
            .x_scale(AxisScale::Log10)
            .x_limits(1.0, 100.0)
            .y_limits(0.0, 1.0)
            .add(Element::image(pd_log))
            .expect("add")
            .render()
            .expect("render");
        let buf = log_plot
            .pixels_with_options(PixelOptions::default().transparent(true))
            .expect("px");
        // Geometric midpoint x=10 is at the horizontal center of the log10 panel; value there is
        // far closer to 0.0 (cell 0 center at 25.75) than 0.5, so R must stay strictly < 80.
        let center_r = buf.as_bytes()[(45 * 200 + 100) * 4];
        assert!(
            center_r < 80,
            "expected log-warped dark pixel at x=10, got {center_r}"
        );

        // 2. 45-degree rotated image does not collapse to zero width.
        let rot = Affine2D::translate(-20.0, -20.0)
            .expect("t1")
            .then(Affine2D::rotate_degrees(45.0).expect("rot"))
            .expect("c1")
            .then(Affine2D::translate(50.0, 50.0).expect("t2"))
            .expect("c2");
        let pd_rot = PixelData::scalar(2, 2, vec![Some(1.0); 4])
            .expect("scalar")
            .color_scale(scale.clone())
            .expect("cs")
            .extent(0.0, 40.0, 0.0, 40.0)
            .expect("extent")
            .origin(ImageOrigin::Lower)
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let rot_out = Drawing::new()
            .size(100, 100)
            .add(Element::image(pd_rot).transform(Transform2D::figure_px().after(rot)))
            .expect("add")
            .render()
            .expect("render");
        let rot_px = rot_out
            .pixels_with_options(PixelOptions::default().transparent(true))
            .expect("px");
        assert_eq!(rot_px.as_bytes()[(50 * 100 + 50) * 4 + 3], 255);

        // 3. Canvas namespaced deferred inline field renders true value-stage pixels at 2x.
        let pow_scale = bw_srgb_scale(Normalization::power(2.0).expect("pow"), (0.0, 1.0));
        let pd_c = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(pow_scale)
            .expect("cs")
            .extent(0.0, 100.0, 0.0, 40.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let sub = Drawing::new()
            .size(100, 40)
            .add(Element::image(pd_c).transform(Transform2D::figure_px()))
            .expect("add");
        let canvas_out = Canvas::grid(1, 1)
            .expect("grid")
            .size(100, 40)
            .panel(0, 0, sub)
            .expect("panel")
            .render()
            .expect("canvas render");
        let cbuf = canvas_out
            .pixels_with_options(
                PixelOptions::default()
                    .transparent(true)
                    .sizing(PngSizing::Scale(2.0)),
            )
            .expect("canvas 2x");
        let mid_r = cbuf.as_bytes()[(40 * 200 + 100) * 4];
        assert!((i16::from(mid_r) - 64).abs() <= 4, "canvas got {mid_r}");

        // 4. Unclipped target width exceeding MAX_EXPORT_DIMENSION (32_768) returns BudgetExceeded.
        let pd_huge = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(scale.clone())
            .expect("cs")
            .extent(0.0, 40_000.0, 0.0, 10.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let err = Drawing::new()
            .size(200, 40)
            .add(
                Layer::new([Element::image(pd_huge).transform(Transform2D::figure_px())])
                    .clip(DataClip::Visible)
                    .expect("layer"),
            )
            .expect("add")
            .render()
            .expect_err("expected BudgetExceeded for 40_000-wide unclipped image");
        assert!(
            matches!(
                err.diagnostic().expect("diag").kind(),
                DiagnosticKind::BudgetExceeded { .. }
            ),
            "expected BudgetExceeded, got {err:?}"
        );

        // 5. Same 40_000-wide extent under DataClip::Panel clips cleanly to visible 200 px.
        let pd_zoom = PixelData::scalar(2, 1, vec![Some(0.0), Some(1.0)])
            .expect("scalar")
            .color_scale(scale)
            .expect("cs")
            .extent(0.0, 40_000.0, 0.0, 10.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let zoom_svg = String::from_utf8(
            Drawing::new()
                .size(200, 40)
                .add(
                    Layer::new([Element::image(pd_zoom).transform(Transform2D::figure_px())])
                        .clip(DataClip::Panel)
                        .expect("layer"),
                )
                .expect("add")
                .encode(Format::svg())
                .expect("clipped zoom render")
                .to_vec(),
        )
        .expect("utf8");
        // Publication samples only the clipped 200 x 10 CSS px region.
        assert_eq!(embedded_png_dimensions(&zoom_svg), (625, 31));

        // 6. Minification: 3000x1 alternating 0/1 squeezed into 300 CSS px anti-aliases in value space to mid-gray (not aliased 0/255).
        let alt_3000: Vec<Option<f64>> = (0..3000)
            .map(|i| Some(if i % 2 == 0 { 0.0 } else { 1.0 }))
            .collect();
        let pd_min = PixelData::scalar(3000, 1, alt_3000)
            .expect("scalar")
            .color_scale(bw_srgb_scale(
                Normalization::power(2.0).expect("p2"),
                (0.0, 1.0),
            ))
            .expect("cs")
            .extent(0.0, 300.0, 0.0, 40.0)
            .expect("extent")
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let min_buf = Drawing::new()
            .size(300, 60)
            .add(Element::image(pd_min).transform(Transform2D::figure_px()))
            .expect("add")
            .render()
            .expect("min render")
            .pixels_with_options(PixelOptions::default().transparent(true))
            .expect("min px");
        // Each target pixel averages 10 source cells (five 0s and five 1s -> v_hat = 0.5 -> 0.5^2 = 0.25 -> 64).
        let sample_r = min_buf.as_bytes()[(20 * 300 + 150) * 4];
        assert_eq!(
            sample_r, 64,
            "3000->300 value-stage box minification should map mean 0.5 through z^2 to 64"
        );
    }
}
