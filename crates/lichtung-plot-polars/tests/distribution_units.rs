use lichtung_plot_polars::{
    binding::with_unit,
    data::{DataRole, RawKey},
    plots::{HistogramComposite, HistogramKde},
    stats::{BinField, HistogramBins, HistogramStat},
    units::{Equivalency, Unit},
    Histogram,
};
use polars_core::prelude::df;

#[test]
fn measured_sample_columns_retain_keys_and_estimator_units(
) -> Result<(), Box<dyn std::error::Error>> {
    let frame = df!("period" => [10., 11., 12., 13.])?;
    let seconds = with_unit("period", "s")?;
    let hist = Histogram::from_data(&frame, seconds)?
        .bins(HistogramBins::Count(3))
        .stat(HistogramStat::Density)
        .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let result = hist.stat_result()?;
    assert_eq!(result.kde_bandwidth_unit(), Some(&Unit::parse("s")?));
    assert_eq!(
        hist.data(DataRole::Samples)?.numeric()?.field_key(),
        Some(&RawKey::from("period"))
    );
    let count = result
        .bins()
        .fields()
        .iter()
        .find(|f| f.field() == BinField::Count.into())
        .unwrap();
    assert_eq!(count.get_unit(), Some(&Unit::parse("count")?));
    Ok(())
}

#[test]
fn supplied_bins_and_rug_use_their_own_measured_columns() -> Result<(), Box<dyn std::error::Error>>
{
    let bins = df!("lo" => [1., 2.], "hi" => [2000., 4000.], "density" => [0.25, 0.375])?;
    let rug = df!("period" => [2000.], "base" => [0.], "top" => [0.3])?;
    let plot = Histogram::geometry_from_data(
        &bins,
        with_unit("lo", "s")?,
        with_unit("hi", "ms")?,
        with_unit("density", "1/s")?,
        HistogramStat::Density,
    )?
    .rug_from_data(
        &rug,
        with_unit("period", "ms")?,
        "base",
        with_unit("top", "1/s")?,
    )?
    .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let result = plot.stat_result()?;
    assert_eq!(
        result.geometry().get_bins().bin_lower().field_key(),
        Some(&RawKey::from("hi"))
    );
    assert_eq!(
        result.geometry().get_bins().bin_height().get(0),
        Some(Some(3.))
    );
    assert!(result.kde_bandwidth_unit().is_none());
    let segment = result.geometry().get_rug().unwrap();
    assert_eq!(segment.rug_x().get(0), Some(Some(0.5)));
    assert!(segment
        .rug_top()
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/Hz")?));
    assert!((segment.rug_top().get(0).flatten().unwrap() - 1.2).abs() < 1e-12);
    Ok(())
}
