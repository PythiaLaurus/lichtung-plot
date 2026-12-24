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
        format!("recipe_version='0.7.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\ntitle={{runs=[{runs}]}}\n"),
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
fn recaptured_formula_width_tracks_the_replaced_asset() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let asset = dir.path().join("ratio.svg");
    let path = dir.path().join("formula.toml");
    fs::write(&asset, RATIO)?;
    let RecipeFigure::Drawing(plot) = drawing(
        &path,
        r#"{formula={asset="ratio.svg",baseline=4,width=18}}"#,
    )?
    .build()?
    else {
        panic!("drawing")
    };
    plot.recipe(&path)?;
    fs::write(
        asset,
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 4"/>"#,
    )?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(path)?.build()? else {
        panic!("drawing")
    };
    let leaf = &rebuilt.get_title().unwrap().parts()[0];
    assert_eq!(
        leaf.get_formula().unwrap().viewport(),
        Rect::new(0., -4., 18., 36.)?
    );
    Ok(())
}

#[test]
fn formula_style_uses_the_receivers_asset_when_the_donors_is_missing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let style = drawing(
        &dir.path().join("style.toml"),
        r#"{formula={asset="missing.svg",baseline=5},style={offset=[2,-1]}}"#,
    )?
    .style()?;
    let leaf = TextRun::formula(measured(45.)?);
    let styled = Plot::drawing()
        .title(Text::runs(vec![leaf.clone()]))
        .apply_style(&style)?;
    let expected = leaf.style(TextRunStyle::default().offset(2., -1.)?);
    assert_eq!(styled.get_title().unwrap().parts()[0], expected);
    Ok(())
}
