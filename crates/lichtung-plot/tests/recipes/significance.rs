use lichtung_plot::{
    data::DataRole,
    recipe::{Bindings, Recipe, RecipeFigure},
    NumericValues, Plot,
};

#[test]
fn significance_recipe_retains_typed_batches_row_order_and_facet_overrides() {
    use lichtung_plot::{
        elements::{
            significance_pairwise, Significance, SignificanceFacetInput, SignificanceMark,
            SignificanceMarkInput, SignificanceTarget, SignificanceTargetInput,
        },
        layout::{FacetCell, FacetSpec},
        plots::BarInput,
        CategoryValues,
    };
    use std::sync::Arc;
    let category = CategoryValues::new("category", ["A", "B", "C", "A", "B", "C"]).unwrap();
    let estimate = NumericValues::new("estimate", [2., 3., 4., 2.5, 3.5, 4.5]);
    let facets = CategoryValues::new(
        "site",
        ["south", "south", "south", "north", "north", "north"],
    )
    .unwrap();
    let left: Arc<[SignificanceTarget]> = vec![SignificanceTarget::category("A"); 2].into();
    let right: Arc<[SignificanceTarget]> = vec![
        SignificanceTarget::category("B"),
        SignificanceTarget::category("C"),
    ]
    .into();
    let marks: Arc<[SignificanceMark]> =
        vec![SignificanceMark::OneStar, SignificanceMark::PValue(-0.0)].into();
    let result_facets: Arc<[FacetCell]> = vec![FacetCell::single("south"); 2].into();
    let results = significance_pairwise(
        SignificanceTargetInput::Values(left.clone()),
        SignificanceTargetInput::Values(right.clone()),
        SignificanceMarkInput::Values(marks.clone()),
        SignificanceFacetInput::Values(result_facets.clone()),
    )
    .unwrap();
    let plot = Plot::bar(category.clone(), BarInput::estimates(estimate.clone()))
        .facet(FacetSpec::column(facets.clone()))
        .size(1200, 850)
        .significance([results[1].clone().facet(FacetCell::single("north"))])
        .significance([
            Significance::at("C", SignificanceMark::TwoStars).facet(FacetCell::single("south"))
        ])
        .significance([results[0].clone()])
        .significance_layout(
            lichtung_plot::elements::SignificanceLayout::inside()
                .hide_ns(true)
                .tick_height_px(2.5)
                .unwrap(),
        )
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("results.toml");
    let recipe = plot.recipe(&path).unwrap();
    assert_eq!(recipe.bindings().len(), 7);
    let bindings = Bindings::new()
        .bind("category", &category)
        .unwrap()
        .bind("value", &estimate)
        .unwrap()
        .bind("facet_column", &facets)
        .unwrap()
        .bind("left", &left)
        .unwrap()
        .bind("right", &right)
        .unwrap()
        .bind("marks", &marks)
        .unwrap()
        .bind("result_facets", &result_facets)
        .unwrap();
    let restored = Recipe::read(path).unwrap();
    restored.check_with(&bindings).unwrap();
    let RecipeFigure::Bar(built) = restored.build_with(&bindings).unwrap() else {
        panic!("Bar")
    };
    assert_eq!(
        built.get_significance_layout(),
        plot.get_significance_layout()
    );
    assert_eq!(built.get_significance(), plot.get_significance());
    let annotations = built.get_significance().unwrap();
    assert_eq!(annotations[0].binding_row(), Some(1));
    assert_eq!(annotations[1].binding_row(), None);
    assert_eq!(annotations[2].binding_row(), Some(0));
    assert!(std::ptr::eq(
        annotations[0].binding().unwrap(),
        annotations[2].binding().unwrap()
    ));
    assert!(
        matches!(annotations[0].mark(),SignificanceMark::PValue(p) if p.to_bits()==(-0.0_f64).to_bits())
    );
    assert_eq!(built.get_recipe().unwrap().bindings().len(), 7);
    check_mark_panels(&built);
}

fn check_mark_panels(built: &Plot<lichtung_plot::kind::Bar>) {
    use lichtung_plot::{
        elements::{ElementQuery, ElementRole, MemberKey},
        layout::PanelPath,
    };
    let root = built.element_ref(ElementQuery::root()).unwrap();
    let marks = built
        .element_ref(ElementQuery::children(&root).role(ElementRole::Significance))
        .unwrap();
    let out = built.render().unwrap();
    for (i, owner, other) in [
        (0, "north", "south"),
        (1, "south", "north"),
        (2, "south", "north"),
    ] {
        let key = marks.member(MemberKey::index([i]).unwrap());
        assert!(out
            .text_metrics_in(&PanelPath::root().facet(owner), &key)
            .unwrap()
            .visible_bounds()
            .is_some());
        assert!(out
            .text_metrics_in(&PanelPath::root().facet(other), &key)
            .is_err());
    }
}

#[test]
fn csv_key_role_honors_exact_schema_without_coercing_category_text() {
    use lichtung_plot::data::RawKey;
    let directory = tempfile::tempdir().unwrap();
    let data = directory.path().join("results.csv");
    std::fs::write(
        &data,
        "station,other,p\n9007199254740993,001,0.01\n9007199254740992,002,0.04\n",
    )
    .unwrap();
    let path = directory.path().join("recipe.toml");
    std::fs::write(&path,r#"
recipe_version="0.7.0"
[bindings.data]
path="results.csv"
schema={station="u64"}
[plot]
kind="bar"
binding="data"
significance=[{kind="attached_batch",binding="data",target={category="station"},marks={p_values="p"}}]
[plot.input.estimates]
category="station"
value="p"
"#).unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let RecipeFigure::Bar(plot) = recipe.build().unwrap() else {
        panic!("Bar")
    };
    let annotations = plot.get_significance().unwrap();
    assert_eq!(
        annotations[0].at_target().unwrap().get_category(),
        &RawKey::from(9_007_199_254_740_993_u64)
    );
    assert_eq!(
        annotations[1].at_target().unwrap().get_category(),
        &RawKey::from(9_007_199_254_740_992_u64)
    );
    let data = plot.data(DataRole::Category).unwrap();
    let lichtung_plot::data::DataPayload::RawKeys(category) = data.value() else {
        panic!("typed category")
    };
    for (slot, annotation) in annotations.iter().enumerate() {
        assert_eq!(
            category.get(slot).flatten(),
            Some(annotation.at_target().unwrap().get_category())
        );
    }
    let mut text = recipe;
    text.set_selector("plot.input.estimates.category", "other")
        .unwrap();
    let RecipeFigure::Bar(plot) = text.build().unwrap() else {
        panic!("Bar")
    };
    let category = plot.data(DataRole::Category).unwrap().category().unwrap();
    assert_eq!(category.get(0), Some(Some("001")));
}
