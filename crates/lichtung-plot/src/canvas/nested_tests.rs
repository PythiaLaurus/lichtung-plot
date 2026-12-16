use super::*;
use crate::elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot};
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

#[test]
fn nested_canvas_plot_access_edits_and_ancestor_identity() -> crate::Result<()> {
    let tagged = |x0: f64| {
        Plot::scatter(
            NumericValues::new("x", [x0, x0 + 1.]),
            NumericValues::new("y", [0.5, 1.5]),
        )
    };
    let over = ("over", LayoutRect::fraction(0.2, 0.2, 0.6, 0.6)?);
    let child = Canvas::grid(1, 2)?
        .panel_span(0, 0, 1, 2, tagged(10.))?
        .name_panel(0, 0, "dup")?
        .panel_at(tagged(20.), over)?;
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

    let left_pts = parent.element_ref(ElementQuery::children(&r_l).role(ElementRole::Point))?;
    let right_pts = parent.element_ref(ElementQuery::children(&r_r).role(ElementRole::Point))?;
    let edited = parent.clone().edit_elements(
        [left_pts.clone(), right_pts],
        [ElementEdit::point_size(8.)?],
    )?;
    assert_eq!(
        edited.element_properties(&left_pts)?.point_size()?,
        Some(8.)
    );
    assert_ne!(
        parent.element_properties(&left_pts)?.point_size()?,
        Some(8.)
    );

    let frozen = parent.render_for_picking()?;
    let point = frozen.project_in(&p_l, (11., 1.5))?.expect("projected");
    assert!(frozen
        .hit_test_with_radius(point, 8.)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.declaration()) == Some(&left_pts)));
    assert!(frozen
        .output()
        .drawn_element_in(&p_l, &left_pts)?
        .ink_bounds()
        .is_some());

    let replaced = parent.clone().set_panel(0, 0, child)?;
    assert_ne!(
        prim(&replaced, &PanelPath::root().panel(0, 0).panel(0, 0))?,
        r_l
    );
    assert!(replaced.element_info(&r_l).is_err());
    assert!(replaced.render()?.drawn_element(&left_pts).is_err());
    assert!(replaced.element_info(&r_r).is_ok());
    assert!(frozen
        .output()
        .drawn_element(&left_pts)?
        .ink_bounds()
        .is_some());
    Ok(())
}

#[test]
fn nested_canvas_borrows_isolate_same_name_mounts_and_drill_down() -> crate::Result<()> {
    use crate::coordinates::{Axis, AxisOptions, AxisRef, AxisValue, GridLines};
    use crate::guides::GuideHit::AxisTick as TickHit;
    use crate::layout::{InkExtent::Bounds, PaintRole::Grid, PositionComponent as P};

    let hide_y = Axis::left((0., 1.))?.options(AxisOptions::new().visible(false));
    let borrow_src = || Axis::from_panel("source", AxisRef::X);
    let src = |v| {
        let ticks = vec![(v - 3., "a".into()), (v, "b".into()), (v + 1., "c".into())];
        scatter().x_limits(v - 4., v + 4.).x_ticks(ticks)
    };
    let local_grid = scatter()
        .component(GridLines::major(&hide_y))?
        .component(GridLines::major(&borrow_src()))?;
    let child = Canvas::split([P::fraction(0.5)?], [P::fraction(0.6)?])?
        .panel(0, 0, src(4.))?
        .name_panel(0, 0, "source")?
        .panel(0, 1, local_grid)?
        .panel(1, 0, borrow_src())?
        .name_panel(1, 0, "bx")?;
    let drill = PanelPath::from("left").panel_named("source");
    let free = ("root_bx", LayoutRect::fraction(0.05, 0.88, 0.4, 0.1)?);
    let frame = Canvas::grid(2, 2)?
        .size(1200, 640)
        .subgrid(0, 0, &child)?
        .name_panel(0, 0, "left")?
        .subgrid(0, 1, &child)?
        .name_panel(0, 1, "right")?
        .panel(1, 0, src(99.))?
        .name_panel(1, 0, "source")?
        .panel(1, 1, Axis::from_panel(drill, AxisRef::X))?
        .panel_at(borrow_src(), free)?
        .render_for_picking()?;
    let (out, report) = (frame.output(), frame.output().layout_report()?);
    let check_mid = |owner: &PanelPath, expected: f64| -> crate::Result<()> {
        let s = find_node(&report.nodes()[0], owner).unwrap().children()[0].allocated();
        let hits = frame.hit_test_with_radius((s.left() + s.width() * 0.5, s.top() + 2.5), 2.0)?;
        assert!(matches!(hits.as_slice(), [h] if h.panel() == owner
            && matches!(h.guide(), Some(TickHit(t)) if t.source_index() == 1 && t.value() == Some(&AxisValue::Numeric(expected)))));
        Ok(())
    };
    for (name, col) in [("left", 0), ("right", 1)] {
        let bx = PanelPath::root().panel(0, col).panel(1, 0);
        let named = PanelPath::from(name).panel_named("bx");
        out.text_metrics_in(&named, TextTarget::tick_label(AxisRef::X, 1))?;
        check_mid(&bx, 4.0)?;
        let g = PanelPath::root().panel(0, col).panel(0, 1);
        let area = report.rect(&RectRef::plot_area(&g))?;
        let grid = report
            .paint_order()
            .iter()
            .find(|b| b.role() == Grid && b.owner() == &g);
        assert!(matches!(grid.unwrap().ink(), Bounds(r)
            if (r.left() - (area.left() + area.width() * 0.125)).abs() <= 1.0
            && (r.left() + r.width() - (area.left() + area.width() * 0.625)).abs() <= 1.0));
    }
    check_mid(&PanelPath::root().panel(1, 1), 4.0)?;
    check_mid(&PanelPath::root().free_panel(0), 99.0)?;
    Ok(())
}

#[test]
fn nested_reserved_slot_ownership_theme_and_non_coverage() -> crate::Result<()> {
    use crate::composition::Placement;
    use crate::layout::GridCellState;
    let preps = || crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    let plot = scatter();
    let bad_at = Placement::at(&plot, (0., 0.))?;
    assert!(RectRef::panel("results").slot_owner("results").is_err());
    assert!(bad_at.slot_owner("results").is_err());

    let child = Canvas::grid(2, 2)?
        .default_theme(Theme::nature())
        .panel(0, 0, &plot)?
        .reserve(0, 1, ReservedSlot::at_least(120., 160.)?.span(2, 1)?)?;
    let root = Canvas::grid(1, 2)?
        .subgrid(0, 0, &child)?
        .name_panel(0, 0, "results")?
        .reserve(0, 1, ReservedSlot::at_least(120., 80.)?)?
        .size(640, 400);
    let owned = Placement::in_slot(&plot, 0, 1)?.slot_owner("results")?;

    // specs/03: child default_theme never beats parent effective theme (incl. implicit Publication).
    assert_eq!(collect_canvas_nodes(&root)?[1].effective_theme, None);
    assert_eq!(root.resolve_slot_placement_theme(&owned)?, None);
    let (pub_t, sci_t, chi_t) = (Theme::publication(), Theme::science(), Theme::chi());
    let pub_r = root.clone().theme(pub_t.clone());
    assert_eq!(pub_r.resolve_slot_placement_theme(&owned)?, Some(&pub_t));
    let sci_r = root.clone().default_theme(sci_t.clone());
    assert_eq!(sci_r.resolve_slot_placement_theme(&owned)?, Some(&sci_t));
    let exp = Canvas::grid(1, 1)?
        .subgrid(0, 0, child.theme(chi_t.clone()))?
        .name_panel(0, 0, "results")?;
    assert_eq!(exp.resolve_slot_placement_theme(&owned)?, Some(&chi_t));

    let mut editable = root.clone();
    for (r, c, o) in [(1, 1, "results"), (1, 0, "results"), (0, 1, "missing")] {
        let bad = Placement::in_slot(&plot, r, c)?.slot_owner(o)?;
        assert!(editable.place_panel_placement(bad).is_err());
    }
    assert!(editable.slot_placements().is_empty());

    let before = preps();
    editable.place_panel_placement(owned.clone())?;
    let out = editable.render()?;
    assert_eq!(preps() - before, 2);
    let report = out.layout_report()?;
    let child_rect = report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?;
    let canon = RectRef::slot(0, 1).slot_owner((0, 0))?;
    assert_eq!(report.rect(&canon)?, child_rect);
    assert_ne!(child_rect, report.rect(&RectRef::slot(0, 1))?);
    assert_eq!(report.grid_cells()[1].state(), GridCellState::Reserved);
    assert!(!report.grid_cells()[1].slot().unwrap().is_filled());
    for (r, c) in [(1, 1), (1, 0)] {
        let bad_ref = RectRef::slot(r, c).slot_owner("results")?;
        assert!(report.rect(&bad_ref).is_err());
    }
    let bnd = owned.at_boundary(report.boundaries()[0].clone());
    assert!(editable.place_panel_placement(bnd).is_err());
    Ok(())
}

#[test]
fn nested_canvas_shorthand_rejects_outer_name_fallback() -> crate::Result<()> {
    use crate::coordinates::{Axis, AxisRef};
    use crate::errors::DiagnosticKind;
    let child = Canvas::grid(1, 1)?.panel(0, 0, Axis::from_panel("outer_only", AxisRef::X))?;
    let error = Canvas::grid(1, 2)?
        .panel(0, 0, scatter())?
        .name_panel(0, 0, "outer_only")?
        .subgrid(0, 1, child)?
        .preflight()
        .unwrap_err();
    assert!(error
        .diagnostic()
        .is_some_and(|diagnostic| matches!(diagnostic.kind(), DiagnosticKind::UnknownKey { .. })));
    Ok(())
}

#[test]
fn nested_canvas_fixed_and_frozen_keep_prefix_sizing_and_isolation() -> crate::Result<()> {
    use crate::composition::{ImageAsset, PanelImage};
    let ratio = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="40" height="20"/></svg>"#,
    )?;
    let frozen = scatter().size(180, 120).render()?;
    let preps = || crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    let before = preps();
    let img = PanelImage::new(&ratio).size(30.0, 15.0);
    let child = Canvas::split([crate::layout::PositionComponent::px(100.0)?], [])?
        .panel(0, 0, &ratio)?
        .panel(0, 1, &frozen)?
        .name_panel(0, 1, "frozen")?
        .panel_at(img, LayoutRect::fraction(0.5, 0.0, 0.5, 1.0)?)?;
    let pick = Canvas::grid(1, 2)?
        .panel(0, 0, scatter())?
        .subgrid(0, 1, child)?
        .name_panel(0, 1, "sub")?
        .width(560)
        .render_for_picking()?;
    assert_eq!(preps() - before, 1);
    let report = pick.output().layout_report()?;
    let over = PanelPath::root().panel(0, 1).free_panel(0);
    let frame = find_node(&report.nodes()[0], &over).unwrap().children()[0].allocated();
    assert!(frame.left() > 120.0 && (frame.width(), frame.height()) == (30.0, 15.0));
    let fpath = PanelPath::from("sub").panel_named("frozen");
    let fr = report.rect(&RectRef::panel(&fpath))?;
    assert!(report.rect(&RectRef::plot_area(&fpath)).is_err());
    assert!(pick.project_in(&fpath, (1.0, 0.5)).is_err());
    let pt = (fr.left() + fr.width() / 2.0, fr.top() + fr.height() / 2.0);
    assert!(pick.hit_test_with_radius(pt, 12.0)?.is_empty());
    let order = report.paint_order();
    let pos = |p: &PanelPath| order.iter().position(|b| b.owner() == p).unwrap();
    assert!(pos(&PanelPath::root().panel(0, 1).panel(0, 1)) < pos(&over));
    let leaf = Canvas::grid(1, 1)?.panel(0, 0, &ratio)?;
    let px = LayoutRect::pixels(10.0, 10.0, 160.0, 90.0)?;
    Canvas::free().panel_at(leaf, px)?.preflight()?;
    Ok(())
}
