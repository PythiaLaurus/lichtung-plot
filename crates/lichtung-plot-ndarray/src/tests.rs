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

#[test]
fn wide_views_preserve_actual_coordinates_selected_order_bounds_and_mapping_callbacks() {
    use crate::data::DataRole;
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
            crate::scales::AlphaValues::categorical(values, |batch| {
                calls.set(calls.get() + 1);
                if batch == "A" {
                    0.25
                } else {
                    0.75
                }
            })
        })
        .unwrap()
        .column_labels(["B", "A"])
        .unwrap();
    assert_eq!(calls.get(), 2);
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
    let mapped = alpha.get_category_source().unwrap().get_strings().unwrap();
    assert_eq!(
        mapped.iter().flatten().collect::<Vec<_>>(),
        ["A", "A", "A", "A", "B", "B"]
    );
    assert_eq!(adapted.get_labels().resolve("Column 3").unwrap(), "B");
    assert_eq!(adapted.get_labels().resolve("Column 2").unwrap(), "A");
    adapted.preflight().unwrap();
    assert_eq!(calls.get(), 2);

    // Direct matrix ordinals must not alias a separately selected source x column.
    let direct = crate::Line::from_data(source.view(), 0, source.slice(s![.., 1..;-1]))
        .unwrap()
        .column_labels(["B", "A"])
        .unwrap();
    let y = direct.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(
        y.iter().flatten().collect::<Vec<_>>(),
        [4., 1., 5., 2., 6., 3.]
    );
    let svg = direct
        .encode(crate::output::Format::svg().preserve_text(true))
        .unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("Column 1") && text.contains(">B</text>") && text.contains(">A</text>"));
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
#[expect(
    clippy::too_many_lines,
    reason = "verifies logical-index rebind, direct view independence, wide row scope, and LayerAdapter selectors"
)]
fn ndarray_component_color_wide_and_layer_adapter_preserve_logical_indices_and_rebind() {
    use crate::data::{BindingSelector, DataRole};
    use crate::elements::{Element, Layer, LayerAdapter, LayerSlot};
    use crate::scales::{ColorChannel, ColorLut, ComponentColorScale, SizeScale, WidthScale};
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
    let scale = ComponentColorScale::table(lut).unwrap();

    let mat = array![
        [1.0_f64, 1.0, 2.0, 0.0, 100.0, 2.0],
        [2.0_f64, 2.0, 1.0, 50.0, 50.0, 5.0],
        [3.0_f64, 1.0, 3.0, 100.0, 0.0, 8.0],
    ];
    let p = crate::Scatter::from_data(mat.view(), 0, [1, 2])
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap()
        .point_size(5usize, SizeScale::default())
        .unwrap();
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

    let primary = p
        .read_element(&p.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let Some(ColorChannel::Components { values, .. }) = primary.properties().point_color().unwrap()
    else {
        panic!("expected captured components");
    };
    assert_eq!(
        values[0].iter().flatten().collect::<Vec<_>>(),
        [0., 0., 50., 50., 100., 100.]
    );
    let sizes = p.data(DataRole::PointSize).unwrap().numeric().unwrap();
    assert_eq!(
        sizes.iter().flatten().collect::<Vec<_>>(),
        [2., 2., 5., 5., 8., 8.]
    );

    let newer = array![
        [1.0_f64, 1.0, 2.0, 10.0, 90.0, 8.0],
        [2.0_f64, 2.0, 1.0, 80.0, 20.0, 3.0],
        [3.0_f64, 1.0, 3.0, 40.0, 60.0, 6.0],
    ];
    let crate::recipe::RecipeFigure::Scatter(rebuilt) = recipe
        .build_with([("data", newer.slice(s![..;-1, ..]))])
        .unwrap()
    else {
        panic!("expected scatter");
    };
    let primary = rebuilt
        .read_element(&rebuilt.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let Some(ColorChannel::Components { values, .. }) = primary.properties().point_color().unwrap()
    else {
        panic!("expected rebound components");
    };
    assert_eq!(
        values[0].iter().flatten().collect::<Vec<_>>(),
        [40., 40., 80., 80., 10., 10.]
    );
    assert_eq!(
        values[1].iter().flatten().collect::<Vec<_>>(),
        [60., 60., 20., 20., 90., 90.]
    );
    let sizes = rebuilt
        .data(DataRole::PointSize)
        .unwrap()
        .numeric()
        .unwrap();
    assert_eq!(
        sizes.iter().flatten().collect::<Vec<_>>(),
        [6., 6., 3., 3., 8., 8.]
    );

    // Direct 1D ArrayView1 inputs remain independent WHOLE bindings.
    let u_vec = array![0.0_f64, 50.0, 100.0];
    let v_vec = array![100.0_f64, 50.0, 0.0];
    let direct_p = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
        .unwrap()
        .point_color_components([u_vec.view(), v_vec.view()], scale.clone())
        .unwrap();
    let direct = direct_p.get_recipe().unwrap();
    let direct_names: Vec<_> = direct
        .bindings()
        .iter()
        .map(crate::recipe::BindingInfo::name)
        .collect();
    assert_eq!(direct_names, vec!["data", "point_color_0", "point_color_1"]);

    let wide_ln = crate::Line::from_data(mat.view(), 0usize, [1usize, 2usize])
        .unwrap()
        .line_width(5usize, WidthScale::default())
        .unwrap();
    let widths = wide_ln
        .data(DataRole::LineWidth)
        .unwrap()
        .numeric()
        .unwrap();
    assert_eq!(
        widths.iter().flatten().collect::<Vec<_>>(),
        [2., 2., 5., 5., 8., 8.]
    );
    assert_eq!(wide_ln.get_recipe().unwrap().bindings().len(), 1);

    // Re-attaching a view via from_parts_with_data never merges into original `data`.
    let (native, meta) = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
        .unwrap()
        .into_parts();
    let separate = crate::PlotAdapter::from_parts_with_data(native, meta, mat.view())
        .unwrap()
        .point_color_components([3usize, 4usize], scale.clone())
        .unwrap();
    let separate = separate.get_recipe().unwrap();
    let sep_names: Vec<_> = separate
        .bindings()
        .iter()
        .map(crate::recipe::BindingInfo::name)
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
fn ndarray_authored_layer_positional_and_strided_recipe_rebind() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::data::{BindingSelector, DataRole, SourceRows};
    use lichtung_plot::elements::{Element, Layer, LayerSlot};
    use lichtung_plot::recipe::{Bindings, RecipeFigure};
    use lichtung_plot::scales::{ColorChannel, ColorLut, ComponentColorScale, SizeScale};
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
        .point_color_components([2, 3], scale)
        .unwrap()
        .point_size(4, SizeScale::area(3.0, 9.0).unwrap())
        .unwrap()
        .source_rows(SourceRows::new([101_usize, 202]).unwrap())
        .unwrap();
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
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
        [99., 99., 99., 99., 99.],
        [7.0, 25.0, 0.5, 0.5, 5.0],
        [88., 88., 88., 88., 88.],
        [9.0, 35.0, 0.9, 0.1, 7.0],
    ];
    let next_sr = SourceRows::new([301_usize, 302, 303]).unwrap();
    let RecipeFigure::Drawing(rebuilt) = rec
        .build_with(
            &Bindings::new()
                .bind("layer_0_data", next.slice(s![..;2, ..]))
                .unwrap()
                .bind("layer_0_source_rows", &next_sr)
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected drawing");
    };
    let layer = rebuilt
        .read_element(&rebuilt.element_ref(LayerSlot::Added(0)).unwrap())
        .unwrap();
    let x = layer.numeric(DataRole::X).unwrap();
    assert_eq!(x.iter().flatten().collect::<Vec<_>>(), [5., 7., 9.]);
    let y = layer.values(DataRole::Y).unwrap();
    assert_eq!(y.source_rows().unwrap(), &next_sr);
    let y = y.numeric().unwrap();
    assert_eq!(y.iter().flatten().collect::<Vec<_>>(), [15., 25., 35.]);
    let sizes = layer.numeric(DataRole::PointSize).unwrap();
    assert_eq!(sizes.iter().flatten().collect::<Vec<_>>(), [3., 5., 7.]);
    let Some(ColorChannel::Components { values, .. }) = layer.properties().point_color().unwrap()
    else {
        panic!("expected layer components");
    };
    assert_eq!(
        values[0].iter().flatten().collect::<Vec<_>>(),
        [0.2, 0.5, 0.9]
    );
    assert_eq!(
        values[1].iter().flatten().collect::<Vec<_>>(),
        [0.8, 0.5, 0.1]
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
