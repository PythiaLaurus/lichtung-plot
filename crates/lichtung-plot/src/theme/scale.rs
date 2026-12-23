//! Marks and guides share one immutable mapping over prepared raw identities.

use super::color_spaces::ColorSpace;
use super::normalization::{ColorExtremes, Normalization, NormalizedSample};
use super::scale_values::CYCLIC_DEFAULT_STOPS;
use super::{
    AccentPalette, CategoricalColorScale, Color, ColorDomain, ColorScales, ColorStop,
    ContinuousColorScale, OpaqueColor, PaletteCapacity, QualitativePalette, SequentialGradient,
};
use crate::font::canonical::OperationContext;
use crate::numeric::mapping::normalized_fraction;
use crate::render::backend::GradientStop;
use crate::Error;
use std::sync::Arc;

type Rgb = (u8, u8, u8);

impl ContinuousColorScale {
    pub(crate) fn resolved_in(&self, owner: &ColorScales) -> Result<Self, Error> {
        self.resolved_for(owner, super::ContinuousColorRole::Point)
    }

    pub(crate) fn resolved_area_in(&self, owner: &ColorScales) -> Result<Self, Error> {
        self.resolved_for(owner, super::ContinuousColorRole::Area)
    }

    pub(crate) fn resolved_for(
        &self,
        owner: &ColorScales,
        role: super::ContinuousColorRole,
    ) -> Result<Self, Error> {
        use super::scale_values::ContinuousScaleKind;
        let mut resolved_default = None;
        let mut resolved = match self.kind() {
            ContinuousScaleKind::Diverging => {
                let gradient = if let Some(gradient) = self.get_diverging_gradient() {
                    gradient.clone()
                } else {
                    if !owner.diverging_is_explicit() {
                        resolved_default = Some(role);
                    }
                    owner.resolved_diverging(role)?
                };
                Self::diverging(
                    self.get_center().expect("diverging center"),
                    Some(gradient),
                    self.get_domain().cloned(),
                )?
            }
            ContinuousScaleKind::Sequential => {
                let gradient = if let Some(gradient) = self.get_sequential_gradient() {
                    gradient.clone()
                } else {
                    if !owner.sequential_is_explicit() {
                        resolved_default = Some(role);
                    }
                    owner.resolved_sequential(role)?
                };
                Self::sequential(Some(gradient), self.get_domain().cloned())?
            }
            kind @ (ContinuousScaleKind::Cyclic | ContinuousScaleKind::Binned) => {
                let gradient = if let Some(gradient) = self.get_sequential_gradient() {
                    gradient.clone()
                } else if kind == ContinuousScaleKind::Cyclic && !owner.sequential_is_explicit() {
                    resolved_default = Some(role);
                    SequentialGradient::new(CYCLIC_DEFAULT_STOPS)?
                } else {
                    if !owner.sequential_is_explicit() {
                        resolved_default = Some(role);
                    }
                    owner.resolved_sequential(role)?
                };
                self.clone().sequential_gradient(Some(gradient))?
            }
        };
        resolved.ticks.clone_from(&self.ticks);
        resolved = resolved.normalization(self.get_normalization().clone())?;
        resolved = resolved.extremes(self.get_extremes());
        resolved = resolved.alpha_range(self.get_alpha_range())?;
        resolved.inherit_domain(self);
        Ok(resolved.with_resolved_default(resolved_default))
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
        if values.is_empty() {
            return Err(Error::Data(format!("{family}: no finite observations for the automatic color domain; supply an exact domain").into()));
        }
        let bounds = if let Some((lower, upper)) = self.get_color_range().quantile_probes() {
            let mut sorted = crate::data::source::collect_source(values.iter().copied().map(Ok))?;
            crate::data::source::sort_numeric_source(&mut sorted)?;
            (
                crate::stats::distribution::sorted_quantile(&sorted, lower),
                crate::stats::distribution::sorted_quantile(&sorted, upper),
            )
        } else {
            crate::data::min_max(values.iter().copied(), family)?
        };
        self.automatic_domain(bounds, family)
    }

    pub(crate) fn automatic_domain(
        &self,
        bounds: (f64, f64),
        family: &str,
    ) -> Result<ColorDomain, Error> {
        let (lo, hi) = bounds;
        self.get_normalization().validate_input(lo)?;
        self.get_normalization().validate_input(hi)?;
        let range = self.get_color_range();
        let (minimum, maximum) = match (self.get_center(), range.get_lower(), range.get_upper()) {
            (None, lower, upper) => (lower.unwrap_or(lo), upper.unwrap_or(hi)),
            (Some(c), Some(lower), upper) => (lower, upper.unwrap_or_else(|| hi.max(c))),
            (Some(c), None, Some(upper)) => (lo.min(c), upper),
            (Some(center), None, None) => {
                let radius = (lo - center).abs().max((hi - center).abs());
                let (lower, upper) = (center - radius, center + radius);
                if !radius.is_finite() {
                    return Err(Error::Data(format!("{family}: cannot form a finite symmetric diverging domain around center {center}; set explicit color limits containing the center").into()));
                }
                if !lower.is_finite()
                    || !upper.is_finite()
                    || (radius > 0. && (lower >= center || upper <= center))
                {
                    return Err(Error::Data(format!("{family}: symmetric diverging domain around center {center} exceeds finite f64 bounds; set explicit color limits containing the center").into()));
                }
                (lower, upper)
            }
        };
        let dom = ColorDomain::exact(minimum, maximum)?;
        self.get_normalization().validate_domain(dom.as_pair())?;
        Ok(dom)
    }
}

#[derive(Debug, Default)]
pub(crate) struct PaletteCache {
    entries: Vec<CachedPalette>,
    pub(super) automatic: super::color::categorical::AutomaticPalettes,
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
    colors: Vec<Option<OpaqueColor>>,
    indices: std::collections::HashMap<crate::data::RawKey, usize>,
    token_indices: std::collections::HashMap<Arc<str>, usize>,
    auxiliary_cue: bool,
    position_accent: bool,
}

impl PartialEq for CategoryColors {
    fn eq(&self, other: &Self) -> bool {
        self.identities == other.identities
            && self.colors == other.colors
            && self.auxiliary_cue == other.auxiliary_cue
            && self.position_accent == other.position_accent
    }
}

pub(crate) fn select_automatic_categorical_scale(
    palette: &QualitativePalette,
    requested: usize,
    conditions: &[super::CategoricalConditions],
    operation: &OperationContext,
) -> Result<(CategoricalColorScale, bool), Error> {
    if requested == 0 {
        return Ok((CategoricalColorScale::from_palette(palette.clone()), false));
    }
    let (colors, auxiliary_cue) = super::color::categorical::select_adaptive(
        palette.colors(),
        requested,
        conditions,
        operation,
    )?;
    let resolved: Vec<OpaqueColor> =
        crate::data::source::collect_source(colors.into_iter().map(|color| {
            color.ok_or_else(|| Error::Render("missing automatic categorical color slot".into()))
        }))?;
    Ok((
        CategoricalColorScale::from_palette(QualitativePalette::extendable(resolved)?),
        auxiliary_cue,
    ))
}

impl CategoryColors {
    #[cfg(test)]
    pub(crate) fn resolve_domain(
        domain: &crate::data::category::CategoryDomain,
        palette: &QualitativePalette,
        exact: Option<&CategoricalColorScale>,
        resources: &OperationContext,
    ) -> Result<Self, Error> {
        Self::resolve_domain_active(domain, None, palette, exact, resources)
    }

    /// Resolve one complete ordered domain, requiring map entries only for
    /// the supplied active raw keys while absent shared slots stay unresolved.
    pub(crate) fn resolve_domain_active(
        domain: &crate::data::category::CategoryDomain,
        active: Option<&std::collections::HashSet<crate::data::RawKey>>,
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
                if active.is_none_or(|keys| keys.contains(identity.raw_key())) {
                    colors.push(Some(identity.mapped_color(exact)?));
                } else {
                    colors.push(None);
                }
            }
            colors
        } else {
            let palette = selected.palette().expect("validated palette selection");
            let seeds = match palette.capacity() {
                PaletteCapacity::Fixed => {
                    let seeds = palette.colors();
                    palette.validate_capacity(count)?;
                    seeds[..count].to_vec()
                }
                PaletteCapacity::Extendable => {
                    palette.extend_categorical_palette(count, resources)?
                }
            };
            let mut colors = Vec::new();
            reserve(&mut colors, seeds.len())?;
            colors.extend(seeds.into_iter().map(Some));
            colors
        };
        Self::with_colors(identities, colors)
    }

    pub(crate) fn automatic_colors(
        domain: &crate::data::category::CategoryDomain,
        palette: &QualitativePalette,
        conditions: &[super::CategoricalConditions],
        operation: &OperationContext,
    ) -> Result<Self, Error> {
        let identities =
            crate::data::source::collect_source(domain.ordered.iter().cloned().map(Ok))?;
        let (colors, auxiliary_cue) = super::color::categorical::select_adaptive(
            palette.colors(),
            identities.len(),
            conditions,
            operation,
        )?;
        Ok(Self::with_colors(identities, colors)?.with_auxiliary_cue(auxiliary_cue))
    }

    pub(crate) const fn uses_auxiliary_cue(&self) -> bool {
        self.auxiliary_cue
    }

    pub(crate) const fn with_auxiliary_cue(mut self, auxiliary_cue: bool) -> Self {
        self.auxiliary_cue = auxiliary_cue;
        self
    }

    pub(crate) const AUXILIARY_POINT_SHAPE_COUNT: usize =
        super::color::categorical::AUXILIARY_POINT_SHAPE_COUNT;

    pub(crate) const AUXILIARY_LINE_PATTERN_COUNT: usize =
        super::color::categorical::AUXILIARY_LINE_PATTERN_COUNT;

    pub(crate) const AUXILIARY_AREA_HATCH_COUNT: usize =
        super::color::categorical::AUXILIARY_AREA_HATCH_COUNT;

    pub(crate) fn auxiliary_point_shape(slot: usize) -> crate::style::PointShape {
        super::color::categorical::auxiliary_point_shape(slot)
    }

    pub(crate) fn auxiliary_line_pattern(slot: usize) -> Result<crate::style::LinePattern, Error> {
        super::color::categorical::auxiliary_line_pattern(slot)
    }

    pub(crate) fn auxiliary_area_hatch(
        slot: usize,
        fill: Color,
    ) -> Result<Option<crate::style::HatchPaint>, Error> {
        super::color::categorical::auxiliary_area_hatch(slot, fill)
    }

    pub(crate) fn len(&self) -> usize {
        self.identities.len()
    }

    pub(crate) const fn is_position_accent(&self) -> bool {
        self.position_accent
    }

    pub(crate) fn resolved_colors(&self) -> impl Iterator<Item = OpaqueColor> + '_ {
        self.colors.iter().flatten().copied()
    }

    pub(crate) fn position_accent(
        domain: &crate::data::category::CategoryDomain,
        accent: OpaqueColor,
    ) -> Result<Self, Error> {
        let identities =
            crate::data::source::collect_source(domain.ordered.iter().cloned().map(Ok))?;
        let mut colors = Vec::new();
        reserve(&mut colors, identities.len())?;
        colors.resize(identities.len(), Some(accent));
        let mut resolved = Self::with_colors(identities, colors)?;
        resolved.position_accent = true;
        Ok(resolved)
    }

    fn with_colors(
        identities: Vec<crate::data::category::CategoryKey>,
        colors: Vec<Option<OpaqueColor>>,
    ) -> Result<Self, Error> {
        let mut indices = std::collections::HashMap::new();
        indices
            .try_reserve(identities.len())
            .map_err(|_| Error::Render("cannot reserve categorical identity index".into()))?;
        let mut token_indices = std::collections::HashMap::new();
        token_indices
            .try_reserve(identities.len())
            .map_err(|_| Error::Render("cannot reserve categorical token index".into()))?;
        for (index, identity) in identities.iter().enumerate() {
            if indices.insert(identity.raw_key().clone(), index).is_some() {
                return Err(Error::Data(
                    format!(
                        "resolved categorical color domain repeats raw key {:?}",
                        identity.raw_key()
                    )
                    .into(),
                ));
            }
            // Keep the first identity for a token, matching ordered position lookup.
            token_indices
                .entry(Arc::clone(identity.token_arc()))
                .or_insert(index);
        }
        Ok(Self {
            identities,
            colors,
            indices,
            token_indices,
            auxiliary_cue: false,
            position_accent: false,
        })
    }

    pub(crate) fn index_of_key(&self, key: &crate::data::RawKey) -> Option<usize> {
        self.indices.get(key).copied()
    }

    pub(crate) fn index_of_token(&self, token: &str) -> Option<usize> {
        self.token_indices.get(token).copied()
    }

    pub(crate) fn color_at(&self, index: usize) -> Result<Rgb, Error> {
        self.colors
            .get(index)
            .copied()
            .flatten()
            .map(OpaqueColor::as_rgb)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "used categorical color index {index} is absent from the prepared domain"
                    )
                    .into(),
                )
            })
    }

    pub(crate) fn color_key(&self, key: &crate::data::RawKey) -> Result<Rgb, Error> {
        match self.index_of_key(key) {
            Some(index) => self.color_at(index),
            None => Err(Error::Data(
                format!(
                    "used categorical color identity {key:?} is absent from the prepared domain"
                )
                .into(),
            )),
        }
    }

    pub(crate) fn color(&self, raw_identity: &str) -> Result<Rgb, Error> {
        if let Some(index) = self.index_of_token(raw_identity) {
            return self.color_at(index);
        }
        Err(Error::Data(
            format!(
            "used categorical color identity {raw_identity:?} is absent from the prepared domain"
        )
            .into(),
        ))
    }

    pub(crate) fn mapping_signature(&self) -> String {
        format!(
            "{:?}|{:?}|{}",
            self.identities, self.colors, self.auxiliary_cue
        )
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

/// Frozen scale paint, shared with measurement and replay. A discrete
/// jump is a pair of adjacent rectangles, never two rounded gradient stops.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ColorbarPaint {
    Gradient(Arc<Vec<GradientStop>>),
    Bins(Arc<Vec<(f64, f64, Color)>>),
}

impl ContinuousColors {
    /// Inspect only normalized source paint. No domain lookup or normalization
    /// evaluation is needed, even for one-sided limits at a periodic seam.
    pub(crate) fn source_evidence(
        selection: &ContinuousColorScale,
        guide: Option<&ColorbarPaint>,
    ) -> Result<crate::output::audit::ScaleEvidence, Error> {
        use crate::output::audit::ScaleEvidence;

        let normalization = selection.get_normalization();
        if !normalization.is_portable() {
            return Ok(ScaleEvidence::Custom);
        }
        if !selection.has_gradient() {
            return Ok(ScaleEvidence::Missing);
        }
        let Some(gradient) = selection.get_sequential_gradient() else {
            return Ok(ScaleEvidence::Unsupported);
        };
        let alpha = selection.get_alpha_range();
        match normalization {
            Normalization::Binned { boundaries, .. } => {
                if boundaries.len() < 2 {
                    return Ok(ScaleEvidence::Missing);
                }
                let bins = boundaries.len() - 1;
                let mut previous = None;
                let mut equal = 0;
                let blocks = match guide {
                    Some(ColorbarPaint::Bins(blocks)) if blocks.len() == bins => Some(blocks),
                    _ => None,
                };
                for bin in 0..bins {
                    crate::operation::check()?;
                    let color = if let Some(blocks) = blocks {
                        blocks[bin].2
                    } else {
                        let fraction = super::normalization::bin_fraction(bin, bins);
                        let Ok(rgb) = gradient.source_stop_color(fraction) else {
                            return Ok(ScaleEvidence::Missing);
                        };
                        Self::source_alpha(alpha, rgb, fraction)?
                    };
                    equal += usize::from(previous == Some(color));
                    previous = Some(color);
                }
                Ok(ScaleEvidence::Binned {
                    equal,
                    checked: bins - 1,
                })
            }
            _ if matches!(normalization, Normalization::Cyclic { .. }) || gradient.is_cyclic() => {
                // At the seam the normalized paint wraps to the first control.
                // Its left limit approaches the last control and last alpha.
                let stops = gradient.stops();
                let first = Self::source_alpha(alpha, stops[0].color(), 0.0)?;
                let last = Self::source_alpha(alpha, stops[stops.len() - 1].color(), 1.0)?;
                Ok(ScaleEvidence::Periodic {
                    open: first != last,
                })
            }
            _ => Ok(ScaleEvidence::Unsupported),
        }
    }

    /// Capture bounded scope-level source colors (`O(bins)` or `O(1)`) without
    /// evaluating normalization callbacks or touching raw row data.
    pub(crate) fn audit_summary_kind(
        selection: &ContinuousColorScale,
        guide: Option<&ColorbarPaint>,
    ) -> Result<Option<crate::output::audit::FrozenColorKind>, Error> {
        use super::scale_values::ContinuousScaleKind;
        use crate::output::audit::FrozenColorKind;

        let alpha = selection.get_alpha_range();
        let normalization = selection.get_normalization();
        if let Normalization::Binned { boundaries, .. } = normalization {
            if boundaries.len() < 2 {
                return Ok(None);
            }
            let bins = boundaries.len() - 1;
            let blocks = match guide {
                Some(ColorbarPaint::Bins(blocks)) if blocks.len() == bins => Some(blocks),
                _ => None,
            };
            let mut out = Vec::new();
            crate::layout::fit::reserve_growth(&mut out, bins, "frozen binned scale colors")?;
            for bin in 0..bins {
                crate::operation::check()?;
                let color = if let Some(blocks) = blocks {
                    blocks[bin].2
                } else {
                    let fraction = super::normalization::bin_fraction(bin, bins);
                    let rgb = if let Some(gradient) = selection.get_sequential_gradient() {
                        match gradient.source_stop_color(fraction) {
                            Ok(rgb) => rgb,
                            Err(_) => return Ok(None),
                        }
                    } else if let Some(gradient) = selection.get_diverging_gradient() {
                        match gradient.at(fraction) {
                            Ok(rgb) => rgb,
                            Err(_) => return Ok(None),
                        }
                    } else {
                        return Ok(None);
                    };
                    Self::source_alpha(alpha, rgb, fraction)?
                };
                out.push(color);
            }
            return Ok(Some(FrozenColorKind::Binned { bins: out }));
        }

        if selection.kind() == ContinuousScaleKind::Diverging {
            let Some(gradient) = selection.get_diverging_gradient() else {
                return Ok(None);
            };
            let neg = Self::source_alpha(alpha, gradient.at(0.0)?, 0.0)?;
            let neutral = Self::source_alpha(alpha, gradient.neutral(), 0.5)?;
            let pos = Self::source_alpha(alpha, gradient.at(1.0)?, 1.0)?;
            return Ok(Some(FrozenColorKind::Diverging {
                poles: [neg, neutral, pos],
            }));
        }

        let Some(gradient) = selection.get_sequential_gradient() else {
            return Ok(None);
        };
        let cyclic = matches!(normalization, Normalization::Cyclic { .. }) || gradient.is_cyclic();
        let knots = [0.0, 0.25, 0.5, 0.75, 1.0];
        let mut samples = Vec::new();
        crate::layout::fit::reserve_growth(
            &mut samples,
            knots.len(),
            "frozen continuous scale samples",
        )?;
        for t in knots {
            crate::operation::check()?;
            let Ok(rgb) = gradient.source_stop_color(t) else {
                return Ok(None);
            };
            samples.push(Self::source_alpha(alpha, rgb, t)?);
        }
        let check_slice = if cyclic { &samples[..4] } else { &samples[..] };
        let mut non_injective = gradient
            .stops()
            .windows(2)
            .any(|pair| pair[0].color() == pair[1].color());
        if !non_injective {
            'outer: for i in 0..check_slice.len() {
                for j in (i + 1)..check_slice.len() {
                    if check_slice[i] == check_slice[j] {
                        non_injective = true;
                        break 'outer;
                    }
                }
            }
        }
        Ok(Some(FrozenColorKind::Continuous {
            samples,
            non_injective,
        }))
    }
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

    pub(crate) fn guide_value(&self, t: f64) -> Result<f64, Error> {
        let (lo, hi) = self.domain();
        match &self.normalization {
            Normalization::Linear => Ok(if (hi - lo).is_finite() {
                t.mul_add(hi - lo, lo)
            } else {
                (1. - t).mul_add(lo, t * hi)
            }),
            other => {
                let (start, end) = other.guide_span((lo, hi))?;
                other.inverse((lo, hi), t.mul_add(end - start, start))
            }
        }
    }

    fn apply_alpha(&self, rgb: OpaqueColor, fraction: f64) -> Result<Color, Error> {
        Self::source_alpha(self.alpha_range, rgb, fraction)
    }

    fn source_alpha(
        range: Option<(f64, f64)>,
        rgb: OpaqueColor,
        fraction: f64,
    ) -> Result<Color, Error> {
        let Some((a0, a1)) = range else {
            return Ok(rgb.into());
        };
        let a = if fraction >= 1.0 {
            a1
        } else {
            (a0 + (a1 - a0) * fraction.max(0.0)).clamp(0.0, 1.0)
        };
        Color::from(rgb).alpha(a)
    }

    /// Alpha is linear in the normalized fraction. Check each monotone
    /// interval's endpoints separately from the under/over overrides.
    pub(crate) fn may_paint_interval(&self, low: f64, high: f64) -> Result<bool, Error> {
        let paints = |v| self.color_rgba(Some(v)).map(|c| c.get_alpha() > 0.);
        if paints(low)? || paints(high)? {
            return Ok(true);
        }
        let (first, last) = match &self.normalization {
            Normalization::Cyclic { .. } => {
                // Distinct inputs may span a full turn even at equal fractions.
                return Ok(low < high && self.alpha_range.is_none_or(|(a, b)| a > 0. || b > 0.));
            }
            Normalization::Binned { boundaries, .. } => {
                (boundaries[0], boundaries[boundaries.len() - 1])
            }
            Normalization::ControlPoints { values, .. } => (values[0], values[values.len() - 1]),
            _ => self.domain(),
        };
        Ok((low < first && first < high && paints(first)?)
            || (low < last && last < high && paints(last)?))
    }

    /// Evaluate the complete RGBA color for an optional scalar observation,
    /// validating normalization math domain and applying `under` / `over` / `missing` overrides.
    pub(crate) fn color_rgba(&self, value: Option<f64>) -> Result<Color, Error> {
        self.color_with_rgb_alpha(value, None)
    }

    /// Use an authored point-role alpha only for RGB-only scale samples.
    /// Evaluate the normalization once, including for a custom mapping.
    pub(crate) fn color_with_rgb_alpha(
        &self,
        value: Option<f64>,
        rgb_alpha: Option<f64>,
    ) -> Result<Color, Error> {
        let color = match self.normalization.normalize(self.domain(), value)? {
            NormalizedSample::Missing => {
                return Ok(self.extremes.missing.unwrap_or(Color::TRANSPARENT));
            }
            NormalizedSample::Under => {
                if let Some(color) = self.extremes.under {
                    return Ok(color);
                }
                self.apply_alpha(self.gradient.at(0.0)?, 0.0)
            }
            NormalizedSample::Over => {
                if let Some(color) = self.extremes.over {
                    return Ok(color);
                }
                self.apply_alpha(self.gradient.at(1.0)?, 1.0)
            }
            NormalizedSample::Fraction(fraction) => self.normalized_color(value, fraction),
        }?;
        Ok(match (self.alpha_range, rgb_alpha) {
            (None, Some(alpha)) => color.with_alpha(alpha),
            _ => color,
        })
    }

    fn normalized_color(&self, value: Option<f64>, fraction: f64) -> Result<Color, Error> {
        if let (Some(v), Some((center, neutral))) = (value, self.neutral) {
            if v.to_bits() == center.to_bits() || (v == 0.0 && center == 0.0) {
                return self.apply_alpha(neutral, fraction);
            }
        }
        self.apply_alpha(self.gradient.at(fraction)?, fraction)
    }

    /// Map each interval's start, end and included boundary to its guide sample.
    pub(crate) fn guide_bins<T>(
        &self,
        sample_bin: impl Fn(f64, f64, f64) -> Result<T, Error>,
    ) -> Result<Option<Vec<T>>, Error> {
        if let Normalization::Binned {
            boundaries,
            right_closed,
        } = &self.normalization
        {
            if boundaries.len() < 2 {
                return Err(Error::Data(
                    "a binned guide requires at least two boundaries".into(),
                ));
            }
            let domain = (boundaries[0], boundaries[boundaries.len() - 1]);
            let bins = crate::data::source::collect_source(boundaries.windows(2).map(|pair| {
                // The included boundary is a real sample even when there is
                // no representable floating-point value inside the bin.
                let sample = pair[usize::from(*right_closed)];
                sample_bin(
                    normalized_fraction(domain, pair[0])?,
                    normalized_fraction(domain, pair[1])?,
                    sample,
                )
            }))?;
            return Ok(Some(bins));
        }
        Ok(None)
    }

    pub(crate) fn guide_paint(
        &self,
        observed: impl IntoIterator<Item = f64>,
    ) -> Result<ColorbarPaint, Error> {
        use crate::data::source::source_arc;
        if let Some(blocks) =
            self.guide_bins(|low, high, value| Ok((low, high, self.color_rgba(Some(value))?)))?
        {
            return Ok(ColorbarPaint::Bins(source_arc(blocks)?));
        }
        Ok(ColorbarPaint::Gradient(source_arc(
            self.guide_stops(observed)?,
        )?))
    }

    /// Pin original scale coordinates before projecting to display offsets.
    /// Inverting a rounded offset could change alpha even at an exact knot.
    fn required_guide_stops(
        &self,
        span: (f64, f64),
        observed: impl IntoIterator<Item = f64>,
    ) -> Result<Vec<(i64, GradientStop)>, Error> {
        use crate::render::coordinates::{CanonicalCoordinate, CoordinatePrecision};

        let mut required_candidates = Vec::new();
        let mut push_req = |position, paint| -> Result<(), Error> {
            let canonical = CanonicalCoordinate::from_f64(
                normalized_fraction(span, position)?,
                CoordinatePrecision::Millionths,
                "continuous guide stop offset",
            )?;
            required_candidates.push((
                canonical.units(),
                GradientStop::new(canonical.value(), paint)?,
            ));
            Ok(())
        };
        if span.0 > 0.0 {
            push_req(span.0, self.normalized_color(None, span.0)?)?;
        }
        for stop in self.gradient.stops() {
            let t = stop.offset();
            if t >= span.0 && t <= span.1 {
                push_req(t, self.apply_alpha(stop.color(), t)?)?;
            }
        }
        if span.1 < 1.0 {
            push_req(span.1, self.normalized_color(None, span.1)?)?;
        }
        for value in observed {
            if let NormalizedSample::Fraction(position) =
                self.normalization.normalize(self.domain(), Some(value))?
            {
                if position >= span.0 && position <= span.1 {
                    push_req(position, self.normalized_color(Some(value), position)?)?;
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
                    if last_color != stop.color() {
                        return Err(Error::Data(
                            "distinct continuous mark colors collapse at one serialized guide offset".into(),
                        ));
                    }
                    continue;
                }
            }
            previous = Some((units, stop.color()));
            selected.push((units, stop));
        }
        Ok(selected)
    }

    fn guide_stops(
        &self,
        observed: impl IntoIterator<Item = f64>,
    ) -> Result<Vec<GradientStop>, Error> {
        let domain = self.domain();
        let span = self.normalization.guide_span(domain)?;
        if domain.0.total_cmp(&domain.1).is_eq() {
            let paint = self.color_rgba(Some(domain.0))?;
            return Ok(vec![
                GradientStop::new(0., paint)?,
                GradientStop::new(1., paint)?,
            ]);
        }
        let cropped;
        let gradient = if span.0 > 0.0 || span.1 < 1.0 {
            cropped = self.gradient.truncated(span.0, span.1)?;
            &cropped
        } else {
            &self.gradient
        };
        let mut selected = self.required_guide_stops(span, observed)?;
        // Adaptively subdivide every non-sRGB color space (including Oklab) so linear-sRGB SVG
        // `<linearGradient>` matches exact `gradient.at(t)` within <= 0.5/255 per channel without
        // colliding against already-pinned semantic or observed stops.
        if gradient.space() != ColorSpace::Srgb || gradient.has_composite_eval() {
            let mut occupied: std::collections::HashSet<i64> =
                selected.iter().map(|(u, _)| *u).collect();
            let mut synthetic: Vec<(i64, ColorStop)> = Vec::new();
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
                crate::data::source::reserve_source(&mut selected, synthetic.len())?;
                for (units, stop) in synthetic {
                    let position = span.0 + stop.offset() * (span.1 - span.0);
                    let paint = self.apply_alpha(stop.color(), position)?;
                    selected.push((units, GradientStop::new(stop.offset(), paint)?));
                }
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
    out: &mut Vec<(i64, ColorStop)>,
) -> Result<(), Error> {
    use crate::render::coordinates::{CanonicalCoordinate, CoordinatePrecision};
    if depth >= 7 || (t1 - t0) <= 2e-6 {
        return Ok(());
    }
    let tm = f64::midpoint(t0, t1);
    let midpoint = gradient.at(tm)?;
    let cm = midpoint.as_rgb();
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
        out.push((
            canonical.units(),
            ColorStop::new(canonical.value(), midpoint)?,
        ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ContinuousColorRole, Theme};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::data::{
        category::{CategoryDomain, RawField},
        KeyValues, RawKey, RawKeyValues,
    };
    use crate::scales::{CategoricalColorMap, CategoricalColorScale};
    use crate::CategoryValues;
    use std::sync::Arc;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    fn field() -> RawField {
        RawField::from_shared(Arc::from("cat"))
    }

    fn string_domain(values: &[&str]) -> crate::data::category::CategoryDomain {
        let keys: Vec<RawKey> = values.iter().map(|value| RawKey::from(*value)).collect();
        CategoryDomain::from_raw_order(&field(), &keys).expect("valid raw order")
    }

    fn map(entries: &[(&str, OpaqueColor)]) -> CategoricalColorScale {
        CategoricalColorScale::from_map(
            CategoricalColorMap::new(
                entries
                    .iter()
                    .map(|(key, color)| ((*key).to_owned(), *color)),
            )
            .expect("valid map"),
        )
    }

    #[test]
    fn extendable_domain_extents_the_exact_prefix_and_continues_growth() -> TestResult {
        let two = QualitativePalette::extendable([
            OpaqueColor::rgb(200, 30, 40),
            OpaqueColor::rgb(20, 90, 200),
        ])?;
        let short = string_domain(&["A", "B", "C"]);
        let resolved =
            CategoryColors::resolve_domain(&short, &two, None, &OperationContext::new())?;
        let expected = two.extend_categorical_palette(3, &OperationContext::new())?;
        for (index, color) in expected.iter().enumerate() {
            let key = RawKey::from(["A", "B", "C"][index]);
            assert_eq!(resolved.index_of_key(&key), Some(index));
            assert_eq!(resolved.color_key(&key)?, color.as_rgb());
        }

        let seeds: Vec<OpaqueColor> = (0..65_u8)
            .map(|index| OpaqueColor::rgb(index, 17, 239 - index))
            .collect();
        let long = QualitativePalette::extendable(seeds.clone())?;
        let names: Vec<String> = (0..67).map(|index| format!("L{index:02}")).collect();
        let raw: Vec<RawKey> = names
            .iter()
            .map(|name| RawKey::from(name.as_str()))
            .collect();
        let domain = CategoryDomain::from_raw_order(&field(), &raw)?;
        let resolved =
            CategoryColors::resolve_domain(&domain, &long, None, &OperationContext::new())?;
        let expected = long.extend_categorical_palette(67, &OperationContext::new())?;
        for (index, color) in expected.iter().enumerate() {
            assert_eq!(resolved.index_of_key(&raw[index]), Some(index));
            assert_eq!(resolved.color_key(&raw[index])?, color.as_rgb());
        }
        assert_eq!(resolved.color_key(&raw[64])?, seeds[64].as_rgb());
        assert_ne!(resolved.color_key(&raw[65])?, resolved.color_key(&raw[0])?);
        Ok(())
    }

    #[test]
    fn fixed_palette_capacity_and_exact_map_errors_match_all_raw_identities() -> TestResult {
        let fixed = QualitativePalette::fixed([
            OpaqueColor::rgb(200, 30, 40),
            OpaqueColor::rgb(20, 90, 200),
        ])?;
        let three = string_domain(&["A", "B", "C"]);
        let error = CategoryColors::resolve_domain(&three, &fixed, None, &OperationContext::new())
            .expect_err("fixed palette cannot cover three identities");
        assert!(error
            .to_string()
            .contains("fixed categorical palette has 2 colors for 3 used identities"));

        let palette = QualitativePalette::extendable([OpaqueColor::rgb(10, 20, 30)])?;
        let missing = map(&[
            ("A", OpaqueColor::rgb(10, 20, 30)),
            ("B", OpaqueColor::rgb(40, 50, 60)),
        ]);
        let error = CategoryColors::resolve_domain(
            &three,
            &palette,
            Some(&missing),
            &OperationContext::new(),
        )
        .expect_err("map omits used string key");
        assert!(
            error
                .to_string()
                .contains("categorical color map has no color for used raw key String(\"C\")"),
            "{error}"
        );

        for key in [RawKey::from(1), RawKey::from(("a", 1))] {
            let raw = CategoryDomain::from_raw_order(&field(), std::slice::from_ref(&key))?;
            let fake = map(&[
                ("1", OpaqueColor::rgb(10, 20, 30)),
                ("a1", OpaqueColor::rgb(10, 20, 30)),
                ("a, 1", OpaqueColor::rgb(10, 20, 30)),
            ]);
            let error = CategoryColors::resolve_domain(
                &raw,
                &palette,
                Some(&fake),
                &OperationContext::new(),
            )
            .expect_err("string map cannot match non-string raw key");
            let text = error.to_string();
            assert!(text.contains("categorical color map has no color for used raw key"));
            assert!(text.contains(&format!("{key:?}")), "{text}");
        }
        Ok(())
    }

    #[test]
    fn raw_key_domain_projects_local_tokens_and_keeps_absent_slots() -> TestResult {
        let field = field();
        let base = CategoryDomain::from_raw_order(
            &field,
            &[RawKey::from("two"), RawKey::from(1), RawKey::from("one")],
        )?;
        let local =
            CategoryValues::new("cat", ["StrOne", "IntOne"])?.with_key_values(KeyValues::Raw(
                RawKeyValues::new("cat", [RawKey::from("one"), RawKey::from(1)])?,
            ))?;
        let projected = base.project_for(&field, &local)?;
        let tokens: Vec<String> = projected.values().map(str::to_owned).collect();
        assert_eq!(tokens.len(), 3);
        for (index, original) in base.ordered.iter().enumerate() {
            assert_eq!(projected.ordered[index].raw_key(), original.raw_key());
        }
        assert_eq!(tokens[1], "IntOne");
        assert_eq!(tokens[2], "StrOne");
        assert_ne!(tokens[0], "StrOne");
        assert_ne!(tokens[0], "IntOne");

        let seeds = [
            OpaqueColor::rgb(1, 2, 3),
            OpaqueColor::rgb(4, 5, 6),
            OpaqueColor::rgb(7, 8, 9),
        ];
        let palette = QualitativePalette::fixed(seeds)?;
        let colors =
            CategoryColors::resolve_domain(&projected, &palette, None, &OperationContext::new())?;
        assert_eq!(colors.index_of_key(&RawKey::from("two")), Some(0));
        assert_eq!(colors.index_of_key(&RawKey::from(1)), Some(1));
        assert_eq!(colors.index_of_key(&RawKey::from("one")), Some(2));
        assert_eq!(colors.index_of_token("StrOne"), Some(2));
        assert_eq!(colors.index_of_token("IntOne"), Some(1));
        assert_eq!(colors.index_of_token(&tokens[0]), Some(0));
        assert_eq!(colors.color_key(&RawKey::from("two"))?, (1, 2, 3));
        assert_eq!(colors.color_key(&RawKey::from(1))?, (4, 5, 6));
        assert_eq!(colors.color_key(&RawKey::from("one"))?, (7, 8, 9));
        assert_eq!(colors.color_at(2)?, (7, 8, 9));
        assert!(colors.index_of_key(&RawKey::from("missing")).is_none());
        Ok(())
    }

    #[test]
    fn only_inherited_cyclic_gradients_use_the_same_closed_point_and_area_mapping(
    ) -> crate::Result<()> {
        let theme = Theme::publication();
        let built_in = theme.color_scales();
        let original = built_in.get_sequential().clone().with_cyclic(true);
        let authored = built_in
            .clone()
            .sequential(built_in.get_sequential().clone())?;
        let scale = ContinuousColorScale::cyclic(30., 360., None)?
            .domain(Some(ColorDomain::exact(0., 400.)?))?
            .alpha_range(Some((0.25, 0.75)))?;
        let explicit = scale.clone().sequential_gradient(Some(original.clone()))?;
        for role in [ContinuousColorRole::Point, ContinuousColorRole::Area] {
            let resolved = scale.resolved_for(built_in, role)?;
            assert_eq!(resolved.resolved_default_role(), Some(role));
            assert_eq!(resolved.get_normalization(), scale.get_normalization());
            assert_eq!(resolved.get_domain(), scale.get_domain());
            assert_eq!(resolved.get_alpha_range(), scale.get_alpha_range());
            let gradient = resolved.get_sequential_gradient().unwrap();
            assert!(gradient.is_cyclic());
            assert_eq!(gradient.stops(), CYCLIC_DEFAULT_STOPS);
            let origin = Color::from(gradient.stops()[0].color()).alpha(0.25)?;
            assert_eq!(resolved.map_value(Some(30.))?, origin);
            assert_eq!(resolved.map_value(Some(390.))?, origin);
            let colors = ContinuousColors::selected((0., 400.), &resolved)?;
            let stops = colors.guide_stops([])?;
            assert_eq!(stops[0].color(), origin);
            assert_eq!(stops.last().unwrap().color(), origin.alpha(0.75)?);

            for authored in [
                scale.resolved_for(&authored, role)?,
                explicit.resolved_for(built_in, role)?,
            ] {
                assert_eq!(authored.resolved_default_role(), None);
                assert_eq!(authored.get_sequential_gradient(), Some(&original));
            }
        }
        Ok(())
    }

    #[test]
    fn point_lookup_uses_authored_role_alpha_only_for_rgb() -> crate::Result<()> {
        let theme = Theme::publication();
        let role = theme.marks().get_points().get_primary();
        let same = role.clone().fill_alpha(role.get_fill_alpha())?;
        let transparent = role.clone().fill_alpha(0.0)?;
        let opaque = role.clone().fill_alpha(1.0)?;
        let gradient = SequentialGradient::blend(
            [OpaqueColor::rgb(180, 20, 40), OpaqueColor::rgb(20, 80, 180)],
            ColorSpace::Oklab,
        )?;
        let red = Color::rgb(180, 20, 40);
        let under = Color::rgb(17, 91, 202);
        let over = Color::rgba(3, 4, 5, 0.0)?;
        let missing = Color::rgba(71, 101, 201, 0.4)?;
        let base = ContinuousColorScale::sequential(Some(gradient), None)?;
        let scale = ContinuousColors::selected((0.0, 1.0), &base)?;
        assert_eq!(role.lookup_rgb_alpha(), None);
        assert_eq!(opaque.lookup_rgb_alpha(), Some(1.0));
        assert_eq!(
            scale.color_with_rgb_alpha(Some(0.0), role.lookup_rgb_alpha())?,
            red
        );
        assert_eq!(
            scale.color_with_rgb_alpha(Some(0.0), same.lookup_rgb_alpha())?,
            red.alpha(role.get_fill_alpha())?
        );
        // Outside the domain without an override uses the endpoint's RGB policy.
        assert_eq!(
            scale.color_with_rgb_alpha(Some(-1.0), transparent.lookup_rgb_alpha())?,
            red.alpha(0.0)?
        );
        assert_eq!(scale.color_rgba(Some(0.0))?, red);

        let extremes = ColorExtremes {
            under: Some(under),
            over: Some(over),
            missing: Some(missing),
        };
        let scale = ContinuousColors::selected((0.0, 1.0), &base.clone().extremes(extremes))?;
        for (sample, expected) in [(Some(-1.0), under), (Some(2.0), over), (None, missing)] {
            assert_eq!(scale.color_with_rgb_alpha(sample, Some(0.37))?, expected);
        }
        let complete = base.alpha_range(Some((1.0, 1.0)))?;
        let scale = ContinuousColors::selected((0.0, 1.0), &complete)?;
        assert_eq!(scale.color_with_rgb_alpha(Some(0.0), Some(0.37))?, red);
        Ok(())
    }

    #[test]
    fn robust_color_range_trains_type7_quantiles_and_pinned_endpoints() -> crate::Result<()> {
        let values = [0.0, 1.0, 2.0, 3.0];
        let robust = ContinuousColorScale::sequential(None, None)?
            .color_range(crate::scales::ColorRange::robust())?;
        let domain = robust.prepared_domain(&values, "heatmap")?;
        assert!(
            (domain.minimum() - 0.06).abs() < 1e-12,
            "{}",
            domain.minimum()
        );
        assert!(
            (domain.maximum() - 2.94).abs() < 1e-12,
            "{}",
            domain.maximum()
        );

        let pinned = ContinuousColorScale::sequential(None, None)?
            .color_range(crate::scales::ColorRange::robust().lower(-1.0)?)?;
        let domain = pinned.prepared_domain(&values, "heatmap")?;
        assert_eq!(domain.minimum().to_bits(), (-1.0_f64).to_bits());
        assert!(
            (domain.maximum() - 2.94).abs() < 1e-12,
            "{}",
            domain.maximum()
        );

        let full = ContinuousColorScale::sequential(None, None)?
            .color_range(crate::scales::ColorRange::quantiles(0.0, 1.0)?)?;
        let domain = full.prepared_domain(&values, "heatmap")?;
        assert_eq!(domain.minimum().to_bits(), 0.0_f64.to_bits());
        assert_eq!(domain.maximum().to_bits(), 3.0_f64.to_bits());

        let diverging = ContinuousColorScale::diverging(0.0, None, None)?
            .color_range(crate::scales::ColorRange::robust())?;
        let domain = diverging.prepared_domain(&[-1.0, 1.0], "heatmap")?;
        // Candidate robust bounds are symmetric; the radius is the type-7
        // q=0.98 of [-1, 1], so the domain expands to [-0.96, 0.96].
        assert!(
            (domain.minimum() + 0.96).abs() < 1e-9,
            "{}",
            domain.minimum()
        );
        assert!(
            (domain.maximum() - 0.96).abs() < 1e-9,
            "{}",
            domain.maximum()
        );
        Ok(())
    }

    #[test]
    fn point_lookup_does_not_resample_custom_normalization() -> crate::Result<()> {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let normalization = Normalization::function(
            move |value| {
                observed.fetch_add(1, Ordering::Relaxed);
                Ok(value)
            },
            Ok,
        );
        let gradient = SequentialGradient::blend(
            [OpaqueColor::rgb(180, 20, 40), OpaqueColor::rgb(20, 80, 180)],
            ColorSpace::Oklab,
        )?;
        let selection =
            ContinuousColorScale::sequential(Some(gradient), None)?.normalization(normalization)?;
        let scale = ContinuousColors::selected((0.0, 1.0), &selection)?;
        calls.store(0, Ordering::Relaxed);
        let spectral = scale.color_rgba(Some(0.25))?;
        // One normalization evaluates the two bounds and the sample.
        assert_eq!(calls.swap(0, Ordering::Relaxed), 3);
        assert_eq!(
            scale.color_with_rgb_alpha(Some(0.25), Some(0.37))?,
            spectral.alpha(0.37)?
        );
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        Ok(())
    }
}
