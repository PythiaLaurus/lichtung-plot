//! Prepared axis sources own scientific coordinates, not authored policies.

use crate::layout::{
    AuthoredAxisSpec, AxisSide, AxisTick, DisplayTick, RangePolicy, RangeProvenance,
};
use crate::{coordinates::AxisScale, Error, Text};

#[derive(Debug, Clone, Copy)]
pub(crate) struct DisplayExtent {
    pub(crate) lower: f64,
    pub(crate) upper: f64,
}

impl DisplayExtent {
    pub(crate) const fn pair(self) -> (f64, f64) {
        (self.lower, self.upper)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum AxisSlot {
    Pair(AxisSide),
    MatrixVariable(usize),
    MatrixDiagonalDensity(usize),
    MarginalCentral(AxisSide),
    MarginalStripDensity(MarginalStrip),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum MarginalStrip {
    Top,
    Right,
}

#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "the closed native axes owner retains its fixed source arrays by value"
)]
pub(crate) enum PreparedAxesOwner {
    Pair(PreparedAxes),
    Matrix {
        variables: Vec<PreparedAxisSource>,
        diagonal_density: Vec<PreparedAxisSource>,
    },
    Marginal {
        central: [PreparedAxisSource; 2],
        strip_density: [PreparedAxisSource; 2],
    },
}

#[derive(Debug)]
pub(crate) struct PreparedAxes {
    pub(crate) sources: [PreparedAxisSource; 2],
}

impl PreparedAxesOwner {
    pub(crate) fn matrix(&self) -> Option<(&[PreparedAxisSource], &[PreparedAxisSource])> {
        match self {
            Self::Matrix {
                variables,
                diagonal_density,
            } => Some((variables, diagonal_density)),
            _ => None,
        }
    }

    pub(crate) fn coordinate(&self) -> Option<&Self> {
        match self {
            Self::Pair(_) | Self::Marginal { .. } => Some(self),
            Self::Matrix { .. } => None,
        }
    }

    pub(crate) fn sources(&self) -> &[PreparedAxisSource; 2] {
        match self {
            Self::Pair(axes) => &axes.sources,
            Self::Marginal { central, .. } => central,
            Self::Matrix { .. } => unreachable!("Matrix has no single panel axis owner"),
        }
    }

    pub(crate) fn sources_mut(&mut self) -> &mut [PreparedAxisSource; 2] {
        match self {
            Self::Pair(axes) => &mut axes.sources,
            Self::Marginal { central, .. } => central,
            Self::Matrix { .. } => unreachable!("Matrix has no single panel axis owner"),
        }
    }

    pub(crate) fn axis<'a>(
        &'a self,
        source: &'a crate::builder::PlotDescription,
        side: usize,
    ) -> BaseAxisRef<'a> {
        self.axis_at(source, self.sources()[side].witness.slot)
    }

    pub(crate) fn axis_at<'a>(
        &'a self,
        source: &'a crate::builder::PlotDescription,
        slot: AxisSlot,
    ) -> BaseAxisRef<'a> {
        let (axis, intent) = match (self, slot) {
            (Self::Pair(axes), AxisSlot::Pair(side)) => (
                &axes.sources[usize::from(side == AxisSide::Left)],
                AxisIntentRef::Authored(match side {
                    AxisSide::Bottom => source.x_axis_spec(),
                    AxisSide::Left => source.y_axis_spec(),
                }),
            ),
            (Self::Marginal { central, .. }, AxisSlot::MarginalCentral(side)) => (
                &central[usize::from(side == AxisSide::Left)],
                AxisIntentRef::Authored(match side {
                    AxisSide::Bottom => source.x_axis_spec(),
                    AxisSide::Left => source.y_axis_spec(),
                }),
            ),
            (Self::Matrix { variables, .. }, AxisSlot::MatrixVariable(index)) => {
                let variable = source
                    .matrix_variables()
                    .and_then(|variables| variables.get_at(index))
                    .expect("prepared Matrix variable");
                (
                    &variables[index],
                    AxisIntentRef::MatrixVariable {
                        key: &variable.key,
                        format: source.matrix_tick_formats().get(&variable.key),
                    },
                )
            }
            (
                Self::Matrix {
                    diagonal_density, ..
                },
                AxisSlot::MatrixDiagonalDensity(index),
            ) => (&diagonal_density[index], AxisIntentRef::NativeAmplitude),
            (Self::Marginal { strip_density, .. }, AxisSlot::MarginalStripDensity(strip)) => (
                &strip_density[match strip {
                    MarginalStrip::Top => 0,
                    MarginalStrip::Right => 1,
                }],
                AxisIntentRef::NativeAmplitude,
            ),
            _ => unreachable!("axis slot belongs to its prepared native owner"),
        };
        BaseAxisRef {
            source: axis,
            intent,
        }
    }

    pub(crate) fn ranges(&self) -> [(f64, f64); 2] {
        self.sources()
            .each_ref()
            .map(|source| source.base_seed.expect("prepared axis display seed").pair())
    }

    pub(crate) fn logarithmic(&self) -> bool {
        matches!(
            self.sources()[0].witness.space,
            AxisSpace::Continuous(AxisScale::Log10)
        )
    }

    pub(crate) fn categories(&self, side: usize) -> Option<&PreparedCategorySource> {
        self.sources()[side].categories.as_ref()
    }

    pub(crate) fn label(&self, side: usize) -> Option<&Text> {
        self.sources()[side].label.get().and_then(Text::provided)
    }

    pub(crate) fn copy_label(&self, side: usize) -> Result<Option<Text>, Error> {
        self.label(side).map(Text::try_copy).transpose()
    }
}

impl super::PlotRegistration<'_> {
    /// Resolve the title once per scientific occurrence. Facets own their
    /// shared pair separately; only an explicit local title belongs to a cell.
    pub(crate) fn retain_axis_labels(&self, labels: [Option<&Text>; 2]) -> Result<(), Error> {
        let panel = self.scope.panel_path();
        let facet = self.scope.numeric_owner.original_facet.as_ref();
        for (side, (source, base)) in self.axes.sources().iter().zip(labels).enumerate() {
            let (local, visible) = if self.source.local_axis_overrides_spec().is_empty() {
                (None, true)
            } else {
                let (_, local, visible, _) =
                    self.source.effective_primary_axis_spec(side, facet, &panel);
                (local, visible)
            };
            let declared = self.source.kind() != crate::plots::PlotKind::Drawing
                || self.source.drawing_axes_spec().contains(
                    &[
                        crate::coordinates::AxisRef::X,
                        crate::coordinates::AxisRef::Y,
                    ][side],
                );
            let title = if !visible || !declared {
                Text::UNSET
            } else if let Some(local) = local {
                local
            } else if self.policy.axis_text.titles[side] {
                base.map_or(Ok(Text::UNSET), Text::try_copy)?
            } else {
                Text::UNSET
            };
            source
                .label
                .set(title)
                .map_err(|_| Error::Render("axis title already prepared".into()))?;
        }
        Ok(())
    }
}

pub(crate) fn prepare_axis_labels(
    registered: &super::PlotRegistration<'_>,
) -> Result<[Option<Text>; 2], Error> {
    registered
        .source
        .prepare_axis_labels(Some(&registered.policy.labels))
}

#[derive(Debug, Clone)]
pub(crate) enum AxisSpace {
    Categorical,
    Continuous(AxisScale),
}

#[derive(Debug)]
pub(crate) struct AxisSourceWitness {
    pub(crate) plot_id: super::PlotOccurrenceId,
    pub(crate) slot: AxisSlot,
    pub(crate) space: AxisSpace,
}

#[derive(Debug)]
pub(crate) struct PreparedAxisSource {
    pub(crate) witness: AxisSourceWitness,
    pub(crate) range_policy: RangePolicy,
    pub(crate) base_seed: Option<DisplayExtent>,
    pub(crate) base_provenance: RangeProvenance,
    pub(crate) categories: Option<PreparedCategorySource>,
    pub(crate) temporal: Option<crate::coordinates::time::PreparedTemporalAxis>,
    pub(crate) label: std::sync::OnceLock<Text>,
}

#[derive(Debug)]
pub(crate) struct PreparedCategorySource {
    pub(crate) raw: Vec<String>,
    pub(crate) keys: Vec<crate::data::RawKey>,
    pub(crate) source_displays: Vec<Option<String>>,
    pub(crate) ticks: Vec<AxisTick>,
}

pub(crate) fn prepare_axis_source(
    build: &super::PlotRegistrationBuild<'_>,
    slot: AxisSlot,
    seed: Option<DisplayExtent>,
    range_policy: RangePolicy,
    categories: Option<PreparedCategorySource>,
) -> Result<PreparedAxisSource, Error> {
    let authored = match slot {
        AxisSlot::Pair(side) | AxisSlot::MarginalCentral(side) => match side {
            AxisSide::Bottom => Some(build.source.x_axis_spec()),
            AxisSide::Left => Some(build.source.y_axis_spec()),
        },
        _ => None,
    };
    let temporal = match slot {
        AxisSlot::Pair(AxisSide::Bottom) => match &build.scope.temporal_axes[0] {
            Some(t) => Some(t.clone()),
            None => build.source.prepared_temporal_axis(0)?,
        },
        AxisSlot::Pair(AxisSide::Left) => match &build.scope.temporal_axes[1] {
            Some(t) => Some(t.clone()),
            None => build.source.prepared_temporal_axis(1)?,
        },
        _ => None,
    };
    let provenance =
        if authored.is_some_and(|axis| axis.window.is_some() || axis.temporal_window.is_some()) {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Automatic
        };
    let seed = if let Some(ref temporal_axis) = temporal {
        let (lower, upper) = temporal_axis.display_extent()?;
        Some(DisplayExtent { lower, upper })
    } else {
        seed
    };
    Ok(PreparedAxisSource {
        witness: AxisSourceWitness {
            plot_id: build.scope.id.clone(),
            slot,
            space: if categories.is_some() {
                AxisSpace::Categorical
            } else {
                AxisSpace::Continuous(
                    if matches!(slot, AxisSlot::Pair(AxisSide::Bottom))
                        && build.source.kind() == crate::plots::PlotKind::Forest
                    {
                        build.source.axis_scale_spec()
                    } else {
                        AxisScale::Linear
                    },
                )
            },
        },
        range_policy,
        base_seed: seed,
        base_provenance: provenance,
        categories,
        temporal,
        label: std::sync::OnceLock::new(),
    })
}

#[derive(Clone, Copy)]
pub(crate) enum AxisIntentRef<'a> {
    Authored(&'a AuthoredAxisSpec),
    MatrixVariable {
        key: &'a crate::data::RawKey,
        format: Option<&'a std::sync::Arc<crate::NumericFormat>>,
    },
    NativeAmplitude,
}

#[derive(Clone, Copy)]
pub(crate) struct BaseAxisRef<'a> {
    pub(crate) source: &'a PreparedAxisSource,
    pub(crate) intent: AxisIntentRef<'a>,
}

impl super::PlotRegistration<'_> {
    pub(crate) fn effective_ticks(
        &self,
        side: usize,
    ) -> (std::borrow::Cow<'_, AuthoredAxisSpec>, bool) {
        if self.source.local_axis_overrides_spec().is_empty() {
            let spec = if side == 0 {
                self.source.x_axis_spec()
            } else {
                self.source.y_axis_spec()
            };
            return (
                std::borrow::Cow::Borrowed(spec),
                self.policy.axis_text.tick_labels[side],
            );
        }
        let (spec, _, visible, _) = self.source.effective_primary_axis_spec(
            side,
            self.scope.numeric_owner.original_facet.as_ref(),
            &self.scope.panel_path(),
        );
        (
            std::borrow::Cow::Owned(spec),
            visible && self.policy.axis_text.tick_labels[side],
        )
    }
}

pub(crate) struct ExactTicksRef<'a> {
    pub(crate) raw: &'a [DisplayTick],
    pub(crate) log10: bool,
}

impl ExactTicksRef<'_> {
    pub(crate) fn tick(&self, index: usize) -> Result<(f64, &Text), Error> {
        let tick = &self.raw[index];
        let position = if self.log10 {
            if tick.position <= 0. {
                return Err(Error::Data(format!("x-axis explicit tick {index} position must be strictly positive on a logarithmic scale; got {}", tick.position).into()));
            }
            crate::numeric::log10(tick.position)?
        } else {
            tick.position
        };
        Ok((position, &tick.label))
    }
}

impl<'a> BaseAxisRef<'a> {
    pub(crate) const fn witness(&self) -> &'a AxisSourceWitness {
        &self.source.witness
    }

    pub(crate) const fn authored(&self) -> Option<&'a AuthoredAxisSpec> {
        match self.intent {
            AxisIntentRef::Authored(spec) => Some(spec),
            AxisIntentRef::MatrixVariable { .. } | AxisIntentRef::NativeAmplitude => None,
        }
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the base reader preserves the original prepared-seed boundary without adding an earlier validator"
    )]
    pub(crate) fn extent(&self) -> Result<DisplayExtent, Error> {
        Ok(self.source.base_seed.expect("prepared axis display seed"))
    }

    pub(crate) const fn provenance(&self) -> RangeProvenance {
        self.source.base_provenance
    }

    pub(crate) fn raw_window(&self) -> Option<&'a crate::layout::RawWindow> {
        self.authored().and_then(|spec| spec.window.as_ref())
    }

    pub(crate) fn can_expand(&self) -> bool {
        self.raw_window().is_none()
            && self
                .authored()
                .is_none_or(|spec| spec.temporal_window.is_none())
    }

    pub(crate) fn exact_ticks(&self) -> Option<ExactTicksRef<'a>> {
        self.exact_from(self.authored()?)
    }

    fn exact_from<'s>(&self, spec: &'s AuthoredAxisSpec) -> Option<ExactTicksRef<'s>> {
        Some(ExactTicksRef {
            raw: spec.exact_ticks.as_deref()?,
            log10: matches!(
                self.witness().space,
                AxisSpace::Continuous(AxisScale::Log10)
            ),
        })
    }
}

impl<'a> crate::orchestrator::assignment::AssignedAxisRef<'a> {
    /// A shared automatic domain still owns its local locator. Configured
    /// windows and truly anchored axes retain their complete endpoint sources.
    pub(crate) fn automatic_tick_frame(
        self,
        frame: Option<&crate::theme::FrameTheme>,
    ) -> Option<&crate::theme::FrameTheme> {
        frame.filter(|_| {
            self.domain.provenance != RangeProvenance::Configured
                && self.base.raw_window().is_none()
                && !matches!(
                    self.base.source.range_policy,
                    RangePolicy::AnchoredZero | RangePolicy::CategorySlots
                )
        })
    }

    pub(crate) fn semantic_inputs(self) -> crate::layout::AxisSemanticInputs {
        crate::layout::AxisSemanticInputs::new(
            self.base.intent,
            self.domain.provenance,
            match &self.base.source.witness.space {
                AxisSpace::Categorical => AxisScale::Linear,
                AxisSpace::Continuous(scale) => scale.clone(),
            },
            self.base.source.range_policy,
        )
    }

    pub(crate) fn layout_ticks(
        self,
        registered: &super::PlotRegistration<'_>,
        projection: &crate::layout::Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &crate::layout::fit::FitScope,
        binding: crate::numeric::source::NumericBinding<'a>,
    ) -> Result<crate::layout::NumericTickPlan, crate::layout::fit::PlanError> {
        let (spec, visible) = registered.effective_ticks(usize::from(side == AxisSide::Left));
        let local = (self.base.authored() != Some(&spec)).then_some(spec.as_ref());
        let mut ticks = self.layout_ticks_with_override(
            Vec::new(),
            projection,
            side,
            theme,
            scope,
            binding,
            local,
            visible,
        )?;
        if !visible {
            ticks.ticks.clear();
            ticks.temporal_context = None;
            ticks.numeric = None;
        }
        Ok(ticks)
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "dispatches temporal, nonlinear automatic, and linear axis tick placement with optional panel-local axis_in override and break filtering"
    )]
    pub(crate) fn layout_ticks_with_override(
        self,
        supplied: Vec<DisplayTick>,
        projection: &crate::layout::Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &crate::layout::fit::FitScope,
        binding: crate::numeric::source::NumericBinding<'a>,
        authored_override: Option<&crate::layout::panel::AuthoredAxisSpec>,
        tick_labels_visible: bool,
    ) -> Result<crate::layout::NumericTickPlan, crate::layout::fit::PlanError> {
        let shared_proj = self
            .domain
            .shared_tick_span
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(|span| projection.with_axis_span(side == AxisSide::Bottom, span));
        let eff_projection = shared_proj.as_ref().unwrap_or(projection);
        let authored = authored_override
            .unwrap_or_else(|| self.base.authored().expect("coordinate authored intent"));
        if let Some(temporal) = self.base.source.temporal.as_ref() {
            let (range, axis_ref, axis_name, span_pixels) = match side {
                AxisSide::Bottom => (
                    eff_projection.x_range(),
                    crate::coordinates::AxisRef::X,
                    "x-axis",
                    eff_projection.panel_box().width(),
                ),
                AxisSide::Left => (
                    eff_projection.y_range(),
                    crate::coordinates::AxisRef::Y,
                    "y-axis",
                    eff_projection.panel_box().height(),
                ),
            };
            let bounds = temporal.effective_bounds(range);
            if let Some(exact) = authored.temporal_exact_ticks.as_deref() {
                let ticks = temporal.validate_exact_ticks(exact, bounds, axis_name)?;
                return Ok(crate::layout::NumericTickPlan {
                    ticks,
                    source: crate::layout::TickSource::EXACT,
                    numeric: None,
                    temporal_context: None,
                });
            }
            if let Some(policy) = &authored.time_generation {
                policy.validate_for(temporal.kind, axis_name)?;
            }
            let source = crate::layout::TickSource::temporal(
                authored
                    .time_generation
                    .as_ref()
                    .is_none_or(crate::coordinates::TimeTicks::automatic_locator),
            );
            let generated = temporal.generate_ticks(
                axis_ref,
                binding,
                span_pixels,
                range,
                authored.time_generation.as_ref(),
                |candidate| {
                    if !tick_labels_visible {
                        return Ok(true);
                    }
                    crate::layout::panel::labels_fit_for_source(
                        &candidate.ticks,
                        eff_projection,
                        side,
                        theme,
                        source,
                    )
                },
            )?;
            if tick_labels_visible {
                generated.admit(theme, theme.tick_text_appearance(side), axis_name)?;
            }
            return Ok(crate::layout::NumericTickPlan {
                ticks: generated.ticks,
                source,
                numeric: None,
                temporal_context: generated.context_note,
            });
        }
        let proj_scale = match side {
            crate::layout::AxisSide::Bottom => eff_projection.x_scale(),
            crate::layout::AxisSide::Left => eff_projection.y_scale(),
        };
        let proj_breaks = match side {
            crate::layout::AxisSide::Bottom => eff_projection.x_breaks(),
            crate::layout::AxisSide::Left => eff_projection.y_breaks(),
        };
        let effective_exact = self.base.exact_from(authored);
        let has_effective_exact = effective_exact.is_some();
        if supplied.is_empty()
            && effective_exact.is_none()
            && proj_scale.is_nonlinear()
            && authored.generation.is_automatic()
        {
            let range = self.domain.extent.pair();
            let span_pixels = match side {
                crate::layout::AxisSide::Bottom => eff_projection.panel_box().width(),
                crate::layout::AxisSide::Left => eff_projection.panel_box().height(),
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "bounded positive pixel span hint"
            )]
            let max_ticks = ((span_pixels.max(0.0) / 80.0).floor() as usize).clamp(2, 8);
            let mut positions = proj_scale.automatic_ticks(range, max_ticks)?;
            positions.retain(|&v| !proj_breaks.iter().any(|b| b.contains_open(v)));
            if positions.is_empty() {
                positions.push(range.0);
                positions.push(range.1);
            }
            let (axis_ref, role) = match side {
                crate::layout::AxisSide::Bottom => (
                    crate::coordinates::AxisRef::X,
                    crate::formatting::NumericRole::XAxis,
                ),
                crate::layout::AxisSide::Left => (
                    crate::coordinates::AxisRef::Y,
                    crate::formatting::NumericRole::YAxis,
                ),
            };
            let origin = match self.domain.provenance {
                RangeProvenance::Automatic => crate::formatting::NumericRangeOrigin::Automatic,
                RangeProvenance::Configured => crate::formatting::NumericRangeOrigin::Explicit,
                RangeProvenance::Shared => crate::formatting::NumericRangeOrigin::ParentResolved,
            };
            let (labels, numeric) = if let Some(fmt) = authored.format.as_deref() {
                let set = crate::numeric::source::format_axis_tick_set(
                    binding,
                    role,
                    Some(&axis_ref),
                    range,
                    &proj_scale,
                    origin,
                    fmt,
                    &positions,
                    true,
                )?;
                set.admit_explanation(theme, &theme.typography.axes.tick_label)?;
                let labs = set.copy_labels()?;
                (labs, Some(crate::data::source::source_arc(set)?))
            } else {
                let labs = positions
                    .iter()
                    .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
                    .collect::<Result<Vec<_>, _>>()?;
                (labs, None)
            };
            let ticks = positions
                .into_iter()
                .zip(labels)
                .map(|(position, label)| crate::layout::DisplayTick::new(position, label))
                .collect();
            return Ok(crate::layout::NumericTickPlan {
                ticks,
                source: crate::layout::TickSource::SUPPLIED,
                numeric,
                temporal_context: None,
            });
        }
        let had_supplied = !supplied.is_empty();
        let mut plan = if let Some(ov) = authored_override {
            let axis_ref = match side {
                AxisSide::Bottom => crate::coordinates::AxisRef::X,
                AxisSide::Left => crate::coordinates::AxisRef::Y,
            };
            let span = match side {
                AxisSide::Bottom => eff_projection.panel_box().width(),
                AxisSide::Left => eff_projection.panel_box().height(),
            };
            let range = self.domain.extent.pair();
            crate::layout::layout_axis_ticks(
                effective_exact,
                &ov.generation,
                supplied,
                eff_projection,
                side,
                theme,
                scope,
                self.automatic_tick_frame(theme.axes.get_frame()),
                || {
                    Ok(Some(crate::numeric::source::AxisRequest::for_axis(
                        crate::numeric::source::NumericBinding {
                            plot_id: Some(&self.base.witness().plot_id),
                            ..binding
                        },
                        axis_ref.clone(),
                        ov.format.as_deref(),
                        &ov.generation,
                        range,
                        proj_scale.clone(),
                        self.domain.provenance,
                        Some(range),
                        span,
                    )))
                },
            )?
        } else {
            crate::layout::layout_axis_ticks(
                effective_exact,
                &authored.generation,
                supplied,
                eff_projection,
                side,
                theme,
                scope,
                self.automatic_tick_frame(theme.axes.get_frame()),
                || crate::numeric::source::AxisRequest::actual(binding, self, eff_projection, side),
            )?
        };
        if !proj_breaks.is_empty() && !had_supplied && !has_effective_exact {
            plan.ticks
                .retain(|t| !proj_breaks.iter().any(|b| b.contains_open(t.position)));
        }
        Ok(plan)
    }
}
