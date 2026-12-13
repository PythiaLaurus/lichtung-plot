//! Per-panel stroke reservations. Measure the requested labels before
//! paint order is visited; replay the same placements in their own scopes.
mod dash;
mod solid;

use super::super::{
    frame_with_secondary_temporal, label_ops, project_affine, CanonicalSvgPaint,
    CanonicalSvgStroke, CanonicalVectorPath, DrawOp, Element, ElementKind, PanelLines,
};
use super::{
    baseline,
    batch::{Batch, Placement},
    measure_on, member, native_transform, place_on, Continuation, FrameContext, PathTextGuide,
    PlacedText, PlotDescription,
};
use crate::coordinates::space::curve::CurveMap;
use crate::data::{GroupKey, InstanceId};
use crate::elements::{primary_emit::LineGaps, LayerSlot};
use crate::elements::{ElementRef, ElementSelection, Path2D, PathCommand};
use crate::layout::fit::FitScope;
use crate::render::vector::{effect, GapStroke};
use crate::style::{BlendMode, FillRule, Isolation, LineCap};
use crate::text::{PathTextMetrics, TextRequestContext};
use crate::{Error, Result};

use std::{
    collections::{hash_map::Entry, HashMap},
    ops::Range,
    rc::Rc,
};

// Layer shorthand is already bound to the leaf. Each record and each
// original connection group restarts contour and part numbering.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Member {
    Whole,
    Row(usize),
    Group(GroupKey),
    Scientific(LayerSlot, Option<GroupKey>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(InstanceId, Member);

impl Key {
    fn matches(&self, first: &ElementRef, next: &ElementRef) -> bool {
        first == next
            || match &self.1 {
                Member::Whole | Member::Scientific(_, None) => false,
                Member::Row(slot) => first.row_slot(*slot) == next.row_slot(*slot),
                Member::Group(key) | Member::Scientific(_, Some(key)) => {
                    first.group(key.clone()) == next.group(key.clone())
                }
            }
    }
}

#[derive(Default)]
pub(in super::super) struct Panel<'a> {
    labels: HashMap<InstanceId, Vec<Placement>>,
    pub(in super::super) scientific: HashMap<LayerSlot, LineGaps>,
    // Leaf births are unique inside this measurement and placement.
    routes: HashMap<Key, Route<'a>>,
}

impl Panel<'_> {
    fn finish(&mut self) -> Result<()> {
        for (key, route) in &mut self.routes {
            if let Some(windows) = route.index.as_mut().and_then(|i| i.windows.take()) {
                windows.distribute(route.pens.iter_mut().map(|p| match &mut p.source {
                    Source::Run(r) => r,
                    Source::Whole(_) => unreachable!(),
                }))?;
            }
            let scientific = matches!(key.1, Member::Scientific(..));
            let mut cuts = Vec::new();
            for travel in &mut route.pens {
                crate::operation::check()?;
                if let Source::Run(run) = &mut travel.source {
                    if run.reserved() || (scientific && !travel.holes.is_empty()) {
                        run.merge(travel.baseline.as_ref().map(|(_, p)| p), &travel.holes)?;
                        if scientific {
                            run.line_cuts(&mut cuts)?;
                        }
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
            if let Member::Scientific(slot, _) = key.1 {
                if !cuts.is_empty() {
                    self.scientific
                        .entry(slot)
                        .or_default()
                        .reserve(&route.operations, &cuts)?;
                }
            }
        }
        // Science replays its own marks; only native ink still needs P.
        self.routes
            .retain(|key, _| !matches!(key.1, Member::Scientific(..)));
        Ok(())
    }

    pub(in super::super) fn route(
        &self,
        layer: &super::AuthoredLayer,
        el: &Element,
        slot: Option<usize>,
    ) -> Option<&Route<'_>> {
        self.get(layer, el, slot.map_or(Member::Whole, Member::Row))
    }

    pub(in super::super) fn line(
        &self,
        layer: &super::AuthoredLayer,
        el: &Element,
        group: Option<&GroupKey>,
    ) -> Option<&Route<'_>> {
        if self.routes.is_empty() {
            return None;
        }
        self.get(
            layer,
            el,
            group.cloned().map_or(Member::Whole, Member::Group),
        )
    }

    fn get(
        &self,
        layer: &super::AuthoredLayer,
        el: &Element,
        member: Member,
    ) -> Option<&Route<'_>> {
        self.routes
            .get(&Key(el.id.clone(), member))
            .filter(|route| route.address.domain_revision() == Some(&layer.id))
    }
}

pub(in super::super) struct Route<'a> {
    address: &'a ElementRef,
    pub(in super::super) path: Path2D,
    map: Rc<CurveMap>,
    // Full and panel ordinals name different domains, even on the same pen.
    index: Option<baseline::ink::Index>,
    operations: Vec<(usize, Range<usize>)>,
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

impl Travel<'_> {
    fn reserved(&self) -> bool {
        !self.holes.is_empty() || matches!(&self.source, Source::Run(run) if run.reserved())
    }

    fn covered(&self) -> bool {
        matches!((&self.baseline, self.holes.as_slice()),
            (Some((_, part)), [(a, b)]) if *a <= 0. && *b >= part.length())
            || matches!(&self.source, Source::Run(run) if run.covered())
    }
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

pub(super) fn emit(
    el: &Element,
    scales: Option<&super::AuthoredLayerScaleContext<'_>>,
    mut append: impl FnMut(Option<&GroupKey>, Option<PlacedText>, f64) -> Result<()>,
) -> Result<()> {
    let placements = scales
        .and_then(|s| s.lines.gaps.labels.get(&el.id))
        .ok_or_else(|| {
            Error::Render("pathtext gap requires a prepared reference in this panel".into())
        })?;
    for item in placements {
        crate::operation::check()?;
        append(item.group.as_ref(), item.placed.clone(), item.size)?;
    }
    Ok(())
}

type Scientific<'a> = (&'a super::SelectedLine<'a>, super::LineRoute<'a>);

fn members<'a>(
    source: &PlotDescription,
    owner: label_ops::Scope<'_>,
    lines: &PanelLines<'a>,
    el: &'a Element,
    mut apply: impl FnMut(&'a ElementRef, Key, Option<&GroupKey>, Option<Scientific<'_>>) -> Result<()>,
) -> Result<()> {
    let address =
        label_ops::dependency(el).ok_or_else(|| Error::Render("missing gap carrier".into()))?;
    let id = address.instance();
    let repeat = label_ops::repeated(el);
    if label_ops::line_source(source, el).is_some() {
        let label_ops::Carrier::Line { source, group, .. } =
            label_ops::resolve_guide(source, owner, address, repeat)?
        else {
            return Err(Error::Render("expected scientific gap carrier".into()));
        };
        let slot = address.layer_slot();
        let line = super::selected_line(lines, slot, source)?;
        let mut visit = |route: super::LineRoute<'_>| {
            crate::operation::check()?;
            let key = route.key;
            let label_group = if repeat {
                Some(key.ok_or_else(|| {
                    Error::Render("missing original group on repeated line".into())
                })?)
            } else {
                None
            };
            apply(
                address,
                Key(id.clone(), Member::Scientific(slot, key.cloned())),
                label_group,
                Some((&line, route)),
            )
            .map_err(|e| {
                e.with_prefix(&format!(
                    "{slot:?} {:?} group {key:?} in panel {:?}",
                    source.kind(),
                    lines.panel
                ))
            })
        };
        if repeat {
            for route in line.payload.routes() {
                visit(route)?;
            }
            return Ok(());
        }
        return visit(
            line.payload
                .route(group, slot, source.kind(), lines.panel)?,
        );
    }
    let mut keyed = |group: &GroupKey, label_group| {
        apply(
            address,
            Key(id.clone(), Member::Group(group.clone())),
            label_group,
            None,
        )
        .map_err(|e| e.with_prefix(&format!("group {group:?} in panel {:?}", lines.panel)))
    };
    if repeat {
        let keys = lines
            .native
            .partitions
            .keys(id)
            .ok_or_else(|| Error::Render("missing native polyline partition".into()))?;
        for group in keys {
            crate::operation::check()?;
            keyed(group, Some(group))?;
        }
        return Ok(());
    }
    if let Some(ElementSelection::Group(group)) = address.selection() {
        return keyed(group, None);
    }
    if let Some(group) = lines.native.partitions.single_key(id) {
        return keyed(group, None);
    }
    let member = address
        .domain_revision()
        .and_then(|layer| lines.carriers.views.get(layer))
        .and_then(|view| view.records.slot(address))
        .map_or(Member::Whole, Member::Row);
    apply(address, Key(id.clone(), member), None, None)
}

// Clips belong to ordinary ink emission. Even an empty intersection
// leaves the placed advance and its padding on the carrier.
fn visit<'a>(
    elements: &'a [Element],
    visible: bool,
    label: &mut impl FnMut(&'a Element, bool) -> Result<()>,
) -> Result<()> {
    for el in elements {
        crate::operation::check()?;
        if el.visible == Some(false) {
            continue;
        }
        let visible = visible && el.opacity.is_none_or(|v| v > 0.);
        match &el.kind {
            ElementKind::Group { children } => visit(children, visible, label)?,
            ElementKind::PathText { guide, text } if guide.gap.is_some() => {
                label(el, visible).map_err(|e| {
                    e.with_prefix(&format!(
                        "pathtext gap {:?} {}",
                        text.as_str(),
                        guide.part_description()
                    ))
                })?;
            }
            _ => (),
        }
    }
    Ok(())
}

struct Viewport<'f> {
    frame: FrameContext<'f>,
    transform: super::Transform2D,
}

fn visible_windows<'f>(
    source: &PlotDescription,
    owner: label_ops::Scope<'_>,
    lines: &PanelLines<'_>,
    frame: &FrameContext<'f>,
    request: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<HashMap<Key, Viewport<'f>>> {
    // Determine which routes need a panel index before the first label
    // (possibly a full-run label) causes native projection.
    let mut windows = HashMap::new();
    for host in &lines.carriers.gap_hosts {
        let layer = &lines.carriers.views[host].layer;
        if layer.visible {
            visit(&layer.elements, true, &mut |el, _| {
                let ElementKind::PathText { guide, .. } = &el.kind else {
                    unreachable!()
                };
                if !guide.visible_only {
                    return Ok(());
                }
                let mut shared = super::path_fit::Shared::default();
                members(source, owner, lines, el, |_, key, group, _| {
                    let edited = group.and_then(|g| {
                        super::edited_group(source, &lines.members, el, layer, g, request.theme)
                    });
                    let (label, _) = member(el, edited.as_ref(), request, scope, &mut shared)?;
                    if label.is_some() {
                        windows.entry(key).or_insert_with(|| Viewport {
                            frame: *frame,
                            transform: super::Transform2D::figure_px(),
                        });
                    }
                    Ok(())
                })
            })?;
        }
    }
    Ok(windows)
}

struct Measurements<'f> {
    parallels: Parallels,
    windows: HashMap<Key, Viewport<'f>>,
    frame: FrameContext<'f>,
}

impl Measurements<'_> {
    fn route<'a>(
        &mut self,
        source: &'a PlotDescription,
        owner: label_ops::Scope<'_>,
        lines: &PanelLines<'a>,
        address: &'a ElementRef,
        key: &Key,
        scientific: Option<Scientific<'_>>,
    ) -> Result<Route<'a>> {
        match scientific {
            Some(line) => Route::scientific(
                line,
                owner,
                lines,
                &self.frame,
                address,
                self.windows.contains_key(key),
            ),
            None => Route::new(
                source,
                owner,
                lines,
                &self.frame,
                address,
                &key.1,
                self.windows.get_mut(key),
            ),
        }
    }

    fn paragraphs(
        &mut self,
        paragraphs: super::Paragraphs<Key>,
        batch: &mut Batch<'_, '_, Key>,
        routes: &mut HashMap<Key, Route<'_>>,
        guide: &PathTextGuide,
        visible: bool,
    ) -> Result<()> {
        batch.paragraphs(
            paragraphs,
            guide,
            (routes, self),
            |(routes, metrics), key, ordinal| {
                routes
                    .get_mut(key)
                    .expect("gap route")
                    .assignment(guide, ordinal, key, metrics)
            },
            |(routes, metrics), member, plan| {
                let route = routes.get_mut(&member.geometry).expect("gap route");
                route.finish_lines(member, plan, guide, metrics, visible)
            },
        )
    }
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
    let mut metrics = Measurements {
        parallels: HashMap::new(),
        windows: visible_windows(source, owner, lines, frame, request, scope)?,
        frame: *frame,
    };
    for host in &lines.carriers.gap_hosts {
        let view = &lines.carriers.views[host];
        let layer = &view.layer;
        if !layer.visible {
            continue;
        }
        visit(
            &layer.elements,
            view.group.is_none_or(|(opacity, ..)| opacity > 0.),
            &mut |el, visible| {
                let ElementKind::PathText { guide, .. } = &el.kind else {
                    unreachable!()
                };
                guide.validate_parts()?;
                let mut shared = super::path_fit::Shared::default();
                let mut batch = Batch::new(request, scope);
                let mut paragraphs = Vec::new();
                members(
                    source,
                    owner,
                    lines,
                    el,
                    |address, key, group, scientific| {
                        let edited = group.and_then(|g| {
                            super::edited_group(source, &lines.members, el, layer, g, request.theme)
                        });
                        let (label, size) =
                            member(el, edited.as_ref(), request, scope, &mut shared)?;
                        let slot = batch.slot(group, size)?;
                        let Some(label) = label else { return Ok(()) };
                        let route = match panel.routes.entry(key.clone()) {
                            Entry::Occupied(entry) => entry.into_mut(),
                            Entry::Vacant(entry) => entry.insert(
                                metrics
                                    .route(source, owner, lines, address, &key, scientific)
                                    .map_err(|e| super::route_error(guide, e))?,
                            ),
                        };
                        if !key.matches(route.address, address) {
                            return Err(Error::Render("mismatched gap carrier address".into()));
                        }
                        if let Some(parts) = &guide.line_parts {
                            let plan = label.mandatory(parts)?;
                            let member = Continuation::mapped(
                                slot,
                                key,
                                parts,
                                &plan,
                                scope,
                                |key, ordinal| route.assignment(guide, ordinal, key, &mut metrics),
                            )?;
                            let placed =
                                route.finish_lines(member, plan, guide, &mut metrics, visible)?;
                            batch.place(slot, placed);
                            return Ok(());
                        }
                        if guide.continue_parts {
                            let member =
                                Continuation::local(label, slot, key, guide, |key, ordinal| {
                                    route.assignment(guide, ordinal, key, &mut metrics)
                                })?;
                            crate::data::source::reserve_source(&mut paragraphs, 1)?;
                            paragraphs.push(member);
                            return Ok(());
                        }
                        route.ensure(guide, guide.part, &key, &metrics.windows)?;
                        let travel =
                            route.travel(guide, guide.part, &key, &mut metrics.parallels)?;
                        if let Some(measured) = measure_on(label, guide, travel.baseline())? {
                            batch.stage(slot, measured, key, |_, window, line| {
                                travel.place(guide, window, line, frame.figure_height, visible)
                            })?;
                        }
                        Ok(())
                    },
                )?;
                metrics
                    .paragraphs(paragraphs, &mut batch, &mut panel.routes, guide, visible)
                    .map_err(|e| e.with_prefix(&format!("panel {:?}", lines.panel)))?;
                let placements = batch
                    .finish(el, |key, window, line| {
                        let route = panel.routes.get_mut(&key).expect("measured gap route");
                        route
                            .travel(guide, guide.part, &key, &mut metrics.parallels)?
                            .place(guide, window, line, frame.figure_height, visible)
                    })
                    .map_err(|e| e.with_prefix(&format!("panel {:?}", lines.panel)))?;
                panel.labels.insert(el.id.clone(), placements);
                Ok(())
            },
        )?;
    }
    panel.finish()?;
    Ok(panel)
}

type Holes = Vec<(f64, f64)>;

// Whitespace reserves advance even without glyph outlines. Inspect the
// effective paints, not the ink bounds, for a transparent text edit.
fn has_paint(plan: &crate::layout::ResolvedTextPlan, index: usize) -> bool {
    let painted = |run: &crate::layout::text::ShapedTextRun| {
        run.style
            .as_ref()
            .map_or(plan.style.paint, |s| s.paint)
            .get_alpha()
            > 0.
    };
    let line = &plan.lines[index];
    line.runs.iter().any(painted)
        || line.objects.iter().any(|object| {
            object.runs.iter().any(|fragment| painted(&fragment.run))
                || object.rules.iter().any(|rule| rule.paint.get_alpha() > 0.)
                || !object.images.is_empty()
        })
}

type Parallels = HashMap<(Key, bool, usize, u64), baseline::Offset>;

fn parallel<'a>(
    part: &mut baseline::Part,
    guide: &PathTextGuide,
    ordinal: usize,
    key: &Key,
    parallels: &'a mut Parallels,
) -> Result<Option<&'a baseline::Offset>> {
    // All break contours came from the same scientific connection.
    if matches!(key.1, Member::Scientific(..)) {
        part.source_contour = 0;
    }
    let d = guide.source_offset();
    if d == 0. {
        return Ok(None);
    }
    let key = (key.clone(), guide.visible_only, ordinal, d.to_bits());
    Ok(Some(match parallels.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(baseline::Offset::new(part, d)?),
    }))
}

struct TravelWindow<'a> {
    holes: &'a mut Holes,
    part: &'a baseline::Part,
    offset: Option<&'a baseline::Offset>,
}

impl TravelWindow<'_> {
    fn baseline(&self) -> &baseline::Part {
        self.offset.map_or(self.part, |q| &q.part)
    }

    fn place(
        self,
        guide: &PathTextGuide,
        window: baseline::Window,
        line: super::path_fit::Line,
        height: f64,
        visible: bool,
    ) -> Result<PlacedText> {
        // Do not rediscover a full turn by subtracting two rounded,
        // unwrapped stations. Even a one-ulp remainder can leave a cap.
        let full_turn = self.baseline().is_closed() && !line.fits();
        let placed = place_on(line, window, guide, self.baseline(), height)?;
        if visible && has_paint(&placed.plan, 0) {
            if full_turn {
                self.holes.push((0., self.part.length()));
            } else {
                let metrics = &placed.plan.paths[0].metrics;
                reserve(self.holes, self.part, self.offset, metrics, guide)?;
            }
        }
        Ok(placed)
    }
}

impl<'a> Route<'a> {
    // A transparent placement still needs metrics. Keep its projection
    // for ordinary paint even when no placement cut this traversal.
    pub(in super::super) fn reserved(&self) -> bool {
        self.pens.iter().any(Travel::reserved)
    }

    fn ensure(
        &mut self,
        guide: &PathTextGuide,
        ordinal: usize,
        key: &Key,
        windows: &HashMap<Key, Viewport<'_>>,
    ) -> Result<bool> {
        if guide.visible_only {
            let viewport = &windows[key];
            return self
                .index
                .as_mut()
                .and_then(|i| i.windows.as_mut())
                .expect("panel index")
                .ensure(ordinal, &viewport.transform, &viewport.frame, &self.map);
        }
        Ok(ordinal
            < self
                .index
                .as_ref()
                .map_or(self.pens.len(), baseline::ink::Index::count))
    }

    fn assignment(
        &mut self,
        guide: &PathTextGuide,
        ordinal: usize,
        key: &Key,
        metrics: &mut Measurements<'_>,
    ) -> Result<Option<super::Assignment>> {
        if !self.ensure(guide, ordinal, key, &metrics.windows)? && ordinal > guide.part {
            return Ok(None);
        }
        let travel = self.travel(guide, ordinal, key, &mut metrics.parallels)?;
        Ok(Some(super::assignment(guide, travel.baseline())?))
    }

    fn finish_lines(
        &mut self,
        member: Continuation<Key>,
        plan: crate::layout::ResolvedTextPlan,
        guide: &PathTextGuide,
        metrics: &mut Measurements<'_>,
        visible: bool,
    ) -> Result<PlacedText> {
        let height = metrics.frame.figure_height;
        member.finish(plan, guide, |key, line, window, command| {
            let travel = self.travel(guide, line.ordinal, key, &mut metrics.parallels)?;
            let painted = visible && has_paint(line.plan, line.index);
            let path = line.freeze(window, guide, travel.baseline(), height, command)?;
            if painted {
                reserve(
                    travel.holes,
                    travel.part,
                    travel.offset,
                    &path.metrics,
                    guide,
                )?;
            }
            Ok(path)
        })
    }

    fn travel<'b>(
        &'b mut self,
        guide: &PathTextGuide,
        ordinal: usize,
        key: &Key,
        parallels: &'b mut Parallels,
    ) -> Result<TravelWindow<'b>> {
        let (holes, part) = self.select(guide.visible_only, ordinal)?;
        let offset = parallel(part, guide, ordinal, key, parallels)?;
        Ok(TravelWindow {
            holes,
            part,
            offset,
        })
    }

    fn select(
        &mut self,
        visible_only: bool,
        ordinal: usize,
    ) -> Result<(&mut Holes, &mut baseline::Part)> {
        if visible_only {
            self.index
                .as_mut()
                .and_then(|i| i.windows.as_mut())
                .expect("requested panel index")
                .select(ordinal)
        } else {
            self.full(ordinal)
        }
    }

    fn full(&mut self, ordinal: usize) -> Result<(&mut Holes, &mut baseline::Part)> {
        let pen = match &self.index {
            Some(index) => index.resolve(ordinal)?,
            None => ordinal,
        };
        let count = self.pens.len();
        let travel = self.pens.get_mut(pen).ok_or_else(|| {
            Error::Render(format!("missing pathtext part; {count} continuous parts").into())
        })?;
        let (_, part): &mut (usize, baseline::Part) = match &mut travel.baseline {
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

    fn scientific(
        (line, route): Scientific<'_>,
        owner: label_ops::Scope<'_>,
        lines: &PanelLines<'_>,
        frame: &FrameContext<'_>,
        address: &'a ElementRef,
        visible: bool,
    ) -> Result<Self> {
        let mut ops = Vec::new();
        let path = line.carrier(&route, owner, lines, frame.figure_height, |i, r| {
            ops.try_reserve(1)
                .map_err(|_| Error::Render("line operation index allocation failed".into()))?;
            ops.push((i, r));
            Ok(())
        })?;
        let tf = super::Transform2D::figure_px();
        let map = tf.curve_map(frame, None)?;
        let indexed = baseline::ink::affine_indexed(&path, &tf, frame, &map, visible)?;
        Ok(Route::indexed(address, map, indexed, ops))
    }

    fn indexed(
        address: &'a ElementRef,
        map: CurveMap,
        (projected, runs, index): (Path2D, Vec<baseline::ink::Run>, baseline::ink::Index),
        operations: Vec<(usize, Range<usize>)>,
    ) -> Self {
        let pens = runs
            .into_iter()
            .map(|run| Travel {
                ink: run.ink.clone(),
                source: Source::Run(run),
                baseline: None,
                holes: Vec::new(),
            })
            .collect();
        Self {
            address,
            path: projected,
            map: Rc::new(map),
            index: Some(index),
            pens,
            operations,
        }
    }

    fn new<'f>(
        source: &'a PlotDescription,
        owner: label_ops::Scope<'_>,
        lines: &PanelLines<'a>,
        frame: &FrameContext<'f>,
        address: &'a ElementRef,
        member: &Member,
        viewport: Option<&mut Viewport<'f>>,
    ) -> Result<Self> {
        let label_ops::Carrier::Native(native) = label_ops::resolve(source, owner, address)? else {
            return Err(Error::Render("expected a native gap carrier".into()));
        };
        let mut frame = *frame;
        let tf = native_transform(&native, source, lines, &mut frame)?;
        let (path, tf) = if let Some(slot) = native.row {
            if member != &Member::Row(slot) {
                return Err(Error::Render("mismatched gap record slot".into()));
            }
            super::record_guide(&native, lines, &frame, tf, slot)?
        } else if let Some(path) = native.leaf.get_path() {
            (path, tf)
        } else {
            let group = match member {
                Member::Group(key) => Some(key),
                _ => None,
            };
            let frame = frame_with_secondary_temporal(&frame, &tf);
            let routes = lines.native.routes(native.leaf, native.layer, &frame)?;
            let (_, path) = routes.select(group, address.layer_slot(), lines.panel)?;
            (path, tf)
        };
        let frame = frame_with_secondary_temporal(&frame, &tf);
        let map = tf.curve_map(&frame, None)?;
        let affine = map.affine() && map.gaps(&frame).iter().all(|g| g.is_empty());
        let visible = viewport.is_some();
        if let Some(viewport) = viewport {
            viewport.frame = frame;
            viewport.transform = tf.clone();
        }
        if !affine || visible {
            let indexed = if affine {
                baseline::ink::affine_indexed(path, &tf, &frame, &map, visible)?
            } else {
                baseline::ink::indexed(path, &tf, &frame, &map, visible)?
            };
            return Ok(Self::indexed(address, map, indexed, Vec::new()));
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
            operations: Vec::new(),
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

    // One outline for the linear contours. Uncut curves can keep their
    // device operand even when the stroke has projecting caps.
    fn outlined_dashes(
        &self,
        printed: &Path2D,
        stroke: &CanonicalSvgStroke,
        shapes: &mut Vec<CanonicalVectorPath>,
    ) -> Result<()> {
        use crate::render::ink::polyline;
        let mut cuts = Vec::new();
        let mut untouched = Path2D::new();
        for travel in &self.pens {
            crate::operation::check()?;
            let commands = &self.path.commands()[travel.ink.clone()];
            let part = travel.baseline.as_ref().map(|(_, part)| part);
            if commands.len() < 2 {
                continue;
            }
            if travel.covered() {
                cuts.push((travel.ink.start, 0.)..(travel.ink.end - 1, 0.));
                continue;
            }
            if curved(commands) {
                if travel.reserved() {
                    return Err(polyline::curved());
                }
                for &command in &printed.commands()[travel.ink.clone()] {
                    crate::operation::check()?;
                    untouched.push_projected(command)?;
                }
                // Exclude this move only from the polyline walk.
                cuts.push((travel.ink.start, 0.)..(travel.ink.end - 1, 0.));
                continue;
            }
            match &travel.source {
                Source::Run(run) => run.mesh_cuts(part, &travel.holes, &mut cuts)?,
                Source::Whole(_) if !travel.holes.is_empty() => part
                    .expect("reserved")
                    .linear_cuts(commands, travel.ink.start, &travel.holes, &mut cuts)?,
                Source::Whole(_) => (),
            }
        }
        if !untouched.is_empty() {
            shapes.push(stroked(&untouched, stroke, stroke.dashoffset, None));
        }
        let outline = polyline::outline(printed, stroke, &cuts)?;
        if !outline.is_empty() {
            shapes.push(CanonicalVectorPath {
                svg_d: outline.to_svg_d(),
                fill: Some(stroke.paint.clone()),
                stroke: None,
                fill_rule: FillRule::NonZero,
            });
        }
        Ok(())
    }

    pub(in super::super) fn stroke(
        &self,
        offset: (f64, f64),
        stroke: &CanonicalSvgStroke,
        owner: &mut GapStroke,
        ops: &mut Vec<DrawOp>,
    ) -> Result<()> {
        // A spatial paint, like a translucent one, must cover all
        // retained spans of a linear operation in the same fill.
        let whole = stroke.gap_paint.is_some()
            || !matches!(stroke.paint, CanonicalSvgPaint::Solid(c) if c.get_alpha() >= 1.);
        let linear = stroke.dasharray.is_some() && whole && !curved(self.path.commands());
        let printed;
        let device = if stroke.needs_object_box()
            || linear
            || (stroke.dasharray.is_some() && stroke.cap != LineCap::Butt)
        {
            use crate::elements::path::fmt_coord;
            // Geometry-dependent paints and outlined dashes see the
            // shifted device operand. Keep source cuts in the original
            // frame, translating retained spans before serialization.
            let (dx, dy) = offset;
            printed = self.path.try_map_affine(
                |(x, y)| Ok((fmt_coord(x + dx), fmt_coord(y + dy))),
                |_| crate::operation::check(),
            )?;
            &printed
        } else {
            &self.path
        };
        stroke.visit_gap_pens(device, owner, |pen| {
            let Some(array) = pen.dasharray.as_deref() else {
                if let Some(path) = self.solid(pen, offset)? {
                    ops.push(DrawOp::Path(path));
                }
                return Ok(());
            };
            let mut fragments = Vec::new();
            if pen.cap != LineCap::Butt || linear {
                self.outlined_dashes(device, pen, &mut fragments)?;
            } else {
                self.butt_dashes(pen, array, whole, offset, &mut fragments)?;
            }
            emit_fragments(fragments, &pen.paint, ops)
        })
    }

    fn butt_dashes(
        &self,
        stroke: &CanonicalSvgStroke,
        array: &str,
        whole: bool,
        offset: (f64, f64),
        shapes: &mut Vec<CanonicalVectorPath>,
    ) -> Result<()> {
        let cycle = crate::render::vector::parse_svg_dasharray(array);
        let period = cycle.iter().sum::<f64>();
        if period <= 0. || !period.is_finite() {
            return Err(Error::Render("invalid pathtext gap dash period".into()));
        }
        let mut push = |path_css: &Path2D, phase, array| -> Result<()> {
            let shifted = effect::shifted(path_css, offset)?;
            shapes.push(stroked(&shifted, stroke, phase, array));
            Ok(())
        };
        let mut runs = kurbo::BezPath::new();
        let retained = self.pens.iter().filter(|p| p.ink.len() > 1 && !p.covered());
        for (index, travel) in retained.enumerate() {
            // Reject before cloning a tile or a gradient into every move.
            if whole && index == 1 {
                stroke.paint.stroke_opacity()?;
            }
            let commands = &self.path.commands()[travel.ink.clone()];
            let reservation = (!travel.holes.is_empty())
                .then(|| travel.baseline.as_ref().expect("reserved contour"));
            let run = match &travel.source {
                Source::Whole(_) => None,
                Source::Run(run) => Some(run),
            };
            let window = run.filter(|run| run.reserved());
            // A translucent, spatial or two-color stroke keeps one operand per
            // move, including straight siblings of a curved contour.
            if whole || reservation.is_none() || needs_dash_plan(run, commands) {
                let mut path = Path2D::new();
                for &command in commands {
                    crate::operation::check()?;
                    path.push_projected(command)?;
                }
                if let Some(run) = window {
                    let (length, holes) = run.dash_stations()?;
                    let (array, phase) =
                        dash::plan(&path, length, &cycle, stroke.dashoffset, &holes)?;
                    push(&path, phase, Some(array))?;
                } else if let Some((index, part)) = reservation {
                    let (array, phase) = dash::plan(
                        &path,
                        part.length(),
                        &cycle,
                        stroke.dashoffset,
                        &travel.holes,
                    )
                    .map_err(|e| e.with_prefix(&format!("pathtext gap part {index}")))?;
                    push(&path, phase, Some(array))?;
                } else {
                    push(&path, stroke.dashoffset, None)?;
                }
                continue;
            }
            let (_, part) = reservation.expect("reserved open contour");
            let mut cursor = 0.;
            let end = part.length();
            for &(a, b) in travel.holes.iter().chain(&[(end, end)]) {
                crate::operation::check()?;
                if cursor < a {
                    runs.truncate(0);
                    part.append_stroke(
                        &mut runs,
                        cursor,
                        a,
                        run.map(|r| (r, self.path.commands())),
                    )?;
                    let mut path = Path2D::new();
                    path.extend_bez(&runs);
                    let phase = (stroke.dashoffset + cursor).rem_euclid(period);
                    push(&path, phase, None)?;
                }
                cursor = b;
            }
        }
        Ok(())
    }
}

fn curved(commands: &[PathCommand]) -> bool {
    commands.iter().any(|c| {
        matches!(
            c,
            PathCommand::CubicTo(..) | PathCommand::QuadTo(..) | PathCommand::Arc(..)
        )
    })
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
    path: &Path2D,
    stroke: &CanonicalSvgStroke,
    phase: f64,
    array: Option<String>,
) -> CanonicalVectorPath {
    let mut st = stroke.clone();
    if let Some(array) = array {
        st.dasharray = Some(array);
    }
    st.dashoffset = phase;
    CanonicalVectorPath {
        svg_d: path.to_svg_d(),
        fill: None,
        stroke: Some(st),
        fill_rule: FillRule::NonZero,
    }
}

// One pen can need different dash sequences on different moves. Its
// opacity scope stays inside the pass, alongside any other pen or fill.
fn emit_fragments(
    mut paths: Vec<CanonicalVectorPath>,
    material: &CanonicalSvgPaint,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let alpha = if paths.len() > 1 {
        material.stroke_opacity()?
    } else {
        1.
    };
    if alpha < 1. {
        for path in &mut paths {
            let paint = match (&mut path.stroke, &mut path.fill) {
                (Some(stroke), None) => &mut stroke.paint,
                (None, Some(fill)) => fill,
                _ => unreachable!("stroke fragments only"),
            };
            paint.make_opaque()?;
        }
        ops.push(DrawOp::BeginGroup {
            opacity: alpha,
            blend: BlendMode::Normal,
            isolation: Isolation::Isolate,
        });
    }
    ops.extend(paths.into_iter().map(DrawOp::Path));
    if alpha < 1. {
        ops.push(DrawOp::EndGroup);
    }
    Ok(())
}
