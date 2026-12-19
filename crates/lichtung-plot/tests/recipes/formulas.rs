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
        format!("recipe_version='0.6.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\ntitle={{runs=[{runs}]}}\n"),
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

fn local_key(
    size: f64,
    math: &str,
    paint: lichtung_plot::Color,
    flow: bool,
) -> Result<lichtung_plot::Canvas> {
    use lichtung_plot::{
        composition::Placement,
        coordinates::{Affine2D, Transform2D},
        layout::{BadgeLayout, ReservedSlot},
        Canvas, Element,
    };
    let patch = Element::rect(0., 0., size, 9.)?
        .name("patch")?
        .fill_paint(paint)
        .no_stroke()
        .transform(Transform2D::local().after(Affine2D::translate(size, 1.)?));
    let label = Element::text(Text::runs(vec![
        TextRun::Math(math.into()),
        TextRun::formula(measured(size)?),
    ]))
    .name("label")?;
    let key = Element::group([patch, label]).name("key")?;
    let key = if flow {
        key.layout(BadgeLayout)?
    } else {
        key.viewport(Rect::new(0., 0., 170., 60.)?)
    };
    Canvas::grid(1, 2)?
        .panel(0, 0, key)?
        .reserve(0, 1, ReservedSlot::at_least(120., 80.)?)?
        .panel_placement(Placement::in_slot(
            Element::segment(0., 0., size, 8.)?
                .name("line")?
                .opacity(size / 100.)?,
            0,
            1,
        )?)
}

#[test]
fn local_element_groups_preserve_inputs_and_edits_but_style_only_the_receivers_roles() -> Result<()>
{
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery},
        recipe::CanvasRecipeScope,
        Canvas, Color, Element,
    };
    let blue = Color::rgb(20, 60, 240);
    let root = ElementQuery::root().panel((0, 0).into()).name("key");
    let child = |canvas: &Canvas, name: &str| {
        canvas.element_ref(ElementQuery::children(&canvas.element_ref(root.clone())?).name(name))
    };
    let placed =
        |canvas: &Canvas| ElementQuery::root().panel(canvas.free_panels()[0].path().clone());
    let source = local_key(12., "x_1", blue, true)?;
    let label = child(&source, "label")?;
    let row = source.element_ref(placed(&source))?.row_slot(0);
    let source = source
        .edit_elements([label], ElementEdit::font_size(21.)?)?
        .edit_elements([row], ElementEdit::visible(false))?;
    let full = source.get_recipe()?;
    assert_eq!(full.bindings().len(), 1);
    let input = &full.bindings()[0];
    assert!(input.requirements()[0]
        .role()
        .contains(".element.children[1].text.runs[1].formula"));
    let RecipeFigure::Canvas(rebuilt) = full.build_with([(input.name(), measured(26.)?)])? else {
        panic!("canvas")
    };
    assert!(rebuilt
        .read_element(&rebuilt.element_ref(root.clone())?)?
        .get_element()
        .unwrap()
        .get_layout()
        .is_some());
    assert_eq!(
        rebuilt
            .element_properties(&rebuilt.element_ref(placed(&rebuilt))?.row_slot(0))?
            .visible()?,
        Some(false)
    );
    let rebuilt_label = rebuilt.element_properties(&child(&rebuilt, "label")?)?;
    assert_eq!(rebuilt_label.font_size()?, Some(21.));
    let text = rebuilt_label.text()?.unwrap();
    assert_eq!(text.parts()[0], TextRun::Math("x_1".into()));
    assert_eq!(
        text.parts()[1].get_formula().unwrap().advance().to_bits(),
        26_f64.to_bits()
    );
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(vacant) = layout.build()? else {
        panic!("canvas")
    };
    assert!(vacant.slots().iter().all(|s| !s.is_filled()));
    let target = local_key(31., "y_2", Color::rgb(180, 25, 25), false)?;
    let patch = child(&target, "patch")?;
    let label = child(&target, "label")?;
    let line = target.element_ref(placed(&target))?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = target.clone().apply_style(&style)?;
        let actual = styled.read_element(&patch)?;
        let old = target.read_element(&patch)?;
        let donor = source.read_element(&child(&source, "patch")?)?;
        assert_eq!(
            actual.get_element().unwrap().get_transform(),
            old.get_element().unwrap().get_transform()
        );
        assert_eq!(
            actual.get_element().unwrap().local_ink_bounds()?,
            old.get_element().unwrap().local_ink_bounds()?
        );
        assert_eq!(
            actual.get_element().unwrap().get_fill(),
            donor.get_element().unwrap().get_fill()
        );
        assert_eq!(
            styled.element_properties(&label)?.text()?,
            target.element_properties(&label)?.text()?
        );
        assert_eq!(styled.element_properties(&label)?.font_size()?, Some(21.));
        assert_eq!(styled.element_properties(&line)?.opacity()?, Some(0.12));
        assert_eq!(
            styled.element_properties(&line.row_slot(0))?.visible()?,
            None
        );
        let mismatch = target
            .clone()
            .replace_element(&patch, Element::point_at(0., 0.)?)?;
        assert!(mismatch.apply_style(&style).is_err());
    }
    Ok(())
}

#[test]
fn tile_paths_belong_to_the_recipe_and_load_only_when_adopted() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("page.toml");
    fs::write(
        &path,
        r#"
recipe_version="0.6.0"
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,element={kind="rect",box=[0,0,35,20],fill={kind="tile",size=[10,6],asset="pattern.svg"}}}]
[[placements]]
at=[10,10]
element={kind="rect",box=[0,0,35,20],fill={kind="tile",size=[10,6],element={kind="rect",x=0,y=0,width=10,height=6,fill={kind="tile",size=[10,6],asset="other.svg"}}}}
"#,
    )?;
    let full = Recipe::read(&path)?;
    let style = full.style()?;
    let moved = tempfile::tempdir()?;
    let copy = moved.path().join("page.toml");
    full.write(&copy)?;
    style.write(moved.path().join("style.toml"))?;
    let moved_full = Recipe::read(&copy)?;
    assert!(moved_full.build().is_err());
    fs::write(dir.path().join("pattern.svg"), SVG)?;
    let RecipeFigure::Canvas(canvas) = moved_full.build()? else {
        panic!()
    };
    let expected = canvas
        .render()?
        .encode(lichtung_plot::output::Format::svg())?;
    assert!(moved_full.placements().is_err());
    fs::write(
        dir.path().join("other.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="6"><rect width="8" height="4"/></svg>"#,
    )?;
    let items = moved_full.placements()?;
    assert_eq!(items.len(), 1);
    let composed = canvas
        .render()?
        .compose(items.clone())?
        .encode(lichtung_plot::output::Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&composed).unwrap()).unwrap();
    let images: std::collections::HashSet<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("image"))
        .filter_map(|n| n.attribute("href"))
        .collect();
    assert_eq!(images.len(), 2);
    assert!(images.iter().all(|s| s.starts_with("data:image/")));
    let styled = canvas
        .apply_style(&style)?
        .apply_style(moved.path().join("style.toml"))?;
    fs::remove_file(dir.path().join("pattern.svg"))?;
    fs::remove_file(dir.path().join("other.svg"))?;
    assert_eq!(
        styled
            .render()?
            .encode(lichtung_plot::output::Format::svg())?,
        expected
    );
    assert_eq!(
        styled
            .render()?
            .compose(items)?
            .encode(lichtung_plot::output::Format::svg())?,
        composed
    );
    Ok(())
}

#[test]
fn mapped_tiles_survive_adoption_and_new_margins() -> Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        elements::PointLabels,
        layout::{FacetMapMode, FacetMargin, FacetSpec, PanelPath},
        output::Format,
        style::Paint,
        text::{TextFrame, TextLayout},
        CategoryValues, NumericValues as N,
    };
    let dir = tempfile::tempdir()?;
    let asset = dir.path().join("pattern.svg");
    fs::write(&asset, SVG)?;
    let paint = Paint::tile_image(ImageAsset::from_path(&asset)?, (10., 6.))?;
    let title =
        Text::new("receiver").layout(TextLayout::default().frame(TextFrame::square().fill(paint)));
    let make = |text: Text| {
        let overlay = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 2.])).labels_at(
            ["one", "two"],
            PointLabels::default().layout(text.get_layout().cloned().unwrap_or_default()),
        )?;
        let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [2., 3.])).title(text);
        Plot::facet_map(
            FacetSpec::row(CategoryValues::new("site", ["A", "B"])?),
            [N::new("v", [1., 2.])],
            &plot,
        )?
        .replace_panel(&PanelPath::root().facet("B"), &plot)?
        .map_facets(overlay, PanelPath::root().facet("B"), FacetMapMode::Overlay)
    };
    let donor = make(title)?;
    let target = make(Text::new("receiver"))?;
    let path = dir.path().join("map.toml");
    donor.recipe(&path)?;
    let mut doc = fs::read_to_string(&path)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let map = &mut doc["faceted"]["map"];
    map["draw"]["plot"]["title"]["layout"]["frame"]["fill"]["asset"] =
        toml_edit::value("pattern.svg");
    map["edits"][0]["plot"]["title"]["layout"]["frame"]["fill"]["asset"] =
        toml_edit::value("pattern.svg");
    fs::write(&path, doc.to_string())?;
    fs::remove_file(&asset)?;
    let style = Recipe::read(&path)?.style()?;
    assert!(target.clone().apply_style(&style).is_err());
    fs::write(&asset, SVG)?;
    let styled = target.apply_style(&style)?;
    fs::remove_file(&asset)?;
    let rebind = |root: lichtung_plot::Faceted| {
        root.source_rows(SourceRows::new([11, 12])?)?
            .facet_margins(["site"])
    };
    let render = |owner: &lichtung_plot::Faceted| owner.render()?.encode(Format::svg());
    assert!(render(&styled)? == render(&donor)?);
    let actual = rebind(styled)?;
    let expected = rebind(donor)?;
    let total = PanelPath::root().facet(FacetMargin::total());
    assert_eq!(
        actual.get_panel(&total)?.get_title(),
        actual.get_panel(&PanelPath::root().facet("A"))?.get_title()
    );
    assert!(render(&actual)? == render(&expected)?);
    Ok(())
}
