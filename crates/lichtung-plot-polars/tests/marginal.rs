use lichtung_plot_polars::{
    data::PanelData,
    layout::{MarginalRegion, PanelPath},
    AdapterError, Marginal, Plot,
};
use polars_core::prelude::*;

#[test]
fn right_rebinds_exact_ids_after_filtering_missing_x() -> Result<(), AdapterError> {
    let data = DataFrame::new_infer_height(vec![
        Series::new("x".into(), [Some(1.), None, Some(3.)]).into_column(),
        Series::new("y".into(), [4., 5., 6.]).into_column(),
        Series::new("id".into(), [8u64, 2, usize::MAX as u64]).into_column(),
    ])
    .unwrap();
    let plot = Marginal::from_data(&data, "x", "y")?
        .right(|s: &PanelData| Ok(Plot::scatter(s.value()?, s.value()?)))?
        .source_rows("id")?;
    let right = plot.get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?;
    assert_eq!(
        right
            .data(lichtung_plot_polars::data::DataRole::Y)?
            .source_rows()
            .unwrap()
            .as_slice(),
        &[8, usize::MAX]
    );
    Ok(())
}
