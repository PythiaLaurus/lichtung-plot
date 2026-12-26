use lichtung_plot::{
    composition::Placement as Pin,
    coordinates::AxisRef,
    elements::{ElementQuery, LayerSlot},
    layout::{LayoutRect, LayoutRole, PanelOrder, PanelPath, PlacePoint, RectRef},
    Canvas, Element, Layer, NumericValues, Plot, Text,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0., 0.5, 1.]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

#[test]
fn free_and_grid_panels_cannot_claim_the_same_address() -> lichtung_plot::Result<()> {
    let mut sheet = Canvas::grid(1, 1)?
        .panel(0, 0, scatter())?
        .name_panel(0, 0, "data")?;
    let bounds = LayoutRect::fraction(0., 0., 1., 1.)?;
    let error = sheet
        .place_panel_at(Text::new("note"), ("data", bounds))
        .unwrap_err();
    assert!(error.to_string().contains("already belongs to anchor"));
    let name = sheet.place_panel_at(Text::new("note"), ("label", bounds))?;
    let frame = sheet.render_for_picking()?;
    assert_eq!(
        frame.project_in(&"data".into(), (0.5, 0.5))?.unwrap(),
        frame.project_in(&(0, 0).into(), (0.5, 0.5))?.unwrap()
    );
    let report = frame.output().layout_report()?;
    assert_eq!(
        report.rect(&RectRef::panel(name))?,
        report.rect(&RectRef::panel("label"))?
    );
    Ok(())
}

#[test]
fn fractional_free_panel_starts_below_the_page_title() -> lichtung_plot::Result<()> {
    let out = Canvas::free()
        .size(480, 320)
        .title("Inset")
        .panel_at(scatter(), ("chart", LayoutRect::fraction(0., 0., 1., 1.)?))?
        .render()?;
    let report = out.layout_report()?;
    let panel = report.rect(&RectRef::panel("chart"))?;
    let title = report.nodes()[0]
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::Title)
        .unwrap()
        .allocated();
    assert!(title.height() > 0.);
    assert!(panel.top() >= title.top() + title.height() - 1e-6);
    assert!(panel.top() + panel.height() <= 320. && panel.height() > 0.);
    Ok(())
}

#[test]
fn moving_a_panel_changes_which_overlapping_point_is_picked() -> lichtung_plot::Result<()> {
    let bounds = LayoutRect::fraction(0., 0., 1., 1.)?;
    let mut sheet = Canvas::free().size(360, 260);
    let first = sheet.place_panel_at(scatter(), ("first", bounds))?;
    let second = sheet.place_panel_at(scatter(), ("second", bounds))?;
    let owner = sheet.element_ref(
        ElementQuery::root()
            .panel(first.clone())
            .slot(LayerSlot::Primary),
    )?;
    let before = sheet.render_for_picking()?;
    let center = before.project_in(&first, (0.5, 0.5))?.unwrap();
    assert_eq!(before.hit_test(center)?[0].panel(), &second);
    let reordered = sheet.move_free_panels(["first"], PanelOrder::Above)?;
    reordered.element_info(&owner)?;
    let after = reordered.render_for_picking()?;
    assert_eq!(after.project_in(&"first".into(), (0.5, 0.5))?, Some(center));
    assert_eq!(before.hit_test(center)?[0].panel(), &second);
    assert_eq!(after.hit_test(center)?[0].panel(), &first);
    Ok(())
}

#[test]
fn reusing_a_name_does_not_reactivate_deleted_element_handles() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0., 0., 1., 1.)?;
    let mut page = Canvas::free();
    let removed = page.place_panel_at(scatter(), ("plot", rect))?;
    let query = || {
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel("plot".into())
    };
    let old = page.element_ref(query())?;
    let mut next = page.remove_free_panels(["plot"])?;
    let inserted = next.place_panel_at(scatter(), ("plot", rect))?;
    assert_ne!(removed, inserted);
    next.element_info(&next.element_ref(query())?)?;
    assert!(next.element_info(&old).is_err());
    let frame = next.render_for_picking()?;
    let at = frame.project_in(&inserted, (0.5, 0.5))?.unwrap();
    assert_eq!(frame.hit_test(at)?[0].panel(), &inserted);
    assert!(frame.project_in(&removed, (0.5, 0.5)).is_err());
    Ok(())
}

#[test]
fn a_slot_depends_on_the_chart_only_when_it_borrows_an_axis() -> lichtung_plot::Result<()> {
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [1.]))?
        .y(NumericValues::new("y", [2.]))?;
    let page = Canvas::grid(1, 1)?.reserve(0, 0, (320., 200.))?.panel_at(
        scatter(),
        ("chart", LayoutRect::pixels(30., 30., 360., 300.)?),
    )?;
    let slot = Pin::in_slot(&layer, 0, 0)?;
    page.clone()
        .panel_placement(slot.clone())?
        .remove_free_panels(["chart"])?
        .preflight()?;
    let borrowed = page.panel_placement(slot.y_axis(AxisRef::Y)?)?;
    let Err(error) = borrowed.remove_free_panels(["chart"]) else {
        panic!("removed the donor of a borrowed axis")
    };
    assert!(error
        .to_string()
        .contains("required by implicit unique-panel projection"));
    Ok(())
}

#[test]
fn hidden_shared_legend_does_not_invoke_the_color_formatter() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::{CanvasLegendPolicy, Legend, LegendContent, LegendGroup},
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
    canvas.clone().render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    canvas.legend_policy(CanvasLegendPolicy::Shared).render()?;
    assert!(calls.load(Ordering::SeqCst) > 0);
    Ok(())
}

#[test]
fn implicit_projection_ignores_an_axisless_drawing() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::pixels(0., 0., 440., 360.)?;
    let page = Canvas::free()
        .size(540, 430)
        .panel_at(Plot::drawing(), ("paper", rect))?
        .panel_at(scatter(), ("source", rect))?
        .panel_at(Element::text("pin"), PlacePoint::project((1., 0.5))?)?;
    let projection = |page: &Canvas| -> lichtung_plot::Result<_> {
        let frame = page.render_for_picking()?;
        let pos = frame.project_in(&"source".into(), (1., 0.5))?.unwrap();
        let text = frame
            .elements()
            .iter()
            .find(|e| e.role() == lichtung_plot::elements::ElementRole::Text)
            .unwrap()
            .visible_bounds()
            .unwrap();
        assert!((pos.1 - text.top()).abs() < 1. / 1024.);
        Ok((pos, text.left()))
    };
    let before = projection(&page)?;
    let Err(error) = page.clone().remove_free_panels(["source"]) else {
        panic!("removed the only projection")
    };
    assert!(error
        .to_string()
        .contains("implicit unique-panel projection"));
    assert_eq!(projection(&page.remove_free_panels(["paper"])?)?, before);
    Ok(())
}

#[test]
fn plot_floating_target_protects_only_its_nested_scientific_frame() -> lichtung_plot::Result<()> {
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
    let root = page.element_ref(ElementQuery::root().panel(path))?;
    let other =
        page.element_ref(ElementQuery::root().panel(PanelPath::from("other").panel_named("spot")))?;
    let Err(error) = page.clone().remove_elements([root.clone()]) else {
        panic!("removed a nested placement target")
    };
    assert!(error.to_string().contains("required by a placement target"));
    let edited = page.remove_elements([other.clone()])?;
    edited.element_info(&root)?;
    assert!(edited.element_info(&other).is_err());
    edited.preflight()?;
    Ok(())
}
