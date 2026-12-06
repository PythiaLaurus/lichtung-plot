use lichtung_plot::{
    data::DataRole,
    layout::PanelPath,
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    Canvas, Theme,
};

fn panel_y(canvas: &Canvas, name: &str) -> Vec<f64> {
    let role = canvas
        .data_roles_in(&PanelPath::from(name))
        .unwrap()
        .into_iter()
        .find(|role| role.role() == Some(DataRole::Y))
        .unwrap();
    canvas
        .data(role.reference())
        .unwrap()
        .numeric()
        .unwrap()
        .iter()
        .map(Option::unwrap)
        .collect()
}

fn build_canvas(recipe: &Recipe) -> Canvas {
    let RecipeFigure::Canvas(canvas) = recipe.build().unwrap() else {
        panic!("Canvas")
    };
    canvas
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compare actual role values across nested maps, one detached use, and a shared definition edit"
)]
fn reused_declarations_map_whole_bindings_and_edit_independent_use_points() {
    let directory = tempfile::tempdir().unwrap();
    for (name, data) in [
        ("jan", "day,rain,other,id\n1,5,50,42\n2,6,60,17\n"),
        ("feb", "day,reading,other,id\n1,9.5,90,42\n2,8,80,17\n"),
        ("mar", "day,rain,other,id\n1,12,120,42\n2,14,140,17\n"),
    ] {
        std::fs::write(directory.path().join(format!("{name}.csv")), data).unwrap();
    }
    let path = directory.path().join("plate.toml");
    std::fs::write(
        &path,
        r#"
recipe_version = "0.3.0"
[bindings]
jan = {path="jan.csv",schema={id="u64"}}
feb = {path="feb.csv",schema={id="u64"},key_map={rain={key="reading"}}}
mar = {path="mar.csv",schema={id="u64"}}
unused = {path="${UNDEFINED_LICHTUNG_DEFINITION_PATH}/missing.csv"}
[definitions."trend.[α]".plot]
kind="scatter"
binding="jan"
input.xy={x="day",y="rain"}
source_rows="id"
title="literal jan"
default_theme={preset="science"}
[definitions.middle]
use="trend.[α]"
binding_map={jan="feb"}
[definitions.unused.plot]
kind="line"
binding="unused"
input.xy={x="a",y="b"}
[canvas]
rows=1
columns=3
theme={preset="nature"}
panels=[
  {name="jan",row=0,column=0,use="trend.[α]"},
  {name="feb",row=0,column=1,use="middle",binding_map={}},
  {name="mar",row=0,column=2,use="middle",binding_map={feb="mar"}},
]
"#,
    )
    .unwrap();
    let mut recipe = Recipe::read(path).unwrap();
    recipe.check().unwrap();
    let original = build_canvas(&recipe);
    assert_eq!(panel_y(&original, "jan"), [5., 6.]);
    assert_eq!(panel_y(&original, "feb"), [9.5, 8.]);
    assert_eq!(panel_y(&original, "mar"), [12., 14.]);
    assert_eq!(original.get_theme(), Some(&Theme::nature()));
    let style = recipe.style_in("feb").unwrap();
    style.check().unwrap();

    let role = "canvas.panels[1].plot.input.xy.y";
    let inventory = recipe
        .bindings()
        .iter()
        .find(|info| info.name() == "feb")
        .unwrap();
    assert!(inventory
        .requirements()
        .iter()
        .any(|requirement| requirement.role() == role));
    recipe.set_selector(role, "other").unwrap();
    let edited = build_canvas(&recipe);
    assert_eq!(panel_y(&edited, "jan"), [5., 6.]);
    assert_eq!(panel_y(&edited, "feb"), [90., 80.]);
    assert_eq!(panel_y(&edited, "mar"), [12., 14.]);

    recipe.rename_binding("jan", "measurements").unwrap();
    recipe.rename_binding("feb", "revisit").unwrap();
    let definition_role = recipe
        .bindings()
        .iter()
        .find(|info| info.name() == "measurements")
        .unwrap()
        .requirements()
        .iter()
        .find(|requirement| requirement.role().starts_with("definitions."))
        .expect("definition role address")
        .role()
        .to_owned();
    assert!(definition_role.contains('"'));
    // The direct definition's y edit affects its actual uses; the detached
    // panel continues to use its own independently edited selector.
    let definition_y = definition_role.rsplit_once('.').unwrap().0.to_owned() + ".y";
    recipe.set_selector(&definition_y, "other").unwrap();
    let changed = build_canvas(&recipe);
    assert_eq!(panel_y(&changed, "jan"), [50., 60.]);
    assert_eq!(panel_y(&changed, "feb"), [90., 80.]);
    assert_eq!(panel_y(&changed, "mar"), [120., 140.]);

    let other = directory.path().join("elsewhere");
    std::fs::create_dir(&other).unwrap();
    let written = other.join("plate.toml");
    recipe.write(&written).unwrap();
    let contents = std::fs::read_to_string(&written).unwrap();
    assert!(
        contents.contains("use")
            && contents.contains("binding_map")
            && contents.contains("literal jan")
    );
    let reloaded = Recipe::read(written).unwrap();
    assert_eq!(
        build_canvas(&reloaded).encode(Format::svg()).unwrap(),
        changed.encode(Format::svg()).unwrap()
    );
}

#[test]
fn maps_are_simultaneous_and_do_not_apply_old_file_options_to_memory() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("map.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.3.0"
[bindings.a]
path="missing.csv"
[bindings.b]
path="bad.csv"
key_map={v={key="old"}}
[definitions.xy.plot]
kind="line"
input.xy={x={binding="a",key="v"},y={binding="b",key="v"}}
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,use="xy",name="swapped",binding_map={a="b",b="a"}}]
"#,
    )
    .unwrap();
    let recipe = Recipe::read(path).unwrap();
    let a = Bindings::new()
        .bind("v", lichtung_plot::NumericValues::new("v", [1., 2.]))
        .unwrap();
    let b = Bindings::new()
        .bind("v", lichtung_plot::NumericValues::new("v", [5., 6.]))
        .unwrap();
    let supplied = Bindings::new()
        .bind("a", &a)
        .unwrap()
        .bind("b", &b)
        .unwrap();
    let RecipeFigure::Canvas(canvas) = recipe.build_with(&supplied).unwrap() else {
        panic!("Canvas")
    };
    assert_eq!(panel_y(&canvas, "swapped"), [1., 2.]);
    let x = canvas
        .data_roles_in(&PanelPath::from("swapped"))
        .unwrap()
        .into_iter()
        .find(|role| role.role() == Some(DataRole::X))
        .unwrap();
    assert_eq!(
        canvas
            .data(x.reference())
            .unwrap()
            .numeric()
            .unwrap()
            .iter()
            .map(Option::unwrap)
            .collect::<Vec<_>>(),
        [5., 6.]
    );
}

#[test]
fn all_definitions_and_use_points_are_structurally_checked_without_data() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("check.toml");
    let prefix = r#"
recipe_version="0.3.0"
[bindings.obs]
path="does-not-exist.csv"
[bindings.other]
[plot]
kind="line"
input.xy={binding="obs",x="day",y="rain"}
"#;
    for (declaration, expected) in [
        ("[definitions.a]\nuse='b'\n[definitions.b]\nuse='a'", "cyclic"),
        ("[definitions.a]\nuse='unknown'", "unknown definition"),
        ("[definitions.a.plot]\nkind='line'\ninput.xy={binding='unknown',x='x',y='y'}", "undeclared binding"),
        ("[definitions.a.plot]\nkind='line'\ninput.xy={binding='obs',x='x',y='y'}\n[definitions.b]\nuse='a'\nbinding_map={other='obs'}", "unused binding_map"),
        ("[definitions.a.plot]\nkind='line'\ninput.xy={binding='obs',x='x',y='y'}\n[definitions.b]\nuse='a'\nbinding_map={obs='unknown'}", "undeclared binding"),
        ("[definitions.a.plot]\nkind='line'\ninput.xy={binding='obs',x='x',y='y'}\n[definitions.b]\nuse='a'\nkey_map={obs='other'}", "unknown declaration field"),
        ("[definitions.a.plot]\nkind='line'\ninput.xy={binding='obs',x='x'}", "required"),
        ("[definitions.a]\nasset='photo.svg'\nuse='a'", "cannot be combined"),
    ] {
        std::fs::write(&path, format!("{prefix}\n{declaration}\n")).unwrap();
        let error=Recipe::read(&path).unwrap_err().to_string();
        assert!(error.contains(expected),"{error} expected {expected}");
    }
}

#[test]
fn definition_default_shorthand_pending_roles_and_local_assets_survive_separate_scopes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("parts.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.3.0"
[bindings]
path="rain.csv"
[definitions.use.plot]
kind="line"
input.xy={x="day",y="rain"}
[definitions.binding.plot]
kind="line"
input.xy={x="day",y={key={}}}
[definitions.ink]
asset="mark.svg"
[plot]
kind="line"
input.xy={x="day",y="rain"}
[base]
native=true
[[placements]]
use="binding"
at=[20,40]
[[placements]]
use="ink"
at=[0,0]
"#,
    )
    .unwrap();
    std::fs::write(directory.path().join("rain.csv"), "day,rain\n1,2\n2,3\n").unwrap();
    std::fs::write(directory.path().join("mark.svg"),"<svg xmlns='http://www.w3.org/2000/svg' width='2' height='2'><rect width='2' height='2'/></svg>").unwrap();
    let mut recipe = Recipe::read(path).unwrap();
    assert_eq!(recipe.warnings().len(), 2);
    assert!(recipe.build().is_ok());
    assert!(recipe.check().is_err());
    assert!(recipe
        .composition()
        .err()
        .expect("pending placement role")
        .to_string()
        .contains("original key"));
    recipe
        .set_selector("definitions.binding.plot.input.xy.y", "rain")
        .unwrap();
    assert!(recipe.warnings().is_empty());
    recipe.rename_binding("data", "sample").unwrap();
    let target = directory.path().join("elsewhere");
    std::fs::create_dir(&target).unwrap();
    let copy = target.join("parts.toml");
    recipe.write(&copy).unwrap();
    let restored = Recipe::read(copy).unwrap();
    restored.check().unwrap();
    assert_eq!(
        restored
            .composition()
            .unwrap()
            .compose()
            .unwrap()
            .encode(Format::svg())
            .unwrap(),
        recipe
            .composition()
            .unwrap()
            .compose()
            .unwrap()
            .encode(Format::svg())
            .unwrap()
    );
}
