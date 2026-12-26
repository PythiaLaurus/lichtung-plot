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
    assert!(matches!(
        Theme::publication().recipe_with_operation(&path, &options),
        Err(lichtung_plot::Error::Cancelled)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    Theme::science().recipe(&path).unwrap();
    assert_eq!(
        Recipe::read(&path).unwrap().theme().unwrap(),
        Theme::science()
    );
}

#[test]
fn invalid_default_theme_identifies_the_nested_component_placement() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("invalid.toml");
    let drawing = "kind='drawing'\ninput.blank={}\nprimary_present=false";
    let body = format!(
        r"recipe_version='{RECIPE_VERSION}'
[definitions.badge.plot]
{drawing}
[[definitions.badge.plot.components]]
[definitions.badge.plot.components.placement]
at=[0,0]
[definitions.badge.plot.components.placement.plot]
{drawing}
default_theme={{preset='bad'}}
"
    );
    std::fs::write(&file, body).unwrap();
    let error = Recipe::read(&file).unwrap_err().to_string();
    let owner = "definitions.badge.plot.components[0].placement.plot.default_theme";
    assert!(
        error.contains(owner)
            && error.contains("unknown theme preset \"bad\"")
            && error.contains(&file.display().to_string()),
        "{error}"
    );
}
