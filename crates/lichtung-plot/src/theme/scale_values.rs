//! Immutable, validated opaque scale inputs. Backend stops are publication operands.

use std::sync::Arc;
mod physical;

use crate::spec::CategoricalColorMap;
use crate::{Error, Result};

use super::color_spaces::{
    cubehelix_at, hue_ring_palette, mix_opaque, ColorSpace, CubehelixOptions, DivergingHueOptions,
    GamutPolicy, HueDirection, PaletteHueOptions,
};
use super::named_colors::{lookup_named_palette, NAMED_PALETTE_IDS};
use super::normalization::{ColorExtremes, Normalization};
use super::{Color, OpaqueColor};

fn invalid(message: &str) -> Error {
    Error::Data(message.into())
}

/// Checked, fallible construction of immutable scale inputs.
fn retain<T>(values: impl IntoIterator<Item = T>) -> Result<Arc<Vec<T>>> {
    let values = values.into_iter();
    let (minimum, maximum) = values.size_hint();
    let mut retained = Vec::new();
    if maximum == Some(minimum) && minimum > 0 {
        reserve_input(&mut retained, minimum)?;
    }
    for value in values {
        let next = retained
            .len()
            .checked_add(1)
            .ok_or_else(|| invalid("scale input length overflow"))?;

        if next > retained.capacity() {
            let capacity = retained
                .capacity()
                .checked_mul(2)
                .ok_or_else(|| invalid("scale input capacity overflow"))?
                .max(next);
            reserve_input(&mut retained, capacity)?;
        }
        retained.push(value);
    }
    if retained.is_empty() {
        return Err(invalid("scale input must be nonempty"));
    }
    Ok(Arc::new(retained))
}

fn reserve_input<T>(values: &mut Vec<T>, capacity: usize) -> Result<()> {
    values
        .try_reserve_exact(capacity - values.len())
        .map_err(|_| invalid("cannot reserve scale input"))
}

/// Whether categorical seeds are a fixed supply or may be extended deterministically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCapacity {
    /// Reject if the active domain requires more colors than supplied.
    Fixed,
    /// Extend the exact prefix using the first-party deterministic color algorithm.
    Extendable,
}

/// Nonempty opaque categorical colors and their explicit capacity policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualitativePalette {
    colors: Arc<Vec<OpaqueColor>>,
    capacity: PaletteCapacity,
}

impl AsRef<[OpaqueColor]> for QualitativePalette {
    fn as_ref(&self) -> &[OpaqueColor] {
        self.colors()
    }
}

impl QualitativePalette {
    /// Construct a fixed nonempty color supply, preserving its exact order.
    pub fn fixed(colors: impl IntoIterator<Item = OpaqueColor>) -> Result<Self> {
        Ok(Self {
            colors: retain(colors)?,
            capacity: PaletteCapacity::Fixed,
        })
    }
    /// Construct nonempty ordered seeds for deterministic extension without cycling.
    pub fn extendable(colors: impl IntoIterator<Item = OpaqueColor>) -> Result<Self> {
        Ok(Self {
            colors: retain(colors)?,
            capacity: PaletteCapacity::Extendable,
        })
    }
    /// Borrow the supplied ordered colors, including any deliberate repeats.
    pub fn colors(&self) -> &[OpaqueColor] {
        &self.colors
    }
    /// Inspect the explicit supply policy.
    pub fn capacity(&self) -> PaletteCapacity {
        self.capacity
    }

    /// Generate `n >= 1` equally spaced hues in cylindrical HLS (`22`).
    pub fn hls(n: usize, options: PaletteHueOptions) -> Result<Self> {
        Self::fixed(hue_ring_palette(n, options, false)?)
    }

    /// Generate `n >= 1` equally spaced hues in perceptually bounded HSLuv / HUSL (`22`).
    pub fn husl(n: usize, options: PaletteHueOptions) -> Result<Self> {
        Self::fixed(hue_ring_palette(n, options, true)?)
    }

    /// Load a vetted built-in named qualitative palette.
    ///
    /// Accepted names (exact match; see [`Self::named_ids`]):
    /// - `"seaborn:deep"` (10 colors)
    /// - `"seaborn:muted"` (10 colors)
    /// - `"seaborn:pastel"` (10 colors)
    /// - `"seaborn:colorblind"` (10 colors)
    /// - `"okabe_ito"` (8 colors, Okabe & Ito 2008 colorblind-safe palette)
    /// - `"tableau10"` (10 colors)
    pub fn named(name: &str) -> Result<Self> {
        Self::fixed(lookup_named_palette(name)?)
    }

    /// The complete pinned catalog of built-in qualitative palette names
    /// accepted by [`Self::named`].
    #[must_use]
    pub const fn named_ids() -> &'static [&'static str] {
        NAMED_PALETTE_IDS
    }

    /// Sample `n >= 1` concrete opaque colors as a fixed palette using the palette's real capacity contract (`22`).
    pub fn sample(&self, n: usize) -> Result<Self> {
        if n == 0 {
            return Err(invalid("palette sample size n must be at least 1"));
        }
        match self.capacity {
            PaletteCapacity::Fixed => {
                if n > self.colors.len() {
                    return Err(Error::Data(
                        format!(
                            "fixed qualitative palette has {} colors, cannot sample {n}",
                            self.colors.len()
                        )
                        .into(),
                    ));
                }
                Self::fixed(self.colors[..n].iter().copied())
            }
            PaletteCapacity::Extendable => {
                let extended = super::color::extend_palette(&self.colors, n)?;
                Self::fixed(extended)
            }
        }
    }
}

/// Independent nonempty mark-accent seeds, always deterministically extendable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccentPalette {
    seeds: Arc<Vec<OpaqueColor>>,
}

impl AccentPalette {
    /// Retain nonempty ordered opaque seeds independently of categorical scales.
    pub fn new(seeds: impl IntoIterator<Item = OpaqueColor>) -> Result<Self> {
        Ok(Self {
            seeds: retain(seeds)?,
        })
    }
    /// Borrow the supplied ordered seeds.
    pub fn seeds(&self) -> &[OpaqueColor] {
        &self.seeds
    }
}

/// One complete categorical selection: an ordered palette or an exact raw-key map.
///
/// ```
/// use lichtung_plot::{scales::{CategoricalColorMap, CategoricalColorScale}, style::OpaqueColor};
/// let map = CategoricalColorMap::new([
///     ("A  B".into(), OpaqueColor::rgb(17, 53, 89)),
///     ("A B".into(), OpaqueColor::rgb(131, 47, 29)),
/// ])?;
/// let scale = CategoricalColorScale::from_map(map);
/// assert!(scale.palette().is_none());
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// Data scale colors do not silently discard element alpha:
/// ```compile_fail
/// use lichtung_plot::{Color, scales::QualitativePalette};
/// let _ = QualitativePalette::fixed([Color::rgba(17, 53, 89, 0.5).unwrap()]);
/// ```
/// ```compile_fail
/// use lichtung_plot::CategoricalColors;
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoricalColorScale {
    source: CategoricalSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CategoricalSource {
    Palette(QualitativePalette),
    Map(CategoricalColorMap),
}

impl CategoricalColorScale {
    /// Select a complete palette and its capacity policy.
    pub fn from_palette(palette: QualitativePalette) -> Self {
        Self {
            source: CategoricalSource::Palette(palette),
        }
    }
    /// Select an exact raw-key map; every active identity must be present.
    pub fn from_map(map: CategoricalColorMap) -> Self {
        Self {
            source: CategoricalSource::Map(map),
        }
    }
    /// Borrow the palette, or None for a map selection.
    pub fn palette(&self) -> Option<&QualitativePalette> {
        match &self.source {
            CategoricalSource::Palette(palette) => Some(palette),
            CategoricalSource::Map(_) => None,
        }
    }
    /// Borrow the exact map, or None for a palette selection.
    pub fn map(&self) -> Option<&CategoricalColorMap> {
        match &self.source {
            CategoricalSource::Map(map) => Some(map),
            CategoricalSource::Palette(_) => None,
        }
    }
}

impl From<QualitativePalette> for CategoricalColorScale {
    fn from(palette: QualitativePalette) -> Self {
        Self::from_palette(palette)
    }
}

impl From<CategoricalColorMap> for CategoricalColorScale {
    fn from(map: CategoricalColorMap) -> Self {
        Self::from_map(map)
    }
}

/// An exact semantic gradient offset in zero through one and an opaque color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    offset: f64,
    color: OpaqueColor,
}
impl Eq for ColorStop {}

impl ColorStop {
    /// Construct a finite offset in zero through one, normalizing signed zero.
    pub fn new(offset: f64, color: OpaqueColor) -> Result<Self> {
        if !offset.is_finite() || !(0.0..=1.0).contains(&offset) {
            return Err(invalid("gradient offset must be finite in 0..=1"));
        }
        Ok(Self {
            offset: zero(offset),
            color,
        })
    }
    const fn builtin(offset: f64, color: OpaqueColor) -> Self {
        assert!(offset.is_finite() && offset >= 0.0 && offset <= 1.0);
        Self {
            offset: if offset == 0.0 { 0.0 } else { offset },
            color,
        }
    }
    /// Inspect the exact normalized semantic offset.
    pub fn offset(&self) -> f64 {
        self.offset
    }
    /// Inspect the opaque chromatic mapping color.
    pub fn color(&self) -> OpaqueColor {
        self.color
    }
}

pub(crate) const HEATMAP_SEQUENTIAL_STOPS: [ColorStop; 2] = [
    ColorStop::builtin(0.0, OpaqueColor::rgb(247, 251, 255)),
    ColorStop::builtin(1.0, OpaqueColor::rgb(8, 48, 107)),
];
pub(crate) const HEATMAP_DIVERGING_STOPS: [ColorStop; 3] = [
    ColorStop::builtin(0.0, OpaqueColor::rgb(49, 130, 189)),
    ColorStop::builtin(0.5, OpaqueColor::rgb(247, 247, 247)),
    ColorStop::builtin(1.0, OpaqueColor::rgb(222, 45, 38)),
];

/// Consumer role for resolving an omitted continuous gradient against Theme defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContinuousColorRole {
    Point,
    Area,
}

// Native OKLab / ReduceChroma, θ = τi/16, L = .60 + .05 cos(θ - 2.3),
// a = .115 cos(θ), b = .115 sin(θ). Repeat the first RGB8 stop at 1.
pub(super) const CYCLIC_DEFAULT_STOPS: [ColorStop; 17] = [
    ColorStop::builtin(0.0, OpaqueColor::rgb(172, 87, 116)),
    ColorStop::builtin(1.0 / 16.0, OpaqueColor::rgb(182, 93, 91)),
    ColorStop::builtin(2.0 / 16.0, OpaqueColor::rgb(185, 105, 67)),
    ColorStop::builtin(3.0 / 16.0, OpaqueColor::rgb(180, 120, 47)),
    ColorStop::builtin(4.0 / 16.0, OpaqueColor::rgb(166, 136, 41)),
    ColorStop::builtin(5.0 / 16.0, OpaqueColor::rgb(144, 149, 58)),
    ColorStop::builtin(6.0 / 16.0, OpaqueColor::rgb(112, 159, 85)),
    ColorStop::builtin(7.0 / 16.0, OpaqueColor::rgb(71, 163, 114)),
    ColorStop::builtin(8.0 / 16.0, OpaqueColor::rgb(0, 160, 141)),
    ColorStop::builtin(9.0 / 16.0, OpaqueColor::rgb(0, 151, 160)),
    ColorStop::builtin(10.0 / 16.0, OpaqueColor::rgb(0, 141, 178)),
    ColorStop::builtin(11.0 / 16.0, OpaqueColor::rgb(58, 127, 186)),
    ColorStop::builtin(12.0 / 16.0, OpaqueColor::rgb(91, 112, 185)),
    ColorStop::builtin(13.0 / 16.0, OpaqueColor::rgb(117, 100, 175)),
    ColorStop::builtin(14.0 / 16.0, OpaqueColor::rgb(139, 91, 159)),
    ColorStop::builtin(15.0 / 16.0, OpaqueColor::rgb(157, 87, 139)),
    ColorStop::builtin(1.0, OpaqueColor::rgb(172, 87, 116)),
];

fn validate_stops(stops: &[ColorStop], diverging: bool) -> Result<()> {
    if stops.len() < if diverging { 3 } else { 2 }
        || stops.first().is_none_or(|s| s.offset.to_bits() != 0)
        || stops
            .last()
            .is_none_or(|s| s.offset.to_bits() != 1.0_f64.to_bits())
        || stops
            .windows(2)
            .any(|pair| pair[0].offset >= pair[1].offset)
        || (diverging
            && !stops
                .iter()
                .any(|s| s.offset.to_bits() == 0.5_f64.to_bits()))
    {
        return Err(invalid("gradient must increase strictly from exactly 0 to 1 with an explicit diverging neutral center stop at 0.5"));
    }
    Ok(())
}

fn eval_stops(
    stops: &[ColorStop],
    t: f64,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
    cyclic: bool,
) -> Result<OpaqueColor> {
    if !t.is_finite() {
        return Err(invalid("gradient lookup position must be finite"));
    }
    let pos = if cyclic {
        let w = t.rem_euclid(1.0);
        if w >= 1.0 {
            0.0
        } else {
            w
        }
    } else {
        if !(0.0..=1.0).contains(&t) {
            return Err(Error::Data(
                format!("gradient lookup position must be within [0, 1]; got {t}").into(),
            ));
        }
        zero(t)
    };
    for stop in stops {
        if stop.offset.to_bits() == pos.to_bits() {
            return Ok(stop.color);
        }
    }
    for pair in stops.windows(2) {
        if pos <= pair[1].offset {
            let span = pair[1].offset - pair[0].offset;
            let local = ((pos - pair[0].offset) / span).clamp(0.0, 1.0);
            return mix_opaque(
                pair[0].color,
                pair[1].color,
                local,
                space,
                hue_direction,
                gamut,
            );
        }
    }
    Ok(stops.last().expect("validated non-empty stops").color)
}

fn flip_hue_direction(dir: HueDirection) -> HueDirection {
    match dir {
        HueDirection::Increasing => HueDirection::Decreasing,
        HueDirection::Decreasing => HueDirection::Increasing,
        other => other,
    }
}

fn reverse_stops(stops: &[ColorStop]) -> Vec<ColorStop> {
    stops
        .iter()
        .rev()
        .map(|s| {
            let offset = if s.offset.to_bits() == 0.0_f64.to_bits() {
                1.0
            } else if s.offset.to_bits() == 1.0_f64.to_bits() {
                0.0
            } else if s.offset.to_bits() == 0.5_f64.to_bits() {
                0.5
            } else {
                zero((1.0 - s.offset).clamp(0.0, 1.0))
            };
            ColorStop {
                offset,
                color: s.color,
            }
        })
        .collect()
}

fn truncate_stops(
    stops: &[ColorStop],
    lo: f64,
    hi: f64,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
    cyclic: bool,
) -> Result<Vec<ColorStop>> {
    if !lo.is_finite() || !hi.is_finite() || lo < 0.0 || hi > 1.0 || lo >= hi {
        return Err(Error::Data(
            format!("gradient truncation requires 0 <= lo < hi <= 1; got ({lo}, {hi})").into(),
        ));
    }
    let start_color = eval_stops(stops, lo, space, hue_direction, gamut, cyclic)?;
    let end_color = eval_stops(stops, hi, space, hue_direction, gamut, cyclic)?;
    let span = hi - lo;
    let mut out = Vec::with_capacity(stops.len() + 2);
    out.push(ColorStop::new(0.0, start_color)?);
    for s in stops {
        if s.offset > lo && s.offset < hi {
            let remapped = (s.offset - lo) / span;
            if remapped > 0.0 && remapped < 1.0 && remapped > out.last().unwrap().offset {
                out.push(ColorStop::new(remapped, s.color)?);
            }
        }
    }
    out.push(ColorStop::new(1.0, end_color)?);
    Ok(out)
}

fn sample_gradient(
    stops: &[ColorStop],
    n: usize,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
    cyclic: bool,
) -> Result<QualitativePalette> {
    if n == 0 {
        return Err(invalid("gradient sample size n must be at least 1"));
    }
    let mut colors = Vec::with_capacity(n);
    for i in 0..n {
        #[expect(clippy::cast_precision_loss, reason = "palette sample index")]
        let t = if cyclic {
            i as f64 / n as f64
        } else if n == 1 {
            0.5
        } else {
            i as f64 / (n - 1) as f64
        };
        colors.push(eval_stops(stops, t, space, hue_direction, gamut, cyclic)?);
    }
    QualitativePalette::fixed(colors)
}

#[derive(Debug, Clone, PartialEq)]
enum GradientEval {
    Truncated {
        base: SequentialGradient,
        lo: f64,
        hi: f64,
    },
    Concat(Vec<(f64, f64, SequentialGradient)>),
}

impl Eq for GradientEval {}

impl GradientEval {
    fn same_in(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Truncated {
                    base: lb,
                    lo: ll,
                    hi: lh,
                },
                Self::Truncated {
                    base: rb,
                    lo: rl,
                    hi: rh,
                },
            ) => ll.to_bits() == rl.to_bits() && lh.to_bits() == rh.to_bits() && lb.same_in(rb),
            (Self::Concat(ls), Self::Concat(rs)) => {
                ls.len() == rs.len()
                    && ls
                        .iter()
                        .zip(rs.iter())
                        .all(|((ll, lh, lg), (rl, rh, rg))| {
                            ll.to_bits() == rl.to_bits()
                                && lh.to_bits() == rh.to_bits()
                                && lg.same_in(rg)
                        })
            }
            _ => false,
        }
    }

    fn eval(&self, t: f64, cyclic: bool) -> Result<OpaqueColor> {
        if !t.is_finite() {
            return Err(Error::Data(
                format!("gradient position t must be finite; got {t}").into(),
            ));
        }
        let u = if cyclic {
            let w = t.rem_euclid(1.0);
            if w.to_bits() == 1.0_f64.to_bits() {
                0.0
            } else {
                zero(w)
            }
        } else {
            zero(t.clamp(0.0, 1.0))
        };
        match self {
            Self::Truncated { base, lo, hi } => {
                let mapped = if u == 0.0 {
                    *lo
                } else if u.to_bits() == 1.0_f64.to_bits() {
                    *hi
                } else {
                    zero(lo + (hi - lo) * u)
                };
                base.at(mapped)
            }
            Self::Concat(segs) => {
                let last_idx = segs.len() - 1;
                for (idx, (lo, hi, grad)) in segs.iter().enumerate() {
                    let in_seg = if idx == last_idx {
                        u >= *lo && u <= *hi
                    } else {
                        u >= *lo && u < *hi
                    };
                    if in_seg {
                        let local = if u.to_bits() == lo.to_bits() {
                            0.0
                        } else if idx == last_idx && u.to_bits() == hi.to_bits() {
                            1.0
                        } else {
                            zero(((u - lo) / (hi - lo)).clamp(0.0, 1.0))
                        };
                        return grad.at(local);
                    }
                }
                segs[last_idx].2.at(1.0)
            }
        }
    }

    fn reversed(&self) -> Self {
        match self {
            Self::Truncated { base, lo, hi } => Self::Truncated {
                base: base.reversed(),
                lo: zero((1.0 - hi).clamp(0.0, 1.0)),
                hi: zero((1.0 - lo).clamp(0.0, 1.0)),
            },
            Self::Concat(segs) => Self::Concat(
                segs.iter()
                    .rev()
                    .map(|(lo, hi, g)| {
                        let new_lo = if hi.to_bits() == 1.0_f64.to_bits() {
                            0.0
                        } else {
                            zero((1.0 - hi).clamp(0.0, 1.0))
                        };
                        let new_hi = if lo.to_bits() == 0.0_f64.to_bits() {
                            1.0
                        } else {
                            zero((1.0 - lo).clamp(0.0, 1.0))
                        };
                        (new_lo, new_hi, g.reversed())
                    })
                    .collect(),
            ),
        }
    }

    fn map_children(&self, f: &dyn Fn(&SequentialGradient) -> SequentialGradient) -> Self {
        match self {
            Self::Truncated { base, lo, hi } => Self::Truncated {
                base: f(base),
                lo: *lo,
                hi: *hi,
            },
            Self::Concat(segs) => {
                Self::Concat(segs.iter().map(|(lo, hi, g)| (*lo, *hi, f(g))).collect())
            }
        }
    }
}

/// Complete strictly ordered opaque `SequentialGradient` with exact zero/one endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequentialGradient {
    stops: Arc<Vec<ColorStop>>,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
    cyclic: bool,
    eval_source: Option<Arc<GradientEval>>,
}

impl SequentialGradient {
    /// Retain and validate every ordered semantic stop without sorting or repair.
    pub fn new(stops: impl IntoIterator<Item = ColorStop>) -> Result<Self> {
        Self::with_options(
            stops,
            ColorSpace::Oklab,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
            false,
        )
    }

    /// Construct with explicit interpolation space, polar hue direction, gamut policy, and cyclic flag.
    pub fn with_options(
        stops: impl IntoIterator<Item = ColorStop>,
        space: ColorSpace,
        hue_direction: HueDirection,
        gamut: GamutPolicy,
        cyclic: bool,
    ) -> Result<Self> {
        let stops = retain(stops)?;
        validate_stops(&stops, false)?;
        Ok(Self {
            stops,
            space,
            hue_direction,
            gamut,
            cyclic,
            eval_source: None,
        })
    }

    /// Build a light sequential ramp rising from a bright low-chroma tint to `color` (`22`).
    pub fn light(color: OpaqueColor) -> Result<Self> {
        let low = color.mix(OpaqueColor::rgb(245, 245, 245), 0.88)?;
        Self::new([ColorStop::new(0.0, low)?, ColorStop::new(1.0, color)?])
    }

    /// Build a dark sequential ramp rising from a deep shade to `color` (`22`).
    pub fn dark(color: OpaqueColor) -> Result<Self> {
        let low = color.mix(OpaqueColor::rgb(26, 26, 26), 0.85)?;
        Self::new([ColorStop::new(0.0, low)?, ColorStop::new(1.0, color)?])
    }

    /// Build an evenly spaced multi-stop gradient blending `colors` (`len >= 2`) in `space` (`22`).
    pub fn blend(colors: impl IntoIterator<Item = OpaqueColor>, space: ColorSpace) -> Result<Self> {
        let items: Vec<OpaqueColor> = colors.into_iter().collect();
        if items.len() < 2 {
            return Err(invalid(
                "SequentialGradient::blend requires at least 2 colors",
            ));
        }
        let end_idx = items.len() - 1;
        let mut stops = Vec::with_capacity(items.len());
        for (i, c) in items.into_iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "stop index")]
            let offset = if i == 0 {
                0.0
            } else if i == end_idx {
                1.0
            } else {
                i as f64 / end_idx as f64
            };
            stops.push(ColorStop::new(offset, c)?);
        }
        Self::with_options(
            stops,
            space,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
            false,
        )
    }

    /// Build a Dave Green / Seaborn 0.13.2 cubehelix sequential gradient (`22`).
    pub fn cubehelix(options: CubehelixOptions) -> Result<Self> {
        if options.stops < 2 {
            return Err(invalid("cubehelix requires at least 2 stops"));
        }
        let last = options.stops - 1;
        let mut stops = Vec::with_capacity(options.stops);
        for i in 0..options.stops {
            #[expect(clippy::cast_precision_loss, reason = "cubehelix stop index")]
            let t = if i == 0 {
                0.0
            } else if i == last {
                1.0
            } else {
                i as f64 / last as f64
            };
            stops.push(ColorStop::new(t, cubehelix_at(t, options)?)?);
        }
        Self::with_options(
            stops,
            ColorSpace::Srgb,
            HueDirection::Shorter,
            GamutPolicy::ClipRgb,
            false,
        )
    }

    /// Piecewise-concatenate adjacent segments covering `[0, 1]`, preserving every interior stop (`22`).
    pub fn concat(segments: &[(f64, f64, Self)]) -> Result<Self> {
        if segments.is_empty() {
            return Err(invalid(
                "SequentialGradient::concat requires at least 1 segment",
            ));
        }
        if segments[0].0.to_bits() != 0.0_f64.to_bits()
            || segments.last().unwrap().1.to_bits() != 1.0_f64.to_bits()
        {
            return Err(invalid(
                "SequentialGradient::concat segments must start at 0.0 and end at 1.0",
            ));
        }
        let mut stops = Vec::new();
        let space = segments[0].2.space;
        let hue_direction = segments[0].2.hue_direction;
        let gamut = segments[0].2.gamut;
        for (idx, (lo, hi, grad)) in segments.iter().enumerate() {
            if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                return Err(invalid(
                    "SequentialGradient::concat requires finite strictly ascending segment bounds",
                ));
            }
            if idx > 0 && segments[idx - 1].1.to_bits() != lo.to_bits() {
                return Err(invalid(
                    "SequentialGradient::concat segments must be strictly contiguous",
                ));
            }
            let span = hi - lo;
            for (si, s) in grad.stops().iter().enumerate() {
                let offset = if idx == 0 && si == 0 {
                    0.0
                } else if idx + 1 == segments.len() && si + 1 == grad.stops().len() {
                    1.0
                } else {
                    zero((lo + span * s.offset).clamp(0.0, 1.0))
                };
                if let Some(prev) = stops.last_mut() {
                    let prev_stop: &mut ColorStop = prev;
                    if prev_stop.offset.to_bits() == offset.to_bits() {
                        *prev_stop = ColorStop::new(offset, s.color)?;
                        continue;
                    }
                    if offset <= prev_stop.offset {
                        continue;
                    }
                }
                stops.push(ColorStop::new(offset, s.color)?);
            }
        }
        let mut out = Self::with_options(stops, space, hue_direction, gamut, false)?;
        out.eval_source = Some(Arc::new(GradientEval::Concat(segments.to_vec())));
        Ok(out)
    }

    /// Whether this gradient uses exact composite (`truncated` / `concat`) evaluation.
    #[must_use]
    pub(crate) fn has_composite_eval(&self) -> bool {
        self.eval_source.is_some()
    }

    /// Borrow the complete ordered semantic stop sequence.
    pub fn stops(&self) -> &[ColorStop] {
        &self.stops
    }

    /// Inspect working interpolation color space (default `ColorSpace::Oklab`).
    #[must_use]
    pub const fn space(&self) -> ColorSpace {
        self.space
    }

    /// Inspect polar hue interpolation direction (default `HueDirection::Shorter`).
    #[must_use]
    pub const fn hue_direction(&self) -> HueDirection {
        self.hue_direction
    }

    /// Inspect sRGB gamut policy (default `GamutPolicy::ReduceChroma`).
    #[must_use]
    pub const fn gamut(&self) -> GamutPolicy {
        self.gamut
    }

    /// Whether this gradient wraps cyclically (affecting `at` and half-open `sample(n)`).
    #[must_use]
    pub const fn is_cyclic(&self) -> bool {
        self.cyclic
    }

    /// Return a copy with an explicit interpolation color space.
    #[must_use]
    pub fn in_space(mut self, space: ColorSpace) -> Self {
        self.space = space;
        self.eval_source = self
            .eval_source
            .as_ref()
            .map(|ev| Arc::new(ev.map_children(&|g| g.clone().in_space(space))));
        self
    }

    /// Return a copy with an explicit polar hue direction.
    #[must_use]
    pub fn with_hue_direction(mut self, hue_direction: HueDirection) -> Self {
        self.hue_direction = hue_direction;
        self.eval_source = self
            .eval_source
            .as_ref()
            .map(|ev| Arc::new(ev.map_children(&|g| g.clone().with_hue_direction(hue_direction))));
        self
    }

    /// Return a copy with an explicit gamut mapping policy.
    #[must_use]
    pub fn with_gamut(mut self, gamut: GamutPolicy) -> Self {
        self.gamut = gamut;
        self.eval_source = self
            .eval_source
            .as_ref()
            .map(|ev| Arc::new(ev.map_children(&|g| g.clone().with_gamut(gamut))));
        self
    }

    /// Return a copy marked cyclic or non-cyclic.
    #[must_use]
    pub fn with_cyclic(mut self, cyclic: bool) -> Self {
        self.cyclic = cyclic;
        self
    }

    /// Evaluate the exact opaque color at normalized position `t` (`22`).
    pub fn at(&self, t: f64) -> Result<OpaqueColor> {
        if let Some(ev) = &self.eval_source {
            return ev.eval(t, self.cyclic);
        }
        eval_stops(
            &self.stops,
            t,
            self.space,
            self.hue_direction,
            self.gamut,
            self.cyclic,
        )
    }

    /// Read the declared stops as scalar consumers do when building their
    /// effective ramp. The caller supplies a finite fraction in [0, 1].
    pub(crate) fn source_stop_color(&self, fraction: f64) -> Result<OpaqueColor> {
        let position = if self.cyclic && fraction >= 1.0 {
            0.0
        } else {
            fraction
        };
        let upper = self.stops.partition_point(|stop| stop.offset() < position);
        let lower = upper.saturating_sub(1);
        eval_stops(
            &self.stops[lower..=upper],
            position,
            self.space,
            self.hue_direction,
            self.gamut,
            false,
        )
    }

    /// Sample `n >= 1` colors into a fixed [`QualitativePalette`] (`22`).
    /// Non-cyclic gradients include both endpoints (`n == 1` returns midpoint `0.5`);
    /// cyclic gradients sample half-open `[0, 1)` without repeating the endpoint.
    pub fn sample(&self, n: usize) -> Result<QualitativePalette> {
        if n == 0 {
            return Err(invalid("gradient sample size n must be at least 1"));
        }
        let mut colors = Vec::with_capacity(n);
        for i in 0..n {
            #[expect(clippy::cast_precision_loss, reason = "palette sample index")]
            let t = if self.cyclic {
                i as f64 / n as f64
            } else if n == 1 {
                0.5
            } else {
                i as f64 / (n - 1) as f64
            };
            colors.push(self.at(t)?);
        }
        QualitativePalette::fixed(colors)
    }

    /// Reverse stop ordering (`offset -> 1 - offset`) without mutating `self`.
    #[must_use]
    pub fn reversed(&self) -> Self {
        Self {
            stops: Arc::new(reverse_stops(&self.stops)),
            space: self.space,
            hue_direction: flip_hue_direction(self.hue_direction),
            gamut: self.gamut,
            cyclic: self.cyclic,
            eval_source: self.eval_source.as_ref().map(|ev| Arc::new(ev.reversed())),
        }
    }

    /// Truncate to `[lo, hi]` with `0 <= lo < hi <= 1`, retaining all interior stops
    /// (`G'(t) = G(lo + (hi - lo) * t)`) (`22`).
    pub fn truncated(&self, lo: f64, hi: f64) -> Result<Self> {
        let stops = truncate_stops(
            &self.stops,
            lo,
            hi,
            self.space,
            self.hue_direction,
            self.gamut,
            self.cyclic,
        )?;
        let mut out = Self::with_options(stops, self.space, self.hue_direction, self.gamut, false)?;
        out.eval_source = Some(Arc::new(GradientEval::Truncated {
            base: self.clone(),
            lo: zero(lo),
            hi: zero(hi),
        }));
        Ok(out)
    }

    /// Compare complete normalized content; immutable
    /// payload sharing is a constant-work witness for the same exact value.
    pub(crate) fn same_in(&self, other: &Self) -> bool {
        if self.space != other.space
            || self.hue_direction != other.hue_direction
            || self.gamut != other.gamut
            || self.cyclic != other.cyclic
        {
            return false;
        }
        let eval_eq = match (&self.eval_source, &other.eval_source) {
            (None, None) => true,
            (Some(l), Some(r)) => Arc::ptr_eq(l, r) || l.same_in(r),
            _ => false,
        };
        if !eval_eq {
            return false;
        }
        if Arc::ptr_eq(&self.stops, &other.stops) {
            return true;
        }
        if self.stops.len() != other.stops.len() {
            return false;
        }
        for (left, right) in self.stops.iter().zip(other.stops.iter()) {
            if left != right {
                return false;
            }
        }
        true
    }
}

/// Complete strictly ordered opaque `DivergingGradient` with exact `0.0`, `0.5`, and `1.0` stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DivergingGradient {
    stops: Arc<Vec<ColorStop>>,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
}

impl DivergingGradient {
    /// Retain and validate every ordered semantic stop without sorting or repair.
    /// Diverging input also requires one explicit neutral stop at exactly 0.5.
    pub fn new(stops: impl IntoIterator<Item = ColorStop>) -> Result<Self> {
        Self::with_options(
            stops,
            ColorSpace::Oklab,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
        )
    }

    /// Construct with explicit interpolation space, polar hue direction, and gamut policy.
    pub fn with_options(
        stops: impl IntoIterator<Item = ColorStop>,
        space: ColorSpace,
        hue_direction: HueDirection,
        gamut: GamutPolicy,
    ) -> Result<Self> {
        let stops = retain(stops)?;
        validate_stops(&stops, true)?;
        Ok(Self {
            stops,
            space,
            hue_direction,
            gamut,
        })
    }

    /// Construct a diverging gradient from two HSLuv hue angles in degrees (`22`).
    pub fn from_hues(neg_hue: f64, pos_hue: f64, options: DivergingHueOptions) -> Result<Self> {
        if ![neg_hue, pos_hue, options.saturation, options.lightness]
            .into_iter()
            .all(f64::is_finite)
            || !(0.0..=1.0).contains(&options.saturation)
            || !(0.0..=1.0).contains(&options.lightness)
        {
            return Err(invalid(
                "DivergingGradient::from_hues requires finite hues and saturation/lightness in [0, 1]",
            ));
        }
        let neg = OpaqueColor::from_components(
            ColorSpace::Hsluv,
            [neg_hue, options.saturation, options.lightness],
            GamutPolicy::ReduceChroma,
        )?;
        let pos = OpaqueColor::from_components(
            ColorSpace::Hsluv,
            [pos_hue, options.saturation, options.lightness],
            GamutPolicy::ReduceChroma,
        )?;
        let mid = if options.center_light {
            OpaqueColor::rgb(242, 242, 242)
        } else {
            OpaqueColor::rgb(34, 34, 34)
        };
        Self::with_options(
            [
                ColorStop::new(0.0, neg)?,
                ColorStop::new(0.5, mid)?,
                ColorStop::new(1.0, pos)?,
            ],
            options.space,
            HueDirection::Shorter,
            GamutPolicy::ReduceChroma,
        )
    }

    /// Borrow the complete ordered semantic stop sequence.
    pub fn stops(&self) -> &[ColorStop] {
        &self.stops
    }

    /// Inspect working interpolation color space (default `ColorSpace::Oklab`).
    #[must_use]
    pub const fn space(&self) -> ColorSpace {
        self.space
    }

    /// Inspect polar hue interpolation direction (default `HueDirection::Shorter`).
    #[must_use]
    pub const fn hue_direction(&self) -> HueDirection {
        self.hue_direction
    }

    /// Inspect sRGB gamut policy (default `GamutPolicy::ReduceChroma`).
    #[must_use]
    pub const fn gamut(&self) -> GamutPolicy {
        self.gamut
    }

    /// Return a copy with an explicit interpolation color space.
    #[must_use]
    pub fn in_space(mut self, space: ColorSpace) -> Self {
        self.space = space;
        self
    }

    /// Return a copy with an explicit polar hue direction.
    #[must_use]
    pub fn with_hue_direction(mut self, hue_direction: HueDirection) -> Self {
        self.hue_direction = hue_direction;
        self
    }

    /// Return a copy with an explicit gamut mapping policy.
    #[must_use]
    pub fn with_gamut(mut self, gamut: GamutPolicy) -> Self {
        self.gamut = gamut;
        self
    }

    /// Inspect the unique explicitly supplied neutral stop color at exactly 0.5.
    pub fn neutral(&self) -> OpaqueColor {
        self.stops()
            .iter()
            .find(|s| s.offset.to_bits() == 0.5_f64.to_bits())
            .expect("validated neutral stop")
            .color()
    }

    /// Convert to an equivalent [`SequentialGradient`] preserving all stops and options.
    #[must_use]
    pub fn to_sequential(&self) -> SequentialGradient {
        SequentialGradient {
            stops: Arc::clone(&self.stops),
            space: self.space,
            hue_direction: self.hue_direction,
            gamut: self.gamut,
            cyclic: false,
            eval_source: None,
        }
    }

    /// Evaluate the exact opaque color at normalized position `t in [0, 1]`.
    pub fn at(&self, t: f64) -> Result<OpaqueColor> {
        eval_stops(
            &self.stops,
            t,
            self.space,
            self.hue_direction,
            self.gamut,
            false,
        )
    }

    /// Sample `n >= 1` colors into a fixed [`QualitativePalette`].
    pub fn sample(&self, n: usize) -> Result<QualitativePalette> {
        sample_gradient(
            &self.stops,
            n,
            self.space,
            self.hue_direction,
            self.gamut,
            false,
        )
    }

    /// Reverse stop ordering (`offset -> 1 - offset`), keeping the neutral center at `0.5`.
    #[must_use]
    pub fn reversed(&self) -> Self {
        Self {
            stops: Arc::new(reverse_stops(&self.stops)),
            space: self.space,
            hue_direction: flip_hue_direction(self.hue_direction),
            gamut: self.gamut,
        }
    }

    /// Truncate to `[lo, hi]` as a [`SequentialGradient`] retaining all interior stops (`22`).
    ///
    /// Off-center slices no longer have the original neutral center at `0.5` and therefore
    /// return `SequentialGradient` rather than impersonating a symmetric diverging gradient.
    pub fn truncated(&self, lo: f64, hi: f64) -> Result<SequentialGradient> {
        self.to_sequential().truncated(lo, hi)
    }

    /// Truncate symmetrically around `0.5` (`lo + hi == 1.0`), preserving `DivergingGradient`
    /// with an exact neutral stop at `0.5`. Rejects asymmetric intervals.
    pub fn truncated_symmetric(&self, lo: f64, hi: f64) -> Result<Self> {
        if !Self::is_symmetric_slice(lo, hi) {
            return Err(invalid(
                "truncated_symmetric requires lo + hi == 1.0 with 0 <= lo < 0.5 < hi <= 1; use truncated() for off-center slices",
            ));
        }
        let mut stops = truncate_stops(
            &self.stops,
            lo,
            hi,
            self.space,
            self.hue_direction,
            self.gamut,
            false,
        )?;
        let neutral = self.neutral();
        if let Some(existing) = stops.iter_mut().find(|s| (s.offset - 0.5).abs() <= 1e-12) {
            *existing = ColorStop::new(0.5, neutral)?;
        } else {
            let pos = stops.partition_point(|s| s.offset < 0.5);
            stops.insert(pos, ColorStop::new(0.5, neutral)?);
        }
        Self::with_options(stops, self.space, self.hue_direction, self.gamut)
    }

    /// Whether `[lo, hi]` maps the original `0.5` neutral stop to `0.5`.
    #[must_use]
    pub fn is_symmetric_slice(lo: f64, hi: f64) -> bool {
        lo.is_finite()
            && hi.is_finite()
            && lo >= 0.0
            && hi <= 1.0
            && lo < 0.5
            && hi > 0.5
            && ((0.5 - lo) / (hi - lo) - 0.5).abs() <= 1e-12
    }
}

super::component::sourced_component!(
    /// Complete default qualitative, sequential and diverging mappings of one theme.
    ColorScales, ScaleOrigins {
        borrow qualitative: QualitativePalette => get_qualitative,
        borrow sequential: SequentialGradient => get_sequential,
        borrow diverging: DivergingGradient => get_diverging,
    } validate |_value| {}
);

impl ColorScales {
    pub(crate) const fn sequential_is_explicit(&self) -> bool {
        self.origins.sequential.is_none()
    }
    pub(crate) const fn diverging_is_explicit(&self) -> bool {
        self.origins.diverging.is_none()
    }

    pub(crate) fn resolved_sequential(
        &self,
        role: ContinuousColorRole,
    ) -> Result<SequentialGradient> {
        if self.sequential_is_explicit() || role == ContinuousColorRole::Area {
            return Ok(self.sequential.clone());
        }
        super::ordered_color::default_point_sequential()
    }

    pub(crate) fn resolved_diverging(
        &self,
        role: ContinuousColorRole,
    ) -> Result<DivergingGradient> {
        if self.diverging_is_explicit() || role == ContinuousColorRole::Area {
            return Ok(self.diverging.clone());
        }
        super::ordered_color::default_point_diverging()
    }
}

fn zero(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// Finite exact color limits, including a constant domain.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorDomain {
    unit: Option<crate::units::Unit>,
    minimum: f64,
    maximum: f64,
}
impl Eq for ColorDomain {}

impl ColorDomain {
    /// Construct finite minimum/maximum with maximum at least minimum; normalize zero.
    pub fn exact<B: Into<crate::coordinates::AxisBound>>(minimum: B, maximum: B) -> Result<Self> {
        let (minimum, maximum, unit) = crate::scales::channels::physical_domain(minimum, maximum)?;
        if !minimum.is_finite() || !maximum.is_finite() || maximum < minimum {
            return Err(invalid(
                "color domain must be finite and ascending, including a constant domain",
            ));
        }
        Ok(Self {
            unit,
            minimum: zero(minimum),
            maximum: zero(maximum),
        })
    }
    /// Physical reference of a domain constructed from quantities.
    #[must_use]
    pub fn get_unit(&self) -> Option<&crate::units::Unit> {
        self.unit.as_ref()
    }

    /// Inspect the finite normalized minimum.
    pub fn minimum(&self) -> f64 {
        self.minimum
    }
    /// Inspect the finite normalized maximum.
    pub fn maximum(&self) -> f64 {
        self.maximum
    }
    pub(crate) fn as_pair(&self) -> (f64, f64) {
        (self.minimum(), self.maximum())
    }
}

/// How an automatic continuous-color domain is trained from active finite
/// observations. A rule selects the candidate endpoints (the observed
/// minimum/maximum, or unweighted Type-7 quantiles); optional fixed endpoints
/// pin one or both actual bounds. Pinning both endpoints is equivalent to an
/// exact color domain, and uses that same representation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorRange {
    rule: ColorRangeRule,
    lower: Option<f64>,
    upper: Option<f64>,
}
impl Eq for ColorRange {}

/// The automatic candidate-endpoint rule of a color range.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ColorRangeRule {
    /// Minimum/maximum of the active finite observations.
    Auto,
    /// Unweighted Type-7 quantiles at q = 0.02 and q = 0.98.
    Robust,
    /// Unweighted Type-7 quantiles at custom probabilities.
    Quantiles {
        /// Lower probability, 0 <= lower < upper.
        lower: f64,
        /// Upper probability, lower < upper <= 1.
        upper: f64,
    },
}

impl Default for ColorRange {
    fn default() -> Self {
        Self::auto()
    }
}

impl ColorRange {
    /// Minimum/maximum over the active finite observations.
    #[must_use]
    pub fn auto() -> Self {
        Self {
            rule: ColorRangeRule::Auto,
            lower: None,
            upper: None,
        }
    }
    /// Robust q = 0.02 / q = 0.98 unweighted Type-7 quantiles.
    #[must_use]
    pub fn robust() -> Self {
        Self {
            rule: ColorRangeRule::Robust,
            lower: None,
            upper: None,
        }
    }
    /// Custom unweighted Type-7 quantiles with 0 <= lower < upper <= 1.
    pub fn quantiles(lower: f64, upper: f64) -> Result<Self> {
        if !lower.is_finite()
            || !upper.is_finite()
            || !(0.0..=1.0).contains(&lower)
            || !(0.0..=1.0).contains(&upper)
            || lower >= upper
        {
            return Err(invalid(
                "color range quantiles require 0 <= lower < upper <= 1",
            ));
        }
        Ok(Self {
            rule: ColorRangeRule::Quantiles { lower, upper },
            lower: None,
            upper: None,
        })
    }
    /// Pin the lower endpoint without moving it during automatic training.
    pub fn lower(mut self, value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(invalid("color range lower endpoint must be finite"));
        }
        if self.upper.is_some_and(|hi| hi < value) {
            return Err(invalid("color range lower endpoint exceeds upper endpoint"));
        }
        self.lower = Some(zero(value));
        Ok(self)
    }
    /// Pin the upper endpoint without moving it during automatic training.
    pub fn upper(mut self, value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(invalid("color range upper endpoint must be finite"));
        }
        if self.lower.is_some_and(|lo| lo > value) {
            return Err(invalid(
                "color range upper endpoint is below lower endpoint",
            ));
        }
        self.upper = Some(zero(value));
        Ok(self)
    }
    /// The automatic candidate-endpoint rule.
    #[must_use]
    pub const fn rule(&self) -> ColorRangeRule {
        self.rule
    }
    /// The pinned lower endpoint, if any.
    #[must_use]
    pub const fn get_lower(&self) -> Option<f64> {
        self.lower
    }
    /// The pinned upper endpoint, if any.
    #[must_use]
    pub const fn get_upper(&self) -> Option<f64> {
        self.upper
    }
    /// The unweighted Type-7 probabilities this rule probes, if any.
    #[must_use]
    pub const fn quantile_probes(&self) -> Option<(f64, f64)> {
        match self.rule {
            ColorRangeRule::Auto => None,
            ColorRangeRule::Robust => Some((0.02, 0.98)),
            ColorRangeRule::Quantiles { lower, upper } => Some((lower, upper)),
        }
    }
    /// Whether this is the default with no pinned endpoints.
    #[must_use]
    pub const fn is_auto(&self) -> bool {
        matches!(self.rule, ColorRangeRule::Auto) && self.lower.is_none() && self.upper.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DomainPolicy {
    Exact(ColorDomain),
    Trained(ColorRange),
}

/// Closed kind of a complete continuous-color selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContinuousScaleKind {
    /// Sequential chromatic mapping.
    Sequential,
    /// Two semantic branches around an exact neutral center.
    Diverging,
    /// Periodic cyclic chromatic mapping modulo a declared period.
    Cyclic,
    /// Discrete ordered boundary-binned mapping (`BoundaryNorm`).
    Binned,
}

/// One complete continuous kind, optional gradient, optional exact domain,
/// normalization, extreme color overrides, and optional RGBA alpha ramp (`22`).
///
/// ```
/// use lichtung_plot::{
///     scales::{ColorDomain, ColorStop, ContinuousColorScale, DivergingGradient},
///     style::OpaqueColor,
/// };
/// let gradient = DivergingGradient::new([
///     ColorStop::new(0.0, OpaqueColor::hex("#204080")?)?,
///     ColorStop::new(0.5, OpaqueColor::hex("#EEEEEE")?)?,
///     ColorStop::new(1.0, OpaqueColor::hex("#A04020")?)?,
/// ])?;
/// let scale = ContinuousColorScale::diverging(
///     0.0, Some(gradient), Some(ColorDomain::exact(-1.0, 3.0)?),
/// )?;
/// assert_eq!(scale.get_center(), Some(0.0));
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// The replaced Heatmap-only selector is removed:
/// ```compile_fail
/// use lichtung_plot::HeatmapScale;
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ContinuousColorScale {
    pub(crate) ticks: Option<Arc<ColorbarTicks>>,
    pub(crate) reference: Option<crate::units::Unit>,
    pub(crate) reference_relation: Option<crate::units::Equivalency>,
    selection: ContinuousSelection,
    domain: Option<Arc<DomainPolicy>>,
    normalization: Normalization,
    extremes: ColorExtremes,
    alpha_range: Option<(f64, f64)>,
    resolved_default: Option<ContinuousColorRole>,
}
impl Eq for ContinuousColorScale {}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ColorbarTicks {
    Positions(Vec<f64>),
    Count(usize),
}

#[derive(Debug, Clone, PartialEq)]
enum ContinuousSelection {
    Sequential(Option<SequentialGradient>),
    Diverging {
        center: f64,
        gradient: Option<DivergingGradient>,
    },
    Cyclic(Option<SequentialGradient>),
    Binned(Option<SequentialGradient>),
}
impl Eq for ContinuousSelection {}

impl From<SequentialGradient> for ContinuousColorScale {
    fn from(gradient: SequentialGradient) -> Self {
        Self::sequential(Some(gradient), None)
            .expect("sequential scale with validated gradient and automatic domain is always valid")
    }
}

impl ContinuousColorScale {
    pub(super) fn inherit_domain(&mut self, source: &Self) {
        self.domain.clone_from(&source.domain);
    }
    /// Set strictly increasing colorbar positions in the scale's reference unit.
    /// This replaces any requested tick count. A binned bar accepts boundaries only.
    pub fn tick_positions(mut self, values: impl IntoIterator<Item = f64>) -> Result<Self> {
        let values = crate::data::source::collect_source(values.into_iter().map(Ok))?;
        self.ticks = Some(crate::data::source::source_arc(ColorbarTicks::Positions(
            values,
        ))?);
        self.validate_ticks()?;
        Ok(self)
    }
    /// Request an exact count, evenly spaced in data units including both ends.
    /// A singleton marks the domain midpoint. Binned scales use boundary positions.
    pub fn tick_count(mut self, count: usize) -> Result<Self> {
        if count == 0 || matches!(self.normalization, Normalization::Binned { .. }) {
            return Err(invalid(
                "a positive tick count requires an unbinned color scale",
            ));
        }
        self.ticks = Some(crate::data::source::source_arc(ColorbarTicks::Count(
            count,
        ))?);
        if !self.has_physical_parameters() {
            self.reference = None;
            self.reference_relation = None;
        }
        Ok(self)
    }
    /// Inspect the authored positions, before any display-unit conversion.
    pub fn get_tick_positions(&self) -> Option<&[f64]> {
        match self.ticks.as_deref() {
            Some(ColorbarTicks::Positions(values)) => Some(values),
            _ => None,
        }
    }
    /// Inspect the authored exact tick count, if any.
    pub fn get_tick_count(&self) -> Option<usize> {
        match self.ticks.as_deref() {
            Some(ColorbarTicks::Count(count)) => Some(*count),
            _ => None,
        }
    }
    /// Select sequential mapping.
    ///
    /// `gradient` accepts [`SequentialGradient`], `Some(SequentialGradient)`, or `None` (owner default).
    /// `domain` accepts [`ColorDomain`], `Some(ColorDomain)`, or `None` (automatic from data).
    pub fn sequential(
        gradient: impl Into<Option<SequentialGradient>>,
        domain: impl Into<Option<ColorDomain>>,
    ) -> Result<Self> {
        let gradient = gradient.into();
        let domain = domain.into();
        Ok(Self {
            ticks: None,
            reference_relation: None,
            reference: domain.as_ref().and_then(ColorDomain::get_unit).cloned(),
            selection: ContinuousSelection::Sequential(gradient),
            domain: domain.map(DomainPolicy::Exact).map(Arc::new),
            normalization: Normalization::Linear,
            extremes: ColorExtremes::new(),
            alpha_range: None,
            resolved_default: None,
        })
    }
    /// Select a finite center and optional complete gradient/domain containing that center.
    ///
    /// `gradient` accepts [`DivergingGradient`], `Some(DivergingGradient)`, or `None` (owner default).
    /// `domain` accepts [`ColorDomain`], `Some(ColorDomain)`, or `None` (automatic from data).
    pub fn diverging(
        center: f64,
        gradient: impl Into<Option<DivergingGradient>>,
        domain: impl Into<Option<ColorDomain>>,
    ) -> Result<Self> {
        let gradient = gradient.into();
        let domain = domain.into();
        let value = Self {
            ticks: None,
            reference_relation: None,
            reference: domain.as_ref().and_then(ColorDomain::get_unit).cloned(),
            selection: ContinuousSelection::Diverging {
                center: zero(center),
                gradient,
            },
            domain: domain.map(DomainPolicy::Exact).map(Arc::new),
            normalization: Normalization::Linear,
            extremes: ColorExtremes::new(),
            alpha_range: None,
            resolved_default: None,
        };
        value.validate()?;
        Ok(value)
    }
    /// Select a periodic cyclic mapping wrapping modulo `period > 0` from `start` (`22`).
    ///
    /// `gradient` accepts [`SequentialGradient`], `Some(SequentialGradient)`, or `None` (default cyclic ramp).
    pub fn cyclic(
        start: f64,
        period: f64,
        gradient: impl Into<Option<SequentialGradient>>,
    ) -> Result<Self> {
        let norm = Normalization::cyclic(start, period)?;
        let domain = Some(ColorDomain::exact(start, start + period)?);
        let grad = gradient.into().map(|g| g.with_cyclic(true));
        Ok(Self {
            ticks: None,
            reference_relation: None,
            reference: None,
            selection: ContinuousSelection::Cyclic(grad),
            domain: domain.map(DomainPolicy::Exact).map(Arc::new),
            normalization: norm,
            extremes: ColorExtremes::new(),
            alpha_range: None,
            resolved_default: None,
        })
    }
    /// Select a discrete boundary-binned mapping (`BoundaryNorm`, `22`).
    ///
    /// `boundaries` accepts any iterator of strictly increasing `f64` values (e.g. an array or `Vec<f64>`).
    /// `gradient` accepts [`SequentialGradient`], `Some(SequentialGradient)`, or `None` (owner default).
    pub fn binned(
        boundaries: impl IntoIterator<Item = f64>,
        right_closed: bool,
        gradient: impl Into<Option<SequentialGradient>>,
    ) -> Result<Self> {
        let norm = Normalization::binned(boundaries, right_closed)?;
        let (lo, hi) = match &norm {
            Normalization::Binned { boundaries, .. } => {
                (boundaries[0], boundaries[boundaries.len() - 1])
            }
            _ => unreachable!(),
        };
        Ok(Self {
            ticks: None,
            reference_relation: None,
            reference: None,
            selection: ContinuousSelection::Binned(gradient.into()),
            domain: Some(Arc::new(DomainPolicy::Exact(ColorDomain::exact(lo, hi)?))),
            normalization: norm,
            extremes: ColorExtremes::new(),
            alpha_range: None,
            resolved_default: None,
        })
    }
    // A tick edit does not change the domain or normalization. In particular,
    // it must not re-enter a user normalization callback during configuration.
    fn validate_ticks(&self) -> Result<()> {
        if self.get_tick_count().is_some()
            && matches!(self.normalization, Normalization::Binned { .. })
        {
            return Err(invalid(
                "binned colorbars require boundary positions instead of a count",
            ));
        }
        if let Some(positions) = self.get_tick_positions() {
            if positions.is_empty() || positions.windows(2).any(|p| p[0] >= p[1]) {
                return Err(invalid(
                    "colorbar positions must be nonempty and strictly increasing",
                ));
            }
            for &value in positions {
                crate::operation::check()?;
                if !value.is_finite()
                    || self
                        .get_domain()
                        .is_some_and(|d| value < d.minimum || value > d.maximum)
                {
                    return Err(invalid(
                        "colorbar position must be finite and inside the color domain",
                    ));
                }
                if let Normalization::Binned { boundaries, .. } = &self.normalization {
                    if boundaries
                        .binary_search_by(|v| v.partial_cmp(&value).expect("finite boundary"))
                        .is_err()
                    {
                        return Err(invalid("binned colorbar positions must be boundaries"));
                    }
                }
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        self.validate_ticks()?;
        if let Some(center) = self.get_center() {
            if !center.is_finite()
                || self.get_color_range().lower.is_some_and(|v| v > center)
                || self.get_color_range().upper.is_some_and(|v| v < center)
            {
                return Err(invalid(
                    "diverging center must be finite and the exact domain must contain center",
                ));
            }
        }
        if let Some(domain) = self.get_domain() {
            self.normalization.validate_domain(domain.as_pair())?;
        }
        if let Some((a0, a1)) = self.alpha_range {
            crate::alpha::validated_alpha(a0)?;
            crate::alpha::validated_alpha(a1)?;
        }
        Ok(())
    }
    /// Inspect the closed mapping kind.
    pub fn kind(&self) -> ContinuousScaleKind {
        match self.selection {
            ContinuousSelection::Sequential(_) => ContinuousScaleKind::Sequential,
            ContinuousSelection::Diverging { .. } => ContinuousScaleKind::Diverging,
            ContinuousSelection::Cyclic(_) => ContinuousScaleKind::Cyclic,
            ContinuousSelection::Binned(_) => ContinuousScaleKind::Binned,
        }
    }
    /// Inspect the exact diverging center, or None for non-diverging mapping.
    pub fn get_center(&self) -> Option<f64> {
        match self.selection {
            ContinuousSelection::Diverging { center, .. } => Some(center),
            _ => None,
        }
    }
    pub(crate) const fn resolved_default_role(&self) -> Option<ContinuousColorRole> {
        self.resolved_default
    }
    /// Borrow the optional exact domain; None means automatic from active finite values.
    pub fn get_domain(&self) -> Option<&ColorDomain> {
        match self.domain.as_deref() {
            Some(DomainPolicy::Exact(domain)) => Some(domain),
            _ => None,
        }
    }
    /// Replace the domain policy while preserving the color mapping. Two
    /// fixed endpoints set an exact domain; a single endpoint pins that side.
    pub fn color_range(mut self, range: ColorRange) -> Result<Self> {
        if matches!(
            self.kind(),
            ContinuousScaleKind::Cyclic | ContinuousScaleKind::Binned
        ) {
            return Err(invalid(
                "cyclic and binned scales determine their own color domain",
            ));
        }
        if let (Some(lo), Some(hi)) = (range.lower, range.upper) {
            return self.domain(ColorDomain::exact(lo, hi)?);
        }
        self.domain = (!range.is_auto()).then(|| Arc::new(DomainPolicy::Trained(range)));
        if !self.has_physical_parameters() {
            self.reference = None;
            self.reference_relation = None;
        }
        self.validate()?;
        Ok(self)
    }

    /// Inspect the declared policy, including fixed bounds of an exact domain.
    #[must_use]
    pub fn get_color_range(&self) -> ColorRange {
        match self.domain.as_deref() {
            None => ColorRange::auto(),
            Some(DomainPolicy::Trained(range)) => *range,
            Some(DomainPolicy::Exact(domain)) => ColorRange {
                lower: Some(domain.minimum()),
                upper: Some(domain.maximum()),
                ..ColorRange::auto()
            },
        }
    }
    /// Borrow a supplied sequential/cyclic/binned gradient, if applicable.
    pub fn get_sequential_gradient(&self) -> Option<&SequentialGradient> {
        match &self.selection {
            ContinuousSelection::Sequential(gradient)
            | ContinuousSelection::Cyclic(gradient)
            | ContinuousSelection::Binned(gradient) => gradient.as_ref(),
            ContinuousSelection::Diverging { .. } => None,
        }
    }
    /// Borrow a supplied diverging gradient, if this is its selected kind.
    pub fn get_diverging_gradient(&self) -> Option<&DivergingGradient> {
        match &self.selection {
            ContinuousSelection::Diverging { gradient, .. } => gradient.as_ref(),
            _ => None,
        }
    }
    /// Whether this scale carries an explicit gradient.
    #[must_use]
    pub fn has_gradient(&self) -> bool {
        self.get_sequential_gradient().is_some() || self.get_diverging_gradient().is_some()
    }
    /// Borrow the active scalar normalization (`Normalization::Linear` by default).
    #[must_use]
    pub const fn get_normalization(&self) -> &Normalization {
        &self.normalization
    }
    /// Inspect the explicit `under` / `over` / `missing` overrides.
    #[must_use]
    pub const fn get_extremes(&self) -> ColorExtremes {
        self.extremes
    }
    /// Inspect optional RGBA alpha ramp `(alpha_at_0, alpha_at_1)`.
    #[must_use]
    pub const fn get_alpha_range(&self) -> Option<(f64, f64)> {
        self.alpha_range
    }
    /// Whether this scale can be serialized into a portable TOML recipe.
    #[must_use]
    pub const fn is_portable(&self) -> bool {
        self.normalization.is_portable()
    }
    /// Whether any extreme color or alpha ramp is non-opaque.
    #[must_use]
    pub fn has_transparency(&self) -> bool {
        self.alpha_range
            .is_some_and(|(a0, a1)| a0 < 1.0 || a1 < 1.0)
            || self.extremes.under.is_some_and(|c| c.get_alpha() < 1.0)
            || self.extremes.over.is_some_and(|c| c.get_alpha() < 1.0)
            || self.extremes.missing.is_some_and(|c| c.get_alpha() < 1.0)
    }
    /// Replace the optional exact domain, preserving kind, center containment, and normalization.
    ///
    /// Accepts [`ColorDomain`], `Some(ColorDomain)`, or `None` (automatic from data).
    pub fn domain(mut self, domain: impl Into<Option<ColorDomain>>) -> Result<Self> {
        let domain = domain.into();
        if let Some(unit) = domain.as_ref().and_then(ColorDomain::get_unit) {
            if let Some(existing) = &self.reference {
                if !existing.same_representation(unit) {
                    return Err(invalid(
                        "color domain and scale parameters use different references",
                    ));
                }
            }
            self.reference = Some(unit.clone());
        }
        self.domain = domain.map(DomainPolicy::Exact).map(Arc::new);
        if !self.has_physical_parameters() {
            self.reference = None;
            self.reference_relation = None;
        }
        self.validate()?;
        Ok(self)
    }
    /// Clone this scale with its explicit domain cleared for full-sharing output comparison.
    #[must_use]
    pub(crate) fn without_domain(&self) -> Self {
        let mut cloned = self.clone();
        cloned.domain = None;
        cloned.reference = None;
        cloned.reference_relation = None;
        cloned
    }

    /// Install the common definition after graph compatibility was checked,
    /// retaining this member's declared scientific domain and unit reference.
    pub(crate) fn use_mapping(&mut self, common: &Self) {
        self.selection.clone_from(&common.selection);
        self.resolved_default = common.resolved_default;
    }

    /// Replace only the gradient of a validated ordered mapping. The candidate
    /// is already a valid gradient; the scientific normalization and domain
    /// were checked before selection and must not be revalidated by the edit.
    pub(crate) fn with_ordered_gradient(mut self, gradient: SequentialGradient) -> Self {
        let (ContinuousSelection::Sequential(slot) | ContinuousSelection::Binned(slot)) =
            &mut self.selection
        else {
            unreachable!("ordered selection only admits sequential and binned mappings")
        };
        *slot = Some(gradient);
        self
    }

    /// Replace only the gradient of a validated diverging mapping, preserving
    /// its center, domain, and normalization without re-entering callbacks.
    pub(crate) fn with_diverging_gradient(mut self, gradient: DivergingGradient) -> Self {
        let ContinuousSelection::Diverging { gradient: slot, .. } = &mut self.selection else {
            unreachable!("diverging selection requires a diverging mapping")
        };
        *slot = Some(gradient);
        self
    }

    pub(crate) fn without_resolved_default(&self) -> Self {
        let mut cloned = self.clone();
        cloned.resolved_default = None;
        cloned
    }

    pub(crate) fn with_resolved_default(mut self, role: Option<ContinuousColorRole>) -> Self {
        self.resolved_default = role;
        self
    }

    pub(crate) fn compatible_mapping_declarations(&self, other: &Self) -> bool {
        self.same_non_gradient_definition(other)
            && (!self.has_gradient() || !other.has_gradient() || self.selection == other.selection)
    }

    pub(crate) fn same_builtin_default_definition(&self, other: &Self) -> bool {
        self.resolved_default.is_some()
            && other.resolved_default.is_some()
            && self.resolved_default != other.resolved_default
            && self.same_non_gradient_definition(other)
            && self.gradient_options() == other.gradient_options()
    }

    fn same_non_gradient_definition(&self, other: &Self) -> bool {
        self.kind() == other.kind()
            && self.ticks == other.ticks
            && self.get_center().map(f64::to_bits) == other.get_center().map(f64::to_bits)
            && self.normalization == other.normalization
            && self.extremes == other.extremes
            && self.alpha_range == other.alpha_range
    }

    /// Clone the resolved selection without retaining user normalization callbacks.
    pub(crate) fn without_callbacks(&self) -> Self {
        let mut cloned = self.clone();
        if matches!(cloned.normalization, Normalization::Function(_)) {
            cloned.normalization = Normalization::Linear;
        }
        cloned
    }
    /// Replace a diverging center; reject non-diverging kind or an excluding exact domain.
    pub fn center(mut self, value: f64) -> Result<Self> {
        let ContinuousSelection::Diverging { center, .. } = &mut self.selection else {
            return Err(invalid("only diverging scales have a center"));
        };
        *center = zero(value);
        self.validate()?;
        Ok(self)
    }
    /// Install generated component stops without re-validating the scalar
    /// domain (which may evaluate an authored normalization).
    pub(crate) fn with_component_stops(
        mut self,
        stops: impl IntoIterator<Item = ColorStop>,
    ) -> Result<Self> {
        let cyclic = self.kind() == ContinuousScaleKind::Cyclic;
        match &mut self.selection {
            ContinuousSelection::Diverging { gradient, .. } => {
                *gradient = Some(DivergingGradient::with_options(
                    stops,
                    ColorSpace::Srgb,
                    HueDirection::Shorter,
                    GamutPolicy::ClipRgb,
                )?);
            }
            ContinuousSelection::Sequential(gradient)
            | ContinuousSelection::Binned(gradient)
            | ContinuousSelection::Cyclic(gradient) => {
                *gradient = Some(SequentialGradient::with_options(
                    stops,
                    ColorSpace::Srgb,
                    HueDirection::Shorter,
                    GamutPolicy::ClipRgb,
                    cyclic,
                )?);
            }
        }
        Ok(self)
    }

    /// Materialize only the authored Theme fallback for mounted compatibility
    /// checks. No color or normalization evaluation takes place here.
    pub(crate) fn apply_component_theme_lock(&mut self, owner: &ColorScales) {
        match &mut self.selection {
            ContinuousSelection::Diverging { gradient, .. } => {
                if gradient.is_none() && owner.diverging_is_explicit() {
                    *gradient = Some(owner.get_diverging().clone());
                }
            }
            ContinuousSelection::Sequential(gradient) | ContinuousSelection::Binned(gradient) => {
                if gradient.is_none() && owner.sequential_is_explicit() {
                    *gradient = Some(owner.get_sequential().clone());
                }
            }
            ContinuousSelection::Cyclic(gradient) => {
                if gradient.is_none() && owner.sequential_is_explicit() {
                    *gradient = Some(owner.get_sequential().clone().with_cyclic(true));
                }
            }
        }
    }

    /// Replace the optional sequential gradient; reject a diverging selection.
    ///
    /// Accepts [`SequentialGradient`], `Some(SequentialGradient)`, or `None` (owner default).
    pub fn sequential_gradient(
        mut self,
        value: impl Into<Option<SequentialGradient>>,
    ) -> Result<Self> {
        let value = value.into();
        match &mut self.selection {
            ContinuousSelection::Sequential(gradient) | ContinuousSelection::Binned(gradient) => {
                *gradient = value;
            }
            ContinuousSelection::Cyclic(gradient) => {
                *gradient = value.map(|g| g.with_cyclic(true));
            }
            ContinuousSelection::Diverging { .. } => {
                return Err(invalid("diverging scale cannot take a sequential gradient"));
            }
        }
        self.validate()?;
        Ok(self)
    }
    /// Replace the optional diverging gradient; reject a non-diverging selection.
    ///
    /// Accepts [`DivergingGradient`], `Some(DivergingGradient)`, or `None` (owner default).
    pub fn diverging_gradient(
        mut self,
        value: impl Into<Option<DivergingGradient>>,
    ) -> Result<Self> {
        let ContinuousSelection::Diverging { gradient, .. } = &mut self.selection else {
            return Err(invalid(
                "non-diverging scale cannot take a diverging gradient",
            ));
        };
        *gradient = value.into();
        self.validate()?;
        Ok(self)
    }
    /// Replace the scalar normalization (`22`).
    pub fn normalization(mut self, norm: Normalization) -> Result<Self> {
        norm.validate_log_parameters()?;
        self.normalization = norm;
        if !self.has_physical_parameters() {
            self.reference = None;
            self.reference_relation = None;
        }
        self.validate()?;
        Ok(self)
    }
    /// Replace `under`, `over`, and `missing` color overrides (`22`).
    #[must_use]
    pub fn extremes(mut self, extremes: ColorExtremes) -> Self {
        self.extremes = extremes;
        self
    }
    /// Set an optional RGBA alpha ramp `(alpha_at_0, alpha_at_1)` (used for full-paint
    /// consumers and `ComponentColorScale::combine` alpha products, `22a`).
    ///
    /// Accepts `(f64, f64)`, `Some((f64, f64))`, or `None` (opaque).
    pub fn alpha_range(mut self, range: impl Into<Option<(f64, f64)>>) -> Result<Self> {
        if let Some((a0, a1)) = range.into() {
            let v0 = crate::alpha::validated_alpha(a0)?;
            let v1 = crate::alpha::validated_alpha(a1)?;
            self.alpha_range = Some((v0, v1));
        } else {
            self.alpha_range = None;
        }
        Ok(self)
    }
    /// Convenience: set a constant RGBA alpha `(a, a)` on this continuous scale.
    pub fn fixed_alpha(self, alpha: f64) -> Result<Self> {
        self.alpha_range(Some((alpha, alpha)))
    }
    /// Direct lookup when both an explicit gradient and an explicit domain are attached.
    pub fn map_value(&self, value: Option<f64>) -> Result<Color> {
        let Some(dom) = self.get_domain() else {
            return Err(invalid(
                "ContinuousColorScale::map_value requires an explicit domain",
            ));
        };
        let resolved = super::ContinuousColors::selected(dom.as_pair(), self)?;
        resolved.color_rgba(value)
    }
    pub(crate) fn stops(&self) -> Result<&[ColorStop]> {
        match &self.selection {
            ContinuousSelection::Sequential(Some(gradient))
            | ContinuousSelection::Cyclic(Some(gradient))
            | ContinuousSelection::Binned(Some(gradient)) => Ok(gradient.stops()),
            ContinuousSelection::Diverging {
                gradient: Some(gradient),
                ..
            } => Ok(gradient.stops()),
            _ => Err(Error::Render(
                "prepared continuous selection has no retained gradient".into(),
            )),
        }
    }
    pub(crate) fn gradient_options(&self) -> (ColorSpace, HueDirection, GamutPolicy, bool) {
        if let Some(g) = self.get_sequential_gradient() {
            (g.space(), g.hue_direction(), g.gamut(), g.is_cyclic())
        } else if let Some(g) = self.get_diverging_gradient() {
            (g.space(), g.hue_direction(), g.gamut(), false)
        } else {
            (
                ColorSpace::Oklab,
                HueDirection::Shorter,
                GamutPolicy::ReduceChroma,
                matches!(self.selection, ContinuousSelection::Cyclic(_)),
            )
        }
    }
}

#[cfg(test)]
mod tests;
