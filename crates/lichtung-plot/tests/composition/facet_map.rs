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
