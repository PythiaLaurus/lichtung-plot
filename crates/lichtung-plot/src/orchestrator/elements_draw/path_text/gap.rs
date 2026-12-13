//! Per-panel stroke reservations. Measure the requested labels before
//! paint order is visited; replay the same placements in their own scopes.
mod dash;

use super::super::{
    frame_with_secondary_temporal, label_ops, project_affine, CanonicalSvgPaint,
    CanonicalSvgStroke, Element, ElementKind, PanelLines, PreparedShape,
};
use super::{
    baseline, native_transform, place_on, shape, FrameContext, PathTextGuide, PlacedText,
    PlotDescription,
};
use crate::coordinates::{space::curve::CurveMap, DataClip};
use crate::data::InstanceId;
use crate::elements::{drawn_store::ScatterPointMeta, ElementRef, Path2D, PathCommand};
use crate::layout::fit::FitScope;
use crate::style::{FillRule, LineCap};
use crate::text::{PathTextMetrics, TextRequestContext};
use crate::{Error, Result};
use std::{
    collections::{hash_map::Entry, HashMap},
    ops::Range,
    rc::Rc,
};

// Binding has already normalized layer shorthand to the leaf. The
// original slot (not row id or visible ordinal) selects its centreline.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(InstanceId, Option<usize>);

impl Key {
    fn resolve(lines: &PanelLines<'_>, address: &ElementRef) -> Self {
        let slot = address
            .domain_revision()
            .and_then(|layer| lines.carriers.views.get(layer))
            .and_then(|view| view.records.slot(address));
        Self(address.instance().clone(), slot)
    }

    fn matches(&self, first: &ElementRef, next: &ElementRef) -> bool {
        first == next
            || self
                .1
                .is_some_and(|slot| first.row_slot(slot) == next.row_slot(slot))
    }
}

#[derive(Default)]
pub(in super::super) struct Panel<'a> {
    labels: HashMap<InstanceId, Option<PlacedText>>,
    // Leaf births are unique inside this measurement and placement.
    routes: HashMap<Key, Route<'a>>,
}

impl Panel<'_> {
    fn finish(&mut self) -> Result<()> {
        for route in self.routes.values_mut() {
            if let Some(windows) = route.index.as_mut().and_then(|i| i.windows.take()) {
                windows.distribute(route.pens.iter_mut().map(|p| match &mut p.source {
                    Source::Run(r) => r,
                    Source::Whole(_) => unreachable!(),
                }))?;
            }
            for travel in &mut route.pens {
                crate::operation::check()?;
                if let Source::Run(run) = &mut travel.source {
                    if run.reserved() {
                        run.merge(travel.baseline.as_ref().map(|(_, p)| p), &travel.holes)?;
                        travel.holes.clear();
                        continue;
                    }
                }
                travel.holes.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                travel.holes.dedup_by(|next, prev| {
                    let overlap = next.0 <= prev.1;
                    if overlap {
                        prev.1 = prev.1.max(next.1);
                    }
                    overlap
                });
            }
        }
        self.routes.retain(|_, route| {
            route
                .pens
                .iter()
                .any(|t| !t.holes.is_empty() || matches!(&t.source,Source::Run(r) if r.reserved()))
        });
        Ok(())
    }

    pub(in super::super) fn route(
        &self,
        layer: &super::AuthoredLayer,
        el: &Element,
        slot: Option<usize>,
    ) -> Option<&Route<'_>> {
        self.routes
            .get(&Key(el.id.clone(), slot))
            .filter(|route| route.address.domain_revision() == Some(&layer.id))
    }
}

pub(in super::super) struct Route<'a> {
    address: &'a ElementRef,
    pub(in super::super) path: Path2D,
    map: Rc<CurveMap>,
    // Full and panel ordinals name different domains, even on the same pen.
    index: Option<baseline::ink::Index>,
    pens: Vec<Travel<'a>>,
}

struct Travel<'a> {
    ink: Range<usize>,
    source: Source<'a>,
    // Keep the logical part number for diagnostics at paint time.
    baseline: Option<(usize, baseline::Part)>,
    holes: Holes,
}

enum Source<'a> {
    // Unbroken affine contours need their source commands only for arcs.
    Whole(Option<(usize, &'a [PathCommand])>),
    Run(baseline::ink::Run),
}

fn reserve(
    holes: &mut Holes,
    source: &baseline::Part,
    offset: Option<&baseline::Offset>,
    metrics: &PathTextMetrics,
    guide: &PathTextGuide,
) -> Result<()> {
    let pad = guide.gap.expect("gap label");
    let (a, b) = metrics.interval;
    let length = metrics.length;
    // Test coverage in Q before adding possibly enormous padding.
    if pad >= length || (metrics.closed && pad >= (length - (b - a)) * 0.5) {
        holes.push((0., source.length()));
        return Ok(());
    }
    let station = |s| match offset {
        Some(q) => q.source_station(source, s),
        None => Ok(s),
    };
    // Split and reflect on Q. Only P distances enter the union, even
    // for labels travelling in opposite directions on different offsets.
    let mut add = |start: f64, end: f64| -> Result<()> {
        if start < end {
            let (start, end) = if guide.reverse {
                (length - end, length - start)
            } else {
                (start, end)
            };
            let (lo, hi) = (station(start)?, station(end)?);
            if lo >= hi {
                return Err(Error::Render(
                    "pathtext gap loses source interval precision".into(),
                ));
            }
            holes.push((lo, hi));
        }
        Ok(())
    };
    let margin = length - b;
    add(
        (a - pad).max(0.),
        if pad >= margin { length } else { b + pad },
    )?;
    if metrics.closed {
        if pad > a {
            add(length - (pad - a), length)?;
        } else if pad > margin {
            add(0., pad - margin)?;
        }
    }
    Ok(())
}

pub(super) fn placement(
    el: &Element,
    scales: Option<&super::AuthoredLayerScaleContext<'_>>,
) -> Result<Option<PlacedText>> {
    scales
        .and_then(|s| s.lines.gaps.labels.get(&el.id))
        .cloned()
        .ok_or_else(|| {
            Error::Render("pathtext gap requires a prepared reference in this panel".into())
        })
}

fn visit<'a>(
    elements: &'a [Element],
    visible: bool,
    clipped: bool,
    label: &mut impl FnMut(&'a Element, bool, bool) -> Result<()>,
) -> Result<()> {
    for el in elements {
        crate::operation::check()?;
        if el.visible == Some(false) {
            continue;
        }
        let visible = visible && el.opacity.is_none_or(|v| v > 0.);
        let clipped = clipped || matches!(el.clip, Some(DataClip::Path { .. }));
        match &el.kind {
            ElementKind::Group { children } => visit(children, visible, clipped, label)?,
            ElementKind::PathText { guide, text } if guide.gap.is_some() => {
                label(el, visible, clipped).map_err(|e| {
                    e.with_prefix(&format!(
                        "pathtext gap {:?} part {}",
                        text.as_str(),
                        guide.part
                    ))
                })?;
            }
            _ => (),
        }
    }
    Ok(())
}

pub(in super::super) fn prepare<'a>(
    source: &'a PlotDescription,
    owner: label_ops::Scope<'_>,
    lines: &PanelLines<'a>,
    frame: &FrameContext<'_>,
    request: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<Panel<'a>> {
    let mut panel = Panel::default();
    // Only placements and P survive measurement. Reuse each signed
    // parallel within this actual panel, including reverse/-d aliases.
    let mut parallels = HashMap::new();
    // Determine which routes need a panel index before the first label
    // (possibly a full-run label) causes native projection.
    let mut windows = HashMap::new();
    for host in &lines.carriers.gap_hosts {
        let layer = &lines.carriers.views[host].layer;
        if layer.visible {
            visit(&layer.elements, true, false, &mut |el, _, _| {
                let ElementKind::PathText { guide, .. } = &el.kind else {
                    unreachable!()
                };
                if guide.visible_only {
                    if let Some(address) = label_ops::dependency(el) {
                        let last = windows
                            .entry(Key::resolve(lines, address))
                            .or_insert(guide.part);
                        *last = (*last).max(guide.part);
                    }
                }
                Ok(())
            })?;
        }
    }
    for host in &lines.carriers.gap_hosts {
        let view = &lines.carriers.views[host];
        let layer = &view.layer;
        if !layer.visible {
            continue;
        }
        visit(
            &layer.elements,
            view.group.is_none_or(|(opacity, ..)| opacity > 0.),
            matches!(layer.clip, DataClip::Path { .. }),
            &mut |el, visible, clipped| {
                let ElementKind::PathText { guide, text } = &el.kind else {
                    unreachable!()
                };
                let Some(plan) = shape(el, text, request, scope)? else {
                    panel.labels.insert(el.id.clone(), None);
                    return Ok(());
                };
                if clipped {
                    return Err(Error::Render(
                        "custom clip on gap label or its ancestors is unsupported".into(),
                    ));
                }
                let address = label_ops::dependency(el)
                    .ok_or_else(|| Error::Render("missing gap carrier".into()))?;
                let key = Key::resolve(lines, address);
                let route = match panel.routes.entry(key.clone()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => entry.insert(Route::new(
                        source,
                        owner,
                        lines,
                        frame,
                        address,
                        key.1,
                        windows.get(&key).copied(),
                    )?),
                };
                if !key.matches(route.address, address) {
                    return Err(Error::Render("mismatched gap carrier address".into()));
                }
                let (holes, part) = route.select(guide)?;
                let d = guide.source_offset();
                let offset: Option<&baseline::Offset> = if d == 0. {
                    None
                } else {
                    let key = (key, guide.visible_only, guide.part, d.to_bits());
                    Some(match parallels.entry(key) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => entry.insert(baseline::Offset::new(part, d)?),
                    })
                };
                let baseline = offset.map_or(part, |q| &q.part);
                let placed = place_on(&plan, guide, baseline, frame.figure_height)?;
                if visible {
                    let metrics = &placed.plan.path.as_ref().expect("placed pathtext").metrics;
                    reserve(holes, part, offset, metrics, guide)?;
                }
                panel.labels.insert(el.id.clone(), Some(placed));
                Ok(())
            },
        )?;
    }
    panel.finish()?;
    Ok(panel)
}

type Holes = Vec<(f64, f64)>;

impl<'a> Route<'a> {
    fn select(&mut self, guide: &PathTextGuide) -> Result<(&mut Holes, &baseline::Part)> {
        let ordinal = guide.part;
        if guide.visible_only {
            return self
                .index
                .as_mut()
                .and_then(|i| i.windows.as_mut())
                .expect("requested panel index")
                .select(ordinal);
        }
        let pen = match &self.index {
            Some(index) => index.resolve(ordinal)?,
            None => ordinal,
        };
        let count = self.pens.len();
        let travel = self.pens.get_mut(pen).ok_or_else(|| {
            Error::Render(format!("missing pathtext part; {count} continuous parts").into())
        })?;
        let (_, part): &(usize, baseline::Part) = match &mut travel.baseline {
            Some(part) => part,
            slot @ None => slot.insert((
                ordinal,
                match &mut travel.source {
                    Source::Whole(arc) => baseline::Part::affine_contour(
                        ordinal,
                        &self.path.commands()[travel.ink.clone()],
                        *arc,
                        &self.map,
                    )?,
                    Source::Run(run) => run.measure()?,
                },
            )),
        };

        Ok((&mut travel.holes, part))
    }

    fn new(
        source: &'a PlotDescription,
        owner: label_ops::Scope<'_>,
        lines: &PanelLines<'a>,
        frame: &FrameContext<'_>,
        address: &'a ElementRef,
        row: Option<usize>,
        visible: Option<usize>,
    ) -> Result<Self> {
        let label_ops::Carrier::Native(native) = label_ops::resolve(source, owner, address)? else {
            return Err(Error::Render("expected a native gap carrier".into()));
        };
        if native.row != row {
            return Err(Error::Render("mismatched gap record slot".into()));
        }
        let mut frame = *frame;
        let tf = native_transform(&native, source, lines, &mut frame)?;
        let (path, tf) = if let Some(slot) = row {
            super::record_guide(&native, lines, &frame, tf, slot)?
        } else {
            (
                native.leaf.get_path().ok_or_else(|| {
                    Error::Render("expected a native path or record for gap".into())
                })?,
                tf,
            )
        };
        let frame = frame_with_secondary_temporal(&frame, &tf);
        let map = tf.curve_map(&frame, None)?;
        let affine = map.affine() && map.gaps(&frame).iter().all(|g| g.is_empty());
        if !affine || visible.is_some() {
            let (projected, runs, index) = if affine {
                baseline::ink::affine_indexed(
                    path,
                    &tf,
                    &frame,
                    &map,
                    visible.expect("panel index"),
                )?
            } else {
                baseline::ink::indexed(path, &tf, &frame, &map, visible)?
            };
            let pens = runs
                .into_iter()
                .map(|run| Travel {
                    ink: run.ink.clone(),
                    source: Source::Run(run),
                    baseline: None,
                    holes: Vec::new(),
                })
                .collect();
            return Ok(Self {
                address,
                path: projected,
                map: Rc::new(map),
                index: Some(index),
                pens,
            });
        }
        let projected = project_affine(path, &tf, &frame, &map, |_| Ok(()))?;
        // Affine paint expands each Arc to cubics, preserving contour
        // ordinals but not command indices. Index both once, and only
        // measure contours selected by labels.
        let pens = baseline::contours(path.commands())
            .zip(baseline::contours(projected.commands()))
            .map(|(source, ink)| {
                let range = source?;
                let commands = &path.commands()[range.clone()];
                let arc_source = baseline::has_arc(commands).then_some((range.start, commands));
                Ok(Travel {
                    ink: ink?,
                    source: Source::Whole(arc_source),
                    baseline: None,
                    holes: Vec::new(),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            address,
            path: projected,
            map: Rc::new(map),
            index: None,
            pens,
        })
    }

    pub(in super::super) fn curve_tips(
        &self,
        ends: crate::style::ArrowEnds,
    ) -> Result<super::super::ArrowTips> {
        let mut tips = super::super::ArrowTips::default();
        for pen in &self.pens {
            crate::operation::check()?;
            let Source::Run(run) = &pen.source else {
                return Ok(super::super::arrow_tips(&self.path));
            };
            if !run.connector_tips(ends, &mut tips)? {
                return Ok(super::super::arrow_tips(&self.path));
            }
        }
        Ok(tips)
    }

    pub(in super::super) fn paint(
        &self,
        el: &Element,
        fill: Option<CanonicalSvgPaint>,
        rule: FillRule,
        stroke: Option<&CanonicalSvgStroke>,
        member: Option<&ScatterPointMeta>,
        shapes: &mut Vec<PreparedShape>,
    ) -> Result<()> {
        if fill.is_some() {
            shapes.push(PreparedShape {
                path_css: self.path.clone(),
                base_fill: fill,
                base_stroke: None,
                fill_rule: rule,
                member: member.cloned(),
            });
        }
        self.stroke(el, stroke, member, shapes)
    }

    fn stroke(
        &self,
        el: &Element,
        stroke: Option<&CanonicalSvgStroke>,
        member: Option<&ScatterPointMeta>,
        shapes: &mut Vec<PreparedShape>,
    ) -> Result<()> {
        let stroke = carrier_stroke(el, stroke)?;
        let cycle = stroke
            .dasharray
            .as_deref()
            .map(crate::render::vector::parse_svg_dasharray);
        let period = cycle.as_ref().map(|v| v.iter().sum::<f64>());
        if period.is_some_and(|p| p <= 0. || !p.is_finite()) {
            return Err(Error::Render("invalid pathtext gap dash period".into()));
        }
        let mut push = |path_css, phase, array| {
            shapes.push(stroked(stroke, path_css, phase, array, member));
        };
        let mut path = Path2D::new();
        let mut runs = kurbo::BezPath::new();
        for travel in &self.pens {
            let commands = &self.path.commands()[travel.ink.clone()];
            let reservation = (!travel.holes.is_empty())
                .then(|| travel.baseline.as_ref().expect("reserved contour"));
            if let (Some((_, part)), [(start, end)]) = (reservation, travel.holes.as_slice()) {
                if *start <= 0. && *end >= part.length() {
                    continue;
                }
            }
            let run = match &travel.source {
                Source::Whole(_) => None,
                Source::Run(run) => Some(run),
            };
            let window = run.filter(|run| run.reserved());
            if let Some(run) = window {
                if run.covered() {
                    continue;
                }
                if cycle.is_none() {
                    runs.truncate(0);
                    run.append_retained(self.path.commands(), &mut runs)?;
                    path.extend_bez(&runs);
                    continue;
                }
            }
            let contour_dash = cycle.as_deref().filter(|_| needs_dash_plan(run, commands));
            if reservation.is_none() || contour_dash.is_some() {
                for &command in commands {
                    crate::operation::check()?;
                    path.push_projected(command)?;
                }
                if let (Some(run), Some(cycle)) = (window, cycle.as_deref()) {
                    let (length, holes) = run.dash_stations()?;
                    let (array, phase) =
                        dash::plan(&path, length, cycle, stroke.dashoffset, &holes)?;
                    push(std::mem::take(&mut path), phase, Some(array));
                } else if let (Some((index, part)), Some(cycle)) = (reservation, contour_dash) {
                    let (array, phase) = dash::plan(
                        &path,
                        part.length(),
                        cycle,
                        stroke.dashoffset,
                        &travel.holes,
                    )
                    .map_err(|e| e.with_prefix(&format!("pathtext gap part {index}")))?;
                    push(std::mem::take(&mut path), phase, Some(array));
                } else if period.is_some() {
                    push(std::mem::take(&mut path), stroke.dashoffset, None);
                }
                continue;
            }
            let (_, part) = reservation.expect("reserved contour");

            // A closed solid starts after the last hole, so its first
            // run can pass through the original seam with one join.
            let end = part.length();
            let mut cursor = if part.is_closed() {
                travel.holes.last().expect("reserved").1
            } else {
                0.
            };
            let tail = (!part.is_closed()).then_some((end, end));
            for &(a, b) in travel.holes.iter().chain(&tail) {
                crate::operation::check()?;
                if part.is_closed() || cursor < a {
                    runs.truncate(0);
                    part.append_stroke(
                        &mut runs,
                        cursor,
                        a,
                        run.map(|r| (r, self.path.commands())),
                    )?;
                    path.extend_bez(&runs);
                    if let Some(period) = period {
                        let phase = (stroke.dashoffset + cursor).rem_euclid(period);
                        push(std::mem::take(&mut path), phase, None);
                    }
                }
                cursor = b;
            }
        }
        if !path.is_empty() {
            push(path, stroke.dashoffset, None);
        }
        Ok(())
    }
}

fn needs_dash_plan(run: Option<&baseline::ink::Run>, commands: &[PathCommand]) -> bool {
    match run {
        Some(run) => run.needs_dash_plan(),
        None => commands.iter().any(|c| {
            matches!(
                c,
                PathCommand::QuadTo(..) | PathCommand::CubicTo(..) | PathCommand::Close
            )
        }),
    }
}

fn stroked(
    stroke: &CanonicalSvgStroke,
    path_css: Path2D,
    phase: f64,
    array: Option<String>,
    member: Option<&ScatterPointMeta>,
) -> PreparedShape {
    let mut st = stroke.clone();
    if let Some(array) = array {
        st.dasharray = Some(array);
    }
    st.dashoffset = phase;
    PreparedShape {
        path_css,
        base_fill: None,
        base_stroke: Some(st),
        fill_rule: FillRule::NonZero,
        member: member.cloned(),
    }
}

fn carrier_stroke<'a>(
    el: &Element,
    stroke: Option<&'a CanonicalSvgStroke>,
) -> Result<&'a CanonicalSvgStroke> {
    if !el.path_effects.is_empty() {
        return Err(Error::Render(
            "pathtext gap does not support carrier path effects".into(),
        ));
    }
    let stroke =
        stroke.ok_or_else(|| Error::Render("pathtext gap requires a carrier stroke".into()))?;
    if stroke.cap != LineCap::Butt
        || stroke.gap_paint.is_some()
        || !matches!(stroke.paint, CanonicalSvgPaint::Solid(_))
    {
        return Err(Error::Render(
            "pathtext gap requires a butt-capped solid-color stroke without dash gap paint".into(),
        ));
    }
    // Different phases require separate stroke operations. Repainting a
    // translucent crossing would change its alpha outside the gap.
    if stroke.dasharray.is_some()
        && matches!(stroke.paint, CanonicalSvgPaint::Solid(c) if c.get_alpha() < 1.)
    {
        return Err(Error::Render(
            "pathtext gap requires opaque dash paint".into(),
        ));
    }
    Ok(stroke)
}
