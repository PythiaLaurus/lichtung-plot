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
