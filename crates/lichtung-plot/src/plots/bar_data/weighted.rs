//! Generated intervals for explicitly weighted sample cells.
use super::{
    percentile_bootstrap, stable_cell_seed, stat_error, symmetric_interval,
    ConfidenceIntervalAlgorithm, ErrorBarKind, FacetIdentity, SampleView, Summary,
};
use crate::{
    data::{source::collect_source, IntegerValues},
    stats::FitWeights,
    Result,
};

pub(super) const MAX_POPULATION: usize = 1_000_000;
pub(super) const MAX_DRAWS: usize = 100_000_000;

pub(super) fn over_budget() -> crate::Error {
    stat_error("weighted bootstrap exceeds its observation budget; reduce resamples or choose a non-resampling interval")
}

pub(super) fn interval(
    view: &SampleView<'_>,
    units: Option<&[&[u8]]>,
    estimate: f64,
    statistic: &Summary,
    policy: &ErrorBarKind,
    facets: &FacetIdentity,
) -> Result<Option<(f64, f64)>> {
    let weights = view.weights().expect("weighted sample");
    let n = match weights {
        FitWeights::Frequency(_) => weights.total()?,
        FitWeights::Numeric(values) => {
            if !matches!(policy, ErrorBarKind::PercentileInterval(_))
                && !matches!(policy, ErrorBarKind::ConfidenceInterval(spec) if matches!(spec.algorithm, ConfidenceIntervalAlgorithm::Bootstrap(_)))
            {
                return Err(stat_error("case weights have no sample degrees of freedom; use frequency weights, bootstrap, percentiles or a custom interval"));
            }
            num_bigint::BigUint::from(values.iter().flatten().filter(|w| *w > 0.).count())
        }
    };
    if n == num_bigint::BigUint::ZERO {
        return Err(stat_error(
            "weighted intervals require positive total weight",
        ));
    }
    if n == num_bigint::BigUint::from(1_u8) {
        return Ok(None);
    }
    let width = match policy {
        ErrorBarKind::StandardDeviation(rule) => {
            weights.frequency_spread(view.values(), false)? * rule.scale
        }
        ErrorBarKind::StandardError(rule) => {
            weights.frequency_spread(view.values(), true)? * rule.scale
        }
        ErrorBarKind::PercentileInterval(rule) => {
            let tail = (1. - rule.level) / 2.;
            return Ok(Some((
                weights.quantile(view.values(), tail)?,
                weights.quantile(view.values(), 1. - tail)?,
            )));
        }
        ErrorBarKind::ConfidenceInterval(rule) => match &rule.algorithm {
            ConfidenceIntervalAlgorithm::StudentT => {
                let critical =
                    crate::stats::student_t_critical(n - 1_u8, rule.level).map_err(stat_error)?;
                critical * weights.frequency_spread(view.values(), true)?
            }
            ConfidenceIntervalAlgorithm::Bootstrap(bootstrap) => {
                let seed = stable_cell_seed(
                    bootstrap.seed,
                    facets,
                    view.category().expect("bar category"),
                    view.series(),
                )?;
                return bootstrap_interval(
                    view,
                    units,
                    statistic,
                    rule.level,
                    bootstrap.resamples,
                    seed,
                );
            }
        },
        ErrorBarKind::Hidden | ErrorBarKind::Function(_) => unreachable!("non-generated interval"),
    };
    symmetric_interval(estimate, width).map_err(stat_error)
}

// A frequency draw samples occurrences, not the compressed input records.
// Repeated slots and IDs therefore carry unit frequency in the drawn sample.
fn bootstrap_interval(
    view: &SampleView<'_>,
    units: Option<&[&[u8]]>,
    statistic: &Summary,
    level: f64,
    resamples: usize,
    seed: u64,
) -> Result<Option<(f64, f64)>> {
    let weights = view.weights().expect("weighted bootstrap");
    let multiplicity = |slot: usize| match weights {
        FitWeights::Frequency(w) => w
            .get(slot)
            .flatten()
            .and_then(crate::data::ExactInteger::to_usize),
        FitWeights::Numeric(w) => w.get(slot).flatten().map(|v| usize::from(v > 0.)),
    };
    if let Some(units) = units {
        let mut active = units
            .iter()
            .enumerate()
            .filter_map(|(i, &unit)| (multiplicity(i) != Some(0)).then_some(unit));
        if active.next().is_none_or(|first| active.all(|u| u == first)) {
            return Ok(None);
        }
    }
    let budget = MAX_POPULATION.min(MAX_DRAWS / resamples);
    let mut n = 0;
    for i in 0..weights.len() {
        crate::operation::check()?;
        n = multiplicity(i)
            .and_then(|w| w.checked_add(n))
            .filter(|&sum| sum <= budget)
            .ok_or_else(over_budget)?;
    }
    let mut indices = Vec::new();
    crate::data::source::reserve_source(&mut indices, n)?;
    for i in 0..weights.len() {
        crate::operation::check()?;
        indices.extend(std::iter::repeat_n(
            i,
            multiplicity(i).expect("validated count"),
        ));
    }
    let values = collect_source(indices.iter().map(|&i| Ok(view.values()[i])))?;
    let units = units
        .map(|keys| collect_source(indices.iter().map(|&i| Ok(keys[i]))))
        .transpose()?;
    let mut rows = view.rows.select(&indices)?;
    if let FitWeights::Frequency(w) = weights {
        rows.weights = Some(FitWeights::Frequency(IntegerValues::new(
            w.name(),
            std::iter::repeat_n(1_u8.into(), n),
        )?));
    }
    let population = SampleView {
        rows: &rows,
        values: &values,
        ..*view
    };
    percentile_bootstrap(
        &values,
        units.as_deref(),
        level,
        resamples,
        seed,
        statistic,
        Some(&population),
    )
    .map(Some)
}
