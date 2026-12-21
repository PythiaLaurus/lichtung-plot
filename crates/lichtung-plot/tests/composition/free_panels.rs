use lichtung_plot::{
    composition::Placement as Pin,
    coordinates::{Axis, AxisRef, Inverse2D, Transform2D},
    elements::{ElementQuery, LayerSlot},
    guides::LegendSymbol,
    layout::{
        Anchor, LayoutRect, LayoutRole, PanelOrder, PanelPath, PlacePoint, PositionComponent,
        RectRef, TextPanel,
    },
    scales::{ColorChannel, ScaleChannel, ScaleRef},
    Canvas, Color, Element, NumericValues, Plot, Text,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0.0, 0.5, 1.0]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

fn element_ref(
    canvas: &Canvas,
    path: &PanelPath,
) -> lichtung_plot::Result<lichtung_plot::elements::ElementRef> {
    canvas.element_ref(
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(path.clone()),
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
fn free_panel_move_updates_occlusion_identity_and_shared_groups() -> lichtung_plot::Result<()> {
    let series = |origin: f64, colors: [f64; 2]| {
        let values = [origin, origin + 2.0];
        Plot::scatter(
            NumericValues::new("x", values),
            NumericValues::new("y", values),
        )
        .point_color(ColorChannel::numeric(NumericValues::new("v", colors)))
    };
    let unused_plot = Plot::scatter(
        NumericValues::new("x", [200.0, 200.0]),
        NumericValues::new("y", [200.0, 200.0]),
    )
    .x_limits(100.0, 202.0)
    .y_limits(100.0, 202.0);
    let mut canvas = Canvas::grid(1, 1)?
        .size(1460, 830)
        .panel(0, 0, scatter())?
        .name_panel(0, 0, "base")?;
    let unused = canvas.place_panel_at(
        unused_plot,
        ("unused", LayoutRect::pixels(910.0, 120.0, 440.0, 490.0)?),
    )?;
    let a = canvas.place_panel_at(
        series(100.0, [1.0, 2.0]),
        ("a", LayoutRect::pixels(455.0, 120.0, 440.0, 490.0)?),
    )?;
    let b = canvas.place_panel_at(
        series(200.0, [10.0, 30.0]),
        ("b", LayoutRect::pixels(910.0, 120.0, 440.0, 490.0)?),
    )?;
    let canvas = canvas
        .range_group(AxisRef::X, ["a", "b"])?
        .range_group(AxisRef::Y, ["a", "b"])?
        .scale_group(ScaleChannel::PointColor, ["a", "b"])?;
    let refs = [
        element_ref(&canvas, &unused)?,
        element_ref(&canvas, &a)?,
        element_ref(&canvas, &b)?,
    ];
    let scale = |canvas: &Canvas| {
        canvas.get_scale(&ScaleRef::at(
            PanelPath::from("a"),
            LayerSlot::Primary,
            ScaleChannel::PointColor,
        ))
    };
    let shared = scale(&canvas);
    let check = |canvas: &Canvas| -> lichtung_plot::Result<lichtung_plot::elements::PickFrame> {
        let frame = canvas.render_for_picking()?;
        let report = frame.output().layout_report()?;
        for name in ["a", "b"] {
            let path = PanelPath::from(name);
            let area = report.rect(&RectRef::plot_area(&path))?;
            let (x, y) = frame.project_in(&path, (151.0, 151.0))?.expect("projected");
            assert!(((x - area.left()) / area.width() - 0.5).abs() < 0.01);
            assert!(((y - area.top()) / area.height() - 0.5).abs() < 0.01);
        }
        Ok(frame)
    };
    let before = check(&canvas)?;
    let point = before.project_in(&b, (200.0, 200.0))?.expect("projected");
    assert_eq!(before.hit_test_with_radius(point, 6.0)?[0].panel(), &b);

    let moved = canvas
        .clone()
        .move_free_panels(["unused"], PanelOrder::Above)?;
    assert_eq!(
        moved
            .free_panels()
            .iter()
            .map(|p| p.name().unwrap())
            .collect::<Vec<_>>(),
        vec!["a", "b", "unused"]
    );
    assert_eq!(moved.free_panels()[2].path(), &unused);
    assert_eq!(scale(&moved), shared);
    for (path, old) in [&unused, &a, &b].into_iter().zip(&refs) {
        assert_eq!(&element_ref(&moved, path)?, old);
    }
    let after = check(&moved)?;
    let point = after.project_in(&b, (200.0, 200.0))?.expect("projected");
    assert!(after
        .hit_test_with_radius(point, 6.0)?
        .iter()
        .all(|hit| hit.panel() != &b));
    let removed = canvas.remove_free_panels(["unused"])?;
    assert_eq!(removed.free_panels().len(), 2);
    assert_eq!(removed.free_panels()[0].path(), &a);
    assert_eq!(removed.free_panels()[1].path(), &b);
    check(&removed)?;
    assert!(moved.clone().remove_free_panels(["a"]).is_err());
    assert!(moved.replace_free_panel("a", scatter()).is_err());
    Ok(())
}

#[test]
fn free_panel_delete_and_replace_keep_addresses_and_sparse_ids() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0.0, 0.0, 0.5, 1.0)?;
    let mut canvas = Canvas::free().size(640, 320);
    let keep = canvas.place_panel_at(scatter(), ("keep", rect))?;
    let drop = canvas.place_panel_at(scatter(), ("drop", rect))?;
    let tail = canvas.place_panel_at(scatter(), ("tail", rect))?;
    let keep_ref = element_ref(&canvas, &keep)?;
    let drop_ref = element_ref(&canvas, &drop)?;
    let tail_ref = element_ref(&canvas, &tail)?;
    let replaced = canvas.replace_free_panel("keep", scatter())?;
    assert_eq!(replaced.free_panels()[0].path(), &keep);
    assert_eq!(replaced.get_rect("keep"), Some(rect));
    assert!(replaced.element_info(&keep_ref).is_err());
    let new_keep = element_ref(&replaced, &keep)?;
    assert_ne!(new_keep, keep_ref);
    assert!(replaced.element_info(&new_keep).is_ok());
    assert!(replaced.element_info(&tail_ref).is_ok());
    let removed = replaced.remove_free_panels(["drop"])?;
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
    let mut recreated = removed.clone();
    let fresh = recreated.place_panel_at(scatter(), ("drop", rect))?;
    assert_ne!(fresh, drop);
    assert_eq!(recreated.free_panels()[2].path(), &fresh);
    assert!(removed.move_free_panels([drop], PanelOrder::Above).is_err());
    Ok(())
}

#[test]
fn free_placement_replacement_keeps_external_top_axis() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::ObjectFit,
        coordinates::{AxisScale, AxisSide, SecondaryAxis},
        Layer,
    };

    let top = SecondaryAxis::independent(AxisSide::Top)
        .limits(0., 1.)?
        .scale(AxisScale::function(|x| Ok(x * x), |x| Ok(x.sqrt())))?;
    let supplier = scatter()
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(top)?
        .render()?;
    let old = Element::text("old").at((0.5, 0.5), Transform2D::data())?;
    let pin = Pin::boxed(old, (30., 30., 320., 200.))?
        .projection_from((&supplier, PanelPath::root()))
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))?
        .fit(ObjectFit::Fill);
    let page = Canvas::free()
        .size(440, 340)
        .panel_placement(("pin", pin))?;
    assert!(page.clone().replace_free_panel("pin", &supplier).is_err());

    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [0.5]))?
        .y(NumericValues::new("y", [0.5]))?
        .point_color(ColorChannel::fixed(Color::rgb(235, 7, 91)))?;
    let element = page.element_ref(ElementQuery::root())?;
    assert!(page
        .clone()
        .replace_element(&element, layer.clone())
        .is_err());
    assert!(page
        .clone()
        .replace_element(&element, Element::text("local"))
        .is_err());
    let page = page.replace_free_panel("pin", layer.clone())?;
    let root = page.element_ref(ElementQuery::root())?;
    assert!(page.element_info(&element).is_err());
    let incompatible = Layer::new([Element::point()])
        .x(lichtung_plot::CategoryValues::new("category", ["only"])?)?
        .y(NumericValues::new("y", [0.5]))?;
    assert!(page.clone().replace_element(&root, incompatible).is_err());
    let edited = page.replace_element(&root, layer)?;
    assert!(edited.element_info(&root).is_err());
    let output = edited.render()?;
    let area = output.layout_report()?.rect(&RectRef::panel("pin"))?;
    let pixels = output.pixels()?;
    let y = area.top() + area.height() * 0.5;
    let sample = |x| super::assets::sample(&pixels, area.left() + area.width() * x, y);
    assert_eq!(sample(0.25), [235, 7, 91, 255]);
    assert_ne!(sample(0.5), [235, 7, 91, 255]);
    Ok(())
}

#[test]
fn nested_placement_render_and_final_snapshot_drop_are_stack_safe() -> lichtung_plot::Result<()> {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| -> lichtung_plot::Result<()> {
            let wrap = |child: Canvas| {
                Canvas::free()
                    .size(500, 400)
                    .panel_placement(Pin::at(child, (0., 0.))?)
            };
            let check = |canvas: &Canvas| {
                if let Err(error) = canvas.render() {
                    assert!(matches!(error, lichtung_plot::Error::Render(_)), "{error}");
                    assert!(error.to_string().contains("thread stack"), "{error}");
                }
            };
            let leaf = Canvas::grid(1, 1)?.panel(0, 0, scatter())?;
            let shallow = wrap(leaf)?;
            shallow.render()?;
            let mut tree = wrap(shallow)?;
            check(&tree); // The natural-size plot still needs axis and text layout.
            for _ in 0..2000 {
                tree = wrap(Canvas::grid(1, 1)?.size(500, 400).panel(0, 0, tree)?)?;
            }
            let snapshot = tree.clone();
            check(&tree);
            drop(tree);
            drop(snapshot);
            Ok(())
        })?
        .join()
        .unwrap()
}

#[test]
fn implicit_projection_ignores_an_axisless_drawing() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::pixels(0., 0., 440., 360.)?;
    let page = Canvas::free()
        .size(540, 430)
        .panel_at(Plot::drawing(), ("paper", rect))?
        .panel_at(scatter(), ("source", rect))?
        .panel_at(Element::text("pin"), PlacePoint::project((1., 0.5))?)?;
    page.preflight()?;
    assert!(page.clone().remove_free_panels(["source"]).is_err());
    page.remove_free_panels(["paper"])?;
    Ok(())
}

#[test]
fn free_panel_edits_reject_dependencies_and_bad_reorders() -> lichtung_plot::Result<()> {
    let bounds = LayoutRect::pixels(0.0, 0.0, 440.0, 360.0)?;
    let plot = scatter();
    let base = Canvas::grid(1, 2)?
        .size(1024, 520)
        .panel(0, 0, &plot)?
        .reserve(0, 1, (120.0, 100.0))?
        .panel_at(&plot, ("free", bounds))?;
    let reference = element_ref(&base, &PanelPath::from("free"))?;
    let text = Element::text("marker").at((0.5, 0.5), Transform2D::data())?;
    let slot = base
        .clone()
        .panel_placement(("slot", Pin::in_slot(&text, 0, 1)?))?;
    for page in [
        slot.replace_free_panel("slot", &reference)?,
        base.clone()
            .panel_placement(Pin::in_slot(text, 0, 1)?.projection_from(PanelPath::from("free")))?,
    ] {
        assert!(page.clone().remove_free_panels(["free"]).is_err());
        assert!(page.replace_free_panel("free", &plot).is_err());
    }
    let other_root = Canvas::free().panel_at(scatter(), ("free", bounds))?;
    let other_ref = element_ref(&other_root, &PanelPath::from("free"))?;
    let frozen = base.render()?.drawn_element(&reference)?;
    assert!(base
        .clone()
        .panel_placement(Pin::in_slot(other_ref, 0, 1)?)?
        .remove_free_panels(["free"])
        .is_ok());
    assert!(base
        .clone()
        .panel_placement(Pin::in_slot(frozen, 0, 1)?)?
        .remove_free_panels(["free"])
        .is_ok());

    let layer =
        plot.read_element(&plot.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    // Only the child supplies a projection. A local element supplies none.
    let child = Canvas::grid(1, 1)?.panel(0, 0, &plot)?;
    let nested = Canvas::grid(1, 2)?
        .reserve(0, 1, (120.0, 100.0))?
        .panel_at(child, ("free", bounds))?
        .panel_at(Element::text("local"), ("local", bounds))?
        .panel_placement(Pin::in_slot(layer, 0, 1)?)?;
    assert!(nested.clone().remove_free_panels(["free"]).is_err());
    assert!(nested.clone().replace_free_panel("free", &plot).is_err());
    nested.remove_free_panels(["local"])?;

    let linked = base.panel_at(Axis::from_panel("free", AxisRef::X), ("axis", bounds))?;
    assert!(linked.clone().remove_free_panels(["free"]).is_err());
    let path = linked.free_panels()[0].path().clone();
    assert!(linked
        .clone()
        .move_free_panels([path, PanelPath::from("free")], PanelOrder::Above)
        .is_err());
    assert!(linked
        .clone()
        .move_free_panels(["free", "axis"], PanelOrder::before("axis"))
        .is_err());
    linked.remove_free_panels(["free", "axis"])?;

    let pin = Canvas::free()
        .size(320, 200)
        .panel_at(
            scatter(),
            ("donor", LayoutRect::pixels(10., 10., 200., 140.)?),
        )?
        .panel_placement((
            "pin",
            Pin::at(
                Element::rect(0., 0., 20., 16.)?,
                PlacePoint::on(RectRef::panel("donor"), Anchor::Center),
            )?,
        ))?;
    let stamped = pin.clone().panel_placement((
        "stamp",
        Pin::at(
            Text::new("mark"),
            PlacePoint::on(RectRef::panel("pin"), Anchor::Center),
        )?,
    ))?;
    assert!(stamped.clone().remove_free_panels(["pin"]).is_err());
    let rendered = stamped.render()?;
    let report = rendered.layout_report()?;
    assert!(report.rect(&RectRef::panel("pin")).is_ok());
    assert!(report.rect(&RectRef::panel("stamp")).is_ok());
    let moved = stamped.move_free_panels(["pin"], PanelOrder::Above)?;
    assert!(moved
        .render()?
        .layout_report()?
        .rect(&RectRef::panel("stamp"))
        .is_ok());
    Ok(())
}

#[test]
fn plot_floating_target_tracks_editable_frame_without_changing_paint_order(
) -> lichtung_plot::Result<()> {
    let block = |size, color| -> lichtung_plot::Result<_> {
        Ok(Element::rect(0., 0., size, size)?
            .no_stroke()
            .fill_paint(color))
    };
    let red = Color::rgb(242, 7, 52);
    let blue = Color::rgb(7, 52, 242);
    let plot = scatter().component(
        Pin::at(
            block(40., red)?.name("spot")?,
            PlacePoint::on(RectRef::panel("marker"), Anchor::Center),
        )?
        .anchor(Anchor::Center),
    )?;
    let page = Canvas::free()
        .size(720, 480)
        .panel_at(plot, ("chart", LayoutRect::fraction(0., 0., 1., 1.)?))?
        .panel_placement(("marker", Pin::at(block(10., blue)?, (260., 180.))?))?;
    let spot = page.element_ref(
        ElementQuery::root()
            .panel(PanelPath::from("chart"))
            .name("spot"),
    )?;
    // The live copy paints first but needs the float, which needs the later marker.
    let page = page
        .panel_placement(("copy", Pin::at(&spot, (42., 42.))?))?
        .move_free_panels(["copy"], PanelOrder::Below)?;
    let snapshot = page.render_for_picking()?;
    let panel = RectRef::panel("marker");
    let frame = snapshot.output().layout_report()?.rect(&panel)?;
    let center = (
        frame.left() + frame.width() / 2.,
        frame.top() + frame.height() / 2.,
    );
    let hit = snapshot.hit_test((center.0 + 12., center.1))?;
    assert_eq!(hit[0].element().unwrap().reference(), Some(&spot));
    assert!(hit[0].layer_slot().is_none());
    let copy = snapshot
        .output()
        .layout_report()?
        .rect(&RectRef::panel("copy"))?;
    assert!((copy.width() - snapshot.output().drawn_element(&spot)?.width()).abs() < 0.01);
    let before = snapshot.output().pixels()?;
    assert_eq!(
        super::assets::sample(&before, center.0, center.1),
        [7, 52, 242, 255]
    );
    assert_eq!(
        super::assets::sample(&before, center.0 + 12., center.1),
        [242, 7, 52, 255]
    );
    assert!(page.clone().remove_free_panels(["marker"]).is_err());
    assert!(page
        .clone()
        .replace_free_panel("marker", block(20., blue)?)
        .is_err());
    let moved = page
        .clone()
        .move_free_panels(["marker"], PanelOrder::Below)?
        .render()?;
    assert_eq!(moved.layout_report()?.rect(&panel)?, frame);
    assert_eq!(
        super::assets::sample(&moved.pixels()?, center.0, center.1),
        [242, 7, 52, 255]
    );
    assert!(page.clone().remove_elements([spot.clone()]).is_err());
    page.clone()
        .remove_free_panels(["copy"])?
        .remove_elements([spot])?
        .remove_free_panels(["marker"])?;
    page.remove_free_panels(["marker", "chart", "copy"])?;
    Ok(())
}

#[test]
fn bound_layer_slot_does_not_hold_an_unrelated_free_panel() -> lichtung_plot::Result<()> {
    use lichtung_plot::{CategoryValues, Layer};

    let layer = Layer::new([Element::point()])
        .x(CategoryValues::new("group", ["A", "B"])?)?
        .y(NumericValues::new("y", [1., 2.]))?;
    let page = Canvas::grid(1, 1)?
        .size(800, 540)
        .reserve(0, 0, (320., 200.))?
        .panel_at(
            scatter().y_limits(0., 3.),
            ("chart", LayoutRect::pixels(30., 30., 360., 300.)?),
        )?;
    let slot = Pin::in_slot(&layer, 0, 0)?;
    let local = page.clone().panel_placement(("data", slot.clone()))?;
    local.render()?;
    local
        .clone()
        .replace_free_panel("chart", scatter())?
        .render()?;
    local.remove_free_panels(["chart"])?.render()?;

    let single = Pin::in_slot(
        layer
            .clone()
            .source_rows(lichtung_plot::data::SourceRows::new([904, 17])?)?
            .y_axis(AxisRef::Y)?,
        0,
        0,
    )?;
    let dependent = page.clone().panel_placement(("data", single))?;
    let root = dependent.element_ref(ElementQuery::root().panel("data".into()))?;
    let mark = dependent
        .element_ref(ElementQuery::children(&root))?
        .row_id(904);
    let frame = dependent.render_for_picking()?;
    assert!(frame
        .elements()
        .iter()
        .any(|p| p.reference() == Some(&mark)));
    assert!(!frame.output().drawn_element(&mark)?.is_empty());
    assert!(dependent.remove_free_panels(["chart"]).is_err());

    let source = Plot::drawing().add(layer.clone().name("data")?)?;
    let snapshot = source.read_element(&source.element_ref(ElementQuery::root().name("data"))?)?;
    for item in [
        slot.clone().y_axis(AxisRef::Y)?,
        slot.projection_from(PanelPath::from("chart")),
        Pin::in_slot(snapshot, 0, 0)?,
    ] {
        let borrowed = page.clone().panel_placement(("data", item))?;
        assert!(borrowed.clone().remove_free_panels(["chart"]).is_err());
        assert!(borrowed
            .clone()
            .replace_free_panel("chart", scatter())
            .is_err());
        let err = borrowed.render().unwrap_err();
        assert!(err.to_string().contains("categorical"), "{err}");
    }
    Ok(())
}

#[test]
fn deep_scientific_placement_keeps_edited_rows_pickable() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::ElementEdit, Layer};

    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| -> lichtung_plot::Result<()> {
            let mut group = Element::point();
            for _ in 0..4000 {
                // Retain real compositing scopes in the picking scene too.
                group = Element::group([group]).opacity(0.999)?;
            }
            let layer = Layer::new([group])
                .name("observations")?
                .x(NumericValues::new("time", [1., 3.]))?
                .y(NumericValues::new("temperature", [4., 9.]))?;
            let page = Canvas::free()
                .size(480, 320)
                .panel_placement(Pin::boxed(layer, (10., 10., 310., 225.))?)?;
            let root = page.element_ref("observations")?;
            let group = page.element_ref(ElementQuery::children(&root))?;
            let page = page.edit_elements([group.clone()], ElementEdit::visible(true))?;
            assert_eq!(page.read_element(&root)?.data_roles().len(), 2);
            let child = page.read_element(&group)?;
            assert_eq!(child.get_element().unwrap().get_visible(), Some(true));
            let frame = page.render_for_picking()?;
            assert!(!frame.output().drawn_element(&group)?.is_empty());
            assert_eq!(frame.elements().len(), 2);
            let point = &frame.elements()[0];
            let bounds = point.visible_bounds().unwrap();
            let center = (
                bounds.left() + bounds.width() / 2.,
                bounds.top() + bounds.height() / 2.,
            );
            assert!(frame
                .hit_test_with_radius(center, 1.)?
                .iter()
                .any(|hit| { hit.element().and_then(|el| el.reference()) == point.reference() }));
            Ok(())
        })?
        .join()
        .unwrap()
}

#[test]
fn scientific_placement_uses_one_live_domain_and_emits_each_original_row_once(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        elements::{CustomElementCallback, CustomElementScope, GuideRangeEffect},
        Layer,
    };
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let layer = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |ctx| {
            seen.lock().unwrap().push(ctx.source_rows[0]);
            Ok(vec![Element::point_at(
                ctx.x[0].unwrap(),
                ctx.y[0].unwrap(),
            )?])
        }),
    )])
    .x(NumericValues::new("x", [1., 2., 3.]))?
    .y(NumericValues::new("y", [1., 2., 3.]))?
    .source_rows(SourceRows::new([17, 904, 4])?)?;
    let panel = Canvas::free()
        .size(850, 470)
        .panel_placement(("trained", Pin::boxed(layer, (10., 10., 340., 300.))?))?;
    let trained = panel.element_ref(ElementQuery::root())?;
    let mark = panel.element_ref(ElementQuery::children(&trained))?;
    let snapshot = panel.read_element(&mark)?;
    let page = panel
        .panel_at(
            scatter().x_limits(0., 10.).y_limits(0., 10.),
            ("plot", LayoutRect::pixels(400., 20., 400., 350.)?),
        )?
        .panel_placement((
            "borrowed",
            Pin::boxed(&snapshot, RectRef::plot_area("plot"))?,
        ))?;
    let borrowed = page.element_ref(ElementQuery::root().panel("borrowed".into()))?;
    assert!(calls.lock().unwrap().is_empty());
    let frame = page.render_for_picking()?;
    let point = frame.project((2., 2.))?.unwrap();
    let row = borrowed.row_id(904);
    assert!(frame
        .hit_test(point)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&row)));
    assert!(!frame.output().drawn_element(&row)?.is_empty());
    assert!(!frame.output().drawn_element(&mark.row_id(904))?.is_empty());
    frame.output().pixels()?;
    assert_eq!(*calls.lock().unwrap(), [17, 904, 4, 17, 904, 4]);

    let guide = Element::line_xy([15., 15.], [0., 1.])?
        .transform(Transform2D::blend(
            Transform2D::data(),
            Transform2D::panel(),
        )?)
        .range_effect(GuideRangeEffect::Exclude);
    let missing = Canvas::free()
        .size(400, 350)
        .panel_placement(Pin::boxed(guide, (0., 0., 300., 250.))?)?;
    missing.element_ref(ElementQuery::root())?;
    assert!(missing
        .render()
        .unwrap_err()
        .to_string()
        .contains("projection_from"));
    Ok(())
}

fn mixed_scientific_sheet() -> lichtung_plot::Result<Canvas> {
    use lichtung_plot::{data::SourceRows, CategoryValues, Layer};
    let layer = Layer::new([
        Element::point().name("dot")?,
        Element::text("").name("label")?,
    ])
    .name("obs")?
    .x(NumericValues::new("x", [1., 2., 3.]))?
    .y(NumericValues::new("y", [1., 2., 3.]))?
    .text(CategoryValues::new("value", ["a", "b", "c"])?)?
    .source_rows(SourceRows::new([29, 904, 7])?)?;
    let provider = scatter()
        .x_limits(0., 4.)
        .y_limits(0., 4.)
        .size(400, 300)
        .render()?;
    let sheet = Canvas::grid(1, 2)?
        .panel(0, 0, &layer)?
        .reserve(0, 1, (320., 240.))?
        .panel_placement(("slot", Pin::in_slot(&layer, 0, 1)?))?;
    let slot = sheet.element_ref(ElementQuery::root().panel("slot".into()))?;
    let caption =
        sheet.read_element(&sheet.element_ref(ElementQuery::children(&slot).name("label"))?)?;
    let sheet = sheet.panel_placement((
        "caption",
        Pin::at(&caption, (20., 10.))?.projection_from((&provider, PanelPath::root())),
    ))?;
    let page = Canvas::grid(2, 1)?
        .size(1000, 800)
        .panel(0, 0, &sheet)?
        .panel(1, 0, &sheet)?
        .panel_placement(("local", Pin::at(Element::text("local"), (15., 10.))?))?;
    Ok(page)
}

#[test]
fn scientific_placement_edits_keep_original_rows_in_a_mixed_transaction(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementEdit as Edit, LayerOrder};
    let page = mixed_scientific_sheet()?;
    let root = |row, panel| {
        page.element_ref(ElementQuery::root().panel(PanelPath::from((row, 0)).panel_named(panel)))
    };
    let head = root(0, "slot")?;
    let direct =
        page.element_ref(ElementQuery::root().panel(PanelPath::from((0, 0)).panel(0, 0)))?;
    let label = |r| page.element_ref(ElementQuery::children(r).name("label"));
    let slot_text = label(&head)?;
    let grid_text = label(&direct)?;
    let caption = root(0, "caption")?;
    let twin = root(1, "caption")?;
    let local = page.element_ref(ElementQuery::root().panel("local".into()))?;
    let dot = page.element_ref(ElementQuery::children(&head).name("dot"))?;
    let frozen = page.render()?;
    let row = caption.row_id(904);
    let original = frozen.text_metrics(&row)?.page_ink_bounds().unwrap();
    assert!(page
        .clone()
        .edit_elements(
            [local.clone(), row.clone(), dot.clone()],
            Edit::text("invalid")
        )
        .is_err());
    assert!(page
        .clone()
        .remove_elements([head.clone(), slot_text.clone()])
        .is_err());
    let edited = page
        .clone()
        .edit_elements(
            [
                local,
                row.clone(),
                grid_text.row_id(904),
                slot_text.row_id(904),
            ],
            Edit::font_size(32.)?,
        )?
        .move_elements([slot_text.clone()], LayerOrder::before(&dot))?;
    assert_eq!(edited.element_info(&slot_text)?.order(), 0);
    assert_eq!(page.element_info(&slot_text)?.order(), 1);
    let frame = edited.render_for_picking()?;
    for mark in [&caption, &grid_text, &slot_text] {
        let r = mark.row_id(904);
        assert_eq!(edited.element_properties(&r)?.font_size()?, Some(32.));
        assert!(
            frame
                .output()
                .text_metrics(&r)?
                .page_ink_bounds()
                .unwrap()
                .width()
                > original.width() * 1.5
        );
        assert!(frame.elements().iter().any(|p| p.reference() == Some(&r)));
    }
    let untouched = frame
        .output()
        .text_metrics(twin.row_id(904))?
        .page_ink_bounds()
        .unwrap();
    assert!((untouched.width() - original.width()).abs() < 1e-6);
    let old = edited.data_roles_at(&head)?[0].reference().clone();
    edited.data(&old)?;
    let fresh = edited.replace_element(&slot_text, Element::text("").name("new")?)?;
    assert!(fresh.element_info(&slot_text).is_err());
    let label = fresh.element_ref(ElementQuery::children(&head).name("label"))?;
    fresh.element_info(&label.row_id(904))?;
    let short = fresh.remove_elements([dot.clone(), grid_text.clone(), caption.clone()])?;
    assert_eq!(short.element_ref(ElementQuery::children(&head))?, label);
    assert!(short.element_info(&row).is_err());
    assert!(short.render()?.drawn_element(&row).is_err());
    let empty = short.remove_elements([head.clone()])?;
    assert!(empty.data(&old).is_err());
    assert!(empty.data_roles_in(head.panel())?.is_empty());
    empty.render()?;
    assert_eq!(frozen.text_metrics(&row)?.page_ink_bounds(), Some(original));
    assert!(!frozen.drawn_element(&slot_text.row_id(904))?.is_empty());
    Ok(())
}

#[test]
fn scientific_placement_reselects_the_domain_and_protects_live_dependents(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{data::SourceRows, elements::ElementEdit as Edit, Layer};
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [0., 0.5, 1.]))?
        .y(NumericValues::new("y", [1000., 1001., 1004.]))?
        .source_rows(SourceRows::new([9, 904, 17])?)?;
    let page = Canvas::free()
        .size(840, 450)
        .panel_at(
            scatter().x_limits(0., 1.),
            ("base", LayoutRect::pixels(5., 5., 400., 360.)?),
        )?
        .panel_placement(("pin", Pin::boxed(&layer, (425., 20., 380., 310.))?))?;
    let query = || ElementQuery::root().panel("pin".into());
    let root = page.element_ref(query())?;
    page.clone().remove_free_panels(["base"])?;
    let borrowed = page.replace_element(&root, layer.clone().name("donor")?.x_axis(AxisRef::X)?)?;
    let next = borrowed.element_ref(query())?;
    assert_ne!(next, root);
    assert!(borrowed.element_info(&next)?.name().is_none());
    assert!(borrowed.clone().remove_free_panels(["base"]).is_err());
    let point = borrowed.element_ref(ElementQuery::children(&next))?;
    let row = point.row_id(904);
    let before = borrowed.render_for_picking()?;
    assert!(before
        .elements()
        .iter()
        .any(|p| p.reference() == Some(&row)));
    let width = before
        .output()
        .drawn_element(&row)?
        .ink_bounds()
        .unwrap()
        .width();
    let edited = borrowed.edit_elements([row.clone()], Edit::point_size(14.)?)?;
    assert!(edited.clone().replace_free_panel("pin", &row).is_err());
    let live = edited.panel_placement(("copy", Pin::at(&row, (50., 70.))?))?;
    assert!(
        live.render()?
            .drawn_element(&row)?
            .ink_bounds()
            .unwrap()
            .width()
            > width * 2.
    );
    assert!(live.clone().replace_element(&next, layer.clone()).is_err());
    assert!(live
        .clone()
        .replace_element(&point, Element::point())
        .is_err());
    assert!(live.clone().remove_elements([next.clone()]).is_err());
    let unlinked = live.remove_free_panels(["copy"])?;
    let trained = unlinked
        .clone()
        .replace_element(&next, layer.clone())?
        .remove_free_panels(["base"])?;
    trained.render()?;
    assert!(trained.element_info(&point).is_err());
    let empty = unlinked
        .remove_elements([next])?
        .remove_free_panels(["base"])?;
    assert!(empty.elements(query())?.is_empty() && empty.data_roles()?.is_empty());
    assert!(empty.render_for_picking()?.elements().is_empty());
    let remounted = empty.replace_free_panel("pin", &layer)?;
    assert!(remounted.element_info(&point).is_err());
    remounted.render()?;
    Ok(())
}

#[test]
fn scientific_placement_frame_and_secondary_dependencies_follow_child_edits(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, SecondaryAxis},
        elements::ElementEdit,
        Layer,
    };
    let layer = Layer::new([Element::point().name("dot")?])
        .x(NumericValues::new("x", [0., 0.5, 1.]))?
        .y(NumericValues::new("y", [0., 0.5, 1.]))?;
    let page = Canvas::free()
        .size(840, 450)
        .panel_at(
            scatter().secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 1.)?)?,
            ("base", LayoutRect::pixels(5., 5., 400., 360.)?),
        )?
        .panel_placement(("data", Pin::boxed(&layer, (425., 20., 380., 310.))?))?;
    let head = page.element_ref(ElementQuery::root().panel("data".into()))?;
    let dot = page.element_ref(ElementQuery::children(&head))?;
    let tf = Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0));
    let missing = Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 1));
    assert!(page
        .clone()
        .edit_elements([dot.clone()], ElementEdit::transform(missing))
        .is_err());
    let borrowed = page.edit_elements([dot.clone()], ElementEdit::transform(tf))?;
    assert!(borrowed.clone().remove_free_panels(["base"]).is_err());
    borrowed.render()?;
    let trained = borrowed
        .replace_element(&dot, Element::point())?
        .remove_free_panels(["base"])?;
    let dot = trained.element_ref(ElementQuery::children(&head).name("dot"))?;
    assert!(trained.clone().remove_elements([dot]).is_err());
    let slots = Canvas::grid(1, 1)?.reserve(0, 0, (250., 200.))?;
    let slotted = Canvas::free()
        .size(520, 420)
        .panel_at(slots, ("slots", LayoutRect::pixels(5., 5., 400., 360.)?))?
        .panel_placement(Pin::in_slot(&layer, 0, 0)?.slot_owner("slots")?)?;
    let placed = slotted.element_ref(ElementQuery::root())?;
    assert!(slotted.clone().remove_free_panels(["slots"]).is_err());
    slotted
        .remove_elements([placed])?
        .remove_free_panels(["slots"])?
        .render()?;
    let path = PanelPath::from((0, 0)).panel_named("data");
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, &trained)?
        .panel_placement(Pin::boxed(&layer, RectRef::panel(path.clone()))?)?;
    let mounted = nested.element_ref(ElementQuery::root().panel(path))?;
    assert!(nested.remove_elements([mounted]).is_err());
    let page =
        trained.panel_placement(("dependent", Pin::boxed(&layer, RectRef::panel("data"))?))?;
    assert!(page.clone().remove_elements([head.clone()]).is_err());
    let dependent = page.element_ref(ElementQuery::root().panel("dependent".into()))?;
    let empty = page.remove_elements([head, dependent])?;
    assert!(empty.render_for_picking()?.elements().is_empty());
    Ok(())
}

#[test]
fn plot_floating_target_protects_only_its_nested_scientific_frame() -> lichtung_plot::Result<()> {
    use lichtung_plot::Layer;

    let marks = Layer::new([Element::point()])
        .x(NumericValues::new("x", [0., 2., 4.]))?
        .y(NumericValues::new("y", [0., 3., 8.]))?;
    let branch = Canvas::free()
        .size(930, 640)
        .panel_placement(("spot", Pin::boxed(marks, (140., 90., 270., 280.))?))?;
    let path = PanelPath::from("branch").panel_named("spot");
    let chart = scatter().component(Pin::boxed(
        Element::rect(0., 0., 20., 12.)?.name("badge")?,
        RectRef::panel(path.clone()),
    )?)?;
    let bounds = LayoutRect::fraction(0., 0., 0.9, 0.9)?;
    let page = Canvas::free()
        .size(1150, 790)
        .panel_at(&branch, ("branch", bounds))?
        .panel_at(&branch, ("other", bounds))?
        .panel_at(chart, ("owner", LayoutRect::fraction(0., 0., 1., 1.)?))?;
    let root = page.element_ref(ElementQuery::root().panel(path.clone()))?;
    let other =
        page.element_ref(ElementQuery::root().panel(PanelPath::from("other").panel_named("spot")))?;
    let badge = page.element_ref(ElementQuery::root().panel("owner".into()).name("badge"))?;
    let frame = page.render_for_picking()?;
    let rect = RectRef::panel(path);
    let original = frame.output().layout_report()?.rect(&rect)?;
    assert!(!frame.output().drawn_element(&badge)?.is_empty());
    assert!(page.clone().remove_elements([root.clone()]).is_err());
    let short = page.remove_elements([other])?;
    assert_eq!(short.render()?.layout_report()?.rect(&rect)?, original);
    let empty = short.remove_elements([root.clone(), badge.clone()])?;
    assert!(empty.element_info(&root).is_err() && empty.element_info(&badge).is_err());
    empty.render()?;
    Ok(())
}

#[test]
fn scientific_placement_primary_rows_keep_their_family_on_both_paths() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        data::SourceRows, elements::ElementEdit, guides::LegendPolicy, output::Format,
    };
    let plot = scatter()
        .point_color(ColorChannel::numeric(NumericValues::new(
            "signal",
            [0., 5., 20.],
        )))
        .legend(LegendPolicy::Hidden)
        .source_rows(SourceRows::new([71, 904, 28])?);
    let snapshot = plot.read_element(&plot.element_ref(LayerSlot::Primary)?)?;
    let base = plot.size(400, 300).render()?;
    let page = Canvas::free()
        .size(900, 400)
        .panel_placement(("a", Pin::boxed(&snapshot, (5., 10., 400., 300.))?))?
        .panel_placement((
            "b",
            Pin::boxed(&snapshot, (450., 10., 400., 300.))?
                .projection_from((&base, PanelPath::root())),
        ))?;
    let root = |name| page.element_ref(ElementQuery::root().panel(PanelPath::from(name)));
    let a = root("a")?;
    let b = root("b")?;
    let left = page.element_ref(ElementQuery::children(&a))?;
    let right = page.element_ref(ElementQuery::children(&b))?;
    assert!(page
        .clone()
        .remove_elements([a.clone(), right.clone()])
        .is_err());
    assert!(page
        .clone()
        .replace_element(&right, Element::point())
        .is_err());
    let old = page.render()?;
    let data = old.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(data.as_ref()).unwrap()).unwrap();
    let fills: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("circle"))
        .map(|node| node.attribute("fill").unwrap())
        .collect();
    assert_eq!(
        fills,
        ["#58749F", "#446392", "#08306B", "#58749F", "#446392", "#08306B"]
    );
    let page = page.edit_elements(
        [left.row_id(904), right.row_id(904)],
        ElementEdit::point_size(12.)?,
    )?;
    let frame = page.render_for_picking()?;
    for r in [left.row_id(904), right.row_id(904)] {
        let width = old.drawn_element(&r)?.ink_bounds().unwrap().width();
        assert!(
            frame
                .output()
                .drawn_element(&r)?
                .ink_bounds()
                .unwrap()
                .width()
                > width * 2.
        );
        assert!(frame.elements().iter().any(|p| p.reference() == Some(&r)));
    }
    let retired = page.remove_elements([a, b])?;
    assert!(retired.data_roles()?.is_empty());
    assert!(retired.render_for_picking()?.elements().is_empty());
    Ok(())
}
