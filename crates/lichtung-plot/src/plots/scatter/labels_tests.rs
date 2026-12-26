use crate::{
    data::{DataRole, KeyValues, MemberAddress, SourceRows, TextValues},
    elements::{ElementEdit, ElementQuery, ElementRef, ElementRole, PointLabels},
    recipe::{Bindings, RecipeFigure},
    CategoryValues, Color, NumericValues, Plot, Result, Text, TextSyntax,
};

fn base() -> Result<Plot<crate::kind::Scatter>> {
    Ok(Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    )
    .source_rows(SourceRows::new([71, 93])?))
}

fn labels(plot: &Plot<crate::kind::Scatter>) -> Result<ElementRef> {
    let parent = plot.element_ref(ElementQuery::root())?;
    plot.element_ref(ElementQuery::children(&parent).role(ElementRole::DataLabel))
}

#[test]
fn label_binding_keeps_raw_strings_instead_of_category_aliases() -> Result<()> {
    let raw = CategoryValues::new("eq", ["x_1", "x_0"])?;
    let aliases =
        CategoryValues::new("id", ["1", "0"])?.with_key_values(KeyValues::Strings(raw))?;
    let plot = base()?.labels_at(aliases, PointLabels::default().syntax(TextSyntax::Math))?;
    let snapshot = plot.read_element(&labels(&plot)?)?;
    assert_eq!(
        snapshot.category(DataRole::Labels)?.get(0),
        Some(Some("x_1"))
    );
    Ok(())
}

#[test]
fn a_non_string_label_reports_its_original_record() -> Result<()> {
    use crate::data::{RawKey, RawKeyValues};
    let raw = RawKeyValues::new("key", [RawKey::from("x_0"), RawKey::from(7)])?;
    let projection = CategoryValues::new("projection", ["first", "second"])?
        .with_key_values(KeyValues::Raw(raw))?;
    let err = base()?
        .labels_at(projection, PointLabels::default())
        .err()
        .unwrap();
    assert_eq!(
        err.diagnostic().unwrap().context().member(),
        Some(&MemberAddress::RowId(93))
    );
    Ok(())
}

#[test]
fn ambiguous_fragment_styles_cannot_partially_restyle_the_receiver() -> Result<()> {
    use crate::{builder::recipe::style::apply_plot_recipe, TextRun, TextRunStyle, Theme};
    let plot = base()?.labels_at(["a", "b"], PointLabels::default())?;
    let group = labels(&plot)?;
    let red = TextRunStyle::default().color(Color::rgb(180, 0, 0));
    let donor = plot.clone().theme(Theme::publication()).edit_elements(
        [group.clone()],
        [ElementEdit::text(Text::runs(vec![TextRun::Math(
            "x".into(),
        )
        .style(red)]))],
    )?;
    let style = donor.get_recipe()?.style()?;
    let mut target = plot.edit_elements(
        [group],
        [ElementEdit::text(Text::from_markup(
            "$a$ and $b$",
            TextSyntax::Mathtext,
        )?)],
    )?;
    let error = apply_plot_recipe(&mut target, &style).unwrap_err();
    assert!(
        error.to_string().contains("ambiguous fragments.math"),
        "{error}"
    );
    assert!(target.get_theme().is_none());
    Ok(())
}

#[test]
fn reordering_label_inputs_moves_the_edit_with_its_source_id() -> Result<()> {
    let plot = base()?.labels_at([Text::new("a"), Text::new("b")], PointLabels::default())?;
    let member = labels(&plot)?.row_id(71);
    let plot = plot.edit_elements([member], [ElementEdit::font_size(22.)?])?;
    let inputs = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 0.]))?
        .bind("y", NumericValues::new("y", [0., 1.]))?
        .bind("source_rows", SourceRows::new([93, 71])?)?
        .bind(
            "labels_at",
            TextValues::nullable("t", [Some(Text::new("b")), Some(Text::new("a"))])?,
        )?;
    let RecipeFigure::Scatter(rebound) = plot.get_recipe()?.build_with(&inputs)? else {
        panic!("expected scatter")
    };
    let group = labels(&rebound)?;
    let output = rebound.render()?;
    assert_ne!(
        output
            .text_metrics(group.row_slot(0))?
            .font_size()
            .to_bits(),
        22_f64.to_bits()
    );
    assert_eq!(
        output
            .text_metrics(group.row_slot(1))?
            .font_size()
            .to_bits(),
        22_f64.to_bits()
    );
    Ok(())
}

#[test]
fn a_single_row_facet_does_not_renumber_its_label_slot() -> Result<()> {
    let plot = base()?
        .labels_at(["a", "b"], PointLabels::default())?
        .facet(crate::layout::FacetSpec::column(CategoryValues::new(
            "arm",
            ["a", "b"],
        )?));
    let frame = plot.render_for_picking()?;
    let at = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::DataLabel && e.source_rows().unwrap().get(0) == Some(93))
        .unwrap()
        .reference()
        .unwrap();
    let group = at.declaration();
    assert_eq!(
        frame.output().text_metrics(at)?,
        frame
            .output()
            .text_metrics_in(at.panel(), group.row_slot(1))?
    );
    assert!(frame
        .output()
        .text_metrics_in(at.panel(), group.row_slot(0))
        .is_err());
    Ok(())
}

#[test]
fn preflight_does_not_require_glyphs_for_labels_outside_the_window() -> Result<()> {
    use crate::font::canonical::{
        test_sans_stack, tests::build_test_font_with_coverage, with_fixture_fonts,
    };
    let coverage: Vec<_> = (' '..='~').chain(['−']).collect();
    let font = build_test_font_with_coverage("Test Sans", &coverage);
    let theme = crate::Theme::publication()
        .customize()
        .font_stack(test_sans_stack().clone())?
        .build()?;
    let plot = base()?
        .theme(theme)
        .labels_at(["ok", "Ω"], PointLabels::default())?;
    with_fixture_fonts(vec![font], || {
        let failure = plot.preflight().unwrap_err();
        assert!(failure.to_string().contains("U+03A9"), "{failure}");
        assert_eq!(
            failure.diagnostic().unwrap().context().member(),
            Some(&MemberAddress::RowId(93))
        );
        plot.x_limits(-0.5, 0.5).preflight()
    })
}

#[test]
fn leader_starts_at_the_outside_of_the_point_outline() -> Result<()> {
    use crate::{
        style::Stroke,
        text::{LabelRepel, RepelDirection},
    };
    let frame = Plot::scatter(NumericValues::new("x", [1.]), NumericValues::new("y", [1.]))
        .x_limits(0., 2.)
        .y_limits(0., 2.)
        .size(400, 240)
        .point_outline_stroke(Stroke::new(Color::rgb(12, 34, 56), 8.)?)
        .labels_at(
            ["label"],
            PointLabels::default().repel(
                LabelRepel::default()
                    .direction(RepelDirection::X)
                    .point_padding_px(12.)?,
            ),
        )?
        .render_for_picking()?;
    let point = frame
        .elements()
        .iter()
        .find(|el| el.role() == ElementRole::Point)
        .unwrap()
        .ink_bounds()
        .unwrap();
    let entry = &frame.output().layout_report()?.label_repels()[0];
    let crate::elements::PathCommand::MoveTo(x, _) = entry.leader().unwrap().commands()[0] else {
        panic!("missing leader start");
    };
    let edge = if entry.box_rect().unwrap().left() > entry.anchor()[0] {
        point.left() + point.width()
    } else {
        point.left()
    };
    assert!((x - edge).abs() < 0.01);
    Ok(())
}

#[test]
fn repel_measures_all_ink_before_applying_the_panel_clip() -> Result<()> {
    use crate::text::{LabelRepel, TextLayout, TextOverflow, TextVisibility};
    let layout = TextLayout::default()
        .visibility(TextVisibility::all())
        .overflow(TextOverflow::clip());
    let plot = Plot::scatter(NumericValues::new("x", [2.]), NumericValues::new("y", [1.]))
        .x_limits(0., 2.)
        .y_limits(0., 2.)
        .labels_at(
            ["edge member"],
            PointLabels::default()
                .layout(layout)
                .repel(LabelRepel::default()),
        )?;
    let out = plot.render()?;
    let edge = &out.layout_report()?.label_repels()[0];
    let text = out.text_metrics(edge.reference())?;
    let bounds = edge.box_rect().unwrap();
    assert!(bounds.width() >= text.width());
    assert!(bounds.left() + bounds.width() < edge.anchor()[0]);
    assert_eq!(
        text.visible_bounds().unwrap(),
        text.page_ink_bounds().unwrap()
    );
    Ok(())
}

#[test]
fn a_label_that_cannot_fit_reports_the_failed_member() -> Result<()> {
    use crate::text::{LabelRepel, RepelDirection};
    let plot = base()?
        .size(260, 240)
        .x_limits(-1., 2.)
        .y_limits(-1., 2.)
        .labels_at(
            ["ok", "unbreakable_label_that_cannot_fit_beside_the_point"],
            PointLabels::default().repel(LabelRepel::default().direction(RepelDirection::X)),
        )?;
    let error = plot.render().err().unwrap();
    assert_eq!(
        error.diagnostic().unwrap().context().member(),
        Some(&MemberAddress::RowId(93)),
        "{error}"
    );
    Ok(())
}
