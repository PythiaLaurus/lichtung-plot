//! Prepared scientific coordinates and their occurrence-local axis bindings.

use crate::layout::{
    AuthoredAxisSpec, AxisSide, AxisTick, DisplayTick, RangePolicy, RangeProvenance,
};
use crate::{coordinates::AxisScale, Error, Text};

/// One witness per shared scientific quantity. A member without a declared
/// unit neither constrains the others nor bridges two conflicting declarations.
#[derive(Default)]
pub(crate) struct SharedUnit(Option<(String, crate::layout::PanelPath)>);

impl SharedUnit {
    pub(crate) fn include(
        &mut self,
        format: Option<&crate::NumericFormat>,
        scope: &super::Scope,
        context: &str,
    ) -> Result<(), Error> {
        let Some(unit) = format
            .and_then(|f| f.unit_reference())
            .filter(|u| !u.is_empty())
        else {
            return Ok(());
        };
        if let Some((prior, path)) = &self.0 {
            if prior != unit {
                return Err(Error::Data(
                    format!(
                        "{context} conflicting units {prior:?} at {path:?} and {unit:?} at {:?}",
                        scope.panel_path()
                    )
                    .into(),
                ));
            }
        } else {
            self.0 = Some((
                crate::data::source::copy_source_string(unit)?,
                scope.panel_path(),
            ));
        }
        Ok(())
    }

    pub(crate) fn include_primary(
        &mut self,
        panel: &super::PlotRegistrationBuild<'_>,
        side: usize,
    ) -> Result<(), Error> {
        let source = panel.source;
        let local;
        let spec = if source.local_axis_overrides_spec().is_empty() {
            [source.x_axis_spec(), source.y_axis_spec()][side]
        } else {
            let scope = &panel.scope;
            local = source
                .effective_primary_axis_spec(
                    side,
                    scope.numeric_owner.original_facet.as_ref(),
                    &scope.local_panel_path(),
                )
                .0;
            &local
        };
        self.include(
            spec.format.as_deref(),
            &panel.scope,
            ["shared x", "shared y"][side],
        )
    }
}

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

pub(crate) use crate::plots::marginal::MarginalStrip;

#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "the closed native axes owner retains its fixed source arrays by value"
)]
pub(crate) enum PreparedAxesOwner {
    Pair(PreparedAxes),
    Matrix {
        variables: Vec<Option<PreparedAxisSource>>,
        diagonal_density: Vec<Option<PreparedAxisSource>>,
    },
    Marginal {
        central: [PreparedAxisSource; 2],
        strip_density: [Option<PreparedAxisSource>; 2],
    },
}

#[derive(Debug)]
pub(crate) struct PreparedAxes {
    pub(crate) sources: [PreparedAxisSource; 2],
}

impl super::PlotRegistration<'_> {
    pub(crate) fn freezes_primary_axes(&self, projection: &crate::layout::Projection) -> bool {
        self.source.coordinates_spec().is_cartesian()
            && crate::layout::interior::InteriorRoute::classify(self.source.kind())
                .supports_primary_axis_components()
            && !projection.has_custom_coordinates()
    }

    pub(crate) fn component_axis_declared(&self, side: usize) -> bool {
        use crate::coordinates::AxisRef;
        match self.kind() {
            crate::plots::PlotKind::Indicator | crate::plots::PlotKind::Waffle => false,
            crate::plots::PlotKind::Drawing => self
                .source
                .drawing_axes_spec()
                .contains(&[AxisRef::X, AxisRef::Y][side]),
            _ => true,
        }
    }

    /// A Marginal supplies the measurement projection even to an axisless
    /// Drawing. Its other dimension still needs its own scientific domain.
    pub(crate) fn primary_has_domain(&self, side: usize) -> bool {
        match self.family.as_ref() {
            super::FamilyRef::Indicator(_) | super::FamilyRef::Waffle(_) => false,
            super::FamilyRef::Drawing(prepared) => {
                self.policy.linked_axes[side].is_some()
                    || [prepared.x_range, prepared.y_range][side].is_some()
                    || self.local_ticks(side).0.window.is_some()
            }
            _ => true,
        }
    }

    /// A Drawing's fallback pixel range can place artwork, but cannot
    /// supply an implicit domain for a scientific secondary ruler.
    pub(crate) fn secondary_has_domain(
        &self,
        reference: &crate::coordinates::AxisRef,
        secondary: &crate::coordinates::SecondaryAxis,
    ) -> bool {
        let side = usize::from(!secondary.side().is_horizontal());
        self.primary_has_domain(side)
            || (matches!(
                secondary.kind(),
                crate::coordinates::SecondaryAxisKind::Independent
            ) && (secondary.get_options().window.is_some()
                || self.secondary_temporal.contains_key(reference)
                || self.secondary_auto_ranges.contains_key(reference)
                || self.shared_secondary_ranges.contains_key(reference)))
    }

    pub(crate) fn component_axis_visible(&self, side: usize) -> bool {
        !matches!(
            self.kind(),
            crate::plots::PlotKind::Waffle
                | crate::plots::PlotKind::Waterfall
                | crate::plots::PlotKind::StageFunnel
                | crate::plots::PlotKind::Beeswarm
                | crate::plots::PlotKind::Drawing
                | crate::plots::PlotKind::Indicator
        ) || (self.component_axis_declared(side) && self.local_ticks(side).1)
    }

    pub(crate) fn supplies_minor_ticks(&self, side: usize) -> bool {
        self.axes.sources()[side].temporal.is_none()
            && self.axes.categories(side).is_none()
            && self.effective_ticks(side).0.minor_ticks.is_enabled()
    }

    /// A tree span is an input to every assignment, including legend probes
    /// and retained height measurements made before sibling allocation.
    pub(crate) fn has_tree_ticks(&self) -> bool {
        self.axes.coordinate().is_some_and(|axes| {
            axes.sources()
                .iter()
                .any(|axis| axis.tick_group().is_some_and(|group| group.cross_level))
        }) || self.shared_secondary_ranges.values().any(|entry| {
            entry
                .tick_group
                .as_ref()
                .is_some_and(|group| group.cross_level)
        })
    }
}

impl PreparedAxesOwner {
    pub(crate) fn matrix(&self) -> Option<&[Option<PreparedAxisSource>]> {
        match self {
            Self::Matrix { variables, .. } => Some(variables),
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
                    variables[index].as_ref().expect("active Matrix variable"),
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
            ) => (
                diagonal_density[index]
                    .as_ref()
                    .expect("active Matrix diagonal"),
                AxisIntentRef::NativeAmplitude,
            ),
            (Self::Marginal { strip_density, .. }, AxisSlot::MarginalStripDensity(strip)) => (
                strip_density[strip.slot()]
                    .as_ref()
                    .expect("selected native Marginal density axis"),
                AxisIntentRef::NativeAmplitude,
            ),
            _ => unreachable!("axis slot belongs to its prepared native owner"),
        };
        let intent = if let Some(group) = axis.tick_group() {
            AxisIntentRef::Authored(group.policy.primary())
        } else if let Some(local) = axis
            .canvas
            .as_ref()
            .and_then(|member| member.local.as_deref())
        {
            AxisIntentRef::Authored(&local.0)
        } else {
            intent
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

    /// The grouping domain of marks is independent of the tick domain.
    pub(crate) fn groups(&self, side: usize) -> Option<&PreparedCategorySource> {
        let axis = &self.sources()[side];
        axis.categories
            .as_ref()
            .or_else(|| axis.positions.as_ref().map(|p| &p.groups))
    }

    pub(crate) fn mark_projection(
        &self,
        projection: &crate::layout::Projection,
    ) -> Option<crate::layout::Projection> {
        self.sources().iter().enumerate().find_map(|(side, axis)| {
            let slots = &axis.positions.as_ref()?.slots;
            Some(projection.clone().with_position_slots(side, slots.clone()))
        })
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
        let panel = self.scope.local_panel_path();
        let facet = self.scope.numeric_owner.original_facet.as_ref();
        for (side, (source, base)) in self.axes.sources().iter().zip(labels).enumerate() {
            let (local, visible) = if self.source.local_axis_overrides_spec().is_empty() {
                (None, true)
            } else {
                let (_, local, visible, _) =
                    self.source.effective_primary_axis_spec(side, facet, &panel);
                (local, visible)
            };
            let title = if !visible || !self.component_axis_declared(side) {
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
    plot: &crate::builder::PlotDescription,
    plots: &[super::PlotRegistration<'_>],
) -> Result<[Option<Text>; 2], Error> {
    let policy = plots.first().map(|registered| &registered.policy.labels);
    plot.prepare_axis_labels(policy, |side| {
        if plot.text_layouts().ticks[side]
            .as_ref()
            .is_some_and(crate::text::TextLayout::hidden)
        {
            return false;
        }
        // Exact text bypasses the numeric formatter. A shared facet title
        // can omit its unit only if every visible tick owner supplies one.
        let supplies_unit = |spec: &AuthoredAxisSpec| {
            !spec.has_exact()
                && spec
                    .format
                    .as_deref()
                    .is_some_and(crate::NumericFormat::presents_unit)
        };
        if plots.is_empty() {
            return supplies_unit([plot.x_axis_spec(), plot.y_axis_spec()][side]);
        }
        let mut any_visible = false;
        for registered in plots {
            let (spec, visible) = registered.effective_ticks(side);
            if visible {
                if !supplies_unit(&spec) {
                    return false;
                }
                any_visible = true;
            }
        }
        any_visible
    })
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
    pub(crate) canvas: Option<CanvasAxisMember>,
    pub(crate) witness: AxisSourceWitness,
    pub(crate) range_policy: RangePolicy,
    pub(crate) base_seed: Option<DisplayExtent>,
    pub(crate) base_provenance: RangeProvenance,
    pub(crate) categories: Option<PreparedCategorySource>,
    pub(crate) positions: Option<Box<crate::plots::shared_x::positions::NativePositions>>,
    pub(crate) temporal: Option<crate::coordinates::time::PreparedTemporalAxis>,
    pub(crate) label: std::sync::OnceLock<Text>,
}

/// Direct members keep the resolved raw window even on a Forest axis whose
/// display seed is in exponents. Only a matching axis_in edit needs storage.
#[derive(Debug, Default)]
pub(crate) struct CanvasAxisMember {
    /// The mounted Canvas that declared this group, even for a tree path.
    pub(crate) level: usize,
    /// Unique within the coordinated Canvas batch, including all participating mounts.
    pub(crate) ordinal: usize,
    pub(crate) window: Option<crate::layout::RawWindow>,
    pub(crate) ticks:
        Option<std::sync::Arc<crate::orchestrator::shared_ticks::CanvasSharedTickGroup>>,
    pub(crate) local: Option<Box<(AuthoredAxisSpec, bool)>>,
}

/// Family preparation borrows the effective declaration; an inherited window
/// does not require cloning its exact ticks, breaks or formatting callbacks.
#[derive(Clone, Copy)]
pub(crate) struct PrimaryInput<'a> {
    pub(crate) spec: &'a AuthoredAxisSpec,
    pub(crate) grouped: bool,
    pub(crate) window: Option<crate::layout::RawWindow>,
}

impl<'a> PrimaryInput<'a> {
    pub(crate) fn new(
        authored: &'a AuthoredAxisSpec,
        member: Option<&'a CanvasAxisMember>,
    ) -> Self {
        let spec = member
            .and_then(|m| m.local.as_deref())
            .map_or(authored, |local| &local.0);
        Self {
            spec,
            grouped: member.is_some(),
            window: member.and_then(|m| m.window).or(spec.window),
        }
    }
}

impl PreparedAxisSource {
    pub(crate) fn tick_group(
        &self,
    ) -> Option<&crate::orchestrator::shared_ticks::CanvasSharedTickGroup> {
        self.canvas.as_ref()?.ticks.as_deref()
    }
}

#[derive(Debug)]
pub(crate) struct PreparedCategorySource {
    /// A shared axis appends overlay-only keys after the host's own levels.
    pub(crate) added_levels: usize,
    pub(crate) raw: Vec<String>,
    pub(crate) keys: Vec<crate::data::RawKey>,
    pub(crate) source_displays: Vec<Option<String>>,
    pub(crate) ticks: Vec<AxisTick>,
}

impl PreparedCategorySource {
    /// Renderer tokens are local to their source. Never look up an overlay
    /// token in the host dictionary, even when the spellings coincide.
    pub(crate) fn primary_levels(&self) -> &[String] {
        &self.raw[..self.raw.len() - self.added_levels]
    }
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
        canvas: None,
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
        positions: None,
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
    pub(crate) fn secondary_ticks<'a>(
        &'a self,
        axis: &crate::coordinates::AxisRef,
        local: &'a crate::coordinates::AxisOptions,
    ) -> &'a crate::coordinates::AxisOptions {
        self.shared_secondary_ranges
            .get(axis)
            .and_then(|entry| entry.tick_group.as_ref())
            .map_or(local, |group| group.policy.secondary())
    }

    pub(crate) fn effective_ticks(
        &self,
        side: usize,
    ) -> (std::borrow::Cow<'_, AuthoredAxisSpec>, bool) {
        let (local, visible) = self.local_ticks(side);
        let spec = if let Some(shared) = self
            .axes
            .coordinate()
            .and_then(|axes| axes.sources()[side].tick_group())
        {
            std::borrow::Cow::Borrowed(shared.policy.primary())
        } else {
            local
        };
        (spec, visible && self.policy.axis_text.tick_labels[side])
    }

    pub(crate) fn local_ticks(
        &self,
        side: usize,
    ) -> (std::borrow::Cow<'_, AuthoredAxisSpec>, bool) {
        if let Some(link) = self.policy.linked_axes[side].as_ref() {
            if let Some(local) = &link.local {
                return (std::borrow::Cow::Borrowed(&local.0), local.1);
            }
        }
        if let Some(member) = self
            .axes
            .coordinate()
            .and_then(|axes| axes.sources()[side].canvas.as_ref())
        {
            if let Some(local) = &member.local {
                return (std::borrow::Cow::Borrowed(&local.0), local.1);
            }
        }
        if self.source.local_axis_overrides_spec().is_empty() {
            let spec = [self.source.x_axis_spec(), self.source.y_axis_spec()][side];
            return (std::borrow::Cow::Borrowed(spec), true);
        }
        let (local, _, visible, _) = self.source.effective_primary_axis_spec(
            side,
            self.scope.numeric_owner.original_facet.as_ref(),
            &self.scope.local_panel_path(),
        );
        (std::borrow::Cow::Owned(local), visible)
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
        if let Some(member) = &self.source.canvas {
            return member.window.as_ref();
        }
        self.authored().and_then(|spec| spec.window.as_ref())
    }

    pub(crate) fn can_expand(&self) -> bool {
        self.provenance() != RangeProvenance::Configured
            && self.raw_window().is_none()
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
    /// Unanchored continuous numeric axes respect visible frame corner
    /// clearance even when explicit limits are set. Truly anchored baselines
    /// and categorical axes retain their complete endpoint sources.
    pub(crate) fn automatic_tick_frame(
        self,
        frame: Option<&crate::theme::FrameTheme>,
    ) -> Option<&crate::theme::FrameTheme> {
        frame.filter(|_| {
            !matches!(self.base.witness().space, AxisSpace::Categorical)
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
        let local = (matches!(spec, std::borrow::Cow::Owned(_))
            && self.base.authored() != Some(&spec))
        .then_some(spec.as_ref());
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
        reason = "dispatches temporal and numeric tick placement with optional panel-local axis_in override"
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
        self.layout_ticks_with_override_values(
            supplied,
            projection,
            side,
            theme,
            scope,
            binding,
            authored_override,
            tick_labels_visible,
            false,
        )
        .map(|(plan, _)| plan)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "dispatches temporal value capture alongside tick placement for borrowed axes"
    )]
    pub(crate) fn layout_ticks_with_override_values(
        self,
        supplied: Vec<DisplayTick>,
        projection: &crate::layout::Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &crate::layout::fit::FitScope,
        binding: crate::numeric::source::NumericBinding<'a>,
        authored_override: Option<&crate::layout::panel::AuthoredAxisSpec>,
        tick_labels_visible: bool,
        capture_temporal: bool,
    ) -> Result<
        (
            crate::layout::NumericTickPlan,
            Vec<crate::coordinates::AxisValue>,
        ),
        crate::layout::fit::PlanError,
    > {
        let shared_proj = self
            .domain
            .shared_tick_span
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(|span| projection.with_axis_span(side == AxisSide::Bottom, span));
        let eff_projection = shared_proj.as_ref().unwrap_or(projection);
        let authored = authored_override
            .unwrap_or_else(|| self.base.authored().expect("coordinate authored intent"));
        if authored_override.is_none() {
            if let Some(group) = self.base.source.tick_group() {
                let span = match side {
                    AxisSide::Bottom => eff_projection.panel_box().width(),
                    AxisSide::Left => eff_projection.panel_box().height(),
                };
                let labels_visible = self.base.source.temporal.is_some() && tick_labels_visible;
                let view = crate::orchestrator::shared_ticks::SharedTickView::new(
                    self.domain.extent,
                    self.domain.provenance,
                    span,
                    labels_visible,
                    self.base.source.temporal.as_ref(),
                );
                let operation = binding.operation;
                let (plan, values) = group.major.resolve(
                    group,
                    view,
                    |owner| -> std::result::Result<
                        (
                            crate::layout::NumericTickPlan,
                            Vec<crate::coordinates::AxisValue>,
                        ),
                        crate::layout::fit::PlanError,
                    > {
                        let shared = crate::numeric::source::NumericBinding::shared(
                            &operation.root_identity(),
                            operation,
                            owner,
                        )
                        .map_err(crate::layout::fit::PlanError::Fatal)?;
                        layout_ticks_direct(
                            self,
                            authored,
                            eff_projection,
                            supplied,
                            side,
                            theme,
                            scope,
                            shared,
                            tick_labels_visible,
                            true,
                            true,
                        )
                    },
                )?;
                return Ok((plan, if capture_temporal { values } else { Vec::new() }));
            }
        }
        layout_ticks_direct(
            self,
            authored,
            eff_projection,
            supplied,
            side,
            theme,
            scope,
            binding,
            tick_labels_visible,
            capture_temporal,
            authored_override.is_none(),
        )
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared and local axis layout consume the same assigned view, authored policy and numeric binding"
)]
fn layout_ticks_direct<'v>(
    assigned: crate::orchestrator::assignment::AssignedAxisRef<'v>,
    authored: &'v crate::layout::panel::AuthoredAxisSpec,
    eff_projection: &crate::layout::Projection,
    supplied: Vec<DisplayTick>,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    binding: crate::numeric::source::NumericBinding<'v>,
    tick_labels_visible: bool,
    capture_temporal: bool,
    use_actual: bool,
) -> Result<
    (
        crate::layout::NumericTickPlan,
        Vec<crate::coordinates::AxisValue>,
    ),
    crate::layout::fit::PlanError,
> {
    if use_actual
        && !authored.has_exact()
        && matches!(
            assigned.base.witness().space,
            AxisSpace::Continuous(AxisScale::Log10)
        )
    {
        let plan = crate::plots::interval_estimate::log_tick_plan(
            eff_projection.x_range(),
            assigned,
            eff_projection.panel_box(),
            theme,
            scope,
            binding,
        )?;
        return Ok((plan, Vec::new()));
    }
    if let Some(temporal) = assigned.base.source.temporal.as_ref() {
        if capture_temporal {
            return temporal
                .layout_ticks_with_values(
                    authored,
                    eff_projection,
                    side,
                    theme,
                    binding,
                    tick_labels_visible,
                    true,
                )
                .map_err(Into::into);
        }
        return Ok((
            temporal.layout_ticks(
                authored,
                eff_projection,
                side,
                theme,
                binding,
                tick_labels_visible,
            )?,
            Vec::new(),
        ));
    }
    Ok((
        crate::layout::layout_axis_ticks(
            assigned.base.exact_from(authored),
            &authored.generation,
            supplied,
            eff_projection,
            side,
            theme,
            scope,
            assigned.automatic_tick_frame(theme.axes.get_frame()),
            || {
                let mapping = eff_projection.axis_mapping(side);
                if use_actual && mapping.scale.is_linear() {
                    return crate::numeric::source::AxisRequest::actual(
                        binding,
                        assigned,
                        eff_projection,
                        side,
                    );
                }
                let (axis_ref, span) = match side {
                    AxisSide::Bottom => (
                        crate::coordinates::AxisRef::X,
                        eff_projection.panel_box().width(),
                    ),
                    AxisSide::Left => (
                        crate::coordinates::AxisRef::Y,
                        eff_projection.panel_box().height(),
                    ),
                };
                Ok(Some(crate::numeric::source::AxisRequest::for_axis(
                    crate::numeric::source::NumericBinding {
                        plot_id: Some(&assigned.base.witness().plot_id),
                        ..binding
                    },
                    axis_ref,
                    authored.format.as_deref(),
                    &authored.generation,
                    crate::numeric::context::DomainInfo::axis(
                        mapping.scaled_range,
                        mapping.scale.clone(),
                        assigned.domain.provenance,
                        Some(assigned.domain.extent.pair()),
                    ),
                    crate::numeric::source::AxisNumericPhase::Actual {
                        parallel_span: span.max(1.),
                    },
                )))
            },
        )?,
        Vec::new(),
    ))
}
