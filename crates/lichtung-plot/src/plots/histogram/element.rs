//! Project histogram bins into bars, contiguous shared-edge steps, or frequency polygons.
use super::{placement, ProjectedBin, ProjectedBinGeometry, Series};
use crate::alpha::marks::{fill_style, line_style};
use crate::builder::{AxisOrder, PlotDescription};
use crate::data::source::{collect_source, push_source, reserve_source};
use crate::layout::Layout;
use crate::render::backend::{LineStyle, Point2D};
use crate::spec::HistogramElement;
use crate::text::TextRequestContext;
use crate::Error;

pub(super) fn project_bins(
    prepared: &Series,
    element: HistogramElement,
    color: (u8, u8, u8),
    layout: &Layout,
    theme: &TextRequestContext<'_, '_>,
    source: &PlotDescription,
) -> Result<Vec<ProjectedBin>, Error> {
    let projector = BinProjector::new(prepared, layout, source);
    match element {
        HistogramElement::Bars => projector.project_bars(color, theme),
        HistogramElement::Step | HistogramElement::FrequencyPolygon => {
            projector.project_lines(element, color, theme)
        }
    }
}

struct BinProjector<'a> {
    prepared: &'a Series,
    layout: &'a Layout,
    order: AxisOrder,
}

impl<'a> BinProjector<'a> {
    fn new(prepared: &'a Series, layout: &'a Layout, source: &PlotDescription) -> Self {
        Self {
            prepared,
            layout,
            order: source.payload.axis_order,
        }
    }

    fn project(&self, x: f64, y: f64) -> Point2D {
        let (x, y) = self.order.project(&self.layout.projection, x, y);
        Point2D::new(x, y)
    }

    fn body(&self, index: usize) -> placement::Body {
        self.prepared.bodies.as_ref().map_or_else(
            || placement::Body::from(&self.prepared.bins[index]),
            |bodies| bodies[index],
        )
    }

    fn validate_body(
        &self,
        body: placement::Body,
        names: [&str; 2],
    ) -> Result<(Point2D, Point2D), Error> {
        let left = self.project(body.x.0, body.y.0);
        let right = self.project(body.x.1, body.y.1);
        for (logical, range, name) in [(0, body.x, names[0]), (1, body.y, names[1])] {
            let (axis, pixels) = self.order.span(logical, &left, &right);
            self.layout
                .projection
                .validate_span(axis, range, pixels, range.0 < range.1, name)?;
        }
        Ok((left, right))
    }

    fn bin_record(&self, index: usize, geometry: ProjectedBinGeometry) -> ProjectedBin {
        ProjectedBin {
            index,
            members: None,
            geometry,
            bounds: self.prepared.member_bounds(index),
            rows: self
                .prepared
                .bin_rows
                .as_ref()
                .and_then(|rows| rows[index].clone()),
        }
    }

    fn line_record(
        &self,
        index: usize,
        points: Vec<Point2D>,
        base_line: &LineStyle,
    ) -> ProjectedBin {
        self.bin_record(
            index,
            ProjectedBinGeometry::Line {
                points,
                style: line_style(self.prepared.bin_alphas[index], base_line.clone()),
            },
        )
    }

    fn project_bars(
        &self,
        color: (u8, u8, u8),
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<Vec<ProjectedBin>, Error> {
        let fill = theme
            .marks
            .get_fills()
            .get_bodies()
            .get_histogram_bin()
            .backend_style(color);
        collect_source(
            self.prepared
                .bins
                .iter()
                .enumerate()
                .filter(|(_, bin)| self.prepared.bodies.is_none() || bin.height != 0.)
                .map(|(i, _)| {
                    let body = self.body(i);
                    let (left, right) = self.validate_body(
                        body,
                        ["histogram polygon width", "histogram polygon height"],
                    )?;
                    Ok(self.bin_record(
                        i,
                        ProjectedBinGeometry::Bar {
                            polygon: [
                                left,
                                Point2D::new(right.x, left.y),
                                right,
                                Point2D::new(left.x, right.y),
                            ],
                            fill: fill_style(self.prepared.bin_alphas[i], fill.clone()),
                        },
                    ))
                }),
        )
    }

    fn project_lines(
        &self,
        element: HistogramElement,
        color: (u8, u8, u8),
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<Vec<ProjectedBin>, Error> {
        let bodies = collect_source((0..self.prepared.bins.len()).map(|i| {
            let body = self.body(i);
            if body.defined {
                self.validate_body(body, ["histogram bin width", "histogram bin height"])?;
            }
            Ok(body)
        }))?;
        let base_line = theme
            .marks
            .get_data_lines()
            .get_density_line()
            .backend_style(color);
        let runs = contiguous_runs(&bodies)?;
        let mut out = Vec::new();
        reserve_source(&mut out, self.prepared.bins.len())?;
        for (start, end) in runs {
            match element {
                HistogramElement::Step => {
                    self.emit_step_run(&bodies, start, end, &base_line, &mut out)?;
                }
                HistogramElement::FrequencyPolygon => {
                    self.emit_frequency_polygon_run(&bodies, start, end, &base_line, &mut out)?;
                }
                HistogramElement::Bars => unreachable!("bars handled by project_bars"),
            }
        }
        Ok(out)
    }

    fn emit_step_run(
        &self,
        bodies: &[placement::Body],
        start: usize,
        end: usize,
        base_line: &LineStyle,
        out: &mut Vec<ProjectedBin>,
    ) -> Result<(), Error> {
        for i in start..=end {
            crate::operation::check()?;
            let body = bodies[i];
            let (x0, x1) = body.x;
            let (y_base, y_top) = body.y;
            let mut points = Vec::with_capacity(4);
            if i == start {
                if !same_finite(y_top, y_base) {
                    points.push(self.project(x0, y_base));
                }
                points.push(self.project(x0, y_top));
            } else {
                let prev_y_top = bodies[i - 1].y.1;
                if !same_finite(prev_y_top, y_top) {
                    points.push(self.project(x0, prev_y_top));
                }
                points.push(self.project(x0, y_top));
            }
            points.push(self.project(x1, y_top));
            if i == end && !same_finite(y_top, y_base) {
                points.push(self.project(x1, y_base));
            }
            push_source(out, self.line_record(i, points, base_line))?;
        }
        Ok(())
    }

    fn emit_frequency_polygon_run(
        &self,
        bodies: &[placement::Body],
        start: usize,
        end: usize,
        base_line: &LineStyle,
        out: &mut Vec<ProjectedBin>,
    ) -> Result<(), Error> {
        if start == end {
            // An isolated bin (single-bin histogram, disconnected dodged subslot,
            // or bin adjacent to a zero-denominator fill bin) spans only its own
            // interval so it never crosses another group's slot or an undefined bin.
            let body = bodies[start];
            let points = vec![
                self.project(body.x.0, body.y.1),
                self.project(body.x.1, body.y.1),
            ];
            return push_source(out, self.line_record(start, points, base_line));
        }
        let centers = collect_source((start..=end).map(|i| {
            let body = bodies[i];
            Ok(self.project(body.x.0.midpoint(body.x.1), body.y.1))
        }))?;
        let last = centers.len() - 1;
        for (offset, i) in (start..=end).enumerate() {
            crate::operation::check()?;
            let current = centers[offset];
            let points = if offset == 0 {
                vec![current, midpoint(current, centers[1])]
            } else if offset == last {
                vec![midpoint(centers[offset - 1], current), current]
            } else {
                vec![
                    midpoint(centers[offset - 1], current),
                    current,
                    midpoint(current, centers[offset + 1]),
                ]
            };
            push_source(out, self.line_record(i, points, base_line))?;
        }
        Ok(())
    }
}

/// Partition defined bins into inclusive runs whose consecutive members share
/// an exact finite numeric edge (treating `-0.0` and `+0.0` as the same edge).
fn contiguous_runs(bodies: &[placement::Body]) -> Result<Vec<(usize, usize)>, Error> {
    let mut runs = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    for (i, body) in bodies.iter().enumerate() {
        crate::operation::check()?;
        if !body.defined {
            if let Some(run) = current.take() {
                push_source(&mut runs, run)?;
            }
            continue;
        }
        match current {
            Some((start, end)) if i == end + 1 && same_finite(bodies[end].x.1, body.x.0) => {
                current = Some((start, i));
            }
            Some(run) => {
                push_source(&mut runs, run)?;
                current = Some((i, i));
            }
            None => current = Some((i, i)),
        }
    }
    if let Some(run) = current {
        push_source(&mut runs, run)?;
    }
    Ok(runs)
}

#[expect(
    clippy::float_cmp,
    reason = "exact finite numeric equality without epsilon; treats -0.0 and +0.0 as equal"
)]
fn same_finite(a: f64, b: f64) -> bool {
    a == b
}

fn midpoint(a: Point2D, b: Point2D) -> Point2D {
    Point2D::new(a.x.midpoint(b.x), a.y.midpoint(b.y))
}
