//! One statistical operation per observed group, with explicit output membership.

use std::{collections::HashMap, sync::Arc};

use super::{points::Reduction, results::StatDomainInput, StatField, StatFieldInfo, StatResult};
use crate::{
    data::{
        source::{collect_source, reserve_source, source_arc},
        AxisValues, DataDomainRef, DataPayload, DataRole, DataValue, DateValues, DurationValues,
        GroupKey, InstanceId, IntegerValues, RawKeyValues, SourceMembers, SourceRows, TimeValues,
    },
    elements::{AuthoredLayer, ElementRef, LayerDeclaration},
    operation::{self, OperationOptions},
    BooleanValues, CategoryValues, Error, Layer, NumericValues, Result,
};

use super::{grouped::SummarySpec, rank::RankSpec, DisplayInterval, RankTies, Summary};
mod bin;
pub(crate) use bin::BinSpec;
pub use bin::BinStat;
mod density;
pub(crate) use density::DensitySpec;
pub use density::DensityStat;

/// A summary producer whose interval and unit can be configured before binding.
/// It dereferences to [`Stat`] for inspection and unmounted computation.
#[derive(Clone, Debug)]
pub struct SummaryStat(Stat);

impl std::ops::Deref for SummaryStat {
    type Target = Stat;
    fn deref(&self) -> &Stat {
        &self.0
    }
}

impl From<SummaryStat> for Stat {
    fn from(stat: SummaryStat) -> Self {
        stat.0
    }
}

impl SummaryStat {
    fn new(spec: SummarySpec) -> Self {
        Self(Stat {
            outputs: spec.outputs(None),
            producer: Producer::Summary(Arc::new(spec)),
        })
    }

    /// Validate the selected estimator and interval without computing any observations.
    pub fn validate(&self) -> Result<()> {
        let spec = self.summary_spec().expect("summary declaration");
        spec.interval.policy(&spec.statistic).map(|_| ())
    }

    fn configure(mut self, change: impl FnOnce(&mut SummarySpec)) -> Self {
        let Producer::Summary(spec) = &mut self.0.producer else {
            unreachable!("summary declaration")
        };
        change(Arc::make_mut(spec));
        self.0.outputs = spec.outputs(None);
        self
    }

    /// Replace the interval without evaluating any observations.
    #[must_use]
    pub fn interval(self, interval: DisplayInterval) -> Self {
        self.configure(|s| s.interval = interval)
    }

    /// Omit rows with null numeric inputs. Non-finite observations remain errors.
    #[must_use]
    pub fn omit_null(self) -> Self {
        self.configure(|s| s.omit_null = true)
    }

    /// Declare a custom estimator's output unit. Built-in estimators retain the input unit.
    pub fn output_unit(self, unit: impl crate::units::IntoUnit) -> Result<Self> {
        if !matches!(self.0.get_statistic(), Some(Summary::Function(_))) {
            return Err(Error::Data(
                "only a custom summary requires a declared output unit".into(),
            ));
        }
        let unit = unit.into_unit()?;
        Ok(self.configure(|s| s.output_unit = Some(unit)))
    }
}

impl Stat {
    /// Estimate one value for each observed x in each actual group.
    pub fn summary(statistic: Summary) -> SummaryStat {
        SummaryStat::new(SummarySpec {
            statistic,
            interval: DisplayInterval::None,
            omit_null: false,
            output_unit: None,
        })
    }

    pub(crate) fn summary_spec(&self) -> Option<&SummarySpec> {
        if let Producer::Summary(spec) = &self.producer {
            Some(spec)
        } else {
            None
        }
    }

    /// The configured summary, if this is a summary producer.
    pub fn get_statistic(&self) -> Option<&Summary> {
        self.summary_spec().map(|s| &s.statistic)
    }

    /// The configured uncertainty policy, if this is a summary producer.
    pub fn get_interval(&self) -> Option<&DisplayInterval> {
        self.summary_spec().map(|s| &s.interval)
    }

    /// Only the point reductions preserve per-record visual columns.
    pub(crate) fn retains_visual_columns(&self) -> bool {
        matches!(self.producer, Producer::Points(_))
    }
}

/// A ranking within each observed X in the panel.
#[derive(Clone, Debug)]
pub struct RankStat(Stat);

impl std::ops::Deref for RankStat {
    type Target = Stat;
    fn deref(&self) -> &Stat {
        &self.0
    }
}
impl From<RankStat> for Stat {
    fn from(value: RankStat) -> Self {
        value.0
    }
}

impl Stat {
    /// Compare all groups at each X. Higher scores rank first by default.
    pub fn rank(ties: RankTies) -> RankStat {
        RankStat::new(RankSpec {
            ties,
            descending: true,
            omit_null: false,
        })
    }
    pub(crate) fn rank_spec(&self) -> Option<RankSpec> {
        if let Producer::Rank(spec) = self.producer {
            Some(spec)
        } else {
            None
        }
    }
    /// Read or reconfigure an attached ranking declaration.
    pub fn as_rank(&self) -> Option<RankStat> {
        self.rank_spec().map(|_| RankStat(self.clone()))
    }
}

impl RankStat {
    fn new(spec: RankSpec) -> Self {
        Self(Stat {
            outputs: spec.outputs(None),
            producer: Producer::Rank(spec),
        })
    }
    fn spec(&self) -> RankSpec {
        self.0.rank_spec().expect("rank declaration")
    }
    /// Select whether the highest score gets rank one.
    #[must_use]
    pub fn descending(self, descending: bool) -> Self {
        Self::new(RankSpec {
            descending,
            ..self.spec()
        })
    }
    /// Leave missing scores unranked, retaining the gap in the series.
    #[must_use]
    pub fn omit_null(self) -> Self {
        Self::new(RankSpec {
            omit_null: true,
            ..self.spec()
        })
    }
    /// The tie policy within one comparison.
    pub fn get_ties(&self) -> RankTies {
        self.spec().ties
    }
    /// Whether larger scores precede smaller scores.
    pub fn get_descending(&self) -> bool {
        self.spec().descending
    }
    /// Whether missing scores are excluded from the comparison.
    pub fn get_omit_null(&self) -> bool {
        self.spec().omit_null
    }
}

type Compute = dyn Fn(&StatGroup) -> Result<StatResult> + Send + Sync + std::panic::RefUnwindSafe;

#[derive(Clone, Copy)]
pub(crate) enum StatSelection<'a> {
    All,
    One(Option<&'a GroupKey>),
    Shared(&'a DistributionPlan),
}

/// A reusable statistical producer. Inspecting its output declarations never
/// runs the computation or fabricates an output domain.
#[derive(Clone)]
pub struct Stat {
    outputs: Arc<[StatFieldInfo<()>]>,
    producer: Producer,
}

#[derive(Clone)]
enum Producer {
    Function(Arc<Compute>),
    Points(Reduction),
    Summary(Arc<SummarySpec>),
    Density(Arc<DensitySpec>),
    Bin(Arc<BinSpec>),
    Rank(RankSpec),
}

impl PartialEq for Stat {
    fn eq(&self, other: &Self) -> bool {
        match (&self.producer, &other.producer) {
            (Producer::Function(a), Producer::Function(b)) => Arc::ptr_eq(a, b),
            (Producer::Points(a), Producer::Points(b)) => a == b,
            (Producer::Rank(a), Producer::Rank(b)) => a == b,
            (Producer::Summary(a), Producer::Summary(b)) => Arc::ptr_eq(a, b),
            (Producer::Bin(a), Producer::Bin(b)) => Arc::ptr_eq(a, b),
            (Producer::Density(a), Producer::Density(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for Stat {}
impl std::hash::Hash for Stat {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match &self.producer {
            Producer::Function(f) => std::ptr::hash(Arc::as_ptr(f).cast::<()>(), state),
            Producer::Points(op) => op.hash(state),
            Producer::Rank(spec) => spec.hash(state),
            Producer::Summary(s) => std::ptr::hash(Arc::as_ptr(s), state),
            Producer::Bin(s) => std::ptr::hash(Arc::as_ptr(s), state),
            Producer::Density(s) => std::ptr::hash(Arc::as_ptr(s), state),
        }
    }
}

impl std::fmt::Debug for Stat {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("Stat")
            .field("outputs", &self.outputs)
            .finish_non_exhaustive()
    }
}

impl Stat {
    /// Count rows at exactly coincident coordinates. The group share uses
    /// the explicit group, then hue, then all selected rows in this panel.
    pub fn count_points() -> Self {
        Self::points(Reduction::Count { omit_null: false })
    }

    /// Keep the first complete record of each distinct set of bound values.
    /// Explicit row IDs identify the observations and are never comparison keys.
    pub fn unique_rows() -> Self {
        Self::points(Reduction::Unique)
    }

    fn points(operation: Reduction) -> Self {
        Self {
            outputs: operation.outputs(None),
            producer: Producer::Points(operation),
        }
    }

    /// Skip null input rows jointly when counting points. Present non-finite
    /// numbers and missing group keys still fail validation.
    pub fn omit_null(mut self) -> Result<Self> {
        let Producer::Points(Reduction::Count { omit_null }) = &mut self.producer else {
            return Err(Error::Data("omit_null requires a point count".into()));
        };
        *omit_null = true;
        Ok(self)
    }

    /// Whether this declaration contains a process-local computation.
    pub fn is_function(&self) -> bool {
        matches!(self.producer, Producer::Function(_))
            || self.summary_spec().is_some_and(SummarySpec::local)
            || self.density_spec().is_some_and(DensitySpec::local)
            || self.bin_spec().is_some_and(|s| s.bins.function_rule())
    }

    pub(crate) fn builtin_name(&self) -> Option<&'static str> {
        match self.producer {
            Producer::Function(_) => None,
            Producer::Summary(ref s) => (!s.local()).then_some("summary"),
            Producer::Density(ref s) => (!s.local()).then_some("density"),
            Producer::Bin(ref s) => (!s.bins.function_rule()).then_some("bin"),
            Producer::Rank(_) => Some("rank"),
            Producer::Points(Reduction::Unique) => Some("unique_rows"),
            Producer::Points(Reduction::Count { .. }) => Some("count_points"),
        }
    }

    pub(crate) fn omits_null(&self) -> bool {
        matches!(
            self.producer,
            Producer::Points(Reduction::Count { omit_null: true })
        ) || self.summary_spec().is_some_and(|s| s.omit_null)
            || self.rank_spec().is_some_and(|s| s.omit_null)
    }

    pub(crate) fn is_count(&self) -> bool {
        matches!(self.producer, Producer::Points(Reduction::Count { .. }))
    }

    pub(crate) fn may_bind(&self, field: &StatField) -> bool {
        if self.rank_spec().is_some() {
            return matches!(field, StatField::Original(DataRole::Hue));
        }
        if self.bin_spec().is_some() {
            return matches!(
                field,
                StatField::Bin(super::BinField::Group | super::BinField::Hue)
            );
        }
        if self.density_spec().is_some() {
            return matches!(
                field,
                StatField::Density(super::DensityField::Group | super::DensityField::Hue)
            );
        }
        if let Some(spec) = self.summary_spec() {
            use super::{IntervalField as I, SummaryField as S};
            return matches!(field, StatField::Summary(S::Group | S::Hue | S::WeightSum))
                || matches!(
                    (&spec.interval, field),
                    (
                        DisplayInterval::Levels(_),
                        StatField::Interval(I::Group | I::Hue)
                    )
                );
        }
        let Producer::Points(reduction) = self.producer else {
            return false;
        };
        match field {
            StatField::Original(role) => reduction.field(*role).as_ref() == Some(field),
            StatField::CountPoints(
                super::CountPointsField::Hue | super::CountPointsField::Group,
            ) => self.is_count(),
            _ => false,
        }
    }

    pub(crate) fn coordinate(&self, role: DataRole) -> Option<StatField> {
        match self.producer {
            Producer::Function(_) => None,
            Producer::Summary(ref s) => s.coordinate(role),
            Producer::Density(ref s) => s.coordinate(role),
            Producer::Bin(ref s) => s.coordinate(role),
            Producer::Rank(_) => match role {
                DataRole::X => Some(super::RankField::X.into()),
                DataRole::Y => Some(super::RankField::Rank.into()),
                DataRole::Group => Some(super::RankField::Group.into()),
                _ => None,
            },
            Producer::Points(reduction) => reduction
                .field(role)
                .filter(|field| self.outputs.iter().any(|output| output.field() == *field)),
        }
    }

    pub(crate) fn bound_to(mut self, layer: &AuthoredLayer) -> Self {
        if let Producer::Points(reduction) = self.producer {
            self.outputs = reduction.outputs(Some(layer));
        } else if let Some(spec) = self.rank_spec() {
            self.outputs = spec.outputs(Some(layer));
        } else if let Some(spec) = self.bin_spec() {
            self.outputs = spec.outputs(Some(layer));
        } else if let Some(spec) = self.density_spec() {
            self.outputs = spec.outputs(Some(layer));
        } else if let Some(spec) = self.summary_spec() {
            self.outputs = spec.outputs(Some(layer));
        }
        self
    }
    /// Declare a process-local computation. Each output must be a distinct
    /// author-defined field, also unique by name within this declaration.
    pub fn function(
        outputs: impl IntoIterator<Item = StatField>,
        compute: impl Fn(&StatGroup) -> Result<StatResult>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    ) -> Result<Self> {
        let outputs = collect_source(outputs.into_iter().map(StatFieldInfo::declared))?;
        if outputs.is_empty() {
            return Err(Error::Data(
                "statistical function requires at least one output".into(),
            ));
        }
        let mut names = std::collections::HashSet::new();
        names
            .try_reserve(outputs.len())
            .map_err(|err| Error::Render(format!("statistical outputs: {err}").into()))?;
        for field in &outputs {
            operation::check()?;
            if !names.insert(field.name()) {
                return Err(Error::Data(
                    format!("duplicate statistical output {}", field.name()).into(),
                ));
            }
        }
        Ok(Self {
            outputs: outputs.into(),
            producer: Producer::Function(source_arc(compute)?),
        })
    }

    /// Output declarations, in declaration order, before a domain exists.
    pub fn outputs(&self) -> &[StatFieldInfo<()>] {
        &self.outputs
    }

    /// Evaluate an independently bound layer, in first-observed group order.
    pub fn compute(&self, layer: &Layer) -> Result<Vec<StatResult>> {
        self.compute_with_operation(layer, &OperationOptions::default())
    }

    /// Evaluate under this call's interruption and cancellation policy.
    pub fn compute_with_operation(
        &self,
        layer: &Layer,
        options: &OperationOptions,
    ) -> Result<Vec<StatResult>> {
        operation::run(options, || {
            let authored = authored_layer(layer)?;
            self.prepare(
                authored,
                &layer.reference,
                layer.data_values(),
                None,
                StatSelection::All,
                |_, value| Ok(value),
            )
        })
    }

    pub(crate) fn result_for_layer(
        &self,
        layer: &Layer,
        group: Option<&GroupKey>,
        options: &OperationOptions,
    ) -> Result<StatResult> {
        operation::run(options, || {
            let authored = authored_layer(layer)?;
            if self.summary_spec().is_some() || self.is_distribution() || self.rank_spec().is_some()
            {
                authored.validate_mappings(true)?;
            }
            self.prepare_one(authored, &layer.reference, layer.data_values(), None, group)
        })
    }

    pub(crate) fn prepare<T>(
        &self,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: Vec<DataValue>,
        facet: Option<(&crate::layout::FacetCell, &crate::layout::FacetSpec)>,
        selection: StatSelection<'_>,
        mut consume: impl FnMut(Option<usize>, StatResult) -> Result<T>,
    ) -> Result<Vec<T>> {
        layer.validate_alignment()?;
        let rows = layer.row_count().ok_or_else(|| {
            Error::Data("statistical function requires bound input columns".into())
        })?;
        let inputs = observation_columns(inputs, rows)?;
        let columns = crate::data::group_key::StatisticalGroups::new(
            layer.group.as_ref(),
            layer.hue.as_ref(),
        );
        let mask = layer.row_mask(facet.map(|(cell, _)| cell));
        columns.validate_alias(mask.as_deref(), layer.source_rows.as_ref())?;
        if matches!(self.producer, Producer::Rank(_) | Producer::Points(_))
            && matches!(selection, StatSelection::One(Some(_)))
        {
            let name = self.builtin_name().expect("whole-panel producer");
            return Err(Error::Data(format!("{name} produces one whole scientific table; explicit group selection is unavailable").into()));
        }
        if let Producer::Rank(spec) = self.producer {
            let result = spec.compute(layer, owner, &inputs, mask.as_deref())?;
            return Ok(vec![consume(None, result)?]);
        }
        if let Producer::Points(op) = &self.producer {
            let result = op.compute(layer, owner, &inputs, rows, mask.as_deref())?;
            return Ok(vec![consume(None, result)?]);
        }
        if matches!(self.producer, Producer::Function(_)) {
            validate_sample_inputs(layer, rows)?;
        }
        if let Some(spec) = self.summary_spec() {
            spec.validate(layer)?;
        }
        let sources: Arc<[DataValue]> = inputs.into();
        let groups = select_groups(
            partition(layer, columns, rows, mask.as_deref())?,
            selection,
            owner,
        )?;
        if self.is_distribution() {
            if groups.is_empty() {
                return Ok(Vec::new());
            }
            let local;
            let plan = if let StatSelection::Shared(shared) = selection {
                shared
            } else {
                let sample = super::LayerSample::new(
                    layer,
                    facet.map(|(_, spec)| spec),
                    facet.map(|(cell, _)| cell),
                    layer.overlay_row_mask.as_deref(),
                )?;
                let selected = matches!(selection, StatSelection::One(_)).then(|| groups[0].1[0]);
                local = self.train_distribution(sample, selected)?;
                &local
            };
            return collect_source(groups.into_iter().map(|(_, slots)| {
                operation::checkpoint()?;
                consume(
                    Some(slots[0]),
                    plan.evaluate(self, layer, owner, &sources, &slots)?,
                )
            }));
        }
        collect_source(groups.into_iter().map(|(key, slots)| {
            operation::checkpoint()?;
            let first = slots[0];
            if let Producer::Summary(spec) = &self.producer {
                let group = super::grouped::Group {
                    layer,
                    owner,
                    inputs: &sources,
                    weights: layer.weights.as_ref(),
                    sampling_units: layer.sampling_units.as_ref(),
                    slots: &slots,
                    key: key.as_ref(),
                    facet,
                };
                return consume(Some(first), group.compute(spec)?);
            }
            let Producer::Function(compute) = &self.producer else {
                unreachable!("grouped producer")
            };
            let domain = DataDomainRef::scientific(owner, key.as_ref());
            let group = StatGroup {
                sources: Arc::clone(&sources),
                slots: slots.into(),
                domain: domain.clone(),
                outputs: Arc::clone(&self.outputs),
                call: InstanceId::new(),
            };
            let result = operation::external(|| compute(&group))?;
            operation::checkpoint()?;
            if !matches!(result.domains(),[actual] if actual.reference()==&domain) {
                return Err(Error::Data(
                    "statistical result was not built for the current group".into(),
                ));
            }
            consume(Some(first), result)
        }))
    }

    pub(crate) fn prepare_one(
        &self,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: Vec<DataValue>,
        facet: Option<(&crate::layout::FacetCell, &crate::layout::FacetSpec)>,
        group: Option<&GroupKey>,
    ) -> Result<StatResult> {
        let results = self.prepare(
            layer,
            owner,
            inputs,
            facet,
            StatSelection::One(group),
            |_, value| Ok(value),
        )?;
        let [only]: [StatResult; 1] = results.try_into().map_err(|values: Vec<StatResult>| {
            Error::Data(
                format!(
                    "statistical selection produced {} results instead of one",
                    values.len()
                )
                .into(),
            )
        })?;
        Ok(only)
    }
}

impl AuthoredLayer {
    /// A mass-only producer cannot interpret exact multiplicities or clusters.
    pub(super) fn mass_weights(&self, operation: &str) -> Result<Option<&NumericValues>> {
        if self.sampling_units.is_some() {
            return Err(Error::Data(
                format!("{operation} does not support sampling_units").into(),
            ));
        }
        match &self.weights {
            Some(super::FitWeights::Frequency(_)) => Err(Error::Data(
                format!("{operation} does not support explicit frequency weights").into(),
            )),
            Some(super::FitWeights::Numeric(v)) => Ok(Some(v)),
            None => Ok(None),
        }
    }
}

/// One actual fit per occurrence for a distribution spanning multiple panels.
pub(crate) enum DistributionPlan {
    Density(crate::plots::density::LayerPlan),
    Bin(crate::plots::histogram::LayerPlan),
}

impl Stat {
    pub(crate) fn is_distribution(&self) -> bool {
        matches!(self.producer, Producer::Density(_) | Producer::Bin(_))
    }

    pub(crate) fn train_distribution(
        &self,
        sample: super::LayerSample,
        selected: Option<usize>,
    ) -> Result<DistributionPlan> {
        match &self.producer {
            Producer::Density(spec) => spec.train(sample, selected).map(DistributionPlan::Density),
            Producer::Bin(spec) => spec.train(sample, selected).map(DistributionPlan::Bin),
            _ => unreachable!("distribution producer"),
        }
    }
}

impl DistributionPlan {
    fn evaluate(
        &self,
        stat: &Stat,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: &[DataValue],
        slots: &[usize],
    ) -> Result<StatResult> {
        match (self, &stat.producer) {
            (Self::Density(plan), Producer::Density(spec)) => {
                plan.evaluate(spec, layer, owner, inputs, slots)
            }
            (Self::Bin(plan), Producer::Bin(spec)) => {
                plan.evaluate(spec, layer, owner, inputs, slots)
            }
            _ => Err(Error::Render("wrong distribution plan for layer".into())),
        }
    }
}

fn observation_columns(mut inputs: Vec<DataValue>, rows: usize) -> Result<Vec<DataValue>> {
    // Evaluation coordinates have their own domain, even when their length
    // happens to match the observation count.
    inputs.retain(|v| v.info().role() != Some(DataRole::EvaluationGrid));
    if inputs.is_empty() {
        return Err(Error::Data(
            "no accessible input columns for statistical function".into(),
        ));
    }
    for input in &inputs {
        if !matches!(input.info().domains(), [domain] if domain.shape()==[rows]) {
            return Err(Error::Data(
                "statistical input requires one aligned row domain per role".into(),
            ));
        }
    }
    Ok(inputs)
}

fn authored_layer(layer: &Layer) -> Result<&AuthoredLayer> {
    operation::phase(crate::errors::OperationPhase::Prepare)?;
    let LayerDeclaration::Authored(authored) = &layer.declaration else {
        return Err(Error::Data(
            "statistical functions require an authored input layer".into(),
        ));
    };
    if authored.split.is_some() || authored.facet_target.is_some() {
        return Err(Error::Data(
            "a faceted statistical input requires its panel context".into(),
        ));
    }
    Ok(authored)
}

fn select_groups(
    groups: Vec<(Option<GroupKey>, Vec<usize>)>,
    selection: StatSelection<'_>,
    owner: &ElementRef,
) -> Result<Vec<(Option<GroupKey>, Vec<usize>)>> {
    use crate::errors::{
        Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase,
    };
    match selection {
        StatSelection::All | StatSelection::Shared(_) => Ok(groups),
        StatSelection::One(None) => match groups.len() {
            0 => Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::UnknownKey { key: None },
                    "statistical layer has no observed groups",
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
            )),
            1 => Ok(groups),
            _ => {
                let candidates = collect_source(groups.iter().map(|(key, _)| {
                    let key = key.clone().ok_or_else(|| {
                        Error::Data("grouped statistical layer has an unkeyed group".into())
                    })?;
                    Ok(DiagnosticReference::Element(owner.group(key)))
                }))?;
                Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::Ambiguous { candidates },
                        "statistical layer has several scientific groups; select an actual group",
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ))
            }
        },
        StatSelection::One(Some(group)) => {
            let selected = groups
                .into_iter()
                .find(|(key, _)| key.as_ref() == Some(group))
                .ok_or_else(|| {
                    Error::Data(
                        Diagnostic::new(
                            DiagnosticKind::UnknownKey {
                                key: Some(crate::data::RawKey::Tuple(group.keys().to_vec())),
                            },
                            "statistical layer has no result for the selected group",
                        )
                        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                    )
                })?;
            Ok(vec![selected])
        }
    }
}

fn validate_sample_inputs(layer: &AuthoredLayer, rows: usize) -> Result<()> {
    if let Some(w @ super::FitWeights::Frequency(_)) = &layer.weights {
        w.validate_rows(
            super::WeightKind::Frequency,
            rows,
            layer.source_rows.as_ref(),
        )?;
    }
    if let Some(units) = &layer.sampling_units {
        for slot in 0..rows {
            operation::check()?;
            let location = || {
                crate::data::ObservationLocation::new(
                    slot,
                    layer.source_rows.as_ref().and_then(|r| r.get(slot)),
                )
            };
            match units.key_at(slot) {
                None => {
                    return Err(Error::Data(
                        format!("sampling_units: missing original key at {}", location()).into(),
                    ))
                }
                Some(crate::data::RawKey::Unavailable(reason)) => {
                    return Err(Error::Data(
                        format!(
                            "sampling_units: unknown original key at {}: {}",
                            location(),
                            reason.reason()
                        )
                        .into(),
                    ))
                }
                Some(_) => {}
            }
        }
    }
    Ok(())
}

fn partition(
    layer: &AuthoredLayer,
    columns: crate::data::group_key::StatisticalGroups<'_>,
    rows: usize,
    mask: Option<&[bool]>,
) -> Result<Vec<(Option<GroupKey>, Vec<usize>)>> {
    let mut indices = HashMap::new();
    let mut groups: Vec<(Option<GroupKey>, Vec<usize>)> = Vec::new();
    for slot in 0..rows {
        if slot.is_multiple_of(1024) {
            operation::checkpoint()?;
        }
        if mask.as_ref().is_some_and(|m| m.get(slot) != Some(&true)) {
            continue;
        }
        for (role, column) in [("group", &layer.group), ("hue", &layer.hue)] {
            if column
                .as_ref()
                .is_some_and(|v| v.is_valid(slot) != Some(true))
            {
                let row = layer
                    .source_rows
                    .as_ref()
                    .and_then(|ids| ids.get(slot))
                    .unwrap_or(slot);
                return Err(Error::Data(
                    format!("missing {role} at source row {row}").into(),
                ));
            }
        }
        let key = columns.key_at(slot);
        let index = if let Some(&index) = indices.get(&key) {
            index
        } else {
            indices
                .try_reserve(1)
                .map_err(|err| Error::Render(format!("statistical groups: {err}").into()))?;
            let index = groups.len();
            if index == groups.capacity() {
                reserve_source(&mut groups, index.max(1))?;
            }
            indices.insert(key.clone(), index);
            groups.push((key, Vec::new()));
            index
        };
        let slots = &mut groups[index].1;
        let length = slots.len();
        if length == slots.capacity() {
            reserve_source(slots, length.max(1))?;
        }
        slots.push(slot);
    }
    Ok(groups)
}

/// Read-only data for a single invocation of a statistical function.
#[derive(Clone)]
pub struct StatGroup {
    sources: Arc<[DataValue]>,
    slots: Arc<[usize]>,
    domain: DataDomainRef,
    outputs: Arc<[StatFieldInfo<()>]>,
    call: InstanceId,
}

impl StatGroup {
    /// Original logical slots in group order.
    pub fn slots(&self) -> &[usize] {
        &self.slots
    }
    /// Original group then hue, with an aligned common field represented once; absent for an ungrouped sample.
    pub fn key(&self) -> Option<&GroupKey> {
        self.domain.group_key()
    }
    /// Stable input record IDs, when explicitly bound.
    pub fn source_rows(&self) -> Result<Option<SourceRows>> {
        self.sources
            .iter()
            .find_map(|input| input.source_rows())
            .map(|rows| rows.select(&self.slots))
            .transpose()
    }
    fn input(&self, role: DataRole) -> Result<&DataValue> {
        self.sources
            .iter()
            .find(|v| v.info().role() == Some(role))
            .ok_or_else(|| {
                Error::Data(format!("unbound statistical input role {}", role.as_str()).into())
            })
    }
    /// A native group column with its original keys, validity and units.
    pub fn axis(&self, role: DataRole) -> Result<AxisValues> {
        Ok(match self.input(role)?.axis()? {
            AxisValues::Numeric(v) => AxisValues::Numeric(v.select(&self.slots)?),
            AxisValues::Category(v) => AxisValues::Category(v.select(&self.slots)?),
            AxisValues::Keys(v) => AxisValues::Keys(v.select(&self.slots)?),
            AxisValues::Date(v) => AxisValues::Date(v.select(&self.slots)?),
            AxisValues::Instant(v) => AxisValues::Instant(v.select(&self.slots)?),
            AxisValues::Duration(v) => AxisValues::Duration(v.select(&self.slots)?),
        })
    }
    /// Numeric inputs, retaining nulls and physical measurements.
    pub fn numeric(&self, role: DataRole) -> Result<NumericValues> {
        self.input(role)?.numeric()?.select(&self.slots)
    }
    /// Exact integer inputs, retaining arbitrary precision and validity.
    pub fn integer(&self, role: DataRole) -> Result<IntegerValues> {
        self.input(role)?.integer()?.select(&self.slots)
    }
    /// Categorical inputs, retaining original keys and display labels.
    pub fn category(&self, role: DataRole) -> Result<CategoryValues> {
        self.input(role)?.category()?.select(&self.slots)
    }
    /// Capture a result row's actual contributors by group-local indices.
    /// An empty selection is a known empty relation; `None` denotes unknown.
    pub fn take(&self, indices: impl IntoIterator<Item = usize>) -> Result<SourceMembers> {
        let slots = collect_source(indices.into_iter().map(|index| {
            self.slots.get(index).copied().ok_or_else(|| {
                Error::Data(
                    format!(
                        "statistical group index {index} out of bounds for {} rows",
                        self.slots.len()
                    )
                    .into(),
                )
            })
        }))?;
        let columns = collect_source(self.sources.iter().map(Ok))?;
        let mut members = SourceMembers::from_slots(&columns, slots)?;
        members.stat_call = Some(self.call.clone());
        Ok(members)
    }
    /// The fields required in this group's result.
    pub fn outputs(&self) -> &[StatFieldInfo<()>] {
        &self.outputs
    }

    /// Begin the result with the current group identity and declared schema.
    pub fn result(&self) -> StatResultBuilder<'_> {
        StatResultBuilder {
            group: self,
            columns: Vec::new(),
        }
    }
}

/// A result under construction. Calling [`Self::members`] validates the complete
/// declaration and creates the owning [`StatResult`].
pub struct StatResultBuilder<'a> {
    group: &'a StatGroup,
    columns: Vec<(StatField, DataPayload)>,
}

macro_rules! setters {
    ($($method:ident($ty:ty) => $variant:ident),+ $(,)?) => {$(
        #[doc = concat!("Supply the `", stringify!($variant), "` values for one declared column.")]
        pub fn $method(self,field:impl Into<StatField>, values:$ty)->Result<Self> {
            self.column(field.into(),DataPayload::$variant(values))
        }
    )+};
}

impl StatResultBuilder<'_> {
    setters!(
        numeric(NumericValues)=>Numeric, category(CategoryValues)=>Category,
        integer(IntegerValues)=>Integer, boolean(BooleanValues)=>Boolean,
        raw_keys(RawKeyValues)=>RawKeys,date(DateValues)=>Date,
        instant(TimeValues)=>Instant,duration(DurationValues)=>Duration,
    );

    fn column(mut self, field: StatField, payload: DataPayload) -> Result<Self> {
        if !self.group.outputs.iter().any(|info| info.field() == field) {
            return Err(Error::Data(
                format!("undeclared statistical output {}", field.name()).into(),
            ));
        }
        if self
            .columns
            .iter()
            .any(|(candidate, _)| candidate == &field)
        {
            return Err(Error::Data(
                format!("duplicate statistical output {}", field.name()).into(),
            ));
        }
        let payload = field.custom()?.bind(payload)?;
        reserve_source(&mut self.columns, 1)?;
        self.columns.push((field, payload));
        Ok(self)
    }

    /// Provide exactly one explicit relation per row, in output order.
    pub fn members(
        mut self,
        members: impl IntoIterator<Item = Option<SourceMembers>>,
    ) -> Result<StatResult> {
        let columns = collect_source(self.group.outputs.iter().map(|info| {
            let index = self
                .columns
                .iter()
                .position(|(field, _)| field == &info.field())
                .ok_or_else(|| {
                    Error::Data(format!("missing statistical output {}", info.name()).into())
                })?;
            Ok(self.columns.swap_remove(index))
        }))?;
        let members = collect_source(members.into_iter().map(|mut relation| {
            if let Some(value) = &mut relation {
                if value.stat_call.take().as_ref() != Some(&self.group.call) {
                    return Err(Error::Data(
                        "statistical members must come from this group".into(),
                    ));
                }
            }
            Ok(relation)
        }))?;
        StatResult::from_assigned([(
            self.group.domain.clone(),
            StatDomainInput {
                columns,
                members,
                group: self.group.key().cloned(),
                keys: None,
                rows: None,
            },
        )])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{operation::CancelToken, stats::SummaryField, Element};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };

    #[test]
    fn declared_fields_keep_identity_and_bind_compatible_units() -> Result<()> {
        let field = StatField::numeric("estimate")?;
        let measured = field.clone().unit("mm")?;
        assert_ne!(measured, field);
        assert_ne!(measured, StatField::numeric("estimate")?.unit("mm")?);
        assert_ne!(field, SummaryField::Estimate.into());
        assert!(Stat::function([field.clone(), measured.clone()], |_| unreachable!()).is_err());
        assert!(Stat::function([SummaryField::Estimate.into()], |_| unreachable!()).is_err());
        let output = measured.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let stat = Stat::function([measured.clone()], move |group| {
            seen.fetch_add(1, Ordering::Relaxed);
            assert!(group
                .result()
                .numeric(&field, NumericValues::new("estimate", [2.]))
                .is_err());
            assert!(group
                .result()
                .numeric(&output, NumericValues::new("estimate", [2.]).unit("s")?)
                .is_err());
            assert!(group
                .result()
                .category(&output, CategoryValues::new("estimate", ["v"])?)
                .is_err());
            group
                .result()
                .numeric(&output, group.numeric(DataRole::Y)?)?
                .members([Some(group.take([0])?), None])
        })?;
        assert_eq!(stat.outputs()[0].field(), measured);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let layer = Layer::new([Element::point()]).y(NumericValues::nullable(
            "sample",
            [Some(2.), None],
        )
        .unit("cm")?)?;
        let results = stat.compute(&layer)?;
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        let DataPayload::Numeric(values) = results[0].values(&measured)? else {
            panic!("numeric output")
        };
        assert_eq!(values.iter().collect::<Vec<_>>(), [Some(20.), None]);
        assert_eq!(
            results[0].fields()[0].get_unit().unwrap().expression(),
            "mm"
        );
        assert!(results[0].values(SummaryField::Estimate).is_err());
        Ok(())
    }

    #[test]
    fn observed_groups_keep_order_explicit_members_and_row_ids() -> Result<()> {
        let n = StatField::integer("n")?;
        let output = n.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let stat = Stat::function([n.clone()], move |group| {
            seen.fetch_add(1, Ordering::Relaxed);
            let values = group.numeric(DataRole::X)?;
            let ids = group.source_rows()?.unwrap();
            assert_eq!(ids.len(), values.len());
            if group.slots() == [0, 2] {
                assert_eq!(ids.iter().collect::<Vec<_>>(), [90, 57]);
                let repeated = group.take([1, 0, 1])?;
                assert!(repeated.aligned_row_ids()?.is_none());
                let ids: Vec<_> = repeated.entries()[0]
                    .members()
                    .unwrap()
                    .iter()
                    .map(crate::data::SourceMember::row_id)
                    .collect();
                assert_eq!(ids, [Some(57), Some(90), Some(57)]);
                assert_eq!(values.iter().collect::<Vec<_>>(), [Some(10.), Some(30.)]);
            }
            assert!(group.take([values.len()]).is_err());
            let counts = IntegerValues::new(
                "count",
                [values.len().into(), 0_usize.into(), 0_usize.into()],
            )?;
            group.result().integer(&output, counts)?.members([
                Some(group.take((0..values.len()).rev())?),
                Some(group.take([])?),
                None,
            ])
        })?;
        let readings = NumericValues::new("x", [10., 20., 30., 40.]);
        let layer = Layer::new([Element::point()])
            .x(readings.clone())?
            .y(readings)?
            .group(CategoryValues::new("batch", ["b", "a", "b", "b"])?)?
            .hue(CategoryValues::new("arm", ["red", "red", "red", "blue"])?)?
            .source_rows(SourceRows::new([90, 13, 57, 9])?)?
            .stat(stat.clone())?;
        let results = stat.compute(&layer)?;
        assert_eq!(results.len(), 3);
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        let keys = results
            .iter()
            .map(|result| result.domains()[0].reference().group_key().unwrap().clone())
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            [("b", "red"), ("a", "red"), ("b", "blue")]
                .map(|(g, h)| GroupKey::tuple([g.into(), h.into()]))
        );
        let relations = results[0].get_members(&n)?;
        let relation = relations[0].as_ref().unwrap();
        assert_eq!(relation.aligned_row_ids()?.unwrap().as_slice(), &[57, 90]);
        let entries = relation.entries();
        assert!(!entries.is_empty());
        for entry in entries {
            let ids: Vec<_> = entry
                .members()
                .unwrap()
                .iter()
                .map(crate::data::SourceMember::row_id)
                .collect();
            assert_eq!(ids, [Some(57), Some(90)]);
        }
        assert!(relations[1].as_ref().unwrap().entries().is_empty());
        assert!(relations[2].is_none());
        assert!(layer.stat_result().is_err());
        assert!(layer
            .stat_result_group(&GroupKey::single("missing"))
            .is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        let second = GroupKey::tuple(["a".into(), "red".into()]);
        let selected = layer.stat_result_group(&second)?;
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        assert_eq!(selected.domains()[0].reference().group_key(), Some(&second));
        let alias = layer
            .clone()
            .hue(CategoryValues::new("batch", ["b", "a", "b", "b"])?)?;
        let collapsed = stat.compute(&alias)?;
        assert_eq!(collapsed.len(), 2);
        assert_eq!(
            collapsed[0].domains()[0].reference().group_key(),
            Some(&GroupKey::single("b"))
        );
        let conflict = layer.hue(CategoryValues::new("batch", ["b", "a", "b", "a"])?)?;
        assert!(stat
            .compute(&conflict)
            .unwrap_err()
            .to_string()
            .contains("source row 9"));
        Ok(())
    }

    #[test]
    fn incomplete_or_foreign_results_are_rejected_before_return() -> Result<()> {
        let field = StatField::numeric("x")?;
        let layer = Layer::new([Element::point()]).x(NumericValues::new("x", [1.]))?;
        let cached = Mutex::new(None);
        let stat = Stat::function([field.clone()], move |group| {
            let mut cache = cached.lock().unwrap();
            let input = group.numeric(DataRole::X)?;
            if let Some((members, output)) = cache.take() {
                assert!(group
                    .result()
                    .numeric(&field, input)?
                    .members([Some(members)])
                    .is_err());
                return Ok(output);
            }
            assert!(group.result().members([]).is_err());
            assert!(group
                .result()
                .numeric(&field, input.clone())?
                .members([])
                .is_err());
            let members = group.take([0])?;
            let output = group
                .result()
                .numeric(&field, input)?
                .members([Some(members.clone())])?;
            *cache = Some((members, output.clone()));
            Ok(output)
        })?;
        let first = stat.compute(&layer)?;
        assert!(stat.compute(&layer).is_err());
        let retry = stat.compute(&layer)?;
        assert_ne!(
            first[0].domains()[0].reference(),
            retry[0].domains()[0].reference()
        );
        Ok(())
    }

    #[test]
    fn callback_cancellation_discards_a_completed_group() -> Result<()> {
        let field = StatField::numeric("value")?;
        let token = CancelToken::new();
        let cancel = token.clone();
        let stat = Stat::function([field.clone()], move |group| {
            cancel.cancel();
            group
                .result()
                .numeric(&field, NumericValues::new("value", Vec::new()))?
                .members([])
        })?;
        let layer = Layer::new([Element::point()]).x(NumericValues::new("x", [1.]))?;
        assert!(stat
            .compute_with_operation(&layer, &OperationOptions::default().cancellation(token))
            .is_err());
        let result = stat.compute(&layer)?;
        assert_eq!(result[0].domains()[0].shape(), [0]);
        Ok(())
    }
}
