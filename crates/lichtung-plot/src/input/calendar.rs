//! Input validation for the standalone Gregorian calendar heatmap family.

use crate::data::AxisValues;
use crate::{Error, NumericValues, Result};

/// Validate that `dates` carries civil Gregorian dates or exact instants and aligns with `values`.
pub(crate) fn validate_calendar_heatmap_input(
    dates: &AxisValues,
    values: &NumericValues,
) -> Result<()> {
    if !matches!(dates, AxisValues::Date(_) | AxisValues::Instant(_)) {
        return Err(Error::Data(
            "calendar_heatmap dates require civil DateValues or exact TimeValues (instants), not numeric, duration, or categorical values"
                .into(),
        ));
    }
    let n = dates.len();
    if n == 0 {
        return Err(Error::Data(
            "calendar_heatmap requires at least one observation".into(),
        ));
    }
    if values.len() != n {
        return Err(Error::Data(
            format!(
                "calendar_heatmap values length ({}) does not match dates length ({n})",
                values.len()
            )
            .into(),
        ));
    }
    Ok(())
}
