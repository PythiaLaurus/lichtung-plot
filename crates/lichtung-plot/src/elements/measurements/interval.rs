//! An interval is defined by two readings. Its width can be scaled on its
//! own only for affine changes of coordinates.
use super::{
    convert::{map, Mapping, Plan},
    AuthoredLayer, AxisValues, Frame, Kind, Space, Unit,
};
use crate::{units::Converter, Error, Result};

impl Plan<'_> {
    pub(super) fn check_bound_curves(&self, layer: &AuthoredLayer, tf: Frame) -> Result<()> {
        use crate::elements::LineSpace;
        let Some([x0, y0, x1, y1]) = layer.endpoint_columns() else {
            return Ok(());
        };
        if self.training.is_some() || !crate::elements::ops::authored_declarations(&layer.elements)
            .any(|el| matches!(&el.kind, Kind::Curve{x0:None,shape,..} if shape.get_space()==LineSpace::Data)) {
            return Ok(());
        }
        let mapping = |x: &AxisValues, y: &AxisValues| {
            let cols = [x, y];
            let from = [0, 1].map(|i| {
                cols[i]
                    .as_numeric()
                    .and_then(crate::NumericValues::get_unit)
                    .or(self.sources[i])
                    .cloned()
            });
            self.mapping(tf, &from, false)
        };
        check_curve([&mapping(x0, y0)?, &mapping(x1, y1)?])
    }

    pub(super) fn arc_columns(&self, layer: &mut AuthoredLayer, tf: Frame) -> Result<()> {
        use crate::elements::AngleUnit;
        let Some(radius) = &mut layer.arc_radius else {
            return Ok(());
        };
        let units = [0, 1].map(|i| radius.get_unit().or(self.sources[i]).cloned());
        let diff = self.mapping(tf, &units, true)?;
        if self.training.is_none() {
            super::convert::ensure_radius(&diff)?;
            // An angle is relative to the arc's own convention, independent
            // of display units and equivalencies on its two center axes.
            for angle in [&mut layer.arc_start, &mut layer.arc_end]
                .into_iter()
                .flatten()
            {
                if angle.get_unit().is_some() || angle.variable_units().is_some() {
                    let target = Unit::parse(match layer.arc_unit {
                        AngleUnit::Radian => "rad",
                        AngleUnit::Degree => "deg",
                    })?;
                    *angle =
                        angle.convert_in(angle.get_unit().unwrap_or(&target), &target, None)?;
                }
            }
        }
        let side = self.training.unwrap_or(0);
        if let Some(c) = &diff[side] {
            *radius = radius.convert_in(c.source(), c.target(), self.relations[side])?;
        }
        Ok(())
    }

    pub(super) fn extent(
        &self,
        side: usize,
        space: Space,
        position: Option<&Converter>,
        unit: Option<&Unit>,
        origin: &mut f64,
        width: &mut f64,
    ) -> Result<()> {
        if let (Space::Data, Some(from), Some(to)) = (space, unit, self.targets[side]) {
            let relation = self.relations[side];
            // A temperature interval may have an explicit delta unit, which
            // is not a point unit. Only the affine branch needs that case.
            if from.is_compatible(to) || !from.difference()?.is_compatible(&to.difference()?) {
                let c = from.converter_in(to, relation)?;
                if !c.is_affine() {
                    let start = position
                        .map_or(to, Converter::source)
                        .converter_in(from, relation)?
                        .convert(*origin)?;
                    let end = start + *width;
                    if *width > 0. && end <= start {
                        return Err(Error::Data(
                            "rectangle endpoints collapse in the source unit".into(),
                        ));
                    }
                    let (lo, hi) = c.convert_interval((start, end))?;
                    *origin = lo;
                    *width = hi - lo;
                    if !width.is_finite() {
                        return Err(Error::Data("converted rectangle span overflows".into()));
                    }
                    return Ok(());
                }
            }
        }
        *origin = map(position, *origin)?;
        let span = self.converter(side, space, unit, true)?;
        if *width != 0. {
            *width = map(span.as_ref(), *width)?;
        }
        Ok(())
    }

    pub(super) fn ribbon_reversed(&self, layer: &AuthoredLayer, space: Space) -> Result<bool> {
        let Some(target) = self.targets[1].filter(|_| space == Space::Data) else {
            return Ok(false);
        };
        let mut direction = None;
        for values in [&layer.lower, &layer.upper].into_iter().flatten() {
            let mut check = |from: Option<&Unit>| -> Result<()> {
                let Some(from) = from.or(self.sources[1]) else {
                    return Err(Error::Data("ribbon has no source unit".into()));
                };
                let reversed = from
                    .converter_in(target, self.relations[1])?
                    .is_decreasing();
                if direction
                    .replace(reversed)
                    .is_some_and(|previous| previous != reversed)
                {
                    return Err(Error::Data(
                        "ribbon endpoints have different physical orientations".into(),
                    ));
                }
                Ok(())
            };
            if let Some(fields) = values.variable_units() {
                for field in fields.columns() {
                    check(field.get_unit())?;
                }
            } else {
                check(values.get_unit())?;
            }
        }
        Ok(direction.unwrap_or(false))
    }
}

// A data-space curve computes controls from the chord and its normal.
// Reconstructing those controls after unequal scaling would change the curve.
pub(super) fn check_curve(ends: [&Mapping; 2]) -> Result<()> {
    let mut scale = None;
    for conversion in ends.into_iter().flatten() {
        let factor = match conversion {
            Some(c) if c.is_affine() => c.derivative(1.)?,
            None => 1.,
            _ => return Err(Error::Data("data curve requires affine conversion".into())),
        };
        if scale
            .replace(factor.to_bits())
            .is_some_and(|f| f != factor.to_bits())
        {
            return Err(Error::Data("data curve requires uniform scaling".into()));
        }
    }
    Ok(())
}
