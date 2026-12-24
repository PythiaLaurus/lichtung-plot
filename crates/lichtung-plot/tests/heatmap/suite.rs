use lichtung_plot::{
    elements::{ElementRole, MemberKey},
    guides::LegendPolicy,
    output::Format,
    scales::{ColorDomain, ContinuousColorScale},
    theme::OutlineTheme,
    BooleanValues, CategoryValues, Color, NumericValues, Plot, Result, Theme,
};

#[test]
fn highlight_uses_its_full_width_inside_the_selected_cell() -> Result<()> {
    let theme = Theme::publication();
    let cells = theme
        .annotations()
        .get_cells()
        .clone()
        .highlight_outline(OutlineTheme::new(Color::rgb(255, 0, 255), 8.)?)?;
    let annotations = theme.annotations().clone().cells(cells)?;
    let frame = Plot::heatmap(
        CategoryValues::new("column", ["A", "B"])?,
        CategoryValues::new("row", ["row"; 2])?,
        NumericValues::new("value", [1., 2.]),
    )
    .theme(theme.customize().annotations(annotations).build()?)
    .highlight_cells(BooleanValues::new("selected", [false, true]))
    .render_for_picking()?;

    let neighbor = MemberKey::cell("row", "A")?;
    let bounds = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Cell && e.member_key() == Some(&neighbor))
        .unwrap()
        .ink_bounds()
        .unwrap();
    let pixels = frame.output().pixels()?;
    let edge = bounds.left() + bounds.width();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "both probes lie inside the two visible heatmap cells"
    )]
    let sample = |dx: f64| {
        let row = (bounds.top() + bounds.height() / 2.) as usize;
        let i = row * pixels.stride() + (edge + dx) as usize * 4;
        &pixels.as_bytes()[i..i + 3]
    };
    assert_ne!(sample(-2.), [255, 0, 255]);
    assert_eq!(sample(6.), [255, 0, 255]);
    Ok(())
}

#[test]
fn diverging_guide_locates_zero_in_the_numeric_domain() -> Result<()> {
    let out = Plot::heatmap(
        CategoryValues::new("column", ["low", "high"])?,
        CategoryValues::new("row", ["row"; 2])?,
        NumericValues::new("value", [-1., 3.]),
    )
    .continuous_color_scale(ContinuousColorScale::diverging(
        0.,
        None,
        Some(ColorDomain::exact(-1., 3.)?),
    )?)
    .render()?;
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    let y = |value| {
        doc.descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(value))
            .unwrap()
            .attribute("y")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(((y("0") - y("-1")) / (y("3") - y("-1")) - 0.25).abs() < 0.001);
    Ok(())
}

#[test]
fn narrow_heatmap_rejects_indistinguishable_column_labels() -> Result<()> {
    let plot = Plot::heatmap(
        CategoryValues::new("column", ["Column 1", "Column 2"])?,
        CategoryValues::new("row", ["Row 1"; 2])?,
        NumericValues::new("value", [1., 2.]),
    )
    .legend(LegendPolicy::Hidden);
    plot.render()?;
    let err = plot.width(180).render().unwrap_err();
    assert!(
        err.to_string()
            .contains("text views become ambiguous after ellipsis"),
        "{err}"
    );
    Ok(())
}
