//! Independent event-lane collections and validation for `Plot::eventplot` / `Plot::eventplot_sets`.

use std::collections::HashSet;
use std::sync::Arc;

use super::{AxisValues, PlotInput};
use crate::{
    coordinates::Orientation,
    data::{
        source::{collect_source, reserve_source},
        RawKey, RawKeyValues,
    },
    CategoryValues, Error, Result,
};

/// One independent event lane in `Plot::eventplot_sets`, preserving its original key and empty state.
#[derive(Debug, Clone)]
pub(crate) struct EventSet {
    pub(crate) key: RawKey,
    pub(crate) times: AxisValues,
}

/// Source layout of an `Eventplot`: flat observation rows (single-lane or multi-lane)
/// or independent ragged keyed lanes (which may be empty).
#[derive(Debug, Clone)]
pub(crate) enum EventLayout {
    Rows {
        lanes: Option<CategoryValues>,
    },
    Sets {
        sets: Arc<[EventSet]>,
        /// Internal category-key table of length `k` retaining exact `RawKey` identities
        /// for categorical lane-axis resolution; never exposed as a synthetic `DataRole::Lane`.
        lane_keys: CategoryValues,
    },
}

impl EventLayout {
    pub(crate) fn lane_count(&self) -> Result<usize> {
        match self {
            Self::Rows { lanes: None } => Ok(1),
            Self::Rows { lanes: Some(lanes) } => {
                let mut seen = HashSet::new();
                for row in 0..lanes.len() {
                    crate::operation::check()?;
                    let key = lanes.get(row).flatten().ok_or_else(|| {
                        Error::Data(format!("eventplot lane contains null at row {row}").into())
                    })?;
                    seen.insert(key);
                }
                Ok(seen.len())
            }
            Self::Sets { sets, .. } => Ok(sets.len()),
        }
    }

    pub(crate) fn sets(&self) -> Option<&[EventSet]> {
        match self {
            Self::Sets { sets, .. } => Some(sets),
            Self::Rows { .. } => None,
        }
    }

    pub(crate) fn flat_lanes(&self) -> Option<&CategoryValues> {
        match self {
            Self::Rows { lanes } => lanes.as_ref(),
            Self::Sets { .. } => None,
        }
    }

    pub(crate) fn categorical_lane_values(&self) -> Option<&CategoryValues> {
        match self {
            Self::Rows { lanes } => lanes.as_ref(),
            Self::Sets { lane_keys, .. } => Some(lane_keys),
        }
    }
}

/// Join event time vectors across independent lanes (including empty lanes) into one
/// working `AxisValues` while keeping each lane's original domain untouched in `EventSet`.
pub(crate) fn join_event_times<'a>(
    parts: impl Iterator<Item = (&'a RawKey, &'a AxisValues)> + Clone,
) -> Result<AxisValues> {
    let first_ref = parts
        .clone()
        .find(|(_, axis)| !axis.is_empty())
        .or_else(|| parts.clone().next())
        .ok_or_else(|| Error::Data("eventplot_sets requires at least one lane".into()))?;
    let (_, first) = first_ref;
    let first_is_cat = matches!(first, AxisValues::Category(_) | AxisValues::Keys(_));
    for (key, axis) in parts.clone() {
        if axis.is_empty() && matches!(axis, AxisValues::Numeric(n) if n.get_unit().is_none()) {
            continue;
        }
        let is_cat = matches!(axis, AxisValues::Category(_) | AxisValues::Keys(_));
        if first_is_cat != is_cat
            || (!first_is_cat && first.temporal_kind() != axis.temporal_kind())
        {
            return Err(Error::Data(
                format!("eventplot_sets lane {key:?}: incompatible time coordinate kind").into(),
            ));
        }
    }
    let name = first.name();
    if first_is_cat {
        let mut labels = Vec::new();
        for (_, axis) in parts {
            if axis.is_empty() {
                continue;
            }
            reserve_source(&mut labels, axis.len())?;
            for slot in 0..axis.len() {
                crate::operation::check()?;
                let key = axis.position_key(slot).ok_or_else(|| {
                    Error::Data(format!("eventplot time contains null at row {slot}").into())
                })?;
                labels.push(key);
            }
        }
        return Ok(AxisValues::Category(
            RawKeyValues::new(name, labels)?.to_categories()?,
        ));
    }
    let nonempty: Vec<_> = parts.clone().filter(|(_, axis)| !axis.is_empty()).collect();
    if nonempty.is_empty() {
        return Ok(first.clone());
    }
    super::series::join_coordinates(nonempty.into_iter(), "time")
}

/// Validate per-lane center coordinates (`DataRole::LineOffsets`).
pub(crate) fn validate_line_offsets(offsets: &AxisValues, expected_lanes: usize) -> Result<()> {
    if matches!(offsets, AxisValues::Category(_) | AxisValues::Keys(_)) {
        return Err(Error::Data(
            "eventplot line_offsets must be numeric or temporal coordinates".into(),
        ));
    }
    if offsets.len() != expected_lanes {
        return Err(Error::Data(
            format!(
                "eventplot line_offsets has {} entries for {} lanes",
                offsets.len(),
                expected_lanes
            )
            .into(),
        ));
    }
    match offsets {
        AxisValues::Numeric(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                let value = values.get(idx).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("eventplot line_offsets contains null at lane {idx}").into(),
                    )
                })?;
                if !value.is_finite() {
                    return Err(Error::Data(
                        format!("eventplot line_offsets contains non-finite value at lane {idx}")
                            .into(),
                    ));
                }
            }
        }
        AxisValues::Date(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                if values.get(idx).flatten().is_none() {
                    return Err(Error::Data(
                        format!("eventplot line_offsets contains null at lane {idx}").into(),
                    ));
                }
            }
        }
        AxisValues::Instant(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                if values.get(idx).flatten().is_none() {
                    return Err(Error::Data(
                        format!("eventplot line_offsets contains null at lane {idx}").into(),
                    ));
                }
            }
        }
        AxisValues::Duration(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                if values.get(idx).flatten().is_none() {
                    return Err(Error::Data(
                        format!("eventplot line_offsets contains null at lane {idx}").into(),
                    ));
                }
            }
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => unreachable!("rejected above"),
    }
    Ok(())
}

/// Validate per-lane full tick lengths (`DataRole::LineLengths`).
pub(crate) fn validate_line_lengths(lengths: &AxisValues, expected_lanes: usize) -> Result<()> {
    if !matches!(lengths, AxisValues::Numeric(_) | AxisValues::Duration(_)) {
        return Err(Error::Data(
            "eventplot line_lengths must be numeric or duration values".into(),
        ));
    }
    if lengths.len() != expected_lanes {
        return Err(Error::Data(
            format!(
                "eventplot line_lengths has {} entries for {} lanes",
                lengths.len(),
                expected_lanes
            )
            .into(),
        ));
    }
    match lengths {
        AxisValues::Numeric(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                let value = values.get(idx).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("eventplot line_lengths contains null at lane {idx}").into(),
                    )
                })?;
                if !value.is_finite() || value < 0.0 {
                    return Err(Error::Data(
                        format!(
                            "eventplot line_lengths must be finite and nonnegative, got {value} at lane {idx}"
                        )
                        .into(),
                    ));
                }
            }
        }
        AxisValues::Duration(values) => {
            for idx in 0..values.len() {
                crate::operation::check()?;
                let value = values.get(idx).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("eventplot line_lengths contains null at lane {idx}").into(),
                    )
                })?;
                if value.nanoseconds() < 0 {
                    return Err(Error::Data(
                        format!(
                            "eventplot line_lengths must be nonnegative, got negative duration at lane {idx}"
                        )
                        .into(),
                    ));
                }
            }
        }
        _ => unreachable!("validated numeric or duration"),
    }
    Ok(())
}

impl PlotInput {
    pub(crate) fn event_axis(&self, side: usize) -> Option<&AxisValues> {
        let Self::Eventplot {
            times,
            orientation,
            line_offsets,
            ..
        } = self
        else {
            return None;
        };
        if side == crate::plots::eventplot::time_axis_index(*orientation) {
            Some(times)
        } else {
            line_offsets.as_ref()
        }
    }

    pub(super) fn event_axis_name(&self, side: usize) -> Option<&str> {
        if let Self::Eventplot { layout, .. } = self {
            self.event_axis(side)
                .map(AxisValues::raw_name)
                .or_else(|| layout.flat_lanes().map(crate::CategoryValues::name))
        } else {
            None
        }
    }

    pub(crate) fn eventplot_sets<K: Into<RawKey>, T: Into<AxisValues>>(
        sets: impl IntoIterator<Item = (K, T)>,
    ) -> Result<Self> {
        let parts = collect_source(sets.into_iter().map(|(key, times)| {
            Ok(EventSet {
                key: key.into(),
                times: times.into(),
            })
        }))?;
        if parts.is_empty() {
            return Err(Error::Data(
                "eventplot_sets requires at least one lane".into(),
            ));
        }
        let mut seen = HashSet::new();
        seen.try_reserve(parts.len())
            .map_err(|e| Error::Data(format!("eventplot_sets: {e}").into()))?;
        for set in &parts {
            crate::operation::check()?;
            if !seen.insert(&set.key) {
                return Err(Error::Data(
                    format!("eventplot_sets duplicate lane {:?}", set.key).into(),
                ));
            }
        }
        let lane_keys =
            RawKeyValues::new("lane", parts.iter().map(|s| s.key.clone()))?.to_categories()?;
        let times = join_event_times(parts.iter().map(|s| (&s.key, &s.times)))?;
        Ok(Self::Eventplot {
            times,
            layout: EventLayout::Sets {
                sets: Arc::from(parts),
                lane_keys,
            },
            line_offsets: None,
            line_lengths: None,
            orientation: Orientation::Horizontal,
        })
    }
}
