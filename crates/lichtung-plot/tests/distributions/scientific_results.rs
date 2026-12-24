use lichtung_plot::{
    data::{DataPayload, MemberAddress, SourceRows},
    elements::ElementQuery,
    layout::{FacetCell, FacetSpec, PanelPath},
    plots::{HistogramComposite, HistogramInput, HistogramKde},
    recipe::{Recipe, RecipeFigure},
    stats::{
        Bandwidth, BinField, DensityField, DistributionMass, DistributionNormalization,
        DistributionScope, HistogramBins, HistogramStat, Kernel, ScientificResult,
    },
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

    // The singleton contributes mass but cannot fit an automatic bandwidth.
    let pooled = Plot::density(NumericValues::new("reading", [1., 10., 2.]))
        .group(CategoryValues::new("arm", ["a", "b", "a"]).unwrap())
        .normalization(DistributionNormalization::Pooled);
    let a = pooled.stat_result_group(&PanelPath::root(), &key).unwrap();
    assert_eq!(a.bandwidth(), selected.bandwidth());
    assert_eq!(
        a.denominator(),
        Some(&DistributionMass::Count(3usize.into()))
    );
    assert!(pooled
        .grid_scope(DistributionScope::Plot)
        .stat_result_group(&PanelPath::root(), &key)
        .is_err());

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

// The fit is local even when coordinates and denominator are shared.
fn verify_facet_widths(
    plot: &Plot<lichtung_plot::kind::Density>,
    first: &lichtung_plot::plots::DensityResult,
    second: &lichtung_plot::plots::DensityResult,
) -> lichtung_plot::Result<()> {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    let shared = plot
        .clone()
        .bandwidth(Bandwidth::factor_function(move |group| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(group.values().len(), 2);
            Ok(1.5_f64.powf(-0.2))
        }))
        .grid_scope(DistributionScope::Plot)
        .normalization(DistributionNormalization::Pooled)
        .cumulative(true);
    let extent = (
        first.support().0.min(second.support().0),
        first.support().1.max(second.support().1),
    );
    for settings in [plot, &shared] {
        let pooled = settings.get_normalization() == &DistributionNormalization::Pooled;
        let rendered = settings.render_with_results()?;
        assert_eq!(rendered.results().len(), 2);
        for (entry, expected) in rendered.results().iter().zip([first, second]) {
            let ScientificResult::Density(result) = entry.value() else {
                panic!("density result")
            };
            assert_eq!(result.kernel(), &Kernel::Epanechnikov);
            assert_eq!(result.bandwidth(), expected.bandwidth());
            if pooled {
                assert_eq!(result.support(), extent);
                let total = DistributionMass::Count(4usize.into());
                assert_eq!(result.denominator(), Some(&total));
                let cdf = result.fields().values(DensityField::Cumulative)?;
                let DataPayload::Numeric(cdf) = cdf else {
                    panic!("integral")
                };
                assert!((cdf.get(cdf.len() - 1).flatten().unwrap() - 0.5).abs() < 1e-12);
            } else {
                assert_eq!(result.support(), expected.support());
            }
        }
    }

    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn density_policy_retains_kernel_bandwidth_across_facets_recipe_and_frozen_results(
) -> lichtung_plot::Result<()> {
    let values = NumericValues::new("value", [0., 1., 10., 14.]);
    let panel = CategoryValues::new("panel", ["a", "a", "b", "b"])?;
    let recipe_plot = Plot::density(values.clone())
        .kernel(Kernel::Epanechnikov)
        .bandwidth(Bandwidth::Silverman)
        .adjust(2.);
    let plot = recipe_plot.clone().facet(FacetSpec::column(panel));
    assert_eq!(plot.get_kernel(), &Kernel::Epanechnikov);
    assert_eq!(plot.get_bandwidth(), &Bandwidth::Silverman);
    assert_eq!(plot.get_adjust().to_bits(), 2_f64.to_bits());
    let a = PanelPath::root().facet(FacetCell::single("a"));
    let b = PanelPath::root().facet(FacetCell::single("b"));
    let first = plot.stat_result_in(&a)?;
    let second = plot.stat_result_in(&b)?;
    assert_eq!(first.kernel(), &Kernel::Epanechnikov);
    assert_eq!(second.kernel(), &Kernel::Epanechnikov);
    let factor = (3.0 * 2.0 / 4.0_f64).powf(-0.2) * 2.0;
    let close = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() <= 1e-12 * expected.abs().max(1.));
    };
    close(first.bandwidth().unwrap(), factor * 0.5_f64.sqrt());
    close(second.bandwidth().unwrap(), factor * 8_f64.sqrt());
    verify_facet_widths(&plot, &first, &second)?;

    let RecipeFigure::Density(restored) = recipe_plot
        .get_recipe()?
        .build_with([("values", &values)])?
    else {
        panic!("density recipe")
    };
    assert_eq!(restored.get_kernel(), &Kernel::Epanechnikov);
    assert_eq!(restored.get_bandwidth(), &Bandwidth::Silverman);
    assert_eq!(restored.get_adjust().to_bits(), 2_f64.to_bits());
    let singleton = NumericValues::new("value", [5.]);
    let absolute = Plot::density(singleton.clone())
        .kernel(Kernel::Uniform)
        .bandwidth(Bandwidth::Absolute(2.))
        .adjust(1.5);
    let RecipeFigure::Density(restored) = absolute
        .get_recipe()?
        .build_with([("values", &singleton)])?
    else {
        panic!("density recipe")
    };
    assert_eq!(restored.get_kernel(), &Kernel::Uniform);
    assert_eq!(restored.get_bandwidth(), &Bandwidth::Absolute(2.));
    assert_eq!(restored.get_adjust().to_bits(), 1.5_f64.to_bits());
    let result = restored.stat_result()?;
    assert_eq!(result.kernel(), &Kernel::Uniform);
    assert_eq!(result.bandwidth(), Some(3.));

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("density.toml");
    let defaults = NumericValues::new("value", [0., 1., 2.]);
    Plot::density(defaults.clone()).get_recipe()?.write(&path)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(!text.contains("density_kernel"));
    assert!(!text.contains("density_bandwidth"));
    assert!(!text.contains("density_adjust"));
    let RecipeFigure::Density(restored) =
        Recipe::read(&path)?.build_with([("values", &defaults)])?
    else {
        panic!("density recipe")
    };
    assert_eq!(restored.get_kernel(), &Kernel::Gaussian);
    assert_eq!(restored.get_bandwidth(), &Bandwidth::Scott);
    assert_eq!(restored.get_adjust().to_bits(), 1_f64.to_bits());
    Ok(())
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
    let group_count = counts.groups().len();
    assert_eq!(group_count, 2);
    assert_eq!(counts.counts().len(), group_count);
    let curve = &result.domains()[0];
    let total_nodes = curve.shape()[0];
    assert_eq!(total_nodes, result.density().len());
    assert!(total_nodes.is_multiple_of(group_count));
    let nodes_per_group = total_nodes / group_count;
    assert!(nodes_per_group > 1);
    let members_at = |slot: usize| {
        let members = result.members_in(curve.reference(), slot).unwrap().unwrap();
        members.entries()[0].members().unwrap().as_ptr()
    };
    assert_eq!(members_at(0), members_at(nodes_per_group - 1));
    assert_eq!(members_at(nodes_per_group), members_at(total_nodes - 1));
    assert_ne!(members_at(0), members_at(nodes_per_group));
}

#[test]
fn narrow_marginal_peaks_survive_composition_and_frozen_publication() -> lichtung_plot::Result<()> {
    use lichtung_plot::output::Format;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    // Several nodes near each peak project to one physical position. The
    // exact density curve must remain accessible after closing the polygon.
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let marginal = Plot::marginal(
        NumericValues::new("x", [0., 1000.]),
        NumericValues::new("y", [1000., 0.]),
    )
    .kernel(Kernel::Triangular)
    .bandwidth(Bandwidth::function(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(0.01)
    }));
    let run = Canvas::grid(1, 1)?
        .panel(0, 0, marginal)?
        .render_with_results()?;
    assert_eq!(run.results().len(), 2);
    for entry in run.results() {
        let ScientificResult::Density(result) = entry.value() else {
            panic!("marginal strip")
        };
        let column = |field| match result.fields().values(field).unwrap() {
            DataPayload::Numeric(values) => values.iter().flatten().collect::<Vec<_>>(),
            _ => panic!("numeric density curve"),
        };
        let x = column(DensityField::X);
        let y = column(DensityField::Density);
        for center in [0., 1000.] {
            let peak = x
                .iter()
                .position(|v| (*v - center).abs() < f64::EPSILON)
                .unwrap();
            assert!((y[peak] - 50.).abs() < 1e-10);
        }
        let area: f64 = x
            .windows(2)
            .zip(y.windows(2))
            .map(|(x, y)| (x[1] - x[0]) * f64::midpoint(y[0], y[1]))
            .sum();
        assert!((area - 1.).abs() < 0.001);
    }
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    assert!(!run.output().encode(Format::svg())?.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn published_histogram_uses_each_panels_selected_edges_in_the_shared_mass(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{GroupDimension, RawKey},
        elements::{DrawnSelector, ElementRole, MemberKey},
        output::Format,
    };
    use std::sync::{Arc, Mutex};

    // Both panels contain a distant reading. Each callback excludes it at
    // its local limit before the two panels share a probability denominator.
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    let chart = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "reading",
        [1., 11., 2., 12., 80., 13., 90.],
    )))
    .source_rows(SourceRows::new([17, 26, 38, 41, 51, 63, 75])?)
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "b", "a", "b", "a", "b", "b"],
    )?))
    .bins(HistogramBins::edges_function(move |sample| {
        observed
            .lock()
            .unwrap()
            .push(sample.row_ids().unwrap().to_vec());
        Ok(match sample.dimension(GroupDimension::FacetColumn) {
            Some(RawKey::String(site)) if site == "a" => vec![0., 2., 4.],
            Some(RawKey::String(site)) if site == "b" => vec![10., 12., 14.],
            _ => panic!("missing site"),
        })
    }))
    .normalization(DistributionNormalization::Pooled)
    .stat(HistogramStat::Probability);
    let page = Canvas::grid(1, 1)?.panel(0, 0, chart)?;
    let run = page.render_with_results()?;
    drop(page);
    let panel = PanelPath::root().panel(0, 0).facet("b");
    let entry = run
        .results()
        .iter()
        .find(|entry| entry.panel() == &panel)
        .unwrap();
    let ScientificResult::Histogram(result) = entry.value() else {
        panic!("site histogram")
    };
    assert_eq!(
        result.denominator(),
        Some(&DistributionMass::Count(5usize.into()))
    );
    let heights = result.geometry().get_bins().bin_height();
    assert_eq!(heights.iter().flatten().collect::<Vec<_>>(), [0.2, 0.4]);
    let members = result.bins().get_members(BinField::Count)?[1]
        .as_ref()
        .unwrap();
    let ids = members.entries()[0]
        .members()
        .unwrap()
        .iter()
        .filter_map(lichtung_plot::data::SourceMember::row_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [41, 63]);
    let column = |lo: f64, hi: f64| {
        run.output().select_drawn(
            &DrawnSelector::new()
                .panel(panel.clone())
                .role(ElementRole::Bin)
                .member(MemberKey::bin(lo, hi)?),
        )
    };
    assert!(column(12., 14.)?.height() > column(10., 12.)?.height());
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    assert!(!run.output().encode(Format::svg())?.is_empty());
    assert_eq!(
        *calls.lock().unwrap(),
        [vec![17, 38, 51], vec![26, 41, 63, 75]]
    );
    Ok(())
}
