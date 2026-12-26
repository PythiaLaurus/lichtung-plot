//! Project each bar once. Breaks cut its paint, never its scientific identity.

use super::geometry::BarEntity;
use crate::coordinates::{AxisInterval, FloatingAxis};
use crate::data::source::push_source;
use crate::elements::ElementRole;
use crate::layout::{AxisSide, PixelRect, Projection};
use crate::render::backend::{with_clip, Backend, FillStyle, Point2D};
use crate::render::geometry::GeometrySnapshot;
use crate::Result;
use std::ops::Range;

type Line = [Point2D; 2];

#[derive(Debug, Default)]
pub(crate) struct Paint {
    bodies: Vec<Body>,
    intervals: Vec<(ElementRole, Line)>,
}

#[derive(Debug)]
pub(crate) struct Parts {
    bodies: Range<usize>,
    intervals: Range<usize>,
}

#[derive(Debug)]
struct Body {
    polygon: [Point2D; 4],
    cut: Option<PixelRect>,
}

impl Paint {
    pub(super) fn draw_body(
        &self,
        backend: &mut dyn Backend,
        parts: &Parts,
        fill: &FillStyle,
    ) -> Result<()> {
        for body in &self.bodies[parts.bodies.clone()] {
            if let Some(cut) = body.cut {
                with_clip(backend, cut, |b| b.draw_polygon(&body.polygon, fill))?;
            } else {
                backend.draw_polygon(&body.polygon, fill)?;
            }
        }
        Ok(())
    }

    pub(super) fn intervals(&self, parts: &Parts) -> &[(ElementRole, Line)] {
        &self.intervals[parts.intervals.clone()]
    }

    pub(super) fn measure(
        &self,
        ink: &mut GeometrySnapshot,
        bar: &super::BarShape,
        clip: Option<PixelRect>,
    ) -> Result<()> {
        for body in &self.bodies[bar.parts.bodies.clone()] {
            let region = match (body.cut, clip) {
                (Some(a), Some(b)) => {
                    let r = PixelRect::new(
                        a.x0.max(b.x0),
                        a.x1.min(b.x1),
                        a.y0.max(b.y0),
                        a.y1.min(b.y1),
                    );
                    if r.width() <= 0. || r.height() <= 0. {
                        continue;
                    }
                    Some(r)
                }
                (cut, panel) => cut.or(panel),
            };
            ink.polygon(&body.polygon, &bar.fill, region)?;
        }
        for (_, line) in self.intervals(&bar.parts) {
            ink.line(line, &bar.interval_style, clip)?;
        }
        Ok(())
    }
}

struct Span {
    first: f64,
    last: f64,
    cut_first: bool,
    cut_last: bool,
}

impl Span {
    fn full(first: f64, last: f64) -> Self {
        Self {
            first,
            last,
            cut_first: false,
            cut_last: false,
        }
    }

    // A break is a cut in an existing rectangle, not a new outline.
    // Continue the fill past each cut by more than a full inset stroke,
    // then clip back to the actual cut. Real edges keep their own stroke.
    fn extent(&self, bleed: f64) -> ([f64; 2], [f64; 2]) {
        let delta = if self.first < self.last {
            bleed
        } else {
            -bleed
        };
        let a = self.first - delta;
        let b = self.last + delta;
        let lo = if self.cut_first { self.first } else { a };
        let hi = if self.cut_last { self.last } else { b };
        (
            [
                if self.cut_first { a } else { self.first },
                if self.cut_last { b } else { self.last },
            ],
            [lo.min(hi), lo.max(hi)],
        )
    }

    fn cut(&self) -> bool {
        self.cut_first || self.cut_last
    }
}

#[expect(
    clippy::float_cmp,
    reason = "a true zero retains its original position"
)]
fn visible(extent: (f64, f64), gaps: &[AxisInterval]) -> Vec<(f64, f64)> {
    if extent.0 == extent.1 && !gaps.iter().any(|g| g.contains_open(extent.0)) {
        vec![extent]
    } else {
        FloatingAxis::sample_varying_segments(extent, gaps)
    }
}

fn split_axis(
    proj: &Projection,
    side: AxisSide,
    raw: (f64, f64),
    required: bool,
    role: &str,
) -> Result<Vec<Span>> {
    let (slot, gaps) = match side {
        AxisSide::Bottom => (0, proj.x_breaks()),
        AxisSide::Left => (1, proj.y_breaks()),
    };
    let a = proj.remap_axis_value(slot, raw.0)?;
    let b = proj.remap_axis_value(slot, raw.1)?;
    let span = (a.min(b), a.max(b));
    let mut pieces = Vec::new();
    for (lo, hi) in visible(span, gaps) {
        crate::operation::check()?;
        let first = proj.try_project_physical_axis(side, lo)?;
        let last = proj.try_project_physical_axis(side, hi)?;
        proj.validate_physical_span(side, (lo, hi), (first, last), required, role)?;
        push_source(
            &mut pieces,
            Span {
                first,
                last,
                cut_first: lo > span.0,
                cut_last: hi < span.1,
            },
        )?;
    }
    Ok(pieces)
}

pub(crate) struct BarProjector {
    horizontal: bool,
    category: AxisSide,
    value: AxisSide,
    cap_ratio: f64,
    category_gaps: Vec<AxisInterval>,
}

impl BarProjector {
    pub(crate) fn new(proj: &Projection, horizontal: bool, cap_ratio: f64) -> Result<Self> {
        let (x, y) = proj.canvas_breaks()?;
        let (category, value, category_gaps) = if horizontal {
            (AxisSide::Left, AxisSide::Bottom, y)
        } else {
            (AxisSide::Bottom, AxisSide::Left, x)
        };
        Ok(Self {
            horizontal,
            category,
            value,
            cap_ratio,
            category_gaps,
        })
    }

    fn point(&self, position: f64, value: f64) -> Point2D {
        if self.horizontal {
            Point2D::new(value, position)
        } else {
            Point2D::new(position, value)
        }
    }

    pub(crate) fn zero_line(&self, proj: &Projection) -> Result<Vec<Line>> {
        let Some(zero) = proj.connection_axis(self.value, 0.)?.1 else {
            return Ok(Vec::new());
        };
        let panel = proj.panel_box();
        let range = if self.horizontal {
            (panel.y0, panel.y1)
        } else {
            (panel.x0, panel.x1)
        };
        let mut lines = Vec::new();
        for (lo, hi) in visible(range, &self.category_gaps) {
            push_source(&mut lines, [self.point(lo, zero), self.point(hi, zero)])?;
        }
        Ok(lines)
    }

    fn body(&self, group: &Span, value: &Span, stroke_width: f32) -> Body {
        let bleed = f64::from(stroke_width) + 1.;
        let ([left, right], [group_lo, group_hi]) = group.extent(bleed);
        let ([base, end], [value_lo, value_hi]) = value.extent(bleed);
        let cut = (group.cut() || value.cut()).then(|| {
            if self.horizontal {
                PixelRect::new(value_lo, value_hi, group_lo, group_hi)
            } else {
                PixelRect::new(group_lo, group_hi, value_lo, value_hi)
            }
        });
        Body {
            polygon: [
                self.point(left, base),
                self.point(left, end),
                self.point(right, end),
                self.point(right, base),
            ],
            cut,
        }
    }

    pub(crate) fn project(
        &self,
        paint: &mut Paint,
        proj: &Projection,
        entity: &BarEntity,
        stroke_width: f32,
    ) -> Result<Parts> {
        crate::operation::check()?;
        let start = (paint.bodies.len(), paint.intervals.len());
        let group = (entity.left, entity.right);
        let value = (entity.start, entity.end);
        let broken = !proj.x_breaks().is_empty() || !proj.y_breaks().is_empty();
        let breadth = if broken {
            let groups = split_axis(proj, self.category, group, true, "bar breadth")?;
            let values = split_axis(proj, self.value, value, entity.nonzero, "bar span")?;
            for g in &groups {
                for v in &values {
                    crate::operation::check()?;
                    push_source(&mut paint.bodies, self.body(g, v, stroke_width))?;
                }
            }
            if entity.interval.is_none() {
                0.
            } else {
                (proj.connection_axis(self.category, group.1)?.0
                    - proj.connection_axis(self.category, group.0)?.0)
                    .abs()
            }
        } else {
            let project = |p, v| {
                if self.horizontal {
                    proj.try_project(v, p).map(|(x, y)| (y, x))
                } else {
                    proj.try_project(p, v)
                }
            };
            let (a, c) = project(group.0, value.0)?;
            let (b, d) = project(group.1, value.1)?;
            proj.validate_span(self.category, group, (a, b), true, "bar breadth")?;
            proj.validate_span(self.value, value, (c, d), entity.nonzero, "bar span")?;
            push_source(
                &mut paint.bodies,
                self.body(&Span::full(a, b), &Span::full(c, d), stroke_width),
            )?;
            (b - a).abs()
        };
        if let Some(interval) = entity.interval {
            self.interval(
                paint,
                proj,
                entity.center,
                breadth * self.cap_ratio,
                interval,
            )?;
        }
        Ok(Parts {
            bodies: start.0..paint.bodies.len(),
            intervals: start.1..paint.intervals.len(),
        })
    }

    fn interval(
        &self,
        paint: &mut Paint,
        proj: &Projection,
        center: f64,
        half: f64,
        interval: (f64, f64),
    ) -> Result<()> {
        let Some(p) = proj.connection_axis(self.category, center)?.1 else {
            return Ok(());
        };
        let spans = split_axis(
            proj,
            self.value,
            interval,
            interval.0 < interval.1,
            "bar interval",
        )?;
        for arm in &spans {
            let (a, b) = if self.horizontal {
                (arm.first, arm.last)
            } else {
                (arm.last, arm.first)
            };
            push_source(
                &mut paint.intervals,
                (ElementRole::ErrorBar, [self.point(p, a), self.point(p, b)]),
            )?;
        }
        let ends = if self.horizontal {
            [interval.0, interval.1]
        } else {
            [interval.1, interval.0]
        };
        for end in ends {
            let Some(v) = proj.connection_axis(self.value, end)?.1 else {
                continue;
            };
            for (lo, hi) in visible((p - half, p + half), &self.category_gaps) {
                push_source(
                    &mut paint.intervals,
                    (
                        ElementRole::ErrorCap,
                        [self.point(lo, v), self.point(hi, v)],
                    ),
                )?;
            }
        }
        Ok(())
    }
}
