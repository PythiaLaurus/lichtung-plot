use lichtung_plot::{
    data::SourceRows, elements::ElementRole, plots::RawOverlay, CategoryValues, NumericValues,
    Plot, Result,
};

#[test]
fn jitter_follows_original_ids_after_filtering_and_reordering() -> Result<()> {
    let offsets = |values: &[f64], ids: &[usize]| -> Result<_> {
        let frame = Plot::boxplot(
            CategoryValues::new("category", vec!["a"; values.len()])?,
            NumericValues::new("value", values.iter().copied()),
        )
        .source_rows(SourceRows::new(ids.iter().copied())?)
        .raw_overlay(RawOverlay::Jittered)
        .render_for_picking()?;
        let mut points = frame
            .elements()
            .iter()
            .filter(|mark| mark.role() == ElementRole::RawPoint)
            .map(|mark| {
                let id = mark.source_rows().unwrap().get(0).unwrap();
                let rect = mark.ink_bounds().unwrap();
                (id, rect.left() + rect.width() / 2.)
            })
            .collect::<Vec<_>>();
        points.sort_by_key(|p| p.0);
        Ok(points)
    };
    let mut first = offsets(&[1., 1.5, 2., 3.], &[5, 10, 1, 9])?;
    first.retain(|(id, _)| *id != 10);
    assert!((first[0].1 - first[1].1).abs() > 0.);
    assert_eq!(first, offsets(&[3., 1., 2.], &[9, 5, 1])?);
    Ok(())
}
