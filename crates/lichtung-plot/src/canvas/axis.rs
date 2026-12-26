//! Grid-owned ruler measurements. The spine and both endpoint bands belong
//! inside this allocation; they do not create plot gutters in adjacent cells.
use super::{Canvas, CanvasScope};
use crate::coordinates::{AxisRef, AxisSide, AxisSource, TimeFormat, TimeTicks};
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
use crate::orchestrator::registration::PlotRegistration;
use crate::orchestrator::root::{
    BorrowedAxisTarget, CanvasAnchor, PreparedAxisAnchor, PreparedPlotGridLines,
};
use crate::text::TextRequestContext;
use crate::{Error, Result};

#[derive(Clone, Copy)]
pub(crate) struct AxisIntrinsics {
    pub(super) range: (f64, f64),
    pub(super) hard: f64,
    pub(super) preferred_span: f64,
    pub(super) preferred_width: f64,
}

#[derive(Default)]
struct AxisProbe {
    ticks: bool,
    deferred: bool,
    labels: Vec<crate::Text>,
    explanation: Option<crate::Text>,
}

struct VerticalPreference<'a> {
    ticks: bool,
    label_extent: f64,
    explanation: Option<&'a crate::Text>,
    title: Option<&'a crate::Text>,
    fixed_labels: bool,
    has_minor_format: bool,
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

pub(super) fn axis_numeric_scope(level: usize, index: usize) -> Result<Option<String>> {
    use std::fmt::Write as _;
    if level == 0 {
        return Ok(None);
    }
    let mut scope = String::new();
    crate::data::source::reserve_source_string(&mut scope, 40)?;
    write!(scope, "canvas-{level}-panel-{index}").expect("admitted Canvas axis scope");
    Ok(Some(scope))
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

    fn borrowed_title<'a>(
        &'a self,
        supplier: &'a PlotRegistration<'_>,
        side: usize,
    ) -> Option<&'a crate::Text> {
        if !self.parts.title {
            return None;
        }
        self.borrowed_title_override()
            .or_else(|| supplier.axes.label(side))
    }

    fn borrowed_secondary<'src>(
        &self,
        supplier: &PlotRegistration<'src>,
    ) -> Result<
        Option<(
            usize,
            std::borrow::Cow<'src, crate::coordinates::SecondaryAxis>,
        )>,
    > {
        let Some(reference) = self.borrowed_ref() else {
            return Ok(None);
        };
        let AxisRef::Secondary { side, index } = &reference.axis else {
            return Ok(None);
        };
        let source = supplier.source;
        let declaration = source
            .secondary_axes_spec()
            .iter()
            .filter(|axis| axis.side() == *side)
            .nth(*index)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "borrowed secondary axis {}[{}] does not exist on the source Plot",
                        side.as_str(),
                        index
                    )
                    .into(),
                )
            })?;
        source
            .effective_secondary_axis_cow(
                declaration,
                *index,
                supplier.scope.numeric_owner.original_facet.as_ref(),
                &supplier.scope.local_panel_path(),
            )
            .map(|axis| Some((*index, axis)))
    }

    pub(super) fn secondary_rail_theme(
        &self,
        supplier: &PlotRegistration<'_>,
    ) -> Result<Option<Box<crate::theme::ResolvedTheme>>> {
        let Some((index, secondary)) = self.borrowed_secondary(supplier)? else {
            return Ok(None);
        };
        crate::orchestrator::coordinates_extras::secondary_rail_theme(supplier, &secondary, index)
            .map(Box::new)
            .map(Some)
    }

    fn borrowed_secondary_title<'a>(
        &'a self,
        secondary: &'a crate::coordinates::SecondaryAxis,
    ) -> Option<&'a crate::Text> {
        if !self.parts.title {
            return None;
        }
        self.borrowed_title_override()
            .or(secondary.get_options().label.as_ref())
    }

    fn borrowed_secondary_labels(
        options: &crate::coordinates::AxisOptions,
    ) -> Result<Option<Vec<crate::Text>>> {
        if options.has_display_ticks() {
            return crate::data::source::collect_source(
                options.display_labels().map(crate::Text::try_copy),
            )
            .map(Some);
        }
        if let Some(ticks) = &options.exact_ticks {
            return crate::data::source::collect_source(
                ticks
                    .iter()
                    .map(|tick| Ok(crate::Text::new(tick.label.as_str()))),
            )
            .map(Some);
        }
        Ok(None)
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
        let spec = self.standalone_spec();
        let owner = self.address(cell)?;
        PreparedTextRequirement::push_authored(
            requirements,
            owner.clone(),
            PreparedTextRole::AxisTitle,
            self.standalone_title(),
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
            DisplayTick::visible_labels(spec.exact_labels(), role)?
        } else {
            DisplayTick::category_labels(categories, &spec.category_labels, role)?
        };
        crate::layout::text::push_tick_labels(requirements, &owner, labels, role, Some(stage))
    }

    pub(super) fn census_borrowed(
        &self,
        cell: &ComponentAddress,
        theme: &TextRequestContext<'_, '_>,
        supplier: &PlotRegistration<'_>,
        side: usize,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let owner = self.address(cell)?;
        if let Some((_, secondary)) = self.borrowed_secondary(supplier)? {
            let options = secondary.get_options();
            if !options.visible {
                return Ok(());
            }
            PreparedTextRequirement::push_authored(
                requirements,
                owner.clone(),
                PreparedTextRole::AxisTitle,
                if self.parts.title {
                    self.borrowed_title_override().or(options.label.as_ref())
                } else {
                    None
                },
                &theme.typography.axes.axis_title,
                false,
                Some(stage),
            )?;
            if !self.major_labels(theme) {
                return Ok(());
            }
            let Some(exact_labels) = Self::borrowed_secondary_labels(supplier.secondary_ticks(
                &self.borrowed_ref().expect("borrowed secondary").axis,
                options,
            ))?
            else {
                return Ok(());
            };
            let role = theme.tick_text_appearance(self.orientation());
            let labels = DisplayTick::visible_labels(exact_labels.iter(), role)?;
            return crate::layout::text::push_tick_labels(
                requirements,
                &owner,
                labels,
                role,
                Some(stage),
            );
        }
        if !supplier.component_axis_visible(side) {
            return Ok(());
        }
        PreparedTextRequirement::push_authored(
            requirements,
            owner.clone(),
            PreparedTextRole::AxisTitle,
            self.borrowed_title(supplier, side),
            &theme.typography.axes.axis_title,
            false,
            Some(stage),
        )?;
        if !self.major_labels(theme) {
            return Ok(());
        }
        let (spec, _) = supplier.effective_ticks(side);
        if !spec.has_exact() {
            return Ok(());
        }
        let role = theme.tick_text_appearance(self.orientation());
        let labels = DisplayTick::visible_labels(spec.exact_labels(), role)?;
        crate::layout::text::push_tick_labels(requirements, &owner, labels, role, Some(stage))
    }

    /// Freeze text requirements for a borrowed axis resolved from a finalized
    /// Output. Exact labels are authored requirements; generated labels,
    /// explanations and temporal context are admitted during measurement.
    pub(super) fn census_frozen_borrowed(
        &self,
        cell: &ComponentAddress,
        theme: &TextRequestContext<'_, '_>,
        source: &crate::layout::panel::FrozenAxis,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let owner = self.address(cell)?;
        let title = if self.parts.title {
            self.borrowed_title_override()
                .or(source.axis.label.as_ref())
        } else {
            None
        };
        PreparedTextRequirement::push_authored(
            requirements,
            owner.clone(),
            PreparedTextRole::AxisTitle,
            title,
            &theme.typography.axes.axis_title,
            false,
            Some(stage),
        )?;
        if !self.major_labels(theme) || !source.axis.explicit_ticks {
            return Ok(());
        }
        let role = theme.tick_text_appearance(self.orientation());
        let labels =
            DisplayTick::visible_labels(source.axis.ticks.iter().map(|tick| &tick.label), role)?;
        crate::layout::text::push_tick_labels(requirements, &owner, labels, role, Some(stage))
    }

    /// Intrinsic sizing for a finalized borrowed axis, using frozen labels and
    /// title without rerunning supplier callbacks.
    #[expect(
        clippy::too_many_lines,
        reason = "frozen labels determine hard minimum, natural span and vertical gutter in one pass"
    )]
    pub(super) fn frozen_borrowed_intrinsics(
        &self,
        theme: &TextRequestContext<'_, '_>,
        source: &crate::layout::panel::FrozenAxis,
        root_request: crate::layout::RootRequest,
    ) -> Result<AxisIntrinsics> {
        let mut hard = MINIMUM_PANEL_SPAN;
        let mut intrinsic = AxisIntrinsics {
            range: (0., 1.),
            hard,
            preferred_span: hard,
            preferred_width: hard,
        };
        if !self.visible {
            return Ok(intrinsic);
        }
        let vertical = !self.side.is_horizontal();
        let role = theme.tick_text_appearance(self.orientation());
        let title = if self.parts.title {
            self.borrowed_title_override()
                .or(source.axis.label.as_ref())
        } else {
            None
        };
        if let Some(title) = title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        let major_labels = self.major_labels(theme);
        let categorical = source.axis.source == crate::layout::TickSource::SUPPLIED;
        let labels = if major_labels {
            if categorical {
                DisplayTick::category_labels(
                    &source.axis.ticks,
                    &source.axis.category_labels,
                    role,
                )?
            } else {
                DisplayTick::visible_labels(source.axis.ticks.iter().map(|tick| &tick.label), role)?
            }
        } else {
            Vec::new()
        };
        if major_labels {
            if categorical {
                if !labels.is_empty() {
                    hard = hard.max(Axis::category_minimum(
                        theme,
                        source.axis.ticks.len(),
                        &labels,
                        &source.axis.category_labels,
                        source.axis.assigned_cells.as_deref(),
                        self.orientation(),
                    )?);
                }
            } else if !labels.is_empty() {
                hard = hard.max(Axis::exact_minimum(
                    theme,
                    labels.iter().map(|(_, text)| *text),
                    role,
                    usize::from(vertical),
                )?);
            }
        }
        intrinsic.hard = hard;
        let natural_width = root_request.exact_width().is_none();
        let natural_span = if vertical {
            root_request.automatic_height()
        } else {
            natural_width
        };
        if !natural_span && !natural_width {
            return Ok(intrinsic);
        }

        let deferred = major_labels && labels.is_empty();
        if natural_span {
            let ch = self.character_width(theme, &labels, title)?;
            intrinsic.preferred_span = hard.max(
                if ch == 0. && (deferred || !major_labels && (self.parts.ticks || self.parts.spine))
                {
                    66. * role.theme.get_font_size() / 2.
                } else {
                    66. * ch
                },
            );
        }
        if vertical && natural_width {
            let extent = if !major_labels {
                0.
            } else if deferred {
                self.deferred_gutter(theme)?
            } else {
                Axis::label_gutter(theme, labels, self.orientation())?
            };
            intrinsic.preferred_width = self.vertical_preference(
                theme,
                &VerticalPreference {
                    ticks: true,
                    label_extent: extent,
                    explanation: None,
                    title,
                    fixed_labels: true,
                    has_minor_format: source.minor_format == Some(true),
                },
            )?;
        } else {
            intrinsic.preferred_width = intrinsic.preferred_span;
        }
        Ok(intrinsic)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "standalone axis intrinsics compute hard minimum, natural span, and vertical gutter in one pass"
    )]
    pub(super) fn intrinsics_for_owner(
        &self,
        theme: &TextRequestContext<'_, '_>,
        categories: &[DisplayTick],
        size: crate::layout::RootRequest,
        operation: &crate::font::canonical::OperationContext,
        owner: &crate::numeric::context::OwnerInfo,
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
        let spec = self.standalone_spec();
        let title = self.standalone_title();
        let vertical = !self.side.is_horizontal();
        let role = theme.tick_text_appearance(self.orientation());
        if let Some(title) = title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        let major_labels = self.major_labels(theme);
        let categorical = !categories.is_empty();
        let category_labels = if major_labels && categorical {
            DisplayTick::category_labels(categories, &spec.category_labels, role)?
        } else {
            Vec::new()
        };
        if categorical && major_labels {
            let span = Axis::category_minimum(
                theme,
                categories.len(),
                &category_labels,
                &spec.category_labels,
                None,
                self.orientation(),
            )?;
            hard = hard.max(span).max(intrinsic.range.1 / 1024.);
        } else if major_labels && spec.has_exact() {
            hard = hard.max(Axis::exact_minimum(
                theme,
                spec.exact_labels(),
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

        let probe = self.probe(
            theme,
            intrinsic.range,
            NumericBinding {
                operation,
                owner,
                plot_id: None,
            },
        )?;
        let labels = if categorical || !major_labels {
            category_labels
        } else {
            DisplayTick::visible_labels(spec.exact_labels().chain(&probe.labels), role)?
        };
        if natural_span {
            let ch = self.character_width(theme, &labels, title)?;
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
            intrinsic.preferred_width = self.vertical_preference(
                theme,
                &VerticalPreference {
                    ticks: probe.ticks,
                    label_extent: extent,
                    explanation: probe.explanation.as_ref(),
                    title,
                    fixed_labels: spec.has_exact() || categorical,
                    has_minor_format: spec.minor_ticks.get_format().is_some(),
                },
            )?;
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

    pub(super) fn borrowed_intrinsics(
        &self,
        theme: &TextRequestContext<'_, '_>,
        supplier: &PlotRegistration<'_>,
        channel: usize,
        root_request: crate::layout::RootRequest,
    ) -> Result<AxisIntrinsics> {
        let mut hard = MINIMUM_PANEL_SPAN;
        let mut intrinsic = AxisIntrinsics {
            range: (0., 1.),
            hard,
            preferred_span: hard,
            preferred_width: hard,
        };
        if !self.visible {
            return Ok(intrinsic);
        }
        if let Some((_, secondary)) = self.borrowed_secondary(supplier)? {
            return self.borrowed_secondary_intrinsics(
                theme,
                supplier,
                secondary.as_ref(),
                root_request,
            );
        }
        if !supplier.component_axis_visible(channel) {
            return Ok(intrinsic);
        }
        let vertical = !self.side.is_horizontal();
        let role = theme.tick_text_appearance(self.orientation());
        let title = self.borrowed_title(supplier, channel);
        if let Some(title) = title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        let (spec, _) = supplier.effective_ticks(channel);
        let major_labels = self.major_labels(theme);
        if major_labels && spec.has_exact() {
            hard = hard.max(Axis::exact_minimum(
                theme,
                spec.exact_labels(),
                role,
                usize::from(vertical),
            )?);
        }
        intrinsic.hard = hard;
        let natural_width = root_request.exact_width().is_none();
        let natural_span = if vertical {
            root_request.automatic_height()
        } else {
            natural_width
        };
        if !natural_span && !natural_width {
            return Ok(intrinsic);
        }

        // Never invoke the supplier's locator or formatter callbacks during intrinsics;
        // use static exact labels / title when present and geometric preferences otherwise.
        let labels = if major_labels && spec.has_exact() {
            DisplayTick::visible_labels(spec.exact_labels(), role)?
        } else {
            Vec::new()
        };
        let deferred = major_labels && !spec.has_exact();
        if natural_span {
            let ch = self.character_width(theme, &labels, title)?;
            intrinsic.preferred_span = hard.max(
                if ch == 0. && (deferred || !major_labels && (self.parts.ticks || self.parts.spine))
                {
                    66. * role.theme.get_font_size() / 2.
                } else {
                    66. * ch
                },
            );
        }
        if vertical && natural_width {
            let extent = if !major_labels {
                0.
            } else if deferred {
                self.deferred_gutter(theme)?
            } else {
                Axis::label_gutter(theme, labels, self.orientation())?
            };
            intrinsic.preferred_width = self.vertical_preference(
                theme,
                &VerticalPreference {
                    ticks: true,
                    label_extent: extent,
                    explanation: None,
                    title,
                    fixed_labels: spec.has_exact(),
                    has_minor_format: spec.minor_ticks.get_format().is_some(),
                },
            )?;
        } else {
            intrinsic.preferred_width = intrinsic.preferred_span;
        }
        Ok(intrinsic)
    }

    fn borrowed_secondary_intrinsics(
        &self,
        theme: &TextRequestContext<'_, '_>,
        supplier: &PlotRegistration<'_>,
        secondary: &crate::coordinates::SecondaryAxis,
        root_request: crate::layout::RootRequest,
    ) -> Result<AxisIntrinsics> {
        let mut hard = MINIMUM_PANEL_SPAN;
        let mut intrinsic = AxisIntrinsics {
            range: (0., 1.),
            hard,
            preferred_span: hard,
            preferred_width: hard,
        };
        let options = secondary.get_options();
        if !options.visible {
            return Ok(intrinsic);
        }
        let vertical = !self.side.is_horizontal();
        let role = theme.tick_text_appearance(self.orientation());
        let title = self.borrowed_secondary_title(secondary);
        if let Some(title) = title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        let major_labels = self.major_labels(theme);
        let ticks = supplier.secondary_ticks(
            &self.borrowed_ref().expect("borrowed secondary").axis,
            options,
        );
        let exact_labels = Self::borrowed_secondary_labels(ticks)?;
        let has_exact = exact_labels.is_some();
        if major_labels && has_exact {
            hard = hard.max(Axis::exact_minimum(
                theme,
                exact_labels.iter().flatten(),
                role,
                usize::from(vertical),
            )?);
        }
        intrinsic.hard = hard;
        let natural_width = root_request.exact_width().is_none();
        let natural_span = if vertical {
            root_request.automatic_height()
        } else {
            natural_width
        };
        if !natural_span && !natural_width {
            return Ok(intrinsic);
        }
        let labels = if major_labels && has_exact {
            DisplayTick::visible_labels(exact_labels.iter().flatten(), role)?
        } else {
            Vec::new()
        };
        let deferred = major_labels && !has_exact;
        if natural_span {
            let ch = self.character_width(theme, &labels, title)?;
            intrinsic.preferred_span = hard.max(
                if ch == 0. && (deferred || !major_labels && (self.parts.ticks || self.parts.spine))
                {
                    66. * role.theme.get_font_size() / 2.
                } else {
                    66. * ch
                },
            );
        }
        if vertical && natural_width {
            let extent = if !major_labels {
                0.
            } else if deferred {
                self.deferred_gutter(theme)?
            } else {
                Axis::label_gutter(theme, labels, self.orientation())?
            };
            intrinsic.preferred_width = self.vertical_preference(
                theme,
                &VerticalPreference {
                    ticks: true,
                    label_extent: extent,
                    explanation: None,
                    title,
                    fixed_labels: has_exact,
                    has_minor_format: ticks.minor_ticks.get_format().is_some(),
                },
            )?;
        } else {
            intrinsic.preferred_width = intrinsic.preferred_span;
        }
        Ok(intrinsic)
    }

    fn character_width(
        &self,
        theme: &TextRequestContext<'_, '_>,
        labels: &[(usize, &crate::Text)],
        title: Option<&crate::Text>,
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
            if let Some(title) = title {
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
        let spec = self.standalone_spec();
        if spec.has_exact() || self.category_keys().is_some() || !self.major_labels(theme) {
            return Ok(AxisProbe {
                ticks: true,
                ..AxisProbe::default()
            });
        }
        let policy = spec.time_generation.as_ref();
        if policy.is_some_and(TimeTicks::is_function)
            || (spec.generation.position_function().is_some() && spec.format.is_none())
        {
            return Ok(AxisProbe {
                ticks: true,
                deferred: true,
                ..AxisProbe::default()
            });
        }
        if let Some(temporal) = self.temporal() {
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
        let limits = if spec.scale.is_log10() || spec.format.is_some() {
            spec.scale.validate_range(raw, self.side.as_str())?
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
        let Some(temporal) = self.temporal() else {
            return Ok(6. * em / 2.);
        };
        let policy = self.standalone_spec().time_generation.as_ref();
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
        input: &VerticalPreference<'_>,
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
                if input.has_minor_format {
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
        let inward = chrome.inward(self.orientation(), input.ticks)?;
        let mut band = chrome
            .outward(self.orientation(), input.ticks)?
            .add_pixels(input.label_extent)?;
        let mut decorated = false;
        for (text, role) in [
            (input.title, &standard.axis_title),
            (input.explanation, &standard.tick_label),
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
            + AxisLengths::hard(&inward)?
            + if input.fixed_labels || !input.ticks || !self.major_labels(theme) {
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

    pub(super) fn owner(
        origin: crate::numeric::context::CanvasPanelOrigin,
        scope: Option<String>,
        level: usize,
    ) -> OwnerInfo {
        OwnerInfo {
            kind: None,
            canvas: origin.grid_cell(),
            free_panel: origin.free_panel(),
            shared: false,
            canvas_occurrence: Some(level),
            component_rail: None,
            plot_occurrence: None,
            layer_slot: crate::elements::LayerSlot::Primary,
            facet: None,
            original_facet: None,
            scope,
            alpha_guide: None,
            matrix_variable: None,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "axis planning carries the canonical owner path alongside geometry, binding and style inputs"
    )]
    fn plan(
        &self,
        root: CanvasScope<'_, '_>,
        (origin, numeric_scope, label): (
            crate::numeric::context::CanvasPanelOrigin,
            Option<String>,
            &str,
        ),
        owner_path: &crate::layout::PanelPath,
        panel: PixelRect,
        range: (f64, f64),
        categories: &[DisplayTick],
        scope: &FitScope,
    ) -> Result<FitOutcome<Option<AxisPanelPlan>>> {
        let owner = Self::owner(origin, numeric_scope, root.level_id());
        let binding = NumericBinding {
            operation: &root.operation,
            owner: &owner,
            plot_id: None,
        };
        fit::outcome(self.measure(
            panel,
            range,
            categories,
            &root.request(),
            binding,
            owner_path,
            scope,
        ))
        .map_err(|error| error.with_prefix(&format!("Canvas {label} {} axis", self.side.as_str())))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed axis planning carries the destination owner path and supplier measurement together"
    )]
    pub(super) fn plan_borrowed(
        &self,
        request: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
        owner_path: &crate::layout::PanelPath,
        panel: PixelRect,
        supplier: &crate::spec::PlotRenderResult,
        source_side: usize,
        scope: &FitScope,
    ) -> Result<FitOutcome<Option<AxisPanelPlan>>> {
        let secondary_reference = self
            .borrowed_ref()
            .map(|source| &source.axis)
            .filter(|reference| matches!(reference, AxisRef::Secondary { .. }));
        let geometry = if let Some(reference) = secondary_reference {
            self.measure_borrowed_secondary(
                panel, supplier, reference, request, operation, owner_path, scope,
            )
        } else if supplier
            .axes
            .as_ref()
            .is_none_or(|axes| !axes.component_visible[source_side])
        {
            return Ok(FitOutcome::Measured(None));
        } else {
            let source_capture = supplier
                .borrowed_axes
                .as_deref()
                .and_then(|pair| pair[source_side].as_ref());
            self.measure_borrowed(
                panel,
                &supplier.layout,
                source_side,
                source_capture,
                request,
                operation,
                owner_path,
                scope,
            )
        };
        fit::outcome(geometry)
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

pub(super) type PlotGridEntry = (usize, Option<crate::layout::panel::GridPlan>);

fn resolve_borrowed_step<'a>(
    placements: &'a super::placement::Placements,
    step: &crate::layout::PanelStep,
    named_index: &mut Option<std::collections::HashMap<&'a str, usize>>,
) -> Result<usize> {
    match step {
        crate::layout::PanelStep::Named(name) => {
            let index = match named_index.as_ref() {
                Some(index) => index,
                None => named_index.insert(placements.build_name_index()?),
            };
            index
                .get(name.as_str())
                .copied()
                .ok_or_else(|| super::placement::Placements::unknown_name_error(name))
        }
        other => placements.resolve_step(other),
    }
}

enum ResolvedBorrowedPlot<'a> {
    Canvas {
        level: usize,
        index: usize,
    },
    Facet {
        level: usize,
        index: usize,
        key: &'a crate::layout::FacetCell,
    },
    Inset {
        plot_id: crate::orchestrator::registration::PlotOccurrenceId,
        root_level: usize,
    },
}

fn resolve_borrowed_path<'src, 'path>(
    plots: &[PlotRegistration<'_>],
    nodes: &[super::CanvasNodeMeta<'src>],
    topologies: &[crate::orchestrator::root::PreparedCanvasTopology],
    insets: &crate::orchestrator::insets::PreparedInsets,
    start_level: usize,
    steps: &'path [crate::layout::PanelStep],
    named_indices: &mut [Option<std::collections::HashMap<&'src str, usize>>],
) -> Result<ResolvedBorrowedPlot<'path>> {
    use crate::layout::PanelStep;
    let mut current = start_level;
    let mut step_idx = 0usize;
    while step_idx < steps.len() {
        crate::operation::check()?;
        let step = &steps[step_idx];
        if matches!(step, PanelStep::Inset(_)) {
            return Err(Error::Data(
                "path requires a placed Plot before an inset step".into(),
            ));
        }
        let index = resolve_borrowed_step(
            &nodes[current].canvas.placements,
            step,
            &mut named_indices[current],
        )?;
        if step_idx + 1 == steps.len() {
            return Ok(ResolvedBorrowedPlot::Canvas {
                level: current,
                index,
            });
        }
        let next = &steps[step_idx + 1];
        let suffix = &steps[step_idx + 1..];
        if let Some(grid) = super::row_facets::topology(topologies[current].slots[index].as_ref()) {
            let [PanelStep::Facet(key), tail @ ..] = suffix else {
                return Err(Error::Data(
                    "a row-faceted Plot requires one terminal facet key".into(),
                ));
            };
            if tail.is_empty() {
                return Ok(ResolvedBorrowedPlot::Facet {
                    level: current,
                    index,
                    key,
                });
            }
            let id = registered_facet(plots, grid, key)?.ok_or_else(|| {
                Error::Data("no occupied facet panel for this original key".into())
            })?;
            return borrowed_inset(plots, insets, id, tail);
        }
        if matches!(next, PanelStep::Inset(_))
            || matches!(
                suffix,
                [
                    PanelStep::Matrix(..) | PanelStep::Marginal(_) | PanelStep::UpsetAttribute(_),
                    PanelStep::Inset(_),
                    ..
                ]
            )
        {
            let Some(CanvasAnchor::Plot(id)) = &topologies[current].slots[index] else {
                return Err(Error::Data("inset path requires a placed Plot".into()));
            };
            return borrowed_inset(plots, insets, id, suffix);
        }
        let Some(child_level) = nodes[current].children.get(index).copied().flatten() else {
            return Err(Error::Data(
                if matches!(
                    next,
                    PanelStep::Facet(_)
                        | PanelStep::Matrix(_, _)
                        | PanelStep::Marginal(_)
                        | PanelStep::UpsetAttribute(_)
                ) {
                    "subpaths (facets, matrix cells, or marginal regions) are not supported"
                } else {
                    "path step does not name a nested Canvas"
                }
                .into(),
            ));
        };
        current = child_level;
        step_idx += 1;
    }
    Err(Error::Data("requires a non-empty Canvas panel path".into()))
}

fn registered_facet<'a>(
    plots: &[PlotRegistration<'_>],
    grid: &'a crate::orchestrator::root::PreparedFacetTopology,
    key: &crate::layout::FacetCell,
) -> Result<Option<&'a crate::orchestrator::registration::PlotOccurrenceId>> {
    for (_, id) in &grid.producers {
        crate::operation::check()?;
        if plots[id.slot].scope.numeric_owner.original_facet.as_ref() == Some(key) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// A composition can borrow from a Plot directly. Use its actual producers
/// and registered children, including sparse inset declaration slots.
pub(crate) fn borrowed_plot_slot(
    plots: &[PlotRegistration<'_>],
    composition: &crate::orchestrator::root::PreparedComposition,
    insets: &crate::orchestrator::insets::PreparedInsets,
    path: &crate::layout::PanelPath,
    fail: &impl Fn(&str) -> Error,
) -> Result<usize> {
    use crate::{layout::PanelStep, orchestrator::root::PreparedComposition};
    let (id, tail) = match (composition, path.steps()) {
        (PreparedComposition::Single { plot_id }, steps) => (plot_id, steps),
        (PreparedComposition::Facets(grid), [PanelStep::Facet(key), tail @ ..]) => {
            key.require_raw_levels("borrowed axis")?;
            let id = registered_facet(plots, grid, key)?
                .ok_or_else(|| fail("no occupied facet panel for this original key"))?;
            (id, tail)
        }
        _ => return Err(fail("requires a single occupied panel")),
    };
    if tail.is_empty() {
        return Ok(id.slot);
    }
    borrowed_inset(plots, insets, id, tail)?.source_slot(plots, &[], fail)
}

fn borrowed_inset<'a>(
    plots: &[PlotRegistration<'_>],
    insets: &crate::orchestrator::insets::PreparedInsets,
    parent_id: &crate::orchestrator::registration::PlotOccurrenceId,
    mut inset_steps: &'a [crate::layout::PanelStep],
) -> Result<ResolvedBorrowedPlot<'a>> {
    use crate::layout::PanelStep;
    let mut current = parent_id.clone();
    let mut root_level = None;
    loop {
        crate::operation::check()?;
        let (level, tail) = match inset_steps {
            [region @ (PanelStep::Matrix(..)
            | PanelStep::Marginal(_)
            | PanelStep::UpsetAttribute(_)), PanelStep::Inset(slot), rest @ ..] => {
                let (level, native) = insets.region_level(&current, plots, region, *slot)?;
                (level, if native { rest } else { &inset_steps[1..] })
            }
            [PanelStep::Inset(slot), rest @ ..] => {
                let level = insets.root_level(&current, *slot).ok_or_else(|| {
                    Error::Data(
                        format!("path has no actual inset panel at declaration slot {slot}").into(),
                    )
                })?;
                (level, rest)
            }
            _ => break,
        };
        root_level.get_or_insert(level);
        let child = &insets.levels[level];
        if let Some(grid) = child.facets() {
            let Some((PanelStep::Facet(key), rest)) = tail.split_first() else {
                return Err(Error::Data(
                    "row-faceted inset requires an occupied facet key".into(),
                ));
            };
            key.require_raw_levels("borrowed axis")?;
            current = registered_facet(plots, grid, key)?
                .ok_or_else(|| Error::Data("no occupied facet panel for this original key".into()))?
                .clone();
            inset_steps = rest;
        } else {
            current = child.single_id().clone();
            inset_steps = tail;
        }
    }
    if !inset_steps.is_empty() {
        if plots[current.slot].source.has_facets() {
            return Err(Error::Data(
                "only an inset step may follow an occupied facet key".into(),
            ));
        }
        return Err(Error::Data(
            "subpaths into non-Canvas panels are not supported".into(),
        ));
    }
    Ok(ResolvedBorrowedPlot::Inset {
        plot_id: current,
        root_level: root_level.expect("inset root level"),
    })
}

impl ResolvedBorrowedPlot<'_> {
    // Only direct sibling plots are available in the early local pass.
    fn defer(self, level: usize, insets: &mut crate::orchestrator::insets::PreparedInsets) -> bool {
        match self {
            Self::Canvas { level: source, .. } => source != level,
            Self::Facet { .. } => true,
            Self::Inset { root_level, .. } => {
                insets.require_inset_root(root_level);
                true
            }
        }
    }

    fn validate(
        &self,
        plots: &[PlotRegistration<'_>],
        topologies: &[crate::orchestrator::root::PreparedCanvasTopology],
        reference: &AxisRef,
        minor_label: Option<&str>,
        fail: &impl Fn(&str) -> Error,
    ) -> Result<BorrowedAxisTarget> {
        let registered = &plots[self.source_slot(plots, topologies, fail)?];
        let side = crate::layout::panel::validate_borrowed_axis_source(
            registered.source,
            registered,
            reference,
            minor_label,
            fail,
        )?;
        Ok(BorrowedAxisTarget {
            source_slot: registered.scope.id.slot,
            side,
        })
    }

    fn source_slot(
        &self,
        plots: &[PlotRegistration<'_>],
        topologies: &[crate::orchestrator::root::PreparedCanvasTopology],
        fail: &impl Fn(&str) -> Error,
    ) -> Result<usize> {
        let lookup = |id: &crate::orchestrator::registration::PlotOccurrenceId| {
            plots
                .get(id.slot)
                .filter(|plot| plot.scope.id == *id)
                .ok_or_else(|| fail("target Plot has no prepared registration"))
        };
        let registered = match *self {
            Self::Canvas { level, index } => match &topologies[level].slots[index] {
                Some(CanvasAnchor::Plot(id)) => lookup(id)?,
                Some(CanvasAnchor::Facets(_)) => {
                    return Err(fail("a row-faceted Plot requires a specific facet key"))
                }
                _ => return Err(fail("target panel must be a placed Plot")),
            },
            Self::Facet { level, index, key } => {
                let topology = super::row_facets::topology(topologies[level].slots[index].as_ref())
                    .ok_or_else(|| fail("missing row-faceted Plot registration"))?;
                let id = registered_facet(plots, topology, key)?
                    .ok_or_else(|| fail("no occupied facet panel for this original key"))?;
                lookup(id)?
            }
            Self::Inset { ref plot_id, .. } => lookup(plot_id)?,
        };
        Ok(registered.scope.id.slot)
    }
}

impl Canvas {
    pub(super) fn measure_plot_grid_lines<'a>(
        &self,
        root: CanvasScope<'a, '_>,
        supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult>,
    ) -> Result<FitOutcome<Vec<PlotGridEntry>>> {
        let entries = &root.canvas_topology().plot_grid_lines;
        let mut out = Vec::new();
        fit::reserve(&mut out, entries.len(), "Canvas Plot GridLines")?;
        for &dest_index in entries {
            crate::operation::check()?;
            let registered = root.canvas_plot(dest_index).ok_or_else(|| {
                Error::Render("Canvas GridLines target Plot registration missing".into())
            })?;
            let target_result = supplier(registered.scope.id.slot).ok_or_else(|| {
                Error::Render("Canvas GridLines target Plot was not measured".into())
            })?;
            let target_axes = target_result.axes.as_ref().ok_or_else(|| {
                Error::Render("Canvas GridLines target Plot is missing measured axes".into())
            })?;
            let address = self
                .placements
                .owner_container_address_prefixed(&root.prefix_address(), dest_index)?;
            let label = self
                .placements
                .owner_label_prefixed(&root.prefix_path(), dest_index);
            let scope = FitScope::new(&address, 0);
            let theme = TextRequestContext::new(&registered.appearance, &root.text);
            let outcome = fit::outcome(crate::layout::panel::build_plot_grid_lines(
                registered.source.grid_lines_spec(),
                |index| registered.source.grid_line_input(index),
                &registered
                    .policy
                    .grid_lines
                    .as_deref()
                    .expect("prepared Canvas grids")
                    .sources,
                target_axes,
                &supplier,
                &theme,
                || registered.axis_numeric_binding(root.operation()),
                &scope,
            ))
            .map_err(|error| error.with_prefix(&format!("Canvas {label} GridLines")))?;
            match outcome {
                FitOutcome::Measured(plan) => out.push((dest_index, plan)),
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            }
        }
        Ok(FitOutcome::Measured(out))
    }

    pub(super) fn measure_axes<'a>(
        &self,
        root: CanvasScope<'_, '_>,
        cells: &[Option<PixelRect>],
        supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult>,
        round: &mut FeedbackRound,
        content_sizing: bool,
    ) -> Result<FitOutcome<Vec<AxisPanel>>> {
        let mut axes = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let Some(source) = self.placements.axis(index) else {
                continue;
            };
            let address = source.address(
                &self
                    .placements
                    .owner_container_address_prefixed(&root.prefix_address(), index)?,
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
            let Some(CanvasAnchor::Axis(anchor)) = &root.canvas_topology().slots[index] else {
                unreachable!("independent axis source prepared before allocation")
            };
            let origin = self.placements.owner_origin(index);
            let owner_path = self
                .placements
                .owner_path_prefixed(&root.prefix_path(), index);
            let label = self
                .placements
                .owner_label_prefixed(&root.prefix_path(), index);
            let outcome = match anchor {
                PreparedAxisAnchor::Standalone(categories) => source.plan(
                    root,
                    (origin, axis_numeric_scope(root.level_id(), index)?, &label),
                    &owner_path,
                    inset,
                    intrinsic.range,
                    categories,
                    &scope,
                )?,
                PreparedAxisAnchor::Borrowed(target) => {
                    let measured = supplier(target.source_slot).ok_or_else(|| {
                        Error::Render("borrowed axis source Plot was not measured".into())
                    })?;
                    source
                        .plan_borrowed(
                            &root.request(),
                            &root.operation,
                            &owner_path,
                            inset,
                            measured,
                            target.side,
                            &scope,
                        )
                        .map_err(|error| {
                            error.with_prefix(&format!(
                                "Canvas {label} {} axis",
                                source.side.as_str()
                            ))
                        })?
                }
            };
            let plan = match outcome {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            if let Some(axis) = &plan {
                let bands = axis.requirements(round)?;
                if let Some(request) =
                    round.request_axis_panel_gutters(&address, bands, content_sizing, axis)?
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

pub(super) fn resolve_all_borrowed_references<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    plots: &mut [PlotRegistration<'_>],
    topologies: &mut [crate::orchestrator::root::PreparedCanvasTopology],
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    pending_refs: &[(Vec<usize>, Vec<usize>)],
) -> Result<()> {
    let has_rails = plots
        .iter()
        .any(|plot| plot.source.borrowed_rulers().next().is_some());
    if !has_rails
        && pending_refs
            .iter()
            .all(|(borrowed, grids)| borrowed.is_empty() && grids.is_empty())
    {
        return Ok(());
    }
    let mut named_indices: Vec<Option<std::collections::HashMap<&'src str, usize>>> = Vec::new();
    crate::data::source::reserve_source(&mut named_indices, nodes.len())?;
    named_indices.resize_with(nodes.len(), || None);
    for (level, (borrowed_axes, grid_plots)) in pending_refs.iter().enumerate() {
        if has_rails {
            resolve_level_rails(nodes, level, plots, topologies, insets, &mut named_indices)?;
        }
        if !borrowed_axes.is_empty() {
            resolve_level_borrowed_axes(
                nodes,
                level,
                plots,
                topologies,
                insets,
                borrowed_axes,
                &mut named_indices,
            )?;
        }
        if !grid_plots.is_empty() {
            resolve_level_plot_grid_lines(
                nodes,
                level,
                plots,
                topologies,
                insets,
                grid_plots,
                &mut named_indices,
            )?;
        }
    }
    Ok(())
}

// Final placements borrow from the actual base. Editable slot placements
// start at the Canvas level that owns the placement, just like grid rulers.
pub(super) fn check_placement_axes(
    nodes: &[super::CanvasNodeMeta<'_>],
    science: &super::CanvasScience<'_>,
    axes: &[&AxisSource],
) -> Result<()> {
    let mut names = Vec::new();
    let mut check = |level, axis: &AxisSource, path: &crate::layout::PanelPath| {
        let reference = axis.borrowed_ref().expect("borrowed placement axis");
        let prefix = format!(
            "Axis::from_panel({:?}, {:?})",
            reference.path, reference.axis
        );
        if names.is_empty() {
            crate::data::source::reserve_source(&mut names, nodes.len())?;
            names.resize_with(nodes.len(), || None);
        }
        let resolved = resolve_borrowed_path(
            &science.plots,
            nodes,
            &science.topologies,
            &science.insets,
            level,
            path.steps(),
            &mut names,
        )
        .map_err(|error| error.with_prefix(&prefix))?;
        resolved.validate(
            &science.plots,
            &science.topologies,
            &reference.axis,
            axis.minor_only.then_some("Ticks::minor"),
            &|message| Error::Data(format!("{prefix}: {message}").into()),
        )?;
        Ok(())
    };
    for (level, node) in nodes.iter().enumerate() {
        let external = if level == 0 { axes } else { &[] };
        let local = node
            .canvas
            .placements
            .free_placements()
            .filter_map(|(_, _, item)| item.borrowed_axis());
        for axis in local.chain(external.iter().copied()) {
            check(
                level,
                axis,
                &axis.borrowed_ref().expect("borrowed placement axis").path,
            )?;
        }
    }
    crate::recipe::figure::check_floats(&science.plots, |axis, path| check(0, axis, path))
}

fn capture_ruler(
    plots: &mut [PlotRegistration<'_>],
    axis: &AxisSource,
    target: BorrowedAxisTarget,
) -> Result<()> {
    if axis.visible {
        let reference = &axis.borrowed_ref().expect("borrowed ruler").axis;
        if matches!(reference, AxisRef::Secondary { .. }) {
            plots[target.source_slot]
                .policy
                .request_secondary(reference)?;
        } else {
            plots[target.source_slot].policy.borrowed_axes[target.side] = true;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Canvas slots and Plot rails resolve against the same nested topology and inset forest"
)]
fn resolve_ruler<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    level: usize,
    plots: &mut [PlotRegistration<'_>],
    topologies: &mut [crate::orchestrator::root::PreparedCanvasTopology],
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    named_indices: &mut [Option<std::collections::HashMap<&'src str, usize>>],
    axis: &AxisSource,
    prefix: impl Fn() -> String,
) -> Result<BorrowedAxisTarget> {
    let reference = axis.borrowed_ref().expect("borrowed ruler");
    let fail = |message: &str| Error::Data(format!("{}: {message}", prefix()).into());
    let steps = reference.path.steps();
    if steps.is_empty() {
        return Err(fail("requires a Canvas panel anchor, not root"));
    }
    let resolved = resolve_borrowed_path(
        plots,
        nodes,
        topologies,
        insets,
        level,
        steps,
        named_indices,
    )
    .map_err(|error| match error {
        Error::Data(diagnostic) => Error::Data(diagnostic.with_prefix(&prefix())),
        other => other,
    })?;
    let target = resolved.validate(
        plots,
        topologies,
        &reference.axis,
        axis.minor_only.then_some("Ticks::minor"),
        &fail,
    )?;
    topologies[level].cross_level_borrows |= resolved.defer(level, insets);
    capture_ruler(plots, axis, target)?;
    Ok(target)
}

fn local_ruler(
    plots: &mut [PlotRegistration<'_>],
    slot: usize,
    siblings: std::ops::Range<usize>,
    axis: &AxisSource,
) -> Result<BorrowedAxisTarget> {
    let reference = axis.borrowed_ref().expect("borrowed ruler");
    let host = &plots[slot];
    let fail = |message: &str| {
        Error::Data(
            format!(
                "Plot rail Axis::from_panel({:?}, {:?}) at {:?}: {message}",
                reference.path,
                reference.axis,
                host.scope.panel_path()
            )
            .into(),
        )
    };
    let source_slot = BorrowedAxisTarget::local_slot(plots, slot, siblings, &reference.path)
        .map_err(|err| match err {
            Error::Data(diagnostic) => fail(diagnostic.message()),
            other => other,
        })?;
    let supplier = &plots[source_slot];
    let side = crate::layout::panel::validate_borrowed_axis_source(
        supplier.source,
        supplier,
        &reference.axis,
        axis.minor_only.then_some("Ticks::minor"),
        &fail,
    )?;
    let target = BorrowedAxisTarget { source_slot, side };
    capture_ruler(plots, axis, target)?;
    Ok(target)
}

pub(crate) fn resolve_standalone_rails(plots: &mut [PlotRegistration<'_>]) -> Result<()> {
    for slot in 0..plots.len() {
        let source = plots[slot].source;
        if source.borrowed_rulers().next().is_some() {
            let targets = crate::data::source::collect_source(
                source
                    .selected_rulers(
                        plots[slot]
                            .scope
                            .numeric_owner
                            .original_facet
                            .clone()
                            .as_ref(),
                    )
                    .map(|axis| local_ruler(plots, slot, 0..plots.len(), axis)),
            )?;
            plots[slot].policy.rail_targets = targets.into_boxed_slice();
        }
    }
    Ok(())
}

/// A rail on an inset uses the namespace of its containing Canvas, while
/// the empty path always identifies the plot that declares the rail.
fn resolve_level_rails<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    level: usize,
    plots: &mut [PlotRegistration<'_>],
    topologies: &mut [crate::orchestrator::root::PreparedCanvasTopology],
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    named_indices: &mut [Option<std::collections::HashMap<&'src str, usize>>],
) -> Result<()> {
    let mut stack = Vec::new();
    for anchor in 0..topologies[level].slots.len() {
        let Some(entry) = &topologies[level].slots[anchor] else {
            continue;
        };
        let Some(siblings) = entry.plot_slots() else {
            continue;
        };
        crate::layout::fit::reserve_growth(&mut stack, siblings.len(), "rail hosts")?;
        stack.extend(
            siblings
                .clone()
                .rev()
                .map(|slot| (slot, None, siblings.clone())),
        );
        while let Some((slot, inset_root, siblings)) = stack.pop() {
            crate::operation::check()?;
            let source = plots[slot].source;
            let mut targets = Vec::new();
            let key = plots[slot]
                .scope
                .numeric_owner
                .original_facet
                .clone()
                .filter(|_| source.has_facets());
            for axis in source.selected_rulers(key.as_ref()) {
                let reference = axis.borrowed_ref().expect("borrowed ruler");
                let target = if matches!(
                    reference.path.steps(),
                    [] | [crate::layout::PanelStep::Facet(_)]
                ) {
                    local_ruler(plots, slot, siblings.clone(), axis)?
                } else {
                    let owner = plots[slot].scope.panel_path();
                    resolve_ruler(
                        nodes,
                        level,
                        plots,
                        topologies,
                        insets,
                        named_indices,
                        axis,
                        || {
                            format!(
                                "Plot rail Axis::from_panel({:?}, {:?}) at {owner:?}",
                                reference.path, reference.axis
                            )
                        },
                    )?
                };
                if source.has_facets() && target.source_slot != slot {
                    topologies[level].cross_level_borrows = true;
                }
                if let Some(root) = inset_root.filter(|_| slot != target.source_slot) {
                    // Inset hosts must finish inside this level's rollback boundary.
                    insets.require_inset_root(root);
                    topologies[level].cross_level_borrows = true;
                }
                crate::layout::fit::reserve_growth(&mut targets, 1, "borrowed rail targets")?;
                targets.push(target);
            }
            plots[slot].policy.rail_targets = targets.into_boxed_slice();
            for &child in insets.roots_for(&plots[slot].scope.id).iter().rev() {
                let slots = insets.levels[child].slots();
                crate::layout::fit::reserve_growth(
                    &mut stack,
                    slots.len(),
                    "rail inset producers",
                )?;
                stack.extend(
                    slots
                        .clone()
                        .rev()
                        .map(|slot| (slot, Some(inset_root.unwrap_or(child)), slots.clone())),
                );
            }
        }
    }
    Ok(())
}

/// Resolve and validate every [`Axis::from_panel`](crate::coordinates::Axis::from_panel)
/// declaration at one Canvas level against the full prepared nested topology.
fn resolve_level_borrowed_axes<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    level: usize,
    plots: &mut [PlotRegistration<'_>],
    topologies: &mut [crate::orchestrator::root::PreparedCanvasTopology],
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    destinations: &[usize],
    named_indices: &mut [Option<std::collections::HashMap<&'src str, usize>>],
) -> Result<()> {
    let node = &nodes[level];
    let canvas = node.canvas;
    for &destination in destinations {
        crate::operation::check()?;
        let axis_source = canvas
            .placements
            .axis(destination)
            .expect("collected borrowed axis destination");
        let reference = axis_source
            .borrowed_ref()
            .expect("collected borrowed axis source");
        let prefix = || {
            format!(
                "Axis::from_panel({:?}, {:?}) at {}",
                reference.path,
                reference.axis,
                canvas
                    .placements
                    .owner_label_prefixed(&node.prefix_path, destination),
            )
        };
        let target = resolve_ruler(
            nodes,
            level,
            plots,
            topologies,
            insets,
            named_indices,
            axis_source,
            prefix,
        )?;
        topologies[level].slots[destination] =
            Some(CanvasAnchor::Axis(PreparedAxisAnchor::Borrowed(target)));
    }
    Ok(())
}

/// Resolve and validate every Plot-attached [`crate::coordinates::GridLines`]
/// component at one Canvas level against the full prepared nested topology.
fn resolve_level_plot_grid_lines<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    level: usize,
    plots: &mut [PlotRegistration<'_>],
    topologies: &mut [crate::orchestrator::root::PreparedCanvasTopology],
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    destinations: &[usize],
    named_indices: &mut [Option<std::collections::HashMap<&'src str, usize>>],
) -> Result<()> {
    let mut direct = Vec::new();
    crate::data::source::reserve_source(&mut direct, destinations.len())?;
    let mut cross_level = false;
    for &destination in destinations {
        crate::operation::check()?;
        let siblings = topologies[level].slots[destination]
            .as_ref()
            .and_then(CanvasAnchor::plot_slots)
            .ok_or_else(|| {
                Error::Render("Canvas GridLines target Plot has no prepared registration".into())
            })?;
        let facet = plots[siblings.start].source.has_facets();
        for slot in siblings.clone() {
            let deferred = PreparedPlotGridLines::prepare(
                plots,
                slot,
                siblings.clone(),
                !facet,
                |plots, path| {
                    let resolved = resolve_borrowed_path(
                        plots,
                        nodes,
                        topologies,
                        insets,
                        level,
                        path.steps(),
                        named_indices,
                    )?;
                    let slot = resolved.source_slot(plots, topologies, &|message| {
                        Error::Data(message.to_owned().into())
                    })?;
                    cross_level |= resolved.defer(level, insets);
                    Ok(slot)
                },
            )?;
            cross_level |= facet && deferred;
        }
        if !facet {
            direct.push(destination);
        }
    }
    let topology = &mut topologies[level];
    topology.plot_grid_lines = direct;
    topology.cross_level_borrows |= cross_level;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinates::{Axis as PublicAxis, AxisOptions, MajorTicks};
    use crate::text::{TextLayout, TextRotation};
    use crate::{NumericFormat, Text, Theme};

    #[test]
    fn independent_axes_converge_across_odd_quantum_endpoints_and_lattice_transitions() -> Result<()>
    {
        // (a) Theme::science() uses 14px ticks, yielding odd 1/1024px glyph
        // quanta even on 2048-upem fonts such as DejaVu Sans (14 * 1024 / 2048 = 7).
        let science = Theme::science();
        let rot90 = TextLayout::default().rotation(TextRotation::degrees(90.0)?);
        let rot_neg90 = TextLayout::default().rotation(TextRotation::degrees(-90.0)?);
        let labels = [
            Text::new("t1"),
            Text::new("01:30"),
            Text::math("t_1"),
            Text::new("01:30").layout(rot90),
            Text::new("01:30").layout(rot_neg90),
        ];
        for label in &labels {
            let ticks = MajorTicks::exact([(0.0, label.clone()), (1.0, label.clone())]);
            let axes = [
                PublicAxis::left((0.0, 1.0))?.major(ticks.clone()),
                PublicAxis::right((0.0, 1.0))?.major(ticks.clone()),
                PublicAxis::bottom((0.0, 1.0))?.major(ticks.clone()),
                PublicAxis::top((0.0, 1.0))?.major(ticks),
            ];
            for axis in axes {
                Canvas::grid(1, 1)?
                    .panel(0, 0, axis.clone())?
                    .theme(science.clone())
                    .render()?;
                Canvas::grid(1, 1)?
                    .size(400, 400)
                    .panel(0, 0, axis)?
                    .theme(science.clone())
                    .render()?;
            }
        }

        // (b) Automatic independent axis across a dense-overhanging to
        // coarse-interior lattice boundary under default publication theme.
        let axis = PublicAxis::bottom((900.0, 1300.0))?
            .options(AxisOptions::new().format(Some(NumericFormat::from_specifier(".3s")?)));
        Canvas::grid(1, 1)?
            .size(230, 200)
            .panel(0, 0, axis)?
            .render()?;
        Ok(())
    }
}
