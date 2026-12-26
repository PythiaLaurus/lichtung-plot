//! Scientific computations, policies and owning results.

use statrs::distribution::{ContinuousCDF, StudentsT};

mod axis;
pub(crate) use axis::select as select_axis;
mod bins;
pub(crate) mod cell;
pub use bins::{HistogramEdgesFunction, HistogramWidthFunction};
pub(crate) mod curve;
pub use curve::{
    CurveDomain, CurveSampling, Function, IntoFunction, IntoParametricFunction, Parametric2DOutput,
    ParametricFunction, ParametricFunctionHandle, SampleResult, SampleSegment, SampleValue,
    ScalarFunctionHandle, ScalarOutput, TrigParameters, DEFAULT_ADAPTIVE_INITIAL_SEGMENTS,
    DEFAULT_ADAPTIVE_MAX_DEPTH, DEFAULT_ADAPTIVE_MAX_EVALS, DEFAULT_CURVE_SAMPLES,
};
/// KDE, quantiles, and other distribution primitives.
pub mod distribution;
mod field;
mod function;
pub(crate) mod grouped;
mod interval;
mod kernel;
mod ordered;
pub(crate) use ordered::OrderedSample;
mod percentiles;
pub(crate) use percentiles::MAX_PERCENTILES;
mod points;
mod population;
mod rank;
pub(crate) use population::{
    fixed_facets, reserve_key, DistributionSource, Partition, PopulationKeys,
};
pub use population::{DistributionDimensions, DistributionNormalization, DistributionScope};
pub use rank::RankTies;
/// OLS regression and related fit-line primitives.
pub mod regression;
pub(crate) mod results;
/// Built-in sample summary statistics and reusable reductions.
mod summary;
mod weights;
pub use field::CustomField;
pub(crate) use function::{BinSpec, DensitySpec, DistributionPlan, StatSelection};
pub use function::{
    BinStat, DensityStat, RankStat, Stat, StatGroup, StatResultBuilder, SummaryStat,
};
pub use interval::{DisplayInterval, IntervalLevels, IntervalMethod};
pub use kernel::{
    Bandwidth, BandwidthFunction, DensityBoundary, Kernel, KernelFunction, SupportNorm,
};
pub(crate) use kernel::{DensityDomain, WidthRule};
pub(crate) use population::LayerSample;
pub use results::{
    BinField, CountPointsField, DensityField, EcdfField, FitField, IntervalField, PercentileField,
    RankField, RenderWithResults, ScientificResult, ScientificResultEntry, StatField,
    StatFieldInfo, StatResult, SummaryField, WaterfallField,
};
pub(crate) use summary::{stable_sum, stat_error, SampleRows};
pub use summary::{IntervalFunction, SampleView, Summary, SummaryFunction};
pub use weights::{DistributionMass, FitWeights, WeightKind};

pub(crate) fn student_t_critical_975(df: usize) -> Result<f64, &'static str> {
    student_t_critical(df, 0.95)
}

pub(crate) fn student_t_critical(
    df: impl Into<num_bigint::BigUint>,
    level: f64,
) -> Result<f64, &'static str> {
    let df = df.into();
    if df == num_bigint::BigUint::ZERO {
        return Err("Student-t critical value requires positive degrees of freedom");
    }
    if !level.is_finite() || level <= 0.0 || level >= 1.0 {
        return Err("Student-t confidence level must be strictly between zero and one");
    }
    let critical = if let Some(small) = u16::try_from(&df).ok().filter(|&value| value < 8192) {
        let distribution = StudentsT::new(0.0, 1.0, f64::from(small))
            .map_err(|_| "could not construct Student-t distribution")?;
        -distribution.inverse_cdf((1.0 - level) / 2.0)
    } else {
        // For large degrees of freedom, inverse beta can stall at x ≈ 1.
        // Use the Cornish–Fisher expansion through df^-4, evaluating the
        // reciprocal directly so even an arbitrary-precision count is valid.
        let reciprocal = crate::numeric::binary::signed_ratio(1_u8.into(), df)
            .map_err(|_| "could not compute reciprocal degrees of freedom")?;
        let z = std::f64::consts::SQRT_2 * statrs::function::erf::erf_inv(level);
        let u = z * z;
        let first = (u + 1.) / 4.;
        let second = ((5. * u + 16.) * u + 3.) / 96.;
        let third = (((3. * u + 19.) * u + 17.) * u - 15.) / 384.;
        let fourth = ((((79. * u + 776.) * u + 1482.) * u - 1920.) * u - 945.) / 92160.;
        z * (1.
            + reciprocal
                * (first + reciprocal * (second + reciprocal * (third + reciprocal * fourth))))
    };
    if critical.is_finite() && critical > 0.0 {
        Ok(critical)
    } else {
        Err("Student-t critical value is not finite and positive")
    }
}

pub use crate::spec::{
    BinClosure, BinMeasure, BinSpace, Bootstrap, ConfidenceInterval, Cumulative, EcdfStat,
    EcdfTail, ErrorBar, ErrorBarKind, HistogramAnchor, HistogramBins, HistogramEdges,
    HistogramStat, HistogramWidth, PercentileInterval, RegressionBand, StandardDeviation,
    StandardError,
};

pub use crate::plots::regression::result::{
    Fit, FitCoefficients, FitDiagnostics, FitGroupResult, FitObservationRows, FitParameters,
    FitPredictionRows, FitResponse, FitResult,
};

pub use crate::plots::ellipse::{CovarianceEllipseMethod, CovarianceEllipseResult};

pub use crate::plots::ellipse::{DataEllipseResult, EllipseGeometry, EllipseMethod, EllipseSpec};
