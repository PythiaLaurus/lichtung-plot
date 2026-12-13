//! Index the selected line without copying its glyphs or shaping substrings.
//! A paint boundary may occur inside a connected unit. Conversely a single
//! shaped run may contribute many independently oriented clusters.

use super::{scale_design, ExactRational, ResolvedTextContent, ShapedTextRun, TextSourceSpan};
use crate::data::source::reserve_source;
use crate::layout::unicode16::reserve;
use crate::text::{PathTextMetrics, PathTextUnit};
use crate::{Error, Result};
use std::ops::Range;
use unicode_script::Script;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) glyphs: Range<usize>,
    pub(crate) span: TextSourceSpan,
    pub(crate) unit: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PathPlan {
    pub(crate) clip: Option<TravelClip>,
    pub(crate) unit_clips: Vec<Option<UnitClip>>,
    // Rigid lines store only continuous decorations. A bent line stores
    // its entire visual stream here and the mapped logical box alongside.
    pub(crate) fills: Vec<PathFill>,
    pub(crate) bent_logical: Option<kurbo::Rect>,
    // Actual pre-cut pen ink when a prepared image had only a layout envelope.
    pub(crate) bent_pen_ink: Option<super::TextInkBounds>,
    pub(crate) metrics: PathTextMetrics,
    pub(crate) runs: Vec<Vec<Piece>>,
    pub(crate) objects: Vec<usize>,
    pub(crate) rigid: bool,
    pub(crate) straight: bool,
    pub(crate) split_join: bool,
}

impl Eq for PathPlan {}

/// One finite convex mask in pivot coordinates. An empty mask keeps
/// source and placement but contributes no paint.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UnitClip(pub(crate) kurbo::BezPath);
impl Eq for UnitClip {}

/// Two normal cuts in top-down CSS coordinates relative to the rounded
/// text pivot. The long edges lie outside all ink, including displaced runs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TravelClip([kurbo::Point; 4]);
impl Eq for TravelClip {}

impl TravelClip {
    #[expect(
        clippy::cast_precision_loss,
        reason = "selected line ink in CSS quanta"
    )]
    pub(crate) fn new(
        [a, b]: [kurbo::Point; 2],
        tangent: kurbo::Vec2,
        origin: kurbo::Vec2,
        line: &super::TextLinePlan,
    ) -> Result<Self> {
        let half = line.ink_quanta.map_or(0., |v| {
            (v.bottom as f64).abs().max((v.top as f64).abs()) / 1024.
        }) + 1.;
        let n = kurbo::Vec2::new(-tangent.y, tangent.x) * half;
        let corners = [a - n, b - n, b + n, a + n];
        if corners.iter().any(|p| !p.is_finite())
            || corners[0] == corners[1]
            || corners[0] == corners[3]
        {
            return Err(Error::Render("unrepresentable pathtext clip ports".into()));
        }
        Ok(Self(corners.map(|p| p - origin)))
    }

    pub(crate) fn at(&self, pivot: kurbo::Vec2) -> kurbo::BezPath {
        let [a, b, c, d] = self.0.map(|p| p + pivot);
        let mut path = kurbo::BezPath::new();
        path.move_to(a);
        for corner in [b, c, d] {
            path.line_to(corner);
        }
        path.close_path();
        path
    }

    // Intersect collision envelopes in pen space, before rotation.
    fn pen_range(&self, frame: kurbo::Affine) -> (f64, f64) {
        let inverse = frame.inverse();
        let project = |p: kurbo::Point| (inverse * p).x;
        let a = project(self.0[0]);
        let b = project(self.0[1]);
        (a.min(b), a.max(b))
    }
}

// An unsafe boundary can mean just pair kerning in alphabetic text: the
// positioned advances already account for that. Retain contextual groups
// in joining and complex scripts, following logical (not paint) order.
fn connected(run: &ShapedTextRun, glyphs: Range<usize>) -> bool {
    !matches!(run.script, Script::Latin | Script::Greek | Script::Cyrillic)
        && run.glyphs[glyphs].iter().any(|g| g.unsafe_to_break)
}

// Selectable replay alone needs UTF-8 spans. Internal boundaries are
// monotone buffer clusters; outer boundaries include skipped controls.
fn logical_spans(run: &ShapedTextRun, pieces: &mut [Piece], rtl: bool) {
    for piece in pieces {
        let range = &piece.glyphs;
        if rtl {
            if range.end < run.glyphs.len() {
                piece.span.start_byte = run.glyphs[range.end - 1].cluster;
            }
            if range.start > 0 {
                piece.span.end_byte = run.glyphs[range.start - 1].cluster;
            }
        } else {
            if range.start > 0 {
                piece.span.start_byte = run.glyphs[range.start].cluster;
            }
            if range.end < run.glyphs.len() {
                piece.span.end_byte = run.glyphs[range.end].cluster;
            }
        }
    }
}

/// Boundaries of isolated SVG opacity groups, attached only to the
/// first and last paints they enclose. Inner groups finish first.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct OpacityGroups {
    pub(crate) open: Vec<f32>,
    pub(crate) close: usize,
}

/// A closed nonzero fill in top-down CSS px. At freeze time pen fills
/// become relative to the canonical pivot. Replay only translates them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PathFill {
    pub(crate) after_run: usize,
    pub(crate) paint: crate::Color,
    pub(crate) groups: Option<Box<OpacityGroups>>,
    pub(crate) path: kurbo::BezPath,
    pub(crate) extensions: Option<kurbo::Rect>,
}
impl Eq for PathFill {}

impl PathFill {
    pub(crate) fn pen(path: kurbo::BezPath, paint: crate::Color) -> Self {
        Self {
            after_run: 0,
            paint,
            groups: None,
            path,
            extensions: None,
        }
    }
}

/// Complete visual pen, validated independently of available travel.
#[derive(Default)]
pub(crate) struct PathUnits {
    runs: Vec<Vec<Piece>>,
    objects: Vec<usize>,
    split_join: bool,
    ends: Vec<i64>,
}

impl PathUnits {
    pub(crate) fn for_line(
        line: &super::TextLinePlan,
        size: f64,
        allow_empty: bool,
    ) -> Result<Self> {
        let mut plan = Self::default();
        if allow_empty && line.source_span.range().is_empty() {
            return Ok(plan);
        }
        reserve_source(&mut plan.runs, line.runs.len())?;
        reserve_source(&mut plan.objects, line.objects.len())?;
        let mut objects = line.objects.iter().peekable();
        let mut ends = Vec::new();
        let mut pen = ExactRational::ZERO;
        let mut previous = None;
        for i in 0..=line.runs.len() {
            while let Some(object) = objects.next_if(|o| o.before_run == i) {
                previous = None;
                plan.objects.push(ends.len());
                pen = pen.add(&object.advance, "pathtext box advance")?;
                reserve(&mut ends, 1)?;
                ends.push(pen.nearest_even_i64("pathtext box end")?);
            }
            let Some(run) = line.runs.get(i) else { break };
            let mut pieces: Vec<Piece> = Vec::new();
            let rtl = !run.bidi_level.is_multiple_of(2);
            let mut first = 0;
            for cluster in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
                crate::operation::check()?;
                let end = first + cluster.len();
                let unsafe_start = connected(run, first..end);
                let join = previous.is_some_and(|(level, unsafe_prev)| {
                    level == run.bidi_level && if rtl { unsafe_prev } else { unsafe_start }
                });
                previous = Some((run.bidi_level, unsafe_start));
                // Accumulate exact advances before rounding each absolute
                // boundary. Neither offsets nor ink bearings advance the pen.
                let design = cluster.iter().map(|g| i64::from(g.design_x_advance)).sum();
                let advance = scale_design(design, run.scale(size.into()), run.units_per_em)?;
                pen = pen.add(&advance, "pathtext cluster advance")?;
                let x = pen.nearest_even_i64("pathtext cluster end")?;
                if join {
                    *ends.last_mut().expect("preceding cluster") = x;
                } else {
                    reserve(&mut ends, 1)?;
                    ends.push(x);
                }
                if join && first > 0 {
                    pieces.last_mut().expect("preceding piece").glyphs.end = end;
                } else {
                    plan.split_join |= join;
                    reserve(&mut pieces, 1)?;
                    pieces.push(Piece {
                        glyphs: first..end,
                        unit: ends.len() - 1,
                        span: run.source_span,
                    });
                }
                first = end;
            }
            logical_spans(run, &mut pieces, rtl);
            plan.runs.push(pieces);
        }
        if ends.last().copied() != Some(line.logical_advance_quanta) {
            return Err(Error::Render(
                "pathtext requires a nonempty shaped line with a resolved advance".into(),
            ));
        }
        if ends[0] < 0 || !ends.is_sorted() {
            return Err(Error::Render(
                "pathtext cannot station a negative cluster advance".into(),
            ));
        }
        plan.ends = ends;
        Ok(plan)
    }

    pub(crate) fn place(
        self,
        mut metrics: PathTextMetrics,
        mut place: impl FnMut(f64, f64) -> Result<PathTextUnit>,
    ) -> Result<PathPlan> {
        reserve_source(&mut metrics.units, self.ends.len())?;
        let mut start = 0;
        for end in self.ends {
            #[expect(clippy::cast_precision_loss, reason = "selected absolute CSS quanta")]
            metrics
                .units
                .push(place(start as f64 / 1024., end as f64 / 1024.)?);
            start = end;
        }
        Ok(PathPlan {
            clip: None,
            unit_clips: Vec::new(),
            metrics,
            fills: Vec::new(),
            bent_logical: None,
            bent_pen_ink: None,
            runs: self.runs,
            objects: self.objects,
            rigid: true,
            straight: false,
            split_join: self.split_join,
        })
    }
}

impl PathPlan {
    // Even a single rigid cluster may have a curved decoration.
    pub(crate) fn individual(&self) -> bool {
        !self.rigid || !self.fills.is_empty() || !self.unit_clips.is_empty()
    }
}

pub(crate) fn needs_path_ink(paths: &[PathPlan]) -> bool {
    paths.len() > 1
        || paths
            .first()
            .is_some_and(|p| p.individual() || p.clip.is_some())
}

pub(crate) fn visit_ink(
    paths: &[PathPlan],
    text: &ResolvedTextContent,
    clip: Option<crate::layout::Rect>,
    mut visit: impl FnMut(kurbo::Rect) -> Result<()>,
) -> Result<()> {
    for (path, line) in paths.iter().zip(&text.lines) {
        crate::operation::check()?;
        path.visit_ink(line, text.style.paint, clip, &mut visit)?;
    }
    Ok(())
}

impl PathPlan {
    /// Top-down paint boxes relative to the command pivot. Clip continuous
    /// fills before taking their bounds: the entire clip may lie in a hole.
    fn visit_ink(
        &self,
        line: &super::TextLinePlan,
        paint: crate::Color,
        clip: Option<crate::layout::Rect>,
        mut visit: impl FnMut(kurbo::Rect) -> Result<()>,
    ) -> Result<()> {
        use crate::layout::InkExtent;
        use crate::render::ink::{geometry, Precision};
        use kurbo::Shape;
        for band in &self.fills {
            if band.path.is_empty() || band.paint.get_alpha() == 0. {
                continue;
            }
            let mut bounds = band.path.bounding_box();
            if let Some(clip) = clip.filter(|r| {
                bounds.x0 < r.left()
                    || bounds.y0 < r.top()
                    || bounds.x1 > r.left() + r.width()
                    || bounds.y1 > r.top() + r.height()
            }) {
                match geometry::filled_path(
                    &band.path,
                    crate::style::FillRule::NonZero,
                    clip,
                    Precision::OutwardQuantum,
                )? {
                    InkExtent::Empty => continue,
                    InkExtent::Bounds(rect) => {
                        bounds = kurbo::Rect::from_origin_size(
                            (rect.left(), rect.top()),
                            (rect.width(), rect.height()),
                        );
                    }
                    InkExtent::Unknown => {
                        return Err(Error::Render(
                            "cannot establish clipped pathtext fill".into(),
                        ))
                    }
                }
            }
            visit(bounds)?;
        }
        if self.bent_logical.is_some() {
            return Ok(());
        }
        let travel = self
            .clip
            .as_ref()
            .map(|clip| clip.pen_range(self.metrics.units[0].transform()));
        // An unsplit line retains rectangular prose rules in the run.
        line.visit_ink(paint, self.individual().then_some(self), |id, ink| {
            let mut rect = ink.rect();
            if let Some((start, end)) = travel {
                rect.x0 = rect.x0.max(start);
                rect.x1 = rect.x1.min(end);
                if rect.x0 >= rect.x1 {
                    return Ok(());
                }
            }
            let frame = self.metrics.units[id].transform();
            let Some(Some(mask)) = self.unit_clips.get(id) else {
                return visit(frame.transform_rect_bbox(rect));
            };
            if mask.0.is_empty() {
                return Ok(());
            }
            // A tilted port can miss the support even when the two
            // enclosing boxes overlap. Clip before taking page extrema.
            let mask = geometry::ClipPath {
                path: mask.0.clone(),
                rule: crate::style::FillRule::NonZero,
            };
            let region = match clip {
                Some(region) => region,
                None => mask.bounds()?,
            };
            match geometry::masked_rectangle(
                crate::layout::Rect::new(rect.x0, rect.y0, rect.width(), rect.height())?,
                frame,
                region,
                &[mask],
            )? {
                InkExtent::Bounds(b) => visit(kurbo::Rect::from_origin_size(
                    (b.left(), b.top()),
                    (b.width(), b.height()),
                )),
                InkExtent::Empty => Ok(()),
                InkExtent::Unknown => Err(Error::Render(
                    "cannot establish pathtext unit support at clip port".into(),
                )),
            }
        })
    }
}
