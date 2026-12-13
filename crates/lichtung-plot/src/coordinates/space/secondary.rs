//! Effective axis of one authored panel. Point projection and continuous
//! guides share the same axis selection, window and break decomposition.

use crate::coordinates::{
    scale::PiecewiseBreakMap, AxisInterval, AxisRef, AxisScale, UnitTransform,
};
use crate::layout::Projection;
use crate::Result;
use std::rc::Rc;

pub(crate) type Resolver<'a> = &'a dyn Fn(&AxisRef, bool) -> Result<Rc<SecondaryProjection>>;

pub(crate) enum SecondaryProjection {
    Independent {
        range: (f64, f64),
        scale: AxisScale,
        reversed: bool,
        breaks: Vec<AxisInterval>,
        map: Option<PiecewiseBreakMap>,
    },
    Converted {
        transform: UnitTransform,
        perpendicular: f64,
    },
}

impl SecondaryProjection {
    pub(super) fn project(&self, projection: &Projection, value: f64, horiz: bool) -> Option<f64> {
        match self {
            Self::Converted {
                transform,
                perpendicular,
            } => {
                let primary = transform.inverse(value).ok()?;
                Some(if horiz {
                    projection.project(primary, *perpendicular).0
                } else {
                    projection.project(*perpendicular, primary).1
                })
            }
            Self::Independent {
                range,
                scale,
                reversed,
                breaks,
                map,
            } => {
                if breaks.iter().any(|b| b.contains_open(value)) {
                    return None;
                }
                let s = scale.forward(value).ok()?;
                let mut frac = if let Some(map) = map {
                    map.project_scaled(s)?
                } else {
                    let s0 = scale.forward(range.0).ok()?;
                    let span = scale.forward(range.1).ok()? - s0;
                    if span == 0. || !span.is_finite() {
                        return None;
                    }
                    (s - s0) / span
                };
                if *reversed {
                    frac = 1. - frac;
                }
                let (x0, x1, y0, y1) = projection.pixel_box();
                let (lo, hi) = if horiz { (x0, x1) } else { (y0, y1) };
                Some(lo + frac * (hi - lo))
            }
        }
    }
}
