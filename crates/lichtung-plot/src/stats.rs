//! Scientific computations, policies and owning results.

use statrs::distribution::{ContinuousCDF, StudentsT};

/// KDE, quantiles, and other distribution primitives.
pub mod distribution;
mod field;
mod function;
mod kernel;
mod points;
/// OLS regression and related fit-line primitives.
pub mod regression;
pub(crate) mod results;
/// Built-in sample summary statistics and reusable reductions.
mod summary;
pub use field::CustomField;
pub use function::{Stat, StatGroup, StatResultBuilder};
pub use kernel::{Bandwidth, Kernel};
pub use results::{
    BinField, CountPointsField, DensityField, FitField, RenderWithResults, ScientificResult,
    ScientificResultEntry, StatField, StatFieldInfo, StatResult, SummaryField, WaterfallField,
};
pub(crate) use summary::{stable_sum, SampleRows};
pub use summary::{IntervalFunction, SampleView, Summary, SummaryFunction};

pub(crate) fn student_t_critical_975(df: usize) -> Result<f64, &'static str> {
    student_t_critical(df, 0.95)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "an in-memory sample cannot approach the first usize not exactly representable as f64"
)]
pub(crate) fn student_t_critical(df: usize, level: f64) -> Result<f64, &'static str> {
    if df == 0 {
        return Err("Student-t critical value requires positive degrees of freedom");
    }
    if !level.is_finite() || level <= 0.0 || level >= 1.0 {
        return Err("Student-t confidence level must be strictly between zero and one");
    }
    let distribution = StudentsT::new(0.0, 1.0, df as f64)
        .map_err(|_| "could not construct Student-t distribution")?;
    let critical = distribution.inverse_cdf(0.5 + level / 2.0);
    if critical.is_finite() && critical > 0.0 {
        Ok(critical)
    } else {
        Err("Student-t critical value is not finite and positive")
    }
}

pub use crate::spec::{
    Bootstrap, ConfidenceInterval, ErrorBar, ErrorBarKind, HistogramBins, HistogramStat,
    PercentileInterval, RegressionBand, StandardDeviation, StandardError,
};

pub use crate::plots::regression::result::{
    Fit, FitCoefficients, FitDiagnostics, FitGroupResult, FitObservationRows, FitParameters,
    FitPredictionRows, FitResponse, FitResult,
};
