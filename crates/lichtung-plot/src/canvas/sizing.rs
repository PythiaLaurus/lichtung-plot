//! Content sizing uses the rendering Grid's canonical track requirements.

use super::Canvas;
use crate::decorations::legend::discrete::scoped::{
    ConsumedGuideDependency, GuideConsumption, GuideUse, ScopedGuideInputs,
};
use crate::decorations::title_block::plan::{RootAlignments, RootTitleBlockPlan};
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{self, FitScope};
use crate::layout::interior::sizing::{body_preference, text_width};
use crate::layout::kernel::{root_dimension, FeedbackKind, FeedbackRound};
use crate::layout::RootSize;
use crate::layout::{AddressRole, ComponentAddress, PixelRect};
use crate::orchestrator::registration::{PlotOccurrenceId, PlotRegistration};
use crate::orchestrator::root::Root;
use crate::Error;

/// Root-local measured consequences. Source data, labels, typography and guide
/// semantics are immutable under this owner; coordinated inputs below are not.
#[derive(Default)]
pub(crate) struct HeightMeasurements {
    records: Vec<Option<HeightMeasurement>>,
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
    height: f64,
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
        owner: &ComponentAddress,
        guides: GuideConsumption<'_>,
    ) -> Result<Self, Error> {
        registered.axes.coordinate().ok_or_else(|| {
            Error::Render("height measurement requires prepared cell axes".into())
        })?;
        let ranges = ranges.map(|range| [range.0.to_bits(), range.1.to_bits()]);
        let source = registered.source;
        let child =
            ComponentAddress::root().child(AddressRole::CanvasCell, owner.leaf_slot_index())?;
        let own_insets = [
            round.assigned_axis_gutters_quanta(&child),
            round.insets_quanta(&child, FeedbackKind::OwnedInk),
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
    fn measured(
        &self,
        inputs: &HeightInputs,
        owner: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Result<Option<f64>, Error> {
        let index = usize::try_from(owner.leaf_slot_index())
            .map_err(|_| Error::Render("content height slot overflowed".into()))?;
        let Some(Some(entry)) = self.records.get(index) else {
            return Ok(None);
        };
        if entry.inputs.matches_assignment(inputs) && entry.inputs.guides.stable(round) {
            Ok(Some(entry.height))
        } else {
            Ok(None)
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
            owner,
            guides,
        )?;
        let index = usize::try_from(owner.leaf_slot_index())
            .map_err(|_| Error::Render("content height slot overflowed".into()))?;
        let entries = &mut self.records;
        let needed = index
            .checked_add(1)
            .ok_or_else(|| Error::Render("content height slot count overflowed".into()))?;
        if entries.len() < needed {
            let additional = needed - entries.len();
            fit::reserve(entries, additional, "content height measurement inputs")?;
            entries.resize_with(needed, || None);
        }

        entries[index] = Some(HeightMeasurement {
            inputs,
            height: crate::layout::kernel::required_length(height)?,
        });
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
    crate::layout::kernel::required_length(
        height + gutters[2] + gutters[3] + ink[2] + ink[3] + local_text_height,
    )
}

#[expect(
    clippy::too_many_arguments,
    clippy::type_complexity,
    reason = "keep the ordered hard/preference/prose/key/lookup program and its three original narrow axis operands together"
)]
pub(super) fn cell_height(
    registered: &PlotRegistration<'_>,
    operation: &crate::font::canonical::OperationContext,
    canvas: &Canvas,
    theme: &crate::text::TextRequestContext<'_, '_>,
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
        owner,
        GuideConsumption {
            use_kind,
            local_guide: slot.as_ref(),
            dependencies,
        },
    )?;
    if let Some(measurements) = measurements {
        if let Some(height) = measurements.measured(&identity, owner, round)? {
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
    let body_width = width - local[0] - local[1];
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

    let height = prose.height_with_body(height + local[2] + local[3])?;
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
    root: &Root<'_>,
    registered: &PlotRegistration<'_>,
    round: &FeedbackRound,
    initial_sizing: bool,
) -> (
    [(f64, f64); 2],
    [crate::layout::RangeProvenance; 2],
    Option<(f64, f64)>,
) {
    use crate::layout::RangeProvenance::{Automatic, Configured, Shared};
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
    let mut grouped = false;
    for group in &root.canvas_topology().range_groups {
        if !group.contains(&registered.scope.id) {
            continue;
        }
        if registered.axes.sources()[0].temporal.is_some() {
            ranges[0] = base[0];
            if authored[0].window.is_none() && authored[0].temporal_window.is_none() {
                provenance[0] = Shared;
            }
            grouped = true;
            continue;
        }
        let mut shared: Option<(f64, f64)> = None;
        for id in group {
            let member = &root.plots[id.slot];
            let base = member.axes.ranges()[0];
            let range = round
                .feedback_domain(&member.scope.address, FeedbackKind::AutomaticDomainX)
                .map_or(base, |range| (base.0.min(range.0), base.1.max(range.1)));
            shared =
                Some(shared.map_or(range, |prior| (prior.0.min(range.0), prior.1.max(range.1))));
        }
        let shared = shared.expect("validated nonempty shared x group");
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
        if authored[0].window.is_none() && authored[0].temporal_window.is_none() {
            provenance[0] = Shared;
        }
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
    for group in &root.canvas_topology().y_range_groups {
        if !group.contains(&registered.scope.id) {
            continue;
        }
        if registered.axes.sources()[1].temporal.is_some() {
            ranges[1] = base[1];
        } else {
            let mut shared: Option<(f64, f64)> = None;
            for id in group {
                let member = &root.plots[id.slot];
                let mb = member.axes.ranges()[1];
                let r = round
                    .feedback_domain(&member.scope.address, FeedbackKind::AutomaticDomainY)
                    .map_or(mb, |range| (mb.0.min(range.0), mb.1.max(range.1)));
                shared = Some(shared.map_or(r, |prior| (prior.0.min(r.0), prior.1.max(r.1))));
            }
            if let Some(s) = shared {
                ranges[1] = s;
            }
        }
        if authored[1].window.is_none() && authored[1].temporal_window.is_none() {
            provenance[1] = Shared;
        }
        grouped_y = true;
    }
    if !grouped_y {
        if let Some(range) =
            round.feedback_domain(&registered.scope.address, FeedbackKind::AutomaticDomainY)
        {
            ranges[1] = range;
        }
    }
    (ranges, provenance, resolved_x)
}

pub(super) fn grid_gutters(
    source: &Canvas,
    root: &Root<'_>,
    round: &FeedbackRound,
) -> Result<Vec<(usize, usize, EdgeSpaceRequirements)>, Error> {
    let grid_owner = ComponentAddress::root().child(AddressRole::CanvasGrid, 0)?;
    let mut gutters = Vec::new();
    fit::reserve(
        &mut gutters,
        source.placements.len(),
        "Canvas content gutters",
    )?;
    for index in 0..source.placements.len() {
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
    for (index, group) in root.canvas_topology().range_groups.iter().enumerate() {
        let owner = grid_owner.child(
            AddressRole::CanvasRangeGroup,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas range group address overflow".into()))?,
        )?;
        let alignment = round.insets(&owner, FeedbackKind::SharedAlignment);
        for id in group {
            let index = usize::try_from(root.plots[id.slot].scope.address.leaf_slot_index())
                .expect("Canvas slot fits usize");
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

#[expect(
    clippy::too_many_lines,
    reason = "one root composes prepared scientific cells, shared gutters, a guide and root text"
)]
pub(super) fn measure(
    source: &Canvas,
    prepared: &Root<'_>,
    requested: crate::layout::RootRequest,
    round: &FeedbackRound,
    measurements: &HeightMeasurements,
) -> Result<RootSize, Error> {
    let requested_width = requested.exact_width();
    if let Some(size) = requested.exact_size() {
        return Ok(size);
    }
    let theme = &prepared.request();
    for (index, panel) in source.placements.plots().enumerate() {
        let Some(panel) = panel else { continue };
        let registered = prepared.canvas_plot(index).expect("prepared Canvas plot");
        registered.scope.render_name.as_deref().ok_or_else(|| {
            Error::Render("Canvas content child requires its prepared scope".into())
        })?;
        crate::layout::interior::InteriorRoute::classify(registered.source.kind())
            .validate(panel)?;
    }
    source.coordinate_domains(prepared, round)?;
    let grid_owner = ComponentAddress::root().child(AddressRole::CanvasGrid, 0)?;
    let mut gutters = Vec::new();
    fit::reserve(
        &mut gutters,
        source.placements.len(),
        "Canvas content gutters",
    )?;
    for index in 0..source.placements.len() {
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
    for (index, group) in prepared.canvas_topology().range_groups.iter().enumerate() {
        let owner = grid_owner.child(
            AddressRole::CanvasRangeGroup,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas range group address overflow".into()))?,
        )?;
        let alignment = round.insets(&owner, FeedbackKind::SharedAlignment);
        for id in group {
            let index = usize::try_from(prepared.plots[id.slot].scope.address.leaf_slot_index())
                .expect("Canvas slot fits usize");
            gutters[index].2.left = gutters[index].2.left.max(alignment[0]);
            gutters[index].2.right = gutters[index].2.right.max(alignment[1]);
        }
    }
    let (guide, guide_gap) = if let Some(slot) = &prepared.canvas_topology().shared_guide {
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
    // Initial selection excludes feedback. Empty/trailing tracks and spanning text
    // use precisely the rendering allocator's declared topology.
    let (mut preferred_width, upper_outer_width) = if requested_width.is_none() {
        let (width, upper_width) = fit::measured(super::tracks::natural_width(
            x_origin,
            (&source.x_cuts, &source.y_cuts),
            &source.placements,
            &source.column_headers,
            &source.row_headers,
            &source.row_titles,
            theme,
            &FitScope::root(),
            &super::tracks::ContentSizing {
                source,
                root: prepared,
                output_dimensions: None,
                initial_sizing: true,
                round,
                measurements: Some(measurements),
                shared_allocation: None,
                natural_width: true,
                natural_height: true,
            },
        ))
        .map_err(fit::PlanError::into_error)?;
        let outer = theme.root_outer_width(width + guide.0 + guide_gap)?;
        let upper = upper_width
            .map(|limit| theme.root_outer_width(limit + guide.0 + guide_gap))
            .transpose()?;
        (outer, upper)
    } else {
        (0.0, None)
    };
    let sources = source.prose();
    if requested_width.is_none() {
        for (text, appearance) in sources
            .into_iter()
            .zip(RootTitleBlockPlan::appearances(theme, sources))
        {
            if let Some(text) = text {
                preferred_width = preferred_width
                    .max(theme.root_outer_width(text_width(theme, text, appearance)?)?);
            }
        }
        preferred_width = clamp_root_dimension(preferred_width, upper_outer_width)?.0;
    }
    let width = requested.select_width(preferred_width)?;
    if let Some(height) = requested.exact_height() {
        return Ok(RootSize::new(width, height));
    }
    let prose = RootTitleBlockPlan::content_reserves(
        theme,
        sources,
        theme.root_inner_width(width)?,
        RootAlignments::resolve(theme, source.prose_alignments(), [None; 2]),
        &FitScope::root(),
    )
    .map_err(fit::PlanError::into_error)?;
    let x1 = padding.right.before_pixels(width)?;
    let top_origin = crate::layout::kernel::nearest_spatial_quanta(
        prose.top.add_length(&padding.top).after_pixels(0.0)?,
    )?;
    let grid = fit::measured(super::tracks::allocate(
        PixelRect::new(x_origin, x1, 0.0, 0.0),
        top_origin,
        (&source.x_cuts, &source.y_cuts),
        &source.placements,
        prepared,
        Some(round),
        &source.column_headers,
        &source.row_headers,
        &source.row_titles,
        &gutters,
        theme,
        &FitScope::root(),
        Some(&super::tracks::ContentSizing {
            source,
            root: prepared,
            output_dimensions: None,
            initial_sizing: true,
            round,
            measurements: Some(measurements),
            shared_allocation: None,
            natural_width: false,
            natural_height: true,
        }),
    ))
    .map_err(fit::PlanError::into_error)?;
    let outer_height =
        theme.root_outer_height(&prose.height_with_body(grid.size.1.max(guide.1))?)?;
    let upper_outer_height = grid
        .y_upper_max
        .map(|limit| theme.root_outer_height(&prose.height_with_body(limit)?))
        .transpose()?;
    let height = root_dimension(clamp_root_dimension(outer_height, upper_outer_height)?.0)?;
    Ok(RootSize::new(width, height))
}
