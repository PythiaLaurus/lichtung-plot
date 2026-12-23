use std::cell::Cell;

use polars_core::prelude::*;

use crate::{data::DataRole, output::Format, scales::AlphaValues};

#[test]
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
        "time" => [1., 2., 3.],
        "a" => [11., 12., 13.], "b" => [14., 15., 16.],
        "batch" => ["first", "first", "last"],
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
            AlphaValues::categorical(values, |batch| {
                calls.set(calls.get() + 1);
                if batch == "first" {
                    0.25
                } else {
                    0.75
                }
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
    let numeric = |role| {
        let values = adapted.data(role).unwrap().numeric().unwrap();
        values.iter().flatten().collect::<Vec<_>>()
    };
    assert_eq!(numeric(DataRole::X), [0., 0., 5., 5., 20., 20.]);
    assert_eq!(numeric(DataRole::Y), [4., 1., 5., 2., 6., 3.]);
    assert_eq!(numeric(DataRole::Lower), [3.5, 0.5, 4.5, 1.5, 5.5, 2.5]);
    assert_eq!(numeric(DataRole::Upper), [4.5, 1.5, 5.5, 2.5, 6.5, 3.5]);
    let alpha = adapted.get_point_alpha().get_observations().unwrap();
    assert_eq!(alpha.values(), &[0.25, 0.25, 0.25, 0.25, 0.75, 0.75]);
    let source = alpha.get_category_source().unwrap().get_strings().unwrap();
    let wrap = adapted
        .data(DataRole::FacetWrap)
        .unwrap()
        .category()
        .unwrap();
    assert_eq!(
        source.iter().flatten().collect::<Vec<_>>(),
        ["first", "first", "first", "first", "last", "last"]
    );
    assert_eq!(
        wrap.iter().flatten().collect::<Vec<_>>(),
        ["one", "one", "one", "one", "two", "two"]
    );
    let (keys, values) = adapted.get_line_alpha().get_keyed().unwrap();
    let variables = keys.columns()[0].values.get_strings().unwrap();
    assert_eq!(variables.iter().collect::<Vec<_>>(), [Some("b"), Some("a")]);
    let quality = values.get_numeric_source().unwrap();
    assert_eq!(quality.iter().collect::<Vec<_>>(), [Some(0.25), Some(0.75)]);
    adapted.preflight().unwrap();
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
    let svg = direct.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert_eq!(text.matches(">duplicate</text>").count(), 2);
    let renamed = direct.column_labels(["First", "Second"]).unwrap();
    let svg = renamed.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("First") && text.contains("Second"));
    density_policy_roundtrip();
}

fn density_policy_roundtrip() {
    let density_frame = df!("value" => [0., 1., 2.]).unwrap();
    let density = crate::Density::from_data(&density_frame, "value")
        .unwrap()
        .kernel(crate::stats::Kernel::Triangular)
        .bandwidth(crate::stats::Bandwidth::Silverman)
        .adjust(1.5);
    let (plot, metadata) = density.into_parts();
    let restored = crate::Density::from_parts(plot, metadata);
    assert_eq!(restored.get_kernel(), crate::stats::Kernel::Triangular);
    assert_eq!(restored.get_bandwidth(), crate::stats::Bandwidth::Silverman);
    assert_eq!(restored.get_adjust().to_bits(), 1.5_f64.to_bits());
}

#[test]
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
    let fill = plot.data(DataRole::Fill).unwrap();
    assert_eq!(
        fill.numeric().unwrap().iter().collect::<Vec<_>>(),
        [Some(1.), Some(3.), Some(5.), None, Some(4.), Some(6.)]
    );
    assert_eq!(
        fill.source_rows().unwrap(),
        &crate::data::SourceRows::new([1, 2, 3, 4, 5, 6]).unwrap()
    );
    let flags = plot
        .data(DataRole::HighlightCells)
        .unwrap()
        .boolean()
        .unwrap();
    assert_eq!(
        flags.iter().flatten().collect::<Vec<_>>(),
        [true, true, false, false, false, true]
    );
    let labels = plot.get_labels();
    assert_eq!(labels.resolve("Value").unwrap(), "Cell intensity");
    for (key, expected) in [
        ("__lichtung_grid_x_0", "A"),
        ("__lichtung_grid_x_1", "B"),
        ("__lichtung_grid_x_2", "C"),
        ("__lichtung_grid_y_0", "Top"),
        ("__lichtung_grid_y_1", "Bottom"),
    ] {
        assert_eq!(labels.resolve(key).unwrap(), expected);
    }
}

#[test]
fn original_data_roles_retain_adapter_lookup_and_own_values() {
    use crate::{
        data::{MemberAddress, RawKey},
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
fn inset_with_preserves_chunked_column_lookup() {
    use crate::{data::DataRole, layout::LayoutRect, plots::PlotKind, InsetOptions};
    let mut quality = Series::new("quality".into(), [0.25, 0.5]);
    quality
        .append(&Series::new("quality".into(), [0.75]))
        .unwrap();
    let frame = DataFrame::new_infer_height(vec![
        Series::new("x".into(), [0., 1., 2.]).into_column(),
        Series::new("y".into(), [1., 2., 1.]).into_column(),
        quality.into_column(),
    ])
    .unwrap();
    assert_eq!(
        frame
            .column("quality")
            .unwrap()
            .as_materialized_series()
            .n_chunks(),
        2
    );
    let parent = crate::Scatter::from_data(&frame, "x", "y").unwrap();
    let child = crate::Line::new(frame.column("x").unwrap(), frame.column("y").unwrap()).unwrap();
    let adapted = parent
        .inset_with(
            &child,
            LayoutRect::fraction(0.55, 0.1, 0.35, 0.35).unwrap(),
            InsetOptions::default().connectors(true),
        )
        .unwrap()
        .point_alpha("quality")
        .unwrap();
    assert_eq!(adapted.kind(), PlotKind::Scatter);
    let alpha = adapted
        .get_point_alpha()
        .get_observations()
        .unwrap()
        .get_numeric_source()
        .unwrap();
    assert_eq!(
        alpha.iter().collect::<Vec<_>>(),
        [Some(0.25), Some(0.5), Some(0.75)]
    );
    let y = adapted.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(y.iter().collect::<Vec<_>>(), [Some(1.), Some(2.), Some(1.)]);
}
