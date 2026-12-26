//! Sparse interval strokes on a complete series of estimates.

use crate::{data::GroupKey, BooleanValues, Error, Result};
use std::{num::NonZeroUsize, sync::Arc};

/// Selection of primary path markers. Observation rules never change the path.
#[derive(Debug, Clone)]
pub enum MarkerSelection {
    /// A stride, slice, original slot list, record ID list or Boolean mask.
    Slots(IntervalSelection),
    /// Equally spaced targets along each projected run, snapped to nearest vertices (CSS px).
    Distance(f64),
}
impl From<IntervalSelection> for MarkerSelection {
    fn from(value: IntervalSelection) -> Self {
        Self::Slots(value)
    }
}
impl From<IntervalStride> for MarkerSelection {
    fn from(value: IntervalStride) -> Self {
        Self::Slots(value.into())
    }
}
impl From<Vec<usize>> for MarkerSelection {
    fn from(value: Vec<usize>) -> Self {
        Self::Slots(IntervalSelection::indices(value))
    }
}
impl<const N: usize> From<[usize; N]> for MarkerSelection {
    fn from(value: [usize; N]) -> Self {
        Self::Slots(IntervalSelection::indices(value))
    }
}
impl From<BooleanValues> for MarkerSelection {
    fn from(value: BooleanValues) -> Self {
        Self::Slots(IntervalSelection::mask(value))
    }
}

/// Which valid endpoints participate in automatic axis training.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntervalDomain {
    /// Retain all centers and all valid intervals.
    #[default]
    Full,
    /// Omit the bounds of intervals that were not selected for drawing.
    Drawn,
}

/// An interval rule in original observation or result-cell order.
#[derive(Clone, Debug, PartialEq)]
pub enum IntervalRule {
    /// A half-open slice; an absent end extends through the final slot.
    Stride {
        /// First logical slot.
        start: usize,
        /// Exclusive end, if specified.
        stop: Option<usize>,
        /// Distance between consecutive selected slots.
        step: NonZeroUsize,
    },
    /// Zero-based logical slots.
    Indices(Arc<[usize]>),
    /// An aligned Boolean column, retained with its original binding.
    Mask(BooleanValues),
    /// Explicit record IDs.
    SourceRows(Arc<[usize]>),
    /// Original facet, category and optional series keys of sample summaries.
    Cells(Arc<[GroupKey]>),
    /// Closed interval in the input unit on the estimate axis.
    Center(f64, f64),
    /// Closed interval intersected by the actual error arm, in the input unit.
    Intersects(f64, f64),
}

/// A positive stride, starting at zero unless a first slot is specified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntervalStride(NonZeroUsize);

impl IntervalStride {
    /// Begin at this zero-based slot.
    #[must_use]
    pub fn start(self, start: usize) -> IntervalSelection {
        IntervalSelection::new(IntervalRule::Stride {
            start,
            stop: None,
            step: self.0,
        })
    }
}

impl From<IntervalStride> for IntervalSelection {
    fn from(value: IntervalStride) -> Self {
        value.start(0)
    }
}

/// Choose interval arms and caps independently of their centers and statistical results.
#[derive(Clone, Debug, PartialEq)]
pub struct IntervalSelection {
    rule: IntervalRule,
    by_series: bool,
    domain: IntervalDomain,
    reference_unit: Option<crate::units::Unit>,
}

fn stride(step: usize) -> Result<IntervalStride> {
    NonZeroUsize::new(step)
        .map(IntervalStride)
        .ok_or_else(|| Error::Data("interval_selection: step must be positive".into()))
}

impl IntervalSelection {
    fn new(rule: IntervalRule) -> Self {
        Self {
            rule,
            by_series: false,
            domain: IntervalDomain::Full,
            reference_unit: None,
        }
    }

    /// Select every `step`th slot, optionally with [`IntervalStride::start`].
    pub fn every(step: usize) -> Result<IntervalStride> {
        stride(step)
    }

    /// Select slots in `[start, stop)` with a strictly positive stride.
    pub fn slice(start: usize, end: usize, step: usize) -> Result<Self> {
        Ok(Self::new(IntervalRule::Stride {
            start,
            stop: Some(end),
            step: stride(step)?.0,
        }))
    }

    /// Select original slots without reordering the centers. An empty set hides all arms.
    pub fn indices(slots: impl IntoIterator<Item = usize>) -> Self {
        Self::new(IntervalRule::Indices(slots.into_iter().collect()))
    }

    /// Select records where the aligned Boolean value is true.
    #[must_use]
    pub fn mask(values: BooleanValues) -> Self {
        Self::new(IntervalRule::Mask(values))
    }

    /// Select records by explicit source ID.
    pub fn source_rows(ids: impl IntoIterator<Item = usize>) -> Self {
        Self::new(IntervalRule::SourceRows(ids.into_iter().collect()))
    }

    /// Select sample summaries by their complete original group keys.
    pub fn cells(keys: impl IntoIterator<Item = GroupKey>) -> Self {
        Self::new(IntervalRule::Cells(keys.into_iter().collect()))
    }

    /// Select centers in a closed interval on the original estimate axis.
    pub fn center(lower: f64, upper: f64) -> Result<Self> {
        validate_range(lower, upper)?;
        Ok(Self::new(IntervalRule::Center(lower, upper)))
    }

    /// Select arms touching a closed interval on the original estimate axis.
    pub fn intersects(lower: f64, upper: f64) -> Result<Self> {
        validate_range(lower, upper)?;
        Ok(Self::new(IntervalRule::Intersects(lower, upper)))
    }

    /// Count slots separately within each series, before display ordering.
    pub fn by_series(mut self) -> Result<Self> {
        if !matches!(
            self.rule,
            IntervalRule::Stride { .. } | IntervalRule::Indices(_)
        ) {
            return Err(Error::Data(
                "interval_selection: by series requires a stride, slice or indices".into(),
            ));
        }
        self.by_series = true;
        Ok(self)
    }

    /// Set the automatic domain policy. Explicit axis limits retain precedence.
    #[must_use]
    pub const fn domain(mut self, domain: IntervalDomain) -> Self {
        self.domain = domain;
        self
    }

    /// Physical reference for a coordinate range, retained when the data source changes.
    #[must_use]
    pub fn get_reference_unit(&self) -> Option<&crate::units::Unit> {
        self.reference_unit.as_ref()
    }

    pub(crate) fn bind_range(&mut self, unit: Option<&crate::units::Unit>) {
        if self.reference_unit.is_none()
            && matches!(
                self.rule,
                IntervalRule::Center(..) | IntervalRule::Intersects(..)
            )
        {
            self.reference_unit = unit.cloned();
        }
    }

    /// The original rule, including any bound mask.
    #[must_use]
    pub const fn get_rule(&self) -> &IntervalRule {
        &self.rule
    }

    /// Whether slot counting restarts for each series.
    #[must_use]
    pub const fn get_by_series(&self) -> bool {
        self.by_series
    }

    /// The automatic domain policy.
    #[must_use]
    pub const fn get_domain(&self) -> IntervalDomain {
        self.domain
    }
}

fn validate_range(lower: f64, upper: f64) -> Result<()> {
    if lower.is_finite() && upper.is_finite() && lower <= upper {
        Ok(())
    } else {
        Err(Error::Data(
            format!("interval_selection requires finite lower <= upper; got [{lower}, {upper}]")
                .into(),
        ))
    }
}
