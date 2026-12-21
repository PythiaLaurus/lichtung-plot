use super::color::Oklab;
use super::contrast::Background;
use super::cvd::Observer;
use super::{
    ColorStop, ContinuousColorScale, DivergingGradient, OpaqueColor, ResolvedTheme,
    SequentialGradient,
};
use crate::scales::{CvdSpec, Normalization};
use crate::Result;

// COLOR_REVIEW §1.8: native OKLCH controls quantized once with ReduceChroma,
// then interpolated in OKLab. W and D are point candidates; A is an additional
// wide candidate for mixed uses, and J is a possible compromise on two papers.
const LIGHT_POINT: [(u8, u8, u8); 3] = [(29, 157, 175), (0, 104, 164), (42, 50, 104)];
const DARK_POINT: [(u8, u8, u8); 3] = [(156, 235, 235), (77, 177, 224), (86, 112, 177)];
const WIDE: [(u8, u8, u8); 3] = [(191, 239, 242), (57, 161, 207), (42, 50, 104)];
const TWO_PAPERS: [(u8, u8, u8); 3] = [(74, 157, 156), (47, 135, 183), (85, 112, 176)];

// Native OKLCH diverging controls quantized once with ReduceChroma and
// interpolated in OKLab around an exact achromatic neutral stop at 0.5.
// Cool blue/indigo and warm rust/amber wings sit on opposite sides of the
// neutral lightness so branches never collapse in 6 CVD or grayscale.
const DIVERGING_LIGHT_POINT: [(u8, u8, u8); 3] = [(11, 41, 120), (96, 96, 96), (210, 105, 31)];
const DIVERGING_DARK_POINT: [(u8, u8, u8); 3] = [(56, 115, 192), (162, 162, 162), (255, 203, 147)];
const DIVERGING_TWO_PAPERS: [(u8, u8, u8); 3] = [(58, 109, 184), (125, 125, 125), (212, 110, 42)];
const DIVERGING_WIDE: [(u8, u8, u8); 3] = [(9, 47, 123), (134, 134, 134), (255, 212, 166)];

fn three_stops(
    [(r0, g0, b0), (r1, g1, b1), (r2, g2, b2)]: [(u8, u8, u8); 3],
) -> Result<[ColorStop; 3]> {
    Ok([
        ColorStop::new(0., OpaqueColor::rgb(r0, g0, b0))?,
        ColorStop::new(0.5, OpaqueColor::rgb(r1, g1, b1))?,
        ColorStop::new(1., OpaqueColor::rgb(r2, g2, b2))?,
    ])
}

pub(crate) fn default_point_sequential() -> Result<SequentialGradient> {
    SequentialGradient::new(three_stops(LIGHT_POINT)?)
}

pub(crate) fn default_point_diverging() -> Result<DivergingGradient> {
    DivergingGradient::new(three_stops(DIVERGING_LIGHT_POINT)?)
}

fn all_observers() -> Result<[Observer; 7]> {
    Ok([
        CvdSpec::grayscale(),
        CvdSpec::protan(0.5)?,
        CvdSpec::protan(1.)?,
        CvdSpec::deutan(0.5)?,
        CvdSpec::deutan(1.)?,
        CvdSpec::tritan(0.5)?,
        CvdSpec::tritan(1.)?,
    ]
    .map(CvdSpec::observer))
}

/// Conditions known before any mark, guide or text is materialized. A missing
/// use is not assumed to be opaque or to sit on the default white paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OrderedPointUse {
    paper: Background,
    alpha: (f64, f64),
}

impl OrderedPointUse {
    pub(crate) fn known(destination: &ResolvedTheme, alpha: (f64, f64)) -> Option<Self> {
        let canvas = destination
            .panel_underlay
            .or(destination.canvas_surface_override)
            .unwrap_or(destination.surfaces.get_canvas_root());
        let panel = destination.surfaces.get_plot_panel();
        Some(Self {
            paper: Background::known_surface(canvas, panel)?,
            alpha,
        })
    }

    fn sample(self, color: OpaqueColor, t: f64) -> Result<(f64, [u8; 3])> {
        let (low, high) = self.alpha;
        let alpha = (low + (high - low) * t).clamp(0., 1.);
        self.paper.mark_sample(color, alpha)
    }
}

pub(crate) fn is_ordered(scale: &ContinuousColorScale) -> bool {
    use crate::scales::ContinuousScaleKind;
    matches!(
        scale.kind(),
        ContinuousScaleKind::Sequential | ContinuousScaleKind::Binned
    ) && !matches!(scale.get_normalization(), Normalization::Cyclic { .. })
}

pub(crate) fn is_diverging(scale: &ContinuousColorScale) -> bool {
    scale.kind() == crate::scales::ContinuousScaleKind::Diverging
        && !matches!(scale.get_normalization(), Normalization::Cyclic { .. })
}

pub(crate) fn admits_mounted_selection(scale: &ContinuousColorScale) -> bool {
    is_ordered(scale) || is_diverging(scale)
}

/// Compare only normalized colors. In particular this never looks up an
/// observation or invokes a scientific normalizer or its inverse.
pub(crate) fn select_ordered_gradient(
    primary: &ContinuousColorScale,
    area: Option<&ContinuousColorScale>,
    point_uses: &[OrderedPointUse],
) -> Result<Option<SequentialGradient>> {
    if point_uses.is_empty() || !is_ordered(primary) {
        return Ok(None);
    }
    let samples = match primary.get_normalization() {
        Normalization::Binned { boundaries, .. } => boundaries.len() - 1,
        // The continuous development comparison uses 32 equal intervals.
        // Denser RGB8 samples have ties even on useful ordered gradients.
        _ => 33,
    };
    let observers = all_observers()?;
    let mut best = primary
        .get_sequential_gradient()
        .expect("mounted ordered gradient")
        .clone();
    let mut best_score = score(&best, samples, point_uses, &observers)?;
    if let Some(area) = area {
        let candidate = area
            .get_sequential_gradient()
            .expect("mounted area gradient");
        let candidate_score = score(candidate, samples, point_uses, &observers)?;
        if better(candidate_score, best_score) {
            best = candidate.clone();
            best_score = candidate_score;
        }
    }
    let candidates = [LIGHT_POINT, DARK_POINT, TWO_PAPERS]
        .into_iter()
        .chain(area.is_some().then_some(WIDE));
    for colors in candidates {
        crate::operation::check()?;
        let candidate = SequentialGradient::new(three_stops(colors)?)?;
        let candidate_score = score(&candidate, samples, point_uses, &observers)?;
        if better(candidate_score, best_score) {
            best = candidate;
            best_score = candidate_score;
        }
    }
    Ok(Some(best))
}

/// Compare diverging candidates strictly on normalized `t in [0, 1]` without
/// touching data values or invoking user normalization callbacks.
pub(crate) fn select_diverging_gradient(
    primary: &ContinuousColorScale,
    area: Option<&ContinuousColorScale>,
    point_uses: &[OrderedPointUse],
) -> Result<Option<DivergingGradient>> {
    if point_uses.is_empty() || !is_diverging(primary) {
        return Ok(None);
    }
    let half = match primary.get_normalization() {
        Normalization::Binned { boundaries, .. } => (boundaries.len() - 1).div_ceil(2).max(1),
        _ => 16,
    };
    let observers = all_observers()?;
    let mut best = primary
        .get_diverging_gradient()
        .expect("mounted diverging gradient")
        .clone();
    let mut best_score = score_diverging(&best, half, point_uses, &observers)?;
    if let Some(area) = area {
        let candidate = area
            .get_diverging_gradient()
            .expect("mounted diverging area gradient");
        let candidate_score = score_diverging(candidate, half, point_uses, &observers)?;
        if better(candidate_score, best_score) {
            best = candidate.clone();
            best_score = candidate_score;
        }
    }
    let candidates = [
        DIVERGING_LIGHT_POINT,
        DIVERGING_DARK_POINT,
        DIVERGING_TWO_PAPERS,
    ]
    .into_iter()
    .chain(area.is_some().then_some(DIVERGING_WIDE));
    for colors in candidates {
        crate::operation::check()?;
        let candidate = DivergingGradient::new(three_stops(colors)?)?;
        let candidate_score = score_diverging(&candidate, half, point_uses, &observers)?;
        if better(candidate_score, best_score) {
            best = candidate;
            best_score = candidate_score;
        }
    }
    Ok(Some(best))
}

fn better<const N: usize>(candidate: [f64; N], best: [f64; N]) -> bool {
    candidate
        .into_iter()
        .zip(best)
        .map(|(new, old)| new.total_cmp(&old))
        .find(|order| !order.is_eq())
        .is_some_and(std::cmp::Ordering::is_gt)
}

fn score(
    gradient: &SequentialGradient,
    samples: usize,
    points: &[OrderedPointUse],
    observers: &[Observer; 7],
) -> Result<[f64; 5]> {
    let mut visibility = 3.0_f64;
    let mut source = OrderedSteps::new();
    // Additional previous samples are only needed where the visible RGB
    // can differ from the source. Storage scales with uses, not observations.
    let mut visible = Vec::new();
    crate::layout::fit::reserve(&mut visible, points.len(), "ordered color sample contexts")?;
    visible.extend(
        points
            .iter()
            .copied()
            .map(|point| (point, (point.alpha != (1., 1.)).then(OrderedSteps::new))),
    );
    for index in 0..samples {
        crate::operation::check()?;
        let t = if samples == 1 {
            0.5
        } else {
            #[expect(
                clippy::cast_precision_loss,
                reason = "same ordinal fraction as normalization"
            )]
            let fraction = index as f64 / (samples - 1) as f64;
            fraction
        };
        let color = gradient.at(t)?;
        source.include(color.as_rgb(), observers)?;
        for (point, steps) in &mut visible {
            let (contrast, [red, green, blue]) = point.sample(color, t)?;
            visibility = visibility.min(contrast);
            if let Some(steps) = steps {
                steps.include((red, green, blue), observers)?;
            }
        }
    }
    let span = source.previous.map_or(0., |end| source.first_l - end[0].l);
    for (_, steps) in visible {
        if let Some(steps) = steps {
            source.weakest = source.weakest.min(steps.weakest);
            source.ordinary = source.ordinary.min(steps.ordinary);
            source.reversal = source.reversal.max(steps.reversal);
        }
    }
    Ok([
        visibility,
        source.weakest,
        source.ordinary,
        span,
        -source.reversal,
    ])
}

struct OrderedSteps {
    weakest: f64,
    ordinary: f64,
    reversal: f64,
    first_l: f64,
    previous: Option<[Oklab; 8]>,
}

fn observe_all(rgb: (u8, u8, u8), observers: &[Observer; 7]) -> Result<[Oklab; 8]> {
    let lab = Oklab::from_rgb(rgb)?;
    let mut current = [lab; 8];
    let (r, g, b) = rgb;
    for (observed, observer) in current[1..].iter_mut().zip(observers) {
        let [r, g, b] = observer.rgb([r, g, b])?;
        *observed = Oklab::from_rgb((r, g, b))?;
    }
    Ok(current)
}

impl OrderedSteps {
    fn new() -> Self {
        Self {
            weakest: f64::INFINITY,
            ordinary: f64::INFINITY,
            reversal: 0.,
            first_l: 0.,
            previous: None,
        }
    }

    fn include(&mut self, rgb: (u8, u8, u8), observers: &[Observer; 7]) -> Result<()> {
        let current = observe_all(rgb, observers)?;
        let lab = current[0];
        if let Some(old) = self.previous {
            self.ordinary = self.ordinary.min(squared_distance(old[0], lab));
            for (a, b) in old.into_iter().zip(current) {
                self.weakest = self.weakest.min(squared_distance(a, b));
                self.reversal = self.reversal.max(b.l - a.l);
            }
        } else {
            self.first_l = lab.l;
        }
        self.previous = Some(current);
        Ok(())
    }
}

fn score_diverging(
    gradient: &DivergingGradient,
    half: usize,
    points: &[OrderedPointUse],
    observers: &[Observer; 7],
) -> Result<[f64; 6]> {
    let twice = half
        .checked_mul(2)
        .ok_or_else(|| crate::Error::Render("diverging sample span overflow".into()))?;
    let samples = twice
        .checked_add(1)
        .ok_or_else(|| crate::Error::Render("diverging sample count overflow".into()))?;
    let mut visibility = 3.0_f64;
    let mut source = DivergingTrack::with_capacity(samples)?;
    let mut visible = Vec::new();
    crate::layout::fit::reserve(
        &mut visible,
        points.len(),
        "diverging color sample contexts",
    )?;
    for &point in points {
        let track = (point.alpha != (1., 1.))
            .then(|| DivergingTrack::with_capacity(samples))
            .transpose()?;
        visible.push((point, track));
    }
    for index in 0..samples {
        crate::operation::check()?;
        let t = if index == half {
            0.5
        } else {
            #[expect(
                clippy::cast_precision_loss,
                reason = "normalized diverging sample fraction"
            )]
            let fraction = index as f64 / twice as f64;
            fraction
        };
        let color = gradient.at(t)?;
        source.include(color.as_rgb(), observers)?;
        for (point, track) in &mut visible {
            let (contrast, [red, green, blue]) = point.sample(color, t)?;
            visibility = visibility.min(contrast);
            if let Some(track) = track {
                track.include((red, green, blue), observers)?;
            }
        }
    }
    let mut metrics = source.finish(half);
    let span = metrics.span;
    for (_, track) in visible {
        if let Some(track) = track {
            let observed = track.finish(half);
            metrics.cross_wing = metrics.cross_wing.min(observed.cross_wing);
            metrics.step_weakest = metrics.step_weakest.min(observed.step_weakest);
            metrics.step_ordinary = metrics.step_ordinary.min(observed.step_ordinary);
            metrics.reversal = metrics.reversal.max(observed.reversal);
        }
    }
    Ok([
        visibility,
        metrics.cross_wing,
        metrics.step_weakest,
        metrics.step_ordinary,
        span,
        -metrics.reversal,
    ])
}

struct DivergingTrack {
    labs: Vec<[Oklab; 8]>,
}

struct DivergingMetrics {
    cross_wing: f64,
    step_weakest: f64,
    step_ordinary: f64,
    span: f64,
    reversal: f64,
}

impl DivergingTrack {
    fn with_capacity(samples: usize) -> Result<Self> {
        let mut labs = Vec::new();
        crate::layout::fit::reserve(&mut labs, samples, "diverging color observations")?;
        Ok(Self { labs })
    }

    fn include(&mut self, rgb: (u8, u8, u8), observers: &[Observer; 7]) -> Result<()> {
        self.labs.push(observe_all(rgb, observers)?);
        Ok(())
    }

    fn finish(&self, half: usize) -> DivergingMetrics {
        let last = 2 * half;
        let center = &self.labs[half];
        let min_steps = (half / 4).max(1);
        let mut cross_wing = f64::INFINITY;
        for offset in 1..=half {
            let left = &self.labs[half - offset];
            let right = &self.labs[half + offset];
            if 2 * offset >= min_steps {
                for (&a, &b) in left.iter().zip(right) {
                    cross_wing = cross_wing.min(squared_distance(a, b));
                }
            }
            if offset >= min_steps {
                for ((&a, &b), &mid) in left.iter().zip(right).zip(center) {
                    cross_wing = cross_wing
                        .min(squared_distance(a, mid))
                        .min(squared_distance(b, mid));
                }
            }
        }
        let mut step_weakest = f64::INFINITY;
        let mut step_ordinary = f64::INFINITY;
        let mut reversal = 0.0_f64;
        for wing in [&self.labs[..=half], &self.labs[half..=last]] {
            for pair in wing.windows(2) {
                step_ordinary = step_ordinary.min(squared_distance(pair[0][0], pair[1][0]));
                for (&a, &b) in pair[0].iter().zip(&pair[1]) {
                    step_weakest = step_weakest.min(squared_distance(a, b));
                }
            }
            let first = &wing[0];
            let end = &wing[wing.len() - 1];
            for observer in 0..8 {
                let direction = if end[observer].l >= first[observer].l {
                    1.0
                } else {
                    -1.0
                };
                for pair in wing.windows(2) {
                    let backtrack = (pair[0][observer].l - pair[1][observer].l) * direction;
                    reversal = reversal.max(backtrack);
                }
            }
        }
        let span =
            (center[0].l - self.labs[0][0].l).abs() + (self.labs[last][0].l - center[0].l).abs();
        DivergingMetrics {
            cross_wing,
            step_weakest,
            step_ordinary,
            span,
            reversal,
        }
    }
}

fn squared_distance(a: Oklab, b: Oklab) -> f64 {
    (a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ContinuousColorRole;
    use crate::Color;

    #[test]
    fn default_point_ramps_replace_legacy_truncation_with_oklab_point_stops() -> Result<()> {
        let theme = crate::Theme::publication();
        let scales = theme.color_scales();
        let seq_point = scales.resolved_sequential(ContinuousColorRole::Point)?;
        assert_eq!(seq_point, default_point_sequential()?);
        assert_eq!(seq_point.at(0.)?.as_rgb(), LIGHT_POINT[0]);
        assert_eq!(seq_point.at(0.5)?.as_rgb(), LIGHT_POINT[1]);
        assert_eq!(seq_point.at(1.)?.as_rgb(), LIGHT_POINT[2]);
        assert_ne!(seq_point.at(0.)?.as_rgb(), (88, 116, 159));
        assert_eq!(
            scales.resolved_sequential(ContinuousColorRole::Area)?,
            *scales.get_sequential()
        );
        let explicit_seq = scales.clone().sequential(scales.get_sequential().clone())?;
        assert_eq!(
            explicit_seq.resolved_sequential(ContinuousColorRole::Point)?,
            *scales.get_sequential()
        );

        let div_point = scales.resolved_diverging(ContinuousColorRole::Point)?;
        assert_eq!(div_point, default_point_diverging()?);
        assert_eq!(div_point.at(0.)?.as_rgb(), DIVERGING_LIGHT_POINT[0]);
        assert_eq!(div_point.neutral().as_rgb(), DIVERGING_LIGHT_POINT[1]);
        assert_eq!(div_point.at(0.5)?.as_rgb(), DIVERGING_LIGHT_POINT[1]);
        assert_eq!(div_point.at(1.)?.as_rgb(), DIVERGING_LIGHT_POINT[2]);
        assert_eq!(
            scales.resolved_diverging(ContinuousColorRole::Area)?,
            *scales.get_diverging()
        );
        let explicit_div = scales.clone().diverging(scales.get_diverging().clone())?;
        assert_eq!(
            explicit_div.resolved_diverging(ContinuousColorRole::Point)?,
            *scales.get_diverging()
        );
        Ok(())
    }

    #[test]
    fn ordered_choice_uses_actual_bins_and_known_paper_without_an_order_bias() -> Result<()> {
        let theme = crate::Theme::publication();
        let colors = theme.color_scales();
        let white = OpaqueColor::rgb(255, 255, 255).into();
        let dark = OpaqueColor::rgb(20, 32, 51).into();
        let paper = |color| OrderedPointUse {
            paper: Background::known_surface(color, color).unwrap(),
            alpha: (1., 1.),
        };
        let white = paper(white);
        let dark = paper(dark);
        for selection in [
            ContinuousColorScale::sequential(None, None)?,
            ContinuousColorScale::binned([0., 0.2, 0.65, 1.], false, None)?,
            ContinuousColorScale::binned([0., 0.08, 0.23, 0.25, 0.53, 0.71, 0.9, 1.], true, None)?,
        ] {
            let point = selection.resolved_in(colors)?;
            let area = selection.resolved_area_in(colors)?;
            let start = |area: Option<&ContinuousColorScale>, conditions: &[OrderedPointUse]| {
                select_ordered_gradient(&point, area, conditions)?
                    .unwrap()
                    .at(0.)
                    .map(OpaqueColor::as_rgb)
            };
            assert_eq!(start(None, &[white])?, LIGHT_POINT[0]);
            assert_eq!(start(None, &[dark])?, DARK_POINT[0]);
            assert_eq!(start(Some(&area), &[white, dark])?, TWO_PAPERS[0]);
            assert_eq!(start(Some(&area), &[dark, white])?, TWO_PAPERS[0]);
            assert!(select_ordered_gradient(&point, None, &[])?.is_none());
        }
        assert!(Background::known_surface(Color::TRANSPARENT, Color::TRANSPARENT).is_none());
        Ok(())
    }

    #[test]
    fn diverging_choice_adapts_to_light_dark_and_dual_papers_with_distinct_wings() -> Result<()> {
        let theme = crate::Theme::publication();
        let colors = theme.color_scales();
        let paper = |r, g, b| OrderedPointUse {
            paper: Background::known_surface(Color::rgb(r, g, b), Color::rgb(r, g, b)).unwrap(),
            alpha: (1., 1.),
        };
        let white = paper(255, 255, 255);
        let dark_navy = paper(20, 32, 51);
        let dark_slate = paper(23, 32, 43);

        let selection = ContinuousColorScale::diverging(0., None, None)?;
        let point = selection.resolved_in(colors)?;
        let area = selection.resolved_area_in(colors)?;
        assert!(select_diverging_gradient(&point, None, &[])?.is_none());

        let choose = |area_ref: Option<&ContinuousColorScale>, uses: &[OrderedPointUse]| {
            let g = select_diverging_gradient(&point, area_ref, uses)?.unwrap();
            Ok::<_, crate::Error>((
                [g.at(0.)?.as_rgb(), g.neutral().as_rgb(), g.at(1.)?.as_rgb()],
                g,
            ))
        };

        let (light_stops, light_grad) = choose(None, &[white])?;
        assert_eq!(light_stops, DIVERGING_LIGHT_POINT);
        assert_eq!(choose(Some(&area), &[white])?.0, DIVERGING_LIGHT_POINT);

        let (dark_stops, dark_grad) = choose(None, &[dark_navy])?;
        assert_eq!(dark_stops, DIVERGING_DARK_POINT);
        assert_eq!(choose(None, &[dark_slate])?.0, DIVERGING_DARK_POINT);
        assert_eq!(choose(Some(&area), &[dark_navy])?.0, DIVERGING_DARK_POINT);
        assert_eq!(choose(Some(&area), &[dark_slate])?.0, DIVERGING_DARK_POINT);

        let (two_ab, two_grad) = choose(None, &[white, dark_navy])?;
        assert_eq!(two_ab, DIVERGING_TWO_PAPERS);
        assert_eq!(choose(None, &[dark_navy, white])?.0, DIVERGING_TWO_PAPERS);
        assert_eq!(
            choose(Some(&area), &[white, dark_slate])?.0,
            DIVERGING_TWO_PAPERS
        );
        assert_eq!(
            choose(Some(&area), &[dark_slate, white])?.0,
            DIVERGING_TWO_PAPERS
        );

        let observers = all_observers()?;
        for (gradient, required_uses) in [
            (&light_grad, &[white][..]),
            (&dark_grad, &[dark_navy, dark_slate][..]),
            (&two_grad, &[white, dark_navy, dark_slate][..]),
        ] {
            let neutral = gradient.neutral();
            assert_eq!(gradient.at(0.5)?, neutral);
            assert_eq!(neutral.red(), neutral.green());
            assert_eq!(neutral.green(), neutral.blue());

            for step in 0..=32 {
                let t = f64::from(step) / 32.0;
                let sample = gradient.at(t)?;
                for &mount in required_uses {
                    let (contrast, _) = mount.sample(sample, t)?;
                    assert!(
                        contrast >= 3.0,
                        "expected >= 3:1 contrast at t={t}, got {contrast}"
                    );
                }
            }

            let center_obs = observe_all(neutral.as_rgb(), &observers)?;
            for offset in 1..=16 {
                let delta = f64::from(offset) / 32.0;
                let neg = gradient.at(0.5 - delta)?;
                let pos = gradient.at(0.5 + delta)?;
                assert_ne!(neg, pos);
                let neg_obs = observe_all(neg.as_rgb(), &observers)?;
                let pos_obs = observe_all(pos.as_rgb(), &observers)?;
                for ((n_lab, p_lab), c_lab) in neg_obs.into_iter().zip(pos_obs).zip(center_obs) {
                    assert!(
                        squared_distance(n_lab, p_lab) > 0.0,
                        "wings collapsed at delta={delta}"
                    );
                    if offset >= 4 {
                        assert!(squared_distance(n_lab, c_lab) > 0.0);
                        assert!(squared_distance(p_lab, c_lab) > 0.0);
                    }
                }
                // Index 1 in `observe_all` is CvdSpec::grayscale(): negative stays darker than positive.
                assert!(neg_obs[1].l < pos_obs[1].l);
            }
        }
        Ok(())
    }
}
