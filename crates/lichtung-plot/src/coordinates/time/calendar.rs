//! Calendar lattices are in wall time. The limit and final order are in exact axis units.

use std::collections::BTreeSet;

use chrono::{DateTime, LocalResult, NaiveDateTime, Offset, TimeZone as _, Utc};

use super::{CalendarUnit, TemporalKind, MAX_GENERATED_TIME_TICKS, NS_PER_SEC};
use crate::data::{Date, ResolvedZone, TimeZone};
use crate::{operation, Error, Result};

const DAY: i64 = 86_400;

/// Which occurrences of a repeated local calendar tick to retain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarAmbiguous {
    /// Keep both occurrences in UTC order (default).
    Both,
    /// Choose the first occurrence, before clipping to the window.
    Earlier,
    /// Choose the second occurrence, before clipping to the window.
    Later,
    /// Fail if either occurrence is in the window.
    Error,
}

impl CalendarAmbiguous {
    /// Canonical recipe and Python spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Earlier => "earlier",
            Self::Later => "later",
            Self::Error => "error",
        }
    }

    /// Parse a canonical recipe or Python name: `"both"`, `"earlier"`, `"later"`, or `"error"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "both" => Ok(Self::Both),
            "earlier" => Ok(Self::Earlier),
            "later" => Ok(Self::Later),
            "error" => Ok(Self::Error),
            _ => Err(Error::Data(
                format!("calendar ambiguous must be both, earlier, later or error; got {name:?}")
                    .into(),
            )),
        }
    }
}

/// How to handle a local calendar tick in a clock gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarNonexistent {
    /// Omit missing readings (default for seconds, minutes and hours).
    Skip,
    /// Use the first valid instant after the gap on the same local date.
    /// Default for days and larger units. Omit entirely missing dates.
    NextValid,
    /// Fail if a missing tick's transition instant is in the window.
    Error,
}

impl CalendarNonexistent {
    /// Canonical recipe and Python spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::NextValid => "next_valid",
            Self::Error => "error",
        }
    }

    /// Parse a canonical recipe or Python name: `"skip"`, `"next_valid"`, or `"error"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "skip" => Ok(Self::Skip),
            "next_valid" => Ok(Self::NextValid),
            "error" => Ok(Self::Error),
            _ => Err(Error::Data(
                format!("calendar nonexistent must be skip, next_valid or error; got {name:?}")
                    .into(),
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CalendarPolicy {
    pub(super) ambiguous: CalendarAmbiguous,
    pub(super) nonexistent: CalendarNonexistent,
    pub(super) week_anchor: Option<Date>,
}

impl CalendarPolicy {
    // The historical default starts the sequence on the Monday of the
    // opening week. A fixed anchor selects both weekday and phase.
    fn week_start(self, opening: i64) -> i64 {
        self.week_anchor.map_or_else(
            || opening - (opening + 3).rem_euclid(7),
            Date::days_since_epoch,
        )
    }

    pub(super) const fn for_unit(unit: CalendarUnit) -> Self {
        Self {
            ambiguous: CalendarAmbiguous::Both,
            week_anchor: None,
            nonexistent: match unit {
                CalendarUnit::Hour | CalendarUnit::Minute | CalendarUnit::Second => {
                    CalendarNonexistent::Skip
                }
                _ => CalendarNonexistent::NextValid,
            },
        }
    }
}

struct Positions {
    policy: CalendarPolicy,
    lo: i128,
    hi: i128,
    values: BTreeSet<i128>,
}

impl Positions {
    fn insert(&mut self, value: i128) -> Result<()> {
        if (self.lo..=self.hi).contains(&value)
            && self.values.insert(value)
            && self.values.len() > MAX_GENERATED_TIME_TICKS
        {
            return Err(Error::Data(
                format!("calendar tick step exceeds limit of {MAX_GENERATED_TIME_TICKS} ticks for the axis window").into(),
            ));
        }
        Ok(())
    }
}

pub(super) fn calendar_positions(
    kind: TemporalKind,
    lo: i128,
    hi: i128,
    unit: CalendarUnit,
    step: u32,
    zone: Option<&TimeZone>,
) -> Result<Vec<i128>> {
    CalendarPolicy::for_unit(unit).positions(kind, lo, hi, unit, step, zone)
}

impl CalendarPolicy {
    pub(super) fn positions(
        self,
        kind: TemporalKind,
        lo: i128,
        hi: i128,
        unit: CalendarUnit,
        step: u32,
        zone: Option<&TimeZone>,
    ) -> Result<Vec<i128>> {
        let mut out = Positions {
            policy: self,
            lo,
            hi,
            values: BTreeSet::new(),
        };
        let step = i64::from(step);
        match kind {
            TemporalKind::Date => {
                let lo = day_number(lo)?;
                visit_dates(
                    lo,
                    day_number(hi)?,
                    self.week_start(lo),
                    unit,
                    step,
                    |day| out.insert(i128::from(day)),
                )?;
            }
            TemporalKind::Instant => {
                let zone = zone.unwrap_or(&TimeZone::utc()).resolve_zone()?;
                visit_instants(&mut out, zone, unit, step)?;
            }
            TemporalKind::Duration => {
                return Err(Error::Data(
                    "calendar stepping is not valid on a duration axis".into(),
                ))
            }
        }
        Ok(out.values.into_iter().collect())
    }
}

fn day_number(raw: i128) -> Result<i64> {
    i64::try_from(raw).map_err(|_| Error::Data("date bound exceeds day range".into()))
}

// All indices are i64: even the full i32 year range fits in days and months.
// Start inside the bounds, so a large step never requires an out-of-range Date.
fn visit_dates(
    lo: i64,
    hi: i64,
    anchor: i64,
    unit: CalendarUnit,
    step: i64,
    mut visit: impl FnMut(i64) -> Result<()>,
) -> Result<()> {
    let month = |day| -> Result<i64> {
        let date = Date::from_days_since_epoch(day)?;
        Ok(i64::from(date.year()) * 12 + i64::from(date.month() - 1))
    };
    let (start, end, phase, stride) = match unit {
        CalendarUnit::Year => (month(lo)?, month(hi)?, 0, step * 12),
        CalendarUnit::Quarter => (month(lo)?, month(hi)?, 0, step * 3),
        CalendarUnit::Month => (month(lo)?, month(hi)?, 0, step),
        CalendarUnit::Week => (lo, hi, anchor, step * 7),
        CalendarUnit::Day => (lo, hi, 0, step),
        _ => return Err(Error::Data("sub-day calendar unit invalid for date".into())),
    };
    let mut index = start + (phase - start).rem_euclid(stride);
    while index <= end {
        operation::checkpoint()?;
        let day = match unit {
            CalendarUnit::Week | CalendarUnit::Day => index,
            _ => {
                let year = i32::try_from(index.div_euclid(12))
                    .map_err(|_| Error::Data("calendar year overflow".into()))?;
                let month = u8::try_from(index.rem_euclid(12) + 1).expect("month fits in u8");
                Date::new(year, month, 1)?.days_since_epoch()
            }
        };
        if day >= lo {
            visit(day)?;
        }
        index += stride;
    }
    Ok(())
}

fn wall_time(seconds: i64) -> Result<NaiveDateTime> {
    DateTime::<Utc>::from_timestamp(seconds, 0)
        .map(|dt| dt.naive_utc())
        .ok_or_else(|| Error::Data("calendar tick exceeds timezone conversion range".into()))
}

// A rollback can place the lowest wall time *after* the lower endpoint, or
// the highest *before* the upper endpoint. Include the whole repeated interval
// at either edge, even when the local endpoints are in descending order.
fn local_endpoint(zone: ResolvedZone, ns: i128, lower: bool) -> Result<(i64, i64)> {
    let utc = i64::try_from(ns.div_euclid(NS_PER_SEC))
        .map_err(|_| Error::Data("calendar tick exceeds timestamp range".into()))?;
    let utc_time = wall_time(utc)?;
    let tz = match zone {
        ResolvedZone::Fixed(offset) => {
            let local = utc + i64::from(offset.local_minus_utc());
            return Ok((local, local));
        }
        ResolvedZone::Iana(tz) => tz,
    };
    let offset = tz.offset_from_utc_datetime(&utc_time).fix();
    let local = utc + i64::from(offset.local_minus_utc());
    let wall = wall_time(local)?;
    // A gap may end exactly at the inclusive lower bound. Include the
    // missing readings so next_valid and error see that transition.
    if lower && ns.rem_euclid(NS_PER_SEC) == 0 {
        if let Some((begin, _)) = wall
            .checked_sub_signed(chrono::Duration::seconds(1))
            .and_then(|previous| chrono_tz::GapInfo::new(&previous, &tz))
            .and_then(|gap| gap.begin)
        {
            return Ok((local, begin.and_utc().timestamp()));
        }
    }
    let bound = match tz.from_local_datetime(&wall) {
        LocalResult::Ambiguous(early, late) => {
            let other = if lower { late } else { early };
            local + (utc - other.timestamp())
        }
        _ => local,
    };
    Ok((local, bound))
}

fn visit_instants(
    out: &mut Positions,
    zone: ResolvedZone,
    unit: CalendarUnit,
    step: i64,
) -> Result<()> {
    let (anchor, lo) = local_endpoint(zone, out.lo, true)?;
    let (_, hi) = local_endpoint(zone, out.hi, false)?;
    let (phase, stride) = match unit {
        // Keep the existing UTC epoch phase in the opening offset.
        CalendarUnit::Second => (
            anchor - i64::try_from(out.lo.div_euclid(NS_PER_SEC)).expect("checked endpoint"),
            step,
        ),
        CalendarUnit::Minute => (anchor.div_euclid(3600) * 3600, step * 60),
        CalendarUnit::Hour => (anchor.div_euclid(DAY) * DAY, step * 3600),
        _ => {
            return visit_dates(
                lo.div_euclid(DAY),
                hi.div_euclid(DAY),
                out.policy.week_start(anchor.div_euclid(DAY)),
                unit,
                step,
                |day| resolve(out, zone, day * DAY).map(|_| ()),
            );
        }
    };
    let mut cur = lo + (phase - lo).rem_euclid(stride);
    while cur <= hi {
        operation::checkpoint()?;
        if let Some(end) = resolve(out, zone, cur)? {
            // Jump across the whole gap while retaining the original phase.
            cur = end + (phase - end).rem_euclid(stride);
        } else {
            cur += stride;
        }
    }
    Ok(())
}

// Return the first valid wall second after a gap, if one was encountered.
fn resolve(out: &mut Positions, zone: ResolvedZone, seconds: i64) -> Result<Option<i64>> {
    let tz = match zone {
        ResolvedZone::Fixed(offset) => {
            out.insert(i128::from(seconds - i64::from(offset.local_minus_utc())) * NS_PER_SEC)?;
            return Ok(None);
        }
        ResolvedZone::Iana(tz) => tz,
    };
    let wall = wall_time(seconds)?;
    let ns = |dt: DateTime<chrono_tz::Tz>| i128::from(dt.timestamp()) * NS_PER_SEC;
    let window = out.lo..=out.hi;
    match tz.from_local_datetime(&wall) {
        LocalResult::Single(dt) => out.insert(ns(dt))?,
        LocalResult::Ambiguous(early, late) => match out.policy.ambiguous {
            CalendarAmbiguous::Both => {
                out.insert(ns(early))?;
                out.insert(ns(late))?;
            }
            CalendarAmbiguous::Earlier => out.insert(ns(early))?,
            CalendarAmbiguous::Later => out.insert(ns(late))?,
            CalendarAmbiguous::Error => {
                if window.contains(&ns(early)) || window.contains(&ns(late)) {
                    return Err(Error::Data(
                        format!("ambiguous calendar tick {wall} in {tz}").into(),
                    ));
                }
            }
        },
        LocalResult::None => {
            let end = chrono_tz::GapInfo::new(&wall, &tz)
                .and_then(|gap| gap.end)
                .ok_or_else(|| {
                    Error::Data(format!("cannot resolve calendar tick {wall} in {tz}").into())
                })?;
            match out.policy.nonexistent {
                CalendarNonexistent::Skip => {}
                CalendarNonexistent::NextValid => {
                    if end.date_naive() == wall.date() {
                        out.insert(ns(end))?;
                    } else {
                        // A gap can straddle midnight. Readings on its last
                        // date may still shift to a valid time on that date.
                        return Ok(Some(
                            end.naive_local().and_utc().timestamp().div_euclid(DAY) * DAY,
                        ));
                    }
                }
                CalendarNonexistent::Error => {
                    if window.contains(&ns(end)) {
                        return Err(Error::Data(
                            format!("nonexistent calendar tick {wall} in {tz}").into(),
                        ));
                    }
                }
            }
            return Ok(Some(end.naive_local().and_utc().timestamp()));
        }
    }
    Ok(None)
}

// Chrono's date parser has a narrower range than the axis Date type.
pub(super) fn parse_week_anchor(value: &str) -> Result<Date> {
    let invalid = || {
        Error::Data(format!("invalid calendar week_anchor {value:?}; expected YYYY-MM-DD").into())
    };
    let mut parts = value.rsplitn(3, '-');
    let day = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let month = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let year = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let date = Date::new(year, month, day).map_err(|_| invalid())?;
    if date.to_string() != value {
        return Err(invalid());
    }
    Ok(date)
}
