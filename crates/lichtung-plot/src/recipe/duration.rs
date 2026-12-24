//! Exact positive frame durations in seconds. A recipe is independent of
//! the eventual encoder's time base.
use crate::animation::FrameDuration;
use std::time::Duration;
use toml_edit::{Item, Value};

use super::codec::{invalid, Codec, Encode};
use super::schema::Schema;
use crate::Result;

impl Encode for FrameDuration {
    fn encode(&self) -> Value {
        let Ok(dt) = self.to_duration() else {
            return format!("{self}s").into();
        };
        let seconds = dt.as_secs();
        let nanos = dt.subsec_nanos();
        if nanos == 0 {
            return format!("{seconds}s").into();
        }
        let digits = format!("{nanos:09}");
        format!("{seconds}.{}s", digits.trim_end_matches('0')).into()
    }
}

impl Codec for FrameDuration {
    fn schema(_: &mut Schema) -> serde_json::Value {
        serde_json::json!({
            "type": "string",
            "pattern": "^(?:[0-9]+(?:[.][0-9]{1,9}0*)?|0*[1-9][0-9]*/0*[1-9][0-9]*)s$",
            "not": { "pattern": "^0+(?:[.]0+)?s$" }
        })
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let bad = || invalid("duration must be positive seconds such as \"0.2s\" or \"1/30s\"");
        let s = item
            .as_str()
            .and_then(|s| s.strip_suffix('s'))
            .ok_or_else(bad)?;
        if let Some((n, d)) = s.split_once('/') {
            if !n.bytes().chain(d.bytes()).all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            return FrameDuration::from_ratio(
                n.parse().map_err(|_| bad())?,
                d.parse().map_err(|_| bad())?,
            )
            .map_err(|_| bad());
        }
        let (whole, fraction) = match s.split_once('.') {
            Some((_, "")) => return Err(bad()),
            Some((whole, digits)) => (whole, digits.trim_end_matches('0')),
            None => (s, ""),
        };
        if !whole.bytes().all(|b| b.is_ascii_digit()) || fraction.len() > 9 {
            return Err(bad());
        }
        let seconds = whole.parse::<u64>().map_err(|_| bad())?;
        let mut nanos = 0;
        for b in fraction.bytes() {
            if !b.is_ascii_digit() {
                return Err(bad());
            }
            nanos = nanos * 10 + u32::from(b - b'0');
        }
        for _ in fraction.len()..9 {
            nanos *= 10;
        }
        let dt = Duration::new(seconds, nanos);
        if dt.is_zero() {
            return Err(bad());
        }
        Ok(dt.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_seconds_keep_exact_nanoseconds_through_duration_max() -> Result<()> {
        for (wire, expected) in [
            ("0.0000000010s", Duration::from_nanos(1)),
            ("0.350s", Duration::from_millis(350)),
            (
                "9007199254740993s",
                Duration::from_secs(9_007_199_254_740_993),
            ),
            ("18446744073709551615.999999999s", Duration::MAX),
        ] {
            let dt = FrameDuration::decode(&Item::Value(wire.into()), None)?;
            assert_eq!(dt.to_duration()?, expected);
            assert_eq!(
                FrameDuration::decode(&Item::Value(dt.encode()), None)?.to_duration()?,
                expected
            );
        }
        let dt = FrameDuration::decode(&Item::Value("2/60s".into()), None)?;
        assert_eq!(dt.encode().as_str(), Some("1/30s"));
        assert!(dt.as_nanos().is_err());
        assert_eq!(
            FrameDuration::from_ratio(1, 8)?.encode().as_str(),
            Some("0.125s")
        );
        for wire in [
            "1/0s",
            "0/1s",
            "-1/2s",
            "1/+2s",
            "1/2/3s",
            "1/30",
            "1/18446744073709551616s",
            "0s",
            "0.0s",
            "+1s",
            "-1s",
            "1.s",
            "2e-1s",
            "0.0000000001s",
            "18446744073709551616s",
        ] {
            assert!(
                FrameDuration::decode(&Item::Value(wire.into()), None).is_err(),
                "{wire}"
            );
        }
        Ok(())
    }
}
