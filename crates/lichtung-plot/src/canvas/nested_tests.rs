use super::*;
use crate::data::DataRole;
use crate::elements::{ElementEdit, ElementQuery, ElementRole, Layer, LayerOrder, LayerSlot};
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
fn nested_canvas_plot_access_edits_and_ancestor_identity() -> crate::Result<()> {
    let tagged = |x0: f64| -> crate::Result<_> {
        let xs = NumericValues::new("x", [x0, x0 + 1.]);
        let ys = NumericValues::new("y", [0.5, 1.5]);
        Plot::scatter(xs, ys).add(Layer::new([Element::text("t")]).name("ann")?)
    };
    let over = ("over", LayoutRect::fraction(0.2, 0.2, 0.6, 0.6)?);
    let child = Canvas::grid(1, 2)?
        .panel_span(0, 0, 1, 2, tagged(10.)?)?
        .name_panel(0, 0, "dup")?
        .panel_at(tagged(20.)?, over)?;
    let parent = Canvas::grid(1, 2)?
        .size(760, 400)
        .subgrid(0, 0, child.clone())?
        .name_panel(0, 0, "dup")?
        .subgrid(0, 1, child.clone())?
        .name_panel(0, 1, "right")?;

    let p_l = PanelPath::from("dup").panel_named("dup");
    let p_o = PanelPath::from("dup").panel_named("over");
    let p_r = PanelPath::from("right").panel_named("dup");
    let prim = |c: &Canvas, p: &PanelPath| {
        c.element_ref(
            ElementQuery::root()
                .slot(LayerSlot::Primary)
                .panel(p.clone()),
        )
    };
    let (r_l, r_o, r_r) = (
        prim(&parent, &p_l)?,
        prim(&parent, &p_o)?,
        prim(&parent, &p_r)?,
    );
    let all = parent.elements(ElementQuery::root().slot(LayerSlot::Primary))?;
    assert_eq!(
        (all.len(), &all[..3]),
        (4, &[r_l.clone(), r_o, r_r.clone()][..])
    );
    assert!(parent
        .elements(ElementQuery::root().panel("dup".into()))
        .is_err());
    assert!(prim(&parent, &PanelPath::from("dup").panel(0, 1)).is_err());
    assert!(parent.element_ref(LayerSlot::Primary).is_err() && parent.data(DataRole::X).is_err());
    assert_eq!(parent.data_roles_in(&p_l)?.len(), 2);

    let r_pts = parent.element_ref(ElementQuery::children(&r_l).role(ElementRole::Point))?;
    let right_pts = parent.element_ref(ElementQuery::children(&r_r).role(ElementRole::Point))?;
    let r_ann = parent.element_ref(ElementQuery::root().panel(p_l.clone()).name("ann"))?;
    let sz = [ElementEdit::point_size(8.)?];
    let edited = parent
        .clone()
        .edit_elements([r_pts.clone(), right_pts], sz.clone())?;
    assert_eq!(edited.element_properties(&r_pts)?.point_size()?, Some(8.));
    assert_ne!(parent.element_properties(&r_pts)?.point_size()?, Some(8.));
    assert!(parent
        .clone()
        .edit_elements([r_pts.clone(), r_ann], sz)
        .is_err());
    assert!(parent
        .clone()
        .move_elements([r_l.clone(), r_r.clone()], LayerOrder::Above)
        .is_err());

    let pick = parent.render_for_picking()?;
    let pt = pick.project_in(&p_l, (11., 1.5))?.expect("projected");
    let hits = pick.hit_test_with_radius(pt, 8.)?;
    assert!(hits
        .iter()
        .any(|h| h.element().and_then(|e| e.declaration()) == Some(&r_pts)));
    assert!(pick
        .output()
        .drawn_element_in(&p_l, &r_pts)?
        .ink_bounds()
        .is_some());

    let replaced = parent.clone().set_panel(0, 0, child)?;
    assert_ne!(
        prim(&replaced, &PanelPath::root().panel(0, 0).panel(0, 0))?,
        r_l
    );
    assert!(
        replaced.element_info(&r_l).is_err() && replaced.render()?.drawn_element(&r_pts).is_err()
    );
    assert!(replaced.element_info(&r_r).is_ok());
    Ok(())
}
