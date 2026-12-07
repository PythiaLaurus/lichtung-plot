use crate::{
    binding::{BooleanInput, ColumnsInput, NumericElement, SourceRowsInput},
    snapshot, AdapterError,
};
use ndarray::{array, s, Array2, ShapeBuilder};
use std::cell::Cell;
use std::error::Error as _;

#[test]
fn numeric_snapshot_retains_rounding_null_and_nonfinite_identity() {
    let integers = array![Some(9_007_199_254_740_993_u64), None, Some(u64::MAX)];
    let rounded = snapshot::values(integers.view(), None, NumericElement::to_f64, "test").unwrap();
    assert_eq!(
        rounded
            .iter()
            .map(|value| value.map(f64::to_bits))
            .collect::<Vec<_>>(),
        [
            Some(9_007_199_254_740_992.0_f64.to_bits()),
            None,
            Some(18_446_744_073_709_551_616.0_f64.to_bits())
        ]
    );
    let floating = array![Some(-0.0), Some(f64::NAN), Some(f64::INFINITY), None];
    let values = snapshot::values(floating.view(), None, NumericElement::to_f64, "test").unwrap();
    assert_eq!(values[0].unwrap().to_bits(), (-0.0_f64).to_bits());
    assert!(values[1].unwrap().is_nan());
    assert!(values[2].unwrap().is_infinite());
    assert!(values[3].is_none());
    let extreme = array![i128::MIN, i128::MAX];
    let values = snapshot::values(extreme.view(), None, NumericElement::to_f64, "test").unwrap();
    assert_eq!(values[0].unwrap().to_bits(), (-2.0_f64.powi(127)).to_bits());
    assert_eq!(values[1].unwrap().to_bits(), 2.0_f64.powi(127).to_bits());
}
#[test]
fn grid_pairs_logical_cells_with_independently_strided_validity() {
    let matrix = Array2::from_shape_vec((3, 4).f(), (0..12).collect()).unwrap();
    let transpose = matrix.t();
    let view = transpose.slice(s![..;-1,..;2]);
    let validity = array![[true, false, true, true], [false, true, true, false]];
    let (_, columns) = (view, validity.t()).bind_columns(None).unwrap();
    assert_eq!(columns[0].1, [Some(9.), None, Some(3.), Some(0.)]);
    assert_eq!(columns[1].1, [None, Some(8.), Some(5.), None]);
    let broadcast = array![1, 2, 3];
    let view = broadcast.broadcast((2, 3)).unwrap();
    let (_, columns) = view.bind_columns(None).unwrap();
    assert_eq!(columns[2].1, [Some(3.), Some(3.)]);
    let highlights = array![[Some(true), None], [Some(false), Some(true)]];
    assert_eq!(
        [1, 0]
            .raw_boolean(Some(&highlights.view()), "highlights")
            .unwrap()
            .1,
        [None, Some(true), Some(true), Some(false)]
    );
}
#[test]
fn provenance_uses_exact_ids_and_reports_logical_slots() {
    let ids = array![0_u128, 9_007_199_254_740_993];
    if usize::BITS > 53 {
        assert_eq!(
            crate::input::ids(ids.view(), None, "IDs").unwrap()[1],
            usize::try_from(9_007_199_254_740_993_u128).unwrap()
        );
    }
    let invalid = array![Some(0_i128), None, Some(-1)];
    assert!(matches!(
        invalid.view().bind_source_rows(None, "IDs"),
        Err(AdapterError::SourceRow { slot: 1, .. })
    ));
    assert!(matches!(
        invalid.slice(s![..;-1]).bind_source_rows(None, "IDs"),
        Err(AdapterError::SourceRow { slot: 0, .. })
    ));
    assert!(matches!(
        array![u128::MAX].view().bind_source_rows(None, "IDs"),
        Err(AdapterError::SourceRow { slot: 0, .. })
    ));
    let duplicate = array![4, 4]
        .view()
        .bind_source_rows(None, "IDs")
        .unwrap_err();
    assert!(duplicate.source().is_some());
    assert!(duplicate.to_string().contains("duplicate 4"));
    let source = array![[1, 2, 101, 102], [3, 4, 103, 104]];
    assert_eq!(
        [3, 2]
            .raw_source_rows(Some(&source.view()), "cell IDs")
            .unwrap(),
        [102, 101, 104, 103]
    );
    let (plot, metadata) = crate::Heatmap::from_data(source.view(), [0, 1])
        .unwrap()
        .into_parts();
    assert!(
        crate::Heatmap::from_parts_with_data(plot, metadata, source.view())
            .unwrap()
            .source_rows([3, 2])
            .is_ok()
    );
    assert!(crate::Heatmap::from_data(source.view(), [0, 1])
        .unwrap()
        .source_rows([2])
        .is_err());
    assert!([2, 2]
        .bind_source_rows(Some(&source.view()), "cell IDs")
        .is_err());
    let invalid_column = array![[4, -1]];
    assert!(matches!(
        [0, 1].raw_source_rows(Some(&invalid_column.view()), "cell IDs"),
        Err(AdapterError::SourceRow {
            slot: 0,
            column: Some(1),
            ..
        })
    ));
}

pub(crate) fn render<K: crate::kind::Marker>(plot: &crate::Plot<K>, case: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "lichtung-ndarray-{}-{case}.svg",
        std::process::id()
    ));
    plot.svg_preserve_text(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}
#[test]
fn wide_views_preserve_actual_coordinates_selected_order_bounds_and_mapping_callbacks() {
    let source = array![[0., 1., 4.], [5., 2., 5.], [20., 3., 6.]];
    let present = Array2::from_elem(source.dim(), true);
    let batches = array!["A", "A", "B"];
    let calls = Cell::new(0);
    let lower = array![[3.5, 0.5], [4.5, 1.5], [5.5, 2.5]];
    let upper = &lower + 1.;
    let x = (source.slice(s![.., 0..1]), present.slice(s![.., 0..1]));
    let y1 = (source.slice(s![.., 1..2]), present.slice(s![.., 1..2]));
    let y2 = (source.slice(s![.., 2..3]), present.slice(s![.., 2..3]));
    let entries: [(usize, &dyn crate::binding::ArraySource); 3] = [(1, &y1), (0, &x), (2, &y2)];
    let projected = crate::binding::ColumnProjection::new(source.dim(), &entries).unwrap();
    let (plot, metadata) = crate::Line::from_data(projected, 0, [2, 1])
        .unwrap()
        .into_parts();
    let adapted = crate::Line::from_parts(plot, metadata)
        .group_columns()
        .unwrap()
        .band(lower.view(), upper.view())
        .unwrap()
        .point_alpha_map_categories(batches.view(), |values| {
            crate::scales::AlphaValues::categorical(values, |_| {
                calls.set(calls.get() + 1);
                180.0 / 255.0
            })
        })
        .unwrap()
        .column_labels(["B", "A"])
        .unwrap();
    assert_eq!(calls.get(), 2);
    let groups = crate::CategoryValues::new(
        "Variable",
        [
            "Column 3", "Column 2", "Column 3", "Column 2", "Column 3", "Column 2",
        ],
    )
    .unwrap();
    let native = crate::Plot::line(
        crate::NumericValues::new("Column 1", [0., 0., 5., 5., 20., 20.]),
        crate::NumericValues::new("y", [4., 1., 5., 2., 6., 3.]),
    )
    .hue(groups.clone())
    .group(groups)
    .band(crate::data::Bounds::new(
        crate::NumericValues::new("lower", [3.5, 0.5, 4.5, 1.5, 5.5, 2.5]),
        crate::NumericValues::new("upper", [4.5, 1.5, 5.5, 2.5, 6.5, 3.5]),
    ))
    .point_alpha(crate::scales::AlphaEncoding::observations(
        crate::scales::AlphaValues::categorical(
            crate::CategoryValues::new("alpha map", ["A", "A", "B"]).unwrap(),
            |_| 180.0 / 255.0,
        )
        .unwrap()
        .select([0, 0, 1, 1, 2, 2])
        .unwrap(),
    ))
    .unwrap()
    .labels(crate::formatting::Labels::default().aliases([("Column 3", "B"), ("Column 2", "A")]));
    let expected = render(&native, "wide-native");
    assert_eq!(render(&adapted.into(), "wide"), expected);
    // Direct matrix ordinals must not alias a separately selected source x column.
    let direct = crate::Line::from_data(source.view(), 0, source.slice(s![.., 1..;-1]))
        .unwrap()
        .band(lower.view(), upper.view())
        .unwrap()
        .point_alpha_map_categories(batches.view(), |values| {
            crate::scales::AlphaValues::categorical(values, |_| 180.0 / 255.0)
        })
        .unwrap()
        .column_labels(["B", "A"])
        .unwrap();
    assert_eq!(render(&direct.into(), "wide-direct"), expected);
    assert_eq!(calls.get(), 2);
    assert!(crate::Line::from_data(source.view(), 0, [1, 2])
        .unwrap()
        .band(1, 2)
        .is_err());
    assert!(crate::Line::from_data(source.view(), 0, [1, 2])
        .unwrap()
        .source_rows(array![1, 2, 3].view())
        .is_err());
}

#[test]
fn ndarray_accepts_native_temporal_values_without_guessing_raw_integers() {
    use lichtung_plot::data::{DateValues, DurationUnit, DurationValues, TimeValues};

    let y = array![1.0_f64, 2.0, 3.0];
    let dates = DateValues::ymd("day", [(2024, 1, 1), (2024, 2, 1), (2024, 3, 1)]).unwrap();
    crate::Scatter::new(dates, y.view())
        .unwrap()
        .size(600, 320)
        .render()
        .unwrap();

    let times = TimeValues::unix_ns("t", [Some(10), Some(11), Some(12)]).unwrap();
    crate::Line::new(times, y.view())
        .unwrap()
        .size(600, 320)
        .render()
        .unwrap();

    let durs = DurationValues::from_units(
        "elapsed",
        [Some(0), Some(5), Some(10)],
        DurationUnit::Second,
    )
    .unwrap();
    crate::Scatter::new(durs, y.view())
        .unwrap()
        .size(600, 320)
        .render()
        .unwrap();

    // Raw integer arrays remain ordinary numeric axes, never coerced into epoch timestamps.
    let raw_ints = array![1_700_000_000_i64, 1_700_000_001, 1_700_000_002];
    crate::Scatter::new(raw_ints.view(), y.view())
        .unwrap()
        .x_tick_format(Some(lichtung_plot::NumericFormat::default()))
        .size(600, 320)
        .render()
        .unwrap();
}

#[test]
fn ndarray_unified_edit_elements_and_native_setters() {
    use lichtung_plot::elements::{ElementEdit, ElementQuery, ElementRole};
    use lichtung_plot::output::Format;
    use lichtung_plot::scales::{AlphaEncoding, AlphaValues, ColorChannel};
    use lichtung_plot::Color;

    let x = array![0.0_f64, 1.0, 2.0];
    let y = array![1.0_f64, 2.0, 3.0];
    let sc = crate::Scatter::new(x.view(), y.view())
        .unwrap()
        .size(320, 220);
    let root = sc.element_ref(ElementQuery::root()).unwrap();
    let pt = sc
        .element_ref(ElementQuery::children(&root).role(ElementRole::Point))
        .unwrap();

    let obs = AlphaEncoding::observations(AlphaValues::new("a", [0.1, 0.5, 0.9]).unwrap());
    let edited = sc
        .clone()
        .edit_elements([pt.clone()], [ElementEdit::point_alpha(Some(obs.clone()))])
        .unwrap();
    assert_eq!(edited.get_point_alpha(), &obs);
    let svg = String::from_utf8(edited.encode(Format::svg()).unwrap().to_vec()).unwrap();
    assert!(svg.contains("fill-opacity=\"0.1\"") && svg.contains("fill-opacity=\"0.9\""));

    let recolored = sc
        .clone()
        .edit_elements(
            [pt.clone()],
            [ElementEdit::point_color_fixed(Color::rgb(255, 0, 0))],
        )
        .unwrap()
        .point_color(ColorChannel::fixed(Color::rgb(0, 0, 255)));
    let svg_blue = String::from_utf8(recolored.encode(Format::svg()).unwrap().to_vec()).unwrap();
    assert!(svg_blue.contains("#0000FF") || svg_blue.contains("rgb(0,0,255)"));
    assert!(!svg_blue.contains("#FF0000"));

    let bad = AlphaEncoding::observations(AlphaValues::new("bad", [0.1, 0.5]).unwrap());
    assert!(sc
        .edit_elements(
            [pt],
            [
                ElementEdit::point_size(19.0).unwrap(),
                ElementEdit::point_alpha(Some(bad)),
            ],
        )
        .is_err());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "verifies logical-index rebind, direct view independence, wide row scope, and LayerAdapter selectors"
)]
fn ndarray_component_color_wide_and_layer_adapter_preserve_logical_indices_and_rebind() {
    use crate::data::{BindingSelector, DataRole};
    use crate::elements::{Element, Layer, LayerAdapter};
    use crate::output::Format;
    use crate::scales::{
        ColorChannel, ColorLut, ColorSpace, ComponentColorScale, SizeScale, TableSampling,
        WidthScale,
    };
    use crate::style::OpaqueColor;
    use ndarray::array;

    let lut = ColorLut::from_opaque(
        2,
        2,
        [
            OpaqueColor::rgb(0, 0, 0),
            OpaqueColor::rgb(255, 0, 0),
            OpaqueColor::rgb(0, 255, 0),
            OpaqueColor::rgb(255, 255, 0),
        ],
    )
    .unwrap();
    let scale = ComponentColorScale::table(lut)
        .unwrap()
        .sampling(TableSampling::Bilinear)
        .unwrap()
        .space(ColorSpace::Srgb)
        .unwrap();

    let mat = array![
        [1.0_f64, 1.0, 2.0, 0.0, 100.0, 2.0],
        [2.0_f64, 2.0, 1.0, 50.0, 50.0, 5.0],
        [3.0_f64, 1.0, 3.0, 100.0, 0.0, 8.0],
    ];
    let p = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap()
        .point_size(5usize, SizeScale::default())
        .unwrap()
        .size(640, 420);
    let recipe = p.get_recipe().unwrap();
    assert_eq!(recipe.bindings().len(), 1);
    assert_eq!(recipe.bindings()[0].name(), "data");
    let reqs: Vec<(&str, &BindingSelector)> = recipe.bindings()[0]
        .requirements()
        .iter()
        .map(|r| (r.role(), r.selector()))
        .collect();
    assert!(reqs.contains(&("plot.point_color.values.c0", &BindingSelector::Index(3))));
    assert!(reqs.contains(&("plot.point_color.values.c1", &BindingSelector::Index(4))));
    assert!(reqs.contains(&("plot.point_size.values", &BindingSelector::Index(5))));

    let mat_t = mat.t().to_owned();
    let non_contig = mat_t.t();
    let crate::recipe::RecipeFigure::Scatter(same) = recipe
        .build_with(
            &crate::recipe::Bindings::new()
                .bind("data", non_contig)
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected scatter");
    };
    assert_eq!(
        same.encode(Format::svg()).unwrap().as_ref(),
        p.encode(Format::svg()).unwrap().as_ref()
    );

    let newer = array![
        [1.0_f64, 1.0, 2.0, 10.0, 90.0, 8.0],
        [2.0_f64, 2.0, 1.0, 80.0, 20.0, 3.0],
        [3.0_f64, 1.0, 3.0, 40.0, 60.0, 6.0],
    ];
    let expected = crate::Scatter::from_data(newer.view(), 0usize, 1usize)
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap()
        .point_size(5usize, SizeScale::default())
        .unwrap()
        .size(640, 420);
    let crate::recipe::RecipeFigure::Scatter(rebuilt) = recipe
        .build_with(
            &crate::recipe::Bindings::new()
                .bind("data", newer.view())
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected scatter");
    };
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap().as_ref(),
        expected.encode(Format::svg()).unwrap().as_ref()
    );

    // Direct 1D ArrayView1 inputs remain independent WHOLE bindings.
    let u_vec = array![0.0_f64, 50.0, 100.0];
    let v_vec = array![100.0_f64, 50.0, 0.0];
    let direct_p = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
        .unwrap()
        .point_color_components([u_vec.view(), v_vec.view()], scale.clone())
        .unwrap();
    let direct_names: Vec<String> = direct_p
        .get_recipe()
        .unwrap()
        .bindings()
        .iter()
        .map(|b| b.name().to_owned())
        .collect();
    assert_eq!(direct_names, vec!["data", "point_color_0", "point_color_1"]);

    // Wide scatter & wide line bind row-scoped channels and rebind byte-identically.
    let wide_sc = crate::Scatter::from_data(mat.view(), 0usize, [1usize, 2usize])
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap()
        .size(640, 420);
    let wide_recipe = wide_sc.get_recipe().unwrap();
    assert_eq!(wide_recipe.bindings().len(), 1);
    let crate::recipe::RecipeFigure::Scatter(wide_rebuilt) = wide_recipe
        .build_with(
            &crate::recipe::Bindings::new()
                .bind("data", mat.view())
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected scatter");
    };
    assert_eq!(
        wide_rebuilt.encode(Format::svg()).unwrap().as_ref(),
        wide_sc.encode(Format::svg()).unwrap().as_ref()
    );

    let wide_ln = crate::Line::from_data(mat.view(), 0usize, [1usize, 2usize])
        .unwrap()
        .line_width(5usize, WidthScale::default())
        .unwrap()
        .size(640, 420);
    assert_eq!(wide_ln.get_recipe().unwrap().bindings().len(), 1);

    // Re-attaching a view via from_parts_with_data never merges into original `data`.
    let (native, meta) = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
        .unwrap()
        .into_parts();
    let separate = crate::PlotAdapter::from_parts_with_data(native, meta, mat.view())
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap();
    let sep_names: Vec<String> = separate
        .get_recipe()
        .unwrap()
        .bindings()
        .iter()
        .map(|b| b.name().to_owned())
        .collect();
    assert_eq!(sep_names, vec!["data", "data_2"]);

    // LayerAdapter::point_color_components preserves same logical source, batch, and logical indices.
    let la = LayerAdapter::from_data(mat.view(), Layer::new([Element::point()]))
        .unwrap()
        .x(0usize)
        .unwrap()
        .y(1usize)
        .unwrap()
        .point_color_components([3usize, 4usize], scale)
        .unwrap();
    let x_src = la
        .axis(DataRole::X)
        .unwrap()
        .get_numeric()
        .unwrap()
        .get_source()
        .clone();
    let Some(ColorChannel::Components { values, .. }) = la.properties().point_color().unwrap()
    else {
        panic!("expected component color channel on LayerAdapter");
    };
    assert_eq!(values.len(), 2);
    assert_eq!(
        values[0].get_source().selector(),
        Some(&BindingSelector::Index(3))
    );
    assert_eq!(
        values[1].get_source().selector(),
        Some(&BindingSelector::Index(4))
    );
    assert!(values[0]
        .get_source()
        .reference()
        .same_source(x_src.reference()));
    assert_eq!(
        values[0].get_source().reference(),
        values[1].get_source().reference()
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end strided ndarray layer recipe rebind test"
)]
fn ndarray_authored_layer_positional_and_strided_recipe_rebind() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::data::{BindingSelector, SourceRows};
    use lichtung_plot::elements::{Element, Layer};
    use lichtung_plot::output::Format;
    use lichtung_plot::recipe::{Bindings, Recipe, RecipeFigure};
    use lichtung_plot::scales::{ColorLut, ComponentColorScale, SizeScale};
    use lichtung_plot::{Color, Plot};
    use ndarray::{array, s};

    let full = array![
        [1.0_f64, 10.0, 0.0, 1.0, 2.0],
        [99.0, 99.0, 99.0, 99.0, 99.0],
        [2.0, 20.0, 1.0, 0.0, 6.0],
        [88.0, 88.0, 88.0, 88.0, 88.0],
    ];
    let strided = full.slice(s![..;2, ..]);
    let scale = ComponentColorScale::table(
        ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(0, 0, 0),
                Color::rgb(255, 0, 0),
                Color::rgb(0, 255, 0),
                Color::rgb(255, 255, 0),
            ],
        )
        .unwrap(),
    )
    .unwrap();
    let layer = crate::elements::LayerAdapter::from_data(strided, Layer::new([Element::point()]))
        .unwrap()
        .x(0)
        .unwrap()
        .y(1)
        .unwrap()
        .point_color_components([2, 3], scale.clone())
        .unwrap()
        .point_size(4, SizeScale::area(3.0, 9.0).unwrap())
        .unwrap()
        .source_rows(SourceRows::new([101_usize, 202]).unwrap())
        .unwrap();
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 400)
        .add(layer)
        .unwrap();
    let rec = plot.get_recipe().unwrap();
    let names: Vec<&str> = rec
        .bindings()
        .iter()
        .map(lichtung_plot::recipe::BindingInfo::name)
        .collect();
    assert_eq!(names, vec!["layer_0_data", "layer_0_source_rows"]);
    assert!(rec.bindings()[0]
        .requirements()
        .iter()
        .all(|r| matches!(r.selector(), BindingSelector::Index(_))));

    let next = array![
        [5.0_f64, 15.0, 0.2, 0.8, 3.0],
        [7.0, 25.0, 0.5, 0.5, 5.0],
        [9.0, 35.0, 0.9, 0.1, 7.0],
    ];
    let next_sr = SourceRows::new([301_usize, 302, 303]).unwrap();
    let rec_path = std::env::temp_dir().join(format!(
        "lichtung_ndarray_layer_{}.toml",
        std::process::id()
    ));
    rec.write(&rec_path).unwrap();
    let reparsed = Recipe::read(&rec_path).unwrap();
    let _ = std::fs::remove_file(&rec_path);
    let RecipeFigure::Drawing(rebuilt) = reparsed
        .build_with(
            &Bindings::new()
                .bind("layer_0_data", next.view())
                .unwrap()
                .bind("layer_0_source_rows", &next_sr)
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected drawing");
    };
    let fresh = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 400)
        .add(
            crate::elements::LayerAdapter::from_data(next.view(), Layer::new([Element::point()]))
                .unwrap()
                .x(0)
                .unwrap()
                .y(1)
                .unwrap()
                .point_color_components([2, 3], scale)
                .unwrap()
                .point_size(4, SizeScale::area(3.0, 9.0).unwrap())
                .unwrap()
                .source_rows(next_sr)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap().as_ref(),
        fresh.encode(Format::svg()).unwrap().as_ref()
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "exercises components provenance, masked scalar, and strided RGBA8 rebind together"
)]
fn pixel_data_components_provenance_scalar_mask_and_strided_rgba8_rebind() {
    use lichtung_plot::{
        elements::{Element, PixelData},
        output::Format,
        recipe::Bindings,
        scales::ComponentColorScale,
        Color, Plot,
    };
    use ndarray::Array3;

    // 1. pixel_data_components keeps distinct bindings and rebinds cleanly.
    let scale = ComponentColorScale::table(
        lichtung_plot::scales::ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(0, 0, 0),
                Color::rgb(255, 0, 0),
                Color::rgb(0, 255, 0),
                Color::rgb(255, 255, 0),
            ],
        )
        .unwrap(),
    )
    .unwrap();
    let g0 = array![[0.0_f64, 0.5, 1.0], [0.2, 0.7, 0.9]];
    let g1 = array![[1.0_f64, 0.5, 0.0], [0.8, 0.3, 0.1]];
    let pd = crate::elements::pixel_data_components([g0.view(), g1.view()], scale.clone()).unwrap();
    let plot = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 3.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(pd))
        .unwrap();
    let rec = plot.get_recipe().unwrap();
    assert_eq!(rec.bindings().len(), 2);
    let b0 = rec.bindings()[0].name().to_owned();
    let b1 = rec.bindings()[1].name().to_owned();
    let g0_new = g0.slice(s![..;-1, ..]).to_owned();
    let g1_new = g1.slice(s![.., ..;-1]).to_owned();
    let rebuilt = rec
        .build_with(
            &Bindings::new()
                .bind(&b0, g0_new.view())
                .unwrap()
                .bind(&b1, g1_new.view())
                .unwrap(),
        )
        .unwrap();
    let expected = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 3.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            crate::elements::pixel_data_components([g0_new.view(), g1_new.view()], scale).unwrap(),
        ))
        .unwrap();
    assert_eq!(
        rebuilt.encode(Format::png()).unwrap().as_ref(),
        expected.encode(Format::png()).unwrap().as_ref()
    );

    // 2. Scalar rebind with (ArrayView2, ArrayView2<bool>) explicit validity mask.
    let s_plot = Plot::drawing()
        .size(100, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::scalar(2, 2, [Some(0.0), None, Some(1.0), Some(2.0)])
                .unwrap()
                .missing_color(Color::rgb(120, 120, 120))
                .unwrap(),
        ))
        .unwrap();
    let s_rec = s_plot.get_recipe().unwrap();
    let s_name = s_rec.bindings()[0].name().to_owned();
    let vals = array![[0.0_f64, 999.0], [1.0, 2.0]];
    let mask = array![[true, false], [true, true]];
    assert_eq!(
        s_rec
            .build_with(
                &Bindings::new()
                    .bind(&s_name, (vals.view(), mask.view()))
                    .unwrap()
            )
            .unwrap()
            .encode(Format::png())
            .unwrap()
            .as_ref(),
        s_plot.encode(Format::png()).unwrap().as_ref()
    );

    // 3. Strided ArrayView3<u8> RGBA8 rebind (reversed row view) + wrong-channel rejection.
    let rgba = Array3::from_shape_vec(
        (2, 2, 4),
        vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ],
    )
    .unwrap();
    let flipped = rgba.slice(s![..;-1, .., ..]);
    let r_plot = Plot::drawing()
        .size(100, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::rgba8(2, 2, rgba.iter().copied().collect::<Vec<u8>>()).unwrap(),
        ))
        .unwrap();
    let r_rec = r_plot.get_recipe().unwrap();
    let r_name = r_rec.bindings()[0].name().to_owned();
    let flipped_bytes: Vec<u8> = flipped.iter().copied().collect();
    let expected_flipped = Plot::drawing()
        .size(100, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::rgba8(2, 2, flipped_bytes).unwrap(),
        ))
        .unwrap();
    assert_eq!(
        r_rec
            .build_with(&Bindings::new().bind(&r_name, flipped).unwrap())
            .unwrap()
            .encode(Format::png())
            .unwrap()
            .as_ref(),
        expected_flipped.encode(Format::png()).unwrap().as_ref()
    );
    let rgb_only = Array3::<u8>::zeros((2, 2, 3));
    assert!(
        Bindings::new().bind(&r_name, rgb_only.view()).is_err()
            || r_rec
                .build_with(&Bindings::new().bind(&r_name, rgb_only.view()).unwrap())
                .is_err()
    );
}
