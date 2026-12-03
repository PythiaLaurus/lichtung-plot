use lichtung_plot::{
    data::{DataPayload, MemberAddress, SourceRows},
    elements::ElementQuery,
    layout::{FacetCell, FacetSpec, PanelPath},
    plots::{HistogramComposite, HistogramInput, HistogramKde},
    stats::{BinField, HistogramBins, HistogramStat, ScientificResult},
    text::{FontFamily, FontStack},
    Canvas, CategoryValues, NumericValues, Plot, Theme,
};

#[test]
fn histogram_results_own_actual_bins_and_independent_supplied_domains() {
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "measurement",
        [0., 0.5, 3.],
    )))
    .source_rows(SourceRows::new([80, 40, 91]).unwrap())
    .bins(HistogramBins::Count(3))
    .stat(HistogramStat::Density)
    .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal));
    let no_fonts = plot.clone().theme(
        Theme::publication()
            .customize()
            .font_stack(
                FontStack::new([FontFamily::named("No Such Scientific Result Font").unwrap()])
                    .unwrap(),
            )
            .unwrap()
            .build()
            .unwrap(),
    );
    let standalone = no_fonts.stat_result().unwrap();
    assert!(no_fonts.render().is_err());
    assert_eq!(standalone.domains().len(), 3);
    let DataPayload::Integer(counts) = standalone.bins().values(BinField::Count).unwrap() else {
        panic!("exact counts")
    };
    let expected = [2usize, 0, 1].map(lichtung_plot::data::ExactInteger::from);
    assert_eq!(
        counts.iter().collect::<Vec<_>>(),
        expected.iter().map(Some).collect::<Vec<_>>()
    );
    let members = standalone.bins().get_members(BinField::Count).unwrap();
    assert_eq!(
        members[0].as_ref().unwrap().entries()[0]
            .members()
            .unwrap()
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(80), Some(40)]
    );
    assert!(members[1].as_ref().unwrap().entries().is_empty());
    assert_eq!(
        standalone
            .bins()
            .get_members(BinField::Lower)
            .unwrap()
            .as_ptr(),
        members.as_ptr(),
    );
    let curve = standalone
        .members_in(standalone.domains()[1].reference(), 0)
        .unwrap()
        .unwrap();
    assert_eq!(curve.entries()[0].members().unwrap().len(), 3);
    let rug = standalone
        .members_in(standalone.domains()[2].reference(), 1)
        .unwrap()
        .unwrap();
    assert_eq!(
        rug.entries()[0].members().unwrap()[0].address(),
        &MemberAddress::Slot(1)
    );
    let rendered = plot.render_with_results().unwrap();
    let [entry] = rendered.results() else {
        panic!("one histogram occurrence")
    };
    assert_eq!(
        entry.layers()[0],
        plot.element_ref(ElementQuery::root()).unwrap()
    );
    let ScientificResult::Histogram(result) = entry.value() else {
        panic!("histogram result")
    };
    assert_eq!(
        result.geometry().get_bins(),
        standalone.geometry().get_bins()
    );
    assert_eq!(result.kde_bandwidth(), standalone.kde_bandwidth());
    assert!(result
        .members_in(standalone.domains()[0].reference(), 0)
        .is_err());
    let supplied = Plot::histogram(HistogramInput::geometry(result.geometry().clone()))
        .stat_result()
        .unwrap();
    assert_eq!(supplied.geometry().get_bins(), result.geometry().get_bins());
    assert!(supplied.denominator().is_none());
    assert!(supplied.kde_bandwidth().is_none());
    assert!(supplied.bins().values(BinField::Count).is_err());
    assert!(!supplied.bins().get_members(BinField::Density).unwrap()[0]
        .as_ref()
        .unwrap()
        .entries()
        .is_empty());
    assert!(supplied.members(0).is_err());
}

#[test]
fn same_request_results_use_actual_canvas_and_facet_owners() {
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "value",
        [1., 11., 2., 12.],
    )))
    .bins(HistogramBins::Count(1))
    .source_rows(SourceRows::new([10, 20, 30, 40]).unwrap());
    let canvas = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 1, plot.clone())
        .unwrap();
    let composed = canvas.render_with_results().unwrap();
    let [entry] = composed.results() else {
        panic!("one canvas occurrence")
    };
    assert_eq!(entry.panel(), &PanelPath::root().panel(0, 1));
    assert_eq!(
        entry.layers()[0],
        canvas
            .element_ref(ElementQuery::root().panel(entry.panel().clone()))
            .unwrap()
    );
    let plot = plot.facet(FacetSpec::column(
        CategoryValues::new("panel", ["a", "b", "a", "b"]).unwrap(),
    ));
    let b = PanelPath::root().facet(FacetCell::single("b"));
    let standalone = plot.stat_result_in(&b).unwrap();
    assert_eq!(
        standalone.bins().get_members(BinField::Count).unwrap()[0]
            .as_ref()
            .unwrap()
            .entries()[0]
            .members()
            .unwrap()[1]
            .row_id(),
        Some(40)
    );
    let rendered = plot.render_with_results().unwrap();
    assert_eq!(rendered.results().len(), 2);
    assert_eq!(rendered.results()[1].panel(), &b);
    let ScientificResult::Histogram(result) = rendered.results()[1].value() else {
        panic!("histogram result")
    };
    assert_eq!(
        result.bins().get_members(BinField::Count).unwrap()[0]
            .as_ref()
            .unwrap()
            .entries()[0]
            .members()
            .unwrap()[1]
            .row_id(),
        Some(40)
    );
}

#[test]
fn density_groups_and_probability_pairs_use_actual_member_slots() {
    use lichtung_plot::{
        data::GroupKey,
        stats::{DensityField, FitField},
    };
    let plot = Plot::density(NumericValues::new("reading", [1., 10., 2., 12.]))
        .group(CategoryValues::new("arm", ["a", "b", "a", "b"]).unwrap())
        .source_rows(SourceRows::new([12, 8, 14, 10]).unwrap());
    assert!(plot.stat_result().is_err());
    let run = plot.render_with_results().unwrap();
    assert_eq!(run.results().len(), 2);
    let first = &run.results()[0];
    let key = GroupKey::single("a");
    assert_eq!(first.group(), Some(&key));
    let ScientificResult::Density(result) = first.value() else {
        panic!("density result")
    };
    let selected = plot.stat_result_group(&PanelPath::root(), &key).unwrap();
    assert_eq!(result.support(), selected.support());
    let DataPayload::Numeric(y) = result.fields().values(DensityField::Density).unwrap() else {
        panic!("density field")
    };
    let DataPayload::Numeric(selected_y) = selected.fields().values(DensityField::Density).unwrap()
    else {
        panic!("density field")
    };
    assert_eq!(y, selected_y);
    assert!(result.fields().values(FitField::X).is_err());
    assert_eq!(
        result.members(0).unwrap().unwrap().entries()[0]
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
    let run = plot.render_with_results().unwrap();
    let ScientificResult::Fit(same) = run.results()[0].value() else {
        panic!("actual fit")
    };
    assert_eq!(same.groups()[0].predictions().fitted(), predicted);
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
fn box_and_violin_results_retain_fences_actual_densities_and_members() {
    let categories =
        CategoryValues::new("group", ["A", "A", "A", "A", "A", "B", "B", "B"]).unwrap();
    let samples = NumericValues::new("sample", [0., 1., 2., 3., 20., 4., 6., 8.]);
    let boxplot = Plot::boxplot(categories.clone(), samples.clone());
    let summary = boxplot.stat_result().unwrap();
    assert_eq!(summary.q1().get(0), Some(Some(1.)));
    assert_eq!(summary.high().get(0), Some(Some(3.)));
    assert_eq!(summary.get_fences().unwrap().upper().get(0), Some(Some(6.)));
    let outliers = summary.get_outliers().unwrap();
    assert_eq!(outliers.values().get(0), Some(Some(20.)));
    assert_eq!(outliers.values().len(), 1);
    let violin = Plot::violin(categories, samples);
    let result = violin.stat_result().unwrap();
    assert!(result.density().get(0).unwrap().unwrap() > 0.);
    assert_eq!(result.normalized_width().get(0), Some(Some(0.)));
    let counts = result.get_counts().unwrap();
    assert_eq!(counts.counts().len(), 2);
    let curve = &result.domains()[0];
    assert_eq!(curve.shape(), &[128]);
    let first = result.members_in(curve.reference(), 0).unwrap().unwrap();
    let last = result.members_in(curve.reference(), 63).unwrap().unwrap();
    assert_eq!(
        first.entries()[0].members().unwrap().as_ptr(),
        last.entries()[0].members().unwrap().as_ptr()
    );
    let ordinary = violin.render().unwrap();
    let run = violin.render_with_results().unwrap();
    let lichtung_plot::stats::ScientificResult::Profiles(actual) = run.results()[0].value() else {
        panic!("actual density profiles")
    };
    assert_eq!(actual.density(), result.density());
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("ordinary.svg");
    let b = dir.path().join("results.svg");
    ordinary.svg(&a).unwrap();
    run.output().svg(&b).unwrap();
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
}

#[test]
fn marginal_and_matrix_results_use_actual_regional_density_domains() {
    use lichtung_plot::{layout::MarginalRegion, stats::DensityField};
    let x = NumericValues::new("x", [0., 1., 3., 10., 12.]);
    let y = NumericValues::new("y", [3., 8., 9., 2., 4.]);
    let groups = CategoryValues::new("arm", ["a", "a", "a", "b", "b"]).unwrap();
    let marginal = Plot::marginal(x.clone(), y.clone()).group(groups.clone());
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let run = marginal.render_with_results().unwrap();
    assert_eq!(run.results().len(), 4);
    for entry in run.results() {
        assert!(entry.panel() == &top || entry.panel() == &right);
        let ScientificResult::Density(result) = entry.value() else {
            panic!("actual regional density")
        };
        let prepared = marginal
            .stat_result_group(entry.panel(), entry.group().unwrap())
            .unwrap();
        let DataPayload::Numeric(density) = result.fields().values(DensityField::Density).unwrap()
        else {
            panic!("density")
        };
        assert!(density.get(0).unwrap().unwrap() > 0.);
        assert_eq!(result.get_display_density().unwrap().get(0), Some(Some(0.)));
        assert_eq!(result.display_divisor(), prepared.display_divisor());
        assert!(result.group_weight().is_none());
    }

    let matrix = Plot::matrix(vec![x, y]).group(groups);
    let run = matrix.render_with_results().unwrap();
    assert_eq!(run.results().len(), 4);
    for entry in run.results() {
        assert!(
            entry.panel() == &PanelPath::root().matrix("x", "x")
                || entry.panel() == &PanelPath::root().matrix("y", "y")
        );
        let ScientificResult::Density(result) = entry.value() else {
            panic!("actual diagonal density")
        };
        let weight = result.group_weight().unwrap();
        let DataPayload::Numeric(density) = result.fields().values(DensityField::Density).unwrap()
        else {
            panic!("density")
        };
        assert!([0.6_f64.to_bits(), 0.4_f64.to_bits()].contains(&weight.to_bits()));
        for (raw, shown) in density
            .iter()
            .zip(result.get_display_density().unwrap().iter())
        {
            assert_eq!((raw.unwrap() * weight).to_bits(), shown.unwrap().to_bits());
        }
        assert_eq!(result.members(0).unwrap().unwrap().entries().len(), 1);
    }
}
