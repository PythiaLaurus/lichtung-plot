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
    assert!(reserved.rect_ref().is_none());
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

#[test]
fn nested_canvas_axes_and_gridlines_isolate_repeated_mounts_and_drill_down() -> crate::Result<()> {
    use crate::coordinates::{
        Axis, AxisOptions, AxisRef, AxisScale, AxisSide, AxisTick, AxisValue, GridLines,
        MinorTicks, SecondaryAxis, TickGeneration, TickPositions, UnitTransform,
    };
    use crate::guides::GuideHit;
    use crate::layout::{InkExtent, PaintRole, PositionComponent as P};
    use std::sync::{Arc, Mutex};

    let scopes = Arc::new(Mutex::new(Vec::new()));
    let scopes_cb = Arc::clone(&scopes);
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let src = scatter()
        .x_limits(1., 16.)
        .x_scale(AxisScale::function(|x| Ok(x.sqrt()), |s| Ok(s * s)))
        .x_ticks(vec![(1., "1".into()), (4., "4".into()), (16., "16".into())])
        .x_minor_ticks(MinorTicks::positions([9.])?)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(10., 0.)?)?
                .ticks(vec![AxisTick::new(10., "10u"), AxisTick::new(160., "160u")]),
        )?;
    let hide_y = Axis::left((0., 1.))?.options(AxisOptions::new().visible(false));
    let sa = Axis::bottom((0., 10.))?.options(AxisOptions::new().generation(
        TickGeneration::function(move |ctx| {
            scopes_cb.lock().unwrap().push(format!("{:?}", ctx.owner()));
            Ok(TickPositions::Data(vec![0., 10.]))
        }),
    ));
    let local_grid = scatter()
        .component(GridLines::major(&hide_y))?
        .component(GridLines::minor(&Axis::from_panel("source", AxisRef::X)))?;
    let child = Canvas::split([P::fraction(0.5)?], [P::fraction(0.65)?])?
        .size(999, 888)
        .panel(0, 0, src)?
        .name_panel(0, 0, "source")?
        .panel(0, 1, local_grid)?
        .panel(1, 0, Axis::from_panel("source", AxisRef::X))?
        .name_panel(1, 0, "bx")?
        .panel_at(sa, ("sa", LayoutRect::fraction(0.55, 0.72, 0.4, 0.25)?))?;
    let cross_grid =
        scatter()
            .component(GridLines::major(&hide_y))?
            .component(GridLines::major(&Axis::from_panel(
                PanelPath::from("left").panel_named("source"),
                AxisRef::X,
            )))?;
    let frame = Canvas::grid(2, 2)?
        .size(1440, 720)
        .subgrid(0, 0, &child)?
        .name_panel(0, 0, "left")?
        .subgrid(0, 1, &child)?
        .name_panel(0, 1, "right")?
        .panel(1, 0, scatter().x_limits(100., 200.))?
        .name_panel(1, 0, "source")?
        .panel(1, 1, cross_grid)?
        .panel_at(
            Axis::from_panel(PanelPath::from("right").panel_named("source"), top.clone()),
            ("csec", LayoutRect::fraction(0.55, 0.85, 0.4, 0.12)?),
        )?
        .render_for_picking()?;
    let seen = scopes.lock().unwrap();
    assert!(
        seen.iter().any(|s| s.contains("canvas-1-"))
            && seen.iter().any(|s| s.contains("canvas-2-"))
    );
    let (out, report) = (frame.output(), frame.output().layout_report()?);
    let has_grid = |o: &PanelPath| {
        report.paint_order().iter().any(|b| {
            b.role() == PaintRole::Grid && b.owner() == o && matches!(b.ink(), InkExtent::Bounds(_))
        })
    };
    for (name, col) in [("left", 0), ("right", 1)] {
        let bx = PanelPath::root().panel(0, col).panel(1, 0);
        assert!(out
            .text_metrics_in(
                &PanelPath::from(name).panel_named("bx"),
                TextTarget::tick_label(AxisRef::X, 1)
            )?
            .page_ink_bounds()
            .is_some());
        let s = find_node(&report.nodes()[0], &bx).unwrap().children()[0].allocated();
        let hits = frame.hit_test_with_radius((s.left() + s.width() / 3., s.top() + 2.5), 2.0)?;
        assert!(
            matches!(hits.as_slice(), [h] if h.panel() == &bx && matches!(h.guide(), Some(GuideHit::AxisTick(t)) if t.source_index() == 1 && t.value() == Some(&AxisValue::Numeric(4.0))))
        );
        assert!(has_grid(&PanelPath::root().panel(0, col).panel(0, 1)));
    }
    let csec = PanelPath::root().free_panel(0);
    let cs = find_node(&report.nodes()[0], &csec).unwrap().children()[0].allocated();
    let hits = frame.hit_test_with_radius((cs.left() + cs.width(), cs.top() - 2.5), 2.5)?;
    assert!(
        matches!(hits.as_slice(), [h] if h.panel() == &csec && matches!(h.guide(), Some(GuideHit::AxisTick(t)) if t.axis() == &top && t.value() == Some(&AxisValue::Numeric(160.0))))
    );
    assert!(has_grid(&PanelPath::root().panel(1, 1)));
    Ok(())
}

#[test]
fn nested_canvas_axes_reject_outer_fallback_covered_cells_and_invalid_paths() -> crate::Result<()> {
    use crate::coordinates::{Axis, AxisOptions, AxisRef, GridLines, TickGeneration};
    use crate::layout::FacetCell;

    let err_of = |c: Canvas| c.preflight().unwrap_err().to_string();
    let sub = Canvas::grid(1, 1)?
        .panel(0, 0, scatter())?
        .name_panel(0, 0, "src")?;
    let e = err_of(
        Canvas::grid(1, 2)?
            .panel(0, 0, scatter())?
            .name_panel(0, 0, "outer_only")?
            .subgrid(
                0,
                1,
                Canvas::grid(1, 1)?.panel(0, 0, Axis::from_panel("outer_only", AxisRef::X))?,
            )?,
    );
    assert!(e.contains("(0, 1) / (0, 0)"), "{e}");
    let covered = Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, scatter())?
        .panel(1, 0, Axis::from_panel((0, 1), AxisRef::X))?;
    let e = err_of(Canvas::grid(1, 1)?.subgrid(0, 0, covered)?);
    assert!(
        e.contains("covered") && e.contains("(0, 0) / (1, 0)"),
        "{e}"
    );
    for (path, needle) in [
        (PanelPath::root().panel(0, 1).panel_named("src"), "covered"),
        (PanelPath::from("sub"), "placed Plot"),
        (PanelPath::from("leaf").panel(0, 0), "nested Canvas"),
        (
            PanelPath::from("sub")
                .panel_named("src")
                .facet(FacetCell::single("a")),
            "subpaths",
        ),
    ] {
        let e = err_of(
            Canvas::grid(2, 2)?
                .subgrid_span(0, 0, 1, 2, &sub)?
                .name_panel(0, 0, "sub")?
                .panel(1, 0, scatter())?
                .name_panel(1, 0, "leaf")?
                .panel(1, 1, Axis::from_panel(path, AxisRef::X))?,
        );
        assert!(e.contains(needle), "{e}");
    }
    let hidden_minor =
        Axis::from_panel("src", AxisRef::X).options(AxisOptions::new().visible(false));
    let bad_grid = Canvas::grid(1, 2)?
        .panel(0, 0, scatter())?
        .name_panel(0, 0, "src")?
        .panel(0, 1, scatter().component(GridLines::minor(&hidden_minor))?)?;
    let e = err_of(Canvas::grid(1, 1)?.subgrid(0, 0, bad_grid)?);
    assert!(
        e.contains("minor ticks") && e.contains("(0, 0) / (0, 1)"),
        "{e}"
    );
    let bad_ax = Axis::bottom((0., 10.))?.options(AxisOptions::new().generation(
        TickGeneration::function(|_| Err(crate::Error::Data("boom".into()))),
    ));
    let e = err_of(
        Canvas::grid(1, 2)?
            .size(640, 240)
            .panel(0, 0, scatter())?
            .subgrid(0, 1, Canvas::grid(1, 1)?.panel(0, 0, bad_ax)?)?,
    );
    assert!(e.contains("(0, 1) / (0, 0)") && e.contains("boom"), "{e}");
    Ok(())
}
