use lichtung_plot::{
    data::{DataPayload, MemberAddress, SourceRows},
    elements::ElementQuery,
    layout::{FacetSpec, PanelPath},
    plots::{HistogramComposite, HistogramInput, HistogramKde},
    stats::{BinField, HistogramBins, HistogramStat, ScientificResult},
    Canvas, CategoryValues, NumericValues, Plot,
};

#[test]
fn histogram_curve_uses_the_population_but_each_rug_uses_one_observation() {
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "measurement",
        [0., 0.5, 3.],
    )))
    .source_rows(SourceRows::new([80, 40, 91]).unwrap())
    .bins(HistogramBins::Count(2))
    .stat(HistogramStat::Density)
    .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal));
    let result = plot.stat_result().unwrap();
    let members = |domain: usize, slot: usize| {
        let info = &result.domains()[domain];
        let originals = result.members_in(info.reference(), slot).unwrap().unwrap();
        originals.entries()[0]
            .members()
            .unwrap()
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(members(1, 1), [Some(80), Some(40), Some(91)]);
    assert_eq!(members(2, 1), [Some(40)]);
}

#[test]
fn mounted_facet_result_uses_its_installed_owner_and_original_rows() {
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "value",
        [1., 11., 2., 12.],
    )))
    .bins(HistogramBins::Count(1))
    .source_rows(SourceRows::new([10, 20, 30, 40]).unwrap())
    .facet(FacetSpec::column(
        CategoryValues::new("panel", ["a", "b", "a", "b"]).unwrap(),
    ));
    let host = Canvas::grid(1, 2).unwrap().panel(0, 1, &plot).unwrap();
    let mounted = host.render_with_results().unwrap();
    assert_eq!(mounted.results().len(), 2);
    let entry = &mounted.results()[1];
    let path = PanelPath::from((0, 1)).facet("b");
    assert_eq!(entry.panel(), &path);
    assert_eq!(
        entry.layers()[0],
        host.element_ref(ElementQuery::root().panel(path)).unwrap()
    );
    let ScientificResult::Histogram(mounted_result) = entry.value() else {
        panic!("mounted histogram")
    };
    let members = mounted_result.bins().get_members(BinField::Count).unwrap()[0]
        .as_ref()
        .unwrap()
        .entries()[0]
        .members()
        .unwrap();
    assert_eq!(
        members
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(20), Some(40)]
    );
}

#[test]
fn prediction_members_exclude_missing_responses_without_renumbering_rows(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::stats::FitField;
    let result = Plot::regression(
        NumericValues::new("x", [0., 1., 2., 3., 4.]),
        NumericValues::nullable("y", [Some(1.), None, Some(5.), Some(f64::NAN), Some(10.)]),
    )
    .source_rows(SourceRows::new([90, 20, 13, 40, 51])?)
    .stat_result()?;
    let members = result.stat_fields().get_members(FitField::Fitted)?;
    let prediction = members[0].as_ref().unwrap();
    let ids = prediction.entries()[0]
        .members()
        .unwrap()
        .iter()
        .map(lichtung_plot::data::SourceMember::row_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [Some(90), Some(13), Some(51)]);
    Ok(())
}

#[test]
fn a_small_stack_contribution_survives_rounded_cumulative_endpoints() -> lichtung_plot::Result<()> {
    use lichtung_plot::stats::SummaryField;
    let result = Plot::stacked_bar(
        CategoryValues::new("category", ["A", "A", "A"])?,
        NumericValues::new("contribution", [1e16, 0.5, 0.5]),
        CategoryValues::new("series", ["base", "small", "small"])?,
    )
    .stat_result()?;
    let DataPayload::Numeric(values) = result.values(SummaryField::Estimate)? else {
        panic!("expected numeric contributions")
    };
    // Subtracting the rounded endpoints of the second segment would give zero.
    assert_eq!(values.get(1), Some(Some(1.)));
    Ok(())
}

#[test]
fn waterfall_start_excludes_the_current_delta_and_end_includes_it() -> lichtung_plot::Result<()> {
    use lichtung_plot::stats::WaterfallField;
    let result = Plot::waterfall(
        CategoryValues::new("category", ["A", "B", "C"])?,
        NumericValues::new("delta", [2., -1., 4.]),
        10.,
    )
    .source_rows(SourceRows::new([83, 17, 44])?)
    .stat_result()?;
    let ids = |field: WaterfallField| -> lichtung_plot::Result<Vec<_>> {
        let relation = result.get_members(field)?[2].as_ref().unwrap();
        Ok(relation.entries()[0]
            .members()
            .unwrap()
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect())
    };
    assert_eq!(ids(WaterfallField::Start)?, [Some(83), Some(17)]);
    assert_eq!(ids(WaterfallField::End)?, [Some(83), Some(17), Some(44)]);
    Ok(())
}

#[test]
fn outlier_in_the_second_sample_set_keeps_its_local_slot_and_explicit_id() {
    let plot = Plot::boxplot_sample_sets([
        ("control", NumericValues::new("sample", [4., 6.])),
        (
            "treated",
            NumericValues::new("sample", [0., 1., 2., 3., 20.]),
        ),
    ])
    .unwrap()
    .source_rows(SourceRows::new([10, 11, 40, 41, 42, 43, 87]).unwrap());
    let roles = plot.data_roles().unwrap();
    let treated = roles
        .iter()
        .find(|v| {
            v.reference().group_key() == Some(&lichtung_plot::data::GroupKey::single("treated"))
        })
        .unwrap();
    let result = plot.stat_result().unwrap();
    let outliers = result.get_outliers().unwrap();
    let originals = outliers.members(0).unwrap().unwrap();
    let sample = &originals.entries()[0];
    assert_eq!(Some(sample.source().reference()), treated.source());
    let [point] = sample.members().unwrap() else {
        panic!("one original observation")
    };
    assert_eq!(point.address(), &MemberAddress::Slot(4));
    assert_eq!(point.row_id(), Some(87));
}
