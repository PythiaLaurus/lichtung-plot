//! Selection for automatic categorical colors across one or more structural conditions.

use std::{cmp::Ordering, collections::HashMap, sync::Arc};

use super::{Oklab, PaletteCharacter, CHROMA_BANDS, EXHAUSTED_PALETTE, HUE_DIRECTIONS};
use crate::theme::{
    contrast::Background,
    cvd::{CvdSpec, Observer},
    OpaqueColor,
};
use crate::{Error, Result};

const OBSERVERS: usize = 6;
const CONDITIONS: usize = 1 + OBSERVERS;
const TARGET: f64 = 3.0;
const GRAYSCALE_AUXILIARY_THRESHOLD: f64 = 0.05;
const CVD_AUXILIARY_THRESHOLD: f64 = 0.07;
const CVD_FLOOR_SQ: f64 = CVD_AUXILIARY_THRESHOLD * CVD_AUXILIARY_THRESHOLD;
const GRAYSCALE_AUXILIARY_MIN_CATEGORIES: usize = 7;
const SAME_AUX_GRAY_FLOOR: f64 = 0.14;
const UNASSISTED_GRAY_FLOOR: f64 = 0.04;
const UNASSISTED_GRAY_START_SLOT: usize = 6;
const CHUNK: usize = 64;
const CATEGORICAL_LIGHTNESS_BANDS: [f64; 20] = [
    0.0, -0.05, 0.05, -0.10, 0.10, -0.15, 0.15, -0.20, 0.20, -0.25, 0.25, -0.30, 0.30, -0.35, 0.35,
    0.40, -0.40, 0.45, -0.45, 0.50,
];
const INITIAL_RING: usize = 8 * HUE_DIRECTIONS;
const FULL_LIGHTNESS_RING: usize = HUE_DIRECTIONS * CATEGORICAL_LIGHTNESS_BANDS.len();
const RING_EXPAND_STEP: usize = FULL_LIGHTNESS_RING;
const STRATIFICATION_RING: usize = 5 * FULL_LIGHTNESS_RING;
const RING_CAPACITY: usize =
    HUE_DIRECTIONS * CATEGORICAL_LIGHTNESS_BANDS.len() * CHROMA_BANDS.len();

fn categorical_candidate_lab(character: PaletteCharacter, ordinal: usize) -> Oklab {
    let hue = ordinal % HUE_DIRECTIONS;
    let side = hue / 16;
    let step = f64::from(u32::try_from(hue % 16).expect("ring step is below 16")) / 16.0;
    let (dx, dy) = match side {
        0 => (1.0, -1.0 + 2.0 * step),
        1 => (1.0 - 2.0 * step, 1.0),
        2 => (-1.0, 1.0 - 2.0 * step),
        _ => (-1.0 + 2.0 * step, -1.0),
    };
    let length = (dx * dx + dy * dy).sqrt();
    let band =
        CATEGORICAL_LIGHTNESS_BANDS[(ordinal / HUE_DIRECTIONS) % CATEGORICAL_LIGHTNESS_BANDS.len()];
    let chroma_band = CHROMA_BANDS[ordinal / (HUE_DIRECTIONS * CATEGORICAL_LIGHTNESS_BANDS.len())];
    let radius = character.chroma * chroma_band;
    Oklab {
        l: (character.lightness + band).clamp(0.05, 0.95),
        a: radius * dx / length,
        b: radius * dy / length,
    }
}

type Coordinates = [Oklab; CONDITIONS];

#[derive(Clone, Copy, Debug)]
struct PixelSample {
    labs: Coordinates,
    gray_l: f64,
}

#[derive(Clone, Debug)]
enum CandidateCoordinates {
    /// Every condition produced the same visible RGB8 pixel (for example a single
    /// condition or multiple opaque backgrounds), so CVD and grayscale simulation run once.
    Uniform(PixelSample),
    /// Multiple distinct visible RGB8 pixels across conditions; each unique pixel
    /// is simulated once and indexed per condition for exact same-condition comparison.
    Varying {
        unique: Box<[PixelSample]>,
        by_condition: Box<[usize]>,
    },
}

fn include_pair(
    minima: &mut [f64; CONDITIONS],
    min_all_gray: &mut f64,
    actual: &PixelSample,
    prior: &PixelSample,
) {
    for ((actual, prior), minimum) in actual.labs.iter().zip(&prior.labs).zip(minima) {
        let dl = actual.l - prior.l;
        let da = actual.a - prior.a;
        let db = actual.b - prior.b;
        *minimum = minimum.min(dl * dl + da * da + db * db);
    }
    *min_all_gray = min_all_gray.min((actual.gray_l - prior.gray_l).abs());
}

fn gray_distance(actual: &CandidateCoordinates, prior: &CandidateCoordinates) -> f64 {
    match (actual, prior) {
        (CandidateCoordinates::Uniform(a), CandidateCoordinates::Uniform(b)) => {
            (a.gray_l - b.gray_l).abs()
        }
        (CandidateCoordinates::Uniform(a), CandidateCoordinates::Varying { unique, .. }) => unique
            .iter()
            .fold(f64::INFINITY, |min, b| min.min((a.gray_l - b.gray_l).abs())),
        (CandidateCoordinates::Varying { unique, .. }, CandidateCoordinates::Uniform(b)) => unique
            .iter()
            .fold(f64::INFINITY, |min, a| min.min((a.gray_l - b.gray_l).abs())),
        (
            CandidateCoordinates::Varying {
                unique: actual_unique,
                by_condition: actual_map,
            },
            CandidateCoordinates::Varying {
                unique: prior_unique,
                by_condition: prior_map,
            },
        ) => actual_map.iter().zip(prior_map.iter()).fold(
            f64::INFINITY,
            |min, (&actual_idx, &prior_idx)| {
                min.min((actual_unique[actual_idx].gray_l - prior_unique[prior_idx].gray_l).abs())
            },
        ),
    }
}

#[derive(Clone, Debug)]
struct Candidate {
    rgb: OpaqueColor,
    seed_slot: Option<usize>,
    coordinates: CandidateCoordinates,
    minima: [f64; CONDITIONS],
    min_all_gray: f64,
    visibility: f64,
    used: bool,
}

impl Candidate {
    fn include(&mut self, prior: &CandidateCoordinates) -> usize {
        match (&self.coordinates, prior) {
            (CandidateCoordinates::Uniform(actual), CandidateCoordinates::Uniform(prior)) => {
                include_pair(&mut self.minima, &mut self.min_all_gray, actual, prior);
                1
            }
            (
                CandidateCoordinates::Uniform(actual),
                CandidateCoordinates::Varying { unique, .. },
            ) => {
                for prior in unique {
                    include_pair(&mut self.minima, &mut self.min_all_gray, actual, prior);
                }
                unique.len()
            }
            (
                CandidateCoordinates::Varying { unique, .. },
                CandidateCoordinates::Uniform(prior),
            ) => {
                for actual in unique {
                    include_pair(&mut self.minima, &mut self.min_all_gray, actual, prior);
                }
                unique.len()
            }
            (
                CandidateCoordinates::Varying {
                    unique: actual_unique,
                    by_condition: actual_map,
                },
                CandidateCoordinates::Varying {
                    unique: prior_unique,
                    by_condition: prior_map,
                },
            ) => {
                for (&actual_idx, &prior_idx) in actual_map.iter().zip(prior_map.iter()) {
                    include_pair(
                        &mut self.minima,
                        &mut self.min_all_gray,
                        &actual_unique[actual_idx],
                        &prior_unique[prior_idx],
                    );
                }
                actual_map.len()
            }
        }
    }

    fn rank(&self, gray_tier: f64) -> [f64; 5] {
        let (normal, cvd) = self.minima.split_first().expect("normal observation");
        let weakest = cvd.iter().copied().fold(f64::INFINITY, f64::min);
        let cvd_floor = (weakest / CVD_FLOOR_SQ).min(1.0);
        [self.visibility, cvd_floor, gray_tier, weakest, *normal]
    }

    fn admissible_anchor(&self) -> bool {
        !self.used && self.visibility >= 1.0 && self.minima.iter().all(|minimum| *minimum > 0.0)
    }
}

#[derive(Clone, Debug)]
struct Pool {
    candidates: Vec<Candidate>,
    indices: HashMap<OpaqueColor, usize>,
    selected: Vec<CandidateCoordinates>,
    conditions: Vec<CategoricalConditions>,
    aux_period: Option<usize>,
    observers: [Observer; OBSERVERS],
    grayscale: Observer,
    #[cfg(test)]
    comparisons: usize,
    #[cfg(test)]
    cvd_simulations: usize,
}

impl Pool {
    fn simulate_pixel(&mut self, pixel: [u8; 3]) -> Result<PixelSample> {
        let ordinary = Oklab::from_rgb((pixel[0], pixel[1], pixel[2]))?;
        let mut labs = [ordinary; CONDITIONS];
        for (lab, observer) in labs[1..].iter_mut().zip(&self.observers) {
            let [r, g, b] = observer.rgb(pixel)?;
            *lab = Oklab::from_rgb((r, g, b))?;
        }
        let [gr, gg, gb] = self.grayscale.rgb(pixel)?;
        let gray_l = Oklab::from_rgb((gr, gg, gb))?.l;
        #[cfg(test)]
        {
            self.cvd_simulations += 1;
        }
        Ok(PixelSample { labs, gray_l })
    }

    fn same_aux_gray_min(&self, candidate: &Candidate, slot: usize, period: usize) -> f64 {
        let mut minimum = f64::INFINITY;
        let mut prior = slot % period;
        while prior < slot {
            minimum = minimum.min(gray_distance(&candidate.coordinates, &self.selected[prior]));
            prior += period;
        }
        minimum
    }

    fn gray_tier(&self, candidate: &Candidate, slot: usize) -> f64 {
        match self.aux_period {
            Some(period) if slot >= period => {
                (self.same_aux_gray_min(candidate, slot, period) / SAME_AUX_GRAY_FLOOR).min(1.0)
            }
            None if slot >= UNASSISTED_GRAY_START_SLOT => {
                (candidate.min_all_gray / UNASSISTED_GRAY_FLOOR).min(1.0)
            }
            Some(_) | None => 1.0,
        }
    }

    fn admit(&mut self, rgb: OpaqueColor, seed_slot: Option<usize>) -> Result<usize> {
        if let Some(index) = self.indices.get(&rgb) {
            return Ok(*index);
        }
        let mut min_ratio = f64::INFINITY;
        let mut unique_pixels: Vec<[u8; 3]> = Vec::new();
        let mut by_condition: Vec<usize> = Vec::new();
        crate::data::source::reserve_source(&mut by_condition, self.conditions.len())?;
        for &condition in &self.conditions {
            let (contrast, pixel) = condition.sample(rgb)?;
            min_ratio = min_ratio.min(contrast);
            let slot = if let Some(existing) = unique_pixels.iter().position(|&p| p == pixel) {
                existing
            } else {
                crate::data::source::reserve_source(&mut unique_pixels, 1)?;
                let idx = unique_pixels.len();
                unique_pixels.push(pixel);
                idx
            };
            by_condition.push(slot);
        }
        let coordinates = if unique_pixels.len() == 1 {
            CandidateCoordinates::Uniform(self.simulate_pixel(unique_pixels[0])?)
        } else {
            let mut unique = Vec::new();
            crate::data::source::reserve_source(&mut unique, unique_pixels.len())?;
            for pixel in unique_pixels {
                unique.push(self.simulate_pixel(pixel)?);
            }
            CandidateCoordinates::Varying {
                unique: unique.into_boxed_slice(),
                by_condition: by_condition.into_boxed_slice(),
            }
        };
        let mut candidate = Candidate {
            rgb,
            seed_slot,
            coordinates,
            minima: [f64::INFINITY; CONDITIONS],
            min_all_gray: f64::INFINITY,
            visibility: (min_ratio / TARGET).min(1.0),
            used: false,
        };
        for chunk in self.selected.chunks(CHUNK) {
            crate::operation::check()?;
            for prior in chunk {
                let count = candidate.include(prior);
                #[cfg(test)]
                {
                    self.comparisons += count;
                }
                #[cfg(not(test))]
                let _ = count;
            }
        }
        self.indices
            .try_reserve(1)
            .map_err(|_| Error::Render("cannot reserve categorical candidate index".into()))?;
        crate::data::source::reserve_source(&mut self.candidates, 1)?;
        let index = self.candidates.len();
        self.indices.insert(rgb, index);
        self.candidates.push(candidate);
        Ok(index)
    }

    fn anchor(&mut self, seed: OpaqueColor, lab: Oklab, slot: usize) -> Result<Option<usize>> {
        let same_aux_active = self.aux_period.is_some_and(|period| slot >= period);
        let index = self.indices[&seed];
        let seed_candidate = &self.candidates[index];
        let seed_gray_tier = self.gray_tier(seed_candidate, slot);
        let seed_cvd_ok = self.selected.is_empty() || seed_candidate.rank(seed_gray_tier)[1] >= 1.0;
        if seed_candidate.admissible_anchor() && seed_cvd_ok && seed_gray_tier >= 1.0 {
            return Ok(Some(index));
        }
        // Admit variants only for the current unsatisfied role; reserve future
        // exact seed slots for their owners. Among admissible variants that
        // clear the CVD and active grayscale separation floors, prefer the
        // smallest lightness shift (breaking ties by rank then ordinal); when
        // no same-hue variant clears all floors under an active same-auxiliary
        // period, yield to Pool::best so opposite-band candidates are eligible.
        let mut best_clear: Option<(usize, f64, [f64; 5])> = None;
        let mut best_fallback: Option<(usize, [f64; 5])> = None;
        for (delta_l, variant) in hue_alternatives(lab) {
            let index = self.admit(variant?, None)?;
            let candidate = &self.candidates[index];
            if candidate.admissible_anchor()
                && candidate.seed_slot.is_none_or(|owner| owner <= slot)
            {
                let gray_tier = self.gray_tier(candidate, slot);
                let rank = candidate.rank(gray_tier);
                if (self.selected.is_empty() || rank[1] >= 1.0) && rank[2] >= 1.0 {
                    let better =
                        best_clear.is_none_or(|(best_index, best_delta, best_rank)| match delta_l
                            .total_cmp(&best_delta)
                        {
                            Ordering::Less => true,
                            Ordering::Greater => false,
                            Ordering::Equal => match rank.partial_cmp(&best_rank) {
                                Some(Ordering::Greater) => true,
                                Some(Ordering::Equal) => index < best_index,
                                _ => false,
                            },
                        });
                    if better {
                        best_clear = Some((index, delta_l, rank));
                    }
                } else if !same_aux_active
                    && best_clear.is_none()
                    && best_fallback.is_none_or(|(best_index, best_rank)| {
                        match rank.partial_cmp(&best_rank) {
                            Some(Ordering::Greater) => true,
                            Some(Ordering::Equal) => index < best_index,
                            _ => false,
                        }
                    })
                {
                    best_fallback = Some((index, rank));
                }
            }
        }
        Ok(best_clear
            .map(|(index, _, _)| index)
            .or_else(|| best_fallback.map(|(index, _)| index)))
    }

    fn best(
        &self,
        slot: usize,
        eligible: impl Fn(&Candidate) -> bool,
    ) -> Result<Option<(usize, [f64; 5])>> {
        let mut winner: Option<(usize, [f64; 5])> = None;
        for (block, chunk) in self.candidates.chunks(CHUNK).enumerate() {
            crate::operation::check()?;
            for (offset, candidate) in chunk.iter().enumerate() {
                if eligible(candidate) {
                    let gray_tier = self.gray_tier(candidate, slot);
                    let rank = candidate.rank(gray_tier);
                    // All operands are finite or positive infinity. Keep the
                    // earliest ordinal on exact ties.
                    if winner.is_none_or(|(_, best)| rank > best) {
                        winner = Some((block * CHUNK + offset, rank));
                    }
                }
            }
        }
        Ok(winner)
    }

    fn select(&mut self, index: usize) -> Result<OpaqueColor> {
        let candidate = &mut self.candidates[index];
        candidate.used = true;
        let coordinates = candidate.coordinates.clone();
        let rgb = candidate.rgb;
        crate::data::source::reserve_source(&mut self.selected, 1)?;
        self.selected.push(coordinates);
        Ok(rgb)
    }

    fn update(&mut self) -> Result<()> {
        let selected = self.selected.last().expect("newly selected color");
        for chunk in self.candidates.chunks_mut(CHUNK) {
            crate::operation::check()?;
            for candidate in chunk {
                if !candidate.used {
                    let count = candidate.include(selected);
                    #[cfg(test)]
                    {
                        self.comparisons += count;
                    }
                    #[cfg(not(test))]
                    let _ = count;
                }
            }
        }
        Ok(())
    }
}

fn quantize(lab: Oklab) -> Result<OpaqueColor> {
    let ((r, g, b), _) = lab.reduced_rgb()?;
    Ok(OpaqueColor::rgb(r, g, b))
}

fn hue_alternatives(lab: Oklab) -> impl Iterator<Item = (f64, Result<OpaqueColor>)> {
    [
        -0.04, 0.04, -0.08, 0.08, -0.12, 0.12, -0.16, 0.16, -0.20, 0.20, -0.24, 0.24, -0.28, 0.28,
        -0.32, 0.32, -0.36, 0.36, -0.40, 0.40, -0.44, 0.44, -0.48, 0.48, -0.52, 0.52, -0.56, 0.56,
    ]
    .into_iter()
    .map(move |offset: f64| {
        (
            offset.abs(),
            quantize(Oklab {
                l: (lab.l + offset).clamp(0.05, 0.95),
                ..lab
            }),
        )
    })
    .chain(
        [0.60, 0.68, 0.76, 0.84, 0.92]
            .into_iter()
            .filter(move |_| lab.a.hypot(lab.b) < 0.002)
            .map(move |l| ((l - lab.l).abs(), quantize(Oklab { l, a: 0.0, b: 0.0 }))),
    )
}

fn norm_aux_period(period: Option<usize>) -> Option<usize> {
    period.filter(|&p| p > 1)
}

fn norm_f64(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

fn cmp_opt_bg(left: Option<Background>, right: Option<Background>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(a), Some(b)) => a.cmp_canonical(b),
    }
}

fn cmp_opt_f64(left: Option<f64>, right: Option<f64>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(a), Some(b)) => norm_f64(a).total_cmp(&norm_f64(b)),
    }
}

fn cmp_opt_pair(left: Option<(f64, f64)>, right: Option<(f64, f64)>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some((a0, a1)), Some((b0, b1))) => norm_f64(a0)
            .total_cmp(&norm_f64(b0))
            .then_with(|| norm_f64(a1).total_cmp(&norm_f64(b1))),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoricalBackgrounds {
    pub(crate) surface: Background,
    pub(crate) key: Option<Background>,
}

impl CategoricalBackgrounds {
    fn normalize(self) -> Self {
        Self {
            surface: self.surface.normalize(),
            key: self.key.map(Background::normalize),
        }
    }

    fn cmp_canonical(self, other: Self) -> Ordering {
        self.surface
            .cmp_canonical(other.surface)
            .then_with(|| cmp_opt_bg(self.key, other.key))
    }
}

/// The meaning and nominal size of the paint are part of the palette key.
/// These dimensions do not establish that a mark has enough device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CategoricalUse {
    Point {
        alpha: f64,
        legend_alpha: f64,
        radius: f64,
        aux_period: Option<usize>,
    },
    Area {
        alpha: f64,
        legend_alpha: f64,
        breadth: f64,
        aux_period: Option<usize>,
    },
    Line {
        alpha: f64,
        width: f64,
        band_alpha: Option<f64>,
        marker: Option<(f64, f64)>,
        legend_alpha: f64,
        legend_band_alpha: Option<f64>,
        aux_period: Option<usize>,
    },
}

impl CategoricalUse {
    const fn aux_period(self) -> Option<usize> {
        match self {
            Self::Point { aux_period, .. }
            | Self::Area { aux_period, .. }
            | Self::Line { aux_period, .. } => aux_period,
        }
    }

    fn normalize(self) -> Self {
        match self {
            Self::Point {
                alpha,
                legend_alpha,
                radius,
                aux_period,
            } => Self::Point {
                alpha: norm_f64(alpha),
                legend_alpha: norm_f64(legend_alpha),
                radius: norm_f64(radius),
                aux_period: norm_aux_period(aux_period),
            },
            Self::Area {
                alpha,
                legend_alpha,
                breadth,
                aux_period,
            } => Self::Area {
                alpha: norm_f64(alpha),
                legend_alpha: norm_f64(legend_alpha),
                breadth: norm_f64(breadth),
                aux_period: norm_aux_period(aux_period),
            },
            Self::Line {
                alpha,
                width,
                band_alpha,
                marker,
                legend_alpha,
                legend_band_alpha,
                aux_period,
            } => Self::Line {
                alpha: norm_f64(alpha),
                width: norm_f64(width),
                band_alpha: band_alpha.map(norm_f64),
                marker: marker.map(|(a, r)| (norm_f64(a), norm_f64(r))),
                legend_alpha: norm_f64(legend_alpha),
                legend_band_alpha: legend_band_alpha.map(norm_f64),
                aux_period: norm_aux_period(aux_period),
            },
        }
    }

    const fn discriminant(self) -> u8 {
        match self {
            Self::Point { .. } => 0,
            Self::Area { .. } => 1,
            Self::Line { .. } => 2,
        }
    }

    fn cmp_canonical(self, other: Self) -> Ordering {
        self.discriminant()
            .cmp(&other.discriminant())
            .then_with(|| match (self, other) {
                (
                    Self::Point {
                        alpha: a0,
                        legend_alpha: la0,
                        radius: r0,
                        aux_period: p0,
                    },
                    Self::Point {
                        alpha: a1,
                        legend_alpha: la1,
                        radius: r1,
                        aux_period: p1,
                    },
                ) => norm_f64(a0)
                    .total_cmp(&norm_f64(a1))
                    .then_with(|| norm_f64(la0).total_cmp(&norm_f64(la1)))
                    .then_with(|| norm_f64(r0).total_cmp(&norm_f64(r1)))
                    .then_with(|| norm_aux_period(p0).cmp(&norm_aux_period(p1))),
                (
                    Self::Area {
                        alpha: a0,
                        legend_alpha: la0,
                        breadth: b0,
                        aux_period: p0,
                    },
                    Self::Area {
                        alpha: a1,
                        legend_alpha: la1,
                        breadth: b1,
                        aux_period: p1,
                    },
                ) => norm_f64(a0)
                    .total_cmp(&norm_f64(a1))
                    .then_with(|| norm_f64(la0).total_cmp(&norm_f64(la1)))
                    .then_with(|| norm_f64(b0).total_cmp(&norm_f64(b1)))
                    .then_with(|| norm_aux_period(p0).cmp(&norm_aux_period(p1))),
                (
                    Self::Line {
                        alpha: a0,
                        width: w0,
                        band_alpha: ba0,
                        marker: m0,
                        legend_alpha: key0,
                        legend_band_alpha: band_key0,
                        aux_period: p0,
                    },
                    Self::Line {
                        alpha: a1,
                        width: w1,
                        band_alpha: ba1,
                        marker: m1,
                        legend_alpha: key1,
                        legend_band_alpha: band_key1,
                        aux_period: p1,
                    },
                ) => norm_f64(a0)
                    .total_cmp(&norm_f64(a1))
                    .then_with(|| norm_f64(w0).total_cmp(&norm_f64(w1)))
                    .then_with(|| cmp_opt_f64(ba0, ba1))
                    .then_with(|| cmp_opt_pair(m0, m1))
                    .then_with(|| norm_f64(key0).total_cmp(&norm_f64(key1)))
                    .then_with(|| cmp_opt_f64(band_key0, band_key1))
                    .then_with(|| norm_aux_period(p0).cmp(&norm_aux_period(p1))),
                _ => Ordering::Equal,
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoricalConditions {
    pub(crate) backgrounds: CategoricalBackgrounds,
    pub(crate) alternate_key: Option<Background>,
    pub(crate) usage: CategoricalUse,
}

impl CategoricalConditions {
    fn normalize(self) -> Self {
        Self {
            backgrounds: self.backgrounds.normalize(),
            alternate_key: self.alternate_key.map(Background::normalize),
            usage: self.usage.normalize(),
        }
    }

    fn cmp_canonical(&self, other: &Self) -> Ordering {
        self.backgrounds
            .cmp_canonical(other.backgrounds)
            .then_with(|| cmp_opt_bg(self.alternate_key, other.alternate_key))
            .then_with(|| self.usage.cmp_canonical(other.usage))
    }

    fn sample(self, color: OpaqueColor) -> Result<(f64, [u8; 3])> {
        let surface = self.backgrounds.surface;
        let (mut ratio, pixel) = match self.usage {
            CategoricalUse::Point { alpha, .. } | CategoricalUse::Area { alpha, .. } => {
                surface.encoded_mark_sample(color, alpha)?
            }
            CategoricalUse::Line {
                alpha,
                band_alpha,
                marker,
                ..
            } => Self::line_sample(surface, color, alpha, band_alpha, marker.map(|m| m.0))?,
        };
        for key in [self.backgrounds.key, self.alternate_key]
            .into_iter()
            .flatten()
        {
            let key_ratio = match self.usage {
                CategoricalUse::Point { legend_alpha, .. }
                | CategoricalUse::Area { legend_alpha, .. } => {
                    key.encoded_mark_sample(color, legend_alpha)?.0
                }
                CategoricalUse::Line {
                    legend_alpha,
                    legend_band_alpha,
                    marker,
                    ..
                } => {
                    Self::line_sample(
                        key,
                        color,
                        legend_alpha,
                        legend_band_alpha,
                        marker.map(|m| m.0),
                    )?
                    .0
                }
            };
            ratio = ratio.min(key_ratio);
        }
        Ok((ratio, pixel))
    }

    fn line_sample(
        background: Background,
        color: OpaqueColor,
        alpha: f64,
        band_alpha: Option<f64>,
        marker_alpha: Option<f64>,
    ) -> Result<(f64, [u8; 3])> {
        let (outside, _) = background.encoded_mark_sample(color, alpha)?;
        let local = if let Some(band_alpha) = band_alpha {
            background.mark(color, band_alpha)?
        } else {
            background
        };
        let (inside, visible) = local.encoded_mark_sample(color, alpha)?;
        let mut minimum = outside.min(inside);
        if let Some(alpha) = marker_alpha {
            minimum = minimum
                .min(background.encoded_mark_sample(color, alpha)?.0)
                .min(local.encoded_mark_sample(color, alpha)?.0);
        }
        Ok((minimum, visible))
    }
}

fn canonicalize(conditions: &[CategoricalConditions]) -> Result<Vec<CategoricalConditions>> {
    if conditions.is_empty() {
        return Err(Error::Render(
            "automatic categorical palette requires at least one condition".into(),
        ));
    }
    let mut canonical = Vec::new();
    crate::data::source::reserve_source(&mut canonical, conditions.len())?;
    for &condition in conditions {
        crate::operation::check()?;
        canonical.push(condition.normalize());
    }
    crate::data::source::sort_source_by(&mut canonical, CategoricalConditions::cmp_canonical)?;
    canonical.dedup_by(|a, b| a.cmp_canonical(b).is_eq());
    Ok(canonical)
}

fn effective_aux_period(conditions: &[CategoricalConditions]) -> Option<usize> {
    let first = norm_aux_period(conditions.first()?.usage.aux_period())?;
    conditions
        .iter()
        .all(|condition| norm_aux_period(condition.usage.aux_period()) == Some(first))
        .then_some(first)
}

#[derive(Clone, Debug)]
struct Prefix {
    pool: Pool,
    seeds: Vec<(OpaqueColor, Oklab)>,
    character: PaletteCharacter,
    ordinal: usize,
    colors: Vec<OpaqueColor>,
}

impl Prefix {
    fn new(seeds: &[OpaqueColor], conditions: Vec<CategoricalConditions>) -> Result<Self> {
        if conditions.is_empty() {
            return Err(Error::Render(
                "automatic categorical palette requires at least one condition".into(),
            ));
        }
        let aux_period = effective_aux_period(&conditions);
        let observers = [
            CvdSpec::protan(0.5)?,
            CvdSpec::protan(1.0)?,
            CvdSpec::deutan(0.5)?,
            CvdSpec::deutan(1.0)?,
            CvdSpec::tritan(0.5)?,
            CvdSpec::tritan(1.0)?,
        ]
        .map(CvdSpec::observer);
        let grayscale = CvdSpec::grayscale().observer();
        let mut pool = Pool {
            candidates: Vec::new(),
            indices: HashMap::new(),
            selected: Vec::new(),
            conditions,
            aux_period,
            observers,
            grayscale,
            #[cfg(test)]
            comparisons: 0,
            #[cfg(test)]
            cvd_simulations: 0,
        };
        if seeds.is_empty() {
            return Err(Error::Data(
                "extendable color palette requires a nonempty prefix".into(),
            ));
        }
        let count = u32::try_from(seeds.len()).map_err(|_| {
            Error::Render("palette seed count exceeds exact color arithmetic".into())
        })?;
        let mut labs = Vec::new();
        crate::data::source::reserve_source(&mut labs, seeds.len())?;
        let (mut lightness, mut chroma) = (0.0, 0.0);
        for (slot, &seed) in seeds.iter().enumerate() {
            crate::operation::checkpoint()?;
            let lab = Oklab::from_rgb(seed.as_rgb())?;
            lightness += lab.l;
            chroma += (lab.a * lab.a + lab.b * lab.b).sqrt();
            labs.push((seed, lab));
            pool.admit(seed, Some(slot))?;
        }
        let character = PaletteCharacter {
            lightness: lightness / f64::from(count),
            chroma: (chroma / f64::from(count)).max(0.08),
        };
        Ok(Self {
            pool,
            seeds: labs,
            character,
            ordinal: 0,
            colors: Vec::new(),
        })
    }

    fn extend(&mut self, requested: usize) -> Result<()> {
        let Self {
            pool,
            seeds,
            character,
            ordinal,
            colors,
        } = self;
        for slot in colors.len()..requested {
            crate::operation::checkpoint()?;
            let anchor = match seeds.get(slot) {
                Some(&(seed, lab)) => pool.anchor(seed, lab, slot)?,
                None => None,
            };
            let index = if let Some(index) = anchor {
                index
            } else {
                let mut limit = INITIAL_RING
                    .saturating_add(32_usize.saturating_mul(slot.saturating_sub(seeds.len())))
                    .min(RING_CAPACITY);
                loop {
                    while *ordinal < limit {
                        crate::operation::check()?;
                        pool.admit(
                            quantize(categorical_candidate_lab(*character, *ordinal))?,
                            None,
                        )?;
                        *ordinal += 1;
                    }
                    if let Some((index, rank)) = pool.best(slot, |candidate| {
                        !candidate.used && candidate.seed_slot.is_none_or(|owner| owner <= slot)
                    })? {
                        let visibility_ok = rank[0] >= 1.0;
                        let tiers_ok = rank[1] >= 1.0 && rank[2] >= 1.0;
                        if (visibility_ok && (tiers_ok || *ordinal >= STRATIFICATION_RING))
                            || *ordinal == RING_CAPACITY
                        {
                            break index;
                        }
                    } else if *ordinal == RING_CAPACITY {
                        return Err(Error::Data(EXHAUSTED_PALETTE.into()));
                    }
                    limit = (*ordinal + RING_EXPAND_STEP).min(RING_CAPACITY);
                }
            };
            crate::data::source::reserve_source(colors, 1)?;
            colors.push(pool.select(index)?);
            pool.update()?;
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub(in crate::theme) struct AutomaticPalettes {
    entries: Vec<Arc<Prefix>>,
}

impl AutomaticPalettes {
    fn find(&self, seeds: &[OpaqueColor], conditions: &[CategoricalConditions]) -> Option<usize> {
        self.entries.iter().position(|entry| {
            entry.pool.conditions.as_slice() == conditions
                && entry.seeds.iter().map(|(seed, _)| seed).eq(seeds)
        })
    }
}

fn select_canonical(
    seeds: &[OpaqueColor],
    requested: usize,
    canonical: Vec<CategoricalConditions>,
    operation: &crate::font::canonical::OperationContext,
) -> Result<Vec<Option<OpaqueColor>>> {
    if requested == 0 {
        return Ok(Vec::new());
    }
    let lock = || {
        operation
            .palette_cache
            .lock()
            .map_err(|_| Error::Render("resolved palette cache synchronization failed".into()))
    };
    let prior = {
        let cache = lock()?;
        let auto = &cache.automatic;
        auto.find(seeds, &canonical)
            .map(|index| Arc::clone(&auto.entries[index]))
    };
    let resolved = if let Some(hit) = prior
        .as_ref()
        .filter(|entry| entry.colors.len() >= requested)
    {
        Arc::clone(hit)
    } else {
        let mut next = match prior {
            Some(ref entry) => (**entry).clone(),
            None => Prefix::new(seeds, canonical)?,
        };
        next.extend(requested)?;
        let next = crate::data::source::source_arc(next)?;
        let mut cache = lock()?;
        let auto = &mut cache.automatic;
        if let Some(index) = auto.find(seeds, &next.pool.conditions) {
            if auto.entries[index].colors.len() >= requested {
                Arc::clone(&auto.entries[index])
            } else {
                auto.entries[index] = Arc::clone(&next);
                next
            }
        } else {
            crate::data::source::reserve_source(&mut auto.entries, 1)?;
            auto.entries.push(Arc::clone(&next));
            next
        }
    };
    crate::data::source::collect_source(
        resolved.colors[..requested]
            .iter()
            .copied()
            .map(|color| Ok(Some(color))),
    )
}

pub(in crate::theme) fn select(
    seeds: &[OpaqueColor],
    requested: usize,
    conditions: &[CategoricalConditions],
    operation: &crate::font::canonical::OperationContext,
) -> Result<Vec<Option<OpaqueColor>>> {
    if requested == 0 {
        return Ok(Vec::new());
    }
    let canonical = canonicalize(conditions)?;
    select_canonical(seeds, requested, canonical, operation)
}

#[cfg(test)]
fn worst_visibility(
    colors: &[Option<OpaqueColor>],
    conditions: &[CategoricalConditions],
) -> Result<f64> {
    let mut worst = 1.0_f64;
    for color in colors.iter().flatten() {
        for &condition in conditions {
            crate::operation::check()?;
            let (ratio, _) = condition.sample(*color)?;
            worst = worst.min((ratio / TARGET).min(1.0));
        }
    }
    Ok(worst)
}

fn cvd_observers() -> Result<[Observer; OBSERVERS]> {
    Ok([
        CvdSpec::protan(0.5)?,
        CvdSpec::protan(1.0)?,
        CvdSpec::deutan(0.5)?,
        CvdSpec::deutan(1.0)?,
        CvdSpec::tritan(0.5)?,
        CvdSpec::tritan(1.0)?,
    ]
    .map(CvdSpec::observer))
}

pub(crate) const AUXILIARY_POINT_SHAPE_COUNT: usize = 11;

pub(crate) fn auxiliary_point_shape(slot: usize) -> crate::style::PointShape {
    use crate::style::PointShape;
    match slot % AUXILIARY_POINT_SHAPE_COUNT {
        0 => PointShape::Circle,
        1 => PointShape::Plus,
        2 => PointShape::Square,
        3 => PointShape::Cross,
        4 => PointShape::TriangleUp,
        5 => PointShape::HollowCircle,
        6 => PointShape::Diamond,
        7 => PointShape::Asterisk,
        8 => PointShape::HollowSquare,
        9 => PointShape::HollowTriangleUp,
        _ => PointShape::HollowDiamond,
    }
}

pub(crate) const AUXILIARY_LINE_PATTERN_COUNT: usize = 4;

pub(crate) fn auxiliary_line_pattern(slot: usize) -> Result<crate::style::LinePattern> {
    use crate::style::LinePattern;
    match slot % AUXILIARY_LINE_PATTERN_COUNT {
        0 => Ok(LinePattern::Solid),
        1 => Ok(LinePattern::Dashed),
        2 => LinePattern::dashes([1.5, 2.5], 0.0),
        _ => LinePattern::dashes([6.0, 2.5, 1.5, 2.5], 0.0),
    }
}

pub(crate) const AUXILIARY_AREA_HATCH_COUNT: usize = 6;

const HATCH_CONTRAST_FLOOR: f64 = 3.0;
const HATCH_LIGHTNESS_PIVOT: f64 = 0.52;

fn rgb_contrast_ratio(first: (u8, u8, u8), second: (u8, u8, u8)) -> f64 {
    use crate::theme::contrast::{contrast, linear_channel, luminance};
    let lum_a = luminance([
        linear_channel(first.0),
        linear_channel(first.1),
        linear_channel(first.2),
    ]);
    let lum_b = luminance([
        linear_channel(second.0),
        linear_channel(second.1),
        linear_channel(second.2),
    ]);
    contrast(lum_a, lum_b)
}

fn step_hatch_line_rgb(
    base_rgb: (u8, u8, u8),
    base_lab: Oklab,
    lighter: bool,
) -> Result<Option<(u8, u8, u8)>> {
    const STEP: f64 = 0.02;
    const STEPS: usize = 50;
    for i in 1..=STEPS {
        let delta = STEP * f64::from(u32::try_from(i).expect("bounded step"));
        let l = if lighter {
            (base_lab.l + delta).min(1.0)
        } else {
            (base_lab.l - delta).max(0.0)
        };
        let (candidate, _) = Oklab {
            l,
            a: base_lab.a,
            b: base_lab.b,
        }
        .reduced_rgb()?;
        if rgb_contrast_ratio(candidate, base_rgb) >= HATCH_CONTRAST_FLOOR {
            return Ok(Some(candidate));
        }
        if (lighter && l >= 1.0) || (!lighter && l <= 0.0) {
            break;
        }
    }
    let extreme = if lighter { (255, 255, 255) } else { (0, 0, 0) };
    if rgb_contrast_ratio(extreme, base_rgb) >= HATCH_CONTRAST_FLOOR {
        return Ok(Some(extreme));
    }
    Ok(None)
}

fn adaptive_hatch_line_color(fill: crate::Color) -> Result<crate::Color> {
    let base_rgb = (fill.red(), fill.green(), fill.blue());
    let base_lab = Oklab::from_rgb(base_rgb)?;
    let prefer_lighter = base_lab.l <= HATCH_LIGHTNESS_PIVOT;
    let rgb = if let Some(rgb) = step_hatch_line_rgb(base_rgb, base_lab, prefer_lighter)? {
        rgb
    } else if let Some(rgb) = step_hatch_line_rgb(base_rgb, base_lab, !prefer_lighter)? {
        rgb
    } else if rgb_contrast_ratio((255, 255, 255), base_rgb)
        >= rgb_contrast_ratio((0, 0, 0), base_rgb)
    {
        (255, 255, 255)
    } else {
        (0, 0, 0)
    };
    Ok(crate::Color::rgb(rgb.0, rgb.1, rgb.2).with_alpha(fill.get_alpha()))
}

pub(crate) fn auxiliary_area_hatch(
    slot: usize,
    fill: crate::Color,
) -> Result<Option<crate::style::HatchPaint>> {
    let (angle, spacing, width) = match slot % AUXILIARY_AREA_HATCH_COUNT {
        0 => return Ok(None),
        1 => (45.0, 8.0, 1.2),
        2 => (135.0, 8.0, 1.2),
        3 => (0.0, 7.0, 1.2),
        4 => (90.0, 7.0, 1.2),
        _ => (45.0, 9.0, 2.0),
    };
    let color = adaptive_hatch_line_color(fill)?;
    Ok(Some(crate::style::HatchPaint {
        angle,
        spacing,
        width,
        color,
        background: Some(fill),
        origin: (0.0, 0.0),
    }))
}

fn oklab_distance_sq(left: Oklab, right: Oklab) -> f64 {
    let dl = left.l - right.l;
    let da = left.a - right.a;
    let db = left.b - right.b;
    dl * dl + da * da + db * db
}

/// Inspect resolved categorical colors across normal vision, the 6 CVD
/// observers, and (at high cardinality, `>= 7` categories) grayscale under
/// `conditions`. Returns `true` when at least two colors are present and any
/// pair under any condition falls below `0.07` OKLab in normal vision or any
/// CVD observer, or falls below `0.05` OKLab in grayscale with 7+ categories.
pub(in crate::theme) fn needs_auxiliary_cue(
    colors: &[Option<OpaqueColor>],
    conditions: &[CategoricalConditions],
) -> Result<bool> {
    let present = colors.iter().filter(|c| c.is_some()).count();
    if present < 2 || conditions.is_empty() {
        return Ok(false);
    }
    let canonical = canonicalize(conditions)?;
    let check_grayscale = present >= GRAYSCALE_AUXILIARY_MIN_CATEGORIES;
    let grayscale = check_grayscale.then(|| CvdSpec::grayscale().observer());
    let observers = cvd_observers()?;
    let gray_sq = GRAYSCALE_AUXILIARY_THRESHOLD * GRAYSCALE_AUXILIARY_THRESHOLD;
    let cvd_sq = CVD_AUXILIARY_THRESHOLD * CVD_AUXILIARY_THRESHOLD;

    // Pre-allocate once per call for the small slot count K.
    let mut simulated: Vec<(Coordinates, Option<Oklab>)> = Vec::new();
    crate::data::source::reserve_source(&mut simulated, present)?;

    for &condition in &canonical {
        crate::operation::check()?;
        simulated.clear();
        for color in colors.iter().flatten() {
            crate::operation::check()?;
            let (_, pixel) = condition.sample(*color)?;
            let mut row = [Oklab::from_rgb((pixel[0], pixel[1], pixel[2]))?; CONDITIONS];
            for (slot, observer) in row[1..].iter_mut().zip(&observers) {
                let [r, g, b] = observer.rgb(pixel)?;
                *slot = Oklab::from_rgb((r, g, b))?;
            }
            let gray = match &grayscale {
                Some(observer) => {
                    let [gr, gg, gb] = observer.rgb(pixel)?;
                    Some(Oklab::from_rgb((gr, gg, gb))?)
                }
                None => None,
            };
            simulated.push((row, gray));
        }
        for i in 0..simulated.len() {
            crate::operation::check()?;
            let (left, left_gray) = &simulated[i];
            for (right, right_gray) in &simulated[i + 1..] {
                if let (Some(lg), Some(rg)) = (left_gray, right_gray) {
                    if oklab_distance_sq(*lg, *rg) < gray_sq {
                        return Ok(true);
                    }
                }
                for (a, b) in left.iter().zip(right.iter()) {
                    if oklab_distance_sq(*a, *b) < cvd_sq {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}

/// Select a prefix-stable palette across `conditions` on a single path
/// (without altering caller or theme alpha) and report whether auxiliary cues
/// are needed for CVD or high-cardinality grayscale separation.
/// Returns `(colors, auxiliary_cue)`.
pub(in crate::theme) fn select_adaptive(
    seeds: &[OpaqueColor],
    requested: usize,
    conditions: &[CategoricalConditions],
    operation: &crate::font::canonical::OperationContext,
) -> Result<(Vec<Option<OpaqueColor>>, bool)> {
    if requested == 0 {
        return Ok((Vec::new(), false));
    }
    let canonical = canonicalize(conditions)?;
    let colors = select_canonical(seeds, requested, canonical.clone(), operation)?;
    let aux = needs_auxiliary_cue(&colors, &canonical)?;
    Ok((colors, aux))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::{CancelToken, OperationOptions};
    use crate::{Color, Theme};

    fn point_condition(panel: Color, alpha: f64) -> CategoricalConditions {
        point_condition_with_period(panel, alpha, Some(AUXILIARY_POINT_SHAPE_COUNT))
    }

    fn point_condition_with_period(
        panel: Color,
        alpha: f64,
        aux_period: Option<usize>,
    ) -> CategoricalConditions {
        let surface = Background::known_surface(panel, panel).unwrap();
        CategoricalConditions {
            backgrounds: CategoricalBackgrounds {
                surface,
                key: Some(surface),
            },
            alternate_key: None,
            usage: CategoricalUse::Point {
                alpha,
                legend_alpha: alpha,
                radius: 3.0,
                aux_period,
            },
        }
    }

    #[test]
    fn automatic_points_preserve_prefixes_and_update_each_pair_once() -> Result<()> {
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        for panel in [Color::rgb(255, 255, 255), Color::rgb(20, 32, 51)] {
            let conditions = point_condition(panel, 1.0);
            let small = select(seeds, 2, &[conditions], &operation)?;
            let full = select(seeds, 12, &[conditions], &operation)?;
            assert_eq!(small, full[..2]);
            assert!(full
                .iter()
                .copied()
                .take(4)
                .eq(seeds.iter().copied().take(4).map(Some)));
            let snapshot = |c: CategoricalConditions| {
                let canonical = canonicalize(&[c]).unwrap();
                let cache = operation.palette_cache.lock().unwrap();
                Arc::clone(
                    &cache.automatic.entries[cache.automatic.find(seeds, &canonical).unwrap()],
                )
            };
            let before = snapshot(conditions);
            for n in [2, 4, 8, 12] {
                assert_eq!(select(seeds, n, &[conditions], &operation)?, full[..n]);
            }
            assert!(Arc::ptr_eq(&before, &snapshot(conditions)));
            let mut uninterrupted = Prefix::new(seeds, canonicalize(&[conditions])?)?;
            uninterrupted.extend(12)?;
            assert_eq!(before.colors, uninterrupted.colors);
            assert_eq!(before.pool.comparisons, uninterrupted.pool.comparisons);
        }
        let white = Color::rgb(255, 255, 255);
        let surface = Background::known_surface(white, white).unwrap();
        let original = OpaqueColor::rgb(212, 119, 88);
        let conditions = CategoricalConditions {
            backgrounds: CategoricalBackgrounds { surface, key: None },
            alternate_key: None,
            usage: CategoricalUse::Line {
                alpha: 1.0,
                width: 1.8,
                band_alpha: Some(46.0 / 255.0),
                marker: None,
                legend_alpha: 1.0,
                legend_band_alpha: Some(46.0 / 255.0),
                aux_period: Some(AUXILIARY_LINE_PATTERN_COUNT),
            },
        };
        assert!(surface.encoded_mark_sample(original, 1.0)?.0 > TARGET);
        assert!(conditions.sample(original)?.0 < TARGET);
        assert!(conditions.sample(OpaqueColor::rgb(192, 101, 70))?.0 > TARGET);
        assert_eq!(
            operation
                .palette_cache
                .lock()
                .unwrap()
                .automatic
                .entries
                .len(),
            2
        );
        Ok(())
    }

    #[test]
    fn multi_background_selection_is_order_invariant_prefix_stable_and_deduplicates_opaque_cvd(
    ) -> Result<()> {
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        let white = point_condition(Color::rgb(255, 255, 255), 1.0);
        let dark = point_condition(Color::rgb(20, 32, 51), 1.0);

        let forward = select(seeds, 12, &[white, dark], &operation)?;
        let reversed = select(seeds, 12, &[dark, white], &operation)?;
        let duplicated = select(seeds, 12, &[dark, white, dark], &operation)?;
        assert_eq!(forward, reversed);
        assert_eq!(forward, duplicated);

        // Canonicalization shares one cache entry across permutations and duplicates.
        {
            let cache = operation.palette_cache.lock().unwrap();
            assert_eq!(cache.automatic.entries.len(), 1);
            let entry = &cache.automatic.entries[0];
            // Opaque dual backgrounds share one visible pixel per candidate, so CVD
            // simulation runs once per admitted candidate rather than twice.
            assert_eq!(entry.pool.cvd_simulations, entry.pool.candidates.len());
        }

        // Prefix stability across n = 2, 4, 8, 12 on dual backgrounds.
        let fresh = crate::font::canonical::OperationContext::new();
        let full = select(seeds, 12, &[white, dark], &fresh)?;
        for n in [2, 4, 8, 12] {
            let independent = crate::font::canonical::OperationContext::new();
            assert_eq!(select(seeds, n, &[white, dark], &independent)?, full[..n]);
            assert_eq!(select(seeds, n, &[dark, white], &independent)?, full[..n]);
        }

        // Every selected color meets 3:1 on BOTH white and dark backgrounds.
        assert!(worst_visibility(&full, &[white, dark])? >= 1.0);
        Ok(())
    }

    #[test]
    fn single_path_selection_honors_opaque_and_translucent_alpha() -> Result<()> {
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        let white_opaque = point_condition(Color::rgb(255, 255, 255), 1.0);
        let dark_opaque = point_condition(Color::rgb(20, 32, 51), 1.0);

        // Opaque paint reaches 3:1 across dual white + dark backgrounds with prefix stability.
        let (opaque, _) = select_adaptive(seeds, 12, &[white_opaque, dark_opaque], &operation)?;
        assert!(worst_visibility(&opaque, &[white_opaque, dark_opaque])? >= 1.0);
        for n in [2, 4, 8, 12] {
            let fresh = crate::font::canonical::OperationContext::new();
            let (prefix, _) = select_adaptive(seeds, n, &[dark_opaque, white_opaque], &fresh)?;
            assert_eq!(prefix, opaque[..n]);
        }

        // Explicit translucent alpha is evaluated directly on the single path and never
        // silently upgraded to opaque, even when dual backgrounds cannot clear 3:1 at 0.60.
        let white_translucent = point_condition(Color::rgb(255, 255, 255), 0.60);
        let dark_translucent = point_condition(Color::rgb(20, 32, 51), 0.60);
        let (translucent, _) = select_adaptive(
            seeds,
            12,
            &[white_translucent, dark_translucent],
            &operation,
        )?;
        assert!(worst_visibility(&translucent, &[white_translucent, dark_translucent])? < 1.0);
        assert_ne!(translucent, opaque);

        // Single white background at opaque 1.0 keeps bright Publication seeds verbatim
        // without triggering auxiliary cues.
        let (pair, pair_aux) = select_adaptive(seeds, 2, &[white_opaque], &operation)?;
        assert!(!pair_aux);
        assert_eq!(
            pair,
            vec![
                Some(OpaqueColor::rgb(0, 114, 178)),
                Some(OpaqueColor::rgb(213, 94, 0)),
            ]
        );
        Ok(())
    }

    #[test]
    fn cancellation_during_palette_extension_returns_cancelled() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        let white = point_condition(Color::rgb(255, 255, 255), 1.0);
        let dark = point_condition(Color::rgb(20, 32, 51), 1.0);
        let token = CancelToken::new();
        let cancel_on_checkpoint = token.clone();
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_hook = Arc::clone(&seen);
        let options = OperationOptions::default()
            .cancellation(token)
            .with_interrupt_check(move |_| {
                if seen_hook.fetch_add(1, Ordering::Relaxed) >= 4 {
                    cancel_on_checkpoint.cancel();
                }
                Ok(())
            });
        let err = crate::operation::run(&options, || select(seeds, 12, &[white, dark], &operation))
            .expect_err("cancelled operation must fail");
        assert!(
            matches!(err, Error::Cancelled),
            "expected Cancelled, got {err:?}"
        );
        assert!(seen.load(Ordering::Relaxed) >= 4);
        assert!(operation
            .palette_cache
            .lock()
            .unwrap()
            .automatic
            .entries
            .is_empty());
    }

    #[test]
    fn needs_auxiliary_cue_detects_grayscale_and_cvd_collisions() -> Result<()> {
        let white = point_condition(Color::rgb(255, 255, 255), 1.0);
        // Single color never needs auxiliary cues.
        assert!(!needs_auxiliary_cue(
            &[Some(OpaqueColor::rgb(0, 114, 178))],
            &[white]
        )?);
        // Black vs medium-light sky blue: large grayscale and CVD separation.
        assert!(!needs_auxiliary_cue(
            &[
                Some(OpaqueColor::rgb(10, 10, 10)),
                Some(OpaqueColor::rgb(160, 190, 220)),
            ],
            &[white]
        )?);
        // Well-separated 4-color Okabe-Ito opaque prefix stays clean without auxiliary cues
        // even though pairs may share similar grayscale lightness.
        assert!(!needs_auxiliary_cue(
            &[
                Some(OpaqueColor::rgb(0, 114, 178)),
                Some(OpaqueColor::rgb(213, 94, 0)),
                Some(OpaqueColor::rgb(0, 158, 115)),
                Some(OpaqueColor::rgb(204, 121, 167)),
            ],
            &[white]
        )?);
        // Isoluminant red & green: genuine CVD collision triggers auxiliary cues even at K=2.
        assert!(needs_auxiliary_cue(
            &[
                Some(OpaqueColor::rgb(180, 70, 70)),
                Some(OpaqueColor::rgb(40, 130, 60)),
            ],
            &[white]
        )?);
        // High cardinality (>= 7 categories) activates auxiliary cues on grayscale compression.
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        let (seven, seven_aux) = select_adaptive(seeds, 7, &[white], &operation)?;
        assert_eq!(seven.len(), 7);
        assert!(seven_aux);
        // Line + band (K=3) keeps bright #0072B2 and #D55E00 verbatim and minimally shifts
        // slot 2 (#009E73 -> #00684B) to clear both 3:1 band contrast and the CVD floor.
        let white_surface =
            Background::known_surface(Color::rgb(255, 255, 255), Color::rgb(255, 255, 255))
                .unwrap();
        let line_band = CategoricalConditions {
            backgrounds: CategoricalBackgrounds {
                surface: white_surface,
                key: Some(white_surface),
            },
            alternate_key: None,
            usage: CategoricalUse::Line {
                alpha: 1.0,
                width: 1.8,
                band_alpha: Some(46.0 / 255.0),
                marker: None,
                legend_alpha: 1.0,
                legend_band_alpha: Some(46.0 / 255.0),
                aux_period: Some(AUXILIARY_LINE_PATTERN_COUNT),
            },
        };
        let (line3, line3_aux) = select_adaptive(seeds, 3, &[line_band], &operation)?;
        assert!(!line3_aux);
        assert_eq!(
            line3,
            vec![
                Some(OpaqueColor::rgb(0, 114, 178)),
                Some(OpaqueColor::rgb(213, 94, 0)),
                Some(OpaqueColor::rgb(0, 104, 75)),
            ]
        );
        // Slot 0 preserves Circle / Solid defaults; subsequent slots interleave
        // filled, open-stroke and hollow topologies across 11 distinct shapes before cycling.
        let expected_shapes = [
            crate::style::PointShape::Circle,
            crate::style::PointShape::Plus,
            crate::style::PointShape::Square,
            crate::style::PointShape::Cross,
            crate::style::PointShape::TriangleUp,
            crate::style::PointShape::HollowCircle,
            crate::style::PointShape::Diamond,
            crate::style::PointShape::Asterisk,
            crate::style::PointShape::HollowSquare,
            crate::style::PointShape::HollowTriangleUp,
            crate::style::PointShape::HollowDiamond,
        ];
        assert_eq!(expected_shapes.len(), AUXILIARY_POINT_SHAPE_COUNT);
        for (slot, expected) in expected_shapes.iter().enumerate() {
            assert_eq!(auxiliary_point_shape(slot), *expected);
            assert_eq!(
                auxiliary_point_shape(slot + AUXILIARY_POINT_SHAPE_COUNT),
                *expected
            );
        }
        // All 11 slots are pairwise distinct.
        for i in 0..expected_shapes.len() {
            for j in (i + 1)..expected_shapes.len() {
                assert_ne!(expected_shapes[i], expected_shapes[j]);
            }
        }
        assert_eq!(auxiliary_line_pattern(0)?, crate::style::LinePattern::Solid);
        assert_eq!(
            auxiliary_line_pattern(1)?,
            crate::style::LinePattern::Dashed
        );
        assert_ne!(auxiliary_line_pattern(2)?, auxiliary_line_pattern(1)?);
        assert_ne!(auxiliary_line_pattern(3)?, auxiliary_line_pattern(2)?);
        Ok(())
    }

    #[test]
    fn auxiliary_area_hatch_cycles_six_low_frequency_patterns_and_meets_contrast() -> Result<()> {
        assert_eq!(AUXILIARY_AREA_HATCH_COUNT, 6);
        let fill = Color::rgba(0, 114, 178, 0.85)?;
        assert!(auxiliary_area_hatch(0, fill)?.is_none());
        assert!(auxiliary_area_hatch(6, fill)?.is_none());

        let expected: [(usize, f64, f64, f64); 5] = [
            (1, 45.0, 8.0, 1.2),
            (2, 135.0, 8.0, 1.2),
            (3, 0.0, 7.0, 1.2),
            (4, 90.0, 7.0, 1.2),
            (5, 45.0, 9.0, 2.0),
        ];
        let mut specs = Vec::new();
        for &(slot, angle, spacing, width) in &expected {
            let hatch = auxiliary_area_hatch(slot, fill)?.expect("hatched slot");
            assert_eq!(hatch.angle.to_bits(), angle.to_bits());
            assert_eq!(hatch.spacing.to_bits(), spacing.to_bits());
            assert_eq!(hatch.width.to_bits(), width.to_bits());
            assert_eq!(hatch.origin, (0.0, 0.0));
            assert_eq!(hatch.background, Some(fill));
            assert_eq!(
                hatch.color.get_alpha().to_bits(),
                fill.get_alpha().to_bits()
            );
            assert_eq!(
                auxiliary_area_hatch(slot + AUXILIARY_AREA_HATCH_COUNT, fill)?,
                Some(hatch.clone())
            );
            specs.push(hatch);
        }
        // All 5 hatched patterns are pairwise distinct.
        for i in 0..specs.len() {
            for j in (i + 1)..specs.len() {
                assert_ne!(specs[i], specs[j]);
            }
        }

        // Verify >= 3.0:1 luminance contrast and lightness polarity across dark, mid, light,
        // boundary (~L=0.52), achromatic, and high-chroma bar fills.
        let samples = [
            (0, 0, 0),
            (20, 32, 51),
            (24, 67, 153),
            (135, 45, 73),
            (0, 114, 178),
            (119, 119, 119),
            (213, 94, 0),
            (0, 158, 115),
            (204, 121, 167),
            (230, 159, 0),
            (86, 180, 233),
            (240, 228, 66),
            (255, 255, 255),
            (0, 0, 255),
            (0, 50, 255),
            (180, 0, 255),
        ];
        for rgb in samples {
            let color = Color::rgb(rgb.0, rgb.1, rgb.2);
            let hatch = auxiliary_area_hatch(1, color)?.expect("hatched");
            let line_rgb = (hatch.color.red(), hatch.color.green(), hatch.color.blue());
            let ratio = rgb_contrast_ratio(line_rgb, rgb);
            assert!(
                ratio >= 3.0,
                "hatch line {line_rgb:?} against {rgb:?} had contrast {ratio:.3} < 3.0"
            );
            let base_lab = Oklab::from_rgb(rgb)?;
            let line_lab = Oklab::from_rgb(line_rgb)?;
            if base_lab.l <= HATCH_LIGHTNESS_PIVOT {
                assert!(
                    line_lab.l > base_lab.l,
                    "dark base {rgb:?} (L={:.3}) should pick lighter line, got L={:.3}",
                    base_lab.l,
                    line_lab.l
                );
            } else {
                assert!(
                    line_lab.l < base_lab.l,
                    "light base {rgb:?} (L={:.3}) should pick darker line, got L={:.3}",
                    base_lab.l,
                    line_lab.l
                );
            }
        }
        Ok(())
    }

    fn area_condition(panel: Color, aux_period: Option<usize>) -> CategoricalConditions {
        let surface = Background::known_surface(panel, panel).unwrap();
        CategoricalConditions {
            backgrounds: CategoricalBackgrounds {
                surface,
                key: Some(surface),
            },
            alternate_key: None,
            usage: CategoricalUse::Area {
                alpha: 1.0,
                legend_alpha: 1.0,
                breadth: 0.8,
                aux_period,
            },
        }
    }

    struct PaletteMetrics {
        min_contrast: f64,
        min_same_aux_gray_dl: f64,
        worst_same_aux_pair: (usize, usize),
        min_all_gray_dl: f64,
        min_cvd_oklab: f64,
        worst_cvd_pair: (usize, usize),
        min_normal_oklab: f64,
    }

    fn measure_palette(
        colors: &[Option<OpaqueColor>],
        condition: &CategoricalConditions,
        period: Option<usize>,
    ) -> Result<PaletteMetrics> {
        let observers = cvd_observers()?;
        let grayscale = CvdSpec::grayscale().observer();
        let mut min_contrast = f64::INFINITY;
        let mut samples: Vec<(Coordinates, f64)> = Vec::new();
        for color in colors.iter().flatten() {
            let (ratio, pixel) = condition.sample(*color)?;
            min_contrast = min_contrast.min(ratio);
            let ordinary = Oklab::from_rgb((pixel[0], pixel[1], pixel[2]))?;
            let mut row = [ordinary; CONDITIONS];
            for (slot, observer) in row[1..].iter_mut().zip(&observers) {
                let [r, g, b] = observer.rgb(pixel)?;
                *slot = Oklab::from_rgb((r, g, b))?;
            }
            let [gr, gg, gb] = grayscale.rgb(pixel)?;
            let gray_l = Oklab::from_rgb((gr, gg, gb))?.l;
            samples.push((row, gray_l));
        }
        let mut min_same_aux_gray_dl = f64::INFINITY;
        let mut worst_same_aux_pair = (0, 0);
        let mut min_all_gray_dl = f64::INFINITY;
        let mut min_cvd_oklab = f64::INFINITY;
        let mut worst_cvd_pair = (0, 0);
        let mut min_normal_oklab = f64::INFINITY;
        for i in 0..samples.len() {
            for j in (i + 1)..samples.len() {
                let gray_dl = (samples[i].1 - samples[j].1).abs();
                min_all_gray_dl = min_all_gray_dl.min(gray_dl);
                if let Some(p) = period {
                    if i % p == j % p && gray_dl < min_same_aux_gray_dl {
                        min_same_aux_gray_dl = gray_dl;
                        worst_same_aux_pair = (i, j);
                    }
                }
                let normal = oklab_distance_sq(samples[i].0[0], samples[j].0[0]).sqrt();
                min_normal_oklab = min_normal_oklab.min(normal);
                for obs in 1..CONDITIONS {
                    let cvd = oklab_distance_sq(samples[i].0[obs], samples[j].0[obs]).sqrt();
                    if cvd < min_cvd_oklab {
                        min_cvd_oklab = cvd;
                        worst_cvd_pair = (i, j);
                    }
                }
            }
        }
        Ok(PaletteMetrics {
            min_contrast,
            min_same_aux_gray_dl,
            worst_same_aux_pair,
            min_all_gray_dl,
            min_cvd_oklab,
            worst_cvd_pair,
            min_normal_oklab,
        })
    }

    type PresetEntry = (&'static str, fn() -> Theme);

    fn built_in_presets() -> [PresetEntry; 4] {
        [
            ("Publication", Theme::publication),
            ("Nature", Theme::nature),
            ("Science", Theme::science),
            ("CHI", Theme::chi),
        ]
    }

    fn test_backdrops() -> [(&'static str, Color); 4] {
        [
            ("#FAFAF7", Color::rgb(250, 250, 247)),
            ("#FFFFFF", Color::rgb(255, 255, 255)),
            ("#17202B", Color::rgb(23, 32, 43)),
            ("#142033", Color::rgb(20, 32, 51)),
        ]
    }

    #[test]
    fn same_aux_stratification_for_bars_meets_contrast_gray_cvd_and_prefix_stability() -> Result<()>
    {
        let mut failures = Vec::new();
        for (preset_name, make_theme) in built_in_presets() {
            let theme = make_theme();
            let seeds = theme.color_scales().get_qualitative().colors();
            for (bg_name, bg) in test_backdrops() {
                let cond = area_condition(bg, Some(AUXILIARY_AREA_HATCH_COUNT));
                let op = crate::font::canonical::OperationContext::new();
                let c7 = select(seeds, 7, &[cond], &op)?;
                let c12 = select(seeds, 12, &[cond], &op)?;
                let c13 = select(seeds, 13, &[cond], &op)?;
                let c17 = select(seeds, 17, &[cond], &op)?;
                assert_eq!(c7, c12[..7], "{preset_name} {bg_name} bar prefix 7⊂12");
                assert_eq!(c12, c13[..12], "{preset_name} {bg_name} bar prefix 12⊂13");
                assert_eq!(c13, c17[..13], "{preset_name} {bg_name} bar prefix 13⊂17");

                // Independent cold contexts agree identically.
                let fresh_op = crate::font::canonical::OperationContext::new();
                assert_eq!(select(seeds, 12, &[cond], &fresh_op)?, c12);

                let m = measure_palette(&c12, &cond, Some(AUXILIARY_AREA_HATCH_COUNT))?;
                if m.min_contrast < TARGET {
                    failures.push(format!(
                        "{preset_name} {bg_name} bar12 min_contrast={:.3} < 3.0",
                        m.min_contrast
                    ));
                }
                if m.min_same_aux_gray_dl < SAME_AUX_GRAY_FLOOR {
                    failures.push(format!(
                        "{preset_name} {bg_name} bar12 min_same_aux_gray_dl={:.4} at {:?} < {SAME_AUX_GRAY_FLOOR}",
                        m.min_same_aux_gray_dl, m.worst_same_aux_pair
                    ));
                }
                if m.min_cvd_oklab < CVD_AUXILIARY_THRESHOLD {
                    failures.push(format!(
                        "{preset_name} {bg_name} bar12 min_cvd_oklab={:.4} at {:?} < {CVD_AUXILIARY_THRESHOLD}",
                        m.min_cvd_oklab, m.worst_cvd_pair
                    ));
                }
                if m.min_normal_oklab < CVD_AUXILIARY_THRESHOLD {
                    failures.push(format!(
                        "{preset_name} {bg_name} bar12 min_normal_oklab={:.4} < {CVD_AUXILIARY_THRESHOLD}",
                        m.min_normal_oklab
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "BAR12 failures:\n{}",
            failures.join("\n")
        );
        Ok(())
    }

    #[test]
    fn same_aux_stratification_for_scatter_meets_contrast_gray_cvd_and_prefix_stability(
    ) -> Result<()> {
        let mut failures = Vec::new();
        for (preset_name, make_theme) in built_in_presets() {
            let theme = make_theme();
            let seeds = theme.color_scales().get_qualitative().colors();
            for (bg_name, bg) in test_backdrops() {
                let cond = point_condition_with_period(bg, 1.0, Some(AUXILIARY_POINT_SHAPE_COUNT));
                let op = crate::font::canonical::OperationContext::new();
                let c7 = select(seeds, 7, &[cond], &op)?;
                let c12 = select(seeds, 12, &[cond], &op)?;
                let c13 = select(seeds, 13, &[cond], &op)?;
                let c17 = select(seeds, 17, &[cond], &op)?;
                assert_eq!(c7, c12[..7], "{preset_name} {bg_name} scatter prefix 7⊂12");
                assert_eq!(
                    c12,
                    c13[..12],
                    "{preset_name} {bg_name} scatter prefix 12⊂13"
                );
                assert_eq!(
                    c13,
                    c17[..13],
                    "{preset_name} {bg_name} scatter prefix 13⊂17"
                );

                let fresh_op = crate::font::canonical::OperationContext::new();
                assert_eq!(select(seeds, 12, &[cond], &fresh_op)?, c12);

                let m = measure_palette(&c12, &cond, Some(AUXILIARY_POINT_SHAPE_COUNT))?;
                if m.min_contrast < TARGET {
                    failures.push(format!(
                        "{preset_name} {bg_name} scatter12 min_contrast={:.3} < 3.0",
                        m.min_contrast
                    ));
                }
                if m.min_same_aux_gray_dl < SAME_AUX_GRAY_FLOOR {
                    failures.push(format!(
                        "{preset_name} {bg_name} scatter12 min_same_aux_gray_dl={:.4} at {:?} < {SAME_AUX_GRAY_FLOOR}",
                        m.min_same_aux_gray_dl, m.worst_same_aux_pair
                    ));
                }
                if m.min_cvd_oklab < CVD_AUXILIARY_THRESHOLD {
                    failures.push(format!(
                        "{preset_name} {bg_name} scatter12 min_cvd_oklab={:.4} at {:?} < {CVD_AUXILIARY_THRESHOLD}",
                        m.min_cvd_oklab, m.worst_cvd_pair
                    ));
                }
                if m.min_normal_oklab < CVD_AUXILIARY_THRESHOLD {
                    failures.push(format!(
                        "{preset_name} {bg_name} scatter12 min_normal_oklab={:.4} < {CVD_AUXILIARY_THRESHOLD}",
                        m.min_normal_oklab
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "SCATTER12 failures:\n{}",
            failures.join("\n")
        );
        Ok(())
    }

    #[test]
    fn unassisted_period_none_eliminates_exact_grayscale_collision_at_thirteen_categories(
    ) -> Result<()> {
        let theme = Theme::nature();
        let seeds = theme.color_scales().get_qualitative().colors();
        for bg in [Color::rgb(255, 255, 255), Color::rgb(250, 250, 247)] {
            let cond = point_condition_with_period(bg, 1.0, None);
            let op = crate::font::canonical::OperationContext::new();
            let c7 = select(seeds, 7, &[cond], &op)?;
            let c12 = select(seeds, 12, &[cond], &op)?;
            let c13 = select(seeds, 13, &[cond], &op)?;
            let c17 = select(seeds, 17, &[cond], &op)?;
            assert_eq!(c7, c12[..7]);
            assert_eq!(c12, c13[..12]);
            assert_eq!(c13, c17[..13]);

            let m = measure_palette(&c13, &cond, None)?;
            assert!(m.min_contrast >= TARGET);
            assert!(
                m.min_all_gray_dl > 0.01,
                "expected non-colliding grayscale separation at 13 categories, got {:.4}",
                m.min_all_gray_dl
            );
            assert!(m.min_cvd_oklab >= CVD_AUXILIARY_THRESHOLD);
            assert!(m.min_normal_oklab >= CVD_AUXILIARY_THRESHOLD);
        }
        Ok(())
    }

    #[test]
    fn low_cardinality_preserves_bright_seeds_and_cache_isolates_aux_periods() -> Result<()> {
        let white = Color::rgb(255, 255, 255);
        let pub_theme = Theme::publication();
        let pub_seeds = pub_theme.color_scales().get_qualitative().colors();
        let nat_theme = Theme::nature();
        let nat_seeds = nat_theme.color_scales().get_qualitative().colors();
        let op = crate::font::canonical::OperationContext::new();

        // Low-cardinality K <= 6 bars and K <= 11 scatter preserve bright seeds verbatim.
        let bar6 = area_condition(white, Some(AUXILIARY_AREA_HATCH_COUNT));
        let bar_none = area_condition(white, None);
        let pub_bar4 = select(pub_seeds, 4, &[bar6], &op)?;
        assert!(pub_bar4
            .iter()
            .copied()
            .eq(pub_seeds.iter().copied().take(4).map(Some)));
        assert_eq!(
            select(pub_seeds, 6, &[bar6], &op)?,
            select(pub_seeds, 6, &[bar_none], &op)?
        );
        let nat_bar5 = select(nat_seeds, 5, &[bar6], &op)?;
        assert!(nat_bar5
            .iter()
            .copied()
            .eq(nat_seeds.iter().copied().take(5).map(Some)));

        let scat11 = point_condition_with_period(white, 1.0, Some(AUXILIARY_POINT_SHAPE_COUNT));
        let pub_scat4 = select(pub_seeds, 4, &[scat11], &op)?;
        assert!(pub_scat4
            .iter()
            .copied()
            .eq(pub_seeds.iter().copied().take(4).map(Some)));
        let nat_scat5 = select(nat_seeds, 5, &[scat11], &op)?;
        assert!(nat_scat5
            .iter()
            .copied()
            .eq(nat_seeds.iter().copied().take(5).map(Some)));

        // Palette cache strictly isolates Some(6), Some(11), Some(4), and None on identical backdrop/alpha.
        let iso_op = crate::font::canonical::OperationContext::new();
        let p_none = point_condition_with_period(white, 1.0, None);
        let p_4 = point_condition_with_period(white, 1.0, Some(AUXILIARY_LINE_PATTERN_COUNT));
        let p_6 = point_condition_with_period(white, 1.0, Some(AUXILIARY_AREA_HATCH_COUNT));
        let p_11 = point_condition_with_period(white, 1.0, Some(AUXILIARY_POINT_SHAPE_COUNT));
        let _ = select(pub_seeds, 12, &[p_none], &iso_op)?;
        let _ = select(pub_seeds, 12, &[p_4], &iso_op)?;
        let _ = select(pub_seeds, 12, &[p_6], &iso_op)?;
        let _ = select(pub_seeds, 12, &[p_11], &iso_op)?;
        assert_eq!(
            iso_op.palette_cache.lock().unwrap().automatic.entries.len(),
            4
        );

        // Conservative effective_aux_period across multi-condition Full scopes.
        assert_eq!(
            effective_aux_period(&[p_6, area_condition(Color::rgb(23, 32, 43), Some(6))]),
            Some(6)
        );
        assert_eq!(effective_aux_period(&[p_6, p_11]), None);
        assert_eq!(effective_aux_period(&[p_6, p_none]), None);
        assert_eq!(effective_aux_period(&[p_none]), None);
        Ok(())
    }
}
