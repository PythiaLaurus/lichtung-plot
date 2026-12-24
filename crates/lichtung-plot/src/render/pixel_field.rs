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
    use crate::coordinates::Transform2D;
    use crate::elements::{Element, ImageSampling, InterpolationStage, PixelData};
    use crate::scales::{
        ColorDomain, ColorSpace, ColorStop, ContinuousColorScale, Normalization, SequentialGradient,
    };
    use crate::style::OpaqueColor;
    use crate::{Drawing, Result};

    #[test]
    fn value_interpolation_applies_the_color_scale_after_sampling() -> Result<()> {
        let gradient = SequentialGradient::new([
            ColorStop::new(0., OpaqueColor::rgb(0, 0, 0))?,
            ColorStop::new(1., OpaqueColor::rgb(255, 255, 255))?,
        ])?
        .in_space(ColorSpace::Srgb);
        let scale =
            ContinuousColorScale::sequential(Some(gradient), Some(ColorDomain::exact(0., 1.)?))?
                .normalization(Normalization::power(2.)?)?;
        let midpoint = |stage| -> Result<u8> {
            let data = PixelData::scalar(2, 1, vec![Some(0.), Some(1.)])?
                .color_scale(scale.clone())?
                .extent(0., 3., 0., 1.)?
                .sampling(ImageSampling::Bilinear)
                .interpolation_stage(stage)?;
            let image = Element::image(data).transform(Transform2D::figure_px());
            let pixels = Drawing::new().size(60, 60).add(image)?.render()?.pixels()?;
            Ok(pixels.as_bytes()[4])
        };
        // At x = 1.5, mapping the mean gives 1/4; averaging mapped colors gives 1/2.
        assert_eq!(midpoint(InterpolationStage::Values)?, 64);
        assert_eq!(midpoint(InterpolationStage::Rgba)?, 128);
        Ok(())
    }
}
