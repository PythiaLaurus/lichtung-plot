//! Semantic inputs and validation helpers for `Plot::timeline` / `Plot::timeline_durations`.

use super::{AxisValues, PlotInput};
use crate::{
    coordinates::time::TemporalKind, plots::TimelineOverlap, CategoryValues, Error, Result,
};

/// Mutually exclusive horizontal span input for a `Timeline` plot.
#[derive(Debug, Clone)]
pub(crate) enum TimelineSpanInput {
    /// Explicit absolute end coordinates (`DataRole::End`), aligned with `start`.
    End(AxisValues),
    /// Explicit nonnegative durations (`DataRole::Duration`), aligned with `start`.
    Duration(AxisValues),
}

/// Optional per-entity vertical lane extent (`DataRole::LaneLower` and `DataRole::LaneHeight`).
#[derive(Debug, Clone)]
pub(crate) struct TimelineLaneExtent {
    pub(crate) lower: AxisValues,
    pub(crate) height: AxisValues,
}

impl TimelineSpanInput {
    pub(crate) const fn values(&self) -> &AxisValues {
        match self {
            Self::End(values) | Self::Duration(values) => values,
        }
    }
}

/// Validate that `values` is a numeric or temporal coordinate vector (not categorical/raw keys).
fn require_continuous_or_temporal(values: &AxisValues, role: &str) -> Result<()> {
    if matches!(values, AxisValues::Category(_) | AxisValues::Keys(_)) {
        return Err(Error::Data(
            format!("timeline {role} must be numeric or temporal, not categorical").into(),
        ));
    }
    Ok(())
}

/// Validate `start` and `end` / `duration` types and row alignment.
pub(crate) fn validate_span_input(start: &AxisValues, span: &TimelineSpanInput) -> Result<()> {
    require_continuous_or_temporal(start, "start")?;
    let expected = start.len();
    match span {
        TimelineSpanInput::End(end) => {
            require_continuous_or_temporal(end, "end")?;
            if end.len() != expected {
                return Err(Error::Data(
                    format!(
                        "timeline end has {} rows for {} start observations",
                        end.len(),
                        expected
                    )
                    .into(),
                ));
            }
            if start.temporal_kind() != end.temporal_kind() {
                return Err(Error::Data(
                    "timeline start and end must share the same numeric or temporal kind".into(),
                ));
            }
        }
        TimelineSpanInput::Duration(duration) => {
            if duration.len() != expected {
                return Err(Error::Data(
                    format!(
                        "timeline duration has {} rows for {} start observations",
                        duration.len(),
                        expected
                    )
                    .into(),
                ));
            }
            match (start.temporal_kind(), duration) {
                (None, AxisValues::Numeric(_)) | (Some(_), AxisValues::Duration(_)) => {}
                (None, _) => {
                    return Err(Error::Data(
                        "timeline with numeric start requires numeric duration values".into(),
                    ));
                }
                (Some(_), _) => {
                    return Err(Error::Data(
                        "timeline with temporal start requires exact duration values".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Validate paired per-entity `lane_lower` and `lane_height` inputs.
pub(crate) fn validate_lane_extent(
    lower: &AxisValues,
    height: &AxisValues,
    expected_rows: usize,
) -> Result<()> {
    require_continuous_or_temporal(lower, "lane_lower")?;
    if lower.len() != expected_rows {
        return Err(Error::Data(
            format!(
                "timeline lane_lower has {} rows for {} spans",
                lower.len(),
                expected_rows
            )
            .into(),
        ));
    }
    if height.len() != expected_rows {
        return Err(Error::Data(
            format!(
                "timeline lane_height has {} rows for {} spans",
                height.len(),
                expected_rows
            )
            .into(),
        ));
    }
    match (lower.temporal_kind(), height) {
        (None, AxisValues::Numeric(_)) | (Some(_), AxisValues::Duration(_)) => {}
        (None, _) => {
            return Err(Error::Data(
                "timeline numeric lane_lower requires numeric lane_height values".into(),
            ));
        }
        (Some(_), _) => {
            return Err(Error::Data(
                "timeline temporal lane_lower requires exact duration lane_height values".into(),
            ));
        }
    }
    Ok(())
}

/// Validate lane placement mutual-exclusivity rules.
pub(crate) fn validate_lane_placement(
    expected_rows: usize,
    lanes: Option<&CategoryValues>,
    lane_extent: Option<&TimelineLaneExtent>,
    overlap: TimelineOverlap,
) -> Result<()> {
    if lanes.is_some() && lane_extent.is_some() {
        return Err(Error::Data(
            "timeline categorical lane and per-span lane_lower/lane_height are mutually exclusive"
                .into(),
        ));
    }
    if lane_extent.is_some() && overlap == TimelineOverlap::Pack {
        return Err(Error::Data(
            "timeline overlap=\"pack\" applies only to categorical lanes and conflicts with lane_lower/lane_height"
                .into(),
        ));
    }
    if let Some(lanes) = lanes {
        if lanes.len() != expected_rows {
            return Err(Error::Data(
                format!(
                    "timeline lane has {} rows for {} spans",
                    lanes.len(),
                    expected_rows
                )
                .into(),
            ));
        }
    }
    if let Some(extent) = lane_extent {
        validate_lane_extent(&extent.lower, &extent.height, expected_rows)?;
    }
    Ok(())
}

impl PlotInput {
    pub(crate) fn timeline_temporal_kind(&self, x: bool) -> Option<TemporalKind> {
        let Self::Timeline {
            start,
            span,
            lane_extent,
            ..
        } = self
        else {
            return None;
        };
        if x {
            start.temporal_kind().or_else(|| match span {
                TimelineSpanInput::End(end) => end.temporal_kind(),
                TimelineSpanInput::Duration(_) => None,
            })
        } else {
            lane_extent
                .as_ref()
                .and_then(|extent| extent.lower.temporal_kind())
        }
    }

    pub(crate) fn timeline_axis(&self, side: usize) -> Option<&AxisValues> {
        let Self::Timeline {
            start, lane_extent, ..
        } = self
        else {
            return None;
        };
        if side == 0 {
            Some(start)
        } else {
            lane_extent.as_ref().map(|extent| &extent.lower)
        }
    }

    pub(super) fn timeline_axis_name(&self, side: usize) -> Option<&str> {
        let Self::Timeline {
            start,
            lanes,
            lane_extent,
            ..
        } = self
        else {
            return None;
        };
        if side == 0 {
            Some(start.raw_name())
        } else if let Some(extent) = lane_extent {
            Some(extent.lower.raw_name())
        } else {
            lanes.as_ref().map(CategoryValues::name)
        }
    }
}
