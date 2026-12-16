//! Operation and semantic-owner binding, distinct from the normalized policy.

use super::context::{
    ContextInfo, ContextValue, DomainInfo, Identity, NumericPurpose, NumericRangeOrigin,
    NumericRole, OwnerInfo,
};
use crate::{coordinates::AxisRef, Error, Result};

#[derive(Debug, Clone, Copy)]
pub(crate) struct NumericBinding<'v> {
    pub(crate) operation: &'v crate::font::canonical::OperationContext,
    pub(crate) owner: &'v OwnerInfo,
    pub(crate) plot_id: Option<&'v crate::orchestrator::registration::PlotOccurrenceId>,
}

impl NumericBinding<'_> {
    pub(crate) fn check_data(self, data: crate::data::PlotData<'_, '_>) -> Result<()> {
        data.check_numeric_binding(self)
    }

    pub(crate) fn context(
        self,
        role: NumericRole,
        purpose: NumericPurpose,
        values: Vec<ContextValue>,
        domain: Option<DomainInfo>,
    ) -> Result<ContextInfo> {
        let owner = self.owner.try_copy()?;
        Ok(ContextInfo {
            owner,
            role,
            purpose,
            values,
            domain,
            generation: None,
            window: None,
        })
    }

    pub(crate) fn indexed(
        self,
        values: &[super::operand::Operand],
        role: NumericRole,
        purpose: NumericPurpose,
        domain: Option<DomainInfo>,
    ) -> Result<ContextInfo> {
        self.indexed_for_axis(values, role, None, purpose, domain)
    }

    pub(crate) fn indexed_for_axis(
        self,
        values: &[super::operand::Operand],
        role: NumericRole,
        axis: Option<&AxisRef>,
        purpose: NumericPurpose,
        domain: Option<DomainInfo>,
    ) -> Result<ContextInfo> {
        let values = crate::data::source::collect_source(values.iter().enumerate().map(
            |(index, value)| {
                let identity = if purpose == NumericPurpose::IntrinsicProbe {
                    Identity::Probe(index)
                } else {
                    match role {
                        NumericRole::XAxis | NumericRole::XMinorAxis => {
                            Identity::Tick(axis.cloned().unwrap_or(AxisRef::X), index)
                        }
                        NumericRole::YAxis | NumericRole::YMinorAxis => {
                            Identity::Tick(axis.cloned().unwrap_or(AxisRef::Y), index)
                        }
                        NumericRole::SecondaryAxis
                        | NumericRole::SecondaryMinorAxis
                        | NumericRole::FloatingAxis
                        | NumericRole::FloatingMinorAxis => {
                            let target = axis.cloned().ok_or_else(|| {
                                Error::Render(
                                    "secondary/floating tick requires exact AxisRef".into(),
                                )
                            })?;
                            Identity::Tick(target, index)
                        }
                        NumericRole::ContinuousColor
                        | NumericRole::PointAlphaLabels
                        | NumericRole::LineAlphaLabels
                        | NumericRole::FillAlphaLabels
                        | NumericRole::PointSizeLabels
                        | NumericRole::LineWidthLabels => Identity::GuideTick(index),
                        _ => {
                            return Err(Error::Render(
                                "numeric indexed source has no occurrence identity".into(),
                            ))
                        }
                    }
                };
                Ok(ContextValue {
                    operand: value.clone(),
                    identity,
                })
            },
        ))?;
        self.context(role, purpose, values, domain)
    }
}

impl<'v> NumericBinding<'v> {
    pub(crate) fn shared(
        root: &crate::orchestrator::registration::RootIdentity,
        operation: &'v crate::font::canonical::OperationContext,
        owner: &'v OwnerInfo,
    ) -> Result<Self> {
        if *root != operation.root_identity() {
            return Err(Error::Render(
                "row source belongs to a different source or operation".into(),
            ));
        }
        Ok(Self {
            operation,
            owner,
            plot_id: None,
        })
    }
}

impl OwnerInfo {
    pub(crate) fn try_copy(&self) -> Result<Self> {
        Ok(Self {
            kind: self.kind,
            layer_slot: self.layer_slot,
            canvas: self.canvas,
            free_panel: self.free_panel,
            facet: self
                .facet
                .as_ref()
                .map(crate::layout::FacetCell::try_copy)
                .transpose()?,
            original_facet: self
                .original_facet
                .as_ref()
                .map(crate::layout::FacetCell::try_copy)
                .transpose()?,
            shared: self.shared,
            canvas_occurrence: self.canvas_occurrence,
            component_rail: self.component_rail,
            plot_occurrence: self.plot_occurrence,
            alpha_guide: self.alpha_guide.clone(),
            matrix_variable: self.matrix_variable.clone(),
            scope: self
                .scope
                .as_deref()
                .map(crate::data::source::copy_source_string)
                .transpose()?,
        })
    }
    pub(crate) fn for_source(
        source: &crate::builder::PlotDescription,
        facet: Option<&crate::layout::FacetCell>,
    ) -> Result<Self> {
        Ok(Self {
            kind: Some(source.kind()),
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: None,
            free_panel: None,
            facet: facet.map(crate::layout::FacetCell::try_copy).transpose()?,
            original_facet: facet
                .map(|panel| {
                    source
                        .facet_spec()
                        .and_then(|spec| spec.original_cell(panel))
                        .ok_or_else(|| {
                            Error::Render("prepared facet occurrence has no original key".into())
                        })
                })
                .transpose()?,
            shared: false,
            canvas_occurrence: None,
            component_rail: None,
            plot_occurrence: None,
            alpha_guide: None,
            matrix_variable: None,
            scope: None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum AxisNumericPhase {
    Base,
    Actual {
        parallel_span: f64,
    },
    /// Locate a lattice for marks or subdivisions without materializing text.
    Positions {
        parallel_span: f64,
        capture_operands: bool,
    },
}

#[derive(Debug)]
pub(crate) struct AxisRequest<'v> {
    pub(crate) binding: NumericBinding<'v>,
    pub(crate) format: Option<&'v crate::NumericFormat>,
    pub(crate) generation: &'v crate::coordinates::TickGeneration,
    pub(crate) axis: AxisRef,
    // Extra axes scale the trial labels independently of the common block.
    pub(crate) explanation_role: Option<&'v crate::theme::TextTheme>,
    pub(crate) domain: DomainInfo,
    pub(crate) phase: AxisNumericPhase,
    matrix_variable: Option<&'v crate::data::RawKey>,
}

impl<'v> AxisRequest<'v> {
    fn policy(
        axis: crate::orchestrator::registration::BaseAxisRef<'v>,
    ) -> Option<(
        Option<&'v crate::NumericFormat>,
        &'v crate::coordinates::TickGeneration,
        Option<&'v crate::data::RawKey>,
    )> {
        use crate::orchestrator::registration::AxisIntentRef;
        static AUTOMATIC: crate::coordinates::TickGeneration =
            crate::coordinates::TickGeneration::automatic();
        match axis.intent {
            AxisIntentRef::Authored(spec) => Some((spec.format.as_deref(), &spec.generation, None)),
            AxisIntentRef::MatrixVariable { key, format } => {
                Some((format.map(std::sync::Arc::as_ref), &AUTOMATIC, Some(key)))
            }
            AxisIntentRef::NativeAmplitude => None,
        }
    }

    pub(crate) fn base(
        binding: NumericBinding<'v>,
        axis: crate::orchestrator::registration::BaseAxisRef<'v>,
        side: crate::layout::AxisSide,
    ) -> Result<Option<Self>> {
        let Some((format, generation, matrix_variable)) = Self::policy(axis) else {
            return Ok(None);
        };
        Ok(Some(Self {
            binding: NumericBinding {
                plot_id: Some(&axis.witness().plot_id),
                ..binding
            },
            format,
            generation,
            axis: match side {
                crate::layout::AxisSide::Bottom => AxisRef::X,
                crate::layout::AxisSide::Left => AxisRef::Y,
            },
            domain: DomainInfo::base_axis(axis)?,
            phase: AxisNumericPhase::Base,
            explanation_role: None,
            matrix_variable,
        }))
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the actual constructor preserves the common fallible request boundary without re-reading a base seed or adding validation"
    )]
    pub(crate) fn actual(
        binding: NumericBinding<'v>,
        axis: crate::orchestrator::assignment::AssignedAxisRef<'v>,
        projection: &crate::layout::Projection,
        side: crate::layout::AxisSide,
    ) -> Result<Option<Self>> {
        let Some((format, generation, matrix_variable)) = Self::policy(axis.base) else {
            return Ok(None);
        };
        let range = axis.domain.extent.pair();
        let scale = match &axis.base.witness().space {
            crate::orchestrator::registration::AxisSpace::Categorical => {
                crate::coordinates::AxisScale::Linear
            }
            crate::orchestrator::registration::AxisSpace::Continuous(scale) => scale.clone(),
        };
        let is_log10 = scale.is_log10();
        Ok(Some(Self {
            binding: NumericBinding {
                plot_id: Some(&axis.base.witness().plot_id),
                ..binding
            },
            format,
            generation,
            axis: match side {
                crate::layout::AxisSide::Bottom => AxisRef::X,
                crate::layout::AxisSide::Left => AxisRef::Y,
            },
            domain: DomainInfo::axis(
                range,
                scale,
                // The central Marginal reader used the working provenance;
                // coordinate, Beeswarm and Waterfall callbacks used the base.
                match axis.base.witness().slot {
                    crate::orchestrator::registration::AxisSlot::MarginalCentral(_) => {
                        axis.domain.provenance
                    }
                    _ => axis.base.provenance(),
                },
                if is_log10 {
                    axis.base.raw_window().map(|window| window.pair())
                } else {
                    Some(range)
                },
            ),
            phase: AxisNumericPhase::Actual {
                parallel_span: match side {
                    crate::layout::AxisSide::Bottom => projection.panel_box().width(),
                    crate::layout::AxisSide::Left => projection.panel_box().height(),
                },
            },
            explanation_role: None,
            matrix_variable,
        }))
    }

    /// Construct a base-domain probe with a Canvas shared group policy.
    pub(crate) fn base_authored(
        binding: NumericBinding<'v>,
        axis: crate::orchestrator::registration::BaseAxisRef<'v>,
        side: crate::layout::AxisSide,
        authored: &'v crate::layout::AuthoredAxisSpec,
    ) -> Result<Option<Self>> {
        if axis.authored().is_none() {
            return Self::base(binding, axis, side);
        }
        Ok(Some(Self {
            binding: NumericBinding {
                plot_id: Some(&axis.witness().plot_id),
                ..binding
            },
            format: authored.format.as_deref(),
            generation: &authored.generation,
            axis: match side {
                crate::layout::AxisSide::Bottom => AxisRef::X,
                crate::layout::AxisSide::Left => AxisRef::Y,
            },
            domain: DomainInfo::base_axis(axis)?,
            phase: AxisNumericPhase::Base,
            explanation_role: None,
            matrix_variable: None,
        }))
    }

    /// Construct an actual-value request with a Canvas shared group policy
    /// while retaining the assigned plot witness and scientific domain.
    pub(crate) fn actual_authored(
        binding: NumericBinding<'v>,
        axis: crate::orchestrator::assignment::AssignedAxisRef<'v>,
        projection: &crate::layout::Projection,
        side: crate::layout::AxisSide,
        authored: &'v crate::layout::AuthoredAxisSpec,
    ) -> Result<Option<Self>> {
        if axis.base.authored().is_none() {
            return Self::actual(binding, axis, projection, side);
        }
        let range = axis.domain.extent.pair();
        let scale = match &axis.base.witness().space {
            crate::orchestrator::registration::AxisSpace::Categorical => {
                crate::coordinates::AxisScale::Linear
            }
            crate::orchestrator::registration::AxisSpace::Continuous(scale) => scale.clone(),
        };
        let is_log10 = scale.is_log10();
        Ok(Some(Self {
            binding: NumericBinding {
                plot_id: Some(&axis.base.witness().plot_id),
                ..binding
            },
            format: authored.format.as_deref(),
            generation: &authored.generation,
            axis: match side {
                crate::layout::AxisSide::Bottom => AxisRef::X,
                crate::layout::AxisSide::Left => AxisRef::Y,
            },
            domain: DomainInfo::axis(
                range,
                scale,
                match axis.base.witness().slot {
                    crate::orchestrator::registration::AxisSlot::MarginalCentral(_) => {
                        axis.domain.provenance
                    }
                    _ => axis.base.provenance(),
                },
                if is_log10 {
                    axis.base.raw_window().map(|window| window.pair())
                } else {
                    Some(range)
                },
            ),
            phase: AxisNumericPhase::Actual {
                parallel_span: match side {
                    crate::layout::AxisSide::Bottom => projection.panel_box().width(),
                    crate::layout::AxisSide::Left => projection.panel_box().height(),
                },
            },
            explanation_role: None,
            matrix_variable: None,
        }))
    }

    /// Construct a request for a resolved domain, with a span only at assignment.
    pub(crate) fn for_axis(
        binding: NumericBinding<'v>,
        axis: AxisRef,
        format: Option<&'v crate::NumericFormat>,
        generation: &'v crate::coordinates::TickGeneration,
        domain: DomainInfo,
        phase: AxisNumericPhase,
    ) -> Self {
        Self {
            binding,
            format,
            generation,
            axis,
            domain,
            phase,
            explanation_role: None,
            matrix_variable: None,
        }
    }

    /// The same low/mid/high program feeds both natural gutters and
    /// intrinsic text analysis. A base request never has a locator span.
    pub(crate) fn numeric_probe(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Option<crate::numeric::set::FormattedSet>> {
        if self.domain.empty_fixed_source(self.generation)? {
            return Ok(None);
        }
        let Some(format) = self.format else {
            return Ok(None);
        };
        let values = self
            .probe_values()
            .map(|value| super::operand::Operand::number(value, self.domain.scale.is_log10()));
        let probe = format.materialize(
            self.binding.operation,
            self.context(&values, NumericPurpose::IntrinsicProbe, None)?,
            false,
        )?;
        if let Some(set) = &probe {
            set.admit_explanation(theme, &theme.typography.axes.tick_label)?;
        }
        Ok(probe)
    }

    fn probe_values(&self) -> [f64; 3] {
        let (lo, hi) = self.domain.locator_limits();
        [lo, f64::midpoint(lo, hi), hi]
    }

    pub(crate) fn preference_labels(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Option<(Vec<String>, Option<crate::Text>)>> {
        if self.format.is_some() {
            return Ok(self
                .numeric_probe(theme)?
                .map(|set| (set.labels, set.explanation)));
        }
        if self.domain.empty_fixed_source(self.generation)? {
            return Ok(None);
        }
        let log = self.domain.scale.is_log10();
        let labels = crate::data::source::collect_source(
            self.probe_values()
                .into_iter()
                .map(|v| crate::layout::panel::format_label(v, log, false, 0)),
        )?;
        Ok(Some((labels, None)))
    }

    pub(crate) fn actual_context(
        &self,
        operands: &[super::operand::Operand],
        source_indices: Option<&[usize]>,
    ) -> Result<ContextInfo> {
        self.context(operands, NumericPurpose::ActualSet, source_indices)
    }

    fn context(
        &self,
        operands: &[super::operand::Operand],
        purpose: NumericPurpose,
        source_indices: Option<&[usize]>,
    ) -> Result<ContextInfo> {
        let role = match self.axis {
            AxisRef::X => NumericRole::XAxis,
            AxisRef::Y => NumericRole::YAxis,
            AxisRef::Secondary { .. } => NumericRole::SecondaryAxis,
            AxisRef::Floating(_) => NumericRole::FloatingAxis,
        };
        let mut info = self.binding.indexed_for_axis(
            operands,
            role,
            Some(&self.axis),
            purpose,
            Some(self.domain.clone()),
        )?;
        info.owner.matrix_variable = self.matrix_variable.cloned();
        apply_source_indices(&mut info, source_indices)?;
        info.generation = Some(self.generation.clone());
        Ok(info)
    }

    pub(crate) fn position_view(&self) -> Result<crate::spec::ticks::function::View> {
        let parallel_span = match self.phase {
            AxisNumericPhase::Actual { parallel_span }
            | AxisNumericPhase::Positions { parallel_span, .. } => parallel_span,
            AxisNumericPhase::Base => {
                unreachable!("position functions consume an actual axis view")
            }
        };
        crate::layout::kernel::required_length(parallel_span)?;
        Ok(crate::spec::ticks::function::View {
            owner: self.binding.owner.try_copy()?,
            domain: self.domain.clone(),
            axis: self.axis.clone(),
            span: parallel_span.to_bits(),
        })
    }
}

impl DomainInfo {
    pub(crate) fn base_axis(
        axis: crate::orchestrator::registration::BaseAxisRef<'_>,
    ) -> Result<Self> {
        use crate::coordinates::AxisScale;
        use crate::orchestrator::registration::AxisSpace;
        let range = axis.extent()?.pair();
        // The witness describes stored coordinates. Only Forest stores its
        // base seed in exponent space; other Log10 seeds are physical.
        let (limits, scale, raw) = match &axis.witness().space {
            AxisSpace::Continuous(AxisScale::Log10) => (
                range,
                AxisScale::Log10,
                axis.raw_window().map(|window| window.pair()),
            ),
            AxisSpace::Continuous(_) if axis.authored().is_some_and(|s| s.scale.is_log10()) => (
                AxisScale::Log10.validate_range(range, "numeric axis")?,
                AxisScale::Log10,
                Some(range),
            ),
            AxisSpace::Continuous(scale) => (range, scale.clone(), Some(range)),
            AxisSpace::Categorical => (range, AxisScale::Linear, Some(range)),
        };
        Ok(Self::axis(limits, scale, axis.provenance(), raw))
    }

    // Match the locator's operand space: Log10 uses exponents, other
    // projections (e.g. logit) still locate and label physical values.
    fn locator_limits(&self) -> (f64, f64) {
        let domain = crate::numeric::context::NumericDomain(self);
        if self.scale.is_log10() {
            domain.scale_limits()
        } else {
            domain
                .data_limits()
                .unwrap_or_else(|| domain.scale_limits())
        }
    }

    pub(crate) fn empty_fixed_source(
        &self,
        generation: &crate::coordinates::TickGeneration,
    ) -> Result<bool> {
        if generation
            .exact_parameters()
            .is_some_and(|(count, _, _)| count == 0)
        {
            return Ok(true);
        }
        let range = self.locator_limits();
        let log = self.scale.is_log10();
        let maximum = generation.get_maximum_count().unwrap_or(usize::MAX);
        if let Some((anchor, ratio, requirement)) = generation.multiplicative_parameters() {
            let count =
                crate::numeric::lattice::generation::LatticeRange::new(range, log, anchor, ratio)?
                    .count();
            if requirement == crate::coordinates::TickRequirement::Fixed
                && count > num_bigint::BigInt::from(maximum)
            {
                return Err(Error::Render("fixed multiplicative count exceeds its configured maximum or platform representation".into()));
            }
            return Ok(count == num_bigint::BigInt::ZERO);
        }
        if let Some(parameters) = generation.interval_parameters() {
            return crate::layout::fixed_interval_is_empty(
                range,
                crate::numeric::context::NumericDomain(self).data_limits(),
                log,
                parameters,
                maximum,
            );
        }
        Ok(false)
    }
}

/// Construct exact numeric operands for axis ticks, preserving `PowerOfTen` for
/// integer powers of ten on `Log10` scales instead of downgrading all values to plain `Binary64`.
#[expect(
    clippy::float_cmp,
    reason = "exact IEEE-754 identity test for integer power-of-ten tick positions"
)]
pub(crate) fn operands_for_axis_scale(
    scale: &crate::coordinates::AxisScale,
    values: &[f64],
) -> Result<Vec<super::operand::Operand>> {
    let is_log10 = scale.is_log10();
    crate::data::source::collect_source(values.iter().map(|&v| {
        if is_log10 && v > 0.0 && v.is_finite() {
            let exp = v.log10().round();
            if (-308.0..=308.0).contains(&exp) {
                #[expect(clippy::cast_possible_truncation, reason = "clamped exponent fits i32")]
                let k = exp as i32;
                if 10.0_f64.powi(k) == v {
                    return Ok(super::operand::Operand::number(exp, true));
                }
            }
        }
        Ok(super::operand::Operand::number(v, false))
    }))
}

fn apply_source_indices(info: &mut ContextInfo, source_indices: Option<&[usize]>) -> Result<()> {
    let Some(indices) = source_indices else {
        return Ok(());
    };
    if indices.len() != info.values.len() {
        return Err(Error::Render(
            "numeric source occurrence count mismatch".into(),
        ));
    }
    for (value, &index) in info.values.iter_mut().zip(indices) {
        let Identity::Tick(ref axis, _) = value.identity else {
            return Err(Error::Render("indexed axis identity missing".into()));
        };
        value.identity = Identity::Tick(axis.clone(), index);
    }
    Ok(())
}

/// Format an axis or channel guide value set through the full `NumericFormat` engine,
/// retaining its exact [`NumericRole`], [`AxisRef`], [`DomainInfo`], exact operands,
/// distinctness policy, and optional shared unit/factor explanation.
#[expect(
    clippy::too_many_arguments,
    reason = "explicit axis/guide owner, domain, format, values, optional declared slots, and distinctness policy"
)]
pub(crate) fn format_axis_tick_set(
    binding: NumericBinding<'_>,
    role: NumericRole,
    axis: Option<&AxisRef>,
    domain: DomainInfo,
    format: &super::format::NumericFormat,
    values: &[f64],
    source_indices: Option<&[usize]>,
    require_distinct: bool,
) -> Result<super::set::FormattedSet> {
    if values.is_empty() {
        return Ok(super::set::FormattedSet::default());
    }
    let operands = operands_for_axis_scale(&domain.scale, values)?;
    let mut info = binding.indexed_for_axis(
        &operands,
        role,
        axis,
        crate::formatting::NumericPurpose::ActualSet,
        Some(domain),
    )?;
    apply_source_indices(&mut info, source_indices)?;
    format
        .materialize(binding.operation, info, require_distinct)?
        .ok_or_else(|| Error::Data("axis tick labels could not be formatted".into()))
}

/// Format minor axis tick values through the full `NumericFormat` engine with exact minor role
/// and exact axis owner identity.
pub(crate) fn format_minor_axis_ticks(
    binding: NumericBinding<'_>,
    axis: &AxisRef,
    domain: DomainInfo,
    format: &super::format::NumericFormat,
    values: &[f64],
    source_indices: Option<&[usize]>,
) -> Result<super::set::FormattedSet> {
    let role = match axis {
        AxisRef::X => NumericRole::XMinorAxis,
        AxisRef::Y => NumericRole::YMinorAxis,
        AxisRef::Secondary { .. } => NumericRole::SecondaryMinorAxis,
        AxisRef::Floating(_) => NumericRole::FloatingMinorAxis,
    };
    format_axis_tick_set(
        binding,
        role,
        Some(axis),
        domain,
        format,
        values,
        source_indices,
        false,
    )
}

pub(crate) fn collect_values(
    count: usize,
    values: impl Iterator<Item = Result<ContextValue>>,
) -> Result<Vec<ContextValue>> {
    let mut result = Vec::new();
    crate::data::source::reserve_source(&mut result, count)?;
    for value in values {
        if result.len() == count {
            return Err(Error::Render(
                "numeric occurrence count changed during materialization".into(),
            ));
        }
        result.push(value?);
    }
    if result.len() != count {
        return Err(Error::Render(
            "numeric occurrence count changed during materialization".into(),
        ));
    }
    Ok(result)
}

impl DomainInfo {
    pub(crate) fn axis(
        range: (f64, f64),
        scale: crate::coordinates::AxisScale,
        provenance: crate::layout::RangeProvenance,
        raw: Option<(f64, f64)>,
    ) -> Self {
        let origin = match provenance {
            crate::layout::RangeProvenance::Automatic => NumericRangeOrigin::Automatic,
            crate::layout::RangeProvenance::Configured => NumericRangeOrigin::Explicit,
            crate::layout::RangeProvenance::Shared => NumericRangeOrigin::ParentResolved,
        };
        Self {
            limits: (range.0.to_bits(), range.1.to_bits()),
            data: raw.map(|(a, b)| (a.to_bits(), b.to_bits())),
            scale,
            origin,
        }
    }
}
