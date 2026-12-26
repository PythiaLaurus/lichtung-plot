use lichtung_plot::{
    layout::{GridCellReport, GridCellState},
    recipe::{Bindings, CanvasRecipeScope, RecipeFigure},
    Canvas, NumericValues, Plot, Result, Theme,
};

fn line() -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("day", [0., 1., 2.]),
        NumericValues::new("value", [3., 4., 2.]),
    )
}

fn mosaic(rows: &[&[&str]]) -> Result<Canvas> {
    Canvas::mosaic(rows.iter().map(|row| row.iter().copied()))
}

#[test]
fn mosaic_rejects_invalid_grids_and_reports_original_names_at_actual_cells() {
    let empty: [&[&str]; 0] = [];
    let error = mosaic(&empty).err().unwrap().to_string();
    assert!(error.contains("at least one row"), "{error}");
    let empty_row: &[&str] = &[];
    let error = mosaic(&[empty_row]).err().unwrap().to_string();
    assert!(
        error.contains("row 0") && error.contains("empty"),
        "{error}"
    );
    let error = mosaic(&[&["A", "B"], &["A"]]).err().unwrap().to_string();
    assert!(
        error.contains("ragged") && error.contains("row 1"),
        "{error}"
    );
    let error = mosaic(&[&["A", "A"], &["A", "B"]])
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("\"A\"") && error.contains("(1, 1)") && error.contains("\"B\""),
        "{error}"
    );
    // The conflicting cell precedes the first occurrence of the name.
    let error = mosaic(&[&[".", "A"], &["A", "."]])
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("\"A\"") && error.contains("empty") && error.contains("(0, 0)"),
        "{error}"
    );
    let error = mosaic(&[&[""]]).err().unwrap().to_string();
    assert!(
        error.contains("(0, 0)") && error.contains("empty name"),
        "{error}"
    );
    let error = Canvas::mosaic_with_empty([["A"]], "")
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("empty marker"), "{error}");
}

#[test]
fn mosaic_declares_named_vacant_spans_fills_and_round_trips_normal_recipes() -> Result<()> {
    use GridCellState::{Covered, Empty, Filled, Vacant};

    let source = Canvas::mosaic_with_empty([["总览", "总览", "-"], ["left", ".", "."]], "-")?
        .panel_named("总览", line())?;
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(template) = Theme::publication().with_context(|| layout.build())?
    else {
        panic!("Canvas")
    };
    let states = |grid: &Canvas| -> Result<Vec<GridCellState>> {
        Ok(grid
            .layout_report()?
            .grid_cells()
            .iter()
            .map(GridCellReport::state)
            .collect())
    };
    assert_eq!(
        states(&template)?,
        [Vacant, Covered, Empty, Vacant, Vacant, Covered]
    );
    let partial = template.panel_named(".", line())?;
    assert_eq!(
        states(&partial)?,
        [Vacant, Covered, Empty, Vacant, Filled, Covered]
    );

    let inputs = Bindings::new()
        .bind("总览_x", NumericValues::new("day", [1., 2.]))?
        .bind("总览_y", NumericValues::new("value", [4., 3.]))?;
    let RecipeFigure::Canvas(rebuilt) = source.get_recipe()?.build_with(&inputs)? else {
        panic!("Canvas")
    };
    assert_eq!(
        states(&rebuilt)?,
        [Filled, Covered, Empty, Vacant, Vacant, Covered]
    );
    assert_eq!(
        rebuilt
            .slots()
            .iter()
            .map(|slot| (
                slot.name().unwrap(),
                slot.row(),
                slot.column(),
                slot.column_span()
            ))
            .collect::<Vec<_>>(),
        [("总览", 0, 0, 2), ("left", 1, 0, 1), (".", 1, 1, 2)]
    );
    Ok(())
}

#[test]
fn tags_follow_nested_reading_order_and_count_an_explicit_identifier() -> Result<()> {
    use lichtung_plot::layout::PanelPath;
    use lichtung_plot::layout::{LayoutNode, PanelTagSequence, ReadingDirection, TagNesting};

    fn tags(nodes: &[LayoutNode]) -> Vec<(&PanelPath, &str)> {
        let mut found = Vec::new();
        for node in nodes {
            if let Some(text) = node.panel_tag() {
                found.push((node.owner(), text.as_str()));
            }
            found.extend(tags(node.children()));
        }
        found
    }
    let child = Canvas::mosaic([["a", "b"]])?
        .panel_named("b", line().panel_tag("custom")?)?
        .panel_named("a", line())?;
    let page = Canvas::mosaic([["wide", "wide"], ["left", "child"], ["vacant", "."]])?
        .panel_named("left", line())?
        .panel_named("child", child)?
        .panel_named("wide", line())?
        .size(1180, 980);
    let seq = PanelTagSequence::lower_alpha()
        .prefix("(")
        .suffix(")")
        .start(26)?
        .direction(ReadingDirection::RightToLeft);
    let base = Theme::publication();
    let roles = base.typography().get_annotations();
    let tag = roles.get_panel_tag().clone().font_size(19.5)?;
    let typography = base
        .typography()
        .clone()
        .annotations(roles.clone().panel_tag(tag)?)?;
    let flat = page
        .clone()
        .theme(base.customize().typography(typography).build()?)
        .auto_panel_tags(seq.clone())
        .render()?;
    let report = flat.publication_report(lichtung_plot::output::PublicationSpec::custom(
        flat.width() * 25.4 / 96.,
    )?)?;
    assert_eq!(report.panel_tag_count(), 4);
    assert!((report.panel_tag_min_pt().unwrap() - 19.5 * 0.75).abs() < 0.01);
    let svg = flat.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let xml = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    for label in ["(z)", "custom"] {
        let node = xml
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(label))
            .unwrap();
        assert_eq!(node.attribute("font-size"), Some("19.5"));
    }
    let wide = PanelPath::from((0, 0));
    let left = PanelPath::from((1, 0));
    let child = PanelPath::from((1, 1));
    let a = child.clone().panel(0, 0);
    let b = child.panel(0, 1);
    let check = |nodes: &[LayoutNode], inner, outer| {
        let labels = tags(nodes);
        assert_eq!(labels.len(), 4);
        for pair in [(&wide, "(z)"), (&b, "custom"), (&a, inner), (&left, outer)] {
            assert!(labels.contains(&pair), "{pair:?}");
        }
    };
    check(flat.layout_report()?.nodes(), "(ab)", "(ac)");
    let reset = page.auto_panel_tags(seq.nested(TagNesting::Restart));
    check(reset.layout_report()?.nodes(), "(aa)", "(aa)");
    let cleared = reset.auto_panel_tags(None).layout_report()?;
    assert_eq!(tags(cleared.nodes()), [(&b, "custom")]);
    Ok(())
}
