//! One operation-local shared tick view per actual Canvas group and axis.

use std::sync::{Arc, Mutex};

use crate::coordinates::time::{PreparedTemporalAxis, TemporalKind};
use crate::coordinates::AxisRef;
use crate::layout::fit::PlanError;
use crate::layout::{NumericTickPlan, RangeProvenance};
use crate::numeric::context::OwnerInfo;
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
    pub(crate) numeric: Option<Arc<crate::numeric::set::FormattedSet>>,
    pub(crate) source_indices: Option<Vec<usize>>,
}

#[derive(Debug, Clone)]
pub(crate) struct SecondaryTickPlan {
    pub(crate) positions: Vec<f64>,
    pub(crate) labels: Vec<String>,
    pub(crate) numeric: Option<Arc<crate::numeric::set::FormattedSet>>,
    pub(crate) operands: Vec<crate::numeric::operand::Operand>,
    pub(crate) source_indices: Vec<usize>,
    pub(crate) source: crate::layout::TickSource,
}

impl SharedMinorPlan {
    pub(crate) fn from_records(records: crate::layout::panel::MinorRecords) -> Self {
        let positions = records.ticks.iter().map(|tick| tick.position).collect();
        let labels = records.ticks.into_iter().map(|tick| tick.label).collect();
        Self {
            positions,
            labels,
            numeric: records.numeric,
            source_indices: records.source_indices,
        }
    }

    pub(crate) fn into_records(self) -> crate::layout::panel::MinorRecords {
        let ticks = self
            .positions
            .into_iter()
            .zip(self.labels)
            .map(|(position, label)| crate::layout::AxisTick::new(position, label))
            .collect();
        crate::layout::panel::MinorRecords {
            ticks,
            numeric: self.numeric,
            source_indices: self.source_indices,
        }
    }
}

#[derive(Debug)]
struct MajorEntry {
    view: SharedTickView,
    ticks: NumericTickPlan,
    temporal_values: Vec<crate::coordinates::AxisValue>,
}

#[derive(Debug)]
struct MinorEntry {
    view: SharedMinorView,
    plan: SharedMinorPlan,
}

#[derive(Debug)]
struct SecondaryEntry {
    view: SharedTickView,
    plan: SecondaryTickPlan,
}

#[derive(Debug, Default)]
struct SharedTickCache {
    major: Vec<MajorEntry>,
    minor: Vec<MinorEntry>,
    secondary: Vec<SecondaryEntry>,
}

#[derive(Debug)]
pub(crate) struct CanvasSharedTickGroup {
    pub(crate) axis: AxisRef,
    pub(crate) members: Vec<PlotOccurrenceId>,
    pub(crate) owner: OwnerInfo,
    cache: Mutex<SharedTickCache>,
}

impl CanvasSharedTickGroup {
    pub(crate) fn new(
        axis: AxisRef,
        members: Vec<PlotOccurrenceId>,
        prefix_address: &crate::layout::ComponentAddress,
        ordinal: usize,
        registrations: &[PlotRegistrationBuild<'_>],
    ) -> Result<Arc<Self>> {
        let first = members
            .first()
            .ok_or_else(|| Error::Render("shared Canvas tick group is empty".into()))?;
        let mut kind = registrations[first.slot].scope.axis_numeric_owner.kind;
        for member in &members {
            if registrations[member.slot].scope.axis_numeric_owner.kind != kind {
                kind = None;
                break;
            }
        }
        let mut scope = String::new();
        let text = format!("shared canvas {axis:?} ticks at {prefix_address:?} group {ordinal}");
        crate::data::source::reserve_source_string(&mut scope, text.len())?;
        scope.push_str(&text);
        let scope = crate::data::source::copy_source_string(&scope)?;
        let owner = OwnerInfo {
            kind,
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: None,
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
            cache: Mutex::default(),
        }))
    }

    pub(crate) fn contains(&self, id: &PlotOccurrenceId) -> bool {
        self.members.contains(id)
    }

    pub(crate) fn resolve_major(
        &self,
        view: SharedTickView,
        generate: impl FnOnce(
            &OwnerInfo,
        ) -> std::result::Result<
            (NumericTickPlan, Vec<crate::coordinates::AxisValue>),
            PlanError,
        >,
    ) -> std::result::Result<(NumericTickPlan, Vec<crate::coordinates::AxisValue>), PlanError> {
        {
            let cache = self
                .cache
                .lock()
                .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
            if let Some(entry) = cache.major.iter().find(|entry| entry.view == view) {
                return Ok((entry.ticks.clone(), entry.temporal_values.clone()));
            }
        }
        let generated = generate(&self.owner)?;
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
        if let Some(entry) = cache.major.iter().find(|entry| entry.view == view) {
            return Ok((entry.ticks.clone(), entry.temporal_values.clone()));
        }
        cache.major.push(MajorEntry {
            view,
            ticks: generated.0.clone(),
            temporal_values: generated.1.clone(),
        });
        Ok(generated)
    }

    pub(crate) fn resolve_secondary(
        &self,
        view: SharedTickView,
        generate: impl FnOnce(&OwnerInfo) -> std::result::Result<SecondaryTickPlan, PlanError>,
    ) -> std::result::Result<SecondaryTickPlan, PlanError> {
        {
            let cache = self
                .cache
                .lock()
                .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
            if let Some(entry) = cache.secondary.iter().find(|entry| entry.view == view) {
                return Ok(entry.plan.clone());
            }
        }
        let plan = generate(&self.owner)?;
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
        if let Some(entry) = cache.secondary.iter().find(|entry| entry.view == view) {
            return Ok(entry.plan.clone());
        }
        cache.secondary.push(SecondaryEntry {
            view,
            plan: plan.clone(),
        });
        Ok(plan)
    }

    pub(crate) fn resolve_minor(
        &self,
        view: SharedMinorView,
        generate: impl FnOnce(&OwnerInfo) -> std::result::Result<SharedMinorPlan, PlanError>,
    ) -> std::result::Result<SharedMinorPlan, PlanError> {
        {
            let cache = self
                .cache
                .lock()
                .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
            if let Some(entry) = cache.minor.iter().find(|entry| entry.view == view) {
                return Ok(entry.plan.clone());
            }
        }
        let plan = generate(&self.owner)?;
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| Error::Render("shared tick cache synchronization failed".into()))?;
        if let Some(entry) = cache.minor.iter().find(|entry| entry.view == view) {
            return Ok(entry.plan.clone());
        }
        cache.minor.push(MinorEntry {
            view,
            plan: plan.clone(),
        });
        Ok(plan)
    }
}
