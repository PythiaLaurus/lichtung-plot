use lichtung_plot_polars::{
    data::DataRole, scales::SizeScale, AdapterError, Scatter, Text, TextSyntax,
};
use polars_core::prelude::{Column, DataFrame, IdxCa};

#[test]
fn borrowed_label_survives_reordered_subset_lookup() -> Result<(), AdapterError> {
    let frame = DataFrame::new_infer_height(vec![
        Column::new("time".into(), [0., 1., 2.]),
        Column::new("speed".into(), [2., 3., 4.]),
        Column::new("mass".into(), [None, Some(8.), Some(9.)]),
    ])
    .unwrap()
    .take(&IdxCa::from_vec("rows".into(), vec![2, 0]))
    .unwrap();
    let label = Text::from_markup("Speed<br>m/s", TextSyntax::Html)?;
    let plot = Scatter::from_data(&frame, "time", "speed")?
        .y_label(label.clone())
        .point_size("mass", SizeScale::default())?;
    assert_eq!(plot.get_y_label(), Some(&label));
    let sizes = plot.data(DataRole::PointSize)?.numeric()?;
    assert_eq!(sizes.iter().collect::<Vec<_>>(), [Some(9.), None]);
    Ok(())
}

#[test]
fn selected_labels_keep_original_field_and_report_failures_before_rebinding(
) -> Result<(), AdapterError> {
    use lichtung_plot_polars::{data::BindingSelector, elements::PointLabels};
    let frame = DataFrame::new_infer_height(vec![
        Column::new("x".into(), [1., 2.]),
        Column::new("y".into(), [2., 3.]),
        Column::new("eq".into(), [Some("x_2"), None]),
    ])
    .unwrap();
    let plot = Scatter::from_data(&frame, "x", "y")?;
    let options = PointLabels::default().syntax(TextSyntax::Math);
    assert!(matches!(
        plot.clone().labels_at("absent", options.clone()),
        Err(AdapterError::Lookup {
            role: "labels_at",
            ..
        })
    ));
    let short = Column::new("short".into(), ["x"]);
    assert!(matches!(plot.clone().labels_at(&short, options.clone()),
        Err(AdapterError::Length {name, expected: 2, actual: 1, ..}) if name == "short"));
    let plot = plot.labels_at("eq", options)?;
    let role = plot.data(DataRole::Labels)?;
    assert_eq!(
        role.info().selector(),
        Some(&BindingSelector::Key("eq".into()))
    );
    assert_eq!(
        role.category()?.iter().collect::<Vec<_>>(),
        [Some("x_2"), None]
    );

    let replacement = DataFrame::new_infer_height(vec![
        Column::new("eq".into(), [None, Some("y_3")]),
        Column::new("x".into(), [4., 5.]),
        Column::new("y".into(), [2., 1.]),
    ])
    .unwrap();
    let recipe = plot.get_recipe()?;
    let lichtung_plot_polars::recipe::RecipeFigure::Scatter(rebuilt) =
        recipe.build_with([("data", &replacement)])?
    else {
        panic!("expected scatter");
    };
    let labels = rebuilt.data(DataRole::Labels)?;
    assert_eq!(labels.info().selector(), role.info().selector());
    assert_eq!(
        labels.category()?.iter().collect::<Vec<_>>(),
        [None, Some("y_3")]
    );
    Ok(())
}

#[test]
fn point_layer_borrows_a_series_only_until_capture() -> Result<(), AdapterError> {
    use lichtung_plot_polars::{
        elements::{ElementQuery, LayerSlot, PointLabels, PointLayerAdapter},
        Line,
    };
    let x = Column::new("x".into(), [1., 2.]);
    let layer = {
        let labels = Column::new("local".into(), [Some(""), None]);
        PointLayerAdapter::new(&x, &x)?
            .labels_at(labels.as_materialized_series(), PointLabels::default())?
    };
    let plot = Line::new(&x, &x)?.point_layer(layer);
    let target = plot.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))?;
    let labels = plot.read_element(&target)?.category(DataRole::Labels)?;
    assert_eq!(labels.name(), "local");
    assert_eq!(labels.iter().collect::<Vec<_>>(), [Some(""), None]);
    Ok(())
}
