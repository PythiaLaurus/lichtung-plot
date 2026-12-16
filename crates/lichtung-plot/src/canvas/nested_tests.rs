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
    let ticks = MinorTicks::positions([10., 90.])?
        .show_labels(true)
        .format(Some(format));
    let base = Plot::scatter(
        NumericValues::new("x", [0., 100.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_tick_generation(locator)
    .x_minor_ticks(ticks);
    let equal = base.clone().aspect(Aspect::Equal);
    let child = Canvas::free()
        .panel_at(&equal, ("one", LayoutRect::pixels(0., 0., 530., 340.)?))?
        .panel_at(&base, ("two", LayoutRect::pixels(535., 0., 760., 375.)?))?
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
    let area = report.rect(&RectRef::plot_area(path("one")))?;
    let ink = out
        .text_metrics_in(&path("one"), TextTarget::tick_label(AxisRef::X, 0))?
        .page_logical_bounds()
        .unwrap();
    assert!((ink.left() + ink.width() * 0.5 - area.left()) / area.width() < 0.5);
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
    let child = Canvas::free()
        .panel_at(panel(0)?, ("a", LayoutRect::fraction(0., 0., 0.48, 1.)?))?
        .panel_at(panel(11)?, ("b", LayoutRect::fraction(0.52, 0., 0.48, 1.)?))?
        .range_group(AxisRef::Y, ["a", "b"])?;
    let page = Canvas::grid(1, 1)?.size(1260, 960);
    let frame = page.panel(0, 0, child)?.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let q = |name: &str| -> crate::Result<[f64; 4]> {
        let path = PanelPath::from((0, 0)).panel_named(name);
        let area = report.rect(&RectRef::plot_area(&path))?;
        let point = |offset: i128| -> crate::Result<f64> {
            let p = frame.project_in(&path, (1., at(offset)?))?.unwrap();
            Ok((p.1 - area.top()) / area.height())
        };
        Ok([point(0)?, point(2)?, point(11)?, point(13)?])
    };
    let (a, b) = (q("a")?, q("b")?);
    assert!(((a[1] - a[0]) / (a[3] - a[0]) - 2. / 13.).abs() < 1e-3);
    assert!((a[3] - a[0]).abs() <= 1.001 && (a[3] - a[0]).abs() > 0.7);
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-3));
    Ok(())
}
