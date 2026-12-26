use lichtung_plot::{
    data::DataRole,
    layout::PanelPath,
    recipe::{Bindings, Recipe, RecipeFigure},
    Canvas, NumericValues,
};

fn panel_values(canvas: &Canvas, name: &str, axis: DataRole) -> Vec<f64> {
    let role = canvas
        .data_roles_in(&PanelPath::from(name))
        .unwrap()
        .into_iter()
        .find(|role| role.role() == Some(axis))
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
fn reused_declarations_map_whole_bindings_and_edit_independent_use_points() {
    let directory = tempfile::tempdir().unwrap();
    for (name, data) in [
        ("jan", "day,rain,other\n1,5,50\n2,6,60\n"),
        ("feb", "day,reading,local,other\n1,9.5,90,42\n2,8,80,17\n"),
        ("mar", "day,rain,other\n1,12,120\n2,14,140\n"),
    ] {
        std::fs::write(directory.path().join(format!("{name}.csv")), data).unwrap();
    }
    let path = directory.path().join("plate.toml");
    std::fs::write(
        &path,
        r#"
recipe_version = "0.7.0"
[bindings]
jan = {path="jan.csv"}
feb = {path="feb.csv",key_map={rain={key="reading"}}}
mar = {path="mar.csv"}
unused = {path="${UNDEFINED_LICHTUNG_DEFINITION_PATH}/missing.csv"}
[definitions."trend.[α]".plot]
kind="scatter"
binding="jan"
input.xy={x="day",y="rain"}
title="literal jan"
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
panels=[
  {name="jan",row=0,column=0,use="trend.[α]"},
  {name="feb",row=0,column=1,use="middle"},
  {name="mar",row=0,column=2,use="middle",binding_map={feb="mar"}},
]
"#,
    )
    .unwrap();
    let mut recipe = Recipe::read(path).unwrap();
    recipe.check().unwrap();
    let original = build_canvas(&recipe);
    assert_eq!(panel_values(&original, "jan", DataRole::Y), [5., 6.]);
    assert_eq!(panel_values(&original, "feb", DataRole::Y), [9.5, 8.]);
    assert_eq!(panel_values(&original, "mar", DataRole::Y), [12., 14.]);

    recipe
        .set_selector("canvas.panels[1].plot.input.xy.y", "local")
        .unwrap();
    let edited = build_canvas(&recipe);
    assert_eq!(panel_values(&edited, "jan", DataRole::Y), [5., 6.]);
    assert_eq!(panel_values(&edited, "feb", DataRole::Y), [90., 80.]);
    assert_eq!(panel_values(&edited, "mar", DataRole::Y), [12., 14.]);

    recipe.rename_binding("jan", "measurements").unwrap();
    recipe.rename_binding("feb", "revisit").unwrap();
    let other = directory.path().join("elsewhere");
    std::fs::create_dir(&other).unwrap();
    let written = other.join("plate.toml");
    recipe.write(&written).unwrap();
    // Only the detached panel should keep reading "local" after the shared edit.
    let mut reloaded = Recipe::read(written).unwrap();
    reloaded
        .set_selector(r#"definitions."trend.[α]".plot.input.xy.y"#, "other")
        .unwrap();
    let changed = build_canvas(&reloaded);
    assert_eq!(panel_values(&changed, "jan", DataRole::Y), [50., 60.]);
    assert_eq!(panel_values(&changed, "feb", DataRole::Y), [90., 80.]);
    assert_eq!(panel_values(&changed, "mar", DataRole::Y), [120., 140.]);
    let svg = changed
        .encode(lichtung_plot::output::Format::svg().preserve_text(true))
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&svg)
            .matches(">literal jan</text>")
            .count(),
        3
    );
}

#[test]
fn maps_are_simultaneous_and_do_not_apply_old_file_options_to_memory() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("map.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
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
        .bind("v", NumericValues::new("v", [1., 2.]))
        .unwrap();
    let b = Bindings::new()
        .bind("v", NumericValues::new("v", [5., 6.]))
        .unwrap();
    let supplied = Bindings::new()
        .bind("a", &a)
        .unwrap()
        .bind("b", &b)
        .unwrap();
    let RecipeFigure::Canvas(canvas) = recipe.build_with(&supplied).unwrap() else {
        panic!("Canvas")
    };
    assert_eq!(panel_values(&canvas, "swapped", DataRole::Y), [1., 2.]);
    assert_eq!(panel_values(&canvas, "swapped", DataRole::X), [5., 6.]);
}

#[test]
fn unused_definitions_reject_cycles_and_misdirected_maps_before_loading_data() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("check.toml");
    let prefix = r#"
recipe_version="0.7.0"
[bindings.obs]
path="does-not-exist.csv"
[bindings.other]
[plot]
kind="line"
input.xy={binding="obs",x="day",y="rain"}
"#;
    for (declaration, expected) in [
        (
            "[definitions.a]\nuse='b'\n[definitions.b]\nuse='a'",
            "cyclic",
        ),
        (
            r#"[definitions.a.plot]
kind="line"
input.xy={binding="obs",x="x",y="y"}
[definitions.b]
use="a"
binding_map={other="obs"}"#,
            "unused binding_map",
        ),
    ] {
        std::fs::write(&path, format!("{prefix}\n{declaration}\n")).unwrap();
        let error = Recipe::read(&path).unwrap_err().to_string();
        assert!(error.contains(expected), "{error} expected {expected}");
    }
}

#[test]
fn definition_default_shorthand_pending_roles_and_local_assets_survive_separate_scopes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("parts.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings]
path="rain.csv"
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
    let mut recipe = Recipe::read(path).unwrap();
    assert!(matches!(recipe.build().unwrap(), RecipeFigure::Line(_)));
    let error = recipe.check().unwrap_err().to_string();
    assert!(error.contains("original key"), "{error}");
    let error = recipe
        .composition()
        .err()
        .expect("pending placement role")
        .to_string();
    assert!(error.contains("original key"), "{error}");
    recipe
        .set_selector("definitions.binding.plot.input.xy.y", "rain")
        .unwrap();
    let target = directory.path().join("elsewhere");
    std::fs::create_dir(&target).unwrap();
    let copy = target.join("parts.toml");
    recipe.write(&copy).unwrap();
    let restored = Recipe::read(copy).unwrap();
    let error = restored.check().unwrap_err().to_string();
    assert!(error.contains("mark.svg"), "{error}");
    std::fs::write(
        directory.path().join("mark.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' width='2' height='2'><rect width='2' height='2'/></svg>",
    ).unwrap();
    restored.check().unwrap();
    assert_eq!(restored.placements().unwrap().len(), 2);
}

#[test]
fn independent_draw_rails_follow_the_outer_recipe_on_relocation() -> lichtung_plot::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("root.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.data]
path="obs.csv"
[definitions.photo]
asset="sample.svg"
[faceted]
layout="row"
[faceted.map]
rows=[{key="g",field={key="g",binding="data"}}]
inputs={}
[faceted.map.draw.plot]
kind="scatter"
input.xy={binding="data",x="x",y="y"}
components=[{side="right",use="photo"},{placement={asset="stamp.svg",at=[10,20]}}]
"#,
    )?;
    let recipe = Recipe::read(&path)?;
    let moved = dir.path().join("copy");
    std::fs::create_dir(&moved)?;
    let saved = moved.join("page.toml");
    recipe.write(&saved)?;
    let copy = Recipe::read(saved)?;
    std::fs::write(dir.path().join("obs.csv"), "g,x,y\nA,2,3\nA,1,5\n")?;
    std::fs::write(dir.path().join("sample.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><rect width='4' height='4'/></svg>")?;
    let error = copy.check().unwrap_err().to_string();
    assert!(error.contains("stamp.svg"), "{error}");
    std::fs::copy(dir.path().join("sample.svg"), dir.path().join("stamp.svg"))?;
    copy.check()?;
    Ok(())
}
