//! Split fills and original outline segments separately. Closing an outline
//! after clipping would invent an edge at the cut.

use super::{
    BoxStyle, CrossbarRow, ElementRole, FillRule, FrameContext, PanelWindow, PreparedShape,
    Projection, RowPlacement, ScatterPointMeta, ShapePath, WidthSpec,
};
use crate::coordinates::{scale::clip_polygon_axis, FloatingAxis};
use crate::data::source::push_source;
use crate::elements::Path2D;
use crate::orchestrator::layers::clip_segment;
use crate::render::vector::CanonicalSvgStroke;
use crate::{Error, Result};

type Range = (f64, f64);
type Point = (f64, f64);

pub(super) struct Windows<'a> {
    projection: Option<&'a Projection>,
    figure_height: f64,
    clip: PanelWindow,
    vertical: bool,
    spans: Option<Spans>,
}

struct Spans {
    positions: Vec<Range>,
    values: Vec<Range>,
    pixels: Vec<Range>,
}

impl Spans {
    fn new(proj: &Projection, frame: &FrameContext<'_>, vertical: bool) -> Result<Self> {
        let segments = |(a, b): Range, gaps: &[_]| {
            FloatingAxis::sample_varying_segments((a.min(b), a.max(b)), gaps)
        };
        let x = segments(proj.x_range(), proj.x_breaks());
        let y = segments(proj.y_range(), proj.y_breaks());
        let (x_gaps, y_gaps) = proj.canvas_breaks()?;
        let panel = proj.panel_box();
        let (positions, values, pixels) = if vertical {
            (x, y, segments((panel.x0, panel.x1), &x_gaps))
        } else {
            let height = frame.figure_height;
            let spans = segments((panel.y0, panel.y1), &y_gaps)
                .into_iter()
                .rev()
                .map(|(a, b)| (height - b, height - a))
                .collect();
            (y, x, spans)
        };
        Ok(Self {
            positions,
            values,
            pixels,
        })
    }

    fn pixel_window(&self, center: f64) -> Option<Range> {
        let first = *self.pixels.first()?;
        let last = *self.pixels.last()?;
        if center < first.0 {
            return Some(first);
        }
        if center > last.1 {
            return Some(last);
        }
        self.pixels
            .iter()
            .copied()
            .find(|&(a, b)| (a..=b).contains(&center))
    }
}

impl<'a> Windows<'a> {
    pub(super) fn new(
        projection: Option<&'a Projection>,
        frame: &FrameContext<'_>,
        vertical: bool,
        clip: PanelWindow,
    ) -> Result<Self> {
        let spans = projection
            .filter(|p| clip.clip || !p.x_breaks().is_empty() || !p.y_breaks().is_empty())
            .map(|p| Spans::new(p, frame, vertical))
            .transpose()?;
        Ok(Self {
            projection,
            figure_height: frame.figure_height,
            clip,
            vertical,
            spans,
        })
    }

    fn axis(&self, (x, y): Point) -> f64 {
        if self.vertical {
            x
        } else {
            y
        }
    }

    // A fixed screen dodge moves the anchor before applying a source difference.
    fn data_center(
        &self,
        anchor: f64,
        shift: f64,
        sample: f64,
        project: &impl Fn(f64, f64) -> Option<Point>,
    ) -> Option<(f64, f64)> {
        if shift == 0. {
            return Some((anchor, 0.));
        }
        let Some(projection) = self.projection else {
            return Some((anchor, shift));
        };
        let (x, y) = project(anchor, sample)?;
        let point = if self.vertical {
            projection.unproject(x + shift, self.figure_height - y)?
        } else {
            projection.unproject(x, self.figure_height - y - shift)?
        };
        Some((self.axis(point), 0.))
    }

    fn validate_slot(
        &self,
        placement: RowPlacement,
        width: WidthSpec,
        sample: f64,
        label: &str,
        project: &impl Fn(f64, f64) -> Option<Point>,
    ) -> Result<()> {
        let projected_span = |center: f64, span: f64| {
            let a = project(center - span / 2., sample)?;
            let b = project(center + span / 2., sample)?;
            Some((self.axis(b) - self.axis(a)).abs())
        };
        let (extent, available) = match (placement, width) {
            (
                RowPlacement::Data {
                    center,
                    subslot,
                    dodged: true,
                },
                WidthSpec::Px(px),
            ) => {
                let Some(available) = projected_span(center, subslot) else {
                    return Ok(());
                };
                (px, available)
            }
            (
                RowPlacement::Px {
                    center,
                    subslot_px,
                    shift_px,
                    dodged: true,
                },
                WidthSpec::Data(w),
            ) => {
                let Some((c, _)) = self.data_center(center, shift_px, sample, project) else {
                    return Ok(());
                };
                let Some(measured) = projected_span(c, w) else {
                    return Ok(());
                };
                (measured, subslot_px)
            }
            _ => return Ok(()),
        };
        if extent > available + 0.5 {
            return Err(Error::Data(format!("crossbar {label}: body_width {extent} px exceeds dodged slot pixel width {available:.2} [role: body_width]").into()));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "geometry and logical widths are resolved per observation; the projection and visible windows are shared"
    )]
    pub(super) fn emit(
        &self,
        row: &CrossbarRow,
        placement: RowPlacement,
        width: WidthSpec,
        notch_ratio: f64,
        label: &str,
        project: &impl Fn(f64, f64) -> Option<Point>,
        ink: &Ink<'_>,
        shapes: &mut Vec<PreparedShape<'_>>,
    ) -> Result<()> {
        let (anchor, shift) = match placement {
            RowPlacement::Data { center, .. } => (center, 0.),
            RowPlacement::Px {
                center, shift_px, ..
            } => (center, shift_px),
        };
        let sample = self
            .spans
            .as_ref()
            .and_then(|s| s.values.first())
            .map_or(row.middle, |p| p.0);
        self.validate_slot(placement, width, sample, label, project)?;
        // Work in the declared width domain through clipping. In particular,
        // log-scale edges and notch waists need independent projections.
        let (center, half, shift) = match width {
            WidthSpec::Data(w) => {
                let Some((center, offset)) = self.data_center(anchor, shift, sample, project)
                else {
                    return Ok(());
                };
                (center, w / 2., offset)
            }
            WidthSpec::Px(w) => {
                let Some(point) = project(anchor, sample) else {
                    return Ok(());
                };
                (self.axis(point) + shift, w / 2., 0.)
            }
        };
        let map = |(pos, value): Point| -> Result<Point> {
            let data_pos = if matches!(width, WidthSpec::Data(_)) {
                pos
            } else {
                anchor
            };
            let (x, y) = project(data_pos, value).ok_or_else(|| {
                Error::Data("crossbar: visible boundary cannot be projected".into())
            })?;
            let coordinate = |p| {
                if matches!(width, WidthSpec::Data(_)) {
                    p + shift
                } else {
                    pos
                }
            };
            Ok(if self.vertical {
                (coordinate(x), y)
            } else {
                (x, coordinate(y))
            })
        };
        let (ring, middle) = outline(row, center, half, notch_ratio);
        let (low, high) = row.notch.map_or((row.lower, row.upper), |(a, b)| {
            (a.min(row.lower), b.max(row.upper))
        });
        let Some(spans) = &self.spans else {
            return ink.piece(
                &ring,
                middle,
                [(center - half, center + half), (low, high)],
                &map,
                &self.clip,
                shapes,
            );
        };
        let pixel_span;
        let windows = match width {
            WidthSpec::Data(_) => spans.positions.as_slice(),
            WidthSpec::Px(_) => {
                let Some(span) = spans.pixel_window(center) else {
                    return Ok(());
                };
                pixel_span = [span];
                &pixel_span[..]
            }
        };
        for &(left, right) in windows {
            if right < center - half || left > center + half {
                continue;
            }
            for &(lower, upper) in &spans.values {
                crate::operation::check()?;
                if upper < low || lower > high {
                    continue;
                }
                ink.piece(
                    &ring,
                    middle,
                    [(left, right), (lower, upper)],
                    &map,
                    &self.clip,
                    shapes,
                )?;
            }
        }
        Ok(())
    }
}

fn outline(
    row: &CrossbarRow,
    center: f64,
    half: f64,
    notch_ratio: f64,
) -> (Vec<Point>, [Point; 2]) {
    let waist = if row.notch.is_some() {
        half * notch_ratio
    } else {
        half
    };
    let mut ring = Vec::with_capacity(10);
    for direction in [-1., 1.] {
        let side = center + direction * half;
        let (a, b) = if direction < 0. {
            (row.lower, row.upper)
        } else {
            (row.upper, row.lower)
        };
        ring.push((side, a));
        if let Some((lo, hi)) = row.notch {
            let (u, v) = if direction < 0. { (lo, hi) } else { (hi, lo) };
            ring.extend([
                (side, u),
                (center + direction * waist, row.middle),
                (side, v),
            ]);
        }
        ring.push((side, b));
    }
    let middle = [(center - waist, row.middle), (center + waist, row.middle)];
    (ring, middle)
}

pub(super) struct Ink<'a> {
    pub(super) body: &'a BoxStyle,
    pub(super) middle: Option<CanonicalSvgStroke>,
    pub(super) fill_rule: FillRule,
    pub(super) meta: &'a ScatterPointMeta,
}

impl Ink<'_> {
    fn piece(
        &self,
        ring: &[Point],
        middle: [Point; 2],
        window: [Range; 2],
        map: &impl Fn(Point) -> Result<Point>,
        clip: &PanelWindow,
        shapes: &mut Vec<PreparedShape<'_>>,
    ) -> Result<()> {
        let mut emit = |path: Path2D, role, base_fill, base_stroke| {
            if !clip.overlaps_bounds(path.bounds()) {
                return Ok(());
            }
            push_source(
                shapes,
                PreparedShape {
                    path_css: ShapePath::Plain(path),
                    base_fill,
                    base_stroke,
                    fill_rule: self.fill_rule,
                    member: Some(self.meta.clone().with_role(role)),
                },
            )
        };
        let inside = |(x, y): Point| {
            (window[0].0..=window[0].1).contains(&x) && (window[1].0..=window[1].1).contains(&y)
        };
        if ring.iter().copied().all(inside) {
            let points = ring.iter().copied().map(map).collect::<Result<Vec<_>>>()?;
            emit(
                Path2D::from_points(points, true)?,
                ElementRole::BoxBody,
                self.body.fill.clone(),
                self.body.stroke.clone(),
            )?;
        } else {
            if let Some(fill) = &self.body.fill {
                let mut face = ring.iter().map(|&(x, y)| [x, y]).collect::<Vec<_>>();
                for (axis, (a, b)) in window.into_iter().enumerate() {
                    face =
                        clip_polygon_axis(&clip_polygon_axis(&face, axis, a, true), axis, b, false);
                }
                if face.len() >= 3 && crate::numeric::binary::has_nonzero_area(&face)? {
                    let points = face
                        .iter()
                        .map(|&[x, y]| map((x, y)))
                        .collect::<Result<Vec<_>>>()?;
                    emit(
                        Path2D::from_points(points, true)?,
                        ElementRole::BoxBody,
                        Some(fill.clone()),
                        None,
                    )?;
                }
            }
            if let Some(stroke) = &self.body.stroke {
                let mut path = Path2D::new();
                for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    if let Some([start, end]) = clip_segment([a, b], window)? {
                        let (x, y) = map(start)?;
                        let (u, v) = map(end)?;
                        path = path.move_to(x, y)?.line_to(u, v)?;
                    }
                }
                if !path.is_empty() {
                    emit(path, ElementRole::BoxBody, None, Some(stroke.clone()))?;
                }
            }
        }
        if let Some(stroke) = &self.middle {
            if let Some([a, b]) = clip_segment(middle, window)? {
                emit(
                    Path2D::from_points([map(a)?, map(b)?], false)?,
                    ElementRole::MiddleLine,
                    None,
                    Some(stroke.clone()),
                )?;
            }
        }
        Ok(())
    }
}
