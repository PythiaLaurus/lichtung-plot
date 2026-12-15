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

fn find_node<'a>(node: &'a LayoutNode, owner: &PanelPath) -> Option<&'a LayoutNode> {
    if node.owner() == owner {
        return Some(node);
    }
    node.children()
        .iter()
        .find_map(|child| find_node(child, owner))
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one nested Canvas prefix regression checks report, text, picking and clipping together"
)]
fn nested_canvas_keeps_full_prefixes_and_parent_coordinates() -> crate::Result<()> {
    let red = Color::rgb(220, 30, 30);
    let geometry = Element::segment(0., 0., 20., 0.)
        .unwrap()
        .stroke(Stroke::new(red, 2.).unwrap());
    let child = Canvas::grid(2, 3)
        .unwrap()
        .panel_span(0, 0, 1, 3, scatter())
        .unwrap()
        .name_panel(0, 0, "plot")
        .unwrap()
        .panel(1, 0, TextPanel::new("Note", "Nested body")?)
        .unwrap()
        .name_panel(1, 0, "note")
        .unwrap()
        .panel(1, 1, geometry)
        .unwrap()
        .name_panel(1, 1, "mark")
        .unwrap()
        .reserve(1, 2, ReservedSlot::at_least(40.0, 20.0)?)
        .unwrap()
        .panel_at(
            scatter(),
            ("over", LayoutRect::fraction(0.2, 0.2, 0.5, 0.5)?),
        )
        .unwrap()
        .title("Child");
    let parent = Canvas::grid(1, 1)
        .unwrap()
        .subgrid(0, 0, child)
        .unwrap()
        .name_panel(0, 0, "outer")
        .unwrap()
        .size(640, 480);
    let report = parent.layout_report()?;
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
    let mark_path = canonical_outer.panel(1, 1);
    assert!(find_node(&report.nodes()[0], &mark_path).is_some());

    let over_alias = outer.clone().panel_named("over");
    let canonical_over = PanelPath::root().panel(0, 0).free_panel(0);
    assert_eq!(
        report.rect(&RectRef::panel(&over_alias))?,
        report.rect(&RectRef::panel(&canonical_over))?
    );
    let batches = report.paint_order();
    let child_plot = PanelPath::root().panel(0, 0).panel(0, 0);
    let grid_plot_last = batches
        .iter()
        .rposition(|batch| batch.owner() == &child_plot)
        .expect("nested grid plot batches");
    let free_plot_first = batches
        .iter()
        .position(|batch| batch.owner() == &canonical_over)
        .expect("nested free plot batches");
    assert!(grid_plot_last < free_plot_first);
    let free_batches: Vec<_> = batches
        .iter()
        .filter(|batch| batch.owner() == &canonical_over)
        .collect();
    assert!(free_batches.iter().any(|batch| batch.clips().len() >= 2));

    let out = parent.render()?;
    let title = out.text_metrics_in(&outer, TextTarget::title())?;
    assert!(title.page_ink_bounds().is_some());
    let note_path = outer.clone().panel_named("note");
    let body = out.text_metrics_in(&note_path, TextTarget::text_panel_body())?;
    assert!(body.page_ink_bounds().is_some());
    let tick = out.text_metrics_in(&plot, TextTarget::tick_label(AxisRef::X, 0))?;
    assert!(tick.page_ink_bounds().is_some());

    let pick = parent.render_for_picking()?;
    let point = pick.project_in(&plot, (1.0, 0.5))?.expect("projected");
    assert_eq!(pick.project_in(&plot, (1.0, 0.5))?, Some(point));
    assert!(matches!(
        pick.unproject_in(&plot, point)?,
        crate::coordinates::Inverse2D::Unique(_)
    ));
    assert!(point.0 >= panel.left() && point.0 <= panel.left() + panel.width());
    assert!(point.1 >= panel.top() && point.1 <= panel.top() + panel.height());
    let hits = pick.hit_test_with_radius(point, 12.0)?;
    assert!(hits.iter().any(|hit| hit.panel() == &child_plot));
    assert!(pick.axis_kinds(Some(&plot))? == pick.axis_kinds(Some(&child_plot))?);
    Ok(())
}

#[test]
fn nested_canvas_measures_in_parent_content_box_and_fraction() -> crate::Result<()> {
    let child = Canvas::grid(1, 1)
        .unwrap()
        .panel(0, 0, scatter())
        .unwrap()
        .size(800, 600);
    let parent = Canvas::grid(1, 1).unwrap().subgrid(0, 0, child).unwrap();
    let natural = parent.render()?;
    assert!(natural.width() < 800.0 && natural.height() < 600.0);

    let text_panel = TextPanel::new(
        "Note",
        "Wrapping text that reflows when the nested canvas receives a narrow parent cell width and therefore consumes more vertical rows than it does at a wide width.",
    )?;
    let wrapped = Canvas::grid(1, 1).unwrap().panel(0, 0, text_panel).unwrap();
    let narrow = Canvas::grid(1, 1)
        .unwrap()
        .subgrid(0, 0, wrapped.clone())
        .unwrap()
        .width(320)
        .render()?;
    let wide = Canvas::grid(1, 1)
        .unwrap()
        .subgrid(0, 0, wrapped)
        .unwrap()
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

    let too_small = Canvas::free()
        .size(400, 300)
        .panel_at(scatter(), LayoutRect::pixels(10.0, 10.0, 40.0, 40.0)?)?;
    assert!(too_small.preflight().is_err());
    Ok(())
}

#[test]
fn nested_canvas_prepares_each_registered_plot_once() -> crate::Result<()> {
    let child = Canvas::grid(1, 1).unwrap().panel(0, 0, scatter()).unwrap();
    let parent = Canvas::grid(1, 1)
        .unwrap()
        .subgrid(0, 0, child)
        .unwrap()
        .size(400, 300);
    let before = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    parent.preflight()?;
    let after = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    assert_eq!(after - before, 1);
    Ok(())
}
