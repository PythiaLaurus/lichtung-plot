//! Inline assets use the same Text tree and role inventory as native prose.
use std::{fs, path::Path};

use lichtung_plot::{
    composition::ImageAsset,
    data::BindingSelector,
    layout::Rect,
    recipe::{BindingValueType, Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    FormulaBox, Plot, Result, Text, TextRun, TextRunStyle, TextSyntax,
};

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#;
const RATIO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"/>"#;

fn drawing(path: &Path, runs: &str) -> Result<Recipe> {
    fs::write(path,format!("recipe_version='0.5.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\ntitle={{runs=[{runs}]}}\n"))?;
    Recipe::read(path)
}

fn measured(advance: f64) -> Result<FormulaBox> {
    FormulaBox::with_metrics(
        ImageAsset::from_svg_bytes(SVG)?,
        advance,
        9.,
        4.,
        Rect::new(-3., -11., 19., 16.)?,
    )
}

#[test]
fn files_preserve_sizing_declarations_and_migrate_before_adoption() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let moved = root.join("copy");
    fs::create_dir(&moved)?;
    let path = moved.join("new.toml");
    let recipe = drawing(
        &root.join("old.toml"),
        r#"
        {formula={asset="a.svg",baseline=8},alt="image"},
        [{formula={asset="ratio.svg",baseline=4,width=18}}],
        {superscript={formula={asset="ratio.svg",baseline=3,height=8}}},
        {formula={asset="a.svg",advance=31,ascent=9,descent=4,viewport={left=-3,top=-11,width=19,height=16}}}
    "#,
    )?;
    assert!(recipe.style()?.bindings().is_empty());
    recipe.write(&path)?;
    let moved = Recipe::read(&path)?;
    let err = moved.check().unwrap_err().to_string();
    assert!(
        err.contains("plot.title.runs[0].formula") && err.contains("a.svg"),
        "{err}"
    );
    fs::write(root.join("a.svg"), SVG)?;
    fs::write(root.join("ratio.svg"), RATIO)?;
    moved.check()?;
    let RecipeFigure::Drawing(plot) = moved.build()? else {
        panic!()
    };
    let runs = plot.get_title().unwrap().parts();
    assert_eq!(runs[0].get_alt_text(), Some("image"));
    assert_eq!(
        runs[0].get_formula().unwrap().viewport(),
        Rect::new(0., -8., 20., 12.)?
    );
    assert_eq!(
        runs[1].children()[0].get_formula().unwrap().viewport(),
        Rect::new(0., -4., 18., 9.)?
    );
    assert_eq!(
        runs[2].children()[0].get_formula().unwrap().viewport(),
        Rect::new(0., -3., 16., 8.)?
    );
    let explicit = runs[3].get_formula().unwrap();
    assert_eq!(
        [explicit.advance(), explicit.ascent(), explicit.descent()].map(f64::to_bits),
        [31., 9., 4.].map(f64::to_bits)
    );
    assert_eq!(explicit.viewport(), Rect::new(-3., -11., 19., 16.)?);
    fs::remove_file(root.join("ratio.svg"))?;
    plot.recipe(&path)?;
    let saved = fs::read_to_string(path)?;
    for field in [
        "baseline = 8",
        "width = 18",
        "height = 8",
        "advance = 31",
        "left = -3",
    ] {
        assert!(saved.contains(field), "{saved}");
    }
    Ok(())
}

#[test]
fn binding_owns_the_whole_box_and_uses_the_actual_nested_selector() -> Result<()> {
    let leaf = TextRun::formula(measured(12.)?).alt_text("role description");
    let edited = Text::from_markup("rate $q$", TextSyntax::Mathtext)?
        .alt_text("stale")
        .replace_run([1], TextRun::scripts("x").superscript(leaf))?;
    let mut recipe = Plot::drawing().title(edited).get_recipe()?;
    let role = "plot.title.runs[1].scripts.superscript.formula";
    let binding = &recipe.bindings()[0];
    assert_eq!(binding.name(), "formula");
    assert_eq!(binding.requirements()[0].role(), role);
    assert_eq!(
        binding.requirements()[0].value_type(),
        BindingValueType::FormulaBox
    );
    recipe.rename_binding("formula", "equation")?;
    assert!(recipe.build().is_err());
    assert!(recipe
        .build_with([("equation", ImageAsset::from_svg_bytes(SVG)?)])
        .is_err());
    let actual = measured(47.)?;
    recipe.check_with([("equation", &actual)])?;
    recipe.set_selector(role, BindingSelector::key("new"))?;
    let previous = measured(22.)?;
    let members = Bindings::new()
        .bind("old", &previous)?
        .bind("new", actual.clone())?;
    let bindings = Bindings::new().bind("equation", &members)?;
    let RecipeFigure::Drawing(plot) = recipe.build_with(&bindings)? else {
        panic!()
    };
    let title = plot.get_title().unwrap();
    assert_eq!(title.get_alt_text(), None);
    assert_eq!(title.get_markup_source(), None);
    let run = &title.parts()[1].children()[1];
    assert_eq!(run.get_formula(), Some(&actual));
    assert_eq!(run.get_alt_text(), Some("role description"));
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("current.toml");
    plot.recipe(&path)?;
    let source = fs::read_to_string(&path)?;
    for word in ["stale", "$q$", "asset", "advance", "<svg"] {
        assert!(!source.contains(word), "{source}");
    }
    let mut again = Recipe::read(path)?;
    assert_eq!(again.bindings()[0].name(), "equation");
    assert_eq!(
        again.bindings()[0].requirements()[0].selector(),
        &BindingSelector::key("new")
    );
    again.set_selector(role, BindingSelector::key("old"))?;
    let RecipeFigure::Drawing(old) = again.build_with(&bindings)? else {
        panic!()
    };
    assert_eq!(
        old.get_title().unwrap().parts()[1].children()[1].get_formula(),
        Some(&previous)
    );
    Ok(())
}

#[test]
fn ordered_boxes_keep_the_signed_selector_when_the_collection_changes() -> Result<()> {
    let boxes = [measured(12.)?, measured(34.)?];
    let title = Text::runs(vec![TextRun::formula(boxes[0].clone())]);
    let mut recipe = Plot::drawing().title(title).get_recipe()?;
    let role = "plot.title.runs[0].formula";
    recipe.set_selector(role, BindingSelector::index(-1))?;
    let RecipeFigure::Drawing(plot) = recipe.build_with([("formula", &boxes)])? else {
        panic!()
    };
    assert_eq!(
        plot.get_title().unwrap().parts()[0].get_formula(),
        Some(&boxes[1])
    );
    let current = plot.get_recipe()?;
    assert_eq!(
        current.bindings()[0].requirements()[0].selector(),
        &BindingSelector::index(-1)
    );
    current.check_with([("formula", &boxes[..1])])?;
    assert!(current.check_with([("formula", &boxes[..0])]).is_err());
    Ok(())
}

#[test]
fn style_matches_only_the_formula_role_without_loading_its_input() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    let appearance = TextRunStyle::default().offset(2., -1.)?;
    let donor = Plot::drawing().title(Text::runs(vec![TextRun::formula(measured(17.)?)
        .alt_text("donor")
        .style(appearance.clone())]));
    let direct = donor.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let style = fs::read_to_string(&path)?;
    for forbidden in ["donor", "asset", "binding", "advance", "viewport"] {
        assert!(!style.contains(forbidden), "{style}");
    }
    let file = drawing(
        &path,
        r#"{formula={asset="missing.svg",baseline=5},style={offset=[2,-1]}}"#,
    )?;
    let leaf = TextRun::formula(measured(45.)?).alt_text("receiver");
    let title = |leaf| Text::runs(vec![TextRun::Math("z".into()), leaf]).alt_text("block");
    let target = Plot::drawing().title(title(leaf.clone()));
    for recipe in [direct, donor.get_recipe()?.style()?, file.style()?] {
        assert!(recipe.bindings().is_empty());
        let applied = target.clone().apply_style(&recipe)?;
        assert_eq!(
            applied.get_title(),
            Some(&title(leaf.clone().style(appearance.clone())))
        );
        for invalid in [
            Text::math("q"),
            Text::runs(vec![leaf.clone(), leaf.clone()]),
        ] {
            let msg = Plot::drawing()
                .title(invalid)
                .apply_style(&recipe)
                .err()
                .unwrap()
                .to_string();
            assert!(
                msg.contains("title") && msg.contains("fragments.formula"),
                "{msg}"
            );
        }
    }
    Ok(())
}

#[test]
fn invalid_graphics_fail_before_opening_any_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invalid.toml");
    for bad in [
        "asset='a.svg'",
        "asset='a.svg',baseline=-1",
        "asset='a.svg',baseline=1,width=2,height=2",
        "asset='a.svg',baseline=1,advance=2",
        "asset='a.svg',baseline=1,preamble='run'",
        "asset='a.svg',advance=2,ascent=3,descent=4,viewport={left=0,top=0,width=0,height=1}",
        "asset='a.svg',baseline=1,command='typeset'",
        "source='a'",
        "binding='missing'",
    ] {
        assert!(
            drawing(&path, &format!("{{formula={{{bad}}}}}")).is_err(),
            "{bad}"
        );
    }
    for bad in ["math='x'", "display=true", "macros={}", "source='x'"] {
        assert!(
            drawing(
                &path,
                &format!("{{formula={{asset='a.svg',baseline=2}},{bad}}}")
            )
            .is_err(),
            "{bad}"
        );
    }
    Ok(())
}

#[test]
fn canvas_header_and_panel_resolve_their_own_boxes_and_share_only_style() -> Result<()> {
    use lichtung_plot::{layout::TextPanel, recipe::CanvasRecipeScope, Canvas};
    let appearance = TextRunStyle::default().offset(1., 2.)?;
    let canvas = |header, body| {
        Canvas::grid(1, 1)?
            .column_header(0, 1, header)?
            .panel(0, 0, TextPanel::new("panel", body)?)
    };
    let header = |run| Text::runs(vec![run]).alt_text("header");
    let donor = canvas(
        header(TextRun::formula(measured(23.)?).style(appearance.clone())),
        Text::runs(vec![TextRun::formula(measured(15.)?).alt_text("body")]),
    )?;
    let full = donor.get_recipe()?;
    assert_eq!(full.bindings().len(), 2);
    let a = measured(29.)?;
    let b = measured(33.)?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let path = binding.requirements()[0].role();
        let value = if path.contains("column_headers[0].text.runs[0].formula") {
            &a
        } else {
            assert!(
                path.ends_with("panels[0].text.body.runs[0].formula"),
                "{path}"
            );
            &b
        };
        inputs = inputs.bind(binding.name(), value)?;
    }
    let RecipeFigure::Canvas(restored) = full.build_with(&inputs)? else {
        panic!()
    };
    assert_eq!(
        restored.get_column_header(0).unwrap().parts()[0].get_formula(),
        Some(&a)
    );
    let recaptured = restored.get_recipe()?;
    recaptured.check_with(&inputs)?;
    let receiver = canvas(header(TextRun::formula(b.clone())), "other".into())?;
    for style in [
        donor.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        let applied = receiver.clone().apply_style(&style)?;
        assert_eq!(
            applied.get_column_header(0),
            Some(&header(
                TextRun::formula(b.clone()).style(appearance.clone())
            ))
        );
    }
    Ok(())
}

#[test]
fn native_element_edit_replaces_the_required_formula() -> Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{Element, ElementEdit, ElementQuery, ElementRole},
    };
    let text = |value, alt: &str| Text::runs(vec![TextRun::formula(value).alt_text(alt)]);
    let drawing = Plot::drawing()
        .add(Element::text(text(measured(20.)?, "base")).transform(Transform2D::figure_px()))?;
    let leaf = |plot: &Plot<lichtung_plot::kind::Drawing>| {
        let owner = plot.element_ref(ElementQuery::root())?;
        plot.element_ref(ElementQuery::children(&owner).role(ElementRole::Text))
    };
    let reference = leaf(&drawing)?;
    let edited = drawing.edit_elements(
        [reference],
        [ElementEdit::text(text(measured(25.)?, "override"))],
    )?;
    let recipe = edited.get_recipe()?;
    let b = measured(44.)?;
    let [binding] = recipe.bindings() else {
        panic!("required native text is replaced in place")
    };
    let path = binding.requirements()[0].role();
    assert!(path.ends_with("elements[0].text.runs[0].formula"), "{path}");
    let RecipeFigure::Drawing(plot) = recipe.build_with([(binding.name(), &b)])? else {
        panic!()
    };
    let reference = leaf(&plot)?;
    assert_eq!(
        plot.element_properties(&reference)?.text()?,
        Some(text(b, "override"))
    );
    Ok(())
}

#[test]
fn label_override_remains_distinct_from_scientific_inputs() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole, PointLabels},
        CategoryValues, NumericValues,
    };
    let scatter = || {
        Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [2., 1.]),
        )
        .labels_at(["A", "B"], PointLabels::default())
    };
    let labels = |plot: &Plot<lichtung_plot::kind::Scatter>| {
        let root = plot.element_ref(ElementQuery::root())?;
        plot.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))
    };
    let with = |run| {
        let plot = scatter()?;
        let target = labels(&plot)?;
        plot.edit_elements([target], [ElementEdit::text(Text::runs(vec![run]))])
    };
    let local = TextRunStyle::default().offset(0., -3.)?;
    let donor = with(
        TextRun::formula(measured(21.)?)
            .style(local.clone())
            .alt_text("donor"),
    )?;
    let full = donor.get_recipe()?;
    let b = measured(41.)?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let req = &binding.requirements()[0];
        let key = binding.name();
        inputs = match req.value_type() {
            BindingValueType::FormulaBox => {
                assert_eq!(
                    req.role(),
                    "plot.element_overrides[0].properties.text.runs[0].formula"
                );
                inputs.bind(key, &b)?
            }
            BindingValueType::Numeric => inputs.bind(key, NumericValues::new(key, [2., 3.]))?,
            BindingValueType::Category => {
                inputs.bind(key, CategoryValues::new("actual", ["C", "D"])?)?
            }
            other => panic!("{other:?}"),
        };
    }
    let RecipeFigure::Scatter(plot) = full.build_with(&inputs)? else {
        panic!()
    };
    let run = TextRun::formula(b.clone());
    assert_eq!(
        plot.element_properties(&labels(&plot)?)?.text()?,
        Some(Text::runs(vec![run
            .clone()
            .alt_text("donor")
            .style(local.clone())]))
    );
    let receive = run.alt_text("receiver");
    for style in [
        full.style()?,
        donor.get_recipe_with_scope(PlotRecipeScope::Style)?,
    ] {
        assert!(style.bindings().is_empty());
        assert!(scatter()?.apply_style(&style).is_err());
        let applied = with(receive.clone())?.apply_style(&style)?;
        assert_eq!(
            applied.element_properties(&labels(&applied)?)?.text()?,
            Some(Text::runs(vec![receive.clone().style(local.clone())]))
        );
    }
    Ok(())
}

#[test]
fn authored_definitions_remap_box_roles_without_opening_replaced_defaults() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("named.toml");
    fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings]
old={}
equation={path="${LICHTUNG_MISSING_FORMULA_FILE}/old.svg"}
[definitions."eq.a".text]
title="example"
body={runs=[{formula={binding="old"},alt="quantity",style={underline=true}}]}
[canvas]
rows=1
columns=2
panels=[
 {row=0,column=0,use="eq.a",binding_map={old="equation"}},
 {row=0,column=1,use="eq.a",binding_map={old="equation"}},
]
"#,
    )?;
    let recipe = Recipe::read(&path)?;
    assert!(recipe.style()?.bindings().is_empty());
    let eq = recipe
        .bindings()
        .iter()
        .find(|b| b.name() == "equation")
        .unwrap();
    assert_eq!(eq.requirements().len(), 2);
    let err = recipe.check().unwrap_err().to_string();
    assert!(
        err.contains("FormulaBox") && err.contains("equation"),
        "{err}"
    );
    let bindings = Bindings::new().bind("equation", measured(47.)?)?;
    recipe.check_with(&bindings)?;
    let current = recipe.build_with(&bindings)?.get_recipe()?;
    let [only] = current.bindings() else {
        panic!("two uses of the same logical box")
    };
    assert_eq!(only.name(), "equation");
    assert_eq!(only.requirements().len(), 2);
    current.check_with(&bindings)?;
    Ok(())
}
