//! A density computed on an authored layer's original measurement.
use super::{Producer, Stat};
use crate::{
    data::{AxisValues, DataRole, DataValueType, EvaluationGrid},
    elements::AuthoredLayer,
    stats::{
        Bandwidth, DensityBoundary, DensityDomain, DensityField as F, DistributionNormalization,
        DistributionScope, Kernel, StatField, StatFieldInfo, SupportNorm,
    },
    units::Unit,
    Result,
};
use std::sync::Arc;

/// Kernel density producer. Its options have the same meanings as on a
/// sample density plot. The input is the layer's numeric x coordinate.
#[derive(Clone, Debug)]
pub struct DensityStat(Stat);

impl std::ops::Deref for DensityStat {
    type Target = Stat;
    fn deref(&self) -> &Stat {
        &self.0
    }
}

impl From<DensityStat> for Stat {
    fn from(value: DensityStat) -> Self {
        value.0
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DensitySpec {
    pub(crate) bandwidth: Bandwidth,
    pub(crate) kernel: Kernel,
    pub(crate) adjust: f64,
    pub(crate) domain: DensityDomain,
    pub(crate) grid: Option<EvaluationGrid>,
    pub(crate) scope: DistributionScope,
    pub(crate) normalization: DistributionNormalization,
}

impl Stat {
    /// Evaluate a density using the layer's original numeric x values and
    /// optional relative weights. Evaluation coordinates form a new domain.
    pub fn density(bandwidth: Bandwidth) -> DensityStat {
        let spec = DensitySpec {
            bandwidth,
            kernel: Kernel::Gaussian,
            adjust: 1.,
            domain: DensityDomain::default(),
            grid: None,
            scope: DistributionScope::Group,
            normalization: DistributionNormalization::WithinGroup,
        };
        DensityStat(Self {
            outputs: spec.outputs(None),
            producer: Producer::Density(Arc::new(spec)),
        })
    }

    /// Inspect or reconfigure this density, if the producer is a density.
    pub fn as_density(&self) -> Option<DensityStat> {
        self.density_spec().map(|_| DensityStat(self.clone()))
    }

    pub(crate) fn density_spec(&self) -> Option<&DensitySpec> {
        if let Producer::Density(spec) = &self.producer {
            Some(spec)
        } else {
            None
        }
    }
}

impl DensityStat {
    fn spec(&self) -> &DensitySpec {
        self.0.density_spec().expect("density declaration")
    }

    fn configure(mut self, change: impl FnOnce(&mut DensitySpec)) -> Self {
        let Producer::Density(spec) = &mut self.0.producer else {
            unreachable!("density declaration")
        };
        change(Arc::make_mut(spec));
        self.0.outputs = spec.outputs(None);
        self
    }

    /// Use an absolute width, a rule or a function of the positive-mass sample.
    #[must_use]
    pub fn bandwidth(self, width: Bandwidth) -> Self {
        self.configure(|s| s.bandwidth = width)
    }
    /// Replace the kernel.
    #[must_use]
    pub fn kernel(self, kernel: Kernel) -> Self {
        self.configure(|s| s.kernel = kernel)
    }
    /// Multiply the chosen bandwidth by a positive factor.
    #[must_use]
    pub fn adjust(self, factor: f64) -> Self {
        self.configure(|s| s.adjust = factor)
    }
    /// Restrict evaluations to this interval in the original unit.
    #[must_use]
    pub fn support(self, lower: f64, upper: f64) -> Self {
        self.configure(|s| s.domain.support = Some((lower, upper)))
    }
    /// Restore automatic support.
    #[must_use]
    pub fn clear_support(self) -> Self {
        self.configure(|s| s.domain.support = None)
    }
    /// Select reflection or truncation at the support limits.
    #[must_use]
    pub fn boundary(self, policy: DensityBoundary) -> Self {
        self.configure(|s| s.domain.boundary = policy)
    }
    /// Choose whether to condition on the finite support.
    #[must_use]
    pub fn support_norm(self, norm: SupportNorm) -> Self {
        self.configure(|s| s.domain.norm = norm)
    }
    /// Also evaluate the cumulative probability and use it as the default y coordinate.
    #[must_use]
    pub fn cumulative(self, enabled: bool) -> Self {
        self.configure(|s| s.domain.cumulative = enabled)
    }
    /// Supply independent evaluation points. They are never filtered by observation masks.
    pub fn grid(self, points: impl Into<EvaluationGrid>) -> Result<Self> {
        let grid = points.into();
        grid.validate_density()?;
        Ok(self.configure(|s| s.grid = Some(grid)))
    }
    /// Return to automatic evaluation coordinates.
    #[must_use]
    pub fn clear_grid(self) -> Self {
        self.configure(|s| s.grid = None)
    }
    /// Select the groups that train common evaluation coordinates.
    #[must_use]
    pub fn grid_scope(self, scope: DistributionScope) -> Self {
        self.configure(|s| s.scope = scope)
    }
    /// Select the denominator independently of the evaluation grid.
    #[must_use]
    pub fn normalization(self, norm: DistributionNormalization) -> Self {
        self.configure(|s| s.normalization = norm)
    }
    /// Bandwidth declaration before fitting.
    pub fn get_bandwidth(&self) -> &Bandwidth {
        &self.spec().bandwidth
    }
    /// Kernel used for the density.
    pub fn get_kernel(&self) -> &Kernel {
        &self.spec().kernel
    }
    /// Multiplicative bandwidth adjustment.
    pub fn get_adjust(&self) -> f64 {
        self.spec().adjust
    }
    /// Authored support, when explicit.
    pub fn get_support(&self) -> Option<(f64, f64)> {
        self.spec().domain.support
    }
    /// Boundary rule.
    pub fn get_boundary(&self) -> DensityBoundary {
        self.spec().domain.boundary
    }
    /// Support normalization rule.
    pub fn get_support_norm(&self) -> SupportNorm {
        self.spec().domain.norm
    }
    /// Whether to include the probability integral.
    pub fn get_cumulative(&self) -> bool {
        self.spec().domain.cumulative
    }
    /// Supplied evaluation positions, if any.
    pub fn get_grid(&self) -> Option<&EvaluationGrid> {
        self.spec().grid.as_ref()
    }
    /// Population sharing the grid.
    pub fn get_grid_scope(&self) -> &DistributionScope {
        &self.spec().scope
    }
    /// Population sharing a denominator.
    pub fn get_normalization(&self) -> &DistributionNormalization {
        &self.spec().normalization
    }
}

impl DensitySpec {
    pub(super) fn local(&self) -> bool {
        self.bandwidth.custom() || matches!(self.kernel, Kernel::Function(_))
    }

    pub(super) fn coordinate(&self, role: DataRole) -> Option<StatField> {
        match role {
            DataRole::X => Some(F::X.into()),
            DataRole::Y if self.domain.cumulative => Some(F::Cumulative.into()),
            DataRole::Y => Some(F::Density.into()),
            _ => None,
        }
    }

    pub(super) fn outputs(&self, layer: Option<&AuthoredLayer>) -> Arc<[StatFieldInfo<()>]> {
        let unit = layer.and_then(|l| l.x.as_ref()?.as_numeric()?.get_unit());
        let inverse = unit.and_then(|u| u.difference().and_then(|du| du.pow(-1)).ok());
        let mut fields = vec![
            StatFieldInfo::builtin(F::X.into(), DataValueType::Numeric, unit),
            StatFieldInfo::builtin(F::Density.into(), DataValueType::Numeric, inverse.as_ref()),
        ];
        if self.domain.cumulative {
            fields.push(StatFieldInfo::builtin(
                F::Cumulative.into(),
                DataValueType::Numeric,
                Unit::parse("1").ok().as_ref(),
            ));
        }
        if let Some(layer) = layer {
            for (source, field) in [(&layer.group, F::Group), (&layer.hue, F::Hue)] {
                if let Some(v) = source {
                    fields.push(crate::stats::axis::declaration(
                        field.into(),
                        Some(&AxisValues::Category(v.clone())),
                    ));
                }
            }
        }
        for field in &mut fields {
            field.density_node();
        }
        fields.into()
    }
}
