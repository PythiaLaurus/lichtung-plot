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
        .significance([results[0].clone()]);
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
    let format = lichtung_plot::output::Format::svg();
    assert_eq!(
        plot.encode(format.clone()).unwrap(),
        built.encode(format).unwrap()
    );
}

#[test]
fn recipes_reject_inapplicable_fields_and_invalid_mapping_before_input_resolution() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("invalid.toml");
    for kind in ["line_path", "regression", "drawing"] {
        std::fs::write(&file,format!(
            "recipe_version='0.5.0'\n[plot]\nkind='{kind}'\nseries_key={{kind='auto'}}\ninput={{}}\n"
        )).unwrap();
        let error = Recipe::read(&file).unwrap_err().to_string();
        assert!(error.contains("plot.series_key"), "{kind}: {error}");
    }
    for (configuration,expected) in [
        ("significance = [{kind='attached',target={category='a'},mark='*'}]","unsupported"),
        ("fill_alpha = 0.5","plot.fill_alpha"),
        ("series = 'group'","plot.series"),
        ("series_key = {kind='hidden',text='extra'}","series_key"),
        ("series_key = {kind='label',text={layout={}}}","requires text content"),
        ("axes.x.ticks = [{position=1,label={layout={}}}]","axes.x.ticks[0]"),
        ("axes.x.ticks = [{label='one'}]","missing position"),
        ("axes.x.ticks = [{position=1,label='one'},{position={date='2026-01-02'},label='two'}]","cannot mix"),
        ("secondary_axes = [{kind='independent',side='top',exact_ticks=[{position=1,label={math='x'}}]}]","string"),
        ("text_layouts = {matrix_row={alignment='start'}}","plot.text_layouts.matrix_row"),
        ("axes = {x={category_labels='all'}}","plot.axes.x.category_labels"),
        ("point_alpha = {kind='single',values={key='alpha'},mapping={kind='linear',domain=[1,0],range=[0,1]}}","ascending"),
        ("point_alpha = {kind='single',values={key='alpha'},mapping={kind='continuous',domain=[0,1],evaluated=[{coordinate=0,alpha=0.5}]}}","no declared value"),
        ("point_alpha = {kind='single',values={key='alpha'},mapping={kind='threshold',boundaries=[0.5],alphas=[0.5]}}","coefficient"),
    ] {
        std::fs::write(&file,format!(r#"
recipe_version="0.5.0"
[bindings]
path="not-a-file.csv"
[plot]
kind="scatter"
{configuration}
[plot.input.xy]
x="x"
y="y"
"#)).unwrap();
        let error=Recipe::read(&file).unwrap_err().to_string();
        assert!(error.contains(expected),"{configuration}: {error}");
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
recipe_version="0.5.0"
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
    let category = plot.data(DataRole::Category).unwrap().category().unwrap();
    assert_eq!(category.get(0), Some(Some("9007199254740993")));
}
