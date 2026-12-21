use super::color::Oklab;
use super::contrast::Background;
use super::cvd::Observer;
use super::{ColorStop, ContinuousColorScale, OpaqueColor, ResolvedTheme, SequentialGradient};
use crate::scales::{CvdSpec, Normalization};
use crate::Result;

// COLOR_REVIEW §1.8: native OKLCH controls quantized once with ReduceChroma,
// then interpolated in OKLab. W and D are point candidates; A is an additional
// wide candidate for mixed uses, and J is a possible compromise on two papers.
const LIGHT_POINT: [(u8, u8, u8); 3] = [(29, 157, 175), (0, 104, 164), (42, 50, 104)];
const DARK_POINT: [(u8, u8, u8); 3] = [(156, 235, 235), (77, 177, 224), (86, 112, 177)];
const WIDE: [(u8, u8, u8); 3] = [(191, 239, 242), (57, 161, 207), (42, 50, 104)];
const TWO_PAPERS: [(u8, u8, u8); 3] = [(74, 157, 156), (47, 135, 183), (85, 112, 176)];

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
            .ordered_under_panel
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
    let observers = [
        CvdSpec::grayscale(),
        CvdSpec::protan(0.5)?,
        CvdSpec::protan(1.)?,
        CvdSpec::deutan(0.5)?,
        CvdSpec::deutan(1.)?,
        CvdSpec::tritan(0.5)?,
        CvdSpec::tritan(1.)?,
    ]
    .map(CvdSpec::observer);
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
        let [(r0, g0, b0), (r1, g1, b1), (r2, g2, b2)] = colors;
        let candidate = SequentialGradient::new([
            ColorStop::new(0., OpaqueColor::rgb(r0, g0, b0))?,
            ColorStop::new(0.5, OpaqueColor::rgb(r1, g1, b1))?,
            ColorStop::new(1., OpaqueColor::rgb(r2, g2, b2))?,
        ])?;
        let candidate_score = score(&candidate, samples, point_uses, &observers)?;
        if better(candidate_score, best_score) {
            best = candidate;
            best_score = candidate_score;
        }
    }
    Ok(Some(best))
}

fn better(candidate: [f64; 5], best: [f64; 5]) -> bool {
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
        let lab = Oklab::from_rgb(rgb)?;
        let mut current = [lab; 8];
        let (r, g, b) = rgb;
        for (observed, observer) in current[1..].iter_mut().zip(observers) {
            let [r, g, b] = observer.rgb([r, g, b])?;
            *observed = Oklab::from_rgb((r, g, b))?;
        }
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

fn squared_distance(a: Oklab, b: Oklab) -> f64 {
    (a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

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
}
