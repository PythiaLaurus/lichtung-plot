//! Window/break clipping, nonlinear edge tracing, legend guides, and mark emission
//! shared across `Area`, `Ribbon`, and `FillBetween`.

use std::sync::Arc;

use crate::numeric::binary::has_nonzero_area;

use super::{AxisCurve, FillSpan, PreparedFill};
use crate::alpha::marks::fill_style;
use crate::alpha::AlphaUnitKind;
use crate::builder::PlotDescription;
use crate::coordinates::scale::clip_polygon_axis as clip;
use crate::data::{
    source::{collect_source, push_source},
    DataRole, DataValue, SourceMembers, SourceRows,
};
use crate::decorations::legend::{source::FillRole, GuideSourceKey};
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::layout::interior::{MarkPayload, MeasuredCoordinateMarks, SelectedMarkPlan};
use crate::layout::{Layout, PixelRect, Projection};
use crate::orchestrator::registration::{CategoricalBinding, FamilyRef, PlotRegistration};
use crate::plots::PlotKind;
use crate::render::backend::{with_clip, Backend, FillStyle, Point2D};
use crate::spec::PlotMeasureContext;
use crate::theme::{AccentColors, CategoryColors, DataFillTheme, ResolvedTheme};
use crate::{Error, Result};

fn fill_theme(kind: PlotKind, theme: &crate::theme::MarkTheme) -> &DataFillTheme {
    match kind {
        PlotKind::Ribbon => theme.get_fills().get_bands().get_line_band(),
        _ => theme.get_fills().get_densities().get_density_area(),
    }
}

const fn fill_role(kind: PlotKind) -> FillRole {
    match kind {
        PlotKind::Ribbon => FillRole::LineBand,
        _ => FillRole::DensityArea,
    }
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = registered
        .map(|reg| reg.family.as_ref())
        .and_then(|family| match family {
            FamilyRef::Fills { marks, .. } => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("fills intrinsic requires root-prepared marks".into()))?;
    let mut outset = (0.0_f64, 0.0_f64);
    let base = fill_theme(chart.kind(), &theme.marks).backend_style((0, 0, 0));
    for group in &prepared.groups {
        if group.spans.is_empty() {
            continue;
        }
        let ink = crate::render::geometry::rectangular_fill_ink_outset(&fill_style(
            group.fill_alpha,
            base.clone(),
        ))?;
        outset = (outset.0.max(ink.0), outset.1.max(ink.1));
    }
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() {
            outset.0
        } else {
            0.0
        },
        if raw_windows[1].is_none() {
            outset.1
        } else {
            0.0
        },
    ))
}

fn band_color(
    accents: &AccentColors,
    horizon: &super::HorizonResult,
    band: super::horizon::Band,
) -> Result<(u8, u8, u8)> {
    let (red, green, blue) = accents.color(usize::from(band.negative))?;
    let count = u32::try_from(horizon.spec.bands).expect("validated layer count");
    let level = u32::try_from(band.index + 1).expect("validated layer");
    let tint = |channel: u8| {
        let value = u32::from(channel);
        u8::try_from(value + (255 - value) * 2 * (count - level) / (3 * count))
            .expect("convex tint")
    };
    Ok((tint(red), tint(green), tint(blue)))
}

impl PreparedFill {
    pub(crate) fn guides(
        &self,
        chart: &PlotDescription,
        binding: &CategoricalBinding,
        theme: &ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        if let Some(h) = &self.horizon {
            use crate::decorations::legend::{source::LiteralDomain, GuideEntryIdentity};
            let mut out = Vec::new();
            if h.band_width == 0. {
                return Ok(out);
            }
            let accents = AccentColors::resolve(theme.marks.get_accents(), 2)?;
            let base = if chart
                .bar_baseline_spec()
                .is_some_and(|b| b.get_values().is_some())
            {
                String::from("per row")
            } else {
                h.observations[0].baseline.to_string()
            };
            let unit = h.unit.as_ref().map_or("", crate::units::Unit::expression);
            let delta = h
                .difference_unit
                .as_ref()
                .map_or("", crate::units::Unit::expression);
            for negative in [false, true] {
                let sign = if !negative {
                    "+"
                } else if h.spec.negative == super::HorizonNegative::Below {
                    "− below"
                } else {
                    "− mirrored"
                };
                let label = format!("{sign}: {} {delta}/band; base {base} {unit}", h.band_width);
                let color = band_color(
                    &accents,
                    h,
                    super::horizon::Band {
                        negative,
                        index: h.spec.bands - 1,
                    },
                )?;
                out.push(
                    GuideSourceKey::literal(
                        GuideEntryIdentity::horizon(label.trim())?,
                        LiteralDomain::Horizon,
                    )
                    .with_fill(
                        fill_theme(chart.kind(), &theme.marks),
                        color,
                        fill_role(chart.kind()),
                    ),
                );
            }
            return Ok(out);
        }
        if chart.hue_col().is_none() {
            return Ok(Vec::new());
        }
        let colors = binding.resolve(binding.values(), theme, operation)?;
        let theme_fill = fill_theme(chart.kind(), &theme.marks);
        let role = fill_role(chart.kind());
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for group in &self.groups {
            let Some(hue) = &group.hue_key else {
                continue;
            };
            let token = hue.token();
            if !seen.insert(token.to_owned()) {
                continue;
            }
            let color = colors.color(token)?;
            let style = fill_style(group.fill_alpha, theme_fill.backend_style(color));
            push_source(
                &mut out,
                GuideSourceKey::hue_only(chart.point_legend_identity(token)?)?
                    .with_fill_style(style, false, role),
            )?;
        }
        Ok(out)
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let theme_fill = fill_theme(chart.kind(), &theme.marks);
        let color = AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
        let unit_kind = if chart.hue_col().is_some() || chart.group_col().is_some() {
            AlphaUnitKind::Series
        } else {
            AlphaUnitKind::Single
        };
        for group in &self.groups {
            let unit = if unit_kind == AlphaUnitKind::Single {
                AlphaUnit::Single
            } else {
                AlphaUnit::series(chart, Some(&group.identity))?
            };
            guide.fill(
                AlphaGlyphRole::Fill,
                unit_kind,
                unit,
                group.fill_alpha,
                theme_fill.backend_style(color),
                false,
            )?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct FillPayload {
    clip: PixelRect,
    lines: Vec<(
        Vec<Point2D>,
        crate::render::backend::LineStyle,
        PrimaryMarkTag,
    )>,
    faces: Vec<(Vec<Point2D>, FillStyle, PrimaryMarkTag)>,
}

impl FillPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |b| {
            for (points, face_style, tag) in &self.faces {
                with_mark_tag(b, tag, |b| b.draw_polygon(points, face_style))?;
            }
            for (points, style, tag) in &self.lines {
                with_mark_tag(b, tag, |b| b.draw_line(points, style))?;
            }
            Ok(())
        })
    }
}

fn clip_axis_bounds(
    face: &[[f64; 2]],
    axis: usize,
    disp_min: f64,
    disp_max: f64,
    curve: Option<&AxisCurve>,
) -> Result<Vec<[f64; 2]>> {
    if face.is_empty() {
        return Ok(Vec::new());
    }
    let Some(curve) = curve else {
        return Ok(clip(
            &clip(face, axis, disp_min, true),
            axis,
            disp_max,
            false,
        ));
    };
    let mut src_lo = f64::INFINITY;
    let mut src_hi = f64::NEG_INFINITY;
    for pt in face {
        src_lo = src_lo.min(pt[axis]);
        src_hi = src_hi.max(pt[axis]);
    }
    let (d_lo, d_hi) = curve.map.convert_interval((src_lo, src_hi))?;
    if d_hi <= disp_min || d_lo >= disp_max {
        return Ok(Vec::new());
    }
    let (lower, upper) = if curve.map.is_decreasing() {
        (src_hi, src_lo)
    } else {
        (src_lo, src_hi)
    };
    let left = if disp_min <= d_lo {
        lower
    } else {
        curve.inverse.convert(disp_min)?
    };
    let right = if disp_max >= d_hi {
        upper
    } else {
        curve.inverse.convert(disp_max)?
    };
    let (c_min, c_max) = (left.min(right), left.max(right));
    Ok(clip(&clip(face, axis, c_min, true), axis, c_max, false))
}

fn project_face(
    face: &[[f64; 2]],
    projection: &Projection,
    chart: &PlotDescription,
    prepared: &PreparedFill,
    in_source_space: bool,
) -> Result<Vec<Point2D>> {
    let pred_curve = in_source_space
        .then_some(prepared.pred_curve.as_ref())
        .flatten();
    let resp_curve = in_source_space
        .then_some(prepared.resp_curve.as_ref())
        .flatten();
    let project = |[p, r]: [f64; 2]| -> Result<Point2D> {
        let p = pred_curve.map_or(Ok(p), |c| c.map.convert(p))?;
        let r = resp_curve.map_or(Ok(r), |c| c.map.convert(r))?;
        let [px, py] = prepared.to_physical(p, r);
        let (sx, sy) = projection.try_project(px, py)?;
        Ok(Point2D::new(sx, sy))
    };
    let nonlinear = projection.has_custom_coordinates()
        || chart.x_axis_spec().scale.is_nonlinear()
        || chart.y_axis_spec().scale.is_nonlinear()
        || pred_curve.is_some()
        || resp_curve.is_some();
    if !nonlinear {
        return collect_source(face.iter().copied().map(project));
    }
    let mut out = Vec::new();
    // The zero reference is an open segment. Filled polygons close at the first point.
    let (mut a, edges) = if face.len() == 2 {
        (face[0], &face[1..])
    } else {
        (*face.last().expect("nonempty face"), face)
    };
    let mut pa = project(a)?;
    if face.len() == 2 {
        push_source(&mut out, pa)?;
    }
    for &b in edges {
        let pb = project(b)?;
        let mut pending = vec![(a, pa, b, pb, 0_u8)];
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

pub(super) fn collect_role_values(
    source: &PlotDescription,
    layer: &crate::elements::ElementRef,
) -> Vec<DataValue> {
    let originals = source.primary_layer_data(&layer.declaration());
    let mut roles = Vec::new();
    let wanted: &[DataRole] = match source.kind() {
        PlotKind::Horizon | PlotKind::Area => &[
            DataRole::X,
            DataRole::Value,
            DataRole::Baseline,
            DataRole::Group,
            DataRole::Hue,
        ],
        PlotKind::Ribbon => &[
            DataRole::X,
            DataRole::Lower,
            DataRole::Upper,
            DataRole::Where,
            DataRole::Group,
            DataRole::Hue,
        ],
        PlotKind::FillBetween => &[
            DataRole::X,
            DataRole::First,
            DataRole::Second,
            DataRole::Where,
            DataRole::Group,
            DataRole::Hue,
        ],
        _ => &[DataRole::X],
    };
    for &role in wanted {
        if let Ok(value) = crate::data::select_value(&originals, role.into()) {
            roles.push(value);
        }
    }
    roles
}

fn span_source_members(
    role_values: &[DataValue],
    span: &FillSpan,
) -> Result<Option<SourceMembers>> {
    if role_values.is_empty() {
        return Ok(None);
    }
    let refs: Vec<&DataValue> = role_values.iter().collect();
    Ok(Some(SourceMembers::from_slots(&refs, span.parent_slots)?))
}

#[expect(
    clippy::too_many_lines,
    reason = "measures polygons across physical windows and dual axis breaks with full member tagging"
)]
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let FamilyRef::Fills { marks, .. } = context.family()? else {
        return Err(Error::Render("missing prepared fill marks".into()).into());
    };
    let theme_fill = fill_theme(chart.kind(), &request.marks);
    let accents = AccentColors::resolve(
        request.marks.get_accents(),
        if marks.horizon.is_some() { 2 } else { 1 },
    )?;
    let accent = accents.color(0)?;
    let cat_colors: Option<Arc<CategoryColors>> = if chart.hue_col().is_some() {
        let binding = context
            .registered
            .categorical
            .as_ref()
            .expect("fill hue colors");
        Some(binding.resolve(
            binding.values(),
            request,
            context.data()?.source_resources(),
        )?)
    } else {
        None
    };

    let projection = &layout.projection;
    let layer = crate::orchestrator::science::primary(
        context.registered,
        &context.registered.scope.panel_path(),
    )?;
    let role_values = collect_role_values(context.registered.source, &layer);

    let mut payload = FillPayload {
        clip: projection.panel_box(),
        lines: Vec::new(),
        faces: Vec::new(),
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let panel = crate::render::backend::validate_clip_region(payload.clip)?.panel();

    let [pred_side, resp_side] = marks.physical_sides();
    let phys_ranges = context.assignment.local.ranges().expect("fill axes");
    let phys_breaks = [projection.x_breaks(), projection.y_breaks()];
    let pred_segs = crate::coordinates::FloatingAxis::sample_varying_segments(
        phys_ranges[pred_side],
        phys_breaks[pred_side],
    );
    let resp_segs = crate::coordinates::FloatingAxis::sample_varying_segments(
        phys_ranges[resp_side],
        phys_breaks[resp_side],
    );
    let role = marks.element_role();
    let source_rows = chart.source_row_map();

    if let Some(h) = &marks.horizon {
        let reference = request
            .marks
            .get_strokes()
            .get_references()
            .get_estimate_reference()
            .backend_style();
        let mut line = |points: Vec<Point2D>, tag: PrimaryMarkTag| -> Result<()> {
            geometry.line(&points, &reference, Some(panel))?;
            push_source(&mut payload.lines, (points, reference.clone(), tag))
        };
        if resp_segs.iter().any(|&(lo, hi)| lo <= 0. && hi >= 0.) {
            for &(lo, hi) in &pred_segs {
                let points = project_face(&[[lo, 0.], [hi, 0.]], projection, chart, marks, false)?;
                line(
                    points,
                    PrimaryMarkTag::role(crate::elements::ElementRole::ReferenceLine),
                )?;
            }
        }
        for &(p, r, slot, band) in &marks.caps {
            crate::operation::check()?;
            if pred_segs.iter().any(|&(lo, hi)| lo <= p && p <= hi)
                && resp_segs.iter().any(|&(lo, hi)| lo <= r && r <= hi)
            {
                let [x, y] = marks.to_physical(p, r);
                let (x, y) = projection.try_project(x, y)?;
                let group = crate::elements::ops::primary_row_group_key(chart, slot);
                let mut key = crate::elements::MemberKey::level(band.key(h))?;
                if let Some(g) = &group {
                    key = key.group(g.clone());
                }
                let refs = role_values.iter().collect::<Vec<_>>();
                let tag = PrimaryMarkTag::role(role)
                    .with_source_members(Arc::new(SourceMembers::from_slots(&refs, [slot])?))
                    .with_group(group)
                    .with_member(key)
                    .with_row(
                        chart.observation_slot(slot),
                        source_rows.and_then(|ids| ids.get(slot)),
                    );
                let reversed = if resp_side == 1 {
                    chart.y_axis_spec().reversed
                } else {
                    chart.x_axis_spec().reversed
                };
                let sign = if reversed {
                    -band.direction(h)
                } else {
                    band.direction(h)
                };
                let wing = |offset| {
                    if resp_side == 1 {
                        Point2D::new(x + offset, y + sign * 4.)
                    } else {
                        Point2D::new(x - sign * 4., y + offset)
                    }
                };
                line(vec![wing(-3.), Point2D::new(x, y), wing(3.)], tag)?;
            }
        }
    }
    for group in &marks.groups {
        let color = if let (Some(colors), Some(hue)) = (&cat_colors, &group.hue_key) {
            colors.color(hue.token())?
        } else {
            accent
        };
        let face_style = fill_style(group.fill_alpha, theme_fill.backend_style(color));

        for span in &group.spans {
            crate::operation::check()?;
            let explicit_ids = source_rows
                .map(|ids| -> Result<[usize; 2]> {
                    Ok([
                        ids.get(span.parent_slots[0]).ok_or_else(|| {
                            Error::Render("fill span endpoint outside source rows".into())
                        })?,
                        ids.get(span.parent_slots[1]).ok_or_else(|| {
                            Error::Render("fill span endpoint outside source rows".into())
                        })?,
                    ])
                })
                .transpose()?;
            let seg_keys = explicit_ids.unwrap_or_else(|| {
                [
                    chart.observation_slot(span.parent_slots[0]),
                    chart.observation_slot(span.parent_slots[1]),
                ]
            });
            let mut segment = if let (Some(band), Some(h)) = (span.band, &marks.horizon) {
                crate::elements::MemberKey::level(band.key(h))?
            } else {
                crate::elements::MemberKey::segment(seg_keys[0], seg_keys[1])?
            };
            let band_style = if let (Some(band), Some(h)) = (span.band, &marks.horizon) {
                Some(fill_style(
                    group.fill_alpha,
                    theme_fill.backend_style(band_color(&accents, h, band)?),
                ))
            } else {
                None
            };
            let face_style = band_style.as_ref().unwrap_or(&face_style);
            if let Some(group_key) = &group.key {
                segment = segment.group(group_key.clone());
            }
            let mut tag = PrimaryMarkTag::role(role)
                .with_group(group.key.clone())
                .with_member(segment);
            if span.band.is_some() {
                tag.source_span = Some(span.parent_slots);
            }
            if let Some(members) = span_source_members(&role_values, span)? {
                tag.source_members = Some(Arc::new(members));
            }
            if let Some(ids) = explicit_ids {
                tag.member_rows = Some(Arc::new(SourceRows::new(ids)?));
            }

            let (base_face, in_source) = match &span.source_face {
                Some(src) => (src.as_slice(), true),
                None => (span.display_face.as_slice(), false),
            };

            for &(p_min, p_max) in &pred_segs {
                let p_clipped = clip_axis_bounds(
                    base_face,
                    0,
                    p_min,
                    p_max,
                    in_source.then_some(marks.pred_curve.as_ref()).flatten(),
                )?;
                if !has_nonzero_area(&p_clipped)? {
                    continue;
                }
                for &(r_min, r_max) in &resp_segs {
                    let face = clip_axis_bounds(
                        &p_clipped,
                        1,
                        r_min,
                        r_max,
                        in_source.then_some(marks.resp_curve.as_ref()).flatten(),
                    )?;
                    if !has_nonzero_area(&face)? {
                        continue;
                    }
                    let points = project_face(&face, projection, chart, marks, in_source)?;
                    geometry.polygon(&points, face_style, Some(panel))?;
                    push_source(
                        &mut payload.faces,
                        (points, face_style.clone(), tag.clone()),
                    )?;
                }
            }
        }
    }

    Ok(MeasuredCoordinateMarks::new(Arc::new(SelectedMarkPlan {
        payload: MarkPayload::Fills(payload),
        geometry,
    })))
}
