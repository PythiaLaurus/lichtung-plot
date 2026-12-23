//! Authored scientific coordinates with their own alignment domain.

use super::AxisValues;
use crate::{Error, NumericValues, Result};

/// Coordinates supplied by the caller for evaluating a statistical model.
/// Automatically generated samples are available only in the fitted result.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationGrid(Coordinates);

#[derive(Clone, Debug, PartialEq)]
enum Coordinates {
    /// A single evaluation axis.
    Points(AxisValues),
    /// Independent axes of a Cartesian product grid.
    Rect(AxisValues, AxisValues),
    /// Coordinate pairs in one point domain.
    Paired(AxisValues, AxisValues),
}

impl EvaluationGrid {
    /// Supply the original points along one axis.
    #[must_use]
    pub fn points(x: impl Into<AxisValues>) -> Self {
        Self(Coordinates::Points(x.into()))
    }
    /// Supply the axes of a rectangular grid.
    #[must_use]
    pub fn rect(x: impl Into<AxisValues>, y: impl Into<AxisValues>) -> Self {
        Self(Coordinates::Rect(x.into(), y.into()))
    }
    /// Supply aligned point pairs.
    pub fn paired(x: impl Into<AxisValues>, y: impl Into<AxisValues>) -> Result<Self> {
        let (x, y) = (x.into(), y.into());
        if x.len() != y.len() {
            return Err(Error::Data(
                "paired evaluation coordinates require equal lengths".into(),
            ));
        }
        Ok(Self(Coordinates::Paired(x, y)))
    }
    /// Original points, if this is a single axis.
    #[must_use]
    pub fn get_points(&self) -> Option<&AxisValues> {
        if let Coordinates::Points(x) = &self.0 {
            Some(x)
        } else {
            None
        }
    }
    /// Original coordinate axes of a rectangular grid.
    #[must_use]
    pub fn get_rect(&self) -> Option<(&AxisValues, &AxisValues)> {
        if let Coordinates::Rect(x, y) = &self.0 {
            Some((x, y))
        } else {
            None
        }
    }
    /// Original aligned point pairs.
    #[must_use]
    pub fn get_paired(&self) -> Option<(&AxisValues, &AxisValues)> {
        if let Coordinates::Paired(x, y) = &self.0 {
            Some((x, y))
        } else {
            None
        }
    }

    pub(crate) fn density_points(&self) -> Result<&NumericValues> {
        self.get_points()
            .and_then(AxisValues::get_numeric)
            .ok_or_else(|| Error::Data("density grid requires one numeric axis".into()))
    }

    pub(crate) fn validate_density(&self) -> Result<()> {
        let points = self.density_points()?;
        if points.len() < 2 {
            return Err(Error::Data(
                "density grid requires at least two points".into(),
            ));
        }
        let mut previous = f64::NEG_INFINITY;
        for i in 0..points.len() {
            crate::operation::check()?;
            let current = points
                .get(i)
                .flatten()
                .filter(|x| x.is_finite() && *x > previous)
                .ok_or_else(|| {
                    Error::Data(
                        format!("density grid must be finite and strictly increasing at point {i}")
                            .into(),
                    )
                })?;
            previous = current;
        }
        Ok(())
    }
}

impl From<NumericValues> for EvaluationGrid {
    fn from(points: NumericValues) -> Self {
        Self::points(points)
    }
}
