//! Denominator populations for empirical cumulative distributions.

use super::super::histogram::mass::Total;
use crate::{
    builder::PlotDescription,
    data::source::{push_source, reserve_source},
    input::PlotInput,
    stats::{DistributionSource, Partition},
    Error, Result,
};

/// Exact masses of each declared normalization population, independent of
/// the curves actually rendered in a panel.
#[derive(Debug)]
pub(crate) struct Plan {
    pools: Vec<Total>,
    rows: Vec<usize>,
}

impl Plan {
    pub(crate) fn train(source: &PlotDescription) -> Result<Option<Self>> {
        let PlotInput::Ecdf { values, weights } = source.payload.input.as_ref() else {
            return Ok(None);
        };
        if let Some(weights) = weights {
            if weights.len() != values.len() {
                return Err(Error::Data(
                    format!(
                        "ecdf: expected {} weights, got {}",
                        values.len(),
                        weights.len()
                    )
                    .into(),
                ));
            }
            if weights
                .get_unit()
                .is_some_and(|unit| unit.is_log_position() || unit.may_be_temperature_point())
            {
                return Err(Error::Data("ecdf: weights must have additive units".into()));
            }
        }
        let raw = crate::data::strict_source_f64(values, source.source_row_map(), "ecdf")?;
        let weighted = weights.is_some();
        let keys = source.keys();
        let mut partition =
            Partition::new(&keys, &source.payload.distribution_normalization.scope())?;
        let mut rows = Vec::new();
        reserve_source(&mut rows, raw.len())?;
        let mut pools = Vec::new();
        for slot in 0..raw.len() {
            crate::operation::check()?;
            let row = keys.row(slot)?;
            let pool = partition.index(&row)?;
            if pool == pools.len() {
                push_source(&mut pools, Total::new(weighted))?;
            }
            rows.push(pool);
            let weight = source.weight(slot)?;
            if let Some(weight) = weight {
                if !weight.is_finite() || weight < 0.0 {
                    return Err(Error::Data(
                        format!(
                            "ecdf: weights require finite nonnegative mass at original slot {slot}, got {weight}"
                        )
                        .into(),
                    ));
                }
            }
            let _ = pools[pool].add(weight)?;
        }
        Ok(Some(Self { pools, rows }))
    }

    pub(crate) fn pool(&self, slot: usize) -> Result<&Total> {
        let pool = self.rows.get(slot).copied().ok_or_else(|| {
            Error::Render("ecdf source slot is outside the trained population".into())
        })?;
        self.pools
            .get(pool)
            .ok_or_else(|| Error::Render("ecdf population was not trained".into()))
    }
}
