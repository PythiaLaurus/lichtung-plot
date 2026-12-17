//! Content sizing uses the rendering Grid's canonical track requirements.

use super::{Canvas, CanvasScope};
use crate::decorations::legend::discrete::scoped::{
    ConsumedGuideDependency, GuideConsumption, GuideUse, ScopedGuideInputs,
};
use crate::decorations::title_block::plan::{RootAlignments, RootTitleBlockPlan};
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::interior::sizing::{body_preference, text_width};
use crate::layout::kernel::{root_dimension, FeedbackKind, FeedbackRound};
use crate::layout::RootSize;
use crate::layout::{AddressRole, ComponentAddress, PixelRect};
use crate::orchestrator::registration::{PlotOccurrenceId, PlotRegistration};
use crate::Error;

type CanvasCacheKey = (usize, usize);
type NestedMinima = std::collections::HashMap<CanvasCacheKey, (f64, f64)>;
type NestedWidths = std::collections::HashMap<(CanvasCacheKey, bool), f64>;

thread_local! {
    static NESTED_MINIMA: std::cell::RefCell<Option<NestedMinima>> =
        const { std::cell::RefCell::new(None) };
    static NESTED_WIDTHS: std::cell::RefCell<Option<NestedWidths>> =
        const { std::cell::RefCell::new(None) };
}

fn scope_cache_key(scope: CanvasScope<'_, '_>) -> CanvasCacheKey {
    (std::ptr::from_ref(scope.root) as usize, scope.level_id())
}

fn collect_canvas_subtree<'a, 'src>(
    scope: CanvasScope<'a, 'src>,
    fractional_free_only: bool,
) -> Result<Vec<CanvasScope<'a, 'src>>, Error> {
    let mut levels = Vec::new();
    let mut stack = Vec::new();
    crate::layout::fit::reserve(&mut stack, 2, "Canvas sizing subtree stack")?;
    stack.push(scope);
    while let Some(current) = stack.pop() {
        crate::operation::check()?;
        crate::layout::fit::reserve(&mut levels, 1, "Canvas sizing subtree levels")?;
        levels.push(current);
        let canvas = current.canvas();
        for index in 0..canvas.placements.len() {
            if fractional_free_only
                && canvas.placements.free_order(index).is_some_and(|order| {
                    canvas.placements.free_owners()[order]
                        .rect()
                        .is_some_and(|rect| !rect.is_fraction())
                })
            {
                continue;
            }
            if let Some(child) = current.child_scope(index) {
                crate::layout::fit::reserve(&mut stack, 1, "Canvas sizing subtree stack")?;
                stack.push(child);
            }
        }
    }
    Ok(levels)
}

/// Root-local measured consequences. Source data, labels, typography and guide
/// semantics are immutable under this owner; coordinated inputs below are not.
#[derive(Default)]
pub(crate) struct HeightMeasurements {
    records: std::collections::HashMap<crate::layout::ComponentAddress, HeightMeasurement>,
    next_stamp: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct HeightInputs {
    plot_id: PlotOccurrenceId,
    text_layouts: crate::text::roles::TextRoles,
    output_dimensions: Option<RootSize>,
    prose: [crate::Text; 3],
    axis_titles: [crate::Text; 2],
    width: i64,
    ranges: [[u64; 2]; 2],
    provenance: [crate::layout::RangeProvenance; 2],
    generation: [crate::coordinates::TickGeneration; 2],
    category_labels: [crate::coordinates::CategoryLabelSelection; 2],
    resolved_x: Option<[u64; 2]>,
    own_insets: [[i64; 4]; 2],
    parent_insets: [i64; 4],
    y_labels: bool,
    legend: crate::guides::LegendPolicy,
    continuous_hidden: bool,
    numeric: crate::numeric::inputs::NumericInputs,
    alpha: crate::alpha::AlphaInputs,
    guides: ScopedGuideInputs,
    scope: Option<String>,
}

struct HeightMeasurement {
    inputs: HeightInputs,
    plot_feedback: Option<Box<(ComponentAddress, crate::layout::kernel::ChildFeedbackInputs)>>,
    height: f64,
    stamp: u64,
}

impl HeightInputs {
    fn matches_assignment(&self, other: &Self) -> bool {
        if self.plot_id != other.plot_id
            || self.width != other.width
            || self.prose != other.prose
            || self.text_layouts != other.text_layouts
            || self.output_dimensions != other.output_dimensions
            || self.axis_titles != other.axis_titles
            || self.ranges != other.ranges
            || self.provenance != other.provenance
            || self.generation != other.generation
            || self.category_labels != other.category_labels
            || self.resolved_x != other.resolved_x
            || self.own_insets != other.own_insets
            || self.parent_insets != other.parent_insets
            || self.y_labels != other.y_labels
            || self.legend != other.legend
            || self.continuous_hidden != other.continuous_hidden
            || self.numeric != other.numeric
            || self.alpha != other.alpha
            || self.guides != other.guides
        {
            return false;
        }
        match (&self.scope, &other.scope) {
            (None, None) => true,
            (Some(a), Some(b)) if a.len() == b.len() => {
                for (a, b) in a.bytes().zip(b.bytes()) {
                    if a != b {
                        return false;
                    }
                }
                true
            }
            _ => false,
        }
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "capture the selected scientific owner and its complete consumed assignment inputs"
    )]
    fn new(
        registered: &PlotRegistration<'_>,
        canvas: Option<&Canvas>,
        output_dimensions: Option<RootSize>,
        ranges: [(f64, f64); 2],
        provenance: [crate::layout::RangeProvenance; 2],
        resolved_x: Option<(f64, f64)>,
        width: f64,
        parent_insets: [i64; 4],
        round: &FeedbackRound,
        guides: GuideConsumption<'_>,
    ) -> Result<Self, Error> {
        registered.axes.coordinate().ok_or_else(|| {
            Error::Render("height measurement requires prepared cell axes".into())
        })?;
        let ranges = ranges.map(|range| [range.0.to_bits(), range.1.to_bits()]);
        let source = registered.source;
        // A Canvas grid reserves its external gutters on the cell container, while
        // the assigned cell width is already the plot's own track. Read the plot
        // owner so only insets inside that assigned box reduce the body width.
        let child = &registered.scope.address;
        let own_insets = [
            round.assigned_axis_gutters_quanta(child),
            round.insets_quanta(child, FeedbackKind::OwnedInk),
        ];

        let inputs = Self {
            plot_id: registered.scope.id.clone(),
            prose: source.copy_prose()?,
            text_layouts: source.text_layouts().clone(),
            output_dimensions,
            axis_titles: source.copy_axis_titles()?,
            width: crate::layout::kernel::nearest_spatial_quanta(width)?,
            ranges,
            provenance,
            generation: [
                source.x_axis_spec().generation.clone(),
                source.y_axis_spec().generation.clone(),
            ],
            category_labels: [
                source.x_axis_spec().category_labels.clone(),
                source.y_axis_spec().category_labels.clone(),
            ],
            resolved_x: resolved_x.map(|range| [range.0.to_bits(), range.1.to_bits()]),
            own_insets,
            parent_insets,
            y_labels: registered.policy.axis_text.tick_labels[1],
            legend: crate::orchestrator::registration::legend_policy(source, Some(registered)),
            continuous_hidden: crate::orchestrator::registration::continuous_guide_suppressed(
                Some(registered),
            ),
            numeric: crate::numeric::inputs::NumericInputs::new(registered, canvas),
            alpha: source.alpha_inputs().clone(),
            guides: ScopedGuideInputs::capture_sizing(registered, guides)?,
            scope: registered
                .scope
                .render_name
                .as_deref()
                .map(crate::data::source::copy_source_string)
                .transpose()?,
        };
        Ok(inputs)
    }
}

impl HeightMeasurements {
    pub(super) fn checkpoint(&self) -> u64 {
        self.next_stamp
    }

    pub(super) fn rollback(&mut self, checkpoint: u64) {
        self.records.retain(|_, entry| entry.stamp < checkpoint);
    }

    fn measured(
        &self,
        inputs: &HeightInputs,
        owner: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Option<f64> {
        let entry = self.records.get(owner)?;
        if entry.inputs.matches_assignment(inputs)
            && entry.inputs.guides.stable(round)
            && entry.plot_feedback.as_ref().is_none_or(|feedback| {
                round.child_inputs_equal(&feedback.1, std::slice::from_ref(&feedback.0))
            })
        {
            Some(entry.height)
        } else {
            None
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "record one exact width-dependent consequence with its declared guide dependencies"
    )]
    pub(super) fn record(
        &mut self,
        registered: &PlotRegistration<'_>,
        canvas: Option<&Canvas>,
        output_dimensions: Option<RootSize>,
        ranges: [(f64, f64); 2],
        provenance: [crate::layout::RangeProvenance; 2],
        resolved_x: Option<(f64, f64)>,
        width: f64,
        height: f64,
        parent_insets: [i64; 4],
        round: &FeedbackRound,
        owner: &ComponentAddress,
        guides: GuideConsumption<'_>,
    ) -> Result<(), Error> {
        let inputs = HeightInputs::new(
            registered,
            canvas,
            output_dimensions,
            ranges,
            provenance,
            resolved_x,
            width,
            parent_insets,
            round,
            guides,
        )?;
        crate::operation::check()?;
        self.records.try_reserve(1).map_err(|error| {
            Error::Render(format!("content height measurement reservation: {error}").into())
        })?;
        let height = crate::layout::kernel::required_length(height)?;
        let stamp = self.next_stamp;
        self.next_stamp = self
            .next_stamp
            .checked_add(1)
            .ok_or_else(|| Error::Render("content height measurement stamp overflowed".into()))?;
        let plot_feedback = if registered.source.has_axis_rails() || registered.has_tree_ticks() {
            let plot = &registered.scope.address;
            Some(Box::new((
                plot.clone(),
                round.child_inputs(std::slice::from_ref(plot))?,
            )))
        } else {
            None
        };
        self.records.insert(
            owner.clone(),
            HeightMeasurement {
                inputs,
                plot_feedback,
                height,
                stamp,
            },
        );
        Ok(())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "successful child height reads the same occurrence's intrinsic slot before recording the original height inputs"
)]
pub(super) fn measured_preference(
    registered: &PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    plan: &crate::decorations::plan::MeasuredPlotPlan,
    local_text_height: f64,
    round: &FeedbackRound,
    owner: &ComponentAddress,
    theme: &crate::text::TextRequestContext<'_, '_>,
    ranges: [(f64, f64); 2],
) -> Result<f64, Error> {
    let source = registered.source;
    let hard = crate::layout::interior::intrinsic_body_minimum_for_ranges(
        registered,
        intrinsic,
        operation,
        theme,
        Some(ranges),
    )?;
    let preference = body_preference(source, Some(registered), intrinsic, operation, theme, hard)?;
    let mut height = source.natural_body_height(
        Some(registered),
        intrinsic,
        operation,
        theme,
        plan.panel_box.width(),
        preference.1,
        Some(ranges),
    )?;
    if let Some(guide) = &plan.legend {
        let panel = plan.panel_box;
        if guide.bounds.bottom >= panel.y1 || guide.bounds.top <= panel.y0 {
            height += crate::layout::kernel::required_length(
                guide.legend.allocation_height() + guide.legend.metrics.outside_gap,
            )?;
        } else if guide.bounds.left >= panel.x1 || guide.bounds.right <= panel.x0 {
            height = height.max(crate::layout::kernel::required_length(
                guide.legend.allocation_height(),
            )?);
        }
    }
    let gutters = round.assigned_axis_gutters(owner);
    let ink = round.insets(owner, FeedbackKind::OwnedInk);
    let content_height = height + gutters[2] + gutters[3] + ink[2] + ink[3];
    let content_width = plan.selected.frame.width();
    let rails = intrinsic.rail_set();
    let envelope =
        match crate::layout::rail::envelope_at_width(rails, content_width, theme, owner, round)? {
            fit::FitOutcome::Measured(envelope) => envelope,
            fit::FitOutcome::Miss(failure) => return Err(failure.into_error()),
        };
    let total = content_height.max(envelope.left_right_pref_h) + envelope.top_bottom_pref_h;
    crate::layout::kernel::required_length(total + local_text_height)
}

#[expect(
    clippy::too_many_arguments,
    clippy::type_complexity,
    reason = "keep the ordered hard/preference/prose/key/lookup program and its three original narrow axis operands together"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one Canvas natural height pass keeps rails, guides, local prose and cell insets explicit"
)]
pub(super) fn cell_height(
    registered: &PlotRegistration<'_>,
    operation: &crate::font::canonical::OperationContext,
    canvas: &Canvas,
    parent: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    output_dimensions: Option<RootSize>,
    axes: (
        [(f64, f64); 2],
        [crate::layout::RangeProvenance; 2],
        Option<(f64, f64)>,
    ),
    use_kind: GuideUse,
    round: &FeedbackRound,
    owner: &ComponentAddress,
    parent_insets: [i64; 4],
    measurements: Option<&HeightMeasurements>,
    dependencies: &[ConsumedGuideDependency],
) -> Result<f64, Error> {
    let theme = &crate::text::TextRequestContext::new(&registered.appearance, parent.text);
    let source = registered.source;
    let hard = crate::layout::interior::intrinsic_body_minimum_for_ranges(
        registered,
        intrinsic,
        operation,
        theme,
        Some(axes.0),
    )?;
    let preference = body_preference(source, Some(registered), intrinsic, operation, theme, hard)?;
    let sources = registered.source.prose();
    let present = sources.iter().any(Option::is_some);
    let prose = RootTitleBlockPlan::content_reserves(
        theme,
        sources,
        if present {
            theme.root_inner_width(width)?
        } else {
            width
        },
        RootAlignments::resolve(theme, registered.source.prose_alignments(), [None; 2]),
        &FitScope::root(),
    )
    .map_err(fit::PlanError::into_error)?;
    let slot = if use_kind == GuideUse::Local {
        registered.local_guide_slot()?
    } else {
        None
    };
    let identity = HeightInputs::new(
        registered,
        Some(canvas),
        output_dimensions,
        axes.0,
        axes.1,
        axes.2,
        width,
        parent_insets,
        round,
        GuideConsumption {
            use_kind,
            local_guide: slot.as_ref(),
            dependencies,
        },
    )?;
    if let Some(measurements) = measurements {
        if let Some(height) = measurements.measured(&identity, owner, round) {
            return Ok(height);
        }
    }
    let mut local = [0.0; 4];
    for (index, value) in local.iter_mut().enumerate() {
        let quanta = identity.own_insets[0][index]
            .checked_add(identity.own_insets[1][index])
            .ok_or_else(|| Error::Render("cell owned inset sum overflowed".into()))?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "cell insets are root-bounded spatial quanta"
        )]
        {
            *value = quanta as f64 / 1024.0;
        }
    }
    let rails = intrinsic.rail_set();
    let (rail_envelope, content_width) = match crate::layout::rail::envelope_for_width(
        rails,
        width,
        hard.0 + local[0] + local[1],
        theme,
        owner,
        round,
    )? {
        FitOutcome::Measured(value) => value,
        FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    let body_width = content_width - local[0] - local[1];
    let guide = if use_kind == GuideUse::Local {
        crate::layout::interior::sizing::guided_preference(source, Some(registered))?
    } else {
        None
    };
    let height = if guide.is_some() {
        crate::layout::interior::sizing::guided_body_height(
            source,
            Some(registered),
            intrinsic,
            operation,
            theme,
            body_width,
            guide.as_ref(),
            &FitScope::new(owner, 0),
            Some(axes.0),
        )?
    } else {
        source.natural_body_height(
            Some(registered),
            intrinsic,
            operation,
            theme,
            body_width,
            preference.1,
            Some(axes.0),
        )?
    };
    let content_height = height + local[2] + local[3];
    let body_height =
        content_height.max(rail_envelope.left_right_pref_h) + rail_envelope.top_bottom_pref_h;
    let mut height = prose.height_with_body(body_height)?;
    if let Some(strip) = registered
        .scope
        .canvas_slot
        .and_then(|i| canvas.placements.facet_strip(i))
    {
        height = height.add_pixels(super::strip::preferred_height(strip, parent, width)?)?;
    }
    if present {
        theme.root_outer_height(&height)
    } else {
        crate::theme::composition::hard(&height)
    }
}

/// Original working windows, including the raw Forest window that a resolved
/// x override can mask. These are sizing/key operands, not assigned domains.
#[expect(
    clippy::type_complexity,
    reason = "the original three narrow axis operands need no new retained input type"
)]
pub(super) fn axis_inputs(
    root: CanvasScope<'_, '_>,
    registered: &PlotRegistration<'_>,
    round: &FeedbackRound,
    initial_sizing: bool,
) -> Result<
    (
        [(f64, f64); 2],
        [crate::layout::RangeProvenance; 2],
        Option<(f64, f64)>,
    ),
    Error,
> {
    use crate::layout::RangeProvenance::{Automatic, Configured};
    let source = registered.source;
    let authored = [source.x_axis_spec(), source.y_axis_spec()];
    let base = registered.axes.ranges();
    let mut ranges = std::array::from_fn(|side| {
        authored[side]
            .window
            .map_or(base[side], crate::layout::RawWindow::pair)
    });
    let mut provenance = authored.map(|axis| {
        if axis.window.is_some() {
            Configured
        } else {
            Automatic
        }
    });
    let mut resolved_x = None;
    let topology = root.canvas_topology().domains();
    let slot = registered.scope.id.slot;
    let mut grouped = false;
    if let Some(&group_index) = topology.x_group_index_by_slot.get(&slot) {
        let cached = topology.x_group_domains.lock().map_err(|_| {
            Error::Render("Canvas shared x domain cache synchronization failed".into())
        })?;
        let shared = cached
            .get(group_index)
            .ok_or_else(|| Error::Render("Canvas shared x domain cache is missing".into()))?
            .unwrap_or(base[0]);
        if source.kind() == crate::plots::PlotKind::Forest
            && source.axis_scale_spec() == crate::coordinates::AxisScale::Log10
        {
            if initial_sizing {
                ranges[0] = base[0];
            }
            resolved_x = Some(shared);
        } else {
            ranges[0] = shared;
        }
        provenance[0] = registered.axes.sources()[0].base_provenance;
        grouped = true;
    }
    if !grouped {
        if let Some(range) =
            round.feedback_domain(&registered.scope.address, FeedbackKind::AutomaticDomainX)
        {
            ranges[0] = range;
        }
    }
    let mut grouped_y = false;
    if let Some(&group_index) = topology.y_group_index_by_slot.get(&slot) {
        let cached = topology.y_group_domains.lock().map_err(|_| {
            Error::Render("Canvas shared y domain cache synchronization failed".into())
        })?;
        let shared = cached
            .get(group_index)
            .ok_or_else(|| Error::Render("Canvas shared y domain cache is missing".into()))?
            .unwrap_or(base[1]);
        ranges[1] = shared;
        provenance[1] = registered.axes.sources()[1].base_provenance;
        grouped_y = true;
    }
    if !grouped_y {
        if let Some(range) =
            round.feedback_domain(&registered.scope.address, FeedbackKind::AutomaticDomainY)
        {
            ranges[1] = range;
        }
    }
    Ok((ranges, provenance, resolved_x))
}

pub(super) fn grid_gutters(
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
) -> Result<Vec<(usize, usize, EdgeSpaceRequirements)>, Error> {
    let source = scope.canvas();
    if !source.placements.is_grid() {
        return Ok(Vec::new());
    }
    let grid_owner = scope.grid_address()?;
    let grid_len = source.placements.grid_len();
    let mut gutters = Vec::new();
    fit::reserve(&mut gutters, grid_len, "Canvas content gutters")?;
    for index in 0..grid_len {
        let owner = grid_owner.child(
            AddressRole::CanvasCell,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas content address overflow".into()))?,
        )?;
        let [left, right, bottom, top] = round.assigned_axis_gutters(&owner);
        let ink = round.insets(&owner, FeedbackKind::OwnedInk);
        gutters.push((
            index / source.columns,
            index % source.columns,
            EdgeSpaceRequirements {
                left,
                right,
                bottom,
                top: top + ink[3],
            },
        ));
    }
    for (index, group) in scope.canvas_topology().gutter_groups().iter().enumerate() {
        let owner = grid_owner.child(
            AddressRole::CanvasRangeGroup,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas range group address overflow".into()))?,
        )?;
        let alignment = round.insets(&owner, FeedbackKind::SharedAlignment);
        for id in group {
            let Some(index) = scope.root.plots[id.slot]
                .scope
                .canvas_slot
                .filter(|&slot| slot < grid_len)
            else {
                continue;
            };
            gutters[index].2.left = gutters[index].2.left.max(alignment[0]);
            gutters[index].2.right = gutters[index].2.right.max(alignment[1]);
        }
    }
    Ok(gutters)
}

fn clamp_root_dimension(
    preferred_outer: f64,
    upper_outer: Option<f64>,
) -> Result<(f64, bool), Error> {
    let Some(upper_outer) = upper_outer else {
        return Ok((preferred_outer, false));
    };
    let ceiled = f64::from(root_dimension(preferred_outer)?);
    if ceiled <= upper_outer {
        return Ok((preferred_outer, false));
    }
    let floored = upper_outer.floor();
    Ok(if floored >= 1.0 {
        (floored, true)
    } else {
        (preferred_outer, true)
    })
}

pub(super) fn content_frame(
    source: &Canvas,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    height: f64,
    upper_height: Option<f64>,
) -> Result<(crate::layout::RootFramePlan, bool), Error> {
    let sources = source.prose();
    let alignments = RootAlignments::resolve(theme, source.prose_alignments(), [None; 2]);
    let prose = RootTitleBlockPlan::content_reserves(
        theme,
        sources,
        theme.root_inner_width(width)?,
        alignments,
        &FitScope::root(),
    )
    .map_err(fit::PlanError::into_error)?;
    let outer_pref = theme.root_outer_height(&prose.height_with_body(height)?)?;
    let outer_upper = upper_height
        .map(|limit| theme.root_outer_height(&prose.height_with_body(limit)?))
        .transpose()?;
    let (clamped_outer, upper_clamped) = clamp_root_dimension(outer_pref, outer_upper)?;
    let height = root_dimension(clamped_outer)?;
    let frame = crate::layout::RootFramePlan::measure(
        (width, f64::from(height)),
        theme,
        sources,
        alignments,
        (
            crate::layout::canvas::MINIMUM_PANEL_SPAN,
            crate::layout::canvas::MINIMUM_PANEL_SPAN,
        ),
    )
    .map_err(fit::PlanError::into_error)?;
    Ok((frame, upper_clamped))
}

fn preferred_width(
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
    measurements: Option<&HeightMeasurements>,
    require_fixed_width: bool,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(f64, Option<f64>), Error> {
    let source = scope.canvas();
    let request = scope.request();
    let theme = &request;
    source.coordinate_domains(scope, round)?;
    let (guide, guide_gap) = if let Some(slot) = &scope.canvas_topology().shared_guide {
        use crate::decorations::legend::Legend;
        (
            Legend::natural_preference(&slot.descriptor, theme)?,
            Legend::shared_gap(&slot.descriptor, theme)?,
        )
    } else {
        ((0.0, 0.0), 0.0)
    };
    let padding = theme.root_padding_lengths()?;
    let x_origin = padding.left.after_pixels(0.0)?;
    let fit_scope = FitScope::new(&scope.prefix_address(), 0);
    let (width, upper_width) = fit::measured(super::tracks::natural_width(
        x_origin,
        (&source.x_cuts, &source.y_cuts),
        &source.placements,
        &source.column_headers,
        &source.row_headers,
        &source.row_titles,
        theme,
        &fit_scope,
        &super::tracks::ContentSizing {
            source,
            root: scope,
            output_dimensions: None,
            initial_sizing: true,
            round,
            measurements,
            shared_allocation: None,
            width: if require_fixed_width {
                super::tracks::WidthSizing::Natural
            } else {
                super::tracks::WidthSizing::NaturalRelaxedFixed
            },
            natural_height: true,
        },
        parity,
    ))
    .map_err(fit::PlanError::into_error)?;
    let mut preferred = theme.root_outer_width(width + guide.0 + guide_gap)?;
    let upper = upper_width
        .map(|limit| theme.root_outer_width(limit + guide.0 + guide_gap))
        .transpose()?;
    let sources = source.prose();
    for (text, appearance) in sources
        .into_iter()
        .zip(RootTitleBlockPlan::appearances(theme, sources))
    {
        if let Some(text) = text {
            preferred =
                preferred.max(theme.root_outer_width(text_width(theme, text, appearance)?)?);
        }
    }
    Ok((preferred, upper))
}

fn height_for_width(
    scope: CanvasScope<'_, '_>,
    width: f64,
    round: &FeedbackRound,
    measurements: &HeightMeasurements,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<f64, Error> {
    let source = scope.canvas();
    let request = scope.request();
    let theme = &request;
    source.coordinate_domains(scope, round)?;
    let gutters = grid_gutters(scope, round)?;
    let guide_height = if let Some(slot) = &scope.canvas_topology().shared_guide {
        use crate::decorations::legend::Legend;
        Legend::natural_preference(&slot.descriptor, theme)?.1
    } else {
        0.0
    };
    let padding = theme.root_padding_lengths()?;
    let sources = source.prose();
    let fit_scope = FitScope::new(&scope.prefix_address(), 0);
    let prose = RootTitleBlockPlan::content_reserves(
        theme,
        sources,
        theme.root_inner_width(width)?,
        RootAlignments::resolve(theme, source.prose_alignments(), [None; 2]),
        &fit_scope,
    )
    .map_err(fit::PlanError::into_error)?;
    let x_origin = padding.left.after_pixels(0.0)?;
    let x1 = padding.right.before_pixels(width)?;
    let top_origin = crate::layout::kernel::nearest_spatial_quanta(
        prose.top.add_length(&padding.top).after_pixels(0.0)?,
    )?;
    let grid = fit::measured(super::tracks::allocate(
        PixelRect::new(x_origin, x1, 0.0, 0.0),
        top_origin,
        (&source.x_cuts, &source.y_cuts),
        &source.placements,
        scope,
        Some(round),
        &source.column_headers,
        &source.row_headers,
        &source.row_titles,
        &gutters,
        theme,
        &fit_scope,
        Some(&super::tracks::ContentSizing {
            source,
            root: scope,
            output_dimensions: None,
            initial_sizing: true,
            round,
            measurements: Some(measurements),
            shared_allocation: None,
            width: super::tracks::WidthSizing::Assigned,
            natural_height: true,
        }),
        parity,
    ))
    .map_err(fit::PlanError::into_error)?;
    let outer_height =
        theme.root_outer_height(&prose.height_with_body(grid.size.1.max(guide_height))?)?;
    let upper_outer_height = grid
        .y_upper_max
        .map(|limit| theme.root_outer_height(&prose.height_with_body(limit)?))
        .transpose()?;
    let height = root_dimension(clamp_root_dimension(outer_height, upper_outer_height)?.0)?;
    Ok(f64::from(height))
}

fn preferred_width_direct(
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
    measurements: Option<&HeightMeasurements>,
    require_fixed_width: bool,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(f64, Option<f64>), Error> {
    preferred_width(scope, round, measurements, require_fixed_width, parity)
}

pub(super) fn nested_preferred_width(
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
    measurements: Option<&HeightMeasurements>,
    require_fixed_width: bool,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<f64, Error> {
    let key = (scope_cache_key(scope), require_fixed_width);
    let cached = NESTED_WIDTHS.with(|cell| {
        cell.borrow()
            .as_ref()
            .and_then(|map| map.get(&key).copied())
    });
    if let Some(value) = cached {
        return Ok(value);
    }
    let levels = collect_canvas_subtree(scope, true)?;
    let previous =
        NESTED_WIDTHS.with(|cell| cell.borrow_mut().replace(std::collections::HashMap::new()));
    let result = (|| -> Result<f64, Error> {
        for level in levels.iter().rev() {
            crate::operation::check()?;
            let (preferred, upper) =
                preferred_width_direct(*level, round, measurements, require_fixed_width, parity)?;
            let width = clamp_root_dimension(preferred, upper)?.0;
            NESTED_WIDTHS.with(|cell| {
                if let Some(map) = cell.borrow_mut().as_mut() {
                    map.insert((scope_cache_key(*level), require_fixed_width), width);
                }
            });
        }
        NESTED_WIDTHS.with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(|map| map.get(&key).copied())
                .ok_or_else(|| Error::Render("nested Canvas preferred width missing".into()))
        })
    })();
    NESTED_WIDTHS.with(|cell| *cell.borrow_mut() = previous);
    result
}

pub(super) fn nested_preferred_height(
    scope: CanvasScope<'_, '_>,
    width: f64,
    round: &FeedbackRound,
    measurements: Option<&HeightMeasurements>,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<f64, Error> {
    // Unlike bottom-up minima/widths, height depends on the actual width
    // just assigned by the parent's still-active track solver.
    crate::orchestrator::RenderStack::CanvasChild.check()?;
    if let Some(measurements) = measurements {
        height_for_width(scope, width, round, measurements, parity)
    } else {
        let local = HeightMeasurements::default();
        height_for_width(scope, width, round, &local, parity)
    }
}

fn nested_minimum_direct(
    assigned: &[(f64, f64)],
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(f64, f64), Error> {
    let source = scope.canvas();
    let request = scope.request();
    let theme = &request;
    source.coordinate_domains(scope, round)?;
    let fit_scope = FitScope::new(&scope.prefix_address(), 0);
    let tracks_min = fit::measured(super::tracks::minimum(
        &source.placements,
        (&source.x_cuts, &source.y_cuts),
        (0, 0),
        assigned,
        scope,
        round,
        theme,
        &fit_scope,
        parity,
    ))
    .map_err(fit::PlanError::into_error)?;
    let hard_width = theme.root_outer_width(tracks_min.0.max(scope.root_text().widths().0))?;
    let prose = source.prose();
    let hard_height = if prose.iter().any(Option::is_some) {
        RootTitleBlockPlan::minimum_height(theme, prose, tracks_min.1)?
    } else {
        theme.root_outer_height(&crate::theme::spacing::ExactLength::pixels(tracks_min.1)?)?
    };
    Ok((hard_width, hard_height))
}

pub(super) fn nested_minimum(
    scope: CanvasScope<'_, '_>,
    round: &FeedbackRound,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(f64, f64), Error> {
    let key = scope_cache_key(scope);
    let cached = NESTED_MINIMA.with(|cell| {
        cell.borrow()
            .as_ref()
            .and_then(|map| map.get(&key).copied())
    });
    if let Some(value) = cached {
        return Ok(value);
    }
    subtree_minimum(
        scope,
        &collect_canvas_subtree(scope, false)?,
        None,
        round,
        parity,
    )
}

pub(super) fn nested_height_floor(
    scope: CanvasScope<'_, '_>,
    interval: (f64, f64),
    round: &FeedbackRound,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<f64, Error> {
    let levels = collect_canvas_subtree(scope, false)?;
    for level in &levels {
        for panel in level.canvas_panels().iter().flatten() {
            crate::operation::check()?;
            if match panel {
                super::PanelIntrinsics::Text(_) => true,
                super::PanelIntrinsics::Element(element) => element.has_height_floor_at_width(),
                super::PanelIntrinsics::Axis(_) => false,
            } {
                return Ok(subtree_minimum(scope, &levels, Some(interval), round, parity)?.1);
            }
        }
    }
    // The assignment already contains the ordinary intrinsic minimum.
    Ok(0.0)
}

fn subtree_minimum(
    scope: CanvasScope<'_, '_>,
    levels: &[CanvasScope<'_, '_>],
    interval: Option<(f64, f64)>,
    round: &FeedbackRound,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(f64, f64), Error> {
    let key = scope_cache_key(scope);
    let mut minima = NestedMinima::new();
    minima
        .try_reserve(levels.len())
        .map_err(|_| Error::Render("Canvas subtree minimum allocation failed".into()))?;
    let previous = NESTED_MINIMA.with(|cell| cell.borrow_mut().replace(minima));
    let result = (|| -> Result<(f64, f64), Error> {
        for level in levels.iter().rev() {
            crate::operation::check()?;
            let minimum = nested_minimum_direct(&[], *level, round, parity)?;
            NESTED_MINIMA.with(|cell| {
                if let Some(map) = cell.borrow_mut().as_mut() {
                    map.insert(scope_cache_key(*level), minimum);
                }
            });
        }
        if let Some(interval) = interval {
            propagate_aligned_widths(scope, interval, levels.len(), round, parity)?;
        }
        NESTED_MINIMA.with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(|map| map.get(&key).copied())
                .ok_or_else(|| Error::Render("nested Canvas minimum missing".into()))
        })
    })();
    NESTED_MINIMA.with(|cell| *cell.borrow_mut() = previous);
    result
}

// Width flows down from the aligned parent. Only after all columns are
// settled can a child's hard height flow back through spans and free cuts.
// Keep the original width minima throughout: a height measured at one
// assignment must never enlarge another assignment's width demand.
fn propagate_aligned_widths(
    scope: CanvasScope<'_, '_>,
    interval: (f64, f64),
    count: usize,
    round: &FeedbackRound,
    parity: &mut crate::layout::kernel::OriginParity,
) -> Result<(), Error> {
    let mut stack = Vec::new();
    let mut assigned = Vec::new();
    fit::reserve(&mut stack, count, "Canvas assigned width stack")?;
    fit::reserve(&mut assigned, count, "Canvas assigned subtrees")?;
    stack.push((scope, interval));
    while let Some((level, bounds)) = stack.pop() {
        crate::operation::check()?;
        // A guide trial or a row budget coupled to columns can still
        // change these widths. No single column projection is a proof.
        if level.canvas_topology().shared_guide.is_some()
            || super::tracks::has_aspect_declaration(&level.canvas().row_tracks)?
        {
            continue;
        }
        let columns = super::tracks::assigned_columns(level, bounds, round, parity)?;
        for (index, &edges) in columns.iter().enumerate() {
            if let Some(child) = level.child_scope(index) {
                stack.push((child, edges));
            }
        }
        assigned.push((level, columns));
    }
    for (level, columns) in assigned.into_iter().rev() {
        crate::operation::check()?;
        let height = nested_minimum_direct(&columns, level, round, parity)?.1;
        NESTED_MINIMA.with(|cell| {
            let mut cache = cell.borrow_mut();
            let entry = cache
                .as_mut()
                .and_then(|map| map.get_mut(&scope_cache_key(level)))
                .expect("subtree intrinsic minimum");
            entry.1 = entry.1.max(height);
        });
    }
    Ok(())
}

pub(super) fn measure(
    scope: CanvasScope<'_, '_>,
    requested: crate::layout::RootRequest,
    round: &FeedbackRound,
    measurements: &HeightMeasurements,
) -> Result<RootSize, Error> {
    let source = scope.canvas();
    let requested_width = requested.exact_width();
    if let Some(size) = requested.exact_size() {
        return Ok(size);
    }
    for (index, panel) in source.placements.plots().enumerate() {
        let Some(panel) = panel else { continue };
        let registered = scope.canvas_plot(index).expect("prepared Canvas plot");
        registered.scope.render_name.as_deref().ok_or_else(|| {
            Error::Render("Canvas content child requires its prepared scope".into())
        })?;
        crate::layout::interior::InteriorRoute::classify(registered.source.kind())
            .validate(panel)?;
    }
    let mut parity = crate::layout::kernel::OriginParity::default();
    let mut preferred_width_value = 0.0;
    if requested_width.is_none() {
        let (preferred, upper) =
            preferred_width(scope, round, Some(measurements), true, &mut parity)?;
        preferred_width_value = clamp_root_dimension(preferred, upper)?.0;
    }
    let width = requested.select_width(preferred_width_value)?;
    if let Some(height) = requested.exact_height() {
        return Ok(RootSize::new(width, height));
    }
    let height = height_for_width(scope, width, round, measurements, &mut parity)?;
    Ok(RootSize::new(width, height))
}
