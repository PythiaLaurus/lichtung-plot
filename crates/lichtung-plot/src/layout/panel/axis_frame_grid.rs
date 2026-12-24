use crate::coordinates::AxisRef;
use crate::text::target::{AxisText, LayoutTextSlot};
use crate::Error;

use super::sources::SourceKind;
use super::{
    cells, AuthoredAxisSpec, Axis, AxisSide, AxisTick, DisplayTick, Layout, Projection, TickSource,
};
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{self, FitKind, FitScope, PlanError};
use crate::layout::{PhysicalTextAlignment, ResolvedTextPlan};
use crate::render::backend::{Backend, LineStyle, PlannedTextPlacement, Point2D, TextAnchor};
use crate::text::TextRequestContext;
use crate::theme::spacing::ExactLength;
use crate::theme::AxisLengths;

#[cfg(test)]
mod tests;

impl AuthoredAxisSpec {
    pub(crate) fn validate(&self, axis: &str) -> Result<(), Error> {
        // Compare typed limits and exact ticks only in a common unit. For
        // instance [10 mm, 2 cm] is an increasing physical interval.
        if let Some(units) = self.units.as_deref().filter(|u| u.effective.is_none()) {
            if let Some(reference) = units
                .target
                .as_ref()
                .and_then(crate::units::UnitTarget::fixed_unit)
                .or(units.source.as_ref())
                .or(units.window[0].as_ref())
                .or(units.ticks.as_ref())
            {
                let mut numeric = self.clone();
                numeric.capture_pending(reference);
                numeric.convert_axis(reference)?;
                return numeric.validate(axis);
            }
        }
        self.generation.validate_scale(self.scale.is_log10())?;
        if let Some(message) = &self.window_type_error {
            return Err(Error::Data(format!("{axis}: {message}").into()));
        }
        if let Some((minimum, maximum)) = self.window.map(super::RawWindow::pair) {
            if !minimum.is_finite() || !maximum.is_finite() || minimum >= maximum {
                return Err(Error::Data(
                    format!(
                    "{axis} limits must be finite and strictly ascending; got {minimum}..{maximum}"
                )
                    .into(),
                ));
            }
        }
        if let Some(window) = &self.temporal_window {
            window.validate(axis)?;
        }
        if let Some(ticks) = &self.exact_ticks {
            Axis::validate_tick_source(ticks, self.window.map(super::RawWindow::pair), axis)?;
        }
        if let Some(ticks) = &self.temporal_exact_ticks {
            if ticks.is_empty() {
                return Err(Error::Data(
                    format!("{axis} exact ticks must not be empty").into(),
                ));
            }
            let first_kind = ticks[0].position.temporal_kind();
            for (index, tick) in ticks.iter().enumerate() {
                crate::operation::check()?;
                tick.label
                    .validate_content(&format!("{axis} tick label {index}"))?;
                if tick.position.temporal_kind() != first_kind {
                    return Err(Error::Data(
                        format!(
                            "{axis} exact tick {index} has mismatched type {}",
                            tick.position.type_name()
                        )
                        .into(),
                    ));
                }
            }
            if let (Some(kind), Some(window)) = (first_kind, &self.temporal_window) {
                if kind != window.kind() {
                    return Err(Error::Data(
                        format!(
                            "{axis} exact ticks have type {}, incompatible with {} limits",
                            kind.label(),
                            window.kind().label()
                        )
                        .into(),
                    ));
                }
                let bounds = window.exact_pair();
                let mut prev: Option<i128> = None;
                for (index, tick) in ticks.iter().enumerate() {
                    let raw = tick.position.exact_temporal().expect("temporal tick");
                    if raw < bounds.0 || raw > bounds.1 {
                        return Err(Error::Data(
                            format!(
                                "{axis} exact tick {index} lies outside the closed {} limits",
                                kind.label()
                            )
                            .into(),
                        ));
                    }
                    if let Some(p) = prev {
                        if raw <= p {
                            return Err(Error::Data(
                                format!(
                                    "{axis} exact ticks must be strictly increasing at index {index}"
                                )
                                .into(),
                            ));
                        }
                    }
                    prev = Some(raw);
                }
            }
        }
        Ok(())
    }
}

impl<P> AxisTick<P> {
    /// Construct a tick with an unchanged display label.
    #[must_use]
    pub fn new(position: P, label: impl Into<String>) -> Self {
        Self {
            position,
            label: label.into(),
        }
    }
}

/// Applied only during capture of a selected Canvas occurrence.
#[derive(Default, Clone, Copy)]
pub(crate) struct AxisOmissions {
    pub(crate) ticks: bool,
    pub(crate) title: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct AxisSystemPlan {
    pub(crate) component_visible: [bool; 2],
    projection: Projection,
    semantics: [super::AxisSemanticInputs; 2],
    standard: super::CoordinateLayoutInputs,
    x_axis: FrozenAxisPlan,
    y_axis: FrozenAxisPlan,
    frame: Option<FramePlan>,
    grid: Option<GridPlan>,
    extra_grid: Option<GridPlan>,
    requirements: EdgeSpaceRequirements,
}

impl AxisSystemPlan {
    /// Matrix variable-title roles span their edge cells, but never merge axes'
    /// independent numeric tick groups or the row and column title roles.
    pub(crate) fn uniform_titles(
        plans: &mut [&mut Self],
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<(), PlanError> {
        let mut text = crate::data::source::collect_source(
            plans
                .iter()
                .filter_map(|plan| match side {
                    AxisSide::Bottom => plan.x_axis.title.as_ref(),
                    AxisSide::Left => plan.y_axis.title.as_ref(),
                })
                .map(|(plan, placement)| {
                    Ok(crate::render::backend::PlacedText {
                        plan: plan.clone(),
                        placement: *placement,
                    })
                }),
        )?;
        crate::layout::text::font_fit::uniform_placed(theme, &mut text, scope)?;
        let mut text = text.into_iter();
        for plan in plans {
            let title = match side {
                AxisSide::Bottom => &mut plan.x_axis.title,
                AxisSide::Left => &mut plan.y_axis.title,
            };
            if title.is_some() {
                let selected = text.next().expect("retained Matrix title");
                *title = Some((selected.plan, selected.placement));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct FramePlan {
    sides: [Option<[Point2D; 2]>; 4],
    style: LineStyle,
}

impl FramePlan {
    fn new(
        panel: crate::layout::PixelRect,
        frame: &crate::theme::FrameTheme,
    ) -> Result<Self, Error> {
        let selected = frame.get_sides().drawing_order();
        let segments = [
            [
                Point2D::new(panel.x0, panel.y0),
                Point2D::new(panel.x1, panel.y0),
            ],
            [
                Point2D::new(panel.x1, panel.y0),
                Point2D::new(panel.x1, panel.y1),
            ],
            [
                Point2D::new(panel.x1, panel.y1),
                Point2D::new(panel.x0, panel.y1),
            ],
            [
                Point2D::new(panel.x0, panel.y1),
                Point2D::new(panel.x0, panel.y0),
            ],
        ];
        Ok(Self {
            sides: std::array::from_fn(|index| selected[index].then_some(segments[index])),
            style: crate::theme::axis::stroke_style(frame.get_stroke())?,
        })
    }

    fn outward_edges(&self) -> [f64; 4] {
        let [bottom, right, top, left] = self.sides.each_ref().map(Option::is_some);
        [
            left || bottom || top,
            right || bottom || top,
            bottom || left || right,
            top || left || right,
        ]
        .map(|present| {
            if present {
                f64::from(self.style.width) / 2.0
            } else {
                0.0
            }
        })
    }
}

pub(super) fn minor_label_plan(
    theme: &TextRequestContext<'_, '_>,
    standard: &super::CoordinateLayoutInputs,
    side: AxisSide,
    label: &str,
    max_width: f64,
    scope: &FitScope,
) -> Result<ResolvedTextPlan, PlanError> {
    let mut minor_style = standard.tick_label.clone();
    minor_style.font_size = standard.minor_label_size;
    let align = match side {
        AxisSide::Bottom => crate::text::TextAlignment::Center,
        AxisSide::Left => crate::text::TextAlignment::End,
    };
    fit::measured(fit::text(
        theme,
        label,
        &minor_style,
        max_width,
        align.into(),
        "minor axis tick label",
        scope,
    ))
}

pub(super) fn minor_label_placement(
    plan: &ResolvedTextPlan,
    side: AxisSide,
    parallel: f64,
    anchor: f64,
    minor_len: f64,
) -> PlannedTextPlacement {
    let mut placement = match side {
        AxisSide::Bottom => PlannedTextPlacement::middle(
            Point2D::new(parallel, anchor - minor_len - 2.0 - plan.height() / 2.0),
            TextAnchor::Middle,
            0.0,
        ),
        AxisSide::Left => PlannedTextPlacement::middle(
            Point2D::new(anchor - minor_len - 2.0, parallel),
            TextAnchor::End,
            0.0,
        ),
    };
    crate::layout::text::placement::center_tick_ink(
        &mut placement,
        plan,
        side == AxisSide::Bottom,
        parallel,
    );
    placement
}

#[derive(Debug, Clone)]
pub(crate) struct GridPlan {
    lines: Vec<[Point2D; 2]>,
    style: LineStyle,
}

impl GridPlan {
    fn from_axes(
        grid: Option<&crate::theme::StrokeTheme>,
        x_axis: &FrozenAxisPlan,
        y_axis: &FrozenAxisPlan,
        (x0, x1, y0, y1): (f64, f64, f64, f64),
        replace_default: [bool; 2],
    ) -> Result<Option<Self>, Error> {
        let Some(grid) = grid else {
            return Ok(None);
        };
        let x_ticks = if replace_default[0] {
            &[][..]
        } else {
            &x_axis.ticks
        };
        let y_ticks = if replace_default[1] {
            &[][..]
        } else {
            &y_axis.ticks
        };
        let count = x_ticks
            .len()
            .checked_add(y_ticks.len())
            .ok_or_else(|| Error::Render("grid plan count overflow".into()))?;
        if count == 0 {
            return Ok(None);
        }
        let mut lines = Vec::new();
        fit::reserve(&mut lines, count, "grid geometry")?;
        for tick in x_ticks {
            lines.push([
                Point2D::new(tick.segment[0].x, y0),
                Point2D::new(tick.segment[0].x, y1),
            ]);
        }
        for tick in y_ticks {
            lines.push([
                Point2D::new(x0, tick.segment[0].y),
                Point2D::new(x1, tick.segment[0].y),
            ]);
        }
        Ok(Some(Self {
            lines,
            style: crate::theme::axis::stroke_style(grid)?,
        }))
    }
}

#[derive(Debug, Clone)]
struct FrozenTick {
    position: f64,
    cell: cells::LabelCell,
    // A suppressed empty source has no label. Visibility may instead
    // remove a real label after fitting; retain its selected size.
    label_size: Option<f64>,
    segment: [Point2D; 2],
    label: Option<(ResolvedTextPlan, PlannedTextPlacement)>,
}

type FrozenMinorTick = (
    usize,
    [Point2D; 2],
    Option<(ResolvedTextPlan, PlannedTextPlacement)>,
);

#[derive(Debug, Clone)]
struct FrozenAxisPlan {
    source: TickSource,
    eligible_labels: Vec<usize>,
    ticks: Vec<FrozenTick>,
    minor_ticks: Vec<FrozenMinorTick>,
    break_marks: Vec<[Point2D; 2]>,
    break_style: Option<LineStyle>,
    title: Option<(ResolvedTextPlan, PlannedTextPlacement)>,
    hidden: Vec<(AxisText, f64)>,
    explanations: Vec<(AxisText, (ResolvedTextPlan, PlannedTextPlacement))>,
    temporal_context: Option<(ResolvedTextPlan, PlannedTextPlacement)>,
    context_owner: Option<u32>,
    numeric: [Option<std::sync::Arc<crate::numeric::set::FormattedSet>>; 2],
    tick_style: Option<LineStyle>,
    gutter: f64,
    start_overhang: f64,
    end_overhang: f64,
}

impl AxisSystemPlan {
    pub(crate) fn register_context_owners(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
        panel: &crate::layout::PanelPath,
    ) -> Result<(), Error> {
        for (axis, reference) in [
            (&mut self.x_axis, AxisRef::X),
            (&mut self.y_axis, AxisRef::Y),
        ] {
            axis.register_context_owner(operation, panel, reference)?;
        }
        Ok(())
    }

    pub(crate) fn geometry_snapshot(
        &self,
    ) -> Result<crate::render::geometry::GeometrySnapshot, Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        if let Some(frame) = &self.frame {
            for side in frame.sides.iter().flatten() {
                geometry.line(side, &frame.style, None)?;
            }
        }
        for axis in [&self.x_axis, &self.y_axis] {
            axis.geometry(&mut geometry)?;
        }
        Ok(geometry)
    }
    pub(crate) fn requirements(&self) -> EdgeSpaceRequirements {
        self.requirements
    }

    /// Retain only the sides where overhanging axis ink controls the
    /// allocation. A different density can bring the last label inside
    /// the frame and otherwise re-enable the previous, denser lattice.
    pub(crate) fn endpoint_band(&self, gutters: [f64; 4]) -> [f64; 4] {
        let mut band = [0.; 4];
        let r = self.requirements;
        let extents = [
            (self.x_axis.start_overhang, self.y_axis.gutter, r.left),
            (self.x_axis.end_overhang, 0., r.right),
            (self.y_axis.start_overhang, self.x_axis.gutter, r.bottom),
            (self.y_axis.end_overhang, 0., r.top),
        ];
        for (side, (ink, other, required)) in extents.into_iter().enumerate() {
            if ink > other && (ink * 1024.).ceil() / 1024. >= required {
                band[side] = gutters[side];
            }
        }
        band
    }

    pub(crate) fn reserve_edge_space(&mut self, extra: EdgeSpaceRequirements) {
        self.requirements.left = self.requirements.left.max(extra.left);
        self.requirements.right = self.requirements.right.max(extra.right);
        self.requirements.bottom = self.requirements.bottom.max(extra.bottom);
        self.requirements.top = self.requirements.top.max(extra.top);
    }

    pub(crate) fn set_extra_grid(&mut self, grid: Option<GridPlan>) {
        self.extra_grid = grid;
    }

    pub(crate) fn grid_theme(&self) -> Option<&crate::theme::StrokeTheme> {
        self.standard.axes.get_grid()
    }

    fn frozen_axis(&self, side: usize) -> &FrozenAxisPlan {
        if side == 0 {
            &self.x_axis
        } else {
            &self.y_axis
        }
    }

    pub(crate) fn draw_grid(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        if let Some(grid) = &self.grid {
            for line in &grid.lines {
                backend.draw_line(line, &grid.style)?;
            }
        }
        if let Some(extra) = &self.extra_grid {
            self.draw_clipped_grid(extra, backend)?;
        }
        Ok(())
    }

    pub(crate) fn draw_clipped_grid(
        &self,
        grid: &GridPlan,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        if grid.lines.is_empty() {
            return Ok(());
        }
        crate::render::backend::with_clip(backend, self.projection.panel_box(), |backend| {
            for line in &grid.lines {
                backend.draw_line(line, &grid.style)?;
            }
            Ok(())
        })
    }

    pub(crate) fn draw_axes(
        &self,
        backend: &mut dyn Backend,
        matrix: bool,
        omit: [AxisOmissions; 2],
    ) -> Result<(), Error> {
        if let Some(frame) = &self.frame {
            for side in frame.sides.iter().flatten() {
                backend.draw_line(side, &frame.style)?;
            }
        }
        for ((axis, reference), mask) in [(&self.x_axis, AxisRef::X), (&self.y_axis, AxisRef::Y)]
            .into_iter()
            .zip(omit)
        {
            axis.draw_with_ticks(&reference, backend, None, matrix, mask)?;
        }
        Ok(())
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        self.standard.observe_feedback(round)?;
        for input in &self.semantics {
            input.observe_feedback(round)?;
        }
        for range in [self.projection.x_range(), self.projection.y_range()] {
            round.observe_number(range.0)?;
            round.observe_number(range.1)?;
        }
        for axis in [&self.x_axis, &self.y_axis] {
            axis.observe_feedback(round)?;
        }
        Ok(())
    }
}

mod collection;
mod grid;
mod independent;
pub(crate) use grid::{
    build_plot_grid_lines, validate_borrowed_axis_source, validate_local_grid_lines,
};
pub(crate) use independent::{parallel_tick_requirement, AxisPanelPlan};

impl FrozenAxisPlan {
    fn register_context_owner(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
        panel: &crate::layout::PanelPath,
        reference: AxisRef,
    ) -> Result<(), Error> {
        if self.temporal_context.is_some() {
            self.context_owner =
                crate::elements::picking::axis_context_owner(operation, panel, reference)?;
        }
        Ok(())
    }

    fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<(), Error> {
        for tick in &self.ticks {
            if let Some(style) = &self.tick_style {
                geometry.line(&tick.segment, style, None)?;
            }
            if let Some((plan, placement)) = &tick.label {
                geometry.text(*placement, plan, None)?;
            }
        }
        for (_, seg, label) in &self.minor_ticks {
            if let Some(style) = &self.tick_style {
                geometry.line(seg, style, None)?;
            }
            if let Some((plan, placement)) = label {
                geometry.text(*placement, plan, None)?;
            }
        }
        if let Some(style) = &self.break_style {
            for mark in &self.break_marks {
                geometry.line(mark, style, None)?;
            }
        }
        if let Some((plan, placement)) = &self.title {
            geometry.text(*placement, plan, None)?;
        }
        for (_, (plan, placement)) in &self.explanations {
            geometry.text(*placement, plan, None)?;
        }
        if let Some((plan, placement)) = &self.temporal_context {
            geometry.text(*placement, plan, None)?;
        }
        Ok(())
    }

    fn draw(&self, reference: &AxisRef, backend: &mut dyn Backend) -> Result<(), Error> {
        self.draw_with_ticks(reference, backend, None, false, AxisOmissions::default())
    }

    fn draw_with_ticks(
        &self,
        reference: &AxisRef,
        backend: &mut dyn Backend,
        tick_owner: Option<&mut independent::TickOwnerEmitter<'_>>,
        matrix: bool,
        omit: AxisOmissions,
    ) -> Result<(), Error> {
        let slot = |role| {
            if matrix {
                LayoutTextSlot::MatrixVariable(reference.clone(), role)
            } else {
                LayoutTextSlot::Axis(reference.clone(), role)
            }
        };
        for &(role, size) in &self.hidden {
            backend.hidden_layout_text(slot(role), size)?;
        }
        self.draw_tick_bands(backend, tick_owner, &slot, omit.ticks)?;
        if let Some(style) = &self.break_style {
            for mark in &self.break_marks {
                backend.draw_line(mark, style)?;
            }
        }
        if let Some((plan, placement)) = &self.title {
            if omit.title {
                backend.hidden_layout_text(slot(AxisText::Title), plan.style.font_size)?;
            } else {
                backend.draw_layout_text(slot(AxisText::Title), *placement, plan)?;
            }
        }
        for (role, (plan, placement)) in &self.explanations {
            if omit.ticks {
                backend.hidden_layout_text(slot(*role), plan.style.font_size)?;
            } else {
                backend.draw_layout_text(slot(*role), *placement, plan)?;
            }
        }
        if let Some((plan, placement)) = &self.temporal_context {
            if omit.ticks {
                return backend
                    .hidden_layout_text(slot(AxisText::TimeContext), plan.style.font_size);
            }
            crate::elements::picking::draw_axis_text(
                backend,
                self.context_owner,
                slot(AxisText::TimeContext),
                plan,
                *placement,
            )?;
        }
        Ok(())
    }

    fn draw_tick_bands(
        &self,
        backend: &mut dyn Backend,
        mut tick_owner: Option<&mut independent::TickOwnerEmitter<'_>>,
        slot: &impl Fn(AxisText) -> LayoutTextSlot,
        omit: bool,
    ) -> Result<(), Error> {
        for (index, tick) in self.ticks.iter().enumerate() {
            crate::operation::check()?;
            if omit {
                if let Some(size) = tick.label_size {
                    backend.hidden_layout_text(slot(AxisText::Tick(index)), size)?;
                }
                continue;
            }
            let has_visible_label = tick
                .label
                .as_ref()
                .is_some_and(|(plan, _)| !plan.lines.is_empty());
            let owner = if self.tick_style.is_some() || has_visible_label {
                match tick_owner.as_deref_mut() {
                    Some(emitter) => Some(emitter.register_major(self, index)?),
                    None => None,
                }
            } else {
                None
            };
            if let Some(id) = owner {
                backend.begin_pick_owner(id);
            }
            let result = (|| -> Result<(), Error> {
                if let Some(style) = &self.tick_style {
                    backend.draw_line(&tick.segment, style)?;
                }
                if let Some((plan, placement)) = &tick.label {
                    backend.draw_layout_text(slot(AxisText::Tick(index)), *placement, plan)?;
                } else if let Some(size) = tick.label_size {
                    backend.hidden_layout_text(slot(AxisText::Tick(index)), size)?;
                }
                Ok(())
            })();
            if owner.is_some() {
                backend.end_pick_owner();
            }
            result?;
        }
        for (index, seg, label) in &self.minor_ticks {
            crate::operation::check()?;
            if omit {
                if let Some((plan, _)) = label {
                    backend.hidden_layout_text(
                        slot(AxisText::MinorTick(*index)),
                        plan.style.font_size,
                    )?;
                }
                continue;
            }
            let has_visible_label = label
                .as_ref()
                .is_some_and(|(plan, _)| !plan.lines.is_empty());
            let owner = if self.tick_style.is_some() || has_visible_label {
                match tick_owner.as_deref_mut() {
                    Some(emitter) => Some(emitter.register_minor(self, *index)?),
                    None => None,
                }
            } else {
                None
            };
            if let Some(id) = owner {
                backend.begin_pick_owner(id);
            }
            let result = (|| -> Result<(), Error> {
                if let Some(style) = &self.tick_style {
                    backend.draw_line(seg, style)?;
                }
                if let Some((plan, placement)) = label {
                    backend.draw_layout_text(
                        slot(AxisText::MinorTick(*index)),
                        *placement,
                        plan,
                    )?;
                }
                Ok(())
            })();
            if owner.is_some() {
                backend.end_pick_owner();
            }
            result?;
        }
        Ok(())
    }

    fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        for set in &self.numeric {
            round.observe_count(usize::from(set.is_some()))?;
            if let Some(numeric) = set {
                numeric.observe_feedback(round)?;
            }
        }
        round.observe_count(self.source.ordinal)?;
        round.observe_count(self.eligible_labels.len())?;
        for &index in &self.eligible_labels {
            round.observe_count(index)?;
        }
        round.observe_count(self.source.cap)?;
        round.observe_count(
            self.source
                .precision
                .map_or(0, |digits| usize::from(digits) + 1),
        )?;
        let (kind, parameter) = match self.source.kind {
            SourceKind::Supplied => (0, 0.0),
            SourceKind::Exact => (1, 0.0),
            SourceKind::Adaptive(seed) => (2, seed as f64),
            SourceKind::Additive(step) => (3, step),
            SourceKind::LogIntegral => (4, 0.0),
            SourceKind::LogSubset(count) => (5, count as f64),
            SourceKind::LogInterval(step) => {
                round.observe_count((step >> 32) as usize)?;
                round.observe_count((step & 0xffff_ffff) as usize)?;
                (6, 0.0)
            }
            SourceKind::Midpoint => (7, 0.0),
            SourceKind::ExactCount => (8, 0.0),
            SourceKind::Multiplicative => (9, 0.0),
            SourceKind::Function => (10, 0.0),
            SourceKind::Temporal { automatic } => (11, f64::from(automatic)),
        };
        round.observe_count(kind)?;
        round.observe_number(parameter)?;
        for tick in &self.ticks {
            round.observe_number(tick.position)?;
            round.observe_number(tick.cell.center)?;
            if tick.label.is_some() {
                round.observe_number(tick.cell.start)?;
                round.observe_number(tick.cell.end)?;
            }
        }
        for (plan, _) in self
            .ticks
            .iter()
            .filter_map(|tick| tick.label.as_ref())
            .chain(self.title.iter())
            .chain(self.explanations.iter().map(|(_, placed)| placed))
            .chain(self.temporal_context.iter())
        {
            round.observe_text(plan)?;
        }
        Ok(())
    }
}

impl Layout {
    #[cfg(test)]
    pub(crate) fn plan_axes(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<AxisSystemPlan, Error> {
        self.measure_axes(theme, &FitScope::root(), self.test_semantics())
            .map_err(PlanError::into_error)
    }

    #[cfg(test)]
    pub(crate) fn test_semantics(&self) -> [super::AxisSemanticInputs; 2] {
        [&self.x_axis, &self.y_axis].map(|axis| {
            super::AxisSemanticInputs::new(
                crate::orchestrator::registration::AxisIntentRef::NativeAmplitude,
                super::RangeProvenance::Automatic,
                crate::spec::AxisScale::Linear,
                if axis.source == TickSource::SUPPLIED {
                    super::RangePolicy::CategorySlots
                } else {
                    super::RangePolicy::ContinuousMargin
                },
            )
        })
    }

    pub(crate) fn measure_axes(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        semantics: [super::AxisSemanticInputs; 2],
    ) -> Result<AxisSystemPlan, PlanError> {
        self.measure_axes_with_inputs(theme, scope, semantics, || {
            super::CoordinateLayoutInputs::new(theme)
        })
    }

    pub(crate) fn measure_axes_with_inputs(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        semantics: [super::AxisSemanticInputs; 2],
        standard: impl FnOnce() -> Result<super::CoordinateLayoutInputs, Error>,
    ) -> Result<AxisSystemPlan, PlanError> {
        self.measure_axes_with_capture(theme, scope, semantics, [None, None], [false; 2], standard)
    }

    pub(crate) fn measure_axes_with_capture(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        semantics: [super::AxisSemanticInputs; 2],
        scaled_capture: [Option<&mut super::AxisScaledCapture>; 2],
        replace_default_grid: [bool; 2],
        standard: impl FnOnce() -> Result<super::CoordinateLayoutInputs, Error>,
    ) -> Result<AxisSystemPlan, PlanError> {
        self.measure_axes_at(
            theme,
            scope,
            semantics,
            scaled_capture,
            replace_default_grid,
            standard()?,
            [&self.projection; 2],
        )
    }

    /// Place the outer variable rulers outside the child's own axes.
    /// Only their transverse anchors move.
    pub(crate) fn measure_matrix_axes(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        semantics: [super::AxisSemanticInputs; 2],
        bands: [f64; 2],
    ) -> Result<AxisSystemPlan, PlanError> {
        if bands.iter().all(|&band| band == 0.) {
            return self.measure_axes(theme, scope, semantics);
        }
        let mut left = self.projection.panel_box();
        let mut bottom = left;
        left.x0 -= bands[0];
        bottom.y0 -= bands[1];
        let outer = [bottom, left].map(|area| {
            Projection::new(
                self.projection.x_range(),
                self.projection.y_range(),
                area.as_tuple(),
            )
        });
        self.measure_axes_at(
            theme,
            scope,
            semantics,
            [None, None],
            [false; 2],
            super::CoordinateLayoutInputs::new(theme)?,
            outer.each_ref(),
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the outer left ruler can be offset from a child statistic without changing the shared data projection"
    )]
    fn measure_axes_at(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        semantics: [super::AxisSemanticInputs; 2],
        scaled_capture: [Option<&mut super::AxisScaledCapture>; 2],
        replace_default_grid: [bool; 2],
        standard: super::CoordinateLayoutInputs,
        projections: [&Projection; 2],
    ) -> Result<AxisSystemPlan, PlanError> {
        let [x_capture, y_capture] = scaled_capture;
        let appearance = theme.theme.clone();
        let directional = crate::text::TextRequestContext {
            theme: &appearance,
            ..*theme
        }
        .reproject_text(self);
        let theme = &directional;
        // Evaluate both siblings: a later fatal error takes precedence over a fit miss.
        let x_axis = self.x_axis.measure_with_scaled(
            projections[0],
            AxisSide::Bottom,
            theme,
            &standard,
            &scope.child(crate::layout::AddressRole::AxisBottom, 0)?,
            None,
            x_capture,
        );
        let y_axis = self.y_axis.measure_with_scaled(
            projections[1],
            AxisSide::Left,
            theme,
            &standard,
            &scope.child(crate::layout::AddressRole::AxisLeft, 0)?,
            None,
            y_capture,
        );
        let (x_axis, y_axis) = match (x_axis, y_axis) {
            (Err(PlanError::Fatal(error)), _) | (_, Err(PlanError::Fatal(error))) => {
                return Err(error.into())
            }
            (Err(error), _) | (_, Err(error)) => return Err(error),
            (Ok(x), Ok(y)) => (x, y),
        };
        let frame = standard
            .axes
            .get_frame()
            .map(|frame| FramePlan::new(self.projection.panel_box(), frame))
            .transpose()?;
        let grid = GridPlan::from_axes(
            standard.axes.get_grid(),
            &x_axis,
            &y_axis,
            self.projection.pixel_box(),
            replace_default_grid,
        )?;
        let edges = frame.as_ref().map_or([0.0; 4], FramePlan::outward_edges);
        let mut requirements = EdgeSpaceRequirements {
            left: y_axis.gutter.max(x_axis.start_overhang).max(edges[0]),
            right: x_axis.end_overhang.max(edges[1]),
            bottom: x_axis.gutter.max(y_axis.start_overhang).max(edges[2]),
            top: y_axis.end_overhang.max(edges[3]),
        };
        for extent in [
            &mut requirements.left,
            &mut requirements.right,
            &mut requirements.bottom,
            &mut requirements.top,
        ] {
            *extent = (*extent * 1024.0).ceil() / 1024.0;
        }
        Ok(AxisSystemPlan {
            component_visible: [true; 2],
            projection: self.projection.clone(),
            semantics,
            standard,
            x_axis,
            y_axis,
            frame,
            grid,
            extra_grid: None,
            requirements,
        })
    }
}

impl Axis {
    pub(crate) fn place_axis_text(
        mut plan: ResolvedTextPlan,
        side: AxisSide,
        panel: crate::layout::PixelRect,
        anchor: f64,
        gutter: &mut ExactLength,
        reverse_lines: bool,
        scope: &FitScope,
    ) -> Result<(ResolvedTextPlan, PlannedTextPlacement), PlanError> {
        let mut local = Self::title_placement(&plan, Point2D::new(0.0, 0.0), side)?;
        local.reverse_lines = reverse_lines;
        let local_bounds = crate::layout::text::placement::footprint(local, &plan)?;
        let inward = match side {
            AxisSide::Bottom => local_bounds.y1,
            AxisSide::Left => local_bounds.x1,
        };
        let position = AxisLengths::before(&gutter.add_pixels(inward.max(0.0))?, anchor)?;
        let center = match side {
            AxisSide::Bottom => Point2D::new(f64::midpoint(panel.x0, panel.x1), position),
            AxisSide::Left => Point2D::new(position, f64::midpoint(panel.y0, panel.y1)),
        };
        let mut placement = Self::title_placement(&plan, center, side)?;
        placement.reverse_lines = reverse_lines;
        let canonical = crate::render::coordinates::canonical_text(
            placement.position,
            placement.rotation,
            crate::render::coordinates::CoordinatePrecision::CssQuantum,
        )?;
        placement.position = canonical.position.value();
        let thickness = match side {
            AxisSide::Bottom => local_bounds.height(),
            AxisSide::Left => local_bounds.width(),
        };
        let bounds = crate::layout::text::placement::footprint(placement, &plan)?;
        let region = match side {
            AxisSide::Bottom => {
                crate::layout::PixelRect::new(panel.x0, panel.x1, bounds.y0, bounds.y1)
            }
            AxisSide::Left => {
                crate::layout::PixelRect::new(bounds.x0, bounds.x1, panel.y0, panel.y1)
            }
        };
        plan = crate::layout::text::placement::contain(plan, placement, region, scope)?;
        *gutter = gutter.add_pixels(thickness + (-inward).max(0.))?;

        Ok((plan, placement))
    }

    /// Keep the title block centered on its semantic axis while aligning its lines
    /// in text-local space, before the existing horizontal/vertical transform.
    #[expect(
        clippy::cast_precision_loss,
        reason = "canonical text quanta convert at placement"
    )]
    pub(crate) fn title_placement(
        plan: &ResolvedTextPlan,
        center: Point2D,
        side: AxisSide,
    ) -> Result<PlannedTextPlacement, Error> {
        let half = crate::render::backend::nearest_even_text_half(plan.width_quanta)
            .ok_or_else(|| Error::Render("axis title half extent overflow".into()))?
            as f64
            / 1024.0;
        let (anchor, offset) = match plan.style.alignment {
            PhysicalTextAlignment::Start => (TextAnchor::Start, -half),
            PhysicalTextAlignment::Center => (TextAnchor::Middle, 0.0),
            PhysicalTextAlignment::End => (TextAnchor::End, plan.width() - half),
        };
        let default = match side {
            AxisSide::Bottom => {
                PlannedTextPlacement::middle(Point2D::new(center.x + offset, center.y), anchor, 0.0)
            }
            AxisSide::Left => PlannedTextPlacement::middle(
                Point2D::new(center.x, center.y + offset),
                anchor,
                -90.0,
            ),
        };
        let default = if plan.request.as_ref().is_some_and(|request| {
            request.instructions().anchor.is_some() || request.instructions().orientation.is_some()
        }) {
            PlannedTextPlacement::middle(center, TextAnchor::Middle, default.rotation)
        } else {
            default
        };
        crate::layout::text::placement::resolve(default, plan, None)
    }

    pub(crate) fn validate_ticks(
        ticks: &[DisplayTick],
        range: (f64, f64),
        axis: &str,
    ) -> Result<(), Error> {
        Self::validate_tick_source(ticks, Some(range), axis)
    }

    fn validate_tick_source(
        ticks: &[DisplayTick],
        range: Option<(f64, f64)>,
        axis: &str,
    ) -> Result<(), Error> {
        Self::validate_exact_tick_source(
            &crate::orchestrator::registration::ExactTicksRef {
                raw: ticks,
                log10: false,
            },
            range,
            axis,
        )
    }

    pub(crate) fn validate_exact_ticks(
        ticks: &crate::orchestrator::registration::ExactTicksRef<'_>,
        range: (f64, f64),
        axis: &str,
    ) -> Result<(), Error> {
        Self::validate_exact_tick_source(ticks, Some(range), axis)
    }

    fn validate_exact_tick_source(
        ticks: &crate::orchestrator::registration::ExactTicksRef<'_>,
        range: Option<(f64, f64)>,
        axis: &str,
    ) -> Result<(), Error> {
        if ticks.raw.is_empty() {
            return Err(Error::Data(
                format!("{axis} explicit numeric ticks must not be empty").into(),
            ));
        }
        let mut previous = None;
        for index in 0..ticks.raw.len() {
            crate::operation::check()?;
            let (position, label) = ticks.tick(index)?;
            label.validate_content(&format!("{axis} tick label {index}"))?;
            if !position.is_finite() {
                return Err(Error::Data(
                    format!("{axis} explicit tick {index} position must be finite; got {position}")
                        .into(),
                ));
            }
            if let Some(range) = range {
                if position < range.0 || position > range.1 {
                    return Err(Error::Data(
                        format!(
                        "{axis} explicit tick {index} position {} is outside resolved range {}..{}",
                        position, range.0, range.1
                    )
                        .into(),
                    ));
                }
            }
            if previous.is_some_and(|prev| prev >= position) {
                return Err(Error::Data(
                    format!("{axis} explicit tick positions must be strictly ascending at index {index}").into(),
                ));
            }
            previous = Some(position);
        }
        Ok(())
    }

    /// Secondary spine mapping has already resolved each position. Reuse
    /// primary cell assignment, fitting and reduction in that pixel domain.
    #[expect(
        clippy::too_many_arguments,
        reason = "deliver each fitted tick with its source slot before filtering"
    )]
    pub(crate) fn secondary_labels(
        ticks: Vec<DisplayTick>,
        side: AxisSide,
        panel: crate::layout::PixelRect,
        spine: f64,
        sign: f64,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
        mut emit: impl FnMut(
            usize,
            Option<crate::render::backend::PlacedText>,
            f64,
        ) -> crate::Result<()>,
    ) -> Result<(), PlanError> {
        use crate::render::backend::PlacedText;
        let projection =
            Projection::new((panel.x0, panel.x1), (panel.y0, panel.y1), panel.as_tuple());
        let mut axis = Layout::envelope(panel).x_axis;
        axis.ticks = ticks;
        axis.explicit_ticks = true;
        axis.source = TickSource::EXACT;
        let standard = super::CoordinateLayoutInputs::new(theme)?;
        let plan = axis.measure(&projection, side, theme, &standard, scope)?;
        for (index, tick) in plan.ticks.into_iter().enumerate() {
            let Some(font_size) = tick.label_size else {
                continue;
            };
            let Some((plan, placement)) = tick.label else {
                emit(index, None, font_size)?;
                continue;
            };
            let bounds = crate::layout::text::placement::footprint(placement, &plan)?;
            let text = PlacedText { plan, placement };
            let shift = |start: f64, low: f64, high: f64| {
                if sign > 0. {
                    spine + start - high - low
                } else {
                    spine - start
                }
            };
            let placed = match side {
                AxisSide::Bottom => text.shifted(0., shift(panel.y0, bounds.y0, bounds.y1)),
                AxisSide::Left => text.shifted(shift(panel.x0, bounds.x0, bounds.x1), 0.),
            };
            emit(index, Some(placed), font_size)?;
        }
        Ok(())
    }

    pub(crate) fn exact_x_overhang(
        ticks: super::NumericTickPlan,
        projection: &Projection,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<[f64; 2], PlanError> {
        let mut axis = Self::empty();
        axis.explicit_ticks = true;
        axis.source = ticks.source;
        axis.ticks = ticks.ticks;
        let standard = super::CoordinateLayoutInputs::new(theme)?;
        let plan = axis.measure(
            projection,
            AxisSide::Bottom,
            theme,
            &standard,
            &fit::ROOT_SCOPE,
        )?;
        Ok([plan.start_overhang, plan.end_overhang])
    }

    /// Measure the built-in vertical source at the natural scientific span.
    /// This is a gutter preference only: assigned panels select their own ticks.
    pub(crate) fn automatic_y_gutter(
        projection: &Projection,
        title: Option<crate::Text>,
        frame: Option<&crate::theme::FrameTheme>,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, PlanError> {
        let side = AxisSide::Left;
        let scope = &fit::ROOT_SCOPE;
        let ticks = super::NumericTickPlan::measure_selected_source(
            projection.y_range(),
            crate::coordinates::TickGeneration::automatic(),
            super::TickCoordinates::Data,
            projection,
            side,
            theme,
            None,
            scope,
            frame,
        )?;
        let mut axis = Layout::envelope(projection.panel_box()).y_axis;
        axis.label = title;
        axis.ticks = ticks.ticks;
        axis.source = ticks.source;
        axis.numeric = ticks.numeric;
        let standard = super::CoordinateLayoutInputs::new(theme)?;
        Ok(axis
            .measure(projection, side, theme, &standard, scope)?
            .gutter)
    }

    fn project_minor_tick(
        projection: &Projection,
        side: AxisSide,
        position: f64,
        index: usize,
        minor_scaled: Option<&[f64]>,
        record_scaled: Option<&mut Vec<f64>>,
    ) -> Result<(f64, f64), Error> {
        let (x0, x1, y0, y1) = projection.pixel_box();
        if let Some(scaled_values) = minor_scaled {
            let scaled = scaled_values
                .get(index)
                .copied()
                .ok_or_else(|| Error::Render("borrowed minor scaled coordinate missing".into()))?;
            let mapping = projection.axis_mapping(side);
            return Ok(match side {
                AxisSide::Bottom => (mapping.project_scaled(scaled, x0, x1, None), y0),
                AxisSide::Left => (x0, mapping.project_scaled(scaled, y0, y1, None)),
            });
        }
        if let Some(buf) = record_scaled {
            let ((px, py), (sx, sy)) = match side {
                AxisSide::Bottom => {
                    projection.project_with_scaled(position, projection.y_range().0)
                }
                AxisSide::Left => projection.project_with_scaled(projection.x_range().0, position),
            };
            let recorded = match side {
                AxisSide::Bottom => sx,
                AxisSide::Left => sy,
            };
            buf.push(recorded.unwrap_or(f64::NAN));
            return Ok((px, py));
        }
        Ok(match side {
            AxisSide::Bottom => projection.project(position, projection.y_range().0),
            AxisSide::Left => projection.project(projection.x_range().0, position),
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "minor tick projection shares theme, span, optional pre-scaled borrowed values, and optional supplier capture"
    )]
    fn measure_minor_ticks(
        &self,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        standard: &super::CoordinateLayoutInputs,
        minor_len: f64,
        minor_direction: crate::theme::TickDirection,
        frame_half: f64,
        scope: &FitScope,
        minor_scaled: Option<&[f64]>,
        mut record_scaled: Option<&mut Vec<f64>>,
    ) -> Result<Vec<FrozenMinorTick>, PlanError> {
        let mut minor_ticks = Vec::new();
        if !self.minor_ticks.is_empty() {
            let (x0, x1, y0, y1) = projection.pixel_box();
            let (minor_out, minor_in) = minor_direction.split(minor_len);
            let label_offset = if minor_len <= 0.0 {
                0.0
            } else {
                match minor_direction {
                    crate::theme::TickDirection::Outward => minor_len,
                    crate::theme::TickDirection::Both => minor_out.max(frame_half),
                    crate::theme::TickDirection::Inward => frame_half,
                }
            };
            fit::reserve(
                &mut minor_ticks,
                self.minor_ticks.len(),
                "frozen minor ticks",
            )?;
            if let Some(buf) = record_scaled.as_deref_mut() {
                fit::reserve(buf, self.minor_ticks.len(), "borrowed axis minor scaled")?;
            }
            for (index, minor) in self.minor_ticks.iter().enumerate() {
                let (px, py) = Self::project_minor_tick(
                    projection,
                    side,
                    minor.position,
                    index,
                    minor_scaled,
                    record_scaled.as_deref_mut(),
                )?;
                if !px.is_finite() || !py.is_finite() {
                    continue;
                }
                let seg = match side {
                    AxisSide::Bottom => {
                        if px < x0 - 0.5 || px > x1 + 0.5 {
                            continue;
                        }
                        [
                            Point2D::new(px, y0 + minor_in),
                            Point2D::new(px, y0 - minor_out),
                        ]
                    }
                    AxisSide::Left => {
                        if py < y0 - 0.5 || py > y1 + 0.5 {
                            continue;
                        }
                        [
                            Point2D::new(x0 + minor_in, py),
                            Point2D::new(x0 - minor_out, py),
                        ]
                    }
                };
                let label = if !minor.label.is_empty() && self.tick_labels_visible {
                    let max_minor_width = match side {
                        AxisSide::Bottom => (x1 - x0).max(200.0),
                        AxisSide::Left => (y1 - y0).max(200.0),
                    };
                    let plan = minor_label_plan(
                        theme,
                        standard,
                        side,
                        &minor.label,
                        max_minor_width,
                        scope,
                    )?;
                    let (parallel, anchor) = match side {
                        AxisSide::Bottom => (px, y0),
                        AxisSide::Left => (py, x0),
                    };
                    let placement =
                        minor_label_placement(&plan, side, parallel, anchor, label_offset);
                    Some((plan, placement))
                } else {
                    None
                };
                minor_ticks.push((index, seg, label));
            }
        }
        Ok(minor_ticks)
    }

    fn vertical_label_width(
        &self,
        panel: crate::layout::PixelRect,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        if let Some(width) = self.assigned_tick_width {
            return Ok(width);
        }
        if self.source != TickSource::SUPPLIED {
            // Numeric source selection measures each vertical label against its
            // actual cell height with unconstrained perpendicular width. The
            // final gutter must follow that same complete text request.
            return Ok(f64::from(u32::MAX));
        }
        let eligible = crate::data::source::collect_source(
            self.category_labels.indices(self.ticks.len()).map(Ok),
        )?;
        theme.intrinsic_tick_label_width(
            eligible
                .iter()
                .copied()
                .filter(|&index| {
                    theme
                        .tick_text_appearance(AxisSide::Left)
                        .includes(index, &eligible)
                })
                .map(|index| self.ticks[index].label.as_str()),
            panel.height(),
        )
    }

    fn measure(
        &self,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        standard: &super::CoordinateLayoutInputs,
        scope: &FitScope,
    ) -> Result<FrozenAxisPlan, PlanError> {
        self.measure_with_scaled(projection, side, theme, standard, scope, None, None)
    }

    #[allow(clippy::too_many_lines)]
    #[expect(
        clippy::too_many_arguments,
        reason = "measurement shares optional borrowed minor scaled values and supplier scaled capture with one layout path"
    )]
    fn measure_with_scaled(
        &self,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        standard: &super::CoordinateLayoutInputs,
        scope: &FitScope,
        minor_scaled: Option<&[f64]>,
        mut record_scaled: Option<&mut super::AxisScaledCapture>,
    ) -> Result<FrozenAxisPlan, PlanError> {
        if let Some(crate::text::orientation::Orientation::Automatic(angles)) = theme
            .tick_text_appearance(side)
            .layout
            .and_then(|request| request.instructions().orientation.as_ref())
            .map(|orientation| &orientation.0)
        {
            if self.tick_labels_visible
                && self.ticks.iter().any(|tick| {
                    tick.label.get_layout().is_none()
                        && (self.source == TickSource::SUPPLIED || !tick.suppressed())
                })
                && !theme.tick_text_appearance(side).hidden()
            {
                let original = theme
                    .tick_text_appearance(side)
                    .layout
                    .expect("angle request");
                let mut miss = None;
                for angle in angles {
                    let mut selected_appearance = theme.theme.clone();
                    selected_appearance.text_layouts.ticks[usize::from(side == AxisSide::Left)] =
                        Some(original.clone().rotation(*angle));
                    let selected = crate::text::TextRequestContext {
                        theme: &selected_appearance,
                        ..*theme
                    };
                    match self.measure_with_scaled(
                        projection,
                        side,
                        &selected,
                        standard,
                        scope,
                        minor_scaled,
                        record_scaled.as_deref_mut(),
                    ) {
                        Ok(mut plan) => {
                            for (tick, source) in plan.ticks.iter_mut().zip(&self.ticks) {
                                if source.label.get_layout().is_some() {
                                    continue;
                                }
                                if let Some((text, _)) = &mut tick.label {
                                    *text = text.clone().with_request(Some(original));
                                }
                            }
                            return Ok(plan);
                        }
                        Err(PlanError::Fit(failure)) => {
                            fit::FitFailure::retain_least(&mut miss, failure);
                        }
                        Err(error) => return Err(error),
                    }
                }
                return Err(miss
                    .unwrap_or_else(|| {
                        scope.failure(
                            FitKind::Tick,
                            "automatic text orientation has no fitting angle",
                        )
                    })
                    .into());
            }
        }
        if let Some(capture) = record_scaled.as_deref_mut() {
            capture.major.clear();
            capture.minor.clear();
        }
        let categorical = self.source == TickSource::SUPPLIED;
        let tick_text = theme.tick_text_appearance(side);
        let visible = self.tick_labels_visible && !tick_text.hidden();
        let allow = cells::allows_overlap(tick_text);
        let eligible_labels = crate::data::source::collect_source(
            self.category_labels
                .indices(self.ticks.len())
                .filter(|&index| categorical || !self.ticks[index].suppressed())
                .map(Ok),
        )?;
        let label_indices = crate::data::source::collect_source(
            eligible_labels
                .iter()
                .copied()
                .filter(|&index| {
                    visible
                        && self.ticks[index]
                            .label
                            .tick_visible(tick_text, index, &eligible_labels)
                })
                .map(Ok),
        )?;
        // A label with its own reduction program is tested against the
        // other painted views, not against every scientific neighbor.
        let required = if self.source == TickSource::EXACT && !allow {
            Some(crate::data::source::collect_source(
                label_indices
                    .iter()
                    .copied()
                    .filter(|&index| {
                        !cells::allows_overlap(self.ticks[index].label.appearance(tick_text))
                    })
                    .map(Ok),
            )?)
        } else {
            None
        };
        let cells = cells::assign(
            &self.ticks,
            self.source,
            visible && !allow,
            required.as_deref(),
            self.assigned_cells.as_deref(),
            &self.category_labels,
            projection,
            side,
            scope,
            record_scaled
                .as_deref_mut()
                .map(|capture| &mut capture.major),
        )?;
        let panel = projection.panel_box();
        let vertical_width = if side == AxisSide::Left && visible {
            self.vertical_label_width(panel, theme)?
        } else {
            0.0
        };

        let title_appearance = self.label.as_ref().map_or_else(
            || (&standard.axis_title).into(),
            |text| text.appearance(&standard.axis_title),
        );
        let lengths = standard.axes.get_spacing().lengths(
            standard.tick_label.get_font_size(),
            title_appearance.theme.get_font_size(),
        )?;
        let frame_half = standard
            .axes
            .get_frame()
            .filter(|frame| match side {
                AxisSide::Bottom => frame.get_sides().get_bottom(),
                AxisSide::Left => frame.get_sides().get_left(),
            })
            .map_or(0.0, |frame| f64::from(frame.get_stroke().get_width()) / 2.0);
        let tick_appearance = standard
            .axes
            .get_ticks()
            .filter(|_| !self.ticks.is_empty() || !self.minor_ticks.is_empty());
        let break_style = tick_appearance
            .map(|ticks| crate::theme::axis::stroke_style(ticks.get_stroke()))
            .transpose()?;
        let marks_visible = standard.tick_marks[usize::from(side == AxisSide::Left)];
        let tick_appearance = tick_appearance.filter(|_| marks_visible);
        let tick_style = break_style.clone().filter(|_| marks_visible);
        let major_length = tick_appearance.map_or(0.0, |ticks| f64::from(ticks.get_length()));
        let minor_length = tick_appearance.map_or(0., crate::theme::TickTheme::minor_length);
        let major_direction = tick_appearance
            .map_or(crate::theme::TickDirection::Outward, |ticks| {
                ticks.major_direction_for(side)
            });
        let minor_direction = tick_appearance
            .map_or(crate::theme::TickDirection::Outward, |ticks| {
                ticks.minor_direction_for(side)
            });
        let frame_offset = ExactLength::pixels(frame_half)?;
        let major_outward = match tick_appearance.filter(|_| !self.ticks.is_empty()) {
            Some(ticks) => ticks.major_outward(side, &frame_offset)?,
            None => frame_offset.clone(),
        };
        let minor_outward = match tick_appearance.filter(|_| !self.minor_ticks.is_empty()) {
            Some(ticks) => ticks.minor_outward(side, &frame_offset)?,
            None => frame_offset.clone(),
        };
        let outward = if minor_outward.compare(&major_outward).is_gt() {
            minor_outward
        } else {
            major_outward
        };
        let anchor = match side {
            AxisSide::Bottom => panel.y0,
            AxisSide::Left => panel.x0,
        };
        let (segment_start, segment_end) = if tick_appearance.is_some() {
            match major_direction {
                crate::theme::TickDirection::Outward => (
                    AxisLengths::before(&frame_offset, anchor)?,
                    AxisLengths::before(&frame_offset.add_pixels(major_length)?, anchor)?,
                ),
                crate::theme::TickDirection::Inward => (
                    AxisLengths::after(&frame_offset, anchor)?,
                    AxisLengths::after(&frame_offset.add_pixels(major_length)?, anchor)?,
                ),
                crate::theme::TickDirection::Both => {
                    let half = ExactLength::pixels(major_length / 2.0)?;
                    (
                        AxisLengths::after(&half, anchor)?,
                        AxisLengths::before(&half, anchor)?,
                    )
                }
            }
        } else {
            let pos = AxisLengths::before(&frame_offset, anchor)?;
            (pos, pos)
        };
        let mut ticks = Vec::new();
        fit::reserve(&mut ticks, self.ticks.len(), "frozen axis ticks")?;
        let (title_gap, title_width, tick_role, title_role) = match side {
            AxisSide::Bottom => (
                &lengths.x_title_tick_label_gap,
                panel.width(),
                "x-axis tick label",
                "x-axis title",
            ),
            AxisSide::Left => (
                &lengths.y_title_tick_label_gap,
                panel.height(),
                "y-axis tick label",
                "y-axis title",
            ),
        };
        let mut label_plans = fit::collect(
            "axis text group",
            label_indices.iter().map(|&index| {
                self.ticks[index].measure_label(
                    index,
                    cells[index],
                    side,
                    panel,
                    vertical_width,
                    theme,
                    scope,
                )
            }),
        )?;
        crate::layout::text::font_fit::uniform(theme, &mut label_plans, scope)?;
        let mut label_plans = label_indices.iter().zip(label_plans).peekable();
        for (index, (tick, cell)) in self.ticks.iter().zip(cells).enumerate() {
            let segment = match side {
                AxisSide::Bottom => [
                    Point2D::new(cell.center, segment_start),
                    Point2D::new(cell.center, segment_end),
                ],
                AxisSide::Left => [
                    Point2D::new(segment_start, cell.center),
                    Point2D::new(segment_end, cell.center),
                ],
            };
            let label = if label_plans.peek().is_none_or(|(next, _)| **next != index) {
                None
            } else {
                let (_, mut plan) = label_plans.next().expect("selected tick");
                if let Some(layout) = tick.label.get_layout() {
                    if matches!(
                        layout.get_orientation().map(|o| &o.0),
                        Some(crate::text::orientation::Orientation::Automatic(_))
                    ) {
                        plan = plan.with_request(Some(layout));
                    }
                }
                let selected_lengths = standard
                    .axes
                    .get_spacing()
                    .lengths(plan.style.font_size, title_appearance.theme.get_font_size())?;
                let selected_gap = match side {
                    AxisSide::Bottom => &selected_lengths.x_tick_label_gap,
                    AxisSide::Left => &selected_lengths.y_tick_label_gap,
                };
                let offset = outward.add_length(selected_gap);
                let local = cells::LabelCell::local(&plan, side)?;
                let footprint = crate::layout::text::placement::footprint(local, &plan)?;
                let perpendicular = match side {
                    AxisSide::Bottom => {
                        AxisLengths::before(&offset.add_pixels(footprint.y1.max(0.0))?, panel.y0)?
                    }
                    AxisSide::Left => {
                        AxisLengths::before(&offset.add_pixels(footprint.x1.max(0.0))?, panel.x0)?
                    }
                };
                let placement = cell.placement(&plan, side, perpendicular)?.ok_or_else(|| {
                    scope.failure(
                        FitKind::Tick,
                        format!(
                            "{tick_role} {index} ink or logical extent exceeds its assigned cell clearance"
                        ),
                    )
                })?;
                if !allow && !cells::allows_overlap(tick.label.appearance(tick_text)) {
                    let bounds = crate::layout::text::placement::footprint(placement, &plan)?;
                    let region = match side {
                        AxisSide::Bottom => crate::layout::PixelRect::new(
                            cell.start, cell.end, bounds.y0, bounds.y1,
                        ),
                        AxisSide::Left => crate::layout::PixelRect::new(
                            bounds.x0, bounds.x1, cell.start, cell.end,
                        ),
                    };
                    plan = crate::layout::text::placement::contain(plan, placement, region, scope)?;
                }
                Some((plan, placement))
            };
            ticks.push(FrozenTick {
                position: tick.position,
                cell,
                label_size: (categorical || !tick.suppressed()).then(|| {
                    label.as_ref().map_or_else(
                        || tick.label.appearance(tick_text).theme.get_font_size(),
                        |(plan, _)| plan.style.font_size,
                    )
                }),
                segment,
                label,
            });
        }
        if let Some(policy) = tick_text
            .layout
            .and_then(|request| request.instructions().visibility.as_ref())
        {
            let candidates = crate::data::source::collect_source(
                ticks
                    .iter()
                    .enumerate()
                    .filter_map(|(index, tick)| {
                        tick.label
                            .as_ref()
                            .map(|(plan, placement)| (index, tick, plan, placement))
                    })
                    .map(|(index, tick, plan, placement)| {
                        Ok(crate::layout::text::visibility::Candidate {
                            index,
                            position: tick.cell.center,
                            bounds: crate::layout::text::placement::footprint(*placement, plan)?,
                        })
                    }),
            )?;
            let region = match side {
                AxisSide::Bottom => {
                    crate::layout::PixelRect::new(panel.x0, panel.x1, -f64::MAX, f64::MAX)
                }
                AxisSide::Left => {
                    crate::layout::PixelRect::new(-f64::MAX, f64::MAX, panel.y0, panel.y1)
                }
            };
            let failure = tick_text
                .layout
                .and_then(|request| request.instructions().overflow.as_ref())
                .map_or(crate::text::TextFailure::Error, |overflow| overflow.failure);
            let selected = crate::layout::text::visibility::reduce(
                policy,
                &eligible_labels,
                &candidates,
                region,
                failure,
                scope,
            )?;
            for (candidate, visible) in candidates.iter().zip(selected) {
                if !visible {
                    ticks[candidate.index].label = None;
                }
            }
        }
        let indices = crate::data::source::collect_source(
            ticks
                .iter()
                .enumerate()
                .filter(|(_, tick)| tick.label.is_some())
                .map(|(index, _)| Ok(index)),
        )?;
        let mut views = crate::data::source::collect_source(indices.iter().map(|&index| {
            let (plan, placement) = ticks[index].label.as_ref().expect("selected tick text");
            Ok(crate::render::backend::PlacedText {
                plan: plan.clone(),
                placement: *placement,
            })
        }))?;
        if self.ticks.iter().any(|t| {
            t.label
                .get_layout()
                .and_then(crate::text::TextLayout::get_visibility)
                .is_some()
        }) {
            crate::layout::text::visibility::apply(
                &mut views,
                &indices,
                match side {
                    AxisSide::Bottom => {
                        crate::layout::PixelRect::new(panel.x0, panel.x1, -f64::MAX, f64::MAX)
                    }
                    AxisSide::Left => {
                        crate::layout::PixelRect::new(-f64::MAX, f64::MAX, panel.y0, panel.y1)
                    }
                },
                side == AxisSide::Left,
                scope,
            )?;
        } else {
            crate::layout::text::visibility::require_distinct(&mut views, scope)?;
        }
        for (&index, view) in indices.iter().zip(views) {
            ticks[index].label =
                (!view.plan.lines.is_empty()).then_some((view.plan, view.placement));
        }
        let mut labels_present = false;
        let mut label_extent = ExactLength::pixels(0.0)?;
        for tick in &ticks {
            if let Some((plan, _)) = &tick.label {
                if plan.lines.is_empty() {
                    continue;
                }
                labels_present = true;
                // A zero perpendicular reference keeps requirements invariant
                // under independently rounded parent translations.
                let mut local_plan = plan.clone();
                local_plan.clear_paint_region();
                let local = tick
                    .cell
                    .placement(&local_plan, side, 0.0)?
                    .ok_or_else(|| {
                        Error::Render("selected axis label lost its local placement".into())
                    })?;
                let bounds = crate::layout::text::placement::footprint(local, &local_plan)?;
                let selected_lengths = standard
                    .axes
                    .get_spacing()
                    .lengths(plan.style.font_size, title_appearance.theme.get_font_size())?;
                let selected_gap = match side {
                    AxisSide::Bottom => &selected_lengths.x_tick_label_gap,
                    AxisSide::Left => &selected_lengths.y_tick_label_gap,
                };
                let extent = selected_gap.add_pixels(match side {
                    AxisSide::Bottom => bounds.height(),
                    AxisSide::Left => bounds.width(),
                })?;
                if extent.compare(&label_extent).is_gt() {
                    label_extent = extent;
                }
            }
        }
        let mut gutter = outward;
        if labels_present {
            gutter = gutter.add_length(&label_extent);
        }
        // A minor band has no major label row. Its explanation must clear
        // the actual minor text, not just the ends of the strokes.
        let minor_ticks = self.measure_minor_ticks(
            projection,
            side,
            theme,
            standard,
            minor_length,
            minor_direction,
            frame_half,
            scope,
            minor_scaled,
            record_scaled.map(|capture| &mut capture.minor),
        )?;
        for (plan, placement) in minor_ticks.iter().filter_map(|tick| tick.2.as_ref()) {
            let bounds = crate::layout::text::placement::footprint(*placement, plan)?;
            let extent = ExactLength::pixels(
                (anchor
                    - match side {
                        AxisSide::Bottom => bounds.y0,
                        AxisSide::Left => bounds.x0,
                    })
                .max(0.),
            )?;
            if extent.compare(&gutter).is_gt() {
                gutter = extent;
            }
            labels_present = true;
        }
        let title = self
            .label
            .as_ref()
            .map(|label| {
                Self::measure_title(
                    theme,
                    label,
                    title_appearance,
                    title_width,
                    side == AxisSide::Left,
                    title_role,
                    scope,
                )
            })
            .transpose()?
            .flatten();
        let title = if let Some(plan) = title {
            let selected_lengths = standard
                .axes
                .get_spacing()
                .lengths(tick_text.theme.get_font_size(), plan.style.font_size)?;
            let title_gap = match side {
                AxisSide::Bottom => &selected_lengths.x_title_tick_label_gap,
                AxisSide::Left => &selected_lengths.y_title_tick_label_gap,
            };
            let separation = if labels_present {
                title_gap
            } else {
                match side {
                    AxisSide::Bottom => &selected_lengths.x_title_without_tick_labels_gap,
                    AxisSide::Left => title_gap,
                }
            };
            let mut reserved = gutter.add_length(separation);
            let title =
                Self::place_axis_text(plan, side, panel, anchor, &mut reserved, false, scope)?;
            if title.0.lines.is_empty() {
                None
            } else {
                gutter = reserved;
                Some(title)
            }
        } else {
            None
        };
        let mut hidden = Vec::new();
        if self.label.is_some() && title.is_none() {
            fit::reserve(&mut hidden, 1, "hidden axis title")?;
            hidden.push((AxisText::Title, title_appearance.theme.get_font_size()));
        }
        let mut explanations = Vec::new();
        for (role, set) in [
            (
                AxisText::Explanation,
                self.numeric.as_ref().filter(|_| self.tick_labels_visible),
            ),
            (
                AxisText::MinorExplanation,
                self.minor_numeric
                    .as_ref()
                    .filter(|_| self.tick_labels_visible),
            ),
        ] {
            let Some(text) = set.and_then(|set| set.explanation.as_ref()) else {
                continue;
            };
            let appearance = text.appearance(&standard.tick_label);
            if let Some(plan) = Self::measure_title(
                theme,
                text,
                appearance,
                title_width,
                side == AxisSide::Left,
                "numeric axis explanation",
                scope,
            )? {
                let mut reserved = gutter.add_length(title_gap);
                let placed =
                    Self::place_axis_text(plan, side, panel, anchor, &mut reserved, false, scope)?;
                if !placed.0.lines.is_empty() {
                    fit::reserve(&mut explanations, 1, "axis explanations")?;
                    gutter = reserved;
                    explanations.push((role, placed));
                    continue;
                }
            }
            fit::reserve(&mut hidden, 1, "hidden axis explanation")?;
            hidden.push((role, appearance.theme.get_font_size()));
        }
        let temporal_context =
            if let Some(text) = self.temporal_context.as_ref().filter(|_| visible) {
                let plan = fit::measured(fit::text(
                    theme,
                    text.as_str(),
                    text.appearance(&standard.tick_label),
                    title_width,
                    PhysicalTextAlignment::Center,
                    "temporal axis context",
                    scope,
                ))?;
                gutter = gutter.add_length(title_gap);
                Some(Self::place_axis_text(
                    plan,
                    side,
                    panel,
                    anchor,
                    &mut gutter,
                    false,
                    scope,
                )?)
            } else {
                None
            };
        if side == AxisSide::Left
            && (title.is_some() || !explanations.is_empty() || temporal_context.is_some())
        {
            gutter = gutter.add_length(&lengths.y_title_edge_padding);
        }
        let (start, end) = match side {
            AxisSide::Bottom => (panel.x0, panel.x1),
            AxisSide::Left => (panel.y0, panel.y1),
        };
        let half_tick = tick_style
            .as_ref()
            .map_or(0.0, |style| f64::from(style.width) / 2.0);
        let mut start_overhang = ticks
            .iter()
            .map(|tick| start - tick.cell.center + half_tick)
            .fold(0.0_f64, f64::max);
        let mut end_overhang = ticks
            .iter()
            .map(|tick| tick.cell.center + half_tick - end)
            .fold(0.0_f64, f64::max);
        for (plan, placement) in ticks
            .iter()
            .filter_map(|tick| tick.label.as_ref())
            .chain(
                minor_ticks
                    .iter()
                    .filter_map(|(_, _, label)| label.as_ref()),
            )
            .chain(title.iter())
            .chain(explanations.iter().map(|(_, placed)| placed))
            .chain(temporal_context.iter())
        {
            if let Some(ink) = crate::render::geometry::planned_text_ink_bounds(
                plan,
                placement.position,
                placement.anchor,
                placement.rotation,
                placement.origin,
                placement.reverse_lines,
            ) {
                let (low, high) = match side {
                    AxisSide::Bottom => (ink.left, ink.right),
                    AxisSide::Left => (ink.bottom, ink.top),
                };
                start_overhang = start_overhang.max(start - low);
                end_overhang = end_overhang.max(high - end);
            }
        }
        let mut break_marks = Vec::new();
        {
            let (x0, x1, y0, y1) = projection.pixel_box();
            let half = 4.0;
            match side {
                AxisSide::Bottom => {
                    let span = x1 - x0;
                    for &(glo, ghi) in projection.x_gap_fractions() {
                        let (a, b) = if projection.x_reversed() {
                            (1.0 - ghi, 1.0 - glo)
                        } else {
                            (glo, ghi)
                        };
                        for frac in [a, b] {
                            let gx = x0 + frac * span;
                            break_marks.push([
                                Point2D::new(gx - 2.0, y0 - half),
                                Point2D::new(gx + 2.0, y0 + half),
                            ]);
                        }
                    }
                }
                AxisSide::Left => {
                    let span = y1 - y0;
                    for &(glo, ghi) in projection.y_gap_fractions() {
                        let (a, b) = if projection.y_reversed() {
                            (1.0 - ghi, 1.0 - glo)
                        } else {
                            (glo, ghi)
                        };
                        for frac in [a, b] {
                            let gy = y0 + frac * span;
                            break_marks.push([
                                Point2D::new(x0 - half, gy - 2.0),
                                Point2D::new(x0 + half, gy + 2.0),
                            ]);
                        }
                    }
                }
            }
        }
        Ok(FrozenAxisPlan {
            source: self.source,
            eligible_labels,
            ticks,
            minor_ticks,
            break_marks,
            break_style,
            hidden,
            title,
            explanations,
            temporal_context,
            context_owner: None,
            numeric: [self.numeric.clone(), self.minor_numeric.clone()],
            tick_style,
            gutter: AxisLengths::hard(&gutter)?,
            start_overhang,
            end_overhang,
        })
    }
}
