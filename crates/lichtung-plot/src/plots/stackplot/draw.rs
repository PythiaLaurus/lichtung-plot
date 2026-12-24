//! Clip supported faces before projection. Synthetic clip vertices stay here.
use super::PreparedStack;
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, push_source},
        GroupKey, SourceRows,
    },
    decorations::legend::{source::FillRole, GuideSourceKey},
    elements::{
        primary_emit::{with_mark_tag, PrimaryMarkTag},
        ElementRole,
    },
    layout::{
        interior::{MarkPayload, MeasuredCoordinateMarks, SelectedMarkPlan},
        Layout, PixelRect,
    },
    orchestrator::registration::{CategoricalBinding, FamilyRef},
    render::backend::{with_clip, Backend, FillStyle, Point2D},
    spec::PlotMeasureContext,
    Error, Result,
};
use std::sync::Arc;

fn style(rgb: (u8, u8, u8)) -> FillStyle {
    FillStyle::new(
        crate::theme::color_from_rgb(rgb),
        crate::Color::TRANSPARENT,
        0.,
    )
}

impl PreparedStack {
    fn strip(&self, index: usize, xmin: f64, xmax: f64) -> Result<Vec<[f64; 2]>> {
        let span = &self.result.spans()[index];
        let (a, b) = (&span.left, &span.right);
        let lo = a.x.min(b.x);
        let hi = a.x.max(b.x);
        if hi <= xmin || lo >= xmax {
            return Ok(Vec::new());
        }
        // Intersect in display units first: a padded window may extend
        // outside the inverse map's domain. Clip the linear face in the
        // authored coordinates before applying either unit or axis maps.
        let ([u, v], xmin, xmax) = if let Some(curve) = &self.curve {
            let [u, v] = curve.intervals[index];
            let (lower, upper) = if curve.map.is_decreasing() {
                (v, u)
            } else {
                (u, v)
            };
            let left = if xmin <= lo {
                lower
            } else {
                curve.inverse.convert(xmin)?
            };
            let right = if xmax >= hi {
                upper
            } else {
                curve.inverse.convert(xmax)?
            };
            ([u, v], left.min(right), left.max(right))
        } else {
            ([a.x, b.x], xmin, xmax)
        };
        let quad = [[u, a.start], [v, b.start], [v, b.end], [u, a.end]];
        Ok(clip(&clip(&quad, 0, xmin, true), 0, xmax, false))
    }

    pub(crate) fn guides(
        &self,
        chart: &PlotDescription,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        let colors = binding.resolve(binding.values(), theme, operation)?;
        collect_source(self.levels.iter().map(|level| {
            let token = level.token();
            Ok(
                GuideSourceKey::hue_only(chart.point_legend_identity(token)?)?.with_fill_style(
                    style(colors.color(token)?),
                    false,
                    FillRole::StackArea,
                ),
            )
        }))
    }
}

#[derive(Debug)]
pub(crate) struct StackPayload {
    clip: PixelRect,
    faces: Vec<(Vec<Point2D>, FillStyle, PrimaryMarkTag)>,
}

impl StackPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |b| {
            for (points, face_style, tag) in &self.faces {
                with_mark_tag(b, tag, |b| b.draw_polygon(points, face_style))?;
            }
            Ok(())
        })
    }
}

fn clip(points: &[[f64; 2]], side: usize, bound: f64, lower: bool) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let Some(mut a) = points.last().copied() else {
        return out;
    };
    for &b in points {
        let inside = |p: [f64; 2]| {
            if lower {
                p[side] >= bound
            } else {
                p[side] <= bound
            }
        };
        if inside(a) != inside(b) {
            let mut p = a;
            p[side] = bound;
            let width = b[side] - a[side];
            let t = if width.is_finite() {
                (bound - a[side]) / width
            } else {
                (bound * 0.5 - a[side] * 0.5) / (b[side] * 0.5 - a[side] * 0.5)
            };
            p[1 - side] = crate::numeric::binary::lerp(a[1 - side], b[1 - side], t);
            out.push(p);
        }
        if inside(b) {
            out.push(b);
        }
        a = b;
    }
    out
}

// Trace the data-space edge, including vertical closures, through the actual
// coordinate mapping. Straight projected edges need no tessellation.
fn project_face(
    face: &[[f64; 2]],
    projection: &crate::layout::Projection,
    chart: &PlotDescription,
    curve: Option<&super::StackCurve>,
) -> Result<Vec<Point2D>> {
    let project = |[x, y]: [f64; 2]| {
        let x = curve.map_or(Ok(x), |c| c.map.convert(x))?;
        let [px, py] = chart.payload.axis_order.pair([x, y]);
        let (px, py) = projection.try_project(px, py)?;
        Ok(Point2D::new(px, py))
    };
    let nonlinear = projection.has_custom_coordinates()
        || chart.x_axis_spec().scale.is_nonlinear()
        || chart.y_axis_spec().scale.is_nonlinear();
    if !nonlinear && curve.is_none() {
        return collect_source(face.iter().copied().map(project));
    }
    let mut out = Vec::new();
    let mut a = *face.last().expect("nonempty face");
    let mut pa = project(a)?;
    for &b in face {
        let pb = project(b)?;
        let mut pending = vec![(a, pa, b, pb, 0)];
        while let Some((u, start, v, end, depth)) = pending.pop() {
            let mid = [u[0].midpoint(v[0]), u[1].midpoint(v[1])];
            let center = project(mid)?;
            let error =
                (center.x - start.x.midpoint(end.x)).hypot(center.y - start.y.midpoint(end.y));
            if depth < 12 && (depth < 1 || error > 0.25) {
                pending.push((mid, center, v, end, depth + 1));
                pending.push((u, start, mid, center, depth + 1));
            } else {
                push_source(&mut out, end)?;
            }
        }
        a = b;
        pa = pb;
    }
    Ok(out)
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let FamilyRef::Stackplot(marks) = context.family()? else {
        return Err(Error::Render("missing prepared stack".into()).into());
    };
    let binding = context
        .registered
        .categorical
        .as_ref()
        .expect("stack colors");
    let colors = binding.resolve(
        binding.values(),
        request,
        context.data()?.source_resources(),
    )?;
    let styles = marks
        .levels
        .iter()
        .map(|k| Ok((k.raw_key(), style(colors.color(k.token())?))))
        .collect::<Result<std::collections::HashMap<_, _>>>()?;
    let projection = &layout.projection;
    let layer = crate::orchestrator::science::primary(
        context.registered,
        &context.registered.scope.panel_path(),
    )?;
    let relations = marks.result.relations(context.registered.source, &layer)?;
    let mut payload = StackPayload {
        clip: projection.panel_box(),
        faces: Vec::new(),
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let panel = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let order = chart.payload.axis_order;
    let [x, y] = order.pair(context.assignment.local.ranges().expect("stack axes"));
    let [xb, yb] = order.pair([projection.x_breaks(), projection.y_breaks()]);
    let xs = crate::coordinates::FloatingAxis::sample_varying_segments(x, xb);
    let ys = crate::coordinates::FloatingAxis::sample_varying_segments(y, yb);
    for (i, span) in marks.result.spans().iter().enumerate() {
        crate::operation::check()?;
        let (a, b) = (&span.left, &span.right);
        if a.thickness == 0. && b.thickness == 0. {
            continue;
        }
        let rows = span.members.map(|i| {
            let obs = &marks.result.observations()[i];
            obs.id.unwrap_or(obs.slot)
        });
        let group = GroupKey::single(span.series.clone());
        let segment = crate::elements::MemberKey::segment(rows[0], rows[1])?.group(group.clone());
        let mut tag = PrimaryMarkTag::role(ElementRole::Area)
            .with_group(Some(group))
            .with_member(segment);
        tag.source_members = Some(Arc::new(relations.members(span)?));
        tag.member_rows = Some(Arc::new(SourceRows::new(rows)?));
        for &(xmin, xmax) in &xs {
            let strip = marks.strip(i, xmin, xmax)?;
            if strip.is_empty() {
                continue;
            }
            for &(ymin, ymax) in &ys {
                let face = clip(&clip(&strip, 1, ymin, true), 1, ymax, false);
                if face.len() < 3 {
                    continue;
                }
                let points = project_face(&face, projection, chart, marks.curve.as_ref())?;
                let face_style = styles[&span.series].clone();
                geometry.polygon(&points, &face_style, Some(panel))?;
                push_source(&mut payload.faces, (points, face_style, tag.clone()))?;
            }
        }
    }
    Ok(MeasuredCoordinateMarks::new(Arc::new(SelectedMarkPlan {
        payload: MarkPayload::Stackplot(payload),
        geometry,
    })))
}
