//! Isolated tick picking support for independent Canvas axes.

use std::sync::Mutex;

use crate::coordinates::{AxisRef, AxisValue};
use crate::data::RawKey;
use crate::elements::picking::PickCollector;
use crate::guides::{AxisTickHit, GuideHit};
use crate::layout::panel::UnlabelledOperands;
use crate::layout::PanelPath;
use crate::numeric::context::Identity;
use crate::numeric::set::FormattedSet;
use crate::{Error, Result};

use super::super::FrozenAxisPlan;

/// Scientific tick values retained alongside an independent [`AxisPanelPlan`](super::AxisPanelPlan)
/// only during `render_for_picking()`. Ordinary publication stores `None`.
#[derive(Debug, Clone)]
pub(super) struct AxisTickPickData {
    /// Exact temporal major tick values in source order, matching `FrozenAxisPlan::ticks`.
    temporal_major: Option<Vec<AxisValue>>,
    /// Original pre-filter source indices for temporal ticks when filtering removed slots.
    temporal_source_indices: Option<Vec<usize>>,
    /// Original category keys in final explicit order, matching `FrozenAxisPlan::ticks`.
    category_keys: Option<Vec<RawKey>>,
    /// Exact major numeric operands and optional callback slots when major labels are hidden.
    unlabelled_major: Option<UnlabelledOperands>,
    /// Exact minor numeric operands and optional declared slots when a frozen minor set is hidden.
    unlabelled_minor: Option<UnlabelledOperands>,
    /// Exact numeric minor tick positions when `FrozenAxisPlan::numeric[1]` and `unlabelled_minor` are absent.
    minor_positions: Vec<f64>,
    /// Original declared minor slots for `MinorTicks::positions` when `numeric[1]` and `unlabelled_minor` are absent.
    minor_source_indices: Option<Vec<usize>>,
}

impl AxisTickPickData {
    #[expect(
        clippy::too_many_arguments,
        reason = "captures all optional scientific tick metadata in one guarded constructor"
    )]
    pub(super) fn capture(
        capture: bool,
        temporal_major: Option<Vec<AxisValue>>,
        temporal_source_indices: Option<Vec<usize>>,
        category_keys: Option<&[RawKey]>,
        unlabelled_major: Option<UnlabelledOperands>,
        unlabelled_minor: Option<UnlabelledOperands>,
        minor_ticks: &[crate::layout::AxisTick],
        minor_numeric: Option<&FormattedSet>,
        minor_source_indices: Option<Vec<usize>>,
    ) -> Result<Option<Self>> {
        if !capture {
            return Ok(None);
        }
        let category_keys = category_keys
            .map(|keys| crate::data::source::collect_source(keys.iter().map(|k| Ok(k.clone()))))
            .transpose()?;
        let (minor_positions, minor_source_indices) = if category_keys.is_none()
            && minor_numeric.is_none()
            && unlabelled_minor.is_none()
        {
            (
                crate::data::source::collect_source(minor_ticks.iter().map(|t| Ok(t.position)))?,
                minor_source_indices,
            )
        } else {
            (Vec::new(), None)
        };
        Ok(Some(Self {
            temporal_major,
            temporal_source_indices,
            category_keys,
            unlabelled_major,
            unlabelled_minor,
            minor_positions,
            minor_source_indices,
        }))
    }
}

pub(super) fn unlabelled_from_set(set: &FormattedSet) -> Result<UnlabelledOperands> {
    let operands = crate::data::source::collect_source(set.members.iter().cloned().map(Ok))?;
    let has_explicit = set.context.as_deref().is_some_and(|ctx| {
        ctx.values
            .iter()
            .enumerate()
            .any(|(i, value)| matches!(value.identity, Identity::Tick(_, idx) if idx != i))
    });
    let source_indices = if has_explicit {
        Some(crate::data::source::collect_source(
            (0..operands.len()).map(|i| Ok(source_index_from_set(set, i))),
        )?)
    } else {
        None
    };
    Ok(UnlabelledOperands {
        operands,
        source_indices,
    })
}

pub(super) fn try_copy_unlabelled(source: &UnlabelledOperands) -> Result<UnlabelledOperands> {
    Ok(UnlabelledOperands {
        operands: crate::data::source::collect_source(source.operands.iter().cloned().map(Ok))?,
        source_indices: source
            .source_indices
            .as_deref()
            .map(|indices| crate::data::source::collect_source(indices.iter().copied().map(Ok)))
            .transpose()?,
    })
}

/// Registers guide pick owners for drawn independent axis ticks during final scene capture.
pub(in crate::layout::panel::axis_frame_grid) struct TickOwnerEmitter<'a> {
    panel: &'a PanelPath,
    axis: &'a AxisRef,
    data: &'a AxisTickPickData,
    picking: &'a Mutex<PickCollector>,
}

impl<'a> TickOwnerEmitter<'a> {
    pub(super) const fn new(
        panel: &'a PanelPath,
        axis: &'a AxisRef,
        data: &'a AxisTickPickData,
        picking: &'a Mutex<PickCollector>,
    ) -> Self {
        Self {
            panel,
            axis,
            data,
            picking,
        }
    }

    pub(in crate::layout::panel::axis_frame_grid) fn register_major(
        &mut self,
        plan: &FrozenAxisPlan,
        index: usize,
    ) -> Result<u32> {
        let hit = if let Some(keys) = &self.data.category_keys {
            let key = keys.get(index).cloned().ok_or_else(|| {
                Error::Render("independent category tick pick metadata mismatch".into())
            })?;
            AxisTickHit::from_category(self.axis.clone(), index, key)
        } else if let Some(temporal) = &self.data.temporal_major {
            let value = temporal.get(index).cloned().ok_or_else(|| {
                Error::Render("independent temporal tick pick metadata mismatch".into())
            })?;
            let source_index = match self.data.temporal_source_indices.as_deref() {
                Some(indices) => *indices.get(index).ok_or_else(|| {
                    Error::Render("independent temporal tick source index metadata mismatch".into())
                })?,
                None => index,
            };
            AxisTickHit::from_axis_value(self.axis.clone(), false, source_index, value)?
        } else if let Some(unlabelled) = &self.data.unlabelled_major {
            let operand = unlabelled.operands.get(index).cloned().ok_or_else(|| {
                Error::Render("independent unlabelled tick operand metadata mismatch".into())
            })?;
            let source_index = match unlabelled.source_indices.as_deref() {
                Some(indices) => *indices.get(index).ok_or_else(|| {
                    Error::Render(
                        "independent unlabelled tick source index metadata mismatch".into(),
                    )
                })?,
                None => index,
            };
            AxisTickHit::from_operand(self.axis.clone(), false, source_index, operand)?
        } else if let Some(set) = plan.numeric[0].as_deref() {
            let operand = set.members.get(index).cloned().ok_or_else(|| {
                Error::Render("independent numeric tick operand metadata mismatch".into())
            })?;
            let source_index = source_index_from_set(set, index);
            AxisTickHit::from_operand(self.axis.clone(), false, source_index, operand)?
        } else {
            let position = plan
                .ticks
                .get(index)
                .ok_or_else(|| {
                    Error::Render("independent exact tick pick metadata mismatch".into())
                })?
                .position;
            AxisTickHit::from_axis_value(
                self.axis.clone(),
                false,
                index,
                AxisValue::Numeric(position),
            )?
        };
        self.register(hit)
    }

    pub(in crate::layout::panel::axis_frame_grid) fn register_minor(
        &mut self,
        plan: &FrozenAxisPlan,
        index: usize,
    ) -> Result<u32> {
        let hit = if let Some(unlabelled) = &self.data.unlabelled_minor {
            let operand = unlabelled.operands.get(index).cloned().ok_or_else(|| {
                Error::Render("independent unlabelled minor tick operand metadata mismatch".into())
            })?;
            let source_index = match unlabelled.source_indices.as_deref() {
                Some(indices) => *indices.get(index).ok_or_else(|| {
                    Error::Render(
                        "independent unlabelled minor tick source index metadata mismatch".into(),
                    )
                })?,
                None => index,
            };
            AxisTickHit::from_operand(self.axis.clone(), true, source_index, operand)?
        } else if let Some(set) = plan.numeric[1].as_deref() {
            let operand = set.members.get(index).cloned().ok_or_else(|| {
                Error::Render("independent minor tick operand metadata mismatch".into())
            })?;
            let source_index = source_index_from_set(set, index);
            AxisTickHit::from_operand(self.axis.clone(), true, source_index, operand)?
        } else {
            let position = *self.data.minor_positions.get(index).ok_or_else(|| {
                Error::Render("independent minor tick position metadata mismatch".into())
            })?;
            let source_index = match self.data.minor_source_indices.as_deref() {
                Some(indices) => *indices.get(index).ok_or_else(|| {
                    Error::Render("independent minor tick source index metadata mismatch".into())
                })?,
                None => index,
            };
            AxisTickHit::from_axis_value(
                self.axis.clone(),
                true,
                source_index,
                AxisValue::Numeric(position),
            )?
        };
        self.register(hit)
    }

    fn register(&mut self, hit: AxisTickHit) -> Result<u32> {
        self.picking
            .lock()
            .map_err(|_| Error::Render("axis tick pick collector synchronization failed".into()))?
            .register_guide_owner(self.panel, GuideHit::AxisTick(hit))
    }
}

fn source_index_from_set(set: &FormattedSet, fallback: usize) -> usize {
    set.context
        .as_deref()
        .and_then(|ctx| ctx.values.get(fallback))
        .and_then(|value| match value.identity {
            Identity::Tick(_, index) => Some(index),
            _ => None,
        })
        .unwrap_or(fallback)
}
