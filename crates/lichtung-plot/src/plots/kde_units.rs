//! Transform a regional KDE only after evaluating it on its source grid.
use crate::{
    data::SourceMembers,
    units::{Converter, Equivalency, Unit},
    Error, Result,
};

#[derive(Debug, Default)]
pub(super) struct KdeUnits {
    pub(super) measure: Option<super::distribution_units::Measure>,
    transform: Option<Converter>,
}

impl KdeUnits {
    pub(super) fn new(
        source: Option<&Unit>,
        target: Option<&Unit>,
        relation: Option<Equivalency>,
        kde: bool,
    ) -> Result<Self> {
        let (Some(source), Some(target)) = (source, target) else {
            return Ok(Self::default());
        };
        let transform = (!source.same_representation(target))
            .then(|| source.converter_in(target, relation))
            .transpose()?;
        let measure = if kde {
            let position = match &transform {
                Some(t) => t.clone(),
                None => source.converter_to(target)?,
            };
            let width = if position.is_affine() { target } else { source }.interval_unit()?;
            let height = target.interval_unit()?.pow(-1)?;
            // Both numeric fields are already in their final units at readback.
            // Only position has a cross-space map: a nonlinear Jacobian is
            // evaluated at each source node and cannot be a height converter.
            Some(super::distribution_units::Measure {
                position,
                width: width.converter_to(&width)?,
                height: height.converter_to(&height)?,
            })
        } else {
            None
        };
        Ok(Self { measure, transform })
    }

    pub(super) fn density(&self) -> Option<&Unit> {
        self.measure.as_ref().map(|m| m.height.target())
    }

    pub(super) fn display_range(&self, range: (f64, f64)) -> Result<(f64, f64)> {
        self.transform
            .as_ref()
            .map_or(Ok(range), |t| t.convert_interval(range))
    }

    pub(super) fn source_range(&self, range: (f64, f64)) -> Result<(f64, f64)> {
        self.transform
            .as_ref()
            .map_or(Ok(range), |t| t.inverse()?.convert_interval(range))
    }

    pub(super) fn samples(&self, values: &mut [f64], bandwidth: &mut Option<f64>) -> Result<()> {
        if let Some(t) = &self.transform {
            // An affine map has a constant derivative, including for a change
            // of level reference or a linear cross-dimensional equivalency.
            // For a nonlinear map keep Scott's actual source-space width.
            if let Some(width) = bandwidth.as_mut().filter(|_| t.is_affine()) {
                *width = t.propagate_uncertainty(values[0], *width)?;
            }
            convert(t, values)?;
        }
        Ok(())
    }

    pub(super) fn curve<'a>(
        &self,
        grid: &mut [f64],
        densities: impl Iterator<Item = &'a mut Vec<f64>>,
    ) -> Result<()> {
        let Some(t) = &self.transform else {
            return Ok(());
        };
        for values in densities {
            for (i, (&at, value)) in grid.iter().zip(&mut *values).enumerate() {
                crate::operation::check()?;
                *value = t
                    .convert_density(at, *value)
                    .map_err(|e| e.with_prefix(&format!("KDE density at source node {i}")))?;
            }
            if t.is_decreasing() {
                values.reverse();
            }
        }
        convert(t, grid)?;
        if t.is_decreasing() {
            grid.reverse();
        }
        if grid.windows(2).any(|w| w[0] >= w[1]) {
            return Err(Error::Data(
                "KDE grid collapses in the requested unit".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn members(&self, mut members: SourceMembers) -> SourceMembers {
        members.nonlinear_source = self
            .transform
            .as_ref()
            .filter(|t| !t.is_affine())
            .map(|t| t.source().clone());
        members
    }
}

fn convert(converter: &Converter, values: &mut [f64]) -> Result<()> {
    for (i, value) in values.iter_mut().enumerate() {
        *value = converter
            .convert(*value)
            .map_err(|e| e.with_prefix(&format!("coordinate {i}")))?;
    }
    Ok(())
}

impl super::DensityResult {
    // Every node on a regional Gaussian curve has the same source membership.
    fn nonlinear_source(&self) -> Result<Option<&Unit>> {
        if self.get_display_density().is_none() {
            return Ok(None);
        }
        Ok(self
            .fields()
            .get_members(crate::stats::DensityField::X)?
            .first()
            .and_then(Option::as_ref)
            .and_then(|members| members.nonlinear_source.as_ref()))
    }

    /// Coordinate reference for the shared bandwidth of a Matrix diagonal
    /// or Marginal strip. A nonlinear projection keeps the original reference,
    /// including the level convention and reference quantity of a log source.
    pub fn bandwidth_reference(&self) -> Result<Option<&Unit>> {
        if self.get_display_density().is_none() {
            return Ok(None);
        }
        if let Some(source) = self.nonlinear_source()? {
            return Ok(Some(source));
        }
        let crate::data::DataPayload::Numeric(x) =
            self.fields().values(crate::stats::DensityField::X)?
        else {
            return Err(Error::Render("expected numeric density coordinates".into()));
        };
        Ok(x.get_unit())
    }

    /// Common bandwidth in displayed coordinates. Nonlinear projections
    /// have no single display bandwidth; use `bandwidth()` and `bandwidth_unit()`.
    pub fn display_bandwidth(&self) -> Result<Option<f64>> {
        if self.nonlinear_source()?.is_some() {
            return Ok(None);
        }
        Ok(self.bandwidth())
    }
}
