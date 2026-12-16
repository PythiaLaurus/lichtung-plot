use lichtung_plot::{
    coordinates::{Axis, AxisRef, Inverse2D},
    elements::{ElementQuery, LayerSlot},
    guides::{Legend, LegendSymbol},
    layout::{
        LayoutRect, LayoutRole, PanelOrder, PanelPath, PositionComponent, RectRef, TextPanel,
    },
    scales::{ColorChannel, ScaleChannel, ScaleRef},
    Canvas, Color, NumericValues, Plot, Text,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0.0, 0.5, 1.0]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

fn colored_scatter(values: [f64; 3]) -> Plot<lichtung_plot::kind::Scatter> {
    scatter().point_color(ColorChannel::numeric(NumericValues::new("v", values)))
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
    let canvas = Canvas::free()
        .size(940, 440)
        .legend_policy(CanvasLegendPolicy::Hidden)
        .panel_at(
            scatter().legend_content(LegendContent::append(trap)?),
            ("plot", LayoutRect::fraction(0.0, 0.0, 0.5, 1.0).unwrap()),
        )?
        .panel_at(
            Legend::shared(),
            ("key", LayoutRect::fraction(0.5, 0.0, 0.5, 1.0).unwrap()),
        )?;
    let key = canvas.free_panels()[1].path().clone();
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
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn free_panel_move_updates_occlusion_and_remaps_shared_groups() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0.0, 0.0, 1.0, 1.0)?;
    let mut canvas = Canvas::free().size(480, 300);
    let a = canvas.place_panel_at(colored_scatter([1.0, 2.0, 3.0]), ("a", rect))?;
    let b = canvas.place_panel_at(colored_scatter([10.0, 20.0, 30.0]), ("b", rect))?;
    let c = canvas.place_panel_at(colored_scatter([100.0, 200.0, 300.0]), ("c", rect))?;
    let canvas = canvas
        .range_group(AxisRef::X, ["a", "b"])?
        .scale_group(ScaleChannel::PointColor, ["a", "b"])?;
    let refs = [&a, &b, &c].map(|path| {
        canvas
            .element_ref(
                ElementQuery::root()
                    .slot(LayerSlot::Primary)
                    .panel(path.clone()),
            )
            .unwrap()
    });
    let scale = |canvas: &Canvas| {
        canvas.get_scale(&ScaleRef::at(
            PanelPath::from("a"),
            LayerSlot::Primary,
            ScaleChannel::PointColor,
        ))
    };
    let before_scale = scale(&canvas);
    let original = canvas.render_for_picking()?;
    let point = original.project_in(&a, (0.5, 0.5))?.expect("projected");
    assert_eq!(original.hit_test_with_radius(point, 2.0)?[0].panel(), &c);

    let below = canvas.clone().move_free_panels(["c"], PanelOrder::Below)?;
    assert_eq!(
        below
            .free_panels()
            .iter()
            .map(|p| p.name().unwrap())
            .collect::<Vec<_>>(),
        vec!["c", "a", "b"]
    );
    let below_frame = below.render_for_picking()?;
    let point = below_frame.project_in(&a, (0.5, 0.5))?.expect("projected");
    assert_eq!(below_frame.hit_test_with_radius(point, 2.0)?[0].panel(), &b);

    let moved = below
        .clone()
        .move_free_panels([a.clone(), "c".into()], PanelOrder::Above)?;
    let panels = moved.free_panels();
    assert_eq!(
        panels.iter().map(|p| p.name().unwrap()).collect::<Vec<_>>(),
        vec!["b", "c", "a"]
    );
    assert_eq!(panels[0].path(), &b);
    assert_eq!(panels[1].path(), &c);
    assert_eq!(panels[2].path(), &a);
    assert_eq!(scale(&moved), before_scale);
    for (path, old) in [&a, &b, &c].into_iter().zip(&refs) {
        let current = moved.element_ref(
            ElementQuery::root()
                .slot(LayerSlot::Primary)
                .panel(path.clone()),
        )?;
        assert_eq!(&current, old);
    }
    let frame = moved.render_for_picking()?;
    let point = frame.project_in(&a, (0.5, 0.5))?.expect("projected");
    assert_eq!(frame.hit_test_with_radius(point, 2.0)?[0].panel(), &a);
    let report = frame.output().layout_report()?;
    let first = |owner: &PanelPath| {
        report
            .paint_order()
            .iter()
            .position(|p| p.owner() == owner)
            .unwrap()
    };
    let last = |owner: &PanelPath| {
        report
            .paint_order()
            .iter()
            .rposition(|p| p.owner() == owner)
            .unwrap()
    };
    assert!(last(&b) < first(&c) && last(&c) < first(&a));
    Ok(())
}

#[test]
fn free_panel_delete_and_replace_keep_addresses_and_sparse_ids() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0.0, 0.0, 0.5, 1.0)?;
    let tail_rect = LayoutRect::fraction(0.5, 0.0, 0.5, 1.0)?;
    let mut canvas = Canvas::free().size(640, 320);
    let keep = canvas.place_panel_at(scatter(), ("keep", rect))?;
    let drop = canvas.place_panel_at(scatter(), ("drop", rect))?;
    let tail = canvas.place_panel_at(scatter(), ("tail", tail_rect))?;
    let reference = |canvas: &Canvas, path: &PanelPath| {
        canvas.element_ref(
            ElementQuery::root()
                .slot(LayerSlot::Primary)
                .panel(path.clone()),
        )
    };
    let keep_ref = reference(&canvas, &keep)?;
    let drop_ref = reference(&canvas, &drop)?;
    let tail_ref = reference(&canvas, &tail)?;
    let frozen = canvas.render()?;
    assert!(frozen.drawn_element(&keep_ref).is_ok());
    assert!(frozen.drawn_element(&drop_ref).is_ok());

    let replaced = canvas.clone().replace_free_panel("keep", scatter())?;
    assert_eq!(
        replaced
            .free_panels()
            .iter()
            .map(|p| p.path().clone())
            .collect::<Vec<_>>(),
        vec![keep.clone(), drop.clone(), tail.clone()]
    );
    assert_eq!(replaced.get_rect("keep"), Some(rect));
    assert!(replaced.element_info(&keep_ref).is_err());
    let new_keep = reference(&replaced, &keep)?;
    assert_ne!(new_keep, keep_ref);
    assert!(replaced.element_info(&new_keep).is_ok());
    assert!(replaced.element_info(&tail_ref).is_ok());
    assert!(frozen.drawn_element(&keep_ref).is_ok());

    let removed = replaced.clone().remove_free_panels(["drop"])?;
    assert_eq!(
        removed
            .free_panels()
            .iter()
            .map(|p| p.path().clone())
            .collect::<Vec<_>>(),
        vec![keep.clone(), tail.clone()]
    );
    assert!(removed.get_rect("drop").is_none());
    assert!(removed.element_info(&drop_ref).is_err());
    assert!(removed.element_info(&new_keep).is_ok());
    assert!(removed.element_info(&tail_ref).is_ok());
    assert!(frozen.drawn_element(&drop_ref).is_ok());

    let mut recreated = removed.clone();
    let fresh = recreated.place_panel_at(scatter(), ("drop", rect))?;
    assert_ne!(fresh, drop);
    assert_eq!(
        recreated
            .free_panels()
            .iter()
            .map(|p| p.path().clone())
            .collect::<Vec<_>>(),
        vec![keep, tail, fresh]
    );
    assert!(removed
        .clone()
        .move_free_panels([drop], PanelOrder::Above)
        .is_err());
    Ok(())
}

#[test]
fn free_panel_edits_reject_dependencies_and_invalid_reorders_atomically(
) -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0.0, 0.0, 0.5, 0.5)?;
    let mut canvas = Canvas::free().size(800, 480);
    let source = canvas.place_panel_at(colored_scatter([1.0, 2.0, 3.0]), ("source", rect))?;
    canvas.place_panel_at(colored_scatter([10.0, 20.0, 30.0]), ("other", rect))?;
    canvas.place_panel_at(Axis::from_panel("source", AxisRef::X), ("axis", rect))?;
    canvas.place_panel_at(Legend::from_panel("source"), ("guide", rect))?;
    let canvas = canvas
        .range_group(AxisRef::X, ["source", "other"])?
        .scale_group(ScaleChannel::PointColor, ["source", "other"])?;
    let reference = canvas.element_ref(
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(source.clone()),
    )?;
    let panel_order = |canvas: &Canvas| {
        canvas
            .free_panels()
            .iter()
            .map(|p| p.path().clone())
            .collect::<Vec<_>>()
    };
    let original_order = panel_order(&canvas);
    let original = canvas.clone();
    assert!(canvas.clone().remove_free_panels(["source"]).is_err());
    assert!(canvas
        .clone()
        .replace_free_panel("source", colored_scatter([4.0, 5.0, 6.0]))
        .is_err());
    assert!(canvas
        .clone()
        .remove_free_panels(["source", "axis", "guide"])
        .is_err());
    assert!(canvas
        .clone()
        .move_free_panels(
            vec![PanelPath::from("source"), source.clone()],
            PanelOrder::Above
        )
        .is_err());
    assert!(canvas
        .clone()
        .move_free_panels(["other"], PanelOrder::before("other"))
        .is_err());
    assert!(canvas
        .clone()
        .move_free_panels(["source", "other"], PanelOrder::before("source"))
        .is_err());
    assert!(canvas
        .clone()
        .move_free_panels([PanelPath::from("source").panel(0, 0)], PanelOrder::Above)
        .is_err());
    assert_eq!(panel_order(&original), original_order);
    assert!(original.element_info(&reference).is_ok());

    let moved = original
        .clone()
        .move_free_panels(["other"], PanelOrder::before("source"))?;
    assert_eq!(
        moved
            .free_panels()
            .iter()
            .map(|p| p.name().unwrap())
            .collect::<Vec<_>>(),
        vec!["other", "source", "axis", "guide"]
    );
    assert!(moved.element_info(&reference).is_ok());
    Ok(())
}
