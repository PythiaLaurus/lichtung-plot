use lichtung_plot_polars::{
    data::DataRole, scales::SizeScale, text::TextLayout, AdapterError, Line, MathStyle, Raincloud,
    Scatter, Text, TextRun, TextRunKind, TextRunSize, TextRunStyle, TextSyntax, Theme,
};
use polars_core::prelude::{Column, DataFrame};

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
        .alt_text("second velocity")
        .style(TextRunStyle::default().relative_size(1.25)?);
    let edited = stored.clone().replace_run([0, 0], replacement)?;
    let updated = original
        .clone()
        .title(edited)
        .point_size("mass", SizeScale::default())?;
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
