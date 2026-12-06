//! One immutable opaque mapping over prepared raw semantic identities.
//! Prepared family and guide consumers share this opaque mapping.

use super::color_spaces::ColorSpace;
use super::normalization::{ColorExtremes, Normalization, NormalizedSample};
use super::{
    AccentPalette, CategoricalColorScale, Color, ColorDomain, ColorScales, ColorStop,
    ContinuousColorScale, OpaqueColor, PaletteCapacity, QualitativePalette, SequentialGradient,
};
use crate::font::canonical::OperationContext;
use crate::numeric::mapping::normalized_fraction;
use crate::render::backend::GradientStop;
use crate::Error;

type Rgb = (u8, u8, u8);

impl ContinuousColorScale {
    pub(crate) fn resolved_in(&self, owner: &ColorScales) -> Result<Self, Error> {
        let mut resolved = match self.kind() {
            super::scale_values::ContinuousScaleKind::Diverging => Self::diverging(
                self.get_center().expect("diverging center"),
                Some(
                    self.get_diverging_gradient()
                        .unwrap_or(owner.get_diverging())
                        .clone(),
                ),
                self.get_domain().cloned(),
            )?,
            super::scale_values::ContinuousScaleKind::Sequential => Self::sequential(
                Some(
                    self.get_sequential_gradient()
                        .unwrap_or(owner.get_sequential())
                        .clone(),
                ),
                self.get_domain().cloned(),
            )?,
            super::scale_values::ContinuousScaleKind::Cyclic
            | super::scale_values::ContinuousScaleKind::Binned => {
                let g = self
                    .get_sequential_gradient()
                    .unwrap_or(owner.get_sequential())
                    .clone();
                self.clone().sequential_gradient(Some(g))?
            }
        };
        resolved = resolved.normalization(self.get_normalization().clone())?;
        resolved = resolved.extremes(self.get_extremes());
        resolved = resolved.alpha_range(self.get_alpha_range())?;
        Ok(resolved)
    }

    pub(crate) fn prepared_domain(
        &self,
        values: &[f64],
        family: &str,
    ) -> Result<ColorDomain, Error> {
        for &value in values {
            self.get_normalization().validate_input(value)?;
        }
        if let Some(domain) = self.get_domain() {
            self.get_normalization().validate_domain(domain.as_pair())?;
            return Ok(domain.clone());
        }
        let (minimum, maximum) = crate::data::min_max(values.iter().copied(), family)?;
        let Some(center) = self.get_center() else {
            let dom = ColorDomain::exact(minimum, maximum)?;
            self.get_normalization().validate_domain(dom.as_pair())?;
            return Ok(dom);
        };
        let mut radius = 0.0_f64;
        for value in values {
            let distance = if *value >= center {
                *value - center
            } else {
                center - *value
            };
            if !distance.is_finite() {
                return Err(Error::Data(format!("{family}: cannot form a finite symmetric diverging domain around center {center}; set explicit color limits containing the center").into()));
            }
            radius = radius.max(distance);
        }
        if radius == 0.0 {
            return ColorDomain::exact(center, center);
        }
        let minimum = center - radius;
        let maximum = center + radius;
        if !minimum.is_finite() || !maximum.is_finite() || minimum >= center || maximum <= center {
            return Err(Error::Data(format!("{family}: symmetric diverging domain around center {center} exceeds finite f64 bounds; set explicit color limits containing the center").into()));
        }
        ColorDomain::exact(minimum, maximum)
    }
}

#[derive(Debug, Default)]
pub(crate) struct PaletteCache {
    entries: Vec<CachedPalette>,
}

#[derive(Debug)]
struct CachedPalette {
    seeds: Vec<OpaqueColor>,
    colors: Vec<OpaqueColor>,
}

impl QualitativePalette {
    pub(crate) fn validate_capacity(&self, required: usize) -> Result<(), Error> {
        if self.capacity() == PaletteCapacity::Fixed && self.colors().len() < required {
            return Err(Error::Data(
                format!(
                    "fixed categorical palette has {} colors for {required} used identities",
                    self.colors().len(),
                )
                .into(),
            ));
        }
        Ok(())
    }

    fn extend_categorical_palette(
        &self,
        requested: usize,
        resources: &OperationContext,
    ) -> Result<Vec<OpaqueColor>, Error> {
        if requested <= self.colors().len() {
            return super::color::extend_palette(self.colors(), requested);
        }
        let mut cache = resources
            .palette_cache
            .lock()
            .map_err(|_| Error::Render("resolved palette cache synchronization failed".into()))?;
        for entry in &mut cache.entries {
            if entry.seeds.len() != self.colors().len() {
                continue;
            }
            let mut matching = true;
            for (cached, current) in entry.seeds.iter().zip(self.colors()) {
                if cached != current {
                    matching = false;
                    break;
                }
            }
            if !matching {
                continue;
            }
            if requested <= entry.colors.len() {
                return super::color::extend_palette(&entry.colors, requested);
            }
            let result = super::color::extend_palette(self.colors(), requested)?;
            let mut retained = Vec::new();
            reserve(&mut retained, result.len())?;
            retained.extend_from_slice(&result);
            entry.colors = retained;
            return Ok(result);
        }
        let result = super::color::extend_palette(self.colors(), requested)?;
        let mut seeds = Vec::new();
        reserve(&mut seeds, self.colors().len())?;
        seeds.extend_from_slice(self.colors());
        let mut colors = Vec::new();
        reserve(&mut colors, result.len())?;
        colors.extend_from_slice(&result);

        reserve(&mut cache.entries, 1)?;
        cache.entries.push(CachedPalette { seeds, colors });
        Ok(result)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CategoryColors {
    identities: Vec<crate::data::category::CategoryKey>,
    colors: Vec<OpaqueColor>,
}

impl CategoryColors {
    pub(crate) fn resolve_domain(
        domain: &crate::data::category::CategoryDomain,
        palette: &QualitativePalette,
        exact: Option<&CategoricalColorScale>,
        resources: &OperationContext,
    ) -> Result<Self, Error> {
        let identities =
            crate::data::source::collect_source(domain.ordered.iter().cloned().map(Ok))?;
        let count = identities.len();
        let selected = exact
            .cloned()
            .unwrap_or_else(|| CategoricalColorScale::from_palette(palette.clone()));
        let colors = if let Some(exact) = selected.map() {
            let mut colors = Vec::new();
            reserve(&mut colors, count)?;
            for identity in &identities {
                colors.push(identity.mapped_color(exact)?);
            }
            colors
        } else {
            let palette = selected.palette().expect("validated palette selection");
            match palette.capacity() {
                PaletteCapacity::Fixed => {
                    let seeds = palette.colors();
                    palette.validate_capacity(count)?;
                    let mut colors = Vec::new();
                    reserve(&mut colors, count)?;
                    colors.extend_from_slice(&seeds[..count]);
                    colors
                }
                PaletteCapacity::Extendable => {
                    palette.extend_categorical_palette(count, resources)?
                }
            }
        };
        Ok(Self { identities, colors })
    }

    pub(crate) fn color(&self, raw_identity: &str) -> Result<Rgb, Error> {
        for (index, identity) in self.identities.iter().enumerate() {
            if identity.as_ref().value == raw_identity {
                return Ok(self.colors[index].as_rgb());
            }
        }
        Err(Error::Data(
            format!(
            "used categorical color identity {raw_identity:?} is absent from the prepared domain"
        )
            .into(),
        ))
    }

    #[cfg(test)]
    pub(crate) fn colors(&self) -> &[OpaqueColor] {
        &self.colors
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AccentColors {
    colors: Vec<OpaqueColor>,
}

impl AccentColors {
    pub(crate) fn resolve(palette: &AccentPalette, slots: usize) -> Result<Self, Error> {
        Ok(Self {
            colors: super::color::extend_palette(palette.seeds(), slots)?,
        })
    }

    pub(crate) fn color(&self, slot: usize) -> Result<Rgb, Error> {
        self.colors
            .get(slot)
            .copied()
            .map(OpaqueColor::as_rgb)
            .ok_or_else(|| {
                Error::Render("undeclared accent slot is not part of this resolved plot".into())
            })
    }
}

/// One prepared numeric domain, normalization, extreme overrides, alpha ramp,
/// and ordered opaque stops, shared by marks and their guide.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContinuousColors {
    domain: ColorDomain,
    gradient: SequentialGradient,
    neutral: Option<(f64, OpaqueColor)>,
    normalization: Normalization,
    extremes: ColorExtremes,
    alpha_range: Option<(f64, f64)>,
}

impl ContinuousColors {
    pub(crate) fn same(&self, other: &Self) -> bool {
        if self.domain != other.domain
            || self.neutral != other.neutral
            || self.normalization != other.normalization
            || self.extremes != other.extremes
            || self.alpha_range != other.alpha_range
        {
            return false;
        }
        self.gradient.same_in(&other.gradient)
    }

    pub(crate) fn selected(
        domain: (f64, f64),
        selection: &ContinuousColorScale,
    ) -> Result<Self, Error> {
        let domain = ColorDomain::exact(domain.0, domain.1)?;
        let pair = domain.as_pair();
        let norm = selection.get_normalization().clone();
        norm.validate_domain(pair)?;
        let extremes = selection.get_extremes();
        let alpha_range = selection.get_alpha_range();
        let (space, hue_direction, gamut, cyclic) = selection.gradient_options();
        let semantic = selection.stops()?;
        let Some(center) = selection.get_center() else {
            return Ok(Self {
                domain,
                gradient: SequentialGradient::with_options(
                    semantic.iter().copied(),
                    space,
                    hue_direction,
                    gamut,
                    cyclic,
                )?,
                neutral: None,
                normalization: norm,
                extremes,
                alpha_range,
            });
        };
        if center < pair.0 || center > pair.1 {
            return Err(Error::Data(
                "diverging color domain must contain its finite center".into(),
            ));
        }
        let neutral = selection
            .get_diverging_gradient()
            .expect("validated diverging selection")
            .neutral();
        let mut stops = Vec::new();
        crate::data::source::reserve_source(&mut stops, semantic.len())?;
        if pair.0.to_bits() == pair.1.to_bits() {
            stops.push(ColorStop::new(0.0, neutral)?);
            stops.push(ColorStop::new(1.0, neutral)?);
        } else {
            let at_low = center.to_bits() == pair.0.to_bits();
            let at_high = center.to_bits() == pair.1.to_bits();
            let c = if norm.is_linear() {
                normalized_fraction(pair, center)?
            } else {
                norm.normalize_unclamped(pair, center)?.clamp(0.0, 1.0)
            };
            if !(at_low || at_high || c > 0.0 && c < 1.0) {
                return Err(Error::Data(
                    "diverging center has no representable gradient stop".into(),
                ));
            }
            for stop in semantic {
                let u = stop.offset();
                if (at_low && u < 0.5) || (at_high && u > 0.5) {
                    continue;
                }
                let offset = if at_low {
                    (u - 0.5) * 2.0
                } else if at_high {
                    u * 2.0
                } else if u == 0.0 {
                    0.0
                } else if u.to_bits() == 0.5_f64.to_bits() {
                    c
                } else if u.to_bits() == 1.0_f64.to_bits() {
                    1.0
                } else if u < 0.5 {
                    (u * 2.0) * c
                } else {
                    c + ((u - 0.5) * 2.0) * (1.0 - c)
                };
                stops.push(ColorStop::new(offset, stop.color())?);
            }
        }
        Ok(Self {
            domain,
            gradient: SequentialGradient::with_options(stops, space, hue_direction, gamut, false)?,
            neutral: Some((center, neutral)),
            normalization: norm,
            extremes,
            alpha_range,
        })
    }

    pub(crate) fn stops(&self) -> &[ColorStop] {
        self.gradient.stops()
    }

    pub(crate) fn domain(&self) -> (f64, f64) {
        self.domain.as_pair()
    }

    pub(crate) fn validate_input(&self, value: f64) -> Result<(), Error> {
        self.normalization.validate_input(value)
    }

    pub(crate) fn missing_color(&self) -> Option<Color> {
        self.extremes.missing
    }

    pub(crate) fn invert_or_linear(&self, t: f64) -> Result<f64, Error> {
        let (lo, hi) = self.domain();
        match &self.normalization {
            Normalization::Binned { .. } => Ok(lo + (hi - lo) * t),
            other => other.inverse((lo, hi), t),
        }
    }

    fn apply_alpha(&self, rgb: OpaqueColor, fraction: f64) -> Result<Color, Error> {
        let Some((a0, a1)) = self.alpha_range else {
            return Ok(rgb.into());
        };
        let a = (a0 + (a1 - a0) * fraction.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        Color::from(rgb).alpha(a)
    }

    /// Evaluate the complete RGBA color for an optional scalar observation,
    /// validating normalization math domain and applying `under` / `over` / `missing` overrides.
    pub(crate) fn color_rgba(&self, value: Option<f64>) -> Result<Color, Error> {
        match self.normalization.normalize(self.domain(), value)? {
            NormalizedSample::Missing => Ok(self.extremes.missing.unwrap_or(Color::TRANSPARENT)),
            NormalizedSample::Under => {
                if let Some(c) = self.extremes.under {
                    Ok(c)
                } else {
                    self.apply_alpha(self.gradient.at(0.0)?, 0.0)
                }
            }
            NormalizedSample::Over => {
                if let Some(c) = self.extremes.over {
                    Ok(c)
                } else {
                    self.apply_alpha(self.gradient.at(1.0)?, 1.0)
                }
            }
            NormalizedSample::Fraction(fraction) => {
                if let (Some(v), Some((center, neutral))) = (value, self.neutral) {
                    if v.to_bits() == center.to_bits() || (v == 0.0 && center == 0.0) {
                        return self.apply_alpha(neutral, fraction);
                    }
                }
                let rgb = self.gradient.at(fraction)?;
                self.apply_alpha(rgb, fraction)
            }
        }
    }

    pub(crate) fn color(&self, value: f64) -> Result<OpaqueColor, Error> {
        let c = self.color_rgba(Some(value))?;
        Ok(OpaqueColor::rgb(c.red(), c.green(), c.blue()))
    }

    /// Freeze a backend-interpolated gradient that contains every representable
    /// observed mark color as an exact stop, under the backend's six-decimal
    /// offset spelling. Distinct colors at one spelled position must refuse.
    #[expect(
        clippy::too_many_lines,
        reason = "handles constant, binned discrete steps, dense nonlinear sampling, and 6-decimal collision rejection"
    )]
    pub(crate) fn guide_stops(&self, observed: &[f64]) -> Result<Vec<GradientStop>, Error> {
        use crate::render::coordinates::{CanonicalCoordinate, CoordinatePrecision};

        let domain = self.domain();
        let constant = domain.0.total_cmp(&domain.1).is_eq();
        let midpoint = constant.then(|| self.color(domain.0)).transpose()?;
        let dense_samples: usize = if !constant
            && (self.gradient.space() != ColorSpace::Oklab || !self.normalization.is_linear())
            && !matches!(self.normalization, Normalization::Binned { .. })
        {
            32
        } else {
            0
        };
        let capacity = if constant {
            2
        } else if let Normalization::Binned { boundaries, .. } = &self.normalization {
            (boundaries.len() - 1) * 2
        } else {
            self.stops()
                .len()
                .checked_add(observed.len())
                .and_then(|n| n.checked_add(dense_samples + 1))
                .ok_or_else(|| Error::Render("continuous guide stop count overflowed".into()))?
        };
        let mut candidates = Vec::new();
        crate::data::source::reserve_source(&mut candidates, capacity)?;
        let mut push = |stop: GradientStop| -> Result<(), Error> {
            let canonical = CanonicalCoordinate::from_f64(
                stop.offset,
                CoordinatePrecision::Millionths,
                "continuous guide stop offset",
            )?;
            candidates.push((
                canonical.units(),
                GradientStop::new(canonical.value(), stop.color),
            ));
            Ok(())
        };
        if let Some(color) = midpoint {
            push(GradientStop::new(0.0, color.as_rgb()))?;
            push(GradientStop::new(1.0, color.as_rgb()))?;
        } else if let Normalization::Binned { boundaries, .. } = &self.normalization {
            // Discrete block stops along normalized bin extents without smooth ramps across jumps.
            let n_bins = boundaries.len() - 1;
            let lo = boundaries[0];
            let span = (boundaries[n_bins] - lo).max(f64::MIN_POSITIVE);
            let mut stepped = Vec::with_capacity(n_bins * 2);
            for b in 0..n_bins {
                #[expect(clippy::cast_precision_loss, reason = "discrete bin index")]
                let frac = if n_bins == 1 {
                    0.5
                } else {
                    b as f64 / (n_bins - 1) as f64
                };
                let rgb = self.gradient.at(frac)?.as_rgb();
                let o0 = ((boundaries[b] - lo) / span).clamp(0.0, 1.0);
                let o1 = ((boundaries[b + 1] - lo) / span).clamp(0.0, 1.0);
                stepped.push(GradientStop::new(o0, rgb));
                stepped.push(GradientStop::new(o1, rgb));
            }
            return Ok(stepped);
        } else {
            for stop in self.stops() {
                push(stop.backend_stop())?;
            }
            if dense_samples > 0 {
                for i in 1..dense_samples {
                    #[expect(clippy::cast_precision_loss, reason = "small fixed stop count")]
                    let t = i as f64 / dense_samples as f64;
                    let rgb = self.gradient.at(t)?.as_rgb();
                    push(GradientStop::new(t, rgb))?;
                }
            }
            for &value in observed {
                match self.normalization.normalize(domain, Some(value))? {
                    NormalizedSample::Fraction(offset) => {
                        let color = self.color(value)?;
                        push(GradientStop::new(offset, color.as_rgb()))?;
                    }
                    NormalizedSample::Under
                    | NormalizedSample::Over
                    | NormalizedSample::Missing => {
                        // Out-of-domain under/over values keep their own explicit extreme color
                        // without colliding with the in-domain [0, 1] endpoint stop.
                    }
                }
            }
        }
        crate::data::source::sort_source_by(&mut candidates, |left, right| left.0.cmp(&right.0))?;
        let mut selected = Vec::new();
        crate::data::source::reserve_source(&mut selected, candidates.len())?;
        let mut previous = None;
        for (units, stop) in candidates {
            if let Some((last_units, last_color)) = previous {
                if last_units == units {
                    if last_color != stop.color {
                        return Err(Error::Data(
                            "distinct continuous mark colors collapse at one serialized guide offset".into(),
                        ));
                    }
                    continue;
                }
            }
            previous = Some((units, stop.color));
            selected.push(stop);
        }
        Ok(selected)
    }
}

fn reserve<T>(values: &mut Vec<T>, count: usize) -> Result<(), Error> {
    crate::operation::check()?;
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Render("cannot reserve resolved color map".into()))
}
