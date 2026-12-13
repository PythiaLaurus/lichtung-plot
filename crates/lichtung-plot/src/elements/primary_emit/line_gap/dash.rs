//! Walk the uncut dash clock of a single scientific polyline. A gap
//! changes neither the next width added nor the origin at a vertex.
use super::{Pen, Site};
use crate::elements::path::fmt_coord;
use crate::render::vector::{check_dash_capacity, dash_demand, parse_svg_dasharray};
use crate::{Error, Result};
use std::ops::Range;

fn precision() -> Error {
    Error::Render(
        "scientific pathtext gap cannot preserve raster dash phase or station precision".into(),
    )
}

// Scientific geometry has one quantum of 1/1024 CSS px. An outline
// cannot reproduce two distinct dash clocks beyond that precision.
fn agrees(css: f64, raster: f32) -> bool {
    (css - f64::from(raster)).abs() <= 1. / 1024.
}

struct Travel {
    stations: Vec<f64>,
    length: f64,
    raster: f32,
}

impl Travel {
    fn measure(pen: &Pen<'_>) -> Result<Self> {
        let mut stations = Vec::new();
        let n = pen.path.commands().len();
        stations
            .try_reserve_exact(n)
            .map_err(|_| Error::Render("scientific dash stations allocation failed".into()))?;
        stations.push(0.);
        let mut length = 0.;
        let mut raster = 0.;
        let mut prev = pen.point(0);
        for i in 1..n {
            crate::operation::check()?;
            let p = pen.point(i);
            let dx = p.x as f32 - prev.x as f32;
            let dy = p.y as f32 - prev.y as f32;
            let end = length + prev.distance(p);
            let device = raster + (dx * dx + dy * dy).sqrt();
            if prev != p && (end <= length || device <= raster || !agrees(end, device)) {
                return Err(precision());
            }
            stations.push(end);
            length = end;
            raster = device;
            prev = p;
        }
        Ok(Self {
            stations,
            length,
            raster,
        })
    }

    fn station(&self, (i, t): Site) -> f64 {
        let start = self.stations[i];
        if t == 0. {
            start
        } else {
            start + t * (self.stations[i + 1] - start)
        }
    }

    fn site(&self, s: f64, cuts: &[Range<Site>]) -> Site {
        // Placement can reach the same transition via reverse, offset or
        // panel clipping. Compare along this traversal at vector precision:
        // a rounding sliver must not turn into a full projecting round cap.
        let i = cuts.partition_point(|c| fmt_coord(self.station(c.end) - s) < 0.);
        if let Some(cut) = cuts.get(i) {
            for edge in [cut.start, cut.end] {
                if fmt_coord(self.station(edge) - s) == 0. {
                    return edge;
                }
            }
        }
        let i = self.stations.partition_point(|&v| v <= s) - 1;
        if self.stations[i] >= s {
            (i, 0.)
        } else {
            (
                i,
                (s - self.stations[i]) / (self.stations[i + 1] - self.stations[i]),
            )
        }
    }
}

pub(super) fn paint(
    pen: &mut Pen<'_>,
    array: &str,
    offset: f64,
    mut cuts: &[Range<Site>],
) -> Result<()> {
    let cycle = parse_svg_dasharray(array);
    let period = cycle.iter().sum::<f64>();
    let device_period = cycle.iter().map(|&v| v as f32).sum::<f32>();
    if period <= 0.
        || !device_period.is_finite()
        || device_period <= 0.
        || !(offset as f32).is_finite()
    {
        return Err(precision());
    }
    let travel = Travel::measure(pen)?;
    check_dash_capacity(dash_demand(travel.length, &cycle))?;
    let pairs = u32::try_from(cycle.len() / 2).map_err(|_| precision())?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "tiny-skia-path estimates pair demand in f32"
    )]
    let demand = travel.raster * pairs as f32 / device_period;
    check_dash_capacity(f64::from(demand).ceil())?;

    // Subtract the offset once. A positive interval exhausted exactly at
    // the origin is not a zero-length painted dot.
    let mut phase = offset.rem_euclid(period);
    let mut raster_phase = (offset as f32) % device_period;
    let mut station = 0.;
    let mut raster = 0.;
    for (index, &width) in cycle.iter().cycle().enumerate() {
        if index.is_multiple_of(128) {
            crate::operation::checkpoint()?;
        }
        let on = index.is_multiple_of(2);
        if station >= travel.length || raster >= travel.raster {
            if on && (station < travel.length || raster < travel.raster) {
                return Err(precision());
            }
            break;
        }
        let device = width as f32;
        let skip = phase > 0. && phase >= width;
        if skip != (raster_phase > 0. && raster_phase >= device)
            || (index >= cycle.len() && phase > 0.)
        {
            return Err(precision());
        }
        if skip {
            phase -= width;
            raster_phase -= device;
            continue;
        }
        let end = station + (width - phase);
        let device_end = raster + (device - raster_phase);
        if width > 0. && (end <= station || device_end <= raster)
            || !agrees(end.min(travel.length), device_end.min(travel.raster))
        {
            return Err(precision());
        }
        if on {
            let start = travel.site(station, cuts);
            while cuts.first().is_some_and(|hole| hole.end < start) {
                crate::operation::check()?;
                cuts = &cuts[1..];
            }
            if width == 0. {
                // Only a genuine on-zero in the original pattern owns a dot.
                if cuts.first().is_none_or(|hole| hole.start > start) {
                    let point = pen.sample(start);
                    if pen.stroke.cap == super::LineCap::Square {
                        // The device makes a zero-length segment upright;
                        // SVG and picking use the traversal tangent.
                        let tangent = if start.1 == 0. && station > 0. {
                            let first = travel.stations.partition_point(|&s| s < station);
                            point - pen.point(first - 1)
                        } else {
                            pen.point(start.0 + 1) - point
                        };
                        if tangent.x != 0. && tangent.y != 0. {
                            return Err(Error::Render("scientific pathtext gap cannot preserve an oblique zero-length square dash".into()));
                        }
                    }
                    crate::render::ink::append_dot(&mut pen.out, point, pen.stroke);
                }
            } else {
                let stop = travel.site(end.min(travel.length), cuts);
                pen.retain(start..stop, cuts)?;
            }
        }
        phase = 0.;
        raster_phase = 0.;
        station = end;
        raster = device_end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::Path2D;
    use crate::errors::{BudgetResource, DiagnosticKind};
    use crate::operation::{self, OperationOptions};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn capacity_and_interrupts_follow_the_uncut_operation() -> Result<()> {
        let path = Path2D::from_points([(0., 0.), (31250., 0.)], false)?;
        let mut pen = Pen {
            path: &path,
            stroke: &super::super::super::line_style_to_canonical(
                &crate::render::backend::LineStyle::solid(crate::Color::rgb(0, 0, 0), 1.),
                1.,
            ),
            out: Path2D::new(),
        };
        let cuts = [(0, 0.)..(0, 0.99)];
        let err = paint(&mut pen, "0.0078125 0.0078125", 0., &cuts).unwrap_err();
        assert!(
            matches!(
                err.diagnostic().unwrap().kind(),
                DiagnosticKind::BudgetExceeded {
                    resource: BudgetResource::RasterDashes,
                    required: 2_000_000,
                    limit: 1_000_000
                }
            ),
            "{err:?}"
        );
        let calls = AtomicUsize::new(0);
        let options = OperationOptions::default().with_interrupt_check(move |_| {
            if calls.fetch_add(1, Ordering::Relaxed) >= 2 {
                return Err(Error::Cancelled);
            }
            Ok(())
        });
        // Exactly the device limit, including the long suppressed prefix.
        let result = operation::run(&options, || paint(&mut pen, "0.015625 0.015625", 0., &cuts));
        assert!(matches!(result, Err(Error::Cancelled)));
        Ok(())
    }
}
