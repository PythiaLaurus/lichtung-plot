//! Resolve derived marks from the two winning scientific projections. The
//! band is clipped to the context's visible pieces; links use the common frame.
use super::{Canvas, ZoomRegion};
use crate::{
    canvas::{CanvasScope, OwnedCanvasPlan},
    coordinates::{scale::split_segment_by_breaks, space::FrameContext, Transform2D},
    decorations::plan::MeasuredPlotPlan,
    elements::{
        drawn::DrawnEntry, ConnectorSpec, ElementInfo, ElementMount, ElementQuery, ElementRef,
        ElementRole, ElementScope, GeometryKind, OccurrenceIdentity, Path2D, PickedElement,
    },
    layout::{fit, PaintRole, PanelPath, PixelRect, Projection},
    orchestrator::{
        elements_draw::{replay_draw_ops, resolve_stroke, DrawOp},
        insets::{
            clip_for_inset,
            source::{canvas_breaks, zoom_window},
        },
    },
    render::{
        backend::{with_paint, Backend},
        vector::{CanonicalSvgPaint, CanonicalVectorPath},
    },
    style::{FillRule, LineCap, LineJoin, Stroke},
    theme::{ResolvedTheme, StrokeTheme},
    Error, Result,
};

fn reference(owner: &OccurrenceIdentity, region: &ZoomRegion, index: usize) -> ElementRef {
    let birth = &region.marks[index];
    let role = if index == 0 {
        ElementRole::ReferenceBand
    } else {
        ElementRole::Connector
    };
    ElementScope {
        root: &owner.root,
        ancestors: &owner.ancestors,
        placement: &owner.placement,
        declaring_panel: &owner.declaring_panel,
        active_panel: &owner.declaring_panel,
    }
    .declaration(
        ElementMount::Component(birth.clone()),
        None,
        birth,
        role,
        None,
        None,
    )
}

fn geometry(role: ElementRole) -> Vec<GeometryKind> {
    vec![if role == ElementRole::ReferenceBand {
        GeometryKind::Polygon
    } else {
        GeometryKind::Path
    }]
}

impl Canvas {
    fn zoom_marks<'a>(
        &'a self,
        owner: &'a OccurrenceIdentity,
    ) -> impl Iterator<Item = ElementRef> + 'a {
        self.zoom_regions.iter().flat_map(move |region| {
            let start = usize::from(!region.show_region);
            let end = if region.connectors { 3 } else { 1 };
            (start..end).map(move |index| reference(owner, region, index))
        })
    }

    pub(in crate::canvas) fn query_zoom_marks(
        &self,
        owner: &OccurrenceIdentity,
        query: &ElementQuery,
        out: &mut Vec<ElementRef>,
    ) -> Result<()> {
        for mark in self.zoom_marks(owner) {
            crate::operation::check()?;
            if query.matches(&mark, None) {
                fit::reserve_growth(out, 1, "Canvas zoom marks")?;
                out.push(mark);
            }
        }
        Ok(())
    }

    pub(in crate::canvas) fn zoom_mark_info(
        &self,
        owner: &OccurrenceIdentity,
        mark: &ElementRef,
    ) -> Option<ElementInfo> {
        let order = self.zoom_marks(owner).position(|r| r == *mark)?;
        Some(ElementInfo {
            reference: mark.clone(),
            parent: None,
            role: mark.role(),
            name: None,
            order,
            panel: owner.declaring_panel.clone(),
            occurrence: None,
            geometry_kinds: geometry(mark.role()),
            axis: None,
            side: None,
            visible: true,
            selection: None,
            group_keys: Vec::new(),
            group_dimensions: Vec::new(),
            member_kinds: Vec::new(),
            editable_fields: Vec::new(),
            data_roles: Vec::new(),
        })
    }
}

fn measured<'a>(
    canvas: &Canvas,
    mut plan: &'a OwnedCanvasPlan,
    path: &PanelPath,
) -> Result<&'a MeasuredPlotPlan> {
    let indices = canvas.plot_indices(path)?;
    let (&anchor, parents) = indices.split_last().expect("nonempty zoom path");
    let missing = || Error::Render(format!("missing measured zoom panel {path:?}").into());
    for &index in parents {
        plan = &plan
            .nested
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(missing)?
            .content;
    }
    plan.plots
        .iter()
        .find(|p| p.anchor.0 == anchor)
        .map(|p| p.plot.as_ref())
        .ok_or_else(missing)
}

pub(in crate::canvas) fn paint(
    scope: CanvasScope<'_, '_>,
    plan: &OwnedCanvasPlan,
    size: (f64, f64),
    level_clip: PixelRect,
    backend: &mut dyn Backend,
) -> Result<()> {
    let Some(clip) = clip_for_inset(plan.content_box, level_clip) else {
        return Ok(());
    };
    let canvas = scope.canvas();
    let owner = OccurrenceIdentity {
        root: scope.canvas_root_id().clone(),
        ancestors: scope.ancestors().clone(),
        placement: canvas.placements.root_id.clone(),
        declaring_panel: scope.prefix_path(),
    };
    let frame = FrameContext::local_only(size.0, size.1);
    for region in canvas.zoom_regions.iter() {
        crate::operation::check()?;
        if !region.show_region && !region.connectors {
            continue;
        }
        let context = measured(canvas, plan, &region.context)?;
        let zoom = measured(canvas, plan, &region.zoom)?;
        let parent = scope.root.plot(&context.plot_id)?;
        let projection = &context.result.layout.projection;
        let source = zoom_window(scope.root, context, zoom, region.source_window.as_ref())
            .map_err(|e| {
                e.with_prefix(&format!("zoom {:?} -> {:?}", region.context, region.zoom))
            })?;
        let Some(visible) = clip_for_inset(source, projection.panel_box()) else {
            continue;
        };
        let theme = &parent.appearance;
        let strokes = theme.marks().get_strokes();
        let mut emit = |index, ops| {
            capture(
                scope,
                reference(&owner, region, index),
                size.1,
                ops,
                backend,
            )
        };
        if region.show_region {
            let mut ops = vec![DrawOp::BeginRectClip(projection.panel_box())];
            let broken = break_clips(projection, size.1, &mut ops)?;
            let color = strokes
                .get_references()
                .get_estimate_reference()
                .get_color();
            let fill = color.alpha(color.get_alpha() * 0.15)?;
            let rect = Path2D::rect(
                source.x0,
                size.1 - source.y1,
                source.width(),
                source.height(),
            )?;
            ops.push(vector(
                &rect,
                Some(fill),
                strokes.get_references().get_point_interval_reference(),
                &frame,
                theme,
            )?);
            for _ in 0..=broken {
                ops.push(DrawOp::EndClip);
            }
            emit(0, ops)?;
        }
        if region.connectors {
            let target = zoom.result.layout.projection.panel_box();
            for (i, [(x, y), (u, v)]) in links(projection.panel_box(), visible, target)
                .into_iter()
                .enumerate()
            {
                let path =
                    ConnectorSpec::projected_path((x, size.1 - y), (u, size.1 - v), None, 0., 0.)
                        .map_err(|e| {
                        e.with_prefix(&format!(
                            "zoom connector {:?} -> {:?}",
                            region.context, region.zoom
                        ))
                    })?;
                let line = vector(
                    &path,
                    None,
                    strokes.get_connectors().get_dumbbell_connector(),
                    &frame,
                    theme,
                )?;
                emit(
                    i + 1,
                    vec![DrawOp::BeginRectClip(clip), line, DrawOp::EndClip],
                )?;
            }
        }
    }
    Ok(())
}

fn vector(
    path: &Path2D,
    fill: Option<crate::Color>,
    style: &StrokeTheme,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<DrawOp> {
    let stroke = Stroke::new(style.get_color(), f64::from(style.get_width()))?
        .pattern(style.get_pattern())
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    Ok(DrawOp::Path(CanonicalVectorPath {
        contour: path.clone().into(),
        fill: fill.map(CanonicalSvgPaint::Solid),
        fill_rule: FillRule::NonZero,
        stroke: Some(resolve_stroke(
            &stroke,
            &Transform2D::figure_px(),
            frame,
            theme,
        )?),
    }))
}

// Orthogonal clip paths keep storage linear in the number of breaks and
// avoid painting artificial outlines at the cut edges.
fn break_clips(projection: &Projection, height: f64, ops: &mut Vec<DrawOp>) -> Result<usize> {
    let (xs, ys) = canvas_breaks(projection)?;
    let panel = projection.panel_box();
    let mut count = 0;
    for (x, gaps) in [(true, xs), (false, ys)] {
        if gaps.is_empty() {
            continue;
        }
        let (lo, hi) = if x {
            (panel.x0, panel.x1)
        } else {
            (panel.y0, panel.y1)
        };
        let mut path = Path2D::new();
        for piece in split_segment_by_breaks((lo, 0.), (hi, 0.), &gaps, &[])? {
            crate::operation::check()?;
            let a = piece.points[0].0;
            let b = piece.points[1].0;
            let r = if x {
                PixelRect::new(a, b, panel.y0, panel.y1)
            } else {
                PixelRect::new(panel.x0, panel.x1, a, b)
            };
            path = path
                .move_to(r.x0, height - r.y1)?
                .line_to(r.x1, height - r.y1)?
                .line_to(r.x1, height - r.y0)?
                .line_to(r.x0, height - r.y0)?
                .close();
        }
        ops.push(DrawOp::BeginPathClip {
            contour: path.into(),
            fill_rule: FillRule::NonZero,
        });
        count += 1;
    }
    Ok(count)
}

// Pair facing edges in screen order, even when either axis is reversed.
fn links(panel: PixelRect, a: PixelRect, b: PixelRect) -> [[(f64, f64); 2]; 2] {
    if b.x0 >= panel.x1 || b.x1 <= panel.x0 {
        let (x, u) = if b.x0 >= a.x1 {
            (a.x1, b.x0)
        } else {
            (a.x0, b.x1)
        };
        [[(x, a.y0), (u, b.y0)], [(x, a.y1), (u, b.y1)]]
    } else {
        let (y, v) = if b.y0 >= a.y1 {
            (a.y1, b.y0)
        } else {
            (a.y0, b.y1)
        };
        [[(a.x0, y), (b.x0, v)], [(a.x1, y), (b.x1, v)]]
    }
}

fn capture(
    scope: CanvasScope<'_, '_>,
    mark: ElementRef,
    height: f64,
    ops: Vec<DrawOp>,
    backend: &mut dyn Backend,
) -> Result<()> {
    let operation = scope.operation();
    let panel = mark.panel().clone();
    let pick = if let Some(collector) = &operation.pick_collector {
        let mut guard = collector
            .lock()
            .map_err(|_| Error::Render("zoom pick collector unavailable".into()))?;
        guard.register_authored_owner(
            &panel,
            PickedElement::authored(&panel, mark.clone(), geometry(mark.role()), None),
        )
    } else {
        None
    };
    with_paint(backend, &panel, PaintRole::Annotation, None, |backend| {
        if let Some(id) = pick {
            backend.begin_pick_owner(id);
        }
        let result = replay_draw_ops(&ops, backend);
        if pick.is_some() {
            backend.end_pick_owner();
        }
        result
    })?;
    operation
        .drawn_collector
        .lock()
        .map_err(|_| Error::Render("zoom capture unavailable".into()))?
        .push(DrawnEntry::owned(
            mark,
            None,
            panel,
            None,
            Vec::new(),
            ops,
            height,
        ));
    Ok(())
}
