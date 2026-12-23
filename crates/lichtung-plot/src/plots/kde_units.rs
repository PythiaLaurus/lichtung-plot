//! Transform a regional KDE only after evaluating it on its source grid.
use crate::{
    stats::HistogramStat,
    units::{Converter, Equivalency, Unit},
    Result,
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
            Some(super::distribution_units::Measure::for_position(
                position,
                relation,
                HistogramStat::Density,
                None,
                None,
            )?)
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
            if let (Some(width), Some(measure)) = (bandwidth, &self.measure) {
                *width = measure.bandwidth.convert(*width)?;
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
        if let (Some(_), Some(measure)) = (&self.transform, &self.measure) {
            for values in densities {
                measure.densities(grid, values)?;
            }
            measure.grid(grid)?;
        }
        Ok(())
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
