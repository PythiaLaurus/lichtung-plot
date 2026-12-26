//! Facet grid, marks, decorations, strips, and shared-label rendering.

use crate::coordinates::AxisRef;
use crate::text::target::{AxisText, LayoutTextSlot};
use crate::Error;

use crate::builder::PlotDescription;
use crate::layout::FacetCell;
use crate::layout::{PaintRole, PhysicalTextAlignment, PixelRect};
use crate::render::backend::{with_paint, Backend, PlacedText, Point2D, TextAnchor};
use crate::spec::PlotKind;

pub(super) fn observe_arranged_chrome(
    plan: &super::OwnedFacetPlan,

    round: &mut crate::layout::kernel::FeedbackRound,
) -> Result<(), Error> {
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    for child in &plan.children {
        round.observe_box(child.cell)?;
        for strip in &child.strips {
            geometry.text(strip.text.placement, &strip.text.plan, None)?;
        }
    }
    for cell in &plan.empty {
        crate::operation::check()?;
        cell.observe(round, &mut geometry)?;
    }
    for text in plan
        .shared_titles
        .iter()
        .filter_map(|title| title.placed.as_ref())
    {
        geometry.text(text.placement, &text.plan, None)?;
    }
    for (_, legend) in plan.parent_guide.iter().chain(
        plan.children
            .iter()
            .filter_map(|child| child.legend.as_ref()),
    ) {
        legend.geometry(&mut geometry)?;
    }
    geometry.observe_feedback(round)
}

pub(super) fn render_scene(
    source: &PlotDescription,
    kind: PlotKind,
    plan: &super::OwnedFacetPlan,
    canvas_layout: &crate::layout::RootFramePlan,
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    use crate::decorations::apply;
    let root = &plan.owner;
    let children = &plan.children;
    let parent_guide = plan.parent_guide.as_ref();
    let shared_axis_text = &plan.shared_titles;
    for child in children {
        apply::panel_surface(&child.plot, backend)?;
    }
    for cell in &plan.empty {
        crate::operation::check()?;
        cell.paint_surface(backend)?;
    }
    for child in children {
        let panel_plan = &child.plot;
        apply::apply_grid_with_extra(
            &panel_plan.layers.as_ref().expect("facet plot layers").grid,
            panel_plan,
            child.borrowed.grid.as_ref(),
            backend,
        )?;
    }

    for (index, child) in children.iter().enumerate() {
        let panel_plan = &child.plot;
        crate::layout::interior::InteriorRoute::classify(kind).validate(source)?;
        apply::draw_body(panel_plan, source, backend)?;
        apply::apply_axes(
            &panel_plan.layers.as_ref().expect("facet plot layers").axes,
            panel_plan,
            Default::default(),
            backend,
        )?;
        let mut borrowed = child.borrowed.rails.iter();
        for rail in &panel_plan.rails {
            rail.panel(&mut borrowed)?
                .paint(backend, &rail.owner, plan.picking.as_deref())?;
        }
        let legend = if index == 0 {
            parent_guide.or(child.legend.as_ref())
        } else {
            child.legend.as_ref()
        };
        if let Some((layer, legend)) = legend {
            let (owner, role) = if index == 0 && parent_guide.is_some() {
                (root, PaintRole::SharedLegend)
            } else {
                (&panel_plan.panel_path, PaintRole::Legend)
            };
            with_paint(backend, owner, role, None, |backend| {
                crate::render::backend::with_layer(backend, layer, |backend| legend.draw(backend))
            })?;
        }
        with_paint(
            backend,
            &panel_plan.panel_path,
            PaintRole::FacetStrip,
            None,
            |backend| draw_facet_strip(&child.strip_layer, &child.strips, backend),
        )?;
    }
    for cell in &plan.empty {
        crate::operation::check()?;
        cell.paint(backend)?;
    }
    with_paint(backend, root, PaintRole::SharedAxes, None, |backend| {
        draw_shared_facet_axis_labels(shared_axis_text, backend)
    })?;
    with_paint(backend, root, PaintRole::RootProse, None, |backend| {
        canvas_layout.root_text.draw(source.prose(), backend)
    })
}

impl super::MeasuredCell {
    pub(crate) fn observe(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> crate::Result<()> {
        round.observe_box(self.rect)?;
        if let Some(annotations) = &self.annotations {
            geometry.append(&annotations.geometry)?;
        }
        for strip in &self.strips {
            geometry.text(strip.text.placement, &strip.text.plan, None)?;
        }
        Ok(())
    }

    pub(crate) fn paint_surface(&self, backend: &mut dyn Backend) -> crate::Result<()> {
        with_paint(
            backend,
            &self.path,
            PaintRole::PanelSurface,
            None,
            |backend| {
                backend.draw_surface(
                    self.rect,
                    self.surface,
                    crate::render::backend::SurfaceRole::PlotPanel,
                )
            },
        )
    }

    pub(crate) fn paint(&self, backend: &mut dyn Backend) -> crate::Result<()> {
        if let Some(annotations) = &self.annotations {
            with_paint(
                backend,
                &self.path,
                PaintRole::Annotation,
                None,
                |backend| annotations.draw_after(backend),
            )?;
        }
        with_paint(
            backend,
            &self.path,
            PaintRole::FacetStrip,
            None,
            |backend| draw_facet_strip(&self.layer, &self.strips, backend),
        )
    }
}

pub(crate) struct FacetStripText {
    pub(crate) text: PlacedText,
    pub(crate) bounds: PixelRect,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small facet-line indexes are projected into backend coordinates"
)]
pub(super) fn plan_facet_strip(
    plot: &PlotDescription,
    cell: &FacetCell,
    owner: &crate::layout::ComponentAddress,
    panel: PixelRect,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Vec<FacetStripText>, crate::layout::fit::PlanError> {
    theme.text.prepared_font_environment()?;
    let spacing = theme.facet_strip_lengths()?;
    let plans = strip_plans(
        plot,
        cell,
        theme,
        panel.width(),
        &crate::layout::fit::FitScope::new(owner, 0)
            .child(crate::layout::AddressRole::FacetHeader, 0)?,
    )?;
    let left = spacing.padding.left.after_pixels(panel.x0)?;
    let right = spacing.padding.right.before_pixels(panel.x1)?;
    let mut top = spacing
        .content_clearance
        .add_length(&spacing.padding.bottom)
        .add_pixels(plans.iter().map(|plan| plan.occupied_size().1).sum())?;
    let mut placed = Vec::new();
    crate::data::source::reserve_source(&mut placed, plans.len())?;
    for plan in plans {
        let first = plan.first_baseline_quanta.unwrap_or(0);
        let first_y = top
            .subtract(&crate::theme::spacing::ExactLength::pixels(
                first as f64 / 1024.0,
            )?)
            .ok_or_else(|| {
                Error::Render("facet strip baseline exceeds its complete extent".into())
            })?
            .after_pixels(panel.y1)?;
        let placement = crate::render::backend::PlannedTextPlacement::baseline(
            Point2D::new(f64::midpoint(left, right), first_y),
            TextAnchor::Middle,
            0.0,
        );
        let region = PixelRect::new(
            left,
            right,
            top.after_pixels(panel.y1)? - plan.occupied_size().1,
            top.after_pixels(panel.y1)?,
        );
        let placement = crate::layout::text::placement::resolve(placement, &plan, Some(region))?;
        top = top
            .subtract(&crate::theme::spacing::ExactLength::pixels(
                plan.occupied_size().1,
            )?)
            .ok_or_else(|| Error::Render("facet strip sequence underflow".into()))?;
        let plan = crate::layout::text::placement::contain(
            plan,
            placement,
            region,
            &crate::layout::fit::ROOT_SCOPE,
        )?;
        placed.push(FacetStripText {
            text: PlacedText { plan, placement },
            bounds: region,
        });
    }
    Ok(placed)
}

fn draw_facet_strip(
    layer: &str,
    text: &[FacetStripText],
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    crate::render::backend::with_layer(backend, layer, |backend| {
        for (index, strip) in text.iter().enumerate() {
            backend.draw_layout_text(
                LayoutTextSlot::Decoration(crate::layout::LayoutRole::FacetStrip, index),
                strip.text.placement,
                &strip.text.plan,
            )?;
        }
        Ok(())
    })
}

pub(super) struct SharedTitle {
    axis: AxisRef,
    placed: Option<PlacedText>,
    size: f64,
}

pub(super) fn plan_shared_facet_axis_labels(
    owner: &crate::layout::ComponentAddress,
    horizontal_label: Option<&crate::Text>,
    vertical_label: Option<&crate::Text>,
    grid: PixelRect,
    axis_origin: (f64, f64),
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Vec<SharedTitle>, crate::layout::fit::PlanError> {
    let mut plans = Vec::new();

    crate::render::backend::reserve_text_records(
        &mut plans,
        usize::from(horizontal_label.is_some()) + usize::from(vertical_label.is_some()),
    )?;
    for (source, side, axis) in [
        (
            horizontal_label,
            crate::layout::AxisSide::Bottom,
            AxisRef::X,
        ),
        (vertical_label, crate::layout::AxisSide::Left, AxisRef::Y),
    ] {
        if let Some(source) = source {
            let placed =
                super::planning::shared_title(owner, source, side, theme, grid, axis_origin)?.1;
            plans.push(SharedTitle {
                axis,
                placed,
                size: source
                    .appearance(&theme.typography.axes.axis_title)
                    .theme
                    .get_font_size(),
            });
        }
    }
    Ok(plans)
}

fn draw_shared_facet_axis_labels(
    plans: &[SharedTitle],
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    for title in plans.iter().filter(|title| title.placed.is_none()) {
        backend.hidden_layout_text(
            LayoutTextSlot::Axis(title.axis.clone(), AxisText::Title),
            title.size,
        )?;
    }
    if plans.iter().all(|title| title.placed.is_none()) {
        return Ok(());
    }
    crate::render::backend::with_layer(backend, "facet-shared-axis-labels", |backend| {
        for title in plans {
            if let Some(text) = &title.placed {
                backend.draw_layout_text(
                    LayoutTextSlot::Axis(title.axis.clone(), AxisText::Title),
                    text.placement,
                    &text.plan,
                )?;
            }
        }
        Ok(())
    })
}

pub(super) fn facet_label(plot: &PlotDescription, cell: &FacetCell) -> Result<String, Error> {
    let mut label = String::new();
    for (index, (_, values, raw_level)) in super::data::fields(plot, cell).iter().enumerate() {
        let variable = plot.resolve_label(values.name())?;
        let level = plot.resolve_label(raw_level)?;
        let length = variable
            .len()
            .checked_add(level.len())
            .and_then(|length| length.checked_add(6))
            .ok_or_else(|| Error::Render("facet header length overflow".into()))?;
        crate::data::source::reserve_source_string(&mut label, length)?;
        if index != 0 {
            label.push_str(" | ");
        }
        label.push_str(&variable);
        label.push_str(" = ");
        label.push_str(&level);
    }
    Ok(label)
}

pub(super) fn strip_sources(
    plot: &PlotDescription,
    cell: &FacetCell,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Vec<crate::Text>, Error> {
    if theme.text_layouts.facet.iter().all(Option::is_none) {
        return Ok(vec![facet_label(plot, cell)?.into()]);
    }
    crate::data::source::collect_source(
        super::data::fields(plot, cell).into_iter().enumerate().map(
            |(index, (_, values, raw_level))| {
                let role = if cell.dimensions() == 1 { 1 } else { index };
                let variable = plot.resolve_label(values.name())?;
                let level = plot.resolve_label(raw_level)?;
                let length = variable
                    .len()
                    .checked_add(level.len())
                    .and_then(|length| length.checked_add(3))
                    .ok_or_else(|| Error::Render("facet text source length overflow".into()))?;
                let mut source = String::new();
                crate::data::source::reserve_source_string(&mut source, length)?;
                source.push_str(&variable);
                source.push_str(" = ");
                source.push_str(&level);
                let source = crate::Text::from(source);
                Ok(if let Some(layout) = &theme.text_layouts.facet[role] {
                    source.layout(layout.clone())
                } else {
                    source
                })
            },
        ),
    )
}

pub(super) fn strip_plans(
    plot: &PlotDescription,
    cell: &FacetCell,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    scope: &crate::layout::fit::FitScope,
) -> Result<Vec<crate::layout::ResolvedTextPlan>, crate::layout::fit::PlanError> {
    let width = crate::theme::composition::capacity(
        width,
        &theme.facet_strip_lengths()?.padding.horizontal(),
    )?;
    crate::layout::fit::collect(
        "facet strip roles",
        strip_sources(plot, cell, theme)?.iter().map(|source| {
            crate::layout::fit::measured(crate::layout::fit::single_text(
                theme,
                source.as_str(),
                source.appearance(&theme.typography.composition.facet_header),
                width,
                PhysicalTextAlignment::Center,
                "facet strip",
                scope,
            ))
        }),
    )
}

pub(super) fn strip_widths(
    plot: &PlotDescription,
    cell: &FacetCell,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    strip_sources(plot, cell, theme)?.iter().try_fold(
        (0.0_f64, 0.0_f64),
        |(hard, preferred), text| {
            let widths = crate::layout::fit::intrinsic_widths(
                theme,
                text.as_str(),
                text.appearance(&theme.typography.composition.facet_header),
                "facet strip",
            )?;
            Ok((hard.max(widths.0), preferred.max(widths.1)))
        },
    )
}

pub(super) fn strip_requirement(
    measured: &crate::spec::PlotRenderResult,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    cell: &FacetCell,
    theme: &crate::text::TextRequestContext<'_, '_>,
    panel: PixelRect,
    scope: &crate::layout::fit::FitScope,
) -> Result<crate::layout::canvas::EdgeSpaceRequirements, crate::layout::fit::PlanError> {
    let plot = registered.source;
    // Self-managed panels include their axis labels in the measured body.
    // The outer facet strip still owns space above every such panel.
    let mut requirement = match &measured.axes {
        Some(axes)
            if registered.policy.gutter_owner
                != crate::orchestrator::registration::GutterOwner::LocalPanel =>
        {
            crate::layout::canvas::EdgeSpaceRequirements::measure_header(axes, theme)?
        }
        None if measured.decoration_mode != crate::spec::DecorationMode::SelfManaged => {
            return Err(Error::Render("facet panel is missing its measured axes".into()).into())
        }
        _ => crate::layout::canvas::EdgeSpaceRequirements::default(),
    };
    requirement.top = requirement
        .top
        .max(strip_height(plot, cell, theme, panel.width(), scope)?);
    Ok(requirement)
}

pub(super) fn strip_height(
    plot: &PlotDescription,
    cell: &FacetCell,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    scope: &crate::layout::fit::FitScope,
) -> Result<f64, crate::layout::fit::PlanError> {
    let plans = strip_plans(plot, cell, theme, width, scope)?;
    let height = plans.iter().map(|plan| plan.occupied_size().1).sum();
    let spacing = theme.facet_strip_lengths()?;
    Ok(crate::theme::composition::hard(
        &spacing
            .content_clearance
            .add_length(&spacing.padding.vertical())
            .add_pixels(height)?,
    )?)
}
