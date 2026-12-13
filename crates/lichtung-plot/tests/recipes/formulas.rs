//! Inline assets use the same Text tree and role inventory as native prose.
use std::{fs, path::Path};

use lichtung_plot::{
    composition::ImageAsset,
    data::BindingSelector,
    layout::Rect,
    recipe::{Bindings, Recipe, RecipeFigure},
    FormulaBox, Plot, Result, Text, TextRun, TextRunStyle, TextSyntax,
};

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#;
const RATIO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"/>"#;

fn drawing(path: &Path, runs: &str) -> Result<Recipe> {
    fs::write(
        path,
        format!("recipe_version='0.5.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\ntitle={{runs=[{runs}]}}\n"),
    )?;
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
        {formula={asset="a.svg",advance=31,ascent=9,descent=4,viewport={left=-3,top=-11,width=19,height=16}}}
    "#,
    )?;
    recipe.write(&path)?;
    let moved = Recipe::read(&path)?;
    let err = moved.check().unwrap_err().to_string();
    assert!(
        err.contains("plot.title.runs[0].formula") && err.contains("a.svg"),
        "{err}"
    );
    fs::write(root.join("a.svg"), SVG)?;
    fs::write(root.join("ratio.svg"), RATIO)?;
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
    let explicit = runs[2].get_formula().unwrap();
    assert_eq!(
        [explicit.advance(), explicit.ascent(), explicit.descent()].map(f64::to_bits),
        [31., 9., 4.].map(f64::to_bits)
    );
    assert_eq!(explicit.viewport(), Rect::new(-3., -11., 19., 16.)?);
    fs::remove_file(root.join("ratio.svg"))?;
    plot.recipe(&path)?;
    // A replacement with a different aspect ratio must still use the authored width.
    fs::write(
        root.join("ratio.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 4"/>"#,
    )?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(path)?.build()? else {
        panic!()
    };
    let scaled = &rebuilt.get_title().unwrap().parts()[1].children()[0];
    assert_eq!(
        scaled.get_formula().unwrap().viewport(),
        Rect::new(0., -4., 18., 36.)?
    );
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
    recipe.rename_binding("formula", "equation")?;
    assert!(recipe.build().is_err());
    assert!(recipe
        .build_with([("equation", ImageAsset::from_svg_bytes(SVG)?)])
        .is_err());
    let actual = measured(47.)?;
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
    let run = &title.parts()[1].children()[1];
    assert_eq!(run.get_formula(), Some(&actual));
    assert_eq!(run.get_alt_text(), Some("role description"));
    let mut again = plot.get_recipe()?;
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
fn style_matches_only_the_formula_role_without_loading_its_input() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    let appearance = TextRunStyle::default().offset(2., -1.)?;
    let file = drawing(
        &path,
        r#"{formula={asset="missing.svg",baseline=5},style={offset=[2,-1]}}"#,
    )?;
    let leaf = TextRun::formula(measured(45.)?).alt_text("receiver");
    let title = |leaf| Text::runs(vec![TextRun::Math("z".into()), leaf]).alt_text("block");
    let style = file.style()?;
    assert!(style.bindings().is_empty());
    let applied = Plot::drawing()
        .title(title(leaf.clone()))
        .apply_style(&style)?;
    assert_eq!(applied.get_title(), Some(&title(leaf.style(appearance))));

    let msg = Plot::drawing()
        .title(Text::math("q"))
        .apply_style(&style)
        .err()
        .unwrap()
        .to_string();
    assert!(
        msg.contains("title") && msg.contains("fragments.formula"),
        "{msg}"
    );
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
    let err = recipe.check().unwrap_err().to_string();
    assert!(
        err.contains("FormulaBox") && err.contains("equation"),
        "{err}"
    );
    let bindings = Bindings::new().bind("equation", measured(47.)?)?;
    let current = recipe.build_with(&bindings)?.get_recipe()?;
    let [only] = current.bindings() else {
        panic!("two uses of the same logical box")
    };
    assert_eq!(only.name(), "equation");
    assert_eq!(only.requirements().len(), 2);
    Ok(())
}
