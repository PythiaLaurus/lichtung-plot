use lichtung_plot_ndarray::{
    coordinates::AxisTick,
    data::DataRole,
    layout::Rect,
    output::Format,
    scales::SizeScale,
    text::{self, TextAlignment, TextBounds, TextDirection, TextLayout},
    theme::TextTheme,
    AdapterError, Line, MathBreaks, MathDirection, MathStyle, Raincloud, Scatter, Text,
    TextLineMetrics, TextMetrics, TextRun, TextRunKind, TextRunSize, TextRunStyle, TextSyntax,
    Theme,
};
use ndarray::{array, s};

#[test]
fn exact_ticks_keep_masked_view_order_and_literal_labels() -> Result<(), AdapterError> {
    let data = array![[0., 2.], [1., 3.], [2., 4.]];
    let present = array![[true, true], [true, false], [true, true]];
    let source = (data.slice(s![..;-1, ..]), present.slice(s![..;-1, ..]));
    let plot = Scatter::from_data(source, 0, 1)?
        .x_ticks::<f64>(vec![(1., Text::math("x_1").alt_text("first sample"))])
        .y_ticks(vec![AxisTick::new(2., "$y_2$")]);
    let y = plot.data(DataRole::Y)?.numeric()?;
    assert_eq!(y.iter().collect::<Vec<_>>(), [Some(4.), None, Some(2.)]);
    let svg = plot.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains(r#"aria-label="first sample""#));
    assert!(text.contains(">$y_2$<"));
    Ok(())
}

#[test]
fn edited_title_preserves_source_lookup_and_the_original_plot() -> Result<(), AdapterError> {
    let data = array![[1., 3., 7.], [0., 2., 9.]];
    let present = array![[true, true, false], [true, true, true]];
    let source = (data.slice(s![..;-1, ..]), present.slice(s![..;-1, ..]));
    let base = Scatter::from_data(source, 0, 1)?.title_alignment(TextAlignment::End);
    assert_eq!(base.get_title(), None);
    assert_eq!(base.get_x_label(), None);
    assert_eq!(base.get_caption(), None);

    let raw = "速率 $v_1$";
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let heading = Text::from_markup(raw, TextSyntax::Mathtext)?
        .alt_text("speed")
        .style(style.clone());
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
    let edited = stored.clone().replace_run([1], replacement)?;
    let updated = original
        .clone()
        .title(edited)
        .point_size(2, SizeScale::default())?;
    assert_eq!(
        updated.get_y_label().unwrap().get_math_breaks(),
        Some(MathBreaks::Relations)
    );
    let title = updated.get_title().unwrap();
    assert_eq!(title.as_str(), "速率 v_2");
    assert_eq!(title.get_markup_source(), None);
    assert_eq!(title.get_alt_text(), None);
    assert_eq!(title.get_style(), Some(&style));
    assert_eq!(
        title.get_layout().unwrap().get_alignment(),
        Some(TextAlignment::End)
    );
    let run = &title.parts()[1];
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
        Some((TextSyntax::Mathtext, raw))
    );
    assert_eq!(stored.get_alt_text(), Some("speed"));
    let sizes = updated.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [Some(9.), None]);
    Ok(())
}

#[test]
fn reversed_view_title_wraps_with_its_run_sizes_intact() -> Result<(), AdapterError> {
    let data = array![[0., 2., 7.], [1., 3., 8.], [2., 4., 9.]];
    let present = array![[true, true, false], [true, true, true], [true, true, true]];
    let source = (data.slice(s![..;-1, ..]), present.slice(s![..;-1, ..]));
    let heading = Text::runs(vec![
        "speed ".into(),
        TextRun::from("speed").style(TextRunStyle::default().relative_size(1.5)?),
    ]);
    let plot = Scatter::from_data(source, 0, 1)?.title(heading.clone());
    let stored: &Text = plot.get_title().unwrap();
    assert_eq!(stored, &heading);
    let natural: TextMetrics = stored.measure()?;
    assert_eq!(natural.line_count(), 1);

    let theme = Theme::publication();
    let body: &TextTheme = theme.typography().get_composition().get_body();
    let width = natural.width() * 0.8;
    let wrapped = stored.measure_with(body, TextBounds::new(Some(width), None, None)?)?;
    let lines: &[TextLineMetrics] = wrapped.lines();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].advance() < lines[1].advance());
    assert!(lines[0].baseline() < lines[1].baseline());
    let ink: Rect = wrapped.ink_bounds().unwrap();
    assert!(ink.width() <= width);

    let plot = plot.point_size(2, SizeScale::default())?;
    let sizes = plot.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [Some(9.), Some(8.), None]);
    Ok(())
}

#[test]
fn editing_mathml_label_direction_preserves_paragraph_direction() -> Result<(), AdapterError> {
    let data = array![[1., 3.], [0., 2.]];
    let xml = r#"<math dir="rtl"><mi>t</mi><mo>&lt;</mo><mn>12</mn></math>"#;
    let label = Text::from_markup(xml, TextSyntax::Mathml)?
        .layout(TextLayout::default().direction(TextDirection::LeftToRight));
    let original = Scatter::from_data(data.view(), 0, 1)?.x_label(label);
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
    let data = array![[1., 3.], [0., 2.]];
    let source = data.slice(s![..;-1, ..]);
    let color = Text::math("T").alt_text("temperature");
    let size = Text::runs(vec!["r".into(), TextRun::Superscript("2".into())]);
    let scatter = Scatter::from_data(source, 0, 1)?
        .color_label(color.clone())
        .point_size_label(size.clone());
    assert_eq!(scatter.get_color_label(), Some(&color));
    assert_eq!(scatter.get_point_size_label(), Some(&size));
    let line = Line::from_data(source, 0, 1)?.line_width_label(size.clone());
    assert_eq!(line.get_line_width_label(), Some(&size));
    let rain = Raincloud::columns_from_data(source, ..)?.hue_label(color.clone());
    assert_eq!(rain.get_hue_label(), Some(&color));
    Ok(())
}
