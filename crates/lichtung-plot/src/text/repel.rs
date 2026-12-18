//! Opt-in display-space layout of observation labels.

use crate::{
    style::{ArrowStyle, Stroke, StyleOverride},
    Error, Result,
};

/// Permitted movement from the authored text anchor, in screen axes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepelDirection {
    /// Move horizontally and vertically.
    #[default]
    Both,
    /// Keep the original y coordinate.
    X,
    /// Keep the original x coordinate.
    Y,
}

/// Policy when the remaining panel cannot accommodate a label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepelFailure {
    /// Report the original observation as an error.
    #[default]
    Error,
    /// Suppress this label and continue with subsequent observations.
    Hide,
}

/// Deterministic collision policy for [`crate::elements::PointLabels`].
/// Distances are CSS pixels, independent of axis units and publication DPI.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct LabelRepel {
    direction: RepelDirection,
    box_padding_px: f64,
    point_padding_px: f64,
    min_leader_px: f64,
    max_iterations: usize,
    seed: u64,
    max_overlaps: Option<usize>,
    failure: RepelFailure,
    leader: StyleOverride<Stroke>,
    leader_arrow: Option<ArrowStyle>,
}

impl Default for LabelRepel {
    fn default() -> Self {
        Self {
            direction: RepelDirection::Both,
            box_padding_px: 3.,
            point_padding_px: 2.,
            min_leader_px: 6.,
            max_iterations: 2000,
            seed: 0,
            max_overlaps: None,
            failure: RepelFailure::Error,
            leader: StyleOverride::Inherited,
            leader_arrow: None,
        }
    }
}

fn distance(name: &str, value: f64) -> Result<f64> {
    if value.is_finite() && value >= 0. {
        Ok(value)
    } else {
        Err(Error::Data(
            format!("labels_at.repel.{name} must be finite and nonnegative").into(),
        ))
    }
}

impl LabelRepel {
    /// Restrict movement to selected display axes.
    pub const fn direction(mut self, value: RepelDirection) -> Self {
        self.direction = value;
        self
    }
    /// Clearance on each side of the entire measured label.
    pub fn box_padding_px(mut self, value: f64) -> Result<Self> {
        self.box_padding_px = distance("box_padding_px", value)?;
        Ok(self)
    }
    /// Additional clearance around marker ink.
    pub fn point_padding_px(mut self, value: f64) -> Result<Self> {
        self.point_padding_px = distance("point_padding_px", value)?;
        Ok(self)
    }
    /// Omit leaders shorter than this after trimming both ends.
    pub fn min_leader_px(mut self, value: f64) -> Result<Self> {
        self.min_leader_px = distance("min_leader_px", value)?;
        Ok(self)
    }
    /// Maximum number of candidate positions examined per label.
    pub fn max_iterations(mut self, value: usize) -> Result<Self> {
        if value == 0 {
            return Err(Error::Data(
                "labels_at.repel.max_iterations must be positive".into(),
            ));
        }
        self.max_iterations = value;
        Ok(self)
    }
    /// Set the reproducible tie breaker for equidistant candidates.
    pub const fn seed(mut self, value: u64) -> Self {
        self.seed = value;
        self
    }
    /// Suppress members exceeding this initial collision count. `None` disables the threshold.
    pub fn max_overlaps(mut self, value: impl Into<Option<usize>>) -> Self {
        self.max_overlaps = value.into();
        self
    }
    /// Select how unresolved conflicts are handled.
    pub const fn failure(mut self, value: RepelFailure) -> Self {
        self.failure = value;
        self
    }
    /// Inherit, disable or replace the complete annotation leader stroke.
    pub fn leader(mut self, value: impl Into<StyleOverride<Stroke>>) -> Self {
        self.leader = value.into();
        self
    }
    /// Add arrowheads to an enabled leader. The end is at the label.
    pub fn leader_arrow(mut self, value: impl Into<Option<ArrowStyle>>) -> Self {
        self.leader_arrow = value.into();
        self
    }

    /// Permitted axes.
    pub const fn get_direction(&self) -> RepelDirection {
        self.direction
    }
    /// Clearance on each label edge.
    pub const fn get_box_padding_px(&self) -> f64 {
        self.box_padding_px
    }
    /// Clearance around marker ink.
    pub const fn get_point_padding_px(&self) -> f64 {
        self.point_padding_px
    }
    /// Minimum trimmed leader length.
    pub const fn get_min_leader_px(&self) -> f64 {
        self.min_leader_px
    }
    /// Per-member candidate limit.
    pub const fn get_max_iterations(&self) -> usize {
        self.max_iterations
    }
    /// Tie-breaking seed.
    pub const fn get_seed(&self) -> u64 {
        self.seed
    }
    /// Optional suppression threshold.
    pub const fn get_max_overlaps(&self) -> Option<usize> {
        self.max_overlaps
    }
    /// Unresolved-conflict policy.
    pub const fn get_failure(&self) -> RepelFailure {
        self.failure
    }
    /// Declared stroke directive.
    pub const fn get_leader(&self) -> &StyleOverride<Stroke> {
        &self.leader
    }
    /// Declared arrowheads.
    pub const fn get_leader_arrow(&self) -> Option<ArrowStyle> {
        self.leader_arrow
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match &self.leader {
            StyleOverride::Disabled if self.leader_arrow.is_some() => Err(Error::Data(
                "labels_at.repel.leader_arrow requires an enabled leader".into(),
            )),
            StyleOverride::Set(stroke) if stroke.has_custom_callback() => Err(Error::Data(
                "labels_at.repel.leader cannot contain a custom callback".into(),
            )),
            _ => Ok(()),
        }
    }
}
