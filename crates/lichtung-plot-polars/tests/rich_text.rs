use lichtung_plot_polars::{
    data::DataRole,
    layout::Rect,
    scales::SizeScale,
    text::{self, TextBounds, TextDirection, TextLayout, TextOverflow},
    theme::TextTheme,
    AdapterError, Line, MathBreaks, MathDirection, MathStyle, Raincloud, Scatter, Text,
    TextLineMetrics, TextMetrics, TextRun, TextRunKind, TextRunSize, TextRunStyle, TextSyntax,
    Theme,
};
use polars_core::prelude::{Column, DataFrame, IdxCa};

fn observations() -> DataFrame {
    DataFrame::new_infer_height(vec![
        Column::new("speed".into(), [3., 2.]),
        Column::new("sample".into(), ["B", "A"]),
        Column::new("time".into(), [1., 0.]),
        Column::new("mass".into(), [None, Some(9.)]),
    ])
    .unwrap()
}

#[test]
fn edited_title_preserves_source_lookup_and_the_original_plot() -> Result<(), AdapterError> {
    let frame = observations();
    let base = Scatter::from_data(&frame, "time", "speed")?;
    assert_eq!(base.get_title(), None);
    assert_eq!(base.get_x_label(), None);
    assert_eq!(base.get_caption(), None);

    let raw = "**Speed**";
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let heading = Text::from_markup(raw, TextSyntax::Markdown)?
        .alt_text("speed")
        .style(style.clone())
        .layout(TextLayout::default());
    let velocity = Text::math("v_i")
        .math_style(MathStyle::Display)
        .math_breaks(MathBreaks::Relations)
        .alt_text("velocity");
    let original = base
        .title(heading)
        .subtitle("")
        .caption(Text::runs(vec![]))
        .x_label("$t$")
        .y_label(velocity.clone());
    assert_eq!(original.get_subtitle(), Some(&Text::new("")));
    assert_eq!(original.get_caption(), Some(&Text::runs(vec![])));
    assert_eq!(original.get_x_label(), Some(&Text::new("$t$")));
    assert_eq!(original.get_y_label(), Some(&velocity));

    let stored: &Text = original.get_title().unwrap();
    let replacement = TextRun::Math("v_2".into())
        .math_breaks(text::MathBreaks::Binary)
        .math_direction(text::MathDirection::RightToLeft)
        .alt_text("second velocity")
        .style(TextRunStyle::default().relative_size(1.25)?);
    let edited = stored.clone().replace_run([0, 0], replacement)?;
    let updated = original
        .clone()
        .title(edited)
        .point_size("mass", SizeScale::default())?;
    assert_eq!(
        updated.get_y_label().unwrap().get_math_breaks(),
        Some(MathBreaks::Relations)
    );
    let title = updated.get_title().unwrap();
    assert_eq!(title.as_str(), "v_2");
    assert_eq!(title.get_markup_source(), None);
    assert_eq!(title.get_alt_text(), None);
    assert_eq!(title.get_style(), Some(&style));
    assert_eq!(title.get_layout(), Some(&TextLayout::default()));
    let span = &title.parts()[0];
    assert_eq!(span.get_style(), stored.parts()[0].get_style());
    let run = &span.children()[0];
    assert_eq!(run.kind(), TextRunKind::Math);
    assert_eq!(run.get_math_breaks(), Some(MathBreaks::Binary));
    assert_eq!(run.get_math_direction(), Some(MathDirection::RightToLeft));
    assert_eq!(run.get_alt_text(), Some("second velocity"));
    assert_eq!(
        run.get_style().unwrap().get_font_size(),
        Some(TextRunSize::Em(1.25))
    );
    assert_eq!(
        stored.get_markup_source(),
        Some((TextSyntax::Markdown, raw))
    );
    assert_eq!(stored.get_alt_text(), Some("speed"));
    let sizes = updated.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [None, Some(9.)]);
    Ok(())
}

#[test]
fn reordered_subset_label_keeps_markup_after_a_line_cap() -> Result<(), AdapterError> {
    let frame = DataFrame::new_infer_height(vec![
        Column::new("time".into(), [0., 1., 2.]),
        Column::new("speed".into(), [2., 3., 4.]),
        Column::new("mass".into(), [None, Some(8.), Some(9.)]),
    ])
    .unwrap()
    .take(&IdxCa::from_vec("rows".into(), vec![2, 0]))
    .unwrap();
    let label = Text::from_markup("Speed<br>m/s", TextSyntax::Html)?
        .layout(TextLayout::default().overflow(TextOverflow::hide()));
    let plot = Scatter::from_data(&frame, "time", "speed")?.y_label(label.clone());
    let stored: &Text = plot.get_y_label().unwrap();
    let theme = Theme::publication();
    let body: &TextTheme = theme.typography().get_composition().get_body();
    let capped: TextMetrics = stored.measure_with(body, TextBounds::new(None, None, Some(1))?)?;
    assert!(capped.is_hidden());
    assert_eq!(capped.first_baseline(), None);

    assert_eq!(stored, &label);
    let natural = stored.measure()?;
    let lines: &[TextLineMetrics] = natural.lines();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].baseline() < lines[1].baseline());
    let logical: Rect = natural.logical_bounds();
    assert!(logical.height() > lines[0].logical_bounds().height());

    let plot = plot.point_size("mass", SizeScale::default())?;
    let sizes = plot.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [Some(9.), None]);
    Ok(())
}

#[test]
fn editing_mathml_label_direction_preserves_paragraph_direction() -> Result<(), AdapterError> {
    let frame = observations();
    let xml = r#"<math dir="rtl"><mi>t</mi><mo>&lt;</mo><mn>12</mn></math>"#;
    let label = Text::from_markup(xml, TextSyntax::Mathml)?
        .layout(TextLayout::default().direction(TextDirection::LeftToRight));
    let original = Scatter::from_data(&frame, "time", "speed")?.x_label(label);
    let stored = original.get_x_label().unwrap();
    assert_eq!(
        stored.get_math_direction(),
        Some(MathDirection::RightToLeft)
    );
    assert_eq!(
        stored.get_layout().unwrap().get_direction(),
        Some(TextDirection::LeftToRight)
    );

    let updated = original
        .clone()
        .x_label(stored.clone().math_direction(MathDirection::LeftToRight));
    let edited = updated.get_x_label().unwrap();
    assert_eq!(
        edited.get_math_direction(),
        Some(MathDirection::LeftToRight)
    );
    assert_eq!(edited.get_layout(), stored.get_layout());
    assert_eq!(edited.semantic_text()?, stored.semantic_text()?);
    assert_eq!(edited.get_markup_source(), None);
    assert_eq!(stored.get_markup_source(), Some((TextSyntax::Mathml, xml)));
    Ok(())
}

#[test]
fn guide_titles_borrow_their_own_declarations() -> Result<(), AdapterError> {
    let frame = observations();
    let color = Text::math("T").alt_text("temperature");
    let size = Text::runs(vec!["r".into(), TextRun::Superscript("2".into())]);
    let scatter = Scatter::from_data(&frame, "time", "speed")?
        .color_label(color.clone())
        .point_size_label(size.clone());
    assert_eq!(scatter.get_color_label(), Some(&color));
    assert_eq!(scatter.get_point_size_label(), Some(&size));
    let line = Line::from_data(&frame, "time", "speed")?.line_width_label(size.clone());
    assert_eq!(line.get_line_width_label(), Some(&size));
    let rain = Raincloud::from_data(&frame, "sample", "speed")?.hue_label(color.clone());
    assert_eq!(rain.get_hue_label(), Some(&color));
    Ok(())
}
