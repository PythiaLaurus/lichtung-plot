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
fn density_groups_and_probability_pairs_use_actual_member_slots() {
    use lichtung_plot::{data::GroupKey, stats::FitField};
    let plot = Plot::density(NumericValues::new("reading", [1., 10., 2., 12.]))
        .group(CategoryValues::new("arm", ["a", "b", "a", "b"]).unwrap())
        .source_rows(SourceRows::new([12, 8, 14, 10]).unwrap());
    assert!(plot.stat_result().is_err());
    let key = GroupKey::single("a");
    let selected = plot.stat_result_group(&PanelPath::root(), &key).unwrap();
    assert!(selected.fields().values(FitField::X).is_err());
    assert_eq!(
        selected.members(0).unwrap().unwrap().entries()[0]
            .members()
            .unwrap()
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(12), Some(14)]
    );

    let qq = Plot::qq(NumericValues::new("reading", [5., 1., 5., 3.]))
        .source_rows(SourceRows::new([90, 4, 20, 6]).unwrap());
    let result = qq.stat_result().unwrap();
    assert_eq!(
        result.observed(),
        &NumericValues::new("reading", [1., 3., 5., 5.])
    );
    assert_eq!(
        result.plotting_positions(),
        &NumericValues::new("plotting_position", [0.125, 0.375, 0.625, 0.875])
    );
    assert_eq!(
        result.members(2).unwrap().unwrap().entries()[0]
            .members()
            .unwrap()[0]
            .row_id(),
        Some(90)
    );
    assert_eq!(
        result.members(3).unwrap().unwrap().entries()[0]
            .members()
            .unwrap()[0]
            .row_id(),
        Some(20)
    );
}

#[test]
fn fit_result_retains_actual_prediction_fields_and_filtered_original_rows() {
    use lichtung_plot::stats::FitField;
    let plot = Plot::regression(
        NumericValues::new("x", [0., 1., 2., 3., 4.]),
        NumericValues::nullable("y", [Some(1.), None, Some(5.), Some(f64::NAN), Some(10.)]),
    )
    .source_rows(SourceRows::new([10, 20, 30, 40, 50]).unwrap());
    let result = plot.stat_result().unwrap();
    let group = &result.groups()[0];
    assert_eq!(
        group.observations().used().iter().collect::<Vec<_>>(),
        [Some(true), Some(false), Some(true), Some(false), Some(true)]
    );
    assert_eq!(group.observations().original_slots(), &[0, 1, 2, 3, 4]);
    assert_eq!(group.observations().fitted().get(1), Some(None));
    assert_eq!(
        result.domains()[0].source_rows().unwrap().as_slice(),
        &[10, 20, 30, 40, 50]
    );
    assert_eq!(result.domains()[1].shape(), &[40]);
    let DataPayload::Numeric(predicted) = result.stat_fields().values(FitField::Fitted).unwrap()
    else {
        panic!("actual prediction")
    };
    assert_eq!(predicted, group.predictions().fitted());
}

#[test]
fn bar_result_keeps_scientific_sum_and_waterfall_prefixes_share_original_members() {
    use lichtung_plot::stats::{SummaryField as F, WaterfallField as W};
    let stacked = Plot::stacked_bar(
        CategoryValues::new("category", ["A", "A", "A"]).unwrap(),
        NumericValues::new("contribution", [1e16, 0.5, 0.5]),
        CategoryValues::new("series", ["base", "small", "small"]).unwrap(),
    );
    let summary = stacked.stat_result().unwrap();
    let DataPayload::Numeric(values) = summary.values(F::Estimate).unwrap() else {
        panic!("actual sums")
    };
    assert_eq!(values, &NumericValues::new("estimate", [1e16, 1.]));
    let waterfall = Plot::waterfall(
        CategoryValues::new("category", ["A", "B", "C"]).unwrap(),
        NumericValues::new("delta", [2., -1., 4.]),
        10.,
    )
    .source_rows(SourceRows::new([50, 60, 70]).unwrap());
    let result = waterfall.stat_result().unwrap();
    assert_eq!(result.domains().len(), 3);
    let starts = result.get_members(W::Start).unwrap();
    let ends = result.get_members(W::End).unwrap();
    assert!(starts[0].as_ref().unwrap().entries().is_empty());
    let members = |rel: &Option<lichtung_plot::data::SourceMembers>| {
        rel.as_ref().unwrap().entries()[0]
            .members()
            .unwrap()
            .as_ptr()
    };
    assert_eq!(members(&starts[2]), members(&ends[2]));
    assert_eq!(
        starts[2].as_ref().unwrap().entries()[0]
            .members()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        ends[2].as_ref().unwrap().entries()[0]
            .members()
            .unwrap()
            .len(),
        3
    );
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
