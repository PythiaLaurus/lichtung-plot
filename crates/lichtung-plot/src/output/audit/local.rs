//! Attribute bounded local witnesses using frozen paint order, never pixel color as identity.

use std::{
    collections::HashMap,
    ops::{ControlFlow, Range},
};

use kurbo::{Affine, BezPath, Line, ParamCurve, PathEl, PathSeg, Point, Rect, Shape};

use crate::output::page::{PathVerb, PublicationPaint, PublicationPath};
use crate::output::{AccessibilityReport, PixelBuffer};
use crate::style::FillRule;
use crate::theme::contrast::{contrast, linear_channel, luminance};
use crate::{operation, Result};

use super::inspect::{contains_krect, exact_axis_aligned_rect, intersect_krect};
use super::{
    PublicationCheck, PublicationCoverage, PublicationFinding, PublicationSeverity,
    PublicationSite, PublicationSpec,
};

use PublicationSeverity::{Advisory, Limitation};

const MAX_EDGES: usize = 1024;
const MAX_VISITS: usize = 128;
const MAX_SPAN: u32 = 192;
const STATIONS: [f64; 9] = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
const EDGE_STATIONS: [f64; 10] = [0.05, 0.15, 0.25, 0.35, 0.45, 0.55, 0.65, 0.75, 0.85, 0.95];

#[derive(Clone, Copy, Debug)]
pub(super) enum Class {
    Text,
    Mark,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Occurrence {
    pub index: usize,
    pub node: Option<usize>,
    pub group: bool,
    /// Exact active rectangle, or none when no rectangular proof is available.
    pub rect_clip: Option<Rect>,
}

#[derive(Debug)]
pub(super) struct Flat {
    opaque: bool,
    region: FlatRegion,
}

#[derive(Debug)]
enum FlatRegion {
    Rect(Rect),
    Polygon(Box<BezPath>, FillRule),
}

impl Flat {
    pub(super) fn from_fill(
        path: BezPath,
        rule: FillRule,
        paint: &PublicationPaint,
        sampled: bool,
    ) -> Option<Self> {
        let PublicationPaint::Solid(ink) = paint else {
            return None;
        };
        let region = if let Some(rect) = exact_axis_aligned_rect(&path, rule) {
            FlatRegion::Rect(rect)
        } else if (sampled || ink.get_alpha() >= 1.0) && line_segments(&path) {
            FlatRegion::Polygon(Box::new(path), rule)
        } else {
            return None;
        };
        Some(Self {
            opaque: ink.get_alpha() >= 1.0,
            region,
        })
    }

    fn covers(&self, window: Rect) -> bool {
        match &self.region {
            FlatRegion::Rect(rect) => contains_krect(*rect, window),
            FlatRegion::Polygon(path, rule) => {
                inside_fill(path, *rule, window.center())
                    && path.segments().all(|seg| {
                        let PathSeg::Line(line) = seg else {
                            return false;
                        };
                        line_range(line, window.x0, window.x1)
                            .is_none_or(|(lo, hi)| hi < window.y0 || lo > window.y1)
                    })
            }
        }
    }
}

fn inside_fill(path: &BezPath, rule: FillRule, point: Point) -> bool {
    let winding = path.winding(point);
    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => winding % 2 != 0,
    }
}

fn line_segments(path: &BezPath) -> bool {
    path.elements().len() <= MAX_EDGES
        && path.elements().iter().all(|cmd| {
            matches!(
                cmd,
                PathEl::MoveTo(_) | PathEl::LineTo(_) | PathEl::ClosePath
            )
        })
}

#[derive(Debug)]
pub(super) enum Profile {
    Box,
    // An independently proven interior, not the mark's bounding box.
    Filled(Rect),
    // For a continuous polyline, use a conservative pen envelope only at the
    // sampled cross-section. A long or sloping line doesn't fill its AABB.
    Pen(Box<Pen>),
}

#[derive(Debug)]
pub(super) struct Pen {
    path: PublicationPath,
    transform: Affine,
    padding: f64,
}

#[derive(Clone, Copy)]
struct Section {
    low: f64,
    high: f64,
    crosses: bool,
    interior: Option<Rect>,
}

impl Profile {
    pub(super) fn fill(path: &BezPath, bounds: Rect, rule: FillRule, marker: bool) -> Self {
        if let Some(rect) = exact_axis_aligned_rect(path, rule) {
            return Self::Filled(rect);
        }
        if !marker
            || path.elements().len() > MAX_EDGES
            || !bounds.is_finite()
            || bounds.is_zero_area()
        {
            return Self::Box;
        }
        // Prove a small, connected interior using the actual fill rule
        // and curve bounds. Splitting each segment once avoids rejecting
        // circles just because a quadrant's unsplit box touches the core.
        let core = bounds.inflate(-0.25 * bounds.width(), -0.25 * bounds.height());
        if core.is_finite()
            && !core.is_zero_area()
            && inside_fill(path, rule, core.center())
            && path.segments().all(|segment| {
                let (left, right) = segment.subdivide();
                [left.bounding_box(), right.bounding_box()]
                    .into_iter()
                    .all(|boundary| boundary.is_finite() && !intersects(boundary, core))
            })
        {
            Self::Filled(core)
        } else {
            Self::Box
        }
    }

    pub(super) fn pen(path: &PublicationPath, transform: Affine, padding: f64) -> Self {
        Self::Pen(Box::new(Pen {
            path: path.clone(),
            transform,
            padding,
        }))
    }

    fn section(
        &self,
        bounds: Rect,
        axis: Axis,
        (start, end): (f64, f64),
        margin: f64,
    ) -> Result<Option<Section>> {
        let bounds = axis.rect(bounds);
        let envelope = Section {
            low: bounds.y0,
            high: bounds.y1,
            crosses: false,
            interior: match self {
                Self::Filled(core) => Some(axis.rect(*core)),
                _ => None,
            },
        };
        let Self::Pen(pen) = self else {
            return Ok(Some(envelope));
        };

        // Read the existing frozen path instead of retaining a second path in
        // the report. Include every segment touching the padded slab, even
        // when a winding line visits this column more than once.
        let mut range: Option<(f64, f64)> = None;
        let mut contour: Option<(Point, Point)> = None;
        let mut crosses = false;
        let lo = start - margin - pen.padding;
        let hi = end + margin + pen.padding;
        let center = f64::midpoint(start, end);
        let map = |x, y| axis.point(pen.transform * Point::new(x, y));
        for (i, verb) in pen.path.verbs().enumerate() {
            if i.is_multiple_of(128) {
                operation::checkpoint()?;
            }
            let line = match verb {
                PathVerb::MoveTo(x, y) => {
                    let point = map(x, y);
                    contour = Some((point, point));
                    continue;
                }
                PathVerb::LineTo(x, y) => {
                    let Some((_, last)) = &mut contour else {
                        return Ok(Some(envelope));
                    };
                    let next = map(x, y);
                    Line::new(std::mem::replace(last, next), next)
                }
                PathVerb::Close => {
                    let Some((start, last)) = &mut contour else {
                        return Ok(Some(envelope));
                    };
                    if *last == *start {
                        continue;
                    }
                    Line::new(std::mem::replace(last, *start), *start)
                }
                // For other contours, keep the conservative bounds without
                // claiming a local centerline.
                _ => return Ok(Some(envelope)),
            };
            if !line.p0.is_finite() || !line.p1.is_finite() {
                return Ok(Some(envelope));
            }
            if let Some((low, high)) = line_range(line, lo, hi) {
                range = Some(range.map_or((low, high), |(a, b)| (a.min(low), b.max(high))));
                crosses |= line_range(line, center, center)
                    .is_some_and(|(low, high)| low <= bounds.y1 && bounds.y0 <= high);
            }
        }
        Ok(range.and_then(|(low, high)| {
            let low = (low - pen.padding).max(bounds.y0);
            let high = (high + pen.padding).min(bounds.y1);
            (low <= high).then_some(Section {
                low,
                high,
                crosses,
                interior: None,
            })
        }))
    }
}

// Intersect a straight segment with a closed vertical slab.
fn line_range(line: Line, lo: f64, hi: f64) -> Option<(f64, f64)> {
    let (a, b) = if line.p0.x <= line.p1.x {
        (line.p0, line.p1)
    } else {
        (line.p1, line.p0)
    };
    if a.x > hi || b.x < lo {
        return None;
    }
    let span = b.x - a.x;
    if span <= 0.0 {
        return Some((a.y.min(b.y), a.y.max(b.y)));
    }
    let y = |x: f64| a.y + (b.y - a.y) * ((x - a.x) / span);
    let start = y(lo.max(a.x));
    let end = y(hi.min(b.x));
    Some((start.min(end), start.max(end)))
}

#[derive(Default, Debug)]
pub(super) struct Scene {
    viewport: Rect,
    owners: Option<AccessibilityReport>,
    marks: Vec<Mark>,
}

#[derive(Debug)]
struct Mark {
    site: Occurrence,
    class: Option<Class>,
    geometry: Rect,
    bounds: Option<Rect>,
    flat: Option<Flat>,
    profile: Option<Profile>,
    marker: bool,
}

impl Scene {
    pub(super) fn new(owners: AccessibilityReport, viewport: Rect) -> Self {
        Self {
            owners: Some(owners),
            viewport,
            marks: Vec::new(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one frozen operation contributes geometry, context and independent paint witnesses"
    )]
    pub(super) fn push(
        &mut self,
        site: Occurrence,
        class: Option<Class>,
        geometry: Rect,
        clipped: bool,
        flat: Option<Flat>,
        profile: Option<Profile>,
        marker: bool,
    ) -> Result<()> {
        let clip = site.rect_clip.unwrap_or(self.viewport);
        let bounds = if clipped {
            None
        } else if geometry.is_finite() {
            intersect_krect(geometry, clip)
        } else {
            // Non-representable geometry cannot prove exclusion.
            Some(clip)
        };
        if class.is_none() && bounds.is_none() {
            return Ok(());
        }
        self.marks.try_reserve(1).map_err(|error| {
            crate::Error::Render(format!("publication appearance marks: {error}").into())
        })?;
        self.marks.push(Mark {
            site,
            class,
            geometry,
            bounds,
            flat,
            profile,
            marker,
        });
        Ok(())
    }

    pub(super) fn stroke(
        &mut self,
        site: Occurrence,
        geometry: Rect,
        clipped: bool,
        profile: Option<Profile>,
        paired_fill: bool,
        marker: bool,
    ) -> Result<()> {
        if let Some(previous) = self.marks.last_mut().filter(|mark| {
            mark.marker
                && paired_fill
                && !clipped
                && mark.bounds.is_some()
                && mark.site.index + 1 == site.index
                && mark.site.node == site.node
        }) {
            // The frozen scatter marker is one fill and its immediately paired
            // outline. Read its union as one occurrence, not as two occluders.
            previous.geometry = previous.geometry.union(geometry);
            previous.bounds =
                intersect_krect(previous.geometry, site.rect_clip.unwrap_or(self.viewport));
            previous.flat = None;
            if profile.is_none() {
                previous.profile = None;
            }
            Ok(())
        } else {
            self.push(
                site,
                Some(Class::Mark),
                geometry,
                clipped,
                None,
                profile,
                marker,
            )
        }
    }

    fn site(&self, mark: &Mark, point: Point) -> Result<PublicationSite> {
        let owner = mark.site.node.and_then(|id| self.owners.as_ref()?.node(id));
        let mut ancestor = owner;
        let placement = loop {
            operation::check()?;
            let Some(node) = ancestor else { break None };
            if let Some(ordinal) = node.placement() {
                break Some(ordinal);
            }
            ancestor = node.parent().and_then(|id| self.owners.as_ref()?.node(id));
        };
        Ok(PublicationSite {
            panel: owner.map(|node| node.panel().try_clone()).transpose()?,
            role: owner.map(super::super::AccessibilityNode::role),
            layer: owner.and_then(super::super::AccessibilityNode::layer),
            placement,
            owner: mark.site.node,
            item: mark.site.index,
            position_css_px: (point.x, point.y),
        })
    }
}

impl Mark {
    fn flat_covers(&self, window: Rect) -> Option<&Flat> {
        self.flat.as_ref().filter(|flat| {
            self.site
                .rect_clip
                .is_some_and(|clip| contains_krect(clip, window))
                && flat.covers(window)
        })
    }
}

// A balanced range tree over paint order. Subtrees with no spatial contact
// are skipped. A bounded reverse query can stop at the first conflict or
// opaque cover; even coincident marks never enumerate all intersecting pairs.
struct Index {
    bounds: Vec<Option<Rect>>,
    leaves: usize,
}

impl Index {
    fn new(scene: &Scene) -> Result<Self> {
        let leaves = scene.marks.len().next_power_of_two();
        let mut bounds = Vec::new();
        bounds
            .try_reserve_exact(leaves * 2)
            .map_err(|e| crate::Error::Render(format!("appearance index: {e}").into()))?;
        for i in 0..leaves * 2 {
            checkpoint(i)?;
            bounds.push(
                i.checked_sub(leaves)
                    .and_then(|j| scene.marks.get(j))
                    .and_then(|mark| mark.bounds),
            );
        }
        for i in (1..leaves).rev() {
            checkpoint(i)?;
            bounds[i] = match (bounds[i * 2], bounds[i * 2 + 1]) {
                (Some(a), Some(b)) => Some(a.union(b)),
                (a, b) => a.or(b),
            };
        }
        Ok(Self { bounds, leaves })
    }

    fn query(
        &self,
        window: Rect,
        range: Range<usize>,
        visit: impl FnMut(usize) -> ControlFlow<bool>,
    ) -> bool {
        let mut query = Query {
            window,
            range,
            visits: 0,
            visit,
        };
        let result = self.walk(1, 0, self.leaves, &mut query);
        #[cfg(test)]
        QUERY_VISITS.set(QUERY_VISITS.get() + query.visits);
        match result {
            ControlFlow::Break(result) => result,
            ControlFlow::Continue(()) => true,
        }
    }

    fn walk(
        &self,
        i: usize,
        first: usize,
        past: usize,
        query: &mut Query<impl FnMut(usize) -> ControlFlow<bool>>,
    ) -> ControlFlow<bool> {
        if query.visits >= MAX_VISITS {
            return ControlFlow::Break(false);
        }
        query.visits += 1;
        if first >= query.range.end
            || past <= query.range.start
            || !self.bounds[i].is_some_and(|bounds| intersects(bounds, query.window))
        {
            return ControlFlow::Continue(());
        }
        if i >= self.leaves {
            return (query.visit)(first);
        }
        let middle = first + (past - first) / 2;
        self.walk(i * 2 + 1, middle, past, query)?;
        self.walk(i * 2, first, middle, query)
    }
}

struct Query<F> {
    window: Rect,
    range: Range<usize>,
    visits: usize,
    visit: F,
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}

fn checkpoint(i: usize) -> Result<()> {
    if i.is_multiple_of(128) {
        operation::checkpoint()
    } else {
        operation::check()
    }
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn point(self, p: Point) -> Point {
        match self {
            Self::X => p,
            Self::Y => Point::new(p.y, p.x),
        }
    }
    fn rect(self, r: Rect) -> Rect {
        Rect::from_points(self.point(r.origin()), self.point(Point::new(r.x1, r.y1)))
    }
}

struct Pixels<'a> {
    buffer: &'a PixelBuffer,
    step: Point,
    margin: f64,
}

struct Site {
    point: Point,
    ratio: f64,
    ink: bool,
}

impl Pixels<'_> {
    fn new(buffer: &PixelBuffer, viewport: Rect) -> Pixels<'_> {
        let step = Point::new(
            viewport.width() / f64::from(buffer.width()),
            viewport.height() / f64::from(buffer.height()),
        );
        // Expand geometric tests for subpixel coverage and binary32 path
        // normalization. Refuse near-boundary witnesses rather than round in.
        let margin = 0.25 * step.x.max(step.y)
            + 8.0 * f64::from(f32::EPSILON) * viewport.width().max(viewport.height());
        Pixels {
            buffer,
            step,
            margin,
        }
    }

    fn color(&self, axis: Axis, column: u32, row: u32) -> [u8; 4] {
        let (x, y) = match axis {
            Axis::X => (column, row),
            Axis::Y => (row, column),
        };
        let start = y as usize * self.buffer.stride() + x as usize * 4;
        self.buffer.as_bytes()[start..start + 4]
            .try_into()
            .expect("validated RGBA8 site")
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated, finite coordinates on the bounded device grid"
    )]
    fn site(
        &self,
        axis: Axis,
        column: u32,
        section: Section,
        local_edge: bool,
        comparable: impl Fn(Rect) -> bool,
    ) -> Option<Site> {
        let Point { x: dx, y: dy } = axis.point(self.step);
        let rows = match axis {
            Axis::X => self.buffer.height(),
            Axis::Y => self.buffer.width(),
        };
        let x0 = f64::from(column) * dx;
        let x1 = x0 + dx;
        let Section {
            low: lo,
            high: hi,
            crosses,
            interior,
        } = section;
        let first = ((lo - self.margin) / dy).floor();
        let past = ((hi + self.margin) / dy).ceil();
        if !first.is_finite()
            || !past.is_finite()
            || first < 0.0
            || past > f64::from(rows)
            || past <= first
        {
            return None;
        }
        let (first, past) = (first as u32, past as u32);
        // A wide, proven solid rectangle can be reviewed at either edge:
        // compare a short strip extending from outside to its opaque or
        // translucent interior, without claiming anything about the middle.
        let ranges = if past - first <= MAX_SPAN {
            [(first, past), (first, past)]
        } else if local_edge {
            [(first, first + 4), (past - 4, past)]
        } else {
            return None;
        };
        let (first, past, flank) = [first.checked_sub(1), (past < rows).then_some(past)]
            .into_iter()
            .zip(ranges)
            .filter_map(|(flank, (first, past))| Some((first, past, flank?)))
            .find(|&(first, past, row)| {
                let window = axis.rect(Rect::new(
                    x0,
                    f64::from(first.min(row)) * dy,
                    x1,
                    f64::from(past.max(row + 1)) * dy,
                ));
                comparable(window.inflate(self.margin, self.margin))
            })?;
        let ground = self.color(axis, column, flank);
        if ground[3] != 255 {
            return None;
        }
        let background = pixel_luma(ground);
        let mut site = Site {
            point: axis.point(Point::new(x0 + dx * 0.5, (lo + hi) * 0.5)),
            ratio: 1.0,
            ink: false,
        };
        for row in first..past {
            let pixel = self.color(axis, column, row);
            if pixel[3] != 255 {
                return None;
            }
            // Geometry and ordering already excluded other contributors.
            // Compare the finished bytes for optical separation, not identity.
            site.ink |= pixel != ground;
            let ratio = contrast(pixel_luma(pixel), background);
            if ratio > site.ratio {
                site.ratio = ratio;
                site.point = axis.point(Point::new(x0 + dx * 0.5, (f64::from(row) + 0.5) * dy));
            }
        }
        if site.ink || crosses {
            return Some(site);
        }
        let core = interior?;
        let row = (first..past).find(|&row| {
            let y0 = f64::from(row) * dy;
            contains_krect(
                core,
                Rect::new(x0, y0, x1, y0 + dy).inflate(self.margin, self.margin),
            )
        })?;
        site.point = axis.point(Point::new(x0 + dx * 0.5, (f64::from(row) + 0.5) * dy));
        Some(site)
    }
}

fn pixel_luma([r, g, b, _]: [u8; 4]) -> f64 {
    luminance([linear_channel(r), linear_channel(g), linear_channel(b)])
}
#[derive(Clone, Copy)]
struct Witness {
    mark: usize,
    point: Point,
}

#[derive(Default)]
struct Count {
    affected: usize,
    witness: Option<Witness>,
}

impl Count {
    fn add(&mut self, witness: Witness) {
        self.affected += 1;
        self.witness.get_or_insert(witness);
    }
}

#[derive(Default)]
struct Review {
    coverage: PublicationCoverage,
    weak: Count,
    lowest: Option<f64>,
    unknown: Count,
    partial: Count,
    clipped: Count,
    covered: Count,
    indistinguishable: Count,
}

impl Review {
    fn findings(
        &self,
        scene: &Scene,
        check: PublicationCheck,
        findings: &mut Vec<PublicationFinding>,
    ) -> Result<()> {
        let c = self.coverage;
        let threshold = if check == PublicationCheck::TextContrast {
            4.5
        } else {
            3.0
        };
        let candidates = c.measured + c.unknown + c.disabled + c.invisible;
        for (reason, severity, count, checked, measured, message) in [
            ("weak_contrast", Advisory, &self.weak, c.measured, self.lowest, "At least one attributed site falls below the engineering screen."),
            ("unknown_attribution", Limitation, &self.unknown, c.measured + c.unknown, None, "No attributable local pixel witness; review overlaps, paint, geometry and backdrop."),
            ("partial_attribution", Limitation, &self.partial, c.measured, None, "Some attempted sites were not attributable; measured sites describe only part of the occurrence."),
            ("clipped_out", Advisory, &self.clipped, candidates, None, "Clipped out of the frozen page."),
            ("overpainted", Advisory, &self.covered, candidates, None, "Fully covered by later opaque paint."),
            ("no_sampled_separation", Advisory, &self.indistinguishable, c.measured, None, "At least one site has no distinguishable ink at this pixel size and backdrop."),
        ] {
            let Some(witness) = count.witness else { continue };
            findings.try_reserve(1).map_err(|error| crate::Error::Render(format!("publication findings: {error}").into()))?;
            findings.push(PublicationFinding {
                severity, check, measured, unit: measured.map(|_| "ratio"),
                message: if measured.is_some() { format!("{message} Threshold: {threshold}:1.") } else { message.into() },
                site: Some(scene.site(&scene.marks[witness.mark], witness.point)?),
                scale_scope: None,
                local_counts: Some((count.affected, checked)),
                reason: Some(reason),
            });
        }
        Ok(())
    }
}

fn accumulate(total: &mut PublicationCoverage, add: PublicationCoverage) {
    total.measured += add.measured;
    total.partial += add.partial;
    total.unknown += add.unknown;
    total.disabled += add.disabled;
    total.invisible += add.invisible;
    total.attempted_sites += add.attempted_sites;
    total.measured_sites += add.measured_sites;
    total.weak_sites += add.weak_sites;
}

struct Audit<'a> {
    scene: &'a Scene,
    index: Index,
    pixels: Option<Pixels<'a>>,
    matte: bool,
}

impl Audit<'_> {
    fn covered(&self, i: usize, bounds: Rect) -> bool {
        // Outward tolerance also applies when raster sampling is disabled.
        let margin = self.pixels.as_ref().map_or(0.01, |pixels| pixels.margin);
        let area = bounds.inflate(margin, margin);
        let mut covered = false;
        self.index.query(area, i + 1..self.scene.marks.len(), |j| {
            // Only an independently opaque overpaint gives this proof.
            covered = self.scene.marks[j]
                .flat_covers(area)
                .is_some_and(|flat| flat.opaque);
            ControlFlow::Break(covered)
        });
        covered
    }

    fn comparable(&self, i: usize, window: Rect) -> bool {
        if !contains_krect(self.scene.viewport, window) {
            return false;
        }
        let clear = self
            .index
            .query(window, i + 1..self.scene.marks.len(), |_| {
                ControlFlow::Break(false)
            });
        if !clear {
            return false;
        }
        let mut opaque = self.matte;
        let ground = self.index.query(window, 0..i, |j| {
            match self.scene.marks[j].flat_covers(window) {
                Some(flat) if flat.opaque => {
                    opaque = true;
                    ControlFlow::Break(true)
                }
                Some(_) => ControlFlow::Continue(()),
                None => ControlFlow::Break(false),
            }
        });
        ground && opaque
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite bounds are checked against the device grid before conversion"
    )]
    fn sites(
        &self,
        i: usize,
        pixels: &Pixels<'_>,
        mark: &Mark,
        bounds: Rect,
        mut observe: impl FnMut(Option<Site>),
    ) -> Result<()> {
        let (Some(profile), Some(clip)) = (&mark.profile, mark.site.rect_clip) else {
            return Ok(());
        };
        if mark.site.group || !mark.geometry.is_finite() {
            return Ok(());
        }
        let axis = if bounds.width() / pixels.step.x >= bounds.height() / pixels.step.y {
            Axis::X
        } else {
            Axis::Y
        };
        let oriented = axis.rect(bounds);
        let dx = axis.point(pixels.step).x;
        let columns = match axis {
            Axis::X => pixels.buffer.width(),
            Axis::Y => pixels.buffer.height(),
        };
        // A compact native point has a central site. Don't summarize the
        // antialiased tips of a resolved circle as its weakest ink. This same
        // stripe still reads partial coverage when the whole mark is subpixel.
        let local_edge = mark
            .flat
            .as_ref()
            .is_some_and(|flat| matches!(flat.region, FlatRegion::Rect(_)));
        let stations: &[f64] = if mark.marker {
            &[0.5]
        } else if local_edge && oriented.height() / axis.point(pixels.step).y > f64::from(MAX_SPAN)
        {
            // Sample the middle of each interval along broad faces rather
            // than repeatedly landing on evenly spaced grid boundaries.
            &EDGE_STATIONS
        } else {
            &STATIONS
        };
        let mut previous = None;
        for &fraction in stations {
            operation::check()?;
            let coordinate = ((oriented.x0 + fraction * oriented.width()) / dx).floor();
            if !(0.0..f64::from(columns)).contains(&coordinate) {
                continue;
            }
            let column = coordinate as u32;
            if previous == Some(column) {
                continue;
            }
            previous = Some(column);
            let x0 = f64::from(column) * dx;
            let section = profile.section(bounds, axis, (x0, x0 + dx), pixels.margin)?;
            observe(section.and_then(|section| {
                pixels.site(axis, column, section, local_edge, |window| {
                    contains_krect(clip, window) && self.comparable(i, window)
                })
            }));
        }
        Ok(())
    }

    fn observe(
        &self,
        i: usize,
        mark: &Mark,
        contrast: &mut Review,
        visibility: &mut Review,
        threshold: f64,
    ) -> Result<()> {
        let witness = |point| Witness { mark: i, point };
        let center = witness(mark.geometry.center());
        let covered = mark.bounds.is_some_and(|bounds| self.covered(i, bounds));
        let Some(bounds) = mark.bounds.filter(|_| !covered) else {
            contrast.coverage.invisible += 1;
            visibility.coverage.invisible += 1;
            if covered {
                visibility.covered.add(center);
            } else {
                visibility.clipped.add(center);
            }
            return Ok(());
        };
        let Some(pixels) = &self.pixels else {
            contrast.coverage.disabled += 1;
            visibility.coverage.disabled += 1;
            return Ok(());
        };
        let mut attempted = 0;
        let mut measured = 0;
        let mut weak = 0;
        let mut lowest = None;
        let mut indistinguishable = None;
        self.sites(i, pixels, mark, bounds, |sample| {
            attempted += 1;
            let Some(sample) = sample else { return };
            measured += 1;
            if sample.ratio < threshold {
                weak += 1;
                if lowest
                    .as_ref()
                    .is_none_or(|(ratio, _)| sample.ratio < *ratio)
                {
                    lowest = Some((sample.ratio, witness(sample.point)));
                }
            }
            if !sample.ink {
                indistinguishable.get_or_insert(witness(sample.point));
            }
        })?;
        contrast.coverage.weak_sites += weak;
        if let Some((ratio, site)) = lowest {
            contrast.weak.add(site);
            if contrast.lowest.is_none_or(|lowest| ratio < lowest) {
                contrast.lowest = Some(ratio);
                contrast.weak.witness = Some(site);
            }
        }
        if let Some(site) = indistinguishable {
            visibility.indistinguishable.add(site);
        }
        for review in [contrast, visibility] {
            review.coverage.attempted_sites += attempted;
            review.coverage.measured_sites += measured;
            if measured == 0 {
                review.coverage.unknown += 1;
                review.unknown.add(center);
            } else {
                review.coverage.measured += 1;
                if measured < attempted {
                    review.coverage.partial += 1;
                    review.partial.add(center);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn review(
    scene: &Scene,
    sample: Option<&PixelBuffer>,
    spec: PublicationSpec,
    findings: &mut Vec<PublicationFinding>,
) -> Result<[PublicationCoverage; 3]> {
    let audit = Audit {
        scene,
        index: Index::new(scene)?,
        pixels: sample.map(|pixels| Pixels::new(pixels, scene.viewport)),
        matte: spec.get_matte().is_some(),
    };
    // Owner IDs distinguish actual placements, panels and layers even when
    // their local PanelPath or declaration slot is reused.
    let mut groups: HashMap<Option<usize>, [Review; 3]> = HashMap::new();
    for (i, mark) in scene.marks.iter().enumerate() {
        checkpoint(i)?;
        let Some(class) = mark.class else { continue };
        if !groups.contains_key(&mark.site.node) {
            groups.try_reserve(1).map_err(|error| {
                crate::Error::Render(format!("publication appearance groups: {error}").into())
            })?;
        }
        let [text, marks, visibility] = groups.entry(mark.site.node).or_default();
        match class {
            Class::Text => audit.observe(i, mark, text, visibility, 4.5)?,
            Class::Mark => audit.observe(i, mark, marks, visibility, 3.0)?,
        }
    }
    let mut totals = [PublicationCoverage::default(); 3];
    let first = findings.len();
    let checks = [
        PublicationCheck::TextContrast,
        PublicationCheck::MarkContrast,
        PublicationCheck::MarkVisibility,
    ];
    for group in groups.values() {
        operation::check()?;
        for ((review, total), check) in group.iter().zip(&mut totals).zip(checks) {
            accumulate(total, review.coverage);
            review.findings(scene, check, findings)?;
        }
    }
    findings[first..].sort_unstable_by_key(|f| {
        (
            f.site().map(|site| site.item),
            f.check().as_str(),
            f.reason(),
        )
    });
    Ok(totals)
}

#[cfg(test)]
thread_local! {
    static QUERY_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn coincident_occurrences_have_bounded_query_visits() -> Result<()> {
    use crate::output::{PixelFormat, RowOrder};
    let viewport = Rect::new(0., 0., 160., 100.);
    let buffer = PixelBuffer::new(
        vec![255; 160 * 100 * 4],
        160,
        100,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let spec = PublicationSpec::custom(40.)?;
    for n in [1024_usize, 2048] {
        let mut scene = Scene {
            viewport,
            ..Scene::default()
        };
        for index in 0..n {
            scene.push(
                Occurrence {
                    index,
                    node: None,
                    group: false,
                    rect_clip: Some(viewport),
                },
                Some(Class::Mark),
                Rect::new(10., 59., 110., 61.),
                false,
                None,
                Some(Profile::Box),
                false,
            )?;
        }
        QUERY_VISITS.set(0);
        let [_, counts, _] = review(&scene, Some(&buffer), spec, &mut Vec::new())?;
        assert_eq!(counts.unknown, n);
        assert_eq!(counts.measured_sites, 0);
        let height = n.ilog2() as usize + 1;
        assert!(QUERY_VISITS.get() <= 4 * height * (1 + 2 * STATIONS.len()) * n);
    }
    Ok(())
}

#[test]
fn flat_polygon_ground_requires_one_region_across_the_whole_stripe() -> Result<()> {
    let mut shape = BezPath::new();
    shape.move_to((0., 2.));
    shape.line_to((100., 10.));
    shape.line_to((100., 30.));
    shape.line_to((0., 20.));
    shape.close_path();
    let paint = PublicationPaint::Solid(crate::Color::rgba(0, 0, 0, 0.5)?);
    let band = Flat::from_fill(shape, FillRule::NonZero, &paint, true).unwrap();
    assert!(!band.opaque);
    assert!(band.covers(Rect::new(48., 12., 50., 18.)));
    assert!(!band.covers(Rect::new(48., 5., 50., 12.)));
    assert!(!band.covers(Rect::new(48., 2., 50., 4.)));
    Ok(())
}

#[test]
fn indistinguishable_pixels_need_a_witness_inside_the_fill() -> Result<()> {
    use crate::output::{PixelFormat, RowOrder};
    use kurbo::Circle;

    let viewport = Rect::new(0., 0., 32., 32.);
    let buffer = PixelBuffer::new(
        vec![255; 32 * 32 * 4],
        32,
        32,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let spec =
        PublicationSpec::custom(40.)?.matte(Some(crate::style::OpaqueColor::rgb(255, 255, 255)));
    let center = Point::new(16., 16.);
    let circle = Circle::new(center, 5.).to_path(0.01);
    let mut ring = circle.clone();
    ring.extend(Circle::new(center, 3.).to_path(0.01));
    let rect = Rect::new(11., 11., 21., 21.).to_path(0.01);
    for (path, rule, marker, unproven) in [
        (circle, FillRule::NonZero, true, false),
        (rect, FillRule::NonZero, false, false),
        (ring, FillRule::EvenOdd, true, true),
    ] {
        let mut scene = Scene {
            viewport,
            ..Scene::default()
        };
        let bounds = path.bounding_box();
        scene.push(
            Occurrence {
                index: 0,
                node: None,
                group: false,
                rect_clip: Some(viewport),
            },
            Some(Class::Mark),
            bounds,
            false,
            None,
            Some(Profile::fill(&path, bounds, rule, marker)),
            marker,
        )?;
        let mut findings = Vec::new();
        let [_, contrast, visibility] = review(&scene, Some(&buffer), spec, &mut findings)?;
        assert_eq!(contrast.unknown, usize::from(unproven));
        assert_eq!(visibility.invisible, 0);
        assert_eq!(
            findings
                .iter()
                .any(|f| f.reason() == Some("no_sampled_separation")),
            !unproven
        );
        assert_eq!(
            findings
                .iter()
                .find(|f| f.reason() == Some("weak_contrast"))
                .and_then(PublicationFinding::measured),
            (!unproven).then_some(1.0)
        );
    }
    Ok(())
}

#[test]
fn polyline_sections_preserve_coverage_across_vertex_counts_and_occlusion() -> Result<()> {
    use crate::elements::Path2D;
    use crate::output::{PixelFormat, RowOrder};

    let viewport = Rect::new(0., 0., 660., 430.);
    let buffer = PixelBuffer::new(
        vec![255; 660 * 430 * 4],
        660,
        430,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let spec =
        PublicationSpec::custom(89.)?.matte(Some(crate::style::OpaqueColor::rgb(255, 255, 255)));
    let bounds = Rect::new(0.14 * 660., 0.20 * 430., 0.86 * 660., 0.82 * 430.).inflate(3., 3.);
    let occurrence = |index| Occurrence {
        index,
        node: None,
        group: false,
        rect_clip: Some(viewport),
    };
    for n in [1024, 1025, 4096] {
        let path = PublicationPath::from(Path2D::from_points(
            (0..n).map(|i| {
                let t = f64::from(i) / f64::from(n - 1);
                (0.14 + 0.72 * t, 0.20 + 0.59 * t + 0.03 * t * t)
            }),
            false,
        )?);
        let mut scene = Scene {
            viewport,
            ..Scene::default()
        };
        scene.push(
            occurrence(0),
            Some(Class::Mark),
            bounds,
            false,
            None,
            Some(Profile::pen(
                &path,
                Affine::scale_non_uniform(660., 430.),
                3.,
            )),
            false,
        )?;
        let [_, clear, _] = review(&scene, Some(&buffer), spec, &mut Vec::new())?;
        assert_eq!(
            (clear.measured_sites, clear.attempted_sites),
            (9, 9),
            "{n} vertices"
        );

        scene.push(
            occurrence(1),
            None,
            Rect::new(326., 0., 334., 430.),
            false,
            None,
            None,
            false,
        )?;
        let [_, covered, _] = review(&scene, Some(&buffer), spec, &mut Vec::new())?;
        assert_eq!(
            (covered.measured_sites, covered.attempted_sites),
            (8, 9),
            "{n} vertices"
        );
        assert_eq!(covered.partial, 1);
    }
    Ok(())
}
