//! Static scope-level color scale, perceptual separation, and guide-match checks.

use std::collections::HashSet;

use crate::theme::color::Oklab;
use crate::theme::contrast::Background;
use crate::theme::cvd::{CvdSpec, Observer};
use crate::{Color, Result};

use super::spec::PublicationSpec;
use super::{
    FrozenColorKind, FrozenColorScale, FrozenColorSummary, FrozenSurfaceStack, PublicationCheck,
    PublicationCoverage, PublicationFinding, PublicationScaleScope, PublicationSeverity,
    ScaleEvidence,
};

const MAX_FULL_PAIRWISE_CATEGORIES: usize = 64;
const WEAK_NORMAL_CVD_OKLAB: f64 = 0.05;
const WEAK_GRAYSCALE_OKLAB: f64 = 0.03;
const GUIDE_MATCH_OKLAB_TOL: f64 = 0.04;
const CATEGORICAL_SAME_BG_MAX_SHIFT: f64 = 0.20;

#[derive(Debug)]
struct Observers {
    cvd: [Observer; 6],
    grayscale: Observer,
}

impl Observers {
    fn new() -> Result<Self> {
        Ok(Self {
            cvd: [
                CvdSpec::protan(0.5)?,
                CvdSpec::protan(1.0)?,
                CvdSpec::deutan(0.5)?,
                CvdSpec::deutan(1.0)?,
                CvdSpec::tritan(0.5)?,
                CvdSpec::tritan(1.0)?,
            ]
            .map(CvdSpec::observer),
            grayscale: CvdSpec::grayscale().observer(),
        })
    }
}

#[derive(Clone, Copy)]
struct ObservedSample {
    normal_rgb: [u8; 3],
    normal_lab: Oklab,
    cvd_rgb: [[u8; 3]; 6],
    cvd_lab: [Oklab; 6],
    gray_lab: Oklab,
}

impl ObservedSample {
    fn from_rgb(rgb: [u8; 3], observers: &Observers) -> Result<Self> {
        let normal_lab = Oklab::from_rgb((rgb[0], rgb[1], rgb[2]))?;
        let mut cvd_rgb = [[0_u8; 3]; 6];
        let mut cvd_lab = [normal_lab; 6];
        for (idx, obs) in observers.cvd.iter().enumerate() {
            let sim = obs.rgb(rgb)?;
            cvd_rgb[idx] = sim;
            cvd_lab[idx] = Oklab::from_rgb((sim[0], sim[1], sim[2]))?;
        }
        let gray = observers.grayscale.rgb(rgb)?;
        let gray_lab = Oklab::from_rgb((gray[0], gray[1], gray[2]))?;
        Ok(Self {
            normal_rgb: rgb,
            normal_lab,
            cvd_rgb,
            cvd_lab,
            gray_lab,
        })
    }
}

fn oklab_distance(left: Oklab, right: Oklab) -> f64 {
    let dl = left.l - right.l;
    let da = left.a - right.a;
    let db = left.b - right.b;
    (dl * dl + da * da + db * db).sqrt()
}

impl FrozenSurfaceStack {
    pub(crate) fn mark_background(self, spec: PublicationSpec) -> Option<Background> {
        if spec.get_transparent() {
            return spec
                .get_matte()
                .map(|matte| Background::solid_color(Color::from(matte)));
        }
        if self.panel.get_alpha() >= 1.0 {
            Some(Background::solid_color(self.panel))
        } else if self.canvas.get_alpha() >= 1.0 {
            Some(Background::solid_color(self.canvas).with_cover(self.panel))
        } else {
            spec.get_matte().map(|matte| {
                Background::solid_color(Color::from(matte))
                    .with_cover(self.canvas)
                    .with_cover(self.panel)
            })
        }
    }

    pub(crate) fn guide_background(self, spec: PublicationSpec) -> Option<Background> {
        if spec.get_transparent() {
            let matte = spec.get_matte()?;
            let base = Background::solid_color(Color::from(matte));
            return Some(match self.legend_frame {
                Some(frame) => base.with_cover(frame),
                None => base,
            });
        }
        if let Some(frame) = self.legend_frame {
            if frame.get_alpha() >= 1.0 {
                return Some(Background::solid_color(frame));
            }
        }
        let base = if self.legend_inside {
            self.mark_background(spec)?
        } else if self.canvas.get_alpha() >= 1.0 {
            Background::solid_color(self.canvas)
        } else {
            spec.get_matte()
                .map(|matte| Background::solid_color(Color::from(matte)).with_cover(self.canvas))?
        };
        Some(match self.legend_frame {
            Some(frame) => base.with_cover(frame),
            None => base,
        })
    }
}

#[derive(Debug)]
pub(in crate::output) struct ColorScopeReview {
    spec: PublicationSpec,
    observers: Option<Observers>,
    pub(in crate::output) color_scale: PublicationCoverage,
    pub(in crate::output) color_separation: PublicationCoverage,
    pub(in crate::output) guide_match: PublicationCoverage,
    pub(in crate::output) findings: Vec<PublicationFinding>,
}

impl Default for ColorScopeReview {
    fn default() -> Self {
        Self::new(PublicationSpec::custom(89.0).expect("valid default width"))
    }
}

impl ColorScopeReview {
    pub(in crate::output) fn new(spec: PublicationSpec) -> Self {
        Self {
            spec,
            observers: None,
            color_scale: PublicationCoverage::default(),
            color_separation: PublicationCoverage::default(),
            guide_match: PublicationCoverage::default(),
            findings: Vec::new(),
        }
    }

    fn ensure_observers(&mut self) -> Result<&Observers> {
        if self.observers.is_none() {
            self.observers = Some(Observers::new()?);
        }
        Ok(self.observers.as_ref().expect("initialized observers"))
    }

    pub(in crate::output) fn mapping(
        &mut self,
        mapping: &FrozenColorScale,
        placement: Option<usize>,
        owner: Option<usize>,
    ) -> Result<()> {
        crate::operation::checkpoint()?;
        let scope = PublicationScaleScope {
            panel: mapping.panel.clone(),
            layer: mapping.layer,
            channel: mapping.channel,
            placement,
            owner,
        };
        if let Some(evidence) = mapping.evidence {
            self.evaluate_color_scale(evidence, &scope)?;
        }
        if let Some(summary) = &mapping.summary {
            self.evaluate_color_separation(summary, &scope)?;
            self.evaluate_guide_match(summary, &scope)?;
        }
        Ok(())
    }

    fn push_scoped(&mut self, finding: ScopedFinding<'_>) -> Result<()> {
        crate::layout::fit::reserve_growth(&mut self.findings, 1, "static color review findings")?;
        let (measured, unit) = finding
            .measurement
            .map_or((None, None), |(value, unit)| (Some(value), Some(unit)));
        self.findings.push(PublicationFinding {
            severity: finding.severity,
            check: finding.check,
            measured,
            unit,
            message: finding.message,
            site: None,
            scale_scope: Some(Box::new(finding.scope.clone())),
            local_counts: finding.local_counts,
            reason: Some(finding.reason),
        });
        Ok(())
    }

    fn evaluate_color_scale(
        &mut self,
        evidence: ScaleEvidence,
        scope: &PublicationScaleScope,
    ) -> Result<()> {
        use ScaleEvidence::{Binned, Custom, Missing, Periodic, Unsupported};

        let (reason, message, counts) = match evidence {
            Periodic { open } => {
                self.color_scale.measured += 1;
                if !open {
                    return Ok(());
                }
                (
                    "open_periodic_seam",
                    "The source colors approaching the two sides of the period differ. Use matching endpoint colors and alpha for a closed seam.",
                    Some((1, 1)),
                )
            }
            Binned { equal, checked } => {
                self.color_scale.measured += 1;
                if equal == 0 {
                    return Ok(());
                }
                (
                    "identical_adjacent_bins",
                    "Adjacent bins have exactly the same source color. Give neighboring bins distinct source colors or revise the boundaries.",
                    Some((equal, checked)),
                )
            }
            Missing => (
                "missing_source_mapping",
                "No effective numeric color mapping was frozen for this channel.",
                None,
            ),
            Custom => (
                "custom_normalization",
                "The source mapping uses a custom normalization. Its behavior is unknown to this static check.",
                None,
            ),
            Unsupported => (
                "unsupported_source_mapping",
                "This check only covers periodic seam closure and exact adjacent bin colors. It does not assess sequential, diverging or combined color mappings.",
                None,
            ),
        };
        if counts.is_none() {
            self.color_scale.unknown += 1;
        }
        self.push_scoped(ScopedFinding {
            severity: if counts.is_some() {
                PublicationSeverity::Advisory
            } else {
                PublicationSeverity::Limitation
            },
            check: PublicationCheck::ColorScale,
            measurement: None,
            message: message.into(),
            scope,
            local_counts: counts.or(Some((1, 1))),
            reason,
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "evaluates discrete, binned, diverging and component color separation across normal, CVD and grayscale observers"
    )]
    fn evaluate_color_separation(
        &mut self,
        summary: &FrozenColorSummary,
        scope: &PublicationScaleScope,
    ) -> Result<()> {
        let applicable = match &summary.kind {
            FrozenColorKind::Categorical { colors, .. } => colors.len() >= 2,
            FrozenColorKind::Binned { bins } => bins.len() >= 2,
            FrozenColorKind::Diverging { .. } => true,
            FrozenColorKind::Component { adjacent_pairs, .. } => !adjacent_pairs.is_empty(),
            FrozenColorKind::Continuous { .. } => false,
        };
        if !applicable {
            return Ok(());
        }

        let Some(mark_bg) = summary.surfaces.mark_background(self.spec) else {
            self.color_separation.unknown += 1;
            return self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Limitation,
                check: PublicationCheck::ColorSeparation,
                measurement: None,
                message: "Effective viewing backdrop is unknown (transparent canvas or translucent surface without matte); color separation cannot be determined.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "unknown_backdrop",
            });
        };

        if summary.has_independent_alpha {
            self.color_separation.unknown += 1;
            return self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Limitation,
                check: PublicationCheck::ColorSeparation,
                measurement: None,
                message: "Independent data-mapped opacity varies per observation or series, preventing a single-color separation assessment.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "independent_alpha_ambiguity",
            });
        }

        let mark_alpha = summary.mark_alpha;
        let composite_color = |color: Color| -> [u8; 3] {
            let paint = match mark_alpha {
                Some(alpha) => color.with_alpha(alpha),
                None => color,
            };
            mark_bg.with_cover(paint).encoded_rgb8()
        };

        let mut partial = false;
        let mut stats = PairStats::default();

        // Ensure observers are initialized once before observing samples.
        let _ = self.ensure_observers()?;
        let observers = self.observers.as_ref().expect("initialized observers");

        match &summary.kind {
            FrozenColorKind::Categorical {
                colors,
                has_auxiliary_cue,
                auxiliary_cue_count,
            } => {
                let cue_cycle = (*has_auxiliary_cue)
                    .then_some(*auxiliary_cue_count)
                    .flatten()
                    .filter(|&cues| cues > 1);
                let mut observed = Vec::new();
                crate::layout::fit::reserve_growth(
                    &mut observed,
                    colors.len(),
                    "observed categorical samples",
                )?;
                for &color in colors {
                    crate::operation::check()?;
                    let rgb = composite_color(Color::from(color));
                    observed.push(ObservedSample::from_rgb(rgb, observers)?);
                }
                if observed.len() <= MAX_FULL_PAIRWISE_CATEGORIES {
                    for i in 0..observed.len() {
                        crate::operation::check()?;
                        for j in (i + 1)..observed.len() {
                            let pair_assisted = cue_cycle.is_some_and(|cues| i % cues != j % cues);
                            stats.observe(observed[i], observed[j], pair_assisted);
                        }
                    }
                } else {
                    partial = true;
                    evaluate_capped_pairs(&observed, cue_cycle, &mut stats)?;
                }
            }
            FrozenColorKind::Binned { bins } => {
                let mut observed = Vec::new();
                crate::layout::fit::reserve_growth(
                    &mut observed,
                    bins.len(),
                    "observed binned samples",
                )?;
                for &color in bins {
                    crate::operation::check()?;
                    observed.push(ObservedSample::from_rgb(composite_color(color), observers)?);
                }
                for pair in observed.windows(2) {
                    crate::operation::check()?;
                    stats.observe(pair[0], pair[1], false);
                }
            }
            FrozenColorKind::Diverging { poles } => {
                let neg = ObservedSample::from_rgb(composite_color(poles[0]), observers)?;
                let neutral = ObservedSample::from_rgb(composite_color(poles[1]), observers)?;
                let pos = ObservedSample::from_rgb(composite_color(poles[2]), observers)?;
                stats.observe(neg, pos, false);
                stats.observe(neg, neutral, false);
                stats.observe(pos, neutral, false);
            }
            FrozenColorKind::Component {
                adjacent_pairs,
                capped,
                ..
            } => {
                partial = *capped;
                for &(left, right) in adjacent_pairs {
                    crate::operation::check()?;
                    let a = ObservedSample::from_rgb(composite_color(left), observers)?;
                    let b = ObservedSample::from_rgb(composite_color(right), observers)?;
                    stats.observe(a, b, false);
                }
            }
            FrozenColorKind::Continuous { .. } => unreachable!("filtered above"),
        }

        self.color_separation.measured += 1;
        if partial {
            self.color_separation.partial += 1;
        }
        if stats.checked == 0 {
            return Ok(());
        }

        if stats.unassisted_normal_exact > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Warning,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((0.0, "oklab")),
                message: "Distinct categories or bins resolve to identical visible RGB8 colors without a distinguishing auxiliary cue.".into(),
                scope,
                local_counts: Some((stats.unassisted_normal_exact, stats.checked)),
                reason: "color_collision",
            })?;
            return Ok(());
        }

        if stats.unassisted_cvd_exact > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Warning,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((0.0, "oklab")),
                message: "Distinct categories or bins collapse to identical colors under simulated color-vision deficiency without a distinguishing auxiliary cue.".into(),
                scope,
                local_counts: Some((stats.unassisted_cvd_exact, stats.checked)),
                reason: "cvd_color_collision",
            })?;
            return Ok(());
        }

        if stats.assisted_normal_exact > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Advisory,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((0.0, "oklab")),
                message: "Rendered category colors collide in normal vision, but a distinguishing auxiliary cue separates every colliding pair.".into(),
                scope,
                local_counts: Some((stats.assisted_normal_exact, stats.checked)),
                reason: "assisted_by_auxiliary_cue",
            })?;
            return Ok(());
        }

        if stats.assisted_cvd_exact > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Advisory,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((0.0, "oklab")),
                message: "Colors collide under simulated color-vision deficiency, but a distinguishing auxiliary cue separates every colliding pair.".into(),
                scope,
                local_counts: Some((stats.assisted_cvd_exact, stats.checked)),
                reason: "assisted_by_auxiliary_cue",
            })?;
            return Ok(());
        }

        if stats.weak_normal_cvd > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Advisory,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((stats.min_normal_cvd, "oklab")),
                message: format!(
                    "Minimum color separation reaches {:.4} OKLab under normal or simulated CVD viewing (< {:.2} OKLab) without a distinguishing auxiliary cue.",
                    stats.min_normal_cvd, WEAK_NORMAL_CVD_OKLAB
                ),
                scope,
                local_counts: Some((stats.weak_normal_cvd, stats.checked)),
                reason: "weak_color_separation",
            })?;
        }

        if stats.weak_grayscale > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Advisory,
                check: PublicationCheck::ColorSeparation,
                measurement: Some((stats.min_grayscale, "oklab")),
                message: format!(
                    "Minimum grayscale separation reaches {:.4} OKLab (< {:.2} OKLab) without a distinguishing auxiliary cue.",
                    stats.min_grayscale, WEAK_GRAYSCALE_OKLAB
                ),
                scope,
                local_counts: Some((stats.weak_grayscale, stats.checked)),
                reason: "weak_grayscale_separation",
            })?;
        }

        Ok(())
    }

    fn evaluate_guide_match(
        &mut self,
        summary: &FrozenColorSummary,
        scope: &PublicationScaleScope,
    ) -> Result<()> {
        if !summary.has_guide {
            return Ok(());
        }

        if summary.has_independent_alpha {
            self.guide_match.unknown += 1;
            return self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Limitation,
                check: PublicationCheck::GuideMatch,
                measurement: None,
                message: "An independent data-mapped opacity channel prevents single-color lookup against the bound guide.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "independent_alpha_ambiguity",
            });
        }

        let Some(mark_bg) = summary.surfaces.mark_background(self.spec) else {
            self.guide_match.unknown += 1;
            return self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Limitation,
                check: PublicationCheck::GuideMatch,
                measurement: None,
                message: "Effective viewing backdrop is unknown (transparent canvas or translucent surface without matte); mark-to-guide appearance cannot be verified.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "unknown_backdrop",
            });
        };
        let Some(guide_bg) = summary.surfaces.guide_background(self.spec) else {
            self.guide_match.unknown += 1;
            return self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Limitation,
                check: PublicationCheck::GuideMatch,
                measurement: None,
                message: "Effective guide key backdrop is unknown without a matte; mark-to-guide appearance cannot be verified.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "unknown_backdrop",
            });
        };

        let result = compare_guide_samples(summary, mark_bg, guide_bg)?;
        if result.checked == 0 {
            return Ok(());
        }

        self.guide_match.measured += 1;
        if result.partial {
            self.guide_match.partial += 1;
        }

        if result.affected > 0 {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Warning,
                check: PublicationCheck::GuideMatch,
                measurement: Some((result.max_shift, "oklab")),
                message: format!(
                    "Composited mark appearance shifts by up to {:.4} OKLab from its bound guide key (threshold {GUIDE_MATCH_OKLAB_TOL:.2} OKLab). Align mark opacity or backdrop with the guide.",
                    result.max_shift
                ),
                scope,
                local_counts: Some((result.affected, result.checked)),
                reason: "mark_guide_appearance_mismatch",
            })?;
        } else if result.non_injective {
            self.push_scoped(ScopedFinding {
                severity: PublicationSeverity::Advisory,
                check: PublicationCheck::GuideMatch,
                measurement: None,
                message: "The continuous color mapping repeats identical colors across distinct positions, making visual lookup against the colorbar ambiguous.".into(),
                scope,
                local_counts: Some((1, 1)),
                reason: "non_injective_color_scale",
            })?;
        }

        Ok(())
    }

    pub(super) fn assets_without_source(&mut self, count: usize) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        self.color_scale.unknown += count;
        self.color_separation.unknown += count;
        self.guide_match.unknown += count;
        crate::layout::fit::reserve_growth(&mut self.findings, 3, "external asset color findings")?;
        for (check, reason, message) in [
            (
                PublicationCheck::ColorScale,
                "asset_without_source_mapping",
                "No effective source numeric color mapping is available for these embedded assets.",
            ),
            (
                PublicationCheck::ColorSeparation,
                "external_asset_without_source",
                "Embedded external assets carry no source color scope for static separation review.",
            ),
            (
                PublicationCheck::GuideMatch,
                "external_asset_without_source",
                "Embedded external assets carry no source color scope or bound guide metadata for guide-match review.",
            ),
        ] {
            self.findings.push(PublicationFinding {
                severity: PublicationSeverity::Limitation,
                check,
                measured: None,
                unit: None,
                message: message.into(),
                site: None,
                scale_scope: None,
                local_counts: Some((count, count)),
                reason: Some(reason),
            });
        }
        Ok(())
    }
}

struct ScopedFinding<'a> {
    severity: PublicationSeverity,
    check: PublicationCheck,
    measurement: Option<(f64, &'static str)>,
    message: String,
    scope: &'a PublicationScaleScope,
    local_counts: Option<(usize, usize)>,
    reason: &'static str,
}

struct GuideMatchSampleStats {
    max_shift: f64,
    affected: usize,
    checked: usize,
    partial: bool,
    non_injective: bool,
}

fn compare_guide_samples(
    summary: &FrozenColorSummary,
    mark_bg: Background,
    guide_bg: Background,
) -> Result<GuideMatchSampleStats> {
    let mut stats = GuideMatchSampleStats {
        max_shift: 0.0,
        affected: 0,
        checked: 0,
        partial: false,
        non_injective: false,
    };
    let mut check_color = |color: Color| -> Result<()> {
        crate::operation::check()?;
        let mark_paint = match summary.mark_alpha {
            Some(alpha) => color.with_alpha(alpha),
            None => color,
        };
        let guide_paint = match summary.guide_alpha {
            Some(alpha) => color.with_alpha(alpha),
            None => color,
        };
        let mark_rgb = mark_bg.with_cover(mark_paint).encoded_rgb8();
        let guide_rgb = guide_bg.with_cover(guide_paint).encoded_rgb8();
        let shift = if mark_rgb == guide_rgb {
            0.0
        } else {
            oklab_distance(
                Oklab::from_rgb((mark_rgb[0], mark_rgb[1], mark_rgb[2]))?,
                Oklab::from_rgb((guide_rgb[0], guide_rgb[1], guide_rgb[2]))?,
            )
        };
        stats.checked += 1;
        if shift > stats.max_shift {
            stats.max_shift = shift;
        }
        if shift > GUIDE_MATCH_OKLAB_TOL {
            stats.affected += 1;
        }
        Ok(())
    };

    match &summary.kind {
        FrozenColorKind::Categorical { colors, .. } => {
            if mark_bg.encoded_rgb8() == guide_bg.encoded_rgb8() {
                compare_categorical_guide_same_backdrop(
                    summary, colors, mark_bg, guide_bg, &mut stats,
                )?;
            } else {
                for &c in colors {
                    check_color(Color::from(c))?;
                }
            }
        }
        FrozenColorKind::Binned { bins } => {
            for &c in bins {
                check_color(c)?;
            }
        }
        FrozenColorKind::Diverging { poles } => {
            for &c in poles {
                check_color(c)?;
            }
        }
        FrozenColorKind::Continuous {
            samples,
            non_injective,
        } => {
            stats.non_injective = *non_injective;
            for &c in samples {
                check_color(c)?;
            }
        }
        FrozenColorKind::Component {
            samples, capped, ..
        } => {
            stats.partial = *capped;
            for &c in samples {
                check_color(c)?;
            }
        }
    }
    Ok(stats)
}

fn compare_categorical_guide_same_backdrop(
    summary: &FrozenColorSummary,
    colors: &[crate::style::OpaqueColor],
    mark_bg: Background,
    guide_bg: Background,
    stats: &mut GuideMatchSampleStats,
) -> Result<()> {
    // Ordinary categorical point legends intentionally use opaque keys while
    // default scatter points stay slightly translucent for overplotting. On a
    // shared backdrop, flag only shifts that risk confusion with another
    // category key or exceed the large-shift cap.
    let mut mark_labs = Vec::new();
    let mut guide_labs = Vec::new();
    crate::layout::fit::reserve_growth(
        &mut mark_labs,
        colors.len(),
        "categorical guide match mark samples",
    )?;
    crate::layout::fit::reserve_growth(
        &mut guide_labs,
        colors.len(),
        "categorical guide match key samples",
    )?;
    for &c in colors {
        crate::operation::check()?;
        let color = Color::from(c);
        let mark_paint = match summary.mark_alpha {
            Some(alpha) => color.with_alpha(alpha),
            None => color,
        };
        let guide_paint = match summary.guide_alpha {
            Some(alpha) => color.with_alpha(alpha),
            None => color,
        };
        let m_rgb = mark_bg.with_cover(mark_paint).encoded_rgb8();
        let g_rgb = guide_bg.with_cover(guide_paint).encoded_rgb8();
        mark_labs.push((m_rgb, Oklab::from_rgb((m_rgb[0], m_rgb[1], m_rgb[2]))?));
        guide_labs.push((g_rgb, Oklab::from_rgb((g_rgb[0], g_rgb[1], g_rgb[2]))?));
    }
    let check_cross = colors.len() <= MAX_FULL_PAIRWISE_CATEGORIES;
    if !check_cross {
        stats.partial = true;
    }
    for i in 0..colors.len() {
        crate::operation::check()?;
        let (m_rgb, m_lab) = mark_labs[i];
        let (g_rgb, g_lab) = guide_labs[i];
        let shift = if m_rgb == g_rgb {
            0.0
        } else {
            oklab_distance(m_lab, g_lab)
        };
        stats.checked += 1;
        if shift > stats.max_shift {
            stats.max_shift = shift;
        }
        if shift <= GUIDE_MATCH_OKLAB_TOL {
            continue;
        }
        let mut mismatched = shift > CATEGORICAL_SAME_BG_MAX_SHIFT;
        if !mismatched && check_cross {
            for (j, &(_, other_lab)) in guide_labs.iter().enumerate() {
                if j != i && shift >= 0.5 * oklab_distance(m_lab, other_lab) {
                    mismatched = true;
                    break;
                }
            }
        }
        if mismatched {
            stats.affected += 1;
        }
    }
    Ok(())
}

struct PairStats {
    checked: usize,
    unassisted_normal_exact: usize,
    unassisted_cvd_exact: usize,
    assisted_normal_exact: usize,
    assisted_cvd_exact: usize,
    weak_normal_cvd: usize,
    min_normal_cvd: f64,
    weak_grayscale: usize,
    min_grayscale: f64,
}

impl Default for PairStats {
    fn default() -> Self {
        Self {
            checked: 0,
            unassisted_normal_exact: 0,
            unassisted_cvd_exact: 0,
            assisted_normal_exact: 0,
            assisted_cvd_exact: 0,
            weak_normal_cvd: 0,
            min_normal_cvd: f64::INFINITY,
            weak_grayscale: 0,
            min_grayscale: f64::INFINITY,
        }
    }
}

impl PairStats {
    fn observe(&mut self, left: ObservedSample, right: ObservedSample, assisted: bool) {
        self.checked += 1;
        let normal_dist = if left.normal_rgb == right.normal_rgb {
            0.0
        } else {
            oklab_distance(left.normal_lab, right.normal_lab)
        };
        let mut worst = normal_dist;
        let mut cvd_zero = false;
        for idx in 0..6 {
            let d = if left.cvd_rgb[idx] == right.cvd_rgb[idx] {
                cvd_zero = true;
                0.0
            } else {
                oklab_distance(left.cvd_lab[idx], right.cvd_lab[idx])
            };
            if d < worst {
                worst = d;
            }
        }
        if left.normal_rgb == right.normal_rgb {
            if assisted {
                self.assisted_normal_exact += 1;
            } else {
                self.unassisted_normal_exact += 1;
            }
        } else if cvd_zero {
            if assisted {
                self.assisted_cvd_exact += 1;
            } else {
                self.unassisted_cvd_exact += 1;
            }
        }
        if !assisted {
            if worst < self.min_normal_cvd {
                self.min_normal_cvd = worst;
            }
            if worst < WEAK_NORMAL_CVD_OKLAB {
                self.weak_normal_cvd += 1;
            }
            let gray_dist = oklab_distance(left.gray_lab, right.gray_lab);
            if gray_dist < self.min_grayscale {
                self.min_grayscale = gray_dist;
            }
            if gray_dist < WEAK_GRAYSCALE_OKLAB {
                self.weak_grayscale += 1;
            }
        }
    }
}

fn evaluate_capped_pairs(
    observed: &[ObservedSample],
    cue_cycle: Option<usize>,
    stats: &mut PairStats,
) -> Result<()> {
    let n = observed.len();
    let head = n.min(32);
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let cap = (head * head / 2) + 3 * n;
    seen.try_reserve(cap)
        .map_err(|_| crate::Error::Render("cannot reserve color separation pair set".into()))?;

    let mut check_pair = |a: usize, b: usize| {
        if a == b {
            return;
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        if seen.insert(pair) {
            let assisted = cue_cycle.is_some_and(|cues| pair.0 % cues != pair.1 % cues);
            stats.observe(observed[pair.0], observed[pair.1], assisted);
        }
    };

    for i in 0..head {
        crate::operation::check()?;
        for j in (i + 1)..head {
            check_pair(i, j);
        }
    }

    if let Some(cues) = cue_cycle {
        for i in 0..n.saturating_sub(cues) {
            crate::operation::check()?;
            check_pair(i, i + cues);
        }
    }

    let mut order: Vec<usize> = Vec::new();
    crate::layout::fit::reserve_growth(&mut order, n, "color separation sort indices")?;
    order.extend(0..n);

    order.sort_by(|&a, &b| {
        observed[a]
            .normal_lab
            .l
            .total_cmp(&observed[b].normal_lab.l)
            .then_with(|| {
                observed[a]
                    .normal_lab
                    .a
                    .total_cmp(&observed[b].normal_lab.a)
            })
            .then_with(|| {
                observed[a]
                    .normal_lab
                    .b
                    .total_cmp(&observed[b].normal_lab.b)
            })
            .then_with(|| a.cmp(&b))
    });
    for pair in order.windows(2) {
        crate::operation::check()?;
        check_pair(pair[0], pair[1]);
    }

    order.sort_by(|&a, &b| {
        observed[a]
            .gray_lab
            .l
            .total_cmp(&observed[b].gray_lab.l)
            .then_with(|| a.cmp(&b))
    });
    for pair in order.windows(2) {
        crate::operation::check()?;
        check_pair(pair[0], pair[1]);
    }
    Ok(())
}
