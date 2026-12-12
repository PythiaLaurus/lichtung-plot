use lichtung_plot_ndarray::{
    coordinates::AxisTick, data::DataRole, output::Format, scales::SizeScale, AdapterError,
    Scatter, Text, TextRun, TextSyntax,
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
    let heading = Text::from_markup("rate $v_1$", TextSyntax::Mathtext)?.alt_text("speed");
    let original = Scatter::from_data(source, 0, 1)?.title(heading.clone());
    let stored: &Text = original.get_title().unwrap();
    let edited = stored
        .clone()
        .replace_run([1], TextRun::Math("v_2".into()))?;
    let updated = original
        .clone()
        .title(edited.clone())
        .point_size(2, SizeScale::default())?;
    assert_eq!(updated.get_title(), Some(&edited));
    assert_eq!(stored, &heading);
    let sizes = updated.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [Some(9.), None]);
    Ok(())
}
