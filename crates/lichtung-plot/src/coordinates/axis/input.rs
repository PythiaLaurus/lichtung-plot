//! Capture the original vector together with its unpadded, scale-independent extent.
use super::super::time::TemporalDomainCollector;
use super::{Axis, AxisOptions, AxisSide, AxisWindow, NAME};
use crate::data::{AxisValues, QuantitativeAxis};
use crate::{Error, Result};

/// Input to any of the four independent axis constructors.
///
/// The inferred kind distinguishes a fallible [`AxisWindow`] conversion from
/// [`QuantitativeAxis`] data. A pair always means limits, even when a vector
/// of the same two values would train an automatic domain.
pub trait AxisInput<Kind> {
    /// Capture this source on the given physical side.
    fn into_axis(self, side: AxisSide) -> Result<Axis>;
}

impl<T: TryInto<AxisWindow, Error: Into<Error>>> AxisInput<AxisWindow> for T {
    fn into_axis(self, side: AxisSide) -> Result<Axis> {
        let window = self.try_into().map_err(Into::into)?;
        Ok(Axis {
            side,
            options: AxisOptions::new().axis_limits(window.lower, window.upper)?,
            data: None,
        })
    }
}

impl<T: QuantitativeAxis> AxisInput<AxisValues> for T {
    fn into_axis(self, side: AxisSide) -> Result<Axis> {
        let values = self.into();
        let observed = Observed::collect(&values)?;
        Ok(Axis {
            side,
            options: AxisOptions::new(),
            data: Some(crate::data::source::source_arc(AxisData {
                values,
                observed,
            })?),
        })
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct AxisData {
    pub(super) values: AxisValues,
    pub(super) observed: Observed,
}

#[derive(Debug, PartialEq)]
pub(super) enum Observed {
    Numeric((f64, f64)),
    Temporal(TemporalDomainCollector),
}

impl Observed {
    fn collect(values: &AxisValues) -> Result<Self> {
        let empty =
            || Error::Data(format!("{NAME}: {:?} has no present values", values.name()).into());
        if let Some(numbers) = values.get_numeric() {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for (index, value) in numbers.iter().enumerate() {
                let Some(value) = value else { continue };
                if !value.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "{NAME}: {:?} slot {index} must be finite; got {value}",
                            numbers.name()
                        )
                        .into(),
                    ));
                }
                lo = lo.min(value);
                hi = hi.max(value);
            }
            if lo > hi {
                return Err(empty());
            }
            return Ok(Self::Numeric((lo, hi)));
        }
        let mut collector = TemporalDomainCollector::default();
        if !collector.observe_axis_values(values, None, None, true, NAME)? {
            return Err(Error::Data(
                format!("{NAME}: expected numeric or temporal values").into(),
            ));
        }
        if collector.bounds.is_none() {
            return Err(empty());
        }
        Ok(Self::Temporal(collector))
    }
}
