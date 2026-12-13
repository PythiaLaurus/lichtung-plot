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
            let dom = ColorDomain::exact(center, center)?;
            self.get_normalization().validate_domain(dom.as_pair())?;
            return Ok(dom);
        }
        let minimum = center - radius;
        let maximum = center + radius;
        if !minimum.is_finite() || !maximum.is_finite() || minimum >= center || maximum <= center {
            return Err(Error::Data(format!("{family}: symmetric diverging domain around center {center} exceeds finite f64 bounds; set explicit color limits containing the center").into()));
        }
        let dom = ColorDomain::exact(minimum, maximum)?;
        self.get_normalization().validate_domain(dom.as_pair())?;
        Ok(dom)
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

/// Discrete `(f0, f1, rgb)` segment for a `Normalization::Binned` colorbar guide.
pub(crate) type BinnedGuideBlock = (f64, f64, (u8, u8, u8));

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
            let c = if norm.is_linear() {
                normalized_fraction(pair, center)?
            } else {
                norm.normalize_unclamped(pair, center)?.clamp(0.0, 1.0)
            };
            // A domain endpoint can still be interior to the gradient.
            // Discard a branch only at an actual gradient endpoint.
            let at_low = center.to_bits() == pair.0.to_bits() && c == 0.0;
            let at_high = center.to_bits() == pair.1.to_bits() && c.to_bits() == 1.0_f64.to_bits();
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

    pub(crate) fn domain(&self) -> (f64, f64) {
        self.domain.as_pair()
    }

    pub(crate) fn validate_input(&self, value: f64) -> Result<(), Error> {
        self.normalization.validate_input(value)
    }

    pub(crate) fn missing_color(&self) -> Option<Color> {
        self.extremes.missing
    }

    /// Return a strictly callback-free clone safe to store inside a frozen `Output`.
    ///
    /// Built-in normalizations are already pure data and clone directly.
    /// `Normalization::Function` is frozen once into `Normalization::ControlPoints`
    /// by pinning unique in-domain observed samples (when compact) plus adaptive midpoint
    /// subdivision over `[lo, hi]` so replay invokes zero user callbacks.
    pub(crate) fn freeze_without_callbacks(&self, observed: &[Option<f64>]) -> Result<Self, Error> {
        const UNIFORM_SEEDS: usize = 64;
        const MAX_DEPTH: u8 = 12;
        const TOL: f64 = 0.05 / 255.0;
        const MAX_POINTS: usize = 16_384;
        type IntervalTask = ((f64, f64), (f64, f64), u8);

        if self.normalization.is_portable() {
            return Ok(self.clone());
        }
        let domain = self.domain();
        let (lo, hi) = domain;
        if lo.to_bits() == hi.to_bits() {
            let mut frozen = self.clone();
            frozen.normalization = Normalization::Linear;
            return Ok(frozen);
        }
        let mut xs: Vec<f64> = Vec::new();
        xs.push(lo);
        xs.push(hi);
        for i in 1..UNIFORM_SEEDS {
            #[expect(clippy::cast_precision_loss, reason = "small seed index <= 64")]
            let frac = i as f64 / UNIFORM_SEEDS as f64;
            xs.push(lo + (hi - lo) * frac);
        }
        let mut unique_obs: Vec<f64> = Vec::new();
        for &v in observed.iter().flatten() {
            if v > lo && v < hi && v.is_finite() {
                unique_obs.push(v);
            }
        }
        unique_obs.sort_by(f64::total_cmp);
        unique_obs.dedup_by(|a, b| a.to_bits() == b.to_bits());
        if unique_obs.len() <= 2048 {
            xs.extend(unique_obs);
        }
        xs.sort_by(f64::total_cmp);
        xs.dedup_by(|a, b| a.to_bits() == b.to_bits());

        let eval_t = |x: f64| -> Result<f64, Error> {
            let t = self.normalization.normalize_unclamped(domain, x)?;
            if !t.is_finite() {
                return Err(Error::Data(
                    format!("custom normalization returned non-finite position {t} at {x}").into(),
                ));
            }
            Ok(t.clamp(0.0, 1.0))
        };

        let mut pairs: Vec<(f64, f64)> = Vec::with_capacity(xs.len());
        for x in xs {
            crate::operation::checkpoint()?;
            pairs.push((x, eval_t(x)?));
        }
        let mut refined: Vec<(f64, f64)> = Vec::new();
        let mut stack: Vec<IntervalTask> = Vec::new();
        for win in pairs.windows(2) {
            stack.push((win[0], win[1], 0));
            while let Some((p0, p1, depth)) = stack.pop() {
                let mid_x = 0.5 * (p0.0 + p1.0);
                if depth < MAX_DEPTH
                    && mid_x > p0.0
                    && mid_x < p1.0
                    && refined.len() + stack.len() < MAX_POINTS
                {
                    let mid_t = eval_t(mid_x)?;
                    let linear_t = 0.5 * (p0.1 + p1.1);
                    if (mid_t - linear_t).abs() > TOL {
                        let pm = (mid_x, mid_t);
                        stack.push((pm, p1, depth + 1));
                        stack.push((p0, pm, depth + 1));
                        continue;
                    }
                }
                refined.push(p0);
            }
        }
        if let Some(&last) = pairs.last() {
            refined.push(last);
        }
        let mut values = Vec::with_capacity(refined.len());
        let mut positions = Vec::with_capacity(refined.len());
        for (x, t) in refined {
            values.push(x);
            positions.push(t);
        }
        let mut frozen = self.clone();
        frozen.normalization = Normalization::ControlPoints {
            values: values.into(),
            positions: positions.into(),
        };
        Ok(frozen)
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

    /// Discrete `(f0, f1, rgb)` blocks for `Normalization::Binned` colorbars, preserving exact
    /// jump boundaries without emitting duplicate SVG gradient offsets.
    pub(crate) fn binned_blocks(&self) -> Result<Option<Vec<BinnedGuideBlock>>, Error> {
        let Normalization::Binned { boundaries, .. } = &self.normalization else {
            return Ok(None);
        };
        let n_bins = boundaries.len().saturating_sub(1);
        if n_bins == 0 {
            return Ok(None);
        }
        let domain = (boundaries[0], boundaries[n_bins]);
        let mut blocks = Vec::with_capacity(n_bins);
        for b in 0..n_bins {
            #[expect(clippy::cast_precision_loss, reason = "discrete bin index")]
            let frac = if n_bins == 1 {
                0.5
            } else {
                b as f64 / (n_bins - 1) as f64
            };
            let rgb = self.gradient.at(frac)?.as_rgb();
            let o0 = normalized_fraction(domain, boundaries[b])?;
            let o1 = normalized_fraction(domain, boundaries[b + 1])?;
            blocks.push((o0, o1, rgb));
        }
        Ok(Some(blocks))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "preserves exact semantic and observed stops, handles binned ramps safely, and adaptively subdivides non-sRGB spaces"
    )]
    pub(crate) fn guide_stops(&self, observed: &[f64]) -> Result<Vec<GradientStop>, Error> {
        use crate::render::coordinates::{CanonicalCoordinate, CoordinatePrecision};

        let domain = self.domain();
        let constant = domain.0.total_cmp(&domain.1).is_eq();
        let span = self.normalization.guide_span(domain)?;
        let cropped;
        let gradient = if !constant && (span.0 > 0.0 || span.1 < 1.0) {
            cropped = self.gradient.truncated(span.0, span.1)?;
            &cropped
        } else {
            &self.gradient
        };
        let midpoint = constant.then(|| self.color(domain.0)).transpose()?;
        if let Some(blocks) = self.binned_blocks()? {
            if !constant {
                // Strictly ascending millionths-precision stops so callers passing guide_stops
                // to validate_linear_gradient never fail on duplicate interior boundaries.
                // Continuous legend rendering draws exact discrete rectangles via binned_blocks().
                let mut stepped: Vec<(i64, GradientStop)> = Vec::with_capacity(blocks.len() * 2);
                let mut last_units = -1_i64;
                for (b_idx, &(o0, o1, rgb)) in blocks.iter().enumerate() {
                    let c0 = CanonicalCoordinate::from_f64(
                        o0,
                        CoordinatePrecision::Millionths,
                        "binned guide stop start",
                    )?;
                    let u0 = if b_idx == 0 {
                        c0.units()
                    } else {
                        c0.units().max(last_units + 1)
                    };
                    let c1 = CanonicalCoordinate::from_f64(
                        o1,
                        CoordinatePrecision::Millionths,
                        "binned guide stop end",
                    )?;
                    let max_end = if b_idx + 1 == blocks.len() {
                        1_000_000
                    } else {
                        c1.units().saturating_sub(1)
                    };
                    if u0 <= 1_000_000 {
                        #[expect(clippy::cast_precision_loss, reason = "millionths <= 1_000_000")]
                        let f0 = u0 as f64 / 1_000_000.0;
                        stepped.push((u0, GradientStop::new(f0, rgb)));
                        last_units = u0;
                    }
                    if max_end > last_units && max_end <= 1_000_000 {
                        #[expect(clippy::cast_precision_loss, reason = "millionths <= 1_000_000")]
                        let f1 = max_end as f64 / 1_000_000.0;
                        stepped.push((max_end, GradientStop::new(f1, rgb)));
                        last_units = max_end;
                    }
                }
                if stepped.len() == 1 {
                    let rgb = stepped[0].1.color;
                    stepped.push((1_000_000, GradientStop::new(1.0, rgb)));
                }
                return Ok(stepped.into_iter().map(|(_, s)| s).collect());
            }
        }
        let mut required_candidates = Vec::new();
        let mut push_req = |stop: GradientStop| -> Result<(), Error> {
            let canonical = CanonicalCoordinate::from_f64(
                stop.offset,
                CoordinatePrecision::Millionths,
                "continuous guide stop offset",
            )?;
            required_candidates.push((
                canonical.units(),
                GradientStop::new(canonical.value(), stop.color),
            ));
            Ok(())
        };
        if let Some(color) = midpoint {
            push_req(GradientStop::new(0.0, color.as_rgb()))?;
            push_req(GradientStop::new(1.0, color.as_rgb()))?;
        } else {
            for stop in gradient.stops() {
                push_req(stop.backend_stop())?;
            }
            for &value in observed {
                match self.normalization.normalize(domain, Some(value))? {
                    NormalizedSample::Fraction(position)
                        if position >= span.0 && position <= span.1 =>
                    {
                        let offset = normalized_fraction(span, position)?;
                        let color = self.color(value)?;
                        push_req(GradientStop::new(offset, color.as_rgb()))?;
                    }
                    NormalizedSample::Fraction(_)
                    | NormalizedSample::Under
                    | NormalizedSample::Over
                    | NormalizedSample::Missing => {}
                }
            }
        }
        crate::data::source::sort_source_by(&mut required_candidates, |left, right| {
            left.0.cmp(&right.0)
        })?;
        let mut selected: Vec<(i64, GradientStop)> = Vec::new();
        crate::data::source::reserve_source(&mut selected, required_candidates.len())?;
        let mut previous = None;
        for (units, stop) in required_candidates {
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
            selected.push((units, stop));
        }
        // Adaptively subdivide every non-sRGB color space (including Oklab) so linear-sRGB SVG
        // `<linearGradient>` matches exact `gradient.at(t)` within <= 0.5/255 per channel without
        // colliding against already-pinned semantic or observed stops.
        if !constant && (gradient.space() != ColorSpace::Srgb || gradient.has_composite_eval()) {
            let mut occupied: std::collections::HashSet<i64> =
                selected.iter().map(|(u, _)| *u).collect();
            let mut synthetic: Vec<(i64, GradientStop)> = Vec::new();
            let sem_stops = gradient.stops();
            for win in sem_stops.windows(2) {
                let t0 = win[0].offset();
                let t1 = win[1].offset();
                let c0 = gradient.at(t0)?.as_rgb();
                let c1 = gradient.at(t1)?.as_rgb();
                subdivide_guide_interval(
                    gradient,
                    t0,
                    c0,
                    t1,
                    c1,
                    0,
                    &mut occupied,
                    &mut synthetic,
                )?;
            }
            if !synthetic.is_empty() {
                selected.extend(synthetic);
                crate::data::source::sort_source_by(&mut selected, |left, right| {
                    left.0.cmp(&right.0)
                })?;
            }
        }
        Ok(selected.into_iter().map(|(_, s)| s).collect())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive midpoint subdivision tracking endpoints, RGB values, depth, and millionth slot deduplication"
)]
fn subdivide_guide_interval(
    gradient: &SequentialGradient,
    t0: f64,
    c0: (u8, u8, u8),
    t1: f64,
    c1: (u8, u8, u8),
    depth: u8,
    occupied: &mut std::collections::HashSet<i64>,
    out: &mut Vec<(i64, GradientStop)>,
) -> Result<(), Error> {
    use crate::render::coordinates::{CanonicalCoordinate, CoordinatePrecision};
    if depth >= 7 || (t1 - t0) <= 2e-6 {
        return Ok(());
    }
    let tm = f64::midpoint(t0, t1);
    let cm = gradient.at(tm)?.as_rgb();
    let max_err = [
        (f64::from(cm.0) - f64::midpoint(f64::from(c0.0), f64::from(c1.0))).abs(),
        (f64::from(cm.1) - f64::midpoint(f64::from(c0.1), f64::from(c1.1))).abs(),
        (f64::from(cm.2) - f64::midpoint(f64::from(c0.2), f64::from(c1.2))).abs(),
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);
    // For curved hue paths at depth 0/1 also inspect quarter points so symmetric S-curves don't hide error.
    let need_split = if max_err > 0.5 {
        true
    } else if depth < 2 {
        let tq = f64::midpoint(t0, tm);
        let cq = gradient.at(tq)?.as_rgb();
        let q_err = [
            (f64::from(cq.0) - (0.75 * f64::from(c0.0) + 0.25 * f64::from(c1.0))).abs(),
            (f64::from(cq.1) - (0.75 * f64::from(c0.1) + 0.25 * f64::from(c1.1))).abs(),
            (f64::from(cq.2) - (0.75 * f64::from(c0.2) + 0.25 * f64::from(c1.2))).abs(),
        ]
        .into_iter()
        .fold(0.0_f64, f64::max);
        q_err > 0.5
    } else {
        false
    };
    if !need_split {
        return Ok(());
    }
    let canonical = CanonicalCoordinate::from_f64(
        tm,
        CoordinatePrecision::Millionths,
        "adaptive guide stop offset",
    )?;
    if occupied.insert(canonical.units()) {
        out.push((canonical.units(), GradientStop::new(canonical.value(), cm)));
    }
    subdivide_guide_interval(gradient, t0, c0, tm, cm, depth + 1, occupied, out)?;
    subdivide_guide_interval(gradient, tm, cm, t1, c1, depth + 1, occupied, out)
}

fn reserve<T>(values: &mut Vec<T>, count: usize) -> Result<(), Error> {
    crate::operation::check()?;
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Render("cannot reserve resolved color map".into()))
}
