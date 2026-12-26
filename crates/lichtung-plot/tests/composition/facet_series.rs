use lichtung_plot::{
    data::SourceRows,
    elements::ElementQuery,
    kind,
    layout::{FacetCell, FacetLayout, FacetPlotSource, FacetScales, PanelPath},
    Canvas, NumericFormat, NumericValues as N, Plot, Result,
};
use std::sync::{Arc, Mutex};

#[test]
fn mounted_facets_preserve_original_keys_occurrences_and_records() -> Result<()> {
    let observed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&observed);
    let points = Plot::scatter(N::new("x", [1., 2., 3.]), N::new("y", [2., 4., 3.]))
        .source_rows(SourceRows::new([4, 908, 5])?)
        .y_tick_format(NumericFormat::default().value_function(move |v| {
            let owner = v.set().owner();
            assert_eq!(owner.canvas_cell(), None);
            seen.lock().unwrap().push(owner.facet_cell().cloned());
            v.format_builtin()
        }));
    let line = Plot::line(N::new("x", [0., 4.]), N::new("y", [0., 5.]));
    let items: [(FacetCell, &dyn FacetPlotSource); 2] = [
        (FacetCell::single(1), &points),
        (FacetCell::single("1"), &line),
    ];
    let facets = Plot::facet_series(items, FacetLayout::wrap(2)?)?;
    let a = PanelPath::root().facet(1);
    let b = PanelPath::root().facet("1");
    let first = facets.element_ref(ElementQuery::root().panel(a.clone()))?;
    let second = facets.element_ref(ElementQuery::root().panel(b.clone()))?;
    let host = Canvas::grid(1, 2)?
        .panel(0, 0, &facets)?
        .panel(0, 1, &facets)?
        .name_panel(0, 1, "right")?
        .size(1640, 540);
    let changed = facets.replace_panel(&a, line.erase())?;
    changed.element_info(&second)?;
    assert!(changed.element_info(&first).is_err());
    changed.get_panel(&a)?.try_into_family::<kind::Line>()?;
    assert!(observed.lock().unwrap().is_empty());
    let frame = host.render_for_picking()?;
    for i in 0..2 {
        let path = PanelPath::from((0, i)).facet(1);
        assert!(frame
            .output()
            .text_metrics_in(&path, lichtung_plot::TextTarget::facet_strip(0))?
            .visible_bounds()
            .is_some());
        let xy = frame.project_in(&path, (2., 4.))?.unwrap();
        let hits = frame.hit_test(xy)?;
        assert_eq!(hits[0].source_rows().unwrap().as_slice(), [908]);
        assert_eq!(hits[0].element().unwrap().panel(), &path);
        assert!(frame
            .project_in(&PanelPath::from((0, i)).panel(0, 0), (2., 4.))
            .is_err());
    }
    assert_eq!(
        frame.project_in(&PanelPath::from("right").facet(1), (2., 4.))?,
        frame.project_in(&PanelPath::from((0, 1)).facet(1), (2., 4.))?
    );
    let observed = observed.lock().unwrap();
    assert!(!observed.is_empty());
    assert!(observed
        .iter()
        .all(|k| k.as_ref() == Some(&FacetCell::single(1))));
    Ok(())
}

#[test]
fn repeated_facets_pick_real_regions_and_keep_edits_local() -> Result<()> {
    use lichtung_plot::{elements::ElementEdit, layout::MarginalRegion::Joint};

    let x = N::new("t", [1., 2., 4.]);
    let y = N::new("v", [10., 13., 11.]);
    let ids = SourceRows::new([5, 66, 9])?;
    let matrix = Plot::matrix(vec![x.clone(), y.clone()]).source_rows(ids.clone());
    let joint = Plot::marginal(x, y).source_rows(ids);
    let panels = Plot::facet_series(
        [("M", matrix.erase()), ("J", joint.erase())],
        FacetLayout::column(),
    )?
    .column_order(["J", "M"])?;
    let canvas = Canvas::grid(2, 1)?
        .panel(0, 0, &panels)?
        .panel(1, 0, &panels)?
        .size(1400, 1100);
    let region = |row| PanelPath::from((row, 0)).facet("J").marginal(Joint);
    let points = canvas.element_ref(ElementQuery::root().panel(region(0)))?;
    let edited = canvas.edit_elements([points.row_id(66)], [ElementEdit::visible(false)])?;
    let frame = edited.render_for_picking()?;
    let hits = |p: &PanelPath| frame.hit_test(frame.project_in(p, (2., 13.))?.unwrap());
    assert!(hits(&region(0))?.is_empty());
    for path in [
        region(1),
        PanelPath::from((0, 0)).facet("M").matrix("t", "v"),
    ] {
        let hits = hits(&path)?;
        assert_eq!(hits[0].panel(), &path);
        assert_eq!(hits[0].source_rows().unwrap().as_slice(), [66]);
        edited.element_info(hits[0].element().unwrap().reference().unwrap())?;
    }
    Ok(())
}

#[test]
fn regional_axes_follow_the_mounted_child_after_reordering() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
        layout::{MarginalRegion::Right, RectRef},
    };
    let x = N::new("t", [1., 2., 3.]);
    let y = N::new("v", [4., 5., 6.]);
    let points = Plot::scatter(x.clone(), y.clone());
    let matrix = Plot::matrix(vec![x.clone(), y.clone()]).lower(&points)?;
    let joint = Plot::marginal(x, y).right(points)?;
    let children = [("A", matrix.erase()), ("B", joint.erase())];
    let pair = PanelPath::root().facet("A").matrix("t", "v");
    let right = PanelPath::root().facet("B").marginal(Right);
    let target = ViewTarget::members([pair.clone(), right.clone()])?;
    let frame = Plot::facet_series(children, FacetLayout::column())?
        .axis_in(target, AxisRef::X, AxisOptions::new().limits(0., 10.)?)?
        .column_order(["B", "A"])?
        .size(1900, 900)
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    for (path, xy) in [(pair, (2., 5.)), (right, (5., 2.))] {
        let rect = report.rect(&RectRef::plot_area(&path))?;
        let (x, y) = frame.project_in(&path, xy)?.unwrap();
        assert!(frame
            .hit_test((x, y))?
            .iter()
            .any(|hit| hit.panel() == &path
                && hit
                    .element()
                    .is_some_and(|e| e.role() == lichtung_plot::elements::ElementRole::Point)));
        assert!((x - rect.left() - rect.width() * xy.0 / 10.).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn matrix_never_supplies_a_shared_window_or_track_span() -> Result<()> {
    use lichtung_plot::{coordinates::AxisRef, layout::FacetSpace};
    let t = N::new("t", [1., 2., 4.]);
    let v = N::new("v", [10., 13., 11.]);
    let a = Plot::matrix(vec![t.clone(), v.clone()]);
    let b = Plot::marginal(t, v).x_limits(0., 6.);
    let series = Plot::facet_series(
        [("A", a.erase()), ("B", b.clone().erase())],
        FacetLayout::column(),
    )?;
    series.preflight()?;
    let path = PanelPath::root().facet("A");
    let host = Canvas::grid(1, 1)?.panel(0, 0, &series)?;
    let Err(error) = host.range_group(AxisRef::X, [PanelPath::from((0, 0)).facet("A")]) else {
        panic!("Matrix admitted to a shared x range")
    };
    assert!(error
        .to_string()
        .contains("range sharing requires a single axis pair"));
    let error = series
        .clone()
        .facet_space(FacetSpace::ByXSpan)
        .preflight()
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("FacetSpace x: Matrix has no unique span"));
    let conflict = series.replace_panel(&path, b.x_limits(0., 9.))?;
    assert!(conflict
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("x-range group has conflicting explicit windows"));
    conflict.facet_scales(FacetScales::FreeX)?.preflight()
}

#[test]
fn sparse_grid_shares_only_requested_domains_at_preparation() -> Result<()> {
    let a = Plot::line(N::new("x", [0., 1.]), N::new("y", [1., 2.])).y_limits(0., 3.);
    let b = Plot::line(N::new("x", [7., 9.]), N::new("y", [7., 9.])).y_limits(6., 10.);
    let grid = Plot::facet_series(
        [(("B", 2), &b), (("A", 1), &a), (("B", 1), &b)],
        FacetLayout::grid(),
    )?
    .size(900, 800);
    assert!(grid.get_panel(&PanelPath::root().facet(("A", 2))).is_err());
    assert!(grid
        .get_panel(&PanelPath::root().facet(FacetCell::single(("A", 1))))
        .is_err());
    let message = grid.preflight().unwrap_err().to_string();
    assert!(
        message.contains("y-range") && message.contains("\"B\"") && message.contains("\"A\""),
        "{message}"
    );
    let frame = grid
        .facet_scales(FacetScales::FreeY)?
        .render_for_picking()?;
    let cells = frame.output().layout_report()?.grid_cells();
    assert_eq!(
        cells
            .iter()
            .map(|c| (c.row(), c.column()))
            .collect::<Vec<_>>(),
        [(0, 0), (0, 1), (1, 1)]
    );
    let lower = PanelPath::root().facet(("A", 1));
    let upper = PanelPath::root().facet(("B", 2));
    let left = frame.project_in(&upper, (1., 8.))?.unwrap();
    let right = frame.project_in(&lower, (8., 2.))?.unwrap();
    let corner = frame
        .project_in(&PanelPath::root().facet(("B", 1)), (1., 8.))?
        .unwrap();
    assert!(left.0 < corner.0 && corner.1 < right.1);
    let fraction = |path: &PanelPath, xy| -> Result<_> {
        let area = frame
            .output()
            .layout_report()?
            .rect(&lichtung_plot::layout::RectRef::plot_area(path))?;
        let x = frame.project_in(path, xy)?.unwrap().0;
        Ok((x - area.left()) / area.width())
    };
    assert!((fraction(&lower, (1., 2.))? - fraction(&upper, (1., 8.))?).abs() < 1e-5);
    for (cell, (x, y)) in cells.iter().zip([left, corner, right]) {
        let rect = cell.allocated();
        assert!((rect.left()..rect.left() + rect.width()).contains(&x));
        assert!((rect.top()..rect.top() + rect.height()).contains(&y));
    }
    Ok(())
}

#[test]
fn targeted_edits_follow_the_key_across_replacement_and_mounting() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef},
        elements::{ElementEdit, ElementRole, GuideSpec, ViewTarget},
        Theme,
    };
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]))
        .default_theme(Theme::publication());
    let site = PanelPath::root().facet("all");
    let series = Plot::facet_series([("all", &plot), ("other", &plot)], FacetLayout::column())?
        .theme_in(site.clone(), Theme::publication())?
        .axis_in(
            ViewTarget::facet("all"),
            AxisRef::X,
            AxisOptions::default().limits(0., 10.)?,
        )?
        .guide(GuideSpec::vertical(8.).facet("all"));
    let child = series.get_panel(&site)?;
    assert!(child.get_theme().is_some());
    assert!(child
        .render_for_picking()?
        .elements()
        .iter()
        .all(|e| e.role() != ElementRole::ReferenceLine));
    let layer = &series.elements(ElementQuery::root().panel(site.clone()))?[1];
    let leaf = series.element_ref(ElementQuery::children(layer))?;
    assert_eq!(
        series
            .read_element(&leaf)?
            .get_element()
            .unwrap()
            .get_guide()
            .unwrap()
            .get_facet(),
        Some(&FacetCell::single("all"))
    );
    let replaced = series
        .theme_in(ViewTarget::facet("all"), None)?
        .replace_panel(&site, child)?;
    let child = replaced.get_panel(&site)?;
    assert!(child.get_theme().is_none() && child.get_default_theme().is_some());
    let mounted = Canvas::grid(1, 1)?
        .panel(0, 0, &replaced)?
        .size(960, 460)
        .render_for_picking()?;
    let mut marks = mounted
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::ReferenceLine);
    let mark = marks.next().unwrap();
    assert_eq!(mark.panel(), &PanelPath::from((0, 0)).facet("all"));
    assert!(marks.next().is_none());
    let (x, _) = mounted.project_in(mark.panel(), (8., 1.5))?.unwrap();
    let ink = mark.visible_bounds().unwrap();
    assert!((ink.left()..=ink.left() + ink.width()).contains(&x));
    let root = &replaced.elements(ElementQuery::root().panel(site.clone()))?[1];
    let guide = replaced.element_ref(ElementQuery::children(root))?;
    let hidden = replaced
        .edit_elements([guide], [ElementEdit::visible(false)])?
        .replace_panel(&site, &plot)?;
    assert!(hidden
        .render_for_picking()?
        .elements()
        .iter()
        .all(|e| e.role() != ElementRole::ReferenceLine));
    let error = hidden
        .guide(GuideSpec::horizontal(1.).facet("absent"))
        .preflight()
        .unwrap_err();
    assert!(error.to_string().contains("unknown facet") && error.to_string().contains("absent"));
    Ok(())
}

#[test]
fn replacing_a_drawing_primary_after_a_guide_keeps_it_on_the_child() -> Result<()> {
    use lichtung_plot::elements::{GuideSpec, LayerSlot};

    let drawing = Plot::line(N::new("x", [1., 2.]), N::new("y", [2., 3.])).into_drawing();
    let points = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 2.]));
    let donor = points.read_element(&points.element_ref(ElementQuery::root())?)?;
    let path = PanelPath::root().facet("A");
    let roots = ElementQuery::root().panel(path.clone());
    let series = Plot::facet_series([("A", drawing)], FacetLayout::row())?
        .guide(GuideSpec::vertical(1.5).facet("A"));
    let primary = series.element_ref(roots.clone().slot(LayerSlot::Primary))?;
    let changed = series.replace_element(&primary, donor)?;
    let child = changed.get_panel(&path)?;
    assert_eq!(child.elements(ElementQuery::root())?.len(), 1);
    let child_frame = child.render_for_picking()?;
    let point = child_frame.project((1., 3.))?.unwrap();
    assert_eq!(
        child_frame.hit_test(point)?[0].element().unwrap().role(),
        lichtung_plot::elements::ElementRole::Point
    );
    let remounted = changed.replace_panel(&path, &points)?;
    assert_eq!(remounted.elements(roots.clone())?.len(), 2);
    let guide = remounted.elements(roots.clone())?[1].clone();
    let cleared = remounted
        .remove_elements([guide])?
        .replace_panel(&path, child)?;
    assert_eq!(cleared.elements(roots)?.len(), 1);
    assert!(cleared
        .render_for_picking()?
        .elements()
        .iter()
        .all(|m| m.role() != lichtung_plot::elements::ElementRole::ReferenceLine));
    Ok(())
}

#[test]
fn moving_b_first_preserves_live_owners_and_retains_only_its_guide() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef},
        data::DataRole,
        elements::{ElementEdit, ElementRole, GuideSpec},
        Theme,
    };
    let line = Plot::line(N::new("Hz", [0., 100.]), N::new("mW", [1., 2.]));
    let scatter = Plot::scatter(N::new("Hz", [30., 60.]), N::new("mW", [2., 4.]))
        .source_rows(SourceRows::new([7, 908])?);
    let a = PanelPath::root().facet("A");
    let b = PanelPath::root().facet("B");
    let root = Plot::facet_series(
        [("A", line.clone().erase()), ("B", scatter.erase())],
        FacetLayout::column(),
    )?
    .size(1220, 490)
    .axis_in(a.clone(), AxisRef::X, AxisOptions::new().limits(0., 100.)?)?
    .theme_in(b.clone(), Theme::science())?
    .guide(GuideSpec::vertical(50.).facet("B"));
    let original_a = root.element_ref(ElementQuery::root().panel(a.clone()))?;
    let layers = root.elements(ElementQuery::root().panel(b.clone()))?;
    let guide = root.element_ref(ElementQuery::children(&layers[1]))?;
    let y = root
        .data_roles_in(&b)?
        .into_iter()
        .find(|r| r.role() == Some(DataRole::Y))
        .unwrap();
    let root = root.edit_elements([guide.clone()], [ElementEdit::line_width(3.5)?])?;
    let before = root.render_for_picking()?;
    let old = before.project_in(&b, (60., 4.))?.unwrap();
    let moved = root.clone().column_order(["B", "A"])?;
    assert_eq!(moved.data(y.reference())?.numeric()?.get(1), Some(Some(4.)));
    assert_eq!(moved.element_properties(&guide)?.line_width()?, Some(3.5));
    assert_eq!(
        moved.elements(ElementQuery::root().panel(b.clone()))?,
        layers
    );
    let frame = moved.render_for_picking()?;
    let now = frame.project_in(&b, (60., 4.))?.unwrap();
    assert!(now.0 < frame.project_in(&a, (60., 1.))?.unwrap().0);
    assert!(old.0 > now.0);
    assert_eq!(before.project_in(&b, (60., 4.))?, Some(old));
    assert_eq!(
        before.hit_test(old)?[0].source_rows().unwrap().as_slice(),
        [908]
    );
    assert_eq!(
        frame.hit_test(now)?[0].source_rows().unwrap().as_slice(),
        [908]
    );
    let first = frame.output().layout_report()?.grid_cells()[0].allocated();
    assert!(frame.project_in(&b, (5., 2.))?.unwrap().0 >= first.left());
    let replaced = moved.replace_panel(&b, line)?;
    replaced.element_info(&original_a)?;
    assert!(replaced.element_info(&layers[0]).is_err());
    assert!(replaced.data(y.reference()).is_err());
    assert_eq!(replaced.get_panel(&b)?.get_theme(), Some(&Theme::science()));
    let guide_layer = &replaced.elements(ElementQuery::root().panel(b))?[1];
    let fresh = replaced.element_ref(ElementQuery::children(guide_layer))?;
    assert_eq!(
        replaced.element_properties(&fresh)?.line_width()?,
        Some(3.5)
    );
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, &replaced)?
        .size(1320, 580)
        .render_for_picking()?;
    let mut marks = nested
        .elements()
        .iter()
        .filter(|m| m.role() == ElementRole::ReferenceLine);
    assert_eq!(
        marks.next().unwrap().panel(),
        &PanelPath::from((0, 0)).facet("B")
    );
    assert!(marks.next().is_none());
    Ok(())
}

#[test]
fn order_requires_one_complete_permutation_before_scientific_preparation() -> Result<()> {
    use lichtung_plot::layout::{FacetKey, FacetMargin};
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 4.])).x_tick_format(
        NumericFormat::default().value_function(|_| panic!("order must not prepare")),
    );
    let keys = [
        FacetKey::raw(true),
        FacetKey::raw(1),
        FacetMargin::total(),
        FacetKey::raw(("N", "all")),
        FacetKey::nested([FacetKey::raw("N"), FacetMargin::total()])?,
    ];
    let series = |layout| {
        Plot::facet_series(
            keys.iter().cloned().map(|k| (FacetCell::single(k), &plot)),
            layout,
        )
    };
    let root = series(FacetLayout::wrap(2)?)?;
    let reject = |result: Result<_>, reason: &str| {
        let Err(error) = result else {
            panic!("accepted invalid order: {reason}")
        };
        assert!(error.to_string().contains(reason), "{error}");
    };
    reject(
        root.clone().row_order(keys.clone()),
        "row_order is not available",
    );
    reject(
        root.clone().column_order(keys[..4].iter().cloned()),
        "missing facet key",
    );
    let mut wrong = keys.clone();
    wrong[4] = FacetKey::raw("unknown");
    reject(root.clone().column_order(wrong), "unknown facet key");
    let mut repeated = keys.clone();
    repeated[4] = FacetKey::raw(1);
    reject(root.clone().column_order(repeated), "duplicate facet key");
    reject(
        root.clone()
            .column_order(std::iter::repeat_n(1, usize::MAX)),
        "storage length overflow",
    );
    reject(
        series(FacetLayout::row())?.column_order(keys.clone()),
        "column_order is not available",
    );
    reject(
        series(FacetLayout::column())?.row_order(keys.clone()),
        "row_order is not available",
    );
    for moved in [
        root.column_order(keys.iter().rev().cloned())?,
        series(FacetLayout::row())?.row_order(keys.iter().rev().cloned())?,
    ] {
        let roles = moved.data_roles()?;
        let paths = roles
            .iter()
            .filter(|r| r.role() == Some(lichtung_plot::data::DataRole::X))
            .map(|r| r.reference().owner().unwrap().panel().clone())
            .collect::<Vec<_>>();
        assert_eq!(
            paths,
            keys.iter()
                .rev()
                .cloned()
                .map(|key| PanelPath::root().facet(FacetCell::single(key)))
                .collect::<Vec<_>>()
        );
    }
    Ok(())
}

#[test]
fn subtotal_filter_looks_inside_nested_levels_but_not_raw_tuples() -> Result<()> {
    use lichtung_plot::layout::{FacetKey, FacetMargin, PanelSelection};
    let series = Plot::line(N::new("x", [1., 2.]), N::new("y", [3., 4.]));
    let ordinary = FacetKey::raw(("N", "all"));
    let subtotal = FacetKey::nested([FacetKey::raw("N"), FacetMargin::total()])?;
    let root = Plot::facet_series(
        [(subtotal.clone(), &series), (ordinary.clone(), &series)],
        FacetLayout::row(),
    )?;
    let selected = root.select_panels(&PanelSelection::new().margins(false))?;
    let edited = root.theme_in(selected, lichtung_plot::Theme::science())?;
    let path = PanelPath::root().facet(ordinary);
    assert_eq!(
        edited.get_panel(&path)?.get_theme(),
        Some(&lichtung_plot::Theme::science())
    );
    assert!(edited
        .get_panel(&PanelPath::root().facet(subtotal))?
        .get_theme()
        .is_none());
    Ok(())
}

#[test]
fn span_tracks_follow_reordered_windows_after_local_decorations_at_each_mount() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisInterval, AxisOptions, AxisRef, AxisScale},
        elements::ViewTarget,
        layout::{FacetSpace, RectRef},
        CategoryValues, Theme,
    };

    let points = Plot::scatter(N::new("x", [2., 8.]), N::new("y", [0., 1.]))
        .hue(CategoryValues::new("site", ["A", "B"])?)
        .title("Sample")
        .y_limits(0., 2.);
    let line = Plot::line(N::new("x", [2., 8.]), N::new("y", [0., 1.])).y_limits(0., 4.);
    let apart = line.clone().y_limits(0., 1.);
    let panels: [((_, _), &dyn FacetPlotSource); 3] = [
        (("N", "a"), &points),
        (("S", "a"), &line),
        (("N", "b"), &apart),
    ];
    let mut root =
        Plot::facet_series(panels, FacetLayout::grid())?.facet_scales(FacetScales::Free)?;
    assert_eq!(root.get_facet_space(), FacetSpace::Equal);
    root = root
        .facet_space(FacetSpace::ByBoth)
        .column_order(["b", "a"])?
        .theme_in(ViewTarget::facet(("N", "a")), Theme::science())?;
    for (key, hi) in [
        (("N", "a"), 10.),
        (("S", "a"), 100.),
        (("N", "b"), 100_000.),
    ] {
        let mut options = AxisOptions::new()
            .scale(AxisScale::Log10)
            .limits(1., hi)?
            .reversed(key.0 == "S");
        if key.1 == "b" {
            options = options.breaks([AxisInterval::open(10., 100.)?])?;
        }
        root = root.axis_in(ViewTarget::facet(key), AxisRef::X, options)?;
    }
    let host = Canvas::grid(1, 2)?
        .panel(0, 0, &root)?
        .panel(0, 1, &root)?
        .size(3000, 1100);
    let frame = host.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let q = 1. / 1024.;
    for col in 0..2 {
        let path = |key: (&str, &str)| PanelPath::from((0, col)).facet(key);
        let area = |key| report.rect(&RectRef::plot_area(path(key)));
        let na = area(("N", "a"))?;
        let sa = area(("S", "a"))?;
        let nb = area(("N", "b"))?;
        assert!(area(("S", "b")).is_err());
        assert!(nb.left() < na.left());
        assert!(frame.project_in(&path(("N", "b")), (50., 0.5))?.is_none());
        // Column a spans max(1,2) decades; b has four visible decades.
        assert!((na.width() - sa.width()).abs() <= q);
        assert!((nb.width() - 2. * na.width()).abs() <= 2. * q);
        assert!((na.height() - nb.height()).abs() <= q);
        assert!((sa.height() - 2. * na.height()).abs() <= 2. * q);
        let at = |x| frame.project_in(&path(("S", "a")), (x, 1.));
        assert!(at(2.)?.unwrap().0 > at(8.)?.unwrap().0);
    }
    Ok(())
}

#[test]
fn natural_span_columns_retrain_after_marker_clearance() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetSpace, RectRef},
        Theme,
    };
    let theme = Theme::publication();
    let points = theme.marks().get_points();
    let marks = theme.marks().clone().points(
        points
            .clone()
            .radii(points.get_radii().clone().scatter(45)?)?,
    )?;
    let plain = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]));
    let large = plain.clone().theme(theme.customize().marks(marks).build()?);
    let root = Plot::facet_series(
        [("large", &large), ("plain", &plain)],
        FacetLayout::column(),
    )?
    .facet_scales(FacetScales::Free)?
    .facet_space(FacetSpace::ByXSpan);
    let frame = root.render_for_picking()?;
    let measure = |key: &str| -> Result<_> {
        let path = PanelPath::root().facet(key);
        let width = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(path.clone()))?
            .width();
        let at = |x| frame.project_in(&path, (x, 0.));
        Ok((width, at(1.)?.unwrap().0 - at(0.)?.unwrap().0))
    };
    let (wide, dx) = measure("large")?;
    let (narrow, other) = measure("plain")?;
    // The windows differ after ink feedback, but one scientific unit has the same length.
    assert!(wide > narrow);
    assert!(wide - dx >= 2. * 45.);
    assert!((dx - other).abs() <= 3. / 1024.);
    Ok(())
}

#[test]
fn category_span_excludes_each_heatmaps_native_guide() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetSpace, RectRef},
        CategoryValues as C,
    };
    let heat = |names: &[&str], values: &[f64]| -> Result<_> {
        Ok(Plot::heatmap(
            C::new("x", names.iter().copied())?,
            C::new("y", vec!["row"; names.len()])?,
            N::new("fill", values.to_vec()),
        ))
    };
    let a = heat(&["a", "b"], &[1., 2.])?;
    let b = heat(&["c", "d", "e", "f"], &[1., 2., 3., 4.])?;
    let frame = Plot::facet_series([("A", a), ("B", b)], FacetLayout::column())?
        .facet_scales(FacetScales::FreeX)?
        .facet_space(FacetSpace::ByXSpan)
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let spacing = |name: &str, first: &str, second: &str| -> Result<f64> {
        let path = PanelPath::root().facet(name);
        let project = |key: &str| {
            frame.project_in(
                &path,
                (
                    lichtung_plot::data::RawKey::from(key),
                    lichtung_plot::data::RawKey::from("row"),
                ),
            )
        };
        Ok(project(second)?.unwrap().0 - project(first)?.unwrap().0)
    };
    assert!((spacing("A", "a", "b")? - spacing("B", "e", "f")?).abs() <= 2. / 1024.);
    let area = |key: &str| report.rect(&RectRef::plot_area(PanelPath::root().facet(key)));
    assert!((area("B")?.width() - 2. * area("A")?.width()).abs() <= 2. / 1024.);
    Ok(())
}

#[test]
fn unlabelled_panel_cannot_bridge_units_in_a_shared_window_or_span() -> Result<()> {
    use lichtung_plot::{
        formatting::{NumericUnit, NumericUnitPlacement},
        layout::FacetSpace,
    };
    let plain = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let format = |unit| {
        NumericFormat::default().unit(Some(NumericUnit::new(unit, NumericUnitPlacement::PerLabel)))
    };
    let seconds = plain.clone().x_tick_format(format("s")?);
    let meters = plain.clone().x_tick_format(format("m")?);
    let root = Plot::facet_series(
        [("A", plain), ("B", seconds), ("C", meters)],
        FacetLayout::column(),
    )?;
    let error = root.preflight().unwrap_err().to_string();
    for detail in [
        "shared x",
        "conflicting units",
        "\"B\"",
        "\"C\"",
        "\"s\"",
        "\"m\"",
    ] {
        assert!(error.contains(detail), "{error}");
    }
    let root = root.facet_scales(FacetScales::FreeX)?;
    root.clone().facet_space(FacetSpace::ByYSpan).preflight()?;
    let error = root
        .facet_space(FacetSpace::ByXSpan)
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("FacetSpace x") && error.contains("conflicting units"),
        "{error}"
    );
    Ok(())
}

#[test]
fn retained_strip_rewraps_before_natural_span_rows_are_allocated() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetEmpty, FacetSpace, RectRef},
        TextTarget, Theme,
    };
    let row = "Northern site with repeated winter observations";
    let plot = |k| {
        Plot::line(N::new("x", [0., k]), N::new("y", [0., k]))
            .x_limits(0., k)
            .y_limits(0., k)
    };
    let hole = PanelPath::root().facet((row, "b"));
    let theme = Theme::publication();
    let role = theme.typography().get_composition();
    let header = role.get_facet_header().clone().font_size(92.)?;
    let typography = theme
        .typography()
        .clone()
        .composition(role.clone().facet_header(header)?)?;
    let root = Plot::facet_series(
        [((row, "a"), plot(1.)), (("S", "b"), plot(2.))],
        FacetLayout::grid(),
    )?
    .facet_empty(FacetEmpty::Keep)?
    .facet_scales(FacetScales::Free)?
    .facet_space(FacetSpace::ByBoth)
    .theme_in(
        hole.clone(),
        theme.customize().typography(typography).build()?,
    )?;
    let out = root.render()?;
    let strip = out.text_metrics_in(&hole, TextTarget::facet_strip(0))?;
    assert!(strip.lines().len() > 1);
    let rect = out.layout_report()?.rect(&RectRef::panel(&hole))?;
    let ink = strip.visible_bounds().unwrap();
    assert!(ink.top() >= rect.top() && ink.top() + ink.height() <= rect.top() + rect.height());
    assert!(out
        .layout_report()?
        .rect(&RectRef::plot_area(&hole))
        .is_err());
    Ok(())
}
