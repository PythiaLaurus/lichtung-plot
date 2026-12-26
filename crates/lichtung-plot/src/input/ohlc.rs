//! Standalone OHLC (open-high-low-close candlestick and tick bar) input helpers.

use crate::data::AxisValues;
use crate::{Error, NumericValues, Result};

/// Validate that OHLC `time`, `open`, `high`, `low`, and `close` columns are aligned,
/// non-empty, and use a continuous numeric or exact temporal time coordinate.
pub(crate) fn validate_ohlc_input(
    time: &AxisValues,
    open: &NumericValues,
    high: &NumericValues,
    low: &NumericValues,
    close: &NumericValues,
) -> Result<()> {
    if matches!(time, AxisValues::Category(_) | AxisValues::Keys(_)) {
        return Err(Error::Data(
            "ohlc time requires continuous numeric or exact temporal values (Date, Timestamp, or Duration), not categories".into(),
        ));
    }
    let n = time.len();
    if n == 0 {
        return Err(Error::Data(
            "ohlc requires at least one transaction record".into(),
        ));
    }
    for (role, len) in [
        ("open", open.len()),
        ("high", high.len()),
        ("low", low.len()),
        ("close", close.len()),
    ] {
        if len != n {
            return Err(Error::Data(
                format!("ohlc {role} length ({len}) does not match time length ({n})").into(),
            ));
        }
    }
    Ok(())
}
