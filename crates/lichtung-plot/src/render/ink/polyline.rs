//! One centerline per original pen, one nonzero fill per painted operation.
//! Both scientific and native lines supply cuts as (vertex, edge fraction).
//! Input coordinates are already rounded as on the uncut device operand.
use super::super::vector::{
    check_dash_capacity, dash_demand, parse_svg_dasharray, CanonicalSvgStroke,
};
use crate::elements::{path::fmt_coord, Path2D, PathCommand};
use crate::style::LineCap;
use crate::{Error, Result};
use kurbo::{BezPath, Point};
use std::ops::Range;

pub(crate) type Site = (usize, f64);

#[expect(
    clippy::cast_possible_truncation,
    reason = "mirror the rasterizer's single-precision stroke arithmetic"
)]
fn device_value(value: f64) -> f32 {
    value as f32
}

pub(crate) fn outline(
    path: &Path2D,
    stroke: &CanonicalSvgStroke,
    mut cuts: &[Range<Site>],
) -> Result<Path2D> {
    let mut out = Path2D::new();
    let Some(array) = stroke.dasharray.as_deref() else {
        let commands = path.commands();
        let mut pen = Pen::new(commands, stroke, &mut out);
        pen.retain((0, 0.)..(commands.len() - 1, 0.), cuts)?;
        return Ok(out);
    };
    let cycle = parse_svg_dasharray(array);
    let period = cycle.iter().sum::<f64>();
    let device_period = cycle.iter().map(|&v| device_value(v)).sum::<f32>();
    let offset = stroke.dashoffset;
    let device_offset = device_value(offset);
    if period <= 0.
        || !device_period.is_finite()
        || device_period <= 0.
        || !device_offset.is_finite()
    {
        return Err(precision());
    }
    let pairs = u32::try_from(cycle.len() / 2).map_err(|_| precision())?;
    // tiny-skia accumulates demand across MoveTo's, before painting
    // anything. Don't round each contour up to a whole pair.
    let mut plans = Vec::new();
    let (mut length, mut demand) = (0., 0.);
    let mut base = 0;
    for commands in path
        .commands()
        .chunk_by(|_, b| !matches!(b, PathCommand::MoveTo(..)))
    {
        crate::operation::check()?;
        let limit = base + commands.len();
        let n = cuts.partition_point(|c| c.start.0 < limit);
        let (local, rest) = cuts.split_at(n);
        cuts = rest;
        let covered =
            matches!(local, [hole] if hole.start == (base, 0.) && hole.end == (limit - 1, 0.));
        if commands.len() > 1 && !covered {
            let travel = Travel::measure(commands)?;
            length += travel.length;
            #[expect(
                clippy::cast_precision_loss,
                reason = "tiny-skia-path estimates pair demand in f32"
            )]
            let count = travel.raster * pairs as f32 / device_period;
            demand += count;
            plans.push((commands, travel, base, local));
        }
        base = limit;
    }
    check_dash_capacity(dash_demand(length, &cycle))?;
    check_dash_capacity(f64::from(demand).ceil())?;
    for (commands, travel, base, local) in plans {
        if travel.length == 0. {
            continue;
        }
        let mut pen = Pen::new(commands, stroke, &mut out);
        let holes = travel.local_cuts(base, local, pen.closed)?;
        if holes.first().is_some_and(|c| c.start == (0, 0.)) {
            pen.closed = false;
        }
        paint(
            &mut pen,
            &travel,
            &cycle,
            offset.rem_euclid(period),
            device_offset % device_period,
            &holes,
        )?;
        pen.finish()?;
    }
    Ok(out)
}

fn vertex(commands: &[PathCommand], i: usize) -> Point {
    match commands[i] {
        PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => Point::new(x, y),
        PathCommand::Close => vertex(commands, 0),
        _ => unreachable!("checked linear operand"),
    }
}

struct Pen<'a> {
    commands: &'a [PathCommand],
    stroke: &'a CanonicalSvgStroke,
    out: &'a mut Path2D,
    closed: bool,
    head: Option<(Site, LineCap)>,
}

impl<'a> Pen<'a> {
    fn new(
        commands: &'a [PathCommand],
        stroke: &'a CanonicalSvgStroke,
        out: &'a mut Path2D,
    ) -> Self {
        Self {
            commands,
            stroke,
            out,
            closed: matches!(commands.last(), Some(PathCommand::Close)),
            head: None,
        }
    }

    fn point(&self, i: usize) -> Point {
        vertex(self.commands, i)
    }

    fn sample(&self, (i, t): Site) -> Point {
        if t == 0. {
            self.point(i)
        } else {
            self.point(i).lerp(self.point(i + 1), t)
        }
    }

    // A shared endpoint is a cut, too. Do not add a projecting cap when
    // a label ends exactly at an original on transition (or vice versa).
    fn retain(&mut self, on: Range<Site>, cuts: &[Range<Site>]) -> Result<()> {
        let mut from = on.start;
        let mut start_cap = self.stroke.cap;
        for hole in cuts.iter().take_while(|h| h.start <= on.end) {
            crate::operation::check()?;
            if from < hole.start {
                self.span(from, hole.start, start_cap, LineCap::Butt)?;
            }
            from = hole.end;
            start_cap = LineCap::Butt;
            if from >= on.end {
                return Ok(());
            }
        }
        if from < on.end {
            self.span(from, on.end, start_cap, self.stroke.cap)?;
        }
        Ok(())
    }

    fn span(&mut self, from: Site, to: Site, start: LineCap, end: LineCap) -> Result<()> {
        let last = (self.commands.len() - 1, 0.);
        if self.closed && from == (0, 0.) && to != last {
            // Hold only the first surviving span until we know whether
            // the last dash reaches it through the real Close edge.
            self.head = Some((to, end));
            return Ok(());
        }
        let mut center = BezPath::new();
        center.move_to(self.sample(from));
        self.append(&mut center, from, to)?;
        let mut end_cap = end;
        if self.closed && to == last {
            if let Some((stop, cap)) = self.head.take() {
                self.append(&mut center, (0, 0.), stop)?;
                end_cap = cap;
            } else if from == (0, 0.) {
                center.close_path();
            }
        }
        super::append_span(self.out, center.elements(), self.stroke, start, end_cap)
    }

    fn finish(&mut self) -> Result<()> {
        if let Some((stop, cap)) = self.head.take() {
            self.closed = false;
            self.span((0, 0.), stop, self.stroke.cap, cap)?;
        }
        Ok(())
    }

    fn append(&self, center: &mut BezPath, from: Site, to: Site) -> Result<()> {
        for i in from.0 + 1..to.0 + usize::from(to.1 > 0.) {
            crate::operation::checkpoint()?;
            center.line_to(self.point(i));
        }
        center.line_to(self.sample(to));
        Ok(())
    }
}

pub(crate) fn curved() -> Error {
    Error::Render("native pathtext gap cannot preserve device dash phase and flat cuts on a curved operand with round or square caps".into())
}

fn precision() -> Error {
    Error::Render("pathtext gap cannot preserve raster dash phase or station precision".into())
}

// Canonical geometry has one quantum of 1/1024 CSS px. An outline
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
    fn measure(commands: &[PathCommand]) -> Result<Self> {
        let mut stations = Vec::new();
        let n = commands.len();
        if !matches!(commands[0], PathCommand::MoveTo(..)) {
            return Err(precision());
        }
        stations
            .try_reserve_exact(n)
            .map_err(|_| Error::Render("dash stations allocation failed".into()))?;
        stations.push(0.);
        let mut length = 0.;
        let mut raster = 0.;
        let mut prev = vertex(commands, 0);
        for i in 1..n {
            crate::operation::check()?;
            match commands[i] {
                PathCommand::LineTo(..) => (),
                PathCommand::Close if i + 1 == n => (),
                PathCommand::Close => return Err(precision()),
                _ => return Err(curved()),
            }
            let p = vertex(commands, i);
            let dx = device_value(p.x) - device_value(prev.x);
            let dy = device_value(p.y) - device_value(prev.y);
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

    fn local_cuts(
        &self,
        base: usize,
        cuts: &[Range<Site>],
        closed: bool,
    ) -> Result<Vec<Range<Site>>> {
        let first = (0, 0.);
        let last = (self.stations.len() - 1, 0.);
        let mut holes = Vec::new();
        let local = |(i, t): Site| {
            let site = (i - base, t);
            let station = self.station(site);
            if station == 0. {
                first
            } else if station >= self.length {
                last
            } else {
                site
            }
        };
        for cut in cuts {
            crate::operation::check()?;
            holes.push(local(cut.start)..local(cut.end));
        }
        // A reservation touching only one copy of a seam must also
        // flatten the other copy. Never join across that boundary.
        if closed && !holes.is_empty() {
            let start = holes[0].start == first;
            let end = holes.last().unwrap().end == last;
            if start && !end {
                holes.push(last..last);
            }
            if end && !start {
                holes.insert(0, first..first);
            }
        }
        Ok(holes)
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
        if s == 0. {
            return (0, 0.);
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

fn paint(
    pen: &mut Pen<'_>,
    travel: &Travel,
    cycle: &[f64],
    mut phase: f64,
    mut raster_phase: f32,
    mut cuts: &[Range<Site>],
) -> Result<()> {
    // Subtract the offset once. A positive interval exhausted exactly at
    // the origin is not a zero-length painted dot.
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
        let device = device_value(width);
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
            // On a closed pen even a subpixel discrepancy can turn
            // two caps into a join at the seam, or vice versa.
            || on && pen.closed && (end >= travel.length) != (device_end >= travel.raster)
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
                    if pen.stroke.cap == LineCap::Square {
                        // The device makes a zero-length segment upright;
                        // SVG and picking use the traversal tangent.
                        let tangent = if start.1 == 0. && station > 0. {
                            let first = travel.stations.partition_point(|&s| s < station);
                            point - pen.point(first - 1)
                        } else {
                            let next = travel.stations.partition_point(|&s| s <= station);
                            pen.point(next) - point
                        };
                        if tangent.x != 0. && tangent.y != 0. {
                            return Err(Error::Render(
                                "pathtext gap cannot preserve an oblique zero-length square dash"
                                    .into(),
                            ));
                        }
                    }
                    super::append_dot(pen.out, point, pen.stroke);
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
        // Each contour alone is within capacity. Together they consume
        // the budget of the single original stroke.
        let path = Path2D::from_points([(0., 0.), (15625., 0.)], false)?
            .move_to(0., 10.)?
            .line_to(15625., 10.)?;
        let mut stroke = CanonicalSvgStroke {
            paint: crate::render::vector::CanonicalSvgPaint::Solid(crate::Color::rgb(0, 0, 0)),
            width: 1.,
            dasharray: Some(crate::render::vector::FrozenDashes::new(
                vec![0.007_812_5; 2],
                "0.0078125 0.0078125".into(),
            )),
            dashoffset: 0.,
            gap_paint: None,
            cap: LineCap::Round,
            join: crate::style::LineJoin::Round,
            miter_limit: 4.,
        };
        let cuts = [(0, 0.)..(0, 0.99)];
        let err = outline(&path, &stroke, &cuts).unwrap_err();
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
        stroke.dasharray = Some(crate::render::vector::FrozenDashes::new(
            vec![0.015_625; 2],
            "0.015625 0.015625".into(),
        ));
        let result = operation::run(&options, || outline(&path, &stroke, &cuts));
        assert!(matches!(result, Err(Error::Cancelled)));
        Ok(())
    }
}
