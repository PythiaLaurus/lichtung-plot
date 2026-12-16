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
    divisor: u64,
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
            divisor: axis.divisor.to_bits(),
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
    fn try_copy(&self) -> Result<Self>;
}

impl SharedCacheValue for (NumericTickPlan, Vec<AxisValue>) {
    fn try_copy(&self) -> Result<Self> {
        Ok((
            self.0.try_copy()?,
            crate::data::source::collect_source(self.1.iter().cloned().map(Ok))?,
        ))
    }
}

impl SharedCacheValue for SharedMinorPlan {
    fn try_copy(&self) -> Result<Self> {
        SharedMinorPlan::try_copy(self)
    }
}

impl SharedCacheValue for SecondaryTickPlan {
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

fn cache_lock<T>(
    entries: &Mutex<Vec<T>>,
) -> std::result::Result<MutexGuard<'_, Vec<T>>, PlanError> {
    entries.lock().map_err(|_| {
        PlanError::Fatal(Error::Render(
            "shared tick cache synchronization failed".into(),
        ))
    })
}

impl<K: Copy + PartialEq, V: SharedCacheValue> SharedTickCache<K, V> {
    pub(crate) fn resolve(
        &self,
        owner: &OwnerInfo,
        view: K,
        generate: impl FnOnce(&OwnerInfo) -> std::result::Result<V, PlanError>,
    ) -> std::result::Result<V, PlanError> {
        crate::operation::check().map_err(PlanError::Fatal)?;
        {
            let entries = cache_lock(&self.entries)?;
            if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == view) {
                return cached.try_copy().map_err(PlanError::Fatal);
            }
        }
        let generated = generate(owner)?;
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

fn shared_owner_scope(
    axis: &AxisRef,
    occurrence: Option<usize>,
    ordinal: usize,
    first_slot: usize,
) -> Result<String> {
    crate::operation::check()?;
    let identity = occurrence.unwrap_or(first_slot);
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

#[derive(Debug)]
pub(crate) struct CanvasSharedTickGroup {
    pub(crate) axis: AxisRef,
    pub(crate) members: Vec<PlotOccurrenceId>,
    pub(crate) owner: OwnerInfo,
    pub(crate) major: SharedTickCache<SharedTickView, (NumericTickPlan, Vec<AxisValue>)>,
    pub(crate) minor: SharedTickCache<SharedMinorView, SharedMinorPlan>,
    pub(crate) secondary: SharedTickCache<SharedTickView, SecondaryTickPlan>,
}

impl CanvasSharedTickGroup {
    pub(crate) fn new(
        axis: AxisRef,
        members: Vec<PlotOccurrenceId>,
        ordinal: usize,
        registrations: &[PlotRegistrationBuild<'_>],
    ) -> Result<Arc<Self>> {
        crate::operation::check()?;
        let first = members
            .first()
            .ok_or_else(|| Error::Render("shared Canvas tick group is empty".into()))?;
        let first_owner = &registrations[first.slot].scope.axis_numeric_owner;
        let mut kind = first_owner.kind;
        for member in &members {
            crate::operation::check()?;
            if registrations[member.slot].scope.axis_numeric_owner.kind != kind {
                kind = None;
                break;
            }
        }
        let scope = shared_owner_scope(&axis, first_owner.canvas_occurrence, ordinal, first.slot)?;
        let owner = OwnerInfo {
            kind,
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: None,
            canvas_occurrence: first_owner.canvas_occurrence,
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
            major: SharedTickCache::new(),
            minor: SharedTickCache::new(),
            secondary: SharedTickCache::new(),
        }))
    }
}
