//! Inline assets use the same Text tree and role inventory as native prose.
use std::{fs, path::Path};

use lichtung_plot::{
    composition::ImageAsset,
    layout::Rect,
    recipe::{Recipe, RecipeFigure},
    FormulaBox, Plot, Result, Text, TextRun, TextRunStyle,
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

pub(super) fn measured(advance: f64) -> Result<FormulaBox> {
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
fn canvas_body_rebinds_its_nested_box_and_styles_the_receiving_role() -> Result<()> {
    use lichtung_plot::{
        layout::{PanelPath, TextPanel},
        recipe::CanvasRecipeScope,
        Canvas, TextTarget,
    };
    let body = |leaf| Text::runs(vec![TextRun::span(vec![leaf])]);
    let accent = TextRunStyle::default().offset(3., -2.)?;
    let source = Canvas::grid(1, 2)?
        .panel(
            0,
            1,
            body(TextRun::formula(measured(12.)?).style(accent.clone())),
        )?
        .name_panel(0, 1, "note")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("note.toml");
    source.recipe(&path)?;
    let full = Recipe::read(path)?;
    let binding = &full.bindings()[0];
    assert_eq!(
        binding.requirements()[0].role(),
        "canvas.panels[0].text.body.runs[0][0].formula"
    );
    let RecipeFigure::Canvas(rebound) = full.build_with([(binding.name(), measured(47.)?)])? else {
        panic!("expected canvas")
    };
    let note = PanelPath::root().panel_named("note");
    let out = rebound.render()?;
    assert!(out
        .text_metrics_in(&note, TextTarget::text_panel_title())
        .is_err());
    let rebuilt = out.text_metrics_in(&note, TextTarget::text_panel_body())?;
    assert!((rebuilt.lines()[0].advance() - 47.).abs() < 1e-9);

    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("expected template")
    };
    let local = TextRun::formula(measured(31.)?);
    let title = Text::new("Local").style(
        lichtung_plot::Theme::publication()
            .typography()
            .get_composition()
            .get_text_panel_title()
            .clone()
            .font_size(23.)?,
    );
    let target = template.panel_named("note", TextPanel::new(title, body(local.clone()))?)?;
    let style = full.style()?;
    assert!(style.bindings().is_empty());
    let applied = target.clone().apply_style(&style)?.render()?;
    let actual = applied.text_metrics_in(&note, TextTarget::text_panel_body())?;
    let expected = body(local.style(accent)).measure()?;
    assert_eq!(actual.ink_bounds(), expected.ink_bounds());
    assert_eq!(actual.logical_bounds(), expected.logical_bounds());
    let heading = applied.text_metrics_in(&note, TextTarget::text_panel_title())?;
    assert!((heading.font_size() - 23.).abs() < 1e-9);
    let two_rows = target.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    assert!(rebound
        .apply_style(&two_rows)
        .err()
        .unwrap()
        .to_string()
        .contains("title"));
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
