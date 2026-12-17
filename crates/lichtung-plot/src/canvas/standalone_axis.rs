//! Direct placement of standalone independent `Axis` and `Ticks` declarations.
//!
//! Uses the same axis admission, text census, intrinsic measurement, tick
//! planning, label cells and drawing as Canvas-owned independent axes through
//! the native root kernel feedback, capture and font-sealing lifecycle.

use crate::composition::standalone::{self, StandaloneBase};
use crate::coordinates::{AxisRef, AxisSource};
use crate::elements::drawn::PlacementBase;
use crate::layout::canvas::MINIMUM_PANEL_SPAN;
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::kernel::{plan_root_with_options, root_dimension, FeedbackRound};
use crate::layout::panel::{AxisPanelPlan, BorrowedAxisSource, FrozenAxis};
use crate::layout::{
    ComponentAddress, FrozenRoot, LayoutNode, MeasuredLayout, PaintRole, PanelPath, PixelRect,
    Rect, RootRequest, RootSize,
};
use crate::numeric::context::OwnerInfo;
use crate::numeric::source::NumericBinding;
use crate::orchestrator::TextReplayPlan;
use crate::render::backend::with_paint;
use crate::text::{TextRequestContext, TextService};
use crate::theme::{ResolvedTheme, Theme};
use crate::{Error, Result};

const LAYOUT_TOLERANCE: f64 = 1.0 / 1024.0;

#[derive(Clone, Copy, Default)]
struct Bounds {
    width: Option<f64>,
    height: Option<f64>,
}

fn bounds(constraint: Option<RootRequest>) -> Result<Bounds> {
    let mut bounds = Bounds::default();
    match constraint {
        None | Some(RootRequest::Natural) => {}
        Some(RootRequest::MaxWidth(maximum)) => bounds.width = Some(f64::from(maximum)),
        Some(RootRequest::ExactWidth(width)) => bounds.width = Some(f64::from_bits(width)),
        Some(RootRequest::ExactHeight(height)) => bounds.height = Some(f64::from_bits(height)),
        Some(RootRequest::ExactSize(size)) => {
            let (width, height) = size.dimensions()?;
            bounds.width = Some(width);
            bounds.height = Some(height);
        }
    }
    Ok(bounds)
}

fn kernel_request(bounds: Bounds, vertical: bool) -> RootRequest {
    if vertical {
        bounds
            .height
            .map_or(RootRequest::Natural, RootRequest::height)
    } else {
        bounds
            .width
            .map_or(RootRequest::Natural, RootRequest::width)
    }
}

fn standalone_owner() -> OwnerInfo {
    OwnerInfo {
        kind: None,
        layer_slot: crate::elements::LayerSlot::Primary,
        canvas: None,
        free_panel: None,
        facet: None,
        original_facet: None,
        shared: false,
        canvas_occurrence: None,
        component_rail: None,
        plot_occurrence: None,
        scope: None,
        alpha_guide: None,
        matrix_variable: None,
    }
}

fn axis_miss(scope: &FitScope, message: impl Into<String>) -> Error {
    scope.failure(FitKind::Tick, message).into_error()
}

struct PreparedAxis {
    theme: ResolvedTheme,
    text: TextService,
    operation: crate::font::canonical::OperationContext,
    intrinsic: crate::canvas::axis::AxisIntrinsics,
    fixed_span: Option<f64>,
    categories: Vec<crate::layout::DisplayTick>,
    address: ComponentAddress,
    owner: OwnerInfo,
}

fn exact_height(request: RootRequest) -> Option<f64> {
    request.exact_height().or_else(|| {
        request
            .exact_size()
            .and_then(|size| size.dimensions().ok())
            .map(|(_, height)| height)
    })
}

fn natural_spine(prepared: &PreparedAxis, vertical: bool) -> f64 {
    let preference = if vertical {
        prepared.intrinsic.preferred_span
    } else {
        prepared.intrinsic.preferred_width
    };
    // Keep the 66ch readability preference and add the measured fixed-label
    // spacing burden. Neighbor feedback then reserves the actual outer overhang.
    prepared
        .fixed_span
        .map_or(preference, |span| preference + span)
        .max(prepared.intrinsic.hard)
}

fn span_panel(
    vertical: bool,
    assigned: RootRequest,
    bounds: Bounds,
    prepared: &PreparedAxis,
    [left, right, bottom, top]: [f64; 4],
    scope: &FitScope,
) -> Result<(f64, f64)> {
    if vertical {
        let panel_height = if let Some(height) = exact_height(assigned) {
            let panel = height - bottom - top;
            if panel <= 0.0 {
                return Err(axis_miss(scope, "axis decorations leave no spine"));
            }
            panel
        } else {
            natural_spine(prepared, true)
        };
        let minimum_width = MINIMUM_PANEL_SPAN + left + right;
        let natural_width = prepared.intrinsic.preferred_width.max(minimum_width);
        let panel_width = if let Some(width) = assigned.exact_width() {
            width - left - right
        } else if let Some(bound) = bounds.width {
            if bound + LAYOUT_TOLERANCE < minimum_width {
                return Err(axis_miss(
                    scope,
                    format!(
                        "independent vertical axis requires {minimum_width} px width but constraints allow {bound} px"
                    ),
                ));
            }
            natural_width.min(bound) - left - right
        } else {
            natural_width - left - right
        };
        if panel_width <= 0.0 || !panel_width.is_finite() || !panel_height.is_finite() {
            return Err(axis_miss(scope, "axis decorations leave no spine"));
        }
        Ok((panel_width, panel_height))
    } else {
        let panel_width = if let Some(width) = assigned.exact_width() {
            let panel = width - left - right;
            if panel <= 0.0 {
                return Err(axis_miss(scope, "axis decorations leave no spine"));
            }
            panel
        } else if let Some(bound) = bounds.width {
            let panel = bound - left - right;
            if panel <= 0.0 {
                return Err(axis_miss(scope, "axis decorations leave no spine"));
            }
            panel
        } else {
            natural_spine(prepared, false)
        };
        if !panel_width.is_finite() {
            return Err(axis_miss(scope, "axis decorations leave no spine"));
        }
        Ok((panel_width, MINIMUM_PANEL_SPAN))
    }
}

fn cell_size(
    vertical: bool,
    assigned: RootRequest,
    bounds: Bounds,
    prepared: &PreparedAxis,
    [left, right, bottom, top]: [f64; 4],
    scope: &FitScope,
) -> Result<RootSize> {
    if vertical {
        let cell_height = if let Some(height) = exact_height(assigned) {
            height
        } else {
            f64::from(root_dimension(
                natural_spine(prepared, true) + bottom + top,
            )?)
        };
        let minimum_width = MINIMUM_PANEL_SPAN + left + right;
        let natural_width = prepared.intrinsic.preferred_width.max(minimum_width);
        let cell_width = if let Some(width) = assigned.exact_width() {
            width
        } else if let Some(bound) = bounds.width {
            if bound + LAYOUT_TOLERANCE < minimum_width {
                return Err(axis_miss(
                    scope,
                    format!(
                        "independent vertical axis requires {minimum_width} px width but constraints allow {bound} px"
                    ),
                ));
            }
            f64::from(root_dimension(natural_width.min(bound))?)
        } else {
            f64::from(root_dimension(natural_width)?)
        };
        if let Some(bound) = bounds.width {
            if cell_width > bound + LAYOUT_TOLERANCE {
                return Err(axis_miss(
                    scope,
                    format!(
                        "independent vertical axis requires {cell_width} px width but constraints allow {bound} px"
                    ),
                ));
            }
        }
        Ok(RootSize::new(cell_width, cell_height))
    } else {
        let cell_width = if let Some(width) = assigned.exact_width() {
            width
        } else if let Some(bound) = bounds.width {
            bound
        } else {
            f64::from(root_dimension(
                natural_spine(prepared, false) + left + right,
            )?)
        };
        let total_height = MINIMUM_PANEL_SPAN + bottom + top;
        let cell_height = f64::from(root_dimension(total_height)?);
        if let Some(bound) = bounds.height {
            if cell_height > bound + LAYOUT_TOLERANCE {
                return Err(axis_miss(
                    scope,
                    format!(
                        "independent horizontal axis requires {cell_height} px height but constraints allow {bound} px"
                    ),
                ));
            }
        }
        if let Some(bound) = bounds.width {
            if cell_width > bound + LAYOUT_TOLERANCE {
                return Err(axis_miss(
                    scope,
                    format!(
                        "independent horizontal axis requires {cell_width} px width but constraints allow {bound} px"
                    ),
                ));
            }
        }
        Ok(RootSize::new(cell_width, cell_height))
    }
}

fn finish_measured_axis(
    prepared: &PreparedAxis,
    assigned: RootRequest,
    bounds: Bounds,
    vertical: bool,
    round: &mut FeedbackRound,
    scope: &FitScope,
    measured: std::result::Result<Option<AxisPanelPlan>, PlanError>,
) -> Result<MeasuredLayout<AxisPanelPlan>> {
    let measured = measured.map_err(PlanError::into_error)?;
    let plan = measured.ok_or_else(|| {
        Error::Render("visible standalone axis produced no measured panel".into())
    })?;
    let bands = plan.requirements(round)?;
    let automatic_height = assigned.automatic_height();
    let _ = round.request_axis_gutters(
        &prepared.address,
        &prepared.address,
        bands,
        automatic_height,
    )?;
    let size = cell_size(vertical, assigned, bounds, prepared, bands, scope)?;
    Ok(MeasuredLayout::new(size, plan))
}

fn measure_axis(
    axis: &AxisSource,
    prepared: &PreparedAxis,
    assigned: RootRequest,
    bounds: Bounds,
    vertical: bool,
    round: &mut FeedbackRound,
) -> Result<MeasuredLayout<AxisPanelPlan>> {
    let scope = FitScope::new(&prepared.address, 0);
    let previous = round.assigned_axis_gutters(&prepared.address);
    let (panel_width, panel_height) =
        span_panel(vertical, assigned, bounds, prepared, previous, &scope)?;
    let panel = PixelRect::new(
        previous[0],
        previous[0] + panel_width,
        previous[2],
        previous[2] + panel_height,
    );
    let theme = TextRequestContext::new(&prepared.theme, &prepared.text);
    let binding = NumericBinding {
        operation: &prepared.operation,
        owner: &prepared.owner,
        plot_id: None,
    };
    let owner_path = PanelPath::root();
    let measured = axis.measure_standalone(
        panel,
        prepared.intrinsic.range,
        &prepared.categories,
        &theme,
        binding,
        &owner_path,
        &scope,
    );
    finish_measured_axis(
        prepared, assigned, bounds, vertical, round, &scope, measured,
    )
}

struct FrozenSupplier<'a> {
    axis: &'a FrozenAxis,
    ticks: Option<BorrowedAxisSource>,
}

fn measure_borrowed_axis(
    axis: &AxisSource,
    source: &FrozenSupplier<'_>,
    prepared: &PreparedAxis,
    assigned: RootRequest,
    bounds: Bounds,
    vertical: bool,
    round: &mut FeedbackRound,
) -> Result<MeasuredLayout<AxisPanelPlan>> {
    let scope = FitScope::new(&prepared.address, 0);
    let previous = round.assigned_axis_gutters(&prepared.address);
    let (panel_width, panel_height) =
        span_panel(vertical, assigned, bounds, prepared, previous, &scope)?;
    let panel = PixelRect::new(
        previous[0],
        previous[0] + panel_width,
        previous[2],
        previous[2] + panel_height,
    );
    let theme = TextRequestContext::new(&prepared.theme, &prepared.text);
    let measured = axis.measure_borrowed_frozen(
        panel,
        source.axis,
        &theme,
        &prepared.operation,
        source.ticks.as_ref(),
        &scope,
    );
    finish_measured_axis(
        prepared, assigned, bounds, vertical, round, &scope, measured,
    )
}

fn axis_node(
    assigned: RootSize,
    root: &PanelPath,
    layout_height: f64,
    plan: &AxisPanelPlan,
) -> Result<LayoutNode> {
    let (width, height) = assigned.dimensions()?;
    let viewport = Rect::new(0., 0., width, height)?;
    LayoutNode::axis_panel(root, viewport, layout_height, Some(plan))
}

fn resolve_frozen_axis<'a>(
    axis: &AxisSource,
    path: &PanelPath,
    axis_ref: &AxisRef,
    base: Option<&'a dyn PlacementBase>,
    picking: bool,
) -> Result<FrozenSupplier<'a>> {
    let prefix = || format!("Axis::from_panel({path:?}, {axis_ref:?})");
    let fail = |message: &str| Error::Data(format!("{}: {message}", prefix()).into());
    let base = base.ok_or_else(|| {
        fail("borrowed placement requires a native Output base with captured panel axes")
    })?;
    let canonical = base
        .canonical_panel(path)
        .map_err(|error| error.with_prefix(&prefix()))?;
    let panel = base
        .panel_projection(&canonical)
        .map_err(|error| error.with_prefix(&prefix()))?;
    let (source, side) = match axis_ref {
        AxisRef::X | AxisRef::Y => {
            let side = usize::from(matches!(axis_ref, AxisRef::Y));
            let source = panel.metadata.primary_axis(side).ok_or_else(|| {
                fail("source panel has no declared primary axis on this side or is not a single-panel Cartesian coordinate Plot")
            })?;
            (source, side)
        }
        AxisRef::Secondary { side, index } => {
            let source = panel.metadata.secondary_axis(axis_ref).ok_or_else(|| {
                fail(&format!(
                    "secondary axis {}[{}] does not exist on the source Plot or is not projectable from this frozen panel",
                    side.as_str(),
                    index
                ))
            })?;
            (&source.axis, usize::from(!side.is_horizontal()))
        }
        AxisRef::Floating(_) => return Err(fail("floating axes are not yet supported")),
    };
    if axis.minor_only && source.minor_format.is_none() {
        return Err(fail(
            "Ticks::minor requires enabled minor ticks on a numeric source axis",
        ));
    }
    let ticks = if picking && source.visible {
        use crate::elements::drawn::PanelAxisKind;
        let selected = panel.resolve_axis(side, Some(axis_ref))?;
        match selected.kind {
            PanelAxisKind::Numeric => Some(BorrowedAxisSource::default()),
            PanelAxisKind::Categorical => {
                // Only an aligned supplier retains one original key per tick.
                // Labels and display coordinates are not scientific identities.
                let aligned = selected
                    .categories
                    .filter(|s| s.positions.len() == source.axis.ticks.len());
                aligned
                    .map(|s| {
                        let keys = crate::data::source::collect_source(
                            s.positions.iter().map(|(key, _)| Ok(key.clone())),
                        )?;
                        Ok::<_, Error>(BorrowedAxisSource {
                            category_keys: Some(keys),
                            ..BorrowedAxisSource::default()
                        })
                    })
                    .transpose()?
            }
            PanelAxisKind::Temporal(_) | PanelAxisKind::Unprojected => None,
        }
    } else {
        None
    };
    Ok(FrozenSupplier {
        axis: source,
        ticks,
    })
}

fn prepare_borrowed_standalone_axis(
    axis: &AxisSource,
    supplier: &FrozenSupplier<'_>,
    constraint: Option<RootRequest>,
    parent_theme: Option<&Theme>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<crate::composition::FixedSource> {
    let source = supplier.axis;
    if !axis.visible {
        return Ok(crate::composition::FixedSource::Empty);
    }
    let bounds = bounds(constraint)?;
    let vertical = !axis.side.is_horizontal();
    let request = kernel_request(bounds, vertical);
    let categories: Vec<crate::layout::DisplayTick> = Vec::new();
    let cell = ComponentAddress::root();
    let address = axis.address(&cell)?;
    let owner = standalone_owner();
    let scope = FitScope::new(&address, 0);

    let (frozen, collector, _): (FrozenRoot<TextReplayPlan>, _, _) = plan_root_with_options(
        request,
        false,
        picks.is_some(),
        |stage| {
            let base = StandaloneBase::resolve(parent_theme)?;
            let operation = stage.operation();
            let mut requirements = Vec::new();
            let census_theme = TextRequestContext::new(&base.theme, &base.text);
            axis.census_frozen_borrowed(&cell, &census_theme, source, &mut requirements, stage)?;
            base.prepare_fonts(
                requirements,
                stage,
                "prepared borrowed standalone axis text census",
            )?;
            let StandaloneBase {
                theme: resolved,
                text,
            } = base;
            let text_theme = TextRequestContext::new(&resolved, &text);
            let intrinsic = axis.frozen_borrowed_intrinsics(&text_theme, source, request)?;
            let fixed_span = if matches!(request, RootRequest::Natural) {
                axis.fixed_borrowed_parallel_span(&text_theme, source, &scope)?
            } else {
                None
            };
            Ok(PreparedAxis {
                theme: resolved,
                text,
                operation,
                intrinsic,
                fixed_span,
                categories,
                address: address.clone(),
                owner: owner.clone(),
            })
        },
        |prepared, assigned, round| {
            round.begin_owner(&prepared.address)?;
            measure_borrowed_axis(axis, supplier, prepared, assigned, bounds, vertical, round)
        },
        |prepared, assigned, plan, stage| {
            capture_axis(prepared, assigned, &plan, stage, supplier.ticks.is_some())
        },
    )?;
    standalone::validate_replay(
        &frozen,
        "prepared borrowed standalone axis scene Null replay",
    )?;
    let picks = picks.zip(collector).map(|(target, collector)| {
        *target = collector;
        target
    });
    standalone::finish_output(
        &frozen,
        "prepared borrowed standalone axis scene replay",
        picks,
    )
    .map(crate::composition::FixedSource::frozen)
}

pub(crate) fn prepare_standalone_axis(
    axis: &AxisSource,
    constraint: Option<RootRequest>,
    parent_theme: Option<&Theme>,
    base: Option<&dyn PlacementBase>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<crate::composition::FixedSource> {
    if let Some(reference) = axis.borrowed_ref() {
        let resolved = resolve_frozen_axis(
            axis,
            &reference.path,
            &reference.axis,
            base,
            picks.is_some(),
        )?;
        if !resolved.axis.visible {
            return Ok(crate::composition::FixedSource::Empty);
        }
        return prepare_borrowed_standalone_axis(axis, &resolved, constraint, parent_theme, picks);
    }
    if !axis.visible {
        return Ok(crate::composition::FixedSource::Empty);
    }
    let bounds = bounds(constraint)?;
    let vertical = !axis.side.is_horizontal();
    let request = kernel_request(bounds, vertical);
    let categories = axis.category_ticks(None)?;
    let cell = ComponentAddress::root();
    let address = axis.address(&cell)?;
    let owner = standalone_owner();
    let scope = FitScope::new(&address, 0);

    let (frozen, collector, _): (FrozenRoot<TextReplayPlan>, _, _) = plan_root_with_options(
        request,
        false,
        picks.is_some(),
        |stage| {
            let base = StandaloneBase::resolve(parent_theme)?;
            let operation = stage.operation();
            let mut requirements = Vec::new();
            let census_theme = TextRequestContext::new(&base.theme, &base.text);
            axis.census(&cell, &census_theme, &categories, &mut requirements, stage)?;
            base.prepare_fonts(requirements, stage, "prepared standalone axis text census")?;
            let StandaloneBase {
                theme: resolved,
                text,
            } = base;
            let text_theme = TextRequestContext::new(&resolved, &text);
            let intrinsic =
                axis.intrinsics_for_owner(&text_theme, &categories, request, &operation, &owner)?;
            let binding = NumericBinding {
                operation: &operation,
                owner: &owner,
                plot_id: None,
            };
            let fixed_span = if matches!(request, RootRequest::Natural) {
                axis.fixed_parallel_span(
                    &text_theme,
                    &categories,
                    intrinsic.range,
                    binding,
                    &scope,
                )?
                .map(|span| span.spine)
            } else {
                None
            };
            Ok(PreparedAxis {
                theme: resolved,
                text,
                operation,
                intrinsic,
                fixed_span,
                categories,
                address: address.clone(),
                owner: owner.clone(),
            })
        },
        |prepared, assigned, round| {
            round.begin_owner(&prepared.address)?;
            measure_axis(axis, prepared, assigned, bounds, vertical, round)
        },
        |prepared, assigned, plan, stage| capture_axis(prepared, assigned, &plan, stage, true),
    )?;
    standalone::validate_replay(&frozen, "prepared standalone axis scene Null replay")?;
    let picks = picks.zip(collector).map(|(target, collector)| {
        *target = collector;
        target
    });
    standalone::finish_output(&frozen, "prepared standalone axis scene replay", picks)
        .map(crate::composition::FixedSource::frozen)
}

fn capture_axis(
    prepared: &PreparedAxis,
    assigned: RootSize,
    plan: &AxisPanelPlan,
    stage: &mut crate::layout::kernel::FinalStage<'_>,
    typed_ticks: bool,
) -> Result<TextReplayPlan> {
    let picking = prepared
        .operation
        .pick_collector
        .as_deref()
        .filter(|_| typed_ticks);
    let root = PanelPath::root();
    standalone::capture_standalone(
        assigned,
        &prepared.text,
        stage,
        |root, (_, height)| axis_node(assigned, root, height, plan),
        |backend| {
            with_paint(backend, &root, PaintRole::Axes, None, |backend| {
                plan.draw_panel(backend, &root, picking)
            })
        },
    )
}
