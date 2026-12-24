#![allow(clippy::float_cmp)]

use super::*;
use crate::{data::GroupDimension, stats::SampleRows};

#[test]
fn bootstrap_recomputes_selected_statistic_in_both_sampling_paths() -> Result<(), Error> {
    let values = [0., 0., 0., 0., 100.];
    let mean = percentile_bootstrap(&values, None, 0.9, 200, 7, &Summary::Mean, None)?;
    let sum = percentile_bootstrap(&values, None, 0.9, 200, 7, &Summary::Sum, None)?;
    assert!((sum.0 - 5. * mean.0).abs() < 1e-9);
    assert!((sum.1 - 5. * mean.1).abs() < 1e-9);
    let median = percentile_bootstrap(&values, None, 0.9, 200, 7, &Summary::Median, None)?;
    let quantile = percentile_bootstrap(&values, None, 0.9, 200, 7, &Summary::Quantile(0.5), None)?;
    assert_eq!(median, quantile);
    assert_ne!(median, mean);

    let units: &[&[u8]] = &[b"a", b"b", b"c", b"d", b"e"];
    let unit_mean = percentile_bootstrap(&values, Some(units), 0.9, 200, 7, &Summary::Mean, None)?;
    let unit_sum = percentile_bootstrap(&values, Some(units), 0.9, 200, 7, &Summary::Sum, None)?;
    assert!((unit_sum.0 - 5. * unit_mean.0).abs() < 1e-9);
    assert!((unit_sum.1 - 5. * unit_mean.1).abs() < 1e-9);
    let unit_median =
        percentile_bootstrap(&values, Some(units), 0.9, 200, 7, &Summary::Median, None)?;
    assert_ne!(unit_median, unit_mean);

    // Sampling the larger unit twice can produce more rows than the input.
    let unequal: &[&[u8]] = &[b"a", b"a", b"a", b"a", b"b"];
    assert_eq!(
        percentile_bootstrap(&[1.; 5], Some(unequal), 0.9, 200, 7, &Summary::Sum, None)?,
        (2., 8.)
    );
    Ok(())
}

#[test]
fn resampled_observations_keep_their_actual_slots_units_and_ids() -> Result<(), Error> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let values = [90., 10., 10., 80.];
    let rows = SampleRows {
        weights: None,
        slots: vec![2, 3, 5, 7],
        ids: Some(vec![41, 7, 90, 12]),
        units: Some(vec!["b".into(), "a".into(), "b".into(), "b".into()]),
    };
    let dimensions = [
        (GroupDimension::FacetRow, RawKey::from("north")),
        (GroupDimension::FacetColumn, RawKey::from("east")),
    ];
    let sample = SampleView {
        position: None,
        values: &values,
        category: Some(&RawKey::from("a")),
        dimensions: &dimensions,
        series: None,
        estimate: None,
        unit: None,
        rows: &rows,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let events = Arc::clone(&calls);
    let statistic = Summary::function(move |g| {
        events.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            g.dimension(GroupDimension::FacetRow),
            Some(&RawKey::from("north"))
        );
        assert_eq!(
            g.dimension(GroupDimension::FacetColumn),
            Some(&RawKey::from("east"))
        );
        assert_eq!(g.dimension(GroupDimension::Group), None);
        let ids = g.row_ids().unwrap();
        let units = g.sampling_units().unwrap();
        for (i, &slot) in g.slots().iter().enumerate() {
            let (value, id, unit) = match slot {
                2 => (90., 41, "b"),
                3 => (10., 7, "a"),
                5 => (10., 90, "b"),
                7 => (80., 12, "b"),
                _ => panic!("unknown slot"),
            };
            assert_eq!(g.values()[i], value);
            assert_eq!(ids[i], id);
            assert_eq!(units[i], RawKey::from(unit));
        }
        Ok(g.values().len() as f64)
    });
    let units: &[&[u8]] = &[b"b", b"a", b"b", b"b"];
    assert_eq!(
        percentile_bootstrap(
            &values,
            Some(units),
            0.90,
            200,
            42,
            &statistic,
            Some(&sample)
        )?,
        (2., 6.)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 200);
    Ok(())
}
