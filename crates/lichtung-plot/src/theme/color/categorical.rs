//! Selection for automatic, independently mapped categorical point colors.

use std::{collections::HashMap, sync::Arc};

use super::{
    candidate_lab, Oklab, PaletteCharacter, CHROMA_BANDS, EXHAUSTED_PALETTE, HUE_DIRECTIONS,
    LIGHTNESS_BANDS,
};
use crate::theme::{
    contrast::Background,
    cvd::{CvdSpec, Observer},
    OpaqueColor,
};
use crate::{Error, Result};

const OBSERVERS: usize = 6;
const CONDITIONS: usize = 1 + OBSERVERS;
const TARGET: f64 = 3.0;
const CHUNK: usize = 64;
const INITIAL_RING: usize = 8 * HUE_DIRECTIONS;
const RING_CAPACITY: usize = HUE_DIRECTIONS * LIGHTNESS_BANDS.len() * CHROMA_BANDS.len();

type Coordinates = [Oklab; CONDITIONS];

#[derive(Clone, Debug)]
struct Candidate {
    rgb: OpaqueColor,
    seed_slot: Option<usize>,
    coordinates: Coordinates,
    minima: [f64; CONDITIONS],
    visibility: f64,
    used: bool,
}

impl Candidate {
    fn include(&mut self, prior: &Coordinates) {
        for ((actual, prior), minimum) in self.coordinates.iter().zip(prior).zip(&mut self.minima) {
            let dl = actual.l - prior.l;
            let da = actual.a - prior.a;
            let db = actual.b - prior.b;
            *minimum = minimum.min(dl * dl + da * da + db * db);
        }
    }

    fn rank(&self) -> [f64; 3] {
        let (normal, cvd) = self.minima.split_first().expect("normal observation");
        let weakest = cvd.iter().copied().fold(f64::INFINITY, f64::min);
        [self.visibility, weakest, *normal]
    }

    fn admissible_anchor(&self) -> bool {
        !self.used && self.visibility >= 1.0 && self.minima.iter().all(|minimum| *minimum > 0.0)
    }
}

#[derive(Clone, Debug)]
struct Pool {
    candidates: Vec<Candidate>,
    indices: HashMap<OpaqueColor, usize>,
    selected: Vec<Coordinates>,
    conditions: CategoricalConditions,
    observers: [Observer; OBSERVERS],
    #[cfg(test)]
    comparisons: usize,
}

impl Pool {
    fn admit(&mut self, rgb: OpaqueColor, seed_slot: Option<usize>) -> Result<usize> {
        if let Some(index) = self.indices.get(&rgb) {
            return Ok(*index);
        }
        let (contrast, pixel) = self.conditions.sample(rgb)?;
        let ordinary = Oklab::from_rgb((pixel[0], pixel[1], pixel[2]))?;
        let mut coordinates = [ordinary; CONDITIONS];
        for (lab, observer) in coordinates[1..].iter_mut().zip(&self.observers) {
            let [r, g, b] = observer.rgb(pixel)?;
            *lab = Oklab::from_rgb((r, g, b))?;
        }
        let mut candidate = Candidate {
            rgb,
            seed_slot,
            coordinates,
            minima: [f64::INFINITY; CONDITIONS],
            visibility: (contrast / TARGET).min(1.0),
            used: false,
        };
        for chunk in self.selected.chunks(CHUNK) {
            crate::operation::check()?;
            for prior in chunk {
                candidate.include(prior);
            }
            #[cfg(test)]
            {
                self.comparisons += chunk.len();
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
        let index = self.indices[&seed];
        if self.candidates[index].admissible_anchor() {
            return Ok(Some(index));
        }
        // Admit variants only for the current unsatisfied role; reserve future
        // exact seed slots for their owners.
        let mut best: Option<(usize, [f64; 3])> = None;
        for variant in hue_alternatives(lab) {
            let index = self.admit(variant?, None)?;
            let candidate = &self.candidates[index];
            if candidate.admissible_anchor()
                && candidate.seed_slot.is_none_or(|owner| owner <= slot)
            {
                let rank = candidate.rank();
                if best.is_none_or(
                    |(best_index, best_rank)| match rank.partial_cmp(&best_rank) {
                        Some(std::cmp::Ordering::Greater) => true,
                        Some(std::cmp::Ordering::Equal) => index < best_index,
                        _ => false,
                    },
                ) {
                    best = Some((index, rank));
                }
            }
        }
        Ok(best.map(|(index, _)| index))
    }

    fn best(&self, eligible: impl Fn(&Candidate) -> bool) -> Result<Option<usize>> {
        let mut winner: Option<(usize, [f64; 3])> = None;
        for (block, chunk) in self.candidates.chunks(CHUNK).enumerate() {
            crate::operation::check()?;
            for (offset, candidate) in chunk.iter().enumerate() {
                if eligible(candidate) {
                    let rank = candidate.rank();
                    // All operands are finite or positive infinity. Keep the
                    // earliest ordinal on exact ties.
                    if winner.is_none_or(|(_, best)| rank > best) {
                        winner = Some((block * CHUNK + offset, rank));
                    }
                }
            }
        }
        Ok(winner.map(|(i, _)| i))
    }

    fn select(&mut self, index: usize) -> Result<OpaqueColor> {
        let candidate = &mut self.candidates[index];
        candidate.used = true;
        let coordinates = candidate.coordinates;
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
                    candidate.include(selected);
                    #[cfg(test)]
                    {
                        self.comparisons += 1;
                    }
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

fn hue_alternatives(lab: Oklab) -> impl Iterator<Item = Result<OpaqueColor>> {
    [-0.08, 0.08, -0.16, 0.16, -0.24, 0.24]
        .into_iter()
        .map(move |offset| {
            quantize(Oklab {
                l: (lab.l + offset).clamp(0.05, 0.95),
                ..lab
            })
        })
        .chain(
            [0.60, 0.68, 0.76, 0.84]
                .into_iter()
                .filter(move |_| lab.a.hypot(lab.b) < 0.002)
                .map(|l| quantize(Oklab { l, a: 0.0, b: 0.0 })),
        )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoricalBackgrounds {
    pub(crate) surface: Background,
    pub(crate) key: Option<Background>,
}

/// The meaning and nominal size of the paint are part of the palette key.
/// These dimensions do not establish that a mark has enough device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CategoricalUse {
    Point {
        alpha: f64,
        radius: f64,
    },
    Area {
        alpha: f64,
        legend_alpha: f64,
        breadth: f64,
    },
    Line {
        alpha: f64,
        width: f64,
        band_alpha: Option<f64>,
        marker: Option<(f64, f64)>,
        legend_alpha: f64,
        legend_band_alpha: Option<f64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoricalConditions {
    pub(crate) backgrounds: CategoricalBackgrounds,
    pub(crate) alternate_key: Option<Background>,
    pub(crate) usage: CategoricalUse,
}

impl CategoricalConditions {
    fn sample(self, color: OpaqueColor) -> Result<(f64, [u8; 3])> {
        let surface = self.backgrounds.surface;
        let (mut ratio, pixel) = match self.usage {
            CategoricalUse::Point { alpha, .. } | CategoricalUse::Area { alpha, .. } => {
                surface.mark_sample(color, alpha)?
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
                CategoricalUse::Point { .. } => key.mark_sample(color, 1.0)?.0,
                CategoricalUse::Area { legend_alpha, .. } => {
                    key.mark_sample(color, legend_alpha)?.0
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
                        marker.map(|_| 1.0),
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
        let (outside, _) = background.mark_sample(color, alpha)?;
        let local = if let Some(band_alpha) = band_alpha {
            background.mark(color, band_alpha)?
        } else {
            background
        };
        let (inside, visible) = local.mark_sample(color, alpha)?;
        let mut minimum = outside.min(inside);
        if let Some(alpha) = marker_alpha {
            minimum = minimum
                .min(background.mark_sample(color, alpha)?.0)
                .min(local.mark_sample(color, alpha)?.0);
        }
        Ok((minimum, visible))
    }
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
    fn new(seeds: &[OpaqueColor], conditions: CategoricalConditions) -> Result<Self> {
        let observers = [
            CvdSpec::protan(0.5)?,
            CvdSpec::protan(1.0)?,
            CvdSpec::deutan(0.5)?,
            CvdSpec::deutan(1.0)?,
            CvdSpec::tritan(0.5)?,
            CvdSpec::tritan(1.0)?,
        ]
        .map(CvdSpec::observer);
        let mut pool = Pool {
            candidates: Vec::new(),
            indices: HashMap::new(),
            selected: Vec::new(),
            conditions,
            observers,
            #[cfg(test)]
            comparisons: 0,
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
            crate::operation::check()?;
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
                        pool.admit(quantize(candidate_lab(*character, *ordinal))?, None)?;
                        *ordinal += 1;
                    }
                    if let Some(index) = pool.best(|candidate| {
                        !candidate.used && candidate.seed_slot.is_none_or(|owner| owner <= slot)
                    })? {
                        break index;
                    }
                    if *ordinal == RING_CAPACITY {
                        return Err(Error::Data(EXHAUSTED_PALETTE.into()));
                    }
                    limit = (*ordinal + CHUNK).min(RING_CAPACITY);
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
    fn find(&self, seeds: &[OpaqueColor], conditions: CategoricalConditions) -> Option<usize> {
        self.entries.iter().position(|entry| {
            entry.pool.conditions == conditions
                && entry.seeds.iter().map(|(seed, _)| seed).eq(seeds)
        })
    }
}

pub(in crate::theme) fn select(
    seeds: &[OpaqueColor],
    requested: usize,
    conditions: CategoricalConditions,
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
        auto.find(seeds, conditions)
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
            None => Prefix::new(seeds, conditions)?,
        };
        next.extend(requested)?;
        let next = crate::data::source::source_arc(next)?;
        let mut cache = lock()?;
        let auto = &mut cache.automatic;
        if let Some(index) = auto.find(seeds, conditions) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Theme};

    #[test]
    fn automatic_points_preserve_prefixes_and_update_each_pair_once() -> Result<()> {
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        let operation = crate::font::canonical::OperationContext::new();
        for panel in [Color::rgb(255, 255, 255), Color::rgb(20, 32, 51)] {
            let surface = Background::known_surface(panel, panel).unwrap();
            let conditions = CategoricalConditions {
                backgrounds: CategoricalBackgrounds {
                    surface,
                    key: Some(surface),
                },
                alternate_key: None,
                usage: CategoricalUse::Point {
                    alpha: 1.0,
                    radius: 3.0,
                },
            };
            let small = select(seeds, 2, conditions, &operation)?;
            let full = select(seeds, 12, conditions, &operation)?;
            assert_eq!(small, full[..2]);
            assert!(full
                .iter()
                .copied()
                .take(4)
                .eq(seeds.iter().copied().take(4).map(Some)));
            let snapshot = |c| {
                let cache = operation.palette_cache.lock().unwrap();
                Arc::clone(&cache.automatic.entries[cache.automatic.find(seeds, c).unwrap()])
            };
            let before = snapshot(conditions);
            for n in [2, 4, 8, 12] {
                assert_eq!(select(seeds, n, conditions, &operation)?, full[..n]);
            }
            assert!(Arc::ptr_eq(&before, &snapshot(conditions)));
            let mut uninterrupted = Prefix::new(seeds, conditions)?;
            uninterrupted.extend(12)?;
            assert_eq!(before.colors, uninterrupted.colors);
            assert_eq!(before.pool.comparisons, uninterrupted.pool.comparisons);
            println!(
                "{} candidates; {} coordinate-set comparisons",
                before.pool.candidates.len(),
                before.pool.comparisons
            );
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
            },
        };
        assert!(surface.mark_sample(original, 1.0)?.0 > TARGET);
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
}
