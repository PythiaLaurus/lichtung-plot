//! Selection for automatic, independently mapped categorical point colors.

use std::collections::HashMap;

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

struct Pool {
    candidates: Vec<Candidate>,
    indices: HashMap<OpaqueColor, usize>,
    selected: Vec<Coordinates>,
    background: Background,
    alpha: f64,
    observers: [Observer; OBSERVERS],
    #[cfg(test)]
    comparisons: usize,
}

impl Pool {
    fn admit(&mut self, rgb: OpaqueColor, seed_slot: Option<usize>) -> Result<usize> {
        if let Some(index) = self.indices.get(&rgb) {
            return Ok(*index);
        }
        let (contrast, pixel) = self.background.mark_sample(rgb, self.alpha)?;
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

fn solve(
    seeds: &[OpaqueColor],
    requested: usize,
    background: Background,
    alpha: f64,
) -> Result<(Vec<OpaqueColor>, Pool)> {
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
        background,
        alpha,
        observers,
        #[cfg(test)]
        comparisons: 0,
    };
    let mut output = Vec::new();
    if requested == 0 {
        return Ok((output, pool));
    }
    if seeds.is_empty() {
        return Err(Error::Data(
            "extendable color palette requires a nonempty prefix".into(),
        ));
    }
    let count = u32::try_from(seeds.len())
        .map_err(|_| Error::Render("palette seed count exceeds exact color arithmetic".into()))?;
    let mut labs = Vec::new();
    crate::data::source::reserve_source(&mut labs, seeds.len())?;
    let (mut lightness, mut chroma) = (0.0, 0.0);
    for (slot, &seed) in seeds.iter().enumerate() {
        crate::operation::check()?;
        let lab = Oklab::from_rgb(seed.as_rgb())?;
        lightness += lab.l;
        chroma += (lab.a * lab.a + lab.b * lab.b).sqrt();
        labs.push(lab);
        pool.admit(seed, Some(slot))?;
    }
    let character = PaletteCharacter {
        lightness: lightness / f64::from(count),
        chroma: (chroma / f64::from(count)).max(0.08),
    };
    let mut ordinal = 0;
    let slots = seeds
        .iter()
        .copied()
        .zip(labs)
        .map(Some)
        .chain(std::iter::repeat(None));
    for (slot, seed) in slots.take(requested).enumerate() {
        crate::operation::checkpoint()?;
        let anchor = match seed {
            Some((seed, lab)) => pool.anchor(seed, lab, slot)?,
            None => None,
        };
        let index = if let Some(index) = anchor {
            index
        } else {
            let mut limit = INITIAL_RING
                .saturating_add(32_usize.saturating_mul(slot.saturating_sub(seeds.len())))
                .min(RING_CAPACITY);
            loop {
                while ordinal < limit {
                    crate::operation::check()?;
                    pool.admit(quantize(candidate_lab(character, ordinal))?, None)?;
                    ordinal += 1;
                }
                if let Some(index) = pool.best(|candidate| {
                    !candidate.used && candidate.seed_slot.is_none_or(|owner| owner <= slot)
                })? {
                    break index;
                }
                if ordinal == RING_CAPACITY {
                    return Err(Error::Data(EXHAUSTED_PALETTE.into()));
                }
                limit = (ordinal + CHUNK).min(RING_CAPACITY);
            }
        };
        crate::data::source::reserve_source(&mut output, 1)?;
        output.push(pool.select(index)?);
        if slot + 1 < requested {
            pool.update()?;
        }
    }
    Ok((output, pool))
}

pub(in crate::theme) fn select(
    seeds: &[OpaqueColor],
    requested: usize,
    background: Background,
    alpha: f64,
) -> Result<Vec<OpaqueColor>> {
    solve(seeds, requested, background, alpha).map(|(colors, _)| colors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Theme};

    #[test]
    fn automatic_points_preserve_prefixes_and_update_each_pair_once() -> Result<()> {
        let theme = Theme::publication();
        let seeds = theme.color_scales().get_qualitative().colors();
        for panel in [Color::rgb(255, 255, 255), Color::rgb(20, 32, 51)] {
            let background = Background::surface(OpaqueColor::rgb(255, 255, 255), panel, panel);
            let (full, pool) = solve(seeds, 12, background, 1.0)?;
            assert_eq!(full[..4], seeds[..4]);
            for n in [2, 4, 8] {
                assert_eq!(select(seeds, n, background, 1.0)?, full[..n]);
            }
            for color in full {
                assert!(background.mark_sample(color, 1.0)?.0 >= TARGET);
            }
            // Each candidate can see at most the 11 colors chosen before the
            // final slot, including comparisons done on late admission.
            assert!(pool.comparisons <= 11 * pool.candidates.len());
            assert!(pool.comparisons > 0);
            println!(
                "{} unique candidates; {} coordinate-set comparisons",
                pool.candidates.len(),
                pool.comparisons
            );
        }
        Ok(())
    }
}
