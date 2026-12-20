//! Continuous-color content inside the single sectioned guide envelope.

use super::descriptor::ContinuousDescriptor;
use super::{GuideText, GuideTextRole, LegendCall, LegendMetrics};
use crate::layout::fit::{self, FitKind, FitScope, PlanError};
use crate::layout::kernel::{SpatialRounding, TrackSpec};
use crate::layout::{AddressRole, PhysicalTextAlignment, PixelRect, ResolvedTextPlan};
use crate::render::backend::{
    self, FillStyle, PlacedText, PlannedTextPlacement, Point2D, TextAnchor,
};
use crate::theme::spacing::ExactLength;
use crate::theme::ColorbarPaint;
use crate::Error;

/// Shared geometry for sectioned and channel colorbars, in label em.
#[derive(Clone, Debug)]
pub(crate) struct ColorbarStyle {
    pub(crate) thickness: f64,
    pub(crate) outward: f64,
    inward: f64,
    stroke: Option<backend::LineStyle>,
}
impl ColorbarStyle {
    pub(crate) fn new(theme: &crate::theme::ResolvedTheme, em: f64) -> crate::Result<Self> {
        let thickness = theme
            .legend
            .lengths(em, em)?
            .thickness
            .pixels_rounded(SpatialRounding::NearestEven)?;
        if thickness <= 0. {
            return Err(Error::Render(
                "colorbar thickness collapses in CSS quanta".into(),
            ));
        }
        let direction = theme.legend.get_colorbar_tick_direction();
        let (outward, inward) = direction.map_or((0., 0.), |d| d.split(0.3 * em));
        Ok(Self {
            thickness,
            outward,
            inward: inward.min(thickness),
            stroke: direction.map(|_| backend::LineStyle {
                color: theme.typography.guides.legend_label.get_color(),
                width: 1.,
                pattern: crate::style::LinePattern::Solid,
            }),
        })
    }

    pub(crate) fn tick(
        &self,
        edge: Point2D,
        horizontal: bool,
    ) -> Option<([Point2D; 2], backend::LineStyle)> {
        let stroke = self.stroke.clone()?;
        let endpoints = if horizontal {
            [
                Point2D::new(edge.x, edge.y + self.inward),
                Point2D::new(edge.x, edge.y - self.outward),
            ]
        } else {
            [
                Point2D::new(edge.x - self.inward, edge.y),
                Point2D::new(edge.x + self.outward, edge.y),
            ]
        };
        Some((endpoints, stroke))
    }
}

fn hard(value: &ExactLength) -> Result<i64, Error> {
    Ok(value.round(SpatialRounding::Ceil)?.quanta())
}

fn centered_text(plan: ResolvedTextPlan, x: f64, y: f64) -> Result<PlacedText, Error> {
    let offset =
        super::measurement::pixels(plan.first_line_center_above_baseline_quanta().unwrap_or(0));
    let placement = crate::layout::text::placement::resolve(
        PlannedTextPlacement::baseline(Point2D::new(x, y - offset), TextAnchor::Middle, 0.0),
        &plan,
        None,
    )?;
    Ok(PlacedText { plan, placement })
}

fn top_aligned_text(plan: ResolvedTextPlan, x: f64, top: f64) -> Result<PlacedText, Error> {
    let baseline = top - super::measurement::pixels(plan.first_baseline_quanta.unwrap_or(0));
    let placement = crate::layout::text::placement::resolve(
        PlannedTextPlacement::baseline(Point2D::new(x, baseline), TextAnchor::Middle, 0.0),
        &plan,
        None,
    )?;
    Ok(PlacedText { plan, placement })
}

fn projected_minimum(
    lengths: &[f64],
    fractions: &[f64],
    gap: &ExactLength,
    traced: &ExactLength,
) -> Result<ExactLength, Error> {
    let mut required = traced.times(1);
    if let [half_extent] = lengths {
        let candidate = gap.times(2).add_pixels(2.0 * half_extent)?;
        if required.compare(&candidate).is_lt() {
            required = candidate;
        }
        return Ok(required);
    }
    for (extent, fraction) in lengths.windows(2).zip(fractions.windows(2)) {
        let candidate = gap
            .add_pixels(extent[0])?
            .add_pixels(extent[1])?
            .divided_by(fraction[1] - fraction[0])?;
        if required.compare(&candidate).is_lt() {
            required = candidate;
        }
    }
    Ok(required)
}

pub(super) fn intrinsic_width(
    descriptor: &ContinuousDescriptor,
    theme: &crate::text::TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
) -> Result<ExactLength, Error> {
    let mut width = ExactLength::pixels(0.0)?;
    for label in descriptor.ticks.numeric.labels.iter().map(String::as_str) {
        let plan = theme.measure_appearance_text(
            label,
            theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
            PhysicalTextAlignment::Start,
            "continuous guide value width",
        )?;
        let column = metrics
            .exact
            .thickness
            .add_pixels(metrics.colorbar.outward)?
            .add_length(&metrics.exact.key_label_gap)
            .add_pixels(plan.width().max(plan.fit_width()))?;
        if width.compare(&column).is_lt() {
            width = column;
        }
    }
    if let Some(key) = &descriptor.missing {
        let plan = theme.measure_appearance_text(
            &key.label,
            theme.guide_text_appearance(GuideTextRole::Entry),
            PhysicalTextAlignment::Start,
            "continuous guide missing key",
        )?;
        let candidate = metrics
            .exact
            .key_width
            .add_length(&metrics.exact.key_label_gap)
            .add_pixels(plan.width().max(plan.fit_width()))?;
        if width.compare(&candidate).is_lt() {
            width = candidate;
        }
    }
    if let Some(text) = &descriptor.ticks.numeric.explanation {
        let candidate = ExactLength::pixels(crate::numeric::slot::preferred_width(
            text,
            theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
            theme,
        )?)?;
        if width.compare(&candidate).is_lt() {
            width = candidate;
        }
    }
    Ok(width)
}

/// Shaped body operands before the common finite section allocation. It owns no
/// title, frame, outer padding, placement trial or measurement cache.
pub(super) struct ColorContent {
    labels: Vec<ResolvedTextPlan>,
    missing: Option<ResolvedTextPlan>,
    along: Vec<f64>,
    required: f64,
    label_height: f64,
    label_width: f64,
    missing_height: ExactLength,
    missing_width: ExactLength,
    missing_inset: f64,
    under_pad: f64,
    over_pad: f64,
    horizontal: bool,
    explanation: Option<crate::numeric::slot::ExplanationPlan>,
    explanation_height: ExactLength,
}

impl ColorContent {
    #[expect(
        clippy::too_many_lines,
        reason = "one color body retains truthful numeric positions and actual shaped extents before allocation"
    )]
    pub(super) fn prepare(
        descriptor: &ContinuousDescriptor,
        width: i64,
        horizontal: bool,
        theme: &crate::text::TextRequestContext<'_, '_>,
        metrics: &LegendMetrics,
        scope: &FitScope,
    ) -> Result<Self, PlanError> {
        let mut labels = Vec::new();
        fit::reserve(
            &mut labels,
            descriptor.ticks.numeric.labels.len(),
            "continuous guide labels",
        )?;
        let eligible = crate::data::source::collect_source(
            (0..descriptor.ticks.numeric.labels.len()).map(Ok),
        )?;
        for (index, label) in descriptor.ticks.numeric.labels.iter().enumerate() {
            let appearance = theme.guide_text_appearance(crate::guides::GuideTextRole::Number);
            let plan = fit::measured(crate::layout::text::request::measure_occurrence(
                theme,
                label,
                appearance,
                width,
                PhysicalTextAlignment::Center,
                "continuous guide value",
                scope,
                (index, &eligible),
            ))?;
            if plan.occupied_size().0.max(plan.fit_width()) > super::measurement::pixels(width) {
                return Err(scope
                    .child(AddressRole::GuideLabel, index)?
                    .failure(
                        FitKind::Text,
                        "continuous guide number exceeds its assigned width",
                    )
                    .into());
            }
            labels.push(plan);
        }
        crate::layout::text::font_fit::uniform(theme, &mut labels, scope)?;
        if labels.is_empty() {
            return Err(Error::Render(
                "continuous guide must have at least one prepared label".into(),
            )
            .into());
        }
        let missing = descriptor
            .missing
            .as_ref()
            .map(|key| {
                theme.measure_appearance_text(
                    &key.label,
                    theme.guide_text_appearance(crate::guides::GuideTextRole::Entry),
                    PhysicalTextAlignment::Start,
                    "continuous guide missing key",
                )
            })
            .transpose()?;
        let missing_inset = descriptor
            .missing
            .as_ref()
            .and_then(|key| key.outline.as_ref())
            .map_or(0.0, |outline| f64::from(outline.get_width()) / 2.0);
        let missing_height = if let Some(plan) = &missing {
            let first_line_offset = super::measurement::pixels(
                plan.first_line_center_from_middle_quanta()
                    .unwrap_or(0)
                    .max(0),
            );
            let key = metrics
                .exact
                .key_width
                .add_pixels(2.0 * first_line_offset + missing_inset)?;
            let text = ExactLength::pixels(plan.height())?;
            if key.compare(&text).is_lt() {
                text
            } else {
                key
            }
            .add_length(&metrics.exact.row_gap)
        } else {
            ExactLength::pixels(0.0)?
        };
        let missing_width = if let Some(plan) = &missing {
            metrics
                .exact
                .key_width
                .add_length(&metrics.exact.key_label_gap)
                .add_pixels(plan.width().max(plan.fit_width()))?
        } else {
            ExactLength::pixels(0.0)?
        };
        let mut along = Vec::new();
        fit::reserve(
            &mut along,
            labels.len(),
            "continuous guide projected extents",
        )?;
        for plan in &labels {
            let placed = centered_text(plan.clone(), 0.0, 0.0)?;
            let mut ink = crate::render::geometry::GeometrySnapshot::new();
            ink.text(placed.placement, &placed.plan, None)?;
            let painted = ink
                .bounds()
                .iter()
                .map(|bounds| {
                    if horizontal {
                        (-bounds.left).max(bounds.right)
                    } else {
                        (-bounds.bottom).max(bounds.top)
                    }
                })
                .fold(0.0_f64, f64::max);
            let half_box = if horizontal {
                plan.width().max(plan.fit_width()) / 2.0
            } else {
                let bounds =
                    crate::layout::text::placement::logical_bounds(placed.placement, &placed.plan)?;
                (-bounds.y0).max(bounds.y1)
            };
            along.push(half_box.max(painted));
        }
        let fractions = &descriptor.ticks.fractions;
        if fractions.len() != labels.len() {
            return Err(
                Error::Render("continuous guide tick and label counts disagree".into()).into(),
            );
        }
        if fractions.windows(2).any(|pair| pair[1] <= pair[0]) {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "continuous guide labels have no positive projected separation",
                )
                .into());
        }
        let anchors = &descriptor.ticks.mandatory;
        let required_along: Vec<_> = anchors.iter().map(|&i| along[i]).collect();
        let required_fractions: Vec<_> = anchors.iter().map(|&i| fractions[i]).collect();
        let required = projected_minimum(
            if anchors.is_empty() {
                &along
            } else {
                &required_along
            },
            if anchors.is_empty() {
                fractions
            } else {
                &required_fractions
            },
            &metrics.exact.row_gap.add_pixels(2.0 / 1024.0)?,
            &metrics.exact.minimum,
        )?
        .pixels_rounded(SpatialRounding::Ceil)?
        .max(metrics.minimum);
        let label_height = labels
            .iter()
            .map(|plan| plan.occupied_size().1)
            .fold(0.0_f64, f64::max);
        let label_width = labels
            .iter()
            .map(|plan| plan.occupied_size().0.max(plan.fit_width()))
            .fold(0.0_f64, f64::max);
        let explanation = descriptor
            .ticks
            .numeric
            .explanation
            .as_ref()
            .map(|text| {
                crate::numeric::slot::ExplanationPlan::measure(
                    text,
                    theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
                    super::measurement::pixels(width),
                    crate::text::TextAlignment::Start,
                    theme,
                    scope,
                )
            })
            .transpose()?
            .flatten();
        let explanation_height = if let Some(plan) = &explanation {
            metrics.exact.row_gap.add_pixels(plan.height)?
        } else {
            ExactLength::pixels(0.0)?
        };
        let extremes = descriptor.selection.get_extremes();
        let under_pad = if extremes.under.is_some() { 6.0 } else { 0.0 };
        let over_pad = if extremes.over.is_some() { 6.0 } else { 0.0 };
        Ok(Self {
            labels,
            missing,
            along,
            required,
            label_height,
            label_width,
            missing_height,
            missing_width,
            missing_inset,
            under_pad,
            over_pad,
            horizontal,
            explanation,
            explanation_height,
        })
    }

    fn body_height(&self, length: f64, metrics: &LegendMetrics) -> Result<ExactLength, Error> {
        let body = if self.horizontal {
            metrics
                .exact
                .thickness
                .add_pixels(metrics.colorbar.outward)?
                .add_length(&metrics.exact.row_gap)
                .add_pixels(self.label_height)?
        } else {
            self.full_span(length)?
        };
        Ok(body
            .add_length(&self.missing_height)
            .add_length(&self.explanation_height))
    }

    fn endpoints(&self) -> (f64, f64) {
        (
            self.along[0].max(self.under_pad),
            self.along[self.along.len() - 1].max(self.over_pad),
        )
    }

    /// Include the actual ink and end caps outside the ramp on either axis.
    fn full_span(&self, length: f64) -> Result<ExactLength, Error> {
        let (first, last) = self.endpoints();
        ExactLength::pixels(length)?
            .add_pixels(first)?
            .add_pixels(last)
    }

    pub(super) fn horizontal_widths(
        &self,
        metrics: &LegendMetrics,
    ) -> Result<(ExactLength, ExactLength), Error> {
        Ok((
            self.full_span(self.required)?,
            self.full_span(self.required.max(metrics.preferred))?,
        ))
    }

    pub(super) fn track(
        &self,
        title: &ExactLength,
        metrics: &LegendMetrics,
    ) -> Result<TrackSpec, Error> {
        let minimum = hard(&title.add_length(&self.body_height(self.required, metrics)?))?;
        let preferred = hard(
            &title.add_length(&self.body_height(self.required.max(metrics.preferred), metrics)?),
        )?;
        Ok(TrackSpec {
            min: minimum,
            preferred,
            max: Some(preferred),
            flexible: !self.horizontal,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "one assigned color body consumes shared metrics and finite section capacity without an outer owner"
    )]
    pub(super) fn assign(
        self,
        descriptor: &ContinuousDescriptor,
        width: i64,
        height: Option<&ExactLength>,
        compact: bool,
        metrics: &LegendMetrics,
        compact_changes: &mut bool,
        scope: &FitScope,
    ) -> Result<MeasuredColorBody, PlanError> {
        let pixels = super::measurement::pixels;
        let (first, last) = self.endpoints();
        let maximum = if self.horizontal {
            pixels(width) - first - last
        } else if let Some(height) = height {
            height
                .subtract(
                    &self
                        .missing_height
                        .add_length(&self.explanation_height)
                        .add_pixels(first)?
                        .add_pixels(last)?,
                )
                .map(|length| length.pixels_rounded(SpatialRounding::Floor))
                .transpose()?
                .unwrap_or(0.0)
        } else {
            metrics.preferred.max(self.required)
        };
        if maximum < self.required {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "continuous guide gradient is shorter than its projected label minimum",
                )
                .into());
        }
        let preferred = metrics.preferred.min(maximum).max(self.required);
        if !compact {
            *compact_changes |= preferred > self.required;
        }
        let length = if compact { self.required } else { preferred };
        let along_width = if self.horizontal {
            self.full_span(length)?
        } else {
            metrics
                .exact
                .thickness
                .add_pixels(metrics.colorbar.outward)?
                .add_length(&metrics.exact.key_label_gap)
                .add_pixels(self.label_width)?
        };
        let content_width = if along_width.compare(&self.missing_width).is_lt() {
            &self.missing_width
        } else {
            &along_width
        };
        let content_width = if self.explanation.is_some() {
            ExactLength::pixels(pixels(width))?
        } else {
            content_width.times(1)
        };
        let occupied_width = hard(&content_width)?;
        let occupied_height = self.body_height(length, metrics)?;
        if occupied_width > width
            || height.is_some_and(|height| height.compare(&occupied_height).is_lt())
        {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    format!("continuous color body exceeds its assigned section: width {width} quanta requires {occupied_width}, height {:?} quanta requires {}",
                        height.map(hard).transpose()?, hard(&occupied_height)?),
                )
                .into());
        }
        let thickness = metrics.colorbar.thickness;
        let (gradient, start, end) = if self.horizontal {
            (
                PixelRect::new(first, first + length, -thickness, 0.0),
                Point2D::new(first, -thickness / 2.0),
                Point2D::new(first + length, -thickness / 2.0),
            )
        } else {
            (
                PixelRect::new(0.0, thickness, -last - length, -last),
                Point2D::new(thickness / 2.0, -last - length),
                Point2D::new(thickness / 2.0, -last),
            )
        };
        if let ColorbarPaint::Gradient(stops) = &descriptor.paint {
            backend::validate_linear_gradient(gradient, start, end, stops)?;
        }
        let extremes = descriptor.selection.get_extremes();
        let label_x = metrics
            .exact
            .thickness
            .add_pixels(metrics.colorbar.outward)?
            .add_length(&metrics.exact.key_label_gap)
            .pixels_rounded(SpatialRounding::NearestEven)?;
        let row_gap = metrics
            .exact
            .row_gap
            .pixels_rounded(SpatialRounding::NearestEven)?;
        let mut labels = Vec::new();
        fit::reserve(
            &mut labels,
            self.labels.len(),
            "placed continuous guide labels",
        )?;
        let indices = descriptor.ticks.selected(
            &self.along,
            length,
            row_gap + 2. / 1024.,
            metrics.font_size,
        )?;
        for (index, plan) in self.labels.into_iter().enumerate() {
            if indices.binary_search(&index).is_err() {
                continue;
            }
            let fraction = descriptor.ticks.fractions[index];
            if self.horizontal {
                labels.push(top_aligned_text(
                    plan,
                    gradient.x0 + length * fraction,
                    -thickness - row_gap - metrics.colorbar.outward,
                )?);
            } else {
                let x = label_x + plan.width() / 2.0;
                labels.push(centered_text(plan, x, gradient.y0 + length * fraction)?);
            }
        }

        let region = PixelRect::new(
            0.0,
            content_width.pixels_rounded(SpatialRounding::Floor)?,
            -occupied_height.pixels_rounded(SpatialRounding::Floor)?,
            0.0,
        );
        crate::layout::text::visibility::apply(
            &mut labels,
            &indices,
            region,
            !self.horizontal,
            scope,
        )?;
        let missing = self
            .missing
            .zip(descriptor.missing.as_ref())
            .map(|(plan, key)| {
                let thickness = metrics.handle_w;
                let label_x = thickness + metrics.handle_text;
                let bottom = -occupied_height.pixels_rounded(SpatialRounding::NearestEven)?
                    + self
                        .explanation_height
                        .pixels_rounded(SpatialRounding::NearestEven)?;
                let first_line_offset = super::measurement::pixels(
                    plan.first_line_center_from_middle_quanta()
                        .unwrap_or(0)
                        .max(0),
                );
                let row_height = plan
                    .height()
                    .max(thickness + 2.0 * first_line_offset + self.missing_inset);
                let center = bottom + row_height / 2.0;
                let first_center = center + first_line_offset;
                Ok::<_, Error>((
                    PixelRect::new(
                        0.0,
                        thickness,
                        first_center - thickness / 2.0,
                        first_center + thickness / 2.0,
                    ),
                    crate::theme::FixedFillTheme::new(key.fill, key.outline.clone())?
                        .backend_style(),
                    PlacedText::middle(
                        plan,
                        Point2D::new(label_x, center),
                        TextAnchor::Start,
                        0.0,
                    )?,
                ))
            })
            .transpose()?;
        let explanation = self
            .explanation
            .map(|plan| {
                let top =
                    -occupied_height.pixels_rounded(SpatialRounding::NearestEven)? + plan.height;
                Ok::<_, Error>(plan.at(0.0, top))
            })
            .transpose()?;
        let measured = MeasuredColorBody {
            width: content_width,
            height: occupied_height,
            gradient,
            start,
            end,
            paint: descriptor.paint.clone(),
            under_cap: extremes.under,
            over_cap: extremes.over,
            horizontal: self.horizontal,
            ticks: crate::data::source::collect_source(indices.iter().filter_map(|&i| {
                let fraction = descriptor.ticks.fractions[i];
                let edge = if self.horizontal {
                    Point2D::new(gradient.x0 + length * fraction, gradient.y0)
                } else {
                    Point2D::new(gradient.x1, gradient.y0 + length * fraction)
                };
                metrics.colorbar.tick(edge, self.horizontal).map(Ok)
            }))?,
            indices,
            labels,
            missing,
            explanation,
        };
        let custom = measured.labels.iter().any(|label| {
            label.plan.request.as_ref().is_some_and(|request| {
                request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
                    || request
                        .instructions()
                        .visibility
                        .as_ref()
                        .is_some_and(crate::text::TextVisibility::reduces)
            })
        });
        if !custom && !measured.labels_have_clearance(self.horizontal, metrics.row_gap)? {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "continuous guide projected label ink violates its traced adjacent gap",
                )
                .into());
        }
        Ok(measured)
    }
}

/// Frozen content relative to the section body's top-left; y decreases down.
#[derive(Debug)]
pub(super) struct MeasuredColorBody {
    pub(super) width: ExactLength,
    pub(super) height: ExactLength,
    pub(super) gradient: PixelRect,
    start: Point2D,
    end: Point2D,
    paint: ColorbarPaint,
    under_cap: Option<crate::Color>,
    over_cap: Option<crate::Color>,
    pub(super) horizontal: bool,
    ticks: Vec<([Point2D; 2], backend::LineStyle)>,
    indices: Vec<usize>,
    labels: Vec<PlacedText>,
    missing: Option<(PixelRect, FillStyle, PlacedText)>,
    pub(super) explanation: Option<PlacedText>,
}

impl MeasuredColorBody {
    /// Calls emitted by this body. A hidden explanation is emitted by its section.
    pub(super) fn call_count(&self) -> Option<usize> {
        let paint = match &self.paint {
            ColorbarPaint::Bins(blocks) => blocks.len(),
            ColorbarPaint::Gradient(_) => 1,
        };
        let extras = usize::from(self.under_cap.is_some())
            + usize::from(self.over_cap.is_some())
            + usize::from(self.explanation.is_some())
            + 2 * usize::from(self.missing.is_some());
        paint
            .checked_add(self.ticks.len())?
            .checked_add(self.labels.len())?
            .checked_add(extras)
    }

    fn labels_have_clearance(&self, horizontal: bool, gap: f64) -> Result<bool, Error> {
        let mut previous = None;
        for text in &self.labels {
            let mut ink = crate::render::geometry::GeometrySnapshot::new();
            ink.text(text.placement, &text.plan, None)?;
            if let Some(bounds) = ink
                .bounds()
                .iter()
                .copied()
                .reduce(crate::render::geometry::GeometryBox::union)
            {
                let (start, end) = if horizontal {
                    (bounds.left, bounds.right)
                } else {
                    (bounds.bottom, bounds.top)
                };
                if previous.is_some_and(|previous| start - previous < gap) {
                    return Ok(false);
                }
                previous = Some(end);
            }
        }
        Ok(true)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "emits continuous gradient or binned blocks, under/over end caps, labels, missing key, and explanation"
    )]
    pub(super) fn visit_calls(
        &self,
        section: usize,
        x: f64,
        y: f64,
        mut emit: impl FnMut(LegendCall) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let translate = |point: Point2D| Point2D::new(point.x + x, point.y + y);
        let text = |role, text: &PlacedText| {
            let mut text = text.clone();
            text.placement.position = translate(text.placement.position);
            text.plan = text.plan.translate_paint_region(x, y);
            LegendCall::text(section, role, text)
        };
        let bounds = self.gradient;
        let gradient = PixelRect::new(bounds.x0 + x, bounds.x1 + x, bounds.y0 + y, bounds.y1 + y);
        match &self.paint {
            ColorbarPaint::Bins(blocks) => {
                let span = if self.horizontal {
                    gradient.x1 - gradient.x0
                } else {
                    gradient.y1 - gradient.y0
                };
                for (index, &(f0, f1, col)) in blocks.iter().enumerate() {
                    let fill = FillStyle::tile(col);
                    let quad = if self.horizontal {
                        let bx0 = gradient.x0 + span * f0;
                        let bx1 = gradient.x0 + span * f1;
                        [
                            Point2D::new(bx0, gradient.y0),
                            Point2D::new(bx1, gradient.y0),
                            Point2D::new(bx1, gradient.y1),
                            Point2D::new(bx0, gradient.y1),
                        ]
                    } else {
                        let by0 = gradient.y0 + span * f0;
                        let by1 = gradient.y0 + span * f1;
                        [
                            Point2D::new(gradient.x0, by0),
                            Point2D::new(gradient.x1, by0),
                            Point2D::new(gradient.x1, by1),
                            Point2D::new(gradient.x0, by1),
                        ]
                    };
                    emit(LegendCall::Sample {
                        section,
                        index,
                        points: quad,
                        style: fill,
                    })?;
                }
            }
            ColorbarPaint::Gradient(stops) => emit(LegendCall::Gradient(
                gradient,
                translate(self.start),
                translate(self.end),
                stops.clone(),
            ))?,
        }
        let cap_len = 5.0_f64;
        if let Some(under) = self.under_cap {
            let fill = FillStyle::new(under, under, 0.0);
            let quad = if self.horizontal {
                let mid_y = f64::midpoint(gradient.y0, gradient.y1);
                [
                    Point2D::new(gradient.x0 - 1.0, gradient.y0),
                    Point2D::new(gradient.x0 - 1.0, gradient.y1),
                    Point2D::new(gradient.x0 - 1.0 - cap_len, mid_y),
                    Point2D::new(gradient.x0 - 1.0 - cap_len, mid_y),
                ]
            } else {
                let mid_x = f64::midpoint(gradient.x0, gradient.x1);
                [
                    Point2D::new(gradient.x0, gradient.y0 - 1.0),
                    Point2D::new(gradient.x1, gradient.y0 - 1.0),
                    Point2D::new(mid_x, gradient.y0 - 1.0 - cap_len),
                    Point2D::new(mid_x, gradient.y0 - 1.0 - cap_len),
                ]
            };
            emit(LegendCall::Fill(quad, fill, None))?;
        }
        if let Some(over) = self.over_cap {
            let fill = FillStyle::new(over, over, 0.0);
            let quad = if self.horizontal {
                let mid_y = f64::midpoint(gradient.y0, gradient.y1);
                [
                    Point2D::new(gradient.x1 + 1.0, gradient.y0),
                    Point2D::new(gradient.x1 + 1.0, gradient.y1),
                    Point2D::new(gradient.x1 + 1.0 + cap_len, mid_y),
                    Point2D::new(gradient.x1 + 1.0 + cap_len, mid_y),
                ]
            } else {
                let mid_x = f64::midpoint(gradient.x0, gradient.x1);
                [
                    Point2D::new(gradient.x0, gradient.y1 + 1.0),
                    Point2D::new(gradient.x1, gradient.y1 + 1.0),
                    Point2D::new(mid_x, gradient.y1 + 1.0 + cap_len),
                    Point2D::new(mid_x, gradient.y1 + 1.0 + cap_len),
                ]
            };
            emit(LegendCall::Fill(quad, fill, None))?;
        }
        for (points, stroke) in &self.ticks {
            emit(LegendCall::Line(
                points.map(translate),
                stroke.clone(),
                None,
            ))?;
        }
        for (&index, label) in self.indices.iter().zip(&self.labels) {
            emit(text(GuideText::Label(GuideTextRole::Number, index), label))?;
        }
        if let Some(explanation) = &self.explanation {
            emit(text(GuideText::Explanation, explanation))?;
        }
        if let Some((bounds, fill, label)) = &self.missing {
            emit(LegendCall::Fill(
                [
                    translate(Point2D::new(bounds.x0, bounds.y0)),
                    translate(Point2D::new(bounds.x1, bounds.y0)),
                    translate(Point2D::new(bounds.x1, bounds.y1)),
                    translate(Point2D::new(bounds.x0, bounds.y1)),
                ],
                fill.clone(),
                None,
            ))?;
            emit(text(GuideText::Missing, label))?;
        }
        Ok(())
    }

    pub(super) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        round.observe_count(usize::from(self.horizontal))?;
        for value in [
            self.gradient.x0,
            self.gradient.y0,
            self.gradient.x1,
            self.gradient.y1,
            self.start.x,
            self.start.y,
            self.end.x,
            self.end.y,
        ] {
            round.observe_number(value)?;
        }
        for label in &self.labels {
            crate::operation::check()?;
            round.observe_text(&label.plan)?;
            round.observe_placement(label.placement)?;
        }
        round.observe_count(usize::from(self.explanation.is_some()))?;
        if let Some(explanation) = &self.explanation {
            round.observe_text(&explanation.plan)?;
            round.observe_placement(explanation.placement)?;
        }
        match &self.paint {
            ColorbarPaint::Gradient(stops) => {
                round.observe_count(stops.len())?;
                for stop in stops.iter() {
                    crate::operation::check()?;
                    round.observe_number(stop.offset())?;
                    let paint = stop.color();
                    round.observe_number(paint.get_alpha())?;
                    for channel in [paint.red(), paint.green(), paint.blue()] {
                        round.observe_count(usize::from(channel))?;
                    }
                }
            }
            ColorbarPaint::Bins(blocks) => {
                round.observe_count(blocks.len())?;
                for &(start, end, paint) in blocks.iter() {
                    crate::operation::check()?;
                    round.observe_number(start)?;
                    round.observe_number(end)?;
                    round.observe_legend_glyph(None, None, Some(&FillStyle::tile(paint)))?;
                }
            }
        }
        round.observe_count(usize::from(self.missing.is_some()))?;
        if let Some((bounds, fill, label)) = &self.missing {
            round.observe_box(*bounds)?;
            round.observe_legend_glyph(None, None, Some(fill))?;
            round.observe_text(&label.plan)?;
            round.observe_placement(label.placement)?;
        }
        Ok(())
    }
}
