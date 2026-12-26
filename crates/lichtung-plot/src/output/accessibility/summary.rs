//! Summarize only the domains explicitly requested from scientific preparation.
//! Keep typed group keys and actual dimensionality without retaining row data.
use super::{capture::Plan, AccessibilityRole as Role, Tree};
use crate::{
    data::GroupKey,
    elements::LayerSlot,
    stats::{EcdfStat, EcdfTail, HistogramStat, ScientificResult},
    Result,
};
use std::collections::HashMap;

/// Kind of the requested scientific result. A histogram's normalization
/// belongs to the result, independently of how the axis title is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessibilityStatistic {
    /// Histogram and its actual normalization.
    Histogram(HistogramStat),
    /// Evaluated density.
    Density,
    /// Empirical cumulative distribution with its actual statistic and tail.
    Ecdf(EcdfStat, EcdfTail),
    /// Folded deviations and signed band contributions.
    Horizon,
    /// Stage quantities, ratios and solved dimensions.
    StageFunnel,
    /// Allocated cells by input category.
    Waffle,
    /// Stacked area intervals.
    Stackplot,
    /// Probability plot quantiles.
    ProbabilityPlot,
    /// Fitted model.
    Fit,
    /// A set of statistical fields.
    Stat,
    /// Box summaries.
    Box,
    /// Deep-quantile letter values.
    LetterValues,
    /// Categorical density profiles.
    Profiles,
    /// Raincloud geometry.
    Raincloud,
    /// Sampled univariate function line or 2D parametric curve.
    Sample,
    /// Binned dotplot bins.
    Dotplot,
    /// Equal-probability quantile dots.
    QuantileDots,
    /// Exclusive regions of an Euler or Venn diagram.
    Euler,
    /// UpSet set-intersection counts or masses.
    Upset,
    /// Gregorian calendar heatmap cells and bounds.
    Calendar,
}

/// Shape of one independent member domain in a requested scientific result.
/// For example, histogram bins and rug observations have separate domains.
/// Their lengths must not be added to infer a source row count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilitySummary {
    statistic: AccessibilityStatistic,
    result: usize,
    domain: usize,
    shape: Vec<usize>,
    group: Option<GroupKey>,
}

impl AccessibilitySummary {
    /// The actual statistic behind this result domain.
    pub fn statistic(&self) -> AccessibilityStatistic {
        self.statistic
    }
    /// Zero-based entry in the original figure's `RenderWithResults::results()`.
    pub fn result(&self) -> usize {
        self.result
    }
    /// Zero-based position in this result's `domains()`.
    pub fn domain(&self) -> usize {
        self.domain
    }
    /// Actual dimensions in members of this domain.
    pub fn shape(&self) -> &[usize] {
        &self.shape
    }
    /// Original group key when the domain represents a single group.
    pub fn group(&self) -> Option<&GroupKey> {
        self.group.as_ref()
    }
}

impl Tree {
    pub(super) fn attach_summaries(&mut self, plan: &Plan) -> Result<()> {
        use AccessibilityStatistic as S;
        use ScientificResult as R;
        if plan.results.is_empty() {
            return Ok(());
        }
        let mut index = HashMap::new();
        // A placed figure has its own frozen result ordinals and panel paths.
        // Index only this figure's native owners, excluding placed subtrees.
        let mut pending = vec![0_usize];
        while let Some(id) = pending.pop() {
            crate::operation::check()?;
            let node = &self.nodes[id];
            match node.role {
                Role::Figure if id != 0 => continue,
                Role::Series | Role::Overlay => {
                    if let Some(slot) = node
                        .layer
                        .or((node.role == Role::Series).then_some(LayerSlot::Primary))
                    {
                        index.insert((node.panel.clone(), slot), id);
                    }
                }
                _ => {}
            }
            pending.extend(&node.children);
        }
        for (result, entry) in plan.results.iter().enumerate() {
            crate::operation::check()?;
            let (statistic, domains) = match entry.value() {
                R::Histogram(v) => (S::Histogram(v.bin_stat()), v.domains()),
                R::Density(v) => (S::Density, v.domains()),
                R::Ecdf(v) => (S::Ecdf(v.stat(), v.tail()), v.domains()),
                R::Horizon(v) => (S::Horizon, v.domains()),
                R::StageFunnel(v) => (S::StageFunnel, v.domains()),
                R::Waffle(v) => (S::Waffle, v.domains()),
                // Scalar or path results have no indexed result domains to summarize.
                R::Indicator(_) | R::PartialDependence(_) => continue,
                R::Stackplot(v) => (S::Stackplot, v.domains()),
                R::ProbabilityPlot(v) => (S::ProbabilityPlot, v.domains()),
                R::DataEllipse(v) => (S::Stat, v.domains()),
                R::CovarianceEllipse(v) => (S::Stat, v.domains()),
                R::Fit(v) => (S::Fit, v.domains()),
                R::Stat(v) => (S::Stat, v.domains()),
                R::Box(v) => (S::Box, v.domains()),
                R::LetterValues(v) => (S::LetterValues, v.domains()),
                R::Profiles(v) => (S::Profiles, v.domains()),
                R::Raincloud(v) => (S::Raincloud, v.domains()),
                R::Sample(v) => (S::Sample, v.domains()),
                R::Dotplot(v) => (S::Dotplot, v.domains()),
                R::QuantileDots(v) => (S::QuantileDots, v.domains()),
                R::Euler(_) => (S::Euler, &[][..]),
                R::Upset(_) => (S::Upset, &[][..]),
                R::Calendar(_) => (S::Calendar, &[][..]),
            };
            for layer in entry.layers() {
                let Some(slot) = layer.layer_slot() else {
                    continue;
                };
                let Some(&id) = index.get(&(entry.panel().clone(), slot)) else {
                    continue;
                };
                let summaries = &mut self.nodes[id].summaries;
                crate::data::source::reserve_source(summaries, domains.len())?;
                for (domain, info) in domains.iter().enumerate() {
                    summaries.push(AccessibilitySummary {
                        statistic,
                        result,
                        domain,
                        group: info
                            .reference()
                            .group_key()
                            .or_else(|| entry.group())
                            .cloned(),
                        shape: info.shape().to_vec(),
                    });
                }
            }
        }
        Ok(())
    }
}
