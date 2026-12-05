use std::cell::Cell;

use polars_core::prelude::*;

use crate::{
    kind,
    scales::{AlphaEncoding, AlphaValues},
    CategoryValues, NumericValues, Plot,
};

#[test]
fn single_and_grouped_line_path_constructors_bind_actual_rows() {
    let frame = df!(
        "x" => [0., 5., 1., 4., 0., 3.],
        "y" => [0., 5., 1., 4., 2., 3.],
        "path" => ["A", "B", "A", "B", "A", "B"],
    )
    .unwrap();
    crate::LinePath::from_data(&frame, "x", "y")
        .unwrap()
        .show_markers(false)
        .render()
        .unwrap();
    crate::LinePath::grouped_from_data(&frame, "x", "y", "path")
        .unwrap()
        .render()
        .unwrap();
    crate::LinePath::new(frame.column("x").unwrap(), frame.column("y").unwrap())
        .unwrap()
        .preflight()
        .unwrap();
    crate::LinePath::grouped(
        frame.column("x").unwrap(),
        frame.column("y").unwrap(),
        frame.column("path").unwrap(),
    )
    .unwrap()
    .preflight()
    .unwrap();
    assert!(crate::LinePath::from_data(&frame, "x", "y")
        .unwrap()
        .hue("path")
        .unwrap()
        .preflight()
        .is_ok());
}

#[test]
fn beeswarm_color_sources_bind_only_numeric_selections() {
    let frame = df!(
        "category" => ["A", "A", "B"],
        "value" => [0., 1., 2.],
        "color" => [10., 20., 30.],
    )
    .unwrap();
    let color = crate::Color::hex("#1D457980").unwrap();
    let category = frame.column("category").unwrap();
    let value = frame.column("value").unwrap();
    crate::Beeswarm::new(category, value)
        .unwrap()
        .render()
        .unwrap();
    let plain = crate::Beeswarm::from_data(&frame, "category", "value").unwrap();
    plain.clone().preflight().unwrap();
    crate::Beeswarm::colored(category, value, color)
        .unwrap()
        .render()
        .unwrap();
    crate::Beeswarm::colored_from_data(&frame, "category", "value", "color")
        .unwrap()
        .render()
        .unwrap();
    crate::Beeswarm::colored_from_data(&frame, "category", "value", color)
        .unwrap()
        .preflight()
        .unwrap();
    assert!(matches!(
        crate::Beeswarm::colored_from_data(&frame, "category", "value", "absent"),
        Err(crate::AdapterError::Lookup { .. })
    ));
    assert!(crate::Beeswarm::colored(category, value, NumericValues::new("short", [0.])).is_err());
}

#[test]
fn native_queries_preserve_source_lookup() {
    let frame = df!("x" => [0., 1.], "y" => [1., 2.], "group" => ["A", "B"]).unwrap();
    let labels = crate::formatting::Labels::raw().alias("x", "Time");
    let theme = crate::Theme::nature();
    let adapted = theme
        .with_context(|| crate::Scatter::from_data(&frame, "x", "y"))
        .unwrap()
        .labels(labels.clone())
        .theme(crate::Theme::science())
        .theme(None);
    assert!(adapted.get_theme().is_none());
    assert_eq!(adapted.get_default_theme(), Some(&theme));
    assert_eq!(adapted.get_labels(), &labels);
    assert!(adapted.get_facet().is_none());
    let page = crate::Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, &adapted)
        .unwrap()
        .name_panel(0, 0, "overview")
        .unwrap()
        .reserve(0, 1, (160., 96.))
        .unwrap()
        .name_panel(0, 1, "detail")
        .unwrap()
        .panel_named("detail", adapted.clone())
        .unwrap();
    assert_eq!(
        page.data_roles_in(&crate::layout::PanelPath::root().panel_named("overview"))
            .unwrap()
            .len(),
        page.data_roles_in(&crate::layout::PanelPath::root().panel(0, 0))
            .unwrap()
            .len()
    );
    page.preflight().unwrap();
    let adapted = adapted.facet_column("group").unwrap();
    assert!(std::ptr::eq(
        adapted.get_facet().unwrap(),
        adapted.plot.get_facet().unwrap()
    ));
    let cancel = crate::operation::CancelToken::new();
    cancel.cancel();
    let options = crate::operation::OperationOptions::default().cancellation(cancel);
    assert!(matches!(
        adapted.preflight_with_operation(&options),
        Err(crate::Error::Cancelled)
    ));
    adapted.preflight().unwrap();
    assert!(matches!(
        adapted.clone().hue("missing"),
        Err(crate::AdapterError::Lookup { .. })
    ));
    let (plot, metadata) = adapted.into_parts();
    let adapted = crate::Theme::chi()
        .with_context(|| crate::Scatter::from_parts_with_data(plot, metadata, &frame));
    assert_eq!(adapted.get_default_theme(), Some(&theme));
    let adapted = adapted
        .size_with_unit(8.0, 6.0, crate::layout::SizeUnit::Inch)
        .unwrap()
        .hue("group")
        .unwrap();
    adapted.preflight().unwrap();
    let output: crate::Output = adapted
        .render_with_operation(
            &crate::operation::OperationOptions::default()
                .cancellation(crate::operation::CancelToken::new()),
        )
        .unwrap();
    assert_eq!((output.width(), output.height()), (768.0, 576.0));
    assert_eq!(
        output.physical_size().unwrap().unit(),
        crate::layout::SizeUnit::Inch
    );
}

fn render<K: kind::Marker>(plot: &Plot<K>, case: &str) -> String {
    let path =
        std::env::temp_dir().join(format!("lichtung-polars-{}-{case}.svg", std::process::id()));
    plot.svg_preserve_text(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "restored selected and local expansion origins are compared with their native counterparts"
)]
fn expanded_lines_preserve_actual_x_row_maps_native_alpha_declarations_and_replacement() {
    let (plot, metadata) = {
        let frame = df!("time" => [0., 5., 20.], "a" => [1., 2., 3.], "b" => [4., 5., 6.], "batch" => ["one", "one", "two"]).unwrap();
        crate::Line::from_data(&frame, "time", ["b", "a"])
            .unwrap()
            .facet_wrap("batch", 2)
            .unwrap()
            .into_parts()
    };
    let detached: crate::Line<'static> = crate::Line::from_parts(plot.clone(), metadata.clone());
    assert!(matches!(
        detached.hue("batch"),
        Err(crate::AdapterError::MissingSource { role: "hue", .. })
    ));
    // Fresh lookup must not replace the already-snapshotted x/y values.
    let frame = df!(
        "time" => [0., 5., 20.],
        "a" => [11., 12., 13.], "b" => [14., 15., 16.],
        "batch" => ["one", "one", "two"],
        "lower_b" => [3.5, 4.5, 5.5], "lower_a" => [0.5, 1.5, 2.5],
        "upper_b" => [4.5, 5.5, 6.5], "upper_a" => [1.5, 2.5, 3.5],
    )
    .unwrap();
    let calls = Cell::new(0);
    let selector = df!("variable" => ["b", "a"], "quality" => [0.25, 0.75]).unwrap();
    let adapted = crate::Line::from_parts_with_data(plot, metadata, &frame)
        .band(["lower_b", "lower_a"], ["upper_b", "upper_a"])
        .unwrap()
        .group_columns()
        .unwrap()
        .point_alpha_map_categories("batch", |values| {
            AlphaValues::categorical(values, |_| {
                calls.set(calls.get() + 1);
                160.0 / 255.0
            })
        })
        .unwrap()
        .line_alpha_columns_map_from_data(
            &selector,
            "variable",
            [] as [(&str, &str); 0],
            "quality",
            |values| AlphaValues::linear(values, (0., 1.), (80.0 / 255.0, 240.0 / 255.0)),
        )
        .unwrap()
        .facet_scales(crate::layout::FacetScales::FreeY)
        .unwrap();
    drop(selector);
    assert_eq!(calls.get(), 2);
    assert!(adapted.clone().band("a", "b").is_err());
    assert!(crate::Line::from_data(&frame, "time", ["a", "a"]).is_err());
    let categories = CategoryValues::new("Variable", ["b", "a", "b", "a", "b", "a"]).unwrap();
    let alpha = AlphaValues::categorical(
        CategoryValues::new("batch", ["one", "one", "two"]).unwrap(),
        |_| 160.0 / 255.0,
    )
    .unwrap()
    .select([0, 0, 1, 1, 2, 2])
    .unwrap();
    let native = Plot::line(
        NumericValues::new("time", [0., 0., 5., 5., 20., 20.]),
        NumericValues::new("y", [4., 1., 5., 2., 6., 3.]),
    )
    .hue(categories.clone())
    .group(categories)
    .band(crate::data::Bounds::new(
        NumericValues::new("lower", [3.5, 0.5, 4.5, 1.5, 5.5, 2.5]),
        NumericValues::new("upper", [4.5, 1.5, 5.5, 2.5, 6.5, 3.5]),
    ))
    .point_alpha(AlphaEncoding::observations(alpha))
    .unwrap()
    .line_alpha(
        AlphaEncoding::keyed(
            vec![CategoryValues::new("Variable", ["b", "a"]).unwrap()],
            AlphaValues::linear(
                NumericValues::new("quality", [0.25, 0.75]),
                (0., 1.),
                (80.0 / 255.0, 240.0 / 255.0),
            )
            .unwrap(),
        )
        .unwrap(),
    )
    .unwrap()
    .facet(
        crate::layout::FacetSpec::wrap(
            CategoryValues::new("batch", ["one", "one", "one", "one", "two", "two"]).unwrap(),
            2,
        )
        .unwrap()
        .scales(crate::layout::FacetScales::FreeY),
    );
    assert_eq!(
        render(&adapted.into(), "wide"),
        render(&native, "wide-native")
    );
    assert_eq!(calls.get(), 2);

    let first = Series::new("duplicate".into(), [1., 2., 3.]);
    let second = Series::new("duplicate".into(), [4., 5., 6.]);
    let direct = crate::Line::new(frame.column("time").unwrap(), [&first, &second]).unwrap();
    let (plot, metadata) = direct.into_parts();
    drop(first);
    drop(second);
    let direct = crate::Line::from_parts(plot, metadata);
    // Distinct original local keys remain separate even when their
    // author-visible labels are identical.
    let text = render(&direct.clone().into(), "duplicate");
    assert_eq!(text.matches(">duplicate</text>").count(), 2);
    let renamed = direct.column_labels(["First", "Second"]).unwrap();
    let text = render(&renamed.into(), "renamed");
    assert!(text.contains("First") && text.contains("Second"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "projected grid dimensions, provenance and restored labels share one native comparison"
)]
fn rectangular_bindings_validate_dimensions_and_never_repeat_row_ids() {
    let (plot, metadata) = {
        let grid = df!(
            "raw_left" => [Some(1.), None],
            "raw_middle" => [Some(3.), Some(4.)],
            "raw_right" => [Some(5.), Some(6.)],
        )
        .unwrap();
        let names = ["raw_left", "raw_middle", "raw_right", "unimported"];
        let projection = crate::binding::ColumnProjection::new(2, &names, grid.columns()).unwrap();
        crate::Heatmap::new(&projection).unwrap().into_parts()
    };
    let grid = crate::Heatmap::from_parts(plot, metadata);
    let wrong = df!("a" => [true, false, true], "b" => [false, true, false]).unwrap();
    let names = ["a", "b", "c", "unimported"];
    let wrong = crate::binding::ColumnProjection::new(3, &names, wrong.columns()).unwrap();
    match grid.clone().highlight_cells(&wrong) {
        Err(crate::AdapterError::Binding {
            role: "heatmap highlights",
            message,
        }) => {
            assert!(message.contains("raw_left"));
            assert!(message.contains("raw_middle"));
            assert!(message.contains("raw_right"));
        }
        _ => panic!("the restored grid must reject a transposed cell shape"),
    }
    let wrong_ids = df!("a" => [1u32, 3, 5], "b" => [2u32, 4, 6]).unwrap();
    let wrong_ids = crate::binding::ColumnProjection::new(3, &names, wrong_ids.columns()).unwrap();
    assert!(matches!(
        grid.clone().source_rows(&wrong_ids),
        Err(crate::AdapterError::Binding {
            role: "source rows",
            ..
        })
    ));
    assert!(grid
        .clone()
        .source_rows(&Series::new("id".into(), [1u32, 2]))
        .is_err());
    let highlight = df!("a" => [true, false], "b" => [true, false], "c" => [false, true]).unwrap();
    let ids = df!("a" => [1u32, 4], "b" => [2u32, 5], "c" => [3u32, 6]).unwrap();
    let highlight = crate::binding::ColumnProjection::new(2, &names, highlight.columns()).unwrap();
    let ids = crate::binding::ColumnProjection::new(2, &names, ids.columns()).unwrap();
    assert_eq!(
        crate::binding::SourceRowsInput::bind_source_rows_repeated(&ids, None, "source rows", 3)
            .unwrap(),
        crate::data::SourceRows::new([1, 2, 3, 4, 5, 6]).unwrap()
    );
    let plot = grid
        .highlight_cells(&highlight)
        .unwrap()
        .source_rows(&ids)
        .unwrap()
        .x_labels(["A", "B", "C"])
        .unwrap()
        .y_labels(["Old", "Other"])
        .unwrap()
        .labels(crate::formatting::Labels::raw().alias("Value", "Cell intensity"))
        .x_labels(["A", "B", "C"])
        .unwrap();
    let (plot, metadata) = plot.into_parts();
    // Two lookup rows are not the six native cell slots; restoration is infallible.
    let labels = df!("display" => ["Top", "Bottom"]).unwrap();
    let plot = crate::Heatmap::from_parts_with_data(plot, metadata, &labels)
        .row_labels("display")
        .unwrap();
    let native = Plot::heatmap(
        CategoryValues::new(
            "Column",
            [
                "__lichtung_grid_x_0",
                "__lichtung_grid_x_1",
                "__lichtung_grid_x_2",
                "__lichtung_grid_x_0",
                "__lichtung_grid_x_1",
                "__lichtung_grid_x_2",
            ],
        )
        .unwrap(),
        CategoryValues::new(
            "Row",
            [
                "__lichtung_grid_y_0",
                "__lichtung_grid_y_0",
                "__lichtung_grid_y_0",
                "__lichtung_grid_y_1",
                "__lichtung_grid_y_1",
                "__lichtung_grid_y_1",
            ],
        )
        .unwrap(),
        NumericValues::nullable(
            "Value",
            [Some(1.), Some(3.), Some(5.), None, Some(4.), Some(6.)],
        ),
    )
    .highlight_cells(crate::BooleanValues::new(
        "Highlights",
        [true, true, false, false, false, true],
    ))
    .source_rows(crate::data::SourceRows::new([1, 2, 3, 4, 5, 6]).unwrap())
    .labels(
        crate::formatting::Labels::raw()
            .alias("Value", "Cell intensity")
            .aliases([
                ("__lichtung_grid_x_0", "A"),
                ("__lichtung_grid_x_1", "B"),
                ("__lichtung_grid_x_2", "C"),
                ("__lichtung_grid_y_0", "Top"),
                ("__lichtung_grid_y_1", "Bottom"),
            ]),
    );
    assert_eq!(render(&plot.into(), "grid"), render(&native, "grid-native"));
}

#[test]
fn original_data_roles_retain_adapter_lookup_and_own_values() {
    use crate::{
        data::{DataRole, MemberAddress, RawKey},
        elements::LayerSlot,
    };
    let frame =
        df!("x" => [0.,1.], "b" => [5.,6.], "a" => [4.,8.], "quality" => [0.25,0.75]).unwrap();
    let adapter = crate::Line::from_data(&frame, "x", &["b", "a"][..]).unwrap();
    let layer = adapter
        .read_element(&adapter.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let y = layer.values(DataRole::Y).unwrap();
    assert_eq!(y.numeric().unwrap().get(3), Some(Some(8.)));
    let origin = y.members(1usize).unwrap().unwrap();
    let entry = &origin.entries()[0];
    assert_eq!(entry.field_key(), Some(&RawKey::from("a")));
    assert_eq!(
        entry.members().unwrap()[0].address(),
        &MemberAddress::Slot(0)
    );
    let adapter = adapter.point_alpha("quality").unwrap();
    let alpha = adapter.data(DataRole::PointAlpha).unwrap();
    assert!(alpha
        .info()
        .source()
        .unwrap()
        .same_source(y.info().source().unwrap()));
    assert_ne!(alpha.info().source(), y.info().source());
    assert_eq!(alpha.info().domain(), y.info().domain());
    drop(adapter);
    drop(frame);
    assert_eq!(layer.numeric(DataRole::Y).unwrap().get(1), Some(Some(4.)));
}

#[test]
fn histogram_result_preserves_bound_source_and_native_result_identity() {
    use crate::{
        data::{DataPayload, DataRole},
        plots::HistogramResult,
        stats::{BinField, HistogramBins, ScientificResult},
    };
    let source = df!("measurement" => [0., 0.5, 3.]).unwrap();
    let plot = crate::Histogram::from_data(&source, "measurement").unwrap();
    let plot = plot.bins(HistogramBins::Count(3));
    let actual = plot.data(DataRole::Samples).unwrap();
    let result: HistogramResult = plot.stat_result().unwrap();
    let DataPayload::Integer(counts) = result.bins().values(BinField::Count).unwrap() else {
        panic!("exact count")
    };
    assert_eq!(counts.len(), 3);
    let members = result.bins().get_members(BinField::Count).unwrap()[0]
        .as_ref()
        .unwrap();
    assert_eq!(
        members.entries()[0].source().reference(),
        actual.info().source().unwrap()
    );
    let run = plot.render_with_results().unwrap();
    assert!(matches!(
        run.results()[0].value(),
        ScientificResult::Histogram(_)
    ));
    let supplied = crate::Histogram::from_geometry(result.geometry().clone());
    let replay = supplied.stat_result().unwrap();
    assert_eq!(replay.geometry(), result.geometry());
    assert!(replay.denominator().is_none());
}

#[test]
fn native_density_probability_and_fit_results_forward_exact_types() {
    let x = Series::new("x".into(), [1., 2., 3.]);
    let y = Series::new("y".into(), [1., 2., 4.]);
    let density: crate::plots::DensityResult =
        crate::Density::new(&x).unwrap().stat_result().unwrap();
    let qq: crate::plots::ProbabilityPlotResult =
        crate::Qq::new(&y).unwrap().stat_result().unwrap();
    let fit: crate::stats::FitResult = crate::Regression::new(&x, &y)
        .unwrap()
        .stat_result()
        .unwrap();
    assert!(density.bandwidth().is_some());
    assert_eq!(qq.observed().len(), 3);
    assert_eq!(fit.groups()[0].observations().original_slots(), &[0, 1, 2]);
}

#[test]
fn adapter_composition_accepts_the_native_source_directly() {
    use crate::composition::{compose, ImageAsset, Placement};
    let data = df!("x" => [0.,1.,2.], "y" => [2.,3.,1.]).unwrap();
    let plot = crate::Scatter::from_data(&data, "x", "y")
        .unwrap()
        .size(600, 420);
    let badge = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="green"/></svg>"#).unwrap();
    let composite = compose(&plot, [Placement::at(&badge, (0., 0.)).unwrap()]).unwrap();
    assert_eq!((composite.width(), composite.height()), (600., 420.));
    let nested = badge
        .compose([Placement::at(&plot, (0., 0.)).unwrap()])
        .unwrap();
    assert!(nested.output().layout_report().is_err());
    let viewport = composite.layout_report().unwrap().viewport();
    assert_eq!((viewport.width(), viewport.height()), (600., 420.));
    assert_eq!((nested.width(), nested.height()), (20., 10.));
    assert!(plot.get_theme().is_none());
}

#[test]
fn adapter_publication_retains_source_and_uses_the_native_stream_and_pixels() {
    use crate::output::{Format, PixelOptions, PixelTarget, PngSizing};
    let data = df!("x"=>[0.,1.,2.],"y"=>[2.,3.,1.],"h"=>["A","B","A"]).unwrap();
    let plot = crate::Scatter::from_data(&data, "x", "y")
        .unwrap()
        .size(600, 420);
    let svg = plot.encode(Format::svg()).unwrap();
    let mut stream = Vec::new();
    plot.write_to(&mut stream, Format::svg()).unwrap();
    assert_eq!(svg.as_ref(), &stream);
    let pixels = plot
        .pixels_with_options(PixelOptions::default().sizing(PngSizing::Width(60)))
        .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (60, 42));
    let mut storage = vec![0; pixels.as_bytes().len()];
    plot.pixels_into(PixelTarget::rgba8(&mut storage, 60, 42, 240).unwrap())
        .unwrap();
    assert_eq!(storage, pixels.as_bytes());
    let region =
        crate::output::ExportRegion::rect(crate::layout::Rect::new(10., 20., 60., 42.).unwrap())
            .pad(crate::layout::Insets::all(
                crate::layout::Length::px(2.).unwrap(),
            ));
    let options = PixelOptions::default()
        .region(region.clone())
        .transparent(true);
    let cropped = plot.pixels_with_options(options.clone()).unwrap();
    assert_eq!((cropped.width(), cropped.height()), (64, 46));
    let mut destination = vec![19; cropped.as_bytes().len()];
    plot.pixels_into_with_options(
        PixelTarget::rgba8(&mut destination, 64, 46, 256).unwrap(),
        options,
    )
    .unwrap();
    assert_eq!(destination, cropped.as_bytes());
    let format = Format::png()
        .region(region)
        .sizing(PngSizing::Source)
        .transparent(true);
    let bytes = plot.encode(format.clone()).unwrap();
    let mut stream = Vec::new();
    plot.write_to(&mut stream, format).unwrap();
    assert_eq!(&*bytes, &stream);
    plot.hue("h").unwrap().preflight().unwrap();
}
