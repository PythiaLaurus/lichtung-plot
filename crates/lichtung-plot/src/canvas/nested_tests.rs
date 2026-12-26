use super::*;
use crate::elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot};
use crate::guides::{Legend, LegendEntry, LegendGroup, LegendSymbol};
use crate::layout::{
    GridGap, Insets, LayoutNode, LayoutRect, LayoutRole, PanelPath, RectRef, ReservedSlot,
    TextPanel,
};
use crate::style::Stroke;
use crate::{
    CategoryValues, Color, Element, NumericFormat, NumericValues, Plot, TextTarget, Theme,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn scatter() -> Plot<crate::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0.0, 1.0, 2.0]),
        NumericValues::new("y", [0.5, 0.5, 0.5]),
    )
}

fn nested_child() -> crate::Result<Canvas> {
    let geometry =
        Element::segment_xy(0., 0., 20., 0.)?.stroke(Stroke::new(Color::rgb(220, 30, 30), 2.)?);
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
    let crate::coordinates::Inverse2D::Unique(recovered) = pick.unproject_in(&plot, point)? else {
        panic!("expected a unique inverse in the child plot");
    };
    let [x, y] = recovered.as_numeric().unwrap();
    assert!((x - 1.).abs() < 1e-8 && (y - 0.5).abs() < 1e-8);
    assert!(point.0 >= panel.left() && point.0 <= panel.left() + panel.width());
    assert!(point.1 >= panel.top() && point.1 <= panel.top() + panel.height());
    let child_plot = PanelPath::root().panel(0, 0).panel(0, 0);
    let hits = pick.hit_test(point)?;
    assert!(hits.iter().any(|hit| hit.panel() == &child_plot
        && hit.element().and_then(|m| m.data_position()?.as_numeric()) == Some([1., 0.5])));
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
    let allocation = fraction
        .layout_report()?
        .rect(&RectRef::panel(PanelPath::root().free_panel(0)))?;
    assert!((allocation.width() - fraction.width() * 0.3).abs() < 0.01);
    assert!((allocation.width() - child_natural.width()).abs() <= 1.);
    Ok(())
}

#[test]
fn nested_canvas_prepares_each_registered_plot_once() -> crate::Result<()> {
    let x = NumericValues::new("x", [1., 2., 3.]);
    let grid = Plot::matrix_pairs(vec![x.clone(), NumericValues::new("y", [2.; 3])], vec![x]);
    let child = Canvas::grid(1, 2)?
        .panel(0, 0, scatter())?
        .panel(0, 1, &grid)?;
    let parent = Canvas::grid(1, 2)?
        .subgrid(0, 0, child)?
        .panel(0, 1, grid)?
        .size(1800, 600);
    let before = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    parent.preflight()?;
    let after = crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    assert_eq!(after - before, 3);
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
    assert_ne!(r_l, r_o);
    assert!(parent.elements(ElementQuery::root()).is_err());
    assert!(parent
        .elements(ElementQuery::root().panel("dup".into()))?
        .is_empty());
    assert!(prim(&parent, &PanelPath::from("dup").panel(0, 1)).is_err());

    let left_pts = parent.element_ref(ElementQuery::children(&r_l).role(ElementRole::Point))?;
    let right_pts = parent.element_ref(ElementQuery::children(&r_r).role(ElementRole::Point))?;
    let edited = parent.clone().edit_elements(
        [left_pts.clone(), right_pts.clone()],
        [ElementEdit::point_size(8.)?],
    )?;
    assert_eq!(
        edited.element_properties(&left_pts)?.point_size()?,
        Some(8.)
    );
    assert_eq!(
        edited.element_properties(&right_pts)?.point_size()?,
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
fn nested_local_element_refs_do_not_cross_replaced_or_fresh_parents() -> crate::Result<()> {
    let inner = Element::group([Element::text("signal")]).layout(crate::layout::BadgeLayout)?;
    let child = Canvas::grid(1, 2)?
        .panel(0, 0, Element::text("station"))?
        .panel(
            0,
            1,
            Element::group([inner]).layout(crate::layout::BadgeLayout)?,
        )?;
    let mount = || Canvas::grid(1, 1)?.size(640, 240).panel(0, 0, &child);
    let page = mount()?;
    let original = page.render_for_picking()?;
    let remounted = page.clone().set_panel(0, 0, &child)?;
    let replaced = remounted.render_for_picking()?;
    let fresh = mount()?.render_for_picking()?;
    for column in 0..2 {
        let panel = PanelPath::from((0, 0)).panel(0, column);
        let root = page.element_ref(ElementQuery::root().panel(panel.clone()))?;
        let old = if root.role() == ElementRole::Group {
            let group = page.element_ref(ElementQuery::children(&root))?;
            let leaf = page.element_ref(ElementQuery::children(&group).role(ElementRole::Text))?;
            let token = crate::operation::CancelToken::new();
            let options = crate::operation::OperationOptions::default().cancellation(token.clone());
            let cancelled = crate::operation::run(&options, || {
                token.cancel();
                page.element_info(&leaf)
            });
            assert!(matches!(cancelled, Err(crate::Error::Cancelled)));
            let info = page.element_info(&leaf)?;
            assert_eq!(info.parent(), Some(&group));
            assert_eq!(
                page.element_info(info.parent().unwrap())?.parent(),
                Some(&root)
            );
            assert!(remounted.read_element(&leaf).is_err());
            assert_eq!(info.attachment(), crate::elements::ElementAttachment::Panel);
            assert!(!original.output().drawn_element(&root)?.is_empty());
            leaf
        } else {
            root
        };
        assert!(original
            .elements()
            .iter()
            .any(|e| e.reference() == Some(&old)));
        assert!(!original.output().text_metrics(&old)?.lines().is_empty());
        assert!(!original.output().text_outline(&old)?.is_empty());
        assert!(!original.output().drawn_element(&old)?.is_empty());
        assert!(replaced.output().text_metrics(&old).is_err());
        assert!(replaced.output().drawn_element(&old).is_err());
        assert!(fresh.output().text_metrics(&old).is_err());
        assert!(fresh.output().drawn_element(&old).is_err());
    }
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
    let child = |v| -> crate::Result<_> {
        Canvas::split([P::fraction(0.5)?], [P::fraction(0.6)?])?
            .panel(0, 0, src(v))?
            .name_panel(0, 0, "source")?
            .panel(0, 1, local_grid.clone())?
            .panel(1, 0, borrow_src())?
            .name_panel(1, 0, "bx")
    };
    let drill = PanelPath::from("left").panel_named("source");
    let free = ("root_bx", LayoutRect::fraction(0.05, 0.88, 0.4, 0.1)?);
    let frame = Canvas::grid(2, 2)?
        .size(1200, 640)
        .subgrid(0, 0, child(4.)?)?
        .name_panel(0, 0, "left")?
        .subgrid(0, 1, child(14.)?)?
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
    for (name, col, value) in [("left", 0, 4.), ("right", 1, 14.)] {
        let bx = PanelPath::root().panel(0, col).panel(1, 0);
        let named = PanelPath::from(name).panel_named("bx");
        out.text_metrics_in(&named, TextTarget::tick_label(AxisRef::X, 1))?;
        check_mid(&bx, value)?;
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
    assert!(!editable.has_free_placements());

    let before = preps();
    let _ = editable.place_panel_placement(owned.clone())?;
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

fn counting_key(calls: &Arc<AtomicUsize>) -> LegendSymbol {
    let seen = calls.clone();
    LegendSymbol::build(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Element::segment_xy(0., 0., 8., 0.)?.stroke(Stroke::new(Color::rgb(20, 40, 80), 2.)?))
    })
}

#[test]
fn nested_placement_targets_use_each_mount_content_box() -> crate::Result<()> {
    use crate::composition::{ObjectFit, Placement};
    use crate::layout::Length;
    let child_padding = Insets::zero().left(Length::px(18.)?).top(Length::px(9.)?);
    let child_comp = Theme::publication()
        .composition()
        .clone()
        .root_padding(child_padding)?;
    let child_theme = Theme::publication()
        .customize()
        .composition(child_comp)
        .build()?;
    let parent_comp = Theme::publication()
        .composition()
        .clone()
        .root_padding(Insets::zero())?;
    let parent_theme = Theme::publication()
        .customize()
        .composition(parent_comp)
        .build()?;
    let red = color_box("#ff0000")?;
    let child = Canvas::grid(1, 1)?
        .theme(child_theme)
        .panel(0, 0, scatter())?
        .panel_placement(Placement::boxed(&red, (7., 5., 10., 10.))?.fit(ObjectFit::Fill))?;
    let parent = Canvas::free()
        .size(760, 300)
        .theme(parent_theme)
        .panel_at(&child, LayoutRect::pixels(30., 20., 260., 190.)?)?
        .panel_at(&child, LayoutRect::pixels(400., 20., 260., 190.)?)?;
    let out = parent.render()?;
    let pixels = out.pixels()?;
    for left in [30., 400.] {
        assert_eq!(
            pixel(&pixels, left + 18. + 7. + 2., 20. + 9. + 5. + 2.),
            [255, 0, 0, 255]
        );
    }
    assert_ne!(
        pixel(&pixels, 30. + 7. + 2., 20. + 5. + 2.),
        [255, 0, 0, 255]
    );
    Ok(())
}

#[test]
fn nested_authored_guides_evaluate_callbacks_once() -> crate::Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let group = LegendGroup::entries([LegendEntry::new("nested key", counting_key(&calls))])?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, group)?;
    let out = Canvas::grid(1, 2)?
        .subgrid(0, 0, &child)?
        .subgrid(0, 1, child)?
        .render()?;
    let labels = out.encode(crate::output::Format::svg().preserve_text(true))?;
    assert_eq!(
        String::from_utf8_lossy(&labels)
            .matches(">nested key</text>")
            .count(),
        2
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn nested_legend_routes_keep_mounts_isolated_and_fail_before_callbacks() -> crate::Result<()> {
    let heat = || {
        Plot::heatmap(
            CategoryValues::new("site", ["A", "B"]).unwrap(),
            CategoryValues::new("run", ["i", "i"]).unwrap(),
            NumericValues::new("temp", [20., 30.]),
        )
    };
    let child = Canvas::grid(1, 2)?
        .panel(0, 0, Legend::from_panel((0, 1)))?
        .panel(0, 1, heat())?;
    // Natural width keeps the routed source cell narrow enough to exercise
    // its gutter probe rather than masking it with spare fixed-width space.
    let out = Canvas::grid(1, 2)?
        .subgrid(0, 0, &child)?
        .subgrid(0, 1, child)?
        .render()?;
    let bounds = |path: &PanelPath| {
        Ok::<_, crate::Error>(
            out.text_metrics_in(path, TextTarget::guide_number(0, 0))?
                .page_ink_bounds()
                .expect("visible routed label"),
        )
    };
    for cell in [0, 1] {
        let prefix = PanelPath::root().panel(0, cell);
        assert_eq!(
            bounds(&prefix.clone().panel(0, 1))?,
            bounds(&prefix.panel(0, 0))?
        );
    }
    assert_ne!(
        bounds(&PanelPath::root().panel(0, 0).panel(0, 0))?,
        bounds(&PanelPath::root().panel(0, 1).panel(0, 0))?
    );
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, heat())?
        .name_panel(0, 0, "profile")?;
    let routed = Canvas::grid(1, 2)?
        .size(900, 400)
        .panel(
            0,
            0,
            Legend::from_panel(PanelPath::from("body").panel_named("profile")),
        )?
        .subgrid(0, 1, nested)?
        .name_panel(0, 1, "body")?;
    let routed = routed.render()?;
    let target = TextTarget::guide_number(0, 0);
    let destination = routed.text_metrics_in(&PanelPath::from((0, 0)), target.clone())?;
    let source = routed.text_metrics_in(
        &PanelPath::from("body").panel_named("profile"),
        target.clone(),
    )?;
    assert!(destination.page_ink_bounds().is_some());
    assert_eq!(destination.page_ink_bounds(), source.page_ink_bounds());
    let calls = Arc::new(AtomicUsize::new(0));
    let first = Canvas::grid(1, 1)?.panel(
        0,
        0,
        LegendGroup::entries([LegendEntry::new("a", counting_key(&calls))])?,
    )?;
    let bad = Canvas::grid(1, 3)?
        .panel(0, 0, Legend::from_panel((0, 2)))?
        .panel(0, 1, Legend::from_panel((0, 2)))?
        .panel(0, 2, heat())?;
    let invalid = Canvas::grid(1, 2)?
        .subgrid(0, 0, first)?
        .subgrid(0, 1, bad)?;
    assert!(matches!(invalid.render(), Err(crate::Error::Data(_))));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let format_calls = Arc::new(AtomicUsize::new(0));
    let seen = format_calls.clone();
    let fmt = NumericFormat::default().set_function(move |ctx| {
        seen.fetch_add(1, Ordering::SeqCst);
        ctx.format_builtin()
    });
    let cross = Canvas::grid(1, 2)?
        .panel(0, 0, Legend::from_panel((0, 1)))?
        .name_panel(0, 0, "inner")?
        .panel(0, 1, heat().color_label_format(fmt))?;
    let conflict = Canvas::grid(1, 2)?
        .panel(
            0,
            0,
            Legend::from_panel(PanelPath::from("body").panel(0, 1)),
        )?
        .name_panel(0, 0, "outer")?
        .subgrid(0, 1, cross)?
        .name_panel(0, 1, "body")?;
    let message = conflict.render().unwrap_err().to_string();
    assert!(
        message.contains("outer") && message.contains("inner"),
        "{message}"
    );
    assert_eq!(format_calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn nested_split_headers_keep_owner_theme_clip_and_start_vs_ordinal() -> crate::Result<()> {
    use crate::layout::{PaintRole, PositionComponent as Pc};
    use crate::{output::Format, Text};
    let frac = Pc::fraction;
    let child = |alt: &str, title: &str| -> crate::Result<Canvas> {
        let col = Text::math(r"\frac{1}{2}").alt_text(alt);
        let split = Canvas::split([frac(0.3)?, frac(0.65)?], [frac(0.5)?])?;
        let split = split.panel(0, 0, scatter())?.panel(1, 1, Text::new("c"))?;
        let split = split.column_header(1, 2, col)?.row_header(0, 2, "RH")?;
        split.row_title(1, title)
    };
    let wrap = |c| -> crate::Result<Canvas> {
        let grid = Canvas::grid(1, 1)?;
        grid.subgrid(0, 0, c)?.name_panel(0, 0, "sub")
    };
    let (paper, science) = (Theme::publication(), Theme::science());
    let left = wrap(child("l-alt", "L1")?.default_theme(Theme::nature()))?;
    let right = wrap(child("r-alt", "R1")?.theme(science.clone()))?;
    let root = Canvas::free().theme(paper.clone());
    let root = root.panel_at(left, ("a", LayoutRect::pixels(40., 20., 480., 340.)?))?;
    let root = root.panel_at(right, ("b", LayoutRect::pixels(560., 20., 480., 340.)?))?;
    let out = root.render()?;
    let (report, col1) = (out.layout_report()?, TextTarget::column_header(1));
    assert!(out.text_metrics(col1.clone()).is_err());
    let left_path = PanelPath::from("a").panel_named("sub");
    let lm = out.text_metrics_in(&left_path, col1.clone())?;
    let rm = out.text_metrics_in(&PanelPath::from("b").panel_named("sub"), col1.clone())?;
    let size = |t: &Theme| t.typography.composition.composition_header.get_font_size();
    assert_eq!(lm.font_size().to_bits(), size(&paper).to_bits());
    assert_eq!(rm.font_size().to_bits(), size(&science).to_bits());
    let vb = |m: &crate::TextMetrics| m.visible_bounds().unwrap();
    assert!(vb(&lm).left() > 40. && vb(&rm).left() > 560.);
    let missing = TextTarget::column_header(0);
    assert!(out.text_metrics_in(&left_path, missing).is_err());
    assert!(!out.text_outline_in(&left_path, col1.clone())?.is_empty());
    let dec = |role| report.rect(&RectRef::decoration(&left_path, role, 0));
    assert!(dec(LayoutRole::ColumnHeader)?.left() > 40.);
    let canon = report.canonical_panel(&left_path)?;
    let mut headers = report.paint_order().iter().filter(|p| p.owner() == &canon);
    assert!(headers.any(|p| p.role() == PaintRole::Headers && !p.clips().is_empty()));
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("aria-label=\"l-alt\"") && text.contains("aria-label=\"r-alt\""));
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

#[test]
fn nested_shared_ticks_generate_once_with_a_shared_owner_and_minor_labels() -> crate::Result<()> {
    use crate::coordinates::{Aspect, AxisRef, MinorTicks, TickGeneration};
    use crate::formatting::NumericLabels;
    use crate::scales::RangeShare;
    use crate::NumericFormat;
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (major, minor) = (calls.clone(), calls.clone());
    let locator = TickGeneration::function(move |ctx| {
        assert!(ctx.owner().is_shared() && ctx.owner().canvas_cell().is_none());
        major.lock().unwrap().push((true, ctx.span().to_bits()));
        Ok(vec![if ctx.span() < 350.0 { 25.0 } else { 75.0 }].into())
    });
    let format = NumericFormat::default().set_function(move |ctx| {
        assert!(ctx.owner().is_shared() && ctx.owner().canvas_cell().is_none());
        minor.lock().unwrap().push((false, 0));
        Ok(NumericLabels::new(
            (0..ctx.values().len()).map(|i| format!("m{i}")).collect(),
        ))
    });
    let ticks = MinorTicks::positions([10., 90.])?.show_labels(true);
    let base = Plot::scatter(
        NumericValues::new("x", [0., 100.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_tick_generation(locator)
    .x_minor_ticks(ticks);
    let formatted = Plot::scatter(
        NumericValues::new("x", [0., 100.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_minor_tick_format(format);
    let equal = base.clone().aspect(Aspect::Equal);
    let child = Canvas::free()
        .panel_at(&equal, ("one", LayoutRect::pixels(0., 0., 530., 340.)?))?
        .panel_at(
            &formatted,
            ("two", LayoutRect::pixels(535., 0., 760., 375.)?),
        )?
        .range_group_with(AxisRef::X, RangeShare::Ticks, ["one", "two"])?;
    let frame = Canvas::grid(1, 1)?
        .size(1450, 500)
        .panel(0, 0, child)?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let path = |name| PanelPath::root().panel(0, 0).panel_named(name);
    let spans: Vec<_> = ["one", "two"]
        .into_iter()
        .map(|name| -> crate::Result<f64> {
            Ok(report.rect(&RectRef::plot_area(path(name)))?.width())
        })
        .collect::<crate::Result<_>>()?;
    assert!(spans[0] < spans[1]);
    let min = spans[0].min(spans[1]);
    assert!(min < 350.);
    for name in ["one", "two"] {
        for (target, raw) in [
            (TextTarget::tick_label(AxisRef::X, 0), 25.),
            (TextTarget::minor_tick_label(AxisRef::X, 0), 10.),
            (TextTarget::minor_tick_label(AxisRef::X, 1), 90.),
        ] {
            let ink = out
                .text_metrics_in(&path(name), target)?
                .page_ink_bounds()
                .unwrap();
            let x = frame.project_in(&path(name), (raw, 50.))?.unwrap().0;
            assert!((ink.left() + ink.width() * 0.5 - x).abs() < 0.01);
        }
    }
    let calls = calls.lock().unwrap();
    let mut major: Vec<_> = calls
        .iter()
        .filter_map(|(is_major, span)| is_major.then_some(*span))
        .collect();
    major.sort_unstable();
    assert!(major
        .iter()
        .any(|span| (f64::from_bits(*span) - min).abs() < 0.01));
    assert!(major.windows(2).all(|pair| pair[0] != pair[1]));
    assert_eq!(calls.iter().filter(|(is_major, _)| !is_major).count(), 1);
    Ok(())
}

#[test]
fn nested_range_paths_bind_mounts_and_protect_dependencies() -> crate::Result<()> {
    use crate::layout::{PanelOrder, PositionComponent};
    let leaf = Canvas::split([PositionComponent::fraction(0.5)?], [])?
        .panel_span(0, 0, 1, 2, scatter())?
        .name_panel(0, 0, "plot")?
        .range_group(AxisRef::Y, ["plot"])?;
    let child = Canvas::grid(1, 2)?.subgrid_span(0, 0, 1, 2, leaf)?;
    let board = Canvas::free()
        .size(1400, 600)
        .panel_at(&child, ("a", LayoutRect::fraction(0., 0., 0.48, 1.)?))?
        .panel_at(&child, ("b", LayoutRect::fraction(0.52, 0., 0.48, 1.)?))?;
    let a = PanelPath::from("a").panel(0, 0);
    let plot = a.clone().panel_named("plot");
    let alias = a.clone().panel(0, 0);
    let other = PanelPath::from("b").panel(0, 0).panel(0, 0);
    assert!(board.clone().range_group(AxisRef::X, ["plot"]).is_err());
    assert!(board
        .clone()
        .range_group(AxisRef::X, [a.clone().panel(0, 1)])
        .is_err());
    assert!(board
        .clone()
        .range_group(AxisRef::X, [alias.clone(), plot.clone()])
        .is_err());
    assert!(board
        .clone()
        .range_group(AxisRef::Y, [plot.clone()])
        .is_err());
    let board = board
        .range_group(AxisRef::X, [alias])?
        .move_free_panels(["a"], PanelOrder::Above)?
        .remove_free_panels(["b"])?;
    assert!(board.clone().replace_free_panel("a", &child).is_err());
    assert!(board
        .clone()
        .range_group(AxisRef::X, [plot.clone()])
        .is_err());
    assert!(board.clone().range_group(AxisRef::X, [other]).is_err());
    board
        .clone()
        .clear_range_group(&AxisRef::X)?
        .remove_free_panels(["a"])?;
    let mut parent = Canvas::grid(1, 2)?.subgrid_span(0, 0, 1, 2, &board)?;
    let path = PanelPath::from((0, 0)).prefixed(&plot);
    assert!(parent
        .clone()
        .range_group(AxisRef::X, [path.clone()])
        .is_err());
    parent = parent
        .set_panel_span(0, 0, 1, 2, board.clear_range_groups())?
        .range_group(AxisRef::X, [path.clone()])?;
    assert!(parent.place_panel(0, 1, 1, 1, scatter(), true).is_err());
    assert!(parent
        .render_for_picking()?
        .project_in(&path, (1., 0.5))?
        .is_some());
    Ok(())
}

#[test]
fn tree_range_claims_roll_back_and_clear_by_axis_per_mount() -> crate::Result<()> {
    use crate::coordinates::AxisSide;
    use crate::scales::RangeShare::Domain;

    let child = Canvas::grid(1, 2)?
        .panel(0, 0, scatter())?
        .panel(0, 1, scatter())?
        .name_panel(0, 1, "last")?;
    let path = |mount, col| PanelPath::from((0, mount)).panel(0, col);
    let direct = PanelPath::from((0, 2));
    let mut page = Canvas::grid(1, 3)?
        .subgrid(0, 0, &child)?
        .subgrid(0, 1, &child)?
        .panel(0, 2, scatter())?
        .range_group(AxisRef::X, [path(0, 0), direct.clone()])?;
    assert!(page
        .declare_range_group(AxisRef::X, Domain, [(0, 2)])
        .is_err());

    // A late alias must release both new paths without losing the older
    // dependency on the first mount or pinning the second mount.
    let alias = PanelPath::from((0, 1)).panel_named("last");
    assert!(page
        .declare_range_group(AxisRef::X, Domain, [path(0, 1), path(1, 1), alias])
        .is_err());
    assert!(page.place_panel(0, 0, 1, 1, &child, true).is_err());
    page.place_panel(0, 1, 1, 1, &child, true)?;
    page.declare_range_group(AxisRef::X, Domain, [path(1, 1), path(0, 1)])?;

    let top = AxisRef::secondary(AxisSide::Top, 0);
    let right = AxisRef::secondary(AxisSide::Right, 0);
    page.declare_range_group(top.clone(), Domain, [path(1, 1), direct.clone()])?;
    page.declare_range_group(right.clone(), Domain, [path(1, 1)])?;
    let original = page.clone();
    page.clear_range_group_in_place(&AxisRef::X)?;
    page.clear_range_group_in_place(&top)?;
    page.place_panel(0, 0, 1, 1, &child, true)?;
    assert!(page.place_panel(0, 1, 1, 1, &child, true).is_err());
    page.declare_range_group(top, Domain, [path(1, 1)])?;
    assert!(page
        .declare_range_group(right, Domain, [path(1, 1)])
        .is_err());
    page.declare_range_group(AxisRef::X, Domain, [direct.clone()])?;
    assert!(page
        .declare_range_group(AxisRef::X, Domain, [path(0, 0), direct])
        .is_err());
    // A suffix can match either ancestor after the inner lookup missed.
    let outer = |col| PanelPath::from((0, 0)).panel(0, 1).panel(0, col);
    let mut parent = Canvas::grid(1, 1)?
        .subgrid(0, 0, original)?
        .range_group(AxisRef::X, [outer(0)])?;
    for col in [0, 1] {
        assert!(parent
            .declare_range_group(AxisRef::X, Domain, [outer(col)])
            .is_err());
    }
    Ok(())
}

#[test]
fn tree_ticks_use_the_tightest_selected_view_and_keep_remounts_independent() -> crate::Result<()> {
    use crate::coordinates::{Aspect, TickGeneration};
    use crate::scales::RangeShare;
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let events = calls.clone();
    let source = scatter()
        .aspect(Aspect::Equal)
        .x_tick_generation(TickGeneration::function(move |view| {
            assert!(view.owner().is_shared());
            events.lock().unwrap().push(view.span());
            Ok(vec![1.].into())
        }));
    let child = Canvas::grid(1, 1)?
        .legend_policy(crate::guides::CanvasLegendPolicy::Shared)
        .panel(
            0,
            0,
            scatter()
                .hue(CategoryValues::new("group", ["a", "b", "a"])?)
                .x_limits(0., 4.),
        )?;
    let target = PanelPath::from("a").panel(0, 0);
    let other = PanelPath::from("b").panel(0, 0);
    let direct = PanelPath::from("direct");
    let frame = Canvas::free()
        .size(1640, 850)
        .panel_at(&child, ("a", LayoutRect::pixels(0., 0., 560., 380.)?))?
        .panel_at(&child, ("b", LayoutRect::pixels(0., 390., 560., 380.)?))?
        .panel_at(
            source.y_limits(0., 8.),
            ("direct", LayoutRect::pixels(580., 0., 900., 600.)?),
        )?
        .range_group_with(
            AxisRef::X,
            RangeShare::Ticks,
            [target.clone(), direct.clone()],
        )?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let mut min = f64::INFINITY;
    for path in [&target, &direct] {
        let area = report.rect(&RectRef::plot_area(path))?;
        min = min.min(area.width());
        let x = frame.project_in(path, (1., 0.5))?.unwrap().0;
        assert!(((x - area.left()) / area.width() - 0.25).abs() < 0.001);
        let label = out
            .text_metrics_in(path, TextTarget::tick_label(AxisRef::X, 0))?
            .page_ink_bounds()
            .unwrap();
        assert!((label.left() + label.width() / 2. - x).abs() < 0.01);
    }
    assert!(out
        .text_metrics_in(&other, TextTarget::tick_label(AxisRef::X, 1))?
        .page_ink_bounds()
        .is_some());
    let calls = calls.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .filter(|span| (**span - min).abs() < 0.001)
            .count(),
        1
    );
    for (i, span) in calls.iter().enumerate() {
        // Equal aspect limits width to half the direct member's 600px height.
        // A Shared guide preflight must not use the entire child width.
        assert!(*span <= 300.);
        assert!(!calls[..i].contains(span));
    }
    Ok(())
}

#[test]
fn converted_tree_ticks_require_the_same_primary_feedback_owner() -> crate::Result<()> {
    use crate::coordinates::{AxisSide, SecondaryAxis, TickGeneration, UnitTransform};
    let side = AxisSide::Right;
    let converted = SecondaryAxis::converted(side, UnitTransform::affine(2., 1.)?)?.generation(
        TickGeneration::function(|_| {
            panic!("unrelated primary groups must reject before location")
        }),
    );
    let child = Canvas::grid(1, 1)?
        .panel(0, 0, scatter().secondary_axis(converted)?)?
        .range_group(AxisRef::Y, [(0, 0)])?;
    let paths = [0, 1].map(|col| PanelPath::from((0, col)).panel(0, 0));
    let result = Canvas::grid(1, 2)?
        .subgrid(0, 0, &child)?
        .subgrid(0, 1, &child)?
        .range_group_with(
            AxisRef::secondary(side, 0),
            crate::scales::RangeShare::Ticks,
            paths,
        )?
        .render();
    assert!(matches!(result, Err(crate::Error::Data(e)) if e.to_string().contains("primary")));
    Ok(())
}

#[test]
fn shared_temporal_y_domain_unions_feedback_across_panels() -> crate::Result<()> {
    use crate::coordinates::AxisRef;
    use crate::data::{TimeValues, Timestamp};
    let at = |offset: i128| Timestamp::from_unix_ns(1_844_993_112_999_999_993 + offset);
    let panel = |offset: i128| -> crate::Result<Plot<crate::kind::Scatter>> {
        Ok(Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            TimeValues::new("clock", [at(offset)?, at(offset + 2)?])?,
        ))
    };
    for across in [false, true] {
        let path = |name: &str| {
            let path = PanelPath::from(name);
            if across && name == "b" {
                path.panel(0, 0)
            } else {
                path
            }
        };
        let child =
            Canvas::free().panel_at(panel(0)?, ("a", LayoutRect::fraction(0., 0., 0.48, 1.)?))?;
        let b = ("b", LayoutRect::fraction(0.52, 0., 0.48, 1.)?);
        let child = if across {
            child.panel_at(Canvas::grid(1, 1)?.panel(0, 0, panel(11)?)?, b)?
        } else {
            child.panel_at(panel(11)?, b)?
        }
        .range_group(AxisRef::Y, [path("a"), path("b")])?;
        let page = Canvas::grid(1, 1)?.size(1260, 960);
        let frame = page.panel(0, 0, child)?.render_for_picking()?;
        let report = frame.output().layout_report()?;
        let q = |name: &str| -> crate::Result<[f64; 4]> {
            let path = PanelPath::from((0, 0)).prefixed(&path(name));
            let area = report.rect(&RectRef::plot_area(&path))?;
            let point = |offset: i128| -> crate::Result<f64> {
                let p = frame.project_in(&path, (1., at(offset)?))?.unwrap();
                Ok((p.1 - area.top()) / area.height())
            };
            Ok([point(0)?, point(2)?, point(11)?, point(13)?])
        };
        let (a, b) = (q("a")?, q("b")?);
        assert!(((a[1] - a[0]) / (a[3] - a[0]) - 2. / 13.).abs() < 1e-3);
        assert!(a[3] >= -0.001 && a[0] <= 1.001 && a[0] - a[3] > 0.7);
        assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-3));
    }
    Ok(())
}

#[test]
fn shared_window_avoids_padding_outside_a_calibrated_scale() -> crate::Result<()> {
    use crate::coordinates::{AxisRef, AxisScale};
    let calibrated = |value| {
        assert!((1.0..=1.5).contains(&value), "outside calibration: {value}");
        Ok(value)
    };
    let scale = AxisScale::function(calibrated, calibrated);
    let panel = |values| {
        Plot::scatter(
            NumericValues::new("x", values),
            NumericValues::new("y", [1., 2.]),
        )
        .x_scale(scale.clone())
    };
    let fixed = panel([1., 1.5]).x_limits(1., 1.5);
    let direct = Canvas::grid(2, 1)?.panel(0, 0, panel([1.25, 1.25]))?;
    let first = PanelPath::from((0, 0));
    let second = PanelPath::from((1, 0));
    let local = direct
        .clone()
        .panel(1, 0, &fixed)?
        .range_group(AxisRef::X, [(0, 0), (1, 0)])?;
    let nested = direct
        .subgrid(1, 0, Canvas::grid(1, 1)?.panel(0, 0, fixed)?)?
        .range_group(AxisRef::X, [first.clone(), second.panel(0, 0)])?;
    for page in [local, nested] {
        let frame = page.render_for_picking()?;
        let area = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(&first))?;
        for (raw, fraction) in [(1., 0.), (1.5, 1.)] {
            let x = frame.project_in(&first, (raw, 1.5))?.unwrap().0;
            assert!((x - area.left() - area.width() * fraction).abs() < 0.01);
        }
    }
    Ok(())
}

#[test]
fn shared_y_ticks_use_raw_positions_in_the_group_window() -> crate::Result<()> {
    use crate::coordinates::{AxisRef, AxisScale};
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [20., 500.]),
    )
    .y_scale(AxisScale::Log10);
    let ticks = plot.clone().y_ticks(vec![
        (10., crate::Text::new("lower")),
        (100., crate::Text::new("middle")),
    ]);
    assert!(matches!(ticks.render(), Err(crate::Error::Data(_))));
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, ticks)?
        .panel(0, 1, plot.y_limits(10., 1000.))?
        .range_group_with(
            AxisRef::Y,
            crate::scales::RangeShare::Ticks,
            [(0, 0), (0, 1)],
        )?
        .render_for_picking()?;
    let path = PanelPath::from((0, 1));
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(&path))?;
    for (index, (value, expected)) in [
        (10., area.top() + area.height()),
        (100., area.top() + area.height() / 2.),
    ]
    .into_iter()
    .enumerate()
    {
        let y = frame.project_in(&path, (1., value))?.unwrap().1;
        assert!((y - expected).abs() < 0.01);
        let ink = frame
            .output()
            .text_metrics_in(&path, TextTarget::tick_label(AxisRef::Y, index))?
            .page_ink_bounds()
            .unwrap();
        // Default unrotated tick labels center their painted ink on the tick.
        assert!((ink.top() + ink.height() / 2. - y).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn secondary_time_ticks_can_take_their_only_window_from_another_panel() -> crate::Result<()> {
    use crate::coordinates::{AxisOptions, AxisSide, MajorTicks, SecondaryAxis};
    use crate::data::Timestamp;
    let at = |ns: i128| Timestamp::from_unix_ns(1_844_993_112_999_999_993 + ns);
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let plot = |options| {
        scatter().secondary_axis(SecondaryAxis::independent(AxisSide::Top).options(options)?)
    };
    let limits = AxisOptions::new().axis_limits(at(0)?.into(), at(13)?.into())?;
    let ticks =
        AxisOptions::new().major(MajorTicks::exact([(at(2)?, crate::Text::new("early"))]))?;
    let out = Canvas::grid(2, 1)?
        .size(900, 600)
        .panel(0, 0, plot(ticks)?)?
        .panel(1, 0, plot(limits)?)?
        .range_group_with(
            top.clone(),
            crate::scales::RangeShare::Ticks,
            [(0, 0), (1, 0)],
        )?
        .render()?;
    let path = PanelPath::from((1, 0));
    let area = out.layout_report()?.rect(&RectRef::plot_area(&path))?;
    let ink = out
        .text_metrics_in(&path, TextTarget::tick_label(top, 0))?
        .page_logical_bounds()
        .unwrap();
    assert!(
        ((ink.left() + ink.width() / 2. - area.left()) / area.width() - 2. / 13.).abs() < 0.002
    );
    Ok(())
}

#[test]
fn converted_ticks_reject_divergent_primary_windows_before_location() -> crate::Result<()> {
    use crate::coordinates::{AxisSide, SecondaryAxis, TickGeneration, UnitTransform};
    let side = AxisSide::Top;
    let axis = SecondaryAxis::converted(side, UnitTransform::affine(2., 1.)?)?.generation(
        TickGeneration::function(|_| panic!("incompatible primary windows")),
    );
    let plot = scatter().secondary_axis(axis)?;
    let result = Canvas::grid(2, 1)?
        .panel(0, 0, plot.clone().x_limits(0., 10.))?
        .panel(1, 0, plot.x_limits(0., 20.))?
        .range_group_with(
            AxisRef::secondary(side, 0),
            crate::scales::RangeShare::Ticks,
            [(0, 0), (1, 0)],
        )?
        .render();
    assert!(matches!(result, Err(crate::Error::Data(e)) if e.to_string().contains("primary")));
    Ok(())
}

#[test]
fn conflicting_shared_formats_reject_before_callbacks() -> crate::Result<()> {
    use crate::coordinates::AxisRef;
    let calls = Arc::new(AtomicUsize::new(0));
    let plot = || {
        let calls = calls.clone();
        scatter().x_tick_format(NumericFormat::default().set_function(move |ctx| {
            calls.fetch_add(1, Ordering::SeqCst);
            ctx.format_builtin()
        }))
    };
    let conflict = Canvas::grid(1, 2)?
        .panel(0, 0, plot())?
        .panel(0, 1, plot())?
        .range_group_with(
            AxisRef::X,
            crate::scales::RangeShare::Ticks,
            [(0, 0), (0, 1)],
        )?
        .render();
    assert!(matches!(conflict, Err(crate::Error::Data(_))));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn shared_category_domain_checks_original_order_even_with_equal_labels() -> crate::Result<()> {
    use crate::data::{KeyValues, RawKey, RawKeyValues};
    let bar = |keys: [&str; 2]| -> crate::Result<_> {
        let categories = CategoryValues::new("site", ["A", "B"])?.with_key_values(
            KeyValues::Raw(RawKeyValues::new("keys", keys.map(RawKey::from))?),
        )?;
        Ok(Plot::bar(
            categories,
            crate::plots::BarInput::estimates(NumericValues::new("v", [1., 2.])),
        ))
    };
    let page = |keys| -> crate::Result<_> {
        Canvas::grid(1, 2)?
            .panel(0, 0, bar(["x", "y"])?)?
            .panel(0, 1, bar(keys)?)?
            .range_group(AxisRef::X, [(0, 0), (0, 1)])?
            .render()
    };
    page(["x", "y"])?;
    assert!(matches!(page(["y", "x"]), Err(crate::Error::Data(_))));
    Ok(())
}

#[test]
fn nested_canvas_scale_groups_prepare_and_isolate_each_level() -> crate::Result<()> {
    use crate::scales::{ColorChannel, ScaleChannel};
    let plot = |vals| scatter().point_color(ColorChannel::numeric(NumericValues::new("v", vals)));
    let child = |vals: [[f64; 3]; 2]| -> crate::Result<Canvas> {
        Canvas::grid(1, 2)?
            .panel(0, 0, plot(vals[0]))?
            .panel(0, 1, plot(vals[1]))?
            .name_panel(0, 0, "left")?
            .name_panel(0, 1, "right")?
            .scale_group(ScaleChannel::PointColor, ["left", "right"])
    };
    let left = child([[50.0, 0.0, 50.0], [50.0, 100.0, 50.0]])?;
    let right = child([[2000.0, 1000.0, 2000.0], [2000.0, 3000.0, 2000.0]])?;
    let root = Canvas::grid(2, 2)?
        // Leave room for four lower-row plot areas, their axes, and visible color guides.
        .size(1600, 640)
        .panel(0, 0, plot([10100.0, 10000.0, 10100.0]))?
        .panel(0, 1, plot([10100.0, 10200.0, 10100.0]))?
        .subgrid(1, 0, left)?
        .subgrid(1, 1, right)?
        .scale_group(ScaleChannel::PointColor, [(0, 0), (0, 1)])?;
    let frame = root.render_for_picking()?;
    let pixels = frame.output().pixels()?;
    let at = |panel: &PanelPath, x: f64| -> [u8; 4] {
        let (x, y) = frame.project_in(panel, (x, 0.5)).unwrap().unwrap();
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (px, py) = (x.round() as usize, y.round() as usize);
        let off = py * pixels.stride() + px * 4;
        pixels.as_bytes()[off..off + 4].try_into().unwrap()
    };
    let level = |a: &PanelPath, b: &PanelPath| {
        let [a0, a1, b0, b1] = [at(a, 0.0), at(a, 1.0), at(b, 0.0), at(b, 1.0)];
        assert!(a0 == b0 && a0 != a1 && a0 != b1 && a1 != b1);
        a0
    };
    let root_panel = |r, c| PanelPath::root().panel(r, c);
    let path = |r, c, i| PanelPath::root().panel(r, c).panel(0, i);
    let root_mid = level(&root_panel(0, 0), &root_panel(0, 1));
    let left_mid = level(&path(1, 0, 0), &path(1, 0, 1));
    let right_mid = level(&path(1, 1, 0), &path(1, 1, 1));
    assert_eq!([left_mid, right_mid], [root_mid; 2]);
    Ok(())
}

fn shared_heat(lo: f64, hi: f64, fmt: &NumericFormat) -> Plot<crate::kind::Heatmap> {
    Plot::heatmap(
        CategoryValues::new("x", ["A", "B"]).unwrap(),
        CategoryValues::new("y", ["run", "run"]).unwrap(),
        NumericValues::new("mass", [lo, hi]),
    )
    .color_label_format(fmt.clone())
}

#[test]
fn nested_shared_guides_keep_local_domains_routes_and_callbacks() -> crate::Result<()> {
    use crate::guides::{CanvasLegendPolicy, Legend};
    use std::sync::Mutex;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let domains = seen.clone();
    let fmt = NumericFormat::default().set_function(move |ctx| {
        assert!(ctx.owner().is_shared());
        let domain = ctx
            .domain()
            .and_then(|d| d.data_limits())
            .expect("measured shared domain");
        domains.lock().expect("domain lock").push(domain);
        ctx.format_builtin()
    });
    let a = Canvas::grid(1, 3)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, Legend::shared())?
        .panel(0, 1, shared_heat(20., 25., &fmt))?
        .panel(0, 2, shared_heat(25., 30., &fmt))?;
    let b = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, shared_heat(20., 28., &fmt))?
        .panel(0, 1, shared_heat(22., 30., &fmt))?;
    let shared = Canvas::grid(1, 3)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, shared_heat(-10., -5., &fmt))?
        .subgrid(0, 1, a)?
        .subgrid(0, 2, b)?;
    let out = Canvas::grid(1, 1)?
        .size(1800, 620)
        .subgrid(0, 0, shared)?
        .render()?;
    let target = || TextTarget::guide_number(0, 0);
    let outer = PanelPath::root().panel(0, 0);
    let prefix = outer.clone().panel(0, 1);
    let a_ink = out
        .text_metrics_in(&prefix, target())?
        .page_ink_bounds()
        .expect("nested shared ink");
    let anchor_ink = out
        .text_metrics_in(&prefix.clone().panel(0, 0), target())?
        .page_ink_bounds()
        .expect("routed ink");
    let b_ink = out
        .text_metrics_in(&outer.clone().panel(0, 2), target())?
        .page_ink_bounds()
        .expect("sibling shared ink");
    let shared_ink = out
        .text_metrics_in(&outer, target())?
        .page_ink_bounds()
        .expect("inner shared ink");
    assert_eq!(a_ink, anchor_ink);
    assert!(shared_ink != a_ink && a_ink != b_ink && shared_ink != b_ink);
    let mut domains = seen.lock().expect("domain lock").clone();
    assert_eq!(domains.len(), 3);
    domains.sort_by(|left, right| left.0.partial_cmp(&right.0).expect("finite domain"));
    assert_eq!(domains, [(-10., -5.), (20., 30.), (20., 30.)]);
    let duplicate = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, Legend::shared())?
        .panel(0, 1, Legend::shared())?;
    let bad = Canvas::grid(1, 2)?
        .size(1200, 500)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, shared_heat(-10., -5., &fmt))?
        .subgrid(0, 1, duplicate)?;
    assert!(matches!(bad.render(), Err(crate::Error::Data(_))));
    assert_eq!(seen.lock().expect("domain lock").len(), 3);
    Ok(())
}

#[test]
fn nested_canvas_scale_groups_merge_across_levels_without_mount_leak() -> crate::Result<()> {
    use crate::elements::LayerSlot;
    use crate::scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare};
    let plot = |vals| scatter().point_color(ColorChannel::numeric(NumericValues::new("v", vals)));
    let child = |vals: [[f64; 3]; 2], share: ScaleShare| -> crate::Result<Canvas> {
        Canvas::grid(1, 2)?
            .panel(0, 0, plot(vals[0]))?
            .panel(0, 1, plot(vals[1]))?
            .name_panel(0, 0, "west")?
            .name_panel(0, 1, "east")?
            .scale_group_channel_with(share, ScaleChannel::PointColor, ["west", "east"])
    };
    let a = child([[0.0, 50.0, 0.0], [50.0, 100.0, 50.0]], ScaleShare::Domain)?;
    let b = child([[40.0, 50.0, 40.0], [50.0, 140.0, 50.0]], ScaleShare::Full)?;
    let root = Canvas::grid(1, 3)?
        .subgrid(0, 0, &a)?
        .name_panel(0, 0, "A")?
        .subgrid(0, 1, &b)?
        .name_panel(0, 1, "B")?
        .subgrid(0, 2, &b)?
        .name_panel(0, 2, "C")?;
    let sref = |panel: PanelPath| ScaleRef::at(panel, LayerSlot::Primary, ScaleChannel::PointColor);
    let path = |outer: &str, inner: &str| PanelPath::from(outer).panel_named(inner);
    let domain =
        |canvas: &Canvas, outer: &str, inner: &str| canvas.get_scale(&sref(path(outer, inner)));
    let grouped = root.scale_group_with(
        ScaleShare::Domain,
        [sref(path("A", "west")), sref(path("B", "east"))],
    )?;
    for (outer, inner) in [("A", "west"), ("A", "east"), ("B", "west"), ("B", "east")] {
        assert_eq!(domain(&grouped, outer, inner), Some((0.0, 140.0)));
    }
    assert_eq!(domain(&grouped, "C", "west"), Some((40.0, 140.0)));
    let decl = grouped.element_ref(
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(path("A", "west")),
    )?;
    let point = grouped.element_ref(ElementQuery::children(&decl).role(ElementRole::Point))?;
    assert!(grouped
        .clone()
        .edit_elements(
            [point],
            [ElementEdit::point_color_fixed(Color::rgb(1, 2, 3))],
        )
        .is_err());
    let wrong = Canvas::grid(1, 1)?
        .panel(0, 0, plot([0.0, 1.0, 0.0]))?
        .name_panel(0, 0, "wrong")?;
    let mut edited = grouped.clone();
    assert!(edited.place_panel_named("A", wrong, true).is_err());
    assert_eq!(domain(&edited, "A", "west"), Some((0.0, 140.0)));
    assert_eq!(domain(&edited, "B", "east"), Some((0.0, 140.0)));
    let captured = a.get_scale(&sref(PanelPath::from("west")));
    assert_eq!(captured, Some((0.0, 100.0)));
    let cleared = grouped.clone().clear_scale_group(0)?;
    assert_eq!(domain(&cleared, "A", "east"), Some((0.0, 100.0)));
    assert_eq!(domain(&cleared, "B", "west"), Some((40.0, 140.0)));
    assert_eq!(domain(&cleared, "C", "east"), Some((40.0, 140.0)));
    let all = grouped.clear_scale_groups();
    assert_eq!(domain(&all, "A", "west"), Some((0.0, 100.0)));
    Ok(())
}

#[test]
fn nested_shared_middle_keeps_cross_level_borrowed_source_measured() -> crate::Result<()> {
    use crate::coordinates::{Axis, AxisRef, GridLines};
    use crate::guides::CanvasLegendPolicy;
    use crate::output::Format;
    let source = scatter().x_limits(0., 10.).x_ticks(vec![
        (2., "2".into()),
        (5., "5".into()),
        (8., "8".into()),
    ]);
    let inner = Canvas::grid(1, 1)?
        .panel(0, 0, source)?
        .name_panel(0, 0, "src")?;
    let middle = Canvas::free()
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel_at(inner, ("inner", LayoutRect::fraction(0.0, 0.0, 0.5, 1.0)?))?
        .panel_at(
            shared_heat(0.0, 1.0, &NumericFormat::default()),
            ("map", LayoutRect::fraction(0.5, 0.0, 0.5, 1.0)?),
        )?;
    let donor = PanelPath::from("middle")
        .panel_named("inner")
        .panel_named("src");
    let x_axis = Axis::from_panel(&donor, AxisRef::X);
    let grid_plot = scatter().component(GridLines::major(&x_axis))?;
    let root = Canvas::free()
        .size(1200, 600)
        .panel_at(
            middle,
            ("middle", LayoutRect::fraction(0.0, 0.0, 0.65, 1.0)?),
        )?
        .panel_at(
            grid_plot,
            ("dst", LayoutRect::fraction(0.7, 0.0, 0.25, 1.0)?),
        )?;
    let frame = root.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let dst = PanelPath::root().free_panel(1);
    let area = report.rect(&RectRef::plot_area(&dst))?;
    let svg = frame.output().encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).expect("SVG UTF-8");
    for ratio in [0.2, 0.5, 0.8] {
        let x = area.left() + area.width() * ratio;
        let drawn = svg
            .split("<polyline points=\"")
            .skip(1)
            .filter_map(|part| part.split_once('"'))
            .filter_map(|(points, _)| points.split_once(' '))
            .filter_map(|(start, end)| Some((start.split_once(',')?, end.split_once(',')?)))
            .any(|((x1, y1), (x2, y2))| {
                x1 == x2
                    && (x1.parse::<f64>().expect("x") - x).abs() < 0.001
                    && ((y1.parse::<f64>().expect("y1") - y2.parse::<f64>().expect("y2")).abs()
                        - area.height())
                    .abs()
                        < 0.002
            });
        assert!(drawn, "borrowed grid line at {ratio}");
    }
    Ok(())
}

#[test]
fn nested_canvas_scale_groups_reject_units_bridged_by_untyped_member() -> crate::Result<()> {
    use crate::elements::LayerSlot;
    use crate::scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare};
    let chart = |lo: f64, unit: Option<&str>| {
        let channel = ColorChannel::numeric(NumericValues::new("v", [lo, lo + 2.0]));
        Plot::scatter(
            NumericValues::new("x", [1.0, 3.0]),
            NumericValues::new("y", [2.0, 5.0]),
        )
        .point_color(if let Some(unit) = unit {
            channel.unit(unit).unwrap()
        } else {
            channel
        })
    };
    let sref = |panel: PanelPath| ScaleRef::at(panel, LayerSlot::Primary, ScaleChannel::PointColor);
    let a = PanelPath::root().panel(0, 0).panel(0, 0);
    let b = PanelPath::root().panel(0, 0).panel(0, 1);
    let c = PanelPath::root().panel(0, 1);
    for share in [ScaleShare::Full, ScaleShare::Domain] {
        let pair = Canvas::grid(1, 2)?
            .panel(0, 0, chart(1., Some("kg")))?
            .panel(0, 1, chart(5., None))?;
        assert!(pair
            .scale_group_channel_with(share, ScaleChannel::PointColor, [(0, 0), (0, 1)])
            .is_err());
        let child = Canvas::grid(1, 2)?
            .panel(0, 0, chart(1.0, Some("kg")))?
            .panel(0, 1, chart(5.0, Some("kg")))?
            .scale_group_channel_with(
                ScaleShare::Domain,
                ScaleChannel::PointColor,
                [(0, 0), (0, 1)],
            )?;
        let page = Canvas::grid(1, 2)?
            .panel(0, 0, child)?
            .panel(0, 1, chart(17.0, Some("m")))?;
        assert_eq!(page.get_scale(&sref(b.clone())), Some((1.0, 7.0)));
        assert_eq!(page.get_scale(&sref(a.clone())), Some((1.0, 7.0)));
        assert!(page
            .scale_group_channel_with(share, ScaleChannel::PointColor, [b.clone(), c.clone()])
            .is_err());
    }
    Ok(())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test samples lie inside the assigned viewport"
)]
fn pixel(buffer: &crate::output::PixelBuffer, x: f64, y: f64) -> [u8; 4] {
    let offset = y as usize * buffer.stride() + x as usize * 4;
    buffer.as_bytes()[offset..offset + 4].try_into().unwrap()
}

fn color_box(color: &str) -> crate::Result<crate::composition::ImageAsset> {
    crate::composition::ImageAsset::from_svg_bytes(
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='100' height='100'><rect width='100' height='100' fill='{color}'/></svg>").as_bytes(),
    )
}

#[test]
fn nested_slot_placement_stays_between_subtree_and_later_free_sibling() -> crate::Result<()> {
    use crate::composition::Placement;
    let blue = color_box("#0000ff")?;
    let child = Canvas::grid(1, 1)?
        .reserve(0, 0, ReservedSlot::at_least(40., 40.)?)?
        .panel_at(scatter(), LayoutRect::fraction(0., 0., 1., 1.)?)?
        .panel_placement(Placement::in_slot(&blue, 0, 0)?)?;
    let parent = Canvas::grid(1, 1)?
        .subgrid(0, 0, child)?
        .panel_at(scatter(), ("sib", LayoutRect::fraction(0., 0., 0.5, 0.5)?))?
        .size(640, 480);
    let pick = parent.render_for_picking()?;
    let base_path = PanelPath::root().panel(0, 0).free_panel(0);
    let sib_path = PanelPath::root().free_panel(0);
    let bp = pick.project_in(&base_path, (1.0, 0.5))?.expect("base");
    let sp = pick.project_in(&sib_path, (1.0, 0.5))?.expect("sib");
    assert!(pick.hit_test(bp)?.is_empty());
    assert!(pick
        .hit_test(sp)?
        .iter()
        .any(|hit| hit.panel() == &sib_path));
    let pixels = pick.output().pixels()?;
    assert_eq!(pixel(&pixels, bp.0, bp.1), [0, 0, 255, 255]);
    assert_ne!(pixel(&pixels, sp.0, sp.1), [0, 0, 255, 255]);
    Ok(())
}

#[test]
fn child_slot_placements_resolve_multistep_names_per_mount_below_root_float() -> crate::Result<()> {
    use crate::composition::Placement;
    let (green, blue) = (color_box("#00ff00")?, color_box("#0000ff")?);
    let leaf = Canvas::grid(1, 2)?.reserve(0, 1, ReservedSlot::at_least(40., 40.)?)?;
    let layer = Canvas::grid(1, 1)?
        .subgrid(0, 0, leaf)?
        .name_panel(0, 0, "d")?;
    let local = PanelPath::from("i").panel_named("d");
    let root_owner = PanelPath::from("l").panel_named("i").panel_named("d");
    let child = Canvas::grid(1, 1)?
        .subgrid(0, 0, layer)?
        .name_panel(0, 0, "i")?
        .panel_placement(Placement::in_slot(&blue, 0, 1)?.slot_owner(&local)?)?;
    let parent = Canvas::grid(1, 2)?
        .subgrid(0, 0, &child)?
        .name_panel(0, 0, "l")?
        .subgrid(0, 1, &child)?
        .name_panel(0, 1, "r")?
        .panel_placement(Placement::in_slot(&green, 0, 1)?.slot_owner(&root_owner)?)?
        .size(800, 400);
    let out = parent.render()?;
    let report = out.layout_report()?;
    let px = out.pixels()?;
    for (name, color) in [("l", [0, 255, 0, 255]), ("r", [0, 0, 255, 255])] {
        let owner = PanelPath::from(name).panel_named("i").panel_named("d");
        let rect = report.rect(&RectRef::slot(0, 1).slot_owner(&owner)?)?;
        let (cx, cy) = (
            rect.left() + rect.width() / 2.0,
            rect.top() + rect.height() / 2.0,
        );
        assert_eq!(pixel(&px, cx, cy), color);
    }
    Ok(())
}

#[test]
fn live_inset_placement_can_paint_before_its_free_provider() -> crate::Result<()> {
    use crate::composition::{ObjectFit, Placement};
    use crate::layout::{InkExtent, PanelOrder};

    let host = scatter().inset(scatter(), LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?)?;
    let canvas = Canvas::grid(1, 2)?
        .size(1040, 480)
        .reserve(0, 1, (200., 200.))?
        .panel_at(host, ("chart", LayoutRect::pixels(0., 0., 460., 400.)?))?;
    let inset = PanelPath::from("chart").inset(0);
    let layer = canvas.element_ref(ElementQuery::root().panel(inset).slot(LayerSlot::Primary))?;
    let canvas = canvas
        .panel_placement((
            "copy",
            Placement::in_slot(&layer, 0, 1)?.fit(ObjectFit::Fill),
        ))?
        .move_free_panels(["copy"], PanelOrder::Below)?;
    assert!(canvas.clone().remove_free_panels(["chart"]).is_err());

    // Planning must already contain the copied ink; publishing a second scene
    // would mask missing captures when the provider is later in paint order.
    let publications = || CANVAS_SCENE_RENDER_CALLS.with(std::cell::Cell::get);
    let before = publications();
    let report = canvas.layout_report()?;
    assert_eq!(publications(), before);
    assert_eq!(
        report.rect(&RectRef::panel("copy"))?,
        report.rect(&RectRef::slot(0, 1))?
    );
    let paints = report.paint_order();
    let position = |owner: &PanelPath| {
        paints
            .iter()
            .position(|batch| batch.owner() == owner && batch.ink() != InkExtent::Empty)
            .unwrap()
    };
    assert!(position(&canvas.free_panel_path("copy").unwrap()) < position(layer.panel()));
    Ok(())
}

#[test]
fn child_slot_descendant_refs_follow_mount_identity() -> crate::Result<()> {
    use crate::composition::{ObjectFit, Placement};
    use crate::errors::DiagnosticKind;
    use crate::layout::BadgeLayout;
    let sub = Canvas::grid(1, 2)?
        .panel(0, 0, Element::text("station"))?
        .panel(
            0,
            1,
            Element::group([Element::text("signal")]).layout(BadgeLayout)?,
        )?;
    let make = || {
        Canvas::grid(1, 2)?
            .size(720, 310)
            .panel(0, 0, &sub)?
            .reserve(0, 1, ReservedSlot::at_least(125., 90.)?)
    };
    let page = make()?;
    let frame = page.render_for_picking()?;
    let mount = |canvas: &Canvas| {
        Canvas::grid(1, 2)?
            .size(1650, 520)
            .panel(0, 0, canvas)?
            .panel(0, 1, canvas)
    };
    let mut pins = Vec::new();
    for column in 0..2 {
        let panel = PanelPath::from((0, 0)).panel(0, column);
        let reference = frame
            .elements()
            .iter()
            .filter_map(|hit| hit.reference())
            .find(|reference| {
                reference.panel() == &panel && frame.output().text_metrics(*reference).is_ok()
            })
            .cloned()
            .expect("local element reference");
        let pin = Placement::in_slot(&reference, 0, 1)?.fit(ObjectFit::Contain);
        let with = page.clone().panel_placement(pin.clone())?;
        let out = mount(&with)?.render()?;
        let svg = out.encode(crate::output::Format::svg().preserve_text(true))?;
        let text = std::str::from_utf8(&svg).unwrap();
        let label = ["station", "signal"][column];
        assert_eq!(text.matches(&format!(">{label}</text>")).count(), 4);
        pins.push(pin);
    }
    let stale = page
        .clone()
        .set_panel(0, 0, &sub)?
        .panel_placement(pins[0].clone())?;
    let foreign = make()?.panel_placement(pins[1].clone())?;
    for rejected in [stale, foreign] {
        let error = mount(&rejected)?.render().unwrap_err();
        assert!(error.diagnostic().is_some_and(|diagnostic| {
            matches!(diagnostic.kind(), DiagnosticKind::StaleReference { .. })
        }));
    }
    Ok(())
}

#[test]
fn child_slot_projection_reads_only_its_own_mounted_panel() -> crate::Result<()> {
    use crate::composition::Placement;
    use crate::coordinates::Transform2D;
    use crate::elements::ElementQuery;
    use crate::output::Format;
    let plot = || {
        Plot::scatter(
            NumericValues::new("x", [0., 20.]),
            NumericValues::new("y", [0., 20.]),
        )
    };
    let label = Element::text("HERE").at((5., 10.), Transform2D::data())?;
    let src = Plot::drawing().add(label.name("here")?)?;
    let reference = src.element_ref(ElementQuery::default().name("here"))?;
    let snapshot = src.read_element(&reference)?;
    let child = Canvas::grid(1, 3)?
        .size(750, 400)
        .panel(0, 0, plot())?
        .name_panel(0, 0, "plot")?
        .reserve(0, 1, ReservedSlot::at_least(100., 80.)?)?
        .reserve(0, 2, ReservedSlot::at_least(100., 80.)?)?
        .panel_placement(
            Placement::in_slot(snapshot.clone(), 0, 1)?.projection_from(PanelPath::from("plot")),
        )?
        .panel_placement(Placement::in_slot(snapshot, 0, 2)?)?;
    let outer = Canvas::grid(1, 2)?
        .size(1700, 500)
        .panel(0, 0, &child)?
        .panel(0, 1, plot().y_limits(100., 200.))?
        .name_panel(0, 1, "plot")?;
    let svg = outer.render()?.encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        String::from_utf8_lossy(&svg)
            .matches(">HERE</text>")
            .count(),
        2
    );
    Ok(())
}

#[test]
fn local_panel_edits_preserve_identity_and_clear_only_the_requested_field() -> crate::Result<()> {
    use crate::elements::ElementEditField as F;
    use crate::layout::BadgeLayout;
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(13.)?;
    let badge = Element::group([Element::text(crate::Text::new("before").style(style))])
        .layout(BadgeLayout)?;
    let child = Canvas::free().panel_at(badge, ("badge", LayoutRect::fraction(0., 0., 1., 1.)?))?;
    let page = Canvas::grid(1, 3)?
        .size(900, 400)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?
        .panel(0, 2, scatter())?;
    let badge_at = |col| {
        page.element_ref(ElementQuery::root().panel(PanelPath::from((0, col)).panel_named("badge")))
    };
    let root = badge_at(0)?;
    let title = page.element_ref(ElementQuery::children(&root))?;
    let other = page.element_ref(ElementQuery::children(&badge_at(1)?))?;
    let plot = page.element_ref(
        ElementQuery::root()
            .panel((0, 2).into())
            .slot(LayerSlot::Primary),
    )?;
    assert!(page
        .element_info(&title)?
        .editable_fields()
        .contains(&F::Text));
    assert!(!page
        .element_info(&root)?
        .editable_fields()
        .contains(&F::Text));
    let edited = page.clone().edit_elements(
        [title.clone()],
        [ElementEdit::text("after"), ElementEdit::font_size(24.)?],
    )?;
    assert_eq!(edited.element_properties(&title)?.font_size()?, Some(24.));
    assert_eq!(edited.element_properties(&other)?.font_size()?, Some(13.));
    let out = edited.render()?;
    let cleared = edited
        .clone()
        .edit_elements([title.clone()], ElementEdit::clear(F::FontSize))?;
    assert_eq!(cleared.element_properties(&title)?.font_size()?, Some(13.));
    assert_eq!(
        cleared
            .element_properties(&title)?
            .text()?
            .unwrap()
            .semantic_text()?,
        "after"
    );
    assert_eq!(page.element_properties(&title)?.font_size()?, Some(13.));
    let before = cleared.render()?;
    assert!(
        out.text_metrics(&title)?.lines()[0].advance()
            > before.text_metrics(&title)?.lines()[0].advance()
    );
    let hidden = edited
        .clone()
        .edit_elements([root.clone(), plot.clone()], ElementEdit::visible(false))?;
    assert!(!hidden.element_info(&root)?.visible() && !hidden.element_info(&plot)?.visible());
    assert!(edited
        .clone()
        .edit_elements([plot.clone(), title.clone()], ElementEdit::text("invalid"))
        .is_err());
    assert!(edited
        .clone()
        .edit_elements([title.clone(), root], ElementEdit::visible(false))
        .is_err());
    assert!(edited
        .clone()
        .edit_elements(
            [title],
            ElementEdit::transform(crate::coordinates::Transform2D::data())
        )
        .is_err());
    Ok(())
}

#[test]
fn local_record_edits_survive_readback_without_becoming_declaration_defaults() -> crate::Result<()>
{
    let page = Canvas::grid(1, 1)?.panel(0, 0, Element::points([10., 30.], [15., 15.])?)?;
    let points = page.element_ref(ElementQuery::root())?;
    let row = points.row_slot(1);
    let edited = page
        .clone()
        .edit_elements([row.clone()], ElementEdit::visible(false))?;
    assert_eq!(edited.element_properties(&row)?.visible()?, Some(false));
    assert_eq!(edited.element_properties(&points)?.visible()?, None);
    assert!(edited
        .clone()
        .edit_elements([points.clone(), row.clone()], ElementEdit::visible(true))
        .is_err());
    let copy = Canvas::grid(1, 1)?.panel(0, 0, edited.read_element(&points)?)?;
    let fresh = copy.element_ref(ElementQuery::root())?;
    let frame = copy.render()?;
    assert!(!frame.drawn_element(&fresh.row_slot(0))?.is_empty());
    assert!(frame
        .drawn_element(&fresh.row_slot(1))
        .unwrap_err()
        .to_string()
        .contains("hidden"));
    assert!(!page.render()?.drawn_element(&row)?.is_empty());
    Ok(())
}

#[test]
fn local_structure_updates_only_the_changed_group_and_retires_replaced_births() -> crate::Result<()>
{
    use crate::elements::LayerOrder;
    let leaf = Element::rect(0., 0., 12., 8.)?;
    let group = Element::group([leaf.clone(), leaf.clone()]).name("station")?;
    let tree =
        Element::group([group.clone(), leaf.clone(), leaf.clone(), leaf.clone()]).name("outer")?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, tree)?;
    let page = Canvas::grid(1, 2)?
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let panel = |col| ElementQuery::root().panel(PanelPath::from((0, col)).panel(0, 0));
    let root = page.element_ref(panel(0))?;
    let other = page.element_ref(panel(1))?;
    let other_station = page.element_ref(ElementQuery::children(&other).name("station"))?;
    let kids = page.elements(ElementQuery::children(&root))?;
    let [station, a, b, c] = kids.as_slice() else {
        panic!()
    };
    let inner = page.elements(ElementQuery::children(station))?;
    let frozen = page.render()?;
    assert!(page
        .clone()
        .move_elements([root.clone()], LayerOrder::Above)
        .is_err());
    assert!(page.clone().remove_elements([root.clone()]).is_err());
    assert!(page
        .clone()
        .move_elements([a.clone()], LayerOrder::after(&other_station))
        .is_err());
    assert!(page
        .clone()
        .move_elements([a.clone()], LayerOrder::before(a))
        .is_err());
    assert!(page
        .clone()
        .remove_elements([station.clone(), inner[0].clone()])
        .is_err());
    let hosted = leaf
        .clone()
        .transform(crate::coordinates::Transform2D::data());
    assert!(page.clone().replace_element(station, hosted).is_err());
    let responsive = group.clone().layout(crate::layout::BadgeLayout)?;
    assert!(page.clone().replace_element(station, responsive).is_err());
    let moved = page.move_elements([c.clone(), a.clone()], LayerOrder::before(station))?;
    assert_eq!(
        moved.elements(ElementQuery::children(&root))?,
        [a.clone(), c.clone(), station.clone(), b.clone()]
    );
    assert_eq!(moved.element_info(station)?.order(), 2);
    let short = moved.remove_elements([a.clone(), inner[0].clone(), b.clone()])?;
    assert_eq!(short.element_info(&inner[1])?.order(), 0);
    assert_eq!(short.element_info(station)?.order(), 1);
    assert!(short.read_element(&inner[0]).is_err());
    let replaced = short.replace_element(station, group.name("ignored")?)?;
    let current = replaced.element_ref(ElementQuery::children(&root).name("station"))?;
    assert_eq!(replaced.element_info(&current)?.order(), 1);
    assert!(replaced.read_element(station).is_err() && replaced.read_element(&inner[1]).is_err());
    assert!(frozen.drawn_element(&inner[1]).is_ok() && frozen.drawn_element(&current).is_err());
    assert_eq!(replaced.element_info(c)?.order(), 0);
    let final_page = replaced.replace_element(&root, leaf)?;
    assert_eq!(
        final_page
            .element_info(&final_page.element_ref(panel(0))?)?
            .name(),
        Some("outer")
    );
    assert!(final_page.read_element(&root).is_err() && final_page.read_element(c).is_err());
    assert!(final_page.read_element(&other_station).is_ok());
    Ok(())
}

#[test]
fn placements_guard_their_own_local_births_at_each_enclosing_canvas() -> crate::Result<()> {
    use crate::{composition::Placement, elements::LayerOrder};
    let piece = Element::rect(0., 0., 12., 8.)?;
    let group = Element::group([piece.clone(), piece.clone(), piece.clone()]);
    let child = Canvas::free()
        .size(300, 200)
        .panel_at(group, ("tile", LayoutRect::pixels(0., 0., 130., 100.)?))?;
    let tile = child.element_ref(ElementQuery::root())?;
    let first = child.elements(ElementQuery::children(&tile))?[0].clone();
    let child =
        child.panel_placement(("inner", Placement::boxed(&first, (145., 20., 65., 60.))?))?;
    let page = Canvas::grid(1, 2)?
        .size(900, 500)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let address = |col| ElementQuery::root().panel(PanelPath::from((0, col)).panel_named("tile"));
    let left = page.element_ref(address(0))?;
    let right = page.element_ref(address(1))?;
    let l = page.elements(ElementQuery::children(&left))?;
    let r = page.elements(ElementQuery::children(&right))?;
    let page =
        page.panel_placement(("outer", Placement::boxed(&l[1], (400., 250., 100., 100.))?))?;
    assert!(page.clone().replace_element(&l[1], piece.clone()).is_err());
    assert!(page
        .clone()
        .remove_elements([l[2].clone(), r[0].clone()])
        .is_err());
    assert!(page.clone().replace_element(&right, piece.clone()).is_err());
    let moved = page.move_elements([l[1].clone()], LayerOrder::Below)?;
    let short = moved.remove_elements([r[1].clone(), l[2].clone()])?;
    let out = short.render()?;
    assert!(!out.drawn_element(&l[1])?.is_empty());
    let unlinked = short.remove_free_panels(["outer"])?;
    let replaced = unlinked.replace_element(&l[1], piece)?;
    assert!(replaced.element_info(&l[1]).is_err());
    assert!(replaced.element_info(&r[0]).is_ok());
    Ok(())
}

#[test]
fn scientific_live_placements_block_only_edits_that_break_a_valid_link() -> crate::Result<()> {
    use crate::{composition::Placement, Layer};
    let layer = Layer::new([Element::rect(0., 0., 1., 1.)?]);
    let chart = scatter().add(layer.clone())?;
    let child = Canvas::grid(1, 2)?.panel(0, 0, chart)?.panel(
        0,
        1,
        Element::group([Element::text("local")]),
    )?;
    let page = Canvas::grid(1, 2)?
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let address = |col| {
        ElementQuery::root()
            .panel(PanelPath::from((0, col)).panel(0, 0))
            .slot(LayerSlot::Added(0))
    };
    let left = page.element_ref(address(0))?;
    let right = page.element_ref(address(1))?;
    let link = Placement::boxed(&left, (0., 0., 90., 70.))?.projection_from(left.panel().clone());
    let linked = page.clone().panel_placement(("copy", link.clone()))?;
    assert!(linked.clone().remove_elements([left.clone()]).is_err());
    assert!(linked
        .clone()
        .replace_element(&left, layer.clone())
        .is_err());
    let local =
        linked.element_ref(ElementQuery::root().panel(PanelPath::from((0, 0)).panel(0, 1)))?;
    let text = linked.element_ref(ElementQuery::children(&local))?;
    assert!(linked
        .clone()
        .remove_elements([left.clone(), text.clone()])
        .is_err());
    let remaining = linked.remove_elements([right.clone(), text.clone()])?;
    assert!(remaining.element_info(&right).is_err());
    assert!(remaining.element_info(&text).is_err());
    remaining.element_info(&left)?;
    let removed = remaining
        .remove_free_panels(["copy"])?
        .remove_elements([left.clone()])?;
    assert!(removed.element_info(&left).is_err());
    let stale = page.replace_element(&left, layer)?.panel_placement(link)?;
    let fresh = stale.element_ref(address(0))?;
    let cleared = stale.remove_elements([fresh.clone()])?;
    assert!(cleared.element_info(&fresh).is_err());
    Ok(())
}
