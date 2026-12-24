use lichtung_plot::{
    operation::{CancelToken, OperationOptions},
    recipe::{Recipe, RECIPE_VERSION},
    theme::TickDirection,
    Theme,
};

#[test]
fn explicit_point_gradient_does_not_revert_to_inherited_on_recipe_reload() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("theme.toml");
    let preset = Theme::nature();
    let scales = preset
        .color_scales()
        .clone()
        .sequential(preset.color_scales().get_sequential().clone())
        .unwrap();
    assert_ne!(&scales, preset.color_scales());
    let custom = preset.customize().color_scales(scales).build().unwrap();
    custom.recipe(&path).unwrap();
    let restored =
        Theme::publication().with_context(|| Recipe::read(&path).unwrap().theme().unwrap());
    assert_eq!(restored.color_scales(), custom.color_scales());
}

#[test]
fn overriding_one_tick_direction_inherits_its_siblings_from_the_selected_preset() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("theme.toml");
    std::fs::write(&path, format!(
        "recipe_version='{RECIPE_VERSION}'\n[theme]\npreset='nature'\n[theme.axes.ticks]\nx_major_direction='both'\n"
    )).unwrap();
    let theme = Recipe::read(&path).unwrap().theme().unwrap();
    let ticks = theme.axes().get_ticks().unwrap();
    let preset = Theme::nature();
    let original = preset.axes().get_ticks().unwrap();
    assert_eq!(ticks.get_x_major_direction(), TickDirection::Both);
    assert_eq!(ticks.get_length(), original.get_length());
    assert_eq!(
        ticks.get_y_major_direction(),
        original.get_y_major_direction()
    );
}

#[test]
fn recipe_write_keeps_existing_destination_on_cancellation() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("theme.toml");
    std::fs::write(&path, b"original").unwrap();
    let token = CancelToken::new();
    token.cancel();
    let options = OperationOptions::default().cancellation(token);
    assert!(Theme::publication()
        .recipe_with_operation(&path, &options)
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    let recipe = Theme::science().recipe(&path).unwrap();
    assert_eq!(recipe.theme().unwrap(), Theme::science());
}

#[test]
fn theme_owner_paths_follow_recipe_scope_and_panel_indices() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("invalid.toml");
    let check = |body: &str, owner: &str| {
        std::fs::write(&file, format!("recipe_version='{RECIPE_VERSION}'\n{body}")).unwrap();
        let error = Recipe::read(&file).unwrap_err().to_string();
        assert!(
            error.ends_with(&format!(
                "{}: {owner}: unknown theme preset \"bad\"",
                file.display()
            )),
            "{error}"
        );
    };
    let drawing = "kind='drawing'\ninput.blank={}\nprimary_present=false";
    check(
        &format!("[definitions.badge.plot]\n{drawing}\n[[definitions.badge.plot.components]]\n[definitions.badge.plot.components.placement]\nat=[0,0]\n[definitions.badge.plot.components.placement.plot]\n{drawing}\ndefault_theme={{preset='bad'}}"),
        "definitions.badge.plot.components[0].placement.plot.default_theme",
    );
    check(
        &format!("[plot]\n{drawing}\ndefault_theme={{preset='bad'}}"),
        "plot.default_theme",
    );
    check(
        &format!("[canvas]\nrows=1\ncolumns=1\n[[canvas.panels]]\nrow=0\ncolumn=0\n[canvas.panels.plot]\n{drawing}\ntheme={{preset='bad'}}"),
        "canvas.panels[0].plot.theme",
    );
    check(
        "[canvas]\nscope='layout'\nrows=1\ncolumns=1\ndefault_theme={preset='bad'}",
        "canvas.default_theme",
    );
    check(
        "[faceted]\nscope='style'\ntheme={}\n[faceted.map.draw.plot]\nscope='style'\nkind='drawing'\ntheme={preset='bad'}",
        "faceted.map.draw.plot.theme",
    );
    check(
        "[plot]\nkind='line'\nscope='style'\ntheme={}\n[[plot.panel_themes]]\npanel=[{facet=1}]\ntheme={preset='bad'}",
        "plot.panel_themes[0].theme",
    );
    check(
        "[faceted]\nscope='style'\ntheme={}\n[faceted.map.draw.plot]\nscope='style'\nkind='drawing'\n[[faceted.map.edits]]\nfacet=1\ntheme={preset='bad'}",
        "faceted.map.edits[0].theme",
    );
}
