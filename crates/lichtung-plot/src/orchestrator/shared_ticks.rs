//! One operation-local shared tick view per actual Canvas group and axis.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::coordinates::time::{PreparedTemporalAxis, TemporalKind};
use crate::coordinates::{AxisRef, AxisValue};
use crate::layout::fit::PlanError;
use crate::layout::{NumericTickPlan, RangeProvenance, TickSource};
use crate::numeric::context::OwnerInfo;
use crate::numeric::operand::Operand;
use crate::numeric::set::FormattedSet;
use crate::orchestrator::registration::{PlotOccurrenceId, PlotRegistrationBuild};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TemporalTickView {
    kind: TemporalKind,
    origin: (u64, u64),
    divisor: (u64, u64),
    lower: (u64, u64),
    upper: (u64, u64),
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the two halves of a u128 are exact u64 bit patterns"
)]
fn i128_bits(value: i128) -> (u64, u64) {
    let bits = value.cast_unsigned();
    (bits as u64, (bits >> 64) as u64)
}

impl TemporalTickView {
    fn new(axis: &PreparedTemporalAxis) -> Self {
        Self {
            kind: axis.kind(),
            origin: i128_bits(axis.origin),
            divisor: i128_bits(axis.divisor.cast_signed()),
            lower: i128_bits(axis.lower),
            upper: i128_bits(axis.upper),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SharedTickView {
    domain: (u64, u64),
    provenance: RangeProvenance,
    span: u64,
    labels_visible: bool,
    temporal: Option<TemporalTickView>,
}

impl SharedTickView {
    pub(crate) fn new(
        extent: crate::orchestrator::registration::DisplayExtent,
        provenance: RangeProvenance,
        span: f64,
        labels_visible: bool,
        temporal: Option<&PreparedTemporalAxis>,
    ) -> Self {
        Self {
            domain: (extent.lower.to_bits(), extent.upper.to_bits()),
            provenance,
            span: span.to_bits(),
            labels_visible,
            temporal: temporal.map(TemporalTickView::new),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SharedMinorView {
    major: SharedTickView,
    enabled: bool,
    labels_visible: bool,
}

impl SharedMinorView {
    pub(crate) const fn new(major: SharedTickView, enabled: bool, labels_visible: bool) -> Self {
        Self {
            major,
            enabled,
            labels_visible,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SharedMinorPlan {
    pub(crate) positions: Vec<f64>,
    pub(crate) labels: Vec<String>,
    pub(crate) numeric: Option<Arc<FormattedSet>>,
    pub(crate) source_indices: Option<Vec<usize>>,
}

#[derive(Debug, Clone)]
pub(crate) struct SecondaryTickPlan {
    pub(crate) positions: Vec<f64>,
    pub(crate) labels: Vec<String>,
    pub(crate) numeric: Option<Arc<FormattedSet>>,
    pub(crate) operands: Vec<Operand>,
    pub(crate) source_indices: Vec<usize>,
    pub(crate) source: TickSource,
}

impl SecondaryTickPlan {
    pub(crate) fn try_copy(&self) -> Result<Self> {
        Ok(Self {
            positions: crate::data::source::collect_source(self.positions.iter().copied().map(Ok))?,
            labels: crate::data::source::collect_source(
                self.labels
                    .iter()
                    .map(|label| crate::data::source::copy_source_string(label)),
            )?,
            numeric: self.numeric.clone(),
            operands: crate::data::source::collect_source(self.operands.iter().cloned().map(Ok))?,
            source_indices: crate::data::source::collect_source(
                self.source_indices.iter().copied().map(Ok),
            )?,
            source: self.source,
        })
    }
}

impl SharedMinorPlan {
    pub(crate) fn from_records(records: crate::layout::panel::MinorRecords) -> Result<Self> {
        let positions = crate::data::source::collect_source(
            records.ticks.iter().map(|tick| Ok(tick.position)),
        )?;
        let labels = crate::data::source::collect_source(
            records.ticks.into_iter().map(|tick| Ok(tick.label)),
        )?;
        Ok(Self {
            positions,
            labels,
            numeric: records.numeric,
            source_indices: records.source_indices,
        })
    }

    pub(crate) fn try_copy(&self) -> Result<Self> {
        Ok(Self {
            positions: crate::data::source::collect_source(self.positions.iter().copied().map(Ok))?,
            labels: crate::data::source::collect_source(
                self.labels
                    .iter()
                    .map(|label| crate::data::source::copy_source_string(label)),
            )?,
            numeric: self.numeric.clone(),
            source_indices: self
                .source_indices
                .as_ref()
                .map(|indices| crate::data::source::collect_source(indices.iter().copied().map(Ok)))
                .transpose()?,
        })
    }

    pub(crate) fn into_records(self) -> Result<crate::layout::panel::MinorRecords> {
        let ticks = crate::data::source::collect_source(
            self.positions
                .into_iter()
                .zip(self.labels)
                .map(|(position, label)| Ok(crate::layout::AxisTick::new(position, label))),
        )?;
        Ok(crate::layout::panel::MinorRecords {
            ticks,
            numeric: self.numeric,
            source_indices: self.source_indices,
        })
    }
}

pub(crate) trait SharedCacheValue: Sized {
    fn pending() -> Self;
    fn try_copy(&self) -> Result<Self>;
}

impl SharedCacheValue for (NumericTickPlan, Vec<AxisValue>) {
    fn pending() -> Self {
        (
            NumericTickPlan {
                ticks: Vec::new(),
                source: TickSource::EXACT,
                numeric: None,
                unlabelled: None,
                temporal_context: None,
            },
            Vec::new(),
        )
    }

    fn try_copy(&self) -> Result<Self> {
        Ok((
            self.0.try_copy()?,
            crate::data::source::collect_source(self.1.iter().cloned().map(Ok))?,
        ))
    }
}

impl SharedCacheValue for SharedMinorPlan {
    fn pending() -> Self {
        Self {
            positions: Vec::new(),
            labels: Vec::new(),
            numeric: None,
            source_indices: None,
        }
    }

    fn try_copy(&self) -> Result<Self> {
        SharedMinorPlan::try_copy(self)
    }
}

impl SharedCacheValue for SecondaryTickPlan {
    fn pending() -> Self {
        Self {
            positions: Vec::new(),
            labels: Vec::new(),
            numeric: None,
            operands: Vec::new(),
            source_indices: Vec::new(),
            source: TickSource::EXACT,
        }
    }

    fn try_copy(&self) -> Result<Self> {
        SecondaryTickPlan::try_copy(self)
    }
}

#[derive(Debug)]
pub(crate) struct SharedTickCache<K, V> {
    entries: Mutex<Vec<(K, V)>>,
}

impl<K, V> SharedTickCache<K, V> {
    fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }
}

fn cache_lock<T>(entries: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    entries
        .lock()
        .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))
}

impl<K: Copy + PartialEq, V: SharedCacheValue> SharedTickCache<K, V> {
    pub(crate) fn resolve(
        &self,
        group: &CanvasSharedTickGroup,
        view: K,
        generate: impl FnOnce(&OwnerInfo) -> std::result::Result<V, PlanError>,
    ) -> std::result::Result<V, PlanError> {
        crate::operation::check().map_err(PlanError::Fatal)?;
        // The first tree assignment only discovers the members' actual plot
        // boxes. Do not generate or cache ticks for a partial/local span.
        if group.cross_level && group.span()?.is_none() {
            return Ok(V::pending());
        }
        {
            let entries = cache_lock(&self.entries)?;
            if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == view) {
                return cached.try_copy().map_err(PlanError::Fatal);
            }
        }
        let generated = generate(&group.owner)?;
        crate::operation::check().map_err(PlanError::Fatal)?;
        let mut entries = cache_lock(&self.entries)?;
        if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == view) {
            return cached.try_copy().map_err(PlanError::Fatal);
        }
        let stored = generated.try_copy().map_err(PlanError::Fatal)?;
        crate::layout::fit::reserve_growth(&mut entries, 1, "shared tick cache entries")
            .map_err(PlanError::Fatal)?;
        entries.push((view, stored));
        Ok(generated)
    }
}

fn decimal_digits(mut value: usize) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

fn shared_owner_scope(axis: &AxisRef, identity: usize, ordinal: usize) -> Result<String> {
    crate::operation::check()?;
    let axis_len = match axis {
        AxisRef::X | AxisRef::Y => 1,
        AxisRef::Secondary { side, index } => {
            "secondary-".len() + side.as_str().len() + 1 + decimal_digits(*index)
        }
        AxisRef::Floating(name) => "floating-".len() + name.len(),
    };
    let prefix = "shared canvas ";
    let axis_prefix = " axis ";
    let group_prefix = " group ";
    let length = prefix.len()
        + decimal_digits(identity)
        + axis_prefix.len()
        + axis_len
        + group_prefix.len()
        + decimal_digits(ordinal);
    let mut scope = String::new();
    crate::data::source::reserve_source_string(&mut scope, length)?;
    scope.push_str(prefix);
    write!(scope, "{identity}").expect("precomputed shared tick scope length");
    scope.push_str(axis_prefix);
    match axis {
        AxisRef::X => scope.push('x'),
        AxisRef::Y => scope.push('y'),
        AxisRef::Secondary { side, index } => {
            scope.push_str("secondary-");
            scope.push_str(side.as_str());
            scope.push('-');
            write!(scope, "{index}").expect("precomputed shared tick scope length");
        }
        AxisRef::Floating(name) => {
            scope.push_str("floating-");
            scope.push_str(name);
        }
    }
    scope.push_str(group_prefix);
    write!(scope, "{ordinal}").expect("precomputed shared tick scope length");
    Ok(scope)
}

#[derive(Debug, Clone, PartialEq)]
enum SharedNumericExact {
    Rich(Vec<crate::layout::DisplayTick>),
    Plain(Vec<crate::coordinates::AxisTick>),
}

/// One merged authored tick policy for a shared Canvas range group.
/// Automatic member defaults participate as absence; explicit declarations win
/// when they agree and reject before any locator or formatter callback runs.
#[derive(Debug, Clone, PartialEq)]
struct MergedTicks {
    pub(crate) numeric_exact: Option<SharedNumericExact>,
    pub(crate) temporal_exact: Option<Vec<crate::coordinates::time::TemporalExactTick>>,
    pub(crate) generation: crate::coordinates::TickGeneration,
    pub(crate) time_generation: Option<crate::coordinates::TimeTicks>,
    pub(crate) format: Option<Arc<crate::NumericFormat>>,
    pub(crate) minor_ticks: crate::coordinates::MinorTicks,
}

#[derive(Clone, Copy)]
enum SharedNumericRef<'a> {
    Rich(&'a [crate::layout::DisplayTick]),
    Plain(&'a [crate::coordinates::AxisTick]),
}

impl SharedNumericRef<'_> {
    fn same(self, other: Self) -> bool {
        match (self, other) {
            (Self::Rich(a), Self::Rich(b)) => a == b,
            (Self::Plain(a), Self::Plain(b)) => a == b,
            _ => false,
        }
    }

    fn copy(self) -> Result<SharedNumericExact> {
        match self {
            Self::Rich(values) => Ok(SharedNumericExact::Rich(
                crate::data::source::collect_source(
                    values.iter().map(crate::layout::DisplayTick::try_copy),
                )?,
            )),
            Self::Plain(values) => Ok(SharedNumericExact::Plain(
                crate::data::source::collect_source(values.iter().map(|tick| {
                    Ok(crate::coordinates::AxisTick::new(
                        tick.position,
                        crate::data::source::copy_source_string(&tick.label)?,
                    ))
                }))?,
            )),
        }
    }
}

struct SharedPolicySource<'a> {
    numeric: Option<SharedNumericRef<'a>>,
    temporal: Option<&'a [crate::coordinates::time::TemporalExactTick]>,
    generation: &'a crate::coordinates::TickGeneration,
    time_generation: Option<&'a crate::coordinates::TimeTicks>,
    format: Option<&'a Arc<crate::NumericFormat>>,
    minor: &'a crate::coordinates::MinorTicks,
}

impl MergedTicks {
    #[expect(
        clippy::too_many_lines,
        reason = "one merge resolves explicit tick sources, generated policies, formats and minor strategies with conflict diagnostics"
    )]
    fn resolve<'a>(
        context: &str,
        sources: impl IntoIterator<Item = SharedPolicySource<'a>>,
    ) -> Result<Self> {
        let mut numeric_ref: Option<SharedNumericRef<'a>> = None;
        let mut temporal_ref: Option<&'a [crate::coordinates::time::TemporalExactTick]> = None;
        let mut generated = None;
        let mut time = crate::coordinates::TimeTicks::automatic();
        let mut format: Option<&'a Arc<crate::NumericFormat>> = None;
        let mut minor: Option<&'a crate::coordinates::MinorTicks> = None;
        let mut minor_format: Option<&'a Arc<crate::NumericFormat>> = None;
        for source in sources {
            crate::operation::check()?;
            if source.numeric.is_some() && source.temporal.is_some() {
                return Err(Error::Data(
                    format!("{context}: conflicting explicit tick sources").into(),
                ));
            }
            if let Some(numeric) = source.numeric {
                if let Some(previous) = numeric_ref {
                    if !previous.same(numeric) {
                        return Err(Error::Data(
                            format!("{context}: conflicting explicit tick sources").into(),
                        ));
                    }
                } else {
                    numeric_ref = Some(numeric);
                }
            }
            if let Some(temporal) = source.temporal {
                if let Some(previous) = temporal_ref {
                    if previous.len() != temporal.len()
                        || previous.iter().zip(temporal).any(|(a, b)| {
                            a.position.temporal_kind() != b.position.temporal_kind()
                                || a.position.exact_temporal() != b.position.exact_temporal()
                                || a.label != b.label
                        })
                    {
                        return Err(Error::Data(
                            format!("{context}: conflicting explicit temporal tick sources").into(),
                        ));
                    }
                } else {
                    temporal_ref = Some(temporal);
                }
            }
            let has_exact = source.numeric.is_some() || source.temporal.is_some();
            if !has_exact {
                if !source.generation.is_automatic()
                    && *generated.get_or_insert(source.generation) != source.generation
                {
                    return Err(Error::Data(
                        format!("{context}: conflicting explicit tick positioning policies").into(),
                    ));
                }
                if let Some(other) = source.time_generation {
                    time.merge_shared(other, context)?;
                }
            }
            if let Some(candidate) = source.format {
                match format {
                    Some(previous) if previous != candidate => {
                        return Err(Error::Data(
                            format!("{context}: conflicting explicit tick formats").into(),
                        ));
                    }
                    Some(_) => {}
                    None => format = Some(candidate),
                }
            }
            if !matches!(
                source.minor.kind,
                crate::coordinates::scale::MinorTickKind::None
            ) || source.minor.show_labels
            {
                match minor {
                    Some(previous)
                        if previous.kind != source.minor.kind
                            || previous.show_labels != source.minor.show_labels =>
                    {
                        return Err(Error::Data(
                            format!("{context}: conflicting explicit minor tick settings").into(),
                        ));
                    }
                    Some(_) => {}
                    None => minor = Some(source.minor),
                }
            }
            if let Some(candidate) = &source.minor.format {
                match minor_format {
                    Some(previous) if previous != candidate => {
                        return Err(Error::Data(
                            format!("{context}: conflicting explicit minor tick formats").into(),
                        ));
                    }
                    Some(_) => {}
                    None => minor_format = Some(candidate),
                }
            }
        }
        if numeric_ref.is_some() && temporal_ref.is_some() {
            return Err(Error::Data(
                format!("{context}: conflicting explicit numeric and temporal tick sources").into(),
            ));
        }
        let exact = numeric_ref.is_some() || temporal_ref.is_some();
        if exact && (generated.is_some() || !time.automatic_locator()) {
            return Err(Error::Data(
                format!("{context}: conflicting explicit manual and generated tick policies")
                    .into(),
            ));
        }
        let numeric_exact = numeric_ref.map(SharedNumericRef::copy).transpose()?;
        let temporal_exact = temporal_ref
            .map(|ticks| {
                crate::data::source::collect_source(
                    ticks.iter().map(crate::layout::DisplayTick::try_copy),
                )
            })
            .transpose()?;
        let generation = generated.cloned().unwrap_or_default();
        let time_generation = (!time.is_automatic()).then_some(time);
        let mut minor_ticks = crate::coordinates::MinorTicks::none();
        if let Some(minor) = minor {
            use crate::coordinates::scale::MinorTickKind;
            minor_ticks.kind = match &minor.kind {
                MinorTickKind::Positions(values) => MinorTickKind::Positions(
                    crate::data::source::collect_source(values.iter().copied().map(Ok))?,
                ),
                other => other.clone(),
            };
            minor_ticks.show_labels = minor.show_labels;
        }
        minor_ticks.format = minor_format.cloned();
        Ok(Self {
            numeric_exact,
            temporal_exact,
            generation,
            time_generation,
            format: format.cloned(),
            minor_ticks,
        })
    }
}

/// One immutable policy per group. Secondary geometry, visibility and
/// titles remain local; only tick fields are shared.
#[derive(Debug)]
pub(crate) enum SharedTickPolicy {
    Primary(crate::layout::AuthoredAxisSpec),
    Secondary(crate::coordinates::AxisOptions),
}

impl SharedTickPolicy {
    pub(crate) fn primary(&self) -> &crate::layout::AuthoredAxisSpec {
        let Self::Primary(spec) = self else {
            unreachable!("primary group")
        };
        spec
    }

    pub(crate) fn secondary(&self) -> &crate::coordinates::AxisOptions {
        let Self::Secondary(opts) = self else {
            unreachable!("secondary group")
        };
        opts
    }

    pub(crate) fn resolve_primary(
        context: &str,
        specs: &[&crate::layout::AuthoredAxisSpec],
    ) -> Result<Self> {
        let merged = MergedTicks::resolve(
            context,
            specs.iter().map(|spec| SharedPolicySource {
                numeric: spec.exact_ticks.as_deref().map(SharedNumericRef::Rich),
                temporal: spec.temporal_exact_ticks.as_deref(),
                generation: &spec.generation,
                time_generation: spec.time_generation.as_ref(),
                format: spec.format.as_ref(),
                minor: &spec.minor_ticks,
            }),
        )?;
        let base = specs[0];
        let mut categories = None;
        for spec in specs {
            if !spec.category_labels.is_all()
                && *categories.get_or_insert(&spec.category_labels) != &spec.category_labels
            {
                return Err(Error::Data(
                    format!("{context}: conflicting category label selections").into(),
                ));
            }
        }
        Ok(Self::Primary(crate::layout::AuthoredAxisSpec {
            units: base.units.clone(),
            scale: base.scale.clone(),
            reversed: base.reversed,
            breaks: crate::data::source::collect_source(base.breaks.iter().copied().map(Ok))?,
            window: specs.iter().find_map(|spec| spec.window),
            temporal_window: specs
                .iter()
                .find_map(|spec| spec.temporal_window.as_ref())
                .cloned(),
            category_labels: categories.cloned().unwrap_or_default(),
            exact_ticks: match merged.numeric_exact {
                Some(SharedNumericExact::Rich(ticks)) => Some(ticks),
                Some(SharedNumericExact::Plain(_)) => unreachable!("primary tick labels use Text"),
                None => None,
            },
            temporal_exact_ticks: merged.temporal_exact,
            time_generation: merged.time_generation,
            generation: merged.generation,
            format: merged.format,
            minor_ticks: merged.minor_ticks,
            window_type_error: None,
        }))
    }

    pub(crate) fn resolve_secondary<'a>(
        context: &str,
        options: impl Iterator<Item = &'a crate::coordinates::AxisOptions>,
    ) -> Result<Self> {
        let merged = MergedTicks::resolve(
            context,
            options.map(|options| SharedPolicySource {
                numeric: options
                    .inherited_ticks
                    .as_deref()
                    .map(SharedNumericRef::Rich)
                    .or_else(|| options.exact_ticks.as_deref().map(SharedNumericRef::Plain)),
                temporal: options.temporal_exact_ticks.as_deref(),
                generation: &options.generation,
                time_generation: options.time_generation.as_ref(),
                format: options.format.as_ref(),
                minor: &options.minor_ticks,
            }),
        )?;
        let mut opts = crate::coordinates::AxisOptions::new();
        match merged.numeric_exact {
            Some(SharedNumericExact::Rich(ticks)) => opts.inherited_ticks = Some(ticks),
            Some(SharedNumericExact::Plain(ticks)) => opts.exact_ticks = Some(ticks),
            None => {}
        }
        opts.temporal_exact_ticks = merged.temporal_exact;
        opts.time_generation = merged.time_generation;
        opts.generation = merged.generation;
        opts.format = merged.format;
        opts.minor_ticks = merged.minor_ticks;
        Ok(Self::Secondary(opts))
    }
}

#[derive(Debug)]
pub(crate) struct CanvasSharedTickGroup {
    span: Mutex<Option<f64>>,
    pub(crate) cross_level: bool,
    pub(crate) axis: AxisRef,
    pub(crate) members: Vec<PlotOccurrenceId>,
    pub(crate) owner: OwnerInfo,
    pub(crate) policy: SharedTickPolicy,
    pub(crate) major: SharedTickCache<SharedTickView, (NumericTickPlan, Vec<AxisValue>)>,
    pub(crate) minor: SharedTickCache<SharedMinorView, SharedMinorPlan>,
    pub(crate) secondary: SharedTickCache<SharedTickView, SecondaryTickPlan>,
}

impl CanvasSharedTickGroup {
    pub(crate) fn set_span(&self, span: Option<f64>) -> Result<()> {
        *cache_lock(&self.span)? = span;
        Ok(())
    }

    pub(crate) fn span(&self) -> Result<Option<f64>> {
        Ok(*cache_lock(&self.span)?)
    }

    pub(crate) fn new(
        axis: AxisRef,
        members: Vec<PlotOccurrenceId>,
        (level, ordinal): (usize, usize),
        policy: SharedTickPolicy,
        registrations: &[PlotRegistrationBuild<'_>],
    ) -> Result<Arc<Self>> {
        crate::operation::check()?;
        let first = members
            .first()
            .ok_or_else(|| Error::Render("shared Canvas tick group is empty".into()))?;
        let first_owner = &registrations[first.slot].scope.axis_numeric_owner;
        let mut kind = first_owner.kind;
        let mut cross_level = false;
        for member in &members {
            crate::operation::check()?;
            let owner = &registrations[member.slot].scope.axis_numeric_owner;
            // A row producer lives below the Canvas cell even at this level.
            cross_level |= owner.canvas_occurrence != Some(level)
                || registrations[member.slot].source.has_facets();
            if owner.kind != kind {
                kind = None;
            }
        }
        let scope = shared_owner_scope(&axis, level, ordinal)?;
        let owner = OwnerInfo {
            kind,
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: None,
            canvas_occurrence: Some(level),
            component_rail: None,
            plot_occurrence: None,
            free_panel: None,
            facet: None,
            original_facet: None,
            shared: true,
            scope: Some(scope),
            alpha_guide: None,
            matrix_variable: None,
        };
        Ok(Arc::new(Self {
            axis,
            members,
            owner,
            policy,
            span: Mutex::default(),
            cross_level,
            major: SharedTickCache::new(),
            minor: SharedTickCache::new(),
            secondary: SharedTickCache::new(),
        }))
    }
}
