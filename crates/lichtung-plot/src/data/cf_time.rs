//! Fixed-interval CF time coordinates (CF Conventions 1.12, §4.4).
use super::{Date, Duration, DurationUnit, TimeValues, Timestamp};
use crate::units::Unit;
use crate::{Error, Result};
use num_rational::BigRational;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod epoch;

fn invalid(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

/// An immutable fixed-day CF time reference. The `standard` and `gregorian`
/// calendars are supported only on the Gregorian side of the reform. Use
/// `proleptic_gregorian` for earlier Gregorian dates.
///
/// Serialized declarations contain the original units (including the epoch
/// and offset), calendar and time scale. Reading revalidates every field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Declaration", into = "Declaration")]
pub struct CfTimeReference(Arc<Reference>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    units: String,
    calendar: String,
    time_scale: String,
}

impl TryFrom<Declaration> for CfTimeReference {
    type Error = Error;
    fn try_from(d: Declaration) -> Result<Self> {
        Self::parse(&d.units, Some(&d.calendar), Some(&d.time_scale))
    }
}

impl From<CfTimeReference> for Declaration {
    fn from(reference: CfTimeReference) -> Self {
        reference.0.declaration.clone()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Reference {
    declaration: Declaration,
    unit: Unit,
    interval: DurationUnit,
    epoch: Timestamp,
}

// CF spelling is a separate, closed exchange grammar. For instance, `m`
// must never fall back to "minutes" after a physical unit parse.
fn interval(text: &str) -> Result<DurationUnit> {
    match text {
        "ns" | "nanosecond" | "nanoseconds" => Ok(DurationUnit::Nanosecond),
        "us" | "µs" | "microsecond" | "microseconds" => Ok(DurationUnit::Microsecond),
        "ms" | "millisecond" | "milliseconds" => Ok(DurationUnit::Millisecond),
        "s" | "sec" | "secs" | "second" | "seconds" => Ok(DurationUnit::Second),
        "min" | "mins" | "minute" | "minutes" => Ok(DurationUnit::Minute),
        "h" | "hr" | "hrs" | "hour" | "hours" => Ok(DurationUnit::Hour),
        "d" | "day" | "days" => Ok(DurationUnit::Day),
        _ => Err(invalid(format!("unsupported CF fixed time unit {text:?}"))),
    }
}

// Keep the original spelling for replay. Parse a whitespace-normalized copy
// whose maximum size is bounded by the actual input, including Unicode spaces.
fn normalized(units: &str) -> Result<String> {
    let mut text = String::new();
    super::source::reserve_source_string(&mut text, units.len())?;
    let mut space = false;
    for (index, ch) in units.chars().enumerate() {
        if index != 0 && index.is_multiple_of(4096) {
            crate::operation::checkpoint()?;
        }
        if ch.is_whitespace() {
            space = !text.is_empty();
        } else {
            if space {
                text.push(' ');
                space = false;
            }
            text.push(ch);
        }
    }
    crate::operation::check()?;
    Ok(text)
}

impl CfTimeReference {
    /// Parse `<interval> since <date> [<time> [<offset>]]`. Supported fixed
    /// units range from nanoseconds through days. The default calendar is
    /// `standard`. Missing time scale uses Unix civil coordinates (86,400
    /// seconds per day), without asserting anything about physical leap seconds.
    /// Explicit UTC, TAI and other leap-aware scales are unsupported.
    pub fn parse(units: &str, calendar: Option<&str>, time_scale: Option<&str>) -> Result<Self> {
        let calendar = calendar.unwrap_or("standard");
        let time_scale = time_scale.unwrap_or("unix");
        if !matches!(calendar, "standard" | "gregorian" | "proleptic_gregorian") {
            return Err(invalid(format!("unsupported CF calendar {calendar:?}")));
        }
        if !matches!(time_scale, "unix" | "posix" | "leap_seconds: none") {
            return Err(invalid(format!("unsupported CF time scale {time_scale:?}")));
        }
        let normalized = normalized(units)?;
        let (name, rest) = normalized
            .split_once(' ')
            .ok_or_else(|| invalid("CF units require an interval since a reference date"))?;
        let (_, text) = rest
            .split_once(' ')
            .filter(|(word, _)| *word == "since")
            .ok_or_else(|| invalid("CF units require 'since' and a reference date"))?;
        let interval = interval(name)?;
        let unit = Unit::parse(interval.as_str())?;
        if Duration::from_units(1, interval)?.whole_units(&unit)? != 1 {
            return Err(invalid(
                "CF interval differs from the fixed unit definition",
            ));
        }
        let epoch = epoch::parse(text).map_err(|e| e.with_prefix("CF reference"))?;
        let reference = Self(super::source::source_arc(Reference {
            declaration: Declaration {
                units: super::source::copy_source_string(units)?,
                calendar: calendar.to_owned(),
                time_scale: time_scale.to_owned(),
            },
            unit,
            interval,
            epoch,
        })?);
        reference.validate(reference.epoch())?;
        Ok(reference)
    }

    /// Original interval and reference datetime, including any fixed offset.
    pub fn units(&self) -> &str {
        &self.0.declaration.units
    }
    /// Effective CF calendar name.
    pub fn calendar(&self) -> &str {
        &self.0.declaration.calendar
    }
    /// Effective fixed time scale.
    pub fn time_scale(&self) -> &str {
        &self.0.declaration.time_scale
    }
    /// The fixed elapsed unit, excluding the epoch.
    pub fn unit(&self) -> &Unit {
        &self.0.unit
    }
    /// Exact instant represented by coordinate zero.
    pub fn epoch(&self) -> &Timestamp {
        &self.0.epoch
    }

    fn validate(&self, timestamp: &Timestamp) -> Result<()> {
        if self.calendar() != "proleptic_gregorian" {
            let cutoff = i128::from(Date::new(1582, 10, 15)?.days_since_epoch())
                * DurationUnit::Day.nanoseconds();
            let offset = i128::from(self.epoch().offset_seconds().unwrap_or(0))
                * DurationUnit::Second.nanoseconds();
            if timestamp.unix_ns() + offset.min(0) < cutoff {
                return Err(invalid(format!(
                    "CF {} calendar before 1582-10-15 is unsupported",
                    self.calendar()
                )));
            }
        }
        Ok(())
    }

    fn add(&self, duration: Duration) -> Result<Timestamp> {
        let ns = self
            .epoch()
            .unix_ns()
            .checked_add(duration.nanoseconds())
            .ok_or_else(|| invalid("CF offset overflows the reference timeline"))?;
        let value = Timestamp::from_unix_ns(ns)?;
        self.validate(&value)?;
        Timestamp::new(
            value.seconds(),
            value.nanos(),
            self.epoch().zone().cloned(),
            self.epoch().offset_seconds(),
            None,
        )
    }

    /// Decode an integral coordinate without any floating-point arithmetic.
    pub fn decode_integer(&self, value: i128) -> Result<Timestamp> {
        self.add(Duration::from_units(value, self.0.interval)?)
    }
    fn decode_fraction(&self, value: BigRational) -> Result<Timestamp> {
        let nanos = value * num_bigint::BigInt::from(self.0.interval.nanoseconds());
        self.add(Duration::rounded_offset(&nanos, self.epoch().unix_ns())?)
    }
    /// Round the final instant to the nearest Unix nanosecond, ties to even.
    /// Reject nonzero offsets that would collapse onto the reference instant.
    pub fn decode(&self, value: f64) -> Result<Timestamp> {
        self.decode_fraction(
            BigRational::from_float(value).ok_or_else(|| invalid("CF offset must be finite"))?,
        )
    }
    /// Decode an exact rational offset, with the same final rounding as [`Self::decode`].
    pub fn decode_ratio(&self, numerator: i128, denominator: i128) -> Result<Timestamp> {
        if denominator == 0 {
            return Err(invalid("CF offset denominator cannot be zero"));
        }
        self.decode_fraction(BigRational::new(numerator.into(), denominator.into()))
    }
    fn difference(&self, value: &Timestamp) -> Result<Duration> {
        self.validate(value)?;
        // Both timestamps have signed 64-bit seconds, so subtraction fits i128.
        Ok(Duration::from_nanos(
            value.unix_ns() - self.epoch().unix_ns(),
        ))
    }
    /// Encode an exact whole count, rejecting a fractional offset.
    pub fn encode_integer(&self, value: &Timestamp) -> Result<i128> {
        self.difference(value)?.whole_units(self.unit())
    }
    /// Encode after subtracting the exact epoch; only the result rounds to binary64.
    pub fn encode(&self, value: &Timestamp) -> Result<f64> {
        Ok(self.difference(value)?.to_quantity(self.unit())?.value())
    }
}

/// A numeric offset from a CF reference, preserving integer inputs.
#[derive(Debug, Clone, Copy)]
pub enum CfTimeOffset {
    /// Signed whole count.
    Integer(i128),
    /// Finite binary64 count.
    Float(f64),
}
impl From<i128> for CfTimeOffset {
    fn from(value: i128) -> Self {
        Self::Integer(value)
    }
}
impl From<i64> for CfTimeOffset {
    fn from(value: i64) -> Self {
        Self::Integer(i128::from(value))
    }
}
impl From<i32> for CfTimeOffset {
    fn from(value: i32) -> Self {
        Self::Integer(i128::from(value))
    }
}
impl From<f64> for CfTimeOffset {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl TimeValues {
    /// Decode a nullable CF coordinate column, retaining its validated reference.
    pub fn from_cf<T: Into<CfTimeOffset>>(
        name: impl Into<String>,
        offsets: impl IntoIterator<Item = Option<T>>,
        reference: CfTimeReference,
    ) -> Result<Self> {
        let name = name.into();
        let values =
            super::source::collect_source(offsets.into_iter().enumerate().map(|(row, value)| {
                value
                    .map(|value| match value.into() {
                        CfTimeOffset::Integer(n) => reference.decode_integer(n),
                        CfTimeOffset::Float(x) => reference.decode(x),
                    })
                    .transpose()
                    .map_err(|e| e.with_prefix(&format!("CF field {name:?} row {row}")))
            }))?;
        Ok(Self::from_collected(name, values).with_cf_reference(Some(reference)))
    }

    pub(crate) fn with_cf_reference(mut self, reference: Option<CfTimeReference>) -> Self {
        self.cf_reference = reference;
        self
    }

    /// Original CF reference when the column came from [`Self::from_cf`].
    pub fn cf_reference(&self) -> Option<&CfTimeReference> {
        self.cf_reference.as_ref()
    }
}

#[cfg(test)]
mod tests;
