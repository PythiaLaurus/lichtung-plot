//! Standalone stage funnel input validation helpers.

use crate::{CategoryValues, Error, NumericValues, Result};

/// Validate that stage funnel `stage`, `value`, and optional `series` columns are aligned,
/// non-empty, use valid discrete raw keys, and carry an additive (ratio-scale) unit if measured.
pub(crate) fn validate_stage_funnel_input(
    stage: &CategoryValues,
    value: &NumericValues,
    series: Option<&CategoryValues>,
) -> Result<()> {
    let n = stage.len();
    if n == 0 {
        return Err(Error::Data(
            "stage_funnel: requires at least one stage record".into(),
        ));
    }
    if value.len() != n {
        return Err(Error::Data(
            format!(
                "stage_funnel: value length ({}) does not match stage length ({n})",
                value.len()
            )
            .into(),
        ));
    }
    if let Some(series) = series {
        if series.len() != n {
            return Err(Error::Data(
                format!(
                    "stage_funnel: series length ({}) does not match stage length ({n})",
                    series.len()
                )
                .into(),
            ));
        }
        series.validate_discrete_keys("series")?;
    }
    stage.validate_discrete_keys("stage")?;
    if let Some(unit) = value.get_unit() {
        if !unit.is_additive() {
            return Err(Error::Data(
                format!(
                    "stage_funnel: value unit {} is not an additive ratio scale with a physical zero",
                    unit.expression()
                )
                .into(),
            ));
        }
    }
    Ok(())
}
