use super::*;
use crate::layout::{
    GridGap, Insets, LayoutNode, LayoutRect, LayoutRole, PanelPath, RectRef, ReservedSlot,
    TextPanel,
};
use crate::style::Stroke;
use crate::{Color, Element, NumericValues, Plot, TextTarget, Theme};

fn scatter() -> Plot<crate::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0.0, 1.0, 2.0]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

fn nested_child() -> crate::Result<Canvas> {
    let geometry =
        Element::segment(0., 0., 20., 0.)?.stroke(Stroke::new(Color::rgb(220, 30, 30), 2.)?);
    Ok(Canvas::grid(2, 3)?
        .panel_span(0, 0, 1, 3, scatter())?
        .name_panel(0, 0, "plot")?
        .panel(1, 0, TextPanel::new("Note", "Nested body")?)?
        .name_panel(1, 0, "note")?
        .panel(1, 1, geometry)?
        .name_panel(1, 1, "mark")?
        .reserve(1, 2, ReservedSlot::at_least(40.0, 20.0)?)?
        .panel_at(
            scatter(),
            ("over", LayoutRect::fraction(0.2, 0.2, 0.5, 0.5)?),
        )?
        .title("Child"))
}

fn find_node<'a>(node: &'a LayoutNode, owner: &PanelPath) -> Option<&'a LayoutNode> {
    if node.owner() == owner {
        return Some(node);
    }
    node.children()
        .iter()
        .find_map(|child| find_node(child, owner))
}

#[test]
fn nested_canvas_keeps_full_prefixes_and_parent_coordinates() -> crate::Result<()> {
    let parent = Canvas::grid(1, 1)?
        .subgrid(0, 0, nested_child()?)?
        .name_panel(0, 0, "outer")?
        .size(640, 480);
    let pick = parent.render_for_picking()?;
    let report = pick.output().layout_report()?;
    let out = pick.output();
    let outer = PanelPath::from("outer");
    assert_eq!(
        report.rect(&RectRef::panel("outer"))?,
        report.rect(&RectRef::panel((0, 0)))?
    );
    let plot = outer.clone().panel_named("plot");
    let panel = report.rect(&RectRef::panel(&plot))?;
    let area = report.rect(&RectRef::plot_area(&plot))?;
    assert!(panel.left() > 16.0 && panel.top() > 12.0);
    assert!(area.left() >= panel.left() && area.top() >= panel.top());
    assert!(area.left() + area.width() <= panel.left() + panel.width() + 1e-6);
    assert!(area.top() + area.height() <= panel.top() + panel.height() + 1e-6);

    let canonical_outer = PanelPath::root().panel(0, 0);
    let covered = outer.clone().panel(0, 1);
    assert!(report.rect(&RectRef::panel(&covered)).is_err());
    let reserved_path = canonical_outer.clone().panel(1, 2);
    let reserved = find_node(&report.nodes()[0], &reserved_path).expect("nested reserved slot");
    assert_eq!(reserved.role(), LayoutRole::ReservedSlot);
    let expected_ref = RectRef::slot(1, 2).slot_owner(&canonical_outer)?;
    assert_eq!(reserved.rect_ref(), Some(&expected_ref));
    assert_eq!(report.rect(&expected_ref)?, reserved.allocated());
    assert_eq!(
        report.rect(&RectRef::slot(1, 2).slot_owner(&outer)?)?,
        reserved.allocated()
    );
    assert!(report
        .rect(&RectRef::panel(outer.clone().panel(1, 2)))
        .is_err());
    assert!(find_node(&report.nodes()[0], &canonical_outer.panel(1, 1)).is_some());

    let over_alias = outer.clone().panel_named("over");
    let canonical_over = PanelPath::root().panel(0, 0).free_panel(0);
    assert_eq!(
        report.rect(&RectRef::panel(&over_alias))?,
        report.rect(&RectRef::panel(&canonical_over))?
    );
    let body = out.text_metrics_in(
        &outer.clone().panel_named("note"),
        TextTarget::text_panel_body(),
    )?;
    assert!(body.page_ink_bounds().is_some());
    assert!(out
        .text_metrics_in(&plot, TextTarget::tick_label(AxisRef::X, 0))?
        .page_ink_bounds()
        .is_some());

    let point = pick.project_in(&plot, (1.0, 0.5))?.expect("projected");
    assert!(matches!(
        pick.unproject_in(&plot, point)?,
        crate::coordinates::Inverse2D::Unique(_)
    ));
    assert!(point.0 >= panel.left() && point.0 <= panel.left() + panel.width());
    assert!(point.1 >= panel.top() && point.1 <= panel.top() + panel.height());
    let child_plot = PanelPath::root().panel(0, 0).panel(0, 0);
    let hits = pick.hit_test_with_radius(point, 12.0)?;
    assert!(hits.iter().any(|hit| hit.panel() == &child_plot));
    Ok(())
}

#[test]
fn nested_canvas_measures_in_parent_content_box_and_fraction() -> crate::Result<()> {
    let child = Canvas::grid(1, 1)?.panel(0, 0, scatter())?.size(800, 600);
    let parent = Canvas::grid(1, 1)?.subgrid(0, 0, child)?;
    let natural = parent.render()?;
    assert!(natural.width() < 800.0 && natural.height() < 600.0);

    let text_panel = TextPanel::new(
        "Note",
        "Wrapping text that reflows when the nested canvas receives a narrow parent cell width and therefore consumes more vertical rows than it does at a wide width.",
    )?;
    let wrapped = Canvas::grid(1, 1)?.panel(0, 0, text_panel)?;
    let narrow = Canvas::grid(1, 1)?
        .subgrid(0, 0, wrapped.clone())?
        .width(320)
        .render()?;
    let wide = Canvas::grid(1, 1)?
        .subgrid(0, 0, wrapped)?
        .width(760)
        .render()?;
    assert!(narrow.height() > wide.height());

    let base = Theme::publication();
    let composition = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(composition).build()?;
    let free_child = Canvas::free()
        .theme(theme.clone())
        .panel_at(scatter(), LayoutRect::fraction(0.0, 0.0, 1.0, 1.0)?)?;
    let child_natural = free_child.render()?;
    let fraction_parent = Canvas::free()
        .theme(theme)
        .panel_at(free_child, LayoutRect::fraction(0.0, 0.0, 0.3, 1.0)?)?;
    let fraction = fraction_parent.render()?;
    assert!((fraction.width() - child_natural.width() / 0.3).abs() <= 16.0);
    Ok(())
}

#[test]
fn nested_canvas_prepares_each_registered_plot_once() -> crate::Result<()> {
    let child = Canvas::grid(1, 1)?.panel(0, 0, scatter())?;
    let parent = Canvas::grid(1, 1)?.subgrid(0, 0, child)?.size(400, 300);
    let before = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    parent.preflight()?;
    let after = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    assert_eq!(after - before, 1);
    Ok(())
}

fn solid_svg(color: &str) -> crate::composition::ImageAsset {
    crate::composition::ImageAsset::from_svg_bytes(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24'><rect width='24' height='24' fill='{color}'/></svg>"
        )
        .as_bytes(),
    )
    .unwrap()
}

fn assert_non_slot_targets_reject_slot_owner(
    badge: &crate::composition::ImageAsset,
) -> crate::Result<()> {
    use crate::composition::Placement;
    use crate::layout::{BoxTarget, PlacePoint};

    assert!(RectRef::viewport().slot_owner("results").is_err());
    assert!(RectRef::panel("results").slot_owner("results").is_err());
    assert!(RectRef::plot_area("results").slot_owner("results").is_err());
    assert!(Placement::at(badge, (10., 10.))?
        .slot_owner("results")
        .is_err());
    assert!(Placement::boxed(badge, RectRef::viewport())?
        .slot_owner("results")
        .is_err());
    assert!(Placement::boxed(badge, RectRef::panel("results"))?
        .slot_owner("results")
        .is_err());
    assert!(Placement::boxed(badge, (0., 0., 20., 20.))?
        .slot_owner("results")
        .is_err());
    assert!(Placement::boxed(
        badge,
        BoxTarget::corners(PlacePoint::xy(0., 0.)?, PlacePoint::xy(20., 20.)?),
    )?
    .slot_owner("results")
    .is_err());
    Ok(())
}

fn build_nested_slot_fixture(
    fmt_calls: &std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> crate::Result<(Canvas, Canvas)> {
    use crate::recipe::{CanvasRecipeScope, RecipeFigure};
    use std::sync::{atomic::Ordering, Arc};

    let fmt_counter = Arc::clone(fmt_calls);
    let tracked_plot =
        scatter().x_tick_format(crate::NumericFormat::default().value_function(move |ctx| {
            fmt_counter.fetch_add(1, Ordering::Relaxed);
            ctx.format_builtin()
        }));
    let child_surface = Color::rgb(235, 244, 252);
    let child_theme = Theme::publication()
        .customize()
        .surfaces(crate::theme::SurfaceTheme::new(
            child_surface,
            child_surface,
        )?)
        .build()?;
    let results_grid = Canvas::grid(2, 2)?
        .theme(child_theme)
        .panel(0, 0, tracked_plot)?
        .name_panel(0, 0, "main")?
        .reserve(0, 1, ReservedSlot::at_least(120., 160.)?.span(2, 1)?)?;
    let template_recipe = Canvas::grid(1, 1)?
        .panel(0, 0, scatter())?
        .get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(vacant_grid) = template_recipe.build()? else {
        panic!("expected Canvas template");
    };
    let left_branch = Canvas::grid(1, 1)?
        .subgrid(0, 0, results_grid.clone())?
        .name_panel(0, 0, "results")?;
    let right_branch = Canvas::grid(1, 2)?
        .subgrid(0, 0, results_grid.clone())?
        .name_panel(0, 0, "results")?
        .subgrid(0, 1, vacant_grid)?
        .name_panel(0, 1, "tpl")?;
    let root = Canvas::grid(2, 2)?
        .subgrid(0, 0, results_grid.clone())?
        .name_panel(0, 0, "results")?
        .reserve(0, 1, ReservedSlot::at_least(120., 80.)?)?
        .subgrid(1, 0, left_branch)?
        .name_panel(1, 0, "left")?
        .subgrid(1, 1, right_branch)?
        .name_panel(1, 1, "right")?
        .panel_at(
            TextPanel::new("Cover", "Top")?,
            ("cover", LayoutRect::fraction(0.0, 0.0, 0.48, 0.48)?),
        )?
        .size(920, 680);
    Ok((root, results_grid))
}

fn assert_editable_nested_slot_placements(
    root: &Canvas,
    results_grid: &Canvas,
    child_slot: crate::layout::Rect,
    before_cover: crate::layout::BoundaryRef,
    fmt_calls: &std::sync::atomic::AtomicUsize,
    prepared_calls: usize,
) -> crate::Result<()> {
    use crate::composition::Placement;
    use crate::layout::GridCellState;
    use crate::output::Format;
    use std::sync::atomic::Ordering;

    let green = solid_svg("#1A9B4B");
    let mut free_board = Canvas::free()
        .panel_at(
            results_grid.clone(),
            ("results", LayoutRect::fraction(0.05, 0.05, 0.9, 0.9)?),
        )?
        .size(640, 420);
    let free_path = free_board.free_panels()[0].path().clone();
    assert!(free_board
        .place_panel_placement(Placement::in_slot(&green, 0, 1)?)
        .is_err());
    free_board.place_panel_placement(
        Placement::in_slot(TextPanel::new("Free", "Inside")?, 0, 1)?.slot_owner(&free_path)?,
    )?;
    let free_report = free_board.render()?.layout_report()?.clone();
    assert_eq!(
        free_report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?,
        free_report.rect(&RectRef::slot(0, 1).slot_owner(&free_path)?)?
    );

    let mut editable = root.clone();
    let baseline_slots = editable.slots();
    for bad in [
        Placement::in_slot(&green, 1, 1)?.slot_owner("results")?,
        Placement::in_slot(&green, 1, 0)?.slot_owner("results")?,
        Placement::in_slot(&green, 0, 0)?
            .slot_owner(PanelPath::from("right").panel_named("tpl"))?,
        Placement::in_slot(&green, 0, 1)?.slot_owner("missing")?,
        Placement::in_slot(&green, 0, 1)?
            .slot_owner("results")?
            .at_boundary(before_cover),
    ] {
        assert!(editable.place_panel_placement(bad).is_err());
    }
    assert!(editable.slot_placements().is_empty());
    assert_eq!(editable.slots(), baseline_slots);

    let inset_plot = scatter().title("Borrowed");
    let before_prep = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    let before_fmt = fmt_calls.load(Ordering::Relaxed);
    editable
        .place_panel_placement(Placement::in_slot(&inset_plot, 0, 1)?.slot_owner("results")?)?;
    assert_eq!(editable.slots(), baseline_slots);
    let editable_out = editable.render()?;
    let after_prep = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    assert_eq!(after_prep - before_prep, 4);
    assert_eq!(
        fmt_calls.load(Ordering::Relaxed) - before_fmt,
        prepared_calls
    );
    let editable_report = editable_out.layout_report()?;
    assert_eq!(
        editable_report.grid_cells()[1].state(),
        GridCellState::Reserved
    );
    assert!(!editable_report.grid_cells()[1].slot().unwrap().is_filled());
    assert_eq!(
        editable_report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?,
        child_slot
    );
    let editable_bytes = editable_out.encode(Format::svg().preserve_text(true))?;
    let editable_svg = std::str::from_utf8(&editable_bytes).unwrap();
    assert!(editable_svg.contains("Borrowed") && editable_svg.contains("#EBF4FC"));
    assert!(editable_svg.contains(&format!(
        "width=\"{}\" height=\"{}\"",
        child_slot.width(),
        child_slot.height()
    )));
    Ok(())
}

fn assert_composed_nested_slot_stacking(
    frozen_base: &crate::Output,
    report: &crate::layout::LayoutReport,
    fmt_calls: &std::sync::atomic::AtomicUsize,
) -> crate::Result<crate::layout::BoundaryRef> {
    use crate::composition::Placement;
    use crate::layout::{Anchor, BoxTarget, PaintRole, PlacePoint};
    use crate::output::Format;
    use std::sync::atomic::Ordering;

    let blue = solid_svg("#1D4ED8");
    let before_compose = fmt_calls.load(Ordering::Relaxed);
    let child_ref = RectRef::slot(0, 1).slot_owner("results")?;
    let cover_owner = PanelPath::root().free_panel(0);
    let before_cover = report
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead().is_some_and(|batch| {
                batch.owner() == &cover_owner && batch.role() == PaintRole::TextPanel
            })
        })
        .expect("boundary before root free cover")
        .clone();
    let cross_point = PlacePoint::axes(child_ref.x(0.5)?, RectRef::slot(0, 1).y(0.5)?)?;
    let composed = frozen_base.compose([
        Placement::in_slot(TextPanel::new("Under", "BehindCover")?, 0, 1)?
            .slot_owner("results")?
            .at_boundary(before_cover.clone()),
        Placement::at(&blue, cross_point)?
            .anchor(Anchor::Center)
            .size(16., 16.),
        Placement::boxed(
            TextPanel::new("Span", "Nested")?,
            BoxTarget::from(child_ref).inset(Insets::all(crate::layout::Length::px(2.)?)),
        )?,
    ])?;
    assert_eq!(fmt_calls.load(Ordering::Relaxed), before_compose);
    let composed_bytes = composed
        .output()
        .encode(Format::svg().preserve_text(true))?;
    let composed_svg = std::str::from_utf8(&composed_bytes).unwrap();
    let under_pos = composed_svg.find("BehindCover").unwrap();
    let cover_pos = composed_svg.find("Cover").unwrap();
    let over_pos = composed_svg.find("Nested").unwrap();
    assert!(under_pos < cover_pos && cover_pos < over_pos);
    Ok(before_cover)
}

#[test]
fn nested_reserved_slot_ownership_composition_and_editable_placements() -> crate::Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let green = solid_svg("#1A9B4B");
    assert_non_slot_targets_reject_slot_owner(&green)?;

    let fmt_calls = Arc::new(AtomicUsize::new(0));
    let (root, results_grid) = build_nested_slot_fixture(&fmt_calls)?;
    let frozen_base = root.render()?;
    let prepared_calls = fmt_calls.load(Ordering::Relaxed);
    assert!(prepared_calls > 0);
    let report = frozen_base.layout_report()?;

    let root_slot = report.rect(&RectRef::slot(0, 1))?;
    assert_eq!(
        report.rect(&RectRef::slot(0, 1).slot_owner(PanelPath::root())?)?,
        root_slot
    );
    let child_slot = report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?;
    assert_eq!(
        report.rect(&RectRef::slot(0, 1).slot_owner((0, 0))?)?,
        child_slot
    );
    assert_ne!(child_slot, root_slot);
    assert!(child_slot.height() > root_slot.height() * 0.45);
    assert!(child_slot.left() + child_slot.width() <= root_slot.left() + 1e-6);

    let child_slot_node = find_node(
        &report.nodes()[0],
        &PanelPath::root().panel(0, 0).panel(0, 1),
    )
    .expect("child reserved slot node");
    assert_eq!(child_slot_node.role(), LayoutRole::ReservedSlot);
    assert_eq!(
        child_slot_node.rect_ref(),
        Some(&RectRef::slot(0, 1).slot_owner((0, 0))?)
    );
    assert_eq!(child_slot_node.allocated(), child_slot);

    let left_slot = report
        .rect(&RectRef::slot(0, 1).slot_owner(PanelPath::from("left").panel_named("results"))?)?;
    let right_slot = report
        .rect(&RectRef::slot(0, 1).slot_owner(PanelPath::from("right").panel_named("results"))?)?;
    assert!(left_slot.left() + left_slot.width() < right_slot.left());

    for invalid_ref in [
        RectRef::slot(1, 1).slot_owner("results")?,
        RectRef::slot(1, 0).slot_owner("results")?,
        RectRef::slot(0, 1).slot_owner("missing")?,
        RectRef::slot(0, 1).slot_owner("cover")?,
    ] {
        assert!(report.rect(&invalid_ref).is_err());
    }

    let mutated = root.clone().name_panel(0, 0, "renamed")?;
    assert_eq!(
        report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?,
        child_slot
    );
    assert!(mutated
        .layout_report()?
        .rect(&RectRef::slot(0, 1).slot_owner("results")?)
        .is_err());

    let before_cover = assert_composed_nested_slot_stacking(&frozen_base, report, &fmt_calls)?;
    assert_editable_nested_slot_placements(
        &root,
        &results_grid,
        child_slot,
        before_cover,
        &fmt_calls,
        prepared_calls,
    )
}
