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
    assert!(frame
        .project_in(&PanelPath::from("right").facet(1), (2., 4.))?
        .is_some());
    let observed = observed.lock().unwrap();
    assert!(!observed.is_empty());
    assert!(observed
        .iter()
        .all(|k| k.as_ref() == Some(&FacetCell::single(1))));
    Ok(())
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
    child.render()?;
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
    assert_eq!(
        marks.next().unwrap().panel(),
        &PanelPath::from((0, 0)).facet("all")
    );
    assert!(marks.next().is_none());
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
    assert!(hidden
        .guide(GuideSpec::horizontal(1.).facet("absent"))
        .preflight()
        .is_err());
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
    child.preflight()?;
    let remounted = changed.replace_panel(&path, &points)?;
    assert_eq!(remounted.elements(roots.clone())?.len(), 2);
    let guide = remounted.elements(roots.clone())?[1].clone();
    let cleared = remounted
        .remove_elements([guide])?
        .replace_panel(&path, child)?;
    assert_eq!(cleared.elements(roots)?.len(), 1);
    Ok(())
}
