//! Equal-scale layout and canonical primary marks.
use super::PreparedEuler;
use crate::{
    builder::PlotDescription,
    data::{GroupKey, RawKey},
    elements::{
        model::LocalEditRecord,
        primary_emit::{apply_text_theme_override, with_mark_tag, PrimaryMarkTag},
        ElementRole as R, LayerSlot, MemberKey, Path2D,
    },
    layout::{
        fit::PlanError,
        interior::{MarkPayload, SelectedMarkPlan},
        Layout, PaintRole, PanelPath, PhysicalTextAlignment, PixelRect, Projection,
    },
    orchestrator::{
        elements_draw::{resolve_paint, resolve_stroke, translate_canonical_vector_path},
        registration::FamilyRef,
    },
    render::{
        backend::{with_clip, with_paint, Backend, PlacedText, Point2D, TextAnchor},
        geometry::{GeometryBox, GeometrySnapshot},
        vector::{CanonicalSvgPaint, CanonicalVectorPath, FrozenPath},
    },
    spec::{PlotMeasureContext, PlotRenderResult},
    style::{FillRule, Stroke, StyleOverride},
    text::{TextAppearance, TextDirection, TextRequestContext},
    theme::{color_from_rgb, AccentColors},
    Color, Error, Result,
};
use kurbo::{BezPath, PathSeg, Point, Shape};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct EulerPayload {
    height: f64,
    clip: PixelRect,
    paths: Vec<(PrimaryMarkTag, CanonicalVectorPath)>,
    labels: Vec<(PrimaryMarkTag, PlacedText)>,
}

impl EulerPayload {
    pub(crate) fn draw(&self, owner: &PanelPath, b: &mut dyn Backend) -> Result<()> {
        let dy = b.canvas_height().map_or(0., |h| h - self.height);
        with_paint(b, owner, PaintRole::Body, Some(LayerSlot::Primary), |b| {
            with_clip(b, self.clip, |b| {
                for (tag, path) in &self.paths {
                    crate::operation::check()?;
                    with_mark_tag(b, tag, |b| {
                        if dy == 0. {
                            b.draw_vector_path(path)
                        } else {
                            b.draw_vector_path(&translate_canonical_vector_path(path, 0., dy))
                        }
                    })?;
                }
                for (tag, text) in &self.labels {
                    if tag.role == R::DataLabel {
                        tag.clone().draw_label(b, text)?;
                    } else {
                        with_mark_tag(b, tag, |b| text.draw(b))?;
                    }
                }
                Ok(())
            })
        })
    }
}

// A uniform scan can miss all components, and the widest gap between
// vertex heights can be entirely empty. Pick a height crossed by a real
// edge, staying strictly between adjacent vertex heights to avoid tangency.
fn interior_scan(path: &BezPath) -> Option<f64> {
    let edges = || {
        path.segments().filter_map(|segment| match segment {
            PathSeg::Line(line) => Some(line),
            _ => None,
        })
    };
    let edge =
        edges().max_by(|a, b| (a.p1.y - a.p0.y).abs().total_cmp(&(b.p1.y - b.p0.y).abs()))?;
    let (mut low, mut high) = (edge.p0.y.min(edge.p1.y), edge.p0.y.max(edge.p1.y));
    let center = low.midpoint(high);
    for line in edges() {
        let y = line.p0.y;
        if y <= center {
            low = low.max(y);
        } else {
            high = high.min(y);
        }
    }
    let y = low.midpoint(high);
    (low < y && y < high).then_some(y)
}

// Scan across all rings, grouping adjacent x-monotone strips. A centroid
// may lie in a hole or between islands; a positive interior span cannot.
fn interior(path: &BezPath, sliced: bool) -> Result<Point> {
    let rect = path.bounding_box();
    let mut best = None;
    let mut cuts = Vec::new();
    let scans = (0..49).map(|i| rect.y0 + rect.height() * (f64::from(i) + 0.5) / 49.);
    for y in scans.chain(interior_scan(path)) {
        crate::operation::checkpoint()?;
        cuts.clear();
        for seg in path.segments() {
            let PathSeg::Line(l) = seg else { continue };
            if (l.p0.y > y) != (l.p1.y > y) {
                cuts.push(l.p0.x + (l.p1.x - l.p0.x) * ((y - l.p0.y) / (l.p1.y - l.p0.y)));
            }
        }
        cuts.sort_by(f64::total_cmp);
        let mut start = None;
        for (j, p) in cuts.chunks_exact(2).enumerate() {
            let x = *start.get_or_insert(p[0]);
            if cuts
                .get(j * 2 + 2)
                .is_some_and(|next| *next - p[1] <= 1e-12 * rect.width())
            {
                continue;
            }
            start = None;
            let point = Point::new(x.midpoint(p[1]), y);
            let mut radius = (p[1] - x) * 0.5;
            let current = best.map_or(0., |(v, _)| v);
            if radius <= current {
                continue;
            }
            for segment in path.segments() {
                let PathSeg::Line(line) = segment else {
                    continue;
                };
                let edge = line.p1 - line.p0;
                // The vertical edges of analytic slabs are internal seams.
                // Supplied polygon edges, including holes, all count.
                if sliced && edge.x == 0. {
                    continue;
                }
                let length = edge.hypot();
                if length == 0. {
                    continue;
                }
                let unit = edge / length;
                let distance = (point - line.p0).dot(unit).clamp(0., length);
                radius = radius.min(point.distance(line.p0 + unit * distance));
                if radius <= current {
                    break;
                }
            }
            if radius > current {
                best = Some((radius, point));
            }
        }
    }
    best.map(|(_, pt)| pt)
        .ok_or_else(|| Error::Data("no resolvable interior for Euler label".into()))
}

fn mark(prep: &PreparedEuler, role: R, i: usize, panel: &PanelPath) -> Result<PrimaryMarkTag> {
    let r = &prep.result;
    let (key, sm) = if role == R::Path {
        (
            r.set_keys().get(i).flatten().expect("set").clone(),
            &prep.boundary_members[i],
        )
    } else {
        (RawKey::Tuple(r.region_keys()[i].to_vec()), &r.members()[i])
    };
    let group = GroupKey::single(key);
    let member = MemberKey::aggregate(group.clone())?;
    let mut tag = PrimaryMarkTag::role(role)
        .with_group(Some(group))
        .with_member(member)
        .with_panel(panel.clone());
    tag.member_rows = if role == R::Path {
        prep.set_rows[i].clone()
    } else {
        prep.region_rows[i].clone()
    };
    tag.source_members = sm.clone().map(Arc::new);
    Ok(tag)
}

fn edit(chart: &PlotDescription, t: &PrimaryMarkTag) -> LocalEditRecord {
    crate::elements::ops::resolve_primary_mark_override(
        chart,
        None,
        t.role,
        None,
        None,
        None,
        t.group_key.as_ref(),
        t.member_key.as_ref(),
        t.panel_override.as_ref(),
    )
}

fn vector(
    path: Path2D,
    color: Color,
    outline: bool,
    rec: &LocalEditRecord,
    frame: &crate::coordinates::space::FrameContext<'_>,
    theme: &crate::theme::ResolvedTheme,
) -> Result<CanonicalVectorPath> {
    let tf = crate::coordinates::Transform2D::figure_px();
    let mut fill_color = rec
        .fill_color
        .as_ref()
        .and_then(crate::scales::ColorChannel::fixed_color)
        .unwrap_or(color.with_alpha(0.32));
    if let Some(a) = rec
        .fill_alpha
        .as_ref()
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
    {
        fill_color = fill_color.with_alpha(a);
    }
    fill_color = fill_color.with_alpha(fill_color.get_alpha() * rec.opacity.unwrap_or(1.));
    let fill = match &rec.fill {
        StyleOverride::Disabled => None,
        StyleOverride::Set(p) => Some(resolve_paint(p, &tf, frame, theme)?),
        StyleOverride::Inherited if outline => None,
        StyleOverride::Inherited => Some(CanonicalSvgPaint::Solid(fill_color)),
    };
    let stroke = if outline { &rec.stroke } else { &rec.outline };
    let stroke = match stroke {
        StyleOverride::Disabled => None,
        StyleOverride::Set(s) => Some(s.clone()),
        StyleOverride::Inherited => {
            let (col, width, alpha) = if outline {
                (&rec.line_color, rec.line_width, &rec.line_alpha)
            } else {
                (&rec.edge_color, rec.edge_width, &rec.edge_alpha)
            };
            let mut c = col
                .as_ref()
                .and_then(crate::scales::ColorChannel::fixed_color)
                .unwrap_or(color);
            let a = alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
                .unwrap_or(c.get_alpha());
            c = c.with_alpha(a * rec.opacity.unwrap_or(1.));
            let w = width.unwrap_or(if outline || col.is_some() { 1.65 } else { 0. });
            if w > 0. {
                let mut s = Stroke::new(c, w)?;
                if let Some(pattern) = &rec.line_pattern {
                    s = s.pattern(pattern.clone());
                }
                Some(s)
            } else {
                None
            }
        }
    }
    .map(|s| resolve_stroke(&s, &tf, frame, theme))
    .transpose()?;
    Ok(CanonicalVectorPath {
        contour: FrozenPath::marker(path),
        fill,
        stroke,
        fill_rule: rec.fill_rule.unwrap_or(FillRule::NonZero),
    })
}

fn region_color(prep: &PreparedEuler, index: usize, palette: &AccentColors) -> Result<Color> {
    let mut mix = [0u16; 3];
    let keys = &prep.result.region_keys()[index];
    for (i, key) in prep.result.set_keys().iter().enumerate() {
        if key.is_some_and(|k| keys.contains(k)) {
            let (r, g, b) = palette.color(i)?;
            for (sum, value) in mix.iter_mut().zip([r, g, b]) {
                *sum += u16::from(value);
            }
        }
    }
    let count = u16::try_from(keys.len()).expect("bounded set count");
    let [r, g, b] = mix.map(|sum| u8::try_from(sum / count).expect("mean channel"));
    Ok(color_from_rgb((r, g, b)))
}

#[expect(
    clippy::too_many_lines,
    reason = "place all tagged paths and labels in the same equal-scale frame"
)]
pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let FamilyRef::Euler(prep) = context.family()? else {
        return Err(Error::Render("Euler requires prepared semantics".into()).into());
    };
    let outer = context.assignment.local.body;
    let panel = context.registered.scope.panel_path();
    let (width, height) = context
        .assignment
        .local
        .dimensions
        .canvas_size()
        .layout_dimensions()?;
    let mut payload = EulerPayload {
        height,
        clip: outer,
        paths: Vec::new(),
        labels: Vec::new(),
    };
    let mut geometry = GeometrySnapshot::new();
    let base = request.typography.get_axes().get_tick_label();
    let line = base.get_font_size().max(10.) * 1.8;
    let note = if prep.note.is_empty() { 0. } else { line };
    let [(x0, x1), (y0, y1)] = prep.ranges;
    let scale =
        ((outer.width() - 16.) / (x1 - x0)).min((outer.height() - note - line - 16.) / (y1 - y0));
    if !scale.is_normal() || scale <= 0. {
        return Err(Error::Render("insufficient room for Euler diagram".into()).into());
    }
    let (cx, cy) = (
        outer.x0.midpoint(outer.x1),
        outer.y0.midpoint(outer.y1) + (note - line) * 0.5,
    );
    let (ox, oy) = (x0.midpoint(x1), y0.midpoint(y1));
    let map = |(x, y): (f64, f64)| (cx + scale * (x - ox), cy + scale * (y - oy));
    let (left, bottom) = map((x0, y0));
    let (right, top) = map((x1, y1));
    let projection = Projection::new(
        (x0, x1),
        (y0, y1),
        PixelRect::new(left, right, bottom, top).as_tuple(),
    );
    let frame =
        crate::coordinates::space::FrameContext::from_projection(&projection, width, height);
    let palette = AccentColors::resolve(request.marks.get_accents(), prep.result.set_keys().len())?;
    let mut label = |tag: PrimaryMarkTag,
                     text: &str,
                     (x, y): (f64, f64),
                     color: Option<Color>|
     -> std::result::Result<(), PlanError> {
        let rec = if tag.role == R::DataLabel {
            edit(chart, &tag)
        } else {
            LocalEditRecord::default()
        };
        let mut style = apply_text_theme_override(base, &rec);
        if let Some(c) = color {
            style.paint = c;
        }
        let plan = request.plan_text_quanta_scoped(
            text,
            TextAppearance::from(&style),
            i64::MAX,
            PhysicalTextAlignment::Center,
            "Euler label",
            TextDirection::LeftToRight,
            context.fit_scope(),
        )?;
        let text = PlacedText::middle(
            plan,
            Point2D::new(x, y),
            TextAnchor::Middle,
            rec.rotation.unwrap_or(0.),
        )?;
        geometry.text(text.placement, &text.plan, Some(outer))?;
        payload.labels.push((tag, text));
        Ok(())
    };
    if !prep.note.is_empty() {
        label(
            PrimaryMarkTag::chrome(),
            &prep.note,
            (cx, outer.y0 + line / 2.),
            None,
        )?;
    }
    let mut bounds = Vec::new();
    for (role, entries) in [(R::Polygon, &prep.paths), (R::Path, &prep.outlines)] {
        for (i, p, text) in entries {
            let outline = role == R::Path;
            let tag = mark(prep, role, *i, &panel)?;
            let rec = edit(chart, &tag);
            let color = if outline {
                color_from_rgb(palette.color(*i)?)
            } else {
                region_color(prep, *i, &palette)?
            };
            let path = Path2D::from_bez_checked(p, FillRule::NonZero)?.map_affine(|pt| {
                let (x, y) = map(pt);
                (x, height - y)
            });
            let rect = path.to_kurbo().bounding_box();
            let vector = vector(path, color, outline, &rec, &frame, request.theme)?;
            let margin = vector.stroke.as_ref().map_or(0., |s| s.width * 0.5);
            bounds.push(GeometryBox {
                left: rect.x0 - margin,
                right: rect.x1 + margin,
                bottom: height - rect.y1 - margin,
                top: height - rect.y0 + margin,
                weight: 1.,
            });
            payload.paths.push((tag, vector));
            if outline {
                let frac = (f64::from(u32::try_from(*i).unwrap()) + 0.5)
                    / f64::from(u32::try_from(prep.result.set_keys().len()).unwrap());
                label(
                    PrimaryMarkTag::chrome(),
                    text,
                    (outer.x0 + frac * outer.width(), outer.y1 - line / 2.),
                    Some(color),
                )?;
            } else if !text.is_empty() {
                let pt = interior(p, prep.result.boundaries().get_keyed_ellipses().is_some())?;
                label(
                    mark(prep, R::DataLabel, *i, &panel)?,
                    text,
                    map((pt.x, pt.y)),
                    None,
                )?;
            }
        }
    }
    for rect in bounds {
        geometry.record(Some(rect), Some(outer))?;
    }
    let layout = Layout {
        projection,
        ..Layout::envelope(outer)
    };
    let mut result = PlotRenderResult::new(layout, None).with_self_managed_decorations();
    result.marks = Some(Arc::new(SelectedMarkPlan {
        payload: MarkPayload::Euler(payload),
        geometry,
    }));
    Ok(result)
}
