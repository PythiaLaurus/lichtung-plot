use lichtung_plot::{
    elements::PointLabels,
    layout::LabelRepelReport,
    recipe::{BindingSource, Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    NumericValues, Plot, Result, Theme,
};

const REPEL_RECIPE: &str = r##"
recipe_version = "0.5.0"
[bindings.data]
path = "data.csv"
schema = { id = "u64" }
[plot]
kind = "scatter"
binding = "data"
input.xy = { x = "x", y = "y" }
source_rows = "id"
labels_at = {
  values = "note",
  syntax = "math",
  layout = {},
  color = "#123456",
  alpha = 0.5,
  repel = {
    direction = "x",
    box_padding_px = 4.5,
    point_padding_px = 1.5,
    min_leader_px = 7.5,
    max_iterations = 37,
    seed = { integer = "18446744073709551615" },
    max_overlaps = 2,
    failure = "hide",
    leader = { paint = "#0A0B0C", width = 1.25, pattern = { dashes = [3.0, 2.0], gap_paint = "#00FF00" }, cap = "round", join = "bevel", miter_limit = 5.0, space = "local" },
    leader_arrow = { ends = "both", head = "open", length = 7.0, width = 4.0 },
  },
}
"##;

fn recipe_text(recipe: &Recipe) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("recipe.toml");
    recipe.write(&path)?;
    Ok(std::fs::read_to_string(path)?)
}

fn bindings() -> Result<Bindings<'static>> {
    Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [2., 1.]))
}

fn repel_row_ids(plot: &Plot<lichtung_plot::kind::Scatter>) -> Result<Vec<Option<usize>>> {
    let out = plot.clone().size(420, 320).render()?;
    Ok(out
        .layout_report()?
        .label_repels()
        .iter()
        .map(LabelRepelReport::row_id)
        .collect())
}

#[test]
fn repel_policy_roundtrips_true_bindings_and_projects_to_style() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let csv = dir.path().join("data.csv");
    let source = dir.path().join("labels.toml");
    std::fs::write(&csv, "x,y,id,note\n1,1,71,a^2\n2,2,93,x_1\n")?;
    std::fs::write(&source, REPEL_RECIPE)?;
    let recipe = Recipe::read(&source)?;
    let RecipeFigure::Scatter(plot) = recipe.build()? else {
        panic!("expected scatter");
    };
    let captured = plot.get_recipe()?;
    let captured_text = recipe_text(&captured)?;
    assert!(
        captured_text.contains("direction = \"x\"")
            && captured_text.contains("max_overlaps = 2")
            && captured_text.contains("failure = \"hide\"")
            && captured_text.contains("gap_paint")
            && captured_text.contains("leader_arrow")
            && captured_text.contains("18446744073709551615"),
        "{captured_text}"
    );
    assert!(
        !captured_text.contains("a^2")
            && !captured_text.contains("label_repels")
            && !captured_text.contains("box_rect"),
        "{captured_text}"
    );
    assert_eq!(repel_row_ids(&plot)?, [Some(71), Some(93)]);

    let captured_path = dir.path().join("captured.toml");
    captured.write(&captured_path)?;
    std::fs::write(&csv, "x,y,id,note\n2,2,93,x_1\n1,1,71,a^2\n")?;
    let mut rebuilt = Recipe::read(&captured_path)?;
    rebuilt.set_binding_source("data", BindingSource::file(&csv))?;
    let RecipeFigure::Scatter(reordered) = rebuilt.build()? else {
        panic!("expected scatter");
    };
    assert_eq!(repel_row_ids(&reordered)?, [Some(93), Some(71)]);

    let style = plot.get_recipe_with_scope(PlotRecipeScope::Style)?;
    let style_text = recipe_text(&style)?;
    assert!(
        style_text.contains("labels_at.repel")
            && style_text.contains("gap_paint")
            && !style_text.contains("data.csv")
            && !style_text.contains("a^2")
            && !style_text.contains("values ="),
        "{style_text}"
    );
    let target = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 2.]),
    )
    .size(420, 320)
    .labels_at(["old-a", "old-b"], PointLabels::default())?;
    let styled = target.apply_style(&style)?;
    assert_eq!(repel_row_ids(&styled)?.len(), 2);
    assert!(recipe_text(&styled.get_recipe()?)?.contains("labels_at.repel"));
    Ok(())
}

#[test]
fn theme_label_leader_roundtrips_both_roles_and_slots() -> Result<()> {
    use lichtung_plot::{
        style::{LineCap, LineJoin, LinePattern, Paint, Stroke, StrokeSpace},
        Color,
    };
    let leader = Stroke::new(Color::rgba(17, 34, 51, 0.75)?, 1.25)?
        .pattern(LinePattern::dashes([3., 2.], 0.)?.gap_paint(Paint::solid(Color::rgb(0, 255, 0))))
        .cap(LineCap::Round)
        .join(LineJoin::Round)
        .miter_limit(5.5)?
        .space(StrokeSpace::Local);
    let annotations = Theme::publication()
        .annotations()
        .clone()
        .label_leader(leader)?;
    let custom = Theme::publication()
        .customize()
        .annotations(annotations)
        .build()?;
    assert_eq!(custom.get_recipe()?.theme()?, custom);
    let default_theme = Theme::nature()
        .customize()
        .annotations(
            Theme::nature()
                .annotations()
                .clone()
                .label_leader(Stroke::new(Color::rgb(10, 20, 30), 0.5)?)?,
        )
        .build()?;
    let source = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .theme(custom.clone())
    .default_theme(default_theme.clone());
    let full = source.get_recipe()?;
    let full_text = recipe_text(&full)?;
    assert!(
        full_text.contains("label_leader") && full_text.contains("text_frame"),
        "{full_text}"
    );
    let RecipeFigure::Scatter(rebuilt) = full.build_with(&bindings()?)? else {
        panic!("expected scatter");
    };
    assert_eq!(rebuilt.get_theme(), Some(&custom));
    assert_eq!(rebuilt.get_default_theme(), Some(&default_theme));
    let style = source.get_recipe_with_scope(PlotRecipeScope::Style)?;
    let styled = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .apply_style(&style)?;
    assert_eq!(styled.get_theme(), Some(&custom));
    Ok(())
}

#[test]
fn detached_labels_rebind_their_anchors_without_reintroducing_points() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementQuery, ElementRole},
        output::Format,
        recipe::CanvasRecipeScope,
        Canvas, CategoryValues,
    };
    let make = |labels: [&str; 2]| -> Result<Canvas> {
        let plot = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [2., 1.]),
        )
        .labels_at(labels, PointLabels::default())?;
        let root = plot.element_ref(ElementQuery::root())?;
        let child = plot.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))?;
        Canvas::grid(1, 1)?.panel(0, 0, plot.read_element(&child)?)
    };
    let original = make(["first", "second"])?;
    let full = original.get_recipe()?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let role = binding.requirements()[0].role();
        inputs = match role.rsplit('.').next().unwrap() {
            "x" => inputs.bind(binding.name(), NumericValues::new("x", [1., 2.]))?,
            "y" => inputs.bind(binding.name(), NumericValues::new("y", [2., 1.]))?,
            "values" => inputs.bind(
                binding.name(),
                CategoryValues::new("labels", ["new", "values"])?,
            )?,
            _ => panic!("unexpected binding {role}"),
        };
    }
    let RecipeFigure::Canvas(page) = full.build_with(&inputs)? else {
        panic!("Canvas")
    };
    assert!(page
        .elements(ElementQuery::root().role(ElementRole::Point))?
        .is_empty());
    let label = page.element_ref(ElementQuery::root().role(ElementRole::DataLabel))?;
    assert!(page.read_element(&label)?.get_element().is_some());
    let receiver = make(["new", "values"])?;
    let svg = Format::svg().preserve_text(true);
    let expected = receiver.encode(svg.clone())?;
    assert_eq!(page.encode(svg.clone())?, expected);
    for style in [
        original.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        assert_eq!(
            receiver.clone().apply_style(&style)?.encode(svg.clone())?,
            expected
        );
    }
    page.get_recipe()?.build_with(&inputs)?;
    Ok(())
}
