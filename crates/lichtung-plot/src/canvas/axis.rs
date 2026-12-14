//! Grid-owned ruler measurements. The spine and both endpoint bands belong
//! inside this allocation; they do not create plot gutters in adjacent cells.
use super::{Canvas, Root};
use crate::coordinates::{AxisSide, AxisSource, TimeFormat, TimeTicks};
use crate::layout::canvas::MINIMUM_PANEL_SPAN;
use crate::layout::fit::{self, FitKind, FitOutcome, FitScope};
use crate::layout::kernel::{FeedbackRound, PreparedStage};
use crate::layout::panel::AxisPanelPlan;
use crate::layout::{
    AddressRole, Axis, ComponentAddress, DisplayTick, PixelRect, PreparedTextRequirement,
    PreparedTextRole,
};
use crate::numeric::context::OwnerInfo;
use crate::numeric::source::{AxisNumericPhase, NumericBinding};
use crate::text::TextRequestContext;
use crate::{Error, Result};

#[derive(Clone, Copy)]
pub(crate) struct AxisIntrinsics {
    range: (f64, f64),
    hard: f64,
    preferred_span: f64,
    pub(super) preferred_width: f64,
}

#[derive(Default)]
struct AxisProbe {
    ticks: bool,
    deferred: bool,
    labels: Vec<crate::Text>,
    explanation: Option<crate::Text>,
}

fn zero(
    theme: &TextRequestContext<'_, '_>,
    text: &crate::Text,
    role: crate::text::TextAppearance<'_>,
) -> Result<f64> {
    if role.hidden() {
        return Ok(0.);
    }
    let mut request = *theme;
    let styles;
    if let crate::theme::AuthoredSource::Inline(prose) = theme.authored(text, role)? {
        styles = prose.metric_styles("0")?;
        request.trial.styles = Some(&styles);
    }
    Ok(request
        .measure_text(
            "0",
            role.theme,
            crate::layout::PhysicalTextAlignment::Start,
            "independent axis 66ch preference",
            role.exact_override,
        )?
        .width())
}

impl AxisSource {
    pub(super) fn address(&self, cell: &ComponentAddress) -> Result<ComponentAddress> {
        cell.child(
            match self.side {
                AxisSide::Bottom => AddressRole::AxisBottom,
                AxisSide::Top => AddressRole::AxisTop,
                AxisSide::Left => AddressRole::AxisLeft,
                AxisSide::Right => AddressRole::AxisRight,
            },
            0,
        )
    }

    pub(super) fn census(
        &self,
        cell: &ComponentAddress,
        theme: &TextRequestContext<'_, '_>,
        categories: &[DisplayTick],
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let owner = self.address(cell)?;
        PreparedTextRequirement::push_authored(
            requirements,
            owner.clone(),
            PreparedTextRole::AxisTitle,
            self.title.as_ref(),
            &theme.typography.axes.axis_title,
            false,
            Some(stage),
        )?;
        if !self.major_labels(theme) {
            return Ok(());
        }
        // Generated text is admitted by reached numeric probes and actual sets.
        let role = theme.tick_text_appearance(self.orientation());
        let labels = if categories.is_empty() {
            DisplayTick::visible_labels(self.spec.exact_labels(), role)?
        } else {
            DisplayTick::category_labels(categories, &self.spec.category_labels, role)?
        };
        crate::layout::text::push_tick_labels(requirements, &owner, labels, role, Some(stage))
    }

    pub(super) fn intrinsics(
        &self,
        theme: &TextRequestContext<'_, '_>,
        categories: &[DisplayTick],
        size: crate::layout::RootRequest,
        operation: &crate::font::canonical::OperationContext,
        cell: (usize, usize),
    ) -> Result<AxisIntrinsics> {
        let mut hard = MINIMUM_PANEL_SPAN;
        let mut intrinsic = AxisIntrinsics {
            range: self.range()?,
            hard,
            preferred_span: hard,
            preferred_width: hard,
        };
        if !self.visible {
            return Ok(intrinsic);
        }
        let vertical = !self.side.is_horizontal();
        let role = theme.tick_text_appearance(self.orientation());
        if let Some(title) = &self.title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        let major_labels = self.major_labels(theme);
        let categorical = !categories.is_empty();
        let category_labels = if major_labels && categorical {
            DisplayTick::category_labels(categories, &self.spec.category_labels, role)?
        } else {
            Vec::new()
        };
        if categorical && major_labels {
            let span = Axis::category_minimum(
                theme,
                categories.len(),
                &category_labels,
                &self.spec.category_labels,
                self.orientation(),
            )?;
            hard = hard.max(span).max(intrinsic.range.1 / 1024.);
        } else if major_labels && self.spec.has_exact() {
            hard = hard.max(Axis::exact_minimum(
                theme,
                self.spec.exact_labels(),
                role,
                usize::from(vertical),
            )?);
        }
        intrinsic.hard = hard;
        let natural_width = size.exact_width().is_none();
        let natural_span = if vertical {
            size.automatic_height()
        } else {
            natural_width
        };
        if !natural_span && !natural_width {
            return Ok(intrinsic);
        }

        let owner = Self::owner(cell);
        let probe = self.probe(
            theme,
            intrinsic.range,
            NumericBinding {
                operation,
                owner: &owner,
                plot_id: None,
            },
        )?;
        let labels = if categorical || !major_labels {
            category_labels
        } else {
            DisplayTick::visible_labels(self.spec.exact_labels().chain(&probe.labels), role)?
        };
        if natural_span {
            let ch = self.character_width(theme, &labels)?;
            intrinsic.preferred_span = hard.max(
                if ch == 0.
                    && (probe.deferred || !major_labels && (self.parts.ticks || self.parts.spine))
                {
                    // With only view-dependent labels there is no selected
                    // font yet. Use the CSS half-em estimate until assignment.
                    66. * role.theme.get_font_size() / 2.
                } else {
                    66. * ch
                },
            );
        }
        if vertical && natural_width {
            let extent = if probe.deferred {
                self.deferred_gutter(theme)?
            } else {
                Axis::label_gutter(theme, labels, self.orientation())?
            };
            intrinsic.preferred_width =
                self.vertical_preference(theme, probe.ticks, extent, probe.explanation.as_ref())?;
        } else if categorical && self.parts.spine {
            // Natural width is chosen before gutter feedback. Include both
            // stroke caps so the inset spine still fits all category bands.
            let cap = theme
                .axes
                .get_frame()
                .map_or(0., |frame| f64::from(frame.get_stroke().get_width()) / 2.);
            intrinsic.preferred_width =
                intrinsic.preferred_span + 2. * crate::layout::kernel::required_length(cap)?;
        } else {
            intrinsic.preferred_width = intrinsic.preferred_span;
        }
        Ok(intrinsic)
    }

    fn character_width(
        &self,
        theme: &TextRequestContext<'_, '_>,
        labels: &[(usize, &crate::Text)],
    ) -> Result<f64> {
        let role = theme.tick_text_appearance(self.orientation());
        let mut ch = 0_f64;
        for &(_, label) in labels {
            if label.empty_tick() {
                continue;
            }
            ch = ch.max(zero(theme, label, label.appearance(role))?);
        }
        if ch == 0. {
            if let Some(title) = &self.title {
                ch = zero(
                    theme,
                    title,
                    title.appearance(&theme.typography.axes.axis_title),
                )?;
            }
        }
        Ok(ch)
    }

    fn probe(
        &self,
        theme: &TextRequestContext<'_, '_>,
        raw: (f64, f64),
        binding: NumericBinding<'_>,
    ) -> Result<AxisProbe> {
        if self.spec.has_exact() || self.category_keys().is_some() || !self.major_labels(theme) {
            return Ok(AxisProbe {
                ticks: true,
                ..AxisProbe::default()
            });
        }
        let policy = self.spec.time_generation.as_ref();
        if policy.is_some_and(TimeTicks::is_function)
            || (self.spec.generation.position_function().is_some() && self.spec.format.is_none())
        {
            return Ok(AxisProbe {
                ticks: true,
                deferred: true,
                ..AxisProbe::default()
            });
        }
        if let Some(temporal) = &self.temporal {
            if let Some(set) = temporal.fixed_ticks(policy)? {
                return Ok(AxisProbe {
                    ticks: !set.ticks.is_empty(),
                    labels: crate::data::source::collect_source(
                        set.ticks.into_iter().map(|tick| Ok(tick.label)),
                    )?,
                    explanation: set.context_note,
                    deferred: false,
                });
            }
            let labels = temporal.probe_labels(policy)?;
            return Ok(AxisProbe {
                ticks: true,
                deferred: labels.is_empty(),
                labels: crate::data::source::collect_source(
                    labels.into_iter().map(|s| Ok(crate::Text::new(s))),
                )?,
                explanation: None,
            });
        }
        let limits = if self.spec.scale.is_log10() || self.spec.format.is_some() {
            self.spec.scale.validate_range(raw, self.side.as_str())?
        } else {
            raw
        };
        let request = self.numeric_request(binding, raw, limits, AxisNumericPhase::Base);
        let Some((labels, explanation)) = request.preference_labels(theme)? else {
            return Ok(AxisProbe::default());
        };
        Ok(AxisProbe {
            ticks: true,
            deferred: false,
            labels: crate::data::source::collect_source(
                labels.into_iter().map(|s| Ok(crate::Text::new(s))),
            )?,
            explanation,
        })
    }

    // Concise slots and their glyphs are unknown until the complete set is
    // selected. Estimate one ISO date or full-precision clock and one optional
    // rotated note, without selecting a granularity or admitting any text.
    fn deferred_gutter(&self, theme: &TextRequestContext<'_, '_>) -> Result<f64> {
        let role = theme.tick_text_appearance(self.orientation()).theme;
        let em = role.get_font_size();
        let Some(temporal) = &self.temporal else {
            return Ok(6. * em / 2.);
        };
        let policy = self.spec.time_generation.as_ref();
        let context = policy
            .and_then(TimeTicks::get_format)
            .and_then(TimeFormat::get_show_context);
        let lengths = theme.axes.get_spacing().lengths(em, em)?;
        let mut band = lengths.y_tick_label_gap;
        // An uncalled function may return no text. Prefer one em per
        // scalar without opening a font; only the actual gutter is hard.
        let nominal = |text: &str| text.chars().map(|_| em).sum::<f64>();
        let width = if context.is_none() {
            temporal
                .probe_labels(policy)?
                .iter()
                .map(|s| nominal(s))
                .fold(0., f64::max)
        } else if let Some(zone) = temporal.effective_zone(policy) {
            let clock = 18. * em; // hh:mm:ss.fffffffff
            if context == Some(false) {
                clock + 12. * em + nominal(&zone.to_string()) // date and two spaces
            } else {
                clock
            }
        } else {
            10. * em // YYYY-MM-DD
        };
        if context == Some(true) {
            band = band
                .add_length(&lengths.y_title_tick_label_gap)
                .add_pixels(role.line_pitch_pixels())?;
        }
        crate::theme::AxisLengths::hard(&band.add_pixels(width)?)
    }

    fn vertical_preference(
        &self,
        theme: &TextRequestContext<'_, '_>,
        ticks: bool,
        label_extent: f64,
        explanation: Option<&crate::Text>,
    ) -> Result<f64> {
        use crate::layout::interior::sizing::axis_text_preference;
        use crate::theme::AxisLengths;
        let standard = self.layout_inputs(theme)?;
        if self.minor_only {
            // No major stroke or label contributes to this band. The minor
            // formatter only receives the actual, projected membership.
            let mut width = MINIMUM_PANEL_SPAN;
            if let Some(ticks) = standard.axes.get_ticks() {
                let cap = crate::layout::kernel::required_length(
                    f64::from(ticks.get_stroke().get_width()) / 2.,
                )?;
                width += ticks.minor_length() + 2. * cap;
            }
            if self.parts.labels && !theme.tick_text_appearance(self.orientation()).hidden() {
                width += self.deferred_gutter(theme)?;
                if self.spec.minor_ticks.get_format().is_some() {
                    // Allow one rotated explanation line until actual text is known.
                    let label = &standard.tick_label;
                    let spacing = standard
                        .axes
                        .get_spacing()
                        .lengths(label.get_font_size(), label.get_font_size())?;
                    width += AxisLengths::hard(
                        &spacing
                            .y_title_tick_label_gap
                            .add_length(&spacing.y_title_edge_padding),
                    )? + label.line_pitch_pixels();
                }
            }
            return Ok(width);
        }
        let chrome = standard.axes.coordinate_chrome();
        let frame = chrome
            .frame
            .map_or(0., |f| f64::from(f.get_stroke().get_width()) / 2.);
        let mut band = chrome
            .outward(self.orientation(), ticks)?
            .add_pixels(label_extent)?;
        let mut decorated = false;
        for (text, role) in [
            (self.title.as_ref(), &standard.axis_title),
            (explanation, &standard.tick_label),
        ] {
            if let Some(text) = text {
                let (size, width) = axis_text_preference(theme, text, role, 1)?;
                if width > 0. {
                    let lengths = standard
                        .axes
                        .get_spacing()
                        .lengths(standard.tick_label.get_font_size(), size)?;
                    band = band
                        .add_length(&lengths.y_title_tick_label_gap)
                        .add_pixels(width)?;
                    decorated = true;
                }
            }
        }
        if decorated {
            let lengths = standard.axes.get_spacing().lengths(
                standard.tick_label.get_font_size(),
                standard.axis_title.get_font_size(),
            )?;
            band = band.add_length(&lengths.y_title_edge_padding);
        }
        Ok(AxisLengths::hard(&band)?
            + crate::layout::kernel::required_length(frame)?
            + if self.spec.has_exact()
                || self.category_keys().is_some()
                || !ticks
                || !self.major_labels(theme)
            {
                MINIMUM_PANEL_SPAN
            } else {
                // Preserve the declared Grid track preference inside the
                // estimated band until actual generated labels replace it.
                theme
                    .typography
                    .composition
                    .composition_header
                    .get_font_size()
            })
    }

    fn owner(cell: (usize, usize)) -> OwnerInfo {
        OwnerInfo {
            kind: None,
            canvas: Some(cell),
            shared: false,
            layer_slot: crate::elements::LayerSlot::Primary,
            facet: None,
            original_facet: None,
            scope: None,
            alpha_guide: None,
            matrix_variable: None,
        }
    }

    fn plan(
        &self,
        root: &Root<'_>,
        cell: (usize, usize),
        panel: PixelRect,
        range: (f64, f64),
        categories: &[DisplayTick],
        scope: &FitScope,
    ) -> Result<FitOutcome<Option<AxisPanelPlan>>> {
        let owner = Self::owner(cell);
        let binding = NumericBinding {
            operation: &root.operation,
            owner: &owner,
            plot_id: None,
        };
        fit::outcome(self.measure(panel, range, categories, &root.request(), binding, scope))
            .map_err(|error| {
                error.with_prefix(&format!("Canvas {cell:?} {} axis", self.side.as_str()))
            })
    }

    pub(super) fn minimum(
        &self,
        intrinsic: AxisIntrinsics,
        cell: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Result<(f64, f64)> {
        let [left, right, bottom, top] = round.assigned_axis_gutters(&self.address(cell)?);
        let (width, height) = if self.side.is_horizontal() {
            (intrinsic.hard, MINIMUM_PANEL_SPAN)
        } else {
            (MINIMUM_PANEL_SPAN, intrinsic.hard)
        };
        Ok((width + left + right, height + bottom + top))
    }

    pub(super) fn preferred_height(
        &self,
        intrinsic: AxisIntrinsics,
        cell: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Result<f64> {
        if self.side.is_horizontal() {
            return Ok(0.);
        }
        let [_, _, bottom, top] = round.assigned_axis_gutters(&self.address(cell)?);
        Ok(intrinsic.preferred_span + bottom + top)
    }
}

pub(super) struct AxisPanel {
    pub anchor: usize,
    pub plan: Option<AxisPanelPlan>,
}

impl Canvas {
    pub(super) fn measure_axes(
        &self,
        root: &Root<'_>,
        cells: &[Option<PixelRect>],
        grid: &ComponentAddress,
        round: &mut FeedbackRound,
        content_sizing: bool,
    ) -> Result<FitOutcome<Vec<AxisPanel>>> {
        let mut axes = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let Some(source) = self.placements.axis(index) else {
                continue;
            };
            let address = source.address(
                &grid.child(
                    AddressRole::CanvasCell,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("Canvas axis index overflow".into()))?,
                )?,
            )?;
            let scope = FitScope::new(&address, 0);
            let cell = cell.expect("independent axis allocation");
            round.begin_owner(&address)?;
            round.observe_box(cell)?;
            let [left, right, bottom, top] = round.assigned_axis_gutters(&address);
            let inset = PixelRect::new(
                cell.x0 + left,
                cell.x1 - right,
                cell.y0 + bottom,
                cell.y1 - top,
            );
            if inset.width() <= 0. || inset.height() <= 0. {
                return Ok(FitOutcome::Miss(
                    scope.failure(FitKind::Tick, "axis decorations leave no spine"),
                ));
            }
            let Some(super::PanelIntrinsics::Axis(intrinsic)) = root.canvas_panels()[index] else {
                unreachable!("independent axis prepared before allocation")
            };
            let Some(super::CanvasAnchor::Axis(categories)) = &root.canvas_topology().slots[index]
            else {
                unreachable!("independent axis source prepared before allocation")
            };
            let plan = match source.plan(
                root,
                (index / self.columns, index % self.columns),
                inset,
                intrinsic.range,
                categories,
                &scope,
            )? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            if let Some(axis) = &plan {
                let bands = axis.requirements(round)?;
                if let Some(request) =
                    round.request_axis_gutters(&address, &address, bands, content_sizing)?
                {
                    round.miss(
                        &address,
                        FitKind::Tick,
                        &[Some(request)],
                        "independent axis requires measured tick and title bands",
                    )?;
                }
            }
            fit::reserve(&mut axes, 1, "Canvas axes")?;
            axes.push(AxisPanel {
                anchor: index,
                plan,
            });
        }
        Ok(FitOutcome::Measured(axes))
    }
}
