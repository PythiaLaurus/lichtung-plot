//! Root-prepared estimate semantics and selected point/interval/label geometry.

use crate::alpha::{
    marks::{line_style, point_ink, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::Error;

use crate::builder::PlotDescription;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::{Layout, PhysicalTextAlignment, ResolvedTextPlan};
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D, TextAnchor};
use crate::spec::{AxisScale, EstimateStatus, PlotMeasureContext};
#[cfg(test)]
use crate::Plot;

#[cfg(test)]
mod alpha_tests;
mod result;

#[derive(Debug)]
pub(crate) struct PreparedEstimate {
    estimates: Vec<Option<EstimateTuple>>,
    level_intervals: Vec<Vec<crate::plots::point_interval::LevelInterval>>,
    all_levels: Vec<f64>,
    alphas: Vec<ObservationAlpha>,
    line_alphas: Vec<ObservationAlpha>,
    // Optional index in the registered significance subset; None for numeric text.
    adjacent: Vec<Option<(String, Option<usize>)>>,
    reference: Option<f64>,
    value_presentation: Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
}

impl PreparedEstimate {
    pub(crate) fn numeric_explanation(&self) -> Option<&crate::Text> {
        self.value_presentation
            .as_ref()
            .and_then(|numeric| numeric.set.explanation.as_ref())
    }
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let point = chart.legend_point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_interval_estimate(),
        );
        let line = theme
            .marks
            .get_strokes()
            .get_summaries()
            .get_estimate_interval()
            .backend_style();
        for (index, ((row, &alpha), &interval)) in self
            .estimates
            .iter()
            .zip(&self.alphas)
            .zip(&self.line_alphas)
            .enumerate()
        {
            let Some(row) = row else { continue };
            guide.point(AlphaGlyphRole::Primary, alpha, point.clone(), false)?;
            let has_levels = self
                .level_intervals
                .get(index)
                .is_some_and(|levels| !levels.is_empty());
            if row.lower.zip(row.upper).is_some() || has_levels {
                guide.line(
                    AlphaGlyphRole::Line,
                    crate::alpha::AlphaUnitKind::Observation,
                    AlphaUnit::observation(interval),
                    interval.value,
                    line.clone(),
                    false,
                )?;
            }
        }
        Ok(())
    }

    fn interval_ink(&self, theme: &crate::text::TextRequestContext<'_, '_>) -> Result<f64, Error> {
        crate::alpha::marks::require_aligned_points(self.estimates.len(), self.line_alphas.len())?;
        let style = theme
            .marks
            .get_strokes()
            .get_summaries()
            .get_estimate_interval()
            .backend_style();
        let mut width = 0.0_f64;
        let max_level_factor = if self.all_levels.len() > 1 { 2.2 } else { 1.0 };
        for (index, (row, alpha)) in self.estimates.iter().zip(&self.line_alphas).enumerate() {
            let has_levels = self
                .level_intervals
                .get(index)
                .is_some_and(|levels| !levels.is_empty());
            if row.and_then(|tuple| tuple.lower.zip(tuple.upper)).is_some() || has_levels {
                let mut s = line_style(alpha.value, style.clone());
                if has_levels {
                    #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
                    {
                        s.width = (f64::from(s.width) * max_level_factor) as f32;
                    }
                }
                width = width.max(crate::render::geometry::line_ink_width(&s)?);
            }
        }
        Ok(width)
    }

    fn point_ink(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Option<crate::alpha::marks::PointInk>, Error> {
        point_ink(
            &chart.point_style(
                theme,
                (0, 0, 0),
                theme.marks.get_points().get_radii().get_interval_estimate(),
            ),
            self.estimates
                .iter()
                .zip(&self.alphas)
                .filter_map(|(row, &alpha)| row.map(|tuple| (tuple.estimate, 0.0, alpha))),
        )
    }
    pub(crate) fn text_occurrences(&self) -> impl Iterator<Item = (usize, &str, bool)> {
        self.estimates
            .iter()
            .enumerate()
            .filter_map(|(index, estimate)| {
                if estimate.is_none() {
                    Some((index, NOT_ESTIMABLE_TEXT, false))
                } else {
                    self.adjacent.get(index).and_then(Option::as_ref).map(
                        |(source, significance)| (index, source.as_str(), significance.is_some()),
                    )
                }
            })
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.estimates
            .iter()
            .filter(|estimate| estimate.is_some())
            .count() as u128
    }

    fn unavailable_text(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        detail_indices: &[usize],
    ) -> Result<Option<ResolvedTextPlan>, Error> {
        let appearance =
            crate::text::TextAppearance::from(&theme.typography.annotations.estimate_detail)
                .layout(theme.text_layouts.estimate.as_ref());
        if !self
            .estimates
            .iter()
            .enumerate()
            .any(|(index, row)| row.is_none() && appearance.includes(index, detail_indices))
        {
            return Ok(None);
        }
        Ok(Some(theme.measure_appearance_text(
            NOT_ESTIMABLE_TEXT,
            appearance,
            PhysicalTextAlignment::Center,
            "estimate unavailable category intrinsic",
        )?))
    }

    pub(crate) fn preferred_unavailable_width(
        &self,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        let indices = crate::data::source::collect_source(
            self.text_occurrences()
                .filter(|(_, _, significance)| !*significance)
                .map(|(index, _, _)| Ok(index)),
        )?;
        let Some(text) = self.unavailable_text(theme, &indices)? else {
            return Ok(0.);
        };
        if !requires_unavailable_clearance(&text) {
            return Ok(0.);
        }
        let spacing = theme
            .annotations
            .get_estimates()
            .lengths(theme.typography.annotations.estimate_detail.get_font_size())?;
        let width = text.occupied_size().0;
        let range = registered.axes.ranges()[0];
        if self
            .reference
            .is_some_and(|value| (range.0..=range.1).contains(&value))
        {
            let guide_ink = crate::render::geometry::line_ink_width(&estimate_reference_style(
                registered.source,
                theme,
            ))?;
            if guide_ink > 0. {
                // A natural preference gives either actual side sufficient
                // room, even when automatic ticks move the reference during
                // feedback. Fixed-size assignments still use the exact side fit.
                return spacing
                    .panel_inset
                    .horizontal()
                    .add_pixels(2. * width + guide_ink)?
                    .add_length(&spacing.guide_clearance.times(2))
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil);
            }
        }
        spacing.panel_inset.width_with_content(width)
    }

    /// The category axis retains unavailable rows but does not fabricate a
    /// numeric estimate or painted interval for any such slot.
    #[expect(
        clippy::too_many_lines,
        reason = "scientific ink and eligible adjacent/status roles jointly determine the native row minimum"
    )]
    pub(crate) fn mark_intrinsic(
        &self,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        labels: &[String],
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        let chart = registered.source;
        if labels.len() < self.estimates.len() {
            return Err(Error::Render(
                "estimate categories and prepared rows differ".into(),
            ));
        }

        let available = self.estimates.iter().any(Option::is_some);
        let mut numeric = 0.0_f64;
        let mut pitch = 1.0_f64 / 1024.0;
        if available {
            let (width, height) = self
                .point_ink(chart, theme)?
                .map_or((0.0, 0.0), crate::alpha::marks::PointInk::dimensions);
            numeric = numeric.max(width);
            pitch = pitch.max(height);
        }
        let stroke = self.interval_ink(theme)?;
        numeric = numeric.max(stroke);
        pitch = pitch.max(stroke);
        if chart.kind() == crate::plots::PlotKind::PointInterval && stroke > 0.0 {
            pitch = pitch.max(
                2.0 * f64::from(
                    theme
                        .marks
                        .get_extents()
                        .get_point_interval_cap_half_height(),
                ) + stroke,
            );
        }
        let detail_indices = crate::data::source::collect_source(
            self.text_occurrences()
                .filter(|(_, _, significance)| !*significance)
                .map(|(index, _, _)| Ok(index)),
        )?;
        let mut unavailable_width = 0.;
        if let Some(text) = self.unavailable_text(theme, &detail_indices)? {
            pitch = pitch.max(text.occupied_size().1);
            if requires_unavailable_clearance(&text) {
                unavailable_width = theme
                    .annotations
                    .get_estimates()
                    .lengths(theme.typography.annotations.estimate_detail.get_font_size())?
                    .panel_inset
                    .width_with_content(text.occupied_size().0)?;
            }
        }
        if !self.adjacent.is_empty() && self.adjacent.len() != self.estimates.len() {
            return Err(Error::Render(
                "estimate adjacent labels and rows differ".into(),
            ));
        }

        let significance =
            theme.effective_significance(chart.significance_mark_style_override())?;
        let significance_indices = crate::data::source::collect_source(
            self.text_occurrences()
                .filter(|(_, _, significance)| *significance)
                .map(|(index, _, _)| Ok(index)),
        )?;
        for (index, adjacent) in self
            .adjacent
            .iter()
            .enumerate()
            .filter_map(|(index, adjacent)| Some((index, adjacent.as_ref()?)))
        {
            let appearance = if adjacent.1.is_some() {
                &significance.label
            } else {
                &theme.typography.annotations.estimate_detail
            };
            let selected = crate::text::TextAppearance {
                theme: appearance,
                exact_override: adjacent.1.is_some()
                    && chart.significance_mark_style_override().is_some(),
                layout: if adjacent.1.is_some() {
                    theme.text_layouts.significance.as_ref()
                } else {
                    theme.text_layouts.estimate.as_ref()
                },
            };
            if !selected.includes(
                index,
                if adjacent.1.is_some() {
                    &significance_indices
                } else {
                    &detail_indices
                },
            ) {
                continue;
            }
            pitch = pitch.max(
                theme
                    .measure_appearance_text(
                        &adjacent.0,
                        selected,
                        PhysicalTextAlignment::Start,
                        "estimate adjacent category height",
                    )?
                    .occupied_size()
                    .1,
            );
        }
        let count = u32::try_from(labels.len()).map_err(|_| {
            Error::Render("estimate category count exceeds coordinate range".into())
        })?;
        let height = pitch * f64::from(count);
        if !height.is_finite() {
            return Err(Error::Render(
                "estimate category hard span overflowed".into(),
            ));
        }
        Ok((
            unavailable_width.max(if registered.raw_windows()[0].is_none() {
                numeric
            } else {
                0.0
            }),
            height,
        ))
    }

    #[expect(
        clippy::type_complexity,
        reason = "the original optional seed and raw categories move directly to the registration without a second retained record"
    )]
    pub(crate) fn new<'a>(
        chart: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        annotations: impl IntoIterator<Item = &'a crate::significance::SignificanceAnnotation>,
        numeric: crate::numeric::source::NumericBinding<'_>,
    ) -> Result<(Self, Option<(f64, f64)>, Vec<String>), Error> {
        data.validate_row_source()?;
        if chart.kind() != crate::plots::PlotKind::PointInterval {
            return prepare_model(chart, data, annotations, numeric)
                .map_err(crate::layout::fit::PlanError::into_error);
        }
        let mut rows = crate::plots::point_interval::prepare(chart, data)?;
        let mut all_levels = chart
            .interval_bands()
            .map(crate::data::IntervalBands::level_values)
            .transpose()?
            .unwrap_or_default();
        crate::data::source::sort_source_by(&mut all_levels, |a, b| b.total_cmp(a))?;
        let plan = chart.arm_plan()?;
        let row_range = |rows: &[crate::plots::point_interval::PointIntervalRow]| {
            let mut range = estimate_data_range(rows.iter().map(|row| &row.estimate));
            for row in rows {
                for lv in &row.levels {
                    range = Some(range.map_or((lv.lower, lv.upper), |(lo, hi)| {
                        (lo.min(lv.lower), hi.max(lv.upper))
                    }));
                }
            }
            range
        };
        let full = row_range(&rows);
        for row in &mut rows {
            if let Some(tuple) = &mut row.estimate {
                if let Some(bounds) = tuple.lower.zip(tuple.upper) {
                    if !plan.shows(row.alpha.slot, tuple.estimate, bounds) {
                        tuple.hide_arm();
                    }
                }
            }
        }
        let range = if plan.drawn_domain {
            row_range(&rows)
        } else {
            full
        };
        let axis = data.primary_input(0);
        let range = match (axis.window.map(crate::layout::RawWindow::pair), range) {
            (Some(limits), _) => Some(limits),
            (_, Some(range)) if axis.spec.scale.is_nonlinear() => {
                Some(axis.physical_range(range, "x-axis")?)
            }
            (_, Some(range)) => Some(crate::plots::point_interval::point_interval_display_range(
                range,
            )?),
            _ => None,
        };
        let mut labels = Vec::new();
        let mut estimates = Vec::new();
        let mut level_intervals = Vec::new();
        let mut alphas = Vec::new();
        let mut line_alphas = Vec::new();
        crate::data::source::reserve_source(&mut labels, rows.len())?;
        crate::data::source::reserve_source(&mut estimates, rows.len())?;
        crate::data::source::reserve_source(&mut level_intervals, rows.len())?;
        crate::data::source::reserve_source(&mut alphas, rows.len())?;
        crate::data::source::reserve_source(&mut line_alphas, rows.len())?;
        for row in rows {
            labels.push(row.label);
            estimates.push(row.estimate);
            level_intervals.push(row.levels);
            alphas.push(row.alpha);
            line_alphas.push(row.line_alpha);
        }
        Ok((
            Self {
                estimates,
                level_intervals,
                all_levels,
                alphas,
                line_alphas,
                adjacent: Vec::new(),
                reference: chart.zero_line_visible().then_some(0.0),
                value_presentation: None,
            },
            range,
            labels,
        ))
    }
}

pub(crate) fn x_range(
    kind: crate::plots::PlotKind,
    seed: Option<(f64, f64)>,
) -> Result<(f64, f64), Error> {
    seed.ok_or_else(|| {
        Error::Data(
            format!(
                "{}: all rows are not_estimable; set explicit x-axis limits",
                family(kind)
            )
            .into(),
        )
    })
}

pub(crate) const NOT_ESTIMABLE_TEXT: &str = "Not estimable";

const fn family(kind: crate::plots::PlotKind) -> &'static str {
    match kind {
        crate::plots::PlotKind::PointInterval => "point_interval",
        crate::plots::PlotKind::Forest => "forest",
        _ => "coefficient",
    }
}

struct AdjacentTextPlan {
    plan: ResolvedTextPlan,
    position: Point2D,
    anchor: TextAnchor,
    significance: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
enum EstimateLabel {
    Status,
    Value,
    Significance(usize),
}

#[derive(Debug)]
struct LevelIntervalMark {
    level: f64,
    line: [Point2D; 2],
    style: LineStyle,
    members: Option<std::sync::Arc<crate::data::SourceMembers>>,
}

#[derive(Debug)]
struct EstimateRowPayload {
    row_slot: usize,
    row_id: Option<usize>,
    interval: Option<[Point2D; 2]>,
    level_intervals: Vec<LevelIntervalMark>,
    caps: [Option<[Point2D; 2]>; 2],
    point: Option<Point2D>,
    point_style: crate::render::backend::PointStyle,
    interval_style: LineStyle,
    text: Option<crate::render::backend::PlacedText>,
    text_role: EstimateLabel,
}

#[derive(Debug)]
pub(crate) struct EstimatePayload {
    clip: crate::layout::PixelRect,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
    reference: Option<[Point2D; 2]>,
    reference_style: LineStyle,
    rows: Vec<EstimateRowPayload>,
}

impl EstimatePayload {
    fn scientific_ink(&self) -> Result<Option<crate::render::geometry::GeometryBox>, Error> {
        let mut full = crate::render::geometry::GeometrySnapshot::new();
        for row in &self.rows {
            if let Some(line) = &row.interval {
                full.line(line, &row.interval_style, None)?;
            }
            for mark in &row.level_intervals {
                full.line(&mark.line, &mark.style, None)?;
            }
            for cap in row.caps.iter().flatten() {
                full.line(cap, &row.interval_style, None)?;
            }
            if let Some(point) = &row.point {
                full.scatter_with_clip(std::slice::from_ref(point), &row.point_style, None)?;
            }
        }
        Ok(full
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union))
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::ElementRole;
        with_clip(backend, self.clip, |backend| {
            if let Some(line) = &self.reference {
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::ReferenceLine),
                    |b| b.draw_line(line, &self.reference_style),
                )?;
            }
            for row in &self.rows {
                if let Some(line) = &row.interval {
                    with_mark_tag(
                        backend,
                        &PrimaryMarkTag::role(ElementRole::ErrorBar)
                            .with_row(row.row_slot, row.row_id),
                        |b| b.draw_line(line, &row.interval_style),
                    )?;
                }
                for mark in &row.level_intervals {
                    let mk =
                        crate::elements::MemberKey::level(crate::data::RawKey::Float(mark.level))?;
                    let mut tag = PrimaryMarkTag::role(ElementRole::ErrorBar)
                        .with_row(row.row_slot, row.row_id)
                        .with_member(mk);
                    if let Some(m) = &mark.members {
                        tag = tag.with_source_members(std::sync::Arc::clone(m));
                    }
                    with_mark_tag(backend, &tag, |b| b.draw_line(&mark.line, &mark.style))?;
                }
                for cap in row.caps.iter().flatten() {
                    with_mark_tag(
                        backend,
                        &PrimaryMarkTag::role(ElementRole::ErrorCap)
                            .with_row(row.row_slot, row.row_id),
                        |b| b.draw_line(cap, &row.interval_style),
                    )?;
                }
                if let Some(point) = &row.point {
                    with_mark_tag(
                        backend,
                        &PrimaryMarkTag::role(ElementRole::Point)
                            .with_row(row.row_slot, row.row_id),
                        |b| b.draw_scatter(std::slice::from_ref(point), &row.point_style),
                    )?;
                }
                if let Some(text) = &row.text {
                    let tag = match row.text_role {
                        EstimateLabel::Value => PrimaryMarkTag::role(ElementRole::DataLabel),
                        EstimateLabel::Status => PrimaryMarkTag::role(ElementRole::StatusLabel),
                        EstimateLabel::Significance(index) => {
                            PrimaryMarkTag::role(ElementRole::Significance)
                                .with_member(crate::elements::MemberKey::index([index])?)
                        }
                    };
                    tag.with_row(row.row_slot, row.row_id)
                        .draw_label(backend, text)?;
                }
            }
            Ok(())
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EstimateTuple {
    pub(crate) estimate: f64,
    pub(crate) lower: Option<f64>,
    pub(crate) upper: Option<f64>,
    /// Preserve raw bound distinction through correctly rounded scale transforms.
    pub(crate) nonzero_interval: bool,
}

impl EstimateTuple {
    // Only the drawing view is pruned. Scientific results use the original
    // columns and source slots, including unavailable rows.
    fn hide_arm(&mut self) {
        self.lower = None;
        self.upper = None;
        self.nonzero_interval = false;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one aligned estimate validation pass over the complete original slots"
)]
pub(crate) fn prepare_estimate_tuples(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    family: &str,
    require_intervals: bool,
) -> Result<Vec<Option<EstimateTuple>>, Error> {
    use crate::data::source::collect_source;
    let estimate_col = chart
        .x_col()
        .ok_or_else(|| Error::Data(format!("{family}: estimate column not set").into()))?;
    let interval_cols = match chart.interval_bound_cols() {
        Some(columns) => Some(columns),
        None if require_intervals => {
            return Err(Error::Data(
                format!("{family}: complete interval columns are required").into(),
            ))
        }
        None => None,
    };
    let Some(statuses) = data.estimate_statuses()? else {
        let estimates = crate::data::strict_finite_f64(data, estimate_col, family)?;
        let intervals = interval_cols
            .map(|(lower_col, upper_col)| {
                Ok::<_, Error>((
                    crate::data::strict_finite_f64(data, lower_col, family)?,
                    crate::data::strict_finite_f64(data, upper_col, family)?,
                ))
            })
            .transpose()?;
        if intervals.as_ref().is_some_and(|(lower, upper)| {
            lower.len() != estimates.len() || upper.len() != estimates.len()
        }) {
            return Err(Error::Data(
                format!("{family}: estimate and interval columns must have equal lengths").into(),
            ));
        }
        return collect_source(estimates.into_iter().enumerate().map(|(index, estimate)| {
            let (lower, upper) = intervals.as_ref().map_or((None, None), |(lower, upper)| {
                (lower.get(index).copied(), upper.get(index).copied())
            });
            Ok(Some(EstimateTuple {
                estimate,
                lower,
                upper,
                nonzero_interval: lower.zip(upper).is_some_and(|(lower, upper)| lower < upper),
            }))
        }));
    };

    let estimates = crate::data::nullable_finite_f64(data, estimate_col, family)?;
    let intervals = interval_cols
        .map(|(lower_col, upper_col)| {
            Ok::<_, Error>((
                crate::data::nullable_finite_f64(data, lower_col, family)?,
                crate::data::nullable_finite_f64(data, upper_col, family)?,
            ))
        })
        .transpose()?;
    if statuses.len() != estimates.len()
        || intervals.as_ref().is_some_and(|(lower, upper)| {
            lower.len() != estimates.len() || upper.len() != estimates.len()
        })
    {
        return Err(Error::Data(
            format!("{family}: status, estimate, and interval columns must have equal lengths")
                .into(),
        ));
    }

    collect_source(statuses
        .into_iter()
        .enumerate()
        .map(|(index, status)| {

            let estimate = estimates[index];
            let (lower, upper) = intervals.as_ref().map_or((None, None), |(lower, upper)| {
                (lower[index], upper[index])
            });
            match status {
                EstimateStatus::Estimated => {
                    let Some(estimate) = estimate else {
                        return Err(Error::Data(format!(
                            "{family}: EstimateStatus::Estimated requires a complete non-null finite estimate tuple at source row {}",
                            data.source_row(index)
                        ).into()));
                    };
                    if interval_cols.is_some() && (lower.is_none() || upper.is_none()) {
                        return Err(Error::Data(format!(
                            "{family}: EstimateStatus::Estimated requires a complete non-null finite estimate tuple at source row {}",
                            data.source_row(index)
                        ).into()));
                    }
                    Ok(Some(EstimateTuple {
                        estimate,
                        lower,
                        upper,
                        nonzero_interval: lower.zip(upper).is_some_and(|(lower, upper)| lower < upper),
                    }))
                }
                EstimateStatus::NotEstimable
                    if estimate.is_none() && lower.is_none() && upper.is_none() =>
                {
                    Ok(None)
                }
                EstimateStatus::NotEstimable => Err(Error::Data(format!(
                    "{family}: EstimateStatus::NotEstimable requires the complete estimate tuple to be null at source row {}",
                    data.source_row(index)
                ).into())),
            }
        }))
}

pub(crate) fn estimate_data_range<'a>(
    estimates: impl IntoIterator<Item = &'a Option<EstimateTuple>>,
) -> Option<(f64, f64)> {
    estimates
        .into_iter()
        .filter_map(|estimate| {
            estimate.map(|tuple| {
                tuple
                    .lower
                    .zip(tuple.upper)
                    .map_or((tuple.estimate, tuple.estimate), |(lower, upper)| {
                        (lower, upper)
                    })
            })
        })
        .fold(None, |range, (lower, upper)| {
            Some(
                range.map_or((lower, upper), |(minimum, maximum): (f64, f64)| {
                    (minimum.min(lower), maximum.max(upper))
                }),
            )
        })
}

fn requires_unavailable_clearance(plan: &ResolvedTextPlan) -> bool {
    !plan.lines.is_empty()
        && !plan.request.as_ref().is_some_and(|request| {
            request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
                || request
                    .instructions()
                    .overflow
                    .as_ref()
                    .is_some_and(|overflow| overflow.failure != crate::text::TextFailure::Error)
        })
}

fn estimate_reference_style(
    chart: &PlotDescription,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> LineStyle {
    let references = theme.marks.get_strokes().get_references();
    if chart.kind() == crate::plots::PlotKind::PointInterval {
        references.get_point_interval_reference().backend_style()
    } else {
        references.get_estimate_reference().backend_style()
    }
}

fn plan_not_estimable(
    theme: &crate::text::TextRequestContext<'_, '_>,
    appearance: &crate::theme::TextTheme,
    layout: &Layout,
    vertical_guide_x: Option<f64>,
    reference_style: &LineStyle,
    scope: &crate::layout::fit::FitScope,
    occurrence: (usize, &[usize]),
) -> Result<(ResolvedTextPlan, f64), crate::layout::fit::PlanError> {
    let text_plan =
        crate::layout::fit::measured(crate::layout::text::request::measure_occurrence(
            theme,
            NOT_ESTIMABLE_TEXT,
            crate::text::TextAppearance::from(appearance)
                .layout(theme.text_layouts.estimate.as_ref()),
            i64::MAX,
            PhysicalTextAlignment::Center,
            "not estimable status",
            scope,
            occurrence,
        ))?;
    if !requires_unavailable_clearance(&text_plan) {
        return Ok((
            text_plan,
            f64::midpoint(
                layout.projection.panel_box().x0,
                layout.projection.panel_box().x1,
            ),
        ));
    }
    let x = not_estimable_text_x(
        layout.projection.panel_box(),
        text_plan.occupied_size().0,
        vertical_guide_x,
        &theme
            .annotations
            .get_estimates()
            .lengths(appearance.get_font_size())?,
        if vertical_guide_x.is_some() {
            crate::render::geometry::line_ink_width(reference_style)?
        } else {
            0.0
        },
        scope,
    )?;
    Ok((text_plan, x))
}

fn not_estimable_text_x(
    panel: crate::layout::PixelRect,
    text_width: f64,
    vertical_guide_x: Option<f64>,
    spacing: &crate::theme::annotation::EstimateAnnotationLengths,
    guide_ink: f64,
    scope: &crate::layout::fit::FitScope,
) -> Result<f64, crate::layout::fit::PlanError> {
    use crate::layout::kernel::SpatialRounding;
    let left_edge = spacing.panel_inset.left.after_pixels(panel.x0)?;
    let right_edge = spacing.panel_inset.right.before_pixels(panel.x1)?;
    let required = spacing
        .panel_inset
        .horizontal()
        .add_pixels(text_width)?
        .pixels_rounded(SpatialRounding::Ceil)?;
    if required > panel.width() {
        return Err(scope.failure(crate::layout::fit::FitKind::Text, format!(
            "Not estimable row text requires {text_width:.1}px but the chart panel provides {:.1}px after padding; increase chart width",
            (right_edge - left_edge).max(0.0)
        )).into());
    }
    let Some(guide_x) = vertical_guide_x.filter(|_| guide_ink > 0.0) else {
        return Ok(f64::midpoint(left_edge, right_edge));
    };
    let clearance = spacing.guide_clearance.add_pixels(guide_ink / 2.0)?;
    let left_right = clearance.before_pixels(guide_x)?;
    let right_left = clearance.after_pixels(guide_x)?;
    let left_width = left_right - left_edge;
    let right_width = right_edge - right_left;
    let left_fits = left_width >= text_width;
    let right_fits = right_width >= text_width;
    match (left_fits, right_fits) {
        (true, true) if right_width > left_width => Ok(f64::midpoint(right_left, right_edge)),
        (true, _) => Ok(f64::midpoint(left_edge, left_right)),
        (false, true) => Ok(f64::midpoint(right_left, right_edge)),
        (false, false) => Err(scope.failure(crate::layout::fit::FitKind::OverlayCollision,
            "Not estimable row text does not fit on either side of the vertical reference or zero line; increase chart width or move the line with exact explicit limits"
        ).into()),
    }
}

pub(crate) fn axis_categories(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    family: &str,
) -> Result<Vec<String>, Error> {
    let column = chart
        .y_col()
        .ok_or_else(|| Error::Data(format!("{family}: term/label column not set").into()))?;
    let labels = crate::data::strict_strings(data, column, family)?;
    for (index, label) in labels.iter().enumerate() {
        if labels[..index].contains(label) {
            return Err(Error::Data(
                format!("{family}: term/label values must be unique").into(),
            ));
        }
    }
    Ok(labels)
}

fn model_values(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    family: &str,
    require_intervals: bool,
) -> Result<(Vec<String>, Vec<Option<EstimateTuple>>), Error> {
    let labels = axis_categories(chart, data, family)?;
    let estimates = prepare_estimate_tuples(chart, data, family, require_intervals)?;
    if labels.is_empty() || labels.len() != estimates.len() {
        return Err(Error::Data(
            format!(
                "{family}: label, estimate, and interval columns must have equal non-zero lengths"
            )
            .into(),
        ));
    }
    for (index, estimate) in estimates.iter().enumerate() {
        if estimate.is_some_and(|tuple| {
            tuple
                .lower
                .zip(tuple.upper)
                .is_some_and(|(lower, upper)| lower > tuple.estimate || tuple.estimate > upper)
        }) {
            let source_row = data.source_row(index);
            return Err(Error::Data(
                format!(
                    "{family}: source row {source_row} must satisfy lower <= estimate <= upper"
                )
                .into(),
            ));
        }
    }
    Ok((labels, estimates))
}

#[expect(
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "model semantics validate tuples, attached labels, and transformed domains before fonts"
)]
fn prepare_model<'a>(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    annotations: impl IntoIterator<Item = &'a crate::significance::SignificanceAnnotation>,
    numeric: crate::numeric::source::NumericBinding<'_>,
) -> Result<(PreparedEstimate, Option<(f64, f64)>, Vec<String>), crate::layout::fit::PlanError> {
    let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
    let alphas = crate::data::source::collect_source(
        (0..data.height()).map(|row| ObservationAlpha::resolve(data, &alpha, row)),
    )?;
    let line_alpha = chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;
    let line_alphas = crate::data::source::collect_source(
        (0..data.height()).map(|row| ObservationAlpha::resolve(data, &line_alpha, row)),
    )?;
    let require_intervals = chart.kind() == crate::plots::PlotKind::Forest;
    let family = if require_intervals {
        "forest"
    } else {
        "coefficient"
    };
    let reference = if require_intervals {
        chart.forest_reference_value()
    } else {
        chart.coefficient_reference_line_value().unwrap_or(0.0)
    };
    if chart.hue_col().is_some() || chart.color_col().is_some() {
        return Err(Error::Data(
            format!("{family}: hue and continuous color channels are not supported").into(),
        )
        .into());
    }
    let (labels, estimates) = model_values(chart, data, family, require_intervals)?;
    let has_intervals = chart.interval_bound_cols().is_some();
    if chart.estimate_labels_spec() && has_intervals {
        return Err(Error::Data(format!(
            "{family}: numeric estimate labels are supported only for point-only displays without intervals"
        ).into()).into());
    }
    let mut coefficient_significance =
        crate::data::source::collect_source((0..labels.len()).map(|_| Ok(None)))?;
    let category_keys = crate::significance::category_keys(chart, false, &labels)?;
    for (slot, annotation) in annotations.into_iter().enumerate() {
        let Some(target) = annotation.at_target() else {
            return Err(Error::Data(
                "coefficient: only attached significance annotations are supported".into(),
            )
            .into());
        };
        if target.get_series().is_some() {
            return Err(Error::Data(
                "coefficient: series-qualified significance targets are not supported".into(),
            )
            .into());
        }
        let index = category_keys
            .iter()
            .position(|label| label == target.get_category())
            .ok_or_else(|| {
                Error::Data(
                    format!(
                    "coefficient significance references unknown term {:?}; available terms: {}",
                    target.get_category(),
                    labels.join(", ")
                )
                    .into(),
                )
            })?;
        if coefficient_significance[index].is_some() {
            return Err(Error::Data(
                format!(
                    "coefficient significance target {:?} is annotated more than once",
                    target.get_category()
                )
                .into(),
            )
            .into());
        }
        coefficient_significance[index] = Some((
            crate::data::source::copy_source_string(annotation.mark().glyph()?)?,
            Some(slot),
        ));
    }
    if !reference.is_finite() {
        return Err(Error::Data(
            format!("{family}: reference value must be finite, got {reference}").into(),
        )
        .into());
    }
    for (index, estimate) in estimates.iter().enumerate() {
        if estimate.is_none() && coefficient_significance[index].is_some() {
            return Err(Error::Data(
                format!(
                    "coefficient: not_estimable source row {} cannot carry a significance mark",
                    data.source_row(index)
                )
                .into(),
            )
            .into());
        }
    }
    let scale = chart.axis_scale_spec();
    let transform = |value: f64| -> Result<f64, Error> {
        match &scale {
            AxisScale::Log10 if require_intervals && value > 0.0 => crate::numeric::log10(value),
            AxisScale::Log10 if require_intervals => Err(Error::Data(format!(
                "{family}: logarithmic scale requires strictly positive estimates, bounds, and reference values"
            ).into())),
            _ => {
                let _ = scale.forward(value)?;
                Ok(value)
            }
        }
    };
    let mut transformed_estimates =
        crate::data::source::collect_source(estimates.iter().map(|estimate| {
            estimate
                .map(|tuple| {
                    Ok::<_, Error>(EstimateTuple {
                        estimate: transform(tuple.estimate)?,
                        lower: tuple.lower.map(transform).transpose()?,
                        upper: tuple.upper.map(transform).transpose()?,
                        nonzero_interval: tuple.nonzero_interval,
                    })
                })
                .transpose()
        }))?;
    let transformed_reference = transform(reference)?;
    let plan = chart.arm_plan()?;
    let full = estimate_data_range(&transformed_estimates);
    for ((source, view), alpha) in estimates
        .iter()
        .zip(&mut transformed_estimates)
        .zip(&alphas)
    {
        if let (Some(source), Some(view)) = (source, view) {
            if let Some(bounds) = source.lower.zip(source.upper) {
                if !plan.shows(alpha.slot, source.estimate, bounds) {
                    view.hide_arm();
                }
            }
        }
    }
    let selected_range = if plan.drawn_domain {
        estimate_data_range(&transformed_estimates)
    } else {
        full
    };

    let range = if let Some((lower, upper)) = data
        .primary_input(0)
        .window
        .map(crate::layout::RawWindow::pair)
    {
        let limits = (transform(lower)?, transform(upper)?);
        if limits.0 >= limits.1 {
            return Err(Error::Data(format!("{family}: logarithmic x-axis limits must remain distinguishable after transformation").into()).into());
        }
        Some(limits)
    } else {
        selected_range
            .map(|(lower, upper)| {
                let extent = (
                    lower.min(transformed_reference),
                    upper.max(transformed_reference),
                );
                if require_intervals && scale.is_log10() {
                    // Only the forest log10 layout stores exponents.
                    crate::layout::continuous_auto_range(extent, None)
                } else {
                    data.primary_input(0).physical_range(extent, "x-axis")
                }
            })
            .transpose()?
    };
    let value_presentation = if chart.estimate_labels_spec() {
        numeric.check_data(data)?;
        let values = crate::numeric::source::collect_values(
            estimates.iter().flatten().count(),
            estimates
                .iter()
                .zip(&labels)
                .filter_map(|(estimate, label)| estimate.as_ref().map(|estimate| (estimate, label)))
                .map(|(estimate, label)| {
                    Ok(crate::numeric::context::ContextValue {
                        operand: crate::numeric::operand::Operand::number(estimate.estimate, false),
                        identity: crate::numeric::context::Identity::Estimate(
                            crate::data::source::copy_source_string(label)?,
                        ),
                    })
                }),
        )?;
        let info = numeric.context(
            crate::formatting::NumericRole::CoefficientLabels,
            crate::formatting::NumericPurpose::ActualSet,
            values,
            None,
        )?;
        Some(crate::numeric::set::NumericPresentation::annotations(
            chart.estimate_label_format_spec(),
            numeric,
            info,
        )?)
    } else {
        None
    };
    let mut selected = value_presentation
        .as_ref()
        .map(|presentation| presentation.set.labels.iter());
    let adjacent =
        crate::data::source::collect_source(estimates.iter().zip(coefficient_significance).map(
            |(estimate, mark)| {
                if estimate.is_some() && value_presentation.is_some() {
                    let label = selected.as_mut().and_then(Iterator::next).ok_or_else(|| {
                        Error::Render("prepared estimate numeric source missing".into())
                    })?;
                    Ok(Some((
                        crate::data::source::copy_source_string(label)?,
                        None,
                    )))
                } else {
                    Ok(mark)
                }
            },
        ))?;
    Ok((
        PreparedEstimate {
            estimates: transformed_estimates,
            level_intervals: Vec::new(),
            all_levels: Vec::new(),
            alphas,
            line_alphas,
            adjacent,
            reference: Some(transformed_reference),
            value_presentation,
        },
        range,
        labels,
    ))
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Estimate { marks, .. } => Some(marks),
        _ => None,
    })
    .ok_or_else(|| Error::Render("estimate measurement requires root-prepared semantics".into()))?;

    project(chart, prepared, layout, context, request)
}

#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "project rows and their selected text in scientific order before capture"
)]
fn project(
    chart: &PlotDescription,
    prepared: &PreparedEstimate,
    layout: &Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    let labels = &context
        .registered
        .axes
        .groups(1)
        .expect("prepared Estimate categories")
        .raw;
    let estimates = &prepared.estimates;
    let family = family(chart.kind());
    let point_interval = chart.kind() == crate::plots::PlotKind::PointInterval;
    let row_count = labels.len() as f64;
    let x_range = layout.projection.x_range();
    let reference_line_x = prepared
        .reference
        .filter(|value| *value >= x_range.0 && *value <= x_range.1)
        .map(|value| layout.projection.project(value, 0.0).0);
    let significance = theme.effective_significance(chart.significance_mark_style_override())?;
    let reference_style = estimate_reference_style(chart, theme);
    let detail_role = &theme.typography.annotations.estimate_detail;
    let detail_label = crate::theme::TextTheme::new(
        crate::data::source::copy_font_stack(detail_role.get_stack())?,
        detail_role.get_color(),
        detail_role.get_font_size(),
        detail_role.get_weight(),
        detail_role.get_line_height(),
    )?;

    let detail_indices = crate::data::source::collect_source(
        prepared
            .text_occurrences()
            .filter(|(_, _, significance)| !*significance)
            .map(|(index, _, _)| Ok(index)),
    )?;
    let significance_indices = crate::data::source::collect_source(
        prepared
            .text_occurrences()
            .filter(|(_, _, significance)| *significance)
            .map(|(index, _, _)| Ok(index)),
    )?;
    let raw_windows = context.registered.raw_windows();
    let adjacent_label_plans = crate::layout::fit::collect( "estimate adjacent labels", (0..estimates.len().min(labels.len()))
        .map(|index| {
            let Some(tuple) = estimates[index] else {
                return Ok(None);
            };
            let Some((source, annotation)) = prepared.adjacent.get(index).and_then(Option::as_ref) else {
                return Ok(None);
            };
            let is_significance = annotation.is_some();
            let scope = context.fit_scope().child(if is_significance { crate::layout::AddressRole::Annotation } else { crate::layout::AddressRole::CategoricalValueLabel }, index)?;
            let (x, y) = layout
                .projection
                .project(tuple.estimate, row_count - index as f64 - 0.5);
            let (appearance, gap, owner, exact_override) = if is_significance {
                (
                    &significance.label,
                    significance.gap_pixels()?,
                    "coefficient attached significance label",
                    significance.exact_override,
                )
            } else {
                (&detail_label, theme.annotations.get_estimates().get_numeric_label_gap()
                    .product(crate::theme::LocalMetric::css_pixels(detail_label.get_font_size())?)
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?,
                    "coefficient estimate label", false)
            };
            let panel = layout.projection.panel_box();
            let (position, anchor, plan) = {
                let measure = |alignment| {
                    crate::layout::fit::measured(crate::layout::text::request::measure_occurrence(theme,source,crate::text::TextAppearance {theme:appearance,exact_override,layout:if is_significance {theme.text_layouts.significance.as_ref()} else {theme.text_layouts.estimate.as_ref()}},i64::MAX,alignment,owner,&scope,(index,if is_significance {&significance_indices} else {&detail_indices})))
                };
                let start_plan = measure(PhysicalTextAlignment::Start)?;
                let width = start_plan.occupied_size().0;
                if x + gap + width <= panel.x1 {
                    (
                        Point2D::new((x + gap).round(), y.round()),
                        TextAnchor::Start,
                        start_plan,
                    )
                } else if x - gap - width >= panel.x0 {
                    let end_plan = measure(PhysicalTextAlignment::End)?;
                    (
                        Point2D::new((x - gap).round(), y.round()),
                        TextAnchor::End,
                        end_plan,
                    )
                } else if raw_windows[0].is_none() || start_plan.request.as_ref().and_then(|request|request.instructions().overflow.as_ref()).is_some_and(|overflow|overflow.failure!=crate::text::TextFailure::Error) {
                    // Keep the first legal anchor order. The selected required
                    // glyph requests numeric headroom from the root instead of
                    // failing a feasible automatic domain at this initial fit.
                    (
                        Point2D::new((x + gap).round(), y.round()),
                        TextAnchor::Start,
                        start_plan,
                    )
                } else {
                    let message = if is_significance {
                        format!(
                            "{family}: significance mark {source:?} does not fit beside its point; increase chart width or widen the x-axis range"
                        )
                    } else {
                        format!(
                            "{family}: formatted estimate label {source:?} does not fit beside its point; increase chart width, shorten the suffix, or reduce precision"
                        )
                    };
                    return Err(scope.failure(crate::layout::fit::FitKind::OverlayCollision, message).into());
                }
            };
            Ok(Some(AdjacentTextPlan {
                plan,
                position,
                anchor,
                significance: annotation.map(|i| context.registered.policy.significance_indices[i]),
            }))
        })
        )?;
    let reference = prepared
        .reference
        .filter(|_| !point_interval || reference_line_x.is_some())
        .map(|value| {
            let panel = layout.projection.panel_box();
            let (x, _) = layout.projection.project(value, 0.5);
            [Point2D::new(x, panel.y0), Point2D::new(x, panel.y1)]
        });
    let mut payload = EstimatePayload {
        clip: layout.projection.panel_box(),
        domain_expansions: [None; 2],
        reference,
        reference_style,
        rows: Vec::new(),
    };
    let point_style = chart.point_style(
        theme,
        crate::theme::AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?,
        theme.marks.get_points().get_radii().get_interval_estimate(),
    );
    crate::alpha::marks::require_aligned_points(estimates.len(), prepared.alphas.len())?;
    crate::alpha::marks::require_aligned_points(estimates.len(), prepared.line_alphas.len())?;
    crate::data::source::reserve_source(&mut payload.rows, estimates.len())?;
    let source_rows = chart.source_row_map();
    let mut deferred_annotation_text = Vec::new();
    let level_member_context = if point_interval {
        if let Some(bands) = chart.interval_bands() {
            let root_panel = crate::layout::PanelPath::root();
            let primary_owner = crate::elements::ElementRef::layer(
                &chart.identity,
                &crate::elements::AncestorChain::EMPTY,
                &chart.identity,
                &chart.identity,
                crate::elements::LayerSlot::Primary,
                &root_panel,
                &root_panel,
            );
            let primary_inputs = chart.primary_layer_data(&primary_owner.declaration());
            Some((primary_inputs, bands))
        } else {
            None
        }
    } else {
        None
    };
    let (x_lo_lim, x_hi_lim) = if x_range.0 <= x_range.1 {
        (x_range.0, x_range.1)
    } else {
        (x_range.1, x_range.0)
    };
    for (index, adjacent) in adjacent_label_plans.into_iter().enumerate() {
        let y = row_count - index as f64 - 0.5;
        let alpha = prepared.alphas[index];
        let row_id = source_rows.and_then(|sr| sr.get(alpha.slot));
        let mut row = EstimateRowPayload {
            row_slot: alpha.slot,
            row_id,
            interval: None,
            level_intervals: Vec::new(),
            caps: [None, None],
            point: None,
            point_style: alpha.point(point_style.clone()),
            interval_style: line_style(
                prepared.line_alphas[index].value,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_estimate_interval()
                    .backend_style(),
            ),
            text: None,
            text_role: EstimateLabel::Status,
        };
        if let Some(tuple) = estimates[index] {
            if let Some(levels) = prepared
                .level_intervals
                .get(index)
                .filter(|l| !l.is_empty())
            {
                let k = prepared.all_levels.len();
                for lv in levels {
                    let visible_lower = lv.lower.max(x_lo_lim);
                    let visible_upper = lv.upper.min(x_hi_lim);
                    if visible_lower <= visible_upper {
                        let (left, py) = layout.projection.project(visible_lower, y);
                        let (right, _) = layout.projection.project(visible_upper, y);
                        layout.projection.validate_span(
                            crate::layout::AxisSide::Bottom,
                            (visible_lower, visible_upper),
                            (left, right),
                            visible_lower < visible_upper,
                            "estimate interval",
                        )?;
                        let rank = prepared
                            .all_levels
                            .iter()
                            .position(|p| p.to_bits() == lv.level.to_bits())
                            .unwrap_or(0);
                        let factor = if k > 1 {
                            0.6 + 1.6 * (rank as f64) / ((k - 1) as f64)
                        } else {
                            1.0
                        };
                        let mut style = row.interval_style.clone();
                        #[expect(
                            clippy::cast_possible_truncation,
                            reason = "CSS pixel stroke width"
                        )]
                        {
                            style.width = (f64::from(style.width) * factor) as f32;
                        }
                        let members = if let Some((primary_inputs, bands)) = &level_member_context {
                            let obs_inputs: Vec<&crate::data::DataValue> = primary_inputs
                                .iter()
                                .filter(|v| {
                                    matches!(
                                        v.info().role(),
                                        Some(
                                            crate::data::DataRole::Category
                                                | crate::data::DataRole::FacetRow
                                                | crate::data::DataRole::FacetColumn
                                                | crate::data::DataRole::FacetWrap
                                        )
                                    )
                                })
                                .collect();
                            let intervals_dv = primary_inputs
                                .iter()
                                .find(|v| v.info().role() == Some(crate::data::DataRole::Intervals))
                                .ok_or_else(|| {
                                    Error::Render(
                                        "point_interval: missing DataRole::Intervals".into(),
                                    )
                                })?;
                            Some(std::sync::Arc::new(
                                crate::data::SourceMembers::for_interval_level(
                                    &obs_inputs,
                                    intervals_dv,
                                    bands,
                                    lv.level_index,
                                    &[alpha.slot],
                                )?,
                            ))
                        } else {
                            None
                        };
                        crate::data::source::reserve_source(&mut row.level_intervals, 1)?;
                        row.level_intervals.push(LevelIntervalMark {
                            level: lv.level,
                            line: [Point2D::new(left, py), Point2D::new(right, py)],
                            style,
                            members,
                        });
                    }
                }
            }
            if let Some((lower, upper)) = tuple.lower.zip(tuple.upper) {
                let (visible_lower, visible_upper) = if point_interval {
                    (lower.max(x_range.0), upper.min(x_range.1))
                } else {
                    (lower, upper)
                };
                if visible_lower <= visible_upper {
                    let (left, py) = layout.projection.project(visible_lower, y);
                    let (right, _) = layout.projection.project(visible_upper, y);
                    layout.projection.validate_span(
                        crate::layout::AxisSide::Bottom,
                        (visible_lower, visible_upper),
                        (left, right),
                        if point_interval {
                            visible_lower < visible_upper
                        } else {
                            tuple.nonzero_interval
                        },
                        "estimate interval",
                    )?;
                    row.interval = Some([Point2D::new(left, py), Point2D::new(right, py)]);
                }
                if point_interval {
                    for (index, bound) in [lower, upper].into_iter().enumerate() {
                        if bound >= x_range.0 && bound <= x_range.1 {
                            let (x, py) = layout.projection.project(bound, y);
                            let half = f64::from(
                                theme
                                    .marks
                                    .get_extents()
                                    .get_point_interval_cap_half_height(),
                            );
                            row.caps[index] =
                                Some([Point2D::new(x, py - half), Point2D::new(x, py + half)]);
                        }
                    }
                }
            }
            if !point_interval || (tuple.estimate >= x_range.0 && tuple.estimate <= x_range.1) {
                let (x, py) = layout.projection.project(tuple.estimate, y);
                row.point = Some(Point2D::new(x, py));
            }
            if let Some(adjacent) = adjacent {
                row.text_role = adjacent
                    .significance
                    .map_or(EstimateLabel::Value, EstimateLabel::Significance);
                if adjacent.significance.is_some() {
                    crate::data::source::reserve_source(&mut deferred_annotation_text, 1)?;
                    deferred_annotation_text.push(
                        crate::layout::DeferredAnnotationTextPlan::from_resolved(
                            adjacent.plan.clone(),
                        ),
                    );
                }
                row.text = Some(crate::render::backend::PlacedText::middle(
                    adjacent.plan,
                    adjacent.position,
                    adjacent.anchor,
                    0.0,
                )?);
            }
        } else {
            let (plan, x) = plan_not_estimable(
                theme,
                &detail_label,
                layout,
                reference_line_x,
                &payload.reference_style,
                &context
                    .fit_scope()
                    .child(crate::layout::AddressRole::CategoricalValueLabel, index)?,
                (index, &detail_indices),
            )?;
            let (_, py) = layout.projection.project(x_range.0, y);
            row.text = Some(crate::render::backend::PlacedText::middle(
                plan,
                Point2D::new(x.round(), py.round()),
                TextAnchor::Middle,
                0.0,
            )?);
        }
        payload.rows.push(row);
    }
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    for is_significance in [false, true] {
        let indices = crate::data::source::collect_source(
            prepared
                .text_occurrences()
                .filter(|(_, _, significance)| *significance == is_significance)
                .map(|(index, _, _)| Ok(index)),
        )?;
        let mut labels = crate::data::source::collect_source(indices.iter().map(|&index| {
            Ok(payload.rows[index]
                .text
                .as_ref()
                .expect("prepared text occurrence")
                .clone())
        }))?;
        crate::layout::text::font_fit::uniform_placed(theme, &mut labels, context.fit_scope())?;
        crate::layout::text::visibility::apply(
            &mut labels,
            &indices,
            clip,
            true,
            context.fit_scope(),
        )?;
        crate::layout::text::visibility::require_nonoverlap(&mut labels, context.fit_scope())?;
        for (&index, text) in indices.iter().zip(labels) {
            payload.rows[index].text = Some(text);
        }
    }
    let mut label_ink = crate::render::geometry::GeometrySnapshot::new();
    let mut label_source: Option<(f64, f64)> = None;

    for (index, row) in payload.rows.iter_mut().enumerate() {
        let Some(text) = &mut row.text else { continue };
        let bounds = crate::layout::text::placement::footprint(text.placement, &text.plan)?;
        let region = crate::layout::PixelRect::new(
            if raw_windows[0].is_some() || estimates[index].is_none() {
                clip.x0
            } else {
                clip.x0.min(bounds.x0)
            },
            if raw_windows[0].is_some() || estimates[index].is_none() {
                clip.x1
            } else {
                clip.x1.max(bounds.x1)
            },
            clip.y0,
            clip.y1,
        );
        text.plan = crate::layout::text::placement::contain(
            text.plan.clone(),
            text.placement,
            region,
            &context
                .fit_scope()
                .child(crate::layout::AddressRole::CategoricalValueLabel, index)?,
        )?;
        let mut ink = crate::render::geometry::GeometrySnapshot::new();
        ink.text(text.placement, &text.plan, None)?;
        if let Some(tuple) = estimates[index] {
            let source = label_source.get_or_insert((tuple.estimate, tuple.estimate));
            source.0 = source.0.min(tuple.estimate);
            source.1 = source.1.max(tuple.estimate);
            label_ink.append(&ink)?;
        }
    }
    if raw_windows[0].is_none() {
        if let (Some(numeric), Some(bounds)) = (
            label_source,
            label_ink
                .bounds()
                .iter()
                .copied()
                .reduce(crate::render::geometry::GeometryBox::union),
        ) {
            payload.domain_expansions = crate::layout::interior::automatic_absolute_ink_expansions(
                [numeric, (0.0, row_count)],
                &layout.projection,
                bounds,
                [true, false],
                context.fit_scope(),
            )?;
        }
        if let (Some(numeric), Some(bounds)) =
            (estimate_data_range(estimates), payload.scientific_ink()?)
        {
            let requests = crate::layout::interior::automatic_absolute_ink_expansions(
                [numeric, (0.0, row_count)],
                &layout.projection,
                bounds,
                [true, false],
                context.fit_scope(),
            )?;
            payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
                payload.domain_expansions,
                requests,
            );
        }
    }
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    if let Some(line) = &payload.reference {
        geometry.line(line, &payload.reference_style, Some(clip))?;
    }
    for row in &payload.rows {
        if let Some(line) = &row.interval {
            geometry.line(line, &row.interval_style, Some(clip))?;
        }
        for mark in &row.level_intervals {
            geometry.line(&mark.line, &mark.style, Some(clip))?;
        }
        for cap in row.caps.iter().flatten() {
            geometry.line(cap, &row.interval_style, Some(clip))?;
        }
        if let Some(point) = &row.point {
            geometry.scatter(std::slice::from_ref(point), &row.point_style, clip)?;
        }
        if let Some(text) = &row.text {
            geometry.text(text.placement, &text.plan, Some(clip))?;
        }
    }
    let mut result = MeasuredCoordinateMarks::new(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Estimate(payload),
            geometry,
        },
    )?);
    result.deferred_annotation_text = deferred_annotation_text;
    result
        .numeric_presentation
        .clone_from(&prepared.value_presentation);
    Ok(result)
}

pub(crate) fn log_tick_plan(
    range: (f64, f64),
    axis: crate::orchestrator::assignment::AssignedAxisRef<'_>,
    panel: crate::layout::PixelRect,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    numeric: crate::numeric::source::NumericBinding<'_>,
) -> Result<crate::layout::NumericTickPlan, crate::layout::fit::PlanError> {
    let projection = crate::layout::Projection::new(range, (0.0, 1.0), panel.as_tuple());
    let format = crate::numeric::source::AxisRequest::actual(
        numeric,
        axis,
        &projection,
        crate::layout::AxisSide::Bottom,
    )?;
    let raw = axis.base.raw_window().map(|window| window.pair());
    crate::layout::NumericTickPlan::measure_selected_source(
        range,
        axis.base
            .authored()
            .expect("coordinate authored intent")
            .generation
            .clone(),
        crate::layout::panel::TickCoordinates::Exponents { raw },
        &projection,
        crate::layout::AxisSide::Bottom,
        theme,
        format.as_ref(),
        scope,
        axis.automatic_tick_frame(theme.axes.get_frame()),
    )
}
