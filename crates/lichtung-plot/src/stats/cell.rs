//! Sample reductions and interval estimates for one observed cell.
//! Both plain observations and aligned views use the same estimator.
//! Only weights and user functions need the original observation metadata.
#![allow(clippy::cast_precision_loss)]
use super::{summary::stat_error, SampleView, Summary};
use crate::{
    data::{
        source::{sort_numeric_source, sort_source_by},
        RawKey,
    },
    spec::{
        ConfidenceIntervalAlgorithm, ErrorBarKind, PercentileInterval, StandardDeviation,
        StandardError,
    },
    Error,
};

mod seed;
mod weighted;

pub(crate) struct FacetIdentity(pub(crate) Vec<(RawKey, RawKey)>);

/// The original typed keys which distinguish bootstrap streams.
#[derive(Clone, Copy)]
pub(crate) struct CellKey<'a> {
    pub(crate) facets: &'a FacetIdentity,
    pub(crate) position: &'a RawKey,
    pub(crate) series: Option<&'a RawKey>,
}

#[derive(Clone, Copy)]
pub(crate) enum Observations<'a> {
    Plain(&'a [f64]),
    Aligned(SampleView<'a>),
}

pub(crate) fn validate_sample_statistic(
    statistic: &Summary,
    error_bar: &ErrorBarKind,
) -> Result<(), Error> {
    statistic.validate()?;
    match error_bar {
        ErrorBarKind::StandardError(_) if !matches!(statistic, Summary::Mean) => {
            Err(stat_error("standard error requires the mean statistic"))
        }
        ErrorBarKind::ConfidenceInterval(interval)
            if matches!(interval.algorithm, ConfidenceIntervalAlgorithm::StudentT)
                && !matches!(statistic, Summary::Mean) =>
        {
            Err(stat_error(
                "Student-t confidence interval requires the mean statistic",
            ))
        }
        _ => Ok(()),
    }
}

pub(crate) fn summarize(
    sample: Observations<'_>,
    units: Option<&[&[u8]]>,
    keys: CellKey<'_>,
    statistic: &Summary,
    error_bar: &ErrorBarKind,
) -> Result<(f64, Option<(f64, f64)>), Error> {
    validate_sample_statistic(statistic, error_bar)?;
    let (values, view, estimate) = match &sample {
        Observations::Plain(values) => (*values, None, statistic.reduce(values)?),
        Observations::Aligned(view) => (view.values(), Some(view), statistic.apply(view)?),
    };
    let interval = match error_bar {
        ErrorBarKind::Function(function) => {
            let view =
                view.ok_or_else(|| stat_error("a custom interval requires aligned observations"))?;
            function.apply(&SampleView {
                estimate: Some(estimate),
                ..*view
            })?
        }
        policy => generated_interval(values, units, estimate, statistic, policy, keys, view)?,
    };
    Ok((estimate, interval))
}

fn generated_interval(
    values: &[f64],
    units: Option<&[&[u8]]>,
    estimate: f64,
    statistic: &Summary,
    error_bar: &ErrorBarKind,
    keys: CellKey<'_>,
    view: Option<&SampleView<'_>>,
) -> Result<Option<(f64, f64)>, Error> {
    if matches!(error_bar, ErrorBarKind::Hidden) {
        return Ok(None);
    }
    if let Some(view) = view.filter(|v| v.weights().is_some()) {
        return weighted::interval(view, units, estimate, statistic, error_bar, keys);
    }
    if values.len() == 1 {
        return Ok(None);
    }
    match error_bar {
        ErrorBarKind::Function(_) => {
            unreachable!("custom interval evaluated with the observed estimate")
        }
        ErrorBarKind::Hidden => Ok(None),
        ErrorBarKind::StandardDeviation(StandardDeviation { scale }) => {
            symmetric_interval(estimate, sample_standard_deviation(values)? * scale)
                .map_err(stat_error)
        }
        ErrorBarKind::PercentileInterval(PercentileInterval { level }) => {
            central_quantiles(values, *level).map(Some)
        }
        ErrorBarKind::StandardError(StandardError { scale }) => symmetric_interval(
            estimate,
            sample_standard_deviation(values)? / (values.len() as f64).sqrt() * scale,
        )
        .map_err(stat_error),
        ErrorBarKind::ConfidenceInterval(interval) => match &interval.algorithm {
            ConfidenceIntervalAlgorithm::Bootstrap(bootstrap) => {
                if let Some(units) = units {
                    if units
                        .first()
                        .is_some_and(|first| units.iter().all(|unit| unit == first))
                    {
                        return Ok(None);
                    }
                }
                let seed = keys.seed(bootstrap.seed)?;
                percentile_bootstrap(
                    values,
                    units,
                    interval.level,
                    bootstrap.resamples,
                    seed,
                    statistic,
                    view,
                )
                .map(Some)
            }
            ConfidenceIntervalAlgorithm::StudentT => {
                let critical = crate::stats::student_t_critical(values.len() - 1, interval.level)
                    .map_err(stat_error)?;
                symmetric_interval(
                    estimate,
                    critical * sample_standard_deviation(values)? / (values.len() as f64).sqrt(),
                )
                .map_err(stat_error)
            }
        },
    }
}

fn symmetric_interval(mean: f64, half_width: f64) -> Result<Option<(f64, f64)>, &'static str> {
    let lower = mean - half_width;
    let upper = mean + half_width;
    if !half_width.is_finite() || half_width < 0.0 || !lower.is_finite() || !upper.is_finite() {
        return Err("error-bar geometry is not numerically representable");
    }
    Ok(Some((lower, upper)))
}

fn sample_standard_deviation(values: &[f64]) -> Result<f64, Error> {
    if values.len() < 2 {
        return Err(stat_error(
            "sample standard deviation requires at least two observations",
        ));
    }

    let scale = values.iter().map(|value| value.abs()).fold(0.0, f64::max);
    if !scale.is_finite() {
        return Err(stat_error("contains non-finite observations"));
    }
    if scale == 0.0 {
        return Ok(0.0);
    }
    let mut mean = 0.0;
    let mut squared_deviations = 0.0;

    for (index, value) in values.iter().enumerate() {
        let normalized = value / scale;
        let count = (index + 1) as f64;
        let delta = normalized - mean;
        mean += delta / count;
        squared_deviations += delta * (normalized - mean);
    }
    let deviation = (squared_deviations / (values.len() - 1) as f64).sqrt() * scale;
    if deviation.is_finite() {
        Ok(deviation)
    } else {
        Err(stat_error(
            "sample standard deviation is not numerically representable",
        ))
    }
}

fn central_quantiles(values: &[f64], level: f64) -> Result<(f64, f64), Error> {
    let tail = (1.0 - level) / 2.0;

    if values.is_empty()
        || !tail.is_finite()
        || !(0.0..=1.0).contains(&tail)
        || values.iter().any(|value| !value.is_finite())
    {
        return Err(stat_error(
            "could not compute the lower error-bar percentile",
        ));
    }
    let mut sorted = Vec::new();
    crate::data::source::reserve_source(&mut sorted, values.len())?;
    sorted.extend_from_slice(values);
    sort_numeric_source(&mut sorted)?;
    let lower = crate::stats::distribution::sorted_quantile(&sorted, tail);
    let upper = crate::stats::distribution::sorted_quantile(&sorted, 1.0 - tail);
    if lower.is_finite() && upper.is_finite() && lower <= upper {
        Ok((lower, upper))
    } else {
        Err(stat_error(
            "percentile error-bar geometry is not numerically representable",
        ))
    }
}

pub(crate) fn bootstrap_median(
    values: &[f64],
    resamples: usize,
    seed: u64,
    keys: CellKey<'_>,
) -> Result<(f64, f64), Error> {
    if values.is_empty() {
        return Err(stat_error("cannot bootstrap median from no observations"));
    }
    if resamples == 0 {
        return Err(stat_error("bootstrap resamples must be positive"));
    }
    if resamples > weighted::MAX_DRAWS
        || resamples.saturating_mul(values.len()) > weighted::MAX_DRAWS
    {
        return Err(stat_error(
            "bootstrap exceeds its observation budget; reduce resamples or choose an asymptotic notch",
        ));
    }
    if values.len() == 1 {
        return Ok((values[0], values[0]));
    }
    let seed = keys.seed(seed)?;
    percentile_bootstrap(values, None, 0.95, resamples, seed, &Summary::Median, None)
}

fn percentile_bootstrap(
    values: &[f64],
    units: Option<&[&[u8]]>,
    level: f64,
    resamples: usize,
    seed: u64,
    statistic: &Summary,
    view: Option<&SampleView<'_>>,
) -> Result<(f64, f64), Error> {
    use crate::data::source::{collect_source, reserve_source};
    if units.is_some_and(|units| units.len() != values.len()) {
        return Err(stat_error("sampling units must align with observations"));
    }
    statistic.validate()?;
    let mut rng = SplitMix64::new(seed);
    let mut estimates = Vec::new();
    reserve_source(&mut estimates, resamples)?;
    // Draw sorted indices instead of values to keep the selected rows and
    // sampling units synchronized, even for equal observations.
    let grouped = if let Some(units) = units {
        grouped_unit_slots(values, units)?
    } else {
        let mut indices = collect_source((0..values.len()).map(Ok))?;
        sort_slots(values, &mut indices)?;
        vec![(&[][..], indices)]
    };
    let mut sample = Vec::new();
    let mut indices = Vec::new();
    reserve_source(&mut sample, values.len())?;
    if view.is_some() {
        reserve_source(&mut indices, values.len())?;
    }
    let weighted = view.is_some_and(|v| v.weights().is_some());
    let mut remaining = weighted::MAX_DRAWS;
    for _ in 0..resamples {
        crate::operation::checkpoint()?;
        sample.clear();
        indices.clear();
        for _ in 0..grouped.len() {
            let index = if units.is_some() {
                rng.index(grouped.len())?
            } else {
                0
            };
            let unit = &grouped[index].1;
            // Repeated draws of larger units can exceed the input length.
            if weighted {
                if unit.len() > weighted::MAX_POPULATION - sample.len() {
                    return Err(weighted::over_budget());
                }
                remaining = remaining
                    .checked_sub(unit.len())
                    .ok_or_else(weighted::over_budget)?;
            }
            reserve_source(&mut sample, unit.len())?;
            if view.is_some() {
                reserve_source(&mut indices, unit.len())?;
            }
            for draw_idx in 0..unit.len() {
                if draw_idx.is_multiple_of(1024) {
                    crate::operation::checkpoint()?;
                }
                let slot = unit[rng.index(unit.len())?];
                sample.push(values[slot]);
                if view.is_some() {
                    indices.push(slot);
                }
            }
        }
        let estimate = if let Some(original) = view {
            let rows = original.rows.select(&indices)?;
            statistic.apply(&SampleView {
                values: &sample,
                rows: &rows,
                ..*original
            })?
        } else {
            statistic.reduce_in_place(&mut sample)?
        };
        estimates.push(estimate);
    }
    central_quantiles(&estimates, level)
}

fn sort_slots(values: &[f64], slots: &mut [usize]) -> Result<(), Error> {
    sort_source_by(slots, |a, b| {
        values[*a].total_cmp(&values[*b]).then_with(|| a.cmp(b))
    })
}

type UnitObservations<'a> = (&'a [u8], Vec<usize>);

fn grouped_unit_slots<'a>(
    values: &[f64],
    units: &[&'a [u8]],
) -> Result<Vec<UnitObservations<'a>>, Error> {
    let mut grouped: Vec<UnitObservations<'_>> = Vec::new();
    for (value, unit) in units.iter().copied().enumerate() {
        if let Some((_, observations)) = grouped.iter_mut().find(|(label, _)| *label == unit) {
            crate::data::source::reserve_source(observations, 1)?;
            observations.push(value);
        } else {
            crate::data::source::reserve_source(&mut grouped, 1)?;
            let mut observations = Vec::new();
            crate::data::source::reserve_source(&mut observations, 1)?;
            observations.push(value);
            grouped.push((unit, observations));
        }
    }
    sort_source_by(&mut grouped, |left, right| left.0.cmp(right.0))?;
    for (_, observations) in &mut grouped {
        sort_slots(values, observations)?;
    }
    Ok(grouped)
}

impl CellKey<'_> {
    fn seed(self, seed: u64) -> Result<u64, Error> {
        use seed::{hash_bytes, hash_key};
        let Self {
            facets,
            position: category,
            series,
        } = self;
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        hash_bytes(&mut hash, &seed.to_le_bytes())?;
        hash_bytes(
            &mut hash,
            &u64::try_from(facets.0.len())
                .expect("facet count")
                .to_le_bytes(),
        )?;
        for (name, level) in &facets.0 {
            hash_key(&mut hash, name)?;
            hash_key(&mut hash, level)?;
        }
        hash_key(&mut hash, category)?;
        if let Some(series) = series {
            hash_bytes(&mut hash, &[1])?;
            hash_key(&mut hash, series)?;
        } else {
            hash_bytes(&mut hash, &[0])?;
        }
        Ok(splitmix64(hash))
    }
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn index(&mut self, upper: usize) -> Result<usize, Error> {
        let upper = u64::try_from(upper).unwrap_or(u64::MAX);
        let limit = u64::MAX - u64::MAX % upper;
        loop {
            crate::operation::check()?;
            let value = self.next();
            if value < limit {
                return Ok(usize::try_from(value % upper).unwrap_or(0));
            }
        }
    }
}
