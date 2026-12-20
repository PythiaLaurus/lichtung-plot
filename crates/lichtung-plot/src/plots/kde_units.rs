//! Physical representation of a native Matrix or Marginal KDE. The kernel
//! is evaluated in the source space, including for affine temperature axes.
use crate::{
    units::{Converter, Unit},
    Error, Result,
};

#[derive(Debug, Default)]
pub(super) struct KdeUnits {
    pub(super) position: Option<Unit>,
    pub(super) density: Option<Unit>,
    transform: Option<Transform>,
}

#[derive(Debug)]
struct Transform {
    position: Converter,
    bandwidth: Option<Converter>,
    density: Option<Converter>,
}

impl KdeUnits {
    pub(super) fn new(source: Option<&Unit>, target: Option<&Unit>, kde: bool) -> Result<Self> {
        let (Some(source), Some(target)) = (source, target) else {
            return Ok(Self::default());
        };
        let width = kde.then(|| target.difference()).transpose()?;
        let density = width.as_ref().map(|u| u.pow(-1)).transpose()?;
        let transform = if source.same_representation(target) {
            None
        } else {
            let position = source.converter_to(target)?;
            if !position.is_affine() || position.is_decreasing() {
                return Err(Error::Data(
                    "a shared Scott bandwidth requires an increasing affine unit conversion".into(),
                ));
            }
            let original = source.difference()?;
            Some(Transform {
                position,
                bandwidth: width
                    .as_ref()
                    .map(|u| original.converter_to(u))
                    .transpose()?,
                density: density
                    .as_ref()
                    .map(|u| original.pow(-1)?.converter_to(u))
                    .transpose()?,
            })
        };
        Ok(Self {
            position: Some(target.clone()),
            density,
            transform,
        })
    }

    pub(super) fn display_range(&self, range: (f64, f64)) -> Result<(f64, f64)> {
        self.transform
            .as_ref()
            .map_or(Ok(range), |t| t.position.convert_interval(range))
    }

    pub(super) fn source_range(&self, range: (f64, f64)) -> Result<(f64, f64)> {
        self.transform
            .as_ref()
            .map_or(Ok(range), |t| t.position.inverse()?.convert_interval(range))
    }

    pub(super) fn samples(&self, values: &mut [f64], bandwidth: &mut Option<f64>) -> Result<()> {
        if let Some(t) = &self.transform {
            convert(&t.position, values)?;
            if let Some(width) = bandwidth {
                *width = t.bandwidth.as_ref().expect("active KDE").convert(*width)?;
            }
        }
        Ok(())
    }

    pub(super) fn curve<'a>(
        &self,
        grid: &mut [f64],
        densities: impl Iterator<Item = &'a mut Vec<f64>>,
    ) -> Result<()> {
        if let Some(t) = &self.transform {
            convert(&t.position, grid)?;
            if grid.windows(2).any(|w| w[0] >= w[1]) {
                return Err(Error::Data(
                    "KDE grid collapses in the requested unit".into(),
                ));
            }
            for values in densities {
                convert(t.density.as_ref().expect("active KDE"), values)?;
            }
        }
        Ok(())
    }
}

fn convert(converter: &Converter, values: &mut [f64]) -> Result<()> {
    for (i, value) in values.iter_mut().enumerate() {
        crate::operation::check()?;
        *value = converter
            .convert(*value)
            .map_err(|e| e.with_prefix(&format!("coordinate {i}")))?;
    }
    Ok(())
}
