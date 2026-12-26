//! Unified slot, side, spine, width-normalization, and profile-interpolation geometry for Violin.

use super::{close_half_profile, close_mirrored_profile, project_pair, PreparedViolinProfile};
use crate::builder::PlotDescription;
use crate::data::source::{collect_source, reserve_source};
use crate::layout::Projection;
use crate::plots::{PositionKind, PositionOffset, Side, ViolinSide, ViolinSpine};
use crate::render::backend::Point2D;
use crate::{Error, Result};

/// Resolved painting side and flat-edge spine for one violin group.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ResolvedSideMode {
    /// Full mirrored violin around `center`.
    Both,
    /// Single half-violin with flat edge at `spine`, extending in `dir` (`-1.0` or `+1.0`)
    /// up to `excursion` when `q = 1.0`.
    Half {
        spine: f64,
        dir: f64,
        excursion: f64,
    },
}

/// Complete position-axis geometry for one prepared violin group.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ViolinSlotGeometry {
    /// Subslot center on the position axis.
    pub(crate) center: f64,
    /// Effective post-gap subslot width.
    pub(crate) width: f64,
    /// Side/spine layout within the subslot.
    pub(crate) mode: ResolvedSideMode,
}

impl ViolinSlotGeometry {
    /// Position-axis `(low, high)` bounds of the violin body at normalized width `q` in `[0, 1]`.
    pub(crate) fn bounds_at(self, q: f64) -> (f64, f64) {
        let q = q.max(0.0);
        match self.mode {
            ResolvedSideMode::Both => {
                let half = 0.5 * self.width * q;
                (self.center - half, self.center + half)
            }
            ResolvedSideMode::Half {
                spine,
                dir,
                excursion,
            } => {
                let edge = spine + dir * excursion * q;
                if dir < 0.0 {
                    (edge, spine)
                } else {
                    (spine, edge)
                }
            }
        }
    }

    /// Position-axis `(box_low, box_high, whisker_center)` for `ViolinInner::Box`.
    pub(crate) fn box_bounds(self, box_half_width: f64) -> (f64, f64, f64) {
        match self.mode {
            ResolvedSideMode::Both => (
                self.center - box_half_width,
                self.center + box_half_width,
                self.center,
            ),
            ResolvedSideMode::Half {
                spine,
                dir,
                excursion,
            } => {
                let pad = (excursion * 0.04).min(box_half_width * 0.25);
                let bw = (box_half_width * 2.0).min((excursion - pad).max(0.0) * 0.35);
                let a = spine + dir * pad;
                let b = spine + dir * (pad + bw);
                (a.min(b), a.max(b), 0.5 * (a + b))
            }
        }
    }

    /// Position-axis coordinate for `ViolinInner::Points` and `show_means` cues.
    pub(crate) fn inner_point_pos(self) -> f64 {
        match self.mode {
            ResolvedSideMode::Both => self.center,
            ResolvedSideMode::Half {
                spine,
                dir,
                excursion,
            } => spine + dir * (excursion * 0.06),
        }
    }
}

/// Validated dodge/identity placement policy for Violin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ViolinPlacement {
    /// Legacy/default placement (dodge with 0.72 span for mirrored `Both` without gap,
    /// or 0.8 span for `Split` / non-zero gap).
    Default,
    /// All series share the category center (`Position::identity()`).
    Identity,
    /// Explicit dodge with full slot span and optional local compaction.
    Dodge { span: f64, compact: bool },
}

pub(crate) fn resolve_placement(chart: &PlotDescription) -> Result<ViolinPlacement> {
    let steps = chart.payload.position.steps();
    match steps {
        [] => Ok(ViolinPlacement::Default),
        [step] => {
            step.validate()?;
            match step.kind() {
                PositionKind::Identity => Ok(ViolinPlacement::Identity),
                PositionKind::Dodge => {
                    let span = match step.offsets() {
                        [Some(PositionOffset::Slot(v)), None]
                        | [None, Some(PositionOffset::Slot(v))] => v,
                        [None, None] => 0.8,
                        _ => {
                            return Err(Error::Data(
                                "violin dodge position requires a slot-fraction span".into(),
                            ));
                        }
                    };
                    Ok(ViolinPlacement::Dodge {
                        span,
                        compact: step.get_compact(),
                    })
                }
                _ => Err(Error::Data(
                    "violin position supports only identity or dodge".into(),
                )),
            }
        }
        _ => Err(Error::Data(
            "violin position supports at most one identity or dodge step".into(),
        )),
    }
}

/// Validate explicit `ViolinSide::split_by(...)` and `series_order` against the full declared series levels.
pub(crate) fn validate_series_declarations(
    chart: &PlotDescription,
    full_series_levels: &[String],
) -> Result<()> {
    let spec = chart.violin_spec();
    if let Some(order) = &spec.series_order {
        for level in full_series_levels {
            if !order.iter().any(|item| item == level) {
                return Err(Error::Data(
                    format!("violin series_order is missing observed series level {level:?}")
                        .into(),
                ));
            }
        }
    }
    if let ViolinSide::Split {
        sides: Some(mapping),
        ..
    } = &spec.side
    {
        if full_series_levels.is_empty() {
            return Err(Error::Data(
                "violin split_by requires a series dimension".into(),
            ));
        }
        for (key, _) in mapping {
            if !full_series_levels.iter().any(|level| level == key) {
                return Err(Error::Data(
                    format!("violin split_by: unknown series key {key:?}").into(),
                ));
            }
        }
        for level in full_series_levels {
            if !mapping.iter().any(|(key, _)| key == level) {
                return Err(Error::Data(
                    format!("violin split_by: missing side assignment for series key {level:?}")
                        .into(),
                ));
            }
        }
    }
    Ok(())
}

/// Resolve the side (`Left` or `Right`) for a group in `ViolinSide::Split` mode,
/// using the full declared series order (or explicit `sides` mapping).
pub(crate) fn resolve_split_side(
    spec_side: &ViolinSide,
    series_label: Option<&str>,
    full_series_index: usize,
) -> Side {
    if let ViolinSide::Split {
        sides: Some(mapping),
        ..
    } = spec_side
    {
        if let Some(label) = series_label {
            if let Some((_, side)) = mapping.iter().find(|(k, _)| k == label) {
                return *side;
            }
        }
    }
    if full_series_index.is_multiple_of(2) {
        Side::Left
    } else {
        Side::Right
    }
}

/// Compute the unified `ViolinSlotGeometry` for one violin group.
#[expect(
    clippy::too_many_arguments,
    reason = "pure geometry function taking explicit slot, series, and override parameters"
)]
pub(crate) fn compute_slot_geometry(
    chart: &PlotDescription,
    placement: ViolinPlacement,
    x_index: usize,
    series_label: Option<&str>,
    full_series_index: usize,
    full_series_count: usize,
    slot_series_index: usize,
    slot_series_count: usize,
    body_width_override: Option<f64>,
) -> ViolinSlotGeometry {
    let spec = chart.violin_spec();
    let base_center = x_index as f64 + 0.5;
    let gap = spec.gap;
    let is_split = matches!(spec.side, ViolinSide::Split { .. });

    let (center, width) = match placement {
        ViolinPlacement::Identity => {
            let full_w = body_width_override.unwrap_or(0.8);
            (base_center, full_w * (1.0 - gap))
        }
        ViolinPlacement::Dodge { span, compact } => {
            let (idx, count) = if compact {
                (slot_series_index, slot_series_count)
            } else {
                (full_series_index, full_series_count)
            };
            if count == 0 {
                let full_w = body_width_override.unwrap_or(span);
                (base_center, full_w * (1.0 - gap))
            } else {
                let subslot = span / count as f64;
                let c = base_center + ((idx as f64 + 0.5) / count as f64 - 0.5) * span;
                let w = body_width_override.unwrap_or(subslot * (1.0 - gap));
                (c, w)
            }
        }
        ViolinPlacement::Default => {
            if full_series_count == 0 {
                let full_w = body_width_override.unwrap_or(0.8);
                (base_center, full_w * (1.0 - gap))
            } else if is_split || gap > 0.0 {
                let span = 0.8;
                let subslot = span / full_series_count as f64;
                let c = base_center
                    + ((full_series_index as f64 + 0.5) / full_series_count as f64 - 0.5) * span;
                let w = body_width_override.unwrap_or(subslot * (1.0 - gap));
                (c, w)
            } else {
                // Preserve exact legacy mirrored violin grouped layout.
                let span = 0.72;
                let c = base_center
                    + ((full_series_index as f64 + 0.5) / full_series_count as f64 - 0.5) * span;
                let w = body_width_override
                    .unwrap_or_else(|| (span / full_series_count as f64).min(0.34));
                (c, w)
            }
        }
    };

    let mode = match &spec.side {
        ViolinSide::Both => ResolvedSideMode::Both,
        ViolinSide::Left => ResolvedSideMode::Half {
            spine: center,
            dir: -1.0,
            excursion: 0.5 * width,
        },
        ViolinSide::Right => ResolvedSideMode::Half {
            spine: center,
            dir: 1.0,
            excursion: 0.5 * width,
        },
        ViolinSide::Split { spine, .. } => {
            let side = resolve_split_side(&spec.side, series_label, full_series_index);
            let dir = match side {
                Side::Left => -1.0,
                Side::Right => 1.0,
            };
            match spine {
                ViolinSpine::SlotEdge => {
                    let edge_spine = match side {
                        Side::Left => center + 0.5 * width,
                        Side::Right => center - 0.5 * width,
                    };
                    ResolvedSideMode::Half {
                        spine: edge_spine,
                        dir,
                        excursion: width,
                    }
                }
                ViolinSpine::Center => ResolvedSideMode::Half {
                    spine: center,
                    dir,
                    excursion: 0.5 * width,
                },
            }
        }
    };

    ViolinSlotGeometry {
        center,
        width,
        mode,
    }
}

pub(super) struct Section {
    pub(super) value: f64,
    pub(super) edge: [Point2D; 2],
}

/// Retain both projected boundaries in source order. Each continuous piece
/// owns the same vertices for the polygon and all its cross-sections.
pub(super) struct DisplayProfile<'a> {
    pub(super) pieces: Vec<Vec<Section>>,
    profile: &'a PreparedViolinProfile,
    slot: ViolinSlotGeometry,
    proj: &'a Projection,
    horizontal: bool,
}

impl<'a> DisplayProfile<'a> {
    pub(super) fn new(
        profile: &'a PreparedViolinProfile,
        slot: ViolinSlotGeometry,
        proj: &'a Projection,
        horizontal: bool,
    ) -> Result<Self> {
        let grid = &profile.grid;
        let mut contour = Self {
            pieces: Vec::new(),
            profile,
            slot,
            proj,
            horizontal,
        };
        let spans = crate::coordinates::FloatingAxis::sample_varying_segments(
            (grid[0], grid[grid.len() - 1]),
            contour.breaks(),
        );
        contour.pieces = collect_source(spans.into_iter().map(|(start, end)| {
            let first = grid.partition_point(|&v| v <= start);
            let last = grid.partition_point(|&v| v < end);
            let nodes = std::iter::once((start, contour.width(start)))
                .chain((first..last).map(|i| (grid[i], profile.display_widths[i])))
                .chain(std::iter::once((end, contour.width(end))));
            collect_source(nodes.map(|(value, width)| {
                Ok(Section {
                    value,
                    edge: contour.project(value, width),
                })
            }))
        }))?;
        Ok(contour)
    }

    fn breaks(&self) -> &[crate::coordinates::AxisInterval] {
        if self.horizontal {
            self.proj.x_breaks()
        } else {
            self.proj.y_breaks()
        }
    }

    fn project(&self, value: f64, width: f64) -> [Point2D; 2] {
        let (lo, hi) = self.slot.bounds_at(width);
        [lo, hi].map(|pos| project_pair(self.proj, self.horizontal, pos, value))
    }

    // Cuts are made on the supplied or fitted curve before projection.
    fn width(&self, value: f64) -> f64 {
        let grid = &self.profile.grid;
        let widths = &self.profile.display_widths;
        let i = grid.partition_point(|&v| v < value);
        if i == grid.len() {
            return 0.;
        }
        if grid[i] <= value {
            return widths[i];
        }
        if i == 0 {
            return 0.;
        }
        let (a, b) = (grid[i - 1], grid[i]);
        let t = if (b - a).is_finite() {
            (value - a) / (b - a)
        } else {
            (value * 0.5 - a * 0.5) / (b * 0.5 - a * 0.5)
        };
        crate::numeric::binary::lerp(widths[i - 1], widths[i], t)
    }

    pub(super) fn polygon(&self, piece: &[Section]) -> Result<Vec<Point2D>> {
        let mut pts = Vec::new();
        let cartesian = !self.proj.has_custom_coordinates();
        match self.slot.mode {
            ResolvedSideMode::Both => {
                reserve_source(&mut pts, 2 * piece.len())?;
                pts.extend(piece.iter().map(|n| n.edge[1]));
                pts.extend(piece.iter().rev().map(|n| n.edge[0]));
                if self.profile.close_ends && cartesian {
                    close_mirrored_profile(&mut pts);
                }
            }
            ResolvedSideMode::Half { dir, .. } => {
                let outer = usize::from(dir > 0.);
                reserve_source(&mut pts, piece.len() + 2)?;
                pts.extend(piece.iter().map(|n| n.edge[outer]));
                let low = piece[0].edge[1 - outer];
                let high = piece[piece.len() - 1].edge[1 - outer];
                if self.profile.close_ends {
                    close_half_profile(&mut pts, low, high, self.horizontal, cartesian);
                } else {
                    pts.extend([high, low]);
                }
            }
        }
        Ok(pts)
    }

    pub(super) fn section(&self, value: f64) -> Option<[Point2D; 2]> {
        if self.breaks().iter().any(|gap| gap.contains_open(value)) {
            return None;
        }
        // Joint coordinates have no independent displayed value axis.
        if self.proj.has_custom_coordinates() {
            return Some(self.project(value, self.width(value)));
        }
        let index = self
            .pieces
            .partition_point(|piece| piece[piece.len() - 1].value < value);
        let Some(piece) = self
            .pieces
            .get(index)
            .filter(|piece| piece[0].value <= value)
        else {
            return Some(self.project(value, self.width(value)));
        };
        let i = piece.partition_point(|n| n.value < value);
        if piece[i].value <= value {
            return Some(piece[i].edge);
        }
        let a = piece[i - 1].edge;
        let b = piece[i].edge;
        let coord = |pt: Point2D| if self.horizontal { pt.x } else { pt.y };
        let at = coord(project_pair(
            self.proj,
            self.horizontal,
            self.slot.center,
            value,
        ));
        let span = coord(b[0]) - coord(a[0]);
        if span == 0. {
            return Some(a);
        }
        let t = ((at - coord(a[0])) / span).clamp(0., 1.);
        Some(std::array::from_fn(|j| {
            let lerp = |x: f64, y: f64| (y - x).mul_add(t, x);
            if self.horizontal {
                Point2D::new(at, lerp(a[j].y, b[j].y))
            } else {
                Point2D::new(lerp(a[j].x, b[j].x), at)
            }
        }))
    }
}
