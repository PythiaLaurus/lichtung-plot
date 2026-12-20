//! Strict subset of CF 1.12 §4.4 reference datetimes. Resolve the wall
//! clock once; subsequent values are fixed elapsed intervals, even in days.
use super::{invalid, Result};
use crate::data::{Date, LocalTimestamp, TimeZone, Timestamp};

pub(super) fn parse(text: &str) -> Result<Timestamp> {
    let (date, rest) = text.split_once(['T', ' ']).unwrap_or((text, ""));
    let mut fields = date.strip_prefix(['-', '+']).unwrap_or(date).split('-');
    let year = fields.next().ok_or_else(malformed)?;
    let year = digits(year, 6)?.parse::<i32>().map_err(|_| malformed())?;
    let year = if date.starts_with('-') { -year } else { year };
    let month = component(fields.next())?;
    let day = component(fields.next())?;
    if fields.next().is_some() || rest.is_empty() && text.ends_with('T') {
        return Err(malformed());
    }
    let date = Date::new(year, month, day)?;
    let rest = rest.trim_start();
    let split = rest.find(['Z', '+', '-', ' ']).unwrap_or(rest.len());
    let (clock, zone) = rest.split_at(split);
    let (hour, minute, second, nanos) = if clock.is_empty() {
        if !zone.is_empty() {
            return Err(malformed());
        }
        (0, 0, 0, 0)
    } else {
        let mut parts = clock.split(':');
        let hour = component(parts.next())?;
        let minute = component(parts.next())?;
        let seconds = parts.next().unwrap_or("0");
        let (seconds, nanos) = if let Some((seconds, fraction)) = seconds.split_once('.') {
            let digits = digits(fraction, 9)?;
            let nanos = digits.parse::<u32>().map_err(|_| malformed())?
                * 10_u32.pow(9 - u32::try_from(digits.len()).expect("up to nine digits"));
            (seconds, nanos)
        } else {
            (seconds, 0)
        };
        let second = component(Some(seconds))?;
        if second == 60 {
            return Err(invalid(
                "leap seconds are unsupported on the fixed CF timeline",
            ));
        }
        if parts.next().is_some() {
            return Err(malformed());
        }
        (hour, minute, second, nanos)
    };
    let local = LocalTimestamp::new(date, hour, minute, second, nanos)?;
    offset(zone.trim_start())?.resolve_local(local, None)
}

fn malformed() -> crate::Error {
    invalid("invalid CF reference date, time or fixed offset (at most nine fractional digits)")
}

fn digits(s: &str, width: usize) -> Result<&str> {
    if s.is_empty() || s.len() > width || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(malformed());
    }
    Ok(s)
}

fn component(s: Option<&str>) -> Result<u8> {
    digits(s.ok_or_else(malformed)?, 2)?
        .parse()
        .map_err(|_| malformed())
}

fn offset(zone: &str) -> Result<TimeZone> {
    if matches!(zone, "" | "Z" | "UTC") {
        return Ok(TimeZone::utc());
    }
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let z = zone.strip_prefix(['+', '-']).ok_or_else(malformed)?;
    let (h, m) = if let Some((h, m)) = z.split_once(':') {
        if m.len() != 2 {
            return Err(malformed());
        }
        (h, m)
    } else if z.len() > 2 {
        digits(z, 4)?.split_at(z.len() - 2)
    } else {
        (z, "0")
    };
    let (hour, minute) = (component(Some(h))?, component(Some(m))?);
    if hour >= 24 || minute >= 60 {
        return Err(malformed());
    }
    TimeZone::fixed_offset(sign * (i32::from(hour) * 3600 + i32::from(minute) * 60))
}
