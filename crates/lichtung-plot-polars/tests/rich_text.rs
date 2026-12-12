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
