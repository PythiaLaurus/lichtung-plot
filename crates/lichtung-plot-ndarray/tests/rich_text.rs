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

#[test]
fn reversed_label_views_capture_native_trees_and_independent_validity() -> Result<(), AdapterError>
{
    use lichtung_plot_ndarray::{data::DataPayload, elements::PointLabels};
    let xy = array![[1., 3.], [0., 2.], [2., 5.]];
    let base = Scatter::from_data(xy.view(), 0, 1)?.source_rows(array![17, 4, 29].view())?;
    assert!(matches!(
        base.clone().labels_at(2, PointLabels::default()),
        Err(AdapterError::Column {
            role: "labels_at",
            index: 2,
            ..
        })
    ));
    let term = Text::math("x_2").alt_text("second");
    let plot = {
        let labels = array![
            Some(Text::new("")),
            Some(Text::new("hidden")),
            Some(term.clone())
        ];
        let valid = array![true, false, true];
        base.labels_at(
            (labels.slice(s![..;-1]), valid.view()),
            PointLabels::default(),
        )?
    };
    let role = plot.data(DataRole::Labels)?;
    let DataPayload::TextValues(values) = role.value() else {
        panic!("lost native text")
    };
    assert_eq!(values.get(0), Some(Some(&term)));
    assert_eq!(values.get(1), Some(None));
    assert_eq!(values.get(2), Some(Some(&Text::new(""))));
    assert_eq!(role.source_rows().unwrap().get(0), Some(17));

    let recipe = plot.get_recipe()?;
    let rebuilt = {
        use lichtung_plot_ndarray::recipe::{Bindings, RecipeFigure};
        let empty = Text::new("");
        let text = array![Some(&empty), None, Some(&term), None, Some(&term)];
        let mask = array![true, false, true];
        let ids = array![29, 17, 4];
        let registry = Bindings::new()
            .bind("data", xy.view())?
            .bind("source_rows", ids.view())?
            .bind("labels_at", (text.slice(s![..;-2]), mask.view()))?;
        let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&registry)? else {
            panic!("expected scatter");
        };
        rebuilt
    };
    let labels = rebuilt.data(DataRole::Labels)?;
    let DataPayload::TextValues(values) = labels.value() else {
        panic!("rebuilt labels lost their native trees");
    };
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some(&term), None, Some(&Text::new(""))]
    );
    assert_eq!(labels.source_rows().unwrap().get(0), Some(29));
    Ok(())
}

#[test]
fn layer_label_index_uses_its_own_sparse_array_projection() -> Result<(), AdapterError> {
    use lichtung_plot_ndarray::{
        binding::{ArraySource, ColumnProjection},
        elements::{ElementQuery, LayerSlot, PointLabels, PointLayerAdapter},
        Line,
    };
    let x = array![0., 1.];
    let labels = array![[Some("A")], [None]];
    let columns: [(usize, &dyn ArraySource); 1] = [(4, &labels.slice(s![..;-1, ..]))];
    let source = ColumnProjection::new((2, 5), &columns)?.with_identities(&[(4, "eq")])?;
    let layer = PointLayerAdapter::from_data(source, x.view(), x.view())?
        .labels_at(4, PointLabels::default())?;
    let line = array![0., 1., 2.];
    let plot = Line::new(line.view(), line.view())?.point_layer(layer);
    let target = plot.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))?;
    let labels = plot.read_element(&target)?.category(DataRole::Labels)?;
    assert_eq!(labels.original_name(), "eq");
    assert_eq!(labels.iter().collect::<Vec<_>>(), [None, Some("A")]);
    Ok(())
}
