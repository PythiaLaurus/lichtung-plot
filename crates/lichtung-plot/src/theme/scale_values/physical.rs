//! The reference is captured on attachment and travels with the style.
//! On a prepared copy, exact settings are expressed in the trained domain.
use super::{
    invalid, ColorDomain, ContinuousColorScale, ContinuousSelection, Normalization, Result,
};
use crate::units::{Equivalency, IntoUnit, Unit};

impl ContinuousColorScale {
    /// Give all physical parameters of this scale an explicit reference.
    /// The period and transition widths use the corresponding difference unit.
    pub fn reference_unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        if !self.has_physical_parameters() {
            return Err(invalid("this color scale has no physical parameters"));
        }
        let unit = unit.into_unit()?;
        if self
            .get_domain()
            .and_then(ColorDomain::get_unit)
            .is_some_and(|domain| !domain.same_representation(&unit))
        {
            return Err(invalid(
                "color domain quantities conflict with the scale reference",
            ));
        }
        self.reference_relation = None;
        self.reference = Some(unit);
        Ok(self)
    }

    /// Measurement used to interpret exact domain, center and normalization.
    #[must_use]
    pub const fn get_reference_unit(&self) -> Option<&Unit> {
        self.reference.as_ref()
    }

    pub(crate) fn has_physical_parameters(&self) -> bool {
        self.get_tick_positions().is_some()
            || self.get_color_range().lower.is_some()
            || self.get_color_range().upper.is_some()
            || self.get_center().is_some()
            || !matches!(
                self.normalization,
                Normalization::Linear | Normalization::Power { .. }
            )
    }

    pub(crate) fn capture_reference(&mut self, reference: Unit) {
        if self.has_physical_parameters() {
            self.reference.get_or_insert(reference);
        }
    }

    pub(crate) fn convert_physical(
        &mut self,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        let relation = self.reference_relation.take().or(relation);
        let from = self.reference.take();
        let from = from.as_ref().unwrap_or(source);
        if from.same_representation(target) {
            return Ok(());
        }
        let convert = from.converter_in(target, relation)?;
        if let Some(values) = self.get_tick_positions() {
            let mut positions =
                crate::data::source::collect_source(values.iter().map(|&v| convert.convert(v)))?;
            if positions.first() > positions.last() {
                positions.reverse();
            }
            self.ticks = Some(crate::data::source::source_arc(
                super::ColorbarTicks::Positions(positions),
            )?);
        }
        match self.domain.as_mut().map(std::sync::Arc::make_mut) {
            Some(super::DomainPolicy::Trained(range)) => {
                range.lower = range.lower.map(|v| convert.convert(v)).transpose()?;
                range.upper = range.upper.map(|v| convert.convert(v)).transpose()?;
                if convert.is_decreasing() {
                    std::mem::swap(&mut range.lower, &mut range.upper);
                    if let super::ColorRangeRule::Quantiles { lower, upper } = range.rule {
                        range.rule = super::ColorRangeRule::Quantiles {
                            lower: 1. - upper,
                            upper: 1. - lower,
                        };
                    }
                }
            }
            Some(super::DomainPolicy::Exact(domain)) => {
                let (a, b) = convert.convert_interval(domain.as_pair())?;
                *domain = ColorDomain::exact(a, b)?;
            }
            None => {}
        }
        if let ContinuousSelection::Diverging { center, .. } = &mut self.selection {
            *center = convert.convert(*center)?;
        }
        self.normalization = self
            .normalization
            .convert_physical(from, target, relation)?;
        self.validate()
    }
}

impl Normalization {
    pub(crate) fn convert_physical(
        &self,
        from: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<Self> {
        if from.same_representation(target) {
            return Ok(self.clone());
        }
        let convert = from.converter_in(target, relation)?;
        let delta = |v| {
            if !convert.is_affine() {
                return Err(invalid(
                    "a nonlinear scale relation has no constant physical step",
                ));
            }
            from.difference()?
                .converter_in(&target.difference()?, relation)?
                .convert(v)
        };
        if convert.is_decreasing()
            && matches!(
                self,
                Self::ControlPoints { .. } | Self::Binned { .. } | Self::Cyclic { .. }
            )
        {
            return Err(invalid(
                "a decreasing scale relation requires color boundaries authored in the target unit",
            ));
        }
        match self {
            Self::Log { .. } | Self::SymLog { .. } | Self::Asinh { .. }
                if convert.convert(0.)? != 0. =>
            {
                Err(invalid(
                    "cannot move the physical zero of this color normalization",
                ))
            }
            Self::Linear | Self::Power { .. } | Self::Log { .. } => Ok(self.clone()),
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => Self::symlog(delta(*linthresh)?, *linscale, *base),
            Self::Asinh { linear_width } => Self::asinh(delta(*linear_width)?),
            Self::TwoSlope { vcenter } => Self::two_slope(convert.convert(*vcenter)?),
            Self::Cyclic { start, period } => {
                Self::cyclic(convert.convert(*start)?, delta(*period)?)
            }
            Self::ControlPoints { values, positions } => Self::control_points(
                values
                    .iter()
                    .zip(positions.iter())
                    .map(|(&x, &y)| Ok((convert.convert(x)?, y)))
                    .collect::<Result<Vec<_>>>()?,
            ),
            Self::Binned {
                boundaries,
                right_closed,
            } => Self::binned(
                boundaries
                    .iter()
                    .map(|&v| convert.convert(v))
                    .collect::<Result<Vec<_>>>()?,
                *right_closed,
            ),
            Self::Function(_) => Err(invalid(
                "cannot change the input unit of a custom color normalization",
            )),
        }
    }
}
