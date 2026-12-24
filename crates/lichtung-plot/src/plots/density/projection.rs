//! Keep both edges through clipping. A missing share splits the profile;
//! disconnected pieces still belong to the same original curve.
use super::{project_points, DensityCurve, DensityCurvePayload};
use crate::{
    builder::AxisOrder,
    data::source::{push_source, reserve_source},
    layout::Layout,
    numeric::binary::{units, SegmentParameter},
    Error, Result,
};

#[derive(Clone, Copy)]
struct Node {
    x: f64,
    base: f64,
    top: f64,
}

impl Node {
    fn at(self, other: Self, x: f64) -> Result<Self> {
        if x <= self.x {
            return Ok(self);
        }
        if x >= other.x {
            return Ok(other);
        }
        let t = parameter(self.x, other.x, x)?;
        Ok(Self {
            x,
            base: at(&t, self.base, other.base)?,
            top: at(&t, self.top, other.top)?,
        })
    }

    fn empty(self) -> bool {
        self.top <= self.base
    }
}

impl DensityCurve {
    fn node(&self, index: usize) -> Option<Node> {
        let (base, top) = if self.bands.is_empty() {
            (0., self.ordinates()[index])
        } else {
            self.bands[index]?
        };
        Some(Node {
            x: self.grid[index],
            base,
            top,
        })
    }
}

impl DensityCurvePayload {
    pub(super) fn project(
        &mut self,
        curve: &DensityCurve,
        layout: &Layout,
        order: AxisOrder,
    ) -> Result<()> {
        let [x, y] = order.pair([layout.projection.x_range(), layout.projection.y_range()]);
        let start = curve.grid.partition_point(|&v| v < x.0).saturating_sub(1);
        let end = curve
            .grid
            .partition_point(|&v| v < x.1)
            .min(curve.grid.len() - 1);
        let positioned = !curve.bands.is_empty();
        let mut run = Vec::new();
        reserve_source(&mut run, end.saturating_sub(start) + 1)?;
        for index in start..end {
            crate::operation::check()?;
            let Some((left, right)) = curve.node(index).zip(curve.node(index + 1)) else {
                self.close(&mut run, y, layout, order, positioned)?;
                continue;
            };
            let a = left.at(right, x.0)?;
            let b = left.at(right, x.1)?;
            if a.x >= b.x || (positioned && a.empty() && b.empty()) {
                self.close(&mut run, y, layout, order, positioned)?;
                continue;
            }
            if let Some(line) = clip_line_y((a.x, a.top), (b.x, b.top), y)? {
                push_source(
                    &mut self.segments,
                    project_points(&line, layout, order, false)?,
                )?;
            }
            if positioned && (a.top.max(b.top) <= y.0 || a.base.min(b.base) >= y.1) {
                self.close(&mut run, y, layout, order, positioned)?;
                continue;
            }
            if run.is_empty() {
                run.push(a);
            }
            run.push(b);
            // Closing outside the window prevents a clipped outline from
            // tracing the window edge between disjoint visible regions.
            if positioned && (b.top <= y.0 || b.base >= y.1 || b.empty()) {
                self.close(&mut run, y, layout, order, positioned)?;
            }
        }
        self.close(&mut run, y, layout, order, positioned)
    }

    fn close(
        &mut self,
        run: &mut Vec<Node>,
        y: (f64, f64),
        layout: &Layout,
        order: AxisOrder,
        positioned: bool,
    ) -> Result<()> {
        let Some(&first) = run.first() else {
            return Ok(());
        };
        let mut polygon = Vec::new();
        reserve_source(&mut polygon, run.len() * 2)?;
        polygon.push((first.x, first.base));
        polygon.extend(run.iter().map(|n| (n.x, n.top)));
        if positioned {
            polygon.extend(run[1..].iter().rev().map(|n| (n.x, n.base)));
        } else {
            polygon.push((run[run.len() - 1].x, 0.));
        }
        run.clear();
        let polygon = clip_polygon_y(polygon, y)?;
        if polygon.len() >= 3 {
            push_source(
                &mut self.fills,
                project_points(&polygon, layout, order, true)?,
            )?;
        }
        Ok(())
    }
}

// Intersect only segments crossing a window boundary. Compute the exact
// fraction once so that shared edges clip identically in either direction.
fn parameter(first: f64, second: f64, edge: f64) -> Result<SegmentParameter> {
    let start = units(first)?;
    Ok(SegmentParameter::new(
        units(edge)? - &start,
        units(second)? - start,
    ))
}

fn at(t: &SegmentParameter, first: f64, second: f64) -> Result<f64> {
    let start = units(first)?;
    t.interpolate(&start, &(units(second)? - &start))
}

fn crossing(first: (f64, f64), second: (f64, f64), y: f64) -> Result<(f64, f64)> {
    let t = parameter(first.1, second.1, y)?;
    Ok((at(&t, first.0, second.0)?, y))
}

fn clip_line_y(
    first: (f64, f64),
    second: (f64, f64),
    y_range: (f64, f64),
) -> Result<Option<[(f64, f64); 2]>> {
    if first.1.max(second.1) < y_range.0 || first.1.min(second.1) > y_range.1 {
        return Ok(None);
    }
    let mut line = [first, second];
    for point in &mut line {
        if point.1 < y_range.0 || point.1 > y_range.1 {
            *point = crossing(first, second, point.1.clamp(y_range.0, y_range.1))?;
        }
    }
    Ok(Some(line))
}

fn clip_polygon_y(mut polygon: Vec<(f64, f64)>, y_range: (f64, f64)) -> Result<Vec<(f64, f64)>> {
    polygon = clip_polygon_boundary(polygon, y_range.0, true)?;
    clip_polygon_boundary(polygon, y_range.1, false)
}

fn clip_polygon_boundary(
    polygon: Vec<(f64, f64)>,
    boundary: f64,
    keep_above: bool,
) -> Result<Vec<(f64, f64)>> {
    let Some(mut previous) = polygon.last().copied() else {
        return Ok(polygon);
    };
    let mut output = Vec::new();
    let count = polygon
        .len()
        .checked_mul(2)
        .ok_or_else(|| Error::Render("density clip storage overflow".into()))?;
    crate::data::source::reserve_source(&mut output, count)?;

    for current in polygon {
        let previous_inside = if keep_above {
            previous.1 >= boundary
        } else {
            previous.1 <= boundary
        };
        let current_inside = if keep_above {
            current.1 >= boundary
        } else {
            current.1 <= boundary
        };
        if previous_inside != current_inside {
            output.push(crossing(previous, current, boundary)?);
        }
        if current_inside {
            output.push(current);
        }
        previous = current;
    }
    Ok(output)
}
