mod bracket;
mod elements;
mod panel_notes;
mod path_text;
mod rich;
mod significance_layout;

use lichtung_plot::{
    recipe::{PlotRecipeScope, Recipe},
    Plot, Result,
};

fn annotation_style<K: lichtung_plot::kind::Marker>(donor: &Plot<K>) -> Result<Recipe> {
    checked_style(
        &donor.get_recipe_with_scope(PlotRecipeScope::Style)?,
        &donor.get_recipe()?,
    )
}

fn checked_style(direct: &Recipe, full: &Recipe) -> Result<Recipe> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    assert!(direct.bindings().is_empty());
    direct.write(&path)?;
    let source = std::fs::read_to_string(&path)?;
    for excluded in [
        "donor",
        " position =",
        "markup =",
        "alt =",
        "runs =",
        " at =",
        " transform =",
        " from =",
        "row_id =",
        "row_slot =",
    ] {
        assert!(!source.contains(excluded), "{excluded}");
    }
    full.style()?.write(&path)?;
    assert_eq!(std::fs::read_to_string(&path)?, source);
    Recipe::read(&path)
}
