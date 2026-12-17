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
    let grid =
        Plot::facet_series([(("B", 2), &b), (("A", 1), &a)], FacetLayout::grid())?.size(900, 800);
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
    let lower = PanelPath::root().facet(("A", 1));
    let upper = PanelPath::root().facet(("B", 2));
    let left = frame.project_in(&upper, (1., 8.))?.unwrap();
    let right = frame.project_in(&lower, (8., 2.))?.unwrap();
    assert!(left.0 < right.0 && left.1 < right.1);
    Ok(())
}
