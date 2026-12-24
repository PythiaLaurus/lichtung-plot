//! Histogram statistics on an authored layer's original x observations.
use super::{Producer, Stat};
use crate::{
    data::{AxisValues, DataRole, DataValueType as T},
    elements::AuthoredLayer,
    stats::{
        BinClosure, BinField as F, BinMeasure, BinSpace, Cumulative, DistributionNormalization,
        DistributionScope, HistogramBins, StatField, StatFieldInfo,
    },
};
use std::sync::Arc;

/// A reusable binning rule with independent edge and mass populations.
#[derive(Clone, Debug)]
pub struct BinStat(Stat);

impl std::ops::Deref for BinStat {
    type Target = Stat;
    fn deref(&self) -> &Stat {
        &self.0
    }
}
impl From<BinStat> for Stat {
    fn from(value: BinStat) -> Self {
        value.0
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BinSpec {
    pub(crate) bins: HistogramBins,
    pub(crate) space: BinSpace,
    pub(crate) measure: BinMeasure,
    pub(crate) closure: BinClosure,
    pub(crate) cumulative: Cumulative,
    pub(crate) scope: DistributionScope,
    pub(crate) normalization: DistributionNormalization,
}

impl Stat {
    /// Bin original x observations. The default coordinates are the bin center
    /// and mass (record count without weights), accumulated when requested.
    pub fn bin(bins: impl Into<HistogramBins>) -> BinStat {
        let spec = BinSpec {
            bins: bins.into(),
            space: BinSpace::Data,
            measure: BinMeasure::Data,
            closure: BinClosure::Left,
            cumulative: Cumulative::Off,
            scope: DistributionScope::Panel,
            normalization: DistributionNormalization::WithinGroup,
        };
        BinStat(Self {
            outputs: spec.outputs(None),
            producer: Producer::Bin(Arc::new(spec)),
        })
    }

    /// Inspect or reconfigure the binning declaration, when present.
    pub fn as_bin(&self) -> Option<BinStat> {
        self.bin_spec().map(|_| BinStat(self.clone()))
    }

    pub(crate) fn bin_spec(&self) -> Option<&BinSpec> {
        if let Producer::Bin(spec) = &self.producer {
            Some(spec)
        } else {
            None
        }
    }
}

impl BinStat {
    fn spec(&self) -> &BinSpec {
        self.0.bin_spec().expect("bin declaration")
    }
    fn configure(mut self, change: impl FnOnce(&mut BinSpec)) -> Self {
        let Producer::Bin(spec) = &mut self.0.producer else {
            unreachable!("bin declaration")
        };
        change(Arc::make_mut(spec));
        self.0.outputs = spec.outputs(None);
        self
    }
    /// Replace the edge selection rule.
    #[must_use]
    pub fn bins(self, bins: impl Into<HistogramBins>) -> Self {
        self.configure(|s| s.bins = bins.into())
    }
    /// Coordinate in which to estimate the edges.
    #[must_use]
    pub fn bin_space(self, space: BinSpace) -> Self {
        self.configure(|s| s.space = space)
    }
    /// Width measure of density and frequency.
    #[must_use]
    pub fn bin_measure(self, measure: BinMeasure) -> Self {
        self.configure(|s| s.measure = measure)
    }
    /// Select the owner of observations exactly on an interior edge.
    #[must_use]
    pub fn bin_closure(self, closure: BinClosure) -> Self {
        self.configure(|s| s.closure = closure)
    }
    /// Include this bin in a forward or reverse scan, retaining the local fields.
    #[must_use]
    pub fn cumulative(self, direction: Cumulative) -> Self {
        self.configure(|s| s.cumulative = direction)
    }
    /// Population sharing the same edges.
    #[must_use]
    pub fn bin_scope(self, scope: DistributionScope) -> Self {
        self.configure(|s| s.scope = scope)
    }
    /// Population sharing the same normalization denominator.
    #[must_use]
    pub fn normalization(self, norm: DistributionNormalization) -> Self {
        self.configure(|s| s.normalization = norm)
    }
    /// Declared bin selection rule.
    pub fn get_bins(&self) -> &HistogramBins {
        &self.spec().bins
    }
    /// Statistical coordinate.
    pub fn get_bin_space(&self) -> BinSpace {
        self.spec().space
    }
    /// Measure of rate fields.
    pub fn get_bin_measure(&self) -> BinMeasure {
        self.spec().measure
    }
    /// Closed endpoint of interior bins.
    pub fn get_bin_closure(&self) -> BinClosure {
        self.spec().closure
    }
    /// Direction of accumulation.
    pub fn get_cumulative(&self) -> Cumulative {
        self.spec().cumulative
    }
    /// Edge sharing rule.
    pub fn get_bin_scope(&self) -> &DistributionScope {
        &self.spec().scope
    }
    /// Probability denominator rule.
    pub fn get_normalization(&self) -> &DistributionNormalization {
        &self.spec().normalization
    }
}

impl BinSpec {
    pub(super) fn coordinate(&self, role: DataRole) -> Option<StatField> {
        match role {
            DataRole::X => Some(F::Center.into()),
            DataRole::Y if self.cumulative != Cumulative::Off => Some(F::CumulativeMass.into()),
            DataRole::Y => Some(F::Mass.into()),
            _ => None,
        }
    }
    pub(super) fn outputs(&self, layer: Option<&AuthoredLayer>) -> Arc<[StatFieldInfo<()>]> {
        let position = layer.and_then(|l| l.x.as_ref()?.as_numeric()?.get_unit());
        let weights = layer.and_then(|l| l.weights.as_ref()?.get_numeric());
        let mass = crate::plots::histogram::BinUnits::sample_mass(position, weights, self.measure)
            .ok()
            .flatten();
        let units = crate::plots::histogram::BinUnits {
            position,
            mass: mass.as_ref(),
            measure: self.measure,
            log: matches!(self.space, BinSpace::Log10 { .. }),
        };
        let mut fields = Vec::new();
        for field in [
            F::Lower,
            F::Upper,
            F::Center,
            F::Width,
            F::Probability,
            F::Percent,
            F::Frequency,
            F::Density,
            F::Count,
            F::Mass,
            F::CumulativeMass,
            F::CumulativeProbability,
            F::CumulativePercent,
        ] {
            if self.cumulative == Cumulative::Off
                && matches!(
                    field,
                    F::CumulativeMass | F::CumulativeProbability | F::CumulativePercent
                )
            {
                continue;
            }
            let integer = field == F::Count
                || (weights.is_none() && matches!(field, F::Mass | F::CumulativeMass));
            let unit = if !integer && matches!(field, F::Mass | F::CumulativeMass) {
                mass.clone()
            } else {
                units.field(field).ok().flatten()
            };
            fields.push(StatFieldInfo::builtin(
                field.into(),
                if integer { T::Integer } else { T::Numeric },
                unit.as_ref(),
            ));
        }
        if let Some(layer) = layer {
            for (column, field) in [(&layer.group, F::Group), (&layer.hue, F::Hue)] {
                if let Some(column) = column {
                    fields.push(crate::stats::axis::declaration(
                        field.into(),
                        Some(&AxisValues::Category(column.clone())),
                    ));
                }
            }
        }
        for field in &mut fields {
            field.bin_cell();
        }
        fields.into()
    }
}
