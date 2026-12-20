use lichtung_plot::{
    layout::GridCellState,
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
    for result in [
        mosaic(&[&["A", "."], &[".", "A"]]),
        mosaic(&[&[".", "A"], &["A", "."]]),
    ] {
        let error = result.err().unwrap().to_string();
        assert!(
            error.contains("\"A\"") && error.contains("empty"),
            "{error}"
        );
    }
    let error = mosaic(&[&["A", "."], &[".", "A"]])
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("(0, 1)"), "{error}");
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
    let source = Canvas::mosaic([["总览", "总览", "."], ["left", "right", "right"]])?;
    let slots = source.slots();
    assert_eq!(slots.len(), 3);
    assert_eq!(
        slots
            .iter()
            .map(|slot| (
                slot.name().unwrap(),
                slot.row(),
                slot.column(),
                slot.row_span(),
                slot.column_span(),
                slot.is_filled(),
                slot.reservation(),
            ))
            .collect::<Vec<_>>(),
        vec![
            ("总览", 0, 0, 1, 2, false, None),
            ("left", 1, 0, 1, 1, false, None),
            ("right", 1, 1, 1, 2, false, None),
        ]
    );
    let custom = Canvas::mosaic_with_empty([["A", "."], ["A", "-"]], "-")?;
    assert_eq!(
        custom
            .slots()
            .iter()
            .map(|slot| slot.name().unwrap())
            .collect::<Vec<_>>(),
        vec!["A", "."]
    );

    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(template) = Theme::publication().with_context(|| layout.build())?
    else {
        panic!("Canvas")
    };
    assert!(template.slots().iter().all(|slot| !slot.is_filled()));
    let template_cells = template.layout_report()?.grid_cells().to_vec();
    assert_eq!(template_cells[0].state(), GridCellState::Vacant);
    assert_eq!(template_cells[1].state(), GridCellState::Covered);
    assert_eq!(template_cells[2].state(), GridCellState::Empty);
    let partial = Theme::publication().with_context(|| template.panel_named("总览", line()))?;
    let cells = partial.layout_report()?.grid_cells().to_vec();
    assert_eq!(cells[0].state(), GridCellState::Filled);
    assert_eq!(cells[1].state(), GridCellState::Covered);
    assert_eq!(cells[2].state(), GridCellState::Empty);
    assert_eq!(cells[3].state(), GridCellState::Vacant);
    assert_eq!(cells[4].state(), GridCellState::Vacant);
    assert_eq!(cells[5].state(), GridCellState::Covered);

    let filled = source
        .panel_named("总览", line())?
        .panel_named("left", line())?
        .panel_named("right", line())?;
    assert!(filled
        .slots()
        .iter()
        .all(lichtung_plot::layout::PanelSlot::is_filled));
    let recipe = filled.get_recipe()?;
    let mut inputs = Bindings::new();
    for name in ["总览", "left", "right"] {
        inputs = inputs
            .bind(format!("{name}_x"), NumericValues::new("day", [0., 1., 2.]))?
            .bind(
                format!("{name}_y"),
                NumericValues::new("value", [3., 4., 2.]),
            )?;
    }
    let RecipeFigure::Canvas(rebuilt) =
        Theme::publication().with_context(|| recipe.build_with(&inputs))?
    else {
        panic!("Canvas")
    };
    assert_eq!(
        rebuilt
            .slots()
            .iter()
            .map(|slot| (
                slot.name().unwrap(),
                slot.row(),
                slot.column(),
                slot.row_span(),
                slot.column_span(),
                slot.is_filled(),
            ))
            .collect::<Vec<_>>(),
        vec![
            ("总览", 0, 0, 1, 2, true),
            ("left", 1, 0, 1, 1, true),
            ("right", 1, 1, 1, 2, true),
        ]
    );
    assert_eq!(
        rebuilt.layout_report()?.grid_cells()[1].state(),
        GridCellState::Covered
    );
    Ok(())
}

#[test]
fn tags_follow_nested_reading_order_and_count_an_explicit_identifier() -> Result<()> {
    use lichtung_plot::layout::{LayoutNode, PanelTagSequence, ReadingDirection, TagNesting};
    fn tags(nodes: &[LayoutNode]) -> Vec<&str> {
        let mut found = Vec::new();
        for node in nodes {
            if let Some(text) = node.panel_tag() {
                found.push(text.as_str());
            }
            found.extend(tags(node.children()));
        }
        found.sort_unstable();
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
    assert_eq!(
        tags(flat.layout_report()?.nodes()),
        ["(ab)", "(ac)", "(z)", "custom"]
    );
    let reset = page.auto_panel_tags(seq.nested(TagNesting::Restart));
    assert_eq!(
        tags(reset.render()?.layout_report()?.nodes()),
        ["(aa)", "(aa)", "(z)", "custom"]
    );
    assert_eq!(
        tags(
            reset
                .auto_panel_tags(None)
                .render()?
                .layout_report()?
                .nodes()
        ),
        ["custom"]
    );
    Ok(())
}
