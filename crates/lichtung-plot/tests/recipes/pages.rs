//! Ordered page declarations retain editable and explicitly frozen inputs.
use lichtung_plot::{
    data::SourceRows,
    elements::{DrawnSelector, ElementRole},
    layout::{FacetLayout, FacetScales, PanelPath, RectRef},
    output::Pages,
    recipe::{BindingValueType, Bindings, Recipe, RecipeDocument},
    Canvas, NumericValues, Output, Plot, Result, Text, TextRun, TextSyntax,
};

#[test]
fn mixed_occurrences_rebind_frozen_outputs_and_real_bookmark_trees() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("mixed.toml");
    let a = Plot::drawing().size(96, 80);
    let canvas = Canvas::grid(1, 1)?
        .reserve(0, 0, (18., 20.))?
        .size(320, 200);
    let fixed = a.render()?.compose([])?;
    let note = Text::from_markup("结果：<b>甲🧪</b>", TextSyntax::Html)?;
    let formula = Text::runs(vec![
        TextRun::formula(super::formulas::measured(31.)?).alt_text("box")
    ]);
    let original = Pages::new(&[&a, &canvas, &a, &fixed])?
        .bookmark(2, note.clone())?
        .bookmark(0, Text::math(r"\frac{a}{b}").alt_text("商"))?
        .bookmark(2, formula)?;
    let changed = a.size(192, 96);
    original.recipe(&file)?;
    let recipe = Recipe::read(&file)?;
    let replacement = changed.render()?;
    let symbol = super::formulas::measured(47.)?;
    let mut inputs = Bindings::new();
    for input in recipe.bindings() {
        inputs = match input.requirements()[0].value_type() {
            BindingValueType::Frozen => inputs.bind(input.name(), &replacement)?,
            BindingValueType::FormulaBox => inputs.bind(input.name(), &symbol)?,
            _ => panic!("unexpected binding"),
        };
    }
    let RecipeDocument::Pages(book) = recipe.build_document_with(&inputs)? else {
        panic!()
    };
    assert_eq!(book.bookmarks()[0].title(), &note);
    assert_eq!(book.bookmarks()[1].title().get_alt_text(), Some("商"));
    assert_eq!(
        book.bookmarks()[2].title().parts()[0]
            .get_formula()
            .unwrap()
            .advance()
            .to_bits(),
        47f64.to_bits()
    );
    assert_eq!(
        book.bookmarks()
            .iter()
            .map(|b| (b.page(), b.logical_title()))
            .collect::<Vec<_>>(),
        [(2, "结果：甲🧪"), (0, "商"), (2, "box")]
    );
    assert_eq!(
        book.render()?.iter().map(Output::width).collect::<Vec<_>>(),
        [96., 320., 96., 192.]
    );
    Ok(())
}

#[test]
fn definitions_apply_per_occurrence_and_keep_named_binding_origins() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("report.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
[bindings]
jan={}
feb={}
[definitions.trend.plot]
kind="scatter"
input.xy={binding="jan",x="day",y="rain"}
source_rows={binding="jan",key="site_id"}
[pages]
items=[{name="1",use="trend"},{name="detail",use="trend",binding_map={jan="feb"}},{use="trend"}]
"#,
    )?;
    let mut recipe = Recipe::read(&file)?;
    recipe.rename_binding("jan", "first")?;
    recipe.set_selector("pages.items[1].plot.input.xy.y", "other")?;
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("rain", [2., 5., 4.]);
    let z = NumericValues::new("other", [1., 0., 8.]);
    let jan = Bindings::new()
        .bind("day", &x)?
        .bind("rain", &y)?
        .bind("site_id", SourceRows::new([17, 42, 93])?)?;
    let feb = Bindings::new()
        .bind("day", &x)?
        .bind("other", &z)?
        .bind("site_id", SourceRows::new([61, 18, 79])?)?;
    let inputs = [("first", &jan), ("feb", &feb)];
    let RecipeDocument::Pages(pages) = recipe.build_document_with(inputs)? else {
        panic!()
    };
    let captured = pages.get_recipe()?;
    assert_row_bindings(&captured);
    let RecipeDocument::Pages(rebuilt) = captured.build_document_with(inputs)? else {
        panic!()
    };
    assert_eq!(rebuilt.page_index("1")?, 0);
    assert!(rebuilt.page("2").is_err());
    let edited = rebuilt.replace("1", Plot::drawing().size(80, 96))?;
    let output = edited.render()?;
    assert_eq!(output[0].width().to_bits(), 80f64.to_bits());
    // Replacing the first occurrence must not change the other use of January.
    for (index, id) in [(1, 61), (2, 17)] {
        let point = DrawnSelector::new().role(ElementRole::Point).row_id(id);
        assert!(!output[index].select_drawn(&point)?.is_empty());
    }
    Ok(())
}

fn assert_row_bindings(captured: &Recipe) {
    assert_eq!(captured.bindings().len(), 2);
    for binding in captured.bindings() {
        let rows = binding
            .requirements()
            .iter()
            .filter(|r| r.value_type() == BindingValueType::RecordId)
            .map(lichtung_plot::recipe::BindingRequirement::role)
            .collect::<Vec<_>>();
        match binding.name() {
            "first" => assert_eq!(
                rows,
                [
                    "pages.items[0].plot.source_rows",
                    "pages.items[2].plot.source_rows"
                ]
            ),
            "feb" => assert_eq!(rows, ["pages.items[1].plot.source_rows"]),
            name => panic!("unexpected binding {name}"),
        }
    }
}

#[test]
fn direct_facet_snapshot_is_still_a_facet_declaration() -> Result<()> {
    let a = Plot::drawing().size(120, 100);
    let root = Plot::facet_series([("A", &a)], FacetLayout::row())?
        .facet_scales(FacetScales::Free)?
        .size(420, 320);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("facet.toml");
    let book = Pages::new(&[&root])?;
    book.recipe(&path)?;
    let RecipeDocument::Pages(copy) = Recipe::read(path)?.build_document()? else {
        panic!()
    };
    let output = copy.page(0)?.render()?;
    let panel = RectRef::panel(PanelPath::root().facet("A"));
    output.layout_report()?.rect(&panel)?;
    Ok(())
}

#[test]
fn bookmark_alt_text_cannot_mask_invalid_math_on_read() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("invalid.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
pages.items=[{plot={kind="drawing",input={blank={}},primary_present=false}}]
pages.bookmarks=[{page=0,title={math='\frac{a}',alt="covered"}}]
"#,
    )?;
    let error = Recipe::read(file)
        .expect_err("missing denominator")
        .to_string();
    assert!(
        error.contains("pages.bookmarks[0]") && error.contains("math"),
        "{error}"
    );
    Ok(())
}
