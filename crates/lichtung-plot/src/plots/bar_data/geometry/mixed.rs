//! On a nonlinear axis the projected length of a source difference depends
//! on its starting point. A width and a gap in different spaces must be
//! advanced in turn, at the actual edges of each bar.

use super::{
    error, BarAlign, CategoryMapping, PreparedBars, ResolvedGap, ResolvedWidth, Result, SlotAffine,
    SlotBarGeometry,
};

#[derive(Clone, Copy)]
enum Length {
    Data(f64),
    Slot(f64),
}

struct Step {
    index: usize,
    width: Length,
    padding: Length,
}

struct Track<'a> {
    axis: &'a CategoryMapping<'a>,
    inverse: Option<crate::units::Converter>,
    category: usize,
    direction: f64,
}

impl Track<'_> {
    fn advance(&self, edge: f64, amount: Length, factor: f64) -> Result<f64> {
        match amount {
            Length::Slot(length) => Ok((self.direction * factor).mul_add(length, edge)),
            Length::Data(length) => {
                let value = self.axis.slots.place(edge, Some(self.category))?;
                let raw = self
                    .inverse
                    .as_ref()
                    .map_or(Ok(value), |c| c.convert(value))?;
                self.axis.at(self.category, factor.mul_add(length, raw))
            }
        }
    }

    fn trace(
        &self,
        start: f64,
        steps: &[Step],
        mut record: impl FnMut(&Step, f64, f64) -> Result<()>,
    ) -> Result<f64> {
        let mut edge = start;
        for (i, step) in steps.iter().enumerate() {
            crate::operation::check()?;
            if i > 0 {
                edge = self.advance(edge, step.padding, 0.5)?;
            }
            let end = self.advance(edge, step.width, 1.)?;
            record(step, edge, end)?;
            edge = if i + 1 < steps.len() {
                self.advance(end, step.padding, 0.5)?
            } else {
                end
            };
        }
        Ok(edge)
    }

    fn origin(&self, center: f64, steps: &[Step]) -> Result<f64> {
        // Advancing a fixed sequence of positive differences is monotone.
        // Starting at the center bounds the distance to the centered start.
        let end = |x| self.trace(x, steps, |_, _, _| Ok(()));
        let mut outer = center - (end(center)? - center);
        let mut inner = center;
        for _ in 0..64 {
            let mid = f64::midpoint(outer, inner);
            if mid.to_bits() == inner.to_bits() || mid.to_bits() == outer.to_bits() {
                break;
            }
            let offset = f64::midpoint(mid, end(mid)?) - center;
            if offset == 0. {
                return Ok(mid);
            }
            if offset * self.direction > 0. {
                inner = mid;
            } else {
                outer = mid;
            }
        }
        Ok(inner)
    }
}

impl super::Axis<'_> {
    pub(super) fn pack_mixed(
        &self,
        prepared: &PreparedBars,
        group: &[usize],
        geometries: &mut [Option<SlotBarGeometry>],
    ) -> Result<bool> {
        let first = &prepared.bars[group[0]];
        let Some(axis) = self.mapping.as_ref() else {
            return Ok(false);
        };
        if !(matches!(first.width, Some(ResolvedWidth::Data(_)))
            || matches!(first.gap, Some(ResolvedGap::Data(_))))
            || (axis.slots.scale().is_linear()
                && axis
                    .converter
                    .as_ref()
                    .is_none_or(crate::units::Converter::is_affine))
        {
            return Ok(false);
        }
        let scale = self.pitch(first);
        if scale.is_none()
            && (matches!(first.width, Some(ResolvedWidth::Px(_)))
                || matches!(first.gap, Some(ResolvedGap::Px(_))))
        {
            // The intrinsic pass retains affine CSS terms until layout assigns a pitch.
            return Ok(false);
        }
        let length = |value: SlotAffine| {
            value
                .evaluate(scale.unwrap_or(1.), "mixed spacing", "group")
                .map(Length::Slot)
        };
        let steps = crate::data::source::collect_source(group.iter().map(|&index| {
            let bar = &prepared.bars[index];
            let g = geometries[index].expect("occupied bar");
            let width = match bar.width {
                Some(ResolvedWidth::Data(w)) => Length::Data(w),
                _ => length(g.width)?,
            };
            let padding = match bar.gap {
                Some(ResolvedGap::Data(d)) => Length::Data(d),
                _ => length(g.gap.expect("packed gap"))?,
            };
            Ok(Step {
                index,
                width,
                padding,
            })
        }))?;
        let track = Track {
            axis,
            category: first.category_index,
            inverse: axis
                .converter
                .as_ref()
                .map(crate::units::Converter::inverse)
                .transpose()?,
            direction: if axis
                .converter
                .as_ref()
                .is_some_and(crate::units::Converter::is_decreasing)
            {
                -1.
            } else {
                1.
            },
        };
        let center = geometries[group[0]].expect("occupied bar").reference_anchor;
        let origin = track.origin(center, &steps)?;
        track.trace(origin, &steps, |step, start, end| {
            let g = geometries[step.index].as_mut().expect("occupied bar");
            let width = (end - start).abs();
            if !width.is_finite() || width <= 0. {
                return Err(error(
                    "mixed bar spacing collapsed a body on the category axis",
                ));
            }
            g.left = SlotAffine::fixed(start.min(end));
            g.right = SlotAffine::fixed(start.max(end));
            g.width = SlotAffine::fixed(width);
            g.center = SlotAffine::fixed(track.advance(start, step.width, 0.5)?);
            g.anchor = match self.align {
                BarAlign::Center => g.center,
                BarAlign::Start => SlotAffine::fixed(start),
                BarAlign::End => SlotAffine::fixed(end),
            };
            Ok(())
        })?;
        Ok(true)
    }
}
