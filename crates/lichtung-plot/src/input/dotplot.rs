//! Closed semantic inputs and configuration types for standalone Dotplot (`27bo` + `G13`).

use crate::{
    coordinates::Orientation,
    data::{ExactInteger, IntegerValues, SourceRows},
    spec::{BinClosure, HistogramBins},
    stats::{DistributionScope, FitWeights, WeightKind},
    Error, NumericValues, Result,
};

/// Upper bound on total rendered dots in one dotplot to prevent unbounded allocation.
pub(crate) const MAX_DOTPLOT_DOTS: usize = 1_000_000;

/// Upper bound on requested equal-probability quantile dots (`G13`).
pub(crate) const MAX_QUANTILE_DOTS: usize = 1_000_000;

/// Binning strategy for sample dotplots (`27bo`).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DotplotBinning {
    /// Wilkinson dot-density scan (`x >= bin_start + bin_width` starts a new bin;
    /// each bin center is the midpoint of its extreme observations).
    ///
    /// When `bin_width` is `None`, the automatic candidate is `span / 30` within
    /// the binning scope (a zero-span scope requires an explicit positive width).
    DotDensity {
        /// Positive finite width in original sample units, or `None` for automatic `span / 30`.
        bin_width: Option<f64>,
    },
    /// Fixed-edge histogram-style binning with an explicit boundary closure rule.
    Histodot {
        /// Edge-selection rule reusing the shared histogram binning engine.
        bins: HistogramBins,
        /// Which side owns interior boundary observations (default `BinClosure::Left`).
        closure: BinClosure,
    },
}

impl Default for DotplotBinning {
    fn default() -> Self {
        Self::DotDensity { bin_width: None }
    }
}

impl DotplotBinning {
    /// Default Wilkinson dot-density scan with automatic width (`span / 30`).
    #[must_use]
    pub const fn dotdensity() -> Self {
        Self::DotDensity { bin_width: None }
    }

    /// Wilkinson dot-density scan with an explicit positive finite width in sample units.
    pub fn dotdensity_width(bin_width: f64) -> Result<Self> {
        validate_positive_finite(bin_width, "dotplot bin_width")?;
        Ok(Self::DotDensity {
            bin_width: Some(bin_width),
        })
    }

    /// Fixed-edge histodot binning with default left-closed intervals.
    #[must_use]
    pub fn histodot(bins: impl Into<HistogramBins>) -> Self {
        Self::Histodot {
            bins: bins.into(),
            closure: BinClosure::Left,
        }
    }

    /// Fixed-edge histodot binning with explicit boundary closure.
    #[must_use]
    pub fn histodot_closed(bins: impl Into<HistogramBins>, closure: BinClosure) -> Self {
        Self::Histodot {
            bins: bins.into(),
            closure,
        }
    }

    /// Fixed-edge histodot binning with a positive finite bin width.
    pub fn histodot_width(bin_width: f64) -> Result<Self> {
        validate_positive_finite(bin_width, "dotplot bin_width")?;
        Ok(Self::Histodot {
            bins: HistogramBins::Width(bin_width),
            closure: BinClosure::Left,
        })
    }

    /// Fixed-edge histodot binning with strictly increasing explicit edges.
    pub fn histodot_edges(edges: impl IntoIterator<Item = f64>) -> Result<Self> {
        let bins = HistogramBins::edges(edges.into_iter().collect())?;
        Ok(Self::Histodot {
            bins,
            closure: BinClosure::Left,
        })
    }

    /// Override the interior boundary closure on a histodot specification.
    pub fn closure(self, closure: BinClosure) -> Result<Self> {
        match self {
            Self::Histodot { bins, .. } => Ok(Self::Histodot { bins, closure }),
            Self::DotDensity { .. } => Err(Error::Data(
                "dotplot bin closure applies only to histodot binning, not dotdensity".into(),
            )),
        }
    }

    /// Explicit bin width for dot-density or fixed-width histodot binning, if specified.
    #[must_use]
    pub const fn bin_width(&self) -> Option<f64> {
        match self {
            Self::DotDensity { bin_width } => *bin_width,
            Self::Histodot {
                bins: HistogramBins::Width(width) | HistogramBins::Anchored { width, .. },
                ..
            } => Some(*width),
            Self::Histodot { .. } => None,
        }
    }

    /// Histogram edge rule for histodot binning, or `None` for dot-density.
    #[must_use]
    pub const fn bins(&self) -> Option<&HistogramBins> {
        match self {
            Self::Histodot { bins, .. } => Some(bins),
            Self::DotDensity { .. } => None,
        }
    }

    /// Boundary closure rule for histodot binning, or `None` for dot-density.
    #[must_use]
    pub const fn get_closure(&self) -> Option<BinClosure> {
        match self {
            Self::Histodot { closure, .. } => Some(*closure),
            Self::DotDensity { .. } => None,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::DotDensity { bin_width: None } => Ok(()),
            Self::DotDensity {
                bin_width: Some(width),
            } => validate_positive_finite(*width, "dotplot bin_width"),
            Self::Histodot { bins, .. } => match bins {
                HistogramBins::Count(0) => Err(Error::Data(
                    "dotplot histodot bin count must be greater than zero".into(),
                )),
                HistogramBins::Count(count) if *count > HistogramBins::MAX_BINS => {
                    Err(Error::Data(
                        format!(
                            "dotplot histodot bin count {count} exceeds limit {}",
                            HistogramBins::MAX_BINS
                        )
                        .into(),
                    ))
                }
                HistogramBins::Width(width) if !width.is_finite() || *width <= 0.0 => {
                    Err(Error::Data(
                        format!(
                            "dotplot histodot bin width must be positive and finite; got {width}"
                        )
                        .into(),
                    ))
                }
                HistogramBins::Anchored { width, anchor } => {
                    validate_positive_finite(*width, "dotplot histodot bin width")?;
                    if !anchor.value().is_finite() {
                        return Err(Error::Data("dotplot histodot anchor must be finite".into()));
                    }
                    Ok(())
                }
                _ => Ok(()),
            },
        }
    }
}

/// Direction in which stacked dots grow away from the stacking baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum StackDirection {
    /// Stack in the positive perpendicular direction (upward when horizontal; default).
    #[default]
    Up,
    /// Stack in the negative perpendicular direction (downward when horizontal).
    Down,
    /// Center each stack symmetrically around the baseline.
    Center,
    /// Center each stack symmetrically on a common whole-dot lattice regardless of parity.
    CenterWhole,
}

impl StackDirection {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Center => "center",
            Self::CenterWhole => "center_whole",
        }
    }

    /// Resolve a canonical spelling for recipes and bindings.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "center" => Some(Self::Center),
            "center_whole" | "centerwhole" => Some(Self::CenterWhole),
            _ => None,
        }
    }
}

/// Stacking layout for equal-probability quantile dotplots (`G13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum QuantileDotLayout {
    /// Wilkinson dot-stacking (default).
    #[default]
    Stack,
    /// Row-weaving layout preserving exact quantile positions along the value axis.
    Weave,
    /// Collision-free swarm placement preserving exact quantile positions along the value axis.
    Swarm,
}

impl QuantileDotLayout {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stack => "stack",
            Self::Weave => "weave",
            Self::Swarm => "swarm",
        }
    }

    /// Resolve a canonical spelling for recipes and bindings.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "stack" => Some(Self::Stack),
            "weave" => Some(Self::Weave),
            "swarm" => Some(Self::Swarm),
            _ => None,
        }
    }
}

/// Closed semantic input modes for `PlotKind::Dotplot`.
#[derive(Debug, Clone)]
pub(crate) enum DotplotInput {
    /// Sample observations (supports binned dotplot `27bo` or sample equal-probability quantiles `G13`).
    Samples {
        values: NumericValues,
        weights: Option<FitWeights>,
    },
    /// Supplied bin centers with nonnegative exact integer dot counts (`27bo`).
    BinCenters {
        centers: NumericValues,
        counts: IntegerValues,
    },
    /// Supplied monotonic bin edges (`b + 1`) with nonnegative exact integer dot counts (`b`) (`27bo`).
    BinEdges {
        edges: NumericValues,
        counts: IntegerValues,
    },
    /// Supplied equal-probability quantile midpoints and values (`G13`).
    Quantiles {
        probabilities: NumericValues,
        values: NumericValues,
    },
}

impl DotplotInput {
    pub(crate) const fn is_samples(&self) -> bool {
        matches!(self, Self::Samples { .. })
    }

    pub(crate) const fn is_supplied_bins(&self) -> bool {
        matches!(self, Self::BinCenters { .. } | Self::BinEdges { .. })
    }

    pub(crate) const fn is_supplied_quantiles(&self) -> bool {
        matches!(self, Self::Quantiles { .. })
    }

    /// Logical record count aligned with `hue`, `group`, `facet`, and `source_rows`.
    pub(crate) fn row_len(&self) -> usize {
        match self {
            Self::Samples { values, .. } | Self::Quantiles { values, .. } => values.len(),
            Self::BinCenters { counts, .. } | Self::BinEdges { counts, .. } => counts.len(),
        }
    }

    /// Primary measurement column on the value axis (carries physical unit if any).
    pub(crate) const fn measurement(&self) -> &NumericValues {
        match self {
            Self::Samples { values, .. } | Self::Quantiles { values, .. } => values,
            Self::BinCenters { centers, .. } => centers,
            Self::BinEdges { edges, .. } => edges,
        }
    }

    pub(crate) const fn weights(&self) -> Option<&FitWeights> {
        match self {
            Self::Samples { weights, .. } => weights.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn set_weights(
        &mut self,
        weights: Option<(FitWeights, WeightKind)>,
        rows: Option<&SourceRows>,
        quantile_mode: bool,
    ) -> Result<()> {
        let Self::Samples {
            values,
            weights: slot,
        } = self
        else {
            return Err(Error::Data(
                "dotplot weights require sample observations; supplied bins or quantiles carry their own counts or probabilities".into(),
            ));
        };
        let Some((weights, kind)) = weights else {
            *slot = None;
            return Ok(());
        };
        if kind == WeightKind::Precision {
            return Err(Error::Data(
                "dotplot weights support Frequency or Case, not Precision".into(),
            ));
        }
        weights.validate(kind, values.len(), rows)?;
        if !quantile_mode {
            validate_binned_weights(&weights, rows)?;
        }
        *slot = Some(weights);
        Ok(())
    }
}

/// Dotplot-specific scientific and display configuration owned by `PlotPayload`.
#[derive(Debug, Clone)]
pub(crate) struct DotplotSpec {
    pub(crate) binning: DotplotBinning,
    pub(crate) explicit_binning: bool,
    pub(crate) bin_scope: DistributionScope,
    pub(crate) explicit_bin_scope: bool,
    pub(crate) quantiles: Option<usize>,
    pub(crate) layout: QuantileDotLayout,
    pub(crate) explicit_layout: bool,
    pub(crate) stack_direction: StackDirection,
    pub(crate) dot_size: f64,
    pub(crate) stack_ratio: f64,
    pub(crate) orientation: Orientation,
}

impl Default for DotplotSpec {
    fn default() -> Self {
        Self {
            binning: DotplotBinning::default(),
            explicit_binning: false,
            bin_scope: DistributionScope::Group,
            explicit_bin_scope: false,
            quantiles: None,
            layout: QuantileDotLayout::Stack,
            explicit_layout: false,
            stack_direction: StackDirection::Up,
            dot_size: 1.0,
            stack_ratio: 1.0,
            orientation: Orientation::Horizontal,
        }
    }
}

impl DotplotSpec {
    fn reject_sample_options(&self, mode: &str) -> Result<()> {
        if self.explicit_binning {
            return Err(Error::Data(
                format!("dotplot: {mode} are mutually exclusive with sample binning").into(),
            ));
        }
        if self.explicit_bin_scope {
            return Err(Error::Data(
                format!("dotplot: {mode} are mutually exclusive with bin_scope").into(),
            ));
        }
        if self.quantiles.is_some() {
            return Err(Error::Data(
                format!("dotplot: {mode} are mutually exclusive with sample quantiles(k)").into(),
            ));
        }
        Ok(())
    }

    /// Validate mutual exclusions and scalar parameters against the actual input mode.
    pub(crate) fn validate(&self, input: &DotplotInput, rows: Option<&SourceRows>) -> Result<()> {
        validate_positive_finite(self.dot_size, "dotplot dot_size")?;
        validate_positive_finite(self.stack_ratio, "dotplot stack_ratio")?;
        if let Some(k) = self.quantiles {
            validate_quantile_count(k)?;
        }
        match input {
            DotplotInput::Samples { values, weights } => {
                if values.is_empty() {
                    return Err(Error::Data(
                        "dotplot: value column contains no observations".into(),
                    ));
                }
                if self.quantiles.is_some() {
                    if self.explicit_binning {
                        return Err(Error::Data(
                            "dotplot: quantiles mode is mutually exclusive with explicit binning (dotdensity/histodot/bin_width)"
                                .into(),
                        ));
                    }
                    if self.explicit_bin_scope {
                        return Err(Error::Data(
                            "dotplot: quantiles mode is mutually exclusive with bin_scope".into(),
                        ));
                    }
                } else {
                    self.binning.validate()?;
                    if self.explicit_layout && self.layout != QuantileDotLayout::Stack {
                        return Err(Error::Data(
                            format!(
                                "dotplot: layout {:?} applies only to equal-probability quantile dotplots, not binned dotplots",
                                self.layout.as_str()
                            )
                            .into(),
                        ));
                    }
                    if let Some(weights) = weights {
                        validate_binned_weights(weights, rows)?;
                    }
                }
            }
            DotplotInput::BinCenters { centers, counts } => {
                self.reject_sample_options("supplied centers/counts bins")?;
                if self.explicit_layout && self.layout != QuantileDotLayout::Stack {
                    return Err(Error::Data(
                        "dotplot: quantile layout applies only to equal-probability quantile dotplots"
                            .into(),
                    ));
                }
                validate_supplied_bin_centers(centers, counts)?;
            }
            DotplotInput::BinEdges { edges, counts } => {
                self.reject_sample_options("supplied edges/counts bins")?;
                if self.explicit_layout && self.layout != QuantileDotLayout::Stack {
                    return Err(Error::Data(
                        "dotplot: quantile layout applies only to equal-probability quantile dotplots"
                            .into(),
                    ));
                }
                validate_supplied_bin_edges(edges, counts)?;
            }
            DotplotInput::Quantiles {
                probabilities,
                values,
            } => {
                self.reject_sample_options("supplied quantile_probabilities/quantile_values")?;
                validate_supplied_quantiles_basic(probabilities, values)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_positive_finite(value: f64, label: &str) -> Result<()> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Error::Data(
            format!("{label} must be finite and positive, got {value}").into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_quantile_count(count: usize) -> Result<()> {
    if count == 0 || count > MAX_QUANTILE_DOTS {
        return Err(Error::Data(
            format!("dotplot quantiles must be between 1 and {MAX_QUANTILE_DOTS}, got {count}")
                .into(),
        ));
    }
    Ok(())
}

pub(crate) fn checked_exact_count(value: &ExactInteger, context: &str) -> Result<usize> {
    if value.is_negative() {
        return Err(Error::Data(
            format!(
                "{context}: dot count must be a nonnegative integer, got {}",
                value.to_bigint()
            )
            .into(),
        ));
    }
    let count = value
        .to_u128()
        .and_then(|v| usize::try_from(v).ok())
        .filter(|&v| v <= MAX_DOTPLOT_DOTS)
        .ok_or_else(|| {
            Error::Data(
                format!(
                    "{context}: dot count {} exceeds the dotplot allocation limit of {MAX_DOTPLOT_DOTS}",
                    value.to_bigint()
                )
                .into(),
            )
        })?;
    Ok(count)
}

pub(crate) fn checked_numeric_frequency(value: f64, context: &str) -> Result<usize> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
        return Err(Error::Data(
            format!(
                "{context}: binned dotplot requires nonnegative integer counts/frequencies, got {value}; use a mass bar/histogram or provide exact integers"
            )
            .into(),
        ));
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "MAX_DOTPLOT_DOTS = 1_000_000 is exactly representable in f64"
    )]
    if value > MAX_DOTPLOT_DOTS as f64 {
        return Err(Error::Data(
            format!(
                "{context}: frequency {value} exceeds the dotplot allocation limit of {MAX_DOTPLOT_DOTS}"
            )
            .into(),
        ));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is validated as finite nonnegative exact integer <= MAX_DOTPLOT_DOTS"
    )]
    Ok(value as usize)
}

pub(crate) fn validate_binned_weights(
    weights: &FitWeights,
    rows: Option<&SourceRows>,
) -> Result<()> {
    let mut total: usize = 0;
    for slot in 0..weights.len() {
        crate::operation::check()?;
        let identity = rows
            .and_then(|r| r.get(slot))
            .map_or_else(String::new, |id| format!(" (row ID {id})"));
        let context = format!("dotplot weights at slot {slot}{identity}");
        let count = match weights {
            FitWeights::Frequency(ints) => {
                let value = ints
                    .get(slot)
                    .flatten()
                    .ok_or_else(|| Error::Data(format!("{context}: missing frequency").into()))?;
                checked_exact_count(value, &context)?
            }
            FitWeights::Numeric(nums) => {
                let value = nums
                    .get(slot)
                    .flatten()
                    .ok_or_else(|| Error::Data(format!("{context}: missing weight").into()))?;
                checked_numeric_frequency(value, &context)?
            }
        };
        total = total
            .checked_add(count)
            .filter(|&sum| sum <= MAX_DOTPLOT_DOTS)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                    "dotplot: total expanded dots exceeds the safety limit of {MAX_DOTPLOT_DOTS}"
                )
                    .into(),
                )
            })?;
    }
    Ok(())
}

pub(crate) fn validate_supplied_bin_centers(
    centers: &NumericValues,
    counts: &IntegerValues,
) -> Result<()> {
    if centers.is_empty() {
        return Err(Error::Data(
            "dotplot_bins: centers and counts must be nonempty".into(),
        ));
    }
    if centers.len() != counts.len() {
        return Err(Error::Data(
            format!(
                "dotplot_bins: centers length {} does not match counts length {}",
                centers.len(),
                counts.len()
            )
            .into(),
        ));
    }
    let mut total: usize = 0;
    for bin in 0..centers.len() {
        crate::operation::check()?;
        let center = centers.get(bin).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_bins: missing center at bin {bin}").into())
        })?;
        if !center.is_finite() {
            return Err(Error::Data(
                format!("dotplot_bins: center must be finite at bin {bin}, got {center}").into(),
            ));
        }
        let raw_count = counts.get(bin).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_bins: missing count at bin {bin}").into())
        })?;
        let count = checked_exact_count(raw_count, &format!("dotplot_bins bin {bin}"))?;
        total = total
            .checked_add(count)
            .filter(|&sum| sum <= MAX_DOTPLOT_DOTS)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                    "dotplot_bins: total dot count exceeds the safety limit of {MAX_DOTPLOT_DOTS}"
                )
                    .into(),
                )
            })?;
    }
    Ok(())
}

pub(crate) fn validate_supplied_bin_edges(
    edges: &NumericValues,
    counts: &IntegerValues,
) -> Result<()> {
    if counts.is_empty() {
        return Err(Error::Data(
            "dotplot_bin_edges: counts must be nonempty".into(),
        ));
    }
    if edges.len() != counts.len() + 1 {
        return Err(Error::Data(
            format!(
                "dotplot_bin_edges: edges length {} must equal counts length {} + 1",
                edges.len(),
                counts.len()
            )
            .into(),
        ));
    }
    let mut prev: Option<f64> = None;
    for idx in 0..edges.len() {
        crate::operation::check()?;
        let edge = edges.get(idx).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_bin_edges: missing edge at index {idx}").into())
        })?;
        if !edge.is_finite() {
            return Err(Error::Data(
                format!("dotplot_bin_edges: edge must be finite at index {idx}, got {edge}").into(),
            ));
        }
        if let Some(p) = prev {
            if edge <= p {
                return Err(Error::Data(
                    format!(
                        "dotplot_bin_edges: edges must be strictly increasing; edge[{idx}]={edge} <= edge[{}]={p}",
                        idx - 1
                    )
                    .into(),
                ));
            }
        }
        prev = Some(edge);
    }
    let mut total: usize = 0;
    for bin in 0..counts.len() {
        crate::operation::check()?;
        let raw_count = counts.get(bin).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_bin_edges: missing count at bin {bin}").into())
        })?;
        let count = checked_exact_count(raw_count, &format!("dotplot_bin_edges bin {bin}"))?;
        total = total.checked_add(count).filter(|&sum| sum <= MAX_DOTPLOT_DOTS).ok_or_else(|| {
            Error::Data(
                format!(
                    "dotplot_bin_edges: total dot count exceeds the safety limit of {MAX_DOTPLOT_DOTS}"
                )
                .into(),
            )
        })?;
    }
    Ok(())
}

pub(crate) fn validate_supplied_quantiles_basic(
    probabilities: &NumericValues,
    values: &NumericValues,
) -> Result<()> {
    if probabilities.is_empty() {
        return Err(Error::Data(
            "dotplot_quantiles: quantile_probabilities and quantile_values must be nonempty".into(),
        ));
    }
    if probabilities.len() != values.len() {
        return Err(Error::Data(
            format!(
                "dotplot_quantiles: quantile_probabilities length {} does not match quantile_values length {}",
                probabilities.len(),
                values.len()
            )
            .into(),
        ));
    }
    if let Some(unit) = probabilities.get_unit() {
        let dimensionless = crate::units::Unit::parse("1")?;
        if !unit.same_representation(&dimensionless) {
            return Err(Error::Data(
                format!(
                    "dotplot_quantiles: quantile_probabilities must be dimensionless probabilities in (0, 1), not unit {}",
                    unit.expression()
                )
                .into(),
            ));
        }
    }
    for i in 0..probabilities.len() {
        crate::operation::check()?;
        let p = probabilities.get(i).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_quantiles: missing probability at slot {i}").into())
        })?;
        if !p.is_finite() || p <= 0.0 || p >= 1.0 {
            return Err(Error::Data(
                format!(
                    "dotplot_quantiles: quantile_probabilities must be finite and strictly in (0, 1) (not scaled percentages); got {p} at slot {i}"
                )
                .into(),
            ));
        }
        let v = values.get(i).flatten().ok_or_else(|| {
            Error::Data(format!("dotplot_quantiles: missing quantile value at slot {i}").into())
        })?;
        if !v.is_finite() {
            return Err(Error::Data(
                format!("dotplot_quantiles: quantile_values must be finite at slot {i}, got {v}")
                    .into(),
            ));
        }
    }
    Ok(())
}

/// Correctly rounded IEEE-754 binary64 equal-probability midpoint `(2 * rank + 1) / (2 * count)`.
///
/// For `count <= MAX_QUANTILE_DOTS = 1_000_000`, both `2 * rank + 1` and `2 * count` are
/// exact in binary64, so a single IEEE-754 division yields the uniquely rounded midpoint.
#[inline]
pub(crate) fn exact_equal_probability_midpoint(rank: usize, count: usize) -> f64 {
    debug_assert!(count > 0 && count <= MAX_QUANTILE_DOTS && rank < count);
    #[expect(
        clippy::cast_precision_loss,
        reason = "2 * rank + 1 and 2 * count are at most 2_000_000 << 2^53, exact in f64"
    )]
    let num = (2 * rank + 1) as f64;
    #[expect(
        clippy::cast_precision_loss,
        reason = "2 * count <= 2_000_000 << 2^53, exact in f64"
    )]
    let den = (2 * count) as f64;
    num / den
}

/// Verify that a group's supplied probabilities form the exact bit-identical equal-probability
/// midpoint set `{(i + 0.5) / k | i = 0..k}` and that values are non-decreasing in `p`.
pub(crate) fn validate_equal_probability_midpoint_group(
    probs: &[f64],
    values: &[f64],
    context: &str,
) -> Result<()> {
    let k = probs.len();
    if k == 0 || k > MAX_QUANTILE_DOTS {
        return Err(Error::Data(
            format!(
                "{context}: quantile dot count must be between 1 and {MAX_QUANTILE_DOTS}, got {k}"
            )
            .into(),
        ));
    }
    let mut order: Vec<usize> = crate::data::source::collect_source((0..k).map(Ok))?;
    crate::data::source::sort_source_by(&mut order, |&a, &b| probs[a].total_cmp(&probs[b]))?;
    let mut prev_p: Option<f64> = None;
    let mut prev_v: Option<f64> = None;
    for (rank, &idx) in order.iter().enumerate() {
        crate::operation::check()?;
        let p = probs[idx];
        let v = values[idx];
        if !p.is_finite() || p <= 0.0 || p >= 1.0 {
            return Err(Error::Data(
                format!("{context}: quantile_probabilities must be strictly in (0, 1); got {p}")
                    .into(),
            ));
        }
        if let Some(pp) = prev_p {
            if p.to_bits() == pp.to_bits() {
                return Err(Error::Data(
                    format!("{context}: duplicate quantile probability {p}").into(),
                ));
            }
        }
        let expected = exact_equal_probability_midpoint(rank, k);
        if p.to_bits() != expected.to_bits() {
            return Err(Error::Data(
                format!(
                    "{context}: quantile_probabilities must be the exact equal-probability midpoint set ((i + 0.5) / {k}); expected {expected:?} at rank {rank}, got {p:?} (for arbitrary quantiles use a point plot)"
                )
                .into(),
            ));
        }
        if let Some(pv) = prev_v {
            if v < pv {
                return Err(Error::Data(
                    format!(
                        "{context}: quantile_values must be non-decreasing with quantile_probabilities; value {v} at p={p} is less than previous value {pv}"
                    )
                    .into(),
                ));
            }
        }
        prev_p = Some(p);
        prev_v = Some(v);
    }
    Ok(())
}
