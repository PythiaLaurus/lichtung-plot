//! Direct placement of standalone independent `Axis` and `Ticks` declarations.
//!
//! Uses the same axis admission, text census, intrinsic measurement, tick
//! planning, label cells and drawing as Canvas-owned independent axes through
//! the native root kernel feedback, capture and font-sealing lifecycle.

use crate::coordinates::{AxisSide, AxisSource};
use crate::layout::canvas::MINIMUM_PANEL_SPAN;
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::kernel::{plan_root_with_options, root_dimension, FeedbackRound};
use crate::layout::panel::AxisPanelPlan;
use crate::layout::{
    AddressRole, ComponentAddress, FrozenRoot, InkExtent, LayoutNode, LayoutReport, LayoutRole,
    MeasuredLayout, PaintRole, PanelPath, PixelRect, Rect, RectRef, RootRequest, RootSize,
};
use crate::numeric::context::OwnerInfo;
use crate::numeric::source::NumericBinding;
use crate::orchestrator::{capture_calls, validate_text_replay_plan, TextReplayPlan};
use crate::render::backend::with_paint;
use crate::scene::RenderedScene;
use crate::text::target::LayoutTexts;
use crate::text::{TextRequestContext, TextService};
use crate::theme::{ResolvedTheme, Theme};
use crate::Color;
use crate::{Error, Output, Result};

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
        scope: None,
        alpha_guide: None,
        matrix_variable: None,
    }
}

fn axis_address(side: AxisSide) -> Result<ComponentAddress> {
    let role = match side {
        AxisSide::Bottom => AddressRole::AxisBottom,
        AxisSide::Top => AddressRole::AxisTop,
        AxisSide::Left => AddressRole::AxisLeft,
        AxisSide::Right => AddressRole::AxisRight,
    };
    ComponentAddress::root().child(role, 0)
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
    let measured = axis
        .measure_standalone(
            panel,
            prepared.intrinsic.range,
            &prepared.categories,
            &theme,
            binding,
            &owner_path,
            &scope,
        )
        .map_err(PlanError::into_error)?;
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
    let size = cell_size(vertical, assigned, bounds, prepared, bands, &scope)?;
    Ok(MeasuredLayout::new(size, plan))
}

fn layout_report(assigned: RootSize, plan: &AxisPanelPlan) -> Result<LayoutReport> {
    let (width, height) = assigned.dimensions()?;
    let (_, layout_height) = assigned.layout_dimensions()?;
    let viewport = Rect::new(0., 0., width, height)?;
    let root = PanelPath::root();
    let mut root_node = LayoutNode::new(
        root.clone(),
        LayoutRole::Viewport,
        viewport,
        Some(RectRef::viewport()),
    );
    let mut axis_node = LayoutNode::new(
        root.clone(),
        LayoutRole::AxisPanel,
        viewport,
        Some(RectRef::panel(root.clone())),
    );
    let mut spine = LayoutNode::new(
        root.clone(),
        LayoutRole::AxisSpine,
        Rect::from_panel(plan.spine(), layout_height)?,
        Some(RectRef::decoration(&root, LayoutRole::AxisSpine, 0)),
    );
    spine.ink = plan
        .spine_ink()
        .map(|ink| Rect::from_panel(ink, layout_height))
        .transpose()?
        .map_or(InkExtent::Empty, InkExtent::Bounds);
    axis_node.children.push(spine);
    root_node.children.push(axis_node);
    Ok(LayoutReport::new(
        viewport,
        root_node,
        Vec::new(),
        [0.; 4],
        Color::TRANSPARENT,
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "one standalone axis lifecycle keeps census, root feedback, native capture and scene publication together"
)]
pub(crate) fn prepare_standalone_axis(
    axis: &AxisSource,
    constraint: Option<RootRequest>,
    parent_theme: Option<&Theme>,
) -> Result<crate::composition::FixedSource> {
    if axis.is_borrowed() {
        return Err(Error::Data(
            "borrowed Axis/Ticks placement requires a Canvas supplier and is not yet supported"
                .into(),
        ));
    }
    if !axis.visible {
        return Ok(crate::composition::FixedSource::Empty);
    }
    let bounds = bounds(constraint)?;
    let vertical = !axis.side.is_horizontal();
    let request = kernel_request(bounds, vertical);
    let categories = axis.category_ticks(None)?;
    let address = axis_address(axis.side)?;
    let owner = standalone_owner();
    let scope = FitScope::new(&address, 0);
    let theme_source = parent_theme.cloned().unwrap_or_else(Theme::publication);

    let (frozen, _, _): (FrozenRoot<TextReplayPlan>, _, _) = plan_root_with_options(
        request,
        false,
        false,
        |stage| {
            let resolved = theme_source.resolve()?;
            let text = TextService::default();
            let operation = stage.operation();
            let mut requirements = Vec::new();
            let cell = ComponentAddress::root();
            let census_theme = TextRequestContext::new(&resolved, &text);
            axis.census(&cell, &census_theme, &categories, &mut requirements, stage)?;
            text.prepare_font_environment_from_requirements(
                requirements,
                stage,
                "prepared standalone axis text census",
            )?;
            let text_theme = TextRequestContext::new(&resolved, &text);
            let intrinsic =
                axis.intrinsics_for_owner(&text_theme, &categories, request, &operation, &owner)?;
            let binding = NumericBinding {
                operation: &operation,
                owner: &owner,
                plot_id: None,
            };
            let fixed_span = axis.fixed_parallel_span(
                &text_theme,
                &categories,
                intrinsic.range,
                binding,
                &scope,
            )?;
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
        |prepared, assigned, plan, stage| {
            let report = layout_report(assigned, &plan)?;
            let verifier = crate::font::canonical::SealedTextVerifier::new(
                prepared.text.prepared_font_environment()?,
            );
            capture_calls(
                assigned,
                &verifier,
                stage,
                Some((report, LayoutTexts::default())),
                |backend| {
                    with_paint(
                        backend,
                        &PanelPath::root(),
                        PaintRole::Axes,
                        None,
                        |backend| plan.draw(backend),
                    )
                },
            )
        },
    )?;
    let size = frozen.size();
    let plan = frozen.plan();
    let (width, height) = size.layout_dimensions()?;
    validate_text_replay_plan(
        width,
        height,
        plan,
        "prepared standalone axis scene Null replay",
    )?;
    let mut backend = plan.take_svg_backend()?;
    plan.replay(
        width,
        height,
        &mut backend,
        "prepared standalone axis scene replay",
    )?;
    let report = plan.layout_report.clone().ok_or_else(|| {
        Error::Render("prepared standalone axis scene lost its layout report".into())
    })?;
    let scene = RenderedScene::new(size, backend.into_output())?
        .with_layout_texts(plan.layout_texts.clone())
        .with_layout_report(report);
    Ok(crate::composition::FixedSource::frozen(Output::new(scene)))
}
