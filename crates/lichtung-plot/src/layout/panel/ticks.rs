//! Shared authored tick metrics for natural gutters, source trials and frozen cells.
use super::{cells, Axis, AxisSide, DisplayTick};
use crate::layout::{
    fit::{self, FitKind, FitScope, PlanError},
    PhysicalTextAlignment, ResolvedTextPlan,
};
use crate::theme::AxisLengths;
use crate::Error;

impl DisplayTick {
    /// Admission, intrinsic analysis and measurement retain original ordinals.
    pub(crate) fn visible_labels<'a>(
        labels: impl Iterator<Item = &'a crate::Text> + Clone,
        role: crate::text::TextAppearance<'_>,
    ) -> crate::Result<Vec<(usize, &'a crate::Text)>> {
        let eligible = crate::data::source::collect_source(
            labels
                .clone()
                .enumerate()
                .filter(|(_, t)| !t.empty_tick())
                .map(|(i, _)| Ok(i)),
        )?;
        crate::data::source::collect_source(
            labels
                .enumerate()
                .filter(|(i, t)| !t.empty_tick() && t.tick_visible(role, *i, &eligible))
                .map(Ok),
        )
    }

    pub(crate) fn category_labels<'a>(
        ticks: &'a [Self],
        selection: &crate::coordinates::CategoryLabelSelection,
        role: crate::text::TextAppearance<'_>,
    ) -> crate::Result<Vec<(usize, &'a crate::Text)>> {
        let eligible = crate::data::source::collect_source(selection.indices(ticks.len()).map(Ok))?;
        crate::data::source::collect_source(
            eligible
                .iter()
                .copied()
                .filter(|&index| ticks[index].label.tick_visible(role, index, &eligible))
                .map(|index| Ok((index, &ticks[index].label))),
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each trial retains the original index, real cell, panel and role"
    )]
    pub(super) fn measure_label(
        &self,
        index: usize,
        cell: cells::LabelCell,
        side: AxisSide,
        panel: crate::layout::PixelRect,
        vertical_width: f64,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<ResolvedTextPlan, PlanError> {
        let tick_text = theme.tick_text_appearance(side);
        let allow = cells::allows_overlap(tick_text);
        let tick_role = match side {
            AxisSide::Bottom => "x-axis tick label",
            AxisSide::Left => "y-axis tick label",
        };
        let text = &self.label;
        let mut appearance = text.appearance(tick_text);
        let quantity_layout;
        if self.quantity && appearance.layout.is_none_or(|l| l.get_wrapping().is_none()) {
            quantity_layout = appearance
                .layout
                .cloned()
                .unwrap_or_default()
                .wrapping(crate::text::TextWrapping::NoSoftWrap);
            appearance = appearance.layout(Some(&quantity_layout));
        }
        let owner = format!("{tick_role} {index}");
        let authored = theme
            .authored(text, appearance)
            .map_err(|error| error.with_prefix(&owner))?;
        let (request, display) = authored.bind(theme);
        let measure = |appearance: crate::text::TextAppearance<'_>| {
            let allow = allow || cells::allows_overlap(appearance);
            let mut request = request;
            if !allow && appearance.layout.is_some_and(|l| l.get_fit().is_some()) {
                request.trial.tick = Some(cell.constraint(side)?);
            }
            fit::measured(match side {
                AxisSide::Bottom => fit::text(
                    &request,
                    display,
                    appearance,
                    if allow {
                        panel.width()
                    } else {
                        cell.capacity()
                    },
                    PhysicalTextAlignment::Center,
                    &owner,
                    scope,
                ),
                AxisSide::Left => crate::layout::text::request::measure_height(
                    &request,
                    display,
                    appearance,
                    vertical_width,
                    if allow {
                        panel.height()
                    } else {
                        cell.capacity()
                    },
                    PhysicalTextAlignment::End,
                    &owner,
                    scope,
                ),
            })
        };
        if let Some(layout) = text.get_layout() {
            if let Some(crate::text::orientation::Orientation::Automatic(angles)) =
                layout.get_orientation().map(|o| &o.0)
            {
                for angle in angles {
                    let fixed = layout.clone().rotation(*angle);
                    match measure(appearance.layout(Some(&fixed))) {
                        Ok(plan) if cell.placement(&plan, side, 0.)?.is_some() => return Ok(plan),
                        Err(PlanError::Fatal(error)) => return Err(error.into()),
                        _ => {}
                    }
                }
                return Err(scope
                    .failure(FitKind::Tick, format!("{owner}: no fitting angle"))
                    .into());
            }
        }
        measure(appearance)
    }
}

impl crate::Text {
    pub(super) fn tick_visible(
        &self,
        role: crate::text::TextAppearance<'_>,
        index: usize,
        eligible: &[usize],
    ) -> bool {
        role.includes(index, eligible) && self.appearance(role).includes(index, eligible)
    }
}

impl Axis {
    /// A hard lower bound must allow any requested orientation. The actual
    /// group tries those angles in order once its cells are known.
    pub(crate) fn terminal_parallel_minimum(
        theme: &crate::text::TextRequestContext<'_, '_>,
        label: &str,
        side: AxisSide,
        owner: &str,
    ) -> Result<f64, Error> {
        let appearance = theme.tick_text_appearance(side);
        let measure = |appearance: crate::text::TextAppearance<'_>| {
            let plan = theme.measure_appearance_text(
                label,
                appearance,
                PhysicalTextAlignment::Center,
                owner,
            )?;
            let placement = cells::LabelCell::local(&plan, side)?;
            let b = crate::layout::text::placement::footprint(placement, &plan)?;
            let parallel = if side == AxisSide::Bottom {
                let width = if placement.rotation == 0. {
                    plan.fit_width()
                } else {
                    0.
                };
                (2. * b.x1.max(-b.x0)).max(width)
            } else {
                2. * b.y1.max(-b.y0)
            };
            crate::layout::kernel::required_length(parallel + 2.0 * cells::LABEL_CLEARANCE)
        };
        if let Some(layout) = appearance.layout {
            if let Some(angles) = layout
                .get_orientation()
                .and_then(crate::text::TextOrientation::get_automatic_angles)
            {
                let mut minimum = f64::INFINITY;
                for &angle in angles {
                    crate::operation::check()?;
                    let fixed = layout.clone().rotation(angle);
                    minimum = minimum.min(measure(appearance.layout(Some(&fixed)))?);
                }
                return Ok(if angles.is_empty() { 0. } else { minimum });
            }
        }
        measure(appearance)
    }

    pub(crate) fn exact_minimum<'a>(
        theme: &crate::text::TextRequestContext<'_, '_>,
        labels: impl Iterator<Item = &'a crate::Text> + Clone,
        role: crate::text::TextAppearance<'_>,
        side: usize,
    ) -> Result<f64, Error> {
        let mut span = 0_f64;
        for (index, text) in DisplayTick::visible_labels(labels, role)? {
            span = span.max(Self::tick_minimum(theme, text, role, side, index)?);
        }
        Ok(span)
    }

    pub(crate) fn category_minimum(
        theme: &crate::text::TextRequestContext<'_, '_>,
        count: usize,
        labels: &[(usize, &crate::Text)],
        selection: &crate::coordinates::CategoryLabelSelection,
        assigned: Option<&[(f64, f64)]>,
        side: AxisSide,
    ) -> Result<f64, Error> {
        let role = theme.tick_text_appearance(side);
        let mut visible = labels.iter().copied().peekable();
        let extent = |index| {
            let Some((_, text)) = visible.next_if(|&(slot, _)| slot == index) else {
                return Ok(0.);
            };
            Self::tick_minimum(
                theme,
                text,
                role,
                usize::from(side == AxisSide::Left),
                index,
            )
        };
        match assigned {
            Some(cells) => cells::assigned_label_span(selection, cells, extent),
            None => cells::category_label_span(selection, count, extent),
        }
    }

    fn tick_minimum(
        theme: &crate::text::TextRequestContext<'_, '_>,
        text: &crate::Text,
        role: crate::text::TextAppearance<'_>,
        side: usize,
        index: usize,
    ) -> Result<f64, Error> {
        let appearance = text.appearance(role);
        if cells::allows_overlap(appearance) {
            return Ok(0.);
        }
        let owner = format!("{}-axis tick label {index}", ["x", "y"][side]);
        // A data angle is only known in the final scientific frame.
        let layout = appearance.layout;
        if layout
            .and_then(crate::text::TextLayout::get_orientation)
            .is_some_and(|angle| angle.get_data_direction().is_some())
        {
            return Ok(0.);
        }
        let length = if side == 0 {
            fit::authored_widths(theme, text, appearance, &owner)?.0
        } else {
            let authored = theme.authored(text, appearance)?;
            let (context, display) = authored.bind(theme);
            if let Some(height) =
                crate::layout::text::font_fit::minimum_height(&context, display, appearance)?
            {
                return Ok(height as f64 / 1024. + 2. * cells::LABEL_CLEARANCE);
            }
            if layout
                .and_then(crate::text::TextLayout::get_orientation)
                .is_some_and(|angle| angle.get_automatic_angles().is_some())
            {
                return Ok(0.);
            }
            let plan = context.measure_appearance_text(
                display,
                appearance,
                PhysicalTextAlignment::End,
                &owner,
            )?;
            let local = cells::LabelCell::local(&plan, AxisSide::Left)?;
            crate::layout::text::placement::footprint(local, &plan)?.height()
        };
        Ok(length + 2. * cells::LABEL_CLEARANCE)
    }

    pub(crate) fn exact_gutter(
        theme: &crate::text::TextRequestContext<'_, '_>,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        side: AxisSide,
    ) -> Result<Option<f64>, Error> {
        let (spec, visible) = registered.effective_ticks(usize::from(side == AxisSide::Left));
        if !spec.has_exact() {
            return Ok(None);
        }
        let role = theme.tick_text_appearance(side);
        if !visible || role.hidden() {
            return Ok(Some(0.));
        }
        Self::label_gutter(
            theme,
            DisplayTick::visible_labels(spec.exact_labels(), role)?,
            side,
        )
        .map(Some)
    }

    pub(crate) fn label_gutter<'a>(
        theme: &crate::text::TextRequestContext<'_, '_>,
        labels: impl IntoIterator<Item = (usize, &'a crate::Text)>,
        side: AxisSide,
    ) -> Result<f64, Error> {
        let role = theme.tick_text_appearance(side);
        let mut extent = 0_f64;
        for (index, text) in labels {
            let mut appearance = text.appearance(role);
            let fixed;
            if let Some(layout) = appearance.layout {
                if let Some(direction) = layout.get_orientation() {
                    if direction.get_data_direction().is_some() {
                        continue;
                    }
                    if let Some(angles) = direction.get_automatic_angles() {
                        let Some(angle) = angles.first() else {
                            continue;
                        };
                        fixed = layout.clone().rotation(*angle);
                        appearance = appearance.layout(Some(&fixed));
                    }
                }
            }
            let authored = theme.authored(text, appearance)?;
            let (context, display) = authored.bind(theme);
            let (alignment, axis) = match side {
                AxisSide::Bottom => (PhysicalTextAlignment::Center, "x"),
                AxisSide::Left => (PhysicalTextAlignment::End, "y"),
            };
            let owner = format!("{axis}-axis tick label {index}");
            let plan = context.measure_appearance_text(display, appearance, alignment, &owner)?;
            if plan.lines.is_empty() {
                continue;
            }
            let local = cells::LabelCell::local(&plan, side)?;
            let bounds = crate::layout::text::placement::footprint(local, &plan)?;
            let lengths = theme.axes.get_spacing().lengths(
                plan.style.font_size,
                theme.typography.axes.axis_title.get_font_size(),
            )?;
            let span = match side {
                AxisSide::Bottom => lengths.x_tick_label_gap.add_pixels(bounds.height())?,
                AxisSide::Left => lengths.y_tick_label_gap.add_pixels(bounds.width())?,
            };
            extent = extent.max(AxisLengths::hard(&span)?);
        }
        Ok(extent)
    }
}
