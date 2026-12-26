#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "colorimetric formulas use standard single-letter channel names (r, g, b, x, y, z, l, a, b, h, s, v, c)"
)]
//! Working color spaces, polar hue interpolation directions, sRGB gamut policies,
//! premultiplied RGBA mixing, HLS saturation adjustment, exact HSLuv (CIELUV LCh
//! max-chroma ray intersection), Bradford D65↔D50 CIE Lab/LCh, Display-P3, and
//! Cubehelix generation (`22`).

use std::f64::consts::PI;

use crate::{Error, Result};

use super::color::Oklab;
use super::{Color, OpaqueColor};

const GAMUT_SLACK: f64 = 1e-6;
const ACHROMATIC_EPS: f64 = 1e-7;

/// Explicit working color space for component readback, construction, mixing,
/// and gradient/LUT interpolation (`22`).
///
/// Hues are always expressed in degrees (`[0, 360)`); normalized channels use `[0, 1]`.
/// `CieLab` and `CieLch` use the D50 reference white with explicit Bradford
/// D65↔D50 chromatic adaptation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ColorSpace {
    /// Gamma-encoded sRGB (`[r, g, b]` in `[0, 1]`, D65).
    Srgb,
    /// Linear-light sRGB (`[r, g, b]` in `[0, 1]`, D65).
    SrgbLinear,
    /// Cylindrical HSL over encoded sRGB (`[h_deg, s, l]`, `s, l` in `[0, 1]`).
    Hsl,
    /// Cylindrical HSV over encoded sRGB (`[h_deg, s, v]`, `s, v` in `[0, 1]`).
    Hsv,
    /// Perceptually bounded HSLuv (HUSL) derived from CIELUV LCh (`[h_deg, s, l]`, `s, l` in `[0, 1]`).
    Hsluv,
    /// Cartesian OKLab (`[L, a, b]`, D65) — default interpolation space.
    #[default]
    Oklab,
    /// Polar OKLCh (`[L, C, h_deg]`, D65).
    Oklch,
    /// CIE `L*a*b*` (`[L*, a*, b*]`, D50 with Bradford adaptation).
    CieLab,
    /// Polar CIE `L*C*h°` (`[L*, C*, h_deg]`, D50 with Bradford adaptation).
    CieLch,
    /// Gamma-encoded Display-P3 (`[r, g, b]` in `[0, 1]`, D65).
    DisplayP3,
}

impl ColorSpace {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::SrgbLinear => "srgb_linear",
            Self::Hsl => "hsl",
            Self::Hsv => "hsv",
            Self::Hsluv => "hsluv",
            Self::Oklab => "oklab",
            Self::Oklch => "oklch",
            Self::CieLab => "cielab",
            Self::CieLch => "cielch",
            Self::DisplayP3 => "display_p3",
        }
    }

    /// Parse canonical lowercase `snake_case` name or accepted alias.
    ///
    /// Canonical names: `"srgb"`, `"srgb_linear"`, `"hsl"`, `"hsv"`, `"hsluv"`,
    /// `"oklab"`, `"oklch"`, `"cielab"`, `"cielch"`, `"display_p3"`.
    ///
    /// Accepted aliases: `"husl"` ([`Self::Hsluv`]), `"lab"` ([`Self::CieLab`]),
    /// and `"lch"` ([`Self::CieLch`]).
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "srgb" => Ok(Self::Srgb),
            "srgb_linear" => Ok(Self::SrgbLinear),
            "hsl" => Ok(Self::Hsl),
            "hsv" => Ok(Self::Hsv),
            "hsluv" | "husl" => Ok(Self::Hsluv),
            "oklab" => Ok(Self::Oklab),
            "oklch" => Ok(Self::Oklch),
            "cielab" | "lab" => Ok(Self::CieLab),
            "cielch" | "lch" => Ok(Self::CieLch),
            "display_p3" => Ok(Self::DisplayP3),
            other => Err(Error::Data(
                format!(
                    "unknown color space {other:?}; expected 'srgb', 'srgb_linear', 'hsl', 'hsv', 'hsluv', 'oklab', 'oklch', 'cielab', 'cielch', or 'display_p3'"
                )
                .into(),
            )),
        }
    }

    /// Index of the angular hue channel (`0` or `2`), if this space is polar.
    #[must_use]
    pub(crate) const fn hue_index(self) -> Option<usize> {
        match self {
            Self::Hsl | Self::Hsv | Self::Hsluv => Some(0),
            Self::Oklch | Self::CieLch => Some(2),
            Self::Srgb | Self::SrgbLinear | Self::Oklab | Self::CieLab | Self::DisplayP3 => None,
        }
    }

    /// Whether the given component triplet represents an achromatic (powerless hue) color.
    #[must_use]
    pub(crate) fn is_achromatic(self, c: [f64; 3]) -> bool {
        match self {
            Self::Hsl | Self::Hsluv => {
                c[1].abs() <= ACHROMATIC_EPS
                    || c[2] <= ACHROMATIC_EPS
                    || c[2] >= 1.0 - ACHROMATIC_EPS
            }
            Self::Hsv => c[1].abs() <= ACHROMATIC_EPS || c[2] <= ACHROMATIC_EPS,
            Self::Oklch | Self::CieLch => c[1].abs() <= ACHROMATIC_EPS,
            _ => false,
        }
    }
}

/// Angular interpolation direction for polar color spaces (`Hsl`, `Hsv`, `Hsluv`, `Oklch`, `CieLch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum HueDirection {
    /// Shortest arc; deterministic 180° ties travel in the increasing direction.
    #[default]
    Shorter,
    /// Longest arc around the hue wheel.
    Longer,
    /// Always non-decreasing angle (`+Δh in [0, 360)`).
    Increasing,
    /// Always non-increasing angle (`-Δh in (-360, 0]`).
    Decreasing,
}

impl HueDirection {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shorter => "shorter",
            Self::Longer => "longer",
            Self::Increasing => "increasing",
            Self::Decreasing => "decreasing",
        }
    }

    /// Parse canonical lowercase name: `"shorter"`, `"longer"`, `"increasing"`, or `"decreasing"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "shorter" => Ok(Self::Shorter),
            "longer" => Ok(Self::Longer),
            "increasing" => Ok(Self::Increasing),
            "decreasing" => Ok(Self::Decreasing),
            other => Err(Error::Data(
                format!(
                    "unknown hue direction {other:?}; expected 'shorter', 'longer', 'increasing', or 'decreasing'"
                )
                .into(),
            )),
        }
    }
}

/// Gamut mapping policy when converting out-of-sRGB working coordinates into [`OpaqueColor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum GamutPolicy {
    /// Preserve OKLab lightness and hue via fixed 24-step chroma bisection (default).
    #[default]
    ReduceChroma,
    /// Explicitly clamp target linear sRGB channels to `[0, 1]`.
    ClipRgb,
    /// Reject coordinates outside the representable sRGB gamut.
    Error,
}

impl GamutPolicy {
    /// Canonical lowercase snake_case name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReduceChroma => "reduce_chroma",
            Self::ClipRgb => "clip_rgb",
            Self::Error => "error",
        }
    }

    /// Parse canonical lowercase `snake_case` name: `"reduce_chroma"`, `"clip_rgb"`, or `"error"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "reduce_chroma" => Ok(Self::ReduceChroma),
            "clip_rgb" => Ok(Self::ClipRgb),
            "error" => Ok(Self::Error),
            other => Err(Error::Data(
                format!(
                    "unknown gamut policy {other:?}; expected 'reduce_chroma', 'clip_rgb', or 'error'"
                )
                .into(),
            )),
        }
    }
}

/// Named options for [`crate::scales::QualitativePalette::hls`] and `husl`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteHueOptions {
    /// Starting hue angle in degrees (default `0.0`).
    pub start_hue: f64,
    /// Normalized saturation in `[0, 1]` (default `0.7`).
    pub saturation: f64,
    /// Normalized lightness in `[0, 1]` (default `0.55`).
    pub lightness: f64,
}

impl Default for PaletteHueOptions {
    fn default() -> Self {
        Self {
            start_hue: 0.0,
            saturation: 0.7,
            lightness: 0.55,
        }
    }
}

/// Named options for [`crate::scales::SequentialGradient::cubehelix`] (`22`).
///
/// Defaults match Seaborn 0.13.2: `start=0.0, rot=0.4, gamma=1.0,
/// hue=0.8, light=0.85, dark=0.15, reverse=false, stops=16`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubehelixOptions {
    /// Starting hue parameter in `[0, 3]` (default `0.0`).
    pub start: f64,
    /// Rotations around the hue wheel (default `0.4`).
    pub rot: f64,
    /// Gamma intensity factor `> 0` (default `1.0`).
    pub gamma: f64,
    /// Saturation/chroma factor `>= 0` (default `0.8`).
    pub hue: f64,
    /// Light endpoint intensity in `[0, 1]` (default `0.85`).
    pub light: f64,
    /// Dark endpoint intensity in `[0, 1]` (default `0.15`).
    pub dark: f64,
    /// Reverse direction from dark to light (default `false`).
    pub reverse: bool,
    /// Number of semantic stops retained (`>= 2`, default `16`).
    pub stops: usize,
}

impl Default for CubehelixOptions {
    fn default() -> Self {
        Self {
            start: 0.0,
            rot: 0.4,
            gamma: 1.0,
            hue: 0.8,
            light: 0.85,
            dark: 0.15,
            reverse: false,
            stops: 16,
        }
    }
}

/// Named options for [`crate::scales::DivergingGradient::from_hues`] (`22`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DivergingHueOptions {
    /// Saturation in `[0, 1]` (default `0.75`).
    pub saturation: f64,
    /// Endpoint lightness in `[0, 1]` (default `0.50`).
    pub lightness: f64,
    /// Center neutrality style (`true` = light `#F2F2F2`, `false` = dark `#222222`; default `true`).
    pub center_light: bool,
    /// Interpolation space (default `ColorSpace::Oklab`).
    pub space: ColorSpace,
}

impl Default for DivergingHueOptions {
    fn default() -> Self {
        Self {
            saturation: 0.75,
            lightness: 0.50,
            center_light: true,
            space: ColorSpace::Oklab,
        }
    }
}

// ── sRGB transfer functions ──────────────────────────────────────────────────

#[inline]
pub(crate) fn srgb_decode(c: f64) -> f64 {
    let sign = c.signum();
    let a = c.abs();
    let v = if a <= 0.04045 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    sign * v
}

#[inline]
pub(crate) fn srgb_encode(c: f64) -> f64 {
    let sign = c.signum();
    let a = c.abs();
    let v = if a <= 0.003_130_8 {
        12.92 * a
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    sign * v
}

#[inline]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "value is explicitly clamped into [0.0, 255.0] and rounded"
)]
pub(crate) fn unit_to_u8(u: f64) -> u8 {
    (u.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn wrap_hue(deg: f64) -> f64 {
    let h = deg.rem_euclid(360.0);
    if h >= 360.0 || h == 0.0 {
        0.0
    } else {
        h
    }
}

fn check_finite3(c: [f64; 3], label: &str) -> Result<()> {
    if !c.into_iter().all(f64::is_finite) {
        return Err(Error::Data(
            format!("{label} color components must all be finite; got {c:?}").into(),
        ));
    }
    Ok(())
}

// ── OKLab <-> Linear sRGB (handles signed out-of-gamut linear values) ───────

fn oklab_from_linear_srgb(rgb: [f64; 3]) -> Oklab {
    let [r, g, b] = rgb;
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Oklab {
        l: 0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        a: 1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        b: 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    }
}

fn linear_srgb_to_opaque(rgb: [f64; 3], gamut: GamutPolicy) -> Result<OpaqueColor> {
    check_finite3(rgb, "linear sRGB")?;
    let in_gamut = rgb
        .into_iter()
        .all(|ch| (-GAMUT_SLACK..=1.0 + GAMUT_SLACK).contains(&ch));
    if in_gamut {
        return Ok(OpaqueColor::rgb(
            unit_to_u8(srgb_encode(rgb[0].clamp(0.0, 1.0))),
            unit_to_u8(srgb_encode(rgb[1].clamp(0.0, 1.0))),
            unit_to_u8(srgb_encode(rgb[2].clamp(0.0, 1.0))),
        ));
    }
    match gamut {
        GamutPolicy::ClipRgb => Ok(OpaqueColor::rgb(
            unit_to_u8(srgb_encode(rgb[0].clamp(0.0, 1.0))),
            unit_to_u8(srgb_encode(rgb[1].clamp(0.0, 1.0))),
            unit_to_u8(srgb_encode(rgb[2].clamp(0.0, 1.0))),
        )),
        GamutPolicy::Error => Err(Error::Data(
            format!(
                "color linear sRGB ({:.5}, {:.5}, {:.5}) is outside the representable sRGB gamut",
                rgb[0], rgb[1], rgb[2]
            )
            .into(),
        )),
        GamutPolicy::ReduceChroma => oklab_to_opaque(oklab_from_linear_srgb(rgb), gamut),
    }
}

fn oklab_to_opaque(lab: Oklab, gamut: GamutPolicy) -> Result<OpaqueColor> {
    check_finite3([lab.l, lab.a, lab.b], "OKLab")?;
    match gamut {
        GamutPolicy::ReduceChroma => {
            if !(-GAMUT_SLACK..=1.0 + GAMUT_SLACK).contains(&lab.l) {
                return Err(Error::Data(
                    format!(
                        "OKLab lightness {:.5} is outside the representable neutral sRGB gamut [0, 1]",
                        lab.l
                    )
                    .into(),
                ));
            }
            let clamped = Oklab {
                l: lab.l.clamp(0.0, 1.0),
                a: lab.a,
                b: lab.b,
            };
            let ((r, g, b), _) = clamped.reduced_rgb().map_err(|_| {
                Error::Data(
                    format!(
                        "OKLab lightness {:.5} is outside the representable neutral sRGB gamut",
                        lab.l
                    )
                    .into(),
                )
            })?;
            Ok(OpaqueColor::rgb(r, g, b))
        }
        GamutPolicy::ClipRgb | GamutPolicy::Error => {
            let lin = lab
                .linear_rgb()
                .map_err(|e| Error::Data(e.to_string().into()))?;
            linear_srgb_to_opaque(lin, gamut)
        }
    }
}

// ── HSL & HSV over encoded sRGB ──────────────────────────────────────────────

fn srgb_to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = f64::midpoint(max, min);
    let d = max - min;
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = if l <= 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if (max - r).abs() == 0.0 {
        ((g - b) / d) + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() == 0.0 {
        ((b - r) / d) + 2.0
    } else {
        ((r - g) / d) + 4.0
    };
    [wrap_hue(h * 60.0), s, l]
}

fn hsl_to_srgb([h_deg, s, l]: [f64; 3]) -> [f64; 3] {
    let h = wrap_hue(h_deg) / 360.0;
    if s == 0.0 {
        return [l, l, l];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_rgb = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [
        hue_to_rgb(h + 1.0 / 3.0),
        hue_to_rgb(h),
        hue_to_rgb(h - 1.0 / 3.0),
    ]
}

fn srgb_to_hsv([r, g, b]: [f64; 3]) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let s = if max <= 0.0 { 0.0 } else { d / max };
    if d <= 0.0 {
        return [0.0, s, max];
    }
    let h = if (max - r).abs() == 0.0 {
        ((g - b) / d) + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() == 0.0 {
        ((b - r) / d) + 2.0
    } else {
        ((r - g) / d) + 4.0
    };
    [wrap_hue(h * 60.0), s, max]
}

fn hsv_to_srgb([h_deg, s, v]: [f64; 3]) -> [f64; 3] {
    let h = wrap_hue(h_deg) / 60.0;
    let sector = h.floor();
    let f = h - sector;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sector is in 0..=5"
    )]
    match (sector as u32) % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

// ── XYZ D65 <-> Linear sRGB & Display-P3 & Bradford D50 CIE Lab ─────────────

// Standard CSS Color 4 / IEC 61966-2-1 sRGB <-> XYZ D65 matrices.
const M_SRGB_TO_XYZ_D65: [[f64; 3]; 3] = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175_0],
    [0.019_333_9, 0.119_192_0, 0.950_304_1],
];

const M_XYZ_D65_TO_SRGB: [[f64; 3]; 3] = [
    [3.240_454_2, -1.537_138_5, -0.498_531_4],
    [-0.969_266_0, 1.876_010_8, 0.041_556_0],
    [0.055_643_4, -0.204_025_9, 1.057_225_2],
];

// Exact Bradford D65 <-> D50 chromatic adaptation matrices (CSS Color 4 / ICC).
const M_D65_TO_D50: [[f64; 3]; 3] = [
    [1.047_811_2, 0.022_886_6, -0.050_127_0],
    [0.029_542_4, 0.990_484_4, -0.017_049_1],
    [-0.009_234_5, 0.015_043_6, 0.752_131_6],
];

const M_D50_TO_D65: [[f64; 3]; 3] = [
    [0.955_576_6, -0.023_039_3, 0.063_163_6],
    [-0.028_289_5, 1.009_941_6, 0.021_007_7],
    [0.012_298_2, -0.020_483_0, 1.329_909_8],
];

// ICC D50 white point.
const D50_WHITE: [f64; 3] = [0.964_22, 1.0, 0.825_21];

// CSS Color 4 linear Display-P3 <-> XYZ D65.
const M_P3_TO_XYZ_D65: [[f64; 3]; 3] = [
    [0.486_570_948_6, 0.265_667_693_2, 0.198_217_285_2],
    [0.228_974_564_1, 0.691_738_521_8, 0.079_286_914_1],
    [0.000_000_000_0, 0.045_113_381_9, 1.043_944_368_9],
];

const M_XYZ_D65_TO_P3: [[f64; 3]; 3] = [
    [2.493_496_911_9, -0.931_383_617_9, -0.402_710_784_5],
    [-0.829_488_969_6, 1.762_664_060_3, 0.023_624_685_8],
    [0.035_845_830_2, -0.076_172_389_3, 0.956_884_524_0],
];

#[inline]
fn mat3_mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

const CIE_EPSILON: f64 = 216.0 / 24389.0; // (6/29)^3
const CIE_KAPPA: f64 = 24389.0 / 27.0; // (29/3)^3

fn linear_srgb_to_cielab_d50(rgb: [f64; 3]) -> [f64; 3] {
    let xyz65 = mat3_mul(&M_SRGB_TO_XYZ_D65, rgb);
    let xyz50 = mat3_mul(&M_D65_TO_D50, xyz65);
    let f = |t: f64| {
        if t > CIE_EPSILON {
            t.cbrt()
        } else {
            (CIE_KAPPA * t + 16.0) / 116.0
        }
    };
    let fx = f(xyz50[0] / D50_WHITE[0]);
    let fy = f(xyz50[1] / D50_WHITE[1]);
    let fz = f(xyz50[2] / D50_WHITE[2]);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn cielab_d50_to_linear_srgb([l, a, b]: [f64; 3]) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let fx3 = fx * fx * fx;
    let fz3 = fz * fz * fz;
    let xr = if fx3 > CIE_EPSILON {
        fx3
    } else {
        (116.0 * fx - 16.0) / CIE_KAPPA
    };
    let yr = if l > CIE_KAPPA * CIE_EPSILON {
        fy * fy * fy
    } else {
        l / CIE_KAPPA
    };
    let zr = if fz3 > CIE_EPSILON {
        fz3
    } else {
        (116.0 * fz - 16.0) / CIE_KAPPA
    };
    let xyz50 = [xr * D50_WHITE[0], yr * D50_WHITE[1], zr * D50_WHITE[2]];
    let xyz65 = mat3_mul(&M_D50_TO_D65, xyz50);
    mat3_mul(&M_XYZ_D65_TO_SRGB, xyz65)
}

// ── Exact HSLuv (HUSL) via CIELUV LCh max-chroma ray intersection ───────────

// D65 reference u'n, v'n consistent with M_XYZ_D65_TO_SRGB.
const REF_U: f64 = 0.197_830_006_642_83;
const REF_V: f64 = 0.468_319_994_938_79;

const HSLUV_M_INV: [[f64; 3]; 3] = [
    [
        3.240_969_941_904_521,
        -1.537_383_177_570_093,
        -0.498_610_760_293,
    ],
    [
        -0.969_243_636_280_87,
        1.875_967_501_507_72,
        0.041_555_057_407_175,
    ],
    [
        0.055_630_079_696_993,
        -0.203_976_958_888_97,
        1.056_971_514_242_878,
    ],
];

const HSLUV_M_FWD: [[f64; 3]; 3] = [
    [
        0.412_390_799_265_95,
        0.357_584_339_383_87,
        0.180_480_788_401_83,
    ],
    [
        0.212_639_005_871_51,
        0.715_168_678_767_75,
        0.072_192_315_360_733,
    ],
    [
        0.019_330_818_715_591,
        0.119_194_779_794_62,
        0.950_532_152_249_66,
    ],
];

fn hsluv_bounds(l: f64) -> [(f64, f64); 6] {
    let sub1 = (l + 16.0).powi(3) / 1_560_896.0;
    let sub2 = if sub1 > CIE_EPSILON {
        sub1
    } else {
        l / CIE_KAPPA
    };
    let mut out = [(0.0, 0.0); 6];
    let mut idx = 0;
    for row in &HSLUV_M_INV {
        let [m1, m2, m3] = *row;
        for t in [0.0_f64, 1.0_f64] {
            let top1 = (284_517.0 * m1 - 94_839.0 * m3) * sub2;
            let top2 =
                (838_422.0 * m3 + 769_860.0 * m2 + 731_718.0 * m1) * l * sub2 - 769_860.0 * t * l;
            let bottom = (632_260.0 * m3 - 126_452.0 * m2) * sub2 + 126_452.0 * t;
            out[idx] = (top1 / bottom, top2 / bottom);
            idx += 1;
        }
    }
    out
}

fn hsluv_max_chroma(l: f64, h_deg: f64) -> f64 {
    let h_rad = h_deg.to_radians();
    let (sin_h, cos_h) = h_rad.sin_cos();
    let mut min_len = f64::INFINITY;
    for (slope, intercept) in hsluv_bounds(l) {
        let denom = sin_h - slope * cos_h;
        if denom.abs() > 1e-15 {
            let length = intercept / denom;
            if length >= 0.0 && length < min_len {
                min_len = length;
            }
        }
    }
    if min_len.is_finite() {
        min_len
    } else {
        0.0
    }
}

fn linear_srgb_to_hsluv(rgb: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = mat3_mul(&HSLUV_M_FWD, rgb);
    let l = if y <= CIE_EPSILON {
        y * CIE_KAPPA
    } else {
        116.0 * y.cbrt() - 16.0
    };
    if l <= 1e-8 {
        return [0.0, 0.0, 0.0];
    }
    if l >= 99.999_999 {
        return [0.0, 0.0, 1.0];
    }
    let denom = x + 15.0 * y + 3.0 * z;
    if denom.abs() <= 1e-15 {
        return [0.0, 0.0, (l / 100.0).clamp(0.0, 1.0)];
    }
    let u = 13.0 * l * ((4.0 * x) / denom - REF_U);
    let v = 13.0 * l * ((9.0 * y) / denom - REF_V);
    let c = u.hypot(v);
    let h = if c <= 1e-8 {
        0.0
    } else {
        wrap_hue(v.atan2(u).to_degrees())
    };
    let max_c = hsluv_max_chroma(l, h);
    let s = if max_c <= 1e-12 {
        0.0
    } else {
        (c / max_c).clamp(0.0, 1.0)
    };
    [h, s, (l / 100.0).clamp(0.0, 1.0)]
}

fn hsluv_to_linear_srgb([h_deg, s_unit, l_unit]: [f64; 3], gamut: GamutPolicy) -> Result<[f64; 3]> {
    if !(-GAMUT_SLACK..=1.0 + GAMUT_SLACK).contains(&l_unit) && gamut == GamutPolicy::Error {
        return Err(Error::Data(
            format!("HSLuv lightness {l_unit} is outside sRGB gamut [0, 1]").into(),
        ));
    }
    let l_clamped = l_unit.clamp(0.0, 1.0);
    let l = l_clamped * 100.0;
    if l <= 1e-8 {
        return Ok([0.0, 0.0, 0.0]);
    }
    if l >= 99.999_999 {
        return Ok([1.0, 1.0, 1.0]);
    }
    let eff_s = if s_unit > 1.0 + GAMUT_SLACK {
        match gamut {
            GamutPolicy::Error => {
                return Err(Error::Data(
                    format!("HSLuv saturation {s_unit} exceeds sRGB gamut [0, 1]").into(),
                ));
            }
            GamutPolicy::ReduceChroma => 1.0,
            GamutPolicy::ClipRgb => s_unit,
        }
    } else {
        s_unit.clamp(0.0, 1.0)
    };
    let h = wrap_hue(h_deg);
    let max_c = hsluv_max_chroma(l, h);
    let c = max_c * eff_s;
    let h_rad = h.to_radians();
    let u = c * h_rad.cos();
    let v = c * h_rad.sin();
    let y = if l <= 8.0 {
        l / CIE_KAPPA
    } else {
        ((l + 16.0) / 116.0).powi(3)
    };
    let var_u = u / (13.0 * l) + REF_U;
    let var_v = v / (13.0 * l) + REF_V;
    if var_v <= 1e-12 {
        return match gamut {
            GamutPolicy::Error => Err(Error::Data(
                format!("HSLuv saturation {s_unit} hits CIE u'v' singularity (v'={var_v})").into(),
            )),
            GamutPolicy::ReduceChroma | GamutPolicy::ClipRgb => {
                hsluv_to_linear_srgb([h_deg, 1.0, l_clamped], GamutPolicy::ClipRgb)
            }
        };
    }
    let x = y * 9.0 * var_u / (4.0 * var_v);
    let z = y * (12.0 - 3.0 * var_u - 20.0 * var_v) / (4.0 * var_v);
    Ok(mat3_mul(&HSLUV_M_INV, [x, y, z]))
}

// ── Public conversions ───────────────────────────────────────────────────────

/// Read working-space components of an [`OpaqueColor`].
pub(crate) fn opaque_to_components(color: OpaqueColor, space: ColorSpace) -> Result<[f64; 3]> {
    let srgb = [
        f64::from(color.red()) / 255.0,
        f64::from(color.green()) / 255.0,
        f64::from(color.blue()) / 255.0,
    ];
    let linear = [
        super::contrast::linear_channel(color.red()),
        super::contrast::linear_channel(color.green()),
        super::contrast::linear_channel(color.blue()),
    ];
    Ok(match space {
        ColorSpace::Srgb => srgb,
        ColorSpace::SrgbLinear => linear,
        ColorSpace::Hsl => srgb_to_hsl(srgb),
        ColorSpace::Hsv => srgb_to_hsv(srgb),
        ColorSpace::Hsluv => linear_srgb_to_hsluv(linear),
        ColorSpace::Oklab => {
            let lab = Oklab::from_rgb(color.as_rgb())?;
            [lab.l, lab.a, lab.b]
        }
        ColorSpace::Oklch => {
            let lab = Oklab::from_rgb(color.as_rgb())?;
            let c = lab.a.hypot(lab.b);
            let h = if c <= ACHROMATIC_EPS {
                0.0
            } else {
                wrap_hue(lab.b.atan2(lab.a).to_degrees())
            };
            [lab.l, c, h]
        }
        ColorSpace::CieLab => linear_srgb_to_cielab_d50(linear),
        ColorSpace::CieLch => {
            let [l, a, b] = linear_srgb_to_cielab_d50(linear);
            let c = a.hypot(b);
            let h = if c <= ACHROMATIC_EPS {
                0.0
            } else {
                wrap_hue(b.atan2(a).to_degrees())
            };
            [l, c, h]
        }
        ColorSpace::DisplayP3 => {
            let xyz65 = mat3_mul(&M_SRGB_TO_XYZ_D65, linear);
            let lin_p3 = mat3_mul(&M_XYZ_D65_TO_P3, xyz65);
            [
                srgb_encode(lin_p3[0]),
                srgb_encode(lin_p3[1]),
                srgb_encode(lin_p3[2]),
            ]
        }
    })
}

/// Convert working-space components to an [`OpaqueColor`] under `gamut`.
pub(crate) fn components_to_opaque(
    space: ColorSpace,
    c: [f64; 3],
    gamut: GamutPolicy,
) -> Result<OpaqueColor> {
    check_finite3(c, space.as_str())?;
    match space {
        ColorSpace::Srgb => {
            let in_range = c
                .into_iter()
                .all(|ch| (-GAMUT_SLACK..=1.0 + GAMUT_SLACK).contains(&ch));
            if in_range {
                return Ok(OpaqueColor::rgb(
                    unit_to_u8(c[0]),
                    unit_to_u8(c[1]),
                    unit_to_u8(c[2]),
                ));
            }
            let lin = [srgb_decode(c[0]), srgb_decode(c[1]), srgb_decode(c[2])];
            linear_srgb_to_opaque(lin, gamut)
        }
        ColorSpace::SrgbLinear => linear_srgb_to_opaque(c, gamut),
        ColorSpace::Hsl => {
            if c[1] < -GAMUT_SLACK {
                return Err(Error::Data(
                    format!("HSL saturation must be non-negative; got {}", c[1]).into(),
                ));
            }
            let srgb = hsl_to_srgb([c[0], c[1].max(0.0), c[2]]);
            components_to_opaque(ColorSpace::Srgb, srgb, gamut)
        }
        ColorSpace::Hsv => {
            if c[1] < -GAMUT_SLACK {
                return Err(Error::Data(
                    format!("HSV saturation must be non-negative; got {}", c[1]).into(),
                ));
            }
            let srgb = hsv_to_srgb([c[0], c[1].max(0.0), c[2]]);
            components_to_opaque(ColorSpace::Srgb, srgb, gamut)
        }
        ColorSpace::Hsluv => {
            if c[1] < -GAMUT_SLACK {
                return Err(Error::Data(
                    format!("HSLuv saturation must be non-negative; got {}", c[1]).into(),
                ));
            }
            let lin = hsluv_to_linear_srgb([c[0], c[1].max(0.0), c[2]], gamut)?;
            linear_srgb_to_opaque(lin, gamut)
        }
        ColorSpace::Oklab => oklab_to_opaque(
            Oklab {
                l: c[0],
                a: c[1],
                b: c[2],
            },
            gamut,
        ),
        ColorSpace::Oklch => {
            if c[1] < -GAMUT_SLACK {
                return Err(Error::Data(
                    format!("OKLCh chroma must be non-negative; got {}", c[1]).into(),
                ));
            }
            let chroma = c[1].max(0.0);
            let rad = c[2].to_radians();
            oklab_to_opaque(
                Oklab {
                    l: c[0],
                    a: chroma * rad.cos(),
                    b: chroma * rad.sin(),
                },
                gamut,
            )
        }
        ColorSpace::CieLab => {
            let lin = cielab_d50_to_linear_srgb(c);
            linear_srgb_to_opaque(lin, gamut)
        }
        ColorSpace::CieLch => {
            if c[1] < -GAMUT_SLACK {
                return Err(Error::Data(
                    format!("CIELCh chroma must be non-negative; got {}", c[1]).into(),
                ));
            }
            let chroma = c[1].max(0.0);
            let rad = c[2].to_radians();
            let lin = cielab_d50_to_linear_srgb([c[0], chroma * rad.cos(), chroma * rad.sin()]);
            linear_srgb_to_opaque(lin, gamut)
        }
        ColorSpace::DisplayP3 => {
            let lin_p3 = [srgb_decode(c[0]), srgb_decode(c[1]), srgb_decode(c[2])];
            let xyz65 = mat3_mul(&M_P3_TO_XYZ_D65, lin_p3);
            let lin_srgb = mat3_mul(&M_XYZ_D65_TO_SRGB, xyz65);
            linear_srgb_to_opaque(lin_srgb, gamut)
        }
    }
}

// ── Hue & premultiplied mixing ───────────────────────────────────────────────

fn interpolate_hue(h0: f64, h1: f64, t: f64, dir: HueDirection) -> f64 {
    let a = wrap_hue(h0);
    let b = wrap_hue(h1);
    let mut diff = b - a;
    match dir {
        HueDirection::Shorter => {
            if diff > 180.0 {
                diff -= 360.0;
            } else if diff < -180.0 {
                // Exact -180° ties map to +180° (deterministic increasing direction).
                diff += 360.0;
            } else if (diff + 180.0).abs() <= 1e-12 {
                diff = 180.0;
            }
        }
        HueDirection::Longer => {
            if diff > 0.0 && diff < 180.0 {
                diff -= 360.0;
            } else if (-180.0..=0.0).contains(&diff) {
                diff += 360.0;
            }
        }
        HueDirection::Increasing => {
            if diff < 0.0 {
                diff += 360.0;
            }
        }
        HueDirection::Decreasing => {
            if diff > 0.0 {
                diff -= 360.0;
            }
        }
    }
    wrap_hue(a + diff * t)
}

/// Mix two opaque colors at fraction `t` in `[0, 1]`. Exact endpoints are preserved verbatim.
pub(crate) fn mix_opaque(
    first: OpaqueColor,
    second: OpaqueColor,
    t: f64,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
) -> Result<OpaqueColor> {
    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
        return Err(Error::Data(
            format!("color mix fraction must be finite in [0, 1]; got {t}").into(),
        ));
    }
    if t == 0.0 {
        return Ok(first);
    }
    if t.to_bits() == 1.0_f64.to_bits() {
        return Ok(second);
    }
    if space == ColorSpace::Oklab && gamut == GamutPolicy::ReduceChroma {
        let (r, g, b) = super::color::interpolate(first.as_rgb(), second.as_rgb(), t)?;
        return Ok(OpaqueColor::rgb(r, g, b));
    }
    let c0 = opaque_to_components(first, space)?;
    let c1 = opaque_to_components(second, space)?;
    let mut out = [0.0_f64; 3];
    if let Some(hi) = space.hue_index() {
        let a0 = space.is_achromatic(c0);
        let a1 = space.is_achromatic(c1);
        for i in 0..3 {
            if i == hi {
                out[i] = match (a0, a1) {
                    (true, true) => 0.0,
                    (true, false) => c1[hi],
                    (false, true) => c0[hi],
                    (false, false) => interpolate_hue(c0[hi], c1[hi], t, hue_direction),
                };
            } else {
                out[i] = c0[i] + (c1[i] - c0[i]) * t;
            }
        }
    } else {
        for i in 0..3 {
            out[i] = c0[i] + (c1[i] - c0[i]) * t;
        }
    }
    components_to_opaque(space, out, gamut)
}

/// Premultiplied-alpha mixing of two complete RGBA paints (`22`).
///
/// - Exact endpoints retain original RGB bytes and exact float alpha.
/// - Interior mixtures of two zero-alpha colors return transparent `(0, 0, 0, 0.0)`.
/// - Non-angular components are premultiplied by alpha before linear blending and
///   unpremultiplied afterward; RGB is quantized to RGB8 while alpha remains `f64`.
pub(crate) fn mix_color(
    first: Color,
    second: Color,
    t: f64,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
) -> Result<Color> {
    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
        return Err(Error::Data(
            format!("color mix fraction must be finite in [0, 1]; got {t}").into(),
        ));
    }
    if t == 0.0 {
        return Ok(first);
    }
    if t.to_bits() == 1.0_f64.to_bits() {
        return Ok(second);
    }
    let a0 = first.get_alpha();
    let a1 = second.get_alpha();
    if a0.to_bits() == 1.0_f64.to_bits() && a1.to_bits() == 1.0_f64.to_bits() {
        let rgb = mix_opaque(
            OpaqueColor::rgb(first.red(), first.green(), first.blue()),
            OpaqueColor::rgb(second.red(), second.green(), second.blue()),
            t,
            space,
            hue_direction,
            gamut,
        )?;
        return Ok(rgb.into());
    }
    let alpha = (a0 * (1.0 - t) + a1 * t).clamp(0.0, 1.0);
    if alpha == 0.0 {
        return Ok(Color::TRANSPARENT);
    }
    let o0 = OpaqueColor::rgb(first.red(), first.green(), first.blue());
    let o1 = OpaqueColor::rgb(second.red(), second.green(), second.blue());
    if a0 == 0.0 {
        return Color::from(o1).alpha(alpha);
    }
    if a1 == 0.0 {
        return Color::from(o0).alpha(alpha);
    }
    let c0 = opaque_to_components(o0, space)?;
    let c1 = opaque_to_components(o1, space)?;
    let w0 = a0 * (1.0 - t);
    let w1 = a1 * t;
    let mut out = [0.0_f64; 3];
    if let Some(hi) = space.hue_index() {
        let ac0 = space.is_achromatic(c0);
        let ac1 = space.is_achromatic(c1);
        for i in 0..3 {
            if i == hi {
                out[i] = match (ac0, ac1) {
                    (true, true) => 0.0,
                    (true, false) => c1[hi],
                    (false, true) => c0[hi],
                    (false, false) => interpolate_hue(c0[hi], c1[hi], t, hue_direction),
                };
            } else {
                out[i] = (w0 * c0[i] + w1 * c1[i]) / alpha;
            }
        }
    } else {
        for i in 0..3 {
            out[i] = (w0 * c0[i] + w1 * c1[i]) / alpha;
        }
    }
    let rgb = components_to_opaque(space, out, gamut)?;
    Color::from(rgb).alpha(alpha)
}

/// Single-pass `f64` 4-corner bilinear interpolation in `space` with premultiplied alpha
/// weighting for non-angular channels, exact node preservation, and ONE final RGB8 quantization
/// under `gamut` (no intermediate RGB8 rounding).
#[expect(
    clippy::too_many_arguments,
    reason = "four RGBA corners, two unit fractions, and explicit color interpolation policy"
)]
pub(crate) fn mix_color_bilinear(
    c00: Color,
    c10: Color,
    c01: Color,
    c11: Color,
    tx: f64,
    ty: f64,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
) -> Result<Color> {
    if !tx.is_finite()
        || !(0.0..=1.0).contains(&tx)
        || !ty.is_finite()
        || !(0.0..=1.0).contains(&ty)
    {
        return Err(Error::Data(
            format!("bilinear color mix fractions must be finite in [0, 1]; got ({tx}, {ty})")
                .into(),
        ));
    }
    if ty == 0.0 {
        return mix_color(c00, c10, tx, space, hue_direction, gamut);
    }
    if ty.to_bits() == 1.0_f64.to_bits() {
        return mix_color(c01, c11, tx, space, hue_direction, gamut);
    }
    if tx == 0.0 {
        return mix_color(c00, c01, ty, space, hue_direction, gamut);
    }
    if tx.to_bits() == 1.0_f64.to_bits() {
        return mix_color(c10, c11, ty, space, hue_direction, gamut);
    }
    let corners = [c00, c10, c01, c11];
    let weights = [
        (1.0 - tx) * (1.0 - ty),
        tx * (1.0 - ty),
        (1.0 - tx) * ty,
        tx * ty,
    ];
    let alphas = [
        c00.get_alpha(),
        c10.get_alpha(),
        c01.get_alpha(),
        c11.get_alpha(),
    ];
    let alpha = (0..4)
        .map(|k| weights[k] * alphas[k])
        .sum::<f64>()
        .clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return Ok(Color::TRANSPARENT);
    }
    let comps = [
        opaque_to_components(OpaqueColor::rgb(c00.red(), c00.green(), c00.blue()), space)?,
        opaque_to_components(OpaqueColor::rgb(c10.red(), c10.green(), c10.blue()), space)?,
        opaque_to_components(OpaqueColor::rgb(c01.red(), c01.green(), c01.blue()), space)?,
        opaque_to_components(OpaqueColor::rgb(c11.red(), c11.green(), c11.blue()), space)?,
    ];
    let _ = corners;
    let mut out = [0.0_f64; 3];
    let hue_idx = space.hue_index();
    for ch in 0..3 {
        if hue_idx == Some(ch) {
            let pair_hue = |i: usize, j: usize, t: f64| -> Option<f64> {
                let valid_i = alphas[i] > 0.0 && !space.is_achromatic(comps[i]);
                let valid_j = alphas[j] > 0.0 && !space.is_achromatic(comps[j]);
                match (valid_i, valid_j) {
                    (false, false) => None,
                    (true, false) => Some(comps[i][ch]),
                    (false, true) => Some(comps[j][ch]),
                    (true, true) => Some(interpolate_hue(
                        comps[i][ch],
                        comps[j][ch],
                        t,
                        hue_direction,
                    )),
                }
            };
            let h_top = pair_hue(0, 1, tx);
            let h_bot = pair_hue(2, 3, tx);
            out[ch] = match (h_top, h_bot) {
                (None, None) => 0.0,
                (Some(h), None) | (None, Some(h)) => h,
                (Some(ht), Some(hb)) => interpolate_hue(ht, hb, ty, hue_direction),
            };
        } else {
            let num: f64 = (0..4).map(|k| weights[k] * alphas[k] * comps[k][ch]).sum();
            out[ch] = num / alpha;
        }
    }
    let rgb = components_to_opaque(space, out, gamut)?;
    Color::from(rgb).alpha(alpha)
}

/// Scale HLS saturation by `proportion` in `[0, 1]` (Seaborn `desaturate`).
pub(crate) fn desaturate_opaque(color: OpaqueColor, proportion: f64) -> Result<OpaqueColor> {
    if !proportion.is_finite() || !(0.0..=1.0).contains(&proportion) {
        return Err(Error::Data(
            format!("desaturate proportion must be finite in [0, 1]; got {proportion}").into(),
        ));
    }
    let [h, s, l] = opaque_to_components(color, ColorSpace::Hsl)?;
    components_to_opaque(
        ColorSpace::Hsl,
        [h, s * proportion, l],
        GamutPolicy::ClipRgb,
    )
}

/// Scale HLS saturation by finite `factor >= 0.0`, clamping to `[0, 1]`.
pub(crate) fn saturate_opaque(color: OpaqueColor, factor: f64) -> Result<OpaqueColor> {
    if !factor.is_finite() || factor < 0.0 {
        return Err(Error::Data(
            format!("saturate factor must be finite and >= 0; got {factor}").into(),
        ));
    }
    let [h, s, l] = opaque_to_components(color, ColorSpace::Hsl)?;
    components_to_opaque(
        ColorSpace::Hsl,
        [h, (s * factor).clamp(0.0, 1.0), l],
        GamutPolicy::ClipRgb,
    )
}

// ── Palette & gradient generators ────────────────────────────────────────────

/// Generate `n >= 1` equally spaced hues in HLS (`husl = false`) or HSLuv (`husl = true`).
pub(crate) fn hue_ring_palette(
    n: usize,
    opts: PaletteHueOptions,
    husl: bool,
) -> Result<Vec<OpaqueColor>> {
    if n == 0 {
        return Err(Error::Data(
            "palette size n must be a positive integer (>= 1)".into(),
        ));
    }
    if !opts.start_hue.is_finite()
        || !opts.saturation.is_finite()
        || !(0.0..=1.0).contains(&opts.saturation)
        || !opts.lightness.is_finite()
        || !(0.0..=1.0).contains(&opts.lightness)
    {
        return Err(Error::Data(
            "palette hue options must have finite start_hue and saturation/lightness in [0, 1]"
                .into(),
        ));
    }
    let space = if husl {
        ColorSpace::Hsluv
    } else {
        ColorSpace::Hsl
    };
    let mut out = Vec::with_capacity(n);
    #[expect(clippy::cast_precision_loss, reason = "palette index to hue angle")]
    let step = 360.0 / n as f64;
    for i in 0..n {
        #[expect(clippy::cast_precision_loss, reason = "palette index to hue angle")]
        let h = wrap_hue(opts.start_hue + i as f64 * step);
        out.push(components_to_opaque(
            space,
            [h, opts.saturation, opts.lightness],
            GamutPolicy::ReduceChroma,
        )?);
    }
    Ok(out)
}

/// Evaluate Dave Green (2011) / Seaborn 0.13.2 cubehelix at `t in [0, 1]` (`22`).
pub(crate) fn cubehelix_at(t: f64, opts: CubehelixOptions) -> Result<OpaqueColor> {
    if ![
        opts.start, opts.rot, opts.gamma, opts.hue, opts.light, opts.dark,
    ]
    .into_iter()
    .all(f64::is_finite)
        || opts.gamma <= 0.0
        || opts.hue < 0.0
        || !(0.0..=1.0).contains(&opts.light)
        || !(0.0..=1.0).contains(&opts.dark)
    {
        return Err(Error::Data(
            "invalid cubehelix options: requires finite parameters, gamma > 0, hue >= 0, light/dark in [0, 1]".into(),
        ));
    }
    let u = if opts.reverse { 1.0 - t } else { t };
    let x = opts.light + (opts.dark - opts.light) * u;
    let xg = x.powf(opts.gamma);
    let amp = opts.hue * xg * (1.0 - xg) * 0.5;
    let phi = 2.0 * PI * (opts.start / 3.0 + opts.rot * x + 1.0);
    let (sin_p, cos_p) = phi.sin_cos();
    let r = xg + amp * (-0.14861 * cos_p + 1.78277 * sin_p);
    let g = xg + amp * (-0.29227 * cos_p - 0.90649 * sin_p);
    let b = xg + amp * (1.97294 * cos_p);
    Ok(OpaqueColor::rgb(
        unit_to_u8(r),
        unit_to_u8(g),
        unit_to_u8(b),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn df16_22_black_white_midpoints_and_premultiplied_mix() {
        let black = OpaqueColor::hex("#000000").unwrap();
        let white = OpaqueColor::hex("#FFFFFF").unwrap();
        assert_eq!(
            mix_opaque(
                black,
                white,
                0.5,
                ColorSpace::Srgb,
                HueDirection::Shorter,
                GamutPolicy::ReduceChroma
            )
            .unwrap(),
            OpaqueColor::hex("#808080").unwrap()
        );
        assert_eq!(
            mix_opaque(
                black,
                white,
                0.5,
                ColorSpace::SrgbLinear,
                HueDirection::Shorter,
                GamutPolicy::ReduceChroma
            )
            .unwrap(),
            OpaqueColor::hex("#BCBCBC").unwrap()
        );
        assert_eq!(
            mix_opaque(
                black,
                white,
                0.5,
                ColorSpace::Oklab,
                HueDirection::Shorter,
                GamutPolicy::ReduceChroma
            )
            .unwrap(),
            OpaqueColor::hex("#636363").unwrap()
        );

        let trans_red = Color::rgba(255, 0, 0, 0.0).unwrap();
        let solid_blue = Color::rgba(0, 0, 255, 1.0).unwrap();
        let mid = mix_color(
            trans_red,
            solid_blue,
            0.5,
            ColorSpace::Srgb,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
        )
        .unwrap();
        assert_eq!((mid.red(), mid.green(), mid.blue()), (0, 0, 255));
        assert!((mid.get_alpha() - 0.5).abs() < 1e-12);

        // Two transparent endpoints -> transparent zero
        let t2 = mix_color(
            Color::rgba(200, 100, 50, 0.0).unwrap(),
            Color::rgba(10, 20, 30, 0.0).unwrap(),
            0.5,
            ColorSpace::Srgb,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
        )
        .unwrap();
        assert_eq!(t2, Color::TRANSPARENT);

        // Desaturate red(0) -> gray, preserving alpha
        let red = Color::rgba(255, 0, 0, 0.4).unwrap();
        let gray =
            desaturate_opaque(OpaqueColor::rgb(red.red(), red.green(), red.blue()), 0.0).unwrap();
        assert_eq!(gray.red(), gray.green());
        assert_eq!(gray.green(), gray.blue());
        assert_eq!(gray.red(), 128);
    }

    #[test]
    fn df16_22_gamut_policies_and_roundtrips() {
        // Out-of-gamut OKLCh rejected by Error, handled by ReduceChroma & ClipRgb
        let oog = [0.7, 0.4, 150.0];
        assert!(components_to_opaque(ColorSpace::Oklch, oog, GamutPolicy::Error).is_err());
        let rc = components_to_opaque(ColorSpace::Oklch, oog, GamutPolicy::ReduceChroma).unwrap();
        let cl = components_to_opaque(ColorSpace::Oklch, oog, GamutPolicy::ClipRgb).unwrap();
        // At L=0.7 and h=150°, red reaches zero at C≈0.19278.
        // Clipping C=0.4 instead loses both red and blue.
        assert_eq!(rc, OpaqueColor::rgb(0, 190, 88));
        assert_eq!(cl, OpaqueColor::rgb(0, 214, 0));

        // Unrepresentable neutral lightness rejected even under ReduceChroma
        assert!(components_to_opaque(
            ColorSpace::Oklab,
            [1.5, 0.0, 0.0],
            GamutPolicy::ReduceChroma
        )
        .is_err());

        // Round-trip across all spaces for steelblue
        let steel = OpaqueColor::rgb(70, 130, 180);
        for space in [
            ColorSpace::Srgb,
            ColorSpace::SrgbLinear,
            ColorSpace::Hsl,
            ColorSpace::Hsv,
            ColorSpace::Hsluv,
            ColorSpace::Oklab,
            ColorSpace::Oklch,
            ColorSpace::CieLab,
            ColorSpace::CieLch,
            ColorSpace::DisplayP3,
        ] {
            let comps = opaque_to_components(steel, space).unwrap();
            let back = components_to_opaque(space, comps, GamutPolicy::ReduceChroma).unwrap();
            assert!(
                (i16::from(back.red()) - i16::from(steel.red())).abs() <= 1
                    && (i16::from(back.green()) - i16::from(steel.green())).abs() <= 1
                    && (i16::from(back.blue()) - i16::from(steel.blue())).abs() <= 1,
                "roundtrip mismatch in {space:?}: got {back:?}"
            );
        }
    }
}
