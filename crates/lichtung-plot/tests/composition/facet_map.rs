use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Arc,
};

use lichtung_plot::{
    data::{DataRole, PanelData, PanelInputs, SourceRows},
    elements::{ElementQuery, LayerSlot},
    layout::{FacetMargin, FacetSpec, PanelPath},
    CategoryValues, NumericValues, Plot, Result,
};

#[test]
fn adding_subtotals_keeps_existing_owners_and_draws_only_new_members() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let inputs = PanelInputs::new()
        .numeric("t", NumericValues::new("time", [1., 2., 3.]))?
        .numeric("v", NumericValues::new("value", [3., 6., 4.]))?
        .source_rows(SourceRows::new([12, 90, 44])?)?;
    let groups = FacetSpec::column(CategoryValues::new("arm", ["all", "B", "all"])?);
    let base = Plot::facet_map(groups, inputs, move |s: &PanelData| {
        n.fetch_add(1, Relaxed);
        Ok(Plot::scatter(s.numeric("t")?, s.numeric("v")?))
    })?;
    let key = PanelPath::root().facet("all");
    let query = || {
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(key.clone())
    };
    let before = base.element_ref(query())?;
    let root = base
        .column_order(["B", "all"])?
        .facet_margins(["arm"])?
        .facet_margins(["arm"])?;
    assert_eq!(root.element_ref(query())?, before);
    let total = root.get_panel(&PanelPath::root().facet(FacetMargin::total()))?;
    let rows = |p: &Plot| -> Result<Vec<usize>> {
        Ok(p.data(DataRole::Y)?.source_rows().unwrap().iter().collect())
    };
    assert_eq!(rows(&root.get_panel(&key)?)?, [12, 44]);
    assert_eq!(rows(&total)?, [12, 90, 44]);
    assert_eq!(calls.load(Relaxed), 3);
    Ok(())
}

#[test]
fn mapped_overlay_prevalidates_every_address_and_rebinds_only_live_draws() -> Result<()> {
    use lichtung_plot::{elements::ViewTarget, layout::FacetMapMode};

    let spec = FacetSpec::column(CategoryValues::new("group", ["A", "B", "A"])?);
    let base = Plot::facet_map(
        spec,
        [NumericValues::new("v", [1., 4., 2.])],
        |p: &PanelData| Ok(Plot::scatter(p.numeric("v")?, p.numeric("v")?)),
    )?;
    let path = PanelPath::root().facet("A");
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let draw = move |p: &PanelData| {
        count.fetch_add(1, Relaxed);
        assert_eq!(p.slots(), &[0, 2]);
        Ok(Plot::scatter(p.numeric("v")?, p.numeric("v")?))
    };
    let batch = |last| ViewTarget::Members(vec![path.clone(), last]);
    assert!(base
        .clone()
        .map_facets(
            draw.clone(),
            batch(PanelPath::root().facet("missing")),
            FacetMapMode::Overlay,
        )
        .is_err());
    assert_eq!(calls.load(Relaxed), 0);
    let root = base.column_order(["B", "A"])?.map_facets(
        draw,
        batch(path.clone()),
        FacetMapMode::Overlay,
    )?;
    let added = || {
        ElementQuery::root()
            .slot(LayerSlot::Added(0))
            .panel(path.clone())
    };
    let layer = root.element_ref(added())?;
    let rows = SourceRows::new([41, 17, 56])?;
    let without = root
        .clone()
        .remove_elements([layer])?
        .source_rows(rows.clone())?;
    assert!(without.element_ref(added()).is_err());
    assert_eq!(calls.load(Relaxed), 1);
    let rebound = root.source_rows(rows)?;
    let layer = rebound.element_ref(added())?;
    let roles = rebound.data_roles_at(&layer)?;
    let x = roles
        .iter()
        .find(|r| r.role() == Some(DataRole::X))
        .unwrap();
    assert_eq!(
        rebound
            .data(x.reference())?
            .source_rows()
            .unwrap()
            .as_slice(),
        &[41, 56]
    );
    assert_eq!(calls.load(Relaxed), 2);
    Ok(())
}

#[test]
fn kept_crossings_follow_subtotal_tracks_without_generating_members() -> Result<()> {
    use lichtung_plot::{
        elements::{PlotTextAnnotation, ViewTarget},
        layout::{FacetCell, FacetEmpty, FacetScales, FacetSpace, PanelSelection, RectRef},
        text::TextPosition,
        TextTarget,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let grid = FacetSpec::grid(
        CategoryValues::new("site", ["N", "S"])?,
        CategoryValues::new("arm", ["a", "b"])?,
    )?
    .empty(FacetEmpty::Keep)
    .column_order(["b", "a"])?
    .scales(FacetScales::Free)
    .space(FacetSpace::ByXSpan);
    let inputs = PanelInputs::new().numeric("x", NumericValues::new("x", [1., 2.]))?;
    let root = Plot::facet_map(grid, inputs, move |s: &PanelData| {
        count.fetch_add(1, Relaxed);
        let width = if s.slots() == [1] { 2. } else { 1. };
        Ok(Plot::scatter(s.numeric("x")?, s.numeric("x")?).x_limits(0., width))
    })?
    .facet_margins(["site"])?
    .facet_margins(["arm"])?;
    assert_eq!(root.get_facet_empty(), FacetEmpty::Keep);
    let hole = PanelPath::root().facet(FacetCell::grid(FacetMargin::total(), FacetMargin::total()));
    let root = root.text_annotation(
        PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "live")?.target(ViewTarget::each()),
    )?;
    let ViewTarget::Members(paths) = root.select_panels(&PanelSelection::new())? else {
        panic!("explicit members")
    };
    assert_eq!(paths.len(), 6);
    let out = root.render()?;
    let report = out.layout_report()?;
    report.rect(&RectRef::panel(&hole))?;
    assert!(report.rect(&RectRef::plot_area(&hole)).is_err());
    assert!(out
        .text_metrics_in(&hole, TextTarget::panel_annotation(0))
        .is_err());
    assert_eq!(calls.load(Relaxed), 6);
    let width = |cell| {
        report
            .rect(&RectRef::plot_area(PanelPath::root().facet(cell)))
            .map(lichtung_plot::layout::Rect::width)
    };
    assert!((width(("S", "b"))? - 2. * width(("N", "a"))?).abs() <= 2. / 1024.);
    let total = root
        .text_annotation(
            PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "total")?.target(hole.clone()),
        )?
        .facet_margins(["site", "arm"])?;
    let out = total.render()?;
    out.layout_report()?.rect(&RectRef::plot_area(&hole))?;
    out.text_metrics_in(&hole, TextTarget::panel_annotation(0))?;
    assert_eq!(calls.load(Relaxed), 7);
    Ok(())
}
