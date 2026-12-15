use lichtung_plot::{
    coordinates::Inverse2D,
    guides::LegendSymbol,
    layout::{LayoutRect, LayoutRole, PanelPath, PositionComponent, RectRef, TextPanel},
    Canvas, Color, NumericValues, Plot, Text,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0.0, 0.5, 1.0]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

#[test]
fn free_canvas_identity_rect_changes_and_canonical_names() {
    let r0 = LayoutRect::fraction(0.0, 0.0, 0.5, 1.0).unwrap();
    let r1 = LayoutRect::pixels(20.0, 10.0, 140.0, 90.0).unwrap();
    let mut canvas = Canvas::free();
    assert!(canvas.slots().is_empty());
    assert!(Canvas::free().panel(0, 0, Text::new("x")).is_err());
    let unnamed = canvas.place_panel_at(Text::new("unnamed"), r0).unwrap();
    let named = canvas.place_panel_at(scatter(), ("hero", r1)).unwrap();
    assert_eq!(canvas.free_panels()[0].path(), &unnamed);
    assert_eq!(canvas.get_rect(&unnamed), Some(r0));
    assert_eq!(canvas.get_rect("hero"), Some(r1));
    let r2 = LayoutRect::pixels(30.0, 15.0, 160.0, 100.0).unwrap();
    let before = canvas.clone();
    let updated = canvas.set_rect("hero", r2).unwrap();
    assert_eq!(updated.get_rect(&named), Some(r2));
    assert_eq!(before.get_rect("hero"), Some(r1));
    assert_eq!(updated.free_panels()[1].path(), &named);
    let grid = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, scatter())
        .unwrap()
        .name_panel(0, 0, "grid")
        .unwrap()
        .panel_at(Text::new("free"), ("free", r0))
        .unwrap();
    let mut duplicate = grid.clone();
    for target in ["grid", "free"] {
        assert!(duplicate
            .place_panel_at(Text::new("dup"), (target, r0))
            .is_err());
    }
    assert!(grid.clone().name_panel(0, 0, "free").is_err());
    let mut renamed = grid.clone().name_panel(0, 0, "renamed").unwrap();
    assert!(renamed
        .place_panel_at(Text::new("old"), ("grid", r0))
        .is_ok());
    let mut overwritten = renamed.set_panel_named("renamed", scatter()).unwrap();
    assert!(overwritten
        .place_panel_at(Text::new("dup"), ("renamed", r0))
        .is_err());
}

#[test]
fn free_panel_natural_measurement_and_parent_content_box() {
    let prose = TextPanel::new(
        "Note",
        "Wrapping body text that occupies noticeably more vertical lines when the free canvas narrows.",
    )
    .unwrap();
    let canvas = Canvas::free()
        .panel_at(prose, LayoutRect::fraction(0.1, 0.1, 0.4, 0.8).unwrap())
        .unwrap();
    let wide = canvas.clone().width(760).render().unwrap();
    let narrow = canvas.clone().width(360).render().unwrap();
    assert!(narrow.height() > wide.height());
    let report = wide.layout_report().unwrap();
    assert!(report.grid_cells().is_empty());
    assert!(report.nodes()[0]
        .children()
        .iter()
        .all(|node| node.role() != LayoutRole::Grid));
    assert!(canvas.clone().width(160).preflight().is_err());
    let small = LayoutRect::pixels(10.0, 10.0, 24.0, 24.0).unwrap();
    let too_small = Canvas::free().panel_at(scatter(), small).unwrap();
    assert!(too_small.preflight().is_err());

    let chart = LayoutRect::fraction(0.15, 0.1, 0.7, 0.8).unwrap();
    let out = Canvas::free()
        .size(480, 320)
        .title("Inset")
        .panel_at(scatter().title("Inset Plot"), ("chart", chart))
        .unwrap()
        .render()
        .unwrap();
    let report = out.layout_report().unwrap();
    let panel = report.rect(&RectRef::panel("chart")).unwrap();
    let area = report.rect(&RectRef::plot_area("chart")).unwrap();
    let title = report.nodes()[0]
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::Title)
        .unwrap();
    assert!(panel.top() >= title.allocated().top() + title.allocated().height() - 1e-6);
    assert!(area.left() >= panel.left() && area.top() >= panel.top());
    assert!(area.left() + area.width() <= panel.left() + panel.width() + 1e-6);
    assert!(area.top() + area.height() <= panel.top() + panel.height() + 1e-6);
}

#[test]
fn free_panels_stack_clip_pick_and_resolve_named_projection_on_split() {
    let mut canvas = Canvas::split([PositionComponent::fraction(0.55).unwrap()], [])
        .unwrap()
        .size(640, 360)
        .panel(0, 0, scatter())
        .unwrap()
        .name_panel(0, 0, "base")
        .unwrap()
        .panel(0, 1, Text::new("Right cell"))
        .unwrap();
    let mid_rect = LayoutRect::fraction(0.18, 0.18, 0.45, 0.55).unwrap();
    let mid = canvas.place_panel_at(scatter(), ("mid", mid_rect)).unwrap();
    let top_rect = LayoutRect::pixels(180.0, 90.0, 220.0, 160.0).unwrap();
    let top = canvas.place_panel_at(scatter(), ("top", top_rect)).unwrap();
    let symbol_rect = LayoutRect::fraction(0.78, 0.75, 0.18, 0.2).unwrap();
    let symbol = canvas
        .place_panel_at(
            LegendSymbol::point(Color::rgb(200, 50, 40)),
            ("key", symbol_rect),
        )
        .unwrap();
    let pick = canvas.render_for_picking().unwrap();
    let report = pick.output().layout_report().unwrap();
    assert_eq!(report.grid_cells().len(), 2);
    let children = report.nodes()[0].children();
    assert_eq!(children[0].role(), LayoutRole::Grid);
    for owner in [&mid, &top, &symbol] {
        assert!(children.iter().any(|node| node.owner() == owner));
    }
    let top_panel = report.rect(&RectRef::panel("top")).unwrap();
    let base_rect = report.rect(&RectRef::panel("base")).unwrap();
    assert_eq!(base_rect, report.rect(&RectRef::panel((0, 0))).unwrap());
    let batches = report.paint_order();
    let base_owner = PanelPath::root().panel(0, 0);
    let last_base = batches
        .iter()
        .rposition(|b| b.owner() == &base_owner)
        .unwrap();
    let first_mid = batches.iter().position(|b| b.owner() == &mid).unwrap();
    let last_mid = batches.iter().rposition(|b| b.owner() == &mid).unwrap();
    let first_top = batches.iter().position(|b| b.owner() == &top).unwrap();
    assert!(last_base < first_mid && last_mid < first_top);
    assert!(batches[first_top].clips().iter().any(|clip| {
        (clip.width() - top_panel.width()).abs() < 1e-3
            && (clip.height() - top_panel.height()).abs() < 1e-3
    }));
    let alias = PanelPath::from("top");
    let point = pick.project_in(&alias, (0.5, 0.5)).unwrap();
    assert_eq!(point, pick.project_in(&top, (0.5, 0.5)).unwrap());
    let top_hits = pick.hit_test_with_radius(point.unwrap(), 6.0).unwrap();
    assert_eq!(top_hits[0].panel(), &top);
    assert!(matches!(
        pick.unproject_in(&alias, point.unwrap()).unwrap(),
        Inverse2D::Unique(_)
    ));
}

#[test]
fn free_temporal_axes_keep_canonical_owner_and_context() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{Axis as CoordAxis, AxisOptions, AxisRef, TimeFormat, TimeTicks},
        data::{Date, DateValues},
        text::TextTarget,
    };
    let lo = Date::new(2026, 12, 1)?;
    let hi = Date::new(2026, 12, 4)?;
    let generation = TimeTicks::automatic().format(TimeFormat::concise());
    let standalone = CoordAxis::bottom((lo, hi))?
        .options(AxisOptions::new().time_generation(generation.clone()));
    let plot = Plot::line(
        DateValues::new("day", [lo, hi])?,
        NumericValues::new("value", [1.0, 2.0]),
    )
    .x_limits(lo, hi)
    .x_tick_generation(generation);
    let mut canvas = Canvas::free().size(760, 420);
    let source = canvas.place_panel_at(
        plot,
        ("clock", LayoutRect::fraction(0.0, 0.0, 0.45, 0.45).unwrap()),
    )?;
    let standalone_path = canvas.place_panel_at(
        standalone,
        ("dates", LayoutRect::fraction(0.5, 0.0, 0.45, 0.3).unwrap()),
    )?;
    let borrowed_path = canvas.place_panel_at(
        CoordAxis::from_panel(&source, AxisRef::X),
        (
            "borrowed",
            LayoutRect::fraction(0.0, 0.55, 0.45, 0.35).unwrap(),
        ),
    )?;
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    for path in [&standalone_path, &borrowed_path] {
        assert!(report.rect(&RectRef::panel(path)).is_ok());
        assert!(out
            .text_metrics_in(path, TextTarget::time_context(AxisRef::X))?
            .page_ink_bounds()
            .is_some());
        assert!(report
            .paint_order()
            .iter()
            .any(|batch| batch.owner() == path));
    }
    Ok(())
}

#[test]
fn free_dormant_legend_routes_keep_their_placeholder_without_callbacks_or_paint(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::{CanvasLegendPolicy, Legend, LegendContent, LegendGroup},
        layout::InkExtent,
        scales::{ColorDomain, ContinuousColorScale},
        NumericFormat,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let trap = LegendGroup::colorbar(ContinuousColorScale::sequential(
        None,
        Some(ColorDomain::exact(0., 1.)?),
    )?)?
    .format(NumericFormat::default().set_function(move |context| {
        observed.fetch_add(1, Ordering::SeqCst);
        context.format_builtin()
    }));
    let left = LayoutRect::fraction(0.0, 0.0, 0.5, 1.0).unwrap();
    let right = LayoutRect::fraction(0.5, 0.0, 0.5, 1.0).unwrap();
    let assert_dormant = |canvas: Canvas| -> lichtung_plot::Result<()> {
        let key = canvas.free_panels()[1].path().clone();
        let natural = canvas.clone().layout_report()?;
        assert!(natural.rect(&RectRef::panel(key.clone())).is_ok());
        let out = canvas.render()?;
        let report = out.layout_report()?;
        let node = report.nodes()[0]
            .children()
            .iter()
            .find(|node| node.owner() == &key)
            .expect("declared dormant free panel");
        assert!(node.children().is_empty());
        assert_eq!(node.ink(), InkExtent::Empty);
        assert!(report.rect(&RectRef::panel(key.clone())).is_ok());
        assert!(report
            .paint_order()
            .iter()
            .all(|batch| batch.owner() != &key));
        assert!(out
            .text_metrics_in(&key, lichtung_plot::TextTarget::guide_title(0))
            .is_err());
        Ok(())
    };

    let hidden = Canvas::free()
        .size(940, 440)
        .legend_policy(CanvasLegendPolicy::Hidden)
        .panel_at(
            scatter().legend_content(LegendContent::append(trap)?),
            ("plot", left),
        )?
        .panel_at(Legend::shared(), ("key", right))?;
    assert_dormant(hidden)?;
    let shared = Canvas::free()
        .size(940, 440)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel_at(scatter(), ("plot", left))?
        .panel_at(Legend::shared(), ("key", right))?;
    assert_dormant(shared)?;
    let from_panel = Canvas::free()
        .size(940, 440)
        .panel_at(scatter(), ("source", left))?
        .panel_at(Legend::from_panel("source"), ("key", right))?;
    assert_dormant(from_panel)?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(Canvas::free()
        .size(940, 440)
        .panel_at(scatter(), ("source", left))?
        .panel_at(Legend::from_panel("missing"), ("key", right))?
        .preflight()
        .is_err());
    Ok(())
}
